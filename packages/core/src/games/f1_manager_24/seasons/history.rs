use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};

use super::shift::{exists, sql};
use super::staff_ids::in_career;
use crate::games::f1_manager_24::build::careers::TABLE as MARKER;
use crate::{Error, Result};

pub const PREVIOUS_STANDINGS: &str = "previous_standings";
const SHARED: &str = "Swofty_Lineage";
const OURS: &str = "swofty.f1m-seasons-";

const TABLES: &[(&str, &str, &str, &str)] = &[
    ("Races_DriverStandings", "DriverID", "Staff_DriverData", "StaffID"),
    ("Races_TeamStandings", "TeamID", "Teams", "TeamID"),
];

pub(super) fn fill(conn: &Connection, pack: &str, from: i64, to: i64) -> Result<usize> {
    let mut changed = 0;
    for (table, id, known, key) in TABLES {
        conn.execute_batch(&format!(
            "CREATE TEMP TABLE _real AS SELECT SeasonID FROM {pack}.{table} \
             WHERE RaceFormula = 1 AND SeasonID >= {from} AND SeasonID < {to} \
             AND SeasonID NOT IN (SELECT SeasonID FROM main.{table} WHERE RaceFormula = 1 AND Points > 0) \
             GROUP BY SeasonID HAVING sum(Points) > 0 \
             AND sum(Position = 1 AND {id} IN (SELECT {key} FROM main.{known})) = 1;\
             DELETE FROM main.{table} WHERE RaceFormula = 1 AND SeasonID IN (SELECT SeasonID FROM temp._real);"
        ))
        .map_err(sql)?;
        changed += conn
            .execute(
                &format!(
                    "INSERT INTO main.{table} (SeasonID, {id}, Points, Position, LastPointsChange, LastPositionChange, RaceFormula) \
                     SELECT SeasonID, {id}, Points, Position, LastPointsChange, LastPositionChange, RaceFormula \
                     FROM {pack}.{table} WHERE RaceFormula = 1 AND SeasonID IN (SELECT SeasonID FROM temp._real) \
                     AND {id} IN (SELECT {key} FROM main.{known})"
                ),
                [],
            )
            .map_err(sql)?;
        conn.execute_batch("DROP TABLE temp._real").map_err(sql)?;
    }
    Ok(changed)
}

pub(super) fn line(conn: &Connection, year: i64) -> Result<String> {
    let before = year - 1;
    let mut leaders = Vec::new();
    let mut points = 0;
    for (table, id, ..) in TABLES {
        let first = conn
            .query_row(
                &format!(
                    "SELECT {id}, Points FROM main.{table} WHERE SeasonID = ?1 AND RaceFormula = 1 AND Position = 1"
                ),
                [before],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(sql)?;
        points += first.map_or(0, |f| f.1);
        leaders.push(first.map_or_else(|| "none".to_owned(), |f| f.0.to_string()));
    }
    let source = if points > 0 {
        "from the season pack"
    } else {
        "zero-point fallback"
    };
    Ok(format!(
        "{PREVIOUS_STANDINGS}: {before} {source}, champion driver {}, champion team {}",
        leaders[0], leaders[1]
    ))
}

pub(super) fn summary(conn: &Connection) -> Result<Option<String>> {
    started(conn)?.map(|year| line(conn, year)).transpose()
}

fn started(conn: &Connection) -> Result<Option<i64>> {
    if !exists(conn, "main", MARKER)? || exists(conn, "main", SHARED)? {
        return Ok(None);
    }
    let of = |key: &str| -> Result<Option<String>> {
        conn.query_row(
            &format!("SELECT Value FROM main.{MARKER} WHERE Key = ?1"),
            [key],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)
    };
    if !of("career")?.is_some_and(|c| c.starts_with(OURS)) {
        return Ok(None);
    }
    Ok(of("year")?.and_then(|y| y.parse().ok()))
}

pub(super) fn repair(conn: &Connection, packs: &dyn Fn(i64) -> Option<PathBuf>) -> Result<usize> {
    let Some(year) = started(conn)? else {
        return Ok(0);
    };
    let Some(pack) = packs(year) else {
        return Ok(0);
    };
    attach(conn, &pack)?;
    let done = conn
        .execute_batch("SAVEPOINT previous_standings")
        .map_err(sql)
        .and_then(|_| {
            in_career(conn, "h", "Races_DriverStandings", Some("DriverID"))?;
            in_career(conn, "h", "Races_TeamStandings", None)?;
            let n = fill(conn, "temp", 0, year)?;
            conn.execute_batch("DROP TABLE temp.Races_DriverStandings; DROP TABLE temp.Races_TeamStandings")
                .map_err(sql)?;
            Ok(n)
        });
    match done {
        Ok(n) => {
            conn.execute_batch("RELEASE previous_standings; DETACH DATABASE h")
                .map_err(sql)?;
            Ok(n)
        }
        Err(e) => {
            conn.execute_batch(
                "ROLLBACK TO previous_standings; RELEASE previous_standings; DETACH DATABASE h",
            )
            .ok();
            Err(e)
        }
    }
}

fn attach(conn: &Connection, pack: &Path) -> Result<()> {
    let text = pack
        .to_str()
        .ok_or_else(|| Error::Other(format!("{}: not a text path", pack.display())))?;
    conn.execute("ATTACH DATABASE ?1 AS h", [text])
        .map(drop)
        .map_err(sql)
}
