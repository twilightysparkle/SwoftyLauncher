//! The options bridge: while F1 Manager 2024 runs, a loopback HTTP listener the in-game core reads every option value
//! through and sets one with. Each Gameface view keeps its own storage, so an option changed in the SWOFTY menu only
//! reaches the other views (Home, a race weekend) through the launcher. The build puts the bridge's URL in the
//! registry: `http://127.0.0.1:<port>/swofty/f1m/<secret>/options`, the secret made once per data folder and kept
//! in `bridge.json` beside the addons, the port the first free one in [`PORTS`]. Beside it, `…/home` serves the
//! launcher's [home data](super::home) for the main menu and `…/open` opens the video the menu asks for.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::addons::{self, Store};
use super::home::Home;
use crate::games::CoreOption;

/// The ports the bridge listens on, the first free one.
pub const PORTS: RangeInclusive<u16> = 47_990..=47_999;
/// The bridge's secret and the port the last build put in the registry, in the game's folder of the data folder.
pub const FILE: &str = "bridge.json";
/// When set, the build puts this URL in the registry as the bridge and Play listens on nothing, so a stand-in can
/// answer the core.
pub const URL_ENV: &str = "SWOFTY_F1M_BRIDGE_URL";

/// What `bridge.json` keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub secret: String,
    /// The port the last build put in the registry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

/// How many minutes this computer's clock is ahead of UTC, daylight saving included, for the clock times on the
/// multiplayer addon's pages. The game's script engine can leave daylight saving out.
const UTC_OFFSET: &str = "utc_offset";

/// The port the bridge of this process listens on, while one does.
static RUNNING: Mutex<Option<u16>> = Mutex::new(None);

#[cfg(test)]
thread_local! {
    static ON_IN_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether builds and Play use the bridge: always, but in this crate's own tests only on a thread that turned it on,
/// so tests running at once don't take each other's ports.
#[cfg(not(test))]
fn on() -> bool {
    true
}

#[cfg(test)]
fn on() -> bool {
    ON_IN_TEST.with(std::cell::Cell::get)
}

#[cfg(test)]
pub(crate) fn turn_on_in_test() {
    ON_IN_TEST.with(|c| c.set(true));
}

/// The path the bridge answers on for `secret`.
pub fn path(secret: &str) -> String {
    format!("/swofty/f1m/{secret}/options")
}

/// The bridge's URL on `port` for `secret`.
pub fn url(port: u16, secret: &str) -> String {
    format!("http://127.0.0.1:{port}{}", path(secret))
}

/// The URL set in [`URL_ENV`], when it is.
pub fn url_from_env() -> Option<String> {
    std::env::var(URL_ENV)
        .ok()
        .map(|u| u.trim().to_owned())
        .filter(|u| !u.is_empty())
}

/// `bridge.json` of `store`, made with a new secret when it is missing or has none.
pub fn saved(store: &Store) -> crate::Result<Saved> {
    let path = store.dir.join(FILE);
    match crate::read_json::<Saved>(&path) {
        Ok(saved) if !saved.secret.is_empty() => Ok(saved),
        _ => {
            let saved = Saved {
                secret: new_secret(),
                port: None,
            };
            std::fs::create_dir_all(&store.dir).map_err(crate::io_err(&store.dir))?;
            crate::write_json_shared(&path, &saved)?;
            Ok(saved)
        }
    }
}

fn new_secret() -> String {
    let mut raw = [0u8; 16];
    crate::online::server::sign_in::getrandom(&mut raw);
    raw.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether nothing listens on `port` of the loopback.
pub fn free(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

/// The port this process's bridge listens on, while one does.
pub fn running() -> Option<u16> {
    *RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The port a build puts in the URL: the running bridge's, else the last build's while it is free, else the first
/// free one in [`PORTS`].
pub fn build_port(saved: &Saved, free: &dyn Fn(u16) -> bool) -> Option<u16> {
    running()
        .or_else(|| saved.port.filter(|p| PORTS.contains(p) && free(*p)))
        .or_else(|| PORTS.clone().find(|p| free(*p)))
}

/// The bridge URL a build of the data folder `root` puts in the registry: the one in [`URL_ENV`] when it is set, else
/// the bridge's on [`build_port`], which `bridge.json` then keeps; none when no port in [`PORTS`] is free.
pub fn build_url(root: &Path) -> Option<String> {
    if !on() {
        return None;
    }
    if let Some(url) = url_from_env() {
        return Some(url);
    }
    let store = Store::new(root);
    let mut saved = saved(&store).ok()?;
    let port = build_port(&saved, &free)?;
    if saved.port != Some(port) {
        saved.port = Some(port);
        crate::write_json_shared(&store.dir.join(FILE), &saved).ok();
    }
    Some(url(port, &saved.secret))
}

/// How long the bridge waits for a request's bytes.
const READ_TIMEOUT: Duration = Duration::from_secs(2);
/// The most a request's headers may take.
const MAX_HEAD: usize = 8 * 1024;
/// The most a request's body may take.
pub const MAX_BODY: usize = 16 * 1024;
/// How often the listener looks for a connection and whether to stop.
const ACCEPT_POLL: Duration = Duration::from_millis(40);
/// The most refused requests the bridge's log names.
const LOGGED_REFUSALS: usize = 20;

/// How soon after one video the menu may open another, as F1 25's home screen.
pub const OPEN_AGAIN: Duration = Duration::from_secs(3);

/// The bridge while it listens; it stops when dropped, without waiting, so dropping it never blocks.
#[derive(Debug)]
pub struct Bridge {
    pub port: u16,
    stop: Arc<AtomicBool>,
    log: Arc<Mutex<Log>>,
    _home: crate::home::Refresh,
}

/// What the bridge answers from: the options of the addons on, the home data the launcher fetched last, and how it
/// opens a video.
pub struct Routes {
    pub options: Options,
    pub home: Arc<Mutex<Option<Home>>>,
    pub open: fn(&str) -> std::io::Result<()>,
    pub career: super::seasons::routes::Career,
    opened: Mutex<Option<Instant>>,
}

impl Routes {
    pub fn new(options: Options, open: fn(&str) -> std::io::Result<()>) -> Self {
        Self {
            career: super::seasons::routes::Career::new(&options.root),
            options,
            home: Arc::default(),
            open,
            opened: Mutex::new(None),
        }
    }
}

/// The options of the addons on when the bridge started: what a `POST` is checked against.
#[derive(Debug, Clone)]
pub struct Options {
    pub root: PathBuf,
    pub addons: Vec<(String, Vec<CoreOption>)>,
}

impl Options {
    /// The options of the addons on in the data folder `root` now.
    pub fn of(root: &Path) -> Self {
        let store = Store::new(root);
        let addons = store
            .on()
            .iter()
            .map(|a| (a.manifest.id.clone(), addons::addon_options(&store, a)))
            .collect();
        Self {
            root: root.to_path_buf(),
            addons,
        }
    }

    /// Every option value of the addons on: `{"options": {"<addon>": {"<key>": value}}}`, the player's values where
    /// set and fitting, the defaults otherwise. The multiplayer addon also gets [`UTC_OFFSET`].
    pub fn values(&self) -> Value {
        let store = Store::new(&self.root);
        let mut options = Map::new();
        for (id, list) in &self.addons {
            let saved = match crate::read_json::<Value>(&store.addon_data_dir(id).join(addons::OPTIONS_FILE))
            {
                Ok(Value::Object(values)) => values,
                _ => Map::new(),
            };
            let mut values: Map<String, Value> = list
                .iter()
                .map(|o| {
                    let value = saved
                        .get(&o.id)
                        .filter(|v| o.check(v).is_ok())
                        .unwrap_or(&o.default);
                    (o.id.clone(), value.clone())
                })
                .collect();
            if id == super::multiplayer::ADDON_ID {
                let ahead = crate::social::clock::offset(crate::time::now_secs()) / 60;
                values.insert(UTC_OFFSET.into(), ahead.into());
            }
            options.insert(id.clone(), Value::Object(values));
        }
        json!({ "options": options })
    }

    /// Sets the option `key` of `addon` to `value` once it fits the option.
    pub fn set(&self, addon: &str, key: &str, value: Value) -> std::result::Result<(), String> {
        let Some((_, list)) = self.addons.iter().find(|(id, _)| id == addon) else {
            return Err(format!("no addon {addon} is on"));
        };
        let Some(option) = list.iter().find(|o| o.id == key) else {
            return Err(format!("{addon} has no option {key}"));
        };
        option.check(&value).map_err(|e| e.to_string())?;
        addons::set_option(&Store::new(&self.root), addon, key, value).map_err(|e| e.to_string())
    }
}

/// What the bridge notes in the session's `bridge.log`, once Play names the session.
#[derive(Debug, Default)]
struct Log {
    file: Option<PathBuf>,
    started: Option<Instant>,
    connected: bool,
    got: bool,
    refused: usize,
}

impl Log {
    fn line(&mut self, text: &str) {
        let Some(file) = &self.file else {
            return;
        };
        let at = self.started.map_or(0.0, |s| s.elapsed().as_secs_f64());
        let line = format!("+{at:.1}s {text}\n");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
            f.write_all(line.as_bytes()).ok();
        }
    }

    fn connection(&mut self) {
        if !self.connected && self.file.is_some() {
            self.connected = true;
            self.line("first connection");
        }
    }

    fn refuse(&mut self, what: &str, answer: &Answer) {
        if self.refused < LOGGED_REFUSALS {
            self.refused += 1;
            self.line(&format!("{what} refused {}: {}", answer.status, answer.text()));
        }
    }
}

/// Starts the bridge for the data folder `root` unless builds don't use it here, or [`URL_ENV`] names a stand-in.
pub fn serve(root: &Path) -> Option<crate::Result<Bridge>> {
    (on() && url_from_env().is_none()).then(|| Bridge::start(root))
}

impl Bridge {
    /// Listens on the loopback for the data folder `root`: on the port the last build put in the registry while it
    /// is free, else on the first free one in [`PORTS`], with the options of the addons on now.
    pub fn start(root: &Path) -> crate::Result<Self> {
        let saved = saved(&Store::new(root))?;
        let listener = saved
            .port
            .filter(|p| PORTS.contains(p))
            .into_iter()
            .chain(PORTS)
            .find_map(|p| TcpListener::bind((Ipv4Addr::LOCALHOST, p)).ok())
            .ok_or_else(|| {
                crate::Error::Other(format!(
                    "the options bridge found every port from {} to {} taken",
                    PORTS.start(),
                    PORTS.end()
                ))
            })?;
        let port = listener.local_addr().map_err(io)?.port();
        listener.set_nonblocking(true).map_err(io)?;
        *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some(port);
        let stop = Arc::new(AtomicBool::new(false));
        let log = Arc::new(Mutex::new(Log {
            started: Some(Instant::now()),
            ..Log::default()
        }));
        let routes = Routes::new(Options::of(root), crate::home::open_in_browser);
        let slot = routes.home.clone();
        let home = crate::home::watch(
            root,
            &super::home::version(),
            super::home::show_video(root),
            move |state| {
                *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(Home::read(state.clone()))
            },
        );
        let served = Served {
            routes,
            secret: saved.secret,
            port,
        };
        let (thread_stop, thread_log) = (stop.clone(), log.clone());
        std::thread::Builder::new()
            .name("f1m options bridge".into())
            .spawn(move || {
                while !thread_stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => served.answer(stream, &thread_log),
                        Err(_) => std::thread::sleep(ACCEPT_POLL),
                    }
                }
                let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
                if *running == Some(port) {
                    *running = None;
                }
            })
            .map_err(io)?;
        Ok(Self {
            port,
            stop,
            log,
            _home: home,
        })
    }

    /// Notes what the bridge answers in `file` from now on, such as the session's `bridge.log`.
    pub fn log_to(&self, file: PathBuf) {
        let mut log = self.log.lock().unwrap_or_else(PoisonError::into_inner);
        log.file = Some(file);
        log.line(&format!("options bridge on 127.0.0.1:{}", self.port));
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn io(e: std::io::Error) -> crate::Error {
    crate::Error::Other(format!("the options bridge: {e}"))
}

/// A request as the bridge reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// Header names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// An answer: its status, the type of its body and the body (empty for 204).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub kind: &'static str,
    pub body: Vec<u8>,
}

impl Answer {
    fn json(status: u16, body: &Value) -> Self {
        Self {
            status,
            kind: "application/json; charset=utf-8",
            body: body.to_string().into_bytes(),
        }
    }

    fn error(status: u16, why: &str) -> Self {
        Self::json(status, &json!({ "error": why }))
    }

    fn none() -> Self {
        Self {
            status: 204,
            kind: "application/json; charset=utf-8",
            body: Vec::new(),
        }
    }

    /// The body as text.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn bytes(&self) -> Vec<u8> {
        let reason = match self.status {
            200 => "OK",
            204 => "No Content",
            400 => "Bad Request",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            408 => "Request Timeout",
            413 => "Payload Too Large",
            429 => "Too Many Requests",
            _ => "Internal Server Error",
        };
        let mut out = format!(
            "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
             Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
             Access-Control-Allow-Headers: Content-Type\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
            self.status,
            self.kind,
            self.body.len()
        )
        .into_bytes();
        out.extend_from_slice(&self.body);
        out
    }
}

/// What the bridge's thread answers with.
struct Served {
    routes: Routes,
    secret: String,
    port: u16,
}

impl Served {
    fn answer(&self, mut stream: TcpStream, log: &Mutex<Log>) {
        log.lock().unwrap_or_else(PoisonError::into_inner).connection();
        stream.set_nonblocking(false).ok();
        stream.set_read_timeout(Some(READ_TIMEOUT)).ok();
        stream.set_write_timeout(Some(READ_TIMEOUT)).ok();
        let answer = match read_request(&mut stream) {
            Ok(request) => {
                let answer = answer(&self.routes, &self.secret, self.port, &request);
                note(log, &request, &answer);
                answer
            }
            Err(answer) => {
                log.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .refuse("request", &answer);
                answer
            }
        };
        stream.write_all(&answer.bytes()).ok();
        stream.flush().ok();
        stream.shutdown(Shutdown::Both).ok();
    }
}

fn note(log: &Mutex<Log>, request: &Request, answer: &Answer) {
    let mut log = log.lock().unwrap_or_else(PoisonError::into_inner);
    match (request.method.as_str(), answer.status) {
        ("GET", 200) if !log.got => {
            log.got = true;
            log.line("first GET answered");
        }
        ("POST", 200) => {
            let body = String::from_utf8_lossy(&request.body).into_owned();
            let what = if request.path.contains("/open") {
                "open"
            } else {
                "set"
            };
            log.line(&format!("POST {what} {body}"));
        }
        (_, 200 | 204) => {}
        (method, _) => log.refuse(method, answer),
    }
}

/// Reads one request from `stream`, its headers at most [`MAX_HEAD`] and its body at most [`MAX_BODY`] bytes.
pub fn read_request(stream: &mut impl Read) -> std::result::Result<Request, Answer> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            if i > MAX_HEAD {
                return Err(Answer::error(413, "the request's headers are too long"));
            }
            break i;
        }
        if buf.len() > MAX_HEAD {
            return Err(Answer::error(413, "the request's headers are too long"));
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Err(Answer::error(400, "the request ended early")),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => return Err(Answer::error(408, "the request took too long")),
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split_whitespace();
    let (method, path) = (first.next().unwrap_or_default(), first.next().unwrap_or_default());
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let length = headers
        .iter()
        .find(|(n, _)| n == "content-length")
        .map_or(Ok(0), |(_, v)| v.parse::<usize>())
        .map_err(|_| Answer::error(400, "the request's Content-Length isn't a number"))?;
    if length > MAX_BODY {
        return Err(Answer::error(413, "the request's body is too long"));
    }
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) => return Err(Answer::error(400, "the request's body ended early")),
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(_) => return Err(Answer::error(408, "the request took too long")),
        }
    }
    body.truncate(length);
    Ok(Request {
        method: method.to_owned(),
        path: path.to_owned(),
        headers,
        body,
    })
}

/// The bridge's answer to `request`, from `routes`, for the bridge's `secret` and its `port`: only a request for this
/// machine (no `Host` but `127.0.0.1` or `localhost` on `port`), from no web page (no `http(s)` `Origin`), on one of
/// the secret paths.
pub fn answer(routes: &Routes, secret: &str, port: u16, request: &Request) -> Answer {
    if let Some(host) = request.header("host") {
        let host = host.to_ascii_lowercase();
        if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
            return Answer::error(403, "the bridge answers only 127.0.0.1");
        }
    }
    if let Some(origin) = request.header("origin") {
        let origin = origin.to_ascii_lowercase();
        if origin.starts_with("http://") || origin.starts_with("https://") {
            return Answer::error(403, "the bridge answers only the game");
        }
    }
    let path = request.path.split('?').next().unwrap_or_default();
    let Some(route) = path.strip_prefix(&format!("/swofty/f1m/{secret}/")) else {
        return Answer::error(404, "no such path");
    };
    let method = request.method.as_str();
    let picture = route.strip_prefix("home/");
    if let Some(career) = route.strip_prefix("career/") {
        let query = request.path.split_once('?').map_or("", |(_, q)| q);
        return match (method, routes.career.handle(career, method, query, &request.body)) {
            ("OPTIONS", _) => Answer::none(),
            (_, Some((status, body))) => Answer::json(status, &body),
            (_, None) => Answer::error(404, "no such path"),
        };
    }
    match (route, method) {
        ("options" | "home" | "open", "OPTIONS") => Answer::none(),
        (_, "OPTIONS") if picture.is_some() => Answer::none(),
        ("options", "GET") => Answer::json(200, &routes.options.values()),
        ("options", "POST") => {
            #[derive(Deserialize)]
            struct Set {
                addon: String,
                key: String,
                value: Value,
            }
            let Ok(set) = serde_json::from_slice::<Set>(&request.body) else {
                return Answer::error(400, "the body isn't {\"addon\", \"key\", \"value\"} JSON");
            };
            match routes.options.set(&set.addon, &set.key, set.value) {
                Ok(()) => Answer::json(200, &routes.options.values()),
                Err(why) => Answer::error(400, &why),
            }
        }
        ("home", "GET") => {
            let home = routes.home.lock().unwrap_or_else(PoisonError::into_inner);
            match home.as_ref() {
                Some(h) => Answer::json(
                    200,
                    &h.json(|p| {
                        format!(
                            "http://127.0.0.1:{port}/swofty/f1m/{secret}/home/{}?v={}",
                            p.name,
                            p.version()
                        )
                    }),
                ),
                None => Answer::error(404, "the launcher has no home data yet"),
            }
        }
        (_, "GET") if picture.is_some() => {
            let home = routes.home.lock().unwrap_or_else(PoisonError::into_inner);
            let found = home
                .as_ref()
                .and_then(|h| h.pictures().find(|p| Some(p.name.as_str()) == picture));
            match found {
                Some(p) => Answer {
                    status: 200,
                    kind: if p.name.ends_with(".png") {
                        "image/png"
                    } else {
                        "image/jpeg"
                    },
                    body: p.bytes.clone(),
                },
                None => Answer::error(404, "no such picture"),
            }
        }
        ("open", "POST") => {
            let text = String::from_utf8_lossy(&request.body);
            let Some(url) = crate::home::parse_open_request(&text) else {
                return Answer::error(
                    400,
                    "the body isn't {\"url\"} JSON with an https link to www.youtube.com, youtube.com or youtu.be",
                );
            };
            let mut opened = routes.opened.lock().unwrap_or_else(PoisonError::into_inner);
            if opened.is_some_and(|at| at.elapsed() < OPEN_AGAIN) {
                return Answer::error(429, "a video opened a moment ago");
            }
            match (routes.open)(&url) {
                Ok(()) => {
                    *opened = Some(Instant::now());
                    Answer::json(200, &json!({ "opened": true }))
                }
                Err(e) => Answer::error(500, &format!("the browser didn't open: {e}")),
            }
        }
        ("options" | "home" | "open", _) => Answer::error(405, "the bridge answers GET, POST and OPTIONS"),
        _ if picture.is_some() => Answer::error(405, "the bridge answers GET, POST and OPTIONS"),
        _ => Answer::error(404, "no such path"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-bridge-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        dir
    }

    #[test]
    fn a_build_keeps_the_last_port_while_it_is_free_else_takes_the_first_free_one() {
        let saved = |port| Saved {
            secret: "s".into(),
            port,
        };
        let all = |_: u16| true;
        assert_eq!(build_port(&saved(None), &all), Some(47_990));
        assert_eq!(build_port(&saved(Some(47_993)), &all), Some(47_993));
        assert_eq!(build_port(&saved(Some(80)), &all), Some(47_990));
        let busy = |p: u16| p != 47_993 && p != 47_990;
        assert_eq!(build_port(&saved(Some(47_993)), &busy), Some(47_991));
        assert_eq!(build_port(&saved(Some(47_993)), &|_| false), None);
    }

    #[test]
    fn the_secret_is_made_once_per_data_folder_and_the_build_url_carries_it() {
        let root = data("secret");
        assert!(build_url(&root).is_none());
        turn_on_in_test();
        let store = Store::new(&root);
        let first = saved(&store).unwrap();
        assert_eq!(first.secret.len(), 32);
        assert!(first.secret.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(saved(&store).unwrap().secret, first.secret);
        assert_ne!(saved(&Store::new(&data("other"))).unwrap().secret, first.secret);

        let url = build_url(&root).unwrap();
        let kept = saved(&store).unwrap();
        let port = kept.port.unwrap();
        assert!(PORTS.contains(&port));
        assert_eq!(
            url,
            format!("http://127.0.0.1:{port}/swofty/f1m/{}/options", first.secret)
        );
        std::fs::remove_dir_all(&root).ok();
    }

    fn hello(root: &Path) -> Options {
        let option = |o: Value| CoreOption::from_manifest(&o, None).unwrap();
        Options {
            root: root.to_path_buf(),
            addons: vec![(
                "swofty.hello".into(),
                vec![
                    option(json!({ "id": "on", "type": "toggle", "default": true })),
                    option(json!({ "id": "corner", "type": "choice", "default": "top",
                        "values": ["top", "bottom"] })),
                ],
            )],
        }
    }

    fn routes(root: &Path) -> Routes {
        Routes::new(hello(root), |_| Ok(()))
    }

    fn request(method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Request {
        Request {
            method: method.into(),
            path: path.into(),
            headers: headers
                .iter()
                .map(|(n, v)| (n.to_ascii_lowercase(), (*v).to_owned()))
                .collect(),
            body: body.as_bytes().to_vec(),
        }
    }

    const HOST: (&str, &str) = ("Host", "127.0.0.1:47990");

    fn body(a: &Answer) -> Value {
        serde_json::from_slice(&a.body).unwrap()
    }

    #[test]
    fn a_hidden_text_option_keeps_its_address_and_falls_back_to_its_default() {
        let root = data("text");
        let store = Store::new(&root);
        let bridge = CoreOption::from_manifest(
            &json!({ "id": "bridge", "type": "text", "default": "", "hidden": true }),
            None,
        )
        .unwrap();
        let options = Options {
            root: root.clone(),
            addons: vec![("swofty.multiplayer".into(), vec![bridge])],
        };
        assert_eq!(
            options.values()["options"]["swofty.multiplayer"],
            json!({ "bridge": "" })
        );
        let address = "http://127.0.0.1:47990/swofty/f1m/s3cret/options";
        addons::set_option(&store, "swofty.multiplayer", "bridge", json!(address)).unwrap();
        assert_eq!(
            options.values()["options"]["swofty.multiplayer"],
            json!({ "bridge": address })
        );
        assert!(options.set("swofty.multiplayer", "bridge", json!(7)).is_err());
        addons::set_option(&store, "swofty.multiplayer", "bridge", json!(7)).unwrap();
        assert_eq!(
            options.values()["options"]["swofty.multiplayer"],
            json!({ "bridge": "" })
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn only_the_multiplayer_addon_gets_the_computers_utc_offset() {
        let root = data("offset");
        let id = crate::games::f1_manager_24::multiplayer::ADDON_ID;
        let options = Options {
            root: root.clone(),
            addons: vec![(id.into(), Vec::new()), ("swofty.hello".into(), Vec::new())],
        };
        let values = options.values();
        let ahead = crate::social::clock::offset(crate::time::now_secs()) / 60;
        assert_eq!(values["options"][id], json!({ "utc_offset": ahead }));
        assert_eq!(values["options"]["swofty.hello"], json!({}));
        assert!(options.set(id, "utc_offset", json!(0)).is_err());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn get_gives_every_option_of_the_addons_on_and_post_sets_one_that_fits() {
        let root = data("answer");
        let options = routes(&root);
        let at = path("s3cret");
        let get = answer(&options, "s3cret", 47_990, &request("GET", &at, &[HOST], ""));
        assert_eq!(get.status, 200, "{}", get.text());
        let values = body(&get);
        assert_eq!(
            values["options"]["swofty.hello"],
            json!({ "on": true, "corner": "top" })
        );
        assert_eq!(values["options"].as_object().unwrap().len(), 1, "{values}");

        let set = r#"{"addon":"swofty.hello","key":"corner","value":"bottom"}"#;
        let post = answer(&options, "s3cret", 47_990, &request("POST", &at, &[HOST], set));
        assert_eq!(post.status, 200, "{}", post.text());
        assert_eq!(body(&post)["options"]["swofty.hello"]["corner"], "bottom");
        let file = Store::new(&root)
            .addon_data_dir("swofty.hello")
            .join(addons::OPTIONS_FILE);
        assert_eq!(
            crate::read_json::<Value>(&file).unwrap(),
            json!({ "corner": "bottom" })
        );
        assert_eq!(
            body(&answer(
                &options,
                "s3cret",
                47_990,
                &request("GET", &at, &[HOST], "")
            ))["options"]["swofty.hello"],
            json!({ "on": true, "corner": "bottom" })
        );

        for (bad, why) in [
            (
                r#"{"addon":"swofty.hello","key":"corner","value":"left"}"#,
                "can't be",
            ),
            (
                r#"{"addon":"swofty.hello","key":"size","value":3}"#,
                "has no option size",
            ),
            (
                r#"{"addon":"swofty.gone","key":"on","value":true}"#,
                "no addon swofty.gone is on",
            ),
            (r#"{"addon":"swofty.hello","key":"on","value":"yes"}"#, "can't be"),
            (
                r#"{"addon":"swofty.core","key":"startup_intro","value":false}"#,
                "no addon swofty.core is on",
            ),
            ("corner=bottom", "isn't"),
        ] {
            let refused = answer(&options, "s3cret", 47_990, &request("POST", &at, &[HOST], bad));
            assert_eq!(refused.status, 400, "{bad}");
            assert!(
                body(&refused)["error"].as_str().unwrap().contains(why),
                "{bad}: {}",
                refused.text()
            );
        }
        assert_eq!(
            crate::read_json::<Value>(&file).unwrap(),
            json!({ "corner": "bottom" })
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn only_the_game_on_this_machine_on_the_secret_path_is_answered() {
        let root = data("guard");
        let options = routes(&root);
        let at = path("s3cret");
        let status = |method: &str, path: &str, headers: &[(&str, &str)]| {
            answer(&options, "s3cret", 47_990, &request(method, path, headers, "")).status
        };
        assert_eq!(status("GET", &at, &[]), 200);
        assert_eq!(status("GET", &at, &[("Host", "localhost:47990")]), 200);
        assert_eq!(status("GET", &format!("{at}?t=1"), &[HOST]), 200);
        assert_eq!(status("GET", &at, &[HOST, ("Origin", "coui://uiresources")]), 200);
        assert_eq!(status("GET", &at, &[HOST, ("Origin", "null")]), 200);
        assert_eq!(status("GET", &at, &[("Host", "evil.example:47990")]), 403);
        assert_eq!(status("GET", &at, &[("Host", "127.0.0.1:47991")]), 403);
        assert_eq!(
            status("GET", &at, &[HOST, ("Origin", "https://evil.example")]),
            403
        );
        assert_eq!(
            status("POST", &at, &[HOST, ("Origin", "http://127.0.0.1:8080")]),
            403
        );
        assert_eq!(status("GET", &path("guess"), &[HOST]), 404);
        assert_eq!(status("GET", "/swofty/f1m/options", &[HOST]), 404);
        assert_eq!(
            status("OPTIONS", &at, &[HOST, ("Origin", "coui://uiresources")]),
            204
        );
        assert_eq!(status("PUT", &at, &[HOST]), 405);
        let ok = answer(&options, "s3cret", 47_990, &request("GET", &at, &[HOST], ""));
        let wire = String::from_utf8(ok.bytes()).unwrap();
        assert!(wire.starts_with("HTTP/1.1 200 OK\r\n"), "{wire}");
        assert!(wire.contains("\r\nAccess-Control-Allow-Origin: *\r\n"), "{wire}");
        assert!(
            wire.contains(&format!("\r\nContent-Length: {}\r\n", ok.body.len())),
            "{wire}"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn home_gives_the_menu_its_json_and_pictures_and_open_takes_only_a_youtube_video_now_and_then() {
        static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let root = data("home");
        let mut routes = Routes::new(hello(&root), |url| {
            OPENED.lock().unwrap().push(url.to_owned());
            Ok(())
        });
        let base = "/swofty/f1m/s3cret";
        let ask = |routes: &Routes, method: &str, at: &str, body: &str| {
            answer(routes, "s3cret", 47_990, &request(method, at, &[HOST], body))
        };
        assert_eq!(ask(&routes, "GET", &format!("{base}/home"), "").status, 404);

        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.png"), b"\x89PNG avatar").unwrap();
        std::fs::write(root.join("t.jpg"), [0xff, 0xd8, 7]).unwrap();
        let state = crate::home::State {
            schema: 1,
            launcher_version: "1.11.7".into(),
            discord: crate::home::Discord {
                signed_in: true,
                name: "swofty".into(),
                avatar: Some(root.join("a.png").to_string_lossy().into_owned()),
            },
            video: Some(crate::home::VideoCard {
                title: "Latest".into(),
                url: "https://youtu.be/abc".into(),
                thumbnail: root.join("t.jpg").to_string_lossy().into_owned(),
            }),
            online: Some(40),
        };
        routes.home = Arc::new(Mutex::new(Some(Home::read(state))));
        let home = ask(&routes, "GET", &format!("{base}/home"), "");
        assert_eq!(home.status, 200, "{}", home.text());
        let json = body(&home);
        assert_eq!(json["online"], 40);
        let avatar = json["discord"]["avatar"].as_str().unwrap();
        assert!(
            avatar.starts_with("http://127.0.0.1:47990/swofty/f1m/s3cret/home/avatar.png?v="),
            "{avatar}"
        );
        let thumb = json["video"]["thumbnail"].as_str().unwrap();
        let picture = ask(
            &routes,
            "GET",
            thumb.trim_start_matches("http://127.0.0.1:47990"),
            "",
        );
        assert_eq!((picture.status, picture.kind), (200, "image/jpeg"));
        assert_eq!(picture.body, [0xff, 0xd8, 7]);
        let png = ask(&routes, "GET", &format!("{base}/home/avatar.png"), "");
        assert_eq!((png.status, png.kind), (200, "image/png"));
        assert_eq!(
            ask(&routes, "GET", &format!("{base}/home/other.png"), "").status,
            404
        );
        assert_eq!(ask(&routes, "OPTIONS", &format!("{base}/open"), "").status, 204);
        assert_eq!(ask(&routes, "GET", &format!("{base}/open"), "").status, 405);

        let open = |url: &str| {
            ask(
                &routes,
                "POST",
                &format!("{base}/open"),
                &json!({ "url": url }).to_string(),
            )
        };
        assert_eq!(open("https://evil.example/").status, 400);
        assert_eq!(open("http://youtu.be/abc").status, 400);
        let first = open("https://youtu.be/abc");
        assert_eq!(first.status, 200, "{}", first.text());
        assert_eq!(body(&first), json!({ "opened": true }));
        assert_eq!(open("https://youtu.be/abc").status, 429);
        assert_eq!(*OPENED.lock().unwrap(), ["https://youtu.be/abc"]);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_request_is_read_in_pieces_and_a_big_one_is_refused() {
        struct Drip(std::io::Cursor<Vec<u8>>);
        impl Read for Drip {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = buf.len().min(7);
                self.0.read(&mut buf[..n])
            }
        }
        let wire = "POST /swofty/f1m/s/options HTTP/1.1\r\nHost: 127.0.0.1:47990\r\nContent-Type: text/plain\r\n\
                    Content-Length: 13\r\n\r\n{\"addon\":\"a\"}";
        let r = read_request(&mut Drip(std::io::Cursor::new(wire.as_bytes().to_vec()))).unwrap();
        assert_eq!(r.method, "POST");
        assert_eq!(r.path, "/swofty/f1m/s/options");
        assert_eq!(r.header("host"), Some("127.0.0.1:47990"));
        assert_eq!(r.body, br#"{"addon":"a"}"#);

        let big = format!("POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_BODY + 1);
        assert_eq!(
            read_request(&mut std::io::Cursor::new(big.into_bytes()))
                .unwrap_err()
                .status,
            413
        );
        let long = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_HEAD + 10));
        assert_eq!(
            read_request(&mut std::io::Cursor::new(long.into_bytes()))
                .unwrap_err()
                .status,
            413
        );
        assert_eq!(
            read_request(&mut std::io::Cursor::new(b"GET / HTTP/1.1\r\nHost: x".to_vec()))
                .unwrap_err()
                .status,
            400
        );
    }

    #[test]
    fn the_bridge_answers_over_the_loopback_while_it_lives_and_lets_the_port_go_when_dropped() {
        turn_on_in_test();
        let root = data("live");
        let addon = Store::new(&root).addons_dir().join("swofty.hello");
        std::fs::create_dir_all(&addon).unwrap();
        let manifest = json!({
            "id": "swofty.hello",
            "name": "Hello",
            "version": "1.0.0",
            "author": "Swofty",
            "compat": { "game": "f1_manager_24" },
            "options": [{ "id": "on", "type": "toggle", "default": true }],
        });
        std::fs::write(addon.join(crate::manifest::MANIFEST_FILE), manifest.to_string()).unwrap();
        Store::new(&root).set_enabled("swofty.hello", true).unwrap();
        let bridge = serve(&root).unwrap().unwrap();
        assert!(PORTS.contains(&bridge.port));
        assert_eq!(running(), Some(bridge.port));
        let log = root.join("bridge.log");
        bridge.log_to(log.clone());
        let secret = saved(&Store::new(&root)).unwrap().secret;
        let ask = |wire: String| {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, bridge.port)).unwrap();
            s.write_all(wire.as_bytes()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };
        let host = format!("127.0.0.1:{}", bridge.port);
        let got = ask(format!("GET {} HTTP/1.1\r\nHost: {host}\r\n\r\n", path(&secret)));
        assert!(got.starts_with("HTTP/1.1 200 OK"), "{got}");
        assert!(got.contains("swofty.hello"), "{got}");
        let home = ask(format!(
            "GET /swofty/f1m/{secret}/home HTTP/1.1\r\nHost: {host}\r\n\r\n"
        ));
        assert!(home.starts_with("HTTP/1.1 200 OK"), "{home}");
        assert!(home.contains(r#""signed_in":false"#), "{home}");
        let set = r#"{"addon":"swofty.hello","key":"on","value":false}"#;
        let posted = ask(format!(
            "POST {} HTTP/1.1\r\nHost: {host}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{set}",
            path(&secret),
            set.len()
        ));
        assert!(posted.starts_with("HTTP/1.1 200 OK"), "{posted}");
        assert!(posted.contains(r#""on":false"#), "{posted}");
        let big = ask(format!(
            "POST {} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\n\r\n",
            path(&secret),
            MAX_BODY + 1
        ));
        assert!(big.starts_with("HTTP/1.1 413"), "{big}");
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("first connection"), "{text}");
        assert!(text.contains("first GET answered"), "{text}");
        assert!(text.contains("POST set"), "{text}");
        assert!(text.contains("request refused 413"), "{text}");
        assert!(!text.contains(&secret), "{text}");

        let port = bridge.port;
        drop(bridge);
        let freed = (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            free(port) && running().is_none()
        });
        assert!(freed);
        std::fs::remove_dir_all(&root).ok();
    }
}
