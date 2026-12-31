//! The launcher API: friends, presence and invites for add-ons. The shapes here are what the host
//! calls carry.

use serde::{Deserialize, Serialize};

/// The methods the launcher answers, as `launcher` lists them.
pub const METHODS: [&str; 10] = [
    "user",
    "friends",
    "player",
    "set_activity",
    "clear_activity",
    "invite",
    "invites",
    "answer_invite",
    "open",
    "launcher",
];

/// Another player, as one add-on sees them. `id` is made for that add-on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Player {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub friend: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presence: Option<PlayerPresence>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerPresence {
    pub status: String,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    #[serde(default)]
    pub since: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<ActivityJoin>,
}

/// What a friend's activity lets you join, only ever the calling add-on's own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityJoin {
    pub addon: String,
    pub data: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonInvite {
    pub id: String,
    pub from: Player,
    pub join: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentInvite {
    pub id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnsweredInvite {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherInfo {
    pub version: String,
    pub game: String,
    pub methods: Vec<String>,
    pub signed_in: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Unavailable,
    SignedOut,
    NotAllowed,
    Refused,
    Busy,
    #[default]
    #[serde(other)]
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    /// Seconds to wait, with [`ErrorCode::Busy`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u64>,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retry_after: None,
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}
