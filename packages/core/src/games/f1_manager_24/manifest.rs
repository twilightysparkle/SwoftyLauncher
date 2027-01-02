//! An F1 Manager 2024 addon's `swofty.json`: who it is, the game it is for, its kinds (`ui`, `pak`, `database`,
//! `track`), the module the in-game core starts it with, its options and the Swofty Std native capabilities it asks
//! for.

use std::path::Path;

use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use swofty_addon::game::{F1_MANAGER_24, GameId};

pub use super::build::addons::{Kind, PakSet};
use crate::games::f1_manager_24::build::addons::{CAREER, CUSTOM_TEAM};
use crate::games::store::{inside, valid_id};
use crate::manifest::{
    AddonManifest, Category, Conflict, Launcher, MANIFEST_FILE, Multiplayer, NativePlugin, Requirement,
};
use crate::{Error, Result};

/// The Library's category for an addon of `kind` without its own: a track is under Tracks, database changes under
/// Career and screens under Utility; prebuilt paks can be anything.
pub fn category_of(kind: Kind) -> Option<Category> {
    match kind {
        Kind::Track => Some(Category::Tracks),
        Kind::Database => Some(Category::Career),
        Kind::Ui => Some(Category::Utility),
        Kind::Pak => None,
    }
}

/// A `category` read as F1 25's manifest reads it.
#[derive(Deserialize)]
struct Categorised {
    #[serde(default, deserialize_with = "Category::read")]
    category: Option<Category>,
}

/// Every kind, in the order a refusal names them.
const KINDS: [Kind; 4] = [Kind::Ui, Kind::Pak, Kind::Database, Kind::Track];

/// The folder of an addon the files of `kind` are in; a track carries any of them.
pub fn folder(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Ui => Some("ui"),
        Kind::Pak => Some("paks"),
        Kind::Database => Some("database"),
        Kind::Track => None,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Compat {
    pub game: String,
}

/// An option of the addon: its id and default, and the rest of its fields as the in-game core reads them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AddonOption {
    pub id: String,
    #[serde(default)]
    pub default: Value,
    #[serde(flatten)]
    pub rest: serde_json::Map<String, Value>,
}

impl AddonOption {
    /// The values of a `choice` option, as text; `None` for an option of another type.
    pub fn choices(&self) -> Option<Vec<String>> {
        if self.rest.get("type").and_then(Value::as_str) != Some("choice") {
            return None;
        }
        Some(
            self.rest
                .get("values")
                .and_then(Value::as_array)?
                .iter()
                .filter_map(|v| match v {
                    Value::String(s) => Some(s.clone()),
                    Value::Object(o) => o.get("value").and_then(Value::as_str).map(str::to_owned),
                    _ => None,
                })
                .collect(),
        )
    }
}

/// The most DLLs one addon ships.
pub const MAX_PLUGINS: usize = 8;

/// `operations`, of which this game has only `native`: the DLLs the addon ships, as F1 25's manifest names them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operations {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub native: Vec<NativePlugin>,
}

impl Operations {
    pub fn is_empty(&self) -> bool {
        self.native.is_empty()
    }
}

/// Refuses a plugin this game can't place and a conflict it can't check, naming the addon `id`.
pub(crate) fn check_declared(id: &str, operations: &Operations, conflicts: &[Conflict]) -> Result<()> {
    let refuse = |why: String| Err(Error::Manifest(format!("{id}: {why}")));
    if operations.native.len() > MAX_PLUGINS {
        return refuse(format!("operations.native lists more than {MAX_PLUGINS} DLLs"));
    }
    for n in &operations.native {
        if !inside(&n.dll) {
            return refuse(format!(
                "operations.native: {:?} is not a path inside the addon's folder",
                n.dll
            ));
        }
        if n.early || !n.files.is_empty() {
            return refuse(format!(
                "operations.native: {} has `early` or `files`, which {} doesn't have",
                n.dll, F1_MANAGER_24.name
            ));
        }
    }
    if conflicts.iter().any(|c| c.touches.is_some()) {
        return refuse(format!(
            "conflicts: `touches` is not supported for {}; name the addons alone",
            F1_MANAGER_24.name
        ));
    }
    Ok(())
}

/// Every DLL `operations.native` names is in the addon folder `dir`.
pub(crate) fn check_plugin_files(id: &str, operations: &Operations, dir: &Path) -> Result<()> {
    match operations.native.iter().find(|n| !dir.join(&n.dll).is_file()) {
        Some(n) => Err(Error::Manifest(format!(
            "{id}: operations.native lists {}, which is not in the addon",
            n.dll
        ))),
        None => Ok(()),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: Version,
    #[serde(default)]
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub compat: Compat,
    /// One kind or a list of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Value>,
    /// The module the in-game core requires to start the addon, under `/Game/UIGameface/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<AddonOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<Requirement>,
    /// The Swofty Std native capabilities its scripts call (`game`, `career.live`, ...), which arm the native core
    /// in the game while the addon is on; shown on its addon page like a permission.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub native: Vec<String>,
    /// The DLLs it ships; they are placed with the native core while the addon is on.
    #[serde(
        default,
        deserialize_with = "api_only",
        skip_serializing_if = "Operations::is_empty"
    )]
    pub operations: Operations,
    /// The addons that must not be on with it, as F1 25's `conflicts` without `touches`. Read with the API off too
    /// ([`plain_conflicts`]).
    #[serde(
        default,
        deserialize_with = "conflicts",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub conflicts: Vec<Conflict>,
    /// Addon ids or `*` patterns to build before it, as F1 25's `load_after`.
    #[serde(default, deserialize_with = "api_only", skip_serializing_if = "Vec::is_empty")]
    pub load_after: Vec<String>,
    /// The program it runs beside the launcher, with its pages, as F1 25's `launcher` without `build`.
    #[serde(
        default,
        deserialize_with = "api_only",
        skip_serializing_if = "Option::is_none"
    )]
    pub launcher: Option<Launcher>,
    /// Which of the container sets in `paks/` a `pak` addon mounts for which values of its `choice` options. Without
    /// it every set is mounted; with it only the listed sets whose `when` all hold, and a set the list leaves out
    /// never is. A change of the option applies at the next start of the game.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paks: Vec<PakSet>,
    /// What the addon is for, as F1 25's `category`; one this launcher doesn't know reads as none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<Value>,
}

/// A field only the API reads ([`super::native::API_ENV`]). Without it, whatever the field holds is passed over, as a
/// launcher that doesn't know the field does.
fn api_only<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + serde::de::DeserializeOwned,
{
    let value = Value::deserialize(deserializer)?;
    if !super::native::api_on() {
        return Ok(T::default());
    }
    serde_json::from_value(value).map_err(serde::de::Error::custom)
}

/// The `conflicts` of a manifest. With the API on the field is read as it is, and [`check_declared`] refuses what it
/// can't check. Without it, only [`plain_conflicts`] of it are kept and nothing is refused.
fn conflicts<'de, D>(deserializer: D) -> std::result::Result<Vec<Conflict>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    match super::native::api_on() {
        true => serde_json::from_value(value).map_err(serde::de::Error::custom),
        false => Ok(plain_conflicts(value)),
    }
}

/// The conflicts in `value` that name addons alone. Entries with `touches`, and a value that isn't a list of
/// conflicts, give none.
pub(crate) fn plain_conflicts(value: Value) -> Vec<Conflict> {
    serde_json::from_value::<Vec<Conflict>>(value)
        .unwrap_or_default()
        .into_iter()
        .filter(|c| c.touches.is_none())
        .collect()
}

impl Manifest {
    /// Reads and checks the `swofty.json` in `dir`.
    pub fn load(dir: &Path) -> Result<Self> {
        if let Some(why) = crate::games::other_game_refusal(dir, GameId::F1Manager24) {
            return Err(Error::Manifest(why));
        }
        let m: Self = crate::read_json(&dir.join(MANIFEST_FILE))?;
        m.check()?;
        m.check_sets(dir)?;
        check_plugin_files(&m.id, &m.operations, dir)?;
        Ok(m)
    }

    pub fn check(&self) -> Result<()> {
        if self.compat.game != F1_MANAGER_24.id {
            return Err(Error::Manifest(format!(
                "compat.game {} is not {}",
                self.compat.game, F1_MANAGER_24.id
            )));
        }
        if !valid_id(&self.id) {
            return Err(Error::Manifest(format!(
                "{:?} is not an addon id: use letters, digits, '.', '-' and '_'",
                self.id
            )));
        }
        if self.name.trim().is_empty() {
            return Err(Error::Manifest(format!("{} has no name", self.id)));
        }
        let (_, unknown) = self.kinds();
        if let Some(bad) = unknown.first() {
            return Err(Error::Manifest(format!(
                "{} is not a kind of {} addon: use {}",
                bad,
                F1_MANAGER_24.name,
                KINDS.map(Kind::name).join(", ")
            )));
        }
        if let Some(bad) = self.icon.iter().find(|a| !inside(a)) {
            return Err(Error::Manifest(format!(
                "{bad} is not a path inside the addon's folder"
            )));
        }
        check_declared(&self.id, &self.operations, &self.conflicts)?;
        self.check_launcher()?;
        self.check_paks()
    }

    fn check_launcher(&self) -> Result<()> {
        let Some(l) = &self.launcher else {
            return Ok(());
        };
        let refuse = |why: String| Err(Error::Manifest(format!("{}: {why}", self.id)));
        if let Err(why) = l.check() {
            return refuse(why);
        }
        if let Some(p) = l.program.values().find(|p| !inside(p)) {
            return refuse(format!("{p} is not a path inside the addon's folder"));
        }
        if l.build {
            return refuse(format!(
                "launcher.build is not supported for {}: its programs can't add to the build, so ship the files in \
                 the addon",
                F1_MANAGER_24.name
            ));
        }
        Ok(())
    }

    fn check_paks(&self) -> Result<()> {
        if self.paks.is_empty() {
            return Ok(());
        }
        let refuse = |why: String| Err(Error::Manifest(format!("{}: paks: {why}", self.id)));
        let (kinds, _) = self.kinds();
        if !kinds.iter().any(|k| matches!(k, Kind::Pak | Kind::Track)) {
            return refuse("only a pak or track addon has container sets".into());
        }
        for (n, p) in self.paks.iter().enumerate() {
            if p.set.trim().is_empty() || p.set.contains(['/', '\\']) {
                return refuse(format!("{:?} is not the name of a set in paks/", p.set));
            }
            if self.paks[..n].iter().any(|q| q.set == p.set) {
                return refuse(format!("{} is listed twice", p.set));
            }
            for (id, value) in &p.when {
                if id == CAREER {
                    if value.trim().is_empty() {
                        return refuse(format!("{} is for a career with no key", p.set));
                    }
                    continue;
                }
                if id == CUSTOM_TEAM {
                    if value != "on" && value != "off" {
                        return refuse(format!(
                            "{} is for custom_team = {value:?}, which is not on or off",
                            p.set
                        ));
                    }
                    continue;
                }
                let Some(option) = self.options.iter().find(|o| &o.id == id) else {
                    return refuse(format!(
                        "{} is for the option {id:?}, which the addon doesn't have",
                        p.set
                    ));
                };
                let Some(values) = option.choices() else {
                    return refuse(format!("{} is for {id:?}, which is not a choice option", p.set));
                };
                if !values.contains(value) {
                    return refuse(format!(
                        "{} is for {id} = {value:?}, which is not one of its values ({})",
                        p.set,
                        values.join(", ")
                    ));
                }
            }
        }
        Ok(())
    }

    /// The values of the options `paks` is keyed on that no set is mounted for, as `a = x, b = y` lines.
    pub fn unmounted(&self) -> Vec<String> {
        let ids: Vec<&String> = self
            .paks
            .iter()
            .flat_map(|p| p.when.keys().filter(|k| *k != CAREER && *k != CUSTOM_TEAM))
            .fold(Vec::new(), |mut all, id| {
                if !all.contains(&id) {
                    all.push(id);
                }
                all
            });
        if ids.is_empty() {
            return Vec::new();
        }
        let choices: Vec<Vec<String>> = ids
            .iter()
            .map(|id| {
                self.options
                    .iter()
                    .find(|o| &&o.id == id)
                    .and_then(AddonOption::choices)
                    .unwrap_or_default()
            })
            .collect();
        let mut combos: Vec<Vec<&String>> = vec![Vec::new()];
        for values in &choices {
            combos = combos
                .into_iter()
                .flat_map(|c| {
                    values.iter().map(move |v| {
                        let mut next = c.clone();
                        next.push(v);
                        next
                    })
                })
                .collect();
        }
        combos
            .into_iter()
            .filter(|combo| {
                !self.paks.iter().any(|p| {
                    p.when.iter().all(|(id, want)| {
                        ids.iter()
                            .position(|i| *i == id)
                            .is_some_and(|at| combo[at] == want)
                    })
                })
            })
            .map(|combo| {
                ids.iter()
                    .zip(combo)
                    .map(|(id, v)| format!("{id} = {v}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .collect()
    }

    /// Every set `paks` lists is in `dir`'s `paks/` folder with its `.pak`, and with its `.utoc` and `.ucas` together
    /// when it has an IoStore container: a legacy set is a lone `.pak`.
    fn check_sets(&self, dir: &Path) -> Result<()> {
        let has = |set: &str, ext: &str| dir.join("paks").join(format!("{set}.{ext}")).is_file();
        for p in &self.paks {
            let missing = |ext: &str| {
                Err(Error::Manifest(format!(
                    "{}: paks lists {}, but paks/{}.{ext} is not in the addon",
                    self.id, p.set, p.set
                )))
            };
            if !has(&p.set, "pak") {
                return missing("pak");
            }
            match (has(&p.set, "utoc"), has(&p.set, "ucas")) {
                (true, false) => return missing("ucas"),
                (false, true) => return missing("utoc"),
                _ => {}
            }
        }
        Ok(())
    }

    /// What a load says about the manifest without refusing it: the `native` names this launcher doesn't know,
    /// which a later launcher may.
    pub fn warnings(&self) -> Vec<String> {
        super::native::unknown(&self.native)
            .into_iter()
            .map(|n| {
                format!(
                    "{} asks for the native capability {n:?}, which this launcher doesn't know; it is left out",
                    self.id
                )
            })
            .chain(
                self.unmounted()
                    .into_iter()
                    .map(|v| format!("{} mounts no set of paks for {v}", self.id)),
            )
            .collect()
    }

    /// The kinds `kind` names, each once, and the names this game doesn't have.
    pub fn kinds(&self) -> (Vec<Kind>, Vec<String>) {
        super::build::addons::kinds(self.kind.as_ref())
    }

    /// The folders its kinds name that `dir` lacks.
    pub fn missing(&self, dir: &Path) -> Vec<&'static str> {
        self.kinds()
            .0
            .into_iter()
            .filter_map(folder)
            .filter(|f| !dir.join(f).is_dir())
            .collect()
    }

    /// The addon as the catalog, the Addon Browser and the requirement checks read an addon.
    pub fn listing(&self) -> AddonManifest {
        let value = serde_json::json!({
            "schema_version": 1,
            "id": self.id,
            "name": self.name,
            "version": self.version.to_string(),
            "author": self.author,
            "description": self.description,
            "icon": self.icon,
            "compat": { "game": self.compat.game },
            "requires": self.requires,
            "conflicts": self.conflicts,
            "load_after": self.load_after,
            "operations": { "native": self.operations.native },
            "launcher": self.launcher,
        });
        let mut listing: AddonManifest =
            serde_json::from_value(value).expect("an F1 Manager 2024 manifest reads as an addon listing");
        listing.category = self
            .category
            .clone()
            .and_then(|c| serde_json::from_value::<Categorised>(serde_json::json!({ "category": c })).ok())
            .and_then(|c| c.category)
            .or_else(|| self.kinds().0.into_iter().find_map(category_of));
        if !self.operations.is_empty() {
            listing.multiplayer = Some(Multiplayer::Gameplay);
        }
        listing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(extra: Value) -> Manifest {
        let mut m = serde_json::json!({
            "id": "you.addon", "name": "Addon", "version": "1.0.0", "compat": { "game": "f1_manager_24" }
        });
        m.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(m).unwrap()
    }

    #[test]
    fn a_launcher_program_is_checked_as_f1_25s_and_its_build_is_refused() {
        crate::games::f1_manager_24::native::switch_api_on_for_test();
        let with = |launcher: Value| manifest(serde_json::json!({ "launcher": launcher }));
        let ok = with(serde_json::json!({ "program": { "linux": "bin/tool" }, "imports": ["zip"] }));
        ok.check().unwrap();
        assert_eq!(ok.listing().launcher.unwrap().imports, ["zip"]);
        for (launcher, says) in [
            (serde_json::json!({ "program": {} }), "names no program"),
            (serde_json::json!({ "program": { "linux": "../tool" } }), "inside"),
            (
                serde_json::json!({ "program": { "linux": "tool" }, "imports": [".zip"] }),
                "without the dot",
            ),
            (
                serde_json::json!({ "program": { "linux": "tool" }, "build": true }),
                "launcher.build",
            ),
        ] {
            let why = with(launcher).check().unwrap_err().to_string();
            assert!(why.contains(says), "{why}");
        }
    }

    #[test]
    fn the_library_category_is_the_manifests_own_else_its_kinds() {
        let category = |extra: Value| manifest(extra).listing().category;
        assert_eq!(
            category(serde_json::json!({ "kind": ["track"] })),
            Some(Category::Tracks)
        );
        assert_eq!(
            category(serde_json::json!({ "kind": "ui" })),
            Some(Category::Utility)
        );
        assert_eq!(
            category(serde_json::json!({ "kind": ["database"] })),
            Some(Category::Career)
        );
        assert_eq!(category(serde_json::json!({ "kind": ["pak"] })), None);
        assert_eq!(category(serde_json::json!({})), None);
        assert_eq!(
            category(serde_json::json!({ "kind": ["ui"], "category": "cars" })),
            Some(Category::Cars)
        );
        assert_eq!(
            category(serde_json::json!({ "kind": ["ui"], "category": "liveries" })),
            Some(Category::Cars)
        );
        assert_eq!(
            category(serde_json::json!({ "kind": ["track"], "category": "something-new" })),
            Some(Category::Tracks)
        );
        assert_eq!(
            category(serde_json::json!({ "kind": ["ui"], "category": 3 })),
            Some(Category::Utility)
        );
    }

    fn more_action(paks: Value) -> Manifest {
        manifest(serde_json::json!({
            "kind": ["pak"],
            "options": [
                { "id": "intensity", "type": "choice", "values": ["realistic", "spicy"], "default": "realistic" },
                { "id": "edition", "type": "choice", "values": [{ "value": "standard", "label": "Standard" }, "strategy"], "default": "standard" },
                { "id": "note", "type": "text", "default": "" }
            ],
            "paks": paks
        }))
    }

    fn all_four() -> Value {
        serde_json::json!([
            { "set": "RS", "when": { "intensity": "realistic", "edition": "standard" } },
            { "set": "RT", "when": { "intensity": "realistic", "edition": "strategy" } },
            { "set": "SS", "when": { "intensity": "spicy", "edition": "standard" } },
            { "set": "ST", "when": { "intensity": "spicy", "edition": "strategy" } }
        ])
    }

    #[test]
    fn sets_keyed_on_choice_options_are_accepted() {
        let m = more_action(all_four());
        m.check().unwrap();
        assert!(m.unmounted().is_empty());
        assert!(m.warnings().is_empty());
    }

    #[test]
    fn a_set_keyed_on_nothing_real_is_refused() {
        let refused = |paks: Value| more_action(paks).check().unwrap_err().to_string();
        assert!(
            refused(serde_json::json!([{ "set": "A", "when": { "nope": "x" } }])).contains("doesn't have")
        );
        assert!(
            refused(serde_json::json!([{ "set": "A", "when": { "note": "x" } }]))
                .contains("not a choice option")
        );
        assert!(
            refused(serde_json::json!([{ "set": "A", "when": { "intensity": "mayhem" } }]))
                .contains("not one of its values")
        );
        assert!(refused(serde_json::json!([{ "set": "a/b" }])).contains("not the name of a set"));
        assert!(refused(serde_json::json!([{ "set": "" }])).contains("not the name of a set"));
        assert!(refused(serde_json::json!([{ "set": "A" }, { "set": "A" }])).contains("is listed twice"));
        assert!(
            refused(serde_json::json!([
                { "set": "A", "when": { "intensity": "spicy" } },
                { "set": "A", "when": { "intensity": "realistic" } }
            ]))
            .contains("is listed twice")
        );
    }

    #[test]
    fn a_set_may_be_scoped_to_custom_team_on_or_off_and_nothing_else() {
        let ok = more_action(serde_json::json!([
            { "set": "Base" },
            { "set": "Look", "when": { "career": "2026", "custom_team": "off" } }
        ]));
        ok.check().unwrap();
        assert!(ok.unmounted().is_empty());
        let refused = more_action(serde_json::json!([{ "set": "A", "when": { "custom_team": "maybe" } }]))
            .check()
            .unwrap_err()
            .to_string();
        assert!(refused.contains("not on or off"), "{refused}");
    }

    #[test]
    fn a_set_may_be_scoped_to_a_career_and_an_empty_career_is_refused() {
        let m = more_action(serde_json::json!([
            { "set": "Base" },
            { "set": "Look", "when": { "career": "season-2026", "intensity": "realistic" } }
        ]));
        m.check().unwrap();
        assert!(m.unmounted().is_empty());
        let refused = more_action(serde_json::json!([{ "set": "A", "when": { "career": " " } }]))
            .check()
            .unwrap_err()
            .to_string();
        assert!(refused.contains("no key"), "{refused}");
    }

    #[test]
    fn several_sets_may_share_the_values_they_are_mounted_for() {
        let m = more_action(serde_json::json!([
            { "set": "Cars", "when": { "intensity": "realistic" } },
            { "set": "Teams", "when": { "intensity": "realistic" } },
            { "set": "Hot", "when": { "intensity": "spicy" } }
        ]));
        m.check().unwrap();
        assert!(m.unmounted().is_empty(), "both values of intensity have sets");
    }

    #[test]
    fn two_sets_that_are_always_mounted_are_fine() {
        more_action(serde_json::json!([{ "set": "A" }, { "set": "B" }]))
            .check()
            .unwrap();
    }

    #[test]
    fn only_a_pak_or_track_addon_has_sets() {
        let m = manifest(serde_json::json!({ "kind": "ui", "paks": [{ "set": "A" }] }));
        assert!(
            m.check()
                .unwrap_err()
                .to_string()
                .contains("only a pak or track addon")
        );
    }

    #[test]
    fn plugins_are_accepted_and_carried_by_the_listing() {
        crate::games::f1_manager_24::native::switch_api_on_for_test();
        let m = manifest(serde_json::json!({
            "native": ["game"],
            "operations": { "native": [{ "dll": "native/x.dll" }] },
            "conflicts": [{ "id": "a.other" }],
            "load_after": ["a.*"],
        }));
        m.check().unwrap();
        let listing = m.listing();
        assert_eq!(listing.operations.native[0].dll, "native/x.dll");
        assert_eq!(listing.conflicts[0].id, "a.other");
        assert_eq!(listing.load_after, ["a.*"]);
    }

    #[test]
    fn an_addon_with_a_dll_is_never_cosmetic() {
        crate::games::f1_manager_24::native::switch_api_on_for_test();
        let cosmetic = serde_json::json!({ "category": "performance" });
        assert_eq!(manifest(cosmetic).listing().multiplayer(), Multiplayer::Cosmetic);
        let shipped = manifest(serde_json::json!({
            "category": "performance",
            "operations": { "native": [{ "dll": "x.dll" }] },
        }));
        assert_eq!(shipped.listing().multiplayer(), Multiplayer::Gameplay);
        assert!(!shipped.listing().coop());
    }

    #[test]
    fn plugins_and_conflicts_this_game_cannot_take_are_refused() {
        crate::games::f1_manager_24::native::switch_api_on_for_test();
        let refused = |extra: Value| manifest(extra).check().unwrap_err().to_string();
        let dll = |dll: &str| serde_json::json!({ "operations": { "native": [{ "dll": dll }] } });
        assert!(refused(dll("../x.dll")).contains("not a path inside"));
        assert!(refused(dll("")).contains("not a path inside"));
        let nine: Vec<Value> = (0..9)
            .map(|n| serde_json::json!({ "dll": format!("{n}.dll") }))
            .collect();
        assert!(refused(serde_json::json!({ "operations": { "native": nine } })).contains("more than 8"));
        assert!(
            refused(serde_json::json!({ "conflicts": [{ "id": "*", "touches": "db:x" }] }))
                .contains("`touches` is not supported")
        );
        let unknown = serde_json::from_value::<Operations>(serde_json::json!({ "database": [] }))
            .unwrap_err()
            .to_string();
        assert!(unknown.contains("database"), "{unknown}");
    }

    #[test]
    fn with_the_api_off_a_conflict_by_name_is_still_listed() {
        let m = manifest(serde_json::json!({
            "conflicts": [{ "id": "you.other-*" }, { "id": "*", "touches": "db:x" }]
        }));
        m.check().unwrap();
        let ids: Vec<String> = m.listing().conflicts.into_iter().map(|c| c.id).collect();
        assert_eq!(ids, ["you.other-*"]);
    }

    #[test]
    fn a_plugin_the_manifest_lists_must_be_in_the_folder() {
        crate::games::f1_manager_24::native::switch_api_on_for_test();
        let dir = std::env::temp_dir().join(format!("swofty-f1m-plugin-manifest-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("native")).unwrap();
        let m = manifest(serde_json::json!({ "operations": { "native": [{ "dll": "native/x.dll" }] } }));
        let missing = check_plugin_files(&m.id, &m.operations, &dir)
            .unwrap_err()
            .to_string();
        assert!(
            missing.contains("native/x.dll, which is not in the addon"),
            "{missing}"
        );
        std::fs::write(dir.join("native/x.dll"), b"MZ").unwrap();
        check_plugin_files(&m.id, &m.operations, &dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_value_with_no_set_is_a_warning() {
        let m = more_action(serde_json::json!([
            { "set": "RS", "when": { "intensity": "realistic", "edition": "standard" } },
            { "set": "SS", "when": { "intensity": "spicy", "edition": "standard" } }
        ]));
        m.check().unwrap();
        assert_eq!(
            m.unmounted(),
            [
                "edition = strategy, intensity = realistic",
                "edition = strategy, intensity = spicy"
            ]
        );
        assert_eq!(m.warnings().len(), 2);
    }

    #[test]
    fn the_sets_a_manifest_lists_must_be_in_the_folder() {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-paks-manifest-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("paks")).unwrap();
        let m = more_action(serde_json::json!([{ "set": "RS" }]));
        assert!(
            m.check_sets(&dir)
                .unwrap_err()
                .to_string()
                .contains("paks/RS.pak is not in the addon")
        );
        std::fs::write(dir.join("paks/RS.pak"), b"x").unwrap();
        m.check_sets(&dir).unwrap();
        std::fs::write(dir.join("paks/RS.utoc"), b"x").unwrap();
        assert!(
            m.check_sets(&dir)
                .unwrap_err()
                .to_string()
                .contains("paks/RS.ucas")
        );
        std::fs::write(dir.join("paks/RS.ucas"), b"x").unwrap();
        m.check_sets(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn with_the_api_off_a_launcher_program_is_passed_over_as_main_passes_over_the_field() {
        let m = manifest(
            serde_json::json!({ "launcher": { "program": { "linux": "bin/tool" }, "build": true } }),
        );
        m.check().unwrap();
        assert_eq!(m.launcher, None);
        assert!(m.listing().launcher.is_none());
        assert!(!<Manifest as crate::games::store::Shelved>::starts_off(&m));
        assert!(<Manifest as crate::games::store::Shelved>::home(Path::new("data")).is_none());
    }

    #[test]
    fn with_the_api_off_a_manifest_main_takes_is_not_refused_for_what_only_the_api_reads() {
        for extra in [
            serde_json::json!({ "operations": { "database": [] } }),
            serde_json::json!({ "operations": { "native": [{ "dll": "../x.dll", "early": true }] } }),
            serde_json::json!({ "conflicts": [{ "id": "*", "touches": "db:x" }] }),
            serde_json::json!({ "load_after": "not a list", "launcher": 1 }),
        ] {
            let mut extra = extra;
            extra["category"] = "performance".into();
            let m = manifest(extra);
            m.check().unwrap();
            assert!(m.operations.is_empty() && m.conflicts.is_empty() && m.load_after.is_empty());
            assert_eq!(m.listing().multiplayer(), Multiplayer::Cosmetic);
        }
    }
}
