//! The online pages' shared look: season and year covers with the red slash, banner art, and the page's top line.

use std::sync::{Arc, LazyLock};

use crate::ui::kit::DisplayText;
use crate::ui::scale::px;
use crate::ui::theme::Palette;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

pub(crate) const SLASH: u32 = 0xe10600;

#[derive(Clone, Copy)]
pub(crate) enum Art {
    Multiplayer,
    Coop,
}

pub(crate) fn banner_art(art: Art) -> Arc<Image> {
    static MP: LazyLock<Arc<Image>> =
        LazyLock::new(|| load(include_bytes!("../../../assets/art/multiplayer.webp")));
    static COOP: LazyLock<Arc<Image>> =
        LazyLock::new(|| load(include_bytes!("../../../assets/art/coop.webp")));
    match art {
        Art::Multiplayer => MP.clone(),
        Art::Coop => COOP.clone(),
    }
}

fn load(bytes: &'static [u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Webp, bytes.to_vec()))
}

/// The first four-digit year in `text`, as a season's name carries it.
pub(crate) fn year_of(text: &str) -> Option<String> {
    let b = text.as_bytes();
    (0..b.len().saturating_sub(3)).find_map(|i| {
        let w = &text.get(i..i + 4)?;
        let before = i == 0 || !b[i - 1].is_ascii_digit();
        let after = b.get(i + 4).is_none_or(|c| !c.is_ascii_digit());
        (before
            && after
            && w.bytes().all(|c| c.is_ascii_digit())
            && (w.starts_with("19") || w.starts_with("20")))
        .then(|| (*w).to_owned())
    })
}

pub(crate) fn is_swofty(text: &str) -> bool {
    text.to_ascii_lowercase().contains("swofty")
}

fn slash(color: Hsla) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (x0, y0, w, h) = (b.origin.x, b.origin.y, b.size.width, b.size.height);
            let quad = |a: f32, c: f32, d: f32, e: f32| {
                let mut path = PathBuilder::fill();
                path.move_to(point(x0 + w * a, y0));
                path.line_to(point(x0 + w * c, y0));
                path.line_to(point(x0 + w * d, y0 + h));
                path.line_to(point(x0 + w * e, y0 + h));
                path.close();
                path.build().ok()
            };
            for path in [quad(0.62, 0.80, 0.42, 0.24), quad(0.84, 0.90, 0.64, 0.58)]
                .into_iter()
                .flatten()
            {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .size_full()
}

/// A season's year on its cover: the red slash on a SWOFTY season, blue for a stock one.
pub(crate) fn year_cover(year: &str, swofty: bool, w: f32, h: f32, p: Palette) -> Div {
    let size = (h * 0.46).min(w * 0.42);
    let base = if swofty {
        linear_gradient(
            160.,
            linear_color_stop(hsla(240. / 360., 0.04, 0.2, 1.), 0.),
            linear_color_stop(hsla(240. / 360., 0.06, 0.09, 1.), 1.),
        )
    } else {
        linear_gradient(
            160.,
            linear_color_stop(hsla(236. / 360., 0.34, 0.34, 1.), 0.),
            linear_color_stop(hsla(228. / 360., 0.4, 0.2, 1.), 1.),
        )
    };
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_shrink_0()
        .overflow_hidden()
        .rounded(px((h * 0.12).clamp(4., 8.)))
        .bg(base)
        .when(swofty, |d| d.child(slash(rgb(SLASH).into())))
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .display(size)
                .text_color(p.text)
                .child(year.to_owned()),
        )
}

/// A page's title in display type with room for its controls after it.
pub(crate) fn head_row(title: impl Into<SharedString>) -> Div {
    h_flex()
        .w_full()
        .flex_shrink_0()
        .items_center()
        .gap(px(12.))
        .pb(px(16.))
        .child(
            div()
                .display(36.)
                .whitespace_nowrap()
                .mr(px(8.))
                .child(title.into()),
        )
}

/// [`head_row`] across a whole page, with the page's side gutters.
pub(crate) fn top_line(title: impl Into<SharedString>) -> Div {
    head_row(title).px(px(28.)).pt(px(18.))
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SeasonSort {
    #[default]
    Newest,
    Popular,
    MostTracks,
}
