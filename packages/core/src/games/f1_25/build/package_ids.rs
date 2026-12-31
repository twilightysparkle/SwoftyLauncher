use std::collections::BTreeSet;
use std::path::Path;

use swofty_formats::gvdb::{Gvdb, instance_count_path};

use crate::diagnostics::known_problems::{PACKAGE_DATABASE_FILE, PACKAGE_TABLE};

/// Writes the ids the rows of `db` hold, for the count a report gives: the files of the data folder
/// name none of the stock rows' or an add-on's own explicit ids.
pub(super) fn record_database_ids(data: &Path, db: &Gvdb) {
    let (container, row) = PACKAGE_TABLE.rsplit_once('.').unwrap_or_default();
    let count = db
        .get(&instance_count_path(container, row))
        .and_then(|r| r.text().trim().parse::<usize>().ok())
        .unwrap_or(0);
    let ids: BTreeSet<i64> = (0..count)
        .filter_map(|i| db.get(&format!("{container}.{row}_{i}.stat_id")))
        .filter_map(|r| r.text().trim().parse().ok())
        .collect();
    let file = crate::stdlib::reports::path(data, PACKAGE_DATABASE_FILE);
    if std::fs::create_dir_all(crate::stdlib::reports::dir(data)).is_ok() {
        let _ = crate::write_json(&file, &serde_json::json!({ "database": ids }));
    }
}
