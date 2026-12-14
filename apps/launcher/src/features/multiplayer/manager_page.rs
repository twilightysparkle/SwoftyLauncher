//! F1 Manager 2024's Multiplayer page and its popups: the open rooms with what the player brings beside them, or the
//! room this launcher is in with its teams, and the popups to create or join one.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::games::f1_manager_24::career::names;
use swofty_core::games::f1_manager_24::multiplayer::{Link, Listed, Room, Standing};
use swofty_core::social::{RoomRef, Status};
use swofty_i18n::{tr, trf};

use super::manager::{
    Access, Dialog, Join, Mood, SEATS, Work, ago, can_get_addons, can_update_addons, link_line, missing_line,
    sentence, standing_word, synced_line,
};
use super::manager_preview;
use super::manager_shown::{addon_count, career_place, team_colour};
use super::room_dialog::dialog_card;
use super::rooms::list_loading;
use crate::features::social::people::{Person, host_then_friends};
use crate::shell::{Page, Shell};
use crate::ui::scale::{Hit, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;
use crate::ui::{
    Callout, EmptyPanel, EmptyState, Field, Overlay, PageHeader, RAIL_WIDTH, RoomTile, SeatCard, StepState,
    TrackStep, badge, code_chip, fit_columns, fits_rail, numbered_step, rail_card, rail_note, step_track,
    team_mark,
};

/// The space between the page and its rail.
const RAIL_GAP: f32 = 24.;

fn mood_colour(mood: Mood, p: Palette) -> Hsla {
    match mood {
        Mood::Good => p.success,
        Mood::Waiting => p.warning,
        Mood::Muted => p.text_muted,
    }
}

fn room_name(name: &str) -> String {
    match name.trim().is_empty() {
        true => tr("Room").to_owned(),
        false => name.to_owned(),
    }
}

/// A line of small print with an info mark, for what a player should know about a step.
fn hint(text: &'static str, p: Palette) -> Div {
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
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(p.text_muted)
                .child(text),
        )
}

impl Shell {
    /// F1 Manager 2024's Multiplayer page: the room this launcher is in, or the open rooms and the ways into one.
    pub(crate) fn manager_page(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.room_chat_prepare(window, cx);
        let access = match manager_preview::active() {
            true => Access::Open,
            false => self.manager_access(),
        };
        let room = self.manager.view.room.clone().filter(|_| access == Access::Open);
        let header = match &room {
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
            Access::Denied => EmptyState::new(IconName::Lock, tr("No multiplayer access"))
                .body(self.manager_denied())
                .into_any_element(),
            Access::Open => self.manager_body(room.as_ref(), p, cx),
        };
        let chat = self.room_chat_rail(p, cx).map(|(panel, drawer)| match drawer {
            false => panel.into_any_element(),
            true => div()
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .shadow_lg()
                .child(panel)
                .into_any_element(),
        });
        let body = h_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .items_start()
            .child(div().flex_1().min_w_0().h_full().child(body))
            .children(chat);
        v_flex().size_full().child(header).child(body).into_any_element()
    }

    fn manager_lobby_blocked(&self) -> bool {
        let m = &self.manager;
        m.working.is_some() || self.manager_running() || m.refused.is_some()
    }

    fn manager_join_button(&self, id: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new(id)
            .outline()
            .icon(IconName::KeyRound)
            .label(tr("Join with code"))
            .disabled(self.manager_lobby_blocked())
            .on_click(cx.listener(|this, _, _, cx| this.manager_open_join(cx)))
    }

    fn manager_create_button(&self, id: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new(id)
            .primary()
            .icon(IconName::Plus)
            .label(tr("Create room"))
            .disabled(self.manager_lobby_blocked())
            .on_click(cx.listener(|this, _, _, cx| this.manager_open_create(cx)))
    }

    fn manager_lobby_header(&self, open: bool, cx: &mut Context<Self>) -> PageHeader {
        let header = PageHeader::new(tr("Multiplayer")).subtitle(tr(
            "Run your own team in a shared F1 Manager 2024 career. The launcher keeps everyone's save in step.",
        ));
        match open {
            true => header.actions(
                h_flex()
                    .gap(px(8.))
                    .child(self.manager_join_button("f1m-mp-code-open", cx))
                    .child(self.manager_create_button("f1m-mp-create-open", cx)),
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
            .children(self.room_chat_toggle(cx))
            .child(
                Button::new("f1m-mp-leave")
                    .outline()
                    .icon(IconName::LogOut)
                    .label(tr("Leave"))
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
        let running_note = match room.is_some() {
            true => tr(
                "F1 Manager 2024 is running. The launcher sends what you save as you play, and takes a new version in once the game is closed, or from the game's SWOFTY menu at its main menu.",
            ),
            false => tr(
                "F1 Manager 2024 is running. Close it to create or join a room: the launcher writes career saves only while the game is closed.",
            ),
        };
        let error = m.error.clone().filter(|_| m.dialog.is_none());
        let refused = m.refused.clone().filter(|_| room.is_none());
        let content = self.layout.content_width - self.room_chat_column_width();
        let wide = fits_rail(content);
        let width = content - 2. * GUTTER - if wide { RAIL_WIDTH + RAIL_GAP } else { 0. };
        let (main, rail) = match room {
            Some(room) => (
                self.manager_room(room, width, p, cx),
                self.manager_room_rail(room, p, cx),
            ),
            None => (self.manager_lobby(width, p, cx), self.manager_lobby_rail(p, cx)),
        };
        let main = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(20.))
            .when(running, |d| {
                d.child(Callout::info(running_note).icon(IconName::Gamepad2))
            })
            .children(refused.map(Callout::error))
            .children(error.map(Callout::error))
            .child(main);
        let rail = v_flex().gap(px(16.)).children(rail);
        let body = match wide {
            true => h_flex()
                .items_start()
                .gap(px(RAIL_GAP))
                .child(main)
                .child(rail.w(px(RAIL_WIDTH)).flex_shrink_0())
                .into_any_element(),
            false => v_flex().gap(px(24.)).child(main).child(rail).into_any_element(),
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

    fn manager_lobby(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.manager;
        let blocked = self.manager_lobby_blocked();
        let title = match m.rooms_loaded {
            true => trf!("OPEN ROOMS \u{00b7} {count}", count = m.rooms.len()),
            false => tr("OPEN ROOMS").to_owned(),
        };
        let list = if !m.rooms_loaded {
            list_loading(tr("Loading rooms\u{2026}"), p)
        } else if m.rooms.is_empty() {
            self.manager_no_rooms(cx)
        } else {
            div()
                .w_full()
                .grid()
                .grid_cols(fit_columns(width, 300., 3))
                .gap(px(12.))
                .children(m.rooms.iter().map(|r| self.manager_room_tile(r, blocked, p, cx)))
                .into_any_element()
        };
        v_flex()
            .gap(px(8.))
            .child(self.section_head(title, p))
            .child(list)
            .into_any_element()
    }

    fn manager_no_rooms(&self, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.manager;
        let body = match m.rooms_failed && m.refused.is_none() {
            true => tr("The room list didn't load. It tries again in a few seconds."),
            false => tr("Create one, or join a private room with its invite code."),
        };
        EmptyPanel::new(IconName::Users, tr("No open rooms right now"))
            .body(body)
            .action(self.manager_join_button("f1m-mp-empty-code-open", cx))
            .action(self.manager_create_button("f1m-mp-empty-create-open", cx))
            .into_any_element()
    }

    fn manager_room_tile(&self, r: &Listed, blocked: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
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
                                .text_size(px(13.))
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
            .chip(r.code.clone());
        let tile = match r.career.as_ref().and_then(addon_count) {
            Some(addons) => tile.lead(
                h_flex()
                    .gap(px(5.))
                    .items_center()
                    .text_size(px(12.))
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
        vec![
            self.manager_rooms_card(p, cx).into_any_element(),
            self.manager_friends_card(p, cx).into_any_element(),
            rail_card(tr("HOW IT WORKS"), p)
                .gap(px(14.))
                .child(numbered_step(
                    1,
                    tr("Create a multiplayer career"),
                    tr("The game starts a new career for the room and loads you into it. The room gets an invite code to share."),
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
                    tr("Play, save and sync"),
                    tr("The host's game runs the career. The launcher brings everyone's saved changes together."),
                    p,
                ))
                .into_any_element(),
        ]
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
        if rows.is_empty() {
            return card.child(rail_note(
                tr("Friends in a room show here, so you can join them."),
                p,
            ));
        }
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
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(who.name.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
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

    fn manager_room(&self, room: &Room, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.manager;
        let closed = matches!(m.view.link, Some(Link::Closed(_)));
        let reopen = closed.then(|| {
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
            .warnings
            .iter()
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
        let missing = (!m.missing.is_empty()).then(|| {
            Callout::warning(trf!(
                "This room plays with addons you don't have at its versions: {list}. Room sessions turn on exactly the \
                 room's addons, and your own come back after.",
                list = missing_line(&m.missing)
            ))
            .actions(
                h_flex().child(
                    Button::new("f1m-mp-get-addons")
                        .primary()
                        .tap_sm()
                        .label(tr("Get room addons"))
                        .loading(m.working == Some(Work::GetAddons))
                        .disabled(m.working.is_some())
                        .on_click(cx.listener(|this, _, _, cx| this.manager_get_room_addons(cx))),
                ),
            )
        });
        v_flex()
            .gap(px(16.))
            .child(self.manager_career_card(room, p, cx))
            .children(reopen)
            .children(missing)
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
                    .child(self.manager_seats(room, width, p, cx)),
            )
            .into_any_element()
    }

    fn manager_career_card(&self, room: &Room, p: Palette, cx: &mut Context<Self>) -> Div {
        let m = &self.manager;
        let v = &m.view;
        let now = crate::services::game::now_secs() as i64;
        let closed = matches!(v.link, Some(Link::Closed(_)));
        let team = room.team_name.clone().unwrap_or_default();
        let title = match team.is_empty() {
            true => tr("Career").to_owned(),
            false => team.clone(),
        };
        let career = match (room.version, room.day) {
            (0, _) => tr("The host hasn't shared the career yet.").to_owned(),
            (version, Some(day)) => trf!(
                "Version {version} \u{00b7} {date}",
                version = version,
                date = names::shown(day)
            ),
            (version, None) => trf!("Version {version}", version = version),
        };
        let link = v.link.as_ref().and_then(link_line).map(|(text, mood)| {
            let colour = mood_colour(mood, p);
            h_flex()
                .gap(px(6.))
                .items_center()
                .flex_shrink_0()
                .child(div().size(px(8.)).rounded_full().bg(colour))
                .child(div().text_size(px(13.)).text_color(colour).child(text))
        });
        let head = h_flex()
            .gap(px(14.))
            .items_center()
            .child(team_mark(
                room.team.and_then(|t| m.shown.logos.get(&t)),
                &title,
                room.team.and_then(team_colour),
                44.,
                p,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().text_size(px(13.)).text_color(p.text_muted).child(career)),
            )
            .children(link);
        let standing = match room.host {
            true => Standing::Host,
            false => room
                .members
                .iter()
                .find(|s| s.user == room.user)
                .map(|s| s.standing)
                .unwrap_or_default(),
        };
        let shared = room.version > 0;
        let ready = matches!(standing, Standing::Host | Standing::Current | Standing::Nothing);
        let (word, _) = standing_word(standing);
        let steps = step_track(
            vec![
                TrackStep {
                    title: tr("Career shared").into(),
                    body: match shared {
                        true => trf!("Version {version}", version = room.version).into(),
                        false => tr("The host hasn't shared the career yet.").into(),
                    },
                    state: if shared { StepState::Done } else { StepState::Now },
                },
                TrackStep {
                    title: tr("Your save").into(),
                    body: word.into(),
                    state: match (shared, ready) {
                        (false, _) => StepState::Later,
                        (true, true) => StepState::Done,
                        (true, false) => StepState::Now,
                    },
                },
                TrackStep {
                    title: tr("Play").into(),
                    body: tr(
                        "Continue loads your newest save, which after a sync is the multiplayer career.",
                    )
                    .into(),
                    state: if shared && ready {
                        StepState::Now
                    } else {
                        StepState::Later
                    },
                },
            ],
            p,
        );
        let edit = (room.host && room.host_edits)
            .then(|| room.slot.clone())
            .flatten()
            .map(|slot| {
                Button::new("f1m-mp-edit")
                    .ghost()
                    .icon(IconName::Database)
                    .label(tr("Edit in DB Editor"))
                    .disabled(closed || self.manager_running())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_page(Page::SaveEditor, cx);
                        this.open_career(slot.clone(), window, cx);
                    }))
            });
        let buttons = h_flex()
            .gap(px(8.))
            .items_center()
            .flex_wrap()
            .child(
                div()
                    .flex_1()
                    .min_w(px(200.))
                    .text_size(px(13.))
                    .text_color(p.text_muted)
                    .child(synced_line(room, now)),
            )
            .children(edit)
            .children(can_update_addons(room).then(|| {
                Button::new("f1m-mp-update-addons")
                    .ghost()
                    .icon(IconName::Package)
                    .label(tr("Update room addons"))
                    .tooltip(tr(
                        "Make the addons you have on now the room's, between sessions. The players get them before the \
                         next one.",
                    ))
                    .loading(m.working == Some(Work::UpdateAddons))
                    .disabled(closed || m.working.is_some() || self.manager_running())
                    .on_click(cx.listener(|this, _, _, cx| this.manager_update_room_addons(cx)))
            }))
            .child(
                Button::new("f1m-mp-sync")
                    .primary()
                    .icon(IconName::RefreshCw)
                    .label(tr("Sync now"))
                    .loading(v.busy)
                    .disabled(closed || v.busy || m.working.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.manager_sync_now(cx))),
            );
        v_flex()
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
            .child(
                v_flex()
                    .p(px(18.))
                    .gap(px(18.))
                    .child(head)
                    .child(steps)
                    .child(hint(
                        tr("Save in game before you quit: the launcher sends what you saved, and what you managed after the game's last save is lost."),
                        p,
                    )),
            )
            .child(
                div()
                    .px(px(18.))
                    .py(px(12.))
                    .border_t_1()
                    .border_color(p.border_variant)
                    .child(buttons),
            )
    }

    fn manager_seats(&self, room: &Room, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.manager;
        let online = &m.view.online;
        let taken = room.members.iter().map(|seat| {
            let who = Person {
                id: seat.user.clone(),
                name: seat.name.clone(),
                avatar: None,
                host: seat.host,
                friend: false,
                me: seat.user == room.user,
            };
            let (word, mood) = standing_word(seat.standing);
            let dot = online.get(&seat.user).map(|on| {
                div().size(px(7.)).flex_shrink_0().rounded_full().bg(if *on {
                    p.success
                } else {
                    p.text_placeholder
                })
            });
            let person = h_flex()
                .gap(px(6.))
                .items_center()
                .min_w_0()
                .child(self.person_avatar("f1m-mp-seat", &who, 20., p, cx))
                .child(
                    self.person_name("f1m-mp-seat", &who, (13., p.text), p, cx)
                        .font_weight(FontWeight::MEDIUM),
                )
                .children(dot);
            let team = seat
                .team_name
                .clone()
                .unwrap_or_else(|| tr("No team yet").to_owned());
            let card = SeatCard::new(SharedString::from(format!("f1m-mp-seat-{}", seat.user)), team)
                .colour(seat.team.and_then(team_colour))
                .logo(seat.team.and_then(|t| m.shown.logos.get(&t).cloned()))
                .who(person)
                .status(word, mood_colour(mood, p));
            let card = if seat.host { card.tag(tr("Host")) } else { card };
            let card = if who.me { card.tag(tr("You")) } else { card };
            card.into_any_element()
        });
        let open: Vec<AnyElement> = match &room.open_seats {
            Some(seats) => seats
                .iter()
                .map(|seat| {
                    SeatCard::new(
                        SharedString::from(format!("f1m-mp-open-team-{}", seat.team)),
                        seat.name.clone(),
                    )
                    .open(true)
                    .colour(team_colour(seat.team))
                    .logo(m.shown.logos.get(&seat.team).cloned())
                    .who(
                        div()
                            .text_size(px(13.))
                            .text_color(p.text_placeholder)
                            .child(tr("Open seat")),
                    )
                    .status(tr("A player with the invite code can take it."), p.text_muted)
                    .into_any_element()
                })
                .collect(),
            None => (room.members.len()..SEATS as usize)
                .map(|i| {
                    SeatCard::new(SharedString::from(format!("f1m-mp-open-{i}")), tr("Open seat"))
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

    fn manager_room_rail(&self, room: &Room, p: Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let m = &self.manager;
        let now = crate::services::game::now_secs() as i64;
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
                                .text_size(px(13.))
                                .child(a.id.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(12.))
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
                d.child(
                    h_flex().child(
                        Button::new("f1m-mp-rail-get-addons")
                            .outline()
                            .tap_sm()
                            .icon(IconName::Download)
                            .label(tr("Get room addons"))
                            .loading(m.working == Some(Work::GetAddons))
                            .disabled(m.working.is_some())
                            .on_click(cx.listener(|this, _, _, cx| this.manager_get_room_addons(cx))),
                    ),
                )
            });
            rail.push(card.into_any_element());
        }
        let entry = |icon: IconName, title: String, when: String| {
            h_flex()
                .gap(px(10.))
                .items_start()
                .child(
                    Icon::new(icon)
                        .size(px(14.))
                        .text_color(p.text_placeholder)
                        .mt(px(2.)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(1.))
                        .child(div().text_size(px(13.)).line_height(px(18.)).child(title))
                        .child(div().text_size(px(12.)).text_color(p.text_muted).child(when)),
                )
        };
        let last = (room.at > 0 && !room.status.is_empty())
            .then(|| entry(IconName::RefreshCw, sentence(&room.status), ago(room.at, now)));
        let edits = room.edits.iter().rev().take(5).map(|e| {
            let title = match e.summary.trim() {
                "" => tr("The host edited the career.").to_owned(),
                s => trf!("The host edited the career: {summary}", summary = sentence(s)),
            };
            entry(
                IconName::Database,
                title,
                format!(
                    "{} \u{00b7} {}",
                    trf!("Version {version}", version = e.version),
                    ago(e.at, now)
                ),
            )
        });
        let log = rail_card(tr("SYNC LOG"), p)
            .gap(px(12.))
            .children(last)
            .children(edits);
        let log = match room.at <= 0 && room.edits.is_empty() {
            true => log.child(rail_note(tr("Not synced yet."), p)),
            false => log,
        };
        rail.push(log.into_any_element());
        rail.push(
            rail_card(tr("GOOD TO KNOW"), p)
                .child(hint(
                    tr("Steam Cloud uploads the room's save when the game exits, and may ask about a conflict if another computer changed it."),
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
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if self.games.active != GameId::F1Manager24 || self.navigation.page != Page::Multiplayer {
            return None;
        }
        let card = match self.manager.dialog.clone()? {
            Dialog::Create(c) => self.manager_create_dialog(&c, p, window.viewport_size().height, cx),
            Dialog::Join(j) => self.manager_join_dialog(&j, p, cx),
            Dialog::Rejoin => self.manager_rejoin_dialog(p, cx),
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
            .on_click(cx.listener(|this, _, window, cx| this.manager_join(window, cx)));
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
                        None => card.status(tr("Free"), p.success),
                    };
                    match free {
                        true => card
                            .on_click(cx.listener(move |this, _, _, cx| this.manager_pick_team(team, cx)))
                            .into_any_element(),
                        false => card.into_any_element(),
                    }
                }));
        let problems = blocked.then(|| {
            Callout::error(
                look.problems
                    .iter()
                    .map(|s| sentence(s))
                    .collect::<Vec<_>>()
                    .join(" "),
            )
            .title(tr("Your game can't play this career"))
        });
        let problems = problems.map(|c| match can_get_addons(look) {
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
        dialog_card(680., p)
            .child(self.dialog_head(
                badge(IconName::Users, 44., p).into_any_element(),
                room_name(&look.name),
                Some(trf!("Hosted by {host} \u{00b7} pick the team you manage", host = look.host)),
                p,
                cx,
            ))
            .children(problems)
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
                    .child(hint(
                        tr("Steam Cloud uploads the room's save when the game exits, and may ask about a conflict if another computer changed it."),
                        p,
                    )),
            )
            .children(self.manager.error.clone().map(Callout::error))
            .child(self.dialog_foot(join, cx))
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
            .children(self.manager.error.clone().map(Callout::error))
            .child(self.dialog_foot(join, cx))
    }
}
