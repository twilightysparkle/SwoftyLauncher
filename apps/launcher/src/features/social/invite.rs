//! Invites: the room header's Invite friends popover, sending a room invite or a game invite, joining a room from
//! one, and playing a game from one.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::social::client::SocialError;
use swofty_core::social::{Friend, Friendship, RoomRef, Status, UserCard};
use swofty_i18n::{tr, trf};

use super::profile::presence_line;
use super::state::shows_online;
use crate::app::app_log::note;
use crate::shell::games::SideState;
use crate::shell::notices::{Notification, Notify};
use crate::shell::tabs::room_home;
use crate::shell::{PlayState, Shell};
use crate::ui::label;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::{Palette, SCROLLBAR_GAP, ScrollArea};

/// How long an invited friend's button stays on "Invited".
const COOLDOWN: Duration = Duration::from_secs(60);
const WIDTH: f32 = 320.;

/// What an invite asks a friend to: the room this launcher is in, or a game outside a room.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum InviteTo {
    Room(String),
    Game(GameId),
}

type Key = (String, InviteTo);

impl InviteTo {
    /// What the invite is remembered by: one friend and one room, or one friend and one game.
    fn key(&self, user: &str) -> Key {
        (user.to_owned(), self.clone())
    }
}

/// Whether friends are invited to `game` itself, to meet through its own Steam multiplayer: not in the games with
/// rooms ([`has_rooms`]), F1 25 and F1 Manager 2024, which has no Steam multiplayer either.
pub(crate) fn takes_game_invites(game: GameId) -> bool {
    !has_rooms(game)
}

/// Whether friends meet in `game` through the launcher's rooms: F1 25's race and Co-op rooms, and F1 Manager 2024's
/// shared careers.
pub(crate) fn has_rooms(game: GameId) -> bool {
    matches!(game, GameId::F1_25 | GameId::F1Manager24)
}

/// What the conversation header can invite `user` to while the launcher shows `shown`: in a game with rooms the room
/// of that game this launcher is in (`room`), when they aren't in it; in a game that takes game invites, that game.
/// Only someone online, away or busy can be invited.
pub(crate) fn invite_for(shown: GameId, room: Option<&str>, user: &UserCard) -> Option<InviteTo> {
    let presence = user.presence.as_ref()?;
    if !matches!(presence.status, Status::Online | Status::Away | Status::Dnd) {
        return None;
    }
    if !has_rooms(shown) {
        return takes_game_invites(shown).then_some(InviteTo::Game(shown));
    }
    let code = room?;
    let theirs = presence
        .activity
        .as_ref()
        .and_then(|a| a.room.as_ref())
        .and_then(|r| r.code.as_deref());
    (theirs != Some(code)).then(|| InviteTo::Room(code.to_owned()))
}

/// What the room of a room invite plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InvitedRoom {
    Race,
    Coop,
    /// An F1 Manager 2024 career.
    SharedCareer,
}

/// The code of the room `n` invites to, and what it plays. A room whose kind can't be read is a race room until the
/// room server says what it is.
pub(crate) fn invited_room(n: &swofty_core::social::Notification) -> Option<(String, InvitedRoom)> {
    let room = n.data.get("room")?;
    let code = room.get("code")?.as_str()?.to_owned();
    let kind = serde_json::from_value::<RoomRef>(room.clone()).unwrap_or_default();
    let kind = if kind.shared_career() {
        InvitedRoom::SharedCareer
    } else if kind.coop() {
        InvitedRoom::Coop
    } else {
        InvitedRoom::Race
    };
    Some((code, kind))
}

/// Whether a friend is in the room `code` and it is a co-op room. A room no friend is known to be in is not: it
/// opens on the Multiplayer page, until the room server says what it is.
pub(crate) fn friend_in_coop(friends: &[Friend], code: &str) -> bool {
    friends
        .iter()
        .filter_map(|f| f.user.presence.as_ref()?.activity.as_ref()?.room.as_ref())
        .any(|r| r.coop() && r.code.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(code)))
}

/// The game a game invite asks to play, when this launcher knows it.
pub(crate) fn invited_game(n: &swofty_core::social::Notification) -> Option<GameId> {
    n.data
        .get("game")
        .and_then(serde_json::Value::as_str)
        .and_then(GameId::parse)
}

/// What a game invite's Play does once its game is on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InvitePlay {
    /// The game came up at once: Play is pressed as the click asked.
    Play,
    /// The game came up only once the Addon Browser had finished, maybe minutes later: Play stands out with a notice
    /// and the player presses it. A game never starts on its own.
    Prompt,
}

/// What a game invite's Play does, from whether the change of game had to wait.
pub(crate) fn invite_play(waited: bool) -> InvitePlay {
    if waited {
        InvitePlay::Prompt
    } else {
        InvitePlay::Play
    }
}

/// The game a game invite's Play starts once its game is on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Start {
    /// The side game on screen, whose copy is ready.
    Side,
    /// F1 25, ready to play.
    F1_25,
}

/// What an invite's Play starts once its game is on screen: nothing after a wait ([`InvitePlay::Prompt`]); else the
/// side game when its copy is ready (`side`), or F1 25 when it is (`f1_25_ready`).
pub(crate) fn invite_start(step: InvitePlay, side: Option<SideState>, f1_25_ready: bool) -> Option<Start> {
    match (step, side) {
        (InvitePlay::Prompt, _) => None,
        (InvitePlay::Play, Some(SideState::Ready)) => Some(Start::Side),
        (InvitePlay::Play, Some(_)) => None,
        (InvitePlay::Play, None) => f1_25_ready.then_some(Start::F1_25),
    }
}

/// The notice for an invite whose game came up after a wait.
pub(crate) fn invite_prompt(name: &str) -> String {
    trf!("{name} invited you: press Play when you're ready", name = name)
}

/// What the sender of a game invite reads once it went: how to play together from there.
pub(crate) fn game_invite_sent(game: GameId) -> String {
    trf!(
        "Invited. Start {game} and send them a Steam invite from the game.",
        game = game.info().name
    )
}

/// What became of an invite, for the launcher's log.
#[derive(Debug)]
pub(crate) enum Went<'a> {
    Sent,
    Failed(&'a SocialError),
    /// Nothing was sent, and why.
    Not(&'a str),
}

impl fmt::Display for Went<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let e = match self {
            Went::Sent => return f.write_str("sent"),
            Went::Not(why) => return write!(f, "not sent: {why}"),
            Went::Failed(e) => e,
        };
        let why = match e {
            SocialError::Api(e) => e.message.as_str(),
            SocialError::Banned(_) => "the account is banned",
            SocialError::Muted(_) => "the account can't post",
            SocialError::Blocked(_) => "the text was turned down",
            SocialError::Unavailable => "the server has no invites",
        };
        match e.status() {
            0 => write!(f, "failed: {why}"),
            s if s >= 500 => write!(f, "failed ({s}): {why}"),
            s => write!(f, "refused ({s}): {why}"),
        }
    }
}

/// The log's line for an invite made while `game` was on screen. It never names the friend, the account or the room.
struct InviteLine<'a> {
    to: &'a InviteTo,
    game: GameId,
    online: bool,
    went: &'a Went<'a>,
}

impl fmt::Display for InviteLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.to {
            InviteTo::Game(_) => "game invite",
            InviteTo::Room(_) => "room invite",
        };
        let friend = if self.online { "online" } else { "offline" };
        let (game, went) = (self.game.info().name, self.went);
        write!(f, "social: {what} in {game}, friend {friend}: {went}")
    }
}

fn invite_line(to: &InviteTo, game: GameId, online: bool, went: &Went<'_>) -> String {
    InviteLine {
        to,
        game,
        online,
        went,
    }
    .to_string()
}

/// The invite popover and who was invited to what, when.
#[derive(Default)]
pub(crate) struct Invites {
    /// The room the popover invites to, while it is open.
    pub(crate) open: Option<String>,
    sent: HashMap<Key, Instant>,
    /// Why an invite didn't go out, until it is tried again or its minute is over.
    failed: HashMap<Key, String>,
    /// The people the player asked to be friends with here.
    requested: HashSet<String>,
}

impl Invites {
    /// Follows a friendship change made elsewhere.
    pub(crate) fn followed(&mut self, user: &str, after: Friendship) {
        match after {
            Friendship::Outgoing => self.requested.insert(user.to_owned()),
            _ => self.requested.remove(user),
        };
    }

    pub(crate) fn requested(&self, user: &str) -> bool {
        self.requested.contains(user)
    }

    /// Whether `user` was invited to `to` within the last minute.
    pub(crate) fn invited(&self, user: &str, to: &InviteTo, now: Instant) -> bool {
        self.sent
            .get(&to.key(user))
            .is_some_and(|at| now.duration_since(*at) < COOLDOWN)
    }

    /// Why the last invite of `user` to `to` didn't go out.
    pub(crate) fn failed(&self, user: &str, to: &InviteTo) -> Option<&str> {
        self.failed.get(&to.key(user)).map(String::as_str)
    }

    fn sending(&mut self, key: Key, now: Instant) {
        self.failed.remove(&key);
        self.sent.insert(key, now);
    }

    fn refused(&mut self, key: Key, why: String) {
        self.sent.remove(&key);
        self.failed.insert(key, why);
    }

    /// Drops what is known of an invite whose minute is over; one sent again since stays.
    fn forget(&mut self, key: &Key, now: Instant) {
        if self
            .sent
            .get(key)
            .is_none_or(|at| now.duration_since(*at) >= COOLDOWN)
        {
            self.sent.remove(key);
            self.failed.remove(key);
        }
    }
}

/// The friends the popover lists, online first and by name, leaving out who is in the room already.
pub(crate) fn invite_lists<'a>(
    friends: &'a [Friend],
    in_room: &[&str],
) -> (Vec<&'a Friend>, Vec<&'a Friend>) {
    let mut listed: Vec<&Friend> = friends
        .iter()
        .filter(|f| !in_room.contains(&f.user.id.as_str()))
        .collect();
    listed.sort_by_key(|f| f.user.name.to_lowercase());
    listed.into_iter().partition(|f| shows_online(&f.user))
}

impl Shell {
    /// Opens the Invite friends popover for the room with `code`, or closes it when it is open.
    pub(crate) fn open_for(&mut self, code: String, cx: &mut Context<Self>) {
        let invites = &mut self.social.invites;
        invites.open = match invites.open {
            Some(_) => None,
            None => Some(code),
        };
        cx.notify();
    }

    /// The code of the room of `game` this launcher is in: F1 25's room, or F1 Manager 2024's shared career.
    pub(crate) fn room_code_in(&self, game: GameId) -> Option<String> {
        match game {
            GameId::F1_25 => self
                .rooms
                .shown_room()
                .filter(|_| self.rooms.in_room())
                .map(|r| r.code.clone()),
            GameId::F1Manager24 => self.manager.view.open_room().map(|r| r.code.clone()),
            _ => None,
        }
    }

    /// Whether `user` is one of the player's friends.
    pub(crate) fn is_friend(&self, user: &str) -> bool {
        self.social.data.friend(user).is_some()
    }

    /// Invites the friend `user` to the room with `code`.
    pub(crate) fn invite(&mut self, user: String, code: String, cx: &mut Context<Self>) {
        self.send_invite(user, InviteTo::Room(code), cx);
    }

    /// Asks the friend `user` to play `game` together, outside a room.
    pub(crate) fn invite_to_game(&mut self, user: String, game: GameId, cx: &mut Context<Self>) {
        self.send_invite(user, InviteTo::Game(game), cx);
    }

    /// Logs what became of an invite to the friend `user`.
    fn note_invite(&self, user: &str, to: &InviteTo, went: &Went<'_>) {
        let online = self
            .social
            .data
            .friend(user)
            .is_some_and(|f| shows_online(&f.user));
        note(&invite_line(to, self.games.active, online, went));
    }

    fn send_invite(&mut self, user: String, to: InviteTo, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.social.invites.invited(&user, &to, now) {
            self.note_invite(&user, &to, &Went::Not("invited within the last minute"));
            return;
        }
        let key = to.key(&user);
        self.social.invites.sending(key.clone(), now);
        self.forget_invite_later(key.clone(), cx);
        cx.notify();
        if super::mock() {
            if let InviteTo::Game(game) = to {
                self.account
                    .toasts
                    .push(Notification::success(game_invite_sent(game)));
            }
            return;
        }
        let Some(client) = super::client(self) else {
            self.social
                .invites
                .refused(key, tr("Sign in to invite friends.").to_owned());
            self.note_invite(&user, &to, &Went::Not("signed out"));
            return;
        };
        cx.spawn(async move |this, cx| {
            let send = to.clone();
            let friend = user.clone();
            let done = cx
                .background_executor()
                .spawn(async move {
                    match &send {
                        InviteTo::Room(code) => client.invite(&user, code),
                        InviteTo::Game(game) => client.invite_to_game(&user, game.id()),
                    }
                })
                .await;
            this.update(cx, |s, cx| {
                let went = done.as_ref().map_or_else(Went::Failed, |_| Went::Sent);
                s.note_invite(&friend, &to, &went);
                match (done, &to) {
                    (Ok(_), InviteTo::Game(game)) => {
                        s.account
                            .toasts
                            .push(Notification::success(game_invite_sent(*game)));
                    }
                    (Ok(_), InviteTo::Room(_)) => {}
                    (Err(e), _) => {
                        s.social.invites.refused(key, e.to_string());
                        s.account.toasts.push(Notification::warning(e.to_string()));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn forget_invite_later(&mut self, key: Key, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COOLDOWN).await;
            this.update(cx, |s, cx| {
                s.social.invites.forget(&key, Instant::now());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Joins the room an invite names, through the same flow as typing its code, and opens its page: Co-op for a
    /// `coop` room. A launcher that has a room already stays on its page and [`Shell::room_join_by_code`] answers.
    pub(crate) fn join_from_invite(
        &mut self,
        code: String,
        coop: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.room_taken() {
            self.open_page(room_home(coop, self.nav_mp(), self.nav_coop()), cx);
        }
        self.room_join_by_code(code, window, cx);
    }

    /// Plays the game a game invite is for: shows that game, then presses its Play when its copy is ready. A game
    /// that isn't on this computer is only shown; its page says how to get it. When the change of game waits for the
    /// Addon Browser, the game is only shown once it can be, with Play standing out and a notice ([`invite_play`]):
    /// a game never starts on its own after the click. The invite stays unread until its game is on screen.
    pub(crate) fn play_from_invite(
        &mut self,
        n: &swofty_core::social::Notification,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(game) = invited_game(n) else {
            return;
        };
        let id = n.id.clone();
        let name = n
            .actor
            .as_ref()
            .map_or_else(|| tr("A friend").to_owned(), super::friends::display_name);
        let step = invite_play(self.switch_waits(game));
        self.show_game_then(game, window, cx, move |shell, window, cx| {
            shell.social.read_notification(&id, cx);
            if step == InvitePlay::Prompt {
                shell.games.invited = Some(game);
                window.notify(Notification::info(invite_prompt(&name)), cx);
                cx.notify();
            }
            let side = shell.games.side_of(game).map(|s| s.state());
            match invite_start(step, side, matches!(shell.play_state(), PlayState::Ready)) {
                Some(Start::Side) => shell.play_side(window, cx),
                Some(Start::F1_25) => shell.play(window, cx),
                None => {}
            }
        });
    }

    /// The room header's Invite friends button, with its popover under it while it is open.
    pub(crate) fn invite_button(
        &self,
        code: String,
        in_room: &[&str],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.social.invites.open.is_some();
        let toggle = code.clone();
        let button = Button::new("room-invite")
            .outline()
            .icon(IconName::UserPlus)
            .label(tr("Invite friends"))
            .selected(open)
            .on_click(cx.listener(move |this, _, _, cx| this.open_for(toggle.clone(), cx)));
        div()
            .relative()
            .child(button)
            .when(open, |d| {
                d.child(
                    div().absolute().top_full().right_0().child(
                        deferred(
                            anchored()
                                .anchor(Anchor::TopRight)
                                .snap_to_window_with_margin(px(8.))
                                .child(self.invite_panel(&code, in_room, p, cx)),
                        )
                        .with_priority(1),
                    ),
                )
            })
            .into_any_element()
    }

    pub(super) fn invite_panel(
        &self,
        code: &str,
        in_room: &[&str],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let invites = &self.social.invites;
        let (online, offline) = invite_lists(&self.social.data.friends, in_room);
        let now = Instant::now();
        let to = InviteTo::Room(code.to_owned());
        let row = |f: &Friend, reachable: bool, cx: &mut Context<Self>| {
            let id = f.user.id.clone();
            let invited = invites.invited(&id, &to, now);
            let failed = invites.failed(&id, &to).map(str::to_owned);
            let (user, code) = (id.clone(), code.to_owned());
            h_flex()
                .pl(px(12.))
                .pr(px(SCROLLBAR_GAP + 4.))
                .py(px(8.))
                .gap(px(10.))
                .items_center()
                .when(!reachable, |d| d.opacity(0.5))
                .child(self.social_face_dot(&f.user, 30., p.elevated, p))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(font_px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(f.user.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(font_px(12.))
                                .text_color(p.text_muted)
                                .truncate()
                                .child(
                                    f.user
                                        .presence
                                        .as_ref()
                                        .map_or_else(|| tr("Offline").to_owned(), presence_line),
                                ),
                        )
                        .children(
                            failed.map(|why| div().text_size(font_px(12.)).text_color(p.warning).child(why)),
                        ),
                )
                .child(
                    Button::new(SharedString::from(format!("invite-{id}")))
                        .when_else(invited, |b| b.ghost().icon(IconName::Check), |b| b.primary())
                        .xsmall()
                        .label(if invited { tr("Invited") } else { tr("Invite") })
                        .disabled(invited || !reachable)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.invite(user.clone(), code.clone(), cx)),
                        ),
                )
                .into_any_element()
        };
        let online_rows: Vec<AnyElement> = online.iter().map(|f| row(f, true, cx)).collect();
        let offline_rows: Vec<AnyElement> = offline.iter().map(|f| row(f, false, cx)).collect();
        let head = |text: String| div().px(px(12.)).pt(px(10.)).pb(px(4.)).child(label(text, p));
        let empty = online_rows.is_empty() && offline_rows.is_empty();
        v_flex()
            .id("invite-panel")
            .mt(px(6.))
            .w(px(WIDTH))
            .max_h(px(420.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.border)
            .bg(p.elevated)
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.social.invites.open = None;
                cx.notify();
            }))
            .child(
                h_flex()
                    .px(px(12.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(p.border_variant)
                    .child(div().flex_1().text_size(font_px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr("Invite friends")))
                    .child(div().text_size(font_px(12.)).text_color(p.text_muted).child(code.to_owned())),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .scroll_y("invite-panel-scroll")
                    .pb(px(6.))
                    .when(empty, |d| {
                        d.child(
                            div()
                                .px(px(12.))
                                .py(px(18.))
                                .text_size(font_px(13.))
                                .text_color(p.text_muted)
                                .child(tr(
                                    "No friends to invite yet. Add friends from their profile or the Friends page.",
                                )),
                        )
                    })
                    .when(!online_rows.is_empty(), |d| {
                        d.child(head(trf!("ONLINE · {count}", count = online_rows.len())))
                            .children(online_rows)
                    })
                    .when(!offline_rows.is_empty(), |d| {
                        d.child(head(trf!("OFFLINE · {count}", count = offline_rows.len())))
                            .children(offline_rows)
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use swofty_core::game::GameId;
    use swofty_core::online::server::api::ApiError;
    use swofty_core::social::client::SocialError;
    use swofty_core::social::{Friend, Friendship, Notification, NotificationKind, Status, mock};

    use super::{
        InviteTo, InvitedRoom, Invites, Went, friend_in_coop, game_invite_sent, invite_for, invite_line,
        invite_lists, invited_game, invited_room,
    };
    use crate::shell::Page;
    use crate::shell::tabs::room_home;

    #[test]
    fn lists_put_reachable_friends_first_and_skip_the_room() {
        let friends = mock::friends(1_765_500_000).friends;
        let (online, offline) = invite_lists(&friends, &[mock::JORDI]);
        let names = |v: &[&Friend]| v.iter().map(|f| f.user.name.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(&online),
            ["Ashton", "Kenji", "Lena", "Mia", "Oscar", "Priya"]
        );
        assert_eq!(names(&offline).len(), 6);
        assert_eq!(names(&offline).first().map(String::as_str), Some("Dani"));
    }

    #[test]
    fn a_co_op_invite_opens_co_op_and_a_race_invite_multiplayer() {
        let invite = |room: serde_json::Value| -> Notification {
            serde_json::from_value(serde_json::json!({
                "id": "n1", "kind": "room_invite", "at": 1, "read": false, "data": {"room": room},
            }))
            .unwrap()
        };
        let page = |room: serde_json::Value| {
            let (code, kind) = invited_room(&invite(room)).unwrap();
            assert_eq!(code, "F1-ABC123");
            assert_ne!(kind, InvitedRoom::SharedCareer);
            room_home(kind == InvitedRoom::Coop, true, true)
        };
        let room = |mode: &str| serde_json::json!({"code": "F1-ABC123", "mode": mode, "game": "f1_25"});
        assert!(page(room("coop")) == Page::Coop);
        assert!(page(room("race")) == Page::Multiplayer);
        assert!(
            page(serde_json::json!({"code": "F1-ABC123"})) == Page::Multiplayer,
            "a room that doesn't say what it plays"
        );
        for data in [
            serde_json::json!({"code": "F1-ABC123", "mode": "shared_career"}),
            serde_json::json!({"code": "F1-ABC123", "mode": "coop", "game": "f1_manager_24"}),
        ] {
            let (_, kind) = invited_room(&invite(data)).unwrap();
            assert_eq!(kind, InvitedRoom::SharedCareer);
        }
        assert_eq!(invited_room(&invite(serde_json::json!({"mode": "coop"}))), None);
    }

    #[test]
    fn a_friends_co_op_room_opens_co_op_and_one_nobody_is_known_in_multiplayer() {
        let friend = |presence: serde_json::Value| -> Friend {
            let mut friend = mock::friends(1_765_500_000).friends.remove(0);
            friend.user.presence = serde_json::from_value(presence).unwrap();
            friend
        };
        let playing = |mode: &str| {
            friend(serde_json::json!({
                "status": "online",
                "activity": {"kind": "room", "text": "", "room": {"code": "F1-ABC123", "mode": mode}},
            }))
        };
        let page = |friends: &[Friend]| room_home(friend_in_coop(friends, "F1-ABC123"), true, true);
        assert!(page(&[playing("coop")]) == Page::Coop);
        assert!(page(&[playing("race")]) == Page::Multiplayer);
        assert!(page(&[]) == Page::Multiplayer, "the list hasn't loaded");
        let offline = friend(serde_json::json!({"status": "offline", "activity": null}));
        let unknown = friend(serde_json::Value::Null);
        assert!(page(&[offline, unknown]) == Page::Multiplayer);
        assert!(
            !friend_in_coop(&[playing("coop")], "F1-XYZ789"),
            "another friend's co-op room says nothing about this one"
        );
    }

    #[test]
    fn the_log_says_what_became_of_an_invite_without_the_room_or_the_friend() {
        let api = |status: u16, message: &str| {
            let mut e = ApiError::network(message);
            e.status = status;
            SocialError::Api(e)
        };
        let to = InviteTo::Room("F1-ABC123".into());
        let line = |online, went: Went<'_>| invite_line(&to, GameId::F1Manager24, online, &went);
        assert_eq!(
            line(true, Went::Sent),
            "social: room invite in F1 Manager 2024, friend online: sent"
        );
        assert_eq!(
            line(true, Went::Failed(&api(409, "The room is full."))),
            "social: room invite in F1 Manager 2024, friend online: refused (409): The room is full."
        );
        assert_eq!(
            line(false, Went::Failed(&api(0, "no connection"))),
            "social: room invite in F1 Manager 2024, friend offline: failed: no connection"
        );
        assert_eq!(
            line(true, Went::Not("signed out")),
            "social: room invite in F1 Manager 2024, friend online: not sent: signed out"
        );
    }

    #[test]
    fn an_invite_holds_for_a_minute() {
        let mut invites = Invites::default();
        let at = Instant::now();
        let room = InviteTo::Room("F1-ABC123".into());
        invites.sent.insert(room.key("u"), at);
        assert!(invites.invited("u", &room, at + Duration::from_secs(59)));
        assert!(!invites.invited("u", &room, at + Duration::from_secs(61)));
        assert!(!invites.invited("v", &room, at));
    }

    #[test]
    fn a_room_invite_and_a_game_invite_to_one_friend_are_kept_apart() {
        let mut invites = Invites::default();
        let at = Instant::now();
        let room = InviteTo::Room("F1-ABC123".into());
        let game = InviteTo::Game(GameId::Overcooked2);
        invites.sent.insert(game.key("u"), at);
        assert!(invites.invited("u", &game, at));
        assert!(!invites.invited("u", &room, at));
        invites.sent.insert(room.key("u"), at);
        assert!(
            !invites.invited("u", &InviteTo::Room("F1-OTHER".into()), at),
            "a new room starts clean"
        );
    }

    #[test]
    fn a_failed_invite_says_why_for_that_friend_and_room_until_it_is_tried_again() {
        let mut invites = Invites::default();
        let at = Instant::now();
        let room = InviteTo::Room("F1-ABC123".into());
        let other = InviteTo::Room("F1-OTHER".into());
        invites.sending(room.key("u"), at);
        invites.refused(room.key("u"), "The room is full.".into());
        assert!(!invites.invited("u", &room, at));
        assert_eq!(invites.failed("u", &room), Some("The room is full."));
        assert_eq!(invites.failed("u", &other), None);
        assert_eq!(invites.failed("v", &room), None);

        invites.sending(room.key("u"), at);
        assert!(invites.invited("u", &room, at));
        assert_eq!(invites.failed("u", &room), None);
        invites.forget(&room.key("u"), at + Duration::from_secs(59));
        assert!(invites.invited("u", &room, at));
        invites.forget(&room.key("u"), at + Duration::from_secs(60));
        assert!(!invites.invited("u", &room, at));

        invites.refused(room.key("u"), "no connection".into());
        invites.forget(&room.key("u"), at + Duration::from_secs(60));
        assert_eq!(invites.failed("u", &room), None);
    }

    #[test]
    fn the_header_invites_to_the_room_in_the_f1_games_and_to_the_game_elsewhere() {
        let friends = mock::friends(1_765_500_000).friends;
        let user = |handle: &str| {
            friends
                .iter()
                .find(|f| f.user.handle == handle)
                .map(|f| f.user.clone())
                .unwrap()
        };
        let (ashton, jordi, tommaso) = (user("ashton_r"), user("jordi"), user("tommaso23"));
        assert_eq!(
            invite_for(GameId::F1_25, Some("F1-MINE"), &ashton),
            Some(InviteTo::Room("F1-MINE".into()))
        );
        assert_eq!(invite_for(GameId::F1_25, None, &ashton), None, "not in a room");
        assert_eq!(
            invite_for(GameId::F1_25, Some("F1-ABC123"), &jordi),
            None,
            "already in it"
        );
        assert_eq!(
            invite_for(GameId::Overcooked2, Some("F1-MINE"), &ashton),
            Some(InviteTo::Game(GameId::Overcooked2))
        );
        assert_eq!(
            invite_for(GameId::Overcooked2, None, &jordi),
            Some(InviteTo::Game(GameId::Overcooked2))
        );
        assert_eq!(invite_for(GameId::Overcooked2, None, &tommaso), None, "offline");
        assert_eq!(
            invite_for(GameId::F1Manager24, Some("F1-MGR001"), &ashton),
            Some(InviteTo::Room("F1-MGR001".into())),
            "the shared career this launcher is in"
        );
        assert_eq!(
            invite_for(GameId::F1Manager24, None, &ashton),
            None,
            "not in a shared career, and no Steam multiplayer to invite to"
        );
        assert_eq!(
            invite_for(GameId::F1Manager24, Some("F1-ABC123"), &jordi),
            None,
            "already in it"
        );
        let mut hidden = ashton.clone();
        if let Some(p) = hidden.presence.as_mut() {
            p.status = Status::Invisible;
        }
        assert_eq!(invite_for(GameId::Overcooked2, None, &hidden), None, "invisible");
    }

    #[test]
    fn with_no_room_open_a_game_with_rooms_shows_no_invite() {
        for friend in &mock::friends(1_765_500_000).friends {
            for game in [GameId::F1_25, GameId::F1Manager24] {
                assert_eq!(invite_for(game, None, &friend.user), None, "{}", friend.user.name);
            }
        }
    }

    #[test]
    fn a_game_invite_names_a_game_this_launcher_knows() {
        let invite = |game: &str| Notification {
            kind: NotificationKind::GameInvite,
            data: serde_json::json!({"invite_id": "i", "game": game}),
            ..Notification::default()
        };
        assert_eq!(invited_game(&invite("overcooked_2")), Some(GameId::Overcooked2));
        assert_eq!(invited_game(&invite("minecraft")), None);
        assert_eq!(
            game_invite_sent(GameId::Overcooked2),
            "Invited. Start Overcooked 2 and send them a Steam invite from the game."
        );
    }

    #[test]
    fn a_request_shows_until_it_is_taken_back() {
        let mut invites = Invites::default();
        invites.followed("u_new", Friendship::Outgoing);
        assert!(invites.requested("u_new"));
        invites.followed("u_new", Friendship::None);
        assert!(!invites.requested("u_new"));
    }
}
