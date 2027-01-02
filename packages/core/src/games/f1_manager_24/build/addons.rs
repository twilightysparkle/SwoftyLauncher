//! The addons a build takes, in load order: what it needs of each one's `swofty.json`, its folder and its option
//! values, and the core's option values. [`Source`] is where they come from; [`Folder`] reads the game's addon folder
//! itself.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::super::addons::{Store, startup_intro};
use super::super::manifest::{Operations, check_declared, check_plugin_files, plain_conflicts};
use super::records::{CAREER_LOOKS, Dropped};
use crate::Result;
use crate::games::f1_manager_24::tracks::ids;
use crate::manifest::Conflict;
use crate::profile::resolver::glob_match;

pub const GAME_DIR: &str = "games/f1_manager_24";
pub const ADDONS_DIR: &str = "addons";
pub const ENABLED_FILE: &str = "enabled.json";
pub const ADDON_DATA_DIR: &str = "addon-data";
pub const OPTIONS_FILE: &str = crate::games::store::OPTIONS_FILE;

/// The kinds of addon this game has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// Files under `ui/`, mapped onto `/Game/UIGameface/`.
    Ui,
    /// Prebuilt containers under `paks/`.
    Pak,
    /// Operations on the game database under `database/`.
    Database,
    /// A track package, which may carry all three.
    Track,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ui" => Some(Self::Ui),
            "pak" => Some(Self::Pak),
            "database" => Some(Self::Database),
            "track" => Some(Self::Track),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Ui => "ui",
            Self::Pak => "pak",
            Self::Database => "database",
            Self::Track => "track",
        }
    }
}

/// One container set of a `pak` addon's `paks/` folder and the option values it is mounted for. A `pak` addon with
/// no `paks` list mounts every set it has; with one, only the listed sets whose `when` all hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PakSet {
    /// The set's name in `paks/`, without its extension.
    pub set: String,
    /// Option id to value: every pair must be what the addon's option is set to. Empty mounts the set always.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub when: BTreeMap<String, String>,
}

/// One addon a build takes.
#[derive(Debug, Clone, PartialEq)]
pub struct OnAddon {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub kinds: Vec<Kind>,
    /// The addon's entry module, as a path under `/Game/UIGameface/`.
    pub entry: Option<String>,
    /// The manifest's `options`, each `{ "id": ..., "default": ..., ... }`; they become `option` records.
    pub option_list: Vec<Value>,
    /// The option values the player set.
    pub saved: Map<String, Value>,
    pub dir: PathBuf,
    /// The Swofty Std native capabilities it asks for, as its manifest names them.
    pub native: Vec<String>,
    /// The manifest's `paks`: which of its container sets are mounted for which option values.
    pub paks: Vec<PakSet>,
    /// The career type id of the newest save, set at Play when a set is scoped to a career ([`CAREER`]).
    pub career_look: Option<String>,
    /// The newest career is one made with Create a Team, set at Play with `career_look`.
    pub custom_team: bool,
    /// The ids of the addons its manifest `requires`.
    pub requires: Vec<String>,
}

/// What an addon's manifest says of its plugins and of the addons around it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Declared {
    #[serde(default)]
    pub operations: Operations,
    #[serde(default)]
    pub conflicts: Vec<Conflict>,
    #[serde(default)]
    pub load_after: Vec<String>,
}

/// The `when` key of a set that is mounted for the look of one career type, not for an option.
pub const CAREER: &str = "career";

/// The `when` key of a set that is mounted only for a career made with Create a Team (`on`) or never for one (`off`).
pub const CUSTOM_TEAM: &str = "custom_team";

impl OnAddon {
    /// [`Declared`] as its `swofty.json` has it now.
    pub fn declared(&self) -> Declared {
        crate::read_json(&self.dir.join(crate::manifest::MANIFEST_FILE)).unwrap_or_default()
    }

    /// The addons its `swofty.json` says can't be on with it ([`plain_conflicts`]).
    pub fn conflicts(&self) -> Vec<Conflict> {
        let manifest: Value =
            crate::read_json(&self.dir.join(crate::manifest::MANIFEST_FILE)).unwrap_or_default();
        plain_conflicts(manifest.get("conflicts").cloned().unwrap_or_default())
    }

    /// Some set of this addon is mounted only for one career type's look.
    pub fn career_scoped(&self) -> bool {
        self.paks
            .iter()
            .any(|p| p.when.contains_key(CAREER) || p.when.contains_key(CUSTOM_TEAM))
    }

    /// Whether the other answer to [`CUSTOM_TEAM`] would mount other sets.
    pub fn splits_by_own_team(&self) -> bool {
        let mut other = self.clone();
        other.custom_team = !other.custom_team;
        other.mounted_sets() != self.mounted_sets()
    }

    /// The sets scoped to a career type that this addon mounts, and those it leaves out.
    pub fn career_sets(&self) -> (Vec<&str>, Vec<&str>) {
        let on = self.mounted_sets().unwrap_or_default();
        self.paks
            .iter()
            .filter(|p| p.when.contains_key(CAREER))
            .map(|p| p.set.as_str())
            .partition(|set| on.contains(set))
    }

    fn looks_like(&self, want: &str) -> bool {
        self.career_look
            .as_deref()
            .is_some_and(|l| l == want || l.strip_prefix(&format!("{}/", self.id)) == Some(want))
    }

    /// What the addon's option `id` is set to: the player's value, else the manifest's default, as text.
    pub fn option(&self, id: &str) -> Option<String> {
        let text = |v: &Value| match v {
            Value::String(s) => Some(s.clone()),
            Value::Bool(b) => Some(b.to_string()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        };
        self.saved.get(id).and_then(text).or_else(|| {
            self.option_list
                .iter()
                .find(|o| o.get("id").and_then(Value::as_str) == Some(id))
                .and_then(|o| o.get("default"))
                .and_then(text)
        })
    }

    /// The names of the container sets this addon mounts, or `None` when it lists none and mounts them all.
    pub fn mounted_sets(&self) -> Option<Vec<&str>> {
        match self.paks.is_empty() {
            true => None,
            false => Some(
                self.paks
                    .iter()
                    .filter(|p| {
                        p.when.iter().all(|(id, want)| match id.as_str() {
                            CAREER => self.looks_like(want),
                            CUSTOM_TEAM => (want == "on") == self.custom_team,
                            _ => self.option(id).as_deref() == Some(want),
                        })
                    })
                    .map(|p| p.set.as_str())
                    .collect(),
            ),
        }
    }

    pub fn has(&self, kind: Kind) -> bool {
        self.kinds.contains(&kind)
    }

    /// The addon carries `kind`'s files: it is of that kind, or a track, which carries every kind.
    pub fn carries(&self, kind: Kind) -> bool {
        self.has(kind) || self.has(Kind::Track)
    }
}

/// Puts each addon of `on` after those its `load_after` matches, and leaves the rest where the player has them.
/// With a cycle the player's order stays, and this is the warning.
pub fn load_order(on: &mut Vec<OnAddon>) -> Option<String> {
    if !crate::games::f1_manager_24::native::api_on() {
        return None;
    }
    let after: Vec<Vec<usize>> = on
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let patterns = a.declared().load_after;
            on.iter()
                .enumerate()
                .filter(|(j, o)| *j != i && patterns.iter().any(|p| glob_match(p, &o.id)))
                .map(|(j, _)| j)
                .collect()
        })
        .collect();
    let mut order = Vec::with_capacity(on.len());
    let mut done = vec![false; on.len()];
    while order.len() < on.len() {
        let ready = (0..on.len()).find(|&i| !done[i] && after[i].iter().all(|&d| done[d]));
        let Some(next) = ready else {
            let stuck: Vec<&str> = (0..on.len())
                .filter(|&i| !done[i])
                .map(|i| on[i].name.as_str())
                .collect();
            return Some(format!(
                "load_after goes in a circle among {}, so the addons load in your order",
                stuck.join(", ")
            ));
        };
        done[next] = true;
        order.push(next);
    }
    let mut slots: Vec<Option<OnAddon>> = std::mem::take(on).into_iter().map(Some).collect();
    on.extend(order.into_iter().filter_map(|i| slots[i].take()));
    None
}

/// Where a build finds the addons on.
pub trait Source {
    fn startup_intro(&self) -> bool {
        true
    }

    /// The addons on, installed and whole, in load order; and each one left out.
    fn on(&self) -> (Vec<OnAddon>, Vec<Dropped>);

    /// The player's picks where addons conflict, by [`crate::games::Conflict::key`].
    fn picks(&self) -> super::records::Picks {
        super::records::Picks::default()
    }

    /// The career type id of the newest save, which a pak set scoped to a career is mounted for.
    fn career_look(&self) -> Option<String> {
        None
    }

    /// Why [`Source::career_look`] says what it does, for the log.
    fn career_why(&self) -> Option<String> {
        None
    }

    /// Whether the newest career save was made with Create a Team.
    fn career_custom_team(&self) -> bool {
        false
    }

    /// Runtime records the launcher adds itself: the DB Editor's texts for careers' mail.
    fn strings(&self) -> Vec<super::records::Record> {
        Vec::new()
    }

    /// The URL of the options bridge the in-game core reads and sets option values through while the game runs.
    fn bridge(&self) -> Option<String> {
        None
    }

    /// The launcher's home data for the main menu.
    fn home(&self) -> Option<super::super::home::Home> {
        None
    }

    /// The own ids that have to be readable without a track built for them: see [`super::apply::StandIn`].
    fn standins(&self, _schemas: &super::records::Schemas) -> Vec<super::apply::StandIn> {
        Vec::new()
    }

    /// The kept track ids, for reading records outside a build.
    fn known_tracks(&self) -> ids::Known {
        ids::Known::default()
    }

    /// The track ids this build gives, keeping the new ones.
    fn track_ids(&self, _schemas: &super::records::Schemas) -> ids::Given {
        ids::Given::default()
    }
}

/// Another source with the options bridge URL `url` and the launcher's home data `home`, which leaves out the
/// multiplayer room addon's `native` list unless a room session holds a live grant (`live`,
/// [`super::super::native::live_grant`]).
pub struct Bridged<'a> {
    pub source: &'a dyn Source,
    pub url: Option<String>,
    pub home: Option<super::super::home::Home>,
    pub live: bool,
    held: Mutex<Vec<String>>,
}

impl<'a> Bridged<'a> {
    pub fn new(
        source: &'a dyn Source,
        url: Option<String>,
        home: Option<super::super::home::Home>,
        live: bool,
    ) -> Bridged<'a> {
        Bridged {
            source,
            url,
            home,
            live,
            held: Mutex::default(),
        }
    }

    /// The native capabilities the multiplayer room addon asked for that the last [`Source::on`] left out: all of
    /// them without a live grant.
    pub fn held(&self) -> Vec<String> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Source for Bridged<'_> {
    fn startup_intro(&self) -> bool {
        self.source.startup_intro()
    }

    fn on(&self) -> (Vec<OnAddon>, Vec<Dropped>) {
        let (mut on, dropped) = self.source.on();
        let mut held = Vec::new();
        if !self.live {
            for a in on
                .iter_mut()
                .filter(|a| a.id == super::super::multiplayer::ADDON_ID)
            {
                held = std::mem::take(&mut a.native);
            }
        }
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = held;
        (on, dropped)
    }

    fn picks(&self) -> super::records::Picks {
        self.source.picks()
    }

    fn strings(&self) -> Vec<super::records::Record> {
        self.source.strings()
    }

    fn career_look(&self) -> Option<String> {
        self.source.career_look()
    }

    fn career_why(&self) -> Option<String> {
        self.source.career_why()
    }

    fn career_custom_team(&self) -> bool {
        self.source.career_custom_team()
    }

    fn bridge(&self) -> Option<String> {
        self.url.clone()
    }

    fn home(&self) -> Option<super::super::home::Home> {
        self.home.clone()
    }

    fn known_tracks(&self) -> ids::Known {
        self.source.known_tracks()
    }

    fn track_ids(&self, schemas: &super::records::Schemas) -> ids::Given {
        self.source.track_ids(schemas)
    }

    /// None in a live room session: the room's addons decide its tracks, and every player's game has to offer the
    /// same track slots, so stand-ins for this player's other saves would block the others.
    fn standins(&self, schemas: &super::records::Schemas) -> Vec<super::apply::StandIn> {
        if self.live {
            return Vec::new();
        }
        self.source.standins(schemas)
    }
}

/// The fields of a `swofty.json` a build reads.
#[derive(Debug, Clone, Deserialize)]
struct Manifest {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    author: String,
    compat: Compat,
    #[serde(default)]
    kind: Option<Value>,
    #[serde(default)]
    entry: Option<String>,
    #[serde(default)]
    options: Vec<Value>,
    #[serde(default)]
    native: Vec<String>,
    #[serde(default)]
    paks: Vec<PakSet>,
    #[serde(default)]
    requires: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
struct Compat {
    game: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct Enabled {
    #[serde(default)]
    enabled: Vec<String>,
}

/// The kinds a manifest's `kind` names, one string or a list; the names this game doesn't have are given back.
pub fn kinds(kind: Option<&Value>) -> (Vec<Kind>, Vec<String>) {
    let names: Vec<&str> = match kind {
        Some(Value::String(s)) => vec![s.as_str()],
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let mut known = Vec::new();
    let mut unknown = Vec::new();
    for n in names {
        match Kind::parse(n) {
            Some(k) if !known.contains(&k) => known.push(k),
            Some(_) => {}
            None => unknown.push(n.to_owned()),
        }
    }
    (known, unknown)
}

/// The entry module of an addon in `dir` with the id `id`, as a path under `/Game/UIGameface/`: the manifest's, or
/// `swofty/addons/<id>/main.js` when the addon has that file.
pub fn entry_of(dir: &Path, id: &str, named: Option<&str>) -> Option<String> {
    if let Some(e) = named
        .map(|e| e.trim().trim_start_matches('/'))
        .filter(|e| !e.is_empty())
    {
        return Some(match e.ends_with(".js") {
            true => e.to_owned(),
            false => format!("{e}.js"),
        });
    }
    let default = format!("swofty/addons/{id}/main.js");
    dir.join("ui").join(&default).is_file().then_some(default)
}

/// The addon folder of a data folder: `<data>/games/f1_manager_24/addons/<id>/`, the ones on and their order in
/// `enabled.json`, option values in `addon-data/<id>/options.json`, the player's picks in the store's `picks.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub dir: PathBuf,
}

impl Folder {
    pub fn new(root: &Path) -> Self {
        Self {
            dir: root.join(GAME_DIR),
        }
    }

    fn look(&self) -> Option<crate::games::f1_manager_24::saves::look::Look> {
        let root = self.dir.ancestors().nth(2)?;
        let saves = crate::games::f1_manager_24::saves::folder()?;
        Some(crate::games::f1_manager_24::saves::look::current(root, &saves))
    }

    fn enabled(&self) -> Vec<String> {
        crate::read_json::<Enabled>(&self.dir.join(ENABLED_FILE))
            .map(|e| e.enabled)
            .unwrap_or_default()
    }

    fn read(&self, id: &str) -> Result<OnAddon> {
        let dir = self.dir.join(ADDONS_DIR).join(id);
        let m: Manifest = crate::read_json(&dir.join(crate::manifest::MANIFEST_FILE))?;
        if m.id != id {
            return Err(crate::Error::Manifest(format!("its swofty.json names {}", m.id)));
        }
        if m.compat.game != swofty_addon::game::F1_MANAGER_24.id {
            return Err(crate::Error::Manifest(format!(
                "compat.game {} is not {}",
                m.compat.game,
                swofty_addon::game::F1_MANAGER_24.id
            )));
        }
        if crate::games::f1_manager_24::native::api_on() {
            let declared: Declared = crate::read_json(&dir.join(crate::manifest::MANIFEST_FILE))?;
            check_declared(id, &declared.operations, &declared.conflicts)?;
            check_plugin_files(id, &declared.operations, &dir)?;
        }
        let (kinds, _) = kinds(m.kind.as_ref());
        let set = self.dir.join(ADDON_DATA_DIR).join(id).join(OPTIONS_FILE);
        let saved = match crate::read_json::<Value>(&set) {
            Ok(Value::Object(values)) => values,
            _ => Map::new(),
        };
        Ok(OnAddon {
            entry: entry_of(&dir, id, m.entry.as_deref()),
            id: m.id,
            name: m.name,
            version: m.version,
            author: m.author,
            kinds,
            option_list: m.options,
            saved,
            dir,
            native: m.native,
            paks: m.paks,
            career_look: None,
            custom_team: false,
            requires: m
                .requires
                .iter()
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(|r| r.get("id")?.as_str().map(str::to_owned))
                .collect(),
        })
    }

    /// Every addon in the folder that reads, on or off, by id.
    pub fn installed(&self) -> Vec<OnAddon> {
        let Ok(entries) = std::fs::read_dir(self.dir.join(ADDONS_DIR)) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .collect();
        ids.sort();
        ids.iter().filter_map(|id| self.read(id).ok()).collect()
    }
}

impl Source for Folder {
    fn startup_intro(&self) -> bool {
        startup_intro(&Store::at(self.dir.clone()))
    }

    fn on(&self) -> (Vec<OnAddon>, Vec<Dropped>) {
        let mut on = Vec::new();
        let mut left = Vec::new();
        for id in self.enabled() {
            if on.iter().any(|a: &OnAddon| a.id == id) {
                continue;
            }
            match self.read(&id) {
                Ok(a) => on.push(a),
                Err(e) => left.push(Dropped::of(&id, format!("{id} is left out: {e}"))),
            }
        }
        // The official 2020–2023 Cars releases moved into their matching season packs.
        // Keep the installed companion for older seasons and avoid mounting it twice with a bundle.
        let bundled: Vec<_> = on
            .iter()
            .filter_map(|a| {
                let year = a.id.strip_prefix("swofty.f1m-seasons-")?;
                (matches!(year, "2020" | "2021" | "2022" | "2023")
                    && a.kinds.contains(&Kind::Pak)
                    && a.native.iter().any(|cap| cap == CAREER_LOOKS)
                    && a.dir.join("paks").is_dir()
                    && a.dir.join("registry/cars.json").is_file())
                .then(|| format!("swofty.f1m-cars-{year}"))
            })
            .collect();
        on.retain(|addon| !bundled.contains(&addon.id));
        (on, left)
    }

    fn picks(&self) -> super::records::Picks {
        crate::games::f1_manager_24::addons::Store::at(self.dir.clone()).picks()
    }

    fn career_look(&self) -> Option<String> {
        self.look().and_then(|l| l.id)
    }

    fn career_why(&self) -> Option<String> {
        self.look().map(|l| l.why)
    }

    fn career_custom_team(&self) -> bool {
        self.look().is_some_and(|l| l.custom_team)
    }

    fn strings(&self) -> Vec<super::records::Record> {
        crate::games::f1_manager_24::career::strings::records(&self.dir)
    }

    fn standins(&self, schemas: &super::records::Schemas) -> Vec<super::apply::StandIn> {
        crate::games::f1_manager_24::tracks::careers::standins(self, schemas)
    }

    fn known_tracks(&self) -> ids::Known {
        ids::Known::at(&self.dir)
    }

    fn track_ids(&self, schemas: &super::records::Schemas) -> ids::Given {
        let root = self.dir.ancestors().nth(2);
        let Some(root) = root.filter(|_| crate::games::f1_manager_24::native::api_on()) else {
            return ids::Given::default();
        };
        ids::give(
            root,
            &self.on().0,
            &self.installed(),
            &self.picks(),
            schemas,
            crate::games::f1_manager_24::saves::folder().as_deref(),
        )
    }
}
