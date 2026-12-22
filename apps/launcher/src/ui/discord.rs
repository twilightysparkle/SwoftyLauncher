use crate::ui::scale::{font_px, px};
use gpui_kit::component::h_flex;
use gpui_kit::*;

pub const INVITE: &str = "https://discord.gg/STWsgyJKZS";
pub(crate) const BANNER_CARD_ID: &str = "discord-banner";

pub(crate) const LOGO: &[u8] = include_bytes!("../../assets/discord.svg");
pub(crate) const BLURPLE: u32 = 0x5865f2;
pub(crate) const BLURPLE_HOVER: u32 = 0x4752c4;

/// A button in Discord's colour that opens the invite.
pub(crate) fn invite_button(
    id: &'static str,
    label: impl Into<SharedString>,
    height: f32,
    padding: f32,
) -> Stateful<Div> {
    link_button(id, label, INVITE.to_owned(), height, padding)
}

/// A button in Discord's colour that opens `url`.
pub(crate) fn link_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    url: String,
    height: f32,
    padding: f32,
) -> Stateful<Div> {
    let white = hsla(0., 0., 1., 1.);
    h_flex()
        .id(id)
        .h(px(height))
        .px(px(padding))
        .gap(px(8.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .bg(rgb(BLURPLE))
        .hover(|s| s.bg(rgb(BLURPLE_HOVER)))
        .text_size(font_px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(white)
        .child(svg().data(LOGO).size(px(16.)).text_color(white))
        .child(label.into())
        .on_click(move |_, _, cx| cx.open_url(&url))
}

/// The link button greyed out and inert, for a link the viewer may not follow yet.
pub(crate) fn locked_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    height: f32,
    padding: f32,
) -> Stateful<Div> {
    let faint = hsla(0., 0., 1., 0.55);
    h_flex()
        .id(id)
        .h(px(height))
        .px(px(padding))
        .gap(px(8.))
        .items_center()
        .rounded(px(8.))
        .cursor_not_allowed()
        .bg(hsla(0., 0., 0.5, 0.22))
        .text_size(font_px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(faint)
        .child(svg().data(LOGO).size(px(16.)).text_color(faint))
        .child(label.into())
}
