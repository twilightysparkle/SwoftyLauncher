use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::modpacks::{Modpack, Standing};
use swofty_core::profile::folders::Key;
use swofty_core::updates::release::current_version;
use swofty_i18n::{tr, trf, trn};

use crate::shell::{Page, Shell};
use crate::ui::ProgressBar;
use crate::ui::badge;
use crate::ui::format;
use crate::ui::kit::{Btn, DisplayText, Look, muted};
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::{Palette, ScrollArea};
use crate::ui::tokens::space::GUTTER;

const CARD_MIN: f32 = 340.;
const GAP: f32 = 16.;
const ART: f32 = 64.;
const STRIP: f32 = 26.;
const STRIP_GAP: f32 = 5.;

impl Shell {
    pub(crate) fn modpacks_page(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        self.debug_install_modpack(cx);
        let fetching = self.modpacks.fetching;
        let actions = Btn::new("modpacks-refresh", tr("Refresh"), p)
            .icon(IconName::RefreshCw)
            .disabled(fetching)
            .on_click(cx.listener(|this, _, _, cx| this.fetch_modpacks(cx)));
        let subtitle =
            tr("Addons that go together, installed in one go into their own Library folder").to_owned();
        let installed = self.installed_ids();
        let width = self.layout.content_width;
        let columns = (((width + GAP) / (CARD_MIN + GAP)).floor() as usize).max(1);
        let card_w = ((width - GAP * (columns - 1) as f32) / columns as f32).floor() - 1.;
        let list = self.modpacks.list.clone();
        let rows: Vec<AnyElement> =
            list.chunks(columns)
                .enumerate()
                .map(|(row, chunk)| {
                    h_flex()
                        .flex_shrink_0()
                        .items_stretch()
                        .gap(px(GAP))
                        .children(chunk.iter().enumerate().map(|(col, m)| {
                            self.modpack_card(row * columns + col, m, &installed, card_w, p, cx)
                        }))
                        .into_any_element()
                })
                .collect();
        let empty = rows.is_empty().then(|| {
            let text = match (&self.modpacks.error, fetching) {
                (_, true) => tr("Loading mod packs…").to_owned(),
                (Some(e), false) => trf!("Couldn't load the mod packs: {error}", error = e),
                (None, false) => tr("No mod packs yet").to_owned(),
            };
            div()
                .py(px(40.))
                .text_size(font_px(14.))
                .text_color(p.text_muted)
                .child(text)
        });
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .px(px(GUTTER))
                    .pt(px(20.))
                    .pb(px(16.))
                    .gap(px(16.))
                    .items_center()
                    .child(div().flex_1().min_w_0().child(muted(subtitle, p)))
                    .child(actions),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .scroll_y("modpacks-list")
                    .px(px(GUTTER))
                    .pb(px(24.))
                    .gap(px(GAP))
                    .children(empty)
                    .children(rows),
            )
            .into_any_element()
    }

    fn modpack_card(
        &self,
        index: usize,
        m: &Modpack,
        installed: &BTreeSet<String>,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let standing = m.standing(&self.library.folders, installed);
        let pending = m.addons.iter().filter(|a| self.browser.pending(a)).count();
        let have = m.addons.iter().filter(|a| installed.contains(*a)).count();
        let total = m.addons.len();
        let launcher = current_version();
        let size_of = |id: &str| {
            self.browser
                .find(id)
                .and_then(|a| a.offered(&launcher))
                .map(|v| v.size)
        };
        let all: u64 = m.addons.iter().filter_map(|id| size_of(id)).sum();
        let download: u64 = m.missing(installed).iter().filter_map(|id| size_of(id)).sum();
        let mut facts = vec![trn(total, "{count} addon", "{count} addons")];
        match (have, download) {
            (0, _) if all > 0 => facts.push(format::size(all)),
            (h, d) if h < total && d > 0 => facts.push(trf!("{size} to download", size = format::size(d))),
            _ => {}
        }
        if let Some(when) = swofty_core::catalog::epoch(&m.updated_at) {
            facts.push(trf!("Updated {when}", when = format::ago_since(when as f64)));
        }
        let button = self.modpack_button(m, &standing, pending, p, cx).full_width();
        let progress = (pending > 0).then(|| {
            ProgressBar::new(have as f32 / total.max(1) as f32)
                .height(3.)
                .animated(SharedString::from(format!("modpack-progress-{}", m.id)))
        });
        v_flex()
            .id(SharedString::from(format!("modpack-{}", m.id)))
            .w(px(width))
            .flex_none()
            .p(px(18.))
            .gap(px(14.))
            .rounded(px(12.))
            .bg(p.surface)
            .hover(move |s| s.bg(p.hover))
            .child(self.modpack_head(m, have, total, facts, p))
            .when(!m.summary.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(font_px(14.))
                        .line_height(line_px(21.))
                        .text_color(p.text_muted)
                        .line_clamp(2)
                        .text_ellipsis()
                        .child(m.summary.clone()),
                )
            })
            .children(self.modpack_features(m, p))
            .child(self.modpack_addons(m, installed, width - 32., p, cx))
            .child(div().flex_1())
            .child(v_flex().gap(px(8.)).children(progress).child(button))
            .enter_nth(format!("modpack-enter-{}", m.id), index, Enter::RISE)
    }

    fn modpack_head(&self, m: &Modpack, have: usize, total: usize, facts: Vec<String>, p: Palette) -> Div {
        let art = match self.pack_icon(m.icon.as_deref()) {
            Some(image) => div()
                .size(px(ART))
                .flex_shrink_0()
                .rounded(px(12.))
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
        h_flex().gap(px(12.)).items_center().child(art).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(div().display(28.).truncate().child(m.name.clone()))
                .when_some(status, |d, (text, color, icon)| {
                    d.child(
                        h_flex()
                            .gap(px(4.))
                            .text_size(font_px(12.))
                            .text_color(color)
                            .child(Icon::new(icon).size(px(12.)))
                            .child(text),
                    )
                })
                .child(
                    div()
                        .text_size(font_px(12.))
                        .text_color(p.text_placeholder)
                        .truncate()
                        .child(facts.join(" · ")),
                ),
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
        let target = m.id.clone();
        let toggle = Button::new(SharedString::from(format!("modpack-more-{}", m.id)))
            .ghost()
            .tap_sm()
            .icon(if open {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            })
            .label(if open { tr("Hide list") } else { tr("Show list") })
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.modpacks.expanded.remove(&target) {
                    this.modpacks.expanded.insert(target.clone());
                }
                cx.notify();
            }));
        let head = h_flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .text_size(font_px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_placeholder)
                    .child(trn(total, "Includes {count} addon", "Includes {count} addons")),
            )
            .child(toggle);
        if open {
            return v_flex()
                .gap(px(2.))
                .child(head)
                .children(m.addons.iter().map(|id| self.modpack_addon_row(id, installed, p)));
        }
        let fit = (((width + STRIP_GAP) / (STRIP + STRIP_GAP)).floor() as usize).max(2);
        let shown = if total > fit { fit - 1 } else { total };
        let more = (total > shown).then(|| {
            div()
                .size(px(STRIP))
                .flex_shrink_0()
                .rounded(px(6.))
                .bg(p.background)
                .flex()
                .items_center()
                .justify_center()
                .text_size(font_px(11.))
                .text_color(p.text_muted)
                .child(format!("+{}", total - shown))
        });
        v_flex().gap(px(6.)).child(head).child(
            h_flex()
                .gap(px(STRIP_GAP))
                .children(
                    m.addons
                        .iter()
                        .take(shown)
                        .map(|id| self.modpack_strip_icon(&m.id, id, installed, p)),
                )
                .children(more),
        )
    }

    fn modpack_strip_icon(
        &self,
        pack: &str,
        id: &str,
        installed: &BTreeSet<String>,
        p: Palette,
    ) -> Stateful<Div> {
        let name = self.modpack_addon_name(id);
        let tip = match installed.contains(id) {
            true => trf!("{name} · installed", name = name),
            false => name,
        };
        div()
            .id(SharedString::from(format!("modpack-strip-{pack}-{id}")))
            .flex_shrink_0()
            .child(
                self.catalog_icon_of(id, STRIP, p)
                    .unwrap_or_else(|| badge(IconName::Puzzle, STRIP, p)),
            )
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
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

    fn modpack_button(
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
                .on_click(cx.listener(move |this, _, _, cx| this.install_modpack(&target, cx)))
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
                    if this.library.folders.is_collapsed(&key) {
                        this.toggle_folder(&key, window, cx);
                    }
                    this.open_page(Page::Addons, cx);
                }))
            }
        }
    }

    fn modpack_addon_row(&self, id: &str, installed: &BTreeSet<String>, p: Palette) -> Div {
        let catalog = self.browser.find(id);
        let name = self.modpack_addon_name(id);
        let have = installed.contains(id);
        let busy = !have && self.browser.pending(id);
        let failed = !have && !busy && self.browser.failure(id).is_some();
        let end = match (have, busy, failed) {
            (true, _, _) => Icon::new(IconName::CircleCheck)
                .size(px(14.))
                .text_color(p.success)
                .into_any_element(),
            (_, true, _) => Icon::new(IconName::LoaderCircle)
                .size(px(14.))
                .text_color(p.accent)
                .into_any_element(),
            (_, _, true) => Icon::new(IconName::CircleAlert)
                .size(px(14.))
                .text_color(p.error)
                .into_any_element(),
            _ => div()
                .text_size(font_px(11.5))
                .text_color(p.text_placeholder)
                .children(
                    catalog
                        .and_then(|a| a.offered(&current_version()))
                        .map(|v| format::size(v.size)),
                )
                .into_any_element(),
        };
        h_flex()
            .h(px(28.))
            .gap(px(9.))
            .items_center()
            .text_size(font_px(13.))
            .text_color(if have { p.text } else { p.text_muted })
            .children(self.catalog_icon_of(id, 20., p))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(end)
    }
}
