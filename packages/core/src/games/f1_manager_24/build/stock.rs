//! The player's own copy of the game's files, read from its paks and containers at build time: the index entry of
//! the stock file the core's loader replaces and the packages a build changes. Nothing read here is shipped with
//! the launcher.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use swofty_formats::unreal::AesKey;
use swofty_formats::unreal::iostore::{self, Container, StoreEntry};
use swofty_formats::unreal::pak::PakReader;

use crate::platform::steam::vdf;
use crate::{Error, Result, formats_at};

/// The key of the game's base paks and containers (zero key GUID), AES-256 in file byte order. Public: the same
/// key opens F1 Manager 2022, 2023 and 2024.
pub const AES_KEY_HEX: &str = "43A5CEC244E89A3E109E14EDE787569E79C9CDECBB09857C6FEF080F14898EF9";

/// The game's pak folder below its install folder.
pub const PAKS_DIR: &str = "F1Manager24/Content/Paks";
/// Where mod paks go below the pak folder; mounted after the base ones.
pub const MODS_DIR: &str = "~mods";

pub fn aes_key() -> [u8; 32] {
    let mut key = [0; 32];
    for (i, b) in key.iter_mut().enumerate() {
        *b = u8::from_str_radix(&AES_KEY_HEX[2 * i..2 * i + 2], 16).expect("the key is hex");
    }
    key
}

pub fn key() -> AesKey {
    AesKey::new(aes_key())
}

/// The Steam build of the copy in `game_dir`, from the `appmanifest` of the Steam library it is installed in.
pub fn game_build(game_dir: &Path) -> Option<String> {
    let app = swofty_addon::game::F1_MANAGER_24.steam_app_id()?;
    let library = game_dir.parent()?.parent()?;
    let text = std::fs::read_to_string(library.join(format!("appmanifest_{app}.acf"))).ok()?;
    text.lines().find_map(|l| {
        let mut parts = l.split('"').filter(|p| !p.trim().is_empty());
        match (parts.next(), parts.next()) {
            (Some(k), Some(v)) if k.eq_ignore_ascii_case("buildid") => Some(v.to_owned()),
            _ => None,
        }
    })
}

/// The culture the copy in `game_dir` shows its text in: the game language picked for it in Steam, or else the one
/// set in its own `GameUserSettings.ini`.
pub fn game_culture(game_dir: &Path) -> Option<String> {
    steam_culture(game_dir)
        .map(str::to_owned)
        .or_else(|| config_culture(&super::super::saved_dir(game_dir)?))
}

/// The game language picked for the copy in `game_dir` in Steam (its `appmanifest`'s `UserConfig.language`) as one
/// of the game's culture codes. `None` when Steam doesn't say or the game has no text in that language.
pub fn steam_culture(game_dir: &Path) -> Option<&'static str> {
    let app = swofty_addon::game::F1_MANAGER_24.steam_app_id()?;
    let library = game_dir.parent()?.parent()?;
    let text = std::fs::read_to_string(library.join(format!("appmanifest_{app}.acf"))).ok()?;
    let manifest = vdf::parse(&text)?;
    let language = ["UserConfig", "MountedConfig"]
        .iter()
        .find_map(|section| manifest.path(&["AppState", section, "language"])?.str())?;
    culture_of(language)
}

/// The culture set in the `GameUserSettings.ini` of the game's `Saved` folder `saved`: `[Internationalization]`
/// `Culture`, or else its `Language`.
pub fn config_culture(saved: &Path) -> Option<String> {
    let text = std::fs::read_to_string(saved.join("Config/Windows/GameUserSettings.ini")).ok()?;
    let mut section = "";
    let (mut culture, mut language) = (None, None);
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name;
        } else if section.eq_ignore_ascii_case("Internationalization")
            && let Some((key, value)) = line.split_once('=')
        {
            let value = Some(value.trim().to_owned()).filter(|v| !v.is_empty());
            match key.trim() {
                k if k.eq_ignore_ascii_case("Culture") => culture = value,
                k if k.eq_ignore_ascii_case("Language") => language = value,
                _ => {}
            }
        }
    }
    culture.or(language)
}

/// The game's culture code for a Steam language name.
pub fn culture_of(steam_language: &str) -> Option<&'static str> {
    Some(match steam_language.to_ascii_lowercase().as_str() {
        "english" => "en",
        "german" => "de",
        "spanish" => "es",
        "latam" => "es-MX",
        "french" => "fr",
        "italian" => "it",
        "japanese" => "ja",
        "dutch" => "nl",
        "polish" => "pl",
        "portuguese" | "brazilian" => "pt",
        "russian" => "ru",
        "turkish" => "tr",
        "schinese" => "zh-Hans",
        "tchinese" => "zh-Hant",
        _ => return None,
    })
}

pub fn paks_dir(game_dir: &Path) -> PathBuf {
    PAKS_DIR
        .split('/')
        .fold(game_dir.to_path_buf(), |p, part| p.join(part))
}

/// The game's own files a build reads. Paths are below the mount root, such as
/// `F1Manager24/Content/Database/Volta.uasset`.
pub trait Stock {
    /// The size of the stock file at `rel`, from the pak index alone.
    fn size(&self, rel: &str) -> Result<u64>;
    /// The stock file at `rel` in the base paks.
    fn file(&self, rel: &str) -> Result<Vec<u8>>;
    /// The stock package at `rel`.
    fn package(&self, rel: &str) -> Result<Vec<u8>>;
    /// The stock package's store entry: the export counts and imported packages the loader reads from its
    /// container's header. A package that replaces it, or a copy of it under another name, keeps that entry.
    fn store_entry(&self, rel: &str) -> Result<StoreEntry>;
    /// Notes for the build's warnings about what sits beside the game's own files, such as other mods' containers.
    fn notes(&self) -> Vec<String> {
        Vec::new()
    }
}

/// The base paks and containers of the copy in `game_dir`, never the mod folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paks {
    pub dir: PathBuf,
}

impl Paks {
    pub fn new(game_dir: &Path) -> Self {
        Self {
            dir: paks_dir(game_dir),
        }
    }

    fn listed(&self, ext: &str) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)))
            .collect();
        found.sort();
        found
    }

    /// The game's own containers, by name: its `global.*` and `pakchunk*-Windows.*` `.pak` and `.utoc` files right
    /// in the pak folder. Other mods' containers in the same folder are never read as stock.
    pub fn containers(&self, ext: &str) -> Vec<PathBuf> {
        let mut found = self.listed(ext);
        found.retain(|p| {
            p.file_name()
                .is_some_and(|n| super::super::applied::stock_pak(&n.to_string_lossy()))
        });
        found
    }

    /// The `.pak` and `.utoc` files in the pak folder that aren't the game's own.
    pub fn foreign(&self) -> Vec<PathBuf> {
        let stock = self
            .containers("pak")
            .into_iter()
            .chain(self.containers("utoc"))
            .collect::<Vec<_>>();
        let mut found: Vec<PathBuf> = self
            .listed("pak")
            .into_iter()
            .chain(self.listed("utoc"))
            .collect();
        found.retain(|p| !stock.contains(p));
        found
    }

    /// What tells one copy of the base files from another: each base container's name, size and change time.
    pub fn stamp(&self) -> String {
        let mut out = String::new();
        for p in self.containers("pak").into_iter().chain(self.containers("utoc")) {
            let meta = std::fs::metadata(&p).ok();
            let size = meta.as_ref().map_or(0, |m| m.len());
            let modified = meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            out.push_str(&format!("{name}:{size}:{modified};"));
        }
        out
    }
}

/// The refusal of a game container that doesn't read, naming the file: the game's own containers are never
/// skipped, so a broken or modified one fails the build.
fn refused(path: &Path) -> impl FnOnce(swofty_formats::Error) -> Error + '_ {
    move |e| match formats_at(path)(e) {
        Error::Formats(e @ swofty_formats::Error::IoAt { .. }) => Error::Formats(e),
        Error::Formats(e) => Error::Formats(swofty_formats::Error::Format(format!(
            "the game's own container {} is broken or has been changed: {e}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ))),
        e => e,
    }
}

impl Paks {
    /// The base container holding the package at `rel`. The global container holds no packages.
    fn container_of(&self, rel: &str) -> Result<Container> {
        let key = key();
        for utoc in self.containers("utoc") {
            let global = utoc.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("global"));
            if global {
                continue;
            }
            let c = Container::open(&utoc, Some(&key)).map_err(refused(&utoc))?;
            if c.file(rel).is_some() {
                return Ok(c);
            }
        }
        Err(Error::Other(format!(
            "{rel} is in none of the game's containers in {}",
            self.dir.display()
        )))
    }
}

impl Paks {
    fn pak_of(&self, rel: &str) -> Result<PakReader> {
        let key = key();
        for pak in self.containers("pak") {
            let reader = PakReader::open(&pak, Some(&key)).map_err(refused(&pak))?;
            if reader.entry(rel).is_some() {
                return Ok(reader);
            }
        }
        Err(Error::Other(format!(
            "{rel} is in none of the game's paks in {}",
            self.dir.display()
        )))
    }
}

impl Stock for Paks {
    fn notes(&self) -> Vec<String> {
        let foreign = self.foreign();
        if foreign.is_empty() {
            return Vec::new();
        }
        let names = |paths: &[PathBuf]| {
            paths
                .iter()
                .filter_map(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut notes = vec![format!(
            "{} other container(s) in {} are not the game's and are left alone: {}",
            foreign.len(),
            self.dir.display(),
            names(&foreign)
        )];
        let key = key();
        let stock: Vec<Container> = self
            .containers("utoc")
            .iter()
            .filter_map(|u| Container::open(u, Some(&key)).ok())
            .collect();
        for utoc in foreign
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("utoc")))
        {
            let Ok(c) = Container::open(utoc, Some(&key)) else {
                continue;
            };
            let over = c
                .files()
                .iter()
                .filter(|f| stock.iter().any(|s| s.file(&f.path).is_some()))
                .count();
            if over > 0 {
                notes.push(format!(
                    "{} replaces {over} of the game's packages; builds read the game's own",
                    utoc.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
        }
        notes
    }

    fn size(&self, rel: &str) -> Result<u64> {
        let reader = self.pak_of(rel)?;
        Ok(reader.entry(rel).map_or(0, |e| e.uncompressed_size))
    }

    fn file(&self, rel: &str) -> Result<Vec<u8>> {
        Ok(self.pak_of(rel)?.read(rel)?)
    }

    fn package(&self, rel: &str) -> Result<Vec<u8>> {
        Ok(self.container_of(rel)?.read(rel)?)
    }

    fn store_entry(&self, rel: &str) -> Result<StoreEntry> {
        let name = iostore::package_name(rel)
            .ok_or_else(|| Error::Other(format!("{rel} is not a cooked package path")))?;
        self.container_of(rel)?
            .store_entry(iostore::package_id(&name))?
            .ok_or_else(|| {
                Error::Other(format!(
                    "the game's container header has no store entry for {name}"
                ))
            })
    }
}

/// The packages the `pak` addons on mount over the game's own: what a build changes starts from the version that
/// would win the mount order without the build, so an addon that edits a package the build also writes (a track's
/// entries in `RaceSim/RaceTrackDataAsset` over a mod's race-sim values) is merged with, not undone by it. A
/// container that doesn't open is left out; the files and sizes are always the base paks'.
pub struct Layered<'a> {
    base: &'a dyn Stock,
    mods: Vec<Container>,
    ignored: Vec<u64>,
    used: Mutex<Vec<String>>,
}

impl<'a> Layered<'a> {
    /// `base` with the containers `utocs` over it, the later ones over the earlier.
    pub fn new(base: &'a dyn Stock, utocs: &[PathBuf]) -> Self {
        let key = key();
        Self {
            base,
            mods: utocs
                .iter()
                .filter_map(|u| Container::open(u, Some(&key)).ok())
                .collect(),
            ignored: Vec::new(),
            used: Mutex::default(),
        }
    }

    /// The same without the packages `drop` names (cooked file paths): the addons' containers never answer for
    /// them, since Play leaves them out of those containers (a track pack's whole-asset copies of the shared track
    /// data).
    pub fn without(mut self, drop: &[String]) -> Self {
        self.ignored = drop
            .iter()
            .filter_map(|p| iostore::package_name(p))
            .map(|n| iostore::package_id(&n))
            .collect();
        self
    }

    fn holding(&self, rel: &str) -> Option<&Container> {
        if iostore::package_name(rel).is_some_and(|n| self.ignored.contains(&iostore::package_id(&n))) {
            return None;
        }
        self.mods.iter().rev().find(|c| c.file(rel).is_some())
    }

    /// The packages a build took from an addon's container instead of the game's, each once.
    pub fn used(&self) -> Vec<String> {
        self.used.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Stock for Layered<'_> {
    fn notes(&self) -> Vec<String> {
        self.base.notes()
    }

    fn size(&self, rel: &str) -> Result<u64> {
        self.base.size(rel)
    }

    fn file(&self, rel: &str) -> Result<Vec<u8>> {
        self.base.file(rel)
    }

    fn package(&self, rel: &str) -> Result<Vec<u8>> {
        let Some(c) = self.holding(rel) else {
            return self.base.package(rel);
        };
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        if !used.iter().any(|u| u == rel) {
            used.push(rel.to_owned());
        }
        Ok(c.read(rel)?)
    }

    fn store_entry(&self, rel: &str) -> Result<StoreEntry> {
        let own = self.holding(rel).and_then(|c| {
            let name = iostore::package_name(rel)?;
            c.store_entry(iostore::package_id(&name)).ok().flatten()
        });
        match own {
            Some(entry) => Ok(entry),
            None => self.base.store_entry(rel),
        }
    }
}
