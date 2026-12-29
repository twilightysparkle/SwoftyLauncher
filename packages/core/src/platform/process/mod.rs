use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use swofty_addon::launcher::GameStatus;

use crate::GAME_EXE;
use crate::session::SessionRecord;

mod elevation;
mod image;
mod list;
mod paths;
mod times;
mod users;

pub use elevation::{ExitProbe, elevation, own_elevation};
use image::origin;
#[cfg(windows)]
pub(crate) use list::named_paths;
pub use list::{descends_from, parent_name};
pub(crate) use list::{matching, named};
use paths::exe_folder;
pub use paths::{host_path, same_folder, same_path};
#[cfg(any(target_os = "linux", windows))]
pub(crate) use times::started;
pub use users::using;

#[derive(Debug, Clone, PartialEq)]
pub struct GameProcess {
    pub pid: u32,
    pub started: Option<SystemTime>,
    pub origin: Origin,
}

impl GameProcess {
    /// Whether this is the game in `dir`. A process that tells nothing about
    /// where it was started from belongs to no copy.
    pub fn is_in(&self, dir: &Path) -> bool {
        self.origin.folders().iter().any(|f| same_folder(f, dir))
    }

    /// Whether this is the game of a folder other than `dir`.
    pub fn elsewhere(&self, dir: &Path) -> bool {
        let folders = self.origin.folders();
        !folders.is_empty() && !folders.iter().any(|f| same_folder(f, dir))
    }
}

/// What a running F1_25.exe tells about which copy of the game it is: the
/// exe file (the process image on Windows, the file mapped at the image base
/// under Wine), and under Wine the Windows path it was started with and the
/// prefix that maps that path's drive.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Origin {
    pub image: Option<String>,
    pub command: Option<String>,
    pub prefix: Option<PathBuf>,
}

impl Origin {
    pub fn folders(&self) -> Vec<PathBuf> {
        let image = self.image.as_deref().and_then(exe_folder);
        let command = self
            .command
            .as_deref()
            .and_then(|c| host_path(c, self.prefix.as_deref()))
            .and_then(|p| exe_folder(&p.to_string_lossy()));
        image.into_iter().chain(command).collect()
    }
}

/// `--<name>=<value>` as one argument, so a value that starts with `-`, such as
/// a profile named `-swofty`, is not read as another flag.
pub fn flag(name: &str, value: impl AsRef<std::ffi::OsStr>) -> std::ffi::OsString {
    let mut arg = std::ffi::OsString::from(format!("--{name}="));
    arg.push(value);
    arg
}

/// The pids of the processes running an exe named `name`.
pub fn running_named(name: &str) -> Vec<u32> {
    named(name).into_iter().map(|p| p.pid).collect()
}

/// The value of `key` in the environment the process `pid` was started with, where the system shows it (Linux).
pub fn env_of(pid: u32, key: &str) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let environ = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    let prefix = format!("{key}=");
    environ
        .split(|&b| b == 0)
        .find_map(|entry| entry.strip_prefix(prefix.as_bytes()))
        .map(|value| String::from_utf8_lossy(value).into_owned())
}

/// The command line the process `pid` was started with, its arguments joined by spaces, where the system shows
/// it: `/proc` on Linux, the process's own record on Windows.
pub fn command_line(pid: u32) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let bytes = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        let args: Vec<String> = bytes
            .split(|&b| b == 0)
            .filter(|a| !a.is_empty())
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect();
        (!args.is_empty()).then(|| args.join(" "))
    }
    #[cfg(windows)]
    {
        list::win32::command_line(pid)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = pid;
        None
    }
}

/// When the process `pid` started, where the system shows it.
pub fn started_at(pid: u32) -> Option<SystemTime> {
    #[cfg(any(target_os = "linux", windows))]
    {
        times::started(pid)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = pid;
        None
    }
}

/// The CPU time this process has used so far on every core together, where the system shows it.
pub fn own_cpu() -> Option<Duration> {
    #[cfg(any(target_os = "linux", windows))]
    {
        times::own_cpu()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

/// Whether the process `pid` runs: it hasn't exited, and isn't only waiting for its parent to reap it.
pub fn alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        let dir = PathBuf::from(format!("/proc/{pid}"));
        dir.join("stat").is_file() && !list::is_dead(&dir)
    }
    #[cfg(windows)]
    {
        ExitProbe::open(pid).is_ok_and(|p| p.exit_code().is_none())
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = pid;
        false
    }
}

/// Starts `c` on its own, apart from this process: no console, input or output, and in a process group of its
/// own, so it outlives this process and a stop sent to this one's group.
pub fn detach(c: &mut Command) -> std::io::Result<std::process::Child> {
    c.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(c, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(c, 0x0000_0008 | 0x0000_0200);
    c.spawn()
}

pub fn game_running() -> bool {
    !game_processes().is_empty()
}

/// The running games of the copy in `dir`.
pub fn games_in(dir: &Path) -> Vec<GameProcess> {
    game_processes().into_iter().filter(|g| g.is_in(dir)).collect()
}

pub fn game_running_in(dir: &Path) -> bool {
    !games_in(dir).is_empty()
}

/// The running game for a launcher plugin's game_status: its process, and the
/// latest swofty session under `data` while that session is still live.
pub fn game_status(data: Option<&Path>) -> GameStatus {
    status_of(&game_processes(), data)
}

fn status_of(processes: &[GameProcess], data: Option<&Path>) -> GameStatus {
    let Some(first) = processes.first() else {
        return GameStatus::default();
    };
    let session = data
        .and_then(|d| std::fs::read_to_string(d.join("sessions/latest.txt")).ok())
        .map(|dir| SessionRecord::read(Path::new(dir.trim())))
        .filter(|s| s.started.is_some() && s.ended.is_none())
        .and_then(|s| Some(s.dir.file_name()?.to_string_lossy().into_owned()));
    GameStatus {
        running: true,
        pid: Some(first.pid),
        since: first
            .started
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64()),
        session,
    }
}

pub fn game_processes() -> Vec<GameProcess> {
    // A process's exe never changes, and reading a running game's maps
    // takes its memory-map lock, so a game's origin is read once under Wine.
    static SEEN: std::sync::Mutex<Vec<(u32, Origin)>> = std::sync::Mutex::new(Vec::new());
    let found = named(GAME_EXE);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    seen.retain(|(pid, _)| found.iter().any(|g| g.pid == *pid));
    found
        .into_iter()
        .map(|g| {
            let origin = match seen.iter().find(|(pid, _)| *pid == g.pid) {
                Some((_, o)) => o.clone(),
                None => {
                    let o = origin(g.pid);
                    if cfg!(target_os = "linux") && o.image.is_some() {
                        seen.push((g.pid, o.clone()));
                    }
                    o
                }
            };
            GameProcess { origin, ..g }
        })
        .collect()
}

/// The games in `running` that were not there before a launch (`before`),
/// that the session did not start (`ours`) and that are not another copy's
/// than the one in `dir`: the EA App build hands a launch back to the EA
/// app, which starts the game again outside the session.
pub fn started_elsewhere(
    running: &[GameProcess],
    dir: &Path,
    before: &[u32],
    ours: impl Fn(u32) -> bool,
) -> Vec<u32> {
    running
        .iter()
        .filter(|g| !before.contains(&g.pid) && !ours(g.pid) && !g.elsewhere(dir))
        .map(|g| g.pid)
        .collect()
}

pub fn rtss_running() -> bool {
    cfg!(windows) && !named("RTSS.exe").is_empty()
}

pub fn steamvr_running() -> bool {
    !named(if cfg!(windows) { "vrserver.exe" } else { "vrserver" }).is_empty()
}

pub fn stop_process(pid: u32) -> std::io::Result<()> {
    let pid = pid.to_string();
    if cfg!(windows) {
        Command::new("taskkill").args(["/PID", &pid]).status()?;
    } else {
        Command::new("kill").args(["-TERM", &pid]).status()?;
    }
    Ok(())
}

/// End `pid` at once, without asking it to close first: a game that has no
/// window yet ignores a polite close.
pub fn kill_process(pid: u32) -> std::io::Result<()> {
    let pid = pid.to_string();
    if cfg!(windows) {
        Command::new("taskkill").args(["/F", "/PID", &pid]).status()?;
    } else {
        Command::new("kill").args(["-KILL", &pid]).status()?;
    }
    Ok(())
}

/// Ask the running games of the copy in `dir` to close, and return their
/// pids. A game that cannot be told to be that copy's is left running.
pub fn stop_game_in(dir: &Path) -> std::io::Result<Vec<u32>> {
    let games = games_in(dir);
    for g in &games {
        stop_process(g.pid)?;
    }
    Ok(games.into_iter().map(|g| g.pid).collect())
}

#[cfg(test)]
mod tests;

/// The pid of a process running `exe` that `pid` is, or that `pid` started directly or further down: a game a
/// wrapper such as `steam-run` started runs as a grandchild, and a Windows exe Proton started runs in a Wine
/// process that names the exe as its first argument.
pub fn descendant_running(pid: u32, exe: &Path) -> Option<u32> {
    #[cfg(target_os = "linux")]
    {
        let name = exe.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let wine = name.to_ascii_lowercase().ends_with(".exe");
        let runs = |p: u32| {
            std::fs::read_link(format!("/proc/{p}/exe")).is_ok_and(|e| same_path(&e, exe))
                || (wine
                    && list::runs_exe(
                        &std::fs::read(format!("/proc/{p}/cmdline")).unwrap_or_default(),
                        name,
                    ))
        };
        descendant_where(pid, runs)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (pid, exe);
        None
    }
}

#[cfg(target_os = "linux")]
fn descendant_where(pid: u32, runs: impl Fn(u32) -> bool) -> Option<u32> {
    if runs(pid) {
        return Some(pid);
    }
    std::fs::read_dir("/proc")
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .find(|p| *p != pid && runs(*p) && descends_from(*p, pid))
}
