use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};
use serde_json::{Map, Value, json};

use super::shift::{exists, fk_violations, one, sql};
use super::start::refresh;
use super::{custom_team, dates};
use crate::games::f1_manager_24::build::addons::{Folder, OnAddon, Source};
use crate::games::f1_manager_24::build::{self, careers::TABLE as MARKER};
use crate::games::f1_manager_24::career::db::Db;
use crate::games::f1_manager_24::saves::{self, Save};
use crate::{Error, Result};

pub const ADDON: &str = "swofty.f1m-progressive";
pub const ROW: &str = "progressive";
pub const ADVANCED: &str = "advance";

const OPTION: &str = "progressive";
const END_YEAR: &str = "end_year";
const DEFAULT_END: i64 = 2026;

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
    match settings.get(key)? {
        Value::String(s) => s.parse().ok(),
        Value::Number(n) => n.as_i64(),
        _ => None,
    }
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
const IDENTITY: &str = include_str!("advance_10_identity.sql");
const MARKET: &str = include_str!("advance_30_market.sql");
const RATINGS: &str = include_str!("advance_40_ratings.sql");
const PACE: &str = include_str!("advance_50_pace.sql");
const PACE_DELTA: &str = include_str!("advance_52_pace_delta.sql");
const YOUR_CAR: &str = include_str!("advance_55_your_car.sql");
const REGS: &str = include_str!("advance_60_regs.sql");
const CALENDAR: &str = include_str!("advance_70_calendar.sql");
const CALENDAR_EXTRA: &str = include_str!("advance_71_calendar_extra.sql");
const STANDINGS: &str = include_str!("advance_80_standings.sql");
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

pub fn policy(conn: &Connection, due: &Due) -> Result<Vec<&'static str>> {
    let is = |key: &str, want: &str| setting(due, key) == want;
    let mut steps = vec![CTX, IDENTITY];
    if is("market", "real") {
        steps.push(MARKET);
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
    }
    if is("market", "real") || is("calendar", "real") {
        steps.push(STANDINGS);
    }
    steps.push(MARKER_STEP);
    Ok(steps)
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
    match steps {
        Some(steps) => steps
            .iter()
            .try_for_each(|s| conn.execute_batch(s).map_err(sql))?,
        None => policy(conn, due)?
            .iter()
            .try_for_each(|s| conn.execute_batch(s).map_err(sql))?,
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
        return Ok(Outcome::Left(format!(
            "the {} season pack is not built, so the career stays on {}",
            due.year, due.from
        )));
    };
    let Some(last) = packs(due.from) else {
        return Ok(Outcome::Left(format!(
            "the {} season pack the career was last on is not built, so {} is not applied",
            due.from, due.year
        )));
    };
    let custom = custom_team::is_custom(&db.conn)?;
    let season = match custom {
        true => custom_team::neutral_season(&season, &last)?,
        false => season,
    };
    let applied = apply(&db.conn, &due, &season, &last, None);
    if custom {
        std::fs::remove_file(&season).ok();
    }
    applied?;
    let bytes = db.bytes()?;
    save.db = bytes.clone();
    save.older[0] = bytes;
    refresh(&db, &mut save)?;
    saves::write_repair(root, path, &save, &held, &backup_path(path), running)?;
    Ok(Outcome::Applied(due.year))
}

pub fn built_packs(root: &Path) -> impl Fn(i64) -> Option<PathBuf> {
    let built = build::saved(&build::build_dir(root));
    move |year| {
        let id = season_id(year);
        built
            .as_ref()?
            .careers
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.path.clone())
    }
}

pub fn snapshot(addon: &OnAddon, start: i64) -> Option<Value> {
    if addon.id != ADDON || !matches!(addon.option(OPTION).as_deref(), Some("true" | "on")) {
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
