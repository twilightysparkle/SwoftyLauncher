//! Whether My Team careers still find their car and team in the save they end up in. The cars and teams the
//! player made sit in the profile save's one entrants container, shared by every career, while a restore
//! replaces only a mode's two containers: a career can come back naming a car the save no longer holds, or one
//! whose number another career's car has taken since.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use super::bag::{Bag, Value};
use super::plain::{HIDDEN, Plain, SLOT_SUFFIX, bag_at, mode_of, small_of, text_of, unsigned_of};
use super::vault::locate::DATA_KEY;
use super::vault::{Location, Snapshot, Vault};

pub(super) const ENTRANTS: &str = "entrants_system";
pub(super) const MY_TEAM: &str = "my_team_career";
/// A car's or team's number holds its kind above the id; kind 1 is one the player made.
const MADE: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Car {
    pub(super) file: String,
    pub(super) name: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Entrants {
    pub(super) cars: BTreeMap<u32, Car>,
    pub(super) teams: BTreeMap<u32, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Needs {
    /// The guid of the career's save slot, which tells it from every other career.
    pub(super) guid: Option<u64>,
    pub(super) name: String,
    pub(super) car: Option<u32>,
    pub(super) team: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Kept,
    /// The names of the careers that would be without their car or team.
    Lost(Vec<String>),
    Unchecked,
}

fn entries<'a>(root: &'a Bag, table: &str) -> impl Iterator<Item = &'a Bag> + 'a {
    let list = bag_at(root, "data")
        .and_then(|d| bag_at(d, table))
        .and_then(|t| match t.get("list") {
            Some(Value::List(l)) => Some(&l.items),
            _ => None,
        });
    list.into_iter().flatten().filter_map(|v| match v {
        Value::Bag(b) => Some(b),
        _ => None,
    })
}

pub(super) fn entrants_of(bag: &Bag) -> Entrants {
    let text = |b: &Bag, key: &str| text_of(b, key).unwrap_or_default();
    Entrants {
        cars: entries(bag, "vehicles")
            .filter_map(|c| {
                let car = Car {
                    file: text(c, "file_name"),
                    name: text(c, "display_name"),
                };
                Some((small_of(c, "stat_id")?, car))
            })
            .collect(),
        teams: entries(bag, "teams")
            .filter_map(|t| Some((small_of(t, "stat_id")?, text(t, "display_name"))))
            .collect(),
    }
}

/// The careers of a My Team slot container, with the player-made car and team each one names. `None` when
/// the container has no slot list.
pub(super) fn careers_of(component: &Bag) -> Option<Vec<Needs>> {
    let Some(Value::List(slots)) = bag_at(component, "data")?.get("slots") else {
        return None;
    };
    let made = |b: &Bag, key: &str| small_of(b, key).filter(|raw| raw >> 14 == MADE);
    let careers = slots.items.iter().filter_map(|v| {
        let Value::Bag(slot) = v else {
            return None;
        };
        let played = !matches!(slot.get("info_date"), None | Some(Value::U64(0)));
        let hidden = small_of(slot, "type_flag").unwrap_or(0) & HIDDEN != 0;
        (played && !hidden).then(|| Needs {
            guid: unsigned_of(slot, "slot_guid").filter(|g| *g != 0),
            name: text_of(slot, "name").unwrap_or_else(|| "My Team".to_owned()),
            car: made(slot, "info_vehicle"),
            team: made(slot, "info_team"),
        })
    });
    Some(careers.collect())
}

/// The careers that had their car and team with `then` and would not with `now`. A car is lost when `now`
/// holds none under its number or another one; a team only when `then` lists it, as a list that never held it
/// says nothing.
fn lost(careers: &[Needs], then: &Entrants, now: &Entrants) -> Vec<String> {
    careers
        .iter()
        .filter(|c| {
            let car = c.car.is_some_and(|id| match now.cars.get(&id) {
                None => true,
                Some(car) => then.cars.get(&id).is_some_and(|was| was != car),
            });
            let team = c.team.is_some_and(|id| {
                then.teams
                    .get(&id)
                    .is_some_and(|was| now.teams.get(&id) != Some(was))
            });
            car || team
        })
        .map(|c| c.name.clone())
        .collect()
}

fn verdict(lost: Vec<String>) -> Verdict {
    match lost.is_empty() {
        true => Verdict::Kept,
        false => Verdict::Lost(lost),
    }
}

#[derive(Clone)]
pub(super) struct SaveParts {
    pub(super) careers: Option<Vec<Needs>>,
    pub(super) entrants: Option<Entrants>,
}

impl SaveParts {
    /// Whether this save holds `career`: its own slot list has the career, and its entrants have the car and the
    /// team that slot names.
    pub(super) fn holds(&self, career: &Needs) -> bool {
        let Some((careers, entrants)) = self.careers.as_ref().zip(self.entrants.as_ref()) else {
            return false;
        };
        career.guid.is_some()
            && careers.iter().any(|own| {
                own.guid == career.guid
                    && own.car.is_none_or(|id| entrants.cars.contains_key(&id))
                    && own.team.is_none_or(|id| entrants.teams.contains_key(&id))
            })
    }
}

/// What a whole version's save file holds. `None` when it cannot be read.
pub(super) fn version_parts(vault: &Vault, version: &Snapshot) -> Option<SaveParts> {
    let file = version.files.iter().find(|f| f.name == DATA_KEY)?;
    save_parts(&vault.blob(&file.sha256))
}

/// A read of a file, kept while the file's modified time and size stay.
type Read = (SystemTime, u64, SaveParts);

/// What reading the file at `path` with `read` gives, done again only when the file changed.
pub(super) fn cached(path: &Path, read: impl FnOnce() -> Option<SaveParts>) -> Option<SaveParts> {
    static READ: LazyLock<Mutex<HashMap<PathBuf, Read>>> = LazyLock::new(Default::default);
    let meta = std::fs::metadata(path).ok()?;
    let stamp = (meta.modified().ok()?, meta.len());
    let held = |map: &HashMap<PathBuf, Read>| {
        map.get(path)
            .filter(|(at, len, _)| (*at, *len) == stamp)
            .map(|(_, _, parts)| parts.clone())
    };
    if let Some(parts) = READ.lock().ok().and_then(|map| held(&map)) {
        return Some(parts);
    }
    let parts = read()?;
    if let Ok(mut map) = READ.lock() {
        map.insert(path.to_path_buf(), (stamp.0, stamp.1, parts.clone()));
    }
    Some(parts)
}

/// The My Team careers and the entrants of a profile save file. `None` when the file cannot be read.
pub(super) fn save_parts(path: &Path) -> Option<SaveParts> {
    cached(path, || read_save_parts(path))
}

fn read_save_parts(path: &Path) -> Option<SaveParts> {
    let file = std::fs::read(path).ok()?;
    let data = super::codec::decode_data(&file).ok()?;
    let root = super::bag::decode(&data.stream).ok()?;
    let mut careers = Vec::new();
    let mut unread = false;
    let mut entrants = None;
    for (name, bag) in super::remap::save_containers(&root) {
        if name.starts_with(ENTRANTS) {
            entrants = Some(entrants_of(bag));
        } else if name.ends_with(SLOT_SUFFIX) && mode_of(&name).starts_with(MY_TEAM) {
            match careers_of(bag) {
                Some(found) => careers.extend(found),
                None => unread = true,
            }
        }
    }
    Some(SaveParts {
        careers: (!unread).then_some(careers),
        entrants,
    })
}

pub(super) fn generation_bag(plain: &Plain, generation: u64, wanted: impl Fn(&str) -> bool) -> Option<Bag> {
    let manifest = plain.manifest(generation)?;
    let container = manifest.containers.iter().find(|c| wanted(&c.name))?;
    let bytes = std::fs::read(plain.bag_path(generation, container)).ok()?;
    super::bag::decode(&bytes).ok()
}

pub(super) fn generation_entrants(plain: &Plain, generation: u64) -> Option<Entrants> {
    generation_bag(plain, generation, |n| n.starts_with(ENTRANTS)).map(|b| entrants_of(&b))
}

/// The entrants the next Play of `source` loads: those of its save file, else of the newest copy.
fn current_entrants(data: &Path, source: &str) -> Option<Entrants> {
    Location::of_source(data, source)
        .and_then(|l| save_parts(&l.data_file()))
        .and_then(|p| p.entrants)
        .or_else(|| {
            let plain = Plain::of_source(data, source);
            let newest = plain.newest()?.generation;
            generation_entrants(&plain, newest)
        })
}

/// The My Team careers that restoring `modes` from `generation` brings back. `None` when one of those modes
/// cannot be read from the copy.
pub(super) fn restored_careers(plain: &Plain, generation: u64, modes: &[String]) -> Option<Vec<Needs>> {
    let mut careers = Vec::new();
    for mode in modes.iter().filter(|m| m.starts_with(MY_TEAM)) {
        let slots = format!("{mode}{SLOT_SUFFIX}");
        let found = generation_bag(plain, generation, |n| n == slots).and_then(|b| careers_of(&b))?;
        careers.extend(found);
    }
    Some(careers)
}

/// What restoring `modes` of `source` from `generation` would leave of the My Team careers that come back.
pub fn restore_check(data: &Path, source: &str, generation: u64, modes: &[String]) -> Verdict {
    let plain = Plain::of_source(data, source);
    let Some(careers) = restored_careers(&plain, generation, modes) else {
        return Verdict::Unchecked;
    };
    if careers.iter().all(|c| c.car.is_none() && c.team.is_none()) {
        return Verdict::Kept;
    }
    match (
        generation_entrants(&plain, generation),
        current_entrants(data, source),
    ) {
        (Some(then), Some(now)) => verdict(lost(&careers, &then, &now)),
        _ => Verdict::Unchecked,
    }
}

/// The whole version to offer instead of restoring `modes` from `generation`: of those that hold every career
/// that comes back, the one taken closest to `at`, with true; else the closest one of all, with false.
pub fn safer_version(
    data: &Path,
    source: &str,
    generation: u64,
    modes: &[String],
    at: i64,
) -> Option<(String, i64, bool)> {
    let vault = Vault::open(data, source).ok()?;
    let mut versions = vault.list().ok()?;
    versions.sort_by_key(|v| v.at.abs_diff(at));
    let careers = restored_careers(&Plain::of_source(data, source), generation, modes);
    let holding = careers.filter(|c| !c.is_empty()).and_then(|careers| {
        versions
            .iter()
            .find(|v| version_parts(&vault, v).is_some_and(|parts| careers.iter().all(|c| parts.holds(c))))
    });
    match holding {
        Some(v) => Some((v.id.clone(), v.at, true)),
        None => versions.first().map(|v| (v.id.clone(), v.at, false)),
    }
}

/// What the My Team careers of the save at `to` lose when the save at `from` replaces it.
pub fn copy_check(from: &Location, to: &Location) -> Verdict {
    if !super::launcher::has_files(to) {
        return Verdict::Kept;
    }
    let Some(SaveParts {
        careers: Some(careers),
        entrants: then,
    }) = save_parts(&to.data_file())
    else {
        return Verdict::Unchecked;
    };
    if careers.iter().all(|c| c.car.is_none() && c.team.is_none()) {
        return Verdict::Kept;
    }
    match (then, save_parts(&from.data_file()).and_then(|p| p.entrants)) {
        (Some(then), Some(now)) => verdict(lost(&careers, &then, &now)),
        _ => Verdict::Unchecked,
    }
}

#[cfg(test)]
mod tests;
