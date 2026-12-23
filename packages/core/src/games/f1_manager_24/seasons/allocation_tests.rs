use rusqlite::Connection;

use super::allocation::{repair, trim};

/// Team 1 and the created team hold the stock game's engines, ERS and gearboxes for one car, each with its first
/// one fitted, in a season that allows 3 engines.
const CAREER: &str = "
CREATE TABLE Swofty_Career (Key TEXT PRIMARY KEY NOT NULL, Value TEXT);
INSERT INTO Swofty_Career VALUES ('career', 'swofty.f1m-seasons-2018/2018');
CREATE TABLE Regulations_Enum_Changes (Name TEXT, CurrentValue INTEGER);
INSERT INTO Regulations_Enum_Changes VALUES ('EngineLimit', 3), ('ErsLimit', 2), ('GearboxLimit', 4);
CREATE TABLE Parts_Designs (DesignID INTEGER PRIMARY KEY, PartType INTEGER, TeamID INTEGER);
INSERT INTO Parts_Designs VALUES (1, 0, 1), (2, 1, 1), (3, 2, 1), (100, 0, 32);
CREATE TABLE Parts_Items (ItemID INTEGER PRIMARY KEY, DesignID INTEGER, ManufactureNumber INTEGER,
  AssociatedCar INTEGER, LastEquippedCar INTEGER);
INSERT INTO Parts_Items VALUES (1,1,1,1,1),(2,1,2,1,NULL),(3,1,3,1,NULL),(4,1,4,1,NULL),
  (5,2,1,1,1),(6,2,2,1,NULL),(7,3,1,1,1),(8,3,2,1,NULL),(9,3,3,1,NULL),(10,3,4,1,NULL),
  (11,100,1,1,1),(12,100,2,1,NULL),(13,100,3,1,NULL),(14,100,4,1,NULL);
CREATE TABLE Parts_CarLoadout (TeamID INTEGER, LoadoutID INTEGER, PartType INTEGER, ItemID INTEGER);
INSERT INTO Parts_CarLoadout VALUES (1,1,0,1),(1,1,1,5),(1,1,2,7),(32,1,0,11);
";

fn career(extra: &str) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(CAREER).unwrap();
    c.execute_batch(extra).unwrap();
    c
}

fn items(c: &Connection) -> Vec<i64> {
    c.prepare("SELECT ItemID FROM Parts_Items ORDER BY ItemID")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

const TRIMMED: [i64; 12] = [1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13];

#[test]
fn a_season_with_three_engines_loses_the_last_spare_of_every_car() {
    let c = career("");
    assert_eq!(trim(&c).unwrap(), 2);
    assert_eq!(items(&c), TRIMMED);
    assert_eq!(trim(&c).unwrap(), 0);
}

#[test]
fn a_season_that_allows_the_stock_number_or_more_keeps_every_part() {
    for limit in [4, 6] {
        let c = career(&format!(
            "UPDATE Regulations_Enum_Changes SET CurrentValue = {limit} WHERE Name = 'EngineLimit'"
        ));
        assert_eq!(trim(&c).unwrap(), 0);
    }
}

#[test]
fn a_fitted_or_used_engine_stays_and_a_changed_pool_is_left_alone() {
    let c = career(
        "UPDATE Parts_Items SET LastEquippedCar = 1 WHERE ItemID = 4;\
         INSERT INTO Parts_Items VALUES (15,100,9,1,NULL)",
    );
    assert_eq!(trim(&c).unwrap(), 1);
    assert_eq!(items(&c), [1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
}

#[test]
fn a_running_career_is_repaired_once_and_only_when_it_is_ours_and_not_shared() {
    let c = career("");
    assert_eq!(repair(&c).unwrap(), 2);
    c.execute_batch("INSERT INTO Parts_Items VALUES (4,1,4,1,NULL)")
        .unwrap();
    assert_eq!(repair(&c).unwrap(), 0);
    for extra in [
        "UPDATE Swofty_Career SET Value = 'someone.else/2018'",
        "CREATE TABLE Swofty_Lineage (CareerID TEXT)",
    ] {
        assert_eq!(repair(&career(extra)).unwrap(), 0, "{extra}");
    }
}
