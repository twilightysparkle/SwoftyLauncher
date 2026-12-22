//! The host's ids of each shared room this install joined, in `$DATA/registry/room-ids.json`. A replay
//! recorded in a room holds the host's ids, and nothing else keeps them once the game closes. Only the
//! ids are kept here; no build reads them yet.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::stdlib::reports;
use crate::{Loaded, Result};

use super::Overrides;

pub const ROOMS_FILE: &str = "room-ids.json";
const ROOMS_VERSION: u32 = 1;
/// Game starts kept, oldest dropped first. Starts with the same ids share one set.
const STARTS: usize = 400;
/// Different hosts' ids kept, the ones of the oldest starts dropped first.
const SETS: usize = 60;

/// One host's ids, as [`Overrides::rows`] and [`Overrides::registry`] hold them.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomIds {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rows: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub registry: BTreeMap<String, BTreeMap<String, i64>>,
}

impl RoomIds {
    fn is_empty(&self) -> bool {
        self.rows.values().all(BTreeMap::is_empty) && self.registry.values().all(BTreeMap::is_empty)
    }
}

/// A game start at `at` (Unix seconds): `set` is the index of the room's ids in [`Rooms::sets`], or none
/// for a start on this install's own ids. A start lasts until the next one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomStart {
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<usize>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rooms {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub sets: Vec<RoomIds>,
    #[serde(default)]
    pub starts: Vec<RoomStart>,
}

pub fn rooms_path(data: &Path) -> PathBuf {
    reports::path(data, ROOMS_FILE)
}

impl Rooms {
    pub fn read(data: &Path) -> Result<Self> {
        match crate::load_json::<Rooms>(&rooms_path(data))? {
            Loaded::Found(rooms) => Ok(rooms),
            Loaded::Missing | Loaded::Damaged(_) => Ok(Self::default()),
        }
    }

    /// Adds a start with the host's ids, or with none. False when that changes nothing: a start on the
    /// install's own ids only ends a room's, so without a room before it there is nothing to keep.
    fn add(&mut self, ids: Option<RoomIds>, at: i64) -> bool {
        let set = match ids.filter(|i| !i.is_empty()) {
            Some(ids) => Some(self.sets.iter().position(|s| *s == ids).unwrap_or_else(|| {
                self.sets.push(ids);
                self.sets.len() - 1
            })),
            None if self.starts.last().is_some_and(|s| s.set.is_some()) => None,
            None => return false,
        };
        self.starts.push(RoomStart { at, set });
        self.version = ROOMS_VERSION;
        self.trim(STARTS);
        while self.sets.len() > SETS {
            self.trim(self.starts.len() - 1);
        }
        true
    }

    /// Keeps the newest `keep` starts and the sets they use.
    fn trim(&mut self, keep: usize) {
        self.starts.drain(..self.starts.len().saturating_sub(keep));
        let mut kept = Vec::new();
        let mut moved = BTreeMap::new();
        for start in &mut self.starts {
            start.set = start.set.and_then(|old| {
                let ids = self.sets.get(old)?;
                Some(*moved.entry(old).or_insert_with(|| {
                    kept.push(ids.clone());
                    kept.len() - 1
                }))
            });
        }
        self.sets = kept;
    }

    /// The host's ids of the room that ran at `at`, or none when no room did.
    pub fn at(&self, at: i64) -> Option<&RoomIds> {
        let start = self.starts.iter().rev().find(|s| s.at <= at)?;
        self.sets.get(start.set?)
    }
}

/// Keeps what a game start at `at` runs on: the ids the host lent for a room, or none. A newer launcher's
/// file is left as it is: writing it here would drop the fields this one doesn't know.
pub fn note_start(data: &Path, lent: Option<&Overrides>, at: i64) -> Result<()> {
    let mut rooms = Rooms::read(data)?;
    if rooms.version > ROOMS_VERSION {
        return Ok(());
    }
    let ids = lent.map(|o| RoomIds {
        rows: o.rows.clone(),
        registry: o.registry.clone(),
    });
    if !rooms.add(ids, at) {
        return Ok(());
    }
    crate::write_json_shared(&rooms_path(data), &rooms)
}
