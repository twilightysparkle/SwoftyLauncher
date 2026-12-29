use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::Built;
use super::run::Run;
use crate::addons::builtin::loader_dir;
use crate::addons::registry::Registry;
use crate::content::runtime_assets::Runtime;
use crate::stdlib::deps::{Std, read_one};
use crate::stdlib::manifest::RegistryManifest;

/// Loads the core at the early stage when it has registry records to apply at boot or applies an
/// addon's operations from them.
pub(super) fn early_stage(
    run: Run,
    std16: &BTreeMap<String, Std>,
    left_to_core: bool,
    built: &mut Built,
    runtime: &mut Runtime,
) {
    // The core applies registry records at boot only when it loads at the early stage, on the runtime and the
    // file database route alike.
    let registering = match loader_dir().is_some() {
        true => registering_addons(run.order, std16),
        false => Vec::new(),
    };
    if !registering.is_empty() {
        built.lines.push(early_stage_line(&registering));
    }
    runtime.assets.early_stage |= left_to_core || !registering.is_empty();
}

/// The names of the addons in `order` the core has registry records of to apply at boot (data
/// files or `SWOFTY_REGISTER` registrations), whatever route the database takes.
pub(super) fn registering_addons<'a>(order: &[String], std16: &'a BTreeMap<String, Std>) -> Vec<&'a str> {
    order
        .iter()
        .filter_map(|id| std16.get(id))
        .filter(|s| s.registers())
        .map(|s| s.name.as_str())
        .collect()
}

/// The build line for the addons whose registry records turn the early stage on.
pub(super) fn early_stage_line(names: &[&str]) -> String {
    format!(
        "registry: the core loads at the early stage for the registry records of {}",
        names.join(", ")
    )
}

/// The `registry.json` of each addon whose `replaced_operations` the core in
/// `loader` applies instead: the core lists the rows feature and the addon has
/// data files, which reach the core through the registry index.
pub(super) fn replaced_operations<'a>(
    std16: &'a BTreeMap<String, Std>,
    loader: Option<&Path>,
) -> BTreeMap<&'a str, &'a RegistryManifest> {
    if !loader.is_some_and(crate::stdlib::manifest::core_applies_rows) {
        return BTreeMap::new();
    }
    std16
        .iter()
        .filter(|(_, s)| !s.data_files.is_empty())
        .filter_map(|(id, s)| Some((id.as_str(), s.registry.as_ref()?)))
        .filter(|(_, r)| !r.replaced_operations.is_empty())
        .collect()
}

/// The 1.6 files of the addons on that have a build hook, as they are now. A hook may write its data files and the
/// pictures they name, after the build first read them.
pub(super) fn hook_files(run: Run, registry: &Registry) -> BTreeMap<String, Std> {
    run.order
        .iter()
        .filter(|id| registry.get(id).is_some_and(|e| !e.declared))
        .filter_map(|id| Some((id.clone(), read_one(run.store, id, run.addons.get(id)?))))
        .collect()
}

/// Whether an addon of `now` has other data files, records or named files than it had in `read`.
pub(super) fn changed_since(read: &BTreeMap<String, Std>, now: &BTreeMap<String, Std>) -> bool {
    now.iter().any(|(id, s)| {
        read.get(id)
            .is_none_or(|r| (&r.data_files, &r.records, &r.files) != (&s.data_files, &s.records, &s.files))
    })
}

/// The warnings for the `setup.layout` records of the addons in `order` that replace the setup screen and leave a
/// tab without a row ([`crate::game_db::season_limits::setup_layout_tabs`]).
pub(super) fn setup_layout_warnings(run: Run, std16: &BTreeMap<String, Std>) -> Vec<String> {
    let mut out = Vec::new();
    for id in run.order {
        let Some(s) = std16.get(id).filter(|s| s.has_records("setup.layout")) else {
            continue;
        };
        let dir = run.store.addon_dir(id);
        for rel in &s.data_files {
            let Ok(file) = crate::read_json::<serde_json::Value>(&dir.join(rel)) else {
                continue;
            };
            out.extend(crate::game_db::season_limits::setup_layout_tabs(&s.name, &file));
        }
    }
    out
}

/// The tables the `add-row` ops of the database operations file at `path` add rows to.
pub(super) fn added_tables(path: &Path) -> BTreeSet<String> {
    let Ok(file) = crate::read_json::<serde_json::Value>(path) else {
        return BTreeSet::new();
    };
    file.get("ops")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|op| op.get("op").and_then(serde_json::Value::as_str) == Some("add-row"))
        .filter_map(|op| op.get("table")?.as_str().map(str::to_owned))
        .collect()
}
