//! `swofty --game <id> play`: start a game whose Play the launcher does itself, with its Swofty Core.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Args;
use swofty_core::game::GameId;
use swofty_core::games::f1_manager_24;
use swofty_core::games::overcooked_2::{addons::Store, core_dir, launch, session};
use swofty_core::games::{GameDef, How, Launch, Probe, Setup, Started};
use swofty_core::platform::ClientNote;

use crate::commands::{Execute, Invocation};

#[derive(Args)]
pub(crate) struct PlayArgs {
    #[arg(
        long,
        help = "Game folder (default: the copy the launcher plays, else the first one found)"
    )]
    dir: Option<PathBuf>,
    #[arg(
        long,
        help = "Print the session and the launch without writing or starting anything"
    )]
    dry_run: bool,
    #[arg(long, help = "Wait for the game to close, then print what the core reported")]
    wait: bool,
    #[arg(
        long,
        conflicts_with_all = ["dry_run", "wait", "direct", "set_up_steam"],
        help = "Take the launcher's part out of the game's Steam launch option instead of playing, as before uninstalling; Steam closes and starts again when it is running"
    )]
    remove_steam_option: bool,
    #[command(flatten)]
    how: HowArgs,
}

/// How Play starts a Steam copy, for `play` and `levels play`.
#[derive(Args, Clone, Copy, Default)]
pub(crate) struct HowArgs {
    #[arg(
        long,
        help = "Start the game's exe yourself, not through Steam (Steam's overlay and the game's Invite Friends won't work)"
    )]
    direct: bool,
    #[arg(
        long,
        conflicts_with = "direct",
        help = "Set Overcooked 2's Steam launch option first when it isn't set; Steam closes and starts again when it is running"
    )]
    set_up_steam: bool,
}

fn note(n: ClientNote) {
    match n {
        ClientNote::Log(line) => crate::console::output::say("info", &line),
        ClientNote::Warn(line) | ClientNote::OtherAccount(line) | ClientNote::GameFiles(line) => {
            crate::console::output::say("warn", &line)
        }
        ClientNote::SeasonWithoutCareer { season, restart } => {
            let then = match restart {
                true => ", then save, close the game and play again to load its cars",
                false => "",
            };
            crate::console::output::say(
                "info",
                &format!(
                    "{season} is on, but there is no career in it yet: start one with New Career in the game{then}"
                ),
            )
        }
        ClientNote::Stage(text) => crate::console::output::say("info", text),
        ClientNote::RunAsAdmin(program) => crate::console::output::say(
            "warn",
            &format!("{} is set to run as administrator", program.display()),
        ),
    }
}

/// Starts the copy in `dir` with `launch`, playing the level folder `level` when there is one: first sets the
/// Steam launch option the start needs when `how` allows it, else says how to.
pub(crate) fn start(
    invocation: &Invocation,
    launch: &dyn Launch,
    dir: &Path,
    level: Option<&Path>,
    how: HowArgs,
) -> Result<Started> {
    let root = &invocation.store.root;
    if !how.direct
        && let Some(Setup::SteamLaunchOption { restarts }) = launch.setup(root, dir)?
    {
        if !how.set_up_steam {
            let restart = match restarts {
                true => " (Steam closes and starts again)",
                false => "",
            };
            bail!(
                "Steam starts {name} with a launch option the launcher sets, so Steam's overlay and the game's \
                 Invite Friends work, and it isn't set yet: pass --set-up-steam to set it{restart}, or --direct to \
                 start the game without Steam",
                name = invocation.game.info.name
            );
        }
        launch
            .set_up(root, dir, &mut note)
            .context("setting the Steam launch option")?;
    }
    let how = How {
        direct: how.direct,
        start_store: invocation
            .store
            .config()
            .launch
            .start_store_for(invocation.game.info.game),
    };
    let fix = launch.fix_stuck_career(root, dir);
    for line in fix.log {
        note(ClientNote::Log(line));
    }
    for line in [fix.repaired, fix.tutorial, fix.warning].into_iter().flatten() {
        note(ClientNote::Warn(line));
    }
    match level {
        Some(level) => launch.start_level(root, dir, level, how, &mut note),
        None => launch.start(root, dir, how, &mut note),
    }
    .map_err(Into::into)
}

impl Execute for PlayArgs {
    fn execute(self, invocation: &Invocation) -> Result<ExitCode> {
        let game = invocation.game;
        let Some(launcher) = game.launch.filter(|_| game.caps().play && game.addons.is_some()) else {
            bail!(
                "{} plays through Steam or the EA app: press Play in the launcher, or use swofty run as the \
                 Steam launch option",
                game.info.name
            );
        };
        let root = &invocation.store.root;
        let dir = match self.dir {
            Some(dir) => dir,
            None => copy(invocation, game)?,
        };
        if self.remove_steam_option {
            if launcher.made_setup(root, &dir).is_none() {
                println!(
                    "{}'s Steam launch option has no part of the launcher in it",
                    game.info.name
                );
                return Ok(ExitCode::SUCCESS);
            }
            launcher
                .undo_setup(root, &dir, &mut note)
                .context("taking the launcher out of the Steam launch option")?;
            println!(
                "took the launcher out of {}'s Steam launch option",
                game.info.name
            );
            return Ok(ExitCode::SUCCESS);
        }
        if self.dry_run && game.info.game == GameId::F1Manager24 {
            let how = How {
                direct: self.how.direct,
                start_store: invocation
                    .store
                    .config()
                    .launch
                    .start_store_for(invocation.game.info.game),
            };
            for line in f1_manager_24::play::dry_run(root, &dir, how)? {
                println!("{line}");
            }
            return Ok(ExitCode::SUCCESS);
        }
        if self.dry_run {
            return dry_run(root, &dir).map(|()| ExitCode::SUCCESS);
        }
        let mut started = start(invocation, launcher, &dir, None, self.how)
            .with_context(|| format!("starting {}", game.info.name))?;
        println!("started {} (pid {})", game.info.name, started.game_pid());
        println!("session {}", started.session.display());
        if !self.wait {
            crate::commands::usage::report_in_background(invocation, started.pid(), &dir);
            return Ok(ExitCode::SUCCESS);
        }
        let usage = swofty_core::online::server::usage::Session::start(root, game.info.game, &dir, None);
        let since = std::time::Instant::now();
        let status = started.wait().context("waiting for the game")?;
        started.finish();
        if game.info.game == GameId::F1Manager24
            && let Some(saved) = f1_manager_24::saved_dir(&dir)
            && let Some(told) = f1_manager_24::stand_in::after_session(
                &started.session,
                &saved,
                since.elapsed().as_secs() as i64,
                status.session_end(game.info.name, false).exit_code,
                false,
            )
        {
            println!("warning: {told}");
        }
        if let Some(usage) = usage {
            usage.end(&status.session_end(game.info.name, false));
        }
        println!("exited {status}");
        if game.info.game != GameId::Overcooked2 {
            return Ok(ExitCode::SUCCESS);
        }
        match session::read_status(&started.session) {
            Some(s) => {
                println!(
                    "core {} std {}, loaded: {}",
                    s.core.as_deref().unwrap_or("?"),
                    s.std.as_deref().unwrap_or("?"),
                    s.loaded.join(", ")
                );
                for f in &s.failed {
                    println!("failed {}: {}", f.id, f.error);
                }
            }
            None => println!("the core wrote no status.json"),
        }
        Ok(ExitCode::SUCCESS)
    }
}

/// The copy Play uses: the one the launcher picked, else the first one found.
pub(crate) fn copy(invocation: &Invocation, game: &GameDef) -> Result<PathBuf> {
    let config = invocation.store.config();
    let found = game.find(&Probe::here(&config));
    let picked = config
        .game_copies
        .get(game.info.id)
        .map(|d| swofty_core::games::detect::game_root(game.info, d))
        .filter(|d| found.iter().any(|f| &f.dir == d) || d.is_dir());
    picked
        .or_else(|| found.into_iter().next().map(|f| f.dir))
        .with_context(|| format!("{} was not found; pass --dir <game folder>", game.info.name))
}

fn dry_run(root: &std::path::Path, dir: &std::path::Path) -> Result<()> {
    let core = core_dir::require()?;
    let store = Store::new(root);
    let at = session::next_dir(&store, swofty_core::catalog::now_secs());
    let launcher = swofty_core::updates::release::current_version().to_string();
    let host = launch::Host::for_copy(dir, root)?;
    let build = launch::build_in(dir, &host)?;
    let written = session::build(&store, dir, &launcher, &at).shown(build.paths());
    let plan = launch::plan(dir, &core, &at.join(session::SESSION_FILE), &host)?;
    println!("core {}", core.0.display());
    println!("build {:?}", plan.build);
    println!("session {}", at.join(session::SESSION_FILE).display());
    println!("{}", serde_json::to_string_pretty(&written)?);
    println!("cwd {}", plan.cwd.display());
    for (k, v) in &plan.env {
        println!("env {k}={v}");
    }
    for p in &plan.place {
        println!("place {}", p.path().display());
    }
    let args: Vec<String> = std::iter::once(plan.program.display().to_string())
        .chain(plan.args.iter().cloned())
        .collect();
    println!("run {}", args.join(" "));
    Ok(())
}
