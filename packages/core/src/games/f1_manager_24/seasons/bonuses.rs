//! Sponsor bonuses the game never ends: its season change drops a sponsor deal's row for a secondary bonus and keeps
//! the effect, which then applies for good and piles up each season. A season career gets a trigger that ends the
//! effect with the deal's row, so none is left between one Play and the next.

use rusqlite::Connection;

use super::shift::{exists, sql};
use crate::Result;
use crate::games::f1_manager_24::build::careers::TABLE as MARKER;

pub const NAME: &str = "sponsor_bonuses";

/// `EEffectSource::SponsorshipSecondaryBonus`.
const SECONDARY_BONUS: i64 = 1;
const EFFECTS: &str = "Effects_ActiveEffects";
const DEALS: &str = "Sponsorship_ActivePackages_SecondaryBonuses";
const SEASON_PACKS: &str = "swofty.f1m-seasons-";
pub const TRIGGER: &str = "SW_SponsorBonus_OnDealDelete";

pub fn repair(conn: &Connection, facts: &mut Vec<String>) -> Result<usize> {
    if !exists(conn, "main", EFFECTS)? || !exists(conn, "main", DEALS)? {
        return Ok(0);
    }
    let removed = conn
        .execute(
            &format!(
                "DELETE FROM main.{EFFECTS} WHERE Source = ?1 AND NOT EXISTS \
                 (SELECT 1 FROM main.{DEALS} d WHERE d.ActiveEffectID = {EFFECTS}.ActiveEffectID)"
            ),
            [SECONDARY_BONUS],
        )
        .map_err(sql)?;
    let installed = install(conn)?;
    if removed > 0 || installed {
        let held = match installed || has_trigger(conn)? {
            true => "; the trigger that ends a bonus with its deal is in",
            false => "",
        };
        facts.push(format!(
            "{NAME}: removed {removed} sponsor bonus(es) no sponsor deal holds{held}"
        ));
    }
    Ok(removed + usize::from(installed))
}

/// Adds the trigger to a season pack's career that lacks it. Any other career is left as it is.
pub fn install(conn: &Connection) -> Result<bool> {
    for table in [EFFECTS, DEALS, MARKER] {
        if !exists(conn, "main", table)? {
            return Ok(false);
        }
    }
    let season: bool = conn
        .query_row(
            &format!("SELECT count(*) > 0 FROM main.{MARKER} WHERE Key = 'career' AND instr(Value, ?1) = 1"),
            [SEASON_PACKS],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if !season || has_trigger(conn)? {
        return Ok(false);
    }
    conn.execute_batch(&format!(
        "CREATE TRIGGER main.{TRIGGER} AFTER DELETE ON {DEALS} BEGIN \
         DELETE FROM {EFFECTS} WHERE ActiveEffectID = OLD.ActiveEffectID AND Source = {SECONDARY_BONUS} \
         AND NOT EXISTS (SELECT 1 FROM {DEALS} WHERE ActiveEffectID = OLD.ActiveEffectID); END"
    ))
    .map_err(sql)?;
    Ok(true)
}

fn has_trigger(conn: &Connection) -> Result<bool> {
    conn.query_row(
        "SELECT count(*) > 0 FROM main.sqlite_master WHERE type = 'trigger' AND name = ?1",
        [TRIGGER],
        |r| r.get(0),
    )
    .map_err(sql)
}
