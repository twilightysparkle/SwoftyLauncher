//! The room's game that an earlier launcher left open. A launcher that closes or crashes takes nothing out of the copy
//! while the game runs, so the session's grant is still there, and the core in the game knows no other nonce until the
//! game starts again. A launcher that starts meanwhile goes on with that grant and that game instead of waiting for Play.

use std::path::Path;
use std::time::{Duration, SystemTime};

use super::Room;
use crate::games::Started;
use crate::games::f1_manager_24::native::{self, Grant};
use crate::games::f1_manager_24::play;

/// The room's game this launcher found open.
#[derive(Debug)]
pub struct Open {
    /// What the game was started with.
    pub grant: Grant,
    pub started: Started,
}

#[derive(Debug)]
pub enum Left {
    /// No launcher left a game of the room open.
    Nothing,
    /// The launcher that started the room's game still runs, or is still closing.
    Held,
    /// The room's game is open with another version of the core than this launcher's.
    OtherCore,
    Game(Box<Open>),
}

/// The game of `room` an earlier launcher left open in the copy `game_dir`.
pub fn find(root: &Path, game_dir: &Path, room: &Room, now: i64) -> Left {
    let dist = native::find_dist();
    find_with(root, game_dir, room, now, &play::running(), dist.as_deref())
}

/// [`find`] among the processes `running`, for a launcher whose own native files are in `dist`.
pub fn find_with(
    root: &Path,
    game_dir: &Path,
    room: &Room,
    now: i64,
    running: &[play::Running],
    dist: Option<&Path>,
) -> Left {
    if !room.live || room.career.is_none() {
        return Left::Nothing;
    }
    let Some(grant) = native::live_grant(game_dir, now)
        .filter(|g| g.room.as_deref() == Some(room.code.as_str()) && g.is_for(game_dir))
    else {
        return Left::Nothing;
    };
    let since = SystemTime::UNIX_EPOCH + Duration::from_secs(grant.issued.max(0).unsigned_abs());
    if play::started_game(running, since).is_none() {
        return Left::Nothing;
    }
    if grant
        .owner
        .as_ref()
        .is_some_and(|o| o.alive() && native::Owner::current().as_ref() != Some(o))
    {
        return Left::Held;
    }
    if !dist.is_some_and(|dist| native::core_is_of(game_dir, dist)) {
        return Left::OtherCore;
    }
    match play::follow_with(root, game_dir, since, running) {
        Some(started) if grant.log.as_deref() == Some(native::game_path(&started.session).as_str()) => {
            Left::Game(Box::new(Open { grant, started }))
        }
        _ => Left::Nothing,
    }
}
