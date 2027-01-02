//! Which career type a save belongs to: the `Swofty_Career` marker in its first database, else the careers index
//! (`careers/index.json` in the data folder, CareerID to type), else the stock career. Reading a marker unpacks the
//! save, so what was read is kept in `careers/marker-cache.json` by path, size and modified time.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use super::{Listed, Save};
use crate::games::f1_manager_24::build::careers::{self, TABLE};
use crate::games::f1_manager_24::seasons::advance;
use crate::{Error, Result, io_err};

/// The folder of the index and the cache, in the data folder.
pub const DIR: &str = "games/f1_manager_24/careers";
const INDEX: &str = "index.json";
const CACHE: &str = "marker-cache.json";
/// How many saves are read at once. Each is unpacked in memory, and its databases are far larger than its file.
const READING: usize = 4;
/// The id of the stock career type.
pub const STOCK: &str = "stock";
/// What the launcher calls the stock career type.
pub const STOCK_NAME: &str = "F1 Manager 2024";
/// The table the multiplayer module writes into a career made for a room and into a player's copy of one. It never
/// goes into a career the player began on their own.
const ROOM: &str = "Swofty_Lineage";

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Where a save's career type was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Stock,
    Marker,
    Index,
}

/// A save's career type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerType {
    /// `<addon id>/<key>`, or [`STOCK`].
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addon: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i64>,
    /// The addon's version when the career started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    pub from: Origin,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom_team: bool,
}

impl CareerType {
    pub fn stock() -> Self {
        Self {
            id: STOCK.to_owned(),
            addon: None,
            name: STOCK_NAME.to_owned(),
            year: None,
            version: None,
            created: None,
            from: Origin::Stock,
            custom_team: false,
        }
    }

    pub fn is_stock(&self) -> bool {
        self.from == Origin::Stock
    }

    fn of_marker(rows: &BTreeMap<String, String>) -> Option<Self> {
        let id = rows.get("career").filter(|c| !c.is_empty())?.clone();
        let addon = rows
            .get("addon")
            .cloned()
            .or_else(|| id.split_once('/').map(|(a, _)| a.to_owned()));
        Some(Self {
            name: rows.get("name").cloned().unwrap_or_else(|| id.clone()),
            year: rows.get("year").and_then(|y| y.parse().ok()),
            version: rows.get("version").cloned(),
            created: rows.get("created").cloned(),
            custom_team: rows
                .get(crate::games::f1_manager_24::seasons::custom_team::MARKER_KEY)
                .is_some_and(|v| v == "1"),
            addon,
            id,
            from: Origin::Marker,
        })
    }
}

/// One career's entry in the careers index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Indexed {
    /// `<addon id>/<key>`.
    #[serde(rename = "type")]
    pub career: String,
    pub addon: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i64>,
    pub version: String,
    pub created: String,
}

impl Indexed {
    fn career_type(&self) -> CareerType {
        CareerType {
            id: self.career.clone(),
            addon: Some(self.addon.clone()),
            name: self.name.clone().unwrap_or_else(|| {
                self.career
                    .split_once('/')
                    .map_or(self.career.clone(), |(_, k)| k.to_owned())
            }),
            year: self.year,
            version: Some(self.version.clone()),
            created: Some(self.created.clone()),
            from: Origin::Index,
            custom_team: false,
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    #[serde(default)]
    careers: BTreeMap<String, Indexed>,
}

fn read_index(root: &Path) -> Index {
    crate::read_json(&root.join(DIR).join(INDEX)).unwrap_or_default()
}

/// Notes in the careers index that the career `career_id` is of a type.
pub fn index(root: &Path, career_id: &str, entry: Indexed) -> Result<()> {
    let mut all = read_index(root);
    all.careers.insert(career_id.to_owned(), entry);
    let dir = root.join(DIR);
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    crate::write_json(&dir.join(INDEX), &all)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Cached {
    size: u64,
    modified: i64,
    marker: Option<BTreeMap<String, String>>,
    /// Whether the career is a room's; None when a launcher that didn't look for it wrote the entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    room: Option<bool>,
    /// The game's own Create a Team flag; None when a launcher that didn't look for it wrote the entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own_team: Option<bool>,
}

fn temp_db(bytes: &[u8]) -> Result<PathBuf> {
    let path = std::env::temp_dir().join(format!(
        "swofty-f1m-marker-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, bytes).map_err(io_err(&path))?;
    Ok(path)
}

/// Whether the game made the career database `db` with Create a Team.
fn is_own_team(db: &[u8]) -> Result<bool> {
    let path = temp_db(db)?;
    let found = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| Error::Other(format!("the save's database: {e}")))
        .and_then(|conn| crate::games::f1_manager_24::seasons::custom_team::is_custom(&conn));
    std::fs::remove_file(&path).ok();
    found
}

/// The rows of the marker table of the SQLite database `db`; none when it has no marker.
pub fn marker_of(db: &[u8]) -> Result<Option<BTreeMap<String, String>>> {
    let path = temp_db(db)?;
    let rows = (|| {
        let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let has: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [TABLE],
            |r| r.get(0),
        )?;
        if has == 0 {
            return Ok(None);
        }
        let mut stmt = conn.prepare(&format!("SELECT Key, Value FROM {TABLE}"))?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            })?
            .collect::<rusqlite::Result<BTreeMap<_, _>>>()?;
        Ok::<_, rusqlite::Error>(Some(rows))
    })();
    std::fs::remove_file(&path).ok();
    rows.map_err(|e| Error::Other(format!("the save's database: {e}")))
}

/// Whether the database `db` is a multiplayer room's career.
pub fn is_rooms(db: &[u8]) -> Result<bool> {
    let path = temp_db(db)?;
    let found = (|| {
        let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let has: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [ROOM],
            |r| r.get(0),
        )?;
        if has == 0 {
            return Ok(false);
        }
        conn.query_row(&format!("SELECT count(*) > 0 FROM {ROOM}"), [], |r| r.get(0))
    })();
    std::fs::remove_file(&path).ok();
    found.map_err(|e: rusqlite::Error| Error::Other(format!("the save's database: {e}")))
}

/// The `Custom_` tables of the database `db`, which records can ask for (`when.save_has`). A career advanced after
/// its year's first feeder race keeps its old feeder teams, so it doesn't count as having the juniors' list.
pub fn custom_tables(db: &[u8]) -> Result<Vec<String>> {
    let stale = marker_of(db)?.is_some_and(|m| m.contains_key("feeder_stale"));
    let path = temp_db(db)?;
    let names = (|| {
        let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut stmt = conn.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND substr(name, 1, 7) = 'Custom_' ORDER BY name",
        )?;
        let names = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok::<_, rusqlite::Error>(names)
    })();
    std::fs::remove_file(&path).ok();
    let mut names = names.map_err(|e| Error::Other(format!("the save's database: {e}")))?;
    names.retain(|n| !(stale && n == "Custom_SW_Juniors"));
    Ok(names)
}

fn modified(path: &Path) -> Option<(u64, i64)> {
    let stat = std::fs::metadata(path).ok()?;
    let secs = stat
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos() as i64;
    Some((stat.len(), secs))
}

/// The career type of the newest career save in `saves`; none without a save.
pub fn newest_career(root: &Path, saves: &Path) -> Option<CareerType> {
    let newest = super::list(saves).into_iter().next()?;
    let typed = typed(root, vec![newest]).into_iter().next()?;
    Some(typed.career.unwrap_or_else(CareerType::stock))
}

/// What the game's database says of a career beside the marker, where that could be told.
#[derive(Debug, Clone, Copy, Default)]
struct Flags {
    /// It is a room's.
    room: Option<bool>,
    /// The game made it with Create a Team.
    own_team: Option<bool>,
}

fn flags(db: &[u8]) -> Flags {
    Flags {
        room: is_rooms(db).ok(),
        own_team: is_own_team(db).ok(),
    }
}

/// What reading one save's marker found.
enum Read {
    Marker(BTreeMap<String, String>, Flags),
    Unmarked(Flags),
    Unreadable(String),
}

fn read_marker(path: &Path) -> Read {
    match super::read(path) {
        Err(e) => Read::Unreadable(e.to_string()),
        Ok(s) => match marker_of(&s.db) {
            Ok(Some(m)) => Read::Marker(m, flags(&s.db)),
            Ok(None) => Read::Unmarked(flags(&s.db)),
            Err(e) => Read::Unreadable(format!("{}: {e}", path.display())),
        },
    }
}

/// `listed` with each save's career type: its marker, else the index entry of its CareerID, else stock; and whether
/// the career is a room's. A save that can't be read is noted in the Play log and is never cached as having no marker.
pub fn typed(root: &Path, listed: Vec<Listed>) -> Vec<Listed> {
    let cache_path = root.join(DIR).join(CACHE);
    let mut cache: BTreeMap<String, Cached> = crate::read_json(&cache_path).unwrap_or_default();
    let index = read_index(root);
    let mut changed = false;
    let mut seen = Vec::new();
    let mut out = Vec::new();
    let stats: Vec<_> = listed.iter().map(|l| modified(&l.path)).collect();
    let known = |l: &Listed, (size, at): (u64, i64)| {
        cache
            .get(&l.path.display().to_string())
            .filter(|c| c.size == size && c.modified == at && c.room.is_some() && c.own_team.is_some())
    };
    let unread: Vec<Option<&Path>> = listed
        .iter()
        .zip(&stats)
        .map(|(l, stat)| stat.filter(|s| known(l, *s).is_none()).map(|_| l.path.as_path()))
        .collect();
    let threads = match unread.iter().flatten().count() {
        0 | 1 => 1,
        _ => crate::parallel::readers(unread.iter().flatten().find_map(|p| p.parent())).min(READING),
    };
    let read = crate::parallel::in_parallel(&unread, threads, |path| path.map(read_marker));
    for ((mut l, stat), read) in listed.into_iter().zip(stats).zip(read) {
        let key = l.path.display().to_string();
        seen.push(key.clone());
        let (marker, Flags { room, own_team }) = match (cache.get(&key), stat) {
            (Some(c), Some((size, at)))
                if c.size == size && c.modified == at && c.room.is_some() && c.own_team.is_some() =>
            {
                let flags = Flags {
                    room: c.room,
                    own_team: c.own_team,
                };
                (c.marker.clone(), flags)
            }
            (_, Some((size, at))) => match read.unwrap_or_else(|| read_marker(&l.path)) {
                Read::Unreadable(why) => {
                    cache.remove(&key);
                    changed = true;
                    crate::diagnostics::phases::note(format!(
                        "career type: save {} can't be read ({why}); typed from the careers index, else stock",
                        l.name
                    ));
                    (None, Flags::default())
                }
                read => {
                    let (marker, flags) = match read {
                        Read::Marker(m, flags) => (Some(m), flags),
                        Read::Unmarked(flags) => (None, flags),
                        Read::Unreadable(_) => (None, Flags::default()),
                    };
                    cache.insert(
                        key,
                        Cached {
                            size,
                            modified: at,
                            marker: marker.clone(),
                            room: flags.room,
                            own_team: flags.own_team,
                        },
                    );
                    changed = true;
                    (marker, flags)
                }
            },
            _ => (None, Flags::default()),
        };
        l.room = room == Some(true);
        let id = l
            .meta
            .as_ref()
            .map(|m| m.career_id.clone())
            .filter(|c| !c.is_empty());
        let mut career = marker
            .as_ref()
            .and_then(CareerType::of_marker)
            .or_else(|| index.careers.get(id.as_deref()?).map(Indexed::career_type))
            .unwrap_or_else(CareerType::stock);
        career.custom_team |= own_team == Some(true);
        l.career = Some(career);
        out.push(l);
    }
    let before = cache.len();
    // `listed` may be one save of many: only those that are gone are forgotten.
    cache.retain(|k, _| seen.contains(k) || Path::new(k).is_file());
    if (changed || cache.len() != before)
        && let Some(parent) = cache_path.parent()
        && std::fs::create_dir_all(parent).is_ok()
    {
        crate::write_json(&cache_path, &cache).ok();
    }
    out
}

/// The career type of the one save at `path`, or why it can't be told.
pub fn read_type(root: &Path, path: &Path) -> std::result::Result<CareerType, String> {
    let (marker, flags) = match read_marker(path) {
        Read::Marker(rows, flags) => (CareerType::of_marker(&rows), flags),
        Read::Unmarked(flags) => (None, flags),
        Read::Unreadable(why) => return Err(why),
    };
    let indexed = || {
        let id = super::peek_meta(path).ok()??.career_id;
        read_index(root).careers.get(&id).map(Indexed::career_type)
    };
    let mut career = marker.or_else(indexed).unwrap_or_else(CareerType::stock);
    career.custom_team |= flags.own_team == Some(true);
    Ok(career)
}

/// The career type of the one save at `path`.
pub fn of(root: &Path, path: &Path) -> Option<CareerType> {
    let gvas = super::peek(path).ok()?;
    let stat = std::fs::metadata(path).ok()?;
    let one = Listed {
        path: path.to_owned(),
        name: path.file_stem()?.to_string_lossy().into_owned(),
        modified: 0,
        size: stat.len(),
        meta: gvas.get(super::META, 0).and_then(super::Meta::of),
        career: None,
        room: false,
    };
    typed(root, vec![one]).pop()?.career
}

/// Stamps the save at `path` with the marker `rows`: the table goes into the career's database, its checksum is
/// set again, the file there is kept in the backups and the careers index notes the type. Gives the backup's path.
pub fn stamp(root: &Path, path: &Path, rows: &[(&str, String)]) -> Result<Option<PathBuf>> {
    let mut save = super::read(path)?;
    stamp_save(&mut save, rows)?;
    let get = |k: &str| rows.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone());
    if let (Some(career), Some(addon), Some(id)) = (
        get("career"),
        get("addon"),
        save.meta().map(|m| m.career_id).filter(|c| !c.is_empty()),
    ) {
        index(
            root,
            &id,
            Indexed {
                career,
                addon,
                name: get("name"),
                year: get("year").and_then(|y| y.parse().ok()),
                version: get("version").unwrap_or_default(),
                created: get("created").unwrap_or_default(),
            },
        )?;
    }
    super::write(root, path, &save)
}

/// Puts the marker `rows` into `save`'s career database.
pub fn stamp_save(save: &mut Save, rows: &[(&str, String)]) -> Result<()> {
    let path = temp_db(&save.db)?;
    let done = (|| {
        let conn = Connection::open(&path)?;
        careers::stamp(&conn, rows)?;
        conn.close().map_err(|(_, e)| e)
    })();
    let bytes = std::fs::read(&path).map_err(io_err(&path));
    std::fs::remove_file(&path).ok();
    done.map_err(|e| Error::Other(format!("the save's database: {e}")))?;
    save.db = bytes?;
    Ok(())
}

/// The career types of the saves of the copy in `game_dir` and the installed addons in the data folder `root`: the saves whose type comes from
/// an addon that is off or not installed, and the types each installed addon adds with their saves.
pub fn careers(root: &Path, game_dir: Option<&Path>) -> crate::games::Careers {
    careers_in(root, super::folder_for(game_dir).as_deref())
}

/// [`careers`] for the saves in `saves`.
pub fn careers_in(root: &Path, saves: Option<&Path>) -> crate::games::Careers {
    use crate::games::{AddonCareer, CareerWarning, Careers};
    let (installed, _) = crate::games::f1_manager_24::addons::Store::new(root).read();
    let listed = saves.map(super::list).unwrap_or_default();
    let listed = typed(root, listed);
    let mut out = Careers {
        unread: saves.is_none_or(|dir| std::fs::read_dir(dir).is_err()),
        ..Careers::default()
    };
    for a in &installed {
        let mut types: Vec<AddonCareer> = records(&a.dir)
            .into_iter()
            .map(|(key, name, year)| {
                let id = format!("{}/{key}", a.manifest.id);
                AddonCareer {
                    saves: listed
                        .iter()
                        .filter(|l| l.career.as_ref().is_some_and(|c| c.id == id))
                        .map(|l| l.name.clone())
                        .collect(),
                    id,
                    name,
                    year,
                }
            })
            .collect();
        types.sort_by_key(|t| t.year);
        if !types.is_empty() {
            out.of_addon.insert(a.manifest.id.clone(), types);
        }
    }
    for l in &listed {
        let Some(c) = l.career.as_ref().filter(|c| !c.is_stock()) else {
            continue;
        };
        let Some(addon) = c
            .addon
            .as_deref()
            .or_else(|| c.id.split_once('/').map(|(a, _)| a))
        else {
            continue;
        };
        let have = installed.iter().find(|a| a.manifest.id == addon);
        // A career moved into the game's own season names no addon that could be installed.
        if have.is_some_and(|a| a.enabled) || c.id == advance::season_id(advance::STOCK_YEAR) {
            continue;
        }
        out.warnings.push(CareerWarning {
            save: l.name.clone(),
            career: c.name.clone(),
            addon: addon.to_owned(),
            addon_name: have.map_or_else(|| addon.to_owned(), |a| a.manifest.name.clone()),
            installed: have.is_some(),
        });
    }
    out
}

/// Whether an addon that is on adds a season career type.
pub(crate) fn season_on(root: &Path) -> bool {
    let store = crate::games::f1_manager_24::addons::Store::new(root);
    !store.vanilla_active() && store.on().iter().any(|a| !records(&a.dir).is_empty())
}

/// The season addons already said to have no career, in the game's data folder.
const HINTED: &str = "season-hints.json";

/// A season addon that is on with no career of the player's in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NoCareer {
    pub season: String,
    /// Some of its pak sets are mounted only for its careers, so its cars load in a start made after one is saved.
    pub restart: bool,
}

/// The season addons that are on with no career in `saves` and weren't said to before: each once, until it gets a
/// career or is turned off. None while the saves can't be read.
pub(crate) fn seasons_to_hint(root: &Path, saves: &Path) -> Vec<NoCareer> {
    let careers = careers_in(root, Some(saves));
    if careers.unread {
        return Vec::new();
    }
    let store = crate::games::f1_manager_24::addons::Store::new(root);
    let on = match store.vanilla_active() {
        true => Vec::new(),
        false => store.on(),
    };
    let without: Vec<_> = on
        .iter()
        .filter(|a| {
            careers
                .of_addon
                .get(&a.manifest.id)
                .is_some_and(|types| types.iter().all(|t| t.saves.is_empty()))
        })
        .collect();
    let path = store.dir.join(HINTED);
    let said: Vec<String> = crate::read_json(&path).unwrap_or_default();
    let ids: Vec<String> = without.iter().map(|a| a.manifest.id.clone()).collect();
    if ids != said
        && let Ok(json) = serde_json::to_vec(&ids)
    {
        std::fs::create_dir_all(&store.dir)
            .and_then(|()| std::fs::write(&path, json))
            .ok();
    }
    without
        .into_iter()
        .filter(|a| !said.contains(&a.manifest.id))
        .map(|a| NoCareer {
            season: a.manifest.name.clone(),
            restart: a.manifest.paks.iter().any(|p| p.when.contains_key("career")),
        })
        .collect()
}

/// The `career` records of the addon in `dir`: key, name and year.
fn records(dir: &Path) -> Vec<(String, String, Option<i64>)> {
    let mut out = Vec::new();
    for (rel, path) in crate::games::f1_manager_24::build::ui::files_under(
        &dir.join(crate::games::f1_manager_24::build::records::DIR),
    ) {
        if rel.contains('/') || !rel.to_ascii_lowercase().ends_with(".json") {
            continue;
        }
        let Ok(doc) = crate::read_json::<serde_json::Value>(&path) else {
            continue;
        };
        for r in doc
            .get("records")
            .and_then(|r| r.as_array())
            .into_iter()
            .flatten()
        {
            if r.get("registry").and_then(|v| v.as_str()) != Some("career") {
                continue;
            }
            let (Some(key), data) = (r.get("key").and_then(|v| v.as_str()), r.get("data")) else {
                continue;
            };
            let name = data
                .and_then(|d| d.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or(key);
            out.push((
                key.to_owned(),
                name.to_owned(),
                data.and_then(|d| d.get("year")).and_then(|v| v.as_i64()),
            ));
        }
    }
    out
}

#[cfg(test)]
pub(crate) fn stamp_marker(conn: &Connection) {
    let rows = [
        ("career", "s.season/2021".to_owned()),
        ("addon", "s.season".to_owned()),
        ("version", "1.0.0".to_owned()),
        ("year", "2021".to_owned()),
        ("name", "2021 Season".to_owned()),
    ];
    careers::stamp(conn, &rows).unwrap();
}
