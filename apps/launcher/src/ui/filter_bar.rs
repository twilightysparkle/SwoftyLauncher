//! The filter controls Discover and the Library share: the big search field, menu pills, toggles with their counts
//! and the divider between them. A page passes its section colour, which lights whatever narrows the list.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::ui::motion::{self, Motion};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

pub(crate) const PILL_H: f32 = 40.;
const FIELD_H: f32 = 48.;

pub(crate) fn divider(p: Palette) -> Div {
    div().flex_shrink_0().w(px(1.)).h(px(28.)).mx(px(8.)).bg(p.border)
}

/// The fill and ring of a control that narrows the list.
fn lit(accent: Hsla, p: Palette) -> (Hsla, Hsla) {
    (p.surface.blend(accent.opacity(0.24)), accent)
}

/// A control that opens a menu: its icon, label and caret, lit while it narrows the list.
pub(crate) fn menu_pill(
    id: impl Into<ElementId>,
    icon: IconName,
    text: impl Into<SharedString>,
    on: bool,
    accent: Hsla,
    p: Palette,
) -> Button {
    let (fill, ring) = lit(accent, p);
    Button::new(id)
        .outline()
        .h(px(PILL_H))
        .px(px(14.))
        .rounded(px(8.))
        .text_size(font_px(14.))
        .font_weight(FontWeight::MEDIUM)
        .map(|b| {
            if on {
                b.bg(fill).border_color(ring).text_color(p.text)
            } else {
                b.bg(p.hover).border_color(transparent_black()).text_color(p.text)
            }
        })
        .icon(
            Icon::new(icon)
                .size(px(16.))
                .text_color(if on { ring } else { p.text_placeholder }),
        )
        .label(text)
        .dropdown_caret(true)
}

/// A one-click filter with how many items it would show; the caller adds the click.
pub(crate) fn toggle(
    id: impl Into<ElementId>,
    icon: IconName,
    text: impl Into<SharedString>,
    count: usize,
    on: bool,
    accent: Hsla,
    p: Palette,
) -> Stateful<Div> {
    let (fill, ring) = lit(accent, p);
    let glow = div()
        .absolute()
        .inset(px(-1.))
        .rounded(px(8.))
        .border_1()
        .border_color(ring)
        .bg(fill)
        .spring_to("lit", if on { 1. } else { 0. }, None, motion::snappy(), |d, v| {
            d.opacity(v.clamp(0., 1.))
        });
    h_flex()
        .id(id)
        .relative()
        .h(px(PILL_H))
        .px(px(14.))
        .gap(px(9.))
        .flex_shrink_0()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(transparent_black())
        .cursor_pointer()
        .text_size(font_px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.text)
        .bg(p.hover)
        .when(!on, |d| d.hover(move |s| s.bg(p.border)))
        .child(glow)
        .child(
            Icon::new(icon)
                .size(px(16.))
                .text_color(if on { ring } else { p.text_placeholder }),
        )
        .child(text.into())
        .when(count > 0, |d| {
            d.child(
                div()
                    .text_size(font_px(13.))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(if on { ring } else { p.text_placeholder })
                    .child(count.to_string()),
            )
        })
}

/// A 48 px search field sunk into the panel behind it, with a large search icon, 16 px text and a clear button.
/// Clicking anywhere on it puts the cursor in the text.
pub(crate) fn search_field(input: &Entity<InputState>, focused: bool, p: Palette) -> Div {
    let focus = input.clone();
    h_flex()
        .h(px(FIELD_H))
        .w_full()
        .min_w_0()
        .items_center()
        .gap(px(10.))
        .pl(px(16.))
        .pr(px(8.))
        .rounded(px(10.))
        .border_1()
        .bg(p.background)
        .cursor_text()
        .map(|d| {
            if focused {
                d.border_color(p.accent).shadow(vec![BoxShadow {
                    color: p.accent.opacity(0.22),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(3.),
                    inset: false,
                }])
            } else {
                d.border_color(p.border)
                    .hover(move |s| s.border_color(p.text_placeholder))
            }
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            focus.update(cx, |s, cx| s.focus(window, cx))
        })
        .child(Icon::new(IconName::Search).size(px(18.)).text_color(if focused {
            p.accent
        } else {
            p.text_muted
        }))
        .child(
            div().flex_1().min_w_0().child(
                Input::new(input)
                    .appearance(false)
                    .cleanable(true)
                    .px(px(0.))
                    .text_size(font_px(16.)),
            ),
        )
}
