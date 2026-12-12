//! The Settings page: a search box and the categories on the left, the launcher's own under General and then each
//! game's under its name, and the chosen category's sections on the right, or every row the search matches under
//! its group and category. Storage shows where Swofty keeps its files: the data folder's size by part, the room
//! left on its drive and on the drive F1 25 needs, and clearing old game session logs.

mod account;
mod category;
mod group;
mod notifications;
mod privacy;
mod sections;
mod side_game;
mod usage;

use crate::ui::scale::px;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::data::space::Usage;
use swofty_core::game::GameId;
use swofty_i18n::{tr, trf, trn};

use crate::shell::play_bar::picker::art;
use crate::shell::{Page, Shell};
use crate::ui::form::{SettingsSection, side_nav_item};
use crate::ui::theme::Palette;
use category::{GameCategory, RailGroup, group_label};
use group::{Card, Found, Group, Query};

pub use category::{Category, General};
pub use usage::{GameCopy, clear_logs_at_start, low_space_warning};

const NAV_WIDTH: f32 = 260.;
const CONTENT_PAD_X: f32 = 36.;
const SECTION_GAP: f32 = 24.;
/// The content width (unscaled, rail excluded) from which section cards sit in two columns.
const TWO_COLUMNS_FROM: f32 = 1300.;

/// Opens Settings for a `SWOFTY_LAUNCHER_OPEN_PAGE` value: `settings`, `settings:<category>` or `account`. A key
/// that names its game, such as `overcooked_2:game`, opens that game's category whichever game is shown.
pub(crate) fn open_link(shell: &mut Shell, link: &str, cx: &mut Context<Shell>) {
    let key = link.strip_prefix("settings:").unwrap_or(link);
    let category = Category::from_key(key);
    if let Some(category) = category {
        shell.settings.category = category;
    }
    shell.open_page(Page::Settings, cx);
    if let Some(category) = category.filter(|_| Category::names_game(key)) {
        shell.settings.category = category;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AddonRecheck {
    #[default]
    Idle,
    Checking {
        cleared_skipped: usize,
    },
    Done {
        cleared_skipped: usize,
        available: usize,
        error: Option<String>,
    },
}

pub(super) fn addon_recheck_description(state: &AddonRecheck, skipped_count: usize) -> String {
    match state {
        AddonRecheck::Idle => {
            if skipped_count == 0 {
                tr("Check the Addon Browser catalog for addon updates and clear any versions you skipped.")
                    .to_owned()
            } else {
                trf!(
                    "{skipped} currently skipped. Rechecking clears skipped versions and checks the catalog for addon updates.",
                    skipped = trn(skipped_count, "{count} addon update", "{count} addon updates")
                )
            }
        }
        AddonRecheck::Checking { cleared_skipped } => {
            if *cleared_skipped > 0 {
                trf!(
                    "Cleared {skipped}. Rechecking addon updates…",
                    skipped = trn(
                        *cleared_skipped,
                        "{count} skipped version",
                        "{count} skipped versions"
                    )
                )
            } else {
                tr("Rechecking addon updates…").to_owned()
            }
        }
        AddonRecheck::Done {
            cleared_skipped,
            available,
            error,
        } => {
            if let Some(error) = error {
                if *cleared_skipped > 0 {
                    trf!(
                        "Cleared {skipped}, but couldn't check the catalog: {error}",
                        skipped = trn(
                            *cleared_skipped,
                            "{count} skipped version",
                            "{count} skipped versions"
                        ),
                        error = error
                    )
                } else {
                    trf!("Couldn't check for addon updates: {error}", error = error)
                }
            } else if *available > 0 {
                let updates = trn(
                    *available,
                    "{count} addon update available",
                    "{count} addon updates available",
                );
                if *cleared_skipped > 0 {
                    trf!(
                        "{updates} ({skipped} cleared).",
                        updates = updates,
                        skipped = trn(
                            *cleared_skipped,
                            "{count} skipped version",
                            "{count} skipped versions"
                        )
                    )
                } else {
                    trf!("{updates}.", updates = updates)
                }
            } else if *cleared_skipped > 0 {
                trf!(
                    "All addons up to date ({skipped} cleared).",
                    skipped = trn(
                        *cleared_skipped,
                        "{count} skipped version",
                        "{count} skipped versions"
                    )
                )
            } else {
                tr("All addons up to date.").to_owned()
            }
        }
    }
}

#[derive(Default)]
pub struct Settings {
    pub category: Category,
    pub usage: Option<Usage>,
    pub prunable: swofty_core::data::space::Pruned,
    pub measuring: bool,
    pub clearing: bool,
    pub cache: GameCopy,
    pub addon_recheck: AddonRecheck,
    search: Option<SearchBox>,
    social: privacy::SocialSettings,
}

/// The rail's search box, which redraws the page as the player types.
struct SearchBox {
    input: Entity<InputState>,
    _changed: Subscription,
}

impl Settings {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Search settings"))
                .clean_on_escape()
        });
        let changed = cx.subscribe(&input, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            search: Some(SearchBox {
                input,
                _changed: changed,
            }),
            ..Self::default()
        }
    }

    fn query(&self, cx: &App) -> Option<Query> {
        Query::parse(&self.search.as_ref()?.input.read(cx).value())
    }
}

impl Shell {
    /// The Settings rail's groups: General, then each game the launcher offers.
    fn settings_rail_groups(&self) -> Vec<RailGroup> {
        category::rail(&self.games.offered(), self.nav_mp())
    }

    /// Settings opening: a category of a game other than the one shown moves to the same category in the game
    /// shown, or to its first one.
    pub(crate) fn settings_follow_game(&mut self) {
        let rail = self.settings_rail_groups();
        self.settings.category = self.settings.category.for_game(self.games.active, &rail);
    }

    pub(crate) fn settings_page(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let rail = self.settings_rail_groups();
        if !rail
            .iter()
            .any(|g| g.categories.contains(&self.settings.category))
        {
            self.settings.category = self.settings.category.for_game(self.games.active, &rail);
        }
        let category = self.settings.category;
        let query = self.settings.query(cx);
        if (query.is_some() || category == Category::General(General::Storage))
            && self.settings.usage.is_none()
        {
            Settings::measure(self, cx);
        }
        if query.is_some() || matches!(category, Category::General(General::Account | General::Privacy)) {
            privacy::SocialSettings::load(self, cx);
        }
        let two = two_columns(self.layout.window_width / crate::ui::scale::current() - NAV_WIDTH);
        let (rail, content) = match &query {
            Some(query) => {
                let found = self.settings_search(query, &rail, cx);
                let counts: Vec<(Category, usize)> = found.iter().map(|(c, rows)| (*c, rows.len())).collect();
                (
                    self.settings_rail(category, &rail, Some(&counts), p, cx),
                    search_results(found, two, p),
                )
            }
            None => (
                self.settings_rail(category, &rail, None, p, cx),
                self.settings_category_page(category, two, p, cx),
            ),
        };
        let scroll = match &query {
            Some(_) => SharedString::from("settings-scroll-search"),
            None => SharedString::from(format!("settings-scroll-{}", category.key())),
        };
        h_flex()
            .size_full()
            .items_start()
            .child(rail)
            .child(
                div()
                    .id(scroll)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .w_full()
                            .px(px(CONTENT_PAD_X))
                            .pt(px(28.))
                            .pb(px(40.))
                            .gap(px(SECTION_GAP))
                            .child(content),
                    ),
            )
            .into_any_element()
    }

    /// The full-height panel on the left: the page's name, the search box and the categories under General and
    /// each game; while searching, only the categories with matches and their counts, under their groups.
    fn settings_rail(
        &self,
        current: Category,
        rail: &[RailGroup],
        counts: Option<&[(Category, usize)]>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let search = self.settings.search.as_ref().map(|s| s.input.clone());
        let nothing = counts.is_some_and(<[_]>::is_empty);
        let shown = match counts {
            Some(counts) => category::found_rail(rail, counts),
            None => rail.to_vec(),
        };
        let count = |c: Category| counts.and_then(|cs| cs.iter().find(|(x, _)| *x == c).map(|(_, n)| *n));
        v_flex()
            .id("settings-rail")
            .w(px(NAV_WIDTH))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scroll()
            .bg(p.chrome)
            .border_r_1()
            .border_color(p.border_variant)
            .px(px(14.))
            .pt(px(22.))
            .pb(px(16.))
            .gap(px(3.))
            .child(
                div()
                    .px(px(6.))
                    .pb(px(10.))
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Page::Settings.label()),
            )
            .children(search.as_ref().map(|input| {
                div().pb(px(12.)).child(
                    Input::new(input).cleanable(true).prefix(
                        Icon::new(IconName::Search)
                            .size(px(14.))
                            .text_color(p.text_placeholder),
                    ),
                )
            }))
            .child(
                v_flex()
                    .gap(px(3.))
                    .tab_group()
                    .children(shown.into_iter().enumerate().map(|(i, group)| {
                        v_flex()
                            .gap(px(3.))
                            .child(self.settings_rail_heading(group.game, i == 0, p))
                            .children(group.categories.into_iter().map(|category| {
                                self.settings_rail_item(category, count(category), current, p, cx)
                            }))
                    })),
            )
            .when(nothing, |rail| {
                rail.child(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .text_size(px(13.))
                        .text_color(p.text_muted)
                        .child(tr("No matches")),
                )
            })
            .into_any_element()
    }

    /// A group's heading in the rail: General, or a game's art and name, a little stronger for the game shown.
    fn settings_rail_heading(&self, game: Option<GameId>, first: bool, p: Palette) -> Div {
        let shown = game == Some(self.games.active);
        h_flex()
            .px(px(12.))
            .pt(px(if first { 2. } else { 16. }))
            .pb(px(4.))
            .gap(px(8.))
            .items_center()
            .children(game.map(|g| art(self.art_of(g), 16., p)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if shown { p.text_muted } else { p.text_placeholder })
                    .child(group_label(game).to_uppercase()),
            )
    }

    /// A category in the rail, with its count of matches while searching. Picking it clears the search.
    fn settings_rail_item(
        &self,
        category: Category,
        count: Option<usize>,
        current: Category,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let shell = cx.entity().downgrade();
        let search = self.settings.search.as_ref().map(|s| s.input.clone());
        let item = side_nav_item(
            SharedString::from(format!("settings-nav-{}", category.key())),
            category.icon(),
            category.label(),
            count.is_none() && category == current,
            move |window, cx| {
                if let Some(search) = &search {
                    search.update(cx, |s, cx| s.set_value("", window, cx));
                }
                shell
                    .update(cx, |s, cx| {
                        s.settings.category = category;
                        cx.notify();
                    })
                    .ok();
            },
            p,
        );
        match count {
            Some(n) => item.child(
                div()
                    .px(px(7.))
                    .rounded_full()
                    .bg(p.elevated)
                    .text_size(px(12.))
                    .text_color(p.text_muted)
                    .child(n.to_string()),
            ),
            None => item,
        }
    }

    fn settings_category_page(
        &mut self,
        category: Category,
        two: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cards = self
            .settings_groups(category, p, cx)
            .into_iter()
            .map(Group::card)
            .collect();
        v_flex()
            .w_full()
            .gap(px(SECTION_GAP))
            .child(page_title(
                Some(category.group()),
                category.label(),
                category.description(),
                p,
            ))
            .child(lay_out(cards, two))
            .into_any_element()
    }

    /// Every category in `rail` that has rows matching `query`, in rail order, with those rows. A row's group and
    /// category names count as part of it.
    fn settings_search(
        &mut self,
        query: &Query,
        rail: &[RailGroup],
        cx: &mut Context<Self>,
    ) -> Vec<(Category, Vec<Found>)> {
        let p = crate::ui::theme::palette(cx);
        rail.iter()
            .flat_map(|g| g.categories.iter().copied())
            .filter_map(|category| {
                let context = format!("{} {}", category.group(), category.label());
                let rows: Vec<Found> = self
                    .settings_groups(category, p, cx)
                    .into_iter()
                    .flat_map(|g| g.matching(query, &context))
                    .collect();
                (!rows.is_empty()).then_some((category, rows))
            })
            .collect()
    }

    fn settings_groups(&mut self, category: Category, p: Palette, cx: &mut Context<Self>) -> Vec<Group> {
        match category {
            Category::General(General::Account) => self.settings_account(p, cx),
            Category::General(General::Privacy) => self.settings_privacy(p, cx),
            Category::General(General::Notifications) => self.settings_notifications(cx),
            Category::General(General::Appearance) => self.settings_appearance(p, cx),
            Category::General(General::Storage) => self.settings_storage(p, cx),
            Category::General(General::Advanced) => self.settings_advanced(cx),
            Category::General(General::About) => self.settings_about(cx),
            Category::Game(GameId::F1_25, GameCategory::Game) => self.settings_game(p, cx),
            Category::Game(GameId::F1_25, GameCategory::Addons) => self.settings_addons(cx),
            Category::Game(GameId::F1_25, GameCategory::TimeTrial) => self.settings_time_trial(cx),
            Category::Game(GameId::F1_25, GameCategory::Multiplayer) => self.settings_multiplayer(cx),
            Category::Game(game, GameCategory::Game) => self.settings_side_game(game, cx),
            Category::Game(_, _) => Vec::new(),
        }
    }
}

/// Whether a content area this wide (unscaled) lays its section cards out in two columns.
fn two_columns(content_width: f32) -> bool {
    content_width >= TWO_COLUMNS_FROM
}

/// Which column each card goes in, by row count: each card joins the shorter column so far. `true` is the right.
fn columns(weights: &[usize]) -> Vec<bool> {
    let (mut left, mut right) = (0, 0);
    weights
        .iter()
        .map(|&w| {
            let right_side = right < left;
            if right_side {
                right += w;
            } else {
                left += w;
            }
            right_side
        })
        .collect()
}

/// The page's section cards: one full-width column, or two side by side on wide windows, where cards that
/// span both columns come first.
fn lay_out(cards: Vec<Card>, two: bool) -> Div {
    let column = || v_flex().flex_1().min_w_0().gap(px(SECTION_GAP));
    if !two || cards.iter().filter(|c| !c.full).count() < 2 {
        return column().w_full().children(cards.into_iter().map(|c| c.section));
    }
    let (full, halves): (Vec<Card>, Vec<Card>) = cards.into_iter().partition(|c| c.full);
    let sides = columns(&halves.iter().map(|c| c.weight).collect::<Vec<_>>());
    let (mut left, mut right) = (column(), column());
    for (card, right_side) in halves.into_iter().zip(sides) {
        if right_side {
            right = right.child(card.section);
        } else {
            left = left.child(card.section);
        }
    }
    column()
        .w_full()
        .children(full.into_iter().map(|c| c.section))
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap(px(SECTION_GAP))
                .child(left)
                .child(right),
        )
}

/// The page's heading: the group it is under (General or the game) above its name, then what it holds.
fn page_title(group: Option<&str>, title: &str, description: &str, p: Palette) -> Div {
    v_flex()
        .gap(px(6.))
        .children(group.map(|group| {
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text_placeholder)
                .child(group.to_uppercase())
        }))
        .child(
            div()
                .text_size(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_size(px(14.))
                .text_color(p.text_muted)
                .child(description.to_owned()),
        )
}

/// The search's answer: each matching category's rows in one card under its group and name.
fn search_results(found: Vec<(Category, Vec<Found>)>, two: bool, p: Palette) -> AnyElement {
    let total: usize = found.iter().map(|(_, rows)| rows.len()).sum();
    let description = if total == 0 {
        tr("No settings match. Try another word, or press Esc to go back.").to_owned()
    } else {
        trf!(
            "{settings}. Press Esc to go back.",
            settings = trn(total, "{count} setting matches", "{count} settings match")
        )
    };
    let cards = found
        .into_iter()
        .map(|(category, rows)| Card {
            weight: 1 + rows.iter().map(|f| f.weight).sum::<usize>(),
            full: rows.iter().any(|f| f.full),
            section: rows.into_iter().map(|f| f.row).fold(
                SettingsSection::new(category.full_label()).action(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .text_size(px(12.))
                        .text_color(p.text_placeholder)
                        .child(Icon::new(category.icon()).size(px(14.)))
                        .child(category.description()),
                ),
                SettingsSection::row,
            ),
        })
        .collect();
    v_flex()
        .w_full()
        .gap(px(SECTION_GAP))
        .child(page_title(None, tr("Search results"), &description, p))
        .child(lay_out(cards, two))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{AddonRecheck, addon_recheck_description, columns, two_columns};

    #[test]
    fn cards_join_the_shorter_column() {
        assert_eq!(columns(&[2, 2, 2, 2]), [false, true, false, true]);
        assert_eq!(columns(&[6, 2, 2, 2]), [false, true, true, true]);
        assert_eq!(columns(&[3, 5, 2]), [false, true, false]);
        assert!(columns(&[]).is_empty());
    }

    #[test]
    fn two_columns_only_on_wide_content() {
        assert!(!two_columns(1100.));
        assert!(two_columns(1340.));
    }

    #[test]
    fn addon_recheck_description_reports_idle_checking_and_done_states() {
        assert_eq!(
            addon_recheck_description(&AddonRecheck::Idle, 0),
            "Check the Addon Browser catalog for addon updates and clear any versions you skipped."
        );
        assert_eq!(
            addon_recheck_description(&AddonRecheck::Idle, 1),
            "1 addon update currently skipped. Rechecking clears skipped versions and checks the catalog for addon updates."
        );
        assert_eq!(
            addon_recheck_description(&AddonRecheck::Checking { cleared_skipped: 0 }, 0),
            "Rechecking addon updates…"
        );
        assert_eq!(
            addon_recheck_description(&AddonRecheck::Checking { cleared_skipped: 2 }, 0),
            "Cleared 2 skipped versions. Rechecking addon updates…"
        );
        assert_eq!(
            addon_recheck_description(
                &AddonRecheck::Done {
                    cleared_skipped: 1,
                    available: 1,
                    error: None,
                },
                0,
            ),
            "1 addon update available (1 skipped version cleared)."
        );
        assert_eq!(
            addon_recheck_description(
                &AddonRecheck::Done {
                    cleared_skipped: 0,
                    available: 2,
                    error: None,
                },
                0,
            ),
            "2 addon updates available."
        );
        assert_eq!(
            addon_recheck_description(
                &AddonRecheck::Done {
                    cleared_skipped: 1,
                    available: 0,
                    error: None,
                },
                0,
            ),
            "All addons up to date (1 skipped version cleared)."
        );
        assert_eq!(
            addon_recheck_description(
                &AddonRecheck::Done {
                    cleared_skipped: 0,
                    available: 0,
                    error: None,
                },
                0,
            ),
            "All addons up to date."
        );
        assert_eq!(
            addon_recheck_description(
                &AddonRecheck::Done {
                    cleared_skipped: 1,
                    available: 0,
                    error: Some("offline".to_owned()),
                },
                0,
            ),
            "Cleared 1 skipped version, but couldn't check the catalog: offline"
        );
    }
}
