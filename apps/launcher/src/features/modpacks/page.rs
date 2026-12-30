use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::modpacks::{Modpack, Standing};
use swofty_core::manifest::Category;
use swofty_core::profile::folders::Key;
use swofty_core::updates::release::current_version;
use swofty_i18n::{tr, trf, trn};

use crate::shell::{Page, Shell};
use crate::ui::ProgressBar;
use crate::ui::badge;
use crate::ui::format;
use crate::ui::kit::{Btn, DisplayText, Look};
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;

/// The narrowest list a mod pack's panel sits in three columns in; a narrower one stacks them.
const COLUMNS_FROM: f32 = 1000.;
const GAP: f32 = 16.;
const ART: f32 = 88.;
const PANEL_PAD: f32 = 20.;
const PANEL_GAP: f32 = 30.;
/// The widths of the head, the features and the addons, against each other.
const SHARES: [f32; 3] = [1.05, 1., 1.5];
const CELL_MIN: f32 = 186.;
const CELL_GAP: f32 = 4.;
const CELL_ICON: f32 = 32.;
const CELL_PAD: f32 = 8.;
/// A panel lists this many addons before it folds the rest under "and N more".
const LISTED: usize = 18;

/// A pack's addons with its seasons first, each group in the pack's own order.
fn seasons_first(ids: &[String], season: impl Fn(&str) -> bool) -> Vec<&String> {
    let mut ids: Vec<&String> = ids.iter().collect();
    ids.sort_by_key(|id| !season(id));
    ids
}

/// How many of a pack's `total` addons a panel lists while its list is folded.
fn listed(total: usize, open: bool) -> usize {
    if open || total <= LISTED {
        total
    } else {
        LISTED - 1
    }
}

/// What a mod pack's card says in numbers.
pub(crate) struct PackFigures {
    pub(crate) have: usize,
    pub(crate) pending: usize,
    /// The bytes of the addons not installed.
    pub(crate) download: u64,
}

impl Shell {
    pub(crate) fn pack_figures(&self, m: &Modpack, installed: &BTreeSet<String>) -> PackFigures {
        let launcher = current_version();
        let size_of = |id: &str| {
            self.browser
                .find(id)
                .and_then(|a| a.offered(&launcher))
                .map(|v| v.size)
        };
        PackFigures {
            have: m.addons.iter().filter(|a| installed.contains(*a)).count(),
            pending: m.addons.iter().filter(|a| self.browser.pending(a)).count(),
            download: m.missing(installed).iter().filter_map(|id| size_of(id)).sum(),
        }
    }

    pub(crate) fn modpacks_page(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        self.debug_install_modpack(cx);
        let fetching = self.modpacks.fetching;
        let actions = Btn::new("modpacks-refresh", tr("Refresh"), p)
            .icon(IconName::RefreshCw)
            .disabled(fetching)
            .on_click(cx.listener(|this, _, _, cx| this.fetch_modpacks(cx)));
        let installed = self.installed_ids();
        let side = self.discover_side_shown().then(|| self.discover_side(p, cx));
        let width = self.discover_width();
        let list = self.modpacks.list.clone();
        let rows: Vec<AnyElement> = list
            .iter()
            .enumerate()
            .map(|(i, m)| self.modpack_panel(i, m, &installed, width - 1., p, cx))
            .collect();
        if let Some(id) = self.modpacks.reveal.take()
            && let Some(at) = list.iter().position(|m| m.id == id)
        {
            self.modpacks.scroll.scroll_to_top_of_item(at);
        }
        let body = v_flex()
            .id("modpacks-body")
            .px(px(GUTTER))
            .pb(px(24.))
            .gap(px(GAP));
        let empty = rows.is_empty().then(|| {
            let text = match (&self.modpacks.error, fetching) {
                (_, true) => tr("Loading mod packs…").to_owned(),
                (Some(e), false) => trf!("Couldn't load the mod packs: {error}", error = e),
                (None, false) => tr("No mod packs yet").to_owned(),
            };
            div()
                .py(px(40.))
                .text_center()
                .text_size(font_px(14.))
                .text_color(p.text_muted)
                .child(text)
        });
        let heading = h_flex()
            .flex_shrink_0()
            .px(px(GUTTER))
            .pt(px(18.))
            .pb(px(14.))
            .gap(px(16.))
            .items_center()
            .child(div().flex_1())
            .child(div().flex_shrink_0().display_bold(34.).child(tr("Mod Packs")))
            .child(h_flex().flex_1().justify_end().child(actions));
        h_flex()
            .size_full()
            .items_stretch()
            .children(side)
            .child(
                v_flex().flex_1().min_w_0().h_full().child(heading).child(
                    // The panels are the scrolled element's own children, which scrolling to one needs.
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(
                            body.size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.modpacks.scroll)
                                .children(empty)
                                .children(rows),
                        )
                        .child(self.modpacks.smooth.overlay(&self.modpacks.scroll, cx)),
                ),
            )
            .into_any_element()
    }

    /// A mod pack across the page: what it is and its install button, what it does and what is in it.
    fn modpack_panel(
        &self,
        index: usize,
        m: &Modpack,
        installed: &BTreeSet<String>,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let standing = m.standing(&self.library.folders, installed);
        let total = m.addons.len();
        let PackFigures {
            have,
            pending,
            download,
            ..
        } = self.pack_figures(m, installed);
        let mut facts = vec![trn(total, "{count} addon", "{count} addons")];
        if download > 0 {
            facts.push(trf!("{size} to download", size = format::size(download)));
        }
        let updated = swofty_core::catalog::epoch(&m.updated_at)
            .map(|when| trf!("Updated {when}", when = format::ago_since(when as f64)));
        let button = self.modpack_button(m, &standing, pending, p, cx);
        let progress = (pending > 0).then(|| {
            ProgressBar::new(have as f32 / total.max(1) as f32)
                .height(3.)
                .animated(SharedString::from(format!("modpack-progress-{}", m.id)))
        });
        let wide = width >= COLUMNS_FROM;
        let inner = width - 2. * PANEL_PAD;
        let shares: f32 = SHARES.iter().sum();
        let room = inner - 2. * PANEL_GAP;
        let [head_w, features_w, addons_w] = if wide {
            SHARES.map(|share| (room * share / shares).floor())
        } else {
            [inner; 3]
        };
        let head = v_flex()
            .w(px(head_w))
            .flex_shrink_0()
            .gap(px(14.))
            .child(self.modpack_head(m, have, total, facts.join(", "), updated, p))
            .when(!m.summary.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(font_px(14.))
                        .line_height(line_px(21.))
                        .text_color(p.text_muted)
                        .child(m.summary.clone()),
                )
            })
            .when(wide, |d| d.child(div().flex_1()))
            .child(
                v_flex()
                    .items_start()
                    .gap(px(8.))
                    .children(progress.map(|bar| div().w_full().child(bar)))
                    .child(button),
            );
        let features = self
            .modpack_features(m, p)
            .map(|list| list.w(px(features_w)).flex_shrink_0());
        // Stacked, the icons line up with the text above: each cell's padding hangs outside the column.
        let addons = if wide {
            self.modpack_addons(m, installed, addons_w, p, cx)
        } else {
            self.modpack_addons(m, installed, addons_w + 2. * CELL_PAD, p, cx)
                .mx(px(-CELL_PAD))
        };
        div()
            .id(SharedString::from(format!("modpack-{}", m.id)))
            .flex_shrink_0()
            .w(px(width))
            .p(px(PANEL_PAD))
            .rounded(px(12.))
            .bg(p.surface)
            .flex()
            .map(|d| {
                if wide {
                    d.flex_row().items_stretch().gap(px(PANEL_GAP))
                } else {
                    d.flex_col().gap(px(18.))
                }
            })
            .child(head)
            .children(features)
            .child(addons)
            .enter_nth(format!("modpack-enter-{}", m.id), index, Enter::RISE)
    }

    fn modpack_head(
        &self,
        m: &Modpack,
        have: usize,
        total: usize,
        facts: String,
        updated: Option<String>,
        p: Palette,
    ) -> Div {
        let art = match self.pack_icon(m.icon.as_deref()) {
            Some(image) => div()
                .size(px(ART))
                .flex_shrink_0()
                .rounded(px(14.))
                .overflow_hidden()
                .child(img(crate::ui::icon_image::icon(image, ART)).size_full()),
            None => badge(IconName::Layers, ART, p),
        };
        let status = match have {
            0 => None,
            n if n == total => Some((tr("Installed").to_owned(), p.success, IconName::CircleCheck)),
            n => Some((
                trf!("{have} of {total} installed", have = n, total = total),
                p.accent,
                IconName::Download,
            )),
        };
        let small = |text: String| {
            div()
                .text_size(font_px(13.))
                .text_color(p.text_placeholder)
                .child(text)
        };
        h_flex().gap(px(16.)).items_center().child(art).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(div().display_bold(36.).line_clamp(2).child(m.name.clone()))
                .children(m.author_name().map(|name| small(trf!("by {name}", name = name))))
                .child(small(facts))
                .children(updated.map(small))
                .when_some(status, |d, (text, color, icon)| {
                    d.child(
                        h_flex()
                            .gap(px(4.))
                            .text_size(font_px(12.))
                            .text_color(color)
                            .child(Icon::new(icon).size(px(12.)))
                            .child(text),
                    )
                }),
        )
    }

    fn modpack_features(&self, m: &Modpack, p: Palette) -> Option<Div> {
        let features = m.features();
        if features.is_empty() {
            return None;
        }
        Some(v_flex().gap(px(5.)).children(features.into_iter().map(|f| {
            h_flex()
                .items_start()
                .gap(px(8.))
                .child(
                    div().pt(px(2.)).child(
                        Icon::new(IconName::Check)
                            .size(px(14.))
                            .text_color(p.tab_discover),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(font_px(14.))
                        .line_height(line_px(20.))
                        .child(f.to_owned()),
                )
        })))
    }

    /// The pack's addons as a grid of icons and names, `width` wide.
    fn modpack_addons(
        &self,
        m: &Modpack,
        installed: &BTreeSet<String>,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let total = m.addons.len();
        let open = self.modpacks.expanded.contains(&m.id);
        let shown = listed(total, open);
        let columns = (((width + CELL_GAP) / (CELL_MIN + CELL_GAP)).floor() as usize).max(1);
        let cell_w = ((width - CELL_GAP * (columns - 1) as f32) / columns as f32).floor() - 1.;
        let toggle = (total > LISTED).then(|| {
            let target = m.id.clone();
            div()
                .id(SharedString::from(format!("modpack-more-{}", m.id)))
                .w(px(cell_w))
                .h(px(42.))
                .px(px(CELL_PAD))
                .flex()
                .items_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(move |s| s.bg(p.hover))
                .text_size(font_px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.accent)
                .child(if open {
                    tr("Hide list").to_owned()
                } else {
                    trf!("and {count} more", count = total - shown)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.modpacks.expanded.remove(&target) {
                        this.modpacks.expanded.insert(target.clone());
                    }
                    cx.notify();
                }))
        });
        let ordered = seasons_first(&m.addons, |id| {
            self.browser
                .find(id)
                .is_some_and(|a| a.category() == Some(Category::Seasons))
        });
        let cells: Vec<Stateful<Div>> = ordered
            .into_iter()
            .take(shown)
            .map(|id| self.modpack_addon_cell(&m.id, id, installed, cell_w, p, cx))
            .collect();
        h_flex()
            .w(px(width))
            .flex_shrink_0()
            .flex_wrap()
            .content_start()
            .items_start()
            .gap(px(CELL_GAP))
            .children(cells)
            .children(toggle)
    }

    fn modpack_addon_cell(
        &self,
        pack: &str,
        id: &str,
        installed: &BTreeSet<String>,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let catalog = self.browser.find(id);
        let name = self.modpack_addon_name(id);
        let have = installed.contains(id);
        let busy = !have && self.browser.pending(id);
        let failed = !have && !busy && self.browser.failure(id).is_some();
        let mark = match (have, busy, failed) {
            (true, _, _) => Some((IconName::CircleCheck, p.success)),
            (_, true, _) => Some((IconName::LoaderCircle, p.accent)),
            (_, _, true) => Some((IconName::CircleAlert, p.error)),
            _ => None,
        };
        let size = catalog
            .and_then(|a| a.offered(&current_version()))
            .map(|v| format::size(v.size));
        let tip = match (have, self.browser.failure(id), size) {
            (true, ..) => trf!("{name} · installed", name = name.clone()),
            (false, Some(e), _) if failed => format!("{name} · {e}"),
            (false, _, Some(size)) => format!("{name} · {size}"),
            _ => name.clone(),
        };
        let listed = catalog.is_some();
        let target = id.to_owned();
        h_flex()
            .id(SharedString::from(format!("modpack-addon-{pack}-{id}")))
            .w(px(width))
            .h(px(42.))
            .px(px(CELL_PAD))
            .gap(px(10.))
            .items_center()
            .rounded(px(8.))
            .text_size(font_px(13.5))
            .font_weight(FontWeight::MEDIUM)
            .child(
                self.catalog_icon_of(id, CELL_ICON, p)
                    .unwrap_or_else(|| badge(IconName::Puzzle, CELL_ICON, p)),
            )
            .child(div().flex_1().min_w_0().truncate().child(name))
            .children(mark.map(|(icon, color)| Icon::new(icon).size(px(14.)).text_color(color)))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .when(listed, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.browse_from_packs(&target, cx)))
            })
    }

    fn modpack_addon_name(&self, id: &str) -> String {
        self.browser
            .find(id)
            .map(|a| a.name.clone())
            .or_else(|| {
                self.library
                    .addons
                    .iter()
                    .find(|a| a.manifest.id == id)
                    .map(|a| a.manifest.name.clone())
            })
            .unwrap_or_else(|| id.to_owned())
    }

    pub(crate) fn modpack_button(
        &self,
        m: &Modpack,
        standing: &Standing,
        pending: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Btn {
        let target = m.id.clone();
        let ready = !self.browser.addons.is_empty() && !self.data_move_locked();
        let install = |label: String| {
            let target = target.clone();
            Btn::new(SharedString::from(format!("modpack-install-{}", m.id)), label, p)
                .look(Look::Calm)
                .icon(IconName::Download)
                .disabled(!ready)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.install_modpack(&target, cx)
                }))
        };
        if pending > 0 {
            return Btn::new(
                SharedString::from(format!("modpack-busy-{}", m.id)),
                trn(pending, "Downloading {count} addon", "Downloading {count} addons"),
                p,
            )
            .icon(IconName::LoaderCircle)
            .disabled(true);
        }
        match standing {
            Standing::NotInstalled => install(tr("Install").to_owned()),
            Standing::Changed => install(tr("Update").to_owned()),
            Standing::Missing(left) => install(trn(
                left.len(),
                "Install {count} missing",
                "Install {count} missing",
            )),
            Standing::Installed => {
                let key = Key::Pack(m.id.clone());
                Btn::new(
                    SharedString::from(format!("modpack-open-{}", m.id)),
                    tr("Open in Library"),
                    p,
                )
                .icon(IconName::FolderOpen)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    if this.library.folders.is_collapsed(&key) {
                        this.toggle_folder(&key, window, cx);
                    }
                    this.open_page(Page::Addons, cx);
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LISTED, listed, seasons_first};

    #[test]
    fn a_long_pack_folds_the_addons_past_the_first_ones() {
        assert_eq!(listed(3, false), 3);
        assert_eq!(listed(LISTED, false), LISTED);
        assert_eq!(listed(35, false), 17);
        assert_eq!(listed(35, true), 35);
    }

    #[test]
    fn a_packs_seasons_come_first_and_the_rest_keep_their_order() {
        let ids = [
            "2008".to_owned(),
            "2008-real".to_owned(),
            "2009".to_owned(),
            "career".to_owned(),
        ];
        assert_eq!(
            seasons_first(&ids, |id| id.len() == 4),
            ["2008", "2009", "2008-real", "career"]
        );
    }
}
