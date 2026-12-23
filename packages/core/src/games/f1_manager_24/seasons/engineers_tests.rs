use rusqlite::Connection;

use super::engineers::{repair, repair_told};
use super::shift::race_engineers;

const PLAYER: &str = "UPDATE Player SET TeamID = 32, CustomTeamEnabled = 1;";

/// Team 32 holds drivers 8 and 13 with engineers 47 and 63, teams 2 and 4 hold the drivers who took over from them,
/// and the season's pairs still give 8 and 13 to the engineers of those two teams.
const BROKEN: &str = "
CREATE TABLE Player (TeamID INTEGER, CustomTeamEnabled INTEGER);
INSERT INTO Player VALUES (1, 0);
CREATE TABLE Swofty_Career (Key TEXT PRIMARY KEY NOT NULL, Value TEXT);
INSERT INTO Swofty_Career VALUES ('career', 'swofty.f1m-seasons-2018/2018');
CREATE TABLE Staff_GameData (StaffID INTEGER PRIMARY KEY, StaffType INTEGER);
CREATE TABLE Staff_Contracts (StaffID INTEGER, TeamID INTEGER, PosInTeam INTEGER, ContractType INTEGER);
CREATE TABLE Staff_RaceEngineerDriverAssignments (
  DriverID INTEGER, RaceEngineerID INTEGER, DaysTogether INTEGER, RelationshipLevel INTEGER,
  IsCurrentAssignment INTEGER, PRIMARY KEY (DriverID, RaceEngineerID));
INSERT INTO Staff_GameData VALUES (8,0),(13,0),(80,0),(99,0),(47,2),(63,2),(48,2),(51,2);
INSERT INTO Staff_Contracts VALUES (8,32,1,0),(13,32,2,0),(47,32,1,0),(63,32,2,0),
  (80,2,2,0),(48,2,2,0),(99,4,2,0),(51,4,2,0);
INSERT INTO Staff_RaceEngineerDriverAssignments VALUES
  (8,47,0,0,0),(13,63,0,0,0),(13,48,33,0,1),(8,51,33,0,1);
";

fn career(extra: &str) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(BROKEN).unwrap();
    c.execute_batch(extra).unwrap();
    c
}

fn current(c: &Connection) -> Vec<(i64, i64)> {
    c.prepare(
        "SELECT DriverID, RaceEngineerID FROM Staff_RaceEngineerDriverAssignments \
         WHERE IsCurrentAssignment = 1 ORDER BY DriverID, RaceEngineerID",
    )
    .unwrap()
    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

const PAIRED: [(i64, i64); 4] = [(8, 47), (13, 63), (80, 48), (99, 51)];

#[test]
fn a_new_created_team_career_pairs_its_own_seats_and_the_refilled_ones() {
    let c = career(PLAYER);
    assert_eq!(
        race_engineers(&c).unwrap().as_deref(),
        Some("race_engineers: paired 1 in team 2, 1 in team 4, 2 in team 32")
    );
    assert_eq!(current(&c), PAIRED);
    assert_eq!(race_engineers(&c).unwrap(), None);
}

#[test]
fn a_new_career_without_a_created_team_leaves_team_32_alone() {
    let c = career("");
    race_engineers(&c).unwrap();
    assert_eq!(current(&c), [(80, 48), (99, 51)]);
}

#[test]
fn a_running_created_team_career_is_repaired_once() {
    let c = career(PLAYER);
    let mut told = Vec::new();
    assert_eq!(repair_told(&c, &mut told).unwrap(), 4);
    assert_eq!(
        told,
        ["race_engineers: paired 1 in team 2, 1 in team 4, 2 in team 32"]
    );
    assert_eq!(current(&c), PAIRED);
    c.execute_batch("UPDATE Staff_RaceEngineerDriverAssignments SET IsCurrentAssignment = 0")
        .unwrap();
    assert_eq!(repair(&c).unwrap(), 0);
    assert!(current(&c).is_empty());
}

#[test]
fn a_pair_made_since_stays() {
    let c = career(&format!(
        "{PLAYER} INSERT INTO Staff_RaceEngineerDriverAssignments VALUES (8,63,12,5,1);"
    ));
    assert_eq!(repair(&c).unwrap(), 3);
    assert_eq!(current(&c), [(8, 63), (13, 47), (80, 48), (99, 51)]);
}

#[test]
fn other_careers_and_shared_ones_are_left_alone() {
    for extra in [
        String::new(),
        format!("{PLAYER} UPDATE Swofty_Career SET Value = 'someone.else/2018';"),
        format!("{PLAYER} CREATE TABLE Swofty_Lineage (CareerID TEXT);"),
    ] {
        let c = career(&extra);
        let before = current(&c);
        assert_eq!(repair(&c).unwrap(), 0, "{extra}");
        assert_eq!(current(&c), before);
    }
}
