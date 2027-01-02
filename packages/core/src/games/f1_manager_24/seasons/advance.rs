use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{Connection, OptionalExtension};
use serde_json::{Map, Value, json};

use super::shift::{JUNIOR_TRIGGERS, columns, exists, fk_violations, one, sql, tables};
use super::start::refresh;
use super::{custom_team, dates, figures, juniors};
use crate::games::f1_manager_24::addons::{Store, option_records};
use crate::games::f1_manager_24::build::addons::{Folder, OnAddon, Source};
use crate::games::f1_manager_24::build::careers;
use crate::games::f1_manager_24::build::stock::Stock;
use crate::games::f1_manager_24::build::{self, careers::TABLE as MARKER};
use crate::games::f1_manager_24::career::db::{Db, quote};
use crate::games::f1_manager_24::saves::{self, Save};
use crate::games::f1_manager_24::volta;
use crate::{Error, Result, io_err};

pub const ADDON: &str = "swofty.f1m-progressive";
pub const ROW: &str = "progressive";
pub const ADVANCED: &str = "advance";

const OPTION: &str = "progressive";
const END_YEAR: &str = "end_year";
const DEFAULT_END: i64 = 2026;
/// The game's own season. No season pack is made for it: its data is the database the packs are built from.
pub const STOCK_YEAR: i64 = 2024;

#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    pub year: i64,
    pub from: i64,
    pub settings: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    Nothing,
    Refused(String),
    Due(Due),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    Applied(i64),
    Left(String),
}

pub fn marker_of(save: &Save) -> Option<Value> {
    let db = Db::open(&save.db).ok()?;
    if !exists(&db.conn, "main", MARKER).ok()? {
        return None;
    }
    serde_json::from_str(&row(&db.conn, ROW).ok()??).ok()
}

pub fn season_id(year: i64) -> String {
    format!("swofty.f1m-seasons-{year}/{year}")
}

fn row(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            &format!("SELECT Value FROM main.{MARKER} WHERE Key = ?1"),
            [key],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map_err(sql)?
        .flatten())
}

fn year_setting(settings: &Map<String, Value>, key: &str) -> Option<i64> {
    // A slider's value is saved as a decimal, `2025.0`.
    let year = match settings.get(key)? {
        Value::String(s) => s.parse::<f64>().ok()?,
        Value::Number(n) => n.as_f64()?,
        _ => return None,
    };
    (year.fract() == 0.0).then_some(year as i64)
}

pub fn look(conn: &Connection) -> Result<Look> {
    if !exists(conn, "main", MARKER)? {
        return Ok(Look::Nothing);
    }
    let Some(text) = row(conn, ROW)? else {
        return Ok(Look::Nothing);
    };
    let marker: Value = serde_json::from_str(&text)
        .map_err(|e| Error::Other(format!("the career's {ROW} marker is not JSON: {e}")))?;
    let settings = marker
        .get("settings")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let year: i64 = row(conn, "year")?
        .and_then(|y| y.parse().ok())
        .unwrap_or_default();
    let season = one(conn, "SELECT CurrentSeason FROM main.Player_State")?;
    let end = year_setting(&settings, END_YEAR).unwrap_or(DEFAULT_END);
    if season <= year || season > end {
        return Ok(Look::Nothing);
    }
    let played = one(
        conn,
        &format!("SELECT count(*) FROM main.Races WHERE SeasonID = {season} AND State <> 0"),
    )?;
    if played > 0 {
        return Ok(Look::Refused(format!(
            "{played} round(s) of {season} are already played, so the {season} season is not applied and the save stays as the game made it"
        )));
    }
    let from = marker
        .get("applied")
        .and_then(Value::as_i64)
        .filter(|a| *a > 0)
        .unwrap_or(year);
    Ok(Look::Due(Due {
        year: season,
        from,
        settings,
    }))
}

const CTX: &str = include_str!("advance_00_ctx.sql");
pub(super) const IDENTITY: &str = include_str!("advance_10_identity.sql");
const ALIGN: &str = include_str!("advance_05_align.sql");
const STAFF: &str = include_str!("advance_20_staff.sql");
pub(super) const MARKET: &str = include_str!("advance_30_market.sql");
pub(super) const LISTED: &str = include_str!("advance_33_juniors_listed.sql");
pub(super) const DUE: &str = include_str!("advance_34_juniors_due.sql");
pub(super) const REHIDE: &str = include_str!("advance_38_juniors_rehide.sql");
pub(super) const VISIBLE: &str = include_str!("advance_35_juniors_visible.sql");
pub(super) const FEEDER_GRID: &str = include_str!("advance_36_feeder_grid.sql");
pub(super) const FEEDER_STANDINGS: &str = include_str!("advance_37_feeder_standings.sql");
pub(super) const SEASON_STAFF: &str = include_str!("advance_85_season_staff.sql");
pub(super) const FEEDER_STALE: &str =
    "INSERT OR REPLACE INTO main.Swofty_Career (Key, Value) VALUES ('feeder_stale', '1')";
const RATINGS: &str = include_str!("advance_40_ratings.sql");
pub(super) const PACE: &str = include_str!("advance_50_pace.sql");
pub(super) const PACE_DELTA: &str = include_str!("advance_52_pace_delta.sql");
pub(super) const YOUR_CAR: &str = include_str!("advance_55_your_car.sql");
const REGS: &str = include_str!("advance_60_regs.sql");
const CALENDAR: &str = include_str!("advance_70_calendar.sql");
const CALENDAR_EXTRA: &str = include_str!("advance_71_calendar_extra.sql");
pub(super) const FEEDER_WEEKENDS: &str = include_str!("advance_72_feeder_weekends.sql");
const STANDINGS: &str = include_str!("advance_80_standings.sql");
#[cfg(test)]
pub(super) const CTX_STEP: &str = CTX;
#[cfg(test)]
pub(super) const STAFF_STEP: &str = STAFF;
pub(super) const MARKER_STEP: &str = include_str!("advance_90_marker.sql");

const DEFAULTS: &[(&str, &str)] = &[
    ("market", "real"),
    ("ratings", "real"),
    ("pace", "real"),
    ("regs", "real"),
    ("calendar", "real"),
    ("my_drivers", "keep"),
    ("your_car", "carry"),
];

fn setting(due: &Due, key: &str) -> String {
    match due.settings.get(key) {
        Some(Value::String(s)) => s.clone(),
        _ => DEFAULTS
            .iter()
            .find(|d| d.0 == key)
            .map(|d| d.1.to_owned())
            .unwrap_or_default(),
    }
}

const ID_COLUMNS: &[&str] = &[
    "StaffID",
    "DriverID",
    "RaceEngineerID",
    "RivalID",
    "CurrentHolder",
    "FastestLapDriverID",
];
const ID_OFFSET: i64 = 1_000_000_000;

const JUNIOR_LIST: &str = "Custom_SW_Juniors";

fn has_juniors(conn: &Connection) -> Result<bool> {
    Ok(exists(conn, "s", JUNIOR_LIST)?
        || one(
            conn,
            &format!(
                "SELECT count(*) FROM s.Swofty_Career WHERE Key = 'year' \
                 AND (CAST(Value AS INTEGER) = {STOCK_YEAR} OR CAST(Value AS INTEGER) >= 2026)"
            ),
        )? > 0)
}

fn feeder_raced(conn: &Connection, year: i64) -> Result<bool> {
    for table in [
        "Races_FeatureRaceResults",
        "Races_SprintResults",
        "Races_QualifyingResults",
    ] {
        if exists(conn, "main", table)?
            && one(
                conn,
                &format!(
                    "SELECT count(*) FROM main.{table} WHERE SeasonID = {year} AND RaceFormula IN (2, 3)"
                ),
            )? > 0
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn align(conn: &Connection) -> Result<Vec<(i64, i64)>> {
    for schema in ["main", "s", "v"] {
        if !exists(conn, schema, "Staff_BasicData")? {
            return Ok(Vec::new());
        }
    }
    conn.execute_batch(ALIGN).map_err(sql)?;
    let moved = conn
        .prepare("SELECT old, new FROM temp._renum WHERE old IN (SELECT StaffID FROM main.Staff_BasicData) ORDER BY old")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    for (schema, map) in [("s", "temp._renum"), ("v", "temp._renum_v")] {
        for table in tables(conn, schema)? {
            for (column, _) in columns(conn, schema, &table)? {
                if !ID_COLUMNS.contains(&column.as_str()) {
                    continue;
                }
                let (t, c) = (quote(&table), quote(&column));
                conn.execute_batch(&format!(
                    "UPDATE {schema}.{t} SET {c} = {ID_OFFSET} + (SELECT new FROM {map} WHERE old = {c}) WHERE {c} IN (SELECT old FROM {map}); \
                     UPDATE {schema}.{t} SET {c} = {c} - {ID_OFFSET} WHERE {c} >= {ID_OFFSET}"
                ))
                .map_err(sql)?;
            }
        }
    }
    conn.execute_batch("DROP TABLE temp._renum; DROP TABLE temp._renum_v")
        .map_err(sql)?;
    Ok(moved)
}

pub fn policy(conn: &Connection, due: &Due) -> Result<Vec<&'static str>> {
    let is = |key: &str, want: &str| setting(due, key) == want;
    let juniors = has_juniors(conn)?;
    let raced = feeder_raced(conn, due.year)?;
    let mut steps = vec![CTX, IDENTITY];
    if is("market", "real") || juniors {
        steps.push(STAFF);
    }
    let listed = exists(conn, "s", JUNIOR_LIST)?;
    if listed {
        steps.push(LISTED);
    }
    if is("market", "real") {
        steps.push(MARKET);
    }
    if juniors {
        // The game's own season has no list to hold back by, so only a career that already holds one has juniors due.
        if listed || due.year != STOCK_YEAR || exists(conn, "main", JUNIOR_LIST)? {
            steps.push(DUE);
        }
        if !listed {
            steps.push(VISIBLE);
        }
        if raced {
            steps.push(FEEDER_STALE);
        } else {
            steps.extend([FEEDER_GRID, FEEDER_STANDINGS]);
        }
    }
    if listed {
        steps.push(REHIDE);
    }
    if is("ratings", "real") {
        steps.push(RATINGS);
    }
    match setting(due, "pace").as_str() {
        "real" => steps.push(PACE),
        "delta" => steps.push(PACE_DELTA),
        _ => {}
    }
    if is("your_car", "follow") {
        steps.push(YOUR_CAR);
    }
    if is("regs", "real") {
        steps.push(REGS);
    }
    if is("calendar", "real") {
        steps.push(CALENDAR);
        if exists(conn, "s", "Swofty_Calendar_Extra")? {
            steps.push(CALENDAR_EXTRA);
        }
        if !raced {
            steps.push(FEEDER_WEEKENDS);
        }
    }
    if is("market", "real") || is("calendar", "real") {
        steps.push(STANDINGS);
    }
    if exists(conn, "main", "Custom_SW_SeasonStaff")? {
        steps.push(SEASON_STAFF);
    }
    steps.push(MARKER_STEP);
    Ok(steps)
}

fn carry_junior_triggers(conn: &Connection) -> Result<()> {
    let triggers: Vec<(String, String)> = conn
        .prepare(
            "SELECT name, sql FROM s.sqlite_master WHERE type = 'trigger' AND sql IS NOT NULL ORDER BY rowid",
        )
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    for (name, text) in triggers {
        if name.starts_with(JUNIOR_TRIGGERS) {
            let text = juniors::readable(text);
            conn.execute_batch(&format!("DROP TRIGGER IF EXISTS main.{}; {text}", quote(&name)))
                .map_err(sql)?;
        }
    }
    Ok(())
}

/// A step's SQL. The design screen counts the expertise effect 800 times, and with its fix switched `off` a season
/// change moves the effect by a 1000th of the score as before.
pub(super) fn paced(step: &str, off: bool) -> Cow<'_, str> {
    if off {
        Cow::Owned(step.replace("x.dx / 800.0", "x.dx / 1000"))
    } else {
        Cow::Borrowed(step)
    }
}

fn body(conn: &Connection, due: &Due, steps: Option<&[&str]>, before: i64) -> Result<()> {
    conn.execute_batch("CREATE TEMP TABLE _p (k TEXT PRIMARY KEY, v)")
        .map_err(sql)?;
    let put = |k: &str, v: rusqlite::types::Value| {
        conn.execute("INSERT INTO temp._p VALUES (?1, ?2)", rusqlite::params![k, v])
            .map_err(sql)
    };
    put("from", due.from.into())?;
    put("to", due.year.into())?;
    put("w1", dates::week_1_monday(due.year).into())?;
    for (key, _) in DEFAULTS {
        put(key, setting(due, key).into())?;
    }
    align(conn)?;
    let owed;
    let steps = match steps {
        Some(steps) => steps,
        None => {
            owed = policy(conn, due)?;
            owed.as_slice()
        }
    };
    let off = !figures::design_scores_on();
    for step in steps {
        conn.execute_batch(&paced(step, off)).map_err(sql)?;
    }
    carry_junior_triggers(conn)?;
    if !exists(conn, "main", "Swofty_Lineage")? {
        figures::fit(conn)?;
        figures::mark(conn)?;
    }
    let marker = json!({
        "start": row(conn, ROW)?
            .and_then(|m| serde_json::from_str::<Value>(&m).ok())
            .and_then(|m| m.get("start").cloned())
            .unwrap_or(Value::Null),
        "settings": due.settings,
        "applied": due.year,
    });
    conn.execute(
        &format!("INSERT OR REPLACE INTO main.{MARKER} (Key, Value) VALUES (?1, ?2)"),
        rusqlite::params![ROW, marker.to_string()],
    )
    .map_err(sql)?;
    conn.execute_batch("DROP TABLE temp._p").map_err(sql)?;
    let ok: String = conn
        .query_row("PRAGMA main.integrity_check", [], |r| r.get(0))
        .map_err(sql)?;
    if ok != "ok" {
        return Err(Error::Other(format!(
            "the {} season fails its integrity check: {ok}",
            due.year
        )));
    }
    let (after, kinds) = fk_violations(conn)?;
    if after > before {
        return Err(Error::Other(format!(
            "the {} season leaves {after} foreign key violations ({before} before): {kinds}",
            due.year
        )));
    }
    Ok(())
}

fn path_text(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| Error::Other(format!("{}: not a text path", path.display())))
}

pub fn apply(conn: &Connection, due: &Due, season: &Path, last: &Path, steps: Option<&[&str]>) -> Result<()> {
    let attached = conn
        .execute("ATTACH DATABASE ?1 AS s", [path_text(season)?])
        .map_err(sql)
        .and_then(|_| {
            conn.execute("ATTACH DATABASE ?1 AS v", [path_text(last)?])
                .map_err(sql)
        });
    let done = attached.and_then(|_| {
        let before = fk_violations(conn)?.0;
        conn.execute_batch("BEGIN IMMEDIATE").map_err(sql)?;
        match body(conn, due, steps, before) {
            Ok(()) => conn.execute_batch("COMMIT").map_err(sql),
            Err(e) => {
                conn.execute_batch("ROLLBACK").ok();
                Err(e)
            }
        }
    });
    conn.execute_batch("DETACH DATABASE s").ok();
    conn.execute_batch("DETACH DATABASE v").ok();
    done
}

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn copy(of: &Path) -> Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "swofty-f1m-advance-{}-{}.db",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let copy = Self(path);
        std::fs::copy(of, &copy.0).map_err(io_err(&copy.0))?;
        Ok(copy)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

pub fn backup_path(save: &Path) -> PathBuf {
    let name = save
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    save.with_file_name(format!("{name}.swofty-pre-advance"))
}

pub fn advance_save(root: &Path, path: &Path, packs: &dyn Fn(i64) -> Option<PathBuf>) -> Result<Outcome> {
    advance_save_while(root, path, packs, &saves::game_running)
}

pub(super) fn advance_save_while(
    root: &Path,
    path: &Path,
    packs: &dyn Fn(i64) -> Option<PathBuf>,
    running: &dyn Fn() -> bool,
) -> Result<Outcome> {
    let (mut save, held) = saves::read_held(path)?;
    if save.db.is_empty() {
        return Ok(Outcome::Nothing);
    }
    let db = Db::open(&save.db)?;
    let due = match look(&db.conn)? {
        Look::Nothing => return Ok(Outcome::Nothing),
        Look::Refused(why) => return Ok(Outcome::Left(why)),
        Look::Due(due) => due,
    };
    let Some(season) = packs(due.year) else {
        return Ok(Outcome::Left(match due.year {
            STOCK_YEAR => format!(
                "the game's own {STOCK_YEAR} data could not be prepared from the game's files, so the career stays on {}",
                due.from
            ),
            year => format!(
                "the {year} season pack is not built, so the career stays on {}",
                due.from
            ),
        }));
    };
    let Some(last) = packs(due.from) else {
        return Ok(Outcome::Left(match due.from {
            STOCK_YEAR => format!(
                "the game's own {STOCK_YEAR} data the career was last on could not be prepared from the game's files, so {} is not applied",
                due.year
            ),
            from => format!(
                "the {from} season pack the career was last on is not built, so {} is not applied",
                due.year
            ),
        }));
    };
    let season = match custom_team::is_custom(&db.conn)? {
        true => Scratch(custom_team::neutral_season(&season, &last)?),
        false => Scratch::copy(&season)?,
    };
    let last = Scratch::copy(&last)?;
    apply(&db.conn, &due, &season.0, &last.0, None)?;
    let bytes = db.bytes()?;
    save.db = bytes.clone();
    save.older[0] = bytes;
    refresh(&db, &mut save)?;
    saves::write_repair(root, path, &save, &held, &backup_path(path), running)?;
    Ok(Outcome::Applied(due.year))
}

/// The season database of each year in the last build: a season pack's career, or for [`STOCK_YEAR`] the game's own,
/// which [`prepare_game_season`] makes where the build has none.
pub fn built_packs(root: &Path) -> impl Fn(i64) -> Option<PathBuf> {
    let built = build::saved(&build::build_dir(root));
    let own = careers::stock_path(&own_season_dir(root));
    move |year| {
        let id = season_id(year);
        let pack = built
            .as_ref()
            .and_then(|b| b.careers.iter().find(|c| c.id == id))
            .map(|c| c.path.clone());
        pack.or_else(|| {
            (year == STOCK_YEAR)
                .then(|| {
                    built
                        .as_ref()
                        .and_then(|b| b.stock_career.clone())
                        .or_else(|| own.is_file().then(|| own.clone()))
                })
                .flatten()
        })
    }
}

/// Where the game's own season is made apart from a build, which only makes it along with season packs.
fn own_season_dir(root: &Path) -> PathBuf {
    Store::new(root).dir.join("game-season")
}

fn needs_game_season(folder: &Path) -> bool {
    saves::list(folder).iter().any(|listed| {
        let due = saves::read(&listed.path)
            .ok()
            .filter(|save| !save.db.is_empty())
            .and_then(|save| Db::open(&save.db).ok())
            .and_then(|db| look(&db.conn).ok());
        matches!(due, Some(Look::Due(due)) if due.year == STOCK_YEAR || due.from == STOCK_YEAR)
    })
}

fn make_game_season(root: &Path, stock: &dyn Stock) -> Result<()> {
    let dir = own_season_dir(root);
    let made = stock.package(volta::PACKAGE).and_then(|package| {
        let base = volta::sqlite_range(&package).map(|r| package[r].to_vec())?;
        careers::stock_career(&dir, &base, &[], None, &dir.join("work"))
    });
    if made.is_err() {
        std::fs::remove_file(careers::stock_path(&dir)).ok();
    }
    made.map(drop)
}

/// Before the repairs: where a save in `folders` changes season into or out of [`STOCK_YEAR`] and the last build has
/// no database of it, runs `rebuild`, and makes it from `stock` alone if that build has none either, as with no season
/// pack on. Gives lines for the log.
pub(in crate::games::f1_manager_24) fn prepare_game_season(
    root: &Path,
    folders: &[PathBuf],
    stock: &dyn Stock,
    rebuild: &dyn Fn() -> Result<()>,
) -> Vec<String> {
    let built = || build::saved(&build::build_dir(root)).and_then(|b| b.stock_career);
    if built().is_some() || !folders.iter().any(|f| needs_game_season(f)) {
        return Vec::new();
    }
    let mut log = Vec::new();
    if let Err(e) = rebuild() {
        log.push(format!(
            "the add-ons were not built ahead of the {STOCK_YEAR} season change: {e}"
        ));
    }
    if built().is_none()
        && let Err(e) = make_game_season(root, stock)
    {
        log.push(format!("the game's own {STOCK_YEAR} data was not prepared: {e}"));
    }
    log
}

pub fn snapshot(addon: &OnAddon, start: i64) -> Option<Value> {
    if addon.id != ADDON {
        return None;
    }
    // The options the add-on page lists: the manifest's, then the addon's own `option` records.
    let mut addon = addon.clone();
    addon.option_list.extend(option_records(&addon.dir));
    if !matches!(addon.option(OPTION).as_deref(), Some("true" | "on")) {
        return None;
    }
    let settings: Map<String, Value> = addon
        .option_list
        .iter()
        .filter_map(|o| o.get("id").and_then(Value::as_str))
        .filter_map(|id| Some((id.to_owned(), Value::String(addon.option(id)?))))
        .collect();
    Some(json!({ "start": start, "settings": settings, "applied": start }))
}

pub fn mark_start(root: &Path, save: &mut Save, year: i64) -> Result<()> {
    let (on, _) = Folder::new(root).on();
    let Some(marker) = on.iter().find_map(|a| snapshot(a, year)) else {
        return Ok(());
    };
    let db = Db::open(&save.db)?;
    db.conn
        .execute(
            &format!("INSERT OR REPLACE INTO {MARKER} (Key, Value) VALUES (?1, ?2)"),
            rusqlite::params![ROW, marker.to_string()],
        )
        .map_err(sql)?;
    let bytes = db.bytes()?;
    save.db = bytes.clone();
    save.older[0] = bytes;
    Ok(())
}
