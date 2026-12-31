//! Getting a My Team career its car and team back. Only entries the save lacks are added, one that is there is
//! never changed, and nothing is written when a number holds another car or team. The whole save is kept as a
//! version first.

use std::cell::OnceCell;
use std::path::Path;

use super::bag::{self, Bag, List, Value};
use super::plain::rewrite::STALE_AFTER;
use super::plain::{Event, Manifest, Plain, inject, mode_of, small_of, text_of};
use super::team_check::{
    ENTRANTS, Entrants, MY_TEAM, Needs, SaveParts, cached, careers_of, entrants_of, generation_bag,
    restored_careers, save_parts, version_parts,
};
use super::vault::restore::Running;
use super::vault::{Location, Meta, Reason, Taken, Vault};
use crate::game_folder::baseline::sha256_file;
use crate::{Error, Result, io_err};

/// Set to `1` to add a career's car and team to the save. Off until it is proven in the game.
pub const SWITCH: &str = "SWOFTY_CARRY_TEAM";

/// The tables of the entrants a career names entries of, with the fields that tell one entry from another.
const CARS: (&str, &[&str]) = ("vehicles", &["file_name", "display_name"]);
const TEAMS: (&str, &[&str]) = ("teams", &["display_name"]);

pub fn enabled() -> bool {
    std::env::var(SWITCH).is_ok_and(|v| v == "1")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A number the career needs holds another car or team.
    Taken,
    /// Neither side has an entry the career needs.
    Missing,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Generation(u64),
    Version(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
    /// The missing car and team are added to the save from `from`, taken at `at`.
    Repair { from: State, at: i64 },
    /// The whole version `version`, taken at `at`, goes into a new profile.
    Profile { version: String, at: i64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Broken {
    pub guid: u64,
    pub name: String,
    /// `None` when the launcher has no way of its own to bring it back from the copy that holds it.
    pub fix: Option<Fix>,
}

fn child<'a>(bag: &'a mut Bag, key: &str) -> Option<&'a mut Value> {
    bag.entries
        .iter_mut()
        .find(|e| e.key.0 == key.as_bytes())
        .map(|e| &mut e.value)
}

fn table<'a>(root: &'a mut Bag, name: &str) -> Option<&'a mut List> {
    let Value::Bag(data) = child(root, "data")? else {
        return None;
    };
    let Value::Bag(table) = child(data, name)? else {
        return None;
    };
    match child(table, "list")? {
        Value::List(list) => Some(list),
        _ => None,
    }
}

fn entry(list: &List, id: u32) -> Option<&Bag> {
    list.items.iter().find_map(|v| match v {
        Value::Bag(b) if small_of(b, "stat_id") == Some(id) => Some(b),
        _ => None,
    })
}

fn same(a: &Bag, b: &Bag, fields: &[&str]) -> bool {
    fields.iter().all(|f| text_of(a, f) == text_of(b, f))
}

/// `current` with the entries `careers` need that it lacks, taken from `source`. `None` when it lacks none.
pub(super) fn merge(
    current: &Bag,
    source: &Bag,
    careers: &[Needs],
) -> std::result::Result<Option<Bag>, Refusal> {
    let (mut out, mut source) = (current.clone(), source.clone());
    let mut added = false;
    for ((name, fields), ids) in [
        (CARS, careers.iter().filter_map(|c| c.car).collect::<Vec<_>>()),
        (TEAMS, careers.iter().filter_map(|c| c.team).collect()),
    ] {
        if ids.is_empty() {
            continue;
        }
        let from = table(&mut source, name).ok_or(Refusal::Unreadable)?;
        let to = table(&mut out, name).ok_or(Refusal::Unreadable)?;
        for id in ids {
            match (entry(to, id).cloned(), entry(from, id)) {
                (Some(there), Some(theirs)) if !same(&there, theirs, fields) => return Err(Refusal::Taken),
                (Some(_), _) => {}
                (None, Some(theirs)) => {
                    let theirs = theirs.clone();
                    to.items.push(Value::Bag(theirs));
                    added = true;
                }
                (None, None) => return Err(Refusal::Missing),
            }
        }
    }
    Ok(added.then_some(out))
}

/// The bytes of `merged`, only when they read back as `current` with entries added at the ends of the two tables
/// and nothing else changed.
pub(super) fn read_back(current: &Bag, merged: &Bag) -> Option<Vec<u8>> {
    let bytes = bag::encode(merged).ok()?;
    let mut back = bag::decode(&bytes).ok()?;
    if back != *merged {
        return None;
    }
    let mut before = current.clone();
    for (name, _) in [CARS, TEAMS] {
        let had = table(&mut before, name).map(|l| l.items.len());
        if let (Some(had), Some(now)) = (had, table(&mut back, name)) {
            now.items.truncate(had);
        }
    }
    (back == *current).then_some(bytes)
}

fn refused(why: Refusal) -> Error {
    Error::Other(
        match why {
            Refusal::Taken => "another career has taken the number of the car or team",
            Refusal::Missing => "no copy holds the car and team",
            Refusal::Unreadable => "the save could not be read",
        }
        .to_owned(),
    )
}

/// The change [`carry`] would write: the newest generation, its entrants container and the bytes to put in
/// place of it. `None` when the save lacks nothing.
struct Change {
    newest: Manifest,
    container: String,
    bytes: Vec<u8>,
    location: Location,
}

fn change(data: &Path, vault_source: &str, careers: &[Needs], source: &Bag) -> Result<Option<Change>> {
    let plain = Plain::of_source(data, vault_source);
    if plain
        .pending()
        .iter()
        .chain(&plain.applying())
        .any(|r| r.container.starts_with(ENTRANTS))
    {
        return Err(Error::Other(
            "a change to the cars and teams already waits for Play; press Play once, then try again"
                .to_owned(),
        ));
    }
    // The launcher's own rewrites are not what the game holds until the game saves again.
    let newest = plain
        .generations()
        .into_iter()
        .find(|m| m.event != Event::Other)
        .ok_or_else(|| refused(Refusal::Unreadable))?;
    let container = newest
        .containers
        .iter()
        .find(|c| c.name.starts_with(ENTRANTS))
        .ok_or_else(|| refused(Refusal::Unreadable))?;
    let current = generation_bag(&plain, newest.generation, |n| n == container.name)
        .ok_or_else(|| refused(Refusal::Unreadable))?;
    let location = Location::of_source(data, vault_source).ok_or_else(|| refused(Refusal::Unreadable))?;
    let written = std::fs::metadata(location.data_file())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64);
    if written.is_none_or(|w| w > newest.written_at + STALE_AFTER) {
        return Err(Error::Other(
            "the save changed after the launcher last copied it; press Play once, then try again".to_owned(),
        ));
    }
    let Some(merged) = merge(&current, source, careers).map_err(refused)? else {
        return Ok(None);
    };
    let bytes = read_back(&current, &merged)
        .ok_or_else(|| Error::Other("the changed cars and teams did not read back as expected".to_owned()))?;
    let container = container.name.clone();
    Ok(Some(Change {
        newest,
        container,
        bytes,
        location,
    }))
}

/// Readies what `careers` need from `source` for the save the next Play of `vault_source` loads, and gives the
/// request that brings it in, which the caller writes. `None` when the save lacks nothing. The caller holds the
/// session lock. Nothing is written unless all of it checks out.
pub(super) fn carry(
    data: &Path,
    vault_source: &str,
    careers: &[Needs],
    source: &Bag,
    now: i64,
) -> Result<Option<inject::Request>> {
    let Some(change) = change(data, vault_source, careers, source)? else {
        return Ok(None);
    };
    let meta = Meta {
        pin: Some("before-restore".to_owned()),
        ..Meta::new(Reason::BeforeRestore)
    };
    if matches!(
        Vault::open(data, vault_source)?.snapshot(&change.location, meta, now)?,
        Taken::NoSave
    ) {
        return Err(Error::Other("there is no save to keep a version of".to_owned()));
    }
    Plain::of_source(data, vault_source)
        .replace_container(&change.newest, &change.container, change.bytes, now)
        .map(Some)
}

fn locked(data: &Path) -> Result<crate::game_folder::recovery::SessionLock> {
    crate::game_folder::recovery::SessionLock::try_acquire(data)?
        .filter(|_| !Running::now().game)
        .ok_or_else(|| {
            Error::Other("F1 25 is running; close the game, wait a moment, then try again".to_owned())
        })
}

fn generation_source(plain: &Plain, generation: u64) -> Option<Bag> {
    generation_bag(plain, generation, |n| n.starts_with(ENTRANTS))
}

fn state_source(data: &Path, source: &str, state: &State) -> Option<Bag> {
    match state {
        State::Generation(n) => generation_source(&Plain::of_source(data, source), *n),
        State::Version(id) => {
            let vault = Vault::open(data, source).ok()?;
            let version = vault.list().ok()?.into_iter().find(|v| v.id == *id)?;
            let file = version
                .files
                .iter()
                .find(|f| f.name == super::vault::locate::DATA_KEY)?;
            let file = std::fs::read(vault.blob(&file.sha256)).ok()?;
            let data = super::codec::decode_data(&file).ok()?;
            let root = bag::decode(&data.stream).ok()?;
            super::remap::save_containers(&root)
                .find(|(name, _)| name.starts_with(ENTRANTS))
                .map(|(_, bag)| bag.clone())
        }
    }
}

/// Whether restoring `modes` of `source` from `generation` can bring the car and team along.
pub fn can_carry(data: &Path, source: &str, generation: u64, modes: &[String]) -> bool {
    let plain = Plain::of_source(data, source);
    let Some(careers) = restored_careers(&plain, generation, modes) else {
        return false;
    };
    generation_source(&plain, generation)
        .is_some_and(|copy| matches!(change(data, source, &careers, &copy), Ok(Some(_))))
}

/// Restores `modes` of `source` from `generation` at the next Play, with the cars and teams their careers need.
pub fn restore_with_team(
    data: &Path,
    source: &str,
    generation: u64,
    modes: &[String],
    now: i64,
) -> Result<()> {
    let _lock = locked(data)?;
    let plain = Plain::of_source(data, source);
    let careers = restored_careers(&plain, generation, modes).ok_or_else(|| refused(Refusal::Unreadable))?;
    let copy = generation_source(&plain, generation).ok_or_else(|| refused(Refusal::Unreadable))?;
    let manifest = plain
        .manifest(generation)
        .ok_or_else(|| refused(Refusal::Unreadable))?;
    if modes
        .iter()
        .any(|m| manifest.halves(&mode_of(m)).next().is_none())
    {
        return Err(refused(Refusal::Unreadable));
    }
    let mut requests: Vec<inject::Request> = carry(data, source, &careers, &copy, now)?.into_iter().collect();
    plain.pin(generation, "restore")?;
    for mode in modes {
        for half in manifest.halves(&mode_of(mode)) {
            requests.push(inject::Request {
                id: format!("r{now}-{}", half.name),
                generation,
                container: half.name.clone(),
                replace: true,
                remove: false,
                base_sha256: None,
            });
        }
    }
    inject::add(&plain.root, requests)
}

/// Adds the car and team of the career `guid` to the save of `source`, as `from` holds them.
pub fn repair(data: &Path, source: &str, guid: u64, from: &State, now: i64) -> Result<()> {
    let _lock = locked(data)?;
    let careers: Vec<Needs> = Location::of_source(data, source)
        .and_then(|l| save_parts(&l.data_file()))
        .and_then(|p| p.careers)
        .ok_or_else(|| refused(Refusal::Unreadable))?
        .into_iter()
        .filter(|c| c.guid == Some(guid))
        .collect();
    let bag = state_source(data, source, from).ok_or_else(|| refused(Refusal::Unreadable))?;
    let request = carry(data, source, &careers, &bag, now)?
        .ok_or_else(|| Error::Other("the save already has the car and team".to_owned()))?;
    inject::add(&Plain::of_source(data, source).root, vec![request])
}

/// The launcher profile a launcher save's source names, and whether it is the EA layout's.
pub fn profile_of(source: &str) -> Option<(&str, bool)> {
    match source.strip_prefix("launcher-ea.") {
        Some(profile) => Some((profile, true)),
        None => source.strip_prefix("launcher-").map(|profile| (profile, false)),
    }
}

/// The name of the profile [`recover_into_profile`] would make from the profile `from`.
pub fn recovered_name(data: &Path, from: &str) -> String {
    let taken = crate::store::Store::new(data.to_path_buf())
        .profile_names()
        .unwrap_or_default();
    let saves = crate::saves::launcher::root(data);
    let free =
        |name: &String| !taken.iter().any(|t| t.eq_ignore_ascii_case(name)) && !saves.join(name).exists();
    let first = format!("{from}-recovered");
    match free(&first) {
        true => first,
        false => (2..)
            .map(|n| format!("{from}-recovered-{n}"))
            .find(free)
            .unwrap_or(first),
    }
}

/// Makes a profile with the add-ons of `source`'s and puts the whole version `id` into its save. The profile of
/// `source` and its save are not touched. The new profile's name.
pub fn recover_into_profile(data: &Path, source: &str, id: &str, now: i64) -> Result<String> {
    if Running::now().game {
        return Err(Error::Other(
            "F1 25 is running; close the game, wait a moment, then try again".to_owned(),
        ));
    }
    recover_with(data, source, id, now, &|from, to| std::fs::copy(from, to))
}

/// [`recover_into_profile`] with the copying of a file as `copy`. The save is written beside the launcher
/// saves and moved into place whole, and the profile is made last, so a stop at any point leaves no profile
/// with part of a save.
pub(super) fn recover_with(
    data: &Path,
    source: &str,
    id: &str,
    now: i64,
    copy: &dyn Fn(&Path, &Path) -> std::io::Result<u64>,
) -> Result<String> {
    let (from, _) = profile_of(source)
        .filter(|(_, ea)| !ea)
        .ok_or_else(|| Error::Other("only a launcher save can be recovered into a new profile".to_owned()))?;
    let vault = Vault::open(data, source)?;
    let version = vault.find(id)?;
    let files: Vec<_> = version
        .files
        .iter()
        .filter(|f| !super::vault::locate::leftover(&f.name))
        .collect();
    if files.is_empty() {
        return Err(Error::Other("that version holds no save".to_owned()));
    }
    let name = recovered_name(data, from);
    let saves = crate::saves::launcher::root(data);
    let beside = saves.join(format!(".{name}.partial"));
    std::fs::remove_dir_all(&beside).ok();
    let at = Location {
        dir: beside.join(crate::saves::launcher::REMOTE),
        ..crate::saves::launcher::location(data, &name)
    };
    let home = saves.join(&name);
    let put = (|| {
        std::fs::create_dir_all(&at.dir).map_err(io_err(&at.dir))?;
        for file in files {
            let to = at
                .path_of(&file.name)
                .ok_or_else(|| Error::Other(format!("that version names an odd file, {}", file.name)))?;
            copy(&vault.blob(&file.sha256), &to).map_err(io_err(&to))?;
            if sha256_file(&to)? != file.sha256 {
                return Err(Error::Other(format!("{} did not copy cleanly", file.file)));
            }
            let modified = std::time::UNIX_EPOCH + std::time::Duration::from_secs(now.max(0) as u64);
            std::fs::OpenOptions::new()
                .write(true)
                .open(&to)
                .and_then(|f| f.set_modified(modified).and_then(|()| f.sync_all()))
                .map_err(io_err(&to))?;
        }
        std::fs::rename(&beside, &home).map_err(io_err(&home))?;
        let store = crate::store::Store::new(data.to_path_buf());
        // A profile that was never written is only listed while no other is: written first, it stays.
        if !store.profiles_dir().join(format!("{from}.json")).is_file() {
            store.save_profile(&store.profile(from)?)?;
        }
        // A profile is saved before its add-ons' storage is copied, so a failure there leaves one to delete.
        store.create_profile(&name, Some(from)).inspect_err(|_| {
            std::fs::remove_dir_all(&home).ok();
            store.delete_new_profile(&name).ok();
        })
    })();
    if let Err(e) = put {
        std::fs::remove_dir_all(&beside).ok();
        return Err(e);
    }
    if let Some(index) = vault.index_of(&version) {
        crate::stdlib::careers::replace_profile(data, &name, &index).ok();
    }
    Ok(name)
}

fn generation_parts(plain: &Plain, generation: u64) -> Option<SaveParts> {
    let manifest = plain.generation_dir(generation).join("manifest.json");
    cached(&manifest, || read_generation_parts(plain, generation))
}

fn read_generation_parts(plain: &Plain, generation: u64) -> Option<SaveParts> {
    let manifest = plain.manifest(generation)?;
    let mut careers = Vec::new();
    for c in manifest
        .containers
        .iter()
        .filter(|c| c.name.ends_with(super::plain::SLOT_SUFFIX) && c.mode().starts_with(MY_TEAM))
    {
        careers.extend(generation_bag(plain, generation, |n| n == c.name).and_then(|b| careers_of(&b))?);
    }
    Some(SaveParts {
        careers: Some(careers),
        entrants: generation_source(plain, generation).map(|b| entrants_of(&b)),
    })
}

/// Whether `now` has another car or team than `then` under a number of `career`.
fn taken(career: &Needs, then: &Entrants, now: &Entrants) -> bool {
    let car = career.car.is_some_and(|id| {
        now.cars
            .get(&id)
            .is_some_and(|car| then.cars.get(&id).is_some_and(|was| was != car))
    });
    let team = career.team.is_some_and(|id| {
        now.teams
            .get(&id)
            .is_some_and(|team| then.teams.get(&id).is_some_and(|was| was != team))
    });
    car || team
}

/// The My Team careers of `source`'s save that lost their car or team, and how each can come back. `carry` is
/// whether the save itself may be repaired.
pub fn broken(data: &Path, source: &str, carry: bool) -> Vec<Broken> {
    let Some(SaveParts {
        careers: Some(careers),
        entrants: Some(entrants),
    }) = Location::of_source(data, source).and_then(|l| save_parts(&l.data_file()))
    else {
        return Vec::new();
    };
    let plain = Plain::of_source(data, source);
    let vault = Vault::open(data, source).ok();
    let mut generations = None;
    let mut versions = None;
    let mut out = Vec::new();
    for career in &careers {
        let Some(guid) = career.guid else {
            continue;
        };
        let car_gone = career.car.is_some_and(|id| !entrants.cars.contains_key(&id));
        let team_gone = career.team.is_some_and(|id| !entrants.teams.contains_key(&id));
        // Only an entry that is gone says so for sure: one that differs may only be renamed.
        if !car_gone && !team_gone {
            continue;
        }
        let holds = |parts: &SaveParts| parts.holds(career);
        let generations = generations.get_or_insert_with(|| {
            plain
                .generations()
                .into_iter()
                .map(|m| (m.generation, m.written_at, OnceCell::new()))
                .collect::<Vec<_>>()
        });
        let versions = versions.get_or_insert_with(|| {
            let list = vault.as_ref().and_then(|v| v.list().ok()).unwrap_or_default();
            list.into_iter().map(|s| (s, OnceCell::new())).collect::<Vec<_>>()
        });
        let generation = generations.iter().find_map(|(n, at, read)| {
            let parts = read.get_or_init(|| generation_parts(&plain, *n)).as_ref()?;
            holds(parts).then_some((*n, *at, parts))
        });
        let version = versions.iter().find_map(|(s, read)| {
            let parts = read.get_or_init(|| version_parts(vault.as_ref()?, s)).as_ref()?;
            holds(parts).then_some((s.id.clone(), s.at, parts))
        });
        let found = generation
            .map(|(n, at, p)| (State::Generation(n), at, p))
            .or_else(|| {
                version
                    .as_ref()
                    .map(|(id, at, p)| (State::Version(id.clone()), *at, *p))
            });
        // A car or team no copy ever held says nothing about the career.
        if found.is_none() {
            continue;
        }
        let repair = found.filter(|(_, _, p)| {
            carry
                && p.entrants
                    .as_ref()
                    .is_some_and(|then| !taken(career, then, &entrants))
        });
        let fix = match repair {
            Some((from, at, _)) => Some(Fix::Repair { from, at }),
            // Not for the EA layout: a restore there notes its careers under Vanilla.
            None => version
                .filter(|_| profile_of(source).is_some_and(|(_, ea)| !ea))
                .map(|(version, at, _)| Fix::Profile { version, at }),
        };
        out.push(Broken {
            guid,
            name: career.name.clone(),
            fix,
        });
    }
    out
}
