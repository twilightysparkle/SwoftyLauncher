//! Copying a data folder: resumable and cancellable, with a size and content
//! check of what was written.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

const CHUNK: usize = 1 << 20;
const HASHED_UP_TO: u64 = 1 << 20;
const CLOCK_SLACK: Duration = Duration::from_secs(2);
const LOCKED_TRIES: u32 = 5;
const LOCKED_PAUSE: Duration = Duration::from_secs(1);
const SHARING_VIOLATION: i32 = 32;
const LOCK_VIOLATION: i32 = 33;
/// What a file's name ends with while it is written, beside where it goes, until all of it is on disk.
pub(super) const UNFINISHED: &str = ".swofty-copying";

#[derive(Debug, PartialEq)]
pub enum Entry {
    Dir,
    File { len: u64, modified: Option<SystemTime> },
    Link(PathBuf),
}

pub type Listing = BTreeMap<PathBuf, Entry>;

/// What a copy or sync stopped on.
#[derive(Debug)]
pub enum Stop {
    Cancelled,
    Io(String),
}

impl From<io::Error> for Stop {
    fn from(e: io::Error) -> Self {
        Stop::Io(e.to_string())
    }
}

pub fn listing(root: &Path) -> io::Result<Listing> {
    fn walk(path: &Path, rel: PathBuf, out: &mut Listing) -> io::Result<()> {
        if webview_profile(&rel) {
            return Ok(());
        }
        let meta = std::fs::symlink_metadata(path)?;
        let entry = if meta.file_type().is_symlink() {
            Entry::Link(std::fs::read_link(path)?)
        } else if meta.is_dir() {
            for child in std::fs::read_dir(path)? {
                let child = child?;
                walk(&child.path(), rel.join(child.file_name()), out)?;
            }
            Entry::Dir
        } else if lock_file(&rel)
            || volatile_cache(&rel)
            || rel
                .file_name()
                .is_some_and(|n| n.as_encoded_bytes().ends_with(UNFINISHED.as_bytes()))
        {
            return Ok(());
        } else {
            Entry::File {
                len: meta.len(),
                modified: meta.modified().ok(),
            }
        };
        out.insert(rel, entry);
        Ok(())
    }
    let mut out = Listing::new();
    walk(root, PathBuf::new(), &mut out)?;
    Ok(out)
}

pub fn totals(list: &Listing) -> (u64, usize) {
    list.values().fold((0, 0), |(bytes, files), e| match e {
        Entry::File { len, .. } => (bytes + len, files + 1),
        _ => (bytes, files),
    })
}

fn same_stamp(a: Option<SystemTime>, b: Option<SystemTime>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a
            .duration_since(b)
            .or_else(|_| b.duration_since(a))
            .is_ok_and(|d| d <= CLOCK_SLACK),
        _ => false,
    }
}

/// Makes `dst` match `src`: copies the files that are missing or differ in
/// size or time, and removes what `src` no longer has. Safe to run again after
/// it stopped half way, as long as nothing has been deleted from `src`. `seen`
/// gets each file's path and bytes as they are written.
pub fn sync(
    src: &Path,
    dst: &Path,
    cancel: &AtomicBool,
    seen: &mut dyn FnMut(&Path, u64),
) -> Result<(), Stop> {
    let from = listing(src)?;
    std::fs::create_dir_all(dst)?;
    let have = listing(dst)?;
    for (rel, entry) in have.iter().rev() {
        let keep = match (from.get(rel), entry) {
            (Some(Entry::Dir), Entry::Dir) => true,
            (Some(Entry::File { .. }), Entry::File { .. }) => true,
            (Some(Entry::Link(a)), Entry::Link(b)) => a == b,
            _ => false,
        };
        if !keep && !rel.as_os_str().is_empty() {
            remove(&dst.join(rel))?;
        }
    }
    add(src, dst, &from, &have, cancel, Mode::Mirror, seen)?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Mirror,
    /// Keeps what differs; `cut` says a file of `dst` may be half of one, from a launcher that wrote in place.
    Fill {
        cut: bool,
    },
}

/// [`sync`] for a `dst` that may be in use, and a `src` that a delete may have started on: nothing is removed, and a
/// file of `dst` is replaced only when it is what a cut copy of the one in `src` leaves. True when `dst` kept a file
/// of its own that differs.
pub fn fill(
    src: &Path,
    dst: &Path,
    cut: bool,
    cancel: &AtomicBool,
    seen: &mut dyn FnMut(&Path, u64),
) -> Result<bool, Stop> {
    let from = listing(src)?;
    std::fs::create_dir_all(dst)?;
    let have = listing(dst)?;
    add(src, dst, &from, &have, cancel, Mode::Fill { cut }, seen)
}

/// What `new` shows of `old`: whether it is a copy of it, holding a file copied from there or all of its files and
/// more, and whether it has since been used too, each of the two holding a file the other lacks. A copy that was only
/// cut short holds nothing of its own.
pub fn traces(old: &Path, new: &Path) -> (bool, bool) {
    let (Ok(a), Ok(b)) = (listing(old), listing(new)) else {
        return (false, false);
    };
    let lacks = |one: &Listing, other: &Listing| {
        one.iter()
            .any(|(rel, e)| matches!(e, Entry::File { .. }) && !live(rel) && !other.contains_key(rel))
    };
    let (extra, missing) = (lacks(&b, &a), lacks(&a, &b));
    let copied = extra && !missing
        || a.iter().any(|(rel, entry)| {
            matches!(
                (entry, b.get(rel)),
                (Entry::File { len: x, modified: m }, Some(Entry::File { len: y, modified: n }))
                    if x == y && same_stamp(*m, *n)
            )
        });
    (copied, copied && extra && missing)
}

#[derive(PartialEq)]
enum Compared {
    Same,
    /// The start of the other, with nothing or only zeros after it: a copy a power cut stopped. A file the player
    /// wrote since that reads this way is taken for one and filled again; all it held is in the other. A file the
    /// player removed since comes back the same way, as nothing tells it from one not copied yet.
    Cut,
    Differs,
}

fn compare(whole: &Path, part: &Path) -> io::Result<Compared> {
    let (mut whole, mut part) = (File::open(whole)?, File::open(part)?);
    let (mut a, mut b) = (vec![0u8; CHUNK], vec![0u8; CHUNK]);
    let mut zeros = false;
    loop {
        let n = part.read(&mut b)?;
        if n == 0 {
            break;
        }
        match whole.read_exact(&mut a[..n]) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(Compared::Differs),
            read => read?,
        }
        let from = if zeros {
            Some(0)
        } else {
            a[..n].iter().zip(&b[..n]).position(|(x, y)| x != y)
        };
        if let Some(from) = from {
            if b[from..n].iter().any(|&byte| byte != 0) {
                return Ok(Compared::Differs);
            }
            zeros = true;
        }
    }
    Ok(if !zeros && whole.read(&mut a[..1])? == 0 {
        Compared::Same
    } else {
        Compared::Cut
    })
}

fn add(
    src: &Path,
    dst: &Path,
    from: &Listing,
    have: &Listing,
    cancel: &AtomicBool,
    mode: Mode,
    seen: &mut dyn FnMut(&Path, u64),
) -> Result<bool, Stop> {
    let mut kept = false;
    for (rel, _) in have.iter().filter(|(_, e)| matches!(e, Entry::Dir)) {
        clear_unfinished(&dst.join(rel))?;
    }
    for (rel, entry) in from {
        if cancel.load(Ordering::Relaxed) {
            return Err(Stop::Cancelled);
        }
        let (from, to) = (src.join(rel), dst.join(rel));
        match entry {
            Entry::Dir => std::fs::create_dir_all(&to)?,
            Entry::Link(_) => {
                if to.symlink_metadata().is_err() {
                    copy_link(&from, &to)?;
                }
            }
            Entry::File { len, modified } => {
                let current = matches!(
                    have.get(rel),
                    Some(Entry::File { len: l, modified: m }) if l == len && same_stamp(*m, *modified)
                );
                if let Mode::Fill { cut } = mode
                    && have.contains_key(rel)
                {
                    // A log goes on being written, and the one in use stays.
                    if live(rel) {
                        continue;
                    }
                    // The bytes decide here: an older launcher could stamp a file that never reached the disk.
                    let found = if matches!(have.get(rel), Some(Entry::File { .. })) {
                        compare(&from, &to)?
                    } else {
                        Compared::Differs
                    };
                    match found {
                        Compared::Same if current => continue,
                        Compared::Same => {}
                        Compared::Cut if cut => {}
                        Compared::Cut | Compared::Differs => {
                            kept = true;
                            continue;
                        }
                    }
                } else if current {
                    continue;
                }
                copy_file(&from, &to, cancel, &mut |n| seen(rel, n))?;
            }
        }
    }
    Ok(kept)
}

/// Removes the unfinished files a cut copy left in `dst`. One whose final name is missing may be half a file or all
/// there is of one, so it stays as it is until a copy of that name writes over it.
fn clear_unfinished(dst: &Path) -> io::Result<()> {
    // A sync may just have removed the folder.
    let Ok(children) = std::fs::read_dir(dst) else {
        return Ok(());
    };
    for child in children {
        let child = child?;
        let name = child.file_name();
        let Some(of) = name.to_str().and_then(|n| n.strip_suffix(UNFINISHED)) else {
            continue;
        };
        if of.is_empty() || dst.join(of).symlink_metadata().is_ok() {
            std::fs::remove_file(child.path()).ok();
        }
    }
    Ok(())
}

fn unfinished(dst: &Path) -> PathBuf {
    let mut name = dst
        .file_name()
        // A name near the longest one allowed has no room for the ending.
        .filter(|n| n.len() <= 200)
        .unwrap_or_default()
        .to_os_string();
    name.push(UNFINISHED);
    dst.with_file_name(name)
}

/// Windows refuses for a moment while an antivirus reads either file.
fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    let mut left = LOCKED_TRIES;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if left > 1 && in_use(&e) => {
                left -= 1;
                sleep(LOCKED_PAUSE);
            }
            other => return other,
        }
    }
}

pub fn webview_profile(rel: &Path) -> bool {
    rel.starts_with(Path::new("ads").join("EBWebView"))
}

pub fn lock_file(rel: &Path) -> bool {
    let Some(name) = rel.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    matches!(name, ".lock" | ".migrate.lock" | ".update.lock")
        || (name.starts_with(".swap-") && name.ends_with(".lock"))
        || rel == Path::new("state").join("session.lock")
}

/// Regenerable caches under `state/` that background tasks rewrite while the
/// launcher is running. Leaving them out of the copy avoids a mismatch when
/// one changes mid-move, and the launcher rebuilds them on demand.
pub fn volatile_cache(rel: &Path) -> bool {
    let mut parts = rel.components().map(|c| c.as_os_str());
    let Some(first) = parts.next() else {
        return false;
    };
    if first != "state" {
        return false;
    }
    let Some(name) = parts.next().and_then(|n| n.to_str()) else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    matches!(
        name,
        "exe_hash.json" | "fingerprint-hashes.json" | "ownership-files.json"
    ) || name.ends_with(".tmp")
}

pub fn locked(code: Option<i32>) -> bool {
    matches!(code, Some(SHARING_VIOLATION | LOCK_VIOLATION))
}

fn retrying<T>(tries: u32, pause: Duration, mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut left = tries;
    loop {
        match attempt() {
            Err(e) if left > 1 && locked(e.raw_os_error()) => {
                left -= 1;
                sleep(pause);
            }
            other => return other,
        }
    }
}

fn copy_file(src: &Path, dst: &Path, cancel: &AtomicBool, wrote: &mut dyn FnMut(u64)) -> Result<(), Stop> {
    let finished = retrying(LOCKED_TRIES, LOCKED_PAUSE, || copy_once(src, dst, cancel, wrote))
        .map_err(|e| Stop::Io(format!("{}: {e}", src.display())))?;
    if finished { Ok(()) } else { Err(Stop::Cancelled) }
}

fn copy_once(src: &Path, dst: &Path, cancel: &AtomicBool, wrote: &mut dyn FnMut(u64)) -> io::Result<bool> {
    let unfinished = unfinished(dst);
    let done = write_to(src, &unfinished, cancel, wrote).and_then(|all| {
        if all {
            rename_over(&unfinished, dst)?;
            // The new name too has to be on disk before the old folder is deleted.
            File::options().write(true).open(dst)?.sync_all()?;
        }
        Ok(all)
    });
    if !matches!(done, Ok(true)) {
        std::fs::remove_file(&unfinished).ok();
    }
    done
}

fn write_to(src: &Path, dst: &Path, cancel: &AtomicBool, wrote: &mut dyn FnMut(u64)) -> io::Result<bool> {
    let mut input = File::open(src)?;
    let modified = input.metadata()?.modified().ok();
    let mut output = File::create(dst)?;
    let mut buffer = vec![0u8; CHUNK];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        output.write_all(&buffer[..n])?;
        wrote(n as u64);
    }
    // Before the time, which is what marks a file as copied: the old folder is deleted on the strength of it.
    output.sync_all()?;
    if let Some(modified) = modified {
        output.set_modified(modified)?;
    }
    Ok(true)
}

#[cfg(not(windows))]
fn copy_link(src: &Path, dst: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(std::fs::read_link(src)?, dst)
}

#[cfg(windows)]
fn copy_link(src: &Path, dst: &Path) -> io::Result<()> {
    let target = std::fs::read_link(src)?;
    if std::fs::metadata(src).is_ok_and(|m| m.is_dir()) {
        super::link::create(&target, dst)
    } else {
        std::os::windows::fs::symlink_file(&target, dst)
    }
}

/// Whether the launcher appends to `rel` while it runs: its own logs under
/// `state/` and the kept Send Logs under `logs/`. These grow during a copy
/// made from a running launcher, so the copy is checked as a prefix of the
/// source; the sync at the next start brings them up to date.
pub fn live(rel: &Path) -> bool {
    let mut parts = rel.components().map(|c| c.as_os_str());
    match parts.next() {
        Some(first) if first == "logs" => parts.next().is_some(),
        Some(first) if first == "state" => {
            parts.next().is_some() && rel.extension().is_some_and(|e| e == "log")
        }
        _ => false,
    }
}

/// Checks that `dst` holds what `src` holds: the same entries and sizes, and
/// the same bytes in every file up to a megabyte. A [`live`] log may have
/// grown since it was copied: its copy must be a prefix of the source.
pub fn verify(src: &Path, dst: &Path) -> Result<(), String> {
    let (a, b) = (
        listing(src).map_err(|e| format!("could not read {}: {e}", src.display()))?,
        listing(dst).map_err(|e| format!("could not read {}: {e}", dst.display()))?,
    );
    if a.len() != b.len() {
        return Err(format!("{} entries were copied of {}", b.len(), a.len()));
    }
    matching(src, dst, &a, &b)
}

/// [`verify`] reading every byte, for a copy an older launcher made: it stamped a file before it was on disk.
pub fn verify_fully(src: &Path, dst: &Path) -> Result<(), String> {
    verify(src, dst)?;
    let all = listing(src).map_err(|e| format!("could not read {}: {e}", src.display()))?;
    for (rel, entry) in &all {
        if matches!(entry, Entry::File { len, .. } if *len > HASHED_UP_TO)
            && !live(rel)
            && !compare(&src.join(rel), &dst.join(rel)).is_ok_and(|c| c == Compared::Same)
        {
            return Err(format!("{} differs after the copy", rel.display()));
        }
    }
    Ok(())
}

/// [`verify`] for a `dst` that may hold more than `src` does, and logs of its own.
pub fn covers(src: &Path, dst: &Path) -> Result<(), String> {
    let (mut a, b) = (
        listing(src).map_err(|e| format!("could not read {}: {e}", src.display()))?,
        listing(dst).map_err(|e| format!("could not read {}: {e}", dst.display()))?,
    );
    a.retain(|rel, _| !(live(rel) && b.contains_key(rel)));
    matching(src, dst, &a, &b)
}

fn matching(src: &Path, dst: &Path, a: &Listing, b: &Listing) -> Result<(), String> {
    for (rel, entry) in a {
        match (entry, b.get(rel)) {
            (Entry::Dir, Some(Entry::Dir)) => {}
            (Entry::Link(x), Some(Entry::Link(y))) if x == y => {}
            (Entry::File { len: x, .. }, Some(Entry::File { len: y, .. })) if live(rel) => {
                let prefix = y <= x
                    && (*y > HASHED_UP_TO || digest_up_to(&src.join(rel), *y) == digest(&dst.join(rel)));
                if !prefix {
                    return Err(format!("{} changed during the copy", rel.display()));
                }
            }
            (Entry::File { len: x, .. }, Some(Entry::File { len: y, .. })) if x == y => {
                if *x <= HASHED_UP_TO && digest(&src.join(rel)) != digest(&dst.join(rel)) {
                    return Err(format!("{} differs after the copy", rel.display()));
                }
            }
            _ => return Err(format!("{} does not match after the copy", rel.display())),
        }
    }
    Ok(())
}

fn digest(path: &Path) -> Option<Vec<u8>> {
    Some(Sha256::digest(std::fs::read(path).ok()?).to_vec())
}

fn digest_up_to(path: &Path, len: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(len as usize);
    File::open(path).ok()?.take(len).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 == len).then(|| Sha256::digest(&bytes).to_vec())
}

/// Whether `e` says a program has the file, or something in the folder, open. Windows denies access to rename such a
/// folder.
pub(super) fn in_use(e: &io::Error) -> bool {
    const ACCESS_DENIED: i32 = 5;
    cfg!(windows)
        && matches!(
            e.raw_os_error(),
            Some(ACCESS_DENIED | SHARING_VIOLATION | LOCK_VIOLATION)
        )
}

/// Deletes a file, link or folder; a link is unlinked, never followed.
pub fn remove(path: &Path) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        std::fs::remove_dir_all(path)
    } else {
        super::link::remove(path).or_else(|_| crate::remove_placed(path))
    }
}

/// Deletes what is inside `dir` and keeps `dir`.
pub fn empty(dir: &Path) -> io::Result<()> {
    for child in std::fs::read_dir(dir)? {
        remove(&child?.path())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn the_launchers_own_lock_files_are_not_copied() {
        for rel in [
            "state/session.lock",
            "vault/.lock",
            "vault/save-backups/.lock",
            ".migrate.lock",
            "vault/.migrate.lock",
            ".update.lock",
            "addons/.swap-abc.lock",
        ] {
            assert!(lock_file(Path::new(rel)), "{rel}");
        }
        for rel in [
            "state/session.json",
            "session.lock",
            "addons/a/.lock.txt",
            "addons/swap.lock",
            "logs/x.log",
        ] {
            assert!(!lock_file(Path::new(rel)), "{rel}");
        }
    }

    #[test]
    fn listing_leaves_lock_files_out() {
        let dir = std::env::temp_dir().join(format!("swofty-lock-listing-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("state")).unwrap();
        std::fs::write(dir.join("state/session.lock"), "").unwrap();
        std::fs::write(dir.join("state/session.json"), "{}").unwrap();
        let list = listing(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert!(list.contains_key(Path::new("state/session.json")));
        assert!(!list.contains_key(Path::new("state/session.lock")));
    }

    #[test]
    fn volatile_state_caches_are_not_copied() {
        for rel in [
            "state/exe_hash.json",
            "state/fingerprint-hashes.json",
            "state/ownership-files.json",
            "state/exe_hash.json.123-0.tmp",
        ] {
            assert!(volatile_cache(Path::new(rel)), "{rel}");
        }
        for rel in [
            "state/session.json",
            crate::game_folder::builds::FILE,
            "state/registry.log",
            "exe_hash.json",
            "state/nested/exe_hash.json",
            "addons/x/state/exe_hash.json",
        ] {
            assert!(!volatile_cache(Path::new(rel)), "{rel}");
        }
    }

    #[test]
    fn listing_leaves_volatile_state_caches_out() {
        let dir = std::env::temp_dir().join(format!("swofty-cache-listing-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("state")).unwrap();
        std::fs::write(dir.join("state/exe_hash.json"), "{}").unwrap();
        std::fs::write(dir.join("state/exe_hash.json.1-0.tmp"), "{}").unwrap();
        std::fs::write(dir.join("state/session.json"), "{}").unwrap();
        let list = listing(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert!(list.contains_key(Path::new("state/session.json")));
        assert!(!list.contains_key(Path::new("state/exe_hash.json")));
        assert!(!list.contains_key(Path::new("state/exe_hash.json.1-0.tmp")));
    }

    #[test]
    fn the_ads_webview_profile_is_not_copied_but_other_ads_files_are() {
        assert!(webview_profile(Path::new("ads/EBWebView")));
        assert!(webview_profile(Path::new("ads/EBWebView/Default/Cookies")));
        assert!(!webview_profile(Path::new("ads/other.json")));
        assert!(!webview_profile(Path::new("ads/EBWebViewX/a")));
        assert!(!webview_profile(Path::new("EBWebView/a")));
        let dir = std::env::temp_dir().join(format!("swofty-webview-listing-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("ads/EBWebView/Default")).unwrap();
        std::fs::write(dir.join("ads/EBWebView/Default/Cookies"), "x").unwrap();
        std::fs::write(dir.join("ads/other.json"), "{}").unwrap();
        let list = listing(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert!(list.contains_key(Path::new("ads/other.json")));
        assert!(list.contains_key(Path::new("ads")));
        assert!(!list.keys().any(|k| k.starts_with("ads/EBWebView")));
    }

    #[test]
    fn only_sharing_and_lock_violations_count_as_locked() {
        assert!(locked(Some(32)));
        assert!(locked(Some(33)));
        assert!(!locked(Some(2)));
        assert!(!locked(None));
    }

    fn violation(code: i32) -> io::Error {
        io::Error::from_raw_os_error(code)
    }

    #[test]
    fn a_locked_file_is_retried_until_it_opens() {
        let calls = Cell::new(0);
        let got = retrying(5, Duration::ZERO, || {
            calls.set(calls.get() + 1);
            if calls.get() < 4 {
                Err(violation(33))
            } else {
                Ok(7)
            }
        });
        assert_eq!(got.unwrap(), 7);
        assert_eq!(calls.get(), 4);
    }

    #[test]
    fn a_file_that_stays_locked_fails_after_the_last_try() {
        let calls = Cell::new(0);
        let got: io::Result<()> = retrying(5, Duration::ZERO, || {
            calls.set(calls.get() + 1);
            Err(violation(32))
        });
        assert_eq!(got.unwrap_err().raw_os_error(), Some(32));
        assert_eq!(calls.get(), 5);
    }

    #[test]
    fn other_errors_are_not_retried() {
        let calls = Cell::new(0);
        let got: io::Result<()> = retrying(5, Duration::ZERO, || {
            calls.set(calls.get() + 1);
            Err(violation(2))
        });
        assert!(got.is_err());
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn a_failed_copy_names_the_file() {
        let dir = std::env::temp_dir().join(format!("swofty-lock-name-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("gone.bin");
        let cancel = AtomicBool::new(false);
        let err = copy_file(&missing, &dir.join("out.bin"), &cancel, &mut |_| {}).unwrap_err();
        std::fs::remove_dir_all(&dir).ok();
        match err {
            Stop::Io(text) => assert!(text.contains("gone.bin"), "{text}"),
            Stop::Cancelled => panic!("cancelled"),
        }
    }
}
