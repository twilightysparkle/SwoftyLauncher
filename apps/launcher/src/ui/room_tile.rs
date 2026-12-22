use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, px};
use crate::ui::seat_strip;
use crate::ui::theme::palette;
use crate::ui::{Pill, label};

/// How many tiles at least `min` wide fit side by side in `width`, between one and `most`.
pub(crate) fn fit_columns(width: f32, min: f32, most: u16) -> u16 {
    ((width / min).floor() as u16).clamp(1, most)
}

/// An open room in a lobby's grid: its name and host, a strip of its seats with how many are taken, a few chips, and
/// the way in.
#[derive(IntoElement)]
pub(crate) struct RoomTile {
    id: SharedString,
    title: SharedString,
    note: Option<SharedString>,
    host: Option<AnyElement>,
    seats: Vec<Option<Hsla>>,
    count: SharedString,
    lead: Vec<AnyElement>,
    action: Option<AnyElement>,
    below: Option<AnyElement>,
    nth: usize,
}

impl RoomTile {
    pub(crate) fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            note: None,
            host: None,
            seats: Vec::new(),
            count: SharedString::default(),
            lead: Vec::new(),
            action: None,
            below: None,
            nth: 0,
        }
    }

    /// A short line at the end of the title row, such as where the room's career is.
    pub(crate) fn note(mut self, note: Option<impl Into<SharedString>>) -> Self {
        self.note = note.map(Into::into);
        self
    }

    pub(crate) fn host(mut self, host: impl IntoElement) -> Self {
        self.host = Some(host.into_any_element());
        self
    }

    /// The room's seats, each the colour of the team in it or open, and how they read in words.
    pub(crate) fn seats(mut self, seats: Vec<Option<Hsla>>, count: impl Into<SharedString>) -> Self {
        self.seats = seats;
        self.count = count.into();
        self
    }

    /// A small label at the start of the tile's foot.
    pub(crate) fn chip(self, chip: impl Into<SharedString>) -> Self {
        self.lead(Pill::new(chip))
    }

    /// Something at the start of the tile's foot, before the action.
    pub(crate) fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead.push(lead.into_any_element());
        self
    }

    /// Where the tile stands in its run, so later tiles arrive a beat after earlier ones.
    pub(crate) fn nth(mut self, nth: usize) -> Self {
        self.nth = nth;
        self
    }

    pub(crate) fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for RoomTile {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        let (key, nth) = (SharedString::from(format!("{}-in", self.id)), self.nth);
        v_flex()
            .id(self.id)
            .min_w_0()
            .p(px(16.))
            .gap(px(12.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .hover(move |s| s.border_color(p.text_placeholder))
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_center()
                            .min_w_0()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(font_px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(self.title),
                            )
                            .children(self.note.map(|note| {
                                div()
                                    .flex_shrink_0()
                                    .text_size(font_px(12.))
                                    .text_color(p.text_muted)
                                    .child(note)
                            })),
                    )
                    .children(self.host),
            )
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(seat_strip(&self.seats, p))
                    .child(label(self.count, p)),
            )
            .child(
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .min_w_0()
                    .children(self.lead)
                    .child(div().flex_1())
                    .children(self.action),
            )
            .children(self.below)
            .enter_nth(key, nth, Enter::RISE)
    }
}
