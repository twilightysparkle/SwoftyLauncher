//! The F1 teams: balance, engine supplier and cost cap, their facilities and their pit crews; and every team as the
//! editor draws it.

use serde::Serialize;

use super::{Adds, After, Builder, Child, Choices, Domain, Kind, Label, Removes, Section, Spec, TEAM_NAME};
use crate::games::f1_manager_24::career::db::{Cell, Db, sql};
use crate::games::f1_manager_24::career::edit::{Edit, Writer};
use crate::games::f1_manager_24::career::names;
use crate::{Error, Result};

pub(super) const DOMAIN: Domain = Domain {
    sections: &[
        Section::of("teams", "Teams", "TEAMS", team_list),
        Section::of("facilities", "Facilities", "TEAMS", facilities),
        Section::of("pitcrew", "Pit crew", "TEAMS", pit_crew),
    ],
    after: &[After {
        tables: &[CREW_STATS],
        run: month_start,
    }],
};

const CREW_STATS: &str = "Staff_PitCrew_PerformanceStats";

/// Moves a pit crew stat's value at the start of the month along with its value: the game's pit crew screens count
/// from the month's start, so a new value alone still shows the old one there.
fn month_start(w: &mut Writer) -> Result<()> {
    let moved: Vec<(i64, Cell, String)> = w
        .changes()
        .iter()
        .filter(|c| {
            c.edit.table.eq_ignore_ascii_case(CREW_STATS) && c.edit.column.eq_ignore_ascii_case("Val")
        })
        .map(|c| (c.edit.rowid, c.edit.value.clone(), c.label.clone()))
        .collect();
    for (rowid, value, label) in moved {
        w.label(format!("{label} (month start)"));
        w.set(&Edit {
            table: CREW_STATS.into(),
            rowid,
            column: "MonthStartVal".into(),
            value,
        })?;
    }
    Ok(())
}

const ENGINES: Choices = Choices::of(
    "SELECT Value, Name FROM Parts_Enum_EngineManufacturers ORDER BY Value",
    Label::Plain,
);
const BUILDING_STATES: Choices = Choices::of(
    "SELECT State, Name FROM Building_Enum_States ORDER BY State",
    Label::Spaced,
);
const LEVELS: Choices = Choices {
    sql: "SELECT BuildingID, 'Level ' || UpgradeLevel FROM Buildings WHERE Type = ?1 ORDER BY UpgradeLevel",
    label: Label::Plain,
    by: Some("type"),
};
/// The first and last day of the current season's cost cap, the year its deadlines span.
const CAP_FROM: &str =
    "(SELECT min(Day) FROM Seasons_Deadlines WHERE SeasonID = (SELECT CurrentSeason FROM Player_State))";
const CAP_TO: &str =
    "(SELECT max(Day) FROM Seasons_Deadlines WHERE SeasonID = (SELECT CurrentSeason FROM Player_State))";
/// The current season's spending cap.
const CAP_LIMIT: &str = "SELECT CurrentValue FROM Regulations_Enum_Changes WHERE Name = 'SpendingCap'";

/// What the team `t` spent this season that counts against the cost cap: its costs only, as the game counts them.
/// Money coming in under a capped type (the engine payments every team gets back) doesn't lower it.
fn cap_spent() -> String {
    format!(
        "(SELECT -coalesce(sum(x.Value), 0) FROM Finance_Transactions x WHERE x.TeamID = t.TeamID \
         AND x.AffectsCostCap = 1 AND x.Value < 0 AND x.Day >= {CAP_FROM} AND x.Day < {CAP_TO})"
    )
}

fn team_list(_: &Db, _: &str) -> Result<Spec> {
    Ok(Spec {
        row_id: "t.TeamID",
        row_label: TEAM_NAME.into(),
        locked: "0",
        from: "FROM Teams t LEFT JOIN Finance_TeamBalance f ON f.TeamID = t.TeamID \
               LEFT JOIN Parts_TeamHistory th ON th.TeamID = t.TeamID \
                 AND th.SeasonID = (SELECT CurrentSeason FROM Player_State) \
               WHERE t.Formula = 1 AND (t.IsCustomTeam = 0 OR t.TeamID = (SELECT TeamID FROM Player)) \
               ORDER BY t.TeamID"
            .into(),
        fields: Builder::new()
            .edit("name", "Name", Kind::Text, "t", "Teams", "TeamName")
            .proven()
            .edit("balance", "Balance", Kind::Money, "f", "Finance_TeamBalance", "Balance")
            .edit("engine", "Engine", Kind::Choice, "th", "Parts_TeamHistory", "EngineManufacturer")
            .choose(ENGINES)
            .locked_when(
                "EXISTS (SELECT 1 FROM Parts_Enum_EngineManufacturers em WHERE em.TeamID = t.TeamID)",
            )
            .show("cap", "Cost cap", Kind::Money, &format!("({CAP_LIMIT})"))
            .show("cap_spent", "Cost cap spent", Kind::Money, &cap_spent())
            .show("cap_left", "Cost cap left", Kind::Money, &format!("({CAP_LIMIT}) - {}", cap_spent()))
            .show(
                "drivers",
                "Drivers",
                Kind::Int,
                "(SELECT count(*) FROM Staff_Contracts c JOIN Staff_GameData g ON g.StaffID = c.StaffID \
                 WHERE c.TeamID = t.TeamID AND c.ContractType = 0 AND g.StaffType = 0)",
            )
            .show(
                "payroll",
                "Salaries",
                Kind::Money,
                "(SELECT sum(Salary) FROM Staff_Contracts c WHERE c.TeamID = t.TeamID AND c.ContractType = 0)",
            )
            .fields,
        children: vec![Child {
            key: "colours",
            title: "Colours",
            spec: colours,
        }],
        ..Spec::default()
    })
}

/// A team's colours in `Teams_Colours`, as 0xAARRGGBB; the game keeps them for the custom team.
fn colours(_: &Db, _: i64) -> Result<Spec> {
    Ok(Spec {
        row_id: "c.ColourID",
        row_label: format!(
            "(SELECT {TEAM_NAME} FROM Teams t WHERE t.TeamID = c.TeamID) || char(31) || 'colour ' || \
             (SELECT count(*) FROM Teams_Colours c2 WHERE c2.TeamID = c.TeamID AND c2.ColourID <= c.ColourID)"
        ),
        from: "FROM Teams_Colours c WHERE c.TeamID = ?1 ORDER BY c.ColourID".into(),
        fields: Builder::new()
            .edit_with(
                "colour",
                "Colour",
                Kind::Text,
                "printf('#%06X', c.Colour & 16777215)",
                COLOURS,
                set_colour,
            )
            .fields,
        adds: Some(Adds::Row {
            table: "Teams_Colours",
            parent: Some("TeamID"),
            values: &[("Colour", "4278190080")],
        }),
        removes: Some(Removes::Row {
            table: "Teams_Colours",
        }),
        ..Spec::default()
    })
}

const COLOURS: &str = "Teams_Colours";

/// A colour typed as `#RRGGBB`, as its red, green and blue.
fn rgb(text: &str) -> Result<i64> {
    let hex = text.trim().trim_start_matches('#');
    match hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        true => i64::from_str_radix(hex, 16).map_err(|e| Error::Other(e.to_string())),
        false => Err(Error::Other(format!(
            "{text} isn't a colour: write it as #RRGGBB, like #E8002D"
        ))),
    }
}

/// Sets the team colour `rowid` from `#RRGGBB`, keeping it opaque as the game's are.
fn set_colour(w: &mut Writer, rowid: i64, text: &str) -> Result<()> {
    let rgb = rgb(text)?;
    let old = w.db().cell(COLOURS, rowid, "Colour")?.int().unwrap_or_default();
    let alpha = match old & 0xFF00_0000 {
        0 => 0xFF00_0000,
        a => a,
    };
    w.set(&Edit {
        table: COLOURS.into(),
        rowid,
        column: "Colour".into(),
        value: Cell::Int(alpha | rgb),
    })
}

fn facilities(_: &Db, _: &str) -> Result<Spec> {
    Ok(Spec {
        row_id: "h.rowid",
        row_label: format!("{TEAM_NAME} || char(31) || char(30) || bt.Name"),
        locked: "0",
        from: "FROM Buildings_HQ h JOIN Teams t ON t.TeamID = h.TeamID \
               JOIN Building_Enum_Types bt ON bt.Type = h.BuildingType \
               WHERE t.Formula = 1 ORDER BY h.TeamID, h.BuildingType"
            .into(),
        fields: Builder::new()
            .proven()
            .show("team", "Team", Kind::Name, TEAM_NAME)
            .show("building", "Building", Kind::Text, "bt.Name")
            .show("type", "Type", Kind::Int, "h.BuildingType")
            .edit("level", "Level", Kind::Choice, "h", "Buildings_HQ", "BuildingID")
            .choose(LEVELS)
            .edit(
                "condition",
                "Condition",
                Kind::Percent,
                "h",
                "Buildings_HQ",
                "DegradationValue",
            )
            .edit(
                "state",
                "State",
                Kind::Choice,
                "h",
                "Buildings_HQ",
                "BuildingState",
            )
            .choose(BUILDING_STATES)
            .fields,
        ..Spec::default()
    })
}

/// The pit crews of the F1 teams, a row each with a column for each of their stats.
fn pit_crew(db: &Db, _: &str) -> Result<Spec> {
    let stats: Vec<(i64, String)> = db
        .conn
        .prepare(
            "SELECT DISTINCT p.StatID, e.Name FROM Staff_PitCrew_PerformanceStats p \
             JOIN Staff_Enum_PerformanceStatTypes e ON e.Value = p.StatID ORDER BY p.StatID",
        )
        .and_then(|mut s| {
            s.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?
                .collect()
        })
        .map_err(sql)?;
    let mut b = Builder::new().proven();
    let mut joins = String::new();
    for (stat, name) in &stats {
        let alias = format!("p{stat}");
        b = b.edit(
            &format!("stat{stat}"),
            &names::crew_stat(*stat, name),
            Kind::Real,
            &alias,
            "Staff_PitCrew_PerformanceStats",
            "Val",
        );
        joins.push_str(&format!(
            " LEFT JOIN Staff_PitCrew_PerformanceStats {alias} ON {alias}.TeamID = t.TeamID AND {alias}.StatID = {stat}"
        ));
    }
    Ok(Spec {
        row_id: "t.TeamID",
        row_label: TEAM_NAME.into(),
        locked: "0",
        from: format!(
            "FROM Teams t{joins} WHERE t.Formula = 1 \
             AND (t.IsCustomTeam = 0 OR t.TeamID = (SELECT TeamID FROM Player)) ORDER BY t.TeamID"
        ),
        fields: b.fields,
        ..Spec::default()
    })
}

/// A team as the editor draws it: its name, its series, the game's colour for it and whether the player runs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TeamInfo {
    pub id: i64,
    pub name: String,
    pub formula: i64,
    /// The team's first colour as 0xRRGGBB.
    pub colour: Option<u32>,
    pub player: bool,
}

/// Every team, F1 first, with its colour from `Teams_Colours` when the database has it.
pub fn teams(db: &Db) -> Result<Vec<TeamInfo>> {
    let colour = match db.table_name("Teams_Colours") {
        Ok(_) => {
            "(SELECT c.Colour FROM Teams_Colours c WHERE c.TeamID = t.TeamID ORDER BY c.ColourID LIMIT 1)"
        }
        Err(_) => "NULL",
    };
    let query = format!(
        "SELECT t.TeamID, {TEAM_NAME}, t.Formula, {colour}, t.TeamID = (SELECT TeamID FROM Player LIMIT 1) \
         FROM Teams t ORDER BY t.Formula, t.TeamID"
    );
    db.conn
        .prepare(&query)
        .and_then(|mut s| {
            s.query_map([], |r| {
                Ok(TeamInfo {
                    id: r.get(0)?,
                    name: names::pretty(&r.get_ref(1).map(Cell::of)?.text()),
                    formula: r.get::<_, Option<i64>>(2)?.unwrap_or(1),
                    colour: r.get::<_, Option<i64>>(3)?.map(|c| (c & 0xff_ffff) as u32),
                    player: r.get::<_, Option<bool>>(4)?.unwrap_or(false),
                })
            })?
            .collect()
        })
        .map_err(sql)
}
