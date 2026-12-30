//! A new room's career with one start of the game. The start that makes the career is built and armed as the room's own
//! start would be, and the module takes the open game over once the career is made and saved: the game loads the room's
//! save from its file when the new career's first screens are gone. The launcher starts the game again, as without this,
//! when that doesn't work. Off unless the module says otherwise ([`Client::one_start`]).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::json;

use super::{Client, Lines, Room, grant, lock};
use crate::games::f1_manager_24::native;

/// How long the game may take to load the room's save, with the new career's first screens before it. The time the
/// room's connection isn't there doesn't count: another start wouldn't bring it.
const TAKES: Duration = Duration::from_secs(180);
/// How much longer than [`TAKES`] a load that has begun gets: the core gives one up after 100 s.
const LOADS: Duration = Duration::from_secs(120);

/// How far the open game is with the room's save.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", content = "why", rename_all = "snake_case")]
pub enum Birth {
    /// The new career's first screens are still up.
    Waiting,
    Opening,
    Open,
    Failed(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Engine {
    pub state: String,
    pub why: String,
}

/// What the module says of a take-over.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Taken {
    /// None until the room's engine runs.
    pub birth: Option<Birth>,
    pub status: Option<Engine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Wait,
    InRoom,
    /// The game has to start again, and why.
    Again(String),
    /// The player left the room meanwhile: the open game is theirs, whatever they play in it now.
    Left,
}

impl Verdict {
    /// What it comes to for a player who is still in the room or not (`in_room`). Only a game that is still the room's
    /// is started again.
    pub fn while_in_room(self, in_room: bool) -> Self {
        match in_room {
            true => self,
            false => Self::Left,
        }
    }
}

/// The wait for a take-over.
#[derive(Debug)]
pub struct Waiting {
    at: Instant,
    spent: Duration,
}

impl Waiting {
    pub fn since(at: Instant) -> Self {
        Self {
            at,
            spent: Duration::ZERO,
        }
    }

    /// What the module's answer `said` at `now` comes to.
    pub fn look(&mut self, now: Instant, said: Result<Taken, String>) -> Verdict {
        let passed = now.duration_since(std::mem::replace(&mut self.at, now));
        let said = match said {
            Ok(s) => s,
            Err(why) => return Verdict::Again(why),
        };
        let engine = said.status.unwrap_or_default();
        if engine.state != "relay" {
            self.spent += passed;
        }
        let limit = match said.birth {
            Some(Birth::Open) => return Verdict::InRoom,
            Some(Birth::Failed(why)) => return Verdict::Again(why),
            Some(Birth::Opening) => TAKES + LOADS,
            _ => TAKES,
        };
        if self.spent < limit {
            return Verdict::Wait;
        }
        Verdict::Again(match said.birth {
            Some(Birth::Opening) => "the game didn't finish loading the room's save".to_owned(),
            Some(_) => {
                "the new career's first screens stayed up, or the in-game page never said that they are gone"
                    .to_owned()
            }
            None => format!("the room's engine never ran ({}: {})", engine.state, engine.why),
        })
    }
}

#[derive(Debug, Deserialize)]
struct Switch {
    on: bool,
}

/// What the module said to `session.one_start`. An older one refuses the question, which means off.
fn is_on(said: Result<Switch, String>) -> bool {
    said.is_ok_and(|s| s.on)
}

impl Client {
    /// Whether the module can take over the game that makes a room's career and is switched on to do it.
    pub fn one_start(&self) -> bool {
        is_on(self.read("session.one_start", json!(null)))
    }

    /// Arms the start of the game in the copy `game_dir` that makes a room's career as the room's own start: it is built
    /// with the capabilities of the multiplayer addon. Until [`Client::session_exited`].
    pub fn arm_first_start(&self, game_dir: &Path) -> Result<(), String> {
        let listed = grant::listed();
        let caps = grant::session_caps(&listed, &listed)?;
        native::write_grant(
            game_dir,
            &caps,
            None,
            crate::catalog::now_secs(),
            native::GRANT_LIFE,
        )
        .map_err(|e| e.to_string())?;
        *lock(&self.first) = Some(game_dir.to_owned());
        Ok(())
    }

    /// The copy whose open game was started by [`Client::arm_first_start`] and isn't the room's yet.
    pub fn first_start(&self) -> Option<PathBuf> {
        lock(&self.first).clone()
    }

    /// Has the module go on in `room` with the open game that made its career in the copy `game_dir`. No save is
    /// written. [`Client::taken_over`] says how it went.
    pub fn take_over(&self, game_dir: &Path, room: &Room) -> Result<Vec<String>, String> {
        let look = self.play_rooms_look();
        if let Some(stale) = crate::games::f1_manager_24::play::stale_look(&self.data, game_dir) {
            return Err(format!(
                "the game was started without the look of {}",
                stale.career
            ));
        }
        let grant = native::live_grant(game_dir, crate::catalog::now_secs())
            .ok_or("the game was started without the room's native parts")?;
        let grant = native::Grant {
            room: Some(room.code.clone()),
            ..grant
        };
        self.window
            .open(grant::Opened::of(self.room().as_ref(), game_dir));
        native::take_grant(game_dir, &grant).map_err(|e| e.to_string())?;
        lock(&self.first).take();
        self.read::<Lines>("session.take_over", json!({ "room": room.code, "grant": grant }))
            .map(|a| a.lines.into_iter().chain(look).collect())
    }

    /// Whether this launcher is still in the room `code`.
    pub fn still_in(&self, code: &str) -> bool {
        self.room().is_some_and(|r| r.code == code)
    }

    pub fn taken_over(&self) -> Result<Taken, String> {
        self.read("session.taken_over", json!(null))
    }

    /// The start [`Client::arm_first_start`] armed is over: its grant comes out.
    pub(super) fn end_first_start(&self) -> Vec<String> {
        let Some(dir) = lock(&self.first).take() else {
            return Vec::new();
        };
        match native::revoke_grant(&dir) {
            Ok(_) => Vec::new(),
            Err(e) => vec![format!("could not take the first start's native grant out: {e}")],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(birth: serde_json::Value, state: &str) -> Result<Taken, String> {
        Ok(
            serde_json::from_value(json!({ "birth": birth, "status": { "state": state, "grant": null } }))
                .unwrap(),
        )
    }

    fn after(t: Instant, secs: u64) -> Instant {
        t + Duration::from_secs(secs)
    }

    #[test]
    fn one_start_is_off_with_the_modules_switch_off_and_with_an_older_module() {
        let said = |v: serde_json::Value| serde_json::from_value(v).map_err(|e| e.to_string());
        assert!(!is_on(said(json!({ "on": false }))));
        assert!(!is_on(Err("unknown op session.one_start".into())));
        assert!(!is_on(said(json!({ "lines": [] }))));
        assert!(is_on(said(json!({ "on": true }))));
    }

    #[test]
    fn a_game_that_loaded_the_rooms_save_is_in_the_room() {
        let t = Instant::now();
        let mut w = Waiting::since(t);
        let mut look = |secs, birth| w.look(after(t, secs), said(birth, "running"));
        assert_eq!(look(1, json!(null)), Verdict::Wait);
        assert_eq!(look(100, json!({ "state": "waiting" })), Verdict::Wait);
        assert_eq!(look(250, json!({ "state": "opening" })), Verdict::Wait);
        assert_eq!(look(260, json!({ "state": "open" })), Verdict::InRoom);
    }

    #[test]
    fn a_take_over_that_fails_or_takes_too_long_starts_the_game_again_with_the_reason() {
        let t = Instant::now();
        let again = |said: Result<Taken, String>, secs| match Waiting::since(t).look(after(t, secs), said) {
            Verdict::Again(why) => why,
            v => panic!("{v:?}"),
        };
        assert_eq!(
            again(
                said(json!({ "state": "failed", "why": "no such file" }), "running"),
                1
            ),
            "no such file"
        );
        assert_eq!(again(Err("an older module".into()), 1), "an older module");
        assert!(again(said(json!({ "state": "waiting" }), "running"), 180).contains("first screens"));
        assert!(again(said(json!({ "state": "opening" }), "running"), 300).contains("loading"));
        assert!(again(said(json!(null), "core"), 180).contains("core"));
    }

    #[test]
    fn a_player_who_left_the_room_during_the_take_over_keeps_their_game() {
        let t = Instant::now();
        for (secs, answer) in [
            (900, said(json!({ "state": "waiting" }), "waiting")),
            (900, said(json!(null), "waiting")),
            (
                1,
                said(json!({ "state": "failed", "why": "no such file" }), "running"),
            ),
            (1, said(json!({ "state": "waiting" }), "running")),
            (1, Err("the room's live engine isn't running".into())),
        ] {
            let verdict = Waiting::since(t).look(after(t, secs), answer);
            assert_eq!(verdict.clone().while_in_room(true), verdict);
            assert_eq!(verdict.while_in_room(false), Verdict::Left);
        }
    }

    #[test]
    fn the_time_without_the_rooms_connection_does_not_count() {
        let t = Instant::now();
        let mut w = Waiting::since(t);
        assert_eq!(w.look(after(t, 900), said(json!(null), "relay")), Verdict::Wait);
        assert_eq!(
            w.look(after(t, 1000), said(json!({ "state": "waiting" }), "running")),
            Verdict::Wait
        );
        assert!(matches!(
            w.look(after(t, 1080), said(json!({ "state": "waiting" }), "running")),
            Verdict::Again(_)
        ));
    }
}
