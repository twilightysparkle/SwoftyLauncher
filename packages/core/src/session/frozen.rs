//! Whether the running F1 25 has frozen, as its core says (`native/src/core/diagnostics/frozen_notice.cpp`).

use std::path::Path;
use std::time::{Duration, SystemTime};

pub const FROZEN_FILE: &str = "swofty/frozen.json";

/// The core writes the file again every second while the game is frozen, or some seconds later when it reads every
/// thread's stack for a report in between. One older than this was left by a game that ended frozen.
const FRESH: Duration = Duration::from_secs(20);

/// Whether the game running from `game_dir` has drawn no frame for so long that the player should be told. The file
/// goes away once the game draws again.
pub fn game_frozen(game_dir: &Path) -> bool {
    written_at(game_dir).is_some_and(|at| fresh(at, SystemTime::now()))
}

fn written_at(game_dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(game_dir.join(FROZEN_FILE))
        .and_then(|m| m.modified())
        .ok()
}

fn fresh(at: SystemTime, now: SystemTime) -> bool {
    now.duration_since(at).map_or(true, |age| age <= FRESH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_frozen_while_its_core_keeps_saying_so() {
        let dir = std::env::temp_dir().join(format!("swofty-frozen-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        assert!(!game_frozen(&dir));
        std::fs::create_dir_all(dir.join("swofty")).unwrap();
        std::fs::write(dir.join(FROZEN_FILE), "{\"silent_ms\":30000}\n").unwrap();
        assert!(game_frozen(&dir));
        std::fs::remove_file(dir.join(FROZEN_FILE)).unwrap();
        assert!(!game_frozen(&dir));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_a_dead_game_left_is_no_freeze() {
        let now = SystemTime::now();
        assert!(fresh(now - Duration::from_secs(19), now));
        assert!(!fresh(now - Duration::from_secs(21), now));
        assert!(fresh(now + Duration::from_secs(5), now));
    }
}
