//! Whether the running F1 25 has frozen (`native/src/core/diagnostics/frozen_notice.cpp`), or its window has stopped
//! answering Windows while it still loads (`native/src/core/diagnostics/load_stall.cpp`), as its core says.

use std::path::Path;
use std::time::{Duration, SystemTime};

pub const FROZEN_FILE: &str = "swofty/frozen.json";
pub const NOT_RESPONDING_FILE: &str = "swofty/not_responding.json";

/// The core writes the file again every second while the game is frozen, or some seconds later when it reads every
/// thread's stack for a report in between. One older than this was left by a game that ended frozen.
const FRESH: Duration = Duration::from_secs(20);

/// The core writes the file again about once a second while the window is silent.
const NOT_RESPONDING_FRESH: Duration = Duration::from_secs(3);

/// What the core says a frozen game is stopped on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frozen {
    Unknown,
    /// The render thread is stopped under NVIDIA's game filters and photo mode.
    NvidiaFilters,
    /// The graphics driver faulted and nothing has been presented since.
    GraphicsDriver,
}

/// Set while the game running from `game_dir` has shown no new picture for so long that the player should be told.
/// The file goes away once the game draws again.
pub fn game_frozen(game_dir: &Path) -> Option<Frozen> {
    if !written_within(game_dir, FROZEN_FILE, FRESH) {
        return None;
    }
    Some(cause(
        &std::fs::read_to_string(game_dir.join(FROZEN_FILE)).unwrap_or_default(),
    ))
}

fn cause(text: &str) -> Frozen {
    if text.contains("\"cause\":\"nvidia_camera\"") {
        Frozen::NvidiaFilters
    } else if text.contains("\"cause\":\"graphics_driver\"") {
        Frozen::GraphicsDriver
    } else {
        Frozen::Unknown
    }
}

/// Whether Windows marks the window of the game running from `game_dir` as not responding while the game still loads.
/// The file goes away once the window answers, and the core stops writing it after a minute.
pub fn loading_silent(game_dir: &Path) -> bool {
    written_within(game_dir, NOT_RESPONDING_FILE, NOT_RESPONDING_FRESH)
}

fn written_within(game_dir: &Path, file: &str, limit: Duration) -> bool {
    written_at(game_dir, file).is_some_and(|at| fresh(at, SystemTime::now(), limit))
}

fn written_at(game_dir: &Path, file: &str) -> Option<SystemTime> {
    std::fs::metadata(game_dir.join(file))
        .and_then(|m| m.modified())
        .ok()
}

fn fresh(at: SystemTime, now: SystemTime, limit: Duration) -> bool {
    now.duration_since(at).map_or(true, |age| age <= limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_frozen_while_its_core_keeps_saying_so() {
        let dir = std::env::temp_dir().join(format!("swofty-frozen-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(game_frozen(&dir), None);
        std::fs::create_dir_all(dir.join("swofty")).unwrap();
        std::fs::write(dir.join(FROZEN_FILE), "{\"silent_ms\":30000}\n").unwrap();
        assert_eq!(game_frozen(&dir), Some(Frozen::Unknown));
        for (cause, frozen) in [
            ("nvidia_camera", Frozen::NvidiaFilters),
            ("graphics_driver", Frozen::GraphicsDriver),
        ] {
            let text = format!("{{\"silent_ms\":60000,\"cause\":\"{cause}\"}}\n");
            std::fs::write(dir.join(FROZEN_FILE), text).unwrap();
            assert_eq!(game_frozen(&dir), Some(frozen));
        }
        std::fs::remove_file(dir.join(FROZEN_FILE)).unwrap();
        assert_eq!(game_frozen(&dir), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_a_dead_game_left_is_no_freeze() {
        let now = SystemTime::now();
        assert!(fresh(now - Duration::from_secs(19), now, FRESH));
        assert!(!fresh(now - Duration::from_secs(21), now, FRESH));
        assert!(fresh(now + Duration::from_secs(5), now, FRESH));
        assert!(fresh(now - Duration::from_secs(2), now, NOT_RESPONDING_FRESH));
        assert!(!fresh(now - Duration::from_secs(4), now, NOT_RESPONDING_FRESH));
    }

    #[test]
    fn a_silent_window_is_no_freeze_and_ends_with_its_file() {
        let dir = std::env::temp_dir().join(format!("swofty-loading-silent-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        assert!(!loading_silent(&dir));
        std::fs::create_dir_all(dir.join("swofty")).unwrap();
        std::fs::write(dir.join(NOT_RESPONDING_FILE), "{}\n").unwrap();
        assert!(loading_silent(&dir) && game_frozen(&dir).is_none());
        std::fs::remove_file(dir.join(NOT_RESPONDING_FILE)).unwrap();
        assert!(!loading_silent(&dir));
        std::fs::remove_dir_all(&dir).ok();
    }
}
