//! Sponsor bonuses the game never ends: its season change drops a sponsor deal's row for a secondary bonus and keeps
//! the effect, which then applies for good and piles up each season.

use rusqlite::Connection;

use super::shift::{exists, sql};
use crate::Result;

pub const NAME: &str = "sponsor_bonuses";

/// `EEffectSource::SponsorshipSecondaryBonus`.
const SECONDARY_BONUS: i64 = 1;
const EFFECTS: &str = "Effects_ActiveEffects";
const DEALS: &str = "Sponsorship_ActivePackages_SecondaryBonuses";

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
    if removed > 0 {
        facts.push(format!(
            "{NAME}: removed {removed} sponsor bonus(es) no sponsor deal holds"
        ));
    }
    Ok(removed)
}
