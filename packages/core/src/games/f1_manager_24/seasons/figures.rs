use rusqlite::{Connection, OptionalExtension};

use super::shift::{exists, sql};
use crate::Result;

const MARKER_KEY: &str = "part_figures";
const SHARED: &str = "Swofty_Lineage";
const DURABILITY: i64 = 15;
const OFF: f64 = 0.05;
/// `1` makes the design screen show a season career's real part scores, on its start designs and at its season
/// changes. Off until it was seen in the game.
const DESIGN_SCORES_ENV: &str = "SWOFTY_F1M_DESIGN_SCORES";
const DESIGN_OFF: f64 = 0.5;
/// `1` also corrects the design screen's part in careers already running. Off until it was seen in the game.
const DESIGN_REPAIR_ENV: &str = "SWOFTY_F1M_REPAIR_DESIGN_FIGURES";
/// A running career's figure is only corrected from two points off, which the game's own careers never are.
const CLEARLY_OFF: f64 = 20.0;
const DESIGN_TABLES: [&str; 4] = [
    "Parts_Designs",
    "Parts_Designs_StatValues",
    "Parts_Designs_StaffEffects",
    "Parts_Designs_BuildingEffects",
];
/// The game's design screen doesn't read a fitted part's score. It adds it up again as 800 times the expertise
/// effect plus 100 times each staff and building effect, so this is the effect that gives the stored score.
const DESIGN_EFFECTS: &str = "SELECT v.rowid, v.ExpertiseEffect, (v.Value \
     - 100.0 * COALESCE((SELECT SUM(e.Value) FROM main.Parts_Designs_StaffEffects e \
         WHERE e.DesignID = v.DesignID AND e.PartStat = v.PartStat), 0) \
     - 100.0 * COALESCE((SELECT SUM(e.Value) FROM main.Parts_Designs_BuildingEffects e \
         WHERE e.DesignID = v.DesignID AND e.PartStat = v.PartStat), 0)) / 800.0 \
     FROM main.Parts_Designs_StatValues v JOIN main.Parts_Designs d ON d.DesignID = v.DesignID \
     WHERE d.PartType BETWEEN 3 AND 8 AND d.DesignNumber = 1 AND v.DesignFocus = 0.5 AND v.PartStat <> 15";

pub fn relation(part: i64, stat: i64) -> Option<(f64, f64)> {
    let chassis = part >= 3;
    Some(match (chassis, stat) {
        (false, 6) => (50.0, 0.05),
        (false, 10) => (80.0, 0.02),
        (false, 11) => (85.0, -0.02),
        (false, 12) => (70.0, 0.015),
        (false, 14) => (60.0, 0.02),
        (false, DURABILITY) => (50.0, 0.02),
        (true, 0..=5 | 13) => (0.0, 0.1),
        (true, 7) => (3.0, 0.002),
        (true, 8) => (5.0, 0.002),
        (true, 9) => (7.0, 0.001),
        (true, DURABILITY) => match part {
            3 => (3800.0, 2.7),
            4 => (1250.0, 2.75),
            5 => (1650.0, 2.95),
            6 => (2750.0, 2.75),
            7 => (2100.0, 2.9),
            8 => (1700.0, 2.4),
            _ => return None,
        },
        _ => return None,
    })
}

pub fn fit(conn: &Connection) -> Result<usize> {
    for t in ["Parts_Designs", "Parts_Designs_StatValues"] {
        if !exists(conn, "main", t)? {
            return Ok(0);
        }
    }
    let rows: Vec<(i64, i64, i64, f64, f64)> = conn
        .prepare(
            "SELECT v.rowid, d.PartType, v.PartStat, v.Value, v.UnitValue FROM main.Parts_Designs_StatValues v \
             JOIN main.Parts_Designs d ON d.DesignID = v.DesignID",
        )
        .and_then(|mut s| {
            s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
                .collect()
        })
        .map_err(sql)?;
    let mut set = conn
        .prepare("UPDATE main.Parts_Designs_StatValues SET UnitValue = ?1 WHERE rowid = ?2")
        .map_err(sql)?;
    let mut changed = 0;
    for (rowid, part, stat, score, figure) in rows {
        let Some((base, slope)) = relation(part, stat).filter(|_| stat != DURABILITY || part < 3) else {
            continue;
        };
        let stock = base + slope * score;
        if (figure - stock).abs() > OFF {
            changed += set
                .execute(rusqlite::params![(stock * 100.0).round() / 100.0, rowid])
                .map_err(sql)?;
        }
    }
    Ok(changed)
}

#[cfg(test)]
thread_local! {
    pub(super) static SCORES_IN_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static REPAIR_IN_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn design_scores_on() -> bool {
    #[cfg(test)]
    if SCORES_IN_TEST.get() {
        return true;
    }
    std::env::var(DESIGN_SCORES_ENV).is_ok_and(|v| v.trim() == "1")
}

fn design_repair_on() -> bool {
    #[cfg(test)]
    if REPAIR_IN_TEST.get() {
        return true;
    }
    std::env::var(DESIGN_REPAIR_ENV).is_ok_and(|v| v.trim() == "1")
}

/// Sets the expertise effect of the chassis designs a career starts with, so the design screen shows the score the
/// race uses. The score itself stays as it is, and the effect may go below 0 for a score under its staff's share.
pub(super) fn fit_design_screen(conn: &Connection) -> Result<usize> {
    fit_design_effects(conn, DESIGN_OFF)
}

/// Corrects the designs a running season career started with, where the design screen is clearly off. Parts the
/// player designed since are the game's own and stay as they are.
pub(super) fn repair_design_screen(conn: &Connection) -> Result<usize> {
    if !design_repair_on() || !own_season(conn)? {
        return Ok(0);
    }
    fit_design_effects(conn, CLEARLY_OFF)
}

fn fit_design_effects(conn: &Connection, off: f64) -> Result<usize> {
    for t in DESIGN_TABLES {
        if !exists(conn, "main", t)? {
            return Ok(0);
        }
    }
    let rows: Vec<(i64, f64, f64)> = conn
        .prepare(DESIGN_EFFECTS)
        .and_then(|mut s| {
            s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect()
        })
        .map_err(sql)?;
    let mut set = conn
        .prepare("UPDATE main.Parts_Designs_StatValues SET ExpertiseEffect = ?1 WHERE rowid = ?2")
        .map_err(sql)?;
    let mut changed = 0;
    for (rowid, held, effect) in rows {
        if (held - effect).abs() * 800.0 > off {
            changed += set
                .execute(rusqlite::params![(effect * 10000.0).round() / 10000.0, rowid])
                .map_err(sql)?;
        }
    }
    Ok(changed)
}

pub fn mark(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO main.Swofty_Career (Key, Value) VALUES (?1, '1')",
        [MARKER_KEY],
    )
    .map_err(sql)?;
    Ok(())
}

fn told(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT Value FROM main.Swofty_Career WHERE Key = ?1",
        [key],
        |r| r.get(0),
    )
    .optional()
    .map_err(sql)
}

fn own_season(conn: &Connection) -> Result<bool> {
    Ok(exists(conn, "main", "Swofty_Career")?
        && !exists(conn, "main", SHARED)?
        && told(conn, "career")?.is_some_and(|c| c.starts_with("swofty.f1m-seasons-")))
}

pub fn repair(conn: &Connection) -> Result<usize> {
    if !own_season(conn)? || told(conn, MARKER_KEY)?.is_some() {
        return Ok(0);
    }
    let changed = fit(conn)?;
    if changed > 0 {
        mark(conn)?;
    }
    Ok(changed)
}
