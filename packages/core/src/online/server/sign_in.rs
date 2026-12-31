//! Launcher side of the Discord sign-in.
//!
//! The server (`/v1/auth/launcher/*`) runs the OAuth code exchange; the launcher
//! only opens the browser and catches the redirect back to a loopback port. The
//! GPUI layer supplies the browser-open (`cx.open_url`) and runs [`sign_in`] off
//! the UI thread; everything here is plain blocking I/O.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const WAIT: Duration = Duration::from_secs(180);
const BANNED_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Not signed in</title>\
<body style=\"font:16px system-ui;display:grid;place-items:center;height:100vh;margin:0;\
background:#0b0b0d;color:#eee\"><div>This account is banned. Swofty Launcher shows the reason. You can close this tab.</div>";
const DONE_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Signed in</title>\
<body style=\"font:16px system-ui;display:grid;place-items:center;height:100vh;margin:0;\
background:#0b0b0d;color:#eee\"><div>Signed in to Swofty Launcher. You can close this tab.</div>";

/// Why the server refuses an account, as the moderator wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Ban {
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub by: Option<String>,
    #[serde(default)]
    pub at: Option<u64>,
    #[serde(default)]
    pub until: Ends,
}

/// When a ban or a mute ends, as the server said: at a time, never, or not said at all by an older server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ends {
    #[default]
    Unsaid,
    Never,
    /// Unix seconds.
    At(i64),
}

impl Ends {
    /// Reads the `until` of a sign-in redirect: a number is the end, anything else sent means never.
    fn from_query(value: Option<String>) -> Self {
        match value {
            None => Self::Unsaid,
            Some(v) => v.parse::<f64>().map_or(Self::Never, |at| Self::At(at as i64)),
        }
    }

    /// Whether the end has come by `now` (unix seconds).
    pub fn passed(self, now: i64) -> bool {
        matches!(self, Self::At(at) if at <= now)
    }
}

impl<'de> Deserialize<'de> for Ends {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Option::<f64>::deserialize(d)?.map_or(Self::Never, |at| Self::At(at as i64)))
    }
}

/// Why a sign-in did not give a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInError {
    Banned(Ban),
    RateLimited { message: String, retry_after: u64 },
    Failed(String),
}

impl std::fmt::Display for SignInError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Banned(b) => write!(f, "this account is banned: {}", b.reason),
            Self::RateLimited { message, retry_after } => {
                if message.is_empty() {
                    write!(f, "too many attempts; try again in {retry_after}s")
                } else {
                    f.write_str(message)
                }
            }
            Self::Failed(e) => f.write_str(e),
        }
    }
}

impl From<String> for SignInError {
    fn from(e: String) -> Self {
        Self::Failed(e)
    }
}

impl From<&str> for SignInError {
    fn from(e: &str) -> Self {
        Self::Failed(e.to_owned())
    }
}

/// What the server says of a stored session.
#[derive(Clone, Debug)]
pub enum Refreshed {
    Session(Session),
    Gone,
    Banned(Ban),
}

/// A persisted sign-in. `allowed` is whether the server cleared this user for
/// multiplayer (beta-tester role), and `coop` whether it cleared them for co-op
/// rooms; both are re-checked on each launch via [`refresh`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub token: String,
    /// Account id from the server (Discord user id for Discord sign-ins, or server id for email accounts).
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub allowed: bool,
    /// False from a server that doesn't say, and in a sign-in saved before it did.
    #[serde(default)]
    pub coop: bool,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub admin: bool,
    /// The address of an email account; Discord sign-ins have none.
    #[serde(default)]
    pub email: Option<String>,
    /// Which games the server cleared this account for multiplayer, by game id (`f1_25`, `f1_manager_24`). None
    /// from a server before it said, and in a sign-in saved before it did.
    #[serde(default)]
    pub allowed_games: Option<BTreeMap<String, bool>>,
}

impl Session {
    /// Whether the server cleared this account for multiplayer in `game`, or None when it didn't say.
    pub fn allowed_in(&self, game: &str) -> Option<bool> {
        self.allowed_games.as_ref()?.get(game).copied()
    }

    /// Whether this is an email account, whose picture the player sets in the launcher.
    pub fn is_email(&self) -> bool {
        self.email.is_some()
    }
}

/// The CDN link for a user's avatar, from the server's `avatar` value: a full link, or a Discord avatar hash.
pub fn avatar_link(id: Option<&str>, avatar: Option<&str>) -> Option<String> {
    let avatar = avatar.filter(|a| !a.is_empty())?;
    if avatar.starts_with("https://") || avatar.starts_with("http://127.0.0.1:") {
        return Some(avatar.to_owned());
    }
    let id = id.filter(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_digit()))?;
    let hash_ok = avatar.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    hash_ok.then(|| format!("https://cdn.discordapp.com/avatars/{id}/{avatar}.png?size=128"))
}

fn base_url() -> String {
    std::env::var(crate::catalog::URL_ENV)
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| crate::catalog::DEFAULT_URL.to_owned())
        .trim_end_matches('/')
        .to_owned()
}

fn session_path(data_dir: &Path) -> PathBuf {
    data_dir.join("multiplayer").join("session.json")
}

/// Load the saved session, if any.
pub fn load(data_dir: &Path) -> Option<Session> {
    let path = session_path(data_dir);
    // A file scanner can briefly hold the session exclusively during an update restart.
    for attempt in 0..=4 {
        match std::fs::read_to_string(&path) {
            Ok(text) => return serde_json::from_str(&text).ok(),
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) && attempt < 4 => {
                std::thread::sleep(Duration::from_millis(10 << attempt));
            }
            Err(_) => return None,
        }
    }
    None
}

// Serialize only the local check and write. A server reply may arrive after
// sign-out or after a different account has signed in.
static SESSION_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn save(data_dir: &Path, session: &Session) -> crate::Result<()> {
    let _guard = SESSION_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    crate::write_json_shared(&session_path(data_dir), session)
}

fn update_current(data_dir: &Path, session: &Session) {
    let _guard = SESSION_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if load(data_dir).is_some_and(|saved| saved.token == session.token) {
        let _ = crate::write_json_shared(&session_path(data_dir), session);
    }
}

/// Clear the matching local sign-in before scheduling the server logout.
pub fn forget_local(data_dir: &Path, session: &Session) {
    let _guard = SESSION_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if load(data_dir).is_some_and(|saved| saved.token == session.token) {
        let _ = std::fs::remove_file(session_path(data_dir));
    }
}

fn query_pairs(request_line: &str) -> Vec<(String, String)> {
    let path = request_line.split_whitespace().nth(1).unwrap_or("");
    let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (k.to_owned(), urldecode(v)))
        .collect()
}

fn urldecode(s: &str) -> String {
    let raw = s.replace('+', " ");
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%' && i + 2 < bytes.len())
            .then(|| u8::from_str_radix(&raw[i + 1..i + 3], 16).ok())
            .flatten();
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Run the full sign-in: open the browser at the server's start URL and wait for
/// the loopback redirect, then persist and return the session. `open` is called
/// with the URL to open; it must not block (e.g. hand it to `cx.open_url`).
/// A loopback waiting for the sign-in redirect. [`begin`] returns it together
/// with the URL to open in the browser; [`Pending::wait`] blocks for the result,
/// so the browser-open can happen on the UI thread and the wait on a worker.
pub struct Pending {
    listener: TcpListener,
    nonce: String,
}

/// Open a loopback port and build the URL the browser should visit. Call this on
/// the UI thread, open the returned URL, then run [`Pending::wait`] off-thread.
pub fn begin() -> Result<(Pending, String), String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("couldn't open a local port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("couldn't read the local port: {e}"))?
        .port();
    listener.set_nonblocking(true).map_err(|e| format!("{e}"))?;
    let nonce = {
        let mut raw = [0u8; 18];
        getrandom(&mut raw);
        base64url(&raw)
    };
    let url = format!("{}/v1/auth/launcher/start?port={port}&nonce={nonce}", base_url());
    Ok((Pending { listener, nonce }, url))
}

/// Run the whole flow on one thread: open a port, hand the URL to `open`, and
/// block for the result. Convenient for the CLI; the GPUI layer uses
/// [`begin`] + [`Pending::wait`] instead.
pub fn sign_in(data_dir: &Path, open: impl FnOnce(&str)) -> Result<Session, String> {
    let (pending, url) = begin()?;
    open(&url);
    pending.wait(data_dir).map_err(|e| e.to_string())
}

impl Pending {
    /// Block until the browser hits the loopback with a matching nonce, persist
    /// the session, and return it.
    pub fn wait(self, data_dir: &Path) -> Result<Session, SignInError> {
        let Pending { listener, nonce } = self;
        let deadline = Instant::now() + WAIT;
        loop {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..n]);
                    let first = request.lines().next().unwrap_or("");
                    let pairs = query_pairs(first);
                    let get = |k: &str| pairs.iter().find(|(p, _)| p == k).map(|(_, v)| v.clone());

                    let ok = get("nonce").as_deref() == Some(nonce.as_str());
                    let banned = ok && get("error").as_deref() == Some("banned");
                    let body = if banned {
                        BANNED_PAGE
                    } else if ok {
                        DONE_PAGE
                    } else {
                        "sign-in could not be verified"
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.flush();
                    let _ = stream.shutdown(Shutdown::Both);

                    if !ok {
                        continue;
                    }
                    if banned {
                        return Err(SignInError::Banned(Ban {
                            reason: get("reason").unwrap_or_default(),
                            by: get("by").filter(|v| !v.is_empty()),
                            at: get("at").and_then(|v| v.parse().ok()),
                            until: Ends::from_query(get("until")),
                        }));
                    }
                    let token = get("token").ok_or("the server sent no session token")?;
                    let id = get("id").filter(|v| !v.is_empty());
                    let session = Session {
                        token,
                        id: id.clone(),
                        name: get("name").unwrap_or_else(|| "Player".into()),
                        allowed: get("allowed").as_deref() == Some("1"),
                        coop: false,
                        avatar: avatar_link(id.as_deref(), get("avatar").as_deref()),
                        admin: false,
                        email: None,
                        allowed_games: None,
                    };
                    let _ = save(data_dir, &session);
                    return Ok(session);
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err("sign-in timed out; try again".into());
                    }
                    std::thread::sleep(Duration::from_millis(120));
                }
                Err(e) => return Err(format!("sign-in failed: {e}").into()),
            }
        }
    }
}

/// Re-check the current session against the server (user still valid, still
/// cleared for multiplayer). Returns the refreshed session, or `None` once the
/// server says the session is gone (401), in which case it's forgotten. When
/// the server can't be reached, answers with another error, or can't tell
/// whether the user has the role, the session stays as it was.
pub fn refresh(data_dir: &Path, session: &Session) -> Option<Session> {
    refresh_at(&base_url(), data_dir, session)
}

/// [`refresh`], telling a ban apart from a plain end of the session.
pub fn refresh_checked(data_dir: &Path, session: &Session) -> Refreshed {
    check_at(&base_url(), data_dir, session)
}

fn refresh_at(base: &str, data_dir: &Path, session: &Session) -> Option<Session> {
    match check_at(base, data_dir, session) {
        Refreshed::Session(s) => Some(s),
        Refreshed::Gone | Refreshed::Banned(_) => None,
    }
}

fn check_at(base: &str, data_dir: &Path, session: &Session) -> Refreshed {
    let url = format!("{base}/v1/auth/launcher/me");
    let response = super::pool::get(&url)
        .header("Authorization", &format!("Bearer {}", session.token))
        .header("User-Agent", "swofty-launcher")
        .config()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .call();
    let Ok(mut response) = response else {
        return Refreshed::Session(session.clone());
    };
    match response.status().as_u16() {
        200 => {}
        401 => {
            forget_local(data_dir, session);
            return Refreshed::Gone;
        }
        403 => {
            let ban = response
                .body_mut()
                .read_to_string()
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .filter(|d| d.get("error").and_then(serde_json::Value::as_str) == Some("banned"))
                .and_then(|d| serde_json::from_value::<Ban>(d).ok());
            return match ban {
                Some(ban) => {
                    forget_local(data_dir, session);
                    Refreshed::Banned(ban)
                }
                None => Refreshed::Session(session.clone()),
            };
        }
        _ => return Refreshed::Session(session.clone()),
    }
    let body = response
        .body_mut()
        .read_to_string()
        .ok()
        .and_then(|text| serde_json::from_str::<MeResponse>(&text).ok());
    let Some(body) = body else {
        return Refreshed::Session(session.clone());
    };
    let id = body
        .user
        .id
        .as_deref()
        .filter(|v| !v.is_empty())
        .map(str::to_owned);
    let fresh = Session {
        token: session.token.clone(),
        id: id.clone().or_else(|| session.id.clone()),
        name: body.user.name,
        allowed: match body.multiplayer_known {
            Some(false) => session.allowed,
            _ => body.multiplayer_allowed,
        },
        coop: match body.multiplayer_known {
            Some(false) => session.coop,
            _ => body.coop_allowed,
        },
        avatar: match body.user.email {
            Some(_) => avatar_link(id.as_deref(), body.user.avatar.as_deref()),
            None => {
                avatar_link(id.as_deref(), body.user.avatar.as_deref()).or_else(|| session.avatar.clone())
            }
        },
        admin: body.admin,
        email: body.user.email.or_else(|| session.email.clone()),
        allowed_games: match body.multiplayer_known {
            Some(false) => session.allowed_games.clone(),
            _ => body.multiplayer_allowed_games,
        },
    };
    update_current(data_dir, &fresh);
    Refreshed::Session(fresh)
}

/// Sign in with an email address and password, persisting and returning the session.
pub fn sign_in_with_email(data_dir: &Path, email: &str, password: &str) -> Result<Session, SignInError> {
    sign_in_with_email_at(&base_url(), data_dir, email, password)
}

/// Create an email account and sign in, persisting and returning the session.
pub fn register_with_email(
    data_dir: &Path,
    email: &str,
    password: &str,
    name: &str,
) -> Result<Session, SignInError> {
    register_with_email_at(&base_url(), data_dir, email, password, name)
}

fn sign_in_with_email_at(
    base: &str,
    data_dir: &Path,
    email: &str,
    password: &str,
) -> Result<Session, SignInError> {
    let url = format!("{base}/v1/auth/launcher/email/login");
    let payload = serde_json::json!({
        "email": email,
        "password": password,
    });
    email_auth_at(&url, data_dir, &payload)
}

fn register_with_email_at(
    base: &str,
    data_dir: &Path,
    email: &str,
    password: &str,
    name: &str,
) -> Result<Session, SignInError> {
    let url = format!("{base}/v1/auth/launcher/email/register");
    let payload = serde_json::json!({
        "email": email,
        "password": password,
        "name": name,
    });
    email_auth_at(&url, data_dir, &payload)
}

fn email_auth_at(url: &str, data_dir: &Path, payload: &serde_json::Value) -> Result<Session, SignInError> {
    let body = serde_json::to_vec(payload)
        .map_err(|e| SignInError::Failed(format!("failed to encode request: {e}")))?;
    let mut response = ureq::post(url)
        .header("User-Agent", "swofty-launcher")
        .header("Content-Type", "application/json")
        .config()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .send(body.as_slice())
        .map_err(|e| SignInError::Failed(format!("couldn't reach the server: {e}")))?;

    let status = response.status().as_u16();
    let header_retry = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    let text = response.body_mut().read_to_string().unwrap_or_default();

    match status {
        200 => {
            let parsed: EmailAuthResponse = serde_json::from_str(&text)
                .map_err(|_| SignInError::Failed("the server sent an unreadable response".into()))?;
            if parsed.token.is_empty() {
                return Err(SignInError::Failed("the server sent no session token".into()));
            }
            let typed = payload
                .get("email")
                .and_then(serde_json::Value::as_str)
                .map(|e| e.trim().to_lowercase());
            let id = parsed
                .user
                .id
                .as_deref()
                .filter(|v| !v.is_empty())
                .map(str::to_owned);
            let session = Session {
                token: parsed.token,
                id: id.clone(),
                name: parsed.user.name,
                allowed: parsed.multiplayer_allowed,
                coop: parsed.coop_allowed,
                avatar: avatar_link(id.as_deref(), parsed.user.avatar.as_deref()),
                admin: parsed.admin,
                email: parsed.user.email.or(typed),
                allowed_games: parsed.multiplayer_allowed_games,
            };
            let _ = save(data_dir, &session);
            Ok(session)
        }
        403 => {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                if val.get("error").and_then(serde_json::Value::as_str) == Some("banned")
                    && let Ok(ban) = serde_json::from_value::<Ban>(val.clone())
                {
                    return Err(SignInError::Banned(ban));
                }
                if let Some(msg) = val
                    .get("error")
                    .and_then(serde_json::Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    return Err(SignInError::Failed(msg.to_owned()));
                }
            }
            Err(SignInError::Failed("access denied".into()))
        }
        429 => {
            let val = serde_json::from_str::<serde_json::Value>(&text).ok();
            let retry_after = val
                .as_ref()
                .and_then(|v| v.get("retry_after").and_then(serde_json::Value::as_u64))
                .or(header_retry)
                .unwrap_or(60);
            let message = val
                .as_ref()
                .and_then(|v| v.get("error").and_then(serde_json::Value::as_str))
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Too many attempts. Try again in {retry_after}s."));
            Err(SignInError::RateLimited { message, retry_after })
        }
        _ => {
            let msg = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| {
                    v.get("error")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| match status {
                    401 => "Invalid email or password.".into(),
                    409 => "An account with that email already exists.".into(),
                    _ => format!("Sign-in failed (HTTP {status})."),
                });
            Err(SignInError::Failed(msg))
        }
    }
}

/// Set the picture of an email account, or remove it with `None`, and persist the session with its new link.
pub fn set_avatar(data_dir: &Path, session: &Session, picture: Option<&[u8]>) -> Result<Session, String> {
    set_avatar_at(&base_url(), data_dir, session, picture)
}

fn set_avatar_at(
    base: &str,
    data_dir: &Path,
    session: &Session,
    picture: Option<&[u8]>,
) -> Result<Session, String> {
    let url = format!("{base}/v1/auth/launcher/avatar");
    let auth = format!("Bearer {}", session.token);
    let sent = match picture {
        Some(bytes) => ureq::put(&url)
            .header("Authorization", &auth)
            .header("User-Agent", "swofty-launcher")
            .header("Content-Type", "application/octet-stream")
            .config()
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .build()
            .send(bytes),
        None => ureq::delete(&url)
            .header("Authorization", &auth)
            .header("User-Agent", "swofty-launcher")
            .config()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build()
            .call(),
    };
    let mut response = sent.map_err(|e| format!("couldn't reach the server: {e}"))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    let body = serde_json::from_str::<serde_json::Value>(&text).ok();
    if status != 200 {
        let said = body
            .as_ref()
            .and_then(|v| v.get("error"))
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty() && *s != "banned")
            .map(str::to_owned);
        return Err(said.unwrap_or_else(|| match status {
            401 => "You're signed out. Sign in again.".into(),
            403 => "The server refused the picture.".into(),
            _ => format!("The server answered HTTP {status}."),
        }));
    }
    let avatar = body
        .as_ref()
        .and_then(|v| v.get("avatar"))
        .and_then(serde_json::Value::as_str)
        .and_then(|a| avatar_link(None, Some(a)));
    if picture.is_some() && avatar.is_none() {
        return Err("the server sent no picture link".into());
    }
    let fresh = Session {
        avatar,
        ..session.clone()
    };
    update_current(data_dir, &fresh);
    Ok(fresh)
}

/// End the session on the server and locally.
pub fn sign_out(data_dir: &Path, session: &Session) {
    forget_local(data_dir, session);
    end_on_server(session);
}

/// End the session on the server only, for one a newer sign-in already replaced on disk.
pub fn end_on_server(session: &Session) {
    let url = format!("{}/v1/auth/launcher/logout", base_url());
    let _ = ureq::post(&url)
        .header("Authorization", &format!("Bearer {}", session.token))
        .config()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .send_empty();
}

#[derive(Deserialize)]
struct EmailAuthResponse {
    token: String,
    user: MeUser,
    #[serde(default)]
    multiplayer_allowed: bool,
    #[serde(default)]
    coop_allowed: bool,
    #[serde(default)]
    admin: bool,
    #[serde(default)]
    multiplayer_allowed_games: Option<BTreeMap<String, bool>>,
}

#[derive(Deserialize)]
struct MeResponse {
    user: MeUser,
    multiplayer_allowed: bool,
    /// Servers before this field leave it out, which reads as no access.
    #[serde(default)]
    coop_allowed: bool,
    #[serde(default)]
    admin: bool,
    /// Whether the server could look up the role; servers before this field
    /// always could.
    #[serde(default)]
    multiplayer_known: Option<bool>,
    /// Multiplayer access by game; servers before this field leave it out.
    #[serde(default)]
    multiplayer_allowed_games: Option<BTreeMap<String, bool>>,
}

#[derive(Deserialize)]
struct MeUser {
    #[serde(default)]
    id: Option<String>,
    name: String,
    #[serde(default)]
    avatar: Option<String>,
    #[serde(default)]
    email: Option<String>,
}

fn base64url(bytes: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..chunk.len() + 1 {
            out.push(SET[((n >> (18 - 6 * i)) & 0x3f) as usize] as char);
        }
    }
    out
}

pub(crate) fn getrandom(buf: &mut [u8]) {
    // Enough entropy for a one-shot loopback login nonce without adding a dependency:
    // RandomState is randomly seeded, mixed with the clock and a counter.
    use std::hash::{BuildHasher, Hasher, RandomState};
    let state = RandomState::new();
    let mut i = 0usize;
    let mut counter = 0u64;
    while i < buf.len() {
        let mut h = state.build_hasher();
        h.write_u64(counter);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        h.write_u128(now);
        for byte in h.finish().to_le_bytes() {
            if i < buf.len() {
                buf[i] = byte;
                i += 1;
            }
        }
        counter += 1;
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    fn serve(status: &str, body: &str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.flush();
                let _ = stream.shutdown(std::net::Shutdown::Write);
                while let Ok(n) = stream.read(&mut request) {
                    if n == 0 {
                        break;
                    }
                }
            }
        });
        format!("http://{addr}")
    }

    fn me(allowed: bool, known: Option<bool>) -> String {
        let known = known.map_or(String::new(), |k| format!(r#","multiplayer_known":{k}"#));
        format!(
            r#"{{"user":{{"id":"1","name":"xsoul","avatar":null}},"multiplayer_allowed":{allowed}{known}}}"#
        )
    }

    #[test]
    fn an_avatar_hash_becomes_a_discord_cdn_link() {
        assert_eq!(
            avatar_link(Some("123"), Some("abc_9")).as_deref(),
            Some("https://cdn.discordapp.com/avatars/123/abc_9.png?size=128")
        );
        assert_eq!(avatar_link(Some("123"), None), None);
        assert_eq!(avatar_link(None, Some("abc")), None);
        assert_eq!(avatar_link(Some("1/../2"), Some("abc")), None);
        assert_eq!(avatar_link(Some("1"), Some("a/b")), None);
        assert_eq!(
            avatar_link(None, Some("https://cdn.discordapp.com/a.png")).as_deref(),
            Some("https://cdn.discordapp.com/a.png")
        );
    }

    #[test]
    fn a_banned_callback_gives_the_reason_and_no_session() {
        let dir = std::env::temp_dir().join(format!("swofty-mpauth-ban-{}", std::process::id()));
        let (pending, _) = begin().unwrap();
        let port = pending.listener.local_addr().unwrap().port();
        let nonce = pending.nonce.clone();
        let client = std::thread::spawn(move || {
            let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            let line = format!(
                "GET /done?error=banned&reason=cheating%20on%20boards&by=mod&at=5&nonce={nonce} HTTP/1.1\r\n\r\n"
            );
            c.write_all(line.as_bytes()).unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).ok();
        });
        let got = pending.wait(&dir);
        client.join().unwrap();
        assert_eq!(
            got.unwrap_err(),
            SignInError::Banned(Ban {
                reason: "cheating on boards".into(),
                by: Some("mod".into()),
                at: Some(5),
                until: Ends::Unsaid,
            })
        );
        assert!(load(&dir).is_none());
    }

    #[test]
    fn late_account_replies_cannot_restore_or_replace_a_sign_in() {
        let dir = std::env::temp_dir().join(format!("swofty-late-account-{}", std::process::id()));
        let old = email_session();
        save(&dir, &old).unwrap();
        forget_local(&dir, &old);
        assert!(load(&dir).is_none());

        refresh_at(&serve("200 OK", &me(false, None)), &dir, &old).unwrap();
        set_avatar_at(&serve("200 OK", r#"{"avatar":null}"#), &dir, &old, None).unwrap();
        assert!(load(&dir).is_none());

        let new = Session {
            token: "new".into(),
            ..old.clone()
        };
        save(&dir, &new).unwrap();
        refresh_at(&serve("200 OK", &me(false, None)), &dir, &old).unwrap();
        assert_eq!(load(&dir).unwrap().token, new.token);
        assert!(refresh_at(&serve("401 Unauthorized", ""), &dir, &old).is_none());
        assert_eq!(load(&dir).unwrap().token, new.token);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_a_401_ends_the_session_and_an_unknown_role_keeps_the_last_answer() {
        let dir = std::env::temp_dir().join(format!("swofty-mpauth-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let session = Session {
            token: "t".into(),
            id: None,
            name: "xsoul".into(),
            allowed: true,
            coop: false,
            avatar: None,
            admin: false,
            email: None,
            allowed_games: None,
        };
        save(&dir, &session).unwrap();
        let closed = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", listener.local_addr().unwrap())
        };

        assert!(refresh_at(&closed, &dir, &session).unwrap().allowed);
        assert!(
            refresh_at(&serve("500 Internal Server Error", ""), &dir, &session)
                .unwrap()
                .allowed
        );
        assert!(
            refresh_at(&serve("429 Too Many Requests", ""), &dir, &session)
                .unwrap()
                .allowed
        );
        assert!(
            refresh_at(&serve("200 OK", "not json"), &dir, &session)
                .unwrap()
                .allowed
        );
        assert!(
            refresh_at(&serve("200 OK", &me(false, Some(false))), &dir, &session)
                .unwrap()
                .allowed
        );
        assert!(load(&dir).is_some());

        assert!(
            refresh_at(&serve("200 OK", &me(true, None)), &dir, &session)
                .unwrap()
                .allowed
        );
        let denied = refresh_at(&serve("200 OK", &me(false, Some(true))), &dir, &session).unwrap();
        assert!(!denied.allowed);
        assert!(!load(&dir).unwrap().allowed);

        assert!(refresh_at(&serve("401 Unauthorized", "not signed in"), &dir, &session).is_none());
        assert!(load(&dir).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn co_op_access_comes_from_the_server_and_a_server_that_does_not_say_gives_none() {
        let dir = std::env::temp_dir().join(format!("swofty-mpauth-coop-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let saved_before: Session =
            serde_json::from_str(r#"{"token":"t","name":"xsoul","allowed":true}"#).unwrap();
        assert!(!saved_before.coop, "a sign-in saved before the server said");
        save(&dir, &saved_before).unwrap();

        let with = |extra: &str| {
            format!(
                r#"{{"user":{{"id":"1","name":"xsoul","avatar":null}},"multiplayer_allowed":true{extra}}}"#
            )
        };
        let granted = refresh_at(
            &serve("200 OK", &with(r#","coop_allowed":true"#)),
            &dir,
            &saved_before,
        )
        .unwrap();
        assert!(granted.coop);
        assert!(load(&dir).unwrap().coop, "it is saved with the sign-in");
        let unknown = with(r#","coop_allowed":false,"multiplayer_known":false"#);
        assert!(
            refresh_at(&serve("200 OK", &unknown), &dir, &granted)
                .unwrap()
                .coop,
            "a server that couldn't look the role up keeps the last answer"
        );
        assert!(
            !refresh_at(&serve("200 OK", &with("")), &dir, &granted)
                .unwrap()
                .coop,
            "a server that doesn't say gives none"
        );
        assert!(
            !refresh_at(
                &serve("200 OK", &with(r#","coop_allowed":false"#)),
                &dir,
                &granted
            )
            .unwrap()
            .coop
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    fn serve_with_headers(status: &str, extra_headers: &str, body: &str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.flush();
                let _ = stream.shutdown(std::net::Shutdown::Write);
                while let Ok(n) = stream.read(&mut request) {
                    if n == 0 {
                        break;
                    }
                }
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn multiplayer_access_by_game_comes_from_the_server_and_an_old_server_says_nothing() {
        let dir = std::env::temp_dir().join(format!("swofty-mpauth-games-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let saved_before: Session =
            serde_json::from_str(r#"{"token":"t","name":"xsoul","allowed":true}"#).unwrap();
        assert_eq!(saved_before.allowed_in("f1_manager_24"), None);
        save(&dir, &saved_before).unwrap();

        let with = |extra: &str| {
            format!(
                r#"{{"user":{{"id":"1","name":"xsoul","avatar":null}},"multiplayer_allowed":true{extra}}}"#
            )
        };
        let games = with(r#","multiplayer_allowed_games":{"f1_25":true,"f1_manager_24":false}"#);
        let fresh = refresh_at(&serve("200 OK", &games), &dir, &saved_before).unwrap();
        assert_eq!(fresh.allowed_in("f1_manager_24"), Some(false));
        assert_eq!(fresh.allowed_in("f1_25"), Some(true));
        assert_eq!(fresh.allowed_in("overcooked_2"), None);
        assert_eq!(load(&dir).unwrap().allowed_in("f1_manager_24"), Some(false));
        let unknown = with(r#","multiplayer_known":false"#);
        let kept = refresh_at(&serve("200 OK", &unknown), &dir, &fresh).unwrap();
        assert_eq!(
            kept.allowed_in("f1_manager_24"),
            Some(false),
            "a server that couldn't look it up"
        );
        let old = refresh_at(&serve("200 OK", &with("")), &dir, &fresh).unwrap();
        assert_eq!(old.allowed_in("f1_manager_24"), None, "a server before the field");

        let body = r#"{"token":"tok","user":{"id":"email:abc","name":"Alex","avatar":null},"multiplayer_allowed":false,"multiplayer_allowed_games":{"f1_25":false,"f1_manager_24":true}}"#;
        let email =
            sign_in_with_email_at(&serve("200 OK", body), &dir, "alex@example.com", "secret123").unwrap();
        assert_eq!(email.allowed_in("f1_manager_24"), Some(true));
        assert!(!email.allowed);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn email_login_and_register_parse_200_and_persist_session() {
        let dir = std::env::temp_dir().join(format!("swofty-email-200-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();

        let body = r#"{"token":"tok_1","user":{"id":"email:abc","name":"Alex","avatar":null},"multiplayer_allowed":true,"admin":false}"#;
        let session = sign_in_with_email_at(&serve("200 OK", body), &dir, "alex@example.com", "secret123")
            .expect("login should succeed");
        assert_eq!(session.token, "tok_1");
        assert_eq!(session.name, "Alex");
        assert!(session.allowed);
        assert!(session.avatar.is_none());
        assert!(!session.admin);
        assert_eq!(load(&dir).unwrap().token, "tok_1");

        let reg_body = r#"{"token":"tok_2","user":{"id":"email:def","name":"Racer","avatar":null},"multiplayer_allowed":false,"admin":true}"#;
        let reg = register_with_email_at(
            &serve("200 OK", reg_body),
            &dir,
            "racer@example.com",
            "secret123",
            "Racer",
        )
        .expect("register should succeed");
        assert_eq!(reg.token, "tok_2");
        assert_eq!(reg.name, "Racer");
        assert!(!reg.allowed);
        assert!(reg.admin);
        assert_eq!(load(&dir).unwrap().token, "tok_2");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn email_auth_handles_401_403_banned_409_and_429() {
        let dir = std::env::temp_dir().join(format!("swofty-email-err-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();

        let err_401 = sign_in_with_email_at(
            &serve("401 Unauthorized", r#"{"error":"Invalid email or password."}"#),
            &dir,
            "a@b.com",
            "wrong",
        )
        .unwrap_err();
        assert_eq!(err_401, SignInError::Failed("Invalid email or password.".into()));

        let err_403 = sign_in_with_email_at(
            &serve(
                "403 Forbidden",
                r#"{"error":"banned","reason":"griefing","by":"mod","at":12345}"#,
            ),
            &dir,
            "a@b.com",
            "pass",
        )
        .unwrap_err();
        assert_eq!(
            err_403,
            SignInError::Banned(Ban {
                reason: "griefing".into(),
                by: Some("mod".into()),
                at: Some(12345),
                until: Ends::Unsaid,
            })
        );

        let err_409 = register_with_email_at(
            &serve("409 Conflict", r#"{"error":"Email already registered."}"#),
            &dir,
            "a@b.com",
            "pass1234",
            "Alex",
        )
        .unwrap_err();
        assert_eq!(err_409, SignInError::Failed("Email already registered.".into()));

        let err_429 = sign_in_with_email_at(
            &serve(
                "429 Too Many Requests",
                r#"{"error":"Too many login attempts.","retry_after":45}"#,
            ),
            &dir,
            "a@b.com",
            "pass",
        )
        .unwrap_err();
        assert_eq!(
            err_429,
            SignInError::RateLimited {
                message: "Too many login attempts.".into(),
                retry_after: 45,
            }
        );

        let err_429_header = sign_in_with_email_at(
            &serve_with_headers("429 Too Many Requests", "Retry-After: 90\r\n", "{}"),
            &dir,
            "a@b.com",
            "pass",
        )
        .unwrap_err();
        assert_eq!(
            err_429_header,
            SignInError::RateLimited {
                message: "Too many attempts. Try again in 90s.".into(),
                retry_after: 90,
            }
        );

        assert!(load(&dir).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    fn email_session() -> Session {
        Session {
            token: "t".into(),
            id: Some("email:abc".into()),
            name: "Alex".into(),
            allowed: false,
            coop: false,
            avatar: Some("https://api.f1.swofty.net/v1/avatars/0123456789abcdef01234567.png".into()),
            admin: false,
            email: Some("alex@example.com".into()),
            allowed_games: None,
        }
    }

    #[test]
    fn an_email_session_keeps_its_address_and_follows_the_servers_picture() {
        let dir = std::env::temp_dir().join(format!("swofty-email-me-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let session = email_session();
        save(&dir, &session).unwrap();

        let link = "https://api.f1.swofty.net/v1/avatars/fedcba9876543210fedcba98.png";
        let body = format!(
            r#"{{"user":{{"id":"email:abc","name":"Alex","avatar":"{link}","email":"alex@example.com"}},"multiplayer_allowed":false}}"#
        );
        let fresh = refresh_at(&serve("200 OK", &body), &dir, &session).unwrap();
        assert_eq!(fresh.id.as_deref(), Some("email:abc"));
        assert_eq!(fresh.avatar.as_deref(), Some(link));
        assert_eq!(fresh.email.as_deref(), Some("alex@example.com"));
        assert!(fresh.is_email());

        let removed = r#"{"user":{"id":"email:abc","name":"Alex","avatar":null,"email":"alex@example.com"},"multiplayer_allowed":false}"#;
        let fresh = refresh_at(&serve("200 OK", removed), &dir, &fresh).unwrap();
        assert_eq!(fresh.avatar, None);

        let discord = refresh_at(
            &serve("200 OK", &me(false, None)),
            &dir,
            &Session {
                email: None,
                ..session.clone()
            },
        )
        .unwrap();
        assert!(!discord.is_email());
        assert_eq!(discord.avatar, session.avatar);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_email_login_remembers_the_address_typed_when_the_server_sends_none() {
        let dir = std::env::temp_dir().join(format!("swofty-email-typed-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let body = r#"{"token":"tok","user":{"id":"email:abc","name":"Alex","avatar":null},"multiplayer_allowed":false}"#;
        let session =
            sign_in_with_email_at(&serve("200 OK", body), &dir, " Alex@Example.com ", "secret123").unwrap();
        assert_eq!(session.id.as_deref(), Some("email:abc"));
        assert_eq!(session.email.as_deref(), Some("alex@example.com"));
        assert_eq!(load(&dir).unwrap().email.as_deref(), Some("alex@example.com"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn setting_a_picture_saves_the_new_link_and_names_a_refusal() {
        let dir = std::env::temp_dir().join(format!("swofty-email-avatar-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let session = email_session();
        save(&dir, &session).unwrap();

        let link = "https://api.f1.swofty.net/v1/avatars/aaaaaaaaaaaaaaaaaaaaaaaa.png";
        let set = set_avatar_at(
            &serve("200 OK", &format!(r#"{{"avatar":"{link}"}}"#)),
            &dir,
            &session,
            Some(&b"\x89PNG"[..]),
        )
        .unwrap();
        assert_eq!(set.avatar.as_deref(), Some(link));
        assert_eq!(set.token, session.token);
        assert_eq!(load(&dir).unwrap().avatar.as_deref(), Some(link));

        let refused = set_avatar_at(
            &serve(
                "400 Bad Request",
                r#"{"error":"Send a PNG, JPEG, WebP or GIF picture."}"#,
            ),
            &dir,
            &set,
            Some(&b"nope"[..]),
        )
        .unwrap_err();
        assert_eq!(refused, "Send a PNG, JPEG, WebP or GIF picture.");
        assert_eq!(load(&dir).unwrap().avatar.as_deref(), Some(link));

        let gone = set_avatar_at(&serve("401 Unauthorized", ""), &dir, &set, None).unwrap_err();
        assert_eq!(gone, "You're signed out. Sign in again.");

        let removed = set_avatar_at(&serve("200 OK", r#"{"avatar":null}"#), &dir, &set, None).unwrap();
        assert_eq!(removed.avatar, None);
        assert_eq!(load(&dir).unwrap().avatar, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_ban_says_when_it_ends_or_that_it_never_does() {
        let read = |body: &str| serde_json::from_str::<Ban>(body).unwrap().until;
        assert_eq!(
            read(r#"{"reason":"x","until":1765600000}"#),
            Ends::At(1_765_600_000)
        );
        assert_eq!(
            read(r#"{"reason":"x","until":1765600000.5}"#),
            Ends::At(1_765_600_000)
        );
        assert_eq!(read(r#"{"reason":"x","until":null}"#), Ends::Never);
        assert_eq!(read(r#"{"reason":"x"}"#), Ends::Unsaid);
        assert_eq!(
            Ends::from_query(Some("1765600000".into())),
            Ends::At(1_765_600_000)
        );
        assert_eq!(Ends::from_query(Some("None".into())), Ends::Never);
        assert_eq!(Ends::from_query(None), Ends::Unsaid);
        assert!(Ends::At(10).passed(10));
        assert!(!Ends::At(10).passed(9));
        assert!(!Ends::Never.passed(i64::MAX));
        assert!(!Ends::Unsaid.passed(i64::MAX));
    }
}

#[cfg(test)]
mod regression_session_restart {
    #[cfg(windows)]
    use super::*;

    #[cfg(windows)]
    #[test]
    fn startup_reads_the_session_after_a_short_sharing_violation() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("swofty-restart-{}", std::process::id()));
        let path = session_path(&dir);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"token":"test","name":"driver","allowed":false}"#).unwrap();
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(35));
            drop(lock);
        });
        let saved = load(&dir);
        release.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(saved.unwrap().name, "driver");
    }
}
