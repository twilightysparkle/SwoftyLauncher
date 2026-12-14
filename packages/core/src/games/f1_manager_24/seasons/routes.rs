//! The launcher's career routes, `<bridge>/career/{start,of,pending}`, which the in-game std calls while a career of
//! a season type is made and loaded.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::start::{self, Of};
use crate::games::Probe;
use crate::games::f1_manager_24::addons::Store;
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

    fn slot(&self, slot: Option<&Value>) -> Result<PathBuf, String> {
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
                    (200, json!(p))
                }
                Err(_) => failure(
                    400,
                    "the body isn't {\"career\", \"team\", \"slot\", \"stage\"} JSON",
                ),
            },
            ("start" | "of" | "pending", _) => failure(405, "the career routes answer GET and POST"),
            _ => return None,
        })
    }

    fn of(&self, slot: Option<&Value>) -> (u16, Value) {
        let read = self
            .slot(slot)
            .and_then(|p| saves::read(&p).map_err(|e| e.to_string()));
        let of = read.and_then(|s| {
            let of = start::career_of(&s).map_err(|e| e.to_string())?;
            Ok((of, s.meta()))
        });
        match of {
            Ok((Of { career, year }, meta)) => {
                let mut out = json!({ "career": career, "year": year });
                if let Some(m) = meta {
                    out["day"] = json!(m.day);
                    out["team"] = json!(m.team);
                    out["team_id"] = json!(m.team_id);
                }
                (200, out)
            }
            Err(e) => failure(404, e),
        }
    }

    fn start(&self, body: &[u8]) -> (u16, Value) {
        #[derive(Deserialize)]
        struct Ask {
            career: String,
            #[serde(default)]
            slot: Option<Value>,
        }
        let Ok(ask) = serde_json::from_slice::<Ask>(body) else {
            return failure(400, "the body isn't {\"career\", \"slot\"} JSON");
        };
        let run = || self.start_slot(&ask.career, ask.slot.as_ref());
        match run() {
            Ok((slot, s)) => (
                200,
                json!({ "ok": true, "career": s.career, "slot": slot, "year": s.year, "day": s.day, "races": s.races }),
            ),
            Err(e) => failure(500, e),
        }
    }

    pub fn start_slot(&self, career: &str, slot: Option<&Value>) -> Result<(String, start::Started), String> {
        let built = build::saved(&Store::new(&self.root).dir.join(BUILD_DIR))
            .ok_or("the launcher has no build with career types yet")?;
        let db = built
            .careers
            .iter()
            .find(|c| c.id == career || c.key == career)
            .ok_or_else(|| format!("no career type {career}"))?;
        let path = self.slot(slot)?;
        let volta = self.volta().map_err(|e| e.to_string())?;
        let started = start::start(&self.root, &path, &db.path, &volta).map_err(|e| e.to_string())?;
        let slot = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok((slot, started))
    }
}
