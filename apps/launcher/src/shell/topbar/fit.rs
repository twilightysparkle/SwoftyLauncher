#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Step {
    Full,
    TightTabs,
    SmallAccount,
    AccountIconOnly,
    LogoOnly,
    OffCentre,
    Collapsed,
}

impl Step {
    pub(super) fn tight(self) -> bool {
        self != Self::Full
    }

    pub(super) fn account(self) -> Account {
        match self {
            Self::Full | Self::TightTabs => Account::Full,
            Self::SmallAccount => Account::Small,
            _ => Account::IconOnly,
        }
    }

    pub(super) fn wordmark(self) -> bool {
        !matches!(self, Self::LogoOnly | Self::OffCentre | Self::Collapsed)
    }

    pub(super) fn collapsed(self) -> bool {
        self == Self::Collapsed
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Account {
    Full,
    Small,
    IconOnly,
}

pub(super) const GAP: f32 = 16.;
pub(super) const INSET: f32 = 14.;
const LOGO: f32 = INSET + 42.;
const WORDMARK: f32 = 10. + 84.;
const ACTIONS: f32 = 44. + 4. + 44. + 6. + 10.;
const TAB_ICON_PAD: f32 = 44.;
const TAB_ICON_PAD_TIGHT: f32 = 20.;
const CHAR: f32 = 7.4;
/// The rule between the two groups of tabs, with its margins.
pub(super) const RULE: f32 = 1. + 2. * 8. + 2. * 2.;
/// The lock after the label of each tab that needs a session, while signed out, with its gap.
const LOCK: f32 = 12. + 4.;
const NAME_CHAR: f32 = 8.2;
const STATUS_CHAR: f32 = 6.6;
/// The space between the account area and the window's right edge.
pub(super) const ACCOUNT_MARGIN: f32 = INSET;
/// The signed-in chip around its text: padding, the picture, gaps and the chevron.
const CHIP: f32 = 8. + 28. + 8. + 8. + 14. + 8.;
/// The chip with only the picture, the same size as the buttons beside it.
const CHIP_SQUARE: f32 = 44.;

/// What the tab strip holds: its labels, where the right-hand group starts, and how many tabs at its end are
/// locked.
pub(super) struct Strip<'a> {
    pub labels: &'a [&'a str],
    pub split: Option<usize>,
    pub locked: usize,
}

/// What the account area shows: nothing signed in, or the lengths of the name and of the status line.
pub(super) type Who = Option<(usize, usize)>;

pub(super) fn bar_width(window: f32, window_buttons: usize) -> f32 {
    window - window_buttons as f32 * f32::from(gpui_kit::component::TITLE_BAR_HEIGHT)
}

pub(super) fn tabs_width(strip: &Strip, tight: bool) -> f32 {
    let pad = if tight { TAB_ICON_PAD_TIGHT } else { TAB_ICON_PAD };
    let labels = strip.labels;
    let locks = if tight { 0. } else { strip.locked as f32 * LOCK };
    labels
        .iter()
        .map(|l| (l.chars().count() as f32 * CHAR).max(26.) + pad)
        .sum::<f32>()
        + 2. * labels.len().saturating_sub(1) as f32
        + strip.split.map_or(0., |_| RULE)
        + locks
}

/// The widest the chip's text gets with the status line, and with the name alone.
pub(super) const CHIP_TEXT: f32 = 150.;
pub(super) const CHIP_TEXT_SMALL: f32 = 110.;

fn account_width(account: Account, who: Who) -> f32 {
    ACCOUNT_MARGIN
        + match (account, who) {
            (Account::Full | Account::Small, None) => 2. * 16. + 18. + 8. + 6. * NAME_CHAR,
            (Account::IconOnly, _) => CHIP_SQUARE,
            (Account::Full, Some((name, status))) => {
                CHIP + (name as f32 * NAME_CHAR)
                    .max(status as f32 * STATUS_CHAR)
                    .min(CHIP_TEXT)
            }
            (Account::Small, Some((name, _))) => CHIP + (name as f32 * NAME_CHAR).min(CHIP_TEXT_SMALL),
        }
}

pub(super) fn choose(width: f32, strip: &Strip, who: Who) -> Step {
    for step in [
        Step::Full,
        Step::TightTabs,
        Step::SmallAccount,
        Step::AccountIconOnly,
        Step::LogoOnly,
        Step::OffCentre,
    ] {
        let left = LOGO + if step.wordmark() { WORDMARK } else { 0. };
        let right = ACTIONS + account_width(step.account(), who);
        let tabs = tabs_width(strip, step.tight());
        let sides = if step == Step::OffCentre {
            left + right
        } else {
            2. * left.max(right)
        };
        if width >= tabs + sides + 2. * GAP {
            return step;
        }
    }
    Step::Collapsed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::tabs::{Tab, group_split};

    const MIN_WINDOW: u32 = crate::ui::scale::MIN_WINDOW_WIDTH as u32;
    const WINDOWS_BUTTONS: usize = 3;
    const WHO: [Who; 5] = [None, Some((5, 6)), Some((14, 21)), Some((32, 30)), Some((7, 64))];

    fn labels() -> Vec<&'static str> {
        Tab::ALL.iter().map(|t| t.label()).collect()
    }

    fn locked(who: Who) -> usize {
        if who.is_none() {
            Tab::ALL.iter().filter(|t| t.needs_session()).count()
        } else {
            0
        }
    }

    fn strip<'a>(labels: &'a [&'a str], who: Who) -> Strip<'a> {
        Strip {
            labels,
            split: group_split(&Tab::ALL),
            locked: locked(who),
        }
    }

    /// The step for a bar `bar` wide, and the room left of the tabs and right of them: the two sides share the
    /// bar equally until one of them needs more than half.
    fn clearances(bar: f32, who: Who) -> (Step, f32, f32) {
        let labels = labels();
        let strip = strip(&labels, who);
        let step = choose(bar, &strip, who);
        let left = LOGO + if step.wordmark() { WORDMARK } else { 0. };
        let right = ACTIONS + account_width(step.account(), who);
        let tabs = tabs_width(&strip, step.tight());
        let free = bar - tabs - 2. * GAP;
        let left_box = (free / 2.).max(left).min(free - right);
        (step, left_box + GAP - left, free - left_box + GAP - right)
    }

    #[test]
    fn a_wide_window_keeps_everything() {
        let labels: Vec<&str> = Tab::ALL.iter().map(|t| t.label()).collect();
        let split = group_split(&Tab::ALL);
        let out = Strip {
            labels: &labels,
            split,
            locked: 3,
        };
        let signed_in = Strip {
            labels: &labels,
            split,
            locked: 0,
        };
        assert_eq!(choose(1600., &out, None), Step::Full);
        assert_eq!(choose(1600., &signed_in, Some((7, 21))), Step::Full);
        assert_eq!(choose(1440., &signed_in, Some((7, 21))), Step::TightTabs);
    }

    #[test]
    fn the_rule_and_the_locks_take_room() {
        let labels = labels();
        let plain = Strip {
            labels: &labels,
            split: None,
            locked: 0,
        };
        let ruled = Strip {
            labels: &labels,
            split: Some(4),
            locked: 0,
        };
        let locked = Strip {
            labels: &labels,
            split: Some(4),
            locked: 3,
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(tabs_width(&ruled, false) - tabs_width(&plain, false), RULE));
        assert!(near(
            tabs_width(&locked, false) - tabs_width(&ruled, false),
            3. * LOCK
        ));
        assert!(
            near(tabs_width(&locked, true), tabs_width(&ruled, true)),
            "tight tabs drop the locks"
        );
    }

    #[test]
    fn it_degrades_one_step_at_a_time_as_the_window_narrows() {
        let labels = labels();
        let order = [
            Step::Full,
            Step::TightTabs,
            Step::SmallAccount,
            Step::AccountIconOnly,
            Step::LogoOnly,
            Step::OffCentre,
            Step::Collapsed,
        ];
        for who in WHO {
            let strip = strip(&labels, who);
            let mut last = 0;
            for width in (300..1800).rev().step_by(10) {
                let at = order
                    .iter()
                    .position(|s| *s == choose(width as f32, &strip, who))
                    .unwrap();
                assert!(at >= last, "{width} {who:?}");
                last = at;
            }
            assert_eq!(last, order.len() - 1);
        }
    }

    #[test]
    fn the_tabs_never_overlap_what_is_beside_them_unless_collapsed() {
        for who in WHO {
            for width in (320..1800).step_by(5) {
                let (step, left, right) = clearances(width as f32, who);
                if step.collapsed() {
                    continue;
                }
                assert!(left >= GAP - 0.01, "{width} {who:?}");
                assert!(right >= GAP - 0.01, "{width} {who:?}");
            }
        }
    }

    #[test]
    fn the_window_buttons_come_off_the_width_the_bar_has() {
        assert_eq!(bar_width(1024., 0), 1024.);
        assert_eq!(bar_width(1024., WINDOWS_BUTTONS), 1024. - 3. * 34.);
    }

    #[test]
    fn every_tab_stays_in_the_bar_beside_the_window_buttons_at_every_window_width() {
        for buttons in [0, 1, WINDOWS_BUTTONS] {
            for who in WHO {
                for width in MIN_WINDOW..=2560 {
                    let bar = bar_width(width as f32, buttons);
                    let (step, left, right) = clearances(bar, who);
                    assert!(!step.collapsed(), "{width} {buttons} {who:?}");
                    assert!(left >= GAP - 0.01, "{width} {buttons} {who:?}");
                    assert!(right >= GAP - 0.01, "{width} {buttons} {who:?}");
                }
            }
        }
    }

    #[test]
    fn overcooked_2s_bar_with_friends_stays_whole_at_every_window_width() {
        let tabs = crate::shell::games::tabs_of(swofty_core::game::GameId::Overcooked2);
        let labels: Vec<&str> = tabs.iter().map(|t| t.label()).collect();
        for who in WHO {
            let strip = Strip {
                labels: &labels,
                split: group_split(tabs),
                locked: if who.is_none() { 1 } else { 0 },
            };
            assert!(strip.split.is_some(), "Friends sits past the rule");
            assert_eq!(choose(1600., &strip, who), Step::Full, "{who:?}");
            for width in MIN_WINDOW..=2560 {
                let bar = bar_width(width as f32, WINDOWS_BUTTONS);
                assert!(!choose(bar, &strip, who).collapsed(), "{width} {who:?}");
            }
        }
    }

    #[test]
    fn a_narrow_window_drops_the_status_line_then_the_name() {
        assert_eq!(Step::Full.account(), Account::Full);
        assert_eq!(Step::SmallAccount.account(), Account::Small);
        assert_eq!(Step::AccountIconOnly.account(), Account::IconOnly);
        let who = Some((6, 40));
        assert!(account_width(Account::Small, who) < account_width(Account::Full, who));
        assert!(account_width(Account::IconOnly, who) < account_width(Account::Small, who));
    }

    #[test]
    fn a_window_at_its_minimum_width_no_longer_keeps_the_wide_tabs() {
        let (step, _, right) = clearances(bar_width(MIN_WINDOW as f32, WINDOWS_BUTTONS), Some((5, 6)));
        assert_ne!(step, Step::Full);
        assert!(right >= GAP);
    }

    #[test]
    fn only_a_very_narrow_window_takes_the_dropdown() {
        let labels = labels();
        let strip = strip(&labels, None);
        assert_ne!(choose(1000., &strip, None), Step::Collapsed);
        assert!(choose(560., &strip, None) == Step::Collapsed);
    }

    #[test]
    fn the_tabs_leave_the_centre_before_they_fold_into_the_dropdown() {
        let labels = labels();
        for who in WHO {
            let strip = strip(&labels, who);
            let widths: Vec<u32> = (300..1400)
                .filter(|w| choose(*w as f32, &strip, who) == Step::OffCentre)
                .collect();
            assert!(!widths.is_empty(), "{who:?}");
        }
    }
}
