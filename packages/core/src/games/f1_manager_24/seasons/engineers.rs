use rusqlite::{Connection, OptionalExtension};

use super::custom_team;
use super::shift::{exists, one, sql};
use crate::Result;

const MARKER_KEY: &str = "race_engineers";
const SHARED: &str = "Swofty_Lineage";

/// Pairs the drivers and race engineers of a team who have no current pair with anyone of that team, seat by seat.
/// A pair inside a team, whoever made it, is left as it is.
const PAIR: &str = "
CREATE TEMP TABLE _eng_seats AS
  SELECT c.TeamID AS team, c.PosInTeam AS pos, g.StaffType AS kind, c.StaffID AS id
  FROM main.Staff_Contracts c JOIN main.Staff_GameData g USING (StaffID)
  WHERE c.ContractType = 0 AND (c.TeamID BETWEEN 1 AND 10 OR c.TeamID = 32) AND c.PosInTeam IN (1, 2)
    AND g.StaffType IN (0, 2);
CREATE TEMP TABLE _eng_held AS
  SELECT d.id AS driver, e.id AS engineer FROM _eng_seats d
  JOIN _eng_seats e ON e.team = d.team AND d.kind = 0 AND e.kind = 2
  JOIN main.Staff_RaceEngineerDriverAssignments a
    ON a.DriverID = d.id AND a.RaceEngineerID = e.id AND a.IsCurrentAssignment = 1;
CREATE TEMP TABLE _eng_open AS
  SELECT team, kind, id, row_number() OVER (PARTITION BY team, kind ORDER BY pos, id) AS n FROM _eng_seats
  WHERE NOT (kind = 0 AND id IN (SELECT driver FROM _eng_held))
    AND NOT (kind = 2 AND id IN (SELECT engineer FROM _eng_held));
CREATE TEMP TABLE _eng_pairs AS
  SELECT d.team AS TeamID, d.id AS driver, e.id AS engineer FROM _eng_open d
  JOIN _eng_open e ON e.team = d.team AND e.n = d.n AND d.kind = 0 AND e.kind = 2;
";

const WRITE: &str = "
UPDATE main.Staff_RaceEngineerDriverAssignments SET IsCurrentAssignment = 0
  WHERE IsCurrentAssignment = 1 AND (DriverID IN (SELECT driver FROM _eng_pairs)
    OR RaceEngineerID IN (SELECT engineer FROM _eng_pairs));
UPDATE main.Staff_RaceEngineerDriverAssignments SET IsCurrentAssignment = 1
  WHERE (DriverID, RaceEngineerID) IN (SELECT driver, engineer FROM _eng_pairs);
INSERT INTO main.Staff_RaceEngineerDriverAssignments
  (DriverID, RaceEngineerID, DaysTogether, RelationshipLevel, IsCurrentAssignment)
  SELECT driver, engineer, 0, 0, 1 FROM _eng_pairs p
  WHERE NOT EXISTS (SELECT 1 FROM main.Staff_RaceEngineerDriverAssignments a
                    WHERE a.DriverID = p.driver AND a.RaceEngineerID = p.engineer);
";

const DROP: &str = "
DROP TABLE temp._eng_pairs;
DROP TABLE temp._eng_open;
DROP TABLE temp._eng_held;
DROP TABLE temp._eng_seats;
";

/// The log line for the pairs of `table` (TeamID, driver, engineer) that are not current yet.
pub(super) fn paired(conn: &Connection, table: &str) -> Result<Option<String>> {
    conn.query_row(
        &format!(
            "SELECT group_concat(n || ' in team ' || TeamID, ', ') FROM (\
               SELECT TeamID, count(*) AS n FROM temp.{table} p WHERE NOT EXISTS (\
                 SELECT 1 FROM main.Staff_RaceEngineerDriverAssignments a \
                 WHERE a.DriverID = p.driver AND a.RaceEngineerID = p.engineer AND a.IsCurrentAssignment = 1) \
               GROUP BY TeamID ORDER BY TeamID)"
        ),
        [],
        |r| r.get::<_, Option<String>>(0),
    )
    .map(|teams| teams.map(|teams| format!("{MARKER_KEY}: paired {teams}")))
    .map_err(sql)
}

pub fn mark(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO main.Swofty_Career (Key, Value) VALUES (?1, '1')",
        [MARKER_KEY],
    )
    .map_err(sql)?;
    Ok(())
}

pub fn repair(conn: &Connection) -> Result<usize> {
    repair_told(conn, &mut Vec::new())
}

pub(super) fn repair_told(conn: &Connection, told: &mut Vec<String>) -> Result<usize> {
    for t in [
        "Swofty_Career",
        "Staff_Contracts",
        "Staff_GameData",
        "Staff_RaceEngineerDriverAssignments",
    ] {
        if !exists(conn, "main", t)? {
            return Ok(0);
        }
    }
    if exists(conn, "main", SHARED)? || !custom_team::is_custom(conn)? {
        return Ok(0);
    }
    let of = |key: &str| -> Result<Option<String>> {
        conn.query_row(
            "SELECT Value FROM main.Swofty_Career WHERE Key = ?1",
            [key],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)
    };
    if of(MARKER_KEY)?.is_some() || !of("career")?.is_some_and(|c| c.starts_with("swofty.f1m-seasons-")) {
        return Ok(0);
    }
    conn.execute_batch(PAIR).map_err(sql)?;
    let pairs = one(conn, "SELECT count(*) FROM temp._eng_pairs")? as usize;
    if pairs > 0 {
        told.extend(paired(conn, "_eng_pairs")?);
        conn.execute_batch(WRITE).map_err(sql)?;
        mark(conn)?;
    }
    conn.execute_batch(DROP).map_err(sql)?;
    Ok(pairs)
}
