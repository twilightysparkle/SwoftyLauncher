//! Swofty Std native for F1 Manager 2024: the loader (`version.dll`, a proxy of the system's) and the core
//! (`swofty/native/swofty_std.dll`) beside the game's own exe in `F1Manager24/Binaries/Win64/`, armed by
//! `swofty/native/arm.json`.
//!
//! An addon asks for native capabilities with `native` in its `swofty.json`. The build writes `arm.json` (the
//! capabilities the addons on asked for, each addon's list, and the SHA-256 of the exe they are for) and Play places
//! it with the loader and the core through the apply journal; with no addon asking, they come out again. The loader
//! loads nothing unless `arm.json` names the exe it runs in and at least one capability. `session.json` beside it is
//! written for each start the launcher makes: the session folder, where the core writes `native.log`, and, for a
//! room, the session grant of the session-scoped capabilities.
//!
//! On Linux the game runs under Proton, whose Wine loads its own `version.dll` unless told otherwise: the game's
//! Steam launch option sets `WINEDLLOVERRIDES` with `version=n,b` ([`with_override`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::build::{Built, Placed};
use super::plugins::{PLUGINS_DIR, PLUGINS_FILE, PluginsFile, SCHEMA as PLUGINS_SCHEMA};
use crate::{Error, Result, io_err};

/// The capabilities of std-native 1.0, in the order the core lists them.
pub const CAPABILITIES: [&str; 23] = [
    "game",
    "career.live",
    "career.import_file",
    "career.import_in_place",
    "career.humans",
    "career.flow",
    "career.looks",
    "race.rules",
    "race.read",
    "race.control",
    "race.puppet",
    "track.slots",
    "track.ai_base",
    "career.guard",
    "track.guard",
    "heap.guard",
    "sql.guard",
    "track.entry",
    "track.fallback",
    "career.advance_lock",
    "string.guard",
    "career.season_rollover",
    "career.board_objectives",
];
/// The capability that adds names past the game's stock track ids, which the loader applies before the game starts.
pub const TRACK_SLOTS: &str = "track.slots";
/// The capability that has the game's AI tables, which stop at the stock ids, read a [`TrackSlot`]'s `base` track in
/// its place. Armed whenever [`TRACK_SLOTS`] adds a track, whether or not an addon asks for it.
pub const TRACK_AI_BASE: &str = "track.ai_base";
/// The capability that catches the one access violation of the game's circuit info builder, which reads
/// `TrackDataMap[TrackID]` without a null check, and gives it a default entry, so a calendar track the game has no
/// data for no longer ends the game at startup. It patches nothing and needs no game thread, so Play arms it for every
/// copy it places a build in, whether or not an addon asks for it.
pub const TRACK_GUARD: &str = "track.guard";
/// The capability that catches the access violation of the game's allocator when it pops a freed block whose link was
/// overwritten with a small number (a write through a dangling pointer, seen as reads of 0x66 and 0x3 at the
/// allocator's free-list pops), and sends the allocator down its empty-list path so the corrupt block is dropped. It
/// patches nothing and needs no game thread; Play arms it with [`TRACK_GUARD`] for every copy it places a build in.
pub const HEAP_GUARD: &str = "heap.guard";
/// The capability that catches the null holder the game's SQL step loop (behind its `Clear*` table stubs) loads its
/// statement through, as seen in the null read at `+146b2c0` on a day or season advance, and has the loop see no
/// statement. It patches nothing and needs no game thread; Play arms it with [`TRACK_GUARD`].
pub const SQL_GUARD: &str = "sql.guard";
/// The capability that keeps the game from crashing when an email asks for a team the career database has no row for
/// (`GetTeamData`). It hooks the game's engine tick, which Play arms it with for every copy it places a build in, so
/// the guard shipped in 1.12.15 is on for players and not only for addons that ask for it.
/// The capability that hooks the game's `TrackDataMap` getter so a track the map has no key for returns an empty entry
/// instead of the address 8, which every caller then reads a field of. Armed by Play with [`TRACK_GUARD`].
pub const TRACK_ENTRY: &str = "track.entry";
/// The capability that hooks the race sim's two track data getters so a track the maps have no key for answers the
/// Hungaroring's entry (key 28) instead of the address 8. Armed by Play with [`TRACK_GUARD`].
pub const TRACK_FALLBACK: &str = "track.fallback";
/// The capability that writes the player team's engagement lock row, through the game's own writer, when the day body's
/// CanAdvanceDay refuses the day a sponsor period starts for want of it. Armed by Play with [`TRACK_GUARD`].
pub const ADVANCE_LOCK: &str = "career.advance_lock";
/// The capability that hooks the game's string variant constructor so a source string that cannot be copied (a dangling
/// one with a negative length, which ended the game at the end of a race weekend) gives an empty string instead of a
/// copy of about 4 GB. Armed by Play with [`TRACK_GUARD`]; Steam 1.11.0 only.
pub const STRING_GUARD: &str = "string.guard";
/// The capability that lets a career of a season before 2024 change season on 1 January 2024, which the game takes for a
/// new career's first season and skips. Armed by Play with [`TRACK_GUARD`].
pub const SEASON_ROLLOVER: &str = "career.season_rollover";
/// The capability that gives a Create a Team player its board objectives when such a career reaches 2024. Armed by Play
/// with [`SEASON_ROLLOVER`], on its own so that a build where it does not resolve keeps the season change.
pub const BOARD_OBJECTIVES: &str = "career.board_objectives";
/// The capabilities that may arm on an exe that is not a known file but has a known build's image (`SizeOfImage` and PE
/// timestamp): the ones that only act on a fault at a place whose bytes the core checks, and patch nothing.
pub const FILE_GUARDS: [&str; 3] = [TRACK_GUARD, HEAP_GUARD, SQL_GUARD];
pub const CAREER_GUARD: &str = "career.guard";
/// The capability `arm.json` lists when an addon on has a DLL or scripts in the game: the core gives every addon the
/// whole API, and a hook goes in only at the first call that needs it. No addon is listed under it.
pub const API: &str = "api";
/// The API is switched on only with `1` here: the addons' DLLs in the game, the hooks that go in at a first call, the
/// room's call list and the track ids the launcher gives. Without it a start is the one a launcher without the API
/// makes.
pub const API_ENV: &str = "SWOFTY_F1M_API";

thread_local! {
    static TEST_API: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// For tests, of this crate and of the ones using it: switches the API on for the calling thread alone.
#[doc(hidden)]
pub fn switch_api_on_for_test() {
    TEST_API.set(true);
}

pub fn api_on() -> bool {
    TEST_API.get() || std::env::var(API_ENV).as_deref() == Ok("1")
}
/// The first and last id [`TRACK_SLOTS`] can add: 27 is `ERaceTrack::COUNT` and 28 `ERaceTrack_MAX`, both already
/// names of the stock enum, and a save's header keeps the track id as a signed int8, so an id past 127 would read
/// back negative.
pub const TRACK_SLOT_IDS: std::ops::RangeInclusive<u8> = 29..=127;
/// How many slots the loader keeps (`SWOFTY_F1M_TRACK_SLOTS_MAX` in `native/f1m/common/track_slots.h`): one for each id
/// of [`TRACK_SLOT_IDS`], since it refuses the whole list past this.
pub const TRACK_SLOTS_MAX: usize = 99;
/// The stock tracks a slot can take its AI data from: `ERaceTrack` 1 (Albert Park) to 26 (Qatar), the ids the game's
/// own AI tables have entries for.
pub const TRACK_SLOT_BASES: std::ops::RangeInclusive<u8> = 1..=26;
/// The longest name [`TRACK_SLOTS`] takes.
pub const TRACK_SLOT_NAME_MAX: usize = 63;
/// The names `ERaceTrack` has already, and the two the game takes for its MAX.
const STOCK_TRACK_NAMES: [&str; 32] = [
    "INVALID",
    "AlbertPark",
    "Bahrain",
    "Shanghai",
    "Baku",
    "Barcelona",
    "Monaco",
    "Montreal",
    "PaulRicard",
    "RedBullRing",
    "Silverstone",
    "Jeddah",
    "Hungaroring",
    "SpaFrancorchamps",
    "Monza",
    "MarinaBay",
    "Sochi",
    "Suzuka",
    "HermanosRodriguez",
    "CircuitOfTheAmericas",
    "Interlagos",
    "YasMarina",
    "Miami",
    "Zandvoort",
    "Imola",
    "Vegas",
    "Qatar",
    "FIRST",
    "LAST",
    "COUNT",
    "ERaceTrack_MAX",
    "MAX",
];

/// The name of the stock track `id`, which is its `TrackID` in a career and its `ERaceTrack` in the game, as a player
/// reads it. None for a track an addon brings.
pub fn track_name(id: i64) -> Option<String> {
    let known = u8::try_from(id).ok().filter(|id| TRACK_SLOT_BASES.contains(id))?;
    Some(super::career::names::spaced(
        STOCK_TRACK_NAMES[usize::from(known)],
    ))
}

/// The capabilities some methods of which need the session grant.
pub const SESSION_SCOPED: [&str; 6] = [
    "career.live",
    "career.import_file",
    "career.import_in_place",
    "career.humans",
    "race.control",
    "race.puppet",
];
/// The one build the core's database knows (`native/f1m/re/db/builds/`); on any other exe every capability is
/// unavailable: build.
pub const STEAM_1_11_0: &str = "1198feb7b1f39653fe51f04c9b0acb4d125a67d0e8ba6bda1fa353b3368ab356";
/// The game's own exe folder, which the loader and the core go in.
pub const WIN64_DIR: &str = "F1Manager24/Binaries/Win64";
/// How the apply journal names a file under [`WIN64_DIR`]; a name without it is a file in `~mods/`.
pub const WIN64: &str = "@win64/";
pub const LOADER: &str = "version.dll";
/// The core's folder under [`WIN64_DIR`], with `arm.json` and `session.json`.
pub const NATIVE_DIR: &str = "swofty/native";
pub const CORE: &str = "swofty_std.dll";
pub const ARM_FILE: &str = "arm.json";
pub const GRANT_FILE: &str = "session.json";
/// The build folder's record of the exe's SHA-256, by its size and time, so a build hashes the exe only after it
/// changed.
pub const EXE_HASH_FILE: &str = "exe-sha256.json";
/// Where the native files come from: this variable, `native/f1_manager_24/` in the release bundle, or the
/// checkout's `native/dist-f1m/` (`native/f1m/build.sh`).
pub const ENV: &str = "SWOFTY_F1M_NATIVE_DIR";
pub const BUNDLED: &str = "native/f1_manager_24";
pub const CHECKOUT: &str = "native/dist-f1m";
/// The community multiplayer mod's UE4SS mod folder; with it in, every capability is unavailable.
pub const COMMUNITY_MOD: &str = "ue4ss/Mods/F1M24OnlineNative";
/// The longest a session grant lasts.
pub const GRANT_LIFE: i64 = 12 * 3600;
/// A grant the start after it keeps: one written this recently, for that start.
pub const GRANT_PICKUP: i64 = 3600;

/// The names of `names` std-native 1.0 doesn't have.
pub fn unknown(names: &[String]) -> Vec<&str> {
    names
        .iter()
        .map(String::as_str)
        .filter(|n| !CAPABILITIES.contains(n))
        .collect()
}

fn under(base: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(base.to_path_buf(), |p, part| p.join(part))
}

/// The copy's exe folder.
pub fn win64_dir(game_dir: &Path) -> PathBuf {
    under(game_dir, WIN64_DIR)
}

/// The core's folder in the copy, with `arm.json` and `session.json`.
pub fn native_dir(game_dir: &Path) -> PathBuf {
    under(&win64_dir(game_dir), NATIVE_DIR)
}

/// The game's own exe in the copy.
pub fn exe(game_dir: &Path) -> PathBuf {
    under(game_dir, super::play::INNER_EXE)
}

/// A folder holds the native files when it has the loader and the core.
pub fn holds_dist(dir: &Path) -> bool {
    dir.join(LOADER).is_file() && under(dir, NATIVE_DIR).join(CORE).is_file()
}

/// The native files for the launcher whose exe is `exe`, first match wins: [`ENV`], [`BUNDLED`] beside the exe's
/// `bin/` folder, then [`CHECKOUT`] in a folder above the exe.
pub fn find_dist_for(env: Option<PathBuf>, exe: Option<&Path>) -> Option<PathBuf> {
    crate::games::core_dir::find_for(BUNDLED, CHECKOUT, env, exe, holds_dist)
}

/// The native files for this launcher.
pub fn find_dist() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    find_dist_for(std::env::var_os(ENV).map(PathBuf::from), exe.as_deref())
}

/// A name [`TRACK_SLOTS`] adds to the game's `ERaceTrack` enum (`ERaceTrack::<name>` = `id`), for a track built
/// past the stock ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackSlot {
    pub name: String,
    pub id: u8,
    /// The stock track (`ERaceTrack` id, [`TRACK_SLOT_BASES`]) the slot is built from. The game's AI tables stop at
    /// the stock ids, so the loader reads them at this id for the slot's.
    pub base: u8,
    /// A level and the track's own data come with the slot. False for a stand-in: the id is only named so the game
    /// can read it, and no level is mounted for it.
    #[serde(default = "content_default", skip_serializing_if = "is_true")]
    pub content: bool,
}

fn content_default() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

/// Why the loader would refuse `slots` (it then leaves the enum stock): a name that is not an ASCII identifier of at
/// most [`TRACK_SLOT_NAME_MAX`] characters or is one of the enum's own, a name or id twice, an id outside
/// [`TRACK_SLOT_IDS`], or a base outside [`TRACK_SLOT_BASES`]. Names compare without case, as the game's names do.
pub fn track_slots_problem(slots: &[TrackSlot]) -> Option<String> {
    if slots.len() > TRACK_SLOTS_MAX {
        return Some(format!(
            "{} tracks have an id of their own, and the loader keeps {TRACK_SLOTS_MAX}",
            slots.len()
        ));
    }
    let mut names = std::collections::BTreeSet::new();
    let mut ids = std::collections::BTreeSet::new();
    for s in slots {
        let mut chars = s.name.chars();
        let ident = chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
            && s.name.len() <= TRACK_SLOT_NAME_MAX;
        if !ident {
            return Some(format!(
                "the track name {:?} is not 1 to {TRACK_SLOT_NAME_MAX} ASCII letters, digits or _ (not starting \
                 with a digit)",
                s.name
            ));
        }
        if STOCK_TRACK_NAMES.iter().any(|n| n.eq_ignore_ascii_case(&s.name)) {
            return Some(format!("{} is a name the game's track enum has already", s.name));
        }
        if !TRACK_SLOT_IDS.contains(&s.id) {
            return Some(format!(
                "{} has the id {}, outside {}..={}",
                s.name,
                s.id,
                TRACK_SLOT_IDS.start(),
                TRACK_SLOT_IDS.end()
            ));
        }
        if !TRACK_SLOT_BASES.contains(&s.base) {
            return Some(format!(
                "{} has the base track {}, outside {}..={}",
                s.name,
                s.base,
                TRACK_SLOT_BASES.start(),
                TRACK_SLOT_BASES.end()
            ));
        }
        if !names.insert(s.name.to_ascii_lowercase()) {
            return Some(format!("two tracks are named {}", s.name));
        }
        if !ids.insert(s.id) {
            return Some(format!("two tracks have the id {}", s.id));
        }
    }
    None
}

/// Why a build for the copy in `game_dir` can't have tracks with an id of their own, when it can't: the game reads such
/// an id from the stock tables, which only the native loader's `track.slots` extends, so without it the game would
/// crash loading one. The build leaves those tracks out instead.
pub fn own_ids_off(build_dir: &Path, game_dir: &Path, dist: Option<&Path>) -> Option<String> {
    if dist.filter(|d| holds_dist(d)).is_none() {
        return Some("Swofty Std native isn't installed with this launcher".to_owned());
    }
    match exe_sha256(build_dir, &exe(game_dir)) {
        Err(e) => return Some(format!("the game's exe couldn't be read to tell its build: {e}")),
        Ok(sha) => match super::build_support::by_sha(&sha) {
            None => {
                return Some(format!(
                    "this copy's game build ({}) isn't one the native loader knows yet",
                    &sha[..12]
                ));
            }
            Some(build) if !build.has(TRACK_SLOTS) => {
                return Some(format!(
                    "{TRACK_SLOTS} isn't available on {} yet, and the game can't take a track id of its own without it",
                    build.label()
                ));
            }
            Some(_) => {}
        },
    }
    conflict(game_dir).map(|dir| {
        format!(
            "the community multiplayer mod ({}) stops the native loader",
            dir.display()
        )
    })
}

/// What the Library, the Addon Browser and Discover say on an addon whose tracks need the Steam copy.
pub const NEEDS_STEAM_COPY: &str = "Needs the Steam copy";

/// Whether the copy in `game_dir` can't take a track with an id of its own: its exe is a build without `track.slots`
/// or one the native loader doesn't know, which loads and hooks nothing. An exe that can't
/// be read says nothing.
pub fn own_ids_unavailable(game_dir: &Path) -> bool {
    match super::build_support::check(&exe(game_dir)) {
        super::build_support::Support::Unreadable => false,
        support => !support.has(TRACK_SLOTS),
    }
}

/// `arm.json`, as the loader and the core read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arm {
    pub schema: u32,
    pub exe_sha256: String,
    /// Every capability an addon on asked for, in [`CAPABILITIES`] order.
    pub capabilities: Vec<String>,
    /// Each addon that asked, with the known capabilities it asked for.
    pub addons: BTreeMap<String, Vec<String>>,
    /// The names [`TRACK_SLOTS`] adds, in id order; only with that capability armed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub track_slots: Vec<TrackSlot>,
    /// The launcher's career backups ([`super::saves::BACKUPS`]) as the game opens them, where the core keeps the
    /// running career before an addon puts another in its place; only with [`API`] armed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub backups: String,
}

const CAREER_LOOKS: &str = "career.looks";
const RACE_RULES: &str = "race.rules";

/// The id the core's own career script calls the bridge with (games/f1_manager_24/core/core.js); with `career.looks`
/// armed it is listed too, or the bridge refuses the looks the core applies for a car addon's records.
const CORE_CAREER_ADDON: &str = "swofty.std.career";

fn asks_for(asks: &[(String, Vec<String>)], capability: &str) -> bool {
    asks.iter()
        .any(|(_, names)| names.iter().any(|n| n == capability))
}

/// The `arm.json` for the addons' asks (`(id, names)`) and the exe `exe_sha256`; None when no addon asks for a
/// capability std-native 1.0 has.
pub fn arm_of(asks: &[(String, Vec<String>)], exe_sha256: &str) -> Option<Arm> {
    let mut addons = BTreeMap::new();
    for (id, names) in asks {
        let known: Vec<String> = CAPABILITIES
            .iter()
            .filter(|c| names.iter().any(|n| n == *c))
            .map(|c| (*c).to_owned())
            .collect();
        if !known.is_empty() {
            addons.insert(id.clone(), known);
        }
    }
    if addons.values().any(|l| l.iter().any(|n| n == CAREER_LOOKS)) {
        addons
            .entry(CORE_CAREER_ADDON.to_owned())
            .or_insert_with(|| vec![CAREER_LOOKS.to_owned()]);
    }
    if addons.values().any(|l| l.iter().any(|n| n == RACE_RULES)) {
        let core = addons.entry(CORE_CAREER_ADDON.to_owned()).or_default();
        if !core.iter().any(|n| n == RACE_RULES) {
            core.push(RACE_RULES.to_owned());
        }
    }
    let capabilities: Vec<String> = CAPABILITIES
        .iter()
        .filter(|c| addons.values().any(|l: &Vec<String>| l.iter().any(|n| n == *c)))
        .map(|c| (*c).to_owned())
        .collect();
    (!capabilities.is_empty()).then(|| Arm {
        schema: 1,
        exe_sha256: exe_sha256.to_ascii_lowercase(),
        capabilities,
        addons,
        track_slots: Vec::new(),
        backups: String::new(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ExeHash {
    exe: PathBuf,
    size: u64,
    modified: u128,
    sha256: String,
}

fn modified_nanos(meta: &std::fs::Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos())
}

/// The SHA-256 the record in `cache_dir` has for `exe` as it is now; none when it has to be hashed ([`exe_sha256`]).
pub fn recorded_sha256(cache_dir: &Path, exe: &Path) -> Option<String> {
    let meta = std::fs::metadata(exe).ok()?;
    let saved = crate::read_json::<ExeHash>(&cache_dir.join(EXE_HASH_FILE)).ok()?;
    (saved.exe == exe && saved.size == meta.len() && saved.modified == modified_nanos(&meta))
        .then_some(saved.sha256)
}

/// The SHA-256 of `exe`, hashed again only when its size or time changed since the record in `cache_dir`.
pub fn exe_sha256(cache_dir: &Path, exe: &Path) -> Result<String> {
    if let Some(sha256) = recorded_sha256(cache_dir, exe) {
        return Ok(sha256);
    }
    let meta = std::fs::metadata(exe).map_err(io_err(exe))?;
    let modified = modified_nanos(&meta);
    let record = cache_dir.join(EXE_HASH_FILE);
    let sha256 = crate::game_folder::baseline::sha256_file(exe)?;
    std::fs::create_dir_all(cache_dir).map_err(io_err(cache_dir))?;
    crate::write_json(
        &record,
        &ExeHash {
            exe: exe.to_path_buf(),
            size: meta.len(),
            modified,
            sha256: sha256.clone(),
        },
    )?;
    Ok(sha256)
}

/// A session that ran this many seconds with the native files in the copy but no `native.log` is named.
pub const NOT_LOADED_AFTER: i64 = 20;

pub(super) const NATIVE_LOG: &str = "native.log";
const LOADER_LOG: &str = "loader.log";

/// The programs, besides the game's own exes, whose compatibility flags Windows hands on to the game they start.
const LAYER_CARRIERS: &[&str] = &["steam.exe", "swofty-launcher.exe"];

/// Flags sessions have shown the loader running under, so they are never named as what kept it out.
const HARMLESS_LAYERS: &[&str] = &["HIGHDPIAWARE", "RUNASADMIN"];

/// The flags of `layers` that can be why Windows loaded its own `version.dll`.
fn suspect_flags(layers: &str) -> Vec<String> {
    layers
        .split_whitespace()
        .map(|f| f.trim_start_matches('~').to_ascii_uppercase())
        .filter(|f| !f.is_empty() && !HARMLESS_LAYERS.contains(&f.as_str()))
        .collect()
}

/// The suspect compatibility flags the game can inherit: those set on [`LAYER_CARRIERS`] and the ones the launcher was
/// itself started with. None when there are none.
fn carried_layers() -> Option<String> {
    let set: Vec<_> = LAYER_CARRIERS
        .iter()
        .flat_map(|file| crate::platform::run_as_admin::layers_named(file))
        .collect();
    carriers_line(&set, std::env::var(crate::session::COMPAT_LAYER).ok().as_deref())
}

fn carriers_line(
    set: &[crate::platform::run_as_admin::AdminLayer],
    inherited: Option<&str>,
) -> Option<String> {
    let mut found: Vec<String> = set
        .iter()
        .filter_map(|l| {
            let flags = suspect_flags(&l.layers);
            (!flags.is_empty()).then(|| format!("{} ({}, {})", l.name, flags.join(" "), l.scope()))
        })
        .collect();
    if let Some(flags) = inherited.map(suspect_flags).filter(|f| !f.is_empty()) {
        found.push(format!(
            "the launcher itself (started with __COMPAT_LAYER={}, which it keeps from the game it starts, so this is \
             the least likely)",
            flags.join(" ")
        ));
    }
    (!found.is_empty()).then(|| {
        format!(
            "Windows hands compatibility flags on to the programs a program starts, and they are set on {}. Clear \
             them there, then restart Steam and the launcher.",
            found.join(" and ")
        )
    })
}

/// Why Swofty Std native did not load, for a session of `ran` seconds that started with the native files in the
/// copy: the core writes `native.log` in the session folder as it starts, the loader writes `loader.log` in the game's
/// `Saved/Swofty` when the game loads it. None when the core wrote its log, or while the session is young and nothing
/// shows the loader was kept out: only Windows' own `version.dll` in `modules.log`, or no `loader.log` from a game that
/// has its `Saved` folder. A compatibility flag is named only when its shim was loaded and kept the loader out.
pub fn not_loaded(game_dir: &Path, session: &Path, ran: i64) -> Option<String> {
    let wine = cfg!(target_os = "linux").then(|| {
        let files = crate::games::heroic::installed_files();
        match crate::games::heroic::app_in(&files, super::play::EXE, game_dir) {
            Some(_) => WINE_HEROIC,
            None => WINE_STEAM,
        }
    });
    not_loaded_with(
        game_dir,
        session,
        ran,
        &crate::platform::run_as_admin::layers_named(super::modules::GAME_EXE),
        carried_layers(),
        wine,
    )
}

/// What a Linux player is told when Wine loaded its own `version.dll` and Heroic starts the copy. The launcher app
/// shows it translated, so it is matched there as it stands.
pub const WINE_HEROIC: &str = "SWOFTY native layer did not load: Wine loaded its own version.dll instead of the one in \
    the game's Win64 folder. Add-on tracks, and careers that use them, won't work in this session. Quit Heroic \
    completely, from its tray icon too, then press Play again.";

/// [`WINE_HEROIC`] for a copy Steam starts.
pub const WINE_STEAM: &str = "SWOFTY native layer did not load: Wine loaded its own version.dll instead of the one in \
    the game's Win64 folder. Add-on tracks, and careers that use them, won't work in this session. Set the game's Steam \
    launch options to WINEDLLOVERRIDES=\"version=n,b\" %command%, then press Play again.";

/// What the player is told about suspect compatibility flags on the game's exe. None without any.
fn layers_notice(found: &[crate::platform::run_as_admin::AdminLayer]) -> Option<String> {
    let mut flags: Vec<String> = Vec::new();
    for f in found.iter().flat_map(|l| suspect_flags(&l.layers)) {
        if !flags.contains(&f) {
            flags.push(f);
        }
    }
    (!flags.is_empty()).then(|| {
        format!(
            "Windows compatibility flags are set on F1Manager24.exe ({}). Clear them on both F1Manager24.exe files, \
             the one in the game folder and the one in F1Manager24\\Binaries\\Win64: right-click each > Properties > \
             Compatibility, untick them (and under Change settings for all users), then Play.",
            flags.join(", ")
        )
    })
}

/// Whether `modules.log` shows the game running on Windows' `version.dll` alone: a loader that did load lists the
/// system's too, which it forwards to.
pub(super) fn kept_out(modules: &str) -> bool {
    let versions = || modules.lines().filter(|l| l.starts_with("version.dll:"));
    versions().any(|l| l.ends_with(super::modules::SYSTEM_PROXY))
        && !versions().any(|l| l.ends_with("(the game's Win64 folder)"))
}

fn not_loaded_with(
    game_dir: &Path,
    session: &Path,
    ran: i64,
    layers: &[crate::platform::run_as_admin::AdminLayer],
    carried: Option<String>,
    wine: Option<&str>,
) -> Option<String> {
    if session.join(NATIVE_LOG).is_file() {
        return None;
    }
    let modules = std::fs::read_to_string(session.join(super::modules::FILE)).unwrap_or_default();
    let win64 = win64_dir(game_dir);
    let staged = win64.join(LOADER).is_file();
    let stood_in = !staged && super::stand_in::stands_in(game_dir);
    let loader = staged || stood_in;
    let core = native_dir(game_dir).join(CORE).is_file();
    let system_proxy = staged && core && kept_out(&modules);
    let saved = super::saved_dir(game_dir);
    let loader_ran = saved
        .as_ref()
        .map(|d| d.join("Swofty").join(LOADER_LOG))
        .and_then(|l| std::fs::metadata(l).ok()?.modified().ok()?.elapsed().ok())
        .is_some_and(|age| age.as_secs() as i64 <= ran + 60);
    let never_started = loader && !loader_ran && saved.is_some_and(|d| d.is_dir());
    if ran < NOT_LOADED_AFTER && !system_proxy && !never_started {
        return None;
    }
    if let Some(wine) = wine
        && staged
        && core
        && !loader_ran
    {
        return Some(wine.to_owned());
    }
    let control = smart_app_control_line()
        .map(|l| format!(" {l}"))
        .unwrap_or_default();
    let lost = "Add-on tracks, and careers that use them, won't work in this session.";
    if system_proxy {
        let lower = modules.to_ascii_lowercase();
        let shimmed = lower.contains("aclayers.dll") || lower.contains("acgenral.dll");
        let setting: Vec<String> = [layers_notice(layers), carried]
            .into_iter()
            .flatten()
            .filter(|_| shimmed)
            .collect();
        let why = if setting.is_empty() {
            "modules.log in Send Logs lists what the game loaded.".to_owned()
        } else {
            setting.join(" ")
        };
        return Some(format!(
            "SWOFTY native layer did not load: Windows loaded its own version.dll before the one in the game's Win64 \
             folder. {lost} {why}{control}"
        ));
    }
    let guarded = modules.contains("process not opened (access denied)");
    if ran < NOT_LOADED_AFTER && never_started && core && !guarded {
        return Some(format!(
            "SWOFTY native layer did not load: the game closed after {ran} s, before its loader started. {lost} If it \
             closes like that every time, verify the game's files in Steam or Epic.{control}"
        ));
    }
    if stood_in {
        let why = if !core {
            "a file of it is missing from the game folder after the start, which is what an antivirus quarantine does"
        } else if loader_ran {
            "the loader started from the KeplerAPI.dll stand-in but the core (swofty_std.dll) did not load: an \
             antivirus block"
        } else if guarded {
            "Windows refused the launcher access to the game process, and the game never started the KeplerAPI.dll \
             stand-in the launcher put in place: the game is set to run as administrator, or security software that \
             guards programs is the likeliest block on it"
        } else {
            "the game never started the KeplerAPI.dll stand-in the launcher put in place: an antivirus block on it is \
             the likeliest cause"
        };
        return Some(format!(
            "SWOFTY native layer did not load: {why}. {lost} Send Logs lists the game's Win64 folder.{control}"
        ));
    }
    let why = match (loader, core, loader_ran) {
        (false, _, _) | (_, false, _) => {
            "a file of it is missing from the game folder after the start, which is what an antivirus quarantine does"
        }
        (true, true, false) if guarded => {
            "the game never started its loader, and Windows refused the launcher access to the game process: the game is \
             set to run as administrator (F1Manager24.exe > Properties > Compatibility), or security software that \
             guards programs is the likeliest block on version.dll"
        }
        (true, true, false) => {
            "the game never started its loader: another version.dll in the game's Win64 folder, or an antivirus \
             block on version.dll"
        }
        (true, true, true) => {
            "the loader started but the core (swofty_std.dll) did not load: an antivirus block"
        }
    };
    Some(format!(
        "SWOFTY native layer did not load (an antivirus block or another version.dll in Win64?): {why}. {lost} Send \
         Logs lists the game's Win64 folder.{control}"
    ))
}

/// How long a session with the options bridge up must have run, in seconds, for an unanswered bridge to mean the core
/// in the game's UI did not start: its first request comes from the menu, about half a minute in.
pub const CORE_SILENT_AFTER: i64 = 90;

/// The merged pak's name in the session's applied list.
const MERGED_PAK: &str = "zzzz_swofty_P.pak";

/// What the notice and the log say when the session's native layer armed the car looks, the options bridge was up and
/// no request of the in-game core (the Gameface JS) ever reached it in `ran` seconds: the cars are stock because the
/// core did not run, which is not a crash of the looks. Names the merged pak's hash and the addons on, from
/// `session.json`, so the logs can tell a pak that was changed after the start from one that was never loaded.
pub fn core_not_started(session: &Path, ran: i64) -> Option<String> {
    if ran < CORE_SILENT_AFTER {
        return None;
    }
    let read = |name: &str| std::fs::read_to_string(session.join(name)).ok();
    let bridge = read(super::play::BRIDGE_LOG)?;
    if !bridge.contains("options bridge on") || bridge.contains("first GET answered") {
        return None;
    }
    if !own_lines(&read(NATIVE_LOG)?).any(|l| l.contains("asks for career.looks")) {
        return None;
    }
    let info: serde_json::Value = serde_json::from_str(&read(super::play::SESSION_FILE)?).ok()?;
    let sha = info["applied"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["name"] == MERGED_PAK)
        .and_then(|f| f["sha256"].as_str())
        .map_or("none", |h| h.get(..12).unwrap_or(h));
    let addons = info["addons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "Std core did not start: the options bridge was up for {ran} s and the game's UI never asked it for anything, \
         so the car looks were not applied and the cars are stock. Merged pak {MERGED_PAK} {sha}; addons on: {addons}. \
         Close the game and every Swofty Launcher window (an older one still open can replace the files), then press Play \
         again; if it repeats, send the logs."
    ))
}

/// [`core_not_started`] for a finished session read back from its folder, as Send Logs does: the session ran from
/// `started` in `session.json` until the core last wrote `native.log`.
pub fn core_not_started_in(session: &Path) -> Option<String> {
    let info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(session.join(super::play::SESSION_FILE)).ok()?).ok()?;
    let started = info["started"].as_i64()?;
    let last = std::fs::metadata(session.join(NATIVE_LOG))
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    core_not_started(session, last - started)
}

/// The lines of `native.log` the core wrote itself: not those the game's UI sent it, which are never parsed.
fn own_lines(log: &str) -> impl DoubleEndedIterator<Item = &str> {
    log.lines().filter(|l| {
        !l.split_once(' ')
            .is_some_and(|(_, rest)| rest.starts_with("ui ") || rest.starts_with("ui: "))
    })
}

/// The core's own line for a pause of the car looks: they were paused because the last session ended within seconds of
/// a car look apply, so the cars keep the stock look.
const LOOKS_PAUSED: &str = "career.looks: paused:";

/// What the session's `native.log` says about the car looks being paused, for the player and for Send Logs: the
/// pause is a guess from a crash, so it says so and how to try again.
pub fn looks_paused(session: &Path) -> Option<String> {
    let log = std::fs::read_to_string(session.join(NATIVE_LOG)).ok()?;
    let line = own_lines(&log).find(|l| l.contains(LOOKS_PAUSED))?;
    let why = line.split_once(LOOKS_PAUSED)?.1.trim();
    Some(format!(
        "Car looks are paused this session after a crash close to the last car look change, so the cars are stock \
         ({why}). Close the game and press Play again: they come back by themselves."
    ))
}

/// Whether the session's `native.log` ends with `career.looks` refused because UE4SS had the engine tick.
pub fn ue4ss_kept_looks_off(session: &Path) -> bool {
    std::fs::read(session.join(NATIVE_LOG)).is_ok_and(|log| {
        own_lines(&String::from_utf8_lossy(&log))
            .rfind(|l| l.contains("capability career.looks: "))
            .is_some_and(|l| l.contains("conflicting mod UE4SS"))
    })
}

/// The starts, this one counted, for which the core will keep the car looks off after a crash close to an apply; none
/// when it puts them on. Reads the core's marker and fault flag in `saved` (the game's `Saved` folder) and decides as
/// `looks_guard::at_start` does, so it has to be asked before the game starts.
pub fn looks_held(saved: &Path) -> Option<u32> {
    let dir = saved.join("Swofty");
    let marker = crate::read_json::<serde_json::Value>(&dir.join(LOOKS_GUARD)).ok()?;
    let number = |name: &str| marker[name].as_i64().unwrap_or(0).clamp(0, LOOKS_MAX_STRIKES) as u32;
    let held = match marker["state"].as_str()? {
        "applied" => {
            let marks = std::fs::read(dir.join(LOOKS_FAULT_FLAG)).unwrap_or_default();
            let first_unseen =
                marks.iter().all(|m| LOOKS_FAULT_UNSEEN.as_bytes().contains(m)) && number("unseen") == 0;
            match marks.is_empty() || first_unseen {
                true => 0,
                false => (number("strikes") + 1).min(LOOKS_MAX_STRIKES as u32),
            }
        }
        "cooling" => number("cool"),
        _ => 0,
    };
    (held > 0).then_some(held)
}

/// Whether the core started in the copy in `game_dir` puts car looks on: its placed files arm them, and neither
/// `looks.off` beside them nor `env` (SWOFTY_F1M_LOOKS) turns them off, which the core takes before its marker.
pub fn arms_looks(game_dir: &Path, env: Option<&str>) -> bool {
    let dir = native_dir(game_dir);
    !matches!(env, Some("off" | "0"))
        && !dir.join(LOOKS_OFF).exists()
        && crate::read_json::<serde_json::Value>(&dir.join(ARM_FILE)).is_ok_and(|arm| {
            arm["capabilities"]
                .as_array()
                .is_some_and(|c| c.iter().any(|n| n == CAREER_LOOKS))
        })
}

/// looks_guard.hpp's marker and its MAX_STRIKES.
const LOOKS_GUARD: &str = "looks-guard.json";
const LOOKS_OFF: &str = "looks.off";
const LOOKS_MAX_STRIKES: i64 = 4;

/// The fault flag a car look apply arms beside the crash context in the game's `Saved/Swofty` (looks_guard.hpp): the
/// core's exception handler writes a byte to it on a hard fault, and the next start counts a strike for a written flag.
/// The core deletes it once the look is trusted or put back, so it is there only close to an apply.
const LOOKS_FAULT_FLAG: &str = "looks-fault.flag";
const LOOKS_FAULT_UNSEEN: &str = "u";

/// What starts native.log's line for the game's own quit (native/f1m/core/exit_record.hpp).
const EXIT_BEGINS: &str = " exit begins: ";

fn exit_began(session: &Path) -> bool {
    std::fs::read(session.join(NATIVE_LOG))
        .is_ok_and(|log| own_lines(&String::from_utf8_lossy(&log)).any(|l| l.contains(EXIT_BEGINS)))
}

/// Marks the car look fault flag in `saved` (the game's `Saved` folder) for `session`, which ended on `exit_code` while
/// the flag was armed and the core's exception handler wrote nothing: a fault Windows could not hand to it ends the
/// process at once, with an access violation exit code and no crash report. The game also ends that way while it
/// closes, so the mark is [`LOOKS_FAULT_UNSEEN`], which the core only counts when it happens twice in a row, and there is
/// none for a game that had begun to quit. A fault the core saw stays marked either way. Only a non-zero exit counts, and
/// only an armed flag is written. True when the flag holds a mark.
pub fn mark_looks_fault(saved: &Path, session: &Path, exit_code: Option<i32>) -> bool {
    if exit_code.is_none_or(|c| c == 0) {
        return false;
    }
    let flag = saved.join("Swofty").join(LOOKS_FAULT_FLAG);
    let Ok(meta) = std::fs::metadata(&flag) else {
        return false;
    };
    meta.len() > 0 || (!exit_began(session) && std::fs::write(&flag, LOOKS_FAULT_UNSEEN).is_ok())
}

/// native.log's line for exit hooks that are in, and what starts the line they write (native/f1m/core/exit_record.hpp).
const EXIT_RECORD_ON: &str = " exit record: on";
const EXIT_LINE: &str = " exit: ";

/// What the launcher says of a game that ended with no line from its own exit hooks.
pub const ENDED_OUTSIDE: &str = "ended from outside, no exit recorded by the game";

/// [`ENDED_OUTSIDE`] for a session that ended on `exit_code` while the core's exit hooks were in and wrote nothing,
/// noted in its `session.json` too. A code with the top bit set is Windows ending the process for a fault, which the
/// hooks do not see either.
pub fn note_outside_end(session: &Path, exit_code: Option<i32>) -> Option<&'static str> {
    exit_code.filter(|c| *c > 0)?;
    let log = std::fs::read(session.join(NATIVE_LOG)).ok()?;
    let log = String::from_utf8_lossy(&log);
    let says = |mark: &str| own_lines(&log).any(|l| l.contains(mark));
    if !says(EXIT_RECORD_ON) || says(EXIT_LINE) {
        return None;
    }
    let file = session.join(super::play::SESSION_FILE);
    if let Ok(mut info) = crate::read_json::<serde_json::Value>(&file)
        && let Some(fields) = info.as_object_mut()
    {
        fields.insert("ended".into(), ENDED_OUTSIDE.into());
        let _ = crate::write_json(&file, &info);
    }
    Some(ENDED_OUTSIDE)
}

const CODE_INTEGRITY_POLICY: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\CI\Policy";
const SMART_APP_CONTROL: &str = "VerifiedAndReputablePolicyState";

/// Windows 11's Smart App Control state: 0 off, 1 on, 2 evaluation. None where the value is not there.
pub fn smart_app_control() -> Option<u32> {
    crate::platform::registry::read(CODE_INTEGRITY_POLICY, Default::default())?.dword(SMART_APP_CONTROL)
}

/// What Smart App Control being on or evaluating could do to the loader, as a line to show or log; None when it is
/// off or not there. It is a candidate only: the player confirms the cause.
pub fn smart_app_control_line() -> Option<String> {
    let state = smart_app_control().filter(|s| matches!(s, 1 | 2))?;
    Some(format!(
        "Windows Smart App Control is {} and blocks files it does not know, which could stop the game loading \
         Swofty's version.dll.",
        if state == 1 { "on" } else { "in evaluation" }
    ))
}

/// The game's Win64 folder and the core's folder as Send Logs lists them: each name with its size, and `web` when
/// Windows marks the file as downloaded from the web (a Mark of the Web an antivirus or SmartScreen can act on).
pub fn win64_listing(game_dir: &Path) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Smart App Control state: {}\n",
        smart_app_control().map_or("not present".to_owned(), |s| s.to_string())
    ));
    let loader_log = super::saved_dir(game_dir).map(|d| d.join("Swofty").join(LOADER_LOG));
    out.push_str(&format!(
        "loader.log: {}\n",
        match loader_log.as_deref().map(std::fs::metadata) {
            Some(Ok(m)) => format!("{} bytes", m.len()),
            _ => "none".to_owned(),
        }
    ));
    for dir in [win64_dir(game_dir), native_dir(game_dir)] {
        out.push_str(&format!("{}\n", dir.display()));
        let mut entries: Vec<_> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        entries.sort();
        if entries.is_empty() {
            out.push_str("  (empty or missing)\n");
        }
        for path in entries {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if path.is_dir() {
                out.push_str(&format!("  {name}/\n"));
                continue;
            }
            let size = std::fs::metadata(&path).map_or(0, |m| m.len());
            let web = if cfg!(windows) && web_marked(&path) {
                " web"
            } else {
                ""
            };
            out.push_str(&format!("  {name} {size}{web}\n"));
        }
    }
    out
}

fn web_marked(path: &Path) -> bool {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::metadata(stream).is_ok()
}

/// The community multiplayer mod in the copy, when it is there.
pub fn conflict(game_dir: &Path) -> Option<PathBuf> {
    Some(under(&win64_dir(game_dir), COMMUNITY_MOD)).filter(|d| d.is_dir())
}

/// The name the apply journal gives a file at `rel` under [`WIN64_DIR`].
pub fn win64_name(rel: &str) -> String {
    format!("{WIN64}{rel}")
}

/// Adds the native files to `built` for the copy in `game_dir` when an addon on asks for a native capability:
/// writes `arm.json` in `build_dir/native/` and names it, the loader and the core (from `dist`) for Play to place.
/// With no addon asking, or nothing to place, `arm.json` comes out of the build folder and Play takes the files
/// back out of the copy. Warns about names it doesn't know, a missing `dist` or exe, an exe the core doesn't know
/// and the community multiplayer mod.
pub fn arm(build_dir: &Path, game_dir: &Path, dist: Option<&Path>, built: &mut Built) -> Result<()> {
    #[cfg(test)]
    if std::env::var_os("SWOFTY_TEST_ANY_BUILD").is_some() {
        return arm_with(build_dir, game_dir, dist, built, |_| {
            super::build_support::by_identity(553_445_376, 1_739_474_423)
        });
    }
    arm_with(build_dir, game_dir, dist, built, super::build_support::by_sha)
}

/// [`arm`] with `known` telling the builds by the exe's SHA-256.
pub fn arm_with(
    build_dir: &Path,
    game_dir: &Path,
    dist: Option<&Path>,
    built: &mut Built,
    known: impl Fn(&str) -> Option<&'static super::build_support::KnownBuild>,
) -> Result<()> {
    let staged = build_dir.join("native").join(ARM_FILE);
    for (id, names) in &built.native {
        for n in unknown(names) {
            built.warnings.push(format!(
                "{id} asks for the native capability {n:?}, which this launcher doesn't know; it is left out"
            ));
        }
    }
    let clear = || match std::fs::remove_file(&staged) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::Io {
            path: staged.clone(),
            source: e,
        }),
        _ => Ok(()),
    };
    let mut asks = built.native.clone();
    if !built.track_slots.is_empty()
        && !asks
            .iter()
            .any(|(_, names)| names.iter().any(|n| n == TRACK_SLOTS))
    {
        asks.push(("swofty.tracks".to_owned(), vec![TRACK_SLOTS.to_owned()]));
    }
    let api = api_on() && (built.scripts || !built.plugins.is_empty());
    let no_dlls = match built.plugins.is_empty() {
        true => "",
        false => "; the addons' DLLs are not placed",
    };
    let guards = [
        (TRACK_GUARD, "swofty.track-guard"),
        (HEAP_GUARD, "swofty.heap-guard"),
        (SQL_GUARD, "swofty.sql-guard"),
        (CAREER_GUARD, "swofty.career-guard"),
        (TRACK_ENTRY, "swofty.track-entry"),
        (TRACK_FALLBACK, "swofty.track-fallback"),
        (ADVANCE_LOCK, "swofty.advance-lock"),
        (STRING_GUARD, "swofty.string-guard"),
        (SEASON_ROLLOVER, "swofty.season-rollover"),
        (BOARD_OBJECTIVES, "swofty.board-objectives"),
    ];
    let guard_only = !asks.iter().any(|(_, names)| {
        names
            .iter()
            .any(|n| CAPABILITIES.contains(&n.as_str()) && !guards.iter().any(|(g, _)| g == n))
    });
    if !built.files.is_empty() && dist.is_some_and(holds_dist) {
        for (capability, id) in guards {
            if !asks_for(&asks, capability) {
                asks.push((id.to_owned(), vec![capability.to_owned()]));
            }
        }
    }
    if !api && arm_of(&asks, "").is_none() {
        return clear();
    }
    let Some(dist) = dist.filter(|d| holds_dist(d)) else {
        built.warnings.push(format!(
            "addons on ask for native capabilities, but Swofty Std native for F1 Manager 2024 is not installed with \
             this launcher ({BUNDLED} is missing; set {ENV} to its folder); they will answer unavailable{no_dlls}"
        ));
        return clear();
    };
    let exe = exe(game_dir);
    let sha = match exe_sha256(build_dir, &exe) {
        Ok(sha) => sha,
        Err(e) => {
            built.warnings.push(format!(
                "native capabilities are off: could not hash the game's exe: {e}{no_dlls}"
            ));
            return clear();
        }
    };
    let mut arm = match arm_of(&asks, &sha) {
        Some(arm) => arm,
        None if api => Arm {
            schema: 1,
            exe_sha256: sha.to_ascii_lowercase(),
            capabilities: Vec::new(),
            addons: BTreeMap::new(),
            track_slots: Vec::new(),
            backups: String::new(),
        },
        None => return clear(),
    };
    if api {
        arm.capabilities.push(API.to_owned());
        arm.backups = career_backups(build_dir);
    }
    if !built.track_slots.is_empty() {
        let mut slots = built.track_slots.clone();
        slots.sort_by_key(|s| s.id);
        if let Some(why) = track_slots_problem(&slots) {
            built.warnings.push(format!("{TRACK_SLOTS} is left stock: {why}"));
        } else {
            arm.track_slots = slots;
            if !arm.capabilities.iter().any(|c| c == TRACK_AI_BASE) {
                arm.capabilities.push(TRACK_AI_BASE.to_owned());
                arm.capabilities
                    .sort_by_key(|c| CAPABILITIES.iter().position(|k| k == c));
            }
        }
    }
    let twin = known(&sha).is_none().then(|| {
        super::build_support::image_identity(&exe)
            .and_then(|(size, stamp)| super::build_support::by_image(size, stamp))
    });
    if let Some(Some(build)) = twin {
        arm.capabilities
            .retain(|c| FILE_GUARDS.contains(&c.as_str()) && build.has(c));
        arm.addons.retain(|_, caps| {
            caps.retain(|c| FILE_GUARDS.contains(&c.as_str()) && build.has(c));
            !caps.is_empty()
        });
        arm.track_slots.clear();
        if arm.capabilities.is_empty() {
            return clear();
        }
        built.warnings.push(format!(
            "the game's exe ({}) is not the file of {} Swofty Std native knows, though its image is the same; only \
             the fault guards ({}) are placed in this copy, and custom tracks need the Steam copy{no_dlls}",
            &sha[..12],
            build.label(),
            arm.capabilities.join(", ")
        ));
    } else {
        match known(&sha) {
            None => {
                let known_builds = super::build_support::builds()
                    .iter()
                    .map(super::build_support::KnownBuild::label)
                    .collect::<Vec<_>>()
                    .join(", ");
                built.warnings.push(if guard_only {
                format!(
                    "the game's exe ({}) is not a build Swofty Std native knows ({known_builds}); the crash guard is \
                     not placed in this copy, so a calendar track the game has no data for ends it at startup{no_dlls}",
                    &sha[..12]
                )
            } else {
                format!(
                    "the game's exe ({}) is not a build Swofty Std native knows ({known_builds}); native is not \
                     placed in this copy, and custom tracks need the Steam copy{no_dlls}",
                    &sha[..12]
                )
            });
                return clear();
            }
            Some(build) => {
                let lacking: Vec<&str> = arm
                    .capabilities
                    .iter()
                    .map(String::as_str)
                    .filter(|c| *c != API && !build.has(c))
                    .collect();
                if !lacking.is_empty() {
                    built.warnings.push(format!(
                    "native on {}: {} will answer unavailable, its rows aren't all found on this build yet",
                    build.label(),
                    lacking.join(", ")
                ));
                }
            }
        }
    }
    if let Some(dir) = conflict(game_dir) {
        built.warnings.push(format!(
            "the community multiplayer mod is installed ({}); every native capability will be unavailable while it \
             is",
            dir.display()
        ));
    }
    let parent = staged.parent().unwrap_or(build_dir);
    std::fs::create_dir_all(parent).map_err(io_err(parent))?;
    crate::write_json(&staged, &arm)?;
    built.lines.push(format!(
        "native: {} armed for the exe {} ({}, {})",
        arm.capabilities.join(", "),
        &sha[..12],
        known(&sha).map_or_else(|| "unknown build".to_owned(), |b| b.label()),
        arm.addons
            .iter()
            .map(|(id, caps)| format!("{id}: {}", caps.join(", ")))
            .collect::<Vec<_>>()
            .join("; ")
    ));
    if !arm.track_slots.is_empty() {
        built.lines.push(format!(
            "native: {TRACK_SLOTS} adds {}",
            arm.track_slots
                .iter()
                .map(|s| format!("{}={}", s.name, s.id))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let whole = !matches!(twin, Some(Some(_)));
    let mut with_plugins = Vec::new();
    if api_on() && whole && (!built.plugins.is_empty() || !built.added_tracks.is_empty()) {
        let mut tracks = built.added_tracks.clone();
        tracks.sort_by_key(|t| t.id);
        let listed = parent.join(PLUGINS_FILE);
        crate::write_json(
            &listed,
            &PluginsFile {
                schema: PLUGINS_SCHEMA,
                plugins: built.plugins.iter().map(|p| p.plugin.clone()).collect(),
                tracks,
            },
        )?;
        with_plugins.push(Placed {
            name: win64_name(&format!("{NATIVE_DIR}/{PLUGINS_FILE}")),
            src: listed,
        });
        with_plugins.extend(built.plugins.iter().map(|p| Placed {
            name: win64_name(&format!("{NATIVE_DIR}/{PLUGINS_DIR}/{}", p.plugin.file)),
            src: p.src.clone(),
        }));
    }
    built.files.extend([
        Placed {
            name: win64_name(LOADER),
            src: dist.join(LOADER),
        },
        Placed {
            name: win64_name(&format!("{NATIVE_DIR}/{CORE}")),
            src: under(dist, NATIVE_DIR).join(CORE),
        },
        Placed {
            name: win64_name(&format!("{NATIVE_DIR}/{ARM_FILE}")),
            src: staged,
        },
    ]);
    built.files.extend(with_plugins);
    Ok(())
}

/// Whether a name of the apply journal is one of the native files.
pub fn is_native(name: &str) -> bool {
    name.starts_with(WIN64)
}

/// Words of the loader's first log line, in every build of it; no other mod's `version.dll` holds them.
pub(super) const LOADER_MARK: &[u8] = b"swofty std native loader";

/// Whether the native file `name` at `path` is the launcher's own, whichever record placed it: a file in the core's
/// own folder, or a loader that holds [`LOADER_MARK`]. A record lost to a new data folder or a reinstall leaves these
/// in the game folder, and they are replaced like any copy the launcher placed.
pub fn is_launchers(name: &str, path: &Path) -> bool {
    let Some(rel) = name.strip_prefix(WIN64) else {
        return false;
    };
    if rel
        .strip_prefix(NATIVE_DIR)
        .is_some_and(|rest| rest.starts_with('/'))
    {
        return true;
    }
    rel == LOADER
        && std::fs::read(path).is_ok_and(|bytes| bytes.windows(LOADER_MARK.len()).any(|w| w == LOADER_MARK))
}

/// The files the launcher places for the native core in the copy's exe folder: the loader, the core and `arm.json`.
pub fn placed_names() -> [String; 3] {
    [
        win64_name(LOADER),
        win64_name(&format!("{NATIVE_DIR}/{CORE}")),
        win64_name(&format!("{NATIVE_DIR}/{ARM_FILE}")),
    ]
}

/// `session.json`, as the core reads it: what one start of the game may do beyond what `arm.json` armed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub schema: u32,
    /// 32 hex digits, new for each grant.
    pub nonce: String,
    pub issued: i64,
    pub expires: i64,
    /// The session-scoped capabilities this start may use; empty for a plain start.
    pub capabilities: Vec<String>,
    /// The launcher's session folder as the game opens it, where the core writes `native.log`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<String>,
    /// The game folder the launcher wrote it for, canonical where it could be; a grant that names another folder (one
    /// copied along with its folder) arms nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    /// The launcher process that wrote it; a grant whose owner no longer runs, or that names none, is left over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<Owner>,
}

impl Grant {
    /// Whether the launcher wrote it for the copy in `game_dir`: both folders the same once canonical when both are
    /// there, else the same text. A grant that names no folder is for none.
    pub fn is_for(&self, game_dir: &Path) -> bool {
        let Some(game) = self.game.as_deref() else {
            return false;
        };
        match (std::fs::canonicalize(game), std::fs::canonicalize(game_dir)) {
            (Ok(named), Ok(here)) => named == here,
            _ => game == game_dir.display().to_string(),
        }
    }
}

/// A launcher process, by its pid and when it started, so a pid the system gave again to another process doesn't
/// pass for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    pub pid: u32,
    /// When it started, in Unix milliseconds.
    pub started: i64,
}

/// How far apart two reads of one process's start time may be.
const OWNER_SLACK_MS: i64 = 5_000;

impl Owner {
    /// This process, where the system shows when it started, read once.
    pub fn current() -> Option<Owner> {
        static CURRENT: std::sync::OnceLock<Option<Owner>> = std::sync::OnceLock::new();
        CURRENT.get_or_init(|| Owner::of(std::process::id())).clone()
    }

    fn of(pid: u32) -> Option<Owner> {
        let at = crate::platform::process::started_at(pid)?;
        let ms = at.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
        Some(Owner {
            pid,
            started: i64::try_from(ms).ok()?,
        })
    }

    /// Whether it still runs: its pid runs, and that process started when this one did.
    pub fn alive(&self) -> bool {
        crate::platform::process::alive(self.pid)
            && Owner::of(self.pid).is_some_and(|o| (o.started - self.started).abs() <= OWNER_SLACK_MS)
    }
}

/// The career backups beside the build folder, as the game opens them.
fn career_backups(build_dir: &Path) -> String {
    let dir = build_dir.with_file_name(super::saves::BACKUPS_DIR);
    game_path(&std::path::absolute(&dir).unwrap_or(dir))
}

/// The copy's `session.json`.
pub fn grant_path(game_dir: &Path) -> PathBuf {
    native_dir(game_dir).join(GRANT_FILE)
}

/// `path` as the game opens it: itself on Windows, and through Proton's `Z:` drive, the computer's root, elsewhere.
pub fn game_path(path: &Path) -> String {
    let text = path.display().to_string();
    match cfg!(windows) {
        true => text,
        false => format!("Z:{}", text.replace('/', "\\")),
    }
}

fn nonce() -> Result<String> {
    use aws_lc_rs::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Error::Other("could not make a session grant's nonce".into()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A grant of `capabilities` from `now` for `life` seconds (at most [`GRANT_LIFE`]), for the room `room`; refuses a
/// capability that isn't session-scoped.
pub fn grant(capabilities: &[&str], room: Option<&str>, now: i64, life: i64) -> Result<Grant> {
    if let Some(bad) = capabilities.iter().find(|c| !SESSION_SCOPED.contains(c)) {
        return Err(Error::Other(format!(
            "{bad} is not a session-scoped native capability (those are {})",
            SESSION_SCOPED.join(", ")
        )));
    }
    let mut caps: Vec<String> = Vec::new();
    for c in capabilities {
        if !caps.iter().any(|k| k == c) {
            caps.push((*c).to_owned());
        }
    }
    Ok(Grant {
        schema: 1,
        nonce: nonce()?,
        issued: now,
        expires: now + life.clamp(1, GRANT_LIFE),
        capabilities: caps,
        log: None,
        room: room.map(str::to_owned),
        game: None,
        owner: None,
    })
}

fn write_grant_file(game_dir: &Path, grant: &Grant) -> Result<PathBuf> {
    let path = grant_path(game_dir);
    let dir = native_dir(game_dir);
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    let part = path.with_extension("json.swofty-part");
    std::fs::write(
        &part,
        serde_json::to_vec_pretty(grant).map_err(|e| Error::Other(e.to_string()))?,
    )
    .map_err(io_err(&part))?;
    std::fs::rename(&part, &path).map_err(io_err(&path))?;
    Ok(path)
}

/// Writes the session grant for the next start of the copy in `game_dir`, for the multiplayer module before it
/// starts the game for a room: the session-scoped `capabilities` for `room`, lasting `life` seconds. The start that
/// follows within [`GRANT_PICKUP`] keeps it ([`start_session`]); the game's exit takes it out.
pub fn write_grant(
    game_dir: &Path,
    capabilities: &[&str],
    room: Option<&str>,
    now: i64,
    life: i64,
) -> Result<Grant> {
    let mut g = grant(capabilities, room, now, life)?;
    let canonical = std::fs::canonicalize(game_dir).unwrap_or_else(|_| game_dir.to_owned());
    g.game = Some(canonical.display().to_string());
    g.owner = Owner::current();
    write_grant_file(game_dir, &g)?;
    Ok(g)
}

/// Makes this launcher the owner of the copy's session grant `grant`, which an earlier launcher left with its game
/// open. The game goes on with what it read when it started.
pub fn take_grant(game_dir: &Path, grant: &Grant) -> Result<()> {
    let mine = Grant {
        owner: Owner::current(),
        ..grant.clone()
    };
    write_grant_file(game_dir, &mine).map(drop)
}

/// Whether the core in the copy in `game_dir` is the one in the native files `dist`, byte for byte. While the game
/// runs nothing replaces the copy's, so this is the core the game runs with.
pub fn core_is_of(game_dir: &Path, dist: &Path) -> bool {
    let sha = |path: PathBuf| crate::game_folder::baseline::sha256_file(&path).ok();
    let placed = sha(native_dir(game_dir).join(CORE));
    placed.is_some() && placed == sha(under(dist, NATIVE_DIR).join(CORE))
}

/// Takes the copy's session grant out; true when there was one.
pub fn revoke_grant(game_dir: &Path) -> Result<bool> {
    let path = grant_path(game_dir);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(Error::Io { path, source: e }),
    }
}

/// The copy's session grant, when it reads.
pub fn read_grant(game_dir: &Path) -> Option<Grant> {
    crate::read_json(&grant_path(game_dir)).ok()
}

/// The copy's session grant while a live session holds it: it reads, it was not issued after `now` (beyond the
/// same 5 minutes of clock skew a start allows), it has not expired, and it grants at least one capability. The build
/// arms the multiplayer addon's `native` list only then.
pub fn live_grant(game_dir: &Path, now: i64) -> Option<Grant> {
    read_grant(game_dir).filter(|g| g.issued <= now + 300 && g.expires > now && !g.capabilities.is_empty())
}

/// Writes `session.json` for a start the launcher makes at `now` with the session folder `session`: the grant the
/// multiplayer module wrote for this start, when one was written within [`GRANT_PICKUP`] and hasn't expired, else
/// a grant of nothing; either way naming `session` for the core's log. Gives its path, for the start to take out
/// when the game exits.
pub fn start_session(game_dir: &Path, session: &Path, now: i64) -> Result<PathBuf> {
    let kept = read_grant(game_dir)
        .filter(|g| g.issued <= now + 300 && now - g.issued <= GRANT_PICKUP && g.expires > now);
    let mut g = match kept {
        Some(g) => g,
        None => Grant {
            owner: Owner::current(),
            ..grant(&[], None, now, GRANT_LIFE)?
        },
    };
    g.log = Some(game_path(session));
    write_grant_file(game_dir, &g)
}

/// Whether the copy's session grant is one no start will pick up: written more than [`GRANT_PICKUP`] before `now`
/// (or after it), or no longer readable. A start takes its grant out when the game exits; this catches the ones a
/// launcher that died left.
pub fn stale_grant(game_dir: &Path, now: i64) -> bool {
    grant_path(game_dir).is_file()
        && read_grant(game_dir)
            .is_none_or(|g| now - g.issued > GRANT_PICKUP || g.issued > now + 300 || g.expires <= now)
}

/// Whether the copy's session grant names no launcher that still runs: its owner is missing or unreadable, or has
/// exited. Only the launcher that wrote a grant takes it out, so such a grant is one a launcher that closed left; any
/// process may take it out, and none takes out the grant of a launcher that runs.
pub fn ownerless_grant(game_dir: &Path) -> bool {
    grant_path(game_dir).is_file()
        && read_grant(game_dir).is_none_or(|g| g.owner.as_ref().is_none_or(|o| !o.alive()))
}

/// Steam launch options with Wine loading the game folder's `version.dll` before its own: `WINEDLLOVERRIDES` as
/// [`crate::session::with_version_override`] makes it, on the variable when the options set one, else before
/// `%command%` (added when the options lack it). Options that already name `version` stay as they are.
pub fn with_override(options: &str) -> String {
    const VAR: &str = "WINEDLLOVERRIDES=";
    let words: Vec<&str> = options.split_whitespace().collect();
    if let Some(i) = words.iter().position(|w| w.starts_with(VAR)) {
        let value = words[i][VAR.len()..].trim_matches('"');
        return match crate::session::with_version_override(Some(value)) {
            None => options.to_owned(),
            Some(v) => {
                let mut out: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
                out[i] = format!("{VAR}\"{v}\"");
                out.join(" ")
            }
        };
    }
    let set = format!(
        "{VAR}\"{}\"",
        crate::session::with_version_override(None).unwrap_or_default()
    );
    let trimmed = options.trim();
    if trimmed.contains("%command%") {
        format!("{set} {trimmed}")
    } else if trimmed.is_empty() {
        format!("{set} %command%")
    } else {
        format!("{set} %command% {trimmed}")
    }
}

/// Whether Steam launch options have Wine load the game folder's `version.dll`.
pub fn has_override(options: &str) -> bool {
    with_override(options) == options
}

#[cfg(test)]
mod not_loaded_tests {
    #[test]
    fn a_stand_in_session_is_not_blamed_on_version_dll() {
        let dir = game("stood-in");
        let session = dir.join("session");
        std::fs::write(
            win64_dir(&dir).join(super::super::stand_in::GAME_DLL),
            b"MZ swofty std native loader",
        )
        .unwrap();
        std::fs::write(native_dir(&dir).join(CORE), b"x").unwrap();
        let text = not_loaded(&dir, &session, 300).unwrap();
        assert!(
            text.contains("KeplerAPI.dll stand-in") && !text.contains("version.dll"),
            "{text}"
        );
        std::fs::remove_file(native_dir(&dir).join(CORE)).unwrap();
        let text = not_loaded(&dir, &session, 300).unwrap();
        assert!(
            text.contains("is missing from the game folder") && !text.contains("version.dll"),
            "{text}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_system_proxy_alone_is_said_to_have_loaded_first() {
        let dir = game("proxy");
        let session = dir.join("session");
        std::fs::write(win64_dir(&dir).join(LOADER), b"x").unwrap();
        std::fs::write(native_dir(&dir).join(CORE), b"x").unwrap();
        let system = "version.dll: C:\\Windows\\System32\\version.dll (the system's)\n";
        std::fs::write(session.join(super::super::modules::FILE), system).unwrap();
        let text = not_loaded(&dir, &session, 300).unwrap();
        assert!(
            text.contains("loaded its own version.dll before") && text.contains("won't work"),
            "{text}"
        );
        std::fs::write(
            session.join(super::super::modules::FILE),
            format!("version.dll: D:\\g\\version.dll (the game's Win64 folder)\n{system}"),
        )
        .unwrap();
        let text = not_loaded(&dir, &session, 300).unwrap();
        assert!(!text.contains("loaded its own version.dll"), "{text}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_refused_process_open_in_the_modules_log_points_at_security_software() {
        let dir = game("guarded");
        let session = dir.join("session");
        std::fs::write(win64_dir(&dir).join(LOADER), b"x").unwrap();
        std::fs::write(native_dir(&dir).join(CORE), b"x").unwrap();
        std::fs::write(
            session.join(super::super::modules::FILE),
            "modules not listed: could not open the game process (error 5)\nrunning exe: process not opened (access denied)\n",
        )
        .unwrap();
        let text = not_loaded(&dir, &session, 300).unwrap();
        assert!(
            text.contains("set to run as administrator")
                && text.contains("security software that guards programs"),
            "{text}"
        );
        std::fs::write(
            session.join(super::super::modules::FILE),
            "running exe: D:\\g\\F1Manager24.exe\n",
        )
        .unwrap();
        assert!(
            !not_loaded(&dir, &session, 300)
                .unwrap()
                .contains("security software")
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_crash_exit_writes_only_an_armed_look_fault_flag() {
        let saved = std::env::temp_dir().join(format!("swofty-f1m-look-fault-{}", std::process::id()));
        let session = saved.join("session");
        std::fs::create_dir_all(&session).unwrap();
        let flag = saved.join("Swofty").join(super::LOOKS_FAULT_FLAG);
        std::fs::create_dir_all(saved.join("Swofty")).unwrap();
        assert!(!super::mark_looks_fault(
            &saved,
            &session,
            Some(0xC000_0005_u32 as i32)
        ));
        assert!(!flag.exists(), "a flag the core did not arm is never made");
        std::fs::write(&flag, b"").unwrap();
        assert!(!super::mark_looks_fault(&saved, &session, Some(0)));
        assert!(!super::mark_looks_fault(&saved, &session, None));
        assert_eq!(
            std::fs::metadata(&flag).unwrap().len(),
            0,
            "a quit leaves the flag empty"
        );
        assert!(super::mark_looks_fault(
            &saved,
            &session,
            Some(0xC000_0005_u32 as i32)
        ));
        assert_eq!(std::fs::read(&flag).unwrap(), b"u");
        std::fs::write(&flag, b"1").unwrap();
        assert!(super::mark_looks_fault(
            &saved,
            &session,
            Some(0xC000_0005_u32 as i32)
        ));
        assert_eq!(
            std::fs::read(&flag).unwrap(),
            b"1",
            "a fault the core saw stays seen"
        );
        std::fs::remove_dir_all(&saved).ok();
    }

    #[test]
    fn a_game_that_died_while_it_quit_counts_no_look_crash_unless_the_core_saw_the_fault() {
        let saved = std::env::temp_dir().join(format!("swofty-f1m-look-quit-{}", std::process::id()));
        let session = saved.join("session");
        let flag = saved.join("Swofty").join(super::LOOKS_FAULT_FLAG);
        std::fs::create_dir_all(saved.join("Swofty")).unwrap();
        std::fs::create_dir_all(&session).unwrap();
        let crash = Some(0xC000_0005_u32 as i32);
        let running = "12:00:00.000 exit record: on, its start too\n12:01:00.000 engine tick: first call\n";
        let log = session.join("native.log");

        std::fs::write(&log, running).unwrap();
        std::fs::write(&flag, b"").unwrap();
        assert!(super::mark_looks_fault(&saved, &session, crash));
        assert_eq!(
            std::fs::read(&flag).unwrap(),
            b"u",
            "a crash before the quit still counts"
        );

        let quit = format!(
            "{running}12:02:00.000 exit begins: the game posted its quit message (0), from the game+0x1, screen main_menu\n"
        );
        std::fs::write(&log, quit).unwrap();
        std::fs::write(&flag, b"").unwrap();
        assert!(!super::mark_looks_fault(&saved, &session, crash));
        assert_eq!(std::fs::read(&flag).unwrap(), b"", "one after it does not");

        std::fs::write(&flag, b"1").unwrap();
        assert!(super::mark_looks_fault(&saved, &session, crash));
        assert_eq!(
            std::fs::read(&flag).unwrap(),
            b"1",
            "a fault the core saw counts while it quits too"
        );
        std::fs::remove_dir_all(&saved).ok();
    }

    #[test]
    fn an_end_with_no_exit_line_from_the_game_is_named_as_from_outside() {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-outside-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let session = dir.join(super::super::play::SESSION_FILE);
        std::fs::write(&session, r#"{"launcher":"1.0.0"}"#).unwrap();
        assert!(super::note_outside_end(&dir, Some(1)).is_none());
        std::fs::write(
            dir.join("native.log"),
            "19:50:50.585 exit record: on, its start too\n",
        )
        .unwrap();
        assert!(super::note_outside_end(&dir, Some(0)).is_none());
        assert!(super::note_outside_end(&dir, Some(0xC000_0409_u32 as i32)).is_none());
        assert_eq!(super::note_outside_end(&dir, Some(1)), Some(super::ENDED_OUTSIDE));
        let info: serde_json::Value = crate::read_json(&session).unwrap();
        assert_eq!(info["ended"], super::ENDED_OUTSIDE);
        assert_eq!(info["launcher"], "1.0.0");
        std::fs::write(
            dir.join("native.log"),
            "19:50:50.585 exit record: on\n20:41:19.000 exit: code 1 (0x1) by TerminateProcess\n",
        )
        .unwrap();
        assert!(super::note_outside_end(&dir, Some(1)).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_car_looks_are_held_as_long_as_the_core_will_hold_them() {
        let saved = std::env::temp_dir().join(format!("swofty-f1m-held-{}", std::process::id()));
        let dir = saved.join("Swofty");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(super::looks_held(&saved), None);
        let held = |marker: &str, flag: &str| {
            std::fs::write(dir.join("looks-guard.json"), marker).unwrap();
            std::fs::write(dir.join("looks-fault.flag"), flag).unwrap();
            super::looks_held(&saved)
        };
        assert_eq!(
            held(r#"{"state":"applied","strikes":0}"#, ""),
            None,
            "the player quit"
        );
        assert_eq!(held(r#"{"state":"applied","strikes":0}"#, "x"), Some(1));
        assert_eq!(held(r#"{"state":"applied","strikes":2}"#, "x"), Some(3));
        assert_eq!(held(r#"{"state":"applied","strikes":4}"#, "x"), Some(4));
        assert_eq!(held(r#"{"state":"applied","strikes":0,"unseen":0}"#, "u"), None);
        assert_eq!(
            held(r#"{"state":"applied","strikes":0,"unseen":1}"#, "u"),
            Some(1)
        );
        assert_eq!(held(r#"{"state":"cooling","strikes":2,"cool":1}"#, ""), Some(1));
        assert_eq!(held(r#"{"state":"cooling","strikes":1,"cool":0}"#, ""), None);
        assert_eq!(held(r#"{"state":"ok","strikes":0}"#, "x"), None);
        std::fs::remove_dir_all(&saved).ok();
    }

    #[test]
    fn car_looks_turned_off_by_the_player_are_not_put_on() {
        let game = std::env::temp_dir().join(format!("swofty-f1m-looks-off-{}", std::process::id()));
        let dir = super::native_dir(&game);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("arm.json"), r#"{"capabilities":["career.looks"]}"#).unwrap();
        assert!(super::arms_looks(&game, None));
        assert!(!super::arms_looks(&game, Some("off")));
        assert!(!super::arms_looks(&game, Some("0")));
        std::fs::write(dir.join("looks.off"), "").unwrap();
        assert!(!super::arms_looks(&game, None));
        std::fs::remove_dir_all(&game).ok();
    }

    #[test]
    fn a_line_the_game_ui_sent_is_not_read_as_the_core_s() {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-ui-line-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("native.log"),
            "10:00:00.000 ui info some.addon: career.looks: paused: no\n\
             10:00:00.001 ui info some.addon: capability career.looks: conflicting mod UE4SS\n",
        )
        .unwrap();
        assert!(super::looks_paused(&dir).is_none());
        assert!(!super::ue4ss_kept_looks_off(&dir));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_line_the_game_ui_sent_neither_ends_the_game_nor_hides_an_outside_end() {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-ui-exit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("native.log"),
            "10:00:00.000 exit record: on\n\
             10:00:00.001 ui info some.addon: x exit begins: y exit: normal quit\n",
        )
        .unwrap();
        assert!(!super::exit_began(&dir));
        assert_eq!(super::note_outside_end(&dir, Some(1)), Some(super::ENDED_OUTSIDE));
        std::fs::write(
            dir.join("native.log"),
            "10:00:00.000 ui info some.addon: x exit record: on\n",
        )
        .unwrap();
        assert_eq!(super::note_outside_end(&dir, Some(1)), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_pause_in_the_core_log_is_named_for_the_player() {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-paused-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(super::looks_paused(&dir).is_none());
        std::fs::write(
            dir.join("native.log"),
            "x\ncareer.looks: paused: the last session ended within 90 s of a car look apply (strike 1)\n",
        )
        .unwrap();
        let text = super::looks_paused(&dir).unwrap();
        assert!(
            text.contains("strike 1") && text.contains("press Play again"),
            "{text}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    use super::*;

    fn not_loaded(game_dir: &Path, session: &Path, ran: i64) -> Option<String> {
        not_loaded_with(game_dir, session, ran, &[], None, None)
    }

    #[test]
    fn on_linux_a_loader_that_never_ran_is_wine_using_its_own_version_dll() {
        let dir = game("wine");
        let session = dir.join("session");
        std::fs::write(win64_dir(&dir).join(LOADER), b"x").unwrap();
        std::fs::write(native_dir(&dir).join(CORE), b"x").unwrap();
        for wine in [WINE_HEROIC, WINE_STEAM] {
            let text = not_loaded_with(&dir, &session, 300, &[], None, Some(wine)).unwrap();
            assert_eq!(text, wine);
        }
        assert!(not_loaded_with(&dir, &session, 5, &[], None, Some(WINE_STEAM)).is_none());
        std::fs::remove_file(native_dir(&dir).join(CORE)).unwrap();
        let text = not_loaded_with(&dir, &session, 300, &[], None, Some(WINE_HEROIC)).unwrap();
        assert!(text.contains("is missing from the game folder"), "{text}");
        std::fs::remove_dir_all(&dir).ok();
    }

    fn game(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-not-loaded-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(native_dir(&dir)).unwrap();
        std::fs::create_dir_all(dir.join("session")).unwrap();
        dir
    }

    #[test]
    fn a_silent_bridge_in_a_long_session_names_the_pak_and_the_addons() {
        let dir = game("silent");
        let session = dir.join("session");
        std::fs::write(
            session.join(super::super::play::BRIDGE_LOG),
            "+1.3s options bridge on 127.0.0.1:47990\n",
        )
        .unwrap();
        std::fs::write(
            session.join(NATIVE_LOG),
            "arm.json: career.looks\n  a.b asks for career.looks\n",
        )
        .unwrap();
        std::fs::write(
            session.join(super::super::play::SESSION_FILE),
            r#"{"addons":["a.b 1.0","c.d 2.0"],"applied":[{"name":"zzzz_swofty_P.pak","sha256":"2be09d3a85df1234"}]}"#,
        )
        .unwrap();
        assert!(core_not_started(&session, CORE_SILENT_AFTER - 1).is_none());
        let text = core_not_started(&session, CORE_SILENT_AFTER).unwrap();
        assert!(text.starts_with("Std core did not start"), "{text}");
        assert!(
            text.contains("2be09d3a85df") && text.contains("a.b 1.0, c.d 2.0"),
            "{text}"
        );
        std::fs::write(
            session.join(super::super::play::BRIDGE_LOG),
            "+1.3s options bridge on x\n+30.9s first GET answered\n",
        )
        .unwrap();
        assert!(core_not_started(&session, 600).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_young_session_or_one_with_a_core_log_is_not_named() {
        let dir = game("young");
        std::fs::write(win64_dir(&dir).join(LOADER), b"x").unwrap();
        std::fs::write(native_dir(&dir).join(CORE), b"x").unwrap();
        assert!(not_loaded(&dir, &dir.join("session"), NOT_LOADED_AFTER - 1).is_none());
        assert!(not_loaded(&dir, &dir.join("session"), 300).is_some());
        std::fs::write(dir.join("session").join(NATIVE_LOG), b"x").unwrap();
        assert!(not_loaded(&dir, &dir.join("session"), 300).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_flag_is_named_only_when_its_shim_kept_the_loader_out() {
        use crate::platform::run_as_admin::AdminLayer;
        let dir = game("layers");
        let session = dir.join("session");
        std::fs::write(win64_dir(&dir).join(LOADER), b"x").unwrap();
        std::fs::write(native_dir(&dir).join(CORE), b"x").unwrap();
        let on = |name: &str, layers: &str| AdminLayer {
            all_users: true,
            name: name.into(),
            exe: format!(r"D:\Games\{name}"),
            layers: layers.into(),
        };
        let exe = [on("F1Manager24.exe", "~ RUNASADMIN WIN8RTM HIGHDPIAWARE")];
        let plain = not_loaded_with(&dir, &session, 300, &exe, None, None).unwrap();
        assert!(!plain.contains("WIN8RTM"), "{plain}");
        let system = "version.dll: C:\\Windows\\System32\\version.dll (the system's)\n";
        std::fs::write(session.join(super::super::modules::FILE), system).unwrap();
        let unshimmed = not_loaded_with(&dir, &session, 5, &exe, None, None).unwrap();
        assert!(!unshimmed.contains("WIN8RTM"), "{unshimmed}");
        std::fs::write(
            session.join(super::super::modules::FILE),
            format!("{system}loaded before the system version.dll (2 modules): ntdll.dll, AcLayers.DLL\n"),
        )
        .unwrap();
        let carried = carriers_line(&[on("steam.exe", "~ WINXPSP3")], Some("HIGHDPIAWARE"));
        let named = not_loaded_with(&dir, &session, 5, &exe, carried, None).unwrap();
        assert!(named.contains("set on F1Manager24.exe (WIN8RTM)"), "{named}");
        assert!(named.contains("steam.exe (WINXPSP3, for all users)"), "{named}");
        assert!(
            !named.contains("HIGHDPIAWARE") && !named.contains("RUNASADMIN"),
            "{named}"
        );
        let harmless = [on("F1Manager24.exe", "~ HIGHDPIAWARE")];
        let carried = carriers_line(&[on("steam.exe", "~ HIGHDPIAWARE")], None);
        let unexplained = not_loaded_with(&dir, &session, 5, &harmless, carried, None).unwrap();
        assert!(
            unexplained.contains("loaded its own version.dll") && !unexplained.contains("HIGHDPIAWARE"),
            "{unexplained}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_missing_file_is_named_as_a_quarantine() {
        let dir = game("missing");
        std::fs::write(win64_dir(&dir).join(LOADER), b"x").unwrap();
        let text = not_loaded(&dir, &dir.join("session"), 300).unwrap();
        assert!(text.starts_with("SWOFTY native layer did not load"));
        assert!(text.contains("quarantine"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_stock_track_has_a_name_to_read_and_no_other_id_has() {
        assert_eq!(track_name(1).as_deref(), Some("Albert Park"));
        assert_eq!(track_name(19).as_deref(), Some("Circuit of the Americas"));
        assert_eq!(track_name(26).as_deref(), Some("Qatar"));
        for id in [-1, 0, 27, 29, 300] {
            assert_eq!(track_name(id), None, "{id}");
        }
    }

    #[test]
    fn the_listing_has_names_and_sizes() {
        let dir = game("list");
        std::fs::write(win64_dir(&dir).join(LOADER), b"abcd").unwrap();
        let text = win64_listing(&dir);
        assert!(text.contains("version.dll 4"));
        assert!(text.contains("(empty or missing)"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
