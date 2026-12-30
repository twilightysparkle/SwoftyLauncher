//! Discover's left sidebar, beside the Browser and the Mod Packs page: the storefront, every addon, the categories
//! and the player's own. It drives the grid's category and filters and keeps nothing of its own.

use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::catalog::Subcategory;
use swofty_i18n::tr;

use super::authors::View;
use super::*;
use crate::features::addons::view_width;
use crate::shell::{Page, Shell};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

/// The narrowest the search is put in the tab bar at.
const SEARCH_MIN: f32 = 240.;
const SIDE_W: f32 = 264.;
/// The narrowest page that has room for the sidebar beside two cards.
const SIDE_FROM: f32 = 960.;
const OWN: [Want; 3] = [Want::Installed, Want::NotInstalled, Want::Starred];

/// Where a row of the sidebar goes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Go {
    Storefront,
    All,
    Category(Tab),
    /// A part of Cars, or all of it.
    Sub(Option<Subcategory>),
    Own(Want),
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Tally {
    pub(super) all: usize,
    pub(super) categories: Vec<(Tab, usize)>,
    pub(super) subcategories: Vec<(Subcategory, usize)>,
    pub(super) installed: usize,
    pub(super) not_installed: usize,
    pub(super) starred: usize,
}

pub(super) fn tally(
    addons: &[Addon],
    shelves: Vec<Tab>,
    installed: impl Fn(&Addon) -> bool,
    starred: impl Fn(&Addon) -> bool,
) -> Tally {
    let have = addons.iter().filter(|a| installed(a)).count();
    Tally {
        all: addons.len(),
        categories: shelves
            .into_iter()
            .map(|tab| {
                let n = addons
                    .iter()
                    .filter(|a| tab.is_none_or(|t| a.category() == t))
                    .count();
                (tab, n)
            })
            .collect(),
        subcategories: super::filters::sub_counts(addons),
        installed: have,
        not_installed: addons.len() - have,
        starred: addons.iter().filter(|a| starred(a)).count(),
    }
}

impl Shell {
    pub(crate) fn discover_side_shown(&self) -> bool {
        self.browser.typed() && self.layout.content_width >= SIDE_FROM
    }

    /// The width left for Discover's cards, less the sidebar while it shows.
    pub(crate) fn discover_width(&self) -> f32 {
        let side = if self.discover_side_shown() { SIDE_W } else { 0. };
        self.layout.content_width - side
    }

    /// Whether Discover's Browser shows its addons, not an addon's page or a creator's.
    pub(super) fn discover_grid(&self) -> bool {
        match self.browser.trail.view() {
            View::Creators | View::Author(_) => false,
            View::Addon(id) => !self.browser.has(id),
            _ => true,
        }
    }

    /// Whether the search sits in the tab bar: beside the sidebar, where it fits left of the centred tabs.
    pub(crate) fn discover_search_room(&self) -> bool {
        let beside = match self.navigation.page {
            Page::Modpacks => true,
            Page::Browser => self.discover_grid(),
            _ => false,
        };
        let Some(tabs) = self.sub_nav(self.layout.window_width) else {
            return false;
        };
        let tabs: f32 = tabs
            .links
            .iter()
            .map(|l| view_width(&l.label, l.count) + 4.)
            .sum();
        beside && self.discover_side_shown() && (self.layout.content_width - tabs - 40.) / 2. >= SEARCH_MIN
    }

    pub(crate) fn discover_side(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let b = &self.browser;
        let tally = tally(
            &b.addons,
            b.shelves(),
            |a| self.installed_version(&a.id).is_some(),
            |a| b.stars.has(&a.id),
        );
        let here = self.navigation.page == Page::Browser;
        let own = |w: Want| b.facets.contains(&Facet::State(w));
        let searching = !super::finder::search_query(&b.finder.text(cx)).is_empty();
        let storefront = here && b.on_landing(searching);
        let all = here && !storefront && b.tab.is_none() && b.section.is_none() && !OWN.into_iter().any(own);

        let mut rows: Vec<AnyElement> = vec![
            side_row(
                Go::Storefront,
                Icon::new(IconName::Store).size(px(18.)).into_any_element(),
                tr("Storefront"),
                None,
                storefront,
                p,
                cx,
            ),
            side_row(
                Go::All,
                Icon::new(IconName::LayoutGrid).size(px(18.)).into_any_element(),
                tr("All addons"),
                Some(tally.all),
                all,
                p,
                cx,
            ),
            side_heading(tr("Categories"), p),
        ];
        for (tab, n) in tally.categories {
            // Cars with subcategories is shown open: the selection is then on the row under it.
            let open = here && b.tab == tab && tab == CARS && !tally.subcategories.is_empty();
            rows.push(side_row(
                Go::Category(tab),
                shelf_glyph(tab, 18., shelf_tint(tab, p)),
                tab_label(tab),
                Some(n),
                here && b.tab == tab && !open,
                p,
                cx,
            ));
            if open {
                rows.push(sub_side_row(None, tr("All"), n, b.sub.is_none(), p, cx));
                for &(sub, n) in &tally.subcategories {
                    rows.push(sub_side_row(
                        Some(sub),
                        sub_label(sub),
                        n,
                        b.sub == Some(sub),
                        p,
                        cx,
                    ));
                }
            }
        }
        rows.push(side_heading(tr("Yours"), p));
        for (want, icon, label, n) in [
            (
                Want::Installed,
                IconName::CircleCheck,
                tr("Installed"),
                tally.installed,
            ),
            (
                Want::NotInstalled,
                IconName::CircleDashed,
                tr("Not installed"),
                tally.not_installed,
            ),
            (Want::Starred, IconName::Star, tr("Starred"), tally.starred),
        ] {
            rows.push(side_row(
                Go::Own(want),
                Icon::new(icon).size(px(18.)).into_any_element(),
                label,
                Some(n),
                here && own(want),
                p,
                cx,
            ));
        }
        v_flex()
            .id("discover-side")
            .w(px(SIDE_W))
            .h_full()
            .flex_shrink_0()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(p.border)
            .px(px(12.))
            .pt(px(14.))
            .pb(px(24.))
            .children(rows)
            .into_any_element()
    }

    /// Cars' subcategories in a line under its heading, where the page is too narrow for the sidebar.
    pub(super) fn sub_row(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let b = &self.browser;
        if self.discover_side_shown() || b.tab != CARS {
            return None;
        }
        let parts = sub_counts(&b.addons);
        if parts.is_empty() {
            return None;
        }
        let cars = b.addons.iter().filter(|a| Some(a.category()) == CARS).count();
        let rows = std::iter::once((None, tr("All"), cars))
            .chain(parts.into_iter().map(|(s, n)| (Some(s), sub_label(s), n)));
        Some(
            h_flex()
                .flex_wrap()
                .gap_x(px(16.))
                .gap_y(px(4.))
                .pb(px(10.))
                .justify_center()
                .children(rows.map(|(sub, label, n)| {
                    side_shell(Go::Sub(sub), label, false, p, cx)
                        .px(px(4.))
                        .gap(px(6.))
                        .text_size(font_px(14.))
                        .when(b.sub == sub, |d| d.text_color(p.text).underline())
                        .child(label)
                        .child(side_count(n, p))
                })),
        )
    }

    fn discover_go(&mut self, go: Go, cx: &mut Context<Self>) {
        let here = self.navigation.page == Page::Browser;
        if !here {
            self.open_page(Page::Browser, cx);
        }
        self.browser.trail = Default::default();
        click_filters(&mut self.browser.facets, go, here);
        match go {
            // "Hide addons that run code" is the player's to turn off, so it stays.
            Go::Storefront | Go::All => {
                self.browser.search_sort = None;
                self.browser.clear_search(cx);
                self.shelve(None, cx);
                self.browser.landing = go == Go::Storefront;
            }
            Go::Category(tab) => {
                self.browser.clear_search(cx);
                self.shelve(tab, cx);
                self.browser.sub = None;
            }
            // Narrows what is listed, so the search stays.
            Go::Sub(sub) => self.shelve_sub(sub, cx),
            Go::Own(_) => {}
        }
        self.browser.smooth.cancel();
        self.browser.scroll.set_offset(Point::default());
        self.browser.grid_scroll.scroll_to(ListOffset::default());
        cx.notify();
    }
}

/// What a click in the sidebar does to the filters. Storefront and All addons drop them; one of the player's
/// own replaces the others, and turns itself off only when clicked on the Browser, where it shows as on.
fn click_filters(facets: &mut BTreeSet<Facet>, go: Go, here: bool) {
    match go {
        Go::Storefront | Go::All => facets.clear(),
        Go::Category(_) | Go::Sub(_) => {}
        Go::Own(want) => {
            let on = facets.contains(&Facet::State(want));
            for w in OWN {
                facets.remove(&Facet::State(w));
            }
            if !(on && here) {
                facets.insert(Facet::State(want));
            }
        }
    }
}

fn side_heading(text: &'static str, p: Palette) -> AnyElement {
    div()
        .flex_shrink_0()
        .px(px(12.))
        .pt(px(18.))
        .pb(px(8.))
        .text_size(font_px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.text_placeholder)
        .child(text)
        .into_any_element()
}

/// What every row of the sidebar shares: reachable with Tab, pressed with Enter or Space, and selected the same way.
fn side_shell(go: Go, label: &'static str, on: bool, p: Palette, cx: &mut Context<Shell>) -> Stateful<Div> {
    h_flex()
        .id(SharedString::from(format!("discover-side-{go:?}")))
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .flex_shrink_0()
        .items_center()
        .rounded(px(8.))
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(p.accent_hover))
        .cursor_pointer()
        // A mouse click leaves the keyboard where it was, for / and Escape.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .font_weight(FontWeight::MEDIUM)
        .text_color(if on { p.text } else { p.text_muted })
        .map(|d| {
            if on {
                d.bg(p.selected)
            } else {
                d.hover(move |s| s.bg(p.surface).text_color(p.text))
            }
        })
        .on_click(cx.listener(move |this, _, _, cx| this.discover_go(go, cx)))
}

fn side_count(n: usize, p: Palette) -> Div {
    div()
        .flex_shrink_0()
        .font_weight(FontWeight::NORMAL)
        .text_color(p.text_placeholder)
        .child(n.to_string())
}

fn side_row(
    go: Go,
    icon: AnyElement,
    label: &'static str,
    count: Option<usize>,
    on: bool,
    p: Palette,
    cx: &mut Context<Shell>,
) -> AnyElement {
    side_shell(go, label, on, p, cx)
        .h(px(40.))
        .px(px(10.))
        .gap(px(12.))
        .text_size(font_px(14.))
        .child(icon)
        .child(div().flex_1().min_w_0().truncate().child(label))
        .when_some(count, |d, n| d.child(side_count(n, p)))
        .into_any_element()
}

/// A subcategory's row under its category: no icon, its name in line with the category's.
fn sub_side_row(
    sub: Option<Subcategory>,
    label: &'static str,
    count: usize,
    on: bool,
    p: Palette,
    cx: &mut Context<Shell>,
) -> AnyElement {
    side_shell(Go::Sub(sub), label, on, p, cx)
        .min_h(px(32.))
        .py(px(4.))
        .pl(px(40.))
        .pr(px(10.))
        .gap(px(12.))
        .text_size(font_px(13.5))
        .child(div().flex_1().min_w_0().child(label))
        .child(side_count(count, p))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::super::filters::shelf_passes;
    use super::{Addon, BTreeSet, CARS, Facet, Go, Group, Subcategory, Tally, Want, click_filters, tally};

    fn addon(id: &str, category: &str) -> Addon {
        serde_json::from_value(serde_json::json!({ "id": id, "name": id, "category": category })).unwrap()
    }

    #[test]
    fn the_sidebar_counts_the_whole_catalog() {
        let addons = [
            addon("a", "tracks"),
            addon("b", "tracks"),
            addon("c", "cars"),
            addon("d", ""),
        ];
        let tracks = Some(Some(swofty_core::manifest::Category::Tracks));
        let other = Some(None);
        let got = tally(&addons, vec![tracks, other], |a| a.id == "a", |a| a.id != "d");
        assert_eq!(
            got,
            Tally {
                all: 4,
                categories: vec![(tracks, 2), (other, 1)],
                subcategories: Vec::new(),
                installed: 1,
                not_installed: 3,
                starred: 3,
            }
        );
    }

    #[test]
    fn subcategories_are_counted_once_per_addon_and_empty_ones_left_out() {
        let car = |id: &str, parts: &[&str]| -> Addon {
            serde_json::from_value(serde_json::json!({
                "id": id, "name": id, "category": "cars", "subcategories": parts,
            }))
            .unwrap()
        };
        let addons = [
            car("a", &["my-team", "liveries"]),
            car("b", &["liveries", "liveries", "wheels"]),
            car("c", &[]),
            addon("d", "cars"),
            addon("e", "tracks"),
        ];
        let got = tally(&addons, Vec::new(), |_| false, |_| false);
        assert_eq!(
            got.subcategories,
            [(Subcategory::Liveries, 2), (Subcategory::MyTeam, 1)]
        );
        assert!(
            tally(&addons[3..], Vec::new(), |_| false, |_| false)
                .subcategories
                .is_empty()
        );
    }

    #[test]
    fn the_chosen_subcategory_filters_and_counts_leave_it_out() {
        let car = |parts: &[&str]| -> Addon {
            serde_json::from_value(serde_json::json!({
                "id": "a", "name": "a", "category": "cars", "subcategories": parts,
            }))
            .unwrap()
        };
        let livery = car(&["liveries"]);
        let sub = Some(Subcategory::TeamPacks);
        assert!(!shelf_passes(&livery, CARS, sub, None));
        assert!(shelf_passes(&livery, CARS, Some(Subcategory::Liveries), None));
        assert!(shelf_passes(&livery, CARS, None, None));
        assert!(!shelf_passes(&car(&[]), CARS, sub, None));
        assert!(shelf_passes(&livery, CARS, sub, Some(Group::Subcategory)));
        assert!(shelf_passes(&livery, CARS, sub, Some(Group::Category)));
        assert!(!shelf_passes(&livery, CARS, sub, Some(Group::Type)));
    }

    #[test]
    fn one_of_yours_stays_on_when_clicked_from_mod_packs() {
        let installed = Facet::State(Want::Installed);
        let on = |facets: &BTreeSet<Facet>| facets.contains(&installed);
        let mut facets = BTreeSet::new();
        click_filters(&mut facets, Go::Own(Want::Installed), false);
        assert!(on(&facets));
        click_filters(&mut facets, Go::Own(Want::Installed), false);
        assert!(on(&facets));
        click_filters(&mut facets, Go::Own(Want::Installed), true);
        assert!(facets.is_empty());
        click_filters(&mut facets, Go::Own(Want::Starred), true);
        click_filters(&mut facets, Go::Own(Want::Installed), true);
        assert_eq!(facets.len(), 1);
        click_filters(&mut facets, Go::Storefront, true);
        assert!(facets.is_empty());
    }
}
