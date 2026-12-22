//! The junior line-ups' standings trigger as 17 season packs of 22 December 2026 had it: its DELETE names an alias,
//! which the game's SQLite can't read in a trigger, so the game crashes on every career with it.

use rusqlite::{Connection, OptionalExtension};

use super::shift::sql;
use crate::Result;

pub const NAME: &str = "SW_Juniors_Standings_OnDay";

const BEFORE: &str = "CREATE TRIGGER SW_Juniors_Standings_OnDay
AFTER UPDATE OF Day ON Player_State
WHEN NOT EXISTS(SELECT 1 FROM Races_FeatureRaceResults r WHERE r.SeasonID=NEW.CurrentSeason AND r.RaceFormula IN (2,3))
 AND (EXISTS(SELECT 1 FROM Races_DriverStandings d WHERE d.SeasonID=NEW.CurrentSeason AND d.RaceFormula IN (2,3) AND d.Points=0 AND d.DriverID NOT IN (SELECT k.StaffID FROM Staff_Contracts k JOIN Teams t ON t.TeamID=k.TeamID WHERE k.ContractType=0 AND t.Formula=d.RaceFormula AND k.StaffID IN (SELECT StaffID FROM Staff_DriverData)))
   OR EXISTS(SELECT 1 FROM Staff_Contracts k JOIN Teams t ON t.TeamID=k.TeamID WHERE t.Formula IN (2,3) AND k.ContractType=0 AND k.StaffID IN (SELECT StaffID FROM Staff_DriverData) AND NOT EXISTS(SELECT 1 FROM Races_DriverStandings d WHERE d.SeasonID=NEW.CurrentSeason AND d.DriverID=k.StaffID AND d.RaceFormula=t.Formula)))
BEGIN
 ";
const BROKEN: &str = "DELETE FROM Races_DriverStandings AS d WHERE d.SeasonID=NEW.CurrentSeason AND d.RaceFormula IN (2,3) AND d.Points=0 AND d.DriverID NOT IN (SELECT k.StaffID FROM Staff_Contracts k JOIN Teams t ON t.TeamID=k.TeamID WHERE k.ContractType=0 AND t.Formula=d.RaceFormula AND k.StaffID IN (SELECT StaffID FROM Staff_DriverData));";
const MENDED: &str = "DELETE FROM Races_DriverStandings WHERE SeasonID=NEW.CurrentSeason AND Races_DriverStandings.RaceFormula IN (2,3) AND Points=0 AND DriverID NOT IN (SELECT k.StaffID FROM Staff_Contracts k JOIN Teams t ON t.TeamID=k.TeamID WHERE k.ContractType=0 AND t.Formula=Races_DriverStandings.RaceFormula AND k.StaffID IN (SELECT StaffID FROM Staff_DriverData));";
const AFTER: &str = "
 INSERT OR IGNORE INTO Races_DriverStandings(SeasonID,DriverID,Points,Position,LastPointsChange,LastPositionChange,RaceFormula)
  SELECT NEW.CurrentSeason,k.StaffID,0,0,0,0,t.Formula FROM Staff_Contracts k JOIN Teams t ON t.TeamID=k.TeamID WHERE t.Formula IN (2,3) AND k.ContractType=0 AND k.StaffID IN (SELECT StaffID FROM Staff_DriverData) AND NOT EXISTS(SELECT 1 FROM Races_DriverStandings d WHERE d.SeasonID=NEW.CurrentSeason AND d.DriverID=k.StaffID AND d.RaceFormula=t.Formula);
 UPDATE Races_DriverStandings SET Position=(SELECT COUNT(*) FROM Races_DriverStandings b WHERE b.SeasonID=Races_DriverStandings.SeasonID AND b.RaceFormula=Races_DriverStandings.RaceFormula AND b.DriverID<=Races_DriverStandings.DriverID)
  WHERE SeasonID=NEW.CurrentSeason AND RaceFormula IN (2,3);
END";

pub fn broken() -> String {
    [BEFORE, BROKEN, AFTER].concat()
}

/// The definition `text`, or the one the game can read when `text` is exactly the packs' broken trigger.
pub(super) fn readable(text: String) -> String {
    match text == broken() {
        true => [BEFORE, MENDED, AFTER].concat(),
        false => text,
    }
}

/// Whether the database `bytes` can hold the trigger: its name stands in the file as it is.
pub(super) fn may_hold(bytes: &[u8]) -> bool {
    memchr::memmem::find(bytes, NAME.as_bytes()).is_some()
}

/// Whether `conn` has the packs' broken trigger, word for word.
pub fn is_broken(conn: &Connection) -> Result<bool> {
    let held: Option<String> = conn
        .query_row(
            "SELECT sql FROM main.sqlite_master WHERE type = 'trigger' AND name = ?1",
            [NAME],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    Ok(held.is_some_and(|h| h == broken()))
}

/// Puts the trigger the game can read in the place of the broken one. Any other trigger of that name is left alone.
pub fn mend(conn: &Connection) -> Result<bool> {
    if !is_broken(conn)? {
        return Ok(false);
    }
    conn.execute_batch(&format!(
        "SAVEPOINT swofty_mend; DROP TRIGGER main.{NAME}; {}; RELEASE swofty_mend",
        readable(broken())
    ))
    .inspect_err(|_| {
        conn.execute_batch("ROLLBACK TO swofty_mend; RELEASE swofty_mend")
            .ok();
    })
    .map_err(sql)?;
    Ok(true)
}
