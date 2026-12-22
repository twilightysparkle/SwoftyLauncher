//! This computer's live-ready check for a room: the F1 Manager 2024 build it runs, whether its std-native core is
//! installed for that build, and which of the six capabilities a live room needs it offers. The launcher reports it
//! with `live.report`, and the host's session start waits until every seated player's report passes.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use crate::games::f1_manager_24::{build, build_support, native, play};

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
    /// Whether race weekends can be live on this computer ([`build_support::Support::live_weekends`]). A room goes on without, so this is for its own
    /// player only and is not reported.
    #[serde(skip)]
    pub weekends: bool,
}

/// Why this computer's game can't play in a room; the launcher words it for the player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unfit {
    /// This launcher has no native files placed for the game.
    NoNative,
    /// The game build lacks capabilities a room needs.
    Build { build: String, missing: Vec<String> },
}

impl Report {
    /// Whether this game can play in a room, but not its race weekends live.
    pub fn no_live_weekends(&self) -> bool {
        self.unfit().is_none() && !self.weekends
    }

    /// Why this game can't manage a team in a Multiplayer Career; none when every capability is there.
    pub fn unfit(&self) -> Option<Unfit> {
        let missing: Vec<String> = self
            .capabilities
            .iter()
            .filter(|(_, state)| **state != "ok")
            .map(|(name, _)| name.clone())
            .collect();
        if missing.is_empty() {
            return None;
        }
        Some(match self.native {
            false => Unfit::NoNative,
            true => Unfit::Build {
                build: self.build.clone(),
                missing,
            },
        })
    }
}

/// The check for the game installed in `game_dir`, or none without a game folder. The native core counts only while
/// this copy's placed files are the launcher's ([`play::native_placed`]), and an exe already hashed only when it is a
/// known build's own file: the core turns every capability a room needs off on any other.
pub fn of(root: &Path, game_dir: Option<&Path>) -> Option<Report> {
    let game_dir = game_dir?;
    let exe = native::exe(game_dir);
    let support = build_support::check(&exe);
    let own = native::recorded_sha256(&build::build_dir(root), &exe)
        .is_none_or(|sha| build_support::by_sha(&sha).is_some());
    let placed = native::find_dist().is_some() && play::native_placed(root, game_dir);
    let capabilities = LIVE
        .iter()
        .map(|name| {
            let ok = placed && own && support.has(name);
            ((*name).to_owned(), if ok { "ok" } else { "unavailable" })
        })
        .collect();
    Some(Report {
        build: support.label(),
        native: placed,
        capabilities,
        weekends: placed && own && support.live_weekends(),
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
            weekends: true,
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
            weekends: false,
        };
        assert_eq!(with("Steam 1.11.0", true, "ok").unfit(), None);
        let Some(Unfit::Build { build, missing }) = with("unknown build", true, "unavailable").unfit() else {
            panic!("a build without the capabilities is let in");
        };
        assert_eq!(build, "unknown build");
        assert!(missing.iter().any(|m| m == "race.puppet"), "{missing:?}");
        assert_eq!(
            with("Steam 1.11.0", false, "unavailable").unfit(),
            Some(Unfit::NoNative)
        );
    }

    #[test]
    fn a_game_without_live_weekends_is_let_in_and_the_room_is_not_told() {
        let mut report = Report {
            build: "Epic 1.11.0".into(),
            native: true,
            capabilities: LIVE.iter().map(|c| ((*c).to_owned(), "ok")).collect(),
            weekends: false,
        };
        assert_eq!(report.unfit(), None);
        assert!(report.no_live_weekends());
        let sent = serde_json::to_value(&report).unwrap();
        assert!(sent.get("weekends").is_none(), "{sent}");
        report.weekends = true;
        assert!(!report.no_live_weekends());
        report.weekends = false;
        report.capabilities.insert("race.puppet".into(), "unavailable");
        assert!(
            !report.no_live_weekends(),
            "one that can't join is told that instead"
        );
    }
}
