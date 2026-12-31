use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Instant;

use swofty_core::data::{relocate, space};
use swofty_core::diagnostics::launch;
use swofty_core::game_folder::recovery::SessionLock;
use swofty_core::platform::app_control::{self, Block};
use swofty_core::platform::disk;
use swofty_core::platform::process::flag;
use swofty_core::platform::steam;
use swofty_core::session::LaunchMode;
use swofty_core::store::Store;
use swofty_i18n::{tr, trf};

use super::{Install, now_secs};

pub const DIRECT_START_FILE: &str = "swofty/direct_start.json";

fn room_environment(command: &mut Command, netplay: Option<&str>, row_ids: Option<&Path>) {
    use swofty_core::online::multiplayer::client::LAUNCH_ENV;
    use swofty_core::row_ids::ENV;

    // A launcher restarted from a room must not pass that room's settings to the next game.
    command.env_remove(LAUNCH_ENV).env_remove(ENV);
    if let Some(armed) = netplay {
        command.env(LAUNCH_ENV, armed);
        if let Some(file) = row_ids {
            command.env(ENV, file);
        }
    }
}

pub struct Launch {
    child: Child,
    root: PathBuf,
    game: PathBuf,
    status: Option<ExitStatus>,
    direct_start: Option<PathBuf>,
    pub since: Instant,
    pub at: f64,
    pub log: PathBuf,
    pub saw_game: bool,
    pub stage: Option<String>,
    pub profile: String,
    /// The build's HUD customisation warning was shown, or looked for once the game showed up.
    pub hud_checked: bool,
    /// The Play press already showed which mods' database changes are left out.
    pub left_out_checked: bool,
    pub stock_cars_checked: bool,
    /// The launcher asks about missing entrants at this start, or its notice was shown or looked for.
    pub entrants_checked: bool,
}

impl Launch {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        store: &Store,
        profile: &str,
        install: &Install,
        mode: LaunchMode,
        netplay: Option<&str>,
        row_ids: Option<&Path>,
        direct_start: Option<&str>,
        steam_saves_once: bool,
        ask_missing_entrants: bool,
    ) -> Result<Self, String> {
        let cli = cli_path(store).ok_or_else(|| app_control::missing(&expected_cli(store)))?;
        let at = now_secs();
        let log = store.root.join("state/launcher-run.log");
        let out = std::fs::create_dir_all(store.root.join("state"))
            .and_then(|_| File::create(&log))
            .map_err(|e| format!("{}: {e}", log.display()))?;
        let err = out.try_clone().map_err(|e| e.to_string())?;
        if !SessionLock::held_elsewhere(&store.root) {
            std::fs::remove_file(store.root.join(steam::client::STAGE_FILE)).ok();
        }
        let mut c = Command::new(&cli);
        c.args(run_args(
            &store.root,
            profile,
            &install.dir,
            mode,
            steam_saves_once,
            ask_missing_entrants,
        ));
        room_environment(&mut c, netplay, row_ids);
        render_host_environment(&mut c);
        let request_file = install.dir.join(DIRECT_START_FILE);
        std::fs::remove_file(&request_file).ok();
        let direct_start = match direct_start {
            Some(request) => {
                std::fs::create_dir_all(install.dir.join("swofty"))
                    .and_then(|()| std::fs::write(&request_file, request))
                    .map_err(|e| format!("{}: {e}", request_file.display()))?;
                Some(request_file)
            }
            None => None,
        };
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        let child = c
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .spawn()
            .map_err(|e| not_started(store, &log, &cli, &e))?;
        Ok(Self {
            child,
            root: store.root.clone(),
            game: install.dir.clone(),
            status: None,
            direct_start,
            since: Instant::now(),
            at,
            log,
            saw_game: false,
            stage: None,
            profile: profile.to_owned(),
            hud_checked: false,
            left_out_checked: false,
            stock_cars_checked: false,
            entrants_checked: false,
        })
    }

    pub fn finished(&mut self) -> Option<bool> {
        let status = self.child.try_wait().ok().flatten()?;
        self.status = Some(status);
        Some(status.success())
    }

    pub fn failure(&self) -> String {
        let drives = [
            Some(self.root.clone()),
            Some(self.game.clone()),
            space::game_drive(),
        ];
        explain(
            &std::fs::read_to_string(&self.log).unwrap_or_default(),
            self.status,
            &short_drives(drives.into_iter().flatten(), measure),
            &|drive| disk::free_space(Path::new(&format!(r"{drive}:\"))),
        )
    }
}

impl Drop for Launch {
    fn drop(&mut self) {
        if let Some(file) = &self.direct_start {
            std::fs::remove_file(file).ok();
        }
    }
}

/// The CLI's arguments for Play. Values go as `--flag=value`, so a profile named
/// `-swofty` from before such names were refused is not read as a flag.
pub(crate) fn run_args(
    data: &Path,
    profile: &str,
    game: &Path,
    mode: LaunchMode,
    steam_saves_once: bool,
    ask_missing_entrants: bool,
) -> Vec<OsString> {
    let mut args = vec![
        flag("data-dir", data),
        flag("profile", profile),
        "run".into(),
        "--apply".into(),
    ];
    if mode.is_vr() {
        args.push("--vr".into());
    }
    if steam_saves_once {
        args.push("--steam-saves-once".into());
    }
    if ask_missing_entrants {
        args.push("--ask-missing-entrants".into());
    }
    args.push(flag("game", game));
    args
}

/// A CLI that would not start: the error goes in the launch log. One Windows
/// refused is also recorded for Send Logs, and says what blocked it.
pub(super) fn not_started(store: &Store, log: &Path, cli: &Path, e: &std::io::Error) -> String {
    let block = Block::of(cli, e);
    let mut lines = format!("swofty-launcher: could not start {}: {e}\n", cli.display());
    if let Some(b) = &block {
        lines.push_str(&format!("swofty-launcher: {}\n", b.headline()));
        launch::Failure::new(launch::Cause::Blocked(b.clone()))
            .write(&store.root)
            .ok();
    }
    std::fs::write(log, lines).ok();
    block.map_or_else(|| e.to_string(), |b| b.text())
}

/// The drives of `paths` with little room left, as `measure` finds them: name and free bytes, each once. A path is
/// measured as File Explorer writes it, so a drive is named `C:` and not `\\?\C:`.
pub(super) fn short_drives(
    paths: impl Iterator<Item = PathBuf>,
    measure: impl Fn(&Path) -> Option<(disk::Volume, u64)>,
) -> Vec<(String, u64)> {
    let mut seen = Vec::new();
    let mut short = Vec::new();
    for path in paths {
        let Some((volume, free)) = measure(&relocate::real_path(&path)) else {
            continue;
        };
        if free < space::WARN_BELOW && !seen.contains(&volume.id) {
            seen.push(volume.id);
            short.push((volume.name, free));
        }
    }
    short
}

fn measure(path: &Path) -> Option<(disk::Volume, u64)> {
    Some((disk::volume(path)?, disk::free_space(path)?))
}

/// The drive of the path `text` names: `Some(None)` for a path with no drive letter (Linux, a network share),
/// `None` when it names no path.
fn named_drive(text: &str) -> Option<Option<char>> {
    let letter = text.as_bytes().windows(3).enumerate().find(|(at, w)| {
        w[0].is_ascii_alphabetic()
            && w[1] == b':'
            && matches!(w[2], b'\\' | b'/')
            && (*at == 0 || !text.as_bytes()[at - 1].is_ascii_alphanumeric())
    });
    if let Some((_, w)) = letter {
        return Some(Some(char::from(w[0].to_ascii_uppercase())));
    }
    (text.starts_with('/') || text.contains(" /") || text.contains(r" \\")).then_some(None)
}

fn drive_free(drive: &str, free: u64) -> String {
    trf!(
        "Drive {drive} has {free} GB free",
        drive = drive.trim_end_matches(':'),
        free = disk::gb(free)
    )
}

/// What the player is told when a launch ends before the game starts. The CLI's error stays, followed by the drives
/// of `short` as a fact; low room is given as the cause only when the CLI says a drive ran out, or when it exited
/// 101, a panic, with nothing written. An out-of-room error that names a path points at that path's drive alone,
/// as `free_on` reads it. An error something is added to is put cause first here, and what is added has no `: ` for
/// [`cause_first`] to split at.
pub(super) fn explain(
    log: &str,
    status: Option<ExitStatus>,
    short: &[(String, u64)],
    free_on: &dyn Fn(char) -> Option<u64>,
) -> String {
    let why = launch_failure(log, status);
    if why.contains(swofty_core::game_folder::busy::CANCELLED) {
        return why;
    }
    let code = status.and_then(|s| s.code());
    let full = code == Some(i32::from(launch::DRIVE_FULL_EXIT)) || log.contains(launch::DRIVE_FULL);
    let panicked = code == Some(101) || why.contains(": 101)");
    let bare = why.is_empty()
        || why == "swofty"
        || why.ends_with(": swofty")
        || (panicked && (why.contains(launch::NO_REASON) || why.contains("without output; see")));
    let named = if full && !bare { named_drive(&why) } else { None };
    let drives = match named {
        Some(drive) => drive
            .and_then(|d| Some(drive_free(&d.to_string(), free_on(d)?)))
            .unwrap_or_default(),
        None => short
            .iter()
            .map(|(drive, free)| drive_free(drive, *free))
            .collect::<Vec<_>>()
            .join(". "),
    };
    if !bare && !full && drives.is_empty() {
        return why;
    }
    let mut said = if !bare {
        cause_first(&why).trim_end_matches('.').to_owned()
    } else if full {
        tr("a drive ran out of space before the game started").to_owned()
    } else if panicked && !drives.is_empty() {
        return trf!(
            "Swofty stopped before the game started, and there is little room left. {drives}. Free up space there, then press Play again. Settings > Storage shows what takes it",
            drives = drives
        );
    } else {
        tr("Swofty stopped unexpectedly before the game started. Press Send logs so it can be looked at")
            .to_owned()
    };
    if !drives.is_empty() {
        said = format!("{said}. {drives}");
    }
    if full {
        let advice = match named {
            Some(Some(drive)) => trf!(
                "Free up space on drive {drive}, then press Play again. Settings > Storage shows what takes it",
                drive = drive
            ),
            _ => {
                tr("Free up space, then press Play again. Settings > Storage shows what takes it").to_owned()
            }
        };
        said = format!("{said}. {advice}");
    }
    said
}

/// Why the CLI exited before the game started, from its log, or else its exit
/// status. A CLI that crashed without writing its error says it crashed.
pub(super) fn launch_failure(log: &str, status: Option<ExitStatus>) -> String {
    if let Some(status) = status.filter(crashed)
        && error_line(log).is_none()
    {
        return trf!(
            "the swofty command crashed ({status}) before the game started. Reinstall Swofty Launcher with the \
             installer from launcher.swofty.net; your addons and settings are kept",
            status = status
        );
    }
    failure_line(log).unwrap_or_else(|| match status {
        Some(status) => trf!(
            "the swofty command exited ({status}) before the game started, without saying why",
            status = status
        ),
        None => tr("the launch exited before the game started").to_owned(),
    })
}

/// The wrapper's last error, from its `swofty: ` line, or else the last line it
/// wrote. An error over several lines gives its first, which says what failed.
/// A command line the CLI refused gives clap's `error: ` line.
pub(super) fn failure_line(log: &str) -> Option<String> {
    error_line(log).or_else(|| {
        log.lines()
            .rfind(|l| !l.trim().is_empty())
            .map(|l| l.trim_end_matches(':').to_owned())
    })
}

/// The error the CLI wrote: clap's refusal of its command line, or its last
/// `swofty: ` line.
fn error_line(log: &str) -> Option<String> {
    let lines: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
    if let Some(error) = usage_error(&lines) {
        return Some(trf!(
            "the swofty command refused its command line: {error}",
            error = error
        ));
    }
    lines
        .iter()
        .rev()
        .find_map(|l| l.strip_prefix("swofty: "))
        .map(|l| l.trim_end_matches(':').to_owned())
}

fn crashed(status: &ExitStatus) -> bool {
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(status);
    #[cfg(not(unix))]
    let signal = None;
    crash(status.code(), signal)
}

/// An exit that is a crash: an NTSTATUS error code, such as an access
/// violation (0xc0000005), other than the one for a console's Ctrl-C, or
/// SIGILL, SIGABRT, SIGBUS, SIGFPE or SIGSEGV.
pub(super) fn crash(code: Option<i32>, signal: Option<i32>) -> bool {
    const CONTROL_C_EXIT: u32 = 0xC000_013A;
    let ntstatus = code.is_some_and(|c| (c as u32) >> 30 == 0b11 && c as u32 != CONTROL_C_EXIT);
    ntstatus || signal.is_some_and(|s| matches!(s, 4 | 6 | 7 | 8 | 11))
}

/// clap's report of arguments it could not parse: an `error: ` line, then
/// the usage.
pub(super) fn usage_error<'a>(lines: &[&'a str]) -> Option<&'a str> {
    let at = lines.iter().position(|l| l.starts_with("error: "))?;
    lines[at..]
        .iter()
        .any(|l| l.starts_with("Usage: "))
        .then(|| lines[at].trim_start_matches("error: ").trim())
}

/// A failure as the play bar leads with it: a wrapper's error with its
/// innermost cause first and what the wrapper was doing after it, and any
/// other as it is.
pub fn cause_first(failure: &str) -> String {
    let Some(reason) = failure
        .strip_prefix("the wrapper exited (")
        .and_then(|rest| rest.split_once(") "))
        .and_then(|(_, rest)| rest.split_once(": "))
        .map(|(_, reason)| reason)
    else {
        return failure.to_owned();
    };
    match reason.rsplit_once(": ") {
        Some((doing, cause)) if !cause.trim().is_empty() => format!("{cause} ({doing})"),
        _ => reason.to_owned(),
    }
}

/// The CLI runs the render service while the game runs. Its webview process is this launcher on Windows and the
/// `swofty-ads` beside it on Linux, wherever the CLI itself is.
fn render_host_environment(c: &mut Command) {
    if std::env::var_os(swofty_render::HOST_ENV).is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let host = if cfg!(windows) {
        exe
    } else {
        exe.with_file_name("swofty-ads")
    };
    if host.is_file() {
        c.env(swofty_render::HOST_ENV, host);
    }
}

pub(crate) fn cli_path(store: &Store) -> Option<PathBuf> {
    swofty_core::platform::cli::find(&store.root)
}

pub(super) fn expected_cli(store: &Store) -> PathBuf {
    swofty_core::platform::cli::expected(&store.root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use swofty_core::online::multiplayer::client::LAUNCH_ENV;
    use swofty_core::row_ids::ENV;

    #[test]
    fn only_room_launches_pass_multiplayer_settings_to_the_game() {
        let mut cmd = Command::new("swofty");
        let file = Path::new("room.json");
        for (armed, rows) in [(Some("join"), Some(file)), (None, None), (Some("host"), None)] {
            cmd.env(LAUNCH_ENV, "stale").env(ENV, "old.json");
            room_environment(&mut cmd, armed, rows);
            let value = |name: &str| cmd.get_envs().find(|(key, _)| *key == name).unwrap().1;
            assert_eq!(value(LAUNCH_ENV), armed.map(OsStr::new));
            assert_eq!(value(ENV), rows.map(Path::as_os_str));
        }
    }
}
