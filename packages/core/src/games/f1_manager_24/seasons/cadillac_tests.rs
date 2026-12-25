use std::time::{Duration, SystemTime};

use rusqlite::Connection;

use super::cadillac::{NAME, repair};
use super::shift::repair_save_facts;
use super::start::{repair_before_share, repair_before_share_while};
use crate::games::f1_manager_24::saves;
use crate::games::f1_manager_24::saves::tests::career_file;

/// Teams 1 to 3 and Cadillac. The player runs team 1, whose rows differ from the others in every table.
const CAREER: &str = "
CREATE TABLE Swofty_Career (Key TEXT PRIMARY KEY NOT NULL, Value TEXT);
INSERT INTO Swofty_Career VALUES ('career', 'swofty.f1m-seasons-2026/2026');
CREATE TABLE Player (TeamID INTEGER, CustomTeamEnabled INTEGER);
INSERT INTO Player VALUES (1, 0);
CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY, Formula INTEGER, TeamName TEXT, TeamNameLocKey TEXT, IsCustomTeam INTEGER);
INSERT INTO Teams VALUES (1, 1, 'A', 'a', 0), (2, 1, 'B', 'b', 0), (3, 1, 'C', 'c', 0),
  (32, 1, 'Cadillac Formula 1 Team', '[TeamName_SW26_Cadillac]', 0);
CREATE TABLE Staff_PitCrew_PerformanceStats (TeamID INTEGER, StatID INTEGER, Val REAL, MonthStartVal REAL,
  PRIMARY KEY (TeamID, StatID));
WITH stat(id) AS (VALUES (32), (34), (35), (36), (38), (39), (40), (41), (42))
INSERT INTO Staff_PitCrew_PerformanceStats
  SELECT 1, id, 99, 98 FROM stat UNION ALL SELECT 2, id, id + 10, id + 9 FROM stat
  UNION ALL SELECT 3, id, id + 20.5, id + 19 FROM stat;
CREATE TABLE Buildings_HQ (BuildingID INTEGER NOT NULL, BuildingType INTEGER NOT NULL, TeamID INTEGER NOT NULL,
  DegradationValue REAL NOT NULL, BuildingState INTEGER NOT NULL, WorkDone INTEGER, PRIMARY KEY (BuildingType, TeamID));
WITH RECURSIVE kind(n) AS (VALUES (1) UNION ALL SELECT n + 1 FROM kind WHERE n < 16)
INSERT INTO Buildings_HQ
  SELECT n * 10 + 5, n, 1, 0.5, 2, NULL FROM kind UNION ALL SELECT n * 10 + 2, n, 2, 0.5, 2, NULL FROM kind
  UNION ALL SELECT n * 10 + 1, n, 3, 0.5, 2, NULL FROM kind;
CREATE TABLE Staff_PitCrew_DevelopmentPlan (TeamID INTEGER, Day INTEGER, TrainingSession INTEGER, TrainingType INTEGER,
  TrainingFocus INTEGER, PRIMARY KEY (TeamID, Day, TrainingSession));
INSERT INTO Staff_PitCrew_DevelopmentPlan VALUES (1, 1, 0, NULL, NULL), (1, 46054, 0, 1, 6),
  (2, 46054, 0, 3, 0), (2, 46054, 1, 2, 4), (2, 46055, 0, 3, 0), (3, 46054, 0, 1, 1);
CREATE TABLE Staff_PitCrew_DevelopmentPlanGlobalData (TeamID INTEGER PRIMARY KEY, TrainingInProgress INTEGER,
  TrainingCost INTEGER, TrainingPreset INTEGER, TrainingFocus INTEGER, IsDirty INTEGER);
INSERT INTO Staff_PitCrew_DevelopmentPlanGlobalData VALUES (1, 1, 900, 4, 6, 1), (2, 1, 700, 3, 5, 1), (3, 1, 0, 1, 0, 0);
";
const TABLES: [&str; 4] = [
    "Staff_PitCrew_PerformanceStats",
    "Buildings_HQ",
    "Staff_PitCrew_DevelopmentPlan",
    "Staff_PitCrew_DevelopmentPlanGlobalData",
];
const ALL: usize = 9 + 16 + 3 + 1;

fn career(extra: &str) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(CAREER).unwrap();
    c.execute_batch(extra).unwrap();
    c
}

fn fill(c: &Connection) -> usize {
    repair(c, &mut Vec::new()).unwrap()
}

fn count(c: &Connection, q: &str) -> i64 {
    c.query_row(q, [], |r| r.get(0)).unwrap()
}

/// Every row of the four tables where `which` holds, and the career's markers.
fn rows(c: &Connection, which: &str) -> Vec<String> {
    let mut out = Vec::new();
    for t in TABLES {
        let mut q = c
            .prepare(&format!("SELECT * FROM {t} WHERE {which} ORDER BY 1, 2, 3"))
            .unwrap();
        let n = q.column_count();
        let mut found = q.query([]).unwrap();
        while let Some(r) = found.next().unwrap() {
            let cells: Vec<String> = (0..n).map(|i| format!("{:?}", r.get_ref(i).unwrap())).collect();
            out.push(format!("{t} {}", cells.join(" ")));
        }
    }
    out
}

fn marked(c: &Connection) -> bool {
    count(
        c,
        &format!("SELECT count(*) FROM Swofty_Career WHERE Key = '{NAME}'"),
    ) == 1
}

fn left_alone(extra: &str) {
    let c = career(extra);
    let before = rows(&c, "1");
    assert_eq!(fill(&c), 0, "{extra}");
    assert_eq!(rows(&c, "1"), before, "{extra}");
    assert!(!marked(&c), "{extra}");
}

#[test]
fn cadillac_gets_its_stats_buildings_and_plan_and_no_other_team_changes() {
    let c = career("");
    let others = rows(&c, "TeamID <> 32");
    let mut told = Vec::new();
    assert_eq!(repair(&c, &mut told).unwrap(), ALL);
    assert_eq!(rows(&c, "TeamID <> 32"), others);
    assert_eq!(
        told,
        ["cadillac_rows: gave Cadillac 9 pit crew stat(s), 16 building(s) and 4 training plan row(s)"]
    );
    for (what, n) in [
        ("Staff_PitCrew_PerformanceStats WHERE TeamID = 32", 9),
        (
            "Buildings_HQ WHERE TeamID = 32 AND DegradationValue = 1 AND BuildingState = 2",
            16,
        ),
        ("Staff_PitCrew_DevelopmentPlan WHERE TeamID = 32", 3),
        (
            "Staff_PitCrew_DevelopmentPlanGlobalData WHERE TeamID = 32 AND TrainingCost = 0 AND IsDirty = 0",
            1,
        ),
    ] {
        assert_eq!(count(&c, &format!("SELECT count(*) FROM {what}")), n, "{what}");
    }
}

#[test]
fn the_players_own_team_is_never_the_model() {
    let c = career("");
    fill(&c);
    let stat = |column: &str| -> f64 {
        c.query_row(
            &format!("SELECT {column} FROM Staff_PitCrew_PerformanceStats WHERE TeamID = 32 AND StatID = 36"),
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert!((stat("Val") - 51.3).abs() < 0.051, "{}", stat("Val"));
    assert_eq!(stat("MonthStartVal"), 50.0);
    assert_eq!(
        count(
            &c,
            "SELECT count(*) FROM Buildings_HQ WHERE TeamID = 32 AND BuildingID % 10 = 5"
        ),
        0
    );
    assert_eq!(
        count(
            &c,
            "SELECT TrainingFocus FROM Staff_PitCrew_DevelopmentPlanGlobalData WHERE TeamID = 32"
        ),
        5
    );
}

#[test]
fn a_building_most_teams_have_finished_is_picked_and_one_under_construction_is_not() {
    let c = career(
        "INSERT INTO Buildings_HQ VALUES (12, 1, 4, 1, 2, NULL), (23, 2, 4, 1, 1, 5), (23, 2, 5, 1, 1, 5);",
    );
    fill(&c);
    let kind = |n: i64| {
        count(
            &c,
            &format!("SELECT BuildingID FROM Buildings_HQ WHERE TeamID = 32 AND BuildingType = {n}"),
        )
    };
    assert_eq!((kind(1), kind(2), kind(3)), (12, 21, 31));
}

#[test]
fn rows_that_are_there_stay_and_only_the_missing_ones_are_added() {
    let c = career(
        "INSERT INTO Staff_PitCrew_PerformanceStats VALUES (32, 36, 12.5, 11);
         INSERT INTO Buildings_HQ VALUES (163, 16, 32, 0.25, 1, 40);
         INSERT INTO Staff_PitCrew_DevelopmentPlan VALUES (32, 46054, 1, 1, 1);
         INSERT INTO Staff_PitCrew_DevelopmentPlanGlobalData VALUES (32, 0, 55, 2, 2, 1);",
    );
    let kept = rows(&c, "TeamID = 32");
    let added = fill(&c);
    let now = rows(&c, "TeamID = 32");
    let gone: Vec<&String> = kept.iter().filter(|row| !now.contains(row)).collect();
    assert!(gone.is_empty(), "overwritten: {gone:?}");
    assert_eq!((added, now.len()), (ALL - 4, ALL));
}

#[test]
fn a_complete_career_is_not_written() {
    let c = career("");
    fill(&c);
    c.execute("DELETE FROM Swofty_Career WHERE Key = ?1", [NAME])
        .unwrap();
    let before = rows(&c, "1");
    assert_eq!(fill(&c), 0);
    assert_eq!(rows(&c, "1"), before);
    assert!(!marked(&c));
}

#[test]
fn a_career_is_repaired_once() {
    let c = career("");
    assert_eq!(fill(&c), ALL);
    assert!(marked(&c));
    c.execute("DELETE FROM Buildings_HQ WHERE TeamID = 32", [])
        .unwrap();
    assert_eq!(repair(&c, &mut Vec::new()).ok(), Some(0));
}

#[test]
fn careers_of_other_packs_are_left_alone() {
    left_alone("UPDATE Swofty_Career SET Value = 'swofty.f1m-seasons-2025/2025'");
    left_alone("UPDATE Swofty_Career SET Value = 'stock'");
    left_alone("DELETE FROM Swofty_Career");
}

#[test]
fn a_rooms_career_gets_the_same_rows_and_keeps_its_id() {
    let own = career("");
    fill(&own);
    let room =
        career("CREATE TABLE Swofty_Lineage (CareerID TEXT); INSERT INTO Swofty_Lineage VALUES ('room');");
    assert_eq!(fill(&room), ALL, "the room's career was skipped");
    assert_eq!(rows(&room, "1"), rows(&own, "1"));
    assert_eq!(
        count(
            &room,
            "SELECT count(*) FROM Swofty_Lineage WHERE CareerID = 'room'"
        ),
        1
    );
}

#[test]
fn a_player_who_runs_slot_32_is_left_alone() {
    left_alone("UPDATE Player SET TeamID = 32");
}

#[test]
fn a_created_team_is_left_alone() {
    left_alone("UPDATE Player SET CustomTeamEnabled = 1");
    left_alone("UPDATE Teams SET IsCustomTeam = 1 WHERE TeamID = 32");
    let c = career("");
    super::custom_team::mark(&c).unwrap();
    assert_eq!(fill(&c), 0, "marked as a created team's career");
}

#[test]
fn a_team_that_is_no_longer_the_packs_cadillac_is_left_alone() {
    left_alone("UPDATE Teams SET TeamName = 'Mine' WHERE TeamID = 32");
    left_alone("UPDATE Teams SET TeamNameLocKey = '[Mine]' WHERE TeamID = 32");
    left_alone("UPDATE Teams SET Formula = 2 WHERE TeamID = 32");
    left_alone("DELETE FROM Teams WHERE TeamID = 32");
}

#[test]
fn a_database_without_the_tables_is_left_alone() {
    let bare = Connection::open_in_memory().unwrap();
    assert_eq!(fill(&bare), 0);
    for t in TABLES {
        let c = career(&format!("DROP TABLE {t}"));
        assert_eq!(fill(&c), 0, "{t}");
        assert!(!marked(&c), "{t}");
    }
}

#[test]
fn play_runs_it_and_tells() {
    let c = career("");
    let (mut skipped, mut done, mut facts) = (Vec::new(), Vec::new(), Vec::new());
    repair_save_facts(&c, &mut skipped, &mut done, &mut facts).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(done.contains(&NAME), "{done:?}");
    assert!(facts.iter().any(|f| f.starts_with(NAME)), "{facts:?}");
}

#[test]
fn a_repair_that_fails_leaves_nothing_behind() {
    let c = career(
        "CREATE TRIGGER no_plan BEFORE INSERT ON Staff_PitCrew_DevelopmentPlanGlobalData
         BEGIN SELECT RAISE(ABORT, 'no plan'); END;",
    );
    let before = rows(&c, "1");
    let (mut skipped, mut done) = (Vec::new(), Vec::new());
    repair_save_facts(&c, &mut skipped, &mut done, &mut Vec::new()).unwrap();
    assert!(
        skipped
            .iter()
            .any(|s| s.starts_with(NAME) && s.contains("no plan")),
        "{skipped:?}"
    );
    assert!(!done.contains(&NAME));
    assert_eq!(rows(&c, "1"), before);
    assert!(!marked(&c));
}

#[test]
fn the_save_a_room_takes_is_repaired_first_with_its_backup_and_its_age() {
    let dir = std::env::temp_dir().join(format!("swofty-f1m-cadillac-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("career.db");
    Connection::open(&db).unwrap().execute_batch(CAREER).unwrap();
    let own = std::fs::read(&db).unwrap();
    let slot = dir.join("save1.sav");
    std::fs::write(&slot, career_file([&own, &own, &own])).unwrap();
    let age = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&slot)
        .unwrap()
        .set_modified(age)
        .unwrap();
    let held = std::fs::read(&slot).unwrap();
    assert!(repair_before_share_while(&dir, &slot, &|| true).is_err());
    assert_eq!(std::fs::read(&slot).unwrap(), held);

    assert!(repair_before_share(&dir, &slot).unwrap());
    assert_eq!(
        std::fs::read(dir.join("save1.sav.swofty-pre-figures")).unwrap(),
        held
    );
    assert_eq!(std::fs::metadata(&slot).unwrap().modified().unwrap(), age);
    let after = saves::read(&slot).unwrap();
    std::fs::write(&db, &after.db).unwrap();
    let c = Connection::open(&db).unwrap();
    assert_eq!(rows(&c, "TeamID = 32").len(), ALL);
    assert!(marked(&c));
    drop(c);
    assert!(!repair_before_share(&dir, &slot).unwrap());
    std::fs::remove_dir_all(&dir).ok();
}
