//! The id each installed track of its own takes in this install, kept in
//! `games/f1_manager_24/track-ids-given.json` by `<addon>/<record key>`. Careers keep their races by the id, so a key in the store keeps its id for good, whether
//! its addon is on, off or uninstalled. A room's guest is lent the host's ids, which are never written to the store.
//! The ids imported track packs were given are another list, `track-ids.json` ([`track_pack::Ledger`]), which this only
//! reads.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::careers::{self, TRACK_IDS};
use super::{LAST_ID, MAX_ID, Slot};
use crate::games::f1_manager_24::build::addons::{GAME_DIR, OnAddon};
use crate::games::f1_manager_24::build::records::{self, Picks, Record, Resolved, Schemas};
use crate::games::f1_manager_24::build::{self, schema};
use crate::games::f1_manager_24::track_pack;
use crate::{Loaded, Result, io_err};

pub const FILE: &str = "track-ids-given.json";
/// The host's ids while this install is a room's guest.
pub const LENT_FILE: &str = "track-ids-lent.json";
/// `off` gives a track only the id it declares: of two that declare one, the second is left out.
pub const ENV: &str = "SWOFTY_F1M_TRACK_IDS";
const LOCK: &str = "track-ids-given.lock";
const VERSION: u32 = 1;
/// The first id given to a track that can't have the one it declares.
const FIRST_GIVEN: u32 = 45;

fn off() -> bool {
    std::env::var(ENV).as_deref() == Ok("off")
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    tracks: BTreeMap<String, u32>,
}

/// An installed track record that takes an id of its own.
struct Wanted {
    key: String,
    addon: String,
    declared: Option<u32>,
}

/// The ids one build gives.
#[derive(Debug, Default, Clone)]
pub struct Given {
    ids: BTreeMap<String, u32>,
    /// The records no id is left for.
    full: BTreeSet<String>,
    /// Only declared ids are given ([`ENV`]).
    declared_only: bool,
    pub warnings: Vec<String>,
}

impl Given {
    /// What of this a build's inputs hash takes.
    pub fn stamp(&self) -> String {
        format!("{:?} {:?}", self.ids, self.full)
    }

    /// Puts the given ids in the `track` records, and leaves out those with none.
    pub fn apply(&self, resolved: &mut Resolved) {
        let Some(list) = resolved.records.get_mut("track") else {
            return;
        };
        let warnings = &mut resolved.warnings;
        list.retain_mut(|r| {
            if !own(r) {
                return true;
            }
            if let Some(&id) = self.ids.get(&r.id) {
                put(r, Some(id));
                return true;
            }
            if self.full.contains(&r.id) {
                let why = match self.declared_only {
                    true => "it declares no track id, or another track has it",
                    false => "the game has no track id left for it; remove a track addon",
                };
                warnings.push(format!(
                    "{}: {}: track {} is left out: {why}",
                    r.addon, r.file, r.key
                ));
                return false;
            }
            true
        });
    }
}

/// The ids as they are kept, for readers outside a build. It never changes the store.
#[derive(Debug, Default, Clone)]
pub struct Known {
    pub(crate) store: BTreeMap<String, u32>,
    lent: BTreeMap<String, u32>,
}

impl Known {
    pub fn read(root: &Path) -> Self {
        Self::at(&root.join(GAME_DIR))
    }

    /// The ids kept in the game's data folder `dir`.
    pub(crate) fn at(dir: &Path) -> Self {
        if off() || !crate::games::f1_manager_24::native::api_on() {
            return Self::default();
        }
        Self {
            store: crate::read_json::<File>(&dir.join(FILE))
                .map(|f| f.tracks)
                .unwrap_or_default(),
            lent: crate::read_json(&dir.join(LENT_FILE)).unwrap_or_default(),
        }
    }

    /// The id of the record `key` of `addon`: the lent one, else the kept one, else the one it declares while no
    /// other track has it.
    fn id_of(&self, key: &str, addon: &str, declared: Option<u32>) -> Option<u32> {
        if let Some(&id) = self.lent.get(key) {
            return Some(id);
        }
        let lent = |id: u32| self.lent.values().any(|&l| l == id);
        if let Some(&id) = self.store.get(key) {
            return (!lent(id)).then_some(id);
        }
        declared.filter(|&d| !lent(d) && !self.store.iter().any(|(k, &v)| v == d && addon_of(k) != addon))
    }

    /// Puts each `track` record's id in it, and takes out an id another track has.
    pub fn apply(&self, resolved: &mut Resolved) {
        for r in resolved.records.get_mut("track").into_iter().flatten() {
            if own(r) {
                let id = self.id_of(&r.id, &r.addon, declared(r));
                put(r, id);
            }
        }
    }
}

fn own(r: &Record) -> bool {
    r.data.get("slot").and_then(Value::as_str) == Some("new")
}

fn declared(r: &Record) -> Option<u32> {
    let id = r.data.get("id")?.as_u64()?;
    u32::try_from(id).ok()
}

fn put(r: &mut Record, id: Option<u32>) {
    if let Some(data) = r.data.as_object_mut() {
        match id {
            Some(id) => data.insert("id".into(), json!(id)),
            None => data.remove("id"),
        };
    }
}

fn addon_of(key: &str) -> &str {
    key.split_once('/').map_or(key, |k| k.0)
}

/// The published addon the id `id` is kept for.
fn reserved(id: u32) -> Option<&'static str> {
    TRACK_IDS.iter().find(|t| t.0 == id).map(|t| t.1)
}

/// Whether another track has the id `id`. A key of `addon` that no installed record has any more doesn't count, so
/// an update that renames a record keeps its id.
fn taken(kept: &BTreeMap<String, u32>, live: &BTreeSet<&str>, id: u32, addon: &str) -> bool {
    kept.iter()
        .any(|(k, &v)| v == id && (live.contains(k.as_str()) || addon_of(k) != addon))
}

/// Gives each track of `wanted` with no id in `kept` one, in the order they come: those that can have the id they
/// declare first. A declared id stands even when a career save uses it, so installing a track again repairs its
/// careers. `held`, every id a save or an import uses, only keeps the launcher from picking one. With `seeding` (no store yet) a
/// declared id stands whoever it is reserved for, so installed tracks keep the ids they had. Gives the keys no id is
/// left for.
fn assign(
    kept: &mut BTreeMap<String, u32>,
    wanted: &[Wanted],
    held: &BTreeSet<u32>,
    seeding: bool,
) -> BTreeSet<String> {
    let live: BTreeSet<&str> = wanted.iter().map(|w| w.key.as_str()).collect();
    let mut used = BTreeSet::new();
    let new: Vec<&Wanted> = wanted
        .iter()
        .filter(|w| !kept.get(&w.key).is_some_and(|&id| used.insert(id)))
        .collect();
    for w in &new {
        kept.remove(&w.key);
    }
    let mut rest = Vec::new();
    for w in new {
        let addon = w.addon.as_str();
        let fits = w.declared.filter(|&d| {
            Slot::new_id(d).is_some()
                && !taken(kept, &live, d, addon)
                && (seeding || reserved(d).is_none_or(|a| a == addon))
        });
        match fits {
            Some(d) => {
                kept.insert(w.key.clone(), d);
            }
            None => rest.push(w),
        }
    }
    let mut full = BTreeSet::new();
    for w in rest {
        let own = TRACK_IDS.iter().filter(|t| t.1 == w.addon).map(|t| t.0);
        let free = (FIRST_GIVEN..=LAST_ID)
            .chain(MAX_ID + 1..FIRST_GIVEN)
            .filter(|&id| !held.contains(&id) && reserved(id).is_none());
        match own.chain(free).find(|&id| !taken(kept, &live, id, &w.addon)) {
            Some(id) => {
                kept.insert(w.key.clone(), id);
            }
            None => {
                full.insert(w.key.clone());
            }
        }
    }
    full
}

/// The declared ids alone, to the first track of `wanted` that asks for each.
fn declared_only(wanted: &[Wanted]) -> Given {
    let mut out = Given {
        declared_only: true,
        ..Given::default()
    };
    let mut used = BTreeSet::new();
    for w in wanted {
        match w
            .declared
            .filter(|&d| Slot::new_id(d).is_some() && used.insert(d))
        {
            Some(d) => {
                out.ids.insert(w.key.clone(), d);
            }
            None => {
                out.full.insert(w.key.clone());
            }
        }
    }
    out
}

/// Every installed record that takes an id of its own: the ones of the addons on first, the one that had a shared id
/// before (the player's pick, else the higher priority, else the later addon) ahead of the other.
fn wanted(on: &[OnAddon], installed: &[OnAddon], picks: &Picks, schemas: &Schemas) -> Vec<Wanted> {
    let mut found = Vec::new();
    for a in installed
        .iter()
        .filter(|a| !on.iter().any(|o| o.id == a.id))
        .chain(on)
    {
        let place = on.iter().position(|o| o.id == a.id);
        for r in records::collect(std::slice::from_ref(a)).0 {
            let reads = schemas
                .get("track")
                .is_none_or(|s| schema::check(s, &r.data).is_ok());
            if r.registry != "track" || !own(&r) || !reads {
                continue;
            }
            let declared = declared(&r);
            let picked = declared.is_some_and(|d| picks.get(&format!("track/new {d}")) == Some(&a.id));
            let rank = (place.is_some(), picked, r.priority, place, r.order.1);
            found.push((
                rank,
                Wanted {
                    key: r.id,
                    addon: a.id.clone(),
                    declared,
                },
            ));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.key.cmp(&b.1.key)));
    let mut seen = BTreeSet::new();
    found
        .into_iter()
        .map(|f| f.1)
        .filter(|w| seen.insert(w.key.clone()))
        .collect()
}

/// The ids the last build in `root` told the game, which a lost store is made again from.
fn last_built(root: &Path) -> BTreeMap<String, u32> {
    crate::read_json::<build::Built>(&build::build_dir(root).join(build::SAVED_FILE))
        .map(|b| {
            b.added_tracks
                .into_iter()
                .map(|t| (t.key, u32::from(t.id)))
                .collect()
        })
        .unwrap_or_default()
}

fn lock(dir: &Path) -> Result<std::fs::File> {
    std::fs::create_dir_all(dir).map_err(io_err(dir))?;
    let path = dir.join(LOCK);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(io_err(&path))?;
    file.lock().map_err(io_err(&path))?;
    Ok(file)
}

/// The ids for a build in `root` with the addons `on` out of those `installed`, and the career saves in `saves_dir`;
/// new ones are kept. A store that can't be read or written is a warning, never a reason not to play.
pub fn give(
    root: &Path,
    on: &[OnAddon],
    installed: &[OnAddon],
    picks: &Picks,
    schemas: &Schemas,
    saves_dir: Option<&Path>,
) -> Given {
    let mut out = Given::default();
    let wanted = wanted(on, installed, picks, schemas);
    if wanted.is_empty() {
        return out;
    }
    if off() {
        return declared_only(&wanted);
    }
    let dir = root.join(GAME_DIR);
    let _held_lock = lock(&dir)
        .map_err(|e| out.warnings.push(format!("track ids: {e}")))
        .ok();
    let path: PathBuf = dir.join(FILE);
    let mut writable = true;
    let found = match crate::load_json::<File>(&path) {
        Ok(Loaded::Found(f)) => {
            writable = f.version <= VERSION;
            Some(f.tracks)
        }
        Ok(Loaded::Missing) => None,
        Ok(Loaded::Damaged(to)) => {
            out.warnings.push(format!(
                "track ids: {FILE} was damaged and was moved to {}; it is made again",
                to.display()
            ));
            None
        }
        Err(e) => {
            writable = false;
            out.warnings.push(format!(
                "track ids: {FILE} can't be read ({e}); it is left as it is"
            ));
            None
        }
    };
    let mut kept = match &found {
        Some(tracks) => tracks.clone(),
        None => last_built(root),
    };
    let seeding = found.is_none();
    let new = wanted.iter().any(|w| !kept.contains_key(&w.key));
    let mut held = BTreeSet::new();
    if new {
        held.extend(track_pack::Ledger::load(&dir).tracks.into_values());
        let saves = saves_dir.map(|s| careers::held(root, s)).unwrap_or_default();
        held.extend(saves.ids);
        if saves.unread != Some(0) {
            held.extend(kept.values());
            held.extend(last_built(root).into_values());
            held.extend(wanted.iter().filter_map(|w| w.declared));
            let which = match saves.unread {
                Some(n) => format!("{n} career save(s) can't be read"),
                None => "the saves folder can't be read".to_owned(),
            };
            out.warnings.push(format!(
                "track ids: {which}, so the ids their races use are unknown; a new track gets no id an installed or \
                 imported track has had"
            ));
        }
    }
    out.full = assign(&mut kept, &wanted, &held, seeding);
    if writable && found.as_ref() != Some(&kept) {
        let file = File {
            version: VERSION,
            tracks: kept.clone(),
        };
        if let Err(e) = crate::write_json_shared(&path, &file) {
            out.warnings.push(format!("track ids: {e}"));
        }
    }
    let lent: BTreeMap<String, u32> = crate::read_json(&dir.join(LENT_FILE)).unwrap_or_default();
    if !lent.is_empty() {
        overlay(&mut kept, &lent, &wanted);
    }
    out.ids = wanted
        .iter()
        .filter_map(|w| Some((w.key.clone(), *kept.get(&w.key)?)))
        .collect();
    out.full.retain(|k| !out.ids.contains_key(k));
    out
}

/// Puts the `lent` ids over `ids`, and moves every other track off them.
fn overlay(ids: &mut BTreeMap<String, u32>, lent: &BTreeMap<String, u32>, wanted: &[Wanted]) {
    let theirs: BTreeSet<u32> = lent.values().copied().collect();
    ids.retain(|k, id| !lent.contains_key(k) && !theirs.contains(id));
    ids.extend(lent.iter().map(|(k, &id)| (k.clone(), id)));
    assign(ids, wanted, &theirs, false);
}

/// Gives every installed track in `root` its id now, as the next build would, so a room hears the host's before Play.
pub fn settle(root: &Path) {
    use crate::games::f1_manager_24::build::addons::{Folder, Source};
    Folder::new(root).track_ids(&build::Std::find().schemas);
}

/// Has the next builds in `root` use the room host's ids `map`, by `<addon>/<record key>`, until [`take_back`].
pub fn lend(root: &Path, map: &BTreeMap<String, u8>) -> Result<()> {
    let dir = root.join(GAME_DIR);
    let _held_lock = lock(&dir)?;
    crate::write_json_shared(&dir.join(LENT_FILE), map)
}

/// Goes back to this install's own ids.
pub fn take_back(root: &Path) -> Result<()> {
    let path = root.join(GAME_DIR).join(LENT_FILE);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io_err(&path)(e)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
