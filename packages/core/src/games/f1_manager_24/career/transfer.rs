//! Seats: two people of one kind and one series swap seats, each taking the other's team, seat and car number and
//! the race engineer who works that seat (an engineer takes the other's drivers); or a person without a seat takes
//! one, and the person who had it becomes a free agent.

use super::db::{Cell, Db, sql};
use super::edit::Edit;
use super::names;
use crate::{Error, Result};

/// A person's current seat: the contract's rowid, the team, the seat and the team's series.
struct Seat {
    contract: i64,
    team: i64,
    pos: i64,
    formula: i64,
}

fn seat(db: &Db, staff: i64) -> Result<Option<Seat>> {
    let found = db.conn.query_row(
        "SELECT c.rowid, c.TeamID, c.PosInTeam, t.Formula FROM Staff_Contracts c \
         JOIN Teams t ON t.TeamID = c.TeamID \
         WHERE c.StaffID = ?1 AND c.ContractType = 0 ORDER BY t.Formula, c.PosInTeam LIMIT 1",
        [staff],
        |r| {
            Ok(Seat {
                contract: r.get(0)?,
                team: r.get(1)?,
                pos: r.get(2)?,
                formula: r.get(3)?,
            })
        },
    );
    match found {
        Ok(s) => Ok(Some(s)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(sql(e)),
    }
}

/// The kind of staff `staff` is, as `Staff_GameData.StaffType`.
pub(crate) fn kind(db: &Db, staff: i64) -> Result<i64> {
    db.conn
        .query_row(
            "SELECT StaffType FROM Staff_GameData WHERE StaffID = ?1",
            [staff],
            |r| r.get(0),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Error::Other(format!("there is no person {staff}")),
            e => sql(e),
        })
}

/// A person's name as the game shows it.
pub(crate) fn name(db: &Db, staff: i64) -> String {
    db.conn
        .query_row(
            "SELECT FirstName, LastName FROM Staff_BasicData WHERE StaffID = ?1",
            [staff],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .map(|(first, last)| format!("{} {}", names::pretty(&first), names::pretty(&last)))
        .unwrap_or_else(|_| format!("person {staff}"))
}

fn set(table: &str, rowid: i64, column: &str, value: Cell) -> Edit {
    Edit {
        table: table.into(),
        rowid,
        column: column.into(),
        value,
    }
}

const DRIVER: i64 = 0;
const RACE_ENGINEER: i64 = 2;

/// The column of `Staff_DriverData` that holds a driver's car in a team of `formula`.
fn car_number(formula: i64) -> &'static str {
    match formula {
        1 => "AssignedCarNumber",
        _ => "FeederSeriesAssignedCarNumber",
    }
}

/// The edits that swap the seats of `a` and `b`, or give the seat of one to the other who has none; with what they
/// do in words.
pub(crate) fn swap(db: &Db, a: i64, b: i64) -> Result<(String, Vec<Edit>)> {
    if a == b {
        return Err(Error::Other("pick two different people".into()));
    }
    let job = kind(db, a)?;
    if kind(db, b)? != job {
        return Err(Error::Other(format!(
            "{} and {} do different jobs; swap two people of one kind",
            name(db, a),
            name(db, b)
        )));
    }
    match (seat(db, a)?, seat(db, b)?) {
        (None, None) => Err(Error::Other(format!(
            "neither {} nor {} has a seat",
            name(db, a),
            name(db, b)
        ))),
        (Some(s), None) => take(db, job, a, b, &s),
        (None, Some(s)) => take(db, job, b, a, &s),
        (Some(sa), Some(sb)) => trade(db, job, (a, &sa), (b, &sb)),
    }
}

fn trade(db: &Db, job: i64, (a, sa): (i64, &Seat), (b, sb): (i64, &Seat)) -> Result<(String, Vec<Edit>)> {
    if sa.formula != sb.formula {
        return Err(Error::Other(format!(
            "{} and {} work in different series; swap two people of one series",
            name(db, a),
            name(db, b)
        )));
    }
    let mut out = Vec::new();
    if sa.team != sb.team {
        out.push(set("Staff_Contracts", sa.contract, "TeamID", Cell::Int(sb.team)));
        out.push(set("Staff_Contracts", sb.contract, "TeamID", Cell::Int(sa.team)));
    }
    out.push(set(
        "Staff_Contracts",
        sa.contract,
        "PosInTeam",
        Cell::Int(sb.pos),
    ));
    out.push(set(
        "Staff_Contracts",
        sb.contract,
        "PosInTeam",
        Cell::Int(sa.pos),
    ));
    let number = car_number(sa.formula);
    if job == DRIVER && db.has_column("Staff_DriverData", number) {
        let (na, nb) = (
            db.cell("Staff_DriverData", a, number)?,
            db.cell("Staff_DriverData", b, number)?,
        );
        if na != nb {
            out.push(set("Staff_DriverData", a, number, nb));
            out.push(set("Staff_DriverData", b, number, na));
        }
    }
    if sa.team != sb.team {
        out.extend(pairings(db, job, a, b)?);
        out.extend(pairings(db, job, b, a)?);
    }
    Ok((format!("{} and {} swap seats", name(db, a), name(db, b)), out))
}

/// The edits that give the seat of `from` to `to`, who has none: the contract, the car, a driver number for an F1
/// driver who has none, the super licence F1 asks for, the race engineer's pairing, and `to` out of retirement.
fn take(db: &Db, job: i64, from: i64, to: i64, s: &Seat) -> Result<(String, Vec<Edit>)> {
    let mut out = vec![set("Staff_Contracts", s.contract, "StaffID", Cell::Int(to))];
    if db.has_column("Staff_GameData", "Retired") && db.cell("Staff_GameData", to, "Retired")? == Cell::Int(1)
    {
        out.push(set("Staff_GameData", to, "Retired", Cell::Int(0)));
    }
    let number = car_number(s.formula);
    if job == DRIVER && db.has_column("Staff_DriverData", number) {
        let car = db.cell("Staff_DriverData", from, number)?;
        if car != Cell::Null {
            out.push(set("Staff_DriverData", to, number, car));
            out.push(set("Staff_DriverData", from, number, Cell::Null));
        }
    }
    if job == DRIVER && s.formula == 1 {
        out.extend(driver_number(db, to)?);
        for licence in ["HasSuperLicense", "HasRacedEnoughToJoinF1"] {
            if db.has_column("Staff_DriverData", licence)
                && db.cell("Staff_DriverData", to, licence)? != Cell::Int(1)
            {
                out.push(set("Staff_DriverData", to, licence, Cell::Int(1)));
            }
        }
    }
    out.extend(pairings(db, job, from, to)?);
    Ok((
        format!("{} takes the seat of {}", name(db, to), name(db, from)),
        out,
    ))
}

/// The edit that gives `driver` the lowest free driver number (never the champion's 1), when they hold none.
fn driver_number(db: &Db, driver: i64) -> Result<Option<Edit>> {
    const T: &str = "Staff_DriverNumbers";
    if db.table_name(T).is_err() {
        return Ok(None);
    }
    let held: bool = db
        .conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM Staff_DriverNumbers WHERE CurrentHolder = ?1)",
            [driver],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if held {
        return Ok(None);
    }
    let free = db.conn.query_row(
        "SELECT rowid FROM Staff_DriverNumbers WHERE CurrentHolder IS NULL AND Number > 1 ORDER BY Number LIMIT 1",
        [],
        |r| r.get(0),
    );
    match free {
        Ok(rowid) => Ok(Some(set(T, rowid, "CurrentHolder", Cell::Int(driver)))),
        Err(rusqlite::Error::QueryReturnedNoRows) => Err(Error::Other("every driver number is taken".into())),
        Err(e) => Err(sql(e)),
    }
}

/// The edits that give `driver` the race number typed in `text` and free the one they had. Number 1 is the
/// champion's and stays theirs beside their own number; asking for 1 gives up their own.
pub(crate) fn number(db: &Db, driver: i64, text: &str) -> Result<Vec<Edit>> {
    const T: &str = "Staff_DriverNumbers";
    let typed = text.trim().trim_start_matches('#').trim();
    let n: i64 = typed
        .parse()
        .ok()
        .filter(|n| (1..=99).contains(n))
        .ok_or_else(|| Error::Other(format!("{typed:?} is not a race number: they go from 1 to 99")))?;
    let held: Vec<(i64, i64)> = db
        .conn
        .prepare("SELECT rowid, Number FROM Staff_DriverNumbers WHERE CurrentHolder = ?1 ORDER BY Number")
        .and_then(|mut s| s.query_map([driver], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    if held.is_empty() && seat(db, driver)?.is_none_or(|s| s.formula != 1) {
        return Err(Error::Other(format!(
            "{} has no F1 seat, so no race number",
            name(db, driver)
        )));
    }
    let wanted = db.conn.query_row(
        "SELECT rowid, CurrentHolder FROM Staff_DriverNumbers WHERE Number = ?1",
        [n],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?)),
    );
    let (rowid, holder) = match wanted {
        Ok(found) => found,
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            return Err(Error::Other(format!("the game has no race number {n}")));
        }
        Err(e) => return Err(sql(e)),
    };
    if let Some(other) = holder.filter(|h| *h != driver) {
        return Err(Error::Other(format!("number {n} is {}'s", name(db, other))));
    }
    let mut out: Vec<Edit> = held
        .iter()
        .filter(|&&(_, m)| m != 1 && m != n)
        .map(|&(r, _)| set(T, r, "CurrentHolder", Cell::Null))
        .collect();
    if holder.is_none() {
        out.push(set(T, rowid, "CurrentHolder", Cell::Int(driver)));
    }
    Ok(out)
}

/// The edits that hand the race engineer pairings of `from`'s seat to `to`, who takes that seat: for a driver, the
/// engineer who works the seat; for a race engineer, the drivers. A pairing the two had before becomes the current
/// one again; otherwise `from`'s pairing becomes `to`'s.
fn pairings(db: &Db, job: i64, from: i64, to: i64) -> Result<Vec<Edit>> {
    const T: &str = "Staff_RaceEngineerDriverAssignments";
    let (me, partner) = match job {
        DRIVER => ("DriverID", "RaceEngineerID"),
        RACE_ENGINEER => ("RaceEngineerID", "DriverID"),
        _ => return Ok(Vec::new()),
    };
    if db.table_name(T).is_err() {
        return Ok(Vec::new());
    }
    let current: Vec<(i64, Option<i64>)> = db
        .conn
        .prepare(&format!(
            "SELECT a.rowid, (SELECT o.rowid FROM {T} o WHERE o.{partner} = a.{partner} AND o.{me} = ?2) \
             FROM {T} a WHERE a.{me} = ?1 AND a.IsCurrentAssignment = 1"
        ))
        .and_then(|mut s| s.query_map([from, to], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    let mut out = Vec::new();
    for (rowid, theirs) in current {
        match theirs {
            Some(other) => {
                out.push(set(T, other, "IsCurrentAssignment", Cell::Int(1)));
                out.push(set(T, rowid, "IsCurrentAssignment", Cell::Int(0)));
            }
            None => out.push(set(T, rowid, me, Cell::Int(to))),
        }
    }
    Ok(out)
}
