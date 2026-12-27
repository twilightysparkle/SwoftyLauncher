//! The room page's warning that the PC is short of memory, before the room starts F1 25 by itself.

use std::time::{Duration, Instant};

use swofty_core::online::multiplayer::client as diag;
use swofty_core::online::multiplayer::types::SessionState;
use swofty_i18n::trn;

use super::career::is_career;
use super::tracker::Note;
use crate::shell::play_bar::low_memory::MemoryLine;

/// How long the warning shows before the room starts F1 25, counted from when it first showed.
pub(crate) const WAIT: Duration = Duration::from_secs(20);

/// Whether the room warns of too little memory: `SWOFTY_ROOM_MEMORY=0` turns the warning and its wait off.
pub(crate) fn on() -> bool {
    std::env::var_os("SWOFTY_ROOM_MEMORY").is_none_or(|v| v != "0")
}

/// The warning of one room. It holds the room's first start of F1 25 back for the rest of [`WAIT`] at most.
#[derive(Debug, Default)]
pub(crate) struct RoomMemory {
    since: Option<Instant>,
    short: bool,
    holding: bool,
    told: bool,
    done: bool,
}

impl RoomMemory {
    /// Takes in whether the PC is `short` of memory now, before the room looks for a start to take up.
    pub(crate) fn follow(&mut self, short: bool, now: Instant) {
        self.holding = false;
        self.short = short;
        // A wait that began runs on from its start, so memory that comes and goes doesn't make it longer.
        if short || self.told {
            self.since.get_or_insert(now);
        } else {
            self.since = None;
        }
    }

    /// Whether the start that is due waits at `now`: never while `others` wait for this player's game.
    pub(crate) fn holds(&mut self, others: bool, now: Instant) -> bool {
        self.holding = self.short && !self.done && !others && !self.left(now).is_zero();
        if self.holding && !std::mem::replace(&mut self.told, true) {
            diag::line("launch: the PC is short of memory; F1 25 waits for Start anyway, 20 s at most");
        }
        self.holding
    }

    fn left(&self, now: Instant) -> Duration {
        self.since.map_or(Duration::ZERO, |since| {
            WAIT.saturating_sub(now.saturating_duration_since(since))
        })
    }

    /// The whole seconds until the start that waits goes on by itself, None when none waits.
    pub(crate) fn seconds_left(&self, now: Instant) -> Option<u64> {
        self.holding
            .then(|| self.left(now).as_millis().div_ceil(1000).max(1) as u64)
    }

    /// The room's starts go on without a wait from here on.
    pub(crate) fn go(&mut self) {
        self.holding = false;
        self.done = true;
    }
}

/// Whether the other players in the room can't go on without this player's game: they join a host's lobby, and a
/// career is played together.
pub(crate) fn others_wait(state: &SessionState) -> bool {
    (state.host || is_career(state)) && state.members.iter().any(|m| !m.me && m.connected)
}

/// The warning as the room page shows it, with the seconds until a start that waits goes on.
pub(crate) fn note(line: MemoryLine, left: Option<u64>) -> Note {
    let goes_on = left.map(|s| {
        trn(
            s as usize,
            "F1 25 starts by itself in {count} second.",
            "F1 25 starts by itself in {count} seconds.",
        )
    });
    Note {
        text: line.headline,
        lines: std::iter::once(line.help).chain(goes_on).collect(),
        fixes: Vec::new(),
        retry: false,
    }
}

#[cfg(test)]
mod tests {
    use swofty_core::online::multiplayer::client::state_of;

    use super::*;
    use crate::features::multiplayer::preview::fixture;

    fn at(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    #[test]
    fn a_start_waits_while_memory_is_short_and_goes_on_by_itself() {
        let (mut m, t) = (RoomMemory::default(), Instant::now());
        m.follow(true, t);
        assert_eq!(m.seconds_left(t), None, "no start is due yet");
        assert!(m.holds(false, t));
        assert_eq!(m.seconds_left(t), Some(20));
        m.follow(true, at(t, 19));
        assert!(m.holds(false, at(t, 19)));
        assert_eq!(m.seconds_left(at(t, 19)), Some(1));
        m.follow(true, at(t, 20));
        assert!(!m.holds(false, at(t, 20)));
        assert_eq!(m.seconds_left(at(t, 20)), None);
    }

    #[test]
    fn a_warning_that_showed_long_enough_before_the_start_costs_no_time() {
        let (mut m, t) = (RoomMemory::default(), Instant::now());
        m.follow(true, t);
        m.follow(true, at(t, 25));
        assert!(!m.holds(false, at(t, 25)));
    }

    #[test]
    fn enough_memory_never_waits_and_memory_that_came_back_ends_the_wait() {
        let (mut m, t) = (RoomMemory::default(), Instant::now());
        m.follow(false, t);
        assert!(!m.holds(false, t));
        m.follow(true, at(t, 1));
        assert!(m.holds(false, at(t, 1)));
        m.follow(false, at(t, 2));
        assert!(!m.holds(false, at(t, 2)));
    }

    #[test]
    fn memory_that_comes_and_goes_does_not_make_the_wait_longer() {
        let (mut m, t) = (RoomMemory::default(), Instant::now());
        for secs in 0..20 {
            let short = secs % 2 == 0;
            m.follow(short, at(t, secs));
            assert_eq!(m.holds(false, at(t, secs)), short, "{secs} s");
        }
        m.follow(true, at(t, 20));
        assert!(!m.holds(false, at(t, 20)));
    }

    #[test]
    fn start_anyway_ends_the_wait_for_the_whole_room() {
        let (mut m, t) = (RoomMemory::default(), Instant::now());
        m.follow(true, t);
        assert!(m.holds(false, t));
        m.go();
        assert_eq!(m.seconds_left(t), None);
        assert!(!m.holds(false, t));
        m.follow(false, at(t, 60));
        m.follow(true, at(t, 90));
        assert!(!m.holds(false, at(t, 90)), "a later start of this room");
    }

    #[test]
    fn a_start_that_was_withdrawn_shows_no_countdown() {
        let (mut m, t) = (RoomMemory::default(), Instant::now());
        m.follow(true, t);
        assert!(m.holds(false, t));
        m.follow(true, at(t, 1));
        assert_eq!(m.seconds_left(at(t, 1)), None);
    }

    #[test]
    fn a_start_others_wait_for_is_never_held_back() {
        let (mut m, t) = (RoomMemory::default(), Instant::now());
        m.follow(true, t);
        assert!(m.holds(false, t));
        assert!(!m.holds(true, at(t, 1)), "someone joined during the wait");
        assert_eq!(m.seconds_left(at(t, 1)), None);
    }

    #[test]
    fn others_wait_for_a_host_and_for_a_career_partner_only() {
        let state = |name: &str, host: bool, connected: bool| {
            let mut state = state_of(fixture(name).unwrap()).unwrap();
            state.host = host;
            assert!(state.members.iter().any(|m| !m.me), "{name}");
            for m in state.members.iter_mut().filter(|m| !m.me) {
                m.connected = connected;
            }
            state
        };
        assert!(others_wait(&state("lobby-host", true, true)));
        assert!(!others_wait(&state("lobby-host", true, false)), "a host alone");
        assert!(
            !others_wait(&state("lobby", false, true)),
            "a race goes on without a guest"
        );
        assert!(others_wait(&state("career-starting", false, true)));
    }

    #[test]
    fn the_note_says_when_the_start_goes_on() {
        let line = || MemoryLine {
            headline: "short".into(),
            help: "help".into(),
            quiet: false,
        };
        assert_eq!(note(line(), None).lines, ["help"]);
        let n = note(line(), Some(12));
        assert_eq!(n.text, "short");
        assert_eq!(n.lines, ["help", "F1 25 starts by itself in 12 seconds."]);
        assert_eq!(
            note(line(), Some(1)).lines[1],
            "F1 25 starts by itself in 1 second."
        );
    }
}
