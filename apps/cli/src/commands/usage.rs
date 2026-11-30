//! `swofty --game overcooked_2 usage-session --pid <pid> --dir <game folder>`: the usage report of a session that
//! nothing else waits on, run in a process of its own by a start that returns, or becomes the game, before the game
//! closes.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Result;
use clap::Args;
use swofty_core::online::server::usage;
use swofty_core::platform::process::{detach, flag};

use crate::commands::{Execute, Invocation};

pub(crate) const COMMAND: &str = "usage-session";

#[derive(Args)]
pub(crate) struct UsageSessionArgs {
    #[arg(long, help = "The process that plays the session")]
    pid: u32,
    #[arg(long, help = "The game folder of the copy the session plays")]
    dir: PathBuf,
}

impl Execute for UsageSessionArgs {
    fn execute(self, invocation: &Invocation) -> Result<ExitCode> {
        usage::follow(
            &invocation.store.root,
            invocation.game.info.game,
            &self.dir,
            self.pid,
        );
        Ok(ExitCode::SUCCESS)
    }
}

/// The command that reports the session of the copy in `dir` that the process `pid` plays.
fn command(invocation: &Invocation, exe: &Path, pid: u32, dir: &Path) -> std::process::Command {
    let mut c = std::process::Command::new(exe);
    c.arg(flag("data-dir", &invocation.store.root))
        .arg(flag("game", invocation.game.info.id))
        .arg(COMMAND)
        .arg(flag("pid", pid.to_string()))
        .arg(flag("dir", dir))
        .env_remove("LD_PRELOAD");
    c
}

/// Reports the session of the copy in `dir` that the process `pid` plays from a process of its own, which outlives
/// this one, when usage reports are on.
pub(crate) fn report_in_background(invocation: &Invocation, pid: u32, dir: &Path) {
    if !usage::enabled(&invocation.store.root) {
        return;
    }
    let started = std::env::current_exe().and_then(|exe| apart(command(invocation, &exe, pid, dir)));
    if let Err(e) = started {
        eprintln!("swofty: could not start the session's usage report: {e}");
    }
}

/// Starts `c` as no child of this process: through a shell that starts it and exits at once, leaving it to the
/// system. The Steam launch option becomes Steam's `reaper`, which waits for every child it has, so a report left as
/// its child would keep the game running in Steam.
#[cfg(unix)]
fn apart(c: std::process::Command) -> std::io::Result<()> {
    let mut sh = std::process::Command::new("/bin/sh");
    sh.arg("-c")
        .arg(r#""$@" &"#)
        .arg("sh")
        .arg(c.get_program())
        .args(c.get_args());
    for (key, value) in c.get_envs() {
        match value {
            Some(value) => sh.env(key, value),
            None => sh.env_remove(key),
        };
    }
    let status = detach(&mut sh)?.wait()?;
    match status.success() {
        true => Ok(()),
        false => Err(std::io::Error::other(format!(
            "the shell that starts it {status}"
        ))),
    }
}

#[cfg(not(unix))]
fn apart(mut c: std::process::Command) -> std::io::Result<()> {
    detach(&mut c).map(drop)
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;
    use crate::commands::cli::{Cli, Command};

    #[test]
    fn the_background_report_runs_this_cli_for_the_game_and_data_folder_it_was_started_for() {
        let invocation = Invocation {
            store: swofty_core::store::Store::new(Path::new("/data dir")),
            profile: "default".into(),
            named_profile: None,
            game: swofty_core::games::def(swofty_core::game::GameId::Overcooked2),
        };
        let c = command(
            &invocation,
            Path::new("/bin/swofty"),
            4242,
            Path::new("/games/Overcooked 2"),
        );
        let args: Vec<std::ffi::OsString> = std::iter::once(c.get_program().to_owned())
            .chain(c.get_args().map(ToOwned::to_owned))
            .collect();
        assert_eq!(
            args,
            [
                "/bin/swofty",
                "--data-dir=/data dir",
                "--game=overcooked_2",
                "usage-session",
                "--pid=4242",
                "--dir=/games/Overcooked 2"
            ]
        );
        let cli = Cli::try_parse_from(&args).unwrap();
        assert_eq!(cli.game, swofty_core::game::GameId::Overcooked2);
        assert_eq!(cli.data_dir.as_deref(), Some(Path::new("/data dir")));
        let Command::UsageSession(a) = cli.command else {
            panic!("usage-session");
        };
        assert_eq!((a.pid, a.dir.as_path()), (4242, Path::new("/games/Overcooked 2")));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_process_started_apart_is_no_child_of_this_one_and_gets_its_environment() {
        let dir = std::env::temp_dir().join(format!("swofty-usage-apart-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("stat");
        let mut c = std::process::Command::new("/bin/sh");
        c.arg("-c")
            .arg(
                r#"sleep 0.3; echo "$SWOFTY_APART ${LD_PRELOAD:-none}" > "$1.env"; cat /proc/$$/stat > "$1""#,
            )
            .arg("sh")
            .arg(&out)
            .env("SWOFTY_APART", "kept")
            .env_remove("LD_PRELOAD");
        apart(c).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let stat = loop {
            if let Ok(stat) = std::fs::read_to_string(&out)
                && !stat.is_empty()
            {
                break stat;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the process started apart never ran"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        let parent: u32 = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(1))
            .and_then(|p| p.parse().ok())
            .unwrap();
        assert_ne!(parent, std::process::id());
        assert_eq!(
            std::fs::read_to_string(out.with_extension("env")).unwrap().trim(),
            "kept none"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
