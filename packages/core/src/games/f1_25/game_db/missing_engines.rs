//! Cars that name an engine or a car package no row has. The game reads both rows of every available car at start-up
//! and takes their `stat_id` without checking that it found one (`Sess_Load_VehicleAiConfig`, `0x1425043e0`). The
//! core's car engine guard gives a car without its engine a stock one; nothing stands in for a car package.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use swofty_formats::gvdb::Gvdb;

const ENGINES: (&str, &str) = ("entrants.engines", "Engine");
const PACKAGES: (&str, &str) = ("entrants.vehicles.vehicle_packages", "vehicle_package");
const CARS: (&str, &str) = ("entrants.vehicles", "vehicle");
const ENTRANTS: (&str, &str) = ("entrants.entrants", "entrant");
const TEAMS: (&str, &str) = ("entrants.teams", "team");
const MAX_ROWS: usize = 4096;

/// The tables as `row-ids.json` names them.
pub const ENGINE_ROWS: &str = "entrants.engines.Engine";
pub const PACKAGE_ROWS: &str = "entrants.vehicles.vehicle_packages.vehicle_package";
pub const CAR_ROWS: &str = "entrants.vehicles.vehicle";

/// An available car whose engine or car package has no row with a `stat_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    pub car: String,
    /// The path of the field that names the row.
    pub path: String,
    /// The label of the engine, or of the car package when `car_data` is set.
    pub engine: String,
    pub car_data: bool,
}

fn rows(db: &Gvdb, (table, row): (&str, &str)) -> impl Iterator<Item = String> {
    (0..db.instance_count(table, row).unwrap_or(0).min(MAX_ROWS)).map(move |i| format!("{table}.{row}_{i}"))
}

/// The labels of the rows the game can read a `stat_id` from.
fn with_stat_id(db: &Gvdb, table: (&str, &str)) -> HashSet<String> {
    rows(db, table)
        .filter(|row| db.get_text(&format!("{row}.stat_id")).is_some())
        .filter_map(|row| db.get_text(&format!("{row}._metadata_")))
        .collect()
}

fn all(db: &Gvdb) -> Vec<Missing> {
    let wanted = [
        ("engine", with_stat_id(db, ENGINES), false),
        ("vehicle_package", with_stat_id(db, PACKAGES), true),
    ];
    let mut found = Vec::new();
    for row in rows(db, CARS).filter(|row| {
        db.get_text(&format!("{row}.available"))
            .is_none_or(|v| !v.eq_ignore_ascii_case("false"))
    }) {
        for (field, known, car_data) in &wanted {
            let path = format!("{row}.{field}");
            let label = db.get_text(&path).unwrap_or_default();
            if known.is_empty() || known.contains(&label) {
                continue;
            }
            let car = db
                .get_text(&format!("{row}._metadata_"))
                .unwrap_or_else(|| row.clone());
            found.push(Missing {
                car,
                path,
                engine: label,
                car_data: *car_data,
            });
        }
    }
    found
}

/// The cars of the finished database `db` that name a missing row, without the ones the game's own database `stock`
/// already has.
pub fn missing(db: &Gvdb, stock: &Gvdb) -> Vec<Missing> {
    let mut found = all(db);
    if !found.is_empty() {
        let key = |m: &Missing| (m.car.clone(), m.engine.clone(), m.car_data);
        let had: BTreeSet<_> = all(stock).iter().map(key).collect();
        found.retain(|m| !had.contains(&key(m)));
    }
    found
}

/// The installed addons that add `engine`: the ones `row-ids.json` has on record, else the ones whose list of
/// engines holds it.
pub fn providers(
    engine: &str,
    owners: &BTreeMap<String, BTreeSet<String>>,
    installed: &BTreeMap<String, PathBuf>,
) -> Vec<String> {
    let kept: Vec<String> = owners
        .get(engine)
        .into_iter()
        .flatten()
        .filter(|id| installed.contains_key(*id))
        .cloned()
        .collect();
    if !kept.is_empty() {
        return kept;
    }
    installed
        .iter()
        .filter(|(_, dir)| listed_name(dir, engine).is_some())
        .map(|(id, _)| id.clone())
        .collect()
}

#[derive(Deserialize)]
struct Presets {
    #[serde(default)]
    presets: Vec<Preset>,
}

#[derive(Deserialize)]
struct Preset {
    id: String,
    #[serde(default)]
    names: Vec<String>,
}

/// The name the addon in `dir` shows the switch for `engine` under: an engine supplier addon lists its engines in
/// `presets.json`, and a row's label ends in the preset's id, with `_2026` for that season's row.
pub fn listed_name(dir: &Path, engine: &str) -> Option<String> {
    let file: Presets = crate::read_json(&dir.join("presets.json")).ok()?;
    let label = engine.strip_suffix("_2026").unwrap_or(engine);
    let preset = file
        .presets
        .into_iter()
        .filter(|p| {
            label
                .strip_suffix(p.id.as_str())
                .is_some_and(|rest| rest.ends_with('_'))
        })
        .max_by_key(|p| p.id.len())?;
    preset.names.into_iter().min_by_key(String::len)
}

/// The name of the team that enters `car` in the finished database, when `english` has it.
pub fn team_name(db: &Gvdb, car: &str, english: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let team = rows(db, ENTRANTS)
        .filter(|row| db.get_text(&format!("{row}.vehicle")).is_some_and(|v| v == car))
        .find_map(|row| db.get_text(&format!("{row}.team")).filter(|t| !t.is_empty()))?;
    let row = rows(db, TEAMS).find(|row| {
        db.get_text(&format!("{row}._metadata_"))
            .is_some_and(|label| label == team)
    })?;
    english(&db.get_text(&format!("{row}.display_name"))?).filter(|name| !name.trim().is_empty())
}

/// The build warning for one car.
pub fn line(car: &str, addon: Option<&str>, engine: &str, car_data: bool, provider: Option<&str>) -> String {
    let by = addon.map(|a| format!(" ({a})")).unwrap_or_default();
    let on = provider
        .map(|x| format!(" Check {x} to get it back."))
        .unwrap_or_default();
    if car_data {
        return format!(
            "{car}{by} needs the car package {engine}, which is missing.{on} F1 25 can crash on the start screen \
             until it is back."
        );
    }
    format!(
        "{car}{by} needs the {engine} engine, which is missing.{on} Until then the car runs with a standard engine, \
         and engine upgrades in a career may be affected."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use swofty_formats::gvdb::Record;

    fn db(engines: &[&str], cars: &[(&str, &str, &str)]) -> Gvdb {
        let mut r = Vec::new();
        let mut put = |path: String, value: &str| r.push(Record::new(&path, 4, value));
        put(
            "entrants.engines._Engine_instancecount_".into(),
            &engines.len().to_string(),
        );
        for (i, label) in engines.iter().enumerate() {
            put(format!("entrants.engines.Engine_{i}._metadata_"), label);
            if *label != "no_id" {
                put(format!("entrants.engines.Engine_{i}.stat_id"), "1");
            }
        }
        put(
            "entrants.vehicles._vehicle_instancecount_".into(),
            &cars.len().to_string(),
        );
        for (i, (label, engine, available)) in cars.iter().enumerate() {
            let row = format!("entrants.vehicles.vehicle_{i}");
            put(format!("{row}._metadata_"), label);
            put(format!("{row}.engine"), engine);
            put(format!("{row}.available"), available);
        }
        Gvdb::new(r)
    }

    #[test]
    fn an_available_car_without_its_engine_is_found() {
        let stock = db(
            &["Ferrari"],
            &[("ferrari", "Ferrari", "True"), ("old", "gone", "True")],
        );
        let built = db(
            &["Ferrari"],
            &[
                ("ferrari", "Ferrari", "True"),
                ("old", "gone", "True"),
                ("myteam_mes_toyota", "mes_toyota", "True"),
                ("spare", "mes_bmw", "False"),
            ],
        );
        let found = missing(&built, &stock);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (
                found[0].car.as_str(),
                found[0].engine.as_str(),
                found[0].path.as_str()
            ),
            (
                "myteam_mes_toyota",
                "mes_toyota",
                "entrants.vehicles.vehicle_2.engine"
            )
        );
        assert!(missing(&stock, &stock).is_empty());
    }

    #[test]
    fn an_engine_row_without_a_stat_id_and_a_missing_car_package_are_found() {
        let stock = db(&["Ferrari"], &[]);
        let mut built = db(
            &["Ferrari", "no_id"],
            &[("a", "no_id", "True"), ("b", "Ferrari", "True")],
        );
        let found = missing(&built, &stock);
        assert_eq!(found.len(), 1);
        assert!(found[0].car == "a" && !found[0].car_data);

        let packages = "entrants.vehicles.vehicle_packages";
        for (path, value) in [
            (format!("{packages}._vehicle_package_instancecount_"), "1"),
            (format!("{packages}.vehicle_package_0._metadata_"), "f1_2025"),
            (format!("{packages}.vehicle_package_0.stat_id"), "1"),
            (
                "entrants.vehicles.vehicle_0.vehicle_package".to_owned(),
                "f1_2025",
            ),
            ("entrants.vehicles.vehicle_1.vehicle_package".to_owned(), "gone"),
        ] {
            built.set(&path, value, Some(4)).unwrap();
        }
        let package: Vec<_> = missing(&built, &stock)
            .into_iter()
            .filter(|m| m.car_data)
            .collect();
        assert_eq!(package.len(), 1);
        assert_eq!(
            (package[0].car.as_str(), package[0].engine.as_str()),
            ("b", "gone")
        );
    }

    #[test]
    fn an_engine_is_named_as_the_addon_lists_it() {
        let dir = std::env::temp_dir().join(format!("swofty-missing-engines-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("presets.json"),
            r#"{"presets":[{"id":"toyota","names":["Toyota Racing","Toyota"]},{"id":"martin","names":["Martin"]},
                {"id":"aston_martin","names":["Aston Martin"]}]}"#,
        )
        .unwrap();
        assert_eq!(listed_name(&dir, "mes_toyota_2026").as_deref(), Some("Toyota"));
        assert_eq!(
            listed_name(&dir, "mes_aston_martin").as_deref(),
            Some("Aston Martin")
        );
        assert_eq!(listed_name(&dir, "mes_bmw"), None);
        assert_eq!(listed_name(&dir, "toyota"), None);
        let installed = BTreeMap::from([("mes".to_owned(), dir.clone())]);
        assert_eq!(providers("mes_toyota", &BTreeMap::new(), &installed), ["mes"]);
        assert!(providers("mes_bmw", &BTreeMap::new(), &installed).is_empty());
        let owners = BTreeMap::from([("mes_bmw".to_owned(), BTreeSet::from(["mes".to_owned()]))]);
        assert_eq!(providers("mes_bmw", &owners, &installed), ["mes"]);
        assert!(providers("mes_bmw", &owners, &BTreeMap::new()).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_car_is_named_after_its_team() {
        let mut r = Vec::new();
        let mut put = |path: &str, value: &str| r.push(Record::new(path, 4, value));
        put("entrants.entrants._entrant_instancecount_", "1");
        put("entrants.entrants.entrant_0.vehicle", "williams_26");
        put("entrants.entrants.entrant_0.team", "williams");
        put("entrants.teams._team_instancecount_", "1");
        put("entrants.teams.team_0._metadata_", "williams");
        put("entrants.teams.team_0.display_name", "lng_williams");
        let db = Gvdb::new(r);
        let english = |key: &str| (key == "lng_williams").then(|| "Williams".to_owned());
        assert_eq!(
            team_name(&db, "williams_26", &english).as_deref(),
            Some("Williams")
        );
        assert_eq!(team_name(&db, "myteam_mes_toyota", &english), None);
        assert_eq!(team_name(&db, "williams_26", &|_| None), None);
    }

    #[test]
    fn the_line_leaves_out_what_is_not_known() {
        assert_eq!(
            line("car", Some("Suppliers"), "mes_toyota", false, Some("Suppliers")),
            "car (Suppliers) needs the mes_toyota engine, which is missing. Check Suppliers to get it back. Until then \
             the car runs with a standard engine, and engine upgrades in a career may be affected."
        );
        assert!(!line("car", None, "x", false, None).contains("Check"));
        assert!(line("car", None, "x", true, None).contains("the car package x"));
    }
}
