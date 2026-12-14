//! Edits to a career database: cells set by table, rowid and column, and rows added and taken away. A cell is
//! checked against the column's type and the values the game takes, and every write runs in one transaction that is
//! rolled back when it leaves a foreign key pointing at nothing or breaks a rule of the season.

use rusqlite::params_from_iter;
use rusqlite::types::Value as SqlValue;
use serde::{Deserialize, Serialize};

use super::db::{Affinity, Cell, Column, Db, quote, sql};
use super::names;
use crate::{Error, Result};

/// One cell to change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    pub table: String,
    pub rowid: i64,
    pub column: String,
    #[serde(with = "cell_json")]
    pub value: Cell,
}

/// What a change did to the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Did {
    /// Set the cell `edit` names to its value; `before` is the value it had.
    Set,
    /// Added the row `edit.rowid` of `edit.table`, which held `row`.
    Insert,
    /// Took away the row `edit.rowid` of `edit.table`, which held `row`.
    Delete,
}

/// A change made to the database, with what it replaced.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Change {
    pub edit: Edit,
    pub before: Cell,
    /// What the change is to a player, such as `Lewis Hamilton: Cornering`.
    pub label: String,
    pub did: Did,
    /// Every column of the row an insert added or a delete took away, by name, so either can be undone.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub row: Vec<(String, Cell)>,
}

impl Change {
    /// A cell set from `before` to `edit`'s value.
    pub fn set(edit: Edit, before: Cell, label: impl Into<String>) -> Change {
        Change {
            edit,
            before,
            label: label.into(),
            did: Did::Set,
            row: Vec::new(),
        }
    }

    /// The row `rowid` of `table`, which holds `row`, added (`Did::Insert`) or taken away (`Did::Delete`).
    pub fn of_row(
        did: Did,
        table: &str,
        rowid: i64,
        row: Vec<(String, Cell)>,
        label: impl Into<String>,
    ) -> Change {
        Change {
            edit: Edit {
                table: table.into(),
                rowid,
                column: String::new(),
                value: Cell::Null,
            },
            before: Cell::Null,
            label: label.into(),
            did,
            row,
        }
    }
}

/// What the game takes in a column beyond its SQL type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Check {
    /// A number from the first to the second.
    Range(f64, f64),
    /// A number between the values of two other columns of the same row.
    Between(&'static str, &'static str),
    /// A name: a key, or text the game shows as it is.
    Name,
    /// 0 or 1.
    Bool,
    /// Text that isn't empty.
    Filled,
    /// A game day in the year in another column of the same row.
    DayIn(&'static str),
    /// One of the weather states the game rolls: 1, 2, 4, 8, 16 or 32.
    Weather,
}

/// How a value typed by a player reads: the field's kind on the editor's page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hint {
    Plain,
    /// `YYYY-MM-DD` or a day number.
    Day,
    /// A name written as the game's literal.
    Name,
    Bool,
    /// A percentage, kept as a fraction: 55 or 55% is 0.55.
    Percent,
}

const RULES: &[(&str, &str, Check)] = &[
    ("Player", "FirstName", Check::Filled),
    ("Player", "LastName", Check::Filled),
    ("Board_Confidence", "Confidence", Check::Range(0.0, 100.0)),
    ("Staff_BasicData", "FirstName", Check::Name),
    ("Staff_BasicData", "LastName", Check::Name),
    ("Staff_BasicData", "DOB", Check::Range(0.0, 80_000.0)),
    ("Staff_DriverData", "DriverCode", Check::Name),
    ("Staff_DriverData", "Improvability", Check::Range(0.0, 100.0)),
    ("Staff_DriverData", "Aggression", Check::Range(0.0, 100.0)),
    ("Staff_DriverData", "Marketability", Check::Range(0.0, 100.0)),
    (
        "Staff_DriverData",
        "TargetMarketability",
        Check::Range(0.0, 100.0),
    ),
    ("Staff_DriverData", "HasSuperLicense", Check::Bool),
    ("Staff_PerformanceStats", "Val", Check::Range(0.0, 100.0)),
    ("Staff_PerformanceStats", "Max", Check::Range(0.0, 100.0)),
    ("Staff_GameData", "Retired", Check::Bool),
    ("Staff_GameData", "RetirementAge", Check::Range(16.0, 90.0)),
    ("Staff_State", "Mentality", Check::Range(0.0, 100.0)),
    ("Staff_Contracts", "Salary", Check::Range(0.0, 1e10)),
    ("Staff_Contracts", "StartingBonus", Check::Range(0.0, 1e10)),
    ("Staff_Contracts", "RaceBonus", Check::Range(0.0, 1e10)),
    ("Staff_Contracts", "EndSeason", Check::Range(2000.0, 2100.0)),
    ("Staff_Contracts", "PosInTeam", Check::Range(1.0, 20.0)),
    ("Finance_TeamBalance", "Balance", Check::Range(-1e12, 1e12)),
    ("Buildings_HQ", "DegradationValue", Check::Range(0.0, 1.0)),
    ("Parts_Items", "Condition", Check::Range(0.0, 1.0)),
    ("Races", "Day", Check::DayIn("SeasonID")),
    ("Races", "RainPractice", Check::Range(0.0, 1.0)),
    ("Races", "RainQualifying", Check::Range(0.0, 1.0)),
    ("Races", "RainRace", Check::Range(0.0, 1.0)),
    ("Races", "TemperaturePractice", Check::Range(-10.0, 60.0)),
    ("Races", "TemperatureQualifying", Check::Range(-10.0, 60.0)),
    ("Races", "TemperatureRace", Check::Range(-10.0, 60.0)),
    ("Races", "WeatherStatePractice", Check::Weather),
    ("Races", "WeatherStateQualifying", Check::Weather),
    ("Races", "WeatherStateRace", Check::Weather),
    ("Staff_PitCrew_PerformanceStats", "Val", Check::Range(0.0, 100.0)),
    (
        "Regulations_Enum_Changes",
        "CurrentValue",
        Check::Between("MinValue", "MaxValue"),
    ),
];

/// Rules the database keeps after a write, by the table each is about: each query names the first thing that breaks
/// it, or nothing. A write fails when it breaks one the database kept before; a rule over a table the database
/// doesn't have is kept.
const TABLE_RULES: &[(&str, &str)] = &[
    (
        "Races",
        "SELECT 'two races of ' || SeasonID || ' are on ' || Day FROM Races GROUP BY SeasonID, Day \
         HAVING count(*) > 1 ORDER BY SeasonID DESC LIMIT 1",
    ),
    (
        "Races",
        "SELECT 'a track is on the calendar of ' || SeasonID || ' twice' FROM Races \
         WHERE RaceID NOT IN (SELECT RaceID FROM temp.added_rounds) GROUP BY SeasonID, TrackID \
         HAVING count(*) > 1 ORDER BY SeasonID DESC LIMIT 1",
    ),
    (
        "Races",
        "SELECT 'two races of ' || a.SeasonID || ' are ' || abs(a.Day - b.Day) || ' days apart' FROM Races a \
         JOIN Races b ON b.SeasonID = a.SeasonID AND b.RaceID > a.RaceID \
         WHERE abs(a.Day - b.Day) BETWEEN 1 AND 5 ORDER BY a.SeasonID DESC LIMIT 1",
    ),
    (
        "Parts_TeamHistory",
        "SELECT t.TeamName || ' builds its own engines' FROM Parts_TeamHistory th \
         JOIN Parts_Enum_EngineManufacturers em ON em.TeamID = th.TeamID JOIN Teams t ON t.TeamID = th.TeamID \
         WHERE th.EngineManufacturer <> em.Value LIMIT 1",
    ),
    (
        "Staff_Contracts",
        "SELECT 'two drivers have seat ' || c.PosInTeam || ' of ' || t.TeamName FROM Staff_Contracts c \
         JOIN Staff_GameData g ON g.StaffID = c.StaffID JOIN Teams t ON t.TeamID = c.TeamID \
         WHERE c.ContractType = 0 AND g.StaffType = 0 AND c.PosInTeam IN (1, 2) \
         GROUP BY c.TeamID, c.PosInTeam HAVING count(*) > 1 LIMIT 1",
    ),
];

/// The game's rule for a column, when the editor knows one.
pub fn rule(table: &str, column: &str) -> Option<Check> {
    RULES
        .iter()
        .find(|(t, c, _)| t.eq_ignore_ascii_case(table) && c.eq_ignore_ascii_case(column))
        .map(|&(_, _, r)| r)
}

/// Reads a value typed for `column`.
pub fn parse(column: &Column, check: Option<Check>, hint: Hint, text: &str) -> Result<Cell> {
    let t = text.trim();
    let bad = |what: &str| Error::Other(format!("{}: {t:?} is not {what}", column.name));
    if t.is_empty() || t.eq_ignore_ascii_case("null") {
        if check == Some(Check::Name) || check == Some(Check::Filled) {
            return Err(Error::Other(format!("{} can't be empty", column.name)));
        }
        return Ok(Cell::Null);
    }
    if check == Some(Check::Name) || hint == Hint::Name {
        return match t.starts_with('[') && t.ends_with(']') {
            true => Ok(Cell::Text(t.to_owned())),
            false if names::literal_ok(t) => Ok(Cell::Text(names::literal(t))),
            false => Err(bad("a name (no | [ or ])")),
        };
    }
    if check == Some(Check::Bool) || hint == Hint::Bool {
        return match t.to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Ok(Cell::Int(1)),
            "0" | "false" | "no" | "off" => Ok(Cell::Int(0)),
            _ => Err(bad("yes or no")),
        };
    }
    if (hint == Hint::Day || matches!(check, Some(Check::DayIn(_))))
        && let Some(day) = names::day(t)
    {
        return Ok(Cell::Int(day));
    }
    let number = t.replace([',', '_', ' ', '$'], "");
    if hint == Hint::Percent {
        let n: f64 = number
            .trim_end_matches('%')
            .parse()
            .map_err(|_| bad("a percentage"))?;
        return Ok(Cell::Real(n / 100.0));
    }
    match column.affinity {
        Affinity::Text => Ok(Cell::Text(t.to_owned())),
        Affinity::Blob => Err(Error::Other(format!("{} holds binary data", column.name))),
        Affinity::Integer => number.parse().map(Cell::Int).map_err(|_| bad("a whole number")),
        Affinity::Real => number.parse().map(Cell::Real).map_err(|_| bad("a number")),
        Affinity::Numeric => match (number.parse::<i64>(), number.parse::<f64>()) {
            (Ok(i), _) => Ok(Cell::Int(i)),
            (_, Ok(r)) if r.is_finite() => Ok(Cell::Real(r)),
            _ if column.decl.to_ascii_uppercase().contains("DATE") => Ok(Cell::Text(t.to_owned())),
            _ => Err(bad("a number")),
        },
    }
}

/// Checks `edit` against the database's tables and the game's rules, without changing anything; gives the edit
/// with the table and column named as the database names them.
pub fn check(db: &Db, edit: &Edit) -> Result<Edit> {
    let table = db.table_name(&edit.table)?;
    let columns = db.columns(&table)?;
    let column = columns
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case(&edit.column))
        .ok_or_else(|| Error::Other(format!("{table} has no column {}", edit.column)))?;
    let at = format!("{table}.{}", column.name);
    let rowid_alias =
        column.decl.eq_ignore_ascii_case("INTEGER") && columns.iter().filter(|c| c.key).count() == 1;
    if column.key && (rowid_alias || db.referenced(&table)?) {
        return Err(Error::Other(format!(
            "{at} is part of the table's key, which other rows point at; the editor doesn't change it"
        )));
    }
    if column.affinity == Affinity::Blob || matches!(edit.value, Cell::Blob(_)) {
        return Err(Error::Other(format!(
            "{at} holds binary data, which the editor leaves alone"
        )));
    }
    let v = &edit.value;
    let fits = match (column.affinity, v) {
        (_, Cell::Null) => !column.not_null,
        (Affinity::Integer, Cell::Int(_)) | (Affinity::Text, Cell::Text(_)) => true,
        (Affinity::Real, Cell::Int(_) | Cell::Real(_)) => true,
        (Affinity::Numeric, _) => true,
        _ => false,
    };
    if !fits {
        return Err(Error::Other(match v {
            Cell::Null => format!("{at} can't be empty"),
            _ => format!("{at} doesn't take {:?}", v.text()),
        }));
    }
    let row = |col: &str| db.cell(&table, edit.rowid, col);
    row(&column.name)?;
    let out_of = |lo: f64, hi: f64| {
        Error::Other(format!(
            "{at} takes {} to {}, not {}",
            trim(lo),
            trim(hi),
            v.text()
        ))
    };
    match rule(&table, &column.name) {
        Some(Check::Range(lo, hi)) if v.real().is_some_and(|n| !(lo..=hi).contains(&n)) => {
            return Err(out_of(lo, hi));
        }
        Some(Check::Between(lo, hi)) => {
            if let (Some(lo), Some(hi), Some(n)) = (row(lo)?.real(), row(hi)?.real(), v.real())
                && !(lo..=hi).contains(&n)
            {
                return Err(out_of(lo, hi));
            }
        }
        Some(Check::Bool) if !matches!(v, Cell::Int(0 | 1) | Cell::Null) => {
            return Err(Error::Other(format!("{at} takes 0 or 1, not {}", v.text())));
        }
        Some(Check::Name) => {
            let Cell::Text(t) = v else {
                return Err(Error::Other(format!("{at} takes a name")));
            };
            if !(t.starts_with('[') && t.ends_with(']')) {
                return Err(Error::Other(format!(
                    "{at} takes a name key or the game's literal, such as {}",
                    names::literal("Lewis")
                )));
            }
        }
        Some(Check::Filled) if v.text().trim().is_empty() => {
            return Err(Error::Other(format!("{at} can't be empty")));
        }
        Some(Check::Weather) if !matches!(v, Cell::Int(1 | 2 | 4 | 8 | 16 | 32)) => {
            return Err(Error::Other(format!(
                "{at} takes a weather state: 1 sunny, 2 partly cloudy, 4 cloudy, 8 light rain, 16 rain or 32 \
                 heavy rain, not {}",
                v.text()
            )));
        }
        Some(Check::DayIn(year)) => {
            if let (Some(day), Some(year)) = (v.int(), row(year)?.int())
                && !names::date(day).starts_with(&format!("{year:04}-"))
            {
                return Err(Error::Other(format!(
                    "{at}: {} is not in {year}",
                    names::date(day)
                )));
            }
        }
        _ => {}
    }
    Ok(Edit {
        table,
        rowid: edit.rowid,
        column: column.name.clone(),
        value: v.clone(),
    })
}

fn trim(n: f64) -> String {
    match n.fract() == 0.0 && n.abs() < 1e15 {
        true => format!("{}", n as i64),
        false => format!("{n}"),
    }
}

/// Edits that keep a changed cell's partners in step: a car part's stat `Value` moves with its `UnitValue`, along
/// the line the save's other designs of that stat lie on; a session's rain flag follows its weather; and a team that
/// changes engine supplier this season gets that supplier's engine, ERS and gearbox on its car.
fn follow(db: &Db, edit: &Edit, before: &Cell) -> Result<Vec<Edit>> {
    match (edit.table.as_str(), edit.column.as_str()) {
        ("Parts_Designs_StatValues", "UnitValue") => follow_rating(db, edit, before),
        ("Races", column) if column.starts_with("WeatherState") => Ok(follow_weather(edit)),
        ("Parts_TeamHistory", "EngineManufacturer") => follow_engine(db, edit),
        _ => Ok(Vec::new()),
    }
}

fn follow_weather(edit: &Edit) -> Vec<Edit> {
    let Some(state) = edit.value.int() else {
        return Vec::new();
    };
    let session = edit.column.trim_start_matches("WeatherState");
    vec![Edit {
        table: edit.table.clone(),
        rowid: edit.rowid,
        column: format!("Rain{session}"),
        value: Cell::Int(i64::from(state >= 8)),
    }]
}

fn follow_engine(db: &Db, edit: &Edit) -> Result<Vec<Edit>> {
    let Some(maker) = edit.value.int() else {
        return Ok(Vec::new());
    };
    let found = db.conn.query_row(
        "SELECT th.TeamID, em.EngineDesignID, em.ErsDesignID, em.GearboxDesignID FROM Parts_TeamHistory th \
         JOIN Parts_Enum_EngineManufacturers em ON em.Value = ?2 \
         WHERE th.rowid = ?1 AND th.SeasonID = (SELECT CurrentSeason FROM Player_State)",
        rusqlite::params![edit.rowid, maker],
        |r| Ok((r.get::<_, i64>(0)?, [r.get::<_, i64>(1)?, r.get(2)?, r.get(3)?])),
    );
    let (team, sources) = match found {
        Ok(v) => v,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(Vec::new()),
        Err(e) => return Err(sql(e)),
    };
    let mut out = Vec::new();
    for (part, source) in sources.into_iter().enumerate() {
        let copies: Vec<(i64, f64, f64)> = db
            .conn
            .prepare(
                "SELECT mine.rowid, src.UnitValue, src.Value FROM Parts_Designs_StatValues src \
                 JOIN (SELECT DISTINCT DesignID FROM Parts_CarLoadout WHERE TeamID = ?1 AND PartType = ?2 \
                   AND DesignID IS NOT NULL AND DesignID <> ?3) l \
                 JOIN Parts_Designs_StatValues mine ON mine.DesignID = l.DesignID AND mine.PartStat = src.PartStat \
                 WHERE src.DesignID = ?3",
            )
            .and_then(|mut s| {
                s.query_map(rusqlite::params![team, part as i64, source], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?
                .collect()
            })
            .map_err(sql)?;
        for (rowid, unit, value) in copies {
            for (column, v) in [("UnitValue", unit), ("Value", value)] {
                out.push(Edit {
                    table: "Parts_Designs_StatValues".into(),
                    rowid,
                    column: column.into(),
                    value: Cell::Real(v),
                });
            }
        }
    }
    let payments: Vec<i64> = db
        .conn
        .prepare("SELECT rowid FROM Parts_EnginePurchase_MonthlyPayments WHERE TeamID = ?1")
        .and_then(|mut s| s.query_map([team], |r| r.get(0))?.collect())
        .unwrap_or_default();
    out.extend(payments.into_iter().map(|rowid| Edit {
        table: "Parts_EnginePurchase_MonthlyPayments".into(),
        rowid,
        column: "EngineManufacturerID".into(),
        value: Cell::Int(maker),
    }));
    Ok(out)
}

fn follow_rating(db: &Db, edit: &Edit, before: &Cell) -> Result<Vec<Edit>> {
    let (Some(new), Some(old)) = (edit.value.real(), before.real()) else {
        return Ok(Vec::new());
    };
    let points: Vec<(f64, f64)> = db
        .conn
        .prepare(
            "SELECT v.UnitValue, v.Value FROM Parts_Designs_StatValues v JOIN Parts_Designs d ON d.DesignID = v.DesignID \
             JOIN Parts_Designs_StatValues me ON me.rowid = ?1 JOIN Parts_Designs md ON md.DesignID = me.DesignID \
             WHERE v.PartStat = me.PartStat AND min(d.PartType, 3) = min(md.PartType, 3) AND v.rowid <> me.rowid",
        )
        .and_then(|mut s| s.query_map([edit.rowid], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    let Some(slope) = line(&points) else {
        return Ok(Vec::new());
    };
    let value = db.cell(&edit.table, edit.rowid, "Value")?;
    let Some(value) = value.real() else {
        return Ok(Vec::new());
    };
    Ok(vec![Edit {
        table: edit.table.clone(),
        rowid: edit.rowid,
        column: "Value".into(),
        value: Cell::Real(value + slope * (new - old)),
    }])
}

/// Whether a cell already holds `value`: the same value, or the same number as an integer or a real.
fn same(cell: &Cell, value: &Cell) -> bool {
    cell == value
        || matches!(
            (cell, value),
            (Cell::Int(_) | Cell::Real(_), Cell::Int(_) | Cell::Real(_)) if cell.real() == value.real()
        )
}

/// The slope of the line `points` lie on, when they lie on one.
fn line(points: &[(f64, f64)]) -> Option<f64> {
    let n = points.len() as f64;
    if points.len() < 2 {
        return None;
    }
    let (mx, my) = points
        .iter()
        .fold((0.0, 0.0), |(x, y), p| (x + p.0 / n, y + p.1 / n));
    let sxx: f64 = points.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let syy: f64 = points.iter().map(|p| (p.1 - my).powi(2)).sum();
    let sxy: f64 = points.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    if sxx <= f64::EPSILON || syy <= f64::EPSILON {
        return None;
    }
    let r2 = sxy * sxy / (sxx * syy);
    (r2 > 0.999).then_some(sxy / sxx)
}

fn broken_rules(db: &Db) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for (_, query) in TABLE_RULES {
        let found: Option<String> = match db.conn.query_row(query, [], |r| r.get(0)) {
            Ok(v) => Some(v),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(e) if e.to_string().contains("no such table") => None,
            Err(e) => return Err(sql(e)),
        };
        out.extend(found);
    }
    Ok(out)
}

/// Writes to a career database inside [`write`], keeping each change with what it replaced.
pub struct Writer<'a> {
    db: &'a mut Db,
    changes: Vec<Change>,
    label: String,
}

impl Writer<'_> {
    pub fn db(&self) -> &Db {
        self.db
    }

    /// The changes made so far, oldest first.
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// Names the changes that follow for a player, such as `Lewis Hamilton: Cornering`.
    pub fn label(&mut self, label: impl Into<String>) {
        self.label = label.into();
    }

    /// Keeps a change made to the database outside the writer, such as a bulk update, so the career counts as edited.
    pub fn noted(&mut self, edit: Edit, before: Cell) {
        let label = self.label.clone();
        self.changes.push(Change::set(edit, before, label));
    }

    /// Sets a cell, checked against its column and the game's rules, and the cells that move with it.
    pub fn set(&mut self, edit: &Edit) -> Result<()> {
        let edit = check(self.db, edit)?;
        if same(&self.db.cell(&edit.table, edit.rowid, &edit.column)?, &edit.value) {
            return Ok(());
        }
        let before = self.update(&edit)?;
        let follows = follow(self.db, &edit, &before)?;
        self.changes.push(Change::set(edit, before, self.label.clone()));
        for f in follows {
            if same(&self.db.cell(&f.table, f.rowid, &f.column)?, &f.value) {
                continue;
            }
            let before = self.update(&f)?;
            let label = format!("{} ({})", self.label, f.column);
            self.changes.push(Change::set(f, before, label));
        }
        Ok(())
    }

    fn update(&mut self, e: &Edit) -> Result<Cell> {
        let before = self.db.cell(&e.table, e.rowid, &e.column)?;
        self.db
            .conn
            .execute(
                &format!(
                    "UPDATE {} SET {} = ?1 WHERE rowid = ?2",
                    quote(&e.table),
                    quote(&e.column)
                ),
                rusqlite::params![e.value.sql(), e.rowid],
            )
            .map_err(|err| taken(err, &e.table))?;
        Ok(before)
    }

    /// Adds a row to `table` with `values` by column; the other columns take their defaults. Gives its rowid.
    pub fn insert(&mut self, table: &str, values: &[(&str, Cell)]) -> Result<i64> {
        let table = self.db.table_name(table)?;
        let query = match values.is_empty() {
            true => format!("INSERT INTO {} DEFAULT VALUES", quote(&table)),
            false => format!(
                "INSERT INTO {} ({}) VALUES ({})",
                quote(&table),
                values
                    .iter()
                    .map(|(c, _)| quote(c))
                    .collect::<Vec<_>>()
                    .join(", "),
                (1..=values.len())
                    .map(|i| format!("?{i}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        self.db
            .conn
            .execute(&query, params_from_iter(values.iter().map(|(_, v)| v.sql())))
            .map_err(|err| taken(err, &table))?;
        let rowid = self.db.conn.last_insert_rowid();
        self.added(&table, rowid)
    }

    /// Adds a copy of the row `from` of `table`, with `values` by column in place of its own. A table numbered by
    /// an `INTEGER PRIMARY KEY` gives the copy the next number unless `values` names one. Gives its rowid.
    pub fn copy(&mut self, table: &str, from: i64, values: &[(&str, Cell)]) -> Result<i64> {
        let table = self.db.table_name(table)?;
        let columns = self.db.columns(&table)?;
        if let Some((c, _)) = values
            .iter()
            .find(|(c, _)| !columns.iter().any(|col| col.name.eq_ignore_ascii_case(c)))
        {
            return Err(Error::Other(format!("{table} has no column {c}")));
        }
        let numbered = columns.iter().filter(|c| c.key).count() == 1;
        let mut names = Vec::new();
        let mut picks = Vec::new();
        let mut params = vec![SqlValue::Integer(from)];
        for c in &columns {
            let given = values.iter().find(|(n, _)| n.eq_ignore_ascii_case(&c.name));
            match given {
                Some((_, v)) => {
                    params.push(v.sql());
                    picks.push(format!("?{}", params.len()));
                }
                None if c.key && numbered && c.decl.eq_ignore_ascii_case("INTEGER") => continue,
                None => picks.push(quote(&c.name)),
            }
            names.push(quote(&c.name));
        }
        let copied = self
            .db
            .conn
            .execute(
                &format!(
                    "INSERT INTO {t} ({}) SELECT {} FROM {t} WHERE rowid = ?1",
                    names.join(", "),
                    picks.join(", "),
                    t = quote(&table)
                ),
                params_from_iter(params),
            )
            .map_err(|err| taken(err, &table))?;
        if copied == 0 {
            return Err(Error::Other(format!("{table} has no row {from}")));
        }
        let rowid = self.db.conn.last_insert_rowid();
        self.added(&table, rowid)
    }

    pub(super) fn added(&mut self, table: &str, rowid: i64) -> Result<i64> {
        let row = self.db.row(table, rowid)?;
        self.changes
            .push(Change::of_row(Did::Insert, table, rowid, row, self.label.clone()));
        Ok(rowid)
    }

    /// Takes the row `rowid` away from `table`. Rows that point at it must go first, or the write fails.
    pub fn delete(&mut self, table: &str, rowid: i64) -> Result<()> {
        let table = self.db.table_name(table)?;
        let row = self.db.row(&table, rowid)?;
        self.db
            .conn
            .execute(
                &format!("DELETE FROM {} WHERE rowid = ?1", quote(&table)),
                [rowid],
            )
            .map_err(sql)?;
        self.changes.push(Change::of_row(
            Did::Delete,
            &table,
            rowid,
            row,
            self.label.clone(),
        ));
        Ok(())
    }
}

fn taken(err: rusqlite::Error, table: &str) -> Error {
    match err.to_string().contains("UNIQUE constraint failed") {
        true => Error::Other(format!("another row of {table} already has that value")),
        false => sql(err),
    }
}

/// Runs `change` with a [`Writer`] in one transaction (see [`guarded`]); gives what it returned and the changes it
/// made.
pub fn write<T>(
    db: &mut Db,
    links: &[(String, i64, String)],
    change: impl FnOnce(&mut Writer) -> Result<T>,
) -> Result<(T, Vec<Change>)> {
    guarded(db, links, |db| {
        let mut w = Writer {
            db,
            changes: Vec::new(),
            label: String::new(),
        };
        let out = change(&mut w)?;
        Ok((out, w.changes))
    })
}

/// Runs `change` in one transaction, rolled back when it fails, leaves a foreign key pointing at nothing that
/// `links` (the database's broken links before) didn't have, or breaks a table rule the database kept before.
pub(super) fn guarded<T>(
    db: &mut Db,
    links: &[(String, i64, String)],
    change: impl FnOnce(&mut Db) -> Result<T>,
) -> Result<T> {
    let kept = broken_rules(db)?;
    db.conn.execute_batch("SAVEPOINT career_edit").map_err(sql)?;
    let result = change(db).and_then(|out| {
        let now = db.broken_links()?;
        if let Some((table, rowid, parent)) = now.iter().find(|l| !links.contains(l)) {
            return Err(Error::Other(format!(
                "{table} row {rowid} would point at a row {parent} doesn't have"
            )));
        }
        if let Some(broken) = broken_rules(db)?.into_iter().find(|b| !kept.contains(b)) {
            return Err(Error::Other(format!("not saved: {broken}")));
        }
        Ok(out)
    });
    match result {
        Ok(out) => {
            db.conn.execute_batch("RELEASE career_edit").map_err(sql)?;
            Ok(out)
        }
        Err(e) => {
            db.conn
                .execute_batch("ROLLBACK TO career_edit; RELEASE career_edit")
                .map_err(sql)?;
            Err(e)
        }
    }
}

mod cell_json {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Cell;

    pub fn serialize<S: Serializer>(c: &Cell, s: S) -> Result<S::Ok, S::Error> {
        c.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Cell, D::Error> {
        Ok(match serde_json::Value::deserialize(d)? {
            serde_json::Value::Null => Cell::Null,
            serde_json::Value::Bool(b) => Cell::Int(b.into()),
            serde_json::Value::Number(n) => match n.as_i64() {
                Some(i) => Cell::Int(i),
                None => Cell::Real(n.as_f64().unwrap_or_default()),
            },
            serde_json::Value::String(s) => Cell::Text(s),
            other => Cell::Text(other.to_string()),
        })
    }
}
