use std::collections::{BTreeSet, HashSet};

use swofty_formats::gvdb::{Gvdb, instance_count_path};
use swofty_formats::hash::fnv1a64;

use crate::ops::{DbOp, DbOps, record_key};

const TABLE: &str = "entrants.entrant_lists";
const ROW: &str = "entrant_list";
const SCOPES: [&str; 3] = [TABLE, "entrants.entrant_setup_modes", "content_sets"];
const MAX_ROWS: usize = 256;
/// More entrants than any database has: a mod can write any count.
pub const MAX_ENTRANTS: usize = 65536;

/// The game's entrant lists and the fields that name them, from the stock database.
pub struct StockLists {
    names: HashSet<String>,
    refs: Vec<String>,
    watched: HashSet<u64>,
}

/// The entrant lists before one addon's database ops.
pub struct Before {
    count: usize,
    names: HashSet<String>,
    refs: Vec<Option<Vec<String>>>,
}

fn text(db: &Gvdb, path: &str) -> Option<String> {
    db.get(path).map(|r| r.text().into_owned())
}

fn count(db: &Gvdb, container: &str, row: &str) -> usize {
    text(db, &instance_count_path(container, row))
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}

fn name(db: &Gvdb, i: usize) -> Option<String> {
    text(db, &format!("{TABLE}.{ROW}_{i}._metadata_"))
}

fn items(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(String::from)
        .collect()
}

fn in_scope(path: &str) -> bool {
    SCOPES.iter().any(|s| path.starts_with(s))
}

/// The entrants table, whose rows line-ups name by label.
pub const ENTRANTS: &str = "entrants.entrant_lists.entrants";

/// An `entrant_reference` that names an entrant no row of the entrants table has. The game reads it without a check
/// and crashes before the main menu.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Dangling {
    pub entrant: String,
    /// The path of the reference's record.
    pub path: String,
}

/// The labels of the entrants table's rows below its count.
pub fn entrant_names(db: &Gvdb) -> HashSet<String> {
    let rows = count(db, ENTRANTS, "entrant").min(MAX_ENTRANTS);
    (0..rows)
        .filter_map(|i| text(db, &format!("{ENTRANTS}.entrant_{i}._metadata_")))
        .collect()
}

/// The references of the line-ups and of the entrants table, below each table's count, to entrants no row has.
pub fn dangling(db: &Gvdb) -> BTreeSet<Dangling> {
    let entrants = |table: &str| count(db, table, "entrant").min(MAX_ENTRANTS);
    let rows = entrants(ENTRANTS);
    let known = entrant_names(db);
    let lists = (0..count(db, TABLE, ROW).min(MAX_ROWS)).map(|i| format!("{TABLE}.{ROW}_{i}"));
    lists
        .map(|list| (entrants(&list), list))
        .chain([(rows, ENTRANTS.to_owned())])
        .flat_map(|(n, table)| (0..n).map(move |i| format!("{table}.entrant_{i}.entrant_reference")))
        .filter_map(|path| {
            let entrant = text(db, &path)?;
            Some(Dangling { entrant, path })
        })
        .filter(|d| !d.entrant.is_empty() && !known.contains(&d.entrant))
        .collect()
}

impl StockLists {
    pub fn new(stock: &Gvdb) -> Self {
        let names = (0..count(stock, TABLE, ROW))
            .filter_map(|i| name(stock, i))
            .collect();
        let mut refs = Vec::new();
        for i in 0..count(stock, "content_sets", "content_set") {
            let set = format!("content_sets.content_set_{i}");
            for j in 0..count(stock, &set, "available_entrant_lists") {
                refs.push(format!("{set}.available_entrant_lists_{j}.entrant_lists"));
            }
        }
        for i in 0..count(stock, "entrants.entrant_setup_modes", "entrant_setup_mode") {
            for field in ["entrant_lists", "selectable_entrant_lists"] {
                refs.push(format!(
                    "entrants.entrant_setup_modes.entrant_setup_mode_{i}.{field}"
                ));
            }
        }
        refs.retain(|p| stock.get(p).is_some());
        let mut watched: HashSet<u64> = refs.iter().map(fnv1a64).collect();
        watched.insert(fnv1a64(instance_count_path(TABLE, ROW)));
        for i in 0..MAX_ROWS {
            for field in ["_metadata_", "stat_id"] {
                watched.insert(fnv1a64(format!("{TABLE}.{ROW}_{i}.{field}")));
            }
        }
        Self { names, refs, watched }
    }

    /// Whether `ops` can rename, remove or stop naming an entrant list.
    pub fn touched(&self, ops: &DbOps) -> bool {
        let key = |k: &str| match k.contains('[') {
            true => in_scope(k),
            false => record_key(k).is_ok_and(|k| self.watched.contains(&k)),
        };
        ops.ops.iter().any(|op| match op {
            DbOp::PutRecord { key: k, .. } | DbOp::RemoveRecord { key: k, .. } => key(k),
            DbOp::Set { select, .. } | DbOp::ListAppend { select, .. } | DbOp::ListRemove { select, .. } => {
                in_scope(select)
            }
            DbOp::AddRow { .. } | DbOp::RemoveRow { .. } | DbOp::VirtualList { .. } => false,
        })
    }

    pub fn before(&self, db: &Gvdb) -> Before {
        let count = count(db, TABLE, ROW);
        Before {
            count,
            names: (0..count).filter_map(|i| name(db, i)).collect(),
            refs: self.refs.iter().map(|p| text(db, p).map(|v| items(&v))).collect(),
        }
    }

    /// The game's entrant lists one addon's ops renamed or removed, the rows a count it lowered hides
    /// and the list names it took out of content sets and entrant setup modes. `db` is left as the addon made it.
    pub fn missing(&self, db: &Gvdb, before: &Before) -> Vec<String> {
        let had = count(db, TABLE, ROW);
        let shown: HashSet<String> = (0..had).filter_map(|i| name(db, i)).collect();
        let n = had.max(before.count);
        let names: HashSet<String> = (0..n).filter_map(|i| name(db, i)).collect();
        let mut gone: BTreeSet<String> = before
            .names
            .iter()
            .filter(|l| self.names.contains(*l) && !shown.contains(*l))
            .cloned()
            .collect();
        for (path, was) in self.refs.iter().zip(&before.refs) {
            let (Some(was), Some(now)) = (was, db.get(path)) else {
                continue;
            };
            let now = items(&now.text());
            gone.extend(
                was.iter()
                    .filter(|l| !now.contains(l) && self.names.contains(*l) && names.contains(*l))
                    .cloned(),
            );
        }
        gone.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(path: &str, tag: u8, value: &str) -> swofty_formats::gvdb::Record {
        swofty_formats::gvdb::Record::new(path, tag, value)
    }

    fn stock() -> Gvdb {
        let mut records = vec![
            rec("entrants.entrant_lists._entrant_list_instancecount_", 0, "3"),
            rec("content_sets._content_set_instancecount_", 0, "1"),
            rec(
                "content_sets.content_set_0._available_entrant_lists_instancecount_",
                0,
                "1",
            ),
            rec(
                "content_sets.content_set_0.available_entrant_lists_0.entrant_lists",
                13,
                "f1_2026,f2_2025,f2_2026",
            ),
            rec(
                "entrants.entrant_setup_modes._entrant_setup_mode_instancecount_",
                0,
                "1",
            ),
            rec(
                "entrants.entrant_setup_modes.entrant_setup_mode_0.entrant_lists",
                13,
                "f2_2025,f2_2026",
            ),
        ];
        for (i, (name, id)) in [("f1_2026", "67"), ("f2_2026", "104"), ("f2_2025", "95")]
            .into_iter()
            .enumerate()
        {
            let row = format!("entrants.entrant_lists.entrant_list_{i}");
            records.push(rec(&format!("{row}._metadata_"), 4, name));
            records.push(rec(&format!("{row}.stat_id"), 0, id));
            records.push(rec(&format!("{row}.available"), 4, "False"));
        }
        Gvdb::new(records)
    }

    fn get(db: &Gvdb, path: &str) -> Option<String> {
        db.get_text(path)
    }

    #[test]
    fn reports_a_list_an_older_database_renamed_and_leaves_the_database() {
        let stock = stock();
        let lists = StockLists::new(&stock);
        let mut db = stock.clone();
        let before = lists.before(&db);
        db.set(
            "entrants.entrant_lists.entrant_list_1._metadata_",
            "f2_2025",
            None,
        )
        .unwrap();
        db.set("entrants.entrant_lists.entrant_list_1.stat_id", "95", None)
            .unwrap();
        db.set("entrants.entrant_lists._entrant_list_instancecount_", "2", None)
            .unwrap();
        db.set(
            "content_sets.content_set_0.available_entrant_lists_0.entrant_lists",
            "f1_2026,f2_2025",
            None,
        )
        .unwrap();
        let want = db.clone();
        assert_eq!(lists.missing(&db, &before), ["f2_2026"]);
        assert_eq!(db.to_bytes(), want.to_bytes());
        assert_eq!(
            get(&db, "entrants.entrant_lists._entrant_list_instancecount_").as_deref(),
            Some("2")
        );
    }

    #[test]
    fn reports_a_list_taken_out_of_a_setup_mode() {
        let stock = stock();
        let lists = StockLists::new(&stock);
        let mut db = stock.clone();
        let before = lists.before(&db);
        db.set(
            "entrants.entrant_setup_modes.entrant_setup_mode_0.entrant_lists",
            "f2_2025",
            None,
        )
        .unwrap();
        assert_eq!(lists.missing(&db, &before), ["f2_2026"]);
    }

    #[test]
    fn reports_a_list_a_lowered_count_hides() {
        let stock = stock();
        let lists = StockLists::new(&stock);
        let mut db = stock.clone();
        let before = lists.before(&db);
        db.set("entrants.entrant_lists._entrant_list_instancecount_", "2", None)
            .unwrap();
        assert_eq!(lists.missing(&db, &before), ["f2_2025"]);
    }

    #[test]
    fn leaves_changes_that_keep_every_list() {
        let stock = stock();
        let lists = StockLists::new(&stock);
        let mut db = stock.clone();
        let before = lists.before(&db);
        db.set("entrants.entrant_lists.entrant_list_1.available", "True", None)
            .unwrap();
        db.set(
            "entrants.entrant_setup_modes.entrant_setup_mode_0.entrant_lists",
            "f2_2026,f2_2025,f1_2026",
            None,
        )
        .unwrap();
        assert!(lists.missing(&db, &before).is_empty());
    }

    #[test]
    fn names_the_entrants_no_row_has() {
        let mut records = vec![
            rec("entrants.entrant_lists._entrant_list_instancecount_", 0, "1"),
            rec(
                "entrants.entrant_lists.entrant_list_0._entrant_instancecount_",
                0,
                "2",
            ),
            rec("entrants.entrant_lists.entrants._entrant_instancecount_", 0, "2"),
            rec(
                "entrants.entrant_lists.entrants.entrant_0._metadata_",
                4,
                "norris",
            ),
            rec(
                "entrants.entrant_lists.entrants.entrant_1._metadata_",
                4,
                "piastri",
            ),
        ];
        for (i, name) in ["norris", "piastri", "hidden_by_the_count"]
            .into_iter()
            .enumerate()
        {
            records.push(rec(
                &format!("entrants.entrant_lists.entrant_list_0.entrant_{i}.entrant_reference"),
                4,
                name,
            ));
        }
        let mut db = Gvdb::new(records);
        assert!(dangling(&db).is_empty());
        db.set(
            "entrants.entrant_lists.entrants.entrant_1._metadata_",
            "old_name",
            None,
        )
        .unwrap();
        let path = "entrants.entrant_lists.entrant_list_0.entrant_1.entrant_reference".to_owned();
        let entrant = "piastri".to_owned();
        assert_eq!(dangling(&db), BTreeSet::from([Dangling { entrant, path }]));
    }

    #[test]
    fn reads_the_first_record_of_a_key_as_the_ops_do() {
        let stock = stock();
        let lists = StockLists::new(&stock);
        let mut db = stock.clone();
        let before = lists.before(&db);
        let modes = "entrants.entrant_setup_modes.entrant_setup_mode_0.entrant_lists";
        db.records.push(rec(modes, 13, "f2_2025"));
        assert!(
            lists.missing(&db, &before).is_empty(),
            "a later record of the key is not read"
        );
        db.set(modes, "f2_2025", None).unwrap();
        assert_eq!(lists.missing(&db, &before), ["f2_2026"]);
    }
}
