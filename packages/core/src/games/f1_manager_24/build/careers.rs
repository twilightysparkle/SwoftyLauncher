//! Career types: the database each one starts from, built beside the generated pak and never inside it, and the
//! `careers` list of `swofty/registry.json` the picker reads. A type's database is the player's own Volta with the
//! track rows and the type's `db` records on it, and the [`TABLE`] marker that tells a save of the type apart.

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::addons::OnAddon;
use super::held::Held;
use super::records::{Dropped, Record, Resolved};
use super::stock::Stock;
use super::ui::Tree;
use crate::games::f1_manager_24::seasons::advance::{STOCK_YEAR, season_id};
use crate::games::f1_manager_24::volta::{self, Failed, Named};
use crate::{Error, Result, io_err};

/// The folder of the type databases, in the build's folder.
pub const DIR: &str = "careers";
/// The marker table every career of a type keeps in its database.
pub const TABLE: &str = "Swofty_Career";

/// A built career type database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerDb {
    /// `<addon>/<key>`.
    pub id: String,
    pub addon: String,
    pub key: String,
    pub path: PathBuf,
}

/// What building the type databases made.
#[derive(Debug, Default)]
pub struct Made {
    pub dbs: Vec<CareerDb>,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
    pub dropped: Vec<Dropped>,
    /// The changes the game's SQLite can't read.
    pub unreadable: Vec<Failed>,
    /// The game's own season as a season database, for careers that a season change takes into or out of it.
    pub stock: Option<PathBuf>,
}

/// The marker rows of the career `record` of `addon`.
pub fn marker(record: &Record, addon: &OnAddon, std: Option<&str>) -> Vec<(&'static str, String)> {
    let text = |f: &str| {
        record
            .data
            .get(f)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let mut rows = vec![
        ("career", record.id.clone()),
        ("addon", addon.id.clone()),
        ("version", addon.version.clone()),
        (
            "year",
            record.data.get("year").map(Value::to_string).unwrap_or_default(),
        ),
        ("name", text("name")),
    ];
    if let Some(std) = std {
        rows.push(("std", std.to_owned()));
    }
    rows
}

/// Creates the marker table in `conn` with `rows`, replacing a marker already there.
pub fn stamp(conn: &Connection, rows: &[(&str, String)]) -> rusqlite::Result<()> {
    conn.execute_batch(&format!(
        "DROP TABLE IF EXISTS {TABLE}; CREATE TABLE {TABLE} (Key TEXT PRIMARY KEY NOT NULL, Value TEXT);"
    ))?;
    let mut insert = conn.prepare(&format!("INSERT INTO {TABLE} (Key, Value) VALUES (?1, ?2)"))?;
    for (k, v) in rows {
        insert.execute(rusqlite::params![k, v])?;
    }
    Ok(())
}

fn safe(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Where the database of the type `addon`/`key` sits under the build folder `dir`.
pub fn path(dir: &Path, addon: &str, key: &str) -> PathBuf {
    dir.join(DIR).join(addon).join(format!("{key}.db"))
}

/// Where the database of the game's own season sits under the build folder `dir`.
pub fn stock_path(dir: &Path) -> PathBuf {
    dir.join(DIR).join(format!("game-{STOCK_YEAR}.db"))
}

/// The game's own season made the way a season pack's career is: `base` with `shared`, then the marker.
pub(in crate::games::f1_manager_24) fn stock_career(
    dir: &Path,
    base: &[u8],
    shared: &[Named],
    std: Option<&str>,
    work: &Path,
) -> Result<PathBuf> {
    let applied = volta::apply(base, shared, work)?;
    let target = stock_path(dir);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(io_err(parent))?;
    }
    std::fs::write(&target, &applied.db).map_err(io_err(&target))?;
    let conn = Connection::open(&target).map_err(|e| Error::Other(format!("{}: {e}", target.display())))?;
    let id = season_id(STOCK_YEAR);
    let mut rows = vec![
        ("addon", id.split('/').next().unwrap_or_default().to_owned()),
        ("career", id),
        ("version", env!("CARGO_PKG_VERSION").to_owned()),
        ("year", STOCK_YEAR.to_string()),
        ("name", format!("{STOCK_YEAR} Season")),
    ];
    if let Some(std) = std {
        rows.push(("std", std.to_owned()));
    }
    stamp(&conn, &rows)
        .map_err(|e| Error::Other(format!("{}: stamp career database: {e}", target.display())))?;
    volta::compact(&conn, &target)?;
    Ok(target)
}

/// One database per career type in `resolved`: the player's own Volta with `shared` (the track rows) and the type's
/// own `db` records on it, then the marker, and one of the game's own season. The folder [`DIR`] under `dir` is
/// replaced whole.
pub fn build(
    dir: &Path,
    stock: &dyn Stock,
    on: &[OnAddon],
    resolved: &Resolved,
    shared: &[Named],
    std: Option<&str>,
    work: &Path,
) -> Result<Made> {
    let root = dir.join(DIR);
    if root.exists() {
        std::fs::remove_dir_all(&root).map_err(io_err(&root))?;
    }
    let mut made = Made::default();
    let types = resolved.of("career");
    if types.is_empty() {
        return Ok(made);
    }
    let package = match stock.package(volta::PACKAGE) {
        Ok(p) => p,
        Err(e) => {
            let text = format!("the career databases are left out: {e}");
            made.dropped.push(Dropped {
                addons: types.iter().map(|r| r.addon.clone()).collect(),
                text: text.clone(),
            });
            made.warnings.push(text);
            return Ok(made);
        }
    };
    let base = volta::sqlite_range(&package).map(|r| package[r].to_vec())?;
    for record in types {
        super::super::play::give_way()?;
        let Some(addon) = on.iter().find(|a| a.id == record.addon) else {
            continue;
        };
        if !safe(&record.addon) || !safe(&record.key) {
            made.warnings.push(format!(
                "{}: the career type {} is left out: its key can only hold letters, digits and . - _",
                record.addon, record.key
            ));
            continue;
        }
        let mut changes = shared.to_vec();
        let (own, unread) = super::database::changes(
            &resolved
                .of("db")
                .iter()
                .filter(|r| r.careers().contains(&record.id))
                .cloned()
                .collect::<Vec<_>>(),
            on,
        );
        changes.extend(own);
        made.warnings.extend(unread.iter().map(|d| d.text.clone()));
        made.dropped.extend(unread);
        let applied = volta::apply(&base, &changes, work)?;
        for f in &applied.failed {
            let text = format!(
                "{}: its database change is left out of {}: {}",
                f.id, record.id, f.error
            );
            made.dropped.push(Dropped::of(&record.addon, text.clone()));
            made.warnings.push(text);
        }
        made.unreadable.extend(applied.unreadable);
        made.lines.extend(applied.notes);
        let target = path(dir, &record.addon, &record.key);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(io_err(parent))?;
        }
        std::fs::write(&target, &applied.db).map_err(io_err(&target))?;
        let conn =
            Connection::open(&target).map_err(|e| Error::Other(format!("{}: {e}", target.display())))?;
        stamp(&conn, &marker(record, addon, std))
            .map_err(|e| Error::Other(format!("{}: stamp career database: {e}", target.display())))?;
        volta::compact(&conn, &target)?;
        drop(conn);
        made.lines.push(format!(
            "career {}: {} change(s) with the track rows",
            record.id,
            applied.applied.len()
        ));
        made.dbs.push(CareerDb {
            id: record.id.clone(),
            addon: record.addon.clone(),
            key: record.key.clone(),
            path: target,
        });
    }
    made.stock = Some(stock_career(dir, &base, shared, std, work)?);
    Ok(made)
}

/// A career type as the picker reads it in `registry.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Career {
    pub id: String,
    pub addon: String,
    #[serde(rename = "addonName")]
    pub addon_name: String,
    pub version: String,
    pub key: String,
    pub name: String,
    pub year: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom_team: bool,
    /// No new career of this type can start: its database can't be built whole. Its saved careers still load, so it
    /// stays in the list and only the picker leaves it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tagline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<Art>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<Fact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub teams: Vec<Team>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Art {
    pub card: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fact {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Team {
    pub team: i64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drivers: Vec<String>,
}

/// The `careers` list of the registry: each career type in `resolved` by year then load order, its files resolved
/// to paths under `/Game/UIGameface/` and checked against `tree`; a file that isn't there is a warning and left out.
/// The types of the addons in `held` are [`Career::closed`].
pub fn list(
    on: &[OnAddon],
    resolved: &Resolved,
    held: &Held,
    tree: &mut Tree,
    warnings: &mut Vec<String>,
) -> Vec<Career> {
    let mut out: Vec<Career> = Vec::new();
    for r in resolved.of("career") {
        let Some(addon) = on.iter().find(|a| a.id == r.addon) else {
            continue;
        };
        let mut file = |rel: &str| match tree.addon_file(addon, rel) {
            Some(path) => Some(path),
            None => {
                warnings.push(format!(
                        "{}: {}: career {}: {rel} is not a file in the addon's folder or its ui/swofty/addons/{}/ folder, so it is left out",
                        r.addon, r.file, r.key, addon.id
                    ));
                None
            }
        };
        let text = |f: &str| r.data.get(f).and_then(Value::as_str).map(str::to_owned);
        let art = r.data.get("art");
        let card = art
            .and_then(|a| a.get("card"))
            .and_then(Value::as_str)
            .and_then(&mut file);
        let background = art
            .and_then(|a| a.get("background"))
            .and_then(Value::as_str)
            .and_then(&mut file);
        let facts = r
            .data
            .get("facts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|f| {
                Some(Fact {
                    label: f.get("label")?.as_str()?.to_owned(),
                    value: f.get("value")?.as_str()?.to_owned(),
                })
            })
            .collect();
        let teams = r
            .data
            .get("teams")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let logo = t.get("logo").and_then(Value::as_str).and_then(&mut file);
                Some(Team {
                    team: t.get("team")?.as_i64()?,
                    name: t.get("name")?.as_str()?.to_owned(),
                    logo,
                    colour: t.get("colour").and_then(Value::as_str).map(str::to_owned),
                    drivers: t
                        .get("drivers")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|d| d.as_str().map(str::to_owned))
                        .collect(),
                })
            })
            .collect();
        out.push(Career {
            id: r.id.clone(),
            addon: r.addon.clone(),
            addon_name: addon.name.clone(),
            version: addon.version.clone(),
            key: r.key.clone(),
            name: text("name").unwrap_or_default(),
            year: r.data.get("year").and_then(Value::as_i64).unwrap_or_default(),
            custom_team: r
                .data
                .get("custom_team")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            closed: held.has(&r.addon),
            tagline: text("tagline"),
            description: text("description"),
            art: card.map(|card| Art { card, background }),
            facts,
            teams,
        });
    }
    out.sort_by_key(|c| c.year);
    out
}
