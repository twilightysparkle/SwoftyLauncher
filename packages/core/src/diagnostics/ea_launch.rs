//! Evidence for an EA app launch that started nothing: which EA-side
//! processes came and went after the launch link, and the Windows event log
//! entries and EA app logs around it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::GAME_EXE;

pub const WATCHED: [&str; 4] = [
    GAME_EXE,
    "EAAntiCheat.GameServiceLauncher.exe",
    "EAAntiCheat.GameService.exe",
    "EAAntiCheat.Installer.Tool.exe",
];
pub const SHORT_LIVED: Duration = Duration::from_secs(30);
pub const EVENT_WINDOW_MS: u64 = 24 * 3_600_000;
pub const EVENTS_KEPT: usize = 40;
pub const STEAM_EVENTS_KEPT: usize = 10;
pub const EVENTS_READ: usize = 400;
pub const LOG_FILES: usize = 4;
pub const LOG_TAIL: u64 = 256 << 10;
const EVENT_MARKERS: [&str; 8] = [
    "swofty-launcher.exe",
    "f1_25.exe",
    "f1manager24.exe",
    "overcooked2.exe",
    "eaanticheat",
    "eadesktop",
    "ealauncher",
    "electronic arts",
];

pub fn describe_elevation(elevated: Option<bool>) -> &'static str {
    match elevated {
        Some(true) => "elevated (administrator)",
        Some(false) => "not elevated",
        None => "unknown (not readable; an elevated process is not readable from a normal one)",
    }
}

pub fn elevation_line(launcher: Option<bool>, ea_app: Option<Option<bool>>) -> String {
    let app = match ea_app {
        Some(e) => describe_elevation(e).to_owned(),
        None => "not running".to_owned(),
    };
    format!(
        "launcher is {}; EA app (EADesktop.exe) is {app}",
        describe_elevation(launcher)
    )
}

pub fn exit_text(code: Option<u32>) -> String {
    match code {
        Some(c) => format!("exit code {c} (0x{c:08x})"),
        None => "exit code unreadable".to_owned(),
    }
}

/// The session log line for the game the EA app started, once it has exited.
pub fn exited_line(pid: u32, code: Option<u32>) -> String {
    match code {
        Some(c) => {
            let name = crate::diagnostics::crash::fatal_name(c)
                .map(|n| format!(", {n}"))
                .unwrap_or_default();
            format!("F1 25 exited (pid {pid}, exit code {c:#010x}{name})")
        }
        None => format!("F1 25 exited (pid {pid}, exit code unreadable)"),
    }
}

/// The F1 25 the EA app started for a session. The handle opened when the
/// game starts keeps its exit code readable after it exits, though the EA
/// app owns the process.
pub struct GameExit {
    pid: u32,
    probe: Option<crate::platform::process::ExitProbe>,
    ended: Option<Option<u32>>,
}

impl GameExit {
    /// The game's exit watch, and the line to log when its handle could not
    /// be opened; the session then goes on without the exit code.
    pub fn open(pid: u32) -> (Self, Option<String>) {
        Self::with(pid, crate::platform::process::ExitProbe::open(pid))
    }

    fn with(pid: u32, probe: std::io::Result<crate::platform::process::ExitProbe>) -> (Self, Option<String>) {
        let (probe, line) = match probe {
            Ok(p) => (Some(p), None),
            Err(e) => (
                None,
                Some(format!(
                    "could not open F1 25 (pid {pid}) to read its exit code ({e}); the session goes on without it"
                )),
            ),
        };
        (
            Self {
                pid,
                probe,
                ended: None,
            },
            line,
        )
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The exit line, once, when the game's pid is no longer in `running`.
    pub fn observe(&mut self, running: &[u32]) -> Option<String> {
        if self.ended.is_some() || running.contains(&self.pid) {
            return None;
        }
        let code = self.probe.as_ref().and_then(|p| p.exit_code());
        self.ended = Some(code);
        Some(exited_line(self.pid, code))
    }

    /// The exit code, once the game has exited and its handle gave one.
    pub fn code(&self) -> Option<u32> {
        self.ended.flatten()
    }
}

struct Seen {
    name: String,
    appeared: Instant,
    probe: Option<crate::platform::process::ExitProbe>,
}

pub struct Tracker {
    sent: Instant,
    ignore: Vec<u32>,
    live: HashMap<u32, Seen>,
    history: Vec<String>,
}

impl Tracker {
    pub fn new(sent: Instant, running: &[(String, u32)]) -> Self {
        Self {
            sent,
            ignore: running.iter().map(|(_, pid)| *pid).collect(),
            live: HashMap::new(),
            history: Vec::new(),
        }
    }

    pub fn observe(&mut self, running: &[(String, u32)], now: Instant) -> Vec<String> {
        let mut lines = Vec::new();
        for (name, pid) in running {
            if self.ignore.contains(pid) || self.live.contains_key(pid) {
                continue;
            }
            lines.push(format!(
                "{name} (pid {pid}) appeared {} s after the launch link",
                now.duration_since(self.sent).as_secs()
            ));
            self.live.insert(
                *pid,
                Seen {
                    name: name.clone(),
                    appeared: now,
                    probe: crate::platform::process::ExitProbe::open(*pid).ok(),
                },
            );
        }
        let gone: Vec<u32> = self
            .live
            .keys()
            .copied()
            .filter(|pid| !running.iter().any(|(_, p)| p == pid))
            .collect();
        for pid in gone {
            let Some(seen) = self.live.remove(&pid) else {
                continue;
            };
            let lived = now.duration_since(seen.appeared);
            let code = seen.probe.as_ref().and_then(|p| p.exit_code());
            let short = if lived <= SHORT_LIVED {
                ", it exited right away"
            } else {
                ""
            };
            lines.push(format!(
                "{} (pid {pid}) exited after {} s with {}{short}",
                seen.name,
                lived.as_secs(),
                exit_text(code)
            ));
        }
        self.history.extend(lines.iter().cloned());
        lines
    }

    pub fn summary(&self, waited: Duration) -> String {
        let seen = if self.history.is_empty() {
            "no F1_25.exe or EAAntiCheat process appeared".to_owned()
        } else {
            format!("saw: {}", self.history.join("; "))
        };
        let still: Vec<String> = self
            .live
            .iter()
            .map(|(pid, s)| format!("{} (pid {pid})", s.name))
            .collect();
        let still = if still.is_empty() {
            String::new()
        } else {
            format!("; still running: {}", still.join(", "))
        };
        format!(
            "no game after {} s of the launch link; {seen}{still}",
            waited.as_secs()
        )
    }
}

pub fn running_watched() -> Vec<(String, u32)> {
    WATCHED
        .iter()
        .flat_map(|name| {
            crate::platform::process::named(name)
                .into_iter()
                .map(move |p| ((*name).to_owned(), p.pid))
        })
        .collect()
}

pub fn ea_app_elevation() -> Option<Option<bool>> {
    crate::platform::process::named(crate::platform::ea_app::PROCESS)
        .first()
        .map(|p| crate::platform::process::elevation(p.pid))
}

const STEAM_PROGRAMS: [&str; 2] = ["steam.exe", "steamwebhelper.exe"];

pub fn event_query(window_ms: u64) -> String {
    format!("*[System[TimeCreated[timediff(@SystemTime) <= {window_ms}]]]")
}

pub fn events(text: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = text.match_indices("Event[").map(|(i, _)| i).collect();
    starts.retain(|&i| i == 0 || text.as_bytes()[i - 1] == b'\n');
    starts
        .iter()
        .enumerate()
        .map(|(n, &s)| text[s..starts.get(n + 1).copied().unwrap_or(text.len())].trim_end())
        .collect()
}

pub fn is_relevant(event: &str) -> bool {
    let lower = event.to_ascii_lowercase();
    EVENT_MARKERS.iter().any(|m| lower.contains(m))
        && (lower.contains("application error")
            || lower.contains("windows error reporting")
            || lower.contains("application hang")
            || lower.contains("eaanticheat")
            || lower.contains("eadesktop")
            || lower.contains("f1_25.exe")
            || lower.contains("f1manager24.exe")
            || lower.contains("overcooked2.exe"))
}

/// Whether a crash or hang entry is about Steam itself. The program is the first one the entry names, whatever
/// language its labels are in.
fn is_steam_crash(event: &str) -> bool {
    let lower = event.to_ascii_lowercase();
    ["application error", "windows error reporting", "application hang"]
        .iter()
        .any(|source| lower.contains(source))
        && lower
            .split(|c: char| {
                c.is_whitespace() || matches!(c, ',' | ':' | ';' | '"' | '\u{ff0c}' | '\u{ff1a}' | '\u{3001}')
            })
            .find(|word| word.ends_with(".exe"))
            .is_some_and(|program| STEAM_PROGRAMS.contains(&program))
}

/// The newest `keep` entries about our programs, and the newest [`STEAM_EVENTS_KEPT`] about Steam.
pub fn relevant_events(text: &str, keep: usize) -> Vec<&str> {
    let (mut ours, mut steam) = (0, 0);
    events(text)
        .into_iter()
        .filter(|event| {
            let (count, limit) = if is_relevant(event) {
                (&mut ours, keep)
            } else if is_steam_crash(event) {
                (&mut steam, STEAM_EVENTS_KEPT)
            } else {
                return false;
            };
            *count += 1;
            *count <= limit
        })
        .collect()
}

/// The fields of a Windows event that name the computer or the account.
const PRIVATE_FIELDS: [&str; 3] = ["User:", "User Name:", "Computer:"];

/// `text` with the folder name after every `Users` in a path replaced.
fn scrub_profiles(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (found, word) in lower.match_indices("users") {
        let start = found + word.len() + 1;
        let separated = |i: usize| matches!(lower.as_bytes().get(i), Some(b'\\' | b'/'));
        if found < at || found == 0 || !separated(found - 1) || !separated(start - 1) {
            continue;
        }
        let end = text[start..]
            .find(['\\', '/', '"', '\r', '\n'])
            .map_or(text.len(), |n| start + n);
        out.push_str(&text[at..start]);
        out.push_str("[user]");
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

/// How the security identifiers of accounts on a computer, a domain or Entra ID start.
const SID_STARTS: [&str; 2] = ["S-1-5-21-", "S-1-12-1-"];

fn scrub_sids(mut text: String) -> String {
    for prefix in SID_STARTS {
        while let Some(start) = text.find(prefix) {
            let rest = &text[start + prefix.len()..];
            let end = rest
                .find(|c: char| !c.is_ascii_digit() && c != '-')
                .unwrap_or(rest.len());
            text.replace_range(start..start + prefix.len() + end, "[sid]");
        }
    }
    text
}

/// `text` with `name` replaced by `tag` wherever it stands as a word of its own, in any case.
fn scrub_name(text: &str, name: &str, tag: &str) -> String {
    if name.len() < 3 {
        return text.to_owned();
    }
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, found) in lower.match_indices(&name.to_ascii_lowercase()) {
        let end = start + found.len();
        let in_word = text[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
            || text[end..].chars().next().is_some_and(char::is_alphanumeric);
        if !in_word {
            out.push_str(&text[at..start]);
            out.push_str(tag);
            at = end;
        }
    }
    out.push_str(&text[at..]);
    out
}

/// Windows event text without user folder names, security identifiers, account fields and the names of this
/// computer and account.
pub fn scrub_events(text: &str) -> String {
    let own = |var: &str| std::env::var(var).unwrap_or_default();
    scrub_events_for(text, &own("USERNAME"), &own("COMPUTERNAME"))
}

/// [`scrub_events`] for the account `user` on `computer`. The values are replaced too because the field labels
/// may be translated.
fn scrub_events_for(text: &str, user: &str, computer: &str) -> String {
    let computers: Vec<&str> = text
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("Computer:"))
        .map(str::trim)
        .filter(|c| c.len() > 3)
        .collect();
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let indent = body.len() - body.trim_start().len();
        match PRIVATE_FIELDS.iter().find(|f| body[indent..].starts_with(**f)) {
            Some(field) => {
                out.push_str(&body[..indent]);
                out.push_str(field);
                out.push_str(" [redacted]");
                out.push_str(&line[body.len()..]);
            }
            None => out.push_str(line),
        }
    }
    for computer in computers {
        out = out.replace(computer, "[computer]");
    }
    let out = scrub_sids(scrub_profiles(&out));
    scrub_name(&scrub_name(&out, computer, "[computer]"), user, "[user]")
}

/// How long after the game ended Windows has surely written its entry for a hang.
const HANG_SETTLED: Duration = Duration::from_secs(60);

/// How much longer the events in `report` are worth reading again, for a game that ended at `ended` (Unix seconds)
/// while it wasn't responding: Windows writes its hang entry some time after the game is gone. None when the entry is
/// there or had its time.
pub fn hang_wait(report: &str, ended: f64, now: f64) -> Option<Duration> {
    let hung = |e: &&str| {
        let e = e.to_ascii_lowercase();
        e.contains("f1_25.exe") && (e.contains("application hang") || e.contains("apphang"))
    };
    let told = events(report)
        .into_iter()
        .filter(hung)
        .any(|e| event_time(e).is_none_or(|at| at + 1.0 >= ended));
    let left = HANG_SETTLED.as_secs_f64() - (now - ended);
    (!told && left > 0.0).then(|| Duration::from_secs_f64(left))
}

/// When an entry was written, in Unix seconds, from its `Date:` line.
fn event_time(event: &str) -> Option<f64> {
    let line = event.lines().find_map(|l| l.trim().strip_prefix("Date:"))?;
    let (whole, _) = line.trim().split_once('.')?;
    crate::catalog::epoch(&format!("{whole}Z")).map(|s| s as f64)
}

pub fn events_report(text: &str) -> String {
    let kept = relevant_events(text, EVENTS_KEPT);
    if kept.is_empty() {
        return "no Application log entries naming the launcher, F1_25.exe, F1Manager24.exe, Overcooked2.exe, Steam, EAAntiCheat or the EA \
                app in the last 24 hours\n"
            .to_owned();
    }
    let mut out = format!(
        "{} Application log entries from the last 24 hours that name the launcher, F1_25.exe, F1Manager24.exe, Overcooked2.exe, \
         Steam, EAAntiCheat or the EA app, newest first\n\n",
        kept.len()
    );
    for e in kept {
        out.push_str(e);
        out.push_str("\n\n");
    }
    scrub_events(&out)
}

#[cfg(windows)]
pub fn application_events() -> Result<String, String> {
    let query = format!("/q:{}", event_query(EVENT_WINDOW_MS));
    let count = format!("/c:{EVENTS_READ}");
    let raw = crate::platform::run_as_admin::windows_tool_within(
        "wevtutil",
        &["qe", "Application", &query, "/f:text", &count, "/rd:true"],
        Duration::from_secs(20),
    )?;
    Ok(events_report(&raw))
}

#[cfg(not(windows))]
pub fn application_events() -> Result<String, String> {
    Err("the Windows event log is only on Windows".to_owned())
}

pub fn log_dirs() -> Vec<PathBuf> {
    if !cfg!(windows) {
        return Vec::new();
    }
    [
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(r"Electronic Arts\EA Desktop\Logs")),
        std::env::var_os("ProgramData").map(|d| PathBuf::from(d).join(r"EA Desktop\Logs")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub fn newest_logs(dirs: &[PathBuf], n: usize) -> Vec<PathBuf> {
    let mut found: Vec<(SystemTime, PathBuf)> = dirs
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let path = e.path();
            let ext = path.extension()?.to_str()?.to_ascii_lowercase();
            matches!(ext.as_str(), "log" | "txt").then_some(())?;
            Some((e.metadata().ok()?.modified().ok()?, path))
        })
        .collect();
    found.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
    found.into_iter().take(n).map(|(_, p)| p).collect()
}

pub const PROXY_LOG: &str = "EAEgsProxy.log";
const VIRUS_TEXT: &str = "contains a virus or potentially unwanted software";
const VIRUS_CODE: &str = "0xe1";
const NOT_FOUND_TEXT: &str = "cannot find the file specified";
const NOT_FOUND_CODE: &str = " 0x2";

pub fn proxy_virus_block(log: &str, exe: &str, since: i64) -> bool {
    proxy_start_failed(log, exe, (VIRUS_TEXT, VIRUS_CODE), |t| {
        t.is_none_or(|t| t >= since)
    })
}

/// The proxy found no file to start at or after `staged`, when offline play
/// put its file there. Something removed that file within seconds, which is
/// an antivirus: an EA app repair writes EA's own file in its place. Only a
/// line with its time counts.
pub fn proxy_file_missing(log: &str, exe: &str, staged: i64) -> bool {
    proxy_start_failed(log, exe, (NOT_FOUND_TEXT, NOT_FOUND_CODE), |t| {
        t.is_some_and(|t| t >= staged)
    })
}

fn proxy_start_failed(
    log: &str,
    exe: &str,
    (text, code): (&str, &str),
    when: impl Fn(Option<i64>) -> bool,
) -> bool {
    let exe = exe.to_ascii_lowercase();
    log.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("createprocess")
            && lower.contains(&exe)
            && (lower.contains(text) || lower.trim_end().ends_with(code))
            && when(
                line.split_once('[')
                    .and_then(|(_, rest)| crate::catalog::epoch(rest)),
            )
    })
}

pub const APP_LOG: &str = "EADesktop.log";
const LAUNCH_ERROR: &str = "External Launcher launch error received:";
const CREATE_FAILED: &str = "errorCode[ErrorCreatingProcess]";

const PROCESS_FAILED: &str = "[PROCESS] Create Process:";
const OS_ERROR: &str = "OS ErrorCode:";

/// A start of F1 25's launch file that the EA app logged as refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused {
    pub at: i64,
    /// Windows' error code, when the line names one.
    pub code: Option<i32>,
}

/// The newest refusal the EA app logged at or after `since`: for a copy it
/// starts through another store's launcher, under one of `titles`; for one it
/// starts itself, of `program`.
pub fn start_refused(log: &str, titles: &[String], program: &Path, since: i64) -> Option<Refused> {
    let exe = format!("exe=[{}]", program.to_string_lossy())
        .replace('\\', "/")
        .to_lowercase();
    log.lines()
        .filter_map(|line| {
            let code = refusal_code(line, titles, &exe)?;
            let at = crate::catalog::epoch(line.split_once('[')?.1)?;
            (at >= since).then_some(Refused { at, code })
        })
        .max_by_key(|r| r.at)
}

/// None when `line` is no refusal; else the error code it names.
fn refusal_code(line: &str, titles: &[String], exe: &str) -> Option<Option<i32>> {
    if line.contains(LAUNCH_ERROR) {
        let ours = line.contains(CREATE_FAILED)
            && titles
                .iter()
                .any(|t| line.contains(&format!("masterTitleId[{t}]")));
        return ours.then_some(None);
    }
    if !line.contains(PROCESS_FAILED) || !line.replace('\\', "/").to_lowercase().contains(exe) {
        return None;
    }
    let (_, code) = line.split_once(OS_ERROR)?;
    Some(i32::from_str_radix(code.trim().trim_start_matches("0x"), 16).ok())
}

pub fn app_logs() -> Vec<String> {
    log_dirs()
        .iter()
        .filter_map(|d| tail(&d.join(APP_LOG), LOG_TAIL))
        .collect()
}

pub fn proxy_logs() -> Vec<String> {
    log_dirs()
        .iter()
        .map(|d| d.join(PROXY_LOG))
        .filter_map(|p| tail(&p, LOG_TAIL))
        .collect()
}

fn tail(path: &Path, cap: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(cap))).ok()?;
    let mut data = Vec::new();
    f.read_to_end(&mut data).ok()?;
    Some(String::from_utf8_lossy(&data).into_owned())
}

pub fn log_entry_name(path: &Path, taken: &mut Vec<String>) -> String {
    let base = path
        .file_name()
        .map_or_else(|| "log".to_owned(), |n| n.to_string_lossy().into_owned());
    let mut name = base.clone();
    let mut n = 2;
    while taken.contains(&name) {
        name = format!("{n}-{base}");
        n += 1;
    }
    taken.push(name.clone());
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "Event[0]:\n  Log Name: Application\n  Source: Application Error\n  Description:\n\
Faulting application name: F1_25.exe, version: 1.0\n\nEvent[1]:\n  Log Name: Application\n  Source: Chrome\n  \
Description: nothing\n\nEvent[2]:\n  Log Name: Application\n  Source: Windows Error Reporting\n  Description:\n\
Fault bucket, type 5\nP1: EADesktop.exe\n";

    const OVERCOOKED_2_CRASH: &str = "Event[0]:\n  Log Name: Application\n  Source: Application Error\n  \
Description:\nFaulting application name: Overcooked2.exe, version: 2017.4.8.0\nFaulting module name: mono.dll\n";

    const MANAGER_CRASH: &str = "Event[0]:\n  Log Name: Application\n  Source: Application Error\n  \
Description:\nFaulting application name: F1Manager24.exe, version: 0.0.0.0\nException code: 0xc0000005\n";

    const PROXY_BLOCKED: &str = "\
839:    20\t[2026-11-01T01:57:04.895Z]\tPID: 13588\tTID: 29620\tERROR   \t(eax::services::process::ProcessWin::createProcess)\t[PROCESS] Create Process: Operation did not complete successfully because the file contains a virus or potentially unwanted software. | exe=[C:\\F1 25\\F1 25\\EAAntiCheat.GameServiceLauncher.exe], args=[], dir=[C:\\F1 25\\F1 25\\] | OS ErrorCode:  0xe1
840:    21\t[2026-11-01T01:57:04.895Z]\tPID: 13588\tTID:  5128\tINFO    \t(eax::services::telemetry::TelemetryManagerV2::processEvent)\tTelemetry Event [prcs.create.erro]
";
    const EXE: &str = "EAAntiCheat.GameServiceLauncher.exe";

    #[test]
    fn the_exit_line_gives_the_code_in_hex_and_names_a_crash() {
        assert_eq!(
            exited_line(4242, Some(0)),
            "F1 25 exited (pid 4242, exit code 0x00000000)"
        );
        assert_eq!(
            exited_line(4242, Some(0xc000_0005)),
            "F1 25 exited (pid 4242, exit code 0xc0000005, access violation)"
        );
        assert_eq!(
            exited_line(4242, Some(0xffff_ffff)),
            "F1 25 exited (pid 4242, exit code 0xffffffff)"
        );
        assert_eq!(
            exited_line(4242, None),
            "F1 25 exited (pid 4242, exit code unreadable)"
        );
    }

    #[test]
    fn a_game_whose_handle_did_not_open_logs_once_and_exits_without_a_code() {
        let (mut exit, line) =
            GameExit::with(7, Err(std::io::Error::other("Access is denied. (os error 5)")));
        assert_eq!(
            line.as_deref(),
            Some(
                "could not open F1 25 (pid 7) to read its exit code (Access is denied. (os error 5)); the session \
                 goes on without it"
            )
        );
        assert_eq!(exit.observe(&[3, 7]), None);
        assert_eq!(exit.code(), None);
        assert_eq!(
            exit.observe(&[3]).as_deref(),
            Some("F1 25 exited (pid 7, exit code unreadable)")
        );
        assert_eq!(exit.observe(&[]), None);
        assert_eq!(exit.code(), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn outside_windows_the_handle_does_not_open_and_says_why() {
        let (_, line) = GameExit::open(std::process::id());
        assert!(
            line.as_deref()
                .is_some_and(|l| l.contains("only Windows reads the exit code")),
            "{line:?}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn reads_the_exit_code_of_a_process_the_session_did_not_wait_for() {
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "exit 3"])
            .spawn()
            .unwrap();
        let pid = child.id();
        let (mut exit, line) = GameExit::open(pid);
        assert_eq!(line, None);
        child.wait().unwrap();
        drop(child);
        assert_eq!(exit.observe(&[pid]), None);
        assert_eq!(
            exit.observe(&[]).as_deref(),
            Some(format!("F1 25 exited (pid {pid}, exit code 0x00000003)").as_str())
        );
        assert_eq!(exit.code(), Some(3));
    }

    #[cfg(windows)]
    #[test]
    fn a_pid_that_is_not_running_does_not_open() {
        let (mut exit, line) = GameExit::open(0xffff_fffc);
        assert!(line.is_some_and(|l| l.contains("os error")));
        assert_eq!(
            exit.observe(&[]).as_deref(),
            Some("F1 25 exited (pid 4294967292, exit code unreadable)")
        );
    }

    #[test]
    fn finds_the_proxy_failing_to_start_the_stub() {
        assert!(proxy_virus_block(PROXY_BLOCKED, EXE, 0));
        let code_only = PROXY_BLOCKED.replace("Operation did not complete successfully because the file contains a virus or potentially unwanted software.", "failed");
        assert!(proxy_virus_block(&code_only, EXE, 0));
    }

    #[test]
    fn ignores_other_programs_other_failures_and_old_lines() {
        assert!(!proxy_virus_block(PROXY_BLOCKED, "EADesktop.exe", 0));
        assert!(!proxy_virus_block(
            "[2026-11-01T01:57:04.895Z] INFO createProcess EAAntiCheat.GameServiceLauncher.exe ok",
            EXE,
            0
        ));
        let after = crate::catalog::epoch("2026-11-01T02:00:00Z").unwrap();
        assert!(!proxy_virus_block(PROXY_BLOCKED, EXE, after));
    }

    const PROXY_MISSING: &str = "\
1255:    17\t[2026-11-13T10:00:00.698Z]\tPID: 14048\tTID: 19396\tERROR   \t(eax::services::process::ProcessWin::createProcess)\t[PROCESS] Create Process: The system cannot find the file specified. | exe=[C:\\Program Files\\EA Games\\F1 25\\EAAntiCheat.GameServiceLauncher.exe], args=[], dir=[C:\\Program Files\\EA Games\\F1 25\\], breakaway=[true], inheritEnv=[false], uac=[false] ut=[false] capture=[false], cwd=[C:\\Program Files\\EA Games\\F1 25] | OS ErrorCode:  0x2
1256:    18\t[2026-11-13T10:00:00.699Z]\tPID: 14048\tTID: 19396\tERROR   \t(eax::apps::ProxyComponent::launchProcess)\tProcess create error.
";
    const PROXY_STARTED: &str = "\
1140:    17\t[2026-11-13T09:51:51.791Z]\tPID: 25288\tTID: 10620\tINFO    \t(eax::services::process::ProcessWin::createProcess)\t[PROCESS] exe=[C:\\Program Files\\EA Games\\F1 25\\EAAntiCheat.GameServiceLauncher.exe], args=[], dir=[C:\\Program Files\\EA Games\\F1 25\\], breakaway=[true], inheritEnv=[false], uac=[false] ut=[false] capture=[false], cwd=[C:\\Program Files\\EA Games\\F1 25] | PID: 1264 |
";

    #[test]
    fn finds_the_proxy_missing_the_stub_after_staging() {
        let staged = crate::catalog::epoch("2026-11-13T09:59:49Z").unwrap();
        assert!(proxy_file_missing(PROXY_MISSING, EXE, staged));
        assert!(!proxy_virus_block(PROXY_MISSING, EXE, 0));
        let code_only = PROXY_MISSING.replace("The system cannot find the file specified.", "failed");
        assert!(proxy_file_missing(&code_only, EXE, staged));
    }

    #[test]
    fn a_missing_file_before_staging_or_a_started_launcher_is_not_a_removal() {
        let later = crate::catalog::epoch("2026-11-13T10:01:00Z").unwrap();
        assert!(!proxy_file_missing(PROXY_MISSING, EXE, later));
        assert!(!proxy_file_missing(PROXY_MISSING, "EADesktop.exe", 0));
        assert!(!proxy_file_missing(PROXY_STARTED, EXE, 0));
        assert!(!proxy_file_missing(PROXY_BLOCKED, EXE, 0));
        let undated = PROXY_MISSING.replace("[2026-11-13T10:00:00.698Z]", "");
        assert!(!proxy_file_missing(&undated, EXE, 0));
    }

    const APP_REFUSED: &str = "\
  520\t[2026-11-13T10:00:06.612Z]\tPID: 100\tTID:  200\tERROR   \t(eax::components::gameLocalServices::ProcessCoordinator::handleMessage)\tExternal Launcher launch error received: masterTitleId[16425845], errorCode[ErrorCreatingProcess]
  525\t[2026-11-13T10:00:06.637Z]\tPID: 100\tTID:  300\tERROR   \t(eax::ui::GamesManagerProxy::sendGameLaunchStatus)\tGame launch error: [9] (LaunchFailed)
";

    const OUR_STUB: &str = r"E:\F1 25\EAAntiCheat.GameServiceLauncher.exe";

    const NATIVE_REFUSED: &str = "\
  373\t[2026-11-13T10:00:06.611Z]\tPID: 100\tTID:  200\tERROR   \t(eax::services::process::ProcessWin::createProcess)\t[PROCESS] Create Process: No se pudo completar la operaci\u{f3}n. | exe=[E:\\F1 25\\EAAntiCheat.GameServiceLauncher.exe], args=[], dir=[E:\\F1 25] | OS ErrorCode:  0xe1
  378\t[2026-11-13T10:00:06.619Z]\tPID: 100\tTID:  300\tERROR   \t(eax::ui::GamesManagerProxy::sendGameLaunchStatus)\tGame launch error: [9] (LaunchFailed)
";

    const NATIVE_STARTED: &str = "\
  460\t[2026-11-13T10:00:06.006Z]\tPID: 100\tTID:  200\tINFO    \t(eax::services::process::ProcessWin::createProcess)\t[PROCESS] exe=[E:\\F1 25\\EAAntiCheat.GameServiceLauncher.exe], args=[], dir=[E:\\F1 25] | PID: 300 | 
";

    fn refused(log: &str, titles: &[&str], since: i64) -> Option<Refused> {
        let titles: Vec<String> = titles.iter().map(|t| (*t).to_owned()).collect();
        start_refused(log, &titles, Path::new(OUR_STUB), since)
    }

    #[test]
    fn finds_the_ea_app_refused_the_start_after_the_link() {
        let titles = ["16425845", "16425845_oa"];
        let link = crate::catalog::epoch("2026-11-13T09:59:55Z").unwrap();
        let at = crate::catalog::epoch("2026-11-13T10:00:06Z").unwrap();
        assert_eq!(
            refused(APP_REFUSED, &titles, link),
            Some(Refused { at, code: None })
        );
        assert_eq!(refused(APP_REFUSED, &titles, at + 1), None);
        assert_eq!(refused(APP_REFUSED, &["1642584"], link), None);
        assert_eq!(refused(APP_REFUSED, &[], link), None);
        assert_eq!(refused("", &titles, link), None);
        let other = APP_REFUSED.replace("ErrorCreatingProcess", "ErrorOther");
        assert_eq!(refused(&other, &titles, link), None);
    }

    #[test]
    fn waits_for_the_hang_entry_of_a_game_that_just_ended_not_responding() {
        let ended = crate::catalog::epoch("2026-12-27T05:33:19Z").unwrap() as f64;
        let entry = |at: &str, what: &str| {
            format!(
                "Event[0]\n  Log Name: Application\n  Source: {what}\n  Date: {at}.4140000Z\n  Description: \nF1_25.exe\n"
            )
        };
        let secs = |report: &str, after: f64| hang_wait(report, ended, ended + after).map(|d| d.as_secs());
        assert_eq!(secs("no Application log entries", 22.0), Some(38));
        assert_eq!(secs("no Application log entries", 61.0), None, "it had its time");
        assert_eq!(
            secs(&entry("2026-12-27T05:33:25", "Application Hang"), 22.0),
            None
        );
        assert_eq!(
            secs(&entry("2026-12-27T04:10:00", "Application Hang"), 22.0),
            Some(38),
            "an earlier game's hang"
        );
        assert_eq!(
            secs(&entry("2026-12-27T05:33:25", "Application Error"), 22.0),
            Some(38)
        );
    }

    #[test]
    fn finds_the_ea_app_failing_to_create_its_own_start_of_the_launch_file() {
        let link = crate::catalog::epoch("2026-11-13T09:59:55Z").unwrap();
        let at = crate::catalog::epoch("2026-11-13T10:00:06Z").unwrap();
        assert_eq!(
            refused(NATIVE_REFUSED, &[], link),
            Some(Refused { at, code: Some(225) })
        );
        assert_eq!(refused(NATIVE_REFUSED, &[], at + 1), None);
        assert_eq!(refused(NATIVE_STARTED, &["16425845"], link), None);
        let other_game = NATIVE_REFUSED.replace(r"E:\F1 25", r"E:\Another Game");
        assert_eq!(refused(&other_game, &["16425845"], link), None);
        let other_program = NATIVE_REFUSED.replace("GameServiceLauncher", "GameService");
        assert_eq!(refused(&other_program, &["16425845"], link), None);
    }

    #[test]
    fn splits_events() {
        assert_eq!(events(SAMPLE).len(), 3);
        assert!(events(SAMPLE)[1].contains("Chrome"));
    }

    #[test]
    fn keeps_only_relevant_events() {
        let kept = relevant_events(SAMPLE, 10);
        assert_eq!(kept.len(), 2);
        assert!(kept[0].contains("F1_25.exe"));
        assert!(kept[1].contains("EADesktop.exe"));
        assert!(!is_relevant(
            "Source: Application Error\nFaulting application name: chrome.exe"
        ));
    }

    #[test]
    fn keeps_overcooked_2_crashes() {
        assert!(is_relevant(MANAGER_CRASH));
        assert!(is_relevant(OVERCOOKED_2_CRASH));
        assert_eq!(relevant_events(OVERCOOKED_2_CRASH, 10).len(), 1);
        assert!(events_report(OVERCOOKED_2_CRASH).starts_with("1 Application log entries"));
    }

    #[test]
    fn takes_only_crashes_of_steam_itself() {
        let crash = |line: &str| format!("Source: Application Error\nDescription:\n{line}\n");
        assert!(is_steam_crash(&crash(
            "Faulting application name: steam.exe, version: 1.0"
        )));
        assert!(is_steam_crash(&crash(
            "Nom de l\u{2019}application d\u{e9}faillante Steam.exe, version : 1.0"
        )));
        assert!(is_steam_crash(&crash(
            "\u{540d}\u{79f0}\u{ff1a}steam.exe\u{ff0c}\u{7248}\u{672c}"
        )));
        assert!(is_steam_crash(
            "Source: Windows Error Reporting\nFault bucket 1, type 4\nP1: steamwebhelper.exe\n"
        ));
        assert!(is_steam_crash(
            "Source: Application Hang\nThe program steam.exe version 1.0 stopped\n"
        ));
        assert!(!is_steam_crash(&crash(
            "Faulting application name: mysteam.exe, version: 1.0"
        )));
        assert!(!is_steam_crash(&crash(
            "Faulting application name: other.exe, version: 1.0\nParent: steam.exe"
        )));
        assert!(!is_steam_crash(&crash(r"Path: C:\Steam\steam.exe")));
        assert!(!is_steam_crash(
            "Source: Steam Client Service\nsteam.exe was updated"
        ));
    }

    #[test]
    fn many_steam_crashes_do_not_push_out_a_game_crash() {
        let mut text = String::new();
        for n in 0..50 {
            text.push_str(&format!(
                "Event[{n}]:\n  Source: Application Error\n  Description:\nFaulting application name: steamwebhelper.exe, version: {n}\n\n"
            ));
        }
        text.push_str(SAMPLE);
        let kept = relevant_events(&text, EVENTS_KEPT);
        assert_eq!(kept.len(), STEAM_EVENTS_KEPT + 2);
        assert!(kept[0].contains("version: 0"));
        assert!(kept[STEAM_EVENTS_KEPT].contains("F1_25.exe"));
        assert_eq!(relevant_events(&text, 1).len(), STEAM_EVENTS_KEPT + 1);
    }

    #[test]
    fn keeps_the_newest_events_when_there_are_too_many() {
        let kept = relevant_events(SAMPLE, 1);
        assert_eq!(kept.len(), 1);
        assert!(kept[0].contains("F1_25.exe"));
    }

    const LAUNCHER_CRASH: &str = "\
Event[0]:
  Log Name: Application
  Source: Application Error
  Date: 2026-12-21T16:22:05.0000000Z
  Event ID: 1000
  Level: Error
  User: S-1-5-21-1111111111-222222222-333333333-1001
  User Name: DESKTOP-ABC1234\\Jane Doe
  Computer: DESKTOP-ABC1234
  Description:
Faulting application name: swofty-launcher.exe, version: 1.13.3.0
Exception code: 0xc0000409
Faulting application path: C:\\Users\\Jane Doe\\AppData\\Local\\Swofty\\swofty-launcher.exe
Faulting module path: \\\\?\\c:\\users\\JANEDO~1\\AppData\\Local\\Temp\\x.dll
Attached files: \\\\DESKTOP-ABC1234\\share D:/Users/Jane Doe
";

    #[test]
    fn the_report_names_no_user_account_or_computer() {
        let report = events_report(LAUNCHER_CRASH);
        for private in ["Jane", "JANEDO", "DESKTOP-ABC1234", "S-1-5-21"] {
            assert!(!report.contains(private), "{private}: {report}");
        }
        assert!(report.contains(r"C:\Users\[user]\AppData\Local\Swofty\swofty-launcher.exe"));
        assert!(report.contains("Exception code: 0xc0000409"));
    }

    #[test]
    fn translated_labels_let_no_sid_account_or_computer_name_through() {
        let event = "\
  Benutzer: S-1-5-21-1111111111-222222222-333333333-1001
  Benutzername: desktop-abc1234\\jane
  Computername: DESKTOP-ABC1234
  Azure: S-1-12-1-4444444444-55555-66666-77777.
  Modul: janet.dll";
        assert_eq!(
            scrub_events_for(event, "Jane", "DESKTOP-ABC1234"),
            "\
  Benutzer: [sid]
  Benutzername: [computer]\\[user]
  Computername: [computer]
  Azure: [sid].
  Modul: janet.dll"
        );
    }

    #[test]
    fn reports_when_nothing_matches() {
        assert!(events_report("Event[0]:\n Source: Chrome\n").starts_with("no Application log entries"));
        let hang =
            "Event[0]:\n  Source: Application Hang\n  Description:\nThe program swofty-launcher.exe stopped";
        assert!(is_relevant(hang));
        assert!(events_report(SAMPLE).starts_with("2 Application log entries"));
    }

    #[test]
    fn builds_the_time_query() {
        assert_eq!(
            event_query(86_400_000),
            "*[System[TimeCreated[timediff(@SystemTime) <= 86400000]]]"
        );
    }

    #[test]
    fn describes_elevation() {
        assert_eq!(
            elevation_line(Some(false), Some(Some(true))),
            "launcher is not elevated; EA app (EADesktop.exe) is elevated (administrator)"
        );
        assert!(elevation_line(Some(true), None).ends_with("is not running"));
        assert!(elevation_line(None, Some(None)).contains("unknown"));
    }

    #[test]
    fn formats_exit_codes() {
        assert_eq!(exit_text(Some(3)), "exit code 3 (0x00000003)");
        assert_eq!(exit_text(None), "exit code unreadable");
    }

    #[test]
    fn tracks_processes_that_come_and_go() {
        let t0 = Instant::now();
        let before = [("F1_25.exe".to_owned(), 7)];
        let mut t = Tracker::new(t0, &before);
        assert!(t.observe(&before, t0).is_empty());
        let eac = [
            before[0].clone(),
            ("EAAntiCheat.GameServiceLauncher.exe".to_owned(), 9),
        ];
        let at = t0 + Duration::from_secs(4);
        let lines = t.observe(&eac, at);
        assert_eq!(
            lines,
            ["EAAntiCheat.GameServiceLauncher.exe (pid 9) appeared 4 s after the launch link"]
        );
        assert!(t.observe(&eac, at).is_empty());
        let lines = t.observe(&before, t0 + Duration::from_secs(6));
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("exited after 2 s") && lines[0].ends_with("it exited right away"));
        let summary = t.summary(Duration::from_secs(300));
        assert!(summary.starts_with("no game after 300 s of the launch link; saw: "));
        assert!(summary.contains("pid 9"));
    }

    #[test]
    fn summary_says_when_nothing_appeared() {
        let t = Tracker::new(Instant::now(), &[]);
        assert_eq!(
            t.summary(Duration::from_secs(5)),
            "no game after 5 s of the launch link; no F1_25.exe or EAAntiCheat process appeared"
        );
    }

    #[test]
    fn picks_newest_logs_across_folders() {
        let root = std::env::temp_dir().join(format!("swofty-ealogs-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("old.log"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(b.join("new.log"), "x").unwrap();
        std::fs::write(b.join("skip.dll"), "x").unwrap();
        let found = newest_logs(&[a, b], 1);
        assert_eq!(found.len(), 1);
        assert!(found[0].ends_with("new.log"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn names_duplicate_logs_apart() {
        let mut taken = Vec::new();
        assert_eq!(
            log_entry_name(Path::new("/a/EADesktop.log"), &mut taken),
            "EADesktop.log"
        );
        assert_eq!(
            log_entry_name(Path::new("/b/EADesktop.log"), &mut taken),
            "2-EADesktop.log"
        );
    }
}
