use crate::services::library::ProfileItem;
use crate::shell::{Page, PlayState, Shell};
use crate::ui::scale::{Hit, fixed, px};
use crate::ui::theme::{Palette, ScrollArea};
use crate::ui::{badge, face};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use swofty_i18n::{tr, trf};

/// The strip the page keeps free at its left edge for the closed notch.
pub(crate) const RAIL: f32 = 44.;
const CLOSED_W: f32 = 48.;
const OPEN_W: f32 = 244.;
const ROW_H: f32 = 38.;
const FACE: f32 = 26.;

/// Where the notch hangs, measured as the last frame was laid out: the top of the open page's list
/// and the area the notch is drawn in.
#[derive(Clone, Default)]
pub(crate) struct NotchAnchor {
    top: Rc<Cell<Option<(Page, Pixels)>>>,
    frame: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// Fills its parent and keeps `cell` at what `read` makes of its bounds, drawing the view again when
/// that changes.
fn measure<T: Copy + PartialEq + 'static>(
    cell: Rc<Cell<Option<T>>>,
    read: impl FnOnce(Bounds<Pixels>) -> T + 'static,
    view: WeakEntity<Shell>,
) -> impl IntoElement {
    canvas(
        move |bounds, _, cx| {
            let value = Some(read(bounds));
            if cell.get() != value {
                cell.set(value);
                cx.defer(move |cx| {
                    view.update(cx, |_, cx| cx.notify()).ok();
                });
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Where the notch goes in `frame` for a list starting at `top`: level with the list, and at most
/// 60 % of the frame tall without running past its bottom.
fn notch_place(frame: Bounds<Pixels>, top: Pixels) -> (f32, f32) {
    let height = frame.size.height.as_f32();
    let y = (top.as_f32() - frame.origin.y.as_f32()).clamp(0., height);
    let room = (height - y - 24.).min(height * 0.6);
    (y, room.max(ROW_H * 2.))
}

impl Shell {
    /// Marks where the page's list starts; the notch lines up with it.
    pub(crate) fn notch_anchor(&self, cx: &mut Context<Self>) -> Div {
        let page = self.navigation.page;
        div().relative().w_full().h(px(0.)).flex_shrink_0().child(measure(
            self.navigation.notch.top.clone(),
            move |b| (page, b.origin.y),
            cx.entity().downgrade(),
        ))
    }

    /// The strip at the page's left edge the closed notch sits over.
    pub(crate) fn profiles_gutter(&self, cx: &mut Context<Self>) -> Div {
        div()
            .relative()
            .w(px(self.profiles_width()))
            .h_full()
            .flex_shrink_0()
            .child(measure(
                self.navigation.notch.frame.clone(),
                |b| b,
                cx.entity().downgrade(),
            ))
    }

    /// The profiles notch on the Addons and Careers pages: a tab at the left edge, as tall as its
    /// profiles, that opens over the page on hover.
    pub(crate) fn profiles_sidebar(&mut self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.prefs.use_profiles || !matches!(self.navigation.page, Page::Addons | Page::Careers) {
            return None;
        }
        Some(self.profiles_notch(p, cx))
    }

    pub(crate) fn profiles_width(&self) -> f32 {
        match self.navigation.page {
            Page::Addons | Page::Careers if self.prefs.use_profiles => RAIL,
            _ => 0.,
        }
    }

    fn profiles_notch(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let open = self.navigation.profiles_open;
        let deletable = self.lib().profiles.iter().filter(|i| !i.vanilla()).count() > 1;
        let locked = self.games.side().is_none()
            && matches!(
                self.play_state(),
                PlayState::Running
                    | PlayState::Preparing
                    | PlayState::Launching
                    | PlayState::Restoring
                    | PlayState::Building
            );
        let rows: Vec<AnyElement> = self
            .lib()
            .profiles
            .iter()
            .map(|item| self.notch_row(item, open, deletable, locked, p, cx))
            .collect();
        let (from, to) = if open {
            (CLOSED_W, OPEN_W)
        } else {
            (OPEN_W, CLOSED_W)
        };
        let page = self.navigation.page;
        let anchor = self.navigation.notch.top.get().filter(|(at, _)| *at == page);
        let place = self
            .navigation
            .notch
            .frame
            .get()
            .zip(anchor)
            .map(|(f, (_, y))| notch_place(f, y));
        let notch = v_flex()
            .id("profiles-notch")
            .absolute()
            .left_0()
            .map(|d| match place {
                Some((y, room)) => d.top(gpui_kit::px(y)).max_h(gpui_kit::px(room)),
                None => d
                    .top(fixed(super::topbar::SUB_HEIGHT - 20.) + px(24.))
                    .max_h(relative(0.6)),
            })
            .w(px(to))
            .overflow_hidden()
            .rounded_tr(px(14.))
            .rounded_br(px(14.))
            .border_t_1()
            .border_r_1()
            .border_b_1()
            .border_color(if open { p.border } else { p.border_variant })
            .bg(if open { p.elevated } else { p.surface })
            .when(open, |d| d.shadow_lg())
            .occlude()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.navigation.profiles_open != *hovered {
                    this.navigation.profiles_open = *hovered;
                    cx.notify();
                }
            }))
            .child(
                v_flex()
                    .min_h_0()
                    .scroll_y("profiles-notch-list")
                    .p(px(5.))
                    .gap(px(2.))
                    .children(rows),
            )
            .child(div().mx(px(8.)).h(px(1.)).flex_shrink_0().bg(p.border_variant))
            .child(self.notch_new_row(open, p, cx));
        if cx.reduce_motion() {
            return notch.into_any_element();
        }
        notch
            .with_animation(
                ("profiles-notch-open", usize::from(open)),
                Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                move |el, t| el.w(px(from + (to - from) * t)),
            )
            .into_any_element()
    }

    fn notch_row(
        &self,
        item: &ProfileItem,
        open: bool,
        deletable: bool,
        locked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = item.name.as_str();
        let vanilla = item.vanilla();
        let active = name == self.lib().profile.name;
        let on = if active {
            self.lib().listed().filter(|a| a.enabled).count()
        } else {
            item.addons.len()
        };
        let total = self.lib().listed().count();
        let group = SharedString::from(format!("profile-{name}"));
        let pick = name.to_owned();
        let ring = div()
            .size(px(FACE + 6.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_2()
            .border_color(if active { p.accent } else { transparent_black() })
            .child(if vanilla {
                badge(IconName::ShieldCheck, FACE, p).rounded_full()
            } else {
                face(None, name, name, FACE, p)
            });
        h_flex()
            .id(SharedString::from(format!("profile-row-{name}")))
            .group(group.clone())
            .h(px(ROW_H))
            .flex_shrink_0()
            .px(px(2.))
            .gap(px(8.))
            .items_center()
            .rounded(px(10.))
            .map(|d| match active {
                true if open => d.bg(p.selected),
                true => d,
                false => d.cursor_pointer().hover(move |s| s.bg(p.hover)),
            })
            .when(!open, |d| d.justify_center())
            .child(ring)
            .when(open, |d| {
                d.child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.))
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .child(name.to_owned()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(p.text_muted)
                                .child(if vanilla {
                                    tr("No addons").to_owned()
                                } else {
                                    trf!("{on} of {total} on", on = on, total = total)
                                }),
                        ),
                )
                .when(!vanilla, |d| {
                    d.child(self.notch_actions(name, &group, deletable, p, cx))
                })
                .when(active, |d| {
                    d.child(
                        Icon::new(IconName::Check)
                            .size(px(15.))
                            .text_color(p.accent)
                            .mr(px(6.)),
                    )
                })
            })
            .when(!active && !locked, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    if this.navigation.profiles_open {
                        this.switch_profile(&pick, window, cx);
                    } else {
                        this.navigation.profiles_open = true;
                        cx.notify();
                    }
                }))
            })
            .into_any_element()
    }

    /// Rename, Duplicate and Delete, shown while the row is hovered.
    fn notch_actions(
        &self,
        name: &str,
        group: &SharedString,
        deletable: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let action = |id: &str, icon: IconName, tip: &'static str| {
            Button::new(SharedString::from(format!("profile-{id}-{name}")))
                .ghost()
                .tap_xs()
                .icon(Icon::new(icon).size(px(13.)).text_color(p.text_muted))
                .tooltip(tip)
        };
        let (rename, copy, delete) = (name.to_owned(), name.to_owned(), name.to_owned());
        h_flex()
            .flex_shrink_0()
            .opacity(0.)
            .group_hover(group.clone(), |s| s.opacity(1.))
            .child(
                action("rename", IconName::Pencil, tr("Rename")).on_click(cx.listener(
                    move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.profile_prompt(Some(rename.clone()), true, window, cx)
                    },
                )),
            )
            .child(
                action("copy", IconName::Copy, tr("Duplicate")).on_click(cx.listener(
                    move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.profile_prompt(Some(copy.clone()), false, window, cx)
                    },
                )),
            )
            .when(deletable, |d| {
                d.child(
                    action("delete", IconName::Trash, tr("Delete")).on_click(cx.listener(
                        move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.confirm_delete_profile(&delete, window, cx)
                        },
                    )),
                )
            })
    }

    fn notch_new_row(&self, open: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .id("profile-new")
            .m(px(5.))
            .when(!open, |d| d.justify_center())
            .h(px(ROW_H))
            .flex_shrink_0()
            .px(px(2.))
            .gap(px(8.))
            .items_center()
            .rounded(px(10.))
            .cursor_pointer()
            .text_color(p.text_muted)
            .hover(move |s| s.bg(p.hover).text_color(p.text))
            .child(
                div()
                    .size(px(FACE + 6.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(px(FACE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(p.border)
                            .child(Icon::new(IconName::Plus).size(px(14.))),
                    ),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(tr("New profile")),
                )
            })
            .on_click(cx.listener(|this, _, window, cx| this.profile_prompt(None, false, window, cx)))
            .into_any_element()
    }
}
