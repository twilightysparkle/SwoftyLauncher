//! Removing the empty folders a restore leaves behind. One that Windows will not remove costs the player nothing,
//! so it is left in place rather than stopping the restore, which may still have the game's own files to put back.

use std::collections::BTreeSet;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use super::LOADER_DIR;
use crate::game_folder::placed;
use crate::{Result, io_err, is_locked_file_error, still_locked};

const REMOVE: &dyn Fn(&Path) -> io::Result<()> = &remove_folder;

fn remove_folder(dir: &Path) -> io::Result<()> {
    std::fs::remove_dir(dir)
}

const DELAYS_MS: [u64; 5] = [50, 150, 300, 600, 1000];

/// The folders of one restore. A locked one is waited for only until one has stayed, so a folder tree that
/// Windows holds costs the delays once, and what stayed is logged in one line when this is dropped.
pub(crate) struct Folders<'a> {
    game: Option<&'a Path>,
    ours: BTreeSet<String>,
    remove: &'a dyn Fn(&Path) -> io::Result<()>,
    left: Vec<PathBuf>,
}

impl<'a> Folders<'a> {
    /// Folders whose attributes are left as they are.
    pub(crate) fn new() -> Self {
        Self::with(REMOVE)
    }

    pub(crate) fn with(remove: &'a dyn Fn(&Path) -> io::Result<()>) -> Self {
        Self {
            game: None,
            ours: BTreeSet::new(),
            remove,
            left: Vec::new(),
        }
    }

    /// Also clear a read-only attribute that keeps one of `ours` (game paths, as [`placed::key`] makes them)
    /// below `game`'s loader folder. OneDrive sets it on the folders it syncs.
    pub(crate) fn made_by_us(mut self, game: &'a Path, ours: BTreeSet<String>) -> Self {
        self.game = Some(game);
        self.ours = ours;
        self
    }

    /// Removes the empty folder `dir`. False when it is locked and stays; an error when it holds a file or
    /// cannot be removed for another reason.
    pub(crate) fn remove(&mut self, dir: &Path) -> Result<bool> {
        let locked = |r: &io::Result<()>| r.as_ref().is_err_and(is_locked_file_error);
        let mut done = (self.remove)(dir);
        if locked(&done) && self.may_clear(dir) && crate::clear_readonly(dir) {
            done = (self.remove)(dir);
        }
        let waits = self.left.is_empty();
        if waits {
            for ms in DELAYS_MS {
                if !locked(&done) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(ms));
                done = (self.remove)(dir);
            }
        }
        match done {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
            Err(e) if is_locked_file_error(&e) && holds_no_files(dir) => {
                self.left.push(dir.to_owned());
                Ok(false)
            }
            Err(e) if is_locked_file_error(&e) => Err(still_locked(dir, &e, waits)),
            Err(e) => Err(io_err(dir)(e)),
        }
    }

    /// Whether `dir` is one the launcher made below the loader folder, reached through no link or junction.
    fn may_clear(&self, dir: &Path) -> bool {
        let Some(game) = self.game else {
            return false;
        };
        let Ok(rel) = dir.strip_prefix(game) else {
            return false;
        };
        let mut at = game.to_path_buf();
        let mut parts = Vec::new();
        for c in rel.components() {
            let Component::Normal(name) = c else {
                return false;
            };
            at.push(name);
            if !std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_dir()) {
                return false;
            }
            parts.push(name.to_string_lossy().into_owned());
        }
        parts.first().is_some_and(|p| p.eq_ignore_ascii_case(LOADER_DIR))
            && self.ours.contains(&placed::key(&parts.join("/")))
    }
}

impl Drop for Folders<'_> {
    fn drop(&mut self) {
        if let Some(first) = self.left.first() {
            eprintln!(
                "left {} empty folder(s) in place that could not be removed, the first {}",
                self.left.len(),
                first.display()
            );
        }
    }
}

pub(crate) fn holds_no_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| {
        rd.flatten()
            .all(|e| e.file_type().is_ok_and(|t| t.is_dir()) && holds_no_files(&e.path()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("swofty-folders-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn folders_that_stay_locked_are_waited_for_once() {
        let root = scratch("once");
        let tries = std::cell::Cell::new(0);
        let remove = |_: &Path| {
            tries.set(tries.get() + 1);
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        };
        let mut folders = Folders::with(&remove);
        for name in ["a", "b", "c"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            assert!(!folders.remove(&root.join(name)).unwrap());
        }
        assert_eq!(tries.get(), 1 + DELAYS_MS.len() + 2);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn only_folders_the_launcher_made_in_the_loader_folder_are_cleared() {
        let game = scratch("may-clear");
        for dir in ["swofty/ui", "swofty/other", "videos"] {
            std::fs::create_dir_all(game.join(dir)).unwrap();
        }
        let ours = ["swofty/ui", "videos", "swofty/link"].map(placed::key).into();
        let folders = Folders::new().made_by_us(&game, ours);
        assert!(folders.may_clear(&game.join("swofty/ui")));
        assert!(!folders.may_clear(&game.join("swofty/other")));
        assert!(!folders.may_clear(&game.join("videos")));
        assert!(!folders.may_clear(&game.join("swofty/ui/../other")));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(game.join("videos"), game.join("swofty/link")).unwrap();
            assert!(!folders.may_clear(&game.join("swofty/link")));
        }
        std::fs::remove_dir_all(&game).ok();
    }
}
