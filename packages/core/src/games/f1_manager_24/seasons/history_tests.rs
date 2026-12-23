use std::path::PathBuf;

use rusqlite::Connection;

use super::history::{repair, summary};
use super::shift::{previous_season, standings};

const STANDINGS: &str = "\
CREATE TABLE {db}.Races_DriverStandings (SeasonID INTEGER NOT NULL, DriverID INTEGER NOT NULL, Points INTEGER NOT NULL, Position INTEGER NOT NULL, \
LastPointsChange INTEGER NOT NULL, LastPositionChange INTEGER NOT NULL, RaceFormula INTEGER NOT NULL, PRIMARY KEY (SeasonID, DriverID, RaceFormula));\
CREATE TABLE {db}.Races_TeamStandings (SeasonID INTEGER NOT NULL, TeamID INTEGER NOT NULL, Points INTEGER NOT NULL, Position INTEGER NOT NULL, \
LastPointsChange INTEGER NOT NULL, LastPositionChange INTEGER NOT NULL, RaceFormula INTEGER NOT NULL, PRIMARY KEY (SeasonID, TeamID, RaceFormula));";

const GRID: &str = "\
CREATE TABLE Seasons (SeasonID INTEGER PRIMARY KEY NOT NULL);\
CREATE TABLE Parts_TeamHistory (SeasonID INTEGER, TeamID INTEGER, EngineManufacturer INTEGER);\
CREATE TABLE Board_TeamRating (TeamID INTEGER, SeasonID INTEGER, PtsFromConstructorResults INTEGER, PtsFromDriverResults INTEGER, \
PtsFromSeasonsEntered INTEGER, PtsFromChampionshipsWon INTEGER, PtsFromNewTeamHype INTEGER);\
CREATE TABLE Board_Confidence (Season INTEGER, Confidence INTEGER);\
CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY);\
CREATE TABLE Staff_DriverData (StaffID INTEGER PRIMARY KEY);\
CREATE TABLE Staff_GameData (StaffID INTEGER PRIMARY KEY, StaffType INTEGER);\
CREATE TABLE Staff_Contracts (StaffID INTEGER, TeamID INTEGER, PosInTeam INTEGER, ContractType INTEGER);\
INSERT INTO Teams VALUES (1), (2);\
INSERT INTO Staff_DriverData VALUES (10), (20), (30);\
INSERT INTO Staff_GameData VALUES (10, 0), (20, 0), (30, 0);\
INSERT INTO Staff_Contracts VALUES (10, 1, 1, 0), (20, 2, 1, 0), (30, 2, 2, 0);";

fn tables(db: &str) -> String {
    STANDINGS.replace("{db}", db)
}

fn champion(db: &str, season: i64) -> String {
    format!(
        "INSERT INTO {db}.Races_DriverStandings VALUES ({season}, 20, 400, 1, 0, 0, 1), ({season}, 10, 300, 2, 0, 0, 1);\
         INSERT INTO {db}.Races_TeamStandings VALUES ({season}, 2, 600, 1, 0, 0, 1), ({season}, 1, 500, 2, 0, 0, 1);"
    )
}

fn career(history: &str) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("ATTACH DATABASE ':memory:' AS s").unwrap();
    c.execute_batch(&tables("main")).unwrap();
    c.execute_batch(&tables("s")).unwrap();
    c.execute_batch(GRID).unwrap();
    c.execute_batch(
        "INSERT INTO main.Races_DriverStandings VALUES (2024, 10, 0, 1, 0, 0, 1), (2024, 20, 0, 2, 0, 0, 1);\
         INSERT INTO main.Races_TeamStandings VALUES (2024, 1, 0, 1, 0, 0, 1), (2024, 2, 0, 2, 0, 0, 1);",
    )
    .unwrap();
    c.execute_batch(history).unwrap();
    c
}

fn start(c: &Connection, year: i64) {
    standings(c, 2024, year, false).unwrap();
    previous_season(c, year).unwrap();
}

fn first(c: &Connection, table: &str, id: &str, season: i64) -> Vec<(i64, i64)> {
    c.prepare(&format!(
        "SELECT {id}, Points FROM {table} WHERE SeasonID = {season} AND RaceFormula = 1 AND Position = 1"
    ))
    .unwrap()
    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

type Leaders = Vec<(i64, i64)>;

fn champions(c: &Connection, season: i64) -> (Leaders, Leaders) {
    (
        first(c, "Races_DriverStandings", "DriverID", season),
        first(c, "Races_TeamStandings", "TeamID", season),
    )
}

#[test]
fn a_2025_start_takes_the_2024_champions_from_the_season() {
    let c = career(&champion("s", 2024));
    start(&c, 2025);
    assert_eq!(champions(&c, 2024), (vec![(20, 400)], vec![(2, 600)]));
    assert_eq!(champions(&c, 2025), (vec![(20, 0)], vec![(2, 0)]));
}

#[test]
fn a_2026_start_keeps_the_2025_champions() {
    let history = champion("main", 2025) + &champion("s", 2025);
    let c = career(&history);
    start(&c, 2026);
    assert_eq!(champions(&c, 2025), (vec![(20, 400)], vec![(2, 600)]));
}

#[test]
fn a_start_with_no_year_before_it_still_gets_rows_with_no_points() {
    for year in [2020, 2025] {
        let c = career("");
        start(&c, year);
        assert_eq!(champions(&c, year - 1), (vec![(10, 0)], vec![(1, 0)]));
    }
}

#[test]
fn a_2021_start_keeps_the_rows_the_season_already_wrote() {
    let c = career(&champion("main", 2020));
    start(&c, 2021);
    assert_eq!(champions(&c, 2020), (vec![(20, 400)], vec![(2, 600)]));
}

struct Pack(PathBuf);

impl Pack {
    fn new(tag: &str, season: i64) -> Self {
        let path = std::env::temp_dir().join(format!("swofty-history-{tag}-{}", std::process::id()));
        std::fs::remove_file(&path).ok();
        let c = Connection::open(&path).unwrap();
        c.execute_batch(&tables("main")).unwrap();
        c.execute_batch(&champion("main", season)).unwrap();
        Pack(path)
    }
}

impl Drop for Pack {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

fn running_career(year: i64) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(&tables("main")).unwrap();
    c.execute_batch(GRID).unwrap();
    let before = year - 1;
    c.execute_batch(&format!(
        "CREATE TABLE Swofty_Career (Key TEXT PRIMARY KEY, Value TEXT);\
         INSERT INTO Swofty_Career VALUES ('career', 'swofty.f1m-seasons-{year}/{year}'), ('year', '{year}');\
         INSERT INTO Races_DriverStandings VALUES ({before}, 10, 0, 1, 0, 0, 1), ({before}, 20, 0, 2, 0, 0, 1);\
         INSERT INTO Races_TeamStandings VALUES ({before}, 1, 0, 1, 0, 0, 1), ({before}, 2, 0, 2, 0, 0, 1);"
    ))
    .unwrap();
    c
}

#[test]
fn a_running_career_gets_its_real_champions_once() {
    for year in [2020, 2025, 2026] {
        let pack = Pack::new(&format!("once-{year}"), year - 1);
        let c = running_career(year);
        let packs = |y: i64| (y == year).then(|| pack.0.clone());
        assert_eq!(repair(&c, &packs).unwrap(), 4);
        assert_eq!(champions(&c, year - 1), (vec![(20, 400)], vec![(2, 600)]));
        assert_eq!(repair(&c, &packs).unwrap(), 0);
        assert_eq!(
            summary(&c).unwrap().unwrap(),
            format!(
                "previous_standings: {} from the season pack, champion driver 20, champion team 2",
                year - 1
            )
        );
    }
}

#[test]
fn rooms_other_careers_and_seasons_with_points_are_left_alone() {
    let pack = Pack::new("left", 2024);
    let packs = |_: i64| Some(pack.0.clone());
    for change in [
        "CREATE TABLE Swofty_Lineage (Id INTEGER)",
        "UPDATE Swofty_Career SET Value = 'someone.else/2025' WHERE Key = 'career'",
        "DROP TABLE Swofty_Career",
        "UPDATE Races_DriverStandings SET Points = 1; UPDATE Races_TeamStandings SET Points = 1",
    ] {
        let c = running_career(2025);
        c.execute_batch(change).unwrap();
        assert_eq!(repair(&c, &packs).unwrap(), 0, "{change}");
    }
}

#[test]
fn a_champion_the_season_start_moved_keeps_his_points() {
    let pack = Pack::new("moved", 2024);
    let c = running_career(2025);
    c.execute_batch(
        "INSERT INTO Staff_DriverData VALUES (30000);\
         INSERT INTO Swofty_Career VALUES ('moved_staff', '20->30000');",
    )
    .unwrap();
    let packs = |_: i64| Some(pack.0.clone());
    assert_eq!(repair(&c, &packs).unwrap(), 4);
    assert_eq!(champions(&c, 2024), (vec![(30000, 400)], vec![(2, 600)]));
}
