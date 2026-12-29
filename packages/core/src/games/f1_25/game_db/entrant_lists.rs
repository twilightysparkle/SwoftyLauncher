use std::collections::{BTreeSet, HashSet};

use swofty_formats::gvdb::{Gvdb, Record, instance_count_path};
use swofty_formats::hash::fnv1a64;

use crate::ops::{DbOp, DbOps, FieldNames, record_key, row_keys};

const TABLE: &str = "entrants.entrant_lists";
const ROW: &str = "entrant_list";
const SETUP_MODES: &str = "entrants.entrant_setup_modes";
const SCOPES: [&str; 3] = [TABLE, SETUP_MODES, "content_sets"];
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

/// The rows of the game's entrant lists as they were before one addon's database ops.
pub struct StockRows {
    count: usize,
    count_record: Option<Record>,
    rows: Vec<StockRow>,
}

struct StockRow {
    index: usize,
    path: String,
    name: String,
    records: Vec<(String, Record)>,
}

/// What [`StockLists::leave_out`] undid of one addon's database ops.
#[derive(Default)]
pub struct LeftOut {
    /// The entrant lists whose changes were left out.
    pub lists: BTreeSet<String>,
    /// The records that are as they were before the addon.
    pub keys: HashSet<u64>,
    /// The paths of the list rows that are as they were before the addon.
    pub rows: Vec<String>,
}

impl LeftOut {
    fn put_back(&mut self, db: &mut Gvdb, record: &Record) {
        match db.records.value_mut(record.key) {
            Some((tag, value)) => (*tag, *value) = (record.tag, record.value.clone()),
            None => db.records.push(record.clone()),
        }
        self.keys.insert(record.key);
    }
}

// Every record `db` holds under each of `paths`, by its path below the row.
fn under(db: &mut Gvdb, names: &dyn FieldNames, paths: &[String]) -> Vec<BTreeSet<String>> {
    let mut keys = row_keys(db, names, paths);
    for (path, keys) in paths.iter().zip(&mut keys) {
        for field in ["_metadata_", "stat_id"] {
            if db.get(&format!("{path}.{field}")).is_some() {
                keys.insert(field.to_owned());
            }
        }
    }
    keys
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

    /// The rows of `db` that are named as one of the game's lists, to [`StockLists::leave_out`] an addon's changes.
    pub fn rows(&self, db: &mut Gvdb, names: &dyn FieldNames) -> StockRows {
        let found: Vec<(usize, String)> = (0..count(db, TABLE, ROW).min(MAX_ROWS))
            .filter_map(|i| Some((i, name(db, i).filter(|n| self.names.contains(n))?)))
            .collect();
        let paths: Vec<String> = found.iter().map(|(i, _)| format!("{TABLE}.{ROW}_{i}")).collect();
        let keys = under(db, names, &paths);
        let rows = found
            .into_iter()
            .zip(paths)
            .zip(keys)
            .map(|(((index, name), path), keys)| StockRow {
                records: keys
                    .into_iter()
                    .filter_map(|k| {
                        let record = db.get(&format!("{path}.{k}"))?.clone();
                        Some((k, record))
                    })
                    .collect(),
                index,
                path,
                name,
            })
            .collect();
        StockRows {
            count: count(db, TABLE, ROW),
            count_record: db.get(&instance_count_path(TABLE, ROW)).cloned(),
            rows,
        }
    }

    /// When an addon's ops leave a stock list without a row of its name, puts back each stock row they renamed or
    /// removed, with everything under it; rows that only moved stay as the addon has them. Content sets get back the
    /// stock names taken out of them, entrant setup modes those of the rows put back, or all of theirs when the
    /// addon left them no list, and both lose the names no list has. The lists and references the addon added stay.
    pub fn leave_out(
        &self,
        db: &mut Gvdb,
        names: &dyn FieldNames,
        before: &Before,
        stock: StockRows,
    ) -> LeftOut {
        let mut out = LeftOut::default();
        let had = count(db, TABLE, ROW);
        let listed: HashSet<String> = (0..had).filter_map(|i| name(db, i)).collect();
        let gone = stock.rows.iter().any(|r| !listed.contains(&r.name));
        let changed: Vec<&StockRow> = stock
            .rows
            .iter()
            .filter(|r| gone && (r.index >= had || name(db, r.index).as_ref() != Some(&r.name)))
            .collect();
        let paths: Vec<String> = changed.iter().map(|r| r.path.clone()).collect();
        let now = under(db, names, &paths);
        for (row, now) in changed.iter().zip(now) {
            let was: HashSet<&str> = row.records.iter().map(|(k, _)| k.as_str()).collect();
            for added in now.iter().filter(|k| !was.contains(k.as_str())) {
                let path = format!("{}.{added}", row.path);
                if db.remove(&path).is_some() {
                    out.keys.insert(fnv1a64(&path));
                }
            }
            for (_, record) in &row.records {
                out.put_back(db, record);
            }
            out.lists.insert(row.name.clone());
            out.rows.push(row.path.clone());
        }
        if changed.iter().any(|r| r.index >= had)
            && had < stock.count
            && let Some(record) = &stock.count_record
        {
            out.put_back(db, record);
        }
        let listed: HashSet<String> = (0..count(db, TABLE, ROW)).filter_map(|i| name(db, i)).collect();
        let put_back = out.lists.clone();
        for (path, was) in self.refs.iter().zip(&before.refs) {
            let (Some(was), Some(now)) = (was, text(db, path).map(|v| items(&v))) else {
                continue;
            };
            let setup_mode = path.starts_with(SETUP_MODES);
            // A mode that points at no list any more would be left empty.
            let emptied = !now.iter().any(|l| listed.contains(l));
            let narrow = setup_mode && !emptied;
            let lost: Vec<&String> = was
                .iter()
                .filter(|l| !now.contains(l) && self.names.contains(*l) && listed.contains(*l))
                .filter(|l| !narrow || put_back.contains(*l))
                .collect();
            let dead = now.iter().any(|l| !was.contains(l) && !listed.contains(l));
            if lost.is_empty() && !(dead && !out.rows.is_empty()) {
                continue;
            }
            let mut merged = was.clone();
            merged.retain(|l| now.contains(l) || lost.contains(&l) || !narrow && listed.contains(l));
            merged.extend(now.into_iter().filter(|l| !was.contains(l) && listed.contains(l)));
            out.lists.extend(lost.into_iter().cloned());
            if let Some((_, value)) = db.records.value_mut(fnv1a64(path)) {
                *value = merged.join(",").into_bytes();
                if merged == *was {
                    out.keys.insert(fnv1a64(path));
                }
            }
        }
        out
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
