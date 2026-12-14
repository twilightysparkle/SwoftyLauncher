//! The bottom left of the play bar: the game shown as a stack of cards, its art on top and the next game's card
//! tilted behind it, which opens the game picker.

use std::cell::Cell;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use crate::ui::scale::px;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Side, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_i18n::{tr, trn};

use crate::features::tour::GAME_PICKER;
use crate::shell::Shell;
use crate::ui::theme::Palette;

/// The side of a card in the stack.
const CARD: f32 = 52.;
/// Where a card sits around the front card's centre: its offset and its tilt in degrees.
type Pose = (f32, f32, f32);
/// The back card at rest and fanned out on hover.
const REST: Pose = (6., -6., 8.);
const FAN: Pose = (13., -8., 15.);
/// The room left of the stack at rest, and from the stack to the game's name.
const EDGE: f32 = 12.;
/// The play bar's padding before the game's name.
const NAME_PAD: f32 = 16.;
/// How far the hover highlight reaches past the stack at rest.
const HIGHLIGHT_PAD: f32 = 5.;
/// How far the two cards swing apart halfway through a swap.
const SWING: f32 = 6.;
/// The card drawn at every whole degree from flat to fanned out.
const FRAMES: usize = FAN.2 as usize + 1;
/// A card's picture is this much larger than the card, so a tilted card fits in it.
const ROOM: f32 = 1.34;
/// The card's side in a tilted card's picture, in pixels.
const CARD_PIXELS: u32 = 120;
const FAN_TIME: Duration = Duration::from_millis(220);
const SWAP_TIME: Duration = Duration::from_millis(300);
/// The page and the tabs fading in after the game changes.
const FADE_TIME: Duration = Duration::from_millis(260);
const TICK: Duration = Duration::from_millis(16);
/// How bright the card behind is, and how wide its light rim is in pixels.
const BEHIND: f32 = 0.88;
const RIM: f32 = 2.5;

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
            .bg(p.elevated)
            .border_1()
            .border_color(p.border)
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

/// The picker's stack: each game's card, flat and drawn at each tilt, and its motion: the back card fanning out
/// while the pointer is over it, and the cards swapping when the game changes.
#[derive(Default)]
pub(crate) struct Stack {
    cards: HashMap<GameId, Arc<RenderImage>>,
    tilted: HashMap<GameId, Arc<[Arc<RenderImage>]>>,
    started: Cell<bool>,
    hovered: bool,
    /// How far the back card was fanned out when the pointer last came or went, and when.
    fan_from: f32,
    fan_since: Option<Instant>,
    /// The game on top, the one it replaced and when, and how many times the game changed.
    shown: Cell<Option<GameId>>,
    swap: Cell<Option<(GameId, Instant)>>,
    swaps: Cell<usize>,
    ticking: Cell<bool>,
}

impl Stack {
    fn fan(&self, now: Instant) -> f32 {
        let to = f32::from(u8::from(self.hovered));
        match self.fan_since {
            Some(since) => {
                self.fan_from + (to - self.fan_from) * ease_out_quint()(progress(since, now, FAN_TIME))
            }
            None => to,
        }
    }

    /// The game that was on top while it swaps with the one now on top, and how far along that is.
    fn swapping(&self, now: Instant) -> Option<(GameId, f32)> {
        let (from, since) = self.swap.get()?;
        let t = progress(since, now, SWAP_TIME);
        (t < 1.).then(|| (from, ease_in_out(t)))
    }

    fn moving(&self, now: Instant) -> bool {
        self.swapping(now).is_some() || self.fan_since.is_some_and(|since| now < since + FAN_TIME)
    }

    /// Starts a swap when the game shown is no longer `active`, from the dropdown or anywhere else.
    fn note_game(&self, active: GameId) {
        match self.shown.replace(Some(active)) {
            Some(was) if was != active => {
                self.swap.set(Some((was, Instant::now())));
                self.swaps.set(self.swaps.get() + 1);
            }
            _ => {}
        }
    }
}

/// How far along `time` from `since` it is at `now`, from 0 to 1.
fn progress(since: Instant, now: Instant, time: Duration) -> f32 {
    (now.saturating_duration_since(since).as_secs_f32() / time.as_secs_f32()).min(1.)
}

/// How far a card tilted by `degrees` reaches from its centre, sideways or up and down, with its rounded corners.
fn reach(degrees: f32) -> f32 {
    let (sin, cos) = degrees.abs().to_radians().sin_cos();
    let radius = CARD * 0.21;
    (CARD / 2. - radius) * (sin + cos) + radius
}

/// The stack at rest around the front card's centre: left, top, right and bottom.
fn rest_bounds() -> [f32; 4] {
    let r = reach(REST.2);
    [
        -CARD / 2.,
        (REST.1 - r).min(-CARD / 2.),
        (REST.0 + r).max(CARD / 2.),
        CARD / 2.,
    ]
}

/// The picker's width and height in the play bar, and the front card's centre in it, which puts the stack at rest in
/// the middle of the bar and as far from the window's edge as from the game's name.
fn slot() -> (f32, f32, (f32, f32)) {
    let [left, top, right, bottom] = rest_bounds();
    let height = super::HEIGHT - 1.;
    let width = EDGE + (right - left) + EDGE - NAME_PAD;
    (width, height, (EDGE - left, (height - top - bottom) / 2.))
}

fn mix(a: Pose, b: Pose, t: f32) -> Pose {
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

/// The card coming forward and the one going behind, `t` of the way through a swap with the card behind at `back`:
/// they swing apart, the new one up and right and the old one down and left, and pass halfway.
fn swap_poses(t: f32, back: Pose) -> (Pose, Pose) {
    let swing = SWING * (PI * t).sin();
    let coming = mix(back, (0., 0., 0.), t);
    let going = mix((0., 0., 0.), back, t);
    (
        (coming.0 + swing, coming.1 - swing, coming.2),
        (going.0 - swing, going.1 + swing, going.2),
    )
}

/// The art's bytes to draw the cards from for each game: F1 25's and F1 Manager 2024's own, the Steam art of
/// the others.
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

/// The tilt in degrees of frame `i` of [`FRAMES`].
fn tilt(i: usize) -> f32 {
    FAN.2 * i as f32 / (FRAMES - 1) as f32
}

/// The frame for a card tilted by `degrees`.
fn frame(degrees: f32) -> usize {
    ((degrees / FAN.2 * (FRAMES - 1) as f32).round().max(0.) as usize).min(FRAMES - 1)
}

/// How much a card tilted by `degrees` looks like the one behind: none flat, all from the tilt at rest on.
fn behind(degrees: f32) -> f32 {
    (degrees / REST.2).clamp(0., 1.)
}

/// The card `source` (any size; a square from its middle, nearer the top of a tall one, where the title usually is)
/// with rounded corners, `pixels` wide, in straight RGBA.
fn card(source: &image::RgbaImage, pixels: u32) -> (u32, Vec<u8>) {
    drawn(source, pixels, 1., 0.)
}

/// The card `source` drawn tilted by `degrees` with clear around it, in straight RGBA; the more it tilts towards the
/// rest of the card behind, the darker it is and the lighter its rim.
fn tilted(source: &image::RgbaImage, degrees: f32) -> (u32, Vec<u8>) {
    drawn(source, CARD_PIXELS, ROOM, degrees)
}

fn drawn(source: &image::RgbaImage, pixels: u32, room: f32, degrees: f32) -> (u32, Vec<u8>) {
    let side = source.width().min(source.height());
    let square = image::imageops::crop_imm(
        source,
        (source.width() - side) / 2,
        (source.height() - side) / 4,
        side,
        side,
    )
    .to_image();
    let card = image::imageops::resize(&square, pixels, pixels, image::imageops::FilterType::Triangle);
    let out = (pixels as f32 * room).ceil() as u32;
    let (half_out, half_card) = (out as f32 / 2., pixels as f32 / 2.);
    let radius = pixels as f32 * 0.21;
    let behind = behind(degrees);
    let shade = 1. - (1. - BEHIND) * behind;
    let (sin, cos) = degrees.to_radians().sin_cos();
    let mut bytes = vec![0u8; (out * out * 4) as usize];
    for y in 0..out {
        for x in 0..out {
            let (dx, dy) = (x as f32 + 0.5 - half_out, y as f32 + 0.5 - half_out);
            let (u, v) = (cos * dx + sin * dy, -sin * dx + cos * dy);
            let (qx, qy) = (u.abs() - (half_card - radius), v.abs() - (half_card - radius));
            let edge = (qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.)) - radius;
            let cover = (0.5 - edge).clamp(0., 1.);
            if cover <= 0. {
                continue;
            }
            let rim = (edge + RIM).clamp(0., 1.) * 0.45 * behind;
            let pixel = sample(&card, u + half_card - 0.5, v + half_card - 0.5);
            let at = ((y * out + x) * 4) as usize;
            for c in 0..3 {
                let shaded = pixel[c] * shade;
                bytes[at + c] = (shaded + (255. - shaded) * rim).round() as u8;
            }
            bytes[at + 3] = (pixel[3] * cover).round() as u8;
        }
    }
    (out, bytes)
}

/// Bilinear sample of `card` at (`x`, `y`) in pixels, held to its edge.
fn sample(card: &image::RgbaImage, x: f32, y: f32) -> [f32; 4] {
    let max = (card.width() - 1) as f32;
    let (x, y) = (x.clamp(0., max), y.clamp(0., max));
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(card.width() - 1), (y0 + 1).min(card.height() - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let get = |x, y| card.get_pixel(x, y).0.map(f32::from);
    let (a, b, c, d) = (get(x0, y0), get(x1, y0), get(x0, y1), get(x1, y1));
    std::array::from_fn(|i| {
        let top = a[i] + (b[i] - a[i]) * fx;
        let bottom = c[i] + (d[i] - c[i]) * fx;
        top + (bottom - top) * fy
    })
}

/// A game's card, flat and at each tilt.
type Drawn = (Arc<RenderImage>, Option<Arc<[Arc<RenderImage>]>>);

fn draw(bytes: &[u8], format: image::ImageFormat) -> Option<Drawn> {
    let source = image::load_from_memory_with_format(bytes, format)
        .ok()?
        .into_rgba8();
    let (side, pixels) = card(&source, CARD_PIXELS * 2);
    let front = crate::ui::memory_image::rgba(side, side, &pixels, false)?;
    let frames = (0..FRAMES)
        .map(|i| {
            let (side, pixels) = tilted(&source, tilt(i));
            crate::ui::memory_image::rgba(side, side, &pixels, false)
        })
        .collect();
    Some((front, frames))
}

/// A game in the picker: its id, its art, whether it was found (`None` while looking) and the line saying so.
type Entry = (GameId, Option<ImageSource>, Option<bool>, String);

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

    fn steam_art(&self, game: GameId) -> Option<Arc<Image>> {
        self.games.art.get(&game).cloned().flatten()
    }

    /// Whether `game` was found on this computer, as the picker says it: `None` while still looking.
    fn found_line(&self, game: GameId) -> (Option<bool>, String) {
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

    /// Draws the cards off the UI thread, once.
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
                        .filter_map(|(game, bytes, format)| draw(&bytes, format).map(|d| (game, d)))
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |s, cx| {
                for (game, (card, frames)) in drawn {
                    s.picker.cards.insert(game, card);
                    if let Some(frames) = frames {
                        s.picker.tilted.insert(game, frames);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Keeps the window redrawing while the stack moves.
    fn tick_picker(&self, cx: &mut Context<Self>) {
        if self.picker.ticking.replace(true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let more = this
                    .update(cx, |s, cx| {
                        cx.notify();
                        let more = s.picker.moving(Instant::now());
                        s.picker.ticking.set(more);
                        more
                    })
                    .unwrap_or(false);
                if !more {
                    break;
                }
            }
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

    /// `game`'s card at `pose` around the front card's centre `at`: drawn tilted, else its art flat.
    fn posed(&self, game: GameId, at: (f32, f32), pose: Pose, p: Palette) -> AnyElement {
        let Some(frames) = self.picker.tilted.get(&game) else {
            return art(self.art_of(game), CARD, p)
                .absolute()
                .left(px(at.0 + pose.0 - CARD / 2.))
                .top(px(at.1 + pose.1 - CARD / 2.))
                .when(pose.2 > 0., |d| d.opacity(0.7))
                .into_any_element();
        };
        let side = CARD * ROOM;
        div()
            .absolute()
            .left(px(at.0 + pose.0 - side / 2.))
            .top(px(at.1 + pose.1 - side / 2.))
            .size(px(side))
            .child(img(frames[frame(pose.2)].clone()).size_full())
            .into_any_element()
    }

    /// The cards: the game's on top and the next game's tilted behind, fanning out while the pointer is over them
    /// and swapping places when the game changes.
    fn stack(&self, at: (f32, f32), p: Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let active = self.games.active;
        let offered = self.games.offered();
        let next = offered
            .iter()
            .position(|g| *g == active)
            .map(|i| offered[(i + 1) % offered.len()])
            .filter(|g| *g != active);
        self.draw_cards(cx);
        self.picker.note_game(active);
        if cx.reduce_motion() {
            let (width, height, _) = slot();
            let centre = next.map_or(((width + NAME_PAD) / 2., height / 2.), |_| at);
            return vec![self.posed(active, centre, (0., 0., 0.), p)];
        }
        let now = Instant::now();
        if self.picker.moving(now) {
            self.tick_picker(cx);
        }
        let Some(next) = next else {
            let (width, height, _) = slot();
            let centre = ((width + NAME_PAD) / 2., height / 2.);
            return vec![self.posed(active, centre, (0., 0., 0.), p)];
        };
        let back = mix(REST, FAN, self.picker.fan(now));
        let swap = self
            .picker
            .swapping(now)
            .filter(|_| self.picker.tilted.contains_key(&active));
        if let Some((was, t)) = swap {
            let (coming, going) = swap_poses(t, back);
            let coming = self.posed(active, at, coming, p);
            let going = self.posed(was, at, going, p);
            return if t < 0.5 {
                vec![coming, going]
            } else {
                vec![going, coming]
            };
        }
        let front = div()
            .absolute()
            .left(px(at.0 - CARD / 2.))
            .top(px(at.1 - CARD / 2.))
            .rounded(px(CARD * 0.21))
            .shadow_md()
            .child(art(self.art_of(active), CARD, p));
        vec![self.posed(next, at, back, p), front.into_any_element()]
    }

    pub(super) fn game_picker(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let active = self.games.active;
        let shell = cx.entity().downgrade();
        let entries: Vec<Entry> = self
            .games
            .offered()
            .into_iter()
            .map(|g| {
                let (found, line) = self.found_line(g);
                (g, self.art_of(g), found, line)
            })
            .collect();
        let (width, height, at) = slot();
        let [left, top, right, bottom] = rest_bounds();
        let highlight = (
            right - left + 2. * HIGHLIGHT_PAD,
            (bottom - top + 2. * HIGHLIGHT_PAD).min(height - 8.),
        );
        let button = Button::new("game-picker")
            .ghost()
            .w(px(highlight.0))
            .h(px(highlight.1))
            .rounded(px(14.))
            .tooltip(tr("Pick the game"))
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |mut menu, _, _| {
                menu = menu.min_w(px(300.)).check_side(Side::Right).label(tr("Game"));
                for (game, image, found, line) in &entries {
                    let (game, image, found, line) = (*game, image.clone(), *found, line.clone());
                    let shell = shell.clone();
                    menu = menu.item(
                        PopupMenuItem::element(move |_, _| {
                            let colour = match found {
                                Some(true) => p.success,
                                Some(false) => p.text_placeholder,
                                None => p.text_muted,
                            };
                            h_flex()
                                .w_full()
                                .gap(px(12.))
                                .py(px(4.))
                                .child(art(image.clone(), 40., p))
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(game.info().name),
                                        )
                                        .child(
                                            h_flex()
                                                .gap(px(6.))
                                                .text_size(px(12.))
                                                .text_color(colour)
                                                .child(div().size(px(6.)).rounded_full().bg(colour))
                                                .child(line.clone()),
                                        ),
                                )
                        })
                        .checked(game == active)
                        .on_click(move |_, window, cx| {
                            shell.update(cx, |s, cx| s.pick_game(game, window, cx)).ok();
                        }),
                    );
                }
                menu
            });
        div()
            .id("game-picker-slot")
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h(px(height))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                let stack = &mut this.picker;
                if stack.hovered != *hovered {
                    let now = Instant::now();
                    stack.fan_from = stack.fan(now);
                    stack.fan_since = Some(now);
                    stack.hovered = *hovered;
                    this.tick_picker(cx);
                    cx.notify();
                }
            }))
            .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                if ev.button == MouseButton::Left {
                    this.tour_target_pressed(GAME_PICKER.target, window, cx);
                }
            }))
            .child(
                div()
                    .absolute()
                    .left(px(EDGE - HIGHLIGHT_PAD))
                    .top(px((height - highlight.1) / 2.))
                    .child(button),
            )
            .children(self.stack(at, p, cx))
            .child(self.tours.target(GAME_PICKER.target))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BEHIND, CARD_PIXELS, EDGE, F1_25_ART, F1_MANAGER_24_ART, FAN, FRAMES, NAME_PAD, Pose, REST, ROOM,
        card, frame, mix, reach, rest_bounds, slot, sources, swap_poses, tilt, tilted,
    };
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
    fn the_frames_go_from_flat_to_fanned_out_and_rest_has_its_own() {
        assert_eq!(tilt(0), 0.);
        assert_eq!(tilt(FRAMES - 1), FAN.2);
        assert!((1..FRAMES).all(|i| tilt(i) > tilt(i - 1)));
        assert_eq!(tilt(frame(REST.2)), REST.2);
        assert_eq!(frame(-1.), 0);
        assert_eq!(frame(FAN.2 + 5.), FRAMES - 1);
    }

    /// The box a card at `pose` covers in the picker, with the front card's centre at `at`.
    fn covers(at: (f32, f32), pose: Pose) -> [f32; 4] {
        let r = reach(pose.2);
        [
            at.0 + pose.0 - r,
            at.1 + pose.1 - r,
            at.0 + pose.0 + r,
            at.1 + pose.1 + r,
        ]
    }

    #[test]
    fn the_stack_at_rest_sits_in_the_middle_of_the_bar_as_far_from_the_edge_as_from_the_name() {
        let (width, height, at) = slot();
        let [left, top, right, bottom] = rest_bounds();
        let (left, top, right, bottom) = (at.0 + left, at.1 + top, at.0 + right, at.1 + bottom);
        assert!((top - (height - bottom)).abs() < 0.01);
        assert!((left - EDGE).abs() < 0.01);
        assert!((width + NAME_PAD - right - EDGE).abs() < 0.01);
        assert!(bottom - top > 0.8 * height, "the stack fills most of the bar");
    }

    #[test]
    fn no_card_leaves_the_bar_or_reaches_the_name_at_rest_fanned_out_or_swapping() {
        let (width, height, at) = slot();
        let inside = |pose: Pose| {
            let [l, t, r, b] = covers(at, pose);
            l >= 0. && t >= 0. && r <= width + NAME_PAD && b <= height
        };
        for f in 0..=10 {
            let back = mix(REST, FAN, f as f32 / 10.);
            assert!(inside(back), "back card at {back:?}");
            for s in 0..=20 {
                let (coming, going) = swap_poses(s as f32 / 20., back);
                assert!(inside(coming) && inside(going), "swap at {s}/20 with {back:?}");
            }
        }
    }

    #[test]
    fn a_swap_brings_the_back_card_forward_and_sends_the_front_one_behind() {
        let (coming, going) = swap_poses(0., REST);
        assert_eq!((coming, going), (REST, (0., 0., 0.)));
        let (coming, going) = swap_poses(1., REST);
        assert!((coming.0.abs() + coming.1.abs() + coming.2.abs()) < 1e-4);
        assert!((going.0 - REST.0).abs() < 1e-4 && (going.1 - REST.1).abs() < 1e-4 && going.2 == REST.2);
        let (coming, going) = swap_poses(0.5, REST);
        assert!(
            coming.0 > going.0 && coming.1 < going.1,
            "halfway they swing apart"
        );
    }

    #[test]
    fn a_flat_frame_is_not_darkened() {
        let source = image::RgbaImage::from_pixel(100, 100, image::Rgba([200, 100, 50, 255]));
        let (side, pixels) = tilted(&source, 0.);
        let middle = &pixels[(((side / 2) * side + side / 2) * 4) as usize..][..4];
        assert_eq!(middle, [200, 100, 50, 255]);
    }

    #[test]
    fn a_tilted_card_is_clear_in_its_corners_and_solid_in_the_middle() {
        let source = image::RgbaImage::from_pixel(300, 200, image::Rgba([200, 100, 50, 255]));
        let (side, pixels) = tilted(&source, 12.);
        assert_eq!(side, (CARD_PIXELS as f32 * ROOM).ceil() as u32);
        assert_eq!(pixels.len(), (side * side * 4) as usize);
        let at = |x: u32, y: u32| &pixels[((y * side + x) * 4) as usize..][..4];
        assert_eq!(at(0, 0)[3], 0);
        assert_eq!(at(side - 1, side - 1)[3], 0);
        let middle = at(side / 2, side / 2);
        assert_eq!(middle[3], 255);
        assert_eq!(middle[0], (200. * BEHIND).round() as u8);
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
}
