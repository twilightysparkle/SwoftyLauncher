//! The rewrite of a fresh career's database into a season. The season database `s` is the player's Volta `v` with
//! the season's ops on it; what those ops changed is applied onto the career by key and by column, and the rows the
//! game made at New Career are moved to the season (see `notes/seasons-shift.md`).

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::start::temp;
use super::{allocation, custom_team, dates, engineers, figures, history, juniors, staff_ids};
use crate::games::f1_manager_24::build::careers::TABLE as MARKER;
use crate::games::f1_manager_24::career::db::{Db, quote};
use crate::{Error, Result, io_err};

pub const USER_VERSION: i64 = 336;

const NOT_DELTA: &[&str] = &[
    "Races_Strategies",
    "Races_TeamPerformance",
    "Parts_TeamExpertise",
    "Board_Confidence",
    "Seasons_Deadlines",
    "Staff_PerformanceStats_StartOfMonth",
    MARKER,
];

pub(super) const DAYS: &[(&str, &[&str])] = &[
    ("Player_State", &["Day"]),
    ("Player", &["FirstGameDay"]),
    ("Player_History", &["StartDay"]),
    (
        "Calendar_LastActivityDates",
        &[
            "LastScoutDate",
            "LastEngineerDate",
            "LastDesignProjectDate",
            "LastResearchProjectDate",
        ],
    ),
    ("Mail_Inbox", &["Day"]),
    ("Mail_EventPool_Cooldown", &["NextTriggerDay"]),
    ("Finance_Transactions", &["Day"]),
    ("Finance_TeamBudget", &["LastRebalanceDay"]),
    ("Teams_AI_Records", &["SponsorSelectionDay"]),
    ("Staff_BasicData", &["PhotoDay"]),
    ("Staff_PitCrew_DevelopmentPlan", &["Day"]),
    ("Onboarding_Tutorial_Enum_Sequences", &["UnlockDay"]),
];

const YEARS: &[(&str, &[&str])] = &[
    ("Player_State", &["CurrentSeason"]),
    ("Finance_TeamBudget", &["SeasonID"]),
    ("Finance_TeamBudget_SpendingBuckets", &["SeasonID"]),
    ("Teams_AI_Records", &["SeasonID"]),
    ("Board_TeamRating", &["SeasonID"]),
    ("Board_Confidence", &["Season"]),
    ("Races_PitCrewStandings", &["SeasonID"]),
];

const EXTRA: &str = "Swofty_Calendar_Extra";

const WEATHER: &[&str] = &[
    "RainPractice",
    "TemperaturePractice",
    "WeatherStatePractice",
    "RainQualifying",
    "TemperatureQualifying",
    "WeatherStateQualifying",
    "RainRace",
    "TemperatureRace",
    "WeatherStateRace",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub career: String,
    pub year: i64,
    pub base: i64,
    pub delta: i64,
    pub day: i64,
    pub races: i64,
    pub repairs: Vec<String>,
    pub custom_team: bool,
}

pub(super) fn sql(e: rusqlite::Error) -> Error {
    Error::Other(format!("season rewrite: {e}"))
}

fn text(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| Error::Other(format!("{}: not a text path", path.display())))
}

pub(super) fn one(conn: &Connection, q: &str) -> Result<i64> {
    conn.query_row(q, [], |r| r.get::<_, Option<i64>>(0))
        .map(Option::unwrap_or_default)
        .map_err(sql)
}

pub(super) fn exists(conn: &Connection, schema: &str, table: &str) -> Result<bool> {
    conn.query_row(
        &format!("SELECT count(*) FROM {schema}.sqlite_master WHERE type = 'table' AND name = ?1"),
        [table],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
    .map_err(sql)
}

pub(super) fn columns(conn: &Connection, schema: &str, table: &str) -> Result<Vec<(String, i64)>> {
    conn.prepare(&format!("PRAGMA {schema}.table_info({})", quote(table)))
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(1)?, r.get(5)?)))?.collect())
        .map_err(sql)
}

const GUARDED_FOREIGN_COLUMNS: &[(&str, &str)] = &[
    ("Staff_DriverNumbers", "CurrentHolder"),
    ("Races_Templates", "WeekendType"),
];

fn foreign_columns(conn: &Connection, table: &str) -> Result<Vec<(String, String, String)>> {
    conn.prepare(&format!("PRAGMA main.foreign_key_list({})", quote(table)))
        .and_then(|mut s| {
            s.query_map([], |r| {
                Ok((
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(sql)?
        .into_iter()
        .map(|(from, to, to_key)| {
            let key = match to_key {
                Some(k) => Some(k),
                None => columns(conn, "main", &to)?
                    .into_iter()
                    .find(|c| c.1 == 1)
                    .map(|c| c.0),
            };
            Ok(key.map(|k| (from, to, k)))
        })
        .collect::<Result<Vec<_>>>()
        .map(|all| all.into_iter().flatten().collect())
}

pub(super) fn tables(conn: &Connection, schema: &str) -> Result<Vec<String>> {
    conn.prepare(&format!(
        "SELECT name FROM {schema}.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name"
    ))
    .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
    .map_err(sql)
}

fn join(names: &[String], prefix: &str) -> String {
    names
        .iter()
        .map(|n| format!("{prefix}{}", quote(n)))
        .collect::<Vec<_>>()
        .join(", ")
}

const TEAM_BALANCE: &str = "Finance_TeamBalance";

pub fn delta_table(conn: &Connection, table: &str) -> Result<usize> {
    if table == TEAM_BALANCE {
        return balances(conn);
    }
    if NOT_DELTA.contains(&table)
        || !exists(conn, "main", table)?
        || !exists(conn, "s", table)?
        || !exists(conn, "v", table)?
    {
        return Ok(0);
    }
    let q = quote(table);
    let main = columns(conn, "main", table)?;
    let names: Vec<String> = main.iter().map(|c| c.0.clone()).collect();
    if columns(conn, "s", table)?.iter().map(|c| &c.0).ne(names.iter())
        || columns(conn, "v", table)?.iter().map(|c| &c.0).ne(names.iter())
    {
        return Err(Error::Other(format!(
            "{table} differs in columns between the career, the season database and the Volta"
        )));
    }
    let all = join(&names, "");
    let differ = one(
        conn,
        &format!(
            "SELECT (SELECT count(*) FROM (SELECT {all} FROM v.{q} EXCEPT SELECT {all} FROM s.{q})) + \
             (SELECT count(*) FROM (SELECT {all} FROM s.{q} EXCEPT SELECT {all} FROM v.{q}))"
        ),
    )?;
    if differ == 0 {
        return Ok(0);
    }
    let mut keyed: Vec<&(String, i64)> = main.iter().filter(|c| c.1 > 0).collect();
    keyed.sort_by_key(|c| c.1);
    let key: Vec<String> = match keyed.is_empty() {
        true => names.clone(),
        false => keyed.iter().map(|c| c.0.clone()).collect(),
    };
    let tuple = join(&key, "");
    conn.execute_batch(&format!(
        "DELETE FROM main.{q} WHERE ({tuple}) IN (SELECT {tuple} FROM v.{q} EXCEPT SELECT {tuple} FROM s.{q});\
         INSERT OR REPLACE INTO main.{q} ({all}) SELECT {all} FROM s.{q} WHERE ({tuple}) NOT IN (SELECT {tuple} FROM v.{q});"
    ))
    .map_err(sql)?;
    if keyed.is_empty() {
        return Ok(1);
    }
    let on = |a: &str, b: &str| {
        key.iter()
            .map(|k| format!("{a}.{} = {b}.{}", quote(k), quote(k)))
            .collect::<Vec<_>>()
            .join(" AND ")
    };
    let foreign = foreign_columns(conn, table)?;
    let links: Vec<_> = foreign
        .iter()
        .filter(|l| GUARDED_FOREIGN_COLUMNS.contains(&(table, l.0.as_str())))
        .collect();
    let mut touched = 1;
    for c in names.iter().filter(|n| !key.contains(*n)) {
        if let Some((parent, parent_key)) = links
            .iter()
            .find(|l| &l.0 == c)
            .map(|l| (l.1.clone(), l.2.clone()))
        {
            let c = quote(c);
            conn.execute_batch(&format!(
                "UPDATE main.{q} AS m SET {c} = CASE WHEN m.{c} IS vv.{c} AND (ss.{c} IS NULL OR ss.{c} IN \
                 (SELECT {} FROM main.{})) THEN ss.{c} ELSE m.{c} END \
                 FROM v.{q} AS vv, s.{q} AS ss WHERE {} AND {} AND ss.{c} IS NOT vv.{c}",
                quote(&parent_key),
                quote(&parent),
                on("m", "ss"),
                on("vv", "ss"),
            ))
            .map_err(sql)?;
            touched += 1;
            continue;
        }
        let c = quote(c);
        conn.execute_batch(&format!(
            "UPDATE main.{q} AS m SET {c} = CASE WHEN m.{c} IS vv.{c} THEN ss.{c} ELSE m.{c} END \
             FROM v.{q} AS vv, s.{q} AS ss WHERE {} AND {} AND ss.{c} IS NOT vv.{c}",
            on("m", "ss"),
            on("vv", "ss"),
        ))
        .map_err(sql)?;
        touched += 1;
    }
    Ok(touched)
}

fn balances(conn: &Connection) -> Result<usize> {
    for schema in ["main", "s", "v"] {
        if !exists(conn, schema, TEAM_BALANCE)? {
            return Ok(0);
        }
    }
    conn.execute(
        &format!(
            "UPDATE main.{TEAM_BALANCE} AS m SET Balance = ss.Balance + (m.Balance - vv.Balance) \
             FROM v.{TEAM_BALANCE} AS vv, s.{TEAM_BALANCE} AS ss \
             WHERE m.TeamID = ss.TeamID AND vv.TeamID = ss.TeamID AND ss.Balance IS NOT vv.Balance"
        ),
        [],
    )
    .map_err(sql)
}

fn season_year(conn: &Connection) -> Result<(String, i64)> {
    let get = |key: &str| -> Result<String> {
        conn.query_row(
            &format!("SELECT Value FROM s.{MARKER} WHERE Key = ?1"),
            [key],
            |r| r.get(0),
        )
        .map_err(|_| Error::Other(format!("the season database's {MARKER} has no {key}")))
    };
    Ok((get("career")?, dates::year_of(&get("year")?)?))
}

pub(super) fn fk_violations(conn: &Connection) -> Result<(i64, String)> {
    let mut stmt = conn.prepare("PRAGMA main.foreign_key_check").map_err(sql)?;
    let rows: Vec<String> = stmt
        .query_map([], |r| {
            Ok(format!(
                "{} -> {}",
                r.get::<_, String>(0)?,
                r.get::<_, String>(2)?
            ))
        })
        .map_err(sql)?
        .flatten()
        .collect();
    let mut kinds: Vec<(String, usize)> = Vec::new();
    for r in &rows {
        match kinds.iter_mut().find(|k| &k.0 == r) {
            Some(k) => k.1 += 1,
            None => kinds.push((r.clone(), 1)),
        }
    }
    let text = kinds
        .iter()
        .take(8)
        .map(|(k, n)| format!("{k} x{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    Ok((rows.len() as i64, text))
}

pub fn rewrite(db: &Db, season: &Path, volta: &Path, created: &str) -> Result<Done> {
    let conn = &db.conn;
    if exists(conn, "main", MARKER)? {
        return Err(Error::Other("this career already has a career type".into()));
    }
    let base = one(conn, "SELECT CurrentSeason FROM Player_State")?;
    if base == 0 {
        return Err(Error::Other("this save has no current season".into()));
    }
    let custom = custom_team::is_custom(conn)?;
    let season_file = match custom {
        true => custom_team::neutral_season(season, volta)?,
        false => scratch("season", season)?,
    };
    let volta_file = scratch("volta", volta)?;
    let attached = conn
        .execute("ATTACH DATABASE ?1 AS s", [text(&season_file)?])
        .map_err(sql)
        .and_then(|_| {
            conn.execute("ATTACH DATABASE ?1 AS v", [text(&volta_file)?])
                .map_err(sql)
        });
    let done = attached.and_then(|_| run(conn, base, created, custom));
    conn.execute_batch("DETACH DATABASE s").ok();
    conn.execute_batch("DETACH DATABASE v").ok();
    std::fs::remove_file(&season_file).ok();
    std::fs::remove_file(&volta_file).ok();
    done
}

/// A copy the rewrite may change.
fn scratch(tag: &str, of: &Path) -> Result<PathBuf> {
    let to = temp(tag);
    std::fs::copy(of, &to).map_err(io_err(of))?;
    Ok(to)
}

fn run(conn: &Connection, base: i64, created: &str, custom: bool) -> Result<Done> {
    let (career, year) = season_year(conn)?;
    if year == base {
        return Err(Error::Other(format!(
            "the career starts in {base}; a {year} start is the season it already is"
        )));
    }
    let delta = dates::delta(base, year);
    let yd = base - year;
    let w1 = dates::week_1_monday(year);
    let before = fk_violations(conn)?.0;
    conn.execute_batch("BEGIN IMMEDIATE").map_err(sql)?;
    let repairs = match body(conn, base, year, delta, yd, w1, created, custom) {
        Ok(repairs) => {
            conn.execute_batch("COMMIT").map_err(sql)?;
            repairs
        }
        Err(e) => {
            conn.execute_batch("ROLLBACK").ok();
            return Err(e);
        }
    };
    let ok: String = conn
        .query_row("PRAGMA main.integrity_check", [], |r| r.get(0))
        .map_err(sql)?;
    if ok != "ok" {
        return Err(Error::Other(format!(
            "the rewritten database fails its integrity check: {ok}"
        )));
    }
    let (after, kinds) = fk_violations(conn)?;
    if after > before {
        let by: Vec<String> = conn
            .prepare("SELECT SeasonID, RaceFormula, count(*) FROM Races_DriverStandings WHERE DriverID NOT IN (SELECT StaffID FROM Staff_DriverData) GROUP BY 1, 2")
            .and_then(|mut s| s.query_map([], |r| Ok(format!("{}/{}:{}", r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?.collect())
            .unwrap_or_default();
        let engines: Vec<String> = conn
            .prepare("SELECT SeasonID, TeamID, EngineManufacturer FROM Parts_TeamHistory WHERE EngineManufacturer NOT IN (SELECT Value FROM Parts_Enum_EngineManufacturers) ORDER BY 1, 2")
            .and_then(|mut s| s.query_map([], |r| Ok(format!("Parts_TeamHistory season {} team {} supplier {}", r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?.collect())
            .unwrap_or_default();
        let by = [by, engines].concat();
        return Err(Error::Other(format!(
            "the rewrite leaves {after} foreign key violations ({before} before): {kinds} [{}]",
            by.join(" ")
        )));
    }
    day_probe(conn)?;
    if one(conn, "PRAGMA main.user_version")? != USER_VERSION {
        return Err(Error::Other(format!(
            "the rewritten database's user_version is not {USER_VERSION}"
        )));
    }
    if one(conn, "SELECT CurrentSeason FROM Player_State")? != year {
        return Err(Error::Other(
            "the rewritten career is not in the season's year".into(),
        ));
    }
    Ok(Done {
        career,
        year,
        base,
        delta,
        day: one(conn, "SELECT Day FROM Player_State")?,
        races: one(
            conn,
            &format!("SELECT count(*) FROM Races WHERE SeasonID = {year}"),
        )?,
        repairs,
        custom_team: custom,
    })
}

/// A historical lineup replaces the drivers in the fresh save. Follow the current contract for each
/// race seat, keeping relationship history for returning pairs. Only called in the new career transaction.
pub(super) fn race_engineers(conn: &Connection) -> Result<Option<String>> {
    if !exists(conn, "main", "Staff_RaceEngineerDriverAssignments")? {
        return Ok(None);
    }
    let created = match custom_team::is_custom(conn)? {
        true => " OR c.TeamID = 32",
        false => "",
    };
    conn.execute_batch(&format!(
        "CREATE TEMP TABLE _season_pairs AS
         WITH seats AS (
           SELECT c.TeamID, c.PosInTeam,
                  min(CASE WHEN g.StaffType = 0 THEN c.StaffID END) AS driver,
                  min(CASE WHEN g.StaffType = 2 THEN c.StaffID END) AS engineer
           FROM main.Staff_Contracts c JOIN main.Staff_GameData g USING (StaffID)
           WHERE c.ContractType = 0 AND (c.TeamID BETWEEN 1 AND 10{created}) AND c.PosInTeam IN (1, 2)
           GROUP BY c.TeamID, c.PosInTeam
           HAVING sum(g.StaffType = 0) = 1 AND sum(g.StaffType = 2) = 1
         )
         SELECT TeamID, driver, engineer FROM seats
         WHERE driver IN (SELECT driver FROM seats GROUP BY driver HAVING count(*) = 1)
           AND engineer IN (SELECT engineer FROM seats GROUP BY engineer HAVING count(*) = 1);"
    ))
    .map_err(sql)?;
    let told = engineers::paired(conn, "_season_pairs")?;
    conn.execute_batch(
        "UPDATE main.Staff_RaceEngineerDriverAssignments SET IsCurrentAssignment = 0
         WHERE IsCurrentAssignment = 1 AND (DriverID IN (SELECT driver FROM _season_pairs)
            OR RaceEngineerID IN (SELECT engineer FROM _season_pairs))
           AND (DriverID, RaceEngineerID) NOT IN (SELECT driver, engineer FROM _season_pairs);
         UPDATE main.Staff_RaceEngineerDriverAssignments SET IsCurrentAssignment = 1
         WHERE IsCurrentAssignment IS NOT 1
           AND (DriverID, RaceEngineerID) IN (SELECT driver, engineer FROM _season_pairs);
         INSERT INTO main.Staff_RaceEngineerDriverAssignments
           (DriverID, RaceEngineerID, DaysTogether, RelationshipLevel, IsCurrentAssignment)
         SELECT driver, engineer, 0, 0, 1 FROM _season_pairs
         WHERE NOT EXISTS (SELECT 1 FROM main.Staff_RaceEngineerDriverAssignments a
                           WHERE a.DriverID = driver AND a.RaceEngineerID = engineer);
         DROP TABLE temp._season_pairs;",
    )
    .map_err(sql)?;
    Ok(told)
}

#[allow(clippy::too_many_arguments)]
fn body(
    conn: &Connection,
    base: i64,
    year: i64,
    delta: i64,
    yd: i64,
    w1: i64,
    created: &str,
    custom: bool,
) -> Result<Vec<String>> {
    let held = hold_triggers(conn)?;
    if custom {
        custom_team::remember(conn)?;
    }
    let moved = staff_ids::make_room(conn)?;
    chassis(conn)?;
    for t in tables(conn, "main")? {
        delta_table(conn, &t)?;
    }
    expertise(conn)?;
    races(conn, base, year, w1)?;
    standings(conn, base, year, custom)?;
    let kept = match custom {
        true => {
            let freed = custom_team::season_seats(conn, year)?;
            let mut notes = custom_team::keep(conn, year, delta, yd)?;
            if freed > 0 {
                notes.push(format!(
                    "note: {freed} driver(s) the Create a Team screens put in a seat the season gives to another driver are free agents"
                ));
            }
            notes
        }
        false => custom_team::suppliers(conn)?,
    };
    let paired = race_engineers(conn)?;
    conn.execute_batch(&format!(
        "DELETE FROM {CALENDAR_DAYS} WHERE Day > 40000 AND strftime('%m-%d', date('1899-12-30', '+' || Day || ' days')) = '02-29' \
         AND NOT ((CAST(strftime('%Y', date('1899-12-30', '+' || Day || ' days')) AS INTEGER) - {yd}) % 4 = 0 \
                  AND ((CAST(strftime('%Y', date('1899-12-30', '+' || Day || ' days')) AS INTEGER) - {yd}) % 100 <> 0 \
                       OR (CAST(strftime('%Y', date('1899-12-30', '+' || Day || ' days')) AS INTEGER) - {yd}) % 400 = 0))"
    ))
    .map_err(sql)?;
    for (t, cols) in DAYS {
        for c in *cols {
            let c = quote(c);
            let shifted = match *t {
                CALENDAR_DAYS => calendar_expr(&c, yd),
                _ => day_expr(&c, delta, yd),
            };
            conn.execute_batch(&format!("UPDATE {} SET {c} = {shifted}", quote(t)))
                .map_err(sql)?;
        }
    }
    for (t, cols) in YEARS {
        for c in *cols {
            let c = quote(c);
            conn.execute_batch(&format!(
                "UPDATE {t} SET {c} = {c} - {yd} + {PARK};UPDATE {t} SET {c} = {c} - {PARK}",
                t = quote(t)
            ))
            .map_err(sql)?;
        }
    }
    previous_season(conn, year)?;
    current_season_objectives(conn, year)?;
    let made = day_expr("DayCreated", delta, yd);
    let completed = day_expr("DayCompleted", delta, yd);
    conn.execute_batch(&format!(
        "DELETE FROM Board_TeamRating WHERE SeasonID NOT IN (SELECT SeasonID FROM Seasons);\
         DELETE FROM Board_Confidence WHERE Season NOT IN (SELECT SeasonID FROM Seasons);\
         UPDATE Parts_Designs SET DayCreated = {made} WHERE DayCreated > 40000;\
         UPDATE Parts_Designs SET DayCompleted = {completed} WHERE DayCompleted > 40000;\
         UPDATE Parts_Designs SET ValidFrom = ValidFrom - {yd} WHERE ValidFrom >= {base};\
         DELETE FROM Staff_PerformanceStats_StartOfMonth;\
         INSERT INTO Staff_PerformanceStats_StartOfMonth (StaffID, StatID, Val) SELECT StaffID, StatID, Val FROM Staff_PerformanceStats;"
    ))
    .map_err(sql)?;
    deadlines(conn, year, delta, yd)?;
    testing_deadlines(conn, year, w1)?;
    drop_orphans(conn, "Seasons", "SeasonID")?;
    let mut repairs = kept;
    repairs.extend(paired);
    repairs.extend(validate(conn, year)?);
    repairs.push(history::line(conn, year)?);
    conn.execute_batch(&format!(
        "CREATE TABLE {MARKER} (Key TEXT PRIMARY KEY NOT NULL, Value TEXT);\
         INSERT INTO {MARKER} (Key, Value) SELECT Key, Value FROM s.{MARKER} WHERE Key <> 'created';"
    ))
    .map_err(sql)?;
    conn.execute(
        &format!("INSERT INTO {MARKER} (Key, Value) VALUES ('created', ?1)"),
        [created],
    )
    .map_err(sql)?;
    if custom {
        custom_team::mark(conn)?;
    }
    repairs.extend(staff_ids::remember(conn, &moved)?);
    release_tutorial(conn, true)?;
    custom_objects(conn)?;
    release_triggers(conn, &held)?;
    age_at_birth(conn)?;
    let mut left = Vec::new();
    powertrains_told(conn, &mut left, &mut repairs)?;
    repairs.extend(left.into_iter().map(|why| format!("{POWERTRAINS}: {why}")));
    let fitted = fit_supplier_units(conn)?;
    if fitted > 0 {
        repairs.push(format!(
            "fitted {fitted} power unit stat(s) of the teams' own engine, ERS and gearbox designs to their season's supplier"
        ));
    }
    figures::fit(conn)?;
    if figures::design_scores_on() {
        let shown = figures::fit_design_screen(conn)?;
        if shown > 0 {
            repairs.push(format!(
                "set the expertise share of {shown} chassis stat(s), so the design screen shows the scores the race uses"
            ));
        }
    }
    figures::mark(conn)?;
    super::bonuses::install(conn)?;
    let removed = allocation::trim(conn)?;
    repairs.extend(allocation::told(conn, removed)?);
    allocation::mark(conn)?;
    if custom {
        engineers::mark(conn)?;
    }
    Ok(repairs)
}

const TEAM_ROWS: &[&str] = &["Races_TeamStandings", "Teams_AI_Records", "Finance_TeamBudget"];
const MONTH_START: i64 = 14;
const SPONSOR_ENGAGEMENT_START: i64 = 16;
const TIGHT_DAYS: i64 = 3;
const LONG_GAP_DAYS: i64 = 28;

pub(super) fn validate(conn: &Connection, year: i64) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let unknown = format!("SeasonID = {year} AND TrackID NOT IN (SELECT TrackID FROM main.Races_Tracks)");
    let tracks = names(
        conn,
        &format!("SELECT DISTINCT CAST(TrackID AS TEXT) FROM main.Races WHERE {unknown}"),
    )?;
    if !tracks.is_empty() {
        delete_races(conn, &unknown)?;
        out.push(format!(
            "repaired: dropped the races on the tracks {} the game has no data for",
            tracks.join(", ")
        ));
    }
    let doubled = names(
        conn,
        &format!(
            "SELECT CAST(Day AS TEXT) FROM main.Races WHERE SeasonID = {year} GROUP BY Day HAVING count(*) > 1 ORDER BY Day"
        ),
    )?;
    if !doubled.is_empty() {
        delete_races(
            conn,
            &format!(
                "SeasonID = {year} AND RaceID NOT IN (SELECT MIN(RaceID) FROM main.Races WHERE SeasonID = {year} GROUP BY Day)"
            ),
        )?;
        out.push(format!(
            "repaired: kept one race of the days {} that held more than one",
            doubled.join(", ")
        ));
    }
    let feeder = rank_feeder(conn, year - 1)?;
    if feeder > 0 {
        out.push(format!(
            "repaired: ranked {feeder} Formula 2 and 3 standing row(s) of {} that had no position, which the scouting email waits on forever",
            year - 1
        ));
    }
    for table in TEAM_ROWS {
        if !exists(conn, "main", table)?
            || !columns(conn, "main", table)?.iter().any(|c| c.0 == "TeamID")
            || !columns(conn, "main", table)?.iter().any(|c| c.0 == "SeasonID")
        {
            continue;
        }
        let gone = conn
            .execute(
                &format!(
                    "DELETE FROM main.{t} WHERE SeasonID = {year} AND (TeamID IS NULL OR TeamID NOT IN (SELECT TeamID FROM main.Teams))",
                    t = quote(table)
                ),
                [],
            )
            .map_err(sql)?;
        if gone > 0 {
            out.push(format!(
                "repaired: dropped {gone} {table} row(s) of a team the career has not got"
            ));
        }
    }
    let days: Vec<i64> = conn
        .prepare(&format!(
            "SELECT Day FROM main.Races WHERE SeasonID = {year} ORDER BY Day"
        ))
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(sql)?;
    for pair in days.windows(2) {
        let apart = pair[1] - pair[0];
        if apart < TIGHT_DAYS {
            out.push(format!(
                "note: the races on days {} and {} are {apart} day(s) apart",
                pair[0], pair[1]
            ));
        } else if apart > LONG_GAP_DAYS {
            out.push(format!(
                "note: {apart} days pass between the races on days {} and {}",
                pair[0], pair[1]
            ));
        }
    }
    let clashes = names(
        conn,
        &format!(
            "SELECT CAST(d.DeadlineType AS TEXT) || '@' || CAST(d.Day AS TEXT) FROM main.Seasons_Deadlines d \
             JOIN main.Races r ON r.SeasonID = d.SeasonID AND r.Day = d.Day \
             WHERE d.SeasonID = {year} AND d.DeadlineType <> {MONTH_START} ORDER BY d.Day LIMIT 8"
        ),
    )?;
    if !clashes.is_empty() {
        out.push(format!(
            "note: deadlines (type@day) on a race day: {}",
            clashes.join(", ")
        ));
    }
    Ok(out)
}

fn delete_races(conn: &Connection, cond: &str) -> Result<()> {
    delete_race_children(conn, cond)?;
    conn.execute_batch(&format!("DELETE FROM main.Races WHERE {cond}"))
        .map_err(sql)
}

pub(super) fn drop_orphans(conn: &Connection, parent: &str, key: &str) -> Result<()> {
    let mut links: Vec<(String, String)> = Vec::new();
    for table in tables(conn, "main")? {
        let found: Vec<(String, String)> = conn
            .prepare(&format!("PRAGMA main.foreign_key_list({})", quote(&table)))
            .and_then(|mut s| {
                s.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(sql)?
            .into_iter()
            .filter(|(to, _, to_key)| to == parent && to_key.as_deref().is_none_or(|k| k == key))
            .map(|(_, from, _)| (table.clone(), from))
            .collect();
        links.extend(found);
    }
    for (table, column) in links {
        conn.execute_batch(&format!(
            "DELETE FROM main.{} WHERE {} IS NOT NULL AND {} NOT IN (SELECT {} FROM main.{})",
            quote(&table),
            quote(&column),
            quote(&column),
            quote(key),
            quote(parent)
        ))
        .map_err(sql)?;
    }
    Ok(())
}

const TUTORIAL: &str = "Onboarding_Tutorial_Enum_Sequences";
const TUTORIAL_GATE: &str = "Onboarding_Tutorial_RestrictedActions";

const PROBE_DAYS: i64 = 120;

pub(super) fn day_probe(conn: &Connection) -> Result<()> {
    if !exists(conn, "main", "Player_State")? {
        return Ok(());
    }
    let was = one(conn, "PRAGMA foreign_keys")?;
    conn.execute_batch("PRAGMA foreign_keys = ON; BEGIN")
        .map_err(sql)?;
    let mut failed = None;
    for step in 1..=PROBE_DAYS {
        if let Err(e) = conn.execute("UPDATE Player_State SET Day = Day + 1", []) {
            failed = Some(format!("day {step}: {e}"));
            break;
        }
    }
    if failed.is_none() {
        let left = one(conn, "SELECT count(*) FROM pragma_foreign_key_check")?;
        if left > 0 {
            failed = Some(format!("{left} foreign key violation(s) after {PROBE_DAYS} days"));
        }
    }
    conn.execute_batch("ROLLBACK").map_err(sql)?;
    conn.execute_batch(&format!("PRAGMA foreign_keys = {was}"))
        .map_err(sql)?;
    match failed {
        Some(why) => Err(Error::Other(format!(
            "the game cannot advance this career's days with its foreign keys on ({why}); a trigger an addon installs breaks the day, which the game retries forever"
        ))),
        None => Ok(()),
    }
}

pub fn rank_feeder(conn: &Connection, season: i64) -> Result<usize> {
    if !exists(conn, "main", "Races_DriverStandings")? {
        return Ok(0);
    }
    conn.execute(
        &format!(
            "UPDATE main.Races_DriverStandings SET Position = (SELECT count(*) + 1 FROM main.Races_DriverStandings b \
             WHERE b.SeasonID = Races_DriverStandings.SeasonID AND b.RaceFormula = Races_DriverStandings.RaceFormula \
             AND (b.Points > Races_DriverStandings.Points OR (b.Points = Races_DriverStandings.Points AND b.DriverID < Races_DriverStandings.DriverID))) \
             WHERE RaceFormula IN (2, 3) AND SeasonID = {season} AND Position = 0"
        ),
        [],
    )
    .map_err(sql)
}

const LOCK_AHEAD_DAYS: i64 = 3;

fn engagement_days(conn: &Connection, today: i64) -> Result<Vec<i64>> {
    conn.prepare(&format!(
        "SELECT DISTINCT Day FROM main.Seasons_Deadlines WHERE DeadlineType = {SPONSOR_ENGAGEMENT_START} AND Day >= ?1 ORDER BY Day"
    ))
    .and_then(|mut s| s.query_map([today], |r| r.get(0))?.collect())
    .map_err(sql)
}

pub fn repair_engagement(conn: &Connection) -> Result<usize> {
    repair_engagement_noted(conn, &mut Vec::new())
}

pub fn repair_engagement_noted(conn: &Connection, facts: &mut Vec<String>) -> Result<usize> {
    if !exists(conn, "main", "Player_State")? || !exists(conn, "main", "Seasons_Deadlines")? {
        facts.push("no Player_State or Seasons_Deadlines table".into());
        return Ok(0);
    }
    let today = one(conn, "SELECT Day FROM main.Player_State")?;
    let stuck = engagement_days(conn, today)?;
    let on_start_day = stuck.contains(&today);
    let mut moved = 0;
    let mut moves: Vec<(i64, i64)> = Vec::new();
    for day in stuck.iter().copied().filter(|d| dates::anchored(*d)) {
        let target = day + 2;
        let mut here = conn
            .execute(
                &format!(
                    "DELETE FROM main.Seasons_Deadlines WHERE DeadlineType = {SPONSOR_ENGAGEMENT_START} AND Day = ?1 \
                     AND EXISTS (SELECT 1 FROM main.Seasons_Deadlines t WHERE t.SeasonID = Seasons_Deadlines.SeasonID \
                     AND t.DeadlineType = {SPONSOR_ENGAGEMENT_START} AND t.Day = ?2)"
                ),
                [day, target],
            )
            .map_err(sql)?;
        here += conn
            .execute(
                &format!(
                    "UPDATE main.Seasons_Deadlines SET Day = ?2 WHERE DeadlineType = {SPONSOR_ENGAGEMENT_START} AND Day = ?1"
                ),
                [day, target],
            )
            .map_err(sql)?;
        if here > 0 {
            moves.push((day, target));
        }
        moved += here;
    }
    let ahead = engagement_days(conn, today)?;
    let (locked, lock) = lock_player_engagement(conn, today, on_start_day, &ahead)?;
    let mut parts = vec![format!("day {today}"), format!("type 16 on {stuck:?}")];
    if !moves.is_empty() {
        let list: Vec<String> = moves.iter().map(|(a, b)| format!("{a} to {b}")).collect();
        parts.push(format!("moved {}", list.join(", ")));
    }
    parts.push(lock);
    if moved + locked == 0 {
        parts.push(match stuck.contains(&today) {
            true => format!("nothing to repair on day {today}"),
            false => format!("nothing to repair on day {today} (no type-16 today)"),
        });
    }
    facts.push(parts.join("; "));
    Ok(moved + locked)
}

fn lock_player_engagement(
    conn: &Connection,
    today: i64,
    on_start_day: bool,
    ahead: &[i64],
) -> Result<(usize, String)> {
    if !exists(conn, "main", "Sponsorship_EngagementActivities_Locks")? || !exists(conn, "main", "Player")? {
        return Ok((0, "no lock table or Player table".into()));
    }
    let teams: Vec<i64> = conn
        .prepare("SELECT TeamID FROM main.Player WHERE TeamID IS NOT NULL")
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(sql)?;
    let team = format!("team {teams:?}");
    let next = ahead.first().copied();
    let near = next.filter(|d| d - today <= LOCK_AHEAD_DAYS);
    if !on_start_day && near.is_none() {
        return Ok((
            0,
            match next {
                Some(d) => format!(
                    "{team} lock not written (not a type-16 day; the next type-16 day {d} is {} days ahead)",
                    d - today
                ),
                None => format!("{team} lock not written (no type-16 day ahead)"),
            },
        ));
    }
    let inserted = conn
        .execute(
            "INSERT OR IGNORE INTO main.Sponsorship_EngagementActivities_Locks (TeamID) \
             SELECT TeamID FROM main.Player WHERE TeamID IS NOT NULL \
             AND TeamID NOT IN (SELECT TeamID FROM main.Sponsorship_EngagementActivities_Locks WHERE TeamID IS NOT NULL)",
            [],
        )
        .map_err(sql)?;
    let why = match near {
        Some(d) if d == today => "type-16 today".to_string(),
        Some(d) => format!("type-16 day {d} is {} days ahead", d - today),
        None => "the start day was moved".to_string(),
    };
    Ok((
        inserted,
        match inserted {
            0 => format!("{team} lock already there ({why})"),
            _ => format!("{team} lock inserted ({why})"),
        },
    ))
}

pub fn repair_feeder(conn: &Connection) -> Result<usize> {
    if !exists(conn, "main", "Player_State")? {
        return Ok(0);
    }
    let season = one(conn, "SELECT CurrentSeason FROM main.Player_State")?;
    rank_feeder(conn, season - 1)
}

pub fn tutorial_fact(conn: &Connection) -> Option<String> {
    if !exists(conn, "main", TUTORIAL).ok()? || !exists(conn, "main", TUTORIAL_GATE).ok()? {
        return None;
    }
    let setting: Option<i64> = conn
        .query_row(
            &format!("SELECT TutorialIsActiveSetting FROM {TUTORIAL_GATE} LIMIT 1"),
            [],
            |r| r.get(0),
        )
        .ok();
    let row = |name: &str| -> String {
        conn.query_row(
            &format!("SELECT State, CurrentStep, UnlockDay FROM {TUTORIAL} WHERE Name = ?1"),
            [name],
            |r| {
                Ok(format!(
                    "{name} state {} step {} unlock {}",
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_else(|| "-".into()),
                    r.get::<_, Option<i64>>(2)?.map_or("-".into(), |d| d.to_string())
                ))
            },
        )
        .unwrap_or_else(|_| format!("{name} none"))
    };
    Some(format!(
        "tutorial setting {}; {}; {}",
        setting.map_or("-".into(), |v| v.to_string()),
        row("TM1_Introduction"),
        row("TM2_Emails")
    ))
}

pub fn release_tutorial(conn: &Connection, fresh_only: bool) -> Result<bool> {
    if !exists(conn, "main", TUTORIAL)? || !exists(conn, "main", TUTORIAL_GATE)? {
        return Ok(false);
    }
    let on = one(
        conn,
        &format!("SELECT count(*) FROM {TUTORIAL_GATE} WHERE TutorialIsActiveSetting = 1"),
    )? > 0;
    let fresh = one(
        conn,
        &format!(
            "SELECT count(*) FROM {TUTORIAL} WHERE Name = 'TM1_Introduction' \
             AND ((State = 2 AND CurrentStep IN ('TM1-01', 'TM1-02')) OR (State IN (0, 1) AND CurrentStep IS NULL))"
        ),
    )? > 0;
    if !on || (fresh_only && !fresh) {
        return Ok(false);
    }
    conn.execute_batch(&format!(
        "UPDATE {TUTORIAL} SET State = 0, CurrentStep = NULL, PlayerStepReferenceID = NULL, PlayerStepType = NULL, StaffID = NULL, UnlockDay = 0;\
         UPDATE {TUTORIAL} SET StaffID = 1 WHERE Name = 'TM1_Introduction' AND EXISTS (SELECT 1 FROM Staff_BasicData WHERE StaffID = 1);\
         UPDATE {TUTORIAL} SET UnlockDay = (SELECT Day FROM Player_State) + 5 WHERE Name = 'TM2_Emails';\
         UPDATE {TUTORIAL_GATE} SET TutorialIsActiveSetting = 0;"
    ))
    .map_err(sql)?;
    Ok(true)
}

pub(super) fn names(conn: &Connection, q: &str) -> Result<Vec<String>> {
    conn.prepare(q)
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(sql)
}

fn create_if_missing(text: &str) -> String {
    for kind in ["CREATE TABLE ", "CREATE UNIQUE INDEX ", "CREATE INDEX "] {
        if let Some(rest) = text.strip_prefix(kind) {
            return format!("{kind}IF NOT EXISTS {rest}");
        }
    }
    text.to_string()
}

fn definition(conn: &Connection, kind: &str, name: &str) -> Result<String> {
    conn.query_row(
        "SELECT sql FROM s.sqlite_master WHERE type = ?1 AND name = ?2",
        [kind, name],
        |r| r.get(0),
    )
    .map_err(sql)
}

pub(super) fn hold_triggers(conn: &Connection) -> Result<Vec<(String, String)>> {
    hold_triggers_but(conn, |_| false)
}

fn hold_triggers_but(conn: &Connection, keep: fn(&str) -> bool) -> Result<Vec<(String, String)>> {
    let held: Vec<(String, String)> = conn
        .prepare(
            "SELECT name, sql FROM main.sqlite_master WHERE type = 'trigger' AND sql IS NOT NULL ORDER BY rowid",
        )
        .and_then(|mut s| {
            s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<(String, String)>>>()
        })
        .map_err(sql)?
        .into_iter()
        .filter(|(name, _)| !keep(name))
        .collect::<Vec<_>>();
    for (name, _) in &held {
        conn.execute_batch(&format!("DROP TRIGGER main.{}", quote(name)))
            .map_err(sql)?;
    }
    Ok(held)
}

pub(super) const AGE_TRIGGER: &str = "SW_GeneratedStaffAge_OnDay";
pub(super) const JUNIOR_TRIGGERS: &str = "SW_Juniors_";

fn fires_at_birth(trigger: &str) -> bool {
    trigger == AGE_TRIGGER || trigger.starts_with(JUNIOR_TRIGGERS)
}

pub(super) fn age_at_birth(conn: &Connection) -> Result<()> {
    let triggers = names(conn, "SELECT name FROM main.sqlite_master WHERE type = 'trigger'")?;
    if !triggers.iter().any(|name| fires_at_birth(name)) {
        return Ok(());
    }
    let held = hold_triggers_but(conn, fires_at_birth)?;
    let fired = conn
        .execute_batch("UPDATE Player_State SET Day = Day")
        .map_err(sql);
    release_triggers(conn, &held)?;
    fired
}

pub(super) fn release_triggers(conn: &Connection, held: &[(String, String)]) -> Result<()> {
    for (name, text) in held {
        let back = one(
            conn,
            &format!(
                "SELECT count(*) FROM main.sqlite_master WHERE type = 'trigger' AND name = '{}'",
                name.replace('\'', "''")
            ),
        )?;
        if back == 0 {
            conn.execute_batch(text).map_err(sql)?;
        }
    }
    Ok(())
}

pub(super) fn custom_objects(conn: &Connection) -> Result<()> {
    let own = [MARKER, EXTRA];
    let skip = own.map(|n| format!("'{n}'")).join(", ");
    let tables = names(
        conn,
        &format!(
            "SELECT name FROM s.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' \
             AND name NOT IN ({skip}) AND name NOT IN (SELECT name FROM v.sqlite_master WHERE type = 'table') ORDER BY name"
        ),
    )?;
    for t in &tables {
        conn.execute_batch(&create_if_missing(&definition(conn, "table", t)?))
            .map_err(sql)?;
        let into: Vec<String> = columns(conn, "main", t)?
            .into_iter()
            .map(|c| c.0)
            .filter(|c| {
                columns(conn, "s", t)
                    .map(|s| s.iter().any(|x| &x.0 == c))
                    .unwrap_or(false)
            })
            .collect();
        let list = join(&into, "");
        conn.execute_batch(&format!(
            "INSERT OR REPLACE INTO main.{} ({list}) SELECT {list} FROM s.{}",
            quote(t),
            quote(t)
        ))
        .map_err(sql)?;
    }
    for t in &tables {
        let indexes = names(
            conn,
            &format!(
                "SELECT name FROM s.sqlite_master WHERE type = 'index' AND sql IS NOT NULL AND tbl_name = '{}' ORDER BY name",
                t.replace('\'', "''")
            ),
        )?;
        for i in indexes {
            conn.execute_batch(&create_if_missing(&definition(conn, "index", &i)?))
                .map_err(sql)?;
        }
    }
    let triggers = names(
        conn,
        "SELECT name FROM s.sqlite_master WHERE type = 'trigger' \
         AND name NOT IN (SELECT name FROM v.sqlite_master WHERE type = 'trigger') ORDER BY rowid",
    )?;
    for t in triggers {
        conn.execute_batch(&format!("DROP TRIGGER IF EXISTS main.{}", quote(&t)))
            .map_err(sql)?;
        conn.execute_batch(&juniors::readable(definition(conn, "trigger", &t)?))
            .map_err(sql)?;
    }
    Ok(())
}

pub(super) fn chassis(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "UPDATE main.Parts_Designs_StatValues AS m SET Value = x.target, \
         UnitValue = CASE x.ps WHEN 7 THEN 3 + x.target * 0.002 WHEN 8 THEN 5 + x.target * 0.002 WHEN 9 THEN 7 + x.target * 0.001 ELSE x.target * 0.1 END, \
         ExpertiseEffect = m.ExpertiseEffect + (x.target - m.Value) / 1000 \
         FROM (SELECT d.DesignID AS did, ss.PartStat AS ps, ss.Expertise AS target \
               FROM main.Parts_Designs d \
               JOIN s.Parts_TeamExpertise ss ON ss.TeamID = d.TeamID AND ss.PartType = d.PartType \
               WHERE d.DesignID > (SELECT COALESCE(MAX(DesignID), 0) FROM v.Parts_Designs) \
               AND d.PartType BETWEEN 3 AND 8 \
               AND d.TeamID IN (SELECT a.TeamID FROM s.Parts_TeamExpertise a \
                   JOIN v.Parts_TeamExpertise b ON b.TeamID = a.TeamID AND b.PartType = a.PartType AND b.PartStat = a.PartStat \
                   WHERE a.Expertise <> b.Expertise)) AS x \
         WHERE m.DesignID = x.did AND m.PartStat = x.ps",
    )
    .map_err(sql)
}

fn expertise(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "UPDATE main.Parts_TeamExpertise AS m SET Expertise = m.Expertise + (ss.Expertise - vv.Expertise), \
         SeasonStartExpertise = m.SeasonStartExpertise + (ss.Expertise - vv.Expertise) \
         FROM v.Parts_TeamExpertise AS vv, s.Parts_TeamExpertise AS ss \
         WHERE m.TeamID = ss.TeamID AND m.PartType = ss.PartType AND m.PartStat = ss.PartStat \
         AND vv.TeamID = ss.TeamID AND vv.PartType = ss.PartType AND vv.PartStat = ss.PartStat \
         AND ss.Expertise IS NOT vv.Expertise",
    )
    .map_err(sql)
}

fn drop_race_children(conn: &Connection, first: i64) -> Result<()> {
    delete_race_children(conn, &format!("SeasonID >= {first}"))
}

fn delete_race_children(conn: &Connection, cond: &str) -> Result<()> {
    let mut links: Vec<(String, String)> = Vec::new();
    for table in tables(conn, "main")? {
        let found: Vec<(String, String)> = conn
            .prepare(&format!("PRAGMA main.foreign_key_list({})", quote(&table)))
            .and_then(|mut s| {
                s.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(sql)?
            .into_iter()
            .filter(|(to, _, key)| to == "Races" && key.as_deref().is_none_or(|k| k == "RaceID"))
            .map(|(_, from, _)| (table.clone(), from))
            .collect();
        links.extend(found);
    }
    for (table, column) in links {
        conn.execute_batch(&format!(
            "DELETE FROM main.{} WHERE {} IN (SELECT RaceID FROM main.Races WHERE {cond})",
            quote(&table),
            quote(&column)
        ))
        .map_err(sql)?;
    }
    Ok(())
}

pub(super) fn races(conn: &Connection, base: i64, year: i64, w1: i64) -> Result<()> {
    let weather = WEATHER.join(", ");
    let pick = |c: &str, fallback: &str| format!("COALESCE(w.{c}, {fallback})");
    let mid = "(t.TemperatureMin + t.TemperatureMax) / 2";
    let list = [
        pick("RainPractice", "0"),
        pick("TemperaturePractice", mid),
        pick("WeatherStatePractice", "2"),
        pick("RainQualifying", "0"),
        pick("TemperatureQualifying", mid),
        pick("WeatherStateQualifying", "2"),
        pick("RainRace", "0"),
        pick("TemperatureRace", mid),
        pick("WeatherStateRace", "2"),
    ]
    .join(", ");
    let cols = format!("SeasonID, Day, TrackID, State, {weather}, WeekendType");
    let first = year.min(base);
    let week = "COALESCE(t.WeekOfYear, st.WeekOfYear)";
    let weekday = "COALESCE(t.StartingWeekDay, st.StartingWeekDay)";
    let kind = "COALESCE(t.WeekendType, st.WeekendType, 0)";
    let join = "main.Races_Templates t LEFT JOIN s.Races_Templates st ON st.TrackID = t.TrackID";
    let undated = names(
        conn,
        &format!(
            "SELECT CAST(t.TrackID AS TEXT) FROM {join} WHERE t.Disabled = 0 AND ({week} IS NULL OR {weekday} IS NULL) ORDER BY t.TrackID"
        ),
    )?;
    if !undated.is_empty() {
        return Err(Error::Other(format!(
            "the season's calendar turns on the tracks {} but gives them no week of the year or starting weekday",
            undated.join(", ")
        )));
    }
    drop_race_children(conn, first)?;
    conn.execute_batch(&format!(
        "CREATE TEMP TABLE _w AS SELECT TrackID, {weather} FROM main.Races WHERE SeasonID = {base};\
         DELETE FROM main.Races WHERE SeasonID >= {first};\
         CREATE TEMP TABLE _new AS SELECT {cols} FROM main.Races WHERE 0;\
         INSERT INTO _new ({cols}) \
         SELECT {year}, {w1} + 7 * {week} + {weekday} + 2, t.TrackID, 0, {list}, {kind} \
         FROM {join} LEFT JOIN _w w ON w.TrackID = t.TrackID WHERE t.Disabled = 0;"
    ))
    .map_err(sql)?;
    if exists(conn, "s", EXTRA)? {
        conn.execute_batch(&format!(
            "INSERT INTO _new ({cols}) \
             SELECT {year}, e.Day, e.TrackID, 0, {first}, e.WeekendType FROM s.{EXTRA} e \
             LEFT JOIN _new f ON f.TrackID = e.TrackID AND f.Day = (SELECT MIN(Day) FROM _new WHERE TrackID = e.TrackID);",
            first = WEATHER.iter().map(|c| format!("f.{c}")).collect::<Vec<_>>().join(", ")
        ))
        .map_err(sql)?;
    }
    conn.execute_batch(&format!(
        "UPDATE sqlite_sequence SET seq = (SELECT COALESCE(MAX(RaceID), 0) FROM main.Races) WHERE name = 'Races';\
         INSERT INTO main.Races ({cols}) SELECT {cols} FROM _new ORDER BY Day;\
         DROP TABLE _new; DROP TABLE _w;"
    ))
    .map_err(sql)
}

pub(super) fn standings(conn: &Connection, base: i64, year: i64, custom: bool) -> Result<()> {
    let first = year.min(base);
    let (driver_grid, team_grid) = match custom {
        true => (
            "(k.TeamID BETWEEN 1 AND 10 OR k.TeamID = 32)",
            "(t.TeamID BETWEEN 1 AND 10 OR t.TeamID = 32)",
        ),
        false => ("k.TeamID BETWEEN 1 AND 10", "t.TeamID BETWEEN 1 AND 10"),
    };
    conn.execute_batch(&format!(
        "CREATE TEMP TABLE _ds AS SELECT * FROM main.Races_DriverStandings WHERE SeasonID = {base} AND RaceFormula <> 1;\
         CREATE TEMP TABLE _hs AS SELECT * FROM main.Races_DriverStandings WHERE SeasonID >= {first} AND SeasonID < {year} AND RaceFormula <> 1 AND Position > 0;\
         DELETE FROM main.Races_DriverStandings WHERE SeasonID >= {first};\
         DELETE FROM main.Races_TeamStandings WHERE SeasonID >= {first} AND RaceFormula = 1;"
    ))
    .map_err(sql)?;
    history::fill(conn, "s", first, year)?;
    conn.execute_batch(&format!(
        "INSERT INTO main.Races_DriverStandings (SeasonID, DriverID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula) \
         SELECT {year}, c.StaffID, 0, ROW_NUMBER() OVER (ORDER BY p.Position IS NULL, p.Position, c.TeamID, c.PosInTeam), 0, 0, 1 \
         FROM (SELECT k.StaffID, MIN(k.TeamID) AS TeamID, MIN(k.PosInTeam) AS PosInTeam FROM main.Staff_Contracts k \
               JOIN main.Staff_GameData g ON g.StaffID = k.StaffID AND g.StaffType = 0 \
               WHERE k.ContractType = 0 AND {driver_grid} AND k.PosInTeam IN (1, 2) GROUP BY k.StaffID) c \
         LEFT JOIN main.Races_DriverStandings p ON p.SeasonID = {year} - 1 AND p.RaceFormula = 1 AND p.DriverID = c.StaffID;\
         INSERT INTO main.Races_DriverStandings (SeasonID, DriverID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula) \
         SELECT {year}, DriverID, 0, 0, 0, 0, RaceFormula FROM _ds;\
         INSERT OR IGNORE INTO main.Races_DriverStandings (SeasonID, DriverID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula) \
         SELECT SeasonID, DriverID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula FROM _hs;\
         DROP TABLE _ds; DROP TABLE _hs;\
         CREATE TEMP TABLE _ts AS SELECT * FROM main.Races_TeamStandings WHERE SeasonID = {base} AND RaceFormula <> 1;\
         DELETE FROM main.Races_TeamStandings WHERE SeasonID >= {first} AND (SeasonID >= {year} OR RaceFormula <> 1);\
         INSERT INTO main.Races_TeamStandings (SeasonID, TeamID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula) \
         SELECT {year}, t.TeamID, 0, ROW_NUMBER() OVER (ORDER BY p.Position IS NULL, p.Position, t.TeamID), 0, 0, 1 \
         FROM main.Teams t LEFT JOIN main.Races_TeamStandings p ON p.SeasonID = {year} - 1 AND p.RaceFormula = 1 AND p.TeamID = t.TeamID \
         WHERE {team_grid};\
         INSERT INTO main.Races_TeamStandings (SeasonID, TeamID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula) \
         SELECT {year}, TeamID, 0, 0, 0, 0, RaceFormula FROM _ts;\
         DROP TABLE _ts;"
    ))
    .map_err(sql)?;
    Ok(())
}

pub(super) fn previous_season(conn: &Connection, year: i64) -> Result<()> {
    let before = year - 1;
    conn.execute_batch(&format!(
        "INSERT INTO main.Seasons (SeasonID) SELECT {before} \
         WHERE NOT EXISTS (SELECT 1 FROM main.Seasons WHERE SeasonID = {before});\
         INSERT INTO main.Parts_TeamHistory (SeasonID, TeamID, EngineManufacturer) \
         SELECT {before}, TeamID, EngineManufacturer FROM main.Parts_TeamHistory c WHERE c.SeasonID = {year} \
         AND NOT EXISTS (SELECT 1 FROM main.Parts_TeamHistory p WHERE p.SeasonID = {before} AND p.TeamID = c.TeamID);\
         INSERT INTO main.Board_TeamRating (TeamID, SeasonID, PtsFromConstructorResults, PtsFromDriverResults, \
         PtsFromSeasonsEntered, PtsFromChampionshipsWon, PtsFromNewTeamHype) \
         SELECT TeamID, {before}, PtsFromConstructorResults, PtsFromDriverResults, PtsFromSeasonsEntered, \
         PtsFromChampionshipsWon, PtsFromNewTeamHype FROM main.Board_TeamRating c WHERE c.SeasonID = {year} \
         AND NOT EXISTS (SELECT 1 FROM main.Board_TeamRating p WHERE p.SeasonID = {before} AND p.TeamID = c.TeamID);\
         INSERT INTO main.Board_Confidence (Season, Confidence) SELECT {before}, Confidence FROM main.Board_Confidence \
         WHERE Season = {year} AND NOT EXISTS (SELECT 1 FROM main.Board_Confidence WHERE Season = {before});\
         INSERT INTO main.Races_TeamStandings (SeasonID, TeamID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula) \
         SELECT {before}, TeamID, Points, Position, 0, 0, RaceFormula FROM main.Races_TeamStandings c WHERE c.SeasonID = {year} \
         AND NOT EXISTS (SELECT 1 FROM main.Races_TeamStandings p WHERE p.SeasonID = {before} AND p.RaceFormula = c.RaceFormula);\
         INSERT INTO main.Races_DriverStandings (SeasonID, DriverID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula) \
         SELECT {before}, DriverID, Points, Position, 0, 0, RaceFormula FROM main.Races_DriverStandings c WHERE c.SeasonID = {year} \
         AND NOT EXISTS (SELECT 1 FROM main.Races_DriverStandings p WHERE p.SeasonID = {before} AND p.RaceFormula = c.RaceFormula);"
    ))
    .map_err(sql)
}

pub(super) fn current_season_objectives(conn: &Connection, year: i64) -> Result<()> {
    conn.execute_batch(&format!(
        "UPDATE main.Board_SeasonObjectives SET SeasonID = {year} \
         WHERE NOT EXISTS (SELECT 1 FROM main.Board_SeasonObjectives WHERE SeasonID = {year}) \
         AND SeasonID = (SELECT MAX(SeasonID) FROM main.Board_SeasonObjectives)"
    ))
    .map_err(sql)
}

const CALENDAR_DAYS: &str = "Staff_PitCrew_DevelopmentPlan";

pub(super) const NEVER_DAY: i64 = 90000;

const PARK: i64 = 1_000_000;

pub(super) fn day_expr(col: &str, delta: i64, yd: i64) -> String {
    let date = format!("date('1899-12-30', '+' || {col} || ' days')");
    format!(
        "CASE WHEN {col} < 40000 OR {col} >= {NEVER_DAY} THEN {col} \
         WHEN strftime('%d', {date}) = '01' OR strftime('%m-%d', {date}) = '12-31' THEN {} \
         ELSE {col} - {delta} END",
        same_date(col, yd)
    )
}

fn calendar_expr(col: &str, yd: i64) -> String {
    format!(
        "CASE WHEN {col} < 40000 THEN {col} ELSE {} END",
        same_date(col, yd)
    )
}

fn same_date(col: &str, yd: i64) -> String {
    let date = format!("date('1899-12-30', '+' || {col} || ' days')");
    format!(
        "CAST(julianday(printf('%04d-%s', CAST(strftime('%Y', {date}) AS INTEGER) - {yd}, strftime('%m-%d', {date}))) - julianday('1899-12-30') AS INTEGER)"
    )
}

pub(super) fn deadline_day(kind: i64, day: i64, delta: i64, yd: i64) -> i64 {
    let shifted = dates::shift_day(day, delta, yd);
    match kind == SPONSOR_ENGAGEMENT_START && !dates::anchored(day) && dates::anchored(shifted) {
        true => shifted + 2,
        false => shifted,
    }
}

pub(super) fn deadlines(conn: &Connection, year: i64, delta: i64, yd: i64) -> Result<()> {
    let rows: Vec<(i64, i64)> = conn
        .prepare("SELECT DeadlineType, Day FROM Seasons_Deadlines ORDER BY Day, DeadlineType")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    conn.execute_batch("DELETE FROM Seasons_Deadlines").map_err(sql)?;
    let mut insert = conn
        .prepare("INSERT INTO Seasons_Deadlines (SeasonID, DeadlineType, Day) VALUES (?1, ?2, ?3) ON CONFLICT (SeasonID, DeadlineType, Day) DO NOTHING")
        .map_err(sql)?;
    for (kind, day) in rows {
        insert
            .execute(rusqlite::params![year, kind, deadline_day(kind, day, delta, yd)])
            .map_err(sql)?;
    }
    Ok(())
}

const TESTING_START: i64 = 11;
const TESTING_END: i64 = 12;
const SPONSOR_SELECTION: i64 = 15;

fn testing_days(conn: &Connection, year: i64, w1: i64) -> Result<Option<[(i64, i64); 3]>> {
    if !exists(conn, "main", "Seasons_PreSeasonTesting")? {
        return Ok(None);
    }
    let testing: Option<(i64, i64, i64)> = conn
        .query_row(
            "SELECT WeeksBeforeFirstRace, FirstDayOfWeek, Length FROM Seasons_PreSeasonTesting ORDER BY PeriodID LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let first: Option<i64> = conn
        .query_row(
            &format!("SELECT MIN(Day) FROM Races WHERE SeasonID = {year}"),
            [],
            |r| r.get(0),
        )
        .map_err(sql)?;
    let (Some((weeks, first_day, length)), Some(first)) = (testing, first) else {
        return Ok(None);
    };
    let race_week = first - (first - w1).rem_euclid(7);
    let start = race_week - 7 * weeks + first_day;
    let end = start + (length - 1).max(0);
    Ok(Some([
        (TESTING_START, start),
        (TESTING_END, end),
        (SPONSOR_SELECTION, end),
    ]))
}

pub(super) fn testing_deadlines(conn: &Connection, year: i64, w1: i64) -> Result<()> {
    let Some(days) = testing_days(conn, year, w1)? else {
        return Ok(());
    };
    for (kind, day) in days {
        conn.execute(
            "DELETE FROM Seasons_Deadlines WHERE SeasonID = ?1 AND DeadlineType = ?2 AND Day > \
             (SELECT MIN(Day) FROM Seasons_Deadlines WHERE SeasonID = ?1 AND DeadlineType = ?2)",
            rusqlite::params![year, kind],
        )
        .map_err(sql)?;
        conn.execute(
            "UPDATE Seasons_Deadlines SET Day = ?1 WHERE SeasonID = ?2 AND DeadlineType = ?3",
            rusqlite::params![day, year, kind],
        )
        .map_err(sql)?;
    }
    Ok(())
}

pub fn repair_save(conn: &Connection) -> Result<usize> {
    repair_save_noted(conn, &mut Vec::new())
}

pub fn repair_save_noted(conn: &Connection, skipped: &mut Vec<String>) -> Result<usize> {
    repair_save_done(conn, skipped, &mut Vec::new())
}

pub const FEEDER: &str = "feeder";
pub const ENGAGEMENT: &str = "engagement";
pub const REALIGN: &str = "realign";
pub const POWERTRAINS: &str = "powertrains";
pub const CADILLAC: &str = "cadillac";
pub const CADILLAC_GAPS: &str = "cadillac_gaps";
pub const FEEDER_EXPIRED: &str = "feeder_expired";
pub const FEEDER_DUPLICATES: &str = "feeder_duplicates";
pub const FEEDER_SEASON: &str = "feeder_season";
pub const SEAT_STANDINGS: &str = "seat_standings";
pub const FIGURES: &str = "part_figures";
pub const DESIGN_SCREEN: &str = "design_screen";
pub const ENGINEERS: &str = "race_engineers";
pub const ALLOCATION: &str = "part_allocation";
pub const STAT_ROLES: &str = "stat_roles";

pub fn repair_save_done(
    conn: &Connection,
    skipped: &mut Vec<String>,
    done: &mut Vec<&'static str>,
) -> Result<usize> {
    repair_save_facts(conn, skipped, done, &mut Vec::new())
}

pub fn repair_save_facts(
    conn: &Connection,
    skipped: &mut Vec<String>,
    done: &mut Vec<&'static str>,
    facts: &mut Vec<String>,
) -> Result<usize> {
    let mut changed = 0;
    facts.extend(tutorial_fact(conn));
    facts.extend(custom_team::doubled_seats(conn));
    facts.extend(staff_ids::moved_fact(conn)?);
    let watched = feeder_season_triggers(conn)?;
    for (name, n) in [
        (FEEDER, repair_feeder(conn)?),
        (ENGAGEMENT, {
            let mut seen = Vec::new();
            let n = guarded(conn, ENGAGEMENT, skipped, |c| {
                repair_engagement_noted(c, &mut seen)
            })?;
            facts.extend(seen);
            n
        }),
        (super::second_season::NAME, {
            let mut seen = Vec::new();
            let n = guarded(conn, super::second_season::NAME, skipped, |c| {
                super::second_season::repair(c, &mut seen)
            })?;
            facts.extend(seen);
            n
        }),
        (super::second_season::LATER, {
            let mut seen = Vec::new();
            let n = guarded(conn, super::second_season::LATER, skipped, |c| {
                super::second_season::repair_later(c, &mut seen)
            })?;
            facts.extend(seen);
            n
        }),
        (REALIGN, guarded(conn, REALIGN, skipped, realign_testing)?),
        (CADILLAC, guarded(conn, CADILLAC, skipped, repair_cadillac)?),
        (
            CADILLAC_GAPS,
            guarded(conn, CADILLAC_GAPS, skipped, repair_cadillac_gaps)?,
        ),
        (super::cadillac::NAME, {
            let mut seen = Vec::new();
            let n = guarded(conn, super::cadillac::NAME, skipped, |c| {
                super::cadillac::repair(c, &mut seen)
            })?;
            facts.extend(seen);
            n
        }),
        (
            FEEDER_EXPIRED,
            guarded(conn, FEEDER_EXPIRED, skipped, repair_feeder_expired)?,
        ),
        (
            FEEDER_DUPLICATES,
            guarded(conn, FEEDER_DUPLICATES, skipped, repair_feeder_duplicates)?,
        ),
        (FEEDER_SEASON, {
            let mut seen = Vec::new();
            let failed = skipped.len();
            let n = guarded(conn, FEEDER_SEASON, skipped, |c| {
                repair_feeder_season_noted(c, &mut seen)
            })?;
            if skipped.len() == failed {
                facts.extend(seen);
            }
            n
        }),
        (
            SEAT_STANDINGS,
            guarded(conn, SEAT_STANDINGS, skipped, repair_seat_standings)?,
        ),
        (STAT_ROLES, {
            let mut seen = Vec::new();
            let mut left = Vec::new();
            let n = guarded(conn, STAT_ROLES, skipped, |c| {
                staff_ids::repair_roles(c, &mut seen, &mut left)
            })?;
            facts.extend(seen);
            skipped.extend(left.into_iter().map(|why| format!("{STAT_ROLES}: {why}")));
            n
        }),
        (POWERTRAINS, {
            let mut left = Vec::new();
            let mut told = Vec::new();
            let n = guarded(conn, POWERTRAINS, skipped, |c| {
                powertrains_told(c, &mut left, &mut told)
            })?;
            if n > 0 {
                facts.extend(told);
            }
            skipped.extend(left.into_iter().map(|why| format!("{POWERTRAINS}: {why}")));
            n
        }),
        (super::bonuses::NAME, {
            let mut seen = Vec::new();
            let n = guarded(conn, super::bonuses::NAME, skipped, |c| {
                super::bonuses::repair(c, &mut seen)
            })?;
            facts.extend(seen);
            n
        }),
        (FIGURES, guarded(conn, FIGURES, skipped, figures::repair)?),
        (
            DESIGN_SCREEN,
            guarded(conn, DESIGN_SCREEN, skipped, figures::repair_design_screen)?,
        ),
        (ENGINEERS, {
            let mut told = Vec::new();
            let n = guarded(conn, ENGINEERS, skipped, |c| engineers::repair_told(c, &mut told))?;
            if n > 0 {
                facts.extend(told);
            }
            n
        }),
        (ALLOCATION, {
            let mut told = Vec::new();
            let n = guarded(conn, ALLOCATION, skipped, |c| {
                allocation::repair_told(c, &mut told)
            })?;
            if n > 0 {
                facts.extend(told);
            }
            n
        }),
    ] {
        if n > 0 {
            done.push(name);
        }
        changed += n;
    }
    changed += usize::from(watched != feeder_season_triggers(conn)?);
    Ok(changed)
}

fn repair_seat_standings(conn: &Connection) -> Result<usize> {
    if !exists(conn, "main", "Player_State")? || !custom_team::is_custom(conn)? {
        return Ok(0);
    }
    let season = one(conn, "SELECT CurrentSeason FROM main.Player_State")?;
    custom_team::seat_standings(conn, season)
}

pub(super) fn guarded(
    conn: &Connection,
    name: &str,
    skipped: &mut Vec<String>,
    repair: impl FnOnce(&Connection) -> Result<usize>,
) -> Result<usize> {
    conn.execute_batch(&format!("SAVEPOINT {name}")).map_err(sql)?;
    match repair(conn) {
        Ok(n) => {
            conn.execute_batch(&format!("RELEASE {name}")).map_err(sql)?;
            Ok(n)
        }
        Err(e) => {
            conn.execute_batch(&format!("ROLLBACK TO {name}; RELEASE {name}"))
                .map_err(sql)?;
            skipped.push(format!("{name}: {e}"));
            Ok(0)
        }
    }
}

const ALPINE: i64 = 5;
const ASTON_MARTIN: i64 = 10;
const WORKS_UNITS: i64 = 10;

pub const POWERTRAIN_CAREER: &str = "swofty.f1m-seasons-2026/2026";

fn customer_units(conn: &Connection) -> Result<Option<i64>> {
    let found: Vec<i64> = conn
        .prepare(&format!(
            "SELECT a.DesignID FROM main.Parts_Designs a \
             JOIN main.Parts_Designs b ON b.DesignID = a.DesignID + 1 AND b.TeamID = a.TeamID AND b.PartType = 1 \
             JOIN main.Parts_Designs c ON c.DesignID = a.DesignID + 2 AND c.TeamID = a.TeamID AND c.PartType = 2 \
             WHERE a.TeamID = {ASTON_MARTIN} AND a.PartType = 0 AND a.DesignID <> {WORKS_UNITS}"
        ))
        .and_then(|mut q| q.query_map([], |r| r.get(0))?.collect())
        .map_err(sql)?;
    Ok(match found[..] {
        [first] => Some(first),
        _ => None,
    })
}

pub fn repair_powertrains(conn: &Connection) -> Result<usize> {
    repair_powertrains_noted(conn, &mut Vec::new())
}

pub fn repair_powertrains_noted(conn: &Connection, left: &mut Vec<String>) -> Result<usize> {
    powertrains_told(conn, left, &mut Vec::new())
}

pub(super) fn powertrains_told(
    conn: &Connection,
    left: &mut Vec<String>,
    told: &mut Vec<String>,
) -> Result<usize> {
    for t in ["Parts_Designs", "Parts_CarLoadout", "Parts_Items", MARKER] {
        if !exists(conn, "main", t)? {
            return Ok(0);
        }
    }
    let career: Option<String> = conn
        .query_row(
            &format!("SELECT Value FROM main.{MARKER} WHERE Key = 'career'"),
            [],
            |r| r.get(0),
        )
        .ok();
    if career.as_deref() != Some(POWERTRAIN_CAREER) {
        return Ok(0);
    }
    let owned = |first: i64| {
        one(
            conn,
            &format!(
                "SELECT count(*) FROM main.Parts_Designs WHERE DesignID IN ({first}, {first} + 1, {first} + 2) \
                 AND TeamID = {ASTON_MARTIN} AND PartType = DesignID - {first}"
            ),
        )
    };
    let blank = one(
        conn,
        &format!(
            "SELECT count(*) FROM main.Parts_CarLoadout WHERE TeamID = {ALPINE} AND PartType IN (0, 1, 2) AND DesignID IS NULL"
        ),
    )?;
    if blank == 0 || owned(WORKS_UNITS)? != 3 {
        return Ok(0);
    }
    let Some(customer) = customer_units(conn)? else {
        return Ok(0);
    };
    let mut changed = conn
        .execute(
            &format!(
                "UPDATE main.Parts_Designs SET TeamID = {ALPINE} WHERE DesignID IN ({customer}, {customer} + 1, {customer} + 2) \
                 AND TeamID = {ASTON_MARTIN}"
            ),
            [],
        )
        .map_err(sql)?;
    let mut unfitted = Vec::new();
    let mut fitted = Vec::new();
    for (team, first) in [(ALPINE, customer), (ASTON_MARTIN, WORKS_UNITS)] {
        let pick = format!(
            "CASE WHEN (SELECT c.DesignID FROM main.Parts_Items c WHERE c.ItemID = Parts_CarLoadout.ItemID) = {first} + Parts_CarLoadout.PartType \
             THEN Parts_CarLoadout.ItemID ELSE (SELECT MIN(i.ItemID) FROM main.Parts_Items i WHERE i.DesignID = {first} + Parts_CarLoadout.PartType \
             AND i.AssociatedCar = Parts_CarLoadout.LoadoutID AND i.LastEquippedCar = Parts_CarLoadout.LoadoutID) END"
        );
        let missing: Vec<(i64, i64)> = conn
            .prepare(&format!(
                "SELECT LoadoutID, PartType FROM main.Parts_CarLoadout WHERE TeamID = {team} AND PartType IN (0, 1, 2) \
                 AND ({pick}) IS NULL ORDER BY LoadoutID, PartType"
            ))
            .and_then(|mut q| q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .map_err(sql)?;
        unfitted.extend(
            missing
                .into_iter()
                .map(|(car, part)| format!("team {team} car {car} part {part}")),
        );
        let slots = conn
            .execute(
                &format!(
                    "UPDATE main.Parts_CarLoadout SET DesignID = {first} + PartType, ItemID = {pick} \
                     WHERE TeamID = {team} AND PartType IN (0, 1, 2) AND ({pick}) IS NOT NULL"
                ),
                [],
            )
            .map_err(sql)?;
        fitted.push((slots, first));
        changed += slots;
    }
    if let [(alpine, theirs), (aston, works)] = fitted[..] {
        told.push(format!(
            "{POWERTRAINS}: fitted {alpine} of Alpine's units (designs {theirs} to {}) and {aston} of Aston Martin's (designs {works} to {})",
            theirs + 2,
            works + 2
        ));
    }
    if !unfitted.is_empty() {
        left.push(format!(
            "left {} as it was because no matching power unit is fitted to that car",
            unfitted.join(", ")
        ));
    }
    Ok(changed)
}

const POWERTRAIN_YEAR: i64 = 2026;
const FIRST_SEASON_END_DAY: i64 = 46388;

fn in_first_season(conn: &Connection) -> Result<bool> {
    let (season, day): (i64, i64) = conn
        .query_row("SELECT CurrentSeason, Day FROM main.Player_State", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(sql)?;
    if season != POWERTRAIN_YEAR || day >= FIRST_SEASON_END_DAY {
        return Ok(false);
    }
    Ok(one(
        conn,
        &format!("SELECT count(*) FROM main.Races_DriverStandings WHERE SeasonID > {POWERTRAIN_YEAR}"),
    )? == 0)
}

const CADILLAC_REPAIR: &str = include_str!("cadillac_repair.sql");

pub fn repair_cadillac(conn: &Connection) -> Result<usize> {
    for t in [
        "Staff_Contracts",
        "Staff_DriverData",
        "Teams",
        "Player",
        "Player_State",
        "Races_DriverStandings",
        "Races_TeamStandings",
        MARKER,
    ] {
        if !exists(conn, "main", t)? {
            return Ok(0);
        }
    }
    let career: Option<String> = conn
        .query_row(
            &format!("SELECT Value FROM main.{MARKER} WHERE Key = 'career'"),
            [],
            |r| r.get(0),
        )
        .ok();
    if career.as_deref() != Some(POWERTRAIN_CAREER) {
        return Ok(0);
    }
    if !in_first_season(conn)? {
        return Ok(0);
    }
    let wrong = one(
        conn,
        "SELECT (((SELECT count(*) FROM main.Staff_Contracts WHERE TeamID = 32 AND ContractType = 0 AND PosInTeam IN (1, 2) \
         AND StaffID NOT IN (8, 17) AND StaffID IN (SELECT StaffID FROM main.Staff_DriverData)) > 0 \
         AND NOT EXISTS (SELECT 1 FROM main.Staff_Contracts WHERE StaffID = 17 AND ContractType = 0)) \
         OR (NOT EXISTS (SELECT 1 FROM main.Races_TeamStandings WHERE TeamID = 32 AND RaceFormula = 1 \
              AND SeasonID = (SELECT CurrentSeason FROM main.Player_State)) \
            AND (SELECT COALESCE(SUM(Points), 0) FROM main.Races_TeamStandings WHERE RaceFormula = 1 \
              AND SeasonID = (SELECT CurrentSeason FROM main.Player_State)) = 0 \
            AND EXISTS (SELECT 1 FROM main.Staff_DriverData WHERE StaffID = 8) \
            AND EXISTS (SELECT 1 FROM main.Staff_DriverData WHERE StaffID = 17))) \
         AND EXISTS (SELECT 1 FROM main.Teams WHERE TeamID = 32) \
         AND NOT EXISTS (SELECT 1 FROM main.Player WHERE TeamID = 32)",
    )?;
    if wrong == 0 || custom_team::is_custom(conn)? {
        return Ok(0);
    }
    conn.execute_batch(CADILLAC_REPAIR).map_err(sql)?;
    Ok(1)
}

const CADILLAC_GAPS_REPAIR: &str = include_str!("cadillac_gaps_repair.sql");

pub fn repair_cadillac_gaps(conn: &Connection) -> Result<usize> {
    for t in [
        "Teams",
        "Parts_Designs",
        "Parts_Designs_StatValues",
        "Parts_Designs_BuildingEffects",
        "Parts_Designs_StaffEffects",
        "Races_PitCrewStandings",
        "Teams_Colours",
        "Teams_Custom_Livery",
        "Player_State",
        "Races_DriverStandings",
        MARKER,
    ] {
        if !exists(conn, "main", t)? {
            return Ok(0);
        }
    }
    let career: Option<String> = conn
        .query_row(
            &format!("SELECT Value FROM main.{MARKER} WHERE Key = 'career'"),
            [],
            |r| r.get(0),
        )
        .ok();
    if career.as_deref() != Some(POWERTRAIN_CAREER) {
        return Ok(0);
    }
    if !in_first_season(conn)? {
        return Ok(0);
    }
    if one(conn, "SELECT count(*) FROM main.Teams WHERE TeamID = 32")? == 0 || custom_team::is_marked(conn)? {
        return Ok(0);
    }
    let before = conn.total_changes();
    conn.execute_batch(CADILLAC_GAPS_REPAIR).map_err(sql)?;
    Ok((conn.total_changes() - before) as usize)
}

const FEEDER_EXPIRED_REPAIR: &str = include_str!("feeder_expired_repair.sql");
const FEEDER_DUPLICATES_REPAIR: &str = include_str!("feeder_duplicates_repair.sql");
const FEEDER_DUPLICATES_UPDATE: &str = include_str!("feeder_duplicates_update.sql");
const FEEDER_DUPLICATES_NUMBERS: &str = include_str!("feeder_duplicates_numbers.sql");

/// Whether `conn` is a career of the 2026 season with the tables the junior seats are kept in.
fn has_feeder_seats(conn: &Connection) -> Result<bool> {
    for t in [
        "Staff_Contracts",
        "Staff_DriverData",
        "Staff_GameData",
        "Staff_BasicData",
        "Player_State",
        MARKER,
    ] {
        if !exists(conn, "main", t)? {
            return Ok(false);
        }
    }
    let career: Option<String> = conn
        .query_row(
            &format!("SELECT Value FROM main.{MARKER} WHERE Key = 'career'"),
            [],
            |r| r.get(0),
        )
        .ok();
    Ok(career.as_deref() == Some(POWERTRAIN_CAREER))
}

/// Ends the junior race contracts that ran out before this season where another driver has the seat with a
/// contract that still runs. A seat whose only driver has a contract that ran out keeps the driver, and a
/// career in a race weekend is left alone until a later Play.
pub fn repair_feeder_expired(conn: &Connection) -> Result<usize> {
    if !has_feeder_seats(conn)? || !exists(conn, "main", "Races")? {
        return Ok(0);
    }
    conn.execute_batch("DROP TABLE IF EXISTS temp.feeder_expired;")
        .map_err(sql)?;
    let run = conn
        .execute_batch(FEEDER_EXPIRED_REPAIR)
        .map_err(sql)
        .and_then(|()| one(conn, "SELECT count(*) FROM temp.feeder_expired"));
    conn.execute_batch("DROP TABLE IF EXISTS temp.feeder_expired;")
        .map_err(sql)?;
    Ok(run? as usize)
}

pub fn repair_feeder_duplicates(conn: &Connection) -> Result<usize> {
    if !has_feeder_seats(conn)? {
        return Ok(0);
    }
    if one(
        conn,
        "SELECT count(*) FROM main.Staff_Contracts c WHERE c.ContractType = 0 AND c.TeamID BETWEEN 11 AND 31 \
         AND EXISTS (SELECT 1 FROM main.Staff_Contracts k WHERE k.StaffID = c.StaffID AND k.ContractType = 0 \
           AND k.TeamID BETWEEN 11 AND 31 AND (k.StartDay, k.TeamID, k.PosInTeam) < (c.StartDay, c.TeamID, c.PosInTeam))",
    )? == 0
    {
        return Ok(0);
    }
    conn.execute_batch("DROP TABLE IF EXISTS temp.feeder_seat; DROP TABLE IF EXISTS temp.feeder_pool;")
        .map_err(sql)?;
    let run = conn
        .execute_batch(FEEDER_DUPLICATES_REPAIR)
        .and_then(|()| conn.execute_batch(FEEDER_DUPLICATES_NUMBERS))
        .and_then(|()| conn.execute(FEEDER_DUPLICATES_UPDATE, []))
        .map_err(sql);
    conn.execute_batch("DROP TABLE IF EXISTS temp.feeder_seat; DROP TABLE IF EXISTS temp.feeder_pool;")
        .map_err(sql)?;
    run
}

const FEEDER_SEASON_REPAIR: &str = include_str!("feeder_season_repair.sql");
const FEEDER_SEASON_TRIGGER: &str = include_str!("feeder_season_trigger.sql");
const FEEDER_SEASON_RANK: &str = include_str!("feeder_season_rank.sql");

pub fn repair_feeder_season(conn: &Connection) -> Result<usize> {
    repair_feeder_season_noted(conn, &mut Vec::new())
}

const FEEDER_SEASON_TRIGGER_PREFIX: &str = "SW_FeederSeasonStandings";
const FEEDER_SEASON_TRIGGER_VERSION: u32 = 2;

fn feeder_season_triggers(conn: &Connection) -> Result<Vec<(u32, String)>> {
    let names: Vec<String> = conn
        .prepare("SELECT name FROM main.sqlite_master WHERE type = 'trigger' ORDER BY name")
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(sql)?;
    Ok(names
        .into_iter()
        .filter_map(|name| {
            let version = name
                .strip_prefix(FEEDER_SEASON_TRIGGER_PREFIX)?
                .strip_suffix("_OnDay")?;
            let version = match version {
                "" => 1,
                n => n.parse().ok()?,
            };
            Some((version, name))
        })
        .collect())
}

pub fn repair_feeder_season_noted(conn: &Connection, facts: &mut Vec<String>) -> Result<usize> {
    for t in [
        "Races_DriverStandings",
        "Races_FeatureRaceResults",
        "Races_SprintResults",
        "Races_QualifyingResults",
        "Staff_Contracts",
        "Staff_DriverData",
        "Teams",
        "Player_State",
        MARKER,
    ] {
        if !exists(conn, "main", t)? {
            return Ok(0);
        }
    }
    let career: Option<String> = conn
        .query_row(
            &format!("SELECT Value FROM main.{MARKER} WHERE Key = 'career'"),
            [],
            |r| r.get(0),
        )
        .ok();
    if career.as_deref() != Some(POWERTRAIN_CAREER) {
        return Ok(0);
    }
    let held = feeder_season_triggers(conn)?;
    for (_, older) in held.iter().filter(|(v, _)| *v < FEEDER_SEASON_TRIGGER_VERSION) {
        conn.execute_batch(&format!("DROP TRIGGER main.\"{older}\""))
            .map_err(sql)?;
        facts.push(format!("{FEEDER_SEASON}: removed the older {older}"));
    }
    if !held.iter().any(|(v, _)| *v >= FEEDER_SEASON_TRIGGER_VERSION) {
        conn.execute_batch(FEEDER_SEASON_TRIGGER).map_err(sql)?;
        facts.push(format!(
            "{FEEDER_SEASON}: added the trigger that rebuilds a season's Formula 2 and 3 standings if the change of season leaves them out"
        ));
    }
    if in_first_season(conn)? {
        return Ok(0);
    }
    let before = conn.total_changes();
    conn.execute_batch(FEEDER_SEASON_REPAIR).map_err(sql)?;
    let added = (conn.total_changes() - before) as usize;
    if added > 0 {
        conn.execute_batch(FEEDER_SEASON_RANK).map_err(sql)?;
    }
    Ok(added)
}

pub fn realign_testing(conn: &Connection) -> Result<usize> {
    if !exists(conn, "main", "Player_State")?
        || !exists(conn, "main", "Seasons_Deadlines")?
        || !exists(conn, "main", "Races")?
    {
        return Ok(0);
    }
    let (season, today): (i64, i64) = conn
        .query_row("SELECT CurrentSeason, Day FROM main.Player_State", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(sql)?;
    let Some(days) = testing_days(conn, season, dates::week_1_monday(season))? else {
        return Ok(0);
    };
    let mut changed = 0;
    for (kind, day) in days {
        let held: Vec<i64> = conn
            .prepare("SELECT Day FROM main.Seasons_Deadlines WHERE SeasonID = ?1 AND DeadlineType = ?2 ORDER BY Day")
            .and_then(|mut s| s.query_map(rusqlite::params![season, kind], |r| r.get(0))?.collect())
            .map_err(sql)?;
        if held.is_empty() || held == [day] || day < today || held.iter().any(|d| *d < today) {
            continue;
        }
        conn.execute(
            "DELETE FROM main.Seasons_Deadlines WHERE SeasonID = ?1 AND DeadlineType = ?2",
            rusqlite::params![season, kind],
        )
        .map_err(sql)?;
        conn.execute(
            "INSERT INTO main.Seasons_Deadlines (SeasonID, DeadlineType, Day) VALUES (?1, ?2, ?3) \
             ON CONFLICT (SeasonID, DeadlineType, Day) DO NOTHING",
            rusqlite::params![season, kind, day],
        )
        .map_err(sql)?;
        changed += 1;
    }
    Ok(changed)
}

const SUPPLIERS: &str = "Swofty_Engines";

/// A season's own supplier table (`Swofty_Engines`: TeamID, EngineManufacturer, made by the pack's database
/// records) puts each team's engine, ERS and gearbox designs on the stats of that supplier's designs. Each team's
/// power unit is its own design copied from a works team's when the career is made, so rows the pack changes on the
/// works designs never reach a customer team or a works team that changed supplier. The values are read before any
/// is written, so a design two rows share is not read after it changed. Careers of packs with no such table are
/// untouched.
pub(super) fn fit_supplier_units(conn: &Connection) -> Result<usize> {
    for t in [
        SUPPLIERS,
        "Parts_Enum_EngineManufacturers",
        "Parts_CarLoadout",
        "Parts_Designs_StatValues",
    ] {
        if !exists(conn, "main", t)? {
            return Ok(0);
        }
    }
    conn.execute_batch(
        "DROP TABLE IF EXISTS temp._unit_fit;\
         CREATE TEMP TABLE _unit_fit AS \
         SELECT mine.rowid AS rid, src.UnitValue AS unit, src.Value AS value \
         FROM main.Swofty_Engines e \
         JOIN main.Parts_Enum_EngineManufacturers em ON em.Value = e.EngineManufacturer \
         JOIN (SELECT DISTINCT TeamID, PartType, DesignID FROM main.Parts_CarLoadout \
               WHERE PartType IN (0, 1, 2) AND DesignID IS NOT NULL) l ON l.TeamID = e.TeamID \
         JOIN main.Parts_Designs_StatValues mine ON mine.DesignID = l.DesignID \
         JOIN main.Parts_Designs_StatValues src ON src.PartStat = mine.PartStat \
          AND src.DesignID = CASE l.PartType WHEN 0 THEN em.EngineDesignID WHEN 1 THEN em.ErsDesignID ELSE em.GearboxDesignID END \
         WHERE l.DesignID <> src.DesignID AND (mine.Value IS NOT src.Value OR mine.UnitValue IS NOT src.UnitValue) \
         GROUP BY mine.rowid;",
    )
    .map_err(sql)?;
    let changed = conn
        .execute(
            "UPDATE main.Parts_Designs_StatValues SET \
               UnitValue = (SELECT unit FROM temp._unit_fit WHERE rid = Parts_Designs_StatValues.rowid), \
               Value = (SELECT value FROM temp._unit_fit WHERE rid = Parts_Designs_StatValues.rowid) \
             WHERE rowid IN (SELECT rid FROM temp._unit_fit)",
            [],
        )
        .map_err(sql)?;
    if exists(conn, "main", "Parts_EnginePurchase_MonthlyPayments")? {
        conn.execute_batch(
            "UPDATE main.Parts_EnginePurchase_MonthlyPayments SET EngineManufacturerID = \
               (SELECT e.EngineManufacturer FROM main.Swofty_Engines e WHERE e.TeamID = Parts_EnginePurchase_MonthlyPayments.TeamID) \
             WHERE TeamID IN (SELECT TeamID FROM main.Swofty_Engines)",
        )
        .map_err(sql)?;
    }
    conn.execute_batch("DROP TABLE temp._unit_fit").map_err(sql)?;
    Ok(changed)
}
