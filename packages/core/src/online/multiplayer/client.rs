//! The launcher's side of the session module: loads it, sends it requests and answers the ones it sends
//! back. Every function here does nothing, or returns the reason, while the module isn't loaded.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;
use serde_json::{Value, json};

use super::edits::{CareerEdits, EditOp};
use super::fingerprint::{self, Fingerprint};
use super::types::{
    Career, FixStep, GameStatus, HostPrint, RoomSettings, RoomSummary, SessionState, SetCandidate, SetUpdate,
    SetVerdict,
};
use crate::catalog::{self, Addon};
use crate::game_folder::reading::ReadWatch;
use crate::install::Game;
use crate::online::modules::library::{Fault, Hooks, Library};
use crate::online::modules::newer::Watch;
use crate::online::modules::{self, Unavailable};
use crate::online::server::api::Api;
use crate::online::server::usage;
use crate::profile::Profile;
use crate::store::Store;

/// The module's name on the server and the ABI this launcher speaks to it.
pub const MODULE: &str = "mp-launcher";
pub const MODULE_ABI: u32 = 1;
/// The environment variable that carries [`launch_env`] to the process that starts the game, as a JSON
/// list of `[name, value]` pairs.
pub const LAUNCH_ENV: &str = "SWOFTY_SESSION_ENV";
/// How long a failed load stands for the same sign-in before the server is asked again: [`RETRY_SOON`] for a
/// load asked for directly, [`RETRY_LATER`] for one started in the background and after a download that broke off.
const RETRY_SOON: Duration = Duration::from_secs(30);
const RETRY_LATER: Duration = Duration::from_secs(15 * 60);

/// The session log and what a session saves beside it, under the data folder.
pub const LOG_FILE: &str = "state/multiplayer.log";
pub const LOG_PREVIOUS: &str = "state/multiplayer.1.log";
pub const PRINTS_DIR: &str = "state/multiplayer-prints";
/// Where, under the game folder, the game reports its side of a session.
pub const GAME_STATUS_FILE: &str = "swofty/netplay.json";

/// Reads this player's content again for a running session.
pub type Refresh = Arc<dyn Fn() -> Option<Local> + Send + Sync>;

enum State {
    Idle,
    Loading,
    Loaded(Arc<Library>),
    Failed(Failure),
}

struct Failure {
    why: String,
    at: Instant,
    token: u64,
    broke_off: bool,
    fault: Option<Fault>,
}

impl Failure {
    fn unavailable(&self) -> Unavailable {
        Unavailable {
            fault: self.fault.clone(),
            ..Unavailable::from(self.why.clone())
        }
    }

    /// Whether this failure still answers a load for `token` at `now`, without asking the server.
    fn stands(&self, token: u64, wait: Duration, now: Instant) -> bool {
        let wait = if self.broke_off { RETRY_LATER } else { wait };
        self.token == token && now.saturating_duration_since(self.at) < wait
    }
}

fn token_key(token: Option<&str>) -> u64 {
    let mut h = DefaultHasher::new();
    token.hash(&mut h);
    h.finish()
}

static STATE: Mutex<State> = Mutex::new(State::Idle);
static CHANGED: Condvar = Condvar::new();
static REFRESHES: Mutex<Option<HashMap<u64, Refresh>>> = Mutex::new(None);
static NEXT_REF: AtomicU64 = AtomicU64::new(1);
static SAVED_COPY: AtomicBool = AtomicBool::new(false);
/// Whether the server offers a newer module than the loaded one.
pub static NEWER: Watch = Watch::new(MODULE, MODULE_ABI);
static KNOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn loaded() -> Result<Arc<Library>, String> {
    match &*lock(&STATE) {
        State::Loaded(library) => Ok(library.clone()),
        _ => Err("the session module isn't loaded".to_owned()),
    }
}

/// Whether [`load`] has succeeded in this process.
pub fn is_loaded() -> bool {
    matches!(&*lock(&STATE), State::Loaded(_))
}

/// Whether the loaded module is the cached copy because the server's could not be had, so it may be an older one.
pub fn saved_copy() -> bool {
    is_loaded() && SAVED_COPY.load(Ordering::Relaxed)
}

/// Why the last [`load`] failed; `None` when it succeeded or never ran.
pub fn unavailable() -> Option<Unavailable> {
    match &*lock(&STATE) {
        State::Failed(f) => Some(f.unavailable()),
        _ => None,
    }
}

fn answer(request: &Value, data: &Path) -> Result<Value, String> {
    match request.get("op").and_then(Value::as_str) {
        Some("usage") => Ok(json!(usage::enabled(data))),
        Some("local.refresh") => {
            let id = request.get("ref").and_then(Value::as_u64).unwrap_or(0);
            let refresh = lock(&REFRESHES).as_ref().and_then(|r| r.get(&id).cloned());
            let local = refresh
                .and_then(|r| r())
                .ok_or("this player's content couldn't be read")?;
            serde_json::to_value(local).map_err(|e| e.to_string())
        }
        other => Err(format!(
            "the launcher has no answer for `{}`",
            other.unwrap_or("?")
        )),
    }
}

/// Makes the session module ready: fetched and verified (or the cached copy), then loaded once for this
/// process. `token` is the signed-in session, when there is one. The error is the sentence to show. A load
/// another thread already runs is waited for instead of started twice; nothing else waits on a load. A load
/// that failed less than [`RETRY_SOON`] ago with the same `token` is answered with that failure, one whose download
/// broke off for [`RETRY_LATER`] unless [`forget_failure`] is called.
pub fn load(data: &Path, token: Option<&str>) -> Result<(), Unavailable> {
    let key = token_key(token);
    {
        let mut state = lock(&STATE);
        loop {
            match &*state {
                State::Loaded(_) => return Ok(()),
                State::Loading => state = CHANGED.wait(state).unwrap_or_else(|e| e.into_inner()),
                State::Failed(f) if f.stands(key, RETRY_SOON, Instant::now()) => {
                    return Err(f.unavailable());
                }
                State::Idle | State::Failed(_) => break,
            }
        }
        *state = State::Loading;
    }
    if let Some(token) = token {
        know_secret(token);
    }
    let opened = open(data, token);
    let mut note = None;
    let mut state = lock(&STATE);
    let result = match opened {
        Ok((library, version, fallback)) => {
            *state = State::Loaded(Arc::new(library));
            SAVED_COPY.store(fallback.is_some(), Ordering::Relaxed);
            note = Some(match fallback {
                None => format!("module {MODULE}: {version}"),
                Some(why) => format!(
                    "module {MODULE}: the server's copy could not be had ({why}); using the cached copy {version}"
                ),
            });
            Ok(())
        }
        Err(e) => {
            *state = State::Failed(Failure {
                why: e.why.clone(),
                at: Instant::now(),
                token: key,
                broke_off: e.broke_off,
                fault: e.fault.clone(),
            });
            Err(e)
        }
    };
    drop(state);
    CHANGED.notify_all();
    if let Some(note) = note {
        line(note);
        remember_launch_env(data);
    }
    result
}

/// Opens the module; with it its version and, when it is the cached copy, why the server's could not be had.
fn open(data: &Path, token: Option<&str>) -> Result<(Library, String, Option<String>), Unavailable> {
    let api = Api::new(token.unwrap_or_default());
    let module = modules::ensure(data, &api, MODULE, modules::platform(), MODULE_ABI, &|line| {
        eprintln!("{line}");
    })?;
    let config = json!({
        "data": data,
        "server": api.server(),
        "launcher": crate::updates::release::current_version().to_string(),
        "module": module.version,
    });
    let root = data.to_path_buf();
    let hooks = Hooks {
        call: Box::new(move |request| answer(request, &root)),
        notify: Box::new(|_| {}),
    };
    let library = Library::open(&module, MODULE_ABI, &config, hooks).map_err(Unavailable::from)?;
    NEWER.loaded(&module);
    Ok((library, module.version, module.fallback))
}

/// Starts [`load`] on its own thread unless the module is loaded, a load is running, or a load with the same
/// `token` failed less than [`RETRY_LATER`] ago. Returns at once.
pub fn load_in_background(data: &Path, token: &str) {
    match &*lock(&STATE) {
        State::Loaded(_) | State::Loading => return,
        State::Failed(f) if f.stands(token_key(Some(token)), RETRY_LATER, Instant::now()) => return,
        State::Idle | State::Failed(_) => {}
    }
    let (data, token) = (data.to_path_buf(), token.to_owned());
    std::thread::Builder::new()
        .name("session-module".into())
        .spawn(move || {
            if let Err(e) = load(&data, Some(&token)) {
                eprintln!("session module: not loaded: {e}");
            }
        })
        .ok();
}

/// Whether the last [`load`] failed because the download broke off.
pub fn broke_off() -> bool {
    matches!(&*lock(&STATE), State::Failed(f) if f.broke_off)
}

/// Forgets a failed load, so the next one asks the server whatever the wait: for an account that just gained
/// access, and for a player who asks to try again.
pub fn forget_failure() {
    let mut state = lock(&STATE);
    if matches!(&*state, State::Failed(_)) {
        *state = State::Idle;
    }
}

/// Waits up to `limit` for a load that is running now; returns at once when none is.
fn settle(limit: Duration) {
    let deadline = Instant::now() + limit;
    let mut state = lock(&STATE);
    while matches!(&*state, State::Loading) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        state = CHANGED
            .wait_timeout(state, left)
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
}

fn call(op: &str, args: Value) -> Result<Value, String> {
    loaded()?.call(op, args)
}

fn read<T: serde::de::DeserializeOwned>(op: &str, args: Value) -> Result<T, String> {
    serde_json::from_value(call(op, args)?)
        .map_err(|e| format!("the answer to `{op}` is not what the launcher reads: {e}"))
}

/// The public sessions, for the signed-in session `token`.
pub fn rooms(token: &str) -> Result<Vec<RoomSummary>, String> {
    read("rooms.list", json!({ "token": token }))
}

/// The signed-in player's 2-player careers. A module from before career rooms has no such request and a server
/// from before them has no such list: both answer with an error, which is how the launcher tells.
pub fn careers(token: &str) -> Result<Vec<Career>, String> {
    read("careers.list", json!({ "token": token })).map(listed_careers)
}

/// The careers of a `careers.list` answer. An entry that doesn't read is left out.
fn listed_careers(listed: Vec<Value>) -> Vec<Career> {
    listed
        .into_iter()
        .filter_map(|career| serde_json::from_value(career).ok())
        .collect()
}

/// The room server's verdict on a career set made from `candidates`: what it uses and what it leaves out.
pub fn check_set(token: &str, candidates: &[SetCandidate]) -> Result<SetVerdict, String> {
    read(
        "careers.check",
        json!({ "token": token, "candidates": candidates }),
    )
}

/// Records a new set for the saved career `career_id` from `candidates`, or with `dry_run` only says what it
/// would be. The room server refuses anyone but the player who started it, and a career a room has open.
pub fn update_set(
    token: &str,
    career_id: &str,
    candidates: &[SetCandidate],
    dry_run: bool,
) -> Result<SetUpdate, String> {
    read(
        "careers.update_addons",
        json!({ "token": token, "career_id": career_id, "candidates": candidates, "dry_run": dry_run }),
    )
}

/// The set of the saved career `career_id` as the candidates that make it again, each at its recorded version,
/// or `None` for a career from before sets.
pub fn career_set(token: &str, career_id: &str) -> Result<Option<Vec<SetCandidate>>, String> {
    career_addons(token, career_id).map(|(set, _)| set)
}

/// [`career_set`], with whether every row those addons add has the id it keeps in the career. `None` when the room
/// server doesn't know: it doesn't keep ids for addons that joined later, or the career was played before it kept any.
pub fn career_addons(
    token: &str,
    career_id: &str,
) -> Result<(Option<Vec<SetCandidate>>, Option<bool>), String> {
    let career: Value = Api::new(token)
        .get_json(&format!("/v1/mp/careers/{career_id}"))
        .map_err(|e| e.message)?;
    let set = match career.pointer("/addons/set") {
        None | Some(Value::Null) => None,
        Some(set) => serde_json::from_value(set.clone())
            .map(Some)
            .map_err(|e| format!("the room server's set for career {career_id} doesn't read: {e}"))?,
    };
    Ok((set, career["ids_fixed"].as_bool()))
}

/// The newest copy of the saved career `career_id`'s addon shared state as the room server answers it, its
/// `data` the base64 of `{addon: {version, data}}`, or `None` while the career has none.
pub fn career_shared(token: &str, career_id: &str) -> Result<Option<Value>, String> {
    match Api::new(token).get_json(&format!("/v1/mp/careers/{career_id}/live")) {
        Ok(answer) => Ok(Some(answer)),
        Err(e) if e.status == 404 => Ok(None),
        Err(e) => Err(e.message),
    }
}

/// What the room server lists to an account that may play career rooms.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoomListing {
    /// The addons the Addon Browser holds for career rooms only, with download links of their own.
    pub addons: Vec<Addon>,
    /// The Addon Browser's addons the room server marks for career rooms, beside the ones whose `swofty.json`
    /// says so. A room server from before the marks lists none.
    pub marked: BTreeSet<String>,
}

/// [`RoomListing`] for the signed-in `token`.
pub fn room_listing(token: &str) -> Result<RoomListing, String> {
    let listed: Value = Api::new(token)
        .get_json("/v1/mp/coop/addons?game=f1_25")
        .map_err(|e| e.message)?;
    read_room_listing(&listed).ok_or_else(|| "the room server's addon list doesn't read".to_owned())
}

fn read_room_listing(listed: &Value) -> Option<RoomListing> {
    let addons = catalog::parse(&listed.to_string())?;
    let marked = listed["marked"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    Some(RoomListing { addons, marked })
}

/// The addons of [`room_listing`].
pub fn room_addons(token: &str) -> Result<Vec<Addon>, String> {
    room_listing(token).map(|listed| listed.addons)
}

/// Deletes a career the signed-in player started. The server refuses anyone else, and the error is its sentence.
pub fn delete_career(token: &str, career_id: &str) -> Result<(), String> {
    call(
        "careers.delete",
        json!({ "token": token, "career_id": career_id }),
    )
    .map(|_| ())
}

/// The batches of edits the room server holds for a career, for any of its members.
pub fn career_edits(token: &str, career_id: &str) -> Result<CareerEdits, String> {
    read(
        "careers.cme.list",
        json!({ "token": token, "career_id": career_id }),
    )
}

/// Queues `ops` for the career's next load, made over its save `base_version`, and answers the batch's number. The
/// room server takes them from the player who started the career only, and refuses them when the career was saved
/// since `base_version`; the error is its sentence.
pub fn queue_career_edits(
    token: &str,
    career_id: &str,
    base_version: u64,
    ops: &[EditOp],
) -> Result<u64, String> {
    let answer = call(
        "careers.cme.add",
        json!({ "token": token, "career_id": career_id, "base_version": base_version, "ops": ops }),
    )?;
    answer["seq"]
        .as_u64()
        .ok_or_else(|| "the room server didn't say which batch it queued".to_owned())
}

/// Drops a batch no game has applied yet. The room server takes this from the player who started the career only.
pub fn drop_career_edits(token: &str, career_id: &str, seq: u64) -> Result<(), String> {
    call(
        "careers.cme.drop",
        json!({ "token": token, "career_id": career_id, "seq": seq }),
    )
    .map(|_| ())
}

/// What the game last reported; with `ask`, the game is asked when it has reported nothing.
pub fn game_status(game_dir: &Path, ask: bool) -> Option<GameStatus> {
    read("game.status", json!({ "game_dir": game_dir, "ask": ask })).ok()
}

/// Drops the game's last report, before a game is started.
pub fn forget_status(game_dir: &Path) {
    call("game.forget_status", json!({ "game_dir": game_dir })).ok();
}

/// The file the running game's core looks for under its launch cover, in the game folder.
pub const SHOW_GAME_FILE: &str = "swofty/show_game";

/// Asks the running game to lift its launch cover, so the player sees its own menus.
pub fn show_game(game_dir: &Path) -> std::io::Result<()> {
    std::fs::write(game_dir.join(SHOW_GAME_FILE), "")
}

/// The environment a game started for sessions gets; empty while the module isn't loaded.
pub fn launch_env(for_session: bool) -> Vec<(String, String)> {
    read("launch.env", json!({ "room": for_session })).unwrap_or_default()
}

/// Where the last environment the module gave is kept, under the data folder.
const LAUNCH_ENV_FILE: &str = "state/session-env.json";
/// The environment a game was started with before the module named it; used until the module has been
/// loaded once on this machine.
const FIRST_LAUNCH_ENV: [(&str, &str); 4] = [
    ("SWOFTY_NETPLAY", "armed"),
    ("SWOFTY_NET_TRACE", "1"),
    ("SWOFTY_NET_TRACE_CAP_KB", "16384"),
    ("SWOFTY_GAME_LOG_CHANNELS", "default,NETWORK*:info,SSL*:info"),
];

fn remember_launch_env(data: &Path) -> Option<Vec<(String, String)>> {
    let env = launch_env(false);
    if env.is_empty() {
        return None;
    }
    let file = data.join(LAUNCH_ENV_FILE);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    std::fs::write(file, json!(env).to_string()).ok();
    Some(env)
}

/// The value of [`LAUNCH_ENV`] for a game started now. Never waits on the network: a load that is
/// already running is given up to `wait`; with the module loaded the environment is the module's;
/// otherwise it is the one the module last gave on this machine, or the first-launch one.
pub fn launch_env_value(data: &Path, wait: Duration) -> String {
    settle(wait);
    let env = is_loaded()
        .then(|| remember_launch_env(data))
        .flatten()
        .or_else(|| {
            let text = std::fs::read_to_string(data.join(LAUNCH_ENV_FILE)).ok()?;
            Some(parse_launch_env(&text)).filter(|env| !env.is_empty())
        })
        .unwrap_or_else(|| {
            FIRST_LAUNCH_ENV
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect()
        });
    json!(env).to_string()
}

/// The pairs a [`LAUNCH_ENV`] value carries.
pub fn parse_launch_env(value: &str) -> Vec<(String, String)> {
    serde_json::from_str(value).unwrap_or_default()
}

/// One line into the session log.
pub fn line(text: impl std::fmt::Display) {
    call("diag.line", json!({ "text": text.to_string() })).ok();
}

const REDACTED: &str = "[redacted]";
const TOKEN_MIN: usize = 20;
const KNOWN_MIN: usize = 6;

/// Names a secret this process holds (a sign-in token), so [`scrub`] replaces it wherever it appears.
pub fn know_secret(value: &str) {
    let mut known = lock(&KNOWN);
    if value.len() >= KNOWN_MIN && !known.iter().any(|k| k == value) {
        known.push(value.to_owned());
    }
}

fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-')
}

/// Whether `word` looks like a credential rather than a name, a path or a digest: long, with digits and
/// both letter cases. Lower-case hex digests and plain words stay readable.
fn token_like(word: &str) -> bool {
    word.len() >= TOKEN_MIN
        && word.bytes().any(|b| b.is_ascii_digit())
        && word.bytes().any(|b| b.is_ascii_uppercase())
        && word.bytes().any(|b| b.is_ascii_lowercase())
        && word.bytes().filter(|b| *b == b'/').count() <= 3
}

fn redact_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let start = rest.find(token_char).unwrap_or(rest.len());
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(|c| !token_char(c)).unwrap_or(rest.len());
        let word = &rest[..end];
        out.push_str(if token_like(word) { REDACTED } else { word });
        rest = &rest[end..];
    }
    out
}

/// `text` safe to send: the secrets the module registered (when it is loaded), the ones this process
/// named with [`know_secret`], and anything that looks like a credential are replaced. Works without the
/// module, for files an earlier run wrote.
pub fn scrub(text: &str) -> String {
    let mut text = read::<String>("diag.scrub", json!({ "text": text })).unwrap_or_else(|_| text.to_owned());
    for secret in lock(&KNOWN).iter() {
        if text.contains(secret.as_str()) {
            text = text.replace(secret.as_str(), REDACTED);
        }
    }
    redact_tokens(&text)
}

/// [`scrub`] for a JSON document: values under secret-looking names are replaced as well.
pub fn scrub_json(text: &str) -> String {
    match serde_json::from_str::<Value>(text) {
        Ok(mut doc) => {
            crate::diagnostics::send_logs::redact_json(&mut doc);
            scrub(&serde_json::to_string_pretty(&doc).unwrap_or_default())
        }
        Err(_) => scrub(text),
    }
}

/// The running session's state for a sent logs bundle, secrets redacted.
pub fn snapshot() -> Option<Value> {
    let mut doc = call("session.snapshot", Value::Null)
        .ok()
        .filter(|v| !v.is_null())?;
    crate::diagnostics::send_logs::redact_json(&mut doc);
    Some(doc)
}

/// The newest `n` comparisons a session saved, newest first.
pub fn newest_prints(data_root: &Path, n: usize) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(data_root.join(PRINTS_DIR)) else {
        return Vec::new();
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(|e| {
            let path = e.ok()?.path();
            let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
            (path.extension()? == "json").then_some((modified, path))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    files.into_iter().take(n).map(|(_, p)| p).collect()
}

/// What this player's profile plays, as the module compares it with the host's.
#[derive(Debug, Clone, Serialize)]
pub struct Local {
    pub fingerprint: Fingerprint,
    /// Each addon's category, by id.
    pub categories: BTreeMap<String, String>,
    /// The Addon Browser's cached listing.
    pub catalog: Vec<Addon>,
    /// Each built addon's read paths, by id, in its detail's read order. The fingerprint leaves them out;
    /// the module puts them back to name a file that differs.
    pub read_paths: BTreeMap<String, Vec<String>>,
}

impl Local {
    pub fn new(fingerprint: Fingerprint, categories: BTreeMap<String, String>, catalog: Vec<Addon>) -> Self {
        let read_paths = fingerprint
            .addons
            .iter()
            .filter_map(|a| Some((a.id.clone(), a.detail.as_ref()?.paths.clone())))
            .filter(|(_, paths)| !paths.is_empty())
            .collect();
        Self {
            fingerprint,
            categories,
            catalog,
            read_paths,
        }
    }

    /// The fingerprint of `profile` on the game `game`, with the cached Addon Browser listing.
    pub fn read(store: &Store, profile: &Profile, game: &Game) -> crate::Result<Local> {
        Self::comparing(store, profile, game, &profile.compared, &ReadWatch::default())
    }

    /// [`Local::read`], with the cosmetic addons `compared` names in the fingerprint. `watch` says how far it has
    /// read the addon files, and can stop it.
    pub fn comparing(
        store: &Store,
        profile: &Profile,
        game: &Game,
        compared: &[String],
        watch: &ReadWatch,
    ) -> crate::Result<Local> {
        let fingerprint =
            fingerprint::comparing(store, profile, &game.identity, game.version(), compared, watch)?;
        let installed = store.addons()?;
        let categories = fingerprint
            .addons
            .iter()
            .filter_map(|a| {
                let category = installed.get(&a.id)?.category?;
                let name = serde_json::to_value(category).ok()?.as_str()?.to_owned();
                Some((a.id.clone(), name))
            })
            .collect();
        let catalog = catalog::cached(&store.root).unwrap_or_default();
        Ok(Local::new(fingerprint, categories, catalog))
    }

    pub fn digest(&self) -> String {
        format!("sha256:{}", self.fingerprint.digest)
    }
}

/// What a session starts with.
pub struct Setup {
    pub token: String,
    pub game_dir: PathBuf,
    pub local: Local,
    /// The launcher starts the game for the session when the module asks ([`SessionState::launch`]).
    pub room_launch: bool,
    pub refresh: Option<Refresh>,
}

impl Setup {
    pub fn new(token: &str, game_dir: &Path, local: Local) -> Self {
        Self {
            token: token.to_owned(),
            game_dir: game_dir.to_path_buf(),
            local,
            room_launch: false,
            refresh: None,
        }
    }
}

/// The state a `session.state` answer carries, with its progress, problem and steps; `None` when its state doesn't
/// read.
pub fn state_of(doc: Value) -> Option<SessionState> {
    View::read(doc).map(|v| v.state)
}

struct View {
    state: SessionState,
    fix_plan: Vec<FixStep>,
    /// The host's addons; `None` before the host's fingerprint arrived, when hosting, or from a module older
    /// than it.
    host_print: Option<HostPrint>,
    finished: bool,
}

impl View {
    /// Reads a `session.state` answer; `None` when its state doesn't read. Steps that don't read leave the
    /// state without steps.
    fn read(mut doc: Value) -> Option<View> {
        let mut take = |key: &str| doc.get_mut(key).map(Value::take).unwrap_or(Value::Null);
        let mut state: SessionState = serde_json::from_value(take("state")).ok()?;
        state.progress = serde_json::from_value(take("progress")).ok();
        state.problem = serde_json::from_value(take("problem")).ok().flatten();
        state.steps = serde_json::from_value(take("steps")).unwrap_or_default();
        let fix_plan = serde_json::from_value(take("fix_plan")).unwrap_or_default();
        let host_print = serde_json::from_value(take("host_print")).ok().flatten();
        let finished = take("finished").as_bool().unwrap_or(false);
        Some(View {
            state,
            fix_plan,
            host_print,
            finished,
        })
    }
}

const HOST_AGAIN: &str = "session.host";

/// Whether a start failed because the module is older than [`Session::host_again`].
pub fn cant_host_again(why: &str) -> bool {
    why == format!("this module has no op `{HOST_AGAIN}`")
}

/// One session in the module. Dropping it leaves the session, unless the launcher is crashing: a host can go back to
/// a room that wasn't left.
pub struct Session {
    game_dir: PathBuf,
    library: Arc<Library>,
    id: u64,
    refresh: u64,
    last: Mutex<View>,
}

impl Session {
    /// The install whose mailbox and addon profile this session monitors.
    pub fn game_dir(&self) -> &Path {
        &self.game_dir
    }

    pub fn create(setup: Setup, settings: &RoomSettings) -> Result<Session, String> {
        Self::start("session.create", setup, json!({ "settings": settings }))
    }

    pub fn join(setup: Setup, code: &str) -> Result<Session, String> {
        Self::start("session.join", setup, json!({ "code": code.trim() }))
    }

    /// Goes on hosting this player's own room after the launcher started again. A module from before this refuses
    /// with [`cant_host_again`].
    pub fn host_again(setup: Setup, code: &str) -> Result<Session, String> {
        Self::start(HOST_AGAIN, setup, json!({ "code": code.trim() }))
    }

    fn start(op: &str, setup: Setup, mut args: Value) -> Result<Session, String> {
        let library = loaded()?;
        know_secret(&setup.token);
        let refresh = NEXT_REF.fetch_add(1, Ordering::Relaxed);
        if let Some(f) = setup.refresh {
            lock(&REFRESHES)
                .get_or_insert_with(HashMap::new)
                .insert(refresh, f);
        }
        args["token"] = json!(setup.token);
        args["game_dir"] = json!(setup.game_dir);
        args["local"] = serde_json::to_value(&setup.local).map_err(|e| e.to_string())?;
        args["room_launch"] = json!(setup.room_launch);
        args["ref"] = json!(refresh);
        let started = library.call(op, args).inspect_err(|_| {
            if let Some(r) = lock(&REFRESHES).as_mut() {
                r.remove(&refresh);
            }
        })?;
        let id = started
            .get("session")
            .and_then(Value::as_u64)
            .ok_or("the module named no session")?;
        Ok(Session {
            game_dir: setup.game_dir,
            library,
            id,
            refresh,
            last: Mutex::new(View {
                state: SessionState::new(op != "session.join"),
                fix_plan: Vec::new(),
                host_print: None,
                finished: false,
            }),
        })
    }

    fn send(&self, op: &str, mut args: Value) -> Result<Value, String> {
        args["session"] = json!(self.id);
        self.library.call(op, args)
    }

    fn poll(&self) -> MutexGuard<'_, View> {
        let mut last = lock(&self.last);
        if let Some(view) = self.send("session.state", json!({})).ok().and_then(View::read) {
            *last = view;
        }
        last
    }

    /// The session's state now; the last one read when the module doesn't answer.
    pub fn state(&self) -> SessionState {
        self.poll().state.clone()
    }

    pub fn fix_plan(&self) -> Vec<FixStep> {
        self.poll().fix_plan.clone()
    }

    /// The host's addons, once the host's fingerprint arrived; `None` when hosting or from an older module.
    pub fn host_print(&self) -> Option<HostPrint> {
        self.poll().host_print.clone()
    }

    pub fn is_finished(&self) -> bool {
        self.poll().finished
    }

    pub fn mark_race(&self, started: bool) {
        self.send("session.mark_race", json!({ "started": started })).ok();
    }

    pub fn retry(&self) {
        self.send("session.retry", json!({})).ok();
    }

    pub fn reconnect_relay(&self) {
        self.send("session.reconnect_relay", json!({})).ok();
    }

    pub fn update_local(&self, local: &Local) {
        self.send("session.update_local", json!({ "local": local })).ok();
    }

    /// Play was pressed for the room and the game is being built; [`Session::game_started`] follows once it
    /// runs. A module that doesn't know `building` counts the build as the game's start, as before.
    pub fn launched(&self) {
        self.send("session.launched", json!({ "building": true })).ok();
    }

    /// The game launched for the room runs. A module without the op answers that it has none, which changes
    /// nothing.
    pub fn game_started(&self) {
        self.send("session.game_started", json!({})).ok();
    }

    pub fn launch_failed(&self, why: &str) {
        self.send("session.launch_failed", json!({ "why": why })).ok();
    }

    /// Tells the session how the game it ran ended, as the launcher judged it. A module without the op answers
    /// that it has none, which changes nothing.
    pub fn game_exited(&self, exit_code: Option<i32>, stopped_by_launcher: bool, crashed: bool) {
        let mut args = json!({ "stopped_by_launcher": stopped_by_launcher, "crashed": crashed });
        if let Some(code) = exit_code {
            args["exit_code"] = json!(code);
        }
        self.send("session.game_exited", args).ok();
    }

    pub fn leave(&self) {
        self.send("session.leave", json!({})).ok();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        self.leave();
        self.send("session.close", json!({})).ok();
        if let Some(r) = lock(&REFRESHES).as_mut() {
            r.remove(&self.refresh);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_room_listing_reads_its_addons_and_marks() {
        let version = json!({"version": "0.1.0", "size": 1, "sha256": "ab", "url": "https://x/d?sig=1"});
        let listed = read_room_listing(&json!({
            "addons": [{"id": "a.room", "name": "R", "coop_only": true, "latest": version}],
            "marked": ["a.season", "a.season-real", 7, "a.season"],
        }))
        .unwrap();
        assert_eq!(listed.addons.len(), 1);
        assert!(listed.addons[0].coop_only);
        assert_eq!(
            listed.marked.iter().collect::<Vec<_>>(),
            ["a.season", "a.season-real"]
        );
        let before = read_room_listing(&json!({"addons": []})).unwrap();
        assert!(before.addons.is_empty() && before.marked.is_empty());
        assert!(read_room_listing(&json!({"marked": []})).is_none());
    }

    #[test]
    fn a_failed_load_stands_for_its_sign_in_until_the_wait_is_over() {
        let at = Instant::now();
        let failed = Failure {
            why: "needs the beta role".into(),
            at,
            token: token_key(Some("one")),
            broke_off: false,
            fault: None,
        };
        let one = token_key(Some("one"));
        assert!(failed.stands(one, RETRY_LATER, at + Duration::from_secs(10)));
        assert!(failed.stands(one, RETRY_SOON, at + Duration::from_secs(29)));
        assert!(!failed.stands(one, RETRY_SOON, at + RETRY_SOON));
        assert!(!failed.stands(one, RETRY_LATER, at + RETRY_LATER));
        assert!(!failed.stands(token_key(Some("two")), RETRY_LATER, at));
        assert!(!failed.stands(token_key(None), RETRY_LATER, at));
        assert!(RETRY_LATER >= Duration::from_secs(600));
        let broke_off = Failure {
            broke_off: true,
            ..failed
        };
        assert!(broke_off.stands(one, RETRY_SOON, at + RETRY_LATER - Duration::from_secs(1)));
        assert!(!broke_off.stands(one, RETRY_SOON, at + RETRY_LATER));
    }

    #[test]
    fn the_local_document_carries_the_read_paths_the_fingerprint_leaves_out() {
        use super::fingerprint::{AddonPrint, Detail, Source};
        let print = |id: &str, paths: &[&str]| AddonPrint {
            id: id.into(),
            name: id.into(),
            version: semver::Version::new(1, 0, 0),
            source: Source::Built("a".repeat(64)),
            registry: None,
            content: None,
            inputs: None,
            order: Some(0),
            detail: Some(Detail {
                read_count: paths.len(),
                paths: paths.iter().map(|p| (*p).into()).collect(),
                ..Detail::default()
            }),
            stat_ids: BTreeMap::new(),
        };
        let game = crate::game_folder::baseline::Identity {
            build_id: "25251167".into(),
            exe_sha256: "a".repeat(64),
        };
        let f = Fingerprint::new(
            game,
            None,
            vec![print("t.cars", &["a.erp", "t.other:b.erp"]), print("t.none", &[])],
            BTreeMap::new(),
            None,
        );
        let doc = serde_json::to_value(Local::new(f, BTreeMap::new(), Vec::new())).unwrap();
        assert_eq!(doc["read_paths"], json!({ "t.cars": ["a.erp", "t.other:b.erp"] }));
        assert!(doc.pointer("/fingerprint/addons/0/detail/paths").is_none());
    }

    #[test]
    fn only_a_module_without_the_op_cant_host_again() {
        assert!(cant_host_again("this module has no op `session.host`"));
        assert!(!cant_host_again("this module has no op `session.join`"));
        assert!(!cant_host_again("the request has no `code`"));
    }

    #[test]
    fn a_game_started_without_the_module_gets_the_last_environment_or_the_first_launch_one() {
        let data = std::env::temp_dir().join(format!("swofty-session-env-{}", std::process::id()));
        std::fs::create_dir_all(data.join("state")).unwrap();
        let started = Instant::now();
        let first = parse_launch_env(&launch_env_value(&data, Duration::from_secs(5)));
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "nothing is loading, so nothing is waited for"
        );
        assert_eq!(first.len(), FIRST_LAUNCH_ENV.len());
        assert_eq!(first[0], ("SWOFTY_NETPLAY".to_owned(), "armed".to_owned()));
        std::fs::write(data.join(LAUNCH_ENV_FILE), r#"[["A","1"],["B","2"]]"#).unwrap();
        let kept = parse_launch_env(&launch_env_value(&data, Duration::ZERO));
        assert_eq!(
            kept,
            [("A".to_owned(), "1".to_owned()), ("B".to_owned(), "2".to_owned())]
        );
        std::fs::write(data.join(LAUNCH_ENV_FILE), "not json").unwrap();
        assert_eq!(parse_launch_env(&launch_env_value(&data, Duration::ZERO)), first);
        std::fs::remove_dir_all(&data).ok();
    }

    fn state_doc() -> Value {
        let state = serde_json::to_value(SessionState::new(false)).unwrap();
        json!({
            "state": state,
            "progress": {"step": "connecting", "label": "Connecting", "percent": 40},
            "problem": {"text": "Max can't be reached.", "retry": true},
            "fix_plan": [],
            "finished": false,
        })
    }

    #[test]
    fn the_hosts_addons_read_beside_the_state_and_are_none_from_an_older_module() {
        assert!(View::read(state_doc()).unwrap().host_print.is_none());
        let mut doc = state_doc();
        doc["host_print"] = json!({
            "digest": "sha256:ab", "launcher": "1.10.14", "exe_sha256": "cd", "dlc": null,
            "addons": [{"id": "x.a", "name": "A", "version": "1.2.0", "registry": "ef", "order": 0,
                        "builtin": false, "new_field": 1}],
            "options": {"x.a": {"laps": 5}},
        });
        let host = View::read(doc).unwrap().host_print.unwrap();
        assert_eq!(host.addons[0].version, semver::Version::new(1, 2, 0));
        assert_eq!(host.addons[0].order, Some(0));
        assert_eq!(host.options["x.a"]["laps"], json!(5));
        let mut odd = state_doc();
        odd["host_print"] = json!("not a print");
        let view = View::read(odd).expect("a host print that doesn't read leaves the state readable");
        assert!(view.host_print.is_none());
    }

    #[test]
    fn a_state_from_a_module_without_steps_reads_as_before() {
        let view = View::read(state_doc()).unwrap();
        assert!(view.state.steps.is_empty());
        assert_eq!(view.state.step().percent, 40);
        assert!(view.state.problem.as_ref().is_some_and(|p| p.retry));
        assert!(!view.finished);
        assert!(View::read(json!({"state": "not a state"})).is_none());
    }

    #[test]
    fn steps_read_beside_the_state() {
        use super::super::types::StepState;
        let steps = json!([
            {"id": "account", "state": "done"},
            {"id": "addons", "state": "done", "warning": true,
             "problem": {"code": "addons_differ", "text": "Timing HUD doesn't match the host's.", "retry": false}},
            {"id": "network", "state": "failed", "detail": "couldn't reach the relay: timed out",
             "problem": {"code": "relay_unreachable", "text": "Couldn't reach the relay.", "retry": true,
                         "fix_plan": null}},
            {"id": "lobby", "state": "pending"},
            {"id": "voice", "state": "warming_up"},
        ]);
        let mut doc = state_doc();
        doc["steps"] = steps.clone();
        let view = View::read(doc).unwrap();
        let read: Vec<(&str, StepState)> = view
            .state
            .steps
            .iter()
            .map(|s| (s.id.as_str(), s.state))
            .collect();
        assert_eq!(
            read,
            [
                ("account", StepState::Done),
                ("addons", StepState::Done),
                ("network", StepState::Failed),
                ("lobby", StepState::Pending),
                ("voice", StepState::Unknown),
            ]
        );
        assert!(view.state.steps[1].warns());
        assert!(!view.state.steps[2].warns(), "a failed step stops the session");
        let problem = view.state.steps[2].problem.as_ref().unwrap();
        assert_eq!(problem.code, "relay_unreachable");
        assert_eq!(problem.retry, Some(true));
        assert!(problem.fix_plan.is_empty());

        let mut inside = state_doc();
        inside["state"]["steps"] = steps;
        assert!(
            View::read(inside).unwrap().state.steps.is_empty(),
            "the module sends steps beside the state"
        );

        let mut broken = state_doc();
        broken["steps"] = json!([{"state": "done"}]);
        let view = View::read(broken).expect("steps that don't read leave the state readable");
        assert!(view.state.steps.is_empty());
    }

    #[test]
    fn a_race_room_is_asked_for_as_before_and_a_career_room_names_its_mode_and_career() {
        use super::super::types::{CAREER_PLAYERS, RoomMode};
        let race = RoomSettings {
            name: Some("Sunday league".into()),
            ..RoomSettings::default()
        };
        assert_eq!(
            serde_json::to_value(&race).unwrap(),
            json!({"name": "Sunday league", "public": true, "max_members": 10, "category": "f1-2026"}),
            "a module from before career rooms reads these settings"
        );
        let new = RoomSettings::career(Some("Co-op".into()), None);
        assert_eq!(
            serde_json::to_value(&new).unwrap(),
            json!({"name": "Co-op", "public": false, "max_members": 2, "category": "f1-2026", "mode": "career"})
        );
        assert_eq!(new.max_members, CAREER_PLAYERS);
        let resumed = serde_json::to_value(RoomSettings::career(None, Some("4411".into()))).unwrap();
        assert_eq!(resumed["career_id"], json!("4411"));
        assert_eq!(resumed["mode"], json!("career"));
        assert_eq!(resumed["public"], json!(false), "a career room is never listed");
        let read: RoomSettings = serde_json::from_value(serde_json::to_value(&race).unwrap()).unwrap();
        assert_eq!((read.mode, read.career_id), (RoomMode::Race, None));
    }

    #[test]
    fn a_new_career_room_sends_its_kind_setup_and_candidates_and_reads_the_rooms_terms() {
        use super::super::types::{Career, CareerKind, LaunchAsk, SetCandidate};
        let candidate = SetCandidate {
            id: "x.season".into(),
            name: "Season".into(),
            version: "1.2.0".into(),
            registry: Some("a".repeat(64)),
            builtin: false,
            cosmetic: false,
            order: Some(1),
            options: None,
        };
        let new = RoomSettings::new_career(
            Some("Co-op".into()),
            CareerKind::Progressive,
            Some(json!({"start_year": 2012, "single_season": true})),
            vec![candidate],
        );
        let sent = serde_json::to_value(&new).unwrap();
        assert_eq!(sent["kind"], json!("progressive"));
        assert_eq!(sent["setup"]["start_year"], json!(2012));
        assert_eq!(
            sent["candidates"],
            json!([{"id": "x.season", "name": "Season", "version": "1.2.0", "registry": "a".repeat(64), "order": 1}])
        );
        assert!(sent.get("career_id").is_none());
        let resumed = serde_json::to_value(RoomSettings::career(None, Some("4411".into()))).unwrap();
        assert!(resumed.get("kind").is_none(), "a resume takes the career's kind");

        let listed: Career = serde_json::from_value(json!({
            "career_id": "4411", "created_at": 1, "updated_at": 2, "version": 3, "owner": "u1", "owned": true,
            "members": [], "room": null, "kind": "f1_2026", "setup": null,
            "addons": {"rev": 2, "digest": null, "count": 5, "left_out": 1}, "cme_pending": 0,
        }))
        .unwrap();
        assert_eq!(CareerKind::of(listed.kind.as_deref()), Some(CareerKind::F12026));
        assert_eq!(
            listed.addons.as_ref().map(|a| (a.rev, a.count, a.left_out)),
            Some((2, 5, 1))
        );
        let old: Career = serde_json::from_value(json!({
            "career_id": "4058973787346496", "created_at": 1, "updated_at": 2, "version": 3, "owner": "u1",
            "owned": true, "members": [], "room": null, "type": "standard_2025",
        }))
        .unwrap();
        assert_eq!(old.kind.as_deref(), Some("standard_2025"));
        assert_eq!(old.addons, None, "a career from before sets has none");
        assert_eq!(CareerKind::of(None), Some(CareerKind::Standard));

        let base = || {
            json!({"phase": {"phase": "in_lobby"}, "host": false, "members": [], "mismatches": [],
                   "lobby_connected": true, "content": {"host": null, "owns_f1_2026": {}}})
        };
        let mut state = base();
        state["career"] = json!({
            "kind": "progressive", "setup": null, "needs": null, "plan": true,
            "addons": {"rev": 1, "digest": null, "set": [{"id": "x.season", "name": "Season", "version": "1.2.0"}],
                       "left_out": [{"id": "x.seats", "name": "Seats", "version": "1.0.0", "why": "not_marked"},
                                    {"id": "x.moves", "name": "Moves", "version": "1.0.0", "why": "needs",
                                     "needs": ["x.team"], "needs_names": ["Team"]}],
                       "unavailable": []},
            "profile": {"rev": 1, "addons": [{"id": "x.season", "name": "Season", "version": "1.2.0",
                        "registry": null, "order": 0, "builtin": false}], "options": {}},
            "cosmetic": [], "problems": [{"member": "u2", "name": "Ana", "me": true, "lack": "addons_differ",
                         "text": "Ana needs Season 1.2.0"}], "refused": [],
        });
        state["launch"] = json!({
            "seq": 4, "id_addons": 0, "setting_addons": 0, "restart": false, "why": "for the room",
            "direct_start": "lobby", "profile": state["career"]["profile"].clone(),
        });
        let view = View::read(json!({ "state": state })).unwrap();
        let career = view.state.career.as_ref().expect("a career room's terms");
        assert_eq!(career.left_out(), ["x.seats", "x.moves"]);
        let moves = &career.addons.as_ref().unwrap().left_out[1];
        assert_eq!(
            (moves.needs.as_slice(), moves.needs_names.as_slice()),
            (["x.team".to_owned()].as_slice(), ["Team".to_owned()].as_slice())
        );
        assert_eq!(career.problems[0].text, "Ana needs Season 1.2.0");
        let ask: &LaunchAsk = view.state.launch.as_ref().unwrap();
        assert_eq!(ask.profile.as_ref().map(|p| p.rev), Some(1));
        let mut odd = base();
        odd["career"] = json!("not an object");
        let older = View::read(json!({ "state": odd })).unwrap();
        assert!(
            older.state.career.is_none(),
            "terms that don't read leave the state readable"
        );
    }

    #[test]
    fn a_room_reads_its_mode_and_career_and_is_a_race_room_without_them() {
        use super::super::types::{RoomInfo, RoomMode};
        let listed = |extra: Value| {
            let mut doc = json!({"code": "F1-7KQ2MX", "name": "Sunday league", "host": {"id": "u1", "name": "Ana"},
                                 "members": 1, "max_members": 2, "category": "f1-2026"});
            for (key, value) in extra.as_object().unwrap() {
                doc[key.as_str()] = value.clone();
            }
            serde_json::from_value::<RoomSummary>(doc).unwrap().mode
        };
        assert_eq!(
            listed(json!({})),
            RoomMode::Race,
            "a module from before career rooms"
        );
        assert_eq!(listed(json!({"mode": "race"})), RoomMode::Race);
        assert_eq!(listed(json!({"mode": "career"})), RoomMode::Career);
        assert_eq!(
            listed(json!({"mode": "league"})),
            RoomMode::Race,
            "a mode this launcher doesn't know"
        );
        assert_eq!(listed(json!({"mode": null})), RoomMode::Race);

        let room = |extra: Value| {
            let mut doc = json!({"code": "F1-7KQ2MX", "name": "Co-op", "public": false, "category": "f1-2026",
                                 "max_members": 2, "started": false, "host": "u1"});
            for (key, value) in extra.as_object().unwrap() {
                doc[key.as_str()] = value.clone();
            }
            serde_json::from_value::<RoomInfo>(doc).unwrap()
        };
        let old = room(json!({}));
        assert!(!old.is_career() && old.career_id.is_none());
        let new = room(json!({"mode": "career", "career_id": null}));
        assert!(new.is_career() && new.career_id.is_none());
        assert_eq!(
            room(json!({"mode": "career", "career_id": "4411"}))
                .career_id
                .as_deref(),
            Some("4411")
        );
        assert_eq!(
            room(json!({"mode": "career", "career_id": 4411}))
                .career_id
                .as_deref(),
            Some("4411"),
            "the game's own number"
        );
        assert_eq!(room(json!({"mode": "career", "career_id": ""})).career_id, None);
    }

    #[test]
    fn the_listed_careers_read_with_what_the_server_leaves_out_and_skip_what_does_not_read() {
        let careers = listed_careers(vec![
            json!({"career_id": "4411", "created_at": 1796000000, "updated_at": 1796700000,
                   "version": 12, "owner": "u1", "owned": true, "room": "F1-7KQ2MX", "type": "contracts",
                   "later": true,
                   "members": [{"user_id": "u1", "name": "Ana", "avatar": "https://a/1.png"},
                               {"user_id": "u2", "name": "Max"}]}),
            json!({"career_id": "7", "owner": "u2", "members": []}),
            json!({"owner": "u1"}),
            json!("not a career"),
        ]);
        assert_eq!(careers.len(), 2);
        let first = &careers[0];
        assert_eq!((first.career_id.as_str(), first.version), ("4411", 12));
        assert_eq!(first.kind.as_deref(), Some("contracts"));
        assert_eq!(first.room.as_deref(), Some("F1-7KQ2MX"));
        assert_eq!(first.members[1].name, "Max");
        assert_eq!(first.members[1].avatar, None);
        assert!(first.owned);
        let bare = &careers[1];
        assert_eq!(
            (bare.updated_at, bare.version, bare.kind.as_deref()),
            (0, 0, None)
        );
        assert!(bare.room.is_none() && bare.members.is_empty());
        assert!(!bare.owned, "a server that doesn't say");
    }

    #[test]
    fn a_warning_is_a_done_step_with_a_problem_marked_as_one() {
        use super::super::types::SessionStep;
        let step = |doc: Value| serde_json::from_value::<SessionStep>(doc).unwrap();
        let problem = json!({"code": "addons_differ", "text": "x", "retry": false});
        assert!(step(json!({"id": "addons", "state": "done", "warning": true, "problem": problem})).warns());
        let mut marked = problem.clone();
        marked["warning"] = json!(true);
        assert!(step(json!({"id": "addons", "state": "done", "problem": marked})).warns());
        assert!(!step(json!({"id": "addons", "state": "done", "problem": problem})).warns());
        assert!(!step(json!({"id": "addons", "state": "done", "warning": true})).warns());
    }

    #[test]
    fn credentials_are_replaced_and_names_paths_and_digests_stay() {
        let digest = "0f".repeat(32);
        let text = format!(
            "relay user 1731800000:u1 pass Zm9vYmFyMTIzNDU2Nzg5MGFiY2RlZg== at /mnt/work/F1/launcher-todo/x.json \
             print {digest} addon swofty.seasons-2014"
        );
        let out = scrub(&text);
        assert!(!out.contains("Zm9vYmFy"), "{out}");
        assert!(
            out.contains(&digest) && out.contains("swofty.seasons-2014") && out.contains("1731800000:u1")
        );
        assert!(out.contains("/mnt/work/F1/launcher-todo/x.json"), "{out}");
        let doc = scrub_json(r#"{"turn":{"credential":"abc","username":"1:u"},"n":3}"#);
        assert!(!doc.contains("abc") && doc.contains("1:u"), "{doc}");
    }
}
