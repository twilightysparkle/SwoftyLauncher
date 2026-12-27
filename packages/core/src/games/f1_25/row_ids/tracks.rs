use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::Loaded;
use crate::ops::IdFrom;

use super::{FILE, File, Store, addon_of, path, row_name};

/// The table name of the track rows `track.add` adds; the game reads their `statId` in a byte, 0xff = none.
pub(super) const TRACK_TABLE: &str = "tracks.Track";
pub const TRACK_STAT_MAX: i64 = 254;
/// The highest id of a track the game ships. The rows up to it are the same in every install.
const STOCK_TRACK_MAX: i64 = 42;

/// The `<table>.<row>/<label>` name of the track row `track.add` adds for the track `code`, as a build's added-row
/// ids and [`Overrides::rows`] name it.
pub fn track_row(code: &str) -> String {
    format!("{TRACK_TABLE}/{code}")
}

/// Whether `id` can be the one of an added track: above the tracks the game ships, which every install numbers alike,
/// and one the game reads.
pub fn is_added_track_id(id: i64) -> bool {
    (STOCK_TRACK_MAX + 1..=TRACK_STAT_MAX).contains(&id)
}

/// The ids for a track of the game's database that gives its own up for a room, best first: from the middle, away from
/// the rows a build adds, from the lowest up, and the records the core adds, from the highest down. Another player's
/// tracks have those numbers too.
pub fn aside_track_ids() -> impl Iterator<Item = i64> {
    const FIRST: i64 = 150;
    (STOCK_TRACK_MAX + 1..=FIRST)
        .rev()
        .chain(FIRST + 1..=TRACK_STAT_MAX)
}

#[cfg(test)]
thread_local! {
    static MOVES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Turns [`game_tracks_move`] on or off for this test's thread.
#[cfg(test)]
pub fn move_game_tracks(on: bool) {
    MOVES.with(|m| m.set(on));
}

/// Whether a track of the game's database gives its id up for a race room whose host has another track with it. Off
/// until it has been seen in a room of two games; `SWOFTY_TRACK_MOVES=1` turns it on.
pub fn game_tracks_move() -> bool {
    #[cfg(test)]
    if MOVES.with(std::cell::Cell::get) {
        return true;
    }
    std::env::var_os("SWOFTY_TRACK_MOVES").is_some_and(|v| v == "1")
}

impl Store {
    /// Whether this store keeps `id` for a track, on or off.
    pub fn keeps_track_id(&self, id: i64) -> bool {
        self.by_id
            .get(TRACK_TABLE)
            .is_some_and(|ids| ids.contains_key(&id))
    }

    /// The room host's id for the track `code` of `addon`, for a row the game's database already has. It comes from
    /// another player's PC, so one no added track can have is none. A guest's build takes it in a career room too, since
    /// the save the host sends holds the host's ids. None for the ids a career lends its host: the save may hold the id
    /// that row has, so the row stays as it is.
    pub fn lent_track_id(&self, addon: &str, code: &str) -> Option<i64> {
        let key = format!("{addon}/{}", track_row(code));
        self.lent
            .get(&key)
            .copied()
            .filter(|id| !self.lent_career && is_added_track_id(*id))
    }

    /// The stat id of the track row `addon` adds for the track `code` through `track.add`, kept in the store under
    /// `<addon>/tracks.Track/<code>`: the id kept for it, else `seed` (the id the last build gave it), else the first
    /// free id from `top`, the table's highest plus one, to [`TRACK_STAT_MAX`] and then from 0. `held` says whether a
    /// track row of this build holds an id. An id kept for any other track stays that track's whether or not its addon
    /// is on, so no id is ever given to two tracks; only when every id is kept does a track whose addon the build
    /// leaves out give its id up.
    pub fn track_stat_id(
        &mut self,
        addon: &str,
        code: &str,
        seed: Option<i64>,
        top: i64,
        held: &dyn Fn(i64) -> bool,
    ) -> std::result::Result<(i64, String), String> {
        let base = format!("{addon}/{}", track_row(code));
        let mut nth = 0;
        let key = loop {
            let key = match nth {
                0 => base.clone(),
                n => format!("{base}#{}", n + 1),
            };
            if self.claimed.insert(key.clone()) {
                break key;
            }
            nth += 1;
        };
        let blocked = |s: &Self, id: i64| {
            !(0..=TRACK_STAT_MAX).contains(&id)
                || held(id)
                || s.by_id
                    .get(TRACK_TABLE)
                    .and_then(|ids| ids.get(&id))
                    .is_some_and(|k| *k != key)
        };
        let kept = self.get(&key);
        if let Some(id) = kept.filter(|id| !blocked(self, *id)) {
            return Ok((id, format!("stat id {id} (kept from {FILE})")));
        }
        if kept.is_none()
            && let Some(id) = seed.filter(|id| !blocked(self, *id))
        {
            self.put(&key, id, IdFrom::Seeded);
            return Ok((id, format!("stat id {id} (as the last build gave it)")));
        }
        let from = match kept {
            Some(_) => IdFrom::Moved,
            None => IdFrom::Next,
        };
        let free = (top.max(0)..=TRACK_STAT_MAX)
            .chain(0..top.clamp(0, TRACK_STAT_MAX + 1))
            .find(|id| !blocked(self, *id));
        // Every id is kept for some track ever installed: the id of a track whose addon this build leaves out goes to
        // this one. A track of an addon in the build never lends its id, whether or not the build reached it yet.
        // Saves name a track by its id and no record says which ids careers use, so a calendar that named the left-out
        // track shows this one from then on. The left-out track takes a free or spare id again when it is turned on;
        // the ids UDP telemetry reports never change with it (udp_ids.rs, swofty_track_id).
        let spare = || {
            self.by_id
                .get(TRACK_TABLE)
                .into_iter()
                .flatten()
                .filter(|(id, k)| {
                    **k != key
                        && (0..=TRACK_STAT_MAX).contains(*id)
                        && !held(**id)
                        && !self.claimed.contains(*k)
                        && !self.career_left_out.contains(*k)
                        && !self.building.contains(addon_of(k))
                })
                .map(|(id, k)| (*id, k.clone()))
                .min()
        };
        let (id, from, lent) = match free {
            Some(id) => (id, from, None),
            None => match spare() {
                Some((id, k)) => (id, IdFrom::Reused, Some(k)),
                None => {
                    return Err(format!(
                        "{code}: tracks have no free statId up to {TRACK_STAT_MAX}, the highest the game reads, and every track that holds \
                         one is in this build"
                    ));
                }
            },
        };
        self.put(&key, id, from);
        if let Some(k) = lent {
            self.reused += 1;
            return Ok((
                id,
                format!(
                    "stat id {id} (every id is kept; this one was {}, whose addon is off)",
                    row_name(&k)
                ),
            ));
        }
        let why = match kept {
            Some(old) => format!("stat id {id} (the {old} kept for it is held by another track)"),
            None => format!("stat id {id} (new, kept in {FILE})"),
        };
        Ok((id, why))
    }
}

/// A track an addon adds: the addon and the track's code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackKey {
    pub addon: String,
    pub code: String,
}

impl TrackKey {
    fn of(key: &str) -> Option<Self> {
        let (addon, rest) = key.split_once('/')?;
        let label = rest.strip_prefix(TRACK_TABLE)?.strip_prefix('/')?;
        Some(Self {
            addon: addon.to_owned(),
            code: label.split('#').next().unwrap_or(label).to_owned(),
        })
    }
}

/// The added tracks by their ids on this PC.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackOwners {
    /// The track that has the id now, whether or not its addon is on.
    pub now: BTreeMap<i64, TrackKey>,
    /// The track that had the id before it moved to another one.
    pub before: BTreeMap<i64, TrackKey>,
}

/// The tracks the store in `data` keeps ids for as `profile`'s builds see them: the install's ids with the
/// profile's own in their place.
pub fn track_owners(data: &Path, profile: &str) -> TrackOwners {
    let file: File = match crate::load_json(&path(data)) {
        Ok(Loaded::Found(f)) => f,
        _ => File::default(),
    };
    let own = file.profiles.get(profile);
    let mut rows: BTreeMap<&str, i64> = file.rows.iter().map(|(k, e)| (k.as_str(), e.id)).collect();
    let mut out = TrackOwners::default();
    let mut aliases: Vec<(&String, &BTreeSet<i64>)> = file.aliases.iter().collect();
    if let Some(own) = own {
        let taken: BTreeSet<i64> = own
            .rows
            .iter()
            .filter(|(k, _)| super::table_of(k) == TRACK_TABLE)
            .map(|(_, e)| e.id)
            .collect();
        rows.retain(|k, id| super::table_of(k) != TRACK_TABLE || !taken.contains(id));
        rows.extend(own.rows.iter().map(|(k, e)| (k.as_str(), e.id)));
        aliases.extend(own.aliases.iter());
    }
    for (key, id) in rows {
        if let Some(track) = TrackKey::of(key) {
            out.now.insert(id, track);
        }
    }
    for (key, ids) in aliases {
        if let Some(track) = TrackKey::of(key) {
            for id in ids.iter().filter(|id| !out.now.contains_key(id)) {
                out.before.insert(*id, track.clone());
            }
        }
    }
    out
}
