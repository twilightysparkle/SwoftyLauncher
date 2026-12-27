//! The rows addons add to the game's driver pools, when a later addon sets a pool's row count.
//!
//! An addon that takes a driver out of a pool sets the count that fits the pool as the game ships it. After another
//! addon added rows, that count hides all of them. [`Planner::keep_rows`] reads the count as if the other addons' rows
//! weren't there: it takes out the rows the count hides then, and moves the rows after them down in order. Only values
//! move, so no stock record is removed. In a grid the count is the number of cars, so it stays as it was set there, and
//! so does the count of a pool the addon gave another name. `SWOFTY_KEEP_LIST_ROWS=0` leaves every count as it was set.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use swofty_formats::gvdb::{Gvdb, instance_count_path};
use swofty_formats::hash::fnv1a64;

use crate::asset::Origin;
use crate::game_db::entrant_lists::{MAX_ENTRANTS, entrant_names};
use crate::ops::{FieldNames, row_keys};

use super::Planner;

const OFF_ENV: &str = "SWOFTY_KEEP_LIST_ROWS";
const LIST: &str = "entrants.entrant_lists.entrant_list_";
const ROW: &str = "entrant";
const POOL: &str = "_driver_pool";

pub(crate) fn off() -> bool {
    std::env::var(OFF_ENV).is_ok_and(|v| v.trim() == "0")
}

/// A driver pool before an addon's ops: its label, its row count, and the addon that added each row another addon added.
pub(super) struct Before {
    label: String,
    count: usize,
    others: BTreeMap<usize, String>,
}

/// The list and the row number of an entrant list's row.
fn list_row(path: &str) -> Option<(&str, usize)> {
    let (list, row) = path.rsplit_once(".entrant_")?;
    list.strip_prefix(LIST)?.parse::<usize>().ok()?;
    Some((list, row.parse().ok()?))
}

fn label(db: &Gvdb, list: &str) -> Option<String> {
    db.get_text(&format!("{list}._metadata_"))
}

fn count(db: &Gvdb, list: &str) -> Option<usize> {
    let text = db.get_text(&instance_count_path(list, ROW))?;
    text.trim().parse().ok().filter(|n| *n <= MAX_ENTRANTS)
}

impl Planner<'_> {
    /// The driver pools that hold rows of addons other than `addon`.
    pub(super) fn pools_with_added_rows(&self, db: &Gvdb, addon: &str) -> BTreeMap<String, Before> {
        let mut lists: BTreeMap<String, BTreeMap<usize, String>> = BTreeMap::new();
        if !self.keep_list_rows {
            return BTreeMap::new();
        }
        for copy in &self.copies {
            if let Some((list, row)) = list_row(&copy.row) {
                let rows = lists.entry(list.to_owned()).or_default();
                rows.insert(row, copy.addon.clone());
            }
        }
        lists
            .into_iter()
            .filter_map(|(list, mut others)| {
                let label = label(db, &list).filter(|l| l.ends_with(POOL))?;
                let count = count(db, &list)?;
                others.retain(|row, by| *row < count && by.as_str() != addon);
                (!others.is_empty()).then_some((list, Before { label, count, others }))
            })
            .collect()
    }

    /// Keeps the rows of other addons that `origin`'s ops hid by lowering the count of a pool in `before`. Of those rows,
    /// and of the ones an earlier addon's count would have hidden, it takes out the ones whose entrant has no row any
    /// more: the game reads that name without a check.
    pub(super) fn keep_rows(
        &mut self,
        db: &mut Gvdb,
        origin: &Origin,
        before: BTreeMap<String, Before>,
        names: &dyn FieldNames,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        for (list, pool) in before {
            let Before {
                label: name,
                count: had,
                mut others,
            } = pool;
            let Some(set) = count(db, &list).filter(|_| label(db, &list).as_ref() == Some(&name)) else {
                continue;
            };
            let lowered = set < had;
            if !lowered && !self.kept_pools.contains(&list) {
                continue;
            }
            let own: BTreeSet<usize> = self
                .copies
                .iter()
                .filter(|c| c.addon == origin.addon)
                .filter_map(|c| list_row(&c.row).filter(|(l, _)| *l == list))
                .map(|(_, row)| row)
                .collect();
            others.retain(|row, _| !own.contains(row));
            let end = own.last().map_or(0, |last| last + 1).max(had).max(set);
            let mut cut: BTreeSet<usize> = (0..end)
                .filter(|row| !others.contains_key(row))
                .skip(set)
                .collect();
            let hidden = cut.len();
            let entrants = entrant_names(db);
            others.retain(|row, _| {
                let named = db.get_text(&format!("{list}.{ROW}_{row}.entrant_reference"));
                let gone = named.is_some_and(|e| !e.is_empty() && !entrants.contains(&e));
                if gone {
                    cut.insert(*row);
                }
                !gone
            });
            let nameless = cut.len() - hidden;
            if !lowered && nameless == 0 {
                continue;
            }
            let by = self.name(&origin.addon).to_owned();
            let left: Vec<usize> = (0..end).filter(|row| !cut.contains(row)).collect();
            if !self.move_rows(db, &list, &cut, &left, end, names) {
                if lowered {
                    lines.push(format!(
                        "{by}: sets the row count of {name} to {set}, which hides rows other addons added; the build can't move them, because the list's rows don't all have the same fields"
                    ));
                }
                continue;
            }
            let key = fnv1a64(instance_count_path(&list, ROW));
            let now = left.len().to_string();
            if let Some((_, value)) = db.records.value_mut(key) {
                *value = now.clone().into_bytes();
            }
            if let Some((_, r)) = self.rewrites.iter_mut().rev().find(|(_, r)| r.key == key) {
                r.now = Some(now);
            }
            self.kept_pools.insert(list);
            let mut kept: BTreeMap<&str, usize> = BTreeMap::new();
            for addon in others.values() {
                *kept.entry(self.name(addon)).or_default() += 1;
            }
            let kept: Vec<String> = kept.iter().map(|(name, n)| format!("{n} of {name}")).collect();
            let mut line = match lowered {
                true => format!("{by}: sets the row count of {name} to {set}"),
                false => format!("{by}: takes away entrants that rows of {name} use"),
            };
            if hidden > 0 {
                line += &format!("; the build takes out {hidden} row(s)");
            }
            if nameless > 0 {
                line += &format!(
                    "; the build takes out {nameless} added row(s) whose entrant has no row any more"
                );
            }
            if !kept.is_empty() {
                line += &format!(
                    "; the build keeps the rows other addons added ({})",
                    kept.join(", ")
                );
            }
            lines.push(format!("{line}; the count is {}", left.len()));
        }
        lines
    }

    // Moves the values of the rows `left` down over the rows `cut` of a list of `end` rows, and takes the added rows
    // past the last one out. False, with nothing changed, when the rows that move don't all have the same fields.
    fn move_rows(
        &mut self,
        db: &mut Gvdb,
        list: &str,
        cut: &BTreeSet<usize>,
        left: &[usize],
        end: usize,
        names: &dyn FieldNames,
    ) -> bool {
        let Some(&first) = cut.first() else {
            return true;
        };
        let path = |row: usize| format!("{list}.{ROW}_{row}");
        let rows: Vec<String> = (first..end).map(path).collect();
        let keys = row_keys(db, names, &rows);
        let fields = &keys[0];
        if fields.is_empty() || keys.iter().any(|k| k != fields) {
            return false;
        }
        let key = |row: usize, field: &str| fnv1a64(format!("{}.{field}", path(row)));
        let mut to_key = HashMap::new();
        let mut values = Vec::new();
        for (to, &from) in left.iter().enumerate().filter(|(to, from)| to != *from) {
            for field in fields {
                let r = db.records.position(key(from, field)).map(|at| &db.records[at]);
                let r = r.expect("row_keys found it");
                values.push((key(to, field), r.tag, r.value.clone()));
                to_key.insert(key(from, field), key(to, field));
            }
        }
        for (key, tag, value) in values {
            let r = db.records.value_mut(key).expect("every row has the same fields");
            (*r.0, *r.1) = (tag, value);
        }
        // Left there, a row past the count would come back when a later addon adds a row.
        for key in (left.len()..end).flat_map(|row| fields.iter().map(move |f| key(row, f))) {
            if !names.stock(key)
                && let Some(at) = db.records.position(key)
            {
                db.records.remove(at);
            }
        }
        let gone: HashSet<u64> = cut
            .iter()
            .flat_map(|&row| fields.iter().map(move |f| key(row, f)))
            .collect();
        self.rewrites.retain_mut(|(_, r)| {
            if let Some(&to) = to_key.get(&r.key) {
                r.key = to;
                return true;
            }
            !gone.contains(&r.key)
        });
        let to_row: HashMap<usize, usize> = left.iter().enumerate().map(|(to, &from)| (from, to)).collect();
        self.copies.retain_mut(|copy| {
            let Some(row) = list_row(&copy.row).filter(|(l, _)| *l == list).map(|(_, r)| r) else {
                return true;
            };
            let to = to_row.get(&row);
            if let Some(&to) = to {
                copy.row = path(to);
            }
            to.is_some()
        });
        true
    }
}
