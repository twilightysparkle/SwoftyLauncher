//! What the launcher answers the module: the career save container (a save's databases and description in and
//! out, written after a backup with its checksums set), the save list, the in-game Multiplayer addon, and whether
//! the game runs. Blobs travel as standard base64.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::games::f1_manager_24::addons::{OPTIONS_FILE, Store};
use crate::games::f1_manager_24::career::{self, Db};
use crate::games::f1_manager_24::saves::gvas::{Text, Value as G};
use crate::games::f1_manager_24::saves::{self, Save};
use crate::{Result, io_err};

/// The in-game Multiplayer addon the launcher installs while the player is in a room: a page in the SWOFTY menu
/// with the room code, the players and a sync button, which talks to the module's bridge. Its files are in the
/// repository's `games/f1_manager_24/addons/multiplayer/` and built into the launcher.
pub const ADDON_ID: &str = "swofty.f1m-multiplayer";

pub(super) const FILES: [(&str, &str); 6] = [
    (
        "swofty.json",
        include_str!("../../../../../../games/f1_manager_24/addons/multiplayer/swofty.json"),
    ),
    (
        "registry/multiplayer.json",
        include_str!("../../../../../../games/f1_manager_24/addons/multiplayer/registry/multiplayer.json"),
    ),
    (
        "ui/swofty/addons/swofty.f1m-multiplayer/main.js",
        include_str!(
            "../../../../../../games/f1_manager_24/addons/multiplayer/ui/swofty/addons/swofty.f1m-multiplayer/main.js"
        ),
    ),
    (
        "ui/swofty/addons/swofty.f1m-multiplayer/main.css",
        include_str!(
            "../../../../../../games/f1_manager_24/addons/multiplayer/ui/swofty/addons/swofty.f1m-multiplayer/main.css"
        ),
    ),
    (
        "ui/swofty/addons/swofty.f1m-multiplayer/deals.js",
        include_str!(
            "../../../../../../games/f1_manager_24/addons/multiplayer/ui/swofty/addons/swofty.f1m-multiplayer/deals.js"
        ),
    ),
    (
        "ui/swofty/addons/swofty.f1m-multiplayer/racecontrol.js",
        include_str!(
            "../../../../../../games/f1_manager_24/addons/multiplayer/ui/swofty/addons/swofty.f1m-multiplayer/racecontrol.js"
        ),
    ),
];

/// The block the game keeps for each of a career save's two older copies.
const OLDER_META: &str = "m_metadataBackup";

/// Installs this launcher's copy of the addon into the data folder `root` and turns it on, or turns it off.
pub fn install(root: &Path, on: bool) -> Result<()> {
    let store = Store::new(root);
    if !on {
        return match store.addons_dir().join(ADDON_ID).is_dir() {
            true => store.set_enabled(ADDON_ID, false),
            false => Ok(()),
        };
    }
    let dir = store.addons_dir().join(ADDON_ID);
    for (rel, text) in FILES {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io_err(parent))?;
        }
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
            std::fs::write(&path, text).map_err(io_err(&path))?;
        }
    }
    store.set_enabled(ADDON_ID, true)
}

/// Sets the addon's `bridge` option, the address of the module's bridge, which the next build passes to the page.
/// Unchanged values are not written, so the build is not redone for nothing.
pub fn set_bridge(root: &Path, url: &str) -> Result<()> {
    let dir = Store::new(root).addon_data_dir(ADDON_ID);
    let path = dir.join(OPTIONS_FILE);
    let mut options: Map<String, Value> = crate::read_json(&path).unwrap_or_default();
    if options.get("bridge").and_then(Value::as_str) == Some(url) {
        return Ok(());
    }
    options.insert("bridge".into(), Value::String(url.to_owned()));
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    crate::write_json(&path, &options)
}

/// What the game's two older copies are told about their manager when the module seats a player.
#[derive(Debug, Clone, Deserialize)]
struct Backups {
    team: i64,
    first: String,
    last: String,
    /// The team's name key.
    key: String,
}

fn text<'a>(request: &'a Value, key: &str) -> std::result::Result<&'a str, String> {
    request
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("the request has no `{key}`"))
}

fn path(request: &Value, key: &str) -> std::result::Result<PathBuf, String> {
    text(request, key).map(PathBuf::from)
}

fn blob(request: &Value, key: &str) -> std::result::Result<Vec<u8>, String> {
    STANDARD
        .decode(text(request, key)?)
        .map_err(|e| format!("`{key}` is not base64: {e}"))
}

fn said(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The save `request` asks to write: the file it was read from (`sav`) with its databases (`db`, `older`), its
/// description brought up to date from the database when `describe`, and its older copies' descriptions set from
/// `backups`.
pub(super) fn written(request: &Value) -> std::result::Result<Save, String> {
    let mut save = Save::parse(&blob(request, "sav")?).map_err(said)?;
    let older = request.get("older").cloned().unwrap_or(Value::Null);
    save.db = blob(request, "db")?;
    save.older = [blob(&older, "0")?, blob(&older, "1")?];
    if request.get("describe").and_then(Value::as_bool) == Some(true) {
        let db = Db::open(&save.db).map_err(said)?;
        career::describe(&db, &mut save).map_err(said)?;
    }
    let backups = request.get("backups").filter(|b| !b.is_null()).cloned();
    if let Some(b) = backups {
        let b: Backups = serde_json::from_value(b).map_err(|e| format!("`backups`: {e}"))?;
        for i in 0..2 {
            if let Some(p) = save.gvas.get_mut(OLDER_META, i) {
                if let Ok(id) = i8::try_from(b.team) {
                    p.set_field("TeamID", G::Int8(id));
                }
                p.set_field("Team", G::Str(Text::new(b.key.clone())));
                p.set_field("FirstName", G::Str(Text::new(b.first.clone())));
                p.set_field("LastName", G::Str(Text::new(b.last.clone())));
            }
        }
    }
    Ok(save)
}

/// The multiplayer addon's `swofty.json` as the launcher builds it in.
pub(super) fn manifest() -> &'static str {
    FILES[0].1
}

/// Answers the module's request `{"op": ...}`.
pub(super) fn answer(request: &Value) -> std::result::Result<Value, String> {
    match request.get("op").and_then(Value::as_str).unwrap_or_default() {
        "save.decode" => {
            let save = Save::parse(&blob(request, "sav")?).map_err(said)?;
            Ok(json!({
                "db": STANDARD.encode(&save.db),
                "older": { "0": STANDARD.encode(&save.older[0]), "1": STANDARD.encode(&save.older[1]) },
                "meta": save.meta(),
            }))
        }
        "save.write" => {
            let (root, to) = (path(request, "root")?, path(request, "path")?);
            let save = written(request)?;
            saves::write(&root, &to, &save).map_err(said)?;
            Ok(json!({ "meta": saves::peek_meta(&to).map_err(said)? }))
        }
        "save.peek" => {
            let at = path(request, "path")?;
            let meta = saves::peek_meta(&at).map_err(said)?;
            meta.map(|m| json!(m))
                .ok_or_else(|| format!("{} has no career description", at.display()))
        }
        "saves.list" => Ok(json!(saves::list(&path(request, "dir")?))),
        "addon" => {
            let on = request.get("on").and_then(Value::as_bool).unwrap_or(false);
            install(&path(request, "root")?, on).map_err(said)?;
            Ok(Value::Null)
        }
        "addon.bridge" => {
            set_bridge(&path(request, "root")?, text(request, "url")?).map_err(said)?;
            Ok(Value::Null)
        }
        "game.running" => Ok(json!(!super::super::play::running().is_empty())),
        other => Err(format!("the launcher has no answer for `{other}`")),
    }
}
