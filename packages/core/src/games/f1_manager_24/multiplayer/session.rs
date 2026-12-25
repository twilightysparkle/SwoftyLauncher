//! Room sessions play with exactly the room's addons, the way F1 25's rooms play their room profile: the launcher
//! makes the room profile the active one for the session, with the room's addons on and every other addon off, and
//! switches back to the player's own profile once the game closed. A session the launcher didn't see end is switched
//! back by the next tidy once the game is closed.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{ADDON_ID, AddonAt};
use crate::games::f1_manager_24::addons::Store;
use crate::online::multiplayer::matching::{ROOM_PROFILE, is_room_profile};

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

/// The addons the description `meta` of a career's version states, an empty list for a room without addons. None when
/// it states none or they can't be read: nobody knows then what the room plays with.
pub fn stated_addons(meta: &serde_json::Value) -> Option<Vec<AddonAt>> {
    let read = |a: &serde_json::Value| {
        Some(AddonAt {
            id: a.get("id")?.as_str()?.to_owned(),
            version: a.get("version")?.as_str()?.to_owned(),
        })
    };
    meta.get("addons")?.as_array()?.iter().map(read).collect()
}

/// The set a room session here plays with ([`play_room_set`]): `kept`, the one this computer has for the room, or where
/// that is empty the one its career states ([`stated_addons`]). A `host` takes only an empty one from there: another
/// one is what its own addons were once, not a set the room was given. None leaves the player's addons alone.
pub fn session_set(
    kept: &[AddonAt],
    host: bool,
    stated: impl FnOnce() -> Option<Vec<AddonAt>>,
) -> Option<Vec<AddonAt>> {
    match kept {
        [] => stated().filter(|set| !host || set.is_empty()),
        kept => Some(kept.to_vec()),
    }
}

/// The names of the player's own addons that a session with the room's addons `set` has off, also while one runs.
pub fn off_in_room(root: &Path, set: &[AddonAt]) -> Vec<String> {
    let store = Store::new(root);
    let active = store.active_profile();
    let own = match is_room_profile(&active) {
        true => store.back_from_room(&active),
        false => active,
    };
    let Ok(profile) = store.profile(&own) else {
        return Vec::new();
    };
    let installed = store.read().0;
    profile
        .enabled()
        .filter(|id| *id != ADDON_ID && !set.iter().any(|a| a.id == *id))
        .filter_map(|id| installed.iter().find(|a| a.manifest.id == id))
        .map(|a| a.manifest.name.clone())
        .collect()
}

/// Turns the room's addons `set` on for a room session in the data folder `root`, each at the room's version, and
/// every other addon off but the in-game Multiplayer addon, all of them for an empty set. Refuses, naming them, when an addon of the set isn't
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
    let mut lines = vec![match set.len() {
        0 => "the room plays without addons".to_owned(),
        n => format!("the room's {n} addons on for the session"),
    }];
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
