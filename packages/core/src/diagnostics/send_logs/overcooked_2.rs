//! Overcooked 2 in a bundle: the newest sessions the launcher started it for, its addons and its saved levels
//! under `overcooked_2/`, and the summary's Overcooked 2 line and section, read from them.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use swofty_addon::game::StoreId;

use super::collect::{Collector, files_under, newest_in};
use super::files::{file_name, read_ends};
use super::redact::redact_json;
use super::{SESSIONS, readable, size};
use crate::games::Found;
use crate::games::overcooked_2::{self as game, addons, inbox, levels, session};
use crate::store::Store;

/// The folder of the bundle that holds what it sends for Overcooked 2.
pub(super) const DIR: &str = "overcooked_2";
/// A `player.log` too big to send whole keeps this much of its start (Unity's version, the graphics device and the
/// Mono lines) and the rest of [`PLAYER_LOG_CAP`] from its end.
pub(super) const PLAYER_LOG_HEAD: u64 = 64 << 10;
pub(super) const PLAYER_LOG_CAP: u64 = 2 << 20;
/// An inbox or outbox file is one small command or answer; anything bigger is cut to this.
const BOX_CAP: u64 = 64 << 10;
/// How many files of a session's inbox or outbox are sent, the oldest first.
pub(super) const BOX_SENT: usize = 20;
/// How much of each end of `core.log`, `player.log` and `output.log` the summary reads.
const LOG_READ: u64 = 4 << 20;
const PROBLEM_LINES: usize = 60;
const ONLINE_LINES: usize = 80;
const EXCEPTION_KINDS: usize = 10;
const OUTPUT_LINES: usize = 10;
/// The words, in lower case, that mark a `core.log` line about playing online.
const ONLINE_WORDS: [&str; 11] = [
    "lobby",
    "host",
    "guest",
    "refused",
    "holding",
    "dropped",
    "held load",
    "session",
    "connection",
    "online",
    "p2p",
];

/// The newest `n` Overcooked 2 session folders of the data folder `root`, newest first.
pub fn newest_sessions(root: &Path, n: usize) -> Vec<PathBuf> {
    newest_in(&addons::Store::new(root).sessions_dir(), n)
}

/// The Overcooked 2 copy Play uses.
pub fn overcooked_2_copy(store: &Store) -> Option<Found> {
    game::DEF.play_copy(&store.config())
}

/// What the data folder keeps for Overcooked 2, and the copy Play uses.
pub(super) struct Overcooked2 {
    pub(super) store: addons::Store,
    pub(super) sessions: Vec<PathBuf>,
    pub(super) copy: Option<Found>,
}

impl Overcooked2 {
    pub(super) fn new(root: &Path, copy: Option<&Found>) -> Self {
        Self {
            store: addons::Store::new(root),
            sessions: newest_sessions(root, SESSIONS),
            copy: copy.cloned(),
        }
    }

    /// Whether the launcher kept anything for Overcooked 2: a session, or its folder in the data folder.
    pub(super) fn used(&self) -> bool {
        !self.sessions.is_empty() || self.store.dir.is_dir()
    }

    /// Whether the newest Overcooked 2 session started after the newest F1 25 session in `f1`, newest first. Both
    /// are named after their start time in UTC.
    pub(super) fn played_last(&self, f1: &[PathBuf]) -> bool {
        match (self.sessions.first(), f1.first()) {
            (Some(oc2), Some(f1)) => file_name(oc2) > file_name(f1),
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    /// The header's Overcooked 2 line: where the copy Play uses is, and when the newest session started.
    pub(super) fn line(&self) -> String {
        let played = match self.sessions.first() {
            Some(dir) => format!("newest session {}", started(dir)),
            None => "never started from the launcher".to_owned(),
        };
        format!("{}, {played}", self.copy_text())
    }

    fn copy_text(&self) -> String {
        copy_text(self.copy.as_ref())
    }

    /// `overcooked_2/addons.json`: the addons installed and the ones on, in the order the core loads them.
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
                    "std": a.manifest.compat.std.as_ref().map(ToString::to_string),
                    "assemblies": a.manifest.assemblies,
                    "missing": a.manifest.missing(&a.dir),
                    "level_content": a.manifest.level_content,
                }))
                .collect::<Vec<_>>(),
        });
        let gone: Vec<&String> = enabled
            .iter()
            .filter(|id| !installed.iter().any(|a| &a.manifest.id == *id))
            .collect();
        if !gone.is_empty() {
            out["enabled_not_installed"] = json!(gone);
        }
        if !unreadable.is_empty() {
            out["unreadable"] = unreadable
                .iter()
                .map(|u| json!({ "id": u.id, "reason": u.reason }))
                .collect();
        }
        redact_json(&mut out);
        out
    }

    fn levels(&self) -> levels::Store {
        levels::Store::of(&self.store)
    }

    /// `overcooked_2/levels.txt`: each saved level's folder, name and files with their sizes.
    fn levels_listing(&self) -> String {
        let levels = self.levels();
        let mut s = format!("Saved levels in {}\n", levels.dir.display());
        for origin in [levels::Origin::Mine, levels::Origin::Downloaded] {
            let folders = level_folders(&levels, origin);
            s.push_str(&format!(
                "\n{}/ ({} folder(s))\n",
                origin.dir_name(),
                folders.len()
            ));
            for dir in folders {
                let what = match levels::read(&dir) {
                    Ok(e) => format!(
                        "{:?} v{} on {}, {} to {} player(s)",
                        e.name,
                        e.version,
                        e.kitchen(),
                        e.players.min,
                        e.players.max
                    ),
                    Err(e) => format!("can't be read: {e}"),
                };
                let files: Vec<String> = files_under(&dir, 1)
                    .iter()
                    .map(|(rel, p)| format!("{rel} {}", size(std::fs::metadata(p).map_or(0, |m| m.len()))))
                    .collect();
                s.push_str(&format!(
                    "  {}  {what}  ({})\n",
                    file_name(&dir),
                    files.join(", ")
                ));
            }
        }
        s
    }

    /// The summary's Overcooked 2 section, one line each.
    pub(super) fn section(&self) -> Vec<String> {
        let mut out = Vec::new();
        let at = |out: &mut Vec<String>, k: &str, v: &str| out.push(format!("  {k:16} {v}"));
        at(&mut out, "Copy Play uses", &self.copy_text());
        let Some(newest) = self.sessions.first() else {
            at(&mut out, "Sessions", "none: never started from the launcher");
            self.store_lines(&mut out);
            return out;
        };
        let running = game::running_sessions(&self.store)
            .iter()
            .any(|d| *d == std::path::absolute(newest).unwrap_or_else(|_| newest.clone()));
        at(
            &mut out,
            "Sessions",
            &format!(
                "{} kept, newest {}: started {}{}",
                self.sessions.len(),
                file_name(newest),
                started(newest),
                if running { ", still running" } else { "" }
            ),
        );
        match crate::read_json::<session::Session>(&newest.join(session::SESSION_FILE)) {
            Ok(s) => {
                at(&mut out, "Launcher", &format!("{} (session.json)", s.launcher));
                at(
                    &mut out,
                    "Game folder",
                    &format!("{} (session.json)", s.game_dir.display()),
                );
                let passed: Vec<String> = s
                    .addons
                    .iter()
                    .map(|a| format!("{} {} ({})", a.name, a.version, a.id))
                    .collect();
                at(
                    &mut out,
                    "Addons on",
                    &match passed.is_empty() {
                        true => "none".to_owned(),
                        false => format!("{}: {}", passed.len(), passed.join(", ")),
                    },
                );
                if let Some(level) = &s.play_level {
                    at(&mut out, "Level to play", &level.display().to_string());
                }
            }
            Err(e) => at(&mut out, "session.json", &format!("could not be read: {e}")),
        }
        let core = read_text(&newest.join(session::LOG_FILE));
        if let Some(build) = core.as_deref().and_then(game_build) {
            at(&mut out, "Game build", &format!("{build} (core.log)"));
        }
        match session::read_status(newest) {
            Some(st) => {
                at(
                    &mut out,
                    "Core",
                    &format!(
                        "{}, std {} (status.json)",
                        st.core.as_deref().unwrap_or("unknown"),
                        st.std.as_deref().unwrap_or("unknown")
                    ),
                );
                at(&mut out, "Addons loaded", &status_counts(&st));
                for f in &st.failed {
                    at(&mut out, "Addon failed", &format!("{}: {}", f.id, f.error));
                }
                at(
                    &mut out,
                    "Main menu",
                    if st.main_menu { "reached" } else { "not reached" },
                );
            }
            None => at(
                &mut out,
                "Core",
                "no status.json: the core never got as far as loading the addons",
            ),
        }
        let count = |dir: PathBuf| files_under(&dir, 1).len();
        at(
            &mut out,
            "Inbox, outbox",
            &format!(
                "{} and {} file(s) not handled yet",
                count(inbox::inbox_dir(newest)),
                count(inbox::outbox_dir(newest))
            ),
        );
        self.store_lines(&mut out);
        match &core {
            Some(text) => {
                list(
                    &mut out,
                    "core.log warnings and errors",
                    &problem_lines(text),
                    PROBLEM_LINES,
                );
                list(&mut out, "core.log online lines", &online_lines(text), ONLINE_LINES);
            }
            None => out.push(
                "  core.log: none, so the core never started (Doorstop did not load it) or could not open its log"
                    .to_owned(),
            ),
        }
        if let Some(text) = read_text(&newest.join(session::OUTPUT_FILE)) {
            let swofty: Vec<&str> = text
                .lines()
                .filter(|l| l.contains("[Swofty]"))
                .map(str::trim_end)
                .collect();
            if !swofty.is_empty() {
                list(&mut out, "output.log Swofty lines", &swofty, OUTPUT_LINES);
            }
        }
        if let Some(text) = read_text(&newest.join(session::GAME_LOG_FILE)) {
            let kinds = exception_kinds(&text);
            match kinds.is_empty() {
                true => out.push("  player.log exceptions: none".to_owned()),
                false => {
                    let all: usize = kinds.iter().map(|(_, n)| n).sum();
                    out.push(format!(
                        "  player.log exceptions ({} kind(s), {all} in all)",
                        kinds.len()
                    ));
                    for (line, n) in kinds.iter().take(EXCEPTION_KINDS) {
                        out.push(match n {
                            1 => format!("    {line}"),
                            n => format!("    {line} ({n} times)"),
                        });
                    }
                    if kinds.len() > EXCEPTION_KINDS {
                        out.push(format!(
                            "    [{} more kind(s) left out here]",
                            kinds.len() - EXCEPTION_KINDS
                        ));
                    }
                }
            }
        }
        if self.sessions.len() > 1 {
            out.push("  Earlier sessions".to_owned());
            for dir in &self.sessions[1..] {
                let state = match session::read_status(dir) {
                    Some(st) => format!(
                        "core {}, {}, main menu {}",
                        st.core.as_deref().unwrap_or("unknown"),
                        status_counts(&st),
                        if st.main_menu { "reached" } else { "not reached" }
                    ),
                    None => "no status.json".to_owned(),
                };
                out.push(format!(
                    "    {}  started {}  {state}",
                    file_name(dir),
                    started(dir)
                ));
            }
        }
        out
    }

    /// The addons installed now and the saved levels.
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
        let levels = self.levels();
        out.push(format!(
            "  {:16} {} in mine/, {} in downloaded/ ({DIR}/levels.txt)",
            "Levels",
            level_folders(&levels, levels::Origin::Mine).len(),
            level_folders(&levels, levels::Origin::Downloaded).len()
        ));
    }
}

impl Collector {
    /// The `overcooked_2/` part: the addons, the saved levels and every file of the newest sessions, `player.log`
    /// cut to its start and end, and at most [`BOX_SENT`] files of each inbox and outbox.
    pub(super) fn overcooked_2(&mut self, oc2: &Overcooked2) {
        if !oc2.used() {
            return;
        }
        let addons = serde_json::to_string_pretty(&oc2.addons_json()).unwrap_or_default();
        self.push(format!("{DIR}/addons.json"), addons.into_bytes(), None);
        self.push(
            format!("{DIR}/levels.txt"),
            oc2.levels_listing().into_bytes(),
            None,
        );
        for dir in &oc2.sessions {
            let name = file_name(dir);
            let mut boxed = [(inbox::INBOX_DIR, 0_usize), (inbox::OUTBOX_DIR, 0_usize)];
            for (rel, file) in files_under(dir, 2) {
                let to = format!("{DIR}/sessions/{name}/{rel}");
                let in_box = boxed
                    .iter_mut()
                    .find(|(b, _)| rel.split_once('/').is_some_and(|(top, _)| top == *b));
                match in_box {
                    Some((_, n)) => {
                        *n += 1;
                        if *n <= BOX_SENT {
                            self.file_capped(to, &file, None, BOX_CAP);
                        }
                    }
                    None if rel == session::GAME_LOG_FILE => {
                        self.file_with_head(to, &file, PLAYER_LOG_CAP, PLAYER_LOG_HEAD)
                    }
                    None => self.file(to, &file, None),
                }
            }
            for (b, n) in boxed.into_iter().filter(|(_, n)| *n > BOX_SENT) {
                self.skipped.push(format!(
                    "{DIR}/sessions/{name}/{b}/: {} more file(s) left out after the first {BOX_SENT}",
                    n - BOX_SENT
                ));
            }
        }
    }
}

/// Where a side game's copy is and which store it came from.
pub(super) fn copy_text(copy: Option<&Found>) -> String {
    let Some(copy) = copy else {
        return "not found".to_owned();
    };
    let store = match (copy.store, copy.build_id) {
        (Some(StoreId::Steam { .. }), Some(build)) => format!(" (Steam build {build})"),
        (Some(StoreId::Steam { .. }), None) => " (Steam)".to_owned(),
        (Some(StoreId::Epic { .. }), _) => " (Epic Games Launcher)".to_owned(),
        (Some(StoreId::EaApp { .. }), _) => " (EA app)".to_owned(),
        (None, _) => String::new(),
    };
    format!("found at {}{store}", copy.dir.display())
}

/// When the session in `dir` started, from its folder's name.
pub(super) fn started(dir: &Path) -> String {
    let name = file_name(dir);
    readable(name.get(..15).unwrap_or(&name))
}

fn level_folders(levels: &levels::Store, origin: levels::Origin) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(levels.dir_of(origin))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !file_name(p).starts_with('.'))
        .collect();
    dirs.sort();
    dirs
}

fn read_text(path: &Path) -> Option<String> {
    read_ends(path, LOG_READ, LOG_READ)
        .ok()
        .map(|d| String::from_utf8_lossy(&d).into_owned())
}

fn status_counts(st: &session::Status) -> String {
    let loaded = match st.loaded.is_empty() {
        true => String::new(),
        false => format!(" ({})", st.loaded.join(", ")),
    };
    format!("{} loaded{loaded}, {} failed", st.loaded.len(), st.failed.len())
}

/// The game build the core's `Overcooked 2 build <version>` line names.
pub(super) fn game_build(core_log: &str) -> Option<&str> {
    core_log
        .lines()
        .find_map(|l| l.split_once("] Overcooked 2 build ").map(|(_, b)| b.trim()))
}

/// The `core.log` lines the core or an addon logged as a warning or an error.
pub(super) fn problem_lines(core_log: &str) -> Vec<&str> {
    core_log
        .lines()
        .filter(|l| l.contains("] warning: ") || l.contains("] error: "))
        .map(str::trim_end)
        .collect()
}

/// The `core.log` lines about lobbies, hosting, joining and loads held for other players.
pub(super) fn online_lines(core_log: &str) -> Vec<&str> {
    core_log
        .lines()
        .filter(|l| {
            let lower = l.to_ascii_lowercase();
            ONLINE_WORDS.iter().any(|w| lower.contains(w))
        })
        .map(str::trim_end)
        .collect()
}

/// Each exception line Unity wrote in `player.log` (`NullReferenceException: ...`), with how many times, in the order
/// they first show; stack frames are left out, and so are the core's own lines (`[Swofty] ...`), which `core.log`
/// has already.
pub(super) fn exception_kinds(player_log: &str) -> Vec<(&str, usize)> {
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for line in player_log.lines() {
        let line = line.trim_end();
        let thrown = line.contains("Exception: ") || line.ends_with("Exception");
        if !thrown || line.starts_with(char::is_whitespace) || line.contains("[Swofty]") {
            continue;
        }
        match kinds.iter_mut().find(|(l, _)| *l == line) {
            Some((_, n)) => *n += 1,
            None => kinds.push((line, 1)),
        }
    }
    kinds
}

/// `title` with how many `lines` there are, then the lines: all of them up to `cap`, else the first and last half
/// of `cap` with a note of how many were left out between.
fn list(out: &mut Vec<String>, title: &str, lines: &[&str], cap: usize) {
    if lines.is_empty() {
        out.push(format!("  {title}: none"));
        return;
    }
    out.push(format!("  {title} ({})", lines.len()));
    if lines.len() <= cap {
        out.extend(lines.iter().map(|l| format!("    {l}")));
        return;
    }
    let half = cap / 2;
    out.extend(lines[..half].iter().map(|l| format!("    {l}")));
    out.push(format!(
        "    [{} more such line(s) left out here]",
        lines.len() - 2 * half
    ));
    out.extend(lines[lines.len() - half..].iter().map(|l| format!("    {l}")));
}
