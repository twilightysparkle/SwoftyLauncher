use super::DETAIL_W;
use crate::ui::tokens::space::{GAP, GUTTER};
use swofty_core::addons::builtin::CORE_ID;

/// The workspace's width on a page `content` wide in `room`: a column of 390 or 440 beside the list, or all but a third of the page.
pub(super) fn workspace_width(content: f32, room: super::model::Room) -> f32 {
    let avail = (content - 2. * GUTTER - GAP).max(0.);
    match room {
        super::model::Room::Medium if content < 1100. => 390.,
        super::model::Room::Medium => DETAIL_W,
        super::model::Room::Big => (avail - (avail * 0.32).max(400.)).max(DETAIL_W),
    }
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
    use super::{overflows, panel_pick, readable_req, workspace_width};
    use crate::features::addons::DETAIL_W;
    use swofty_core::addons::builtin::CORE_ID;

    #[test]
    fn the_workspace_is_a_column_or_all_but_a_third() {
        use crate::features::addons::model::Room;
        assert_eq!(workspace_width(1000., Room::Medium), 390.);
        assert_eq!(workspace_width(1500., Room::Medium), DETAIL_W);
        assert!((workspace_width(1500., Room::Big) - 968.).abs() < 1.);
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
