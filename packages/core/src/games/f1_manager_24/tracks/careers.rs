//! The careers a track addon leaves behind. A career made or edited while a track addon was on keeps races at its
//! track id, and a track id with no level of its own in the game (a free stock slot, or an own id past the stock
//! tracks) can't load that weekend without its addon. Before Play starts the game, the launcher reads the career saves
//! and asks the player about each career that still races at such an id no track addon on takes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use rusqlite::{Connection, OpenFlags};

use super::super::build::addons::{Folder, OnAddon, Source};
use super::super::build::apply::StandIn;
use super::super::build::records::{self, Picks, Schemas};
use super::super::build::{self, Std};
use super::super::career::db::{Cell, Db};
use super::super::career::edit::Edit;
use super::super::career::{Career, rounds, swap};
use super::super::saves::{self, Listed};
use super::{SLOTS, Slot, Track};
use crate::games::{CareerAtRisk, CareerMigration, SlotChoice};
use crate::{Error, Result};

/// A free slot a career database still races in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unrun {
    pub slot: u32,
    /// Its races of this season or later that haven't finished, by `RaceID`, in calendar order.
    pub races: Vec<i64>,
    /// The round of the first of them in its season.
    pub round: Option<i64>,
    /// The game day of the first of them.
    pub day: Option<i64>,
    /// Its template is on, so the seasons to come race there too.
    pub template: bool,
}

/// What each save read had, by path, with the time and size it had then.
type Cache<T> = Mutex<BTreeMap<PathBuf, (i64, u64, T)>>;

/// The saves read so far: Play reads only the saves that changed.
static READ: Cache<Vec<Unrun>> = Mutex::new(BTreeMap::new());

/// The free-slot rounds each save had at the last read, by slot and `RaceID`.
static SLOT_ROUNDS: Cache<Vec<(i64, Vec<i64>)>> = Mutex::new(BTreeMap::new());

/// The own track ids each save has anywhere, by `TrackID`, whatever state its races are in.
static REFERENCED: Cache<Vec<u32>> = Mutex::new(BTreeMap::new());

/// A track id the games reads a career's race by.
struct Id {
    id: u32,
}

/// The slots the stock calendar leaves out, which have no level of their own.
fn free() -> impl Iterator<Item = &'static Slot> {
    SLOTS.iter().filter(|s| !s.raced)
}

/// The free slots the career database `conn` still races in: races of this season or later that haven't finished,
/// and templates that are on.
pub fn unrun(conn: &Connection) -> rusqlite::Result<Vec<Unrun>> {
    let mut out = Vec::new();
    let own: Vec<u32> = conn
        .prepare(
            "SELECT TrackID FROM Races WHERE TrackID >= 27 UNION SELECT TrackID FROM Races_Templates \
             WHERE TrackID >= 27 AND Disabled = 0 ORDER BY TrackID",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let ids = free().map(|s| s.id).chain(own);
    for id in ids {
        let slot = Id { id };
        let races: Vec<(i64, i64, i64)> = conn
            .prepare(
                "SELECT r.RaceID, (SELECT count(*) FROM Races o WHERE o.SeasonID = r.SeasonID AND o.Day <= r.Day), r.Day \
                 FROM Races r WHERE r.TrackID = ?1 AND r.State <> 2 \
                 AND r.SeasonID >= coalesce((SELECT CurrentSeason FROM Player_State), 0) \
                 ORDER BY r.SeasonID, r.Day",
            )?
            .query_map([slot.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let template = conn
            .prepare("SELECT 1 FROM Races_Templates WHERE TrackID = ?1 AND Disabled = 0")?
            .exists([slot.id])?;
        if !races.is_empty() || template {
            out.push(Unrun {
                slot: slot.id,
                round: races.first().map(|r| r.1),
                day: races.first().map(|r| r.2),
                races: races.into_iter().map(|r| r.0).collect(),
                template,
            });
        }
    }
    Ok(out)
}

/// The own track ids (past the stock tracks, other than `ERaceTrack_MAX`) that any table of the career database `conn`
/// has in a `TrackID` column: races of any season and state, templates on or off, the track rows. The game reads the
/// data of the tracks it finds when it opens the menu, not only of the next race, and reads nothing for an id it has
/// no entry for, so every one of them needs a track data entry whether or not a race is left there.
pub fn referenced(conn: &Connection) -> rusqlite::Result<Vec<u32>> {
    let tables: Vec<String> = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut ids = std::collections::BTreeSet::new();
    for table in tables {
        let has = conn
            .prepare(&format!(
                "SELECT 1 FROM pragma_table_info('{}') WHERE name = 'TrackID'",
                table.replace('\'', "''")
            ))?
            .exists([])?;
        if !has {
            continue;
        }
        let found: Vec<Option<i64>> = conn
            .prepare(&format!(
                "SELECT DISTINCT TrackID FROM \"{}\" WHERE TrackID >= 27",
                table.replace('"', "\"\"")
            ))?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        ids.extend(
            found
                .into_iter()
                .flatten()
                .filter_map(|id| u32::try_from(id).ok())
                .filter(|id| Slot::new_id(*id).is_some()),
        );
    }
    Ok(ids.into_iter().collect())
}

/// [`referenced`] for the save `save`.
fn referenced_in(save: &Listed, work: &Path) -> Result<Vec<u32>> {
    cached(&REFERENCED, save, work, |c| {
        referenced(c).map_err(|e| Error::Other(format!("{}: {e}", save.path.display())))
    })
}

/// `find` run on the database of the save `save`, read through a copy of it in `work`, or what `cache` has from the last
/// time the save was this old.
fn cached<T: Clone>(
    cache: &Cache<T>,
    save: &Listed,
    work: &Path,
    find: impl FnOnce(&Connection) -> Result<T>,
) -> Result<T> {
    let mut known = cache.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((modified, size, found)) = known.get(&save.path)
        && *modified == save.modified
        && *size == save.size
    {
        return Ok(found.clone());
    }
    let db = saves::read(&save.path)?.db;
    std::fs::create_dir_all(work).map_err(|e| Error::Other(format!("{}: {e}", work.display())))?;
    let path = work.join("career-check.db");
    std::fs::write(&path, &db).map_err(|e| Error::Other(format!("{}: {e}", path.display())))?;
    let found = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| Error::Other(format!("{}: {e}", save.path.display())))
        .and_then(|c| find(&c));
    std::fs::remove_file(&path).ok();
    let found = found?;
    known.insert(save.path.clone(), (save.modified, save.size, found.clone()));
    Ok(found)
}

/// [`unrun`] for the save `save`.
fn read(save: &Listed, work: &Path) -> Result<Vec<Unrun>> {
    cached(&READ, save, work, |c| {
        unrun(c).map_err(|e| Error::Other(format!("{}: {e}", save.path.display())))
    })
}

/// Tracks by the id of the slot each takes, and their names.
type Taken = Vec<(u32, String)>;

/// The tracks of `addons` by the slot each takes.
fn taken(addons: &[OnAddon], schemas: &Schemas, picks: &Picks) -> Taken {
    records::resolve(addons, schemas, picks)
        .of("track")
        .iter()
        .filter_map(|r| serde_json::from_value::<Track>(r.data.clone()).ok())
        .filter_map(|t| t.slots().ok().map(|(s, _)| (s.id, t.name.clone())))
        .collect()
}

/// The stock track a placeholder copies: Bahrain.
const PLACEHOLDER_BASE: u32 = 2;

/// The own ids the game has to read although no addon on builds a track there, which is an id a save in the saves
/// folder races: the track of an installed addon that is off (named, with its own base), or an id no installed addon
/// has (`<id> (not installed)`, a copy of [`PLACEHOLDER_BASE`]). An id no save races has no stand-in, and neither has
/// one two installed addons both claim.
pub fn standins(folder: &Folder, schemas: &Schemas) -> Vec<StandIn> {
    standins_with(folder, saves::folder().as_deref(), schemas)
}

/// [`standins`] with the saves folder `saves_dir`, when there is one.
pub fn standins_with(folder: &Folder, saves_dir: Option<&Path>, schemas: &Schemas) -> Vec<StandIn> {
    let root = folder.dir.ancestors().nth(2).map(Path::to_path_buf);
    let (Some(root), Some(saves)) = (root, saves_dir) else {
        return Vec::new();
    };
    let risks = at_risk_with(&root, saves, schemas);
    let mut raced: Vec<(u32, Option<String>)> = risks
        .iter()
        .filter_map(|r| {
            let id = r.slot.strip_prefix("new_")?.parse::<u32>().ok()?;
            Some((id, r.track.clone()))
        })
        .collect();
    let work = build::build_dir(&root);
    for save in saves::list(saves) {
        for id in referenced_in(&save, &work).unwrap_or_default() {
            if !raced.iter().any(|r| r.0 == id) {
                raced.push((
                    id,
                    known_track(id).map(|(addon, name)| format!("{name} ({addon})")),
                ));
            }
        }
    }
    if raced.is_empty() {
        return Vec::new();
    }
    let (on, _) = folder.on();
    let taken_now: Vec<u32> = taken(&on, schemas, &folder.picks())
        .into_iter()
        .map(|t| t.0)
        .collect();
    let mut out: Vec<StandIn> = Vec::new();
    let mut clashed: Vec<u32> = Vec::new();
    for a in folder
        .installed()
        .into_iter()
        .filter(|a| !on.iter().any(|o| o.id == a.id))
    {
        let records = records::resolve(std::slice::from_ref(&a), schemas, &Picks::default());
        for t in records
            .of("track")
            .iter()
            .filter_map(|r| serde_json::from_value::<Track>(r.data.clone()).ok())
        {
            let Ok((slot, base)) = t.slots() else {
                continue;
            };
            if !slot.native() || taken_now.contains(&slot.id) || !raced.iter().any(|r| r.0 == slot.id) {
                continue;
            }
            match out.iter().find(|s| s.id == slot.id) {
                Some(_) => clashed.push(slot.id),
                None => out.push(StandIn {
                    id: slot.id,
                    name: t.name.clone(),
                    base: base.id,
                    addon: Some((a.id.clone(), a.name.clone())),
                }),
            }
        }
    }
    out.retain(|s| !clashed.contains(&s.id));
    for (id, track) in &raced {
        let id = *id;
        let installed = out.iter().any(|s| s.id == id) || clashed.contains(&id);
        let has_addon = risks.iter().any(|r| {
            r.addon.is_some() && r.slot.strip_prefix("new_").and_then(|i| i.parse::<u32>().ok()) == Some(id)
        });
        if !has_addon
            && !installed
            && !taken_now.contains(&id)
            && Slot::new_id(id).is_some_and(Slot::native)
            && !out.iter().any(|s| s.id == id)
        {
            let known = track
                .as_deref()
                .and_then(|t| t.split(" (").next())
                .map_or_else(|| id.to_string(), str::to_owned);
            out.push(StandIn {
                id,
                name: format!("{known} (not installed)"),
                base: PLACEHOLDER_BASE,
                addon: None,
            });
        }
    }
    out.sort_by_key(|s| s.id);
    out
}

fn career_name(save: &Listed) -> String {
    let manager = save
        .meta
        .as_ref()
        .map(|m| format!("{} {}", m.first_name, m.last_name).trim().to_owned())
        .filter(|m| !m.is_empty());
    match manager {
        Some(m) => format!("{m} ({})", save.name),
        None => save.name.clone(),
    }
}

/// The careers in the saves folder `saves_dir` that race in a free slot no track addon on in the data folder `root`
/// takes. A save that can't be read is left to the game.
pub fn at_risk(root: &Path, saves_dir: &Path) -> Vec<CareerAtRisk> {
    at_risk_with(root, saves_dir, &Std::find().schemas)
}

/// [`at_risk`] with the registries' `schemas`.
pub fn at_risk_with(root: &Path, saves_dir: &Path, schemas: &Schemas) -> Vec<CareerAtRisk> {
    let folder = Folder::new(root);
    let (on, _) = folder.on();
    let now: Vec<u32> = taken(&on, schemas, &folder.picks())
        .into_iter()
        .map(|t| t.0)
        .collect();
    let work = build::build_dir(root);
    let mut installed: Option<Vec<(OnAddon, Taken)>> = None;
    let mut out = Vec::new();
    for save in saves::list(saves_dir) {
        let Ok(found) = read(&save, &work) else {
            continue;
        };
        for unrun in found.into_iter().filter(|u| !now.contains(&u.slot)) {
            let Some(slot) = SLOTS
                .iter()
                .find(|s| s.id == unrun.slot)
                .or_else(|| Slot::new_id(unrun.slot))
            else {
                continue;
            };
            let installed = installed.get_or_insert_with(|| {
                folder
                    .installed()
                    .into_iter()
                    .map(|a| {
                        let tracks = taken(std::slice::from_ref(&a), schemas, &Picks::default());
                        (a, tracks)
                    })
                    .collect()
            });
            let has = installed
                .iter()
                .find_map(|(a, tracks)| tracks.iter().find(|t| t.0 == slot.id).map(|t| (a, t.1.clone())));
            let known = known_track(slot.id);
            out.push(CareerAtRisk {
                career: career_name(&save),
                save: save.path.clone(),
                slot: slot.key.to_owned(),
                track: has
                    .as_ref()
                    .map(|h| h.1.clone())
                    .or_else(|| known.map(|(addon, name)| format!("{name} ({addon})"))),
                addon: has.map(|(a, _)| (a.id.clone(), a.name.clone())),
                back: unrun.round.and(back(&save.path, &unrun.races)),
                round: unrun.round,
                date: unrun.day.map(super::super::career::names::date),
                races: unrun.races,
            });
        }
    }
    out
}

/// The newest career save in `saves_dir` when it still races, or has a template for, tracks the game can't load: an id
/// of its own on a copy without `track.slots` (`own_ids_off`), or a track in a free slot that no addon on in the data
/// folder `root` takes.
pub fn unloadable(
    root: &Path,
    saves_dir: &Path,
    own_ids_off: bool,
) -> Option<crate::games::UnloadableCareer> {
    unloadable_with(root, saves_dir, own_ids_off, &Std::find().schemas)
}

/// [`unloadable`] with the registries' `schemas`.
pub fn unloadable_with(
    root: &Path,
    saves_dir: &Path,
    own_ids_off: bool,
    schemas: &Schemas,
) -> Option<crate::games::UnloadableCareer> {
    let save = saves::list(saves_dir).into_iter().next()?;
    let found = read(&save, &build::build_dir(root)).ok()?;
    let folder = Folder::new(root);
    let (on, _) = folder.on();
    let now: Vec<u32> = taken(&on, schemas, &folder.picks())
        .into_iter()
        .map(|t| t.0)
        .collect();
    let tracks: Vec<String> = found
        .iter()
        .map(|u| u.slot)
        .filter(|id| {
            if own_ids_off && *id > super::MAX_ID {
                true
            } else {
                !now.contains(id)
            }
        })
        .map(|id| match known_track(id) {
            Some((_, name)) => format!("{name} ({id})"),
            None => match SLOTS.iter().find(|s| s.id == id) {
                Some(s) => format!("{} ({id})", s.name),
                None => format!("track {id}"),
            },
        })
        .collect();
    (!tracks.is_empty()).then(|| crate::games::UnloadableCareer {
        career: career_name(&save),
        save: save.path,
        tracks,
        needs_steam: own_ids_off,
    })
}

/// What a career moved aside remembers, next to its backup as `<backup>.aside.json`.
#[derive(serde::Serialize, serde::Deserialize)]
struct AsideNote {
    original: PathBuf,
    career: String,
}

fn aside_note(backup: &Path) -> PathBuf {
    let mut name = backup.as_os_str().to_owned();
    name.push(".aside.json");
    PathBuf::from(name)
}

/// Moves the career save `save` into the data folder `root`'s career backups and out of the saves folder, so the game
/// no longer sees it. The backup is made and checked first; nothing is deleted but the original once its copy is
/// there, and [`restore_aside`] puts it back.
pub fn move_aside(root: &Path, save: &Path) -> Result<crate::games::AsideCareer> {
    if saves::game_running() {
        return Err(Error::Other(
            "F1 Manager 2024 is running: close it to move a career".into(),
        ));
    }
    let listed = saves::list(save.parent().unwrap_or(save))
        .into_iter()
        .find(|s| s.path == save);
    let career = listed.as_ref().map_or_else(
        || {
            save.file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        },
        career_name,
    );
    let backup = saves::backup(root, save)?;
    let (a, b) = (
        std::fs::metadata(save).map_err(crate::io_err(save))?,
        std::fs::metadata(&backup).map_err(crate::io_err(&backup))?,
    );
    if a.len() != b.len() {
        return Err(Error::Other(format!(
            "the copy of {} in the backups is not whole; the save is left where it is",
            save.display()
        )));
    }
    crate::write_json(
        &aside_note(&backup),
        &AsideNote {
            original: save.to_path_buf(),
            career: career.clone(),
        },
    )?;
    std::fs::remove_file(save).map_err(crate::io_err(save))?;
    READ.lock().unwrap_or_else(PoisonError::into_inner).remove(save);
    Ok(crate::games::AsideCareer {
        backup,
        original: save.to_path_buf(),
        career,
    })
}

/// The careers [`move_aside`] kept in the backups of `root` that are still to put back, newest first.
pub fn asides(root: &Path) -> Vec<crate::games::AsideCareer> {
    saves::backups(root)
        .into_iter()
        .filter_map(|backup| {
            let note: AsideNote = crate::read_json(&aside_note(&backup)).ok()?;
            backup.is_file().then_some(crate::games::AsideCareer {
                backup,
                original: note.original,
                career: note.career,
            })
        })
        .collect()
}

/// Puts the career `aside` back where it was, once no game runs and nothing else is there. The backup stays in the
/// backups. Says what it did.
pub fn restore_aside(aside: &crate::games::AsideCareer) -> Result<String> {
    if saves::game_running() {
        return Err(Error::Other(
            "F1 Manager 2024 is running: close it to put a career back".into(),
        ));
    }
    if aside.original.exists() {
        return Err(Error::Other(format!(
            "{} is already in the saves folder; move it aside first",
            aside.original.display()
        )));
    }
    saves::restore(&aside.backup, &aside.original)?;
    std::fs::remove_file(aside_note(&aside.backup)).ok();
    Ok(format!(
        "{} is back in the saves folder ({}); its copy stays in the backups",
        aside.career,
        aside.original.display()
    ))
}

/// The addon and track name that own a track id past the stock tracks, from the table of ids the lanes keep.
fn known_track(id: u32) -> Option<(&'static str, &'static str)> {
    TRACK_IDS.iter().find(|t| t.0 == id).map(|t| (t.1, t.2))
}

/// The ids of the tracks Swofty's addons take: id, addon, track.
const TRACK_IDS: [(u32, &str, &str); 16] = [
    (29, "swofty.f1m-bahrain-short", "Bahrain Short"),
    (30, "swofty.f1m-bahrain-shorter", "Bahrain Shorter"),
    (31, "mod.f1m-autopolis", "Autopolis"),
    (32, "mod.f1m-sokol", "Sokol"),
    (33, "swofty.f1m-delhi", "Buddh"),
    (34, "swofty.f1m-hanoi", "Hanoi"),
    (35, "swofty.f1m-hockenheim", "Hockenheim"),
    (36, "pajko.f1m-jerez", "Jerez"),
    (37, "swofty.f1m-korea", "Yeongam"),
    (38, "swofty.f1m-nurburgring", "Nürburgring"),
    (39, "swofty.f1m-sepang", "Sepang"),
    (40, "swofty.f1m-fuji-speedway", "Fuji Speedway"),
    (41, "matasr34.f1m-adelaide", "Adelaide"),
    (42, "swofty.f1m-anderstorp", "Anderstorp"),
    (43, "twilight.f1m-bahrain-reverse", "Bahrain Reverse"),
    (44, "twilight.f1m-saudi-reverse", "Saudi Arabia Reverse"),
];

/// The stock track [`put_back`] would put on the first of `races` in the save `save`, by name.
fn back(save: &Path, races: &[i64]) -> Option<String> {
    let db = Db::open(&saves::read(save).ok()?.db).ok()?;
    swap::back(&db, *races.first()?).ok().flatten().map(|b| b.1)
}

/// Puts a stock track back on the races `races` of the career save `save` that haven't started this season
/// ([`Career::put_back`]) and saves it, keeping the save it replaces in the data folder `root`'s backups. Refuses
/// while the game runs, which would write over it.
pub fn put_back(root: &Path, save: &Path, races: &[i64]) -> Result<()> {
    if saves::game_running() {
        return Err(Error::Other(
            "F1 Manager 2024 is running: close it to change a career".into(),
        ));
    }
    let mut career = Career::open(save)?;
    career.put_back(races)?;
    career.save(root)?;
    READ.lock().unwrap_or_else(PoisonError::into_inner).remove(save);
    Ok(())
}

/// A slot's name in words: `paul_ricard` is "Paul Ricard".
pub fn slot_words(key: &str) -> String {
    key.split('_')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// A line for the log about the career `a`.
pub fn line(a: &CareerAtRisk) -> String {
    let own = a.slot.strip_prefix("new_");
    let place = match own {
        Some(id) => format!("track id {id}"),
        None => format!("the {} slot", slot_words(&a.slot)),
    };
    let track = a.track.clone().unwrap_or_else(|| format!("{place}'s track"));
    let when = match (a.round, &a.date) {
        (Some(n), Some(d)) => format!("in round {n} on {d}"),
        (Some(n), None) => format!("in round {n}"),
        _ => "next season".to_owned(),
    };
    let fix = match &a.addon {
        Some((_, name)) => format!("turn {name} on to play it"),
        None => match own {
            Some(_) => "install the addon with that track and turn it on to play it".to_owned(),
            None => "no installed addon has that track".to_owned(),
        },
    };
    format!(
        "career {} (save {}) races {track} {when}, at {place} no track addon on takes, so that weekend can't load; {fix}",
        a.career,
        a.save.display()
    )
}

/// The track of the installed addon `addon` in the data folder `root`, on or off: its first `track` record as the
/// build reads it.
pub fn installed_track(root: &Path, addon: &str) -> Result<Track> {
    installed_track_with(root, addon, &Std::find().schemas)
}

fn installed_track_with(root: &Path, addon: &str, schemas: &Schemas) -> Result<Track> {
    let folder = Folder::new(root);
    let found = folder
        .installed()
        .into_iter()
        .find(|a| a.id == addon)
        .ok_or_else(|| Error::Other(format!("{addon} is not installed")))?;
    let resolved = records::resolve(std::slice::from_ref(&found), schemas, &Picks::default());
    let record = resolved.of("track").first().ok_or_else(|| {
        let why: Vec<&str> = resolved.dropped.iter().map(|d| d.text.as_str()).collect();
        Error::Other(match why.is_empty() {
            true => format!("{addon} has no track"),
            false => format!("{addon} has no track that reads: {}", why.join("; ")),
        })
    })?;
    serde_json::from_value(record.data.clone())
        .map_err(|e| Error::Other(format!("{addon}'s track doesn't read: {e}")))
}

/// Readies `career` for races in `track`'s slot ([`super::prepare_save`]) through a copy of its database in the data
/// folder `root`'s build folder, in one transaction; nothing changes when it fails. [`Career::save`] writes it.
pub fn prepare_career(root: &Path, career: &mut Career, track: &Track) -> Result<()> {
    let work = build::build_dir(root);
    std::fs::create_dir_all(&work).map_err(|e| Error::Other(format!("{}: {e}", work.display())))?;
    let db = work.join("prepare-track.db");
    career.export(&db)?;
    let sql = |e: rusqlite::Error| Error::Other(format!("{}: {e}", db.display()));
    let prepared = Connection::open(&db).map_err(sql).and_then(|conn| {
        let tx = conn.unchecked_transaction().map_err(sql)?;
        super::prepare_save(&tx, track)?;
        tx.commit().map_err(sql)
    });
    let done = prepared.and_then(|()| career.import(&db));
    std::fs::remove_file(&db).ok();
    done
}

/// What [`migrate_stock_slot_rounds`] did and what it left for the player.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Migrated {
    /// The slots rewritten, each with the id it has now: every round and record of the career that named it follows.
    pub moved: Vec<(i64, i64)>,
    /// The rounds that moved, by `RaceID`.
    pub races: Vec<i64>,
    /// Slots whose rounds more than one addon had: the UI asks which track each was, and calls again with the answer.
    pub questions: Vec<rounds::Question>,
    /// Rounds in a free slot whose weekend has started: they move after it.
    pub waiting: Vec<i64>,
    /// The copy of the save kept before it was changed.
    pub backup: Option<PathBuf>,
}

/// Moves the rounds of the career save `save` that a track addon of the old kind left in the free slots (Sochi 16,
/// Paul Ricard 8) to the ids the addons have now ([`rounds::KNOWN_MOVES`]), keeping the save it replaces in the data
/// folder `root`'s backups. A slot that more than one addon had comes back in `questions` until `answers` (slot, id)
/// settles it. Each track it moves to has to be installed in `root` with its new id. Refuses while the game runs.
pub fn migrate_stock_slot_rounds(root: &Path, save: &Path, answers: &[(i64, i64)]) -> Result<Migrated> {
    migrate_slots(root, save, answers, None, &Std::find().schemas)
}

/// [`migrate_stock_slot_rounds`], leaving every slot not in `only` alone when it is given.
fn migrate_slots(
    root: &Path,
    save: &Path,
    answers: &[(i64, i64)],
    only: Option<&[i64]>,
    schemas: &Schemas,
) -> Result<Migrated> {
    if saves::game_running() {
        return Err(Error::Other(
            "F1 Manager 2024 is running: close it to change a career".into(),
        ));
    }
    let mut career = Career::open(save)?;
    let mut plan = rounds::plan_migration(&career.db().conn, answers)?;
    if let Some(only) = only {
        plan.slots.retain(|s| only.contains(&s.0));
        let races = rounds::stock_slot_rounds(&career.db().conn)?;
        plan.races
            .retain(|r| races.iter().any(|x| x.race == *r && only.contains(&x.slot)));
    }
    let mut out = Migrated {
        moved: Vec::new(),
        races: Vec::new(),
        questions: plan.questions,
        waiting: plan.waiting,
        backup: None,
    };
    if plan.slots.is_empty() {
        return Ok(out);
    }
    let mut tracks: BTreeMap<i64, Track> = BTreeMap::new();
    for (_, to) in &plan.slots {
        if tracks.contains_key(to) {
            continue;
        }
        let known = rounds::KNOWN_MOVES
            .iter()
            .find(|m| m.to == *to)
            .ok_or_else(|| Error::Other(format!("no addon has track {to}")))?;
        let track = installed_track_with(root, known.addon, schemas).map_err(|e| {
            Error::Other(format!(
                "{} needs its update to move this career: {e}",
                known.name
            ))
        })?;
        let slot = track.slots()?.0.id;
        if i64::from(slot) != *to {
            return Err(Error::Other(format!(
                "{} is at slot {slot}, not {to}: it needs its update to move this career",
                known.name
            )));
        }
        tracks.insert(*to, track);
    }
    career.write(|w| {
        for track in tracks.values() {
            super::prepare_save(&w.db().conn, track)?;
        }
        w.label("Calendar: rounds moved to their track's own id");
        let before: Vec<(i64, i64)> = plan
            .races
            .iter()
            .map(|r| {
                w.db()
                    .conn
                    .query_row("SELECT TrackID FROM Races WHERE RaceID = ?1", [r], |x| x.get(0))
                    .map(|t| (*r, t))
                    .map_err(|e| Error::Other(format!("career database: {e}")))
            })
            .collect::<Result<_>>()?;
        rounds::apply_moves(&w.db().conn, &plan.slots)?;
        for (race, from) in before {
            let to = plan.slots.iter().find(|s| s.0 == from).map_or(from, |s| s.1);
            w.noted(
                Edit {
                    table: "Races".into(),
                    rowid: race,
                    column: "TrackID".into(),
                    value: Cell::Int(to),
                },
                Cell::Int(from),
            );
        }
        Ok(())
    })?;
    out.backup = career.save(root)?;
    out.moved = plan.slots;
    out.races = plan.races;
    READ.lock().unwrap_or_else(PoisonError::into_inner).remove(save);
    SLOT_ROUNDS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(save);
    Ok(out)
}

/// The stock track a free slot is, in words.
fn slot_name(slot: i64) -> &'static str {
    match slot {
        16 => "Sochi",
        8 => "Paul Ricard",
        _ => "",
    }
}

/// The rounds of the save `save` at each free slot an addon of the old kind used, by slot (the slots a started weekend
/// holds back are left out).
fn slot_rounds(save: &Listed, work: &Path) -> Result<Vec<(i64, Vec<i64>)>> {
    cached(&SLOT_ROUNDS, save, work, |c| {
        let plan = rounds::plan_migration(c, &[])?;
        let mut out: Vec<(i64, Vec<i64>)> = Vec::new();
        for (slot, _) in &plan.slots {
            let races = rounds::stock_slot_rounds(c)?
                .into_iter()
                .filter(|r| r.slot == *slot)
                .map(|r| r.race)
                .collect();
            out.push((*slot, races));
        }
        out.extend(plan.questions.iter().map(|q| (q.slot, q.races.clone())));
        Ok(out)
    })
}

/// The careers in the saves folder `saves_dir` with rounds at a free slot where an addon on in the data folder `root` has
/// its own id now, one per career and slot with its saves together. One choice moves on its own; several are a question.
pub fn to_migrate(root: &Path, saves_dir: &Path) -> Vec<CareerMigration> {
    to_migrate_with(root, saves_dir, &Std::find().schemas)
}

/// [`to_migrate`] with the registries' `schemas`.
pub fn to_migrate_with(root: &Path, saves_dir: &Path, schemas: &Schemas) -> Vec<CareerMigration> {
    let on = swap::customs_of(&Folder::new(root), schemas);
    let work = build::build_dir(root);
    let mut out: Vec<CareerMigration> = Vec::new();
    for save in saves::list(saves_dir) {
        let Ok(found) = slot_rounds(&save, &work) else {
            continue;
        };
        for (slot, races) in found {
            let choices: Vec<SlotChoice> = rounds::KNOWN_MOVES
                .iter()
                .filter(|m| m.from == slot)
                .map(|m| SlotChoice {
                    to: m.to,
                    name: m.name.to_owned(),
                    on: on.iter().any(|c| c.addon == m.addon && c.slot == m.to),
                })
                .collect();
            if !choices.iter().any(|c| c.on) {
                continue;
            }
            let key = save
                .meta
                .as_ref()
                .map_or_else(|| save.path.display().to_string(), |m| m.career_id.clone());
            match out.iter_mut().find(|c| c.key == key && c.slot == slot) {
                Some(c) => {
                    c.saves.push(save.path.clone());
                    c.races.extend(races);
                }
                None => out.push(CareerMigration {
                    key,
                    career: career_name(&save),
                    saves: vec![save.path.clone()],
                    slot,
                    slot_name: slot_name(slot).to_owned(),
                    races,
                    choices,
                }),
            }
        }
    }
    out
}

/// Moves what [`to_migrate`] finds ([`migrate_stock_slot_rounds`] on each save, which backs it up): a career with one
/// choice on its own, the others with the id `answers` (career key, slot, id) gives. A career whose question has no
/// answer, or whose answer is an addon that is off, is left. Gives a line for each save moved.
pub fn migrate_all(root: &Path, saves_dir: &Path, answers: &[(String, i64, i64)]) -> Result<Vec<String>> {
    migrate_all_with(root, saves_dir, answers, &Std::find().schemas)
}

/// [`migrate_all`] with the registries' `schemas`.
pub fn migrate_all_with(
    root: &Path,
    saves_dir: &Path,
    answers: &[(String, i64, i64)],
    schemas: &Schemas,
) -> Result<Vec<String>> {
    let mut lines = Vec::new();
    for c in to_migrate_with(root, saves_dir, schemas) {
        let mut on = c.choices.iter().filter(|x| x.on);
        let to = match (on.next(), on.next()) {
            (Some(only), None) => Some(only.clone()),
            _ => answers
                .iter()
                .find(|(k, s, _)| *k == c.key && *s == c.slot)
                .and_then(|(_, _, to)| c.choices.iter().find(|x| x.to == *to).cloned()),
        };
        let Some(to) = to.filter(|t| t.on) else {
            continue;
        };
        for save in &c.saves {
            let done = migrate_slots(root, save, &[(c.slot, to.to)], Some(&[c.slot]), schemas)?;
            if !done.moved.is_empty() {
                lines.push(format!(
                    "{}: the {} rounds are {} now ({} round(s)); the save before is in the backups",
                    c.career,
                    c.slot_name,
                    to.name,
                    done.races.len()
                ));
            }
        }
    }
    Ok(lines)
}
