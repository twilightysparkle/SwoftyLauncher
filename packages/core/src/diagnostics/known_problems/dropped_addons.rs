use std::path::Path;

use serde::{Deserialize, Serialize};

use super::Diagnosis;
use super::evidence::Evidence;
use super::wording::{list, name};

/// The end of the line the core writes for an addon whose hooks it left out because they conflict.
const DROPPED: &str = ".dll dropped: it conflicts with another addon";

/// The enabled addons whose plugin the core left out for a hook conflict, by id, in log order. One of the core's own
/// hook sets is named `swofty_core.dll (...)` there, so it doesn't match.
pub(super) fn conflicting(e: &Evidence) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in e.loader.lines() {
        let Some((start, _)) = line.split_once(DROPPED) else {
            continue;
        };
        let Some((_, stem)) = start.rsplit_once("[core] addon ") else {
            continue;
        };
        let dll = format!("{}.dll", stem.to_ascii_lowercase());
        if let Some(id) = e.plugins.get(&dll)
            && !found.contains(id)
        {
            found.push(id.clone());
        }
    }
    found
}

/// The addons the player was last told about, and the session that showed it.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Told {
    session: String,
    addons: Vec<String>,
}

/// Whether to tell the player about `ids` after `session`: once per set of addons, and again for the session that
/// showed it. `record` keeps the set when `fresh`, and forgets it once a session leaves no addon out.
pub(super) fn news(record: &Path, session: &str, mut ids: Vec<String>, fresh: bool) -> bool {
    if ids.is_empty() {
        std::fs::remove_file(record).ok();
        return false;
    }
    ids.sort();
    let told: Told = std::fs::read(record)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if told.addons == ids {
        return told.session == session;
    }
    if fresh {
        let now = Told {
            session: session.to_owned(),
            addons: ids,
        };
        if let Err(e) = crate::write_json(record, &now) {
            eprintln!("swofty: could not note the addons left out of the session: {e}");
        }
    }
    true
}

/// A session the core ran without the hooks of some addons, because they conflict.
pub fn dropped_addons(e: &Evidence) -> Option<Diagnosis> {
    let names: Vec<String> = conflicting(e).iter().map(|id| name(e, id)).collect();
    let (title, what, step) = match names.as_slice() {
        [] => return None,
        [one] => (
            format!("{one} did not fully work in this session"),
            format!(
                "{one} changes a place in F1 25's code that Swofty or another addon already changes. Its changes to \
                 F1 25's code were left out in this session, so it did not fully work."
            ),
            format!("Look for an update of {one}, or turn it off in your profile."),
        ),
        many => (
            "Some of your addons can't run together".to_owned(),
            format!(
                "{} change the same places in F1 25's code. Their changes to F1 25's code were left out in this \
                 session, so they did not fully work.",
                list(many)
            ),
            "Turn off all but one of them in your profile, then press Play again.".to_owned(),
        ),
    };
    Some(Diagnosis {
        id: "addons_dropped",
        title,
        what,
        steps: vec![step],
    })
}
