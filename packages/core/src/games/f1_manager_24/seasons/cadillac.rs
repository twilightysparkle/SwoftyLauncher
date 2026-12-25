//! The rows of Cadillac (team 32) that the 2026 pack deleted by replacing the team's row: pit crew stats, headquarters
//! buildings and the pit crew's training plan. They are filled in from the other teams of the same career.

use rusqlite::{Connection, OptionalExtension};

use super::custom_team;
use super::shift::{POWERTRAIN_CAREER, exists, one, sql};
use crate::Result;

pub const NAME: &str = "cadillac_rows";

/// The team as the pack writes it. A renamed or replaced team is the player's own and is left alone.
const OURS: &str = "SELECT count(*) FROM main.Teams WHERE TeamID = 32 AND Formula = 1 AND IsCustomTeam = 0 \
     AND TeamName = 'Cadillac Formula 1 Team' AND TeamNameLocKey = '[TeamName_SW26_Cadillac]' \
     AND NOT EXISTS (SELECT 1 FROM main.Player WHERE TeamID = 32)";

/// The average of the teams the player doesn't run.
const STATS: &str = "
INSERT INTO main.Staff_PitCrew_PerformanceStats (TeamID, StatID, Val, MonthStartVal)
SELECT 32, StatID, round(avg(Val), 1), round(avg(MonthStartVal), 1) FROM main.Staff_PitCrew_PerformanceStats
WHERE TeamID BETWEEN 1 AND 10 AND TeamID NOT IN (SELECT TeamID FROM main.Player)
  AND StatID IN (32, 34, 35, 36, 38, 39, 40, 41, 42)
  AND StatID NOT IN (SELECT StatID FROM main.Staff_PitCrew_PerformanceStats WHERE TeamID = 32)
GROUP BY StatID ORDER BY StatID";

/// The level of each building that most of those teams have finished, the lower one on a tie.
const BUILDINGS: &str = "
INSERT INTO main.Buildings_HQ (BuildingID, BuildingType, TeamID, DegradationValue, BuildingState, WorkDone)
SELECT BuildingID, BuildingType, 32, 1, 2, NULL FROM (
  SELECT BuildingID, BuildingType,
    row_number() OVER (PARTITION BY BuildingType ORDER BY count(*) DESC, BuildingID) AS place
  FROM main.Buildings_HQ
  WHERE TeamID BETWEEN 1 AND 10 AND TeamID NOT IN (SELECT TeamID FROM main.Player) AND BuildingState = 2
  GROUP BY BuildingType, BuildingID)
WHERE place = 1 AND BuildingType NOT IN (SELECT BuildingType FROM main.Buildings_HQ WHERE TeamID = 32)
ORDER BY BuildingType";

/// The first of those teams that has a plan.
const PLANNER: &str = "(SELECT min(g.TeamID) FROM main.Staff_PitCrew_DevelopmentPlanGlobalData g
  WHERE g.TeamID BETWEEN 1 AND 10 AND g.TeamID NOT IN (SELECT TeamID FROM main.Player)
    AND EXISTS (SELECT 1 FROM main.Staff_PitCrew_DevelopmentPlan p WHERE p.TeamID = g.TeamID))";

const SESSIONS: &str = "
INSERT INTO main.Staff_PitCrew_DevelopmentPlan (TeamID, Day, TrainingSession, TrainingType, TrainingFocus)
SELECT 32, Day, TrainingSession, TrainingType, TrainingFocus FROM main.Staff_PitCrew_DevelopmentPlan
WHERE TeamID = {planner} AND (Day, TrainingSession) NOT IN
  (SELECT Day, TrainingSession FROM main.Staff_PitCrew_DevelopmentPlan WHERE TeamID = 32)
ORDER BY Day, TrainingSession";

const PLAN: &str = "
INSERT INTO main.Staff_PitCrew_DevelopmentPlanGlobalData
  (TeamID, TrainingInProgress, TrainingCost, TrainingPreset, TrainingFocus, IsDirty)
SELECT 32, TrainingInProgress, 0, TrainingPreset, TrainingFocus, 0 FROM main.Staff_PitCrew_DevelopmentPlanGlobalData
WHERE TeamID = {planner}
  AND NOT EXISTS (SELECT 1 FROM main.Staff_PitCrew_DevelopmentPlanGlobalData WHERE TeamID = 32)";

/// Adds the rows that are missing, never touches one that is there, and marks the career so this happens once.
/// It uses no clock and no chance, and in a room only the host's career counts, so a room's career is repaired as well.
pub fn repair(conn: &Connection, told: &mut Vec<String>) -> Result<usize> {
    for t in [
        "Swofty_Career",
        "Teams",
        "Player",
        "Staff_PitCrew_PerformanceStats",
        "Buildings_HQ",
        "Staff_PitCrew_DevelopmentPlan",
        "Staff_PitCrew_DevelopmentPlanGlobalData",
    ] {
        if !exists(conn, "main", t)? {
            return Ok(0);
        }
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
    if of("career")?.as_deref() != Some(POWERTRAIN_CAREER)
        || of(NAME)?.is_some()
        || custom_team::is_custom(conn)?
        || custom_team::is_marked(conn)?
        || one(conn, OURS)? != 1
    {
        return Ok(0);
    }
    let add = |text: &str| conn.execute(&text.replace("{planner}", PLANNER), []).map_err(sql);
    let stats = add(STATS)?;
    let buildings = add(BUILDINGS)?;
    let plan = add(SESSIONS)? + add(PLAN)?;
    let added = stats + buildings + plan;
    if added > 0 {
        conn.execute(
            "INSERT INTO main.Swofty_Career (Key, Value) VALUES (?1, '1')",
            [NAME],
        )
        .map_err(sql)?;
        told.push(format!(
            "{NAME}: gave Cadillac {stats} pit crew stat(s), {buildings} building(s) and {plan} training plan row(s)"
        ));
    }
    Ok(added)
}
