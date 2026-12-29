use std::collections::BTreeMap;

use crate::asset::Op;
pub use crate::asset::{Features, Kind};
use crate::ops::{MovedStatId, stat_id_ceiling, unlock_list};

/// The build warning for `n` removals of stock records that addon `name` asked for.
pub fn stock_removals_line(name: &str, n: usize) -> String {
    format!(
        "{name}: {n} removal(s) of stock database records skipped; the game crashes when a record it reads is missing"
    )
}

/// The build warning for `n` lowered row counts of the imported mod `name`.
pub fn kept_counts_line(name: &str, n: usize) -> String {
    format!(
        "{name}: made for an older version of the game: {n} lower row count(s) in its database left out; rows above a \
         lower count are hidden, and the game doesn't start or crashes without them"
    )
}

/// The build warning for `n` changes of the imported mod `name` into rows the addon `other` added.
pub fn kept_rows_line(name: &str, other: &str, n: usize) -> String {
    format!(
        "{name}: {n} change(s) in its database left out: they would overwrite a row {other} added, so what {name} \
         puts in that place is missing. Turn {name} or {other} off"
    )
}

/// The build warning for `n` removals of records the tracks add that addon `name` asked for.
pub fn track_removals_line(name: &str, n: usize) -> String {
    format!(
        "{name}: {n} removal(s) of database records the tracks add skipped; the game crashes when a record it reads is missing"
    )
}

pub(super) fn stat_row(row: &str) -> &str {
    row.rsplit_once('_').map_or(row, |(table, _)| table)
}

/// The build warning for a row of `addon` whose `stat_id` a row of `holder` already had, or
/// which was above the table's ceiling when `holder` is `None`.
pub fn moved_stat_id_line(addon: &str, holder: Option<&str>, m: &MovedStatId) -> String {
    let label = |l: &Option<String>, row: &str| l.clone().unwrap_or_else(|| row.to_owned());
    let why = match (holder, &m.holder, &m.record) {
        (Some(holder), Some(row), _) => {
            format!("is taken by {} from {holder}", label(&m.holder_label, row))
        }
        (_, _, Some(record)) => {
            format!("is the id careers hold for {record}")
        }
        _ => {
            let table = stat_row(&m.row);
            let max = table
                .rsplit_once('.')
                .and_then(|(t, r)| stat_id_ceiling(t, r))
                .map_or_else(String::new, |c| format!(" {}", c.max));
            format!("is above{max}, the highest the game reads in {table}")
        }
    };
    let field = m.field;
    let advice = match field {
        "stat_id" => "leave stat_id out of add-row",
        _ if stat_row(&m.row)
            .rsplit_once('.')
            .is_some_and(|(t, _)| unlock_list(t).is_some()) =>
        {
            "leave statId out of add-row"
        }
        _ => "give the row a statId no other addon uses",
    };
    format!(
        "{addon}: {field} {} of {} {why}; the build gave it {field} {}. The addon's author should {advice}",
        m.old,
        label(&m.label, &m.row),
        m.new
    )
}

/// The build warning for the `rows` rows of `table` that addon `adder` added and the `count` that `by` set hides.
/// `label` is the label of the row that holds the table. `movable` is whether the player can turn both off and move them.
pub(super) fn hidden_rows_line(
    by: &str,
    adder: &str,
    table: &str,
    label: Option<&str>,
    count: &str,
    rows: usize,
    movable: bool,
) -> String {
    let label = label.map_or_else(String::new, |l| format!(" ({l})"));
    let advice = match movable {
        true => format!(". Turn one of the two off, or move {by} above {adder}"),
        false => String::new(),
    };
    format!(
        "{by}: its row count hides {rows} row(s) that {adder} added to {table}{label}: the count is {count}, and the game reads no row past it{advice}"
    )
}

/// The build warning for the entrant `lists` addon `name` renames or removes.
pub fn kept_lists_line(name: &str, lists: &[String]) -> String {
    format!(
        "{name}: renames or removes the entrant list(s) {}; F2 menus may crash with it",
        shown_lists(lists)
    )
}

// The first lists by name, and how many more there are.
fn shown_lists(lists: &[String]) -> String {
    let shown: Vec<&str> = lists.iter().take(8).map(String::as_str).collect();
    let more = match lists.len() > shown.len() {
        true => format!(" and {} more", lists.len() - shown.len()),
        false => String::new(),
    };
    format!("{}{more}", shown.join(", "))
}

/// The build warning for the changes to the entrant `lists` left out of the imported mod `name`.
pub fn left_lists_line(name: &str, lists: &[String]) -> String {
    format!(
        "{name}: made for an older version of the game: its changes to the entrant list(s) {} in its database left \
         out; the game looks each list up by name, and doesn't start or crashes without it",
        shown_lists(lists)
    )
}

/// The build warning for an imported mod whose database changes would leave line-ups without `lost` entrants.
pub fn lost_entrants_line(name: &str, lost: &[String]) -> String {
    let shown: Vec<&str> = lost.iter().take(8).map(String::as_str).collect();
    let more = match lost.len() > shown.len() {
        true => format!(" and {} more", lost.len() - shown.len()),
        false => String::new(),
    };
    format!(
        "{name}: its database changes are left out: with them the line-ups name {}{more}, which no row has, and the game would crash before the main menu. Its other files are still used",
        shown.join(", ")
    )
}

pub fn waiting_lines(waiting: &[Op], features: &Features) -> Vec<String> {
    let mut counts: BTreeMap<(String, Kind), usize> = BTreeMap::new();
    for op in waiting {
        if let Some(kind) = op.op.kind() {
            *counts.entry((op.origin.to_string(), kind)).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .map(|((origin, kind), n)| match features.experimental.contains(&kind) {
            true => format!(
                "{origin}: {n} {kind} op(s) wait; the runtime {kind} feature is experimental and \"runtime_assets\" in config.json does not turn it on"
            ),
            false => format!("{origin}: {n} {kind} op(s) wait for {kind} support in swofty_core"),
        })
        .collect()
}
