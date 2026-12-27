//! The launcher's career routes, `<bridge>/career/{start,of,mtime,pending,discard,release}`, which the in-game std calls while a career of
//! a season type is made and loaded.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::start::{self, Of};
use crate::games::Probe;
use crate::games::f1_manager_24::addons::Store;
use crate::games::f1_manager_24::applied;
use crate::games::f1_manager_24::build::{self, BUILD_DIR};
use crate::games::f1_manager_24::{saved_dir, saves, volta};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    #[serde(default)]
    pub career: Option<String>,
    #[serde(default)]
    pub team: Option<Value>,
    #[serde(default)]
    pub slot: Option<Value>,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub why: Option<String>,
    #[serde(default)]
    pub since: Option<i64>,
}

pub const PENDING_FILE: &str = "games/f1_manager_24/career-pending.json";

const SETTLE_STAGES: &[&str] = &["born-quit", "born-start", "quit", "start"];
pub const SETTLE_WITHIN_SECS: i64 = 6 * 3600;
const SETTLE_SLACK_SECS: i64 = 900;
const PLAYED_AFTER_SECS: i64 = 120;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub written: i64,
    pub pending: Pending,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub career: String,
    pub slot: String,
    pub since: i64,
}

pub fn settle_plan(kept: &Kept, now: i64) -> Option<Plan> {
    let p = &kept.pending;
    let stage = p.stage.as_deref()?;
    if !SETTLE_STAGES.contains(&stage) || now - kept.written > SETTLE_WITHIN_SECS {
        return None;
    }
    let slot = match p.slot.as_ref()? {
        Value::String(s) if !s.is_empty() => s.clone(),
        Value::Number(n) => format!("save{n}"),
        _ => return None,
    };
    Some(Plan {
        career: p.career.clone().filter(|c| !c.is_empty())?,
        slot,
        since: p.since.unwrap_or(kept.written - SETTLE_SLACK_SECS),
    })
}

fn pending_file(root: &Path) -> PathBuf {
    root.join(PENDING_FILE)
}

pub fn kept(root: &Path) -> Option<Kept> {
    crate::read_json(&pending_file(root)).ok()
}

fn keep(root: &Path, pending: &Pending) {
    let file = pending_file(root);
    if pending.career.is_none() || pending.stage.is_none() {
        std::fs::remove_file(&file).ok();
        return;
    }
    let mut pending = pending.clone();
    if pending.since.is_none() {
        pending.since = kept(root)
            .filter(|k| k.pending.career == pending.career)
            .and_then(|k| k.pending.since);
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    crate::write_json(
        &file,
        &Kept {
            written: crate::time::now_secs(),
            pending,
        },
    )
    .ok();
}

/// Finishes a season start the game left half done when it closed: the stock save it made is rewritten into the season
/// it was asked for, so Continue and Load Career open the season. Gives a line for what it did.
pub fn settle(root: &Path) -> Vec<String> {
    settle_with(&Career::new(root))
}

pub fn settle_with(career: &Career) -> Vec<String> {
    let root = career.root.as_path();
    let Some(kept) = kept(root) else {
        return Vec::new();
    };
    let file = pending_file(root);
    let Some(plan) = settle_plan(&kept, crate::time::now_secs()) else {
        std::fs::remove_file(&file).ok();
        return Vec::new();
    };
    let slot = Value::String(plan.slot.clone());
    let played = career
        .slot(Some(&slot))
        .is_ok_and(|path| mtime_of(&path) > kept.written + PLAYED_AFTER_SECS);
    if played {
        std::fs::remove_file(&file).ok();
        return vec![format!(
            "warning: the {} start did not finish: the game closed before it was applied to {}, and that career was played on, so {} is a normal F1 Manager 2024 career with stock cars. Start the season again from New Career.",
            plan.career, plan.slot, plan.slot
        )];
    }
    let result = career.start_picked(&plan.career, Some(&slot), Some(plan.since));
    std::fs::remove_file(&file).ok();
    vec![match result {
        Ok((picked, started)) => format!(
            "the game closed before {} was applied to {}: the launcher applied the {} season to it ({})",
            plan.career,
            picked.slot,
            started.year,
            started.repairs.join("; ")
        ),
        Err(Refused::Stale(p)) => format!(
            "warning: the {} start did not finish: the game closed before it was applied to {}, which is older than that start, so it was left as a normal F1 Manager 2024 career",
            plan.career, p.slot
        ),
        Err(Refused::Failed(_, e)) => format!(
            "warning: the {} start did not finish: the game closed before it was applied to {} and the launcher could not apply it: {e}",
            plan.career, plan.slot
        ),
    }]
}

#[derive(Debug, Clone, Default)]
pub struct Place {
    pub saves: Option<PathBuf>,
    pub volta: Option<PathBuf>,
}

#[derive(Debug)]
pub struct Career {
    root: PathBuf,
    here: Place,
    pending: Mutex<Pending>,
}

fn failure(status: u16, why: impl ToString) -> (u16, Value) {
    (status, json!({ "ok": false, "error": why.to_string() }))
}

fn failure_with(status: u16, code: &str, why: impl ToString, picked: Option<&Picked>) -> (u16, Value) {
    let mut body = json!({ "ok": false, "code": code, "error": why.to_string() });
    if let Some(p) = picked {
        body["slot"] = json!(p.slot);
        body["mtime"] = json!(p.mtime);
    }
    (status, body)
}

enum Refused {
    Stale(Picked),
    Failed(Option<Picked>, String),
}

/// The answer for a season start refused for `why`. When the game is shown plain words instead, `why` goes in
/// `detail`, which the bridge notes in `bridge.log` with the rest of the answer.
pub(super) fn start_refused(why: String, players: &[String], picked: Option<&Picked>) -> (u16, Value) {
    let shown = applied::season_refusal(&why, players);
    let (status, mut body) = failure_with(500, "start_failed", shown.as_deref().unwrap_or(&why), picked);
    if shown.is_some() {
        body["detail"] = json!(why);
    }
    (status, body)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    pub slot: String,
    pub mtime: i64,
}

fn mtime_of(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn query_value(query: &str, name: &str) -> Option<String> {
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.replace('+', " "))
        .map(|v| percent(&v))
}

fn percent(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Career {
    pub fn new(root: &Path) -> Self {
        Self::at(root, Place::default())
    }

    pub fn at(root: &Path, here: Place) -> Self {
        Self {
            root: root.to_path_buf(),
            here,
            pending: Mutex::default(),
        }
    }

    fn game_dir(&self) -> Option<PathBuf> {
        let config = crate::store::Store::new(&self.root).config();
        self.game_dir_in(&Probe::here(&config))
    }

    pub(super) fn game_dir_in(&self, probe: &Probe<'_>) -> Option<PathBuf> {
        super::super::DEF.play_copy_in(probe).map(|f| f.dir)
    }

    fn saves_dir(&self) -> Option<PathBuf> {
        self.saves_for(self.game_dir())
    }

    pub(super) fn saves_for(&self, game_dir: Option<PathBuf>) -> Option<PathBuf> {
        self.here
            .saves
            .clone()
            .or_else(|| game_dir.and_then(|g| saved_dir(&g)).map(|s| s.join("SaveGames")))
            .or_else(saves::folder)
    }

    fn volta(&self) -> crate::Result<Vec<u8>> {
        match &self.here.volta {
            Some(p) => std::fs::read(p).map_err(crate::io_err(p)),
            None => volta::stock_db(
                &self
                    .game_dir()
                    .ok_or_else(|| crate::Error::Other("F1 Manager 2024 isn't installed here".into()))?,
            ),
        }
    }

    /// The save file `slot` names, or the newest career save without one.
    pub fn slot(&self, slot: Option<&Value>) -> Result<PathBuf, String> {
        let dir = self.saves_dir().ok_or("the saves folder wasn't found")?;
        let name = match slot {
            None | Some(Value::Null) => None,
            Some(Value::Number(n)) => Some(format!("save{n}")),
            Some(Value::String(s)) if s.chars().all(|c| c.is_ascii_digit()) && !s.is_empty() => {
                Some(format!("save{s}"))
            }
            Some(Value::String(s)) => Some(s.clone()),
            Some(other) => return Err(format!("{other} is not a save slot")),
        };
        match name {
            None => saves::list(&dir)
                .into_iter()
                .next()
                .map(|l| l.path)
                .ok_or_else(|| "no career save yet".to_owned()),
            Some(name) => {
                let stem = name.trim_end_matches(".sav").to_ascii_lowercase();
                std::fs::read_dir(&dir)
                    .map_err(|e| e.to_string())?
                    .flatten()
                    .map(|e| e.path())
                    .find(|p| {
                        p.extension().is_some_and(|x| x.eq_ignore_ascii_case("sav"))
                            && p.file_stem()
                                .is_some_and(|s| s.to_string_lossy().to_ascii_lowercase() == stem)
                    })
                    .ok_or_else(|| format!("no save {name}"))
            }
        }
    }

    pub fn handle(&self, route: &str, method: &str, query: &str, body: &[u8]) -> Option<(u16, Value)> {
        Some(match (route, method) {
            ("start", "POST") => self.start(body),
            ("of", "GET") => self.of(query_value(query, "slot").map(Value::String).as_ref()),
            ("mtime", "GET") => {
                let Some(slot) = query_value(query, "slot").filter(|slot| !slot.is_empty()) else {
                    return Some(failure(400, "a save slot is required"));
                };
                let mtime = self
                    .slot(Some(&Value::String(slot)))
                    .ok()
                    .map(|path| mtime_of(&path));
                (200, json!({ "mtime": mtime }))
            }
            ("pending", "GET") => {
                let p = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
                match p.career {
                    Some(_) => (200, json!(*p)),
                    None => (200, Value::Null),
                }
            }
            ("pending", "POST") => match serde_json::from_slice::<Pending>(body) {
                Ok(p) => {
                    *self.pending.lock().unwrap_or_else(PoisonError::into_inner) = p.clone();
                    keep(&self.root, &p);
                    (200, json!(p))
                }
                Err(_) => failure(
                    400,
                    "the body isn't {\"career\", \"team\", \"slot\", \"stage\"} JSON",
                ),
            },
            ("discard", "POST") => self.discard(body),
            ("release", "POST") => self.release(body),
            ("start" | "of" | "mtime" | "pending" | "discard" | "release", _) => {
                failure(405, "the career routes answer GET and POST")
            }
            _ => return None,
        })
    }

    fn of(&self, slot: Option<&Value>) -> (u16, Value) {
        let read = self
            .slot(slot)
            .and_then(|p| saves::read(&p).map_err(|e| e.to_string()));
        let of = read.and_then(|s| {
            let of = start::career_of(&s).map_err(|e| e.to_string())?;
            let has =
                crate::games::f1_manager_24::saves::career_type::custom_tables(&s.db).unwrap_or_default();
            Ok((
                of,
                s.meta(),
                super::advance::marker_of(&s),
                has,
                super::staff_ids::moved_in(&s.db),
            ))
        });
        match of {
            Ok((Of { career, year }, meta, progressive, has, moved)) => {
                let mut out = json!({ "career": career, "year": year });
                if !has.is_empty() {
                    out["has"] = json!(has);
                }
                if !moved.is_empty() {
                    out["moved"] = json!(moved);
                }
                if let Some(p) = progressive {
                    out["progressive"] = p;
                }
                if let Some(m) = meta {
                    out["day"] = json!(m.day);
                    out["team"] = json!(m.team);
                    out["team_id"] = json!(m.team_id);
                }
                (200, out)
            }
            Err(e) => {
                crate::diagnostics::phases::note(format!(
                    "career type: the game asked what a save is and it can't be read: {e}"
                ));
                failure(404, e)
            }
        }
    }

    fn discard(&self, body: &[u8]) -> (u16, Value) {
        #[derive(Deserialize)]
        struct Ask {
            #[serde(default)]
            slot: Option<Value>,
        }
        let Ok(ask) = serde_json::from_slice::<Ask>(body) else {
            return failure(400, "the body isn't {\"slot\"} JSON");
        };
        let removed = || -> Result<(String, PathBuf), String> {
            let path = self.slot(ask.slot.as_ref())?;
            let save = saves::read(&path).map_err(|e| e.to_string())?;
            let of = start::career_of(&save).map_err(|e| e.to_string())?;
            if of.career != "stock" {
                return Err(format!(
                    "{} is a {} career, only a stock save is removed here",
                    path.display(),
                    of.career
                ));
            }
            let backup = saves::backup(&self.root, &path).map_err(|e| e.to_string())?;
            std::fs::remove_file(&path).map_err(|e| e.to_string())?;
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            Ok((name, backup))
        };
        match removed() {
            Ok((slot, backup)) => (200, json!({ "ok": true, "slot": slot, "backup": backup })),
            Err(e) => failure(500, e),
        }
    }

    fn start(&self, body: &[u8]) -> (u16, Value) {
        #[derive(Deserialize)]
        struct Ask {
            career: String,
            #[serde(default)]
            slot: Option<Value>,
            #[serde(default)]
            since: Option<i64>,
        }
        let Ok(ask) = serde_json::from_slice::<Ask>(body) else {
            return failure(400, "the body isn't {\"career\", \"slot\", \"since\"} JSON");
        };
        match self.start_picked(&ask.career, ask.slot.as_ref(), ask.since) {
            Ok((picked, s)) => (
                200,
                json!({
                    "ok": true, "career": s.career, "slot": picked.slot, "mtime": picked.mtime,
                    "picked": ask.slot.as_ref().is_none_or(Value::is_null),
                    "year": s.year, "day": s.day, "races": s.races, "repairs": s.repairs, "notes": s.notes,
                }),
            ),
            Err(Refused::Stale(picked)) => failure_with(
                400,
                "slot_older_than_request",
                format!(
                    "{} was last written at {}, before the request's since {}: it isn't the career just made, so nothing was changed",
                    picked.slot,
                    picked.mtime,
                    ask.since.unwrap_or_default()
                ),
                Some(&picked),
            ),
            Err(Refused::Failed(picked, e)) => start_refused(e, &self.players_paks(), picked.as_ref()),
        }
    }

    fn players_paks(&self) -> Vec<String> {
        let ours = applied::Applied::read(&Store::new(&self.root));
        self.game_dir()
            .map(|dir| applied::players_paks(&dir, ours.as_ref()))
            .unwrap_or_default()
    }

    fn release(&self, body: &[u8]) -> (u16, Value) {
        #[derive(Deserialize)]
        struct Ask {
            #[serde(default)]
            slot: Option<Value>,
        }
        let Ok(ask) = serde_json::from_slice::<Ask>(body) else {
            return failure(400, "the body isn't {\"slot\"} JSON");
        };
        match self.release_slot(ask.slot.as_ref()) {
            Ok((slot, r)) => (
                200,
                json!({ "ok": true, "slot": slot, "changed": r.changed, "backup": r.backup }),
            ),
            Err(e) => failure(500, e),
        }
    }

    pub fn release_slot(&self, slot: Option<&Value>) -> Result<(String, start::Released), String> {
        let path = self.slot(slot)?;
        let released = start::release(&self.root, &path, false).map_err(|e| e.to_string())?;
        let slot = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok((slot, released))
    }

    pub fn start_slot(&self, career: &str, slot: Option<&Value>) -> Result<(String, start::Started), String> {
        self.start_picked(career, slot, None)
            .map(|(picked, started)| (picked.slot, started))
            .map_err(|e| match e {
                Refused::Stale(p) => format!("{} is older than the request", p.slot),
                Refused::Failed(_, e) => e,
            })
    }

    fn start_picked(
        &self,
        career: &str,
        slot: Option<&Value>,
        since: Option<i64>,
    ) -> Result<(Picked, start::Started), Refused> {
        let fail = |picked: Option<&Picked>, e: String| Refused::Failed(picked.cloned(), e);
        let built = build::saved(&Store::new(&self.root).dir.join(BUILD_DIR))
            .ok_or_else(|| fail(None, "the launcher has no build with career types yet".into()))?;
        let db = built
            .careers
            .iter()
            .find(|c| c.id == career || c.key == career)
            .ok_or_else(|| fail(None, format!("no career type {career}")))?;
        let path = self.slot(slot).map_err(|e| fail(None, e))?;
        let picked = Picked {
            slot: stem_of(&path),
            mtime: mtime_of(&path),
        };
        if since.is_some_and(|since| picked.mtime < since) {
            return Err(Refused::Stale(picked));
        }
        if let Some(started) = start::already(&path, &[&db.id, &db.key]) {
            return Ok((picked, started));
        }
        let volta = self.volta().map_err(|e| fail(Some(&picked), e.to_string()))?;
        let started = start::start(&self.root, &path, &db.path, &volta)
            .map_err(|e| fail(Some(&picked), e.to_string()))?;
        Ok((picked, started))
    }
}
