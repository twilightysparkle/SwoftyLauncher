//! The game database's tables of data about each track: every table whose `TrackID` refers to `Races_Tracks`, but
//! for the ones that hold events at a track or a career's history there, and the two the applier writes itself. A
//! slot built from a base track takes the base's rows of each, so a slot the stock game leaves out of its calendar has
//! no holes the season generator could walk into. Columns that only name a track in a record (`FirstWinTrackID`) are
//! not keys and stay.

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::super::build::stock::Stock;
use super::super::volta;
use crate::{Error, Result};

/// Tables with a `TrackID` that are not data about the track: the races of past seasons and pre-season testing
/// (events held there), what a career writes as it races there (the board's confidence after each race, the power
/// unit parts each car used), and the calendar and track rows the applier writes itself.
pub const NOT_TRACK_DATA: [&str; 6] = [
    "Races",
    "Seasons_PreSeasonTesting",
    "Board_Confidence_RaceHistory",
    "Parts_PowertrainRaceHistoryData",
    "Races_Templates",
    "Races_Tracks",
];

/// A table of data about each track and the columns a copy of a track's rows takes: all but `TrackID` and the
/// table's own row id, which a copied row gets anew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub columns: Vec<String>,
}

impl Table {
    /// The SQL that gives `slot` copies of `base`'s rows in place of its own.
    pub fn mirror(&self, slot: u32, base: u32) -> String {
        let name = quote(&self.name);
        let columns: String = self.columns.iter().map(|c| format!(", {}", quote(c))).collect();
        format!(
            "DELETE FROM {name} WHERE TrackID = {slot}; INSERT INTO {name} (TrackID{columns}) \
             SELECT {slot}{columns} FROM {name} WHERE TrackID = {base}"
        )
    }
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The tables of data about each track in `conn`, by name.
pub fn track_tables(conn: &Connection) -> rusqlite::Result<Vec<Table>> {
    let names: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for name in names {
        if NOT_TRACK_DATA.contains(&name.as_str()) {
            continue;
        }
        let keyed = conn
            .prepare("SELECT 1 FROM pragma_foreign_key_list(?1) WHERE \"table\" = 'Races_Tracks' AND \"from\" = 'TrackID'")?
            .exists([&name])?;
        if !keyed {
            continue;
        }
        let info: Vec<(String, String, i64)> = conn
            .prepare("SELECT name, type, pk FROM pragma_table_info(?1) ORDER BY cid")?
            .query_map([&name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let keys: Vec<&(String, String, i64)> = info.iter().filter(|c| c.2 > 0).collect();
        let row_id = match keys.as_slice() {
            [(column, kind, _)] if kind.eq_ignore_ascii_case("INTEGER") => Some(column.as_str()),
            _ => None,
        };
        let columns = info
            .iter()
            .map(|c| c.0.clone())
            .filter(|c| c != "TrackID" && Some(c.as_str()) != row_id)
            .collect();
        out.push(Table { name, columns });
    }
    Ok(out)
}

/// The tables of data about each track in the player's own game database, read through a copy in `work`.
pub fn stock_tables(stock: &dyn Stock, work: &Path) -> Result<Vec<Table>> {
    let package = stock.package(volta::PACKAGE)?;
    let range = volta::sqlite_range(&package)?;
    std::fs::create_dir_all(work).map_err(|e| Error::Other(format!("{}: {e}", work.display())))?;
    let path = work.join("track-tables.db");
    std::fs::write(&path, &package[range]).map_err(|e| Error::Other(format!("{}: {e}", path.display())))?;
    let tables = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|conn| track_tables(&conn))
        .map_err(|e| Error::Other(format!("the game database's track tables: {e}")));
    std::fs::remove_file(&path).ok();
    tables
}
