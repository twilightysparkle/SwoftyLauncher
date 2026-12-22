//! Swap tracks, over the Calendar section: pick a round of the season and the track it should be at, a stock track or
//! a custom track of an addon on, see the round before and after, and swap. A custom track the career doesn't race yet
//! goes in with one click on the round it fits best. Save then writes the career after the usual backup.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::swap::{self, Choice, Custom, File, Offer, Round};
use swofty_core::games::f1_manager_24::career::{Career, Cell, View, names};
use swofty_i18n::{tr, trf};

use super::EditAt;
use crate::shell::Shell;
use crate::shell::notices::{Notification, post};
use crate::ui::Callout;
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::Palette;
use crate::ui::{
    Chip, EmptyPanel, RoundSpec, Segmented, TrackSpec, flag_box, photo_box, round_card, track_card,
};

/// Whether a box run has shown the game races a track swapped into a career (run 20261213-033211-career: Bahrain
/// Reverse swapped into round 1 of a sample career, raced live to lap 9); the Calendar offers Swap tracks only then,
/// or with `SWOFTY_SHOW_UNPROVEN` set.
pub(crate) const SWAP_PROVEN: bool = true;

const CARD_W: f32 = 296.;
const LIST_W: f32 = 372.;
const TILE_W: f32 = 212.;
const SIDE_W: f32 = 236.;

pub(crate) fn shown() -> bool {
    SWAP_PROVEN || std::env::var_os("SWOFTY_SHOW_UNPROVEN").is_some()
}

/// A picture of an addon as an image the page can draw, by its file's extension.
pub(crate) fn image(file: &File) -> Option<Arc<Image>> {
    let format = match file.ext.as_str() {
        "svg" => ImageFormat::Svg,
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "webp" => ImageFormat::Webp,
        _ => return None,
    };
    Some(Arc::new(Image::from_bytes(format, file.bytes.clone())))
}

/// A day of the career without its year: `2 Mar`.
fn short_day(day: i64) -> String {
    let shown = names::shown(day);
    shown.split(',').next().unwrap_or(&shown).to_owned()
}

/// The Swap tracks area of the open career.
#[derive(Default)]
pub(crate) struct Swap {
    /// The custom tracks of the addons on, with their flags and photos by their place in the list.
    customs: Vec<Custom>,
    flags: HashMap<usize, Arc<Image>>,
    photos: HashMap<usize, Arc<Image>>,
    offer: Option<Offer>,
    /// The round picked, by RaceID, and the track picked for it, by TrackID.
    round: Option<i64>,
    track: Option<i64>,
    /// Whether the panel adds a round rather than changing one.
    adding: bool,
    /// The free days a new round of the track picked can go on, and the one picked.
    free: Vec<i64>,
    day: Option<i64>,
    /// Whether the round also comes back every season, and the free weeks it could take.
    every: bool,
    weeks: Vec<i64>,
    /// Why no round can be added now: the season has the most rounds it takes.
    locked: Option<String>,
    /// Whether the raw table shows in place of the season.
    pub(crate) table: bool,
}

impl Swap {
    fn set_customs(&mut self, customs: Vec<Custom>) {
        let pictures = |pick: fn(&Custom) -> Option<&File>| {
            customs
                .iter()
                .enumerate()
                .filter_map(|(i, c)| Some((i, image(pick(c)?)?)))
                .collect()
        };
        self.flags = pictures(|c| c.flag.as_ref());
        self.photos = pictures(|c| c.photo.as_ref());
        self.customs = customs;
    }

    /// Reads what the area offers again from `career`, and lets go of a pick it no longer has.
    pub(crate) fn reload(&mut self, career: &Career) {
        self.offer = career.swap_offer(&self.customs).ok();
        let Some(offer) = self.offer.as_ref() else {
            return;
        };
        let round = self.round.and_then(|r| offer.round(r));
        if round.is_none() {
            self.round = None;
        }
        let track = self.track.and_then(|t| offer.choice(t));
        if track.is_none() || round.is_some_and(|r| Some(r.track) == self.track || r.fixed.is_some()) {
            self.track = None;
        }
        self.locked = career.rounds_full().ok().flatten();
        self.read_free(career);
    }

    /// Reads the days a round of the track picked can go on, when it isn't on the calendar, and keeps the day picked
    /// while it is still free.
    fn read_free(&mut self, career: &Career) {
        let adding = self.track.is_some_and(|t| {
            self.offer
                .as_ref()
                .and_then(|o| o.choice(t))
                .is_some_and(|c| c.race.is_none())
        });
        self.free = if adding {
            career.free_days().unwrap_or_default()
        } else {
            Vec::new()
        };
        self.weeks = if adding {
            career.free_weeks().unwrap_or_default()
        } else {
            Vec::new()
        };
        self.day = self
            .day
            .filter(|d| self.free.contains(d))
            .or_else(|| self.free.first().copied());
    }

    /// The week a round on `day` takes every season: the free week nearest its own.
    fn week_for(&self, day: i64) -> Option<i64> {
        let own = names::week(day);
        self.weeks.iter().copied().min_by_key(|w| (w - own).abs())
    }

    /// The flag a round or a track shows: its custom track's own, or its country's.
    fn flag(
        &self,
        custom: Option<usize>,
        country: Option<i64>,
        flags: &HashMap<i64, Arc<Image>>,
    ) -> Option<Arc<Image>> {
        custom
            .and_then(|i| self.flags.get(&i))
            .or_else(|| country.and_then(|c| flags.get(&c)))
            .cloned()
    }

    /// The photo a round or a track shows: its custom track's own, or the stock photo of its slot or base track.
    fn photo(
        &self,
        custom: Option<usize>,
        stock: i64,
        photos: &HashMap<i64, Arc<Image>>,
    ) -> Option<Arc<Image>> {
        custom
            .and_then(|i| self.photos.get(&i))
            .or_else(|| photos.get(&stock))
            .cloned()
    }
}

/// How a track looks on the page: its name, flag and photo.
struct Look {
    name: String,
    flag: Option<Arc<Image>>,
    photo: Option<Arc<Image>>,
    custom: bool,
}

/// What a round's row of the Calendar says: its format, state and weather.
struct Facts {
    sprint: bool,
    state: i64,
    weather: String,
    rain: bool,
    format_open: bool,
}

/// A sky as the game names it, in the player's language.
fn sky(name: &str) -> String {
    match name {
        "Sunny" => tr("Sunny"),
        "Partly cloudy" => tr("Partly cloudy"),
        "Cloudy" => tr("Cloudy"),
        "Light rain" => tr("Light rain"),
        "Rain" => tr("Rain"),
        "Heavy rain" => tr("Heavy rain"),
        other => other,
    }
    .to_owned()
}

fn facts(view: &View, race: i64) -> Option<Facts> {
    let row = view.row(race)?;
    let cell = |key: &str| view.field(key).and_then(|i| row.cells.get(i));
    let state = match cell("state").map(|c| &c.value) {
        Some(Cell::Int(n)) => *n,
        _ => 0,
    };
    let sprint = cell("weekend").is_some_and(|c| c.text.to_lowercase().contains("sprint"));
    let sky_now = cell("weather_r").map(|c| sky(&c.text)).unwrap_or_default();
    let temperature = cell("temp_r").map(|c| c.text.clone()).unwrap_or_default();
    let rain = ["weather_p", "weather_q", "weather_r"]
        .iter()
        .any(|k| matches!(cell(k).map(|c| &c.value), Some(Cell::Int(n)) if *n >= 8));
    Some(Facts {
        sprint,
        state,
        weather: format!("{sky_now} · {temperature}°C"),
        rain,
        format_open: cell("weekend").is_some_and(|c| c.target.is_some()),
    })
}

fn state_name(state: i64) -> String {
    match state {
        0 => tr("Pending"),
        2 => tr("Finished"),
        _ => tr("In progress"),
    }
    .to_owned()
}

impl Shell {
    /// Reads the custom tracks of the addons on, off the UI thread, for the open career's Calendar and the names of
    /// the slots they take.
    pub(crate) fn career_read_customs(&mut self, cx: &mut Context<Self>) {
        if !shown() || self.save_editor.open.is_none() {
            return;
        }
        let root = self.store.root.clone();
        cx.spawn(async move |this, cx| {
            let customs = cx
                .background_executor()
                .spawn(async move { swap::customs(&root) })
                .await;
            this.update(cx, |this, cx| {
                if let Some(open) = this.save_editor.open.as_mut() {
                    if let Some(career) = open.career.as_mut()
                        && let Err(e) = career.name_tracks(&customs)
                    {
                        crate::app::app_log::note(&format!("db editor: custom track names: {e}"));
                    }
                    open.swap.set_customs(customs);
                }
                this.career_reload(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Opens the panel of the round `race`, or closes it when it is open.
    fn career_swap_round(&mut self, race: i64, cx: &mut Context<Self>) {
        if let Some(open) = self.save_editor.open.as_mut() {
            let s = &mut open.swap;
            s.round = (s.round != Some(race)).then_some(race);
            s.adding = false;
            s.track = None;
            s.free.clear();
            cx.notify();
        }
    }

    fn career_swap_pick(&mut self, track: i64, cx: &mut Context<Self>) {
        if let Some(open) = self.save_editor.open.as_mut() {
            open.swap.track = (open.swap.track != Some(track)).then_some(track);
            if let Some(career) = open.career.as_ref() {
                open.swap.day = None;
                open.swap.read_free(career);
            }
            cx.notify();
        }
    }

    fn career_swap_adding(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.save_editor.open.as_mut() {
            let s = &mut open.swap;
            s.adding = !s.adding;
            s.round = None;
            s.track = None;
            s.free.clear();
            cx.notify();
        }
    }

    fn career_swap_every(&mut self, every: bool, cx: &mut Context<Self>) {
        if let Some(open) = self.save_editor.open.as_mut() {
            open.swap.every = every;
            cx.notify();
        }
    }

    fn career_swap_day(&mut self, day: i64, cx: &mut Context<Self>) {
        if let Some(open) = self.save_editor.open.as_mut() {
            open.swap.day = Some(day);
            cx.notify();
        }
    }

    /// Adds `track` to the season as a new round on `day` in the working copy; Save writes it into the career.
    fn career_add_round(&mut self, track: i64, day: i64, every: bool, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let Some(career) = open.career.as_mut() else {
            return;
        };
        let name = open
            .swap
            .offer
            .as_ref()
            .and_then(|o| o.choice(track))
            .map(|c| c.name.clone());
        let week = open.swap.week_for(day).filter(|_| every);
        let added = career
            .add_round(track, day, &open.swap.customs)
            .and_then(|r| match week {
                Some(w) => career
                    .add_to_every_season(track, w, &open.swap.customs)
                    .map(|_| r),
                None => Ok(r),
            });
        match added {
            Ok(_) => {
                open.swap.track = None;
                open.swap.adding = false;
                if let Some(name) = name {
                    post(
                        Notification::success(trf!(
                            "{track} is now a round on {date}.",
                            track = name,
                            date = names::shown(day)
                        )),
                        cx,
                    );
                }
            }
            Err(e) => post(Notification::warning(e.to_string()), cx),
        }
        self.career_reload(cx);
    }

    fn career_remove_round(&mut self, race: i64, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let Some(career) = open.career.as_mut() else {
            return;
        };
        match career.remove_round(race) {
            Ok(_) => {
                open.swap.round = None;
                open.swap.track = None;
                post(Notification::success(tr("The round is off the calendar.")), cx);
            }
            Err(e) => post(
                Notification::warning(trf!(
                    "This round can't come off: {reason}.",
                    reason = e.to_string()
                )),
                cx,
            ),
        }
        self.career_reload(cx);
    }

    pub(super) fn career_season_table(&mut self, table: bool, cx: &mut Context<Self>) {
        if let Some(open) = self.save_editor.open.as_mut() {
            open.swap.table = table;
            cx.notify();
        }
    }

    /// Puts `track` on the round `race` in the working copy; Save writes it into the career.
    fn career_swap_apply(&mut self, race: i64, track: i64, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let Some(career) = open.career.as_mut() else {
            return;
        };
        let name = open
            .swap
            .offer
            .as_ref()
            .and_then(|o| Some((o.round(race)?.round, o.choice(track)?.name.clone())));
        match career.swap_track(race, track, &open.swap.customs) {
            Ok(_) => {
                open.swap.track = None;
                if let Some((round, name)) = name {
                    post(
                        Notification::success(trf!(
                            "Round {round} is now at {track}.",
                            round = round,
                            track = name
                        )),
                        cx,
                    );
                }
            }
            Err(e) => post(Notification::warning(e.to_string()), cx),
        }
        self.career_reload(cx);
    }

    fn career_swap_look(&self, custom: Option<usize>, country: Option<i64>, photo: i64, name: &str) -> Look {
        let open = self.save_editor.open.as_ref();
        let swap = open.map(|o| &o.swap);
        let pictures = open.map(|o| &o.pictures);
        Look {
            name: name.to_owned(),
            flag: swap
                .zip(pictures)
                .and_then(|(s, pi)| s.flag(custom, country, &pi.flags)),
            photo: swap
                .zip(pictures)
                .and_then(|(s, pi)| s.photo(custom, photo, &pi.tracks)),
            custom: custom.is_some(),
        }
    }

    fn career_set_cell(&mut self, race: i64, field: &'static str, label: String, cx: &mut Context<Self>) {
        self.career_edit(
            EditAt::Field {
                section: "calendar",
                row: race,
                field: field.to_owned(),
            },
            label,
            cx,
        );
    }

    /// The Calendar as a season: every round as a card, and the panel of the round picked beside them.
    pub(super) fn career_season(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let rows = self
            .save_editor
            .open
            .as_ref()
            .and_then(|o| o.view.as_ref())
            .map_or(0, |v| v.rows.len());
        let bar = self.career_section_bar(rows, rows, p, cx);
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        let (Some(offer), Some(view)) = (open.swap.offer.as_ref(), open.view.as_ref()) else {
            return v_flex().size_full().child(bar).into_any_element();
        };
        let picked = open.swap.round.and_then(|r| offer.round(r));
        let adding = open.swap.adding;
        let unbacked: Vec<AnyElement> = offer
            .unbacked
            .iter()
            .filter_map(|race| offer.round(*race))
            .map(|r| {
                Callout::warning(trf!(
                    "Round {round} is at the {track} slot, which no track addon on fills, so the game has no track to race there. Turn the track's addon on in Library, or swap the round to another track.",
                    round = r.round,
                    track = r.name
                ))
                .into_any_element()
            })
            .collect();
        let ready: Vec<String> = offer
            .prompts
            .iter()
            .filter_map(|pr| open.swap.customs.get(pr.custom).map(|c| c.track.name.clone()))
            .collect();
        let hint = (!ready.is_empty() && picked.is_none() && !adding).then(|| {
            div().flex_1().text_size(font_px(12.)).text_color(p.accent).child(trf!(
                "Custom tracks ready: {tracks}. Pick a round to put one in its place, or choose Add a round.",
                tracks = ready.join(", ")
            ))
        });
        let compact = picked.is_some() || adding;
        let cards: Vec<AnyElement> = offer
            .rounds
            .iter()
            .filter_map(|r| Some(self.career_season_card(r, &facts(view, r.race)?, compact, p, cx)))
            .collect();
        let list = match compact {
            true => v_flex().gap(px(6.)).w(px(LIST_W)).flex_shrink_0().children(cards),
            false => h_flex().flex_wrap().gap(px(12.)).items_start().children(cards),
        };
        let list = div()
            .id("career-season-list")
            .when(compact, |d| d.w(px(LIST_W + 12.)).flex_shrink_0())
            .when(!compact, |d| d.flex_1())
            .min_h_0()
            .h_full()
            .overflow_y_scroll()
            .pr(px(12.))
            .child(list);
        let panel = match (picked, adding) {
            (Some(r), _) => Some(self.career_season_panel(offer, view, Some(r), p, cx)),
            (None, true) => Some(self.career_season_panel(offer, view, None, p, cx)),
            _ => None,
        };
        let add_button = Button::new("career-season-add")
            .tap_sm()
            .icon(IconName::Plus)
            .label(tr("Add a round"))
            .when(adding, |b| b.primary())
            .when(!adding, |b| b.ghost())
            .on_click(cx.listener(|this, _, _, cx| this.career_swap_adding(cx)));
        let top = h_flex()
            .pb(px(10.))
            .gap(px(12.))
            .items_center()
            .children(hint)
            .child(div().flex_1().min_w_0())
            .child(add_button);
        v_flex()
            .size_full()
            .child(bar)
            .children(unbacked)
            .child(top)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(12.))
                    .items_start()
                    .child(list)
                    .children(panel),
            )
            .into_any_element()
    }

    fn career_season_card(
        &self,
        r: &Round,
        f: &Facts,
        compact: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.career_swap_look(r.custom, r.country, r.photo, &r.name);
        let selected = self.save_editor.open.as_ref().and_then(|o| o.swap.round) == Some(r.race);
        let done = f.state == 2;
        let race = r.race;
        let mut chips = vec![
            match f.sprint {
                true => (tr("Sprint").to_owned(), p.accent),
                false => (tr("Normal").to_owned(), p.text_muted.opacity(0.7)),
            },
            (
                state_name(f.state),
                match f.state {
                    0 => p.success.opacity(0.8),
                    2 => p.text_muted.opacity(0.7),
                    _ => p.warning,
                },
            ),
        ];
        if look.custom {
            chips.push((tr("Custom").to_owned(), p.accent));
        }
        let spec = RoundSpec {
            id: SharedString::from(format!("career-season-round-{race}")),
            when: trf!("R{round} · {date}", round = r.round, date = short_day(r.day)),
            name: look.name,
            flag: look.flag,
            photo: look.photo,
            custom: look.custom,
            chips,
            weather: Some((f.rain, f.weather.clone())),
            lock: r.fixed.clone().filter(|_| done),
        };
        let card = round_card(spec, compact, selected, CARD_W, p);
        match done {
            true => card
                .opacity(0.5)
                .when_some(r.fixed.clone(), |d, why| {
                    d.tooltip(move |window, cx| Tooltip::new(why.clone()).build(window, cx))
                })
                .into_any_element(),
            false => card
                .cursor_pointer()
                .hover(move |s| s.border_color(p.accent.opacity(0.6)))
                .on_click(cx.listener(move |this, _, _, cx| this.career_swap_round(race, cx)))
                .into_any_element(),
        }
    }

    fn career_panel_heading(&self, text: String, p: Palette) -> Div {
        div()
            .pt(px(4.))
            .text_size(font_px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.text_placeholder)
            .child(text.to_uppercase())
    }

    /// The panel of one round: its track, its weekend format and its weather in one place.
    fn career_season_panel(
        &self,
        offer: &Offer,
        view: &View,
        round: Option<&Round>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match round {
            Some(round) => self.career_round_panel(offer, view, round, p, cx),
            None => v_flex()
                .id("career-season-panel")
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .p(px(16.))
                .gap(px(12.))
                .rounded(px(12.))
                .border_1()
                .border_color(p.border_variant)
                .bg(p.surface)
                .child(
                    h_flex()
                        .gap(px(12.))
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .text_size(font_px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tr("Add a round")),
                        )
                        .child(
                            Button::new("career-season-close")
                                .ghost()
                                .tap_sm()
                                .icon(IconName::X)
                                .on_click(cx.listener(|this, _, _, cx| this.career_swap_adding(cx))),
                        ),
                )
                .child(self.career_season_picker(offer, None, p, cx))
                .into_any_element(),
        }
    }

    fn career_round_panel(
        &self,
        offer: &Offer,
        view: &View,
        round: &Round,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.career_swap_look(round.custom, round.country, round.photo, &round.name);
        let race = round.race;
        let f = facts(view, race);
        let row = view.row(race);
        let shell = cx.entity().downgrade();
        let header = h_flex()
            .gap(px(12.))
            .items_center()
            .child(flag_box(look.flag.clone(), 24., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .child(trf!(
                                "Round {round} · {date}",
                                round = round.round,
                                date = names::shown(round.day)
                            )),
                    )
                    .child(
                        div()
                            .text_size(font_px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .when(look.custom, |d| d.text_color(p.accent))
                            .child(look.name.clone()),
                    ),
            )
            .when(self.save_editor.editable(), |d| {
                d.child(
                    Button::new("career-season-take-off")
                        .ghost()
                        .tap_sm()
                        .label(tr("Take off"))
                        .tooltip(tr("Takes this round off the calendar if it hasn't started"))
                        .on_click(cx.listener(move |this, _, _, cx| this.career_remove_round(race, cx))),
                )
            })
            .child(
                Button::new("career-season-close")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::X)
                    .on_click(cx.listener(move |this, _, _, cx| this.career_swap_round(race, cx))),
            );
        let editable = self.save_editor.editable();
        let format_open = f.as_ref().is_some_and(|f| f.format_open) && editable;
        let format_choices: Vec<(i64, String)> = view
            .field("weekend")
            .and_then(|i| view.fields[i].choices.clone())
            .unwrap_or_default();
        let format_now = row
            .and_then(|r| view.field("weekend").and_then(|i| r.cells.get(i)))
            .and_then(|c| match c.value {
                Cell::Int(n) => Some(n),
                _ => None,
            });
        let mut format = Segmented::new("career-season-format", p);
        for (value, label) in &format_choices {
            let (shell, sent) = (shell.clone(), label.clone());
            let shown = match label.to_lowercase().as_str() {
                "sprint" => tr("Sprint").to_owned(),
                "normal" => tr("Normal").to_owned(),
                _ => label.clone(),
            };
            format = format.item(shown, format_now == Some(*value), move |_, cx| {
                if format_open {
                    shell
                        .update(cx, |this, cx| {
                            this.career_set_cell(race, "weekend", sent.clone(), cx)
                        })
                        .ok();
                }
            });
        }
        let format_note = match (&f, format_open) {
            (Some(_), false) => Some(tr("Formats are fixed once the season's first race starts.")),
            _ => None,
        };
        let weather_rows: Vec<AnyElement> = [
            ("weather_p", "temp_p", tr("Practice")),
            ("weather_q", "temp_q", tr("Qualifying")),
            ("weather_r", "temp_r", tr("Race")),
        ]
        .into_iter()
        .map(|(key, temp, label)| {
            let idx = view.field(key);
            let now = idx.and_then(|i| row.and_then(|r| r.cells.get(i)));
            let open_cell = now.is_some_and(|c| c.target.is_some()) && editable;
            let choices = idx
                .and_then(|i| view.fields[i].choices.clone())
                .unwrap_or_default();
            let degrees = view
                .field(temp)
                .and_then(|i| row.and_then(|r| r.cells.get(i)))
                .map(|c| format!("{}°C", c.text))
                .unwrap_or_default();
            let chips: Vec<AnyElement> = choices
                .into_iter()
                .map(|(value, name)| {
                    let on = matches!(now.map(|c| &c.value), Some(Cell::Int(n)) if *n == value);
                    let shell = shell.clone();
                    let sent = name.clone();
                    Chip::new(format!("career-season-{key}-{value}"), sky(&name))
                        .on(on)
                        .on_click(move |_, _, cx| {
                            if open_cell {
                                shell
                                    .update(cx, |this, cx| this.career_set_cell(race, key, sent.clone(), cx))
                                    .ok();
                            }
                        })
                        .into_any_element()
                })
                .collect();
            v_flex()
                .gap(px(5.))
                .child(
                    h_flex()
                        .child(
                            div()
                                .flex_1()
                                .text_size(font_px(12.))
                                .text_color(p.text_muted)
                                .child(label),
                        )
                        .child(
                            div()
                                .text_size(font_px(12.))
                                .text_color(p.text_muted)
                                .child(degrees),
                        ),
                )
                .child(h_flex().flex_wrap().gap(px(5.)).children(chips))
                .when(!open_cell, |d| d.opacity(0.5))
                .into_any_element()
        })
        .collect();
        let track_open = round.fixed.is_none();
        let track = match track_open {
            true => self.career_season_picker(offer, Some(round), p, cx),
            false => Callout::info(trf!(
                "Its track is fixed: {reason}.",
                reason = round.fixed.clone().unwrap_or_default()
            ))
            .into_any_element(),
        };
        v_flex()
            .id("career-season-panel")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .p(px(16.))
            .gap(px(12.))
            .rounded(px(12.))
            .border_1()
            .border_color(p.border_variant)
            .bg(p.surface)
            .child(header)
            .child(
                h_flex()
                    .gap(px(24.))
                    .items_start()
                    .child(
                        v_flex()
                            .w(px(300.))
                            .flex_shrink_0()
                            .gap(px(10.))
                            .child(self.career_panel_heading(tr("Weekend format").to_owned(), p))
                            .child(format)
                            .children(
                                format_note
                                    .map(|n| div().text_size(font_px(12.)).text_color(p.text_muted).child(n)),
                            )
                            .child(self.career_panel_heading(tr("Weather").to_owned(), p))
                            .child(v_flex().gap(px(10.)).children(weather_rows)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(10.))
                            .child(self.career_panel_heading(tr("Track").to_owned(), p))
                            .child(track),
                    ),
            )
            .into_any_element()
    }

    /// The tracks a round can take, in a grid grouped as custom tracks, tracks already on the calendar and the
    /// others, filtered by the search above it, and the change the pick makes with the button that applies it.
    fn career_season_picker(
        &self,
        offer: &Offer,
        round: Option<&Round>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        let words = names::terms(self.save_editor.picker.read(cx).value().trim());
        let matches = |c: &Choice| {
            words.is_empty() || names::found(&names::folded(&format!("{} {}", c.name, c.place)), &words)
        };
        let customs: Vec<&Choice> = offer
            .choices
            .iter()
            .filter(|c| c.custom.is_some() && matches(c))
            .collect();
        let calendar: Vec<&Choice> = offer
            .choices
            .iter()
            .filter(|c| round.is_some() && c.custom.is_none() && c.race.is_some() && matches(c))
            .collect();
        let others: Vec<&Choice> = offer
            .choices
            .iter()
            .filter(|c| c.custom.is_none() && c.race.is_none() && matches(c))
            .collect();
        let tiles = |list: &[&Choice], cx: &mut Context<Self>| -> Vec<AnyElement> {
            list.iter()
                .map(|c| self.career_season_tile(offer, c, round, p, cx))
                .collect()
        };
        let group = |title: String, hint: Option<AnyElement>, tiles: Vec<AnyElement>| {
            v_flex()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(font_px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .children(hint)
                .when(!tiles.is_empty(), |d| {
                    d.child(h_flex().flex_wrap().gap(px(10.)).children(tiles))
                })
        };
        let no_addons = open.swap.customs.is_empty();
        let custom_hint = no_addons.then(|| {
            EmptyPanel::new(IconName::Puzzle, tr("No custom tracks yet"))
                .body(tr("Turn track addons on in Library to see them here."))
                .action(
                    Button::new("career-season-library")
                        .primary()
                        .tap_sm()
                        .icon(IconName::Puzzle)
                        .label(tr("Open Library"))
                        .on_click(
                            cx.listener(|this, _, _, cx| this.open_page(crate::shell::Page::Addons, cx)),
                        ),
                )
                .into_any_element()
        });
        let custom_tiles = tiles(&customs, cx);
        let calendar_tiles = tiles(&calendar, cx);
        let other_tiles = tiles(&others, cx);
        let nothing = customs.is_empty() && calendar.is_empty() && others.is_empty();
        let preview = open
            .swap
            .track
            .and_then(|t| offer.choice(t))
            .map(|choice| match round {
                Some(round) => self.career_swap_preview(offer, round, choice, p, cx),
                None => self.career_add_preview(offer, choice, p, cx),
            });
        v_flex()
            .gap(px(14.))
            .child(Input::new(&self.save_editor.picker).tap_sm())
            .children(preview)
            .child(group(
                tr("Your custom tracks").to_owned(),
                custom_hint,
                custom_tiles,
            ))
            .child(
                group(tr("On this calendar").to_owned(), None, calendar_tiles)
                    .when(round.is_none(), |d| d.hidden()),
            )
            .child(group(tr("Other tracks").to_owned(), None, other_tiles))
            .when(nothing, |d| {
                d.child(
                    div()
                        .text_size(font_px(12.))
                        .text_color(p.text_muted)
                        .child(tr("No track matches the search.")),
                )
            })
            .into_any_element()
    }

    fn career_season_tile(
        &self,
        offer: &Offer,
        c: &Choice,
        round: Option<&Round>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.career_swap_look(c.custom, c.country, c.photo, &c.name);
        let chosen = self.save_editor.open.as_ref().and_then(|o| o.swap.track) == Some(c.track);
        let at = c.race.and_then(|race| offer.round(race));
        let here = round.is_some_and(|r| r.track == c.track);
        let locked = self.save_editor.open.as_ref().and_then(|o| o.swap.locked.clone());
        let blocked = match at {
            _ if here => Some(tr("This round's track").to_owned()),
            Some(_) if round.is_none() => Some(tr("Already on this calendar").to_owned()),
            Some(r) => r.fixed.clone(),
            None if round.is_some() => None,
            None => locked.map(|why| trf!("No round can be added: {reason}.", reason = why)),
        };
        let badge = match (look.custom, at) {
            (_, Some(r)) => Some((trf!("R{round}", round = r.round), p.text_muted)),
            (true, None) => Some((tr("Not on the calendar").to_owned(), p.warning)),
            (false, None) => None,
        };
        let track = c.track;
        let card = track_card(
            TrackSpec {
                id: SharedString::from(format!("career-season-track-{track}")),
                name: look.name,
                place: c.place.clone(),
                flag: look.flag,
                photo: look.photo,
                custom: look.custom,
                corner: badge,
                custom_label: look.custom.then(|| tr("Custom").to_owned()),
            },
            chosen,
            TILE_W,
            p,
        );
        match blocked {
            Some(why) => card
                .opacity(0.45)
                .tooltip(move |window, cx| Tooltip::new(why.clone()).build(window, cx))
                .into_any_element(),
            None => card
                .cursor_pointer()
                .hover(move |s| s.border_color(p.accent.opacity(0.6)))
                .on_click(cx.listener(move |this, _, _, cx| this.career_swap_pick(track, cx)))
                .into_any_element(),
        }
    }

    /// The track picked as a new round: its picture, the free days it can go on, and the button that adds it.
    fn career_add_preview(
        &self,
        offer: &Offer,
        choice: &Choice,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        let shell = cx.entity().downgrade();
        let look = self.career_swap_look(choice.custom, choice.country, choice.photo, &choice.name);
        let free = open.swap.free.clone();
        let day = open.swap.day;
        let own_id = choice
            .custom
            .is_some_and(|i| open.swap.customs.get(i).is_some_and(|c| c.slot > 26));
        let every = own_id && open.swap.every;
        let week = day.and_then(|d| open.swap.week_for(d));
        let locked = open.swap.locked.clone();
        let round_no = day.map(|d| offer.rounds.iter().filter(|r| r.day < d).count() as i64 + 1);
        let chips: Vec<AnyElement> = free
            .iter()
            .map(|d| {
                let d = *d;
                let label = short_day(d);
                Chip::new(format!("career-add-day-{d}"), label)
                    .on(Some(d) == day)
                    .on_click(cx.listener(move |this, _, _, cx| this.career_swap_day(d, cx)))
                    .into_any_element()
            })
            .collect();
        let track = choice.track;
        let editable = self.save_editor.editable() && locked.is_none();
        let why = self.save_editor.why_not();
        let line = match (day, round_no) {
            (Some(d), Some(n)) => trf!(
                "Adds {track} as round {round} on {date}. No round is replaced.",
                track = choice.name,
                round = n,
                date = names::shown(d)
            ),
            _ => tr("No free day is left for this track.").to_owned(),
        };
        let line = match (every, week) {
            (true, Some(w)) => format!(
                "{line} {}",
                trf!("It comes back every season in week {week}.", week = w)
            ),
            (true, None) => format!("{line} {}", tr("No week is free to come back in every season.")),
            _ => line,
        };
        let line = match (choice.custom.is_some(), choice.race) {
            (true, None) => format!("{line} {}", tr("The track is put into this career first.")),
            _ => line,
        };
        v_flex()
            .gap(px(10.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.accent.opacity(0.5))
            .bg(p.accent.opacity(0.06))
            .child(
                h_flex()
                    .gap(px(14.))
                    .items_start()
                    .child(
                        div()
                            .w(px(SIDE_W))
                            .flex_shrink_0()
                            .rounded(px(10.))
                            .overflow_hidden()
                            .child(photo_box(look.photo, 110., p)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(8.))
                            .child(
                                h_flex()
                                    .gap(px(8.))
                                    .items_center()
                                    .child(flag_box(look.flag, 21., p))
                                    .child(
                                        div()
                                            .text_size(font_px(15.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .when(look.custom, |d| d.text_color(p.accent))
                                            .child(look.name),
                                    ),
                            )
                            .when(own_id, |d| {
                                d.child(
                                    Segmented::new("career-add-scope", p)
                                        .item(tr("This season only"), !every, {
                                            let shell = shell.clone();
                                            move |_, cx| {
                                                shell
                                                    .update(cx, |this, cx| this.career_swap_every(false, cx))
                                                    .ok();
                                            }
                                        })
                                        .item(tr("Every season"), every, {
                                            let shell = shell.clone();
                                            move |_, cx| {
                                                shell
                                                    .update(cx, |this, cx| this.career_swap_every(true, cx))
                                                    .ok();
                                            }
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .text_size(font_px(12.))
                                    .text_color(p.text_muted)
                                    .child(tr("Pick the day")),
                            )
                            .child(
                                div()
                                    .id("career-add-days")
                                    .max_h(px(110.))
                                    .overflow_y_scroll()
                                    .child(h_flex().flex_wrap().gap(px(5.)).children(chips)),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(
                        Button::new("career-add-apply")
                            .primary()
                            .icon(IconName::Plus)
                            .label(tr("Add round"))
                            .disabled(!editable || day.is_none())
                            .when_some(why, |b, why| b.tooltip(why))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(d) = day {
                                    this.career_add_round(track, d, every, cx);
                                }
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .child(line),
                    ),
            )
            .into_any_element()
    }

    /// The picked round before and after it takes the picked track, and the button that applies it; when the track
    /// is on another round, both rounds as they trade.
    fn career_swap_preview(
        &self,
        offer: &Offer,
        round: &Round,
        choice: &Choice,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let other = choice.race.and_then(|race| offer.round(race));
        let before = self.career_swap_look(round.custom, round.country, round.photo, &round.name);
        let after = self.career_swap_look(choice.custom, choice.country, choice.photo, &choice.name);
        let when = |r: &Round| {
            trf!(
                "Round {round} · {date}",
                round = r.round,
                date = names::shown(r.day)
            )
        };
        let side = |label: String, look: Look| {
            v_flex()
                .w(px(SIDE_W))
                .flex_shrink_0()
                .rounded(px(10.))
                .overflow_hidden()
                .border_1()
                .border_color(p.border_variant)
                .bg(p.background)
                .child(photo_box(look.photo, 96., p))
                .child(
                    v_flex()
                        .px(px(10.))
                        .py(px(8.))
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(font_px(11.))
                                .text_color(p.text_placeholder)
                                .child(label),
                        )
                        .child(
                            h_flex()
                                .gap(px(7.))
                                .items_center()
                                .child(flag_box(look.flag, 21., p))
                                .child(
                                    div()
                                        .min_w_0()
                                        .text_size(font_px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .when(look.custom, |d| d.text_color(p.accent))
                                        .child(look.name),
                                ),
                        ),
                )
        };
        let arrow = || {
            Icon::new(IconName::ArrowRight)
                .size(px(20.))
                .flex_shrink_0()
                .text_color(p.text_muted)
        };
        let pair = |label: String, from: Look, to: Look| {
            h_flex()
                .gap(px(12.))
                .items_center()
                .child(side(label.clone(), from))
                .child(arrow())
                .child(side(label, to))
        };
        let mut pairs = vec![pair(when(round), before, after)];
        let (what, action) = match other {
            Some(o) => {
                let from = self.career_swap_look(choice.custom, choice.country, choice.photo, &choice.name);
                let to = self.career_swap_look(round.custom, round.country, round.photo, &round.name);
                pairs.push(pair(when(o), from, to));
                (
                    trf!(
                        "Rounds {a} and {b} trade tracks, each with its weather. Both keep their dates and formats.",
                        a = round.round.min(o.round),
                        b = round.round.max(o.round)
                    ),
                    tr("Swap"),
                )
            }
            None if choice.custom.is_some() => (
                trf!(
                    "Puts {track} into this career, then on round {round}, which keeps its date and format. No round is added.",
                    track = choice.name,
                    round = round.round
                ),
                tr("Put in"),
            ),
            None => (
                trf!(
                    "Round {round} keeps its date and format and takes the weather {track} usually has.",
                    round = round.round,
                    track = choice.name
                ),
                tr("Replace"),
            ),
        };
        let (race, track) = (round.race, choice.track);
        let editable = self.save_editor.editable();
        let why = self.save_editor.why_not();
        v_flex()
            .gap(px(10.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.accent.opacity(0.5))
            .bg(p.accent.opacity(0.06))
            .child(
                h_flex()
                    .id("career-swap-preview")
                    .gap(px(18.))
                    .items_center()
                    .overflow_x_scroll()
                    .children(pairs),
            )
            .child(
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(
                        Button::new("career-swap-apply")
                            .primary()
                            .icon(IconName::ArrowRightLeft)
                            .label(action)
                            .disabled(!editable)
                            .when_some(why, |b, why| b.tooltip(why))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.career_swap_apply(race, track, cx)),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .child(what),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn an_addon_picture_is_drawn_by_its_extension() {
        let file = |ext: &str| File {
            bytes: b"<svg/>".to_vec(),
            ext: ext.into(),
        };
        assert_eq!(image(&file("svg")).map(|i| i.format()), Some(ImageFormat::Svg));
        assert_eq!(image(&file("png")).map(|i| i.format()), Some(ImageFormat::Png));
        assert!(image(&file("dds")).is_none());
    }

    #[test]
    fn a_short_day_has_no_year() {
        assert_eq!(short_day(45353), "2 Mar");
    }
}
