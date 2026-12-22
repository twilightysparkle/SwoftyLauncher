//! The levels server (`/v1/levels`): the levels players uploaded, their zips and thumbnails, uploads with the
//! launcher's Discord sign-in, deletes by the uploader or an admin, and a count of plays.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Envelope, ZIP_LIMIT};
use crate::online::server::api::ApiError;
use crate::online::server::http::{self, Answer, Field};
use crate::online::server::sign_in;

const TIMEOUT: Duration = Duration::from_secs(15);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(90);
const LIST_LIMIT: u64 = 16 * 1024 * 1024;
const ANSWER_LIMIT: u64 = 1024 * 1024;
const LISTER: &str = "the levels server";

/// Who uploaded a level.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uploader {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
}

/// A level the server lists: its envelope and what the server keeps about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Level {
    #[serde(flatten)]
    pub envelope: Envelope,
    #[serde(default)]
    pub uploader: Uploader,
    #[serde(default)]
    pub uploaded: String,
    #[serde(default)]
    pub updated: String,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub plays: u64,
    #[serde(default)]
    pub stars: u64,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub sha256: String,
}

impl Level {
    pub fn id(&self) -> &str {
        &self.envelope.id
    }

    /// Who to credit: the uploader, else the author `level.json` names.
    pub fn author(&self) -> &str {
        match self.uploader.name.trim() {
            "" => &self.envelope.author,
            name => name,
        }
    }

    /// The uploader's avatar as a link: a full link, or the CDN link of a Discord avatar hash.
    pub fn avatar(&self) -> Option<String> {
        sign_in::avatar_link(Some(self.uploader.id.as_str()), self.uploader.avatar.as_deref())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    New,
    Plays,
    Stars,
}

impl Sort {
    pub fn param(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Plays => "plays",
            Self::Stars => "stars",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::New, Self::Plays, Self::Stars]
            .into_iter()
            .find(|v| v.param() == s)
    }
}

#[derive(Deserialize)]
struct Listed {
    levels: Vec<Value>,
}

/// The levels of a `/v1/levels` answer; an entry this launcher can't read, or one for another game, is left out.
pub fn parse_list(text: &[u8]) -> Option<Vec<Level>> {
    let listed: Listed = serde_json::from_slice(text).ok()?;
    let game = swofty_addon::game::OVERCOOKED_2.id;
    Some(
        listed
            .levels
            .into_iter()
            .filter_map(|v| serde_json::from_value::<Level>(v).ok())
            .filter(|l| super::valid_id(l.id()) && (l.envelope.game.is_empty() || l.envelope.game == game))
            .collect(),
    )
}

fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Why the server refused a call, in words for the player.
pub fn refusal(status: u16, body: &[u8], retry_after: Option<u64>) -> ApiError {
    let doc: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let text = |k: &str| {
        doc.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let banned = text("error") == Some("banned");
    let said = text("message").or(text("error")).filter(|_| !banned);
    let known = match (status, text("reason")) {
        (409, Some("version")) => Some(
            "the server already has this version of the level or a newer one; save it in the editor again to make a new version",
        ),
        (409, Some("taken")) => Some("another player has uploaded a level with this id"),
        (403, Some("removed")) => {
            Some("an admin removed this level from the server, so it can't be uploaded again")
        }
        _ => None,
    };
    let unpublished = match (status, text("reason"), text("addon")) {
        (400, Some("addon"), Some(addon)) => Some(format!(
            "{addon} {} isn't published in the registry; a level's addons have to be published first",
            text("version").unwrap_or_default()
        )),
        _ => None,
    };
    let message = match (banned, known, said) {
        _ if let Some(why) = unpublished => format!("{why} (HTTP {status})"),
        (true, _, _) => match text("reason") {
            Some(r) => format!("your account is banned: {r}"),
            None => "your account is banned".to_owned(),
        },
        (false, Some(known), _) => format!("{known} (HTTP {status})"),
        (false, None, Some(said)) => format!("{said} (HTTP {status})"),
        (false, None, None) => match status {
            401 => format!("your Discord sign-in has ended; sign in again (HTTP {status})"),
            403 => {
                format!("only the player who uploaded the level, or an admin, can do that (HTTP {status})")
            }
            404 => format!("the levels server doesn't have that level (HTTP {status})"),
            409 => format!("another player has uploaded a level with this id (HTTP {status})"),
            413 => format!("the level is bigger than the levels server takes (HTTP {status})"),
            429 => format!("too many calls to the levels server; try again shortly (HTTP {status})"),
            _ => format!("the levels server answered HTTP {status}"),
        },
    };
    ApiError {
        status,
        message,
        retry_after: doc.get("retry_after").and_then(Value::as_u64).or(retry_after),
        offline: false,
    }
}

/// The server's answer to a play.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Played {
    #[serde(default)]
    pub plays: u64,
    #[serde(default)]
    pub counted: bool,
}

/// The levels server at `base`, signed in with `token` when there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub base: String,
    pub token: Option<String>,
}

impl Client {
    pub fn new(base: impl Into<String>, token: Option<String>) -> Self {
        Self {
            base: base.into().trim_end_matches('/').to_owned(),
            token,
        }
    }

    /// The registry the launcher uses, with the Discord sign-in saved in the data folder `root`.
    pub fn here(root: &Path) -> Self {
        Self::new(crate::catalog::base_url(), sign_in::load(root).map(|s| s.token))
    }

    pub fn signed_in(&self) -> bool {
        self.token.is_some()
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn call(
        &self,
        method: &str,
        path: &str,
        token: bool,
        body: Option<(&str, &[u8])>,
        timeout: Duration,
        limit: u64,
    ) -> Result<Answer, ApiError> {
        let token = token.then_some(self.token.as_deref()).flatten();
        let answer = http::call(method, &self.url(path), token, body, timeout, limit + 1)
            .map_err(ApiError::network)?;
        if answer.body.len() as u64 > limit {
            return Err(ApiError::network(format!(
                "the answer to {method} {path} is over the {limit} bytes expected"
            )));
        }
        if !answer.ok() {
            return Err(refusal(answer.status, &answer.body, answer.retry_after));
        }
        Ok(answer)
    }

    fn signed(&self) -> Result<(), ApiError> {
        match self.token {
            Some(_) => Ok(()),
            None => Err(ApiError {
                status: 401,
                message: "sign in with Discord to upload or delete levels".into(),
                retry_after: None,
                offline: false,
            }),
        }
    }

    pub fn list_path(search: Option<&str>, sort: Option<Sort>) -> String {
        let mut path = format!("/v1/levels?game={}", swofty_addon::game::OVERCOOKED_2.id);
        if let Some(q) = search.map(str::trim).filter(|q| !q.is_empty()) {
            path.push_str(&format!("&q={}", percent(q)));
        }
        if let Some(sort) = sort {
            path.push_str(&format!("&sort={}", sort.param()));
        }
        path
    }

    /// The levels the server lists for Overcooked 2.
    pub fn list(&self, search: Option<&str>, sort: Option<Sort>) -> Result<Vec<Level>, ApiError> {
        let path = Self::list_path(search, sort);
        let answer = self.call("GET", &path, false, None, TIMEOUT, LIST_LIMIT)?;
        parse_list(&answer.body)
            .ok_or_else(|| ApiError::network(format!("the answer to GET {path} is not a list of levels")))
    }

    pub fn get(&self, id: &str) -> Result<Level, ApiError> {
        let path = format!("/v1/levels/{}", percent(id));
        let answer = self.call("GET", &path, false, None, TIMEOUT, ANSWER_LIMIT)?;
        serde_json::from_slice(&answer.body)
            .map_err(|e| ApiError::network(format!("the answer to GET {path} is not a level: {e}")))
    }

    /// The zip of `level`, checked against the size and SHA-256 the server lists. The server counts a download.
    pub fn download(&self, level: &Level) -> Result<Vec<u8>, ApiError> {
        let path = format!("/v1/levels/{}/download", percent(level.id()));
        let limit = if level.size > 0 {
            level.size.min(ZIP_LIMIT)
        } else {
            ZIP_LIMIT
        };
        let answer = self.call("GET", &path, false, None, TIMEOUT, limit)?;
        if !level.sha256.is_empty() {
            let sha = crate::game_folder::baseline::sha256_bytes(&answer.body);
            crate::catalog::verify_listed(LISTER, level.size, &level.sha256, answer.body.len() as u64, &sha)
                .map_err(|e| ApiError::network(e.to_string()))?;
        }
        Ok(answer.body)
    }

    /// Where the thumbnail of `level` is, changing with each version so a cache keeps the right one.
    pub fn thumbnail_url(&self, level: &Level) -> String {
        let stamp = level.sha256.get(..12).unwrap_or(&level.sha256);
        self.url(&format!(
            "/v1/levels/{}/thumbnail?v={}-{}",
            percent(level.id()),
            level.envelope.version,
            percent(stamp)
        ))
    }

    /// Uploads the level zip `zip` as the signed-in player. A level id they own already is replaced by it.
    pub fn upload(&self, zip: &[u8]) -> Result<Level, ApiError> {
        self.signed()?;
        let (content_type, body) = http::multipart(&[Field {
            name: "file",
            file_name: Some("level.zip"),
            content_type: "application/zip",
            data: zip,
        }]);
        let answer = self.call(
            "POST",
            "/v1/levels",
            true,
            Some((&content_type, &body)),
            UPLOAD_TIMEOUT,
            ANSWER_LIMIT,
        )?;
        serde_json::from_slice(&answer.body)
            .map_err(|e| ApiError::network(format!("the answer to the upload is not a level: {e}")))
    }

    pub fn delete(&self, id: &str) -> Result<(), ApiError> {
        self.signed()?;
        let path = format!("/v1/levels/{}", percent(id));
        self.call("DELETE", &path, true, None, TIMEOUT, ANSWER_LIMIT)
            .map(|_| ())
    }

    /// Counts a play of `id`.
    /// Counts a play of the level; the server leaves out a play from the same address within half an hour.
    pub fn played(&self, id: &str) -> Result<Played, ApiError> {
        let path = format!("/v1/levels/{}/played", percent(id));
        let body = self.call(
            "POST",
            &path,
            false,
            Some(("application/json", b"{}")),
            TIMEOUT,
            ANSWER_LIMIT,
        )?;
        Ok(serde_json::from_slice(&body.body).unwrap_or_default())
    }
}
