//! The `db` registry's applier: the player's own Volta with every `db` record's change in load order, as the Volta
//! package the generated container holds. Each change runs in its own savepoint; one that fails is left out with a
//! warning and the rest still apply. An addon's legacy `database/*.sql` and `database/*.json` files become `db`
//! records first.

use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::addons::OnAddon;
use super::container::Package;
use super::records::{Dropped, Record};
use super::stock::Stock;
use crate::games::f1_manager_24::volta::{self, Change, Failed, Named};
use crate::games::store::inside;

/// The legacy folder of database changes.
pub const LEGACY_DIR: &str = "database";

/// What the database stage made.
#[derive(Debug, Default)]
pub struct Merged {
    /// The new Volta package, when a change went in.
    pub package: Option<Package>,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
    /// The changes left out, which Play won't start the game without; warnings too.
    pub dropped: Vec<Dropped>,
    /// The changes the game's SQLite can't read.
    pub unreadable: Vec<Failed>,
}

impl Merged {
    fn left_out(&mut self, addons: Vec<String>, text: String) {
        self.dropped.push(Dropped {
            addons,
            text: text.clone(),
        });
        self.warnings.push(text);
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op")]
enum LegacyOp {
    #[serde(rename = "db.set")]
    Set {
        table: String,
        #[serde(rename = "where")]
        matching: Map<String, Value>,
        #[serde(default)]
        field: Option<String>,
        #[serde(default)]
        value: Option<Value>,
        #[serde(default)]
        values: Map<String, Value>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum LegacyFile {
    List(Vec<LegacyOp>),
    Object { ops: Vec<LegacyOp> },
}

fn legacy_set(op: LegacyOp) -> Result<Value, String> {
    let LegacyOp::Set {
        table,
        matching,
        field,
        value,
        mut values,
    } = op;
    match (field, value) {
        (Some(f), Some(v)) => {
            values.insert(f, v);
        }
        (Some(f), None) => return Err(format!("its db.set of {f} has no value")),
        (None, Some(_)) => return Err("its db.set has a value but no field".into()),
        (None, None) => {}
    }
    Ok(json!({ "set": { "table": table, "where": matching, "values": values } }))
}

/// The legacy `database/` files of `addon` as `db` records (key, data, file), in name order: each `*.sql` file is
/// one record, each operation of a `*.json` file another.
pub fn legacy(addon: &OnAddon) -> (Vec<(String, Value, String)>, Vec<String>) {
    let mut out = Vec::new();
    let mut warnings = Vec::new();
    for (rel, path) in super::ui::files_under(&addon.dir.join(LEGACY_DIR)) {
        if rel.contains('/') {
            continue;
        }
        let file = format!("{LEGACY_DIR}/{rel}");
        match rel
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .as_deref()
        {
            Some("sql") => out.push((file.clone(), json!({ "sql": file }), file)),
            Some("json") => match crate::read_json::<LegacyFile>(&path) {
                Ok(LegacyFile::List(ops) | LegacyFile::Object { ops }) => {
                    for (i, op) in ops.into_iter().enumerate() {
                        match legacy_set(op) {
                            Ok(data) => out.push((format!("{file}#{}", i + 1), data, file.clone())),
                            Err(e) => warnings.push(format!(
                                "{}: {file}: operation {} is left out: {e}",
                                addon.id,
                                i + 1
                            )),
                        }
                    }
                }
                Err(e) => warnings.push(format!("{}: {file} is left out: {e}", addon.id)),
            },
            _ => {}
        }
    }
    (out, warnings)
}

/// The change a `db` record makes, read from the addon in `dir` when it names an SQL file.
pub fn change(r: &Record, dir: &Path) -> Result<Named, String> {
    let named = |file: &str, change| Named {
        id: r.id.clone(),
        file: file.to_owned(),
        change,
    };
    if let Some(sql) = r.data.get("sql") {
        return match sql {
            Value::String(rel) => {
                if !inside(rel) {
                    return Err(format!("{}: sql {rel} is not a file inside the addon", r.file));
                }
                let path = rel.split('/').fold(dir.to_path_buf(), |p, part| p.join(part));
                let text =
                    std::fs::read_to_string(&path).map_err(|e| format!("{}: sql {rel}: {e}", r.file))?;
                Ok(named(rel, Change::Sql(vec![text])))
            }
            Value::Array(list) => {
                let texts = list
                    .iter()
                    .map(|s| s.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| format!("{}: sql has an item that is not a string", r.file))?;
                Ok(named(&r.file, Change::Sql(texts)))
            }
            _ => Err(format!(
                "{}: sql is neither a file nor a list of statements",
                r.file
            )),
        };
    }
    if let Some(v) = r.data.get("set") {
        return serde_json::from_value(v.clone())
            .map(|s| named(&r.file, Change::Set(s)))
            .map_err(|e| format!("{}: set: {e}", r.file));
    }
    if let Some(v) = r.data.get("insert") {
        return serde_json::from_value(v.clone())
            .map(|i| named(&r.file, Change::Insert(i)))
            .map_err(|e| format!("{}: insert: {e}", r.file));
    }
    Err(format!("{}: it has none of sql, set or insert", r.file))
}

/// The changes of the `db` records `records` of the addons `on`, in order, and the records whose change can't be
/// read.
pub fn changes(records: &[Record], on: &[OnAddon]) -> (Vec<Named>, Vec<Dropped>) {
    let mut out = Vec::new();
    let mut dropped = Vec::new();
    for r in records {
        let Some(addon) = on.iter().find(|a| a.id == r.addon) else {
            continue;
        };
        match change(r, &addon.dir) {
            Ok(c) => out.push(c),
            Err(e) => dropped.push(Dropped::of(
                &r.addon,
                format!("{}: its database change is left out: {e}", r.id),
            )),
        }
    }
    (out, dropped)
}

/// The addon of the change `id`, `<addon>/<key>`.
pub(super) fn addon_of(id: &str) -> &str {
    id.split('/').next().unwrap_or(id)
}

/// The addons of the changes `ids`, each once, in order.
fn addon_ids(ids: &[String]) -> Vec<String> {
    let mut addons: Vec<String> = Vec::new();
    for id in ids {
        let addon = addon_of(id);
        if !addons.iter().any(|a| a == addon) {
            addons.push(addon.to_owned());
        }
    }
    addons
}

fn addons_of(ids: &[String]) -> String {
    addon_ids(ids).join(", ")
}

/// The player's own Volta with `changes` run on it in order, packaged again with its stock store entry when any of
/// them went in.
pub fn merge(stock: &dyn Stock, changes: Vec<Named>, work: &Path) -> Merged {
    let mut merged = Merged::default();
    if changes.is_empty() {
        return merged;
    }
    let ids: Vec<String> = changes.iter().map(|c| c.id.clone()).collect();
    let left_out =
        |e: &dyn std::fmt::Display| format!("the database changes of {} are left out: {e}", addons_of(&ids));
    let package = match stock.package(volta::PACKAGE) {
        Ok(p) => p,
        Err(e) => {
            merged.left_out(addon_ids(&ids), left_out(&e));
            return merged;
        }
    };
    let made = volta::sqlite_range(&package)
        .and_then(|range| volta::apply(&package[range], &changes, work))
        .and_then(|applied| {
            let new = match applied.applied.is_empty() {
                true => None,
                false => Some(volta::package(&package, &applied.db)?),
            };
            Ok((applied, new))
        });
    match made {
        Ok((applied, new)) => {
            for f in &applied.failed {
                let text = format!("{}: its database change is left out: {}", f.id, f.error);
                merged.left_out(vec![addon_of(&f.id).to_owned()], text);
            }
            merged.unreadable = applied.unreadable;
            merged.lines.extend(applied.notes);
            if !applied.applied.is_empty() {
                merged.lines.push(format!(
                    "database: {} change(s) from {}",
                    applied.applied.len(),
                    addons_of(&applied.applied)
                ));
            }
            merged.package = new.map(|data| Package {
                path: volta::PACKAGE.to_owned(),
                data,
                store: stock.store_entry(volta::PACKAGE).ok(),
            });
        }
        Err(e) => merged.left_out(addon_ids(&ids), left_out(&e)),
    }
    merged
}
