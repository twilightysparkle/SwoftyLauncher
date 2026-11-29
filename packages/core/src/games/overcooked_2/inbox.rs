//! The launcher's commands to a running core and the core's answers, as files in the session folder: the launcher
//! writes `<session>/inbox/<unix-ms>-<n>.json`, which the core handles in name order and deletes; the core writes
//! `<session>/outbox/<unix-ms>-<n>.json`, which the launcher reads and deletes.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::launch::Paths;
use crate::{Result, io_err};

pub const INBOX_DIR: &str = "inbox";
pub const OUTBOX_DIR: &str = "outbox";
/// How long an outbox file that can't be read is left for the core to finish writing it.
const UNFINISHED: Duration = Duration::from_secs(10);

/// What the launcher asks the running core to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Play the level in `dir` from the main menu.
    PlayLevel { dir: PathBuf },
    /// Open the level editor on the level in `dir`, or on a new level.
    OpenEditor {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dir: Option<PathBuf>,
    },
    /// Load the installed addons in `dirs` into the running game, which registers their content.
    LoadAddons { dirs: Vec<PathBuf> },
}

/// An addon the core names: its id and version.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct AddonRef {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub version: String,
}

/// What the core needs addons for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeedFor {
    /// A level the player started.
    #[default]
    Level,
    /// A level the host of an online lobby started.
    Lobby,
}

/// What the core tells the launcher.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    LevelSaved {
        #[serde(default)]
        dir: PathBuf,
        #[serde(default)]
        id: String,
        #[serde(default)]
        version: u32,
    },
    LevelStarted {
        #[serde(default)]
        id: String,
        #[serde(default)]
        online: bool,
        #[serde(default)]
        players: u32,
        #[serde(default)]
        swofty_players: u32,
    },
    LevelRefused {
        #[serde(default)]
        id: String,
        #[serde(default)]
        reason: String,
    },
    /// A level needs addons the game hasn't loaded.
    NeedAddons {
        #[serde(default, rename = "for")]
        for_: NeedFor,
        #[serde(default)]
        level: String,
        #[serde(default)]
        addons: Vec<AddonRef>,
    },
    AddonsLoaded {
        #[serde(default)]
        addons: Vec<AddonRef>,
    },
    AddonsFailed {
        #[serde(default)]
        addons: Vec<AddonRef>,
        #[serde(default)]
        reason: String,
    },
}

pub fn inbox_dir(session: &Path) -> PathBuf {
    session.join(INBOX_DIR)
}

pub fn outbox_dir(session: &Path) -> PathBuf {
    session.join(OUTBOX_DIR)
}

/// `<unix-ms>-<n>`, `n` counting the names made in the same millisecond, so names sort in the order they were made.
fn next_name() -> String {
    static LAST: Mutex<(u128, u32)> = Mutex::new((0, 0));
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let (at, n) = match *last {
        (at, n) if at >= ms => (at, n + 1),
        _ => (ms, 0),
    };
    *last = (at, n);
    format!("{at:013}-{n:03}")
}

impl Command {
    /// The command with its folders as the game names them.
    pub fn shown(&self, paths: Paths) -> Self {
        match self {
            Self::PlayLevel { dir } => Self::PlayLevel { dir: paths.show(dir) },
            Self::OpenEditor { dir } => Self::OpenEditor {
                dir: dir.as_deref().map(|d| paths.show(d)),
            },
            Self::LoadAddons { dirs } => Self::LoadAddons {
                dirs: dirs.iter().map(|d| paths.show(d)).collect(),
            },
        }
    }
}

/// Sends `cmd` to the core playing the session in `session`, through a temporary file renamed into place, with its
/// folders named the way that session's game names them.
pub fn send(session: &Path, cmd: &Command) -> Result<PathBuf> {
    let path = inbox_dir(session).join(format!("{}.json", next_name()));
    crate::write_json(&path, &cmd.shown(super::session::paths_of(session)))?;
    Ok(path)
}

/// The `.json` files of `dir` in the order the names give: by time, then by count.
fn in_order(dir: &Path) -> Vec<PathBuf> {
    let key = |p: &PathBuf| {
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        let (ms, n) = stem.split_once('-').unwrap_or((&stem, "0"));
        (
            ms.parse::<u128>().unwrap_or(u128::MAX),
            n.parse::<u64>().unwrap_or(u64::MAX),
            stem.clone(),
        )
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json") && p.is_file())
        .collect();
    files.sort_by_key(key);
    files
}

/// The commands the core has not handled yet.
pub fn pending(session: &Path) -> Vec<PathBuf> {
    in_order(&inbox_dir(session))
}

/// The core's answers since the last call, oldest first, each file deleted once read. A file the core is still
/// writing is left for the next call; one that never reads as an answer is dropped.
pub fn take(session: &Path) -> Vec<Event> {
    let mut events = Vec::new();
    for path in in_order(&outbox_dir(session)) {
        let text = match std::fs::read(&path) {
            Ok(text) => text,
            Err(_) => continue,
        };
        match serde_json::from_slice::<Event>(&text) {
            Ok(event) => events.push(event),
            Err(e) => {
                let young = std::fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < UNFINISHED));
                let complete = serde_json::from_slice::<serde_json::Value>(&text).is_ok();
                if young && !complete {
                    continue;
                }
                eprintln!(
                    "swofty-core: overcooked 2: left out {} from the outbox: {e}",
                    path.display()
                );
            }
        }
        if let Err(e) = std::fs::remove_file(&path).map_err(io_err(&path)) {
            eprintln!("swofty-core: overcooked 2: {e}");
        }
    }
    events
}
