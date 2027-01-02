//! A copy of the built overlay on the game's own drive. Hard links cannot
//! cross drives, so when the data folder is on another drive Play links the
//! game folder's files to this copy instead of copying every file again. The
//! copy is kept between sessions and brought up to date before each install.

use std::collections::BTreeMap;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::parallel::{LOOKING, over_files, readers};

/// The folder in the game folder that holds the cache. Not inside the loader
/// folder, which a restore deletes.
pub const DIR: &str = "swofty-cache";
const OVERLAY: &str = "overlay";
const ORIGINALS: &str = "originals";
const INDEX: &str = "index.json";
const PROBE: &str = ".swofty-link-probe";
/// Why a [`sync`] whose `progress` said not to go on failed.
pub const STOPPED: &str = "the build was cancelled";
/// Room left on the game's drive after the cache is filled.
pub const MARGIN: u64 = 2 << 30;
/// Fewer files than this, with fewer bytes than [`LITTLE`] in all, are copied on one thread: more would gain nothing
/// that anyone notices.
const FEW: usize = 128;
const LITTLE: u64 = 64 << 20;
/// How often the index is saved while files are copied, so that a process ended in the middle keeps what it copied.
const SAVE_EVERY: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    len: u64,
    modified: u128,
}

/// What a sync did, and where each overlay file is in the cache.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Synced {
    pub copied: usize,
    pub reused: usize,
    pub removed: usize,
    /// The bytes of the files copied.
    pub bytes: u64,
    pub files: BTreeMap<String, PathBuf>,
}

pub fn dir(game: &Path) -> PathBuf {
    game.join(DIR)
}

pub fn root(game: &Path) -> PathBuf {
    dir(game).join(OVERLAY)
}

/// The folder an install moves the game files it replaces into, each named by
/// its SHA-256, so the rollback renames them back instead of copying them from
/// the backup.
pub fn originals(game: &Path) -> PathBuf {
    dir(game).join(ORIGINALS)
}

fn index_path(game: &Path) -> PathBuf {
    dir(game).join(INDEX)
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(Stamp {
        len: meta.len(),
        modified,
    })
}

/// A cached file: the source it was copied from, that source's stamp, the
/// copy as written, and the SHA-256 the install named for it. A copy the game
/// wrote through its link no longer matches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    from: PathBuf,
    source: Stamp,
    copy: Stamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
}

/// A file the cache should hold: its game path, the file that goes there, and that file's SHA-256 when the
/// caller knows it.
pub type Wanted<'a> = (&'a str, &'a Path, Option<&'a str>);

fn load(game: &Path) -> BTreeMap<String, Kept> {
    std::fs::read(index_path(game))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save(game: &Path, index: &BTreeMap<String, Kept>) -> std::io::Result<()> {
    let path = index_path(game);
    std::fs::create_dir_all(dir(game))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(&serde_json::to_vec(index).unwrap_or_default())?;
        f.sync_all()
    })?;
    std::fs::rename(&tmp, &path)
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            files(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn prune_empty(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            prune_empty(&e.path());
            std::fs::remove_dir(e.path()).ok();
        }
    }
}

/// The files in the cache at `cache` whose game path `wanted` does not take.
fn unwanted(cache: &Path, wanted: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut present = Vec::new();
    files(cache, &mut present);
    present.retain(|path| {
        !path
            .strip_prefix(cache)
            .is_ok_and(|r| wanted(r.to_string_lossy().replace('\\', "/").as_str()))
    });
    present
}

/// Whether the cached copy `kept`, whose file is stamped `copy`, can stay for `src` stamped `now`: the copy
/// is untouched since it was written, and was copied from `src` as it is now or holds the SHA-256 `sha`
/// names for it.
fn keeps(
    kept: &Kept,
    copy: Option<Stamp>,
    src: &Path,
    now: Stamp,
    sha: impl FnOnce() -> Option<String>,
) -> bool {
    copy == Some(kept.copy)
        && ((kept.from == src && kept.source == now)
            || kept.sha256.as_ref().is_some_and(|k| sha().as_ref() == Some(k)))
}

/// What a [`sync`] does on the game's drive: the bytes it copies into the cache, and the bytes of the cached
/// files it deletes before it checks the free space.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Pending {
    pub copies: u64,
    pub frees: u64,
}

impl Pending {
    /// The free space the game's drive needs for the files Play hands the sync: what the sync copies plus
    /// [`MARGIN`], or `copying` when copying those files straight into the game folder, as Play does when the
    /// sync fails, needs less; less what the sync deletes before either.
    pub fn need(self, copying: u64) -> u64 {
        self.copies
            .saturating_add(MARGIN)
            .min(copying)
            .saturating_sub(self.frees)
    }
}

/// What a [`sync`] of `sources` would do, by the same stamps and SHA-256s, without changing anything.
/// `sha` names the SHA-256 of each source it is given, in their order, or None for one it can't read. It is asked
/// once, for all the sources whose cached copy came from another source and may hold the same bytes, so it can read
/// several at once, and not at all when there are none.
pub fn pending(
    game: &Path,
    sources: &[(&str, &Path)],
    sha: &mut dyn FnMut(&[&Path]) -> Vec<Option<String>>,
) -> Pending {
    let cache = root(game);
    let wanted: BTreeMap<&str, &Path> = sources.iter().copied().collect();
    let frees = unwanted(&cache, |rel| wanted.contains_key(rel))
        .iter()
        .map(|p| std::fs::metadata(p).map_or(0, |m| m.len()))
        .sum();
    let index = load(game);
    let files: Vec<_> = wanted.into_iter().collect();
    let stamps = over_files(&files, LOOKING, |(k, src)| {
        (stamp(src), index.get(*k).and_then(|_| stamp(&cache.join(k))))
    });
    let mut copies = 0;
    let (mut unsure, mut held) = (Vec::new(), Vec::new());
    for ((k, src), (now, copy)) in files.iter().zip(stamps) {
        let Some(now) = now else { continue };
        let mut asks = false;
        let stays = index.get(*k).is_some_and(|i| {
            keeps(i, copy, src, now, || {
                asks = true;
                None
            })
        });
        if asks {
            unsure.push(*src);
            held.push((&index[*k].sha256, now.len));
        } else if !stays {
            copies += now.len;
        }
    }
    if !unsure.is_empty() {
        copies += sha(&unsure)
            .iter()
            .zip(held)
            .filter(|(sha, (kept, _))| sha != kept)
            .map(|(_, (_, len))| len)
            .sum::<u64>();
    }
    Pending { copies, frees }
}

/// A file to copy into the cache: its game path, its source as it was stamped, and the SHA-256 it is named with.
struct Todo<'a> {
    key: &'a str,
    src: &'a Path,
    sha: Option<&'a str>,
    now: Stamp,
}

/// How many threads copy `todo` into the cache in `game`.
fn copiers(game: &Path, todo: &[Todo<'_>]) -> usize {
    if todo.len() < FEW && todo.iter().map(|t| t.now.len).sum::<u64>() < LITTLE {
        return 1;
    }
    let sources = todo.iter().filter_map(|t| t.src.parent());
    readers(std::iter::once(root(game).as_path()).chain(sources))
}

/// Whether two of `todo` differ only in case. Windows takes them for one file, so they must not be copied at the
/// same time.
fn clash(todo: &[Todo<'_>]) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    !todo.iter().all(|t| seen.insert(t.key.to_uppercase()))
}

/// Copies one file into the cache at `cache`; what the index says of it.
fn copy_one(cache: &Path, todo: &Todo<'_>) -> Result<Kept, String> {
    let Todo { key, src, sha, now } = *todo;
    let at = cache.join(key);
    let sha256 = sha.filter(|_| stamp(src) == Some(now)).map(str::to_owned);
    let made = at
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| copy_checked(src, &at, sha256.as_deref()));
    let copy = stamp(&at);
    let Some(copy) = copy.filter(|_| made.is_ok()) else {
        let why = made.err().map_or("it is missing".to_owned(), |e| e.to_string());
        return Err(format!("cannot copy {}: {why}", src.display()));
    };
    Ok(Kept {
        from: src.to_path_buf(),
        source: now,
        copy,
        sha256,
    })
}

/// Has `copy` copy each of `todo` into the cache on up to `threads` threads, which start the files in their order. `took` is
/// handed each finished copy on the caller's thread and says whether to go on. Once it says no, or a copy fails, no
/// other file is started, but the ones being copied are finished and handed over too. Fails with [`STOPPED`] or
/// the error of the first file that failed, in the order of `todo`. A panic in `copy` ends it the same way, and is then
/// the caller's.
fn copy_all(
    todo: &[Todo<'_>],
    threads: usize,
    copy: &(dyn Fn(&Todo<'_>) -> Result<Kept, String> + Sync),
    took: &mut dyn FnMut(&Todo<'_>, Kept) -> bool,
) -> Result<(), String> {
    let threads = threads.min(todo.len());
    if threads < 2 || clash(todo) {
        for item in todo {
            if !took(item, copy(item)?) {
                return Err(STOPPED.to_owned());
            }
        }
        return Ok(());
    }
    // Set past the last file to start no more. Every file before one that was started was started too, so the first
    // failure in order is always among the ones that come back.
    let next = AtomicUsize::new(0);
    let end = || next.store(todo.len(), Ordering::Relaxed);
    // Nothing is buffered: a thread starts another file only once its last one was received, so a stop leaves at most
    // one file for each thread to finish.
    let (tx, rx) = mpsc::sync_channel(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            let (tx, next, end) = (tx.clone(), &next, &end);
            s.spawn(move || {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = todo.get(n) else { return };
                    let made = catch_unwind(AssertUnwindSafe(|| copy(item))).unwrap_or_else(|why| {
                        end();
                        resume_unwind(why)
                    });
                    if made.is_err() {
                        end();
                    }
                    if tx.send((n, made)).is_err() {
                        return;
                    }
                }
            });
        }
        drop(tx);
        let mut stopped = false;
        let mut failed: Option<(usize, String)> = None;
        // By value, so a panic in `took` drops it, which ends the threads.
        for (n, made) in rx {
            match made {
                Ok(kept) => {
                    if !took(&todo[n], kept) {
                        stopped = true;
                        end();
                    }
                }
                Err(why) if failed.as_ref().is_none_or(|(first, _)| n < *first) => failed = Some((n, why)),
                Err(_) => {}
            }
        }
        match failed {
            _ if stopped => Err(STOPPED.to_owned()),
            Some((_, why)) => Err(why),
            None => Ok(()),
        }
    })
}

/// Brings the cache in `game` up to date with `sources`: copies the files that
/// are new, come from another source, or whose size or modified time changed,
/// unless the cached copy is untouched since it was written and holds the
/// SHA-256 the source is named with, as a rebuild that wrote the same bytes
/// again does. Leaves the rest, and deletes what the overlay no longer has. Fails
/// with the reason when the game's drive hasn't room for what is left to copy
/// plus `MARGIN`, a copy fails, or `progress`, told the files copied and to copy after each one, says not to go on;
/// the cache then holds what was copied. The index is saved as the copies come in, so a sync whose process is ended
/// leaves most of them for the next one.
pub fn sync(
    game: &Path,
    sources: &[Wanted<'_>],
    free_space: fn(&Path) -> Option<u64>,
    progress: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<Synced, String> {
    sync_on(game, sources, free_space, &|todo| copiers(game, todo), progress)
}

/// [`sync`] with the copies on as many threads as `threads` says for them.
fn sync_on(
    game: &Path,
    sources: &[Wanted<'_>],
    free_space: fn(&Path) -> Option<u64>,
    threads: &dyn Fn(&[Todo<'_>]) -> usize,
    progress: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<Synced, String> {
    sync_saving(game, sources, free_space, threads, SAVE_EVERY, progress)
}

/// [`sync_on`] with the index saved every `every` while the files are copied.
fn sync_saving(
    game: &Path,
    sources: &[Wanted<'_>],
    free_space: fn(&Path) -> Option<u64>,
    threads: &dyn Fn(&[Todo<'_>]) -> usize,
    every: Duration,
    progress: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<Synced, String> {
    let cache = root(game);
    let wanted: BTreeMap<&str, (&Path, Option<&str>)> = sources
        .iter()
        .map(|(rel, src, sha)| (*rel, (*src, *sha)))
        .collect();
    let mut out = Synced::default();
    for path in unwanted(&cache, |rel| wanted.contains_key(rel)) {
        if std::fs::remove_file(&path).is_ok() {
            out.removed += 1;
        }
    }
    prune_empty(&cache);
    let mut index = load(game);
    index.retain(|k, _| wanted.contains_key(k.as_str()));
    let mut todo = Vec::new();
    let files: Vec<_> = wanted.iter().collect();
    let looked = over_files(&files, LOOKING, |(k, (src, _))| {
        let at = cache.join(k);
        let whole = index.contains_key(**k) && crate::durable::damaged(&at).is_none();
        (stamp(src), stamp(&at), whole)
    });
    for ((k, (src, sha)), (now, copy, whole)) in files.into_iter().zip(looked) {
        let now = now.ok_or_else(|| format!("cannot read {}", src.display()))?;
        let at = cache.join(k);
        match index
            .get_mut(*k)
            .filter(|i| keeps(i, copy, src, now, || sha.map(str::to_owned)))
            .filter(|_| !data_file(k) || sha.is_none_or(|want| holds(&at, want)))
            .filter(|_| whole)
        {
            Some(i) => {
                i.from = src.to_path_buf();
                i.source = now;
                out.reused += 1;
                out.files.insert((*k).to_owned(), at);
            }
            None => {
                index.remove(*k);
                todo.push(Todo {
                    key: k,
                    src,
                    sha: *sha,
                    now,
                });
            }
        }
    }
    let need: u64 = todo.iter().map(|t| t.now.len).sum();
    if let Some(free) = free_space(game)
        && free < need.saturating_add(MARGIN)
    {
        save(game, &index).ok();
        return Err(format!(
            "the game drive has {} MB free and the cache needs {} MB more, plus {} MB to spare",
            free >> 20,
            need >> 20,
            MARGIN >> 20
        ));
    }
    let mut going = true;
    let mut saved = Instant::now();
    let copy = |item: &Todo<'_>| copy_one(&cache, item);
    let copied = copy_all(&todo, threads(&todo), &copy, &mut |item, kept| {
        index.insert(item.key.to_owned(), kept);
        out.files.insert(item.key.to_owned(), cache.join(item.key));
        out.copied += 1;
        out.bytes += item.now.len;
        if saved.elapsed() >= every {
            save(game, &index).ok();
            saved = Instant::now();
        }
        going = going && progress(out.copied, todo.len());
        going
    });
    if let Err(why) = copied {
        save(game, &index).ok();
        return Err(why);
    }
    save(game, &index).map_err(|e| format!("cannot write the cache index: {e}"))?;
    Ok(out)
}

fn data_file(path: impl AsRef<Path>) -> bool {
    path.as_ref()
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("json"))
}

fn holds(path: &Path, sha: &str) -> bool {
    crate::game_folder::baseline::sha256_file(path).is_ok_and(|got| got == sha)
}

/// Copies `src` to `at`, and copies it once more when the copy is not the source's size or, for an archive or a
/// JSON file whose SHA-256 `sha` names, not its bytes; a copy that is still not the source fails. The game takes an archive
/// that differs from the one built for it into a decompression loop it never leaves.
fn copy_checked(src: &Path, at: &Path, sha: Option<&str>) -> std::io::Result<()> {
    let intact = || {
        let size =
            std::fs::metadata(src).ok().map(|m| m.len()) == std::fs::metadata(at).ok().map(|m| m.len());
        let bytes = match sha {
            Some(want) if at.extension().is_some_and(|x| x == "erp") || data_file(at) => holds(at, want),
            _ => true,
        };
        size && bytes
    };
    for _ in 0..2 {
        crate::install::copy_replacing(src, at)?;
        // The index says this copy is whole, and no later sync reads it through again.
        crate::sync_file(at).map_err(std::io::Error::other)?;
        if intact() {
            return Ok(());
        }
    }
    std::fs::remove_file(at).ok();
    Err(std::io::Error::other(
        "the copy on the game drive differs from the file it was copied from, twice",
    ))
}

/// Why the drive holding `game` cannot hard link, found by linking a file written there; `None` when it can,
/// or when no file can be written to try it.
pub fn unlinkable(game: &Path) -> Option<String> {
    let (file, link) = (game.join(PROBE), game.join(format!("{PROBE}-link")));
    std::fs::remove_file(&link).ok();
    std::fs::write(&file, []).ok()?;
    let why = std::fs::hard_link(&file, &link).err();
    std::fs::remove_file(&link).ok();
    std::fs::remove_file(&file).ok();
    why.map(|e| e.to_string())
}

/// Deletes the cached copies, keeping the originals an install moved aside; the bytes they held. What can't be
/// deleted stays, and nothing fails for it.
pub fn discard(game: &Path) -> u64 {
    let overlay = root(game);
    let held = crate::data::space::dir_size(&overlay);
    std::fs::remove_file(index_path(game)).ok();
    std::fs::remove_file(index_path(game).with_extension("json.tmp")).ok();
    if overlay.is_symlink() {
        std::fs::remove_file(&overlay)
            .or_else(|_| std::fs::remove_dir(&overlay))
            .ok();
        std::fs::remove_dir(dir(game)).ok();
        return held;
    }
    for path in unwanted(&overlay, |_| false) {
        crate::clear_readonly(&path);
        std::fs::remove_file(&path).ok();
    }
    prune_empty(&overlay);
    std::fs::remove_dir(&overlay).ok();
    std::fs::remove_dir(dir(game)).ok();
    held.saturating_sub(crate::data::space::dir_size(&overlay))
}

/// The bytes of the cached copies, without the originals kept beside them.
pub fn size(game: &Path) -> u64 {
    crate::data::space::dir_size(&root(game))
}

/// Whether `a` and `b` are on different volumes, when both are known.
pub fn apart(
    a: Option<crate::platform::disk::Volume>,
    b: Option<crate::platform::disk::Volume>,
) -> Option<bool> {
    Some(a?.id != b?.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("swofty-linkcache-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    fn roomy(_: &Path) -> Option<u64> {
        Some(1 << 40)
    }

    fn run(built: &Path, game: &Path, rels: &[&str]) -> Result<Synced, String> {
        let srcs: Vec<PathBuf> = rels.iter().map(|r| built.join(r)).collect();
        let refs: Vec<Wanted> = rels
            .iter()
            .copied()
            .zip(srcs.iter().map(|p| p.as_path()))
            .map(|(rel, src)| (rel, src, None))
            .collect();
        sync(game, &refs, roomy, &mut |_, _| true)
    }

    #[test]
    fn discarding_the_copies_keeps_the_originals_and_everything_else_in_the_game_folder() {
        let game = tmp("discard");
        let kept = [
            originals(&game).join("0123abcd"),
            game.join("swofty/addons/some.addon/addon.json"),
            game.join("2025_asset_groups/game.bin"),
        ];
        for path in &kept {
            put(path, "keep me");
        }
        put(&root(&game).join("2025_asset_groups/game.bin"), "copy");
        put(&index_path(&game), "{}");
        assert_eq!(discard(&game), "copy".len() as u64);
        for path in &kept {
            assert_eq!(
                std::fs::read_to_string(path).unwrap(),
                "keep me",
                "{}",
                path.display()
            );
        }
        assert!(!root(&game).exists());
        assert!(!index_path(&game).exists());
        std::fs::remove_dir_all(&game).ok();
    }

    #[cfg(unix)]
    #[test]
    fn discarding_a_linked_overlay_removes_the_link_and_leaves_what_it_points_at() {
        let game = tmp("discard-linked");
        let elsewhere = tmp("discard-linked-target");
        put(&elsewhere.join("inside/mine.bin"), "keep me");
        std::fs::create_dir_all(dir(&game)).unwrap();
        std::os::unix::fs::symlink(&elsewhere, root(&game)).unwrap();
        assert_eq!(discard(&game), 0);
        assert_eq!(
            std::fs::read_to_string(elsewhere.join("inside/mine.bin")).unwrap(),
            "keep me"
        );
        assert!(std::fs::symlink_metadata(root(&game)).is_err());
        std::fs::remove_dir_all(&game).ok();
        std::fs::remove_dir_all(&elsewhere).ok();
    }

    #[test]
    fn a_copied_archive_that_is_not_the_bytes_its_digest_names_is_refused_and_removed() {
        use sha2::{Digest, Sha256};
        let root = tmp("checked");
        put(&root.join("a/screens.erp"), "archive bytes");
        let want: String = Sha256::digest(b"archive bytes")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let at = root.join("b/screens.erp");
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        copy_checked(&root.join("a/screens.erp"), &at, Some(&want)).unwrap();
        assert_eq!(std::fs::read(&at).unwrap(), b"archive bytes");
        let err = copy_checked(&root.join("a/screens.erp"), &at, Some("00")).unwrap_err();
        assert!(err.to_string().contains("differs"), "{err}");
        assert!(!at.exists());
        put(&root.join("a/other.bin"), "x");
        copy_checked(&root.join("a/other.bin"), &root.join("b/other.bin"), Some("00")).unwrap();
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn new_files_are_copied_and_unchanged_ones_reused() {
        let root = tmp("new");
        let (built, game) = (root.join("data/cache/overlay/p"), root.join("game"));
        put(&built.join("a.bin"), "one");
        put(&built.join("sub/b.bin"), "two");
        let first = run(&built, &game, &["a.bin", "sub/b.bin"]).unwrap();
        assert_eq!((first.copied, first.reused, first.removed), (2, 0, 0));
        assert!(first.bytes > 0);
        let again = run(&built, &game, &["a.bin", "sub/b.bin"]).unwrap();
        assert_eq!((again.copied, again.reused, again.bytes), (0, 2, 0));
        let at = &again.files["sub/b.bin"];
        assert_eq!(at, &root_of(&game).join("sub/b.bin"));
        assert_eq!(std::fs::read_to_string(at).unwrap(), "two");
        std::fs::remove_dir_all(&root).ok();
    }

    fn root_of(game: &Path) -> PathBuf {
        super::root(game)
    }

    #[test]
    fn a_changed_file_is_copied_again() {
        let root = tmp("changed");
        let (built, game) = (root.join("built"), root.join("game"));
        put(&built.join("a.bin"), "one");
        put(&built.join("b.bin"), "keep");
        run(&built, &game, &["a.bin", "b.bin"]).unwrap();
        put(&built.join("a.bin"), "three");
        let s = run(&built, &game, &["a.bin", "b.bin"]).unwrap();
        assert_eq!((s.copied, s.reused), (1, 1));
        assert_eq!(
            std::fs::read_to_string(root_of(&game).join("a.bin")).unwrap(),
            "three"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_file_from_another_source_is_copied_again() {
        let root = tmp("source");
        let game = root.join("game");
        let (a, b) = (root.join("a/db.bin"), root.join("b/db.bin"));
        put(&a, "db-A");
        put(&b, "db-B");
        let when = std::fs::metadata(&a).unwrap().modified().unwrap();
        std::fs::File::options()
            .write(true)
            .open(&b)
            .unwrap()
            .set_modified(when)
            .unwrap();
        sync(&game, &[("db.bin", a.as_path(), None)], roomy, &mut |_, _| true).unwrap();
        let s = sync(&game, &[("db.bin", b.as_path(), None)], roomy, &mut |_, _| true).unwrap();
        assert_eq!((s.copied, s.reused), (1, 0));
        assert_eq!(
            std::fs::read_to_string(root_of(&game).join("db.bin")).unwrap(),
            "db-B"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_file_the_overlay_no_longer_has_is_deleted() {
        let root = tmp("stale");
        let (built, game) = (root.join("built"), root.join("game"));
        put(&built.join("a.bin"), "one");
        put(&built.join("dir/b.bin"), "two");
        run(&built, &game, &["a.bin", "dir/b.bin"]).unwrap();
        let s = run(&built, &game, &["a.bin"]).unwrap();
        assert_eq!((s.copied, s.reused, s.removed), (0, 1, 1));
        assert!(!root_of(&game).join("dir/b.bin").exists());
        assert!(!root_of(&game).join("dir").exists());
        assert!(root_of(&game).join("a.bin").exists());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_cache_file_the_game_wrote_through_its_link_is_copied_again() {
        let root = tmp("written");
        let (built, game) = (root.join("built"), root.join("game"));
        put(&built.join("a.bin"), "one");
        run(&built, &game, &["a.bin"]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        put(&root_of(&game).join("a.bin"), "two");
        let s = run(&built, &game, &["a.bin"]).unwrap();
        assert_eq!((s.copied, s.reused), (1, 0));
        assert_eq!(
            std::fs::read_to_string(root_of(&game).join("a.bin")).unwrap(),
            "one"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_damaged_cache_file_is_copied_again() {
        let root = tmp("damaged");
        let (built, game) = (root.join("built"), root.join("game"));
        put(&built.join("a.bin"), "one");
        run(&built, &game, &["a.bin"]).unwrap();
        std::fs::remove_file(root_of(&game).join("a.bin")).unwrap();
        let s = run(&built, &game, &["a.bin"]).unwrap();
        assert_eq!((s.copied, s.reused), (1, 0));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_zeroed_archive_with_its_size_and_write_time_is_copied_again() {
        let root = tmp("zeroed");
        let (built, game) = (root.join("built"), root.join("game"));
        put(&built.join("a.erp"), "archive bytes");
        run(&built, &game, &["a.erp"]).unwrap();
        let at = root_of(&game).join("a.erp");
        crate::durable::tests::zero_in_place(&at, 0);
        let s = run(&built, &game, &["a.erp"]).unwrap();
        assert_eq!((s.copied, s.reused), (1, 0));
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "archive bytes");
        std::fs::remove_dir_all(&root).ok();
    }

    fn sha(body: &str) -> String {
        crate::game_folder::baseline::sha256_bytes(body.as_bytes())
    }

    #[test]
    fn a_rebuild_that_wrote_the_same_bytes_elsewhere_copies_nothing() {
        let root = tmp("same-bytes");
        let game = root.join("game");
        let (a, b) = (root.join("overlay/aaaa"), root.join("overlay/bbbb"));
        for dir in [&a, &b] {
            put(&dir.join("db.bin"), "database");
            put(&dir.join("ui/menu.erp"), "menus");
        }
        put(&b.join("new.bin"), "new");
        let wanted = |dir: &Path, rels: &[(&'static str, &'static str)]| -> Vec<(String, PathBuf, String)> {
            rels.iter()
                .map(|(rel, body)| ((*rel).to_owned(), dir.join(rel), sha(body)))
                .collect()
        };
        let call = |w: Vec<(String, PathBuf, String)>| {
            let v: Vec<Wanted> = w
                .iter()
                .map(|(rel, src, sha)| (rel.as_str(), src.as_path(), Some(sha.as_str())))
                .collect();
            sync(&game, &v, roomy, &mut |_, _| true).unwrap()
        };
        let first = call(wanted(&a, &[("db.bin", "database"), ("ui/menu.erp", "menus")]));
        assert_eq!((first.copied, first.reused), (2, 0));
        let second = call(wanted(
            &b,
            &[
                ("db.bin", "database"),
                ("ui/menu.erp", "menus"),
                ("new.bin", "new"),
            ],
        ));
        assert_eq!((second.copied, second.reused), (1, 2));
        let third = call(wanted(
            &b,
            &[
                ("db.bin", "database"),
                ("ui/menu.erp", "menus"),
                ("new.bin", "new"),
            ],
        ));
        assert_eq!((third.copied, third.reused), (0, 3));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_stopped_copy_ends_after_its_file_and_the_next_one_goes_on_from_there() {
        let root = tmp("stopped");
        let game = root.join("game");
        let srcs: Vec<PathBuf> = ["a.bin", "b.bin", "c.bin"]
            .iter()
            .map(|n| root.join("built").join(n))
            .collect();
        for src in &srcs {
            put(src, "body");
        }
        let wanted: Vec<Wanted> = ["a.bin", "b.bin", "c.bin"]
            .into_iter()
            .zip(&srcs)
            .map(|(rel, src)| (rel, src.as_path(), None))
            .collect();
        let mut told = Vec::new();
        let err = sync(&game, &wanted, roomy, &mut |done, total| {
            told.push((done, total));
            done < 2
        })
        .unwrap_err();
        assert_eq!(err, STOPPED);
        assert_eq!(told, [(1, 3), (2, 3)]);
        assert!(!root_of(&game).join("c.bin").exists());
        let s = sync(&game, &wanted, roomy, &mut |_, _| true).unwrap();
        assert_eq!((s.copied, s.reused), (1, 2));
    }

    #[test]
    fn a_copy_that_never_returns_leaves_its_finished_files_in_the_index() {
        let root = tmp("ended");
        let game = root.join("game");
        let files = built(&root, 5);
        let mut progress = |done: usize, _: usize| {
            if done == 3 {
                resume_unwind(Box::new("the process ends"));
            }
            true
        };
        let ended = catch_unwind(AssertUnwindSafe(|| {
            sync_saving(
                &game,
                &wanted(&files),
                roomy,
                &|_| 1,
                Duration::ZERO,
                &mut progress,
            )
        }));
        assert!(ended.is_err());
        check_index(&game);
        assert_eq!(load(&game).len(), 3);
        let s = sync(&game, &wanted(&files), roomy, &mut |_, _| true).unwrap();
        assert_eq!((s.copied, s.reused), (2, 3));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_named_digest_never_keeps_a_copy_that_differs_or_was_written_through_its_link() {
        let root = tmp("digest-guard");
        let game = root.join("game");
        let (a, b) = (root.join("a/db.bin"), root.join("b/db.bin"));
        put(&a, "db-A");
        put(&b, "db-B");
        let (sha_a, sha_b) = (sha("db-A"), sha("db-B"));
        sync(
            &game,
            &[("db.bin", a.as_path(), Some(&sha_a))],
            roomy,
            &mut |_, _| true,
        )
        .unwrap();
        let s = sync(
            &game,
            &[("db.bin", b.as_path(), Some(&sha_b))],
            roomy,
            &mut |_, _| true,
        )
        .unwrap();
        assert_eq!((s.copied, s.reused), (1, 0));
        assert_eq!(
            std::fs::read_to_string(root_of(&game).join("db.bin")).unwrap(),
            "db-B"
        );

        std::thread::sleep(std::time::Duration::from_millis(30));
        put(&root_of(&game).join("db.bin"), "db-X");
        let s = sync(
            &game,
            &[("db.bin", a.as_path(), Some(&sha_a))],
            roomy,
            &mut |_, _| true,
        )
        .unwrap();
        assert_eq!((s.copied, s.reused), (1, 0));
        std::thread::sleep(std::time::Duration::from_millis(30));
        put(&root_of(&game).join("db.bin"), "db-Y");
        let s = sync(
            &game,
            &[("db.bin", b.as_path(), Some(&sha_a))],
            roomy,
            &mut |_, _| true,
        )
        .unwrap();
        assert_eq!((s.copied, s.reused), (1, 0));
        assert_eq!(
            std::fs::read_to_string(root_of(&game).join("db.bin")).unwrap(),
            "db-B"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn pending_counts_what_a_sync_copies_and_deletes() {
        let root = tmp("pending");
        let (built, game) = (root.join("built"), root.join("game"));
        put(&built.join("a.bin"), "one");
        put(&built.join("sub/b.bin"), "two!");
        let (a, b) = (built.join("a.bin"), built.join("sub/b.bin"));
        let both = [("a.bin", a.as_path()), ("sub/b.bin", b.as_path())];
        let mut unnamed = |srcs: &[&Path]| vec![None; srcs.len()];
        let p = |copies, frees| Pending { copies, frees };
        assert_eq!(pending(&game, &both, &mut unnamed), p(7, 0), "an empty cache");
        run(&built, &game, &["a.bin", "sub/b.bin"]).unwrap();
        assert_eq!(pending(&game, &both, &mut unnamed), p(0, 0), "all cached");
        put(&built.join("a.bin"), "three");
        assert_eq!(pending(&game, &both, &mut unnamed), p(5, 0), "one changed");
        assert_eq!(run(&built, &game, &["a.bin", "sub/b.bin"]).unwrap().copied, 1);
        assert_eq!(
            pending(&game, &both[..1], &mut unnamed),
            p(0, 4),
            "one no longer placed"
        );
        std::thread::sleep(std::time::Duration::from_millis(30));
        put(&root_of(&game).join("a.bin"), "three");
        assert_eq!(
            pending(&game, &both, &mut unnamed),
            p(5, 0),
            "a copy written through its link"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn pending_keeps_the_same_bytes_from_a_rebuild_by_their_digest_and_asks_for_it_only_then() {
        let root = tmp("pending-digest");
        let game = root.join("game");
        let (a, b) = (root.join("a/db.bin"), root.join("b/db.bin"));
        put(&a, "database");
        put(&b, "database");
        let digest = sha("database");
        sync(
            &game,
            &[("db.bin", a.as_path(), Some(&digest))],
            roomy,
            &mut |_, _| true,
        )
        .unwrap();
        let mut asked = Vec::new();
        let mut named = |srcs: &[&Path]| {
            asked.push(srcs.iter().map(|p| p.to_path_buf()).collect::<Vec<_>>());
            vec![Some(digest.clone()); srcs.len()]
        };
        assert_eq!(pending(&game, &[("db.bin", a.as_path())], &mut named).copies, 0);
        assert_eq!(pending(&game, &[("db.bin", b.as_path())], &mut named).copies, 0);
        assert_eq!(asked, [[b.clone()]]);
        let other = sha("another");
        let mut differs = |_: &[&Path]| vec![Some(other.clone())];
        assert_eq!(pending(&game, &[("db.bin", b.as_path())], &mut differs).copies, 8);
        assert_eq!(
            pending(&game, &[("db.bin", b.as_path())], &mut |_| vec![None]).copies,
            8
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn pending_asks_once_for_all_the_digests_it_needs_and_one_that_cannot_be_read_counts_alone() {
        let root = tmp("pending-many");
        let game = root.join("game");
        let rels: Vec<String> = (0..6).map(|n| format!("{n}.bin")).collect();
        let bodies: Vec<String> = (0..6).map(|n| "x".repeat(n + 1)).collect();
        let shas: Vec<String> = bodies.iter().map(|b| sha(b)).collect();
        let at = |dir: &str| -> Vec<PathBuf> { rels.iter().map(|r| root.join(dir).join(r)).collect() };
        let (old, new) = (at("a"), at("b"));
        for ((a, b), body) in old.iter().zip(&new).zip(&bodies) {
            put(a, body);
            put(b, body);
        }
        // The last one isn't cached, and no digest is known for the first one's copy.
        let first: Vec<Wanted> = (0..5)
            .map(|n| {
                let sha = (n > 0).then_some(shas[n].as_str());
                (rels[n].as_str(), old[n].as_path(), sha)
            })
            .collect();
        sync(&game, &first, roomy, &mut |_, _| true).unwrap();
        let mut from: Vec<(&str, &Path)> = rels
            .iter()
            .map(String::as_str)
            .zip(new.iter().map(PathBuf::as_path))
            .collect();
        // This one still comes from where its copy did.
        from[1].1 = &old[1];
        let mut asked = Vec::new();
        let got = pending(&game, &from, &mut |srcs| {
            asked.push(srcs.iter().map(|p| p.to_path_buf()).collect::<Vec<_>>());
            vec![Some(shas[2].clone()), None, Some(shas[4].clone())]
        });
        assert_eq!(asked, [new[2..5].to_vec()]);
        assert_eq!(got.copies, 1 + 4 + 6);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_sync_needs_what_it_copies_plus_the_margin_unless_copying_instead_needs_less() {
        let gb = 1u64 << 30;
        let p = |copies, frees| Pending { copies, frees };
        assert_eq!(p(0, 0).need(14 * gb), MARGIN, "everything cached");
        assert_eq!(p(gb, 0).need(14 * gb), gb + MARGIN, "one file changed");
        assert_eq!(p(14 * gb, 0).need(13 * gb), 13 * gb, "an empty cache");
        assert_eq!(p(gb, 2 * gb).need(14 * gb), gb, "a cached file no longer placed");
        assert_eq!(p(gb, 4 * gb).need(14 * gb), 0);
        assert_eq!(p(0, 0).need(0), 0, "nothing to cache");
    }

    #[test]
    fn too_little_room_on_the_game_drive_fails_and_leaves_the_cache_alone() {
        let root = tmp("space");
        let (built, game) = (root.join("built"), root.join("game"));
        put(&built.join("a.bin"), "one");
        let src = built.join("a.bin");
        let refs = [("a.bin", src.as_path(), None)];
        let err = sync(&game, &refs, |_| Some(MARGIN), &mut |_, _| true).unwrap_err();
        assert!(err.contains("game drive"), "{err}");
        assert!(!root_of(&game).join("a.bin").exists());
        let ok = sync(&game, &refs, |_| Some(MARGIN + 3), &mut |_, _| true).unwrap();
        assert_eq!(ok.copied, 1);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn discarding_the_cache_reports_what_it_held() {
        let root = tmp("discarded");
        let (built, game) = (root.join("built"), root.join("game"));
        put(&built.join("a.bin"), "12345");
        run(&built, &game, &["a.bin"]).unwrap();
        assert!(size(&game) >= 5);
        assert!(discard(&game) >= 5);
        assert!(!dir(&game).exists());
        assert_eq!(discard(&game), 0);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn volumes_are_compared_by_id() {
        let v = |id: &str| {
            Some(crate::platform::disk::Volume {
                id: id.into(),
                name: id.into(),
            })
        };
        assert_eq!(apart(v("1"), v("2")), Some(true));
        assert_eq!(apart(v("1"), v("1")), Some(false));
        assert_eq!(apart(v("1"), None), None);
    }

    #[test]
    fn a_cached_data_file_that_lost_its_bytes_is_copied_again() {
        let dir = tmp("data-lost");
        let src = dir.join("content.json");
        std::fs::write(&src, b"{\"a\":1}").unwrap();
        let sha = crate::game_folder::baseline::sha256_file(&src).unwrap();
        let game = dir.join("game");
        std::fs::create_dir_all(&game).unwrap();
        let wanted: [Wanted<'_>; 1] = [("registry/content.json", &src, Some(&sha))];
        let run = || sync(&game, &wanted, |_| None, &mut |_, _| true).unwrap();
        let at = run().files["registry/content.json"].clone();
        let was = std::fs::metadata(&at).unwrap().modified().unwrap();
        std::fs::write(&at, [0u8; 7]).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&at)
            .unwrap()
            .set_modified(was)
            .unwrap();
        assert_eq!(run().copied, 1);
        assert_eq!(std::fs::read(&at).unwrap(), b"{\"a\":1}");
    }

    /// `count` built files in `root`, some in folders of their own, some named with their digests as the install does.
    fn built(root: &Path, count: usize) -> Vec<(String, PathBuf, Option<String>)> {
        (0..count)
            .map(|n| {
                let kind = ["erp", "json", "bin"][n % 3];
                let rel = format!("{}/{n:04}.{kind}", n % 7);
                let (src, body) = (root.join("built").join(&rel), format!("body of {n}"));
                put(&src, &body);
                (rel, src, (n % 4 != 0).then(|| sha(&body)))
            })
            .collect()
    }

    fn wanted(files: &[(String, PathBuf, Option<String>)]) -> Vec<Wanted<'_>> {
        files
            .iter()
            .map(|(rel, src, sha)| (rel.as_str(), src.as_path(), sha.as_deref()))
            .collect()
    }

    /// Every file under the cache in `game` by its game path. A temporary one would be among them.
    fn cached(game: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut found = Vec::new();
        files(&root_of(game), &mut found);
        found
            .into_iter()
            .map(|path| {
                let rel = path.strip_prefix(root_of(game)).unwrap().to_string_lossy();
                (rel.replace('\\', "/"), std::fs::read(&path).unwrap())
            })
            .collect()
    }

    /// The index lists exactly the files in the cache, each as it is there.
    fn check_index(game: &Path) {
        let index = load(game);
        assert!(index.keys().eq(cached(game).keys()));
        for (key, kept) in &index {
            assert_eq!(stamp(&root_of(game).join(key)), Some(kept.copy), "{key}");
        }
    }

    #[test]
    fn several_threads_make_the_same_cache_as_one() {
        let root = tmp("threads-same");
        let game = root.join("game");
        let files = built(&root, 300);
        let run = |threads: usize| {
            std::fs::remove_dir_all(&game).ok();
            let mut told = Vec::new();
            let synced = sync_on(&game, &wanted(&files), roomy, &|_| threads, &mut |done, total| {
                told.push((done, total));
                true
            })
            .unwrap();
            assert!(told.into_iter().eq((1..=300).map(|n| (n, 300))));
            check_index(&game);
            // When a copy was written differs from run to run.
            let index: Vec<_> = load(&game)
                .into_iter()
                .map(|(k, i)| (k, i.from, i.source, i.copy.len, i.sha256))
                .collect();
            (synced, index, cached(&game))
        };
        let one = run(1);
        assert_eq!((one.0.copied, one.2.len()), (300, 300));
        for threads in [2, 4, 8] {
            assert!(run(threads) == one, "{threads} threads");
        }
        let again = sync_on(&game, &wanted(&files), roomy, &|_| 4, &mut |_, _| true).unwrap();
        assert_eq!((again.copied, again.reused), (0, 300));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_stop_with_several_threads_keeps_every_finished_file() {
        let root = tmp("threads-stopped");
        let game = root.join("game");
        let files = built(&root, 60);
        let mut told = Vec::new();
        let err = sync_on(&game, &wanted(&files), roomy, &|_| 4, &mut |done, total| {
            told.push((done, total));
            done < 10
        })
        .unwrap_err();
        assert_eq!(err, STOPPED);
        assert!(told.into_iter().eq((1..=10).map(|n| (n, 60))));
        check_index(&game);
        let kept = load(&game).len();
        assert!((10..=14).contains(&kept), "{kept}");
        let s = sync_on(&game, &wanted(&files), roomy, &|_| 4, &mut |_, _| true).unwrap();
        assert_eq!((s.copied, s.reused), (60 - kept, kept));
        check_index(&game);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_first_file_that_cannot_be_copied_gives_the_error_and_the_others_stay() {
        let root = tmp("threads-failed");
        let game = root.join("game");
        let mut files = built(&root, 60);
        files.sort();
        // The first takes a while to fail, copied twice for a digest it hasn't; the one after it, a folder, fails at once.
        files[20].0 += ".erp";
        std::fs::write(&files[20].1, vec![7; 4 << 20]).unwrap();
        files[20].2 = Some("00".into());
        std::fs::remove_file(&files[21].1).unwrap();
        std::fs::create_dir(&files[21].1).unwrap();
        let run = |threads: usize| {
            std::fs::remove_dir_all(&game).ok();
            let err = sync_on(&game, &wanted(&files), roomy, &|_| threads, &mut |_, _| true).unwrap_err();
            check_index(&game);
            let index = load(&game);
            assert!(files[..20].iter().all(|(rel, ..)| index.contains_key(rel)));
            assert!(files[20..22].iter().all(|(rel, ..)| !index.contains_key(rel)));
            // Had the failures not ended it, all the other 58 would be there.
            assert!(
                index.len() < 58 && (threads > 1 || index.len() == 20),
                "{}",
                index.len()
            );
            err
        };
        let one = run(1);
        assert!(one.contains(&files[20].1.display().to_string()), "{one}");
        for _ in 0..5 {
            assert_eq!(run(4), one);
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn files_that_differ_only_in_case_are_copied_one_after_the_other() {
        let root = tmp("threads-case");
        let game = root.join("game");
        let mut files = built(&root, 40);
        let clashes = |files: &[(String, PathBuf, Option<String>)]| {
            let todo: Vec<Todo> = wanted(files)
                .into_iter()
                .map(|(key, src, sha)| Todo {
                    key,
                    src,
                    sha,
                    now: stamp(src).unwrap(),
                })
                .collect();
            clash(&todo)
        };
        assert!(!clashes(&files));
        for (n, rel) in ["ui/Menu.bin", "UI/menu.bin"].into_iter().enumerate() {
            let src = root.join(format!("case/{n}.bin"));
            put(&src, rel);
            files.push((rel.to_owned(), src, None));
        }
        assert!(clashes(&files));
        let mut ahead = 0;
        let s = sync_on(&game, &wanted(&files), roomy, &|_| 4, &mut |done, _| {
            // On one thread nothing is copied ahead of what was told.
            ahead += cached(&game).len().saturating_sub(done);
            true
        })
        .unwrap();
        assert_eq!(s.copied, 42);
        assert_eq!(ahead, 0);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_few_small_files_are_copied_on_one_thread_and_a_few_huge_ones_as_the_drives_allow() {
        let game = std::env::temp_dir();
        let todo = |count: usize, len: u64| -> Vec<Todo> {
            let now = Stamp { len, modified: 0 };
            let item = |_| Todo {
                key: "a",
                src: &game,
                sha: None,
                now,
            };
            (0..count).map(item).collect()
        };
        let allowed = readers([game.as_path()]);
        assert_eq!(copiers(&game, &todo(FEW - 1, 1000)), 1);
        assert_eq!(copiers(&game, &todo(FEW, 1000)), allowed);
        assert_eq!(copiers(&game, &todo(3, LITTLE)), allowed);
        assert_eq!(copiers(Path::new(""), &todo(3, LITTLE)), 1);
    }

    /// Shut until it is dropped, which a thread does to what it keeps in [`ON_EXIT`] as it ends.
    #[derive(Clone, Default)]
    struct Gate(std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>);

    impl Gate {
        fn wait(&self) {
            let (open, opened) = &*self.0;
            let shut = open.lock().unwrap();
            let long = std::time::Duration::from_secs(60);
            let (open, _) = opened.wait_timeout_while(shut, long, |open| !*open).unwrap();
            assert!(*open, "the thread that panicked never ended");
        }
    }

    struct OpensOnDrop(Gate);

    impl Drop for OpensOnDrop {
        fn drop(&mut self) {
            let (open, opened) = &*self.0.0;
            *open.lock().unwrap() = true;
            opened.notify_all();
        }
    }

    thread_local! {
        static ON_EXIT: std::cell::RefCell<Option<OpensOnDrop>> = const { std::cell::RefCell::new(None) };
    }

    #[test]
    fn a_panic_while_copying_starts_no_more_files_and_hands_over_the_finished_ones() {
        let now = Stamp { len: 1, modified: 0 };
        let keys: Vec<String> = (0..400).map(|n| format!("{n:04}.bin")).collect();
        let todo: Vec<Todo> = keys
            .iter()
            .map(|key| Todo {
                key,
                src: Path::new("a"),
                sha: None,
                now,
            })
            .collect();
        let gate = Gate::default();
        let started = std::sync::Mutex::new(Vec::new());
        // The files after the one that panics are held until its thread has ended, by when it has told the others to
        // stop. So each of the other three threads has at most one of them, however long any of this takes.
        let copy = |item: &Todo<'_>| {
            started.lock().unwrap().push(item.key.to_owned());
            if item.key == "0007.bin" {
                ON_EXIT.set(Some(OpensOnDrop(gate.clone())));
                resume_unwind(Box::new("0007.bin cannot be copied"));
            }
            if item.key > "0007.bin" {
                gate.wait();
            }
            Ok(Kept {
                from: item.src.to_path_buf(),
                source: now,
                copy: now,
                sha256: None,
            })
        };
        let mut handed = Vec::new();
        let ended = catch_unwind(AssertUnwindSafe(|| {
            copy_all(&todo, 4, &copy, &mut |item, _| {
                handed.push(item.key.to_owned());
                true
            })
        }));
        assert!(ended.is_err());
        let mut started = started.into_inner().unwrap();
        started.sort();
        assert!(started.len() <= 11, "{started:?}");
        assert_eq!(started, keys[..started.len()]);
        started.retain(|key| key != "0007.bin");
        handed.sort();
        assert_eq!(handed, started);
        assert!(handed.len() >= 7, "{handed:?}");
    }

    /// Copies archives named with their digests, so each copy is read back and checked as in an install. The sources
    /// were just written, so they come from Windows' file cache where there is memory for it: this measures the
    /// writing and the checking, not the reading of the data drive. "copied" is what Play waits for, "on the drive"
    /// adds flushing every copy, which is not left to run into the next round. An SSD whose fast write buffer is full,
    /// from this or from a build before it, writes many times slower: rounds that differ several times over say
    /// nothing of the threads, and call for another run after the drive had a rest.
    #[test]
    #[ignore = "writes 15 GB to the temp folder"]
    fn bench_copying_on_one_thread_and_on_four() {
        let root = tmp("bench");
        let mut files = Vec::new();
        let sizes = std::iter::repeat_n(4 << 20, 400).chain([200 << 20; 3]);
        for (n, len) in sizes.enumerate() {
            let mut x = n as u64 + 1;
            let body: Vec<u8> = (0..len / 8)
                .flat_map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    x.to_le_bytes()
                })
                .collect();
            let (rel, src) = (
                format!("{}/{n:04}.erp", n % 20),
                root.join(format!("built/{n}.erp")),
            );
            std::fs::create_dir_all(src.parent().unwrap()).unwrap();
            std::fs::write(&src, &body).unwrap();
            crate::sync_file(&src).unwrap();
            files.push((rel, src, Some(crate::game_folder::baseline::sha256_bytes(&body))));
        }
        let mb = files
            .iter()
            .map(|f| std::fs::metadata(&f.1).unwrap().len())
            .sum::<u64>() as f64
            / 1e6;
        let game = root.join("game");
        std::fs::create_dir_all(&game).unwrap();
        println!(
            "{mb:.0} MB, {} thread(s) by the drives",
            readers([game.as_path()])
        );
        for round in 1..=3 {
            for threads in [1, 4] {
                std::thread::sleep(std::time::Duration::from_secs(5));
                let start = std::time::Instant::now();
                let s = sync_on(&game, &wanted(&files), roomy, &|_| threads, &mut |_, _| true).unwrap();
                let copied = start.elapsed().as_secs_f64();
                assert_eq!(s.copied, files.len());
                for at in s.files.values() {
                    crate::sync_file(at).unwrap();
                }
                let flushed = start.elapsed().as_secs_f64();
                println!(
                    "round {round}, {threads} thread(s): copied {:.0} MB/s, on the drive {:.0} MB/s",
                    mb / copied,
                    mb / flushed
                );
                discard(&game);
            }
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
