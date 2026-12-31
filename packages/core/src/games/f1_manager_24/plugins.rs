//! `plugins.json`: what Swofty Std native is told about the DLLs addons ship with `operations.native` and about the
//! tracks the build added. Play puts it beside `arm.json`, and the DLLs in `plugins/` next to it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::addons::option_values;
use super::build::addons::{ADDON_DATA_DIR, OnAddon};
use super::native::game_path;

pub const PLUGINS_FILE: &str = "plugins.json";
pub const PLUGINS_DIR: &str = "plugins";
pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginsFile {
    pub schema: u32,
    /// In load order.
    pub plugins: Vec<Plugin>,
    /// By id.
    pub tracks: Vec<AddedTrack>,
}

/// One DLL of an addon that is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plugin {
    /// Its name in `plugins/`, `<load order>-<addon>-<n>.dll`.
    pub file: String,
    pub addon: String,
    pub name: String,
    pub version: String,
    /// The addon's folder and its data folder, as the game sees them.
    pub dir: String,
    pub data: String,
    /// Every option's value: the player's where set, the default otherwise.
    pub options: Map<String, Value>,
}

/// A track the build added past the game's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddedTrack {
    pub id: u8,
    /// Its `ERaceTrack` enumerator.
    #[serde(rename = "enum")]
    pub enum_name: String,
    /// `<addon>/<record key>`, the same in every install.
    pub key: String,
    pub addon: String,
    pub version: String,
    pub name: String,
    /// SHA-256 of the record and the files it uses.
    pub hash: String,
}

/// One plugin of a build: what `plugins.json` says of it, and the DLL it is copied from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shipped {
    pub plugin: Plugin,
    pub src: PathBuf,
}

/// The plugins of the addons `on`, which are in load order.
pub fn shipped(on: &[OnAddon]) -> Vec<Shipped> {
    on.iter()
        .filter_map(|a| {
            let native = a.declared().operations.native;
            (!native.is_empty()).then_some((a, native))
        })
        .enumerate()
        .flat_map(|(place, (a, native))| {
            let dir = std::path::absolute(&a.dir).unwrap_or_else(|_| a.dir.clone());
            let data = dir
                .ancestors()
                .nth(2)
                .unwrap_or(Path::new(""))
                .join(ADDON_DATA_DIR)
                .join(&a.id);
            let options = option_values(&a.option_list, &a.dir, &a.saved);
            native.into_iter().enumerate().map(move |(n, dll)| Shipped {
                src: a.dir.join(&dll.dll),
                plugin: Plugin {
                    file: format!("{place:03}-{}-{n}.dll", a.id),
                    addon: a.id.clone(),
                    name: a.name.clone(),
                    version: a.version.clone(),
                    dir: game_path(&dir),
                    data: game_path(&data),
                    options: options.clone(),
                },
            })
        })
        .collect()
}
