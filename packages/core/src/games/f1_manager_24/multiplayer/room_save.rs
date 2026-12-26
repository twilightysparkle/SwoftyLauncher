//! What the log says about the file of the room's save between the moment it is ready and the start of the game: its
//! size and a short checksum each time, and one line when it isn't the same any more. A store that syncs saves can
//! change the file in between. This only reads the file and never stops a start.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::game_folder::baseline::sha256_file;

/// How much of the SHA-256 the log shows.
const SHOWN: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Look {
    Read { size: u64, sha256: String },
    Unread(String),
}

impl Look {
    fn at(path: &Path) -> Look {
        let size = match std::fs::metadata(path) {
            Ok(m) => m.len(),
            Err(e) => return Look::Unread(e.kind().to_string()),
        };
        match sha256_file(path) {
            Ok(sha256) => Look::Read { size, sha256 },
            Err(_) => Look::Unread("the file couldn't be opened or read".into()),
        }
    }

    fn said(&self) -> String {
        match self {
            Look::Read { size, sha256 } => format!("{size} bytes, sha256 {}", &sha256[..SHOWN]),
            Look::Unread(why) => format!("not read: {why}"),
        }
    }
}

/// The room's save as it was last looked at.
#[derive(Debug)]
struct Watched {
    path: PathBuf,
    name: String,
    last: Look,
}

impl Watched {
    fn new(path: &Path) -> (Watched, String) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let last = Look::at(path);
        let line = format!("the room's save {name}, ready: {}", last.said());
        let watched = Watched {
            path: path.to_path_buf(),
            name,
            last,
        };
        (watched, line)
    }

    fn again(&mut self, when: &str) -> Vec<String> {
        let now = Look::at(&self.path);
        let mut lines = vec![format!("the room's save {}, {when}: {}", self.name, now.said())];
        if now != self.last {
            lines.push(format!(
                "the room's save {} is not the same as before: {}, now {}",
                self.name,
                self.last.said(),
                now.said()
            ));
        }
        self.last = now;
        lines
    }
}

/// What a start watches: the room's save, or nothing for a start without one.
struct Watch(Mutex<Option<Watched>>);

impl Watch {
    fn ready(&self, slot: Option<&Path>) -> Option<String> {
        let (watched, line) = slot.map(Watched::new).unzip();
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = watched;
        line
    }

    fn again(&self, when: &str) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .map(|w| w.again(when))
            .unwrap_or_default()
    }
}

static WATCH: Watch = Watch(Mutex::new(None));

/// The room's save in `slot` is ready for the start that follows; none for a room without a save here.
pub(super) fn ready(slot: Option<&Path>) -> Option<String> {
    WATCH.ready(slot)
}

/// The file again at `when`, for the log. Nothing for a start without a room's save.
pub(crate) fn again(when: &str) -> Vec<String> {
    WATCH.again(when)
}

/// The room's session is over: a later start says nothing about its save.
pub(super) fn forget() {
    WATCH.ready(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("f1m-room-save-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("save3.sav");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn private(path: &Path, lines: &[String]) {
        let folder = path.parent().unwrap().to_string_lossy().into_owned();
        assert!(lines.iter().all(|l| !l.contains(&folder)), "{lines:?}");
    }

    #[test]
    fn a_save_that_stays_the_same_gets_no_line_about_a_change() {
        let path = save("same", b"abc");
        let (mut watched, ready) = Watched::new(&path);
        assert_eq!(
            ready,
            "the room's save save3.sav, ready: 3 bytes, sha256 ba7816bf8f01"
        );
        let lines = watched.again("right before the start");
        assert_eq!(
            lines,
            ["the room's save save3.sav, right before the start: 3 bytes, sha256 ba7816bf8f01"]
        );
        private(&path, &lines);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn a_save_changed_in_between_is_said_once_with_both_checksums() {
        let path = save("changed", b"abc");
        let (mut watched, _) = Watched::new(&path);
        std::fs::write(&path, b"abd").unwrap();
        let lines = watched.again("right before the start");
        assert_eq!(lines.len(), 2, "the same size, other bytes: {lines:?}");
        assert!(lines[1].starts_with("the room's save save3.sav is not the same as before: 3 bytes, sha256 ba7816bf8f01, now 3 bytes, sha256 "));
        private(&path, &lines);
        assert_eq!(std::fs::read(&path).unwrap(), b"abd", "the file is left alone");
        assert_eq!(watched.again("once the game runs").len(), 1);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn a_save_that_cannot_be_read_is_said_and_stops_nothing() {
        let path = save("gone", b"abc");
        let (mut watched, _) = Watched::new(&path);
        std::fs::remove_file(&path).unwrap();
        let lines = watched.again("right before the start");
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].starts_with("the room's save save3.sav, right before the start: not read: "));
        private(&path, &lines);
        let (_, ready) = Watched::new(&path);
        assert!(ready.contains("not read: "), "{ready}");
        std::fs::create_dir(&path).unwrap();
        let (_, folder) = Watched::new(&path);
        private(&path, std::slice::from_ref(&folder));
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn only_a_start_for_a_room_with_a_save_says_something() {
        let path = save("room", b"abc");
        let watch = Watch(Mutex::new(None));
        assert_eq!(watch.ready(None), None);
        assert!(watch.again("right before the start").is_empty());
        assert!(watch.ready(Some(&path)).is_some());
        assert_eq!(watch.again("right before the start").len(), 1);
        watch.ready(None);
        assert!(watch.again("right before the start").is_empty());
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
