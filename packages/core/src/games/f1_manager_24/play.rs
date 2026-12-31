//! Play for F1 Manager 2024: builds the addons on, applies the build to the copy's `~mods/`, where it stays between
//! sessions ([`super::applied`]), and starts the game: through Steam for a Steam copy, else its exe. The game Play
//! follows is the game's own `F1Manager24/Binaries/Win64/F1Manager24.exe`, which the root exe of the same name
//! starts.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use super::addons::{self, Store};
use super::applied::{self, Applied, Wanted};
use super::native;
use super::saves::look::Look;
use super::{bridge, build, tracks};
use crate::diagnostics::long_work;
use crate::game_folder::baseline::{sha256_file, sha256_opt};
use crate::games::detect::{EpicApp, epic_app_in, epic_dirs};
use crate::games::heroic::{self, HeroicApp};
use crate::games::{Followed, How, Note, Process, Relaunch, Serving, Setup, StaleLook, Started};
use crate::platform::ClientNote;
use crate::platform::steam::{self, GameInstall, client};
use crate::{Error, Result, io_err};

pub const APP_ID: u32 = 2_591_280;
/// The exe file name of both the root exe and the game's own.
pub const EXE: &str = "F1Manager24.exe";
/// The game's own exe in the copy, which the root exe starts.
pub const INNER_EXE: &str = "F1Manager24/Binaries/Win64/F1Manager24.exe";
/// How long Play waits for the game to start: on its first start Steam runs the game's install script, Proton makes
/// its prefix and the game activates before its own exe runs.
pub const FIND_TIMEOUT: Duration = Duration::from_secs(300);
/// How many times [`FIND_TIMEOUT`] Play waits in all: for a Steam copy while Steam still names the game as the app it is
/// starting, for an Epic Games copy while a room waits for the game, since nothing tells whether its store is still at it.
pub const LAUNCHING_TIMES: u32 = 3;
pub const SESSION_FILE: &str = "session.json";
/// What the options bridge answered during a session, in its folder.
pub const BRIDGE_LOG: &str = "bridge.log";
/// When set in a debug build, [`running`] sees no F1 Manager 2024 process, so a test of the CLI doesn't depend on the
/// games running on the computer it runs on. A release build never reads it: nothing turns its running check off.
pub const IGNORE_PROCESSES_ENV: &str = "SWOFTY_F1M_IGNORE_PROCESSES";

/// What [`tidy`] says when the game started while it built: the files stay as they were until the game closes.
pub const WAITS: &str =
    "F1 Manager 2024 started while the addons were being built; they apply when it closes";

const LAST_INPUTS_FILE: &str = "last-build-inputs.txt";

/// One apply at a time in this process: the launcher's tidy, Play and a restore all change the journal and `~mods/`.
static APPLYING: Mutex<()> = Mutex::new(());

pub(super) fn applying() -> MutexGuard<'static, ()> {
    APPLYING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a background build says when it stops for an addon change; the next [`tidy`] builds again.
pub const GAVE_WAY: &str =
    "stopped building the addons for an addon change that was waiting; they are built after it";

static CHANGES_WAITING: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static YIELDS: Cell<bool> = const { Cell::new(false) };
}

/// [`applying`] for an addon being replaced or removed, which a background build on another thread gives way to.
pub(super) fn applying_for_change() -> MutexGuard<'static, ()> {
    CHANGES_WAITING.fetch_add(1, Ordering::SeqCst);
    let held = applying();
    CHANGES_WAITING.fetch_sub(1, Ordering::SeqCst);
    held
}

#[cfg(test)]
thread_local! {
    /// Set by a test: how many more [`give_way`] checks of a yielding build pass before an addon change waits.
    pub(super) static CHANGE_AFTER: Cell<Option<usize>> = const { Cell::new(None) };
}

fn change_arrived() -> bool {
    #[cfg(test)]
    if let Some(left) = CHANGE_AFTER.get() {
        CHANGE_AFTER.set(Some(left.saturating_sub(1)));
        return left == 0;
    }
    change_waits()
}

pub(super) fn change_waits() -> bool {
    CHANGES_WAITING.load(Ordering::SeqCst) > 0
}

/// While held, a build on this thread stops at its next step once an addon change waits for it.
pub(super) struct Yielding(());

pub(super) fn yielding() -> Yielding {
    YIELDS.set(true);
    Yielding(())
}

impl Drop for Yielding {
    fn drop(&mut self) {
        YIELDS.set(false);
    }
}

/// Called by a build between its steps.
pub(super) fn give_way() -> Result<()> {
    if YIELDS.get() && change_arrived() {
        return Err(Error::Other(GAVE_WAY.to_owned()));
    }
    Ok(())
}
/// A game found by its start time must have started this close to the request or after it.
const START_SLACK: Duration = Duration::from_secs(2);

/// How long after the last F1 Manager 2024 process is gone a store's restart of the game still counts as the same
/// session: the Epic Games Launcher starts a game again when it exited before the launcher's sign-in reached it.
pub const RELAUNCH_GRACE: Duration = Duration::from_secs(30);

static HOLD: Mutex<Option<Instant>> = Mutex::new(None);

/// Has [`tidy`], [`waits`] and [`restore`] treat the game as running for `span` more, while it starts or restarts.
pub fn hold(span: Duration) {
    let until = Instant::now() + span;
    let mut held = HOLD.lock().unwrap_or_else(PoisonError::into_inner);
    if held.is_none_or(|h| h < until) {
        *held = Some(until);
    }
}

fn release() {
    *HOLD.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

fn held() -> bool {
    HOLD.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some_and(|h| h > Instant::now())
}

pub const STARTING_FILE: &str = "starting";
const STARTING_SPAN: Duration = Duration::from_secs(180);

fn starting_path(root: &Path) -> PathBuf {
    root.join(addons::GAME_DIR).join(STARTING_FILE)
}

/// Tells every launcher process on this data folder that a Play is starting the game: its tidy leaves the files as
/// they are until the game runs and closes, or until [`STARTING_SPAN`] has passed.
fn mark_starting(root: &Path, now: i64) {
    let path = starting_path(root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let text = format!("{} {}", std::process::id(), now + STARTING_SPAN.as_secs() as i64);
    if std::fs::write(&temp, text).is_ok() && std::fs::rename(&temp, &path).is_err() {
        std::fs::remove_file(&temp).ok();
    }
}

const LAUNCHER_EXES: &[&str] = &["swofty-launcher", "swofty-launcher.exe"];

/// The pids of the Swofty Launcher windows running on this computer other than `me`, from `found`.
pub fn other_launchers_among(found: &[u32], me: u32) -> Vec<u32> {
    let mut others: Vec<u32> = found.iter().copied().filter(|p| *p != me).collect();
    others.sort_unstable();
    others.dedup();
    others
}

/// The other Swofty Launcher processes running now, whichever build and data folder: an older build cannot read the
/// starting marker, so only closing it protects the start.
pub fn other_launchers() -> Vec<u32> {
    let found: Vec<u32> = LAUNCHER_EXES
        .iter()
        .flat_map(|name| crate::platform::process::running_named(name))
        .collect();
    other_launchers_among(&found, std::process::id())
}

pub fn other_launchers_line(others: &[u32]) -> Option<String> {
    if others.is_empty() {
        return None;
    }
    let pids = others.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
    Some(format!(
        "Another Swofty Launcher is running (pid {pids}): close every launcher window, then press Play. An open launcher \
         can replace the files this start placed and leave the cars stock."
    ))
}

/// Whether another launcher process started the game a moment ago and it may not be running yet.
fn starting_elsewhere(root: &Path, now: i64) -> bool {
    let Ok(text) = std::fs::read_to_string(starting_path(root)) else {
        return false;
    };
    let mut parts = text.split_whitespace();
    let pid = parts.next().and_then(|p| p.parse::<u32>().ok());
    let until = parts.next().and_then(|u| u.parse::<i64>().ok());
    pid != Some(std::process::id()) && until.is_some_and(|u| u > now)
}

struct Holding(PathBuf);

impl Drop for Holding {
    fn drop(&mut self) {
        release();
        let ours = std::fs::read_to_string(&self.0)
            .is_ok_and(|t| t.split_whitespace().next() == Some(&std::process::id().to_string()));
        if ours {
            std::fs::remove_file(&self.0).ok();
        }
    }
}

/// [`running`], and a stand-in (pid 0) while the game is starting or restarting ([`hold`]).
fn running_or_starting() -> Vec<Running> {
    let mut all = running();
    if all.is_empty() && held() {
        all.push(Running {
            pid: 0,
            inner: false,
            started: None,
        });
    }
    all
}

/// Whether a store may start the copy in `game_dir` again after the game exits: an Epic copy, found by its manifest or
/// by the `.egstore` folder the Epic Games Launcher puts in every install (a copy added by hand has no manifest here,
/// and its exe started directly still exits and has the Epic Games Launcher start it again).
pub fn relaunches(game_dir: &Path) -> bool {
    epic_app_in(&epic_dirs(), EXE, game_dir).is_some()
        || heroic::app_in(&heroic::installed_files(), EXE, game_dir).is_some()
        || game_dir.join(".egstore").is_dir()
}

fn followed(pid: u32, game_dir: &Path, known: bool) -> Followed {
    let found = Followed::new(pid, EXE);
    match known || relaunches(game_dir) {
        true => found
            .within(game_dir)
            .relaunching(Relaunch::new(RELAUNCH_GRACE, hold)),
        false => found,
    }
}

/// What a session records: the copy, the addons on and the files Play applied for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub launcher: String,
    pub game_dir: PathBuf,
    pub started: i64,
    /// The addons on, `<id> <version>`, in load order.
    pub addons: Vec<String>,
    pub applied: Vec<applied::File>,
}

/// An F1 Manager 2024 process running on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Running {
    pub pid: u32,
    /// It runs the game's own exe, not the root exe that starts it.
    pub inner: bool,
    pub started: Option<SystemTime>,
}

/// Every F1 Manager 2024 process running on this computer.
pub fn running() -> Vec<Running> {
    if cfg!(debug_assertions) && std::env::var_os(IGNORE_PROCESSES_ENV).is_some_and(|v| !v.is_empty()) {
        return Vec::new();
    }
    crate::platform::process::running_named(EXE)
        .into_iter()
        .map(|pid| Running {
            pid,
            inner: crate::platform::process::command_line(pid).is_some_and(|l| inner_command(&l)),
            started: crate::platform::process::started_at(pid),
        })
        .collect()
}

/// Whether a command line runs the game's own exe: its path has `Binaries/Win64/`, with either slash in any case.
pub fn inner_command(line: &str) -> bool {
    line.replace('\\', "/")
        .to_ascii_lowercase()
        .contains("binaries/win64/")
}

/// The game a start waits for among `running`: the game's own exe started since `since`, else any game's own exe
/// when the system keeps no start times.
pub fn started_game(running: &[Running], since: SystemTime) -> Option<u32> {
    let inner: Vec<&Running> = running.iter().filter(|r| r.inner).collect();
    inner
        .iter()
        .find(|r| r.started.is_some_and(|t| t + START_SLACK >= since))
        .or_else(|| inner.iter().find(|r| r.started.is_none()))
        .map(|r| r.pid)
}

/// The game a Play pressed at `since` gave up waiting for that started after all, with the session that Play wrote, to
/// follow as if Play had found it.
pub fn follow(root: &Path, game_dir: &Path, since: SystemTime) -> Option<Started> {
    follow_with(root, game_dir, since, &running())
}

/// [`follow`] among the processes `running`.
pub fn follow_with(root: &Path, game_dir: &Path, since: SystemTime, running: &[Running]) -> Option<Started> {
    let pid = started_game(running, since)?;
    let secs = i64::try_from(since.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs()).ok()?;
    let session = session_since(&Store::new(root), game_dir, secs)?;
    let serving = bridge::serve(root).and_then(|b| b.ok()).map(|b| {
        b.log_to(session.join(BRIDGE_LOG));
        Serving::new(b)
    });
    Some(Started {
        process: Process::Found(followed(pid, game_dir, false)),
        session,
        exe: game_dir.join(INNER_EXE),
        placed: Vec::new(),
        record: None,
        serving,
    })
}

/// The newest session folder for the copy in `game_dir` written at `secs` or after.
pub(super) fn session_since(store: &Store, game_dir: &Path, secs: i64) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(store.sessions_dir())
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    dirs.sort();
    dirs.into_iter().rev().find(|d| {
        crate::read_json::<Session>(&d.join(SESSION_FILE))
            .is_ok_and(|s| s.started >= secs && s.game_dir == game_dir)
    })
}

/// What a start asks of the computer.
pub trait Host {
    fn running(&mut self) -> Vec<Running>;
    /// Brings the Steam that installed the copy up and signed in.
    fn bring_up(&mut self, install: &GameInstall, start_store: bool, note: Note<'_>) -> Result<()>;
    /// Asks that Steam to start the game with `args`.
    fn applaunch(&mut self, install: &GameInstall, args: &[String]) -> Result<()>;
    /// Opens a store's launch URI, which has that store's program start the game.
    fn open_uri(&mut self, uri: &str) -> Result<()>;
    /// Starts the copy's root exe itself.
    fn spawn(&mut self, game_dir: &Path) -> Result<()>;
    /// Whether Steam names the game as the app it runs, as it does while it is still starting it.
    fn launching(&mut self) -> bool {
        false
    }
    /// Whether Heroic runs, and so keeps the game settings it already read ([`heroic::open`]).
    fn heroic_open(&mut self) -> bool {
        false
    }
    /// Whether a Heroic that runs was already running at `time` ([`heroic::open_since_before`]).
    fn heroic_open_since_before(&mut self, _time: SystemTime) -> bool {
        self.heroic_open()
    }
    /// Whether this computer is in a room, whose other players wait for this game.
    fn room_waits(&mut self) -> bool {
        false
    }
    fn wait(&self) -> client::Wait {
        client::Wait {
            timeout: FIND_TIMEOUT,
            poll: client::POLL_INTERVAL,
        }
    }
    /// The game's saves folder, whose careers at risk a start names in its log ([`careers_at_risk`]); none skips
    /// them.
    fn saves(&self) -> Option<PathBuf> {
        None
    }
}

/// The careers in the game's saves folder that race in a free track slot no track addon on in `root` takes
/// ([`tracks::careers::at_risk`]).
pub fn careers_at_risk(root: &Path) -> Vec<crate::games::CareerAtRisk> {
    super::saves::folder().map_or_else(Vec::new, |saves| tracks::careers::at_risk(root, &saves))
}

/// This computer.
pub struct Here;

impl Host for Here {
    fn running(&mut self) -> Vec<Running> {
        running()
    }

    fn bring_up(&mut self, install: &GameInstall, start_store: bool, note: Note<'_>) -> Result<()> {
        let ready = crate::platform::Steam
            .bring_up_for(&install.dir, start_store, note)
            .map_err(Error::Other)?;
        match ready {
            crate::platform::ClientReady::LeftClosed => Err(Error::Other(
                "Steam isn't running and starting it is turned off (Settings > Start Steam automatically); open \
                 Steam and press Play again"
                    .into(),
            )),
            _ => Ok(()),
        }
    }

    fn applaunch(&mut self, install: &GameInstall, args: &[String]) -> Result<()> {
        client::applaunch(&install.steam_root, APP_ID, args)
            .map_err(|e| Error::Other(format!("could not ask Steam to start F1 Manager 2024: {e}")))
    }

    fn open_uri(&mut self, uri: &str) -> Result<()> {
        crate::home::open_in_browser(uri).map_err(|e| {
            Error::Other(format!(
                "could not open {} to start F1 Manager 2024: {e}",
                uri_scheme(uri)
            ))
        })
    }

    fn spawn(&mut self, game_dir: &Path) -> Result<()> {
        let exe = game_dir.join(EXE);
        let mut c = std::process::Command::new(&exe);
        c.current_dir(game_dir).env_remove(crate::session::COMPAT_LAYER);
        let mut child = crate::platform::process::detach(&mut c).map_err(io_err(&exe))?;
        std::thread::spawn(move || child.wait().ok());
        Ok(())
    }

    fn launching(&mut self) -> bool {
        client::running_app() == Some(APP_ID)
    }

    fn heroic_open(&mut self) -> bool {
        heroic::open()
    }

    fn heroic_open_since_before(&mut self, time: SystemTime) -> bool {
        heroic::open_since_before(time)
    }

    fn room_waits(&mut self) -> bool {
        super::multiplayer::loaded().is_some_and(|c| c.room().is_some())
    }

    fn saves(&self) -> Option<PathBuf> {
        super::saves::folder()
    }
}

fn uri_scheme(uri: &str) -> &str {
    uri.split_once(':').map_or(uri, |(s, _)| s)
}

/// Why Play starts the game on D3D12 under Proton.
pub const D3D12_WHY: &str = "on Linux F1 Manager 2024 runs on D3D12 through vkd3d-proton: its default D3D11 through \
    DXVK crashes loading a race weekend";

/// What Play asks Steam to give the game: on Linux (`linux`) `-dx12`, unless the player's own Steam launch options
/// for the game, `options`, already choose how it draws, since the game refuses two of those at once.
pub fn steam_args(linux: bool, options: &[String]) -> Vec<String> {
    let chooses = |o: &String| {
        o.split_whitespace().any(|w| {
            matches!(
                w.trim_start_matches('-').to_ascii_lowercase().as_str(),
                "dx11" | "d3d11" | "dx12" | "d3d12" | "vulkan" | "opengl" | "sm5" | "sm6"
            )
        })
    };
    match linux && !options.iter().any(chooses) {
        true => vec!["-dx12".to_owned()],
        false => Vec::new(),
    }
}

/// What Play asks Heroic to give the game: as [`steam_args`], with the launcher arguments of the game's Heroic settings
/// as the player's own options.
pub fn heroic_args(linux: bool, app: &HeroicApp) -> Vec<String> {
    let own: Vec<String> = app
        .config_path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|d| {
            d.get(&app.app_name)?
                .get("launcherArgs")?
                .as_str()
                .map(str::to_owned)
        })
        .into_iter()
        .collect();
    steam_args(linux, &own)
}

/// The launch options each user of the Steam that installed the copy set for the game.
fn player_options(install: &GameInstall) -> Vec<String> {
    steam::app_launch_options(&install.steam_root, APP_ID)
        .into_iter()
        .map(|(_, o)| o)
        .collect()
}

/// How Play starts a copy.
#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    /// Steam starts the copy it installed.
    Steam(GameInstall),
    /// The Epic Games Launcher starts the copy it installed, through its launch URI, so its sign-in reaches the game.
    Epic(EpicApp),
    /// Heroic starts the copy Legendary installed, through its `heroic://` URI.
    Heroic(HeroicApp),
    /// The launcher starts the root exe itself.
    Direct,
}

/// How Play starts the copy in `game_dir`: through Steam when Steam installed it and its program is here, through the
/// Epic Games Launcher (Windows) or Heroic (Linux) for a copy they installed, unless `how` says to start the exe; on
/// Linux only through one of those, which run it under Wine or Proton.
pub fn route(game_dir: &Path, how: How) -> Result<Route> {
    route_among(game_dir, how, &epic_dirs(), &heroic::installed_files())
}

/// [`route`] with the Epic manifest folders `epic` and the Legendary `installed.json` files `legendary`.
pub fn route_among(game_dir: &Path, how: How, epic: &[PathBuf], legendary: &[PathBuf]) -> Result<Route> {
    let install = steam::copy_in(APP_ID, game_dir, &steam::steam_roots())
        .filter(|i| client::can_applaunch(&i.steam_root));
    let epic = epic_app_in(epic, EXE, game_dir);
    let heroic = heroic::app_in(legendary, EXE, game_dir);
    choose(cfg!(windows), install, epic, heroic, how.direct)
}

/// The route for a copy found in the stores `steam`, `epic` and `heroic` on Windows (`windows`) or Linux, unless
/// `direct` asks for the exe: Steam first, then the Epic Games Launcher (Windows) or Heroic (Linux) for a copy with the
/// ids their URIs need, else the exe on Windows and a refusal on Linux.
pub fn choose(
    windows: bool,
    steam: Option<GameInstall>,
    epic: Option<EpicApp>,
    heroic: Option<HeroicApp>,
    direct: bool,
) -> Result<Route> {
    let epic = epic.filter(|a| a.launch_uri().is_some());
    let heroic = heroic.filter(|a| a.config_root.is_some() && a.launch_uri(&[]).is_some());
    match (steam, epic, heroic, direct) {
        (Some(install), _, _, false) => Ok(Route::Steam(install)),
        (None, Some(app), _, false) if windows => Ok(Route::Epic(app)),
        (None, _, Some(app), false) if !windows => Ok(Route::Heroic(app)),
        _ if windows => Ok(Route::Direct),
        (Some(_), _, _, true) => Err(Error::Other(
            "on Linux F1 Manager 2024 starts through Steam, which runs it under Proton; press Play without --direct"
                .into(),
        )),
        _ => Err(Error::Other(
            "on Linux F1 Manager 2024 starts through Steam or Heroic, which run it under Proton or Wine, and this \
             copy isn't one Steam installed with Steam's program here or one Heroic installed"
                .into(),
        )),
    }
}

/// What Play says before it starts the exe of a copy in the profile folder of another Windows account than `profile`,
/// the one the launcher runs in: the Epic Games Launcher keeps its list of installed games in the profile that installed
/// them, so the copy looks like one no store reports, and the game closes without that account's Epic sign-in.
pub fn other_account(game_dir: &Path, profile: &Path) -> Option<String> {
    let lower = |p: &Path| -> Vec<String> {
        p.components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect()
    };
    let (game, own) = (lower(game_dir), lower(profile));
    let at = own.len().checked_sub(1)?;
    let owner = game.get(at)?;
    if game[..at] != own[..at] || *owner == own[at] || owner == "public" || game.len() <= own.len() {
        return None;
    }
    let owner: PathBuf = game_dir.components().take(own.len()).collect();
    Some(format!(
        "F1 Manager 2024 is in {}, the folder of another Windows account than the one Swofty Launcher runs in. If the \
         Epic Games Launcher installed it there, the game closes again without that account's sign-in. Close both \
         launchers and start both normally from that account, not as administrator",
        owner.display()
    ))
}

/// The current launcher version, for the session and the inputs.
fn launcher() -> String {
    crate::updates::release::current_version().to_string()
}

/// Builds the addons on in `root` with the core and applies the build to the copy in `game_dir`, in the folder Play
/// keeps the files in; with the vanilla profile active, takes every file the launcher placed back out. Gives a line
/// for what it built and each change.
pub fn apply_now(root: &Path, game_dir: &Path) -> Result<Vec<String>> {
    apply_into(root, game_dir, &super::files_dir(game_dir)?)
}

/// [`apply_now`] into the folder `dir`; files kept in another folder come out of it.
pub fn apply_into(root: &Path, game_dir: &Path, dir: &Path) -> Result<Vec<String>> {
    Ok(apply_unless(root, game_dir, dir, &|| false)?.unwrap_or_default())
}

/// [`apply_into`], unless `busy` says no right before the first file would change, after the build; `None` then.
fn apply_unless(
    root: &Path,
    game_dir: &Path,
    dir: &Path,
    busy: &dyn Fn() -> bool,
) -> Result<Option<Vec<String>>> {
    let _watched = long_work::watch(root, "f1m add-on apply");
    let store = Store::new(root);
    let parts = addons::input_parts(&store, game_dir, dir, &launcher());
    let last = store.picks_path().with_file_name(LAST_INPUTS_FILE);
    let changed = std::fs::read_to_string(&last).map_or_else(
        |_| "no record of the last build".to_owned(),
        |old| addons::changed_inputs(&old, &parts),
    );
    crate::catalog::log(
        root,
        &format!("f1m add-on apply: changed since the last build: {changed}"),
    );
    let done = apply_parts(&store, root, game_dir, dir, &addons::hash_inputs(&parts), busy)?;
    if done.is_some() {
        std::fs::write(&last, parts.join("\n")).ok();
    }
    Ok(done)
}

fn apply_parts(
    store: &Store,
    root: &Path,
    game_dir: &Path,
    dir: &Path,
    inputs: &str,
    busy: &dyn Fn() -> bool,
) -> Result<Option<Vec<String>>> {
    let inputs = inputs.to_owned();
    if let Some(why) = super::stand_in::broken(store, game_dir) {
        return Err(Error::Other(why));
    }
    if store.vanilla_active() {
        let before = Applied::read(store);
        if before.is_some() && busy() {
            return Ok(None);
        }
        let lines = match before {
            Some(_) => applied::restore(store, &inputs)?,
            None => Vec::new(),
        };
        let mut lines = lines;
        lines.extend(super::stand_in::take_out(store, !running().is_empty()));
        let kept = Applied::read(store).unwrap_or_default();
        if kept.files.is_empty() {
            Applied {
                game_dir: game_dir.to_path_buf(),
                dir: dir.to_path_buf(),
                files: Vec::new(),
                inputs,
                past: kept.past,
            }
            .write(store)?;
        }
        return Ok(Some(lines));
    }
    let built = build::run(root, game_dir)?;
    if !built.problems.is_empty() {
        let summary = build::build_dir(root).join(build::SAVED_FILE);
        return Err(Error::Other(build::refusal(&built.problems, &summary)));
    }
    if busy() {
        return Ok(None);
    }
    let mut lines = built.lines;
    lines.extend(built.warnings.into_iter().map(|w| format!("warning: {w}")));
    let mut wanted: Vec<Wanted> = built
        .files
        .into_iter()
        .map(|p| Wanted {
            name: p.name,
            src: p.src,
        })
        .collect();
    let natives: Vec<Wanted> = wanted
        .iter()
        .filter(|w| native::is_native(&w.name))
        .cloned()
        .collect();
    let blocked = applied::foreign(store, game_dir, dir, &natives)?;
    if !blocked.is_empty() && build::room_armed(game_dir, crate::catalog::now_secs()).is_some() {
        return Err(Error::Other(format!(
            "the multiplayer room plays live through Swofty Std native, and {} in the game's exe folder belongs to \
             another mod, which the launcher never replaces: move it out of the game folder (or verify the game's \
             files in Steam or Epic), then press Play",
            blocked
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    if !blocked.is_empty() {
        wanted.retain(|w| !native::is_native(&w.name));
        lines.push(format!(
            "warning: native capabilities are off: {} in the game's exe folder belongs to another mod, and the \
             launcher never replaces another mod's files",
            blocked
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if busy() {
        return Ok(None);
    }
    lines.extend(super::stand_in::select(
        store,
        game_dir,
        &mut wanted,
        !running().is_empty(),
    ));
    crate::now_doing("placing files");
    lines.extend(applied::apply(store, game_dir, dir, &wanted, &inputs)?);
    Ok(Some(lines))
}

/// Whether the native core is placed in the copy in `game_dir` and is the launcher's own: no file the launcher places
/// for it is another mod's (the check the apply makes, [`applied::foreign`]), and none the launcher placed is gone. A
/// copy that was never placed passes, since the start places it.
pub fn native_placed(root: &Path, game_dir: &Path) -> bool {
    let store = Store::new(root);
    let record = Applied::read(&store).filter(|a| a.game_dir == game_dir);
    let mods = record
        .as_ref()
        .map_or_else(|| applied::mods_dir(game_dir), Applied::files_dir);
    let wanted: Vec<Wanted> = native::placed_names()
        .into_iter()
        .map(|name| Wanted {
            name,
            src: PathBuf::new(),
        })
        .collect();
    let foreign = applied::foreign(&store, game_dir, &mods, &wanted);
    let lost = record
        .iter()
        .flat_map(|a| &a.files)
        .any(|f| native::is_native(&f.name) && !applied::target(game_dir, &mods, &f.name).is_file());
    matches!(foreign, Ok(ref f) if f.is_empty()) && !lost
}

/// Whether the launcher's files in the copy in `game_dir` arm Swofty Std native: the last apply placed `arm.json`.
pub fn armed(root: &Path, game_dir: &Path) -> bool {
    let arm = native::win64_name(&format!("{}/{}", native::NATIVE_DIR, native::ARM_FILE));
    Applied::read(&Store::new(root))
        .is_some_and(|a| a.game_dir == game_dir && a.files.iter().any(|f| f.name == arm))
}

fn already_running(r: &Running) -> Error {
    Error::Other(format!(
        "F1 Manager 2024 is already running (pid {}); close it first",
        r.pid
    ))
}

/// Starts the copy in `game_dir` with the addons on in `root`: applies them, then starts the game the way
/// [`route`] says and follows the game's own exe.
pub fn start(root: &Path, game_dir: &Path, how: How, note: Note<'_>) -> Result<Started> {
    if let Some(r) = running().first() {
        return Err(already_running(r));
    }
    let route = route(game_dir, how)?;
    start_with(root, game_dir, &route, how.start_store, &mut Here, note)
}

/// [`applied::players_paks_notes`] with the addons that are on in `root`.
pub(crate) fn players_paks_said(root: &Path, players: &[String]) -> Vec<ClientNote> {
    applied::players_paks_notes(players, super::saves::career_type::season_on(root))
}

/// [`start`] the way `route` says on `host`; Steam may be started when `start_store`.
pub fn start_with(
    root: &Path,
    game_dir: &Path,
    route: &Route,
    start_store: bool,
    host: &mut dyn Host,
    note: Note<'_>,
) -> Result<Started> {
    if let Some(r) = host.running().first() {
        return Err(already_running(r));
    }
    let mut risks: Vec<String> = Vec::new();
    if let Some(saves) = host.saves() {
        for a in tracks::careers::at_risk(root, &saves) {
            let line = tracks::careers::line(&a);
            note(ClientNote::Log(format!("warning: {line}")));
            risks.push(line);
        }
        for line in tracks::careers::check(root, &saves, Store::new(root).vanilla_active()) {
            note(ClientNote::Log(line));
        }
    }
    let found = super::conflicts::find(game_dir);
    let conflict = (!found.is_empty()).then(|| super::conflicts::line(&found));
    if let Some(line) = &conflict {
        note(ClientNote::Log(format!("warning: {line}")));
    }
    if let Some(line) = super::conflicts::ue4ss_line(root, game_dir) {
        note(ClientNote::Log(format!("warning: {line}")));
    }
    if armed(root, game_dir)
        && let Some(line) = native::smart_app_control_line()
    {
        note(ClientNote::Log(format!("warning: {line}")));
    }
    let bridge = match bridge::serve(root) {
        Some(Ok(b)) => {
            note(ClientNote::Log(format!("options bridge on 127.0.0.1:{}", b.port)));
            Some(b)
        }
        Some(Err(e)) => {
            note(ClientNote::Log(format!(
                "no options bridge, so in-game option changes stay in the screen they're made in: {e}"
            )));
            None
        }
        None => {
            if let Some(url) = bridge::url_from_env() {
                note(ClientNote::Log(format!("options bridge: the stand-in at {url}")));
            }
            None
        }
    };
    if let Some(line) = other_launchers_line(&other_launchers()) {
        note(ClientNote::Log(format!("warning: {line}")));
    }
    mark_starting(root, crate::catalog::now_secs());
    let _holding = Holding(starting_path(root));
    note(ClientNote::Stage("Preparing the add-ons…"));
    let waited = Instant::now();
    let held = match APPLYING.try_lock() {
        Ok(held) => held,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => {
            note(ClientNote::Log(
                "an add-on apply is already running; waiting for it to finish".to_owned(),
            ));
            note(ClientNote::Stage("Waiting for the add-ons to finish applying…"));
            applying()
        }
    };
    note(ClientNote::Stage("Applying the add-ons…"));
    for line in super::seasons::routes::settle(root) {
        note(ClientNote::Log(line));
    }
    super::multiplayer::own_track_ids(root)?;
    let lines = apply_now(root, game_dir)?;
    note(ClientNote::Log(format!(
        "add-ons ready after {:.1} s",
        waited.elapsed().as_secs_f64()
    )));
    for line in lines {
        note(ClientNote::Log(line));
    }
    drop(held);
    if let Some(saves) = host.saves() {
        use super::saves::look::{Basis, current};
        // A room plays its own career, and a season start under way is about to make one.
        if !matches!(current(root, &saves).basis, Basis::Room | Basis::Pending) {
            for s in super::saves::career_type::seasons_to_hint(root, &saves) {
                note(ClientNote::SeasonWithoutCareer {
                    season: s.season,
                    restart: s.restart,
                });
            }
        }
    }
    if !Store::new(root).vanilla_active() {
        let built = build::saved(&build::build_dir(root)).unwrap_or_default();
        for line in built.left_out {
            note(ClientNote::Warn(line));
        }
    }
    let copies = super::old_copies::find(&Store::new(root), game_dir);
    if !copies.is_empty() {
        note(ClientNote::GameFiles(format!(
            "The game folder has an old copy of the launcher's files ({} in F1Manager24/Content/Paks), which the game loads over the current ones, so addons turned on since may not show.",
            copies.len()
        )));
    }
    let ours = applied::Applied::read(&Store::new(root));
    let players = applied::players_paks(game_dir, ours.as_ref());
    if !players.is_empty() {
        note(ClientNote::Log(format!(
            "the game's pak folders also have files the launcher leaves alone: {}",
            players.join(", ")
        )));
        for said in players_paks_said(root, &players) {
            note(said);
        }
    }
    if let Route::Heroic(app) = route
        && armed(root, game_dir)
    {
        heroic_override(root, app, host, note)?;
    }
    let store = Store::new(root);
    let now = crate::catalog::now_secs();
    let dir = store.next_session_dir(now);
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    if !risks.is_empty() {
        let text: String = risks.iter().map(|l| format!("{l}\n")).collect();
        if let Err(e) = std::fs::write(dir.join("careers.log"), text) {
            note(ClientNote::Log(format!("could not write careers.log: {e}")));
        }
    }
    if let Some(line) = &conflict
        && let Err(e) = std::fs::write(dir.join("conflicts.log"), format!("{line}\n"))
    {
        note(ClientNote::Log(format!("could not write conflicts.log: {e}")));
    }
    let session = Session {
        launcher: launcher(),
        game_dir: game_dir.to_path_buf(),
        started: now,
        addons: store
            .on()
            .iter()
            .map(|a| format!("{} {}", a.manifest.id, a.manifest.version))
            .collect(),
        applied: Applied::read(&store).map(|a| a.files).unwrap_or_default(),
    };
    crate::write_json(&dir.join(SESSION_FILE), &session)?;
    let mut placed = Vec::new();
    if armed(root, game_dir) {
        let grant = native::start_session(game_dir, &dir, now)?;
        note(ClientNote::Log(format!(
            "native: {} names the session folder for native.log{}",
            grant.display(),
            match native::read_grant(game_dir)
                .map(|g| g.capabilities)
                .unwrap_or_default()
            {
                caps if caps.is_empty() => String::new(),
                caps => format!(" and grants {} for this session", caps.join(", ")),
            }
        )));
        placed.push(grant);
    }
    for line in super::multiplayer::room_save::again("right before the start") {
        note(ClientNote::Log(line));
    }
    let since = SystemTime::now();
    match route {
        Route::Steam(install) => {
            host.bring_up(install, start_store, note)?;
            note(ClientNote::Log(format!(
                "asking Steam to start F1 Manager 2024 for the session {}",
                dir.display()
            )));
            let args = steam_args(cfg!(target_os = "linux"), &player_options(install));
            if !args.is_empty() {
                note(ClientNote::Log(format!(
                    "game arguments: {} ({D3D12_WHY})",
                    args.join(" ")
                )));
            }
            note(ClientNote::Stage("Waiting for Steam to start F1 Manager 2024…"));
            host.applaunch(install, &args)?;
        }
        Route::Epic(app) => {
            let uri = app.launch_uri().unwrap_or_default();
            hold(FIND_TIMEOUT * LAUNCHING_TIMES);
            note(ClientNote::Log(format!(
                "asking the Epic Games Launcher to start F1 Manager 2024 for the session {}",
                dir.display()
            )));
            note(ClientNote::Stage(
                "Waiting for the Epic Games Launcher to start F1 Manager 2024…",
            ));
            host.open_uri(&uri)?;
        }
        Route::Heroic(app) => {
            let args = heroic_args(cfg!(target_os = "linux"), app);
            let uri = app.launch_uri(&args).unwrap_or_default();
            hold(FIND_TIMEOUT * LAUNCHING_TIMES);
            if !args.is_empty() {
                note(ClientNote::Log(format!(
                    "game arguments: {} ({D3D12_WHY})",
                    args.join(" ")
                )));
            }
            note(ClientNote::Log(format!(
                "asking Heroic to start F1 Manager 2024 for the session {}",
                dir.display()
            )));
            note(ClientNote::Stage("Waiting for Heroic to start F1 Manager 2024…"));
            host.open_uri(&uri)?;
        }
        Route::Direct => {
            let profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
            if let Some(line) = profile.and_then(|p| other_account(game_dir, &p)) {
                note(ClientNote::OtherAccount(line));
            }
            note(ClientNote::Log(format!(
                "starting {} for the session {}",
                game_dir.join(EXE).display(),
                dir.display()
            )));
            note(ClientNote::Stage("Starting F1 Manager 2024…"));
            host.spawn(game_dir)?;
        }
    }
    let wait = host.wait();
    let longest = wait.timeout * LAUNCHING_TIMES;
    let asked = Instant::now();
    let mut told = false;
    let silent_store = matches!(route, Route::Epic(_) | Route::Heroic(_)) && host.room_waits();
    let pid = loop {
        if let Some(pid) = started_game(&host.running(), since) {
            break pid;
        }
        let waited = asked.elapsed();
        if waited >= wait.timeout {
            if waited >= longest || !(silent_store || host.launching()) {
                let mut why = format!(
                    "F1 Manager 2024 didn't start within {} s; if it starts later the launcher follows it, otherwise \
                     check the game's store for an update or a message waiting, then press Play again",
                    waited.as_secs()
                );
                let gave_up = stand_in_never_started(route, host, game_dir, &dir, waited.as_secs() as i64);
                if let Some(told) = gave_up {
                    note(ClientNote::Log(format!("warning: native: {told}")));
                    why = format!("{why}. {told}");
                }
                return Err(Error::Other(why));
            }
            if !told {
                told = true;
                note(ClientNote::Log(format!(
                    "{} F1 Manager 2024 after {} s; waiting for it up to {} s",
                    if silent_store {
                        "nothing seen yet of"
                    } else {
                        "Steam is still starting"
                    },
                    waited.as_secs(),
                    longest.as_secs()
                )));
            }
        }
        std::thread::sleep(wait.poll);
    };
    note(ClientNote::Log(format!(
        "F1 Manager 2024 started (pid {pid}) after {:.1} s",
        asked.elapsed().as_secs_f64()
    )));
    for line in super::multiplayer::room_save::again("once the game runs") {
        note(ClientNote::Log(line));
    }
    if let Some(b) = &bridge {
        b.log_to(dir.join(BRIDGE_LOG));
    }
    super::modules::watch(
        &native::win64_dir(game_dir),
        &dir,
        pid,
        super::saved_dir(game_dir),
    );
    Ok(Started {
        process: Process::Found(followed(pid, game_dir, !matches!(route, Route::Steam(_)))),
        session: dir,
        exe: game_dir.join(INNER_EXE),
        placed,
        record: None,
        serving: bridge.map(Serving::new),
    })
}

/// Takes the stand-in out after a start whose game never showed up, when the launcher asked for the game itself or
/// through a Steam that is no longer starting it or changing its files.
fn stand_in_never_started(
    route: &Route,
    host: &mut dyn Host,
    game_dir: &Path,
    session: &Path,
    waited: i64,
) -> Option<String> {
    let asked_to_run = match route {
        Route::Direct => true,
        Route::Steam(install) => !host.launching() && crate::platform::steam::busy(install).is_none(),
        _ => false,
    };
    if !asked_to_run || !host.running().is_empty() {
        return None;
    }
    super::stand_in::never_started(session, &super::saved_dir(game_dir)?, waited)
}

/// Has Heroic start the game with Wine loading the native loader, `version.dll`, from the game folder, as the Steam
/// launch option does for a Steam copy ([`heroic::set_override`]), and says what it did. Heroic keeps the settings
/// it read for a game until it closes, so a change made while it is open stops the start until Heroic is closed, at
/// this Play and at the next ones while that Heroic runs and has not written the file again. A change that fails is
/// a warning: the game starts without the native layer.
fn heroic_override(root: &Path, app: &HeroicApp, host: &mut dyn Host, note: Note<'_>) -> Result<()> {
    let path = app.config_path().unwrap_or_default();
    let key = heroic::ENV_KEY;
    match heroic::set_override(app) {
        Ok(None) => {
            note(ClientNote::Log(format!(
                "native: Heroic's settings for F1 Manager 2024 already have {key} with version=n,b ({})",
                path.display()
            )));
            if heroic::unread_since(root, app).is_some_and(|at| host.heroic_open_since_before(at)) {
                return Err(Error::Other(format!(
                    "{HEROIC_OPEN} (Play changed its settings for F1 Manager 2024 while it was running)"
                )));
            }
        }
        Ok(Some(value)) => {
            note(ClientNote::Log(format!(
                "native: set {key}={value} in Heroic's settings for F1 Manager 2024 ({}), so Wine loads \
                 version.dll from the game folder",
                path.display()
            )));
            if let Err(e) = heroic::note_written(root, app) {
                note(ClientNote::Log(format!(
                    "could not note the change to Heroic's settings: {e}"
                )));
            }
            if host.heroic_open() {
                return Err(Error::Other(format!(
                    "{HEROIC_OPEN} (Play set {key}={value} in its settings for F1 Manager 2024 so the native \
                     layer loads)"
                )));
            }
        }
        Err(e) => note(ClientNote::Log(format!(
            "warning: native: could not set {key} with version=n,b in Heroic's settings for F1 Manager 2024 \
             ({}): {e}; without it Wine loads its own version.dll and every native capability is unavailable. Add \
             it in Heroic: the game's Settings > Advanced > environment variables",
            path.display()
        ))),
    }
    Ok(())
}

/// Why a start stops after it changed the settings of a running Heroic.
pub const HEROIC_OPEN: &str = "Heroic is open and keeps the game settings it read until it closes: quit Heroic, \
    from its tray icon too, then press Play again";

/// F1 Manager 2024 as a launch option change names it.
pub const APP: steam::options::App = steam::options::App {
    id: APP_ID,
    name: "F1 Manager 2024",
    running: || running().first().map(|r| r.pid),
};

/// Whether an addon on in `root` lists a native capability this launcher knows, or ships a DLL. Scripts alone don't count:
/// Play sets no launch option for them, and without it their native calls answer unavailable on Linux.
pub fn native_asked(root: &Path) -> bool {
    native_asked_in(root, crate::games::f1_manager_24::saves::folder().as_deref())
}

/// [`native_asked`] with the saves folder `saves_dir`, when there is one.
pub fn native_asked_in(root: &Path, saves_dir: Option<&Path>) -> bool {
    Store::new(root).on().iter().any(|a| {
        a.manifest
            .native
            .iter()
            .any(|n| native::CAPABILITIES.contains(&n.as_str()))
            || (native::api_on() && !a.manifest.operations.is_empty())
    }) || standins_asked_in(root, saves_dir)
}

/// Whether the build gives an own track id a stand-in (an id a save races whose addon is off or not installed), which
/// arms `track.slots` without any addon on asking for it.
pub fn standins_asked(root: &Path) -> bool {
    standins_asked_in(root, crate::games::f1_manager_24::saves::folder().as_deref())
}

/// [`standins_asked`] with the saves folder `saves_dir`, when there is one.
pub fn standins_asked_in(root: &Path, saves_dir: Option<&Path>) -> bool {
    let std = build::Std::find();
    let folder = build::addons::Folder::new(root);
    !tracks::careers::standins_with(&folder, saves_dir, &std.schemas).is_empty()
}

/// The Steam install whose launch options for the copy in `game_dir` still need [`native::with_override`]: on
/// Linux, for a copy Steam installed, when an addon on asks for native capabilities and the native files are
/// installed with this launcher, while some Steam user's options lack it.
pub fn needs_override(root: &Path, game_dir: &Path) -> Option<GameInstall> {
    if cfg!(windows) || !native_asked(root) || native::find_dist().is_none() {
        return None;
    }
    let install = steam::copy_in(APP_ID, game_dir, &steam::steam_roots())
        .filter(|i| client::can_applaunch(&i.steam_root))?;
    override_missing(&install.steam_root).then_some(install)
}

/// Whether some Steam user of `steam_root` has launch options for the game without [`native::with_override`].
pub fn override_missing(steam_root: &Path) -> bool {
    steam::plan_launch_options(steam_root, APP_ID, |o| Ok(native::with_override(o)))
        .is_ok_and(|plan| plan.iter().any(|c| c.before != c.after))
}

/// The change Play needs first for the copy in `game_dir`: on Linux, the Steam launch option that has Proton load
/// the native loader ([`needs_override`]).
pub fn setup(root: &Path, game_dir: &Path) -> Result<Option<Setup>> {
    if let Some(r) = running().first() {
        return Err(already_running(r));
    }
    let Some(install) = needs_override(root, game_dir) else {
        return Ok(None);
    };
    let mut client = steam::options::HereClient {
        steam_root: install.steam_root,
        app: APP,
    };
    let restarts = steam::options::Client::running(&mut client);
    if let Some(why) = steam::options::Client::busy(&mut client).filter(|_| restarts) {
        return Err(Error::Other(why));
    }
    Ok(Some(Setup::SteamLaunchOption { restarts }))
}

/// Makes the change [`setup`] names: every Steam user's launch options for the game get the version override, with
/// Steam closed for the change and started again after.
pub fn set_up(root: &Path, game_dir: &Path, note: Note<'_>) -> Result<()> {
    let Some(install) = needs_override(root, game_dir) else {
        return Ok(());
    };
    let mut client = steam::options::HereClient {
        steam_root: install.steam_root.clone(),
        app: APP,
    };
    steam::options::change_options(&install.steam_root, &APP, &mut client, note, |o| {
        Ok(native::with_override(o))
    })
    .map(|_| ())
}

/// The copy Play uses for the data folder `root`.
fn play_copy(root: &Path) -> Option<PathBuf> {
    super::DEF
        .play_copy(&crate::store::Store::new(root).config())
        .map(|f| f.dir)
}

/// Brings the copy Play uses in line with the addons on, while no F1 Manager 2024 runs and no other apply of this
/// launcher is going on: settles an apply that was cut short, then applies again when the addons, their options,
/// the player's picks, the core's options or the copy changed since the last apply (and takes everything out when
/// nothing is on, see [`apply_now`]). Gives a line for each thing done. While the game runs it changes nothing, and
/// asks again right before it writes, after the build; the launcher calls it again later, so a change waits for the
/// game to close.
pub fn tidy(root: &Path) -> Vec<String> {
    let _yields = yielding();
    tidy_with(
        root,
        &running_or_starting,
        play_copy(root).as_deref(),
        super::Place::current(),
    )
}

/// [`tidy`] with `running` listing the F1 Manager 2024 processes when asked, the copy Play uses, `copy`, and the place
/// it keeps the files in.
pub fn tidy_with(
    root: &Path,
    running: &dyn Fn() -> Vec<Running>,
    copy: Option<&Path>,
    place: super::Place,
) -> Vec<String> {
    tidy_holding(root, running, copy, place, false)
}

/// [`tidy`], leaving the addon files as they are unless the vanilla profile is on, when taking them out is quick.
pub fn tidy_without_rebuild(root: &Path) -> Vec<String> {
    tidy_holding(
        root,
        &running_or_starting,
        play_copy(root).as_deref(),
        super::Place::current(),
        true,
    )
}

/// [`tidy_with`], holding back the rebuild of the addon files when `hold` is set.
pub fn tidy_holding(
    root: &Path,
    running: &dyn Fn() -> Vec<Running>,
    copy: Option<&Path>,
    place: super::Place,
    hold: bool,
) -> Vec<String> {
    let store = Store::new(root);
    if !running().is_empty() || starting_elsewhere(root, crate::catalog::now_secs()) {
        return Vec::new();
    }
    let mut lines = settle_room(root);
    lines.extend(super::seasons::routes::settle(root));
    let _held = match APPLYING.try_lock() {
        Ok(held) => held,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => return lines,
    };
    lines.extend(applied::settle(&store));
    let Some(copy) = copy else {
        return lines;
    };
    lines.extend(super::stand_in::repair(&store, copy, false));
    if store.vanilla_active() {
        lines.extend(super::stand_in::restore_recorded(&store, copy, false));
    }
    if native::stale_grant(copy, crate::catalog::now_secs()) || native::ownerless_grant(copy) {
        match native::revoke_grant(copy) {
            Ok(_) => lines.push(format!(
                "took the session grant a start left out of {}",
                native::grant_path(copy).display()
            )),
            Err(e) => lines.push(format!("could not take the session grant out: {e}")),
        }
    }
    let dir = match stale(root, copy, place) {
        Ok(Some(dir)) => dir,
        Ok(None) => return lines,
        Err(e) => {
            lines.push(format!("could not apply the addons to {}: {e}", copy.display()));
            return lines;
        }
    };
    if hold && !store.vanilla_active() {
        return lines;
    }
    let busy = || !running().is_empty() || starting_elsewhere(root, crate::catalog::now_secs());
    match apply_unless(root, copy, &dir, &busy) {
        Err(e) if e.to_string() == GAVE_WAY => {
            crate::catalog::log(root, GAVE_WAY);
            lines.push(GAVE_WAY.to_owned());
        }
        Ok(Some(done)) => lines.extend(done),
        Ok(None) => lines.push(WAITS.to_owned()),
        Err(e) => lines.push(format!("could not apply the addons to {}: {e}", copy.display())),
    }
    lines
}

/// Settles a multiplayer session that ended while the launcher wasn't watching: the room's career goes into its
/// slot and the player's own autosave comes back.
fn settle_room(root: &Path) -> Vec<String> {
    super::multiplayer::settle(root)
}

/// The folder `place` keeps the files of `copy` in when what Play would place there differs from what it placed last,
/// `None` when nothing changed and the build they came from is whole.
fn stale(root: &Path, copy: &Path, place: super::Place) -> Result<Option<PathBuf>> {
    let store = &Store::new(root);
    let before = Applied::read(store);
    let dir = place.dir(copy)?;
    let inputs = addons::inputs(store, copy, &dir, &launcher());
    let built = store.vanilla_active() || build::saved(&build::build_dir(root)).is_some();
    Ok((!(built && before.is_some_and(|b| b.inputs == inputs && b.game_dir == copy))).then_some(dir))
}

/// Whether an addon change is waiting for F1 Manager 2024 to close: what Play would place for the copy Play uses
/// differs from what it placed last, and the game runs, so [`tidy`] leaves the files as they are until it closes.
pub fn waits(root: &Path) -> bool {
    waits_with(
        root,
        &running_or_starting,
        play_copy(root).as_deref(),
        super::Place::current(),
    )
}

/// [`waits`] with `running` listing the F1 Manager 2024 processes, the copy Play uses, `copy`, and the place it keeps
/// the files in.
pub fn waits_with(
    root: &Path,
    running: &dyn Fn() -> Vec<Running>,
    copy: Option<&Path>,
    place: super::Place,
) -> bool {
    copy.is_some_and(|copy| matches!(stale(root, copy, place), Ok(Some(_))))
        && (!running().is_empty() || starting_elsewhere(root, crate::catalog::now_secs()))
}

/// While F1 Manager 2024 runs: the newest career's look when it is not the one the build mounted at launch, so the
/// game has to restart to load it.
pub fn stale_look(root: &Path, game_dir: &Path) -> Option<StaleLook> {
    if running_or_starting().is_empty() {
        return None;
    }
    let built = super::build::saved(&super::build::build_dir(root))?;
    let want = super::saves::look::current(root, &super::saves::folder_for(Some(game_dir))?);
    outdated(&built.look?, built.look_custom_team, want)
}

fn outdated(mounted: &str, mounted_own_team: Option<bool>, want: Look) -> Option<StaleLook> {
    let own_team = mounted_own_team.is_some_and(|m| m != want.custom_team);
    (own_team || want.id_or_stock() != mounted).then_some(StaleLook {
        own_team: own_team && want.custom_team,
        career: want.name,
    })
}

/// Takes every file the launcher placed back out of the copy it placed them in, once no F1 Manager 2024 runs;
/// they go back in at the next Play or addon change.
pub fn restore(root: &Path) -> Result<Vec<String>> {
    match running_or_starting().first() {
        Some(r) if r.pid == 0 => {
            return Err(Error::Other(
                "F1 Manager 2024 is starting; close it, then restore its files".into(),
            ));
        }
        Some(r) => {
            return Err(Error::Other(format!(
                "F1 Manager 2024 is running (pid {}); close it, then restore its files",
                r.pid
            )));
        }
        None => {}
    }
    let store = Store::new(root);
    let inputs = play_copy(root)
        .and_then(|copy| {
            let dir = super::files_dir(&copy).ok()?;
            Some(addons::inputs(&store, &copy, &dir, &launcher()))
        })
        .unwrap_or_default();
    let _held = applying();
    let mut lines = applied::restore(&store, &inputs)?;
    if let Some(copy) = play_copy(root) {
        lines.extend(super::stand_in::restore_recorded(&store, &copy, false));
    }
    Ok(lines)
}

/// What Play would do for the copy in `game_dir`, without changing it: the build (made in the data folder), the
/// files it would place, replace or take out, and how it would start the game.
pub fn dry_run(root: &Path, game_dir: &Path, how: How) -> Result<Vec<String>> {
    let store = Store::new(root);
    let mut lines = vec![format!("copy {}", game_dir.display())];
    let on = !store.vanilla_active();
    let built = if on {
        build::run(root, game_dir)?
    } else {
        lines.push(format!(
            "profile {}: the game starts without addons",
            crate::profile::VANILLA
        ));
        build::Built::default()
    };
    lines.extend(built.lines);
    lines.extend(built.warnings.into_iter().map(|w| format!("warning: {w}")));
    if !built.problems.is_empty() {
        let summary = build::build_dir(root).join(build::SAVED_FILE);
        lines.push(format!("refuse: {}", build::refusal(&built.problems, &summary)));
        return Ok(lines);
    }
    lines.extend(
        careers_at_risk(root)
            .iter()
            .map(|a| format!("warning: {}", tracks::careers::line(a))),
    );
    let before = Applied::read(&store).filter(|a| a.game_dir == game_dir);
    let mods = super::files_dir(game_dir)?;
    let stood_in = super::stand_in::in_place(game_dir);
    for p in &built.files {
        if stood_in && p.name == native::win64_name(native::LOADER) {
            lines.push("load through the KeplerAPI.dll stand-in placed before".to_owned());
            continue;
        }
        let path = applied::target(game_dir, &mods, &p.name);
        let kept = before.as_ref().is_some_and(|b| {
            b.files_dir() == mods
                && b.files.iter().any(|f| {
                    f.name == p.name
                        && sha256_opt(&path).ok().flatten().as_deref() == Some(f.sha256.as_str())
                        && sha256_file(&p.src).ok().as_deref() == Some(f.sha256.as_str())
                })
        });
        lines.push(if kept {
            format!("keep {} (placed before)", path.display())
        } else {
            format!("place {} from {}", path.display(), p.src.display())
        });
    }
    if let Some(b) = &before {
        for f in &b.files {
            if b.files_dir() != mods || !built.files.iter().any(|p| p.name == f.name) {
                lines.push(format!("take out {}", b.target(&f.name).display()));
            }
        }
    }
    if on && built.files.iter().any(|p| native::is_native(&p.name)) {
        lines.push(format!(
            "write {} for the session (its folder for native.log, and a room's session grant)",
            native::grant_path(game_dir).display()
        ));
    }
    let way = route(game_dir, how);
    if let Ok(Route::Heroic(app)) = &way
        && on
        && built.files.iter().any(|p| native::is_native(&p.name))
        && !heroic::has_override(app)
    {
        lines.push(format!(
            "set {}=version=n,b in {}",
            heroic::ENV_KEY,
            app.config_path().unwrap_or_default().display()
        ));
    }
    lines.push(match way {
        Ok(Route::Steam(install)) => {
            let args = steam_args(cfg!(target_os = "linux"), &player_options(&install));
            let args: String = args.iter().map(|a| format!(" {a}")).collect();
            format!(
                "start steam -applaunch {APP_ID}{args} ({})",
                install.steam_root.display()
            )
        }
        Ok(Route::Epic(app)) => format!("open {}", app.launch_uri().unwrap_or_default()),
        Ok(Route::Heroic(app)) => format!(
            "open {}",
            app.launch_uri(&heroic_args(cfg!(target_os = "linux"), &app))
                .unwrap_or_default()
        ),
        Ok(Route::Direct) => format!("start {}", game_dir.join(EXE).display()),
        Err(e) => format!("can't start it: {e}"),
    });
    Ok(lines)
}

#[cfg(test)]
mod look_tests {
    use super::*;
    use crate::games::f1_manager_24::saves::look::Basis;

    const SEASON: &str = "swofty.f1m-seasons-2026/2026";

    fn want(id: &str, custom_team: bool) -> Look {
        Look {
            id: Some(id.to_owned()),
            name: "2026".to_owned(),
            basis: Basis::Newest,
            why: String::new(),
            custom_team,
        }
    }

    fn own_team(mounted_own_team: Option<bool>, want: Look) -> Option<bool> {
        outdated(SEASON, mounted_own_team, want).map(|s| s.own_team)
    }

    #[test]
    fn a_running_game_is_outdated_when_the_career_is_made_another_way_and_that_changes_its_cars() {
        assert_eq!(own_team(Some(false), want(SEASON, false)), None);
        assert_eq!(own_team(Some(true), want(SEASON, true)), None);
        assert_eq!(own_team(Some(false), want(SEASON, true)), Some(true));
        assert_eq!(own_team(Some(true), want(SEASON, false)), Some(false));
        assert_eq!(own_team(Some(false), want("stock", true)), Some(true));
        assert_eq!(own_team(Some(false), want("stock", false)), Some(false));
        assert_eq!(own_team(None, want(SEASON, true)), None);
    }
}
