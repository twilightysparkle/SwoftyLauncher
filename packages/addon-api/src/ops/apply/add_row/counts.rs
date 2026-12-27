//! The row counts of the tables inside a copied row. A table's count comes with the copy, but the copy takes only
//! the rows whose key names are known, so a row another addon added to the source may stay behind while its
//! count comes along. The game reads every row under the count and crashes on one without keys.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use swofty_formats::gvdb::Record;
use swofty_formats::hash::fnv1a64;

use crate::ops::game_db::Db;

#[cfg(test)]
thread_local! {
    pub(crate) static KEEP_COUNTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether `SWOFTY_COPY_COUNTS=0` keeps a copied count that is above the rows copied.
pub fn copy_counts_off() -> bool {
    #[cfg(test)]
    if KEEP_COUNTS.with(std::cell::Cell::get) {
        return true;
    }
    std::env::var("SWOFTY_COPY_COUNTS").is_ok_and(|v| v.trim() == "0")
}

/// A count [`lower`] took from `from` to `to`, whose left out rows an op may still add.
#[derive(Debug)]
pub(crate) struct Lowered {
    count: u64,
    /// `resource_points.data_group_2.teams.team_`
    rows: String,
    from: usize,
    to: usize,
}

/// What the rows of the count `field` start with: `teams.team_` for `teams._team_instancecount_`.
pub(super) fn counted_rows(field: &str) -> Option<String> {
    let stem = field.strip_suffix("_instancecount_")?;
    let (head, word) = stem.rsplit_once('.').unwrap_or(("", stem));
    let word = word.strip_prefix('_')?;
    Some(match head {
        "" => format!("{word}_"),
        head => format!("{head}.{word}_"),
    })
}

/// The rows `fields` name, by what they start with.
fn named_rows(fields: &[String]) -> HashMap<&str, BTreeSet<usize>> {
    let mut out: HashMap<&str, BTreeSet<usize>> = HashMap::new();
    for field in fields {
        for (dot, _) in field.match_indices('.') {
            let row = &field[..dot];
            let start = row.rfind('_').map_or(0, |i| i + 1);
            if let Ok(i) = row[start..].parse() {
                out.entry(&row[..start]).or_default().insert(i);
            }
        }
    }
    out
}

/// Lowers each count in `copied`, the records of `fields` in their order, that is above the rows copied while the
/// source `src` holds the row left out. A count in `set` stays. Returns what the log says about it.
pub(super) fn lower(
    db: &mut Db,
    src: &str,
    dst: &str,
    fields: &[String],
    set: &BTreeMap<String, String>,
    copied: &mut [Record],
) -> Option<String> {
    if !fields.iter().any(|f| f.ends_with("_instancecount_")) || copy_counts_off() {
        return None;
    }
    let held = named_rows(fields);
    let mut notes = Vec::new();
    for (field, record) in fields.iter().zip(copied) {
        let Some(rows) = counted_rows(field).filter(|_| !set.contains_key(field)) else {
            continue;
        };
        let Ok(from) = record.text().trim().parse::<usize>() else {
            continue;
        };
        let to = held
            .get(rows.as_str())
            .and_then(|held| held.range(..from).next_back())
            .map_or(0, |last| last + 1);
        let row = |base: &str, i: usize| fnv1a64(format!("{base}.{rows}{i}._metadata_"));
        if to == from || db.get(row(src, to)).is_none() {
            continue;
        }
        record.value = to.to_string().into_bytes();
        notes.push(format!("{field} is {to}, not the source's {from}"));
        if db.get(row(dst, to)).is_none() {
            db.lowered.push(Lowered {
                count: record.key,
                rows: format!("{dst}.{rows}"),
                from,
                to,
            });
        }
    }
    (!notes.is_empty()).then(|| {
        format!(
            "{}, because the other rows were not copied (the game crashes on rows that don't exist)",
            notes.join("; ")
        )
    })
}

/// Raises each lowered count again as far as an op has since added the rows left out, and forgets the counts an
/// op has changed itself.
pub(crate) fn raise_filled(db: &mut Db) {
    for mut l in std::mem::take(&mut db.lowered) {
        if db.text(l.count).is_none_or(|v| v.trim() != l.to.to_string()) {
            continue;
        }
        let was = l.to;
        while l.to < l.from
            && db
                .get(fnv1a64(format!("{}{}._metadata_", l.rows, l.to)))
                .is_some()
        {
            l.to += 1;
        }
        if l.to > was
            && let Some(mut count) = db.get_mut(l.count)
        {
            count.set_value(l.to.to_string().into_bytes());
        }
        if l.to < l.from {
            db.lowered.push(l);
        }
    }
}
