use super::model::{Room, Tab};
use super::row::fallback_icon;
use crate::features::browser::View;
use crate::services::library::AddonItem;
use crate::shell::Shell;
use crate::ui::kit::{Btn, DisplayText, tab};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;
use crate::ui::{addon_icon, logo};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

pub(crate) const FOOT_HEIGHT: f32 = 65.;

impl Shell {
    pub(super) fn workspace_width(&self) -> f32 {
        super::panel_fit::workspace_width(self.layout.content_width, self.addons.room)
    }

    pub(super) fn workspace_head(
        &self,
        m: &AddonItem,
        wide: bool,
        tight: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let man = &m.manifest;
        let icon_size = if wide { 84. } else { 60. };
        let icon = match &m.icon {
            _ if man.is_builtin() => logo(icon_size),
            Some(icon) => addon_icon(icon, icon_size, p),
            None => fallback_icon(m, icon_size, p),
        };
        let listed = self.browser.find(&man.id);
        let shared: Option<Vec<_>> = listed
            .filter(|a| a.shared())
            .map(|a| a.everyone().into_iter().cloned().collect());
        let owner = listed
            .and_then(|a| a.owner())
            .map(|o| (o.id.clone(), o.name.clone()));
        let author: Option<AnyElement> = match owner {
            Some((owner, name)) => {
                let from = man.id.clone();
                Some(
                    div()
                        .id("detail-author")
                        .min_w_0()
                        .truncate()
                        .cursor_pointer()
                        .hover(move |s| s.text_color(p.text).underline())
                        .child(name)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.browse_from_addons(&from, View::Author(owner.clone()), cx)
                        }))
                        .into_any_element(),
                )
            }
            None => match man.author.trim() {
                "" | "Unknown" => None,
                a => Some(div().min_w_0().truncate().child(a.to_owned()).into_any_element()),
            },
        };
        let by = h_flex()
            .gap(px(6.))
            .min_w_0()
            .text_size(font_px(14.))
            .text_color(p.text_muted)
            .child(div().flex_shrink_0().child(man.version.to_string()))
            .map(|d| match shared {
                Some(people) => {
                    let people: Vec<_> = people.iter().collect();
                    d.child(self.publisher_line(
                        &people,
                        "detail-publishers",
                        14.,
                        crate::features::browser::Ring::flat(p.surface),
                        Some(&man.id),
                        p,
                        cx,
                    ))
                }
                None => d.when_some(author, |d, a| {
                    d.child(div().flex_shrink_0().child(tr("by"))).child(a)
                }),
            });
        let name_size = match (wide, tight) {
            (true, _) => 46.,
            (false, false) => 34.,
            (false, true) => 28.,
        };
        let one_word = man.name.split_whitespace().nth(1).is_none();
        let requires = self.detail_chips(m, false, true, p);
        let wash = linear_gradient(
            100.,
            linear_color_stop(p.surface, 0.),
            linear_color_stop(p.surface.blend(p.tab_library.opacity(0.10)), 1.),
        );
        div()
            .relative()
            .flex_shrink_0()
            .overflow_hidden()
            .bg(wash)
            .px(px(if wide { 28. } else { 20. }))
            .pt(px(if wide { 24. } else { 18. }))
            .child(
                v_flex()
                    .gap(px(14.))
                    .child(
                        h_flex()
                            .gap(px(if wide { 20. } else { 12. }))
                            .items_center()
                            .child(div().flex_shrink_0().child(icon))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .display(name_size)
                                            .map(|d| match one_word {
                                                true => d.truncate(),
                                                false => d.line_clamp(2),
                                            })
                                            .child(man.name.clone()),
                                    )
                                    .child(by)
                                    .child(self.compat_line(man, p)),
                            )
                            .child(self.onoff(m, p, cx)),
                    )
                    .child(requires),
            )
    }

    fn onoff(&self, m: &AddonItem, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let on = m.enabled && !self.vanilla();
        let locked = m.locked || m.manifest.is_shader_only();
        h_flex()
            .flex_shrink_0()
            .h(px(48.))
            .px(px(14.))
            .gap(px(12.))
            .rounded(px(10.))
            .bg(p.elevated)
            .items_center()
            .text_size(font_px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .when(!locked, |d| d.child(if on { tr("On") } else { tr("Off") }))
            .child(self.panel_switch(m, p, cx))
            .child(self.panel_menu(m, p, cx))
            .into_any_element()
    }

    pub(super) fn workspace_tabs(&self, m: &AddonItem, p: Palette, cx: &mut Context<Self>) -> Div {
        let (conflicts, settings) = self.view_counts(m);
        let current = self.effective_tab(settings > 0);
        let accent = p.tab_library;
        h_flex().h(px(52.)).gap(px(30.)).items_end().children(
            Tab::ALL
                .into_iter()
                .filter(|t| *t != Tab::Settings || settings > 0)
                .map(|t| {
                    let count = match t {
                        Tab::Settings if settings > 0 => Some(settings),
                        Tab::Conflicts if conflicts > 0 => Some(conflicts),
                        _ => None,
                    };
                    div().h_full().flex().items_center().child(
                        tab(
                            SharedString::from(format!("addon-tab-{t:?}")),
                            t.label(),
                            count.map(|n| SharedString::from(n.to_string())),
                            current == t,
                            accent,
                            p,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.addons.tab = t;
                            cx.notify();
                        })),
                    )
                }),
        )
    }

    pub(super) fn workspace_foot(&self, m: &AddonItem, p: Palette, cx: &mut Context<Self>) -> Div {
        let man = &m.manifest;
        let customised = !self.vanilla() && self.lib().profile.options.contains_key(&man.id);
        let man = man.clone();
        h_flex()
            .flex_shrink_0()
            .min_h(px(FOOT_HEIGHT))
            .px(px(20.))
            .py(px(12.))
            .gap(px(12.))
            .items_center()
            .bg(p.surface)
            .border_t_1()
            .border_color(p.border)
            .child(
                Btn::new("addon-reset", tr("Reset"), p)
                    .tooltip(tr("Put this addon's settings back to their defaults"))
                    .disabled(!customised)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let man = man.clone();
                        this.update_profile(window, cx, |p| p.reset_options(&man).map(drop))
                    })),
            )
            .child(div().ml_auto().child(self.room_switch(p, cx)))
    }

    pub(super) fn room_switch(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let closed = self.addons.panel_hidden;
        let room = self.addons.room;
        let option = |id: &'static str, label: &'static str, glyph: Glyph, active: bool| {
            let color = if active { p.text } else { p.text_muted };
            h_flex()
                .id(id)
                .h(px(34.))
                .px(px(11.))
                .gap(px(7.))
                .items_center()
                .rounded(px(7.))
                .cursor_pointer()
                .text_size(font_px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .map(|d| match active {
                    true => d.bg(p.selected),
                    false => d.hover(move |s| s.bg(p.hover).text_color(p.text)),
                })
                .child(glyph.view(color))
                .child(label)
        };
        h_flex()
            .flex_shrink_0()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(9.))
            .bg(p.background)
            .child(
                option("room-big", tr("Big"), Glyph::Big, !closed && room == Room::Big)
                    .on_click(cx.listener(|this, _, _, cx| this.set_room(Some(Room::Big), cx))),
            )
            .child(
                option(
                    "room-medium",
                    tr("Medium"),
                    Glyph::Medium,
                    !closed && room == Room::Medium,
                )
                .on_click(cx.listener(|this, _, _, cx| this.set_room(Some(Room::Medium), cx))),
            )
            .child(
                option("room-closed", tr("Closed"), Glyph::Closed, closed)
                    .on_click(cx.listener(|this, _, _, cx| this.set_room(None, cx))),
            )
    }

    fn set_room(&mut self, room: Option<Room>, cx: &mut Context<Self>) {
        match room {
            Some(room) => {
                self.addons.room = room;
                self.addons.panel_hidden = false;
            }
            None => self.close_addon_panel(cx),
        }
        cx.notify();
    }
}

#[derive(Clone, Copy)]
enum Glyph {
    Big,
    Medium,
    Closed,
}

impl Glyph {
    fn view(self, color: Hsla) -> Div {
        let bar = |width: Option<f32>, bright: bool| {
            let d = div()
                .h_full()
                .rounded(px(2.))
                .bg(color.opacity(if bright { 1. } else { 0.4 }));
            match width {
                Some(w) => d.w(px(w)).flex_shrink_0(),
                None => d.flex_1(),
            }
        };
        let g = h_flex().w(px(20.)).h(px(14.)).gap(px(2.)).flex_shrink_0();
        match self {
            Self::Big => g.child(bar(Some(5.), false)).child(bar(None, true)),
            Self::Medium => g.child(bar(None, false)).child(bar(Some(7.), true)),
            Self::Closed => g.child(bar(None, true)),
        }
    }
}
