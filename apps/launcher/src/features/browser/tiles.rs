use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_i18n::{tr, trn};

use super::featured::Strip;
use super::*;
use crate::shell::Shell;
use crate::ui::kit::DisplayText;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

const TILE_MIN: f32 = 200.;
const TILE_H: f32 = 136.;
const TILE_FACES: usize = 4;
const FACE: f32 = 40.;

fn shelf_columns(width: f32) -> usize {
    [5, 2]
        .into_iter()
        .find(|&n| n as f32 * TILE_MIN + (n - 1) as f32 * GAP <= width)
        .unwrap_or(1)
}

fn tile_faces(width: f32) -> usize {
    let room = width - 36. - 52.;
    ((room / (FACE + 4.)).floor().max(1.) as usize).min(TILE_FACES)
}

/// The rows above the All addons heading on Discover's landing: the category heading and tiles, then the sideways
/// rows.
pub(super) fn landing_rows(shelves: usize, width: f32) -> usize {
    shelf_rows(shelves, width) + 1 + Strip::ALL.len()
}

fn shelf_rows(shelves: usize, width: f32) -> usize {
    shelves.div_ceil(shelf_columns(width))
}

fn shelved(addons: &[Addon], tab: Tab, stars: impl Fn(&Addon) -> u64) -> Vec<&Addon> {
    let mut found: Vec<&Addon> = addons
        .iter()
        .filter(|a| tab.is_none_or(|t| a.category() == t))
        .collect();
    found.sort_by(|a, b| {
        stars(b)
            .cmp(&stars(a))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    found
}

impl Shell {
    pub(super) fn landing_row(
        &mut self,
        row: usize,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shelves = self.browser.shelves();
        if let Some(&strip) = row
            .checked_sub(shelf_rows(shelves.len(), width) + 1)
            .and_then(|i| Strip::ALL.get(i))
        {
            return self.landing_strip(strip, width, p, cx);
        }
        if row == 0 {
            return section_head(tr("Browse by category"), None, p).into_any_element();
        }
        let columns = shelf_columns(width);
        let tile_w = ((width - GAP * (columns - 1) as f32) / columns as f32).floor() - 1.;
        h_flex()
            .pb(px(GAP))
            .gap(px(GAP))
            .children(
                shelves
                    .into_iter()
                    .skip((row - 1) * columns)
                    .take(columns)
                    .map(|tab| self.shelf_tile(tab, tile_w, p, cx)),
            )
            .into_any_element()
    }

    fn has_icon(&self, a: &Addon) -> bool {
        a.icon
            .as_ref()
            .is_some_and(|u| self.browser.icons.contains_key(u))
    }

    fn faces(&self, addons: &[&Addon], n: usize, p: Palette) -> Div {
        let mut picked: Vec<&Addon> = addons.to_vec();
        picked.sort_by_key(|a| !self.has_icon(a));
        let rest = addons.len().saturating_sub(n);
        h_flex()
            .relative()
            .flex_shrink_0()
            .gap(px(4.))
            .items_center()
            .children(picked.into_iter().take(n).map(|a| self.catalog_icon(a, FACE, p)))
            .when(rest > 0, |d| {
                d.child(
                    div()
                        .ml(px(4.))
                        .h(px(26.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .bg(p.chrome.opacity(0.7))
                        .text_size(font_px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(format!("+{rest}")),
                )
            })
    }

    fn shelf_tile(&self, tab: Tab, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let addons = shelved(&self.browser.addons, tab, |a| self.browser.stars_of(a));
        let n = addons.len();
        let empty = n == 0;
        let tint = shelf_tint(tab, p);
        let fill = |amount: f32| {
            if empty {
                p.surface
            } else {
                p.surface.blend(tint.opacity(amount))
            }
        };
        let (base, lifted) = (fill(0.24), fill(0.38));
        let glyph = if empty {
            p.text_placeholder.opacity(0.2)
        } else {
            tint.opacity(0.38)
        };
        v_flex()
            .id(SharedString::from(format!("browser-shelf-{}", tab_label(tab))))
            .relative()
            .w(px(width))
            .h(px(TILE_H))
            .flex_none()
            .justify_between()
            .px(px(18.))
            .py(px(16.))
            .rounded(px(12.))
            .overflow_hidden()
            .bg(base)
            .cursor_pointer()
            .hover(move |s| s.bg(lifted))
            .child(
                div()
                    .absolute()
                    .right(px(-14.))
                    .bottom(px(-18.))
                    .child(shelf_glyph(tab, 112., glyph)),
            )
            .child(
                v_flex()
                    .relative()
                    .gap(px(2.))
                    .child(
                        div()
                            .display(30.)
                            .text_color(if empty { p.text_muted } else { p.text })
                            .truncate()
                            .child(tab_label(tab)),
                    )
                    .child(
                        div()
                            .text_size(font_px(14.))
                            .text_color(if empty {
                                p.text_placeholder
                            } else {
                                tint.blend(p.text.opacity(0.65))
                            })
                            .truncate()
                            .child(if empty {
                                tr("No addons yet").to_owned()
                            } else {
                                trn(n, "{count} addon", "{count} addons")
                            }),
                    ),
            )
            .when(!empty, |d| d.child(self.faces(&addons, tile_faces(width), p)))
            .on_click(cx.listener(move |this, _, _, cx| this.shelve(tab, cx)))
            .into_any_element()
    }
}

/// The heading of a box on a page: a display title and, at its end, a link or a note.
pub(in crate::features::browser) fn box_head(title: impl Into<SharedString>, end: Option<AnyElement>) -> Div {
    h_flex()
        .gap(px(12.))
        .items_center()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .display_bold(28.)
                .child(title.into()),
        )
        .children(end)
}

/// A landing section's heading: a display title, a small note beside it and the paging arrows at its end.
pub(super) fn section_head(title: &'static str, note: Option<String>, p: Palette) -> Div {
    h_flex()
        .min_h(px(80.))
        .pt(px(22.))
        .pb(px(14.))
        .flex_shrink_0()
        .gap(px(12.))
        .items_center()
        .child(div().display_bold(34.).child(title))
        .children(note.map(|n| {
            div()
                .text_size(font_px(14.))
                .text_color(p.text_placeholder)
                .child(n)
        }))
}
