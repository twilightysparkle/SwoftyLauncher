//! `swofty/registry.json`, what the runtime half of the std lib reads first: the addons on in load order with their
//! entry modules and option values, the runtime registries' records that won, and the conflicts the build settled.
//! The std lib's README ("The registry") is the other side of this format.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::addons::{Kind, OnAddon};
use super::records::{self, Record, Resolved};
use crate::games::Conflict;

/// The registry's place in the UI tree.
pub const PATH: &str = "swofty/registry.json";
pub const SCHEMA: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Registry {
    pub schema: u32,
    /// The launcher version that built it.
    pub launcher: String,
    /// The std lib version, from the core's `core.json`, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub std: Option<String>,
    /// The core (the std lib's loader) version, from the same file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core: Option<String>,
    /// The Steam build of the copy it was built for, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_build: Option<String>,
    /// Every addon has the whole native API in the game ([`super::super::native::API_ENV`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub api: bool,
    pub addons: Vec<Entry>,
    /// The runtime registries' records that won, by registry, each list in load order.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub records: BTreeMap<String, Vec<Rec>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<Conflict>,
    /// The `track` records as cores before the std lib list custom tracks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
    /// Where the in-game core reaches the launcher while the game runs; none without a bridge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge: Option<Bridge>,
    /// The launcher's home data for the main menu as the build found it, F1 25's `home_menu.json`, its pictures in
    /// the pak under [`super::super::home::DIR`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<Value>,
    /// The career types of the addons on, for the New Career picker; the stock career is not listed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub careers: Vec<super::careers::Career>,
    /// The career type the build mounted its career-scoped pak sets for, which the in-game core compares with the
    /// career a player loads; none when no addon has such a set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<String>,
    /// The pak sets an addon mounts for one career type only, which the in-game core compares to tell whether a
    /// loaded career needs a set other than the mounted ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub look_sets: Vec<LookSet>,
    /// The own ids the game reads without a track built for them (an installed addon's track while it is off, or a
    /// track a save races that no installed addon has), which the in-game core names when the next race is at one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off_tracks: Vec<OffTrack>,
}

/// A pak set mounted only for the career type `career` of `addon`, a bare key or the full career type id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookSet {
    pub addon: String,
    pub set: String,
    pub career: String,
}

/// An own id with no level on: see [`super::apply::StandIn`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffTrack {
    pub id: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addon_name: Option<String>,
}

/// The launcher's bridge URLs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bridge {
    /// `GET` gives every option value of the addons on; `POST` sets one.
    pub options: String,
    /// `GET` gives the home data fresh, each picture at `<home>/<name>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    /// `POST {"url"}` opens a YouTube video in the browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    /// `POST <career>/start` rewrites a fresh career into a season, `GET <career>/of` gives a save's career type
    /// and `GET`/`POST <career>/pending` hold the New Career flow's state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub career: Option<String>,
}

impl Bridge {
    /// The bridge whose options URL is `options`; the other URLs sit beside it when it ends in `/options`.
    pub fn at(options: String) -> Self {
        let beside = |name: &str| options.strip_suffix("/options").map(|b| format!("{b}/{name}"));
        Self {
            home: beside("home"),
            open: beside("open"),
            career: beside("career"),
            options,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub kind: Vec<String>,
    /// Its place in the load order, from 0.
    pub order: usize,
    /// Its entry module as a path under `/Game/UIGameface/`; none for an addon without scripts.
    pub entry: Option<String>,
    /// Its option values: the player's where set, each `option` record's `default` otherwise.
    pub options: Map<String, Value>,
    /// The Swofty Std native capabilities its manifest lists, which `std.native` lets it reach in game.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub native: Vec<String>,
}

/// A record as the runtime reads it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rec {
    /// `<addon>/<key>`.
    pub id: String,
    pub addon: String,
    pub key: String,
    pub data: Value,
}

/// A custom track, as cores before the std lib list it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub addon: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// The track slot it takes.
    pub slot: String,
}

/// The versions the registry names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Versions {
    pub launcher: String,
    pub std: Option<String>,
    pub core: Option<String>,
    pub game_build: Option<String>,
}

impl Registry {
    /// The registry for the addons `on` with the records `resolved` and `more` (records the appliers made).
    pub fn new(versions: Versions, on: &[OnAddon], resolved: &Resolved, more: &[Record]) -> Self {
        let mut by_registry: BTreeMap<String, Vec<Rec>> = BTreeMap::new();
        let runtime = resolved
            .records
            .iter()
            .filter(|(name, _)| !records::BUILD_ONLY.contains(&name.as_str()))
            .flat_map(|(_, list)| list)
            .chain(more);
        for r in runtime {
            by_registry.entry(r.registry.clone()).or_default().push(Rec {
                id: r.id.clone(),
                addon: r.addon.clone(),
                key: r.key.clone(),
                data: r.data.clone(),
            });
        }
        let tracks = resolved
            .of("track")
            .iter()
            .filter_map(|r| {
                let text = |f: &str| r.data.get(f).and_then(Value::as_str).map(str::to_owned);
                Some(Track {
                    addon: r.addon.clone(),
                    name: text("name")
                        .or_else(|| on.iter().find(|a| a.id == r.addon).map(|a| a.name.clone()))?,
                    country: text("country"),
                    slot: text("slot")?,
                })
            })
            .collect();
        Self {
            api: false,
            schema: SCHEMA,
            launcher: versions.launcher,
            std: versions.std,
            core: versions.core,
            game_build: versions.game_build,
            addons: on
                .iter()
                .enumerate()
                .map(|(order, a)| Entry {
                    id: a.id.clone(),
                    name: a.name.clone(),
                    version: a.version.clone(),
                    author: a.author.clone(),
                    kind: a.kinds.iter().map(|k| Kind::name(*k).to_owned()).collect(),
                    order,
                    entry: a.entry.clone(),
                    options: records::option_values(resolved, a),
                    native: a.native.clone(),
                })
                .collect(),
            records: by_registry,
            conflicts: resolved.conflicts.clone(),
            tracks,
            bridge: None,
            home: None,
            careers: Vec::new(),
            look: None,
            look_sets: Vec::new(),
            off_tracks: Vec::new(),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = serde_json::to_vec_pretty(self).expect("a registry serialises");
        out.push(b'\n');
        out
    }
}
