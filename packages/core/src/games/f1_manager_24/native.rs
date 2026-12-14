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
use crate::{Error, Result, io_err};

/// The capabilities of std-native 1.0, in the order the core lists them.
pub const CAPABILITIES: [&str; 10] = [
    "game",
    "career.live",
    "career.humans",
    "career.flow",
    "career.looks",
    "race.read",
    "race.control",
    "race.puppet",
    "track.slots",
    "track.ai_base",
];
/// The capability that adds names past the game's stock track ids, which the loader applies before the game starts.
pub const TRACK_SLOTS: &str = "track.slots";
/// The capability that has the game's AI tables, which stop at the stock ids, read a [`TrackSlot`]'s `base` track in
/// its place. Armed whenever [`TRACK_SLOTS`] adds a track, whether or not an addon asks for it.
pub const TRACK_AI_BASE: &str = "track.ai_base";
/// The first and last id [`TRACK_SLOTS`] can add: 27 is `ERaceTrack::COUNT` and 28 `ERaceTrack_MAX`, both already
/// names of the stock enum, and a save's header keeps the track id as a signed int8, so an id past 127 would read
/// back negative.
pub const TRACK_SLOT_IDS: std::ops::RangeInclusive<u8> = 29..=127;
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
/// The capabilities some methods of which need the session grant.
pub const SESSION_SCOPED: [&str; 4] = ["career.live", "career.humans", "race.control", "race.puppet"];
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
pub const GRANT_PICKUP: i64 = 600;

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
/// (Epic 1.10.0) or one the native loader doesn't know (Epic 1.11.0), which loads and hooks nothing. An exe that can't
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
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ExeHash {
    exe: PathBuf,
    size: u64,
    modified: u128,
    sha256: String,
}

/// The SHA-256 of `exe`, hashed again only when its size or time changed since the record in `cache_dir`.
pub fn exe_sha256(cache_dir: &Path, exe: &Path) -> Result<String> {
    let meta = std::fs::metadata(exe).map_err(io_err(exe))?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let record = cache_dir.join(EXE_HASH_FILE);
    if let Ok(saved) = crate::read_json::<ExeHash>(&record)
        && saved.exe == exe
        && saved.size == meta.len()
        && saved.modified == modified
    {
        return Ok(saved.sha256);
    }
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
    if arm_of(&asks, "").is_none() {
        return clear();
    }
    let Some(dist) = dist.filter(|d| holds_dist(d)) else {
        built.warnings.push(format!(
            "addons on ask for native capabilities, but Swofty Std native for F1 Manager 2024 is not installed with \
             this launcher ({BUNDLED} is missing; set {ENV} to its folder); they will answer unavailable"
        ));
        return clear();
    };
    let exe = exe(game_dir);
    let sha = match exe_sha256(build_dir, &exe) {
        Ok(sha) => sha,
        Err(e) => {
            built.warnings.push(format!(
                "native capabilities are off: could not hash the game's exe: {e}"
            ));
            return clear();
        }
    };
    let Some(mut arm) = arm_of(&asks, &sha) else {
        return clear();
    };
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
    match known(&sha) {
        None => {
            built.warnings.push(format!(
                "the game's exe ({}) is not a build Swofty Std native knows ({}); native is not placed in this \
                 copy, and custom tracks need the Steam copy",
                &sha[..12],
                super::build_support::builds()
                    .iter()
                    .map(super::build_support::KnownBuild::label)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            return clear();
        }
        Some(build) => {
            let lacking: Vec<&str> = arm
                .capabilities
                .iter()
                .map(String::as_str)
                .filter(|c| !build.has(c))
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
    Ok(())
}

/// Whether a name of the apply journal is one of the native files.
pub fn is_native(name: &str) -> bool {
    name.starts_with(WIN64)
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
