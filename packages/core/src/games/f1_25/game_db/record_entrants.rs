//! The entrant rows the core adds in game. For each `content.package` record in an addon's data files it writes one
//! row per driver to `entrants.entrant_lists.entrants` before the game reads the line-ups (`lower_package` in
//! `native/src/core/apply/content/lower.hpp`), so the build's database does not have them. A package the core would
//! leave out, or one whose value can't be told from the data files alone, gives none here.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;
use swofty_formats::gvdb::Gvdb;

use super::entrant_lists::MAX_ENTRANTS;
use super::virtual_lists::items;
use crate::addons::builtin::CORE_MODE;
use crate::stdlib::deps::Std;
use crate::stdlib::manifest::core_applies_rows;

const PACKAGE: &str = "content.package";
const DRIVER: &str = "driver.identity";
const TEAM: &str = "team.identity";
const TEAMS: &str = "entrants.teams";
const SETUP_MODES: &str = "entrants.entrant_setup_modes";
const SETUP_LISTS: [&str; 2] = ["entrant_lists", "selectable_entrant_lists"];
/// The lists one field of an entrant setup mode holds; the core leaves out a package past them (`SETUP_MODE_LISTS`).
const MAX_SETUP_LISTS: usize = 32;
/// The list the core keeps a place for while a package is virtual (`VIRTUAL_HOST_LIST`).
const VIRTUAL_HOST: &str = "swofty_virtual_list";
/// The fields an entrant's label or the core's choice to apply the package depends on.
const PACKAGE_FIELDS: [&str; 5] = ["teams", "entrant_list", "database", "setup_mode", "virtual_list"];
const DRIVER_FIELDS: [&str; 2] = ["label", "person"];

#[derive(Default)]
struct Records {
    /// By place in the load order and id, as the core applies them.
    packages: BTreeMap<(usize, String), Value>,
    /// By id, with the addon's place in the load order.
    drivers: BTreeMap<String, (usize, Value)>,
    /// The driver record of each `person/` id: the last one in load order.
    persons: BTreeMap<String, String>,
    teams: BTreeSet<String>,
    /// The records an addon changes a field of that matters here, and the registries it changes by a selection.
    changed: HashSet<(&'static str, String)>,
    changed_by_selection: HashSet<&'static str>,
}

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str).filter(|v| !v.is_empty())
}

fn key_of(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or(id)
}

fn has_row(db: &Gvdb, table: &str, row: &str, label: &str) -> bool {
    row_of(db, table, row, label).is_some()
}

fn row_of(db: &Gvdb, table: &str, row: &str, label: &str) -> Option<String> {
    (0..db.instance_count(table, row).unwrap_or(0).min(MAX_ENTRANTS))
        .map(|i| format!("{table}.{row}_{i}"))
        .find(|at| db.get_text(&format!("{at}._metadata_")).as_deref() == Some(label))
}

impl Records {
    fn read<'a>(addons: impl Iterator<Item = &'a Std>, dir: &dyn Fn(&str) -> PathBuf) -> Self {
        let mut out = Self::default();
        for (rank, addon) in addons.enumerate() {
            let dir = dir(&addon.id);
            for rel in addon.data_files.iter().filter(|rel| key_of(rel) != "tags.json") {
                let Ok(Value::Object(file)) = crate::read_json::<Value>(&dir.join(rel)) else {
                    continue;
                };
                let layers = key_of(rel) == "layers.json";
                for (registry, records) in &file {
                    let registry = registry.split('@').next().unwrap_or(registry);
                    for (key, value) in records.as_object().into_iter().flatten() {
                        out.add(&addon.id, rank, registry, key, value, layers);
                    }
                }
            }
        }
        let mut persons: Vec<(usize, &String, String)> = out
            .drivers
            .iter()
            .filter_map(|(id, (rank, r))| Some((*rank, id, format!("person/{}", key_of(text(r, "person")?)))))
            .collect();
        persons.sort();
        out.persons = persons
            .into_iter()
            .map(|(_, id, person)| (person, id.clone()))
            .collect();
        out
    }

    fn add(&mut self, addon: &str, rank: usize, registry: &str, key: &str, value: &Value, layers: bool) {
        let (registry, fields): (&'static str, &[&str]) = match registry {
            PACKAGE => (PACKAGE, &PACKAGE_FIELDS),
            DRIVER => (DRIVER, &DRIVER_FIELDS),
            TEAM => {
                self.teams.insert(format!("{addon}/{key}"));
                return;
            }
            _ => return,
        };
        let changes = |patch: &Value| fields.iter().any(|f| patch.get(f).is_some());
        if key == "$select" {
            let selections = value.as_array().into_iter().flatten();
            if selections.filter_map(|s| s.get("patch")).any(changes) {
                self.changed_by_selection.insert(registry);
            }
        } else if layers || key.contains('/') {
            if changes(value) {
                self.changed.insert((registry, key.to_owned()));
            }
        } else {
            let id = format!("{addon}/{key}");
            if registry == PACKAGE {
                self.packages.insert((rank, id), value.clone());
            } else {
                self.drivers.insert(id, (rank, value.clone()));
            }
        }
    }

    fn is_changed(&self, registry: &'static str, id: &str) -> bool {
        self.changed_by_selection.contains(registry) || self.changed.contains(&(registry, id.to_owned()))
    }

    /// The label of the `entrants.drivers` row the core gives the driver `reference` names.
    fn driver(&self, reference: &str) -> Option<String> {
        let id = self.persons.get(reference).map_or(reference, String::as_str);
        if self.is_changed(DRIVER, id) {
            return None;
        }
        let record = self.drivers.get(id).map(|(_, r)| r);
        // A record that extends another can take its label from it.
        if record.is_some_and(|r| r.get("extends").is_some()) {
            return None;
        }
        let label = record.and_then(|r| text(r, "label"));
        Some(label.unwrap_or_else(|| key_of(id)).to_owned())
    }

    /// Whether the core finds a row of `entrants.teams` for a package's team: without one it leaves the package out.
    fn has_team(&self, db: &Gvdb, team: &Value) -> bool {
        let vehicle = text(team, "vehicle");
        let named = text(team, "team");
        let own = |id: &str| !id.starts_with("game/");
        if db.instance_count(TEAMS, "team").is_none() || (named.is_none() && vehicle.is_some_and(own)) {
            return true;
        }
        named.is_some_and(|id| self.teams.contains(id))
            || [named, vehicle]
                .into_iter()
                .flatten()
                .any(|id| has_row(db, TEAMS, "team", key_of(id)))
    }

    /// The entrant labels of one package, or none when its value can't be told from its data file.
    fn entrants(&self, db: &Gvdb, id: &str, package: &Value) -> Option<Vec<String>> {
        if package.get("extends").is_some() || self.is_changed(PACKAGE, id) {
            return None;
        }
        let list = text(package, "entrant_list")?;
        let teams = package.get("teams")?.as_array()?;
        if !teams.iter().all(|team| self.has_team(db, team)) {
            return None;
        }
        let rows = package.get("database").unwrap_or(&Value::Null);
        let prefix = match text(rows, "entrant_prefix") {
            Some(prefix) if text(rows, "entrant_list").is_none_or(|of| of == list) => prefix.to_owned(),
            _ => format!("{list}-"),
        };
        let drivers = teams
            .iter()
            .filter_map(|team| team.get("drivers")?.as_array())
            .flatten();
        Some(
            drivers
                .filter_map(|seat| self.driver(text(seat, "driver")?))
                .map(|driver| format!("{prefix}{driver}"))
                .collect(),
        )
    }
}

/// The lists the fields of each entrant setup mode hold, as the core's packages fill them.
struct SetupModes<'a> {
    db: &'a Gvdb,
    held: BTreeMap<String, Option<[Vec<String>; 2]>>,
    hosts: bool,
}

impl SetupModes<'_> {
    /// Takes a place for the package's list in both fields of its setup mode. False when one of them is full.
    fn take(&mut self, id: &str, package: &Value) -> bool {
        if is_virtual(package) {
            return true;
        }
        let mode = text(package, "setup_mode").unwrap_or(CORE_MODE);
        let list = text(package, "entrant_list").unwrap_or(id);
        let db = self.db;
        let held = self.held.entry(mode.to_owned()).or_insert_with(|| {
            let row = row_of(db, SETUP_MODES, "entrant_setup_mode", mode)?;
            Some(SETUP_LISTS.map(|field| items(&db.get_text(&format!("{row}.{field}")).unwrap_or_default())))
        });
        let Some(held) = held else {
            return true;
        };
        let full = |lists: &Vec<String>| {
            let hosts = self.hosts && mode == CORE_MODE && !lists.iter().any(|l| l == VIRTUAL_HOST);
            !lists.iter().any(|l| l == list) && lists.len() >= MAX_SETUP_LISTS - usize::from(hosts)
        };
        if held.iter().any(full) {
            return false;
        }
        for lists in held {
            if !lists.iter().any(|l| l == list) {
                lists.push(list.to_owned());
            }
        }
        true
    }
}

fn is_virtual(package: &Value) -> bool {
    package.get("virtual_list").and_then(Value::as_bool) == Some(true)
}

/// The labels of the entrant rows the core in `loader` adds to the finished database `db` for the data files of the
/// addons in `order`: none without a core that applies them.
pub fn added(
    db: &Gvdb,
    order: &[String],
    std16: &BTreeMap<String, Std>,
    loader: Option<&Path>,
    dir: &dyn Fn(&str) -> PathBuf,
) -> HashSet<String> {
    if !loader.is_some_and(core_applies_rows) {
        return HashSet::new();
    }
    let records = Records::read(order.iter().filter_map(|id| std16.get(id)), dir);
    let mut modes = SetupModes {
        db,
        held: BTreeMap::new(),
        hosts: records.packages.values().any(is_virtual),
    };
    let mut out = HashSet::new();
    for ((_, id), package) in &records.packages {
        if modes.take(id, package) {
            out.extend(records.entrants(db, id, package).into_iter().flatten());
        }
    }
    out
}

/// The build log line for the `count` entrants the line-ups name that only the core has a row for.
pub fn line(count: usize) -> String {
    format!(
        "db: {count} line-up entrant(s) have no row in this build; the core adds them in game from addon records"
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use swofty_formats::gvdb::Record;

    use super::*;
    use crate::game_db::missing_entrants::missing;

    const LISTS: &str = "entrants.entrant_lists";

    struct Packs {
        root: PathBuf,
        order: Vec<String>,
        std16: BTreeMap<String, Std>,
    }

    impl Packs {
        fn new(tag: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("swofty-record-entrants-{tag}-{}", std::process::id()));
            std::fs::remove_dir_all(&root).ok();
            let features = root.join("loader").join(crate::planner::FEATURES_FILE);
            std::fs::create_dir_all(features.parent().unwrap()).unwrap();
            std::fs::write(
                features,
                r#"{ "schema": 1, "features": { "registry_rows": "stable" } }"#,
            )
            .unwrap();
            Self {
                root,
                order: Vec::new(),
                std16: BTreeMap::new(),
            }
        }

        fn add(&mut self, id: &str, content: Value) {
            let dir = self.root.join(id).join("registry");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("content.json"), content.to_string()).unwrap();
            let manifest = serde_json::from_value(json!({
                "schema_version": 1, "id": id, "name": id, "version": "1.0.0", "author": "t",
                "compat": { "game": "f1_25" }
            }));
            self.order.push(id.to_owned());
            self.std16
                .insert(id.to_owned(), Std::read(&self.root.join(id), &manifest.unwrap()));
        }

        fn added(&self, db: &Gvdb) -> BTreeSet<String> {
            let loader = self.root.join("loader");
            added(db, &self.order, &self.std16, Some(&loader), &|id| {
                self.root.join(id)
            })
            .into_iter()
            .collect()
        }

        /// The entrants the player is asked about.
        fn asked(&self, db: &Gvdb) -> Vec<String> {
            let added = self.added(db);
            missing(db, &Gvdb::default())
                .into_iter()
                .map(|m| m.reference.entrant)
                .filter(|entrant| !added.contains(entrant))
                .collect()
        }
    }

    impl Drop for Packs {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.root).ok();
        }
    }

    fn set(db: &mut Gvdb, path: &str, value: &str) {
        db.records.push(Record::new(path, 4, value));
    }

    /// A database with one line-up the game reads at start-up, which names `entrants`, and no entrant row.
    fn line_up(entrants: &[&str]) -> Gvdb {
        let mut db = Gvdb::default();
        let list = format!("{LISTS}.entrant_list_0");
        set(&mut db, &format!("{LISTS}._entrant_list_instancecount_"), "1");
        set(&mut db, &format!("{LISTS}.entrants._entrant_instancecount_"), "0");
        set(&mut db, &format!("{list}._metadata_"), "cs_career_grid");
        set(&mut db, &format!("{list}.available"), "True");
        set(
            &mut db,
            &format!("{list}._entrant_instancecount_"),
            &entrants.len().to_string(),
        );
        for (i, entrant) in entrants.iter().enumerate() {
            set(&mut db, &format!("{list}.entrant_{i}.entrant_reference"), entrant);
        }
        db
    }

    fn season(year: u32, drivers: &[&str]) -> Value {
        let seats: Vec<Value> = drivers
            .iter()
            .map(|d| json!({ "driver": d, "number": 1 }))
            .collect();
        let list = format!("cs_f1_{year}");
        json!({
            "title": "t", "entrant_list": list, "season": year,
            "teams": [{ "key": "ferrari", "team": null, "vehicle": "t.season/ferrari", "drivers": seats }],
            "database": { "entrant_list": list, "entrant_prefix": format!("cs{year}-") }
        })
    }

    fn pack(package: Value) -> Value {
        json!({ "content.package": { "season": package } })
    }

    #[test]
    fn only_an_entrant_no_record_adds_is_asked_about() {
        let mut packs = Packs::new("covered");
        packs.add(
            "t.2016",
            pack(season(2016, &["game/kimi_raikkonen", "game/carlos_sainz-jr"])),
        );
        packs.add("t.2017", pack(season(2017, &["game/kimi_raikkonen"])));
        let covered = [
            "cs2016-kimi_raikkonen",
            "cs2016-carlos_sainz-jr",
            "cs2017-kimi_raikkonen",
        ];
        assert!(packs.asked(&line_up(&covered)).is_empty());
        let one_more = line_up(&[&covered[..], &["cs2017-carlos_sainz-jr"]].concat());
        assert_eq!(packs.asked(&one_more), ["cs2017-carlos_sainz-jr"]);
        packs.order.retain(|id| id != "t.2016");
        assert_eq!(
            packs.asked(&line_up(&covered)),
            covered[..2],
            "a pack that is off adds nothing"
        );
    }

    /// The packages of the 2016 to 2024 season packs, cut to the fields that name entrants, each with the
    /// labels of the entrant rows the pack's own database file has for a core that does not apply records.
    const SEASON_PACKS: &str = include_str!("season_packs.json");

    #[test]
    fn the_season_packs_records_add_every_entrant_their_database_files_have() {
        let seasons: Vec<Value> = serde_json::from_str(SEASON_PACKS).unwrap();
        let id = |pack: &Value| pack["id"].as_str().unwrap().to_owned();
        let rows = |pack: &Value| -> Vec<String> { serde_json::from_value(pack["rows"].clone()).unwrap() };
        let mut packs = Packs::new("seasons");
        for pack in &seasons {
            packs.add(&id(pack), pack["registry"].clone());
        }
        let all: Vec<String> = seasons.iter().flat_map(rows).collect();
        assert_eq!(all.len(), 182);
        let mut named: Vec<&str> = all.iter().map(String::as_str).collect();
        assert_eq!(
            packs.added(&line_up(&named)),
            all.iter().cloned().collect::<BTreeSet<_>>()
        );
        assert!(packs.asked(&line_up(&named)).is_empty());

        named.insert(90, "cs2020-nobody");
        assert_eq!(packs.asked(&line_up(&named)), ["cs2020-nobody"]);
        named.remove(90);
        for off in &seasons {
            let on = packs.order.clone();
            packs.order.retain(|other| *other != id(off));
            assert_eq!(packs.asked(&line_up(&named)), rows(off), "{} is off", id(off));
            packs.order = on;
        }
    }

    #[test]
    fn a_core_that_does_not_apply_records_adds_nothing() {
        let mut packs = Packs::new("core");
        packs.add("t.2016", pack(season(2016, &["game/kimi_raikkonen"])));
        let db = line_up(&["cs2016-kimi_raikkonen"]);
        assert!(packs.asked(&db).is_empty());
        let dir = |id: &str| packs.root.join(id);
        assert!(added(&db, &packs.order, &packs.std16, None, &dir).is_empty());
        let old = packs.root.join("loader").join(crate::planner::FEATURES_FILE);
        std::fs::write(old, r#"{ "schema": 1, "features": { "db": "stable" } }"#).unwrap();
        assert_eq!(packs.asked(&db), ["cs2016-kimi_raikkonen"]);
    }

    #[test]
    fn an_entrant_is_named_as_the_core_names_it() {
        let mut packs = Packs::new("names");
        let mut plain = season(
            2010,
            &["t.names/hrt_driver", "person/someone", "game/kimi_raikkonen"],
        );
        plain.as_object_mut().unwrap().remove("database");
        let mut other = season(2011, &["game/kimi_raikkonen"]);
        other["database"]["entrant_list"] = json!("cs_f1_2010");
        packs.add(
            "t.names",
            json!({
                "content.package": { "plain": plain, "other": other },
                "driver.identity": {
                    "hrt_driver": { "label": "karun" },
                    "x": { "label": "bruno", "person": "t.names/someone" }
                }
            }),
        );
        let expected = [
            "cs_f1_2010-bruno",
            "cs_f1_2010-karun",
            "cs_f1_2010-kimi_raikkonen",
            "cs_f1_2011-kimi_raikkonen",
        ];
        assert_eq!(
            packs.added(&Gvdb::default()),
            BTreeSet::from(expected.map(str::to_owned))
        );
    }

    #[test]
    fn a_package_another_addon_changes_the_line_up_of_does_not_count() {
        let base = || pack(season(2016, &["game/kimi_raikkonen"]));
        for (tag, content, counts) in [
            ("title", json!({ "t.2016/season": { "title": "x" } }), true),
            ("teams", json!({ "t.2016/season": { "teams": [] } }), false),
            (
                "select",
                json!({ "$select": [{ "ids": "*", "patch": { "teams": [] } }] }),
                false,
            ),
        ] {
            let mut packs = Packs::new(tag);
            packs.add("t.2016", base());
            packs.add("t.layer", json!({ "content.package": content }));
            assert_eq!(!packs.added(&Gvdb::default()).is_empty(), counts, "{tag}");
        }
        let mut packs = Packs::new("extends");
        let mut variant = season(2016, &["game/kimi_raikkonen"]);
        variant["extends"] = json!("t.other/season");
        packs.add("t.2016", pack(variant));
        assert!(packs.added(&Gvdb::default()).is_empty());
    }

    #[test]
    fn a_package_with_neither_a_team_row_nor_its_cars_row_does_not_count() {
        let mut db = Gvdb::default();
        set(&mut db, "entrants.teams._team_instancecount_", "1");
        set(&mut db, "entrants.teams.team_0._metadata_", "ferrari");
        for (team, vehicle, counts) in [
            ("game/ferrari", "t.season/gone", true),
            ("t.2016/own", "t.season/gone", true),
            ("game/gone", "t.season/ferrari", true),
            ("game/gone", "t.season/gone", false),
        ] {
            let mut packs = Packs::new(&format!("team-{}-{}", key_of(team), key_of(vehicle)));
            let mut package = season(2016, &["game/kimi_raikkonen"]);
            package["teams"][0]["team"] = json!(team);
            package["teams"][0]["vehicle"] = json!(vehicle);
            packs.add(
                "t.2016",
                json!({ "content.package": { "season": package }, "team.identity": { "own": {} } }),
            );
            assert_eq!(!packs.added(&db).is_empty(), counts, "{team} {vehicle}");
        }
    }

    #[test]
    fn a_package_past_the_lists_a_setup_mode_holds_does_not_count() {
        let mut db = Gvdb::default();
        let row = format!("{SETUP_MODES}.entrant_setup_mode_0");
        let held: Vec<String> = (0..MAX_SETUP_LISTS - 2).map(|i| format!("list_{i}")).collect();
        set(
            &mut db,
            &format!("{SETUP_MODES}._entrant_setup_mode_instancecount_"),
            "1",
        );
        set(&mut db, &format!("{row}._metadata_"), CORE_MODE);
        for field in SETUP_LISTS {
            set(&mut db, &format!("{row}.{field}"), &held.join(","));
        }
        let mut packs = Packs::new("full");
        for year in [2018, 2017, 2016] {
            packs.add(&format!("t.{year}"), pack(season(year, &["game/kimi_raikkonen"])));
        }
        let names = |years: &[u32]| -> BTreeSet<String> {
            years.iter().map(|y| format!("cs{y}-kimi_raikkonen")).collect()
        };
        assert_eq!(
            packs.added(&db),
            names(&[2018, 2017]),
            "the last in load order is left out"
        );
        let mut hidden = season(2015, &["game/kimi_raikkonen"]);
        hidden["virtual_list"] = json!(true);
        packs.add("t.2015", pack(hidden));
        assert_eq!(
            packs.added(&db),
            names(&[2018, 2015]),
            "a virtual list keeps one place"
        );
    }
}
