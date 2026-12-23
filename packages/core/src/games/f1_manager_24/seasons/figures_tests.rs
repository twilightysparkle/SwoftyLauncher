use std::cell::Cell;

use rusqlite::Connection;

use super::figures::{fit, relation, repair};
use super::shift::chassis;
use super::start::{repair_before_share, repair_before_share_while};
use crate::games::f1_manager_24::saves;
use crate::games::f1_manager_24::saves::tests::career_file;

const CAREER: &str = "
CREATE TABLE Parts_Designs (DesignID INTEGER PRIMARY KEY, PartType INTEGER NOT NULL);
CREATE TABLE Parts_Designs_StatValues (DesignID INTEGER NOT NULL, PartStat INTEGER NOT NULL, Value REAL NOT NULL,
  UnitValue REAL NOT NULL, PRIMARY KEY (DesignID, PartStat));
CREATE TABLE Swofty_Career (Key TEXT PRIMARY KEY NOT NULL, Value TEXT);
INSERT INTO Swofty_Career VALUES ('career', 'swofty.f1m-seasons-2008/2008');
INSERT INTO Parts_Designs VALUES (1, 0), (2, 4), (3, 4), (4, 1);
INSERT INTO Parts_Designs_StatValues VALUES (1, 10, 1000, 90), (2, 7, 616, 5.51), (2, 2, 500, 50), (2, 15, 500, 1),
  (3, 9, 561, 7.56), (4, 15, 1000, 127);
";

fn career(extra: &str) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(CAREER).unwrap();
    c.execute_batch(extra).unwrap();
    c
}

fn figures(c: &Connection) -> Vec<f64> {
    c.prepare("SELECT UnitValue FROM Parts_Designs_StatValues ORDER BY DesignID, PartStat")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn the_lines_give_the_stock_games_figures() {
    for (part, stat, score, figure) in [
        (0, 10, 750.0, 95.0),
        (0, 10, 500.0, 90.0),
        (0, 6, 500.0, 75.0),
        (0, 11, 250.0, 80.0),
        (0, 12, 850.0, 82.75),
        (0, 14, 400.0, 68.0),
        (4, 7, 640.8, 4.28),
        (4, 8, 653.1, 6.31),
        (4, 9, 591.2, 7.59),
        (8, 2, 657.6, 65.76),
        (3, 15, 500.0, 5150.0),
        (1, 15, 1000.0, 70.0),
    ] {
        let (base, slope) = relation(part, stat).unwrap();
        assert!((base + slope * score - figure).abs() < 0.01, "{part} {stat}");
    }
}

#[test]
fn only_figures_off_the_stock_line_are_rewritten() {
    let c = career("");
    assert_eq!(fit(&c).unwrap(), 3);
    assert_eq!(figures(&c), [100.0, 50.0, 4.23, 1.0, 7.56, 70.0]);
    assert_eq!(fit(&c).unwrap(), 0);
}

#[test]
fn a_career_is_repaired_once_and_only_when_it_is_ours_and_not_shared() {
    let c = career("");
    assert_eq!(repair(&c).unwrap(), 3);
    c.execute_batch("UPDATE Parts_Designs_StatValues SET UnitValue = 90 WHERE PartStat = 10")
        .unwrap();
    assert_eq!(repair(&c).unwrap(), 0);
    for untouched in [
        "UPDATE Swofty_Career SET Value = 'someone.else/2008' WHERE Key = 'career'",
        "DELETE FROM Swofty_Career",
        "CREATE TABLE Swofty_Lineage (CareerID TEXT)",
    ] {
        let c = career(untouched);
        let before = figures(&c);
        assert_eq!(repair(&c).unwrap(), 0, "{untouched}");
        assert_eq!(figures(&c), before);
    }
}

#[test]
fn the_save_is_left_as_it_was_while_the_game_runs_or_when_it_starts_mid_repair() {
    let dir = std::env::temp_dir().join(format!("swofty-f1m-figures-running-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("career.db");
    Connection::open(&db).unwrap().execute_batch(CAREER).unwrap();
    let own = std::fs::read(&db).unwrap();
    let slot = dir.join("save1.sav");
    std::fs::write(&slot, career_file([&own, &own, &own])).unwrap();
    let held = std::fs::read(&slot).unwrap();
    let backup = dir.join("save1.sav.swofty-pre-figures");
    for quiet_checks in [0, 1] {
        let checks = Cell::new(0);
        let running = || {
            checks.set(checks.get() + 1);
            checks.get() > quiet_checks
        };
        assert!(repair_before_share_while(&dir, &slot, &running).is_err());
        assert_eq!(std::fs::read(&slot).unwrap(), held);
        assert!(!backup.exists());
    }
    assert!(repair_before_share_while(&dir, &slot, &|| false).unwrap());
    assert!(!repair_before_share_while(&dir, &slot, &|| true).unwrap());
    assert!(backup.is_file());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_save_a_room_takes_is_repaired_before_and_left_alone_once_shared() {
    let dir = std::env::temp_dir().join(format!("swofty-f1m-figures-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = |extra: &str| {
        let path = dir.join("career.db");
        std::fs::remove_file(&path).ok();
        let c = Connection::open(&path).unwrap();
        c.execute_batch(CAREER).unwrap();
        c.execute_batch(extra).unwrap();
        drop(c);
        std::fs::read(path).unwrap()
    };
    let slot = dir.join("save1.sav");
    let own = bytes("");
    std::fs::write(&slot, career_file([&own, &own, &own])).unwrap();
    assert!(repair_before_share(&dir, &slot).unwrap());
    assert!(dir.join("save1.sav.swofty-pre-figures").is_file());
    assert_ne!(saves::read(&slot).unwrap().db, own);
    let shared = bytes("CREATE TABLE Swofty_Lineage (CareerID TEXT)");
    std::fs::write(&slot, career_file([&shared, &shared, &shared])).unwrap();
    assert!(!repair_before_share(&dir, &slot).unwrap());
    assert_eq!(saves::read(&slot).unwrap().db, shared);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_new_careers_chassis_designs_take_the_packs_targets() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "ATTACH ':memory:' AS s; ATTACH ':memory:' AS v;
         CREATE TABLE main.Parts_Designs (DesignID INTEGER PRIMARY KEY, TeamID INTEGER, PartType INTEGER);
         CREATE TABLE main.Parts_Designs_StatValues (DesignID INTEGER, PartStat INTEGER, Value REAL, UnitValue REAL,
           ExpertiseEffect REAL);
         CREATE TABLE v.Parts_Designs (DesignID INTEGER PRIMARY KEY);
         CREATE TABLE s.Parts_TeamExpertise (TeamID INTEGER, PartType INTEGER, PartStat INTEGER, Expertise REAL);
         CREATE TABLE v.Parts_TeamExpertise (TeamID INTEGER, PartType INTEGER, PartStat INTEGER, Expertise REAL);
         INSERT INTO v.Parts_Designs VALUES (10);
         INSERT INTO main.Parts_Designs VALUES (10, 1, 4), (11, 1, 4), (12, 2, 4), (13, 1, 0),
           (14, 1, 1), (15, 1, 2);
         INSERT INTO main.Parts_Designs_StatValues VALUES (10, 7, 400, 3.8, 0.4), (11, 4, 500, 50, 0.5),
           (11, 7, 400, 3.8, 0.4), (12, 7, 400, 3.8, 0.4), (13, 10, 500, 90, 0.5),
           (14, 15, 900, 68, 0.9), (15, 15, 800, 66, 0.8);
         INSERT INTO v.Parts_TeamExpertise VALUES (1, 4, 4, 550), (1, 4, 7, 450), (2, 4, 7, 450),
           (1, 0, 10, 500), (1, 1, 15, 900), (1, 2, 15, 800);
         INSERT INTO s.Parts_TeamExpertise VALUES (1, 4, 4, 550), (1, 4, 7, 600), (2, 4, 7, 450),
           (1, 0, 10, 550), (1, 1, 15, 0), (1, 2, 15, 0);",
    )
    .unwrap();
    chassis(&c).unwrap();
    let got: Vec<(f64, f64, f64)> = c
        .prepare("SELECT Value, UnitValue, ExpertiseEffect FROM main.Parts_Designs_StatValues ORDER BY DesignID, PartStat")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let want = [
        (400.0, 3.8, 0.4),
        (550.0, 55.0, 0.55),
        (600.0, 4.2, 0.6),
        (400.0, 3.8, 0.4),
        (500.0, 90.0, 0.5),
        (900.0, 68.0, 0.9),
        (800.0, 66.0, 0.8),
    ];
    for (g, w) in got.iter().zip(want) {
        assert!(
            (g.0 - w.0).abs() < 1e-9 && (g.1 - w.1).abs() < 1e-9 && (g.2 - w.2).abs() < 1e-9,
            "{got:?}"
        );
    }
    assert_eq!(got.len(), want.len());
}
