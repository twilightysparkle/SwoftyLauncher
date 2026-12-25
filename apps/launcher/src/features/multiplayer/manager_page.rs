//! F1 Manager 2024's Multiplayer page and its popups: the open rooms with what the player brings beside them, or the
//! room this launcher is in with its teams, and the popups to create or join one.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::games::f1_manager_24::multiplayer::{Link, Listed, Room};
use swofty_core::games::f1_manager_24::saves::BACKUPS;
use swofty_core::social::{RoomRef, Status};
use swofty_i18n::{tr, trf};

use super::manager::{Access, Dialog, Join, Leaving, SEATS, Work, can_get_addons, leaving, sentence};
use super::manager_addons::other_problems;
use super::manager_born::first_step_text;
use super::manager_careers::stays_line;
use super::manager_lobby::Beside;
use super::manager_preview;
use super::manager_shown::{addon_count, career_place, team_colour};
use super::manager_start::making_career;
use super::room_dialog::dialog_card;
use crate::features::social::people::{Person, host_then_friends};
use crate::shell::{Page, Shell};
use crate::ui::discord::INVITE;
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;
use crate::ui::{
    Callout, EmptyState, Field, Overlay, PageHeader, RAIL_WIDTH, RoomTile, SeatCard, badge, code_chip,
    fits_rail, numbered_step, rail_card, rail_note,
};

/// The space between the page and its rail.
const RAIL_GAP: f32 = 24.;

pub(super) fn room_name(name: &str) -> String {
    match name.trim().is_empty() {
        true => tr("Room").to_owned(),
        false => name.to_owned(),
    }
}

/// A line of small print with an info mark, for what a player should know about a step.
pub(super) fn hint(text: &'static str, p: Palette) -> Div {
    h_flex()
        .gap(px(8.))
        .items_start()
        .child(
            Icon::new(IconName::Info)
                .size(px(14.))
                .text_color(p.text_placeholder)
                .mt(px(2.)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(font_px(12.))
                .line_height(line_px(18.))
                .text_color(p.text_muted)
                .child(text),
        )
}

impl Shell {
    /// F1 Manager 2024's Multiplayer page: the room this launcher is in, or the open rooms and the ways into one.
    pub(crate) fn manager_page(
        &mut self,
        p: Palette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let access = match manager_preview::active() {
            true => Access::Open,
            false => self.manager_access(),
        };
        let room = self.manager.view.room.clone().filter(|_| access == Access::Open);
        let header = match &room {
            Some(room) if self.manager_over(room) => self.manager_closed_header(room, cx),
            Some(room) => self.manager_room_header(room, p, cx),
            None => self.manager_lobby_header(access == Access::Open, cx),
        };
        let body = match access {
            Access::SignedOut => EmptyState::new(IconName::Lock, tr("Sign in to play multiplayer"))
                .body(tr(
                    "Rooms need your Swofty account, so the players know who manages which team.",
                ))
                .action(
                    Button::new("f1m-mp-log-in")
                        .primary()
                        .label(tr("Log in"))
                        .on_click(cx.listener(|this, _, _, cx| this.open_login_sheet(cx))),
                )
                .into_any_element(),
            Access::Denied => return self.multiplayer_access_page(p, cx),
            Access::Open => match room.as_ref().filter(|r| self.manager_over(r)) {
                Some(room) => self.manager_closed_body(room, p, cx),
                None => self.manager_body(room.as_ref(), p, cx),
            },
        };
        let body = h_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .items_start()
            .child(v_flex().flex_1().min_w_0().h_full().child(body));
        v_flex().size_full().child(header).child(body).into_any_element()
    }

    /// Why the server refuses the section, with the ways to the role when that is what is missing.
    fn manager_refusal(&self, why: String, cx: &mut Context<Self>) -> Callout {
        if !self.manager.needs_role {
            return Callout::error(why);
        }
        let ways = [
            tr("Beta testing access is available to Supporter and Supporter+ members."),
            tr("You can also get access as a Plus One."),
        ]
        .join(" ");
        Callout::error(ways).title(why).actions(
            h_flex()
                .pt(px(8.))
                .gap(px(8.))
                .child(
                    Button::new("f1m-mp-refused-donate")
                        .primary()
                        .icon(IconName::Heart)
                        .label(tr("Go to Donate"))
                        .on_click(cx.listener(|this, _, _, cx| this.open_page(Page::Store, cx))),
                )
                .child(
                    Button::new("f1m-mp-refused-discord")
                        .ghost()
                        .icon(IconName::ExternalLink)
                        .label(tr("Open Swofty Discord"))
                        .on_click(|_, _, cx| cx.open_url(INVITE)),
                ),
        )
    }

    pub(super) fn manager_lobby_blocked(&self) -> bool {
        let m = &self.manager;
        m.working.is_some() || self.manager_running() || m.refused.is_some() || m.copy_check.block().is_some()
    }

    pub(super) fn manager_join_button(&self, id: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new(id)
            .icon(IconName::KeyRound)
            .label(tr("Join with code"))
            .disabled(self.manager_lobby_blocked())
            .on_click(cx.listener(|this, _, _, cx| this.manager_open_join(cx)))
    }

    pub(super) fn manager_create_button(&self, id: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new(id)
            .primary()
            .icon(IconName::Plus)
            .label(tr("Create room"))
            .disabled(self.manager_lobby_blocked())
            .on_click(cx.listener(|this, _, _, cx| this.manager_open_create(cx)))
    }

    fn manager_lobby_header(&self, open: bool, cx: &mut Context<Self>) -> PageHeader {
        let header = PageHeader::new(tr("Multiplayer Career")).subtitle(tr(
            "Run your own team in a shared F1 Manager 2024 career. Everyone plays live in their own game.",
        ));
        match open {
            true => header.actions(
                h_flex()
                    .gap(px(10.))
                    .child(
                        self.manager_join_button("f1m-mp-code-open", cx)
                            .outline()
                            .large()
                            .h(px(40.)),
                    )
                    .child(
                        self.manager_create_button("f1m-mp-create-open", cx)
                            .large()
                            .h(px(40.)),
                    ),
            ),
            false => header,
        }
    }

    fn manager_room_header(&self, room: &Room, p: Palette, cx: &mut Context<Self>) -> PageHeader {
        let m = &self.manager;
        let v = &m.view;
        let role = match (room.host, room.team) {
            (true, _) => tr("You host this career").to_owned(),
            (false, Some(team)) => trf!(
                "You manage {team}",
                team = room.team_name.clone().unwrap_or_else(|| team.to_string())
            ),
            (false, None) => tr("You haven't picked a team yet").to_owned(),
        };
        let closed = matches!(v.link, Some(Link::Closed(_)));
        let in_room: Vec<&str> = room
            .members
            .iter()
            .filter(|m| v.online.get(&m.user) == Some(&true))
            .map(|m| m.user.as_str())
            .chain([room.user.as_str()])
            .collect();
        let invite = (!closed).then(|| self.invite_button(room.code.clone(), &in_room, p, cx));
        let actions = h_flex()
            .gap(px(8.))
            .items_center()
            .child(code_chip("f1m-mp-copy-code", room.code.clone(), p))
            .children(invite)
            .child(
                Button::new("f1m-mp-leave")
                    .outline()
                    .icon(IconName::LogOut)
                    .label(tr("Leave"))
                    .when_some(stays_line(room), |b, line| b.tooltip(line))
                    .loading(m.working == Some(Work::Leave))
                    .disabled(m.working.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.manager_leave(cx))),
            );
        PageHeader::new(room_name(&room.name))
            .subtitle(role)
            .actions(actions)
    }

    fn manager_body(&mut self, room: Option<&Room>, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.manager;
        let running = self.manager_running();
        let making = m.pending.is_some() || manager_preview::making();
        let notices = self.manager_copy_notices(cx);
        let error = m.error.clone().filter(|_| m.dialog.is_none());
        let refused = m.refused.clone().filter(|_| room.is_none());
        let older = m.view.older_line();
        let content = self.layout.content_width;
        let rail = match room {
            Some(room) => self.manager_room_rail(room, p, cx),
            None => self.manager_lobby_rail(p, cx),
        };
        let beside = !rail.is_empty();
        let wide = beside && fits_rail(content);
        let width = content - 2. * GUTTER - if wide { RAIL_WIDTH + RAIL_GAP } else { 0. };
        let main = match room {
            Some(room) => self.manager_room(room, width, p, cx),
            None => self.manager_lobby(width, p, cx),
        };
        let main = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(20.))
            .when((running || making) && room.is_none(), |d| {
                d.child(match making {
                    true => making_career(self.manager.one_start == Some(true), p),
                    false => Callout::info(tr(
                        "F1 Manager 2024 is running. Close it to create or join a room.",
                    ))
                    .icon(IconName::Gamepad2)
                    .into_any_element(),
                })
            })
            .children(notices)
            .children(refused.map(|why| self.manager_refusal(why, cx)))
            .children(error.map(Callout::error))
            .children(older.map(Callout::info))
            .children(room.and_then(|_| self.manager_left_line(p, cx)))
            .child(main);
        let rail = v_flex().gap(px(16.)).children(rail);
        let body = match wide {
            true => h_flex()
                .items_start()
                .gap(px(RAIL_GAP))
                .child(main)
                .child(rail.w(px(RAIL_WIDTH)).flex_shrink_0())
                .into_any_element(),
            false => v_flex()
                .gap(px(24.))
                .child(main)
                .when(beside, |d| d.child(rail))
                .into_any_element(),
        };
        let column = v_flex()
            .id("f1m-mp")
            .px(px(GUTTER))
            .pt(px(4.))
            .pb(px(32.))
            .w_full()
            .child(body);
        self.manager
            .smooth
            .area("f1m-mp-scroll", column, &self.manager.scroll, cx)
            .into_any_element()
    }

    pub(super) fn manager_room_tile(
        &self,
        r: &Listed,
        index: usize,
        blocked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let code = r.code.clone();
        let key = format!("f1m-mp-room-{}", r.code);
        let total = r.max_members.max(r.members).max(1) as usize;
        let taken = (r.members as usize).max(r.players.len()).min(total);
        let mut seats: Vec<Option<Hsla>> = r
            .players
            .iter()
            .take(taken)
            .map(|x| Some(x.team.and_then(team_colour).unwrap_or(p.accent)))
            .collect();
        seats.resize(taken, Some(p.accent));
        seats.resize(total, None);
        let count = trf!("{taken} of {seats} seats taken", taken = r.members, seats = total);
        let mut people: Vec<Person> = r
            .players
            .iter()
            .map(|x| Person {
                id: x.id.clone(),
                name: x.name.clone(),
                avatar: x.avatar.clone(),
                host: x.host,
                friend: x.friend,
                me: false,
            })
            .collect();
        host_then_friends(&mut people, |x| self.person_friend(x));
        let who = match (people.is_empty(), &r.host) {
            (false, _) => Some(
                h_flex()
                    .min_w_0()
                    .gap(px(10.))
                    .items_center()
                    .child(self.people_stack(&key, &people, p.surface, p, cx))
                    .child(self.people_names(&key, &people, p, cx)),
            ),
            (true, Some(h)) => {
                let host = Person {
                    id: h.id.clone(),
                    name: h.name.clone(),
                    host: true,
                    ..Person::default()
                };
                Some(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .min_w_0()
                        .child(self.person_avatar("f1m-mp-tile", &host, 20., p, cx))
                        .child(
                            div()
                                .truncate()
                                .text_size(font_px(13.))
                                .text_color(p.text_muted)
                                .child(trf!("Hosted by {host}", host = h.name)),
                        ),
                )
            }
            (true, None) => None,
        };
        let tile = RoomTile::new(SharedString::from(key.clone()), room_name(&r.name))
            .note(r.career.as_ref().and_then(career_place))
            .seats(seats, count)
            .nth(index)
            .chip(r.code.clone());
        let tile = match r.career.as_ref().and_then(addon_count) {
            Some(addons) => tile.lead(
                h_flex()
                    .gap(px(5.))
                    .items_center()
                    .text_size(font_px(12.))
                    .text_color(p.text_muted)
                    .child(Icon::new(IconName::Package).size(px(13.)))
                    .child(addons),
            ),
            None => tile,
        };
        let tile = match who {
            Some(who) => tile.host(who),
            None => tile,
        };
        tile.action(
            Button::new(SharedString::from(format!("f1m-mp-join-{}", r.code)))
                .outline()
                .tap_sm()
                .icon(IconName::LogIn)
                .label(tr("Join"))
                .disabled(blocked)
                .on_click(cx.listener(move |this, _, _, cx| this.manager_look(code.clone(), cx))),
        )
        .into_any_element()
    }

    fn manager_lobby_rail(&self, p: Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let beside = Beside::of(
            self.manager_shelf(),
            !self.manager_own_rooms().is_empty(),
            !self.manager_friend_rooms().is_empty(),
        );
        if beside.is_empty() {
            return Vec::new();
        }
        let mut rail = Vec::new();
        if beside.rooms {
            rail.push(self.manager_rooms_card(p, cx).into_any_element());
        }
        if beside.friends {
            rail.push(self.manager_friends_card(p, cx).into_any_element());
        }
        if beside.how {
            rail.push(
                rail_card(tr("HOW IT WORKS"), p)
                    .gap(px(14.))
                    .child(numbered_step(
                        1,
                        tr("Create a multiplayer career"),
                        first_step_text(self.manager.one_start == Some(true)),
                        p,
                    ))
                    .child(numbered_step(
                        2,
                        tr("Each player takes a team"),
                        tr("Up to ten players, each managing a Formula 1 team in the same career."),
                        p,
                    ))
                    .child(numbered_step(
                        3,
                        tr("Play live"),
                        tr("Everyone's game stays open. Each day waits for every player's Continue, and the page shows who it waits for."),
                        p,
                    ))
                    .into_any_element(),
            );
        }
        rail
    }

    /// The player's friends in F1 Manager 2024 rooms they could join, with the room each is in.
    fn manager_friend_rooms(&self) -> Vec<(Person, RoomRef)> {
        let preview = manager_preview::friends();
        let friends = preview.as_deref().unwrap_or(&self.social.data.friends);
        friends
            .iter()
            .filter_map(|f| {
                let presence = f.user.presence.as_ref()?;
                if !matches!(presence.status, Status::Online | Status::Away | Status::Dnd) {
                    return None;
                }
                let room = presence.activity.as_ref()?.room.as_ref()?;
                let name = match f.user.name.trim().is_empty() {
                    true => f.user.handle.clone(),
                    false => f.user.name.clone(),
                };
                (room.shared_career() && room.code.is_some()).then(|| {
                    (
                        Person {
                            id: f.user.id.clone(),
                            name,
                            avatar: f.user.avatar.clone(),
                            host: false,
                            friend: true,
                            me: false,
                        },
                        room.clone(),
                    )
                })
            })
            .collect()
    }

    fn manager_friends_card(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let card = rail_card(tr("FRIENDS IN ROOMS"), p);
        let rows = self.manager_friend_rooms();
        let blocked = self.manager_lobby_blocked();
        card.children(rows.into_iter().map(|(who, room)| {
            let code = room.code.clone().unwrap_or_default();
            let detail = trf!(
                "{taken} of {seats} seats taken",
                taken = room.members,
                seats = room.seats.max(room.members)
            );
            h_flex()
                .gap(px(10.))
                .items_center()
                .child(self.person_avatar("f1m-mp-friend", &who, 32., p, cx))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(font_px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(who.name.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(font_px(12.))
                                .text_color(p.text_muted)
                                .child(detail),
                        ),
                )
                .when(room.joinable, |d| {
                    d.child(
                        Button::new(SharedString::from(format!("f1m-mp-friend-join-{}", who.id)))
                            .outline()
                            .tap_sm()
                            .label(tr("Join"))
                            .disabled(blocked)
                            .on_click(cx.listener(move |this, _, _, cx| this.manager_look(code.clone(), cx))),
                    )
                })
        }))
    }

    /// Where the player's own save went when the room's career replaced it.
    pub(super) fn manager_replaced_callout(&self) -> Option<Callout> {
        self.manager.view.replaced.then(|| {
            let backups = self.store.root.join(BACKUPS);
            Callout::info(tr(
                "Your save of this career was replaced by the room's. The old one is in your backups.",
            ))
            .actions(
                h_flex().child(
                    Button::new("f1m-mp-backups")
                        .ghost()
                        .tap_sm()
                        .icon(IconName::ArchiveRestore)
                        .label(tr("Backups"))
                        .on_click(move |_, _, cx| {
                            std::fs::create_dir_all(&backups).ok();
                            crate::services::reveal::show(&backups, cx);
                        }),
                ),
            )
        })
    }

    fn manager_room(&self, room: &Room, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.manager;
        let closed = matches!(m.view.link, Some(Link::Closed(_)));
        let other = m
            .view
            .other
            .map(|other| self.manager_other_callout(other, room, cx));
        let reopen = (closed && (other.is_none() || m.not_back.as_deref() == Some(room.code.as_str()))).then(|| {
            let (text, button) = match room.host {
                true => (
                    tr("Open the room again for this career. It gets a new invite code to share with the players."),
                    Button::new("f1m-mp-reopen")
                        .primary()
                        .tap_sm()
                        .label(tr("Open again"))
                        .loading(m.working == Some(Work::Reopen))
                        .disabled(m.working.is_some())
                        .on_click(cx.listener(|this, _, _, cx| this.manager_reopen(cx))),
                ),
                false => (
                    tr("Join the host's new room with its invite code. Your team and your save stay."),
                    Button::new("f1m-mp-rejoin")
                        .primary()
                        .tap_sm()
                        .label(tr("Join new room"))
                        .disabled(m.working.is_some())
                        .on_click(cx.listener(|this, _, _, cx| this.manager_open_rejoin(cx))),
                ),
            };
            Callout::warning(text).actions(h_flex().child(button))
        });
        let warnings = room
            .told()
            .filter(|_| room.host)
            .map(|w| Callout::warning(sentence(w)));
        let edited = room.edits.last().filter(|_| !room.host).map(|e| {
            Callout::info(match e.summary.trim() {
                "" => tr("The host edited the career.").to_owned(),
                s => trf!("The host edited the career: {summary}", summary = sentence(s)),
            })
        });
        let editing = room.editing.filter(|_| room.host).map(|_| {
            Callout::info(tr(
                "The career is open in your DB Editor. Players' changes wait until you close it there.",
            ))
        });
        let missing = self.manager_room_addons(p, cx);
        let page = m.view.live.as_ref();
        let host = self.manager_live_host(room, page, p, cx);
        v_flex()
            .gap(px(16.))
            .child(self.manager_live_card(room, page, p, cx))
            .children(self.manager_other_lines(page, p))
            .children(other)
            .children(reopen)
            .children(self.manager_save_missing(cx))
            .children(self.manager_choice(p, cx))
            .children(missing)
            .children(self.manager_replaced_callout())
            .children(editing)
            .children(edited)
            .children(warnings)
            .child(
                v_flex()
                    .pt(px(4.))
                    .gap(px(8.))
                    .child(self.section_head(
                        trf!(
                            "TEAMS \u{00b7} {taken} of {seats}",
                            taken = room.members.len(),
                            seats = SEATS
                        ),
                        p,
                    ))
                    .child(self.manager_live_seats(room, page, width, p, cx)),
            )
            .children(host)
            .child(self.manager_live_entries(room, page, p, cx))
            .into_any_element()
    }

    fn manager_room_rail(&self, room: &Room, p: Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let m = &self.manager;
        let mut rail = Vec::new();
        let played = room.played_set();
        if room.room_addons {
            let card = rail_card(trf!("ROOM ADDONS \u{00b7} {count}", count = played.len()), p);
            let card = match played.is_empty() {
                true => card.child(rail_note(tr("The room plays the game without addons."), p)),
                false => card.children(played.iter().map(|a| {
                    let missing = m.missing.iter().find(|x| x.id == a.id);
                    let (icon, colour) = match missing {
                        Some(_) => (IconName::TriangleAlert, p.warning),
                        None => (IconName::CircleCheck, p.success),
                    };
                    let detail = match missing.and_then(|x| x.have.as_ref()) {
                        Some(have) => trf!(
                            "{version} \u{00b7} you have {have}",
                            version = a.version,
                            have = have
                        ),
                        None => a.version.clone(),
                    };
                    h_flex()
                        .gap(px(10.))
                        .items_center()
                        .child(Icon::new(icon).size(px(15.)).text_color(colour))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(font_px(13.))
                                .child(self.manager_addon_name(&a.id).unwrap_or_else(|| a.id.clone())),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(font_px(12.))
                                .text_color(if missing.is_some() {
                                    p.warning
                                } else {
                                    p.text_muted
                                })
                                .child(detail),
                        )
                })),
            };
            let card = card.when(!m.missing.is_empty(), |d| {
                let update = self.manager_update_beside("f1m-mp-rail-update-addons", cx);
                d.child(
                    h_flex()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(
                            Button::new("f1m-mp-rail-get-addons")
                                .outline()
                                .tap_sm()
                                .icon(IconName::Download)
                                .label(tr("Get room addons"))
                                .loading(m.getting.running() || m.working == Some(Work::GetAddons))
                                .disabled(m.getting.running() || m.working.is_some())
                                .on_click(cx.listener(|this, _, _, cx| this.manager_get_room_addons(cx))),
                        )
                        .children(update.map(|b| b.outline().tap_sm())),
                )
            });
            rail.push(card.into_any_element());
        }
        rail.extend(self.manager_trade_card(room, p, cx));
        rail.push(self.manager_live_log(m.view.live.as_ref(), p).into_any_element());
        rail.push(
            rail_card(tr("GOOD TO KNOW"), p)
                .child(hint(
                    tr("A player whose game drops shows as away. The host can advance without them once the day has waited for them."),
                    p,
                ))
                .child(hint(
                    tr("The host's game runs the career, so its difficulty and created team are the host's. A seat is fixed once the career moves past the day it was taken."),
                    p,
                ))
                .into_any_element(),
        );
        rail
    }

    /// The popup over the page: creating a room, joining one with the team pick, or joining the host's new room.
    pub(crate) fn manager_dialog(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if self.games.active != GameId::F1Manager24 || self.navigation.page != Page::Multiplayer {
            return None;
        }
        self.manager_preview_trade(window, cx);
        let card = match self.manager.trading.dialog.clone() {
            Some(trade) => trade.into_any_element(),
            None => match self.manager.dialog.clone()? {
                Dialog::Create(c) => self
                    .manager_create_dialog(&c, p, window.viewport_size().height, cx)
                    .into_any_element(),
                Dialog::Join(j) => self.manager_join_dialog(&j, p, cx).into_any_element(),
                Dialog::Rejoin => self.manager_rejoin_dialog(p, cx).into_any_element(),
                Dialog::Switch(code) => self.manager_switch_dialog(code, p, cx).into_any_element(),
                Dialog::Choose(keep, save) => {
                    self.manager_choose_dialog(keep, save, p, cx)?.into_any_element()
                }
            },
        };
        let shell = cx.entity().downgrade();
        Some(
            Overlay::new("f1m-mp-dialog")
                .below_title_bar()
                .scrolls()
                .on_dismiss(move |_, cx| {
                    shell.update(cx, |s, cx| s.manager_close_dialog(cx)).ok();
                })
                .child(card),
        )
    }

    fn manager_join_dialog(&self, j: &Join, p: Palette, cx: &mut Context<Self>) -> Div {
        let working = self.manager.working;
        let Some(look) = &j.look else {
            let find = Button::new("f1m-mp-find")
                .primary()
                .h(px(38.))
                .px(px(18.))
                .icon(IconName::Search)
                .label(tr("Find room"))
                .loading(working == Some(Work::Look))
                .disabled(working.is_some())
                .on_click(cx.listener(|this, _, _, cx| {
                    let code = this.manager.code.read(cx).value().to_string();
                    this.manager_look(code, cx);
                }));
            return dialog_card(480., p)
                .child(self.dialog_head(
                    badge(IconName::KeyRound, 44., p).into_any_element(),
                    tr("Join with code").to_owned(),
                    Some(tr("Ask the host for the room's invite code. You pick your team next.").to_owned()),
                    p,
                    cx,
                ))
                .child(Field::new(
                    tr("Invite code"),
                    Input::new(&self.manager.code).large().disabled(working.is_some()),
                ))
                .children(self.manager.view.older_line().map(Callout::info))
                .children(self.manager.error.clone().map(Callout::error))
                .child(self.dialog_foot(find, cx));
        };
        let blocked = !look.problems.is_empty();
        let join = Button::new("f1m-mp-join")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::LogIn)
            .label(tr("Join room"))
            .loading(working == Some(Work::Join))
            .disabled(j.team.is_none() || blocked || working.is_some())
            .on_click(cx.listener(|this, _, window, cx| this.manager_join(false, window, cx)));
        let spectate = Button::new("f1m-mp-spectate")
            .outline()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::Eye)
            .label(tr("Spectate"))
            .disabled(blocked || working.is_some())
            .on_click(cx.listener(|this, _, window, cx| this.manager_join(true, window, cx)));
        let logos = &self.manager.shown.logos;
        let teams =
            div()
                .w_full()
                .grid()
                .grid_cols(3)
                .gap(px(10.))
                .children(look.choices.iter().cloned().map(|choice| {
                    let on = j.team == Some(choice.team);
                    let free = choice.taken.is_none();
                    let team = choice.team;
                    let card = SeatCard::new(SharedString::from(format!("f1m-mp-team-{team}")), choice.name)
                        .colour(team_colour(team))
                        .logo(logos.get(&team).cloned())
                        .picked(on)
                        .muted(!free);
                    let card = match &choice.taken {
                        Some(who) => card.status(trf!("Managed by {who}", who = who), p.text_muted),
                        None if look.mine == Some(team) => card.status(tr("Your team"), p.accent),
                        None => card.status(tr("Free"), p.success),
                    };
                    match free {
                        true => card
                            .on_click(cx.listener(move |this, _, _, cx| this.manager_pick_team(team, cx)))
                            .into_any_element(),
                        false => card.into_any_element(),
                    }
                }));
        let others = other_problems(look, &j.addons);
        let problems = (!others.is_empty()).then(|| {
            Callout::error(others.iter().map(|s| sentence(s)).collect::<Vec<_>>().join(" "))
                .title(tr("Your game can't play this career"))
        });
        let problems = problems.map(|c| match can_get_addons(look) && j.addons.is_empty() {
            true => c.actions(
                h_flex().child(
                    Button::new("f1m-mp-join-get-addons")
                        .primary()
                        .tap_sm()
                        .label(tr("Get room addons"))
                        .loading(working == Some(Work::GetAddons))
                        .disabled(working.is_some())
                        .on_click(cx.listener(|this, _, _, cx| this.manager_get_room_addons(cx))),
                ),
            ),
            false => c,
        });
        let addons = self.manager_addons_box(&j.addons, p, cx);
        dialog_card(680., p)
            .child(self.dialog_head(
                badge(IconName::Users, 44., p).into_any_element(),
                room_name(&look.name),
                Some(trf!("Hosted by {host} \u{00b7} pick the team you manage", host = look.host)),
                p,
                cx,
            ))
            .children(problems)
            .children(addons)
            .children((!look.shared).then(|| {
                Callout::info(tr(
                    "The host hasn't shared the career yet. Pick your team, and the career comes when they do.",
                ))
            }))
            .child(Field::new(tr("Team"), teams))
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(hint(
                        tr("The host's game runs the career, so its difficulty and created team are the host's. A seat is fixed once the career moves past the day it was taken."),
                        p,
                    ))
            )
            .children(self.manager.view.older_line().map(Callout::info))
            .children(self.manager.error.clone().map(Callout::error))
            .child(h_flex().child(spectate))
            .child(self.dialog_foot(join, cx))
    }

    /// Asks whether to leave the room this launcher is in for the room `code`.
    fn manager_switch_dialog(&self, code: String, p: Palette, cx: &mut Context<Self>) -> Div {
        let room = self.manager.view.room.as_ref();
        let old = room.map(|r| r.code.clone()).unwrap_or_default();
        let link = self.manager.view.link.as_ref();
        let closed = matches!(link, Some(Link::Closed(_)));
        let leaving = leaving(room.is_some_and(|r| r.host), link);
        let says = match leaving {
            Leaving::Unsaved => tr(
                "Your career may have days that haven't been saved online yet. Open your room again to save them first.",
            )
            .to_owned(),
            Leaving::Unsure => tr(
                "Your career may have days that haven't been saved online yet. Go back to your room to save them first.",
            )
            .to_owned(),
            Leaving::Closes => trf!(
                "You host room {code}. It closes for everyone in it. If the other room is gone, you are in no room.",
                code = old
            ),
            Leaving::Leaves if closed => trf!("You are in room {code}, which closed.", code = old),
            Leaving::Leaves => trf!(
                "You are in room {code}. You can join it again with that code while it is open. If the other room is gone, you are in no room.",
                code = old
            ),
        };
        let running = self.manager_running().then(|| {
            Callout::info(tr(
                "F1 Manager 2024 is still running. Save and close it before you play the new room.",
            ))
        });
        let busy = self.manager.working.is_some();
        let other = code.clone();
        let go = Button::new("f1m-mp-switch")
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::LogIn)
            .disabled(busy)
            .on_click(cx.listener(move |this, _, _, cx| this.manager_switch(code.clone(), cx)));
        let (first, second) = match leaving {
            Leaving::Unsaved => {
                let open = Button::new("f1m-mp-switch-reopen")
                    .primary()
                    .h(px(38.))
                    .px(px(18.))
                    .label(tr("Open my room"))
                    .disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.manager_reopen_over(Some(other.clone()), cx);
                    }));
                (open, Some(go.outline().label(tr("Join anyway"))))
            }
            Leaving::Unsure => {
                // The room's watcher keeps connecting to it again by itself.
                let back = Button::new("f1m-mp-switch-back")
                    .primary()
                    .h(px(38.))
                    .px(px(18.))
                    .label(tr("Back to my room"))
                    .on_click(cx.listener(|this, _, _, cx| this.manager_close_dialog(cx)));
                (back, Some(go.outline().label(tr("Join anyway"))))
            }
            Leaving::Closes | Leaving::Leaves => (go.primary().label(tr("Leave and join")), None),
        };
        dialog_card(480., p)
            .child(self.dialog_head(
                badge(IconName::LogOut, 44., p).into_any_element(),
                tr("Leave your room and join this one?").to_owned(),
                Some(says),
                p,
                cx,
            ))
            .children(running)
            .children(second.map(|b| h_flex().child(b)))
            .child(self.dialog_foot(first, cx))
    }

    fn manager_rejoin_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let working = self.manager.working;
        let join = Button::new("f1m-mp-rejoin-code")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::LogIn)
            .label(tr("Join room"))
            .loading(working == Some(Work::Rejoin))
            .disabled(working.is_some())
            .on_click(cx.listener(|this, _, _, cx| {
                let code = this.manager.code.read(cx).value().to_string();
                this.manager_rejoin(code, cx);
            }));
        dialog_card(480., p)
            .child(self.dialog_head(
                badge(IconName::KeyRound, 44., p).into_any_element(),
                tr("Join the host's new room").to_owned(),
                Some(tr("The room closed. Ask the host for the new invite code: your team and your save stay.").to_owned()),
                p,
                cx,
            ))
            .child(Field::new(
                tr("Invite code"),
                Input::new(&self.manager.code).large().disabled(working.is_some()),
            ))
            .children(self.manager.view.older_line().map(Callout::info))
            .children(self.manager.error.clone().map(Callout::error))
            .child(self.dialog_foot(join, cx))
    }
}
