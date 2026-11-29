//! `swofty --game overcooked_2 run -- %command%`: the Steam launch option of a game whose Play the launcher does
//! itself, which puts its Swofty Core in the launch Steam gives and becomes the game.

use std::process::{Command, ExitCode};

use anyhow::{Context, Result, bail};
use swofty_core::games::Exec;

use crate::commands::Invocation;

pub(super) fn run(invocation: &Invocation, command: &[String]) -> Result<ExitCode> {
    let game = invocation.game;
    let id = game.info.id;
    let launch = game
        .launch
        .with_context(|| format!("{} has no launch option to run", game.info.name))?;
    if command.is_empty() {
        bail!(
            "swofty --game {id} run is {name}'s Steam launch option, which Steam runs as \"<swofty>\" --game {id} \
             run -- %command%; to start {name} yourself use swofty --game {id} play",
            name = game.info.name
        );
    }
    let env = |key: &str| std::env::var(key).ok();
    let exec = launch.wrap_steam(&invocation.store.root, command, &env)?;
    for note in &exec.notes {
        eprintln!("swofty: {note}");
    }
    become_game(exec)
}

fn command_of(exec: &Exec) -> Command {
    let mut cmd = Command::new(&exec.program);
    cmd.args(&exec.args).envs(exec.env.iter().map(|(k, v)| (k, v)));
    let output = exec.output.as_ref().and_then(|path| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()
    });
    if let Some(out) = output
        && let Ok(err) = out.try_clone()
    {
        cmd.stdout(out).stderr(err);
    }
    cmd
}

#[cfg(unix)]
fn become_game(exec: Exec) -> Result<ExitCode> {
    use std::os::unix::process::CommandExt;
    let e = command_of(&exec).exec();
    Err(e).with_context(|| format!("running {}", exec.program))
}

#[cfg(not(unix))]
fn become_game(exec: Exec) -> Result<ExitCode> {
    let status = command_of(&exec)
        .status()
        .with_context(|| format!("running {}", exec.program))?;
    Ok(match status.code() {
        Some(0) => ExitCode::SUCCESS,
        Some(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        None => ExitCode::FAILURE,
    })
}
