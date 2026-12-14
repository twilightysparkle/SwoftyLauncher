//! Room sessions play with exactly the room's addons, the way F1 25's rooms play their room profile: the launcher
//! makes the room profile the active one for the session, with the room's addons on and every other addon off, and
//! switches back to the player's own profile once the game closed. A session the launcher didn't see end is switched
//! back by the next tidy once the game is closed.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{ADDON_ID, AddonAt};
use crate::games::f1_manager_24::addons::Store;
use crate::online::multiplayer::matching::ROOM_PROFILE;

/// The file in the multiplayer addon's data folder that names the profile a room session left.
const BACK_FILE: &str = "room-session.json";

/// How long after a room session's start a tidy leaves the room profile on while the game isn't running yet: the
/// start builds and applies the addons first.
pub const START_GRACE: i64 = 300;

#[derive(Debug, Serialize, Deserialize)]
struct Back {
    back_to: String,
    at: i64,
}

fn back_path(store: &Store) -> PathBuf {
    store.addon_data_dir(ADDON_ID).join(BACK_FILE)
}

/// Turns the room's addons `set` on for a room session in the data folder `root`, each at the room's version, and
/// every other addon off but the in-game Multiplayer addon. Refuses, naming them, when an addon of the set isn't
/// installed at its version. Gives a line for what it did.
pub fn play_room_set(root: &Path, set: &[AddonAt], now: i64) -> Result<Vec<String>, String> {
    let store = Store::new(root);
    let installed: Vec<(String, String)> = store
        .read()
        .0
        .iter()
        .map(|a| (a.manifest.id.clone(), a.manifest.version.to_string()))
        .collect();
    let missing: Vec<String> = set
        .iter()
        .filter(|a| !installed.iter().any(|(id, v)| *id == a.id && *v == a.version))
        .map(|a| format!("{} {}", a.id, a.version))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "get the room's addons first (Get room addons on the Multiplayer page): {}",
            missing.join(", ")
        ));
    }
    let mut ids: Vec<String> = set.iter().map(|a| a.id.clone()).collect();
    if installed.iter().any(|(id, _)| id == ADDON_ID) {
        ids.push(ADDON_ID.to_owned());
    }
    let own: Vec<String> = store.on().into_iter().map(|a| a.manifest.id).collect();
    let back_to = store
        .play_room_profile(ROOM_PROFILE, &ids)
        .map_err(|e| e.to_string())?;
    crate::write_json(&back_path(&store), &Back { back_to, at: now }).map_err(|e| e.to_string())?;
    let off: Vec<&str> = own
        .iter()
        .filter(|id| !ids.contains(id))
        .map(String::as_str)
        .collect();
    let mut lines = vec![format!("the room's {} addons on for the session", set.len())];
    if !off.is_empty() {
        lines.push(format!("off for the session: {}", off.join(", ")));
    }
    Ok(lines)
}

/// Switches back to the profile a room session left, once the session is over. Nothing when no session left one,
/// or, unless `over`, while the session that left it started less than [`START_GRACE`] before `now`.
pub fn play_own(root: &Path, over: bool, now: i64) -> Vec<String> {
    let store = Store::new(root);
    let path = back_path(&store);
    let Ok(back) = crate::read_json::<Back>(&path) else {
        return Vec::new();
    };
    if !over && now.saturating_sub(back.at) < START_GRACE {
        return Vec::new();
    }
    let to = match store.profile_names() {
        Ok(names) if names.contains(&back.back_to) && back.back_to != ROOM_PROFILE => back.back_to,
        _ => store.back_from_room(ROOM_PROFILE),
    };
    match store.switch_profile(&to) {
        Ok(()) => {
            std::fs::remove_file(&path).ok();
            vec![format!("your addons are back on ({to})")]
        }
        Err(e) => vec![format!("could not turn your addons back on ({to}): {e}")],
    }
}
