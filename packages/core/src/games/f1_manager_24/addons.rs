//! The F1 Manager 2024 addon store: `<data>/games/f1_manager_24/addons/<id>/`, the ones on in `enabled.json` and
//! each addon's option values in `addon-data/<id>/options.json`, through the games' shared [`crate::games::store`].

use std::path::Path;

use serde_json::{Map, Value};
use swofty_addon::game::{F1_MANAGER_24, GameInfo};

use super::build;
use super::manifest::Manifest;
use crate::Result;
use crate::games::store::{self, Shelved};
use crate::games::{Conflict, CoreOption};
use crate::manifest::AddonManifest;

pub use super::build::addons::{GAME_DIR, OPTIONS_FILE};

pub type Stored = store::Stored<Manifest>;

/// The F1 Manager 2024 folder of the data folder.
pub type Store = store::Store<Manifest>;

const STARTUP_INTRO: &str = "startup_intro";

pub(super) fn startup_intro(store: &Store) -> bool {
    let path = store.addon_data_dir(swofty_addon::CORE_ID).join(OPTIONS_FILE);
    crate::read_json::<Value>(&path)
        .ok()
        .and_then(|options| options.get(STARTUP_INTRO)?.as_bool())
        .unwrap_or(true)
}

impl Shelved for Manifest {
    const GAME: &'static GameInfo = &F1_MANAGER_24;

    fn load(dir: &Path) -> Result<Self> {
        Manifest::load(dir)
    }

    fn home(root: &Path) -> Option<std::sync::Arc<dyn crate::addons::home::Home>> {
        super::native::api_on().then(|| std::sync::Arc::new(Store::new(root)) as _)
    }

    fn stop_program(id: &str) {
        super::launcher::forget(id);
    }

    fn starts_off(&self) -> bool {
        self.launcher.is_some()
    }

    fn changing_addons() -> Option<Box<dyn std::any::Any>> {
        Some(Box::new(super::play::applying_for_change()))
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn version(&self) -> &semver::Version {
        &self.version
    }

    fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }

    fn missing(&self, dir: &Path) -> Vec<&str> {
        Manifest::missing(self, dir)
    }

    fn listing(&self) -> AddonManifest {
        Manifest::listing(self)
    }

    fn not_ready(&self, dir: &Path) -> Vec<crate::games::NotReady> {
        let mut why = super::tracks::not_ready(dir);
        why.extend(super::pak_import::not_ready(dir));
        let ships_a_dll = || {
            crate::read_json::<super::build::addons::Declared>(&dir.join(crate::manifest::MANIFEST_FILE))
                .is_ok_and(|d| !d.operations.is_empty())
        };
        if !super::native::api_on() && ships_a_dll() {
            why.push(crate::games::NotReady::NativePlugin);
        }
        why
    }

    fn is_loose(path: &Path) -> bool {
        super::pak_import::is_loose(path)
    }

    fn adopt(
        sources: &[std::path::PathBuf],
        label: Option<&str>,
        scratch: &Path,
    ) -> Result<Vec<std::path::PathBuf>> {
        super::pak_import::adopt(sources, label, scratch)
    }

    fn wanted() -> String {
        format!(
            "has no .pak, .utoc or .ucas files and no {}",
            crate::manifest::MANIFEST_FILE
        )
    }

    fn adopt_in(
        store: &Path,
        sources: &[std::path::PathBuf],
        label: Option<&str>,
        scratch: &Path,
    ) -> Result<Vec<std::path::PathBuf>> {
        super::pak_import::adopt_in(store, sources, label, scratch)
    }

    fn notes(dir: &Path) -> Vec<String> {
        super::pak_import::notes(dir)
    }

    fn conflicts(dir: &Path) -> Vec<Conflict> {
        conflicts(&dir.join(build::BUILD_DIR).join(build::SAVED_FILE))
    }

    fn native(&self) -> Vec<String> {
        self.native.clone()
    }

    fn core_options(root: &Path) -> Vec<CoreOption> {
        let option = serde_json::json!({
            "id": STARTUP_INTRO,
            "type": "toggle",
            "label": "Swofty startup intro",
            "description": "Replace the game's title sequence with the Swofty intro. Startup movies from addons take priority.",
            "default": true,
        });
        let value = Value::Bool(startup_intro(&Store::new(root)));
        vec![CoreOption::from_manifest(&option, Some(&value)).expect("valid startup intro toggle")]
    }

    fn set_core_option(root: &Path, id: &str, value: Value) -> Result<()> {
        let Some(option) = Self::core_options(root).into_iter().find(|o| o.id == id) else {
            return Err(crate::Error::Other(format!(
                "this game's core has no option {id}"
            )));
        };
        option.check(&value)?;
        set_option(&Store::new(root), swofty_addon::CORE_ID, id, value)
    }

    fn core_problems(root: &Path) -> Vec<String> {
        build::problems(root)
    }

    fn careers(root: &Path, game_dir: Option<&Path>) -> crate::games::Careers {
        super::saves::career_type::careers(root, game_dir)
    }

    fn addon_options(root: &Path, id: &str) -> Vec<CoreOption> {
        let store = Store::new(root);
        let (all, _) = store.read();
        all.iter()
            .find(|a| a.manifest.id == id)
            .map_or_else(Vec::new, |a| addon_options(&store, a))
    }

    fn set_addon_option(root: &Path, id: &str, key: &str, value: Value) -> Result<()> {
        let Some(option) = <Self as Shelved>::addon_options(root, id)
            .into_iter()
            .find(|o| o.id == key)
        else {
            return Err(crate::Error::Other(format!("{id} has no option {key}")));
        };
        option.check(&value)?;
        set_option(&Store::new(root), id, key, value)
    }
}

/// The conflicts the build summary at `built` reports: between records, and between `ui` addons with a file at the
/// same path (registry `ui.file`).
pub fn conflicts(built: &Path) -> Vec<Conflict> {
    #[derive(serde::Deserialize)]
    struct Summary {
        #[serde(default)]
        conflicts: Vec<Conflict>,
    }
    crate::read_json::<Summary>(built)
        .map(|s| s.conflicts)
        .unwrap_or_default()
}

/// Every option's value for the addon `a`: the player's where set, the manifest's default otherwise.
pub fn options(store: &Store, a: &Stored) -> Map<String, Value> {
    let mut values: Map<String, Value> = a
        .manifest
        .options
        .iter()
        .map(|o| (o.id.clone(), o.default.clone()))
        .collect();
    let set = store.addon_data_dir(&a.manifest.id).join(OPTIONS_FILE);
    if let Ok(Value::Object(player)) = crate::read_json::<Value>(&set) {
        values.extend(player);
    }
    values
}

/// The options of the addon `a` as the launcher lists them: its manifest's `options`, then the `option` records of
/// its own `registry` files, the build's two sources, each with the player's value where it fits.
pub fn addon_options(store: &Store, a: &Stored) -> Vec<CoreOption> {
    let saved = match crate::read_json::<Value>(&store.addon_data_dir(&a.manifest.id).join(OPTIONS_FILE)) {
        Ok(Value::Object(values)) => values,
        _ => Map::new(),
    };
    let manifest = a
        .manifest
        .options
        .iter()
        .filter_map(|o| serde_json::to_value(o).ok());
    let mut seen = std::collections::HashSet::new();
    manifest
        .chain(option_records(&a.dir))
        .filter_map(|o| {
            let id = o.get("id")?.as_str()?.to_owned();
            let option = CoreOption::from_manifest(&o, saved.get(&id))?;
            seen.insert(id).then_some(option)
        })
        .collect()
}

/// Every option's value for an addon in `dir`, from its manifest's `options` and its `option` records: the
/// player's in `saved` where it fits, the default otherwise.
pub fn option_values(manifest: &[Value], dir: &Path, saved: &Map<String, Value>) -> Map<String, Value> {
    let mut values = Map::new();
    for o in manifest.iter().cloned().chain(option_records(dir)) {
        let Some(id) = o.get("id").and_then(Value::as_str) else {
            continue;
        };
        if values.contains_key(id) {
            continue;
        }
        let value = match CoreOption::from_manifest(&o, saved.get(id)) {
            Some(option) => Some(option.value),
            None => saved.get(id).or_else(|| o.get("default")).cloned(),
        };
        if let Some(value) = value {
            values.insert(id.to_owned(), value);
        }
    }
    values
}

/// The `option` records in the addon folder `dir`'s own `registry/*.json` files, each as an option object with its
/// key as `id`; layers over other addons' records are left out.
pub(super) fn option_records(dir: &Path) -> Vec<Value> {
    let Ok(entries) = std::fs::read_dir(dir.join(build::records::DIR)) else {
        return Vec::new();
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")))
        .collect();
    files.sort();
    files
        .iter()
        .filter_map(|p| crate::read_json::<Value>(p).ok())
        .flat_map(|doc| {
            doc.get("records")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .filter(|r| r.get("registry").and_then(Value::as_str) == Some("option") && r.get("layer").is_none())
        .filter_map(|r| {
            let key = r.get("key")?.as_str()?.to_owned();
            let mut o = r.get("data")?.as_object()?.clone();
            o.insert("id".into(), Value::String(key));
            Some(Value::Object(o))
        })
        .collect()
}

/// Writes `key`'s value into the option values the player set for `addon`, keeping the others; the value is not
/// checked. The file is replaced whole, so a reader never sees half of it.
pub fn set_option(store: &Store, addon: &str, key: &str, value: Value) -> Result<()> {
    let _held = store::options_lock();
    let path = store.addon_data_dir(addon).join(OPTIONS_FILE);
    let mut set = match crate::read_json::<Value>(&path) {
        Ok(Value::Object(values)) => values,
        _ => Map::new(),
    };
    set.insert(key.to_owned(), value);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(crate::io_err(dir))?;
    }
    crate::write_json_shared(&path, &Value::Object(set))
}

/// What the files Play places are made from, as one line: the copy and the folder `dir` they go in, the player's
/// picks, the addons on in load order with their versions, the time their manifests and option
/// values last changed, and the launcher. Apply compares it with the one it last applied to see whether the addons
/// changed.
pub fn inputs(store: &Store, game_dir: &Path, dir: &Path, launcher: &str) -> String {
    hash_inputs(&input_parts(store, game_dir, dir, launcher))
}

pub(super) fn hash_inputs(parts: &[String]) -> String {
    crate::game_folder::baseline::sha256_bytes(parts.join("\n").as_bytes())
}

/// [`inputs`] before it is hashed.
pub(super) fn input_parts(store: &Store, game_dir: &Path, dir: &Path, launcher: &str) -> Vec<String> {
    let changed = |p: &Path| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos())
    };
    let mut parts = vec![
        format!("launcher {launcher}"),
        format!("startup_intro {}", startup_intro(store)),
        format!("copy {}", game_dir.display()),
        format!("picks {}", changed(&store.picks_path())),
        format!("into {}", dir.display()),
    ];
    if store.vanilla_active() {
        parts.push(format!("profile {}", crate::profile::VANILLA));
    }
    for a in store.on() {
        let id = &a.manifest.id;
        parts.push(format!(
            "{id} {} {} {}",
            a.manifest.version,
            changed(&a.dir.join(crate::manifest::MANIFEST_FILE)),
            changed(&store.addon_data_dir(id).join(OPTIONS_FILE)),
        ));
    }
    parts
}

/// Which of [`input_parts`] differ from `old`, the parts of the last build.
pub(super) fn changed_inputs(old: &str, new: &[String]) -> String {
    const NAMED: [(&str, &str); 6] = [
        ("launcher", "launcher version"),
        ("startup_intro", "startup intro setting"),
        ("copy", "game copy"),
        ("picks", "picks"),
        ("into", "files folder"),
        ("profile", "profile"),
    ];
    fn split(line: &str) -> (&str, &str) {
        line.split_once(' ').unwrap_or((line, ""))
    }
    let named = |key: &str| NAMED.iter().find(|n| n.0 == key).map(|n| n.1);
    let old: Vec<_> = old.lines().map(split).collect();
    let new: Vec<_> = new.iter().map(|l| split(l)).collect();
    let was = |key: &str| old.iter().find(|o| o.0 == key).map(|o| o.1);
    let mut changed = Vec::new();
    for &(key, value) in &new {
        let name = named(key);
        match was(key) {
            Some(before) if before == value => {}
            Some(before) if name.is_none() => {
                let fields = before.split(' ').zip(value.split(' '));
                for (what, (a, b)) in ["version", "manifest", "options"].iter().zip(fields) {
                    if a != b {
                        changed.push(format!("{what} of {key}"));
                    }
                }
            }
            _ => changed.push(match name {
                Some(name) => name.to_owned(),
                None => format!("enabled add-ons ({key} on)"),
            }),
        }
    }
    for &(key, _) in &old {
        if !new.iter().any(|n| n.0 == key) {
            changed.push(match named(key) {
                Some(name) => name.to_owned(),
                None => format!("enabled add-ons ({key} off)"),
            });
        }
    }
    if changed.is_empty() {
        let order = |v: &[(&str, &str)]| v.iter().map(|p| p.0.to_owned()).collect::<Vec<_>>();
        let same = order(&old) == order(&new);
        return if same { "nothing" } else { "load order" }.to_owned();
    }
    changed.join(", ")
}
