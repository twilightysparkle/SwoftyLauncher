use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Result, bail};
use swofty_core::GAME_EXE;
use swofty_core::diagnostics::launch;
use swofty_core::diagnostics::quarantine::{self, Stage};
use swofty_core::game_folder::recovery::{Recovered, Scope, SessionLock};
use swofty_core::install::{Game, Source};
use swofty_core::online::multiplayer::client::LAUNCH_ENV as NETPLAY_ENV;
use swofty_core::platform::process::{game_processes, game_running_in, stop_game_in};
use swofty_core::session::{LOADER_LOG, LaunchMode, LaunchRequest, LoaderLog, LogMark, request_stop};
use swofty_core::store::Store;

use super::RunArgs;
use super::failure::{already_running, note_blocked};
use super::follow::{Follow, Follower, symbols};
use super::wrapper_process::{Silence, WrapperProcess, start_wrapper};
use crate::console::output::{info, say};
use crate::signals::{install_ctrl_c, stop_requested};
use crate::stores::steam::ensure_steamvr;
use crate::time::now_secs;

/// `0` starts the game without asking about line-ups that name a missing entrant.
const ENTRANT_CHECK_ENV: &str = "SWOFTY_ENTRANT_CHECK";

pub(crate) fn run(store: &Store, profile: &str, args: &RunArgs, g: &Game) -> Result<ExitCode> {
    use swofty_core::tools::content::LaunchLease;

    crate::commands::build::supported(g)?;
    if args.tool_content.is_some() {
        if profile == swofty_core::profile::VANILLA
            || !store.profile_names()?.iter().any(|name| name == profile)
        {
            bail!("a Tool game launch needs an existing modded profile");
        }
        if let Some(version) = swofty_core::build_support::blocked(&g.dir.join(GAME_EXE)) {
            bail!("F1 25 build {version} cannot load Tool content");
        }
    }
    let game = g.dir.clone();
    let running = game_processes();
    if let Some(first) = running.first() {
        if !args.restart {
            return Err(already_running(
                store,
                first.pid,
                "close it first, or pass --restart to close it",
            ));
        }
        if let Some(other) = running.iter().find(|g| !g.is_in(&game)) {
            return Err(already_running(
                store,
                other.pid,
                &format!(
                    "it isn't the copy in {}, so --restart leaves it running; close it first",
                    game.display()
                ),
            ));
        }
        request_stop(&store.root);
        stop_game_in(&game).ok();
        while game_running_in(&game) {
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    let launch_slot = LaunchLease::reserve_launch(&store.root)?;
    let _tool_lease = args
        .tool_job
        .as_deref()
        .map(|job| LaunchLease::create(&store.root, job))
        .transpose()?;
    {
        let lock = crate::session_lock::lock(store, &info)?;
        let scope = if args.apply && args.tool_content.is_none() && store.config().launch.keep_mods_applied {
            Scope::BeforePlay
        } else {
            Scope::All
        };
        crate::session_lock::stale(store, &lock, g, scope, &info)?;
    }
    // Modded sessions run without EA AntiCheat: the terms are accepted once,
    // and declining means the game is not launched.
    crate::commands::offline::gate(store, std::io::stdin().is_terminal())?;
    if args.apply {
        crate::commands::setup::gate(store)?;
    }
    if let Some(state) = swofty_core::platform::steam::find_game()
        .filter(|i| swofty_core::game_folder::copies::same_dir(&i.dir, &game))
        .and_then(|i| swofty_core::platform::steam::busy(&i))
    {
        bail!("Steam is {state} F1 25; wait for it to finish, then press Play again");
    }
    let source = Source::detect(&game);
    if crate::stores::ea::store_start(source, args.direct) == crate::stores::ea::StoreStart::EaApp {
        crate::stores::ea::check_recorded(&game)?;
        let stock = swofty_core::build_support::blocked(&game.join(GAME_EXE)).is_some();
        let vanilla = store.profile(profile).is_ok_and(|p| p.is_vanilla());
        crate::stores::ea::check_elevation(store, &game, !stock && !vanilla)?;
        if args.apply && !stock {
            crate::stores::ea::dll_setting(store, g, args.no_start_store)?;
        }
    }
    crate::stores::client::ensure_client(store, source, &game, args.no_start_store)?;
    let id = args
        .tool_job
        .clone()
        .unwrap_or_else(|| format!("{:x}{:x}", std::process::id(), (now_secs() * 1e6) as u64));
    let request = LaunchRequest {
        id: id.clone(),
        winedebug: Some(args.winedebug.clone()),
        profile: Some(profile.into()),
        apply: args.apply,
        netplay: std::env::var(NETPLAY_ENV).ok().filter(|v| !v.is_empty()),
        row_ids: std::env::var_os(swofty_core::row_ids::ENV)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from),
        steam_saves_once: args.steam_saves_once,
        ask_missing_entrants: args.ask_missing_entrants
            && std::env::var(ENTRANT_CHECK_ENV).map_or(true, |v| v != "0"),
        tool_content: args.tool_content.clone(),
    };
    swofty_core::write_json(&store.root.join("state/launch.json"), &request)?;
    let mode = if args.vr {
        LaunchMode::Vr
    } else {
        LaunchMode::Normal
    };
    if mode.is_vr() && !cfg!(windows) {
        ensure_steamvr();
    }
    let loader = LoaderLog::new(
        &game,
        LogMark::read(&game.join(LOADER_LOG)),
        &store.root,
        Some(id.clone()),
        SystemTime::now(),
    );
    let asked = now_secs();
    let _home_menu = swofty_core::ui::home_menu::publish(
        &store.root,
        &game,
        env!("CARGO_PKG_VERSION"),
        store.config().home_video,
    );
    let mut wrapper = start_wrapper(store, &game, args.direct, mode, &args.game_arg)
        .inspect_err(|e| note_blocked(store, e))?;
    let dir = match wait_for_session(store, &id, asked, &mut wrapper)? {
        Begun::Session(dir) => dir,
        Begun::Refused(report) => {
            settle(store, g, &mut wrapper, None, false);
            eprintln!("swofty: {}", report.text());
            return Ok(ExitCode::from(quarantine::REFUSED_EXIT));
        }
        Begun::Stopped(err) => {
            settle(store, g, &mut wrapper, None, false);
            return Err(err);
        }
    };
    drop(launch_slot);
    say("info", &format!("wrapper started, logging to {}", dir.display()));
    let render = super::render::start(store, profile);
    let mut relay = wrapper
        .child
        .as_ref()
        .map(|_| Follower::from_end(wrapper.log.clone()));
    let mut follow = Follow::new(&dir, Some(loader), symbols(&game, args.exe.as_deref()));
    install_ctrl_c();
    let mut quiet = false;
    let mut opened: Option<Instant> = None;
    while !dir.join("exit_code").exists() {
        if let Some(url) = swofty_core::ui::home_menu::take_open_request(&game)
            && opened.is_none_or(|at: Instant| at.elapsed() >= OPEN_AGAIN)
        {
            open_in_browser(&url);
            opened = Some(Instant::now());
        }
        if stop_requested() {
            if wrapper.child.is_none() {
                say("info", "stopped following (the game keeps running)");
                return Ok(ExitCode::SUCCESS);
            }
            if quiet {
                say("info", LEFT);
                return Ok(ExitCode::FAILURE);
            }
            quiet = true;
            say(
                "info",
                "stopped following; F1 25 keeps running, and its game files are rolled back when it exits (Ctrl-C again to leave now)",
            );
        }
        if !quiet {
            follow.poll();
            if let Some(r) = relay.as_mut() {
                relay_lines(r);
            }
        }
        if let Some(status) = wrapper.exited()
            && !dir.join("exit_code").exists()
        {
            let err = wrapper.failure(status, "while the game was running");
            settle(store, g, &mut wrapper, relay.as_mut(), false);
            return Err(err);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    drop(render);
    if !quiet {
        std::thread::sleep(Duration::from_millis(1500));
        follow.poll();
    }
    let summary = follow.summary();
    settle(store, g, &mut wrapper, relay.as_mut(), true);
    if let Some(text) = crate::commands::saves::notice_since(store, asked) {
        say("warning", &format!("saves: {text}"));
    }
    summary?;
    if let Some(failure) = launch::Failure::read(&store.root).filter(|f| f.at >= asked) {
        if relay.is_none() {
            say("warning", &format!("{}: {}", failure.title(), failure.text()));
        }
        say("info", &format!("launch failed: {}", failure.headline()));
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}

/// How the wrapper's start went.
#[derive(Debug)]
enum Begun {
    Session(PathBuf),
    Refused(quarantine::Report),
    Stopped(anyhow::Error),
}

/// Waits until the wrapper began the session of the launch request `id`, asked for at `asked`, or stopped before it.
fn wait_for_session(store: &Store, id: &str, asked: f64, wrapper: &mut WrapperProcess) -> Result<Begun> {
    let mut silence = Silence::new();
    loop {
        if let Some(d) = store
            .latest_session()
            .filter(|d| std::fs::read_to_string(d.join("request_id")).is_ok_and(|s| s.trim() == id))
        {
            return Ok(Begun::Session(d));
        }
        if let Some(report) = refused(store, asked) {
            return Ok(Begun::Refused(report));
        }
        if let Some(status) = wrapper.exited() {
            return Ok(Begun::Stopped(wrapper.failure(status, "before the game started")));
        }
        // A wrapper Steam started has no exit to see here, and the launcher waits for this command with its question.
        if wrapper.child.is_none()
            && let Some(f) = launch::Failure::read(&store.root).filter(|f| f.at >= asked && f.asks())
        {
            return Ok(Begun::Stopped(anyhow::anyhow!("{}", f.text())));
        }
        if silence.of(&wrapper.log, &store.root) > wrapper.timeout {
            match &wrapper.child {
                Some(_) => bail!(
                    "the wrapper has not started the game and has written nothing for {} min; it is still running, \
                     and its output is in {}",
                    wrapper.timeout.as_secs() / 60,
                    wrapper.log.display()
                ),
                None => bail!(
                    "the wrapper did not start within {} min; check the Steam launch option (swofty doctor)",
                    wrapper.timeout.as_secs() / 60
                ),
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

const LEFT: &str = "left without waiting; the next swofty run or launcher start rolls the game files back";
const SETTLE_TIMEOUT: Duration = Duration::from_secs(600);

const OPEN_AGAIN: Duration = Duration::from_secs(3);

fn open_in_browser(url: &str) {
    match swofty_core::home::open_in_browser(url) {
        Ok(()) => say("info", &format!("opened {url} in the browser")),
        Err(e) => say("warning", &format!("could not open {url}: {e}")),
    }
}

/// After the game: wait for the wrapper to finish rolling the session back,
/// relaying what it reports, then put back anything it did not (a wrapper
/// killed mid-rollback leaves its journal open).
pub(crate) fn settle(
    store: &Store,
    g: &Game,
    wrapper: &mut WrapperProcess,
    mut relay: Option<&mut Follower>,
    ended: bool,
) {
    if let Some(child) = wrapper.child.as_mut() {
        loop {
            if let Some(r) = relay.as_deref_mut() {
                relay_lines(r);
            }
            if !matches!(child.try_wait(), Ok(None)) {
                break;
            }
            if stop_requested() {
                say("info", LEFT);
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        if let Some(r) = relay {
            relay_lines(r);
        }
    }
    let started = Instant::now();
    let lock = loop {
        match SessionLock::try_acquire(&store.root) {
            Ok(Some(lock)) => break lock,
            Ok(None) => {}
            Err(e) => {
                say("info", &format!("cannot check the session lock: {e}"));
                return;
            }
        }
        if wrapper.child.is_none() && game_running_in(&g.dir) {
            say(
                "info",
                "F1 25 is running again; its game files are rolled back when it exits",
            );
            return;
        }
        if started.elapsed() > SETTLE_TIMEOUT || stop_requested() {
            say(
                "info",
                "the session is still rolling back; the next swofty run or launcher start finishes it",
            );
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    let keep = store.config().launch.keep_mods_applied;
    let scope = if keep { Scope::BeforePlay } else { Scope::All };
    match swofty_core::game_folder::recovery::recover(&lock, &store.root, g, scope) {
        Ok(r) => {
            if r.recovered() {
                say("info", "the wrapper ended without rolling the session back");
                crate::session_lock::announce(store, g, &r.lines(), &info);
            } else {
                r.lines().iter().for_each(|l| info(l));
            }
            let retained = keep
                && swofty_core::install::Installer::new(&store.root, g)
                    .retained_session()
                    .is_ok_and(|j| j.is_some());
            if let Some(line) = settled(&r, ended && !retained) {
                info(line);
            }
        }
        Err(e) => info(&format!("rollback failed, run swofty restore: {e:#}")),
    }
}

pub(super) const UNFINISHED: &str = "not every game file is back yet; the next swofty run or launcher start retries it, or run swofty restore";

/// The last line of the roll back after a session. One that left a file in
/// the game folder never ends on the line that says the files are back.
pub(super) fn settled(r: &Recovered, ended: bool) -> Option<&'static str> {
    if !r.complete() {
        Some(UNFINISHED)
    } else if ended && !r.recovered() {
        Some("session over: its game files are rolled back")
    } else {
        None
    }
}

fn relay_lines(r: &mut Follower) {
    for line in r.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        match line.strip_prefix('[').and_then(|l| l.split_once("] ")) {
            Some((kind, text)) if !kind.contains(' ') => say(kind, text),
            _ => say("wrapper", line.strip_prefix("swofty: ").unwrap_or(line)),
        }
    }
}

/// The wrapper's refusal of this launch (asked at `since`), once written.
pub(crate) fn refused(store: &Store, since: f64) -> Option<quarantine::Report> {
    quarantine::Report::read(&store.root).filter(|r| r.stage == Stage::BeforeLaunch && r.at >= since)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_ends_the_wait_for_a_wrapper_steam_started() {
        let root = std::env::temp_dir().join(format!("swofty-begun-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let store = Store::new(&root);
        // Whole seconds: `serde_json` reads other times back up to 238 ns early or late.
        let asked = now_secs().floor();
        let wait = |timeout| {
            let mut wrapper = WrapperProcess {
                child: None,
                log: root.join("wrapper-run.log"),
                timeout,
            };
            wait_for_session(&store, "request", asked, &mut wrapper)
        };
        let mut question = launch::Failure::new(launch::Cause::MissingEntrants {
            addons: ["Old Pack".to_owned()].into(),
            entrants: ["dm_208".to_owned()].into(),
        });
        question.at = asked - 60.0;
        question.write(&root).unwrap();
        let e = wait(Duration::ZERO).unwrap_err().to_string();
        assert!(e.contains("did not start"), "an earlier start's question: {e}");
        question.at = asked;
        question.write(&root).unwrap();
        match wait(Duration::from_secs(5)) {
            Ok(Begun::Stopped(e)) => assert!(e.to_string().contains("Old Pack"), "{e}"),
            other => panic!("{other:?}"),
        }
        std::fs::remove_dir_all(&root).ok();
    }
}
