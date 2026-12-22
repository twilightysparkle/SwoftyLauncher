use gpui_kit::*;

use crate::ui::scale::font_px;
use crate::ui::theme::Palette;

pub(super) const YELLOW: u32 = 0xffc933;
pub(super) const PINK: u32 = 0xff5fa2;
pub(super) const HOT_PINK: u32 = 0xff2d95;
pub(super) const PURPLE: u32 = 0x9b30ff;
pub(super) const PLUS_NAME: u32 = 0xd45af0;
pub(super) const GREEN: u32 = 0x4cc38a;
pub(super) const WHITE: u32 = 0xffffff;

pub(super) fn hue(color: u32) -> Hsla {
    rgb(color).into()
}

pub(super) fn diagonal() -> Background {
    linear_gradient(
        135.,
        linear_color_stop(rgb(HOT_PINK), 0.),
        linear_color_stop(rgb(PURPLE), 1.),
    )
}

/// The surface with a little of `color` mixed in.
pub(super) fn tinted(p: Palette, color: u32, amount: f32) -> Hsla {
    p.surface.blend(hue(color).opacity(amount))
}

pub(super) fn muted(text: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .text_size(font_px(13.))
        .text_color(p.text_muted)
        .child(text.into())
}

pub(super) fn notice(ok: bool, text: String, p: Palette) -> Div {
    div()
        .text_size(font_px(13.))
        .text_color(if ok { hue(GREEN) } else { p.error })
        .child(text)
}
