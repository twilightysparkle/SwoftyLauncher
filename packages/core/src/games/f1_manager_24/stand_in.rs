//! The loader's other way in, for a copy where Windows keeps the staged `version.dll` out: Swofty Std native's
//! stand-in takes the name of the game's `KeplerAPI.dll` and forwards every call to the game's own, kept beside it as
//! `KeplerAPI_real.dll` (`native/f1m/loader/keplerapi.c`). It is used only after a session on this computer has shown
//! `version.dll` kept out, only over a `KeplerAPI.dll` of [`KNOWN`], and `version.dll` is not staged beside it.
//!
//! The game's file is copied and verified before anything takes its name, every change is one rename over a verified
//! file, and what is in the two names alone says where an interrupted change stopped, so no record is needed to put
//! the original back. A change holds [`LOCK_FILE`], so two launcher processes never work on the same copy at once.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::addons::Store;
use super::applied::{PART, Wanted};
use super::native::{self, LOADER, LOADER_MARK};
use super::play::{SESSION_FILE, Session};
use crate::game_folder::baseline::{sha256_bytes, sha256_opt};
use crate::{Error, Result, io_err};

/// The game's DLL whose name the stand-in takes.
pub const GAME_DLL: &str = "KeplerAPI.dll";
/// Where the game's own DLL is while the stand-in has its name.
pub const REAL_DLL: &str = "KeplerAPI_real.dll";
/// The stand-in in the launcher's native files, beside `version.dll`.
pub const CARRIER: &str = "carrier/KeplerAPI.dll";
/// The SHA-256 of every `KeplerAPI.dll` whose exports the stand-in forwards (Steam 1.11.0).
pub const KNOWN: &[&str] = &[
    "80ab0fc81c601f7235831890cb57279fcb70ddf4fc18bbf0019f653c7b7bf4cc",
    #[cfg(test)]
    "c27bf17b516347c2d292a627a7e532a41fdb5d82b5760b8110f76c1c5b21e2a7",
];
const RECORD_FILE: &str = "stand_in.json";
/// The file beside the game's exe that a change to the two names locks.
pub const LOCK_FILE: &str = "swofty_stand_in.lock";
const EXE: &str = "F1Manager24.exe";
/// A session with the stand-in that ended within this many seconds without a loader's log died before the loader.
const GAVE_UP_WITHIN: i64 = 180;
/// The stand-in is retired once this many games in a row were seen to start and die without the loader.
const STRIKES: u8 = 2;
/// The exit codes Windows ends a process with when it can't load one of its DLLs: not found, an entry point not
/// found, and an image that isn't a program's. One of them retires the stand-in at once.
const LOAD_ERRORS: [u32; 4] = [0xC000_0135, 0xC000_0139, 0xC000_007B, 0xC000_012F];
/// How the player has a retired stand-in tried again.
const TRY_AGAIN: &str = "It is tried again after the launcher is updated, or after you play once with the Vanilla \
                         profile.";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    game_dir: PathBuf,
    kept_out: bool,
    /// The SHA-256 of the stand-in that has the game's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    placed: Option<String>,
    /// The retired stand-in: removed from the game folder after it was placed, as an antivirus does, or never loaded
    /// by a game that started. It isn't placed again by the launcher version in `noted_by`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refused: Option<String>,
    /// The launcher version that last retired the stand-in or counted a failure; another version forgets both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    noted_by: Option<String>,
    /// How many games in a row started with the stand-in and died without the loader.
    #[serde(default)]
    failed: u8,
    /// The SHA-256 of the game's own DLL the stand-in was placed over, so a later build that no longer lists it in
    /// [`KNOWN`] still puts it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original: Option<String>,
}

impl Record {
    /// `known` and the DLL this record's stand-in was placed over.
    fn known<'a>(&'a self, known: &[&'a str]) -> Vec<&'a str> {
        known.iter().copied().chain(self.original.as_deref()).collect()
    }

    fn retire(&mut self) {
        self.refused = self.placed.take();
        self.noted_by = Some(this_version());
    }

    /// Forgets that a stand-in was retired or failed, so it is tried again.
    fn pardon(&mut self) {
        self.refused = None;
        self.noted_by = None;
        self.failed = 0;
    }

    /// The stand-in this launcher version doesn't place.
    fn refused_now(&self) -> Option<&str> {
        self.refused
            .as_deref()
            .filter(|_| self.noted_by.as_deref() == Some(this_version().as_str()))
    }
}

fn this_version() -> String {
    crate::updates::release::current_version().to_string()
}

#[derive(Debug, PartialEq, Eq)]
enum Dll {
    Missing,
    StandIn(String),
    Known(String),
    Other(String),
    CutShort,
}

fn look(path: &Path, known: &[&str]) -> Result<Dll> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Dll::Missing),
        Err(e) => return Err(io_err(path)(e)),
    };
    let sha = sha256_bytes(&bytes);
    Ok(if known.contains(&sha.as_str()) {
        Dll::Known(sha)
    } else if cut_short(&bytes) {
        Dll::CutShort
    } else if bytes.windows(LOADER_MARK.len()).any(|w| w == LOADER_MARK) {
        Dll::StandIn(sha)
    } else {
        Dll::Other(sha)
    })
}

/// Where the last section of the PE file in `bytes` ends; None when its headers aren't all there.
fn image_end(bytes: &[u8]) -> Option<usize> {
    let u16_at = |at: usize| {
        let b = bytes.get(at..at.checked_add(2)?)?;
        Some(usize::from(u16::from_le_bytes([b[0], b[1]])))
    };
    let u32_at = |at: usize| {
        let b = bytes.get(at..at.checked_add(4)?)?;
        usize::try_from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok()
    };
    let pe = u32_at(0x3c)?;
    if bytes.get(pe..pe.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    let table = pe.checked_add(24)?.checked_add(u16_at(pe + 20)?)?;
    (0..u16_at(pe + 6)?).try_fold(table, |end, i| {
        let section = table.checked_add(i * 40)?;
        let size = u32_at(section.checked_add(16)?)?;
        let from = u32_at(section.checked_add(20)?)?;
        Some(end.max(from.checked_add(size)?))
    })
}

/// Whether `bytes` are a DLL that was only partly written: nothing but zeros, or a PE file that ends before its
/// sections do.
fn cut_short(bytes: &[u8]) -> bool {
    bytes.iter().all(|&b| b == 0)
        || (bytes.starts_with(b"MZ")
            && bytes.len() >= 0x40
            && image_end(bytes).is_none_or(|end| end > bytes.len()))
}

/// Whether the file at `path` is a whole DLL, so Windows can load it.
fn loads(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|b| b.starts_with(b"MZ") && image_end(&b).is_some_and(|end| end <= b.len()))
}

fn names(game_dir: &Path) -> (PathBuf, PathBuf) {
    let win64 = native::win64_dir(game_dir);
    (win64.join(GAME_DLL), win64.join(REAL_DLL))
}

fn part_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(PART);
    path.with_file_name(name)
}

fn clear_parts(game_dir: &Path) {
    let (game, real) = names(game_dir);
    for path in [game, real] {
        std::fs::remove_file(part_of(&path)).ok();
    }
}

/// Waits for any other process to finish changing the copy in `game_dir`; held until dropped.
fn lock(game_dir: &Path) -> Result<std::fs::File> {
    let path = native::win64_dir(game_dir).join(LOCK_FILE);
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(io_err(&path))?;
    file.lock().map_err(io_err(&path))?;
    Ok(file)
}

/// Removes the lock file, when a copy is swept clean.
pub fn forget_lock(game_dir: &Path) {
    std::fs::remove_file(native::win64_dir(game_dir).join(LOCK_FILE)).ok();
}

/// Whether the launcher has anything to look at in the copy in `game_dir`: a stand-in, a copy of the game's DLL or a
/// half-written file.
fn touched(game_dir: &Path, known: &[&str]) -> bool {
    let (game, real) = names(game_dir);
    real.exists() || part_of(&game).exists() || part_of(&real).exists() || stands_in_with(game_dir, known)
}

fn stands_in_with(game_dir: &Path, known: &[&str]) -> bool {
    matches!(look(&names(game_dir).0, known), Ok(Dll::StandIn(_)))
}

/// Whether the stand-in has the game's name in the copy in `game_dir`, whatever is beside it.
pub fn stands_in(game_dir: &Path) -> bool {
    stands_in_with(game_dir, KNOWN)
}

fn write_part(src: &Path, part: &Path, sha: &str) -> Result<()> {
    std::fs::copy(src, part).map_err(io_err(part))?;
    std::fs::OpenOptions::new()
        .write(true)
        .open(part)
        .and_then(|f| f.sync_all())
        .map_err(io_err(part))?;
    if sha256_opt(part)?.as_deref() != Some(sha) {
        return Err(Error::Other(format!(
            "the copy of {} doesn't hold its bytes",
            src.display()
        )));
    }
    Ok(())
}

/// Copies `src` over `dst` through a temporary file that holds `sha` before it takes the name.
fn copy_checked(src: &Path, dst: &Path, sha: &str) -> Result<()> {
    let part = part_of(dst);
    let done = write_part(src, &part, sha).and_then(|()| std::fs::rename(&part, dst).map_err(io_err(dst)));
    if done.is_err() {
        std::fs::remove_file(&part).ok();
    }
    done
}

/// Whether the stand-in has the game's name in the copy in `game_dir`, with the game's own DLL beside it.
pub fn in_place(game_dir: &Path) -> bool {
    in_place_with(game_dir, KNOWN)
}

fn in_place_with(game_dir: &Path, known: &[&str]) -> bool {
    let (game, real) = names(game_dir);
    matches!(look(&game, known), Ok(Dll::StandIn(_))) && matches!(look(&real, known), Ok(Dll::Known(_)))
}

/// Puts the game's own DLL back under its name in the copy in `game_dir`, and takes out a copy of it that has become
/// a second one. Changes nothing while the game runs. Gives a line for what it did or could not do.
pub fn restore(game_dir: &Path, running: bool) -> Vec<String> {
    restore_with(game_dir, running, KNOWN)
}

/// [`restore`] for the copy in `game_dir`, also knowing the DLL `store`'s record says the stand-in went over.
pub fn restore_recorded(store: &Store, game_dir: &Path, running: bool) -> Vec<String> {
    let record = read(store);
    restore_with(game_dir, running, &record.known(KNOWN))
}

fn restore_with(game_dir: &Path, running: bool, known: &[&str]) -> Vec<String> {
    if !touched(game_dir, known) {
        return Vec::new();
    }
    match lock(game_dir) {
        Ok(_held) => restore_locked(game_dir, running, known),
        Err(e) => vec![format!("warning: native: left {GAME_DLL} as it is: {e}")],
    }
}

fn restore_locked(game_dir: &Path, running: bool, known: &[&str]) -> Vec<String> {
    let (game, real) = names(game_dir);
    let (at_game, at_real) = match (look(&game, known), look(&real, known)) {
        (Ok(g), Ok(r)) => (g, r),
        (Err(e), _) | (_, Err(e)) => return vec![format!("native: left {GAME_DLL} as it is: {e}")],
    };
    let changes = matches!(
        (&at_game, &at_real),
        (
            Dll::StandIn(_) | Dll::Missing | Dll::Known(_) | Dll::CutShort,
            Dll::Known(_)
        )
    );
    if running {
        return match at_game {
            Dll::StandIn(_) => vec![format!(
                "native: left the stand-in at {}: the game is running",
                game.display()
            )],
            _ => Vec::new(),
        };
    }
    clear_parts(game_dir);
    if !changes {
        return match at_game {
            Dll::StandIn(_) => vec![format!(
                "warning: native: {} is the launcher's stand-in and the game's own {REAL_DLL} beside it is missing or \
                 not one the launcher knows; verify the game's files in Steam or Epic",
                game.display()
            )],
            _ => Vec::new(),
        };
    }
    let done = match at_game {
        Dll::Known(_) if !matches!(look(&game, known), Ok(Dll::Known(_))) => return Vec::new(),
        Dll::Known(_) => std::fs::remove_file(&real).map(|()| {
            format!(
                "native: took {} out, the game has its own {GAME_DLL}",
                real.display()
            )
        }),
        _ => std::fs::rename(&real, &game)
            .map(|()| format!("native: put the game's own {GAME_DLL} back at {}", game.display())),
    };
    vec![done.unwrap_or_else(|e| format!("warning: native: left {} as it is: {e}", game.display()))]
}

/// Gives the game's name to the stand-in `carrier` in the copy in `game_dir`, when the game's DLL is one of `known`.
/// Whether the stand-in is in place after it, and a line for what it did or could not do.
fn place(game_dir: &Path, carrier: &Path, running: bool, known: &[&str], lines: &mut Vec<String>) -> bool {
    try_place(game_dir, carrier, running, known, lines).unwrap_or_else(|e| {
        lines.push(format!(
            "warning: native: the stand-in was not placed, nothing changed: {e}"
        ));
        false
    })
}

fn try_place(
    game_dir: &Path,
    carrier: &Path,
    running: bool,
    known: &[&str],
    lines: &mut Vec<String>,
) -> Result<bool> {
    let (game, real) = names(game_dir);
    let Dll::StandIn(ours) = look(carrier, known)? else {
        return Ok(false);
    };
    let _held = lock(game_dir)?;
    let at_real = look(&real, known)?;
    if !running {
        clear_parts(game_dir);
    }
    match look(&game, known)? {
        Dll::StandIn(sha) if matches!(at_real, Dll::Known(_)) => {
            if sha != ours && !running {
                copy_checked(carrier, &game, &ours)?;
            }
            Ok(true)
        }
        Dll::Known(sha) if !running => {
            let made = match &at_real {
                Dll::Known(held) if *held == sha => false,
                Dll::Missing | Dll::Known(_) => {
                    copy_checked(&game, &real, &sha)?;
                    at_real == Dll::Missing
                }
                Dll::StandIn(_) | Dll::Other(_) | Dll::CutShort => {
                    lines.push(format!(
                            "warning: native: {} isn't a file the launcher knows, so it is left and the stand-in is \
                             not placed",
                            real.display()
                        ));
                    return Ok(false);
                }
            };
            if let Err(e) = copy_checked(carrier, &game, &ours) {
                if made && matches!(look(&game, known), Ok(Dll::Known(_))) {
                    std::fs::remove_file(&real).ok();
                }
                return Err(e);
            }
            lines.push(format!(
                "native: placed the stand-in at {}, with the game's own as {REAL_DLL}",
                game.display()
            ));
            Ok(true)
        }
        Dll::Other(sha) => {
            lines.push(format!(
                    "native: the game's {GAME_DLL} ({}) is not one the launcher knows; the stand-in is not placed",
                    &sha[..12]
                ));
            Ok(false)
        }
        _ => {
            lines.extend(restore_locked(game_dir, running, known));
            Ok(false)
        }
    }
}

fn read(store: &Store) -> Record {
    crate::read_json(&store.dir.join(RECORD_FILE)).unwrap_or_default()
}

fn write(store: &Store, record: &Record, lines: &mut Vec<String>) {
    let path = store.dir.join(RECORD_FILE);
    let done = std::fs::create_dir_all(&store.dir)
        .map_err(io_err(&store.dir))
        .and_then(|()| crate::write_json(&path, record));
    if let Err(e) = done {
        lines.push(format!(
            "warning: native: could not write {}: {e}",
            path.display()
        ));
    }
}

/// Whether the session in `session` ran with `version.dll` staged in the game's own folder while Windows loaded only
/// its own, so the loader never started.
fn kept_out_in(session: &Path) -> bool {
    let Ok(modules) = std::fs::read_to_string(session.join(super::modules::FILE)) else {
        return false;
    };
    let staged = modules
        .lines()
        .any(|l| l.starts_with("staged version.dll: ") && !l.starts_with("staged version.dll: 0 bytes"));
    staged
        && !modules.contains("is NOT in the folder where version.dll was staged")
        && !session.join("native.log").is_file()
        && native::kept_out(&modules)
}

fn newest_session(store: &Store, game_dir: &Path) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(store.sessions_dir())
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    dirs.sort();
    dirs.into_iter().rev().find(|d| {
        d.join(super::modules::FILE).is_file()
            && crate::read_json::<Session>(&d.join(SESSION_FILE)).is_ok_and(|s| s.game_dir == game_dir)
    })
}

/// Settles which loader the files `wanted` for the copy in `game_dir` use. With the stand-in in place `version.dll` is
/// left out of `wanted`; otherwise the game has its own DLL back and `wanted` is unchanged.
pub fn select(store: &Store, game_dir: &Path, wanted: &mut Vec<Wanted>, running: bool) -> Vec<String> {
    select_with(store, game_dir, wanted, running, cfg!(windows), KNOWN)
}

fn select_with(
    store: &Store,
    game_dir: &Path,
    wanted: &mut Vec<Wanted>,
    running: bool,
    windows: bool,
    known: &[&str],
) -> Vec<String> {
    let mut lines = Vec::new();
    let before = read(store);
    let mut record = before.clone();
    if record.game_dir != game_dir {
        if record.placed.is_some() {
            lines.extend(restore_with(&record.game_dir, running, &record.known(known)));
        }
        record = Record {
            game_dir: game_dir.to_path_buf(),
            ..Record::default()
        };
    }
    if (record.refused.is_some() || record.failed > 0) && record.noted_by != Some(this_version()) {
        record.pardon();
        lines.push("native: this launcher version tries the stand-in again".to_owned());
    }
    if record.placed.is_none()
        && (record.refused.is_some() || record.failed > 0)
        && in_place_with(game_dir, known)
    {
        record.pardon();
        lines.push("native: the stand-in was put in place by hand, so it is tried again".to_owned());
    }
    if windows
        && !record.kept_out
        && (in_place_with(game_dir, known)
            || newest_session(store, game_dir).is_some_and(|s| kept_out_in(&s)))
    {
        record.kept_out = true;
    }
    let version = native::win64_name(LOADER);
    let carrier = wanted
        .iter()
        .find(|w| w.name == version)
        .and_then(|w| w.src.parent())
        .map(|d| d.join(CARRIER))
        .filter(|c| c.is_file());
    let sha = carrier.as_deref().and_then(|c| sha256_opt(c).ok().flatten());
    refuse_if_gone(&mut record, known, &mut lines);
    let used = carrier
        .filter(|_| record.kept_out && record.refused_now() != sha.as_deref())
        .is_some_and(|c| place(game_dir, &c, running, known, &mut lines));
    if used {
        if let Ok(Dll::Known(sha)) = look(&names(game_dir).1, known) {
            record.original = Some(sha);
        }
        wanted.retain(|w| w.name != version);
        lines.push(format!(
            "native: this start loads through the {GAME_DLL} stand-in, without {LOADER}"
        ));
    } else {
        lines.extend(restore_with(game_dir, running, &record.known(known)));
    }
    record.placed = if used {
        sha
    } else {
        record
            .placed
            .take()
            .filter(|_| in_place_with(game_dir, &record.known(known)))
    };
    if record != before && (record.kept_out || before != Record::default()) {
        write(store, &record, &mut lines);
    }
    lines
}

/// Marks the placed stand-in refused when it is gone from the game's name, which only something else does: every
/// restore of the launcher's puts the game's own file there in one rename.
fn refuse_if_gone(record: &mut Record, known: &[&str], lines: &mut Vec<String>) {
    let installed = native::win64_dir(&record.game_dir).join(EXE).is_file();
    if installed
        && record.placed.is_some()
        && matches!(look(&names(&record.game_dir).0, known), Ok(Dll::Missing))
    {
        lines.push(format!(
            "warning: native: the stand-in was removed from {}, as an antivirus does; it isn't placed again",
            native::win64_dir(&record.game_dir).display()
        ));
        record.retire();
    }
}

/// Puts the game's DLL back in the copy the stand-in was placed in, as Vanilla and a restore do.
pub fn take_out(store: &Store, running: bool) -> Vec<String> {
    let before = read(store);
    if before.game_dir.as_os_str().is_empty() {
        return Vec::new();
    }
    let mut record = before.clone();
    let mut lines = restore_with(&record.game_dir, running, &record.known(KNOWN));
    if record.placed.is_some() && !in_place_with(&record.game_dir, &record.known(KNOWN)) {
        record.placed = None;
    }
    record.pardon();
    if record != before {
        write(store, &record, &mut lines);
    }
    lines
}

/// Finishes or undoes a change that was cut short in the copy in `game_dir`: half-written files go, and a game left
/// without its DLL gets it back.
pub fn repair(store: &Store, game_dir: &Path, running: bool) -> Vec<String> {
    repair_recorded(store, game_dir, running, KNOWN)
}

fn repair_recorded(store: &Store, game_dir: &Path, running: bool, known: &[&str]) -> Vec<String> {
    let mut lines = Vec::new();
    if running {
        return lines;
    }
    let before = read(store);
    let mut record = before.clone();
    if record.game_dir == game_dir {
        refuse_if_gone(&mut record, known, &mut lines);
    }
    lines.extend(repair_with(game_dir, running, &record.known(known)));
    if record != before {
        write(store, &record, &mut lines);
    }
    lines
}

fn repair_with(game_dir: &Path, running: bool, known: &[&str]) -> Vec<String> {
    if running || !touched(game_dir, known) {
        return Vec::new();
    }
    let _held = match lock(game_dir) {
        Ok(held) => held,
        Err(e) => return vec![format!("warning: native: left {GAME_DLL} as it is: {e}")],
    };
    clear_parts(game_dir);
    match look(&names(game_dir).0, known) {
        Ok(Dll::Missing | Dll::CutShort) => restore_locked(game_dir, running, known),
        _ => Vec::new(),
    }
}

/// Why Play must not start the copy in `game_dir`: the game can't load what has the name of its DLL, which is a
/// stand-in with no whole DLL of the game's to forward to, or a partly written file the launcher can't replace. None
/// otherwise.
pub fn broken(store: &Store, game_dir: &Path) -> Option<String> {
    let record = read(store);
    broken_with(game_dir, &record.known(KNOWN))
}

fn broken_with(game_dir: &Path, known: &[&str]) -> Option<String> {
    if !touched(game_dir, known) {
        return None;
    }
    let _held = lock(game_dir).ok();
    let (game, real) = names(game_dir);
    let why = match (look(&game, known).ok()?, look(&real, known).ok()?) {
        (Dll::StandIn(_) | Dll::CutShort, Dll::Known(_)) => return None,
        (Dll::StandIn(_), Dll::Other(_)) if loads(&real) => return None,
        (Dll::StandIn(_), _) => format!(
            "{GAME_DLL} is the launcher's stand-in, and the game's own copy of it beside it ({REAL_DLL}) is missing \
             or damaged"
        ),
        (Dll::CutShort, _) => format!("{GAME_DLL} is only partly written"),
        _ => return None,
    };
    Some(format!(
        "F1 Manager 2024's {why}, so the game can't start. Verify the game's files in Steam or Epic, then press Play."
    ))
}

/// Whether a loader of ours wrote `loader.log` in the game's `Saved` folder `saved` within the last `ran` seconds and
/// a minute, and what it wrote.
fn loader_log(saved: &Path, ran: i64) -> String {
    let log = saved.join("Swofty").join("loader.log");
    let fresh = std::fs::metadata(&log)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age.as_secs() as i64 <= ran + 60);
    if fresh {
        std::fs::read_to_string(&log).unwrap_or_default()
    } else {
        String::new()
    }
}

/// Whether a loader of ours wrote a log for the session in `session`, which ran for `ran` seconds.
fn loader_ran(session: &Path, saved: &Path, ran: i64) -> bool {
    session.join(native::NATIVE_LOG).is_file() || loader_log(saved, ran).contains("native loader (")
}

fn placed_record(session: &Path) -> Option<(PathBuf, Record)> {
    let path = session.ancestors().nth(2)?.join(RECORD_FILE);
    let record: Record = crate::read_json(&path).ok()?;
    record.placed.is_some().then_some((path, record))
}

fn noted(path: &Path, record: &Record, told: String) -> String {
    match crate::write_json(path, record) {
        Ok(()) => told,
        Err(e) => format!("{told} It could not be noted: {e}"),
    }
}

/// After the game of a session was seen to start, ran `ran` seconds and ended with `exit_code`, `stopped` when the
/// player stopped it: when it used the stand-in, ended quickly on its own and no loader wrote its log, puts the game's
/// own DLL back and gives what the player is told. The stand-in is retired when that happens [`STRIKES`] times in a
/// row, or at once on one of [`LOAD_ERRORS`]. Any run a loader wrote its log in ends the row.
pub fn after_session(
    session: &Path,
    saved: &Path,
    ran: i64,
    exit_code: Option<i32>,
    stopped: bool,
) -> Option<String> {
    let running = !super::play::running().is_empty();
    after_session_with(session, saved, ran, exit_code, stopped, running, KNOWN)
}

fn after_session_with(
    session: &Path,
    saved: &Path,
    ran: i64,
    exit_code: Option<i32>,
    stopped: bool,
    running: bool,
    known: &[&str],
) -> Option<String> {
    let (path, mut record) = placed_record(session)?;
    if loader_ran(session, saved, ran) || (!stopped && ran >= GAVE_UP_WITHIN) {
        if record.failed == 0 {
            return None;
        }
        record.failed = 0;
        return crate::write_json(&path, &record)
            .err()
            .map(|e| format!("The {GAME_DLL} stand-in worked, and that could not be noted: {e}"));
    }
    if stopped || running || !in_place_with(&record.game_dir, &record.known(known)) {
        return None;
    }
    let lines = restore_with(&record.game_dir, running, &record.known(known));
    if in_place_with(&record.game_dir, &record.known(known)) {
        return Some(lines.join(" "));
    }
    record.failed = record.failed.saturating_add(1);
    record.noted_by = Some(this_version());
    let load_error = exit_code.map(|c| c as u32).filter(|c| LOAD_ERRORS.contains(c));
    let back = format!("the launcher put the game's own {GAME_DLL} back");
    let told = if let Some(code) = load_error {
        record.retire();
        format!(
            "Windows could not load the game with the {GAME_DLL} stand-in (exit code {code:#010x}), so {back} and \
             won't use this stand-in again. {TRY_AGAIN}"
        )
    } else if record.failed >= STRIKES {
        record.retire();
        format!(
            "The game closed without the mod loader starting from the {GAME_DLL} stand-in {STRIKES} times in a row, \
             so {back} and won't use this stand-in again. {TRY_AGAIN}"
        )
    } else {
        record.placed = None;
        format!(
            "The game closed after {ran} s without the mod loader starting from the {GAME_DLL} stand-in, so {back}. \
             The next Play tries the stand-in once more."
        )
    };
    Some(noted(&path, &record, told))
}

/// For a start whose game was never seen in the `waited` seconds Play waited for it: puts the game's own DLL back for
/// this start. Nothing shows the game ran, so it doesn't count against the stand-in.
pub fn never_started(session: &Path, saved: &Path, waited: i64) -> Option<String> {
    let running = !super::play::running().is_empty();
    never_started_with(session, saved, waited, running, KNOWN)
}

fn never_started_with(
    session: &Path,
    saved: &Path,
    waited: i64,
    running: bool,
    known: &[&str],
) -> Option<String> {
    let (path, mut record) = placed_record(session)?;
    if running || !in_place_with(&record.game_dir, &record.known(known)) || loader_ran(session, saved, waited)
    {
        return None;
    }
    let lines = restore_with(&record.game_dir, running, &record.known(known));
    if in_place_with(&record.game_dir, &record.known(known)) {
        return Some(lines.join(" "));
    }
    record.placed = None;
    let told = format!(
        "The launcher never saw the game start, so it put the game's own {GAME_DLL} back for this start. If the game \
         starts now, add-ons that need the mod loader won't work in that session: close the game and press Play again, \
         which uses the stand-in."
    );
    Some(noted(&path, &record, told))
}

/// What to add to the notice of a session Windows kept `version.dll` out of, when the next Play uses the stand-in.
pub fn next_start_note(game_dir: &Path, session: &Path) -> Option<&'static str> {
    next_start_note_with(&native::find_dist()?, game_dir, session, cfg!(windows), KNOWN)
}

fn next_start_note_with(
    dist: &Path,
    game_dir: &Path,
    session: &Path,
    windows: bool,
    known: &[&str],
) -> Option<&'static str> {
    let carrier = dist.join(CARRIER);
    let refused: Option<String> = session
        .ancestors()
        .nth(2)
        .and_then(|data| crate::read_json::<Record>(&data.join(RECORD_FILE)).ok())
        .and_then(|r| r.refused_now().map(str::to_owned));
    let (game, real) = names(game_dir);
    (windows
        && kept_out_in(session)
        && carrier.is_file()
        && refused != sha256_opt(&carrier).ok().flatten()
        && matches!(look(&game, known), Ok(Dll::Known(_)))
        && matches!(look(&real, known), Ok(Dll::Missing | Dll::Known(_))))
    .then_some("The launcher will try another way the next time you press Play in the launcher.")
}

/// Which loader ran in a session of `ran` seconds, from the `loader.log` in the game's `Saved` folder `saved`.
pub fn ran_line(saved: &Path, ran: i64) -> String {
    let text = loader_log(saved, ran);
    let which = if text.contains(&format!("native loader ({GAME_DLL} proxy)")) {
        "the KeplerAPI.dll stand-in"
    } else if text.contains("native loader (") {
        "version.dll"
    } else {
        "none"
    };
    format!("native: loader that ran this session: {which}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &[u8] = b"the game's KeplerAPI";
    const NEW: &[u8] = b"the game's updated KeplerAPI";
    const OURS: &[u8] = b"MZ swofty std native loader (%s proxy) stand-in";

    struct Install {
        dir: PathBuf,
        known: Vec<String>,
    }

    impl Drop for Install {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.dir).ok();
        }
    }

    impl Install {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("swofty-f1m-stand-in-{tag}-{}", std::process::id()));
            std::fs::remove_dir_all(&dir).ok();
            std::fs::create_dir_all(native::win64_dir(&dir)).unwrap();
            std::fs::create_dir_all(dir.join("dist/carrier")).unwrap();
            std::fs::write(dir.join("dist").join(CARRIER), OURS).unwrap();
            std::fs::write(native::win64_dir(&dir).join(GAME_DLL), OLD).unwrap();
            std::fs::write(native::win64_dir(&dir).join(EXE), b"exe").unwrap();
            Install {
                dir,
                known: vec![sha256_bytes(OLD), sha256_bytes(NEW)],
            }
        }

        fn known(&self) -> Vec<&str> {
            self.known.iter().map(String::as_str).collect()
        }

        fn game(&self) -> PathBuf {
            names(&self.dir).0
        }

        fn real(&self) -> PathBuf {
            names(&self.dir).1
        }

        fn holds(&self, game: &[u8], real: Option<&[u8]>) {
            assert_eq!(std::fs::read(self.game()).unwrap(), game);
            assert_eq!(std::fs::read(self.real()).ok().as_deref(), real);
        }

        fn place(&self, running: bool) -> (bool, Vec<String>) {
            let mut lines = Vec::new();
            let carrier = self.dir.join("dist").join(CARRIER);
            let placed = place(&self.dir, &carrier, running, &self.known(), &mut lines);
            (placed, lines)
        }

        fn wanted(&self) -> Vec<Wanted> {
            vec![Wanted {
                name: native::win64_name(LOADER),
                src: self.dir.join("dist").join(LOADER),
            }]
        }

        fn select(&self, store: &Store, wanted: &mut Vec<Wanted>) -> Vec<String> {
            select_with(store, &self.dir, wanted, false, true, &self.known())
        }

        fn session(&self, store: &Store, modules: &str) {
            let session = store.sessions_dir().join("20260101-000000");
            std::fs::create_dir_all(&session).unwrap();
            let record = Session {
                launcher: String::new(),
                game_dir: self.dir.clone(),
                started: 0,
                addons: Vec::new(),
                applied: Vec::new(),
            };
            crate::write_json(&session.join(SESSION_FILE), &record).unwrap();
            std::fs::write(session.join(super::super::modules::FILE), modules).unwrap();
        }
    }

    const KEPT_OUT: &str = "version.dll: C:\\Windows\\System32\\version.dll (the system's)\n\
                            staged version.dll: 127488 bytes, sha256 25e9f05a18af; loader.log: none\n";

    #[test]
    fn the_games_file_is_kept_beside_the_stand_in_and_comes_back() {
        let c = Install::new("swap");
        assert!(c.place(false).0);
        c.holds(OURS, Some(OLD));
        assert!(in_place_with(&c.dir, &c.known()));
        assert!(c.place(false).0);
        c.holds(OURS, Some(OLD));
        restore_with(&c.dir, false, &c.known());
        c.holds(OLD, None);
    }

    #[test]
    fn vanilla_restore_and_uninstall_put_the_games_file_back() {
        let c = Install::new("undo");
        let store = Store::new(&c.dir.join("data"));
        c.session(&store, KEPT_OUT);
        c.select(&store, &mut c.wanted());
        c.holds(OURS, Some(OLD));
        crate::games::f1_manager_24::applied::restore(&store, "").unwrap();
        c.holds(OLD, None);
        c.select(&store, &mut c.wanted());
        c.holds(OURS, Some(OLD));
        crate::games::f1_manager_24::applied::sweep_in(&c.dir, None);
        assert_eq!(std::fs::read(c.game()).unwrap(), OLD);
        assert!(!c.real().exists());
    }

    #[test]
    fn a_real_copy_the_launcher_does_not_know_is_never_overwritten() {
        for other in [OURS, b"someone's own".as_slice()] {
            let c = Install::new("foreign-real");
            std::fs::write(c.real(), other).unwrap();
            let (placed, lines) = c.place(false);
            assert!(
                !placed && lines.iter().any(|l| l.contains("is left")),
                "{lines:?}"
            );
            c.holds(OLD, Some(other));
        }
    }

    #[test]
    fn a_change_cut_short_at_any_step_is_repaired() {
        let c = Install::new("cut");
        std::fs::write(part_of(&c.real()), b"half").unwrap();
        repair_with(&c.dir, false, &c.known());
        assert!(!part_of(&c.real()).exists());
        c.holds(OLD, None);
        std::fs::write(c.real(), OLD).unwrap();
        std::fs::write(part_of(&c.game()), b"half").unwrap();
        repair_with(&c.dir, false, &c.known());
        assert!(!part_of(&c.game()).exists());
        assert!(c.place(false).0);
        c.holds(OURS, Some(OLD));
        std::fs::remove_file(c.game()).unwrap();
        repair_with(&c.dir, false, &c.known());
        c.holds(OLD, None);
    }

    #[test]
    fn an_update_or_a_file_check_is_never_paired_with_an_old_copy() {
        let c = Install::new("update");
        assert!(c.place(false).0);
        std::fs::write(c.game(), NEW).unwrap();
        assert!(c.place(false).0);
        c.holds(OURS, Some(NEW));
        std::fs::write(c.game(), b"a version nobody knows").unwrap();
        let (placed, lines) = c.place(false);
        assert!(
            !placed && lines.iter().any(|l| l.contains("not one the launcher knows")),
            "{lines:?}"
        );
        restore_with(&c.dir, false, &c.known());
        c.holds(b"a version nobody knows", Some(NEW));
    }

    #[test]
    fn a_stand_in_without_the_games_copy_says_to_verify() {
        let c = Install::new("lost");
        std::fs::write(c.game(), OURS).unwrap();
        let lines = restore_with(&c.dir, false, &c.known());
        assert!(
            lines.iter().any(|l| l.contains("verify the game's files")),
            "{lines:?}"
        );
        c.holds(OURS, None);
    }

    #[test]
    fn a_running_game_or_a_file_that_cannot_be_written_changes_nothing() {
        let c = Install::new("busy");
        assert!(!c.place(true).0);
        c.holds(OLD, None);
        std::fs::create_dir_all(part_of(&c.game()).join("held")).unwrap();
        let (placed, lines) = c.place(false);
        assert!(
            !placed && lines.iter().any(|l| l.contains("nothing changed")),
            "{lines:?}"
        );
        c.holds(OLD, None);
        std::fs::remove_dir_all(part_of(&c.game())).unwrap();
        assert!(c.place(false).0);
        let lines = restore_with(&c.dir, true, &c.known());
        assert!(lines.iter().any(|l| l.contains("game is running")), "{lines:?}");
        c.holds(OURS, Some(OLD));
    }

    #[test]
    fn one_loader_is_staged_and_only_after_version_dll_was_kept_out() {
        let c = Install::new("select");
        let store = Store::new(&c.dir.join("data"));
        let mut wanted = c.wanted();
        c.select(&store, &mut wanted);
        assert_eq!(wanted, c.wanted());
        c.holds(OLD, None);
        assert!(!store.dir.join(RECORD_FILE).exists());
        c.session(&store, KEPT_OUT);
        let mut elsewhere = c.wanted();
        select_with(&store, &c.dir, &mut elsewhere, false, false, &c.known());
        assert_eq!(elsewhere, c.wanted());
        c.select(&store, &mut wanted);
        assert!(wanted.is_empty());
        c.holds(OURS, Some(OLD));
        std::fs::remove_dir_all(store.sessions_dir()).unwrap();
        let mut again = c.wanted();
        c.select(&store, &mut again);
        assert!(again.is_empty());
        c.select(&store, &mut Vec::new());
        c.holds(OLD, None);
    }

    #[test]
    fn a_stand_in_something_removed_is_not_placed_again() {
        let c = Install::new("quarantine");
        let store = Store::new(&c.dir.join("data"));
        c.session(&store, KEPT_OUT);
        c.select(&store, &mut c.wanted());
        std::fs::remove_file(c.game()).unwrap();
        repair_recorded(&store, &c.dir, false, &c.known());
        c.holds(OLD, None);
        for _ in 0..2 {
            let mut wanted = c.wanted();
            c.select(&store, &mut wanted);
            assert_eq!(wanted, c.wanted());
            c.holds(OLD, None);
        }
    }

    #[test]
    fn only_a_staged_loader_that_windows_left_out_counts() {
        let c = Install::new("observe");
        let store = Store::new(&c.dir.join("data"));
        for modules in [
            KEPT_OUT.replace("127488 bytes", "0 bytes"),
            format!("{KEPT_OUT}version.dll: D:\\g\\version.dll (the game's Win64 folder)\n"),
            format!("{KEPT_OUT}the running exe is NOT in the folder where version.dll was staged (x): y\n"),
        ] {
            c.session(&store, &modules);
            let mut wanted = c.wanted();
            c.select(&store, &mut wanted);
            assert_eq!(wanted, c.wanted(), "{modules}");
        }
    }

    #[test]
    fn the_session_line_names_the_loader_that_ran() {
        let c = Install::new("ran");
        assert!(ran_line(&c.dir, 100).ends_with(": none"));
        std::fs::create_dir_all(c.dir.join("Swofty")).unwrap();
        let log = c.dir.join("Swofty").join("loader.log");
        std::fs::write(&log, "swofty std native loader (KeplerAPI.dll proxy), pid 1").unwrap();
        assert!(ran_line(&c.dir, 100).ends_with("the KeplerAPI.dll stand-in"));
        std::fs::write(&log, "swofty std native loader (version.dll proxy), pid 1").unwrap();
        assert!(ran_line(&c.dir, 100).ends_with(": version.dll"));
    }

    #[test]
    fn the_games_steam_dll_is_one_the_launcher_knows() {
        assert_eq!(
            KNOWN[0],
            "80ab0fc81c601f7235831890cb57279fcb70ddf4fc18bbf0019f653c7b7bf4cc"
        );
    }

    #[test]
    fn a_stand_in_placed_by_hand_is_adopted() {
        let c = Install::new("adopt");
        let store = Store::new(&c.dir.join("data"));
        std::fs::write(c.real(), OLD).unwrap();
        std::fs::write(c.game(), OURS).unwrap();
        let mut wanted = c.wanted();
        c.select(&store, &mut wanted);
        assert!(wanted.is_empty());
        c.holds(OURS, Some(OLD));
        assert_eq!(read(&store).original, Some(sha256_bytes(OLD)));
    }

    #[test]
    fn the_dll_the_record_names_comes_back_after_the_launcher_forgets_it() {
        let c = Install::new("forgotten");
        let store = Store::new(&c.dir.join("data"));
        c.session(&store, KEPT_OUT);
        c.select(&store, &mut c.wanted());
        let record = read(&store);
        assert!(broken_with(&c.dir, &record.known(&[])).is_none());
        restore_with(&c.dir, false, &record.known(&[]));
        c.holds(OLD, None);
    }

    #[test]
    fn an_older_stand_in_is_replaced() {
        let c = Install::new("older");
        assert!(c.place(false).0);
        std::fs::write(c.game(), b"MZ swofty std native loader, an older build").unwrap();
        assert!(c.place(false).0);
        c.holds(OURS, Some(OLD));
    }

    #[test]
    fn a_stand_in_without_the_games_copy_stops_play() {
        let c = Install::new("broken");
        std::fs::write(c.game(), OURS).unwrap();
        for real in [None, Some(b"changed".as_slice()), Some(&dll()[..600])] {
            if let Some(bytes) = real {
                std::fs::write(c.real(), bytes).unwrap();
            }
            let why = broken_with(&c.dir, &c.known()).unwrap();
            assert!(why.contains("Verify the game's files"), "{why}");
        }
        std::fs::write(c.real(), dll()).unwrap();
        assert!(broken_with(&c.dir, &c.known()).is_none());
        std::fs::write(c.game(), OLD).unwrap();
        assert!(broken_with(&c.dir, &c.known()).is_none());
    }

    fn dll() -> Vec<u8> {
        let mut bytes = vec![0_u8; 1024];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&0x40_u32.to_le_bytes());
        bytes[0x40..0x44].copy_from_slice(b"PE\0\0");
        bytes[0x46..0x48].copy_from_slice(&1_u16.to_le_bytes());
        bytes[0x58 + 16..0x58 + 20].copy_from_slice(&512_u32.to_le_bytes());
        bytes[0x58 + 20..0x58 + 24].copy_from_slice(&512_u32.to_le_bytes());
        bytes
    }

    #[test]
    fn a_partly_written_dll_is_told_from_a_whole_one() {
        let whole = dll();
        assert!(!cut_short(&whole));
        for short in [&[][..], &[0; 600], &whole[..600], &whole[..0x40]] {
            assert!(cut_short(short), "{}", short.len());
        }
        assert!(!cut_short(OLD));
        assert!(!cut_short(OURS));
    }

    #[test]
    fn a_half_copied_stand_in_gives_way_to_the_games_verified_copy() {
        let c = Install::new("half-copied");
        let half = dll()[..600].to_vec();
        std::fs::write(c.real(), OLD).unwrap();
        std::fs::write(c.game(), &half).unwrap();
        assert!(broken_with(&c.dir, &c.known()).is_none());
        repair_with(&c.dir, false, &c.known());
        c.holds(OLD, None);
        std::fs::write(c.real(), b"someone's own").unwrap();
        std::fs::write(c.game(), &half).unwrap();
        repair_with(&c.dir, false, &c.known());
        c.holds(&half, Some(b"someone's own"));
        assert!(
            broken_with(&c.dir, &c.known())
                .unwrap()
                .contains("partly written")
        );
    }

    fn stood_in(tag: &str) -> (Install, Store, PathBuf) {
        let c = Install::new(tag);
        let store = Store::new(&c.dir.join("data"));
        c.session(&store, KEPT_OUT);
        c.select(&store, &mut c.wanted());
        let session = store.sessions_dir().join("20260101-000000");
        (c, store, session)
    }

    fn placed_again(c: &Install, store: &Store) -> bool {
        let mut wanted = c.wanted();
        c.select(store, &mut wanted);
        wanted.is_empty()
    }

    fn ended(c: &Install, session: &Path, ran: i64, code: Option<i32>) -> Option<String> {
        after_session_with(session, &c.dir.join("saved"), ran, code, false, false, &c.known())
    }

    fn stopped(c: &Install, session: &Path, ran: i64) -> Option<String> {
        after_session_with(session, &c.dir.join("saved"), ran, None, true, false, &c.known())
    }

    #[test]
    fn a_stopped_run_never_counts_and_one_with_the_loader_ends_the_row() {
        let (c, store, session) = stood_in("stopped");
        assert!(ended(&c, &session, 5, None).is_some());
        assert!(placed_again(&c, &store));
        assert!(stopped(&c, &session, 5).is_none());
        assert!(stopped(&c, &session, GAVE_UP_WITHIN).is_none());
        assert_eq!(read(&store).failed, 1);
        c.holds(OURS, Some(OLD));
        std::fs::write(session.join(native::NATIVE_LOG), "core").unwrap();
        assert!(stopped(&c, &session, 5).is_none());
        assert_eq!(read(&store).failed, 0);
    }

    #[test]
    fn a_strike_expires_with_a_launcher_update() {
        let (c, store, session) = stood_in("old-strike");
        assert!(ended(&c, &session, 5, None).is_some());
        let mut record = read(&store);
        record.noted_by = Some("0.0.1".to_owned());
        write(&store, &record, &mut Vec::new());
        assert!(placed_again(&c, &store));
        assert_eq!(read(&store).failed, 0);
        assert!(ended(&c, &session, 5, None).unwrap().contains("once more"));
    }

    #[test]
    fn a_stand_in_is_retired_after_two_games_in_a_row_died_without_the_loader() {
        let (c, store, session) = stood_in("gave-up");
        let told = ended(&c, &session, 5, Some(1)).unwrap();
        assert!(told.contains("tries the stand-in once more"), "{told}");
        c.holds(OLD, None);
        assert!(placed_again(&c, &store));
        assert!(ended(&c, &session, GAVE_UP_WITHIN, None).is_none());
        assert_eq!(read(&store).failed, 0);
        assert!(ended(&c, &session, 5, None).is_some());
        assert!(placed_again(&c, &store));
        std::fs::write(session.join(native::NATIVE_LOG), "core").unwrap();
        assert!(ended(&c, &session, 5, None).is_none());
        std::fs::remove_file(session.join(native::NATIVE_LOG)).unwrap();
        for _ in 0..2 {
            assert!(placed_again(&c, &store));
            assert!(ended(&c, &session, 5, None).is_some());
        }
        assert!(!placed_again(&c, &store));
        c.holds(OLD, None);
    }

    #[test]
    fn a_load_error_retires_the_stand_in_at_once_until_the_player_tries_again() {
        let (c, store, session) = stood_in("load-error");
        let told = ended(&c, &session, 5, Some(0xC000_0139_u32 as i32)).unwrap();
        assert!(
            told.contains("could not load") && told.contains("Vanilla"),
            "{told}"
        );
        assert!(!placed_again(&c, &store));
        take_out(&store, false);
        assert!(placed_again(&c, &store));
        assert!(ended(&c, &session, 5, Some(0xC000_0135_u32 as i32)).is_some());
        let mut record = read(&store);
        record.noted_by = Some("0.0.1".to_owned());
        write(&store, &record, &mut Vec::new());
        assert!(placed_again(&c, &store));
    }

    #[test]
    fn a_stand_in_swapped_in_by_hand_stays_after_it_was_retired() {
        let (c, store, session) = stood_in("hand-again");
        assert!(ended(&c, &session, 5, Some(0xC000_007B_u32 as i32)).is_some());
        std::fs::write(c.real(), OLD).unwrap();
        std::fs::write(c.game(), OURS).unwrap();
        assert!(placed_again(&c, &store));
        c.holds(OURS, Some(OLD));
    }

    #[test]
    fn a_start_that_was_never_seen_does_not_count_against_the_stand_in() {
        let (c, store, session) = stood_in("never-seen");
        for _ in 0..3 {
            let told = never_started_with(&session, &c.dir.join("saved"), 300, false, &c.known()).unwrap();
            assert!(told.contains("never saw the game start"), "{told}");
            c.holds(OLD, None);
            assert!(placed_again(&c, &store));
        }
        assert_eq!(read(&store).refused, None);
    }

    #[test]
    fn a_game_that_is_gone_does_not_refuse_the_stand_in() {
        let c = Install::new("gone");
        let store = Store::new(&c.dir.join("data"));
        c.session(&store, KEPT_OUT);
        c.select(&store, &mut c.wanted());
        std::fs::remove_dir_all(native::win64_dir(&c.dir)).unwrap();
        repair_recorded(&store, &c.dir, false, &c.known());
        assert_eq!(read(&store).refused, None);
    }

    #[test]
    fn choosing_another_game_folder_puts_the_first_one_back() {
        let c = Install::new("first-folder");
        let other = Install::new("second-folder");
        let store = Store::new(&c.dir.join("data"));
        c.session(&store, KEPT_OUT);
        c.select(&store, &mut c.wanted());
        other.select(&store, &mut other.wanted());
        c.holds(OLD, None);
        other.holds(OLD, None);
        assert_eq!(read(&store).game_dir, other.dir);
    }

    #[test]
    fn the_next_play_is_promised_only_when_it_places_the_stand_in() {
        let c = Install::new("promise");
        let store = Store::new(&c.dir.join("data"));
        c.session(&store, KEPT_OUT);
        let session = store.sessions_dir().join("20260101-000000");
        let dist = c.dir.join("dist");
        let note = |windows| next_start_note_with(&dist, &c.dir, &session, windows, &c.known());
        assert!(
            note(true)
                .unwrap()
                .contains("the next time you press Play in the launcher")
        );
        assert!(note(false).is_none());
        std::fs::write(c.real(), b"someone's own").unwrap();
        assert!(note(true).is_none());
    }

    #[test]
    fn tidying_puts_back_a_game_left_without_its_dll() {
        let c = Install::new("tidy");
        std::fs::remove_file(c.game()).unwrap();
        std::fs::write(c.real(), OLD).unwrap();
        for _ in 0..500 {
            crate::games::f1_manager_24::play::tidy_holding(
                &c.dir.join("data"),
                &Vec::new,
                Some(&c.dir),
                crate::games::f1_manager_24::Place::Mods,
                false,
            );
            if c.game().is_file() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        c.holds(OLD, None);
    }

    #[test]
    fn a_second_process_waits_for_the_first() {
        let c = Install::new("two");
        assert!(c.place(false).0);
        let held = lock(&c.dir).unwrap();
        let (dir, known) = (c.dir.clone(), c.known.clone());
        let other = std::thread::spawn(move || {
            let known: Vec<&str> = known.iter().map(String::as_str).collect();
            restore_with(&dir, false, &known)
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!other.is_finished());
        c.holds(OURS, Some(OLD));
        drop(held);
        other.join().unwrap();
        c.holds(OLD, None);
    }
}
