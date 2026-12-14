//! The stock UI elements the in-game core's catalogue (`core/std/elements.js`) lists, each with the title the SWOFTY
//! menu shows it under, so the launcher names the element a conflict is about the same way.

use std::collections::HashMap;
use std::sync::LazyLock;

const CATALOGUE: &str = include_str!("../../../../../games/f1_manager_24/core/std/elements.js");

static TITLES: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| titles(CATALOGUE));

/// The title of the element `id`, such as "Fastest lap banner" for `race.fastest_lap`.
pub fn title(id: &str) -> Option<&'static str> {
    TITLES.get(id).copied()
}

/// Each catalogue line's element id and title: `"<id>": { ..., title: "<title>", ... }`.
fn titles(js: &'static str) -> HashMap<&'static str, &'static str> {
    js.lines()
        .filter_map(|line| {
            let rest = line.trim_start().strip_prefix('"')?;
            let (id, rest) = rest.split_once("\": {")?;
            let (_, rest) = rest.split_once("title: \"")?;
            let (title, _) = rest.split_once('"')?;
            Some((id, title))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalogue_element_has_its_menu_title() {
        assert_eq!(title("race.fastest_lap"), Some("Fastest lap banner"));
        assert_eq!(title("race.timing_tower"), Some("Timing tower"));
        assert_eq!(title("race.nope"), None);
        let listed = CATALOGUE
            .lines()
            .filter(|l| l.trim_start().starts_with('"') && l.contains(" view: \""))
            .count();
        assert!(listed > 20);
        assert_eq!(TITLES.len(), listed);
    }
}
