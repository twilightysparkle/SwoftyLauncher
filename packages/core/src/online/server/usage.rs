//! Anonymised usage reports.
//!
//! Release builds report, every five minutes while the launcher is open and
//! during each modded session, which launcher version is running on which
//! kind of system, which game it is for (the one picked in the launcher, or
//! the one the session plays), which store the game copy is from (Steam, the
//! EA app, the Epic Games Launcher or unknown), which addons a session plays
//! with and their versions (for one not from the Addon Browser also the name
//! and author its manifest gives), and how each session ended: quit, crash,
//! stopped by the player, closed with a fault on the way out (and the module
//! and offset of that fault), or unknown, with the exit code when the session
//! could read it. A report carries a random id
//! made for this install and nothing that identifies the player. The room
//! modules ask whether reports are on right before they tell the room server
//! how a connection to the relay ended, which it counts by day and game
//! without the install, the player or the room. Nothing is
//! sent until the offline play terms, which say so, are accepted; builds from
//! source have no address to send to.

use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::game::{GameId, StoreId};
use crate::games::{Exit, Probe};
use crate::install::Source;
use crate::session::SessionEnd;

pub const INTERVAL: Duration = Duration::from_secs(300);
const TIMEOUT: Duration = Duration::from_secs(10);
const END_TIMEOUT: Duration = Duration::from_secs(5);
/// The most addons a session start lists.
pub const MAX_ADDONS: usize = 200;
/// The most bytes the addons of a session start take, which keeps its report well under the 64 KiB the server reads.
const MAX_ADDON_BYTES: usize = 40 * 1024;
/// The most characters of a local addon's name or author a session start carries.
const MAX_LABEL_CHARS: usize = 64;

/// Where reports go: `SWOFTY_USAGE_URL` at run time, else the address baked in
/// at build time. `SWOFTY_USAGE=0` turns reporting off.
pub fn endpoint() -> Option<String> {
    if std::env::var_os("SWOFTY_USAGE").is_some_and(|v| v == "0") {
        return None;
    }
    std::env::var("SWOFTY_USAGE_URL")
        .ok()
        .or_else(|| option_env!("SWOFTY_USAGE_URL").map(str::to_owned))
        .map(|u| u.trim().trim_end_matches('/').to_owned())
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
}

pub fn enabled(data: &Path) -> bool {
    endpoint().is_some() && crate::offline::is_accepted(data)
}

fn id_path(data: &Path) -> PathBuf {
    data.join("state/install-id")
}

/// This install's random id, made on first use.
pub fn install_id(data: &Path) -> Option<String> {
    let path = id_path(data);
    if let Ok(text) = std::fs::read_to_string(&path) {
        let id = text.trim();
        if id.len() == 32
            && id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Some(id.to_owned());
        }
    }
    let id = random_hex(2);
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::write(&path, format!("{id}\n")).ok()?;
    Some(id)
}

pub(crate) fn random_hex(words: usize) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    (0..words)
        .map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(nanos);
            h.write_u32(std::process::id());
            h.write_usize(i);
            format!("{:016x}", h.finish())
        })
        .collect()
}

pub fn os() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        "linux" => {
            let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
            if release.lines().any(|l| l.trim() == "ID=steamos") {
                "steamos"
            } else {
                "linux"
            }
        }
        _ => "other",
    }
}

pub fn platform(source: Source) -> &'static str {
    match source {
        Source::Steam => "steam",
        Source::EaApp => "ea",
        Source::Unknown => "unknown",
    }
}

fn store_platform(store: Option<StoreId>) -> &'static str {
    store.map_or("unknown", |s| s.id())
}

/// The store of the copy Play uses for `game`, or unknown when no copy is found.
pub fn play_platform(data: &Path, game: GameId) -> &'static str {
    let config = crate::store::Store::new(data).config();
    match game {
        GameId::F1_25 => {
            crate::game_folder::copies::find_active(&config).map_or("unknown", |c| platform(c.source))
        }
        _ => crate::games::def(game)
            .play_copy(&config)
            .map_or("unknown", |c| store_platform(c.store)),
    }
}

/// The store of `game`'s copy in `dir`, or unknown when it is none the launcher finds in a store.
pub fn copy_platform(data: &Path, game: GameId, dir: &Path) -> &'static str {
    if game == GameId::F1_25 {
        return platform(Source::detect(dir));
    }
    let config = crate::store::Store::new(data).config();
    crate::games::def(game)
        .find(&Probe::here(&config))
        .into_iter()
        .find(|c| crate::game_folder::copies::same_dir(&c.dir, dir))
        .map_or("unknown", |c| store_platform(c.store))
}

/// The ids of the games the usage server takes events for (`KNOWN_GAMES` in its `games.py`); it turns away every
/// event that names another.
#[cfg(test)]
const SERVER_GAMES: [&str; 3] = ["f1_25", "overcooked_2", "f1_manager_24"];

#[derive(Debug, Serialize, PartialEq)]
pub struct Event {
    pub kind: &'static str,
    pub game: &'static str,
    pub install: String,
    pub version: String,
    pub os: &'static str,
    pub platform: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crash_code: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fault: Option<String>,
    /// The addons a session plays with, on its start only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub addons: Vec<UsedAddon>,
}

/// Where an addon a session plays with came from.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum AddonSource {
    /// Installed from the Addon Browser, at the version it was installed at.
    Browser,
    /// Installed some other way, or changed since it was installed.
    Local,
}

/// An addon that a session plays with. One from the Addon Browser goes by its id; a local one also carries the
/// name and author its manifest gives, since the server has no record of it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UsedAddon {
    pub id: String,
    pub version: String,
    pub source: AddonSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

impl UsedAddon {
    fn of(m: &crate::manifest::AddonManifest, source: AddonSource) -> Self {
        let local = source == AddonSource::Local;
        Self {
            id: m.id.clone(),
            version: m.version.to_string(),
            source,
            name: local.then(|| label(&m.name)),
            author: local.then(|| label(&m.author)),
        }
    }
}

/// `text` on one line: control characters taken out, each run of whitespace as one space, trimmed, and at most
/// [`MAX_LABEL_CHARS`] characters.
pub(crate) fn label(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|c| c.is_whitespace() || !c.is_control())
        .collect();
    let line = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars()
        .take(MAX_LABEL_CHARS)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

impl Event {
    pub fn new(kind: &'static str, game: GameId, install: &str, platform: &'static str) -> Self {
        Self {
            kind,
            game: game.id(),
            install: install.to_owned(),
            version: crate::updates::release::current_build().to_string(),
            os: os(),
            platform,
            session: None,
            exit_code: None,
            seconds: None,
            end: None,
            crash_code: None,
            fault: None,
            addons: Vec::new(),
        }
    }

    /// A session's last report. Servers before `end` was added require an
    /// integer exit code, so a code the session could not read goes as -1,
    /// the value they always had for it.
    pub fn session_end(
        game: GameId,
        install: &str,
        platform: &'static str,
        session: &str,
        seconds: u64,
        end: &SessionEnd,
    ) -> Self {
        Self {
            session: Some(session.to_owned()),
            exit_code: Some(end.exit_code.unwrap_or(-1)),
            seconds: Some(seconds),
            end: Some(end.end.as_str()),
            crash_code: end.crash_code,
            fault: end.fault.clone(),
            ..Self::new("session_end", game, install, platform)
        }
    }
}

/// Post one report; failures are dropped.
pub fn send(url: &str, event: &Event, timeout: Duration) -> bool {
    let Ok(body) = serde_json::to_vec(event) else {
        return false;
    };
    ureq::post(&format!("{url}/v1/events"))
        .header(
            "User-Agent",
            concat!("swofty-launcher/", env!("CARGO_PKG_VERSION")),
        )
        .header("Content-Type", "application/json")
        .config()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .send(&body[..])
        .is_ok_and(|r| r.status().is_success())
}

/// Report that the launcher is open, now and every [INTERVAL] while the
/// process runs, for the game picked in it then. Each report checks the terms
/// first, so accepting them later starts reporting without a restart.
pub fn launcher_heartbeats(data: PathBuf) {
    if endpoint().is_none() {
        return;
    }
    std::thread::Builder::new()
        .name("usage".into())
        .spawn(move || {
            loop {
                if let (Some(url), true) = (endpoint(), crate::offline::is_accepted(&data))
                    && let Some(id) = install_id(&data)
                {
                    let game = crate::store::Store::new(&data).config().picked_game();
                    let event = Event::new("launcher", game, &id, play_platform(&data, game));
                    send(&url, &event, TIMEOUT);
                }
                std::thread::sleep(INTERVAL);
            }
        })
        .ok();
}

/// The addons a session of `game` plays with, as [`for_report`] lists them: for F1 25 the load order of `profile`,
/// the profile built into the copy for it, and for another game the ones on in its own store. Addons built into the
/// launcher are left out, and none are listed when they can't be read.
fn session_addons(data: &Path, game: GameId, profile: Option<&str>) -> Vec<UsedAddon> {
    let addons = match (game, profile) {
        (GameId::F1_25, Some(profile)) => {
            profile_addons(&crate::store::Store::new(data), profile).unwrap_or_default()
        }
        (GameId::F1_25, None) => Vec::new(),
        _ => store_addons(data, game),
    };
    for_report(addons)
}

/// `addons` with the ones from the Addon Browser first, each kind in its own order, cut to what a report has room
/// for, so the caps drop local addons before any from the Addon Browser.
fn for_report(mut addons: Vec<UsedAddon>) -> Vec<UsedAddon> {
    addons.sort_by_key(|a| a.source);
    capped(addons)
}

/// The first of `addons` a report has room for: at most [`MAX_ADDONS`], in at most [`MAX_ADDON_BYTES`] of JSON.
fn capped(addons: Vec<UsedAddon>) -> Vec<UsedAddon> {
    let mut bytes = 0;
    addons
        .into_iter()
        .take(MAX_ADDONS)
        .take_while(|a| {
            bytes += serde_json::to_string(a).map_or(MAX_ADDON_BYTES + 1, |json| json.len() + ",".len());
            bytes <= MAX_ADDON_BYTES
        })
        .collect()
}

fn profile_addons(store: &crate::store::Store, profile: &str) -> crate::Result<Vec<UsedAddon>> {
    let profile = store.profile(profile)?;
    let installed = store.addons()?;
    let order = crate::profile::resolver::resolve(&profile, &installed)?.order;
    Ok(order
        .iter()
        .filter_map(|id| installed.get(id))
        .filter(|m| !store.is_builtin(&m.id))
        .map(|m| {
            let source = if crate::catalog::installed_from(store, m).is_some() {
                AddonSource::Browser
            } else {
                AddonSource::Local
            };
            UsedAddon::of(m, source)
        })
        .collect())
}

/// A game's own store keeps no record of where an addon came from, so an addon counts as one from the Addon
/// Browser when the game's catalog lists its id at its installed version, and as a local one otherwise.
fn store_addons(data: &Path, game: GameId) -> Vec<UsedAddon> {
    let Some(store) = crate::games::def(game).addons else {
        return Vec::new();
    };
    let catalog = store.feed(data).cached().unwrap_or_default();
    let listed = |m: &crate::manifest::AddonManifest| {
        catalog
            .iter()
            .any(|a| a.id == m.id && a.latest.iter().chain(&a.versions).any(|v| v.version == m.version))
    };
    store
        .list(data)
        .addons
        .into_iter()
        .filter(|a| a.enabled)
        .map(|a| {
            let source = if listed(&a.manifest) {
                AddonSource::Browser
            } else {
                AddonSource::Local
            };
            UsedAddon::of(&a.manifest, source)
        })
        .collect()
}

/// One modded session of a game: reported when it starts, every [INTERVAL]
/// while it runs, and when the game exits.
pub struct Session {
    url: String,
    install: String,
    game: GameId,
    platform: &'static str,
    id: String,
    started: Instant,
    stop: Arc<AtomicBool>,
}

impl Session {
    /// A session of `game`'s copy in `dir`. `profile` is the F1 25 profile the launcher built into the copy for
    /// it, if any; another game's session plays the addons on in its own store.
    pub fn start(data: &Path, game: GameId, dir: &Path, profile: Option<&str>) -> Option<Self> {
        if !enabled(data) {
            return None;
        }
        let session = Self {
            url: endpoint()?,
            install: install_id(data)?,
            game,
            platform: copy_platform(data, game, dir),
            id: random_hex(1),
            started: Instant::now(),
            stop: Arc::new(AtomicBool::new(false)),
        };
        let (url, install, platform, id, stop) = (
            session.url.clone(),
            session.install.clone(),
            session.platform,
            session.id.clone(),
            session.stop.clone(),
        );
        let (data, profile) = (data.to_path_buf(), profile.map(str::to_owned));
        std::thread::Builder::new()
            .name("usage-session".into())
            .spawn(move || {
                let event = |kind| Event {
                    session: Some(id.clone()),
                    ..Event::new(kind, game, &install, platform)
                };
                let start = Event {
                    addons: session_addons(&data, game, profile.as_deref()),
                    ..event("session_start")
                };
                send(&url, &start, TIMEOUT);
                let mut last = Instant::now();
                while !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_secs(1));
                    if last.elapsed() >= INTERVAL && !stop.load(Ordering::Relaxed) {
                        send(&url, &event("session"), TIMEOUT);
                        last = Instant::now();
                    }
                }
            })
            .ok()?;
        Some(session)
    }

    pub fn end(self, end: &SessionEnd) {
        self.stop.store(true, Ordering::Relaxed);
        let event = Event::session_end(
            self.game,
            &self.install,
            self.platform,
            &self.id,
            self.started.elapsed().as_secs(),
            end,
        );
        send(&self.url, &event, END_TIMEOUT);
    }
}

impl Drop for Session {
    /// A session dropped before its end stops reporting that it runs; the server takes it as lost.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// How often [`follow`] looks for the process it follows.
const FOLLOW_POLL: Duration = Duration::from_secs(1);

/// Reports the session of `game`'s copy in `dir` that the process `pid` plays, for a start that nothing waits on
/// (a Steam launch option that becomes the game, a CLI start that returns), until the process exits. The exit
/// code is read where the system keeps it for a process this one didn't start (Windows); elsewhere the end is
/// unknown.
pub fn follow(data: &Path, game: GameId, dir: &Path, pid: u32) {
    let probe = crate::platform::process::ExitProbe::open(pid).ok();
    let Some(born) = crate::platform::process::started_at(pid) else {
        return;
    };
    let Some(session) = Session::start(data, game, dir, None) else {
        return;
    };
    while runs(pid, born, probe.as_ref()) {
        std::thread::sleep(FOLLOW_POLL);
    }
    let exit = probe.and_then(|p| p.exit_code()).map_or(Exit::Gone, Exit::Code);
    session.end(&exit.session_end(game.info().name, false));
}

/// Whether `pid` still runs the process that started at `born`, not one that took its pid after it exited.
fn runs(pid: u32, born: SystemTime, probe: Option<&crate::platform::process::ExitProbe>) -> bool {
    if let Some(probe) = probe {
        return probe.exit_code().is_none();
    }
    let Some(now) = crate::platform::process::started_at(pid) else {
        return false;
    };
    let apart = now.duration_since(born).unwrap_or_else(|e| e.duration());
    apart < Duration::from_secs(2) && crate::platform::process::alive(pid)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;
    use crate::session::Ending;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("swofty-usage-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn install_id_is_made_once() {
        let d = temp("id");
        let id = install_id(&d).unwrap();
        assert_eq!(id.len(), 32);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(install_id(&d).unwrap(), id);
        std::fs::write(id_path(&d), "not an id\n").unwrap();
        assert_ne!(install_id(&d).unwrap(), id);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn ids_differ() {
        assert_ne!(random_hex(2), random_hex(2));
        assert_eq!(random_hex(1).len(), 16);
    }

    #[test]
    fn events_carry_only_what_the_server_reads() {
        let crash = SessionEnd {
            end: Ending::Crash,
            exit_code: Some(-1),
            crash_code: Some(0xc000_0005),
            fault: None,
            reason: "the mod loader saw an unhandled exception".into(),
        };
        let event = Event::session_end(
            GameId::F1_25,
            &"a".repeat(32),
            "ea",
            "0123456789abcdef",
            42,
            &crash,
        );
        let json: serde_json::Value = serde_json::to_value(&event).unwrap();
        let mut keys: Vec<&str> = json.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "crash_code",
                "end",
                "exit_code",
                "game",
                "install",
                "kind",
                "os",
                "platform",
                "seconds",
                "session",
                "version"
            ]
        );
        assert_eq!(
            (&json["end"], &json["exit_code"], &json["crash_code"]),
            (&"crash".into(), &(-1).into(), &0xc000_0005u32.into())
        );
        assert_eq!(json["platform"], "ea");
        assert_eq!(json["game"], "f1_25");
        let launcher = serde_json::to_value(Event::new(
            "launcher",
            GameId::Overcooked2,
            &"b".repeat(32),
            "steam",
        ))
        .unwrap();
        assert_eq!(launcher.as_object().unwrap().len(), 6);
        assert_eq!(launcher["os"], os());
        assert_eq!(launcher["platform"], "steam");
        assert_eq!(launcher["game"], "overcooked_2");
    }

    #[test]
    fn every_game_is_one_the_server_takes_events_for() {
        for game in GameId::ALL {
            assert!(
                SERVER_GAMES.contains(&game.id()),
                "the usage server turns away every event for a game its games.py KNOWN_GAMES doesn't list: add {} \
                 there and deploy the server before a launcher sends it, then add it to SERVER_GAMES",
                game.id()
            );
        }
    }

    #[test]
    fn the_launcher_reports_the_game_picked_in_it_and_the_store_of_its_copy() {
        let d = temp("picked");
        let store = crate::store::Store::new(&d);
        assert_eq!(store.config().picked_game(), GameId::F1_25);
        for (picked, want) in [
            ("overcooked_2", GameId::Overcooked2),
            ("f1_25", GameId::F1_25),
            ("minecraft", GameId::F1_25),
        ] {
            let mut config = store.config();
            config.game = Some(picked.into());
            store.save_config(&config).unwrap();
            assert_eq!(store.config().picked_game(), want);
        }
        assert_eq!(
            copy_platform(&d, GameId::Overcooked2, &d.join("no copy")),
            "unknown"
        );
        assert_eq!(
            store_platform(Some(StoreId::Epic {
                exe: "Overcooked2.exe"
            })),
            "epic"
        );
        assert_eq!(store_platform(Some(StoreId::Steam { app_id: 728_880 })), "steam");
        assert_eq!(store_platform(None), "unknown");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_followed_process_runs_until_it_exits_and_only_while_the_pid_is_still_its_own() {
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        let born = crate::platform::process::started_at(pid).unwrap();
        assert!(runs(pid, born, None));
        let earlier = born.checked_sub(Duration::from_secs(60)).unwrap();
        assert!(!runs(pid, earlier, None), "another process took the pid");
        child.kill().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while runs(pid, born, None) {
            assert!(
                Instant::now() < deadline,
                "a killed process waiting to be reaped still runs"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        child.wait().unwrap();
        assert!(!runs(pid, born, None));
    }

    #[test]
    fn an_unread_exit_code_goes_as_minus_one_beside_its_end() {
        let unknown = SessionEnd {
            end: Ending::Unknown,
            exit_code: None,
            crash_code: None,
            fault: None,
            reason: "the EA app started F1 25".into(),
        };
        let json = serde_json::to_value(Event::session_end(
            GameId::F1_25,
            &"a".repeat(32),
            "unknown",
            "0123456789abcdef",
            7,
            &unknown,
        ))
        .unwrap();
        assert_eq!(
            (&json["exit_code"], &json["end"]),
            (&(-1).into(), &"unknown".into())
        );
        assert!(json.get("crash_code").is_none());
        assert!(json.get("reason").is_none());
        let stopped = SessionEnd {
            end: Ending::Stopped,
            exit_code: Some(1),
            ..unknown
        };
        let json = serde_json::to_value(Event::session_end(
            GameId::F1_25,
            &"a".repeat(32),
            "unknown",
            "0123456789abcdef",
            7,
            &stopped,
        ))
        .unwrap();
        assert_eq!((&json["exit_code"], &json["end"]), (&1.into(), &"stopped".into()));
    }

    #[test]
    fn a_fault_on_the_way_out_goes_under_its_own_name_with_its_place() {
        let closed = SessionEnd {
            end: Ending::ClosedFault,
            exit_code: Some(0xc000_0005u32 as i32),
            crash_code: Some(0xc000_0005),
            fault: Some("ntdll.dll+0x1d868".into()),
            reason: "F1 25 was closed and faulted on the way out".into(),
        };
        let json = serde_json::to_value(Event::session_end(
            GameId::F1_25,
            &"a".repeat(32),
            "steam",
            "0123456789abcdef",
            7,
            &closed,
        ))
        .unwrap();
        assert_eq!(
            (&json["end"], &json["fault"], &json["crash_code"]),
            (
                &"closed_fault".into(),
                &"ntdll.dll+0x1d868".into(),
                &0xc000_0005u32.into()
            )
        );
        assert_eq!(serde_json::to_value(closed.end).unwrap(), json["end"]);
    }

    #[test]
    fn nothing_is_sent_before_the_terms_are_accepted() {
        let d = temp("terms");
        assert!(!enabled(&d));
        for game in GameId::ALL {
            assert!(Session::start(&d, game, &d, None).is_none());
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn send_posts_json() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = vec![0u8; 8192];
            let mut got = Vec::new();
            loop {
                let n = stream.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got);
                if let Some(head) = text.find("\r\n\r\n") {
                    let len = text[..head]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if got.len() >= head + 4 + len {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            stream
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .unwrap();
            String::from_utf8(got).unwrap()
        });
        assert!(send(
            &url,
            &Event::new("launcher", GameId::Overcooked2, &"c".repeat(32), "ea"),
            TIMEOUT
        ));
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/events "));
        let body: serde_json::Value =
            serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(body["kind"], "launcher");
        assert_eq!(body["install"], "c".repeat(32));
        assert_eq!(body["platform"], "ea");
        assert_eq!(body["game"], "overcooked_2");
    }

    #[test]
    fn the_platform_is_the_store_of_the_copy_play_uses() {
        let d = temp("platform");
        let (ea, other) = (d.join("ea/F1 25"), d.join("other/F1 25"));
        for dir in [&ea, &other] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(crate::GAME_EXE), b"MZ").unwrap();
        }
        std::fs::create_dir_all(ea.join("__Installer")).unwrap();
        std::fs::write(
            ea.join(crate::platform::ea_app::MARKER),
            "<contentID>1</contentID>",
        )
        .unwrap();
        assert_eq!(platform(Source::detect(&ea)), "ea");
        assert_eq!(platform(Source::detect(&other)), "unknown");
        assert_eq!(platform(Source::Steam), "steam");
        let data = d.join("data");
        let store = crate::store::Store::new(&data);
        for (dir, want) in [(&ea, "ea"), (&other, "unknown")] {
            let mut config = store.config();
            crate::game_folder::copies::add(&mut config, dir).unwrap();
            store.save_config(&config).unwrap();
            assert_eq!(play_platform(&data, GameId::F1_25), want);
            assert_eq!(copy_platform(&data, GameId::F1_25, dir), want);
        }
        std::fs::remove_dir_all(&d).ok();
    }

    fn used(id: &str, version: &str) -> UsedAddon {
        UsedAddon {
            id: id.into(),
            version: version.into(),
            source: AddonSource::Browser,
            name: None,
            author: None,
        }
    }

    fn local(id: &str, version: &str, name: &str, author: &str) -> UsedAddon {
        UsedAddon {
            id: id.into(),
            version: version.into(),
            source: AddonSource::Local,
            name: Some(name.into()),
            author: Some(author.into()),
        }
    }

    #[test]
    fn only_a_session_start_with_addons_carries_them() {
        let start = Event {
            session: Some("0123456789abcdef".into()),
            addons: vec![
                used("t.cars", "1.2.0"),
                used("t.tracks", "0.3.1"),
                local("t.mine", "0.1.0", "Mine", ""),
            ],
            ..Event::new("session_start", GameId::F1_25, &"a".repeat(32), "steam")
        };
        let json = serde_json::to_value(&start).unwrap();
        assert_eq!(
            json["addons"],
            serde_json::json!([
                { "id": "t.cars", "version": "1.2.0", "source": "browser" },
                { "id": "t.tracks", "version": "0.3.1", "source": "browser" },
                { "id": "t.mine", "version": "0.1.0", "source": "local", "name": "Mine", "author": "" },
            ])
        );
        let bare = serde_json::to_value(Event {
            addons: Vec::new(),
            ..start
        })
        .unwrap();
        assert!(bare.get("addons").is_none());
        assert_eq!(bare.as_object().unwrap().len(), 7);
    }

    fn f1_addon(store: &crate::store::Store, id: &str) {
        f1_named(store, id, id, "a");
    }

    fn f1_named(store: &crate::store::Store, id: &str, name: &str, author: &str) {
        let dir = store.addons_dir().join(id);
        std::fs::create_dir_all(dir.join("db")).unwrap();
        std::fs::write(dir.join("db/ops.json"), "1").unwrap();
        let manifest = serde_json::json!({
            "schema_version": 1, "id": id, "name": name, "version": "1.2.0", "author": author,
            "compat": { "game": "f1_25" }, "kind": ["database"], "operations": { "database": ["db/ops.json"] },
        });
        std::fs::write(dir.join("swofty.json"), manifest.to_string()).unwrap();
    }

    #[test]
    fn an_f1_session_lists_the_addons_in_the_profile_built_for_it_with_the_addon_browser_ones_first() {
        let d = temp("f1-addons");
        let store = crate::store::Store::new(&d);
        for id in ["t.browser", "t.off"] {
            f1_addon(&store, id);
        }
        f1_named(&store, "t.local", "  My\tLocal\u{7} Mod ", "Someone\n Else");
        let v: crate::catalog::Version = serde_json::from_value(serde_json::json!({
            "version": "1.2.0", "size": 1, "sha256": "ab".repeat(32), "url": "u",
        }))
        .unwrap();
        for id in ["t.browser", "t.off"] {
            crate::catalog::record_install(&store, id, &v).unwrap();
        }
        let mut grid = crate::profile::Profile::new("grid");
        for id in ["t.local", "t.browser"] {
            grid.set_enabled(id, true).unwrap();
        }
        store.save_profile(&grid).unwrap();
        assert_eq!(
            session_addons(&d, GameId::F1_25, Some("grid")),
            [
                used("t.browser", "1.2.0"),
                local("t.local", "1.2.0", "My Local Mod", "Someone Else")
            ]
        );
        assert!(session_addons(&d, GameId::F1_25, None).is_empty());
        assert!(session_addons(&d, GameId::F1_25, Some(crate::profile::VANILLA)).is_empty());
        assert!(session_addons(&d, GameId::F1_25, Some("deleted")).is_empty());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn an_overcooked_2_session_lists_the_addons_on_and_those_its_catalog_lists_at_their_version_first() {
        let d = temp("oc2-addons");
        let oc2 = crate::games::overcooked_2::addons::Store::new(&d);
        for (id, version) in [
            ("t.listed", "1.0.0"),
            ("t.local", "1.0.0"),
            ("t.edited", "1.1.0"),
            ("t.off", "1.0.0"),
            ("t.older", "0.9.0"),
        ] {
            let dir = oc2.addons_dir().join(id);
            std::fs::create_dir_all(&dir).unwrap();
            let manifest = serde_json::json!({
                "id": id, "name": id, "version": version, "compat": { "game": "overcooked_2" },
            });
            std::fs::write(dir.join("swofty.json"), manifest.to_string()).unwrap();
        }
        for id in ["t.listed", "t.local", "t.edited", "t.older"] {
            oc2.set_enabled(id, true).unwrap();
        }
        let version =
            |v: &str| serde_json::json!({ "version": v, "size": 1, "sha256": "ab".repeat(32), "url": "u" });
        let catalog = serde_json::json!({ "addons": [
            { "id": "t.listed", "name": "Listed", "versions": [version("1.0.0")] },
            { "id": "t.edited", "name": "Edited", "versions": [version("1.0.0")] },
            { "id": "t.off", "name": "Off", "versions": [version("1.0.0")] },
            { "id": "t.older", "name": "Older", "latest": version("1.0.0"), "versions": [version("0.9.0")] },
        ]});
        std::fs::write(oc2.catalog_path(), catalog.to_string()).unwrap();
        assert_eq!(
            session_addons(&d, GameId::Overcooked2, None),
            [
                used("t.listed", "1.0.0"),
                used("t.older", "0.9.0"),
                local("t.edited", "1.1.0", "t.edited", ""),
                local("t.local", "1.0.0", "t.local", ""),
            ]
        );
        std::fs::remove_file(oc2.catalog_path()).unwrap();
        assert_eq!(
            session_addons(&d, GameId::Overcooked2, None),
            [
                local("t.edited", "1.1.0", "t.edited", ""),
                local("t.listed", "1.0.0", "t.listed", ""),
                local("t.local", "1.0.0", "t.local", ""),
                local("t.older", "0.9.0", "t.older", ""),
            ]
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_session_start_lists_the_addons_a_report_has_room_for() {
        let many: Vec<UsedAddon> = (0..MAX_ADDONS + 50)
            .map(|i| used(&format!("t.addon-{i}"), "1.0.0"))
            .collect();
        assert_eq!(capped(many.clone()), many[..MAX_ADDONS]);
        let long: Vec<UsedAddon> = (0..MAX_ADDONS)
            .map(|i| used(&format!("{i:0>256}"), "10.20.30-beta.1"))
            .collect();
        let kept = capped(long.clone());
        assert!(!kept.is_empty() && kept.len() < MAX_ADDONS);
        assert_eq!(kept, long[..kept.len()]);
        let start = Event {
            session: Some("0123456789abcdef".into()),
            addons: kept,
            ..Event::new("session_start", GameId::Overcooked2, &"a".repeat(32), "unknown")
        };
        assert!(serde_json::to_vec(&start).unwrap().len() < SERVER_BODY_MAX - 16 * 1024);
    }

    /// The most bytes of a report the usage server reads (`BODY_MAX` in its `usage.py`).
    const SERVER_BODY_MAX: usize = 64 * 1024;

    #[test]
    fn local_addons_go_after_the_addon_browser_ones_so_the_caps_drop_them_first() {
        let typical: Vec<UsedAddon> = (0..MAX_ADDONS)
            .map(|i| {
                local(
                    &format!("someone.addon-number-{i:0>4}"),
                    "1.0.0",
                    &format!("An Addon Called {i:0>4} Here"),
                    "Some Author",
                )
            })
            .collect();
        assert_eq!(
            for_report(typical.clone()),
            typical,
            "a full list of typical names fits"
        );
        let browser: Vec<UsedAddon> = (0..60)
            .map(|i| used(&format!("t.browser-{i}"), "1.0.0"))
            .collect();
        let long: Vec<UsedAddon> = (0..MAX_ADDONS)
            .map(|i| {
                local(
                    &format!("{i:0>64}"),
                    "10.20.30-beta.1",
                    &"é".repeat(MAX_LABEL_CHARS),
                    &"\"".repeat(MAX_LABEL_CHARS),
                )
            })
            .collect();
        let mixed: Vec<UsedAddon> = long
            .iter()
            .cloned()
            .zip(browser.iter().cloned())
            .flat_map(|(l, b)| [l, b])
            .chain(long[60..].iter().cloned())
            .collect();
        let kept = for_report(mixed);
        assert_eq!(kept[..browser.len()], browser[..]);
        assert!(kept.len() > browser.len() && kept.len() < browser.len() + long.len());
        assert_eq!(kept[browser.len()..], long[..kept.len() - browser.len()]);
        let bytes = serde_json::to_vec(&kept).unwrap().len();
        assert!(bytes <= MAX_ADDON_BYTES + 2, "{bytes}");
        let start = Event {
            session: Some("0123456789abcdef".into()),
            addons: kept,
            ..Event::new("session_start", GameId::F1_25, &"a".repeat(32), "unknown")
        };
        assert!(serde_json::to_vec(&start).unwrap().len() < SERVER_BODY_MAX - 16 * 1024);
    }

    #[test]
    fn a_local_name_is_one_trimmed_line_of_at_most_64_characters() {
        assert_eq!(
            label("  My\tMod\u{7}\u{1b}[31m \r\n by\u{0}  me "),
            "My Mod[31m by me"
        );
        assert_eq!(label(&"é".repeat(100)), "é".repeat(MAX_LABEL_CHARS));
        assert_eq!(label(&format!("{} tail", "x".repeat(63))), "x".repeat(63));
        assert_eq!(label("\u{7}\n "), "");
        let m: crate::manifest::AddonManifest = serde_json::from_value(serde_json::json!({
            "schema_version": 1, "id": "t.a", "name": " Name\n", "version": "1.0.0", "author": "\tMe",
        }))
        .unwrap();
        assert_eq!(
            UsedAddon::of(&m, AddonSource::Local),
            local("t.a", "1.0.0", "Name", "Me")
        );
        assert_eq!(UsedAddon::of(&m, AddonSource::Browser), used("t.a", "1.0.0"));
    }
}
