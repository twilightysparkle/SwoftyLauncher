//! The Settings page: a search box and the categories on the left, the launcher's own under General and then each
//! game's under its name, and the chosen category's sections on the right, or every row the search matches under
//! its group and category. Storage shows where Swofty keeps its files: the data folder's size by part, the room
//! left on its drive and on the drive F1 25 needs, and clearing old game session logs.

mod account;
mod category;
mod form;
mod group;
mod notifications;
mod privacy;
mod sections;
mod side_game;
mod usage;

use crate::ui::scale::px;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use swofty_core::data::space::Usage;
use swofty_core::game::GameId;
use swofty_i18n::{tr, trf, trn};

use crate::shell::{Page, Shell};
use crate::ui::kit::muted;
use crate::ui::kit::{find, tab};
use crate::ui::motion::{Enter, Motion};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::{GAP, GUTTER};
use category::{GameCategory, RailGroup, group_label};
use form::SettingsSection;
use group::{Card, Found, Group, Query};

pub use category::{Category, General};
pub use usage::{GameCopy, KeptCopies, clear_logs_at_start, low_space_warning};

const SECTION_GAP: f32 = 20.;
// Reserve enough room for the label beside long controls at the active UI scale.
const MIN_COLUMN: f32 = 460.;
const THREE_COLUMNS_FROM: f32 = 3. * MIN_COLUMN + 2. * SECTION_GAP;
const TWO_COLUMNS_FROM: f32 = 2. * MIN_COLUMN + SECTION_GAP;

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
    /// The copies kept of addons the player replaced or uninstalled.
    pub kept: KeptCopies,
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
        self.settings.kept.count_again();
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
        let tabs = settings_tabs(&rail, self.games.active);
        let shown = tabs
            .iter()
            .find(|t| t.categories.contains(&category))
            .map_or(std::slice::from_ref(&category), |t| t.categories.as_slice());
        if query.is_some() || shown.contains(&Category::General(General::Storage)) {
            if self.settings.usage.is_none() {
                Settings::measure(self, cx);
            }
            self.count_kept(cx);
        }
        if query.is_some() || matches!(category, Category::General(General::Account | General::Privacy)) {
            privacy::SocialSettings::load(self, cx);
        }
        let columns = column_count(self.layout.content_width - 2. * GUTTER);
        let content = match &query {
            Some(query) => {
                let found = self.settings_search(query, &rail, cx);
                search_results(found, columns, p)
            }
            None => {
                let mut cards = Vec::new();
                for &c in shown {
                    cards.extend(self.settings_groups(c, p, cx).into_iter().map(Group::card));
                }
                lay_out(cards, columns, &category.key()).into_any_element()
            }
        };
        let scroll = match &query {
            Some(_) => SharedString::from("settings-scroll-search"),
            None => SharedString::from(format!("settings-scroll-{}", category.key())),
        };
        let search = self.settings.search.as_ref().map(|s| s.input.clone());
        let searching = query.is_some();
        let strip = h_flex()
            .flex_shrink_0()
            .h(px(44.))
            .gap(px(24.))
            .items_center()
            .border_b_1()
            .border_color(p.border_variant)
            .children(tabs.iter().map(|t| {
                let first = t.categories[0];
                let active = !searching && t.categories.contains(&category);
                let shell = cx.entity().downgrade();
                let search = search.clone();
                tab(
                    SharedString::from(format!("settings-tab-{}", first.key())),
                    t.label.clone(),
                    None,
                    active,
                    p.text,
                    p,
                )
                .on_click(move |_, window, cx| {
                    if let Some(search) = &search {
                        search.update(cx, |s, cx| s.set_value("", window, cx));
                    }
                    shell
                        .update(cx, |s, cx| {
                            s.settings.category = first;
                            cx.notify();
                        })
                        .ok();
                })
            }))
            .child(div().flex_1())
            .children(search.map(|input| {
                div().w(px(280.)).mb(px(2.)).child(find(
                    Input::new(&input).appearance(false).cleanable(true),
                    false,
                    p,
                ))
            }));
        v_flex()
            .size_full()
            .px(px(GUTTER))
            .pt(px(GAP))
            .gap(px(GAP))
            .child(strip)
            .child(
                div()
                    .id(scroll)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(v_flex().w_full().pb(px(GAP)).child(content)),
            )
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

struct SettingsTab {
    label: String,
    categories: Vec<Category>,
}

fn settings_tabs(rail: &[RailGroup], active: GameId) -> Vec<SettingsTab> {
    let general: Vec<Category> = rail
        .iter()
        .filter(|g| g.game.is_none())
        .flat_map(|g| g.categories.iter().copied())
        .collect();
    let account = |c: &Category| matches!(c, Category::General(General::Account | General::Privacy));
    let game = |g: &RailGroup| SettingsTab {
        label: group_label(g.game).to_owned(),
        categories: g.categories.clone(),
    };
    let mut games: Vec<&RailGroup> = rail.iter().filter(|g| g.game.is_some()).collect();
    games.sort_by_key(|g| g.game != Some(active));
    let (first, rest) = match games.split_first() {
        Some((first, rest)) if first.game == Some(active) => (Some(game(first)), rest.to_vec()),
        _ => (None, games),
    };
    let mut tabs: Vec<SettingsTab> = first.into_iter().collect();
    tabs.push(SettingsTab {
        label: tr("Launcher").to_owned(),
        categories: general.iter().copied().filter(|c| !account(c)).collect(),
    });
    tabs.push(SettingsTab {
        label: tr("Account").to_owned(),
        categories: general.iter().copied().filter(account).collect(),
    });
    tabs.extend(rest.into_iter().map(game));
    tabs.retain(|t| !t.categories.is_empty());
    tabs
}

fn column_count(content_width: f32) -> usize {
    if content_width >= THREE_COLUMNS_FROM {
        3
    } else if content_width >= TWO_COLUMNS_FROM {
        2
    } else {
        1
    }
}

fn columns(weights: &[usize], count: usize) -> Vec<usize> {
    let mut heights = vec![0; count.max(1)];
    weights
        .iter()
        .map(|&w| {
            let at = heights
                .iter()
                .enumerate()
                .min_by_key(|&(_, h)| *h)
                .map_or(0, |(i, _)| i);
            heights[at] += w;
            at
        })
        .collect()
}

fn lay_out(cards: Vec<Card>, count: usize, key: &str) -> Div {
    let stage = |at: usize, section: SettingsSection| {
        div().w_full().child(section).enter_nth(
            SharedString::from(format!("settings-card-{key}-{at}")),
            at,
            Enter::RISE,
        )
    };
    let column = || v_flex().flex_1().min_w_0().gap(px(SECTION_GAP));
    if count < 2 {
        return column()
            .w_full()
            .children(cards.into_iter().enumerate().map(|(i, c)| stage(i, c.section)));
    }
    let (full, halves): (Vec<Card>, Vec<Card>) = cards.into_iter().partition(|c| c.full);
    let sides = columns(&halves.iter().map(|c| c.weight).collect::<Vec<_>>(), count);
    let mut cols: Vec<Div> = (0..count).map(|_| column()).collect();
    let fulls = full.len();
    for (at, (card, side)) in halves.into_iter().zip(sides).enumerate() {
        cols[side] = std::mem::replace(&mut cols[side], div()).child(stage(fulls + at, card.section));
    }
    column()
        .w_full()
        .children(full.into_iter().enumerate().map(|(i, c)| stage(i, c.section)))
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap(px(SECTION_GAP))
                .children(cols),
        )
}

fn search_results(found: Vec<(Category, Vec<Found>)>, count: usize, p: Palette) -> AnyElement {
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
            full: false,
            section: rows
                .into_iter()
                .map(|f| f.row)
                .fold(SettingsSection::new(category.full_label()), SettingsSection::row),
        })
        .collect();
    v_flex()
        .w_full()
        .gap(px(SECTION_GAP))
        .child(muted(description, p))
        .child(lay_out(cards, count, "search"))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{AddonRecheck, addon_recheck_description, column_count, columns};

    #[test]
    fn cards_join_the_shorter_column() {
        assert_eq!(columns(&[2, 2, 2, 2], 2), [0, 1, 0, 1]);
        assert_eq!(columns(&[6, 2, 2, 2], 2), [0, 1, 1, 1]);
        assert_eq!(columns(&[3, 5, 2], 3), [0, 1, 2]);
        assert!(columns(&[], 3).is_empty());
    }

    #[test]
    fn more_columns_on_wider_content() {
        assert_eq!(column_count(600.), 1);
        assert_eq!(column_count(1000.), 2);
        assert_eq!(column_count(900.), 1);
        assert_eq!(column_count(1320.), 2);
        assert_eq!(column_count(1440.), 3);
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
