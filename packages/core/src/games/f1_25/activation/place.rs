use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use md5::{Digest as _, Md5};
use swofty_formats::bxml::Document;
use swofty_formats::erp::{Entry, ErpFile, Packer, Resource, ZSTD_LEVEL};
use swofty_formats::gvdb::{Gvdb, Record};
use swofty_formats::hash::fnv1a64;
use swofty_formats::pkg::{Node, Pkg, is_pkg};

use super::ailine::{self, Spacing};
use super::collision;
use super::grid;
use super::instances;
use super::limits;
use super::season_ai::{self, LATER_AI, SeasonAi, Shape};
use super::tile_mend;
use crate::content::track_package::TrackPackage;
use crate::parallel::in_parallel;
use crate::tools::archive::safe_component;
use crate::{Error, Result, io_err};

pub const ASSET_ROOT: &str = "2025_asset_groups";
pub const SLOT_DIR: &str = "ui_package/texture_arrays/invitational_events/event_images";
pub const SLOTS: &[&str] = &[
    "invitational_image_4",
    "invitational_image_10",
    "invitational_image_13",
    "invitational_image_14",
    "invitational_image_15",
    "invitational_image_16",
    "invitational_image_17",
    "invitational_image_18",
];
const EAID: &str = "eaid://";
const PLACEMENT_VERSION: u32 = 5;
/// Changes what a season's own pace writes, so only placements with a season's cars are placed again.
const SEASON_AI_VERSION: u32 = 2;
const GRID_WORLD: &str = "f1_26_myteam";
/// The stock track whose AI tables stand in where a track has none.
const LINE_TRACK: &str = "silverstone";
/// The AI tables a car can't race without: one with none of them faults as its session starts.
const LINE_TABLES: [&str; 5] = ["acpd", "brpd", "copd", "crpd", "thpd"];

pub const WORLD_FALLBACKS: &[(&str, &[&str])] = &[
    ("f1", &["f1_26", "f1_myteam"]),
    ("f1_myteam", &["f1"]),
    ("classic", &["f1", "f1_26"]),
    ("f1_story", &["f1"]),
    ("f1_previous_story", &["f1_story", "f1"]),
    ("f1_previous_myteam", &["f1_myteam", "f1"]),
    ("f2", &["f1"]),
    ("f2_previous", &["f2", "f1"]),
    ("f1_26", &["f1"]),
    ("f1_26_myteam", &["f1_26", "f1_myteam", "f1"]),
    ("f2_26", &["f2", "f1_26", "f1"]),
];

pub fn slot_file(slot: &str) -> String {
    format!("{ASSET_ROOT}/{SLOT_DIR}/{slot}.erp")
}

pub fn slot_asset_group(slot: &str) -> String {
    format!("asset_groups/{SLOT_DIR}/{slot}.assetgroup")
}

pub fn slot_asset_root() -> String {
    format!("asset_groups/{SLOT_DIR}/")
}

pub fn track_file(code: &str) -> String {
    format!("{ASSET_ROOT}/environment_package/tracks/{code}/{code}.erp")
}

/// The archive every stock track has and no added track writes: the stock tracks have no `<code>.erp`.
pub fn stock_track_file(code: &str) -> String {
    format!("{ASSET_ROOT}/environment_package/tracks/{code}/{code}_common.erp")
}

pub fn track_group(code: &str, rel: &str) -> String {
    format!("asset_groups/environment_package/tracks/{code}/{rel}.assetgroup")
}

pub fn track_groups<'a>(code: &str, names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let prefix = format!("{EAID}environment_package/tracks/{code}/");
    let mut worlds = BTreeSet::new();
    let mut garages = BTreeSet::new();
    let mut ai = BTreeSet::new();
    for name in names {
        let Some(rest) = name.strip_prefix(&prefix) else {
            continue;
        };
        let rest = rest.split('?').next().unwrap_or(rest);
        if let Some(v) = rest
            .strip_prefix("wep/")
            .and_then(|w| w.strip_prefix(code))
            .and_then(|w| w.strip_prefix('_'))
            .and_then(|w| w.strip_suffix(".wep"))
        {
            worlds.insert(format!("wep/{code}_{v}"));
        } else if let Some(n) = rest
            .strip_prefix("probes/probes_garage_")
            .and_then(|p| p.strip_suffix(".shprobes"))
        {
            garages.insert(format!("probes/probes_garage_{n}"));
        } else if let Some([package, team, _]) = rest
            .strip_prefix("ai/")
            .map(|a| a.splitn(3, '/').collect::<Vec<_>>())
            .as_deref()
        {
            ai.insert(format!("ai/{package}/{team}/{team}"));
        }
    }
    let template = [
        format!("bake/{code}_ao.bake"),
        format!("bake/{code}_light_list.bake"),
        format!("bake/{code}_radiance.bake"),
        "probes/config.ddgi".into(),
        "probes/key_2019".into(),
    ];
    std::iter::once(code.to_owned())
        .chain(worlds)
        .chain(template)
        .chain(garages)
        .chain(ai)
        .map(|rel| track_group(code, &rel))
        .collect()
}

pub fn mip_dir(code: &str) -> String {
    format!("environment_package/tracks/{code}/mipmaps")
}

fn world_eaid(code: &str, variant: &str) -> String {
    format!("{EAID}environment_package/tracks/{code}/wep/{code}_{variant}.wep")
}

fn world_variant<'a>(code: &str, eaid: &'a str) -> Option<&'a str> {
    let prefix = format!("{EAID}environment_package/tracks/{code}/wep/{code}_");
    eaid.strip_prefix(&prefix)?.strip_suffix(".wep")
}

const FILENAME: &str = "[FILENAME]";
pub const TRACK_LAYERS: &str = "track_data.track_layers";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LayerWorld {
    pub group: String,
    pub eri: String,
    pub cars: u32,
}

impl LayerWorld {
    pub fn new(group: &str, eri: &str) -> Option<Self> {
        let group_ok = group.starts_with("asset_groups/") && group.ends_with(".assetgroup");
        let eri_ok = eri.starts_with(EAID) && eri.ends_with(".wep") && !eri.contains('?');
        let stock = std::iter::once("common")
            .chain(WORLD_FALLBACKS.iter().map(|(v, _)| *v))
            .any(|v| eri == world_eaid(FILENAME, v));
        (group_ok && eri_ok && !stock && group.contains(FILENAME) && eri.contains(FILENAME)).then(|| Self {
            group: group.to_owned(),
            eri: eri.to_owned(),
            cars: 0,
        })
    }

    pub fn group(&self, code: &str) -> String {
        self.group.replace(FILENAME, code)
    }

    pub fn eri(&self, code: &str) -> String {
        self.eri.replace(FILENAME, code)
    }

    fn label(&self, code: &str) -> String {
        let eri = self.eri(code);
        eri[EAID.len()..eri.len() - ".wep".len()].to_owned()
    }

    fn name(&self, code: &str) -> String {
        let label = self.label(code);
        label.rsplit('/').next().unwrap_or(&label).to_owned()
    }
}

const GAME_SETUP_MODES: &str = "game_setup.game_setup_modes";
const ENTRANT_SETUP_MODES: &str = "entrants.entrant_setup_modes";

fn rows_by_label(db: &Gvdb, table: &str, row: &str) -> BTreeMap<String, String> {
    let n = db.instance_count(table, row).unwrap_or(0);
    (0..n)
        .filter_map(|i| {
            let at = format!("{table}.{row}_{i}");
            Some((db.get_text(&format!("{at}._metadata_"))?, at))
        })
        .collect()
}

fn list_items(value: &str) -> impl Iterator<Item = &str> {
    value.split(',').map(str::trim).filter(|v| !v.is_empty())
}

fn setup_mode_cars(db: &Gvdb) -> BTreeMap<String, u32> {
    let entrant = rows_by_label(db, ENTRANT_SETUP_MODES, "entrant_setup_mode");
    rows_by_label(db, GAME_SETUP_MODES, "game_setup_mode")
        .into_iter()
        .map(|(label, at)| {
            let modes = db
                .get_text(&format!("{at}.entrant_setup_modes"))
                .unwrap_or_default();
            let cars = list_items(&modes)
                .filter_map(|m| db.get_text(&format!("{}.max_entrants", entrant.get(m)?)))
                .filter_map(|v| v.trim().parse::<i64>().ok())
                .filter(|n| *n > 0)
                .max()
                .map_or(0, |n| n.min(u32::MAX as i64) as u32);
            (label, cars)
        })
        .collect()
}

pub fn layer_worlds(db: &Gvdb) -> Vec<LayerWorld> {
    let n = db.instance_count(TRACK_LAYERS, "TrackLayer").unwrap_or(0);
    let mode_cars = setup_mode_cars(db);
    let mut worlds: BTreeMap<(String, String), u32> = BTreeMap::new();
    for i in 0..n {
        let text = |f: &str| db.get_text(&format!("{TRACK_LAYERS}.TrackLayer_{i}.{f}"));
        let Some(world) = text("worldAssetGroup")
            .zip(text("worldEri"))
            .and_then(|(group, eri)| LayerWorld::new(&group, &eri))
        else {
            continue;
        };
        let modes = text("game_setup_modes").unwrap_or_default();
        let cars = list_items(&modes)
            .filter_map(|m| mode_cars.get(m).copied())
            .max()
            .unwrap_or(0);
        let most = worlds.entry((world.group, world.eri)).or_default();
        *most = (*most).max(cars);
    }
    worlds
        .into_iter()
        .map(|((group, eri), cars)| LayerWorld { group, eri, cars })
        .collect()
}

pub fn room_for(worlds: &[LayerWorld], grid: u32) -> u32 {
    worlds.iter().map(|w| w.cars).fold(grid, u32::max)
}

pub fn missing_worlds(worlds: &[LayerWorld], code: &str, provided: impl Fn(&str) -> bool) -> Vec<LayerWorld> {
    worlds
        .iter()
        .filter(|w| !provided(&w.group(code)))
        .cloned()
        .collect()
}

pub const AI_ASSET_DATA: &str = "ai.asset_data.";
/// The AI folder of the game's own 2025 cars, which every track ships.
pub const STOCK_AI: &str = "f1_2025_vehicle_package";
/// The stock team whose AI data stands in for a team of an addon's own AI folder that the game has no team of
/// (SWOFTY 2011-2013's Caterham, Marussia and HRT, which the seasons build from Lotus's).
pub const STAND_IN_TEAM: &str = "lotus";
const VEHICLE_PACKAGES: &str = "entrants.vehicles.vehicle_packages";
const TRACK_ROWS: &str = "tracks.Track";
const DIFFICULTIES: &str = "ai_track_difficulties";

/// An AI team whose per-track data a track may lack: the build copies the track's `from_package/from` folder for
/// it, else its `from_package/or` folder.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct AiTeam {
    pub package: String,
    pub team: String,
    pub from_package: String,
    pub from: String,
    pub or: Option<String>,
}

impl AiTeam {
    pub fn group(&self, code: &str) -> String {
        track_group(code, &format!("ai/{0}/{1}/{1}", self.package, self.team))
    }
}

/// The AI teams a track may lack data for, read from the built `db`: each team an `add-row` copy `(from, row)`
/// added to an `ai.asset_data` table, standing in with the team its row copies, and each team of an addon's own AI
/// folder ([`own_ai_folders`]), standing in with the track's stock 2025 data of the team its row copies, else of
/// the stock team of its name, else of [`STAND_IN_TEAM`].
pub fn ai_teams<'a>(
    db: &Gvdb,
    stock: &Gvdb,
    copies: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<AiTeam> {
    let label = |row: &str| {
        db.get_text(&format!("{row}._metadata_"))
            .map(|l| l.trim().to_owned())
    };
    let package_of = |row: &str| Some(row.strip_prefix(AI_ASSET_DATA)?.split('.').next()?.to_owned());
    let copied: Vec<AiTeam> = copies
        .into_iter()
        .filter_map(|(from, row)| {
            let package = package_of(row)?;
            Some(AiTeam {
                from_package: package_of(from).unwrap_or_else(|| package.clone()),
                package,
                team: label(row)?,
                from: label(from)?,
                or: None,
            })
        })
        .filter(|t| !t.team.is_empty() && t.team != t.from)
        .collect();
    let mut teams = BTreeSet::new();
    let own = own_ai_folders(db, stock);
    for folder in &own {
        let table = format!("{AI_ASSET_DATA}{folder}");
        for i in 0..db.instance_count(&table, "asset_data").unwrap_or(0) {
            let Some(team) = label(&format!("{table}.asset_data_{i}")).filter(|t| !t.is_empty()) else {
                continue;
            };
            let from = copied
                .iter()
                .find(|t| t.package == *folder && t.team == team)
                .map_or_else(|| team.clone(), |t| t.from.clone());
            teams.insert(AiTeam {
                package: folder.clone(),
                or: (from != STAND_IN_TEAM).then(|| STAND_IN_TEAM.to_owned()),
                team,
                from_package: STOCK_AI.to_owned(),
                from,
            });
        }
    }
    teams.extend(copied.into_iter().filter(|t| !own.contains(&t.package)));
    teams.into_iter().collect()
}

/// The build log's lines for a placement's `ai_aliases`: one per AI folder, naming the teams that take another
/// team's data.
pub fn ai_alias_lines(aliases: &BTreeMap<String, String>) -> Vec<String> {
    let mut by: BTreeMap<(&str, &str), Vec<(&str, &str)>> = BTreeMap::new();
    for (team, to) in aliases {
        let (Some((package, team)), Some((from_package, from))) = (team.split_once('/'), to.split_once('/'))
        else {
            continue;
        };
        by.entry((package, from_package)).or_default().push((team, from));
    }
    by.into_iter()
        .map(|((package, from_package), teams)| match teams.as_slice() {
            [(team, from)] => {
                format!("AI data for {package}/{team} stands in with the track's {from_package}/{from}")
            }
            _ => {
                let mut donors: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
                for (team, from) in teams.iter().filter(|(t, f)| t != f) {
                    donors.entry(from).or_default().push(team);
                }
                let taken: Vec<String> = donors
                    .into_iter()
                    .map(|(from, teams)| format!("{} with {from}'s", teams.join(", ")))
                    .collect();
                let rest = match taken.is_empty() {
                    true => String::new(),
                    false => format!("; {}", taken.join("; ")),
                };
                format!(
                    "AI data for {} teams of {package} stands in with the track's {from_package} data of the team of the \
                     same name{rest}",
                    teams.len()
                )
            }
        })
        .collect()
}

/// The build log's lines for a placement's `ai_scaled`: one per AI folder, naming the reference track.
pub fn ai_scaled_lines(scaled: &BTreeMap<String, String>) -> Vec<String> {
    let mut by: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for (team, track) in scaled {
        if let Some((package, _)) = team.split_once('/') {
            *by.entry((package, track)).or_default() += 1;
        }
    }
    by.into_iter()
        .map(|((package, track), n)| {
            format!(
                "AI data for {n} team(s) of {package} takes the season's own pace, scaled from its {track} data"
            )
        })
        .collect()
}

fn ai_folders(db: &Gvdb) -> BTreeSet<String> {
    (0..db
        .instance_count(VEHICLE_PACKAGES, "vehicle_package")
        .unwrap_or(0))
        .filter_map(|i| {
            db.get_text(&format!(
                "{VEHICLE_PACKAGES}.vehicle_package_{i}.ai_package_folder"
            ))
        })
        .map(|f| f.trim().to_owned())
        .filter(|f| !f.is_empty())
        .collect()
}

/// The AI folders the built `db`'s vehicle packages name that the game's own `stock` database doesn't: an addon's
/// own folder, which has data only at the tracks the addon ships it for.
pub fn own_ai_folders(db: &Gvdb, stock: &Gvdb) -> BTreeSet<String> {
    let stock = ai_folders(stock);
    ai_folders(db)
        .into_iter()
        .filter(|f| !stock.contains(f))
        .collect()
}

/// Gives the track rows of `codes` the `ai_track_difficulties` of each of `folders` they lack, copied from the
/// row's own stock 2025 ones: a row the build adds is cloned from a stock track before any addon gives the stock
/// tracks values for its own folder. Returns each `(code, folder)` given values.
pub fn difficulty_stand_ins(
    db: &mut Gvdb,
    folders: &BTreeSet<String>,
    codes: &[&str],
) -> Vec<(String, String)> {
    let prefix = format!("{DIFFICULTIES}.{STOCK_AI}.");
    let fields: Vec<String> = super::db::Registry::builtin()
        .track
        .schema
        .fields
        .iter()
        .filter_map(|f| f.strip_prefix(&prefix).map(str::to_owned))
        .collect();
    let at: std::collections::HashMap<u64, usize> =
        db.records.iter().enumerate().map(|(i, r)| (r.key, i)).collect();
    let (container, row) = TRACK_ROWS.rsplit_once('.').expect("table path");
    let mut added = Vec::new();
    let mut given = Vec::new();
    for i in 0..db.instance_count(container, row).unwrap_or(0) {
        let Some(&j) = at.get(&fnv1a64(format!("{TRACK_ROWS}_{i}._metadata_"))) else {
            continue;
        };
        let code = db.records[j].text().trim().to_owned();
        if !codes.contains(&code.as_str()) {
            continue;
        }
        for folder in folders {
            let key = |f: &str, field: &str| fnv1a64(format!("{TRACK_ROWS}_{i}.{DIFFICULTIES}.{f}.{field}"));
            let before = added.len();
            for field in &fields {
                if at.contains_key(&key(folder, field)) {
                    continue;
                }
                if let Some(&s) = at.get(&key(STOCK_AI, field)) {
                    added.push(Record {
                        key: key(folder, field),
                        tag: db.records[s].tag,
                        value: db.records[s].value.clone(),
                    });
                }
            }
            if added.len() > before && !given.iter().any(|(c, f)| *c == code && f == folder) {
                given.push((code.clone(), folder.clone()));
            }
        }
    }
    db.records.extend(added);
    given
}

pub struct PlaceInput<'a> {
    pub pkg: &'a TrackPackage,
    pub dir: &'a Path,
    pub game: &'a Path,
    pub slot: Option<(&'a str, &'a Path)>,
    pub cars: u32,
    pub worlds: &'a [LayerWorld],
    pub ai_teams: &'a [AiTeam],
    pub season_ai: &'a [SeasonAi],
    pub split_ai: bool,
    pub shared_ai: &'a BTreeSet<String>,
    pub ai_copies: &'a [AiCopy],
    /// By team, the game archives at [`stock_line_archive`].
    pub stock_lines: &'a BTreeMap<String, PathBuf>,
    /// Whether collision tiles the game would read wrong are mended.
    pub mend_tiles: bool,
    /// Fails when the player cancelled the build.
    pub cancel: &'a (dyn Fn() -> Result<()> + Sync),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Placement {
    pub dir: PathBuf,
    pub archive: String,
    pub groups: Vec<String>,
    pub ai_files: BTreeMap<String, String>,
    pub replaced: BTreeMap<String, PathBuf>,
    pub added: BTreeMap<String, PathBuf>,
    pub aliases: BTreeMap<String, String>,
    pub ai_aliases: BTreeMap<String, String>,
    /// The season teams whose stand-in AI data was given the season's own pace, each with the reference
    /// track it was scaled from.
    pub ai_scaled: BTreeMap<String, String>,
    pub mips: usize,
    pub grid: Option<grid::Extension>,
    pub repaired: Vec<String>,
    pub spaced: Vec<String>,
    /// The collision tiles that were mended.
    pub mended: Vec<String>,
    pub notes: Vec<String>,
    /// The lap length in metres along the AI racing line's track route, when the archive has one.
    pub lap_metres: Option<f32>,
}

fn alias_world(
    file: &ErpFile,
    world: &Resource,
    graph: &Resource,
    eaid: String,
    name: String,
    packer: &Packer,
) -> Result<[Resource; 2]> {
    let mut graph = file.load(graph)?;
    graph.name = format!("{eaid}?event_graph");
    let mut world = file.load(world)?;
    let data = world.fragments[0].data()?;
    let mut pkg = Pkg::parse(&data)?;
    let root = pkg
        .root
        .as_obj_mut()
        .ok_or_else(|| Error::Map(format!("{}: world root is not an object", world.name)))?;
    for (key, value) in [("name", name), ("event_graph", graph.name.clone())] {
        match root.get_mut(key).and_then(Node::as_val_mut) {
            Some(v) if v.as_str().is_some() => v.set_str(value),
            _ => return Err(Error::Map(format!("{}: world has no {key} string", world.name))),
        }
    }
    set_data(packer, &mut world, 0, &pkg.to_bytes()?)?;
    world.name = eaid;
    Ok([world, graph])
}

fn ai_folder<'a>(code: &str, name: &'a str) -> Option<&'a str> {
    let rest = name.strip_prefix(&format!("{EAID}environment_package/tracks/{code}/ai/"))?;
    let rest = rest.split('?').next()?;
    let (package, tail) = rest.split_once('/')?;
    let (team, _) = tail.split_once('/')?;
    (safe_component(package) && safe_component(team)).then(|| &rest[..package.len() + 1 + team.len()])
}

fn ai_file(code: &str, folder: &str) -> String {
    let team = folder.rsplit('/').next().unwrap_or(folder);
    format!("{ASSET_ROOT}/environment_package/tracks/{code}/ai/{folder}/{team}.erp")
}

/// The game's own AI archive of `team` that [`PlaceInput::stock_lines`] names.
pub fn stock_line_archive(team: &str) -> String {
    ai_file(LINE_TRACK, &format!("{STOCK_AI}/{team}"))
}

/// A resource the build's ops copy from a game archive into one of a track's AI folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiCopy {
    pub archive: PathBuf,
    pub resource: String,
    pub name: String,
}

/// The prefix of every AI resource of the track `code`.
pub fn ai_root(code: &str) -> String {
    format!("{EAID}environment_package/tracks/{code}/ai/")
}

pub fn ai_file_of<'a>(code: &str, files: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    files.get(ai_folder(code, name)?).map(String::as_str)
}

pub fn group_erp<'a>(files: &'a BTreeMap<String, String>, archive: &'a str, group: &str) -> &'a str {
    group
        .strip_prefix("asset_groups/")
        .and_then(|g| g.strip_suffix(".assetgroup"))
        .map(|g| format!("{ASSET_ROOT}/{g}.erp"))
        .and_then(|own| files.values().find(|rel| **rel == own))
        .map_or(archive, String::as_str)
}

fn ai_folders_under<'a>(
    code: &str,
    root: &str,
    paths: impl IntoIterator<Item = &'a str>,
) -> BTreeSet<String> {
    let prefix = format!("{root}/environment_package/tracks/{code}/ai/").to_ascii_lowercase();
    paths
        .into_iter()
        .filter_map(|path| {
            let path = path.to_ascii_lowercase();
            let mut parts = path.strip_prefix(&prefix)?.splitn(3, '/');
            let (package, team) = (parts.next()?, parts.next()?);
            parts.next()?;
            Some(format!("{package}/{team}"))
        })
        .collect()
}

pub fn shared_ai<'a>(
    code: &str,
    groups: impl IntoIterator<Item = &'a str>,
    puts: impl IntoIterator<Item = &'a str>,
) -> BTreeSet<String> {
    let mut out = ai_folders_under(code, "asset_groups", groups);
    out.extend(ai_folders_under(code, ASSET_ROOT, puts));
    out
}

fn write_split(
    file: &ErpFile,
    entries: Vec<Entry<'_>>,
    code: &str,
    files: &BTreeMap<String, String>,
    out: &Path,
    archive: &str,
) -> Result<Vec<String>> {
    let mut rest = Vec::new();
    let mut teams: BTreeMap<&str, Vec<Entry<'_>>> = BTreeMap::new();
    for entry in entries {
        let name = match &entry {
            Entry::Copy(r) => &r.name,
            Entry::Owned(r) => &r.name,
        };
        match ai_file_of(code, files, name) {
            Some(rel) => teams.entry(rel).or_default().push(entry),
            None => rest.push(entry),
        }
    }
    let written = teams.keys().map(|rel| (*rel).to_owned()).collect();
    for (rel, entries) in std::iter::once((archive, rest)).chain(teams) {
        let path = out.join(rel);
        let dir = path.parent().expect("has parent");
        std::fs::create_dir_all(dir).map_err(io_err(dir))?;
        file.write(entries, &path)?;
    }
    Ok(written)
}

pub fn split_archive(
    source: &Path,
    code: &str,
    files: &BTreeMap<String, String>,
    out: &Path,
    archive: &str,
) -> Result<Vec<String>> {
    let file = ErpFile::open(source)?;
    if !file
        .erp
        .resources
        .iter()
        .any(|r| ai_file_of(code, files, &r.name).is_some())
    {
        return Ok(Vec::new());
    }
    let entries = file.erp.resources.iter().map(Entry::Copy).collect();
    write_split(&file, entries, code, files, out, archive)
}

/// The lap length along the racing line of the track's main AI spline, before anything is placed: the
/// season's AI pace needs it to read the track's own speeds.
fn main_lap_metres(file: &ErpFile, code: &str) -> Option<f32> {
    let end = format!("/{code}_ai_track.aispline");
    let r = file
        .erp
        .resources
        .iter()
        .find(|r| r.kind() == "AISplineData" && r.name.ends_with(&end))?;
    let data = file.load(r).ok()?.fragments.first()?.data().ok()?;
    limits::lap_metres(&Document::parse(&data).ok()?)
}

fn ai_dir(code: &str, package: &str, team: &str) -> String {
    format!("{EAID}environment_package/tracks/{code}/ai/{package}/{team}/")
}

fn rename_strings(node: &mut Node, from: &str, to: &str) -> usize {
    match node {
        Node::Val(v) if v.as_str() == Some(from) => {
            v.set_str(to);
            1
        }
        Node::Obj(o) => o.items.iter_mut().map(|(_, n)| rename_strings(n, from, to)).sum(),
        Node::Arr(a) => a.items.iter_mut().map(|n| rename_strings(n, from, to)).sum(),
        _ => 0,
    }
}

/// The AI data `team` takes from the track's `package` folder of the team `from`, renamed to its own.
fn team_stand_ins(
    donors: &Donors,
    team: &AiTeam,
    package: &str,
    from: &str,
    packer: &Packer,
) -> Result<Vec<Resource>> {
    let code = donors.code;
    donors
        .folder(package, from)
        .map(|r| ai_stand_in(r?, code, team, package, from, packer))
        .collect()
}

fn ai_stand_in(
    mut res: Resource,
    code: &str,
    team: &AiTeam,
    package: &str,
    from: &str,
    packer: &Packer,
) -> Result<Resource> {
    let (src, dst) = (
        ai_dir(code, package, from),
        ai_dir(code, &team.package, &team.team),
    );
    let rest = res.name.strip_prefix(&src).unwrap_or(&res.name);
    let rest = match rest.strip_prefix(from) {
        Some(ext) if ext.starts_with('.') => format!("{}{ext}", team.team),
        _ => rest.to_owned(),
    };
    if let Some(data) = renamed_pkg(&res, from, &team.team) {
        let mut copy = res.clone();
        if set_data(packer, &mut copy, 0, &data).is_ok() {
            res = copy;
        }
    }
    res.name = format!("{dst}{rest}");
    Ok(res)
}

/// The AI data the track's archive doesn't hold that its stand-ins need too: what the build's ops copy into its
/// AI folders from the game, and the game's own line tables for a folder stand-ins are made from that has none.
fn brought_in(file: &ErpFile, input: &PlaceInput, notes: &mut Vec<String>) -> Vec<Resource> {
    let code = &input.pkg.track_code;
    if input.ai_teams.is_empty() {
        return Vec::new();
    }
    let mut archives: BTreeMap<&Path, Vec<&AiCopy>> = BTreeMap::new();
    for copy in input.ai_copies {
        archives.entry(&copy.archive).or_default().push(copy);
    }
    let mut out = BTreeMap::new();
    for (path, copies) in archives {
        let source = ErpFile::open(path).ok();
        let by_name: BTreeMap<&str, &Resource> = source
            .iter()
            .flat_map(|s| &s.erp.resources)
            .map(|r| (r.name.as_str(), r))
            .collect();
        for copy in copies {
            let found = by_name.get(copy.resource.as_str());
            match source.as_ref().zip(found).and_then(|(s, r)| s.load(r).ok()) {
                Some(mut res) => {
                    res.name = copy.name.clone();
                    out.insert(copy.name.clone(), res);
                }
                None => notes.push(format!(
                    "{} could not be read for its AI stand-ins",
                    copy.resource
                )),
            }
        }
    }
    let names = || file.erp.resources.iter().map(|r| &r.name).chain(out.keys());
    let held = |dir: &str| names().any(|n| n.starts_with(dir));
    let lined = |dir: &str| names().any(|n| n.starts_with(dir) && n.ends_with(".acpd"));
    let mut lacking = BTreeSet::new();
    for team in input.ai_teams {
        if held(&ai_dir(code, &team.package, &team.team)) {
            continue;
        }
        let own = || std::iter::once(&team.from).chain(&team.or).map(String::as_str);
        let from = own()
            .find(|from| held(&ai_dir(code, &team.from_package, from)))
            .unwrap_or(&team.from);
        if !lined(&ai_dir(code, &team.from_package, from)) {
            lacking.insert((team.from_package.as_str(), from));
        }
        let later = input
            .season_ai
            .iter()
            .any(|s| s.package == team.package && s.team == team.team && !s.later.is_empty());
        if later {
            for from in own().chain(season_ai::STOCK_TEAMS.iter().copied()) {
                let dir = ai_dir(code, LATER_AI, from);
                if held(&dir) && !lined(&dir) {
                    lacking.insert((LATER_AI, from));
                }
            }
        }
    }
    for (package, team) in lacking {
        let stock = [team, STAND_IN_TEAM]
            .into_iter()
            .find_map(|t| Some((t, ErpFile::open(input.stock_lines.get(t)?).ok()?)));
        let mut added = false;
        if let Some((from, source)) = stock {
            let src = ai_dir(LINE_TRACK, STOCK_AI, from);
            for ext in LINE_TABLES {
                let to = format!("{}{team}.{ext}", ai_dir(code, package, team));
                if file.erp.resources.iter().any(|r| r.name == to) {
                    continue;
                }
                let name = format!("{src}{from}.{ext}");
                let found = source.erp.resources.iter().find(|r| r.name == name);
                let Some(mut res) = found.and_then(|r| source.load(r).ok()) else {
                    continue;
                };
                res.name = to;
                out.entry(res.name.clone()).or_insert(res);
                added = true;
            }
        }
        if added {
            notes.push(format!(
                "it has no AI lines for {package}/{team}; the game's {LINE_TRACK} ones stand in"
            ));
        } else if !input.stock_lines.is_empty() {
            notes.push(format!(
                "it has no AI lines for {package}/{team}; a session there with that car crashes"
            ));
        }
    }
    out.into_values().collect()
}

fn renamed_pkg(res: &Resource, from: &str, to: &str) -> Option<Vec<u8>> {
    if from == to {
        return None;
    }
    let data = res.fragments.first()?.data().ok()?;
    if !is_pkg(&data) {
        return None;
    }
    let mut pkg = Pkg::parse(&data).ok()?;
    if rename_strings(&mut pkg.root, from, to) == 0 {
        return None;
    }
    pkg.to_bytes().ok()
}

fn set_data(packer: &Packer, res: &mut Resource, index: usize, data: &[u8]) -> Result<()> {
    crate::erp::pack::set_fragment_at(packer, res, index, data, ZSTD_LEVEL)
}

pub fn shipped_name(path: &str) -> String {
    let hex = crate::game_folder::baseline::hex(&Md5::digest(path.as_bytes()));
    let base = path.rsplit('/').next().unwrap_or(path);
    format!("{}_{base}", &hex[..12])
}

fn repoint_mips(
    file: &ErpFile,
    res: &Resource,
    code: &str,
    shipped: &BTreeSet<String>,
    packer: &Packer,
) -> Result<Option<(Resource, String)>> {
    if res.kind() != "GfxSurfaceRes" || res.fragments.len() < 3 {
        return Ok(None);
    }
    let mut loaded = file.load(res)?;
    let data = loaded.fragments[2].data()?;
    let Some(&len) = data.first() else {
        return Ok(None);
    };
    let len = len as usize;
    if len == 0 || data.len() < 1 + len {
        return Ok(None);
    }
    let path = String::from_utf8_lossy(&data[1..1 + len])
        .trim_end_matches('\0')
        .to_owned();
    let base = path.rsplit('/').next().unwrap_or(&path).to_owned();
    let name = if shipped.contains(&base) {
        base
    } else {
        let hashed = shipped_name(&path);
        if !shipped.contains(&hashed) {
            return Ok(None);
        }
        hashed
    };
    let target = format!("{}/{name}", mip_dir(code));
    let nul = data[1..1 + len].ends_with(&[0]);
    let mut text = target.into_bytes();
    if nul {
        text.push(0);
    }
    if text.len() > u8::MAX as usize {
        return Err(Error::Map(format!("{}: mip path is too long", res.name)));
    }
    let mut out = Vec::with_capacity(data.len() + text.len());
    out.push(text.len() as u8);
    out.extend_from_slice(&text);
    out.extend_from_slice(&data[1 + len..]);
    set_data(packer, &mut loaded, 2, &out)?;
    Ok(Some((loaded, name)))
}

fn stamp(input: &PlaceInput) -> Result<String> {
    let erp = input.dir.join(&input.pkg.erp);
    let meta = std::fs::metadata(&erp).map_err(io_err(&erp))?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let slot = match input.slot {
        Some((name, original)) => format!("{name}|{}", crate::game_folder::baseline::sha256_file(original)?),
        None => "natural".into(),
    };
    let manifest = serde_json::to_vec(input.pkg).expect("serialisable");
    let mut h = <sha2::Sha256 as sha2::Digest>::new();
    sha2::Digest::update(&mut h, &manifest);
    sha2::Digest::update(
        &mut h,
        format!(
            "{}|{}|{mtime}|{slot}|{PLACEMENT_VERSION}|{}",
            erp.display(),
            meta.len(),
            input.cars
        ),
    );
    // The archive in the other folder may have its frames packed again.
    if crate::build::frames::off() {
        sha2::Digest::update(&mut h, "|frames as they are");
    }
    for w in input.worlds {
        sha2::Digest::update(&mut h, format!("|{}|{}", w.group, w.eri));
    }
    sha2::Digest::update(&mut h, format!("|split:{}|{:?}", input.split_ai, input.shared_ai));
    for t in input.ai_teams {
        sha2::Digest::update(
            &mut h,
            format!(
                "|ai:{}/{}<{}/{}|{:?}",
                t.package, t.team, t.from_package, t.from, t.or
            ),
        );
    }
    let state = |p: &Path| std::fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok()));
    for c in input.ai_copies {
        sha2::Digest::update(
            &mut h,
            format!("|copy:{}<{}:{:?}", c.name, c.resource, state(&c.archive)),
        );
    }
    if !input.ai_teams.is_empty() {
        for (team, path) in input.stock_lines {
            sha2::Digest::update(&mut h, format!("|line:{team}:{:?}", state(path)));
        }
    }
    for s in input.season_ai {
        for r in s.refs.iter().chain(&s.later) {
            let at = |p: &Path| std::fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok()));
            sha2::Digest::update(
                &mut h,
                format!(
                    "|season:{SEASON_AI_VERSION}:{}/{}@{}:{:?}",
                    s.package,
                    s.team,
                    r.track,
                    at(&r.season.path)
                ),
            );
            for (team, original) in &r.stock {
                sha2::Digest::update(&mut h, format!("|{team}:{:?}", at(&original.path)));
            }
        }
    }
    Ok(crate::game_folder::baseline::hex(&sha2::Digest::finalize(h))[..16].to_owned())
}

enum TeamAi {
    /// The track ships the team's AI data itself.
    Own,
    Missing,
    StandIns {
        resources: Vec<Resource>,
        /// The AI folder the data came from, as `<package>/<team>`.
        from: String,
        /// The reference track the season's pace was scaled from.
        scaled: Option<String>,
    },
}

type DonorShape = Arc<OnceLock<Option<Arc<Shape>>>>;

/// The AI data of a track that its stand-ins are made from, with what they all need to know of it.
struct Donors<'a> {
    file: &'a ErpFile,
    code: &'a str,
    /// What [`brought_in`] found, which stands before the archive's own of the same name.
    extra: Vec<Resource>,
    coarse_pace: bool,
    /// By `<package>/<team>`.
    shapes: Mutex<BTreeMap<String, DonorShape>>,
    #[cfg(test)]
    try_all: bool,
    #[cfg(test)]
    tries: AtomicUsize,
}

impl<'a> Donors<'a> {
    fn new(file: &'a ErpFile, code: &'a str, coarse_pace: bool, extra: Vec<Resource>) -> Self {
        Self {
            file,
            code,
            extra,
            coarse_pace,
            shapes: Mutex::default(),
            #[cfg(test)]
            try_all: TRY_ALL.with(std::cell::Cell::get),
            #[cfg(test)]
            tries: AtomicUsize::new(0),
        }
    }

    fn folder<'s>(&'s self, package: &str, from: &str) -> impl Iterator<Item = Result<Resource>> + 's {
        let src = ai_dir(self.code, package, from);
        let brought: BTreeSet<&str> = self.extra.iter().map(|r| r.name.as_str()).collect();
        let (file, own) = (self.file, src.clone());
        file.erp
            .resources
            .iter()
            .filter(move |r| r.name.starts_with(&src))
            .filter(move |r| !brought.contains(r.name.as_str()))
            .map(move |r| Ok(file.load(r)?))
            .chain(
                self.extra
                    .iter()
                    .filter(move |r| r.name.starts_with(&own))
                    .cloned()
                    .map(Ok),
            )
    }

    /// The shape every team's stand-in from this folder has, read once. None when it can't be read or could
    /// change with the team it is renamed to.
    fn shape(&self, package: &str, from: &str) -> Option<Arc<Shape>> {
        #[cfg(test)]
        if self.try_all {
            return None;
        }
        let shape = {
            let mut shapes = self.shapes.lock().unwrap_or_else(|e| e.into_inner());
            shapes.entry(format!("{package}/{from}")).or_default().clone()
        };
        let read = || {
            let data: Vec<Resource> = self.folder(package, from).collect::<Result<_>>().ok()?;
            let shape = Shape::of(&data, self.coarse_pace);
            (!shape.names(from)).then(|| Arc::new(shape))
        };
        shape.get_or_init(read).clone()
    }

    /// The folder a stand-in for `team` is made from. None when the track has none for it.
    fn source<'t>(&self, team: &'t AiTeam) -> Option<&'t str> {
        let mut folders = std::iter::once(&team.from).chain(&team.or);
        let found = folders.find(|from| {
            let src = ai_dir(self.code, &team.from_package, from);
            let mut names = self.file.erp.resources.iter().chain(&self.extra);
            names.any(|r| r.name.starts_with(&src))
        });
        found.map(String::as_str)
    }

    /// Whether the track's AI data for a season's team has the few steps [`season_ai`] reads a season at. Reads
    /// only the folders [`team_ai`] needs the shape of anyway.
    fn any_coarse(&self, input: &PlaceInput) -> bool {
        let of_season = |t: &&AiTeam| {
            let mut seasons = input.season_ai.iter();
            seasons.any(|s| s.coarse_pace && s.package == t.package && s.team == t.team)
        };
        let folders: BTreeSet<(&str, &str)> = input
            .ai_teams
            .iter()
            .filter(of_season)
            .filter_map(|t| Some((t.from_package.as_str(), self.source(t)?)))
            .collect();
        let folders = Vec::from_iter(folders);
        let coarse = in_parallel(&folders, stand_in_threads(), |(package, from)| {
            let _turn = Turn::take();
            self.shape(package, from).is_some_and(|s| s.is_coarse())
        });
        coarse.contains(&true)
    }
}

/// The AI data an added track takes for `team`, at the season's pace where a reference fits.
fn team_ai(
    donors: &Donors,
    team: &AiTeam,
    seasons: &[SeasonAi],
    season_lap: Option<f32>,
    packer: &Packer,
) -> Result<TeamAi> {
    let (file, code) = (donors.file, donors.code);
    let own = ai_dir(code, &team.package, &team.team);
    if file.erp.resources.iter().any(|r| r.name.starts_with(&own)) {
        return Ok(TeamAi::Own);
    }
    let Some(mut from) = donors.source(team) else {
        return Ok(TeamAi::Missing);
    };
    let mut standins = team_stand_ins(donors, team, &team.from_package, from, packer)?;
    let mut from_package = team.from_package.as_str();
    let mut scaled = None;
    if let Some(season) = seasons
        .iter()
        .find(|s| s.package == team.package && s.team == team.team)
    {
        let shape = donors.shape(from_package, from);
        scaled = season_ai::apply(&mut standins, season, from, shape.as_deref(), season_lap, packer)?;
        if scaled.is_none() && !season.later.is_empty() {
            let own = std::iter::once(&team.from).chain(&team.or).map(String::as_str);
            for later_from in own.chain(season_ai::STOCK_TEAMS.iter().copied()) {
                let shape = donors.shape(LATER_AI, later_from);
                let shape = shape.as_deref();
                if shape.is_some_and(|shape| !season_ai::later_may_fit(season, later_from, shape)) {
                    continue;
                }
                #[cfg(test)]
                donors.tries.fetch_add(1, Ordering::Relaxed);
                let mut later = team_stand_ins(donors, team, LATER_AI, later_from, packer)?;
                if let Some(track) =
                    season_ai::apply_later(&mut later, season, later_from, shape, season_lap, packer)?
                {
                    (from, from_package, standins) = (later_from, LATER_AI, later);
                    scaled = Some(track);
                    break;
                }
            }
        }
    }
    Ok(TeamAi::StandIns {
        resources: standins,
        from: format!("{from_package}/{from}"),
        scaled,
    })
}

fn stand_in_threads() -> usize {
    #[cfg(test)]
    if let Some(n) = STAND_IN_THREADS.with(std::cell::Cell::get) {
        return n;
    }
    swofty_formats::erp::parallelism()
}

static STANDING_IN: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// A turn at making a team's stand-in. Tracks placed side by side share the turns one track has, so their number
/// doesn't add to the cores a build takes for them.
struct Turn;

impl Turn {
    fn take() -> Self {
        let (taken, freed) = &STANDING_IN;
        let mut taken = taken.lock().unwrap_or_else(|e| e.into_inner());
        while *taken >= swofty_formats::erp::parallelism() {
            taken = freed.wait(taken).unwrap_or_else(|e| e.into_inner());
        }
        *taken += 1;
        Turn
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let (taken, freed) = &STANDING_IN;
        *taken.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        freed.notify_one();
    }
}

pub fn place(input: &PlaceInput, cache: &Path, packer: &Packer) -> Result<Placement> {
    let code = &input.pkg.track_code;
    let erp_path = input.dir.join(&input.pkg.erp);
    let read_as = erp_stamp(&erp_path);
    let early = read_as.and_then(|_| stamp(input).ok());
    if let Some(placement) = early
        .as_deref()
        .zip(read_as)
        .and_then(|(stamp, at)| kept(input, cache, stamp, at))
    {
        return Ok(placement);
    }
    #[cfg(test)]
    OPENED.with(|n| n.set(n.get() + 1));
    let file = ErpFile::open(&erp_path)?;
    let common = world_eaid(code, "common");
    if !file.erp.resources.iter().any(|r| r.name == common) {
        return Err(Error::Map(format!(
            "{} has no {common}; the track folder must match the track code",
            input.pkg.erp
        )));
    }
    let who = input.pkg.display_name();
    let fix = format!(
        "Turn {who} off in this profile, and set any race weekend that uses it back to another track."
    );
    let (fixed, broken) = crate::erp::repair_stats_in(&file, packer)?;
    if !broken.is_empty() {
        return Err(Error::Other(crate::erp::unrepairable_message(who, &broken, &fix)));
    }
    let stamp = match early {
        Some(stamp) => stamp,
        None => stamp(input)?,
    };
    let mut tile_notes = Vec::new();
    let mut mended_tiles = Vec::new();
    let mut mended = Vec::new();
    for (i, r) in file.erp.resources.iter().enumerate() {
        if r.kind() != collision::KIND {
            continue;
        }
        // Collision that does not read is left to the game.
        let Ok(mut res) = file.load(r) else { continue };
        let mut edited = false;
        for index in 0..res.fragments.len() {
            let Ok(data) = res.fragments[index].data() else {
                continue;
            };
            let wrong = collision::tiles_to_mend(&data);
            let new = input.mend_tiles.then(|| tile_mend::mend(&data, &wrong)).flatten();
            let Some((data, names)) = new else {
                tile_notes.extend(collision::messages(who, &wrong));
                continue;
            };
            set_data(packer, &mut res, index, &data)?;
            edited = true;
            mended_tiles.extend(names.iter().cloned());
            // A mended tile is close to the limit by design, which its author can't change.
            let mut left = collision::tiles_to_mend(&data);
            left.retain(|tile| tile.is_wrong() || !names.contains(&tile.name));
            tile_notes.extend(collision::messages(who, &left));
        }
        if edited {
            mended.push((i, res));
        }
    }
    let mut line_notes = Vec::new();
    let extra = brought_in(&file, input, &mut line_notes);
    let donors = Donors::new(&file, code, coarse_pace(input), extra);
    let coarse = donors.any_coarse(input);
    let out = cache.join(folder(&stamp, !fixed.is_empty(), !mended.is_empty(), coarse));
    let mut placement = Placement {
        dir: out.clone(),
        repaired: fixed.iter().map(|(_, r)| r.name.clone()).collect(),
        mended: mended_tiles,
        ..Placement::default()
    };
    let shipped = shipped(input);
    let names: BTreeSet<String> = shipped.keys().cloned().collect();
    let present = variants(&file, code);
    let archive = match input.slot {
        Some((slot, _)) => slot_file(slot),
        None => track_file(code),
    };
    let done = out.join(".done");
    // Findings that were refused may not be of the archive beside them, so it is placed again.
    if out.join(KEPT_FILE).exists() {
        unmark(&out).map_err(io_err(&done))?;
        std::fs::remove_file(out.join(KEPT_FILE)).map_err(io_err(&out))?;
    }
    let mut owned = Vec::new();
    for (v, fallbacks) in WORLD_FALLBACKS {
        if present.contains(v) {
            continue;
        }
        let Some(from) = fallbacks.iter().find(|f| present.contains(**f)) else {
            placement
                .notes
                .push(format!("no world can stand in for {code}_{v}"));
            continue;
        };
        let find = |name: &str| file.erp.resources.iter().find(|r| r.name == name);
        let src = world_eaid(code, from);
        let (Some(world), Some(graph)) = (find(&src), find(&format!("{src}?event_graph"))) else {
            continue;
        };
        owned.extend(alias_world(
            &file,
            world,
            graph,
            world_eaid(code, v),
            format!("{code}_{v}"),
            packer,
        )?);
        placement
            .aliases
            .insert(format!("{code}_{v}"), format!("{code}_{from}"));
    }
    let season_lap = match input.season_ai.is_empty() {
        true => None,
        false => main_lap_metres(&file, code),
    };
    let stand_ins = in_parallel(input.ai_teams, stand_in_threads(), |team| {
        let _turn = Turn::take();
        (input.cancel)()?;
        team_ai(&donors, team, input.season_ai, season_lap, packer)
    });
    #[cfg(test)]
    TRIES.with(|n| n.set(donors.tries.load(Ordering::Relaxed)));
    for (team, made) in input.ai_teams.iter().zip(stand_ins) {
        let key = format!("{}/{}", team.package, team.team);
        match made? {
            TeamAi::Own => {}
            TeamAi::Missing => placement.notes.push(format!(
                "no AI data can stand in for {key}: the track has none for {}/{}",
                team.from_package, team.from
            )),
            TeamAi::StandIns {
                resources,
                from,
                scaled,
            } => {
                owned.extend(resources);
                if let Some(track) = scaled {
                    placement.ai_scaled.insert(key.clone(), track);
                }
                placement.ai_aliases.insert(key, from);
            }
        }
    }
    let mut layer_groups = Vec::new();
    if input.slot.is_none() {
        for w in input.worlds {
            let eri = w.eri(code);
            if !file.erp.resources.iter().any(|r| r.name == eri) {
                let name = w.name(code);
                let own = name
                    .strip_prefix(&format!("{code}_"))
                    .and_then(|v| present.get(v).copied());
                let Some(from) = own.or_else(|| grid_variants().find(|v| present.contains(v))) else {
                    placement
                        .notes
                        .push(format!("no world can stand in for {}", w.label(code)));
                    continue;
                };
                let find = |name: &str| file.erp.resources.iter().find(|r| r.name == name);
                let src = world_eaid(code, from);
                let (Some(world), Some(graph)) = (find(&src), find(&format!("{src}?event_graph"))) else {
                    continue;
                };
                owned.extend(alias_world(&file, world, graph, eri, name, packer)?);
                placement.aliases.insert(w.label(code), format!("{code}_{from}"));
            }
            layer_groups.push(w.group(code));
        }
    }
    let mut repointed = BTreeMap::new();
    let mut used = BTreeSet::new();
    if !names.is_empty() {
        for (i, r) in file.erp.resources.iter().enumerate() {
            if let Some((res, name)) = repoint_mips(&file, r, code, &names, packer)? {
                repointed.insert(i, res);
                used.insert(name);
            }
        }
    }
    placement.mips = repointed.len();
    for (i, res) in mended.into_iter().chain(fixed) {
        repointed.entry(i).or_insert(res);
    }
    for (i, r) in file.erp.resources.iter().enumerate() {
        if r.kind() != "AISplineData" {
            continue;
        }
        let (mut res, edited) = match repointed.remove(&i) {
            Some(res) => (res, true),
            None => (file.load(r)?, false),
        };
        let data = res.fragments[0].data()?;
        let parsed = Document::parse(&data).ok();
        if let Some(Err(defects)) = parsed.as_ref().map(ailine::loadable) {
            let file = r.name.rsplit('/').next().unwrap_or(&r.name);
            return Err(Error::Other(ailine::unloadable_message(
                who, file, &defects, &fix,
            )));
        }
        if let Some(doc) = &parsed {
            let defects = limits::waypoint_defects(doc);
            if !defects.is_empty() {
                placement.notes.push(limits::waypoint_message(who, &defects));
            }
            let short = limits::short_gates(doc);
            if !short.is_empty() {
                placement.notes.push(limits::short_gates_message(who, &short));
            }
            let main = r.name.ends_with(&format!("/{code}_ai_track.aispline"));
            if main || placement.lap_metres.is_none() {
                placement.lap_metres = limits::lap_metres(doc).or(placement.lap_metres);
            }
        }
        match ailine::give_routes_space(&data) {
            Spacing::Fine => {
                if edited {
                    repointed.insert(i, res);
                }
            }
            Spacing::Fixed { doc, routes } => {
                set_data(packer, &mut res, 0, &doc.to_bytes())?;
                if res.has_stats() {
                    let stats = res.fragments[1].data()?;
                    let version = u32::from_le_bytes(stats[4..8].try_into().expect("4 bytes"));
                    set_data(packer, &mut res, 1, &doc.string_stats(version))?;
                }
                placement.spaced.extend(routes);
                repointed.insert(i, res);
            }
            Spacing::Unfixable(routes) => {
                return Err(Error::Other(ailine::unfixable_message(who, &routes, &fix)));
            }
        }
    }
    let mut trees = BTreeMap::new();
    for r in file.erp.resources.iter().filter(|r| r.kind() == "WOInstances") {
        // A layer that does not read is left to the game; this only counts.
        if let Some(layer) = file
            .load(r)
            .ok()
            .and_then(|res| res.fragments.first()?.data().ok())
            .and_then(|data| Pkg::parse(&data).ok())
        {
            instances::count_layer(&layer, &mut trees);
        }
    }
    placement.notes.extend(instances::note(&trees));
    for r in file
        .erp
        .resources
        .iter()
        .filter(|r| matches!(r.kind().as_str(), "TM" | "TrackMarkup"))
    {
        let zones = file
            .load(r)
            .ok()
            .and_then(|res| res.fragments.first()?.data().ok())
            .and_then(|data| Document::parse(&data).ok())
            .map_or(0, |doc| limits::marshal_zones(&doc));
        if zones > limits::MAX_MARSHAL_ZONES {
            let note = limits::marshal_message(who, zones);
            if !placement.notes.contains(&note) {
                placement.notes.push(note);
            }
        }
    }
    placement.notes.extend(tile_notes);
    placement.notes.extend(line_notes);
    let grid_plan = grid::Plan::of(&input.pkg.extra);
    match grid_plan.and_then(|plan| extend_grid(&file, code, input.cars, plan.as_ref(), packer)) {
        Ok(Some((i, res, ext))) => {
            repointed.insert(i, res);
            placement.notes.extend(ext.notes.iter().cloned());
            placement.grid = Some(ext);
        }
        Ok(None) => {}
        Err(e) => placement.notes.push(format!(
            "its world could not be given room for {0} cars ({e}); a Grand Prix there with {0} cars crashes",
            input.cars
        )),
    }
    if input.slot.is_none() {
        placement.groups = track_groups(
            code,
            file.erp.resources.iter().chain(&owned).map(|r| r.name.as_str()),
        );
        for group in layer_groups {
            if !placement.groups.contains(&group) {
                placement.groups.push(group);
            }
        }
        placement.ai_files = file
            .erp
            .resources
            .iter()
            .chain(&owned)
            .filter_map(|r| ai_folder(code, &r.name))
            .filter(|folder| !input.shared_ai.contains(&folder.to_ascii_lowercase()))
            .map(|folder| (folder.to_owned(), ai_file(code, folder)))
            .collect();
    }
    let none = BTreeMap::new();
    let files = match input.split_ai {
        true => &placement.ai_files,
        false => &none,
    };
    let damaged = |rel: &String| crate::durable::damaged(&out.join(rel)).is_some();
    if !done.is_file() || std::iter::once(&archive).chain(files.values()).any(damaged) {
        unmark(&out).map_err(io_err(&done))?;
        let own: BTreeSet<&str> = file.erp.resources.iter().map(|r| r.name.as_str()).collect();
        let mut entries = Vec::new();
        if let Some((_, original)) = input.slot {
            let slot_file_in = ErpFile::open(original)?;
            for r in slot_file_in
                .erp
                .resources
                .iter()
                .filter(|r| !own.contains(r.name.as_str()))
            {
                entries.push(Entry::Owned(slot_file_in.load(r)?));
            }
        }
        let mut repointed = repointed;
        for (i, r) in file.erp.resources.iter().enumerate() {
            entries.push(match repointed.remove(&i) {
                Some(res) => Entry::Owned(res),
                None => Entry::Copy(r),
            });
        }
        entries.extend(owned.into_iter().map(Entry::Owned));
        // The record of a refit that stood in for an archive is not of the one written now.
        for rel in std::iter::once(&archive).chain(files.values()) {
            std::fs::remove_file(out.join(rel).with_extension("sum")).ok();
        }
        write_split(&file, entries, code, files, &out, &archive)?;
        crate::durable::mark(&out, &done, b"");
    }
    if let Some(at) = read_as.filter(|at| erp_stamp(&erp_path) == Some(*at) && settled(at)) {
        let Placement {
            dir: _,
            archive: _,
            groups,
            ai_files,
            replaced: _,
            added: _,
            aliases,
            ai_aliases,
            ai_scaled,
            mips,
            grid,
            repaired,
            spaced,
            mended,
            notes,
            lap_metres,
        } = &placement;
        let keep = Kept {
            version: KEPT_VERSION,
            erp: at,
            groups: groups.clone(),
            ai_files: ai_files.clone(),
            aliases: aliases.clone(),
            ai_aliases: ai_aliases.clone(),
            ai_scaled: ai_scaled.clone(),
            mips: *mips,
            grid: grid.clone(),
            repaired: repaired.clone(),
            spaced: spaced.clone(),
            mended: mended.clone(),
            mend_tiles: input.mend_tiles,
            notes: notes.clone(),
            lap_metres: *lap_metres,
            shipped: names.clone(),
            used: used.clone(),
            knows_coarse: coarse_pace(input),
        };
        if crate::write_json_shared(&out.join(KEPT_FILE), &keep).is_err() {
            std::fs::remove_file(out.join(KEPT_FILE)).ok();
        }
    }
    Ok(finish(placement, input, &archive, &shipped, &used).expect("every used mip file is shipped"))
}

/// The file beside a placed archive that keeps what placing it found, read instead of the track's archive
/// while that archive's size, modified time and change time are unchanged.
const KEPT_FILE: &str = "placement.json";
const KEPT_VERSION: u32 = 8;
/// Ends the folder of a track whose coarse AI data was given a season's pace.
const COARSE: &str = "-coarse";

#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    version: u32,
    erp: (u64, crate::build::digests::Times),
    groups: Vec<String>,
    ai_files: BTreeMap<String, String>,
    aliases: BTreeMap<String, String>,
    ai_aliases: BTreeMap<String, String>,
    #[serde(default)]
    ai_scaled: BTreeMap<String, String>,
    mips: usize,
    grid: Option<grid::Extension>,
    repaired: Vec<String>,
    spaced: Vec<String>,
    mended: Vec<String>,
    mend_tiles: bool,
    notes: Vec<String>,
    #[serde(default)]
    lap_metres: Option<f32>,
    shipped: BTreeSet<String>,
    used: BTreeSet<String>,
    /// Placed with coarse AI data given a season's pace.
    #[serde(default)]
    knows_coarse: bool,
}

impl Kept {
    /// Placed when no season's pace fitted coarse AI data, with no team at a season's pace: only placing the
    /// track again tells whether that is why.
    fn may_be_coarse(&self, input: &PlaceInput) -> bool {
        !self.knows_coarse && coarse_pace(input) && self.ai_scaled.is_empty()
    }
}

/// Whether this build gives coarse AI data a season's pace; false without a season's AI.
fn coarse_pace(input: &PlaceInput) -> bool {
    input.season_ai.iter().any(|s| s.coarse_pace)
}

#[cfg(test)]
thread_local! {
    static STAND_IN_THREADS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Makes this test thread's placements try every donor, as if nothing were known about any.
    static TRY_ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// How many stand-ins of the later data this test thread's last placement made.
    static TRIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    /// How many track archives this test thread has opened to place them.
    static OPENED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn erp_stamp(path: &Path) -> Option<(u64, crate::build::digests::Times)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), crate::build::digests::times(path, &meta)?))
}

/// Whether the archive last changed long enough ago that a later write moves its times.
fn settled(at: &(u64, crate::build::digests::Times)) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i128);
    now - at.1.changed.max(at.1.modified) >= 2_000_000_000
}

fn shipped(input: &PlaceInput) -> BTreeMap<String, PathBuf> {
    input
        .pkg
        .copy_directories
        .iter()
        .flat_map(|c| walk(&input.dir.join(c.source.trim_end_matches('/'))).unwrap_or_default())
        .filter_map(|p| Some((p.file_name()?.to_str()?.to_owned(), p)))
        .collect()
}

/// The folder of a placement. One whose archive the launcher repaired has its own, so a copy placed before the
/// launcher repaired such archives is not used.
fn folder(stamp: &str, stats: bool, tiles: bool, coarse: bool) -> String {
    let stats = if stats { "-stats" } else { "" };
    let tiles = if tiles { "-tiles" } else { "" };
    let coarse = if coarse { COARSE } else { "" };
    format!("{stamp}{stats}{tiles}{coarse}")
}

/// The placement kept for `stamp` beside its archive, when the track's archive is the one it was read from.
fn kept(
    input: &PlaceInput,
    cache: &Path,
    stamp: &str,
    at: (u64, crate::build::digests::Times),
) -> Option<Placement> {
    let (out, keep) = [false, true]
        .into_iter()
        .flat_map(|stats| [(stats, false), (stats, true)])
        .flat_map(|(stats, tiles)| [true, false].map(|coarse| (stats, tiles, coarse)))
        .filter(|(_, _, coarse)| !coarse || coarse_pace(input))
        .map(|(stats, tiles, coarse)| folder(stamp, stats, tiles, coarse))
        .find_map(|name| {
            let out = cache.join(name);
            if !out.join(".done").is_file() {
                return None;
            }
            let keep: Kept = serde_json::from_slice(&std::fs::read(out.join(KEPT_FILE)).ok()?).ok()?;
            let current = keep.version == KEPT_VERSION
                && keep.erp == at
                && keep.mend_tiles == input.mend_tiles
                && !keep.may_be_coarse(input);
            current.then_some((out, keep))
        })?;
    let shipped = shipped(input);
    if shipped.keys().ne(keep.shipped.iter()) {
        return None;
    }
    let placement = Placement {
        dir: out,
        archive: String::new(),
        groups: keep.groups,
        ai_files: keep.ai_files,
        replaced: BTreeMap::new(),
        added: BTreeMap::new(),
        aliases: keep.aliases,
        ai_aliases: keep.ai_aliases,
        ai_scaled: keep.ai_scaled,
        mips: keep.mips,
        grid: keep.grid,
        repaired: keep.repaired,
        spaced: keep.spaced,
        mended: keep.mended,
        notes: keep.notes,
        lap_metres: keep.lap_metres,
    };
    let archive = match input.slot {
        Some((slot, _)) => slot_file(slot),
        None => track_file(&input.pkg.track_code),
    };
    let split = input.split_ai.then_some(&placement.ai_files);
    let damaged = std::iter::once(&archive)
        .chain(split.into_iter().flat_map(|files| files.values()))
        .any(|rel| crate::durable::damaged(&placement.dir.join(rel)).is_some());
    if damaged {
        return None;
    }
    finish(placement, input, &archive, &shipped, &keep.used)
}

/// Adds where the archive and the mip files it uses go, and the shipped mip files nothing uses.
fn finish(
    mut placement: Placement,
    input: &PlaceInput,
    archive: &str,
    shipped: &BTreeMap<String, PathBuf>,
    used: &BTreeSet<String>,
) -> Option<Placement> {
    let teams: Vec<String> = match input.split_ai {
        true => placement.ai_files.values().cloned().collect(),
        false => Vec::new(),
    };
    for rel in std::iter::once(archive).chain(teams.iter().map(String::as_str)) {
        let path = placement.dir.join(rel);
        if input.slot.is_none() && !input.game.join(rel).is_file() {
            placement.added.insert(rel.to_owned(), path);
        } else {
            placement.replaced.insert(rel.to_owned(), path);
        }
    }
    placement.archive = archive.to_owned();
    for name in used {
        placement.added.insert(
            format!("{}/{name}", mip_dir(&input.pkg.track_code)),
            shipped.get(name)?.clone(),
        );
    }
    let unused = shipped.len() - used.len();
    if unused > 0 {
        placement.notes.push(format!(
            "{unused} shipped mip file(s) belong to no texture and are left out"
        ));
    }
    Some(placement)
}

/// Removes the mark that a placed folder is whole.
fn unmark(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(dir.join(".done")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Removes the folder of a placed track, its mark first: a removal that stops part way leaves a folder that the
/// next build places again.
pub(crate) fn remove_placed(dir: &Path) -> std::io::Result<()> {
    unmark(dir)?;
    std::fs::remove_dir_all(dir)
}

fn world_layers(file: &ErpFile, eaid: &str) -> Result<Vec<String>> {
    let Some(world) = file.erp.resources.iter().find(|r| r.name == eaid) else {
        return Ok(Vec::new());
    };
    let pkg = Pkg::parse(&file.load(world)?.fragments[0].data()?)?;
    let layers = pkg
        .root
        .as_obj()
        .and_then(|o| o.get("layers"))
        .and_then(Node::as_arr)
        .map(|a| {
            a.items
                .iter()
                .filter_map(|n| Some(n.as_val()?.as_str()?.to_owned()))
                .collect()
        })
        .unwrap_or_default();
    Ok(layers)
}

fn variants<'a>(file: &'a ErpFile, code: &str) -> BTreeSet<&'a str> {
    file.erp
        .resources
        .iter()
        .filter_map(|r| world_variant(code, &r.name))
        .collect()
}

fn grid_variants() -> impl Iterator<Item = &'static str> {
    let fallbacks = WORLD_FALLBACKS
        .iter()
        .find(|(v, _)| *v == GRID_WORLD)
        .map_or(&[][..], |(_, f)| *f);
    std::iter::once(GRID_WORLD).chain(fallbacks.iter().copied())
}

pub fn extend_grid(
    file: &ErpFile,
    code: &str,
    cars: u32,
    plan: Option<&grid::Plan>,
    packer: &Packer,
) -> Result<Option<(usize, Resource, grid::Extension)>> {
    let present = variants(file, code);
    let Some(variant) = grid_variants().find(|v| present.contains(v)) else {
        return Ok(None);
    };
    let mut names = world_layers(file, &world_eaid(code, "common"))?;
    for name in world_layers(file, &world_eaid(code, variant))? {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let mut found = Vec::new();
    let mut roots = Vec::new();
    for (i, r) in file.erp.resources.iter().enumerate() {
        if names.contains(&r.name) {
            let res = file.load(r)?;
            roots.push(Pkg::parse(&res.fragments[0].data()?)?);
            found.push((i, res));
        }
    }
    let mut layers: Vec<Node> = roots.iter().map(|p| p.root.clone()).collect();
    let Some(ext) = grid::extend(code, &mut layers, cars, plan)? else {
        return Ok(None);
    };
    let mut pkg = roots.swap_remove(ext.layer);
    pkg.root = layers.swap_remove(ext.layer);
    let (i, mut res) = found.swap_remove(ext.layer);
    set_data(packer, &mut res, 0, &pkg.to_bytes()?)?;
    Ok(Some((i, res, ext)))
}

fn walk(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Ok(out);
    };
    for e in rd {
        let p = e.map_err(io_err(dir))?.path();
        if p.is_dir() {
            out.extend(walk(&p)?);
        } else {
            out.push(p);
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use swofty_formats::erp::STORED;

    use super::*;
    use crate::activation::season_ai::{Original, Reference};

    mod season_pace;

    #[test]
    fn slot_paths_match_the_game_layout() {
        assert_eq!(
            slot_file("invitational_image_4"),
            "2025_asset_groups/ui_package/texture_arrays/invitational_events/event_images/invitational_image_4.erp"
        );
        assert_eq!(
            slot_asset_group("invitational_image_4"),
            "asset_groups/ui_package/texture_arrays/invitational_events/event_images/invitational_image_4.assetgroup"
        );
        assert_eq!(
            world_variant(
                "okayama",
                "eaid://environment_package/tracks/okayama/wep/okayama_f1_26.wep"
            ),
            Some("f1_26")
        );
        assert_eq!(
            shipped_name("a/b/c.tif.mipmaps").len(),
            12 + 1 + "c.tif.mipmaps".len()
        );
    }

    #[test]
    fn a_package_with_stale_tsmd_stats_is_repaired_or_refused() {
        use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, MAGIC, STORED};
        let dir = std::env::temp_dir().join(format!("swofty-place-tsmd-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = TrackPackage::parse(crate::content::track_package::tests::OKAYAMA_LIKE.as_bytes()).unwrap();
        let line = |name: &str| {
            let mut doc = ailine::tests::aispline(|n| if n < 6 { (-1.2, 6.0) } else { (-6.0, 1.2) }, 9);
            doc.root.set_attr(b"name", name.as_bytes());
            doc
        };
        let fragment = |raw: Vec<u8>| Fragment::new(*b"temp", raw.len() as u64, 0x10, STORED, raw);
        let resource = |name: &str, kind: &str, fragments: Vec<Fragment>| Resource {
            name: name.into(),
            kind: swofty_formats::erp::kind(kind).unwrap(),
            unk: vec![0; 4],
            fragments,
            hash: [0; 16],
        };
        let mut header = [0u8; HEADER_LEN];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&3u32.to_le_bytes());
        let spline = "eaid://environment_package/tracks/testring/ai/testring_ai_track.aispline";
        let archive = |data: Vec<u8>| {
            Erp {
                header,
                version: 3,
                resources: vec![
                    resource(&world_eaid("testring", "common"), "WEP", vec![fragment(vec![0])]),
                    resource(
                        spline,
                        "AISplineData",
                        vec![fragment(data), fragment(line("default").string_stats(1))],
                    ),
                ],
            }
            .to_bytes()
            .unwrap()
        };
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let edited = line("a longer racing line");
        std::fs::write(dir.join(&pkg.erp), archive(edited.to_bytes())).unwrap();
        let placement = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        assert_eq!(placement.repaired, [spline]);
        assert!(placement.dir.to_string_lossy().ends_with("-stats"));
        let placed = ErpFile::open(&placement.dir.join(&placement.archive)).unwrap();
        let res = placed.load(placed.erp.find(spline).unwrap()).unwrap();
        assert_eq!(res.fragments[1].data().unwrap(), edited.string_stats(1));
        assert!(crate::erp::stale_stats_in(&placed).unwrap().is_empty());

        let mut cut = line("default").to_bytes();
        cut.truncate(cut.len() - 3);
        std::fs::write(dir.join(&pkg.erp), archive(cut)).unwrap();
        let Err(e) = place(&input, &dir.join("cache"), &Packer::default()) else {
            panic!("the package should be refused");
        };
        assert_eq!(
            e.to_string(),
            "Test Ring would crash F1 25: its testring_ai_track.aispline doesn't match the size header the game \
             reads with it, and the launcher can't read the file to fix the header. Turn Test Ring off in this \
             profile, and set any race weekend that uses it back to another track."
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_ai_pit_lane_without_space_changes_is_fixed_in_the_placed_archive() {
        use swofty_formats::bxml::Document;
        use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, MAGIC, STORED};
        let dir = std::env::temp_dir().join(format!("swofty-place-space-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = TrackPackage::parse(crate::content::track_package::tests::OKAYAMA_LIKE.as_bytes()).unwrap();
        let fragment = |raw: Vec<u8>| Fragment::new(*b"temp", raw.len() as u64, 0x10, STORED, raw);
        let resource = |name: &str, kind: &str, fragments: Vec<Fragment>| Resource {
            name: name.into(),
            kind: swofty_formats::erp::kind(kind).unwrap(),
            unk: vec![0; 4],
            fragments,
            hash: [0; 16],
        };
        let mut header = [0u8; HEADER_LEN];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&3u32.to_le_bytes());
        let spline = "eaid://environment_package/tracks/testring/ai/testring_ai_track.aispline";
        let line = ailine::tests::aispline(|_| (-4.1, 3.0), 7);
        let bytes = Erp {
            header,
            version: 3,
            resources: vec![
                resource(&world_eaid("testring", "common"), "WEP", vec![fragment(vec![0])]),
                resource(
                    spline,
                    "AISplineData",
                    vec![fragment(line.to_bytes()), fragment(line.string_stats(1))],
                ),
            ],
        }
        .to_bytes()
        .unwrap();
        std::fs::write(dir.join(&pkg.erp), bytes).unwrap();
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let placement = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        assert_eq!(placement.spaced, ["pit"]);
        assert!(placement.repaired.is_empty());
        let placed = ErpFile::open(&placement.dir.join(&placement.archive)).unwrap();
        let res = placed.load(placed.erp.find(spline).unwrap()).unwrap();
        let data = res.fragments[0].data().unwrap();
        assert_ne!(data, line.to_bytes());
        assert_eq!(ailine::give_routes_space(&data), Spacing::Fine);
        assert_eq!(
            res.fragments[1].data().unwrap(),
            Document::parse(&data).unwrap().string_stats(1)
        );
        assert!(crate::erp::stale_stats_in(&placed).unwrap().is_empty());
        assert_eq!(
            ailine::fixed_note(pkg.display_name(), &placement.spaced),
            "fixed the AI pit lane of Test Ring so F1 25 doesn't crash when an AI car drives it"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_tree_model_placed_too_often_is_noted_and_kept() {
        use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, MAGIC, STORED};
        let dir = std::env::temp_dir().join(format!("swofty-place-trees-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = TrackPackage::parse(crate::content::track_package::tests::OKAYAMA_LIKE.as_bytes()).unwrap();
        let fragment = |raw: Vec<u8>| Fragment::new(*b"temp", raw.len() as u64, 0x10, STORED, raw);
        let resource = |name: &str, kind: &str, fragments: Vec<Fragment>| Resource {
            name: name.into(),
            kind: swofty_formats::erp::kind(kind).unwrap(),
            unk: vec![0; 4],
            fragments,
            hash: [0; 16],
        };
        let layer = |name: &str, model: &str, n: usize| {
            let bytes = instances::tests::layer(instances::tests::trees(model, n))
                .to_bytes()
                .unwrap();
            resource(
                &format!("eaid://environment_package/tracks/testring/wep/{name}.woi"),
                "WOInstances",
                vec![fragment(bytes)],
            )
        };
        let mut header = [0u8; HEADER_LEN];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&3u32.to_le_bytes());
        let bytes = Erp {
            header,
            version: 3,
            resources: vec![
                resource(&world_eaid("testring", "common"), "WEP", vec![fragment(vec![0])]),
                layer("speedtrees", "st_spruce", 3000),
                layer("forest", "st_spruce", 1500),
                layer("park", "st_birch", 3900),
            ],
        }
        .to_bytes()
        .unwrap();
        std::fs::write(dir.join(&pkg.erp), bytes).unwrap();
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let want = "its world places the tree model st_spruce_a_01 4500 times;";
        let placement = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        let trees: Vec<&String> = placement
            .notes
            .iter()
            .filter(|n| n.contains("tree model"))
            .collect();
        assert_eq!(trees.len(), 1);
        assert!(trees[0].starts_with(want), "{}", trees[0]);
        assert!(!trees[0].contains("st_birch"));
        let again = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        assert!(again.notes.iter().any(|n| n.starts_with(want)));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn testring(dir: &Path, pit: impl Fn(u32) -> (f32, f32)) -> TrackPackage {
        testring_with(dir, &ailine::tests::aispline(pit, 7))
    }

    fn testring_with(dir: &Path, line: &Document) -> TrackPackage {
        testring_with_markup(dir, line, None)
    }

    fn testring_with_markup(dir: &Path, line: &Document, markup: Option<&Document>) -> TrackPackage {
        testring_with_collision(dir, line, markup, None)
    }

    fn testring_with_collision(
        dir: &Path,
        line: &Document,
        markup: Option<&Document>,
        tiles: Option<Vec<u8>>,
    ) -> TrackPackage {
        use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, MAGIC};
        let pkg = TrackPackage::parse(crate::content::track_package::tests::OKAYAMA_LIKE.as_bytes()).unwrap();
        let fragment = |raw: Vec<u8>| Fragment::new(*b"temp", raw.len() as u64, 0x10, STORED, raw);
        let resource = |name: &str, kind: &str, fragments: Vec<Fragment>| Resource {
            name: name.into(),
            kind: swofty_formats::erp::kind(kind).unwrap(),
            unk: vec![0; 4],
            fragments,
            hash: [0; 16],
        };
        let mut header = [0u8; HEADER_LEN];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&3u32.to_le_bytes());
        let mut resources = vec![
            resource(&world_eaid("testring", "common"), "WEP", vec![fragment(vec![0])]),
            resource(
                "eaid://environment_package/tracks/testring/ai/testring_ai_track.aispline",
                "AISplineData",
                vec![fragment(line.to_bytes()), fragment(line.string_stats(1))],
            ),
        ];
        if let Some(tm) = markup {
            resources.push(resource(
                "eaid://environment_package/tracks/testring/wep/testring_common.trackmarkup",
                "TM",
                vec![fragment(tm.to_bytes()), fragment(tm.string_stats(1))],
            ));
        }
        if let Some(tiles) = tiles {
            resources.push(resource(
                "eaid://environment_package/tracks/testring/wep/testring_common.track",
                collision::KIND,
                vec![fragment(tiles)],
            ));
        }
        let bytes = Erp {
            header,
            version: 3,
            resources,
        }
        .to_bytes()
        .unwrap();
        std::fs::write(dir.join(&pkg.erp), bytes).unwrap();
        pkg
    }

    #[test]
    fn a_track_whose_ai_data_the_game_cannot_load_is_refused() {
        let dir = std::env::temp_dir().join(format!("swofty-place-unloadable-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let mut line = ailine::tests::aispline(|_| (-4.1, 3.0), 7);
        let starts = line.root.child_mut(b"corner_start_lines").unwrap();
        starts.children[0].set_attr(b"id", b"12");
        starts.children[0].set_attr(b"gate_id", b"0");
        let pkg = testring_with(&dir, &line);
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let Err(e) = place(&input, &dir.join("cache"), &Packer::default()) else {
            panic!("the track should be refused");
        };
        assert_eq!(
            e.to_string(),
            "Test Ring would crash F1 25 when a session on it starts: the game can't load the AI data in its \
             testring_ai_track.aispline, because corner start 12 starts at gate 0, the first gate of the lap, where no corner can start. Ask the track's \
             author to fix it. Turn Test Ring off in this profile, and set any race weekend that uses it back to \
             another track."
        );
        assert!(!dir.join("cache").exists(), "nothing is placed");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_track_with_a_gate_number_that_is_not_one_is_refused_with_its_file_and_gate() {
        let dir = std::env::temp_dir().join(format!("swofty-place-nan-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let mut line = ailine::tests::aispline(|_| (-4.1, 3.0), 7);
        let gates = line.root.child_mut(b"gates").unwrap();
        gates.children[3]
            .child_mut(b"position")
            .unwrap()
            .set_attr(b"x", b"nan");
        let pkg = testring_with(&dir, &line);
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let Err(e) = place(&input, &dir.join("cache"), &Packer::default()) else {
            panic!("the track should be refused");
        };
        assert_eq!(
            e.to_string(),
            "Test Ring would crash F1 25 when a session on it starts: the game can't load the AI data in its \
             testring_ai_track.aispline, because the position x of gate 3 is \"nan\", not a usable number. Ask the \
             track's author to fix it. Turn Test Ring off in this profile, and set any race weekend that uses it back \
             to another track."
        );
        assert!(!dir.join("cache").exists(), "nothing is placed");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_track_past_the_engine_limits_is_placed_with_warnings() {
        let dir = std::env::temp_dir().join(format!("swofty-place-limits-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let mut line = limits::tests::laid_out();
        let waypoints = &mut line.root.child_mut(b"gates").unwrap().children[3]
            .child_mut(b"waypoints")
            .unwrap()
            .children;
        let mut extra = waypoints[4].clone();
        extra.set_attr(b"id", b"9");
        waypoints.push(extra);
        let pkg = testring_with_markup(
            &dir,
            &line,
            Some(&limits::tests::markup(&["marshal_light_zone"; 22])),
        );
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let placement = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        assert_eq!(placement.lap_metres, Some(1950.0));
        let who = pkg.display_name();
        let gate = limits::waypoint_message(who, &["gate 3 has 10 waypoints".to_owned()]);
        assert!(placement.notes.contains(&gate), "{:?}", placement.notes);
        assert!(
            placement.notes.contains(&limits::marshal_message(who, 22)),
            "{:?}",
            placement.notes
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_track_with_too_detailed_collision_is_placed_with_a_warning() {
        let dir = std::env::temp_dir().join(format!("swofty-place-collision-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let tile = collision::tests::older_tile(&[60; 360]);
        let pack = collision::tests::jpak(&[("qt_10.vcqtc", tile)]);
        let pkg = testring_with_collision(&dir, &limits::tests::laid_out(), None, Some(pack));
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: false,
            cancel: &|| Ok(()),
        };
        let placement = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        let start = format!("{} has collision tiles too detailed", pkg.display_name());
        assert!(
            placement
                .notes
                .iter()
                .any(|n| n.starts_with(&start) && n.contains("qt_10.vcqtc (132480 bytes)")),
            "{:?}",
            placement.notes
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn collision_tiles_the_game_reads_wrong_are_mended_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("swofty-place-tiles-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let tiles = collision::tests::jpak(&[
            ("qt_01.vcqtc", tile_mend::tests::over_the_limit()),
            ("qt_10.vcqtc", collision::tests::older_tile(&[60; 4])),
        ]);
        let pkg = testring_with_collision(&dir, &limits::tests::laid_out(), None, Some(tiles.clone()));
        let on = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let off = PlaceInput {
            mend_tiles: false,
            ..on
        };
        let placed = |placement: &Placement| {
            let file = ErpFile::open(&placement.dir.join(track_file("testring"))).unwrap();
            let of_kind = |r: &&Resource| r.kind() == collision::KIND;
            let res = file
                .load(file.erp.resources.iter().find(of_kind).unwrap())
                .unwrap();
            res.fragments[0].data().unwrap()
        };
        let warned = |placement: &Placement| placement.notes.iter().any(|n| n.contains("collision tiles"));
        let cache = dir.join("cache");
        let packer = Packer::default();

        let plain = place(&off, &cache, &packer).unwrap();
        assert!(plain.mended.is_empty() && warned(&plain), "{:?}", plain.notes);
        assert_eq!(placed(&plain), tiles);

        let mended = place(&on, &cache, &packer).unwrap();
        assert_eq!(mended.mended, ["qt_01.vcqtc"]);
        assert!(!warned(&mended), "{:?}", mended.notes);
        assert!(mended.dir.to_string_lossy().ends_with("-tiles"));
        assert_ne!(mended.dir, plain.dir);
        assert!(
            collision::tiles_to_mend(&placed(&mended))
                .iter()
                .all(|t| !t.is_wrong())
        );

        assert_eq!(place(&on, &cache, &packer).unwrap(), mended);
        assert_eq!(place(&off, &cache, &packer).unwrap(), plain);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// As many tiles and leaves as the largest tracks have, all read; the test's own time bounds the check's.
    #[test]
    fn a_track_with_1600_collision_tiles_is_placed() {
        let dir = std::env::temp_dir().join(format!("swofty-place-many-tiles-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let mut tile = collision::tests::older_tile(&[22; 140]);
        tile.resize(6000, 0);
        let names: Vec<_> = (0..1600).map(|i| format!("qt_{i}.vcqtc")).collect();
        let tiles: Vec<_> = names.iter().map(|n| (n.as_str(), tile.clone())).collect();
        let pack = collision::tests::jpak(&tiles);
        let pkg = testring_with_collision(&dir, &limits::tests::laid_out(), None, Some(pack));
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let placement = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        assert!(placement.mended.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_track_within_the_engine_limits_gets_no_warning_of_them() {
        let dir = std::env::temp_dir().join(format!("swofty-place-in-limits-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let line = limits::tests::laid_out();
        let pkg = testring_with_markup(
            &dir,
            &line,
            Some(&limits::tests::markup(&["marshal_light_zone"; 21])),
        );
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let placement = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        assert_eq!(placement.lap_metres, Some(1950.0));
        assert!(
            !placement
                .notes
                .iter()
                .any(|n| n.contains("waypoints") || n.contains("marshal light zones")),
            "{:?}",
            placement.notes
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The stamp 1.13.17 gave a track in its natural place, with `tail` for its AI teams and season.
    fn stamp_of_1_13_17(input: &PlaceInput, tail: &str) -> String {
        let erp = input.dir.join(&input.pkg.erp);
        let meta = std::fs::metadata(&erp).unwrap();
        let mtime = meta
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let mut h = <sha2::Sha256 as sha2::Digest>::new();
        sha2::Digest::update(&mut h, serde_json::to_vec(input.pkg).unwrap());
        sha2::Digest::update(
            &mut h,
            format!(
                "{}|{}|{mtime}|natural|5|{}|split:false|{{}}{tail}",
                erp.display(),
                meta.len(),
                input.cars
            ),
        );
        crate::game_folder::baseline::hex(&sha2::Digest::finalize(h))[..16].to_owned()
    }

    fn missing_season(dir: &Path) -> SeasonAi {
        SeasonAi {
            package: "sw_2013_vehicle_package".into(),
            team: "cater".into(),
            refs: vec![Reference::new(
                "melbourne".into(),
                Original::new(dir.join("season.erp")),
                vec![("lotus".into(), Original::new(dir.join("stock.erp")))],
            )],
            later: Vec::new(),
            coarse_pace: false,
        }
    }

    #[test]
    fn a_placement_without_a_season_keeps_the_stamp_it_had() {
        let dir = std::env::temp_dir().join(format!("swofty-place-stamp-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = testring(&dir, |_| (-4.1, 3.0));
        let teams = [lotus_and_cater()];
        let shared = BTreeSet::new();
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &teams,
            season_ai: &[],
            split_ai: false,
            shared_ai: &shared,
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let ai = "|ai:f1_2025_vehicle_package/cater<f1_2025_vehicle_package/lotus|None";
        assert_eq!(stamp(&input).unwrap(), stamp_of_1_13_17(&input, ai));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_placement_with_a_season_from_before_is_out_of_date() {
        let dir = std::env::temp_dir().join(format!("swofty-place-old-season-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = testring(&dir, |_| (-4.1, 3.0));
        let season = [missing_season(&dir)];
        let shared = BTreeSet::new();
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &season,
            split_ai: false,
            shared_ai: &shared,
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let old = "|season:sw_2013_vehicle_package/cater@melbourne:None|lotus:None";
        assert_ne!(stamp(&input).unwrap(), stamp_of_1_13_17(&input, old));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn switching_a_season_on_and_off_places_in_the_folder_of_each() {
        let dir = std::env::temp_dir().join(format!("swofty-place-switch-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = testring(&dir, |_| (-4.1, 3.0));
        let season = [missing_season(&dir)];
        let shared = BTreeSet::new();
        let placed = |season_ai: &[SeasonAi]| {
            let input = PlaceInput {
                pkg: &pkg,
                dir: &dir,
                game: &dir,
                slot: None,
                cars: 22,
                worlds: &[],
                ai_teams: &[],
                season_ai,
                split_ai: false,
                shared_ai: &shared,
                ai_copies: &[],
                stock_lines: &BTreeMap::new(),
                mend_tiles: true,
                cancel: &|| Ok(()),
            };
            place(&input, &dir.join("cache"), &Packer::default()).unwrap().dir
        };
        let (off, on) = (placed(&[]), placed(&season));
        assert_ne!(off, on);
        assert_eq!(placed(&[]), off);
        assert_eq!(placed(&season), on);
        std::fs::remove_dir_all(&dir).ok();
    }

    fn opened() -> usize {
        OPENED.with(std::cell::Cell::get)
    }

    #[test]
    fn placing_an_unchanged_track_again_reads_only_what_it_kept() {
        let dir = std::env::temp_dir().join(format!("swofty-place-kept-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = testring(&dir, |_| (-4.1, 3.0));
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(dir.join(&pkg.erp))
            .unwrap()
            .set_modified(old)
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2100));
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let before = opened();
        let first = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        assert_eq!(first.spaced, ["pit"]);
        assert_eq!(
            place(&input, &dir.join("cache"), &Packer::default()).unwrap(),
            first
        );
        assert_eq!(
            opened() - before,
            1,
            "the second placement reads the kept findings, not the archive"
        );

        std::fs::write(first.dir.join(KEPT_FILE), b"{ not json").unwrap();
        assert_eq!(
            place(&input, &dir.join("cache"), &Packer::default()).unwrap(),
            first
        );
        assert_eq!(
            opened() - before,
            2,
            "unreadable kept findings place the track again"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn refused_findings_or_a_lost_mark_place_the_archive_again() {
        let dir = std::env::temp_dir().join(format!("swofty-place-refused-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = testring(&dir, |_| (-4.1, 3.0));
        std::thread::sleep(std::time::Duration::from_millis(2100));
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let placed = || place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        let first = placed();
        let archive = first.dir.join(&first.archive);
        let good = std::fs::read(&archive).unwrap();
        let spoil = || {
            std::fs::write(&archive, b"another placement's").unwrap();
            std::fs::write(archive.with_extension("sum"), b"its record").unwrap();
        };
        let healed = || {
            assert_eq!(placed(), first);
            assert!(std::fs::read(&archive).unwrap() == good);
            assert!(!archive.with_extension("sum").exists());
            assert!(first.dir.join(".done").is_file());
        };

        spoil();
        std::fs::write(first.dir.join(KEPT_FILE), b"{ not json").unwrap();
        healed();

        spoil();
        std::fs::remove_file(first.dir.join(".done")).unwrap();
        healed();

        crate::durable::tests::zero_in_place(&archive, 0);
        healed();

        let file = std::fs::File::options().write(true).open(&archive).unwrap();
        file.set_len(good.len() as u64 / 2).unwrap();
        drop(file);
        healed();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_removal_that_stops_part_way_has_taken_the_mark() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("swofty-place-remove-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let held = dir.join("held");
        std::fs::create_dir_all(&held).unwrap();
        std::fs::write(held.join("track.erp"), b"x").unwrap();
        std::fs::write(dir.join(".done"), b"").unwrap();
        std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o500)).unwrap();
        // Root removes it anyway.
        remove_placed(&dir).ok();
        assert!(!dir.join(".done").exists());
        std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o700)).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The archive is rewritten in place with a pit lane that needs no fix, keeping its size and its old
    /// modified time, as `cp -p` over it would: only its change time tells it apart.
    #[test]
    fn a_track_archive_restored_in_place_with_its_old_times_is_read_again() {
        let dir = std::env::temp_dir().join(format!("swofty-place-restore-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = testring(&dir, |_| (-1.5, 6.0));
        let erp = dir.join(&pkg.erp);
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&erp)
            .unwrap()
            .set_modified(old)
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2100));
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let before = opened();
        let first = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        assert_eq!(first.spaced, ["pit"]);
        let size = std::fs::metadata(&erp).unwrap().len();
        testring(&dir, |n| if n < 6 { (-1.5, 6.0) } else { (-6.0, 1.5) });
        std::fs::File::options()
            .write(true)
            .open(&erp)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert_eq!(std::fs::metadata(&erp).unwrap().len(), size);
        let again = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        assert_eq!(opened() - before, 2);
        assert!(again.spaced.is_empty(), "{:?}", again.spaced);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_second_placement_takes_its_frames_from_the_cache() {
        use crate::erp::pack::frame_cache;
        use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, MAGIC};
        let dir = std::env::temp_dir().join(format!("swofty-place-frames-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = TrackPackage::parse(crate::content::track_package::tests::OKAYAMA_LIKE.as_bytes()).unwrap();
        let spline = "eaid://environment_package/tracks/testring/ai/testring_ai_track.aispline";
        let mut line = ailine::tests::aispline(|_| (-4.1, 3.0), 7);
        line.root.children.push(swofty_formats::bxml::Element {
            kind: swofty_formats::bxml::Kind::Element,
            pad: 0,
            name: b"padding".to_vec(),
            attrs: vec![(
                b"value".to_vec(),
                (0..20u32 << 10).map(|i| b'0' + (i % 7) as u8).collect(),
            )],
            children: Vec::new(),
            end_pad: 0,
        });
        let line = line.to_bytes();
        assert!(
            line.len() > 16 << 10,
            "the spline is {} bytes, under the cached size",
            line.len()
        );
        let mut header = [0u8; HEADER_LEN];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&3u32.to_le_bytes());
        let world = Resource {
            name: world_eaid("testring", "common"),
            kind: swofty_formats::erp::kind("WEP").unwrap(),
            unk: vec![0; 4],
            fragments: vec![Fragment::new(*b"temp", 1, 0x10, STORED, vec![0])],
            hash: [0; 16],
        };
        let bytes = Erp {
            header,
            version: 3,
            resources: vec![world, frame_cache::zstd_resource(spline, "AISplineData", &line)],
        }
        .to_bytes()
        .unwrap();
        std::fs::write(dir.join(&pkg.erp), bytes).unwrap();
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 22,
            worlds: &[],
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let packer = Packer::cached(dir.join("zstd"));
        let spline_of = |placement: &Placement| {
            let placed = std::fs::read(placement.dir.join(&placement.archive)).unwrap();
            let file = Erp::parse(&placed).unwrap();
            let res = file.resources.into_iter().find(|r| r.name == spline).unwrap();
            (frame_cache::marked_in(&placed), res.fragments[0].data().unwrap())
        };
        let first = place(&input, &dir.join("first"), &packer).unwrap();
        assert_eq!(first.spaced, ["pit"]);
        let (marked, placed) = spline_of(&first);
        assert_eq!(marked, 0);
        assert_eq!(frame_cache::mark(&dir.join("zstd")), 1);
        let second = place(&input, &dir.join("second"), &packer).unwrap();
        assert_eq!(spline_of(&second), (1, placed));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn natural_groups_come_from_the_archive() {
        let t = "eaid://environment_package/tracks/okayama";
        let names = [
            format!("{t}/wep/okayama_f1.wep"),
            format!("{t}/wep/okayama_common.wep?event_graph"),
            format!("{t}/wep/okayama_common.wep"),
            format!("{t}/probes/probes_garage_02.shprobes"),
            format!("{t}/probes/key0_2019.diffuse.dds"),
            format!("{t}/ai/f1_2025_vehicle_package/mclaren/mclaren.acpd"),
            format!("{t}/ai/f1_2025_vehicle_package/mclaren/mclaren.brpd"),
            format!("{t}/ai/okayama_ai_track.aispline"),
            "eaid://environment_package/tracks/sepang/wep/sepang_f1.wep".into(),
        ];
        let g = "asset_groups/environment_package/tracks/okayama";
        assert_eq!(
            track_groups("okayama", names.iter().map(String::as_str)),
            [
                format!("{g}/okayama.assetgroup"),
                format!("{g}/wep/okayama_common.assetgroup"),
                format!("{g}/wep/okayama_f1.assetgroup"),
                format!("{g}/bake/okayama_ao.bake.assetgroup"),
                format!("{g}/bake/okayama_light_list.bake.assetgroup"),
                format!("{g}/bake/okayama_radiance.bake.assetgroup"),
                format!("{g}/probes/config.ddgi.assetgroup"),
                format!("{g}/probes/key_2019.assetgroup"),
                format!("{g}/probes/probes_garage_02.assetgroup"),
                format!("{g}/ai/f1_2025_vehicle_package/mclaren/mclaren.assetgroup"),
            ]
        );
        assert_eq!(
            track_file("okayama"),
            "2025_asset_groups/environment_package/tracks/okayama/okayama.erp"
        );
    }

    const MOD_GROUP: &str =
        "asset_groups/mod_environment_package/tracks/[FILENAME]/wep/[FILENAME]_x.assetgroup";
    const MOD_ERI: &str = "eaid://mod_environment_package/tracks/[FILENAME]/wep/[FILENAME]_x.wep";

    fn world_archive(dir: &Path, pkg: &TrackPackage, extra: &[String]) {
        use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, MAGIC};
        use swofty_formats::pkg::{Arr, Obj, Val};
        let fragment = |raw: Vec<u8>| Fragment::new(*b"temp", raw.len() as u64, 0x10, STORED, raw);
        let resource = |name: &str, kind: &str, data: Vec<u8>| Resource {
            name: name.into(),
            kind: swofty_formats::erp::kind(kind).unwrap(),
            unk: vec![0; 4],
            fragments: vec![fragment(data)],
            hash: [0; 16],
        };
        let world = |eaid: &str| {
            let name = eaid.rsplit('/').next().unwrap().trim_end_matches(".wep");
            let root = Obj::new(vec![
                (Val::str("name"), Node::Val(Val::str(name))),
                (
                    Val::str("event_graph"),
                    Node::Val(Val::str(format!("{eaid}?event_graph"))),
                ),
                (Val::str("layers"), Node::Arr(Arr::new(Vec::new()))),
            ]);
            let pkg = Pkg {
                name: *b"WRLD",
                root: Node::Obj(root),
                vca: Vec::new(),
                layout: None,
            };
            [
                resource(eaid, "World", pkg.to_bytes().unwrap()),
                resource(&format!("{eaid}?event_graph"), "EventGraph", vec![1]),
            ]
        };
        let mut header = [0u8; HEADER_LEN];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&3u32.to_le_bytes());
        let eaids = ["common", "f1", GRID_WORLD]
            .iter()
            .map(|v| world_eaid("testring", v))
            .chain(extra.iter().cloned());
        let bytes = Erp {
            header,
            version: 3,
            resources: eaids.flat_map(|e| world(&e)).collect(),
        }
        .to_bytes()
        .unwrap();
        std::fs::write(dir.join(&pkg.erp), bytes).unwrap();
    }

    fn place_with_worlds(name: &str, extra: &[String]) -> (Placement, ErpFile) {
        let dir = std::env::temp_dir().join(format!("swofty-place-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = TrackPackage::parse(crate::content::track_package::tests::OKAYAMA_LIKE.as_bytes()).unwrap();
        world_archive(&dir, &pkg, extra);
        let worlds = [LayerWorld::new(MOD_GROUP, MOD_ERI).unwrap()];
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 0,
            worlds: &worlds,
            ai_teams: &[],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let placement = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        let placed = ErpFile::open(&placement.dir.join(&placement.archive)).unwrap();
        (placement, placed)
    }

    fn lotus_and_cater() -> AiTeam {
        AiTeam {
            package: "f1_2025_vehicle_package".into(),
            team: "cater".into(),
            from_package: "f1_2025_vehicle_package".into(),
            from: "lotus".into(),
            or: None,
        }
    }

    fn own_team(team: &str, from: &str) -> AiTeam {
        AiTeam {
            package: "sw_2013_vehicle_package".into(),
            team: team.into(),
            from_package: STOCK_AI.into(),
            from: from.into(),
            or: (from != STAND_IN_TEAM).then(|| STAND_IN_TEAM.into()),
        }
    }

    fn unreadable_pkg() -> Vec<u8> {
        let mut data = b"!pkgAITP".to_vec();
        data.extend([0x10, 0, 0, 0x80, 0x20, 0, 0, 0x80]);
        data.extend(b"!xyz lotus");
        data
    }

    #[test]
    fn team_stand_ins_are_built_at_the_same_time_and_kept_in_order() {
        let (send, receive) = std::sync::mpsc::channel();
        let receive = Mutex::new(receive);
        let out = in_parallel(&[0, 1, 2], 2, |i| {
            match i {
                0 => receive
                    .lock()
                    .unwrap()
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .is_ok(),
                1 => send.send(()).is_ok(),
                _ => true,
            }
            .then_some(*i)
        });
        assert_eq!(out, [Some(0), Some(1), Some(2)]);
    }

    #[test]
    fn a_cancelled_placement_stops_before_the_next_team_and_keeps_no_result() {
        let dir = std::env::temp_dir().join(format!("swofty-place-cancel-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = TrackPackage::parse(crate::content::track_package::tests::OKAYAMA_LIKE.as_bytes()).unwrap();
        world_archive(&dir, &pkg, &[]);
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 0,
            worlds: &[],
            ai_teams: &[lotus_and_cater()],
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Err(Error::Cancelled),
        };
        let placed = place(&input, &dir.join("cache"), &Packer::default());
        let kept = dir.join("cache").exists();
        std::fs::remove_dir_all(&dir).ok();
        assert!(matches!(placed, Err(Error::Cancelled)));
        assert!(!kept, "a cancelled build left a result for the next one");
    }

    #[test]
    fn a_track_placed_on_several_threads_is_the_same_bytes() {
        let teams = [
            lotus_and_cater(),
            own_team("alpha", "mclaren"),
            own_team("bravo", "williams"),
            own_team("charlie", "ferrari"),
            own_team("delta", "lotus"),
        ];
        let placed = |threads: usize| {
            STAND_IN_THREADS.with(|n| n.set(Some(threads)));
            let name = format!("threads-{threads}");
            let (placement, file) = place_with_ai_teams(&name, &["lotus", "mclaren", "williams"], &teams);
            STAND_IN_THREADS.with(|n| n.set(None));
            let bytes = std::fs::read(&file.path).unwrap();
            (bytes, placement.ai_aliases, placement.notes)
        };
        let one = placed(1);
        assert_eq!(one.1.len(), 5);
        assert_eq!(placed(4), one);
    }

    fn place_with_ai(name: &str, teams: &[&str]) -> (Placement, ErpFile) {
        place_with_ai_teams(name, teams, &[lotus_and_cater()])
    }

    fn place_with_ai_teams(name: &str, teams: &[&str], ai_teams: &[AiTeam]) -> (Placement, ErpFile) {
        place_ai(name, teams, ai_teams, false, &[])
    }

    fn place_ai(
        name: &str,
        teams: &[&str],
        ai_teams: &[AiTeam],
        split_ai: bool,
        shared: &[&str],
    ) -> (Placement, ErpFile) {
        use swofty_formats::erp::Fragment;
        use swofty_formats::pkg::{Obj, Val};
        let dir = std::env::temp_dir().join(format!("swofty-place-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = TrackPackage::parse(crate::content::track_package::tests::OKAYAMA_LIKE.as_bytes()).unwrap();
        world_archive(&dir, &pkg, &[]);
        let resource = |name: String, kind: &str, raw: Vec<u8>| Resource {
            name,
            kind: swofty_formats::erp::kind(kind).unwrap(),
            unk: vec![0; 4],
            fragments: vec![Fragment::new(*b"temp", raw.len() as u64, 0x10, STORED, raw)],
            hash: [0; 16],
        };
        let mut ai = Vec::new();
        for team in teams {
            let at = ai_dir("testring", "f1_2025_vehicle_package", team);
            let wear = Pkg {
                name: *b"TTWD",
                root: Node::Obj(Obj::new(vec![
                    (Val::str("car"), Node::Val(Val::str(*team))),
                    (Val::str("track"), Node::Val(Val::str("testring"))),
                ])),
                vca: Vec::new(),
                layout: None,
            };
            ai.push(resource(
                format!("{at}{team}.tyre_wear"),
                "TyreWearData",
                wear.to_bytes().unwrap(),
            ));
            ai.push(resource(format!("{at}{team}.vp_times"), "VPTimes", vec![7, 7, 7]));
            ai.push(resource(
                format!("{at}{team}.thpd"),
                "AIThrottle",
                unreadable_pkg(),
            ));
        }
        let path = dir.join(&pkg.erp);
        let base = ErpFile::open(&path).unwrap();
        let entries = base
            .erp
            .resources
            .iter()
            .map(Entry::Copy)
            .chain(ai.into_iter().map(Entry::Owned))
            .collect();
        let tmp = dir.join("with-ai.erp");
        base.write(entries, &tmp).unwrap();
        drop(base);
        std::fs::rename(&tmp, &path).unwrap();
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 0,
            worlds: &[],
            ai_teams,
            season_ai: &[],
            split_ai,
            shared_ai: &shared.iter().map(|s| (*s).to_owned()).collect(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let placement = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        let placed = ErpFile::open(&placement.dir.join(&placement.archive)).unwrap();
        (placement, placed)
    }

    fn names(path: &Path) -> Vec<String> {
        let file = ErpFile::open(path).unwrap();
        file.erp.resources.iter().map(|r| r.name.clone()).collect()
    }

    fn team_rel(folder: &str) -> String {
        ai_file("testring", folder)
    }

    #[test]
    fn each_ai_folder_of_an_added_track_goes_in_an_archive_of_its_own() {
        let stand_ins = [
            lotus_and_cater(),
            own_team("mclaren", "mclaren"),
            own_team("williams", "williams"),
        ];
        let (placement, main) = place_ai(
            "ai-split",
            &["lotus", "mclaren", "williams"],
            &stand_ins,
            true,
            &[],
        );
        let folders = [
            "f1_2025_vehicle_package/cater",
            "f1_2025_vehicle_package/lotus",
            "f1_2025_vehicle_package/mclaren",
            "f1_2025_vehicle_package/williams",
            "sw_2013_vehicle_package/mclaren",
            "sw_2013_vehicle_package/williams",
        ];
        assert_eq!(placement.ai_files.keys().collect::<Vec<_>>(), folders);
        assert!(!main.erp.resources.iter().any(|r| r.name.contains("/ai/")));
        assert!(
            main.erp
                .resources
                .iter()
                .any(|r| r.name == world_eaid("testring", "common"))
        );
        for folder in folders {
            let rel = team_rel(folder);
            let held = names(&placement.dir.join(&rel));
            let prefix = format!("{EAID}environment_package/tracks/testring/ai/{folder}/");
            assert_eq!(held.len(), 3, "{folder}: {held:?}");
            assert!(held.iter().all(|n| n.starts_with(&prefix)), "{held:?}");
            assert!(placement.added.contains_key(&rel), "{:?}", placement.added);
            let group = track_group(
                "testring",
                &format!("ai/{folder}/{}", folder.split('/').next_back().unwrap()),
            );
            assert!(placement.groups.contains(&group), "{group}");
            assert_eq!(group_erp(&placement.ai_files, &placement.archive, &group), rel);
        }
        let group = track_group("testring", "testring");
        assert_eq!(
            group_erp(&placement.ai_files, &placement.archive, &group),
            placement.archive
        );
    }

    #[test]
    fn an_ai_folder_that_leaves_the_track_gets_no_archive() {
        let name =
            |folder: &str| format!("{EAID}environment_package/tracks/testring/ai/{folder}/line.spline?ai");
        assert_eq!(
            ai_folder("testring", &name("f1_2025_vehicle_package/lotus")),
            Some("f1_2025_vehicle_package/lotus")
        );
        for folder in [
            "../..",
            "../lotus",
            "f1_2025_vehicle_package/..",
            "./lotus",
            "/lotus",
            "f1_2025_vehicle_package/",
            r"..\..\x/lotus",
            r"f1_2025_vehicle_package/..\..\lotus",
            "C:/lotus",
            "f1_2025_vehicle_package/nul",
        ] {
            assert_eq!(ai_folder("testring", &name(folder)), None, "{folder}");
        }
    }

    #[test]
    fn an_ai_folder_another_addon_registers_or_puts_stays_in_the_track_archive() {
        let shared = shared_ai(
            "testring",
            [
                "asset_groups/environment_package/tracks/testring/ai/f1_2025_vehicle_package/lotus/lotus.assetgroup",
                "asset_groups/environment_package/tracks/other/ai/f1_2025_vehicle_package/cater/cater.assetgroup",
            ],
            [
                "2025_asset_groups/environment_package/tracks/TestRing/ai/sw_2013_vehicle_package/mclaren/mclaren.erp",
            ],
        );
        assert_eq!(
            shared.iter().collect::<Vec<_>>(),
            ["f1_2025_vehicle_package/lotus", "sw_2013_vehicle_package/mclaren"]
        );
        let (placement, main) = place_ai(
            "ai-shared",
            &["lotus", "mclaren"],
            &[],
            true,
            &["f1_2025_vehicle_package/lotus"],
        );
        assert_eq!(
            placement.ai_files.keys().collect::<Vec<_>>(),
            ["f1_2025_vehicle_package/mclaren"]
        );
        let kept: Vec<_> = main
            .erp
            .resources
            .iter()
            .filter(|r| r.name.contains("/ai/"))
            .collect();
        assert_eq!(kept.len(), 3);
        assert!(kept.iter().all(|r| r.name.contains("/lotus/")));
    }

    #[test]
    fn splitting_the_whole_archive_later_writes_the_same_files_as_placing_it_split() {
        let teams = [lotus_and_cater()];
        let (split, _) = place_ai("ai-split-now", &["lotus"], &teams, true, &[]);
        let (whole, _) = place_ai("ai-split-later", &["lotus"], &teams, false, &[]);
        assert!(
            !whole
                .added
                .contains_key(&team_rel("f1_2025_vehicle_package/lotus"))
        );
        let out = whole.dir.join("later");
        let written = split_archive(
            &whole.dir.join(&whole.archive),
            "testring",
            &whole.ai_files,
            &out,
            &whole.archive,
        )
        .unwrap();
        assert_eq!(written, split.ai_files.values().cloned().collect::<Vec<_>>());
        for rel in std::iter::once(&split.archive).chain(&written) {
            assert_eq!(
                std::fs::read(out.join(rel)).unwrap(),
                std::fs::read(split.dir.join(rel)).unwrap(),
                "{rel}"
            );
        }
    }

    #[test]
    fn a_track_placed_again_from_what_it_kept_has_the_same_ai_stand_ins() {
        let (first, _) = place_with_ai("ai-kept", &["lotus"]);
        let dir = first.dir.parent().unwrap().parent().unwrap().to_path_buf();
        let pkg = TrackPackage::parse(crate::content::track_package::tests::OKAYAMA_LIKE.as_bytes()).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(dir.join(&pkg.erp))
            .unwrap()
            .set_modified(old)
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2100));
        let teams = [lotus_and_cater()];
        let input = PlaceInput {
            pkg: &pkg,
            dir: &dir,
            game: &dir,
            slot: None,
            cars: 0,
            worlds: &[],
            ai_teams: &teams,
            season_ai: &[],
            split_ai: false,
            shared_ai: &BTreeSet::new(),
            ai_copies: &[],
            stock_lines: &BTreeMap::new(),
            mend_tiles: true,
            cancel: &|| Ok(()),
        };
        let before = opened();
        let read = place(&input, &dir.join("cache"), &Packer::default()).unwrap();
        assert_eq!(read.ai_aliases.len(), 1);
        assert_eq!(
            place(&input, &dir.join("cache"), &Packer::default()).unwrap(),
            read
        );
        assert_eq!(
            opened() - before,
            1,
            "the second placement reads the kept findings, not the archive"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_addon_ai_team_gets_the_track_data_of_the_team_its_row_copies() {
        let (placement, placed) = place_with_ai("ai-team", &["lotus", "mclaren"]);
        let t = "eaid://environment_package/tracks/testring/ai/f1_2025_vehicle_package";
        let wear = placed
            .load(placed.erp.find(&format!("{t}/cater/cater.tyre_wear")).unwrap())
            .unwrap();
        let doc = Pkg::parse(&wear.fragments[0].data().unwrap()).unwrap();
        let text = |k: &str| doc.root.as_obj()?.get(k)?.as_val()?.as_str().map(str::to_owned);
        assert_eq!(text("car").as_deref(), Some("cater"));
        assert_eq!(text("track").as_deref(), Some("testring"));
        let times = placed
            .load(placed.erp.find(&format!("{t}/cater/cater.vp_times")).unwrap())
            .unwrap();
        assert_eq!(times.fragments[0].data().unwrap(), [7, 7, 7]);
        let throttle = placed
            .load(placed.erp.find(&format!("{t}/cater/cater.thpd")).unwrap())
            .unwrap();
        assert!(Pkg::parse(&unreadable_pkg()).is_err());
        assert_eq!(throttle.fragments[0].data().unwrap(), unreadable_pkg());
        assert!(placed.erp.find(&format!("{t}/lotus/lotus.tyre_wear")).is_ok());
        let group = lotus_and_cater().group("testring");
        assert_eq!(
            group,
            "asset_groups/environment_package/tracks/testring/ai/f1_2025_vehicle_package/cater/cater.assetgroup"
        );
        assert_eq!(placement.groups.iter().filter(|g| **g == group).count(), 1);
        assert_eq!(
            placement
                .ai_aliases
                .get("f1_2025_vehicle_package/cater")
                .map(String::as_str),
            Some("f1_2025_vehicle_package/lotus")
        );
        std::fs::remove_dir_all(placement.dir.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn an_ai_team_the_track_has_or_cannot_copy_is_left_alone() {
        let (placement, placed) = place_with_ai("ai-own", &["lotus", "cater"]);
        let t = "eaid://environment_package/tracks/testring/ai/f1_2025_vehicle_package";
        let wear = placed
            .load(placed.erp.find(&format!("{t}/cater/cater.tyre_wear")).unwrap())
            .unwrap();
        let doc = Pkg::parse(&wear.fragments[0].data().unwrap()).unwrap();
        let car = doc
            .root
            .as_obj()
            .and_then(|o| o.get("car")?.as_val()?.as_str().map(str::to_owned));
        assert_eq!(car.as_deref(), Some("cater"));
        assert!(placement.ai_aliases.is_empty());
        std::fs::remove_dir_all(placement.dir.parent().unwrap().parent().unwrap()).ok();

        let (placement, placed) = place_with_ai("ai-none", &["mclaren"]);
        assert!(placed.erp.find(&format!("{t}/cater/cater.tyre_wear")).is_err());
        assert!(placement.ai_aliases.is_empty());
        assert_eq!(
            placement.notes,
            [
                "no AI data can stand in for f1_2025_vehicle_package/cater: the track has none for f1_2025_vehicle_package/lotus"
            ]
        );
        std::fs::remove_dir_all(placement.dir.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn ai_teams_are_the_ai_rows_copied_from_another_team() {
        use swofty_formats::gvdb::Record;
        let mut db = Gvdb::default();
        let mut text = |key: &str, value: &str| db.records.push(Record::new(key, 2, value));
        let t = "ai.asset_data.f1_2025_vehicle_package.asset_data";
        text(&format!("{t}_9._metadata_"), "lotus");
        text(&format!("{t}_16._metadata_"), "cater");
        text("entrants.drivers.driver_3._metadata_", "max");
        text("entrants.drivers.driver_40._metadata_", "sw13_max");
        let copies = [
            (format!("{t}_9"), format!("{t}_16")),
            (
                "entrants.drivers.driver_3".to_owned(),
                "entrants.drivers.driver_40".to_owned(),
            ),
        ];
        assert_eq!(
            ai_teams(
                &db,
                &Gvdb::default(),
                copies.iter().map(|(a, b)| (a.as_str(), b.as_str()))
            ),
            [lotus_and_cater()]
        );
    }

    fn vehicle_packages(db: &mut Gvdb, folders: &[&str]) {
        use swofty_formats::gvdb::Record;
        let t = "entrants.vehicles.vehicle_packages";
        db.records.push(Record::new(
            &format!("{t}._vehicle_package_instancecount_"),
            0,
            folders.len().to_string(),
        ));
        for (i, f) in folders.iter().enumerate() {
            db.records.push(Record::new(
                &format!("{t}.vehicle_package_{i}.ai_package_folder"),
                2,
                *f,
            ));
        }
    }

    #[test]
    fn the_teams_of_an_addons_own_ai_folder_stand_in_with_the_stock_teams() {
        use swofty_formats::gvdb::Record;
        let mut stock = Gvdb::default();
        vehicle_packages(&mut stock, &[STOCK_AI, "f1cg_f1_2013_vehicle_package"]);
        let mut db = Gvdb::default();
        vehicle_packages(&mut db, &[STOCK_AI, "sw_2013_vehicle_package"]);
        let mut text = |key: &str, value: &str| db.records.push(Record::new(key, 2, value));
        let s = "ai.asset_data.sw_2013_vehicle_package";
        text(&format!("{s}._asset_data_instancecount_"), "4");
        for (i, team) in ["mclaren", "lotus", "cater", "manor"].iter().enumerate() {
            text(&format!("{s}.asset_data_{i}._metadata_"), team);
        }
        let f = "ai.asset_data.f1_2025_vehicle_package.asset_data";
        text(&format!("{f}_9._metadata_"), "lotus");
        text(&format!("{f}_16._metadata_"), "cater");
        let copies = [
            (format!("{f}_9"), format!("{f}_16")),
            (format!("{s}.asset_data_1"), format!("{s}.asset_data_3")),
        ];
        assert_eq!(
            own_ai_folders(&db, &stock).into_iter().collect::<Vec<_>>(),
            ["sw_2013_vehicle_package"]
        );
        let mut want = vec![
            lotus_and_cater(),
            own_team("cater", "cater"),
            own_team("lotus", "lotus"),
            own_team("manor", "lotus"),
            own_team("mclaren", "mclaren"),
        ];
        want.sort();
        assert_eq!(
            ai_teams(&db, &stock, copies.iter().map(|(a, b)| (a.as_str(), b.as_str()))),
            want
        );
    }

    #[test]
    fn an_own_ai_folder_gets_the_tracks_stock_data_under_its_team_names() {
        let teams = [own_team("mclaren", "mclaren"), own_team("cater", "cater")];
        let (placement, placed) = place_with_ai_teams("ai-own-folder", &["lotus", "mclaren"], &teams);
        let t = "eaid://environment_package/tracks/testring/ai";
        let car = |at: &str| {
            let wear = placed.load(placed.erp.find(at).unwrap()).unwrap();
            let doc = Pkg::parse(&wear.fragments[0].data().unwrap()).unwrap();
            doc.root
                .as_obj()
                .and_then(|o| o.get("car")?.as_val()?.as_str().map(str::to_owned))
        };
        assert_eq!(
            car(&format!("{t}/sw_2013_vehicle_package/mclaren/mclaren.tyre_wear")).as_deref(),
            Some("mclaren")
        );
        assert_eq!(
            car(&format!("{t}/sw_2013_vehicle_package/cater/cater.tyre_wear")).as_deref(),
            Some("cater")
        );
        let times = placed
            .load(
                placed
                    .erp
                    .find(&format!("{t}/sw_2013_vehicle_package/cater/cater.vp_times"))
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(times.fragments[0].data().unwrap(), [7, 7, 7]);
        assert_eq!(
            car(&format!("{t}/{STOCK_AI}/lotus/lotus.tyre_wear")).as_deref(),
            Some("lotus")
        );
        for team in &teams {
            assert_eq!(
                placement
                    .groups
                    .iter()
                    .filter(|g| **g == team.group("testring"))
                    .count(),
                1
            );
        }
        let alias = |k: &str| placement.ai_aliases.get(k).map(String::as_str);
        assert_eq!(
            alias("sw_2013_vehicle_package/mclaren"),
            Some("f1_2025_vehicle_package/mclaren")
        );
        assert_eq!(
            alias("sw_2013_vehicle_package/cater"),
            Some("f1_2025_vehicle_package/lotus")
        );
        assert!(placement.notes.is_empty(), "{:?}", placement.notes);
        std::fs::remove_dir_all(placement.dir.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn ai_alias_lines_are_one_per_folder() {
        let aliases: BTreeMap<String, String> = [
            ("f1_2025_vehicle_package/cater", "f1_2025_vehicle_package/lotus"),
            ("sw_2012_vehicle_package/cater", "f1_2025_vehicle_package/lotus"),
            ("sw_2012_vehicle_package/hrt12", "f1_2025_vehicle_package/lotus"),
            (
                "sw_2012_vehicle_package/mclaren",
                "f1_2025_vehicle_package/mclaren",
            ),
            (
                "sw_2013_vehicle_package/mclaren",
                "f1_2025_vehicle_package/mclaren",
            ),
            (
                "sw_2013_vehicle_package/redbull",
                "f1_2025_vehicle_package/redbull",
            ),
        ]
        .into_iter()
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
        .collect();
        assert_eq!(
            ai_alias_lines(&aliases),
            [
                "AI data for f1_2025_vehicle_package/cater stands in with the track's f1_2025_vehicle_package/lotus",
                "AI data for 3 teams of sw_2012_vehicle_package stands in with the track's f1_2025_vehicle_package \
                 data of the team of the same name; cater, hrt12 with lotus's",
                "AI data for 2 teams of sw_2013_vehicle_package stands in with the track's f1_2025_vehicle_package \
                 data of the team of the same name",
            ]
        );
    }

    #[test]
    fn added_track_rows_get_the_difficulties_of_an_own_ai_folder_from_their_stock_ones() {
        use swofty_formats::gvdb::Record;
        let mut db = Gvdb::default();
        let mut put = |key: String, tag: u8, value: &str| db.records.push(Record::new(&key, tag, value));
        put("tracks._Track_instancecount_".into(), 0, "3");
        let d = |row: usize, folder: &str, field: &str| {
            format!("tracks.Track_{row}.ai_track_difficulties.{folder}.{field}")
        };
        for (row, code) in ["bahrain", "testring", "okayama"].iter().enumerate() {
            put(format!("tracks.Track_{row}._metadata_"), 2, code);
            put(d(row, STOCK_AI, "time"), 8, "91.5,89.2");
            put(d(row, STOCK_AI, "max_slider_position"), 0, "110");
        }
        put(d(0, "sw_2013_vehicle_package", "time"), 8, "95.1,92.7");
        put(d(0, "sw_2013_vehicle_package", "max_slider_position"), 0, "110");
        let folders: BTreeSet<String> = ["sw_2013_vehicle_package".to_owned()].into();
        let given = difficulty_stand_ins(&mut db, &folders, &["bahrain", "testring"]);
        assert_eq!(
            given,
            [("testring".to_owned(), "sw_2013_vehicle_package".to_owned())]
        );
        let get = |key: String| db.get(&key).map(|r| (r.tag, r.text().into_owned()));
        assert_eq!(
            get(d(1, "sw_2013_vehicle_package", "time")),
            Some((8, "91.5,89.2".into()))
        );
        assert_eq!(
            get(d(1, "sw_2013_vehicle_package", "max_slider_position")),
            Some((0, "110".into()))
        );
        assert_eq!(
            get(d(0, "sw_2013_vehicle_package", "time")),
            Some((8, "95.1,92.7".into()))
        );
        assert_eq!(get(d(2, "sw_2013_vehicle_package", "time")), None);
        assert!(difficulty_stand_ins(&mut db, &folders, &["testring"]).is_empty());
    }

    #[test]
    fn an_addon_layer_world_gets_a_stand_in_on_an_added_track() {
        let (placement, placed) = place_with_worlds("layer-world", &[]);
        let eri = "eaid://mod_environment_package/tracks/testring/wep/testring_x.wep";
        assert_eq!(
            placement
                .aliases
                .get("mod_environment_package/tracks/testring/wep/testring_x")
                .map(String::as_str),
            Some("testring_f1_26_myteam")
        );
        let group = "asset_groups/mod_environment_package/tracks/testring/wep/testring_x.assetgroup";
        assert_eq!(placement.groups.iter().filter(|g| *g == group).count(), 1);
        let world = placed.load(placed.erp.find(eri).unwrap()).unwrap();
        let pkg = Pkg::parse(&world.fragments[0].data().unwrap()).unwrap();
        let root = pkg.root.as_obj().unwrap();
        let text = |k: &str| {
            root.get(k)
                .and_then(Node::as_val)
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        };
        assert_eq!(text("name").as_deref(), Some("testring_x"));
        assert_eq!(text("event_graph"), Some(format!("{eri}?event_graph")));
        assert!(placed.erp.find(&format!("{eri}?event_graph")).is_ok());
        std::fs::remove_dir_all(placement.dir.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn a_track_that_ships_the_layer_world_keeps_its_own() {
        let eri = "eaid://mod_environment_package/tracks/testring/wep/testring_x.wep";
        let (placement, placed) = place_with_worlds("own-layer-world", &[eri.to_owned()]);
        assert!(placement.aliases.keys().all(|k| !k.ends_with("testring_x")));
        assert_eq!(placed.erp.resources.iter().filter(|r| r.name == eri).count(), 1);
        assert!(placement.groups.contains(
            &"asset_groups/mod_environment_package/tracks/testring/wep/testring_x.assetgroup".into()
        ));
        std::fs::remove_dir_all(placement.dir.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn layer_worlds_skip_the_stock_worlds_and_groups_an_addon_registers() {
        use swofty_formats::gvdb::Record;
        let stock_group =
            "asset_groups/environment_package/tracks/[FILENAME]/wep/[FILENAME]_f1_26.assetgroup";
        let rows = [
            ("f1_26", stock_group.to_owned(), world_eaid(FILENAME, "f1_26")),
            ("mod_a", MOD_GROUP.to_owned(), MOD_ERI.to_owned()),
            ("mod_b", MOD_GROUP.to_owned(), MOD_ERI.to_owned()),
        ];
        let mut records = vec![Record::new(
            &format!("{TRACK_LAYERS}._TrackLayer_instancecount_"),
            0,
            rows.len().to_string(),
        )];
        for (i, (label, group, eri)) in rows.iter().enumerate() {
            let row = format!("{TRACK_LAYERS}.TrackLayer_{i}");
            records.push(Record::new(&format!("{row}._metadata_"), 4, *label));
            records.push(Record::new(&format!("{row}.worldAssetGroup"), 4, group.as_str()));
            records.push(Record::new(&format!("{row}.worldEri"), 4, eri.as_str()));
        }
        let worlds = layer_worlds(&Gvdb::new(records));
        assert_eq!(worlds, [LayerWorld::new(MOD_GROUP, MOD_ERI).unwrap()]);
        let registered = "asset_groups/mod_environment_package/tracks/monaco/wep/monaco_x.assetgroup";
        assert!(missing_worlds(&worlds, "monaco", |g| g == registered).is_empty());
        assert_eq!(missing_worlds(&worlds, "testring", |g| g == registered), worlds);
        assert_eq!(LayerWorld::new("asset_groups/fixed.assetgroup", MOD_ERI), None);
    }

    #[test]
    fn layer_worlds_carry_the_most_cars_a_setup_mode_of_their_rows_fields() {
        use swofty_formats::gvdb::Record;
        let mut records = Vec::new();
        let mut table = |table: &str, row: &str, rows: &[Vec<(&str, String)>]| {
            records.push(Record::new(
                &format!("{table}._{row}_instancecount_"),
                0,
                rows.len().to_string(),
            ));
            for (i, fields) in rows.iter().enumerate() {
                for (key, value) in fields {
                    records.push(Record::new(
                        &format!("{table}.{row}_{i}.{key}"),
                        4,
                        value.as_str(),
                    ));
                }
            }
        };
        let entrant =
            |label: &str, max: &str| vec![("_metadata_", label.to_owned()), ("max_entrants", max.to_owned())];
        table(
            ENTRANT_SETUP_MODES,
            "entrant_setup_mode",
            &[
                entrant("a", "26"),
                entrant("b", "-1"),
                entrant("c", "30"),
                entrant("d", "0"),
            ],
        );
        let setup = |label: &str, modes: &str| {
            vec![
                ("_metadata_", label.to_owned()),
                ("entrant_setup_modes", modes.to_owned()),
            ]
        };
        table(
            GAME_SETUP_MODES,
            "game_setup_mode",
            &[setup("m_a", "a"), setup("m_b", "b,d"), setup("m_c", "a, c")],
        );
        let layer = |label: &str, modes: &str| {
            vec![
                ("_metadata_", label.to_owned()),
                ("game_setup_modes", modes.to_owned()),
                ("worldAssetGroup", MOD_GROUP.to_owned()),
                ("worldEri", MOD_ERI.to_owned()),
            ]
        };
        table(
            TRACK_LAYERS,
            "TrackLayer",
            &[layer("x", "m_a"), layer("y", "m_b"), layer("z", "m_a,missing")],
        );
        let worlds = layer_worlds(&Gvdb::new(records.clone()));
        assert_eq!(worlds.len(), 1);
        assert_eq!(worlds[0].cars, 26);
        assert_eq!(room_for(&worlds, 22), 26);
        assert_eq!(room_for(&worlds, 28), 28);
        assert_eq!(room_for(&[], 22), 22);
        let mut db = Gvdb::new(records);
        db.set(
            &format!("{TRACK_LAYERS}.TrackLayer_1.game_setup_modes"),
            "m_c",
            None,
        )
        .unwrap();
        let worlds = layer_worlds(&db);
        assert_eq!(worlds[0].cars, 30);
    }
}
