use rusqlite::{Connection, OptionalExtension};

use super::shift::{exists, sql};
use crate::Result;

const MARKER_KEY: &str = "part_figures";
const SHARED: &str = "Swofty_Lineage";
const DURABILITY: i64 = 15;
const OFF: f64 = 0.05;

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

pub fn mark(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO main.Swofty_Career (Key, Value) VALUES (?1, '1')",
        [MARKER_KEY],
    )
    .map_err(sql)?;
    Ok(())
}

pub fn repair(conn: &Connection) -> Result<usize> {
    if !exists(conn, "main", "Swofty_Career")? || exists(conn, "main", SHARED)? {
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
    let changed = fit(conn)?;
    if changed > 0 {
        mark(conn)?;
    }
    Ok(changed)
}
