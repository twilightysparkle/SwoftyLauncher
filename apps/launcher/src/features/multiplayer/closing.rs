//! Closing the launcher leaves its room, the same way as the Leave button does. A launcher that only starts again (an
//! update, as administrator, a moved data folder) stays in it, and so does one that never got to close: the room server
//! waits for those.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use gpui_kit::*;
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, Link};
use swofty_core::online::multiplayer::client::Session;
use swofty_i18n::tr;

use super::state::Multiplayer;
use crate::app::{app_log::note, ending, one_launcher};
use crate::shell::Shell;

/// How long an F1 25 room's session gets to leave: it cancels what the game does, then tells the room server.
const RACE_WAIT: Duration = Duration::from_secs(12);
/// How long an F1 Manager 2024 room gets. Its module sends the host's last days first and gives up by itself.
const MANAGER_WAIT: Duration = Duration::from_secs(25);
const LOOK_EVERY: Duration = Duration::from_millis(50);

static STAYS: AtomicBool = AtomicBool::new(false);
static ROOMS: Mutex<Rooms> = Mutex::new(Rooms {
    race: None,
    manager: None,
});

struct Rooms {
    race: Option<Session>,
    /// The sign-in the F1 Manager 2024 room is left with.
    manager: Option<String>,
}

/// The launcher closes to start again and stays in its room.
pub(crate) fn stay() {
    STAYS.store(true, Ordering::Relaxed);
}

/// A room whose game runs as the player closes the launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Playing {
    Race { host: bool },
    Manager { host: bool },
}

impl Playing {
    /// What closing the launcher does to it.
    pub(crate) fn line(self) -> &'static str {
        match self {
            Self::Race { host: true } => tr(
                "Your room's game is still running. Closing the launcher closes the room for everyone, and F1 25 with it.",
            ),
            Self::Race { host: false } => tr(
                "Your room's game is still running. Closing the launcher takes you out of the room and closes F1 25.",
            ),
            Self::Manager { host: true } => tr(
                "Your room's game is still running. Closing the launcher closes the room for everyone. The career is kept.",
            ),
            Self::Manager { host: false } => tr(
                "Your room's game is still running. Closing the launcher takes you out of the room. The AI runs your team until you come back.",
            ),
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Race { host: true } | Self::Manager { host: true } => {
                tr("Close the launcher and your room?")
            }
            _ => tr("Close the launcher and leave the room?"),
        }
    }
}

/// Whether this launcher is still in the F1 Manager 2024 room it shows. One that closed, or that another launcher of
/// the account has now, isn't left by closing this one.
fn still_in(room: bool, elsewhere: bool, link: Option<&Link>) -> bool {
    room && !elsewhere && !matches!(link, Some(Link::Closed(_)))
}

impl Shell {
    fn manager_still_in(&self) -> bool {
        still_in(
            self.manager_in_room(),
            self.manager.held.is_some(),
            self.manager.view.link.as_ref(),
        )
    }

    /// The room that closing the launcher takes the player out of while they play in it.
    pub(crate) fn playing_in_room(&self) -> Option<Playing> {
        if let Some(session) = &self.rooms.session
            && !self.rooms.leaving
            && self.game.processes.iter().any(|g| g.is_in(session.game_dir()))
        {
            let host = self.rooms.state.as_ref().is_some_and(|s| s.host);
            return Some(Playing::Race { host });
        }
        let room = self.manager.view.room.as_ref()?;
        (self.manager_still_in() && self.manager_running()).then_some(Playing::Manager { host: room.host })
    }

    /// The player closes the launcher while they play in a room: its F1 25 closes too, as when they leave it.
    pub(crate) fn close_played_room(&mut self) {
        if matches!(self.playing_in_room(), Some(Playing::Race { .. })) {
            Multiplayer::close_room_game(self);
        }
    }

    /// Takes the launcher's rooms along for [`finish`], as the launcher ends.
    pub(crate) fn rooms_at_end(&mut self) {
        let race = self.rooms.session.take();
        if STAYS.load(Ordering::Relaxed) {
            // Dropping a session leaves its room.
            if let Some(race) = race {
                std::mem::forget(race);
            }
            return;
        }
        if race.is_some() {
            super::kept_room::forget(&self.store.root);
        }
        let manager = self.manager_still_in().then(|| self.manager_token()).flatten();
        let mut rooms = ROOMS.lock().unwrap_or_else(|e| e.into_inner());
        rooms.race = race.or(rooms.race.take());
        rooms.manager = manager.or(rooms.manager.take());
    }
}

/// Ends the launcher once the system asks for it, as when the computer shuts down.
pub(crate) fn follow_the_system(cx: &mut App) {
    ending::listen();
    cx.spawn(async move |cx| {
        while !ending::asked() {
            cx.background_executor().timer(Duration::from_millis(250)).await;
        }
        note("the system asks the launcher to end");
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Leaves the rooms the launcher was in. Its window is closed already, and it ends after this.
pub(crate) fn finish() {
    let (race, manager) = {
        let mut rooms = ROOMS.lock().unwrap_or_else(|e| e.into_inner());
        (rooms.race.take(), rooms.manager.take())
    };
    if STAYS.load(Ordering::Relaxed) {
        if let Some(race) = race {
            std::mem::forget(race);
        }
        note("closing to start again: staying in the room");
        return;
    }
    if race.is_none() && manager.is_none() {
        return;
    }
    one_launcher::closing();
    if let Some(session) = &race {
        note("closing: leaving the F1 25 room");
        session.leave();
    }
    let left = manager.map(|token| {
        note("closing: leaving the F1 Manager 2024 room");
        in_time(move || match mp::loaded() {
            Some(client) => client.leave(&token),
            None => Err("the room software isn't loaded".to_owned()),
        })
    });
    if let Some(session) = race {
        let gone = until(RACE_WAIT, || session.is_finished());
        note(&format!("closing: left the F1 25 room: {gone}"));
    }
    if let Some(left) = left {
        match left.recv_timeout(MANAGER_WAIT) {
            Ok(Ok(None)) => note("closing: left the F1 Manager 2024 room"),
            Ok(Ok(Some(last))) => {
                let why = last.why.map(|why| format!(" ({why})")).unwrap_or_default();
                note(&format!(
                    "closing: left the F1 Manager 2024 room; its last days are on the server: {}{why}",
                    last.saved
                ));
            }
            Ok(Err(e)) => note(&format!("closing: couldn't leave the F1 Manager 2024 room: {e}")),
            Err(_) => note("closing: leaving the F1 Manager 2024 room took too long"),
        }
    }
}

fn in_time<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
    let (done, wait) = mpsc::channel();
    std::thread::spawn(move || done.send(job()).ok());
    wait
}

fn until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let began = Instant::now();
    while !done() {
        if began.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(LOOK_EVERY);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_room_that_closed_or_is_open_elsewhere_is_not_left() {
        assert!(still_in(true, false, Some(&Link::Live)));
        assert!(still_in(true, false, Some(&Link::Down("lost".into()))));
        assert!(still_in(true, false, None), "the watcher just starts");
        assert!(!still_in(true, false, Some(&Link::Closed("over".into()))));
        assert!(!still_in(true, true, Some(&Link::Live)));
        assert!(!still_in(false, false, None));
    }

    #[test]
    fn a_host_is_told_that_the_room_closes_for_everyone() {
        for (host, words) in [(true, "for everyone"), (false, "takes you out of the room")] {
            for room in [Playing::Race { host }, Playing::Manager { host }] {
                assert!(room.line().contains(words), "{room:?}");
                assert_eq!(room.title().contains("your room"), host);
            }
        }
    }

    #[test]
    fn leaving_is_waited_for_only_so_long() {
        let began = Instant::now();
        assert!(!until(Duration::from_millis(120), || false));
        assert!(began.elapsed() < Duration::from_secs(5));
        assert!(until(Duration::ZERO, || true));
        assert_eq!(in_time(|| 7).recv_timeout(Duration::from_secs(5)), Ok(7));
    }
}
