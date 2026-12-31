//! A game's own addon store: `<data>/games/<id>/addons/<id>/`, the ones on in `enabled.json`, each addon's own data
//! folder, and installs from a file, a folder or the Addon Browser. Each game reads its addons' `swofty.json` its own
//! way, through [`Shelved`].

pub mod folders;
pub mod profiles;

use std::marker::PhantomData;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use swofty_addon::game::{GameId, GameInfo};

use crate::catalog::requires::Event;
use crate::catalog::{self, Addon, Stage, Version};
use crate::diagnostics::long_work;
use crate::games::{Addons, Conflict, CoreOption, Installed, Listing, Unreadable};
use crate::manifest::AddonManifest;
use crate::store::replaced;
use crate::store::swap::SwapLock;
use crate::{Error, Result, io_err};

const WAITING_STEP: &str = "waiting to replace the installed copy";
const REPLACING_STEP: &str = "replacing the installed copy";
pub const GAMES_DIR: &str = "games";
pub const ADDONS_DIR: &str = "addons";
pub const ENABLED_FILE: &str = "enabled.json";
pub const ADDON_DATA_DIR: &str = "addon-data";
pub const SESSIONS_DIR: &str = "sessions";
pub const CATALOG_FILE: &str = "catalog.json";
pub const DOWNLOADS_DIR: &str = "downloads";
/// The player's picks for conflicts between addons, by [`Conflict::key`].
pub const PICKS_FILE: &str = "picks.json";
/// An addon's option values the player set, in its data folder.
pub const OPTIONS_FILE: &str = "options.json";

/// One write of addons' option values at a time in this process: the Library, a profile switch and a game's in-game
/// options bridge all write the same files.
static OPTIONS_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn options_lock() -> std::sync::MutexGuard<'static, ()> {
    OPTIONS_WRITE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Held while the list of addons on is read, changed and written, so installs that finish together each keep theirs.
static ENABLED_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn enabled_lock() -> std::sync::MutexGuard<'static, ()> {
    ENABLED_WRITE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// An addon's `swofty.json` as its game reads it.
pub trait Shelved: Sized + Clone + PartialEq + std::fmt::Debug {
    /// The game the addons are for; the store is `<data>/games/<its id>/`.
    const GAME: &'static GameInfo;
    /// The running game loads the addons from their folders in the store, rather than from copies Play placed, so
    /// an installed addon is only replaced while the game is closed ([`Addons::loads_in_place`]).
    const LOADS_IN_PLACE: bool = false;

    /// The home launcher addons run against, for a game that has them.
    fn home(_root: &Path) -> Option<std::sync::Arc<dyn crate::addons::home::Home>> {
        None
    }
    /// Stops the program the addon `id` runs beside the launcher.
    fn stop_program(_id: &str) {}
    /// It stays off when it is installed, until the player turns it on.
    fn starts_off(&self) -> bool {
        false
    }

    /// Reads and checks the `swofty.json` in `dir`.
    fn load(dir: &Path) -> Result<Self>;
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn version(&self) -> &semver::Version;
    /// The addon's icon file inside its folder.
    fn icon(&self) -> Option<&str>;
    /// The files the manifest names that `dir` lacks.
    fn missing(&self, dir: &Path) -> Vec<&str>;
    /// The addon as the catalog, the Addon Browser and the requirement checks read an addon.
    fn listing(&self) -> AddonManifest;
    /// It adds content custom levels use, so a level can list it.
    fn level_content(&self) -> bool {
        false
    }
    /// Why the addon in `dir` isn't ready to play, though it is whole: the Library shows it as not ready.
    fn not_ready(&self, _dir: &Path) -> Vec<crate::games::NotReady> {
        Vec::new()
    }

    /// Whether `path` is one loose file of a mod the game takes without a `swofty.json`, such as a pak file.
    fn is_loose(_path: &Path) -> bool {
        false
    }

    /// The addon folders [`Shelved::adopt`] made in `scratch` for what `sources` hold, a mod that has no
    /// `swofty.json`: each is a folder [`Shelved::load`] reads. `label` names the folder or archive the sources
    /// came from; loose files have none. Empty when they hold nothing the game takes; an error says why the
    /// game can't take what they hold.
    fn adopt(_sources: &[PathBuf], _label: Option<&str>, _scratch: &Path) -> Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }

    /// What an archive lacks when it holds no addon and nothing [`Shelved::adopt`] takes: `<archive> has no ...`.
    fn wanted() -> String {
        format!("has no {}", crate::manifest::MANIFEST_FILE)
    }

    /// [`Shelved::adopt`] with the game's folder in the data folder, `store`, for a game whose imports need what is
    /// installed there (the ids of tracks, say).
    fn adopt_in(
        _store: &Path,
        sources: &[PathBuf],
        label: Option<&str>,
        scratch: &Path,
    ) -> Result<Vec<PathBuf>> {
        Self::adopt(sources, label, scratch)
    }

    /// What importing the addon in `dir` left the player to know: files it left out and what to look out for.
    fn notes(_dir: &Path) -> Vec<String> {
        Vec::new()
    }

    /// Held while an addon's folder is replaced or removed, for a game whose builds read the addon folders for
    /// minutes: Windows refuses to rename a folder while a file in it is open, so the change waits for the build
    /// instead of failing against it.
    fn changing_addons() -> Option<Box<dyn std::any::Any>> {
        None
    }

    /// The conflicts between the addons that the last build of the game's folder in the data folder, `dir`, found.
    fn conflicts(_dir: &Path) -> Vec<Conflict> {
        Vec::new()
    }

    /// The native capabilities it asks for, which its addon page shows like a permission.
    fn native(&self) -> Vec<String> {
        Vec::new()
    }

    /// The options of the game's own core with their values in the data folder `root` ([`Addons::core_options`]).
    fn core_options(_root: &Path) -> Vec<CoreOption> {
        Vec::new()
    }

    /// Why Play would refuse the next build in the data folder `root` ([`Addons::core_problems`]).
    fn core_problems(_root: &Path) -> Vec<String> {
        Vec::new()
    }

    /// The career types of the game's saves and addons in the data folder `root` ([`Addons::careers`]).
    fn careers(_root: &Path, _game_dir: Option<&Path>) -> super::Careers {
        super::Careers::default()
    }

    /// Sets one of the core's options in the data folder `root` ([`Addons::set_core_option`]).
    fn set_core_option(_root: &Path, id: &str, _value: serde_json::Value) -> Result<()> {
        Err(Error::Other(format!("this game's core has no option {id}")))
    }

    /// The options of the addon `id` with their values in the data folder `root` ([`Addons::addon_options`]).
    fn addon_options(_root: &Path, _id: &str) -> Vec<CoreOption> {
        Vec::new()
    }

    /// Sets the option `key` of the addon `id` in the data folder `root` ([`Addons::set_addon_option`]).
    fn set_addon_option(_root: &Path, id: &str, key: &str, _value: serde_json::Value) -> Result<()> {
        Err(Error::Other(format!("{id} has no option {key}")))
    }
}

/// A path inside the addon folder: relative, and never above it.
pub fn inside(rel: &str) -> bool {
    let path = Path::new(rel);
    !rel.is_empty()
        && !rel.contains('\\')
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// [`inside`] for a path to one of an addon's files, with `/` or `\` between folders and no drive or stream name.
pub fn pack_path(rel: &str) -> Option<String> {
    let rel = rel.replace('\\', "/");
    (!rel.contains(':') && inside(&rel)).then_some(rel)
}

/// An id the addon's folder can be named after.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('.')
        && !id.ends_with('.')
        && !windows_device(id)
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Whether Windows takes a folder named `name` for a device (`con`, `nul`, `com1`, ... with any extension), so an
/// addon folder of that name can't be made there.
fn windows_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_lowercase();
    matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].iter().any(|p| {
            stem.strip_prefix(p)
                .is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()))
        })
}

/// `20261129-001502` for the UTC time `secs`: the name of a session folder.
pub fn stamp(secs: i64) -> String {
    let iso = crate::catalog::iso(secs);
    iso.chars()
        .filter(|c| c.is_ascii_digit() || *c == 'T')
        .collect::<String>()
        .replace('T', "-")
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Enabled {
    #[serde(default)]
    enabled: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Picks {
    #[serde(default)]
    picks: std::collections::BTreeMap<String, String>,
}

/// One installed addon with its manifest, as the session and the launcher read it.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored<M> {
    pub manifest: M,
    pub dir: PathBuf,
    pub enabled: bool,
}

/// The folder of the game `M` is for in the data folder.
pub struct Store<M> {
    pub dir: PathBuf,
    manifest: PhantomData<fn() -> M>,
}

impl<M> Clone for Store<M> {
    fn clone(&self) -> Self {
        Self {
            dir: self.dir.clone(),
            manifest: PhantomData,
        }
    }
}

impl<M> PartialEq for Store<M> {
    fn eq(&self, other: &Self) -> bool {
        self.dir == other.dir
    }
}

impl<M> Eq for Store<M> {}

impl<M> std::fmt::Debug for Store<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("dir", &self.dir).finish()
    }
}

impl<M: Shelved> Store<M> {
    /// The store of the data folder `root`.
    pub fn new(root: &Path) -> Self {
        Self::at(root.join(GAMES_DIR).join(M::GAME.id))
    }
}

impl<M> Store<M> {
    /// The store whose game folder is `dir`.
    pub fn at(dir: PathBuf) -> Self {
        Self {
            dir,
            manifest: PhantomData,
        }
    }

    pub fn addons_dir(&self) -> PathBuf {
        self.dir.join(ADDONS_DIR)
    }

    pub fn addon_data_dir(&self, id: &str) -> PathBuf {
        self.dir.join(ADDON_DATA_DIR).join(id)
    }

    pub fn sessions_dir(&self) -> PathBuf {
        self.dir.join(SESSIONS_DIR)
    }

    pub fn catalog_path(&self) -> PathBuf {
        self.dir.join(CATALOG_FILE)
    }

    pub fn downloads_dir(&self) -> PathBuf {
        self.dir.join(DOWNLOADS_DIR)
    }

    /// The next unused session folder for the UTC time `secs`, as an absolute path.
    pub fn next_session_dir(&self, secs: i64) -> PathBuf {
        let sessions = self.sessions_dir();
        let base = stamp(secs);
        let dir = (1..)
            .map(|n| match n {
                1 => sessions.join(&base),
                n => sessions.join(format!("{base}-{n}")),
            })
            .find(|d| !d.exists())
            .expect("an unused session folder");
        std::path::absolute(&dir).unwrap_or(dir)
    }

    fn enabled_path(&self) -> PathBuf {
        self.dir.join(ENABLED_FILE)
    }

    /// The ids on, in the order the core loads them.
    pub fn enabled(&self) -> Vec<String> {
        crate::read_json::<Enabled>(&self.enabled_path())
            .map(|e| e.enabled)
            .unwrap_or_default()
    }

    pub fn picks_path(&self) -> PathBuf {
        self.dir.join(PICKS_FILE)
    }

    /// The player's picks: for each conflict's [`Conflict::key`], the id of the addon that gets the target.
    pub fn picks(&self) -> std::collections::BTreeMap<String, String> {
        crate::read_json::<Picks>(&self.picks_path())
            .map(|p| p.picks)
            .unwrap_or_default()
    }

    /// Gives the conflict kept under `key` to the installed addon `addon`, or, with `None`, forgets the pick.
    pub fn set_pick(&self, key: &str, addon: Option<&str>) -> Result<()> {
        let mut picks = self.picks();
        match addon {
            Some(id) => {
                if !self
                    .addons_dir()
                    .join(id)
                    .join(crate::manifest::MANIFEST_FILE)
                    .is_file()
                {
                    return Err(Error::Other(format!("no addon named {id} is installed")));
                }
                picks.insert(key.to_owned(), id.to_owned());
            }
            None => {
                picks.remove(key);
            }
        }
        std::fs::create_dir_all(&self.dir).map_err(io_err(&self.dir))?;
        crate::write_json(&self.picks_path(), &Picks { picks })
    }

    fn save_enabled(&self, ids: Vec<String>) -> Result<()> {
        std::fs::create_dir_all(&self.dir).map_err(io_err(&self.dir))?;
        crate::write_json_shared(&self.enabled_path(), &Enabled { enabled: ids })
    }

    pub fn set_enabled(&self, id: &str, on: bool) -> Result<()> {
        let _held = enabled_lock();
        let mut ids = self.enabled();
        if on && self.vanilla_active() {
            return Err(Error::Other(format!(
                "the {} profile plays without addons; switch to another profile to turn {id} on",
                crate::profile::VANILLA
            )));
        }
        if on {
            if !self
                .addons_dir()
                .join(id)
                .join(crate::manifest::MANIFEST_FILE)
                .is_file()
            {
                return Err(Error::Other(format!("no addon named {id} is installed")));
            }
            if !ids.iter().any(|i| i == id) {
                ids.push(id.to_owned());
            }
        } else {
            ids.retain(|i| i != id);
        }
        self.save_enabled(ids)
    }

    /// An installed addon whose id is `id` in another case.
    fn case_twin(&self, id: &str) -> Option<String> {
        std::fs::read_dir(self.addons_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .find(|name| name != id && name.eq_ignore_ascii_case(id))
    }

    fn scratch(&self) -> Result<Scratch> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let downloads = self.downloads_dir();
        let name = format!("{}{}-{n}", folders::UNPACK, std::process::id());
        let lock = folders::lock(&downloads, &name).flatten();
        let dir = downloads.join(&name);
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
        Ok(Scratch(dir, lock))
    }

    fn unpack(&self, archive: &Path) -> Result<Scratch> {
        let scratch = self.scratch()?;
        crate::addons::import::unpack(archive, &scratch.0)?;
        Ok(scratch)
    }
}

impl<M: Shelved> Store<M> {
    /// Every installed addon, by name, and the folders that can't be read.
    pub fn read(&self) -> (Vec<Stored<M>>, Vec<Unreadable>) {
        let enabled = self.enabled();
        let mut addons = Vec::new();
        let mut unreadable = Vec::new();
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(self.addons_dir())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && !hidden(p))
            .collect();
        dirs.sort();
        for dir in dirs {
            let id = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
            match M::load(&dir) {
                Ok(m) if m.id() != id => unreadable.push(Unreadable {
                    id,
                    reason: format!("its swofty.json names {}", m.id()),
                }),
                Ok(m) => addons.push(Stored {
                    enabled: enabled.iter().any(|e| e == m.id()),
                    manifest: m,
                    dir,
                }),
                Err(e) => unreadable.push(Unreadable {
                    id,
                    reason: e.to_string(),
                }),
            }
        }
        addons.sort_by_key(|a| (a.manifest.name().to_lowercase(), a.manifest.id().to_owned()));
        (addons, unreadable)
    }

    /// The addons on that are installed and whole, in load order.
    pub fn on(&self) -> Vec<Stored<M>> {
        let (addons, _) = self.read();
        self.enabled()
            .iter()
            .filter_map(|id| addons.iter().find(|a| a.manifest.id() == id))
            .filter(|a| a.manifest.missing(&a.dir).is_empty())
            .cloned()
            .collect()
    }

    /// Stops the program of each addon that `change` turns off.
    fn stopping_what_goes_off(&self, change: impl FnOnce() -> Result<()>) -> Result<()> {
        let before = self.enabled();
        change()?;
        let after = self.enabled();
        for id in before.iter().filter(|id| !after.contains(id)) {
            M::stop_program(id);
        }
        Ok(())
    }

    /// The data folder the store is in, or the store's own folder when it is in none.
    pub(crate) fn data(&self) -> &Path {
        self.dir
            .parent()
            .filter(|games| games.ends_with(GAMES_DIR))
            .and_then(Path::parent)
            .unwrap_or(&self.dir)
    }

    fn feed(&self) -> catalog::Feed {
        catalog::Feed::game(M::GAME.id, self.catalog_path())
    }

    /// Deletes the addon, or keeps it for a while when the Addon Browser doesn't have the same one ([`replaced`]), and
    /// takes it off in every profile; its data folder is kept.
    pub fn uninstall(&self, id: &str) -> Result<()> {
        if !valid_id(id) {
            return Err(Error::Other(format!("{id:?} is not an addon id")));
        }
        let dir = self.addons_dir().join(id);
        if !dir.is_dir() {
            return Err(Error::Other(format!("no addon named {id} is installed")));
        }
        let data = self.data();
        let listed = replaced::listed_again(data, M::GAME.id, id, &dir, &self.feed());
        let _quiet = M::changing_addons();
        M::stop_program(id);
        if listed {
            folders::remove(&dir)?;
        } else {
            let (name, version) = M::load(&dir).map_or_else(
                |_| (id.to_owned(), "unread".to_owned()),
                |m| (m.name().to_owned(), m.version().to_string()),
            );
            let gone = replaced::Removal {
                id,
                name: &name,
                version: &version,
                now: catalog::now_secs(),
            };
            replaced::remove_keeping(data, M::GAME.id, &gone, |kept| {
                folders::remove_keeping(&dir, kept)
            })?;
        }
        let _held = enabled_lock();
        let mut ids = self.enabled();
        ids.retain(|i| i != id);
        self.save_enabled(ids)?;
        self.forget_in_profiles(id)
    }

    pub fn listing(&self) -> Listing {
        let (addons, unreadable) = self.read();
        Listing {
            addons: addons.iter().map(installed).collect(),
            unreadable,
            conflicts: M::conflicts(&self.dir),
        }
    }

    /// Every addon the folder, zip or rar at `src` holds, installed and on, or off while the vanilla profile is
    /// active. A folder, archive or file with no `swofty.json` is made into an addon when the game takes what it
    /// holds ([`Shelved::adopt`]).
    pub fn install(&self, src: &Path) -> Vec<Result<Stored<M>>> {
        self.install_many(std::slice::from_ref(&src.to_path_buf()))
    }

    /// [`Store::install`] for every path of a drop: loose files that belong together are one addon.
    pub fn install_many(&self, srcs: &[PathBuf]) -> Vec<Result<Stored<M>>> {
        let (loose, rest): (Vec<&PathBuf>, Vec<&PathBuf>) =
            srcs.iter().partition(|p| p.is_file() && M::is_loose(p));
        let mut out: Vec<Result<Stored<M>>> = rest.into_iter().flat_map(|p| self.install_one(p)).collect();
        if !loose.is_empty() {
            let loose: Vec<PathBuf> = loose.into_iter().cloned().collect();
            out.extend(self.install_adopted(&loose, None));
        }
        out
    }

    fn install_one(&self, src: &Path) -> Vec<Result<Stored<M>>> {
        if !src.exists() {
            return vec![Err(Error::Other(format!("{} is not there", src.display())))];
        }
        let label = src.file_stem().map(|n| n.to_string_lossy().into_owned());
        if src.is_dir() {
            if let Some(root) = crate::addons::import::addon_root(src) {
                return vec![self.install_folder(&root, None)];
            }
            return match self.install_adopted(std::slice::from_ref(&src.to_path_buf()), label.as_deref()) {
                found if found.is_empty() => vec![self.install_folder(src, None)],
                found => found,
            };
        }
        let scratch = match self.unpack(src) {
            Ok(s) => s,
            Err(e) => return vec![Err(e)],
        };
        let found = crate::addons::import::found_addons(&scratch.0);
        if found.is_empty() {
            let adopted = self.install_adopted(std::slice::from_ref(&scratch.0), label.as_deref());
            if !adopted.is_empty() {
                return adopted;
            }
            return vec![Err(Error::Other(format!("{} {}", src.display(), M::wanted())))];
        }
        found.iter().map(|dir| self.install_folder(dir, None)).collect()
    }

    fn install_adopted(&self, sources: &[PathBuf], label: Option<&str>) -> Vec<Result<Stored<M>>> {
        let scratch = match self.scratch() {
            Ok(s) => s,
            Err(e) => return vec![Err(e)],
        };
        match M::adopt_in(&self.dir, sources, label, &scratch.0) {
            Ok(folders) => folders.iter().map(|dir| self.install_folder(dir, None)).collect(),
            Err(e) => vec![Err(e)],
        }
    }

    /// Installs the addon folder `src`; `listed` is the id and version the catalog says it holds.
    pub fn install_folder(&self, src: &Path, listed: Option<(&str, &semver::Version)>) -> Result<Stored<M>> {
        self.install_folder_stepping(src, listed, None, &|_| {})
            .map(|(a, _)| a)
    }

    /// [`Store::install_folder`], naming each part to `step` as it starts it. With `keep`, the copy it replaces is
    /// kept ([`replaced`]), and where it is comes with the addon.
    fn install_folder_stepping(
        &self,
        src: &Path,
        listed: Option<(&str, &semver::Version)>,
        keep: Option<Keep>,
        step: &dyn Fn(&str),
    ) -> Result<(Stored<M>, Option<PathBuf>)> {
        let m = M::load(src)?;
        if let Some((id, version)) = listed
            && (m.id() != id || m.version() != version)
        {
            return Err(Error::Other(format!(
                "the registry lists {id} {version}, the download holds {} {}",
                m.id(),
                m.version()
            )));
        }
        let missing = m.missing(src);
        if !missing.is_empty() {
            return Err(Error::Other(format!(
                "{} lists {} but the addon doesn't have it",
                m.name(),
                missing.join(", ")
            )));
        }
        let addons = self.addons_dir();
        std::fs::create_dir_all(&addons).map_err(io_err(&addons))?;
        let dest = addons.join(m.id());
        let staged = format!("{}{}", folders::STAGING, m.id());
        let staging = addons.join(&staged);
        let _staging = match folders::lock(&addons, &staged) {
            Some(None) => {
                return Err(Error::Other(format!(
                    "Couldn't install {}: another Swofty Launcher is installing it right now",
                    m.id()
                )));
            }
            held => held,
        };
        std::fs::remove_dir_all(&staging).ok();
        step("copying");
        copy_dir(src, &staging).inspect_err(|_| {
            std::fs::remove_dir_all(&staging).ok();
        })?;
        if let Some(other) = self.case_twin(m.id()) {
            std::fs::remove_dir_all(&staging).ok();
            return Err(Error::Other(format!(
                "{} can't be installed beside {other}: their ids differ only in case, which Windows can't keep apart",
                m.id()
            )));
        }
        step(WAITING_STEP);
        let quiet = M::changing_addons();
        step(REPLACING_STEP);
        M::stop_program(m.id());
        let update = listed.is_some() && dest.exists();
        let before = M::load(&dest).ok();
        let version = before
            .as_ref()
            .map_or_else(|| "unread".to_owned(), |m| m.version().to_string());
        let asks_again = m.starts_off() && before.is_some_and(|b| !b.starts_off());
        let to = replaced::Swap {
            id: m.id(),
            version: &version,
            staging: &staging,
            dest: &dest,
            now: catalog::now_secs(),
        };
        let swap = |kept: Option<&Path>, may_copy| match kept {
            Some(kept) => folders::swap_in_keeping(&staging, &dest, kept, may_copy),
            None => folders::swap_in(&staging, &dest),
        };
        let swapped = match keep {
            Some(Keep { data, may_copy }) => {
                replaced::put_for_room(data, M::GAME.id, &to, |kept| swap(kept, may_copy))
            }
            None if listed.is_none() => {
                replaced::put_by_hand(self.data(), M::GAME.id, m.name(), &self.feed(), &to, |kept| {
                    swap(kept, true)
                })
                .map(|()| None)
            }
            None => swap(None, false).map(|()| None),
        };
        let kept = swapped.inspect_err(|_| {
            std::fs::remove_dir_all(&staging).ok();
        })?;
        drop(quiet);
        let vanilla = self.vanilla_active();
        if !update && !vanilla && !m.starts_off() {
            self.turn_on_installed(m.id())?;
        }
        if asks_again {
            self.turn_off_everywhere(m.id())?;
        }
        let enabled = !vanilla && self.enabled().iter().any(|id| id == m.id());
        let stored = Stored {
            manifest: m,
            dir: dest,
            enabled,
        };
        Ok((stored, kept))
    }

    /// Downloads `v` of `addon`, checks its size and SHA-256 against the catalog and installs it.
    pub fn install_listed(
        &self,
        root: &Path,
        addon: &Addon,
        v: &Version,
        progress: &dyn Fn(Event),
    ) -> Result<Vec<AddonManifest>> {
        self.install_listed_keeping(root, addon, v, None, progress)
            .map(|(listing, _)| vec![listing])
    }

    /// [`Store::install_listed`] for a room: the copy it replaces is kept, and where it is comes with the addon. One
    /// that has to be copied to another disk for that is replaced only with `may_copy`.
    pub fn install_for_room(
        &self,
        root: &Path,
        addon: &Addon,
        v: &Version,
        may_copy: bool,
        progress: &dyn Fn(Event),
    ) -> Result<Option<PathBuf>> {
        let keep = Keep { data: root, may_copy };
        self.install_listed_keeping(root, addon, v, Some(keep), progress)
            .map(|(_, kept)| kept)
    }

    fn install_listed_keeping(
        &self,
        root: &Path,
        addon: &Addon,
        v: &Version,
        keep: Option<Keep>,
        progress: &dyn Fn(Event),
    ) -> Result<(AddonManifest, Option<PathBuf>)> {
        progress(Event::Addon(addon, v));
        let downloads = self.downloads_dir();
        std::fs::create_dir_all(&downloads).map_err(io_err(&downloads))?;
        let file = downloads.join(catalog::file_name(addon, v));
        let watched = long_work::watch(root, format!("install {} {}", addon.id, v.version));
        let done = self.download_and_install(root, &file, addon, v, keep, progress, &watched);
        let (listing, kept) = watched.finish(done)?;
        progress(Event::Installed(&listing));
        Ok((listing, kept))
    }

    #[allow(clippy::too_many_arguments)]
    fn download_and_install(
        &self,
        root: &Path,
        file: &Path,
        addon: &Addon,
        v: &Version,
        keep: Option<Keep>,
        progress: &dyn Fn(Event),
        watched: &long_work::Watched,
    ) -> Result<(AddonManifest, Option<PathBuf>)> {
        watched.step("downloading");
        catalog::download_resumable(v, file, root, &|s| progress(Event::Stage(s)))?;
        progress(Event::Stage(Stage::Installing));
        watched.step("unpacking");
        let installed = self.unpack(file).and_then(|scratch| {
            let found = crate::addons::import::found_addons(&scratch.0);
            match found.as_slice() {
                [one] => self.install_folder_stepping(one, Some((&addon.id, &v.version)), keep, &|s| {
                    watched.step(s);
                    if M::GAME.game == GameId::F1Manager24 {
                        match s {
                            WAITING_STEP => progress(Event::Stage(Stage::Waiting)),
                            REPLACING_STEP => progress(Event::Stage(Stage::Installing)),
                            _ => {}
                        }
                    }
                }),
                _ => Err(Error::Other(format!(
                    "the download of {} holds {} addons, not one",
                    addon.id,
                    found.len()
                ))),
            }
        });
        std::fs::remove_file(file).ok();
        if installed.is_ok() {
            let dir = self.addons_dir().join(&addon.id);
            if let Err(e) = replaced::note_listed(root, M::GAME.id, &addon.id, v, &dir) {
                catalog::log(
                    root,
                    &format!("{}: what was installed went unrecorded: {e}", addon.id),
                );
            }
        }
        installed.map(|(a, kept)| (a.manifest.listing(), kept))
    }
}

fn hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
}

/// The addon as the games seam lists it.
pub fn installed<M: Shelved>(a: &Stored<M>) -> Installed {
    Installed {
        manifest: a.manifest.listing(),
        icon: a.manifest.icon().map(|i| a.dir.join(i)).filter(|p| p.is_file()),
        dir: a.dir.clone(),
        enabled: a.enabled,
        level_content: a.manifest.level_content(),
        not_ready: a.manifest.not_ready(&a.dir),
        native: a.manifest.native(),
        notes: M::notes(&a.dir),
    }
}

fn copy_dir(src: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest).map_err(io_err(dest))?;
    for entry in std::fs::read_dir(src).map_err(io_err(src))? {
        let entry = entry.map_err(io_err(src))?;
        let to = dest.join(entry.file_name());
        let kind = entry.file_type().map_err(io_err(entry.path()))?;
        if kind.is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &to).map_err(io_err(&to))?;
        }
    }
    Ok(())
}

/// How an install keeps the copy it replaces.
#[derive(Clone, Copy)]
struct Keep<'a> {
    data: &'a Path,
    /// Whether it may be copied, when it can't be moved to the data folder's disk.
    may_copy: bool,
}

struct Scratch(PathBuf, #[allow(dead_code)] Option<SwapLock>);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// The addon store of the game `M` is for, as the games seam offers it.
pub struct Shelf<M>(PhantomData<fn() -> M>);

impl<M> Shelf<M> {
    pub const fn new() -> Self {
        Self(PhantomData)
    }
}

impl<M> Default for Shelf<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M: Shelved> Addons for Shelf<M> {
    fn dir(&self, root: &Path) -> PathBuf {
        Store::<M>::new(root).dir
    }

    fn loads_in_place(&self) -> bool {
        M::LOADS_IN_PLACE
    }

    fn addons_dir(&self, root: &Path) -> PathBuf {
        Store::<M>::new(root).addons_dir()
    }

    fn home(&self, root: &Path) -> Option<std::sync::Arc<dyn crate::addons::home::Home>> {
        M::home(root)
    }

    fn list(&self, root: &Path) -> Listing {
        Store::<M>::new(root).listing()
    }

    fn install(&self, root: &Path, src: &Path) -> Vec<Result<Installed>> {
        Store::<M>::new(root)
            .install(src)
            .into_iter()
            .map(|r| r.map(|a| installed(&a)))
            .collect()
    }

    fn install_many(&self, root: &Path, srcs: &[PathBuf]) -> Vec<Result<Installed>> {
        Store::<M>::new(root)
            .install_many(srcs)
            .into_iter()
            .map(|r| r.map(|a| installed(&a)))
            .collect()
    }

    fn set_enabled(&self, root: &Path, id: &str, on: bool) -> Result<()> {
        let store = Store::<M>::new(root);
        store.stopping_what_goes_off(|| store.set_enabled(id, on))
    }

    fn uninstall(&self, root: &Path, id: &str) -> Result<()> {
        Store::<M>::new(root).uninstall(id)
    }

    fn profile_names(&self, root: &Path) -> Result<Vec<String>> {
        Store::<M>::new(root).profile_names()
    }

    fn active_profile(&self, root: &Path) -> String {
        Store::<M>::new(root).active_profile()
    }

    fn profile(&self, root: &Path, name: &str) -> Result<crate::profile::Profile> {
        Store::<M>::new(root).profile(name)
    }

    fn save_profile(&self, root: &Path, p: &crate::profile::Profile) -> Result<()> {
        let store = Store::<M>::new(root);
        store.stopping_what_goes_off(|| store.save_profile(p))
    }

    fn replace_profile(&self, root: &Path, p: &crate::profile::Profile) -> Result<()> {
        let store = Store::<M>::new(root);
        store.stopping_what_goes_off(|| store.replace_profile(p))
    }

    fn switch_profile(&self, root: &Path, to: &str) -> Result<()> {
        let store = Store::<M>::new(root);
        store.stopping_what_goes_off(|| store.switch_profile(to))
    }

    fn create_profile(&self, root: &Path, name: &str, from: Option<&str>) -> Result<()> {
        Store::<M>::new(root).create_profile(name, from).map(drop)
    }

    fn rename_profile(&self, root: &Path, from: &str, to: &str) -> Result<()> {
        Store::<M>::new(root).rename_profile(from, to)
    }

    fn plan_profile_deletion(&self, root: &Path, name: &str) -> Result<crate::store::ProfileDeletion> {
        Store::<M>::new(root).plan_profile_deletion(name)
    }

    fn delete_profile(&self, root: &Path, name: &str) -> Result<crate::store::ProfileDeletion> {
        Store::<M>::new(root).delete_profile(name)
    }

    fn folders(&self, root: &Path) -> crate::profile::folders::Folders {
        Store::<M>::new(root).folders()
    }

    fn save_folders(&self, root: &Path, folders: &crate::profile::folders::Folders) -> Result<()> {
        Store::<M>::new(root).save_folders(folders)
    }

    fn pick(&self, root: &Path, key: &str, addon: Option<&str>) -> Result<()> {
        Store::<M>::new(root).set_pick(key, addon)
    }

    fn core_options(&self, root: &Path) -> Vec<CoreOption> {
        M::core_options(root)
    }

    fn core_problems(&self, root: &Path) -> Vec<String> {
        M::core_problems(root)
    }

    fn careers(&self, root: &Path, game_dir: Option<&Path>) -> super::Careers {
        M::careers(root, game_dir)
    }

    fn set_core_option(&self, root: &Path, id: &str, value: serde_json::Value) -> Result<()> {
        M::set_core_option(root, id, value)
    }

    fn addon_options(&self, root: &Path, id: &str) -> Vec<CoreOption> {
        M::addon_options(root, id)
    }

    fn set_addon_option(&self, root: &Path, id: &str, key: &str, value: serde_json::Value) -> Result<()> {
        M::set_addon_option(root, id, key, value)
    }

    fn feed(&self, root: &Path) -> catalog::Feed {
        Store::<M>::new(root).feed()
    }

    fn install_listed(
        &self,
        root: &Path,
        addon: &Addon,
        v: &Version,
        progress: &dyn Fn(Event),
    ) -> Result<Vec<AddonManifest>> {
        if !v.game.is_empty() && v.game != M::GAME.id {
            return Err(Error::Other(format!(
                "the registry lists {} {} for {}, not {}",
                addon.id,
                v.version,
                v.game,
                M::GAME.name
            )));
        }
        Store::<M>::new(root).install_listed(root, addon, v, progress)
    }
}
