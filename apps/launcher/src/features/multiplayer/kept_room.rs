//! The F1 25 room this player hosts, written down while they host it, so that a launcher that crashed can ask at its
//! next start whether they go back. Leaving the room or closing the launcher removes it. An F1 Manager 2024 room needs
//! none of this: its module keeps the room itself and connects to it again.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use gpui_kit::component::WindowExt;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use swofty_i18n::{tr, trf};

use super::model::Start;
use crate::app::app_log::note;
use crate::services::game::now_secs;
use crate::shell::{Page, Shell};
use crate::ui::Answers;

/// How long the room server keeps an F1 25 room whose host is gone.
const ROOM_WAITS: f64 = 90.;
/// The same for a career room.
const CAREER_WAITS: f64 = 300.;
/// How often the time of the last sign of life is written. The room waits from a later moment than that, never from an
/// earlier one.
const EVERY: f64 = 5.;
const FILE: &str = "state/hosted-room.json";

static KEEPER: Mutex<Keeper> = Mutex::new(Keeper::new());

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    code: String,
    account: String,
    seen: f64,
    /// A career room; a note from before it said so is taken for a race room.
    #[serde(default)]
    career: bool,
}

impl Kept {
    /// The seconds the room is sure to wait still; none once they ran out, or when the clock was set back.
    fn left(&self, now: f64) -> Option<f64> {
        let gone = now - self.seen;
        let waits = if self.career { CAREER_WAITS } else { ROOM_WAITS };
        (-EVERY..waits).contains(&gone).then(|| waits - gone.max(0.))
    }
}

/// Where this launcher stands with its F1 25 room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Now<'a> {
    /// The room's code, and whether it is a career room.
    Hosts(&'a str, bool),
    /// A room is being opened, or couldn't be and still shows why.
    Opens,
    /// In no room, or in another player's.
    Hostless,
}

#[derive(Debug)]
struct Keeper {
    read: bool,
    kept: Option<Kept>,
    /// This launcher hosted the room or was on its way there, so being out of it means that it was left.
    been: bool,
    asked: bool,
}

impl Keeper {
    const fn new() -> Self {
        Self {
            read: false,
            kept: None,
            been: false,
            asked: false,
        }
    }

    /// Follows the room. Gives the room to ask about, once in a launcher's life.
    fn follow(&mut self, root: &Path, now: f64, account: Option<&str>, at: Now, free: bool) -> Option<Kept> {
        if !std::mem::replace(&mut self.read, true) {
            self.kept = read(root);
        }
        match at {
            Now::Hosts(code, career) => {
                self.been = true;
                let account = account?;
                let fresh = self.kept.as_ref().is_some_and(|k| {
                    k.code == code
                        && k.account == account
                        && k.career == career
                        && (0. ..EVERY).contains(&(now - k.seen))
                });
                if !fresh {
                    let kept = Kept {
                        code: code.to_owned(),
                        account: account.to_owned(),
                        seen: now,
                        career,
                    };
                    if let Err(e) = write(root, &kept) {
                        note(&format!("multiplayer: couldn't note the hosted room: {e}"));
                    }
                    self.kept = Some(kept);
                }
                None
            }
            Now::Opens => {
                self.been = true;
                None
            }
            Now::Hostless => {
                let kept = self.kept.as_ref()?;
                if self.been || kept.left(now).is_none() || account.is_some_and(|a| a != kept.account) {
                    self.forget(root);
                    return None;
                }
                if self.asked || !free || account.is_none() {
                    return None;
                }
                self.asked = true;
                Some(kept.clone())
            }
        }
    }

    fn forget(&mut self, root: &Path) {
        self.kept = None;
        std::fs::remove_file(root.join(FILE)).ok();
    }
}

fn read(root: &Path) -> Option<Kept> {
    serde_json::from_slice(&std::fs::read(root.join(FILE)).ok()?).ok()
}

/// Whole or not at all, but not flushed to the disk: a computer that lost its power isn't back within
/// [`ROOM_WAITS`].
fn write(root: &Path, kept: &Kept) -> std::io::Result<()> {
    let path = root.join(FILE);
    let tmp: PathBuf = path.with_extension("json.tmp");
    std::fs::create_dir_all(path.parent().unwrap_or(root))?;
    std::fs::write(&tmp, serde_json::to_vec(kept)?)?;
    std::fs::rename(&tmp, &path)
}

fn keeper() -> MutexGuard<'static, Keeper> {
    KEEPER.lock().unwrap_or_else(|e| e.into_inner())
}

/// This launcher was started to go on in its room, or the player was asked: it doesn't ask any more.
pub(super) fn answered() {
    keeper().asked = true;
}

/// The player left the room or closed the launcher.
pub(super) fn forget(root: &Path) {
    keeper().forget(root);
}

/// What the question says: the room's time runs down, and what happens to an open F1 25 is named.
fn question(code: &str, left: f64, running: bool) -> String {
    let seconds = left.ceil() as u64;
    if running {
        trf!(
            "The launcher ended while you hosted room {code}. The room stays open for {seconds} s. F1 25 restarts for it, and unsaved progress is lost.",
            code = code,
            seconds = seconds
        )
    } else {
        trf!(
            "The launcher ended while you hosted room {code}. The room stays open for {seconds} s. F1 25 starts for it.",
            code = code,
            seconds = seconds
        )
    }
    .to_string()
}

impl Shell {
    pub(super) fn room_game_runs(&self) -> bool {
        self.game
            .install
            .as_ref()
            .is_some_and(|i| self.game.processes.iter().any(|g| g.is_in(&i.dir)))
    }

    /// Notes the room this player hosts, and asks after a crash whether they go back to it. Runs with the room's tick.
    pub(super) fn follow_kept_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self
            .rooms
            .session
            .as_ref()
            .filter(|_| !self.rooms.leaving)
            .map(|s| s.state());
        let at = match &state {
            Some(s) => match &s.room {
                Some(room) if s.host && !s.phase.is_over() => Now::Hosts(&room.code, room.is_career()),
                Some(_) => Now::Hostless,
                None => Now::Opens,
            },
            None if self.rooms.starting.is_some() => Now::Opens,
            None => Now::Hostless,
        };
        let account = self
            .account
            .session
            .as_ref()
            .and_then(|s| s.id.clone())
            .filter(|_| !self.rooms.demo);
        let free = self.game.install.is_some()
            && (self.nav_mp() || self.nav_coop())
            && !self.data_move_locked()
            && !window.has_active_dialog(cx);
        let (ask, counts) = {
            let mut keeper = keeper();
            let counts = keeper.asked && at == Now::Hostless && keeper.kept.is_some();
            let ask = keeper.follow(&self.store.root, now_secs(), account.as_deref(), at, free);
            (ask, counts)
        };
        if counts {
            window.refresh();
        }
        if let Some(kept) = ask {
            note("multiplayer: the launcher ended in a hosted room; asking whether to go back");
            self.ask_to_go_back(kept, window, cx);
        }
    }

    fn ask_to_go_back(&mut self, kept: Kept, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let alert = alert.title(tr("Go back to your room?"));
            let Some(left) = kept.left(now_secs()) else {
                return alert
                    .description(tr("Your room is no longer open."))
                    .ok_text(tr("OK"));
            };
            let running = shell.upgrade().is_some_and(|s| s.read(cx).room_game_runs());
            let (back, stay, room) = (shell.clone(), shell.clone(), kept.clone());
            alert
                .description(question(&kept.code, left, running))
                .footer(Answers::new(tr("Go back")).keep(tr("Not now")))
                .on_ok(move |_, window, cx| {
                    back.update(cx, |s, cx| s.go_back_to_room(&room, window, cx)).ok();
                    true
                })
                .on_cancel(move |_, _, cx| {
                    stay.update(cx, |s, _| forget(&s.store.root)).ok();
                    true
                })
        });
    }

    fn go_back_to_room(&mut self, kept: &Kept, window: &mut Window, cx: &mut Context<Self>) {
        self.open_page(Page::Multiplayer, cx);
        if kept.left(now_secs()).is_none() {
            forget(&self.store.root);
            self.rooms.notice =
                Some(tr("Your room is no longer open, so you're back at the room list.").to_owned());
            cx.notify();
            return;
        }
        self.room_open_start(Start::Return(kept.code.clone()), true, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    const CODE: &str = "F1-ABC123";
    const ME: Option<&str> = Some("1");

    struct Data(PathBuf);

    impl Data {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("swofty-kept-room-{name}-{}", std::process::id()));
            std::fs::remove_dir_all(&dir).ok();
            Self(dir)
        }

        fn noted(&self) -> bool {
            self.0.join(FILE).exists()
        }

        /// A launcher that hosted the room until `at` and then crashed.
        fn crashed(name: &str, at: f64) -> Self {
            let data = Self::new(name);
            let mut launcher = Keeper::new();
            assert_eq!(launcher.follow(&data.0, at - 60., ME, Now::Opens, true), None);
            for t in [at - 50., at - 48., at] {
                assert_eq!(
                    launcher.follow(&data.0, t, ME, Now::Hosts(CODE, false), true),
                    None
                );
            }
            assert!(data.noted());
            data
        }
    }

    impl Drop for Data {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn a_host_is_asked_once_after_a_crash() {
        let data = Data::crashed("once", 1000.);
        let mut next = Keeper::new();
        assert_eq!(next.follow(&data.0, 1010., ME, Now::Hostless, false), None);
        let kept = next
            .follow(&data.0, 1020., ME, Now::Hostless, true)
            .expect("the question");
        assert_eq!((kept.code.as_str(), kept.left(1020.)), (CODE, Some(70.)));
        assert_eq!(next.follow(&data.0, 1021., ME, Now::Hostless, true), None);
    }

    #[test]
    fn only_the_account_that_hosted_is_asked() {
        let data = Data::crashed("account", 1000.);
        let mut next = Keeper::new();
        assert_eq!(next.follow(&data.0, 1010., None, Now::Hostless, true), None);
        assert!(data.noted(), "the player may still sign in");
        assert_eq!(next.follow(&data.0, 1020., Some("2"), Now::Hostless, true), None);
        assert!(!data.noted());
        assert_eq!(next.follow(&data.0, 1030., ME, Now::Hostless, true), None);
    }

    #[test]
    fn nobody_is_asked_about_a_room_that_is_gone() {
        for (name, now) in [("late", 1090.), ("clock", 900.)] {
            let data = Data::crashed(name, 1000.);
            assert_eq!(Keeper::new().follow(&data.0, now, ME, Now::Hostless, true), None);
            assert!(!data.noted(), "{name}");
        }
        let data = Data::crashed("runs-out", 1000.);
        let mut next = Keeper::new();
        let kept = next.follow(&data.0, 1089., ME, Now::Hostless, true).unwrap();
        assert_eq!(kept.left(1089.), Some(1.));
        assert_eq!(kept.left(1090.), None, "while the question is open");
        assert_eq!(next.follow(&data.0, 1090., ME, Now::Hostless, true), None);
        assert!(!data.noted());
    }

    #[test]
    fn a_career_room_waits_longer_for_its_host() {
        let data = Data::new("career");
        Keeper::new().follow(&data.0, 1000., ME, Now::Hosts(CODE, true), true);
        let kept = Keeper::new()
            .follow(&data.0, 1200., ME, Now::Hostless, true)
            .expect("the question");
        assert_eq!(kept.left(1200.), Some(100.));
        assert_eq!(kept.left(1300.), None);
    }

    #[test]
    fn a_note_from_an_older_launcher_is_a_race_rooms() {
        let kept: Kept =
            serde_json::from_str(r#"{"code": "F1-ABC123", "account": "1", "seen": 1000.0}"#).unwrap();
        assert_eq!(kept.left(1080.), Some(10.));
        assert_eq!(kept.left(1090.), None);
    }

    #[test]
    fn a_room_that_was_left_is_not_asked_about() {
        let data = Data::new("left");
        let mut launcher = Keeper::new();
        launcher.follow(&data.0, 1000., ME, Now::Hosts(CODE, false), true);
        assert_eq!(launcher.follow(&data.0, 1001., ME, Now::Hostless, true), None);
        assert!(!data.noted(), "left");
        launcher.follow(&data.0, 1002., ME, Now::Hosts(CODE, false), true);
        launcher.forget(&data.0);
        assert!(!data.noted(), "the launcher closed");
        assert_eq!(
            Keeper::new().follow(&data.0, 1003., ME, Now::Hostless, true),
            None
        );
    }

    #[test]
    fn a_way_back_that_ends_at_the_server_is_not_asked_about_again() {
        let data = Data::crashed("refused", 1000.);
        let mut next = Keeper::new();
        assert!(next.follow(&data.0, 1010., ME, Now::Hostless, true).is_some());
        for t in [1011., 1020.] {
            assert_eq!(next.follow(&data.0, t, ME, Now::Opens, true), None);
        }
        assert_eq!(read(&data.0).unwrap().seen, 1000., "not in the room");
        assert_eq!(next.follow(&data.0, 1021., ME, Now::Hostless, true), None);
        assert!(!data.noted());
    }

    #[test]
    fn a_second_crash_asks_again() {
        let data = Data::crashed("twice", 1000.);
        let mut second = Keeper::new();
        assert!(second.follow(&data.0, 1010., ME, Now::Hostless, true).is_some());
        // It crashes with the question open, and the next one on the way back.
        let mut third = Keeper::new();
        let kept = third.follow(&data.0, 1020., ME, Now::Hostless, true).unwrap();
        assert_eq!(kept.left(1020.), Some(70.));
        third.follow(&data.0, 1021., ME, Now::Opens, true);
        let mut fourth = Keeper::new();
        assert!(fourth.follow(&data.0, 1030., ME, Now::Hostless, true).is_some());
        // This one is back in the room before it crashes: the whole time runs again.
        fourth.follow(&data.0, 1031., ME, Now::Opens, true);
        fourth.follow(&data.0, 1040., ME, Now::Hosts(CODE, false), true);
        let kept = Keeper::new()
            .follow(&data.0, 1050., ME, Now::Hostless, true)
            .unwrap();
        assert_eq!(kept.left(1050.), Some(80.));
    }

    #[test]
    fn a_launcher_that_was_told_to_go_back_does_not_ask() {
        let data = Data::crashed("told", 1000.);
        let mut next = Keeper::new();
        next.asked = true;
        assert_eq!(next.follow(&data.0, 1010., ME, Now::Hostless, true), None);
        next.follow(&data.0, 1011., ME, Now::Hosts(CODE, false), true);
        assert_eq!(read(&data.0).unwrap().seen, 1011.);
    }

    #[test]
    fn a_torn_note_asks_nothing() {
        let data = Data::crashed("torn", 1000.);
        std::fs::write(data.0.join(FILE), b"{\"code\": \"F1-").unwrap();
        assert_eq!(
            Keeper::new().follow(&data.0, 1010., ME, Now::Hostless, true),
            None
        );
    }

    #[test]
    fn the_question_names_the_time_and_what_happens_to_the_game() {
        let open = question(CODE, 69.2, true);
        assert!(
            open.contains(CODE) && open.contains("70 s") && open.contains("unsaved progress is lost"),
            "{open}"
        );
        let closed = question(CODE, 5., false);
        assert!(!closed.contains("unsaved"), "{closed}");
    }
}
