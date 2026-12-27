//! How many tracks a build may hold: the core's track limit guard lifts the game's 64 on the exe it is proven on, and
//! some builds keep to 64 there too.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::online::multiplayer::matching::is_room_profile;
use crate::store::Store;

use super::TrackRoom;

/// The core's switch for the guard.
const GUARD_VAR: &str = "SWOFTY_TRACK_LIMIT_GUARD";
/// What the lines of `track_limit_guard.cpp` start with, after the log's stamp.
const GUARD_LINE: &str = "[tracks] track limit guard";
/// How many of the newest sessions are read for the guard's line. The newest one can have none: Play makes its folder
/// before it builds.
const RECENT: usize = 8;
/// The guard logs while the game starts, so its line is near the start of a log.
const HEAD: u64 = 4 << 20;

/// Why a build keeps to the game's own 64 tracks on an exe the guard is proven on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeptTo64 {
    /// A room or a co-op career. Its players match addons and stat ids, not the tracks a build left out, so every PC
    /// has to leave out the same ones.
    Room,
    /// `SWOFTY_TRACK_LIMIT_GUARD` turns the guard off.
    Off,
    /// The guard was off or its hook failed the last time the game started.
    Failed,
}

impl KeptTo64 {
    /// The reason as a sentence of its own.
    pub fn text(self) -> &'static str {
        match self {
            Self::Room => "Rooms and co-op careers hold 64 tracks, so that every player has the same ones",
            Self::Off => "SWOFTY_TRACK_LIMIT_GUARD turns off the part of Swofty that makes room for more",
            Self::Failed => {
                "The part of Swofty that makes room for more did not start the last time the game ran. Once a start \
                 has it working, the next Play holds more again"
            }
        }
    }
}

impl TrackRoom {
    /// The room a build of `profile` has in the game in `dir`, and why it is the game's own when the exe has more.
    pub fn for_build(store: &Store, profile: &str, dir: &Path) -> (Self, Option<KeptTo64>) {
        let room = is_room_profile(profile) || crate::row_ids::lent().is_some();
        let own = std::env::var(GUARD_VAR).ok();
        Self::of(dir).kept(room, || match guard_off(&store.config().launch.env, own) {
            true => Some(KeptTo64::Off),
            false => failed_last(store).then_some(KeptTo64::Failed),
        })
    }

    pub(super) fn kept(
        self,
        room: bool,
        guard: impl FnOnce() -> Option<KeptTo64>,
    ) -> (Self, Option<KeptTo64>) {
        if self == Self::Listed {
            return (self, None);
        }
        match if room { Some(KeptTo64::Room) } else { guard() } {
            Some(why) => (Self::Listed, Some(why)),
            None => (self, None),
        }
    }
}

/// Whether the guard is off in the game's environment, where `launch.env` in config.json overrides the launcher's own.
pub(super) fn guard_off(launch_env: &BTreeMap<String, String>, own: Option<String>) -> bool {
    let set = launch_env
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(GUARD_VAR))
        .map(|(_, v)| v.clone());
    // The values `switch_off` in the core's guards/env.hpp takes.
    set.or(own).is_some_and(|v| v == "0" || v == "off")
}

/// Whether the newest session whose log names the guard ended without it. The guard tries at every start, so a start
/// where it works clears this.
pub(super) fn failed_last(store: &Store) -> bool {
    crate::diagnostics::send_logs::newest_sessions(store, RECENT)
        .iter()
        .find_map(|dir| {
            ["loader.log", "game-logs/loader.log"]
                .iter()
                .find_map(|rel| armed(&head(&dir.join(rel))?))
        })
        == Some(false)
}

/// Whether the guard armed, from the last of its lines that says so either way.
fn armed(log: &str) -> Option<bool> {
    log.lines().rev().find_map(|l| {
        let said = l.split_once(GUARD_LINE)?.1;
        if said.starts_with(" armed") {
            return Some(true);
        }
        (said.starts_with(" off") || said.starts_with(": the hook failed")).then_some(false)
    })
}

fn head(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(HEAD)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}
