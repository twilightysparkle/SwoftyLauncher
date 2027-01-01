use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::catalog::search::Query;
use swofty_core::game::GameId;
use swofty_i18n::{tr, trf, trn};

use super::featured::Strip;
use super::tiles::{section_head, shelf_rows};
use super::*;
use crate::services::library::Type;
use crate::shell::Shell;
use crate::ui::kit::Btn;
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;
use crate::ui::{back_button, tile};
use swofty_core::catalog::Subcategory;

fn heading_note(text: String, p: Palette) -> AnyElement {
    div()
        .text_size(font_px(14.))
        .text_color(p.text_placeholder)
        .child(text)
        .into_any_element()
}

/// All addons under Discover's header: `bar` over `body`, which runs to the page's right edge.
fn discover_body(bar: Div, body: impl IntoElement) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .pl(px(GUTTER))
        .pt(px(4.))
        .pb(px(20.))
        .child(bar.pr(px(GUTTER)))
        .child(body)
        .into_any_element()
}

/// A row of the grid's list above its cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Head {
    Featured,
    CategoryHeading,
    /// The category tiles, where the page is too narrow for the sidebar.
    Tiles(usize),
    Strip(Strip),
    /// The addons Supporter+ members can test.
    Beta,
    /// The landing's All addons heading.
    All,
    /// The heading of a list that isn't the landing.
    Title,
}

/// The landing's rows above its cards, `tiles` being the rows of category tiles.
pub(super) fn landing_heads(featured: bool, tiles: Option<usize>, shelves: &[Tab], beta: bool) -> Vec<Head> {
    let mut heads = Vec::new();
    if featured {
        heads.push(Head::Featured);
    }
    if let Some(rows) = tiles {
        heads.push(Head::CategoryHeading);
        heads.extend((0..rows).map(Head::Tiles));
    }
    for strip in Strip::ALL {
        heads.push(Head::Strip(strip));
        if beta && strip == Strip::Trending {
            heads.push(Head::Beta);
        }
    }
    heads.extend(Strip::categories(shelves).map(Head::Strip));
    heads.push(Head::All);
    heads
}

/// What the grid lists, as the player chose it. A refreshed catalog and an install change neither.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Content {
    game: GameId,
    text: String,
    sort: Sort,
    tab: Tab,
    sub: Option<Subcategory>,
    facets: BTreeSet<Facet>,
    hide_code: bool,
    landing: bool,
    section: Option<Strip>,
}

/// Whether the grid starts at its top again: it lists something other than the last time it was drawn. Coming
/// back to what it listed keeps the place.
fn starts_over(last: Option<&Content>, now: &Content) -> bool {
    last.is_some_and(|last| last != now)
}

pub(super) type GridKey = (
    String,
    Sort,
    (Tab, Option<Subcategory>),
    BTreeSet<Facet>,
    bool,
    u64,
);

pub(super) struct GridCache {
    pub(super) key: GridKey,
    pub(super) query: Arc<Query>,
    pub(super) scores: Vec<Option<u32>>,
    pub(super) shown: Arc<[usize]>,
    pub(super) types: Vec<Facet>,
    pub(super) categories: Vec<(Tab, usize)>,
    pub(super) subcategories: Vec<(Subcategory, usize)>,
}

impl Shell {
    fn rebuild_grid_cache(&mut self, key: GridKey, query: &Arc<Query>, sort: Sort) {
        let scores: Vec<_> = self.browser.addons.iter().map(|a| query.score(a)).collect();
        let names: Vec<_> = self
            .browser
            .addons
            .iter()
            .map(|a| a.name.to_lowercase())
            .collect();
        let mut shown: Vec<usize> = self
            .browser
            .addons
            .iter()
            .enumerate()
            .filter(|(i, a)| self.catalog_passes(a, scores[*i].is_some(), None))
            .map(|(i, _)| i)
            .collect();
        shown.sort_by(|&ai, &bi| {
            let a = &self.browser.addons[ai];
            let b = &self.browser.addons[bi];
            let first = match sort {
                Sort::Match => scores[bi]
                    .cmp(&scores[ai])
                    .then_with(|| self.browser.stars_of(b).cmp(&self.browser.stars_of(a))),
                Sort::Stars => self.browser.stars_of(b).cmp(&self.browser.stars_of(a)),
                Sort::Downloads => b.downloads.cmp(&a.downloads),
                Sort::Trending => b.downloads_30d.cmp(&a.downloads_30d),
                Sort::Updated => b.updated_at.cmp(&a.updated_at),
                Sort::Newest => b.created_at.cmp(&a.created_at),
                Sort::Name => std::cmp::Ordering::Equal,
            };
            first.then_with(|| names[ai].cmp(&names[bi]))
        });
        let types = Type::ALL
            .into_iter()
            .map(Facet::Type)
            .filter(|f| {
                self.browser.facets.contains(f)
                    || self.browser.addons.iter().any(|a| self.catalog_facet(a, f))
            })
            .collect();
        let categories = [None]
            .into_iter()
            .chain(self.browser.shelves())
            .map(|tab| {
                let n = self
                    .browser
                    .addons
                    .iter()
                    .zip(&scores)
                    .filter(|(a, score)| {
                        self.catalog_passes(a, score.is_some(), Some(Group::Category))
                            && tab.is_none_or(|t| a.category() == t)
                    })
                    .count();
                (tab, n)
            })
            .collect();
        let subcategories = sub_counts(&self.browser.addons)
            .into_iter()
            .map(|(sub, _)| {
                let n = self
                    .browser
                    .addons
                    .iter()
                    .zip(&scores)
                    .filter(|(a, score)| {
                        self.catalog_passes(a, score.is_some(), Some(Group::Subcategory))
                            && a.subcategories().contains(&sub)
                    })
                    .count();
                (sub, n)
            })
            .collect();
        self.browser.grid_cache = Some(GridCache {
            key,
            query: query.clone(),
            scores,
            shown: shown.into(),
            types,
            categories,
            subcategories,
        });
        self.browser.facet_counts.borrow_mut().clear();
    }

    pub(super) fn browser_grid(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let text = self.browser.finder.text(cx).trim().to_owned();
        if text.is_empty() {
            self.browser.search_sort = None;
        }
        let query = self
            .browser
            .grid_cache
            .as_ref()
            .filter(|cache| cache.key.0 == text)
            .map_or_else(
                || Arc::new(super::finder::search_query(&text)),
                |cache| cache.query.clone(),
            );
        let sort = self.sort_now(&query);
        let content = Content {
            game: self.browser.game,
            text: text.clone(),
            sort,
            tab: self.browser.tab,
            sub: self.browser.sub,
            facets: self.browser.facets.clone(),
            hide_code: self.browser.hide_code,
            landing: self.browser.on_landing(!query.is_empty()),
            section: self.browser.section,
        };
        if starts_over(self.browser.content.as_ref(), &content) {
            self.browser.smooth.cancel();
            self.browser.scroll.set_offset(Point::default());
            self.browser.grid_scroll.scroll_to(ListOffset::default());
        }
        self.browser.content = Some(content);
        let key = (
            text.clone(),
            sort,
            (self.browser.tab, self.browser.sub),
            self.browser.facets.clone(),
            self.browser.hide_code,
            self.browser.catalog_revision,
        );
        let stale = self
            .browser
            .grid_cache
            .as_ref()
            .is_none_or(|cache| cache.key != key);
        if stale {
            let replay = self.browser.grid_cache.as_ref().is_none_or(|cache| {
                let (old, new) = (&cache.key, &key);
                (&old.0, old.1, old.2, &old.3, old.4) != (&new.0, new.1, new.2, &new.3, new.4)
            });
            if replay {
                self.browser.grid_epoch += 1;
                self.browser.grid_changed = Some(std::time::Instant::now());
            }
            self.rebuild_grid_cache(key, &query, sort);
        }
        let cache = self.browser.grid_cache.as_ref().unwrap();
        let shown = cache.shown.clone();
        let filtering = !query.is_empty()
            || !self.browser.facets.is_empty()
            || self.browser.tab.is_some()
            || self.browser.hide_code;
        let count = if filtering {
            trn(shown.len(), "{count} result", "{count} results")
        } else {
            trn(shown.len(), "{count} addon", "{count} addons")
        };
        let width = self.discover_width();
        let landing = !self.browser.addons.is_empty() && self.browser.on_landing(!query.is_empty());
        if landing {
            let body = self.virtual_cards(shown, query, width, true, count, p, cx);
            return discover_body(div(), body);
        }
        let found = shown
            .is_empty()
            .then(|| self.creators_found(&query, p, cx))
            .flatten();
        let bare = query.is_empty() && self.browser.facets.is_empty() && !self.browser.hide_code;
        let body = if shown.is_empty() && found.is_some() {
            self.scroll_area(
                v_flex()
                    .id("browser-cards")
                    .pb(px(24.))
                    .gap(px(GAP))
                    .children(found)
                    .child(
                        div()
                            .text_size(font_px(13.))
                            .text_color(p.text_placeholder)
                            .child(tr("No addons match this search and these filters.")),
                    ),
                cx,
            )
            .into_any_element()
        } else if shown.is_empty() && bare && !self.browser.addons.is_empty() && self.browser.tab.is_some() {
            self.empty_shelf(self.browser.tab, self.browser.sub, p, cx)
        } else if shown.is_empty() && !self.beta_here(!query.is_empty()) {
            self.grid_empty(p, cx)
        } else {
            self.virtual_cards(shown, query, width, false, count, p, cx)
        };
        discover_body(div(), body)
    }

    /// How many of Discover's addons are installed, while Has updates is the only filter and none has one.
    fn all_up_to_date(&self) -> Option<usize> {
        let b = &self.browser;
        if b.feed.trouble.is_some() {
            return None;
        }
        let only = b.facets.iter().eq([&Facet::State(Want::Update)]);
        let searched = b.grid_cache.as_ref().is_some_and(|c| !c.query.is_empty());
        if !only || searched || b.addons.iter().any(|a| self.catalog_update(&a.id).is_some()) {
            return None;
        }
        let installed = b
            .addons
            .iter()
            .filter(|a| self.installed_version(&a.id).is_some())
            .count();
        (installed > 0).then_some(installed)
    }

    fn grid_empty(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let game = self.browser.game.info().name;
        if let Some(n) = self.all_up_to_date() {
            let checked = match self.browser.feed.fetched_at {
                _ if self.browser.feed.fetching => tr("Checking the registry for addons…").to_owned(),
                Some(at) => trf!("Checked {when}.", when = since_time(at)),
                None => String::new(),
            };
            let actions = h_flex()
                .gap(px(8.))
                .child(
                    Btn::new("browser-current-all", tr("Back to all addons"), p)
                        .icon(IconName::LayoutGrid)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.clear_filters(cx);
                            this.shelve(None, cx);
                        })),
                )
                .child(
                    Btn::new("browser-current-check", tr("Check again"), p)
                        .icon(IconName::RefreshCw)
                        .disabled(self.browser.feed.fetching)
                        .on_click(cx.listener(|this, _, _, cx| Browser::fetch_catalog(this, cx))),
                );
            let title = trn(
                n,
                "Your {count} addon from Discover is up to date",
                "All {count} addons from Discover are up to date",
            );
            return self.empty(IconName::CircleCheck, title, checked, actions, p);
        }
        let reached = self.browser.feed.live && self.browser.feed.trouble.is_none();
        let (title, body, action) = if self.browser.addons.is_empty() && reached && !self.browser.typed() {
            (
                trf!("No {game} addons yet", game = game),
                trf!(
                    "Nobody has published an addon for {game} yet. Addons for {game} that creators publish show here, and you can still install one from a file in the Library.",
                    game = game
                ),
                Btn::new("browser-empty-retry", tr("Check again"), p)
                    .icon(IconName::RefreshCw)
                    .disabled(self.browser.feed.fetching)
                    .on_click(cx.listener(|this, _, _, cx| Browser::fetch_catalog(this, cx))),
            )
        } else if self.browser.addons.is_empty() {
            (
                tr("No addons to show yet").to_owned(),
                if self.browser.feed.fetching {
                    tr("Checking the registry for addons…").to_owned()
                } else {
                    tr("The registry couldn't be reached. Retry to check again.").to_owned()
                },
                Btn::new("browser-empty-retry", tr("Retry"), p)
                    .icon(IconName::RefreshCw)
                    .disabled(self.browser.feed.fetching)
                    .on_click(cx.listener(|this, _, _, cx| Browser::fetch_catalog(this, cx))),
            )
        } else {
            (
                tr("No addons match").to_owned(),
                tr(
                    "Nothing matches this search and these filters. Check the spelling, or try author: or category:.",
                )
                .to_owned(),
                Btn::new("browser-empty-clear", tr("Clear search and filters"), p)
                    .icon(IconName::X)
                    .on_click(cx.listener(|this, _, _, cx| this.clear_filters(cx))),
            )
        };
        self.empty(IconName::PackageSearch, title, body, action, p)
    }

    /// A page of filters on the left and `bar`, `ad` and `body` beside them, as the Levels page lays out.
    pub(crate) fn browser_columns(
        &self,
        filters: Div,
        bar: Div,
        ad: Option<AnyElement>,
        body: impl IntoElement,
    ) -> AnyElement {
        h_flex()
            .flex_1()
            .min_h_0()
            .items_start()
            .pl(px(GUTTER))
            .pb(px(20.))
            .gap(px(20.))
            .child(filters)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(bar.pr(px(GUTTER)))
                    .children(ad.map(|ad| div().pr(px(GUTTER)).pb(px(14.)).child(ad)))
                    .child(body),
            )
            .into_any_element()
    }

    pub(super) fn empty_shelf(
        &self,
        tab: Tab,
        sub: Option<Subcategory>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = sub.map_or_else(|| tab_label(tab), sub_label);
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .pb(px(48.))
            .child(tile(44., p).child(shelf_glyph(tab, 22., p.text_muted)))
            .child(
                div()
                    .pt(px(8.))
                    .text_size(font_px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(trf!("Nothing in {category} yet", category = name)),
            )
            .child(
                div()
                    .max_w(px(400.))
                    .text_center()
                    .text_size(font_px(13.))
                    .line_height(line_px(19.))
                    .text_color(p.text_muted)
                    .child(tr("Addons published in this category show here.")),
            )
            .child(
                h_flex().pt(px(8.)).gap(px(8.)).child(
                    Btn::new("browser-shelf-empty-all", tr("All addons"), p)
                        .icon(IconName::LayoutGrid)
                        .on_click(cx.listener(|this, _, _, cx| this.shelve(None, cx))),
                ),
            )
            .into_any_element()
    }

    pub(super) fn card_rows(
        &self,
        addons: &[&Addon],
        query: &Query,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let columns = ((width + GAP) / (CARD_W + GAP)).floor().max(1.) as usize;
        let card_w = ((width - GAP * (columns - 1) as f32) / columns as f32).floor() - 1.;
        addons
            .chunks(columns)
            .map(|chunk| {
                h_flex()
                    .flex_shrink_0()
                    .items_stretch()
                    .gap(px(GAP))
                    .children(chunk.iter().map(|a| self.browser_card(a, query, card_w, p, cx)))
                    .into_any_element()
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn virtual_cards(
        &mut self,
        indices: Arc<[usize]>,
        query: Arc<Query>,
        width: f32,
        landing: bool,
        count: String,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let columns = ((width + GAP) / (CARD_W + GAP)).floor().max(1.) as usize;
        let card_w = ((width - GAP * (columns - 1) as f32) / columns as f32).floor() - 1.;
        let rows = indices.len().div_ceil(columns);
        let beta = self.beta_here(!query.is_empty());
        let heads: Arc<[Head]> = if landing {
            let shelves = self.browser.shelves();
            let tiles = (!self.discover_side_shown()).then(|| shelf_rows(shelves.len(), width));
            landing_heads(!self.featured_cards().is_empty(), tiles, &shelves, beta).into()
        } else if beta && !self.browser.typed() {
            Arc::from([Head::Title, Head::Beta])
        } else {
            Arc::from([Head::Title])
        };
        let header_rows = heads.len();
        let layout = (indices.clone(), columns, heads.clone(), width.to_bits());
        if self.browser.grid_layout != layout {
            let offset = self.browser.grid_scroll.logical_scroll_top();
            // Rows not drawn yet count with this height, so it is close to that of a real one: the end of the list
            // moves by the difference when they are drawn.
            self.browser
                .grid_scroll
                .reset_with_uniform_height(rows + header_rows, px(ROW_H));
            self.browser.grid_scroll.scroll_to(offset);
            self.browser.grid_layout = layout;
        }
        let content = list(
            self.browser.grid_scroll.clone(),
            cx.processor(move |this, row: usize, _, cx| {
                let epoch = this.browser.grid_epoch;
                let fresh = this.browser.grid_fresh();
                let staggered = move |el: AnyElement| -> AnyElement {
                    if fresh {
                        div()
                            .child(el)
                            .enter_nth(format!("browser-grid-row-{epoch}-{row}"), row, Enter::RISE)
                    } else {
                        el
                    }
                };
                if let Some(&head) = heads.get(row) {
                    return staggered(match head {
                        Head::Featured => this.featured_section(width, p, cx),
                        Head::CategoryHeading => {
                            section_head(tr("Browse by category"), None, None).into_any_element()
                        }
                        Head::Tiles(row) => this.tile_row(row, width, p, cx),
                        Head::Strip(strip) => this.landing_strip(strip, width, p, cx),
                        Head::Beta => this.beta_row(width, p, cx),
                        Head::All => this.all_heading(count.clone(), width, p).into_any_element(),
                        Head::Title => this.discover_heading(&query, count.clone(), width, p, cx),
                    });
                }
                let start = (row - header_rows) * columns;
                let end = (start + columns).min(indices.len());
                staggered(
                    h_flex()
                        .pb(px(GAP))
                        .items_stretch()
                        .gap(px(GAP))
                        .children(indices[start..end].iter().filter_map(|&index| {
                            this.browser
                                .addons
                                .get(index)
                                .map(|a| this.browser_card(a, &query, card_w, p, cx))
                        }))
                        .into_any_element(),
                )
            }),
        )
        .size_full();
        self.browser
            .smooth
            .wrap(content, &self.browser.grid_scroll, cx)
            .into_any_element()
    }

    fn all_heading(&self, count: String, width: f32, p: Palette) -> Div {
        section_head(tr("All addons"), None, Some(heading_note(count, p))).w(px(width - 1.))
    }

    /// The heading over a list: the landing row it came from, the player's own it is filtered to or its category,
    /// then the creators a search found.
    fn discover_heading(
        &self,
        query: &Query,
        count: String,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let b = &self.browser;
        let section = b.section.filter(|_| query.is_empty());
        let own = b.facets.iter().find_map(|f| match f {
            Facet::State(w @ (Want::Installed | Want::NotInstalled | Want::Starred)) => Some(w.label()),
            _ => None,
        });
        let title = match (section, own, b.tab) {
            (Some(s), _, _) => s.title(),
            (None, Some(own), _) => own,
            (None, None, Some(tab)) => tab_label(Some(tab)),
            (None, None, None) => tr("All addons"),
        };
        let title = match b.sub.filter(|_| section.is_none() && own.is_none()) {
            Some(sub) => SharedString::from(format!("{title} · {}", sub_label(sub))),
            None => SharedString::from(title),
        };
        let back = section.map(|_| {
            back_button("browser-section-back")
                .on_click(cx.listener(|this, _, _, cx| this.shelve(None, cx)))
                .into_any_element()
        });
        // With the search in the tab bar nothing else says how many it found.
        let title = match query.is_empty() {
            true => Some(title),
            false => self
                .discover_search_room()
                .then(|| SharedString::from(tr("Search results"))),
        };
        let head = title.map(|title| section_head(title, back, Some(heading_note(count, p))));
        v_flex()
            .w(px(width - 1.))
            .children(head)
            .children(self.sub_row(p, cx))
            .children(self.creators_found(query, p, cx))
            .into_any_element()
    }

    pub(super) fn scroll_area(&self, body: Stateful<Div>, cx: &Context<Self>) -> Div {
        self.browser
            .smooth
            .area("browser-scroll", body, &self.browser.scroll, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{BTreeSet, Content, GameId, Head, Sort, Strip, landing_heads, starts_over};

    #[test]
    fn the_beta_row_comes_right_after_trending() {
        let heads = landing_heads(false, None, &[], true);
        assert_eq!(
            heads[..3],
            [Head::Strip(Strip::Trending), Head::Beta, Head::Strip(Strip::New)]
        );
        assert!(!landing_heads(false, None, &[], false).contains(&Head::Beta));
    }

    #[test]
    fn the_grid_starts_over_only_when_it_lists_something_else() {
        let storefront = Content {
            game: GameId::F1_25,
            text: String::new(),
            sort: Sort::Stars,
            tab: None,
            sub: None,
            facets: BTreeSet::new(),
            hide_code: false,
            landing: true,
            section: None,
        };
        let searched = Content {
            text: "monza".to_owned(),
            landing: false,
            ..storefront.clone()
        };
        let sorted = Content {
            sort: Sort::Updated,
            ..searched.clone()
        };
        assert!(!starts_over(None, &storefront));
        assert!(!starts_over(Some(&storefront), &storefront.clone()));
        assert!(starts_over(Some(&storefront), &searched));
        assert!(starts_over(Some(&searched), &sorted));
        assert!(starts_over(Some(&sorted), &storefront));
    }
}
