//! What the launcher asks of the game at its main menu for a room session, and how the game's answer reads. The
//! intent goes to the module before the game starts; the module serves it to the in-game page through the room
//! bridge (`GET /room/launch`), and the page reports back (`POST /room/created|loaded|failed`).

use std::path::Path;

use serde::{Deserialize, Serialize};

/// The trace of what the room page asked the game at its main menu and what it answered, under the game's data folder.
pub const TRACE: &str = "mp/launch-trace.log";
/// How many earlier starts' traces are kept beside it.
pub const KEPT_TRACES: usize = 3;

/// The trace of the start `back` starts ago, 1 for the last one.
pub fn kept_trace(back: usize) -> String {
    format!("mp/launch-trace.{back}.log")
}

/// Puts the last start's trace aside, before the module begins a new one. `dir` is the game's data folder.
pub fn keep_trace(dir: &Path) {
    let trace = dir.join(TRACE);
    if !trace.is_file() {
        return;
    }
    for back in (1..KEPT_TRACES).rev() {
        let _ = std::fs::rename(dir.join(kept_trace(back)), dir.join(kept_trace(back + 1)));
    }
    let _ = std::fs::rename(trace, dir.join(kept_trace(1)));
}

/// A new career's settings, as the New Career screen has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewCareerSettings {
    pub first_time_guidance: bool,
    pub race_sim_ai_difficulty: u8,
    pub car_dev_difficulty: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manager {
    pub first: String,
    pub last: String,
}

/// What the game does once, at its main menu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum LaunchIntent {
    /// Load the slot `slot` (`save7`).
    Load { slot: String },
    /// Run New Career for `team` with no picker, and save into a new slot. `career` is the id of a season career
    /// type (`<addon>/<key>`) the saved career is turned into before it is reported; a missing one is the stock
    /// career.
    Create {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        career: Option<String>,
        team: u8,
        manager: Manager,
        settings: NewCareerSettings,
    },
}

/// How the game's launch went.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LaunchOutcome {
    /// No intent is set.
    None,
    /// The game hasn't answered yet.
    Pending,
    /// The new career is saved in `slot`.
    Created { slot: String },
    /// The room career is loaded from `slot`.
    Loaded { slot: String },
    /// The flow stopped at `step`; the game is at its main menu.
    Failed { step: String, why: String },
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_new_start_keeps_the_traces_of_the_last_three() {
        let dir = std::env::temp_dir().join(format!("f1m-kept-traces-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("mp")).unwrap();
        keep_trace(&dir);
        for start in 1..=5 {
            std::fs::write(dir.join(TRACE), format!("start {start}")).unwrap();
            keep_trace(&dir);
            keep_trace(&dir);
            assert!(!dir.join(TRACE).exists());
        }
        let kept: Vec<_> = (1..=4)
            .map(|back| std::fs::read_to_string(dir.join(kept_trace(back))).ok())
            .collect();
        let said = |s: &str| Some(s.to_owned());
        assert_eq!(kept, [said("start 5"), said("start 4"), said("start 3"), None]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_intent_serializes_as_the_contract_says() {
        let load = LaunchIntent::Load { slot: "save7".into() };
        assert_eq!(
            serde_json::to_value(&load).unwrap(),
            json!({ "action": "load", "slot": "save7" })
        );
        let create = LaunchIntent::Create {
            career: None,
            team: 3,
            manager: Manager {
                first: "Ada".into(),
                last: "Lovelace".into(),
            },
            settings: NewCareerSettings {
                first_time_guidance: false,
                race_sim_ai_difficulty: 2,
                car_dev_difficulty: 1,
            },
        };
        assert_eq!(
            serde_json::to_value(&create).unwrap(),
            json!({
                "action": "create", "team": 3, "manager": { "first": "Ada", "last": "Lovelace" },
                "settings": { "first_time_guidance": false, "race_sim_ai_difficulty": 2, "car_dev_difficulty": 1 }
            })
        );
    }

    #[test]
    fn a_season_career_type_rides_in_the_create_intent() {
        let create = LaunchIntent::Create {
            career: Some("swofty.f1m-seasons-2021/2021".into()),
            team: 3,
            manager: Manager {
                first: "Ada".into(),
                last: "Lovelace".into(),
            },
            settings: NewCareerSettings {
                first_time_guidance: false,
                race_sim_ai_difficulty: 2,
                car_dev_difficulty: 1,
            },
        };
        let doc = serde_json::to_value(&create).unwrap();
        assert_eq!(doc["career"], "swofty.f1m-seasons-2021/2021");
        assert_eq!(serde_json::from_value::<LaunchIntent>(doc).unwrap(), create);
        let old = json!({
            "action": "create", "team": 3, "manager": { "first": "Ada", "last": "Lovelace" },
            "settings": { "first_time_guidance": false, "race_sim_ai_difficulty": 2, "car_dev_difficulty": 1 }
        });
        assert!(matches!(
            serde_json::from_value::<LaunchIntent>(old).unwrap(),
            LaunchIntent::Create { career: None, .. }
        ));
    }

    #[test]
    fn the_outcome_reads_what_the_module_answers() {
        let read = |v| serde_json::from_value::<LaunchOutcome>(v).unwrap();
        assert_eq!(read(json!({ "state": "none" })), LaunchOutcome::None);
        assert_eq!(read(json!({ "state": "pending" })), LaunchOutcome::Pending);
        assert_eq!(
            read(json!({ "state": "created", "slot": "save8" })),
            LaunchOutcome::Created { slot: "save8".into() }
        );
        assert_eq!(
            read(json!({ "state": "loaded", "slot": "save7" })),
            LaunchOutcome::Loaded { slot: "save7".into() }
        );
        assert_eq!(
            read(json!({ "state": "failed", "step": "load", "why": "no slot" })),
            LaunchOutcome::Failed {
                step: "load".into(),
                why: "no slot".into()
            }
        );
    }
}
