//! How many tracks a build may hold: the game's 64, or more on an exe the core's track limit guard is proven on when
//! `SWOFTY_TRACK_LIMIT_GUARD` turns the guard on. It is off by default, and a build then says nothing about it.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::online::multiplayer::matching::is_room_profile;
use crate::store::Store;

use super::TrackRoom;

/// The switch for the guard, which the launcher and the core read. Off unless it says on.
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
    /// The guard was off or its hook failed the last time the game started.
    Failed,
}

impl KeptTo64 {
    /// The reason as a sentence of its own.
    pub fn text(self) -> &'static str {
        match self {
            Self::Room => "Rooms and co-op careers hold 64 tracks, so that every player has the same ones",
            Self::Failed => {
                "The part of Swofty that makes room for more did not start the last time the game ran. Once a start \
                 has it working, the next Play holds more again"
            }
        }
    }
}

static ROOM_START: AtomicBool = AtomicBool::new(false);

/// Whether this process starts the game for a room. A room's host plays a profile of its own with no lent ids, so the
/// profile alone doesn't say so.
pub fn starting_room(on: bool) {
    ROOM_START.store(on, Ordering::Relaxed);
}

/// The log's line on how many tracks a start of `profile` holds, and whether it is a room's. None where the switch is
/// off or the exe in `dir` has no more room, so that a start without it says nothing.
pub fn start_line(store: &Store, profile: &str, dir: &Path) -> Option<String> {
    let (room, kept_to_64) = TrackRoom::for_build(store, profile, dir, false);
    let why = match kept_to_64 {
        Some(why) => format!(" ({})", why.text()),
        None if room == TrackRoom::StatIds => String::new(),
        None => return None,
    };
    let marked = if ROOM_START.load(Ordering::Relaxed) {
        "marked as a room's"
    } else {
        "not marked as a room's"
    };
    Some(format!(
        "[tracks] {GUARD_VAR} is on: this start, {marked}, holds {} tracks{why}",
        room.places()
    ))
}

/// Whether the core has to lift the limit for a build [`TrackRoom::for_build`] gave this room. After a start where the
/// guard failed the build holds 64 and still asks for the guard, so that the next log says whether it works.
pub fn lifts_limit((room, kept_to_64): (TrackRoom, Option<KeptTo64>)) -> bool {
    room == TrackRoom::StatIds || kept_to_64 == Some(KeptTo64::Failed)
}

impl TrackRoom {
    /// The room a build of `profile` has in the game in `dir`, and why it is the game's own when the exe has more.
    /// `room` says the start is a room's whatever the profile.
    pub fn for_build(store: &Store, profile: &str, dir: &Path, room: bool) -> (Self, Option<KeptTo64>) {
        if !guard_on(&store.config().launch.env, std::env::var(GUARD_VAR).ok()) {
            return (Self::Listed, None);
        }
        let room = room
            || ROOM_START.load(Ordering::Relaxed)
            || is_room_profile(profile)
            || crate::row_ids::lent().is_some();
        Self::of(dir).kept(room, || failed_last(store))
    }

    pub(super) fn kept(self, room: bool, failed: impl FnOnce() -> bool) -> (Self, Option<KeptTo64>) {
        if self == Self::Listed {
            return (self, None);
        }
        if room {
            return (Self::Listed, Some(KeptTo64::Room));
        }
        match failed() {
            true => (Self::Listed, Some(KeptTo64::Failed)),
            false => (self, None),
        }
    }
}

/// Whether the switch is on in the game's environment, where `launch.env` in config.json overrides the launcher's own.
pub(super) fn guard_on(launch_env: &BTreeMap<String, String>, own: Option<String>) -> bool {
    let set = launch_env
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(GUARD_VAR))
        .map(|(_, v)| v.clone());
    set.or(own).is_some_and(|v| v == "1" || v == "on")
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
