//! F1 Manager 2024's live room: the career's day and weekend session with the session gate, every seat's live state,
//! the host's controls, the entry points for deals and Race Control, and the room's log. The games play the room; the
//! page shows where it is and who it waits for.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::names;
use swofty_core::games::f1_manager_24::multiplayer::{
    self as mp, Link, LivePage, Member, PageMember, Room, Seat,
};
use swofty_i18n::{tr, trf};

use super::manager::{SEATS, Work, ago, can_free_team};
use super::manager_other::Other;
use super::manager_page::hint;
use super::manager_shown::team_colour;
use super::manager_start::{Way, fault_text, log_notices, name_ue4ss, own_fault_text};
use crate::app::app_log::note;
use crate::shell::Shell;
use crate::ui::format::game_day;
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{Callout, SeatCard, Toggle, fit_columns, rail_card, rail_note, team_mark};

/// How long the launcher waits to send its live-ready check again after it didn't reach the room.
const REPORT_RETRY: Duration = Duration::from_secs(15);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// What a seat shows: the live session's state, or where the player is when no session has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shown {
    Live(Seat),
    /// The player looked the room up and hasn't confirmed a team, so their launcher has no connection to it yet.
    Choosing,
    InRoom,
    /// This player, while another launcher of theirs has the room.
    Elsewhere,
}

/// The seat state's word and colour on the page.
fn seat_word(shown: Shown, p: Palette) -> (&'static str, Hsla) {
    match shown {
        Shown::Choosing => (tr("Choosing a team"), p.accent),
        Shown::InRoom => (tr("In the room"), p.text_muted),
        Shown::Elsewhere => (tr("Open elsewhere"), p.warning),
        Shown::Live(seat) => match seat {
            Seat::Spectating => (tr("Spectating"), p.text_muted),
            Seat::Away => (tr("Away"), p.text_placeholder),
            Seat::Blocked => (tr("Can't play the room live"), p.warning),
            Seat::Starting => (tr("Starting the game"), p.text_muted),
            Seat::Silent => (tr("Not ready yet"), p.text_muted),
            Seat::Syncing => (tr("Syncing into the session"), p.warning),
            Seat::Ready => (tr("Ready"), p.success),
            Seat::Working => (tr("Working on the day"), p.accent),
            Seat::InGame => (tr("In game"), p.text_muted),
        },
    }
}

/// The minutes and seconds until `until`, or `None` once it has passed; both are in Unix seconds.
pub(super) fn wait_left(until: Option<u64>, now: u64) -> Option<String> {
    let left = until?.checked_sub(now).filter(|left| *left > 0)?;
    Some(format!("{}:{:02}", left / 60, left % 60))
}

/// What is said of a player whose launcher was lost, while the room waits for it until `until`; `now` is in the same
/// Unix seconds.
fn lost_line(name: &str, until: Option<u64>, now: u64) -> Option<String> {
    let time = wait_left(until, now)?;
    Some(trf!(
        "{name}'s launcher closed unexpectedly. Waiting for them, {time}",
        name = name,
        time = time
    ))
}

/// The line under a player's name: the host's or your own word, never both, then the ping.
fn seat_note(host: bool, me: bool, ping: Option<String>) -> Option<String> {
    let role = match (host, me) {
        (true, _) => Some(tr("Host").to_owned()),
        (false, true) => Some(tr("You").to_owned()),
        (false, false) => None,
    };
    let parts: Vec<String> = role.into_iter().chain(ping).collect();
    (!parts.is_empty()).then(|| parts.join(" \u{00b7} "))
}

/// The state of `seat` and the live document's copy of the player. `online` lists who is in the room and whether their
/// launcher is connected to it; it says where a player is while no game runs the room's session.
pub(super) fn seat_of(
    page: Option<&LivePage>,
    online: &BTreeMap<String, bool>,
    seat: &Member,
) -> (Shown, Option<PageMember>) {
    let member = page.and_then(|g| g.member(&seat.user).cloned().map(|m| (g.seat(&m), m)));
    let here = online.get(&seat.user).copied();
    let shown = match (&member, here) {
        (Some((state, _)), _) if *state != Seat::Away => Shown::Live(*state),
        (_, Some(false)) if seat.team.is_none() => Shown::Choosing,
        (None, Some(true)) => Shown::InRoom,
        _ => Shown::Live(Seat::Away),
    };
    (shown, member.map(|(_, m)| m))
}

/// What Play opens for the room, so nobody has to find the room's save in the game's list; None while the module
/// doesn't say.
pub(super) fn loads_line(room: &Room) -> Option<String> {
    let loads = room.loads.as_ref()?;
    let date = loads.date.as_deref().and_then(names::day).map(game_day);
    Some(match date {
        Some(date) => trf!(
            "Play opens the room's career by itself: {team}, {date} or later ({save}). You don't need to load it in the game.",
            team = loads.team,
            date = date,
            save = loads.slot
        ),
        None => trf!(
            "Play opens the room's career by itself: {team} ({save}). You don't need to load it in the game.",
            team = loads.team,
            save = loads.slot
        ),
    })
}

/// What the room's card says of Play. While the room's game runs in another launcher, `other` says where: the career
/// doesn't open here then.
pub(super) fn career_line(room: &Room, link: Option<&Link>, other: Option<Other>) -> String {
    if let Some(there) = other.and_then(Other::game_there) {
        return there.to_owned();
    }
    let closed = matches!(link, Some(Link::Closed(_)));
    match (loads_line(room).filter(|_| !closed), room.host) {
        (Some(line), _) => line,
        (None, true) => tr("You run the career: the host's game plays the room.").to_owned(),
        (None, false) => tr("The host's game plays the room. Keep yours open.").to_owned(),
    }
}

/// What a change between the room's sessions waits for: the room's game in another launcher, or the one here (`running`).
pub(super) fn session_open(running: bool, other: Option<Other>) -> Option<&'static str> {
    other
        .and_then(Other::game_there)
        .or_else(|| running.then(|| tr("Close F1 Manager 2024 first")))
}

/// Whether the room's game runs neither here (`running`) nor in another launcher.
pub(super) fn between_sessions(running: bool, other: Option<Other>) -> bool {
    session_open(running, other).is_none()
}

/// Whether the host can open the career of the room, which is still open, in the DB Editor now.
pub(super) fn can_edit(running: bool, link: Option<&Link>, other: Option<Other>) -> bool {
    between_sessions(running, other) && !matches!(link, Some(Link::Closed(_)))
}

impl Shell {
    /// The day, the weekend session, what the day and the session start wait for, and the room's connection.
    pub(super) fn manager_live_card(
        &self,
        room: &Room,
        page: Option<&LivePage>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let m = &self.manager;
        let title = match room.team_name.clone().filter(|t| !t.is_empty()) {
            Some(team) => team,
            None => tr("Career").to_owned(),
        };
        let date = page
            .and_then(|g| g.day.as_ref())
            .and_then(|d| d.date.clone())
            .map(|d| names::day(&d).map(game_day).unwrap_or(d))
            .or_else(|| room.day.map(game_day));
        let day = match date {
            Some(date) => trf!("Day {date}", date = date),
            None => tr("The career starts on the host's game").to_owned(),
        };
        let session = page.and_then(|g| g.race.as_ref()).and_then(|r| r.session.clone());
        let next = page.and_then(|g| g.day.as_ref()).and_then(|d| d.next.clone());
        let link = self.manager.view.connection().map(|(text, mood)| {
            let colour = match mood {
                super::manager::Mood::Good => p.success,
                super::manager::Mood::Waiting => p.warning,
                super::manager::Mood::Muted => p.text_muted,
            };
            h_flex()
                .gap(px(6.))
                .items_center()
                .child(div().size(px(8.)).rounded_full().bg(colour))
                .child(div().text_size(font_px(13.)).text_color(colour).child(text))
        });
        let head = h_flex()
            .gap(px(14.))
            .items_center()
            .child(team_mark(
                room.team.and_then(|t| m.shown.logos.get(&t)),
                &title,
                room.team.and_then(team_colour),
                48.,
                p,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .text_size(font_px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().text_size(font_px(14.)).text_color(p.text_muted).child(day)),
            )
            .children(session.map(|s| {
                div()
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(p.accent)
                    .text_size(font_px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent)
                    .child(s)
            }))
            .children(link);
        let stop = next.map(|next| {
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    Icon::new(IconName::Flag)
                        .size(px(14.))
                        .text_color(p.text_placeholder),
                )
                .child(
                    div()
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(trf!("Next stop: {stop}", stop = next)),
                )
        });
        let mut card = v_flex()
            .rounded(px(8.))
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .overflow_hidden()
            .child(
                div()
                    .h(px(3.))
                    .w_full()
                    .bg(room.team.and_then(team_colour).unwrap_or(p.accent)),
            )
            .child(v_flex().p(px(18.)).gap(px(14.)).child(head).children(stop));
        card = card.children(self.manager_own_line(room, page, p));
        if let Some(g) = page {
            let paused = g
                .paused
                .as_ref()
                .filter(|x| x.member != g.me || g.own_fault().is_none());
            if let Some(paused) = paused {
                let fault = g
                    .member(&paused.member)
                    .and_then(PageMember::fault)
                    .unwrap_or(mp::Fault::Core);
                let text = match paused.member == g.me {
                    true => name_ue4ss(own_fault_text(&fault), self.manager_copy().as_deref()),
                    false => fault_text(&paused.name, &fault),
                };
                let member = paused.member.clone();
                let skip = room.host.then(|| {
                    Button::new("f1m-live-paused-advance")
                        .outline()
                        .tap_sm()
                        .icon(IconName::Play)
                        .label(trf!("Advance without {name}", name = paused.name))
                        .disabled(m.working.is_some())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.manager_live_without(vec![member.clone()], cx)
                        }))
                });
                card = card.child(
                    Callout::warning(text)
                        .icon(IconName::TriangleAlert)
                        .actions(h_flex().children(skip)),
                );
            }
            if let Some(day) = g.day.as_ref().filter(|d| !d.waiting_for.is_empty()) {
                let me_waited = day.waiting_for.contains(&g.me);
                let names_line = g.names(&day.waiting_for).join(", ");
                let host_waited = g
                    .members
                    .iter()
                    .any(|m| m.host && m.id != g.me && day.waiting_for.contains(&m.id));
                let text = match (me_waited, host_waited) {
                    (true, _) => tr("The day waits for you: press Continue in the game.").to_owned(),
                    (false, true) => trf!(
                        "The day waits for {names}. The host's Continue moves everyone to the next day.",
                        names = names_line
                    ),
                    (false, false) if room.host && day.can_advance_without => trf!(
                        "The day waits for {names}. If you advance without them, what they changed since the last day isn't included.",
                        names = names_line
                    ),
                    (false, false) => trf!("The day waits for {names}", names = names_line),
                };
                let advance = (room.host && day.can_advance_without).then(|| {
                    let ids = day.waiting_for.clone();
                    Button::new("f1m-live-advance-without")
                        .outline()
                        .tap_sm()
                        .icon(IconName::Play)
                        .label(trf!("Advance without {names}", names = names_line))
                        .disabled(m.working.is_some())
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.manager_live_without(ids.clone(), cx)),
                        )
                });
                card = card.child(
                    Callout::info(text)
                        .icon(IconName::Users)
                        .actions(h_flex().children(advance)),
                );
            }
            if let Some(gate) = g.race.as_ref().and_then(|r| r.gate.as_ref()) {
                let names_line = g.names(&gate.waiting_for).join(", ");
                let left = gate
                    .wait_until_ms
                    .map(|until| until.saturating_sub(now_ms()) / 1000)
                    .filter(|s| *s > 0);
                let text = match left {
                    Some(secs) => trf!(
                        "The session start waits for {names} \u{00b7} {secs} s left",
                        names = names_line,
                        secs = secs
                    ),
                    None => trf!("The session start waits for {names}", names = names_line),
                };
                let start = (room.host && !gate.can_start_without.is_empty()).then(|| {
                    let ids = gate.can_start_without.clone();
                    let who = g.names(&ids).join(", ");
                    Button::new("f1m-live-start-without")
                        .primary()
                        .tap_sm()
                        .icon(IconName::Play)
                        .label(trf!("Start without {names}", names = who))
                        .disabled(m.working.is_some())
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.manager_live_without(ids.clone(), cx)),
                        )
                });
                card = card.child(
                    Callout::warning(text)
                        .icon(IconName::Flag)
                        .actions(h_flex().children(start)),
                );
            }
        }
        let edit = (room.host && room.host_edits)
            .then(|| room.slot.clone())
            .flatten()
            .map(|slot| {
                Button::new("f1m-mp-edit")
                    .ghost()
                    .icon(IconName::Database)
                    .label(tr("Edit in DB Editor"))
                    .disabled(!can_edit(
                        self.manager_running(),
                        m.view.link.as_ref(),
                        m.view.other,
                    ))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_page(crate::shell::Page::SaveEditor, cx);
                        this.open_career(slot.clone(), window, cx);
                    }))
            });
        let update = self
            .manager_update_button("f1m-mp-update-addons", cx)
            .map(|b| b.ghost().icon(IconName::Package));
        if !room.live {
            card = card.child(
                div()
                    .px(px(18.))
                    .text_size(font_px(13.))
                    .text_color(p.warning)
                    .child(tr("This room runs live only. Update the launcher to play it.")),
            );
        }
        card.child(
            h_flex()
                .px(px(18.))
                .py(px(12.))
                .gap(px(8.))
                .items_center()
                .flex_wrap()
                .border_t_1()
                .border_color(p.border_variant)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(200.))
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(career_line(room, m.view.link.as_ref(), m.view.other)),
                )
                .children(edit)
                .children(update),
        )
    }

    /// Frees an away player's team, asking once in place first: a slip would take it from them.
    fn manager_free_action(&self, seat: &Member, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.manager;
        let user = seat.user.clone();
        let free = Button::new(SharedString::from(format!("f1m-live-free-{user}")))
            .tap_sm()
            .label(tr("Free the team"))
            .loading(m.working == Some(Work::FreeTeam))
            .disabled(m.working.is_some());
        if m.freeing.as_deref() != Some(user.as_str()) {
            return free
                .outline()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.manager.freeing = Some(user.clone());
                    cx.notify();
                }))
                .into_any_element();
        }
        let team = seat.team_name.clone().unwrap_or_default();
        v_flex()
            .gap(px(6.))
            .child(
                div()
                    .text_size(font_px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child(trf!("Free {team}?", team = team)),
            )
            .child(
                h_flex()
                    .gap(px(6.))
                    .flex_wrap()
                    .child(free.danger().on_click(cx.listener(move |this, _, _, cx| {
                        this.manager.freeing = None;
                        this.manager_free_team(user.clone(), cx)
                    })))
                    .child(
                        Button::new(SharedString::from(format!("f1m-live-keep-{}", seat.user)))
                            .ghost()
                            .tap_sm()
                            .label(tr("Keep"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.manager.freeing = None;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    /// Every seat with its team, who manages it, and its live state.
    pub(super) fn manager_live_seats(
        &self,
        room: &Room,
        page: Option<&LivePage>,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let m = &self.manager;
        let taken = room.members.iter().map(|seat| {
            let (state, member) = seat_of(page, &m.view.online, seat);
            let own = seat.user == room.user;
            let state = match m.start.way() {
                // What this launcher last heard of the room is from before the other one took it.
                _ if own && m.view.other.is_some() => Shown::Elsewhere,
                Some(Way::Starting | Way::Again | Way::Slow) if own && state == Shown::InRoom => {
                    Shown::Live(Seat::Starting)
                }
                _ if own && state == Shown::Live(Seat::Blocked) && m.start.unsettled() => {
                    Shown::Live(Seat::Starting)
                }
                _ => state,
            };
            let who = crate::features::social::people::Person {
                id: seat.user.clone(),
                name: seat.name.clone(),
                avatar: None,
                host: seat.host,
                friend: false,
                me: seat.user == room.user,
            };
            let person = h_flex()
                .gap(px(6.))
                .items_center()
                .min_w_0()
                .child(self.person_avatar("f1m-live-seat", &who, 20., p, cx))
                .child(
                    self.person_name("f1m-live-seat", &who, (13., p.text), p, cx)
                        .font_weight(FontWeight::MEDIUM),
                );
            let team = seat
                .team_name
                .clone()
                .unwrap_or_else(|| tr("No team yet").to_owned());
            let (word, colour) = seat_word(state, p);
            let lost = lost_line(&seat.name, seat.lost_until, now_ms() / 1000);
            let away = seat.away && seat.team.is_some() && state != Shown::Elsewhere;
            let (word, colour): (SharedString, Hsla) = match lost {
                Some(line) => (line.into(), p.warning),
                None if away => (tr("Away, the AI runs the team").into(), p.text_muted),
                None => (word.into(), colour),
            };
            let free = can_free_team(room, seat);
            let card = SeatCard::new(SharedString::from(format!("f1m-live-seat-{}", seat.user)), team)
                .colour(seat.team.and_then(team_colour))
                .logo(seat.team.and_then(|t| m.shown.logos.get(&t).cloned()))
                .who(person)
                .status(word, colour)
                .muted(!free && matches!(state, Shown::Live(Seat::Away | Seat::Spectating)));
            let card = match free {
                true => card.action(self.manager_free_action(seat, p, cx)),
                false => card,
            };
            let ping = member
                .as_ref()
                .and_then(|x| x.ping_ms)
                .filter(|_| state != Shown::Live(Seat::Away));
            card.note(seat_note(
                seat.host,
                who.me,
                ping.map(|ms| trf!("{ms} ms", ms = ms)),
            ))
            .into_any_element()
        });
        let open: Vec<AnyElement> = match &room.open_seats {
            Some(seats) => seats
                .iter()
                .map(|seat| {
                    SeatCard::new(
                        SharedString::from(format!("f1m-live-open-team-{}", seat.team)),
                        seat.name.clone(),
                    )
                    .open(true)
                    .colour(team_colour(seat.team))
                    .logo(m.shown.logos.get(&seat.team).cloned())
                    .who(
                        div()
                            .text_size(font_px(13.))
                            .text_color(p.text_placeholder)
                            .child(tr("Open seat")),
                    )
                    .status(tr("A player with the invite code can take it."), p.text_muted)
                    .into_any_element()
                })
                .collect(),
            None => (room.members.len()..SEATS as usize)
                .map(|i| {
                    SeatCard::new(SharedString::from(format!("f1m-live-open-{i}")), tr("Open seat"))
                        .open(true)
                        .status(tr("A player with the invite code can take it."), p.text_muted)
                        .into_any_element()
                })
                .collect(),
        };
        div()
            .w_full()
            .grid()
            .grid_cols(fit_columns(width, 190., 5))
            .gap(px(10.))
            .children(taken.collect::<Vec<_>>())
            .children(open)
            .into_any_element()
    }

    /// The host's controls over the players: advance without a player the days or the session wait for.
    pub(super) fn manager_live_host(
        &self,
        room: &Room,
        page: Option<&LivePage>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !room.host {
            return None;
        }
        let m = &self.manager;
        let busy = m.working.is_some();
        let waiting = page
            .and_then(|g| g.day.as_ref())
            .filter(|d| d.can_advance_without);
        let rows = room.members.iter().filter(|s| !s.host).map(|seat| {
            let (state, _) = seat_of(page, &m.view.online, seat);
            let (word, colour) = seat_word(state, p);
            let waits = waiting.is_some_and(|d| d.waiting_for.contains(&seat.user));
            let skip = waits.then(|| {
                let ids = vec![seat.user.clone()];
                Button::new(SharedString::from(format!("f1m-live-skip-{}", seat.user)))
                    .outline()
                    .tap_sm()
                    .label(tr("Advance without"))
                    .disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| this.manager_live_without(ids.clone(), cx)))
            });
            h_flex()
                .py(px(8.))
                .gap(px(10.))
                .items_center()
                .border_b_1()
                .border_color(p.border_variant)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(font_px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(seat.name.clone()),
                )
                .child(div().text_size(font_px(12.)).text_color(colour).child(word))
                .children(skip)
        });
        let days = room.days_in_place.map(|on| {
            v_flex()
                .py(px(8.))
                .gap(px(4.))
                .child(
                    h_flex()
                        .gap(px(10.))
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(font_px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(tr("Days arrive without loading (new)")),
                        )
                        .child(
                            Toggle::new("f1m-live-days-in-place", on)
                                .disabled(busy)
                                .on_change(cx.listener(|this, on: &bool, _, cx| this.manager_days_in_place(*on, cx))),
                        ),
                )
                .child(rail_note(
                    tr("A new day goes straight into each player's open game. Games that can't do that yet load it as before. What a player changes after getting ready still isn't in the new day."),
                    p,
                ))
        });
        Some(
            rail_card(tr("HOST CONTROLS"), p)
                .children(rows)
                .children(days)
                .child(hint(
                    tr("The days wait for a player whose game can't play in the room. Advance without them to go on; they're back once their game works."),
                    p,
                ))
                .into_any_element(),
        )
    }

    /// The manager tools a player opens from the room. A lane turns each on when its tool ships.
    /// The room's log from the live document's notices, newest first.
    pub(super) fn manager_live_log(&self, page: Option<&LivePage>, p: Palette) -> Div {
        let now = (now_ms() / 1000) as i64;
        let notices: Vec<_> = page.map(log_notices).unwrap_or_default();
        let card = rail_card(tr("LIVE LOG"), p).gap(px(12.));
        match notices.is_empty() {
            true => card.child(rail_note(tr("Nothing has happened in the room yet."), p)),
            false => card.children(notices.into_iter().map(|n| {
                v_flex()
                    .gap(px(1.))
                    .child(
                        div()
                            .text_size(font_px(13.))
                            .line_height(line_px(18.))
                            .child(n.text),
                    )
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .child(ago(n.at, now)),
                    )
            })),
        }
    }

    /// Advances without `ids`: the days or the session start go on without them.
    pub(crate) fn manager_live_without(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        self.manager_run(
            Work::Advance,
            move |_ask, client| ids.iter().try_for_each(|id| client.live_without(id)),
            |this, done: Result<(), String>, _| {
                if let Err(e) = done {
                    this.manager.error = Some(e);
                }
            },
            cx,
        );
    }

    /// The host's choice whether days go into each player's game without a load.
    fn manager_days_in_place(&mut self, on: bool, cx: &mut Context<Self>) {
        self.manager_run(
            Work::DaysInPlace,
            move |_ask, client| client.days_in_place(on),
            |this, got: Result<Room, String>, _| match got {
                Ok(room) => this.manager.view.room = Some(room),
                Err(e) => this.manager.error = Some(e),
            },
            cx,
        );
    }

    /// Sends this computer's live-ready check to the room, in the background.
    pub(super) fn manager_report_live(&mut self, report: mp::report::Report, cx: &mut Context<Self>) {
        let (Ok(ask), Some(client)) = (self.manager_ask(), mp::loaded()) else {
            return;
        };
        self.manager.reported = Some(report.clone());
        cx.spawn(async move |this, cx| {
            let sent = cx
                .background_executor()
                .spawn(async move { ask.with(|here| client.live_report(here, &report)) })
                .await;
            if let Err(e) = sent {
                note(&format!(
                    "play: F1 Manager 2024: multiplayer: the live-ready check didn't reach the room: {e}"
                ));
                cx.background_executor().timer(REPORT_RETRY).await;
                this.update(cx, |this, _| this.manager.reported = None).ok();
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{lost_line, seat_note, tr};

    #[test]
    fn the_line_under_a_name_says_host_or_you_but_not_both() {
        let ping = || Some("42 ms".to_owned());
        let host = format!("{} \u{00b7} 42 ms", tr("Host"));
        assert_eq!(seat_note(true, true, ping()), Some(host.clone()));
        assert_eq!(seat_note(true, false, ping()), Some(host));
        assert_eq!(seat_note(false, true, None), Some(tr("You").to_owned()));
        assert_eq!(seat_note(false, false, ping()), ping());
        assert_eq!(seat_note(false, false, None), None);
    }

    #[test]
    fn a_lost_launcher_is_waited_for_until_its_time_has_passed() {
        let line = |until| lost_line("Maya", until, 100);
        assert!(line(Some(195)).is_some_and(|l| l.contains("Maya") && l.ends_with("1:35")));
        assert!(line(Some(105)).is_some_and(|l| l.ends_with("0:05")));
        assert_eq!(line(Some(100)), None);
        assert_eq!(line(Some(40)), None);
        assert_eq!(line(None), None);
    }
}
