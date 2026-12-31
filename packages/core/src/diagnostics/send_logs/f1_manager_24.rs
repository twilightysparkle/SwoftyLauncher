//! F1 Manager 2024 in a bundle: under `f1_manager_24/`, its addons, the record of the addon files Play keeps, the
//! newest sessions, the game's newest crash report (the shipping game writes no log file; a crash leaves a folder in
//! `Saved/Crashes/`), any Unreal logs there are, Swofty Std native's logs, UE4SS's mod list and log when it is
//! installed, and the summary's F1 Manager 2024 line and section, read from them.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::SESSIONS;
use super::collect::{Collector, files_under, newest_in};
use super::files::{ROOM_LINES, file_name, read_ends};
use super::overcooked_2::{copy_text, started};
use super::redact::redact_json;
use crate::games::Found;
use crate::games::f1_manager_24::multiplayer::launch;
use crate::games::f1_manager_24::{self as game, addons, applied, play};
use crate::store::Store;

/// The folder of the bundle that holds what it sends for F1 Manager 2024.
pub(super) const DIR: &str = "f1_manager_24";
/// An Unreal log too big to send whole keeps this much of its start (the engine, the GPU and the paks it mounted)
/// and the rest of [`UE_LOG_CAP`] from its end.
pub(super) const UE_LOG_HEAD: u64 = 64 << 10;
pub(super) const UE_LOG_CAP: u64 = 2 << 20;
/// How many of the game's Unreal logs are sent, the newest first: the game renames the last one to
/// `F1Manager24-backup-<time>.log` when it starts, so the second is the session before.
const UE_LOGS: usize = 2;
/// The live session logs written to this recently are sent as well as the newest [`LIVE_LOGS`], the newest first, for as
/// long as all of them together, before compression, stay within [`LIVE_TOTAL`].
const LIVE_RECENT: Duration = Duration::from_secs(24 * 60 * 60);
const LIVE_TOTAL: u64 = 8 << 20;
/// A Swofty Std native log is cut to this.
const NATIVE_LOG_CAP: u64 = 1 << 20;
/// The folder of the multiplayer module's state, in the data folder, that keeps the uploads the host refused.
const REJECTED: &str = "mp/rejected";
/// The multiplayer module's live session logs, one JSON line per message, call and event of each live session.
const LIVE: &str = "mp/live";
/// How many live session logs are sent, the newest first, and how much of each: its start and the rest from its end.
const LIVE_LOGS: usize = 2;
const LIVE_CAP: u64 = 1 << 20;
/// How much of each of them is sent when the bundle has room left once everything else is in: their text compresses to
/// about a twentieth.
const LIVE_LONG: u64 = 5 << 20;
const LIVE_HEAD: u64 = 64 << 10;
const LAUNCH_TRACE_CAP: u64 = 256 << 10;
/// How many of the refused uploads' notes are sent, and how much of each.
const REJECTED_NOTES: usize = 5;
const REJECTED_CAP: u64 = 16 << 10;
/// A text file of the newest crash report is cut to this.
const CRASH_CAP: u64 = 256 << 10;
/// The newest crash report's minidump is sent when it is smaller than this, and left out otherwise.
const DUMP_CAP: u64 = 2 << 20;
/// The endings of the files of a crash report folder that are sent as text.
const CRASH_TEXT: [&str; 3] = [".runtime-xml", ".log", ".txt"];
/// The file of a crash report with the engine's own account of the crash.
const CRASH_CONTEXT: &str = "CrashContext.runtime-xml";
const UE4SS_LOG_CAP: u64 = 512 << 10;
const UE4SS_MODS_CAP: u64 = 16 << 10;
/// How much of the end of the newest Unreal log the summary reads.
const LOG_READ: u64 = 4 << 20;
const ERROR_LINES: usize = 40;
/// The words that mark an Unreal log line as a problem.
const ERROR_WORDS: [&str; 4] = [
    ": Error: ",
    ": Fatal error",
    "Assertion failed",
    "Unhandled Exception",
];

/// The newest `n` F1 Manager 2024 session folders of the data folder `root`, newest first.
pub fn newest_sessions(root: &Path, n: usize) -> Vec<PathBuf> {
    newest_in(&addons::Store::new(root).sessions_dir(), n)
}

/// The F1 Manager 2024 copy Play uses.
pub fn f1_manager_24_copy(store: &Store) -> Option<Found> {
    game::DEF.play_copy(&store.config())
}

/// What the data folder keeps for F1 Manager 2024, and the copy Play uses.
pub(super) struct F1Manager24 {
    store: addons::Store,
    sessions: Vec<PathBuf>,
    copy: Option<Found>,
}

impl F1Manager24 {
    pub(super) fn new(root: &Path, copy: Option<&Found>) -> Self {
        Self {
            store: addons::Store::new(root),
            sessions: newest_sessions(root, SESSIONS),
            copy: copy.cloned(),
        }
    }

    /// Whether the launcher kept anything for F1 Manager 2024: a session, or its folder in the data folder.
    pub(super) fn used(&self) -> bool {
        !self.sessions.is_empty() || self.store.dir.is_dir()
    }

    /// Whether the newest F1 Manager 2024 session started after the newest F1 25 session in `f1`, newest first.
    /// Both are named after their start time in UTC.
    pub(super) fn played_last(&self, f1: &[PathBuf]) -> bool {
        match (self.sessions.first(), f1.first()) {
            (Some(f1m), Some(f1)) => file_name(f1m) > file_name(f1),
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    /// The copy Play uses, else the one the launcher last placed files in.
    fn game_dir(&self) -> Option<PathBuf> {
        self.copy
            .as_ref()
            .map(|c| c.dir.clone())
            .or_else(|| applied::Applied::read(&self.store).map(|a| a.game_dir))
    }

    fn saved_dir(&self) -> Option<PathBuf> {
        self.game_dir().and_then(|d| game::saved_dir(&d))
    }

    /// UE4SS in the copy, when it is installed ([`game::conflicts::ue4ss`]). Its Lua mods can change the same game
    /// objects Swofty Std native and the season addons work on.
    fn ue4ss(&self) -> Option<game::conflicts::Ue4ss> {
        self.game_dir().and_then(|d| game::conflicts::ue4ss(&d))
    }

    /// The game's Unreal logs, the newest first.
    fn ue_logs(&self) -> Vec<PathBuf> {
        let Some(dir) = self.saved_dir().map(|d| d.join("Logs")) else {
            return Vec::new();
        };
        let mut logs: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "log"))
            .map(|p| (modified(&p), p))
            .collect();
        logs.sort_by(|a, b| b.cmp(a));
        logs.into_iter().take(UE_LOGS).map(|(_, p)| p).collect()
    }

    /// The multiplayer module's live session logs, the newest first.
    fn live_logs(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = std::fs::read_dir(self.store.dir.join(LIVE))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "jsonl"))
            .collect();
        out.sort_by_key(|p| std::cmp::Reverse(modified(p)));
        out
    }

    /// The logs of Swofty Std native in the game's `Saved/Swofty/`: the loader's, and the core's for starts the
    /// launcher didn't make, with the car look guard's marker (its strikes and whether a look was applied last).
    fn native_logs(&self) -> Vec<PathBuf> {
        let Some(dir) = self.saved_dir().map(|d| d.join("Swofty")) else {
            return Vec::new();
        };
        let mut logs: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && (p.extension().is_some_and(|x| x == "log")
                        || p.file_name().is_some_and(|n| n == "looks-guard.json"))
            })
            .collect();
        logs.sort();
        logs
    }

    /// The game's crash report folders, the newest first.
    fn crashes(&self) -> Vec<PathBuf> {
        let Some(dir) = self.saved_dir().map(|d| d.join("Crashes")) else {
            return Vec::new();
        };
        let mut crashes: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .map(|p| (modified(&p), p))
            .collect();
        crashes.sort_by(|a, b| b.cmp(a));
        crashes.into_iter().map(|(_, p)| p).collect()
    }

    fn newest_crash(&self) -> Option<PathBuf> {
        self.crashes().into_iter().next()
    }

    /// The header's F1 Manager 2024 line: where the copy Play uses is, and when the newest session started.
    pub(super) fn line(&self) -> String {
        let played = match self.sessions.first() {
            Some(dir) => format!("newest session {}", started(dir)),
            None => "never started from the launcher".to_owned(),
        };
        format!("{}, {played}", copy_text(self.copy.as_ref()))
    }

    /// `f1_manager_24/addons.json`: the addons installed, the ones on in load order and each one's options.
    fn addons_json(&self) -> Value {
        let (installed, unreadable) = self.store.read();
        let enabled = self.store.enabled();
        let mut out = json!({
            "enabled": enabled,
            "installed": installed
                .iter()
                .map(|a| json!({
                    "id": a.manifest.id,
                    "name": a.manifest.name,
                    "version": a.manifest.version.to_string(),
                    "author": a.manifest.author,
                    "enabled": a.enabled,
                    "kinds": a.manifest.kinds().0.iter().map(|k| k.name()).collect::<Vec<_>>(),
                    "missing": a.manifest.missing(&a.dir),
                    "options": addons::options(&self.store, a),
                }))
                .collect::<Vec<_>>(),
        });
        if !unreadable.is_empty() {
            out["unreadable"] = unreadable
                .iter()
                .map(|u| json!({ "id": u.id, "reason": u.reason }))
                .collect();
        }
        redact_json(&mut out);
        out
    }

    /// The summary's F1 Manager 2024 section, one line each.
    pub(super) fn section(&self) -> Vec<String> {
        let mut out = Vec::new();
        let at = |out: &mut Vec<String>, k: &str, v: &str| out.push(format!("  {k:16} {v}"));
        at(&mut out, "Copy Play uses", &copy_text(self.copy.as_ref()));
        match self.sessions.first() {
            Some(newest) => {
                at(
                    &mut out,
                    "Sessions",
                    &format!(
                        "{} kept, newest {}: started {}",
                        self.sessions.len(),
                        file_name(newest),
                        started(newest)
                    ),
                );
                match crate::read_json::<play::Session>(&newest.join(play::SESSION_FILE)) {
                    Ok(s) => {
                        at(&mut out, "Launcher", &format!("{} (session.json)", s.launcher));
                        at(
                            &mut out,
                            "Game folder",
                            &format!("{} (session.json)", s.game_dir.display()),
                        );
                        at(&mut out, "Addons on", &listed(&s.addons));
                    }
                    Err(e) => at(&mut out, "session.json", &format!("could not be read: {e}")),
                }
            }
            None => at(&mut out, "Sessions", "none: never started from the launcher"),
        }
        if let Some(newest) = self.sessions.first() {
            let silent =
                game::modules::copy_notice_in(newest).or_else(|| game::native::core_not_started_in(newest));
            let layer = match (
                newest.join("native.log").is_file(),
                game::native::looks_paused(newest),
            ) {
                (_, Some(paused)) => paused,
                (true, None) if silent.is_some() => silent.unwrap_or_default(),
                (true, None) => "loaded (native.log)".to_owned(),
                (false, None) => {
                    "no native.log in the newest session (see native/win64-listing.txt, modules.log)"
                        .to_owned()
                }
            };
            at(&mut out, "Native layer", &layer);
        }
        if let Some(file) = self.game_dir().and_then(|d| game::steam_file::check(&d)) {
            at(&mut out, "Steam API file", &steam_file_line(&file));
        }
        let found = self
            .game_dir()
            .map(|d| game::conflicts::find(&d))
            .unwrap_or_default();
        if !found.is_empty() {
            at(&mut out, "Conflicting mod", &game::conflicts::line(&found));
        }
        if let Some(found) = self.ue4ss() {
            at(&mut out, "UE4SS", &ue4ss_line(&found));
        }
        let kept = match applied::Applied::read(&self.store) {
            Some(a) if a.files.is_empty() => "none: restored, or nothing to place (applied.json)".to_owned(),
            Some(a) => {
                let names: Vec<String> = a.files.iter().map(|f| f.name.clone()).collect();
                format!(
                    "{} in {} (applied.json): {}",
                    a.files.len(),
                    kept_in(&a),
                    names.join(", ")
                )
            }
            None => "none: Play never placed anything (no applied.json)".to_owned(),
        };
        at(&mut out, "Files kept", &kept);
        if self.store.dir.join(applied::APPLYING_FILE).is_file() {
            at(
                &mut out,
                "Cut short",
                "applying.json is there: the next Play, addon change or restore finishes or undoes it",
            );
        }
        if let Some(dir) = self.game_dir() {
            let copies = game::old_copies::find(&self.store, &dir);
            if !copies.is_empty() {
                at(&mut out, "Likely cause", &old_copies_line(copies.len()));
            }
            let ours = applied::Applied::read(&self.store);
            at(
                &mut out,
                "Player's paks",
                &listed(&applied::players_paks(&dir, ours.as_ref())),
            );
            let (rivals, _) = game::build::hook::rivals(&dir);
            if !rivals.is_empty() {
                at(&mut out, "Over Std's files", &over_std_files(&rivals));
            }
        }
        self.store_lines(&mut out);
        let logs = self.ue_logs();
        match logs.first() {
            Some(log) => {
                at(
                    &mut out,
                    "Unreal log",
                    &format!("{} ({DIR}/logs/)", file_name(log)),
                );
                let text = read_ends(log, 0, LOG_READ)
                    .map(|d| String::from_utf8_lossy(&d).into_owned())
                    .unwrap_or_default();
                let errors: Vec<&str> = text
                    .lines()
                    .filter(|l| ERROR_WORDS.iter().any(|w| l.contains(w)))
                    .map(str::trim_end)
                    .collect();
                match errors.is_empty() {
                    true => out.push("  Unreal log errors: none".to_owned()),
                    false => {
                        out.push(format!("  Unreal log errors ({})", errors.len()));
                        let skip = errors.len().saturating_sub(ERROR_LINES);
                        if skip > 0 {
                            out.push(format!("    [{skip} earlier line(s) left out here]"));
                        }
                        out.extend(errors[skip..].iter().map(|l| format!("    {l}")));
                    }
                }
            }
            None => at(
                &mut out,
                "Unreal log",
                "none: the shipping game writes no log file (a crash leaves a report in Saved/Crashes)",
            ),
        }
        let crashes = self.crashes();
        match crashes.first() {
            Some(crash) => {
                let when = modified(crash)
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_or_else(|_| "?".to_owned(), |d| crate::catalog::iso(d.as_secs() as i64));
                at(
                    &mut out,
                    "Newest crash",
                    &format!(
                        "{} at {when}, {} report(s) in Saved/Crashes ({DIR}/crash/)",
                        file_name(crash),
                        crashes.len()
                    ),
                );
                if let Some(message) = crash_message(&crash.join(CRASH_CONTEXT)) {
                    at(&mut out, "Crash message", &message);
                }
            }
            None => at(&mut out, "Crashes", "none in Saved/Crashes"),
        }
        out
    }

    /// The addons installed now.
    fn store_lines(&self, out: &mut Vec<String>) {
        let (installed, unreadable) = self.store.read();
        let on: Vec<String> = self
            .store
            .enabled()
            .iter()
            .map(|id| match installed.iter().find(|a| &a.manifest.id == id) {
                Some(a) => format!("{} {} ({})", a.manifest.name, a.manifest.version, a.manifest.id),
                None => format!("{id} (not installed)"),
            })
            .collect();
        out.push(format!(
            "  {:16} {} addon(s), {} on (enabled.json){}",
            "Installed",
            installed.len(),
            on.len(),
            match on.is_empty() {
                true => String::new(),
                false => format!(": {}", on.join(", ")),
            }
        ));
        for u in &unreadable {
            out.push(format!("  {:16} {}: {}", "Can't be used", u.id, u.reason));
        }
    }
}

/// `crash-context.log` and the run before's `crash-context.1.log`.
fn is_crash_context(log: &Path) -> bool {
    file_name(log).starts_with("crash-context")
}

impl Collector {
    /// What says why the game crashed, taken before anything large can fill the bundle: Swofty Std native's crash
    /// context, and the newest crash report's text files (`CrashContext.runtime-xml`, `.log`, `.txt`) with its
    /// minidump when that is small.
    pub(super) fn f1_manager_24_crash(&mut self, f1m: &F1Manager24) {
        if !f1m.used() {
            return;
        }
        for log in f1m.native_logs().iter().filter(|l| is_crash_context(l)) {
            self.file_capped(
                format!("{DIR}/native/{}", file_name(log)),
                log,
                None,
                NATIVE_LOG_CAP,
            );
        }
        if let Some(crash) = f1m.newest_crash() {
            let name = file_name(&crash);
            for (rel, file) in files_under(&crash, 1) {
                let to = format!("{DIR}/crash/{name}/{rel}");
                let lower = rel.to_ascii_lowercase();
                if lower.ends_with(".log") {
                    self.file_with_head(to, &file, CRASH_CAP, UE_LOG_HEAD);
                } else if CRASH_TEXT.iter().any(|e| lower.ends_with(e)) {
                    self.file_capped(to, &file, None, CRASH_CAP);
                } else if lower.ends_with(".dmp") {
                    let len = std::fs::metadata(&file).map_or(u64::MAX, |m| m.len());
                    if len < DUMP_CAP && len <= self.budget() {
                        self.file_capped(to, &file, None, DUMP_CAP);
                    } else {
                        self.skipped
                            .push(format!("{to}: a minidump of {len} bytes, left out"));
                    }
                } else {
                    self.skipped
                        .push(format!("{to}: not a text file of the report, left out"));
                }
            }
        }
    }

    /// The `f1_manager_24/` part: the addons, the record of the files Play keeps, every file of the newest sessions,
    /// the game's newest Unreal logs cut to their start and end, if there are any, and Swofty Std native's other logs.
    pub(super) fn f1_manager_24(&mut self, f1m: &F1Manager24) {
        if !f1m.used() {
            return;
        }
        let addons = serde_json::to_string_pretty(&f1m.addons_json()).unwrap_or_default();
        self.push(format!("{DIR}/addons.json"), addons.into_bytes(), None);
        for name in [applied::APPLIED_FILE, applied::APPLYING_FILE] {
            let path = f1m.store.dir.join(name);
            if path.is_file() {
                self.file(format!("{DIR}/{name}"), &path, None);
            }
        }
        for dir in &f1m.sessions {
            let name = file_name(dir);
            for (rel, file) in files_under(dir, 2) {
                self.file(format!("{DIR}/sessions/{name}/{rel}"), &file, None);
            }
        }
        let mut notes: Vec<PathBuf> = std::fs::read_dir(f1m.store.dir.join(REJECTED))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "json"))
            .collect();
        notes.sort();
        let from = notes.len().saturating_sub(REJECTED_NOTES);
        for note in &notes[from..] {
            self.file_capped(
                format!("{DIR}/rejected/{}", file_name(note)),
                note,
                None,
                REJECTED_CAP,
            );
        }
        for log in f1m.live_logs().iter().take(LIVE_LOGS) {
            self.live_log(log);
        }
        let traces = std::iter::once(launch::TRACE.to_owned())
            .chain((1..=launch::KEPT_TRACES).map(launch::kept_trace));
        for trace in traces.map(|t| f1m.store.dir.join(t)).filter(|t| t.is_file()) {
            self.file_capped(
                format!("{DIR}/{}", file_name(&trace)),
                &trace,
                None,
                LAUNCH_TRACE_CAP,
            );
        }
        for log in f1m.ue_logs() {
            self.file_with_head(
                format!("{DIR}/logs/{}", file_name(&log)),
                &log,
                UE_LOG_CAP,
                UE_LOG_HEAD,
            );
        }
        for log in f1m.native_logs().iter().filter(|l| !is_crash_context(l)) {
            self.file_capped(
                format!("{DIR}/native/{}", file_name(log)),
                log,
                None,
                NATIVE_LOG_CAP,
            );
        }
        if let Some(found) = f1m.ue4ss() {
            let dir = found.dir;
            let mods = dir.join("Mods").join("mods.txt");
            if mods.is_file() {
                self.file_capped(format!("{DIR}/ue4ss/mods.txt"), &mods, None, UE4SS_MODS_CAP);
            }
            let log = dir.join("UE4SS.log");
            if log.is_file() {
                self.file_with_head(format!("{DIR}/ue4ss/UE4SS.log"), &log, UE4SS_LOG_CAP, UE_LOG_HEAD);
            }
        }
        if let Some(dir) = f1m.game_dir() {
            self.push(
                format!("{DIR}/native/win64-listing.txt"),
                game::native::win64_listing(&dir).into_bytes(),
                None,
            );
        }
    }

    /// A room's log, cut in the middle when it is long, with the lines of [`ROOM_LINES`] of the part left out.
    fn live_log(&mut self, log: &Path) {
        self.file_with_head_and(live_entry(log), log, LIVE_CAP, LIVE_HEAD, &ROOM_LINES);
    }

    /// The other rooms of the last day, then more of the newest ones. Collected after every other log, so they take no
    /// room from one.
    pub(super) fn earlier_live_logs(&mut self, f1m: &F1Manager24) {
        if !f1m.used() {
            return;
        }
        let live = f1m.live_logs();
        let sent = |p: &PathBuf| std::fs::metadata(p).map_or(0, |m| m.len().min(LIVE_CAP));
        let (newest, earlier) = live.split_at(live.len().min(LIVE_LOGS));
        let mut used: u64 = newest.iter().map(sent).sum();
        let now = SystemTime::now();
        let recent: Vec<&PathBuf> = earlier
            .iter()
            .filter(|p| !now.duration_since(modified(p)).is_ok_and(|age| age > LIVE_RECENT))
            .collect();
        for (i, log) in recent.iter().enumerate() {
            used += sent(log);
            if used > LIVE_TOTAL {
                self.skipped.push(format!(
                    "{DIR}/live: {} more room log(s) of the last 24 hours, left out: over {} together",
                    recent.len() - i,
                    super::size(LIVE_TOTAL)
                ));
                break;
            }
            self.live_log(log);
        }
        for log in newest {
            self.lengthen(&live_entry(log), log, LIVE_LONG, LIVE_HEAD, &ROOM_LINES);
        }
    }
}

fn live_entry(log: &Path) -> String {
    format!("{DIR}/live/{}", file_name(log))
}

/// The first line of the `ErrorMessage` of the crash report context at `path`, which the engine writes in UTF-8 or
/// UTF-16.
fn crash_message(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let body = bytes.strip_prefix(&[0xFF, 0xFE][..]).unwrap_or(&bytes);
    let text = if body.len() != bytes.len()
        || (body.len() > 1 && body.iter().skip(1).step_by(2).take(64).all(|b| *b == 0))
    {
        let units: Vec<u16> = body
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let start = text.find("<ErrorMessage>")? + "<ErrorMessage>".len();
    let end = text[start..].find("</ErrorMessage>")? + start;
    let line = text[start..end]
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())?
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    Some(line.chars().take(300).collect())
}

fn modified(path: &Path) -> SystemTime {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Where the files of `a` are, short: `F1Manager24/Content/Paks/~mods` or `Saved/Paks` for the places Play uses.
fn kept_in(a: &applied::Applied) -> String {
    let dir = a.files_dir();
    if dir == applied::mods_dir(&a.game_dir) {
        applied::MODS_DIR.to_owned()
    } else if game::saved_dir(&a.game_dir).is_some_and(|s| s.join(game::SAVED_PAKS) == dir) {
        "Saved/Paks".to_owned()
    } else {
        dir.display().to_string()
    }
}

/// The player's paks that hold files Swofty Std needs, each with its mount order and those files, the one that wins
/// first, and the order of the launcher's loader to set them against.
pub(super) fn over_std_files(rivals: &[game::build::hook::Rival]) -> String {
    use game::build::{hook, mount};
    let loader = format!("{}.pak", hook::LOADER);
    format!(
        "{}; Swofty Std's loader {loader} is mount order {} in Saved/Paks, older launchers put it in zzzz_swofty_P.pak at {}",
        rivals
            .iter()
            .map(|r| format!("{} has {}", r.named(), r.files.join(", ")))
            .collect::<Vec<_>>()
            .join("; "),
        mount::order(mount::Folder::Saved, &loader),
        mount::order(mount::Folder::Saved, "zzzz_swofty_P.pak"),
    )
}

fn old_copies_line(count: usize) -> String {
    format!(
        "old copy of the launcher's files in the game folder ({count} in Content/Paks); the game loads them over Saved/Paks"
    )
}

fn steam_file_line(file: &game::steam_file::SteamFile) -> String {
    use game::steam_file::State;

    let state = match file.state {
        State::Original => "the original".to_owned(),
        State::NotOriginal => "not the original".to_owned(),
        State::Missing => "missing".to_owned(),
        State::NotChecked(why) => format!("not checked: {why}"),
    };
    let size = file.size.map(|n| format!(", {n} bytes")).unwrap_or_default();
    let beside = file
        .beside
        .map(|n| format!(", steam_api64_o.dll beside it, {n} bytes"))
        .unwrap_or_default();
    format!("{state} ({}{size}){beside}", file.path)
}

/// The summary's UE4SS line: where it is, which dll loads it, and the mods it turns on and off.
fn ue4ss_line(found: &game::conflicts::Ue4ss) -> String {
    let loader = found
        .loader
        .map_or_else(|| "no dll loads it".to_owned(), |d| format!("{d} loads it"));
    let mods = match found.listed {
        true => format!("mods on {}; off {}", listed(&found.on), listed(&found.off)),
        false => format!("no Mods/mods.txt; mods on {}", listed(&found.on)),
    };
    format!("in {} ({loader}); {mods}", found.dir.display())
}

fn listed(items: &[String]) -> String {
    match items.is_empty() {
        true => "none".to_owned(),
        false => format!("{}: {}", items.len(), items.join(", ")),
    }
}
