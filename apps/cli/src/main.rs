// The std macros panic when the stream can't be written, as on a full drive: the wrapper then exited 101 with its
// error lost. These drop the line.
#[cfg(not(test))]
macro_rules! println {
    ($($arg:tt)*) => {{
        let _ = swofty_core::write_out(std::io::stdout(), format_args!("{}\n", format_args!($($arg)*)));
    }};
}
#[cfg(not(test))]
macro_rules! print {
    ($($arg:tt)*) => {{
        let _ = swofty_core::write_out(std::io::stdout(), format_args!($($arg)*));
    }};
}
#[cfg(not(test))]
macro_rules! eprintln {
    ($($arg:tt)*) => {{
        let _ = swofty_core::write_out(std::io::stderr(), format_args!("{}\n", format_args!($($arg)*)));
    }};
}

mod addon_commands;
mod commands;
mod console;
mod session_lock;
mod signals;
mod stores;
mod time;

use std::ffi::OsString;
use std::process::ExitCode;

use anyhow::Result;
use clap::{ArgMatches, FromArgMatches};
use swofty_core::store::Store;

use crate::addon_commands::AddonCommands;
use crate::commands::cli::{Cli, Command, data_dir_arg};
use crate::commands::logs::LogsCommand;
use crate::commands::run::wrapper_process::DriveFull;
use crate::commands::{Execute, Invocation, doctor, registry};

fn main() -> ExitCode {
    swofty_core::tls::install();
    let args: Vec<OsString> = std::env::args_os().collect();
    let store = data_dir_arg(&args)
        .map(Store::new)
        .unwrap_or_else(Store::open_default)
        .with_builtins(swofty_builtins::all());
    match run_cli(&store, args) {
        Ok(code) => code,
        Err(e) => {
            let written = swofty_core::write_out(std::io::stderr(), format_args!("swofty: {}\n", causes(&e)));
            ExitCode::from(exit_code(&e, written))
        }
    }
}

/// The exit code for `e`, whose message was `written` or not: a full drive has its own, so the reason reaches the
/// launcher when the log can't take it.
fn exit_code(e: &anyhow::Error, written: std::io::Result<()>) -> u8 {
    use swofty_core::platform::disk::is_out_of_room;
    let full = e
        .chain()
        .any(|c| c.is::<DriveFull>() || c.downcast_ref::<std::io::Error>().is_some_and(is_out_of_room));
    if full || written.is_err_and(|w| is_out_of_room(&w)) {
        swofty_core::diagnostics::launch::DRIVE_FULL_EXIT
    } else if e
        .chain()
        .any(|c| matches!(c.downcast_ref(), Some(swofty_core::Error::Dependencies(_))))
    {
        swofty_core::stdlib::deps::STOP_EXIT
    } else {
        1
    }
}

fn causes(e: &anyhow::Error) -> String {
    let mut out = e.to_string();
    for c in e.chain().skip(1).map(|c| c.to_string()) {
        if !out.contains(&c) {
            out = format!("{out}: {c}");
        }
    }
    out
}

fn migrate(store: &Store) {
    match store.migrate() {
        Ok(notes) => notes.iter().for_each(|n| eprintln!("swofty: {n}")),
        Err(e) => eprintln!("swofty: data migration failed: {e}"),
    }
}

/// Whether the command still does something useful while the data folder is missing: Overcooked 2's Steam launch
/// option starts the game as Steam gave it, `uninstall` takes out what it can tell is the launcher's, and `logs send`
/// sends the games' logs.
fn works_without_data(cli: &Cli) -> bool {
    match &cli.command {
        Command::Run(_) => swofty_core::games::def(cli.game).addons.is_some(),
        Command::Uninstall(_) => true,
        Command::Logs(logs) => matches!(logs.action, Some(LogsCommand::Send(_))),
        _ => false,
    }
}

/// A data folder whose link points nowhere fails every write with an error that names neither. Whether it is one,
/// for a command that goes on all the same; an error for any other.
fn dead_link_guard(store: &Store, matches: &ArgMatches) -> Result<bool> {
    let Some(target) = swofty_core::data::relocate::dead::find(&store.root) else {
        return Ok(false);
    };
    if Cli::from_arg_matches(matches).is_ok_and(|cli| works_without_data(&cli)) {
        return Ok(true);
    }
    let bin = if cfg!(windows) { "Recycle Bin" } else { "trash" };
    anyhow::bail!(
        "your addons and saves were in {}, but that folder isn't there. If it is on a drive that isn't connected or \
         is locked, connect or unlock it. If it was deleted, look in the {bin}, or open Swofty Launcher to find it or \
         start fresh.",
        target.display()
    )
}

fn run_cli(store: &Store, mut args: Vec<OsString>) -> Result<ExitCode> {
    let addons = AddonCommands::load(store);
    if addons.provides("mods") {
        addon_commands::forward_maps(&mut args);
    }
    if addons.provides("mods")
        && let Some((forwarded, note)) = addon_commands::forward_mods(store, &args)
    {
        eprintln!("swofty: {note}");
        args = forwarded;
    }
    let matches = addons.command().get_matches_from(args);
    // Migrating writes in the data folder.
    if !dead_link_guard(store, &matches)? {
        migrate(store);
    }
    if let Some((name, sub)) = matches.subcommand()
        && let Some((id, spec)) = addons.find(name)
    {
        let profile = matches
            .get_one::<String>("profile")
            .cloned()
            .unwrap_or_else(|| store.active_profile());
        return addons.run(store, &profile, id, spec, sub);
    }
    dispatch(store, Cli::from_arg_matches(&matches)?)
}

fn dispatch(store: &Store, cli: Cli) -> Result<ExitCode> {
    let invocation = Invocation {
        store: store.clone(),
        profile: cli.profile.clone().unwrap_or_else(|| store.active_profile()),
        named_profile: cli.profile,
        game: swofty_core::games::def(cli.game),
    };
    if invocation.game.info.game != swofty_core::game::GameId::F1_25
        && !cli.command.for_every_game()
        && !cli.command.for_game(invocation.game)
    {
        let commands = match invocation.game.build {
            Some(_) => "addons, play, build, restore, career or games",
            None => "addons, levels, play, games or run (its Steam launch option)",
        };
        anyhow::bail!(
            "this command is for F1 25; for {} use {commands}",
            invocation.game.info.name
        );
    }
    cli.command.execute(&invocation)
}

impl Command {
    /// Whether the command works for every game; the rest are F1 25's.
    fn for_every_game(&self) -> bool {
        matches!(
            self,
            Command::Addons(_)
                | Command::Tools(_)
                | Command::Levels(_)
                | Command::Play(_)
                | Command::Games(_)
                | Command::Uninstall(_)
                | Command::Run(_)
                | Command::UsageSession(_)
        )
    }
}

impl Command {
    /// Whether the command works for `game`, a game other than F1 25: `build` and `restore` for a game that builds
    /// its addons into its own folder, and `career` for F1 Manager 2024.
    fn for_game(&self, game: &swofty_core::games::GameDef) -> bool {
        match self {
            Command::Build(_) | Command::Restore(_) => game.build.is_some(),
            Command::Career(_) => game.info.game == swofty_core::game::GameId::F1Manager24,
            _ => false,
        }
    }
}

impl Execute for Command {
    fn execute(self, invocation: &Invocation) -> Result<ExitCode> {
        match self {
            Command::Run(args) => args.execute(invocation),
            Command::Build(args) => args.execute(invocation),
            Command::Conflicts(args) => args.execute(invocation),
            Command::Apply(args) => args.execute(invocation),
            Command::Verify(args) => args.execute(invocation),
            Command::Restore(args) => args.execute(invocation),
            Command::Uninstall(args) => args.execute(invocation),
            Command::Addons(cmd) => cmd.execute(invocation),
            Command::Tools(cmd) => cmd.execute(invocation),
            Command::Offline(cmd) => cmd.execute(invocation),
            Command::Setup(cmd) => cmd.execute(invocation),
            Command::Settings(cmd) => cmd.execute(invocation),
            Command::Profile(cmd) => cmd.execute(invocation),
            Command::Db(args) => args.execute(invocation),
            Command::Logs(args) => args.execute(invocation),
            Command::Doctor => doctor::doctor(&invocation.store),
            Command::Game(cmd) => cmd.execute(invocation),
            Command::Games(args) => args.execute(invocation),
            Command::Play(args) => args.execute(invocation),
            Command::Levels(cmd) => cmd.execute(invocation),
            Command::Career(cmd) => cmd.execute(invocation),
            Command::Saves(cmd) => cmd.execute(invocation),
            Command::Laps(cmd) => cmd.execute(invocation),
            Command::Steam(args) => args.execute(invocation),
            Command::Postfx(cmd) => cmd.execute(invocation),
            Command::Shaders(cmd) => cmd.execute(invocation),
            Command::Test(cmd) => cmd.execute(invocation),
            Command::Dev(cmd) => cmd.execute(invocation),
            Command::Update(args) => args.execute(invocation),
            Command::Registry(cmd) => cmd.execute(invocation),
            Command::Hud(cmd) => cmd.execute(invocation),
            Command::UsageSession(args) => args.execute(invocation),
            Command::Careers => {
                registry::careers(&invocation.store, &invocation.profile).map(|()| ExitCode::SUCCESS)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_dead_data_folder_link_stops_all_but_the_commands_that_work_without_it() {
        let dir = std::env::temp_dir().join(format!("swofty-cli-dead-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let (root, target) = (dir.join("data"), dir.join("moved"));
        std::os::unix::fs::symlink(&target, &root).unwrap();
        let store = Store::new(&root);
        let guard = |args: &[&str]| {
            let matches = <Cli as clap::CommandFactory>::command().get_matches_from(args);
            dead_link_guard(&store, &matches)
        };
        for args in [
            &["swofty", "build"][..],
            &["swofty", "run", "--", "game"],
            &["swofty", "--game", "f1_manager_24", "restore"],
            &["swofty", "logs"],
        ] {
            let e = guard(args).unwrap_err().to_string();
            assert!(e.contains(&target.display().to_string()), "{args:?}: {e}");
        }
        for args in [
            &["swofty", "--game", "overcooked_2", "run", "--", "game"][..],
            &["swofty", "uninstall"],
            &["swofty", "logs", "send", "--dry-run"],
        ] {
            assert!(guard(args).unwrap(), "{args:?}");
        }
        assert!(!target.exists() && std::fs::symlink_metadata(&root).unwrap().is_symlink());
        let there = Store::new(&dir);
        let matches = <Cli as clap::CommandFactory>::command().get_matches_from(["swofty", "build"]);
        assert!(!dead_link_guard(&there, &matches).unwrap());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_error_says_its_os_message_once() {
        let e: anyhow::Error = swofty_core::Error::Io {
            path: "F1 25/a.erp".into(),
            source: std::io::Error::from(std::io::ErrorKind::NotFound),
        }
        .into();
        assert_eq!(causes(&e), "F1 25/a.erp: entity not found");
        let e = anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::NotFound)).context("reading x");
        assert_eq!(causes(&e), "reading x: entity not found");
    }
}
