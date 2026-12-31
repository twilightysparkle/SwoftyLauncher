use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Result, read_json, write_json};

pub const INJECT: &str = "inject.json";
pub const INJECTED: &str = "injected.json";
/// The requests a profile load took: the core renames `inject.json` to this before it applies any of
/// them and deletes it once `injected.json` holds the answers.
pub const APPLYING: &str = "inject.applying.json";
/// The answer to a request whose profile load stopped before it answered.
pub const WITHDRAWN: &str = "F1 25 stopped while this restore was applied, so the launcher withdrew it; the next \
                             Play loads the save without it";

/// The answer to a restore the launcher withdrew because the save had no copy to go back to.
pub const NO_COPY: &str = "the launcher could not keep a copy of the save as it was, so it restored nothing; your \
                           careers are as you left them";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub id: String,
    pub generation: u64,
    pub container: String,
    pub replace: bool,
    /// Drop the container the splice keeps instead of putting anything back: `generation` is the one that holds
    /// the copy the launcher backed up, and nothing is read from it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove: bool,
    /// The sha-256 of the container in the generation the rewrite was made from; the core replaces only a
    /// loaded container that hashes the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_sha256: Option<String>,
}

impl Request {
    /// A restore somebody asked for, not a removal and not the launcher's own rewrite of a container.
    pub fn is_restore(&self) -> bool {
        self.replace && !self.remove && self.base_sha256.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Requests {
    schema: u32,
    requests: Vec<Request>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub id: String,
    pub ok: bool,
    #[serde(default)]
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Answers {
    #[serde(default = "schema")]
    schema: u32,
    #[serde(default)]
    results: Vec<Answer>,
}

fn schema() -> u32 {
    1
}

pub fn pending(root: &Path) -> Vec<Request> {
    read_json::<Requests>(&root.join(INJECT)).map_or_else(|_| Vec::new(), |r| r.requests)
}

pub fn answers(root: &Path) -> Vec<Answer> {
    read_json::<Answers>(&root.join(INJECTED)).map_or_else(|_| Vec::new(), |a| a.results)
}

/// The requests a profile load took and has not answered yet.
pub fn applying(root: &Path) -> Vec<Request> {
    read_json::<Requests>(&root.join(APPLYING)).map_or_else(|_| Vec::new(), |r| r.requests)
}

/// Answer the requests of a profile load that stopped before it answered them (the game closed or
/// crashed while it applied them) as withdrawn, and remove them so no later load applies them. Only
/// while F1 25 is closed: a running game may still answer them.
pub fn withdraw_unanswered(root: &Path) -> Result<Vec<Request>> {
    let path = root.join(APPLYING);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let requests = applying(root);
    let mut results: Vec<Answer> = answers(root)
        .into_iter()
        .filter(|a| !requests.iter().any(|r| r.id == a.id))
        .collect();
    results.extend(requests.iter().map(|r| Answer {
        id: r.id.clone(),
        ok: false,
        detail: WITHDRAWN.to_owned(),
    }));
    write_json(&root.join(INJECTED), &Answers { schema: 1, results })?;
    std::fs::remove_file(&path).map_err(crate::io_err(&path))?;
    Ok(requests)
}

/// The restores the launcher took back because it could not copy the save first. The launcher shows them until the
/// player closes the message, also after a restart.
#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    /// When the restores were asked for, which tells one refusal from the next.
    pub at: f64,
    pub modes: Vec<String>,
}

impl Refused {
    pub fn path(data: &Path) -> std::path::PathBuf {
        data.join("state").join("restore-refused.json")
    }

    pub fn read(data: &Path) -> Option<Self> {
        let path = Self::path(data);
        let requests = read_json::<Requests>(&path).ok()?.requests;
        let mut modes: Vec<String> = requests
            .iter()
            .filter(|r| r.is_restore())
            .map(|r| super::mode_of(&r.container))
            .collect();
        modes.sort();
        modes.dedup();
        let at = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
        let at = at.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
        (!modes.is_empty()).then_some(Self { at, modes })
    }

    pub fn clear(data: &Path) {
        std::fs::remove_file(Self::path(data)).ok();
    }
}

/// Take back the restores that wait for the next profile load, answer them with [`NO_COPY`] and leave them for
/// [`Refused`]; how many there were. The request file is moved, not written again: a full disk is the likely reason the
/// save has no copy, and it takes no new file.
pub fn refuse_restores(data: &Path, root: &Path) -> Result<usize> {
    let (restores, rest): (Vec<Request>, Vec<Request>) =
        pending(root).into_iter().partition(Request::is_restore);
    if restores.is_empty() {
        return Ok(0);
    }
    let refused = Refused::path(data);
    if let Some(dir) = refused.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    if std::fs::rename(root.join(INJECT), &refused).is_err() {
        hold(root, INJECT, Vec::new())?;
        let requests = restores.clone();
        write_json(&refused, &Requests { schema: 1, requests }).ok();
    }
    let rewrites = rest.iter().any(|r| r.base_sha256.is_some());
    if hold(root, INJECT, rest).is_err() && rewrites {
        super::rewrite::check_again(root);
    }
    let answers = restores.iter().map(|r| Answer {
        id: r.id.clone(),
        ok: false,
        detail: NO_COPY.to_owned(),
    });
    answer(root, answers.collect()).ok();
    Ok(restores.len())
}

/// The requests `file` of `root` holds: [`INJECT`] or [`APPLYING`].
pub(super) fn held(root: &Path, file: &str) -> Vec<Request> {
    read_json::<Requests>(&root.join(file)).map_or_else(|_| Vec::new(), |r| r.requests)
}

/// Write `requests` as `file` of `root` whole, or remove the file when there are none.
pub(super) fn hold(root: &Path, file: &str, requests: Vec<Request>) -> Result<()> {
    let path = root.join(file);
    if requests.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(crate::io_err(&path)(e)),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(root).map_err(crate::io_err(root))?;
    write_json(&path, &Requests { schema: 1, requests })
}

/// Add `more` to the answers in [`INJECTED`], each id once.
pub(super) fn answer(root: &Path, more: Vec<Answer>) -> Result<()> {
    let mut results = answers(root);
    for a in more {
        if !results.iter().any(|r| r.id == a.id) {
            results.push(a);
        }
    }
    std::fs::create_dir_all(root).map_err(crate::io_err(root))?;
    write_json(&root.join(INJECTED), &Answers { schema: 1, results })
}

/// Writes `more` as one change of the request file, each taking the place of a waiting one for its container.
pub(crate) fn add(root: &Path, more: Vec<Request>) -> Result<()> {
    let mut requests = pending(root);
    requests.retain(|r| !more.iter().any(|m| m.container == r.container));
    requests.extend(more);
    hold(root, INJECT, requests)
}

pub fn ask(root: &Path, generation: u64, container: &str, replace: bool, now: i64) -> Result<Request> {
    ask_based(root, generation, container, replace, None, now)
}

pub fn ask_based(
    root: &Path,
    generation: u64,
    container: &str,
    replace: bool,
    base_sha256: Option<String>,
    now: i64,
) -> Result<Request> {
    let mut requests = pending(root);
    if let Some(same) = requests
        .iter()
        .find(|r| r.generation == generation && r.container == container && r.replace == replace)
    {
        return Ok(same.clone());
    }
    requests.retain(|r| r.container != container);
    let request = Request {
        id: format!("r{now}-{container}"),
        generation,
        container: container.to_owned(),
        replace,
        remove: false,
        base_sha256,
    };
    requests.push(request.clone());
    std::fs::create_dir_all(root).map_err(crate::io_err(root))?;
    write_json(&root.join(INJECT), &Requests { schema: 1, requests })?;
    Ok(request)
}

/// Ask the core to drop the kept container `container` at the next profile load, so the splice does not write it
/// back. `generation` is the one the launcher backed it up from.
pub fn ask_remove(root: &Path, generation: u64, container: &str, now: i64) -> Result<Request> {
    let mut requests = pending(root);
    if let Some(same) = requests.iter().find(|r| r.remove && r.container == container) {
        return Ok(same.clone());
    }
    requests.retain(|r| r.container != container);
    let request = Request {
        id: format!("x{now}-{container}"),
        generation,
        container: container.to_owned(),
        replace: false,
        remove: true,
        base_sha256: None,
    };
    requests.push(request.clone());
    std::fs::create_dir_all(root).map_err(crate::io_err(root))?;
    write_json(&root.join(INJECT), &Requests { schema: 1, requests })?;
    Ok(request)
}

pub fn withdraw(root: &Path, id: &str) -> Result<()> {
    let mut requests = pending(root);
    requests.retain(|r| r.id != id);
    match requests.is_empty() {
        true => {
            std::fs::remove_file(root.join(INJECT)).ok();
            Ok(())
        }
        false => write_json(&root.join(INJECT), &Requests { schema: 1, requests }),
    }
}
