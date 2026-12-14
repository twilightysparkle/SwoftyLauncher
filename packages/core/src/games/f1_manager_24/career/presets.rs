//! Presets: one change across many rows at once, made of the same edits the sections make one cell at a time.
//! Like an edit kind, a preset appears in the launcher only once a box run has shown the game takes it.

use super::db::{Cell, sql};
use super::edit::{Edit, Writer};
use crate::Result;

/// A preset: its id, its title, what it does in a sentence, whether a box run has shown the game takes it, and the
/// code that makes it.
pub struct Preset {
    pub id: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub proven: bool,
    pub(super) run: fn(&mut Writer) -> Result<()>,
}

pub const PRESETS: &[Preset] = &[
    Preset {
        id: "max-facilities",
        title: "Max facilities",
        about: "Every building of your team at its top level, like new, with any work on it finished.",
        proven: true,
        run: max_facilities,
    },
    Preset {
        id: "equal-cars",
        title: "Equal cars",
        about: "Every F1 team's car takes the grid's average for each stat of each part.",
        proven: true,
        run: equal_cars,
    },
    Preset {
        id: "underdog",
        title: "Underdog",
        about: "The slowest F1 chassis takes the grid's best value for each stat of each of its parts (the engine, ERS \
                and gearbox stay their supplier's).",
        proven: true,
        run: underdog,
    },
];

/// The part stats of every car fitted to an F1 team, as a query's `fitted` (DesignID, TeamID) and `stats` (the
/// stat's rowid, the team, the part type, the stat, UnitValue, Value).
const FITTED: &str = "fitted AS (SELECT DISTINCT l.DesignID, l.TeamID FROM Parts_CarLoadout l JOIN Teams t \
       ON t.TeamID = l.TeamID WHERE t.Formula = 1 AND l.DesignID IS NOT NULL), \
     stats AS (SELECT v.rowid AS id, f.TeamID AS team, d.PartType AS part, v.PartStat AS stat, v.UnitValue AS unit, \
       v.Value AS value FROM Parts_Designs_StatValues v JOIN Parts_Designs d ON d.DesignID = v.DesignID \
       JOIN fitted f ON f.DesignID = v.DesignID)";

/// The part stats that make a car quicker, on one 0-1000 scale: all but durability and the game's retired ones.
const PACE: &str = "stat NOT IN (11, 12, 15)";

pub fn find(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id.eq_ignore_ascii_case(id))
}

fn max_facilities(w: &mut Writer) -> Result<()> {
    let buildings: Vec<(i64, i64)> = w
        .db()
        .conn
        .prepare(
            "SELECT h.rowid, (SELECT b.BuildingID FROM Buildings b WHERE b.Type = h.BuildingType \
               ORDER BY b.UpgradeLevel DESC LIMIT 1) \
             FROM Buildings_HQ h WHERE h.TeamID = (SELECT TeamID FROM Player) ORDER BY h.BuildingType",
        )
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    for (rowid, top) in buildings {
        for (column, value) in [
            ("BuildingID", Cell::Int(top)),
            ("DegradationValue", Cell::Real(1.0)),
            ("BuildingState", Cell::Int(2)),
            ("WorkDone", Cell::Null),
        ] {
            w.set(&Edit {
                table: "Buildings_HQ".into(),
                rowid,
                column: column.into(),
                value,
            })?;
        }
    }
    Ok(())
}

fn equal_cars(w: &mut Writer) -> Result<()> {
    let stats = targets(
        w,
        &format!(
            "WITH {FITTED} SELECT DISTINCT s.id, a.unit, a.value FROM stats s JOIN (SELECT part, stat, \
             avg(unit) AS unit, avg(value) AS value FROM (SELECT DISTINCT id, part, stat, unit, value FROM stats) \
             GROUP BY part, stat) a ON a.part = s.part AND a.stat = s.stat ORDER BY s.id"
        ),
    )?;
    put_stats(w, stats)
}

fn underdog(w: &mut Writer) -> Result<()> {
    let stats = targets(
        w,
        &format!(
            "WITH {FITTED}, chassis AS (SELECT * FROM stats WHERE part >= 3), \
             slowest AS (SELECT team FROM chassis WHERE {PACE} GROUP BY team ORDER BY avg(value), team LIMIT 1) \
             SELECT DISTINCT s.id, b.unit, b.value FROM chassis s JOIN (SELECT part, stat, max(unit) AS unit, \
               max(value) AS value FROM chassis GROUP BY part, stat) b ON b.part = s.part AND b.stat = s.stat \
             WHERE s.team = (SELECT team FROM slowest) ORDER BY s.id"
        ),
    )?;
    put_stats(w, stats)
}

/// The (rowid, UnitValue, Value) a query gives for part stats.
fn targets(w: &Writer, query: &str) -> Result<Vec<(i64, f64, f64)>> {
    w.db()
        .conn
        .prepare(query)
        .and_then(|mut s| {
            s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect()
        })
        .map_err(sql)
}

/// Sets each part stat's UnitValue and then its Value, leaving one the UnitValue already moved close enough.
fn put_stats(w: &mut Writer, stats: Vec<(i64, f64, f64)>) -> Result<()> {
    for (rowid, unit, value) in stats {
        for (column, v) in [("UnitValue", unit), ("Value", value)] {
            let now = w.db().cell("Parts_Designs_StatValues", rowid, column)?.real();
            if now.is_some_and(|n| (n - v).abs() <= 1e-3) {
                continue;
            }
            w.set(&Edit {
                table: "Parts_Designs_StatValues".into(),
                rowid,
                column: column.into(),
                value: Cell::Real(v),
            })?;
        }
    }
    Ok(())
}
