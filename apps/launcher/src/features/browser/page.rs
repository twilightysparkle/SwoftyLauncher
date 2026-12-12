use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

use super::Browser;
use super::authors::View;
use crate::features::ads::Unit;
use crate::shell::Shell;
use crate::ui::scale::{Hit, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;

/// The share of the page's width the search takes.
const SEARCH_SHARE: f32 = 0.6;
const SEARCH_MIN: f32 = 560.;
const SEARCH_MAX: f32 = 900.;
/// The room the title and the count, and Creators, each keep beside a centred search.
const SEARCH_SIDE: f32 = 250.;
/// How far the top bar's sub-row reaches down over the top of the page.
const SUB_ROW_OVERLAP: f32 = 20.;
/// The gap between the sub-row and a search in the title row under it.
const SUB_ROW_GAP: f32 = 12.;

/// How wide the search is on a page `content` wide, and whether it fits centred in the title row; otherwise it takes
/// a row of its own under the title.
pub(super) fn search_fit(content: f32) -> (f32, bool) {
    let width = (content * SEARCH_SHARE).clamp(SEARCH_MIN, SEARCH_MAX);
    (width, content - width >= SEARCH_SIDE * 2.)
}

impl Shell {
    pub(crate) fn browser_page(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let rooms = self
            .account
            .session
            .as_ref()
            .filter(|s| s.coop)
            .map(|s| s.token.as_str());
        if self.browser.follow_rooms(rooms) || self.browser.stale() {
            Browser::fetch_catalog(self, cx);
        }
        if !self.coop_shown() {
            self.browser.facets.remove(&super::Facet::Coop);
        }
        let page = match self.browser.trail.view().clone() {
            View::Addon(id) if self.browser.find(&id).is_some() => Some(self.browser_detail(&id, p, cx)),
            View::Author(id) => Some(self.author_page(&id, p, cx)),
            View::Creators => Some(self.creators_page(p, cx)),
            _ => None,
        };
        let grid = page.is_none();
        let (band, back, content) = match page {
            Some(page) => (None, Some(self.back_bar(p, cx)), page),
            None => (
                self.ad_band(Unit::Discover, self.layout.content_width, p),
                None,
                self.browser_grid(p, cx),
            ),
        };
        let header = self.discover_header(grid, band.is_some(), p, cx);
        let filters = grid.then(|| self.filter_row(p, cx));
        v_flex()
            .size_full()
            .children(band.map(|band| div().pt(px(SUB_ROW_OVERLAP)).child(band)))
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(header)
                    .children(filters)
                    .children(back)
                    .child(content)
                    .when(self.browser.activity_open, |d| {
                        d.child(self.activity_panel(p, cx))
                    }),
            )
            .into_any_element()
    }

    /// The count line under the title: how many addons the filters show while any are on.
    fn discover_count(&self) -> String {
        let b = &self.browser;
        let shown = b.grid_cache.as_ref().and_then(|cache| {
            let filtering = !cache.query.is_empty() || !b.facets.is_empty() || b.tab.is_some() || b.hide_code;
            filtering.then_some(cache.shown.len())
        });
        b.subtitle(shown)
    }

    /// Discover's title row: the title and count on the left, the search centred and Creators on the right, clear of
    /// the sub-row above. On a narrow page the search and Creators take a row of their own under the title. Only All
    /// addons searches.
    fn discover_header(
        &mut self,
        grid: bool,
        banded: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let creators = Button::new("browser-creators")
            .map(|b| {
                if *self.browser.trail.view() == View::Creators {
                    b.outline()
                } else {
                    b.ghost()
                }
            })
            .tap_sm()
            .icon(IconName::Users)
            .label(tr("Creators"))
            .on_click(cx.listener(|this, _, _, cx| this.browse_creators(cx)));
        let count = self.discover_count();
        if !grid {
            return self.header(tr("Discover"), count, creators, p).into_any_element();
        }
        let search = self.discover_search(p, cx);
        let top = if banded { 6. } else { SUB_ROW_OVERLAP };
        let (width, beside) = search_fit(self.layout.content_width);
        if beside {
            return div()
                .flex_shrink_0()
                .pt(px(top + if banded { 0. } else { SUB_ROW_GAP }))
                .child(
                    self.header(tr("Discover"), count, creators, p)
                        .middle(Some(div().w(px(width)).child(search))),
                )
                .into_any_element();
        }
        v_flex()
            .flex_shrink_0()
            .pt(px(top))
            .child(self.header(tr("Discover"), count, div(), p))
            .child(
                h_flex()
                    .px(px(GUTTER))
                    .pb(px(4.))
                    .gap(px(16.))
                    .items_center()
                    .justify_between()
                    .child(div().flex_1().child(search))
                    .child(creators),
            )
            .into_any_element()
    }
}
