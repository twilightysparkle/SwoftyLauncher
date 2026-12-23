use rusqlite::{Connection, OptionalExtension};

use super::advance;
use super::shift::{columns, exists, one, sql};
use crate::Result;
use crate::games::f1_manager_24::build::careers::TABLE as MARKER;
use crate::games::f1_manager_24::career::db::Db;

const MOVED: &str = "moved_staff";
const STATS: &str = "Staff_PerformanceStats";
const MONTH_START: &str = "Staff_PerformanceStats_StartOfMonth";
const ROLES: &str = "Staff_StaffTypePerformanceStatsTemplate";
const ROOM: &str = "Swofty_Lineage";
const NAMED_BY: [&str; 5] = [
    "FirstName",
    "LastName",
    "CountryID",
    "DOB_ISO",
    "IsGeneratedStaff",
];

pub(super) fn make_room(conn: &Connection) -> Result<Vec<(i64, i64)>> {
    for schema in ["main", "s", "v"] {
        if !exists(conn, schema, "Staff_BasicData")? {
            return Ok(Vec::new());
        }
        let held = columns(conn, schema, "Staff_BasicData")?;
        if !NAMED_BY.iter().all(|n| held.iter().any(|c| c.0 == *n)) {
            return Ok(Vec::new());
        }
    }
    conn.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS _new_career (x INTEGER); INSERT INTO temp._new_career VALUES (1)",
    )
    .map_err(sql)?;
    let moved = advance::align(conn);
    conn.execute_batch("DROP TABLE temp._new_career").map_err(sql)?;
    moved
}

pub(super) fn remember(conn: &Connection, moved: &[(i64, i64)]) -> Result<Option<String>> {
    if moved.is_empty() {
        return Ok(None);
    }
    let list = moved
        .iter()
        .map(|(old, new)| format!("{old}->{new}"))
        .collect::<Vec<_>>()
        .join(",");
    conn.execute(
        &format!("INSERT OR REPLACE INTO {MARKER} (Key, Value) VALUES (?1, ?2)"),
        [MOVED, list.as_str()],
    )
    .map_err(sql)?;
    moved_fact(conn)
}

/// The people the season start gave another staff id, as `(the season pack's id, the career's id)`. Whatever keys a
/// season's content by staff id outside the save goes through this.
pub(super) fn moved(conn: &Connection) -> Result<Vec<(i64, i64)>> {
    if !exists(conn, "main", MARKER)? {
        return Ok(Vec::new());
    }
    let list: Option<String> = conn
        .query_row(
            &format!("SELECT Value FROM main.{MARKER} WHERE Key = ?1"),
            [MOVED],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    Ok(list
        .iter()
        .flat_map(|l| l.split(','))
        .filter_map(|pair| {
            let (old, new) = pair.split_once("->")?;
            Some((old.parse().ok()?, new.parse().ok()?))
        })
        .collect())
}

pub(super) fn moved_fact(conn: &Connection) -> Result<Option<String>> {
    let moved = moved(conn)?;
    if moved.is_empty() {
        return Ok(None);
    }
    let list = moved
        .iter()
        .map(|(old, new)| format!("{old}->{new}"))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(Some(format!(
        "gave {} of the season's people another staff id, as the career already had someone else under theirs: {list}",
        moved.len()
    )))
}

pub(super) fn moved_in(career: &[u8]) -> Vec<(i64, i64)> {
    Db::open(career)
        .and_then(|db| moved(&db.conn))
        .unwrap_or_default()
}

/// A temp copy of `from.table` with the season pack's staff ids in `column` turned into this career's.
pub(super) fn in_career(conn: &Connection, from: &str, table: &str, column: Option<&str>) -> Result<()> {
    conn.execute_batch(&format!(
        "DROP TABLE IF EXISTS temp.{table}; CREATE TEMP TABLE {table} AS SELECT * FROM {from}.{table}"
    ))
    .map_err(sql)?;
    let Some(column) = column else {
        return Ok(());
    };
    for (old, new) in moved(conn)? {
        conn.execute(
            &format!("UPDATE temp.{table} SET {column} = ?2 WHERE {column} = ?1"),
            [old, new],
        )
        .map_err(sql)?;
    }
    Ok(())
}

/// Removes another role's stats from a driver, and a driver's stats from anyone else, only where the person holds
/// every stat of their own role. Anyone else with such stats is named in `left`. A multiplayer room's career is only
/// named in `facts`: each player's launcher holds its own copy of it.
pub(super) fn repair_roles(
    conn: &Connection,
    facts: &mut Vec<String>,
    left: &mut Vec<String>,
) -> Result<usize> {
    for table in [MARKER, STATS, ROLES, "Staff_GameData"] {
        if !exists(conn, "main", table)? {
            return Ok(0);
        }
    }
    conn.execute_batch(&format!(
        "DROP TABLE IF EXISTS temp._stray;
         CREATE TEMP TABLE _stray AS
         SELECT s.StaffID, s.StatID,
           (SELECT count(*) FROM main.{STATS} o JOIN main.{ROLES} t
              ON t.StaffType = g.StaffType AND t.PerformanceStatType = o.StatID WHERE o.StaffID = s.StaffID)
           = (SELECT count(*) FROM main.{ROLES} t WHERE t.StaffType = g.StaffType) AS whole
         FROM main.{STATS} s JOIN main.Staff_GameData g ON g.StaffID = s.StaffID
         WHERE EXISTS (SELECT 1 FROM main.{ROLES} t WHERE t.StaffType = g.StaffType)
           AND NOT EXISTS (SELECT 1 FROM main.{ROLES} t
             WHERE t.StaffType = g.StaffType AND t.PerformanceStatType = s.StatID)
           AND (g.StaffType = 0 OR s.StatID IN (SELECT PerformanceStatType FROM main.{ROLES} WHERE StaffType = 0))"
    ))
    .map_err(sql)?;
    let people = |whole: bool| -> Result<Vec<String>> {
        conn.prepare(
            "SELECT StaffID, count(*) FROM temp._stray WHERE whole = ?1 GROUP BY StaffID ORDER BY StaffID",
        )
        .and_then(|mut s| {
            s.query_map([whole], |r| {
                Ok(format!("{} ({} stats)", r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect()
        })
        .map_err(sql)
    };
    let (mended, unsure) = (people(true)?, people(false)?);
    if exists(conn, "main", ROOM)? {
        if !mended.is_empty() || !unsure.is_empty() {
            facts.push(format!(
                "stats of another role left alone in a multiplayer room's career: {}",
                [mended, unsure].concat().join(", ")
            ));
        }
        conn.execute_batch("DROP TABLE temp._stray").map_err(sql)?;
        return Ok(0);
    }
    if !unsure.is_empty() {
        left.push(format!(
            "stats of another role left alone, as their own are incomplete: {}",
            unsure.join(", ")
        ));
    }
    if !mended.is_empty() {
        for table in [STATS, MONTH_START] {
            if exists(conn, "main", table)? {
                conn.execute_batch(&format!(
                    "DELETE FROM main.{table} WHERE (StaffID, StatID) IN (SELECT StaffID, StatID FROM temp._stray WHERE whole)"
                ))
                .map_err(sql)?;
            }
        }
        if exists(conn, "main", "Staff_State")? {
            for column in ["UnspentXP", "XPGainedLastRace", "XPGainedLastWeek"] {
                conn.execute_batch(&format!(
                    "UPDATE main.Staff_State SET {column} = 0 WHERE {column} < 0 AND StaffID IN (SELECT StaffID FROM temp._stray WHERE whole)"
                ))
                .map_err(sql)?;
            }
        }
        facts.push(format!(
            "removed another role's stats from {} person(s): {}",
            mended.len(),
            mended.join(", ")
        ));
    }
    let n = one(conn, "SELECT count(*) FROM temp._stray WHERE whole")?;
    conn.execute_batch("DROP TABLE temp._stray").map_err(sql)?;
    Ok(usize::try_from(n).unwrap_or_default())
}
