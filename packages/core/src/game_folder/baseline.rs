use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::parallel::{LOOKING, in_parallel, over_files, readers, try_in_parallel};
use crate::{Error, Result, io_err};

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 15) as usize] as char);
    }
    out
}

pub fn sha256_bytes(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

pub fn sha256_file(path: &Path) -> Result<String> {
    sha256_watched(path, &mut |_| Ok(()))
}

/// [`sha256_file`] that tells `read` how many bytes it has read so far, and ends with its error.
pub(super) fn sha256_watched(path: &Path, read: &mut dyn FnMut(u64) -> Result<()>) -> Result<String> {
    crate::worked();
    let mut f = std::fs::File::open(path).map_err(io_err(path))?;
    let mut h = Sha256::new();
    let mut buf = [0; 1 << 16];
    let mut bytes = 0;
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                h.update(&buf[..n]);
                bytes += n as u64;
                read(bytes)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(io_err(path)(e)),
        }
    }
    Ok(hex(&h.finalize()))
}

pub fn sha256_opt(path: &Path) -> Result<Option<String>> {
    if path.is_file() {
        sha256_file(path).map(Some)
    } else {
        Ok(None)
    }
}

pub const HASHES_FILE: &str = "state/hashes.json";

/// The most threads [`Hashes::save`] looks at files with. More than this gained nothing on an SSD.
const MOST_LOOKING: usize = 8;

/// The fewest files worth a thread of their own.
const FEWEST_EACH: usize = 64;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(super) struct Stamp {
    len: u64,
    modified: u128,
    changed: i128,
    ino: u64,
    #[serde(default = "one")]
    links: u64,
    /// The volume and the two halves of the number of the file, the same for all its hard links, where they were
    /// looked up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<Id>,
}

type Id = [u64; 3];

fn file_id(path: &Path) -> Option<Id> {
    crate::platform::disk::file_id(path).map(|(volume, id)| [volume, (id >> 64) as u64, id as u64])
}

fn one() -> u64 {
    1
}

impl Stamp {
    pub(super) fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file)?;
        let modified = meta
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos();
        #[cfg(unix)]
        let (changed, ino, links) = {
            use std::os::unix::fs::MetadataExt;
            (
                i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec()),
                meta.ino(),
                meta.nlink(),
            )
        };
        #[cfg(not(unix))]
        let (changed, ino, links) = (
            meta.created()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos() as i128),
            0,
            1,
        );
        Some(Self {
            len: meta.len(),
            modified,
            changed,
            ino,
            links,
            id: None,
        })
    }

    /// Adding or removing a hard link changes the inode's change time without
    /// touching its bytes, so for a linked file only size, mtime and inode
    /// are compared.
    fn same(&self, other: &Self) -> bool {
        self.len == other.len
            && self.modified == other.modified
            && self.ino == other.ino
            && (self.changed == other.changed || self.links > 1 || other.links > 1)
    }

    /// Whether the file at `path` has this metadata now.
    fn still(&self, path: &Path) -> bool {
        Self::of(path).is_some_and(|now| now.same(self))
    }
}

/// SHA-256 digests of files the launcher reads on every launch, kept with the
/// size, times and inode they had when hashed. A file whose metadata still
/// matches is not read again; any write, rename or copy over it changes the
/// metadata, so its next lookup hashes it afresh. [`Hashes::sha256_all`] knows
/// a file by its other hard links too: every build links the archives it takes
/// from the cache into a folder of its own.
#[derive(Debug, Default)]
pub struct Hashes {
    path: PathBuf,
    files: BTreeMap<PathBuf, (Stamp, String)>,
    dirty: bool,
}

impl Hashes {
    pub fn load(data: &Path) -> Self {
        Self::open(data.join(HASHES_FILE))
    }

    /// The digests kept in `path` rather than [`HASHES_FILE`].
    pub fn open(path: PathBuf) -> Self {
        let files = crate::read_json(&path).unwrap_or_default();
        Self {
            path,
            files,
            dirty: false,
        }
    }

    pub fn sha256(&mut self, path: &Path) -> Result<String> {
        self.sha256_with(path, &mut |_| Ok(()))
    }

    /// [`Hashes::sha256`] that tells `read` how many bytes it has read so far, and ends with its error.
    pub(crate) fn sha256_with(
        &mut self,
        path: &Path,
        read: &mut dyn FnMut(u64) -> Result<()>,
    ) -> Result<String> {
        if let Some(sha) = self.known(path) {
            return Ok(sha);
        }
        let before = Stamp::of(path);
        let sha = sha256_watched(path, read)?;
        self.took(path, before, &sha);
        Ok(sha)
    }

    /// [`Hashes::sha256`] of each of `files`, in their order, on several threads. A file hashed under another of its
    /// hard links, even one that is gone since, isn't read while its size and times are the ones it had then.
    pub fn sha256_all(&mut self, files: &[&Path]) -> Result<Vec<String>> {
        let known = over_files(files, LOOKING, |path| self.known(path));
        let new: BTreeSet<&Path> = files
            .iter()
            .zip(&known)
            .filter(|(_, sha)| sha.is_none())
            .map(|(path, _)| *path)
            .collect();
        let new: Vec<&Path> = new.into_iter().collect();
        let stamps = over_files(&new, LOOKING, |path| {
            Stamp::of(path).map(|stamp| Stamp {
                id: file_id(path),
                ..stamp
            })
        });
        let linked: BTreeMap<Id, &(Stamp, String)> = match new.is_empty() {
            true => BTreeMap::new(),
            false => (self.files.values())
                .filter_map(|kept| Some((kept.0.id?, kept)))
                .collect(),
        };
        let (mut found, mut unread) = (Vec::new(), Vec::new());
        for (path, stamp) in new.into_iter().zip(stamps) {
            let kept = stamp.and_then(|now| {
                let (was, sha) = linked.get(&now.id?)?;
                // FAT32 and exFAT on Linux make their file numbers up and can give one to another file later, with a
                // change time that follows the write time. They have no hard links, so a file without one is read.
                // `links` isn't looked up on Windows.
                let numbered = cfg!(windows) || now.links > 1;
                (numbered && now.same(was)).then(|| (Some(now), sha.clone()))
            });
            match kept {
                Some(kept) => found.push((path, kept)),
                None => unread.push((path, stamp)),
            }
        }
        let read = try_in_parallel(
            &unread,
            readers(unread.iter().filter_map(|(path, _)| path.parent())),
            |(path, before)| {
                let sha = sha256_file(path)?;
                Ok::<_, Error>((before.filter(|b| b.still(path)), sha))
            },
        )?;
        let read = unread.into_iter().map(|(path, _)| path).zip(read);
        let mut digests = BTreeMap::new();
        for (path, (stamp, sha)) in found.into_iter().chain(read) {
            if let Some(stamp) = stamp {
                self.files.insert(path.to_path_buf(), (stamp, sha.clone()));
                self.dirty = true;
            }
            digests.insert(path, sha);
        }
        Ok(files
            .iter()
            .zip(known)
            .map(|(path, known)| known.unwrap_or_else(|| digests[path].clone()))
            .collect())
    }

    /// The digest of `path` when its metadata still matches.
    pub(crate) fn known(&self, path: &Path) -> Option<String> {
        let (was, sha) = self.files.get(path)?;
        Stamp::of(path).filter(|now| now.same(was)).map(|_| sha.clone())
    }

    /// Records the digest `sha` of `path`, whose metadata was `before` ahead of the read. One that changed
    /// meanwhile isn't kept.
    pub(super) fn took(&mut self, path: &Path, before: Option<Stamp>, sha: &str) {
        if let Some(stamp) = before.filter(|b| b.still(path)) {
            self.files.insert(path.to_path_buf(), (stamp, sha.to_owned()));
            self.dirty = true;
        }
    }

    /// Writes the digests so far. [`Hashes::save`] still has to drop the ones of files that are gone.
    pub(super) fn write(&self) {
        if self.dirty {
            crate::write_json(&self.path, &self.files).ok();
        }
    }

    pub fn sha256_opt(&mut self, path: &Path) -> Result<Option<String>> {
        if path.is_file() {
            self.sha256(path).map(Some)
        } else {
            Ok(None)
        }
    }

    /// Record the digest of bytes the caller just wrote to `path`.
    pub fn wrote(&mut self, path: &Path, sha: &str) {
        match Stamp::of(path) {
            Some(now) => {
                let id = (self.files.get(path)).and_then(|(was, _)| was.id.filter(|_| now.same(was)));
                let stamp = Stamp { id, ..now };
                self.files.insert(path.to_path_buf(), (stamp, sha.to_owned()))
            }
            None => self.files.remove(path),
        };
        self.dirty = true;
    }

    /// Whether each file, in the order of `files`, still has the metadata it was hashed with. All of them are looked
    /// at, not only the ones this run used: a digest kept for a file that changed would count again once the file has
    /// its old size and times back. Windows opens a file to say its metadata, so many files are shared out to threads.
    fn held(&self) -> Vec<bool> {
        let files: Vec<_> = self
            .files
            .iter()
            .map(|(path, (stamp, _))| (path, stamp))
            .collect();
        let look = |files: &[(&PathBuf, &Stamp)]| -> Vec<bool> {
            files
                .iter()
                .map(|(path, was)| Stamp::of(path).is_some_and(|now| now.same(was)))
                .collect()
        };
        let threads = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(MOST_LOOKING)
            .min(files.len() / FEWEST_EACH);
        if threads < 2 {
            return look(&files);
        }
        std::thread::scope(|s| {
            let looking: Vec<_> = files
                .chunks(files.len().div_ceil(threads))
                .map(|part| s.spawn(move || look(part)))
                .collect();
            looking
                .into_iter()
                .flat_map(|t| t.join().expect("looking at a file's metadata doesn't panic"))
                .collect()
        })
    }

    /// Writes the digests, without the ones of files that are gone or changed since they were hashed.
    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let mut held = self.held().into_iter();
        self.files
            .retain(|_, _| held.next().expect("one answer for each file"));
        if crate::write_json(&self.path, &self.files).is_ok() {
            self.dirty = false;
        }
    }
}

#[derive(Debug, Clone)]
pub struct Objects {
    pub root: PathBuf,
}

impl Objects {
    pub fn path(&self, sha: &str) -> PathBuf {
        self.root.join(&sha[..2]).join(sha)
    }

    pub fn has(&self, sha: &str) -> bool {
        self.path(sha).is_file()
    }

    /// Back up `src` under its SHA-256. The copy is flushed to disk before it
    /// takes its name, since it is the only copy of an original once the game
    /// file is replaced; an object a crash left damaged is written again.
    pub fn put_file(&self, src: &Path) -> Result<String> {
        let sha = sha256_file(src)?;
        let dst = self.path(&sha);
        if !dst.is_file() || sha256_file(&dst)? != sha {
            let dir = dst.parent().expect("has parent");
            std::fs::create_dir_all(dir).map_err(io_err(dir))?;
            let tmp = dst.with_extension("tmp");
            std::fs::copy(src, &tmp).map_err(io_err(&tmp))?;
            crate::sync_file(&tmp)?;
            if sha256_file(&tmp)? != sha {
                return Err(Error::Other(format!(
                    "{} changed while it was backed up",
                    src.display()
                )));
            }
            std::fs::rename(&tmp, &dst).map_err(io_err(&dst))?;
            crate::sync_dir(Some(dir));
        }
        Ok(sha)
    }

    pub fn restore_to(&self, sha: &str, dst: &Path) -> Result<()> {
        let src = self.path(sha);
        if !src.is_file() {
            return Err(Error::Other(format!(
                "backup {sha} for {} is missing",
                dst.display()
            )));
        }
        if let Some(dir) = dst.parent() {
            std::fs::create_dir_all(dir).map_err(io_err(dir))?;
        }
        let tmp = dst.with_file_name(format!(
            ".{}.swofty-restore",
            dst.file_name().unwrap_or_default().to_string_lossy()
        ));
        std::fs::copy(&src, &tmp).map_err(io_err(&tmp))?;
        crate::sync_file(&tmp)?;
        if sha256_file(&tmp)? != sha {
            std::fs::remove_file(&tmp).ok();
            return Err(Error::Other(format!(
                "the backup of {} is damaged; verify the game files in Steam",
                dst.display()
            )));
        }
        let renamed = match std::fs::rename(&tmp, dst) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && crate::clear_readonly(dst) => {
                std::fs::rename(&tmp, dst)
            }
            r => r,
        };
        if let Err(e) = renamed {
            std::fs::remove_file(&tmp).ok();
            return Err(io_err(dst)(e));
        }
        crate::sync_dir(dst.parent());
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    Depot,
    FirstSight,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FileRecord {
    pub size: u64,
    pub sha256: String,
    pub source: Source,
}

pub const EXE_HASHES_FILE: &str = "state/exe_hash.json";

/// `state/exe_hash.json`: each game exe's digest by path, with the
/// `path|size|mtime` stamp it had when hashed. Up to 1.3.0 the file held a
/// single `[stamp, digest]` pair.
#[derive(Deserialize)]
#[serde(untagged)]
enum ExeHashes {
    Each(BTreeMap<String, (String, String)>),
    One(String, String),
}

impl ExeHashes {
    fn read(path: &Path) -> BTreeMap<String, (String, String)> {
        match crate::read_json(path) {
            Ok(Self::Each(each)) => each,
            Ok(Self::One(stamp, sha)) => stamp
                .rsplitn(3, '|')
                .nth(2)
                .map(|exe| BTreeMap::from([(exe.to_owned(), (stamp.clone(), sha))]))
                .unwrap_or_default(),
            Err(_) => BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Identity {
    pub build_id: String,
    pub exe_sha256: String,
}

impl Identity {
    pub fn detect(game_dir: &Path, build_id: Option<u64>) -> Result<Self> {
        let exe = sha256_file(&game_dir.join(crate::GAME_EXE))?;
        Ok(Self {
            build_id: build_id.map_or_else(|| format!("exe-{}", &exe[..12]), |b| b.to_string()),
            exe_sha256: exe,
        })
    }

    pub fn detect_cached(data: &Path, game_dir: &Path, build_id: Option<u64>) -> Result<Self> {
        Self::detect_cached_with(data, game_dir, build_id, sha256_file)
    }

    fn detect_cached_with(
        data: &Path,
        game_dir: &Path,
        build_id: Option<u64>,
        hash: impl FnOnce(&Path) -> Result<String>,
    ) -> Result<Self> {
        let exe = game_dir.join(crate::GAME_EXE);
        let meta = std::fs::metadata(&exe).map_err(io_err(&exe))?;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let key = exe.display().to_string();
        let stamp = format!("{key}|{}|{mtime}", meta.len());
        let cache = data.join(EXE_HASHES_FILE);
        let mut known = ExeHashes::read(&cache);
        let sha = match known.get(&key) {
            Some((s, sha)) if *s == stamp => sha.clone(),
            _ => {
                let sha = hash(&exe)?;
                known.retain(|k, _| Path::new(k).is_file());
                known.insert(key, (stamp, sha.clone()));
                crate::write_json_shared(&cache, &known)?;
                sha
            }
        };
        if let Err(e) = super::builds::seen(data, &exe, &sha) {
            eprintln!(
                "swofty: warning: could not note which F1 25 version is in {}, so the original files of other \
                 versions stay: {e}",
                game_dir.display()
            );
        }
        Ok(Self {
            build_id: build_id.map_or_else(|| format!("exe-{}", &sha[..12]), |b| b.to_string()),
            exe_sha256: sha,
        })
    }

    pub fn key(&self) -> String {
        format!("{}-{}", self.build_id, &self.exe_sha256[..12])
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Baseline {
    pub schema_version: u32,
    pub build_id: String,
    pub exe_sha256: String,
    #[serde(default)]
    pub files: BTreeMap<String, FileRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebuild: Option<Rebuild>,
    /// Every file Steam installed had its size when this build was last
    /// checked against Steam's manifests (see [`crate::game_folder::stock`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stock_checked: bool,
}

/// Set on a baseline started over because the previous one was damaged.
/// Until the player has been told to verify the game files, a game file is
/// only recorded as an original when its bytes are already a backed-up
/// original in the object store.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Rebuild {
    pub damaged: String,
    pub at: u64,
    #[serde(default)]
    pub told_to_verify: bool,
}

impl Rebuild {
    pub fn checking(&self) -> bool {
        !self.told_to_verify
    }
}

pub const DAMAGED: &str = "the launcher's record of your original game files is damaged; verify the game files in Steam, then press Play again";

/// Steam's record of the game's files: `Some(true)` when the file at `path`
/// is Steam's copy of `rel`, `Some(false)` when it differs, `None` when
/// Steam's list is unknown or doesn't hold `rel`.
pub trait DepotHashes {
    fn stock(&self, rel: &str, path: &Path) -> Result<Option<bool>>;
}

impl DepotHashes for () {
    fn stock(&self, _: &str, _: &Path) -> Result<Option<bool>> {
        Ok(None)
    }
}

impl Baseline {
    pub fn new(id: &Identity) -> Self {
        Self {
            schema_version: 1,
            build_id: id.build_id.clone(),
            exe_sha256: id.exe_sha256.clone(),
            files: BTreeMap::new(),
            rebuild: None,
            stock_checked: false,
        }
    }

    pub fn path(data: &Path, id: &Identity) -> PathBuf {
        data.join("baseline").join(id.key()).join("baseline.json")
    }

    /// The baseline for `id`. A damaged one is moved aside and started over
    /// in rebuild mode (see [`Rebuild`]), which is saved at once so every
    /// later load sees it; a missing one next to a damaged copy is rebuilt
    /// the same way.
    pub fn load_or_new(data: &Path, id: &Identity) -> Result<Self> {
        let p = Self::path(data, id);
        match crate::load_json::<Self>(&p)? {
            crate::Loaded::Found(mut b) => {
                // Earlier launchers could record a file an addon's helper wrote in `swofty/`.
                b.files.retain(|rel, _| !crate::install::in_loader_dir(rel));
                Ok(b)
            }
            crate::Loaded::Missing => Ok(match damaged_copy(&p) {
                Some(name) => Self::rebuilding(id, name),
                None => Self::new(id),
            }),
            crate::Loaded::Damaged(moved) => {
                let name = moved
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                eprintln!(
                    "swofty: warning: the record of the original game files for build {} was damaged; \
                     rebuilding it from game files that match backed-up originals",
                    id.build_id
                );
                let b = Self::rebuilding(id, name);
                b.save(data)?;
                Ok(b)
            }
        }
    }

    fn rebuilding(id: &Identity, damaged: String) -> Self {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Self {
            rebuild: Some(Rebuild {
                damaged,
                at,
                told_to_verify: false,
            }),
            ..Self::new(id)
        }
    }

    pub fn checking(&self) -> bool {
        self.rebuild.as_ref().is_some_and(Rebuild::checking)
    }

    pub fn save(&self, data: &Path) -> Result<()> {
        let id = Identity {
            build_id: self.build_id.clone(),
            exe_sha256: self.exe_sha256.clone(),
        };
        crate::write_json(&Self::path(data, &id), self)
    }

    pub fn record(
        &mut self,
        objects: &Objects,
        game: &Path,
        rel: &str,
        depot: &dyn DepotHashes,
    ) -> Result<&FileRecord> {
        if !self.files.contains_key(rel) {
            let path = game.join(rel);
            let size = std::fs::metadata(&path).map_err(io_err(&path))?.len();
            let source = match depot.stock(rel, &path)? {
                Some(true) => Source::Depot,
                Some(false) => return Err(Error::NotStock(vec![rel.to_owned()])),
                None => Source::FirstSight,
            };
            let sha = objects.put_file(&path)?;
            self.files.insert(
                rel.to_owned(),
                FileRecord {
                    size,
                    sha256: sha,
                    source,
                },
            );
        }
        Ok(&self.files[rel])
    }
}

/// The originals of `rel` backed up for game builds other than `id`, newest record first, each with its
/// build id; only those whose backup is in the object store.
pub fn older_originals(data: &Path, id: &Identity, rel: &str) -> Vec<(String, FileRecord)> {
    let objects = Objects {
        root: data.join("baseline/objects"),
    };
    let current = Baseline::path(data, id);
    let mut found: Vec<(std::time::SystemTime, String, FileRecord)> =
        std::fs::read_dir(data.join("baseline"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join("baseline.json"))
            .filter(|p| *p != current)
            .filter_map(|p| {
                let modified = std::fs::metadata(&p).ok()?.modified().ok()?;
                let b: Baseline = crate::read_json(&p).ok()?;
                let rec = b.files.get(rel)?.clone();
                objects.has(&rec.sha256).then_some((modified, b.build_id, rec))
            })
            .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, build, rec)| (build, rec)).collect()
}

/// What [`drop_superseded`] deleted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Dropped {
    pub files: usize,
    pub bytes: u64,
}

/// Deletes the originals backed up for other game builds that `id`'s record replaces with its own backup of
/// the same file. A game update leaves them behind, and so does going back to an older build. That backup must
/// be Steam's file and whole: one recorded at first sight may hold changes, and [`older_originals`] then has the
/// clean copy. The rest stay as well: a file `id` has no such backup of, anything another record or an open
/// journal names, and every original of a build a copy of the game may still have (see
/// [`builds`](super::builds)). Nothing goes while that or a record can't be read, while a record is being
/// rebuilt, or next to a damaged journal, whose originals nobody knows. The caller holds the session lock.
///
/// Notes first that the game in `game_dir` has the build `id`: [`Identity::detect_cached`] goes on when it can't,
/// and the list may then still count this copy to another build.
pub fn drop_superseded(data: &Path, game_dir: &Path, id: &Identity) -> Result<Dropped> {
    super::builds::seen(data, &game_dir.join(crate::GAME_EXE), &id.exe_sha256)?;
    drop_superseded_with(data, id, remove_object)
}

fn drop_superseded_with(
    data: &Path,
    id: &Identity,
    mut delete: impl FnMut(&Path) -> std::io::Result<u64>,
) -> Result<Dropped> {
    let root = data.join("baseline");
    let objects = Objects {
        root: root.join("objects"),
    };
    let Some(builds) = super::builds::Builds::read(data)? else {
        return Ok(Dropped::default());
    };
    let current = Baseline::path(data, id);
    let mut records: Vec<(PathBuf, Baseline)> = Vec::new();
    for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        let path = e.path().join("baseline.json");
        if damaged_copy(&path).is_some() {
            return Ok(Dropped::default());
        }
        if path.is_file() {
            let record: Baseline = crate::read_json(&path)?;
            if record.rebuild.is_some() {
                return Ok(Dropped::default());
            }
            records.push((path, record));
        }
    }
    let journals = super::journal::Journal::open(data)?;
    if super::journal::Journal::any_damaged(data)? {
        return Ok(Dropped::default());
    }
    let Some(own) = records
        .iter()
        .find(|(p, _)| *p == current)
        .map(|(_, b)| b.clone())
    else {
        return Ok(Dropped::default());
    };
    let unused: BTreeSet<String> = records
        .iter()
        .map(|(_, b)| b.exe_sha256.clone())
        .filter(|sha| *sha != id.exe_sha256 && builds.unused(sha))
        .collect();
    let superseded: BTreeSet<&str> = records
        .iter()
        .filter(|(_, b)| unused.contains(&b.exe_sha256))
        .flat_map(|(_, b)| &b.files)
        .filter(|(rel, rec)| own.files.get(*rel).is_some_and(|r| r.sha256 != rec.sha256))
        .map(|(rel, _)| rel.as_str())
        .collect();
    let backups: Vec<(&str, &FileRecord)> = superseded
        .into_iter()
        .map(|rel| (rel, &own.files[rel]))
        .filter(|(_, r)| r.source == Source::Depot)
        .collect();
    let whole = in_parallel(&backups, readers([objects.root.as_path()]), |(_, r)| {
        sha256_file(&objects.path(&r.sha256)).is_ok_and(|sha| sha == r.sha256)
    });
    let clean: BTreeSet<&str> = backups
        .iter()
        .zip(whole)
        .filter(|(_, whole)| *whole)
        .map(|((rel, _), _)| *rel)
        .collect();
    let replaced = |b: &Baseline, rel: &str| unused.contains(&b.exe_sha256) && clean.contains(rel);
    let mut needed: BTreeSet<String> = records
        .iter()
        .flat_map(|(_, b)| b.files.iter().filter(|(rel, _)| !replaced(b, rel)))
        .map(|(_, rec)| rec.sha256.clone())
        .collect();
    for j in journals {
        needed.extend(j.entries.into_iter().flat_map(|e| [e.before, e.after]).flatten());
    }
    let doomed: BTreeSet<String> = records
        .iter()
        .flat_map(|(_, b)| b.files.iter().filter(|(rel, _)| replaced(b, rel)))
        .map(|(_, rec)| rec.sha256.clone())
        .filter(|sha| !needed.contains(sha))
        .collect();
    // The records go first: one that names a missing backup sends a player who goes back to that build through the
    // setup, while a backup no record names only takes space.
    write_without(&records, &doomed, &doomed)?;
    let mut dropped = Dropped::default();
    let mut gone = BTreeSet::new();
    for sha in &doomed {
        if let Ok(bytes) = delete(&objects.path(sha)) {
            dropped.files += usize::from(bytes > 0);
            dropped.bytes += bytes;
            gone.insert(sha.clone());
        }
    }
    if gone.len() < doomed.len() {
        write_without(&records, &doomed, &gone)?;
    }
    Ok(dropped)
}

/// Saves each of `records` that names one of `doomed`, without its entries for `gone`.
fn write_without(
    records: &[(PathBuf, Baseline)],
    doomed: &BTreeSet<String>,
    gone: &BTreeSet<String>,
) -> Result<()> {
    for (path, record) in records {
        if !record.files.values().any(|rec| doomed.contains(&rec.sha256)) {
            continue;
        }
        let mut left = record.clone();
        left.files.retain(|_, rec| !gone.contains(&rec.sha256));
        // `older_originals` takes the newest record first, so rewriting one must not make it newer.
        let at = std::fs::metadata(path).and_then(|m| m.modified());
        crate::write_json(path, &left)?;
        if let Ok(at) = at {
            std::fs::File::options()
                .write(true)
                .open(path)
                .and_then(|f| f.set_modified(at))
                .ok();
        }
    }
    Ok(())
}

/// Deletes the backup at `path` and answers its size; 0 when it is gone already.
fn remove_object(path: &Path) -> std::io::Result<u64> {
    let size = match std::fs::metadata(path) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && crate::clear_readonly(path) => {
            std::fs::remove_file(path)?;
        }
        r => r?,
    }
    if let Some(dir) = path.parent() {
        std::fs::remove_dir(dir).ok();
    }
    Ok(size)
}

fn damaged_copy(path: &Path) -> Option<String> {
    let name = format!("{}{}", path.file_name()?.to_string_lossy(), crate::DAMAGED_SUFFIX);
    std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(&name))
        .max()
}

pub const LANG_PREFIX: &str = "localisation/2025_release/language_";

pub fn lang_dir(data: &Path, id: &Identity) -> PathBuf {
    data.join("baseline").join(id.key()).join("lang")
}

pub fn original_lang(data: &Path, game: &Path, id: &Identity, code: &str) -> Result<PathBuf> {
    let dir = lang_dir(data, id);
    if !dir.is_dir() {
        extract_lang(game, &dir)?;
    }
    let path = dir.join(format!("language_{code}.lng"));
    if path.is_file() {
        Ok(path)
    } else {
        Err(Error::Other(format!("the game has no {code} language file")))
    }
}

pub fn extract_lang(game: &Path, dir: &Path) -> Result<Vec<String>> {
    let exe_path = game.join(crate::GAME_EXE);
    let mut exe = std::fs::File::open(&exe_path).map_err(io_err(&exe_path))?;
    let archive = swofty_formats::nefs::Archive::open_exe(&mut exe).map_err(crate::formats_at(&exe_path))?;
    let data_path = game.join(&archive.volume);
    let mut data = std::fs::File::open(&data_path).map_err(io_err(&data_path))?;
    let tmp = dir.with_extension(format!("tmp-{}", std::process::id()));
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp).map_err(io_err(&tmp))?;
    }
    std::fs::create_dir_all(&tmp).map_err(io_err(&tmp))?;
    let mut written = Vec::new();
    for entry in &archive.entries {
        let Some(name) = entry
            .path
            .strip_prefix(LANG_PREFIX)
            .filter(|n| n.ends_with(".lng") && !n.contains('/'))
        else {
            continue;
        };
        let bytes = archive
            .read(entry, &mut data)
            .map_err(crate::formats_at(&data_path))?;
        if !swofty_formats::lng::is_lng(&bytes) {
            std::fs::remove_dir_all(&tmp).ok();
            return Err(Error::Other(format!(
                "{} in {} is not a language file",
                entry.path,
                crate::GAME_EXE
            )));
        }
        let name = format!("language_{name}");
        let path = tmp.join(&name);
        std::fs::write(&path, bytes).map_err(io_err(&path))?;
        written.push(name);
    }
    if written.is_empty() {
        std::fs::remove_dir_all(&tmp).ok();
        return Err(Error::Other(format!(
            "{} holds no language files",
            crate::GAME_EXE
        )));
    }
    written.sort();
    if let Err(e) = std::fs::rename(&tmp, dir) {
        std::fs::remove_dir_all(&tmp).ok();
        if !dir.is_dir() {
            return Err(io_err(dir)(e));
        }
    }
    Ok(written)
}

pub fn exe_version(game: &Path) -> Result<Option<String>> {
    let path = game.join(crate::GAME_EXE);
    let mut exe = std::fs::File::open(&path).map_err(io_err(&path))?;
    Ok(swofty_formats::pe::file_version(&mut exe)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn age(path: &Path, secs: u64) {
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(secs);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    /// A data folder with the backups `records` names: build, exe digest, and each file with its original's text.
    fn backed_up(name: &str, records: &[(&Identity, &[(&str, &str)])]) -> (PathBuf, Objects) {
        let data = std::env::temp_dir().join(format!("swofty-superseded-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        std::fs::create_dir_all(data.join("state")).unwrap();
        let objects = Objects {
            root: data.join("baseline/objects"),
        };
        let src = data.join("src");
        for (n, (id, files)) in records.iter().enumerate() {
            let mut b = Baseline::new(id);
            for (rel, text) in *files {
                std::fs::write(&src, text).unwrap();
                let rec = FileRecord {
                    size: text.len() as u64,
                    sha256: objects.put_file(&src).unwrap(),
                    source: Source::Depot,
                };
                b.files.insert((*rel).to_owned(), rec);
            }
            b.save(&data).unwrap();
            age(&Baseline::path(&data, id), 1000 * (records.len() - n) as u64);
        }
        let used: BTreeMap<&str, [&str; 0]> = records.iter().map(|(id, _)| (&*id.exe_sha256, [])).collect();
        crate::write_json(&data.join(crate::game_folder::builds::FILE), &used).unwrap();
        (data, objects)
    }

    fn build(n: u8) -> Identity {
        Identity {
            build_id: n.to_string(),
            exe_sha256: n.to_string().repeat(64),
        }
    }

    #[test]
    fn originals_of_an_older_build_go_once_the_new_build_has_its_own() {
        let (one, two, three) = (build(1), build(2), build(3));
        let (data, objects) = backed_up(
            "drop",
            &[
                (&one, &[("a", "a one"), ("only", "only one"), ("same", "same")]),
                (&two, &[("a", "a two"), ("only", "only two"), ("other", "a one")]),
                (&three, &[("a", "a three"), ("same", "same")]),
            ],
        );
        let has = |text: &str| objects.has(&sha256_bytes(text.as_bytes()));
        assert_eq!(
            drop_superseded(&data, &data.join("game"), &three).unwrap(),
            Dropped { files: 1, bytes: 5 }
        );
        assert!(!has("a two"));
        for kept in ["a one", "a three", "same", "only one", "only two"] {
            assert!(has(kept), "{kept}");
        }
        for id in [&one, &two, &three] {
            for (rel, rec) in Baseline::load_or_new(&data, id).unwrap().files {
                assert!(
                    objects.has(&rec.sha256),
                    "build {} names a missing {rel}",
                    id.build_id
                );
            }
        }
        let older = older_originals(&data, &three, "only");
        let builds: Vec<&str> = older.iter().map(|(b, _)| b.as_str()).collect();
        assert_eq!(builds, ["2", "1"], "the newest record still comes first");
        assert_eq!(
            drop_superseded(&data, &data.join("game"), &three).unwrap(),
            Dropped::default()
        );
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn an_interrupted_delete_leaves_no_record_naming_a_missing_backup() {
        let (one, two) = (build(1), build(2));
        let (data, objects) = backed_up(
            "interrupted",
            &[
                (&one, &[("a", "a one"), ("b", "b one")]),
                (&two, &[("a", "a two"), ("b", "b two")]),
            ],
        );
        let named = || -> BTreeSet<String> {
            [&one, &two]
                .into_iter()
                .flat_map(|id| Baseline::load_or_new(&data, id).unwrap().files.into_values())
                .map(|rec| rec.sha256)
                .collect()
        };
        let all = named();
        let stuck = |_: &Path| Err(std::io::ErrorKind::PermissionDenied.into());
        assert_eq!(
            drop_superseded_with(&data, &two, stuck).unwrap(),
            Dropped::default()
        );
        assert_eq!(named(), all, "nothing was deleted, so every entry is back");
        let mut tries = 0;
        let dropped = drop_superseded_with(&data, &two, |path| {
            let sha = path.file_name().unwrap().to_string_lossy().into_owned();
            assert!(!named().contains(&sha), "deleted before the record let go of it");
            tries += 1;
            if tries == 1 {
                remove_object(path)
            } else {
                Err(std::io::ErrorKind::PermissionDenied.into())
            }
        })
        .unwrap();
        assert_eq!((tries, dropped), (2, Dropped { files: 1, bytes: 5 }));
        assert_eq!(
            named().len(),
            3,
            "the one that could not be deleted is named again"
        );
        assert!(named().iter().all(|sha| objects.has(sha)));
        assert_eq!(
            drop_superseded(&data, &data.join("game"), &two).unwrap(),
            Dropped { files: 1, bytes: 5 }
        );
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn going_back_to_an_older_build_drops_the_newer_ones_originals() {
        let (one, two) = (build(1), build(2));
        let (data, objects) = backed_up(
            "downgrade",
            &[(&one, &[("a", "a one")]), (&two, &[("a", "a two")])],
        );
        let game = data.join("game");
        std::fs::create_dir_all(&game).unwrap();
        let exe = game.join(crate::GAME_EXE);
        for id in [&one, &two] {
            crate::game_folder::builds::seen(&data, &exe, &id.exe_sha256).unwrap();
        }
        assert!(objects.has(&sha256_bytes(b"a two")));
        crate::game_folder::builds::seen(&data, &exe, &one.exe_sha256).unwrap();
        assert_eq!(
            drop_superseded(&data, &data.join("game"), &one).unwrap(),
            Dropped { files: 1, bytes: 5 }
        );
        assert!(objects.has(&sha256_bytes(b"a one")) && !objects.has(&sha256_bytes(b"a two")));
        assert_eq!(
            drop_superseded(&data, &data.join("game"), &two).unwrap(),
            Dropped::default()
        );
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn a_build_list_that_cant_be_read_stops_the_cleanup_and_not_the_game() {
        let (one, two) = (build(1), build(2));
        let (data, objects) = backed_up("list", &[(&one, &[("a", "a one")]), (&two, &[("a", "a two")])]);
        let game = data.join("game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join(crate::GAME_EXE), b"MZ").unwrap();
        let list = data.join(crate::game_folder::builds::FILE);
        std::fs::remove_file(&list).unwrap();
        std::fs::create_dir_all(&list).unwrap();
        let hash = |_: &Path| Ok(two.exe_sha256.clone());
        let id = Identity::detect_cached_with(&data, &game, Some(2), hash).unwrap();
        assert_eq!(id, two);
        assert!(drop_superseded(&data, &game, &id).is_err());
        assert!(objects.has(&sha256_bytes(b"a one")));
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn a_copy_the_list_lost_track_of_keeps_its_builds_originals() {
        let (one, two) = (build(1), build(2));
        let (data, objects) = backed_up("behind", &[(&one, &[("a", "a one")]), (&two, &[("a", "a two")])]);
        let (game, other) = (data.join("game"), data.join("other"));
        for dir in [&game, &other] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let exe = |dir: &Path| dir.join(crate::GAME_EXE);
        for dir in [&game, &other] {
            crate::game_folder::builds::seen(&data, &exe(dir), &two.exe_sha256).unwrap();
        }
        // `game` went back to the first build, and the list could not be written then.
        assert_eq!(drop_superseded(&data, &game, &one).unwrap(), Dropped::default());
        assert_eq!(drop_superseded(&data, &other, &two).unwrap(), Dropped::default());
        assert!(objects.has(&sha256_bytes(b"a one")) && objects.has(&sha256_bytes(b"a two")));
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn an_older_original_stays_while_something_may_need_it() {
        let (one, two) = (build(1), build(2));
        let files: [(&Identity, &[(&str, &str)]); 2] = [(&one, &[("a", "old")]), (&two, &[("a", "new")])];
        let old = sha256_bytes(b"old");
        let case = |name: &str, change: &dyn Fn(&Path, &Objects)| {
            let (data, objects) = backed_up(name, &files);
            change(&data, &objects);
            let dropped = drop_superseded(&data, &data.join("game"), &two);
            assert!(objects.has(&old), "{name}");
            if let Ok(d) = dropped {
                assert_eq!(d, Dropped::default(), "{name}");
            }
            std::fs::remove_dir_all(&data).ok();
        };
        let used = crate::game_folder::builds::FILE;
        case("installed", &|data, _| {
            let game = data.join("other");
            std::fs::create_dir_all(&game).unwrap();
            let exe = game.join(crate::GAME_EXE).display().to_string();
            crate::write_json(&data.join(used), &BTreeMap::from([(&one.exe_sha256, [exe])])).unwrap();
        });
        case("unplugged", &|data, _| {
            let exe = data.join("drive/library/game").join(crate::GAME_EXE);
            let exe = exe.display().to_string();
            crate::write_json(&data.join(used), &BTreeMap::from([(&one.exe_sha256, [exe])])).unwrap();
        });
        case("builds not followed", &|data, _| {
            std::fs::write(data.join(used), "{}").unwrap();
        });
        case("builds missing", &|data, _| {
            std::fs::remove_file(data.join(used)).unwrap();
        });
        case("builds damaged", &|data, _| {
            std::fs::write(data.join(used), "{").unwrap();
        });
        case("journal", &|data, _| {
            let mut j = crate::game_folder::journal::Journal::create(data, "p", "1", true).unwrap();
            j.entries.push(crate::game_folder::journal::Entry {
                seq: 0,
                op: crate::game_folder::journal::Op::ReplaceFile,
                path: "a".into(),
                before: Some(old.clone()),
                after: None,
                state: crate::game_folder::journal::State::Done,
            });
            j.save().unwrap();
        });
        case("journal damaged now", &|data, _| {
            let dir = crate::game_folder::journal::Journal::dir(data);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("1.json"), "{").unwrap();
        });
        case("journal damaged before", &|data, _| {
            let dir = crate::game_folder::journal::Journal::dir(data);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("1.json.corrupt-1700000000"), "").unwrap();
        });
        case("no backup", &|_, objects| {
            std::fs::remove_file(objects.path(&sha256_bytes(b"new"))).unwrap();
        });
        case("cut short", &|_, objects| {
            std::fs::write(objects.path(&sha256_bytes(b"new")), "n").unwrap();
        });
        case("other bytes", &|_, objects| {
            std::fs::write(objects.path(&sha256_bytes(b"new")), "NEW").unwrap();
        });
        case("recorded at first sight", &|data, _| {
            let mut b = Baseline::load_or_new(data, &two).unwrap();
            b.files.get_mut("a").unwrap().source = Source::FirstSight;
            b.save(data).unwrap();
        });
        case("unreadable", &|data, _| {
            let other = data.join("baseline/3-333333333333");
            std::fs::create_dir_all(&other).unwrap();
            std::fs::write(other.join("baseline.json"), "{").unwrap();
        });
        case("rebuilding", &|data, _| {
            std::fs::write(Baseline::path(data, &two), "{").unwrap();
            Baseline::load_or_new(data, &two).unwrap();
        });
        case("no record", &|data, _| {
            std::fs::remove_file(Baseline::path(data, &two)).unwrap();
        });
    }

    #[test]
    fn a_cached_digest_holds_until_the_file_is_written_again() {
        let data = std::env::temp_dir().join(format!("swofty-hashes-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        std::fs::create_dir_all(&data).unwrap();
        let file = data.join("f.bin");
        std::fs::write(&file, "one").unwrap();
        age(&file, 3600);
        let mut hashes = Hashes::load(&data);
        assert_eq!(hashes.sha256(&file).unwrap(), sha256_bytes(b"one"));
        hashes.save();

        let mut hashes = Hashes::load(&data);
        let (stamp, _) = hashes.files[&file];
        hashes.files.insert(file.clone(), (stamp, "remembered".into()));
        assert_eq!(hashes.sha256(&file).unwrap(), "remembered");

        std::fs::write(&file, "two").unwrap();
        assert_eq!(hashes.sha256(&file).unwrap(), sha256_bytes(b"two"));
        let moved = data.join("moved.bin");
        std::fs::write(&moved, "one").unwrap();
        age(&moved, 7200);
        std::fs::rename(&moved, &file).unwrap();
        assert_eq!(hashes.sha256(&file).unwrap(), sha256_bytes(b"one"));

        hashes.wrote(&file, &sha256_bytes(b"one"));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(hashes.sha256_opt(&file).unwrap(), None);
        hashes.save();
        assert!(Hashes::load(&data).files.is_empty());
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn many_files_hashed_at_once_get_the_digests_hashing_each_gives() {
        let data = std::env::temp_dir().join(format!("swofty-hashes-all-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        std::fs::create_dir_all(&data).unwrap();
        let files: Vec<PathBuf> = (0..150).map(|i| data.join(format!("{i:04}.bin"))).collect();
        for (i, file) in files.iter().enumerate() {
            std::fs::write(file, i.to_string()).unwrap();
            age(file, 3600);
        }
        let want = |i: usize| sha256_bytes(i.to_string().as_bytes());
        let mut hashes = Hashes::load(&data);
        hashes.sha256(&files[7]).unwrap();
        // One file is asked for twice, and one holds something else than when it was hashed.
        std::fs::write(&files[7], "changed").unwrap();
        let mut asked: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
        asked.push(&files[3]);
        let got = hashes.sha256_all(&asked).unwrap();
        for (i, sha) in got.iter().enumerate().take(files.len()).filter(|(i, _)| *i != 7) {
            assert_eq!(*sha, want(i), "{i}");
        }
        assert_eq!((&got[7], &got[150]), (&sha256_bytes(b"changed"), &want(3)));
        assert_eq!(hashes.files.len(), files.len());
        for (_, sha) in hashes.files.values_mut() {
            *sha = "kept".into();
        }
        assert!(hashes.sha256_all(&asked).unwrap().iter().all(|sha| sha == "kept"));

        std::fs::remove_file(&files[20]).unwrap();
        std::fs::remove_file(&files[90]).unwrap();
        let err = Hashes::default().sha256_all(&asked).unwrap_err().to_string();
        assert!(err.contains("0020.bin"), "{err}");
        std::fs::remove_dir_all(&data).ok();
    }

    /// A build's folder with a link to the file `kept` in the cache, as each build makes one of its own.
    fn linked_by_build(data: &Path, kept: &Path, build: usize) -> PathBuf {
        let placed = data.join(format!("build{build}")).join("ring.erp");
        std::fs::create_dir_all(placed.parent().unwrap()).unwrap();
        std::fs::hard_link(kept, &placed).unwrap();
        placed
    }

    #[test]
    fn a_file_the_next_build_links_again_is_not_read_again() {
        let data = std::env::temp_dir().join(format!("swofty-hashes-links-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        std::fs::create_dir_all(&data).unwrap();
        let kept = data.join("kept.erp");
        std::fs::write(&kept, "one").unwrap();
        age(&kept, 3600);

        let first = linked_by_build(&data, &kept, 1);
        let mut hashes = Hashes::load(&data);
        assert_eq!(hashes.sha256_all(&[&first]).unwrap(), [sha256_bytes(b"one")]);
        // The install records the file it linked into the game folder and the one it linked from.
        hashes.wrote(&first, "known");
        hashes.save();

        // The next build takes the first one's folder away.
        std::fs::remove_file(&first).unwrap();
        let second = linked_by_build(&data, &kept, 2);
        let mut hashes = Hashes::load(&data);
        assert_eq!(hashes.sha256_all(&[&second]).unwrap(), ["known"]);
        hashes.save();
        let mut hashes = Hashes::load(&data);
        assert_eq!(hashes.files.keys().collect::<Vec<_>>(), [&second]);

        // A copy with the same size and times is another file, and so is one written since.
        let copied = data.join("copied.erp");
        std::fs::write(&copied, "two").unwrap();
        let at = std::fs::metadata(&kept).unwrap().modified().unwrap();
        let file = std::fs::File::options().write(true).open(&copied).unwrap();
        file.set_modified(at).unwrap();
        assert_eq!(hashes.sha256_all(&[&copied]).unwrap(), [sha256_bytes(b"two")]);
        std::fs::remove_file(&second).unwrap();
        std::fs::write(&kept, "three").unwrap();
        let third = linked_by_build(&data, &kept, 3);
        assert_eq!(hashes.sha256_all(&[&third]).unwrap(), [sha256_bytes(b"three")]);
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn a_file_with_one_link_is_known_by_its_number_only_on_windows() {
        let data = std::env::temp_dir().join(format!("swofty-hashes-single-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        std::fs::create_dir_all(&data).unwrap();
        let (file, moved) = (data.join("f.bin"), data.join("moved.bin"));
        std::fs::write(&file, "one").unwrap();
        age(&file, 3600);
        let mut hashes = Hashes::load(&data);
        hashes.sha256_all(&[&file]).unwrap();
        hashes.wrote(&file, "known");
        std::fs::rename(&file, &moved).unwrap();
        let want = match cfg!(windows) {
            true => "known".to_owned(),
            false => sha256_bytes(b"one"),
        };
        assert_eq!(hashes.sha256_all(&[&moved]).unwrap(), [want]);
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn digests_kept_without_a_file_number_still_count() {
        let data = std::env::temp_dir().join(format!("swofty-hashes-older-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        std::fs::create_dir_all(&data).unwrap();
        let file = data.join("f.bin");
        std::fs::write(&file, "one").unwrap();
        age(&file, 3600);
        let mut hashes = Hashes::load(&data);
        hashes.wrote(&file, "known");
        hashes.save();
        let written = std::fs::read_to_string(data.join(HASHES_FILE)).unwrap();
        assert!(!written.contains("\"id\""), "{written}");
        assert_eq!(Hashes::load(&data).sha256_all(&[&file]).unwrap(), ["known"]);
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn saving_many_digests_drops_exactly_the_changed_and_missing_files() {
        let data = std::env::temp_dir().join(format!("swofty-hashes-many-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        std::fs::create_dir_all(&data).unwrap();
        let count = FEWEST_EACH * MOST_LOOKING + 7;
        let files: Vec<PathBuf> = (0..count).map(|i| data.join(format!("{i:04}.bin"))).collect();
        let mut hashes = Hashes::load(&data);
        for file in &files {
            std::fs::write(file, "one").unwrap();
            age(file, 3600);
            hashes.sha256(file).unwrap();
        }
        hashes.save();
        assert_eq!(Hashes::load(&data).files.len(), count);

        // None of these is looked up again before the save.
        let mut hashes = Hashes::load(&data);
        let hashed_at = std::fs::metadata(&files[1]).unwrap().modified().unwrap();
        for (i, file) in files.iter().enumerate() {
            match i % 5 {
                0 => std::fs::remove_file(file).unwrap(),
                1 => std::fs::write(file, "longer").unwrap(),
                2 => age(file, 7200),
                _ => {}
            }
        }
        hashes.wrote(&files[3], "again");
        hashes.save();

        let mut hashes = Hashes::load(&data);
        let kept: Vec<&PathBuf> = hashes.files.keys().collect();
        let same: Vec<&PathBuf> = files
            .iter()
            .enumerate()
            .filter(|(i, _)| i % 5 > 2)
            .map(|(_, f)| f)
            .collect();
        assert_eq!(kept, same);
        assert!(hashes.files.iter().all(|(path, (_, sha))| *sha
            == if *path == files[3] {
                "again".into()
            } else {
                sha256_bytes(b"one")
            }));

        // Other bytes with the old size and times: the save in between forgot the old digest.
        std::fs::write(&files[1], "two").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&files[1])
            .unwrap()
            .set_modified(hashed_at)
            .unwrap();
        assert_eq!(hashes.sha256(&files[1]).unwrap(), sha256_bytes(b"two"));
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    #[ignore = "manual benchmark: SWOFTY_BENCH_HASHES names a copy of a state/hashes.json"]
    fn benchmark_saving_the_digests_of_a_large_profile() {
        let kept = PathBuf::from(std::env::var_os("SWOFTY_BENCH_HASHES").expect("SWOFTY_BENCH_HASHES"));
        let mut hashes = Hashes::open(kept);
        hashes.path = std::env::temp_dir().join(format!("swofty-hashes-bench-{}.json", std::process::id()));
        let before = hashes.files.len();
        for _ in 0..5 {
            hashes.dirty = true;
            let start = std::time::Instant::now();
            hashes.save();
            println!(
                "{before} digests, {} kept: {:?}",
                hashes.files.len(),
                start.elapsed()
            );
        }
        std::fs::remove_file(&hashes.path).ok();
    }

    #[test]
    fn switching_copies_hashes_each_exe_once() {
        let root = std::env::temp_dir().join(format!("swofty-exe-hashes-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let (data, steam, ea) = (root.join("data"), root.join("steam"), root.join("ea"));
        for (dir, bytes) in [(&steam, &b"MZ steam"[..]), (&ea, &b"MZ ea"[..])] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(crate::GAME_EXE), bytes).unwrap();
        }
        let hashed = std::cell::RefCell::new(Vec::new());
        let detect = |dir: &Path| {
            Identity::detect_cached_with(&data, dir, None, |exe| {
                hashed.borrow_mut().push(exe.to_path_buf());
                sha256_file(exe)
            })
            .unwrap()
        };
        let keys: Vec<String> = [&steam, &ea, &steam, &ea, &steam].map(|d| detect(d).key()).into();
        assert_eq!(
            *hashed.borrow(),
            [steam.join(crate::GAME_EXE), ea.join(crate::GAME_EXE)]
        );
        assert_eq!(keys[0], format!("exe-{0}-{0}", &sha256_bytes(b"MZ steam")[..12]));
        assert_eq!((&keys[0], &keys[1]), (&keys[2], &keys[3]));
        assert_ne!(keys[0], keys[1]);

        std::fs::write(ea.join(crate::GAME_EXE), b"MZ ea, updated").unwrap();
        assert_eq!(detect(&ea).exe_sha256, sha256_bytes(b"MZ ea, updated"));
        assert_eq!(detect(&steam).exe_sha256, sha256_bytes(b"MZ steam"));
        assert_eq!(hashed.borrow().len(), 3);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn keeps_the_single_exe_digest_an_older_launcher_saved() {
        let root = std::env::temp_dir().join(format!("swofty-exe-hash-v1-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let (data, game) = (root.join("data"), root.join("game"));
        std::fs::create_dir_all(&game).unwrap();
        let exe = game.join(crate::GAME_EXE);
        std::fs::write(&exe, b"MZ").unwrap();
        let mtime = std::fs::metadata(&exe)
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let stamp = format!("{}|2|{mtime}", exe.display());
        crate::write_json(&data.join(EXE_HASHES_FILE), &(stamp, "a".repeat(64))).unwrap();
        let id = Identity::detect_cached_with(&data, &game, Some(7), |_| panic!("hashed again")).unwrap();
        assert_eq!(id.exe_sha256, "a".repeat(64));
        let saved = ExeHashes::read(&data.join(EXE_HASHES_FILE));
        assert_eq!(saved.keys().collect::<Vec<_>>(), [&exe.display().to_string()]);
        std::fs::remove_dir_all(&root).ok();
    }
}
