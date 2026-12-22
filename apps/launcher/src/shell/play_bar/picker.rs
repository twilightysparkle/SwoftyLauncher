//! Each game's art: its card with rounded corners for the launch control, and a blurred wash of it for its card in
//! the game switcher, drawn once off the UI thread. And the fade of the page when the game changes.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use crate::ui::scale::px;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_i18n::{tr, trn};

use crate::shell::Shell;
use crate::ui::theme::Palette;

/// The card's side in pixels.
const CARD_PIXELS: u32 = 240;
/// The switcher card's wash in pixels, and how much it is blurred and saturated.
const WASH: (u32, u32) = (200, 42);
const WASH_BLUR: f32 = 5.;
const WASH_SATURATE: f32 = 1.4;
/// The page and the tabs fading in after the game changes.
const FADE_TIME: Duration = Duration::from_millis(260);

const F1_25_ART: &[u8] = include_bytes!("../../../assets/f1-25.png");
const F1_MANAGER_24_ART: &[u8] = include_bytes!("../../../assets/f1-manager-24.png");

/// A game's art, `image` from [`Shell::art_of`], else a tile.
pub(crate) fn art(image: Option<ImageSource>, size: f32, p: Palette) -> Div {
    match image {
        Some(image) => div()
            .w(px(size))
            .h(px(size))
            .flex_shrink_0()
            .overflow_hidden()
            .child(
                img(image)
                    .size_full()
                    .rounded(px(size * 0.21))
                    .object_fit(ObjectFit::Cover),
            ),
        None => div()
            .w(px(size))
            .h(px(size))
            .flex_shrink_0()
            .rounded(px(size * 0.21))
            .bg(p.hover)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Gamepad2)
                    .size(px(size * 0.45))
                    .text_color(p.text_muted),
            ),
    }
}

/// Each game's drawn art and the count of game changes the page fades on.
#[derive(Default)]
pub(crate) struct Stack {
    cards: HashMap<GameId, Arc<RenderImage>>,
    washes: HashMap<GameId, Arc<RenderImage>>,
    started: Cell<bool>,
    shown: Cell<Option<GameId>>,
    swaps: Cell<usize>,
}

impl Stack {
    /// Counts a change when the game shown is no longer `active`.
    fn note_game(&self, active: GameId) {
        if let Some(was) = self.shown.replace(Some(active))
            && was != active
        {
            self.swaps.set(self.swaps.get() + 1);
        }
    }
}

/// The art's bytes to draw from for each game: F1 25's and F1 Manager 2024's own, the Steam art of the others.
fn sources(games: &[(GameId, Option<Arc<Image>>)]) -> Vec<(GameId, Vec<u8>, image::ImageFormat)> {
    games
        .iter()
        .filter_map(|(game, art)| match (game, art) {
            (GameId::F1_25, _) => Some((*game, F1_25_ART.to_vec(), image::ImageFormat::Png)),
            (GameId::F1Manager24, _) => Some((*game, F1_MANAGER_24_ART.to_vec(), image::ImageFormat::Png)),
            (_, Some(art)) => {
                let format = match art.format() {
                    ImageFormat::Png => image::ImageFormat::Png,
                    ImageFormat::Jpeg => image::ImageFormat::Jpeg,
                    _ => return None,
                };
                Some((*game, art.bytes().to_vec(), format))
            }
            (_, None) => None,
        })
        .collect()
}

/// The middle square of `source`, nearer the top of tall art where the title usually is.
fn square(source: &image::RgbaImage) -> image::RgbaImage {
    let side = source.width().min(source.height());
    image::imageops::crop_imm(
        source,
        (source.width() - side) / 2,
        (source.height() - side) / 4,
        side,
        side,
    )
    .to_image()
}

/// The card `source` with rounded corners, `pixels` wide, in straight RGBA.
fn card(source: &image::RgbaImage, pixels: u32) -> (u32, Vec<u8>) {
    let card = image::imageops::resize(
        &square(source),
        pixels,
        pixels,
        image::imageops::FilterType::Triangle,
    );
    let half = pixels as f32 / 2.;
    let radius = pixels as f32 * 0.21;
    let mut bytes = card.into_raw();
    for y in 0..pixels {
        for x in 0..pixels {
            let (dx, dy) = (x as f32 + 0.5 - half, y as f32 + 0.5 - half);
            let (qx, qy) = (dx.abs() - (half - radius), dy.abs() - (half - radius));
            let edge = (qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.)) - radius;
            let cover = (0.5 - edge).clamp(0., 1.);
            let at = ((y * pixels + x) * 4 + 3) as usize;
            bytes[at] = (f32::from(bytes[at]) * cover).round() as u8;
        }
    }
    (pixels, bytes)
}

/// A soft, saturated wash of `source` the shape of a card in the switcher.
fn wash(source: &image::RgbaImage) -> (u32, u32, Vec<u8>) {
    let (w, h) = WASH;
    let side = square(source);
    let band = image::imageops::crop_imm(
        &side,
        0,
        side.height() / 3,
        side.width(),
        (side.width() * h / w).max(1).min(side.height()),
    )
    .to_image();
    let small = image::imageops::resize(&band, w, h, image::imageops::FilterType::Triangle);
    let mut soft = image::imageops::blur(&small, WASH_BLUR);
    for pixel in soft.pixels_mut() {
        let [r, g, b, _] = pixel.0.map(f32::from);
        let grey = 0.299 * r + 0.587 * g + 0.114 * b;
        let lift = |c: f32| (grey + (c - grey) * WASH_SATURATE).clamp(0., 255.).round() as u8;
        pixel.0 = [lift(r), lift(g), lift(b), 255];
    }
    (w, h, soft.into_raw())
}

/// A game's card and its wash.
type Drawn = (Option<Arc<RenderImage>>, Option<Arc<RenderImage>>);

fn draw(bytes: &[u8], format: image::ImageFormat) -> Drawn {
    let Some(source) = image::load_from_memory_with_format(bytes, format)
        .ok()
        .map(|i| i.into_rgba8())
    else {
        return (None, None);
    };
    let (side, pixels) = card(&source, CARD_PIXELS);
    let front = crate::ui::memory_image::rgba(side, side, &pixels, false);
    let (w, h, pixels) = wash(&source);
    let wash = crate::ui::memory_image::rgba(w, h, &pixels, false);
    (front, wash)
}

impl Shell {
    /// The art for `game`: its card once drawn, else F1 25's or F1 Manager 2024's own art or Steam's library art
    /// for another game.
    pub(crate) fn art_of(&self, game: GameId) -> Option<ImageSource> {
        static F1_25: LazyLock<Arc<Image>> =
            LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, F1_25_ART.to_vec())));
        static F1_MANAGER_24: LazyLock<Arc<Image>> =
            LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, F1_MANAGER_24_ART.to_vec())));
        if let Some(card) = self.picker.cards.get(&game) {
            return Some(ImageSource::Render(card.clone()));
        }
        match game {
            GameId::F1_25 => Some(ImageSource::Image(F1_25.clone())),
            GameId::F1Manager24 => Some(ImageSource::Image(F1_MANAGER_24.clone())),
            _ => self.steam_art(game).map(ImageSource::Image),
        }
    }

    /// The blurred wash of `game`'s art for its card in the switcher, once drawn.
    pub(crate) fn wash_of(&self, game: GameId) -> Option<Arc<RenderImage>> {
        self.picker.washes.get(&game).cloned()
    }

    fn steam_art(&self, game: GameId) -> Option<Arc<Image>> {
        self.games.art.get(&game).cloned().flatten()
    }

    /// Whether `game` was found on this computer, as the switcher says it: `None` while still looking.
    pub(super) fn found_line(&self, game: GameId) -> (Option<bool>, String) {
        let (detected, copies) = match self.games.side_of(game) {
            Some(side) => (side.detected, side.copies.len()),
            None => (self.game.detected, self.game.copies.len()),
        };
        match (detected, copies) {
            (false, _) => (None, tr("Looking for the game…").to_owned()),
            (true, 0) => (Some(false), tr("Not found").to_owned()),
            (true, n) => (Some(true), trn(n, "Found", "Found · {count} copies")),
        }
    }

    /// Draws the cards and washes off the UI thread, once Steam's art is in.
    pub(crate) fn draw_cards(&self, cx: &mut Context<Self>) {
        if self.picker.started.replace(true) {
            return;
        }
        let games: Vec<_> = self
            .games
            .offered()
            .into_iter()
            .map(|g| (g, self.steam_art(g)))
            .collect();
        let sources = sources(&games);
        cx.spawn(async move |this, cx| {
            let drawn = cx
                .background_executor()
                .spawn(async move {
                    sources
                        .into_iter()
                        .map(|(game, bytes, format)| (game, draw(&bytes, format)))
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |s, cx| {
                for (game, (card, wash)) in drawn {
                    if let Some(card) = card {
                        s.picker.cards.insert(game, card);
                    }
                    if let Some(wash) = wash {
                        s.picker.washes.insert(game, wash);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `element` fading in, and sliding up `slide` pixels, after the game changes.
    pub(crate) fn game_fade<E>(&self, id: &'static str, slide: f32, element: E, reduce: bool) -> AnyElement
    where
        E: IntoElement + Styled + 'static,
    {
        self.picker.note_game(self.games.active);
        let swaps = self.picker.swaps.get();
        if swaps == 0 || reduce {
            return element.into_any_element();
        }
        element
            .with_animation(
                (id, swaps),
                Animation::new(FADE_TIME).with_easing(ease_out_quint()),
                move |el, t| el.opacity(0.15 + 0.85 * t).relative().top(px(slide * (1. - t))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{F1_25_ART, F1_MANAGER_24_ART, WASH, card, sources, wash};
    use swofty_core::game::GameId;

    #[test]
    fn f1_25_and_f1_manager_24_draw_their_own_art_and_other_games_need_steam_art() {
        let drawn = sources(&[
            (GameId::F1_25, None),
            (GameId::Overcooked2, None),
            (GameId::F1Manager24, None),
        ]);
        let games: Vec<GameId> = drawn.iter().map(|(g, _, _)| *g).collect();
        assert_eq!(games, [GameId::F1_25, GameId::F1Manager24]);
        assert_eq!(drawn[0].1, F1_25_ART);
        assert_eq!(drawn[1].1, F1_MANAGER_24_ART);
        let art = image::load_from_memory_with_format(F1_MANAGER_24_ART, image::ImageFormat::Png).unwrap();
        assert_eq!((art.width(), art.height()), (256, 256));
    }

    #[test]
    fn a_card_is_a_square_nearer_the_top_of_tall_art_with_its_corners_clear() {
        let source = image::RgbaImage::from_fn(200, 300, |_, y| match y {
            0..25 => image::Rgba([255, 0, 0, 255]),
            225.. => image::Rgba([0, 255, 0, 255]),
            _ => image::Rgba([10, 20, 30, 255]),
        });
        let (side, pixels) = card(&source, 64);
        assert_eq!(side, 64);
        let at = |x: u32, y: u32| &pixels[((y * side + x) * 4) as usize..][..4];
        assert_eq!(at(0, 0)[3], 0);
        for y in [0, 32, 63] {
            assert_eq!(at(32, y), [10, 20, 30, 255]);
        }
    }

    #[test]
    fn a_wash_is_the_switcher_card_shape_and_solid() {
        let source = image::RgbaImage::from_fn(256, 256, |x, _| image::Rgba([x as u8, 80, 200, 255]));
        let (w, h, pixels) = wash(&source);
        assert_eq!((w, h), WASH);
        assert_eq!(pixels.len(), (w * h * 4) as usize);
        assert!(pixels.chunks(4).all(|p| p[3] == 255));
    }
}
