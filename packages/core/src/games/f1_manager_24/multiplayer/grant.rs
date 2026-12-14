//! The one way a room arms Swofty Std native: the module's `native.grant`, answered only while the launcher starts or
//! runs a room session for a module that runs live sessions ([`super::Room::live`]), only for the capabilities the
//! multiplayer addon's built-in manifest lists, and `native.revoke`. The grant goes when the session ends.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use super::Room;
use crate::games::f1_manager_24::native;

/// The room session a grant may be written for: the copy the launcher starts and the room's code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub game_dir: PathBuf,
    pub room: String,
}

impl Opened {
    /// The session the launcher starts for `room` in the copy `game_dir`; none for a room from a module that doesn't
    /// run live sessions, which then arms nothing.
    pub fn of(room: Option<&Room>, game_dir: &Path) -> Option<Opened> {
        room.filter(|r| r.live && !r.code.is_empty()).map(|r| Opened {
            game_dir: game_dir.to_owned(),
            room: r.code.clone(),
        })
    }
}

/// The room session the launcher is starting or running, shared with the module's host requests.
#[derive(Debug, Clone, Default)]
pub struct Window(Arc<Mutex<Option<Opened>>>);

impl Window {
    pub fn open(&self, session: Option<Opened>) {
        *self.lock() = session;
    }

    fn get(&self) -> Option<Opened> {
        self.lock().clone()
    }

    fn lock(&self) -> MutexGuard<'_, Option<Opened>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The session ended: no grant is written any more, and the one it had comes out. A line when there was one.
    pub fn end(&self) -> Vec<String> {
        let Some(session) = self.lock().take() else {
            return Vec::new();
        };
        match native::revoke_grant(&session.game_dir) {
            Ok(true) => vec!["took the room session's native grant out".to_owned()],
            Ok(false) => Vec::new(),
            Err(e) => vec![format!("could not take the room session's native grant out: {e}")],
        }
    }
}

/// The `native` list of the multiplayer addon the launcher builds in, the only capabilities a room may ask for.
pub fn listed() -> Vec<String> {
    let manifest: Value = serde_json::from_str(super::host::manifest()).unwrap_or_default();
    serde_json::from_value(manifest["native"].clone()).unwrap_or_default()
}

/// Of the capabilities `asked`, the session-scoped ones a grant carries; the rest of the list, as `race.read`,
/// `arm.json` arms for the build. Refused when one isn't in `listed` or none is session-scoped.
pub fn session_caps<'a>(asked: &'a [String], listed: &[String]) -> Result<Vec<&'a str>, String> {
    if let Some(bad) = asked.iter().find(|c| !listed.contains(c)) {
        return Err(format!(
            "the multiplayer addon doesn't list {bad} in its native list"
        ));
    }
    let caps: Vec<&str> = asked
        .iter()
        .map(String::as_str)
        .filter(|c| native::SESSION_SCOPED.contains(c))
        .collect();
    match caps.is_empty() {
        true => {
            Err("a room session grants only session-scoped native capabilities, and none was asked".into())
        }
        false => Ok(caps),
    }
}

/// Answers `native.grant` and `native.revoke` at `now` with the addon's list `listed`; none for any other op.
pub fn answer(
    request: &Value,
    window: &Window,
    listed: &[String],
    now: i64,
) -> Option<Result<Value, String>> {
    match request.get("op").and_then(Value::as_str)? {
        "native.grant" => Some(grant(request, window, listed, now)),
        "native.revoke" => Some(revoke(window)),
        _ => None,
    }
}

fn grant(request: &Value, window: &Window, listed: &[String], now: i64) -> Result<Value, String> {
    let session = window
        .get()
        .ok_or("no room session that runs live is starting or running")?;
    let room = request.get("room").and_then(Value::as_str).unwrap_or_default();
    if room != session.room {
        return Err(format!("the room session is {}, not {room}", session.room));
    }
    let asked: Vec<String> = serde_json::from_value(request.get("capabilities").cloned().unwrap_or_default())
        .map_err(|e| format!("`capabilities`: {e}"))?;
    let caps = session_caps(&asked, listed)?;
    let life = request
        .get("life_s")
        .and_then(Value::as_i64)
        .unwrap_or(native::GRANT_LIFE);
    let g =
        native::write_grant(&session.game_dir, &caps, Some(room), now, life).map_err(|e| e.to_string())?;
    Ok(json!({ "nonce": g.nonce, "expires": g.expires, "capabilities": g.capabilities }))
}

fn revoke(window: &Window) -> Result<Value, String> {
    let revoked = match window.get() {
        Some(session) => native::revoke_grant(&session.game_dir).map_err(|e| e.to_string())?,
        None => false,
    };
    Ok(json!({ "revoked": revoked }))
}
