use rusqlite::{Connection, OptionalExtension};

use super::shift::{exists, sql};
use crate::Result;
use crate::games::f1_manager_24::build::careers::TABLE as MARKER;

pub const NAME: &str = "second_season";

const CAREER: &str = "swofty.f1m-seasons-2020/2020";
const ROOM: &str = "Swofty_Lineage";
/// Monday 15 March 2021, a week before the week of the first race: from here on the season can't be laid out again.
const TOO_LATE: i64 = 44270;
const DUE: &str = include_str!("second_season_due.sql");
const TEMPLATES: &str = include_str!("second_season_templates.sql");
const RACES: &str = include_str!("second_season.sql");

pub const LATER: &str = "later_seasons";

const TRIGGER: &str = "SW_Calendar2021_OnDay";
/// 15 December 2020, after the last round of 2020.
const AFTER_2020: i64 = 44180;
const SHORT: &str = "SELECT count(CASE WHEN TrackID IN (2, 5, 9, 10, 12, 13, 14, 21, 24) THEN 1 END) = 9 \
    AND count(CASE WHEN TrackID NOT IN (2, 5, 9, 10, 12, 13, 14, 21, 24, 38) THEN 1 END) = 0 \
    FROM main.Races_Templates WHERE Disabled = 0";

/// Gives a 2020 career whose 2021 season the game built from the short 2020 calendar the real one, before any of its
/// rounds has run.
pub fn repair(conn: &Connection, facts: &mut Vec<String>) -> Result<usize> {
    if !ours(
        conn,
        &[
            "Player_State",
            "Races",
            "Races_Templates",
            "Races_PracticeResults",
            "Races_QualifyingResults",
            "Races_Results",
            "Sponsorship_RaceBonuses",
            "Parts_InspectionResults",
            "Save_Weekend",
            "Seasons_Deadlines",
            "Seasons_PreSeasonTesting",
        ],
    )? {
        return Ok(0);
    }
    let Some(today) = conn
        .query_row(DUE, [], |r| r.get::<_, i64>(0))
        .optional()
        .map_err(sql)?
    else {
        return Ok(0);
    };
    if today >= TOO_LATE {
        facts.push(format!(
            "{NAME}: 2021 has the short 2020 calendar, left as it is because the date is past 14 March"
        ));
        return Ok(0);
    }
    let before = conn.total_changes();
    conn.execute_batch(TEMPLATES).map_err(sql)?;
    conn.execute_batch(RACES).map_err(sql)?;
    facts.push(format!(
        "{NAME}: replaced the short 2020 calendar of the 2021 season with the 2021 one, with its pre-season testing and sponsor periods"
    ));
    Ok((conn.total_changes() - before) as usize)
}

/// Sets a 2020 career's calendar templates, which the game builds each new season from, to the 2021 calendar where
/// they are still the short 2020 ones. Races already on a calendar stay. Before 15 December 2020 the career gets the
/// season pack's trigger that does the same.
pub fn repair_later(conn: &Connection, facts: &mut Vec<String>) -> Result<usize> {
    if !ours(conn, &["Player_State", "Races_Templates"])?
        || !conn.query_row(SHORT, [], |r| r.get::<_, bool>(0)).map_err(sql)?
    {
        return Ok(0);
    }
    let (season, today): (i64, i64) = conn
        .query_row("SELECT CurrentSeason, Day FROM main.Player_State", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(sql)?;
    if season == 2020 && today < AFTER_2020 {
        let held: bool = conn
            .query_row(
                "SELECT count(*) > 0 FROM main.sqlite_master WHERE type = 'trigger' AND name = ?1",
                [TRIGGER],
                |r| r.get(0),
            )
            .map_err(sql)?;
        if held {
            return Ok(0);
        }
        conn.execute_batch(&trigger()).map_err(sql)?;
        facts.push(format!(
            "{LATER}: added the trigger that sets the 2021 calendar when the 2020 season is over"
        ));
        return Ok(1);
    }
    let before = conn.total_changes();
    conn.execute_batch(TEMPLATES).map_err(sql)?;
    facts.push(format!(
        "{LATER}: set the calendar of the seasons still to be made to the 2021 one"
    ));
    Ok((conn.total_changes() - before) as usize)
}

fn trigger() -> String {
    format!(
        "CREATE TRIGGER main.{TRIGGER} AFTER UPDATE OF Day ON Player_State \
         WHEN NEW.CurrentSeason = 2020 AND NEW.Day >= {AFTER_2020} \
         AND EXISTS(SELECT 1 FROM Races_Templates WHERE TrackID = 6 AND Disabled = 1) BEGIN {} END",
        TEMPLATES.replace("main.", "")
    )
}

fn ours(conn: &Connection, tables: &[&str]) -> Result<bool> {
    for t in tables.iter().chain([&MARKER]) {
        if !exists(conn, "main", t)? {
            return Ok(false);
        }
    }
    if exists(conn, "main", ROOM)? {
        return Ok(false);
    }
    let career: Option<String> = conn
        .query_row(
            &format!("SELECT Value FROM main.{MARKER} WHERE Key = 'career'"),
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    Ok(career.as_deref() == Some(CAREER))
}
