use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;

use crate::ui::label;
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;

/// The width of a page's side rail: a room's chat, or what a lobby shows beside its rooms.
pub(crate) const RAIL_WIDTH: f32 = 340.;
/// The narrowest content that shows the rail as a column; narrower, it goes under the page or into a drawer.
pub(crate) const RAIL_MIN: f32 = 1180.;

/// Whether content `width` wide has room for the side rail as a column.
pub(crate) fn fits_rail(width: f32) -> bool {
    width >= RAIL_MIN
}

/// A block of the side rail: a caption over its content, on a card.
pub(crate) fn rail_card(title: impl Into<SharedString>, p: Palette) -> Div {
    v_flex()
        .p(px(14.))
        .gap(px(10.))
        .rounded(px(8.))
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .child(label(title, p))
}

/// A muted line in a rail card, for when it has nothing to list.
pub(crate) fn rail_note(text: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .text_size(font_px(12.))
        .line_height(line_px(17.))
        .text_color(p.text_muted)
        .child(text.into())
}

/// A room's invite code as a chip: the code, and a copy mark. Clicking copies the code.
pub(crate) fn code_chip(id: impl Into<SharedString>, code: String, p: Palette) -> Stateful<Div> {
    let copied = code.clone();
    h_flex()
        .id(id.into())
        .h(px(32.))
        .px(px(12.))
        .gap(px(8.))
        .items_center()
        .rounded(px(6.))
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .cursor_pointer()
        .hover(move |s| s.border_color(p.accent))
        .child(
            div()
                .text_size(font_px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(code),
        )
        .child(Icon::new(IconName::Copy).size(px(14.)).text_color(p.text_muted))
        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.clone())))
}
