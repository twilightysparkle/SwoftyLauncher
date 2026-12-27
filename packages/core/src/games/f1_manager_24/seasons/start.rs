use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use super::{advance, dates, history, juniors, shift};
use crate::games::f1_manager_24::build::careers::TABLE as MARKER;
use crate::games::f1_manager_24::career::db::Db;
use crate::games::f1_manager_24::career::describe;
use crate::games::f1_manager_24::saves::{self, Save};
use crate::{Error, Result, io_err};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Races {
    Total,
    NoSprints,
}

pub const RACES_IN_SEASON: Races = Races::Total;

pub fn races_in_season(db: &Db, rule: Races) -> Result<i64> {
    let which = match rule {
        Races::Total => "",
        Races::NoSprints => " AND WeekendType <> 1",
    };
    db.conn
        .query_row(
            &format!(
                "SELECT count(*) FROM Races WHERE SeasonID = (SELECT CurrentSeason FROM Player_State){which}"
            ),
            [],
            |r| r.get(0),
        )
        .map_err(|e| Error::Other(format!("season rewrite: {e}")))
}

#[cfg(not(test))]
const COMPLETE_WAIT: std::time::Duration = std::time::Duration::from_secs(15);
#[cfg(not(test))]
const COMPLETE_POLL: std::time::Duration = std::time::Duration::from_secs(1);
#[cfg(test)]
const COMPLETE_WAIT: std::time::Duration = std::time::Duration::from_millis(30);
#[cfg(test)]
const COMPLETE_POLL: std::time::Duration = std::time::Duration::from_millis(5);

fn file_print(path: &Path) -> Option<(u64, Option<std::time::SystemTime>)> {
    std::fs::metadata(path).ok().map(|m| (m.len(), m.modified().ok()))
}

fn incomplete(path: &Path) -> std::result::Result<Save, String> {
    let save = match saves::read(path) {
        Ok(save) => save,
        Err(e) => return Err(format!("the file can't be read yet ({e})")),
    };
    if save.db.is_empty() {
        return Err("its main career database is empty".into());
    }
    match Db::open(&save.db) {
        Ok(db) => {
            let has: i64 = db
                .conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'Player_State'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            match has {
                0 => Err("its career database has no Player_State table".into()),
                _ => Ok(save),
            }
        }
        Err(e) => Err(format!("its career database can't be opened ({e})")),
    }
}

pub(super) fn wait_complete(
    path: &Path,
    wait: std::time::Duration,
    poll: std::time::Duration,
) -> Result<Save> {
    let name = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let until = std::time::Instant::now() + wait;
    loop {
        let before = file_print(path);
        std::thread::sleep(poll);
        let after = file_print(path);
        let why = if before.is_none() || before != after {
            "the game is still writing it".to_string()
        } else {
            match incomplete(path) {
                Ok(save) => return Ok(save),
                Err(why) => why,
            }
        };
        if std::time::Instant::now() >= until {
            return Err(Error::Other(format!(
                "The career save {name} is not finished: {why}. Your save is untouched. Open the game, load this career, save once, close the game and press Play again."
            )));
        }
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Started {
    pub career: String,
    pub year: i64,
    pub day: i64,
    pub races: i64,
    pub backup: PathBuf,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub repairs: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

#[cfg(not(test))]
const REREAD_WAIT: std::time::Duration = std::time::Duration::from_secs(2);
#[cfg(test)]
const REREAD_WAIT: std::time::Duration = std::time::Duration::from_millis(20);
#[cfg(not(test))]
const REREAD_GAP: std::time::Duration = std::time::Duration::from_millis(500);
#[cfg(test)]
const REREAD_GAP: std::time::Duration = std::time::Duration::from_millis(5);

pub(super) struct Recheck<'a> {
    pub game: &'a dyn Fn() -> Vec<u32>,
    pub reverted: &'a mut dyn FnMut() -> Result<bool>,
    pub print: &'a dyn Fn() -> Option<(u64, u64)>,
    pub redo: &'a mut dyn FnMut() -> Result<()>,
}

fn pids(pids: &[u32]) -> String {
    if pids.is_empty() {
        "the game is not running".into()
    } else {
        format!(
            "the game is running (pid {})",
            pids.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")
        )
    }
}

pub(super) fn recheck(
    wait: std::time::Duration,
    gap: std::time::Duration,
    r: Recheck,
) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    std::thread::sleep(wait);
    notes.push(format!(
        "re-read {} ms after the write: {}",
        wait.as_millis(),
        pids(&(r.game)())
    ));
    if !(r.reverted)()? {
        notes.push("the save still holds the season".into());
        return Ok(notes);
    }
    let first = (r.print)();
    std::thread::sleep(gap);
    if (r.print)() != first {
        return Err(Error::Other(format!(
            "the save went back to the stock career after it was written and something is still writing it ({}). Your save was not overwritten again; close the game, then press Play again",
            pids(&(r.game)())
        )));
    }
    notes.push(format!(
        "the save reverted to the stock career after the write and is no longer changing ({}), writing the season once more",
        pids(&(r.game)())
    ));
    (r.redo)()?;
    std::thread::sleep(wait);
    if (r.reverted)()? {
        return Err(Error::Other(format!(
            "the save went back to the stock career twice ({}). Close the game, then press Play again",
            pids(&(r.game)())
        )));
    }
    notes.push("the second write held".into());
    Ok(notes)
}

fn print_of(path: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(path).ok()?;
    let t = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos() as u64;
    Some((t, m.len()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Of {
    pub career: String,
    pub year: i64,
}

pub fn career_of(save: &Save) -> Result<Of> {
    let db = Db::open(&save.db)?;
    let has: i64 = db
        .conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [MARKER],
            |r| r.get(0),
        )
        .map_err(|e| Error::Other(format!("the save's database: {e}")))?;
    let marker = |key: &str| -> Result<Option<String>> {
        if has == 0 {
            return Ok(None);
        }
        match db.conn.query_row(
            &format!("SELECT Value FROM {MARKER} WHERE Key = ?1"),
            [key],
            |r| r.get::<_, Option<String>>(0),
        ) {
            Ok(v) => Ok(v),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(Error::Other(format!("the save's career marker: {e}"))),
        }
    };
    let season: i64 = db
        .conn
        .query_row("SELECT CurrentSeason FROM Player_State", [], |r| {
            r.get::<_, Option<i64>>(0)
        })
        .ok()
        .flatten()
        .unwrap_or_default();
    Ok(match marker("career")? {
        Some(career) => Of {
            year: marker("year")?.and_then(|y| y.parse().ok()).unwrap_or(season),
            career,
        },
        None => Of {
            career: "stock".into(),
            year: season,
        },
    })
}

pub fn already(path: &Path, career_ids: &[&str]) -> Option<Started> {
    let save = saves::read(path).ok()?;
    let of = career_of(&save).ok()?;
    if !career_ids.contains(&of.career.as_str()) {
        return None;
    }
    let db = Db::open(&save.db).ok()?;
    Some(Started {
        career: of.career,
        year: of.year,
        day: save.meta()?.day,
        races: races_in_season(&db, RACES_IN_SEASON).ok()?,
        backup: backup_path(path),
        repairs: Vec::new(),
        notes: Vec::new(),
    })
}

pub(super) fn temp(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "swofty-f1m-{tag}-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

pub fn backup_path(save: &Path) -> PathBuf {
    let name = save
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    save.with_file_name(format!("{name}.swofty-pre-start"))
}

pub fn rewrite_save(save: &Save, season: &Path, volta: &[u8], created: &str) -> Result<(Save, shift::Done)> {
    let db = Db::open(&save.db)?;
    let volta_path = temp("volta");
    std::fs::write(&volta_path, volta).map_err(io_err(&volta_path))?;
    let done = shift::rewrite(&db, season, &volta_path, created);
    std::fs::remove_file(&volta_path).ok();
    let done = done?;
    let bytes = db.bytes()?;
    let mut out = save.clone();
    out.db = bytes.clone();
    out.older[0] = bytes;
    refresh(&db, &mut out)?;
    Ok((out, done))
}

pub(super) fn refresh(db: &Db, out: &mut Save) -> Result<()> {
    describe(db, out)?;
    let counted = races_in_season(db, RACES_IN_SEASON)?;
    if let Ok(n) = i8::try_from(counted) {
        out.set_meta(
            "RacesInSeason",
            crate::games::f1_manager_24::saves::gvas::Value::Int8(n),
        );
    }
    out.mirror_meta();
    Ok(())
}

fn rewrite_marked(
    root: &Path,
    save: &Save,
    season: &Path,
    volta: &[u8],
    created: &str,
) -> Result<(Save, shift::Done)> {
    let (mut out, done) = rewrite_save(save, season, volta, created)?;
    advance::mark_start(root, &mut out, done.year)?;
    Ok((out, done))
}

/// Rewrites the fresh stock career in the save at `path` into the season of the career type whose database is
/// `season` (`volta` is the player's own Volta bytes): copies the save to `<name>.swofty-pre-start` beside it, rewrites
/// db1 and db2 to the season (db3 stays empty), sets the `Swofty_Career` marker, brings the header's two
/// descriptions and checksums up to date, and restores the copy on any failure. `root` is the data folder (its
/// save backups). A save that already has a career type is refused.
pub fn start(root: &Path, path: &Path, season: &Path, volta: &[u8]) -> Result<Started> {
    let save = wait_complete(path, COMPLETE_WAIT, COMPLETE_POLL)?;
    if career_of(&save)?.career != "stock" {
        return Err(Error::Other(format!(
            "{} already has a career type",
            path.display()
        )));
    }
    let backup = backup_path(path);
    std::fs::copy(path, &backup).map_err(io_err(&backup))?;
    let restore = |e: Error| {
        std::fs::copy(&backup, path).ok();
        e
    };
    let (rewritten, done) =
        rewrite_marked(root, &save, season, volta, &dates::iso(crate::time::now_secs())).map_err(&restore)?;
    saves::write(root, path, &rewritten).map_err(&restore)?;
    let check = || -> Result<()> {
        let back = saves::read(path)?;
        let of = career_of(&back)?;
        let meta = back
            .meta()
            .ok_or_else(|| Error::Other("the rewritten save has no description".into()))?;
        let mut off = Vec::new();
        if of.career != done.career {
            off.push(format!("career {} for {}", of.career, done.career));
        }
        if of.year != done.year {
            off.push(format!("year {} for {}", of.year, done.year));
        }
        if meta.day != done.day {
            off.push(format!("header day {} for {}", meta.day, done.day));
        }
        if !off.is_empty() {
            return Err(Error::Other(format!(
                "the rewritten save doesn't read back as the season ({})",
                off.join(", ")
            )));
        }
        Ok(())
    };
    check().map_err(&restore)?;
    let mut redo = || -> Result<()> {
        let again = saves::read(path)?;
        let (bytes, _) = rewrite_marked(root, &again, season, volta, &dates::iso(crate::time::now_secs()))?;
        saves::write(root, path, &bytes)?;
        check()
    };
    let notes = recheck(
        REREAD_WAIT,
        REREAD_GAP,
        Recheck {
            game: &|| super::super::play::running().into_iter().map(|r| r.pid).collect(),
            reverted: &mut || Ok(career_of(&saves::read(path)?)?.career == "stock"),
            print: &|| print_of(path),
            redo: &mut redo,
        },
    )?;
    Ok(Started {
        career: done.career,
        year: done.year,
        day: done.day,
        races: done.races,
        backup,
        repairs: done.repairs,
        notes,
    })
}

#[derive(Debug)]
pub struct Released {
    pub changed: bool,
    pub backup: Option<PathBuf>,
}

pub fn release_backup(save: &Path) -> PathBuf {
    let name = save
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    save.with_file_name(format!("{name}.swofty-pre-release"))
}

pub fn release(root: &Path, path: &Path, fresh_only: bool) -> Result<Released> {
    release_while(root, path, fresh_only, &|| false)
}

fn release_while(root: &Path, path: &Path, fresh_only: bool, running: &dyn Fn() -> bool) -> Result<Released> {
    let (mut save, held) = saves::read_held(path)?;
    let mut changed = false;
    let mut released = |bytes: &mut Vec<u8>| -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let db = Db::open(bytes)?;
        if shift::release_tutorial(&db.conn, fresh_only)? {
            *bytes = db.bytes()?;
            changed = true;
        }
        Ok(())
    };
    released(&mut save.db)?;
    for older in &mut save.older {
        released(older)?;
    }
    if !changed {
        return Ok(Released {
            changed: false,
            backup: None,
        });
    }
    let backup = release_backup(path);
    saves::write_repair(root, path, &save, &held, &backup, running)?;
    let check = || -> Result<()> {
        let back = saves::read(path)?;
        let db = Db::open(&back.db)?;
        if shift::release_tutorial(&db.conn, fresh_only)? {
            return Err(Error::Other("the tutorial is still on after the repair".into()));
        }
        Ok(())
    };
    check().inspect_err(|_| {
        saves::restore(&backup, path).ok();
    })?;
    Ok(Released {
        changed: true,
        backup: Some(backup),
    })
}

/// The repairs of a room's session start: it can put the room's career into a slot, and has already written down
/// `autosave.sav` to put back after the session, so that one is left as it is.
pub fn repair_slots(
    root: &Path,
    saves_dir: &Path,
    running: &dyn Fn() -> bool,
) -> (Option<String>, Option<String>, Vec<String>) {
    let (repaired, log) = repair_listed(root, slots(saves_dir), running);
    (repaired, release_listed(root, slots(saves_dir), running), log)
}

fn slots(saves_dir: &Path) -> Vec<saves::Listed> {
    let mut listed = saves::list(saves_dir);
    listed.retain(|s| !s.name.eq_ignore_ascii_case("autosave"));
    listed
}

pub fn release_stuck(root: &Path, saves_dir: &Path, running: &dyn Fn() -> bool) -> Option<String> {
    release_listed(root, saves::list(saves_dir), running)
}

fn release_listed(root: &Path, listed: Vec<saves::Listed>, running: &dyn Fn() -> bool) -> Option<String> {
    if running() {
        return None;
    }
    let mut freed: Vec<(String, PathBuf)> = Vec::new();
    for save in listed {
        let Some(read) = saves::read(&save.path).ok() else {
            continue;
        };
        if career_of(&read).ok().is_none_or(|of| of.career == "stock") {
            continue;
        }
        let released = release_while(root, &save.path, true, running);
        if let Some(backup) = released.ok().and_then(|r| r.backup) {
            freed.push((save.name.clone(), backup));
        }
    }
    (!freed.is_empty()).then(|| {
        format!(
            "Turned off the first-time tutorial that was stuck in {}. Each save before is kept next to it as .swofty-pre-release.",
            freed.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ")
        )
    })
}

pub fn repair_feeder(root: &Path, path: &Path) -> Result<bool> {
    repair_feeder_noted(
        root,
        path,
        &saves::game_running,
        &mut Vec::new(),
        &mut Vec::new(),
        &mut Vec::new(),
    )
}

fn quick_check(db: &Db) -> Result<String> {
    db.conn
        .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
        .map_err(|e| Error::Other(format!("the career's database doesn't check: {e}")))
}

fn repair_feeder_noted(
    root: &Path,
    path: &Path,
    running: &dyn Fn() -> bool,
    skipped: &mut Vec<String>,
    done: &mut Vec<&'static str>,
    facts: &mut Vec<String>,
) -> Result<bool> {
    let (mut save, held) = saves::read_held(path)?;
    let mut changed = false;
    let mut ran: Vec<&'static str> = Vec::new();
    let packs = advance::built_packs(root);
    let mut fixed = |bytes: &mut Vec<u8>, facts: &mut Vec<String>| -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let db = Db::open(bytes)?;
        let sound = quick_check(&db)?;
        let mut mended = shift::repair_save_facts(&db.conn, skipped, &mut ran, facts)?;
        match history::repair(&db.conn, &packs) {
            Ok(0) => {}
            Ok(n) => {
                ran.push(history::PREVIOUS_STANDINGS);
                mended += n;
                facts.extend(history::summary(&db.conn)?);
            }
            Err(e) => skipped.push(format!("{}: {e}", history::PREVIOUS_STANDINGS)),
        }
        if mended > 0 {
            if sound == "ok" && quick_check(&db)? != "ok" {
                return Err(Error::Other(
                    "the repaired database fails its integrity check".into(),
                ));
            }
            *bytes = db.bytes()?;
            changed = true;
        }
        Ok(())
    };
    fixed(&mut save.db, facts)?;
    for older in &mut save.older {
        fixed(older, &mut Vec::new())?;
    }
    if !changed {
        return Ok(false);
    }
    let backup = path.with_file_name(format!(
        "{}.swofty-pre-feeder",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    ));
    saves::write_repair(root, path, &save, &held, &backup, running)?;
    ran.dedup();
    for what in ran {
        if !done.contains(&what) {
            done.push(what);
        }
    }
    Ok(true)
}

pub fn repair_before_share(root: &Path, path: &Path) -> Result<bool> {
    repair_before_share_while(root, path, &saves::game_running)
}

pub(super) fn repair_before_share_while(
    root: &Path,
    path: &Path,
    running: &dyn Fn() -> bool,
) -> Result<bool> {
    let (mut save, held) = saves::read_held(path)?;
    let mut changed = false;
    let mut told = Vec::new();
    for bytes in std::iter::once(&mut save.db).chain(&mut save.older) {
        if bytes.is_empty() {
            continue;
        }
        let db = Db::open(bytes)?;
        let repaired = super::figures::repair(&db.conn)?
            + super::engineers::repair_told(&db.conn, &mut told)?
            + super::allocation::repair_told(&db.conn, &mut told)?
            + cadillac_rows(&db.conn, &mut told)?;
        if repaired > 0 {
            *bytes = db.bytes()?;
            changed = true;
        }
    }
    if changed {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let backup = path.with_file_name(format!("{name}.swofty-pre-figures"));
        saves::write_repair(root, path, &save, &held, &backup, running)?;
        told.dedup();
        for line in told {
            eprintln!("swofty-core: {name}: {line}");
        }
    }
    Ok(changed)
}

/// A repair that fails is told and left out, so it never keeps a room from opening.
fn cadillac_rows(conn: &rusqlite::Connection, told: &mut Vec<String>) -> Result<usize> {
    let mut seen = Vec::new();
    let mut left = Vec::new();
    let n = shift::guarded(conn, super::cadillac::NAME, &mut left, |c| {
        super::cadillac::repair(c, &mut seen)
    })?;
    if left.is_empty() {
        told.extend(seen);
    }
    told.extend(left);
    Ok(n)
}

/// What [`repair_listed`] calls [`repair_juniors`].
const JUNIORS: &str = "junior standings trigger";

/// Replaces the season packs' broken junior trigger in every database of the save at `path` (see [`juniors`]), the
/// save before kept next to it as `.swofty-pre-trigger`.
pub(super) fn repair_juniors(root: &Path, path: &Path, running: &dyn Fn() -> bool) -> Result<bool> {
    let (mut save, held) = saves::read_held(path)?;
    let mut changed = false;
    for bytes in std::iter::once(&mut save.db).chain(&mut save.older) {
        if !juniors::may_hold(bytes) {
            continue;
        }
        let db = Db::open(bytes)?;
        if !juniors::is_broken(&db.conn)? {
            continue;
        }
        let sound = quick_check(&db)?;
        juniors::mend(&db.conn)?;
        if sound == "ok" && quick_check(&db)? != "ok" {
            return Err(Error::Other(
                "the repaired database fails its integrity check".into(),
            ));
        }
        *bytes = db.bytes()?;
        changed = true;
    }
    if changed {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut backup = path.with_file_name(format!("{name}.swofty-pre-trigger"));
        let mut n = 1;
        while backup.exists() {
            n += 1;
            backup = path.with_file_name(format!("{name}.swofty-pre-trigger-{n}"));
        }
        saves::write_repair(root, path, &save, &held, &backup, running)?;
    }
    Ok(changed)
}

pub fn repair_feeder_all(
    root: &Path,
    saves_dir: &Path,
    running: &dyn Fn() -> bool,
) -> (Option<String>, Vec<String>) {
    repair_listed(root, saves::list(saves_dir), running)
}

fn repair_listed(
    root: &Path,
    listed: Vec<saves::Listed>,
    running: &dyn Fn() -> bool,
) -> (Option<String>, Vec<String>) {
    if running() {
        return (
            None,
            vec!["F1 Manager 2024 is running, so its saves were left alone".into()],
        );
    }
    let mut skipped: Vec<String> = Vec::new();
    let mut by_repair: Vec<(&'static str, Vec<String>)> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut mended = Vec::new();
    for s in &listed {
        match repair_juniors(root, &s.path, running) {
            Ok(true) => mended.push(s.name.clone()),
            Ok(false) => {}
            Err(_) if saves::read(&s.path).is_err() => {}
            Err(e) => skipped.push(format!(
                "{}: the junior line-ups' rule was not repaired, left as it was ({e})",
                s.name
            )),
        }
    }
    if !mended.is_empty() {
        by_repair.push((JUNIORS, mended));
    }
    let packs = advance::built_packs(root);
    for (s, of) in listed.into_iter().filter_map(|s| {
        let of = saves::read(&s.path).ok().and_then(|r| career_of(&r).ok())?;
        (of.career != "stock").then_some((s, of))
    }) {
        let mut notes = Vec::new();
        let mut done = Vec::new();
        let mut facts = Vec::new();
        match advance::advance_save_while(root, &s.path, &packs, running) {
            Ok(advance::Outcome::Applied(_)) => done.push(advance::ADVANCED),
            Ok(advance::Outcome::Left(why)) => skipped.push(format!("{}: {why}", s.name)),
            Ok(advance::Outcome::Nothing) => {}
            Err(e) => skipped.push(format!(
                "{}: the next season was not applied, left as it was ({e})",
                s.name
            )),
        }
        let saved = repair_feeder_noted(root, &s.path, running, &mut notes, &mut done, &mut facts);
        seen.push(format!("{} ({}): {}", s.name, of.career, facts.join(" | ")));
        skipped.extend(notes.into_iter().map(|why| format!("{}: {why}", s.name)));
        if let Err(e) = saved {
            skipped.push(format!("{}: not saved, left as it was ({e})", s.name));
            continue;
        }
        for what in done {
            match by_repair.iter_mut().find(|(w, _)| *w == what) {
                Some((_, names)) => names.push(s.name.clone()),
                None => by_repair.push((what, vec![s.name.clone()])),
            }
        }
    }
    (
        repair_notice(&by_repair, &skipped),
        seen.into_iter().map(|line| format!("checked {line}")).collect(),
    )
}

pub(super) fn repair_notice(by_repair: &[(&'static str, Vec<String>)], skipped: &[String]) -> Option<String> {
    let describe = |what: &str| match what {
        advance::ADVANCED => {
            "moved the career into the new season: its real teams, line-ups, ratings, car pace, calendar and rules for the year the game just rolled into"
        }
        JUNIORS => {
            "replaced a rule from the season's Formula 2 and 3 line-ups that the game can't read, so the career opens again instead of closing the game. Each save before is kept next to it as .swofty-pre-trigger"
        }
        history::PREVIOUS_STANDINGS => {
            "put the real championship results of the season before your career back, in place of a table with no points and the wrong champion"
        }
        shift::FEEDER => {
            "gave last season's Formula 2 and 3 standings their positions, so the scouting email on 21 April and 13 September no longer hangs the game"
        }
        shift::ENGAGEMENT => {
            "moved the sponsor engagement start off the first of the month and gave you its engagement lock, so the Continue button on 1 April no longer hangs the game"
        }
        super::second_season::NAME => {
            "gave the 2021 season of a 2020 career its own calendar, 17 races from March, in place of the short one from 2020 that started in July"
        }
        super::second_season::LATER => {
            "set a 2020 career to get 17 races from March in the seasons after 2020, in place of the short 2020 calendar"
        }
        shift::REALIGN => "lined the pre-season testing and sponsor selection up with the calendar",
        shift::CADILLAC => {
            "put Bottas and Perez back in the two Cadillac seats and took the other driver out of them and out of the standings"
        }
        shift::CADILLAC_GAPS => {
            "filled in the Cadillac pit crew standings, team colours and chassis design effects the game reads during a race, so the car is no longer black with no track map dot"
        }
        super::cadillac::NAME => {
            "gave Cadillac the pit crew stats, headquarters buildings and pit crew training plan the 2026 season had left out"
        }
        shift::FEEDER_SEASON => {
            "gave this season's Formula 2 and 3 drivers the standings the season rollover did not create, so the game no longer crashes advancing after the second Formula 2 round or on the April scouting email"
        }
        shift::FEEDER_EXPIRED => {
            "took drivers whose Formula 2 or 3 contract had run out before this season off seats that another driver has now, so Formula 2 and 3 should no longer race with too many cars. Results already saved are not changed"
        }
        shift::FEEDER_DUPLICATES => {
            "gave the Formula 2 and 3 seats that the season rollover filled with one driver again and again their own drivers, so the game no longer crashes when the next day or the first Formula 3 weekend starts. If the game rolls into 2027 during a session, close it and press Play again to repair the save"
        }
        shift::FIGURES => {
            "recalculated the parts' engine power and downforce figures from their scores, which the season start had left wrong for some teams, so the order of the cars on track can change: some teams may now be faster or slower than before"
        }
        shift::DESIGN_SCREEN => {
            "corrected what the design screen shows for the parts your season started with, so it matches the scores the race uses. The cars are as fast as before"
        }
        shift::ENGINEERS => {
            "paired each driver with the race engineer of their seat again, which the start of a Create a Team career had broken, so your race engineer seats no longer show as vacant"
        }
        super::bonuses::NAME => {
            "made sponsor bonuses end with their deals and removed any the game had left running, which piled up into far too much staff experience and very slow days"
        }
        shift::ALLOCATION => {
            "removed the unused spare power unit parts above the season's limit, so fitting your cars no longer warns of a grid penalty"
        }
        shift::STAT_ROLES => {
            "removed the stats of another job that a driver had been given, which could crash the game after a race"
        }
        shift::SEAT_STANDINGS => {
            "gave the drivers who had a race seat but no championship standings row one, so the game no longer crashes when a race starts"
        }
        _ => {
            "gave the Alpine and Aston Martin cars the power units the 2026 season expects, so a missing engine, ERS or gearbox no longer blocks the game"
        }
    };
    let mut notice = by_repair
        .iter()
        .map(|(what, names)| format!("Repaired {}: {}.", names.join(", "), describe(what)))
        .collect::<Vec<_>>()
        .join(" ");
    if !skipped.is_empty() {
        notice.push_str(&format!(
            " Could not finish every repair ({}).",
            skipped.join("; ")
        ));
    }
    let notice = notice.trim().to_owned();
    (!notice.is_empty()).then_some(notice)
}
