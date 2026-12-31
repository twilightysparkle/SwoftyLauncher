//! The computer: the OS, the CPU and memory, and the graphics lines the loader logs.

use std::path::PathBuf;

use super::OVERLAY_READ;
use super::files::{read_ends, read_head, read_tail};
use crate::platform::registry::{self, Ask};

pub(super) const SYSTEM_LINES: usize = 24;

pub(super) const SYSTEM_TAIL: u64 = 256 << 10;

const SMOOTH_TAIL: u64 = 8 << 20;

/// Each log's [`perf::smoothness`](super::perf::smoothness) lines, from the end of the log.
pub(super) fn smoothness_lines(logs: &[(String, PathBuf)]) -> Vec<String> {
    let mut out = Vec::new();
    for (label, log) in logs {
        let Ok((tail, _)) = read_tail(log, SMOOTH_TAIL) else {
            continue;
        };
        out.push(label.clone());
        out.extend(super::perf::smoothness(&String::from_utf8_lossy(&tail)));
    }
    if out.is_empty() {
        out.push("  No loader log was found".to_owned());
    }
    out
}

const STUCK_TAIL: u64 = 16 << 20;
const STUCK_LINES: usize = 10;
const START_TAIL: u64 = 1 << 20;

/// The core's lines for add-on writes the disk did not finish in time, under the log each came from. Empty when no log
/// has one.
pub(super) fn stuck_write_lines(logs: &[(String, PathBuf)]) -> Vec<String> {
    let mut out = Vec::new();
    for (label, log) in logs {
        let Ok((tail, _)) = read_tail(log, STUCK_TAIL) else {
            continue;
        };
        let text = String::from_utf8_lossy(&tail);
        let found: Vec<_> = text
            .lines()
            .filter(|l| l.contains("[write] ") && l.contains(" is still not done after "))
            .collect();
        if found.is_empty() {
            continue;
        }
        out.push(format!("{label}: {} stalled write(s)", found.len()));
        out.extend(
            found
                .iter()
                .take(STUCK_LINES)
                .map(|l| format!("  {}", l.trim_end())),
        );
    }
    out
}

/// One "Game start" line for each log that has the core's numbers about its start.
pub(super) fn game_start_lines(logs: &[(String, PathBuf)]) -> Vec<String> {
    let mut out = Vec::new();
    for (label, log) in logs {
        // A start's lines are at the start of a log.
        let Ok(text) = read_ends(log, STUCK_TAIL, START_TAIL) else {
            continue;
        };
        if let Some(line) = game_start(&String::from_utf8_lossy(&text)) {
            out.push(format!("Game start, {label}: {line}"));
        }
    }
    out
}

/// The words between `before` and `after` in `line`.
fn between<'a>(line: &'a str, before: &str, after: &str) -> Option<&'a str> {
    let rest = &line[line.find(before)? + before.len()..];
    Some(&rest[..rest.find(after)?])
}

/// A number of a log line. Only a number goes into the summary: an add-on can write a line that looks like the
/// core's.
fn number(text: Option<&str>) -> Option<f64> {
    text?.parse().ok().filter(|n: &f64| n.is_finite())
}

fn count(text: Option<&str>) -> Option<u64> {
    text?.parse().ok()
}

/// The logo step's time, the wait for the first graphics device with the core's own part of it, where the team logo
/// records came from and the longest the window did not answer. `None` for a log with none of the first three.
fn game_start(log: &str) -> Option<String> {
    let (mut logos, mut device, mut records) = (None, None, None);
    let mut silent: Option<f64> = None;
    let mut window = None;
    for line in log.lines() {
        if let Some(ms) = between(line, "[perf] step ", " ms: logo total") {
            logos = ms.parse::<f64>().ok();
        } else if let Some(rest) = line
            .split_once("[start] the first graphics device came ")
            .map(|x| x.1)
        {
            device =
                number(between(rest, "", " s after")).zip(number(between(rest, "own wait for it ", " s")));
        } else if let Some(rest) = line.split_once("[apply] team.logo: ").map(|x| x.1)
            && let Some(data) = count(between(rest, "", " team logo record(s) from data files, "))
            && let Some(code) = count(between(rest, "from data files, ", " from code"))
        {
            records = Some((data, code));
        } else if let Some(from) = between(
            line,
            "[start] the game window watch has a window from ",
            " s after",
        ) {
            window = number(Some(from)).or(window);
        } else if line.contains("[start] the game window ")
            && let Some(seconds) = ["silent for about ", "answers again after ", "still silent after "]
                .iter()
                .find_map(|said| number(between(line, said, " s")))
        {
            silent = Some(silent.map_or(seconds, |s| s.max(seconds)));
        }
    }
    if logos.is_none() && device.is_none() && records.is_none() {
        return None;
    }
    let logos = logos.map_or("not logged".to_owned(), |ms| format!("{:.1} s", ms / 1000.0));
    let records = records.map_or(String::new(), |(data, code)| {
        format!(" (records: {data} from data files, {code} from code)")
    });
    let device = device.map_or("not logged".to_owned(), |(after, ours)| {
        format!("{after:.1} s after the database edits (the core's own wait {ours:.1} s)")
    });
    // Before there is a window nothing can be seen not to answer, so no silence logged is not "answered all along".
    // A log from before 1.13.94 has no window line, though it can have silences.
    let answer = match (window, silent) {
        (None, None) => "not known (no window logged)".to_owned(),
        (None, Some(s)) => format!("{s:.1} s (window not logged)"),
        (Some(from), None) => {
            format!("none of 5 s or more logged (no window for the first {from:.1} s)")
        }
        (Some(from), Some(s)) => format!("{s:.1} s (no window for the first {from:.1} s)"),
    };
    Some(format!(
        "team logos {logos}{records}, first graphics device {device}, longest without an answer {answer}"
    ))
}

/// The `[system]` lines core logs at boot (each GPU's name, driver and VRAM, RAM and commit), and the
/// newest per-minute memory line from the end of the log.
pub(super) fn system_excerpt(head: &str, tail: &str, cap: usize) -> Vec<String> {
    let mut out: Vec<String> = head
        .lines()
        .filter(|l| l.contains("[system] "))
        .take(cap)
        .map(|l| format!("  {}", l.trim_end()))
        .collect();
    if let Some(last) = tail
        .lines()
        .rev()
        .find(|l| l.contains("[perf] ") && l.contains(" memory: "))
    {
        out.push(format!("  newest minute: {}", last.trim_end()));
    }
    out
}

pub(super) fn system_lines(logs: &[(String, PathBuf)]) -> Vec<String> {
    let mut out = Vec::new();
    for (label, log) in logs {
        let (Ok(head), Ok((tail, _))) = (read_head(log, OVERLAY_READ), read_tail(log, SYSTEM_TAIL)) else {
            continue;
        };
        let lines = system_excerpt(
            &String::from_utf8_lossy(&head),
            &String::from_utf8_lossy(&tail),
            SYSTEM_LINES,
        );
        out.push(label.clone());
        if lines.is_empty() {
            out.push(
                "  no [system] lines (a core older than this launcher, or the game never booted)".to_owned(),
            );
        }
        out.extend(lines);
    }
    if out.is_empty() {
        out.push("  No loader log was found".to_owned());
    }
    out
}

pub fn os_description() -> String {
    if cfg!(windows) {
        return windows_version();
    }
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let field = |k: &str| {
        release
            .lines()
            .find_map(|l| l.strip_prefix(k)?.strip_prefix('='))
            .map(|v| v.trim().trim_matches('"').to_owned())
            .filter(|v| !v.is_empty())
    };
    let distro = field("PRETTY_NAME")
        .or_else(|| field("NAME"))
        .unwrap_or_else(|| std::env::consts::OS.to_owned());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|k| k.trim().to_owned())
        .unwrap_or_default();
    let flatpak = std::path::Path::new("/.flatpak-info").exists();
    let mut s = format!("Linux · {distro}");
    if !kernel.is_empty() {
        s.push_str(&format!(" (kernel {kernel})"));
    }
    if flatpak {
        s.push_str(" · Flatpak");
    }
    s
}

pub(super) fn windows_version() -> String {
    let ver = crate::platform::run_as_admin::windows_tool("cmd", &["/C", "ver"]).unwrap_or_default();
    let number = ver
        .split_once("Version ")
        .map(|(_, v)| v.trim().trim_end_matches(']').trim().to_owned())
        .unwrap_or_default();
    let build: u32 = number.split('.').nth(2).and_then(|b| b.parse().ok()).unwrap_or(0);
    let display = registry::read(
        r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        Ask::default(),
    )
    .and_then(|k| k.text("DisplayVersion"))
    .map(|v| v.trim().to_owned())
    .filter(|v| !v.is_empty());
    let name = if build >= 22_000 {
        "Windows 11"
    } else {
        "Windows 10"
    };
    match (number.is_empty(), display) {
        (true, _) => "Windows".into(),
        (false, Some(d)) => format!("{name} {d} ({number})"),
        (false, None) => format!("{name} ({number})"),
    }
}

pub(super) fn hardware() -> String {
    let threads = std::thread::available_parallelism().map_or(0, |n| n.get());
    let cpu = if cfg!(windows) {
        std::env::var("PROCESSOR_IDENTIFIER").ok()
    } else {
        std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|c| {
            c.lines().find_map(|l| {
                l.strip_prefix("model name")?
                    .split_once(':')
                    .map(|(_, v)| v.trim().to_owned())
            })
        })
    }
    .unwrap_or_else(|| "unknown CPU".into());
    let memory = windows_memory()
        .map(|(ram, commit)| memory_text(ram, Some(commit)))
        .or_else(|| {
            let kb: u64 = std::fs::read_to_string("/proc/meminfo")
                .ok()?
                .lines()
                .find_map(|l| l.strip_prefix("MemTotal:"))?
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse()
                .ok()?;
            Some(memory_text(kb * 1024, None))
        });
    format!("{cpu} ({threads} threads){}", memory.unwrap_or_default())
}

/// `ram` and Windows' commit limit (`commit`, RAM plus the page file), in bytes.
pub(super) fn memory_text(ram: u64, commit: Option<u64>) -> String {
    let gb = |b: u64| format!("{:.0} GB", b as f64 / 1024. / 1024. / 1024.);
    match commit {
        Some(c) => format!(
            ", {} memory, {} page file ({} commit limit)",
            gb(ram),
            gb(c.saturating_sub(ram)),
            gb(c)
        ),
        None => format!(", {} memory", gb(ram)),
    }
}

/// The PC's RAM and commit limit in bytes.
#[cfg(windows)]
pub(super) fn windows_memory() -> Option<(u64, u64)> {
    crate::diagnostics::live_memory::status().map(|s| (s.total_phys, s.total_page_file))
}

#[cfg(not(windows))]
pub(super) fn windows_memory() -> Option<(u64, u64)> {
    None
}
