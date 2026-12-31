//! The addon folders a room's versions or an install from a file replaced, and those the player removed. Each is
//! moved, or from another disk copied, to `<data>/set-aside/replaced-addons/<game>/<id>-<version>-<time>/`, where no
//! addon is read from, and noted in [`INDEX`] there. It stays for [`KEEP_DAYS`] days: it may be the player's own work,
//! whatever its version says. Of two equal ones the newer stays. A room keeps none that is still exactly what the
//! launcher put in for an earlier room; an install from a file and a removal keep none that is still exactly a version
//! the Addon Browser lists ([`listed_again`]). Only what [`INDEX`] notes is ever deleted.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use super::swap::{SwapLock, swap_lock_for};
use crate::addons::files::INDEX_FILE;
use crate::catalog::{Feed, Version};
use crate::game_folder::baseline::{sha256_bytes, sha256_file};
use crate::platform::disk;
use crate::{Error, Result, io_err, read_json, waiting_out_locks, write_json_shared};

pub const KEEP_DAYS: i64 = 14;
/// F1 25's folder there.
pub(crate) const GAME: &str = "f1_25";
const INDEX: &str = "replaced.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Index {
    kept: Vec<Replaced>,
    /// What the launcher last put in for a room, by the addon's id.
    put: BTreeMap<String, Parts>,
    /// What the Addon Browser last put in, for a room or not, by the addon's id.
    listed: BTreeMap<String, Listed>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Listed {
    version: String,
    /// The SHA-256 of the download.
    download: String,
    /// [`sum`] of the folder the download made.
    sum: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Replaced {
    id: String,
    folder: String,
    /// When it was replaced, in seconds since the Unix epoch.
    at: i64,
    /// The replacement hasn't finished, so this may be the only copy of an installed addon.
    #[serde(default)]
    moving: bool,
}

/// The copies kept when they were counted, and what they took on the disk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Copies {
    pub bytes: u64,
    folders: Vec<PathBuf>,
}

impl Copies {
    /// Those of `folders` that are there. Walks their files.
    fn of(folders: impl IntoIterator<Item = PathBuf>) -> Self {
        let folders: Vec<PathBuf> = folders.into_iter().filter(|at| at.is_dir()).collect();
        Self {
            bytes: folders.iter().map(|at| crate::data::space::dir_size(at)).sum(),
            folders,
        }
    }

    pub fn count(&self) -> usize {
        self.folders.len()
    }
}

/// What [`delete_copies`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Deleted {
    pub count: usize,
    pub bytes: u64,
    /// The copies it should have deleted that are still there.
    pub left: usize,
}

/// What is in an addon's folder by its path there: a file, or None for a folder.
type Parts = BTreeMap<String, Option<File>>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct File {
    size: u64,
    sha256: String,
}

/// Where the replaced addons of all games are in the data folder `data`.
pub fn root(data: &Path) -> PathBuf {
    crate::game_folder::recovery::set_aside_dir(data).join("replaced-addons")
}

/// Where the replaced addons of `game` are in the data folder `data`.
pub fn dir(data: &Path, game: &str) -> PathBuf {
    root(data).join(game)
}

/// The folders of the games that have an index in the data folder `data`.
fn games(data: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(root(data))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|dir| dir.join(INDEX).is_file())
        .collect()
}

/// The copies kept of every game, but none that may be the only copy of an installed addon. Walks their files, so run
/// it off the UI thread.
pub fn copies(data: &Path) -> Copies {
    Copies::of(games(data).into_iter().flat_map(|dir| {
        let kept = noted(&dir).kept;
        kept.into_iter()
            .filter(|r| !r.moving && plain(&r.folder))
            .map(move |r| dir.join(r.folder))
    }))
}

/// Deletes the copies `counted` holds, as [`copies`] gave them. One kept since then stays, and so does one that may be
/// the only copy of an installed addon.
pub fn delete_copies(data: &Path, counted: &Copies) -> Result<Deleted> {
    let there = Copies::of(counted.folders.iter().cloned());
    for dir in games(data) {
        let game = Some(dir.as_path());
        if counted.folders.iter().any(|at| at.parent() == game) {
            let _held = locked(&dir)?;
            clean_held(&dir, |r| counted.folders.contains(&dir.join(&r.folder)));
        }
    }
    let left = Copies::of(there.folders.iter().cloned());
    Ok(Deleted {
        count: there.count() - left.count(),
        bytes: there.bytes.saturating_sub(left.bytes),
        left: left.count(),
    })
}

/// How often this launcher changed the copies kept, by the folder [`root`] gives.
static CHANGES: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());

/// A number that is another one once this launcher kept or deleted a copy in the data folder `data`.
pub fn changes(data: &Path) -> u64 {
    let changes = CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
    changes.get(&root(data)).copied().unwrap_or_default()
}

/// Has [`changes`] say that the copies in `dir`, a game's folder, may be others now.
fn changed(dir: &Path) {
    if let Some(root) = dir.parent() {
        let mut changes = CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
        *changes.entry(root.to_path_buf()).or_default() += 1;
    }
}

fn noted(dir: &Path) -> Index {
    let mut index: Index = read_json(&dir.join(INDEX)).unwrap_or_default();
    // Earlier launchers noted it too.
    for parts in index.put.values_mut() {
        parts.remove(INDEX_FILE);
    }
    index
}

fn note(dir: &Path, index: &Index) -> Result<()> {
    write_json_shared(&dir.join(INDEX), index)
}

fn locked(dir: &Path) -> Result<Option<SwapLock>> {
    swap_lock_for(&dir.join(INDEX), "the replaced addons")
}

/// Whether `folder` is the name of a folder right in the replaced addons' one.
fn plain(folder: &str) -> bool {
    let mut parts = Path::new(folder).components();
    matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None))
}

/// The addon another copy goes in for.
pub(crate) struct Swap<'a> {
    pub id: &'a str,
    /// The version of the folder that is there now.
    pub version: &'a str,
    /// The folder that goes in.
    pub staging: &'a Path,
    pub dest: &'a Path,
    pub now: i64,
}

/// Puts a room's version in with `swap`, which moves the old folder to the path it is given, or deletes it without one,
/// and gives where the old folder is kept.
pub(crate) fn put_for_room(
    data: &Path,
    game: &str,
    s: &Swap,
    swap: impl FnOnce(Option<&Path>) -> Result<()>,
) -> Result<Option<PathBuf>> {
    let dir = dir(data, game);
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    let _held = locked(&dir)?;
    let index = noted(&dir);
    let coming = parts(s.staging);
    let ours = || index.put.contains_key(s.id) && index.put.get(s.id) == parts(s.dest).as_ref();
    let keep = s.dest.exists() && !ours();
    let then = |index: &mut Index| {
        match coming {
            Some(parts) => index.put.insert(s.id.to_owned(), parts),
            None => index.put.remove(s.id),
        };
    };
    put_held(&dir, index, s, keep, then, swap)
}

/// Puts in what the player installed from a file, as [`put_for_room`] does a room's version. The old folder is kept
/// unless it holds the same files or `feed` lists it ([`listed_again`]); [`take_news`] then says so.
pub(crate) fn put_by_hand(
    data: &Path,
    game: &str,
    name: &str,
    feed: &Feed,
    s: &Swap,
    swap: impl FnOnce(Option<&Path>) -> Result<()>,
) -> Result<()> {
    if !s.dest.exists() || same(s.staging, s.dest) || listed_again(data, game, s.id, s.dest, feed) {
        return swap(None);
    }
    let dir = dir(data, game);
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    let _held = locked(&dir)?;
    let index = noted(&dir);
    if let Some(kept) = put_held(&dir, index, s, true, |_| (), swap)? {
        tell(data, name, kept);
    }
    Ok(())
}

/// The addon the player removes.
pub(crate) struct Removal<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub version: &'a str,
    pub now: i64,
}

/// Removes an addon with `remove`, which moves its folder to the path it is given. Nothing is removed when that can't
/// be noted first.
pub(crate) fn remove_keeping(
    data: &Path,
    game: &str,
    r: &Removal,
    remove: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let dir = dir(data, game);
    let unkept = |e: Error| {
        Error::Other(format!(
            "Couldn't remove {}: the launcher couldn't keep a copy of it first: {e}",
            r.name
        ))
    };
    std::fs::create_dir_all(&dir)
        .map_err(io_err(&dir))
        .map_err(unkept)?;
    let _held = locked(&dir)?;
    let mut index = noted(&dir);
    let folder = free_name(&dir, r.id, r.version, r.now);
    let kept = dir.join(&folder);
    index.kept.push(Replaced {
        id: r.id.to_owned(),
        folder,
        at: r.now,
        moving: false,
    });
    note(&dir, &index).map_err(unkept)?;
    let removed = remove(&kept);
    tidy(&dir, r.id, Some(&kept), r.now);
    removed?;
    tell(data, r.name, kept);
    Ok(())
}

/// Notes that the Addon Browser's download `v` made the folder `dest` of the addon `id`.
pub(crate) fn note_listed(data: &Path, game: &str, id: &str, v: &Version, dest: &Path) -> Result<()> {
    let sum = sum(dest);
    let dir = dir(data, game);
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    let _held = locked(&dir)?;
    let mut index = noted(&dir);
    match sum {
        Some(sum) => index.listed.insert(
            id.to_owned(),
            Listed {
                version: v.version.to_string(),
                download: v.sha256.trim().to_ascii_lowercase(),
                sum,
            },
        ),
        None => index.listed.remove(id),
    };
    note(&dir, &index)
}

/// Whether `dest`, the folder of the addon `id`, certainly holds what the Addon Browser put there, and `feed` as the
/// launcher last saw it still lists that very download.
pub(crate) fn listed_again(data: &Path, game: &str, id: &str, dest: &Path, feed: &Feed) -> bool {
    listed_sum(data, game, id, feed).is_some_and(|was| sum(dest) == Some(was))
}

/// The [`sum`] of what the Addon Browser put in the folder of the addon `id`, when `feed` as the launcher last saw it
/// still lists that very download. It reads none of the addon's files.
pub(crate) fn listed_sum(data: &Path, game: &str, id: &str, feed: &Feed) -> Option<String> {
    let index = noted(&dir(data, game));
    let was = index.listed.get(id)?;
    let lists = |v: &Version| {
        !v.yanked
            && v.version.to_string() == was.version
            && v.sha256.trim().eq_ignore_ascii_case(&was.download)
    };
    let listed = feed.cached().is_some_and(|catalog| {
        catalog
            .iter()
            .filter(|a| a.id == id)
            .any(|a| a.versions.iter().chain(&a.latest).any(lists))
    });
    listed.then(|| was.sum.clone())
}

/// The copies kept that the player hasn't been told of: the data folder, the addon's name and where the copy is.
static NEWS: Mutex<Vec<(PathBuf, String, PathBuf)>> = Mutex::new(Vec::new());

fn tell(data: &Path, name: &str, kept: PathBuf) {
    crate::catalog::log(
        data,
        &format!(
            "kept the copy of {name} there was for {KEEP_DAYS} days as {}",
            kept.display()
        ),
    );
    let mut news = NEWS.lock().unwrap_or_else(PoisonError::into_inner);
    news.push((data.to_path_buf(), name.to_owned(), kept));
}

/// The addons an install from a file replaced or the player removed since this was last asked, by name, and where the
/// copy of each is kept in the data folder `data`.
pub fn take_news(data: &Path) -> Vec<(String, PathBuf)> {
    let mut news = NEWS.lock().unwrap_or_else(PoisonError::into_inner);
    let (told, rest) = std::mem::take(&mut *news)
        .into_iter()
        .partition(|(of, ..)| of == data);
    *news = rest;
    let told: Vec<(PathBuf, String, PathBuf)> = told;
    told.into_iter().map(|(_, name, kept)| (name, kept)).collect()
}

/// [`put_for_room`] under the index's lock: keeps the old folder when `keep` says so, and once the new one is in, notes
/// what `then` changes.
fn put_held(
    dir: &Path,
    mut index: Index,
    s: &Swap,
    keep: bool,
    then: impl FnOnce(&mut Index),
    swap: impl FnOnce(Option<&Path>) -> Result<()>,
) -> Result<Option<PathBuf>> {
    let folder = keep.then(|| free_name(dir, s.id, s.version, s.now));
    let kept = folder.as_ref().map(|f| dir.join(f));
    if let Some(folder) = &folder {
        index.kept.push(Replaced {
            id: s.id.to_owned(),
            folder: folder.clone(),
            at: s.now,
            moving: true,
        });
        note(dir, &index)?;
    }
    let swapped = swap(kept.as_deref());
    if s.dest.exists() {
        for r in index.kept.iter_mut().filter(|r| r.id == s.id) {
            r.moving = false;
        }
    }
    if let Err(e) = swapped {
        note(dir, &index).ok();
        return Err(e);
    }
    then(&mut index);
    if let Err(e) = note(dir, &index) {
        eprintln!("the replaced addons couldn't be noted: {e}");
    }
    tidy(dir, s.id, kept.as_deref(), s.now);
    Ok(kept)
}

/// Deletes the copies that are old, and those of the addon `id` that `kept`, its newest, is equal to.
fn tidy(dir: &Path, id: &str, kept: Option<&Path>, now: i64) {
    clean_held(dir, |r| {
        let at = dir.join(&r.folder);
        old(r, now) || (r.id == id && kept.is_some_and(|kept| at != kept && same(&at, kept)))
    });
}

fn free_name(dir: &Path, id: &str, version: &str, now: i64) -> String {
    let base = format!("{id}-{version}-{now}");
    (1..)
        .map(|n| match n {
            1 => base.clone(),
            n => format!("{base}-{n}"),
        })
        .find(|f| !dir.join(f).exists())
        .expect("a free name")
}

/// Copies the folder `from` to `to`, and checks that every file is there whole and on the disk itself, as `from` may be
/// deleted next. Nothing is copied when there isn't enough space for it.
pub(crate) fn copy_whole(from: &Path, to: &Path) -> Result<()> {
    refuse_full(from, to, disk::free_space(to))?;
    super::addon_install::copy_dir(from, to)?;
    match sizes(from)? == sizes(to)? {
        true => flush(to),
        false => Err(Error::Other(format!(
            "the copy of {} in {} is not complete",
            from.display(),
            to.display()
        ))),
    }
}

/// Has the disk write out every file and folder of `dir`, and its entry in the folder it is in.
fn flush(dir: &Path) -> Result<()> {
    for (path, size) in sizes(dir)? {
        let path = dir.join(path);
        match size {
            Some(_) => flush_file(&path)?,
            None => crate::sync_dir(Some(&path)),
        }
    }
    crate::sync_dir(Some(dir));
    crate::sync_dir(dir.parent());
    Ok(())
}

fn flush_file(path: &Path) -> Result<()> {
    #[cfg(test)]
    tests::fail_flush(path)?;
    crate::sync_file(path)
}

fn refuse_full(from: &Path, to: &Path, free: Option<u64>) -> Result<()> {
    const MB: u64 = 1 << 20;
    let needs: u64 = sizes(from)?.values().flatten().sum();
    match free {
        Some(free) if free < needs => {
            let drive = disk::volume(to).map_or_else(|| to.display().to_string(), |v| v.name);
            Err(Error::Other(format!(
                "There isn't enough space on {drive} to keep the copy you have: it needs {} MB, and {} MB is free. \
                 Your copy is still in place. Free up some space and try again.",
                needs.div_ceil(MB),
                free / MB
            )))
        }
        _ => Ok(()),
    }
}

type Sizes = BTreeMap<PathBuf, Option<u64>>;

/// The files in `dir` with their sizes, and its folders, by their paths there.
fn sizes(dir: &Path) -> Result<Sizes> {
    fn walk(dir: &Path, under: &Path, out: &mut Sizes) -> Result<()> {
        for entry in std::fs::read_dir(dir).map_err(io_err(dir))? {
            let entry = entry.map_err(io_err(dir))?;
            let (path, rel) = (entry.path(), under.join(entry.file_name()));
            let meta = std::fs::metadata(&path).map_err(io_err(&path))?;
            if meta.is_dir() {
                walk(&path, &rel, out)?;
            }
            out.insert(rel, meta.is_file().then_some(meta.len()));
        }
        Ok(())
    }
    let mut out = Sizes::new();
    walk(dir, Path::new(""), &mut out)?;
    Ok(out)
}

/// [`sizes`] without the launcher's own [`INDEX_FILE`], which has the times of the files and so differs between two
/// installs of the same addon.
fn addon_sizes(dir: &Path) -> Result<Sizes> {
    let mut out = sizes(dir)?;
    out.remove(Path::new(INDEX_FILE));
    Ok(out)
}

/// What the addon in `dir` is made of, or None when it can't be told for certain.
fn parts(dir: &Path) -> Option<Parts> {
    let mut out = Parts::new();
    for (path, size) in addon_sizes(dir).ok()? {
        let part = match size {
            Some(size) => Some(File {
                size,
                sha256: sha256_file(&dir.join(&path)).ok()?,
            }),
            None => None,
        };
        out.insert(path.to_str()?.to_owned(), part);
    }
    Some(out)
}

/// One SHA-256 for what is in `dir`, or None when it can't be told for certain.
pub(crate) fn sum(dir: &Path) -> Option<String> {
    Some(sha256_bytes(&serde_json::to_vec(&parts(dir)?).ok()?))
}

/// Whether the folders `a` and `b` certainly hold the same addon files.
fn same(a: &Path, b: &Path) -> bool {
    let sized = matches!((addon_sizes(a), addon_sizes(b)), (Ok(a), Ok(b)) if a == b);
    sized && parts(a).is_some_and(|a| parts(b) == Some(a))
}

fn old(r: &Replaced, now: i64) -> bool {
    now - r.at > KEEP_DAYS * 24 * 3600
}

/// Deletes the noted copies that `goes` says, and forgets those that aren't there. One that may be the only copy of an
/// installed addon stays.
fn clean_held(dir: &Path, goes: impl Fn(&Replaced) -> bool) {
    let index = noted(dir);
    let mut left = index.clone();
    left.kept.retain(|r| {
        let at = dir.join(&r.folder);
        if !plain(&r.folder) || at.symlink_metadata().is_err() {
            return false;
        }
        r.moving || !goes(r) || std::fs::remove_dir_all(&at).is_err()
    });
    if left != index {
        note(dir, &left).ok();
    }
    changed(dir);
}

/// Puts back into `addons` an addon whose replacement stopped between the two renames, which left it only here, then
/// deletes the copies older than [`KEEP_DAYS`] days. Gives a line for each addon put back.
pub(crate) fn settle(data: &Path, game: &str, addons: &Path, now: i64) -> Vec<String> {
    let dir = dir(data, game);
    if !dir.join(INDEX).is_file() {
        return Vec::new();
    }
    let Ok(_held) = locked(&dir) else {
        return Vec::new();
    };
    let mut notes = Vec::new();
    let before = noted(&dir);
    let mut index = before.clone();
    for r in index.kept.iter_mut().filter(|r| r.moving && plain(&r.folder)) {
        let (from, to) = (dir.join(&r.folder), addons.join(&r.id));
        if from.is_dir() && !to.exists() {
            match waiting_out_locks(|| std::fs::rename(&from, &to)) {
                Ok(()) => notes.push(format!("put {} back after an interrupted update", to.display())),
                // A copy: the folder itself is still beside the addon, for the store to put back.
                Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {}
                Err(e) => notes.push(format!(
                    "could not put {} back after an interrupted update: {e}",
                    to.display()
                )),
            }
        }
        r.moving = !to.exists();
    }
    if index != before {
        note(&dir, &index).ok();
    }
    clean_held(&dir, |r| old(r, now));
    notes
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;

    use super::*;

    const DAY: i64 = 24 * 3600;

    thread_local! {
        static FLUSH_FAILS: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn fail_flush(path: &Path) -> Result<()> {
        match FLUSH_FAILS.get() {
            true => Err(Error::Other(format!("{} couldn't be flushed", path.display()))),
            false => Ok(()),
        }
    }

    /// Runs `change` while no copy on this thread can be written out to its disk.
    pub(crate) fn while_flushes_fail<T>(change: impl FnOnce() -> T) -> T {
        FLUSH_FAILS.set(true);
        let out = change();
        FLUSH_FAILS.set(false);
        out
    }

    fn data(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("swofty-replaced-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(root.join("addons")).unwrap();
        root
    }

    fn folder(dir: &Path, text: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("a.txt"), text).unwrap();
    }

    /// The player puts `text` in the addon `id` themselves.
    fn addon(data: &Path, id: &str, text: &str) -> PathBuf {
        let dir = data.join("addons").join(id);
        folder(&dir, text);
        dir
    }

    fn put(
        data: &Path,
        id: &str,
        text: &str,
        now: i64,
        swap: impl FnOnce(&Path, &Path, Option<&Path>) -> Result<()>,
    ) -> Result<Option<PathBuf>> {
        let (staging, dest) = (data.join("staging"), data.join("addons").join(id));
        folder(&staging, text);
        let s = Swap {
            id,
            version: "1.0.0",
            staging: &staging,
            dest: &dest,
            now,
        };
        put_for_room(data, "g", &s, |kept| swap(&staging, &dest, kept))
    }

    /// A room puts `text` in the addon `id`. Gives where the copy it replaced is kept.
    fn room(data: &Path, id: &str, text: &str, now: i64) -> Option<PathBuf> {
        put(data, id, text, now, |staging, dest, kept| {
            match kept {
                Some(kept) => std::fs::rename(dest, kept).unwrap(),
                None => {
                    std::fs::remove_dir_all(dest).ok();
                }
            }
            std::fs::rename(staging, dest).map_err(io_err(dest))
        })
        .unwrap()
    }

    fn settled(data: &Path, now: i64) -> Vec<String> {
        settle(data, "g", &data.join("addons"), now)
    }

    fn text(dir: &Path) -> String {
        std::fs::read_to_string(dir.join("a.txt")).unwrap()
    }

    #[test]
    fn a_players_copy_stays_for_two_weeks_whatever_later_rooms_put_in() {
        let data = data("rooms");
        let dest = addon(&data, "a.one", "mine");
        let first = room(&data, "a.one", "room a", 0).unwrap();
        assert_eq!(room(&data, "a.one", "room b", DAY), None, "the launcher's own");
        assert_eq!((text(&first), text(&dest)), ("mine".into(), "room b".into()));

        addon(&data, "a.one", "mine again");
        let second = room(&data, "a.one", "room c", 2 * DAY).unwrap();
        assert_eq!(room(&data, "a.one", "room d", 3 * DAY), None);
        assert_eq!(
            (text(&first), text(&second)),
            ("mine".into(), "mine again".into())
        );

        std::fs::remove_dir_all(&dest).unwrap();
        std::fs::rename(&first, &dest).unwrap();
        assert_eq!(text(&dest), "mine", "put back");
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn a_copy_goes_after_two_weeks_or_once_the_same_one_is_kept_again() {
        let data = data("weeks");
        addon(&data, "a.one", "mine");
        let first = room(&data, "a.one", "room", 0).unwrap();
        addon(&data, "a.one", "mine");
        let twin = room(&data, "a.one", "room", 5 * DAY).unwrap();
        assert!(!first.exists());
        settled(&data, 19 * DAY);
        assert_eq!(text(&twin), "mine");
        settled(&data, 19 * DAY + 1);
        assert!(!twin.exists());
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn an_edit_that_keeps_the_size_and_time_still_makes_it_the_players() {
        let data = data("size");
        assert_eq!(room(&data, "a.one", "room", 0), None, "nothing was there");
        let file = data.join("addons/a.one/a.txt");
        let time = std::fs::metadata(&file).unwrap().modified().unwrap();
        std::fs::write(&file, "mine").unwrap();
        let open = std::fs::File::options().write(true).open(&file).unwrap();
        open.set_modified(time).unwrap();
        drop(open);
        assert_eq!(text(&room(&data, "a.one", "next", 1).unwrap()), "mine");
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn only_what_the_launcher_put_there_is_deleted() {
        let data = data("foreign");
        addon(&data, "a.one", "mine");
        let kept = room(&data, "a.one", "room", 0).unwrap();
        let dir = dir(&data, "g");
        let own = dir.join("a.one-0.9.0-0");
        std::fs::create_dir_all(&own).unwrap();
        let outside = addon(&data, "a.two", "installed");
        let mut index = noted(&dir);
        for folder in ["../../../addons/a.two", "..", ""] {
            index.kept.push(Replaced {
                id: "a.two".into(),
                folder: folder.into(),
                at: 0,
                moving: false,
            });
        }
        note(&dir, &index).unwrap();
        settled(&data, 100 * DAY);
        assert!(!kept.exists());
        assert!(own.exists() && outside.exists() && dir.exists());
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn a_replacement_that_fails_or_stops_part_way_loses_nothing() {
        let data = data("stopped");
        let dest = addon(&data, "a.one", "mine");
        let failed = put(&data, "a.one", "room", 0, |_, _, _| {
            Err(Error::Other("in use".into()))
        });
        assert!(failed.is_err());
        assert_eq!(text(&dest), "mine");

        let stopped = put(&data, "a.one", "room", 1, |_, dest, kept| {
            std::fs::rename(dest, kept.unwrap()).unwrap();
            Err(Error::Other("stopped".into()))
        });
        assert!(stopped.is_err() && !dest.exists());
        assert_eq!(
            settled(&data, 100 * DAY).len(),
            1,
            "however late the next start is"
        );
        assert_eq!(text(&dest), "mine");
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn an_addon_removed_after_a_failed_replacement_stays_removed() {
        let data = data("failed-removed");
        let dest = addon(&data, "a.one", "mine");
        let failed = put(&data, "a.one", "room", 0, |_, dest, kept| {
            copy_whole(dest, kept.unwrap()).unwrap();
            Err(Error::Other("in use".into()))
        });
        assert!(failed.is_err() && dest.exists());
        std::fs::remove_dir_all(&dest).unwrap();
        assert!(settled(&data, 1).is_empty());
        assert!(!dest.exists());
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn an_addon_the_player_removed_stays_removed() {
        let data = data("removed");
        let dest = addon(&data, "a.one", "mine");
        let kept = room(&data, "a.one", "room", 0).unwrap();
        std::fs::remove_dir_all(&dest).unwrap();
        let failed = put(&data, "a.one", "room", 1, |_, _, _| {
            Err(Error::Other("in use".into()))
        });
        assert!(failed.is_err());
        assert!(settled(&data, 2).is_empty());
        assert!(!dest.exists() && kept.exists());
        std::fs::remove_dir_all(&data).ok();
    }

    fn feed(data: &Path) -> Feed {
        Feed::game("g", data.join("catalog.json"))
    }

    fn version(number: &str, download: &str) -> Version {
        serde_json::from_value(serde_json::json!({
            "version": number, "size": 1, "sha256": download, "url": "https://a/b.zip",
        }))
        .unwrap()
    }

    /// The Addon Browser lists `versions` of the addon `id`.
    fn lists(data: &Path, id: &str, versions: &[Version]) {
        let catalog = serde_json::json!({ "addons": [{ "id": id, "name": id, "versions": versions }] });
        std::fs::write(data.join("catalog.json"), catalog.to_string()).unwrap();
        assert!(feed(data).cached().is_some_and(|c| c.len() == 1));
    }

    /// The Addon Browser installs `text` as the addon `id`.
    fn browser(data: &Path, id: &str, text: &str, v: &Version) {
        note_listed(data, "g", id, v, &addon(data, id, text)).unwrap();
    }

    /// The player installs the file `text` as the addon `id`. Gives where the copy it replaced is kept.
    fn by_hand(data: &Path, id: &str, text: &str, now: i64) -> Option<PathBuf> {
        let (staging, dest) = (data.join("staging"), data.join("addons").join(id));
        folder(&staging, text);
        let s = Swap {
            id,
            version: "1.0.0",
            staging: &staging,
            dest: &dest,
            now,
        };
        put_by_hand(data, "g", id, &feed(data), &s, |kept| {
            match kept {
                Some(kept) => std::fs::rename(&dest, kept).unwrap(),
                None => {
                    std::fs::remove_dir_all(&dest).ok();
                }
            }
            std::fs::rename(&staging, &dest).map_err(io_err(&dest))
        })
        .unwrap();
        let mut news = take_news(data);
        assert!(news.len() < 2, "{news:?}");
        news.pop().map(|(_, kept)| kept)
    }

    #[test]
    fn a_file_installed_over_the_players_own_copy_keeps_it_and_says_so_once() {
        let data = data("hand");
        let dest = addon(&data, "a.one", "mine");
        assert_eq!(by_hand(&data, "a.one", "mine", 0), None, "the same files");
        let kept = by_hand(&data, "a.one", "host", 0).unwrap();
        assert_eq!((text(&kept), text(&dest)), ("mine".into(), "host".into()));
        assert!(take_news(&data).is_empty());
        assert!(settled(&data, 14 * DAY).is_empty());
        assert_eq!((text(&kept), text(&dest)), ("mine".into(), "host".into()));
        settled(&data, 14 * DAY + 1);
        assert!(!kept.exists());
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn the_player_can_delete_every_copy_but_the_only_one_of_an_addon() {
        let data = data("delete");
        assert_eq!(copies(&data), Copies::default());
        assert_eq!(
            delete_copies(&data, &Copies::default()).unwrap(),
            Deleted::default()
        );
        let dest = addon(&data, "a.one", "mine");
        let kept = room(&data, "a.one", "room", 0).unwrap();
        let own = dir(&data, "g").join("not-noted");
        folder(&own, "own");
        let counted = copies(&data);
        assert_eq!((counted.count(), counted.bytes), (1, 4));

        addon(&data, "a.two", "only");
        let stopped = put(&data, "a.two", "room", 1, |_, dest, kept| {
            std::fs::rename(dest, kept.unwrap()).unwrap();
            Err(Error::Other("stopped".into()))
        });
        assert!(stopped.is_err());
        assert_eq!(copies(&data), counted, "the only copy isn't offered");
        let deleted = Deleted {
            count: 1,
            bytes: 4,
            left: 0,
        };
        assert_eq!(delete_copies(&data, &counted).unwrap(), deleted);
        assert_eq!(
            delete_copies(&data, &counted).unwrap(),
            Deleted::default(),
            "gone already"
        );
        assert!(!kept.exists() && own.exists());
        assert_eq!(text(&dest), "room");
        assert_eq!(settled(&data, 2).len(), 1);
        assert_eq!(text(&data.join("addons/a.two")), "only");
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn a_copy_kept_after_the_count_stays_when_the_counted_ones_are_deleted() {
        let data = data("later");
        addon(&data, "a.one", "one");
        addon(&data, "a.two", "two");
        let first = room(&data, "a.one", "room", 0).unwrap();
        let counted = copies(&data);
        assert_eq!(counted.count(), 1);

        let later = room(&data, "a.two", "room", 1).unwrap();
        addon(&data, "a.one", "one again");
        let again = room(&data, "a.one", "next", 2).unwrap();
        let deleted = delete_copies(&data, &counted).unwrap();
        assert_eq!((deleted.count, deleted.left), (1, 0));
        assert!(!first.exists());
        assert_eq!((text(&later), text(&again)), ("two".into(), "one again".into()));
        assert_eq!(copies(&data).count(), 2);
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn every_way_a_copy_is_kept_or_deleted_is_noticed_once_it_is_done() {
        let data = data("noticed");
        let seen = std::cell::Cell::new(changes(&data));
        let noticed = |why: &str| {
            assert!(changes(&data) > seen.get(), "{why}");
            seen.set(changes(&data));
        };

        addon(&data, "a.one", "mine");
        room(&data, "a.one", "room", 0).unwrap();
        noticed("a room");
        addon(&data, "a.one", "mine again");
        by_hand(&data, "a.one", "file", 1).unwrap();
        noticed("an install from a file");
        let dest = addon(&data, "a.two", "mine");
        let gone = Removal {
            id: "a.two",
            name: "Two",
            version: "1.0.0",
            now: 2,
        };
        remove_keeping(&data, "g", &gone, |kept| {
            std::fs::rename(&dest, kept).map_err(io_err(&dest))?;
            assert_eq!(changes(&data), seen.get(), "not before it is there");
            Ok(())
        })
        .unwrap();
        noticed("a removal");
        delete_copies(&data, &copies(&data)).unwrap();
        noticed("a deletion");
        take_news(&data);
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn the_launchers_own_file_list_makes_no_copy_the_players() {
        let data = data("list");
        let dest = addon(&data, "a.one", "one");
        std::fs::write(dest.join(INDEX_FILE), "times").unwrap();
        assert_eq!(by_hand(&data, "a.one", "one", 0), None, "the same addon");

        room(&data, "a.one", "room", 0);
        let index = dir(&data, "g").join(INDEX);
        let mut before: serde_json::Value = read_json(&index).unwrap();
        before["put"]["a.one"][INDEX_FILE] = serde_json::json!({ "size": 5, "sha256": "aa" });
        std::fs::write(&index, before.to_string()).unwrap();
        std::fs::write(dest.join(INDEX_FILE), "times").unwrap();
        assert_eq!(
            room(&data, "a.one", "room b", 0),
            None,
            "noted by an earlier launcher"
        );
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn only_a_copy_the_addon_browser_certainly_has_isnt_kept() {
        let data = data("listed");
        let one = version("1.0.0", "aa");
        let kept = |why: &str| {
            let kept = by_hand(&data, "a.one", "file", 0);
            assert_eq!(kept.as_deref().map(text).as_deref(), Some("theirs"), "{why}");
        };

        browser(&data, "a.one", "theirs", &one);
        kept("no catalog here");
        lists(&data, "a.one", &[version("1.1.0", "bb")]);
        browser(&data, "a.one", "theirs", &one);
        kept("no longer listed");
        lists(&data, "a.one", &[version("1.0.0", "cc")]);
        browser(&data, "a.one", "theirs", &one);
        kept("another download under the same number");
        let mut gone = one.clone();
        gone.yanked = true;
        lists(&data, "a.one", &[gone]);
        browser(&data, "a.one", "theirs", &one);
        kept("withdrawn");
        lists(&data, "a.two", std::slice::from_ref(&one));
        browser(&data, "a.one", "theirs", &one);
        kept("another addon's");

        lists(&data, "a.one", &[version("1.1.0", "bb"), version("1.0.0", "AA")]);
        browser(&data, "a.one", "theirs", &one);
        assert_eq!(by_hand(&data, "a.one", "file", 0), None);
        browser(&data, "a.one", "before", &one);
        addon(&data, "a.one", "theirs");
        kept("changed since");
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn a_removed_copy_stays_away_for_two_weeks_and_nothing_goes_when_it_cant_be_noted() {
        let data = data("removed-copy");
        let dest = addon(&data, "a.one", "mine");
        let gone = Removal {
            id: "a.one",
            name: "One",
            version: "1.0.0",
            now: 0,
        };
        let away = |kept: &Path| std::fs::rename(&dest, kept).map_err(io_err(&dest));
        let index = dir(&data, "g").join(INDEX);
        std::fs::create_dir_all(&index).unwrap();
        let e = remove_keeping(&data, "g", &gone, away).unwrap_err().to_string();
        assert!(e.starts_with("Couldn't remove One"), "{e}");
        assert_eq!(text(&dest), "mine");
        assert!(take_news(&data).is_empty());
        std::fs::remove_dir(&index).unwrap();

        let failed = remove_keeping(&data, "g", &gone, |_| Err(Error::Other("in use".into())));
        assert!(failed.is_err() && noted(&dir(&data, "g")).kept.is_empty());

        remove_keeping(&data, "g", &gone, away).unwrap();
        let [(name, kept)] = take_news(&data).try_into().unwrap();
        assert_eq!((name.as_str(), text(&kept)), ("One", "mine".into()));
        assert!(settled(&data, 14 * DAY).is_empty() && !dest.exists());
        assert_eq!(text(&kept), "mine");
        settled(&data, 14 * DAY + 1);
        assert!(!kept.exists());
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn too_little_space_for_a_copy_is_told_with_the_numbers() {
        let data = data("space");
        let from = data.join("from");
        std::fs::create_dir_all(from.join("deep")).unwrap();
        std::fs::write(from.join("a"), vec![0; 3 << 20]).unwrap();
        std::fs::write(from.join("deep/b"), [0]).unwrap();
        let needs = (3 << 20) + 1;
        let refuse = |free| refuse_full(&from, &data.join("to"), free);
        let e = refuse(Some(needs - 1)).unwrap_err().to_string();
        assert!(e.contains("needs 4 MB, and 3 MB is free"), "{e}");
        assert!(refuse(Some(needs)).is_ok() && refuse(None).is_ok());
        std::fs::remove_dir_all(&data).ok();
    }
}
