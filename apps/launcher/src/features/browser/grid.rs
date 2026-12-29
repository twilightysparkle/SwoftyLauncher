use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::catalog::search::Query;
use swofty_i18n::{tr, trf, trn};

use super::tiles::{landing_rows, section_head};
use super::*;
use crate::services::library::Type;
use crate::shell::Shell;
use crate::ui::kit::Btn;
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;
use crate::ui::{back_button, tile};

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

pub(super) type GridKey = (String, Sort, Tab, BTreeSet<Facet>, bool, u64);

pub(super) struct GridCache {
    pub(super) key: GridKey,
    pub(super) query: Arc<Query>,
    pub(super) scores: Vec<Option<u32>>,
    pub(super) shown: Arc<[usize]>,
    pub(super) types: Vec<Facet>,
    pub(super) categories: Vec<(Tab, usize)>,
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
        self.browser.grid_cache = Some(GridCache {
            key,
            query: query.clone(),
            scores,
            shown: shown.into(),
            types,
            categories,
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
        let key = (
            text.clone(),
            sort,
            self.browser.tab,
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
        let width = self.layout.content_width;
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
            self.empty_shelf(self.browser.tab, p, cx)
        } else if shown.is_empty() {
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

    pub(super) fn empty_shelf(&self, tab: Tab, p: Palette, cx: &mut Context<Self>) -> AnyElement {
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
                    .child(trf!("Nothing in {category} yet", category = tab_label(tab))),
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
        let header_rows = if landing {
            landing_rows(self.browser.shelves().len(), width) + 1
        } else {
            1
        };
        let layout = (indices.clone(), columns, landing, width.to_bits());
        if self.browser.grid_layout != layout {
            let offset = self.browser.grid_scroll.logical_scroll_top();
            // Give unvisited rows height so scrolling is not clamped to only the measured content.
            self.browser
                .grid_scroll
                .reset_with_uniform_height(rows + header_rows, px(281.));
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
                if row < header_rows {
                    return staggered(if landing {
                        if row + 1 == header_rows {
                            this.all_heading(count.clone(), width, p)
                                .pb(px(GAP))
                                .into_any_element()
                        } else {
                            this.landing_row(row, width, p, cx)
                        }
                    } else {
                        let section = this.browser.section.filter(|_| query.is_empty());
                        v_flex()
                            .children(section.map(|s| {
                                h_flex()
                                    .gap(px(14.))
                                    .child(
                                        back_button("browser-section-back")
                                            .on_click(cx.listener(|this, _, _, cx| this.shelve(None, cx))),
                                    )
                                    .child(section_head(s.title(), Some(count.clone()), p))
                            }))
                            .children(this.creators_found(&query, p, cx))
                            .into_any_element()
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
        section_head(tr("All addons"), Some(count), p)
            .w(px(width - 1.))
            .pb(px(GAP))
    }

    pub(super) fn scroll_area(&self, body: Stateful<Div>, cx: &Context<Self>) -> Div {
        self.browser
            .smooth
            .area("browser-scroll", body, &self.browser.scroll, cx)
    }
}
