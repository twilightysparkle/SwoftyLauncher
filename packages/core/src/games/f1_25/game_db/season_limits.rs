//! Engine limits that addons' rows can break together without the build failing: season packs, R&D addons and
//! setup layouts each fit alone, but all of a profile's addons add to the same fixed-size game structures. Each check
//! reads the database after every addon's ops (or the addons' `setup.layout` records) and returns the warning the
//! build prints, naming the addons, the count, the limit and what to change. A profile within every limit gets none.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;
use swofty_formats::gvdb::Gvdb;
use swofty_formats::hash::{fnv1a64, fnv1a64_from, fnv1a64_unwind};

use crate::addons::builtin::CORE_ID;

/// The entrant lists an entrant setup mode keeps per list field: `EntrantSetupMode` holds `entrant_lists[32]` and
/// `selectable_lists[32]` inline, and the parser appends to them with no bound check.
pub const MAX_SETUP_MODE_LISTS: usize = 32;
/// The `upgrade_type_metadata` rows a career session's 1 KB stack arena takes (0x20 bytes each).
pub const MAX_UPGRADE_TYPES: usize = 32;
/// The most `track_data.track_layers` rows, besides the launcher's own, a set of season packs loaded with in game;
/// one more crashed (one test, cause not proven).
pub const MAX_TRACK_LAYERS: usize = 14;
/// The driver body types the game has shared skinning buffers for: `Game_InCarDriverActor_SetVehicleComponent` takes
/// a head's body type as the index into static arrays of 2, with no bound check.
pub const MAX_BODY_TYPES: usize = 2;
/// The setup screen's tabs, by the game's slot.
pub const SETUP_TABS: [&str; 8] = [
    "fuel_load",
    "aerodynamics",
    "transmission",
    "suspension_geometry",
    "suspension",
    "brakes",
    "tyres",
    "weight_distribution",
];

const SETUP_MODES: &str = "entrants.entrant_setup_modes";
const SETUP_MODE: &str = "entrant_setup_mode";
const LIST_FIELDS: [&str; 2] = ["entrant_lists", "selectable_entrant_lists"];
const LISTS: &str = "entrants.entrant_lists";
const LIST: &str = "entrant_list";
const LAYERS: &str = "track_data.track_layers";
const LAYER: &str = "TrackLayer";
const BODY_TYPES: &str = "entrants.animation.driver_body_types";
const BODY_TYPE: &str = "driver_body_type";
const UPGRADE_COUNT: &str = "._upgrade_type_metadata_instancecount_";
const UPGRADE_ROW: &str = ".upgrade_type_metadata_";
const UPGRADE_FIRST: &str = ".upgrade_type_metadata_0._metadata_";

/// Who wrote a row: the addon id that wrote the record at a key (a row's `_metadata_`), `None` for the game's own.
pub type Owner<'a> = &'a dyn Fn(u64) -> Option<String>;
/// An addon's display name from its id.
pub type Name<'a> = &'a dyn Fn(&str) -> String;

fn items(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(String::from)
        .collect()
}

fn meta_key(row: &str) -> u64 {
    fnv1a64(format!("{row}._metadata_"))
}

/// `Season 1950 adds 2, Season 1951 adds 1`, the addons in name order.
fn adders(counts: &BTreeMap<String, usize>) -> String {
    counts
        .iter()
        .map(|(name, n)| format!("{name} adds {n}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn count_by_name(ids: impl IntoIterator<Item = String>, name: Name) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for id in ids {
        *out.entry(name(&id)).or_default() += 1;
    }
    out
}

/// Entrant setup modes whose `entrant_lists` or `selectable_entrant_lists` name more than 32 lists.
pub fn setup_mode_lists(db: &Gvdb, shipped: &Gvdb, owner: Owner, name: Name) -> Vec<String> {
    let mut out = Vec::new();
    let list_rows: HashMap<String, String> = (0..db.instance_count(LISTS, LIST).unwrap_or(0))
        .filter_map(|i| {
            let row = format!("{LISTS}.{LIST}_{i}");
            Some((db.get_text(&format!("{row}._metadata_"))?, row))
        })
        .collect();
    let stock_modes: HashMap<String, String> =
        (0..shipped.instance_count(SETUP_MODES, SETUP_MODE).unwrap_or(0))
            .filter_map(|i| {
                let row = format!("{SETUP_MODES}.{SETUP_MODE}_{i}");
                Some((shipped.get_text(&format!("{row}._metadata_"))?, row))
            })
            .collect();
    for i in 0..db.instance_count(SETUP_MODES, SETUP_MODE).unwrap_or(0) {
        let row = format!("{SETUP_MODES}.{SETUP_MODE}_{i}");
        let label = db
            .get_text(&format!("{row}._metadata_"))
            .unwrap_or_else(|| row.clone());
        for field in LIST_FIELDS {
            let path = format!("{row}.{field}");
            let lists = db.get_text(&path).map(|v| items(&v)).unwrap_or_default();
            if lists.len() <= MAX_SETUP_MODE_LISTS {
                continue;
            }
            let stock: HashSet<String> = stock_modes
                .get(&label)
                .and_then(|r| shipped.get_text(&format!("{r}.{field}")))
                .map(|v| items(&v).into_iter().collect())
                .unwrap_or_default();
            let mut game = 0;
            let mut added = Vec::new();
            for l in &lists {
                if stock.contains(l) {
                    game += 1;
                    continue;
                }
                let by = list_rows
                    .get(l)
                    .and_then(|r| owner(meta_key(r)))
                    .or_else(|| owner(fnv1a64(&path)));
                match by {
                    Some(id) => added.push(id),
                    None => game += 1,
                }
            }
            let by = count_by_name(added, name);
            out.push(format!(
                "database: entrant setup mode {label} names {} entrant lists in {field} ({game} the game's; {}), and \
                 F1 25 keeps at most {MAX_SETUP_MODE_LISTS}: the setup mode holds the lists in a fixed array of \
                 {MAX_SETUP_MODE_LISTS} and the game's parser appends past its end, over the setup mode's other data. \
                 Mark the lists a box only needs when it is pressed as virtual with the virtual-list op, or turn some \
                 of these addons off. The count is read from the game's code; what the overrun does in game has not \
                 been seen yet.",
                lists.len(),
                adders(&by),
            ));
        }
    }
    out
}

/// Tables of `upgrade_type_metadata` rows past the 32 a career session's stack arena holds, grouped by row count
/// and adders.
pub fn upgrade_types(db: &Gvdb, shipped: &Gvdb, owner: Owner, name: Name) -> Vec<String> {
    type Group = (usize, usize, Vec<(String, usize)>);
    let mut groups: BTreeMap<Group, usize> = BTreeMap::new();
    for r in db.records.iter() {
        let parent = fnv1a64_unwind(r.key, UPGRADE_COUNT);
        if db.get_key(fnv1a64_from(parent, UPGRADE_FIRST)).is_none() {
            continue;
        }
        let Some(rows) = r.text().trim().parse::<usize>().ok() else {
            continue;
        };
        if rows <= MAX_UPGRADE_TYPES {
            continue;
        }
        let stock = shipped
            .get_key(r.key)
            .and_then(|s| s.text().trim().parse::<usize>().ok())
            .unwrap_or(0)
            .min(rows);
        let ids =
            (stock..rows).filter_map(|i| owner(fnv1a64_from(parent, format!("{UPGRADE_ROW}{i}._metadata_"))));
        let by: Vec<(String, usize)> = count_by_name(ids, name).into_iter().collect();
        *groups.entry((rows, stock, by)).or_default() += 1;
    }
    groups
        .into_iter()
        .map(|((rows, stock, by), tables)| {
            let by: BTreeMap<String, usize> = by.into_iter().collect();
            let added = match by.is_empty() {
                true => String::new(),
                false => format!("; {}", adders(&by)),
            };
            let tables = match tables {
                1 => "1 upgrade_type_metadata table holds".to_owned(),
                n => format!("{n} upgrade_type_metadata tables hold"),
            };
            format!(
                "database: {tables} {rows} upgrade types ({stock} the game's{added}), and F1 25 copies a team's upgrade \
                 types into a 1 KB stack buffer of {MAX_UPGRADE_TYPES} when a career session loads: past \
                 {MAX_UPGRADE_TYPES} the copy writes through a null pointer, and with 45 the game crashed loading \
                 Practice 1 of a career. Keep the upgrade types at {MAX_UPGRADE_TYPES} or fewer, unless an addon moves \
                 that buffer off the stack in game."
            )
        })
        .collect()
}

/// `track_data.track_layers` past the 14 rows (besides the launcher's own) season packs loaded with in game.
pub fn track_layers(db: &Gvdb, owner: Owner, name: Name) -> Option<String> {
    let rows = db.instance_count(LAYERS, LAYER).unwrap_or(0);
    let mut game = 0;
    let mut added = Vec::new();
    for i in 0..rows {
        match owner(meta_key(&format!("{LAYERS}.{LAYER}_{i}"))) {
            Some(id) if id == CORE_ID => {}
            Some(id) => added.push(id),
            None => game += 1,
        }
    }
    let counted = game + added.len();
    if counted <= MAX_TRACK_LAYERS || added.is_empty() {
        return None;
    }
    let by = count_by_name(added, name);
    Some(format!(
        "database: track_data.track_layers has {counted} rows besides the launcher's own ({game} the game's; {}). \
         Season packs that each add their own track layer loaded in game with {MAX_TRACK_LAYERS} such rows and \
         crashed loading a race with {}; the layers are the likely cause, not a proven one. If a race crashes while \
         it loads, turn some of these addons off or have them share one track layer.",
        adders(&by),
        MAX_TRACK_LAYERS + 1,
    ))
}

/// `entrants.animation.driver_body_types` past the 2 the game has shared skinning buffers for.
pub fn body_types(db: &Gvdb, owner: Owner, name: Name) -> Option<String> {
    let rows = db.instance_count(BODY_TYPES, BODY_TYPE).unwrap_or(0);
    let added: Vec<String> = (0..rows)
        .filter_map(|i| owner(meta_key(&format!("{BODY_TYPES}.{BODY_TYPE}_{i}"))))
        .collect();
    if rows <= MAX_BODY_TYPES || added.is_empty() {
        return None;
    }
    let game = rows - added.len();
    let by = count_by_name(added, name);
    Some(format!(
        "database: {BODY_TYPES} has {rows} rows ({game} the game's; {}), and F1 25 has shared buffers for \
         {MAX_BODY_TYPES} body types: it takes the body type of a driver's head as the index without a check, so \
         drivers with a third type overwrite a buffer's address, and the game can crash in its ACTOR_BULK heap as a \
         race loads or closes. Give the heads the game's own generic_male or generic_female body type. The cause is \
         read from the game's code and fits the crash reports; no run has confirmed the fix on its own yet.",
        adders(&by),
    ))
}

fn tab_slot(v: &Value) -> Option<usize> {
    match v {
        Value::Number(n) => n.as_u64().map(|n| n as usize).filter(|&n| n < SETUP_TABS.len()),
        Value::String(s) => SETUP_TABS.iter().position(|t| *t == s.as_str()),
        _ => None,
    }
}

/// The `setup.layout` records of one data file in replace mode that leave a tab without a section.
pub fn setup_layout_tabs(addon: &str, file: &Value) -> Vec<String> {
    let Some(records) = file.get("setup.layout").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (id, record) in records {
        if id.contains('/') || id.starts_with('$') {
            continue;
        }
        if record.get("mode").and_then(Value::as_str) == Some("append") {
            continue;
        }
        let Some(sections) = record.get("sections").and_then(Value::as_array) else {
            continue;
        };
        let given: HashSet<usize> = sections.iter().filter_map(|s| tab_slot(s.get("tab")?)).collect();
        let missing: Vec<String> = (0..SETUP_TABS.len())
            .filter(|t| !given.contains(t))
            .map(|t| format!("{t} ({})", SETUP_TABS[t]))
            .collect();
        if missing.is_empty() {
            continue;
        }
        let (tabs, them) = match missing.len() {
            1 => ("tab", "it"),
            _ => ("tabs", "each"),
        };
        out.push(format!(
            "setup layout: {addon}'s setup layout {id} replaces the setup screen but has no section for {tabs} {}. \
             F1 25 builds each tab's rows in a loop that reads the first row before it checks the count, so a tab \
             with none crashes the game when it builds the setup screen (seen at the start of a Grand Prix race). \
             Give {them} a section with at least one row: a slider the scope locks will do.",
            missing.join(", "),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use swofty_formats::gvdb::{Record, instance_count_path};

    fn add(r: &mut Vec<Record>, path: &str, tag: u8, value: &str) {
        r.push(Record::new(path, tag, value));
    }

    /// A database with `lists` entrant lists, all of them named by setup mode `swofty_f1`.
    fn with_lists(lists: &[&str]) -> Gvdb {
        let mut r = Vec::new();
        add(
            &mut r,
            &instance_count_path(LISTS, LIST),
            0,
            &lists.len().to_string(),
        );
        for (i, l) in lists.iter().enumerate() {
            add(&mut r, &format!("{LISTS}.{LIST}_{i}._metadata_"), 2, l);
        }
        add(&mut r, &instance_count_path(SETUP_MODES, SETUP_MODE), 0, "1");
        let mode = format!("{SETUP_MODES}.{SETUP_MODE}_0");
        add(&mut r, &format!("{mode}._metadata_"), 2, "swofty_f1");
        add(&mut r, &format!("{mode}.entrant_lists"), 2, &lists.join(","));
        add(
            &mut r,
            &format!("{mode}.selectable_entrant_lists"),
            2,
            lists.first().copied().unwrap_or(""),
        );
        Gvdb::new(r)
    }

    fn season_of(key: u64, db: &Gvdb) -> Option<String> {
        let label = db.records.iter().find(|r| r.key == key)?.text().into_owned();
        label.strip_prefix("f5_").map(|y| format!("season.{}", &y[..4]))
    }

    fn display(id: &str) -> String {
        match id.strip_prefix("season.") {
            Some(y) => format!("Season {y}"),
            None => id.to_owned(),
        }
    }

    fn season_lists(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("f5_{}_{}", 1950 + i / 2, i % 2)).collect()
    }

    #[test]
    fn a_setup_mode_with_32_lists_passes() {
        let stock = with_lists(&["f1_2025"]);
        let mut lists = vec!["f1_2025".to_owned()];
        lists.extend(season_lists(31));
        let refs: Vec<&str> = lists.iter().map(String::as_str).collect();
        let db = with_lists(&refs);
        let owner = |k: u64| season_of(k, &db);
        assert!(setup_mode_lists(&db, &stock, &owner, &display).is_empty());
    }

    #[test]
    fn a_33rd_list_names_the_mode_the_count_and_the_adders() {
        let stock = with_lists(&["f1_2025"]);
        let mut lists = vec!["f1_2025".to_owned()];
        lists.extend(season_lists(32));
        let refs: Vec<&str> = lists.iter().map(String::as_str).collect();
        let db = with_lists(&refs);
        let owner = |k: u64| season_of(k, &db);
        let found = setup_mode_lists(&db, &stock, &owner, &display);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with(
            "database: entrant setup mode swofty_f1 names 33 entrant lists in entrant_lists (1 the game's; \
             Season 1950 adds 2, Season 1951 adds 2,"
        ));
        assert!(found[0].contains("Season 1965 adds 2), and F1 25 keeps at most 32"));
        assert!(found[0].contains("virtual-list op"));
    }

    fn with_layers(labels: &[&str]) -> Gvdb {
        let mut r = Vec::new();
        add(
            &mut r,
            &instance_count_path(LAYERS, LAYER),
            0,
            &labels.len().to_string(),
        );
        for (i, l) in labels.iter().enumerate() {
            add(&mut r, &format!("{LAYERS}.{LAYER}_{i}._metadata_"), 2, l);
        }
        Gvdb::new(r)
    }

    fn layer_owner(key: u64, db: &Gvdb) -> Option<String> {
        let label = db.records.iter().find(|r| r.key == key)?.text().into_owned();
        match label.as_str() {
            "swofty_career" => Some(CORE_ID.to_owned()),
            l => l.strip_prefix("vmk24_").map(|y| format!("season.{y}")),
        }
    }

    fn layers(seasons: usize) -> Gvdb {
        let mut labels: Vec<String> = (0..11).map(|i| format!("stock_{i}")).collect();
        labels.push("swofty_career".into());
        labels.extend((0..seasons).map(|i| format!("vmk24_{}", 1950 + i)));
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        with_layers(&refs)
    }

    #[test]
    fn three_season_layers_and_the_launchers_own_pass() {
        let db = layers(3);
        let owner = |k: u64| layer_owner(k, &db);
        assert_eq!(track_layers(&db, &owner, &display), None);
    }

    #[test]
    fn a_fourth_season_layer_is_named_as_a_likely_cause() {
        let db = layers(4);
        let owner = |k: u64| layer_owner(k, &db);
        assert_eq!(
            track_layers(&db, &owner, &display).as_deref(),
            Some(
                "database: track_data.track_layers has 15 rows besides the launcher's own (11 the game's; Season 1950 \
                 adds 1, Season 1951 adds 1, Season 1952 adds 1, Season 1953 adds 1). Season packs that each add their \
                 own track layer loaded in game with 14 such rows and crashed loading a race with 15; the layers are \
                 the likely cause, not a proven one. If a race crashes while it loads, turn some of these addons off \
                 or have them share one track layer."
            )
        );
    }

    #[test]
    fn many_stock_layers_without_an_addon_row_pass() {
        let labels: Vec<String> = (0..20).map(|i| format!("stock_{i}")).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let db = with_layers(&refs);
        let owner = |_: u64| -> Option<String> { None };
        assert_eq!(track_layers(&db, &owner, &display), None);
    }

    fn with_body_types(labels: &[&str]) -> Gvdb {
        let mut r = Vec::new();
        add(
            &mut r,
            &instance_count_path(BODY_TYPES, BODY_TYPE),
            0,
            &labels.len().to_string(),
        );
        for (i, l) in labels.iter().enumerate() {
            add(&mut r, &format!("{BODY_TYPES}.{BODY_TYPE}_{i}._metadata_"), 2, l);
        }
        Gvdb::new(r)
    }

    fn body_owner(key: u64, db: &Gvdb) -> Option<String> {
        let label = db.records.iter().find(|r| r.key == key)?.text().into_owned();
        label.strip_prefix("era_").map(|y| format!("season.{y}"))
    }

    #[test]
    fn the_games_two_body_types_pass() {
        let db = with_body_types(&["generic_male", "generic_female"]);
        let owner = |k: u64| body_owner(k, &db);
        assert_eq!(body_types(&db, &owner, &display), None);
    }

    #[test]
    fn a_third_body_type_names_its_addon_and_the_crash() {
        let db = with_body_types(&["generic_male", "generic_female", "era_1950", "era_1951"]);
        let owner = |k: u64| body_owner(k, &db);
        let found = body_types(&db, &owner, &display).unwrap();
        assert!(found.starts_with(
            "database: entrants.animation.driver_body_types has 4 rows (2 the game's; Season 1950 adds 1, \
             Season 1951 adds 1), and F1 25 has shared buffers for 2 body types"
        ));
        assert!(found.contains("ACTOR_BULK"));
    }

    const TREE: u64 = 0x01ec_a448_4267_ca0c;

    fn upgrades(trees: &[u64], rows: usize) -> Gvdb {
        let mut r = Vec::new();
        for &t in trees {
            r.push(Record {
                key: fnv1a64_from(t, UPGRADE_COUNT),
                tag: 0,
                value: rows.to_string().into_bytes(),
            });
            for i in 0..rows {
                r.push(Record {
                    key: fnv1a64_from(t, format!("{UPGRADE_ROW}{i}._metadata_")),
                    tag: 2,
                    value: format!("type_{i}").into_bytes(),
                });
            }
        }
        Gvdb::new(r)
    }

    fn rnd_owner(key: u64, stock: &Gvdb) -> Option<String> {
        stock.get_key(key).is_none().then(|| "rnd".to_owned())
    }

    fn rnd_name(_: &str) -> String {
        "R&D Departments".into()
    }

    #[test]
    fn thirty_two_upgrade_types_pass() {
        let stock = upgrades(&[TREE], 19);
        let db = upgrades(&[TREE], 32);
        let owner = |k: u64| rnd_owner(k, &stock);
        assert!(upgrade_types(&db, &stock, &owner, &rnd_name).is_empty());
    }

    #[test]
    fn forty_five_upgrade_types_in_two_tables_give_one_warning() {
        let trees = [TREE, TREE ^ 0xff];
        let stock = upgrades(&trees, 19);
        let db = upgrades(&trees, 45);
        let owner = |k: u64| rnd_owner(k, &stock);
        assert_eq!(
            upgrade_types(&db, &stock, &owner, &rnd_name),
            [
                "database: 2 upgrade_type_metadata tables hold 45 upgrade types (19 the game's; R&D Departments adds \
                 26), and F1 25 copies a team's upgrade types into a 1 KB stack buffer of 32 when a career session \
                 loads: past 32 the copy writes through a null pointer, and with 45 the game crashed loading Practice \
                 1 of a career. Keep the upgrade types at 32 or fewer, unless an addon moves that buffer off the \
                 stack in game."
            ]
        );
    }

    #[test]
    fn a_layout_with_every_tab_or_in_append_mode_passes() {
        let all: Vec<Value> = (0..8)
            .map(|t| serde_json::json!({ "tab": t, "title": "T", "rows": [{ "slider": "fuel_load", "name": "F" }] }))
            .collect();
        let file = serde_json::json!({ "setup.layout": {
            "full": { "sections": all },
            "extra": { "mode": "append", "sections": [{ "tab": "weight_distribution", "rows": [] }] },
        }});
        assert!(setup_layout_tabs("Season 1950", &file).is_empty());
    }

    #[test]
    fn a_replace_layout_names_each_tab_without_a_section() {
        let file = serde_json::json!({ "setup.layout": { "f1_1950": { "sections": [
            { "tab": 0, "rows": [{ "slider": "fuel_load", "name": "Fuel" }] },
            { "tab": "suspension", "rows": [{ "slider": "front_susp", "name": "Springs" }] },
            { "tab": 4, "rows": [{ "slider": "rear_susp", "name": "Springs" }] },
            { "tab": 6, "rows": [{ "slider": "tyre_pressure_fl", "name": "Tyres" }] },
            { "tab": "weight_distribution", "rows": [{ "slider": "ballast", "name": "Ballast" }] },
        ]}}});
        assert_eq!(
            setup_layout_tabs("Season 1950", &file),
            [
                "setup layout: Season 1950's setup layout f1_1950 replaces the setup screen but has no section for \
                 tabs 1 (aerodynamics), 2 (transmission), 3 (suspension_geometry), 5 (brakes). F1 25 builds each \
                 tab's rows in a loop that reads the first row before it checks the count, so a tab with none crashes \
                 the game when it builds the setup screen (seen at the start of a Grand Prix race). Give each a \
                 section with at least one row: a slider the scope locks will do."
            ]
        );
    }

    #[test]
    fn layers_on_other_records_are_not_read() {
        let file = serde_json::json!({ "setup.layout": { "other.addon/f1": { "sections": [] } } });
        assert!(setup_layout_tabs("Season 1950", &file).is_empty());
    }
}
