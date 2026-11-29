//! What a launch puts in the game folder, written down in the session before it is put there, so it comes back
//! out however the session ends: when the game closes, or, after the launcher or the game died, at the next start
//! of the launcher, the next Play or the launcher's next look while the game isn't running.
//!
//! A file is only taken out while it still holds what the launch put there; one that holds something else is a
//! player's own now and stays.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::addons::Store;
use super::launch::{Place, Plan};
use crate::Result;

pub const RECORD_FILE: &str = "placed.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedFile {
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub game_dir: PathBuf,
    /// The exe file the game runs as.
    pub exe: String,
    /// The process the launch spawned, once it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    pub files: Vec<PlacedFile>,
}

pub fn record_path(session: &Path) -> PathBuf {
    session.join(RECORD_FILE)
}

impl Record {
    /// The record of what `plan` places.
    pub fn of(plan: &Plan) -> Result<Self> {
        Self::new(&plan.cwd, plan.build.exe(), &plan.place)
    }

    /// The record of `place`, put in the game folder `game_dir` for a game that runs as the exe `exe`.
    pub fn new(game_dir: &Path, exe: &str, place: &[Place]) -> Result<Self> {
        let files = place
            .iter()
            .map(|p| {
                Ok(PlacedFile {
                    path: p.path().to_path_buf(),
                    sha256: crate::game_folder::baseline::sha256_bytes(&p.bytes()?),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            game_dir: game_dir.to_path_buf(),
            exe: exe.to_owned(),
            pid: None,
            files,
        })
    }

    pub fn read(session: &Path) -> Option<Self> {
        crate::read_json(&record_path(session)).ok()
    }

    pub fn write(&self, session: &Path) -> Result<()> {
        crate::write_json(&record_path(session), self)
    }
}

/// Takes the files the record in `session` names out of the game folder, and the record once nothing it names is
/// left. Gives what could not be taken out (a file the game still has open on Windows), for the next try.
pub fn take_out(session: &Path) -> Vec<String> {
    let Some(record) = Record::read(session) else {
        return Vec::new();
    };
    let mut problems = Vec::new();
    for file in &record.files {
        let Ok(bytes) = std::fs::read(&file.path) else {
            if file.path.exists() {
                problems.push(format!("could not read {}", file.path.display()));
            }
            continue;
        };
        if crate::game_folder::baseline::sha256_bytes(&bytes) != file.sha256 {
            continue;
        }
        if let Err(e) = std::fs::remove_file(&file.path) {
            problems.push(format!("could not take {} out: {e}", file.path.display()));
        }
    }
    if problems.is_empty() {
        std::fs::remove_file(record_path(session)).ok();
    }
    problems
}

/// What [`sweep`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Swept {
    /// Sessions whose files were taken out.
    pub cleared: Vec<PathBuf>,
    /// Sessions left alone because their game is still running.
    pub running: Vec<PathBuf>,
    pub problems: Vec<String>,
}

impl Swept {
    pub fn lines(&self) -> Vec<String> {
        self.cleared
            .iter()
            .map(|s| {
                format!(
                    "took Doorstop back out of the game folder for the unfinished session {}",
                    s.display()
                )
            })
            .chain(self.problems.iter().cloned())
            .collect()
    }
}

/// The sessions of `store` with a record still there.
pub fn recorded(store: &Store) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(store.sessions_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|d| record_path(d).is_file())
        .collect();
    dirs.sort();
    dirs
}

/// Takes out what every session of `store` whose game is not `running` left in the game folder.
pub fn sweep(store: &Store, running: impl Fn(&Path, &Record) -> bool) -> Swept {
    let mut swept = Swept::default();
    for session in recorded(store) {
        let Some(record) = Record::read(&session) else {
            continue;
        };
        if running(&session, &record) {
            swept.running.push(session);
            continue;
        }
        let problems = take_out(&session);
        if problems.is_empty() {
            swept.cleared.push(session);
        }
        swept.problems.extend(problems);
    }
    swept
}

/// How long a record without a process is taken for a launch still starting its game: longer than a start
/// through Steam waits for the game.
pub const STARTING: Duration = Duration::from_secs(120);

/// [`sweep`] with the games running on this computer. A record that names no process yet belongs to a launch
/// that is still starting, until [`STARTING`] has passed.
pub fn sweep_here(store: &Store) -> Swept {
    let running = super::running_sessions(store);
    sweep(store, |session, record| {
        let session_abs = std::path::absolute(session).unwrap_or_else(|_| session.to_path_buf());
        running.contains(&session_abs) || pid_runs(record) || (record.pid.is_none() && starting(session))
    })
}

fn starting(session: &Path) -> bool {
    std::fs::metadata(record_path(session))
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < STARTING))
}

/// Whether the process the launch spawned still runs: the game's exe itself, or on Linux the wrapper that starts
/// it (`steam-run`, Proton's script), which names the exe among its arguments while the game loads.
pub fn pid_runs(record: &Record) -> bool {
    let Some(pid) = record.pid else {
        return false;
    };
    if crate::platform::process::running_named(&record.exe).contains(&pid) {
        return true;
    }
    if !cfg!(target_os = "linux") {
        return false;
    }
    let exe = record.game_dir.join(&record.exe).display().to_string();
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .unwrap_or_default()
        .split(|b| *b == 0)
        .any(|arg| arg == exe.as_bytes())
}
