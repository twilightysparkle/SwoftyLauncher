//! New people: a driver or staff member added the way the game adds the free agents it makes up, as a copy of a
//! person or from scratch, and taken away again while the game holds nothing of theirs.

use super::db::{Cell, Db, quote, sql};
use super::edit::{Edit, Writer};
use super::face;
use super::names;
use super::transfer;
use crate::{Error, Result};

/// The tables that hold a free agent besides `Staff_BasicData`, each by `StaffID`: the rows the game writes for the
/// free agents it makes up.
const OWN: &[&str] = &[
    "Staff_GameData",
    "Staff_State",
    "Staff_DriverData",
    "Staff_PerformanceStats",
    "Staff_PerformanceStats_StartOfMonth",
    "Staff_ContractPatience",
    "Staff_Mentality_AreaOpinions",
    "Staff_Mentality_Statuses",
];

/// What a new person starts with in place of the one they copy: no record, no seat, no car number, no talks.
const FRESH: &[(&str, &str, Cell)] = &[
    ("Staff_BasicData", "IsGeneratedForCustomTeam", Cell::Int(0)),
    ("Staff_GameData", "Retired", Cell::Int(0)),
    ("Staff_GameData", "BestTeamFormula", Cell::Null),
    ("Staff_GameData", "BestF1PosInTeamSinceGameStart", Cell::Null),
    ("Staff_GameData", "AchievementScore", Cell::Int(0)),
    ("Staff_State", "UnspentXP", Cell::Int(0)),
    ("Staff_State", "XPGainedLastRace", Cell::Int(0)),
    ("Staff_State", "XPGainedLastWeek", Cell::Int(0)),
    ("Staff_DriverData", "AssignedCarNumber", Cell::Null),
    ("Staff_DriverData", "FeederSeriesAssignedCarNumber", Cell::Null),
    ("Staff_DriverData", "LastKnownDriverNumber", Cell::Null),
    ("Staff_DriverData", "PerformanceEvaluationDay", Cell::Null),
    ("Staff_ContractPatience", "LastNegotiationDay", Cell::Null),
];

/// The mood statuses a free agent has, by `Status`: opinions of the car, the staff, the drivers and the HQ. The
/// others come with a contract.
const FREE_STATUSES: &str = "Status < 4";

/// The rating a person made from scratch starts with in every stat, the game's own default.
const SCRATCH_RATING: i64 = 50;

/// What a person made from scratch is called until a player names them, by `StaffType`.
fn scratch_name(staff_type: i64) -> &'static str {
    match staff_type {
        0 => "Driver",
        1 => "Chief",
        2 => "Engineer",
        3 => "Aerodynamicist",
        _ => "Director",
    }
}

/// A season's list of the people whose birth date its ageing of made-up people leaves alone.
const KEEPS_BIRTH_DATE: &str = "Custom_SW_SeasonStaff";

/// Has the career's season, if one ages the people the game makes up, leave the birth date of `staff` alone.
fn keep_birth_date(w: &mut Writer, staff: i64) -> Result<()> {
    if w.db().table_name(KEEPS_BIRTH_DATE).is_err()
        || !rowids(w.db(), KEEPS_BIRTH_DATE, staff, None)?.is_empty()
    {
        return Ok(());
    }
    w.insert(KEEPS_BIRTH_DATE, &[("StaffID", Cell::Int(staff))])?;
    Ok(())
}

fn rowids(db: &Db, table: &str, staff: i64, only: Option<&str>) -> Result<Vec<i64>> {
    let only = only.map(|w| format!(" AND {w}")).unwrap_or_default();
    db.conn
        .prepare(&format!(
            "SELECT rowid FROM {} WHERE StaffID = ?1{only} ORDER BY rowid",
            quote(table)
        ))
        .and_then(|mut s| s.query_map([staff], |r| r.get(0))?.collect())
        .map_err(sql)
}

/// The person the game made up last among the free agents of `staff_type`, or anyone of that type still working:
/// what a person made from scratch is copied from.
fn template(db: &Db, staff_type: i64) -> Result<i64> {
    db.conn
        .query_row(
            "SELECT g.StaffID FROM Staff_GameData g JOIN Staff_BasicData b ON b.StaffID = g.StaffID \
             WHERE g.StaffType = ?1 AND g.Retired = 0 \
             ORDER BY EXISTS (SELECT 1 FROM Staff_Contracts c WHERE c.StaffID = g.StaffID), g.StaffID DESC LIMIT 1",
            [staff_type],
            |r| r.get(0),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => {
                Error::Other("the career has nobody of that kind to start a new person from".into())
            }
            e => sql(e),
        })
}

/// Adds a free agent of `staff_type`: a copy of the person `from`, who must be of that type, or from scratch (named
/// "New <kind>", every rating at the game's default), with a face of their own. Gives the new person's `StaffID`.
pub(super) fn create(w: &mut Writer, staff_type: i64, from: Option<i64>) -> Result<i64> {
    let source = match from {
        Some(from) => {
            if transfer::kind(w.db(), from)? != staff_type {
                return Err(Error::Other(format!(
                    "{} is another kind of staff",
                    transfer::name(w.db(), from)
                )));
            }
            from
        }
        None => {
            w.label(format!("New {}", scratch_name(staff_type).to_lowercase()));
            template(w.db(), staff_type)?
        }
    };
    let fresh = |db: &Db, table: &str| -> Vec<(&'static str, Cell)> {
        FRESH
            .iter()
            .filter(|(t, c, _)| t.eq_ignore_ascii_case(table) && db.has_column(table, c))
            .map(|(_, c, v)| (*c, v.clone()))
            .collect()
    };
    let mut basic = fresh(w.db(), "Staff_BasicData");
    basic.extend(face::fresh(w.db(), source)?);
    if from.is_none() {
        basic.push(("FirstName", Cell::Text(names::literal("New"))));
        basic.push(("LastName", Cell::Text(names::literal(scratch_name(staff_type)))));
    }
    let id = w.copy("Staff_BasicData", source, &basic)?;
    for table in OWN {
        if w.db().table_name(table).is_err() {
            continue;
        }
        let only = table
            .eq_ignore_ascii_case("Staff_Mentality_Statuses")
            .then_some(FREE_STATUSES);
        let mut values = vec![("StaffID", Cell::Int(id))];
        values.extend(fresh(w.db(), table));
        if from.is_none() {
            if table.starts_with("Staff_PerformanceStats") {
                values.push(("Val", Cell::Int(SCRATCH_RATING)));
            }
            if table.eq_ignore_ascii_case("Staff_DriverData") {
                values.push(("DriverCode", Cell::Text(names::literal("NEW"))));
            }
        }
        for rowid in rowids(w.db(), table, source, only)? {
            w.copy(table, rowid, &values)?;
        }
    }
    keep_birth_date(w, id)?;
    Ok(id)
}

/// Every column of another table that points at a person, besides the ones [`create`] fills.
fn pointers(db: &Db) -> Result<Vec<(String, String)>> {
    let links: Vec<(String, String)> = db
        .conn
        .prepare(
            "SELECT DISTINCT m.name, f.\"from\" FROM sqlite_master m, pragma_foreign_key_list(m.name) f \
             WHERE m.type = 'table' \
             AND f.\"table\" COLLATE NOCASE IN ('Staff_BasicData', 'Staff_GameData', 'Staff_DriverData') \
             ORDER BY m.name, f.\"from\"",
        )
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    let own =
        |t: &str| t.eq_ignore_ascii_case("Staff_BasicData") || OWN.iter().any(|o| o.eq_ignore_ascii_case(t));
    Ok(
        std::iter::once(("Parts_Designs".to_string(), "ChiefDesignerID".to_string()))
            .chain(links.into_iter().filter(|(t, _)| !own(t)))
            .collect(),
    )
}

/// Takes the person `staff` away again: only one the game holds nothing of, with no contract, no results and no
/// history. A driver number they hold goes free.
pub(super) fn remove(w: &mut Writer, staff: i64) -> Result<()> {
    let name = transfer::name(w.db(), staff);
    let mut numbers = Vec::new();
    for (table, column) in pointers(w.db())? {
        if !w.db().has_column(&table, &column) {
            continue;
        }
        let held: Vec<i64> = w
            .db()
            .conn
            .prepare(&format!(
                "SELECT rowid FROM {} WHERE {} = ?1",
                quote(&table),
                quote(&column)
            ))
            .and_then(|mut s| s.query_map([staff], |r| r.get(0))?.collect())
            .map_err(sql)?;
        match (table.as_str(), held.is_empty()) {
            (_, true) => {}
            ("Staff_DriverNumbers", false) => numbers.extend(held),
            ("Staff_Contracts", false) => {
                return Err(Error::Other(format!(
                    "{name} has a contract; give the seat to someone else first"
                )));
            }
            (_, false) => {
                return Err(Error::Other(format!(
                    "{name} has a record in the game ({table}); retire them instead"
                )));
            }
        }
    }
    for rowid in numbers {
        w.set(&Edit {
            table: "Staff_DriverNumbers".into(),
            rowid,
            column: "CurrentHolder".into(),
            value: Cell::Null,
        })?;
    }
    for table in OWN.iter().rev().chain([&KEEPS_BIRTH_DATE]) {
        if w.db().table_name(table).is_err() {
            continue;
        }
        for rowid in rowids(w.db(), table, staff, None)? {
            w.delete(table, rowid)?;
        }
    }
    w.delete("Staff_BasicData", staff)
}
