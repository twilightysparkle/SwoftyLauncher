use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use swofty_formats::gvdb::{Gvdb, Record, instance_count_path};
use swofty_formats::hash::fnv1a64;

use crate::Result;
use crate::ops::stat_id_field;

use super::{ALIAS_TABLES, ALIASES_VERSION, Store, addon_of, pool};

/// `swofty/id_aliases.json`: for each of `teams`, `vehicles` and `drivers`, the ids added rows had
/// before (1.6.10 and 1.6.11 hashed ids, ids before 1.6.10) mapped to the id they have now. The core
/// reads it at StateLoadSession to load a save made under the earlier ids.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdAliases {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub tables: BTreeMap<String, BTreeMap<i64, i64>>,
}

impl IdAliases {
    pub fn is_empty(&self) -> bool {
        self.tables.values().all(BTreeMap::is_empty)
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let file = IdAliases {
            version: ALIASES_VERSION,
            tables: self.tables.clone(),
        };
        crate::write_json(path, &file)
    }

    /// Drops any alias whose old id is held by a live row in `db`: a row whose addon set its own
    /// `stat_id` (such as Driver Manager) is not tracked in `row-ids.json`, so an earlier row moved
    /// out of its way must not alias that live id onto the moved row.
    pub fn drop_live_ids(&mut self, db: &Gvdb) {
        let tables: Vec<(&str, &str, &str)> = ALIAS_TABLES
            .iter()
            .filter_map(|(full, name)| {
                self.tables.get(*name).filter(|t| !t.is_empty())?;
                let (table, row) = full.rsplit_once('.')?;
                Some((*name, table, row))
            })
            .collect();
        if tables.is_empty() {
            return;
        }
        let text = |found: &HashMap<u64, &Record>, path: &str| {
            found.get(&fnv1a64(path)).map(|r| r.text().trim().to_owned())
        };
        let count_path = |table: &str, row: &str| instance_count_path(table, row);
        let counted = db.get_keys(&tables.iter().map(|(_, t, r)| fnv1a64(count_path(t, r))).collect());
        let count = |table: &str, row: &str| {
            text(&counted, &count_path(table, row))
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0)
        };
        let id_path =
            |table: &str, row: &str, i: usize| format!("{table}.{row}_{i}.{}", stat_id_field(table, row));
        let ids = db.get_keys(
            &tables
                .iter()
                .flat_map(|&(_, t, r)| (0..count(t, r)).map(move |i| fnv1a64(id_path(t, r, i))))
                .collect(),
        );
        for (name, table, row) in tables {
            let live: HashSet<i64> = (0..count(table, row))
                .filter_map(|i| text(&ids, &id_path(table, row, i))?.parse::<i64>().ok())
                .collect();
            if let Some(map) = self.tables.get_mut(name) {
                map.retain(|old, _| !live.contains(old));
            }
        }
        self.tables.retain(|_, map| !map.is_empty());
    }
}

impl Store {
    fn pinned_in_build(&self, table: &str, id: i64) -> bool {
        self.pinned
            .get(pool(table))
            .and_then(|ids| ids.get(&id))
            .is_some_and(|record| self.building.is_empty() || self.building.contains(addon_of(record)))
    }

    /// The ids rows had before the ones they keep, by the tables saves hold them of; see [`IdAliases`].
    /// Only rows this build's database edits added give aliases: a kept row of an addon that now adds it
    /// through the core's registry has the id its registry record pins, not the one kept here. An old id
    /// a registry record of an addon in this build pins is a live row's id, so it maps nowhere; a record of an
    /// addon the build leaves out holds no row here and does not block the alias.
    pub fn id_aliases(&self) -> IdAliases {
        let mut out = IdAliases::default();
        let mut seen: HashMap<(&str, i64), Option<i64>> = HashMap::new();
        for (key, olds) in &self.aliases {
            if !self.building.is_empty() && !self.building.contains(addon_of(key)) {
                continue;
            }
            if !self.claimed.contains(key) {
                continue;
            }
            let Some(&now) = self.rows.get(key).filter(|_| !self.lent.contains_key(key)) else {
                continue;
            };
            let table = key.split('/').nth(1).unwrap_or_default();
            for &old in olds {
                if old == now
                    || self.by_id.get(table).is_some_and(|ids| ids.contains_key(&old))
                    || self.pinned_in_build(table, old)
                {
                    continue;
                }
                if self
                    .base_ids
                    .get(table)
                    .and_then(|ids| ids.get(&old))
                    .is_some_and(|holder| holder != key)
                {
                    continue;
                }
                match seen.entry((table, old)) {
                    std::collections::hash_map::Entry::Vacant(v) => {
                        v.insert(Some(now));
                    }
                    std::collections::hash_map::Entry::Occupied(mut o) => {
                        if o.get() != &Some(now) {
                            o.insert(None);
                        }
                    }
                }
            }
        }
        for ((table, old), now) in seen {
            let (Some(now), Some(name)) = (
                now,
                ALIAS_TABLES.iter().find(|(t, _)| *t == table).map(|(_, n)| *n),
            ) else {
                continue;
            };
            out.tables.entry(name.to_owned()).or_default().insert(old, now);
        }
        out
    }
}
