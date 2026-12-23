//! A career made with Create a Team, moved into a season. The custom team is TeamID 32 and the season data of the 2026
//! pack gives that id to Cadillac, so the season database is made neutral for team 32 first: the custom team is the
//! eleventh team of the grid and replaces Cadillac, as the game itself holds at most eleven teams. What the player made
//! stays as the game wrote it: the team, its colours, livery and logo tables, its staff, its headquarters and its car
//! loadout, and the `Player` row with the custom logo and livery.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::Connection;

use super::shift::{columns, day_expr, exists, one, sql, tables};
use crate::games::f1_manager_24::build::careers::TABLE as MARKER;
use crate::games::f1_manager_24::career::db::quote;
use crate::{Error, Result, io_err};

pub const TEAM: i64 = 32;
pub const MARKER_KEY: &str = "custom_team";

const LOOKS: [&str; 3] = [
    "Teams_Custom_Livery",
    "Teams_Custom_LiveryDecals",
    "Teams_Custom_LogoElements",
];

static NEXT: AtomicU64 = AtomicU64::new(0);

pub fn is_custom(conn: &Connection) -> Result<bool> {
    if !exists(conn, "main", "Player")? {
        return Ok(false);
    }
    if !columns(conn, "main", "Player")?
        .iter()
        .any(|c| c.0 == "CustomTeamEnabled")
    {
        return Ok(false);
    }
    Ok(one(
        conn,
        "SELECT count(*) FROM main.Player WHERE IFNULL(CustomTeamEnabled, 0) = 1",
    )? > 0)
}

pub fn neutral_season(season: &Path, volta: &Path) -> Result<PathBuf> {
    let copy = std::env::temp_dir().join(format!(
        "swofty-f1m-custom-team-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::copy(season, &copy).map_err(io_err(&copy))?;
    let done = neutralise(&copy, volta);
    if done.is_err() {
        std::fs::remove_file(&copy).ok();
    }
    done.map(|()| copy)
}

fn broken(conn: &Connection) -> Result<HashSet<(String, i64)>> {
    let mut stmt = conn.prepare("PRAGMA main.foreign_key_check").map_err(sql)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)))
        .map_err(sql)?
        .flatten()
        .filter_map(|(t, id)| id.map(|id| (t, id)))
        .collect();
    Ok(rows)
}

fn neutralise(copy: &Path, volta: &Path) -> Result<()> {
    let conn = Connection::open(copy).map_err(sql)?;
    conn.execute_batch("PRAGMA foreign_keys = OFF").map_err(sql)?;
    conn.execute(
        "ATTACH DATABASE ?1 AS v",
        [volta
            .to_str()
            .ok_or_else(|| Error::Other(format!("{}: not a text path", volta.display())))?],
    )
    .map_err(sql)?;
    let before = broken(&conn)?;
    for t in tables(&conn, "main")? {
        if t == MARKER || t == "Player" || !exists(&conn, "v", &t)? {
            continue;
        }
        let ours = columns(&conn, "main", &t)?;
        if LOOKS.contains(&t.as_str()) {
            if columns(&conn, "v", &t)?
                .iter()
                .map(|c| &c.0)
                .eq(ours.iter().map(|c| &c.0))
            {
                let q = quote(&t);
                conn.execute_batch(&format!(
                    "DELETE FROM main.{q}; INSERT INTO main.{q} SELECT * FROM v.{q}"
                ))
                .map_err(sql)?;
            }
            continue;
        }
        let Some(team) = ours.iter().find(|c| c.0.eq_ignore_ascii_case("TeamID")) else {
            continue;
        };
        if columns(&conn, "v", &t)?
            .iter()
            .map(|c| &c.0)
            .ne(ours.iter().map(|c| &c.0))
        {
            continue;
        }
        let (q, c) = (quote(&t), quote(&team.0));
        conn.execute_batch(&format!(
            "DELETE FROM main.{q} WHERE {c} = {TEAM}; INSERT INTO main.{q} SELECT * FROM v.{q} WHERE {c} = {TEAM}"
        ))
        .map_err(sql)?;
    }
    loop {
        let fresh: Vec<(String, i64)> = broken(&conn)?.difference(&before).cloned().collect();
        if fresh.is_empty() {
            break;
        }
        for (t, id) in fresh {
            conn.execute(&format!("DELETE FROM main.{} WHERE rowid = ?1", quote(&t)), [id])
                .map_err(sql)?;
        }
    }
    conn.execute_batch("DETACH DATABASE v").map_err(sql)
}

pub fn remember(conn: &Connection) -> Result<()> {
    for (table, copy) in [
        ("Parts_TeamHistory", "_cat_history"),
        ("Board_SeasonObjectives", "_cat_objective"),
    ] {
        if exists(conn, "main", table)? {
            conn.execute_batch(&format!(
                "DROP TABLE IF EXISTS temp.{copy}; CREATE TEMP TABLE {copy} AS SELECT * FROM main.{table} WHERE TeamID = {TEAM}"
            ))
            .map_err(sql)?;
        }
    }
    Ok(())
}

const SEAT_COLUMNS: &str = "StaffID, ContractType, TeamID, PosInTeam, StartDay, EndSeason, Salary, StartingBonus, RaceBonus, RaceBonusTargetPos, BreakoutClause, AffiliateDualRoleClause";

pub fn season_seats(conn: &Connection, year: i64) -> Result<usize> {
    if !exists(conn, "s", "Staff_Contracts")? || !exists(conn, "main", "Staff_Contracts")? {
        return Ok(0);
    }
    let seat = "k.ContractType = 0 AND k.PosInTeam IN (1, 2) AND k.TeamID BETWEEN 1 AND 10 \
                AND k.StaffID IN (SELECT StaffID FROM {db}.Staff_GameData WHERE StaffType = 0)";
    let ours = seat.replace("{db}", "main");
    let theirs = seat.replace("{db}", "s");
    let displaced = format!(
        "SELECT k.StaffID FROM main.Staff_Contracts k WHERE {ours} AND EXISTS (\
           SELECT 1 FROM s.Staff_Contracts t WHERE t.ContractType = 0 AND t.TeamID = k.TeamID AND t.PosInTeam = k.PosInTeam \
           AND t.StaffID <> k.StaffID AND t.StaffID IN (SELECT StaffID FROM s.Staff_GameData WHERE StaffType = 0))"
    );
    let gone: Vec<i64> = conn
        .prepare(&displaced)
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(sql)?;
    conn.execute_batch(&format!(
        "DELETE FROM main.Staff_Contracts WHERE rowid IN (SELECT k.rowid FROM main.Staff_Contracts k WHERE {ours} AND EXISTS (\
           SELECT 1 FROM s.Staff_Contracts t WHERE t.ContractType = 0 AND t.TeamID = k.TeamID AND t.PosInTeam = k.PosInTeam \
           AND t.StaffID <> k.StaffID AND t.StaffID IN (SELECT StaffID FROM s.Staff_GameData WHERE StaffType = 0)));\
         INSERT OR REPLACE INTO main.Staff_Contracts ({SEAT_COLUMNS}) SELECT {SEAT_COLUMNS} FROM s.Staff_Contracts k \
           WHERE {theirs} AND k.StaffID IN (SELECT StaffID FROM main.Staff_GameData)"
    ))
    .map_err(sql)?;
    let mut freed = 0;
    for id in gone {
        let reserve = conn
            .execute(
                &format!(
                    "INSERT OR IGNORE INTO main.Staff_Contracts ({SEAT_COLUMNS}) SELECT {SEAT_COLUMNS} FROM s.Staff_Contracts k \
                     WHERE k.StaffID = ?1 AND k.ContractType = 0 AND k.TeamID BETWEEN 1 AND 10 AND k.PosInTeam > 2 \
                     AND NOT EXISTS (SELECT 1 FROM main.Staff_Contracts m WHERE m.ContractType = 0 AND m.StaffID = k.StaffID \
                       AND (m.TeamID BETWEEN 1 AND 10 OR m.TeamID = {TEAM})) \
                     AND NOT EXISTS (SELECT 1 FROM main.Staff_Contracts m WHERE m.ContractType = 0 AND m.TeamID = k.TeamID \
                       AND m.PosInTeam = k.PosInTeam AND m.StaffID IN (SELECT StaffID FROM main.Staff_GameData WHERE StaffType = 0))"
                ),
                [id],
            )
            .map_err(sql)?;
        if reserve > 0 && exists(conn, "main", "Races_DriverStandings")? {
            conn.execute(
                "DELETE FROM main.Races_DriverStandings WHERE SeasonID = ?1 AND RaceFormula = 1 AND DriverID = ?2",
                [year, id],
            )
            .map_err(sql)?;
        }
        if one(
            conn,
            &format!("SELECT count(*) FROM main.Staff_Contracts WHERE StaffID = {id} AND ContractType = 0"),
        )? == 0
        {
            freed += 1;
        }
        if one(
            conn,
            &format!("SELECT count(*) FROM main.Staff_Contracts WHERE StaffID = {id}"),
        )? == 0
            && exists(conn, "main", "Races_DriverStandings")?
        {
            conn.execute(
                "DELETE FROM main.Races_DriverStandings WHERE SeasonID = ?1 AND RaceFormula = 1 AND DriverID = ?2",
                [year, id],
            )
            .map_err(sql)?;
        }
    }
    renumber_standings(conn, year)?;
    Ok(freed)
}

fn patience(conn: &Connection) -> Result<usize> {
    const T: &str = "Staff_ContractPatience";
    if !exists(conn, "main", T)? || !exists(conn, "main", "Staff_GameData")? {
        return Ok(0);
    }
    let cols = columns(conn, "main", T)?;
    if !["StaffID", "TeamID"]
        .iter()
        .all(|want| cols.iter().any(|c| c.0 == *want))
    {
        return Ok(0);
    }
    let names: Vec<String> = cols.iter().map(|c| quote(&c.0)).collect();
    let picked: Vec<String> = cols
        .iter()
        .map(|c| match c.0.as_str() {
            "TeamID" => format!("{TEAM}"),
            other => format!("p.{}", quote(other)),
        })
        .collect();
    let before = one(
        conn,
        &format!("SELECT count(*) FROM main.{T} WHERE TeamID = {TEAM}"),
    )?;
    conn.execute_batch(&format!(
        "INSERT OR IGNORE INTO main.{T} ({}) SELECT {} FROM main.{T} p \
         WHERE p.TeamID = (SELECT MIN(k.TeamID) FROM main.{T} k WHERE k.StaffID = p.StaffID AND k.TeamID BETWEEN 1 AND 10) \
         AND p.StaffID IN (SELECT StaffID FROM main.Staff_GameData) \
         AND NOT EXISTS (SELECT 1 FROM main.{T} t WHERE t.StaffID = p.StaffID AND t.TeamID = {TEAM})",
        names.join(", "),
        picked.join(", ")
    ))
    .map_err(sql)?;
    let after = one(
        conn,
        &format!("SELECT count(*) FROM main.{T} WHERE TeamID = {TEAM}"),
    )?;
    Ok((after - before) as usize)
}

fn renumber_standings(conn: &Connection, year: i64) -> Result<()> {
    if !exists(conn, "main", "Races_DriverStandings")? {
        return Ok(());
    }
    conn.execute(
        "UPDATE main.Races_DriverStandings SET Position = n.pos FROM (\
           SELECT DriverID, ROW_NUMBER() OVER (ORDER BY Position, DriverID) AS pos FROM main.Races_DriverStandings \
           WHERE SeasonID = ?1 AND RaceFormula = 1 AND Position > 0) n \
         WHERE Races_DriverStandings.SeasonID = ?1 AND Races_DriverStandings.RaceFormula = 1 \
           AND Races_DriverStandings.Position > 0 AND Races_DriverStandings.DriverID = n.DriverID",
        [year],
    )
    .map_err(sql)?;
    Ok(())
}

pub fn seat_standings(conn: &Connection, year: i64) -> Result<usize> {
    for table in ["Races_DriverStandings", "Staff_Contracts", "Staff_GameData"] {
        if !exists(conn, "main", table)? {
            return Ok(0);
        }
    }
    conn.execute(
        &format!(
            "INSERT OR IGNORE INTO main.Races_DriverStandings (SeasonID, DriverID, Points, Position, RaceFormula) \
             SELECT ?1, c.StaffID, 0, (SELECT MAX(d.Position) FROM main.Races_DriverStandings d WHERE d.SeasonID = ?1 AND d.RaceFormula = 1) \
                 + ROW_NUMBER() OVER (ORDER BY p.Position IS NULL, p.Position, c.TeamID, c.PosInTeam), 1 \
             FROM (SELECT k.StaffID, MIN(k.TeamID) AS TeamID, MIN(k.PosInTeam) AS PosInTeam FROM main.Staff_Contracts k \
                   JOIN main.Staff_GameData g ON g.StaffID = k.StaffID AND g.StaffType = 0 \
                   WHERE k.ContractType = 0 AND k.PosInTeam IN (1, 2) AND (k.TeamID BETWEEN 1 AND 10 OR k.TeamID = {TEAM}) \
                   GROUP BY k.StaffID) c \
             LEFT JOIN main.Races_DriverStandings p ON p.SeasonID = ?1 - 1 AND p.RaceFormula = 1 AND p.DriverID = c.StaffID \
             WHERE EXISTS (SELECT 1 FROM main.Races_DriverStandings d WHERE d.SeasonID = ?1 AND d.RaceFormula = 1) \
               AND NOT EXISTS (SELECT 1 FROM main.Races_DriverStandings d WHERE d.SeasonID = ?1 AND d.RaceFormula = 1 AND d.DriverID = c.StaffID)"
        ),
        [year],
    )
    .map_err(sql)
}

/// The race seats of the grid that more than one driver holds, as a line for the log; only reads the save.
pub fn doubled_seats(conn: &Connection) -> Option<String> {
    if !is_custom(conn).ok()? {
        return None;
    }
    let seats: Vec<(i64, i64, String)> = conn
        .prepare(&format!(
            "SELECT k.TeamID, k.PosInTeam, group_concat(k.StaffID, ', ') FROM main.Staff_Contracts k \
             JOIN main.Staff_GameData g ON g.StaffID = k.StaffID AND g.StaffType = 0 \
             WHERE k.ContractType = 0 AND k.PosInTeam IN (1, 2) AND (k.TeamID BETWEEN 1 AND 10 OR k.TeamID = {TEAM}) \
             GROUP BY k.TeamID, k.PosInTeam HAVING count(*) > 1 ORDER BY k.TeamID, k.PosInTeam"
        ))
        .and_then(|mut s| {
            s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect()
        })
        .ok()?;
    let named: Vec<String> = seats
        .iter()
        .map(|(team, pos, staff)| format!("team {team} seat {pos} (staff {staff})"))
        .collect();
    (!named.is_empty()).then(|| {
        format!(
            "custom_team: more than one driver holds {}; the save is left as it is",
            named.join(", ")
        )
    })
}

const KNOWN_SUPPLIER: &str = "IN (SELECT Value FROM main.Parts_Enum_EngineManufacturers)";

/// Gives every `Parts_TeamHistory` row that names an engine supplier the database doesn't have the season's supplier for
/// that team, or else the one most teams have that year, so a supplier that's gone never stops a start.
pub fn suppliers(conn: &Connection) -> Result<Vec<String>> {
    if !exists(conn, "main", "Parts_TeamHistory")? || !exists(conn, "main", "Parts_Enum_EngineManufacturers")?
    {
        return Ok(Vec::new());
    }
    let lost = conn
        .prepare(&format!(
            "SELECT SeasonID, TeamID, EngineManufacturer FROM main.Parts_TeamHistory \
             WHERE EngineManufacturer NOT {KNOWN_SUPPLIER} ORDER BY SeasonID, TeamID"
        ))
        .and_then(|mut s| {
            s.query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(sql)?;
    let seasons_own = season_attached(conn)? && exists(conn, "s", "Parts_TeamHistory")?;
    let mut notes = Vec::new();
    for (season, team, value) in lost {
        let mut picks = Vec::new();
        if seasons_own {
            picks.push(format!(
                "SELECT EngineManufacturer FROM s.Parts_TeamHistory WHERE SeasonID = {season} AND TeamID = {team} \
                 AND EngineManufacturer {KNOWN_SUPPLIER}"
            ));
        }
        picks.push(format!(
            "SELECT EngineManufacturer FROM main.Parts_TeamHistory WHERE EngineManufacturer {KNOWN_SUPPLIER} \
             GROUP BY EngineManufacturer ORDER BY sum(SeasonID = {season}) DESC, count(*) DESC, EngineManufacturer LIMIT 1"
        ));
        picks.push("SELECT Value FROM main.Parts_Enum_EngineManufacturers ORDER BY Value LIMIT 1".to_owned());
        for pick in picks {
            let changed = conn
                .execute(
                    &format!(
                        "UPDATE main.Parts_TeamHistory SET EngineManufacturer = ({pick}) \
                         WHERE SeasonID = {season} AND TeamID = {team} AND EXISTS ({pick})"
                    ),
                    [],
                )
                .map_err(sql)?;
            if changed > 0 {
                let used = one(
                    conn,
                    &format!(
                        "SELECT EngineManufacturer FROM main.Parts_TeamHistory WHERE SeasonID = {season} AND TeamID = {team}"
                    ),
                )?;
                notes.push(format!(
                    "note: team {team} had engine supplier {value} in {season}, which this season doesn't have; it uses supplier {used}"
                ));
                break;
            }
        }
    }
    Ok(notes)
}

pub fn keep(conn: &Connection, year: i64, delta: i64, yd: i64) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    notes.push(format!(
        "note: your custom team (TeamID {TEAM}) is kept as the eleventh team; the season's own team {TEAM} is left out"
    ));
    let (taken, filled) = displaced(conn, year)?;
    if taken > 0 {
        notes.push(format!(
            "note: {taken} staff member(s) of your team were under contract with another team in the season; they stay with your team"
        ));
    }
    if filled > 0 {
        notes.push(format!(
            "note: {filled} race seat(s) of the season had no driver and were given to free drivers"
        ));
    }
    notes.extend(unfit_picks(conn, year)?);
    seat_standings(conn, year)?;
    car_numbers(conn)?;
    conn.execute_batch(&format!(
        "UPDATE main.Staff_Contracts SET StartDay = {start}, EndSeason = MAX({year}, EndSeason - {yd}) WHERE TeamID = {TEAM}",
        start = day_expr("StartDay", delta, yd),
    ))
    .map_err(sql)?;
    if exists(conn, "main", "Parts_TeamHistory")? {
        conn.execute_batch(&format!(
            "CREATE TEMP TABLE _cat_engine AS SELECT COALESCE(\
               (SELECT EngineManufacturer FROM temp._cat_history ORDER BY SeasonID DESC LIMIT 1), \
               (SELECT EngineManufacturer FROM main.Parts_TeamHistory WHERE TeamID = {TEAM} ORDER BY SeasonID DESC LIMIT 1), \
               (SELECT EngineManufacturer FROM main.Parts_TeamHistory WHERE SeasonID = {year} GROUP BY EngineManufacturer ORDER BY count(*) DESC LIMIT 1)) AS e;\
             DELETE FROM main.Parts_TeamHistory WHERE TeamID = {TEAM};\
             INSERT INTO main.Parts_TeamHistory (SeasonID, TeamID, EngineManufacturer) SELECT {year}, {TEAM}, e FROM _cat_engine WHERE e IS NOT NULL;\
             DROP TABLE _cat_engine"
        ))
        .map_err(sql)?;
    }
    notes.extend(suppliers(conn)?);
    if exists(conn, "main", "Board_SeasonObjectives")? {
        conn.execute_batch(&format!(
            "DELETE FROM main.Board_SeasonObjectives WHERE TeamID = {TEAM};\
             INSERT INTO main.Board_SeasonObjectives (TeamID, SeasonID, TargetPos, State) \
             SELECT {TEAM}, {year}, TargetPos, State FROM temp._cat_objective ORDER BY SeasonID DESC LIMIT 1"
        ))
        .map_err(sql)?;
    }
    if exists(conn, "main", "Board_Objectives")? {
        conn.execute_batch(&format!(
            "UPDATE main.Board_Objectives SET StartYear = StartYear - {yd}, TargetEndYear = TargetEndYear - {yd}, \
             EndYear = EndYear - {yd} WHERE TeamID = {TEAM}"
        ))
        .map_err(sql)?;
    }
    conn.execute_batch("DROP TABLE IF EXISTS temp._cat_history; DROP TABLE IF EXISTS temp._cat_objective")
        .map_err(sql)?;
    let added = patience(conn)?;
    if added > 0 {
        notes.push(format!(
            "note: {added} staff member(s) the season adds had no contract patience row for your team; they were given one"
        ));
    }
    Ok(notes)
}

fn car_numbers(conn: &Connection) -> Result<()> {
    if !exists(conn, "main", "Staff_DriverData")?
        || !columns(conn, "main", "Staff_DriverData")?
            .iter()
            .any(|(c, _)| c == "AssignedCarNumber")
    {
        return Ok(());
    }
    conn.execute_batch(&format!(
        "UPDATE main.Staff_DriverData SET AssignedCarNumber = (\
           SELECT c.PosInTeam FROM main.Staff_Contracts c WHERE c.StaffID = Staff_DriverData.StaffID AND c.ContractType = 0 \
           AND c.PosInTeam IN (1, 2) AND (c.TeamID BETWEEN 1 AND 10 OR c.TeamID = {TEAM})) \
         WHERE StaffID IN (SELECT c.StaffID FROM main.Staff_Contracts c WHERE c.ContractType = 0 AND c.PosInTeam IN (1, 2) \
           AND (c.TeamID BETWEEN 1 AND 10 OR c.TeamID = {TEAM}))"
    ))
    .map_err(sql)
}

/// Who may take a race seat that needs a driver, the best kind first. Everyone is at least 18 on 1 January, not
/// retired and not a stand-in the game generated.
#[derive(Clone, Copy)]
enum Pool {
    Free,
    Reserve,
    Unlicensed,
    Feeder,
}

const POOLS: [Pool; 4] = [Pool::Free, Pool::Reserve, Pool::Unlicensed, Pool::Feeder];

const RACE_SEAT: &str = "c.PosInTeam IN (1, 2) AND (c.TeamID BETWEEN 1 AND 10 OR c.TeamID = 32)";

fn signed(filter: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM main.Staff_Contracts c WHERE c.StaffID = g.StaffID AND c.ContractType = 0 AND {filter})"
    )
}

fn pick(conn: &Connection, year: i64, team: i64, filter: &str, skip: &[i64]) -> Result<Option<i64>> {
    let skip: Vec<String> = skip.iter().map(i64::to_string).collect();
    Ok(conn
        .query_row(
            &format!(
                "SELECT g.StaffID FROM main.Staff_GameData g \
                 JOIN main.Staff_DriverData d ON d.StaffID = g.StaffID \
                 LEFT JOIN main.Races_DriverStandings p ON p.DriverID = g.StaffID AND p.SeasonID = {year} - 1 AND p.RaceFormula = 1 \
                 WHERE g.StaffType = 0 AND g.Retired = 0 AND g.StaffID NOT IN ({skip}) AND {filter} \
                 ORDER BY d.HasSuperLicense DESC, NOT {own}, p.Position IS NULL, p.Position, g.StaffID LIMIT 1",
                skip = skip.join(", "),
                own = signed(&format!("c.TeamID = {team}"))
            ),
            [],
            |r| r.get(0),
        )
        .ok())
}

fn replacement(conn: &Connection, year: i64, team: i64, skip: &[i64]) -> Result<Option<i64>> {
    let mut grown = String::from("1");
    if generated_column(conn)? {
        grown.push_str(
            " AND g.StaffID NOT IN (SELECT StaffID FROM main.Staff_BasicData WHERE IFNULL(IsGeneratedForCustomTeam, 0) = 1)",
        );
    }
    if exists(conn, "main", "Staff_BasicData")? {
        grown.push_str(&format!(
            " AND g.StaffID NOT IN (SELECT StaffID FROM main.Staff_BasicData WHERE DOB > 0 \
             AND date('1899-12-30', '+' || DOB || ' days') > '{}-01-01')",
            year - 18
        ));
    }
    for pool in POOLS {
        let free = format!("NOT {}", signed("1"));
        let filter = match pool {
            Pool::Free => format!("{free} AND d.HasSuperLicense = 1"),
            Pool::Reserve => format!(
                "{} AND NOT {}",
                signed("(c.TeamID BETWEEN 1 AND 10 OR c.TeamID = 32) AND c.PosInTeam > 2"),
                signed(RACE_SEAT)
            ),
            Pool::Unlicensed => free,
            Pool::Feeder => format!(
                "{} AND NOT {}",
                signed("c.TeamID BETWEEN 11 AND 31"),
                signed(RACE_SEAT)
            ),
        };
        if let Some(found) = pick(conn, year, team, &format!("{grown} AND {filter}"), skip)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// Ends the reserve or feeder contract of a driver who takes a race seat and gives them the super licence.
fn call_up(conn: &Connection, id: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM main.Staff_Contracts WHERE StaffID = ?1 AND ContractType = 0",
        [id],
    )
    .map_err(sql)?;
    conn.execute(
        "UPDATE main.Staff_DriverData SET HasSuperLicense = 1 WHERE StaffID = ?1",
        [id],
    )
    .map_err(sql)?;
    Ok(())
}

fn generated_column(conn: &Connection) -> Result<bool> {
    Ok(exists(conn, "main", "Staff_BasicData")?
        && columns(conn, "main", "Staff_BasicData")?
            .iter()
            .any(|c| c.0 == "IsGeneratedForCustomTeam"))
}

fn season_attached(conn: &Connection) -> Result<bool> {
    let mut stmt = conn.prepare("PRAGMA database_list").map_err(sql)?;
    let names: Vec<String> = stmt.query_map([], |r| r.get(1)).map_err(sql)?.flatten().collect();
    Ok(names.iter().any(|n| n == "s"))
}

fn unfit_reason(
    conn: &Connection,
    id: i64,
    year: i64,
    in_season: bool,
    generated: bool,
) -> Result<Option<String>> {
    if generated
        && one(
            conn,
            &format!(
                "SELECT count(*) FROM main.Staff_BasicData WHERE StaffID = {id} AND IFNULL(IsGeneratedForCustomTeam, 0) = 1"
            ),
        )? > 0
    {
        return Ok(Some("a game-generated stand-in".into()));
    }
    if in_season
        && one(
            conn,
            &format!("SELECT count(*) FROM s.Staff_GameData WHERE StaffID = {id}"),
        )? == 0
    {
        return Ok(Some("not in the season".into()));
    }
    if one(
        conn,
        &format!("SELECT count(*) FROM main.Staff_GameData WHERE StaffID = {id} AND IFNULL(Retired, 0) = 1"),
    )? > 0
    {
        return Ok(Some("retired".into()));
    }
    if exists(conn, "main", "Staff_BasicData")? {
        let born: Option<String> = conn
            .query_row(
                &format!(
                    "SELECT date('1899-12-30', '+' || DOB || ' days') FROM main.Staff_BasicData WHERE StaffID = {id} AND DOB > 0"
                ),
                [],
                |r| r.get(0),
            )
            .ok()
            .flatten();
        if let Some(born) = born.filter(|b| b.len() == 10) {
            let birth_year: i64 = born[..4].parse().unwrap_or(year - 30);
            let age = year - birth_year - i64::from(&born[5..] > "01-01");
            if age < 18 {
                return Ok(Some(format!("under 18, age {age}")));
            }
        }
    }
    if one(
        conn,
        &format!(
            "SELECT count(*) FROM main.Staff_DriverData WHERE StaffID = {id} AND IFNULL(HasSuperLicense, 0) = 1"
        ),
    )? == 0
    {
        return Ok(Some("no super licence".into()));
    }
    Ok(None)
}

fn name_of(conn: &Connection, id: i64) -> String {
    let named: Option<String> = exists(conn, "main", "Staff_BasicData")
        .ok()
        .filter(|has| *has)
        .and_then(|_| {
            conn.query_row(
                &format!(
                    "SELECT FirstName || ' ' || LastName FROM main.Staff_BasicData WHERE StaffID = {id}"
                ),
                [],
                |r| r.get(0),
            )
            .ok()
        });
    named.unwrap_or_else(|| format!("staff {id}"))
}

fn unfit_picks(conn: &Connection, year: i64) -> Result<Vec<String>> {
    let seats: Vec<(i64, i64)> = conn
        .prepare(&format!(
            "SELECT k.PosInTeam, k.StaffID FROM main.Staff_Contracts k \
             JOIN main.Staff_GameData g ON g.StaffID = k.StaffID \
             WHERE k.TeamID = {TEAM} AND k.ContractType = 0 AND k.PosInTeam IN (1, 2) AND g.StaffType = 0 \
             ORDER BY k.PosInTeam"
        ))
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    let in_season = season_attached(conn)? && exists(conn, "s", "Staff_GameData")?;
    let generated = generated_column(conn)?;
    let mut notes = Vec::new();
    let mut gone = Vec::new();
    for (pos, old) in seats {
        let Some(why) = unfit_reason(conn, old, year, in_season, generated)? else {
            continue;
        };
        gone.push(old);
        let Some(free) = replacement(conn, year, TEAM, &gone)? else {
            gone.pop();
            notes.push(format!(
                "custom_team: seat {pos}: {} can't race in {year} ({why}), and no other driver can take the seat, so they keep it",
                name_of(conn, old)
            ));
            continue;
        };
        let (was, now) = (name_of(conn, old), name_of(conn, free));
        call_up(conn, free)?;
        conn.execute(
            &format!(
                "UPDATE main.Staff_Contracts SET StaffID = {free} WHERE StaffID = {old} AND ContractType = 0 AND TeamID = {TEAM}"
            ),
            [],
        )
        .map_err(sql)?;
        if one(
            conn,
            &format!("SELECT count(*) FROM main.Staff_Contracts WHERE StaffID = {old}"),
        )? == 0
            && exists(conn, "main", "Races_DriverStandings")?
        {
            conn.execute(
                "DELETE FROM main.Races_DriverStandings WHERE SeasonID = ?1 AND RaceFormula = 1 AND DriverID = ?2",
                [year, old],
            )
            .map_err(sql)?;
            renumber_standings(conn, year)?;
        }
        notes.push(format!(
            "custom_team: seat {pos}: {was} can't race in {year} ({why}), {now} takes it"
        ));
    }
    Ok(notes)
}

fn displaced(conn: &Connection, year: i64) -> Result<(usize, usize)> {
    let held = format!(
        "EXISTS (SELECT 1 FROM main.Staff_Contracts c WHERE c.TeamID = {TEAM} AND c.StaffID = o.StaffID AND c.ContractType = o.ContractType AND o.TeamID <> {TEAM})"
    );
    let lost = "o.StaffID NOT IN (SELECT StaffID FROM main.Staff_GameData)";
    conn.execute_batch(&format!(
        "CREATE TEMP TABLE _cat_gone AS SELECT o.* FROM main.Staff_Contracts o WHERE {held} OR {lost};\
         DELETE FROM main.Staff_Contracts WHERE rowid IN (SELECT o.rowid FROM main.Staff_Contracts o WHERE {held} OR {lost})"
    ))
    .map_err(sql)?;
    let taken = one(conn, &format!("SELECT count(*) FROM _cat_gone o WHERE {held}"))? as usize;
    let seats: Vec<(i64, i64)> = conn
        .prepare(
            "SELECT t.TeamID, p.pos FROM main.Teams t CROSS JOIN (SELECT 1 AS pos UNION SELECT 2) p \
             WHERE (t.TeamID BETWEEN 1 AND 10 OR t.TeamID = 32) AND NOT EXISTS (SELECT 1 FROM main.Staff_Contracts k \
               JOIN main.Staff_GameData g ON g.StaffID = k.StaffID \
               WHERE k.TeamID = t.TeamID AND k.PosInTeam = p.pos AND k.ContractType = 0 AND g.StaffType = 0) \
             ORDER BY t.TeamID, p.pos",
        )
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    let columns = "ContractType, TeamID, PosInTeam, StartDay, EndSeason, Salary, StartingBonus, RaceBonus, RaceBonusTargetPos, BreakoutClause, AffiliateDualRoleClause";
    for (team, pos) in &seats {
        let free = match replacement(conn, year, *team, &[])? {
            Some(found) => Some(found),
            None => pick(conn, year, *team, &format!("NOT {}", signed(RACE_SEAT)), &[])?,
        };
        let Some(free) = free else {
            return Err(Error::Other(format!(
                "no free driver is left for seat {pos} of team {team}, which a driver of your custom team left empty"
            )));
        };
        call_up(conn, free)?;
        let done = conn
            .execute(
                &format!(
                    "INSERT INTO main.Staff_Contracts (StaffID, {columns}) SELECT {free}, {columns} FROM (\
                       SELECT 0 AS rank, * FROM _cat_gone WHERE ContractType = 0 AND TeamID = {team} AND PosInTeam = {pos} \
                       UNION ALL SELECT 1, * FROM main.Staff_Contracts WHERE ContractType = 0 AND TeamID = {team} AND PosInTeam IN (1, 2) AND PosInTeam <> {pos} \
                       ORDER BY rank LIMIT 1)"
                ),
                [],
            )
            .map_err(sql)?;
        if done == 0 {
            let day = match exists(conn, "main", "Player_State")? {
                true => "(SELECT Day FROM main.Player_State)",
                false => "43831",
            };
            conn.execute(
                &format!(
                    "INSERT INTO main.Staff_Contracts (StaffID, ContractType, TeamID, PosInTeam, StartDay, EndSeason) \
                     VALUES ({free}, 0, {team}, {pos}, {day}, {year} + 1)"
                ),
                [],
            )
            .map_err(sql)?;
        }
    }
    conn.execute_batch("DROP TABLE _cat_gone").map_err(sql)?;
    Ok((taken, seats.len()))
}

pub fn is_marked(conn: &Connection) -> Result<bool> {
    if !exists(conn, "main", MARKER)? {
        return Ok(false);
    }
    Ok(one(
        conn,
        &format!(
            "SELECT count(*) FROM main.{} WHERE Key = '{MARKER_KEY}' AND Value = '1'",
            MARKER
        ),
    )? > 0)
}

pub fn mark(conn: &Connection) -> Result<()> {
    conn.execute(
        &format!("INSERT OR REPLACE INTO {MARKER} (Key, Value) VALUES (?1, '1')"),
        [MARKER_KEY],
    )
    .map_err(sql)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = "
        CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY, TeamName TEXT NOT NULL, IsCustomTeam INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE Staff_GameData (StaffID INTEGER PRIMARY KEY, StaffType INTEGER NOT NULL DEFAULT 0, Retired INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE Staff_DriverData (StaffID INTEGER PRIMARY KEY, HasSuperLicense INTEGER NOT NULL DEFAULT 1, AssignedCarNumber INTEGER NOT NULL DEFAULT 1);
        CREATE TABLE Staff_Contracts (StaffID INTEGER NOT NULL, ContractType INTEGER NOT NULL DEFAULT 0, TeamID INTEGER NOT NULL, PosInTeam INTEGER NOT NULL,
            StartDay INTEGER NOT NULL DEFAULT 45340, EndSeason INTEGER NOT NULL DEFAULT 2026, Salary INTEGER NOT NULL DEFAULT 100,
            StartingBonus INTEGER NOT NULL DEFAULT 0, RaceBonus INTEGER NOT NULL DEFAULT 0, RaceBonusTargetPos INTEGER NOT NULL DEFAULT 1,
            BreakoutClause REAL NOT NULL DEFAULT 0.5, AffiliateDualRoleClause INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (StaffID, ContractType, TeamID),
            FOREIGN KEY (StaffID) REFERENCES Staff_GameData (StaffID), FOREIGN KEY (TeamID) REFERENCES Teams (TeamID));
        CREATE TABLE Parts_Designs (DesignID INTEGER PRIMARY KEY, TeamID INTEGER NOT NULL REFERENCES Teams (TeamID));
        CREATE TABLE Parts_Designs_StatValues (DesignID INTEGER NOT NULL REFERENCES Parts_Designs (DesignID), PartStat INTEGER NOT NULL, Value REAL, PRIMARY KEY (DesignID, PartStat));
        CREATE TABLE Parts_TeamHistory (SeasonID INTEGER NOT NULL, TeamID INTEGER NOT NULL, EngineManufacturer INTEGER NOT NULL, PRIMARY KEY (SeasonID, TeamID));
        CREATE TABLE Board_SeasonObjectives (TeamID INTEGER NOT NULL, SeasonID INTEGER NOT NULL, TargetPos INTEGER NOT NULL, State INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (TeamID, SeasonID));
        CREATE TABLE Board_Objectives (TeamID INTEGER NOT NULL, Type INTEGER NOT NULL, StartYear INTEGER NOT NULL, TargetEndYear INTEGER NOT NULL, State INTEGER NOT NULL DEFAULT 0, EndYear INTEGER);
        CREATE TABLE Races_DriverStandings (SeasonID INTEGER NOT NULL, DriverID INTEGER NOT NULL, Points INTEGER NOT NULL, Position INTEGER NOT NULL, RaceFormula INTEGER NOT NULL DEFAULT 1, PRIMARY KEY (SeasonID, DriverID, RaceFormula));
        CREATE TABLE Player (TeamID INTEGER, CustomTeamEnabled INTEGER);
        CREATE TABLE Staff_BasicData (StaffID INTEGER PRIMARY KEY, FirstName TEXT, LastName TEXT, DOB INTEGER, IsGeneratedForCustomTeam INTEGER NOT NULL DEFAULT 0);
    ";

    fn drivers(conn: &Connection, ids: &[i64]) {
        for id in ids {
            conn.execute_batch(&format!(
                "INSERT INTO Staff_GameData (StaffID) VALUES ({id}); INSERT INTO Staff_DriverData (StaffID) VALUES ({id});"
            ))
            .unwrap();
        }
    }

    fn seat(conn: &Connection, staff: i64, team: i64, pos: i64) {
        conn.execute_batch(&format!(
            "INSERT INTO Staff_Contracts (StaffID, TeamID, PosInTeam) VALUES ({staff}, {team}, {pos})"
        ))
        .unwrap();
    }

    fn file(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "swofty-custom-team-{tag}-{}-{}.db",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn stock(path: &Path) {
        let c = Connection::open(path).unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c.execute_batch(
            "INSERT INTO Teams VALUES (1, 'Ferrari', 0), (2, 'McLaren', 0), (32, 'CustomTeam', 1);
             INSERT INTO Parts_TeamHistory VALUES (2024, 1, 1), (2024, 32, 2);",
        )
        .unwrap();
    }

    #[test]
    fn a_season_that_gives_team_32_to_another_team_is_made_neutral_without_touching_the_season_file() {
        let (v, s) = (file("v"), file("s"));
        stock(&v);
        std::fs::copy(&v, &s).unwrap();
        let c = Connection::open(&s).unwrap();
        c.execute_batch(
            "UPDATE Teams SET TeamName = 'Cadillac', IsCustomTeam = 0 WHERE TeamID = 32;
             INSERT INTO Staff_GameData (StaffID) VALUES (8), (17);
             INSERT INTO Staff_Contracts (StaffID, TeamID, PosInTeam) VALUES (8, 32, 1), (17, 32, 2);
             INSERT INTO Parts_Designs VALUES (100, 32), (101, 1);
             INSERT INTO Parts_Designs_StatValues VALUES (100, 0, 1.0), (101, 0, 2.0);
             INSERT INTO Parts_TeamHistory VALUES (2026, 32, 1);",
        )
        .unwrap();
        drop(c);
        let before = std::fs::read(&s).unwrap();
        let neutral = neutral_season(&s, &v).unwrap();
        let n = Connection::open(&neutral).unwrap();
        let count = |sql: &str| -> i64 { n.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(
            n.query_row("SELECT TeamName FROM Teams WHERE TeamID = 32", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "CustomTeam"
        );
        assert_eq!(count("SELECT IsCustomTeam FROM Teams WHERE TeamID = 32"), 1);
        assert_eq!(count("SELECT count(*) FROM Staff_Contracts"), 0);
        assert_eq!(count("SELECT count(*) FROM Parts_Designs WHERE TeamID = 32"), 0);
        assert_eq!(
            count("SELECT count(*) FROM Parts_Designs_StatValues WHERE DesignID = 100"),
            0
        );
        assert_eq!(
            count("SELECT count(*) FROM Parts_Designs_StatValues WHERE DesignID = 101"),
            1
        );
        assert_eq!(count("SELECT count(*) FROM Parts_Designs WHERE TeamID = 1"), 1);
        assert_eq!(
            count("SELECT count(*) FROM Parts_TeamHistory WHERE TeamID = 32"),
            1
        );
        assert_eq!(
            count("SELECT EngineManufacturer FROM Parts_TeamHistory WHERE TeamID = 32"),
            2
        );
        drop(n);
        assert_eq!(std::fs::read(&s).unwrap(), before);
        for p in [v, s, neutral] {
            std::fs::remove_file(p).ok();
        }
    }

    #[test]
    fn a_season_that_paints_team_32_does_not_take_the_custom_teams_livery_tables() {
        let (v, s) = (file("v3"), file("s3"));
        stock(&v);
        Connection::open(&v)
            .unwrap()
            .execute_batch(
                "CREATE TABLE Teams_Custom_Livery (LiveryType INTEGER PRIMARY KEY, DecalMaskIndex INTEGER)",
            )
            .unwrap();
        std::fs::copy(&v, &s).unwrap();
        Connection::open(&s)
            .unwrap()
            .execute_batch("INSERT INTO Teams_Custom_Livery VALUES (0, 0), (1, 0)")
            .unwrap();
        let neutral = neutral_season(&s, &v).unwrap();
        let n = Connection::open(&neutral).unwrap();
        assert_eq!(
            n.query_row("SELECT count(*) FROM Teams_Custom_Livery", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        drop(n);
        for p in [v, s, neutral] {
            std::fs::remove_file(p).ok();
        }
    }

    #[test]
    fn a_season_without_the_custom_team_slot_changed_stays_the_same_for_the_other_teams() {
        let (v, s) = (file("v2"), file("s2"));
        stock(&v);
        std::fs::copy(&v, &s).unwrap();
        let c = Connection::open(&s).unwrap();
        c.execute_batch("UPDATE Teams SET TeamName = 'Scuderia' WHERE TeamID = 1; INSERT INTO Parts_TeamHistory VALUES (2021, 1, 4)")
            .unwrap();
        drop(c);
        let neutral = neutral_season(&s, &v).unwrap();
        let (a, b) = (Connection::open(&s).unwrap(), Connection::open(&neutral).unwrap());
        for q in [
            "SELECT group_concat(TeamName) FROM (SELECT TeamName FROM Teams ORDER BY TeamID)",
            "SELECT group_concat(SeasonID || '/' || TeamID) FROM (SELECT * FROM Parts_TeamHistory ORDER BY SeasonID, TeamID)",
        ] {
            assert_eq!(
                a.query_row(q, [], |r| r.get::<_, String>(0)).unwrap(),
                b.query_row(q, [], |r| r.get::<_, String>(0)).unwrap()
            );
        }
        drop((a, b));
        for p in [v, s, neutral] {
            std::fs::remove_file(p).ok();
        }
    }

    #[test]
    fn the_custom_team_switch_makes_a_custom_team_career_whichever_team_the_player_manages() {
        let c = Connection::open_in_memory().unwrap();
        assert!(!is_custom(&c).unwrap());
        c.execute_batch(SCHEMA).unwrap();
        c.execute_batch("INSERT INTO Player VALUES (32, 0)").unwrap();
        assert!(!is_custom(&c).unwrap());
        for team in [32, 9] {
            c.execute_batch(&format!(
                "UPDATE Player SET TeamID = {team}, CustomTeamEnabled = 1"
            ))
            .unwrap();
            assert!(is_custom(&c).unwrap(), "team {team}");
        }
    }

    #[test]
    fn the_created_team_is_kept_and_the_player_stays_on_the_team_they_manage() {
        for team in [32, 9] {
            let c = career();
            seat(&c, 20, TEAM, 1);
            c.execute_batch(&format!(
                "UPDATE Player SET TeamID = {team};\
                 INSERT INTO Parts_TeamHistory VALUES (2024, 32, 4);"
            ))
            .unwrap();
            remember(&c).unwrap();
            keep(&c, 2026, -728, -2).unwrap();
            assert_eq!(q(&c, "SELECT TeamID FROM Player"), team);
            assert_eq!(
                q(&c, "SELECT TeamID FROM Staff_Contracts WHERE StaffID = 20"),
                TEAM
            );
            assert_eq!(
                q(
                    &c,
                    "SELECT EngineManufacturer FROM Parts_TeamHistory WHERE TeamID = 32 AND SeasonID = 2026"
                ),
                4
            );
        }
    }

    fn career() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c.execute_batch(
            "INSERT INTO Teams VALUES (1, 'Ferrari', 0), (2, 'McLaren', 0), (32, 'Mine', 1);
             INSERT INTO Player VALUES (32, 1);",
        )
        .unwrap();
        drivers(&c, &[10, 11, 12, 13, 20, 21, 22]);
        c
    }

    fn q(c: &Connection, sql: &str) -> i64 {
        c.query_row(sql, [], |r| r.get::<_, Option<i64>>(0))
            .unwrap()
            .unwrap_or(-1)
    }

    #[test]
    fn a_driver_the_season_put_on_another_team_stays_with_the_custom_team_and_the_vacated_seat_gets_a_free_driver()
     {
        let c = career();
        seat(&c, 10, 32, 1);
        seat(&c, 20, 32, 2);
        seat(&c, 10, 1, 1);
        seat(&c, 11, 1, 2);
        seat(&c, 12, 2, 1);
        seat(&c, 13, 2, 2);
        c.execute_batch("INSERT INTO Races_DriverStandings VALUES (2020, 21, 5, 1, 1), (2020, 22, 3, 2, 1)")
            .unwrap();
        let notes = {
            remember(&c).unwrap();
            keep(&c, 2021, 364, 3)
        }
        .unwrap();
        assert!(
            notes
                .iter()
                .any(|n| n.contains("1 staff member") && notes.iter().any(|n| n.contains("1 race seat"))),
            "{notes:?}"
        );
        assert_eq!(
            q(&c, "SELECT count(*) FROM Staff_Contracts WHERE StaffID = 10"),
            1
        );
        assert_eq!(q(&c, "SELECT TeamID FROM Staff_Contracts WHERE StaffID = 10"), 32);
        assert_eq!(q(&c, "SELECT count(*) FROM Staff_Contracts WHERE TeamID = 32"), 2);
        assert_eq!(
            q(
                &c,
                "SELECT StaffID FROM Staff_Contracts WHERE TeamID = 1 AND PosInTeam = 1"
            ),
            21
        );
        assert_eq!(
            q(
                &c,
                "SELECT StaffID FROM Staff_Contracts WHERE TeamID = 1 AND PosInTeam = 2"
            ),
            11
        );
        assert_eq!(q(&c, "SELECT count(*) FROM Staff_Contracts WHERE TeamID = 2"), 2);
        for (staff, car) in [(10, 1), (20, 2), (21, 1), (11, 2)] {
            assert_eq!(
                q(
                    &c,
                    &format!("SELECT AssignedCarNumber FROM Staff_DriverData WHERE StaffID = {staff}")
                ),
                car
            );
        }
    }

    fn person(c: &Connection, id: i64, first: &str, last: &str, dob: i64, generated: i64) {
        c.execute_batch(&format!(
            "INSERT INTO Staff_BasicData VALUES ({id}, '{first}', '{last}', {dob}, {generated})"
        ))
        .unwrap();
    }

    #[test]
    fn a_junior_pick_and_a_generated_stand_in_lose_their_seats_to_the_best_free_drivers_and_a_valid_pick_stays()
     {
        let c = career();
        drivers(&c, &[30, 31, 32]);
        c.execute_batch("UPDATE Staff_DriverData SET HasSuperLicense = 0 WHERE StaffID = 30")
            .unwrap();
        for (id, first, last, dob, generated) in [
            (30, "Max", "Junior", 33604, 0),
            (31, "Beatriz", "Nogueira", 25000, 1),
            (32, "Fernando", "Alonso", 29000, 0),
            (21, "Free", "Second", 29000, 0),
            (22, "Free", "First", 29000, 0),
        ] {
            person(&c, id, first, last, dob, generated);
        }
        seat(&c, 30, 32, 1);
        seat(&c, 31, 32, 2);
        for (staff, team, pos) in [(10, 1, 1), (11, 1, 2), (12, 2, 1), (13, 2, 2)] {
            seat(&c, staff, team, pos);
        }
        c.execute_batch(
            "INSERT INTO Races_DriverStandings VALUES (2007, 22, 9, 1, 1), (2007, 21, 5, 2, 1), (2008, 30, 0, 1, 1), (2008, 31, 0, 2, 1)",
        )
        .unwrap();
        remember(&c).unwrap();
        let notes = keep(&c, 2008, 364, 16).unwrap();
        assert!(
            notes.contains(
                &"custom_team: seat 1: Max Junior can't race in 2008 (under 18, age 16), Free First takes it"
                    .to_string()
            ),
            "{notes:?}"
        );
        assert!(notes.contains(&"custom_team: seat 2: Beatriz Nogueira can't race in 2008 (a game-generated stand-in), Free Second takes it".to_string()), "{notes:?}");
        assert_eq!(
            q(
                &c,
                "SELECT StaffID FROM Staff_Contracts WHERE TeamID = 32 AND PosInTeam = 1"
            ),
            22
        );
        assert_eq!(
            q(
                &c,
                "SELECT StaffID FROM Staff_Contracts WHERE TeamID = 32 AND PosInTeam = 2"
            ),
            21
        );
        assert_eq!(
            q(
                &c,
                "SELECT count(*) FROM Staff_Contracts WHERE StaffID IN (30, 31)"
            ),
            0
        );
        assert_eq!(
            q(
                &c,
                "SELECT count(*) FROM Races_DriverStandings WHERE DriverID IN (30, 31)"
            ),
            0
        );
        assert_eq!(q(&c, "SELECT count(*) FROM Staff_Contracts WHERE TeamID = 32"), 2);
        assert_eq!(
            q(
                &c,
                "SELECT AssignedCarNumber FROM Staff_DriverData WHERE StaffID = 22"
            ),
            1
        );
    }

    #[test]
    fn a_free_driver_given_a_seat_gets_a_current_season_standings_row() {
        let c = career();
        drivers(&c, &[30]);
        c.execute_batch("UPDATE Staff_DriverData SET HasSuperLicense = 0 WHERE StaffID = 30")
            .unwrap();
        for (id, first, last) in [
            (30, "Max", "Junior"),
            (20, "Adult", "Pick"),
            (21, "Free", "First"),
        ] {
            person(&c, id, first, last, 29000, 0);
        }
        seat(&c, 30, 32, 1);
        seat(&c, 20, 32, 2);
        for (staff, team, pos) in [(10, 1, 1), (11, 1, 2), (12, 2, 1), (13, 2, 2)] {
            seat(&c, staff, team, pos);
        }
        c.execute_batch(
            "INSERT INTO Races_DriverStandings VALUES (2008, 10, 0, 1, 1), (2008, 11, 0, 2, 1), (2008, 12, 0, 3, 1), (2008, 13, 0, 4, 1), (2008, 20, 0, 5, 1)",
        )
        .unwrap();
        remember(&c).unwrap();
        keep(&c, 2008, 364, 16).unwrap();
        let rows = standings_of(&c, 2008);
        assert_eq!(rows.len(), 6, "{rows:?}");
        assert!(rows.contains(&(21, 6)), "{rows:?}");
        assert_eq!(seat_standings(&c, 2008).unwrap(), 0);
    }

    #[test]
    fn the_added_drivers_follow_last_seasons_order() {
        let c = career();
        for (staff, team, pos) in [(10, 1, 1), (11, 1, 2), (12, 2, 1), (13, 2, 2)] {
            seat(&c, staff, team, pos);
        }
        c.execute_batch(
            "INSERT INTO Races_DriverStandings VALUES (2008, 10, 0, 1, 1), (2007, 13, 40, 1, 1), (2007, 12, 30, 2, 1)",
        )
        .unwrap();
        assert_eq!(seat_standings(&c, 2008).unwrap(), 3);
        for (driver, position) in [(13, 2), (12, 3), (11, 4)] {
            assert!(standings_of(&c, 2008).contains(&(driver, position)), "{driver}");
        }
    }

    #[test]
    fn the_play_repair_gives_a_custom_team_save_its_rows_once() {
        let c = career();
        seat(&c, 10, 1, 1);
        seat(&c, 20, 32, 1);
        c.execute_batch(
            "CREATE TABLE Player_State (CurrentSeason INTEGER, Day INTEGER);
             INSERT INTO Player_State VALUES (2008, 39500);
             INSERT INTO Races_DriverStandings VALUES (2008, 10, 0, 1, 1);
             UPDATE Player SET CustomTeamEnabled = 0",
        )
        .unwrap();
        let repaired = |c: &Connection| {
            let mut done = Vec::new();
            super::super::shift::repair_save_done(c, &mut Vec::new(), &mut done).unwrap();
            done.contains(&super::super::shift::SEAT_STANDINGS)
        };
        assert!(!repaired(&c));
        assert_eq!(standings_of(&c, 2008).len(), 1);
        c.execute_batch("UPDATE Player SET CustomTeamEnabled = 1")
            .unwrap();
        assert!(repaired(&c));
        assert_eq!(standings_of(&c, 2008).len(), 2);
        assert!(!repaired(&c));
        assert_eq!(standings_of(&c, 2008).len(), 2);
    }

    #[test]
    fn a_race_driver_of_the_career_who_is_the_seasons_reserve_takes_the_seasons_reserve_contract() {
        let c = career();
        c.execute_batch("ATTACH DATABASE ':memory:' AS s").unwrap();
        c.execute_batch(&SCHEMA.replace("CREATE TABLE ", "CREATE TABLE s."))
            .unwrap();
        seat(&c, 10, 1, 1);
        c.execute_batch(
            "INSERT INTO s.Teams SELECT * FROM main.Teams;\
             INSERT INTO s.Staff_GameData SELECT * FROM main.Staff_GameData;\
             INSERT INTO s.Staff_Contracts (StaffID, ContractType, TeamID, PosInTeam) VALUES (11, 0, 1, 1), (10, 0, 1, 5);",
        )
        .unwrap();
        season_seats(&c, 2021).unwrap();
        assert_eq!(
            q(
                &c,
                "SELECT PosInTeam FROM main.Staff_Contracts WHERE StaffID = 10"
            ),
            5
        );
        assert_eq!(
            q(
                &c,
                "SELECT PosInTeam FROM main.Staff_Contracts WHERE StaffID = 11"
            ),
            1
        );
    }

    #[test]
    fn two_drivers_in_one_seat_are_reported_and_left() {
        let c = career();
        seat(&c, 10, 1, 1);
        assert_eq!(doubled_seats(&c), None);
        seat(&c, 11, 1, 1);
        let line = doubled_seats(&c).unwrap();
        assert!(line.contains("team 1 seat 1 (staff "), "{line}");
        assert_eq!(q(&c, "SELECT count(*) FROM Staff_Contracts"), 2);
    }

    #[test]
    fn a_season_without_standings_gets_no_rows() {
        let c = career();
        seat(&c, 10, 1, 1);
        assert_eq!(seat_standings(&c, 2008).unwrap(), 0);
    }

    #[test]
    fn a_pick_who_can_race_in_the_season_keeps_the_seat_and_changes_no_other_team() {
        let c = career();
        drivers(&c, &[32]);
        person(&c, 32, "Fernando", "Alonso", 29000, 0);
        person(&c, 20, "Adult", "Pick", 29000, 0);
        seat(&c, 32, 32, 1);
        seat(&c, 20, 32, 2);
        for (staff, team, pos) in [(10, 1, 1), (11, 1, 2), (12, 2, 1), (13, 2, 2)] {
            seat(&c, staff, team, pos);
        }
        remember(&c).unwrap();
        let notes = keep(&c, 2008, 364, 16).unwrap();
        assert!(!notes.iter().any(|n| n.contains("can't race")), "{notes:?}");
        assert_eq!(
            q(
                &c,
                "SELECT StaffID FROM Staff_Contracts WHERE TeamID = 32 AND PosInTeam = 1"
            ),
            32
        );
        assert_eq!(
            q(
                &c,
                "SELECT StaffID FROM Staff_Contracts WHERE TeamID = 32 AND PosInTeam = 2"
            ),
            20
        );
        assert_eq!(
            q(&c, "SELECT count(*) FROM Staff_Contracts WHERE TeamID IN (1, 2)"),
            4
        );
    }

    #[test]
    fn a_custom_team_with_no_conflict_changes_no_other_contract_and_moves_its_own_dates_into_the_season() {
        let c = career();
        seat(&c, 20, 32, 1);
        seat(&c, 21, 32, 2);
        seat(&c, 10, 1, 1);
        seat(&c, 11, 1, 2);
        seat(&c, 12, 2, 1);
        seat(&c, 13, 2, 2);
        c.execute_batch("UPDATE Staff_Contracts SET StartDay = 45658, EndSeason = 2027 WHERE TeamID = 32")
            .unwrap();
        let notes = {
            remember(&c).unwrap();
            keep(&c, 2021, 1096, 3)
        }
        .unwrap();
        assert!(
            !notes
                .iter()
                .any(|n| n.contains("staff member") || n.contains("race seat"))
        );
        assert_eq!(q(&c, "SELECT count(*) FROM Staff_Contracts WHERE TeamID = 1"), 2);
        assert_eq!(
            q(&c, "SELECT EndSeason FROM Staff_Contracts WHERE StaffID = 20"),
            2024
        );
        assert_eq!(
            q(&c, "SELECT StartDay FROM Staff_Contracts WHERE StaffID = 20"),
            45658 - 1096
        );
    }

    #[test]
    fn a_supplier_the_season_does_not_have_is_replaced_by_the_one_most_teams_use() {
        let c = career();
        for (staff, team, pos) in [(10, 1, 1), (11, 1, 2), (12, 2, 1), (13, 2, 2)] {
            seat(&c, staff, team, pos);
        }
        c.execute_batch(
            "CREATE TABLE Parts_Enum_EngineManufacturers (Value INTEGER PRIMARY KEY, Name TEXT);
             INSERT INTO Parts_Enum_EngineManufacturers VALUES (1, 'Ferrari'), (4, 'Mercedes');
             INSERT INTO Parts_TeamHistory VALUES (2024, 32, 5), (2021, 1, 4), (2021, 2, 4);",
        )
        .unwrap();
        remember(&c).unwrap();
        let notes = keep(&c, 2021, 1096, 3).unwrap();
        assert_eq!(
            q(
                &c,
                "SELECT EngineManufacturer FROM Parts_TeamHistory WHERE TeamID = 32"
            ),
            4
        );
        assert!(notes.iter().any(|n| n.contains("engine supplier 5")), "{notes:?}");
    }

    #[test]
    fn the_engine_history_and_objectives_of_the_team_move_to_the_season_year() {
        let c = career();
        for (staff, team, pos) in [(10, 1, 1), (11, 1, 2), (12, 2, 1), (13, 2, 2)] {
            seat(&c, staff, team, pos);
        }
        c.execute_batch(
            "INSERT INTO Parts_TeamHistory VALUES (2022, 32, 2), (2023, 32, 2), (2024, 32, 3), (2021, 1, 4);
             INSERT INTO Board_SeasonObjectives VALUES (32, 2024, 9, 0), (1, 2021, 2, 0);
             INSERT INTO Board_Objectives VALUES (32, 1, 2024, 2028, 0, NULL), (1, 1, 2021, 2025, 0, NULL);",
        )
        .unwrap();
        {
            remember(&c).unwrap();
            keep(&c, 2021, 1096, 3)
        }
        .unwrap();
        assert_eq!(
            q(&c, "SELECT count(*) FROM Parts_TeamHistory WHERE TeamID = 32"),
            1
        );
        assert_eq!(
            q(
                &c,
                "SELECT EngineManufacturer FROM Parts_TeamHistory WHERE TeamID = 32 AND SeasonID = 2021"
            ),
            3
        );
        assert_eq!(
            q(
                &c,
                "SELECT EngineManufacturer FROM Parts_TeamHistory WHERE TeamID = 1 AND SeasonID = 2021"
            ),
            4
        );
        assert_eq!(
            q(
                &c,
                "SELECT SeasonID FROM Board_SeasonObjectives WHERE TeamID = 32"
            ),
            2021
        );
        assert_eq!(
            q(
                &c,
                "SELECT TargetPos FROM Board_SeasonObjectives WHERE TeamID = 32"
            ),
            9
        );
        assert_eq!(
            q(
                &c,
                "SELECT count(*) FROM Board_SeasonObjectives WHERE TeamID = 1 AND SeasonID = 2021"
            ),
            1
        );
        assert_eq!(
            q(&c, "SELECT StartYear FROM Board_Objectives WHERE TeamID = 32"),
            2021
        );
        assert_eq!(
            q(&c, "SELECT TargetEndYear FROM Board_Objectives WHERE TeamID = 32"),
            2025
        );
        assert_eq!(
            q(&c, "SELECT StartYear FROM Board_Objectives WHERE TeamID = 1"),
            2021
        );
    }

    fn lineup(conn: &Connection) {
        conn.execute_batch(
            "ATTACH DATABASE ':memory:' AS s;
             CREATE TABLE s.Staff_GameData (StaffID INTEGER PRIMARY KEY, StaffType INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE s.Staff_Contracts (StaffID INTEGER NOT NULL, ContractType INTEGER NOT NULL DEFAULT 0, TeamID INTEGER NOT NULL, PosInTeam INTEGER NOT NULL,
               StartDay INTEGER NOT NULL DEFAULT 45340, EndSeason INTEGER NOT NULL DEFAULT 2026, Salary INTEGER NOT NULL DEFAULT 100,
               StartingBonus INTEGER NOT NULL DEFAULT 0, RaceBonus INTEGER NOT NULL DEFAULT 0, RaceBonusTargetPos INTEGER NOT NULL DEFAULT 1,
               BreakoutClause REAL NOT NULL DEFAULT 0.5, AffiliateDualRoleClause INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (StaffID, ContractType, TeamID));
             INSERT INTO Teams VALUES (8, 'Eight', 0), (9, 'Nine', 0);",
        )
        .unwrap();
    }

    #[test]
    fn the_seasons_line_up_wins_over_the_drivers_the_wizard_put_in_the_seats_it_emptied() {
        let c = career();
        lineup(&c);
        drivers(&c, &[87, 120]);
        c.execute_batch(
            "INSERT INTO s.Staff_GameData (StaffID) VALUES (264), (17), (2018), (2000);
             INSERT INTO s.Staff_Contracts (StaffID, TeamID, PosInTeam) VALUES (264, 8, 1), (2018, 9, 1), (17, 9, 2), (2000, 8, 2);",
        )
        .unwrap();
        drivers(&c, &[264, 17, 2018, 2000]);
        seat(&c, 120, 8, 1);
        seat(&c, 87, 9, 1);
        seat(&c, 2000, 8, 2);
        seat(&c, 17, 9, 2);
        let freed = season_seats(&c, 2021).unwrap();
        assert_eq!(freed, 2);
        for (staff, team, pos) in [(264, 8, 1), (2000, 8, 2), (2018, 9, 1), (17, 9, 2)] {
            assert_eq!(
                q(
                    &c,
                    &format!(
                        "SELECT count(*) FROM Staff_Contracts WHERE StaffID = {staff} AND TeamID = {team} AND PosInTeam = {pos}"
                    )
                ),
                1
            );
        }
        for wizard in [87, 120] {
            assert_eq!(
                q(
                    &c,
                    &format!("SELECT count(*) FROM Staff_Contracts WHERE StaffID = {wizard}")
                ),
                0
            );
        }
        assert_eq!(
            q(&c, "SELECT count(*) FROM Staff_Contracts WHERE TeamID IN (8, 9)"),
            4
        );
    }

    #[test]
    fn a_seat_the_season_does_not_fill_keeps_its_driver_and_a_matching_seat_is_left_alone() {
        let c = career();
        lineup(&c);
        c.execute_batch(
            "INSERT INTO s.Staff_GameData (StaffID) VALUES (10), (11);
             INSERT INTO s.Staff_Contracts (StaffID, TeamID, PosInTeam) VALUES (10, 1, 1), (11, 1, 2);",
        )
        .unwrap();
        seat(&c, 10, 1, 1);
        seat(&c, 11, 1, 2);
        seat(&c, 12, 2, 1);
        assert_eq!(season_seats(&c, 2021).unwrap(), 0);
        assert_eq!(q(&c, "SELECT count(*) FROM Staff_Contracts"), 3);
        assert_eq!(q(&c, "SELECT StaffID FROM Staff_Contracts WHERE TeamID = 2"), 12);
    }

    #[test]
    fn a_staff_member_the_season_adds_gets_a_team_32_patience_row_copied_from_team_1() {
        let c = career();
        c.execute_batch(
            "CREATE TABLE Staff_ContractPatience (StaffID INTEGER NOT NULL, TeamID INTEGER NOT NULL, Patience REAL NOT NULL, LastNegotiationDay INTEGER, PRIMARY KEY (StaffID, TeamID));
             INSERT INTO Staff_ContractPatience VALUES (10, 1, 0.5, 100), (10, 32, 0.9, 101), (11, 1, 0.25, 200), (11, 2, 0.75, 201), (11, 32, 0.1, 202);",
        )
        .unwrap();
        drivers(&c, &[500, 501]);
        c.execute_batch(
            "INSERT INTO Staff_ContractPatience VALUES (500, 1, 0.3, 50), (500, 2, 0.6, 51), (501, 3, 0.4, 60), (501, 2, 0.8, 61);",
        )
        .unwrap();
        remember(&c).unwrap();
        keep(&c, 2021, 364, 3).unwrap();
        let team32 = |staff: i64| -> (f64, i64) {
            c.query_row(
                &format!("SELECT Patience, LastNegotiationDay FROM Staff_ContractPatience WHERE StaffID = {staff} AND TeamID = 32"),
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(team32(500), (0.3, 50));
        assert_eq!(team32(501), (0.8, 61));
        assert_eq!(team32(10), (0.9, 101));
        assert_eq!(
            q(
                &c,
                "SELECT count(*) FROM Staff_GameData WHERE StaffID NOT IN (SELECT StaffID FROM Staff_ContractPatience WHERE TeamID = 32) AND StaffID IN (SELECT StaffID FROM Staff_ContractPatience)"
            ),
            0
        );
    }

    fn without_the_spare_drivers() -> Connection {
        let c = career();
        c.execute_batch(
            "DELETE FROM Staff_DriverData WHERE StaffID IN (20, 21, 22); DELETE FROM Staff_GameData WHERE StaffID IN (20, 21, 22);
             INSERT INTO Teams VALUES (11, 'Feeder', 0);",
        )
        .unwrap();
        for (staff, team, pos) in [(10, 1, 1), (11, 1, 2), (12, 2, 1), (13, 2, 2)] {
            seat(&c, staff, team, pos);
        }
        c
    }

    fn race_seat(c: &Connection, team: i64, pos: i64) -> i64 {
        q(
            c,
            &format!(
                "SELECT StaffID FROM Staff_Contracts WHERE TeamID = {team} AND PosInTeam = {pos} AND ContractType = 0"
            ),
        )
    }

    #[test]
    fn a_2009_start_with_no_adult_free_driver_calls_up_reserves_for_both_seats() {
        let c = without_the_spare_drivers();
        drivers(&c, &[30, 31, 33, 41, 42]);
        c.execute_batch("UPDATE Staff_DriverData SET HasSuperLicense = 0 WHERE StaffID = 42")
            .unwrap();
        for (id, first, last, dob, generated) in [
            (30, "Stock", "Junior", 33604, 0),
            (31, "Minna", "Bruun", 29000, 1),
            (33, "Sachiko", "Sano", 29000, 1),
            (41, "First", "Reserve", 29000, 0),
            (42, "Second", "Reserve", 29000, 0),
        ] {
            person(&c, id, first, last, dob, generated);
        }
        seat(&c, 31, 32, 1);
        seat(&c, 33, 32, 2);
        seat(&c, 41, 1, 3);
        seat(&c, 42, 2, 3);
        remember(&c).unwrap();
        keep(&c, 2009, 364, 15).unwrap();
        assert_eq!((race_seat(&c, 32, 1), race_seat(&c, 32, 2)), (41, 42));
        assert_eq!(
            q(
                &c,
                "SELECT count(*) FROM Staff_Contracts WHERE StaffID IN (30, 41, 42) AND (TeamID <> 32)"
            ),
            0
        );
        assert_eq!(
            q(
                &c,
                "SELECT HasSuperLicense FROM Staff_DriverData WHERE StaffID = 42"
            ),
            1
        );
    }

    #[test]
    fn the_seats_two_picks_left_on_other_teams_go_to_each_teams_own_reserve() {
        let c = without_the_spare_drivers();
        drivers(&c, &[41, 42]);
        seat(&c, 42, 1, 3);
        seat(&c, 41, 2, 3);
        seat(&c, 10, 32, 1);
        seat(&c, 12, 32, 2);
        remember(&c).unwrap();
        keep(&c, 2009, 364, 15).unwrap();
        assert_eq!((race_seat(&c, 1, 1), race_seat(&c, 2, 1)), (42, 41));
    }

    #[test]
    fn a_seat_goes_to_a_free_driver_then_a_reserve_then_an_unlicensed_adult_then_a_feeder_driver() {
        let c = without_the_spare_drivers();
        drivers(&c, &[40, 41, 42, 43, 44]);
        c.execute_batch("UPDATE Staff_DriverData SET HasSuperLicense = 0 WHERE StaffID IN (42, 43)")
            .unwrap();
        person(&c, 44, "Under", "Age", 33604, 0);
        seat(&c, 41, 1, 3);
        seat(&c, 43, 11, 1);
        for expected in [40, 41, 42, 43] {
            assert_eq!(replacement(&c, 2009, TEAM, &[]).unwrap(), Some(expected));
            call_up(&c, expected).unwrap();
            seat(&c, expected, TEAM, 1);
        }
        assert_eq!(replacement(&c, 2009, TEAM, &[]).unwrap(), None);
    }

    #[test]
    fn a_pick_nobody_can_replace_keeps_the_seat_and_the_start_goes_on() {
        let c = without_the_spare_drivers();
        drivers(&c, &[31, 45]);
        person(&c, 31, "Minna", "Bruun", 29000, 1);
        seat(&c, 31, 32, 1);
        seat(&c, 45, 32, 2);
        remember(&c).unwrap();
        let notes = keep(&c, 2009, 364, 15).unwrap();
        assert!(notes.iter().any(|n| n.contains("they keep it")), "{notes:?}");
        assert_eq!(race_seat(&c, 32, 1), 31);
    }

    fn standings_of(c: &Connection, season: i64) -> Vec<(i64, i64)> {
        c.prepare("SELECT DriverID, Position FROM Races_DriverStandings WHERE SeasonID = ?1 AND RaceFormula = 1 ORDER BY Position")
            .unwrap()
            .query_map([season], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    }

    fn standing_world() -> Connection {
        let c = career();
        lineup(&c);
        drivers(&c, &[87, 120]);
        c.execute_batch(
            "INSERT INTO s.Staff_GameData (StaffID) VALUES (264), (17), (2018), (2000);
             INSERT INTO s.Staff_Contracts (StaffID, TeamID, PosInTeam) VALUES (264, 8, 1), (2018, 9, 1), (17, 9, 2), (2000, 8, 2);",
        )
        .unwrap();
        drivers(&c, &[264, 17, 2018, 2000]);
        seat(&c, 120, 8, 1);
        seat(&c, 87, 9, 1);
        seat(&c, 2000, 8, 2);
        seat(&c, 17, 9, 2);
        c.execute_batch(
            "INSERT INTO Races_DriverStandings (SeasonID, DriverID, Points, Position) VALUES
               (2021, 264, 0, 1), (2021, 120, 0, 2), (2021, 2018, 0, 3), (2021, 87, 0, 4), (2021, 2000, 0, 5), (2021, 17, 0, 6),
               (2020, 264, 9, 1), (2020, 120, 4, 2), (2020, 87, 1, 3);
             INSERT INTO Races_DriverStandings (SeasonID, DriverID, Points, Position, RaceFormula) VALUES (2021, 120, 0, 0, 2);",
        )
        .unwrap();
        c
    }

    #[test]
    fn unseated_refill_drivers_lose_their_current_season_standings_and_positions_stay_contiguous() {
        let c = standing_world();
        season_seats(&c, 2021).unwrap();
        assert_eq!(
            standings_of(&c, 2021),
            vec![(264, 1), (2018, 2), (2000, 3), (17, 4)]
        );
        assert_eq!(
            q(
                &c,
                "SELECT count(*) FROM Races_DriverStandings WHERE DriverID IN (87, 120) AND SeasonID = 2021 AND RaceFormula = 1"
            ),
            0
        );
    }

    #[test]
    fn earlier_seasons_and_other_formulas_keep_their_standings() {
        let c = standing_world();
        season_seats(&c, 2021).unwrap();
        assert_eq!(standings_of(&c, 2020), vec![(264, 1), (120, 2), (87, 3)]);
        assert_eq!(
            q(
                &c,
                "SELECT count(*) FROM Races_DriverStandings WHERE SeasonID = 2021 AND RaceFormula = 2"
            ),
            1
        );
    }

    #[test]
    fn a_driver_who_still_holds_a_contract_keeps_his_standings_row() {
        let c = standing_world();
        c.execute_batch(
            "INSERT INTO Staff_Contracts (StaffID, ContractType, TeamID, PosInTeam) VALUES (120, 1, 1, 1)",
        )
        .unwrap();
        season_seats(&c, 2021).unwrap();
        assert_eq!(
            standings_of(&c, 2021),
            vec![(264, 1), (120, 2), (2018, 3), (2000, 4), (17, 5)]
        );
    }

    #[test]
    fn a_second_run_changes_nothing() {
        let c = standing_world();
        season_seats(&c, 2021).unwrap();
        let first = standings_of(&c, 2021);
        assert_eq!(season_seats(&c, 2021).unwrap(), 0);
        assert_eq!(standings_of(&c, 2021), first);
    }
}
