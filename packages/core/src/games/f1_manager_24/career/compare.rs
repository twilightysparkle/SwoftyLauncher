//! Two careers side by side: every row and cell their databases hold differently, table by table, such as what a
//! day in the game changed or what another tool wrote.

use serde::Serialize;

use super::db::{Cell, Db, quote, sql};
use crate::Result;

/// One difference between two databases: a cell with another value, or a row only one of them has.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Diff {
    pub table: String,
    pub rowid: i64,
    pub what: Differs,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Differs {
    Cell { column: String, a: Cell, b: Cell },
    OnlyA,
    OnlyB,
}

/// How the rows of `a` and `b` differ, table by table; a table only one of them has is one difference with rowid 0.
/// Stops at `limit` differences.
pub(super) fn compare(a: &Db, b: &Db, limit: usize) -> Result<Vec<Diff>> {
    a.conn
        .execute("ATTACH DATABASE ?1 AS other", [b.path().to_string_lossy()])
        .map_err(sql)?;
    let out = differences(a, b, limit);
    a.conn.execute_batch("DETACH DATABASE other").map_err(sql)?;
    out
}

fn differences(a: &Db, b: &Db, limit: usize) -> Result<Vec<Diff>> {
    let mut out = Vec::new();
    let theirs: Vec<String> = b.tables()?.into_iter().map(|t| t.name).collect();
    let ours: Vec<String> = a.tables()?.into_iter().map(|t| t.name).collect();
    for name in ours.iter().filter(|n| !theirs.contains(n)) {
        out.push(only(name, Differs::OnlyA));
    }
    for name in theirs.iter().filter(|n| !ours.contains(n)) {
        out.push(only(name, Differs::OnlyB));
    }
    for name in ours.iter().filter(|n| theirs.contains(n)) {
        if out.len() >= limit {
            break;
        }
        table(a, b, name, limit, &mut out)?;
    }
    out.truncate(limit);
    Ok(out)
}

/// Equal, or the same number held as an integer in one and a real in the other, as SQL compares them.
fn same(x: &Cell, y: &Cell) -> bool {
    x == y
        || matches!((x, y), (Cell::Int(_) | Cell::Real(_), Cell::Int(_) | Cell::Real(_)) if x.real() == y.real())
}

fn only(table: &str, what: Differs) -> Diff {
    Diff {
        table: table.into(),
        rowid: 0,
        what,
    }
}

fn table(a: &Db, b: &Db, name: &str, limit: usize, out: &mut Vec<Diff>) -> Result<()> {
    let theirs: Vec<String> = b.columns(name)?.into_iter().map(|c| c.name).collect();
    let columns: Vec<String> = a
        .columns(name)?
        .into_iter()
        .map(|c| c.name)
        .filter(|c| theirs.contains(c))
        .collect();
    let t = quote(name);
    let differs = match columns.is_empty() {
        true => "0".to_owned(),
        false => columns
            .iter()
            .map(|c| format!("x.{c} IS NOT y.{c}", c = quote(c)))
            .collect::<Vec<_>>()
            .join(" OR "),
    };
    let picks: Vec<String> = columns
        .iter()
        .flat_map(|c| [format!("x.{}", quote(c)), format!("y.{}", quote(c))])
        .collect();
    let query = format!(
        "SELECT x.rowid, y.rowid IS NULL{} FROM main.{t} x LEFT JOIN other.{t} y ON y.rowid = x.rowid \
         WHERE y.rowid IS NULL OR {differs} ORDER BY x.rowid",
        picks.iter().map(|p| format!(", {p}")).collect::<String>()
    );
    let mut stmt = a.conn.prepare(&query).map_err(sql)?;
    let mut rows = stmt.query([]).map_err(sql)?;
    while let Some(r) = rows.next().map_err(sql)? {
        if out.len() >= limit {
            return Ok(());
        }
        let rowid: i64 = r.get(0).map_err(sql)?;
        if r.get::<_, bool>(1).map_err(sql)? {
            out.push(Diff {
                table: name.into(),
                rowid,
                what: Differs::OnlyA,
            });
            continue;
        }
        for (i, column) in columns.iter().enumerate() {
            let x = Cell::of(r.get_ref(2 + 2 * i).map_err(sql)?);
            let y = Cell::of(r.get_ref(3 + 2 * i).map_err(sql)?);
            if !same(&x, &y) {
                out.push(Diff {
                    table: name.into(),
                    rowid,
                    what: Differs::Cell {
                        column: column.clone(),
                        a: x,
                        b: y,
                    },
                });
            }
        }
    }
    let added: Vec<i64> = a
        .conn
        .prepare(&format!(
            "SELECT rowid FROM other.{t} WHERE rowid NOT IN (SELECT rowid FROM main.{t}) ORDER BY rowid"
        ))
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(sql)?;
    for rowid in added {
        out.push(Diff {
            table: name.into(),
            rowid,
            what: Differs::OnlyB,
        });
    }
    Ok(())
}
