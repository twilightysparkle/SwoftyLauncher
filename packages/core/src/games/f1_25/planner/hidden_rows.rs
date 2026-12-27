use std::collections::BTreeMap;

use swofty_formats::gvdb::{Gvdb, instance_count_path};
use swofty_formats::hash::fnv1a64;

use crate::addons::builtin::CORE_ID;
use crate::asset::Origin;

use super::{Planner, Target, hidden_rows_line, stat_row};

impl Planner<'_> {
    /// Finds the rows that addons added and the count another addon set later hides: the game reads no row past a
    /// table's count. Each pair of addons is a conflict on the count's record, and gives a warning. `db` is the
    /// database after every addon's ops, and stays as it is.
    ///
    /// Only rows an `add-row` added are looked at, and only the count they are under themselves.
    pub(super) fn hidden_rows(&mut self, db: &Gvdb) -> Vec<String> {
        let mut tables: BTreeMap<(&str, &str), Vec<(usize, &str)>> = BTreeMap::new();
        for copy in &self.copies {
            let Some((row, i)) = copy.row.rsplit_once('_') else {
                continue;
            };
            if let (Some(table), Ok(i)) = (row.rsplit_once('.'), i.parse::<usize>()) {
                tables.entry(table).or_default().push((i, copy.addon.as_str()));
            }
        }
        let number = |v: Option<&str>| v.and_then(|v| v.trim().parse::<usize>().ok());
        let mut hidden: BTreeMap<(String, usize, String), usize> = BTreeMap::new();
        for ((container, row), added) in tables {
            let path = instance_count_path(container, row);
            let Some(count) = number(db.get_text(&path).as_deref()) else {
                continue;
            };
            let key = fnv1a64(&path);
            for (i, addon) in added.into_iter().filter(|(i, _)| *i >= count) {
                let cut = self.rewrites.iter().rev().find(|(_, r)| {
                    r.key == key
                        && number(r.now.as_deref()).is_some_and(|now| now <= i)
                        && number(r.was.as_deref()).is_some_and(|was| was > i)
                });
                if let Some((rank, _)) = cut
                    && self.ranks[*rank].addon != addon
                {
                    let table = format!("{container}.{row}");
                    *hidden.entry((table, *rank, addon.to_owned())).or_default() += 1;
                }
            }
        }
        let mut lines = Vec::new();
        for ((table, rank, addon), rows) in hidden {
            let (container, row) = table.rsplit_once('.').expect("joined above");
            let path = instance_count_path(container, row);
            let label = db.get_text(&format!("{container}._metadata_"));
            let count = db.get_text(&path).unwrap_or_default();
            let by = self.ranks[rank].clone();
            lines.push(hidden_rows_line(
                self.name(&by.addon),
                self.name(&addon),
                &table,
                label.as_deref(),
                count.trim(),
                rows,
                // The core is always on and loads first.
                by.addon != CORE_ID && addon != CORE_ID,
            ));
            let key = fnv1a64(&path);
            let name = match label {
                Some(l) => format!("{}[_metadata_={l}]._{row}_instancecount_", stat_row(container)),
                None => path,
            };
            self.planned.record_names.entry(key).or_insert(name);
            let target = Target::Record(key);
            let lost = Origin { addon, item: None };
            // An addon after `by` may have set the count again: the conflict's winner stays the last one.
            let winner = self
                .last_writer(std::slice::from_ref(&target))
                .cloned()
                .unwrap_or(by);
            if winner != lost {
                self.overrides(&target, &winner, vec![lost]);
            }
        }
        lines
    }
}
