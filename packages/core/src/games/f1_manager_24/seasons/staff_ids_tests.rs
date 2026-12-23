use rusqlite::Connection;

use super::shift::{delta_table, one};
use super::staff_ids::{in_career, make_room, moved, remember, repair_roles};
use crate::games::f1_manager_24::build::careers::TABLE as MARKER;

const DRIVER: i64 = 0;
const CHIEF: i64 = 1;
const AERO: i64 = 3;
const DIRECTOR: i64 = 4;
const TABLES: [&str; 3] = ["Staff_BasicData", "Staff_GameData", "Staff_PerformanceStats"];

fn stats_of(role: i64) -> Vec<i64> {
    match role {
        DRIVER => (2..=10).collect(),
        CHIEF => vec![0, 1, 14, 15, 16, 17],
        AERO => vec![19, 20, 26, 27, 28, 29, 30, 31],
        _ => vec![11, 22, 23, 24],
    }
}

fn tables(c: &Connection, schema: &str) {
    c.execute_batch(&format!(
        "CREATE TABLE {schema}.Staff_BasicData (StaffID INTEGER PRIMARY KEY, FirstName TEXT, LastName TEXT,
           CountryID INTEGER, DOB_ISO TEXT, IsGeneratedStaff INTEGER);
         CREATE TABLE {schema}.Staff_GameData (StaffID INTEGER PRIMARY KEY, StaffType INTEGER);
         CREATE TABLE {schema}.Staff_PerformanceStats (StaffID INTEGER, StatID INTEGER, Val INTEGER,
           PRIMARY KEY (StaffID, StatID));"
    ))
    .unwrap();
}

fn person(c: &Connection, schema: &str, id: i64, name: &str, born: &str, role: i64) {
    c.execute(
        &format!("INSERT INTO {schema}.Staff_BasicData VALUES (?1, 'A', ?2, 1, ?3, ?4)"),
        rusqlite::params![id, name, born, i64::from(born == "1970-01-01")],
    )
    .unwrap();
    c.execute(
        &format!("INSERT INTO {schema}.Staff_GameData VALUES (?1, ?2)"),
        [id, role],
    )
    .unwrap();
    for stat in stats_of(role) {
        c.execute(
            &format!("INSERT INTO {schema}.Staff_PerformanceStats VALUES (?1, ?2, 50)"),
            [id, stat],
        )
        .unwrap();
    }
}

fn made_role(id: i64) -> i64 {
    match id {
        10161..=10163 => AERO,
        10164..=10166 => CHIEF,
        _ => DIRECTOR,
    }
}

/// A career, the season's database and the Volta: the Volta's people reach `top`, the career has made eleven more.
fn start(top: i64, juniors: &[i64]) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("ATTACH ':memory:' AS s; ATTACH ':memory:' AS v")
        .unwrap();
    for schema in ["main", "s", "v"] {
        tables(&c, schema);
        person(&c, schema, top, "Stock", "1990-01-01", DRIVER);
    }
    for n in 0..11 {
        let role = made_role(10161 + n);
        person(&c, "main", top + 1 + n, &format!("Made{n}"), "1970-01-01", role);
    }
    for id in juniors {
        person(&c, "s", *id, &format!("Junior{id}"), "1996-01-01", DRIVER);
    }
    c
}

fn apply(c: &Connection) {
    for table in TABLES {
        delta_table(c, table).unwrap();
    }
}

fn mixed(c: &Connection) -> i64 {
    one(
        c,
        "SELECT count(*) FROM (SELECT g.StaffID FROM Staff_GameData g JOIN Staff_PerformanceStats s USING (StaffID)
         GROUP BY g.StaffID HAVING count(*) <> CASE g.StaffType WHEN 0 THEN 9 WHEN 1 THEN 6 WHEN 3 THEN 8 ELSE 4 END)",
    )
    .unwrap()
}

#[test]
fn a_seasons_junior_never_lands_on_someone_the_career_made() {
    let seasons: [&[i64]; 4] = [
        &[
            10161, 10162, 10163, 10164, 10165, 10166, 10167, 10168, 10169, 10170, 10171,
        ],
        &[10161, 10162, 10163, 10165, 10167, 10168],
        &[10161, 10163],
        &[10163],
    ];
    for juniors in seasons {
        let c = start(10160, juniors);
        let moved = make_room(&c).unwrap();
        assert_eq!(moved.iter().map(|m| m.0).collect::<Vec<_>>(), juniors);
        apply(&c);
        assert_eq!(mixed(&c), 0);
        assert_eq!(
            one(
                &c,
                "SELECT count(*) FROM Staff_BasicData WHERE LastName LIKE 'Made%'"
            )
            .unwrap(),
            11
        );
        for (old, new) in moved {
            let name = format!(
                "SELECT count(*) FROM Staff_BasicData WHERE StaffID = {new} AND LastName = 'Junior{old}'"
            );
            assert_eq!(one(&c, &name).unwrap(), 1);
        }
    }
}

#[test]
fn a_career_on_the_games_own_database_moves_nobody() {
    let c = start(535, &[10161, 10163]);
    let ids = "SELECT group_concat(StaffID) FROM (SELECT StaffID FROM s.Staff_BasicData ORDER BY 1)";
    let before: String = c.query_row(ids, [], |r| r.get(0)).unwrap();
    assert!(make_room(&c).unwrap().is_empty());
    assert_eq!(
        before,
        c.query_row::<String, _, _>(ids, [], |r| r.get(0)).unwrap()
    );
}

#[test]
fn a_running_career_loses_only_the_stats_of_another_role() {
    let c = start(10160, &[10163]);
    apply(&c);
    assert_eq!(mixed(&c), 1);
    c.execute_batch(&format!(
        "CREATE TABLE {MARKER} (Key TEXT PRIMARY KEY, Value TEXT);
         CREATE TABLE Staff_StaffTypePerformanceStatsTemplate (StaffType INTEGER, PerformanceStatType INTEGER);"
    ))
    .unwrap();
    for role in [DRIVER, CHIEF, AERO, DIRECTOR] {
        for stat in stats_of(role) {
            c.execute(
                "INSERT INTO Staff_StaffTypePerformanceStatsTemplate VALUES (?1, ?2)",
                [role, stat],
            )
            .unwrap();
        }
    }
    let rows = one(&c, "SELECT count(*) FROM Staff_PerformanceStats").unwrap();
    let (mut facts, mut left) = (Vec::new(), Vec::new());
    assert_eq!(repair_roles(&c, &mut facts, &mut left).unwrap(), 8);
    assert_eq!(
        facts,
        ["removed another role's stats from 1 person(s): 10163 (8 stats)"]
    );
    assert!(left.is_empty());
    assert_eq!(mixed(&c), 0);
    assert_eq!(
        one(&c, "SELECT count(*) FROM Staff_PerformanceStats").unwrap(),
        rows - 8
    );
    assert_eq!(repair_roles(&c, &mut facts, &mut left).unwrap(), 0);
}

#[test]
fn any_number_of_extra_people_keeps_every_one_of_them() {
    let c = start(535, &[603, 2006, 10044, 10163]);
    for id in (600..=700).chain(2000..=2100).chain(10000..=10400) {
        person(&c, "main", id, &format!("Mod{id}"), "1996-01-01", AERO);
    }
    let people = one(&c, "SELECT count(*) FROM Staff_BasicData").unwrap();
    let moved = make_room(&c).unwrap();
    assert_eq!(
        moved.iter().map(|m| m.0).collect::<Vec<_>>(),
        [603, 2006, 10044, 10163]
    );
    apply(&c);
    assert_eq!(mixed(&c), 0);
    assert_eq!(
        one(&c, "SELECT count(*) FROM Staff_BasicData").unwrap(),
        people + 4
    );
    assert_eq!(
        one(
            &c,
            "SELECT count(*) FROM Staff_BasicData WHERE LastName = 'Mod' || StaffID"
        )
        .unwrap(),
        603
    );
}

#[test]
fn a_person_the_career_holds_twice_over_is_neither_merged_nor_written_over() {
    let c = start(535, &[]);
    person(&c, "main", 10002, "Dixon", "1980-07-22", DRIVER);
    person(&c, "main", 10050, "Other", "1996-01-01", AERO);
    person(&c, "s", 10050, "Dixon", "1980-07-22", DRIVER);
    person(&c, "s", 10500, "Palou", "1997-04-01", DRIVER);
    person(&c, "main", 10001, "Palou", "1997-04-01", DRIVER);
    let moved = make_room(&c).unwrap();
    assert_eq!(moved.iter().map(|m| m.0).collect::<Vec<_>>(), [10050]);
    apply(&c);
    assert_eq!(mixed(&c), 0);
    let named = |name: &str| {
        one(
            &c,
            &format!("SELECT count(*) FROM Staff_BasicData WHERE LastName = '{name}'"),
        )
        .unwrap()
    };
    assert_eq!((named("Dixon"), named("Palou"), named("Other")), (2, 2, 1));
    assert_eq!(
        one(&c, "SELECT count(*) FROM Staff_BasicData WHERE StaffID = 10500").unwrap(),
        1
    );
}

#[test]
fn the_ids_a_career_start_moved_are_kept_for_whatever_names_people_by_id() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(&format!(
        "CREATE TABLE {MARKER} (Key TEXT PRIMARY KEY, Value TEXT);
         ATTACH ':memory:' AS h;
         CREATE TABLE h.Races_DriverStandings (DriverID INTEGER, Points INTEGER);
         INSERT INTO h.Races_DriverStandings VALUES (2014, 50), (19, 40);"
    ))
    .unwrap();
    assert!(moved(&c).unwrap().is_empty());
    remember(&c, &[(2014, 30000), (2016, 30001)]).unwrap();
    assert_eq!(moved(&c).unwrap(), [(2014, 30000), (2016, 30001)]);
    in_career(&c, "h", "Races_DriverStandings", Some("DriverID")).unwrap();
    assert_eq!(
        one(
            &c,
            "SELECT DriverID FROM temp.Races_DriverStandings WHERE Points = 50"
        )
        .unwrap(),
        30000
    );
    assert_eq!(
        one(
            &c,
            "SELECT DriverID FROM temp.Races_DriverStandings WHERE Points = 40"
        )
        .unwrap(),
        19
    );
    assert_eq!(
        one(
            &c,
            "SELECT DriverID FROM h.Races_DriverStandings WHERE Points = 50"
        )
        .unwrap(),
        2014
    );
}

#[test]
fn a_multiplayer_rooms_career_keeps_its_stats() {
    let c = start(10160, &[10163]);
    apply(&c);
    c.execute_batch(&format!(
        "CREATE TABLE {MARKER} (Key TEXT PRIMARY KEY, Value TEXT);
         CREATE TABLE Swofty_Lineage (CareerID TEXT);
         CREATE TABLE Staff_StaffTypePerformanceStatsTemplate (StaffType INTEGER, PerformanceStatType INTEGER);"
    ))
    .unwrap();
    for role in [DRIVER, CHIEF, AERO, DIRECTOR] {
        for stat in stats_of(role) {
            c.execute(
                "INSERT INTO Staff_StaffTypePerformanceStatsTemplate VALUES (?1, ?2)",
                [role, stat],
            )
            .unwrap();
        }
    }
    let rows = one(&c, "SELECT count(*) FROM Staff_PerformanceStats").unwrap();
    let (mut facts, mut left) = (Vec::new(), Vec::new());
    assert_eq!(repair_roles(&c, &mut facts, &mut left).unwrap(), 0);
    assert_eq!(
        facts,
        ["stats of another role left alone in a multiplayer room's career: 10163 (8 stats)"]
    );
    assert!(left.is_empty());
    assert_eq!(
        one(&c, "SELECT count(*) FROM Staff_PerformanceStats").unwrap(),
        rows
    );
}
