//! `state/game_builds.json`: which copies of the game use each build, followed from the build's first use, so
//! [`drop_superseded`](super::baseline::drop_superseded) knows when no copy needs a build's originals any more.
//!
//! A build is only followed when nothing was backed up for it before. For any other build a copy this file has never
//! seen may exist (one from before this file, or from before a damaged one was started over), so it is left out and
//! [`Builds::unused`] never names it. A copy whose drive is not connected stays listed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::baseline::Identity;
use crate::{Error, Result, io_err};

pub const FILE: &str = "state/game_builds.json";

/// The exes of each followed build, by the build's exe digest.
#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Builds(BTreeMap<String, BTreeSet<String>>);

impl Builds {
    /// What the file holds; none when it is missing or damaged.
    pub fn read(data: &Path) -> Result<Option<Self>> {
        match crate::read_json(&data.join(FILE)) {
            Ok(b) => Ok(Some(b)),
            Err(Error::Json { .. }) => Ok(None),
            Err(Error::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether every copy that ever used the build with this exe digest is now on another build or uninstalled.
    pub fn unused(&self, exe_sha256: &str) -> bool {
        self.0
            .get(exe_sha256)
            .is_some_and(|exes| exes.iter().all(|exe| uninstalled(Path::new(exe))))
    }
}

/// Notes that the game with this `exe` has the build `sha256` now. Writes only when that is news.
pub fn seen(data: &Path, exe: &Path, sha256: &str) -> Result<()> {
    let mut builds = Builds::read(data)?.unwrap_or_default();
    let exe = exe.display().to_string();
    let mut news = false;
    for (sha, exes) in &mut builds.0 {
        news |= sha != sha256 && exes.remove(&exe);
    }
    if let Some(exes) = builds.0.get_mut(sha256) {
        news |= exes.insert(exe);
    } else if !backed_up(data, sha256)? {
        builds.0.insert(sha256.to_owned(), BTreeSet::from([exe]));
        news = true;
    }
    if news {
        crate::write_json_shared(&data.join(FILE), &builds)?;
    }
    Ok(())
}

/// Whether `baseline` has a folder for the build with this exe digest, whatever is in it.
fn backed_up(data: &Path, sha256: &str) -> Result<bool> {
    let root = data.join("baseline");
    let ending = Identity {
        build_id: String::new(),
        exe_sha256: sha256.to_owned(),
    }
    .key();
    let dirs = match std::fs::read_dir(&root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        r => r.map_err(io_err(&root))?,
    };
    for dir in dirs {
        let dir = dir.map_err(io_err(&root))?;
        if dir.file_name().to_string_lossy().ends_with(&ending) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The game's folder is gone from a library folder that still holds something. On a drive that is not connected the
/// library folder is missing too, or empty when it is the folder Linux mounts the drive on.
fn uninstalled(exe: &Path) -> bool {
    let Some(game) = exe.parent() else {
        return false;
    };
    let holds_something =
        |dir: &Path| std::fs::read_dir(dir).is_ok_and(|mut d| matches!(d.next(), Some(Ok(_))));
    matches!(game.try_exists(), Ok(false)) && game.parent().is_some_and(holds_something)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("swofty-builds-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("data")).unwrap();
        dir
    }

    fn unused(data: &Path, sha: &str) -> bool {
        Builds::read(data).unwrap().unwrap().unused(sha)
    }

    #[test]
    fn a_build_is_unused_once_every_copy_of_it_moved_on() {
        let dir = temp("moved");
        let data = dir.join("data");
        let exes = ["one", "two"].map(|n| dir.join("library").join(n).join(crate::GAME_EXE));
        let (old, new) = ("1".repeat(64), "2".repeat(64));
        for exe in &exes {
            std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
            seen(&data, exe, &old).unwrap();
        }
        seen(&data, &exes[0], &new).unwrap();
        assert!(!unused(&data, &old), "the second copy still has it");

        std::fs::rename(dir.join("library"), dir.join("unplugged")).unwrap();
        seen(&data, &dir.join("elsewhere").join(crate::GAME_EXE), &new).unwrap();
        assert!(
            !unused(&data, &old),
            "the drive of the second copy is not connected"
        );

        std::fs::rename(dir.join("unplugged"), dir.join("library")).unwrap();
        std::fs::remove_dir_all(exes[1].parent().unwrap()).unwrap();
        assert!(unused(&data, &old), "the second copy was uninstalled");
        assert!(!unused(&data, &new));

        let written = std::fs::metadata(data.join(FILE)).unwrap().modified().unwrap();
        seen(&data, &exes[0], &new).unwrap();
        assert_eq!(
            std::fs::metadata(data.join(FILE)).unwrap().modified().unwrap(),
            written
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_copy_right_in_an_empty_mount_folder_still_counts() {
        let dir = temp("mount");
        let data = dir.join("data");
        let drive = dir.join("drive");
        let exe = drive.join("game").join(crate::GAME_EXE);
        let old = "1".repeat(64);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        seen(&data, &exe, &old).unwrap();
        std::fs::remove_dir_all(exe.parent().unwrap()).unwrap();
        assert!(!unused(&data, &old), "the drive is not mounted");
        std::fs::create_dir(drive.join("another game")).unwrap();
        assert!(
            unused(&data, &old),
            "the drive is mounted, and the game is not on it"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_build_backed_up_before_it_was_followed_is_never_unused() {
        let dir = temp("before");
        let data = dir.join("data");
        let exe = dir.join("game").join(crate::GAME_EXE);
        let (old, new) = ("1".repeat(64), "2".repeat(64));
        let record = |sha: &str| {
            let id = Identity {
                build_id: "7".into(),
                exe_sha256: sha.to_owned(),
            };
            std::fs::create_dir_all(data.join("baseline").join(id.key())).unwrap();
        };
        record(&old);
        seen(&data, &exe, &old).unwrap();
        seen(&data, &exe, &new).unwrap();
        record(&new);
        assert!(!unused(&data, &old));

        std::fs::write(data.join(FILE), "{").unwrap();
        assert_eq!(Builds::read(&data).unwrap(), None);
        seen(&data, &exe, &new).unwrap();
        seen(&data, &exe, &"3".repeat(64)).unwrap();
        assert!(!unused(&data, &new), "a damaged file forgets who had it");
        std::fs::remove_dir_all(&dir).ok();
    }
}
