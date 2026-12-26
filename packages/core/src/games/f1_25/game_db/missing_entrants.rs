//! Line-ups that name an entrant no row has. At start-up the game reads every entrant list that is available
//! (`Sess_Load_AvailableEntrantLists`, `0x1424544e0`), and the lists those refer to. A line-up entry whose own field
//! is empty takes it from the entrant its `entrant_reference` names, and the game reads that row without checking that
//! it found one (`Sess_Parse_EntrantTemplateRef`, `0x1424de3e0`): it crashes before the main menu. An entry with every
//! field of its own is never looked up, and a list no content set offers is not read at start-up.

use std::collections::{BTreeSet, HashMap, HashSet};

use swofty_formats::gvdb::Gvdb;

use super::entrant_lists::{Dangling, ENTRANTS, MAX_ENTRANTS, dangling};
use crate::diagnostics::launch::some_of;

const ENTRANT: &str = "entrant";
const LISTS: &str = "entrants.entrant_lists";
const LIST: &str = "entrant_list";
const REFERENCE: &str = "entrant_reference";
/// The fields the entrant parser takes from the reference when the entry leaves them empty.
const FIELDS: [&str; 6] = [
    "driver",
    "team",
    "vehicle",
    "driver_customisation",
    "vehicle_customisation",
    "badge_customisation",
];
/// The game reads the first row of each of these tables of a content set.
const OFFERED: [&str; 2] = ["available_entrant_lists", "always_available_entrant_lists"];
/// Entrants that name another entrant, one after the other. The game's own data has none.
const MAX_CHAIN: usize = 8;

/// A line-up entry the game crashes on at start-up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    pub list: String,
    /// The reference that names no row.
    pub reference: Dangling,
}

fn items(db: &Gvdb, path: &str) -> Vec<String> {
    let text = db.get_text(path).unwrap_or_default();
    text.split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
        .collect()
}

fn rows(db: &Gvdb, table: &str, row: &str) -> Vec<String> {
    (0..db.instance_count(table, row).unwrap_or(0).min(MAX_ENTRANTS))
        .map(|i| format!("{table}.{row}_{i}"))
        .collect()
}

fn by_label(db: &Gvdb, rows: &[String]) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        if let Some(label) = db.get_text(&format!("{row}._metadata_")) {
            out.entry(label).or_insert(i);
        }
    }
    out
}

/// The lists the game reads at start-up: the ones a content set offers or the database marks as available, and the
/// ones those refer to.
fn read_at_start(db: &Gvdb, lists: &[String]) -> BTreeSet<usize> {
    let labels = by_label(db, lists);
    let mut next: Vec<usize> = rows(db, "content_sets", "content_set")
        .iter()
        .flat_map(|set| OFFERED.map(|table| (set, table)))
        .filter(|(set, table)| db.instance_count(set, table).unwrap_or(0) > 0)
        .flat_map(|(set, table)| items(db, &format!("{set}.{table}_0.entrant_lists")))
        .filter_map(|label| labels.get(&label).copied())
        .collect();
    next.extend((0..lists.len()).filter(|&i| {
        db.get_text(&format!("{}.available", lists[i]))
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
    }));
    let mut read = BTreeSet::new();
    while let Some(i) = next.pop() {
        if read.insert(i) {
            let refers = items(db, &format!("{}.entrant_list_references", lists[i]));
            next.extend(refers.iter().filter_map(|label| labels.get(label)));
        }
    }
    read
}

/// The reference without a row that the game follows for the line-up entry at `path`.
fn followed(db: &Gvdb, entrants: &HashMap<String, usize>, path: String) -> Option<Dangling> {
    let mut empty = FIELDS.to_vec();
    let mut path = path;
    for _ in 0..MAX_CHAIN {
        empty.retain(|field| {
            db.get_text(&format!("{path}.{field}"))
                .is_none_or(|v| v.is_empty())
        });
        if empty.is_empty() {
            return None;
        }
        let at = format!("{path}.{REFERENCE}");
        let entrant = db.get_text(&at).filter(|v| !v.is_empty())?;
        let Some(row) = entrants.get(&entrant) else {
            return Some(Dangling { entrant, path: at });
        };
        path = format!("{ENTRANTS}.{ENTRANT}_{row}");
    }
    None
}

/// The line-up entries of the finished database `db` that the game crashes on at start-up. The ones the game's own
/// database `stock` already has are left out.
pub fn missing(db: &Gvdb, stock: &Gvdb) -> Vec<Missing> {
    let found = all(db);
    if found.is_empty() {
        return found;
    }
    let had = all(stock);
    found.into_iter().filter(|m| !had.contains(m)).collect()
}

fn all(db: &Gvdb) -> Vec<Missing> {
    if dangling(db).is_empty() {
        return Vec::new();
    }
    let entrants = by_label(db, &rows(db, ENTRANTS, ENTRANT));
    let lists = rows(db, LISTS, LIST);
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for i in read_at_start(db, &lists) {
        let list = db
            .get_text(&format!("{}._metadata_", lists[i]))
            .unwrap_or_default();
        for entry in rows(db, &lists[i], ENTRANT) {
            if let Some(reference) = followed(db, &entrants, entry)
                && seen.insert(reference.path.clone())
            {
                found.push(Missing {
                    list: list.clone(),
                    reference,
                });
            }
        }
    }
    found
}

/// The build warning for the entrants missing because of `by`.
pub fn line(by: &str, lists: &BTreeSet<String>, entrants: &BTreeSet<String>) -> String {
    format!(
        "{by}: the line-up(s) {} name entrants that no row has: {}; F1 25 crashes on them before the main menu",
        some_of(lists),
        some_of(entrants)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use swofty_formats::gvdb::Record;

    fn put(records: &mut Vec<Record>, path: &str, value: &str) {
        records.push(Record::new(path, 4, value));
    }

    /// A database whose content set offers `grid`, with an entry for each of `entries`: what it refers to.
    fn db(entrants: &[&str], entries: &[&str]) -> Gvdb {
        let mut r = Vec::new();
        put(&mut r, "content_sets._content_set_instancecount_", "1");
        put(
            &mut r,
            "content_sets.content_set_0._available_entrant_lists_instancecount_",
            "1",
        );
        put(
            &mut r,
            "content_sets.content_set_0.available_entrant_lists_0.entrant_lists",
            "grid",
        );
        put(&mut r, "entrants.entrant_lists._entrant_list_instancecount_", "2");
        for (i, label) in ["grid", "spare"].into_iter().enumerate() {
            let list = format!("{LISTS}.{LIST}_{i}");
            put(&mut r, &format!("{list}._metadata_"), label);
            put(&mut r, &format!("{list}.available"), "False");
            put(&mut r, &format!("{list}.entrant_list_references"), "");
        }
        put(
            &mut r,
            &format!("{LISTS}.{LIST}_0._entrant_instancecount_"),
            &entries.len().to_string(),
        );
        for (i, entrant) in entries.iter().enumerate() {
            put(
                &mut r,
                &format!("{LISTS}.{LIST}_0.entrant_{i}.{REFERENCE}"),
                entrant,
            );
        }
        put(
            &mut r,
            &format!("{ENTRANTS}._entrant_instancecount_"),
            &entrants.len().to_string(),
        );
        for (i, label) in entrants.iter().enumerate() {
            put(&mut r, &format!("{ENTRANTS}.entrant_{i}._metadata_"), label);
        }
        Gvdb::new(r)
    }

    fn set(db: &mut Gvdb, path: &str, value: &str) {
        db.set(path, value, Some(4)).unwrap();
    }

    fn found(db: &Gvdb) -> Vec<(String, String)> {
        missing(db, &Gvdb::default())
            .into_iter()
            .map(|m| (m.list, m.reference.entrant))
            .collect()
    }

    #[test]
    fn names_the_entrant_no_row_has() {
        assert!(found(&self::db(&["norris"], &["norris", ""])).is_empty());
        let db = db(&["norris"], &["norris", "dm_208"]);
        assert_eq!(
            missing(&db, &Gvdb::default()),
            [Missing {
                list: "grid".into(),
                reference: Dangling {
                    entrant: "dm_208".into(),
                    path: format!("{LISTS}.{LIST}_0.entrant_1.{REFERENCE}"),
                },
            }]
        );
    }

    #[test]
    fn a_row_past_the_count_is_no_row_and_an_entry_past_it_is_not_read() {
        let mut db = db(&["norris", "piastri"], &["norris", "piastri"]);
        assert!(found(&db).is_empty());
        set(&mut db, &format!("{ENTRANTS}._entrant_instancecount_"), "1");
        assert_eq!(found(&db), [("grid".into(), "piastri".into())]);
        set(&mut db, &format!("{LISTS}.{LIST}_0._entrant_instancecount_"), "1");
        assert!(found(&db).is_empty());
    }

    #[test]
    fn an_entry_with_every_field_of_its_own_is_not_looked_up() {
        let mut db = db(&["norris"], &["dm_208"]);
        for field in FIELDS {
            assert_eq!(found(&db).len(), 1, "{field}");
            set(&mut db, &format!("{LISTS}.{LIST}_0.entrant_0.{field}"), "x");
        }
        assert!(found(&db).is_empty());
    }

    #[test]
    fn only_the_lists_the_game_reads_at_start_up_count() {
        let mut db = db(&["norris"], &["norris"]);
        let spare = format!("{LISTS}.{LIST}_1");
        set(&mut db, &format!("{spare}._entrant_instancecount_"), "1");
        set(&mut db, &format!("{spare}.entrant_0.{REFERENCE}"), "dm_208");
        assert!(found(&db).is_empty(), "no content set offers it");
        let mut referred = db.clone();
        set(
            &mut referred,
            &format!("{LISTS}.{LIST}_0.entrant_list_references"),
            "spare,grid",
        );
        assert_eq!(found(&referred), [("spare".into(), "dm_208".into())]);
        set(&mut db, &format!("{spare}.available"), "True");
        assert_eq!(found(&db), [("spare".into(), "dm_208".into())]);
    }

    #[test]
    fn follows_an_entrant_that_names_another() {
        let mut db = db(&["norris", "lando"], &["norris"]);
        set(&mut db, &format!("{ENTRANTS}.entrant_0.{REFERENCE}"), "lando");
        assert!(found(&db).is_empty());
        set(&mut db, &format!("{ENTRANTS}.entrant_1.{REFERENCE}"), "norris");
        assert!(found(&db).is_empty(), "a circle ends");
        set(&mut db, &format!("{ENTRANTS}.entrant_1.{REFERENCE}"), "dm_208");
        assert_eq!(found(&db), [("grid".into(), "dm_208".into())]);
    }

    #[test]
    fn what_the_games_own_database_has_is_left_out() {
        let stock = db(&["norris"], &["norris", "gone"]);
        assert!(missing(&stock, &stock).is_empty());
        let changed = db(&["norris"], &["dm_208", "gone"]);
        let found = missing(&changed, &stock);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].reference.entrant, "dm_208");
    }
}
