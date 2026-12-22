use gpui_kit::component::v_flex;
use gpui_kit::*;

use crate::ui::motion::{Enter, Motion};
use crate::ui::row;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

pub(super) fn list_box(rows: Vec<AnyElement>, tag: &'static str, p: Palette) -> Div {
    v_flex()
        .rounded(px(12.))
        .bg(p.surface)
        .overflow_hidden()
        .children(rows.into_iter().enumerate().map(|(i, r)| {
            row(i == 0, false, p).child(r).enter_nth(
                SharedString::from(format!("{tag}-row-{i}")),
                i,
                Enter::Rise(6.),
            )
        }))
}

pub(super) fn placeholder(text: &'static str, p: Palette) -> AnyElement {
    div()
        .px(px(12.))
        .py(px(14.))
        .text_size(font_px(13.))
        .text_color(p.text_muted)
        .child(text)
        .into_any_element()
}
