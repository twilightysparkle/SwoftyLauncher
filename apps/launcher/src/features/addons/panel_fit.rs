use super::DETAIL_W;
use swofty_core::addons::builtin::CORE_ID;

/// The widest the side panel gets.
const PANEL_MAX: f32 = 760.;

/// The share of the page the side panel takes.
const PANEL_SHARE: f32 = 0.38;

/// The panel width from which an addon's settings sit in two columns.
pub(super) const TWO_COLUMNS: f32 = 560.;

/// The side panel's width on a page `content` wide: a share of it, so big windows give settings the room.
pub(super) fn panel_width(content: f32) -> f32 {
    (content * PANEL_SHARE).clamp(DETAIL_W, PANEL_MAX)
}

/// The addon the side panel shows among those `shown`: the one open, else the one last picked, else
/// SwoftyMod, else the first.
pub(super) fn panel_pick<'a>(
    open: Option<&'a str>,
    picked: Option<&'a str>,
    shown: &[&'a str],
) -> Option<&'a str> {
    [open, picked, Some(CORE_ID)]
        .into_iter()
        .flatten()
        .find(|id| shown.contains(id))
        .or_else(|| shown.first().copied())
}

/// Whether `text` runs past `lines` lines of body text `width` wide, by an average glyph width.
pub(super) fn overflows(text: &str, width: f32, lines: usize) -> bool {
    let per_line = (width / 6.6).floor().max(1.) as usize;
    let used: usize = text
        .lines()
        .map(|l| l.chars().count().div_ceil(per_line).max(1))
        .sum();
    used > lines
}

/// A version requirement as people read it: "≥0.2.11" for ">=0.2.11", nothing for any version.
pub(super) fn readable_req(req: &str) -> String {
    match req.trim() {
        "*" | "" => String::new(),
        r => r.replace(">=", "≥").replace("<=", "≤").replace(", ", " "),
    }
}

#[cfg(test)]
mod tests {
    use super::{overflows, panel_pick, panel_width, readable_req};
    use crate::features::addons::DETAIL_W;
    use swofty_core::addons::builtin::CORE_ID;

    #[test]
    fn the_panel_takes_a_share_of_the_page_within_bounds() {
        assert_eq!(panel_width(1000.), DETAIL_W);
        assert!((panel_width(1496.) - 568.48).abs() < 0.01);
        assert!((panel_width(1796.) - 682.48).abs() < 0.01);
        assert_eq!(panel_width(2600.), 760.);
    }

    #[test]
    fn the_panel_keeps_the_open_addon_then_the_last_picked_then_swoftymod() {
        let shown = ["a.one", CORE_ID, "a.two"];
        assert_eq!(panel_pick(Some("a.two"), Some("a.one"), &shown), Some("a.two"));
        assert_eq!(panel_pick(Some("a.gone"), Some("a.one"), &shown), Some("a.one"));
        assert_eq!(panel_pick(None, None, &shown), Some(CORE_ID));
        assert_eq!(
            panel_pick(None, Some("a.gone"), &["a.two", "a.one"]),
            Some("a.two")
        );
        assert_eq!(panel_pick(None, None, &[]), None);
    }

    #[test]
    fn long_descriptions_fold_and_short_ones_do_not() {
        let short = "Skips the cutscenes.";
        assert!(!overflows(short, 400., 2));
        let long = "Edit a running career from the launcher: cash, resource points, R&D, driver ratings, \
                    the calendar and the weather, in My Team and Driver Career, with backups and undo.";
        assert!(overflows(long, 400., 2));
        assert!(!overflows(long, 400., 4));
        assert!(overflows("One\nTwo\nThree", 400., 2));
    }

    #[test]
    fn requirements_read_as_people_write_them() {
        assert_eq!(readable_req(">=0.2.11"), "≥0.2.11");
        assert_eq!(readable_req(">=0.1.0, <0.3.0"), "≥0.1.0 <0.3.0");
        assert_eq!(readable_req("^1"), "^1");
        assert_eq!(readable_req("*"), "");
    }
}
