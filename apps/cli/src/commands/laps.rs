use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Result, bail};
use clap::Subcommand;
use serde_json::Value;
use swofty_core::install::Game;
use swofty_core::online::server::api::{Api, Boards};
use swofty_core::online::server::integrity::{self, Module};
use swofty_core::online::timetrial::barred::{self, Barred};
use swofty_core::online::timetrial::fingerprint::{self, Played, Session, Setup};
use swofty_core::online::timetrial::queue::{Entry, Folder, Limits, Queue, unix_now};
use swofty_core::online::timetrial::upload::{self, Watcher};
use swofty_core::online::timetrial::{self, catalogue, token, unranked};
use swofty_core::session::{Config, LaunchRequest};
use swofty_core::store::Store;

use crate::commands::{Execute, Invocation};
use crate::console::output::say;

impl Execute for LapsCommand {
    fn execute(self, invocation: &Invocation) -> Result<ExitCode> {
        command(&invocation.store, &invocation.profile, self)
    }
}

#[derive(Subcommand)]
pub enum LapsCommand {
    #[command(about = "List the Time Trial laps waiting to upload and the ones sent, with their status")]
    List,
    #[command(about = "Upload the waiting laps now, or one lap file")]
    Upload {
        #[arg(help = "A .swlap file; without it every waiting lap is sent")]
        file: Option<PathBuf>,
    },
    #[command(about = "Print the address of the Time Trial boards")]
    Open,
    #[command(about = "Send one in-game bridge request file to the server and print the answer")]
    BridgeTest {
        #[arg(help = "A request in the format the game writes to swofty/tt/outbox")]
        file: PathBuf,
    },
    #[command(about = "Show a made-up lap position toast in the running Time Trial session")]
    ToastTest {
        #[arg(long, help = "Show the NEW RECORD form (position 1)")]
        record: bool,
    },
}

pub fn command(store: &Store, profile: &str, cmd: LapsCommand) -> Result<ExitCode> {
    match cmd {
        LapsCommand::List => list(store, profile),
        LapsCommand::Upload { file } => send(store, profile, file)?,
        LapsCommand::Open => println!("{}", timetrial::boards_url()),
        LapsCommand::BridgeTest { file } => bridge_test(store, &file)?,
        LapsCommand::ToastTest { record } => toast_test(store, record)?,
    }
    Ok(ExitCode::SUCCESS)
}

fn toast_test(store: &Store, record: bool) -> Result<()> {
    let doc = timetrial::toast::sample(unix_now(), record);
    timetrial::toast::write(&store.root, &doc)?;
    println!(
        "wrote {}; it shows within a second in a running Time Trial session",
        timetrial::toast::dir(&store.root).display()
    );
    Ok(())
}

fn bridge_test(store: &Store, file: &std::path::Path) -> Result<()> {
    let Some(token) = token(&store.root, &store.config()) else {
        bail!("Time Trial boards is off or you are not signed in");
    };
    let mut request: Value = serde_json::from_slice(&std::fs::read(file)?)?;
    let Some(object) = request.as_object_mut() else {
        bail!("{} is not a JSON object", file.display());
    };
    object.remove("seq");
    let answer = Api::new(&token).game_f1os(&request)?;
    println!("status {}", answer.get("status").unwrap_or(&Value::Null));
    match answer.get("body") {
        Some(Value::String(body)) => println!("{body}"),
        Some(other) => println!("{other}"),
        None => println!("(no body)"),
    }
    Ok(())
}

fn clock(ms: u64) -> String {
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

fn describe(e: &Entry) -> String {
    let (track, weather, ms, valid) = match (&e.done, &e.header) {
        (Some(d), _) => (d.track.clone(), d.weather.clone(), d.time_ms, d.valid),
        (None, Some(h)) => (
            h.board.track.clone(),
            h.board.weather.clone(),
            h.lap.time_ms,
            h.lap.valid,
        ),
        (None, None) => ("?".into(), String::new(), 0, false),
    };
    let state = match e.folder {
        Folder::Outbox => match e.waiting.as_ref().filter(|w| w.attempts > 0) {
            Some(w) => format!(
                "waiting (tried {}x: {})",
                w.attempts,
                w.last_error.as_deref().unwrap_or("")
            ),
            None => "waiting".into(),
        },
        Folder::Sent => match e.done.as_ref().and_then(|d| d.answer.as_ref()) {
            Some(a) => match a.rank {
                Some(r) => format!("{} P{r}", a.status),
                None => a.status.clone(),
            },
            None => "sent".into(),
        },
        Folder::Rejected => format!(
            "not sent: {}",
            e.done
                .as_ref()
                .and_then(|d| d.error.as_deref())
                .unwrap_or("refused")
        ),
    };
    let lap = if valid { "" } else { " (invalid lap)" };
    format!("{track} {weather} {}{lap}  {state}", clock(ms))
}

fn list(store: &Store, profile: &str) {
    let queue = Queue::new(&store.root);
    let mut any = false;
    for folder in [Folder::Outbox, Folder::Rejected, Folder::Sent] {
        let mut entries = queue.list(folder);
        entries.reverse();
        for e in entries.iter().take(50) {
            any = true;
            println!("{}", describe(e));
        }
    }
    if !any {
        println!("no Time Trial laps yet");
    }
    if let Ok(game) = crate::commands::build::game(store, None) {
        let dirs = timetrial::game_replay::dirs(&store.root, &game.dir);
        for pair in timetrial::game_replay::ready(&dirs, unix_now()) {
            println!("game replay of a {} lap  waiting", clock(pair.lap_ms));
        }
    }
    if token(&store.root, &store.config()).is_none() {
        println!(
            "Time Trial boards uploads are off: sign in with Discord and leave Time Trial boards on in Settings"
        );
    }
    if let Ok(names) = unranked::for_store(store, profile)
        && let Some(line) = unranked::warning(&names)
    {
        println!("{line}");
    }
    let listed = barred::current(&store.root, unix_now()).unwrap_or_default();
    let enabled = barred::for_store(store, profile, &listed);
    if let Some(line) = barred::warning(&enabled.iter().collect::<Vec<_>>()) {
        println!("{line}");
        for b in &enabled {
            match b.reason.trim() {
                "" => println!("  {} ({})", b.title(), b.id),
                reason => println!("  {} ({}): {reason}", b.title(), b.id),
            }
        }
    }
}

/// Hand the core the barred addons the profile has enabled, from the cached list, and ask the server for a
/// newer list on a thread of its own when the cached one is old or missing. The launch never waits for it.
fn barred_for_launch(store: &Store, profile: &str, game: &std::path::Path) {
    let kept = barred::cached(&store.root);
    let shown = kept
        .as_ref()
        .map(|c| barred::for_store(store, profile, &c.addons))
        .unwrap_or_default();
    hand_over(game, &shown);
    if kept.is_some_and(|c| c.fresh(unix_now())) {
        return;
    }
    let (s, p, g) = (store.clone(), profile.to_owned(), game.to_owned());
    std::thread::spawn(move || {
        let list = match barred::refresh(&s.root, &swofty_core::catalog::base_url(), unix_now()) {
            Ok(list) => list,
            Err(e) => {
                say("laps", &format!("barred addons list: {e}"));
                return;
            }
        };
        let next = barred::for_store(&s, &p, &list);
        if next != shown {
            hand_over(&g, &next);
        }
    });
}

fn hand_over(game: &std::path::Path, addons: &[Barred]) {
    if let Err(e) = barred::write_session(game, addons) {
        say(
            "laps",
            &format!("barred addons: the session file is not writable: {e}"),
        );
        return;
    }
    if let Some(line) = barred::warning(&addons.iter().collect::<Vec<_>>()) {
        say("laps", &line);
    }
}

fn send(store: &Store, profile: &str, file: Option<PathBuf>) -> Result<()> {
    let Some(token) = token(&store.root, &store.config()) else {
        bail!(
            "Time Trial boards is off or you are not signed in: sign in with Discord in the launcher and turn Time Trial boards on in Settings"
        );
    };
    let api = Api::new(&token);
    let print = crate::commands::build::game(store, None)
        .ok()
        .and_then(|g| {
            let played = Played {
                store: store.clone(),
                profile: profile.to_owned(),
                game_build: g.identity,
            };
            played
                .fingerprint()
                .map(|f| fingerprint::with_cosmetic_native(fingerprint::wire(&f), &played.cosmetic_native()))
                .map(|doc| fingerprint::with_enabled(doc, &played.enabled()))
        })
        .unwrap_or(Value::Null);
    let queue = Queue::new(&store.root);
    match file {
        Some(file) => {
            let a = queue.send_one(&file, &api as &dyn Boards, &print, unix_now())?;
            let rank = a.rank.map_or(String::new(), |r| format!(" -> P{r}"));
            println!("uploaded{rank} ({})", a.status);
            if let Some(url) = a.url {
                println!("{url}");
            }
            for r in a.reasons {
                println!("  {r}");
            }
        }
        None => {
            let report = queue.drain(
                &api,
                &print,
                Limits {
                    ignore_backoff: true,
                    ..Limits::at(unix_now())
                },
                &mut |e| println!("{}", upload::line(&e)),
            );
            println!(
                "{} uploaded, {} still waiting, {} not sent",
                report.uploaded, report.waiting, report.rejected
            );
            if let Ok(game) = crate::commands::build::game(store, None) {
                let dirs = timetrial::game_replay::dirs(&store.root, &game.dir);
                timetrial::game_replay::send(&queue, &dirs, &api, unix_now(), &|| false, &mut |l| {
                    println!("{l}")
                });
            }
        }
    }
    Ok(())
}

/// Writes this launch's notice when its laps don't count, and says so. False when none are to be recorded.
fn counts(store: &Store, profile: &str, game: &Path, names: &[String], out: &dyn Fn(&str)) -> bool {
    let line = unranked::launch_line(store, profile, names);
    if let Err(e) = unranked::write_line(game, line.clone()) {
        out(&format!("lap recording is off: {e}"));
        return false;
    }
    if let Some(line) = &line {
        out(line);
    }
    line.is_none()
}

/// Writes this launch's notice when an addon that is not Discover's copy is on, and says so. False when `names` has
/// one, and then no lap is recorded.
fn from_discover(game: &Path, names: &[String], out: &dyn Fn(&str)) -> bool {
    let Some(line) = catalogue::warning(names) else {
        return true;
    };
    if let Err(e) = unranked::write_line(game, Some(line.clone())) {
        out(&format!("lap recording is off: {e}"));
    }
    out(&line);
    false
}

/// The settings a start records its laps with. A start from a room or a co-op career leaves the boards out of the
/// game: its in-game plugin takes the board requests' hook, so the Time Trial plugin can't answer them. Laps are
/// recorded and uploaded as ever.
fn start_config<'a>(config: &'a Config, request: &LaunchRequest, out: &dyn Fn(&str)) -> Cow<'a, Config> {
    if request.netplay.is_none() || !config.time_trial_ingame {
        return Cow::Borrowed(config);
    }
    out(ROOM_LINE);
    Cow::Owned(Config {
        time_trial_ingame: false,
        ..config.clone()
    })
}

const ROOM_LINE: &str = "in-game leaderboards: off, as this is a multiplayer start; laps are still recorded";

pub fn begin(
    store: &Store,
    config: &Config,
    request: &LaunchRequest,
    profile: &str,
    g: &Game,
) -> Option<Watcher> {
    let launch = SESSION_BOARDS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    hand_over_integrity(&g.dir, launch.integrity.as_ref());
    if !counts(store, profile, &g.dir, &launch.unranked, &|line| {
        say("laps", line)
    }) {
        return None;
    }
    if token(&store.root, config).is_some() {
        let held = catalogue::for_store(store, profile).unwrap_or_else(|e| {
            say("laps", &format!("the enabled addons could not be checked: {e}"));
            Vec::new()
        });
        if !from_discover(&g.dir, &held, &|line| say("laps", line)) {
            return None;
        }
    }
    barred_for_launch(store, profile, &g.dir);
    let Some(_) = token(&store.root, config) else {
        timetrial::clear_session_keys(&g.dir);
        return None;
    };
    let config = &*start_config(config, request, &|line| say("laps", line));
    let played = Played {
        store: store.clone(),
        profile: profile.to_owned(),
        game_build: g.identity.clone(),
    };
    let prints = Session::start(played, |line| say("laps", line));
    let build = Some(g.identity.exe_sha256.to_ascii_lowercase()).filter(|b| !b.is_empty());
    let nonce = match upload::nonce(&store.root, config, build.as_deref()) {
        Ok(n) => Some(n),
        Err(e) => {
            say(
                "laps",
                &format!("session nonce: {e}; the watcher asks again while the game runs"),
            );
            None
        }
    };
    if let Err(e) = timetrial::write_session_keys(&g.dir, nonce.as_ref(), config.time_trial_ingame) {
        say("laps", &format!("lap recording is off: {e}"));
        return None;
    }
    let integrity = launch
        .integrity
        .and_then(|state| serde_json::to_value(state).ok())
        .unwrap_or(Value::Null);
    Some(Watcher::start(
        &store.root,
        &g.dir,
        config,
        nonce.is_none(),
        build,
        integrity,
        prints,
        |line| say("laps", line),
    ))
}

/// What a session asked for of the integrity module: what the fetch came to, and whether it was the local build.
pub type Asked = (Result<Module, integrity::Unavailable>, bool);

/// The verified integrity module for a session when Time Trial boards is on and the player is signed in, or
/// `None` when the session does not ask for it. Any trouble is one log line; the session goes on without it and
/// Time Trial is blocked in game.
pub fn integrity(store: &Store, out: &dyn Fn(&str)) -> Option<Asked> {
    let token = token(&store.root, &store.config())?;
    let asked = match integrity::local() {
        Some(local) => {
            out(&format!(
                "integrity module: {} is set; the local build is placed unsigned and the server's module is not used",
                integrity::LOCAL_ENV
            ));
            (local, true)
        }
        None => (integrity::ensure(&store.root, &Api::new(&token), out), false),
    };
    if let Err(why) = &asked.0 {
        out(&format!("integrity module: not loaded for this session: {why}"));
    }
    Some(asked)
}

#[derive(Clone)]
struct SessionBoards {
    integrity: Option<integrity::State>,
    unranked: Vec<String>,
}

static SESSION_BOARDS: std::sync::Mutex<SessionBoards> = std::sync::Mutex::new(SessionBoards {
    integrity: None,
    unranked: Vec::new(),
});

/// The line a session prints when it blocks Time Trial in game.
pub const BLOCKED_LINE: &str = "integrity module: Time Trial is blocked in game this session, as its laps would not count; \
     start the game again with a working connection, or turn off Time Trial boards to play it without the boards";

/// Keep what this session did about the integrity module: as the note the launcher shows at Play when none was
/// placed, for the core when the game starts ([`begin`]) and for the laps the session records. `core` is whether
/// the build runs the core; one without it records no laps, so it asked for nothing.
pub fn note_integrity(
    store: &Store,
    asked: Option<&Asked>,
    core: bool,
    unranked: Vec<String>,
    out: &dyn Fn(&str),
) {
    let asked = asked.filter(|_| core);
    let state = asked.map(|(found, local)| integrity::State::of(found, *local));
    let missing = asked.and_then(|(found, _)| found.as_ref().err());
    if let Err(e) = integrity::Notice::keep(&store.root, missing) {
        out(&format!(
            "integrity module: could not keep the note for the launcher: {e}"
        ));
    }
    if state.as_ref().and_then(integrity::State::blocked).is_some() {
        out(BLOCKED_LINE);
    }
    *SESSION_BOARDS.lock().unwrap_or_else(|e| e.into_inner()) = SessionBoards {
        integrity: state,
        unranked,
    };
}

fn hand_over_integrity(game: &std::path::Path, state: Option<&integrity::State>) {
    if let Err(e) = integrity::write_session(game, state) {
        say(
            "laps",
            &format!("integrity module: the session file is not writable: {e}"),
        );
    }
}

pub fn end(watcher: Option<Watcher>, game: &std::path::Path) {
    if let Some(w) = watcher {
        w.finish();
        timetrial::clear_session_keys(game);
    }
    unranked::write_session(game, &[]).ok();
    barred::write_session(game, &[]).ok();
    hand_over_integrity(game, None);
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;
    use swofty_core::online::server::api::Nonce;

    use super::*;

    /// What a start leaves in the session file for the plugin, and the lines it logs.
    fn started(name: &str, config: &Config, request: &LaunchRequest) -> (Value, Vec<String>) {
        let game = std::env::temp_dir().join(format!("swofty-laps-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&game).ok();
        let lines = RefCell::new(Vec::new());
        let config = start_config(config, request, &|l| lines.borrow_mut().push(l.to_owned()));
        assert!(config.time_trial_boards);
        let nonce = Nonce {
            nonce: "n1".into(),
            expires: 0,
            challenge: None,
        };
        timetrial::write_session_keys(&game, Some(&nonce), config.time_trial_ingame).unwrap();
        let file = std::fs::read(game.join(timetrial::SESSION_FILE)).unwrap();
        std::fs::remove_dir_all(&game).ok();
        (serde_json::from_slice(&file).unwrap(), lines.into_inner())
    }

    fn room() -> LaunchRequest {
        LaunchRequest {
            netplay: Some(r#"[["SWOFTY_NETPLAY","armed"]]"#.into()),
            ..LaunchRequest::default()
        }
    }

    #[test]
    fn laps_do_not_count_while_a_car_misses_its_engine() {
        use swofty_core::profile::conflicts::{MissingEngine, Report};
        let root = std::env::temp_dir().join(format!("swofty-laps-engine-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let store = Store::new(root.join("data"));
        let game = root.join("game");
        let mut p = swofty_core::profile::Profile::new("p");
        p.set_enabled("t.a", true).unwrap();
        store.save_profile(&p).unwrap();
        let mut report = Report {
            profile: "p".into(),
            order: p.enabled().map(str::to_owned).collect(),
            ..Default::default()
        };
        let path = swofty_core::profile::conflicts::path(&store, "p");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let nonce = Nonce {
            nonce: "n1".into(),
            expires: 0,
            challenge: None,
        };
        let lines = RefCell::new(Vec::new());
        let start = |report: &Report| {
            std::fs::write(&path, serde_json::to_vec(report).unwrap()).unwrap();
            counts(&store, "p", &game, &[], &|l| {
                lines.borrow_mut().push(l.to_owned())
            })
        };
        assert!(start(&report));
        report.missing_engines = vec![MissingEngine {
            car: "car".into(),
            engine: "engine".into(),
            ..Default::default()
        }];
        assert!(!start(&report));
        assert_eq!(
            *lines.borrow(),
            [
                "Time Trial laps don't count while a car in this profile is missing its engine. The warning before \
                 Play says what to turn back on."
            ]
        );
        assert!(timetrial::write_session_keys(&game, Some(&nonce), false).is_err());
        report.missing_engines.clear();
        assert!(start(&report));
        timetrial::write_session_keys(&game, Some(&nonce), false).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_addon_from_outside_discover_leaves_only_the_notice_for_the_game() {
        let game = std::env::temp_dir().join(format!("swofty-laps-foreign-{}", std::process::id()));
        std::fs::remove_dir_all(&game).ok();
        let nonce = Nonce {
            nonce: "n1".into(),
            expires: 0,
            challenge: None,
        };
        timetrial::write_session_keys(&game, Some(&nonce), true).unwrap();
        assert!(from_discover(&game, &[], &|_| {}));
        assert!(!from_discover(&game, &["My Mod".into()], &|_| {}));
        let file = std::fs::read(game.join(timetrial::SESSION_FILE)).unwrap();
        let keys: Value = serde_json::from_slice(&file).unwrap();
        assert_eq!(
            keys,
            json!({"tt_unranked": catalogue::warning(&["My Mod".into()]).unwrap()})
        );
        std::fs::remove_dir_all(game).unwrap();
    }

    #[test]
    fn a_room_start_records_laps_with_the_in_game_boards_off() {
        let (keys, lines) = started("room", &Config::default(), &room());
        assert_eq!(keys, json!({"tt_boards": true, "tt_nonce": "n1"}));
        assert_eq!(lines, [ROOM_LINE]);
    }

    #[test]
    fn a_coop_career_start_records_laps_with_the_in_game_boards_off() {
        let career = LaunchRequest {
            row_ids: Some(PathBuf::from("ids.json")),
            ..room()
        };
        let (keys, lines) = started("coop", &Config::default(), &career);
        assert_eq!(keys, json!({"tt_boards": true, "tt_nonce": "n1"}));
        assert_eq!(lines, [ROOM_LINE]);
    }

    #[test]
    fn any_other_start_keeps_the_in_game_boards_as_the_player_set_them() {
        let on = json!({"tt_boards": true, "tt_nonce": "n1", "tt_bridge": true, "tt_ghost": true});
        let alone = LaunchRequest::default();
        assert_eq!(started("alone", &Config::default(), &alone), (on, vec![]));
        let turned_off = Config {
            time_trial_ingame: false,
            ..Config::default()
        };
        let off = json!({"tt_boards": true, "tt_nonce": "n1"});
        for request in [alone, room()] {
            assert_eq!(started("off", &turned_off, &request), (off.clone(), vec![]));
        }
    }
}
