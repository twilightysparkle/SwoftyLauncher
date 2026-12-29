//! Which records of the game database are row counts that an imported mod may not lower.

use crate::dbedit::Catalog;

const ENTRANT_LIST: &str = "entrants.entrant_lists.entrant_list_";

/// Whether `key` counts the rows of a table the game finds rows in by name or by place. A calendar's events and an
/// entrant list's entrants are lists a mod shortens on purpose: their count is the calendar's and the grid's length.
pub fn keeps(catalog: &Catalog, key: u64) -> bool {
    catalog
        .instance_count(key)
        .is_some_and(|(container, word)| kept(&catalog.path(container), word))
}

fn kept(container: &str, word: &str) -> bool {
    match word {
        "fixed_event_reference" => false,
        "entrant" => !container.starts_with(ENTRANT_LIST),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calendar_and_a_list_of_entrants_may_be_shortened_and_the_tables_may_not() {
        assert!(kept("track_data.game_setup", "TrackDataSet"));
        assert!(kept("entrants.animation", "driver_animation_set"));
        assert!(kept("entrants.entrant_lists.entrants", "entrant"));
        assert!(kept("entrants", "team"));
        assert!(!kept("entrants.entrant_lists.entrant_list_3", "entrant"));
        assert!(!kept(
            "schedule.track_lists.track_event_list_0",
            "fixed_event_reference"
        ));
    }
}
