use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::launcher::TaskList;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum HostCall {
    Progress {
        done: f32,
        text: String,
    },
    Tasks(TaskList),
    GetState,
    SetState(Value),
    GameBuildKey,
    GameExeVersion,
    GameIsStock {
        rel: String,
    },
    GameOriginal {
        rel: String,
    },
    GameOriginalLang {
        code: String,
    },
    GameDir,
    AddonGameDir,
    RegistryDir,
    GameStatus,
    SteamSaveDir,
    SaveDir,
    ProfileTracks,
    ProfileHeads,
    User,
    Friends,
    Player {
        id: String,
    },
    SetActivity {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        join: Option<String>,
    },
    ClearActivity,
    Invite {
        to: String,
        join: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    Invites,
    AnswerInvite {
        id: String,
        accept: bool,
    },
    Open {
        page: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    Launcher,
    Addons,
    InstallAddon {
        path: PathBuf,
    },
    SetAddonEnabled {
        id: String,
        on: bool,
    },
    RemoveAddon {
        id: String,
    },
    MoveAddon {
        id: String,
        delta: isize,
    },
    Invalidate(#[serde(default)] Invalidate),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invalidate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}
