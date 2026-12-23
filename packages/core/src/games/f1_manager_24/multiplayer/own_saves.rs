//! A guest's own careers around a room. Before their game starts for one, the save slots that changed since they were
//! last copied go into the data folder's [`BACKUPS`]: in game, a save of the room's career can replace one of them. And
//! when the room's career goes into a slot the player saved into themselves, the room's page says so.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::game_folder::baseline::sha256_opt;
use crate::games::f1_manager_24::saves::{self, BACKUPS};
use crate::platform::disk;
use crate::{Result, io_err};

/// What this file remembers, in the data folder.
const NOTES: &str = "games/f1_manager_24/room-saves.json";
/// How many copies of each save stay; the backups made for other reasons don't count and are never deleted here.
const KEPT: usize = 2;
/// The room the copies leave on the drive.
const SPARE: u64 = 1 << 30;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Notes {
    /// By save file.
    copied: BTreeMap<String, Copied>,
    /// The SHA-256 of what the room last wrote, by save file.
    written: BTreeMap<String, String>,
    /// The save file of the player's own that the room's career replaced.
    replaced: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Copied {
    size: u64,
    /// Milliseconds since 1970.
    modified: u64,
    /// The copies' file names in the backups, oldest first.
    files: Vec<String>,
}

static CHANGING: Mutex<()> = Mutex::new(());

fn read(root: &Path) -> Notes {
    crate::read_json(&root.join(NOTES)).unwrap_or_default()
}

fn change(root: &Path, with: impl FnOnce(&mut Notes)) -> Result<()> {
    let _held = super::lock(&CHANGING);
    let path = root.join(NOTES);
    let mut notes = read(root);
    with(&mut notes);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io_err(dir))?;
    }
    crate::write_json(&path, &notes)
}

fn key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `save0.sav` and on: the saves a player makes by hand, not the game's autosave.
fn is_slot(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix("save")?.strip_suffix(".sav"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The size of the file at `path` and when it was changed.
fn stamp(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let at = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((meta.len(), u64::try_from(at.as_millis()).ok()?))
}

/// Copies the save slots in `dir` that changed since their last copy into the backups of `root`, but the room's own
/// slot, and gives a line for what it did or couldn't.
pub(super) fn copy_changed(root: &Path, dir: &Path, room: Option<&Path>) -> Vec<String> {
    copy_with(root, dir, room, disk::free_space(root))
}

fn copy_with(root: &Path, dir: &Path, room: Option<&Path>, free: Option<u64>) -> Vec<String> {
    let known = read(root).copied;
    let mut due: Vec<(PathBuf, (u64, u64))> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_slot(p) && room != Some(p.as_path()))
        .filter_map(|p| stamp(&p).map(|s| (p, s)))
        .filter(|(p, s)| known.get(&key(p)).is_none_or(|k| (k.size, k.modified) != *s))
        .collect();
    due.sort();
    if due.is_empty() {
        return Vec::new();
    }
    let size: u64 = due.iter().map(|(_, (size, _))| size).sum();
    if free.is_some_and(|free| free < size.saturating_add(SPARE)) {
        return vec![format!(
            "your own saves weren't copied before the room's game: {} GB free",
            disk::gb(free.unwrap_or_default())
        )];
    }
    let mut lines = Vec::new();
    let mut done = 0;
    for (path, stamp) in &due {
        match copy(root, path, *stamp) {
            Ok(()) => done += 1,
            Err(e) => lines.push(format!(
                "{} wasn't copied before the room's game: {e}",
                path.display()
            )),
        }
    }
    if done > 0 {
        lines.push(format!("copied {done} of your own saves into {BACKUPS}"));
    }
    lines
}

fn copy(root: &Path, path: &Path, (size, modified): (u64, u64)) -> Result<()> {
    let to = saves::backup(root, path)?;
    let name = to
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut old = Vec::new();
    change(root, |notes| {
        let kept = notes.copied.entry(key(path)).or_default();
        (kept.size, kept.modified) = (size, modified);
        kept.files.push(name);
        let extra = kept.files.len().saturating_sub(KEPT);
        old = kept.files.drain(..extra).collect();
    })?;
    for name in old {
        if Path::new(&name).file_name().is_some_and(|n| n == name.as_str()) {
            std::fs::remove_file(root.join(BACKUPS).join(name)).ok();
        }
    }
    Ok(())
}

/// [`copy_changed`] beside the start of the game, which never waits for it. `say` takes its lines.
pub(super) fn copy_in_background(root: PathBuf, dir: PathBuf, room: Option<PathBuf>, say: fn(String)) {
    static COPYING: AtomicBool = AtomicBool::new(false);
    if COPYING.swap(true, Ordering::AcqRel) {
        return;
    }
    let started = std::thread::Builder::new()
        .name("f1m-own-saves".into())
        .spawn(move || {
            copy_changed(&root, &dir, room.as_deref())
                .into_iter()
                .for_each(say);
            COPYING.store(false, Ordering::Release);
        });
    if let Err(e) = started {
        COPYING.store(false, Ordering::Release);
        say(format!(
            "your own saves weren't copied before the room's game: {e}"
        ));
    }
}

/// Whether the slot at `path`, which the room is about to write its career `career` to, holds something other than what
/// the room wrote there last. Without a note of that, a save of the room's own career is the room's: a launcher that kept
/// no notes yet wrote it.
pub(super) fn is_players(root: &Path, path: &Path, career: Option<&str>) -> bool {
    let Some(now) = sha256_opt(path).ok().flatten().filter(|_| is_slot(path)) else {
        return false;
    };
    match read(root).written.get(&key(path)) {
        Some(written) => *written != now,
        None => {
            let there = saves::peek_meta(path).ok().flatten().map(|m| m.career_id);
            !there.is_some_and(|c| !c.is_empty() && career == Some(c.as_str()))
        }
    }
}

/// Remembers what the room wrote to `path`, and whether that replaced a save of the player's (`theirs`). A failure only
/// costs the player the note, never the save.
pub(super) fn wrote(root: &Path, path: &Path, theirs: bool) {
    let Some(now) = sha256_opt(path).ok().flatten().filter(|_| is_slot(path)) else {
        return;
    };
    change(root, |notes| {
        notes.written.insert(key(path), now);
        if theirs {
            notes.replaced = Some(key(path));
        }
    })
    .ok();
}

/// Whether the room's career replaced the player's own save in the room's slot `slot`.
pub(super) fn replaced(root: &Path, slot: &Path) -> bool {
    read(root).replaced.is_some_and(|r| r == key(slot))
}

/// The room's game is closed: what replaced a save before it is told, and what came since is the player's own game.
pub(super) fn told(root: &Path) {
    set_replaced(root, None);
}

/// Runs `put`, which only puts the player's own game back into its slot: nothing it writes is the room's.
pub(super) fn putting_back<T>(root: &Path, put: impl FnOnce() -> T) -> T {
    let before = read(root).replaced;
    let out = put();
    set_replaced(root, before);
    out
}

fn set_replaced(root: &Path, to: Option<String>) {
    if read(root).replaced != to {
        change(root, |notes| notes.replaced = to).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::f1_manager_24::saves::tests::{career_file_of, temp};

    struct Player {
        dir: PathBuf,
        root: PathBuf,
        saves: PathBuf,
    }

    impl Player {
        fn new(name: &str) -> Self {
            let dir = temp(name);
            let (root, saves) = (dir.join("data"), dir.join("saves"));
            std::fs::create_dir_all(&saves).unwrap();
            Self { dir, root, saves }
        }

        /// Saves `text`, `at` seconds after 2000.
        fn save(&self, name: &str, text: &str, at: u64) -> PathBuf {
            let path = self.saves.join(name);
            std::fs::write(&path, text).unwrap();
            let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(946_684_800 + at);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(when)
                .unwrap();
            path
        }

        fn copies(&self) -> Vec<String> {
            let mut out: Vec<String> = saves::backups(&self.root)
                .iter()
                .map(|p| std::fs::read_to_string(p).unwrap())
                .collect();
            out.sort();
            out
        }

        fn copy(&self, room: Option<&Path>) -> Vec<String> {
            copy_with(&self.root, &self.saves, room, None)
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.dir).ok();
        }
    }

    #[test]
    fn only_the_players_own_changed_slots_are_copied() {
        let p = Player::new("own-saves-changed");
        p.save("save1.sav", "mine", 1);
        p.save("save2.sav", "mine too", 1);
        let room = p.save("save3.sav", "the room's", 1);
        p.save("autosave.sav", "auto", 1);
        p.save("save1.sav.bak", "no save", 1);
        assert_eq!(p.copy(Some(&room)).len(), 1);
        assert_eq!(p.copies(), ["mine", "mine too"]);
        assert_eq!(p.copy(Some(&room)), Vec::<String>::new());
        p.save("save2.sav", "mine, on", 2);
        p.copy(Some(&room));
        assert_eq!(p.copies(), ["mine", "mine too", "mine, on"]);
    }

    #[test]
    fn the_two_newest_copies_of_a_save_stay_and_no_other_backup_goes() {
        let p = Player::new("own-saves-kept");
        let slot = p.save("save1.sav", "0, an edit's backup", 0);
        saves::backup(&p.root, &slot).unwrap();
        for n in 1..5 {
            p.save("save1.sav", &format!("{n}"), n);
            p.copy(None);
        }
        assert_eq!(p.copies(), ["0, an edit's backup", "3", "4"]);
    }

    #[test]
    fn a_full_drive_or_a_folder_that_cant_be_written_only_gives_a_line() {
        let p = Player::new("own-saves-full");
        p.save("save1.sav", "mine", 1);
        let full = copy_with(&p.root, &p.saves, None, Some(SPARE));
        assert_eq!(full.len(), 1);
        assert!(p.copies().is_empty());
        std::fs::write(&p.root, "a file where the folder goes").unwrap();
        assert_eq!(p.copy(None).len(), 1);
        std::fs::remove_file(&p.root).unwrap();
        assert_eq!(
            copy_with(&p.root, &p.dir.join("none"), None, None),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_save_the_room_did_not_write_last_is_the_players() {
        let p = Player::new("own-saves-replaced");
        let slot = p.save("save1.sav", "the room's", 1);
        assert!(
            !is_players(&p.root, &p.saves.join("save2.sav"), None),
            "nothing is there"
        );
        wrote(&p.root, &slot, false);
        assert!(!is_players(&p.root, &slot, None));
        assert!(!replaced(&p.root, &slot));
        p.save("save1.sav", "the room's, played on alone", 2);
        assert!(is_players(&p.root, &slot, None));
        p.save("save1.sav", "the room's, a day on", 3);
        wrote(&p.root, &slot, true);
        assert!(replaced(&p.root, &slot));
        let other = p.save("save2.sav", "the player's last days", 4);
        assert!(!replaced(&p.root, &other));
        putting_back(&p.root, || wrote(&p.root, &other, true));
        assert!(replaced(&p.root, &slot) && !replaced(&p.root, &other));
        told(&p.root);
        assert!(!replaced(&p.root, &slot));
        assert!(!is_players(&p.root, &slot, None));
        let auto = p.save("autosave.sav", "auto", 1);
        assert!(!is_players(&p.root, &auto, None));
    }

    #[test]
    fn a_save_of_the_rooms_career_from_before_the_notes_is_the_rooms() {
        let p = Player::new("own-saves-before-notes");
        let career = |id| career_file_of([b"main", b"older", b"oldest"], id);
        let slot = p.saves.join("save1.sav");
        std::fs::write(&slot, career("room")).unwrap();
        assert!(!is_players(&p.root, &slot, Some("room")));
        assert!(is_players(&p.root, &slot, Some("another")));
        assert!(is_players(&p.root, &slot, None));
        std::fs::write(&slot, career("")).unwrap();
        assert!(is_players(&p.root, &slot, Some("")), "nothing says whose");
        wrote(&p.root, &slot, false);
        std::fs::write(&slot, career("room")).unwrap();
        assert!(
            is_players(&p.root, &slot, Some("room")),
            "with a note, the player saved over what the room wrote"
        );
    }
}
