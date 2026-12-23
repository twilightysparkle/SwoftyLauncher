//! Moving this launcher from the room it is in to another one. It holds one room at a time and leaving takes the room's
//! record away, so the record and the files beside it are copied to `left/<code>` first. The career's save stays in its
//! slot and the career on the server, so the player can join it again.

use std::path::{Path, PathBuf};

use super::{Career, Client, Here, LastDays, Look, Room};

const STATE_DIR: &str = "games/f1_manager_24/mp";
const ROOM_FILE: &str = "room.json";
/// What leaving a room removes.
const GOES: [&str; 3] = [ROOM_FILE, "base.sav", "round"];
const LEFT_DIR: &str = "left";

/// What a move asks of the room server and the module.
pub trait Rooms {
    fn careers(&self) -> Result<Vec<Career>, String>;
    fn rejoin(&self, code: &str) -> Result<Room, String>;
    fn look(&self, code: &str) -> Result<Look, String>;
    fn leave(&self) -> Result<Option<LastDays>, String>;
    /// Leaves the room `code` on the server after a look.
    fn forget(&self, code: &str);
    /// The code of the room this launcher's record names now.
    fn now(&self) -> Option<String>;
}

/// [`Rooms`] through the module, for one signed-in player.
pub struct Signed<'a> {
    pub client: &'a Client,
    pub token: &'a str,
    pub user: &'a str,
    pub here: &'a Here,
}

impl Rooms for Signed<'_> {
    fn careers(&self) -> Result<Vec<Career>, String> {
        self.client.careers(self.token)
    }

    fn rejoin(&self, code: &str) -> Result<Room, String> {
        self.client.rejoin(self.token, self.here, code)
    }

    fn look(&self, code: &str) -> Result<Look, String> {
        self.client.look(self.token, self.user, self.here, code)
    }

    fn leave(&self) -> Result<Option<LastDays>, String> {
        self.client.leave(self.token)
    }

    fn forget(&self, code: &str) {
        self.client.forget(self.token, code).ok();
    }

    fn now(&self) -> Option<String> {
        self.client.room().map(|r| r.code)
    }
}

/// Where a move ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Moved {
    /// The other room plays the same career: the player keeps their team and their save.
    Back(Box<Room>),
    /// The old room is left. The other one is ready for the team pick, or says why it isn't.
    Left {
        look: Result<Look, String>,
        last: Option<LastDays>,
    },
}

/// Moves from `room` to the room `code`. An error leaves this launcher in `room`. A `closed` room is let go of only once
/// the other one answered; the server lets nobody look at a room from an open one, so that is left first. The server may
/// have the player in the other room already, from a look or a link, so a move that fails leaves it there.
pub fn switch(
    rooms: &dyn Rooms,
    root: &Path,
    room: &Room,
    code: &str,
    closed: bool,
) -> Result<Moved, String> {
    let moved = go(rooms, root, room, code, closed);
    let failed = matches!(&moved, Err(_) | Ok(Moved::Left { look: Err(_), .. }));
    // Going back to a career names its new room before the first sync, which can fail with the player rightly in it.
    if failed && rooms.now().as_deref() != Some(code) {
        rooms.forget(code);
    }
    moved
}

fn go(rooms: &dyn Rooms, root: &Path, room: &Room, code: &str, closed: bool) -> Result<Moved, String> {
    if let Some(career) = room.career.as_ref().filter(|_| !room.host) {
        let same = rooms
            .careers()?
            .iter()
            .any(|c| c.career_id == *career && c.room.as_deref() == Some(code));
        if same {
            return rooms.rejoin(code).map(|r| Moved::Back(Box::new(r)));
        }
    }
    let seen = match closed {
        true => Some(rooms.look(code)?),
        false => None,
    };
    set_aside(root, &room.code).map_err(|e| format!("the old room's files couldn't be kept: {e}"))?;
    let last = rooms.leave()?;
    Ok(Moved::Left {
        look: seen.map_or_else(|| rooms.look(code), Ok),
        last,
    })
}

/// Copies what leaving the room `code` removes to a folder of its own, and gives that folder. An earlier copy stays.
fn set_aside(root: &Path, code: &str) -> std::io::Result<PathBuf> {
    let dir = root.join(STATE_DIR);
    let name: String = code
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let left = dir.join(LEFT_DIR);
    let to = (1..)
        .map(|n| match n {
            1 => left.join(&name),
            n => left.join(format!("{name}-{n}")),
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| left.join(&name));
    std::fs::create_dir_all(&to)?;
    for item in GOES {
        copy(&dir.join(item), &to.join(item))?;
    }
    if !to.join(ROOM_FILE).is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "the room's record is missing",
        ));
    }
    Ok(to)
}

/// Copies a file or a folder. What isn't there is skipped: the room's running game replaces files of its round.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.is_dir() {
        return match std::fs::copy(from, to) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            done => done.map(drop),
        };
    }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        copy(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::games::f1_manager_24::saves::tests::temp;

    const OLD: &str = "F1-OLD001";
    const NEW: &str = "F1-NEW001";

    /// A room server with one other room, and the module's leave, which removes the room's files.
    struct Fake {
        root: PathBuf,
        /// The career the room [`NEW`] plays.
        plays: &'static str,
        gone: bool,
        stuck: bool,
        /// The careers don't load.
        mute: bool,
        /// Going back fails, and this is the room the record names then.
        back: Option<&'static str>,
        calls: RefCell<Vec<String>>,
    }

    impl Fake {
        fn new(name: &str, plays: &'static str) -> Self {
            let root = temp(name);
            let dir = root.join(STATE_DIR);
            std::fs::create_dir_all(dir.join("round")).unwrap();
            for (file, text) in [("room.json", "seat"), ("base.sav", "base"), ("round/day", "day")] {
                std::fs::write(dir.join(file), text).unwrap();
            }
            Self {
                root,
                plays,
                gone: false,
                stuck: false,
                mute: false,
                back: None,
                calls: RefCell::default(),
            }
        }

        fn call(&self, what: &str) {
            self.calls.borrow_mut().push(what.to_owned());
        }

        fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }

        fn files(&self, dir: &str) -> Vec<Option<String>> {
            let dir = self.root.join(STATE_DIR).join(dir);
            ["room.json", "base.sav", "round/day"]
                .iter()
                .map(|f| std::fs::read_to_string(dir.join(f)).ok())
                .collect()
        }
    }

    impl Rooms for Fake {
        fn careers(&self) -> Result<Vec<Career>, String> {
            self.call("careers");
            if self.mute {
                return Err("no answer".to_owned());
            }
            Ok(vec![Career {
                career_id: self.plays.to_owned(),
                room: Some(NEW.to_owned()),
                ..Career::default()
            }])
        }

        fn rejoin(&self, code: &str) -> Result<Room, String> {
            self.call("rejoin");
            if self.back.is_some() {
                return Err("no answer".to_owned());
            }
            Ok(Room {
                code: code.to_owned(),
                team: Some(3),
                ..Room::default()
            })
        }

        fn look(&self, code: &str) -> Result<Look, String> {
            self.call("look");
            match self.gone {
                true => Err("no such room".to_owned()),
                false => Ok(Look {
                    code: code.to_owned(),
                    ..Look::default()
                }),
            }
        }

        fn leave(&self) -> Result<Option<LastDays>, String> {
            self.call("leave");
            if self.stuck {
                return Err("no answer".to_owned());
            }
            let dir = self.root.join(STATE_DIR);
            std::fs::remove_file(dir.join("room.json")).unwrap();
            std::fs::remove_file(dir.join("base.sav")).unwrap();
            std::fs::remove_dir_all(dir.join("round")).unwrap();
            Ok(None)
        }

        fn forget(&self, _code: &str) {
            self.call("forget");
        }

        fn now(&self) -> Option<String> {
            Some(self.back.unwrap_or(OLD).to_owned())
        }
    }

    fn room() -> Room {
        Room {
            code: OLD.to_owned(),
            career: Some("mine".to_owned()),
            team: Some(3),
            ..Room::default()
        }
    }

    fn kept() -> Vec<Option<String>> {
        ["seat", "base", "day"].map(|t| Some(t.to_owned())).to_vec()
    }

    #[test]
    fn the_same_careers_new_room_keeps_the_seat_and_every_file() {
        for closed in [true, false] {
            let fake = Fake::new("f1m-switch-same", "mine");
            let got = switch(&fake, &fake.root, &room(), NEW, closed).unwrap();
            assert!(matches!(got, Moved::Back(r) if r.code == NEW && r.team == Some(3)));
            assert_eq!(fake.calls(), ["careers", "rejoin"]);
            assert_eq!(fake.files(""), kept());
        }
    }

    #[test]
    fn a_closed_room_goes_once_the_other_one_answered_and_its_files_are_kept() {
        let mut fake = Fake::new("f1m-switch-closed", "other");
        fake.gone = true;
        assert!(switch(&fake, &fake.root, &room(), NEW, true).is_err());
        assert_eq!(fake.calls(), ["careers", "look", "forget"]);
        assert_eq!(fake.files(""), kept(), "still in the old room");

        fake.gone = false;
        fake.calls.borrow_mut().clear();
        let got = switch(&fake, &fake.root, &room(), NEW, true).unwrap();
        assert!(matches!(got, Moved::Left { look: Ok(l), .. } if l.code == NEW));
        assert_eq!(fake.calls(), ["careers", "look", "leave"]);
        assert_eq!(fake.files("left/F1-OLD001"), kept());
    }

    #[test]
    fn an_open_room_is_left_first_and_its_files_are_kept_when_the_other_one_is_gone() {
        let mut fake = Fake::new("f1m-switch-open", "other");
        fake.gone = true;
        let got = switch(&fake, &fake.root, &room(), NEW, false).unwrap();
        assert!(matches!(got, Moved::Left { look: Err(_), .. }));
        assert_eq!(fake.calls(), ["careers", "leave", "look", "forget"]);
        assert_eq!(fake.files("left/F1-OLD001"), kept());
    }

    #[test]
    fn a_room_that_cannot_be_left_stays_and_the_other_one_is_let_go() {
        let mut fake = Fake::new("f1m-switch-stuck", "other");
        fake.stuck = true;
        assert!(switch(&fake, &fake.root, &room(), NEW, true).is_err());
        assert_eq!(fake.calls(), ["careers", "look", "leave", "forget"]);
        assert_eq!(fake.files(""), kept());
    }

    #[test]
    fn a_failed_move_leaves_the_other_room_unless_the_record_names_it() {
        let mut fake = Fake::new("f1m-switch-mute", "mine");
        fake.mute = true;
        assert!(switch(&fake, &fake.root, &room(), NEW, true).is_err());
        assert_eq!(fake.calls(), ["careers", "forget"]);

        for (now, calls) in [
            (OLD, vec!["careers", "rejoin", "forget"]),
            (NEW, vec!["careers", "rejoin"]),
        ] {
            let mut fake = Fake::new("f1m-switch-back", "mine");
            fake.back = Some(now);
            assert!(switch(&fake, &fake.root, &room(), NEW, true).is_err());
            assert_eq!(fake.calls(), calls);
            assert_eq!(fake.files(""), kept());
        }
    }

    #[test]
    fn a_file_that_went_while_the_others_are_copied_is_skipped() {
        let fake = Fake::new("f1m-switch-went", "other");
        let dir = fake.root.join(STATE_DIR);
        copy(&dir.join("round/gone"), &dir.join("copy")).unwrap();
        assert!(!dir.join("copy").exists());
        std::fs::remove_dir_all(dir.join("round")).unwrap();
        set_aside(&fake.root, OLD).unwrap();
        assert_eq!(
            fake.files("left/F1-OLD001"),
            [Some("seat".to_owned()), Some("base".to_owned()), None]
        );

        std::fs::remove_file(dir.join("room.json")).unwrap();
        assert!(switch(&fake, &fake.root, &room(), NEW, false).is_err());
        assert_eq!(
            fake.calls(),
            ["careers", "forget"],
            "no seat to keep, so nothing is left"
        );
    }

    #[test]
    fn an_earlier_copy_of_the_same_room_stays() {
        let fake = Fake::new("f1m-switch-twice", "other");
        let first = set_aside(&fake.root, OLD).unwrap();
        let second = set_aside(&fake.root, OLD).unwrap();
        assert_ne!(first, second);
        assert_eq!(fake.files("left/F1-OLD001"), kept());
        assert_eq!(fake.files("left/F1-OLD001-2"), kept());
    }
}
