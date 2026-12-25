//! The stat ids of the allocation and mandatory tyre presets.
//!
//! The game keeps both tables in one array of N entries, N the rows of the two together, and puts each
//! preset at its `stat_id` with no bounds check. The stock ids are 0 to 13 across both tables. Two presets
//! with one id leave the game one of them: a mandatory preset on a `*_monaco` allocation's id takes the
//! dry sets from every car there. So after every addon's ops ran, [`settle`] numbers the added rows of both
//! tables so the ids are 0 to N-1, each once. Tracks name presets by label, and nothing keeps the ids from
//! one build to the next: a removed addon leaves no gap.

use std::collections::BTreeSet;

use swofty_formats::gvdb::Gvdb;

use crate::ops::TYRE_PRESET_TABLES;

const ROW: &str = "TyresPerSessionPreset";

/// Whether [`settle`] numbers the rows of `table_row` (`<table>.<row>`).
pub fn numbers(table_row: &str) -> bool {
    table_row
        .rsplit_once('.')
        .is_some_and(|(table, row)| row == ROW && TYRE_PRESET_TABLES.contains(&table))
}

/// Numbers the preset rows `db` has and `shipped` lacks: a row keeps an id below N that no stock row and
/// no added row before it holds (allocations first), and the others take the lowest free ones. Returns a
/// line for each row whose id changed; a database with no added preset is left as it is.
pub fn settle(db: &mut Gvdb, shipped: &Gvdb) -> Vec<String> {
    let tables = TYRE_PRESET_TABLES.map(|table| {
        let count = |db: &Gvdb| db.instance_count(table, ROW).unwrap_or(0);
        (table, count(shipped), count(db))
    });
    if tables.iter().all(|(_, stock, now)| now <= stock) {
        return Vec::new();
    }
    let total: usize = tables.iter().map(|(_, _, now)| now).sum();
    let id = |db: &Gvdb, row: &str| {
        db.get_text(&format!("{row}.stat_id"))
            .and_then(|v| v.trim().parse::<usize>().ok())
    };
    let mut used = BTreeSet::new();
    let mut added = Vec::new();
    for (table, stock, now) in tables {
        for i in 0..now {
            let row = format!("{table}.{ROW}_{i}");
            match i < stock {
                true => used.extend(id(db, &row)),
                false => added.push(row),
            }
        }
    }
    let moving: Vec<(String, usize)> = added
        .into_iter()
        .filter_map(|row| {
            let had = id(db, &row)?;
            (had >= total || !used.insert(had)).then_some((row, had))
        })
        .collect();
    let free: Vec<usize> = (0..total).filter(|n| !used.contains(n)).collect();
    moving
        .into_iter()
        .zip(free)
        .filter_map(|((row, had), new)| {
            db.set(&format!("{row}.stat_id"), new.to_string(), None).ok()?;
            let label = db.get_text(&format!("{row}._metadata_")).unwrap_or(row);
            Some(format!(
                "database: tyre preset {label}: stat_id {new}, not {had} (allocation and mandatory presets \
                 share the ids 0 to {})",
                total - 1
            ))
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashSet;

    use swofty_formats::gvdb::Record;

    use super::*;
    use crate::ops::{DbOps, apply_db_ops};

    const ALLOCATION: [usize; 12] = [1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13];
    const MANDATORY: [usize; 2] = [0, 7];

    pub(crate) fn stock() -> Gvdb {
        let mut records = Vec::new();
        for (table, ids) in TYRE_PRESET_TABLES
            .into_iter()
            .zip([&ALLOCATION[..], &MANDATORY[..]])
        {
            records.push(Record::new(
                &format!("{table}._{ROW}_instancecount_"),
                0,
                ids.len().to_string(),
            ));
            for (i, id) in ids.iter().enumerate() {
                let row = format!("{table}.{ROW}_{i}");
                records.push(Record::new(
                    &format!("{row}._metadata_"),
                    4,
                    format!("stock_{id}"),
                ));
                records.push(Record::new(&format!("{row}.stat_id"), 0, id.to_string()));
            }
        }
        Gvdb::new(records)
    }

    /// An `add-row` of the preset `label` to table `table` of [`TYRE_PRESET_TABLES`], with `stat_id` when
    /// the addon sets one.
    pub(crate) fn add(table: usize, label: &str, stat_id: Option<usize>) -> String {
        let from = [1, 0][table];
        let table = TYRE_PRESET_TABLES[table];
        let stat_id = stat_id.map_or_else(String::new, |id| format!(r#", "stat_id": "{id}""#));
        format!(
            r#"{{ "op": "add-row", "table": "{table}", "from": "{table}.{ROW}[_metadata_=stock_{from}]",
                  "set": {{ "_metadata_": "{label}"{stat_id} }} }}"#
        )
    }

    pub(crate) fn ops(ops: &[String]) -> String {
        let fields: Vec<String> = TYRE_PRESET_TABLES
            .iter()
            .map(|t| format!(r#""{t}.{ROW}": ["_metadata_", "stat_id"]"#))
            .collect();
        format!(
            r#"{{ "schema_version": 1, "fields": {{ {} }}, "ops": [{}] }}"#,
            fields.join(", "),
            ops.join(", ")
        )
    }

    fn built(adds: &[String]) -> (Gvdb, Vec<String>) {
        let mut db = stock();
        let names: HashSet<u64> = db.records.iter().map(|r| r.key).collect();
        let ops: DbOps = serde_json::from_str(&ops(adds)).unwrap();
        apply_db_ops(&mut db, &ops, &names).unwrap();
        let lines = settle(&mut db, &stock());
        (db, lines)
    }

    /// The label and id of each added preset, after checking that the ids are 0 to N-1.
    pub(crate) fn added(db: &Gvdb) -> Vec<(String, usize)> {
        let mut all = Vec::new();
        let mut added = Vec::new();
        for (table, stock) in TYRE_PRESET_TABLES.into_iter().zip([12, 2]) {
            for i in 0..db.instance_count(table, ROW).unwrap() {
                let row = format!("{table}.{ROW}_{i}");
                let id: usize = db.get_text(&format!("{row}.stat_id")).unwrap().parse().unwrap();
                all.push(id);
                if i >= stock {
                    added.push((db.get_text(&format!("{row}._metadata_")).unwrap(), id));
                }
            }
        }
        all.sort_unstable();
        assert_eq!(all, (0..all.len()).collect::<Vec<_>>());
        added
    }

    fn named(rows: &[(&str, usize)]) -> Vec<(String, usize)> {
        rows.iter().map(|(l, id)| (l.to_string(), *id)).collect()
    }

    fn f1_1990() -> Vec<String> {
        vec![
            add(0, "f1_1990_softer", Some(15)),
            add(0, "f1_1990", Some(14)),
            add(0, "f1_1990_harder", Some(16)),
            add(1, "f1_1990_mandatory", Some(8)),
        ]
    }

    #[test]
    fn a_mandatory_preset_takes_no_allocation_presets_id() {
        let (db, lines) = built(&[add(1, "nordschleife_null", None)]);
        assert_eq!(added(&db), named(&[("nordschleife_null", 14)]));
        assert_eq!(
            lines,
            [
                "database: tyre preset nordschleife_null: stat_id 14, not 0 (allocation and mandatory presets \
              share the ids 0 to 14)"
            ]
        );
    }

    #[test]
    fn a_set_id_on_the_other_tables_id_moves_and_automatic_rows_fill_the_rest() {
        let mut adds = vec![add(1, "nordschleife_null", None)];
        adds.extend(f1_1990());
        let (db, lines) = built(&adds);
        assert_eq!(
            added(&db),
            named(&[
                ("f1_1990_softer", 15),
                ("f1_1990", 14),
                ("f1_1990_harder", 16),
                ("nordschleife_null", 17),
                ("f1_1990_mandatory", 18),
            ])
        );
        assert_eq!(lines.len(), 2, "{lines:?}");
        let (db, _) = built(&f1_1990());
        assert_eq!(added(&db)[3], ("f1_1990_mandatory".to_owned(), 17));
    }

    #[test]
    fn two_addons_mandatory_presets_get_ids_of_their_own() {
        let (db, _) = built(&[
            add(1, "first", None),
            add(1, "second", None),
            add(0, "third", None),
        ]);
        assert_eq!(added(&db), named(&[("third", 14), ("first", 15), ("second", 16)]));
    }

    #[test]
    fn a_set_id_past_the_rows_moves_down() {
        let (db, _) = built(&[add(0, "far", Some(40))]);
        assert_eq!(added(&db), named(&[("far", 14)]));
    }

    #[test]
    fn stock_presets_are_left_alone() {
        let (db, lines) = built(&[]);
        assert!(lines.is_empty());
        assert_eq!(db.to_bytes(), stock().to_bytes());
    }
}
