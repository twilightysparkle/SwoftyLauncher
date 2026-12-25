use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::{Palette, palette};

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A team's mark: its logo on a tile, else its first letter on the team's colour.
pub(crate) fn team_mark(
    logo: Option<&Arc<Image>>,
    name: &str,
    colour: Option<Hsla>,
    size: f32,
    p: Palette,
) -> Div {
    let tile = div()
        .size(px(size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(size * 0.22))
        .overflow_hidden();
    match logo {
        Some(logo) => tile
            .bg(p.elevated)
            .border_1()
            .border_color(p.border_variant)
            .child(img(logo.clone()).size(px(size * 0.78))),
        None => {
            let letter: String = name.trim().chars().take(1).flat_map(char::to_uppercase).collect();
            let colour = colour.unwrap_or(p.text_placeholder);
            tile.bg(colour.opacity(0.18))
                .border_1()
                .border_color(colour.opacity(0.45))
                .text_size(font_px(size * 0.42))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colour)
                .child(letter)
        }
    }
}

/// One small block per seat of a room, filled in the colour of the team that has it, empty while it is open.
pub(crate) fn seat_strip(seats: &[Option<Hsla>], p: Palette) -> Div {
    h_flex().gap(px(3.)).children(seats.iter().map(|seat| {
        div()
            .h(px(6.))
            .flex_1()
            .min_w(px(6.))
            .rounded(px(2.))
            .map(|d| match seat {
                Some(colour) => d.bg(*colour),
                None => d.bg(p.border_variant),
            })
    }))
}

/// A team's seat in a room: the team's colour along the top, its mark and name, who manages it and how far they
/// are. An open seat is drawn quieter, faded in its team's colour when it is a known team's.
#[derive(IntoElement)]
pub(crate) struct SeatCard {
    id: SharedString,
    title: SharedString,
    colour: Option<Hsla>,
    logo: Option<Arc<Image>>,
    who: Option<AnyElement>,
    status: Option<(SharedString, Hsla)>,
    action: Option<AnyElement>,
    note: Option<SharedString>,
    open: bool,
    picked: bool,
    muted: bool,
    dense: bool,
    on_click: Option<Click>,
}

impl SeatCard {
    pub(crate) fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            colour: None,
            logo: None,
            who: None,
            status: None,
            action: None,
            note: None,
            open: false,
            picked: false,
            muted: false,
            dense: false,
            on_click: None,
        }
    }

    pub(crate) fn colour(mut self, colour: Option<Hsla>) -> Self {
        self.colour = colour;
        self
    }

    pub(crate) fn logo(mut self, logo: Option<Arc<Image>>) -> Self {
        self.logo = logo;
        self
    }

    pub(crate) fn who(mut self, who: impl IntoElement) -> Self {
        self.who = Some(who.into_any_element());
        self
    }

    pub(crate) fn status(mut self, text: impl Into<SharedString>, colour: Hsla) -> Self {
        self.status = Some((text.into(), colour));
        self
    }

    /// A button under the status.
    pub(crate) fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    /// A quiet line of its own under who manages the team, so their name keeps the whole width.
    pub(crate) fn note(mut self, note: Option<String>) -> Self {
        self.note = note.map(Into::into);
        self
    }

    pub(crate) fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub(crate) fn picked(mut self, picked: bool) -> Self {
        self.picked = picked;
        self
    }

    /// A shorter card: the mark and name on one line in a tighter frame, for a pick from many.
    pub(crate) fn dense(mut self, dense: bool) -> Self {
        self.dense = dense;
        self
    }

    pub(crate) fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    pub(crate) fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for SeatCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        let colour = self.colour.unwrap_or(p.accent);
        let clickable = self.on_click.is_some();
        let known = self.colour.is_some() || self.logo.is_some();
        let (side, pad, name) = match self.dense {
            true => (24., 8., 13.),
            false => (30., 12., 14.),
        };
        let mark = match self.open {
            true if known => div().flex_shrink_0().opacity(0.6).child(team_mark(
                self.logo.as_ref(),
                &self.title,
                self.colour,
                side,
                p,
            )),
            true => div()
                .size(px(side))
                .flex_shrink_0()
                .rounded(px(7.))
                .border_1()
                .border_color(p.border)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::Plus)
                        .size(px(14.))
                        .text_color(p.text_placeholder),
                ),
            false => team_mark(self.logo.as_ref(), &self.title, self.colour, side, p),
        };
        let key = SharedString::from(format!(
            "{}-{}",
            self.id,
            if self.open { "open" } else { "taken" }
        ));
        let dense = self.dense;
        let card = v_flex()
            .id(self.id)
            .min_w_0()
            .rounded(px(8.))
            .overflow_hidden()
            .border_1()
            .border_color(if self.picked { p.accent } else { p.border })
            .map(|d| match self.open {
                true => d.bg(p.background),
                false => d.bg(p.surface),
            })
            .when(self.picked, |d| d.bg(p.selected))
            .when(self.muted, |d| d.opacity(0.5))
            .when(clickable && !self.muted, |d| {
                d.cursor_pointer().hover(move |s| s.border_color(p.accent))
            })
            .child(div().h(px(3.)).w_full().map(|d| match (self.open, self.colour) {
                (true, Some(team)) => d.bg(team.opacity(0.45)),
                (true, None) => d.bg(p.border_variant),
                (false, _) => d.bg(colour),
            }))
            .child(
                v_flex()
                    .p(px(pad))
                    .gap(px(8.))
                    .flex_1()
                    .child(
                        h_flex().gap(px(10.)).items_center().child(mark).child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .when(!self.dense, |d| d.truncate())
                                .text_size(font_px(name))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if self.open { p.text_muted } else { p.text })
                                .child(self.title),
                        ),
                    )
                    .children(self.who.map(|who| h_flex().items_center().min_w_0().child(who)))
                    .children(self.note.map(|note| {
                        div()
                            .text_size(font_px(12.))
                            .line_height(line_px(16.))
                            .text_color(p.text_muted)
                            .child(note)
                    }))
                    .children(self.status.map(|(text, colour)| {
                        div()
                            .text_size(font_px(12.))
                            .line_height(line_px(16.))
                            .text_color(colour)
                            .child(text.clone())
                            .enter(SharedString::from(format!("{key}-status-{text}")), Enter::Fade)
                    }))
                    .children(self.action.map(|a| h_flex().child(a))),
            )
            .when_some(self.on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)));
        match dense {
            true => card.into_any_element(),
            false => card.enter(key, Enter::RISE),
        }
    }
}
