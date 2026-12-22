//! Small cards for a track and a round, shared by the DB Editor's Calendar, the Play question about a career whose
//! track is off, and any page that shows a track: a pill, a flag, a track photo, a mini round card.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::scale::{font_px, px};
use super::theme::Palette;

/// A small chip: `text` on a filled pill.
pub(crate) fn pill(text: String, colour: Hsla, p: Palette) -> Div {
    div()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(4.))
        .bg(colour.opacity(0.9))
        .text_size(font_px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.on_accent)
        .child(text)
}

/// A country flag of width `w`.
pub(crate) fn flag_box(flag: Option<Arc<Image>>, w: f32, p: Palette) -> Div {
    div()
        .w(px(w))
        .h(px(w * 2. / 3.))
        .flex_shrink_0()
        .rounded(px(2.))
        .overflow_hidden()
        .bg(p.hover)
        .children(flag.map(|f| img(f).size_full().object_fit(ObjectFit::Cover)))
}

/// A track's photo filling its width, `h` tall, or a flag icon when there is none.
pub(crate) fn photo_box(photo: Option<Arc<Image>>, h: f32, p: Palette) -> Div {
    div()
        .w_full()
        .h(px(h))
        .flex_shrink_0()
        .overflow_hidden()
        .bg(p.hover)
        .flex()
        .items_center()
        .justify_center()
        .child(match photo {
            Some(photo) => img(photo)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => Icon::new(IconName::Flag)
                .size(px(22.))
                .text_color(p.text_placeholder)
                .into_any_element(),
        })
}

/// A small rounded picture `w` by `h`.
pub(crate) fn thumb(photo: Option<Arc<Image>>, w: f32, h: f32, p: Palette) -> Div {
    div()
        .w(px(w))
        .h(px(h))
        .flex_shrink_0()
        .rounded(px(6.))
        .overflow_hidden()
        .child(photo_box(photo, h, p))
}

/// What a round card shows.
pub(crate) struct RoundSpec {
    pub(crate) id: SharedString,
    /// The round and its date, such as `R3 · 24 Mar`.
    pub(crate) when: String,
    pub(crate) name: String,
    pub(crate) flag: Option<Arc<Image>>,
    pub(crate) photo: Option<Arc<Image>>,
    pub(crate) custom: bool,
    /// Small labels under the name: format, state, a custom badge.
    pub(crate) chips: Vec<(String, Hsla)>,
    /// The weather in a line, and whether it rains in any session.
    pub(crate) weather: Option<(bool, String)>,
    /// A lock and its reason, for a round that can't change.
    pub(crate) lock: Option<String>,
}

/// A round of a season as a card: its track's photo, date, flag, name, labels and weather. `compact` is the one-row
/// form for a list beside a panel; `selected` outlines it. The caller adds the click.
pub(crate) fn round_card(
    spec: RoundSpec,
    compact: bool,
    selected: bool,
    width: f32,
    p: Palette,
) -> Stateful<Div> {
    let chips = h_flex()
        .gap(px(5.))
        .items_center()
        .flex_wrap()
        .children(spec.chips.into_iter().map(|(t, c)| pill(t, c, p)));
    let name_line = h_flex()
        .gap(px(7.))
        .items_center()
        .child(flag_box(spec.flag, 18., p))
        .child(
            div()
                .min_w_0()
                .text_size(font_px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .when(spec.custom, |d| d.text_color(p.accent))
                .child(spec.name),
        );
    let body = match compact {
        true => h_flex()
            .gap(px(10.))
            .items_center()
            .p(px(8.))
            .child(thumb(spec.photo, 76., 46., p))
            .child(
                v_flex()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(font_px(11.))
                            .text_color(p.text_placeholder)
                            .child(spec.when),
                    )
                    .child(name_line)
                    .child(chips),
            )
            .into_any_element(),
        false => v_flex()
            .child(div().relative().child(photo_box(spec.photo, 96., p)).child(
                div().absolute().top(px(6.)).left(px(6.)).child(pill(
                    spec.when,
                    p.background.opacity(0.85),
                    p,
                )),
            ))
            .child(
                v_flex()
                    .gap(px(6.))
                    .p(px(10.))
                    .child(name_line)
                    .child(chips)
                    .children(spec.weather.map(|(rain, line)| {
                        h_flex()
                            .gap(px(5.))
                            .items_center()
                            .child(
                                Icon::new(if rain { IconName::CloudRain } else { IconName::Sun })
                                    .size(px(13.))
                                    .text_color(p.text_muted),
                            )
                            .child(
                                div()
                                    .text_size(font_px(11.))
                                    .text_color(p.text_muted)
                                    .truncate()
                                    .child(line),
                            )
                    }))
                    .children(spec.lock.map(|why| {
                        h_flex()
                            .gap(px(5.))
                            .items_center()
                            .child(
                                Icon::new(IconName::Lock)
                                    .size(px(12.))
                                    .text_color(p.text_placeholder),
                            )
                            .child(
                                div()
                                    .text_size(font_px(11.))
                                    .text_color(p.text_placeholder)
                                    .truncate()
                                    .child(why),
                            )
                    })),
            )
            .into_any_element(),
    };
    div()
        .id(spec.id)
        .when(!compact, |d| d.w(px(width)))
        .when(compact, |d| d.w_full())
        .rounded(px(10.))
        .overflow_hidden()
        .border_1()
        .border_color(if selected { p.accent } else { p.border_variant })
        .bg(if selected {
            p.accent.opacity(0.12)
        } else {
            p.surface
        })
        .child(body)
}

/// What a track card shows.
pub(crate) struct TrackSpec {
    pub(crate) id: SharedString,
    pub(crate) name: String,
    /// Its country in words.
    pub(crate) place: String,
    pub(crate) flag: Option<Arc<Image>>,
    pub(crate) photo: Option<Arc<Image>>,
    pub(crate) custom: bool,
    /// A label over the photo's bottom corner, such as the round it is at.
    pub(crate) corner: Option<(String, Hsla)>,
    /// The "Custom" label over the photo's top corner.
    pub(crate) custom_label: Option<String>,
}

/// A track to pick as a card: a photo with labels over it, then its flag, name and country. The caller adds the
/// click, or dims it with a reason.
pub(crate) fn track_card(spec: TrackSpec, chosen: bool, width: f32, p: Palette) -> Stateful<Div> {
    v_flex()
        .id(spec.id)
        .w(px(width))
        .rounded(px(10.))
        .overflow_hidden()
        .border_1()
        .border_color(if chosen { p.accent } else { p.border_variant })
        .bg(if chosen {
            p.accent.opacity(0.14)
        } else {
            p.background
        })
        .child(
            div()
                .relative()
                .child(photo_box(spec.photo, 104., p))
                .children(spec.custom_label.map(|t| {
                    div()
                        .absolute()
                        .top(px(6.))
                        .left(px(6.))
                        .child(pill(t, p.accent, p))
                }))
                .children(
                    spec.corner
                        .map(|(t, c)| div().absolute().bottom(px(6.)).right(px(6.)).child(pill(t, c, p))),
                ),
        )
        .child(
            v_flex()
                .px(px(10.))
                .py(px(8.))
                .gap(px(2.))
                .child(
                    h_flex()
                        .gap(px(7.))
                        .items_center()
                        .child(flag_box(spec.flag, 18., p))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(font_px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .when(spec.custom, |d| d.text_color(p.accent))
                                .child(spec.name),
                        ),
                )
                .child(
                    div()
                        .text_size(font_px(11.))
                        .text_color(p.text_placeholder)
                        .truncate()
                        .child(spec.place),
                ),
        )
}
