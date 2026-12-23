//! The career's SQLite database, opened from a working copy on disk: its tables, columns and rows.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::types::{Value as SqlValue, ValueRef};
use rusqlite::{Connection, OpenFlags, params_from_iter};
use serde::Serialize;

use crate::{Error, Result, io_err};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// One value of a cell.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Cell {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    /// A blob, by its length; the editor leaves blobs alone.
    Blob(usize),
}

/// How SQLite stores a column's values, from its declared type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Affinity {
    Integer,
    Real,
    Numeric,
    Text,
    Blob,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Column {
    pub name: String,
    pub decl: String,
    pub affinity: Affinity,
    pub not_null: bool,
    /// Part of the table's primary key: other rows point at it, so the editor doesn't change it.
    pub key: bool,
    /// The table and column a foreign key on this column points at.
    pub refs: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Table {
    pub name: String,
    pub rows: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub rowid: i64,
    pub cells: Vec<Cell>,
}

/// Rows of one table.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Page {
    pub table: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    /// How many rows match, past this page.
    pub total: i64,
}

/// A working copy of a career database, removed when dropped.
pub struct Db {
    path: PathBuf,
    pub(crate) conn: Connection,
}

pub(crate) fn sql(e: rusqlite::Error) -> Error {
    Error::Other(format!("career database: {e}"))
}

pub(crate) fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

impl Cell {
    pub fn of(v: ValueRef<'_>) -> Cell {
        match v {
            ValueRef::Null => Cell::Null,
            ValueRef::Integer(i) => Cell::Int(i),
            ValueRef::Real(r) => Cell::Real(r),
            ValueRef::Text(t) => Cell::Text(String::from_utf8_lossy(t).into_owned()),
            ValueRef::Blob(b) => Cell::Blob(b.len()),
        }
    }

    pub fn int(&self) -> Option<i64> {
        match *self {
            Cell::Int(i) => Some(i),
            Cell::Real(r) if r.fract() == 0.0 => Some(r as i64),
            _ => None,
        }
    }

    pub fn real(&self) -> Option<f64> {
        match *self {
            Cell::Int(i) => Some(i as f64),
            Cell::Real(r) => Some(r),
            _ => None,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Cell::Null => String::new(),
            Cell::Int(i) => i.to_string(),
            Cell::Real(r) => r.to_string(),
            Cell::Text(t) => t.clone(),
            Cell::Blob(n) => format!("<{n} bytes>"),
        }
    }

    pub(crate) fn sql(&self) -> SqlValue {
        match self {
            Cell::Null | Cell::Blob(_) => SqlValue::Null,
            Cell::Int(i) => SqlValue::Integer(*i),
            Cell::Real(r) => SqlValue::Real(*r),
            Cell::Text(t) => SqlValue::Text(t.clone()),
        }
    }
}

impl Affinity {
    /// SQLite's rules for a declared type.
    pub fn of(decl: &str) -> Affinity {
        let d = decl.to_ascii_uppercase();
        if d.contains("INT") {
            Affinity::Integer
        } else if ["CHAR", "CLOB", "TEXT"].iter().any(|t| d.contains(t)) {
            Affinity::Text
        } else if d.is_empty() || d.contains("BLOB") {
            Affinity::Blob
        } else if ["REAL", "FLOA", "DOUB"].iter().any(|t| d.contains(t)) {
            Affinity::Real
        } else {
            Affinity::Numeric
        }
    }
}

impl Db {
    /// Opens a working copy of the database `bytes`.
    pub fn open(bytes: &[u8]) -> Result<Db> {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("swofty-f1m-career-{}-{n}.db", std::process::id()));
        std::fs::write(&path, bytes).map_err(io_err(&path))?;
        let conn = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(sql);
        let conn = match conn {
            Ok(c) => c,
            Err(e) => {
                std::fs::remove_file(&path).ok();
                return Err(e);
            }
        };
        let db = Db { path, conn };
        db.conn
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
            .map_err(|e| Error::Other(format!("the save's database doesn't open: {e}")))?;
        // Foreign keys are checked after each batch of edits instead, so an edit never sets off a cascade.
        db.conn.execute_batch("PRAGMA foreign_keys = OFF").map_err(sql)?;
        db.conn
            .execute_batch(
                "PRAGMA temp_store = MEMORY; \
                 CREATE TEMP TABLE track_names (TrackID INTEGER PRIMARY KEY, Name TEXT NOT NULL); \
                 CREATE TEMP TABLE added_rounds (RaceID INTEGER PRIMARY KEY); \
                 CREATE TEMP TABLE team_names (Key TEXT PRIMARY KEY, Name TEXT NOT NULL)",
            )
            .map_err(sql)?;
        Ok(db)
    }

    /// Names the slots custom track addons take, for every list that names a track: `temp.track_names`, which never
    /// goes into the save, where the save itself keeps the slot's own name (Sochi, Paul Ricard).
    pub fn name_tracks(&self, names: &[(i64, String)]) -> Result<()> {
        self.conn
            .execute("DELETE FROM temp.track_names", [])
            .map_err(sql)?;
        for (track, name) in names {
            self.conn
                .execute(
                    "INSERT OR REPLACE INTO temp.track_names (TrackID, Name) VALUES (?1, ?2)",
                    rusqlite::params![track, name],
                )
                .map_err(sql)?;
        }
        Ok(())
    }

    /// Shows the teams with these name keys under these names, for every list that names a team: `temp.team_names`,
    /// which never goes into the save.
    pub fn name_teams(&self, names: &BTreeMap<String, String>) -> Result<()> {
        self.conn
            .execute("DELETE FROM temp.team_names", [])
            .map_err(sql)?;
        for (key, name) in names {
            self.conn
                .execute(
                    "INSERT INTO temp.team_names (Key, Name) VALUES (?1, ?2)",
                    rusqlite::params![key, name],
                )
                .map_err(sql)?;
        }
        Ok(())
    }

    /// The teams the player created.
    pub fn custom_teams(&self) -> Result<Vec<i64>> {
        self.conn
            .prepare("SELECT TeamID FROM Teams WHERE IsCustomTeam = 1")
            .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
            .map_err(sql)
    }

    /// The database's bytes as they are now.
    pub fn bytes(&self) -> Result<Vec<u8>> {
        std::fs::read(&self.path).map_err(io_err(&self.path))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn tables(&self) -> Result<Vec<Table>> {
        let names: Vec<String> = self
            .conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
            .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
            .map_err(sql)?;
        names
            .into_iter()
            .map(|name| {
                let rows = self
                    .conn
                    .query_row(&format!("SELECT count(*) FROM {}", quote(&name)), [], |r| {
                        r.get(0)
                    })
                    .map_err(sql)?;
                Ok(Table { name, rows })
            })
            .collect()
    }

    /// The table's real name when it has one, matched without regard to case.
    pub fn table_name(&self, table: &str) -> Result<String> {
        self.conn
            .query_row(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1 COLLATE NOCASE \
                 AND name NOT LIKE 'sqlite_%'",
                [table],
                |r| r.get(0),
            )
            .map_err(|_| Error::Other(format!("the career database has no table {table}")))
    }

    pub fn columns(&self, table: &str) -> Result<Vec<Column>> {
        let table = self.table_name(table)?;
        let refs: Vec<(String, String, String)> = self
            .conn
            .prepare(&format!("PRAGMA foreign_key_list({})", quote(&table)))
            .and_then(|mut s| {
                s.query_map([], |r| {
                    Ok((r.get::<_, String>(3)?, r.get(2)?, r.get::<_, Option<String>>(4)?))
                })?
                .map(|r| r.map(|(from, t, to)| (from, t, to.unwrap_or_default())))
                .collect()
            })
            .map_err(sql)?;
        self.conn
            .prepare(&format!("PRAGMA table_info({})", quote(&table)))
            .and_then(|mut s| {
                s.query_map([], |r| {
                    let name: String = r.get(1)?;
                    let decl: String = r.get::<_, Option<String>>(2)?.unwrap_or_default();
                    Ok(Column {
                        refs: refs
                            .iter()
                            .find(|(from, _, _)| *from == name)
                            .map(|(_, t, to)| (t.clone(), to.clone())),
                        affinity: Affinity::of(&decl),
                        not_null: r.get::<_, i64>(3)? != 0,
                        key: r.get::<_, i64>(5)? != 0,
                        decl,
                        name,
                    })
                })?
                .collect()
            })
            .map_err(sql)
    }

    /// A page of the table's rows, in rowid order; with `search`, only rows where a column's text has it.
    pub fn rows(&self, table: &str, search: Option<&str>, offset: i64, limit: i64) -> Result<Page> {
        let table = self.table_name(table)?;
        let columns = self.columns(&table)?;
        let search = search.map(str::trim).filter(|s| !s.is_empty());
        let filter = match search {
            Some(_) => format!(
                " WHERE {}",
                columns
                    .iter()
                    .map(|c| format!("CAST({} AS TEXT) LIKE ?1 ESCAPE '\\'", quote(&c.name)))
                    .collect::<Vec<_>>()
                    .join(" OR ")
            ),
            None => String::new(),
        };
        let like: Vec<String> = search
            .map(|s| {
                format!(
                    "%{}%",
                    s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
                )
            })
            .into_iter()
            .collect();
        let total = self
            .conn
            .query_row(
                &format!("SELECT count(*) FROM {}{filter}", quote(&table)),
                params_from_iter(&like),
                |r| r.get(0),
            )
            .map_err(sql)?;
        let names = columns
            .iter()
            .map(|c| quote(&c.name))
            .collect::<Vec<_>>()
            .join(", ");
        let query = format!(
            "SELECT rowid, {names} FROM {}{filter} ORDER BY rowid LIMIT {} OFFSET {}",
            quote(&table),
            limit.max(0),
            offset.max(0)
        );
        let n = columns.len();
        let rows = self
            .conn
            .prepare(&query)
            .and_then(|mut s| {
                s.query_map(params_from_iter(&like), |r| {
                    Ok(Row {
                        rowid: r.get(0)?,
                        cells: (1..=n)
                            .map(|i| r.get_ref(i).map(Cell::of))
                            .collect::<rusqlite::Result<_>>()?,
                    })
                })?
                .collect()
            })
            .map_err(sql)?;
        Ok(Page {
            table,
            columns,
            rows,
            total,
        })
    }

    /// The cell of `column` in the row `rowid` of `table`; the names must be checked already.
    pub(crate) fn cell(&self, table: &str, rowid: i64, column: &str) -> Result<Cell> {
        self.conn
            .query_row(
                &format!("SELECT {} FROM {} WHERE rowid = ?1", quote(column), quote(table)),
                [rowid],
                |r| r.get_ref(0).map(Cell::of),
            )
            .map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Error::Other(format!("{table} has no row {rowid}")),
                e => sql(e),
            })
    }

    /// Whether `table` exists and has `column`, matched without regard to case.
    pub(crate) fn has_column(&self, table: &str, column: &str) -> bool {
        self.columns(table)
            .is_ok_and(|cols| cols.iter().any(|c| c.name.eq_ignore_ascii_case(column)))
    }

    /// Every column of the row `rowid` of `table`, by name.
    pub(crate) fn row(&self, table: &str, rowid: i64) -> Result<Vec<(String, Cell)>> {
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT * FROM {} WHERE rowid = ?1", quote(table)))
            .map_err(sql)?;
        let names: Vec<String> = stmt.column_names().map(str::to_owned).collect();
        stmt.query_row([rowid], |r| {
            (0..names.len())
                .map(|i| r.get_ref(i).map(|v| (names[i].clone(), Cell::of(v))))
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Error::Other(format!("{table} has no row {rowid}")),
            e => sql(e),
        })
    }

    /// Whether a foreign key of any table points at `table`.
    pub(crate) fn referenced(&self, table: &str) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sqlite_master m, pragma_foreign_key_list(m.name) f \
                 WHERE m.type = 'table' AND f.\"table\" = ?1 COLLATE NOCASE)",
                [table],
                |r| r.get(0),
            )
            .map_err(sql)
    }

    /// Every foreign key that points at nothing, as (table, rowid, parent table).
    pub(crate) fn broken_links(&self) -> Result<Vec<(String, i64, String)>> {
        self.conn
            .prepare("PRAGMA foreign_key_check")
            .and_then(|mut s| {
                s.query_map([], |r| {
                    Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(-1), r.get(2)?))
                })?
                .collect()
            })
            .map_err(sql)
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        if let Ok(memory) = Connection::open_in_memory() {
            drop(std::mem::replace(&mut self.conn, memory));
        }
        std::fs::remove_file(&self.path).ok();
        std::fs::remove_file(self.path.with_extension("db-journal")).ok();
    }
}
