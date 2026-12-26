//! The addon folders a room's versions replaced. Each is moved, or from another disk copied, to
//! `<data>/set-aside/replaced-addons/<game>/<id>-<version>-<time>/`, where no addon is read from, and noted in
//! [`INDEX`] there. It stays for [`KEEP_DAYS`] days: it may be the player's own work, whatever its version says. One
//! that is still exactly what the launcher put in for an earlier room isn't kept, and of two equal ones the newer
//! stays. Only what [`INDEX`] notes is ever deleted.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::swap::{SwapLock, swap_lock_for};
use crate::game_folder::baseline::sha256_file;
use crate::{Error, Result, io_err, read_json, waiting_out_locks, write_json_shared};

pub const KEEP_DAYS: i64 = 14;
/// F1 25's folder there.
pub(super) const GAME: &str = "f1_25";
const INDEX: &str = "replaced.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Index {
    kept: Vec<Replaced>,
    /// What the launcher last put in for a room, by the addon's id.
    put: BTreeMap<String, Parts>,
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

/// What is in an addon's folder by its path there: a file, or None for a folder.
type Parts = BTreeMap<String, Option<File>>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct File {
    size: u64,
    sha256: String,
}

/// Where the replaced addons of `game` are in the data folder `data`.
pub fn dir(data: &Path, game: &str) -> PathBuf {
    crate::game_folder::recovery::set_aside_dir(data)
        .join("replaced-addons")
        .join(game)
}

fn noted(dir: &Path) -> Index {
    read_json(&dir.join(INDEX)).unwrap_or_default()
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

/// The addon a room's version goes in for.
pub(crate) struct Swap<'a> {
    pub id: &'a str,
    /// The version of the folder that is there now.
    pub version: &'a str,
    /// The room's version.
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
    let mut index = noted(&dir);
    let coming = parts(s.staging);
    let ours = || index.put.contains_key(s.id) && index.put.get(s.id) == parts(s.dest).as_ref();
    let folder = (s.dest.exists() && !ours()).then(|| free_name(&dir, s));
    let kept = folder.as_ref().map(|f| dir.join(f));
    if let Some(folder) = &folder {
        index.kept.push(Replaced {
            id: s.id.to_owned(),
            folder: folder.clone(),
            at: s.now,
            moving: true,
        });
        note(&dir, &index)?;
    }
    let swapped = swap(kept.as_deref());
    if s.dest.exists() {
        for r in index.kept.iter_mut().filter(|r| r.id == s.id) {
            r.moving = false;
        }
    }
    if let Err(e) = swapped {
        note(&dir, &index).ok();
        return Err(e);
    }
    match coming {
        Some(parts) => index.put.insert(s.id.to_owned(), parts),
        None => index.put.remove(s.id),
    };
    if let Err(e) = note(&dir, &index) {
        eprintln!("the replaced addons couldn't be noted: {e}");
    }
    clean_held(&dir, |r| {
        let twin = |kept: &PathBuf| same(&dir.join(&r.folder), kept);
        let earlier = r.id == s.id && folder.as_ref() != Some(&r.folder);
        old(r, s.now) || (earlier && kept.as_ref().is_some_and(twin))
    });
    Ok(kept)
}

fn free_name(dir: &Path, s: &Swap) -> String {
    let base = format!("{}-{}-{}", s.id, s.version, s.now);
    (1..)
        .map(|n| match n {
            1 => base.clone(),
            n => format!("{base}-{n}"),
        })
        .find(|f| !dir.join(f).exists())
        .expect("a free name")
}

/// Copies the folder `from` to `to`, and checks that every file is there whole.
pub(crate) fn copy_whole(from: &Path, to: &Path) -> Result<()> {
    super::addon_install::copy_dir(from, to)?;
    match sizes(from)? == sizes(to)? {
        true => Ok(()),
        false => Err(Error::Other(format!(
            "the copy of {} in {} is not complete",
            from.display(),
            to.display()
        ))),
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

/// What is in `dir`, or None when it can't be told for certain.
fn parts(dir: &Path) -> Option<Parts> {
    let mut out = Parts::new();
    for (path, size) in sizes(dir).ok()? {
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

/// Whether the folders `a` and `b` certainly hold the same files.
fn same(a: &Path, b: &Path) -> bool {
    let sized = matches!((sizes(a), sizes(b)), (Ok(a), Ok(b)) if a == b);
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
mod tests {
    use super::*;

    const DAY: i64 = 24 * 3600;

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
}
