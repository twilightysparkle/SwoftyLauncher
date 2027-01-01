//! Friends, presence, direct messages, notifications, room chat and addon comments: the types of the server's
//! social API (`/v1/social/*`, `/v1/mp/lobbies/{code}/chat`, `/v1/addons/{id}/comments`), one to one with
//! the contract. Every optional field defaults, and unknown fields and event types are ignored, so an older
//! launcher keeps working against a newer server.

use serde::{Deserialize, Serialize};

pub mod client;
pub mod clock;
pub mod comments;
pub mod events;
pub mod mock;

/// Someone as every social list shows them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UserCard {
    pub id: String,
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub badges: Vec<Badge>,
    /// Only for the caller's friends and the caller themself.
    #[serde(default)]
    pub presence: Option<Presence>,
    /// On a comment's author: `publisher` or `staff`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Their Discord profile banner (png or gif, 600 wide), when they have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_url: Option<String>,
    /// Their Discord banner colour (`#rrggbb`), when they picked one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_color: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Badge {
    Staff,
    Supporter,
    Creator,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Presence {
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub activity: Option<Activity>,
    #[serde(default)]
    pub since: i64,
}

/// What other people see. `Invisible` is only ever the caller's own chosen status.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Online,
    Away,
    Dnd,
    Invisible,
    #[default]
    #[serde(other)]
    Offline,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    #[serde(default)]
    pub kind: ActivityKind,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub room: Option<RoomRef>,
    /// The game it is in, such as `overcooked_2`: the one being played, or the launcher's open game. An older
    /// launcher sends none, which means F1 25 while playing.
    #[serde(default)]
    pub game: Option<String>,
    /// What an add-on set, under the same privacy as the activity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addon: Option<AddonActivity>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonActivity {
    pub id: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub join: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    #[default]
    Launcher,
    Playing,
    Room,
    Coop,
    TimeTrial,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RoomRef {
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub members: u32,
    #[serde(default)]
    pub seats: u32,
    #[serde(default)]
    pub joinable: bool,
    /// The room's game, such as `f1_manager_24`; servers before it said leave it out, which is F1 25.
    #[serde(default)]
    pub game: Option<String>,
}

impl RoomRef {
    /// Whether the room plays an F1 Manager 2024 career shared by its players.
    pub fn shared_career(&self) -> bool {
        self.mode == "shared_career" || self.game.as_deref() == Some(MANAGER_GAME)
    }

    /// Whether the room plays a 2-Player Career of F1 25, which the launcher has under Co-op.
    pub fn coop(&self) -> bool {
        self.mode == "coop" && !self.shared_career()
    }
}

/// The server's id for F1 Manager 2024, whose rooms play a shared career.
pub const MANAGER_GAME: &str = "f1_manager_24";

/// What the launcher tells the server it is doing (`PUT /v1/social/presence`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityReport {
    pub kind: ActivityKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addon: Option<AddonActivity>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub user: UserCard,
    #[serde(default)]
    pub bio: String,
    #[serde(default)]
    pub team: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub member_since: i64,
    #[serde(default)]
    pub showcase: Vec<String>,
    #[serde(default)]
    pub published: Vec<String>,
    #[serde(default)]
    pub stats: ProfileStats,
    #[serde(default)]
    pub friendship: Friendship,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub mutual: u32,
    /// The Co-op careers the caller shares with a friend, or on their own profile every one they play with
    /// someone; empty for everyone else.
    #[serde(default)]
    pub coop: Vec<CoopCareer>,
    /// Each game with shared careers, by its id (`f1_manager_24`), with what the profile's player has played of
    /// them; empty from a server too old to say.
    #[serde(default)]
    pub multiplayer: std::collections::BTreeMap<String, SharedCareers>,
    /// Only on the caller's own profile.
    #[serde(default)]
    pub privacy: Option<Privacy>,
    /// Only on the caller's own profile: the status they chose, `Invisible` included.
    #[serde(default)]
    pub status: Option<Status>,
}

/// A Co-op career on a profile, newest save first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CoopCareer {
    pub career_id: String,
    /// `standard_2025`, `f1_2026` or `progressive`.
    #[serde(default)]
    pub kind: String,
    /// The English name of the kind, for a kind this launcher doesn't know.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub season: Option<u32>,
    /// How many addons its Co-op set has; none for a career made before sets.
    #[serde(default)]
    pub addons: Option<u32>,
    /// The career's last save, in unix milliseconds.
    #[serde(default)]
    pub last_played_at: i64,
    /// Only on the caller's own profile: who they play it with.
    #[serde(default)]
    pub partner: Option<UserCard>,
}

/// A player's shared careers in one game, as their profile counts them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedCareers {
    /// The careers they play.
    #[serde(default)]
    pub careers: u32,
    /// Those of them they host.
    #[serde(default)]
    pub hosted: u32,
    /// The other people they share a career with.
    #[serde(default)]
    pub players: u32,
    /// When one of them last changed, in Unix milliseconds.
    #[serde(default)]
    pub last_played_at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileStats {
    #[serde(default)]
    pub friends: u32,
    #[serde(default)]
    pub comments: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Friendship {
    #[serde(rename = "self")]
    Me,
    Friends,
    Incoming,
    Outgoing,
    Blocked,
    #[default]
    #[serde(other)]
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Privacy {
    /// `everyone` or `nobody`.
    #[serde(default = "everyone")]
    pub requests: String,
    /// `friends` or `nobody`.
    #[serde(default = "friends")]
    pub messages: String,
    #[serde(default = "yes")]
    pub activity: bool,
    /// `friends` or `nobody`.
    #[serde(default = "friends")]
    pub room_join: String,
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            requests: everyone(),
            messages: friends(),
            activity: true,
            room_join: friends(),
        }
    }
}

fn everyone() -> String {
    "everyone".into()
}

fn friends() -> String {
    "friends".into()
}

fn yes() -> bool {
    true
}

/// The fields `PATCH /v1/social/me` changes; `None` leaves a field alone.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ProfileEdit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// `Some(None)` clears the team.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub showcase: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privacy: Option<Privacy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Unread {
    #[serde(default)]
    pub messages: u32,
    #[serde(default)]
    pub notifications: u32,
    #[serde(default)]
    pub requests: u32,
}

/// `GET /v1/social/me`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Me {
    pub profile: Profile,
    #[serde(default)]
    pub unread: Unread,
    /// What the server can do beyond the first social API, such as `addon_social`.
    #[serde(default)]
    pub features: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Friend {
    #[serde(flatten)]
    pub user: UserCard,
    #[serde(default)]
    pub since: i64,
    #[serde(default)]
    pub unread: u32,
    #[serde(default)]
    pub last_message_at: Option<i64>,
}

/// The kind of room you played in with someone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayedKind {
    Coop,
    /// An F1 Manager 2024 career shared by the room's players.
    SharedCareer,
    #[default]
    #[serde(other)]
    Race,
}

/// Someone you were in a multiplayer room with, as `GET /v1/social/recent` lists them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RecentPlayer {
    #[serde(flatten)]
    pub user: UserCard,
    /// When you last played together, unix milliseconds.
    #[serde(default)]
    pub last_at: i64,
    #[serde(default)]
    pub room_name: String,
    #[serde(default)]
    pub kind: PlayedKind,
    #[serde(default)]
    pub friendship: Friendship,
    /// The room's game; servers before it said leave it out, which is F1 25.
    #[serde(default)]
    pub game: Option<String>,
}

impl RecentPlayer {
    /// Whether you played an F1 Manager 2024 shared career together.
    pub fn shared_career(&self) -> bool {
        self.kind == PlayedKind::SharedCareer || self.game.as_deref() == Some(MANAGER_GAME)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FriendRequest {
    pub id: String,
    pub user: UserCard,
    #[serde(default)]
    pub at: i64,
}

/// `GET /v1/social/friends`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Friends {
    #[serde(default)]
    pub friends: Vec<Friend>,
    #[serde(default)]
    pub incoming: Vec<FriendRequest>,
    #[serde(default)]
    pub outgoing: Vec<FriendRequest>,
    #[serde(default)]
    pub blocked: Vec<UserCard>,
}

/// One direct message. `at` is in milliseconds; ids sort by time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub from: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub at: i64,
    #[serde(default)]
    pub nonce: Option<String>,
    /// Staff took it down: the server swapped the body for "Message removed by staff".
    #[serde(default)]
    pub removed: bool,
}

/// `GET /v1/social/dm/{user_id}`, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DmPage {
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub more: bool,
    #[serde(default)]
    pub read_up_to: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Notification {
    pub id: String,
    #[serde(default)]
    pub kind: NotificationKind,
    #[serde(default)]
    pub at: i64,
    #[serde(default)]
    pub read: bool,
    #[serde(default)]
    pub actor: Option<UserCard>,
    #[serde(default)]
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    FriendRequest,
    FriendAccepted,
    RoomInvite,
    /// A friend asks you to play a game with them; `data.game` names it.
    GameInvite,
    /// An invite an add-on sent for a friend; `data` has `game`, `addon` and `invite_id`.
    AddonInvite,
    CommentOnAddon,
    CommentReply,
    CommentPinned,
    System,
    /// Someone asks you to publish an addon with them; `data.invite_id` answers it, and `data.answer` says it has
    /// been answered or taken back.
    CopublishInvite,
    CopublishAccepted,
    CopublishDeclined,
    CopublishRemoved,
    CopublishLeft,
    /// Someone asks you to join their publisher; `data.invite_id` answers it, as for `CopublishInvite`.
    GroupInvite,
    GroupAccepted,
    GroupDeclined,
    GroupRemoved,
    GroupLeft,
    #[default]
    #[serde(other)]
    Other,
}

impl NotificationKind {
    /// Whether it is about who publishes an addon.
    pub fn copublish(self) -> bool {
        matches!(
            self,
            Self::CopublishInvite
                | Self::CopublishAccepted
                | Self::CopublishDeclined
                | Self::CopublishRemoved
                | Self::CopublishLeft
        )
    }

    /// Whether it is about who is in a publisher account.
    pub fn group(self) -> bool {
        matches!(
            self,
            Self::GroupInvite
                | Self::GroupAccepted
                | Self::GroupDeclined
                | Self::GroupRemoved
                | Self::GroupLeft
        )
    }

    /// Whether it is about publishing, an addon or a publisher account.
    pub fn publishing(self) -> bool {
        self.copublish() || self.group()
    }
}

/// An invitation to publish that is answered with Accept or Decline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invitation {
    /// To publish an addon with someone.
    Copublish,
    /// To join a publisher account.
    Group,
}

impl Invitation {
    /// The invitation a notification of `kind` carries.
    pub fn of(kind: NotificationKind) -> Option<Self> {
        match kind {
            NotificationKind::CopublishInvite => Some(Self::Copublish),
            NotificationKind::GroupInvite => Some(Self::Group),
            _ => None,
        }
    }

    /// Where its answer goes, under `/v1`.
    pub fn route(self) -> &'static str {
        match self {
            Self::Copublish => "publisher-invites",
            Self::Group => "group-invites",
        }
    }

    /// The field of the notification's data that names what the invitation is to.
    pub fn subject_key(self) -> &'static str {
        match self {
            Self::Copublish => "addon_name",
            Self::Group => "group_name",
        }
    }
}

/// `GET /v1/social/notifications`, newest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Notifications {
    #[serde(default)]
    pub items: Vec<Notification>,
    #[serde(default)]
    pub unread: u32,
}

/// Who wrote a room chat line, or who a system line is about.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RoomUser {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub badges: Vec<Badge>,
    /// Whether they hosted the room when the line was written.
    #[serde(default)]
    pub host: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RoomMessage {
    pub id: String,
    #[serde(default)]
    pub from: Option<RoomUser>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub at: i64,
    /// `joined`, `left`, `host` or `kicked` for a line the room wrote itself.
    #[serde(default)]
    pub system: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RoomChat {
    #[serde(default)]
    pub messages: Vec<RoomMessage>,
}

/// One thing that happened, from the events long poll.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Presence {
        user: UserCard,
    },
    Dm {
        message: Message,
        user: UserCard,
    },
    DmRead {
        user_id: String,
        up_to: String,
    },
    Friends,
    Notification {
        notification: Notification,
        #[serde(default)]
        unread: u32,
    },
    RoomChat {
        room: String,
        message: RoomMessage,
    },
    Me {
        profile: Profile,
    },
    #[serde(other)]
    Unknown,
}

/// `GET /v1/social/events`. `reset` means the cursor was unknown: refetch everything.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Events {
    #[serde(default)]
    pub cursor: u64,
    #[serde(default)]
    pub events: Vec<Event>,
    #[serde(default)]
    pub reset: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub id: String,
    #[serde(default)]
    pub addon: String,
    pub author: UserCard,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub at: i64,
    #[serde(default)]
    pub edited_at: Option<i64>,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub likes: u32,
    #[serde(default)]
    pub liked: bool,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub replies: u32,
    #[serde(default)]
    pub first_replies: Vec<Comment>,
    #[serde(default)]
    pub pinned: bool,
}

/// `GET /v1/addons/{id}/comments` and `GET /v1/comments/{id}/replies`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Comments {
    #[serde(default)]
    pub comments: Vec<Comment>,
    #[serde(default)]
    pub next: Option<String>,
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub pinned: Option<Comment>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReportTarget {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub user: Option<UserCard>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub addon: Option<String>,
}

/// A report as staff see it in Moderation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub id: String,
    #[serde(default)]
    pub at: i64,
    #[serde(default)]
    pub reporter: Option<UserCard>,
    #[serde(default)]
    pub target: ReportTarget,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub closed_by: Option<UserCard>,
}

/// What `POST /v1/social/reports` sends: `target` is `user`, `message`, `room_message` or `comment`, `reason` is
/// `spam`, `harassment`, `inappropriate` or `other`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NewReport {
    pub target: String,
    pub id: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// A room invite the server sent (`POST /v1/social/invites`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Invite {
    pub id: String,
    #[serde(default)]
    pub expires_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Reports {
    #[serde(default)]
    pub reports: Vec<Report>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_event_types_and_fields_are_ignored() {
        let page: Events = serde_json::from_str(
            r#"{"cursor":7,"events":[{"type":"friends"},{"type":"later_thing","x":1},
            {"type":"presence","user":{"id":"1","handle":"a","presence":{"status":"brb"},"extra":true}}]}"#,
        )
        .unwrap();
        assert_eq!(page.cursor, 7);
        assert_eq!(page.events[0], Event::Friends);
        assert_eq!(page.events[1], Event::Unknown);
        let Event::Presence { user } = &page.events[2] else {
            panic!("presence")
        };
        assert_eq!(user.presence.as_ref().unwrap().status, Status::Offline);
    }

    #[test]
    fn reads_the_copublish_notifications_and_lets_newer_kinds_through() {
        let page: Notifications = serde_json::from_str(
            r#"{"items":[{"id":"1","kind":"copublish_invite","data":{"invite_id":"i"},"later":1},
            {"id":"2","kind":"copublish_accepted"},{"id":"3","kind":"copublish_declined"},
            {"id":"4","kind":"copublish_removed"},{"id":"5","kind":"copublish_left"},
            {"id":"6","kind":"copublish_later"}],"unread":6}"#,
        )
        .unwrap();
        let kinds: Vec<NotificationKind> = page.items.iter().map(|n| n.kind).collect();
        assert!(kinds[..5].iter().all(|k| k.copublish()));
        assert_eq!(kinds[5], NotificationKind::Other);
    }

    #[test]
    fn reads_the_group_notifications_and_knows_which_ask_for_an_answer() {
        let page: Notifications = serde_json::from_str(
            r#"{"items":[{"id":"1","kind":"group_invite"},{"id":"2","kind":"group_accepted"},
            {"id":"3","kind":"group_declined"},{"id":"4","kind":"group_removed"},
            {"id":"5","kind":"group_left"}]}"#,
        )
        .unwrap();
        let kinds: Vec<NotificationKind> = page.items.iter().map(|n| n.kind).collect();
        assert!(
            kinds
                .iter()
                .all(|k| k.group() && k.publishing() && !k.copublish())
        );
        let asking: Vec<_> = kinds.iter().filter_map(|k| Invitation::of(*k)).collect();
        assert_eq!(asking, [Invitation::Group]);
    }

    #[test]
    fn a_friend_is_a_user_card_with_counts() {
        let friend: Friend =
            serde_json::from_str(r#"{"id":"9","handle":"jordi","name":"Jordi","since":5,"unread":2}"#)
                .unwrap();
        assert_eq!(friend.user.handle, "jordi");
        assert_eq!(friend.unread, 2);
    }

    #[test]
    fn own_profile_reads_self_friendship_and_privacy() {
        let me: Me = serde_json::from_str(
            r#"{"profile":{"user":{"id":"1"},"friendship":"self","privacy":{"requests":"nobody"},"status":"invisible"}}"#,
        )
        .unwrap();
        assert_eq!(me.profile.friendship, Friendship::Me);
        assert_eq!(me.profile.privacy.unwrap().messages, "friends");
        assert_eq!(me.profile.status, Some(Status::Invisible));
    }

    #[test]
    fn a_profile_reads_its_banner_and_coop_careers() {
        let profile: Profile = serde_json::from_str(
            r##"{"user":{"id":"2","banner_url":"https://cdn.discordapp.com/banners/2/a.png","banner_color":"#123456"},
            "coop":[{"career_id":"4127","kind":"progressive","name":"Progressive","season":2012,"addons":7,
            "last_played_at":1765500000000,"partner":{"id":"3","handle":"ashton_r"},"later":1},
            {"career_id":"9","kind":"f1_2026","season":null,"addons":null}]}"##,
        )
        .unwrap();
        assert_eq!(profile.user.banner_color.as_deref(), Some("#123456"));
        assert!(profile.user.banner_url.is_some());
        assert_eq!(profile.coop.len(), 2);
        assert_eq!(profile.coop[0].season, Some(2012));
        assert_eq!(profile.coop[0].partner.as_ref().unwrap().handle, "ashton_r");
        assert_eq!((profile.coop[1].addons, profile.coop[1].season), (None, None));
        let stranger: Profile = serde_json::from_str(r#"{"user":{"id":"5"}}"#).unwrap();
        assert!(stranger.coop.is_empty() && stranger.user.banner_url.is_none());
    }

    #[test]
    fn a_profile_reads_its_shared_careers_by_game() {
        let profile: Profile = serde_json::from_str(
            r#"{"user":{"id":"2"},"multiplayer":{"f1_manager_24":{"careers":2,"hosted":1,"players":3,
            "last_played_at":1765500000000},"later_game":{"careers":1,"later":true}}}"#,
        )
        .unwrap();
        assert_eq!(
            profile.multiplayer.get("f1_manager_24"),
            Some(&SharedCareers {
                careers: 2,
                hosted: 1,
                players: 3,
                last_played_at: Some(1_765_500_000_000),
            })
        );
        assert_eq!(profile.multiplayer["later_game"].careers, 1);
        let older: Profile = serde_json::from_str(r#"{"user":{"id":"5"}}"#).unwrap();
        assert!(older.multiplayer.is_empty(), "a server too old to say");
    }

    #[test]
    fn an_edit_sends_only_what_changed() {
        let edit = ProfileEdit {
            bio: Some("hi".into()),
            team: Some(None),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_string(&edit).unwrap(),
            r#"{"bio":"hi","team":null}"#
        );
    }
}
