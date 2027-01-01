//! The social state's traffic with the server: starting and stopping with the sign-in, the first fetch, the
//! events pump, presence reports, and every action, each optimistic where that is cheap. In mock mode the
//! actions only change the local data.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::online::server::sign_in::Ends;
use swofty_core::social::client::{Client, Muted, Requested, SocialError, Target};
use swofty_core::social::events::{Poll, Update};
use swofty_core::social::{
    FriendRequest, Friends, Friendship, Me, Message, Notifications, PlayedKind, ProfileEdit, RecentPlayer,
    Status, UserCard, mock,
};
use swofty_i18n::{tr, trf};

use super::presence::{self, AutoStatus, RoomNow};
use super::state::{Load, Pending};
use super::{Social, popups};
use crate::shell::{Page, PlayState, Shell};

/// How many messages a conversation page asks for.
const PAGE: u32 = 50;

pub(crate) use swofty_core::time::now_secs;

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn nonce() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!("{:x}-{:x}", now_ms(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// The first fetch's answers.
struct Fetched {
    me: Result<Me, SocialError>,
    friends: Result<Friends, SocialError>,
    notifications: Result<Notifications, SocialError>,
}

impl Social {
    fn client(&self) -> Option<Client> {
        self.token.as_deref().map(Client::new)
    }

    /// Runs `call` on the background executor with this session's client, then `done` on the shell with its
    /// answer, unless the session changed in between.
    pub(super) fn call<T: Send + 'static>(
        &self,
        cx: &mut Context<Shell>,
        call: impl FnOnce(Client) -> Result<T, SocialError> + Send + 'static,
        done: impl FnOnce(&mut Shell, Result<T, SocialError>, &mut Context<Shell>) + 'static,
    ) {
        let Some(client) = self.client() else {
            return;
        };
        let token = self.token.clone();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { call(client) }).await;
            this.update(cx, |shell, cx| {
                if shell.social.token == token {
                    done(shell, result, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn patch_status(&mut self, status: Status, cx: &mut Context<Shell>) {
        if self.mock {
            return;
        }
        let edit = ProfileEdit {
            status: Some(status),
            ..Default::default()
        };
        self.call(
            cx,
            move |c| c.patch_me(&edit),
            |shell, result, _| match result {
                Ok(profile) => shell.social.data.me = Some(profile),
                Err(e) => eprintln!("swofty-launcher: couldn't set the social status: {e}"),
            },
        );
    }

    pub(super) fn accept(&mut self, id: String, cx: &mut Context<Shell>) {
        if self.mock {
            self.data.accepted(&id, None, now_secs());
            cx.notify();
            return;
        }
        let request = id.clone();
        self.call(
            cx,
            move |c| c.accept(&request),
            move |shell, result, cx| match result {
                Ok(friend) => {
                    shell.social.data.accepted(&id, Some(friend), now_secs());
                    shell.social_load_faces(cx);
                }
                Err(e) => {
                    crate::shell::notices::post(crate::shell::notices::Notification::error(e.to_string()), cx)
                }
            },
        );
    }

    pub(super) fn decline(&mut self, id: String, cx: &mut Context<Shell>) {
        self.data.declined(&id);
        cx.notify();
        if self.mock {
            return;
        }
        self.call(
            cx,
            move |c| c.decline(&id),
            |_, result, _| {
                if let Err(e) = result {
                    eprintln!("swofty-launcher: couldn't decline the friend request: {e}");
                }
            },
        );
    }

    pub(super) fn read_notification(&mut self, id: &str, cx: &mut Context<Shell>) {
        self.data.mark_read(id);
        cx.notify();
        if self.mock {
            return;
        }
        let ids = vec![id.to_owned()];
        self.call(
            cx,
            move |c| c.read_notifications(Some(&ids)),
            |shell, result, _| {
                if let Ok(unread) = result {
                    shell.social.data.notifications_unread = unread;
                }
            },
        );
    }

    pub(super) fn read_all_on_server(&mut self, cx: &mut Context<Shell>) {
        if self.mock {
            return;
        }
        self.call(
            cx,
            |c| c.read_notifications(None),
            |shell, result, _| {
                if let Ok(unread) = result {
                    shell.social.data.notifications_unread = unread;
                }
            },
        );
    }

    pub(super) fn turn_down_invite(&mut self, invite: String, cx: &mut Context<Shell>) {
        cx.notify();
        if self.mock {
            return;
        }
        self.call(cx, move |c| c.decline_invite(&invite), |_, _, _| {});
    }

    /// Forgets everything of the last session and stops its poll.
    fn clear(&mut self) {
        self.poll = None;
        self.pump = None;
        self.token = None;
        self.data = Default::default();
        self.cleared_up_to = None;
        self.load = Load::Off;
        self.selected = None;
        self.set_away = false;
        self.sent_activity = None;
        self.offline = false;
        self.raced_with.clear();
        self.recent = None;
        self.ui.drafts.clear();
        self.ui.add_requested.clear();
        self.ui.muted = None;
    }

    /// The speaking ban that keeps the composer shut now: one with a known end that hasn't come yet.
    pub(crate) fn muted_now(&self) -> Option<&Muted> {
        self.ui.muted.as_ref().filter(|m| m.lasts(now_secs()))
    }
}

impl Shell {
    /// Follows the sign-in: starts the social session for a new one, stops it on sign-out or a ban.
    pub(crate) fn social_follow_account(&mut self, cx: &mut Context<Self>) {
        let token = self.account.session.as_ref().map(|s| s.token.clone());
        if self.social.mock {
            match std::env::var("SWOFTY_SOCIAL_MOCK").as_deref() {
                Ok("offline") => self.social.load = Load::Unavailable,
                Ok("banned") => self.social.load = Load::Banned(mock::ban(now_secs())),
                _ if self.social.load == Load::Off => {
                    self.social_fill_mock();
                    self.social_load_faces(cx);
                    self.social_mock_arrivals(cx);
                    cx.notify();
                }
                _ => {}
            }
            return;
        }
        if token == self.social.token && self.social.load != Load::Off {
            return;
        }
        self.social.clear();
        match token {
            Some(token) => {
                self.social.token = Some(token);
                self.social_fetch(cx);
            }
            None => {
                if let Some(ban) = self.account.ban.clone() {
                    self.social.load = Load::Banned(ban);
                }
            }
        }
        cx.notify();
    }

    /// In mock mode, brings in a message a few seconds after start the way the events poll would, so the popup
    /// and the unread count can be seen.
    fn social_mock_arrivals(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(8)).await;
            this.update(cx, |s, cx| {
                s.social_update(Update::Events(mock::arriving(now_secs())), cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn social_fill_mock(&mut self) {
        let now = now_secs();
        let s = &mut self.social;
        s.data.took_me(mock::me(now));
        s.data.took_friends(mock::friends(now));
        let n = mock::notifications(now);
        s.data.notifications = n.items;
        s.data.notifications_unread = n.unread;
        for f in &s.data.friends.clone() {
            let page = mock::conversation(&f.user.id, now);
            if !page.messages.is_empty() {
                s.data.conversation(&f.user.id).took(page, false);
            }
        }
        s.recent = Some(mock::recent(now));
        s.token = Some("mock".into());
        s.load = Load::Ready;
    }

    /// Fetches the profile, friends and notifications, then starts the events poll.
    pub(crate) fn social_fetch(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.social.token.clone() else {
            return;
        };
        if self.social.load != Load::Ready {
            self.social.load = Load::Loading;
        }
        let client = Client::new(&token);
        let root = self.store.root.clone();
        cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_executor()
                .spawn(async move {
                    let me = client.me();
                    if let Ok(me) = &me {
                        let user = &me.profile.user;
                        swofty_core::home::remember_profile_name(&root, &user.id, &user.name);
                    }
                    let unavailable = me.as_ref().is_err_and(|e| matches!(e, SocialError::Unavailable));
                    Fetched {
                        friends: if unavailable {
                            Err(SocialError::Unavailable)
                        } else {
                            client.friends()
                        },
                        notifications: if unavailable {
                            Err(SocialError::Unavailable)
                        } else {
                            client.notifications(None)
                        },
                        me,
                    }
                })
                .await;
            this.update(cx, |shell, cx| {
                if shell.social.token.as_deref() == Some(token.as_str()) {
                    shell.social_fetched(fetched, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn social_fetched(&mut self, fetched: Fetched, cx: &mut Context<Self>) {
        let config = self.store.config();
        let start = presence::start_status(config.social_status);
        let s = &mut self.social;
        match fetched.me {
            Ok(me) => {
                s.cleared_up_to = config.notices_cleared.get(&me.profile.user.id).cloned();
                s.data.took_me(me);
                s.set_away = false;
                if s.data.me.as_ref().and_then(|p| p.status) != Some(start) {
                    s.set_status(start, cx);
                }
            }
            Err(SocialError::Banned(ban)) => {
                s.load = Load::Banned(ban);
                cx.notify();
                return;
            }
            Err(e) => {
                if !matches!(e, SocialError::Unavailable) {
                    eprintln!("swofty-launcher: couldn't load friends: {e}");
                }
                s.load = Load::Unavailable;
                cx.notify();
                return;
            }
        }
        if let Ok(friends) = fetched.friends {
            s.data.took_friends(friends);
        }
        if let Ok(n) = fetched.notifications {
            s.data.notifications = n.items;
            s.data.notifications_unread = n.unread;
        }
        s.load = Load::Ready;
        let open: Vec<String> = s.data.conversations.keys().cloned().collect();
        for id in open {
            self.social_load_messages(&id, false, cx);
        }
        self.social_load_faces(cx);
        self.social_fetch_recent(cx);
        if self.social.poll.is_none() {
            self.social_start_poll(cx);
        }
        cx.notify();
    }

    /// Asks for the people the player was last in rooms with; this session's rooms stand in until it answers.
    pub(crate) fn social_fetch_recent(&mut self, cx: &mut Context<Self>) {
        if self.social.mock {
            return;
        }
        self.social.call(
            cx,
            |c| c.recent(super::recent::LIMIT),
            |shell, result, cx| match result {
                Ok(players) => {
                    shell.social.recent = Some(players);
                    shell.social_load_faces(cx);
                }
                Err(SocialError::Unavailable) => {}
                Err(e) => eprintln!("swofty-launcher: couldn't load recent players: {e}"),
            },
        );
    }

    fn social_start_poll(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.social.token.clone() else {
            return;
        };
        let (send, mut updates) = tokio::sync::mpsc::unbounded_channel();
        self.social.poll = Some(Poll::start(&token, move |u| send.send(u).is_ok()));
        self.social.pump = Some(cx.spawn(async move |this, cx| {
            while let Some(update) = updates.recv().await {
                if this
                    .update(cx, |shell, cx| shell.social_update(update, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    /// Takes one update of the events poll.
    fn social_update(&mut self, update: Update, cx: &mut Context<Self>) {
        match update {
            Update::Events(events) => {
                let mut refetch_friends = false;
                for event in events {
                    if matches!(event, swofty_core::social::Event::Friends) {
                        refetch_friends = true;
                    }
                    let open = self.social_open_conversation();
                    let arrived = self.social.data.apply(event, open.as_deref());
                    if let Some(arrived) = arrived {
                        self.social_arrived(arrived, cx);
                    }
                }
                self.social_read_open(cx);
                if refetch_friends {
                    self.social_refetch_friends(cx);
                }
                if self.social.offline {
                    self.room_chat_resync(cx);
                }
                self.social.offline = false;
            }
            Update::Reset => {
                self.social.offline = false;
                self.social_fetch(cx);
                self.room_chat_resync(cx);
            }
            Update::Offline => self.social.offline = true,
            Update::Unavailable => {
                self.social.poll = None;
                self.social.load = Load::Unavailable;
            }
            Update::SignedOut => self.social.poll = None,
        }
        cx.notify();
    }

    fn social_refetch_friends(&mut self, cx: &mut Context<Self>) {
        self.social.call(
            cx,
            |c| c.friends(),
            |shell, result, cx| {
                if let Ok(friends) = result {
                    shell.social.data.took_friends(friends);
                    shell.social_read_open(cx);
                    shell.social_load_faces(cx);
                }
            },
        );
    }

    /// The conversation on screen, when the launcher has focus.
    fn social_open_conversation(&self) -> Option<String> {
        ((self.navigation.page == Page::Friends || self.dock_shows_conversation()) && self.social.focused)
            .then(|| self.social.selected.clone())
            .flatten()
    }

    fn social_arrived(&mut self, arrived: super::state::Arrived, cx: &mut Context<Self>) {
        if let super::state::Arrived::Notification(n) = &arrived {
            self.comment_notice(n, cx);
            self.publishers_notice(n, cx);
        }
        let prefs = self.store.config().social_popups;
        let quiet =
            self.social.my_status() == Status::Dnd || (prefs.mute_in_game && self.social_playing().is_some());
        let open = self.social_open_conversation();
        if let Some(popup) = popups::popup_for(&arrived, &prefs, quiet, open.as_deref()) {
            popups::post(popup, cx);
        }
    }

    /// Asks for the pictures of everyone the social lists show.
    pub(crate) fn social_load_faces(&mut self, cx: &mut Context<Self>) {
        let d = &self.social.data;
        let urls: Vec<String> = d
            .friends
            .iter()
            .map(|f| &f.user)
            .chain(d.incoming.iter().chain(&d.outgoing).map(|r| &r.user))
            .chain(d.me.iter().map(|p| &p.user))
            .chain(self.social.recent.iter().flatten().map(|p| &p.user))
            .flat_map(|u| u.avatar.iter().chain(&u.banner_url).cloned())
            .collect();
        crate::features::multiplayer::Multiplayer::load_faces(self, urls, cx);
    }

    /// Opens the conversation with `id`: keeps the draft of the one left, loads the messages once, marks it read.
    pub(crate) fn social_select(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.social;
        if s.selected.as_deref() != Some(id) {
            let draft = s.ui.composer.read(cx).value().to_string();
            if let Some(old) = s.selected.take() {
                s.ui.drafts.insert(old, draft);
            }
            let next = s.ui.drafts.remove(id).unwrap_or_default();
            let handle = s
                .data
                .friend(id)
                .map(|f| f.user.handle.clone())
                .unwrap_or_default();
            let placeholder = trf!("Message @{handle}", handle = handle);
            s.ui.composer.update(cx, |c, cx| {
                let end = next.len();
                c.set_value(next, window, cx);
                c.set_selected_range(end..end, cx);
                c.set_placeholder(placeholder, window, cx);
            });
            s.selected = Some(id.to_owned());
            s.ui.menu = false;
        }
        window.focus(&self.social.ui.composer.focus_handle(cx), cx);
        let loaded = self
            .social
            .data
            .conversations
            .get(id)
            .is_some_and(|c| c.loaded || c.loading);
        if !loaded {
            self.social_load_messages(id, false, cx);
        }
        self.social_mark_read(id, cx);
        self.social_fetch_profile(id, cx);
        self.social.ui.messages.scroll_to_bottom();
        cx.notify();
    }

    /// Reads someone's profile once, for the mini profile and the Profile page.
    pub(crate) fn social_fetch_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.social.data.profiles.contains_key(id) {
            return;
        }
        if self.social.mock {
            if let Some(profile) = mock::profile(id, now_secs()) {
                self.social.data.profiles.insert(id.to_owned(), profile);
            }
            return;
        }
        let user = id.to_owned();
        let key = id.to_owned();
        self.social.call(
            cx,
            move |c| c.user(&user),
            move |shell, result, _| {
                if let Ok(profile) = result {
                    shell.social.data.profiles.insert(key, profile);
                }
            },
        );
    }

    pub(crate) fn social_load_messages(&mut self, id: &str, older: bool, cx: &mut Context<Self>) {
        if self.social.mock {
            if older && let Some(c) = self.social.data.conversations.get_mut(id) {
                c.more = false;
            }
            return;
        }
        let before = older
            .then(|| {
                self.social
                    .data
                    .conversations
                    .get(id)
                    .and_then(|c| c.oldest().map(str::to_owned))
            })
            .flatten();
        self.social.data.conversation(id).loading = true;
        let user = id.to_owned();
        let at = id.to_owned();
        self.social.call(
            cx,
            move |c| c.dm(&user, before.as_deref(), PAGE),
            move |shell, result, cx| {
                let c = shell.social.data.conversation(&at);
                match result {
                    Ok(page) => {
                        c.took(page, older);
                        if !older {
                            shell.social.ui.messages.scroll_to_bottom();
                            shell.social_read_open(cx);
                        }
                    }
                    Err(e) => {
                        c.loading = false;
                        eprintln!("swofty-launcher: couldn't load the conversation: {e}");
                    }
                }
            },
        );
    }

    fn social_mark_read(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(up_to) = self.social.data.read(id) else {
            return;
        };
        if self.social.mock {
            return;
        }
        let user = id.to_owned();
        let (at, told) = (user.clone(), up_to.clone());
        self.social.call(
            cx,
            move |c| c.read_dm(&user, &up_to),
            move |shell, result, _| {
                if result.is_err() {
                    shell.social.data.read_failed(&at, &told);
                }
            },
        );
    }

    /// Marks the conversation on screen read, once its messages are there.
    pub(crate) fn social_read_open(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.social_open_conversation() {
            self.social_mark_read(&id, cx);
        }
    }

    /// Sends what the composer holds to the open conversation.
    pub(crate) fn social_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.social.selected.clone() else {
            return;
        };
        let body = self.social.ui.composer.read(cx).value().trim().to_owned();
        if body.is_empty()
            || body.chars().count() > super::chat::MAX_BODY
            || !self.social_can_message(&id)
            || self.social.muted_now().is_some()
        {
            return;
        }
        self.social
            .ui
            .composer
            .update(cx, |c, cx| c.set_value("", window, cx));
        let nonce = nonce();
        self.social.data.conversation(&id).pending.push(Pending {
            nonce: nonce.clone(),
            body: body.clone(),
            at: now_ms(),
            failed: None,
        });
        self.social.ui.messages.scroll_to_bottom();
        self.social_deliver(id, body, nonce, cx);
        cx.notify();
    }

    fn social_deliver(&mut self, id: String, body: String, nonce: String, cx: &mut Context<Self>) {
        if self.social.mock {
            let result = mock::send_dm(&id, &body, &nonce, now_ms());
            self.social_sent(id, nonce, result, cx);
            return;
        }
        let user = id.clone();
        let sent = nonce.clone();
        self.social.call(
            cx,
            move |c| c.send_dm(&user, &body, &sent),
            move |shell, result, cx| shell.social_sent(id, nonce, result, cx),
        );
    }

    /// What the server said to a message: stored, blocked by screening, or refused for another reason.
    fn social_sent(
        &mut self,
        id: String,
        nonce: String,
        result: Result<Message, SocialError>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(message) => {
                let at = message.at;
                self.social.data.conversation(&id).add(message);
                if let Some(f) = self.social.data.friends.iter_mut().find(|f| f.user.id == id) {
                    f.last_message_at = Some(at);
                }
                self.social.ui.messages.scroll_to_bottom();
            }
            Err(SocialError::Blocked(message)) => {
                self.social.on_shell(cx, move |s, window, cx| {
                    s.social_blocked(id, &nonce, message, window, cx)
                });
            }
            Err(SocialError::Muted(muted)) => {
                self.social.on_shell(cx, move |s, window, cx| {
                    s.social_muted(id, &nonce, muted, window, cx)
                });
            }
            Err(e) => {
                self.social.data.conversation(&id).failed(&nonce, e.to_string());
                self.social.ui.messages.scroll_to_bottom();
            }
        }
        cx.notify();
    }

    /// Screening blocked a message: it leaves the thread and its text goes back in the composer (or the draft
    /// when another conversation is open), with the server's sentence under it.
    fn social_blocked(
        &mut self,
        id: String,
        nonce: &str,
        message: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.social_put_back(&id, nonce, window, cx) else {
            return;
        };
        self.social.ui.blocked = Some(super::Blocked {
            conversation: id,
            text,
            message,
        });
        cx.notify();
    }

    /// A speaking ban met the message: its text goes back, and the composer shuts until the ban ends. A server that
    /// doesn't say when gets its sentence shown the way a blocked message is.
    fn social_muted(
        &mut self,
        id: String,
        nonce: &str,
        muted: Muted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if muted.until == Ends::Unsaid {
            self.social_blocked(id, nonce, muted.message, window, cx);
            return;
        }
        if self.social_put_back(&id, nonce, window, cx).is_some() {
            self.social.ui.muted = Some(muted);
            cx.notify();
        }
    }

    /// Takes a refused message out of the thread and puts its text back in the composer, or in the draft when
    /// another conversation is open.
    fn social_put_back(
        &mut self,
        id: &str,
        nonce: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.social.data.conversation(id).withdrawn(nonce)?;
        let ui = &mut self.social.ui;
        if self.social.selected.as_deref() == Some(id) {
            if ui.composer.read(cx).value().trim().is_empty() {
                ui.composer.update(cx, |c, cx| {
                    c.set_value(text.clone(), window, cx);
                    c.set_selected_range(text.len()..text.len(), cx);
                });
            }
        } else {
            let draft = ui.drafts.entry(id.to_owned()).or_default();
            if draft.trim().is_empty() {
                draft.clone_from(&text);
            }
        }
        Some(text)
    }

    pub(crate) fn social_retry(&mut self, id: &str, nonce: &str, cx: &mut Context<Self>) {
        if let Some(body) = self.social.data.conversation(id).retry(nonce) {
            self.social_deliver(id.to_owned(), body, nonce.to_owned(), cx);
            cx.notify();
        }
    }

    /// Whether the open conversation takes new messages: only with friends who aren't blocked.
    pub(crate) fn social_can_message(&self, id: &str) -> bool {
        self.social.data.is_friend(id) && !self.social.data.blocked.iter().any(|b| b.id == id)
    }

    /// Sends a friend request; in the add friend dialog it marks the row asked.
    pub(crate) fn social_request(&mut self, to: Target<'_>, cx: &mut Context<Self>) {
        let (key, target) = match to {
            Target::Handle(h) => (h.trim().trim_start_matches('@').to_lowercase(), true),
            Target::Id(id) => (id.to_owned(), false),
        };
        self.social.ui.add_error = None;
        if self.social.mock {
            let user = mock::card(&key).or_else(|| {
                mock::search(&key)
                    .into_iter()
                    .find(|u| u.id == key || u.handle == key)
            });
            match user {
                Some(user) => {
                    self.social.ui.add_requested.insert(user.id.clone());
                    self.social.data.outgoing.push(FriendRequest {
                        id: format!("r_{}", user.id),
                        user,
                        at: now_secs(),
                    });
                }
                None => self.social.ui.add_error = Some(tr("Nobody has that username.").to_owned()),
            }
            cx.notify();
            return;
        }
        self.social.call(
            cx,
            move |c| {
                if target {
                    c.request(Target::Handle(&key))
                } else {
                    c.request(Target::Id(&key))
                }
            },
            |shell, result, cx| match result {
                Ok(Requested::Request(r)) => {
                    shell.social.ui.add_requested.insert(r.user.id.clone());
                    shell.social.data.outgoing.retain(|o| o.id != r.id);
                    shell.social.data.outgoing.push(r);
                }
                Ok(Requested::Friend(f)) => {
                    shell.social.ui.add_requested.insert(f.user.id.clone());
                    shell.social.data.incoming.retain(|i| i.user.id != f.user.id);
                    shell.social.data.friends.retain(|x| x.user.id != f.user.id);
                    shell.social.data.friends.push(f);
                    shell.social_load_faces(cx);
                }
                Err(e) => shell.social.ui.add_error = Some(e.to_string()),
            },
        );
    }

    pub(crate) fn social_cancel(&mut self, id: &str, cx: &mut Context<Self>) {
        self.social.data.declined(id);
        cx.notify();
        if self.social.mock {
            return;
        }
        let id = id.to_owned();
        self.social.call(cx, move |c| c.cancel(&id), |_, _, _| {});
    }

    pub(crate) fn social_remove(&mut self, id: &str, cx: &mut Context<Self>) {
        self.social.data.removed(id);
        if self.social.selected.as_deref() == Some(id) {
            self.social.selected = None;
        }
        self.social.ui.menu = false;
        cx.notify();
        if self.social.mock {
            return;
        }
        let id = id.to_owned();
        self.social.call(cx, move |c| c.remove(&id), |_, _, _| {});
    }

    pub(crate) fn social_block(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(f) = self.social.data.friend(id) {
            let mut card = f.user.clone();
            card.presence = None;
            self.social.data.blocked.push(card);
        }
        self.social_remove(id, cx);
        if self.social.mock {
            return;
        }
        let id = id.to_owned();
        self.social.call(cx, move |c| c.block(&id), |_, _, _| {});
    }

    /// Opens a room from a friend's activity or an invite, through the normal join by code: an F1 Manager 2024 room
    /// (`shared_career`) on that game's Multiplayer page, any other on F1 25's: on Co-op when a friend is known to be
    /// in it and it is a co-op room, else on Multiplayer.
    pub(crate) fn social_join_room(
        &mut self,
        code: String,
        shared_career: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if shared_career {
            self.manager_join_from(code, window, cx);
            return;
        }
        let coop = super::invite::friend_in_coop(&self.social.data.friends, &code);
        self.show_game_then(GameId::F1_25, window, cx, move |shell, window, cx| {
            shell.join_from_invite(code, coop, window, cx);
        });
    }

    /// Opens someone's profile over the page that is open.
    pub(crate) fn social_view_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        self.social.ui.menu = false;
        self.open_profile(Some(id.to_owned()), cx);
    }

    /// Picks a status in the status menu and keeps the pick in the launcher's settings, so a restart puts it back
    /// and an away the launcher set on its own doesn't.
    pub(crate) fn social_pick_status(&mut self, status: Status, cx: &mut Context<Self>) {
        self.social.set_status(status, cx);
        let mut config = self.store.config();
        config.social_status = presence::pick(status);
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
        }
    }

    /// Any input from the player: ends the away the launcher set.
    pub(crate) fn social_input(&mut self, cx: &mut Context<Self>) {
        self.social.last_input = Instant::now();
        if self.social.set_away {
            self.social_auto_status(cx);
        }
    }

    pub(crate) fn social_ticker(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |shell, cx| shell.social_tick(cx)).is_err() {
                    break;
                }
            }
        })
    }

    fn social_tick(&mut self, cx: &mut Context<Self>) {
        if self.social.load != Load::Ready {
            return;
        }
        let room = self
            .rooms
            .room_state()
            .and_then(|state| {
                let info = state.room.as_ref()?;
                Some(RoomNow {
                    code: info.code.clone(),
                    coop: self.rooms.coop_room(),
                    shared_career: false,
                    members: state.members.len(),
                    seats: info.max_members,
                })
            })
            .or_else(|| self.manager_room_now());
        self.social_note_raced_with();
        let now = presence::activity(self.social_playing(), false, room.as_ref(), self.games.active);
        let changed = self.social.activity.as_ref().is_none_or(|(a, _)| a != &now);
        if changed {
            self.social.activity = Some((now, Instant::now()));
            cx.notify();
        }
        let settled = self
            .social
            .activity
            .as_ref()
            .filter(|(a, since)| {
                since.elapsed() >= presence::SETTLE && Some(a) != self.social.sent_activity.as_ref()
            })
            .map(|(a, _)| a.clone());
        if let Some(report) = settled {
            self.social.sent_activity = Some(report.clone());
            if !self.social.mock {
                self.social.call(
                    cx,
                    move |c| c.presence(Some(&report)),
                    |_, result, _| {
                        if let Err(e) = result {
                            eprintln!("swofty-launcher: couldn't send what the launcher is doing: {e}");
                        }
                    },
                );
            }
        }
        self.social_auto_status(cx);
    }

    /// The game the launcher is playing now: F1 25 while it runs, else another game it started that is still open.
    fn social_playing(&self) -> Option<GameId> {
        if matches!(self.play_state(), PlayState::Running) {
            return Some(GameId::F1_25);
        }
        self.games
            .sides
            .iter()
            .find(|s| s.run.is_some())
            .map(|s| s.game())
    }

    fn social_auto_status(&mut self, cx: &mut Context<Self>) {
        let running = self.social_playing().is_some();
        let status = self.social.my_status();
        let idle = self.social.last_input.elapsed();
        let Some(change) = presence::auto_status(status, self.social.set_away, idle, running) else {
            return;
        };
        let (next, set_away) = match change {
            AutoStatus::Away => (Status::Away, true),
            AutoStatus::Back => (Status::Online, false),
        };
        self.social.set_away = set_away;
        if let Some(me) = self.social.data.me.as_mut() {
            me.status = Some(next);
        }
        self.social.patch_status(next, cx);
        cx.notify();
    }

    /// Keeps the members of the room this launcher is in who aren't friends, for "People you raced with".
    fn social_note_raced_with(&mut self) {
        let Some(state) = self.rooms.room_state() else {
            return;
        };
        let me = self.social.data.me_id().map(str::to_owned);
        let (room_name, kind) = state
            .room
            .as_ref()
            .map_or((String::new(), PlayedKind::Race), |r| {
                let kind = if r.is_career() {
                    PlayedKind::Coop
                } else {
                    PlayedKind::Race
                };
                (r.name.clone(), kind)
            });
        let at = now_ms();
        for m in state
            .members
            .iter()
            .filter(|m| !m.me && !m.id.is_empty() && me.as_deref() != Some(m.id.as_str()))
        {
            let seen = RecentPlayer {
                user: UserCard {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    avatar: m.avatar.clone(),
                    ..Default::default()
                },
                last_at: at,
                room_name: room_name.clone(),
                kind,
                friendship: Friendship::None,
                game: None,
            };
            match self.social.raced_with.iter_mut().find(|p| p.user.id == m.id) {
                Some(known) => *known = seen,
                None => self.social.raced_with.push(seen),
            }
        }
    }

    /// The add friend dialog's text changed: search again after 300 ms of quiet.
    pub(crate) fn social_add_typed(&mut self, cx: &mut Context<Self>) {
        let q = self
            .social
            .ui
            .add
            .read(cx)
            .value()
            .trim()
            .trim_start_matches('@')
            .to_owned();
        self.social.ui.add_error = None;
        self.social.ui.add_ticket += 1;
        let ticket = self.social.ui.add_ticket;
        if q.chars().count() < 2 {
            self.social.ui.add_results.clear();
            self.social.ui.add_searched = q;
            self.social.ui.add_busy = false;
            cx.notify();
            return;
        }
        self.social.ui.add_busy = true;
        cx.notify();
        let mock = self.social.mock;
        let client = self.social.client();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let current = this
                .update(cx, |shell, _| shell.social.ui.add_ticket == ticket)
                .unwrap_or(false);
            if !current {
                return;
            }
            let query = q.clone();
            let result = match (mock, client) {
                (true, _) => Ok(mock::search(&query)),
                (false, Some(client)) => {
                    cx.background_executor()
                        .spawn(async move { client.search(&query) })
                        .await
                }
                (false, None) => Ok(Vec::new()),
            };
            this.update(cx, |shell, cx| {
                let ui = &mut shell.social.ui;
                if ui.add_ticket != ticket {
                    return;
                }
                ui.add_busy = false;
                ui.add_searched = q;
                match result {
                    Ok(users) => ui.add_results = users,
                    Err(e) => ui.add_error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Enter in the add friend dialog: asks the person whose handle was typed.
    pub(crate) fn social_add_enter(&mut self, cx: &mut Context<Self>) {
        let typed = self.social.ui.add.read(cx).value().trim().to_owned();
        if typed.trim_start_matches('@').chars().count() >= 3 {
            self.social_request(Target::Handle(&typed), cx);
        }
    }

    pub(crate) fn social_open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.social;
        s.ui.add_open = true;
        s.ui.add_results.clear();
        s.ui.add_error = None;
        s.ui.add_requested.clear();
        s.ui.add_searched.clear();
        s.ui.add.update(cx, |i, cx| i.set_value("", window, cx));
        window.focus(&s.ui.add.focus_handle(cx), cx);
        self.social_fetch_recent(cx);
        cx.notify();
    }

    /// Retries after friends weren't available.
    pub(crate) fn social_retry_load(&mut self, cx: &mut Context<Self>) {
        if self.social.mock {
            return;
        }
        self.social.load = Load::Loading;
        self.social.poll = None;
        self.social_fetch(cx);
        cx.notify();
    }

    pub(crate) fn social_copy_handle(&mut self, cx: &mut Context<Self>) {
        if let Some(me) = self.social.data.me.as_ref() {
            cx.write_to_clipboard(ClipboardItem::new_string(format!("@{}", me.user.handle)));
            self.social.ui.copied = Some(Instant::now());
            cx.notify();
        }
    }
}
