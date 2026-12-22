//! The game database: `Content/Database/Volta.uasset` holds the whole of it as an SQLite file, which new careers
//! copy. A build reads the player's own copy, runs every `db` record's change on it in load order and packages the
//! result as a new Volta.uasset for the generated container.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use rusqlite::config::DbConfig;
use rusqlite::fallible_iterator::FallibleIterator as _;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::{Connection, types::Value as Sql};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use swofty_formats::unreal::zen;

use super::build::stock::{Paks, Stock};
use super::game_sqlite::{self, Found};
use super::seasons::juniors;
use crate::{Error, Result, io_err};

/// The package below the mount root.
pub const PACKAGE: &str = "F1Manager24/Content/Database/Volta.uasset";
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

/// Where the SQLite file sits in a Volta package: from its magic, as long as its header says.
pub fn sqlite_range(package: &[u8]) -> Result<Range<usize>> {
    let start = memchr::memmem::find(package, SQLITE_MAGIC)
        .ok_or_else(|| Error::Other(format!("{PACKAGE} holds no SQLite database")))?;
    let header = package
        .get(start..start + 100)
        .ok_or_else(|| Error::Other(format!("{PACKAGE}: the database header is cut short")))?;
    let page = match u16::from_be_bytes([header[16], header[17]]) {
        1 => 65536,
        n => usize::from(n),
    };
    let pages = u32::from_be_bytes(header[28..32].try_into().expect("4 bytes")) as usize;
    let end = start + page * pages;
    if page < 512 || pages == 0 || end > package.len() {
        return Err(Error::Other(format!(
            "{PACKAGE}: the database header gives {pages} pages of {page} bytes, more than the package holds"
        )));
    }
    Ok(start..end)
}

/// The player's own Volta package.
pub fn stock_package(game_dir: &Path) -> Result<Vec<u8>> {
    Paks::new(game_dir).package(PACKAGE)
}

/// The SQLite bytes of the player's own game database.
pub fn stock_db(game_dir: &Path) -> Result<Vec<u8>> {
    let package = stock_package(game_dir)?;
    let range = sqlite_range(&package)?;
    Ok(package[range].to_vec())
}

/// A Volta package like `stock` with the database `db` in place of its own, of any size: the export's byte array
/// that holds the SQLite file is swapped and the package's export offsets follow. A package that doesn't read as a
/// zen package takes a database no larger than its own in place, the rest zeroed, which SQLite ignores past the
/// page count in its header.
pub fn package(stock: &[u8], db: &[u8]) -> Result<Vec<u8>> {
    let parsed = match zen::Package::parse(stock) {
        Ok(p) => p,
        Err(e) => return in_place(stock, db, &e.to_string()),
    };
    for export in 0..parsed.exports().len() {
        if let Some(at) = parsed.find_byte_array(export, SQLITE_MAGIC)? {
            return Ok(parsed.replace_byte_array(export, at, db)?);
        }
    }
    Err(Error::Other(format!(
        "{PACKAGE}: no export holds an SQLite database"
    )))
}

fn in_place(stock: &[u8], db: &[u8], why: &str) -> Result<Vec<u8>> {
    let range = sqlite_range(stock)?;
    if db.len() > range.len() {
        return Err(Error::Other(format!(
            "the changed database is {} bytes, more than the {} the game's own holds, and {PACKAGE} doesn't read as a zen package to grow it ({why})",
            db.len(),
            range.len()
        )));
    }
    let mut out = stock.to_vec();
    out[range.start..range.start + db.len()].copy_from_slice(db);
    out[range.start + db.len()..range.end].fill(0);
    Ok(out)
}

/// `UPDATE table SET values WHERE` every column of `where` holds its value; matching no row is an error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub table: String,
    #[serde(rename = "where")]
    pub matching: BTreeMap<String, Value>,
    pub values: BTreeMap<String, Value>,
}

/// What an insert does with a row whose key is taken, as SQLite's `INSERT OR ...`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Or {
    Replace,
    Ignore,
}

/// `INSERT` each of `rows` into `table`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Insert {
    pub table: String,
    pub rows: Vec<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub or: Option<Or>,
}

/// One change to the game database.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    /// SQL texts run in turn, each one or more statements.
    Sql(Vec<String>),
    Set(Set),
    Insert(Insert),
}

/// A change with what a warning names it by: the record and the file it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    /// The record's id, `<addon>/<key>`.
    pub id: String,
    pub file: String,
    pub change: Change,
}

/// A change that was left out, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub id: String,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub db: Vec<u8>,
    /// The ids of the changes that went in.
    pub applied: Vec<String>,
    pub failed: Vec<Failed>,
    /// The changes left out because the game's SQLite can't read what they add. A build with one is made again without
    /// its addon's changes ([`super::build::held::Held`]).
    pub unreadable: Vec<Failed>,
    /// Lines for the log: changes that went in corrected, or that the game may not run.
    pub notes: Vec<String>,
}

/// Runs `changes` on `db` in order, each in a savepoint of its own, so a change that fails is left out whole and the
/// rest still apply. Every change runs under [`guard`]. `work` is a folder for the database file while it changes.
pub fn apply(db: &[u8], changes: &[Named], work: &Path) -> Result<Applied> {
    std::fs::create_dir_all(work).map_err(io_err(work))?;
    let path = work.join("volta.db");
    for leftover in [path.clone(), path.with_extension("db-journal")] {
        if leftover.exists() {
            std::fs::remove_file(&leftover).map_err(io_err(&leftover))?;
        }
    }
    std::fs::write(&path, db).map_err(io_err(&path))?;
    let mut applied = Vec::new();
    let mut failed = Vec::new();
    let mut unreadable: Vec<Failed> = Vec::new();
    let mut notes = Vec::new();
    {
        let mut conn = Connection::open(&path)
            .map_err(|e| Error::Other(format!("{}: open working database: {e}", path.display())))?;
        guard(&conn).map_err(sql_err(&path))?;
        let mut schema = game_sqlite::schema(&conn).map_err(sql_err(&path))?;
        for named in changes {
            conn.execute_batch("SAVEPOINT swofty_change")
                .map_err(sql_err(&path))?;
            allow_only_changes(&mut conn, true).map_err(sql_err(&path))?;
            let mut result = run(&conn, &named.change);
            allow_only_changes(&mut conn, false).map_err(sql_err(&path))?;
            let mut refused = false;
            if result.is_ok() {
                if juniors::mend(&conn)? {
                    notes.push(format!("{}: its {} is corrected", named.id, juniors::NAME));
                }
                match game_sqlite::check(&conn, &schema).map_err(sql_err(&path))? {
                    Found::Nothing => {}
                    Found::Doubt(what) => notes.push(format!("{}: {what}", named.id)),
                    Found::Unreadable(why) => {
                        refused = true;
                        result = Err(why);
                    }
                }
            }
            match result {
                Ok(()) => {
                    conn.execute_batch("RELEASE swofty_change")
                        .map_err(sql_err(&path))?;
                    schema = game_sqlite::schema(&conn).map_err(sql_err(&path))?;
                    applied.push(named.id.clone());
                }
                Err(e) => {
                    conn.execute_batch("ROLLBACK TO swofty_change; RELEASE swofty_change")
                        .map_err(sql_err(&path))?;
                    let list = match refused {
                        true => &mut unreadable,
                        false => &mut failed,
                    };
                    list.push(Failed {
                        id: named.id.clone(),
                        error: format!("{}: {e}", named.file),
                    });
                }
            }
        }
        conn.close().map_err(|(_, e)| sql_err(&path)(e))?;
    }
    if !applied.is_empty() {
        let conn = Connection::open(&path)
            .map_err(|e| Error::Other(format!("{}: reopen working database: {e}", path.display())))?;
        compact(&conn, &path)?;
        conn.close().map_err(|(_, e)| sql_err(&path)(e))?;
    }
    let db = std::fs::read(&path).map_err(io_err(&path))?;
    std::fs::remove_file(&path).map_err(io_err(&path))?;
    Ok(Applied {
        db,
        applied,
        failed,
        unreadable,
        notes,
    })
}

/// Compacts a generated Volta database without requiring a writable system temp directory.
pub(super) fn compact(conn: &Connection, path: &Path) -> Result<()> {
    conn.execute_batch("PRAGMA temp_store = MEMORY; VACUUM")
        .map_err(|e| Error::Other(format!("{}: compact database: {e}", path.display())))
}

/// The pragmas an addon's SQL may run: ones that only describe the schema.
const PRAGMAS: &[&str] = &[
    "table_info",
    "table_xinfo",
    "table_list",
    "index_list",
    "index_info",
    "index_xinfo",
    "foreign_key_list",
    "foreign_key_check",
    "integrity_check",
    "quick_check",
];

/// SQLite's own SQL functions (core, aggregate, window, date and time, JSON and math), the only ones an addon's SQL
/// may call.
const FUNCTIONS: &[&str] = &[
    "abs",
    "changes",
    "char",
    "coalesce",
    "concat",
    "concat_ws",
    "format",
    "glob",
    "hex",
    "if",
    "ifnull",
    "iif",
    "instr",
    "last_insert_rowid",
    "length",
    "like",
    "likelihood",
    "likely",
    "lower",
    "ltrim",
    "max",
    "min",
    "nullif",
    "octet_length",
    "printf",
    "quote",
    "random",
    "randomblob",
    "replace",
    "round",
    "rtrim",
    "sign",
    "soundex",
    "substr",
    "substring",
    "total_changes",
    "trim",
    "typeof",
    "unhex",
    "unicode",
    "unlikely",
    "upper",
    "zeroblob",
    "avg",
    "count",
    "group_concat",
    "string_agg",
    "sum",
    "total",
    "date",
    "time",
    "datetime",
    "julianday",
    "unixepoch",
    "strftime",
    "timediff",
    "current_date",
    "current_time",
    "current_timestamp",
    "json",
    "jsonb",
    "json_array",
    "json_array_length",
    "json_each",
    "json_error_position",
    "json_extract",
    "json_group_array",
    "json_group_object",
    "json_insert",
    "json_object",
    "json_patch",
    "json_pretty",
    "json_quote",
    "json_remove",
    "json_replace",
    "json_set",
    "json_tree",
    "json_type",
    "json_valid",
    "acos",
    "acosh",
    "asin",
    "asinh",
    "atan",
    "atan2",
    "atanh",
    "ceil",
    "ceiling",
    "cos",
    "cosh",
    "degrees",
    "exp",
    "floor",
    "ln",
    "log",
    "log10",
    "log2",
    "mod",
    "pi",
    "pow",
    "power",
    "radians",
    "sin",
    "sinh",
    "sqrt",
    "tan",
    "tanh",
    "trunc",
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
    "first_value",
    "last_value",
    "nth_value",
];

/// What SQL from an addon may do on the database copy: read and change its tables, nothing else. ATTACH and DETACH
/// (and so `VACUUM INTO`, which attaches its target), transactions and savepoints (each change has its own), any
/// pragma but the schema-describing ones, virtual tables and any function outside SQLite's own are refused.
fn addon_sql(ctx: AuthContext<'_>) -> Authorization {
    match ctx.action {
        AuthAction::Pragma { pragma_name, .. }
            if PRAGMAS.contains(&pragma_name.to_ascii_lowercase().as_str()) =>
        {
            Authorization::Allow
        }
        AuthAction::Function { function_name } => {
            let name = function_name.to_ascii_lowercase();
            match FUNCTIONS.contains(&name.as_str()) || name.starts_with("sqlite_") {
                true => Authorization::Allow,
                false => Authorization::Deny,
            }
        }
        AuthAction::Pragma { .. }
        | AuthAction::Attach { .. }
        | AuthAction::Detach { .. }
        | AuthAction::Transaction { .. }
        | AuthAction::Savepoint { .. }
        | AuthAction::CreateVtable { .. }
        | AuthAction::DropVtable { .. }
        | AuthAction::Unknown { .. } => Authorization::Deny,
        _ => Authorization::Allow,
    }
}

/// Locks a connection to a database copy down for SQL the launcher didn't write: no attached databases, so no file
/// but the copy is ever opened, and defensive mode, so the schema can't be corrupted on purpose. [`apply`] adds the
/// authorizer of [`addon_sql`] around each change; any other place that runs SQL from an addon or a player does the
/// same.
pub fn guard(conn: &Connection) -> rusqlite::Result<()> {
    conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    Ok(())
}

/// Turns the authorizer of [`addon_sql`] on or off.
pub fn allow_only_changes(conn: &mut Connection, on: bool) -> rusqlite::Result<()> {
    match on {
        true => conn.authorizer(Some(addon_sql)),
        false => conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>),
    }
}

fn sql_err(path: &Path) -> impl FnOnce(rusqlite::Error) -> Error + '_ {
    move |e| Error::Other(format!("{}: {e}", path.display()))
}

/// Makes `change` on `conn`; the error says which statement failed.
pub(crate) fn run(conn: &Connection, change: &Change) -> std::result::Result<(), String> {
    match change {
        Change::Sql(texts) => texts.iter().enumerate().try_for_each(|(i, t)| {
            run_sql(conn, t).map_err(|e| match texts.len() {
                1 => e,
                _ => format!("sql[{i}]: {e}"),
            })
        }),
        Change::Set(set) => run_set(conn, set),
        Change::Insert(insert) => run_insert(conn, insert),
    }
}

/// Every statement of `text` in turn, stepped to its end; an error names the statement.
fn run_sql(conn: &Connection, text: &str) -> std::result::Result<(), String> {
    let mut batch = rusqlite::Batch::new(conn, text);
    let mut n = 0;
    loop {
        n += 1;
        let mut stmt = match batch.next() {
            Ok(Some(s)) => s,
            Ok(None) => return Ok(()),
            Err(e) => return Err(format!("statement {n}: {e}")),
        };
        let mut rows = stmt.raw_query();
        loop {
            match rows.next() {
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(e) => {
                    drop(rows);
                    let shown = stmt.expanded_sql().unwrap_or_default();
                    return Err(format!("statement {n} ({}): {e}", shown.trim()));
                }
            }
        }
    }
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn sql_value(v: &Value) -> std::result::Result<Sql, String> {
    Ok(match v {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Sql::Integer(i),
            None => Sql::Real(n.as_f64().unwrap_or_default()),
        },
        Value::String(s) => Sql::Text(s.clone()),
        other => return Err(format!("{other} is not a value a column holds")),
    })
}

fn params<'a>(values: impl Iterator<Item = &'a Value>) -> std::result::Result<Vec<Sql>, String> {
    values.map(sql_value).collect()
}

fn run_set(conn: &Connection, set: &Set) -> std::result::Result<(), String> {
    if set.values.is_empty() {
        return Err(format!("the set on {} gives no column a value", set.table));
    }
    if set.matching.is_empty() {
        return Err(format!("the set on {} has no where to pick its rows", set.table));
    }
    let assign: Vec<String> = set.values.keys().map(|f| format!("{} = ?", quote(f))).collect();
    let pick: Vec<String> = set.matching.keys().map(|k| format!("{} = ?", quote(k))).collect();
    let sql = format!(
        "UPDATE {} SET {} WHERE {}",
        quote(&set.table),
        assign.join(", "),
        pick.join(" AND ")
    );
    let params = params(set.values.values().chain(set.matching.values()))?;
    let changed = conn
        .execute(&sql, rusqlite::params_from_iter(params))
        .map_err(|e| format!("{sql}: {e}"))?;
    if changed == 0 {
        return Err(format!(
            "the set on {} matches no row where {}",
            set.table,
            serde_json::to_string(&set.matching).unwrap_or_default()
        ));
    }
    Ok(())
}

fn run_insert(conn: &Connection, insert: &Insert) -> std::result::Result<(), String> {
    if insert.rows.is_empty() {
        return Err(format!("the insert into {} has no rows", insert.table));
    }
    let verb = match insert.or {
        None => "INSERT",
        Some(Or::Replace) => "INSERT OR REPLACE",
        Some(Or::Ignore) => "INSERT OR IGNORE",
    };
    for (n, row) in insert.rows.iter().enumerate() {
        if row.is_empty() {
            return Err(format!(
                "row {} of the insert into {} has no columns",
                n + 1,
                insert.table
            ));
        }
        let columns: Vec<String> = row.keys().map(|c| quote(c)).collect();
        let marks = vec!["?"; row.len()].join(", ");
        let sql = format!(
            "{verb} INTO {} ({}) VALUES ({marks})",
            quote(&insert.table),
            columns.join(", ")
        );
        let params = params(row.values())?;
        conn.execute(&sql, rusqlite::params_from_iter(params))
            .map_err(|e| format!("row {} of the insert into {}: {e}", n + 1, insert.table))?;
    }
    Ok(())
}
