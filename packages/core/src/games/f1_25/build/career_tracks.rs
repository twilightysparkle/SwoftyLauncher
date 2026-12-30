//! Which rounds to come of a save's careers race a track that won't be in the game at a start.
//!
//! A round keeps its track's stat id, and the core's weekend track guard gives a round whose id has no track another
//! one, which the career then keeps. `row-ids.json` says which addon's track has or had an id on this PC.

use std::collections::{BTreeMap, BTreeSet};

use super::tracks::{FittedTracks, fit_tracks, track_ops};
use super::{AsBuilt, originals, start};
use crate::addons::settings::OnAddons;
use crate::install::Game;
use crate::manifest::AddonManifest;
use crate::profile::resolver::{Discover, resolve_with};
use crate::row_ids::{TrackKey, TrackOwners};
use crate::stdlib::careers::calendar::named_codes;
use crate::stdlib::careers::{ListSave, MissingRound, Why};
use crate::stdlib::deps::Std;
use crate::store::Store;
use crate::{Error, Result};

/// What [`career_tracks`] found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CareerTracks {
    pub missing: Vec<MissingRound>,
    /// The ids of rounds to come whose tracks may be in the game, which only a build or the game itself can tell.
    pub unsure: BTreeSet<i64>,
}

/// The tracks a start of one profile has.
struct Present<'a> {
    /// The game's own, by id and code.
    stock: BTreeMap<i64, String>,
    fitted: FittedTracks,
    order: Vec<String>,
    addons: &'a BTreeMap<String, AddonManifest>,
    owners: TrackOwners,
    /// The ids in the profile's last build, whatever added them.
    last: BTreeSet<i64>,
}

enum Found {
    Here,
    Unsure,
    Missing(Option<String>, Why),
}

impl Present<'_> {
    fn has_code(&self, code: &str) -> bool {
        self.stock.values().any(|c| c == code)
            || self
                .fitted
                .tracks
                .iter()
                .any(|(_, pkg, _)| pkg.track_code == code)
    }

    fn name(&self, key: &TrackKey) -> String {
        match self.addons.get(&key.addon) {
            Some(m) => m.name.clone(),
            None => key.code.clone(),
        }
    }

    /// The name of the addon that adds `code`, when exactly one that is on does.
    fn other_copy(&self, code: &str) -> Option<String> {
        let mut adding: BTreeSet<&str> = self
            .fitted
            .tracks
            .iter()
            .filter(|(_, pkg, _)| pkg.track_code == code)
            .map(|(_, _, origin)| origin.addon.as_str())
            .collect();
        let addon = adding.pop_first()?;
        let name = &self.addons.get(addon)?.name;
        adding.is_empty().then(|| name.clone())
    }

    fn gone(&self, key: &TrackKey) -> Found {
        let why = self
            .other_copy(&key.code)
            .map_or(Why::NotInstalled, Why::OtherCopy);
        Found::Missing(Some(self.name(key)), why)
    }

    fn find(&self, id: i64, weekend: &str) -> Found {
        let codes = named_codes(weekend);
        if self.stock.contains_key(&id) || codes.iter().any(|c| self.has_code(c)) {
            return Found::Here;
        }
        let Some(key) = self.owners.now.get(&id) else {
            if !self.fitted.recorded.is_empty() || self.last.contains(&id) {
                return Found::Unsure;
            }
            return match self.owners.before.get(&id) {
                Some(key) if self.addons.contains_key(&key.addon) => {
                    Found::Missing(Some(self.name(key)), Why::Moved)
                }
                Some(key) => self.gone(key),
                None => Found::Missing(codes.last().map(|c| (*c).to_owned()), Why::Unknown),
            };
        };
        if !self.addons.contains_key(&key.addon) {
            return self.gone(key);
        }
        let why = if !self.order.contains(&key.addon) {
            Why::Off
        } else if self
            .fitted
            .tracks
            .iter()
            .any(|(_, pkg, origin)| origin.addon == key.addon && pkg.track_code == key.code)
        {
            return Found::Here;
        } else if self.fitted.dropped.iter().any(|(code, _)| *code == key.code) {
            Why::NoRoom
        } else if self
            .fitted
            .left_out
            .iter()
            .any(|(origin, _)| origin.addon == key.addon)
        {
            Why::NotAdded
        } else {
            return Found::Unsure;
        };
        Found::Missing(Some(self.name(key)), why)
    }
}

/// The rounds to come in `saved` whose tracks a start of `profile` won't have: the game's own tracks and the ones the
/// on addons add, fitted to the game's track lists the way a build fits them. Nothing is read when no round is to
/// come. `std16` is [`crate::stdlib::deps::read_all`] of the installed addons and `in_room` whether the start is a
/// room's, which holds the game's own number of tracks.
pub fn career_tracks(
    store: &Store,
    profile: &str,
    game: &Game,
    std16: &BTreeMap<String, Std>,
    saved: &ListSave,
    in_room: bool,
) -> Result<CareerTracks> {
    let mut out = CareerTracks::default();
    if saved.rounds.iter().all(|c| c.rounds.is_empty()) {
        return Ok(out);
    }
    let stock: BTreeMap<i64, String> = crate::tracks::stock(&store.root, game)?
        .tracks
        .into_iter()
        .map(|t| (i64::from(t.stat_id), t.code))
        .collect();
    let added =
        |c: &crate::stdlib::careers::CareerRounds| c.rounds.iter().any(|r| !stock.contains_key(&r.track));
    if !saved.rounds.iter().any(added) {
        return Ok(out);
    }
    let addons = store.registry()?.manifests();
    let AsBuilt { profile: p, .. } = start::as_built(store, profile, &addons)?;
    let discover = Discover::saved(&store.root);
    let order = resolve_with(&p, &addons, &discover)?.order;
    if let Some(stop) = crate::stdlib::deps::for_order(profile, &order, &addons, std16, &discover).stop_text()
    {
        return Err(Error::Dependencies(stop));
    }
    let mut on = OnAddons::new(order.iter().filter_map(|id| addons.get(id)));
    let shipped = originals::Shipped::new(&store.root, game);
    start::trackless_options(store, &shipped, &p, &order, &addons, &mut on);
    let ops = track_ops(store, &p, &on, &order, &addons, std16)?;
    let present = Present {
        fitted: fit_tracks(store, game, &addons, &order, std16, &p, ops, in_room)?,
        owners: crate::row_ids::track_owners(&store.root, profile),
        last: crate::tracks::for_profile(&store.root, game, profile)
            .map(|t| t.tracks.iter().map(|t| i64::from(t.stat_id)).collect())
            .unwrap_or_default(),
        addons: &addons,
        stock,
        order,
    };
    for career in &saved.rounds {
        for round in &career.rounds {
            match present.find(round.track, &round.weekend) {
                Found::Here => {}
                Found::Unsure => {
                    out.unsure.insert(round.track);
                }
                Found::Missing(track, why) => out.missing.push(MissingRound {
                    mode: career.mode.clone(),
                    key: career.key.clone(),
                    career: career.name.clone(),
                    round: round.number,
                    track,
                    id: round.track,
                    why,
                    current: round.current,
                }),
            }
        }
    }
    Ok(out)
}
