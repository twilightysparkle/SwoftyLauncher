//! The launcher's calls to the server's social API, one blocking function per route, on the session's [`Api`].

use std::fmt;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{
    ActivityReport, DmPage, Events, Friend, FriendRequest, Friends, Invitation, Invite, Me, Message,
    NewReport, Notifications, Profile, ProfileEdit, RecentPlayer, Report, Reports, RoomChat, RoomMessage,
    UserCard,
};
use crate::online::server::api::{Api, ApiError};
use crate::online::server::sign_in::{Ban, Ends};

/// How long the events long poll asks the server to hold an empty answer, in seconds.
pub const EVENTS_WAIT: u64 = 25;
/// How long the events long poll waits for the server before giving up on one answer.
pub const EVENTS_TIMEOUT: Duration = Duration::from_secs(35);

/// Why a social call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocialError {
    /// The server has no social API yet: it answered 404 on `/v1/social/me`.
    Unavailable,
    /// Screening turned the text down as a slur or a threat (422); the server's sentence says so.
    Blocked(String),
    /// Staff took away the right to post for a while or for good (`403 muted`).
    Muted(Muted),
    /// The account is banned from the launcher (`403 banned`).
    Banned(Ban),
    Api(ApiError),
}

/// A speaking ban as the server answers it: its sentence and when it ends.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Muted {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub until: Ends,
}

impl Muted {
    /// Whether the ban keeps the player quiet at `now` (unix seconds): it has an end that hasn't come, or none.
    /// One whose end the server didn't say is shown as its sentence instead, so it never keeps a box shut.
    pub fn lasts(&self, now: i64) -> bool {
        self.until != Ends::Unsaid && !self.until.passed(now)
    }
}

impl fmt::Display for SocialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => f.write_str("friends aren't available on this server yet"),
            Self::Blocked(message) => f.write_str(message),
            Self::Muted(m) => f.write_str(&m.message),
            Self::Banned(b) => write!(f, "this account is banned: {}", b.reason),
            Self::Api(e) => f.write_str(&e.message),
        }
    }
}

impl std::error::Error for SocialError {}

impl From<ApiError> for SocialError {
    fn from(e: ApiError) -> Self {
        match e.status {
            422 => Self::Blocked(e.message),
            _ => Self::Api(e),
        }
    }
}

impl SocialError {
    /// Reads a refusal: a mute or a ban with its end, a screening block, or any other error.
    fn refused(status: u16, retry_after: Option<u64>, body: &str) -> Self {
        let code = serde_json::from_str::<Value>(body)
            .ok()
            .and_then(|doc| doc.get("error").and_then(Value::as_str).map(str::to_owned));
        let typed = match code.as_deref() {
            Some("muted") => serde_json::from_str(body).ok().map(Self::Muted),
            Some("banned") => serde_json::from_str(body).ok().map(Self::Banned),
            _ => None,
        };
        typed.unwrap_or_else(|| {
            let mut e = ApiError::from_body(status, body);
            e.retry_after = e.retry_after.or(retry_after);
            Self::from(e)
        })
    }

    /// Whether the server couldn't be reached at all.
    pub fn offline(&self) -> bool {
        matches!(self, Self::Api(e) if e.status == 0)
    }

    /// Whether the session is no longer good: signed out elsewhere, expired or banned.
    pub fn signed_out(&self) -> bool {
        matches!(self, Self::Api(e) if e.status == 401)
    }

    pub fn status(&self) -> u16 {
        match self {
            Self::Unavailable => 404,
            Self::Blocked(_) => 422,
            Self::Muted(_) | Self::Banned(_) => 403,
            Self::Api(e) => e.status,
        }
    }
}

/// What asking someone to be friends did: sent a request, or made you friends when they had already asked you.
#[derive(Debug, Clone, PartialEq)]
pub enum Requested {
    Request(FriendRequest),
    Friend(Friend),
}

/// Why the server did not take an answer to an invitation to publish.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InviteRefusal {
    /// The server's sentence, when it sent one.
    pub message: Option<String>,
    /// The invitation was taken back, ran out or was answered already.
    pub gone: bool,
    /// The sign-in is no longer good.
    pub signed_out: bool,
}

impl InviteRefusal {
    fn read(status: u16, body: &str) -> Self {
        let doc: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let text = |key: &str| doc.get(key).and_then(Value::as_str).filter(|t| !t.is_empty());
        Self {
            message: text("message").or_else(|| text("error")).map(str::to_owned),
            gone: text("code") == Some("gone"),
            signed_out: status == 401,
        }
    }
}

/// Who a friend request goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target<'a> {
    Handle(&'a str),
    Id(&'a str),
}

pub type Result<T> = std::result::Result<T, SocialError>;

/// The social API with one session's token.
#[derive(Debug, Clone)]
pub struct Client {
    api: Api,
}

#[derive(Deserialize)]
struct ProfileAnswer {
    profile: Profile,
}

#[derive(Deserialize)]
struct UsersAnswer {
    #[serde(default)]
    users: Vec<UserCard>,
}

#[derive(Deserialize)]
struct RecentAnswer {
    #[serde(default)]
    players: Vec<RecentPlayer>,
}

#[derive(Deserialize)]
struct RequestAnswer {
    #[serde(default)]
    request: Option<FriendRequest>,
    #[serde(default)]
    friend: Option<Friend>,
}

#[derive(Deserialize)]
struct FriendAnswer {
    friend: Friend,
}

#[derive(Deserialize)]
struct MessageAnswer {
    message: Message,
}

#[derive(Deserialize)]
struct RoomMessageAnswer {
    message: RoomMessage,
}

#[derive(Deserialize)]
struct UnreadAnswer {
    #[serde(default)]
    unread: u32,
}

#[derive(Deserialize)]
struct InviteAnswer {
    invite: Invite,
}

#[derive(Deserialize)]
struct ReportAnswer {
    report: Report,
}

impl Client {
    pub fn new(token: &str) -> Self {
        Self { api: Api::new(token) }
    }

    pub fn with_api(api: Api) -> Self {
        Self { api }
    }

    /// The caller's own profile and unread counts. A server without the social API answers
    /// [`SocialError::Unavailable`].
    pub fn me(&self) -> Result<Me> {
        self.call("GET", "/v1/social/me", None)
            .map_err(|e| match e.status() {
                404 => SocialError::Unavailable,
                _ => e,
            })
    }

    /// Sends an add-on's invite (`POST /v1/social/invites`); its id.
    pub fn addon_invite(&self, to: &str, game: &str, addon: &str, join: &str, text: &str) -> Result<String> {
        let mut body = json!({ "to": to, "game": game, "addon": { "id": addon, "join": join } });
        if !text.trim().is_empty() {
            body["addon"]["text"] = text.into();
        }
        let answer: InviteAnswer = self.call("POST", "/v1/social/invites", Some(&body))?;
        Ok(answer.invite.id)
    }

    pub fn patch_me(&self, edit: &ProfileEdit) -> Result<Profile> {
        let body = serde_json::to_value(edit).unwrap_or(Value::Null);
        let answer: ProfileAnswer = self.api.call_json("PATCH", "/v1/social/me", Some(&body))?;
        Ok(answer.profile)
    }

    pub fn user(&self, handle_or_id: &str) -> Result<Profile> {
        let answer: ProfileAnswer = self
            .api
            .get_json(&format!("/v1/social/users/{}", percent(handle_or_id)))?;
        Ok(answer.profile)
    }

    /// People whose handle starts with or whose name contains `query` (at least 2 characters).
    pub fn search(&self, query: &str) -> Result<Vec<UserCard>> {
        let answer: UsersAnswer = self
            .api
            .get_json(&format!("/v1/social/search?q={}", percent(query.trim())))?;
        Ok(answer.users)
    }

    /// The people you were last in multiplayer rooms with, newest first; a server without the list is Unavailable.
    pub fn recent(&self, limit: u32) -> Result<Vec<RecentPlayer>> {
        let answer: RecentAnswer = self
            .api
            .get_json(&format!("/v1/social/recent?limit={limit}"))
            .map_err(|e| match e.status {
                404 => SocialError::Unavailable,
                _ => SocialError::Api(e),
            })?;
        Ok(answer.players)
    }

    pub fn friends(&self) -> Result<Friends> {
        Ok(self.api.get_json("/v1/social/friends")?)
    }

    pub fn request(&self, to: Target<'_>) -> Result<Requested> {
        let body = match to {
            Target::Handle(handle) => json!({ "handle": handle.trim().trim_start_matches('@') }),
            Target::Id(id) => json!({ "user_id": id }),
        };
        let answer: RequestAnswer = self.post("/v1/social/friends/requests", &body)?;
        match (answer.request, answer.friend) {
            (_, Some(friend)) => Ok(Requested::Friend(friend)),
            (Some(request), None) => Ok(Requested::Request(request)),
            (None, None) => Err(SocialError::Api(ApiError {
                status: 200,
                message: "the server's answer to the friend request is empty".into(),
                retry_after: None,
                offline: false,
            })),
        }
    }

    pub fn accept(&self, request_id: &str) -> Result<Friend> {
        let path = format!("/v1/social/friends/requests/{}/accept", percent(request_id));
        let answer: FriendAnswer = self.post(&path, &json!({}))?;
        Ok(answer.friend)
    }

    pub fn decline(&self, request_id: &str) -> Result<()> {
        let path = format!("/v1/social/friends/requests/{}/decline", percent(request_id));
        self.post::<Value>(&path, &json!({})).map(drop)
    }

    /// Takes back a request the caller sent.
    pub fn cancel(&self, request_id: &str) -> Result<()> {
        self.delete(&format!("/v1/social/friends/requests/{}", percent(request_id)))
    }

    pub fn remove(&self, user_id: &str) -> Result<()> {
        self.delete(&format!("/v1/social/friends/{}", percent(user_id)))
    }

    pub fn block(&self, user_id: &str) -> Result<()> {
        let path = format!("/v1/social/blocks/{}", percent(user_id));
        self.post::<Value>(&path, &json!({})).map(drop)
    }

    pub fn unblock(&self, user_id: &str) -> Result<()> {
        self.delete(&format!("/v1/social/blocks/{}", percent(user_id)))
    }

    pub fn report(&self, report: &NewReport) -> Result<()> {
        let body = serde_json::to_value(report).unwrap_or(Value::Null);
        self.post::<Value>("/v1/social/reports", &body).map(drop)
    }

    /// Tells the server what the launcher is doing; `None` clears it.
    pub fn presence(&self, activity: Option<&ActivityReport>) -> Result<()> {
        let put = |activity: Option<&ActivityReport>| {
            let body = json!({ "activity": activity });
            self.api
                .call_json::<Value>("PUT", "/v1/social/presence", Some(&body))
                .map(drop)
                .map_err(SocialError::from)
        };
        let sent = put(activity);
        let (Err(e), Some(report)) = (&sent, activity) else {
            return sent;
        };
        let Some(addon) = &report.addon else {
            return sent;
        };
        if !matches!(e.status(), 400 | 403 | 422) {
            return sent;
        }
        // A refused update leaves the one before it showing, so it goes again without the add-on's part.
        let plain = ActivityReport {
            addon: None,
            ..report.clone()
        };
        put(Some(&plain))?;
        if matches!(e.status(), 400 | 422)
            && let Some(api) = crate::launcher_api::current()
        {
            api.refused_activity(addon);
        }
        Ok(())
    }

    /// Up to `limit` messages with `user_id` before the message `before` (the newest without it), oldest first.
    pub fn dm(&self, user_id: &str, before: Option<&str>, limit: u32) -> Result<DmPage> {
        let mut path = format!("/v1/social/dm/{}?limit={limit}", percent(user_id));
        if let Some(before) = before {
            path.push_str(&format!("&before={}", percent(before)));
        }
        Ok(self.api.get_json(&path)?)
    }

    pub fn send_dm(&self, user_id: &str, body: &str, nonce: &str) -> Result<Message> {
        let path = format!("/v1/social/dm/{}", percent(user_id));
        let answer: MessageAnswer = self.post(&path, &json!({ "body": body, "nonce": nonce }))?;
        Ok(answer.message)
    }

    pub fn read_dm(&self, user_id: &str, up_to: &str) -> Result<()> {
        let path = format!("/v1/social/dm/{}/read", percent(user_id));
        self.post::<Value>(&path, &json!({ "up_to": up_to })).map(drop)
    }

    pub fn notifications(&self, before: Option<&str>) -> Result<Notifications> {
        let path = match before {
            Some(before) => format!("/v1/social/notifications?limit=30&before={}", percent(before)),
            None => "/v1/social/notifications?limit=30".to_owned(),
        };
        Ok(self.api.get_json(&path)?)
    }

    /// Marks the notifications `ids` read, or every one with `None`; the answer is how many are still unread.
    pub fn read_notifications(&self, ids: Option<&[String]>) -> Result<u32> {
        let body = match ids {
            Some(ids) => json!({ "ids": ids }),
            None => json!({ "all": true }),
        };
        let answer: UnreadAnswer = self.post("/v1/social/notifications/read", &body)?;
        Ok(answer.unread)
    }

    pub fn invite(&self, to: &str, room_code: &str) -> Result<Invite> {
        let answer: InviteAnswer =
            self.post("/v1/social/invites", &json!({ "to": to, "room_code": room_code }))?;
        Ok(answer.invite)
    }

    /// Asks a friend to play `game` (a game id such as `overcooked_2`) together, outside a room.
    pub fn invite_to_game(&self, to: &str, game: &str) -> Result<Invite> {
        let answer: InviteAnswer = self.post("/v1/social/invites", &json!({ "to": to, "game": game }))?;
        Ok(answer.invite)
    }

    pub fn decline_invite(&self, invite_id: &str) -> Result<()> {
        let path = format!("/v1/social/invites/{}/decline", percent(invite_id));
        self.post::<Value>(&path, &json!({})).map(drop)
    }

    /// Accepts or declines an invitation to publish.
    pub fn answer_invitation(
        &self,
        invitation: Invitation,
        invite_id: &str,
        accept: bool,
    ) -> std::result::Result<(), InviteRefusal> {
        let verb = if accept { "accept" } else { "decline" };
        let path = format!("/v1/{}/{}/{verb}", invitation.route(), percent(invite_id));
        match self.api.call_raw("POST", &path, Some(&json!({}))) {
            Ok((200..=299, _, _)) => Ok(()),
            Ok((status, _, body)) => Err(InviteRefusal::read(status, &body)),
            Err(e) => Err(InviteRefusal {
                message: Some(e.message),
                ..InviteRefusal::default()
            }),
        }
    }

    /// The room's chat after the message `after`, or all of it kept.
    pub fn room_chat(&self, code: &str, after: Option<&str>) -> Result<RoomChat> {
        let mut path = format!("/v1/mp/lobbies/{}/chat", percent(code));
        if let Some(after) = after {
            path.push_str(&format!("?after={}", percent(after)));
        }
        Ok(self.api.get_json(&path)?)
    }

    pub fn send_room_chat(&self, code: &str, body: &str, nonce: &str) -> Result<RoomMessage> {
        let path = format!("/v1/mp/lobbies/{}/chat", percent(code));
        let answer: RoomMessageAnswer = self.post(&path, &json!({ "body": body, "nonce": nonce }))?;
        Ok(answer.message)
    }

    /// The reports staff see, `open` or `closed`.
    pub fn reports(&self, state: &str) -> Result<Reports> {
        Ok(self
            .api
            .get_json(&format!("/v1/social/admin/reports?state={}", percent(state)))?)
    }

    /// Closes a report with `action`: `dismiss`, `remove`, `mute_24h`, `mute_7d` or `ban`.
    pub fn act_on_report(&self, id: &str, action: &str) -> Result<Report> {
        let path = format!("/v1/social/admin/reports/{}", percent(id));
        let answer: ReportAnswer = self.post(&path, &json!({ "action": action }))?;
        Ok(answer.report)
    }

    /// One turn of the events long poll from `cursor`.
    pub fn events(&self, cursor: u64) -> std::result::Result<Events, ApiError> {
        self.api.get_json_within(
            &format!("/v1/social/events?cursor={cursor}&wait={EVENTS_WAIT}"),
            EVENTS_TIMEOUT,
        )
    }

    fn post<T: DeserializeOwned>(&self, path: &str, body: &Value) -> Result<T> {
        self.call("POST", path, Some(body))
    }

    fn call<T: DeserializeOwned>(&self, method: &str, path: &str, body: Option<&Value>) -> Result<T> {
        answer(&self.api, method, path, body)
    }

    fn delete(&self, path: &str) -> Result<()> {
        self.api
            .call_json::<Value>("DELETE", path, None)
            .map(drop)
            .map_err(SocialError::from)
    }
}

/// A social call whose refusals come back typed: a mute or a ban with its end, a screening block, or any other.
pub(crate) fn answer<T: DeserializeOwned>(
    api: &Api,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<T> {
    let (status, retry_after, text) = api.call_raw(method, path, body)?;
    if !(200..300).contains(&status) {
        return Err(SocialError::refused(status, retry_after, &text));
    }
    let text = if text.trim().is_empty() { "null" } else { &text };
    serde_json::from_str(text).map_err(|e| {
        SocialError::Api(ApiError {
            status,
            message: format!("the server's answer to {method} {path} is not valid: {e}"),
            retry_after: None,
            offline: false,
        })
    })
}

fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b':' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests;
