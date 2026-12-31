//! The `track` registry's build half: a custom track in one of the game's 26 track slots, built from the player's
//! own copy of the game. The slot's level is the base track's level under the slot's name with its race line kept,
//! turned round or taken from the addon; the slot's race-sim data and database rows are the base track's; its names
//! and pictures become `string` and `image` records for the runtime. Each record comes with its id ([`ids`]).

pub mod assets;
pub mod audio;
pub mod cameras;
pub mod careers;
pub mod component;
pub mod generate;
pub mod ids;
pub mod info;
pub mod loading;
pub mod minimap;
pub mod reverse;
pub mod strings;
pub mod tables;
pub mod tiles;

#[cfg(test)]
mod tests;

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use swofty_formats::unreal::zen::Package as Zen;

use super::build::addons::{Kind, OnAddon};
use super::build::apply::{Applier, Ctx, Out, StandIn};
use super::build::container::Package;
use super::build::records::Record;
use super::plugins::AddedTrack;
use super::volta::{Change, Named, Set};
use crate::game_folder::baseline::{Hashes, hex};
use crate::games::NotReady;
use crate::{Error, Result};

/// One of the game's track slots: `Races_Tracks.TrackID`, which is also the `ERaceTrack` value and the UI's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// The id records name it by.
    pub key: &'static str,
    pub id: u32,
    /// Its `ERaceTrack` name, also `Races_Tracks.Name`.
    pub name: &'static str,
    /// The folder and name of its level, `/Game/Circuits/<folder>/Lvl_<folder>`.
    pub folder: &'static str,
    /// The UI's name for it in its picture files, `img/minimap/minimap<ui><Variant>.svg`.
    pub ui: &'static str,
    /// It is in the stock calendar, so it has a `Races_Templates` row.
    pub raced: bool,
}

const fn slot(
    key: &'static str,
    id: u32,
    name: &'static str,
    folder: &'static str,
    ui: &'static str,
    raced: bool,
) -> Slot {
    Slot {
        key,
        id,
        name,
        folder,
        ui,
        raced,
    }
}

pub const SLOTS: [Slot; 26] = [
    slot("albert_park", 1, "AlbertPark", "AlbertPark", "Australia", true),
    slot("bahrain", 2, "Bahrain", "Bahrain", "Bahrain", true),
    slot("shanghai", 3, "Shanghai", "Shanghai", "China", true),
    slot("baku", 4, "Baku", "Baku", "Azerbaijan", true),
    slot("barcelona", 5, "Barcelona", "Barcelona", "Spain", true),
    slot("monaco", 6, "Monaco", "Monaco", "Monaco", true),
    slot("montreal", 7, "Montreal", "GillesVilleneuve", "Canada", true),
    slot("paul_ricard", 8, "PaulRicard", "PaulRicard", "France", false),
    slot("red_bull_ring", 9, "RedBullRing", "RedBullRing", "Austria", true),
    slot(
        "silverstone",
        10,
        "Silverstone",
        "Silverstone",
        "GreatBritain",
        true,
    ),
    slot("jeddah", 11, "Jeddah", "Jeddah", "SaudiArabia", true),
    slot("hungaroring", 12, "Hungaroring", "Hungaroring", "Hungary", true),
    slot(
        "spa_francorchamps",
        13,
        "SpaFrancorchamps",
        "SpaFrancorchamps",
        "Belgium",
        true,
    ),
    slot("monza", 14, "Monza", "Monza", "Italy1", true),
    slot("marina_bay", 15, "MarinaBay", "MarinaBay", "Singapore", true),
    slot("sochi", 16, "Sochi", "Sochi", "Russia", false),
    slot("suzuka", 17, "Suzuka", "Suzuka", "Japan", true),
    slot(
        "hermanos_rodriguez",
        18,
        "HermanosRodriguez",
        "HermanosRodriguez",
        "Mexico",
        true,
    ),
    slot(
        "circuit_of_the_americas",
        19,
        "CircuitOfTheAmericas",
        "CircuitOfTheAmericas",
        "USA1",
        true,
    ),
    slot("interlagos", 20, "Interlagos", "Interlagos", "Brazil", true),
    slot("yas_marina", 21, "YasMarina", "YasMarina", "AbuDhabi", true),
    slot("miami", 22, "Miami", "Miami", "USA2", true),
    slot("zandvoort", 23, "Zandvoort", "Zandvoort", "Netherlands", true),
    slot("imola", 24, "Imola", "Imola", "Italy2", true),
    slot("vegas", 25, "Vegas", "Vegas", "USA3", true),
    slot("qatar", 26, "Qatar", "Qatar", "Qatar", true),
];

/// `ERaceTrack::COUNT`, the first id past the game's stock tracks: a name the game's enum has, so a track there needs
/// nothing native.
pub const COUNT_ID: u32 = 27;
/// `ERaceTrack_MAX`, the fallback the game's track maps keep an entry for: never a track's id.
pub const MAX_ID: u32 = 28;
/// The highest id a track can have: a save's description keeps the next race's track in a signed byte.
pub const LAST_ID: u32 = 127;
/// Whether this launcher builds tracks with an id of their own (`"slot": "new"`). The game knows ids past [`MAX_ID`]
/// only through Swofty Std native's `track.slots`, which the build arms with each such track's name and id; a career
/// raced `Swofty29` live through it (re's box run 20261213-040524-re). Off, such a track is left out whole, and the
/// Library shows its addon as not ready.
pub const NEW_SLOTS: bool = true;

/// The slots past the stock tracks made so far, by id; each is made once and kept.
static NEW: Mutex<BTreeMap<u32, &'static Slot>> = Mutex::new(BTreeMap::new());

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

impl Slot {
    pub fn by_key(key: &str) -> Option<&'static Slot> {
        SLOTS.iter().find(|s| s.key == key)
    }

    /// The slot past the stock tracks with the id `id`: [`COUNT_ID`] is the enum's own `COUNT`, the ids after
    /// [`MAX_ID`] up to [`LAST_ID`] are `Swofty<id>`. Each has a level of its own under its name.
    pub fn new_id(id: u32) -> Option<&'static Slot> {
        let name = match id {
            COUNT_ID => "COUNT".to_owned(),
            id if (MAX_ID + 1..=LAST_ID).contains(&id) => format!("Swofty{id}"),
            _ => return None,
        };
        let mut made = NEW.lock().unwrap_or_else(PoisonError::into_inner);
        Some(*made.entry(id).or_insert_with(|| {
            let name = leak(name);
            Box::leak(Box::new(Slot {
                key: leak(format!("new_{id}")),
                id,
                name,
                folder: name,
                ui: name,
                raced: false,
            }))
        }))
    }

    /// It is past the game's stock tracks, so the game's own data has no entry for it.
    pub fn is_new(&self) -> bool {
        self.id >= COUNT_ID
    }

    /// The game knows it only through Swofty Std native's `track.slots`.
    pub fn native(&self) -> bool {
        self.id > MAX_ID
    }

    /// Its level's package name.
    pub fn package(&self) -> String {
        format!("/Game/Circuits/{0}/Lvl_{0}", self.folder)
    }

    /// Its level below the mount root.
    pub fn level(&self) -> String {
        format!("F1Manager24/Content/Circuits/{0}/Lvl_{0}.umap", self.folder)
    }
}

/// Why the `track` records of the addon folder `dir` aren't ready to play: a track in a stock track's own slot needs
/// an update, since a track only adds a track of its own id, and a track with an id of its own needs what this
/// launcher doesn't have yet ([`NEW_SLOTS`]). In slot order, each once.
pub fn not_ready(dir: &Path) -> Vec<NotReady> {
    let Ok(files) = std::fs::read_dir(dir.join("registry")) else {
        return Vec::new();
    };
    let mut out: Vec<(u32, NotReady)> = Vec::new();
    for file in files.flatten().map(|f| f.path()) {
        if !file.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")) {
            continue;
        }
        let Ok(doc) = crate::read_json::<Value>(&file) else {
            continue;
        };
        let records = doc.get("records").and_then(Value::as_array).into_iter().flatten();
        for r in records.filter(|r| r.get("registry").and_then(Value::as_str) == Some("track")) {
            let data = r.get("data");
            let why = match data.and_then(|d| d.get("slot")).and_then(Value::as_str) {
                Some("new") if !NEW_SLOTS => {
                    let id = data
                        .and_then(|d| d.get("id"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as u32;
                    Some((id, NotReady::NewTrackId(id)))
                }
                Some(key) => Slot::by_key(key).map(|s| (s.id, NotReady::StockTrack(s.key.to_owned()))),
                None => None,
            };
            out.extend(why.filter(|w| !out.contains(w)));
        }
    }
    out.sort_by_key(|w| w.0);
    out.into_iter().map(|w| w.1).collect()
}

/// Whether the `track` records of the addon folder `dir` include one with an id of its own (`slot: "new"`), which the
/// game can load only through Swofty Std native's `track.slots`.
pub fn own_id_tracks(dir: &Path) -> bool {
    let Ok(files) = std::fs::read_dir(dir.join("registry")) else {
        return false;
    };
    files
        .flatten()
        .map(|f| f.path())
        .filter(|f| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")))
        .filter_map(|f| crate::read_json::<Value>(&f).ok())
        .any(|doc| {
            doc.get("records")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .any(|r| {
                    r.get("registry").and_then(Value::as_str) == Some("track")
                        && r.get("data").and_then(|d| d.get("slot")).and_then(Value::as_str) == Some("new")
                })
        })
}

/// The picture variants of `TrackUtil.getTrackImage`, in its `TrackImage` order: the record's field, the runtime's
/// image key part, the stock file's suffix.
pub const MINIMAPS: [(&str, &str, &str); 9] = [
    ("small_light", "small-light", "SmallLight"),
    ("small_dark", "small-dark", "SmallDark"),
    ("medium", "medium", "Medium"),
    ("large", "large", "Large"),
    ("large_dark", "large-dark", "LargeDark"),
    ("minimap", "minimap", "Minimap"),
    ("sectors", "sectors", "Sectors"),
    ("speed", "speed", "Speed"),
    ("background", "background", "Background"),
];

/// The record's art fields and the runtime's image key parts they fill.
pub const ART: [(&str, &str); 3] = [
    ("thumbnail", "banner"),
    ("header", "background"),
    ("flag", "flag"),
];

/// Where the game's own UI files are, for pictures a track takes from its base track.
pub const GAME_UI: &str = "coui://UIGameFace/";

/// Races_Tracks columns a slot takes from its base track, the first Grand Prix included. The slot keeps its id, name,
/// history and feeder series.
const TRACK_COLUMNS: &str = "CountryID, Laps, FirstRace, TrackLength, TypeOfTrack, PitLaneTimeLoss, \
     GreenFlagTimeLoss, SafetyCarTimeLoss, StartFinishLineOffset, SprintLaps";

/// Races_Tracks columns a slot also takes from its base track that a career changes as it races there: the lap
/// record and the safety car chance.
const CAREER_COLUMNS: &str = "FastestLap, FastestLapDriverID, FastestLapYear, SafetyCarChance";

/// The Races_Tracks columns a slot past the stock tracks takes from its base when its row is made: all but its id and
/// name. The rest is set as for any slot.
const NEW_ROW: &str = "CountryID, Laps, FirstRace, ProfileText, TrackLength, TypeOfTrack, FastestLap, \
     FastestLapDriverID, LastWinner, LastPolePosition, MostWins, FastestLapYear, SafetyCarChance, PitLaneTimeLoss, \
     GreenFlagTimeLoss, SafetyCarTimeLoss, StartFinishLineOffset, SprintLaps, IsF2Race, IsF3Race";

/// A `track` record's data, as `games/f1_manager_24/std/schemas/track.json` describes it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Track {
    pub slot: String,
    /// The track's own id, for `"slot": "new"`: the record declares the one it would like, and [`ids`] puts the
    /// given one here.
    #[serde(default)]
    pub id: Option<u32>,
    pub base: String,
    #[serde(default)]
    pub layout: Option<String>,
    pub name: String,
    #[serde(default)]
    pub race_name: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub laps: Option<u32>,
    #[serde(default)]
    pub length_km: Option<f64>,
    #[serde(default)]
    pub calendar: Option<Calendar>,
    #[serde(default)]
    pub minimap: BTreeMap<String, String>,
    #[serde(default)]
    pub art: BTreeMap<String, String>,
    #[serde(default)]
    pub db: BTreeMap<String, Value>,
    /// What the Circuits screens say about the track ([`info::Info`]); the record's own `db` wins over it.
    #[serde(default)]
    pub info: Option<info::Info>,
    /// The names in other languages, by the game's culture code.
    #[serde(default)]
    pub translations: BTreeMap<String, Names>,
    #[serde(default)]
    pub levels: Option<Levels>,
    /// The package name of a persistent level the addon brings in `paks/`, which the track loads as its own level
    /// in place of a copy of the base's. Its race line, cameras and scenery are all in that level.
    #[serde(default)]
    pub level: Option<String>,
    /// A JSON file in the addon placing the race view's cameras ([`cameras::Cameras`]).
    #[serde(default)]
    pub cameras: Option<String>,
    /// When the slot's sessions run, which the game's lighting follows; the base track's sessions when left out.
    #[serde(default)]
    pub time_of_day: Option<TimeOfDay>,
}

/// When a track's sessions run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimeOfDay {
    /// Every session in daylight.
    Day,
    /// The base track's night sessions, or Bahrain's (practice 2, qualifying and the race) on a base raced by day.
    Night,
}

/// Scenery the addon brings as cooked levels in its `paks/` containers, streamed by the slot's level in place of the
/// base track's.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Levels {
    /// The cooked levels' package names, such as `/Game/SwoftyTracks/Jerez/Lvl_Jerez`.
    pub add: Vec<String>,
    /// The base track's levels to keep, by a part of their package names; [`tiles::DEFAULT_KEEP`] when left out.
    #[serde(default)]
    pub keep: Option<Vec<String>>,
}

impl Levels {
    pub fn keep(&self) -> Vec<String> {
        match &self.keep {
            Some(k) => k.clone(),
            None => tiles::DEFAULT_KEEP.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
}

/// A track's names in one language; a name left out is the English one.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Names {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub race_name: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
}

/// One of a track's names in a language.
type Field = fn(&Names) -> Option<&String>;

/// Text key prefixes with a track's text for each.
pub type Keyed = Vec<(&'static str, Option<String>)>;

/// The game's text keys for a track's names, `<prefix>_<id>`, and the record field each shows.
const KEYS: [(&str, Field); 6] = [
    ("TRACK_NAME", |n| n.name.as_ref()),
    ("TRACK_NAME_SHORT", |n| n.name.as_ref()),
    ("TRACK_NAME_CIRCUIT_LIST", |n| n.name.as_ref()),
    ("RACE_NAME", |n| n.race_name.as_ref()),
    ("TRACK_COUNTRY", |n| n.country.as_ref()),
    ("TRACK_CITY", |n| n.city.as_ref()),
];

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Calendar {
    /// Refused: a track never takes a stock race's place.
    #[serde(default)]
    pub replaces: Option<String>,
    #[serde(default)]
    pub sprint: Option<bool>,
}

/// What the race line becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layout {
    Base,
    Reverse,
    /// A file in the addon holding a `RaceSimTrackComponent`'s bytes.
    File(String),
    /// A JSON file in the addon describing the line ([`generate::Source`]), worked out at build time from the base
    /// track's own line.
    Line(String),
}

impl Track {
    /// The English names; the race name defaults to `<name> Grand Prix`.
    pub fn names(&self) -> Names {
        Names {
            name: Some(self.name.clone()),
            race_name: Some(
                self.race_name
                    .clone()
                    .unwrap_or_else(|| format!("{} Grand Prix", self.name)),
            ),
            country: self.country.clone(),
            city: self.city.clone(),
        }
    }

    /// Each text key's prefix and the record's text for it in `culture`, or else in its parent cultures (`es` for
    /// `es-MX`) as the runtime falls back, or else the English; `None` for a country or city it leaves out.
    pub fn keyed(&self, culture: &str) -> Keyed {
        let en = self.names();
        let mut chain = Vec::new();
        let mut name = culture;
        loop {
            chain.extend(self.translations.get(name));
            match name.rsplit_once('-') {
                Some((parent, _)) => name = parent,
                None => break,
            }
        }
        chain.push(&en);
        KEYS.iter()
            .map(|(prefix, field)| (*prefix, chain.iter().find_map(|names| field(names)).cloned()))
            .collect()
    }

    /// Its slot, which is always a track of its own id past the stock tracks, and its base track, which has to be a
    /// stock track with a level.
    pub fn slots(&self) -> Result<(&'static Slot, &'static Slot)> {
        let slot = match self.slot.as_str() {
            "new" => self.id.and_then(Slot::new_id).ok_or_else(|| {
                Error::Other(format!(
                    "\"slot\": \"new\" needs an \"id\" of {COUNT_ID}, or {} to {LAST_ID}",
                    MAX_ID + 1
                ))
            })?,
            key if Slot::by_key(key).is_some() => {
                return Err(Error::Other(format!(
                    "this track needs an update: it takes the game's own {key} slot, and a track only adds a track of \
                     its own id now"
                )));
            }
            key => return Err(Error::Other(format!("no slot \"{key}\""))),
        };
        let base = Slot::by_key(&self.base)
            .filter(|b| b.raced)
            .ok_or_else(|| Error::Other(format!("no stock track \"{}\" to build from", self.base)))?;
        Ok((slot, base))
    }

    /// The persistent level the addon brings, when the track has one of its own.
    pub fn own_level(&self) -> Option<&str> {
        self.level.as_deref()
    }

    pub fn layout(&self) -> Layout {
        match self.layout.as_deref() {
            None | Some("base") => Layout::Base,
            Some("reverse") => Layout::Reverse,
            Some(file) if file.to_ascii_lowercase().ends_with(".json") => Layout::Line(file.to_owned()),
            Some(file) => Layout::File(file.to_owned()),
        }
    }
}

/// A track record ready to build: its data and slots, and the addon it came from.
struct Planned<'a> {
    record: &'a Record,
    track: Track,
    slot: &'static Slot,
    base: &'static Slot,
    addon: &'a OnAddon,
    index: usize,
    /// Its race line once [`layout_line`] has made it, for the level and for the lap's length.
    line: OnceCell<Drawn>,
}

/// The `track` registry's applier.
pub struct Tracks;

impl Applier for Tracks {
    fn registry(&self) -> &'static str {
        "track"
    }

    fn apply(&self, records: &[Record], cx: &Ctx, out: &mut Out) {
        let mut planned = Vec::new();
        let mut off = Vec::new();
        for r in records {
            match plan(r, cx) {
                Ok(p) if p.slot.native() && cx.own_ids_off.is_some() => {
                    off.push(format!("{} ({}, id {})", p.track.name, r.addon, p.slot.id));
                }
                Ok(p) if p.slot.is_new() && !NEW_SLOTS => out.warnings.push(format!(
                    "{}: {}: track {} is left out: its id {} is past the game's own, and this launcher doesn't add \
                     tracks there yet",
                    r.addon, r.file, r.key, p.slot.id
                )),
                Ok(p) => planned.push(p),
                Err(e) => out.left_out(&r.addon, left_out(r, &e)),
            }
        }
        if let Some(why) = cx.own_ids_off.filter(|_| !off.is_empty()) {
            out.lines.push(format!(
                "tracks left out, not available on this game build: {}: {why}",
                off.join(", ")
            ));
        }
        let mut claimed: BTreeMap<u32, &str> = BTreeMap::new();
        let mut clash = Vec::new();
        for p in &planned {
            if let Some(first) = claimed.get(&p.slot.id) {
                clash.push((p.slot.id, (*first).to_owned(), p.record.id.clone()));
            } else {
                claimed.insert(p.slot.id, p.record.id.as_str());
            }
        }
        for (id, first, second) in &clash {
            for p in planned
                .iter()
                .filter(|p| p.slot.id == *id && p.record.id == *second)
            {
                out.warnings.push(format!(
                    "{}: {}: track {} is refused: {first} already takes the track id {id}",
                    p.record.addon, p.record.file, p.record.key
                ));
            }
        }
        planned.retain(|p| !clash.iter().any(|c| c.0 == p.slot.id && c.2 == p.record.id));
        let mut built = Vec::new();
        for mut p in planned {
            if let Some(why) = p.track.levels.as_ref().and_then(|l| levels_problem(p.addon, l)) {
                out.warnings.push(format!(
                    "{}: {}: track {}: {why}; its levels are left out and the {} scenery stays",
                    p.record.addon, p.record.file, p.record.key, p.base.key
                ));
                p.track.levels = None;
            }
            if let Some(why) = p
                .track
                .own_level()
                .and_then(|l| own_level_problem(p.addon, &p.track, l))
            {
                out.left_out(&p.record.addon, left_out(p.record, &Error::Other(why)));
                continue;
            }
            match level(&p, cx, &mut out.warnings) {
                Ok(package) => {
                    out.packages.extend(package);
                    built.push(p);
                }
                Err(e) => out.left_out(&p.record.addon, left_out(p.record, &e)),
            }
        }
        let stand: Vec<(&'static Slot, &'static Slot, &StandIn)> = out
            .standins
            .iter()
            .filter(|s| !built.iter().any(|p| p.slot.id == s.id) && !clash.iter().any(|c| c.0 == s.id))
            .filter_map(|s| {
                Some((
                    SLOTS
                        .iter()
                        .find(|b| b.id == s.id && !b.raced)
                        .or_else(|| Slot::new_id(s.id))?,
                    SLOTS.iter().find(|b| b.id == s.base)?,
                    s,
                ))
            })
            .collect();
        if built.is_empty() && stand.is_empty() {
            return;
        }
        let standins: Vec<StandIn> = stand.iter().map(|s| s.2.clone()).collect();
        let stand: Vec<(&'static Slot, &'static Slot)> = stand.iter().map(|s| (s.0, s.1)).collect();
        let tables = if built.iter().any(|p| p.slot != p.base) {
            tables::stock_tables(cx.stock, cx.work)
        } else {
            Ok(Vec::new())
        };
        match tables.and_then(|t| Ok((t, race_data(&built, &stand, cx)?))) {
            Ok((tables, packages)) => {
                out.packages.extend(packages);
                for (slot, base) in stand.iter().filter(|(s, _)| s.native()) {
                    out.standin_slots.push((slot.name.to_owned(), slot.id, base.id));
                }
                for s in &standins {
                    out.lines.push(format!(
                        "track: id {} \"{}\" has no level on: its data copies {} so the game can read it{}",
                        s.id,
                        s.name,
                        SLOTS
                            .iter()
                            .find(|b| b.id == s.base)
                            .map_or("a stock track", |b| b.key),
                        s.addon
                            .as_ref()
                            .map_or(String::new(), |(_, n)| format!(" (the addon {n} is off)"))
                    ));
                }
                for p in &built {
                    out.db.extend(database(p, &tables));
                }
            }
            Err(e) => {
                if !standins.is_empty() {
                    out.warnings.push(format!(
                        "no stand-in could be made for track id(s) {}, so the game crashes loading a career that \
                         races them: {e}",
                        standins
                            .iter()
                            .map(|s| s.id.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                for p in &built {
                    out.left_out(&p.record.addon, left_out(p.record, &e));
                }
                out.packages
                    .retain(|pkg| !built.iter().any(|p| pkg.path == p.slot.level()));
                return;
            }
        }
        match round_count(cx) {
            Ok(package) => out.packages.extend(package),
            Err(e) => out.warnings.push(format!(
                "the round count stays the number of calendar templates that are on: {e}"
            )),
        }
        match cinematics(&built, cx) {
            Ok(package) => out.packages.extend(package),
            Err(e) => out.warnings.push(format!(
                "tracks with an id of their own go from the weekend to the race without the race intro: {e}"
            )),
        }
        match scene_audio(&built, &stand, cx) {
            Ok(package) => out.packages.extend(package),
            Err(e) => out.warnings.push(format!(
                "tracks with an id of their own have no sound from the cars on the trackside and TV cameras: {e}"
            )),
        }
        if let Ok(known) = strings::cultures(cx.stock) {
            for p in &mut built {
                let id = &p.record.id;
                p.track.translations.retain(|culture, _| {
                    let shows = known.contains(culture);
                    if !shows {
                        out.warnings.push(format!(
                            "track {id}: the game has no text in \"{culture}\", so those translations are left out; \
                             the game's cultures are {}",
                            known.join(", ")
                        ));
                    }
                    shows
                });
            }
        }
        let named: Vec<strings::Named> = built.iter().map(|p| (&p.track, p.slot.id, p.base.id)).collect();
        let cultures = strings::Cultures::Player(cx.culture);
        match strings::localized(&named, cx.stock, cultures, &cx.work.join("game-text")) {
            Ok(texts) => {
                let names: Vec<&str> = texts.iter().map(|(c, _)| c.as_str()).collect();
                out.lines.push(format!(
                    "track names in {}; a language switch takes effect at the next Play",
                    names.join(", ")
                ));
                out.files
                    .extend(texts.into_iter().map(|(c, bytes)| (strings::path(&c), bytes)));
            }
            Err(e) => out.warnings.push(format!(
                "track names: the game's own text keeps its names, so its mails and some screens show the slots' \
                 stock names: {e}"
            )),
        }
        if crate::games::f1_manager_24::native::api_on() {
            out.added = added(&built, cx);
        }
        let mut listed = Vec::new();
        for p in &built {
            pictures(p, out);
            names(p, out);
            if p.slot.native() {
                out.track_slots
                    .push((p.slot.name.to_owned(), p.slot.id, p.base.id));
            }
            out.lines.push(format!(
                "track: {} \"{}\" in the {} slot, built from {} ({})",
                p.record.id,
                p.track.name,
                p.slot.key,
                p.base.key,
                match p.track.layout() {
                    Layout::Base => "its own line".to_owned(),
                    Layout::Reverse => "driven the other way".to_owned(),
                    Layout::File(f) | Layout::Line(f) => format!("the line in {f}"),
                }
            ));
            if let Some(level) = p.track.own_level() {
                out.lines.push(format!(
                    "track: {} loads its own level {level}, with the {} race data",
                    p.record.id, p.base.key
                ));
            }
            if let Some(levels) = &p.track.levels {
                out.lines.push(format!(
                    "track: {} streams {} in place of the {} scenery, keeping its levels named {}",
                    p.record.id,
                    levels.add.join(", "),
                    p.base.key,
                    levels.keep().join(", ")
                ));
            }
            if let Some(file) = &p.track.cameras {
                out.lines
                    .push(format!("track: {} places its cameras from {file}", p.record.id));
            }
            if let Some(time) = p.track.time_of_day {
                out.lines.push(format!(
                    "track: {} runs its sessions {}",
                    p.record.id,
                    match time {
                        TimeOfDay::Day => "in daylight",
                        TimeOfDay::Night => "at night",
                    }
                ));
            }
            if let Some(rel) = p.track.art.get("loading") {
                match loading_art(p, rel, cx) {
                    Ok(Some(package)) if p.slot.is_new() => listed.push((p, rel, package)),
                    Ok(Some(package)) => {
                        out.packages.push(package);
                        out.lines.push(format!("track: {} shows {rel} while it loads", p.record.id));
                    }
                    Ok(None) => out.warnings.push(format!(
                        "{}: {}: track {}: the {} slot shows the game's generic loading picture, which the startup \
                         screen shares, so {rel} isn't applied",
                        p.record.addon, p.record.file, p.record.key, p.slot.key
                    )),
                    Err(e) => out.warnings.push(format!(
                        "{}: {}: track {}: the loading art is left out: {e}",
                        p.record.addon, p.record.file, p.record.key
                    )),
                }
            }
        }
        list_loading(listed, cx, out);
    }
}

/// The built tracks as `plugins.json` lists them.
fn added(built: &[Planned], cx: &Ctx) -> Vec<AddedTrack> {
    let mut hashes = Hashes::open(cx.work.join("track-hashes.json"));
    let mut reading = Reading::new(built.iter().filter(|p| p.slot.is_new()), &hashes);
    let out = built
        .iter()
        .filter(|p| p.slot.is_new())
        .filter_map(|p| {
            Some(AddedTrack {
                id: u8::try_from(p.slot.id).ok()?,
                enum_name: p.slot.name.to_owned(),
                key: p.record.id.clone(),
                addon: p.record.addon.clone(),
                version: p.addon.version.clone(),
                name: p.track.name.clone(),
                hash: track_hash(&p.record.data, &p.track, &p.addon.dir, &mut hashes, &mut reading),
            })
        })
        .collect();
    hashes.save();
    crate::counted_all();
    out
}

/// What the checksums of the tracks' files have read of what they have to, which Play shows: the first build with a
/// track, or with a new version of it, reads its whole containers.
#[derive(Default)]
struct Reading {
    done: u64,
    total: u64,
}

/// What Play is on while [`Reading`] counts, in megabytes.
pub const READING: &str = "checking the track files";

impl Reading {
    fn new<'a, 'b: 'a>(built: impl Iterator<Item = &'a Planned<'b>>, hashes: &Hashes) -> Self {
        let mut files = BTreeSet::new();
        for p in built {
            files.extend(
                track_files(&p.track, &p.addon.dir)
                    .iter()
                    .filter_map(|rel| crate::games::store::pack_path(rel).map(|f| p.addon.dir.join(f))),
            );
        }
        let total = files
            .iter()
            .filter(|f| hashes.known(f).is_none())
            .filter_map(|f| std::fs::metadata(f).ok())
            .map(|m| m.len())
            .sum();
        if total > 0 {
            crate::now_doing(READING);
        }
        Self { done: 0, total }
    }

    fn sha256(&mut self, path: &Path, hashes: &mut Hashes) -> String {
        let (before, total) = (self.done, self.total);
        let mut read = 0;
        let sha = hashes.sha256_with(path, &mut |bytes| {
            read = bytes;
            let mb = |b: u64| (b >> 20) as usize;
            if mb(total) > 0 {
                crate::now_counting(READING, mb(before + bytes), mb(total));
            }
            Ok(())
        });
        self.done += read;
        sha.unwrap_or_default()
    }
}

/// The files of the addon folder `dir` a track uses, in path order: the ones its record names, and the containers
/// that hold its levels.
fn track_files(track: &Track, dir: &Path) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = track
        .minimap
        .values()
        .chain(track.art.values())
        .chain(&track.cameras)
        .cloned()
        .collect();
    if let Layout::File(file) | Layout::Line(file) = track.layout() {
        out.insert(file);
    }
    let levels: Vec<String> = track
        .levels
        .iter()
        .flat_map(|l| l.add.iter().cloned())
        .chain(track.level.clone())
        .collect();
    out.extend(tiles::holding(dir, &levels));
    out
}

/// `value` as JSON with every object's keys in order.
fn canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<&String, &Value> = map.iter().collect();
            out.push('{');
            for (i, (key, v)) in sorted.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::from(key.as_str()).to_string());
                out.push(':');
                canonical(v, out);
            }
            out.push('}');
        }
        Value::Array(list) => {
            out.push('[');
            for (i, v) in list.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonical(v, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// SHA-256 over the record's data without its id, then each file it uses: its path, size and digest. Equal in every
/// install that has the same track.
fn track_hash(data: &Value, track: &Track, dir: &Path, hashes: &mut Hashes, reading: &mut Reading) -> String {
    let mut data = data.clone();
    if let Some(map) = data.as_object_mut() {
        map.remove("id");
    }
    let mut text = String::new();
    canonical(&data, &mut text);
    let mut hash = Sha256::new();
    hash.update(text);
    hash.update("\n");
    for rel in track_files(track, dir) {
        let Some(path) = crate::games::store::pack_path(&rel).map(|p| dir.join(p)) else {
            continue;
        };
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        let sha = reading.sha256(&path, hashes);
        hash.update(format!("{rel}\0{size}\0{sha}\n"));
    }
    hex(&hash.finalize())
}

/// Why a track's `levels` can't stream: a name that isn't a package name, an addon that places no `paks/`, or an
/// added level no container of its `paks/` holds. Then the base's scenery stays as it is.
fn levels_problem(addon: &OnAddon, levels: &Levels) -> Option<String> {
    if let Some(bad) = levels.add.iter().find(|a| !tiles::level_name_ok(a)) {
        return Some(format!("levels.add {bad:?} is not {}", tiles::LEVEL_NAME));
    }
    if !addon.carries(Kind::Pak) {
        return Some("the addon places no paks/ (its kind needs \"track\" or \"pak\")".to_owned());
    }
    let (missing, unreadable) = tiles::missing_in(&addon.dir, &levels.add);
    if missing.is_empty() {
        return None;
    }
    let mut why = format!("no container in the addon's paks/ holds {}", missing.join(", "));
    if !unreadable.is_empty() {
        why += &format!(" (could not read {})", unreadable.join("; "));
    }
    Some(why)
}

/// Why a track's own `level` can't be loaded, which leaves the track out since no base scenery stands in for it: a
/// name that isn't a package name, other scenery or a race line beside it, an addon that places no `paks/`, or a
/// level no container of its `paks/` holds.
fn own_level_problem(addon: &OnAddon, track: &Track, level: &str) -> Option<String> {
    if !tiles::level_name_ok(level) {
        return Some(format!("level {level:?} is not {}", tiles::LEVEL_NAME));
    }
    if track.levels.is_some() || track.cameras.is_some() || track.layout() != Layout::Base {
        return Some(
            "a track with its own level has its scenery, race line and cameras in that level: leave out levels, \
             layout and cameras"
                .to_owned(),
        );
    }
    if !addon.carries(Kind::Pak) {
        return Some("the addon places no paks/ (its kind needs \"track\" or \"pak\")".to_owned());
    }
    let (missing, unreadable) = tiles::missing_in(&addon.dir, std::slice::from_ref(&level.to_owned()));
    if missing.is_empty() {
        return None;
    }
    let mut why = format!("no container in the addon's paks/ holds {level}");
    if !unreadable.is_empty() {
        why += &format!(" (could not read {})", unreadable.join("; "));
    }
    Some(why)
}

fn left_out(r: &Record, e: &Error) -> String {
    format!("{}: {}: track {} is left out: {e}", r.addon, r.file, r.key)
}

fn plan<'a>(r: &'a Record, cx: &'a Ctx) -> Result<Planned<'a>> {
    let track: Track = serde_json::from_value(r.data.clone())
        .map_err(|e| Error::Other(format!("its data doesn't read as a track: {e}")))?;
    let (slot, base) = track.slots()?;
    if track.calendar.as_ref().is_some_and(|c| c.replaces.is_some()) {
        return Err(Error::Other(
            "calendar.replaces would take a stock race off the calendar, which a track no longer does"
                .to_owned(),
        ));
    }
    let index = cx
        .on
        .iter()
        .position(|a| a.id == r.addon)
        .ok_or_else(|| Error::Other(format!("{} is not on", r.addon)))?;
    Ok(Planned {
        record: r,
        track,
        slot,
        base,
        addon: &cx.on[index],
        index,
        line: OnceCell::new(),
    })
}

/// A file of the addon, read by a path the record gives; never one outside the addon's folder.
pub(crate) fn addon_file(dir: &Path, rel: &str) -> Result<Vec<u8>> {
    let path = crate::games::store::pack_path(rel)
        .ok_or_else(|| Error::Other(format!("{rel} is not a path inside the addon")))?;
    let full = dir.join(path);
    std::fs::read(&full).map_err(|e| Error::Other(format!("{rel}: {e}")))
}

/// A record's `cameras` file, read and checked.
fn cameras_file(dir: &Path, file: &str) -> Result<cameras::Cameras> {
    let cameras: cameras::Cameras =
        serde_json::from_slice(&addon_file(dir, file)?).map_err(|e| Error::Other(format!("{file}: {e}")))?;
    match cameras.problem() {
        Some(why) => Err(Error::Other(format!("{file}: {why}"))),
        None => Ok(cameras),
    }
}

/// The slot's level: the base's level, its race line per the layout, under the slot's name. `None` when the slot
/// keeps its own level as it is.
fn level(p: &Planned, cx: &Ctx, notes: &mut Vec<String>) -> Result<Option<Package>> {
    let layout = p.track.layout();
    if p.track.own_level().is_some() {
        return Ok(None);
    }
    if p.slot == p.base && layout == Layout::Base && p.track.levels.is_none() && p.track.cameras.is_none() {
        return Ok(None);
    }
    let rel = p.base.level();
    let stock = cx.stock.package(&rel)?;
    let mut lap = None;
    let mut bytes = match &layout {
        Layout::Base => stock.clone(),
        layout => {
            let zen = Zen::parse(&stock)?;
            let at = spline_at(&zen, &rel)?;
            let (line, shape) = layout_line(p, &zen, at, layout)?;
            lap = shape.as_ref();
            zen.replace_export(at, line)?
        }
    };
    if let Some(lap) = lap {
        if let Some(file) = p.track.minimap.get("minimap") {
            let svg = String::from_utf8_lossy(&addon_file(&p.addon.dir, file)?).into_owned();
            notes.extend(minimap::picture_note(
                &format!("{}: {}: track {}", p.record.addon, p.record.file, p.record.key),
                file,
                &svg,
                lap,
            ));
        }
        bytes = minimap::refit_level(bytes, lap)?;
    }
    if layout != Layout::Base || p.track.cameras.is_some() {
        let file = match &p.track.cameras {
            Some(file) => Some(cameras_file(&p.addon.dir, file)?),
            None => None,
        };
        let rule = match &p.track.levels {
            Some(levels) if !levels.add.is_empty() => cameras::Rule::Share,
            _ => cameras::Rule::Position,
        };
        if rule == cameras::Rule::Share && p.track.cameras.is_none() {
            notes.push(cameras::missing_note(&format!(
                "{}: {}: track {}",
                p.record.addon, p.record.file, p.record.key
            )));
        }
        bytes = cameras::place(&stock, &bytes, rule, file.as_ref())?;
    }
    if let Some(levels) = &p.track.levels {
        bytes = tiles::restream_level(&bytes, &levels.keep(), &levels.add)?;
    }
    if p.slot != p.base {
        bytes = Zen::parse(&bytes)?.rename(&p.slot.package())?;
    }
    Ok(Some(Package {
        path: p.slot.level(),
        data: bytes,
        store: Some(cx.stock.store_entry(&rel)?),
    }))
}

fn spline_at(zen: &Zen, rel: &str) -> Result<usize> {
    zen.exports()
        .iter()
        .position(|e| e.name == "RaceTrackSpline")
        .ok_or_else(|| Error::Other(format!("{rel} has no RaceTrackSpline export")))
}

type Lap = Vec<[f64; 3]>;

/// A race line as the level holds it, and the lap its file draws.
type Drawn = (Vec<u8>, Option<Lap>);

/// The race line of `p`, made the first time it is asked for: thinning one can take seconds.
fn layout_line<'p>(p: &'p Planned, zen: &Zen, at: usize, layout: &Layout) -> Result<&'p Drawn> {
    if let Some(line) = p.line.get() {
        return Ok(line);
    }
    let mut lap = None;
    let line = match layout {
        Layout::Reverse => reverse::reverse(&component::Component::parse(zen.export_data(at)?)?).to_bytes(),
        Layout::File(file) => {
            let line = addon_file(&p.addon.dir, file)?;
            let parsed =
                component::Component::parse(&line).map_err(|e| Error::Other(format!("{file}: {e}")))?;
            generate::fits(&parsed).map_err(|e| Error::Other(format!("{file}: {e}")))?;
            line
        }
        Layout::Line(file) => {
            let source = generate::read(&addon_file(&p.addon.dir, file)?)
                .map_err(|e| Error::Other(format!("{file}: {e}")))?;
            let base = component::Component::parse(zen.export_data(at)?)?;
            let built = generate::build(&source, &base).map_err(|e| Error::Other(format!("{file}: {e}")))?;
            lap = Some(match &source {
                generate::Source::Ai(ai) => ai.lap.clone(),
                generate::Source::Splice(_) => built
                    .nodes
                    .iter()
                    .take(built.track_nodes as usize)
                    .map(|n| n.pos)
                    .collect(),
            });
            built.to_bytes()
        }
        Layout::Base => unreachable!("the base layout keeps the level"),
    };
    Ok(p.line.get_or_init(|| (line, lap)))
}

/// The slot's lap length over its base's, from the two race lines; 1 when the slot keeps the base's line.
fn lap_ratio(p: &Planned, cx: &Ctx) -> Result<f64> {
    let layout = p.track.layout();
    if layout == Layout::Base {
        return Ok(1.0);
    }
    let rel = p.base.level();
    let stock = cx.stock.package(&rel)?;
    let zen = Zen::parse(&stock)?;
    let at = spline_at(&zen, &rel)?;
    let base = reverse::lap_metres(&component::Component::parse(zen.export_data(at)?)?);
    let (line, _) = layout_line(p, &zen, at, &layout)?;
    let own = reverse::lap_metres(&component::Component::parse(line)?);
    Ok(own / base)
}

/// Lists each new-id track's loading picture in the loading screen's settings and ships the pictures with them, or
/// warns for each when the settings can't take them.
fn list_loading(listed: Vec<(&Planned, &String, Package)>, cx: &Ctx, out: &mut Out) {
    if listed.is_empty() {
        return;
    }
    let own = listed
        .iter()
        .map(|(p, ..)| (p.slot.id, loading::own(p.slot.folder).2))
        .collect();
    match cx
        .stock
        .file(loading::CONFIG)
        .and_then(|ini| loading::images(&ini, &own))
    {
        Ok(ini) => {
            out.files.push((loading::CONFIG.to_owned(), ini));
            for (p, rel, package) in listed {
                out.packages.push(package);
                out.lines.push(format!(
                    "track: {} shows {rel} while it loads (the loading screen's picture {})",
                    p.record.id, p.slot.id
                ));
            }
        }
        Err(e) => {
            for (p, ..) in listed {
                out.warnings.push(format!(
                    "{}: {}: track {}: the loading art is left out: {e}",
                    p.record.addon, p.record.file, p.record.key
                ));
            }
        }
    }
}

/// The slot's loading picture showing the addon's PNG `rel`: the slot's own, or for a slot past the stock tracks a copy
/// of [`loading::TEMPLATE`]'s under a name of its own; `None` when the slot shares the generic one.
fn loading_art(p: &Planned, rel: &str, cx: &Ctx) -> Result<Option<Package>> {
    let id = if p.slot.is_new() {
        loading::TEMPLATE
    } else {
        p.slot.id
    };
    let Some(stock_path) = loading::package(id) else {
        return Ok(None);
    };
    let mut data = loading::texture(&cx.stock.package(&stock_path)?, &addon_file(&p.addon.dir, rel)?)?;
    let mut path = stock_path.clone();
    if p.slot.is_new() {
        let (own_path, name, _) = loading::own(p.slot.folder);
        data = Zen::parse(&data)?.rename(&name)?;
        path = own_path;
    }
    let store = Some(cx.stock.store_entry(&stock_path)?);
    Ok(Some(Package { path, data, store }))
}

/// The race-sim data assets with every slot's entries taken from its base and its sessions at the record's time of
/// day.
fn race_data(built: &[Planned], stand: &[(&Slot, &Slot)], cx: &Ctx) -> Result<Vec<Package>> {
    let pairs: Vec<(&Slot, &Slot)> = built
        .iter()
        .map(|p| (p.slot, p.base))
        .chain(stand.iter().copied().filter(|(s, _)| s.native()))
        .collect();
    let gaps: Vec<(&Slot, &Slot)> = stand.iter().copied().filter(|(s, _)| !s.native()).collect();
    let all: Vec<(&Slot, &Slot)> = pairs.iter().copied().chain(gaps.iter().copied()).collect();
    let times: Vec<(&Slot, TimeOfDay)> = built
        .iter()
        .filter_map(|p| Some((p.slot, p.track.time_of_day?)))
        .collect();
    let mut scales: Vec<(&Slot, f64)> = Vec::new();
    for p in built {
        let ratio = lap_ratio(p, cx).map_err(|e| Error::Other(format!("{}: {e}", p.record.key)))?;
        if (ratio - 1.0).abs() > 1e-4 {
            scales.push((p.slot, ratio));
        }
    }
    let own: Vec<(&Slot, &str)> = built
        .iter()
        .filter_map(|p| Some((p.slot, p.track.own_level()?)))
        .collect();
    let mut out = Vec::new();
    for rel in [assets::TRACK_DATA, assets::AUTOGENERATED] {
        let stock = cx.stock.package(rel)?;
        let data = if rel == assets::TRACK_DATA {
            assets::track_data(&stock, &pairs, &own, &times, &scales)
        } else {
            assets::autogenerated(&stock, &pairs, &scales)
        }
        .and_then(|data| assets::fill(&data, &all, &gaps))
        .map_err(|e| Error::Other(format!("{rel}: {e}")))?;
        if data != stock {
            out.push(Package {
                path: rel.to_owned(),
                data,
                store: Some(cx.stock.store_entry(rel)?),
            });
        }
    }
    Ok(out)
}

/// The statements asset with the round count the game shows read from the current season's races, so a calendar longer
/// than the templates that are on (or shorter, with templates a pack turned off) shows its own number of rounds;
/// `None` when the game's asset already has it.
fn round_count(cx: &Ctx) -> Result<Option<Package>> {
    let rel = assets::RACES_PS;
    let stock = cx.stock.package(rel)?;
    let data = assets::races_ps(&stock).map_err(|e| Error::Other(format!("{rel}: {e}")))?;
    if data == stock {
        return Ok(None);
    }
    Ok(Some(Package {
        path: rel.to_owned(),
        data,
        store: Some(cx.stock.store_entry(rel)?),
    }))
}

/// The cinematics with each slot past the stock tracks playing its base's, the race intro among them; `None` when no
/// slot gets any. A track with scenery of its own plays none, since the base's are filmed in the base's scenery.
fn cinematics(built: &[Planned], cx: &Ctx) -> Result<Option<Package>> {
    let filmed: Vec<(&Slot, &Slot)> = built
        .iter()
        .filter(|p| p.slot.is_new() && p.track.levels.is_none() && p.track.own_level().is_none())
        .map(|p| (p.slot, p.base))
        .collect();
    if filmed.is_empty() {
        return Ok(None);
    }
    let rel = assets::CINEMATICS;
    let stock = cx.stock.package(rel)?;
    let data = assets::cinematics(&stock, &filmed).map_err(|e| Error::Other(format!("{rel}: {e}")))?;
    if data == stock {
        return Ok(None);
    }
    Ok(Some(Package {
        path: rel.to_owned(),
        data,
        store: Some(cx.stock.store_entry(rel)?),
    }))
}

/// The audio scene manager with each slot's base's pass-by banks, which the cars on the trackside and TV cameras play
/// from, and its level known to the manager; `None` when nothing changes.
fn scene_audio(built: &[Planned], stand: &[(&Slot, &Slot)], cx: &Ctx) -> Result<Option<Package>> {
    let pairs: Vec<(&Slot, &Slot)> = built
        .iter()
        .map(|p| (p.slot, p.base))
        .chain(stand.iter().copied().filter(|(s, _)| s.native()))
        .filter(|(s, b)| s.is_new() && s != b)
        .collect();
    if pairs.is_empty() {
        return Ok(None);
    }
    let own: Vec<(&Slot, &str)> = built
        .iter()
        .filter_map(|p| Some((p.slot, p.track.own_level()?)))
        .collect();
    let rel = audio::SCENE_MANAGER;
    let stock = cx.stock.package(rel)?;
    let data = audio::scene_manager(&stock, &pairs, &own).map_err(|e| Error::Other(format!("{rel}: {e}")))?;
    if data == stock {
        return Ok(None);
    }
    Ok(Some(Package {
        path: rel.to_owned(),
        data,
        store: Some(cx.stock.store_entry(rel)?),
    }))
}

fn named(p: &Planned, part: &str, change: Change) -> Named {
    Named {
        id: format!("{}#{part}", p.record.id),
        file: p.record.file.clone(),
        change,
    }
}

fn set(table: &str, matching: &[(&str, Value)], values: BTreeMap<String, Value>) -> Change {
    Change::Set(Set {
        table: table.to_owned(),
        matching: matching
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect(),
        values,
    })
}

/// Where a slot's rows go: the game's database, which new careers start from, or a career save, which keeps its own
/// copy of the tables and its own history in them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Game,
    Save,
}

/// The slot's database rows for new careers: Races_Tracks from the base with the record's values on top, the base's
/// data about the track, and a Races_Templates row (out of the default calendar unless `calendar` says which race it
/// takes).
fn database(p: &Planned, tables: &[tables::Table]) -> Vec<Named> {
    slot_changes(&p.track, p.slot, p.base, tables, Target::Game)
        .into_iter()
        .map(|(part, change)| named(p, &part, change))
        .collect()
}

/// Readies the career save open on `conn` for a race in `track`'s slot, inside the caller's transaction: the rows
/// [`database`] gives the slot for new careers, less what the save keeps for itself. The base's lap record and safety
/// car chance go on the slot only while the save has no `Races_Templates` row for it, only past seasons' races without
/// results go, a template the save already has stays as it is, and `calendar` changes nothing. Running it again
/// changes nothing more.
pub fn prepare_save(conn: &rusqlite::Connection, track: &Track) -> Result<()> {
    let (slot, base) = track.slots()?;
    let tables =
        tables::track_tables(conn).map_err(|e| Error::Other(format!("the save's track tables: {e}")))?;
    for (part, change) in slot_changes(track, slot, base, &tables, Target::Save) {
        super::volta::run(conn, &change)
            .map_err(|e| Error::Other(format!("track {}: {part}: {e}", track.name)))?;
    }
    Ok(())
}

/// The changes that give `slot` the rows a race there needs, built from `base`, each with the part it is.
fn slot_changes(
    track: &Track,
    slot: &Slot,
    base: &Slot,
    tables: &[tables::Table],
    target: Target,
) -> Vec<(String, Change)> {
    let (id, from) = (slot.id, base.id);
    let mut out = Vec::new();
    if slot.is_new() {
        out.push((
            "races_tracks_row".to_owned(),
            Change::Sql(vec![format!(
                "INSERT OR IGNORE INTO Races_Tracks (TrackID, Name, {NEW_ROW}) SELECT {id}, '{}', {NEW_ROW} \
                 FROM Races_Tracks WHERE TrackID = {from}",
                slot.name
            )]),
        ));
    }
    if slot != base {
        let copy = |columns: &str, unless: &str| {
            format!(
                "UPDATE Races_Tracks SET ({columns}) = (SELECT {columns} FROM Races_Tracks WHERE TrackID = {from}) \
                 WHERE TrackID = {id}{unless}"
            )
        };
        let rows = match target {
            Target::Game => vec![copy(&format!("{TRACK_COLUMNS}, {CAREER_COLUMNS}"), "")],
            Target::Save => vec![
                copy(TRACK_COLUMNS, ""),
                copy(
                    CAREER_COLUMNS,
                    &format!(" AND NOT EXISTS (SELECT 1 FROM Races_Templates WHERE TrackID = {id})"),
                ),
            ],
        };
        out.push(("races_tracks".to_owned(), Change::Sql(rows)));
        for t in tables {
            let mut sql = Vec::new();
            // These stock tables keep their 2021 label even in later careers. A save
            // can lose the season but retain the base rows. Restore their parent with
            // the schema defaults before copying so the new rows have valid links.
            if target == Target::Save
                && matches!(t.name.as_str(), "Races_Strategies" | "Races_TeamPerformance")
                && t.columns.iter().any(|c| c == "SeasonID")
            {
                sql.push(format!(
                    "INSERT INTO Seasons (SeasonID) SELECT 2021 \
                     WHERE NOT EXISTS (SELECT 1 FROM Seasons WHERE SeasonID = 2021) \
                     AND (SELECT CurrentSeason FROM Player_State) > 2021 \
                     AND EXISTS (SELECT 1 FROM {} WHERE TrackID = {from} AND SeasonID = 2021)",
                    t.name
                ));
            }
            sql.push(t.mirror(id, from));
            out.push((t.name.clone(), Change::Sql(sql)));
        }
        // A new career reads the winner of each calendar track's last race, and a past race with no results (the
        // stock Sochi 2021 race) crashes it, so the slot's past races without results go.
        let past = match target {
            Target::Game => String::new(),
            Target::Save => " AND SeasonID < (SELECT CurrentSeason FROM Player_State)".to_owned(),
        };
        out.push((
            "past_races".to_owned(),
            Change::Sql(vec![format!(
                "DELETE FROM Races WHERE TrackID = {id}{past} AND RaceID NOT IN (SELECT RaceID FROM Races_Results)"
            )]),
        ));
    }
    let mut values = track.db.clone();
    if let Some(laps) = track.laps {
        values.insert("Laps".into(), json!(laps));
    }
    if let Some(km) = track.length_km {
        values.insert("TrackLength".into(), json!(km));
    }
    let extra = track
        .info
        .as_ref()
        .map(|i| info::plan(i, id, from, tables, target == Target::Game))
        .unwrap_or_else(|| info::Plan {
            after: slot
                .is_new()
                .then(|| info::scaled(id, from, tables))
                .flatten()
                .into_iter()
                .collect(),
            ..info::Plan::default()
        });
    out.extend(extra.before);
    for (k, v) in extra.values {
        values.entry(k).or_insert(v);
    }
    if !values.is_empty() {
        out.push((
            "races_tracks_values".to_owned(),
            set("Races_Tracks", &[("TrackID", json!(id))], values),
        ));
    }
    out.extend(extra.after);
    out.push((
        "lap_record_holder".to_owned(),
        Change::Sql(vec![format!(
            "UPDATE Races_Tracks SET FastestLapDriverID = COALESCE((SELECT b.FastestLapDriverID FROM Races_Tracks b \
             WHERE b.TrackID = {from} AND b.FastestLapDriverID IN (SELECT StaffID FROM Staff_DriverData)), \
             (SELECT MIN(StaffID) FROM Staff_DriverData)) WHERE TrackID = {id} AND (FastestLapDriverID IS NULL OR \
             FastestLapDriverID NOT IN (SELECT StaffID FROM Staff_DriverData))"
        )]),
    ));
    let weather = "RainMin, RainMax, TemperatureMin, TemperatureMax, TemperatureSkew";
    let mut templates = Vec::new();
    if !slot.raced {
        let or = match target {
            Target::Game => "REPLACE",
            Target::Save => "IGNORE",
        };
        templates.push(format!(
            "INSERT OR {or} INTO Races_Templates (TrackID, {weather}, WeekOfYear, WeekendType, StartingWeekDay, \
             Disabled) SELECT {id}, {weather}, WeekOfYear, WeekendType, StartingWeekDay, 1 FROM Races_Templates \
             WHERE TrackID = {from}"
        ));
    }
    if let (Some(c), Target::Game) = (&track.calendar, target)
        && let Some(sprint) = c.sprint
    {
        templates.push(format!(
            "UPDATE Races_Templates SET WeekendType = {} WHERE TrackID = {id}",
            i32::from(sprint)
        ));
    }
    if !templates.is_empty() {
        out.push(("races_templates".to_owned(), Change::Sql(templates)));
    }
    out
}

fn runtime(p: &Planned, n: usize, registry: &str, key: String, data: Value) -> Record {
    let mut r = Record::new(
        p.addon,
        (p.index, 1_000_000 + n),
        registry,
        &key,
        data,
        &p.record.file,
    );
    r.priority = p.record.priority;
    r
}

/// The track's names as `string` records, with the record's translations.
fn names(p: &Planned, out: &mut Out) {
    let id = p.slot.id;
    let local: Vec<(&String, Keyed)> = p
        .track
        .translations
        .keys()
        .map(|culture| (culture, p.track.keyed(culture)))
        .collect();
    let mut strings = Vec::new();
    for (i, (prefix, en)) in p.track.keyed("en").into_iter().enumerate() {
        let Some(en) = en else { continue };
        let mut data = serde_json::Map::new();
        for (culture, keyed) in &local {
            if let Some(text) = &keyed[i].1
                && *text != en
            {
                data.insert((*culture).clone(), json!(text));
            }
        }
        data.insert("en".into(), json!(en));
        strings.push((format!("{prefix}_{id}"), Value::Object(data)));
    }
    let start = out.records.len();
    for (n, (key, data)) in strings.into_iter().enumerate() {
        out.records.push(runtime(p, start + n, "string", key, data));
    }
}

/// The track's pictures as `image` records: the addon's files, copied into the generated pak, and for a layout that
/// keeps the base's shape, the base track's own pictures for the variants it leaves out.
fn pictures(p: &Planned, out: &mut Out) {
    let id = p.slot.id;
    let keeps_shape = p.slot != p.base
        && matches!(p.track.layout(), Layout::Base | Layout::Reverse)
        && p.track.levels.is_none()
        && p.track.own_level().is_none();
    let mut images = Vec::new();
    for (field, key, suffix) in MINIMAPS {
        let file = match p.track.minimap.get(field) {
            Some(rel) => copy(p, rel, &format!("minimap-{key}"), out),
            None if keeps_shape => Some(format!("{GAME_UI}img/minimap/minimap{}{suffix}.svg", p.base.ui)),
            None => None,
        };
        if let Some(file) = file {
            images.push((format!("track.{id}.minimap.{key}"), file));
        }
    }
    for (field, key) in ART {
        if let Some(file) = p.track.art.get(field).and_then(|rel| copy(p, rel, key, out)) {
            images.push((format!("track.{id}.{key}"), file));
        }
    }
    let start = out.records.len();
    for (n, (key, file)) in images.into_iter().enumerate() {
        out.records
            .push(runtime(p, start + n, "image", key, json!({ "file": file })));
    }
}

/// Copies the addon's file `rel` into the generated pak as the slot's picture `name`; gives the path the runtime
/// loads it by.
fn copy(p: &Planned, rel: &str, name: &str, out: &mut Out) -> Option<String> {
    let ext = Path::new(rel)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match addon_file(&p.addon.dir, rel) {
        Ok(bytes) => {
            let path = format!("swofty/tracks/{}/{name}.{ext}", p.slot.key);
            out.ui.push((path.clone(), bytes));
            Some(path)
        }
        Err(e) => {
            out.warnings.push(format!(
                "{}: {}: track {}: a picture is left out: {e}",
                p.record.addon, p.record.file, p.record.key
            ));
            None
        }
    }
}
