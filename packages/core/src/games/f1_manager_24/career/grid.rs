//! A grid as JSON: who holds every seat of every team, with their contract terms and race number, to move a grid
//! from one career to another or share it. People and teams are matched by id and name, so a grid moves between
//! careers of one game; anyone the other career doesn't have is left out and named. A person with seats in two
//! series at once (an F1 reserve who races in F2) keeps them: the seat moves only take people with one seat.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use super::db::{Db, sql};
use super::edit::{self, Edit, Hint, Writer};
use super::{names, sections, transfer};
use crate::{Error, Result};

pub const GAME: &str = "f1_manager_24";

/// Whether a box run has shown the game takes an imported grid; the launcher offers grids only then.
pub const PROVEN: bool = true;

/// The contract terms a grid carries, where the save's `Staff_Contracts` has them.
const TERMS: [&str; 6] = [
    "EndSeason",
    "Salary",
    "StartingBonus",
    "RaceBonus",
    "RaceBonusTargetPos",
    "BreakoutClause",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    pub game: String,
    pub seats: Vec<Seat>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Seat {
    pub team: i64,
    pub team_key: String,
    pub team_name: String,
    pub job: i64,
    pub pos: i64,
    pub staff: i64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<i64>,
    #[serde(default)]
    pub terms: BTreeMap<String, f64>,
}

pub(super) fn export(db: &Db) -> Result<Grid> {
    let team_name = sections::TEAM_NAME;
    let mut stmt = db
        .conn
        .prepare(&format!(
            "SELECT c.rowid, c.TeamID, t.TeamNameLocKey, {team_name}, g.StaffType, c.PosInTeam, c.StaffID, \
             CASE WHEN t.Formula = 1 AND g.StaffType = 0 THEN (SELECT n.Number FROM Staff_DriverNumbers n \
             WHERE n.CurrentHolder = c.StaffID ORDER BY n.Number = 1, n.Number LIMIT 1) END \
             FROM Staff_Contracts c JOIN Teams t ON t.TeamID = c.TeamID \
             JOIN Staff_GameData g ON g.StaffID = c.StaffID \
             WHERE c.ContractType = 0 ORDER BY t.Formula, c.TeamID, g.StaffType, c.PosInTeam"
        ))
        .map_err(sql)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                Seat {
                    team: r.get(1)?,
                    team_key: r.get(2)?,
                    team_name: names::pretty(&r.get::<_, String>(3)?),
                    job: r.get(4)?,
                    pos: r.get(5)?,
                    staff: r.get(6)?,
                    name: String::new(),
                    number: r.get(7)?,
                    terms: BTreeMap::new(),
                },
            ))
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    let terms: Vec<&str> = TERMS
        .into_iter()
        .filter(|c| db.has_column("Staff_Contracts", c))
        .collect();
    let mut seats = Vec::with_capacity(rows.len());
    for (contract, mut seat) in rows {
        seat.name = transfer::name(db, seat.staff);
        for column in &terms {
            if let Some(v) = db.cell("Staff_Contracts", contract, column)?.real() {
                seat.terms.insert((*column).to_owned(), v);
            }
        }
        seats.push(seat);
    }
    Ok(Grid {
        game: GAME.into(),
        seats,
    })
}

/// Puts everyone in `grid` into their seat, then gives them its contract terms and race numbers; what it left out,
/// in words.
pub(super) fn import(w: &mut Writer, grid: &Grid) -> Result<Vec<String>> {
    if grid.game != GAME {
        return Err(Error::Other(format!(
            "this grid is from {}, not F1 Manager 2024",
            grid.game
        )));
    }
    let mut places = HashSet::new();
    for s in &grid.seats {
        if !places.insert((s.team, s.job, s.pos)) {
            return Err(Error::Other(format!(
                "{} seat {} is in the grid twice",
                s.team_name, s.pos
            )));
        }
    }
    let mut notes = Vec::new();
    let mut placed = Vec::new();
    for s in &grid.seats {
        if let Some(why) = missing(w.db(), s)? {
            notes.push(why);
            continue;
        }
        let twice = |db: &Db, staff: i64| -> Result<bool> {
            Ok(seats(db, staff)? > 1 || grid.seats.iter().filter(|o| o.staff == staff).count() > 1)
        };
        match holder(w.db(), s)? {
            Some(q) if q == s.staff => placed.push(s),
            Some(q) if twice(w.db(), s.staff)? || twice(w.db(), q)? => {
                let who = if twice(w.db(), s.staff)? {
                    s.name.clone()
                } else {
                    transfer::name(w.db(), q)
                };
                notes.push(format!(
                    "{who} has seats in two series, so {} doesn't move to {} seat {}",
                    s.name, s.team_name, s.pos
                ));
            }
            Some(q) => match transfer::swap(w.db(), s.staff, q) {
                Ok((label, edits)) => {
                    w.label(format!("Grid: {label}"));
                    for e in &edits {
                        w.set(e)?;
                    }
                    placed.push(s);
                }
                Err(e) => notes.push(format!("{}: {e}", s.name)),
            },
            None => notes.push(format!(
                "{} has nobody in that seat {} here, so {} stays where they are",
                s.team_name, s.pos, s.name
            )),
        }
    }
    for s in &placed {
        terms(w, s)?;
    }
    numbers(w, &placed, &mut notes)?;
    Ok(notes)
}

/// Why the career has no place for `s`: the team or the person isn't there, or isn't the one the grid means.
fn missing(db: &Db, s: &Seat) -> Result<Option<String>> {
    let key: Option<String> = db
        .conn
        .query_row(
            "SELECT TeamNameLocKey FROM Teams WHERE TeamID = ?1",
            [s.team],
            |r| r.get(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            e => Err(sql(e)),
        })?;
    if key.as_deref() != Some(s.team_key.as_str()) {
        return Ok(Some(format!(
            "this career has no {}, so {} is left out",
            s.team_name, s.name
        )));
    }
    let here = transfer::kind(db, s.staff).ok() == Some(s.job) && transfer::name(db, s.staff) == s.name;
    Ok((!here).then(|| format!("{} isn't in this career, so is left out", s.name)))
}

/// How many seats `staff` holds now.
fn seats(db: &Db, staff: i64) -> Result<i64> {
    db.conn
        .query_row(
            "SELECT COUNT(*) FROM Staff_Contracts WHERE StaffID = ?1 AND ContractType = 0",
            [staff],
            |r| r.get(0),
        )
        .map_err(sql)
}

/// Who holds the seat `s` names now.
fn holder(db: &Db, s: &Seat) -> Result<Option<i64>> {
    db.conn
        .query_row(
            "SELECT c.StaffID FROM Staff_Contracts c JOIN Staff_GameData g ON g.StaffID = c.StaffID \
             WHERE c.ContractType = 0 AND c.TeamID = ?1 AND c.PosInTeam = ?2 AND g.StaffType = ?3 LIMIT 1",
            [s.team, s.pos, s.job],
            |r| r.get(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            e => Err(sql(e)),
        })
}

fn terms(w: &mut Writer, s: &Seat) -> Result<()> {
    let contract: i64 = w
        .db()
        .conn
        .query_row(
            "SELECT rowid FROM Staff_Contracts WHERE StaffID = ?1 AND ContractType = 0 AND TeamID = ?2",
            [s.staff, s.team],
            |r| r.get(0),
        )
        .map_err(sql)?;
    let columns = w.db().columns("Staff_Contracts")?;
    for (name, v) in &s.terms {
        let Some(column) = columns.iter().find(|c| c.name.eq_ignore_ascii_case(name)) else {
            continue;
        };
        let text = if v.fract() == 0.0 {
            format!("{}", *v as i64)
        } else {
            v.to_string()
        };
        let value = edit::parse(
            column,
            edit::rule("Staff_Contracts", &column.name),
            Hint::Plain,
            &text,
        )?;
        if w.db().cell("Staff_Contracts", contract, &column.name)? == value {
            continue;
        }
        w.label(format!("Grid: {}'s contract ({})", s.name, column.name));
        w.set(&Edit {
            table: "Staff_Contracts".into(),
            rowid: contract,
            column: column.name.clone(),
            value,
        })?;
    }
    Ok(())
}

/// Gives the placed F1 drivers their race numbers, over as many rounds as it takes for one to free the number the
/// next wants; a number another driver keeps is named.
fn numbers(w: &mut Writer, placed: &[&Seat], notes: &mut Vec<String>) -> Result<()> {
    let mut pending: Vec<(&Seat, i64)> = placed.iter().filter_map(|s| s.number.map(|n| (*s, n))).collect();
    let mut last = BTreeMap::new();
    loop {
        let before = pending.len();
        let mut left = Vec::new();
        for (s, n) in pending {
            if holds(w.db(), s.staff, n)? {
                continue;
            }
            match transfer::number(w.db(), s.staff, &n.to_string()) {
                Ok(edits) => {
                    w.label(format!("Grid: {} takes number {n}", s.name));
                    for e in &edits {
                        w.set(e)?;
                    }
                }
                Err(e) => {
                    last.insert(s.staff, e.to_string());
                    left.push((s, n));
                }
            }
        }
        pending = left;
        if pending.is_empty() || pending.len() == before {
            break;
        }
    }
    for (s, n) in pending {
        let why = last.remove(&s.staff).unwrap_or_default();
        notes.push(format!("{} doesn't get number {n}: {why}", s.name));
    }
    Ok(())
}

fn holds(db: &Db, staff: i64, number: i64) -> Result<bool> {
    db.conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM Staff_DriverNumbers WHERE Number = ?1 AND CurrentHolder = ?2)",
            [number, staff],
            |r| r.get(0),
        )
        .map_err(sql)
}

impl Grid {
    pub fn from_json(text: &str) -> Result<Grid> {
        serde_json::from_str(text).map_err(|e| Error::Other(format!("not a grid: {e}")))
    }

    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|e| Error::Other(e.to_string()))
    }
}
