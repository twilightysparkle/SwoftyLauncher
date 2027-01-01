//! What the top bar keeps as the window narrows: the account's name goes first, then the launch status's word,
//! the wordmark, the game's name and the tabs' labels, and last the tabs fold into one menu.
//! Widths are in layout units.

use crate::features::update::{BESIDE_ICON_WIDTH, BESIDE_WIDTH};
use crate::shell::play_bar::LAUNCH_GAP;
use crate::ui::scale::text_scale;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Step {
    Full,
    AccountFace,
    StatusDot,
    LogoOnly,
    GameArt,
    NavIcons,
    NavMenu,
}

/// Where the launch status shows beside Play.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum StatusSpot {
    /// A dot and its word, left of the game.
    Word,
    /// Just the dot.
    Dot,
    /// A dot on the corner of the game's picture, which takes no room.
    Art,
}

impl Step {
    const ALL: [Step; 7] = [
        Step::Full,
        Step::AccountFace,
        Step::StatusDot,
        Step::LogoOnly,
        Step::GameArt,
        Step::NavIcons,
        Step::NavMenu,
    ];

    pub(super) fn account_name(self) -> bool {
        self < Self::AccountFace
    }

    pub(super) fn status(self) -> StatusSpot {
        match self {
            s if s < Self::StatusDot => StatusSpot::Word,
            Self::StatusDot | Self::LogoOnly => StatusSpot::Dot,
            _ => StatusSpot::Art,
        }
    }

    pub(super) fn game_name(self) -> bool {
        self < Self::GameArt
    }

    pub(super) fn wordmark(self) -> bool {
        self < Self::LogoOnly
    }

    pub(super) fn nav_labels(self) -> bool {
        self < Self::NavIcons
    }

    pub(super) fn nav_menu(self) -> bool {
        self == Self::NavMenu
    }
}

pub(super) const PAD_LEFT: f32 = 28.;
pub(super) const PAD_RIGHT: f32 = 16.;
pub(super) const GAP: f32 = 8.;
const LOGO: f32 = 44.;
const WORDMARK: f32 = 6. + 80.;
const LOGO_MARGIN: f32 = 22.;
const TAB_PAD: f32 = 26.;
const TAB_ICON: f32 = 20. + 9.;
const TAB_GAP: f32 = 4.;
const TAB_CHAR: f32 = 7.9;
const LOCK: f32 = 6. + 13.;
const MENU: f32 = 150.;
const GAME_ART: f32 = 6. + 36. + 8. + 14. + 12. + 6.;
const GAME_CHAR: f32 = 10.5;
const GAME_TEXT_MIN: f32 = 54.;
const STATUS_DOT: f32 = 8. + 10.;
const STATUS_CHAR: f32 = 6.6;
const ICON: f32 = super::ACTION_HEIGHT;
const FACE: f32 = 6. + 36. + 8.;
const NAME_CHAR: f32 = 7.6;
const CHEVRON: f32 = 10. + 14. + 12.;
const LOG_IN: f32 = 110.;

/// How many Latin letters `text` is as wide as: a Cyrillic letter is about a tenth wider, and a Chinese or Korean
/// character takes two.
pub(crate) fn letters(text: &str) -> f32 {
    text.chars()
        .map(|c| match c {
            '\u{400}'..='\u{52f}' => 1.1,
            '\u{2e80}'.. => 2.,
            _ => 1.,
        })
        .sum()
}

/// What the bar has to hold. Lengths are in [`letters`].
pub(super) struct Parts {
    /// Each tab's label length, and how many tabs at the end are locked.
    pub labels: Vec<f32>,
    pub locked: usize,
    /// The game's name length and the width of the Play control beside it.
    pub game: f32,
    pub play: f32,
    /// Whether an Update stands beside Play: its icon, and its word where [`update_word`] says so.
    pub update: bool,
    /// The length of the longest launch status.
    pub status: f32,
    /// Signed in: the lengths of the name and of the status line.
    pub who: Option<(f32, f32)>,
}

/// Only grow the progress line into spare room. Its contents must not move the other controls.
pub(super) fn game_text_width(bar: f32, parts: &Parts, step: Step, update_word: bool) -> Option<f32> {
    step.game_name().then(|| {
        let spare = (bar - width(parts, step, update_word)).max(0.);
        ((parts.game * GAME_CHAR).max(GAME_TEXT_MIN) + spare).min(170.)
    })
}

fn width(parts: &Parts, step: Step, update_word: bool) -> f32 {
    let logo = LOGO + if step.wordmark() { WORDMARK } else { 0. } + LOGO_MARGIN;
    let tabs = if step.nav_menu() {
        MENU
    } else {
        let label = |letters: f32| {
            if step.nav_labels() {
                TAB_ICON + letters * TAB_CHAR * text_scale()
            } else {
                20.
            }
        };
        let locks = if step.nav_labels() {
            parts.locked as f32 * LOCK
        } else {
            0.
        };
        parts.labels.iter().map(|c| TAB_PAD + label(*c)).sum::<f32>()
            + TAB_GAP * parts.labels.len().saturating_sub(1) as f32
            + locks
    };
    let game = GAME_ART
        + if step.game_name() {
            (parts.game * GAME_CHAR).max(GAME_TEXT_MIN)
        } else {
            0.
        };
    let update = match (parts.update, update_word) {
        (false, _) => 0.,
        (true, true) => LAUNCH_GAP + BESIDE_WIDTH,
        (true, false) => LAUNCH_GAP + BESIDE_ICON_WIDTH,
    };
    let status = match step.status() {
        StatusSpot::Word => STATUS_DOT + 6. + parts.status * STATUS_CHAR * text_scale(),
        StatusSpot::Dot => STATUS_DOT,
        StatusSpot::Art => 0.,
    };
    let account = match parts.who {
        None => LOG_IN,
        Some((name, status)) if step.account_name() => {
            FACE + (name.max(status) * NAME_CHAR * text_scale()).min(150.) + CHEVRON
        }
        Some(_) => FACE + CHEVRON - 10.,
    };
    PAD_LEFT
        + logo
        + tabs
        + 24.
        + status
        + game
        + parts.play
        + update
        + 3. * ICON
        + account
        + 6. * GAP
        + PAD_RIGHT
}

/// The fullest bar that fits in `bar` layout units.
pub(super) fn choose(bar: f32, parts: &Parts) -> Step {
    fullest(bar, parts, update_word(bar, parts))
}

fn fullest(bar: f32, parts: &Parts, update_word: bool) -> Step {
    Step::ALL
        .into_iter()
        .find(|s| width(parts, *s, update_word) <= bar)
        .unwrap_or(Step::NavMenu)
}

/// Whether the Update beside Play shows its word. The tabs' labels come before it, everything else gives way to it.
pub(super) fn update_word(bar: f32, parts: &Parts) -> bool {
    let (with, without) = (fullest(bar, parts, true), fullest(bar, parts, false));
    parts.update && (with.nav_labels() || (with == without && with != Step::NavMenu))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: [&str; 7] = [
        "Home",
        "Library",
        "Discover",
        "Donate",
        "Time Trial",
        "Multiplayer",
        "Co-op",
    ];

    fn f1(who: Option<(f32, f32)>) -> Parts {
        f1_in(ENGLISH, who)
    }

    fn f1_in(labels: [&str; 7], who: Option<(f32, f32)>) -> Parts {
        Parts {
            labels: labels.iter().map(|l| letters(l)).collect(),
            locked: if who.is_some() { 0 } else { 2 },
            game: letters("F1 25"),
            play: 184.,
            update: false,
            status: letters("Will rebuild"),
            who,
        }
    }

    #[test]
    fn wider_scripts_count_for_more_than_their_characters() {
        assert_eq!(letters("Co-op"), 5.);
        assert_eq!(letters("Contrarrel\u{f3}gio"), 14.);
        assert_eq!(letters("\u{5408}\u{4f5c}\u{6a21}\u{5f0f}"), 8.);
        assert_eq!(letters("\u{d611}\u{b3d9}"), 4.);
        assert!((letters("\u{41a}\u{43e}\u{43e}\u{43f}") - 4.4).abs() < 0.01);
    }

    #[test]
    fn the_first_window_names_the_tabs_in_russian_and_chinese() {
        let first = 1440. / 0.85;
        let russian = [
            "Главная",
            "Библиотека",
            "Обзор",
            "Пожертвовать",
            "Заезд на время",
            "Мультиплеер",
            "Кооп",
        ];
        assert_eq!(choose(first, &f1_in(russian, Some((4., 14.)))), Step::GameArt);
        let chinese = ["主页", "库", "发现", "捐赠", "计时赛", "多人游戏", "合作模式"];
        let step = choose(first, &f1_in(chinese, Some((4., 4.))));
        assert!(step.nav_labels(), "{step:?}");
    }

    #[test]
    fn progress_uses_only_the_room_left_by_navigation() {
        let parts = f1(Some((6., 14.)));
        let base = width(&parts, Step::Full, false);
        assert_eq!(
            game_text_width(base + 10., &parts, Step::Full, false),
            Some(GAME_TEXT_MIN + 10.)
        );
        assert_eq!(
            game_text_width(base + 300., &parts, Step::Full, false),
            Some(170.)
        );
        assert_eq!(game_text_width(base, &parts, Step::GameArt, false), None);
    }

    #[test]
    fn a_wide_window_keeps_everything() {
        assert_eq!(choose(1976., &f1(Some((6., 14.)))), Step::Full);
        assert_eq!(choose(1976., &f1(None)), Step::Full);
    }

    #[test]
    fn the_first_window_keeps_the_wordmark_and_marks_the_launch_status() {
        let step = choose(1440. / 0.85, &f1(Some((6., 14.))));
        assert!(step.wordmark(), "{step:?}");
        assert_eq!(step.status(), StatusSpot::Dot, "{step:?}");
    }

    #[test]
    fn it_gives_things_up_in_order_as_the_window_narrows() {
        let parts = f1(Some((6., 14.)));
        let mut last = Step::Full;
        for bar in (600..2000).rev().step_by(10) {
            let step = choose(bar as f32, &parts);
            assert!(step >= last, "{bar}: {step:?} after {last:?}");
            last = step;
        }
        assert_eq!(last, Step::NavMenu);
    }

    #[test]
    fn every_step_it_picks_fits_unless_it_is_the_menu() {
        let parts = f1(Some((12., 22.)));
        for bar in (900..2000).step_by(10) {
            let step = choose(bar as f32, &parts);
            assert!(step == Step::NavMenu || width(&parts, step, false) <= bar as f32);
        }
    }

    #[test]
    fn the_smallest_window_still_shows_the_tabs_as_icons() {
        let at_min = 1024. / 0.85;
        assert!(choose(at_min, &f1(Some((6., 14.)))) <= Step::NavIcons);
    }

    #[test]
    fn an_update_beside_play_keeps_the_tabs_names_and_fits_the_smallest_window() {
        let mut parts = f1(Some((6., 14.)));
        parts.update = true;
        for bar in [1650., 1800., 1976.] {
            assert!(
                update_word(bar, &parts) && choose(bar, &parts).nav_labels(),
                "{bar}"
            );
        }
        // The first window, less its three window buttons.
        let first = (1440. - 3. * 34.) / 0.85;
        assert!(choose(first, &parts).nav_labels());
        assert!(!update_word(first, &parts));
        let at_min = 1024. / 0.85;
        let word = update_word(at_min, &parts);
        assert!(width(&parts, choose(at_min, &parts), word) <= at_min);
    }
}
