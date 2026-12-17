//! This computer's live-ready check for a room: the F1 Manager 2024 build it runs, whether its std-native core is
//! installed for that build, and which of the six capabilities a live room needs it offers. The launcher reports it
//! with `live.report`, and the host's session start waits until every seated player's report passes.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use crate::games::f1_manager_24::{build_support, native, play};

/// The capabilities a live room needs from every player's game.
pub const LIVE: [&str; 6] = [
    "career.live",
    "career.humans",
    "career.flow",
    "race.read",
    "race.control",
    "race.puppet",
];

/// One computer's check: `build` is the game build's label (`Steam 1.11.0`, or `unknown build`), and each capability
/// is `ok` or `unavailable`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub build: String,
    pub native: bool,
    pub capabilities: BTreeMap<String, &'static str>,
}

impl Report {
    /// Why this game can't manage a team in a Multiplayer Career, as the player reads it; none when every
    /// capability is there.
    pub fn refusal(&self) -> Option<String> {
        let missing: Vec<&str> = self
            .capabilities
            .iter()
            .filter(|(_, state)| **state != "ok")
            .map(|(name, _)| name.as_str())
            .collect();
        if missing.is_empty() {
            return None;
        }
        Some(if !self.native {
            "This launcher has no Swofty Std native files for F1 Manager 2024: update the launcher, then try again."
                .to_owned()
        } else {
            format!(
                "Your F1 Manager 2024 ({}) can't play a Multiplayer Career with this launcher yet: {} unavailable.",
                self.build,
                missing.join(", ")
            )
        })
    }
}

/// The check for the game installed in `game_dir`, or none without a game folder. The native core counts only while
/// this copy's placed files are the launcher's ([`play::native_placed`]).
pub fn of(root: &Path, game_dir: Option<&Path>) -> Option<Report> {
    let game_dir = game_dir?;
    let exe = native::exe(game_dir);
    let support = build_support::check(&exe);
    let placed = native::find_dist().is_some() && play::native_placed(root, game_dir);
    let capabilities = LIVE
        .iter()
        .map(|name| {
            let ok = placed && support.has(name);
            ((*name).to_owned(), if ok { "ok" } else { "unavailable" })
        })
        .collect();
    Some(Report {
        build: support.label(),
        native: placed,
        capabilities,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_names_the_six_capabilities_and_marks_them_ok_only_when_the_build_has_them() {
        let report = Report {
            build: "Steam 1.11.0".into(),
            native: true,
            capabilities: LIVE.iter().map(|c| ((*c).to_owned(), "ok")).collect(),
        };
        assert_eq!(report.capabilities.len(), 6);
        assert!(report.capabilities.values().all(|s| *s == "ok"));
        assert!(of(Path::new(""), None).is_none());
    }

    #[test]
    fn a_game_without_the_live_capabilities_is_refused_with_why() {
        let with = |build: &str, native: bool, state: &'static str| Report {
            build: build.into(),
            native,
            capabilities: LIVE.iter().map(|c| ((*c).to_owned(), state)).collect(),
        };
        assert_eq!(with("Steam 1.11.0", true, "ok").refusal(), None);
        let stale = with("unknown build", true, "unavailable").refusal().unwrap();
        assert!(
            stale.contains("(unknown build)") && stale.contains("race.puppet"),
            "{stale}"
        );
        let bare = with("Steam 1.11.0", false, "unavailable").refusal().unwrap();
        assert!(bare.contains("update the launcher"), "{bare}");
    }
}
