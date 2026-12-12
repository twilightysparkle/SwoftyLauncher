//! Invites: the room header's Invite friends popover, sending a room invite or a game invite, joining a room from
//! one, and playing a game from one.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::social::{Friend, Friendship, Status, UserCard};
use swofty_i18n::{tr, trf};

use super::profile::presence_line;
use super::state::shows_online;
use crate::shell::games::SideState;
use crate::shell::notices::Notification;
use crate::shell::{Page, PlayState, Shell};
use crate::ui::label;
use crate::ui::scale::px;
use crate::ui::theme::{Palette, SCROLLBAR_GAP, ScrollArea};

/// How long an invited friend's button stays on "Invited".
const COOLDOWN: Duration = Duration::from_secs(60);
const WIDTH: f32 = 320.;

/// What an invite asks a friend to: the room this launcher is in, or a game outside a room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InviteTo {
    Room(String),
    Game(GameId),
}

impl InviteTo {
    /// What the sent invite is remembered by: a room invite and a game invite to the same friend are two.
    fn key(&self, user: &str) -> (String, Option<GameId>) {
        match self {
            Self::Room(_) => (user.to_owned(), None),
            Self::Game(game) => (user.to_owned(), Some(*game)),
        }
    }
}

/// What the conversation header can invite `user` to while the launcher shows `shown`: in F1 25 the room this
/// launcher is in (`room`), when they aren't in it; in another game, that game. Only someone online, away or busy
/// can be invited.
pub(crate) fn invite_for(shown: GameId, room: Option<&str>, user: &UserCard) -> Option<InviteTo> {
    let presence = user.presence.as_ref()?;
    if !matches!(presence.status, Status::Online | Status::Away | Status::Dnd) {
        return None;
    }
    if shown != GameId::F1_25 {
        return Some(InviteTo::Game(shown));
    }
    let code = room?;
    let theirs = presence
        .activity
        .as_ref()
        .and_then(|a| a.room.as_ref())
        .and_then(|r| r.code.as_deref());
    (theirs != Some(code)).then(|| InviteTo::Room(code.to_owned()))
}

/// The game a game invite asks to play, when this launcher knows it.
pub(crate) fn invited_game(n: &swofty_core::social::Notification) -> Option<GameId> {
    n.data
        .get("game")
        .and_then(serde_json::Value::as_str)
        .and_then(GameId::parse)
}

/// What the sender of a game invite reads once it went: how to play together from there.
pub(crate) fn game_invite_sent(game: GameId) -> String {
    trf!(
        "Invited. Start {game} and send them a Steam invite from the game.",
        game = game.info().name
    )
}

/// The invite popover and who was invited to what, when.
#[derive(Default)]
pub(crate) struct Invites {
    /// The room the popover invites to, while it is open.
    pub(crate) open: Option<String>,
    sent: HashMap<(String, Option<GameId>), Instant>,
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

    fn send_invite(&mut self, user: String, to: InviteTo, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.social.invites.invited(&user, &to, now) {
            return;
        }
        let key = to.key(&user);
        self.social.invites.sent.insert(key.clone(), now);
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
            return;
        };
        cx.spawn(async move |this, cx| {
            let send = to.clone();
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
                match (done, &to) {
                    (Ok(_), InviteTo::Game(game)) => {
                        s.account
                            .toasts
                            .push(Notification::success(game_invite_sent(*game)));
                    }
                    (Ok(_), InviteTo::Room(_)) => {}
                    (Err(e), _) => {
                        if e.status() != 429 {
                            s.social.invites.sent.remove(&key);
                        }
                        s.account.toasts.push(Notification::warning(e.to_string()));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn forget_invite_later(&mut self, key: (String, Option<GameId>), cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COOLDOWN).await;
            this.update(cx, |s, cx| {
                let fresh = s
                    .social
                    .invites
                    .sent
                    .get(&key)
                    .is_some_and(|at| at.elapsed() < COOLDOWN);
                if !fresh {
                    s.social.invites.sent.remove(&key);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Joins the room an invite names, through the same flow as typing its code, and opens its page.
    pub(crate) fn join_from_invite(
        &mut self,
        code: String,
        coop: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_page(if coop { Page::Coop } else { Page::Multiplayer }, cx);
        self.room_join_by_code(code, window, cx);
    }

    /// Plays the game a game invite is for: shows that game, then presses its Play when its copy is ready. A game
    /// that isn't on this computer is only shown; its page says how to get it. The invite stays unread while the
    /// launcher can't switch to the game yet.
    pub(crate) fn play_from_invite(
        &mut self,
        n: &swofty_core::social::Notification,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(game) = invited_game(n) else {
            return;
        };
        if game != self.games.active {
            self.pick_game(game, window, cx);
            if game != self.games.active {
                return;
            }
        }
        self.social.read_notification(&n.id, cx);
        match self.games.side_of(game).map(|s| s.state()) {
            Some(SideState::Ready) => self.play_side(window, cx),
            Some(_) => {}
            None if matches!(self.play_state(), PlayState::Ready) => self.play(window, cx),
            None => {}
        }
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

    fn invite_panel(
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
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(f.user.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.text_muted)
                                .truncate()
                                .child(
                                    f.user
                                        .presence
                                        .as_ref()
                                        .map_or_else(|| tr("Offline").to_owned(), presence_line),
                                ),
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
                    .child(div().flex_1().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr("Invite friends")))
                    .child(div().text_size(px(12.)).text_color(p.text_muted).child(code.to_owned())),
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
                                .text_size(px(13.))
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
    use swofty_core::social::{Friend, Friendship, Notification, NotificationKind, Status, mock};

    use super::{InviteTo, Invites, game_invite_sent, invite_for, invite_lists, invited_game};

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
            invites.invited("u", &InviteTo::Room("F1-OTHER".into()), at),
            "one room at a time"
        );
    }

    #[test]
    fn the_header_invites_to_the_room_in_f1_25_and_to_the_game_elsewhere() {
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
        let mut hidden = ashton.clone();
        if let Some(p) = hidden.presence.as_mut() {
            p.status = Status::Invisible;
        }
        assert_eq!(invite_for(GameId::Overcooked2, None, &hidden), None, "invisible");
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
