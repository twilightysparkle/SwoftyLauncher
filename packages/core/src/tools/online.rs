//! Read-only projections shared by the Launcher and the Tool broker.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::online::multiplayer::types::{MemberState, Phase, RoomMode, RoomSummary, SessionState};
use crate::online::server::sign_in::{Session, avatar_link};

#[derive(Serialize)]
pub struct Account {
    pub id: Option<String>,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub multiplayer: bool,
    pub coop: bool,
}

impl From<Session> for Account {
    fn from(session: Session) -> Self {
        Self {
            avatar_url: picture(session.id.as_deref(), session.avatar.as_deref()),
            id: session.id,
            display_name: session.name,
            multiplayer: session.allowed,
            coop: session.coop,
        }
    }
}

fn picture(id: Option<&str>, avatar: Option<&str>) -> Option<String> {
    avatar_link(id, avatar).filter(|url| url.starts_with("https://"))
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Member {
    pub id: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub slot: u8,
    pub host: bool,
    pub is_self: bool,
    pub connected: bool,
}

impl From<&MemberState> for Member {
    fn from(member: &MemberState) -> Self {
        Self {
            id: member.id.clone(),
            display_name: member.name.clone(),
            avatar_url: picture(Some(&member.id), member.avatar.as_deref()),
            slot: member.number,
            host: member.host,
            is_self: member.me,
            connected: member.connected,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Lobby {
    pub code: Option<String>,
    pub name: String,
    pub public: bool,
    pub mode: RoomMode,
    pub category: String,
    pub max_members: u32,
    pub local_host: bool,
    pub phase: LobbyPhase,
    pub game_connected: bool,
    pub members: Vec<Member>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LobbyPhase {
    Connecting,
    WaitingForGame,
    InLobby,
    Racing,
}

impl Lobby {
    pub fn of(state: &SessionState) -> Option<Self> {
        let room = state.room.as_ref()?;
        let phase = match &state.phase {
            Phase::Connecting(_) => LobbyPhase::Connecting,
            Phase::WaitingForGame(_) => LobbyPhase::WaitingForGame,
            Phase::InLobby => LobbyPhase::InLobby,
            Phase::Racing => LobbyPhase::Racing,
            Phase::Ended(_) | Phase::Failed(_) => return None,
        };
        Some(Self {
            code: room.public.then(|| room.code.clone()),
            name: room.name.clone(),
            public: room.public,
            mode: room.mode,
            category: room.category.clone(),
            max_members: room.max_members,
            local_host: state.host,
            phase,
            game_connected: state.lobby_connected,
            members: state.members.iter().take(64).map(Member::from).collect(),
        })
    }
}

#[derive(Serialize)]
pub struct ListedLobby {
    pub code: String,
    pub name: String,
    pub category: String,
    pub mode: RoomMode,
    pub members: u32,
    pub max_members: u32,
    pub created_at: u64,
    pub host: ListedHost,
}

#[derive(Serialize)]
pub struct ListedHost {
    pub id: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

impl From<RoomSummary> for ListedLobby {
    fn from(room: RoomSummary) -> Self {
        Self {
            code: room.code,
            name: room.name,
            category: room.category,
            mode: room.mode,
            members: room.members,
            max_members: room.max_members,
            created_at: room.created_at,
            host: ListedHost {
                avatar_url: picture(Some(&room.host.id), room.host.avatar.as_deref()),
                id: room.host.id,
                display_name: room.host.name,
            },
        }
    }
}

/// Identifies the account session on the private Launcher-to-broker channel.
pub fn binding(token: &str) -> String {
    crate::game_folder::baseline::hex(&Sha256::digest(token.as_bytes()))
}

pub const MAX_SNAPSHOT: u64 = 256 * 1024;

#[derive(Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub binding: Option<String>,
    pub lobby: Option<Lobby>,
}
