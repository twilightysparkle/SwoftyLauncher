use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::Browser;
use super::authors::View;
use crate::features::ads::Unit;
use crate::shell::Shell;
use crate::ui::scale::px;
use crate::ui::theme::Palette;
use crate::ui::tokens::space::{GAP, GUTTER};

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
        let controls = grid.then(|| self.discover_controls(p, cx));
        v_flex()
            .size_full()
            .children(band)
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .children(controls)
                    .children(back)
                    .child(content)
                    .when(self.browser.activity_open, |d| {
                        d.child(self.activity_panel(p, cx))
                    }),
            )
            .into_any_element()
    }

    /// The count line of the section bar: how many addons the filters show while any are on.
    pub(super) fn discover_count(&self) -> String {
        let b = &self.browser;
        let shown = b.grid_cache.as_ref().and_then(|cache| {
            let filtering = !cache.query.is_empty() || !b.facets.is_empty() || b.tab.is_some() || b.hide_code;
            filtering.then_some(cache.shown.len())
        });
        b.subtitle(shown)
    }

    /// The search and the filters under it, fixed above the addons.
    fn discover_controls(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let search = self.discover_search(p, cx);
        let hints = self.search_hints(p, cx);
        let filters = self.filter_row(p, cx);
        v_flex()
            .flex_shrink_0()
            .px(px(GUTTER))
            .pt(px(GAP))
            .gap(px(16.))
            .child(div().relative().w_full().child(search).children(hints))
            .child(h_flex().child(filters))
            .into_any_element()
    }
}
