//! Copies of the launcher's own pak sets in the game folder. Play keeps its sets in `Saved/Paks/`
//! ([`super::PLACE`]), and a file of the same name in `Content/Paks/` mounts above it ([`super::build::mount`]), so a
//! copy someone made there keeps overriding the current build: a season turned on since never shows. Only the names
//! the builds give their sets count, and the player's own files never do. They are moved to the data folder, all of
//! them or none, and never deleted.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use super::Place;
use super::addons::Store;
use super::applied::{self, Applied};
use crate::{Error, Result, io_err};

/// What a file takes while its move is under way: the game doesn't load it, and a move cut short is finished by the
/// next one.
const MOVING: &str = ".swofty-moving";
/// The start of the dated folder, in the game's data folder, the files are moved to.
pub const MOVED_TO: &str = "old-game-folder-files-";

/// Whether `name` is a file of a set a build makes: `zzzz_swofty_P`, the loader, the race data, a season's cars, or
/// an addon's `zzzz_swofty_<author>.<name>_<rank>_P`, each as `.pak`, `.utoc` or `.ucas`.
pub fn is_generated(name: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let Some((set, "pak" | "utoc" | "ucas")) = name.rsplit_once('.') else {
        return false;
    };
    if set == super::build::GENERATED || set == super::build::hook::LOADER {
        return true;
    }
    let Some(inner) = set
        .strip_prefix(super::build::paks::SET_PREFIX)
        .and_then(|s| s.strip_suffix("_P"))
    else {
        return false;
    };
    if let Some(year) = inner.strip_prefix("looks") {
        return year.len() == 4 && digits(year);
    }
    inner.rsplit_once('_').is_some_and(|(id, rank)| {
        digits(rank)
            && (id == "racedata"
                || id.split_once('.').is_some_and(|(author, addon)| {
                    !author.is_empty()
                        && !addon.is_empty()
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
                }))
    })
}

/// The copies in the `Content/Paks/` folder of the copy in `game_dir` and its subfolders, sorted. The folder Play
/// itself keeps files in, when that is one of them, holds no copies.
pub fn find(store: &Store, game_dir: &Path) -> Vec<PathBuf> {
    let paks = applied::PAKS_DIR
        .split('/')
        .fold(game_dir.to_path_buf(), |p, part| p.join(part));
    let mods = applied::mods_dir(game_dir);
    let in_mods =
        Place::current() == Place::Mods || Applied::read(store).is_some_and(|a| a.files_dir() == mods);
    let mut out = Vec::new();
    walk(&paks, in_mods.then_some(mods.as_path()), &mut out);
    out.sort();
    out
}

fn walk(dir: &Path, skip: Option<&Path>, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() {
            if skip != Some(path.as_path()) {
                walk(&path, skip, out);
            }
        } else if kind.is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_generated(name.trim_end_matches(MOVING)) {
                out.push(path);
            }
        }
    }
}

/// Moves every copy [`find`] names into a new dated folder in the game's data folder, keeping their places below
/// `Content/Paks/`, and gives that folder; none when there is none. When one can't be moved, all are left as they
/// were.
pub fn move_away(root: &Path, game_dir: &Path, now: i64) -> Result<Option<PathBuf>> {
    if let Some(r) = super::play::running().first() {
        return Err(Error::Other(format!(
            "F1 Manager 2024 is running (pid {}); close it first",
            r.pid
        )));
    }
    let store = Store::new(root);
    let found = find(&store, game_dir);
    if found.is_empty() {
        return Ok(None);
    }
    let paks = applied::PAKS_DIR
        .split('/')
        .fold(game_dir.to_path_buf(), |p, part| p.join(part));
    let stamp = format!("{MOVED_TO}{}", crate::games::store::stamp(now));
    let mut to = store.dir.join(&stamp);
    let mut n = 2;
    while to.exists() {
        to = store.dir.join(format!("{stamp}-{n}"));
        n += 1;
    }
    // A rename in place fails for a file that is open or may not be changed, before anything has left the folder.
    let mut held: Vec<(PathBuf, PathBuf)> = Vec::new();
    for path in found {
        // One an earlier move left is under its moving name already.
        let moving = match path.extension().is_some_and(|e| e == &MOVING[1..]) {
            true => path.clone(),
            false => {
                let moving = unused(&path);
                if let Err(e) = std::fs::rename(&path, &moving) {
                    put_back(&held);
                    return Err(io_err(&path)(e));
                }
                moving
            }
        };
        held.push((path, moving));
    }
    let mut taken = std::collections::HashSet::new();
    for (path, moving) in &held {
        let below = path.strip_prefix(&paks).unwrap_or(path);
        let mut kept = below
            .as_os_str()
            .to_string_lossy()
            .trim_end_matches(MOVING)
            .to_owned();
        // A file left by an earlier move beside a newer one of its name: both are kept.
        while !taken.insert(kept.clone()) {
            kept.push_str(MOVING);
        }
        let kept = to.join(kept);
        if let Err(e) = keep(moving, &kept) {
            // Only the copies this made: every original is still in the game folder.
            std::fs::remove_dir_all(&to).ok();
            put_back(&held);
            return Err(io_err(&kept)(e));
        }
    }
    for (_, moving) in &held {
        // What can't be removed now is kept in `to` already, isn't loaded, and goes with the next move.
        std::fs::remove_file(moving).ok();
    }
    Ok(Some(to))
}

/// The first moving name of `path` that no file has.
fn unused(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    loop {
        name.push(MOVING);
        if std::fs::symlink_metadata(&name).is_err() {
            return PathBuf::from(name);
        }
    }
}

fn put_back(held: &[(PathBuf, PathBuf)]) {
    for (path, moving) in held {
        if path != moving && std::fs::symlink_metadata(path).is_err() {
            std::fs::rename(moving, path).ok();
        }
    }
}

/// Puts the bytes of `from` at `to`: a second name for the file on the same drive, a checked copy on another.
fn keep(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // A copy over a second name of the same file would empty both.
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    if std::fs::hard_link(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)?;
    // The original is removed only for a copy that reads back the same.
    match same(from, to)? {
        true => Ok(()),
        false => Err(std::io::Error::other("the copy differs from the file")),
    }
}

fn same(a: &Path, b: &Path) -> std::io::Result<bool> {
    let mut a = BufReader::new(std::fs::File::open(a)?);
    let mut b = BufReader::new(std::fs::File::open(b)?);
    loop {
        let (left, right) = (a.fill_buf()?, b.fill_buf()?);
        let n = left.len().min(right.len());
        if n == 0 {
            return Ok(left.len() == right.len());
        }
        if left[..n] != right[..n] {
            return Ok(false);
        }
        a.consume(n);
        b.consume(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_names_the_builds_write_are_copies() {
        let ours = [
            "zzzz_swofty_P",
            "zzzz_swofty_loader_9999_P",
            "zzzz_swofty_racedata_99_P",
            "zzzz_swofty_looks2018_P",
            "zzzz_swofty_swofty.f1m-seasons-2018_13_P",
            "zzzz_swofty_alexs.f1m-more-action_14_P",
        ];
        for set in ours {
            for ext in ["pak", "utoc", "ucas"] {
                assert!(is_generated(&format!("{set}.{ext}")), "{set}.{ext}");
            }
        }
        assert!(is_generated(&format!(
            "{}.pak",
            super::super::build::paks::set_name("an_author.a_pack", 7)
        )));
        for other in [
            "zzzz_swofty.pak",
            "zzzz_swofty_P.sig",
            "zzzz_swofty_P - Copy.pak",
            "zzzz_swofty_mymod_P.pak",
            "zzzz_swofty_my_mod_1_P.pak",
            "zzzz_swofty_MyMod.Cars_1_P.pak",
            "zzzz_swofty_mymod_1_P.pak",
            "zzzz_swofty_looks_P.pak",
            "zzzz_swofty_.a_1_P.pak",
            "zzzz_swofty_a.b_P.pak",
            "zzzz_swofty_a.b_1.pak",
            "zzzzzzzz_PortraitMod_1_P.pak",
            "SepangReplaceBahrain_P.pak",
            "pakchunk0-Windows.pak",
            "swofty-changed-zzzz_swofty_P.pak.kept",
        ] {
            assert!(!is_generated(other), "{other}");
        }
    }

    struct Made(PathBuf);

    impl Made {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("swofty-f1m-old-copies-{name}-{}", std::process::id()));
            std::fs::remove_dir_all(&dir).ok();
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, rel: &str) -> PathBuf {
            let path = self.0.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, rel).unwrap();
            path
        }

        fn game(&self) -> PathBuf {
            self.0.join("game")
        }

        fn root(&self) -> PathBuf {
            self.0.join("data")
        }
    }

    impl Drop for Made {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    const PAKS: &str = "game/F1Manager24/Content/Paks";

    fn made(name: &str) -> (Made, Vec<PathBuf>, Vec<PathBuf>) {
        let t = Made::new(name);
        let copies = vec![
            t.file(&format!("{PAKS}/sub/zzzz_swofty_looks2018_P.ucas")),
            t.file(&format!("{PAKS}/zzzz_swofty_P.pak")),
        ];
        let others = vec![
            t.file(&format!("{PAKS}/a_mod_P.pak")),
            t.file(&format!("{PAKS}/pakchunk0-Windows.pak")),
            // Where Play keeps its own files under test.
            t.file(&format!("{PAKS}/~mods/zzzz_swofty_P.pak")),
        ];
        (t, copies, others)
    }

    #[test]
    fn the_copies_move_to_a_dated_folder_and_nothing_else_does() {
        let (t, copies, others) = made("moved");
        assert_eq!(find(&Store::new(&t.root()), &t.game()), copies);
        let to = move_away(&t.root(), &t.game(), 0).unwrap().unwrap();
        assert!(to.starts_with(t.root().join("games/f1_manager_24")), "{to:?}");
        assert!(to.file_name().unwrap().to_string_lossy().starts_with(MOVED_TO));
        assert!(copies.iter().all(|p| !p.exists()));
        assert!(others.iter().all(|p| p.exists()));
        assert_eq!(
            std::fs::read_to_string(to.join("sub/zzzz_swofty_looks2018_P.ucas")).unwrap(),
            format!("{PAKS}/sub/zzzz_swofty_looks2018_P.ucas")
        );
        assert!(to.join("zzzz_swofty_P.pak").is_file());
        assert_eq!(move_away(&t.root(), &t.game(), 0).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn one_that_cant_be_renamed_leaves_all_as_they_were() {
        use std::os::unix::fs::PermissionsExt;
        let (t, mut copies, _) = made("held");
        copies.push(t.file(&format!("{PAKS}/zz_locked/zzzz_swofty_P.utoc")));
        let locked = t.0.join(PAKS).join("zz_locked");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let done = move_away(&t.root(), &t.game(), 0);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(done.is_err());
        assert!(copies.iter().all(|p| p.is_file()), "{copies:?}");
        assert!(!t.root().exists());
    }

    #[test]
    fn a_leftover_beside_a_newer_file_of_its_name_keeps_both() {
        let t = Made::new("both");
        let newer = t.file(&format!("{PAKS}/zzzz_swofty_P.pak"));
        let left = t.file(&format!("{PAKS}/zzzz_swofty_P.pak{MOVING}"));
        let to = move_away(&t.root(), &t.game(), 0).unwrap().unwrap();
        assert!(!newer.exists() && !left.exists());
        let mut kept: Vec<String> = std::fs::read_dir(&to)
            .unwrap()
            .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
            .collect();
        kept.sort();
        assert_eq!(
            kept,
            [
                format!("{PAKS}/zzzz_swofty_P.pak"),
                format!("{PAKS}/zzzz_swofty_P.pak{MOVING}")
            ]
        );
    }

    #[test]
    fn a_data_folder_that_cant_be_written_leaves_all_as_they_were() {
        let (t, copies, _) = made("full");
        t.file("data");
        assert!(move_away(&t.root(), &t.game(), 0).is_err());
        assert!(copies.iter().all(|p| p.is_file()), "{copies:?}");
    }

    #[test]
    fn only_a_copy_that_reads_back_the_same_counts() {
        let t = Made::new("same");
        let a = t.file("a");
        assert!(same(&a, &a).unwrap());
        for other in ["", "b", "a longer one"] {
            let b = t.0.join("b");
            std::fs::write(&b, other).unwrap();
            assert!(!same(&a, &b).unwrap(), "{other:?}");
        }
        assert!(keep(&a, &t.0.join("b")).is_err(), "never over a file");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "a");
    }

    #[test]
    fn a_move_cut_short_is_finished_by_the_next() {
        let t = Made::new("cut");
        let left = t.file(&format!("{PAKS}/zzzz_swofty_P.pak{MOVING}"));
        let to = move_away(&t.root(), &t.game(), 0).unwrap().unwrap();
        assert!(!left.exists());
        assert!(to.join("zzzz_swofty_P.pak").is_file());
    }
}
