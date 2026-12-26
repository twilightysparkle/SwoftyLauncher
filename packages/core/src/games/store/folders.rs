//! Replacing and deleting an addon or level folder whole. The old folder is renamed aside before anything in it is
//! deleted, so on Windows, where a folder can't be renamed while a program has a file in it open (the game holding
//! an addon's assembly), the change fails before anything is lost instead of leaving half a folder. A rename that
//! meets a file still briefly in use (an antivirus reading the files just copied) is tried again first.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use crate::store::replaced;
use crate::store::swap::{SwapLock, swap_lock_for};
use crate::{Error, Result, io_err, waiting_out_locks};

/// The folder a swap is replacing, which is the only copy until the new one has its name.
const REPLACED: &str = ".prev-";

/// A folder that is being deleted. It is never put back.
const REMOVED: &str = ".gone-";

/// What released launchers set both kinds aside as: one is the only copy of an installed folder when the folder
/// is missing and the copy that was to replace it is still staged.
const LEGACY: &str = ".old-";

pub(crate) const STAGING: &str = ".staging-";

/// Where unpacked archives wait to be installed.
pub(crate) const UNPACK: &str = ".unpack-";

const MANIFESTS: [&str; 2] = [crate::manifest::MANIFEST_FILE, "level.json"];

/// The folder of the lock files for the folders in `parent`, beside it so that listing `parent` doesn't see them.
fn locks(parent: &Path) -> PathBuf {
    let dir = parent
        .parent()
        .unwrap_or(parent)
        .join(".locks")
        .join(parent.file_name().unwrap_or_default());
    std::fs::create_dir_all(&dir).ok();
    dir
}

/// Held while one process changes the folder `name` in `parent`; `Some(None)` while another holds it.
pub(crate) fn lock(parent: &Path, name: &str) -> Option<Option<SwapLock>> {
    SwapLock::try_acquire(&locks(parent), name)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn aside(dir: &Path, prefix: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    dir.with_file_name(format!("{prefix}{}-{}-{n}", file_name(dir), std::process::id()))
}

/// The name of the folder that the folder `file`, set aside with `prefix`, was.
fn set_aside_from<'a>(file: &'a str, prefix: &str) -> Option<&'a str> {
    file.strip_prefix(prefix)?.rsplitn(3, '-').nth(2)
}

fn entries(parent: &Path) -> Vec<String> {
    std::fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

fn complete(dir: &Path) -> bool {
    MANIFESTS.iter().any(|m| dir.join(m).is_file())
}

fn manifest_id(dir: &Path) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Id {
        id: String,
    }
    MANIFESTS
        .iter()
        .find_map(|m| crate::read_json::<Id>(&dir.join(m)).ok())
        .map(|m| m.id)
}

/// Whether a copy of the folder `name` is staged in `parent`. A level's staging folder is named for the process,
/// so its manifest says which it is.
fn staged(parent: &Path, name: &str) -> bool {
    parent.join(format!("{STAGING}{name}")).is_dir()
        || entries(parent)
            .iter()
            .filter(|f| f.starts_with(STAGING))
            .any(|f| manifest_id(&parent.join(f)).is_some_and(|id| id == name))
}

/// Renames `dir` to a name that is never put back, then deletes it, so a delete cut short can't leave a
/// folder that looks like an installed one.
fn discard(dir: &Path, parent: &Path, name: &str) -> std::io::Result<()> {
    let gone = aside(&parent.join(name), REMOVED);
    waiting_out_locks(|| std::fs::rename(dir, &gone))?;
    std::fs::remove_dir_all(&gone).ok();
    Ok(())
}

/// The folders among `files` that were set aside with `prefix` for the folder `name`.
fn set_asides<'a>(
    parent: &'a Path,
    files: &'a [String],
    name: &'a str,
    prefix: &'a str,
) -> impl Iterator<Item = PathBuf> + 'a {
    files
        .iter()
        .filter(move |f| set_aside_from(f, prefix) == Some(name))
        .map(move |f| parent.join(f))
        .filter(|p| p.is_dir())
}

/// Puts back the folder `name` if a change left it only set aside, then deletes what was set aside for it.
/// The caller holds its [`lock`].
fn settle(parent: &Path, name: &str, files: &[String]) -> Option<String> {
    let dest = parent.join(name);
    let mut note = None;
    if !dest.exists() {
        let mut found: Vec<PathBuf> = set_asides(parent, files, name, REPLACED).collect();
        if found.is_empty() && staged(parent, name) {
            found = set_asides(parent, files, name, LEGACY)
                .filter(|p| complete(p))
                .collect();
        }
        let newest = found.into_iter().max_by_key(|p| {
            let modified = std::fs::metadata(p).and_then(|m| m.modified());
            (complete(p), modified.unwrap_or(SystemTime::UNIX_EPOCH))
        });
        if let Some(from) = newest {
            if let Err(e) = waiting_out_locks(|| std::fs::rename(&from, &dest)) {
                return Some(format!(
                    "could not put {} back after an interrupted update: {e}",
                    dest.display()
                ));
            }
            note = Some(format!("put {} back after an interrupted update", dest.display()));
        }
    }
    for dir in set_asides(parent, files, name, REPLACED) {
        discard(&dir, parent, name).ok();
    }
    for dir in set_asides(parent, files, name, LEGACY) {
        if dest.exists() {
            discard(&dir, parent, name).ok();
        } else {
            note = Some(format!(
                "kept {}: {name} is not installed, and it can't be told whether it was uninstalled or its update \
                 was interrupted; rename it to {name} to get it back",
                dir.display()
            ));
        }
    }
    note
}

/// Puts back the folders in `parent` that a change set aside and never replaced, as when the launcher closed
/// between the two renames of an update, and deletes what else was set aside. A folder another launcher is
/// changing is left alone. Gives a line for each folder put back.
pub fn recover(parent: &Path) -> Vec<String> {
    let files = entries(parent);
    for file in files.iter().filter(|f| f.starts_with(REMOVED)) {
        std::fs::remove_dir_all(parent.join(file)).ok();
    }
    let names: BTreeSet<&str> = files
        .iter()
        .filter_map(|f| set_aside_from(f, REPLACED).or_else(|| set_aside_from(f, LEGACY)))
        .collect();
    let mut held: BTreeMap<&str, Option<SwapLock>> = BTreeMap::new();
    for name in names {
        match lock(parent, name) {
            Some(None) => {}
            guard => {
                held.insert(name, guard.flatten());
            }
        }
    }
    held.keys()
        .filter_map(|name| settle(parent, name, &files))
        .collect()
}

/// Deletes the unpacked and staged copies that installs cut short left in `parent`. One a running install
/// holds is left alone, as is a staged copy that still marks a set aside folder as the one to put back.
pub fn sweep(parent: &Path) -> Vec<String> {
    let files = entries(parent);
    let marks = |staging: &Path| {
        files.iter().any(|f| {
            set_aside_from(f, LEGACY).is_some_and(|name| {
                !parent.join(name).exists()
                    && parent.join(f).exists()
                    && (file_name(staging) == format!("{STAGING}{name}")
                        || manifest_id(staging).is_some_and(|id| id == name))
            })
        })
    };
    let mut notes = Vec::new();
    for file in &files {
        if !file.starts_with(STAGING) && !file.starts_with(UNPACK) {
            continue;
        }
        let dir = parent.join(file);
        let guard = lock(parent, file);
        if matches!(guard, Some(None)) || marks(&dir) {
            continue;
        }
        if std::fs::remove_dir_all(&dir).is_ok() {
            notes.push(format!("deleted the unfinished install files {}", dir.display()));
        }
    }
    notes
}

fn in_use(what: &str, dir: &Path, e: &std::io::Error) -> Error {
    Error::Other(format!(
        "could not {what} {}: {e}; if the game or another Swofty Launcher window is open, close it and try \
         again; if neither is, your antivirus may still be checking the files, so try again in a minute",
        dir.display()
    ))
}

type Rename<'a> = &'a mut dyn FnMut(&Path, &Path) -> std::io::Result<()>;

/// Puts the folder `staging` at `dest`, replacing the folder there.
pub fn swap_in(staging: &Path, dest: &Path) -> Result<()> {
    swap_in_with(staging, dest, None, &mut |from, to| std::fs::rename(from, to))
}

/// [`swap_in`] that moves the folder there to `kept` for good. With `may_copy`, one that can't be moved because `kept`
/// is on another disk is copied there first.
pub(crate) fn swap_in_keeping(staging: &Path, dest: &Path, kept: &Path, may_copy: bool) -> Result<()> {
    swap_in_keeping_with(staging, dest, kept, may_copy, &mut |from, to| {
        std::fs::rename(from, to)
    })
}

fn swap_in_keeping_with(
    staging: &Path,
    dest: &Path,
    kept: &Path,
    may_copy: bool,
    rename: Rename,
) -> Result<()> {
    match swap_in_with(staging, dest, Some(kept), rename) {
        Err(Error::Io { source, .. }) if may_copy && source.kind() == ErrorKind::CrossesDevices => {
            replaced::copy_whole(dest, kept)
                .and_then(|()| swap_in_with(staging, dest, None, rename))
                .inspect_err(|_| {
                    // While `dest` is missing this may be the only whole copy.
                    if dest.exists() {
                        std::fs::remove_dir_all(kept).ok();
                    }
                })
        }
        done => done,
    }
}

fn swap_in_with(staging: &Path, dest: &Path, kept: Option<&Path>, rename: Rename) -> Result<()> {
    let parent = dest.parent().unwrap_or(dest);
    let name = file_name(dest);
    let held = swap_lock_for(&locks(parent).join(&name), &name)?;
    let old = dest
        .exists()
        .then(|| kept.map_or_else(|| aside(dest, REPLACED), Path::to_path_buf));
    if let Some(old) = &old
        && let Err(e) = waiting_out_locks(|| rename(dest, old))
    {
        if e.kind() == ErrorKind::CrossesDevices {
            return Err(io_err(dest)(e));
        }
        return Err(in_use("replace", dest, &e));
    }
    if let Err(e) = waiting_out_locks(|| rename(staging, dest)) {
        if let Some(old) = &old {
            waiting_out_locks(|| rename(old, dest)).ok();
        }
        return Err(in_use("replace", dest, &e));
    }
    if let Some(old) = old.filter(|_| kept.is_none()) {
        discard(&old, parent, &name).ok();
    }
    drop(held);
    recover(parent);
    Ok(())
}

/// Deletes the folder `dir` whole.
pub fn remove(dir: &Path) -> Result<()> {
    let parent = dir.parent().unwrap_or(dir);
    let name = file_name(dir);
    let held = swap_lock_for(&locks(parent).join(&name), &name)?;
    for file in entries(parent) {
        if [REPLACED, LEGACY]
            .iter()
            .any(|prefix| set_aside_from(&file, prefix) == Some(name.as_str()))
        {
            discard(&parent.join(file), parent, &name).map_err(|e| in_use("remove", dir, &e))?;
        }
    }
    discard(dir, parent, &name).map_err(|e| in_use("remove", dir, &e))?;
    drop(held);
    recover(parent);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("swofty-swap-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let parent = root.join("addons");
        std::fs::create_dir_all(&parent).unwrap();
        parent
    }

    fn folder(dir: &Path, file: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(file), b"{}").unwrap();
    }

    fn installed(dir: &Path, marker: &str) {
        folder(dir, "swofty.json");
        folder(dir, marker);
    }

    fn done(parent: &Path) {
        std::fs::remove_dir_all(parent.parent().unwrap()).ok();
    }

    #[test]
    fn a_swap_that_could_not_finish_or_undo_is_put_back() {
        let parent = tmp("stopped");
        let dest = parent.join("a.season-2010");
        installed(&dest, "old.txt");
        let incoming = parent.join("incoming");
        folder(&incoming, "new.txt");
        let mut renames = 0;
        let failed = swap_in_with(&incoming, &dest, None, &mut |from, to| {
            renames += 1;
            match renames {
                1 => std::fs::rename(from, to),
                _ => Err(std::io::Error::other("stopped")),
            }
        });
        assert!(failed.is_err());
        assert!(!dest.exists());
        assert_eq!(recover(&parent).len(), 1);
        assert!(dest.join("old.txt").is_file());
        done(&parent);
    }

    #[test]
    fn a_folder_kept_on_another_disk_is_copied_there_only_when_asked() {
        let parent = tmp("other-disk");
        let dest = parent.join("a.season");
        installed(&dest, "old.txt");
        folder(&dest.join("data/empty"), "deep.txt");
        let incoming = parent.join("incoming");
        folder(&incoming, "new.txt");
        let disk = parent.with_file_name("disk");
        std::fs::create_dir_all(&disk).unwrap();
        let mut rename = |from: &Path, to: &Path| match to.starts_with(&disk) {
            true => Err(std::io::Error::from(ErrorKind::CrossesDevices)),
            false => std::fs::rename(from, to),
        };
        let unchanged = || dest.join("old.txt").is_file() && incoming.join("new.txt").is_file();

        let kept = disk.join("kept");
        let refused = swap_in_keeping_with(&incoming, &dest, &kept, false, &mut rename).unwrap_err();
        assert!(matches!(&refused, Error::Io { source, .. } if source.kind() == ErrorKind::CrossesDevices));
        assert!(unchanged() && !kept.exists());

        std::fs::write(disk.join("full"), b"").unwrap();
        let no_room = disk.join("full/kept");
        assert!(swap_in_keeping_with(&incoming, &dest, &no_room, true, &mut rename).is_err());
        assert!(unchanged(), "a copy that fails replaces nothing");

        swap_in_keeping_with(&incoming, &dest, &kept, true, &mut rename).unwrap();
        assert!(kept.join("old.txt").is_file() && kept.join("data/empty/deep.txt").is_file());
        assert!(dest.join("new.txt").is_file() && !dest.join("old.txt").exists());
        assert_eq!(entries(&parent), ["a.season"]);
        done(&parent);
    }

    #[test]
    fn a_released_launchers_set_aside_copy_is_put_back_while_the_new_one_is_staged() {
        let parent = tmp("legacy");
        installed(&parent.join(".old-a.season-7-0"), "old.txt");
        folder(&parent.join(".staging-a.season"), "new.txt");
        installed(&parent.join(".old-a.gone-7-1"), "old.txt");
        assert!(sweep(&parent).is_empty());
        assert_eq!(recover(&parent).len(), 2);
        assert!(parent.join("a.season/old.txt").is_file());
        assert!(!parent.join("a.gone").exists());
        assert!(parent.join(".old-a.gone-7-1/old.txt").is_file());
        assert_eq!(sweep(&parent).len(), 1);
        let mut left = entries(&parent);
        left.sort();
        assert_eq!(left, [".old-a.gone-7-1", "a.season"]);
        installed(&parent.join("a.gone"), "again.txt");
        assert!(recover(&parent).is_empty());
        assert!(!parent.join(".old-a.gone-7-1").exists());
        done(&parent);
    }

    #[test]
    fn a_released_launchers_level_is_put_back_by_the_id_of_its_staged_copy() {
        let parent = tmp("level");
        folder(&parent.join(".old-lvl-7-0"), "level.json");
        let staging = parent.join(".staging-7-1");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("level.json"), br#"{"id":"lvl"}"#).unwrap();
        recover(&parent);
        assert!(parent.join("lvl/level.json").is_file());
        done(&parent);
    }

    #[test]
    fn the_newer_whole_copy_wins_and_a_finished_swap_brings_nothing_back() {
        let parent = tmp("two");
        std::fs::create_dir_all(parent.join(".prev-a.two-7-0")).unwrap();
        installed(&parent.join(".prev-a.two-7-1"), "whole.txt");
        installed(&parent.join("a.done"), "new.txt");
        installed(&parent.join(".prev-a.done-7-2"), "old.txt");
        recover(&parent);
        assert!(parent.join("a.two/whole.txt").is_file());
        let mut left = entries(&parent);
        left.sort();
        assert_eq!(left, ["a.done", "a.two"]);
        done(&parent);
    }

    #[test]
    fn a_folder_another_launcher_is_changing_is_left_alone() {
        let parent = tmp("held");
        installed(&parent.join(".prev-a.held-7-0"), "old.txt");
        folder(&parent.join(".staging-a.held"), "new.txt");
        let change = lock(&parent, "a.held").flatten();
        let staging = lock(&parent, ".staging-a.held").flatten();
        assert!(recover(&parent).is_empty());
        assert!(sweep(&parent).is_empty());
        assert!(!parent.join("a.held").exists());
        drop((change, staging));
        assert_eq!(recover(&parent).len(), 1);
        assert_eq!(sweep(&parent).len(), 1);
        done(&parent);
    }

    #[test]
    fn a_removed_folder_stays_removed() {
        let parent = tmp("removed");
        let dest = parent.join("a.gone");
        installed(&dest, "new.txt");
        installed(&parent.join(".prev-a.gone-7-0"), "old.txt");
        installed(&parent.join(".old-a.gone-7-1"), "older.txt");
        remove(&dest).unwrap();
        assert!(recover(&parent).is_empty());
        assert!(entries(&parent).is_empty());
        done(&parent);
    }
}
