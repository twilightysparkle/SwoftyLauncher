use rusqlite::{Connection, OptionalExtension};

use super::shift::{exists, one, sql};
use crate::Result;

const MARKER_KEY: &str = "part_allocation";
const SHARED: &str = "Swofty_Lineage";

/// The stock game gives each car as many engines, ERS and gearboxes as its 2024 limits allow (4, 2 and 4). A season
/// with a lower limit leaves a car over it, so the unused spares made last go. A car that no longer holds exactly the
/// stock number was changed in play and is left alone.
const TRIM: &str = "
DELETE FROM main.Parts_Items WHERE ItemID IN (
  WITH kind(part, stock, name) AS (VALUES (0, 4, 'EngineLimit'), (1, 2, 'ErsLimit'), (2, 4, 'GearboxLimit')),
  held AS (
    SELECT i.ItemID, d.TeamID, d.PartType, i.AssociatedCar, i.ManufactureNumber, k.stock, r.CurrentValue AS allowed,
      i.LastEquippedCar IS NULL
        AND i.ItemID NOT IN (SELECT ItemID FROM main.Parts_CarLoadout WHERE ItemID IS NOT NULL) AS spare
    FROM main.Parts_Items i
    JOIN main.Parts_Designs d ON d.DesignID = i.DesignID
    JOIN kind k ON k.part = d.PartType
    JOIN main.Regulations_Enum_Changes r ON r.Name = k.name),
  ranked AS (
    SELECT ItemID, spare, stock, allowed,
      count(*) OVER (PARTITION BY TeamID, PartType, AssociatedCar) AS have,
      sum(spare) OVER (PARTITION BY TeamID, PartType, AssociatedCar ORDER BY ManufactureNumber DESC, ItemID DESC) AS nth
    FROM held)
  SELECT ItemID FROM ranked WHERE spare AND have = stock AND nth <= have - allowed)
";

pub fn trim(conn: &Connection) -> Result<usize> {
    for t in [
        "Parts_Items",
        "Parts_Designs",
        "Parts_CarLoadout",
        "Regulations_Enum_Changes",
    ] {
        if !exists(conn, "main", t)? {
            return Ok(0);
        }
    }
    conn.execute(TRIM, []).map_err(sql)
}

pub(super) fn told(conn: &Connection, removed: usize) -> Result<Option<String>> {
    if removed == 0 {
        return Ok(None);
    }
    let season = match exists(conn, "main", "Player_State")? {
        true => one(conn, "SELECT CurrentSeason FROM main.Player_State")?.to_string(),
        false => "season's".into(),
    };
    Ok(Some(format!(
        "{MARKER_KEY}: removed {removed} unused spare part(s) above the {season} limits"
    )))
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

pub(super) fn repair_told(conn: &Connection, lines: &mut Vec<String>) -> Result<usize> {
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
    let removed = trim(conn)?;
    if removed > 0 {
        lines.extend(told(conn, removed)?);
        mark(conn)?;
    }
    Ok(removed)
}
