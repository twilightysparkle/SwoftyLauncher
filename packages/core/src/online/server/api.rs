//! The Time Trial boards server's side of the launcher: `POST /v1/tt/sessions` and `POST /v1/tt/laps`.

use std::fmt;
use std::io::Write;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ureq::RequestBuilder;
use ureq::typestate::WithoutBody;

use crate::online::server::http::{self, Field};
use crate::online::server::pool;

const CALL_TIMEOUT: Duration = Duration::from_secs(4);
/// A timing mark is only worth its stamp while it is fresh, so it does not wait long for an answer.
const TICK_TIMEOUT: Duration = Duration::from_secs(2);
const GAME_TIMEOUT: Duration = Duration::from_secs(5);
const BOARD_TIMEOUT: Duration = Duration::from_secs(15);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(60);
const REPLAY_TIMEOUT: Duration = Duration::from_secs(600);
const REPLAY_MAX: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: u16,
    pub message: String,
    pub retry_after: Option<u64>,
    /// This machine has no way to the server: its name did not resolve, or the connection was refused or had no
    /// route. A server that is slow or hangs up is not offline.
    pub offline: bool,
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

/// Whether `e` says there is no way to the server, for [`ApiError::offline`]. A failed name lookup has no error kind
/// of its own, so every failure counts but the ones of a connection that was made or that timed out.
pub(crate) fn no_way(e: &ureq::Error) -> bool {
    use std::io::ErrorKind;
    match e {
        ureq::Error::HostNotFound => true,
        ureq::Error::Io(e) => !matches!(
            e.kind(),
            ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::BrokenPipe
                | ErrorKind::UnexpectedEof
                | ErrorKind::TimedOut
                | ErrorKind::WouldBlock
                | ErrorKind::Interrupted
        ),
        _ => false,
    }
}

impl ApiError {
    pub fn network(message: impl Into<String>) -> Self {
        Self {
            status: 0,
            message: message.into(),
            retry_after: None,
            offline: false,
        }
    }

    pub fn from_body(status: u16, body: &str) -> Self {
        let doc: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let banned = doc.get("error").and_then(Value::as_str) == Some("banned");
        let said = doc
            .get("message")
            .and_then(Value::as_str)
            .filter(|m| !banned && !m.is_empty());
        let message = doc
            .get("error")
            .and_then(Value::as_str)
            .map(|e| said.unwrap_or(e))
            .map(|e| match (banned, doc.get("reason").and_then(Value::as_str)) {
                (true, Some(r)) if !r.is_empty() => format!("your account is banned from Time Trial: {r}"),
                (true, _) => "your account is banned from Time Trial".to_owned(),
                _ => e.to_owned(),
            })
            .unwrap_or_else(|| match status {
                401 => format!("your sign-in expired; sign in again (HTTP {status})"),
                413 => format!("the lap is too big for the server (HTTP {status})"),
                429 => format!("too many laps sent; try again shortly (HTTP {status})"),
                _ => format!("the Time Trial boards server refused the lap (HTTP {status})"),
            });
        Self {
            status,
            message,
            retry_after: doc.get("retry_after").and_then(Value::as_u64),
            offline: false,
        }
    }

    /// Whether the same lap can succeed later: the server was unreachable, busy, rate limiting, or the
    /// sign-in has to be renewed first.
    pub fn transient(&self) -> bool {
        matches!(self.status, 0 | 401 | 408 | 429) || self.status >= 500
    }

    pub fn signed_out(&self) -> bool {
        self.status == 401
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Meta {
    pub launcher: String,
    pub os: String,
    pub session: Option<String>,
    pub fingerprint: Value,
    /// What the session did about the integrity module, so a lap that comes in unsealed says why. Left out
    /// when unknown, as older launchers do.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub integrity: Value,
    /// The server's receipts for the lap's timing marks, so the server can time the lap itself. Left out when
    /// the lap has none: driven offline, or by a launcher or module without them.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub timing: Value,
}

impl Meta {
    pub fn new(session: Option<String>, fingerprint: Value) -> Self {
        Self {
            launcher: env!("CARGO_PKG_VERSION").to_owned(),
            os: if cfg!(windows) { "windows" } else { "linux" }.to_owned(),
            session,
            fingerprint,
            integrity: Value::Null,
            timing: Value::Null,
        }
    }

    pub fn with_integrity(self, integrity: Value) -> Self {
        Self { integrity, ..self }
    }

    pub fn with_timing(self, timing: Value) -> Self {
        Self { timing, ..self }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uploaded {
    pub id: String,
    pub status: String,
    #[serde(default)]
    pub rank: Option<u32>,
    #[serde(default)]
    pub best: Option<bool>,
    #[serde(default)]
    pub total: Option<u32>,
    #[serde(default)]
    pub previous_best_ms: Option<u64>,
    #[serde(default)]
    pub reasons: Vec<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Nonce {
    pub nonce: String,
    #[serde(default)]
    pub expires: u64,
    /// What the server asks the integrity module to prove about the game's image at each lap end, when it sends
    /// a challenge. Older servers don't.
    #[serde(default)]
    pub challenge: Option<Value>,
}

/// What the queue needs of the server, so the queue's logic can run against a fake.
pub trait Boards {
    fn upload(&self, lap: &[u8], meta: &Meta) -> Result<Uploaded, ApiError>;
}

/// The later notification kinds this launcher can show; the server leaves them out for one that doesn't say.
const NOTES_HEADER: &str = "X-Swofty-Notes";
const NOTES: &str = "copublish, groups";

#[derive(Clone)]
pub struct Api {
    server: String,
    token: String,
    upload_timeout: Duration,
}

impl fmt::Debug for Api {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Api")
            .field("server", &self.server)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
thread_local! {
    /// The server [`Api::new`] calls on this thread instead of the configured one, for tests of the code that
    /// makes its own [`Api`].
    pub(crate) static TEST_SERVER: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

impl Api {
    pub fn new(token: &str) -> Self {
        #[cfg(test)]
        if let Some(server) = TEST_SERVER.with(|s| s.borrow().clone()) {
            return Self::with_server(&server, token);
        }
        Self::with_server(&crate::catalog::base_url(), token)
    }

    pub fn with_server(server: &str, token: &str) -> Self {
        Self {
            server: server.trim().trim_end_matches('/').to_owned(),
            token: token.to_owned(),
            upload_timeout: UPLOAD_TIMEOUT,
        }
    }

    /// Give up on an upload after `limit`, for a caller that cannot wait.
    pub fn within(mut self, limit: Duration) -> Self {
        self.upload_timeout = limit.max(Duration::from_secs(1));
        self
    }

    pub fn server(&self) -> &str {
        &self.server
    }

    /// A nonce that ties the laps of one game session together.
    /// Ask for the session nonce. With `game_build`, the sha256 of the game's exe, the server can set the session a
    /// challenge for the integrity module; without it, or with something that is not such a hash, the request has
    /// no body, as older launchers send it.
    pub fn sessions(&self, game_build: Option<&str>) -> Result<Nonce, ApiError> {
        let body = game_build
            .filter(|b| b.len() == 64 && b.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')))
            .map(|b| {
                let doc = serde_json::json!({ "game_build": b });
                ("application/json".to_owned(), doc.to_string().into_bytes())
            });
        self.send("POST", "/v1/tt/sessions", body, CALL_TIMEOUT)
    }

    /// Send one timing mark of a Time Trial lap for the session `nonce`; the answer is the server's receipt.
    pub fn tick(&self, nonce: &str, mark: &Value) -> Result<String, ApiError> {
        #[derive(Deserialize)]
        struct Receipt {
            receipt: String,
        }
        let body = ("application/json".to_owned(), mark.to_string().into_bytes());
        let path = format!("/v1/tt/sessions/{nonce}/ticks");
        let answer: Receipt = self.send("POST", &path, Some(body), TICK_TIMEOUT)?;
        Ok(answer.receipt)
    }

    /// One in-game request of the bridge: `{status, body}` as the server built it for the game. The game asks four
    /// times in a row while it loads a track, so the ones known to only read share a connection.
    pub fn game_f1os(&self, request: &Value) -> Result<Value, ApiError> {
        let (path, body) = ("/v1/tt/game/f1os", request.to_string().into_bytes());
        let body = ("application/json", &body[..]);
        self.request("POST", path, &[], body, GAME_TIMEOUT, may_repeat(request))
    }

    /// What the server offers as the integrity module: its version, size, hash and signature. `timeout` is
    /// capped at the usual call timeout.
    pub fn integrity(&self, timeout: Duration) -> Result<Value, ApiError> {
        let bytes = self.get("/v1/tt/integrity", timeout.min(CALL_TIMEOUT), 64 * 1024)?;
        serde_json::from_slice(&bytes).map_err(|e| ApiError {
            status: 200,
            message: format!("the server's answer to GET /v1/tt/integrity is not valid: {e}"),
            retry_after: None,
            offline: false,
        })
    }

    /// Where the integrity module's bytes for `version` are, for [`Api::file`].
    pub fn integrity_file(version: &str) -> String {
        format!("/v1/tt/integrity/file?version={version}")
    }

    /// What the server offers of the modules `asked` for (`name`, `abi`) on `platform`: the ones this sign-in
    /// may download and, for the others, why not.
    pub fn modules(
        &self,
        platform: &str,
        asked: &[(&str, u32)],
        timeout: Duration,
    ) -> Result<Value, ApiError> {
        let mut path = format!("/v1/modules?platform={platform}");
        for (name, abi) in asked {
            path.push_str(&format!("&abi.{name}={abi}"));
        }
        let bytes = self.get(&path, timeout, 256 * 1024)?;
        serde_json::from_slice(&bytes).map_err(|e| ApiError {
            status: 200,
            message: format!("the server's answer to GET /v1/modules is not valid: {e}"),
            retry_after: None,
            offline: false,
        })
    }

    /// Where the bytes of one module version are, for [`Api::file`].
    pub fn module_file(name: &str, platform: &str, version: &str) -> String {
        format!("/v1/modules/file?name={name}&platform={platform}&version={version}")
    }

    /// The signed-in request for the file at `path`, for [`crate::online::modules::transfer`].
    pub(crate) fn file(&self, path: &str) -> Result<RequestBuilder<WithoutBody>, ApiError> {
        self.may_send()?;
        Ok(ureq::get(format!("{}{path}", self.server))
            .header("Authorization", &format!("Bearer {}", self.token)))
    }

    /// A lap's `.swlap` file.
    pub fn lap_file(&self, id: &str) -> Result<Vec<u8>, ApiError> {
        self.get(
            &format!("/v1/tt/laps/{id}/file"),
            UPLOAD_TIMEOUT,
            64 * 1024 * 1024,
        )
    }

    /// A lap's game replay file.
    pub fn game_replay(&self, id: &str) -> Result<Vec<u8>, ApiError> {
        self.get(
            &format!("/v1/tt/laps/{id}/game-replay"),
            REPLAY_TIMEOUT,
            REPLAY_MAX,
        )
    }

    /// Store `file` as the game replay of lap `id`, recorded with `setup` (a compact JSON object).
    pub fn put_game_replay(&self, id: &str, setup: &str, file: &[u8]) -> Result<(), ApiError> {
        self.request::<Value>(
            "PUT",
            &format!("/v1/tt/laps/{id}/game-replay"),
            &[("X-Swofty-Replay-Setup", setup)],
            ("application/octet-stream", file),
            REPLAY_TIMEOUT,
            false,
        )
        .map(|_| ())
    }

    /// A JSON document of the boards server, read with the sign-in.
    pub fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let bytes = self.get(path, BOARD_TIMEOUT, 8 * 1024 * 1024)?;
        serde_json::from_slice(&bytes).map_err(|e| ApiError {
            status: 200,
            message: format!("the server's answer to GET {path} is not valid: {e}"),
            retry_after: None,
            offline: false,
        })
    }

    /// A POST with a JSON body whose answer is read as JSON.
    pub fn post_value(&self, path: &str, body: &Value) -> Result<Value, ApiError> {
        let body = ("application/json".to_owned(), body.to_string().into_bytes());
        self.send("POST", path, Some(body), BOARD_TIMEOUT)
    }

    /// A call with any method and an optional JSON body whose answer is read as JSON (`{}` and an empty answer
    /// read as `null`), for the social API's PUT, PATCH and DELETE routes.
    pub fn call_json<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, ApiError> {
        let body = body.map(|b| ("application/json".to_owned(), b.to_string().into_bytes()));
        self.send(method, path, body, BOARD_TIMEOUT)
    }

    /// A GET read as JSON that may take up to `timeout`, for the social events long poll.
    pub fn get_json_within<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        timeout: Duration,
    ) -> Result<T, ApiError> {
        let bytes = self.get_over(pool::get_held, path, timeout, 8 * 1024 * 1024)?;
        serde_json::from_slice(&bytes).map_err(|e| ApiError {
            status: 200,
            message: format!("the server's answer to GET {path} is not valid: {e}"),
            retry_after: None,
            offline: false,
        })
    }

    /// A moderation call: a POST with a JSON body whose answer is ignored.
    pub fn post_json(&self, path: &str, body: &Value) -> Result<(), ApiError> {
        let body = ("application/json".to_owned(), body.to_string().into_bytes());
        self.send::<Value>("POST", path, Some(body), BOARD_TIMEOUT)
            .map(|_| ())
    }

    /// Refuses to send the session token over plain http to another machine.
    fn may_send(&self) -> Result<(), ApiError> {
        if http::bearer_allowed(&self.server) {
            return Ok(());
        }
        Err(ApiError::network(format!(
            "refusing to send the session token to {} over plain http; use https",
            self.server
        )))
    }

    fn get(&self, path: &str, timeout: Duration, limit: u64) -> Result<Vec<u8>, ApiError> {
        self.get_over(pool::get, path, timeout, limit)
    }

    /// [`Api::get`] over a connection from `open`.
    fn get_over(
        &self,
        open: fn(&str) -> RequestBuilder<WithoutBody>,
        path: &str,
        timeout: Duration,
        limit: u64,
    ) -> Result<Vec<u8>, ApiError> {
        self.may_send()?;
        let url = format!("{}{path}", self.server);
        let sent = open(&url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("User-Agent", "swofty-launcher")
            .header(NOTES_HEADER, NOTES)
            .config()
            .timeout_global(Some(timeout))
            .timeout_connect(Some(Duration::from_secs(10)))
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .call();
        let mut response = sent.map_err(|e| ApiError {
            offline: no_way(&e),
            ..ApiError::network(format!("couldn't reach {}: {e}", self.server))
        })?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let body = response
            .body_mut()
            .with_config()
            .limit(limit + 1)
            .read_to_vec()
            .map_err(|e| ApiError::network(format!("reading the answer to GET {path}: {e}")))?;
        if body.len() as u64 > limit {
            return Err(ApiError::network(format!(
                "the answer to GET {path} is longer than the {limit} bytes expected"
            )));
        }
        if !(200..300).contains(&status) {
            let mut e = ApiError::from_body(status, &String::from_utf8_lossy(&body));
            e.retry_after = e.retry_after.or(retry_after);
            return Err(e);
        }
        Ok(body)
    }

    fn send<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<(String, Vec<u8>)>,
        timeout: Duration,
    ) -> Result<T, ApiError> {
        let (content_type, bytes) = body.unwrap_or_else(|| ("application/json".into(), Vec::new()));
        self.request(method, path, &[], (&content_type, &bytes), timeout, false)
    }

    /// A call with any method and an optional JSON body whose answer comes back as sent, whatever its status, for
    /// the social routes whose refusals carry fields of their own: the status, the `Retry-After` seconds and the body.
    pub fn call_raw(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Option<u64>, String), ApiError> {
        let bytes = body.map(|b| b.to_string().into_bytes()).unwrap_or_default();
        self.exchange(
            method,
            path,
            &[],
            ("application/json", &bytes),
            BOARD_TIMEOUT,
            false,
        )
    }

    fn request<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: (&str, &[u8]),
        timeout: Duration,
        again: bool,
    ) -> Result<T, ApiError> {
        let (status, retry_after, text) = self.exchange(method, path, headers, body, timeout, again)?;
        if !(200..300).contains(&status) {
            let mut e = ApiError::from_body(status, &text);
            e.retry_after = e.retry_after.or(retry_after);
            return Err(e);
        }
        let text = if text.trim().is_empty() {
            "null"
        } else {
            text.as_str()
        };
        serde_json::from_str(text).map_err(|e| ApiError {
            status,
            message: format!("the server's answer to {method} {path} is not valid: {e}"),
            retry_after: None,
            offline: false,
        })
    }

    /// One call and its status, `Retry-After` seconds and answer. `body` is its content type and bytes. `again` says
    /// that the server may get the call twice, so a `POST` can go over a kept connection, see
    /// [`pool::post_that_reads`].
    fn exchange(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: (&str, &[u8]),
        timeout: Duration,
        again: bool,
    ) -> Result<(u16, Option<u64>, String), ApiError> {
        if !http::bearer_allowed(&self.server) {
            return Err(ApiError::network(format!(
                "refusing to send the session token to {} over plain http; use https",
                self.server
            )));
        }
        let (content_type, bytes) = body;
        let url = format!("{}{path}", self.server);
        let auth = format!("Bearer {}", self.token);
        fn dress<B>(
            mut request: ureq::RequestBuilder<B>,
            headers: &[(&str, &str)],
            timeout: Duration,
        ) -> ureq::RequestBuilder<B> {
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            request
                .config()
                .timeout_global(Some(timeout))
                .timeout_connect(Some(Duration::from_secs(10)))
                .max_redirects(0)
                .http_status_as_error(false)
                .build()
        }
        let mut all = vec![
            ("Authorization", auth.as_str()),
            ("User-Agent", "swofty-launcher"),
            (NOTES_HEADER, NOTES),
        ];
        all.extend_from_slice(headers);
        if method != "GET" {
            all.push(("Content-Type", content_type));
        }
        let sent = match method {
            "GET" => dress(pool::get(&url), &all, timeout).call(),
            "PUT" => dress(ureq::put(&url), &all, timeout).send(bytes),
            "PATCH" => dress(ureq::patch(&url), &all, timeout).send(bytes),
            "DELETE" => dress(ureq::delete(&url).force_send_body(), &all, timeout).send(bytes),
            "POST" if again => pool::post_that_reads(&url, bytes, |post| dress(post, &all, timeout)),
            _ => dress(ureq::post(&url), &all, timeout).send(bytes),
        };
        let mut response =
            sent.map_err(|e| ApiError::network(format!("couldn't reach {}: {e}", self.server)))?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|e| ApiError::network(format!("reading the answer to {method} {path}: {e}")))?;
        Ok((status, retry_after, text))
    }
}

impl Boards for Api {
    fn upload(&self, lap: &[u8], meta: &Meta) -> Result<Uploaded, ApiError> {
        let packed = gzip(lap).map_err(|e| ApiError::network(format!("compressing the lap: {e}")))?;
        let mut doc = serde_json::to_value(meta).expect("serialisable");
        doc["gzip"] = true.into();
        let meta = doc.to_string();
        let body = http::multipart(&[
            Field {
                name: "meta",
                file_name: None,
                content_type: "application/json",
                data: meta.as_bytes(),
            },
            Field {
                name: "lap",
                file_name: Some("lap.swlap.gz"),
                content_type: "application/octet-stream",
                data: &packed,
            },
        ]);
        self.send("POST", "/v1/tt/laps", Some(body), self.upload_timeout)
    }
}

/// Whether an in-game request is one the server may get twice: a lookup that only reads, or at most extends the
/// sign-in like any other call. One it doesn't know may not.
fn may_repeat(request: &Value) -> bool {
    matches!(
        request["method"].as_str(),
        Some("GetBinaryDataForUser" | "GetTTLeaderboard")
    )
}

fn gzip(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    enc.write_all(bytes)?;
    enc.finish()
}

#[cfg(test)]
pub(in crate::online) mod tests {
    use super::*;

    #[test]
    fn only_the_in_game_lookups_may_be_sent_twice() {
        let reads = |method: &str| may_repeat(&serde_json::json!({ "method": method }));
        assert!(reads("GetTTLeaderboard") && reads("GetBinaryDataForUser"));
        assert!(!reads("AddLeaderboardEntry") && !reads("GetSomethingNew"));
        assert!(!may_repeat(&serde_json::json!({})));
    }

    #[test]
    fn no_way_to_the_server_is_told_from_a_slow_one() {
        use std::io::{Error, ErrorKind};
        let io = |e: Error| no_way(&ureq::Error::Io(e));
        assert!(no_way(&ureq::Error::HostNotFound));
        assert!(io(Error::other("failed to lookup address information")));
        assert!(io(ErrorKind::ConnectionRefused.into()));
        assert!(io(ErrorKind::NetworkUnreachable.into()));
        assert!(!io(ErrorKind::ConnectionReset.into()));
        assert!(!io(ErrorKind::UnexpectedEof.into()));
        assert!(!no_way(&ureq::Error::Timeout(ureq::Timeout::Global)));
    }

    #[test]
    fn reads_the_servers_error() {
        let e = ApiError::from_body(429, r#"{"error":"slow down","retry_after":7}"#);
        assert_eq!((e.message.as_str(), e.retry_after), ("slow down", Some(7)));
        assert!(e.transient());
        let e = ApiError::from_body(400, "<html>");
        assert!(e.message.contains("HTTP 400"));
        assert!(!e.transient());
        assert!(ApiError::from_body(401, "").signed_out());
        assert!(ApiError::from_body(503, "").transient());
        assert!(ApiError::network("down").transient());
        assert!(!ApiError::from_body(413, "").transient());
    }

    #[test]
    fn answers_parse_with_missing_optionals() {
        let u: Uploaded = serde_json::from_str(r#"{"id":"x","status":"pending"}"#).unwrap();
        assert_eq!(u.rank, None);
        assert!(u.reasons.is_empty());
        let u: Uploaded = serde_json::from_str(
            r#"{"id":"x","status":"ranked","rank":12,"best":true,"reasons":["a"],"url":"https://t/lap/x"}"#,
        )
        .unwrap();
        assert_eq!((u.rank, u.best), (Some(12), Some(true)));
    }

    #[test]
    fn a_bad_answer_to_an_in_game_lookup_names_the_method_as_it_was_sent() {
        let (url, t) = serve("200 OK", "not json");
        let e = Api::with_server(&url, "tok")
            .game_f1os(&serde_json::json!({ "method": "GetTTLeaderboard" }))
            .unwrap_err();
        t.join().unwrap();
        assert!(e.message.contains("answer to POST /v1/tt/game/f1os is not valid"));
    }

    #[test]
    fn refuses_a_token_over_plain_http() {
        let e = Api::with_server("http://10.0.0.5:1", "t")
            .sessions(None)
            .unwrap_err();
        assert!(e.message.contains("plain http"));
        let e = Api::with_server("http://127.0.0.1:1", "t")
            .sessions(None)
            .unwrap_err();
        assert!(e.message.contains("couldn't reach"));
    }

    #[test]
    fn reads_writes_and_the_events_poll_say_which_notes_they_can_show() {
        let says = |call: fn(&Api)| {
            let (url, t) = serve("200 OK", "{}");
            call(&Api::with_server(&url, "tok"));
            let request = String::from_utf8_lossy(&t.join().unwrap()).to_ascii_lowercase();
            request.contains("\r\nx-swofty-notes: copublish, groups\r\n")
        };
        assert!(says(|api| {
            api.get_json::<Value>("/v1/social/me").unwrap();
        }));
        assert!(says(|api| {
            api.post_value("/v1/social/notifications/read", &Value::Null)
                .unwrap();
        }));
        assert!(says(|api| {
            api.get_json_within::<Value>("/v1/social/events?cursor=0", Duration::from_secs(5))
                .unwrap();
        }));
    }

    #[test]
    fn a_redirect_takes_the_note_kinds_to_no_other_host() {
        let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        other.set_nonblocking(true).unwrap();
        let moved = format!(
            "302 Found\r\nLocation: http://{}/v1/social/me",
            other.local_addr().unwrap()
        );
        type Call = fn(&Api, &str) -> Result<Value, ApiError>;
        let calls: [Call; 2] = [Api::get_json, |api, path| api.call_json("POST", path, None)];
        for call in calls {
            let (url, t) = serve(&moved, "");
            assert!(call(&Api::with_server(&url, "tok"), "/v1/social/me").is_err());
            t.join().unwrap();
        }
        assert!(other.accept().is_err(), "nothing followed");
    }

    #[test]
    fn a_lap_round_trips_through_gzip() {
        use std::io::Read;
        let packed = gzip(b"SWLAP lap bytes").unwrap();
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(&packed[..])
            .read_to_end(&mut out)
            .unwrap();
        assert_eq!(out, b"SWLAP lap bytes");
    }

    pub(in crate::online) fn serve(
        status: &str,
        body: &'static str,
    ) -> (String, std::thread::JoinHandle<Vec<u8>>) {
        use std::io::Read;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let status = status.to_owned();
        let t = std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = c.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got);
                if let Some(h) = text.find("\r\n\r\n") {
                    let len = text[..h]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if got.len() >= h + 4 + len {
                        break;
                    }
                }
            }
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            c.write_all(reply.as_bytes()).unwrap();
            got
        });
        (url, t)
    }

    #[test]
    fn uploads_a_lap_as_multipart_with_the_bearer_token() {
        let (url, t) = serve("200 OK", r#"{"id":"l1","status":"ranked","rank":4,"best":true}"#);
        let meta = Meta::new(Some("n0nce".into()), serde_json::json!({"digest": "d"}));
        let got = Api::with_server(&url, "tok")
            .upload(b"SWLAP-bytes", &meta)
            .unwrap();
        assert_eq!((got.id.as_str(), got.rank), ("l1", Some(4)));
        let request = String::from_utf8_lossy(&t.join().unwrap()).into_owned();
        assert!(request.starts_with("POST /v1/tt/laps HTTP/1.1"));
        assert!(request.to_ascii_lowercase().contains("authorization: bearer tok"));
        assert!(request.contains("name=\"meta\""));
        assert!(request.contains(r#""gzip":true"#));
        assert!(request.contains(r#""session":"n0nce""#));
        assert!(request.contains("name=\"lap\"; filename="));
    }

    #[test]
    fn puts_a_game_replay_with_its_setup_header() {
        let (url, t) = serve("200 OK", r#"{"size":9}"#);
        Api::with_server(&url, "tok")
            .put_game_replay("2949b7d7eaf78422", r#"{"lap_ms":5}"#, b"FRR bytes")
            .unwrap();
        let request = String::from_utf8_lossy(&t.join().unwrap()).into_owned();
        assert!(request.starts_with("PUT /v1/tt/laps/2949b7d7eaf78422/game-replay HTTP/1.1"));
        let lower = request.to_ascii_lowercase();
        assert!(lower.contains("authorization: bearer tok"));
        assert!(lower.contains("content-type: application/octet-stream"));
        assert!(lower.contains(r#"x-swofty-replay-setup: {"lap_ms":5}"#));
        assert!(request.ends_with("FRR bytes"));
        let (url, t) = serve("413 Payload Too Large", "");
        let e = Api::with_server(&url, "tok")
            .put_game_replay("2949b7d7eaf78422", "{}", b"x")
            .unwrap_err();
        assert!(e.status == 413 && !e.transient());
        t.join().unwrap();
    }

    #[test]
    fn a_session_request_names_the_game_build_and_an_unknown_build_sends_none() {
        let build = "0123456789abcdef".repeat(4);
        let (url, t) = serve("200 OK", r#"{"nonce":"n1","expires":9}"#);
        let n = Api::with_server(&url, "tok").sessions(Some(&build)).unwrap();
        assert_eq!(n.nonce, "n1");
        let req = String::from_utf8(t.join().unwrap()).unwrap();
        let body = &req[req.find("\r\n\r\n").unwrap() + 4..];
        assert_eq!(
            serde_json::from_str::<Value>(body).unwrap(),
            serde_json::json!({ "game_build": build })
        );
        assert!(
            req.to_ascii_lowercase()
                .contains("content-type: application/json")
        );
        let upper = "AB".repeat(32);
        for odd in [None, Some("exe-1234"), Some(upper.as_str())] {
            let (url, t) = serve("200 OK", r#"{"nonce":"n2"}"#);
            Api::with_server(&url, "tok").sessions(odd).unwrap();
            let req = String::from_utf8(t.join().unwrap()).unwrap();
            assert!(req.ends_with("\r\n\r\n"), "{odd:?}: {req}");
        }
    }

    #[test]
    fn asks_for_a_session_nonce_and_reads_a_refusal() {
        let (url, t) = serve("200 OK", r#"{"nonce":"abcd","expires":99}"#);
        let n = Api::with_server(&url, "tok").sessions(None).unwrap();
        assert_eq!((n.nonce.as_str(), n.expires), ("abcd", 99));
        t.join().unwrap();
        let (url, t) = serve("429 Too Many Requests", r#"{"error":"slow down"}"#);
        let e = Api::with_server(&url, "tok")
            .upload(b"x", &Meta::new(None, Value::Null))
            .unwrap_err();
        assert_eq!(
            (e.status, e.message.as_str(), e.transient()),
            (429, "slow down", true)
        );
        t.join().unwrap();
    }
}
