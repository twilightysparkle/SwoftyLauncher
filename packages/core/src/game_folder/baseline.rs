use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::parallel::{LOOKING, over_files, readers, try_in_parallel};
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
        if let Some(sha) = self.known(path) {
            return Ok(sha);
        }
        let before = Stamp::of(path);
        let sha = sha256_file(path)?;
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
