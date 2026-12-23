use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::online::server::sign_in::Ban;
use swofty_core::social::{Friend, FriendRequest, clock};
use swofty_i18n::{tr, trf};

use super::format::{self, Line};
use super::friends::{banned_line, display_name};
use super::invite::{InviteTo, Start, Went, game_invite_sent, has_rooms, invite_for};
use super::room_chat::manager_lobby;
use super::session::{now_ms, now_secs};
use super::state::{Conversation, Load};
use crate::shell::games::SideState;
use crate::shell::{Page, Shell};
use crate::ui::kit::{Btn, DisplayText, Look, count_badge, find, surface, tab};
use crate::ui::motion::{self, Enter, Motion};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;
use crate::ui::{Segmented, tokens::radius};

pub(crate) const DOCK_OPEN: f32 = 320.;
pub(crate) const DOCK_RAIL: f32 = 72.;
/// The window width from which the dock starts open, unless the player opened or closed it.
const DOCK_ROOMY: f32 = 1440.;

const ROW_H: f32 = 54.;
const FACE: f32 = 38.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ChatTab {
    #[default]
    Room,
    Dm,
}

#[derive(Default)]
pub(crate) struct Dock {
    pub(crate) open: Option<bool>,
    pub(crate) coop: bool,
    pub(crate) tab: ChatTab,
    pub(crate) list_max: Pixels,
}

struct Lobby {
    code: String,
    name: String,
    coop: bool,
    seats: Option<u32>,
    members: Vec<super::room_chat::ChatMember>,
    shared_career: bool,
}

/// The game the lobby box's Play starts: F1 Manager 2024 for its shared career, when its copy is ready (`manager`), and
/// F1 25 for any other room, unless its session is busy.
pub(super) fn lobby_start(
    shared_career: bool,
    manager: Option<SideState>,
    f1_25_busy: bool,
) -> Option<Start> {
    if shared_career {
        (manager == Some(SideState::Ready)).then_some(Start::Side)
    } else {
        (!f1_25_busy).then_some(Start::F1_25)
    }
}

/// Whether the dock offers Co-op rather than Multiplayer: only F1 25 has the switch between them.
pub(super) fn offers_coop(game: GameId, switched: bool) -> bool {
    game == GameId::F1_25 && switched
}

impl Shell {
    fn dock_start(&self, shared_career: bool) -> Option<Start> {
        let manager = self.games.side_of(GameId::F1Manager24).map(|s| s.state());
        lobby_start(shared_career, manager, self.room_play_word().is_some())
    }

    fn dock_play(&mut self, shared_career: bool, window: &mut Window, cx: &mut Context<Self>) {
        match self.dock_start(shared_career) {
            Some(Start::Side) => self.manager_play_room(window, cx),
            Some(Start::F1_25) => self.play(window, cx),
            None => {}
        }
    }

    pub(crate) fn dock_is_open(&self) -> bool {
        self.social
            .dock
            .open
            .unwrap_or_else(|| self.signed_in() && self.layout.window_width >= DOCK_ROOMY)
    }

    pub(crate) fn dock_set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.social.dock.open = Some(open);
        cx.notify();
    }

    pub(crate) fn dock_width(&self) -> f32 {
        if self.dock_is_open() { DOCK_OPEN } else { DOCK_RAIL }
    }

    fn dock_chat_tab(&self) -> Option<ChatTab> {
        let room = self.room_code_in(self.games.active).is_some();
        let dm = self
            .social
            .selected
            .as_deref()
            .is_some_and(|id| self.social.data.friend(id).is_some());
        match (room, dm) {
            (true, true) => Some(self.social.dock.tab),
            (true, false) => Some(ChatTab::Room),
            (false, true) => Some(ChatTab::Dm),
            (false, false) => None,
        }
    }

    pub(crate) fn dock_shows_room_chat(&self) -> bool {
        self.signed_in() && self.dock_is_open() && self.dock_chat_tab() == Some(ChatTab::Room)
    }

    pub(crate) fn dock_shows_conversation(&self) -> bool {
        self.signed_in() && self.dock_is_open() && self.dock_chat_tab() == Some(ChatTab::Dm)
    }

    pub(crate) fn dock_open_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.social.dock.open = Some(true);
        self.social.dock.tab = ChatTab::Dm;
        self.social_select(id, window, cx);
    }

    fn dock_lobby(&self) -> Option<Lobby> {
        let game = self.games.active;
        let code = self.room_code_in(game)?;
        Some(match game {
            GameId::F1Manager24 => {
                let room = self.manager.view.room.as_ref()?;
                let members = manager_lobby(room, &self.manager.view.online);
                Lobby {
                    code,
                    name: room.name.clone(),
                    coop: false,
                    seats: None,
                    members,
                    shared_career: true,
                }
            }
            _ => {
                let info = self.rooms.shown_room()?;
                let members = self.chat_member_list();
                Lobby {
                    code,
                    name: info.name.clone(),
                    coop: self.rooms.coop_room(),
                    seats: Some(info.max_members),
                    members,
                    shared_career: false,
                }
            }
        })
    }

    fn member_avatar(&self, id: &str) -> Option<String> {
        self.rooms
            .room_members()
            .iter()
            .find(|m| m.id == id)
            .and_then(|m| m.avatar.clone())
            .or_else(|| self.known_card(id).and_then(|c| c.avatar))
    }

    pub(crate) fn dock_panel(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.social.dock.list_max = window.viewport_size().height * 0.24;
        if self.signed_in() {
            self.room_chat_prepare(window, cx);
        }
        let open = self.dock_is_open();
        let panel = if open {
            self.dock_open(p, window, cx)
        } else {
            self.dock_rail(p, cx)
        };
        let width = if open { DOCK_OPEN } else { DOCK_RAIL };
        Some(
            div()
                .h_full()
                .flex_shrink_0()
                .overflow_hidden()
                .child(panel.on_mouse_move(cx.listener(|this, _, _, cx| this.social_input(cx))))
                .spring_to("dock-width", width, None, motion::snappy(), |d, w| d.w(px(w)))
                .into_any_element(),
        )
    }

    fn dock_frame(&self, width: f32, p: Palette) -> Div {
        v_flex()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .bg(p.chrome)
            .border_l_1()
            .border_color(p.border_variant)
    }

    fn dock_rail(&mut self, p: Palette, cx: &mut Context<Self>) -> Div {
        let signed_in = self.signed_in();
        let d = &self.social.data;
        let (playing, rest) = d.by_game(self.games.active);
        let faces: Vec<&Friend> = playing.into_iter().chain(rest).chain(d.offline()).collect();
        let badge = self.social.unread_total();
        let toggle = div()
            .id("dock-expand")
            .relative()
            .size(px(44.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::CONTROL))
            .bg(p.surface)
            .text_color(p.text)
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr("Friends")).build(window, cx))
            .child(Icon::new(IconName::Users).size(px(20.)))
            .when(badge > 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(-4.))
                        .right(px(-6.))
                        .child(count_badge(badge, p)),
                )
            })
            .on_click(cx.listener(|this, _, _, cx| this.dock_set_open(true, cx)));
        let list = div()
            .id("dock-rail-faces")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .items_center()
                    .gap(px(8.))
                    .pt(px(12.))
                    .pb(px(12.))
                    .children(faces.into_iter().map(|f| {
                        let id = f.user.id.clone();
                        let selected = self.social.selected.as_deref() == Some(id.as_str());
                        let offline = !super::state::shows_online(&f.user);
                        div()
                            .id(SharedString::from(format!("dock-rail-{id}")))
                            .relative()
                            .cursor_pointer()
                            .p(px(2.))
                            .rounded_full()
                            .when(selected, |d| d.bg(p.selected))
                            .tooltip({
                                let name = display_name(&f.user);
                                move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(name.clone()).build(window, cx)
                                }
                            })
                            .child(
                                div()
                                    .when(offline, |d| d.opacity(0.6))
                                    .child(self.social_face_dot(&f.user, FACE, p.chrome, p)),
                            )
                            .when(f.unread > 0, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top(px(-4.))
                                        .right(px(-6.))
                                        .child(count_badge(f.unread as usize, p)),
                                )
                            })
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.dock_open_chat(&id, window, cx)),
                            )
                    })),
            );
        self.dock_frame(DOCK_RAIL, p)
            .items_center()
            .pt(px(12.))
            .child(toggle)
            .when(signed_in, |d| {
                d.child(div().w(px(36.)).h(px(1.)).mt(px(12.)).bg(p.border_variant))
                    .child(list)
            })
    }

    fn dock_open(&mut self, p: Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let head = h_flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .pl(px(18.))
            .pr(px(12.))
            .pt(px(12.))
            .child(div().display_bold(22.).child(tr("Friends")))
            .child(
                Btn::icon_only("dock-collapse", IconName::PanelRightClose, p)
                    .small()
                    .tooltip(tr("Hide friends"))
                    .on_click(cx.listener(|this, _, _, cx| this.dock_set_open(false, cx))),
            );
        let body = match self.social.load.clone() {
            Load::Ready => self.dock_ready(p, window, cx),
            Load::Loading => self.dock_note(tr("Loading friends…"), None, None, p),
            Load::Unavailable => self.dock_note(
                tr("Friends aren't available right now"),
                Some(tr("The server can't be reached, or it doesn't have friends yet.").to_owned()),
                Some(
                    Btn::new("dock-retry", tr("Retry"), p)
                        .icon(IconName::RefreshCw)
                        .on_click(cx.listener(|this, _, _, cx| this.social_retry_load(cx)))
                        .into_any_element(),
                ),
                p,
            ),
            Load::Banned(ban) if !ban.until.passed(now_secs()) => {
                self.dock_note(tr("Your account is banned"), Some(ban_line(&ban)), None, p)
            }
            Load::Off | Load::Banned(_) => self.dock_note(
                tr("Log in to see your friends"),
                Some(tr("Add friends, chat and invite them to rooms.").to_owned()),
                Some(
                    Btn::new("dock-log-in", tr("Log in"), p)
                        .go()
                        .icon(IconName::LogIn)
                        .on_click(cx.listener(|this, _, _, cx| this.open_login_sheet(cx)))
                        .into_any_element(),
                ),
                p,
            ),
        };
        self.dock_frame(DOCK_OPEN, p).child(head).child(body)
    }

    fn dock_note(&self, title: &str, body: Option<String>, action: Option<AnyElement>, p: Palette) -> Div {
        v_flex().flex_1().min_h_0().px(px(12.)).pt(px(8.)).child(
            surface(p)
                .p(px(18.))
                .gap(px(6.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(font_px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_owned()),
                )
                .children(body.map(|b| div().text_size(font_px(13.)).text_color(p.text_muted).child(b)))
                .children(action.map(|a| div().mt(px(10.)).child(a))),
        )
    }

    fn dock_ready(&mut self, p: Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let lobby = self.dock_lobby();
        let focused = self.social.ui.search.read(cx).focus_handle(cx).is_focused(window);
        let tools = h_flex()
            .flex_shrink_0()
            .gap(px(8.))
            .px(px(12.))
            .pb(px(6.))
            .child(div().flex_1().min_w_0().child(find(
                Input::new(&self.social.ui.search).appearance(false),
                focused,
                p,
            )))
            .child(
                Btn::icon_only("dock-add-friend", IconName::UserPlus, p)
                    .look(Look::Plain)
                    .tooltip(tr("Add friend"))
                    .on_click(cx.listener(|this, _, window, cx| this.social_open_add(window, cx))),
            );
        let people = self.dock_people(p, cx);
        let chat = self.dock_chat(p, window, cx);
        v_flex()
            .flex_1()
            .min_h_0()
            .when(has_rooms(self.games.active), |d| {
                d.child(self.dock_lobby_box(lobby, p, cx))
            })
            .child(tools)
            .child(people)
            .children(chat)
    }

    fn dock_lobby_box(&self, lobby: Option<Lobby>, p: Palette, cx: &mut Context<Self>) -> Div {
        let game = self.games.active;
        let coop_mode = match &lobby {
            Some(l) => l.coop,
            None => offers_coop(game, self.social.dock.coop),
        };
        let in_room = lobby.is_some();
        let shell = cx.entity();
        let switch = (game == GameId::F1_25).then(|| {
            let (a, b) = (shell.clone(), shell.clone());
            Segmented::new("dock-mode", p)
                .height(36.)
                .track(p.chrome)
                .fill()
                .item(tr("Multiplayer"), !coop_mode, move |_, cx| {
                    a.update(cx, |t, cx| {
                        if !t.rooms.in_room() {
                            t.social.dock.coop = false;
                            cx.notify();
                        }
                    })
                })
                .item(tr("Co-op"), coop_mode, move |_, cx| {
                    b.update(cx, |t, cx| {
                        if !t.rooms.in_room() {
                            t.social.dock.coop = true;
                            cx.notify();
                        }
                    })
                })
        });
        let title: SharedString = match &lobby {
            Some(l) => l.name.clone().into(),
            None => tr("Your lobby").into(),
        };
        let top = h_flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .mb(px(12.))
            .child(div().min_w_0().truncate().display_bold(26.).child(title))
            .children(lobby.as_ref().map(|l| {
                let manager = l.shared_career;
                Btn::new("dock-leave", tr("Leave"), p)
                    .small()
                    .look(Look::Plain)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if manager {
                            this.manager_leave(cx);
                        } else {
                            this.room_leave(cx);
                        }
                    }))
            }));
        let slots = self.dock_slots(lobby.as_ref(), coop_mode, p, cx);
        let action = match &lobby {
            Some(l) => {
                let shared = l.shared_career;
                let word = if l.shared_career || l.coop {
                    tr("Play")
                } else {
                    tr("Race")
                };
                Btn::new("dock-race", word, p)
                    .look(Look::Selected)
                    .icon(IconName::Play)
                    .full_width()
                    .disabled(self.dock_start(shared).is_none())
                    .on_click(cx.listener(move |this, _, window, cx| this.dock_play(shared, window, cx)))
            }
            None => {
                let (label, page) = if coop_mode {
                    (tr("Start a Co-op career"), Page::Coop)
                } else {
                    (tr("Find a room"), Page::Multiplayer)
                };
                Btn::new("dock-find-room", label, p)
                    .look(Look::Selected)
                    .full_width()
                    .on_click(cx.listener(move |this, _, _, cx| this.open_page(page, cx)))
            }
        };
        let _ = in_room;
        div()
            .flex_shrink_0()
            .m(px(12.))
            .mt(px(8.))
            .p(px(14.))
            .rounded(px(radius::PANEL))
            .bg(p.surface)
            .child(top)
            .children(switch)
            .child(slots)
            .child(action)
    }

    fn dock_slots(&self, lobby: Option<&Lobby>, coop: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let me = self.social.data.me.as_ref().map(|m| m.user.clone());
        let slot = |id: &str, face: AnyElement, label: String| {
            v_flex()
                .id(SharedString::from(format!("dock-slot-{id}")))
                .items_center()
                .gap(px(6.))
                .min_w_0()
                .text_size(font_px(12.))
                .text_color(p.text_muted)
                .child(face)
                .child(div().max_w_full().truncate().child(label))
        };
        let plus = |id: &'static str, label: &str| {
            let face = div()
                .size(px(48.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(p.hover)
                .border_1()
                .border_dashed()
                .border_color(p.text_placeholder)
                .text_color(p.text_muted)
                .child(Icon::new(IconName::Plus).size(px(18.)))
                .into_any_element();
            slot(id, face, label.to_owned())
                .cursor_pointer()
                .hover(move |s| s.text_color(p.text))
        };
        let my_face = || match &me {
            Some(user) => self.social_face(user, 48., p).into_any_element(),
            None => self
                .person_face(
                    "me",
                    &self.account.display_name().unwrap_or_default(),
                    None,
                    48.,
                    p,
                )
                .into_any_element(),
        };
        let mut cells: Vec<AnyElement> = Vec::new();
        match lobby {
            None => {
                let page = if coop { Page::Coop } else { Page::Multiplayer };
                cells.push(
                    div()
                        .child(slot("me", my_face(), tr("You").to_owned()))
                        .enter_nth("dock-slot-pop-me", 0, Enter::RISE),
                );
                for i in 0..3 {
                    cells.push(
                        plus(
                            ["dock-invite-a", "dock-invite-b", "dock-invite-c"][i],
                            tr("Invite"),
                        )
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(tr("Open a room to invite friends"))
                                .build(window, cx)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| this.open_page(page, cx)))
                        .into_any_element(),
                    );
                }
            }
            Some(l) => {
                let n = l.members.len();
                let full = l.seats.is_some_and(|s| n as u32 >= s);
                let show = if n > 4 || (n == 4 && !full && l.shared_career) {
                    3
                } else {
                    n.min(4)
                };
                for m in l.members.iter().take(show) {
                    let face = if m.me {
                        my_face()
                    } else {
                        self.person_face(&m.id, &m.name, self.member_avatar(&m.id).as_deref(), 48., p)
                            .into_any_element()
                    };
                    let name = if m.me {
                        tr("You").to_owned()
                    } else {
                        m.name.clone()
                    };
                    let at = cells.len();
                    cells.push(
                        div()
                            .child(
                                slot(&format!("m-{}", m.id), face, name)
                                    .when(!m.connected && !m.me, |d| d.opacity(0.5)),
                            )
                            .enter_nth(
                                SharedString::from(format!("dock-slot-pop-{}", m.id)),
                                at,
                                Enter::RISE,
                            ),
                    );
                }
                if n > show {
                    let face = div()
                        .size(px(48.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(p.hover)
                        .text_size(font_px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(format!("+{}", n - show))
                        .into_any_element();
                    cells.push(slot("more", face, tr("Drivers").to_owned()).into_any_element());
                } else if !full && cells.len() < 4 {
                    let code = l.code.clone();
                    let open = self.social.invites.open.is_some();
                    let in_room: Vec<&str> = l.members.iter().map(|m| m.id.as_str()).collect();
                    let invite = plus("dock-invite-room", tr("Invite")).on_click(cx.listener({
                        let code = code.clone();
                        move |this, _, _, cx| this.open_for(code.clone(), cx)
                    }));
                    cells.push(
                        div()
                            .relative()
                            .child(invite)
                            .when(open, |d| {
                                d.child(
                                    div().absolute().top_full().right_0().child(
                                        deferred(
                                            anchored()
                                                .anchor(Anchor::TopRight)
                                                .snap_to_window_with_margin(px(8.))
                                                .child(self.invite_panel(&code, &in_room, p, cx)),
                                        )
                                        .with_priority(1),
                                    ),
                                )
                            })
                            .into_any_element(),
                    );
                }
            }
        }
        div().grid().grid_cols(4).gap(px(8.)).my(px(14.)).children(cells)
    }

    fn dock_people(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let query = self.social.ui.search.read(cx).value().trim().to_lowercase();
        let d = &self.social.data;
        let hit = |name: &str, handle: &str| {
            query.is_empty() || name.to_lowercase().contains(&query) || handle.to_lowercase().contains(&query)
        };
        let (playing, rest) = d.by_game(self.games.active);
        let online: Vec<Friend> = playing
            .into_iter()
            .chain(rest)
            .filter(|f| hit(&f.user.name, &f.user.handle))
            .cloned()
            .collect();
        let offline: Vec<Friend> = d
            .offline()
            .into_iter()
            .filter(|f| hit(&f.user.name, &f.user.handle))
            .cloned()
            .collect();
        let incoming: Vec<FriendRequest> = d
            .incoming
            .iter()
            .filter(|r| hit(&r.user.name, &r.user.handle))
            .cloned()
            .collect();
        let outgoing: Vec<FriendRequest> = d
            .outgoing
            .iter()
            .filter(|r| hit(&r.user.name, &r.user.handle))
            .cloned()
            .collect();
        let nobody = d.friends.is_empty() && d.incoming.is_empty() && d.outgoing.is_empty();
        let now = now_secs();
        let head = |text: String| {
            div()
                .mx(px(6.))
                .mt(px(10.))
                .mb(px(4.))
                .text_size(font_px(13.))
                .text_color(p.text_placeholder)
                .child(text)
        };
        let requests = incoming.len() + outgoing.len();
        let row = |key: &str, at: usize, el: AnyElement| {
            div().child(el).enter_nth(
                SharedString::from(format!("dock-row-enter-{key}")),
                at,
                Enter::RISE,
            )
        };
        let list = v_flex()
            .px(px(12.))
            .pb(px(12.))
            .when(requests > 0, |l| {
                l.child(head(trf!("Requests, {count}", count = requests)))
                    .children(incoming.iter().enumerate().map(|(i, r)| {
                        row(
                            &r.id,
                            i,
                            self.dock_request(r, true, now, p, cx).into_any_element(),
                        )
                    }))
                    .children(outgoing.iter().enumerate().map(|(i, r)| {
                        row(
                            &r.id,
                            incoming.len() + i,
                            self.dock_request(r, false, now, p, cx).into_any_element(),
                        )
                    }))
            })
            .when(!online.is_empty(), |l| {
                l.child(head(trf!("Online, {count}", count = online.len())))
                    .children(online.iter().enumerate().map(|(i, f)| {
                        row(
                            &f.user.id,
                            requests + i,
                            self.dock_friend(f, false, now, p, cx).into_any_element(),
                        )
                    }))
            })
            .when(!offline.is_empty(), |l| {
                l.child(head(trf!("Offline, {count}", count = offline.len())))
                    .children(offline.iter().enumerate().map(|(i, f)| {
                        row(
                            &f.user.id,
                            requests + online.len() + i,
                            self.dock_friend(f, true, now, p, cx).into_any_element(),
                        )
                    }))
            })
            .when(nobody, |l| {
                l.child(
                    div()
                        .px(px(6.))
                        .py(px(12.))
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(tr("No friends yet. Add someone by their username.")),
                )
            })
            .when(!nobody && requests + online.len() + offline.len() == 0, |l| {
                l.child(
                    div()
                        .px(px(6.))
                        .py(px(12.))
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(tr("Nobody matches that search.")),
                )
            });
        div()
            .id("dock-people")
            .flex_1()
            .min_h(px(90.))
            .overflow_y_scroll()
            .track_scroll(&self.social.ui.rail)
            .child(list)
            .into_any_element()
    }

    fn dock_request(
        &self,
        r: &FriendRequest,
        incoming: bool,
        now: i64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let line = match incoming {
            true => trf!("Wants to be friends · {ago}", ago = format::short_ago(r.at, now)),
            false => tr("Request sent").to_owned(),
        };
        let (id, target) = (r.id.clone(), r.user.id.clone());
        h_flex()
            .id(SharedString::from(format!("dock-request-{id}")))
            .h(px(ROW_H))
            .px(px(6.))
            .gap(px(12.))
            .items_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(move |s| s.bg(p.surface))
            .on_click(cx.listener(move |this, _, _, cx| this.social_view_profile(&target, cx)))
            .child(self.social_face(&r.user, FACE, p))
            .child(name_lines(&display_name(&r.user), &line, false, p))
            .when(incoming, |d| {
                let accept = id.clone();
                d.child(
                    Btn::icon_only(
                        SharedString::from(format!("dock-accept-{id}")),
                        IconName::Check,
                        p,
                    )
                    .small()
                    .look(Look::Tint(p.success.opacity(0.18), p.success))
                    .tooltip(tr("Accept"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.social.accept_request(&accept, cx);
                    })),
                )
            })
            .child({
                let decline = id.clone();
                Btn::icon_only(SharedString::from(format!("dock-decline-{id}")), IconName::X, p)
                    .small()
                    .tooltip(if incoming { tr("Decline") } else { tr("Cancel") })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if incoming {
                            this.social.decline_request(&decline, cx);
                        } else {
                            this.social_cancel(&decline, cx);
                        }
                    }))
            })
    }

    fn dock_friend(
        &self,
        f: &Friend,
        dim: bool,
        now: i64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let game = self.games.active;
        let id = f.user.id.clone();
        let selected =
            self.dock_shows_conversation_with(&id) || self.social.selected.as_deref() == Some(id.as_str());
        let in_game = !dim
            && f.user
                .presence
                .as_ref()
                .and_then(|pr| pr.activity.as_ref())
                .is_some_and(|a| super::presence::in_game(a.kind));
        let line = format::status_line(&f.user, now);
        let room = self.room_code_in(game);
        let joinable = f
            .user
            .presence
            .as_ref()
            .and_then(|pr| pr.activity.as_ref())
            .and_then(|a| a.room.as_ref())
            .filter(|r| r.joinable)
            .filter(|r| match r.shared_career() {
                true => game == GameId::F1Manager24 && room.is_none(),
                false => game == GameId::F1_25 && room.is_none(),
            })
            .and_then(|r| Some((r.code.clone()?, r.shared_career())));
        let invite = (!dim && joinable.is_none()).then(|| {
            let to = invite_for(game, room.as_deref(), &f.user);
            let sent = to
                .as_ref()
                .is_some_and(|to| self.social.invites.invited(&id, to, std::time::Instant::now()));
            (to, sent)
        });
        let failed = invite
            .as_ref()
            .and_then(|(to, _)| self.social.invites.failed(&id, to.as_ref()?))
            .map(str::to_owned);
        let open = id.clone();
        let button = match (joinable, invite) {
            (Some((code, shared)), _) => Some(
                Btn::new(SharedString::from(format!("dock-join-{id}")), tr("Join"), p)
                    .small()
                    .go()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.social_join_room(code.clone(), shared, window, cx);
                    })),
            ),
            (None, Some((Some(to), sent))) => {
                let friend = id.clone();
                let tip = match &to {
                    InviteTo::Game(g) => Some(game_invite_sent(*g)),
                    InviteTo::Room(_) => None,
                };
                Some(
                    Btn::new(
                        SharedString::from(format!("dock-invite-{id}")),
                        if sent { tr("Invited") } else { tr("Invite") },
                        p,
                    )
                    .small()
                    .disabled(sent)
                    .map(|b| match failed.clone().or(tip.filter(|_| sent)) {
                        Some(t) => b.tooltip(t),
                        None => b,
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        match to.clone() {
                            InviteTo::Room(code) => this.invite(friend.clone(), code, cx),
                            InviteTo::Game(g) => this.invite_to_game(friend.clone(), g, cx),
                        }
                    })),
                )
            }
            (None, Some((None, _))) if has_rooms(game) && room.is_none() && shows_invite(&f.user) => Some(
                Btn::new(SharedString::from(format!("dock-invite-{id}")), tr("Invite"), p)
                    .small()
                    .tooltip(tr("Open a room to invite friends"))
                    .on_click(cx.listener({
                        let friend = id.clone();
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.note_invite(
                                &friend,
                                None,
                                &Went::Not("no room is open, so its page opened"),
                            );
                            let page = if offers_coop(this.games.active, this.social.dock.coop) {
                                Page::Coop
                            } else {
                                Page::Multiplayer
                            };
                            this.open_page(page, cx);
                        }
                    })),
            ),
            _ => None,
        };
        let unread = f.unread as usize;
        h_flex()
            .id(SharedString::from(format!("dock-friend-{id}")))
            .h(px(ROW_H))
            .px(px(6.))
            .gap(px(12.))
            .items_center()
            .rounded(px(8.))
            .cursor_pointer()
            .when(selected, |d| d.bg(p.surface))
            .when(!selected, |d| d.hover(move |s| s.bg(p.surface)))
            .on_click(cx.listener(move |this, _, window, cx| this.dock_open_chat(&open, window, cx)))
            .child(div().when(dim, |d| d.opacity(0.7)).child(self.social_face_dot(
                &f.user,
                FACE,
                if selected { p.surface } else { p.chrome },
                p,
            )))
            .child(match &failed {
                Some(why) => name_lines_in(&display_name(&f.user), why, p.warning),
                None => name_lines(&display_name(&f.user), &line, in_game, p).when(dim, |d| d.opacity(0.85)),
            })
            .when(unread > 0, |d| {
                d.child(div().child(count_badge(unread, p)).enter(
                    SharedString::from(format!("dock-unread-{id}-{unread}")),
                    Enter::Rise(5.),
                ))
            })
            .children(button)
    }

    fn dock_shows_conversation_with(&self, id: &str) -> bool {
        self.dock_shows_conversation() && self.social.selected.as_deref() == Some(id)
    }

    fn dock_chat(&mut self, p: Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab_now = self.dock_chat_tab()?;
        let both = self.room_code_in(self.games.active).is_some()
            && self
                .social
                .selected
                .as_deref()
                .is_some_and(|id| self.social.data.friend(id).is_some());
        let friend = self
            .social
            .selected
            .as_deref()
            .and_then(|id| self.social.data.friend(id))
            .cloned();
        let accent = if self.social.dock.coop || self.rooms.coop_room() {
            p.tab_coop
        } else {
            p.tab_multiplayer
        };
        let tabs = both.then(|| {
            let unread = self.room_chat_unread();
            h_flex()
                .flex_shrink_0()
                .h(px(40.))
                .px(px(8.))
                .border_b_1()
                .border_color(p.border_variant)
                .child(
                    div().flex_1().flex().justify_center().child(
                        tab(
                            "dock-tab-room",
                            tr("Room"),
                            (unread > 0).then(|| unread.to_string().into()),
                            tab_now == ChatTab::Room,
                            accent,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.social.dock.tab = ChatTab::Room;
                            cx.notify();
                        })),
                    ),
                )
                .child(
                    div().flex_1().flex().justify_center().child(
                        tab(
                            "dock-tab-dm",
                            friend.as_ref().map(|f| display_name(&f.user)).unwrap_or_default(),
                            None,
                            tab_now == ChatTab::Dm,
                            accent,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.social.dock.tab = ChatTab::Dm;
                            cx.notify();
                        })),
                    ),
                )
        });
        let body = match tab_now {
            ChatTab::Room => self.dock_room_chat(p, cx).into_any_element(),
            ChatTab::Dm => self.dock_conversation(friend?, p, window, cx),
        };
        Some(
            v_flex()
                .flex_none()
                .border_t_1()
                .border_color(p.border_variant)
                .bg(p.surface)
                .children(tabs)
                .child(body)
                .into_any_element(),
        )
    }

    fn dock_room_chat(&mut self, p: Palette, cx: &mut Context<Self>) -> Div {
        let Some(lobby) = self.dock_lobby() else {
            return v_flex();
        };
        let code = lobby.code.clone();
        let in_room: Vec<String> = lobby.members.iter().map(|m| m.id.clone()).collect();
        let count = lobby.members.len();
        let line = match lobby.seats {
            Some(max) => trf!("{count} of {max} drivers", count = count, max = max),
            None => trf!("{count} in the room", count = count),
        };
        let open = self.social.invites.open.is_some();
        let head = h_flex()
            .flex_shrink_0()
            .gap(px(12.))
            .items_center()
            .pl(px(16.))
            .pr(px(8.))
            .py(px(10.))
            .child(
                div()
                    .size(px(32.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .bg(p.hover)
                    .text_color(p.tab_multiplayer)
                    .child(Icon::new(IconName::Flag).size(px(16.))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(font_px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(trf!("{name} room", name = lobby.name)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(font_px(13.))
                            .text_color(p.text_muted)
                            .child(line),
                    ),
            )
            .child(
                div()
                    .relative()
                    .child(
                        Btn::icon_only("dock-room-invite", IconName::UserPlus, p)
                            .small()
                            .selected(open)
                            .tooltip(tr("Invite friends"))
                            .on_click(cx.listener({
                                let code = code.clone();
                                move |this, _, _, cx| this.open_for(code.clone(), cx)
                            })),
                    )
                    .when(open, |d| {
                        let refs: Vec<&str> = in_room.iter().map(String::as_str).collect();
                        d.child(
                            div().absolute().top_full().right_0().child(
                                deferred(
                                    anchored()
                                        .anchor(Anchor::BottomRight)
                                        .snap_to_window_with_margin(px(8.))
                                        .child(self.invite_panel(&code, &refs, p, cx)),
                                )
                                .with_priority(1),
                            ),
                        )
                    }),
            );
        v_flex().child(head).child(self.room_chat_dock(p, cx))
    }

    fn dock_conversation(
        &mut self,
        friend: Friend,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let _ = window;
        let now = now_secs();
        let id = friend.user.id.clone();
        let user = friend.user.clone();
        let in_game = user
            .presence
            .as_ref()
            .and_then(|pr| pr.activity.as_ref())
            .is_some_and(|a| super::presence::in_game(a.kind));
        let menu_open = self.social.ui.menu;
        let head = h_flex()
            .flex_shrink_0()
            .gap(px(12.))
            .items_center()
            .pl(px(16.))
            .pr(px(8.))
            .py(px(10.))
            .child(self.social_face_dot(&user, 32., p.surface, p))
            .child(name_lines(
                &display_name(&user),
                &format::status_line(&user, now),
                in_game,
                p,
            ))
            .child(
                Btn::icon_only("dock-dm-profile", IconName::CircleUser, p)
                    .small()
                    .tooltip(tr("View profile"))
                    .on_click(cx.listener({
                        let id = id.clone();
                        move |this, _, _, cx| this.social_view_profile(&id, cx)
                    })),
            )
            .child(
                div()
                    .relative()
                    .child(
                        Btn::icon_only("dock-dm-more", IconName::Ellipsis, p)
                            .small()
                            .selected(menu_open)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.social.ui.menu = !this.social.ui.menu;
                                cx.notify();
                            })),
                    )
                    .when(menu_open, |d| d.child(self.friend_menu(&user, true, p, cx))),
            )
            .child(
                Btn::icon_only("dock-dm-close", IconName::X, p)
                    .small()
                    .tooltip(tr("Close"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.social.selected = None;
                        this.social.ui.menu = false;
                        this.social.dock.tab = ChatTab::Room;
                        cx.notify();
                    })),
            );
        let conversation = self
            .social
            .data
            .conversations
            .get(&id)
            .cloned()
            .unwrap_or_default();
        let me = self.social.data.me_id().unwrap_or_default().to_owned();
        v_flex()
            .child(head)
            .child(self.dock_messages(&user.id, &conversation, &me, p, cx))
            .child(self.dock_composer(&user.id, p, cx))
            .enter(
                SharedString::from(format!("dock-conversation-{id}")),
                Enter::FromRight(18.),
            )
    }

    fn dock_messages(
        &self,
        friend: &str,
        c: &Conversation,
        me: &str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let offset = clock::offset(now_secs());
        let lines = format::lines(&c.messages, now_ms(), offset);
        let seen = c.seen(me).map(str::to_owned);
        let mut rows: Vec<AnyElement> = Vec::with_capacity(lines.len() + 2);
        for (i, line) in lines.iter().enumerate() {
            match line {
                Line::Day(label) => rows.push(
                    div()
                        .w_full()
                        .pt(px(6.))
                        .text_size(font_px(13.))
                        .text_center()
                        .text_color(p.text_placeholder)
                        .child(label.clone())
                        .into_any_element(),
                ),
                Line::Message { message, .. } => {
                    let mine = message.from == me;
                    let body = match message.removed {
                        true => div()
                            .text_size(font_px(14.))
                            .italic()
                            .text_color(p.text_placeholder)
                            .child(tr("Message removed by staff"))
                            .into_any_element(),
                        false => self.message_body(
                            &format!("dock-msg-{i}"),
                            &message.body,
                            if mine { p.on_accent } else { p.text },
                            p,
                            cx,
                        ),
                    };
                    let latest = i + 1 == lines.len();
                    let bubble = bubble(mine, 1.0, body, p);
                    rows.push(if latest && !mine {
                        bubble.enter(
                            SharedString::from(format!("dock-message-{}", message.id)),
                            Enter::Rise(8.),
                        )
                    } else {
                        bubble.into_any_element()
                    });
                    if mine && seen.as_deref() == Some(message.id.as_str()) && c.pending.is_empty() {
                        rows.push(
                            div()
                                .self_end()
                                .text_size(font_px(11.))
                                .text_color(p.text_placeholder)
                                .child(tr("Seen"))
                                .into_any_element(),
                        );
                    }
                }
            }
        }
        for pending in &c.pending {
            let body = self.message_body(
                &format!("dock-pending-{}", pending.nonce),
                &pending.body,
                p.on_accent,
                p,
                cx,
            );
            let (nonce, id) = (pending.nonce.clone(), friend.to_owned());
            rows.push(
                v_flex()
                    .w_full()
                    .items_end()
                    .gap(px(2.))
                    .child(bubble(
                        true,
                        if pending.failed.is_some() { 1.0 } else { 0.6 },
                        body,
                        p,
                    ))
                    .when_some(pending.failed.clone(), |d, why| {
                        d.child(
                            h_flex()
                                .gap(px(6.))
                                .text_size(font_px(12.))
                                .text_color(p.error)
                                .child(tr("Couldn't send"))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("dock-retry-{nonce}")))
                                        .cursor_pointer()
                                        .underline()
                                        .child(tr("Retry"))
                                        .on_click(cx.listener({
                                            let nonce = nonce.clone();
                                            move |this, _, _, cx| this.social_retry(&id, &nonce, cx)
                                        })),
                                )
                                .child(div().text_color(p.text_placeholder).truncate().child(why)),
                        )
                    })
                    .enter(
                        SharedString::from(format!("dock-pending-enter-{nonce}")),
                        Enter::Rise(8.),
                    ),
            );
        }
        let id = friend.to_owned();
        div()
            .id("dock-dm-scroll")
            .min_h(px(110.))
            .max_h(self.social.dock.list_max)
            .overflow_y_scroll()
            .track_scroll(&self.social.ui.messages)
            .child(
                v_flex()
                    .min_h_full()
                    .justify_end()
                    .gap(px(6.))
                    .px(px(16.))
                    .py(px(8.))
                    .when(c.more, |d| {
                        d.child(
                            div().flex().justify_center().child(
                                Btn::new(
                                    "dock-older",
                                    if c.loading {
                                        tr("Loading…")
                                    } else {
                                        tr("Load older messages")
                                    },
                                    p,
                                )
                                .small()
                                .ghost()
                                .disabled(c.loading)
                                .on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.social_load_messages(&id, true, cx)
                                    }),
                                ),
                            ),
                        )
                    })
                    .when(c.messages.is_empty() && c.pending.is_empty() && c.loaded, |d| {
                        d.child(
                            div()
                                .py(px(12.))
                                .text_size(font_px(13.))
                                .text_center()
                                .text_color(p.text_placeholder)
                                .child(tr("No messages yet. Say hello.")),
                        )
                    })
                    .children(rows),
            )
    }

    fn dock_composer(&self, id: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let allowed = self.social_can_message(id);
        let now = now_secs();
        let shut = match allowed {
            false => Some(tr("You can only message friends.").to_owned()),
            true => self
                .social
                .muted_now()
                .and_then(|m| format::ends(m.until, now, clock::offset(now)))
                .map(|ends| trf!("You're muted {ends}, so you can't send messages.", ends = ends)),
        };
        let text = self.social.ui.composer.read(cx).value();
        let count = text.chars().count();
        let over = count > super::chat::MAX_BODY;
        let name = self
            .social
            .data
            .friend(id)
            .map(|f| display_name(&f.user))
            .unwrap_or_default();
        let _ = name;
        v_flex()
            .flex_shrink_0()
            .px(px(12.))
            .pt(px(8.))
            .pb(px(12.))
            .gap(px(4.))
            .child(match shut {
                None => h_flex()
                    .gap(px(6.))
                    .items_end()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .rounded(px(radius::CONTROL))
                            .bg(p.background)
                            .px(px(12.))
                            .py(px(7.))
                            .child(Textarea::new(&self.social.ui.composer).appearance(false)),
                    )
                    .child(
                        Btn::icon_only("dock-dm-send", IconName::SendHorizontal, p)
                            .look(Look::Go)
                            .tooltip(tr("Send"))
                            .disabled(text.trim().is_empty() || over)
                            .on_click(cx.listener(|this, _, window, cx| this.social_send(window, cx))),
                    )
                    .into_any_element(),
                Some(line) => div()
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(p.background)
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(line)
                    .into_any_element(),
            })
            .when_some(
                self.social
                    .ui
                    .blocked
                    .as_ref()
                    .filter(|b| allowed && b.conversation == id)
                    .map(|b| b.message.clone()),
                |d, message| d.child(div().text_size(font_px(12.)).text_color(p.error).child(message)),
            )
            .when(count > 900, |d| {
                d.child(
                    div()
                        .text_size(font_px(11.))
                        .text_color(if over { p.error } else { p.text_placeholder })
                        .child(format!("{count}/{}", super::chat::MAX_BODY)),
                )
            })
    }
}

fn shows_invite(user: &swofty_core::social::UserCard) -> bool {
    super::state::shows_online(user)
}

fn ban_line(ban: &Ban) -> String {
    banned_line(ban, now_secs(), clock::offset(now_secs()))
}

fn name_lines(name: &str, line: &str, green: bool, p: Palette) -> Div {
    name_lines_in(name, line, if green { p.success } else { p.text_muted })
}

fn name_lines_in(name: &str, line: &str, colour: Hsla) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(font_px(14.))
                .font_weight(FontWeight::MEDIUM)
                .truncate()
                .child(name.to_owned()),
        )
        .child(
            div()
                .text_size(font_px(13.))
                .text_color(colour)
                .truncate()
                .child(line.to_owned()),
        )
}

fn bubble(mine: bool, opacity: f32, body: AnyElement, p: Palette) -> Div {
    div().w_full().flex().when(mine, |d| d.justify_end()).child(
        div()
            .max_w(relative(0.85))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(radius::SURFACE))
            .bg(if mine { p.accent } else { p.hover })
            .opacity(opacity)
            .child(body),
    )
}
