//! The social data the launcher holds for the signed-in player — profile, friends, requests, conversations,
//! notifications and room chat — and the plain changes that server answers, events and the player's own actions
//! make to it.

use std::collections::HashMap;

use swofty_core::game::GameId;
use swofty_core::online::server::sign_in::Ban;
use swofty_core::social::{
    DmPage, Event, Friend, FriendRequest, Friends, Invitation, Me, Message, Notification, NotificationKind,
    Profile, RoomMessage, Status, Unread, UserCard,
};

/// Where the social data stands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Load {
    /// Signed out: nothing to load.
    #[default]
    Off,
    Loading,
    Ready,
    /// The server has no social API, or it can't be reached.
    Unavailable,
    /// The account is banned: the server refused the session, or sign-in ended with the ban.
    Banned(Ban),
}

/// A message typed and sent but not confirmed by the server yet, or refused.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pending {
    pub(crate) nonce: String,
    pub(crate) body: String,
    /// When it was sent, in milliseconds.
    pub(crate) at: i64,
    /// Why the server refused it.
    pub(crate) failed: Option<String>,
}

/// The messages with one friend.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Conversation {
    /// Oldest first, by id.
    pub(crate) messages: Vec<Message>,
    /// Older messages are left on the server.
    pub(crate) more: bool,
    /// The newest of your messages they have read.
    pub(crate) read_up_to: Option<String>,
    /// The newest of their messages the server was told you have read.
    pub(crate) told_read: Option<String>,
    pub(crate) pending: Vec<Pending>,
    pub(crate) loading: bool,
    pub(crate) loaded: bool,
}

impl Conversation {
    /// Adds a message the server confirmed, in id order and once, dropping the pending copy it answers.
    pub(crate) fn add(&mut self, message: Message) {
        if let Some(nonce) = &message.nonce {
            self.pending.retain(|p| &p.nonce != nonce);
        }
        match self.messages.binary_search_by(|m| m.id.cmp(&message.id)) {
            Ok(i) => self.messages[i] = message,
            Err(i) => self.messages.insert(i, message),
        }
    }

    /// Staff removed a message: the copy held takes the server's text; one not loaded yet comes with its page.
    pub(crate) fn took_down(&mut self, message: Message) {
        if let Ok(i) = self.messages.binary_search_by(|m| m.id.cmp(&message.id)) {
            self.messages[i] = message;
        }
    }

    /// Takes a page from the server: the newest one replaces what is held, an older one goes in front.
    pub(crate) fn took(&mut self, page: DmPage, older: bool) {
        self.loading = false;
        self.loaded = true;
        if older {
            self.more = page.more;
        } else {
            self.more = page.more;
            self.read_up_to = page.read_up_to.clone().or(self.read_up_to.take());
        }
        for m in page.messages {
            self.add(m);
        }
    }

    /// The oldest message held, for asking for the page before it.
    pub(crate) fn oldest(&self) -> Option<&str> {
        self.messages.first().map(|m| m.id.as_str())
    }

    /// Your last message, when they have read it.
    pub(crate) fn seen(&self, me: &str) -> Option<&str> {
        let last = self.messages.iter().rev().find(|m| m.from == me)?;
        let read = self.read_up_to.as_deref()?;
        (read >= last.id.as_str()).then_some(last.id.as_str())
    }

    pub(crate) fn failed(&mut self, nonce: &str, why: String) {
        if let Some(p) = self.pending.iter_mut().find(|p| p.nonce == nonce) {
            p.failed = Some(why);
        }
    }

    /// Takes a refused message back to send again; its text, when there was one.
    pub(crate) fn retry(&mut self, nonce: &str) -> Option<String> {
        let p = self.pending.iter_mut().find(|p| p.nonce == nonce)?;
        p.failed = None;
        Some(p.body.clone())
    }

    /// Takes a message out of the thread for good, as when screening blocked it; its text, when there was one.
    pub(crate) fn withdrawn(&mut self, nonce: &str) -> Option<String> {
        let at = self.pending.iter().position(|p| p.nonce == nonce)?;
        Some(self.pending.remove(at).body)
    }
}

/// Everything the launcher knows of the player's social side.
#[derive(Debug, Clone, Default)]
pub(crate) struct Data {
    pub(crate) me: Option<Profile>,
    pub(crate) unread: Unread,
    /// What the server can do beyond the first social API.
    pub(crate) features: Vec<String>,
    pub(crate) friends: Vec<Friend>,
    pub(crate) incoming: Vec<FriendRequest>,
    pub(crate) outgoing: Vec<FriendRequest>,
    pub(crate) blocked: Vec<UserCard>,
    pub(crate) conversations: HashMap<String, Conversation>,
    /// Newest first.
    pub(crate) notifications: Vec<Notification>,
    pub(crate) notifications_unread: u32,
    /// Room chat by room code, oldest first.
    pub(crate) room_chat: HashMap<String, Vec<RoomMessage>>,
    /// Profiles read so far, by user id.
    pub(crate) profiles: HashMap<String, Profile>,
}

/// What an event means for popups, once applied.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Arrived {
    Dm { from: UserCard, message: Message },
    Notification(Notification),
    FriendOnline(UserCard),
}

/// Whether the notification `id` is newer than the newest one the player cleared.
pub(crate) fn after_cleared(id: &str, cleared: Option<&str>) -> bool {
    cleared.is_none_or(|c| id > c)
}

/// Whether the panel lists `n`: newer than what was cleared. An unread publishing note is listed either way, for
/// a launcher that can't show it is never sent it, so clearing there passes over it unseen.
pub(crate) fn listed(n: &Notification, cleared: Option<&str>) -> bool {
    n.kind != NotificationKind::Other && (after_cleared(&n.id, cleared) || (n.kind.publishing() && !n.read))
}

impl Data {
    /// Marks everything read and moves `cleared` up to the newest note, so none is listed again; false when the
    /// panel had nothing to clear.
    pub(crate) fn clear_listed(&mut self, cleared: &mut Option<String>) -> bool {
        if !self.notifications.iter().any(|n| listed(n, cleared.as_deref())) {
            return false;
        }
        let newest = self.notifications.iter().map(|n| n.id.clone()).max();
        *cleared = newest.max(cleared.take());
        self.mark_all_read();
        true
    }

    pub(crate) fn took_me(&mut self, me: Me) {
        self.me = Some(me.profile);
        self.unread = me.unread;
        self.features = me.features;
    }

    pub(crate) fn took_friends(&mut self, friends: Friends) {
        self.friends = friends.friends;
        self.incoming = friends.incoming;
        self.outgoing = friends.outgoing;
        self.blocked = friends.blocked;
    }

    pub(crate) fn me_id(&self) -> Option<&str> {
        self.me.as_ref().map(|p| p.user.id.as_str())
    }

    pub(crate) fn friend(&self, id: &str) -> Option<&Friend> {
        self.friends.iter().find(|f| f.user.id == id)
    }

    pub(crate) fn is_friend(&self, id: &str) -> bool {
        self.friend(id).is_some()
    }

    /// Friends that are online, away or busy, most recently talked to first, then by name.
    pub(crate) fn online(&self) -> Vec<&Friend> {
        let mut list: Vec<&Friend> = self.friends.iter().filter(|f| shows_online(&f.user)).collect();
        list.sort_by(|a, b| {
            b.last_message_at
                .cmp(&a.last_message_at)
                .then_with(|| a.user.name.to_lowercase().cmp(&b.user.name.to_lowercase()))
        });
        list
    }

    /// The online friends split into those playing `game` now and the rest, each in the order of [`Data::online`].
    pub(crate) fn by_game(&self, game: GameId) -> (Vec<&Friend>, Vec<&Friend>) {
        self.online()
            .into_iter()
            .partition(|f| super::presence::playing(&f.user, game))
    }

    /// Friends that are offline, most recently seen first.
    pub(crate) fn offline(&self) -> Vec<&Friend> {
        let mut list: Vec<&Friend> = self.friends.iter().filter(|f| !shows_online(&f.user)).collect();
        list.sort_by_key(|f| std::cmp::Reverse(f.user.presence.as_ref().map_or(0, |p| p.since)));
        list
    }

    /// Unread messages over every conversation.
    pub(crate) fn unread_messages(&self) -> u32 {
        self.friends.iter().map(|f| f.unread).sum()
    }

    pub(crate) fn conversation(&mut self, id: &str) -> &mut Conversation {
        self.conversations.entry(id.to_owned()).or_default()
    }

    /// Marks the conversation with `id` read on this side; their newest message's id when the server was not told of
    /// it yet. A conversation whose messages are still loading has none, so this is asked again once they are there.
    pub(crate) fn read(&mut self, id: &str) -> Option<String> {
        let friend = self.friends.iter_mut().find(|f| f.user.id == id)?;
        friend.unread = 0;
        let c = self.conversations.get_mut(id)?;
        let newest = c.messages.iter().rev().find(|m| m.from == id)?.id.clone();
        if c.told_read.as_ref().is_some_and(|told| *told >= newest) {
            return None;
        }
        c.told_read = Some(newest.clone());
        Some(newest)
    }

    /// The server did not take that `up_to` was read, so it is told again.
    pub(crate) fn read_failed(&mut self, id: &str, up_to: &str) {
        if let Some(c) = self.conversations.get_mut(id)
            && c.told_read.as_deref() == Some(up_to)
        {
            c.told_read = None;
        }
    }

    /// Accepting a request locally: the person moves from the requests into the friends.
    pub(crate) fn accepted(&mut self, request_id: &str, friend: Option<Friend>, now: i64) {
        let Some(at) = self.incoming.iter().position(|r| r.id == request_id) else {
            return;
        };
        let request = self.incoming.remove(at);
        let friend = friend.unwrap_or(Friend {
            user: request.user,
            since: now,
            unread: 0,
            last_message_at: None,
        });
        self.friends.retain(|f| f.user.id != friend.user.id);
        self.friends.push(friend);
        self.drop_request_notifications(request_id);
    }

    pub(crate) fn declined(&mut self, request_id: &str) {
        self.incoming.retain(|r| r.id != request_id);
        self.outgoing.retain(|r| r.id != request_id);
        self.drop_request_notifications(request_id);
    }

    fn drop_request_notifications(&mut self, request_id: &str) {
        for n in self
            .notifications
            .iter_mut()
            .filter(|n| n.data.get("request_id").and_then(serde_json::Value::as_str) == Some(request_id))
        {
            if !n.read {
                n.read = true;
                self.notifications_unread = self.notifications_unread.saturating_sub(1);
            }
        }
    }

    /// Notes this launcher's answer to the invitation `invite_id` on its notifications; `None` takes the note
    /// off again.
    pub(crate) fn answer_invitation(
        &mut self,
        invitation: Invitation,
        invite_id: &str,
        answer: Option<&str>,
    ) {
        for n in self.notifications.iter_mut().filter(|n| {
            Invitation::of(n.kind) == Some(invitation)
                && n.data.get("invite_id").and_then(serde_json::Value::as_str) == Some(invite_id)
        }) {
            if let Some(data) = n.data.as_object_mut() {
                match answer {
                    Some(answer) => data.insert("answer".into(), answer.into()),
                    None => data.remove("answer"),
                };
            }
        }
    }

    pub(crate) fn removed(&mut self, user_id: &str) {
        self.friends.retain(|f| f.user.id != user_id);
        self.conversations.remove(user_id);
    }

    pub(crate) fn mark_all_read(&mut self) {
        for n in &mut self.notifications {
            n.read = true;
        }
        self.notifications_unread = 0;
    }

    pub(crate) fn mark_read(&mut self, id: &str) {
        if let Some(n) = self.notifications.iter_mut().find(|n| n.id == id && !n.read) {
            n.read = true;
            self.notifications_unread = self.notifications_unread.saturating_sub(1);
        }
    }

    /// Puts a friend's new card in place, keeping their counts. A friend coming online is returned.
    fn presence(&mut self, user: UserCard) -> Option<UserCard> {
        let friend = self.friends.iter_mut().find(|f| f.user.id == user.id)?;
        let was = shows_online(&friend.user);
        friend.user = user;
        (!was && shows_online(&friend.user)).then(|| friend.user.clone())
    }

    /// Applies one event; what arrived that the player may want a popup for. `open` is the conversation on
    /// screen, whose messages arrive read.
    pub(crate) fn apply(&mut self, event: Event, open: Option<&str>) -> Option<Arrived> {
        match event {
            Event::Presence { user } => self.presence(user).map(Arrived::FriendOnline),
            Event::Dm { message, user } if message.removed => {
                if let Some(c) = self.conversations.get_mut(&user.id) {
                    c.took_down(message);
                }
                None
            }
            Event::Dm { message, user } => {
                let mine = self.me_id() == Some(message.from.as_str());
                let other = user.id.clone();
                if let Some(f) = self.friends.iter_mut().find(|f| f.user.id == other) {
                    f.last_message_at = Some(message.at);
                    if !mine && open != Some(other.as_str()) {
                        f.unread += 1;
                    }
                }
                self.conversation(&other).add(message.clone());
                (!mine).then_some(Arrived::Dm { from: user, message })
            }
            Event::DmRead { user_id, up_to } => {
                let c = self.conversation(&user_id);
                if c.read_up_to.as_deref().is_none_or(|r| r < up_to.as_str()) {
                    c.read_up_to = Some(up_to);
                }
                None
            }
            Event::Notification { notification, unread } => {
                self.notifications.retain(|n| n.id != notification.id);
                self.notifications.insert(0, notification.clone());
                self.notifications_unread = unread;
                Some(Arrived::Notification(notification))
            }
            Event::RoomChat { room, message } => {
                super::room_chat::merge(self.room_chat.entry(room).or_default(), vec![message]);
                None
            }
            Event::Me { profile } => {
                self.me = Some(profile);
                None
            }
            Event::Friends | Event::Unknown => None,
        }
    }
}

/// Whether someone shows in the Online section: online, away or busy.
pub(crate) fn shows_online(user: &UserCard) -> bool {
    user.presence
        .as_ref()
        .is_some_and(|p| matches!(p.status, Status::Online | Status::Away | Status::Dnd))
}

/// The status someone is shown with.
pub(crate) fn status_of(user: &UserCard) -> Status {
    user.presence.as_ref().map_or(Status::Offline, |p| p.status)
}
