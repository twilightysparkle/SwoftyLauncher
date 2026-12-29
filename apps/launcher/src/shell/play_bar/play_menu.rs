//! The menu on Play's arrow: the ways to start the game, then what a start uses.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

/// 344 by 40 px at the PC scale.
const WIDTH: f32 = 405.;
const ROW_H: f32 = 47.;

type Run = Rc<dyn Fn(&mut Window, &mut App)>;

struct Row {
    icon: IconName,
    label: &'static str,
    on: bool,
    run: Run,
}

/// The keyboard's place in the open menu: the menu itself, then a row.
#[derive(Clone)]
struct Places {
    menu: FocusHandle,
    rows: Rc<Vec<FocusHandle>>,
}

#[derive(IntoElement)]
pub(super) struct PlayMenu {
    trigger: Button,
    groups: Vec<Vec<Row>>,
    p: Palette,
}

impl PlayMenu {
    pub(super) fn new(trigger: Button, p: Palette) -> Self {
        Self {
            trigger,
            groups: vec![Vec::new()],
            p,
        }
    }

    pub(super) fn row(
        mut self,
        icon: IconName,
        label: &'static str,
        on: bool,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let row = Row {
            icon,
            label,
            on,
            run: Rc::new(run),
        };
        if let Some(group) = self.groups.last_mut() {
            group.push(row);
        }
        self
    }

    /// Starts the next group, under a line.
    pub(super) fn line(mut self) -> Self {
        self.groups.push(Vec::new());
        self
    }
}

/// The row `key` moves to from `at`, out of `count`: the arrows wrap around, Home and End go to the ends.
fn step(key: &str, at: Option<usize>, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    match key {
        "down" => Some(at.map_or(0, |i| if i >= last { 0 } else { i + 1 })),
        "up" => Some(at.map_or(last, |i| if i == 0 { last } else { i - 1 })),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

impl RenderOnce for PlayMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { trigger, groups, p } = self;
        let groups: Vec<Vec<Row>> = groups.into_iter().filter(|g| !g.is_empty()).collect();
        let count: usize = groups.iter().map(Vec::len).sum();
        let key = ElementId::Name(format!("play-menu-places-{count}").into());
        let places = window
            .use_keyed_state(key, cx, |_, cx| Places {
                menu: cx.focus_handle(),
                rows: Rc::new((0..count).map(|_| cx.focus_handle()).collect()),
            })
            .read(cx)
            .clone();
        let focus = places.menu.clone();
        Popover::new("play-menu-popover")
            .anchor(Anchor::TopRight)
            .trigger(trigger)
            .track_focus(&focus)
            .p(px(0.))
            .bg(transparent_black())
            .shadow(Vec::new())
            .content(move |_, _, cx| {
                let mut list = v_flex()
                    .id("play-menu-rows")
                    .role(Role::Menu)
                    .track_focus(&places.menu)
                    .w(px(WIDTH))
                    .p(px(6.))
                    .gap(px(2.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.popover)
                    .shadow(crate::shell::topbar::panel_shadow())
                    .on_key_down({
                        let rows = places.rows.clone();
                        move |ev: &KeyDownEvent, window, cx| {
                            let at = rows.iter().position(|r| r.is_focused(window));
                            if let Some(row) =
                                step(&ev.keystroke.key, at, rows.len()).and_then(|i| rows.get(i))
                            {
                                row.focus(window, cx);
                                cx.stop_propagation();
                            } else if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                cx.stop_propagation();
                            }
                        }
                    });
                let mut i = 0;
                for (g, group) in groups.iter().enumerate() {
                    if g > 0 {
                        list = list.child(div().h(px(1.)).mx(px(8.)).my(px(4.)).bg(p.border));
                    }
                    for row in group {
                        let run = row.run.clone();
                        let on = row.on;
                        let place = places.rows.get(i).cloned();
                        list = list.child(
                            h_flex()
                                .id(("play-menu-row", i))
                                .role(Role::MenuItem)
                                .aria_label(row.label)
                                .when(on, |d| d.aria_toggled(Toggled::True))
                                .when_some(place, |d, place| d.track_focus(&place))
                                .h(px(ROW_H))
                                .px(px(10.))
                                .gap(px(12.))
                                .items_center()
                                .rounded(px(8.))
                                .border_2()
                                .border_color(transparent_black())
                                .cursor_pointer()
                                .text_size(font_px(14.))
                                .text_color(if on { p.text } else { p.text_muted })
                                .hover(move |s| s.bg(p.border).text_color(p.text))
                                .active(move |s| s.bg(p.selected).text_color(p.text))
                                .focus_visible(move |s| s.border_color(p.accent_hi).text_color(p.text))
                                .child(
                                    Icon::new(row.icon)
                                        .size(px(20.))
                                        .flex_shrink_0()
                                        .text_color(if on { p.accent_hi } else { p.text_placeholder }),
                                )
                                .child(div().flex_1().min_w_0().truncate().child(row.label))
                                .when(on, |d| {
                                    d.child(
                                        Icon::new(IconName::Check)
                                            .size(px(16.))
                                            .flex_shrink_0()
                                            .text_color(p.accent_hi),
                                    )
                                })
                                .on_click(cx.listener(move |state, _, window, cx| {
                                    state.dismiss(window, cx);
                                    run(window, cx);
                                })),
                        );
                        i += 1;
                    }
                }
                list
            })
    }
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn the_arrows_wrap_around_the_rows() {
        assert_eq!(step("down", None, 7), Some(0));
        assert_eq!(step("down", Some(0), 7), Some(1));
        assert_eq!(step("down", Some(6), 7), Some(0));
        assert_eq!(step("up", None, 7), Some(6));
        assert_eq!(step("up", Some(0), 7), Some(6));
        assert_eq!(step("home", Some(3), 7), Some(0));
        assert_eq!(step("end", Some(3), 7), Some(6));
        assert_eq!(step("a", Some(3), 7), None);
        assert_eq!(step("down", None, 0), None);
    }
}
