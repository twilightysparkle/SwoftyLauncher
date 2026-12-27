use std::path::{Path, PathBuf};

use md5::Digest;
use rusqlite::Connection;
use serde_json::json;

use super::dates;
use super::routes::{Career, Kept, PENDING_FILE, Pending, Place, settle_plan, settle_with, start_refused};
use super::shift::{
    DAYS, NEVER_DAY, current_season_objectives, deadline_day, delta_table, drop_orphans, hold_triggers,
    previous_season, races, release_triggers, rewrite, validate,
};
use super::start::{RACES_IN_SEASON, Races, backup_path, career_of, races_in_season, rewrite_save, start};
use crate::games::Probe;
use crate::games::f1_manager_24::build::careers::stamp;
use crate::games::f1_manager_24::career::db::Db;
use crate::games::f1_manager_24::saves;

fn fixtures() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../seasons-fixtures");
    dir.join("fresh.sav").is_file().then_some(dir)
}

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-seasons-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn season_db(fx: &Path, to: &Path, year: i64) -> PathBuf {
    let target = to.join(format!("season-{year}.db"));
    std::fs::copy(fx.join("volta.db"), &target).unwrap();
    let c = Connection::open(&target).unwrap();
    c.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
    let list: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fx.join(format!("addon-{year}/db.json"))).unwrap()).unwrap();
    for r in list["records"].as_array().unwrap() {
        if r["when"].get("track").is_some() {
            continue;
        }
        let sql = r["data"]["sql"].as_str().unwrap();
        c.execute_batch(&std::fs::read_to_string(fx.join(format!("addon-{year}/{sql}"))).unwrap())
            .unwrap();
    }
    stamp(
        &c,
        &[
            ("career", format!("swofty.f1m-seasons-{year}/{year}")),
            ("addon", format!("swofty.f1m-seasons-{year}")),
            ("version", "1.0.0".into()),
            ("year", year.to_string()),
            ("name", format!("{year} Season")),
        ],
    )
    .unwrap();
    c.execute_batch("VACUUM").unwrap();
    target
}

fn q(c: &Connection, sql: &str) -> i64 {
    c.query_row(sql, [], |r| r.get::<_, Option<i64>>(0))
        .unwrap()
        .unwrap_or_default()
}

#[test]
fn engagement_start_never_lands_on_an_anchored_day() {
    let stock = [
        dates::serial(2024, 4, 3),
        dates::serial(2024, 5, 12),
        dates::serial(2024, 6, 20),
        dates::serial(2024, 7, 29),
        dates::serial(2024, 9, 6),
        dates::serial(2024, 10, 15),
        dates::serial(2024, 11, 24),
    ];
    for year in 2010..=2030 {
        let delta = dates::delta(2024, year);
        for day in stock {
            let moved = deadline_day(16, day, delta, 2024 - year);
            assert!(
                !dates::anchored(moved),
                "{year}: type 16 on an anchored day {moved}"
            );
            assert_eq!(
                deadline_day(14, dates::serial(2024, 4, 1), delta, 2024 - year),
                dates::serial(year, 4, 1)
            );
        }
    }
}

#[test]
fn the_calendar_helpers_match_the_game_days() {
    assert_eq!(dates::serial(2024, 1, 1), 45292);
    assert_eq!(dates::civil(45340), (2024, 2, 18));
    assert_eq!(dates::week_1_monday(2024), 45292);
    assert_eq!(dates::week_1_monday(2023), 44928);
    assert_eq!(dates::delta(2024, 2023), 364);
    assert_eq!(dates::delta(2024, 2021), 1092);
    assert_eq!(dates::race_day(2023, 8, 4), 44990);
    assert!(dates::anchored(45657) && dates::anchored(45658) && dates::anchored(45292));
    assert!(dates::anchored(45323) && !dates::anchored(45340));
    assert_eq!(dates::shift_day(45657, 364, 1), 45291);
    assert_eq!(dates::shift_day(45658, 364, 1), 45292);
    assert_eq!(dates::shift_day(45292, 364, 1), 44927);
    assert_eq!(dates::shift_day(45323, 364, 1), 44958);
    assert_eq!(dates::shift_day(45390, 364, 1), 45026);
    assert_eq!(dates::iso(0), "1970-01-01T00:00:00Z");
}

#[test]
fn the_race_day_formula_reproduces_the_stock_2024_rows_from_the_stock_templates() {
    let Some(fx) = fixtures() else { return };
    let save = saves::read(&fx.join("fresh.sav")).unwrap();
    let career = Db::open(&save.db).unwrap();
    let volta = Connection::open(fx.join("volta.db")).unwrap();
    let made: Vec<(i64, i64)> = career
        .conn
        .prepare("SELECT TrackID, Day FROM Races WHERE SeasonID = 2024 ORDER BY Day")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut formula: Vec<(i64, i64)> = volta
        .prepare("SELECT TrackID, WeekOfYear, StartingWeekDay FROM Races_Templates WHERE Disabled = 0")
        .unwrap()
        .query_map([], |r| {
            Ok((r.get(0)?, dates::race_day(2024, r.get(1)?, r.get(2)?)))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    formula.sort_by_key(|t| t.1);
    assert_eq!(made.len(), 24);
    assert_eq!(formula, made);
}

#[test]
fn the_row_delta_takes_the_season_keeps_what_the_game_moved_and_leaves_career_only_rows() {
    let d = Dir::new("delta");
    let make = |name: &str, rows: &str| {
        let p = d.0.join(name);
        let c = Connection::open(&p).unwrap();
        c.execute_batch(&format!(
            "CREATE TABLE T (A INTEGER, B INTEGER, N INTEGER, X REAL, S TEXT, PRIMARY KEY (A, B)); {rows}"
        ))
        .unwrap();
        p
    };
    let v = make(
        "v.db",
        "INSERT INTO T VALUES (1,1,10,100.0,'a'),(2,1,20,200.0,'b'),(3,1,30,300.0,'c'),(4,1,40,400.0,'d');",
    );
    let s = make(
        "s.db",
        "INSERT INTO T VALUES (1,1,11,150.0,'a2'),(2,1,20,200.0,'b'),(4,1,40,400.0,'d'),(5,1,50,500.0,'e');",
    );
    let m = make(
        "m.db",
        "INSERT INTO T VALUES (1,1,10,130.0,'a'),(2,1,20,200.0,'bx'),(3,1,30,300.0,'c'),(4,1,40,400.0,'d'),(9,9,90,900.0,'own');",
    );
    let c = Connection::open(&m).unwrap();
    c.execute("ATTACH DATABASE ?1 AS s", [s.to_str().unwrap()])
        .unwrap();
    c.execute("ATTACH DATABASE ?1 AS v", [v.to_str().unwrap()])
        .unwrap();
    assert!(delta_table(&c, "T").unwrap() > 0);
    let rows: Vec<(i64, i64, i64, f64, String)> = c
        .prepare("SELECT A, B, N, X, S FROM main.T ORDER BY A, B")
        .unwrap()
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        rows,
        vec![
            (1, 1, 11, 130.0, "a2".to_owned()),
            (2, 1, 20, 200.0, "bx".to_owned()),
            (4, 1, 40, 400.0, "d".to_owned()),
            (5, 1, 50, 500.0, "e".to_owned()),
            (9, 9, 90, 900.0, "own".to_owned()),
        ]
    );
}

fn merged_balances(tag: &str, volta: &str, season: &str, career: &str) -> Vec<(i64, i64)> {
    let d = Dir::new(tag);
    let make = |name: &str, rows: &str| {
        let p = d.0.join(name);
        let c = Connection::open(&p).unwrap();
        c.execute_batch(&format!(
            "CREATE TABLE Finance_TeamBalance (TeamID INTEGER UNIQUE NOT NULL, Balance INTEGER NOT NULL);\
             INSERT INTO Finance_TeamBalance VALUES {rows};"
        ))
        .unwrap();
        p
    };
    let v = make("v.db", volta);
    let s = make("s.db", season);
    let c = Connection::open(make("m.db", career)).unwrap();
    c.execute("ATTACH DATABASE ?1 AS s", [s.to_str().unwrap()])
        .unwrap();
    c.execute("ATTACH DATABASE ?1 AS v", [v.to_str().unwrap()])
        .unwrap();
    delta_table(&c, "Finance_TeamBalance").unwrap();
    c.prepare("SELECT TeamID, Balance FROM Finance_TeamBalance ORDER BY TeamID")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn a_season_balance_keeps_the_sponsor_payment_of_a_new_career() {
    let rows = merged_balances(
        "balance-stock",
        "(1,7125000),(2,6956000),(32,98742069)",
        "(1,8906250),(2,8695000),(32,30000000)",
        "(1,46125000),(2,27156000),(32,98742069)",
    );
    assert_eq!(rows, [(1, 47906250), (2, 28895000), (32, 30000000)]);
}

#[test]
fn a_season_balance_keeps_what_create_a_team_already_spent_and_the_custom_teams_budget() {
    let rows = merged_balances(
        "balance-custom",
        "(1,7125000),(2,6956000),(32,98742069)",
        "(1,8906250),(2,8695000),(32,98742069)",
        "(1,29225000),(2,6956000),(32,15000000)",
    );
    assert_eq!(rows, [(1, 31006250), (2, 8695000), (32, 15000000)]);
}

#[test]
fn a_season_balance_leaves_a_team_one_database_lacks_as_the_career_has_it() {
    let rows = merged_balances(
        "balance-missing",
        "(1,1000),(2,2000),(4,4000)",
        "(1,1250),(3,3750),(4,5000),(5,6250)",
        "(1,1500),(2,2500),(3,3500),(5,5500)",
    );
    assert_eq!(rows, [(1, 1750), (2, 2500), (3, 3500), (5, 5500)]);
}

#[test]
fn an_engine_supplier_is_taken_whole_and_never_shifted_like_a_number() {
    let d = Dir::new("delta-supplier");
    let make = |name: &str, rows: &str| {
        let p = d.0.join(name);
        let c = Connection::open(&p).unwrap();
        c.execute_batch(&format!(
            "CREATE TABLE Parts_Enum_EngineManufacturers (Value INTEGER PRIMARY KEY);\
             INSERT INTO Parts_Enum_EngineManufacturers VALUES (1), (2), (3), (4);\
             CREATE TABLE Parts_TeamHistory (SeasonID INTEGER, TeamID INTEGER, EngineManufacturer INTEGER NOT NULL \
             REFERENCES Parts_Enum_EngineManufacturers (Value), PRIMARY KEY (SeasonID, TeamID)); {rows}"
        ))
        .unwrap();
        p
    };
    let v = make(
        "v.db",
        "INSERT INTO Parts_TeamHistory VALUES (2024, 1, 2), (2024, 2, 2), (2024, 32, 2);",
    );
    let s = make(
        "s.db",
        "INSERT INTO Parts_TeamHistory VALUES (2024, 1, 1), (2024, 2, 1), (2024, 32, 1);",
    );
    let m = make(
        "m.db",
        "INSERT INTO Parts_TeamHistory VALUES (2024, 1, 2), (2024, 2, 4), (2024, 32, 1);",
    );
    let c = Connection::open(&m).unwrap();
    c.execute("ATTACH DATABASE ?1 AS s", [s.to_str().unwrap()])
        .unwrap();
    c.execute("ATTACH DATABASE ?1 AS v", [v.to_str().unwrap()])
        .unwrap();
    delta_table(&c, "Parts_TeamHistory").unwrap();
    let used = |team: i64| {
        q(
            &c,
            &format!("SELECT EngineManufacturer FROM main.Parts_TeamHistory WHERE TeamID = {team}"),
        )
    };
    assert_eq!((used(1), used(2), used(32)), (1, 4, 1));
}

struct Season {
    _dir: Dir,
    fx: PathBuf,
    season: PathBuf,
    fresh: saves::Save,
    started: saves::Save,
    done: super::shift::Done,
}

fn season(tag: &str, year: i64) -> Option<Season> {
    let fx = fixtures()?;
    let dir = Dir::new(tag);
    let season = season_db(&fx, &dir.0, year);
    let volta = std::fs::read(fx.join("volta.db")).unwrap();
    let fresh = saves::read(&fx.join("fresh.sav")).unwrap();
    let (started, done) = rewrite_save(&fresh, &season, &volta, "2026-12-14T00:00:00Z").unwrap();
    Some(Season {
        _dir: dir,
        fx,
        season,
        fresh,
        started,
        done,
    })
}

fn open(s: &Season) -> Db {
    let db = Db::open(&s.started.db).unwrap();
    db.conn
        .execute("ATTACH DATABASE ?1 AS s", [s.season.to_str().unwrap()])
        .unwrap();
    db.conn
        .execute(
            "ATTACH DATABASE ?1 AS f",
            [s.fx.join("volta.db").to_str().unwrap()],
        )
        .unwrap();
    db
}

#[test]
fn a_fresh_career_becomes_the_2023_season() {
    let Some(s) = season("golden", 2023) else { return };
    let db = open(&s);
    let c = &db.conn;
    assert_eq!((s.done.year, s.done.base, s.done.delta), (2023, 2024, 364));
    assert_eq!(q(c, "SELECT CurrentSeason FROM Player_State"), 2023);
    assert_eq!(q(c, "SELECT Day FROM Player_State"), 45340 - 364);
    assert_eq!(
        (q(c, "SELECT Day FROM Player_State") - dates::JAN_1_2024).rem_euclid(7),
        6
    );
    assert_eq!(q(c, "SELECT StartSeason FROM Player_Record"), 2023);
    assert_eq!(q(c, "PRAGMA user_version"), 336);
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM pragma_integrity_check WHERE integrity_check <> 'ok'"
        ),
        0
    );
    assert_eq!(q(c, "SELECT count(*) FROM pragma_foreign_key_check"), 0);

    let races = q(c, "SELECT count(*) FROM Races WHERE SeasonID = 2023");
    assert_eq!(
        races,
        q(c, "SELECT count(*) FROM s.Races_Templates WHERE Disabled = 0")
    );
    assert_eq!(races, s.done.races);
    assert_eq!(q(c, "SELECT count(*) FROM Races WHERE SeasonID = 2024"), 0);
    assert_eq!(
        q(c, "SELECT Day FROM Races WHERE SeasonID = 2023 AND TrackID = 2"),
        44990
    );
    assert!(q(c, "SELECT min(Day) FROM Races WHERE SeasonID = 2023") > q(c, "SELECT Day FROM Player_State"));
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races WHERE SeasonID = 2023 AND State <> 0"
        ),
        0
    );

    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM (SELECT * FROM s.Staff_Contracts EXCEPT SELECT * FROM main.Staff_Contracts)"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM (SELECT * FROM main.Staff_Contracts EXCEPT SELECT * FROM s.Staff_Contracts)"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM (SELECT TeamID, PosInTeam, StaffID FROM s.Staff_Contracts WHERE TeamID BETWEEN 1 AND 10 AND PosInTeam IN (1,2) EXCEPT SELECT TeamID, PosInTeam, StaffID FROM main.Staff_Contracts)"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM (SELECT * FROM s.Teams EXCEPT SELECT * FROM main.Teams)"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM (SELECT * FROM s.Teams_Colours EXCEPT SELECT * FROM main.Teams_Colours)"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM (SELECT * FROM s.Races_Templates EXCEPT SELECT * FROM main.Races_Templates)"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM (SELECT * FROM s.Staff_PerformanceStats EXCEPT SELECT StaffID, StatID, Val, Max FROM main.Staff_PerformanceStats)"
        ),
        0
    );
    assert_eq!(q(c, "SELECT count(*) FROM Races_Results WHERE Season >= 2023"), 0);
    assert_eq!(
        q(c, "SELECT count(*) FROM Races_Strategies"),
        q(c, "SELECT count(*) FROM f.Races_Strategies")
    );
    assert_eq!(
        q(c, "SELECT count(*) FROM Races_TeamPerformance"),
        q(c, "SELECT count(*) FROM f.Races_TeamPerformance")
    );

    let fresh = Db::open(&s.fresh.db).unwrap();
    let both = |sql: &str| (q(&fresh.conn, sql), q(c, sql));
    for sql in [
        "SELECT count(*) FROM Player WHERE TeamID = 3 AND FirstName = 'Team' AND LastName = 'Principal'",
        "SELECT count(*) FROM Parts_Items",
        "SELECT count(*) FROM Mail_Inbox",
        "SELECT count(*) FROM Mail_Inbox_Sections",
        "SELECT count(*) FROM Staff_NarrativeData",
        "SELECT count(*) FROM Staff_BasicData",
        "SELECT count(*) FROM Staff_ContractPatience",
        "SELECT count(*) FROM Sponsorship_ActivePackages",
        "SELECT count(*) FROM Finance_Transactions",
        "SELECT count(*) FROM Effects_ActiveEffects",
        "SELECT count(*) FROM Parts_Designs",
        "SELECT count(*) FROM Parts_CarLoadout",
    ] {
        let (was, now) = both(sql);
        assert_eq!(was, now, "{sql}");
    }
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Staff_BasicData WHERE PhotoDay <> (SELECT Day FROM Player_State)"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Staff_BasicData WHERE StaffID NOT IN (SELECT StaffID FROM f.Staff_BasicData)"
        ),
        25
    );

    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_DriverStandings WHERE SeasonID = 2023 AND RaceFormula = 1"
        ),
        20
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_DriverStandings WHERE SeasonID = 2023 AND RaceFormula <> 1 AND Position <> 0"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_DriverStandings WHERE SeasonID = 2023 AND (Points <> 0 OR LastPointsChange <> 0 OR LastPositionChange <> 0)"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_DriverStandings WHERE SeasonID = 2024"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM (SELECT DriverID FROM Races_DriverStandings WHERE SeasonID = 2023 AND RaceFormula = 1 \
              EXCEPT SELECT k.StaffID FROM Staff_Contracts k JOIN Staff_GameData g ON g.StaffID = k.StaffID AND g.StaffType = 0 WHERE k.ContractType = 0 AND k.TeamID BETWEEN 1 AND 10 AND k.PosInTeam IN (1,2))"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT sum(Position) FROM Races_DriverStandings WHERE SeasonID = 2023 AND RaceFormula = 1"
        ),
        210
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_DriverStandings d JOIN Races_DriverStandings p ON p.SeasonID = 2022 AND p.RaceFormula = 1 AND p.DriverID = d.DriverID \
              JOIN Races_DriverStandings d2 ON d2.SeasonID = 2023 AND d2.RaceFormula = 1 JOIN Races_DriverStandings p2 ON p2.SeasonID = 2022 AND p2.RaceFormula = 1 AND p2.DriverID = d2.DriverID \
              WHERE d.SeasonID = 2023 AND d.RaceFormula = 1 AND p.Position < p2.Position AND d.Position > d2.Position"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_TeamStandings WHERE SeasonID = 2023 AND RaceFormula = 1"
        ),
        10
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_TeamStandings WHERE SeasonID = 2023 AND RaceFormula <> 1"
        ),
        21
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_TeamStandings WHERE SeasonID = 2023 AND RaceFormula <> 1 AND Position <> 0"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_TeamStandings t JOIN Races_TeamStandings p ON p.SeasonID = 2022 AND p.RaceFormula = 1 AND p.TeamID = t.TeamID \
              WHERE t.SeasonID = 2023 AND t.RaceFormula = 1 AND t.Position <> p.Position"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_PitCrewStandings WHERE SeasonID = 2023 AND RaceFormula = 1 AND Position <> TeamID"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_PitCrewStandings WHERE SeasonID = 2023 AND RaceFormula <> 1 AND Position <> 0"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races_PitCrewStandings WHERE SeasonID <> 2023"
        ),
        0
    );

    assert_eq!(
        q(c, "SELECT count(*) FROM Seasons_Deadlines WHERE SeasonID <> 2023"),
        0
    );
    assert_eq!(
        q(c, "SELECT count(*) FROM Seasons_Deadlines WHERE Day = 44927"),
        2
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Seasons_Deadlines WHERE Day = 45291 AND DeadlineType IN (2, 5)"
        ),
        2
    );
    assert_eq!(
        q(c, "SELECT count(*) FROM Seasons_Deadlines WHERE Day = 45292"),
        2
    );
    assert_eq!(
        q(c, "SELECT count(*) FROM Seasons_Deadlines"),
        q(&fresh.conn, "SELECT count(*) FROM Seasons_Deadlines")
    );

    let days = |conn: &rusqlite::Connection, sql: &str| -> Vec<i64> {
        let mut st = conn.prepare(sql).unwrap();
        st.query_map([], |r| r.get::<_, i64>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    };
    let before = days(
        &fresh.conn,
        "SELECT DISTINCT Day FROM Seasons_Deadlines ORDER BY Day",
    );
    let after = days(c, "SELECT DISTINCT Day FROM Seasons_Deadlines");
    let mapped: Vec<i64> = before.iter().map(|d| dates::shift_day(*d, 364, 1)).collect();
    let plain: Vec<i64> = before
        .iter()
        .filter(|d| !dates::anchored(**d))
        .map(|d| dates::shift_day(*d, 364, 1))
        .collect();
    assert!(plain.windows(2).all(|w| w[0] <= w[1]), "deadline order changed");
    assert!(mapped.iter().all(|d| after.contains(d)));
    let mut shared = 0;
    for (t, cols) in DAYS {
        for col in *cols {
            let sql = format!("SELECT DISTINCT {col} FROM {t} ORDER BY 1");
            let (old, new) = (days(&fresh.conn, &sql), days(c, &sql));
            let old_sorted: Vec<i64> = old.iter().map(|d| dates::shift_day(*d, 364, 1)).collect();
            assert!(
                old_sorted.windows(2).all(|w| w[0] <= w[1]),
                "{t}.{col} order changed"
            );
            for d in old.iter().filter(|d| before.contains(d)) {
                let to = dates::shift_day(*d, 364, 1);
                assert!(new.contains(&to), "{t}.{col} lost {d}");
                assert!(
                    after.contains(&to),
                    "deadline day {d} no longer coincides with {t}.{col}"
                );
                shared += 1;
            }
        }
    }
    assert!(shared > 0);
    for t in [
        "Finance_Transactions",
        "Staff_PitCrew_DevelopmentPlan",
        "Seasons_Deadlines",
    ] {
        assert!(
            q(c, &format!("SELECT count(*) FROM {t} WHERE Day = 44958")) > 0,
            "{t} has no row on 44958"
        );
    }
    let plan = days(
        c,
        "SELECT DISTINCT Day FROM Staff_PitCrew_DevelopmentPlan WHERE Day > 40000 ORDER BY Day",
    );
    assert_eq!(plan, (44958..=44985).collect::<Vec<i64>>());
    for (t, cols) in DAYS {
        for col in *cols {
            let low = |db: &rusqlite::Connection| {
                days(
                    db,
                    &format!("SELECT {col} FROM {t} WHERE {col} < 40000 ORDER BY 1"),
                )
            };
            assert_eq!(low(&fresh.conn), low(c), "{t}.{col} sentinels moved");
        }
    }

    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Board_Confidence WHERE Season IN (2022, 2023)"
        ),
        2
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Board_TeamRating WHERE SeasonID NOT IN (2022, 2023)"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Finance_TeamBudget WHERE SeasonID <> 2023"
        ),
        0
    );
    assert_eq!(
        q(c, "SELECT count(*) FROM Parts_Designs WHERE ValidFrom > 2023"),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Parts_Designs WHERE DayCompleted > 40000 AND DayCompleted <> (SELECT Day FROM Player_State)"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Staff_PerformanceStats_StartOfMonth m JOIN Staff_PerformanceStats p USING (StaffID, StatID) WHERE m.Val <> p.Val"
        ),
        0
    );
    assert_eq!(
        q(c, "SELECT count(*) FROM Staff_PerformanceStats_StartOfMonth"),
        q(c, "SELECT count(*) FROM Staff_PerformanceStats")
    );

    let pace = |team: i64| -> f64 {
        c.query_row(
            "SELECT avg(Expertise) FROM Parts_TeamExpertise WHERE TeamID = ?1 AND PartType BETWEEN 3 AND 8",
            [team],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert!(
        pace(3) > pace(1) && pace(1) > pace(4) && pace(4) > pace(2) && pace(7) > pace(8) && pace(8) > pace(9),
        "red bull, ferrari, mercedes, mclaren order"
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Parts_TeamExpertise WHERE Expertise <> SeasonStartExpertise"
        ),
        0
    );

    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Swofty_Career WHERE (Key = 'career' AND Value = 'swofty.f1m-seasons-2023/2023') OR (Key = 'year' AND Value = '2023') OR (Key = 'created' AND Value = '2026-12-14T00:00:00Z')"
        ),
        3
    );

    let meta = s.started.meta().unwrap();
    assert_eq!(meta.day, 45340 - 364);
    assert_eq!(races_in_season(&db, Races::Total).unwrap(), 22);
    assert_eq!(races_in_season(&db, Races::NoSprints).unwrap(), 16);
    assert_eq!(meta.races_in_season, 22);
    assert_eq!(
        meta.races_in_season,
        q(c, "SELECT count(*) FROM Races WHERE SeasonID = 2023")
    );
    assert_eq!(
        meta.races_in_season,
        races_in_season(&db, RACES_IN_SEASON).unwrap()
    );
    assert_eq!(
        meta.track_id,
        q(
            c,
            "SELECT TrackID FROM Races WHERE SeasonID = 2023 ORDER BY Day LIMIT 1"
        )
    );
    assert_eq!(meta.current_race, 1);
    assert_eq!(meta.first_name, s.fresh.meta().unwrap().first_name);
    assert_eq!(meta.career_id, s.fresh.meta().unwrap().career_id);
    assert_eq!(meta.team_id, 3);
    assert_eq!(s.started.older[0], s.started.db);
    assert!(s.started.older[1].is_empty());
    let older = s.started.gvas.get("m_metadataBackup", 0).unwrap();
    for f in ["Day", "TrackID", "CurrentRace", "RacesInSeason", "TeamID"] {
        assert_eq!(
            older.field(f).and_then(|v| v.int()),
            s.started
                .gvas
                .get("MetaData", 0)
                .unwrap()
                .field(f)
                .and_then(|v| v.int()),
            "{f}"
        );
    }
    assert_eq!(older.field("Day").and_then(|v| v.int()), Some(45340 - 364));
    let back = saves::Save::parse(&s.started.to_bytes()).unwrap();
    assert_eq!(back.db, s.started.db);
    let sum: [u8; 16] = md5::Md5::digest(&back.db).into();
    assert_eq!(
        back.meta().unwrap().checksum,
        crate::game_folder::baseline::hex(&sum)
    );
    let of = career_of(&back).unwrap();
    assert_eq!(
        (of.career.as_str(), of.year),
        ("swofty.f1m-seasons-2023/2023", 2023)
    );
    let stock = career_of(&s.fresh).unwrap();
    assert_eq!((stock.career.as_str(), stock.year), ("stock", 2024));
}

#[test]
fn starting_a_save_backs_it_up_writes_it_and_refuses_a_second_start() {
    let Some(fx) = fixtures() else { return };
    let d = Dir::new("start");
    let season = season_db(&fx, &d.0, 2023);
    let volta = std::fs::read(fx.join("volta.db")).unwrap();
    let path = d.0.join("save1.sav");
    std::fs::copy(fx.join("fresh.sav"), &path).unwrap();
    let before = std::fs::read(&path).unwrap();
    let started = start(&d.0, &path, &season, &volta).unwrap();
    assert_eq!((started.year, started.day), (2023, 44976));
    assert_eq!(std::fs::read(backup_path(&path)).unwrap(), before);
    assert_eq!(started.backup, backup_path(&path));
    let listed = saves::list(&d.0);
    assert_eq!(listed[0].meta.as_ref().unwrap().day, 44976);
    assert!(start(&d.0, &path, &season, &volta).is_err());
    assert_eq!(career_of(&saves::read(&path).unwrap()).unwrap().year, 2023);

    let bad = d.0.join("missing.db");
    let other = d.0.join("save2.sav");
    std::fs::copy(fx.join("fresh.sav"), &other).unwrap();
    assert!(start(&d.0, &other, &bad, &volta).is_err());
    assert_eq!(std::fs::read(&other).unwrap(), before);
}

#[test]
fn a_fresh_save_the_game_wrote_without_a_header_day_starts_and_reads_back_the_seasons_day() {
    let Some(fx) = fixtures() else { return };
    let d = Dir::new("no-day");
    let season = season_db(&fx, &d.0, 2023);
    let volta = std::fs::read(fx.join("volta.db")).unwrap();
    let mut fresh = saves::read(&fx.join("fresh.sav")).unwrap();
    for name in ["MetaData", "m_metadataBackup"] {
        if let Some(saves::gvas::Value::Struct(props)) = fresh.gvas.get_mut(name, 0).map(|p| &mut p.value) {
            props.retain(|p| p.name != "Day");
        }
    }
    let path = d.0.join("save3.sav");
    std::fs::write(&path, fresh.to_bytes()).unwrap();
    assert_eq!(saves::peek_meta(&path).unwrap().unwrap().day, 0);
    let started = start(&d.0, &path, &season, &volta).unwrap();
    assert_eq!((started.year, started.day), (2023, 44976));
    assert_eq!(saves::peek_meta(&path).unwrap().unwrap().day, 44976);
}

#[test]
fn a_rewrite_that_fails_leaves_the_database_as_it_was() {
    let Some(fx) = fixtures() else { return };
    let d = Dir::new("fail");
    let season = season_db(&fx, &d.0, 2023);
    let c = Connection::open(&season).unwrap();
    c.execute_batch("DELETE FROM Swofty_Career WHERE Key = 'year'")
        .unwrap();
    drop(c);
    let save = saves::read(&fx.join("fresh.sav")).unwrap();
    let db = Db::open(&save.db).unwrap();
    let volta = d.0.join("v.db");
    std::fs::copy(fx.join("volta.db"), &volta).unwrap();
    assert!(rewrite(&db, &season, &volta, "now").is_err());
    assert_eq!(q(&db.conn, "SELECT CurrentSeason FROM Player_State"), 2024);
    assert_eq!(
        q(
            &db.conn,
            "SELECT count(*) FROM sqlite_master WHERE name = 'Swofty_Career'"
        ),
        0
    );
}

#[test]
fn a_failed_start_writes_nothing_to_the_slot_and_discard_removes_a_stock_slot_after_a_backup() {
    let Some(fx) = fixtures() else {
        eprintln!(
            "SKIPPED, NOT COVERED: seasons-fixtures/fresh.sav is missing, so the failed /start and discard checks did not run"
        );
        return;
    };
    let d = Dir::new("routes-discard");
    let slot = d.0.join("save1.sav");
    std::fs::copy(fx.join("fresh.sav"), &slot).unwrap();
    let before = std::fs::read(&slot).unwrap();
    let routes = Career::at(
        &d.0,
        Place {
            saves: Some(d.0.clone()),
            volta: None,
        },
    );
    let (status, body) = routes
        .handle("start", "POST", "", br#"{"career":"a/2023","slot":"save1"}"#)
        .unwrap();
    assert_eq!((status, body["ok"].as_bool()), (500, Some(false)));
    assert!(body["error"].as_str().is_some_and(|e| !e.is_empty()), "{body}");
    assert_eq!(
        std::fs::read(&slot).unwrap(),
        before,
        "a failed /start leaves the slot as it was"
    );
    assert_eq!(routes.handle("discard", "GET", "", b"").unwrap().0, 405);
    assert_eq!(routes.handle("discard", "POST", "", b"nope").unwrap().0, 400);
    assert_eq!(
        routes
            .handle("discard", "POST", "", br#"{"slot":"save9"}"#)
            .unwrap()
            .0,
        500
    );
    assert!(slot.exists());
    let (status, body) = routes
        .handle("discard", "POST", "", br#"{"slot":"save1"}"#)
        .unwrap();
    assert_eq!(
        (status, body["ok"].as_bool(), body["slot"].as_str()),
        (200, Some(true), Some("save1"))
    );
    assert!(!slot.exists(), "the slot is gone");
    let backup = std::path::PathBuf::from(body["backup"].as_str().unwrap());
    assert_eq!(
        std::fs::read(&backup).unwrap(),
        before,
        "the backup is the slot as it was"
    );
    assert!(backup.starts_with(d.0.join(saves::BACKUPS)));
}

fn routes_with_a_build(d: &Dir, volta: Option<PathBuf>) -> Career {
    routes_with_a_build_of(d, volta, "a/2023")
}

fn routes_with_a_build_of(d: &Dir, volta: Option<PathBuf>, id: &str) -> Career {
    use crate::games::f1_manager_24::build::{BUILD_DIR, Built, SAVED_FILE, careers::CareerDb};
    let root = d.0.join("data");
    let season = d.0.join("season.db");
    std::fs::write(&season, b"not read").unwrap();
    let built = Built {
        careers: vec![CareerDb {
            id: id.into(),
            addon: "a".into(),
            key: "2023".into(),
            path: season,
        }],
        ..Built::default()
    };
    let dir = crate::games::f1_manager_24::addons::Store::new(&root)
        .dir
        .join(BUILD_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(SAVED_FILE), serde_json::to_vec(&built).unwrap()).unwrap();
    Career::at(
        &root,
        Place {
            saves: Some(d.0.join("saves")),
            volta,
        },
    )
}

#[test]
fn slot_mtime_looks_up_only_the_named_save_without_reading_its_contents() {
    let d = Dir::new("slot-mtime");
    let saves_dir = d.0.join("saves");
    std::fs::create_dir_all(&saves_dir).unwrap();
    let slot = saves_dir.join("save4.sav");
    std::fs::write(&slot, b"not a save").unwrap();
    let mtime = std::fs::metadata(&slot)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let routes = routes_with_a_build(&d, None);

    let (status, body) = routes.handle("mtime", "GET", "slot=Save4", b"").unwrap();
    assert_eq!(status, 200);
    assert_eq!(body["mtime"].as_u64(), Some(mtime));
    let (status, body) = routes.handle("mtime", "GET", "slot=save5", b"").unwrap();
    assert_eq!(status, 200);
    assert!(body["mtime"].is_null());
    assert_eq!(routes.handle("mtime", "GET", "", b"").unwrap().0, 400);
    assert_eq!(std::fs::read(&slot).unwrap(), b"not a save");
}

#[test]
fn a_start_older_than_its_since_is_refused_without_touching_the_file_and_the_error_names_the_picked_save() {
    let Some(fx) = fixtures() else {
        eprintln!(
            "SKIPPED, NOT COVERED: seasons-fixtures/fresh.sav is missing, so the since refusal checks did not run"
        );
        return;
    };
    let d = Dir::new("start-since");
    std::fs::create_dir_all(d.0.join("saves")).unwrap();
    let slot = d.0.join("saves").join("save4.sav");
    std::fs::copy(fx.join("fresh.sav"), &slot).unwrap();
    let before = std::fs::read(&slot).unwrap();
    let routes = routes_with_a_build(&d, None);
    let future = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600;
    let ask = format!(r#"{{"career":"a/2023","slot":null,"since":{future}}}"#);
    let (status, body) = routes.handle("start", "POST", "", ask.as_bytes()).unwrap();
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["code"].as_str(), Some("slot_older_than_request"));
    assert_eq!(
        body["slot"].as_str(),
        Some("save4"),
        "the file it picked with a null slot is named: {body}"
    );
    assert!(body["mtime"].as_i64().is_some());
    assert_eq!(
        std::fs::read(&slot).unwrap(),
        before,
        "nothing is read, rewritten or changed"
    );
    assert!(
        !d.0.join("saves").join("save4.sav.swofty-pre-start").exists(),
        "and no backup copy is made either"
    );
    let ask = format!(r#"{{"career":"a/2023","slot":"save4","since":{future}}}"#);
    assert_eq!(routes.handle("start", "POST", "", ask.as_bytes()).unwrap().0, 400);
}

#[test]
fn a_start_asked_again_for_a_slot_already_converted_to_that_career_answers_as_started() {
    let Some(fx) = fixtures() else {
        eprintln!(
            "SKIPPED, NOT COVERED: seasons-fixtures/e3b.sav is missing, so the resume check did not run"
        );
        return;
    };
    let d = Dir::new("start-resume");
    std::fs::create_dir_all(d.0.join("saves")).unwrap();
    let slot = d.0.join("saves").join("save132.sav");
    std::fs::copy(fx.join("e3b.sav"), &slot).unwrap();
    let before = std::fs::read(&slot).unwrap();
    let of = career_of(&crate::games::f1_manager_24::saves::read(&slot).unwrap()).unwrap();
    let routes = routes_with_a_build_of(&d, None, &of.career);
    let future = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let ask = format!(
        r#"{{"career":"{}","slot":null,"since":{}}}"#,
        of.career,
        future - 86_400 * 365
    );
    let (status, body) = routes.handle("start", "POST", "", ask.as_bytes()).unwrap();
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["slot"].as_str(), Some("save132"));
    assert_eq!(body["year"].as_i64(), Some(of.year));
    assert_eq!(std::fs::read(&slot).unwrap(), before, "the save is not touched");
}

#[test]
fn a_start_with_a_null_slot_picks_the_newest_save_and_a_failure_names_it() {
    let Some(fx) = fixtures() else {
        eprintln!(
            "SKIPPED, NOT COVERED: seasons-fixtures/fresh.sav is missing, so the null-slot pick checks did not run"
        );
        return;
    };
    let d = Dir::new("start-picked");
    std::fs::create_dir_all(d.0.join("saves")).unwrap();
    std::fs::copy(fx.join("fresh.sav"), d.0.join("saves").join("save4.sav")).unwrap();
    let routes = routes_with_a_build(&d, None);
    let (status, body) = routes
        .handle("start", "POST", "", br#"{"career":"a/2023","slot":null}"#)
        .unwrap();
    assert_eq!(status, 500, "{body}");
    assert_eq!(body["code"].as_str(), Some("start_failed"));
    assert_eq!(body["slot"].as_str(), Some("save4"));
    let (status, body) = routes
        .handle("start", "POST", "", br#"{"career":"nope","slot":null}"#)
        .unwrap();
    assert_eq!(
        (status, body["code"].as_str(), body["slot"].as_str()),
        (500, Some("start_failed"), None)
    );
}

#[test]
fn the_career_routes_answer_of_and_pending() {
    let Some(fx) = fixtures() else { return };
    let d = Dir::new("routes");
    std::fs::copy(fx.join("fresh.sav"), d.0.join("save1.sav")).unwrap();
    let routes = Career::at(
        &d.0,
        Place {
            saves: Some(d.0.clone()),
            volta: Some(fx.join("volta.db")),
        },
    );
    let (status, body) = routes.handle("of", "GET", "slot=save1", b"").unwrap();
    assert_eq!(
        (status, body["career"].as_str(), body["year"].as_i64()),
        (200, Some("stock"), Some(2024))
    );
    assert!(
        body["day"].as_i64().is_some_and(|d| d > 40000),
        "the header's game day rides along: {body}"
    );
    assert!(
        body["team"].as_str().is_some_and(|t| t.starts_with('[')),
        "and its team key: {body}"
    );
    assert!(body["team_id"].as_i64().is_some());
    let (status, body) = routes.handle("of", "GET", "slot=1", b"").unwrap();
    assert_eq!((status, body["career"].as_str()), (200, Some("stock")));
    let (status, body) = routes.handle("of", "GET", "", b"").unwrap();
    assert_eq!((status, body["career"].as_str()), (200, Some("stock")));
    assert_eq!(routes.handle("of", "GET", "slot=save9", b"").unwrap().0, 404);
    assert_eq!(
        routes.handle("pending", "GET", "", b"").unwrap(),
        (200, json!(null))
    );
    let put = br#"{"career":"a/2023","team":3,"slot":null,"stage":"manager"}"#;
    assert_eq!(routes.handle("pending", "POST", "", put).unwrap().0, 200);
    let (_, got) = routes.handle("pending", "GET", "", b"").unwrap();
    assert_eq!(
        (
            got["career"].as_str(),
            got["team"].as_i64(),
            got["stage"].as_str()
        ),
        (Some("a/2023"), Some(3), Some("manager"))
    );
    let failed = br#"{"career":"a/2023","team":3,"slot":"save4","stage":"born-failed","why":"no hub"}"#;
    routes.handle("pending", "POST", "", failed).unwrap();
    let (_, got) = routes.handle("pending", "GET", "", b"").unwrap();
    assert_eq!(
        (got["stage"].as_str(), got["why"].as_str()),
        (Some("born-failed"), Some("no hub"))
    );
    let clear = br#"{"career":null,"team":null,"slot":null,"stage":null}"#;
    routes.handle("pending", "POST", "", clear).unwrap();
    assert_eq!(
        routes.handle("pending", "GET", "", b"").unwrap(),
        (200, json!(null))
    );
    let (status, body) = routes
        .handle("start", "POST", "", br#"{"career":"a/2023","slot":"save1"}"#)
        .unwrap();
    assert_eq!((status, body["ok"].as_bool()), (500, Some(false)));
    assert!(routes.handle("nothing", "GET", "", b"").is_none());
}

#[test]
fn the_2020_double_gets_its_extra_rounds_in_date_order_with_the_first_races_weather() {
    let Some(s) = season("double", 2020) else { return };
    let db = open(&s);
    let c = &db.conn;
    assert_eq!(q(c, "SELECT CurrentSeason FROM Player_State"), 2020);
    assert_eq!(
        q(c, "SELECT Day FROM Player_State"),
        45340 - dates::delta(2024, 2020)
    );
    let extra = q(c, "SELECT count(*) FROM s.Swofty_Calendar_Extra");
    assert!(extra >= 2);
    assert_eq!(
        q(c, "SELECT count(*) FROM Races WHERE SeasonID = 2020"),
        q(c, "SELECT count(*) FROM s.Races_Templates WHERE Disabled = 0") + extra
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM s.Swofty_Calendar_Extra e WHERE EXISTS (SELECT 1 FROM Races r WHERE r.SeasonID = 2020 AND r.TrackID = e.TrackID AND r.Day = e.Day AND r.WeekendType = e.WeekendType)"
        ),
        extra
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races a JOIN Races b ON a.SeasonID = 2020 AND b.SeasonID = 2020 AND a.RaceID < b.RaceID AND a.Day > b.Day"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races r JOIN s.Swofty_Calendar_Extra e ON r.SeasonID = 2020 AND r.TrackID = e.TrackID AND r.Day = e.Day \
              JOIN Races f ON f.SeasonID = 2020 AND f.TrackID = e.TrackID AND f.Day <> e.Day \
              WHERE r.TemperatureRace <> f.TemperatureRace OR r.RainRace <> f.RainRace"
        ),
        0
    );
    assert_eq!(
        q(
            c,
            "SELECT count(*) FROM Races WHERE SeasonID = 2020 AND State <> 0"
        ),
        0
    );
    assert_eq!(q(c, "SELECT count(*) FROM pragma_foreign_key_check"), 0);
    let meta = s.started.meta().unwrap();
    assert_eq!(
        meta.track_id,
        q(
            c,
            "SELECT TrackID FROM Races WHERE SeasonID = 2020 ORDER BY Day LIMIT 1"
        )
    );
    assert_eq!(
        meta.races_in_season,
        q(c, "SELECT count(*) FROM Races WHERE SeasonID = 2020")
    );
}

#[test]
#[ignore = "writes seasons-fixtures/e3c.sav for the box run"]
fn make_e3c() {
    let Some(fx) = fixtures() else { return };
    let d = Dir::new("e3c");
    let season = season_db(&fx, &d.0, 2023);
    let volta = std::fs::read(fx.join("volta.db")).unwrap();
    let path = d.0.join("e3c.sav");
    std::fs::copy(fx.join("fresh.sav"), &path).unwrap();
    let started = start(&d.0, &path, &season, &volta).unwrap();
    std::fs::copy(&path, fx.join("e3c.sav")).unwrap();
    let back = saves::read(&path).unwrap();
    let meta = back.meta().unwrap();
    let older = back.gvas.get("m_metadataBackup", 0).unwrap();
    let db = Db::open(&back.db).unwrap();
    let report = format!(
        "career {} year {} day {} races {}\nheader Day {} TrackID {} CurrentRace {} RacesInSeason {} checksum {}\nolder Day {:?} TrackID {:?} CurrentRace {:?} RacesInSeason {:?} checksum {:?}\nintegrity {} fk {} user_version {} db1==db2 {}\n",
        started.career,
        started.year,
        started.day,
        started.races,
        meta.day,
        meta.track_id,
        meta.current_race,
        meta.races_in_season,
        meta.checksum,
        older.field("Day").and_then(|v| v.int()),
        older.field("TrackID").and_then(|v| v.int()),
        older.field("CurrentRace").and_then(|v| v.int()),
        older.field("RacesInSeason").and_then(|v| v.int()),
        older.field("Checksum").and_then(|v| v.str()),
        q(
            &db.conn,
            "SELECT count(*) FROM pragma_integrity_check WHERE integrity_check <> 'ok'"
        ) == 0,
        q(&db.conn, "SELECT count(*) FROM pragma_foreign_key_check"),
        q(&db.conn, "PRAGMA user_version"),
        back.older[0] == back.db,
    );
    std::fs::write(fx.join("e3c.txt"), report).unwrap();
}

#[test]
fn an_epic_only_install_gives_the_bridge_its_copy_and_its_save_folder() {
    let d = Dir::new("epic-bridge");
    let game = d.0.join("Epic Games/F1Manager2024");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::write(game.join("F1Manager24.exe"), b"MZ").unwrap();
    let manifests = d.0.join("Manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    let item = json!({ "InstallLocation": game, "LaunchExecutable": "F1Manager24.exe" });
    std::fs::write(manifests.join("f1m.item"), item.to_string()).unwrap();
    let config = crate::session::Config::default();
    let probe = Probe {
        config: &config,
        steam_roots: Vec::new(),
        epic_manifests: vec![manifests],
        legendary_installs: Vec::new(),
    };
    let career = Career::new(&d.0.join("data"));
    assert_eq!(career.game_dir_in(&probe), Some(game.clone()));
    let saves = career.saves_for(career.game_dir_in(&probe)).unwrap();
    assert!(saves.ends_with("SaveGames"));
    assert!(crate::games::f1_manager_24::saved_dir(&game).is_some_and(|s| saves.starts_with(s)));
}

fn race_children_fixture(d: &Dir) -> Connection {
    let make = |name: &str, rows: &str| {
        let p = d.0.join(name);
        let c = Connection::open(&p).unwrap();
        c.execute_batch(&format!(
            "CREATE TABLE Races (RaceID INTEGER PRIMARY KEY AUTOINCREMENT, SeasonID INTEGER NOT NULL, Day INTEGER NOT NULL DEFAULT 0, \
             TrackID INTEGER NOT NULL, State INTEGER NOT NULL DEFAULT 0, RainPractice INTEGER DEFAULT 0, TemperaturePractice INTEGER DEFAULT 0, \
             WeatherStatePractice INTEGER DEFAULT 0, RainQualifying INTEGER DEFAULT 0, TemperatureQualifying INTEGER DEFAULT 0, \
             WeatherStateQualifying INTEGER DEFAULT 0, RainRace INTEGER DEFAULT 0, TemperatureRace INTEGER DEFAULT 0, \
             WeatherStateRace INTEGER DEFAULT 0, WeekendType INTEGER NOT NULL DEFAULT 0);\
             CREATE TABLE Races_Templates (TrackID INTEGER PRIMARY KEY, WeekOfYear INTEGER, StartingWeekDay INTEGER, Disabled INTEGER, \
             WeekendType INTEGER, TemperatureMin REAL, TemperatureMax REAL);\
             CREATE TABLE Races_Results (Season INTEGER NOT NULL, RaceID INTEGER NOT NULL, FinishingPos INTEGER NOT NULL, \
             PRIMARY KEY (Season, RaceID, FinishingPos), FOREIGN KEY (RaceID) REFERENCES Races (RaceID) ON DELETE CASCADE);\
             CREATE TABLE Races_QualifyingResults (SeasonID INTEGER, RaceID INTEGER, Pos INTEGER, FOREIGN KEY (RaceID) REFERENCES Races);\
             CREATE TABLE Other (RaceID INTEGER, FOREIGN KEY (RaceID) REFERENCES Races_Templates (TrackID));\
             {rows}"
        ))
        .unwrap();
        p
    };
    let templates =
        "INSERT INTO Races_Templates VALUES (2, 1, 0, 0, 0, 10.0, 20.0), (3, 5, 0, 0, 0, 10.0, 20.0);";
    let v = make("v.db", templates);
    let s = make("s.db", templates);
    let mut rows = String::from(templates);
    rows.push_str(
        "INSERT INTO Races (SeasonID, Day, TrackID) VALUES (2019, 43000, 2), (2020, 44110, 38), (2024, 45400, 2);",
    );
    for pos in 1..=20 {
        rows.push_str(&format!(
            "INSERT INTO Races_Results VALUES (2020, 2, {pos}); INSERT INTO Races_Results VALUES (2019, 1, {pos});"
        ));
    }
    rows.push_str(
        "INSERT INTO Races_QualifyingResults VALUES (2020, 2, 1), (2019, 1, 1);INSERT INTO Other VALUES (2);",
    );
    let m = make("m.db", &rows);
    let c = Connection::open(&m).unwrap();
    c.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
    c.execute("ATTACH DATABASE ?1 AS s", [s.to_str().unwrap()])
        .unwrap();
    c.execute("ATTACH DATABASE ?1 AS v", [v.to_str().unwrap()])
        .unwrap();
    c
}

fn violations(c: &Connection) -> i64 {
    c.prepare("PRAGMA main.foreign_key_check")
        .unwrap()
        .query_map([], |_| Ok(()))
        .unwrap()
        .count() as i64
}

#[test]
fn a_shift_to_2020_drops_the_results_of_the_race_it_removes() {
    let d = Dir::new("children-2020");
    let c = race_children_fixture(&d);
    delta_table(&c, "Races_Results").unwrap();
    assert_eq!(q(&c, "SELECT count(*) FROM Races_Results WHERE RaceID = 2"), 20);
    races(&c, 2024, 2020, 44928).unwrap();
    assert_eq!(violations(&c), 0);
    assert_eq!(q(&c, "SELECT count(*) FROM Races WHERE TrackID = 38"), 0);
    assert_eq!(q(&c, "SELECT count(*) FROM Races_Results WHERE RaceID = 2"), 0);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Races_QualifyingResults WHERE RaceID = 2"
        ),
        0
    );
    assert_eq!(q(&c, "SELECT count(*) FROM Races_Results WHERE RaceID = 1"), 20);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Races_QualifyingResults WHERE RaceID = 1"
        ),
        1
    );
    assert_eq!(q(&c, "SELECT count(*) FROM Other"), 1);
    assert_eq!(q(&c, "SELECT count(*) FROM Races WHERE SeasonID = 2020"), 2);
}

#[test]
fn a_shift_to_2021_keeps_the_2020_race_and_its_results() {
    let d = Dir::new("children-2021");
    let c = race_children_fixture(&d);
    delta_table(&c, "Races_Results").unwrap();
    races(&c, 2024, 2021, 44928).unwrap();
    assert_eq!(violations(&c), 0);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Races WHERE TrackID = 38 AND SeasonID = 2020"
        ),
        1
    );
    assert_eq!(q(&c, "SELECT count(*) FROM Races_Results WHERE RaceID = 2"), 20);
    assert_eq!(q(&c, "SELECT count(*) FROM Races_QualifyingResults"), 2);
}

#[test]
fn a_template_the_career_left_without_a_week_takes_the_seasons_week() {
    let d = Dir::new("undated-template");
    let c = race_children_fixture(&d);
    c.execute_batch(
        "UPDATE main.Races_Templates SET WeekOfYear = NULL, StartingWeekDay = NULL WHERE TrackID = 3;\
         UPDATE s.Races_Templates SET WeekOfYear = 7, StartingWeekDay = 4 WHERE TrackID = 3;",
    )
    .unwrap();
    races(&c, 2024, 2021, 44928).unwrap();
    assert_eq!(
        q(&c, "SELECT Day FROM Races WHERE SeasonID = 2021 AND TrackID = 3"),
        44928 + 7 * 7 + 4 + 2
    );
    assert_eq!(q(&c, "SELECT count(*) FROM Races WHERE Day IS NULL"), 0);
}

#[test]
fn a_calendar_track_with_no_week_anywhere_is_named_instead_of_failing_on_a_null_day() {
    let d = Dir::new("undated-everywhere");
    let c = race_children_fixture(&d);
    c.execute_batch("UPDATE main.Races_Templates SET WeekOfYear = NULL WHERE TrackID = 3; UPDATE s.Races_Templates SET WeekOfYear = NULL WHERE TrackID = 3;")
        .unwrap();
    let err = races(&c, 2024, 2021, 44928).unwrap_err().to_string();
    assert!(err.contains("tracks 3"), "{err}");
    assert_eq!(q(&c, "SELECT count(*) FROM Races WHERE SeasonID = 2020"), 1);
}

#[test]
fn a_season_with_no_year_before_it_gets_the_rows_the_game_reads_for_the_previous_season() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Seasons (SeasonID INTEGER PRIMARY KEY NOT NULL, PrizePool INTEGER NOT NULL DEFAULT 5);\
         CREATE TABLE Parts_TeamHistory (SeasonID INTEGER NOT NULL, TeamID INTEGER NOT NULL, EngineManufacturer INTEGER NOT NULL, PRIMARY KEY (SeasonID, TeamID));\
         CREATE TABLE Board_TeamRating (TeamID INTEGER NOT NULL, SeasonID INTEGER NOT NULL, PtsFromConstructorResults INTEGER NOT NULL, \
         PtsFromDriverResults INTEGER NOT NULL, PtsFromSeasonsEntered INTEGER NOT NULL, PtsFromChampionshipsWon INTEGER NOT NULL, \
         PtsFromNewTeamHype INTEGER NOT NULL, PRIMARY KEY (TeamID, SeasonID));\
         CREATE TABLE Board_Confidence (Season INTEGER PRIMARY KEY NOT NULL, Confidence INTEGER NOT NULL);\
         CREATE TABLE Races_TeamStandings (SeasonID INTEGER NOT NULL, TeamID INTEGER NOT NULL, Points INTEGER NOT NULL, Position INTEGER NOT NULL, \
         LastPointsChange INTEGER NOT NULL, LastPositionChange INTEGER NOT NULL, RaceFormula INTEGER NOT NULL, PRIMARY KEY (SeasonID, TeamID, RaceFormula));\
         CREATE TABLE Races_DriverStandings (SeasonID INTEGER NOT NULL, DriverID INTEGER NOT NULL, Points INTEGER NOT NULL, Position INTEGER NOT NULL, \
         LastPointsChange INTEGER NOT NULL, LastPositionChange INTEGER NOT NULL, RaceFormula INTEGER NOT NULL, PRIMARY KEY (SeasonID, DriverID, RaceFormula));\
         INSERT INTO Races_TeamStandings VALUES (2020, 1, 0, 2, 0, 0, 1), (2020, 2, 0, 1, 0, 0, 1);\
         INSERT INTO Races_DriverStandings VALUES (2020, 7, 0, 1, 0, 0, 1), (2020, 8, 0, 2, 0, 0, 1), (2020, 9, 0, 3, 0, 0, 2);\
         INSERT INTO Seasons (SeasonID) VALUES (2020);\
         INSERT INTO Parts_TeamHistory VALUES (2020, 1, 1), (2020, 2, 2);\
         INSERT INTO Board_TeamRating VALUES (1, 2020, 654, 59, 25, 101, 0), (2, 2020, 598, 14, 19, 81, 0);\
         INSERT INTO Board_Confidence VALUES (2020, 50);",
    )
    .unwrap();
    previous_season(&c, 2020).unwrap();
    previous_season(&c, 2020).unwrap();
    assert_eq!(q(&c, "SELECT count(*) FROM Seasons WHERE SeasonID = 2019"), 1);
    assert_eq!(
        q(
            &c,
            "SELECT EngineManufacturer FROM Parts_TeamHistory WHERE SeasonID = 2019 AND TeamID = 2"
        ),
        2
    );
    assert_eq!(
        q(&c, "SELECT count(*) FROM Board_TeamRating WHERE SeasonID = 2019"),
        2
    );
    assert_eq!(
        q(&c, "SELECT Confidence FROM Board_Confidence WHERE Season = 2019"),
        50
    );
    assert_eq!(
        q(
            &c,
            "SELECT Position FROM Races_TeamStandings WHERE SeasonID = 2019 AND TeamID = 2"
        ),
        1
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Races_DriverStandings WHERE SeasonID = 2019"
        ),
        3
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Races_TeamStandings WHERE SeasonID = 2020"
        ),
        2
    );
}

#[test]
fn the_boards_season_objectives_follow_the_start_year_when_the_season_data_left_them_on_the_template_year() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Board_SeasonObjectives (TeamID INTEGER NOT NULL, SeasonID INTEGER NOT NULL, TargetPos INTEGER NOT NULL, \
         State INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (TeamID, SeasonID));\
         INSERT INTO Board_SeasonObjectives VALUES (1, 2024, 2, 0), (2, 2024, 4, 0), (3, 2024, 1, 0);",
    )
    .unwrap();
    current_season_objectives(&c, 2026).unwrap();
    current_season_objectives(&c, 2026).unwrap();
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Board_SeasonObjectives WHERE SeasonID = 2026"
        ),
        3
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Board_SeasonObjectives WHERE SeasonID = 2024"
        ),
        0
    );
    assert_eq!(
        q(
            &c,
            "SELECT TargetPos FROM Board_SeasonObjectives WHERE TeamID = 2 AND SeasonID = 2026"
        ),
        4
    );
}

#[test]
fn the_boards_season_objectives_of_a_season_that_already_has_them_are_left_alone() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Board_SeasonObjectives (TeamID INTEGER NOT NULL, SeasonID INTEGER NOT NULL, TargetPos INTEGER NOT NULL, \
         State INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (TeamID, SeasonID));\
         INSERT INTO Board_SeasonObjectives VALUES (1, 2023, 3, 0), (2, 2023, 5, 0);",
    )
    .unwrap();
    current_season_objectives(&c, 2023).unwrap();
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Board_SeasonObjectives WHERE SeasonID = 2023"
        ),
        2
    );
    assert_eq!(
        q(
            &c,
            "SELECT TargetPos FROM Board_SeasonObjectives WHERE TeamID = 2"
        ),
        5
    );
}

#[test]
fn historical_lineup_pairs_the_new_drivers_without_losing_engineer_history() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Staff_GameData (StaffID INTEGER PRIMARY KEY, StaffType INTEGER);
         CREATE TABLE Staff_Contracts (StaffID INTEGER, TeamID INTEGER, PosInTeam INTEGER, ContractType INTEGER);
         CREATE TABLE Staff_RaceEngineerDriverAssignments (
           DriverID INTEGER, RaceEngineerID INTEGER, DaysTogether INTEGER, RelationshipLevel INTEGER,
           IsCurrentAssignment INTEGER, PRIMARY KEY (DriverID, RaceEngineerID));
         INSERT INTO Staff_GameData VALUES (1,0),(2,0),(3,0),(4,0),(5,0),(6,0),(11,2),(12,2),(13,2);
         INSERT INTO Staff_Contracts VALUES (1,6,1,0),(2,6,2,0),(3,6,1,3),(5,6,3,0),
                                           (11,6,1,0),(12,6,2,0),(6,15,1,0),(13,15,1,0);
         INSERT INTO Staff_RaceEngineerDriverAssignments VALUES
           (3,11,400,80,1),(4,12,300,70,1),(1,11,70,40,0),(6,13,20,10,1);",
    )
    .unwrap();
    for _ in 0..2 {
        super::shift::race_engineers(&c).unwrap();
        let mut rows = c
            .prepare("SELECT * FROM Staff_RaceEngineerDriverAssignments ORDER BY DriverID")
            .unwrap();
        let pairs: Vec<[i64; 5]> = rows
            .query_map([], |r| {
                Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?])
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            pairs,
            [
                [1, 11, 70, 40, 1],
                [2, 12, 0, 0, 1],
                [3, 11, 400, 80, 0],
                [4, 12, 300, 70, 0],
                [6, 13, 20, 10, 1],
            ]
        );
    }
}

#[test]
fn the_never_sentinel_in_a_day_column_is_not_shifted() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE T (UnlockDay INTEGER); INSERT INTO T VALUES (100000), (90000), (45354), (45361), (0)",
    )
    .unwrap();
    c.execute_batch(&format!(
        "UPDATE T SET UnlockDay = {}",
        super::shift::day_expr("UnlockDay", 1463, 4)
    ))
    .unwrap();
    let rows: Vec<i64> = c
        .prepare("SELECT UnlockDay FROM T ORDER BY rowid")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(rows[0], 100000);
    assert_eq!(rows[1], 90000);
    assert_eq!(rows[2], 45354 - 1463);
    assert_ne!(rows[3], 45361);
    assert_eq!(rows[4], 0);
    const { assert!(NEVER_DAY > 45657 + 365 * 100) };
}

const CUSTOM: &str = "CREATE TABLE IF NOT EXISTS Custom_Targets (Id INTEGER PRIMARY KEY, Val REAL);\
    CREATE INDEX IF NOT EXISTS Custom_Targets_Val ON Custom_Targets (Val);\
    INSERT OR REPLACE INTO Custom_Targets VALUES (1, 1.5), (2, 2.5);\
    CREATE TABLE IF NOT EXISTS Custom_Log (Note TEXT);\
    DROP TRIGGER IF EXISTS Custom_OnTeam;\
    CREATE TRIGGER Custom_OnTeam AFTER UPDATE OF TeamID ON Player BEGIN INSERT INTO Custom_Log VALUES ('team'); END;";

fn objects(c: &Connection) -> Vec<String> {
    c.prepare("SELECT type || ':' || name FROM main.sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY 1")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

#[test]
fn custom_tables_and_triggers_are_copied_after_the_rewrite_and_not_fired() {
    let main = Connection::open_in_memory().unwrap();
    main.execute_batch("CREATE TABLE Player (TeamID INTEGER); INSERT INTO Player VALUES (1);")
        .unwrap();
    main.execute_batch("ATTACH DATABASE ':memory:' AS s; ATTACH DATABASE ':memory:' AS v;")
        .unwrap();
    main.execute_batch("CREATE TABLE s.Player (TeamID INTEGER); CREATE TABLE v.Player (TeamID INTEGER);")
        .unwrap();
    main.execute_batch(
        "CREATE TABLE s.Custom_Targets (Id INTEGER PRIMARY KEY, Val REAL);\
         CREATE INDEX s.Custom_Targets_Val ON Custom_Targets (Val);\
         INSERT INTO s.Custom_Targets VALUES (1, 1.5), (2, 2.5);\
         CREATE TABLE s.Custom_Log (Note TEXT);\
         CREATE TRIGGER s.Custom_OnTeam AFTER UPDATE OF TeamID ON Player BEGIN INSERT INTO Custom_Log VALUES ('team'); END;",
    )
    .unwrap();
    super::shift::custom_objects(&main).unwrap();
    assert_eq!(q(&main, "SELECT count(*) FROM main.Custom_Targets"), 2);
    assert_eq!(q(&main, "SELECT count(*) FROM main.Custom_Log"), 0);
    assert_eq!(
        q(
            &main,
            "SELECT count(*) FROM main.sqlite_master WHERE type = 'trigger' AND name = 'Custom_OnTeam'"
        ),
        1
    );
    assert_eq!(
        q(
            &main,
            "SELECT count(*) FROM main.sqlite_master WHERE type = 'index' AND name = 'Custom_Targets_Val'"
        ),
        1
    );
    super::shift::custom_objects(&main).unwrap();
    assert_eq!(q(&main, "SELECT count(*) FROM main.Custom_Targets"), 2);
    main.execute_batch("UPDATE Player SET TeamID = 2").unwrap();
    assert_eq!(q(&main, "SELECT count(*) FROM main.Custom_Log"), 1);
}

#[test]
fn the_generated_staff_age_trigger_alone_fires_at_birth_and_every_trigger_stays() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER); INSERT INTO Player_State VALUES (39495, 2008);\
         CREATE TABLE Log (Note TEXT);\
         CREATE TRIGGER S33_Other_OnDay AFTER UPDATE OF Day ON Player_State BEGIN INSERT INTO Log VALUES ('other'); END;",
    )
    .unwrap();
    super::shift::age_at_birth(&c).unwrap();
    assert_eq!(q(&c, "SELECT count(*) FROM Log"), 0);
    c.execute_batch(&format!(
        "CREATE TRIGGER {} AFTER UPDATE OF Day ON Player_State BEGIN INSERT INTO Log VALUES ('age'); END;",
        super::shift::AGE_TRIGGER
    ))
    .unwrap();
    super::shift::age_at_birth(&c).unwrap();
    assert_eq!(q(&c, "SELECT count(*) FROM Log WHERE Note = 'age'"), 1);
    assert_eq!(q(&c, "SELECT count(*) FROM Log WHERE Note = 'other'"), 0);
    assert_eq!(q(&c, "SELECT Day FROM Player_State"), 39495);
    assert_eq!(
        q(&c, "SELECT count(*) FROM sqlite_master WHERE type = 'trigger'"),
        2
    );
    c.execute_batch("UPDATE Player_State SET Day = Day + 1").unwrap();
    assert_eq!(q(&c, "SELECT count(*) FROM Log WHERE Note = 'age'"), 2);
    assert_eq!(q(&c, "SELECT count(*) FROM Log WHERE Note = 'other'"), 1);
}

#[test]
fn a_junior_seasons_own_triggers_run_at_birth_with_or_without_the_age_trigger() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER); INSERT INTO Player_State VALUES (39495, 2008);\
         CREATE TABLE Log (Note TEXT);\
         CREATE TRIGGER S33_Other_OnDay AFTER UPDATE OF Day ON Player_State BEGIN INSERT INTO Log VALUES ('other'); END;\
         CREATE TRIGGER SW_Juniors_Standings_OnDay AFTER UPDATE OF Day ON Player_State BEGIN INSERT INTO Log VALUES ('standings'); END;",
    )
    .unwrap();
    super::shift::age_at_birth(&c).unwrap();
    assert_eq!(q(&c, "SELECT count(*) FROM Log WHERE Note = 'standings'"), 1);
    assert_eq!(q(&c, "SELECT count(*) FROM Log WHERE Note = 'other'"), 0);
    assert_eq!(q(&c, "SELECT Day FROM Player_State"), 39495);
    assert_eq!(
        q(&c, "SELECT count(*) FROM sqlite_master WHERE type = 'trigger'"),
        2
    );
}

#[test]
fn a_season_without_custom_objects_adds_nothing_and_one_with_them_carries_them_to_the_career() {
    let Some(fx) = fixtures() else { return };
    let plain = season("custom-plain", 2020).unwrap();
    let plain_objects = objects(&open(&plain).conn);
    assert!(
        plain_objects
            .iter()
            .all(|o| !o.contains(":Custom_") && !o.starts_with("trigger:S33"))
    );
    let dir = Dir::new("custom-with");
    let season = season_db(&fx, &dir.0, 2020);
    Connection::open(&season).unwrap().execute_batch(CUSTOM).unwrap();
    let volta = std::fs::read(fx.join("volta.db")).unwrap();
    let fresh = saves::read(&fx.join("fresh.sav")).unwrap();
    let (started, _) = rewrite_save(&fresh, &season, &volta, "2026-12-14T00:00:00Z").unwrap();
    let db = Db::open(&started.db).unwrap();
    let with = objects(&db.conn);
    let extra: Vec<&String> = with.iter().filter(|o| !plain_objects.contains(o)).collect();
    assert_eq!(
        extra,
        [
            "index:Custom_Targets_Val",
            "table:Custom_Log",
            "table:Custom_Targets",
            "trigger:Custom_OnTeam"
        ]
    );
    assert_eq!(q(&db.conn, "SELECT count(*) FROM Custom_Targets"), 2);
    assert_eq!(q(&db.conn, "SELECT count(*) FROM Custom_Log"), 0);
    assert_eq!(plain_objects.iter().filter(|o| !with.contains(o)).count(), 0);
}

type TutorialRow = (i64, i64, Option<String>, Option<i64>, i64);

fn tutorial_rows(c: &Connection) -> Vec<TutorialRow> {
    c.prepare("SELECT SequenceID, State, CurrentStep, StaffID, UnlockDay FROM Onboarding_Tutorial_Enum_Sequences ORDER BY 1")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

fn tutorial_db(active: i64, state: i64, step: Option<&str>) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Onboarding_Tutorial_Enum_Sequences (SequenceID INTEGER PRIMARY KEY, Name TEXT, State INTEGER, CurrentStep TEXT, PlayerStepReferenceID INTEGER, PlayerStepType INTEGER, StaffID INTEGER, UnlockDay INTEGER);\
         CREATE TABLE Onboarding_Tutorial_RestrictedActions (TutorialIsActiveSetting INTEGER PRIMARY KEY, BlockDaysAdvancement INTEGER);\
         CREATE TABLE Staff_BasicData (StaffID INTEGER PRIMARY KEY);\
         CREATE TABLE Player_State (Day INTEGER);\
         INSERT INTO Staff_BasicData VALUES (1); INSERT INTO Player_State VALUES (43877);",
    )
    .unwrap();
    c.execute(
        "INSERT INTO Onboarding_Tutorial_Enum_Sequences VALUES (0, 'TM1_Introduction', ?1, ?2, 5, 1, 556, 0)",
        rusqlite::params![state, step],
    )
    .unwrap();
    c.execute_batch(
        "INSERT INTO Onboarding_Tutorial_Enum_Sequences VALUES (1, 'TM2_Emails', 0, NULL, NULL, NULL, NULL, 98537), (2, 'TM4_CarPart', 4, NULL, NULL, NULL, NULL, 0)",
    )
    .unwrap();
    c.execute(
        "INSERT INTO Onboarding_Tutorial_RestrictedActions VALUES (?1, 0)",
        [active],
    )
    .unwrap();
    c
}

#[test]
fn the_tutorial_release_sets_the_experienced_values_and_leaves_other_saves_alone() {
    let stuck = tutorial_db(1, 2, Some("TM1-01"));
    assert!(super::shift::release_tutorial(&stuck, true).unwrap());
    assert_eq!(
        tutorial_rows(&stuck),
        [
            (0, 0, None, Some(1), 0),
            (1, 0, None, None, 43882),
            (2, 0, None, None, 0)
        ]
    );
    assert_eq!(
        q(
            &stuck,
            "SELECT TutorialIsActiveSetting FROM Onboarding_Tutorial_RestrictedActions"
        ),
        0
    );
    assert!(!super::shift::release_tutorial(&stuck, false).unwrap());

    let experienced = tutorial_db(0, 0, None);
    let before = tutorial_rows(&experienced);
    assert!(!super::shift::release_tutorial(&experienced, false).unwrap());
    assert_eq!(tutorial_rows(&experienced), before);

    for state in [0, 1] {
        let not_started = tutorial_db(1, state, None);
        assert!(
            super::shift::release_tutorial(&not_started, true).unwrap(),
            "state {state}"
        );
        assert_eq!(
            tutorial_rows(&not_started),
            [
                (0, 0, None, Some(1), 0),
                (1, 0, None, None, 43882),
                (2, 0, None, None, 0)
            ]
        );
    }
    let off = tutorial_db(0, 1, None);
    assert!(!super::shift::release_tutorial(&off, true).unwrap());
    let done = tutorial_db(1, 3, None);
    assert!(!super::shift::release_tutorial(&done, true).unwrap());

    let second = tutorial_db(1, 2, Some("TM1-02"));
    assert!(super::shift::release_tutorial(&second, true).unwrap());
    assert_eq!(
        tutorial_rows(&second),
        [
            (0, 0, None, Some(1), 0),
            (1, 0, None, None, 43882),
            (2, 0, None, None, 0)
        ]
    );

    let moved_on = tutorial_db(1, 2, Some("TM1-05"));
    let before = tutorial_rows(&moved_on);
    assert!(!super::shift::release_tutorial(&moved_on, true).unwrap());
    assert_eq!(tutorial_rows(&moved_on), before);
    assert!(super::shift::release_tutorial(&moved_on, false).unwrap());
}

#[test]
fn a_default_guidance_start_gets_the_tutorial_released_and_a_stuck_save_is_repaired_once() {
    let Some(fx) = fixtures() else { return };
    let (Some(default), Some(stuck)) = (
        Some(fx.join("default.sav")).filter(|p| p.is_file()),
        Some(fx.join("stuck2020.sav")).filter(|p| p.is_file()),
    ) else {
        return;
    };
    let d = Dir::new("release");
    let season = season_db(&fx, &d.0, 2020);
    let volta = std::fs::read(fx.join("volta.db")).unwrap();
    let started = d.0.join("save1.sav");
    std::fs::copy(&default, &started).unwrap();
    super::start::start(&d.0, &started, &season, &volta).unwrap();
    let db = Db::open(&saves::read(&started).unwrap().db).unwrap();
    assert_eq!(
        q(
            &db.conn,
            "SELECT TutorialIsActiveSetting FROM Onboarding_Tutorial_RestrictedActions"
        ),
        0
    );
    assert!(tutorial_rows(&db.conn).iter().all(|r| r.1 == 0 && r.2.is_none()));

    let path = d.0.join("save2.sav");
    std::fs::copy(&stuck, &path).unwrap();
    let before = std::fs::read(&path).unwrap();
    let r = super::start::release(&d.0, &path, false).unwrap();
    assert!(r.changed);
    assert_eq!(std::fs::read(r.backup.unwrap()).unwrap(), before);
    let after = std::fs::read(&path).unwrap();
    let saved = saves::read(&path).unwrap();
    let db = Db::open(&saved.db).unwrap();
    assert_eq!(
        q(
            &db.conn,
            "SELECT TutorialIsActiveSetting FROM Onboarding_Tutorial_RestrictedActions"
        ),
        0
    );
    assert!(tutorial_rows(&db.conn).iter().all(|r| r.1 == 0 && r.2.is_none()));
    assert_eq!(career_of(&saved).unwrap().year, 2020);
    let again = super::start::release(&d.0, &path, false).unwrap();
    assert!(!again.changed);
    assert_eq!(std::fs::read(&path).unwrap(), after);

    let plain = d.0.join("save3.sav");
    std::fs::copy(fx.join("fresh.sav"), &plain).unwrap();
    let before = std::fs::read(&plain).unwrap();
    assert!(!super::start::release(&d.0, &plain, false).unwrap().changed);
    assert_eq!(std::fs::read(&plain).unwrap(), before);
    assert!(!super::start::release_backup(&plain).exists());
}

#[test]
fn a_start_after_the_career_year_moves_every_day_forward_and_leaves_the_sentinels() {
    let Some(fx) = fixtures() else { return };
    for year in [2025_i64, 2026] {
        if !fx.join(format!("addon-{year}/db.json")).is_file() {
            continue;
        }
        let dir = Dir::new(&format!("forward-{year}"));
        let season = season_db(&fx, &dir.0, year);
        let volta = std::fs::read(fx.join("volta.db")).unwrap();
        let fresh = saves::read(&fx.join("fresh.sav")).unwrap();
        let (started, done) = rewrite_save(&fresh, &season, &volta, "2026-12-14T00:00:00Z").unwrap();
        assert_eq!((done.year, done.base), (year, 2024));
        assert_eq!(done.delta, dates::delta(2024, year));
        assert!(done.delta < 0);
        let db = Db::open(&started.db).unwrap();
        let c = &db.conn;
        assert_eq!(q(c, "SELECT CurrentSeason FROM Player_State"), year);
        let day = q(c, "SELECT Day FROM Player_State");
        assert_eq!(dates::civil(day).0, year);
        assert_eq!(
            (day - dates::week_1_monday(year)).rem_euclid(7),
            (45340 - dates::JAN_1_2024).rem_euclid(7)
        );
        assert!(q(c, &format!("SELECT count(*) FROM Races WHERE SeasonID = {year}")) > 0);
        assert_eq!(
            q(
                c,
                &format!("SELECT count(*) FROM Races WHERE SeasonID > {year} OR SeasonID IN (2024)")
            ),
            0
        );
        assert_eq!(
            q(c, "SELECT count(*) FROM Races WHERE SeasonID < 2024"),
            q(
                &Db::open(&fresh.db).unwrap().conn,
                "SELECT count(*) FROM Races WHERE SeasonID < 2024"
            )
        );
        let first = q(c, &format!("SELECT MIN(Day) FROM Races WHERE SeasonID = {year}"));
        assert_eq!(dates::civil(first).0, year);
        let anchor = Db::open(&fresh.db).unwrap();
        for (t, cols) in DAYS {
            for col in *cols {
                let keep = |db: &rusqlite::Connection| {
                    db.prepare(&format!(
                        "SELECT {col} FROM {t} WHERE {col} < 40000 OR {col} >= {NEVER_DAY} ORDER BY 1"
                    ))
                    .and_then(|mut s| {
                        s.query_map([], |r| r.get::<_, i64>(0))?
                            .collect::<rusqlite::Result<Vec<_>>>()
                    })
                    .unwrap_or_default()
                };
                assert_eq!(keep(&anchor.conn), keep(c), "{t}.{col} kept values moved");
            }
        }
        let pits: Vec<i64> = c
            .prepare("SELECT DISTINCT Day FROM Staff_PitCrew_DevelopmentPlan WHERE Day > 40000 ORDER BY Day")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert!(!pits.is_empty());
        assert!(pits.iter().all(|d| dates::civil(*d).0 >= year));
        assert_eq!(
            q(
                c,
                "SELECT count(*) FROM Seasons_Deadlines WHERE SeasonID <> (SELECT CurrentSeason FROM Player_State)"
            ),
            0
        );
        let w1 = dates::week_1_monday(year);
        let (weeks, first_day, length) = (
            q(c, "SELECT WeeksBeforeFirstRace FROM Seasons_PreSeasonTesting"),
            q(c, "SELECT FirstDayOfWeek FROM Seasons_PreSeasonTesting"),
            q(c, "SELECT Length FROM Seasons_PreSeasonTesting"),
        );
        let race_week = first - (first - w1).rem_euclid(7);
        let start = race_week - 7 * weeks + first_day;
        let deadline = |kind: i64| {
            q(
                c,
                &format!(
                    "SELECT Day FROM Seasons_Deadlines WHERE SeasonID = {year} AND DeadlineType = {kind}"
                ),
            )
        };
        assert_eq!(
            q(c, "SELECT count(*) FROM Seasons_Deadlines"),
            q(
                &Db::open(&fresh.db).unwrap().conn,
                "SELECT count(*) FROM Seasons_Deadlines"
            )
        );
        assert_eq!(deadline(11), start);
        assert_eq!(deadline(12), start + length - 1);
        assert_eq!(deadline(15), start + length - 1);
    }
}

#[test]
fn play_fixes_every_season_save_that_is_still_at_its_first_tutorial_dialog() {
    let Some(fx) = fixtures() else { return };
    let Some(stuck) = Some(fx.join("stuck2020.sav")).filter(|p| p.is_file()) else {
        return;
    };
    let d = Dir::new("release-newest");
    let older = d.0.join("save1.sav");
    let newest = d.0.join("save2.sav");
    std::fs::copy(&stuck, &older).unwrap();
    std::fs::copy(fx.join("fresh.sav"), &newest).unwrap();
    let set = |p: &Path, secs: u64| {
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .unwrap()
    };
    set(&older, 1_000_000);
    set(&newest, 2_000_000);
    let before = std::fs::read(&older).unwrap();
    let said = super::start::release_stuck(&d.0, &d.0, &|| false).unwrap();
    assert!(said.contains("save1") && !said.contains("save2"));
    assert_eq!(
        std::fs::read(super::start::release_backup(&older)).unwrap(),
        before
    );
    assert!(super::start::release_stuck(&d.0, &d.0, &|| false).is_none());
    let plain = std::fs::read(&newest).unwrap();
    assert_eq!(plain, std::fs::read(fx.join("fresh.sav")).unwrap());
}

#[test]
fn rows_left_pointing_at_a_removed_season_go() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "PRAGMA foreign_keys = OFF;\
         CREATE TABLE Seasons (SeasonID INTEGER PRIMARY KEY);\
         CREATE TABLE Record (StaffID INTEGER NOT NULL, SeasonID INTEGER NOT NULL REFERENCES Seasons(SeasonID), TeamID INTEGER NOT NULL);\
         INSERT INTO Seasons VALUES (2021), (2022);\
         INSERT INTO Record VALUES (1, 2021, 3), (2, 2022, 3), (3, 2023, 3), (4, 2024, 3);",
    )
    .unwrap();
    assert_eq!(violations(&c), 2);
    drop_orphans(&c, "Seasons", "SeasonID").unwrap();
    assert_eq!(violations(&c), 0);
    assert_eq!(q(&c, "SELECT count(*) FROM Record"), 2);
}

fn kept(stage: &str, slot: Option<serde_json::Value>, since: Option<i64>, written: i64) -> Kept {
    Kept {
        written,
        pending: Pending {
            career: Some("a/2023".into()),
            team: Some(json!(3)),
            slot,
            stage: Some(stage.into()),
            why: None,
            since,
        },
    }
}

#[test]
fn only_a_start_the_game_left_before_the_season_was_applied_is_settled_and_only_while_it_is_recent() {
    let now = 1_800_000_000;
    let plan = |k: &Kept| settle_plan(k, now);
    let got = plan(&kept(
        "born-quit",
        Some(json!("save4")),
        Some(now - 100),
        now - 50,
    ))
    .unwrap();
    assert_eq!(
        (got.career.as_str(), got.slot.as_str(), got.since),
        ("a/2023", "save4", now - 100)
    );
    for stage in ["born-start", "quit", "start"] {
        assert!(
            plan(&kept(stage, Some(json!("save4")), Some(now - 100), now - 50)).is_some(),
            "{stage}"
        );
    }
    for stage in ["created", "born-load", "born-loaded", "born-failed", "load"] {
        assert!(
            plan(&kept(stage, Some(json!("save4")), Some(now - 100), now - 50)).is_none(),
            "{stage}"
        );
    }
    assert!(
        plan(&kept("born-quit", None, Some(now - 100), now - 50)).is_none(),
        "no slot"
    );
    assert!(
        plan(&kept("born-quit", Some(json!("")), None, now - 50)).is_none(),
        "empty slot"
    );
    assert!(
        plan(&kept("born-quit", Some(json!("save4")), None, now - 7 * 3600)).is_none(),
        "too old"
    );
    let numbered = plan(&kept("born-start", Some(json!(7)), None, now - 50)).unwrap();
    assert_eq!(numbered.slot, "save7");
    assert_eq!(
        numbered.since,
        now - 50 - 900,
        "a start with no since falls back to a little before it was kept"
    );
}

#[test]
fn a_pending_start_is_kept_on_disk_with_its_since_and_cleared_with_the_flow() {
    let d = Dir::new("pending-kept");
    let routes = Career::at(
        &d.0,
        Place {
            saves: Some(d.0.join("saves")),
            volta: None,
        },
    );
    let file = d.0.join(PENDING_FILE);
    let post = |b: &str| routes.handle("pending", "POST", "", b.as_bytes()).unwrap().0;
    assert_eq!(
        post(r#"{"career":"a/2023","team":3,"slot":"save4","stage":"born-quit","since":1700000000}"#),
        200
    );
    let first: Kept = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(first.pending.since, Some(1_700_000_000));
    assert_eq!(
        post(r#"{"career":"a/2023","team":3,"slot":"save4","stage":"born-start","since":null}"#),
        200
    );
    let second: Kept = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        (second.pending.stage.as_deref(), second.pending.since),
        (Some("born-start"), Some(1_700_000_000)),
        "a later stage keeps the since of the first"
    );
    assert_eq!(
        post(r#"{"career":null,"team":null,"slot":null,"stage":null}"#),
        200
    );
    assert!(!file.exists(), "a finished flow leaves nothing to settle");
}

#[test]
fn settling_with_no_build_says_why_and_leaves_nothing_to_settle_again() {
    let d = Dir::new("pending-settle");
    std::fs::create_dir_all(d.0.join("saves")).unwrap();
    let routes = Career::at(
        &d.0,
        Place {
            saves: Some(d.0.join("saves")),
            volta: None,
        },
    );
    assert!(settle_with(&routes).is_empty(), "nothing kept, nothing done");
    let now = crate::time::now_secs();
    let post = format!(r#"{{"career":"a/2023","team":3,"slot":"save4","stage":"born-start","since":{now}}}"#);
    assert_eq!(
        routes.handle("pending", "POST", "", post.as_bytes()).unwrap().0,
        200
    );
    let lines = settle_with(&routes);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("warning: ")
            && lines[0].contains("did not finish")
            && lines[0].contains("save4"),
        "{lines:?}"
    );
    assert!(!d.0.join(PENDING_FILE).exists());
    assert!(settle_with(&routes).is_empty());
}

#[test]
fn a_season_start_the_player_played_past_is_told_as_unfinished_and_the_career_is_a_normal_one() {
    let d = Dir::new("pending-played");
    let saves = d.0.join("saves");
    std::fs::create_dir_all(&saves).unwrap();
    let db = {
        let p = d.0.join("plain.db");
        rusqlite::Connection::open(&p)
            .unwrap()
            .execute_batch("CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY);")
            .unwrap();
        std::fs::read(&p).unwrap()
    };
    std::fs::write(
        saves.join("save17.sav"),
        crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    )
    .unwrap();
    let routes = Career::at(
        &d.0,
        Place {
            saves: Some(saves),
            volta: None,
        },
    );
    let now = crate::time::now_secs();
    let kept = Kept {
        written: now - 1200,
        pending: Pending {
            career: Some("a/2022".into()),
            team: None,
            slot: Some(serde_json::json!("save17")),
            stage: Some("born-start".into()),
            why: None,
            since: Some(now - 1200),
        },
    };
    std::fs::create_dir_all(d.0.join(PENDING_FILE).parent().unwrap()).unwrap();
    crate::write_json(&d.0.join(PENDING_FILE), &kept).unwrap();
    let lines = settle_with(&routes);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("warning: ")
            && lines[0].contains("did not finish")
            && lines[0].contains("save17")
            && lines[0].contains("normal F1 Manager 2024 career"),
        "{lines:?}"
    );
    assert!(!d.0.join(PENDING_FILE).exists());
}

fn validate_fixture() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Races_Tracks (TrackID INTEGER PRIMARY KEY);\
         CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY);\
         CREATE TABLE Races (RaceID INTEGER PRIMARY KEY AUTOINCREMENT, SeasonID INTEGER NOT NULL, Day INTEGER NOT NULL, TrackID INTEGER NOT NULL);\
         CREATE TABLE Races_Results (RaceID INTEGER NOT NULL, Pos INTEGER NOT NULL, FOREIGN KEY (RaceID) REFERENCES Races (RaceID));\
         CREATE TABLE Races_TeamStandings (SeasonID INTEGER NOT NULL, TeamID INTEGER, Points INTEGER);\
         CREATE TABLE Races_DriverStandings (SeasonID INTEGER NOT NULL, DriverID INTEGER, Points INTEGER, Position INTEGER, RaceFormula INTEGER);\
         CREATE TABLE Seasons_Deadlines (SeasonID INTEGER NOT NULL, DeadlineType INTEGER NOT NULL, Day INTEGER NOT NULL);\
         INSERT INTO Races_Tracks VALUES (1), (2), (3), (4);\
         INSERT INTO Teams VALUES (1), (2);",
    )
    .unwrap();
    c
}

#[test]
fn a_season_that_is_sound_gets_no_repair_and_no_note() {
    let c = validate_fixture();
    c.execute_batch(
        "INSERT INTO Races (SeasonID, Day, TrackID) VALUES (2026, 46000, 1), (2026, 46014, 2), (2026, 46028, 3);\
         INSERT INTO Races_TeamStandings VALUES (2026, 1, 0), (2026, 2, 0);\
         INSERT INTO Seasons_Deadlines VALUES (2026, 1, 45900), (2026, 14, 46000);",
    )
    .unwrap();
    assert_eq!(validate(&c, 2026).unwrap(), Vec::<String>::new());
    assert_eq!(q(&c, "SELECT count(*) FROM Races"), 3);
}

#[test]
fn races_on_a_track_without_data_or_on_a_day_another_race_holds_are_dropped_with_their_results_and_named() {
    let c = validate_fixture();
    c.execute_batch(
        "INSERT INTO Races (SeasonID, Day, TrackID) VALUES (2026, 46000, 1), (2026, 46014, 99), (2026, 46021, 2), (2026, 46021, 3), (2026, 46035, 4);\
         INSERT INTO Races_Results VALUES (2, 1), (4, 1), (1, 1);",
    )
    .unwrap();
    let out = validate(&c, 2026).unwrap();
    assert!(
        out.iter().any(|l| l.starts_with("repaired:") && l.contains("99")),
        "{out:?}"
    );
    assert!(
        out.iter()
            .any(|l| l.starts_with("repaired:") && l.contains("46021")),
        "{out:?}"
    );
    assert_eq!(q(&c, "SELECT count(*) FROM Races WHERE SeasonID = 2026"), 3);
    assert_eq!(q(&c, "SELECT count(*) FROM Races WHERE TrackID = 99"), 0);
    assert_eq!(
        q(&c, "SELECT RaceID FROM Races WHERE Day = 46021"),
        3,
        "the first of the doubled days stays"
    );
    assert_eq!(
        q(&c, "SELECT count(*) FROM Races_Results"),
        1,
        "the results of the dropped races go"
    );
    assert_eq!(violations(&c), 0);
}

#[test]
fn a_team_row_for_no_team_goes_and_a_long_gap_or_a_deadline_on_a_race_day_is_noted_only() {
    let c = validate_fixture();
    c.execute_batch(
        "INSERT INTO Races (SeasonID, Day, TrackID) VALUES (2026, 46000, 1), (2026, 46001, 2), (2026, 46040, 3);\
         INSERT INTO Races_TeamStandings VALUES (2026, 1, 5), (2026, 0, 5), (2026, NULL, 5), (2025, 0, 5);\
         INSERT INTO Seasons_Deadlines VALUES (2026, 13, 46040), (2026, 14, 46040);",
    )
    .unwrap();
    let out = validate(&c, 2026).unwrap();
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Races_TeamStandings WHERE SeasonID = 2026"
        ),
        1
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Races_TeamStandings WHERE SeasonID = 2025"
        ),
        1,
        "other seasons are left"
    );
    assert!(
        out.iter()
            .any(|l| l.starts_with("repaired:") && l.contains("Races_TeamStandings")),
        "{out:?}"
    );
    assert!(
        out.iter()
            .any(|l| l.starts_with("note:") && l.contains("39 days pass")),
        "{out:?}"
    );
    assert!(
        out.iter()
            .any(|l| l.starts_with("note:") && l.contains("1 day(s) apart")),
        "{out:?}"
    );
    assert!(
        out.iter().any(|l| l.contains("13@46040")) && !out.iter().any(|l| l.contains("14@46040")),
        "{out:?}"
    );
    assert_eq!(q(&c, "SELECT count(*) FROM Races"), 3, "a note changes nothing");
}

#[test]
fn play_ranks_last_seasons_feeder_standings_that_an_older_save_left_at_position_zero() {
    let Some(fx) = fixtures() else { return };
    let d = Dir::new("feeder-play");
    let path = d.0.join("save1.sav");
    std::fs::copy(fx.join("fresh.sav"), &path).unwrap();
    let mut save = saves::read(&path).unwrap();
    let db = Db::open(&save.db).unwrap();
    let season: i64 = db
        .conn
        .query_row("SELECT CurrentSeason FROM Player_State", [], |r| r.get(0))
        .unwrap();
    db.conn
        .execute_batch(&format!(
            "DELETE FROM Races_DriverStandings WHERE RaceFormula IN (2,3) AND SeasonID = {prev};\
             INSERT INTO Races_DriverStandings (SeasonID, RaceFormula, DriverID, Points, Position) \
             SELECT {prev}, 2, DriverID, 0, 0 FROM Races_DriverStandings WHERE RaceFormula = 2 AND SeasonID = {season};",
            prev = season - 1
        ))
        .ok();
    save.db = db.bytes().unwrap();
    saves::write(&d.0, &path, &save).unwrap();
    let zeroed = |p: &Path| {
        let s = saves::read(p).unwrap();
        let c = Db::open(&s.db).unwrap();
        c.conn
            .query_row(
                &format!("SELECT count(*) FROM Races_DriverStandings WHERE RaceFormula IN (2,3) AND SeasonID = {} AND Position = 0", season - 1),
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
    };
    let before = zeroed(&path);
    assert!(super::start::repair_feeder(&d.0, &path).unwrap() == (before > 0));
    assert_eq!(zeroed(&path), 0);
    assert!(!super::start::repair_feeder(&d.0, &path).unwrap());
}

#[test]
fn rank_feeder_orders_by_points_then_driver_and_leaves_ranked_rows_alone() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Races_DriverStandings(SeasonID INT, RaceFormula INT, DriverID INT, Points INT, Position INT);\
         INSERT INTO Races_DriverStandings VALUES (4,2,10,5,0),(4,2,11,9,0),(4,2,12,5,0),(4,3,20,0,0),(4,1,1,0,0),(3,2,10,0,0),(4,3,21,7,3);",
    )
    .unwrap();
    assert_eq!(super::shift::rank_feeder(&c, 4).unwrap(), 4);
    let pos = |id: i64, f: i64| -> i64 {
        c.query_row(
            "SELECT Position FROM Races_DriverStandings WHERE SeasonID = 4 AND RaceFormula = ?1 AND DriverID = ?2",
            [f, id],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!((pos(11, 2), pos(10, 2), pos(12, 2)), (1, 2, 3));
    assert_eq!(pos(20, 3), 2);
    assert_eq!(pos(21, 3), 3);
    assert_eq!(pos(1, 1), 0);
}

#[test]
fn day_probe_rejects_a_trigger_that_breaks_the_day_under_foreign_keys() {
    let build = |trigger_rows: &str| {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(&format!(
            "CREATE TABLE Player_State(Day INTEGER);INSERT INTO Player_State VALUES (10);\
             CREATE TABLE Drivers(StaffID INTEGER PRIMARY KEY);INSERT INTO Drivers VALUES (1),(2);\
             CREATE TABLE Standings(DriverID INTEGER PRIMARY KEY REFERENCES Drivers(StaffID));\
             CREATE TRIGGER OnDay AFTER UPDATE OF Day ON Player_State BEGIN \
              INSERT OR IGNORE INTO Standings(DriverID) VALUES {trigger_rows}; END;"
        ))
        .unwrap();
        c
    };
    let good = build("(1),(2)");
    super::shift::day_probe(&good).unwrap();
    assert_eq!(
        good.query_row("SELECT Day FROM Player_State", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        10
    );
    let bad = build("(1),(99)");
    let why = super::shift::day_probe(&bad).unwrap_err().to_string();
    assert!(why.contains("day 1"), "{why}");
    assert_eq!(
        bad.query_row("SELECT Day FROM Player_State", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        10
    );
}

#[test]
fn repair_moves_an_engagement_start_off_the_first() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE Player_State (Day INTEGER);
         CREATE TABLE Seasons_Deadlines (SeasonID INTEGER, DeadlineType INTEGER, Day INTEGER);
         INSERT INTO Player_State VALUES (43921);
         INSERT INTO Seasons_Deadlines VALUES (2020, 16, 43922), (2020, 14, 43922), (2020, 16, 43961), (2020, 16, 43900);",
    )
    .unwrap();
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 1);
    let q = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(
        q("SELECT Day FROM Seasons_Deadlines WHERE DeadlineType = 14"),
        43922
    );
    assert_eq!(
        q("SELECT count(*) FROM Seasons_Deadlines WHERE DeadlineType = 16 AND Day = 43924"),
        1
    );
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 0);
}

#[test]
fn repair_unsticks_a_save_already_on_the_first() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE Player_State (Day INTEGER);
         CREATE TABLE Seasons_Deadlines (SeasonID INTEGER, DeadlineType INTEGER, Day INTEGER);
         INSERT INTO Player_State VALUES (43922);
         INSERT INTO Seasons_Deadlines VALUES (2020, 16, 43922), (2020, 14, 43922), (2020, 3, 43927);",
    )
    .unwrap();
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 1);
    let on_today: i64 = conn
        .query_row(
            "SELECT count(*) FROM Seasons_Deadlines WHERE DeadlineType = 16 AND Day = (SELECT Day FROM Player_State)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(on_today, 0);
}

fn recheck_with(
    stock: &[bool],
    prints: &[Option<(u64, u64)>],
    game: Vec<u32>,
) -> (crate::Result<Vec<String>>, usize) {
    use std::cell::{Cell, RefCell};
    let reads = RefCell::new(stock.iter().copied().collect::<std::collections::VecDeque<_>>());
    let seen = RefCell::new(prints.iter().copied().collect::<std::collections::VecDeque<_>>());
    let redone = Cell::new(0usize);
    let mut reverted = || Ok(reads.borrow_mut().pop_front().unwrap_or(false));
    let mut redo = || {
        redone.set(redone.get() + 1);
        Ok(())
    };
    let out = super::start::recheck(
        std::time::Duration::from_millis(1),
        std::time::Duration::from_millis(1),
        super::start::Recheck {
            game: &|| game.clone(),
            reverted: &mut reverted,
            print: &|| seen.borrow_mut().pop_front().unwrap_or(None),
            redo: &mut redo,
        },
    );
    (out, redone.get())
}

#[test]
fn a_save_that_still_holds_the_season_is_left_alone_and_the_game_pid_is_noted() {
    let (out, redone) = recheck_with(&[false], &[], vec![4242]);
    let notes = out.unwrap();
    assert_eq!(redone, 0);
    assert!(notes[0].contains("the game is running (pid 4242)"), "{notes:?}");
    assert!(notes.iter().any(|n| n.contains("still holds the season")));
    let (out, _) = recheck_with(&[false], &[], vec![]);
    assert!(out.unwrap()[0].contains("the game is not running"));
}

#[test]
fn a_save_that_went_back_to_stock_and_stopped_changing_is_rewritten_once() {
    let p = Some((1, 10));
    let (out, redone) = recheck_with(&[true, false], &[p, p], vec![]);
    let notes = out.unwrap();
    assert_eq!(redone, 1);
    assert!(notes.iter().any(|n| n.contains("reverted to the stock career")));
    assert!(notes.iter().any(|n| n.contains("second write held")));
}

#[test]
fn a_save_that_is_still_being_written_is_never_overwritten() {
    let (out, redone) = recheck_with(&[true], &[Some((1, 10)), Some((2, 12))], vec![7]);
    assert_eq!(redone, 0);
    let e = out.unwrap_err().to_string();
    assert!(e.contains("still writing it") && e.contains("pid 7"), "{e}");
}

#[test]
fn a_save_that_reverts_twice_is_reported_after_a_single_retry() {
    let p = Some((1, 10));
    let (out, redone) = recheck_with(&[true, true], &[p, p], vec![]);
    assert_eq!(redone, 1);
    assert!(out.unwrap_err().to_string().contains("twice"));
}

#[test]
fn deadlines_that_shift_onto_one_day_keep_a_single_row() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE Seasons_Deadlines (SeasonID INTEGER, DeadlineType INTEGER, Day INTEGER, UNIQUE (SeasonID, DeadlineType, Day));
         INSERT INTO Seasons_Deadlines VALUES (2024, 13, 45292), (2024, 13, 45294), (2024, 4, 45292), (2024, 16, 45385), (2024, 16, 45383);",
    )
    .unwrap();
    let delta = dates::delta(2024, 2020);
    super::shift::deadlines(&conn, 2020, delta, 4).unwrap();
    let q = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(
        q("SELECT count(*) FROM Seasons_Deadlines WHERE DeadlineType = 13"),
        1
    );
    assert_eq!(
        q("SELECT Day FROM Seasons_Deadlines WHERE DeadlineType = 13"),
        dates::serial(2020, 1, 1)
    );
    assert_eq!(
        q("SELECT count(*) FROM Seasons_Deadlines WHERE DeadlineType = 4"),
        1
    );
    assert!(q("SELECT count(*) FROM Seasons_Deadlines WHERE DeadlineType = 16") >= 1);
}

#[test]
fn testing_deadlines_collapse_a_kind_held_on_two_days() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE Seasons_PreSeasonTesting (PeriodID INTEGER, WeeksBeforeFirstRace INTEGER, FirstDayOfWeek INTEGER, Length INTEGER);
         CREATE TABLE Races (SeasonID INTEGER, Day INTEGER);
         CREATE TABLE Seasons_Deadlines (SeasonID INTEGER, DeadlineType INTEGER, Day INTEGER, UNIQUE (SeasonID, DeadlineType, Day));
         INSERT INTO Seasons_PreSeasonTesting VALUES (1, 1, 3, 3);
         INSERT INTO Races VALUES (2020, 44017);
         INSERT INTO Seasons_Deadlines VALUES (2020, 11, 43900), (2020, 11, 43901), (2020, 12, 43902), (2020, 15, 43902), (2020, 3, 43927);",
    )
    .unwrap();
    super::shift::testing_deadlines(&conn, 2020, dates::week_1_monday(2020)).unwrap();
    let q = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(
        q("SELECT count(*) FROM Seasons_Deadlines WHERE DeadlineType = 11"),
        1
    );
    assert_eq!(
        q("SELECT count(*) FROM Seasons_Deadlines WHERE DeadlineType = 3 AND Day = 43927"),
        1
    );
}

#[test]
fn repair_does_not_collide_with_an_engagement_start_two_days_on() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE Player_State (Day INTEGER);
         CREATE TABLE Seasons_Deadlines (SeasonID INTEGER, DeadlineType INTEGER, Day INTEGER, UNIQUE (SeasonID, DeadlineType, Day));
         INSERT INTO Player_State VALUES (43921);
         INSERT INTO Seasons_Deadlines VALUES (2020, 16, 43922), (2020, 16, 43924);",
    )
    .unwrap();
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 1);
    assert_eq!(deadline_rows(&conn), vec![(2020, 16, 43924)]);
    let n: i64 = conn
        .query_row(
            "SELECT count(*) FROM Seasons_Deadlines WHERE DeadlineType = 16 AND Day = 43924",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
}

fn deadline_rows(conn: &Connection) -> Vec<(i64, i64, i64)> {
    let mut st = conn
        .prepare(
            "SELECT SeasonID, DeadlineType, Day FROM Seasons_Deadlines ORDER BY SeasonID, DeadlineType, Day",
        )
        .unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

const DEADLINES_TABLE: &str = "CREATE TABLE Seasons_Deadlines (SeasonID INTEGER, DeadlineType INTEGER, Day INTEGER, PRIMARY KEY (SeasonID, DeadlineType, Day));";

#[test]
fn a_2024_base_that_collapses_two_type_13_rows_keeps_the_rest() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(&format!(
        "{DEADLINES_TABLE} INSERT INTO Seasons_Deadlines VALUES (2024, 13, 45292), (2024, 13, 45294), (2024, 13, 45295), (2024, 14, 45292);"
    ))
    .unwrap();
    super::shift::deadlines(&conn, 2020, 1463, 4).unwrap();
    assert_eq!(
        deadline_rows(&conn),
        vec![(2020, 13, 43831), (2020, 13, 43832), (2020, 14, 43831)]
    );
}

#[test]
fn a_2026_base_that_collapses_two_type_13_rows_keeps_one() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(&format!(
        "{DEADLINES_TABLE} INSERT INTO Seasons_Deadlines VALUES (2026, 13, 46053), (2026, 13, 46054);"
    ))
    .unwrap();
    super::shift::deadlines(&conn, 2020, 2191, 6).unwrap();
    assert_eq!(deadline_rows(&conn), vec![(2020, 13, 43862)]);
}

#[test]
fn testing_alignment_collapses_a_kind_on_two_days_and_leaves_others() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(&format!(
        "{DEADLINES_TABLE}
         CREATE TABLE Seasons_PreSeasonTesting (PeriodID INTEGER, WeeksBeforeFirstRace INTEGER, FirstDayOfWeek INTEGER, Length INTEGER);
         CREATE TABLE Races (SeasonID INTEGER, Day INTEGER);
         INSERT INTO Seasons_PreSeasonTesting VALUES (1, 1, 2, 3);
         INSERT INTO Races VALUES (2020, 43865);
         INSERT INTO Seasons_Deadlines VALUES (2020, 11, 43850), (2020, 11, 43851), (2020, 12, 43852), (2020, 15, 43852), (2020, 13, 43851), (2019, 11, 43484);"
    ))
    .unwrap();
    super::shift::testing_deadlines(&conn, 2020, 43829).unwrap();
    assert_eq!(
        deadline_rows(&conn),
        vec![
            (2019, 11, 43484),
            (2020, 11, 43859),
            (2020, 12, 43861),
            (2020, 13, 43851),
            (2020, 15, 43861)
        ]
    );
}

#[test]
fn a_2024_base_shifted_to_2026_keeps_one_row_when_two_days_meet() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(&format!(
        "{DEADLINES_TABLE} INSERT INTO Seasons_Deadlines VALUES (2024, 13, 45323), (2024, 13, 45326), (2024, 16, 45385);"
    ))
    .unwrap();
    super::shift::deadlines(&conn, 2026, dates::delta(2024, 2026), -2).unwrap();
    let rows = deadline_rows(&conn);
    assert_eq!(rows.iter().filter(|r| r.1 == 13).count(), 1);
    assert_eq!(rows.iter().filter(|r| r.1 == 16).count(), 1);
    assert!(rows.iter().all(|r| r.0 == 2026));
}

#[test]
fn a_save_the_game_has_not_finished_is_refused_with_the_failing_check_named() {
    let d = Dir::new("incomplete");
    let wait = std::time::Duration::from_millis(30);
    let poll = std::time::Duration::from_millis(5);
    let missing = d.0.join("save1.sav");
    let why = super::start::wait_complete(&missing, wait, poll)
        .unwrap_err()
        .to_string();
    assert!(
        why.contains("save1") && why.contains("still writing") && why.contains("untouched"),
        "{why}"
    );

    let empty = d.0.join("save2.sav");
    std::fs::write(&empty, b"").unwrap();
    let why = super::start::wait_complete(&empty, wait, poll)
        .unwrap_err()
        .to_string();
    assert!(
        why.contains("save2") && why.contains("can't be read yet"),
        "{why}"
    );

    let cut = d.0.join("save3.sav");
    std::fs::write(&cut, b"GVAS\x03\x00\x00\x00truncated").unwrap();
    let why = super::start::wait_complete(&cut, wait, poll)
        .unwrap_err()
        .to_string();
    assert!(
        why.contains("save3") && why.contains("can't be read yet"),
        "{why}"
    );
}

#[test]
fn a_finished_save_passes_and_each_missing_part_is_named() {
    let Some(fx) = fixtures() else { return };
    let d = Dir::new("complete");
    let wait = std::time::Duration::from_millis(30);
    let poll = std::time::Duration::from_millis(5);
    let path = d.0.join("save1.sav");
    std::fs::copy(fx.join("fresh.sav"), &path).unwrap();
    super::start::wait_complete(&path, wait, poll).unwrap();

    let mut save = saves::read(&path).unwrap();
    save.older[0].clear();
    saves::write(&d.0, &path, &save).unwrap();
    let passed = super::start::wait_complete(&path, wait, poll).unwrap();
    assert!(!passed.db.is_empty() && passed.older[0].is_empty());

    let mut save = saves::read(&fx.join("fresh.sav")).unwrap();
    save.db.clear();
    saves::write(&d.0, &path, &save).unwrap();
    let why = super::start::wait_complete(&path, wait, poll)
        .unwrap_err()
        .to_string();
    assert!(why.contains("main career database is empty"), "{why}");

    let mut save = saves::read(&fx.join("fresh.sav")).unwrap();
    let db = Db::open(&save.db).unwrap();
    db.conn.execute_batch("DROP TABLE Player_State").unwrap();
    save.db = db.bytes().unwrap();
    saves::write(&d.0, &path, &save).unwrap();
    let why = super::start::wait_complete(&path, wait, poll)
        .unwrap_err()
        .to_string();
    assert!(why.contains("no Player_State table"), "{why}");
}

#[test]
fn repair_locks_the_player_on_an_engagement_start_day() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE Player_State (Day INTEGER);
         CREATE TABLE Player (TeamID INTEGER);
         CREATE TABLE Sponsorship_EngagementActivities_Locks (TeamID INTEGER PRIMARY KEY);
         CREATE TABLE Seasons_Deadlines (SeasonID INTEGER, DeadlineType INTEGER, Day INTEGER, PRIMARY KEY (SeasonID, DeadlineType, Day));
         INSERT INTO Player_State VALUES (43924);
         INSERT INTO Player VALUES (2);
         INSERT INTO Sponsorship_EngagementActivities_Locks VALUES (1), (3);
         INSERT INTO Seasons_Deadlines VALUES (2020, 16, 43924), (2020, 14, 43922);",
    )
    .unwrap();
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 1);
    let locked: i64 = conn
        .query_row(
            "SELECT count(*) FROM Sponsorship_EngagementActivities_Locks WHERE TeamID = 2",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(locked, 1);
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 0);
    conn.execute_batch("UPDATE Player_State SET Day = 43925; DELETE FROM Sponsorship_EngagementActivities_Locks WHERE TeamID = 2").unwrap();
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 0);
}

fn engagement_save(day: i64, deadline_day: i64) -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(&format!(
        "CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER);
         CREATE TABLE Player (TeamID INTEGER);
         CREATE TABLE Sponsorship_EngagementActivities_Locks (TeamID INTEGER PRIMARY KEY);
         CREATE TABLE Seasons_Deadlines (SeasonID INTEGER, DeadlineType INTEGER, Day INTEGER, PRIMARY KEY (SeasonID, DeadlineType, Day));
         INSERT INTO Player_State VALUES ({day}, 2020);
         INSERT INTO Player VALUES (2);
         INSERT INTO Seasons_Deadlines VALUES (2020, 16, {deadline_day});"
    ))
    .unwrap();
    conn
}

fn engagement_state(conn: &Connection) -> (i64, i64) {
    let day = conn
        .query_row(
            "SELECT Day FROM Seasons_Deadlines WHERE DeadlineType = 16",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let locks = conn
        .query_row(
            "SELECT count(*) FROM Sponsorship_EngagementActivities_Locks WHERE TeamID = 2",
            [],
            |r| r.get(0),
        )
        .unwrap();
    (day, locks)
}

#[test]
fn one_repair_on_the_first_of_april_moves_the_row_and_locks_the_player() {
    let first = dates::serial(2020, 4, 1);
    let conn = engagement_save(first, first);
    assert!(super::shift::repair_engagement(&conn).unwrap() >= 1);
    assert_eq!(engagement_state(&conn), (first + 2, 1));
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 0);
}

#[test]
fn one_repair_on_the_third_of_april_without_a_lock_locks_the_player() {
    let third = dates::serial(2020, 4, 3);
    let conn = engagement_save(third, third);
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 1);
    assert_eq!(engagement_state(&conn), (third, 1));
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 0);
}

fn calendar_db(today: i64, first_race: i64, deadlines: &str) -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(&format!(
        "{DEADLINES_TABLE}
         CREATE TABLE Player_State (CurrentSeason INTEGER, Day INTEGER);
         CREATE TABLE Seasons_PreSeasonTesting (PeriodID INTEGER, WeeksBeforeFirstRace INTEGER, FirstDayOfWeek INTEGER, Length INTEGER);
         CREATE TABLE Races (SeasonID INTEGER, Day INTEGER);
         INSERT INTO Player_State VALUES (2020, {today});
         INSERT INTO Seasons_PreSeasonTesting VALUES (1, 1, 3, 3);
         INSERT INTO Races VALUES (2020, {first_race}), (2020, {first_race} + 14);
         INSERT INTO Seasons_Deadlines VALUES {deadlines};"
    ))
    .unwrap();
    conn
}

fn testing_days_for(first_race: i64) -> (i64, i64) {
    let race_week = first_race - (first_race - dates::week_1_monday(2020)).rem_euclid(7);
    let start = race_week - 7 + 3;
    (start, start + 2)
}

#[test]
fn a_pre_covid_calendar_pulls_testing_and_sponsor_selection_to_march() {
    let first = dates::serial(2020, 3, 15);
    let today = dates::serial(2020, 2, 16);
    let june = dates::serial(2020, 6, 28);
    let conn = calendar_db(
        today,
        first,
        &format!(
            "(2020, 11, {june}), (2020, 12, {}), (2020, 15, {}), (2020, 16, 43924), (2020, 2, 44200), (2020, 3, 43927)",
            june + 2,
            june + 2
        ),
    );
    let (start, end) = testing_days_for(first);
    assert_eq!(super::shift::realign_testing(&conn).unwrap(), 3);
    assert_eq!(
        deadline_rows(&conn),
        vec![
            (2020, 2, 44200),
            (2020, 3, 43927),
            (2020, 11, start),
            (2020, 12, end),
            (2020, 15, end),
            (2020, 16, 43924),
        ]
    );
    assert!(end < first);
    assert_eq!(super::shift::realign_testing(&conn).unwrap(), 0);
}

#[test]
fn realigning_leaves_started_testing_and_missing_kinds_alone() {
    let first = dates::serial(2020, 3, 15);
    let (start, end) = testing_days_for(first);
    let conn = calendar_db(
        end + 1,
        first,
        &format!("(2020, 11, {start}), (2020, 12, {end}), (2020, 15, 44010)"),
    );
    assert_eq!(super::shift::realign_testing(&conn).unwrap(), 0);
    assert_eq!(
        deadline_rows(&conn),
        vec![(2020, 11, start), (2020, 12, end), (2020, 15, 44010)]
    );
    let none = calendar_db(dates::serial(2020, 2, 16), first, "(2020, 3, 43927)");
    assert_eq!(super::shift::realign_testing(&none).unwrap(), 0);
    assert_eq!(deadline_rows(&none), vec![(2020, 3, 43927)]);
}

#[test]
fn a_failing_realign_cannot_stop_the_engagement_repair() {
    let conn = calendar_db(
        dates::serial(2020, 2, 16),
        dates::serial(2020, 3, 15),
        "(2020, 11, 44000), (2020, 16, 43922), (2020, 14, 43922)",
    );
    conn.execute_batch(
        "CREATE TRIGGER boom BEFORE INSERT ON Seasons_Deadlines BEGIN SELECT RAISE(ABORT, 'boom'); END;",
    )
    .unwrap();
    let mut skipped = Vec::new();
    assert_eq!(super::shift::repair_save_noted(&conn, &mut skipped).unwrap(), 1);
    assert_eq!(skipped.len(), 1);
    assert!(
        skipped[0].starts_with("realign:") && skipped[0].contains("boom"),
        "{skipped:?}"
    );
    assert_eq!(
        deadline_rows(&conn),
        vec![(2020, 11, 44000), (2020, 14, 43922), (2020, 16, 43924)]
    );
}

#[test]
fn a_foreign_key_column_is_never_shifted_into_an_id_that_does_not_exist() {
    let d = Dir::new("fkdelta");
    let make = |name: &str, drivers: &str, numbers: &str| {
        let p = d.0.join(name);
        let c = Connection::open(&p).unwrap();
        c.execute_batch(&format!(
            "CREATE TABLE Staff_DriverData (StaffID INTEGER PRIMARY KEY);
             CREATE TABLE Staff_DriverNumbers (Number INTEGER PRIMARY KEY, CurrentHolder INTEGER, FOREIGN KEY (CurrentHolder) REFERENCES Staff_DriverData (StaffID));
             INSERT INTO Staff_DriverData VALUES {drivers};
             INSERT INTO Staff_DriverNumbers VALUES {numbers};"
        ))
        .unwrap();
        p
    };
    let v = make("v.db", "(1), (2), (3)", "(5, 1), (6, 1), (7, 1)");
    let s = make("s.db", "(1), (2), (3), (99)", "(5, 3), (6, 99), (7, 3)");
    let m = make("m.db", "(1), (2), (3), (50)", "(5, 1), (6, 1), (7, 50)");
    let c = Connection::open(&m).unwrap();
    c.execute("ATTACH DATABASE ?1 AS s", [s.to_str().unwrap()])
        .unwrap();
    c.execute("ATTACH DATABASE ?1 AS v", [v.to_str().unwrap()])
        .unwrap();
    delta_table(&c, "Staff_DriverNumbers").unwrap();
    let holders: Vec<(i64, i64)> = c
        .prepare("SELECT Number, CurrentHolder FROM main.Staff_DriverNumbers ORDER BY Number")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(holders, vec![(5, 3), (6, 1), (7, 50)]);
    let bad: i64 = c
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(bad, 0);
}

#[test]
fn foreign_keys_outside_the_allowlist_keep_the_plain_shift() {
    let d = Dir::new("fkscope");
    let make = |name: &str, parents: &str, rows: &str| {
        let p = d.0.join(name);
        let c = Connection::open(&p).unwrap();
        c.execute_batch(&format!(
            "CREATE TABLE Later_Parent (Id INTEGER PRIMARY KEY);
             CREATE TABLE Pair_Parent (A INTEGER, B INTEGER, PRIMARY KEY (A, B));
             CREATE TABLE Early_Child (Id INTEGER PRIMARY KEY, Ref INTEGER, FOREIGN KEY (Ref) REFERENCES Later_Parent (Id));
             CREATE TABLE Pair_Child (Id INTEGER PRIMARY KEY, A INTEGER, B INTEGER, FOREIGN KEY (A, B) REFERENCES Pair_Parent (A, B));
             PRAGMA foreign_keys = OFF;
             INSERT INTO Later_Parent VALUES {parents};
             INSERT INTO Pair_Parent VALUES (1, 1) {};
             {rows}",
            if parents.contains('2') { ", (5, 5)" } else { "" }
        ))
        .unwrap();
        p
    };
    let v = make(
        "v.db",
        "(1)",
        "INSERT INTO Early_Child VALUES (1, 1); INSERT INTO Pair_Child VALUES (1, 1, 1);",
    );
    let s = make(
        "s.db",
        "(1), (2)",
        "INSERT INTO Early_Child VALUES (1, 2); INSERT INTO Pair_Child VALUES (1, 5, 5);",
    );
    let m = make(
        "m.db",
        "(1)",
        "INSERT INTO Early_Child VALUES (1, 1); INSERT INTO Pair_Child VALUES (1, 1, 1);",
    );
    let c = Connection::open(&m).unwrap();
    c.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
    c.execute("ATTACH DATABASE ?1 AS s", [s.to_str().unwrap()])
        .unwrap();
    c.execute("ATTACH DATABASE ?1 AS v", [v.to_str().unwrap()])
        .unwrap();
    delta_table(&c, "Early_Child").unwrap();
    delta_table(&c, "Pair_Child").unwrap();
    let one = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(one("SELECT Ref FROM main.Early_Child"), 2);
    assert_eq!(one("SELECT A * 10 + B FROM main.Pair_Child"), 55);
}

fn powertrain_db(broken: bool) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    stamp(&c, &[("career", super::shift::POWERTRAIN_CAREER.into())]).unwrap();
    c.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY);
         INSERT INTO Teams VALUES (5), (10);
         CREATE TABLE Parts_Designs (DesignID INTEGER PRIMARY KEY, PartType INTEGER NOT NULL, TeamID INTEGER NOT NULL REFERENCES Teams (TeamID));
         CREATE TABLE Parts_Items (ItemID INTEGER PRIMARY KEY, DesignID INTEGER NOT NULL REFERENCES Parts_Designs (DesignID), AssociatedCar INTEGER, LastEquippedCar INTEGER);
         CREATE TABLE Parts_CarLoadout (TeamID INTEGER NOT NULL REFERENCES Teams (TeamID), LoadoutID INTEGER NOT NULL, PartType INTEGER NOT NULL, DesignID INTEGER REFERENCES Parts_Designs (DesignID) ON DELETE SET NULL ON UPDATE CASCADE, ItemID INTEGER REFERENCES Parts_Items (ItemID) ON DELETE SET NULL, PRIMARY KEY (TeamID, LoadoutID, PartType));
         INSERT INTO Parts_Designs VALUES (10, 0, 10), (11, 1, 10), (12, 2, 10), (82, 0, 10), (83, 1, 10), (84, 2, 10);",
    )
    .unwrap();
    if !broken {
        c.execute_batch("UPDATE Parts_Designs SET TeamID = 5 WHERE DesignID >= 82")
            .unwrap();
    }
    for (design, first_item) in [(10, 193), (11, 201), (12, 205), (82, 433), (83, 441), (84, 445)] {
        for car in [1, 2] {
            c.execute(
                "INSERT INTO Parts_Items VALUES (?1, ?2, ?3, ?3)",
                rusqlite::params![first_item + car, design, car],
            )
            .unwrap();
        }
    }
    for car in [1, 2] {
        for part in 0..3 {
            let works = [193, 201, 205][part as usize] + car;
            let customer = [433, 441, 445][part as usize] + car;
            let alpine = match broken {
                true => format!("NULL, {works}"),
                false => format!("{}, {customer}", 82 + part),
            };
            c.execute_batch(&format!(
                "INSERT INTO Parts_CarLoadout VALUES (5, {car}, {part}, {alpine});
                 INSERT INTO Parts_CarLoadout VALUES (10, {car}, {part}, {}, {});",
                if broken { 82 + part } else { 10 + part },
                if broken { customer } else { works },
            ))
            .unwrap();
        }
    }
    c
}

fn loadouts(c: &Connection) -> Vec<(i64, i64, i64, Option<i64>)> {
    c.prepare("SELECT TeamID, LoadoutID, PartType, DesignID FROM Parts_CarLoadout ORDER BY 1, 2, 3")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn a_career_with_the_power_units_swapped_wrong_gets_alpine_and_aston_their_units_back() {
    let c = powertrain_db(true);
    assert!(loadouts(&c).iter().any(|r| r.0 == 5 && r.3.is_none()));
    assert_eq!(super::shift::repair_powertrains(&c).unwrap(), 15);
    let after = loadouts(&c);
    for (team, _, part, design) in &after {
        let expect = if *team == 5 { 82 + part } else { 10 + part };
        assert_eq!(*design, Some(expect), "{after:?}");
    }
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_Designs WHERE DesignID >= 82 AND TeamID = 5"
        ),
        3
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_CarLoadout l JOIN Parts_Items i ON i.ItemID = l.ItemID WHERE i.DesignID <> l.DesignID"
        ),
        0
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_CarLoadout l JOIN Parts_Items i ON i.ItemID = l.ItemID JOIN Parts_Designs d ON d.DesignID = i.DesignID WHERE d.TeamID <> l.TeamID"
        ),
        0
    );
    assert_eq!(
        c.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .query_map([], |_| Ok(()))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(super::shift::repair_powertrains(&c).unwrap(), 0);
}

#[test]
fn a_create_a_team_career_numbers_astons_customer_units_later_and_alpine_still_gets_them() {
    let c = powertrain_db(true);
    c.execute_batch(
        "PRAGMA foreign_keys = OFF;
         UPDATE Parts_Designs SET DesignID = DesignID + 9 WHERE DesignID >= 82;
         UPDATE Parts_Items SET DesignID = DesignID + 9 WHERE DesignID >= 82;
         UPDATE Parts_CarLoadout SET DesignID = DesignID + 9 WHERE DesignID >= 82;
         PRAGMA foreign_keys = ON;
         INSERT INTO Teams VALUES (9);
         INSERT INTO Parts_Designs VALUES (82, 0, 9), (83, 1, 9), (84, 2, 9);",
    )
    .unwrap();
    assert_eq!(super::shift::repair_powertrains(&c).unwrap(), 15);
    for (team, _, part, design) in loadouts(&c) {
        let expect = if team == 5 { 91 + part } else { 10 + part };
        assert_eq!(design, Some(expect));
    }
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_Designs WHERE DesignID < 91 AND TeamID = 9"
        ),
        3
    );
    assert_eq!(super::shift::repair_powertrains(&c).unwrap(), 0);
}

#[test]
fn a_healthy_career_keeps_its_power_units() {
    let c = powertrain_db(false);
    let before = loadouts(&c);
    assert_eq!(super::shift::repair_powertrains(&c).unwrap(), 0);
    assert_eq!(loadouts(&c), before);
    let bare = Connection::open_in_memory().unwrap();
    assert_eq!(super::shift::repair_powertrains(&bare).unwrap(), 0);
}

#[test]
fn a_failing_power_unit_repair_is_reported_and_rolled_back() {
    let c = powertrain_db(true);
    c.execute_batch(
        "CREATE TRIGGER boom BEFORE UPDATE ON Parts_CarLoadout BEGIN SELECT RAISE(ABORT, 'boom'); END;",
    )
    .unwrap();
    let before = loadouts(&c);
    let mut skipped = Vec::new();
    assert_eq!(super::shift::repair_save_noted(&c, &mut skipped).unwrap(), 0);
    assert_eq!(skipped.len(), 1);
    assert!(
        skipped[0].starts_with("powertrains:") && skipped[0].contains("boom"),
        "{skipped:?}"
    );
    assert_eq!(loadouts(&c), before);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_Designs WHERE DesignID >= 82 AND TeamID = 5"
        ),
        0
    );
}

#[test]
fn a_power_unit_repair_keeps_the_unit_already_fitted_and_never_picks_a_spare_over_it() {
    let c = powertrain_db(true);
    c.execute_batch(
        "INSERT INTO Parts_Items VALUES (150, 10, 1, 1);
         UPDATE Parts_CarLoadout SET ItemID = 194 WHERE TeamID = 10 AND LoadoutID = 1 AND PartType = 0;",
    )
    .unwrap();
    assert_eq!(super::shift::repair_powertrains(&c).unwrap(), 15);
    assert_eq!(
        q(
            &c,
            "SELECT ItemID FROM Parts_CarLoadout WHERE TeamID = 10 AND LoadoutID = 1 AND PartType = 0"
        ),
        194
    );
    assert_eq!(
        q(
            &c,
            "SELECT ItemID FROM Parts_CarLoadout WHERE TeamID = 10 AND LoadoutID = 2 AND PartType = 0"
        ),
        195
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_CarLoadout l JOIN Parts_Items i ON i.ItemID = l.ItemID WHERE i.DesignID <> l.DesignID"
        ),
        0
    );
}

#[test]
fn the_repair_report_names_only_the_repairs_that_ran() {
    let c = powertrain_db(true);
    let (mut skipped, mut done) = (Vec::new(), Vec::new());
    super::shift::repair_save_done(&c, &mut skipped, &mut done).unwrap();
    assert_eq!(done, vec![super::shift::POWERTRAINS], "{skipped:?}");
    done.clear();
    super::shift::repair_save_done(&c, &mut skipped, &mut done).unwrap();
    assert!(done.is_empty());
}

#[test]
fn the_power_unit_repair_only_runs_on_the_2026_season_career() {
    for marker in [Some("swofty.f1m-seasons-2025/2025"), Some("stock"), None] {
        let c = powertrain_db(true);
        match marker {
            Some(m) => stamp(&c, &[("career", m.into())]).unwrap(),
            None => c.execute_batch("DROP TABLE Swofty_Career").unwrap(),
        }
        let before = loadouts(&c);
        assert_eq!(super::shift::repair_powertrains(&c).unwrap(), 0, "{marker:?}");
        assert_eq!(loadouts(&c), before);
    }
}

#[test]
fn a_loadout_with_no_matching_unit_is_left_as_it_was_and_reported() {
    let c = powertrain_db(true);
    c.execute_batch("DELETE FROM Parts_Items WHERE DesignID IN (10, 12) AND AssociatedCar = 2")
        .unwrap();
    let mut left = Vec::new();
    super::shift::repair_powertrains_noted(&c, &mut left).unwrap();
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].contains("team 10 car 2 part 0"), "{left:?}");
    assert!(left[0].contains("team 10 car 2 part 2"), "{left:?}");
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_CarLoadout WHERE TeamID = 10 AND LoadoutID = 2 AND DesignID >= 82"
        ),
        2
    );
    assert_eq!(
        q(
            &c,
            "SELECT DesignID FROM Parts_CarLoadout WHERE TeamID = 10 AND LoadoutID = 2 AND PartType = 1"
        ),
        11
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_CarLoadout WHERE TeamID = 10 AND LoadoutID = 1 AND DesignID < 82"
        ),
        3
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_CarLoadout l JOIN Parts_Items i ON i.ItemID = l.ItemID WHERE i.DesignID <> l.DesignID"
        ),
        0
    );
}

fn engagement_facts(conn: &Connection) -> String {
    let mut facts = Vec::new();
    super::shift::repair_engagement_noted(conn, &mut facts).unwrap();
    assert_eq!(facts.len(), 1, "{facts:?}");
    facts.remove(0)
}

#[test]
fn the_engagement_report_says_why_no_lock_was_written_when_the_start_day_is_far_off() {
    let first = dates::serial(2020, 4, 1);
    let conn = engagement_save(first - 2, first);
    let facts = engagement_facts(&conn);
    assert!(
        facts.contains(&format!("day {}", first - 2)) && facts.contains(&format!("type 16 on [{first}]")),
        "{facts}"
    );
    assert!(
        facts.contains(&format!("moved {first} to {}", first + 2)),
        "{facts}"
    );
    assert!(facts.contains("team [2]"), "{facts}");
    assert!(
        facts.contains(&format!(
            "lock not written (not a type-16 day; the next type-16 day {} is 4 days ahead)",
            first + 2
        )),
        "{facts}"
    );
    assert_eq!(engagement_state(&conn), (first + 2, 0));
}

#[test]
fn the_player_is_locked_up_to_three_days_before_a_type_16_day() {
    let first = dates::serial(2020, 4, 1);
    let third = first + 2;
    for today in [first - 1, first, third - 1, third] {
        let conn = engagement_save(today, if today <= first { first } else { third });
        let facts = engagement_facts(&conn);
        assert!(facts.contains("lock inserted"), "{today}: {facts}");
        assert_eq!(engagement_state(&conn), (third, 1), "{today}");
        assert!(engagement_facts(&conn).contains("lock already there"), "{today}");
        assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 0, "{today}");
    }
    let conn = engagement_save(third - 1, third);
    assert!(engagement_facts(&conn).contains("is 1 days ahead"));
    let conn = engagement_save(first - 1, first);
    assert!(
        engagement_facts(&conn).contains(&format!("type-16 day {third} is 3 days ahead")),
        "31 March"
    );
}

#[test]
fn the_engagement_report_says_what_it_did_on_the_start_days_and_when_there_is_nothing_to_do() {
    let first = dates::serial(2020, 4, 1);
    let conn = engagement_save(first, first);
    let facts = engagement_facts(&conn);
    assert!(
        facts.contains(&format!("moved {first} to {}", first + 2))
            && facts.contains(&format!(
                "lock inserted (type-16 day {} is 2 days ahead)",
                first + 2
            )),
        "{facts}"
    );
    let third = first + 2;
    let conn = engagement_save(third, third);
    assert!(engagement_facts(&conn).contains("lock inserted (type-16 today)"));
    assert!(engagement_facts(&conn).contains("lock already there (type-16 today)"));
    assert!(engagement_facts(&conn).contains(&format!("nothing to repair on day {third}")));
    conn.execute_batch("DELETE FROM Seasons_Deadlines").unwrap();
    let facts = engagement_facts(&conn);
    assert!(
        facts.contains("nothing to repair on day")
            && facts.contains("(no type-16 today)")
            && facts.contains("no type-16 day ahead"),
        "{facts}"
    );
}

#[test]
fn the_save_report_carries_the_engagement_facts() {
    let third = dates::serial(2020, 4, 3);
    let conn = engagement_save(third, third);
    let (mut skipped, mut done, mut facts) = (Vec::new(), Vec::new(), Vec::new());
    super::shift::repair_save_facts(&conn, &mut skipped, &mut done, &mut facts).unwrap();
    assert_eq!(done, vec![super::shift::ENGAGEMENT], "{skipped:?}");
    assert!(
        facts.iter().any(|f| f.contains("lock inserted (type-16 today)")),
        "{facts:?}"
    );
}

#[test]
fn nothing_repaired_gives_no_notice_and_a_repair_gives_only_what_was_done() {
    assert_eq!(super::start::repair_notice(&[], &[]), None);
    let notice =
        super::start::repair_notice(&[(super::shift::ENGAGEMENT, vec!["save3".into()])], &[]).unwrap();
    assert!(
        notice.starts_with("Repaired save3:") && !notice.contains("Checked") && !notice.contains("day "),
        "{notice}"
    );
}

#[test]
fn a_locks_table_without_a_key_never_gets_the_player_twice() {
    let third = dates::serial(2020, 4, 3);
    let conn = engagement_save(third, third);
    conn.execute_batch(
        "DROP TABLE Sponsorship_EngagementActivities_Locks;
         CREATE TABLE Sponsorship_EngagementActivities_Locks (TeamID INTEGER);
         INSERT INTO Sponsorship_EngagementActivities_Locks VALUES (1), (3);",
    )
    .unwrap();
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 1);
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 0);
    assert_eq!(
        q(
            &conn,
            "SELECT count(*) FROM Sponsorship_EngagementActivities_Locks WHERE TeamID = 2"
        ),
        1
    );
    assert_eq!(
        q(
            &conn,
            "SELECT count(*) FROM Sponsorship_EngagementActivities_Locks"
        ),
        3
    );
}

#[test]
fn a_player_row_without_a_team_is_skipped_not_fatal() {
    let third = dates::serial(2020, 4, 3);
    let conn = engagement_save(third, third);
    conn.execute_batch("INSERT INTO Player VALUES (NULL)").unwrap();
    assert_eq!(super::shift::repair_engagement(&conn).unwrap(), 1);
    assert_eq!(engagement_state(&conn), (third, 1));
    assert_eq!(
        q(
            &conn,
            "SELECT count(*) FROM Sponsorship_EngagementActivities_Locks"
        ),
        1
    );
}

#[test]
fn a_failing_engagement_repair_is_reported_and_rolled_back_without_stopping_the_others() {
    let first = dates::serial(2020, 4, 1);
    let conn = engagement_save(first, first);
    conn.execute_batch(
        "CREATE TRIGGER boom BEFORE INSERT ON Sponsorship_EngagementActivities_Locks BEGIN SELECT RAISE(ABORT, 'boom'); END;",
    )
    .unwrap();
    let (mut skipped, mut done, mut facts) = (Vec::new(), Vec::new(), Vec::new());
    assert_eq!(
        super::shift::repair_save_facts(&conn, &mut skipped, &mut done, &mut facts).unwrap(),
        0
    );
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    assert!(
        skipped[0].starts_with("engagement:") && skipped[0].contains("boom"),
        "{skipped:?}"
    );
    assert!(done.is_empty() && facts.is_empty(), "{done:?} {facts:?}");
    assert_eq!(engagement_state(&conn), (first, 0));
}

#[test]
fn the_checked_facts_name_the_tutorial_gate_and_the_first_two_sequences() {
    let c = tutorial_db(1, 1, None);
    assert_eq!(
        super::shift::tutorial_fact(&c).unwrap(),
        "tutorial setting 1; TM1_Introduction state 1 step - unlock 0; TM2_Emails state 0 step - unlock 98537"
    );
    let bare = Connection::open_in_memory().unwrap();
    assert!(super::shift::tutorial_fact(&bare).is_none());
}

fn cadillac_db(seats: [(i64, i64); 2], player_team: i64) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    stamp(&c, &[("career", super::shift::POWERTRAIN_CAREER.into())]).unwrap();
    c.execute_batch(
        "CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY);
         INSERT INTO Teams VALUES (2), (7), (32);
         CREATE TABLE Player (TeamID INTEGER);
         CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER);
         INSERT INTO Player_State VALUES (46023, 2026);
         CREATE TABLE Staff_DriverData (StaffID INTEGER PRIMARY KEY);
         INSERT INTO Staff_DriverData VALUES (5), (8), (13), (17);
         CREATE TABLE Staff_Contracts (StaffID INTEGER NOT NULL, ContractType INTEGER NOT NULL DEFAULT 0, TeamID INTEGER NOT NULL, PosInTeam INTEGER NOT NULL, StartDay INTEGER NOT NULL DEFAULT 0, EndSeason INTEGER NOT NULL DEFAULT 0, Salary INTEGER NOT NULL DEFAULT 0, StartingBonus INTEGER NOT NULL DEFAULT 0, RaceBonus INTEGER NOT NULL DEFAULT 0, RaceBonusTargetPos INTEGER NOT NULL DEFAULT 1, BreakoutClause REAL NOT NULL DEFAULT 0.5, AffiliateDualRoleClause INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (StaffID, ContractType, TeamID));
         CREATE TABLE Staff_ContractOffers (StaffID INTEGER, TeamID INTEGER);
         CREATE TABLE Races_DriverStandings (SeasonID INTEGER, DriverID INTEGER, Points INTEGER, Position INTEGER, LastPointsChange INTEGER, LastPositionChange INTEGER, RaceFormula INTEGER, PRIMARY KEY (SeasonID, DriverID, RaceFormula));
         CREATE TABLE Races_TeamStandings (SeasonID INTEGER, TeamID INTEGER, Points INTEGER, Position INTEGER, LastPointsChange INTEGER, LastPositionChange INTEGER, RaceFormula INTEGER, PRIMARY KEY (SeasonID, TeamID, RaceFormula));
         CREATE TABLE Races_TeamPerformance (SeasonID INTEGER, TeamID INTEGER, TrackID INTEGER, Straights REAL, SlowCorners REAL, MediumCorners REAL, FastCorners REAL, PRIMARY KEY (SeasonID, TeamID, TrackID));
         CREATE TABLE Board_Objectives (TeamID INTEGER, Type INTEGER, StartYear INTEGER, TargetEndYear INTEGER, State INTEGER, EndYear INTEGER);
         CREATE TABLE Parts_TeamHistory (SeasonID INTEGER, TeamID INTEGER, EngineManufacturer INTEGER, PRIMARY KEY (SeasonID, TeamID));
         CREATE TABLE Buildings_HQ (BuildingID INTEGER, BuildingType INTEGER, TeamID INTEGER, DegradationValue REAL, BuildingState INTEGER, WorkDone INTEGER, PRIMARY KEY (BuildingType, TeamID));
         CREATE TABLE Custom_Engine_Allocations (teamId INTEGER, engineId INTEGER);
         INSERT INTO Races_TeamStandings VALUES (2026, 2, 0, 1, 0, 0, 1), (2026, 7, 0, 2, 0, 0, 1), (2026, 32, 0, 3, 0, 0, 1);
         INSERT INTO Races_TeamPerformance VALUES (2026, 7, 1, 1.0, 1.0, 1.0, 1.0);
         INSERT INTO Races_DriverStandings VALUES (2026, 5, 0, 1, 0, 0, 1);",
    )
    .unwrap();
    c.execute("INSERT INTO Player VALUES (?1)", [player_team])
        .unwrap();
    for (pos, (driver, team)) in seats.into_iter().enumerate() {
        c.execute(
            "INSERT INTO Staff_Contracts (StaffID, ContractType, TeamID, PosInTeam) VALUES (?1, 0, ?2, ?3)",
            rusqlite::params![driver, team, pos as i64 + 1],
        )
        .unwrap();
        c.execute(
            "INSERT INTO Races_DriverStandings VALUES (2026, ?1, 0, ?2, 0, 0, 1)",
            rusqlite::params![driver, pos as i64 + 2],
        )
        .unwrap();
    }
    c
}

fn cadillac_seats(c: &Connection) -> Vec<(i64, i64)> {
    c.prepare("SELECT StaffID, PosInTeam FROM Staff_Contracts WHERE TeamID = 32 ORDER BY PosInTeam")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn a_career_started_with_ricciardo_in_a_cadillac_seat_gets_bottas_and_perez_back() {
    let c = cadillac_db([(13, 32), (8, 32)], 2);
    assert_eq!(super::shift::repair_cadillac(&c).unwrap(), 1);
    assert_eq!(cadillac_seats(&c), vec![(8, 1), (17, 2)]);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Races_DriverStandings WHERE DriverID = 13"
        ),
        0
    );
    assert_eq!(
        q(
            &c,
            "SELECT Position FROM Races_DriverStandings WHERE DriverID = 8"
        ),
        2
    );
    assert_eq!(
        q(
            &c,
            "SELECT Position FROM Races_DriverStandings WHERE DriverID = 17"
        ),
        3
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Races_DriverStandings WHERE DriverID = 5"
        ),
        1
    );
    assert_eq!(
        q(&c, "SELECT count(*) FROM Board_Objectives WHERE TeamID = 32"),
        1
    );
    assert_eq!(
        q(&c, "SELECT count(*) FROM Parts_TeamHistory WHERE TeamID = 32"),
        2
    );
    assert_eq!(q(&c, "SELECT count(*) FROM Buildings_HQ WHERE TeamID = 32"), 1);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Custom_Engine_Allocations WHERE teamId = 32"
        ),
        1
    );
    assert_eq!(super::shift::repair_cadillac(&c).unwrap(), 0);
    assert_eq!(cadillac_seats(&c), vec![(8, 1), (17, 2)]);
}

#[test]
fn the_cadillac_repair_leaves_a_second_season_driver_market_alone() {
    let c = cadillac_db([(13, 32), (99, 32)], 2);
    c.execute("INSERT INTO Staff_DriverData VALUES (99)", []).unwrap();
    c.execute("UPDATE Player_State SET CurrentSeason = 2027, Day = 46479", [])
        .unwrap();
    c.execute(
        "INSERT INTO Races_DriverStandings VALUES (2027, 13, 4, 6, 0, 0, 1), (2027, 99, 0, 12, 0, 0, 1)",
        [],
    )
    .unwrap();
    assert_eq!(super::shift::repair_cadillac(&c).unwrap(), 0);
    assert_eq!(cadillac_seats(&c), vec![(13, 1), (99, 2)]);
    assert_eq!(
        q(
            &c,
            "SELECT Points FROM Races_DriverStandings WHERE SeasonID = 2027 AND DriverID = 13"
        ),
        4
    );

    let late = cadillac_db([(13, 32), (8, 32)], 2);
    late.execute("UPDATE Player_State SET Day = 46400", []).unwrap();
    assert_eq!(super::shift::repair_cadillac(&late).unwrap(), 0);

    let ahead = cadillac_db([(13, 32), (8, 32)], 2);
    ahead
        .execute(
            "INSERT INTO Races_DriverStandings VALUES (2027, 13, 0, 1, 0, 0, 1)",
            [],
        )
        .unwrap();
    assert_eq!(super::shift::repair_cadillac(&ahead).unwrap(), 0);
}

#[test]
fn a_fresh_2026_career_before_its_first_day_gets_cadillac_into_the_standings() {
    let c = cadillac_db([(13, 32), (99, 2)], 2);
    c.execute("DELETE FROM Races_TeamStandings WHERE TeamID = 32", [])
        .unwrap();
    c.execute("DELETE FROM Staff_Contracts WHERE StaffID = 13", [])
        .unwrap();
    assert_eq!(super::shift::repair_cadillac(&c).unwrap(), 1);
    assert_eq!(cadillac_seats(&c), vec![(8, 1), (17, 2)]);
    assert_eq!(
        q(&c, "SELECT Position FROM Races_TeamStandings WHERE TeamID = 32"),
        3
    );
    assert_eq!(super::shift::repair_cadillac(&c).unwrap(), 0);
}

#[test]
fn the_cadillac_standings_repair_waits_for_a_preseason_save() {
    let raced = cadillac_db([(8, 32), (17, 32)], 2);
    raced
        .execute("DELETE FROM Races_TeamStandings WHERE TeamID = 32", [])
        .unwrap();
    raced
        .execute("UPDATE Races_TeamStandings SET Points = 12 WHERE TeamID = 7", [])
        .unwrap();
    assert_eq!(super::shift::repair_cadillac(&raced).unwrap(), 0);
}

#[test]
fn the_cadillac_repair_runs_inside_the_save_repair_and_is_reported() {
    let c = cadillac_db([(13, 32), (8, 32)], 2);
    let mut skipped = Vec::new();
    let mut done = Vec::new();
    super::shift::repair_save_done(&c, &mut skipped, &mut done).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(done.contains(&super::shift::CADILLAC), "{done:?}");
}

#[test]
fn the_cadillac_repair_leaves_a_manager_of_cadillac_and_a_correct_grid_alone() {
    let managed = cadillac_db([(13, 32), (8, 32)], 32);
    assert_eq!(super::shift::repair_cadillac(&managed).unwrap(), 0);
    assert_eq!(cadillac_seats(&managed), vec![(13, 1), (8, 2)]);

    let right = cadillac_db([(8, 32), (17, 32)], 2);
    assert_eq!(super::shift::repair_cadillac(&right).unwrap(), 0);
    assert_eq!(cadillac_seats(&right), vec![(8, 1), (17, 2)]);
    assert_eq!(q(&right, "SELECT count(*) FROM Board_Objectives"), 0);

    let moved = cadillac_db([(8, 32), (13, 2)], 2);
    assert_eq!(super::shift::repair_cadillac(&moved).unwrap(), 0);

    let bare = Connection::open_in_memory().unwrap();
    assert_eq!(super::shift::repair_cadillac(&bare).unwrap(), 0);

    let other = cadillac_db([(13, 32), (8, 32)], 2);
    stamp(&other, &[("career", "stock".into())]).unwrap();
    assert_eq!(super::shift::repair_cadillac(&other).unwrap(), 0);
}

fn cadillac_gaps_db() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    stamp(&c, &[("career", super::shift::POWERTRAIN_CAREER.into())]).unwrap();
    c.execute_batch(
        "CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY);
         INSERT INTO Teams VALUES (2), (7), (32);
         CREATE TABLE Player_State (CurrentSeason INTEGER, Day INTEGER);
         INSERT INTO Player_State VALUES (2026, 46000);
         CREATE TABLE Races_DriverStandings (SeasonID INTEGER, DriverID INTEGER, Points INTEGER, Position INTEGER, LastPointsChange INTEGER, LastPositionChange INTEGER, RaceFormula INTEGER);
         INSERT INTO Races_DriverStandings VALUES (2026, 1, 0, 1, 0, 0, 1);
         CREATE TABLE Parts_Designs (DesignID INTEGER PRIMARY KEY, TeamID INTEGER, PartType INTEGER);
         INSERT INTO Parts_Designs VALUES (500, 7, 3), (501, 7, 4), (502, 2, 3), (90003, 32, 3), (90004, 32, 4), (90000, 32, 0);
         CREATE TABLE Parts_Designs_StatValues (DesignID INTEGER, PartStat INTEGER, Value REAL DEFAULT 0, UnitValue REAL DEFAULT 0, PRIMARY KEY (DesignID, PartStat));
         INSERT INTO Parts_Designs_StatValues (DesignID, PartStat) VALUES (90003, 3), (90003, 5), (90004, 3);
         CREATE TABLE Parts_Designs_BuildingEffects (DesignID INTEGER, PartStat INTEGER, BuildingType INTEGER, Value REAL, PRIMARY KEY (DesignID, PartStat, BuildingType));
         CREATE TABLE Parts_Designs_StaffEffects (DesignID INTEGER, PartStat INTEGER, StaffType INTEGER, Value REAL, PRIMARY KEY (DesignID, PartStat, StaffType));
         INSERT INTO Parts_Designs_BuildingEffects VALUES (500, 3, 2, 0.5), (500, 5, 2, 0.25), (501, 3, 9, 1.0), (502, 3, 2, 7.0);
         INSERT INTO Parts_Designs_StaffEffects VALUES (500, 3, 1, 0.4), (501, 3, 2, 0.1), (502, 3, 1, 9.0);
         CREATE TABLE Races_PitCrewStandings (SeasonID INTEGER, TeamID INTEGER, Points INTEGER, Position INTEGER, LastPointsChange INTEGER, LastPositionChange INTEGER, RaceFormula INTEGER, PRIMARY KEY (SeasonID, TeamID));
         INSERT INTO Races_PitCrewStandings VALUES (2026, 2, 0, 1, 0, 0, 1), (2026, 7, 0, 2, 0, 0, 1);
         CREATE TABLE Teams_Colours (ColourID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, TeamID INTEGER NOT NULL, Colour INTEGER NOT NULL);
         INSERT INTO Teams_Colours (ColourID, TeamID, Colour) VALUES (3, 2, 1), (4, 7, 2);
         CREATE TABLE Teams_Custom_Livery (LiveryType INTEGER PRIMARY KEY NOT NULL, DecalMaskIndex INTEGER DEFAULT (0), MaskRColorColour1 INTEGER DEFAULT (0), MaskRColorColour2 INTEGER DEFAULT (0), MaskRColorGradientRangeClampX REAL DEFAULT (0), MaskRColorGradientRangeClampY REAL DEFAULT (0), MaskRColorGradient TEXT DEFAULT '', MaskRColorMaterial TEXT DEFAULT '', MaskGColorColour1 INTEGER DEFAULT (0), MaskGColorColour2 INTEGER DEFAULT (0), MaskGColorGradientRangeClampX REAL DEFAULT (0), MaskGColorGradientRangeClampY REAL DEFAULT (0), MaskGColorGradient TEXT DEFAULT '', MaskGColorMaterial TEXT DEFAULT '', MaskBColorColour1 INTEGER DEFAULT (0), MaskBColorColour2 INTEGER DEFAULT (0), MaskBColorGradientRangeClampX REAL DEFAULT (0), MaskBColorGradientRangeClampY REAL DEFAULT (0), MaskBColorGradient TEXT DEFAULT '', MaskBColorMaterial TEXT DEFAULT '', DecalLayout TEXT DEFAULT '');",
    )
    .unwrap();
    c
}

fn cadillac_gaps_state(c: &Connection) -> (i64, i64, i64, i64, i64) {
    (
        q(c, "SELECT count(*) FROM Races_PitCrewStandings WHERE TeamID = 32"),
        q(c, "SELECT count(*) FROM Teams_Colours WHERE TeamID = 32"),
        q(
            c,
            "SELECT count(*) FROM Parts_Designs_BuildingEffects WHERE DesignID IN (90003, 90004)",
        ),
        q(
            c,
            "SELECT count(*) FROM Parts_Designs_StaffEffects WHERE DesignID IN (90003, 90004)",
        ),
        q(c, "SELECT count(*) FROM Races_PitCrewStandings"),
    )
}

#[test]
fn a_2026_save_missing_the_cadillac_rows_gets_exactly_those_rows_once() {
    let c = cadillac_gaps_db();
    assert_eq!(cadillac_gaps_state(&c), (0, 0, 0, 0, 2));
    assert_eq!(super::shift::repair_cadillac_gaps(&c).unwrap(), 1 + 3 + 3 + 2 + 5);
    assert_eq!(cadillac_gaps_state(&c), (1, 3, 3, 2, 3));
    assert_eq!(
        q(
            &c,
            "SELECT Position FROM Races_PitCrewStandings WHERE TeamID = 32"
        ),
        3
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Teams_Colours WHERE TeamID = 32 AND ColourID IN (0, 1, 2)"
        ),
        3
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_Designs_BuildingEffects WHERE DesignID = 90003 AND PartStat = 5 AND Value = 0.25"
        ),
        1
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_Designs_BuildingEffects WHERE DesignID = 90004 AND BuildingType = 9"
        ),
        1
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Parts_Designs_BuildingEffects WHERE Value = 7.0 AND DesignID >= 90000"
        ),
        0
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Teams_Custom_Livery WHERE DecalMaskIndex = 0 AND MaskRColorColour1 = 4279571742"
        ),
        5
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Teams_Custom_Livery WHERE LiveryType = 1 AND DecalLayout = 'DefaultCharacterLayout'"
        ),
        1
    );
    assert_eq!(super::shift::repair_cadillac_gaps(&c).unwrap(), 0);
    assert_eq!(cadillac_gaps_state(&c), (1, 3, 3, 2, 3));
}

#[test]
fn the_cadillac_gaps_repair_leaves_a_complete_save_a_non_2026_save_and_a_bare_db_alone() {
    let done = cadillac_gaps_db();
    super::shift::repair_cadillac_gaps(&done).unwrap();
    let state = cadillac_gaps_state(&done);
    assert_eq!(super::shift::repair_cadillac_gaps(&done).unwrap(), 0);
    assert_eq!(cadillac_gaps_state(&done), state);

    let other = cadillac_gaps_db();
    stamp(&other, &[("career", "stock".into())]).unwrap();
    assert_eq!(super::shift::repair_cadillac_gaps(&other).unwrap(), 0);
    assert_eq!(cadillac_gaps_state(&other), (0, 0, 0, 0, 2));

    let bare = Connection::open_in_memory().unwrap();
    assert_eq!(super::shift::repair_cadillac_gaps(&bare).unwrap(), 0);
}

#[test]
fn the_cadillac_gaps_repair_keeps_rows_the_save_already_has_and_runs_inside_the_save_repair() {
    let c = cadillac_gaps_db();
    c.execute_batch(
        "INSERT INTO Races_PitCrewStandings VALUES (2026, 32, 4, 9, 0, 0, 1);
         INSERT INTO Teams_Colours (TeamID, Colour) VALUES (32, 77);
         INSERT INTO Parts_Designs_BuildingEffects VALUES (90003, 3, 2, 9.5);",
    )
    .unwrap();
    assert_eq!(super::shift::repair_cadillac_gaps(&c).unwrap(), 2 + 2 + 2 + 5);
    assert_eq!(
        q(
            &c,
            "SELECT Position FROM Races_PitCrewStandings WHERE TeamID = 32"
        ),
        9
    );
    assert_eq!(
        q(
            &c,
            "SELECT Colour FROM Teams_Colours WHERE TeamID = 32 ORDER BY ColourID LIMIT 1"
        ),
        77
    );
    assert_eq!(
        q(
            &c,
            "SELECT CAST(Value * 10 AS INTEGER) FROM Parts_Designs_BuildingEffects WHERE DesignID = 90003 AND PartStat = 3 AND BuildingType = 2"
        ),
        95
    );

    let fresh = cadillac_gaps_db();
    let mut skipped = Vec::new();
    let mut done = Vec::new();
    super::shift::repair_save_done(&fresh, &mut skipped, &mut done).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(done.contains(&super::shift::CADILLAC_GAPS), "{done:?}");
}

fn cadillac_gaps_snapshot(c: &Connection) -> Vec<String> {
    let mut rows = Vec::new();
    for t in [
        "Races_PitCrewStandings",
        "Teams_Colours",
        "Teams_Custom_Livery",
        "Parts_Designs_BuildingEffects",
        "Parts_Designs_StaffEffects",
    ] {
        let mut s = c.prepare(&format!("SELECT * FROM {t} ORDER BY 1, 2, 3")).unwrap();
        let n = s.column_count();
        let mut r = s.query([]).unwrap();
        while let Some(row) = r.next().unwrap() {
            let cells: Vec<String> = (0..n).map(|i| format!("{:?}", row.get_ref(i).unwrap())).collect();
            rows.push(format!("{t} {}", cells.join(",")));
        }
    }
    rows
}

#[test]
fn the_cadillac_gaps_repair_runs_in_the_first_season_and_not_a_second_time() {
    let c = cadillac_gaps_db();
    assert!(super::shift::repair_cadillac_gaps(&c).unwrap() > 0);
    let after = cadillac_gaps_snapshot(&c);
    assert_eq!(super::shift::repair_cadillac_gaps(&c).unwrap(), 0);
    assert_eq!(cadillac_gaps_snapshot(&c), after);
}

#[test]
fn the_cadillac_gaps_repair_adds_no_duplicate_rows_to_tables_without_a_primary_key() {
    let c = cadillac_gaps_db();
    c.execute_batch(
        "DROP TABLE Races_PitCrewStandings;
         CREATE TABLE Races_PitCrewStandings (SeasonID INTEGER, TeamID INTEGER, Points INTEGER, Position INTEGER, LastPointsChange INTEGER, LastPositionChange INTEGER, RaceFormula INTEGER);
         INSERT INTO Races_PitCrewStandings VALUES (2026, 2, 0, 1, 0, 0, 1), (2026, 7, 0, 2, 0, 0, 1);
         DROP TABLE Parts_Designs_BuildingEffects;
         CREATE TABLE Parts_Designs_BuildingEffects (DesignID INTEGER, PartStat INTEGER, BuildingType INTEGER, Value REAL);
         INSERT INTO Parts_Designs_BuildingEffects VALUES (500, 3, 2, 0.5), (500, 5, 2, 0.25), (501, 3, 9, 1.0);",
    )
    .unwrap();
    super::shift::repair_cadillac_gaps(&c).unwrap();
    let after = cadillac_gaps_snapshot(&c);
    assert_eq!(super::shift::repair_cadillac_gaps(&c).unwrap(), 0);
    assert_eq!(super::shift::repair_cadillac_gaps(&c).unwrap(), 0);
    assert_eq!(cadillac_gaps_snapshot(&c), after);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Races_PitCrewStandings WHERE TeamID = 32"
        ),
        1
    );
}

#[test]
fn the_cadillac_gaps_repair_does_nothing_in_a_later_season() {
    for (season, day) in [(2027, 46500), (2026, 46388), (2026, 46400)] {
        let c = cadillac_gaps_db();
        c.execute(
            "UPDATE Player_State SET CurrentSeason = ?1, Day = ?2",
            [season, day],
        )
        .unwrap();
        let before = cadillac_gaps_snapshot(&c);
        assert_eq!(
            super::shift::repair_cadillac_gaps(&c).unwrap(),
            0,
            "{season} {day}"
        );
        assert_eq!(cadillac_gaps_snapshot(&c), before);
    }
    let ahead = cadillac_gaps_db();
    ahead
        .execute(
            "INSERT INTO Races_DriverStandings VALUES (2027, 1, 0, 1, 0, 0, 1)",
            [],
        )
        .unwrap();
    let before = cadillac_gaps_snapshot(&ahead);
    assert_eq!(super::shift::repair_cadillac_gaps(&ahead).unwrap(), 0);
    assert_eq!(cadillac_gaps_snapshot(&ahead), before);

    let mut skipped = Vec::new();
    let mut done = Vec::new();
    let later = cadillac_gaps_db();
    later
        .execute("UPDATE Player_State SET CurrentSeason = 2027, Day = 46500", [])
        .unwrap();
    super::shift::repair_save_done(&later, &mut skipped, &mut done).unwrap();
    assert!(!done.contains(&super::shift::CADILLAC_GAPS), "{done:?}");
}

fn feeder_duplicates_db() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    stamp(&c, &[("career", super::shift::POWERTRAIN_CAREER.into())]).unwrap();
    c.execute_batch(
        "CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER);
         INSERT INTO Player_State VALUES (46496, 2027);
         CREATE TABLE Staff_BasicData (StaffID INTEGER PRIMARY KEY, DOB INTEGER);
         CREATE TABLE Staff_GameData (StaffID INTEGER PRIMARY KEY, Retired INTEGER);
         CREATE TABLE Staff_DriverData (StaffID INTEGER PRIMARY KEY, FeederSeriesAssignedCarNumber INTEGER);
         CREATE TABLE Staff_Contracts (StaffID INTEGER NOT NULL, ContractType INTEGER NOT NULL DEFAULT 0, TeamID INTEGER NOT NULL, PosInTeam INTEGER NOT NULL, StartDay INTEGER NOT NULL, EndSeason INTEGER NOT NULL, Salary INTEGER NOT NULL, PRIMARY KEY (StaffID, ContractType, TeamID));
         INSERT INTO Staff_BasicData VALUES (649, 39669), (650, 39394), (300, 36000), (700, 39700), (701, 39600), (702, 39500), (703, 39400), (704, 39300), (705, 39800), (706, 30000), (707, 39900);
         INSERT INTO Staff_GameData VALUES (649, 0), (650, 0), (300, 0), (700, 0), (701, 0), (702, 0), (703, 0), (704, 0), (705, 1), (706, 0), (707, 0);
         INSERT INTO Staff_DriverData SELECT StaffID, NULL FROM Staff_GameData;
         INSERT INTO Staff_Contracts VALUES
           (649, 0, 9, 4, 45340, 2028, 400000),
           (649, 0, 23, 2, 45340, 2026, 100000),
           (649, 0, 14, 2, 46388, 2026, 1942000),
           (649, 0, 15, 1, 46388, 2026, 1942000),
           (649, 0, 16, 1, 46388, 2026, 1942000),
           (650, 0, 23, 3, 45340, 2026, 100000),
           (650, 0, 15, 2, 46388, 2026, 1777000),
           (650, 0, 16, 2, 46388, 2026, 1777000),
           (300, 0, 14, 1, 45340, 2030, 500000),
           (707, 0, 1, 5, 45340, 2030, 500000);",
    )
    .unwrap();
    c
}

fn feeder_duplicates_state(c: &Connection) -> String {
    c.prepare("SELECT TeamID || ':' || PosInTeam || ':' || StaffID || ':' || Salary FROM Staff_Contracts ORDER BY TeamID, PosInTeam, StaffID")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn a_feeder_driver_given_many_roll_contracts_keeps_the_original_and_the_copies_go_to_the_youngest_free_drivers()
 {
    let c = feeder_duplicates_db();
    assert_eq!(super::shift::repair_feeder_duplicates(&c).unwrap(), 5);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM (SELECT StaffID FROM Staff_Contracts WHERE ContractType = 0 AND TeamID BETWEEN 11 AND 31 GROUP BY StaffID HAVING count(*) > 1)"
        ),
        0
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Staff_Contracts WHERE StaffID = 649 AND TeamID IN (9, 23)"
        ),
        2
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Staff_Contracts WHERE StaffID = 650 AND TeamID = 23"
        ),
        1
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Staff_Contracts WHERE TeamID IN (14, 15, 16)"
        ),
        6
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Staff_Contracts c JOIN Staff_DriverData d ON d.StaffID = c.StaffID WHERE c.TeamID IN (14, 15, 16) AND c.StaffID NOT IN (649, 650, 300) AND d.FeederSeriesAssignedCarNumber = c.PosInTeam"
        ),
        5
    );
    assert_eq!(
        q(
            &c,
            "SELECT StaffID FROM Staff_Contracts WHERE TeamID = 14 AND PosInTeam = 2"
        ),
        700
    );
    assert_eq!(
        q(
            &c,
            "SELECT StaffID FROM Staff_Contracts WHERE TeamID = 16 AND PosInTeam = 2"
        ),
        704
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Staff_Contracts WHERE StaffID IN (705, 706, 707) AND TeamID BETWEEN 11 AND 31"
        ),
        0
    );
}

#[test]
fn a_feeder_save_without_duplicates_a_non_2026_save_and_a_bare_db_are_left_alone() {
    let clean = feeder_duplicates_db();
    clean
        .execute_batch("DELETE FROM Staff_Contracts WHERE StartDay = 46388")
        .unwrap();
    let state = feeder_duplicates_state(&clean);
    assert_eq!(super::shift::repair_feeder_duplicates(&clean).unwrap(), 0);
    assert_eq!(feeder_duplicates_state(&clean), state);

    let other = feeder_duplicates_db();
    stamp(&other, &[("career", "stock".into())]).unwrap();
    let state = feeder_duplicates_state(&other);
    assert_eq!(super::shift::repair_feeder_duplicates(&other).unwrap(), 0);
    assert_eq!(feeder_duplicates_state(&other), state);

    let bare = Connection::open_in_memory().unwrap();
    assert_eq!(super::shift::repair_feeder_duplicates(&bare).unwrap(), 0);
}

fn feeder_expired_db() -> Connection {
    let c = feeder_duplicates_db();
    c.execute_batch(
        "UPDATE Player_State SET Day = 46068, CurrentSeason = 2026;
         CREATE TABLE Races (RaceID INTEGER PRIMARY KEY, SeasonID INTEGER, State INTEGER);
         INSERT INTO Races VALUES (1, 2025, 1), (2, 2026, 2), (3, 2026, 0);
         DELETE FROM Staff_Contracts;
         INSERT INTO Staff_GameData VALUES (900, 0);
         INSERT INTO Staff_Contracts VALUES
           (649, 0, 5, 2, 46023, 2026, 1),
           (649, 0, 12, 2, 45340, 2024, 1),
           (700, 0, 12, 2, 46023, 2026, 1),
           (701, 0, 16, 1, 46023, 2027, 1),
           (701, 0, 14, 1, 45340, 2024, 1),
           (702, 0, 14, 1, 46023, 2026, 1),
           (703, 0, 16, 2, 45340, 2024, 1),
           (900, 0, 16, 2, 45340, 2028, 1),
           (704, 0, 9, 1, 45340, 2024, 1),
           (300, 0, 9, 1, 45340, 2028, 1);
         UPDATE Staff_DriverData SET FeederSeriesAssignedCarNumber = 2 WHERE StaffID IN (649, 700, 703);
         UPDATE Staff_DriverData SET FeederSeriesAssignedCarNumber = 1 WHERE StaffID IN (701, 702);",
    )
    .unwrap();
    c
}

#[test]
fn a_feeder_contract_that_ran_out_ends_only_where_another_driver_has_the_seat() {
    let c = feeder_expired_db();
    assert_eq!(super::shift::repair_feeder_expired(&c).unwrap(), 2);
    assert_eq!(
        feeder_duplicates_state(&c),
        "5:2:649:1 9:1:300:1 9:1:704:1 12:2:700:1 14:1:702:1 16:1:701:1 16:2:703:1 16:2:900:1",
        "team 9 is no junior team, and 900 is an engineer, so 703 still is the only driver of that seat"
    );
    let number = |id: i64| -> Option<i64> {
        c.query_row(
            "SELECT FeederSeriesAssignedCarNumber FROM Staff_DriverData WHERE StaffID = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(
        [649, 700, 701, 702, 703].map(number),
        [None, Some(2), Some(1), Some(1), Some(2)]
    );
    assert_eq!(super::shift::repair_feeder_expired(&c).unwrap(), 0);
}

#[test]
fn expired_feeder_contracts_wait_until_the_race_weekend_is_over() {
    let c = feeder_expired_db();
    c.execute("UPDATE Races SET State = 1 WHERE RaceID = 3", [])
        .unwrap();
    let state = feeder_duplicates_state(&c);
    assert_eq!(super::shift::repair_feeder_expired(&c).unwrap(), 0);
    assert_eq!(feeder_duplicates_state(&c), state);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Staff_DriverData WHERE FeederSeriesAssignedCarNumber IS NULL"
        ),
        6
    );

    c.execute("UPDATE Races SET State = 2 WHERE RaceID = 3", [])
        .unwrap();
    assert_eq!(super::shift::repair_feeder_expired(&c).unwrap(), 2);
    assert_ne!(feeder_duplicates_state(&c), state);
}

#[test]
fn a_feeder_seat_that_ran_out_goes_to_no_free_driver() {
    let c = feeder_expired_db();
    let mut done = Vec::new();
    super::shift::repair_save_done(&c, &mut Vec::new(), &mut done).unwrap();
    assert!(done.contains(&super::shift::FEEDER_EXPIRED), "{done:?}");
    assert!(!done.contains(&super::shift::FEEDER_DUPLICATES), "{done:?}");
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Staff_Contracts WHERE StaffID IN (650, 706, 707)"
        ),
        0
    );
}

#[test]
fn feeder_contracts_the_season_rollover_left_and_other_careers_are_left_alone() {
    let rolled = feeder_duplicates_db();
    rolled
        .execute_batch("CREATE TABLE Races (RaceID INTEGER PRIMARY KEY, SeasonID INTEGER, State INTEGER);")
        .unwrap();
    let state = feeder_duplicates_state(&rolled);
    assert_eq!(super::shift::repair_feeder_expired(&rolled).unwrap(), 0);
    assert_eq!(feeder_duplicates_state(&rolled), state);

    let other = feeder_expired_db();
    stamp(&other, &[("career", "stock".into())]).unwrap();
    assert_eq!(super::shift::repair_feeder_expired(&other).unwrap(), 0);

    let bare = Connection::open_in_memory().unwrap();
    assert_eq!(super::shift::repair_feeder_expired(&bare).unwrap(), 0);
}

#[test]
fn the_feeder_duplicates_repair_runs_once_inside_the_save_repair_and_a_second_run_changes_nothing() {
    let c = feeder_duplicates_db();
    let mut skipped = Vec::new();
    let mut done = Vec::new();
    super::shift::repair_save_done(&c, &mut skipped, &mut done).unwrap();
    assert!(done.contains(&super::shift::FEEDER_DUPLICATES), "{done:?}");
    assert!(
        !skipped
            .iter()
            .any(|s| s.starts_with(super::shift::FEEDER_DUPLICATES)),
        "{skipped:?}"
    );
    let state = feeder_duplicates_state(&c);
    let mut again = Vec::new();
    super::shift::repair_save_done(&c, &mut Vec::new(), &mut again).unwrap();
    assert!(!again.contains(&super::shift::FEEDER_DUPLICATES), "{again:?}");
    assert_eq!(feeder_duplicates_state(&c), state);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM temp.sqlite_master WHERE name LIKE 'feeder_%'"
        ),
        0
    );
}

fn feeder_season_db() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    stamp(&c, &[("career", super::shift::POWERTRAIN_CAREER.into())]).unwrap();
    c.execute_batch(
        "CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER);
         INSERT INTO Player_State VALUES (46497, 2027);
         CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY, Formula INTEGER);
         INSERT INTO Teams VALUES (1, 1), (11, 2), (12, 2), (22, 3);
         CREATE TABLE Staff_DriverData (StaffID INTEGER PRIMARY KEY);
         INSERT INTO Staff_DriverData VALUES (5), (10), (11), (12), (13), (20), (21), (22);
         CREATE TABLE Staff_Contracts (StaffID INTEGER NOT NULL, ContractType INTEGER NOT NULL DEFAULT 0, TeamID INTEGER NOT NULL, PosInTeam INTEGER NOT NULL, StartDay INTEGER NOT NULL, EndSeason INTEGER NOT NULL, Salary INTEGER NOT NULL, PRIMARY KEY (StaffID, ContractType, TeamID));
         INSERT INTO Staff_Contracts VALUES
           (5, 0, 1, 1, 46388, 2028, 1), (10, 0, 11, 1, 46388, 2027, 1), (11, 0, 11, 2, 46388, 2027, 1),
           (12, 0, 12, 1, 46388, 2027, 1), (13, 0, 12, 2, 46388, 2027, 1), (90, 0, 11, 3, 46388, 2027, 1),
           (20, 0, 22, 1, 46388, 2027, 1), (21, 0, 22, 2, 46388, 2027, 1), (22, 0, 22, 3, 46388, 2027, 1),
           (13, 1, 11, 1, 46388, 2028, 1);
         CREATE TABLE Races_DriverStandings (SeasonID INTEGER NOT NULL, DriverID INTEGER NOT NULL, Points INTEGER NOT NULL, Position INTEGER NOT NULL, LastPointsChange INTEGER DEFAULT 0, LastPositionChange INTEGER DEFAULT 0, RaceFormula INTEGER DEFAULT (1) NOT NULL, PRIMARY KEY (SeasonID, DriverID, RaceFormula));
         INSERT INTO Races_DriverStandings VALUES
           (2026, 10, 100, 1, 0, 0, 2), (2026, 12, 50, 2, 0, 0, 2), (2026, 20, 30, 1, 0, 0, 3), (2027, 5, 25, 1, 0, 0, 1);
         CREATE TABLE Races_FeatureRaceResults (SeasonID INTEGER, RaceID INTEGER, FinishingPos INTEGER, DriverID INTEGER, RaceFormula INTEGER, ChampionshipPoints REAL);
         INSERT INTO Races_FeatureRaceResults VALUES
           (2027, 148, 1, 10, 2, 25), (2027, 148, 2, 11, 2, 18), (2027, 148, 3, 13, 2, 15), (2027, 148, 1, 20, 3, 10), (2026, 140, 1, 12, 2, 99);
         CREATE TABLE Races_QualifyingResults (SeasonID INTEGER, RaceID INTEGER, DriverID INTEGER, RaceFormula INTEGER, ChampionshipPoints INTEGER);
         INSERT INTO Races_QualifyingResults VALUES
           (2027, 148, 11, 2, 2), (2027, 148, 22, 3, 2), (2027, 148, 10, 2, 0), (2027, 148, 5, 1, 1), (2026, 140, 12, 2, 2);
         CREATE TABLE Races_SprintResults (SeasonID INTEGER, RaceID INTEGER, DriverID INTEGER, RaceFormula INTEGER, ChampionshipPoints REAL);
         INSERT INTO Races_SprintResults VALUES (2027, 148, 12, 2, 10), (2027, 148, 21, 3, 7), (2027, 148, 5, 1, 8);",
    )
    .unwrap();
    c
}

fn feeder_season_state(c: &Connection) -> String {
    c.prepare("SELECT SeasonID || ':' || RaceFormula || ':' || DriverID || ':' || Points || ':' || Position FROM Races_DriverStandings ORDER BY SeasonID, RaceFormula, Position, DriverID")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn a_season_the_rollover_left_without_feeder_standings_gets_them_from_its_results_and_feeder_seats() {
    let c = feeder_season_db();
    assert_eq!(super::shift::repair_feeder_season(&c).unwrap(), 7);
    assert_eq!(
        feeder_season_state(&c),
        "2026:2:10:100:1 2026:2:12:50:2 2026:3:20:30:1 2027:1:5:25:1 \
         2027:2:10:25:1 2027:2:11:20:2 2027:2:13:15:3 2027:2:12:10:4 \
         2027:3:20:10:1 2027:3:21:7:2 2027:3:22:2:3"
    );
    let state = feeder_season_state(&c);
    assert_eq!(super::shift::repair_feeder_season(&c).unwrap(), 0);
    assert_eq!(feeder_season_state(&c), state);
}

#[test]
fn a_season_with_feeder_standings_a_first_season_a_non_2026_save_and_a_bare_db_are_left_alone() {
    let healthy = feeder_season_db();
    healthy
        .execute_batch(
            "INSERT INTO Races_DriverStandings VALUES (2027, 10, 0, 1, 0, 0, 2), (2027, 11, 0, 2, 0, 0, 2), (2027, 13, 0, 3, 0, 0, 2), (2027, 20, 0, 1, 0, 0, 3)",
        )
        .unwrap();
    let state = feeder_season_state(&healthy);
    assert_eq!(super::shift::repair_feeder_season(&healthy).unwrap(), 0);
    assert_eq!(feeder_season_state(&healthy), state);

    let first = feeder_season_db();
    first
        .execute_batch(
            "UPDATE Player_State SET Day = 46100, CurrentSeason = 2026;
             DELETE FROM Races_DriverStandings WHERE SeasonID = 2027;
             UPDATE Races_DriverStandings SET SeasonID = 2025;
             UPDATE Races_FeatureRaceResults SET SeasonID = 2026;
             UPDATE Races_SprintResults SET SeasonID = 2026;",
        )
        .unwrap();
    let state = feeder_season_state(&first);
    assert_eq!(super::shift::repair_feeder_season(&first).unwrap(), 0);
    assert_eq!(feeder_season_state(&first), state);

    let other = feeder_season_db();
    stamp(&other, &[("career", "stock".into())]).unwrap();
    let state = feeder_season_state(&other);
    assert_eq!(super::shift::repair_feeder_season(&other).unwrap(), 0);
    assert_eq!(feeder_season_state(&other), state);
    assert_eq!(
        q(
            &other,
            "SELECT count(*) FROM sqlite_master WHERE type = 'trigger'"
        ),
        0
    );

    let bare = Connection::open_in_memory().unwrap();
    assert_eq!(super::shift::repair_feeder_season(&bare).unwrap(), 0);
}

#[test]
fn a_first_season_2026_career_gets_the_feeder_season_trigger_and_its_rollover_then_fills_the_feeder_standings()
 {
    let c = feeder_season_db();
    c.execute_batch(
        "UPDATE Player_State SET Day = 46100, CurrentSeason = 2026;
         DELETE FROM Races_DriverStandings WHERE SeasonID = 2027;",
    )
    .unwrap();
    let state = feeder_season_state(&c);
    assert_eq!(super::shift::repair_feeder_season(&c).unwrap(), 0);
    assert_eq!(feeder_season_state(&c), state);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM sqlite_master WHERE type = 'trigger' AND name = 'SW_FeederSeasonStandings2_OnDay'"
        ),
        1
    );
    c.execute_batch("UPDATE Player_State SET Day = 46497, CurrentSeason = 2027")
        .unwrap();
    assert_eq!(
        feeder_season_state(&c),
        "2026:2:10:100:1 2026:2:12:50:2 2026:3:20:30:1 \
         2027:2:10:25:1 2027:2:11:20:2 2027:2:13:15:3 2027:2:12:10:4 \
         2027:3:20:10:1 2027:3:21:7:2 2027:3:22:2:3"
    );
    let filled = feeder_season_state(&c);
    c.execute_batch("UPDATE Player_State SET Day = Day + 1").unwrap();
    assert_eq!(feeder_season_state(&c), filled);
    assert_eq!(super::shift::repair_feeder_season(&c).unwrap(), 0);
}

#[test]
fn level_feeder_drivers_are_ranked_on_feature_race_count_back_in_the_repair_and_the_trigger() {
    let level = || {
        let c = feeder_season_db();
        c.execute_batch(
            "DELETE FROM Staff_Contracts WHERE StaffID <> 5;
             DELETE FROM Races_FeatureRaceResults;
             DELETE FROM Races_SprintResults;
             DELETE FROM Races_QualifyingResults;
             INSERT INTO Races_FeatureRaceResults VALUES
               (2027, 148, 3, 10, 2, 15), (2027, 151, 3, 10, 2, 15),
               (2027, 148, 2, 11, 2, 18), (2027, 151, 5, 11, 2, 10),
               (2027, 148, 1, 12, 2, 25), (2027, 151, 11, 12, 2, 0),
               (2027, 148, 4, 13, 2, 12), (2027, 151, 4, 13, 2, 12);
             INSERT INTO Races_SprintResults VALUES
               (2027, 148, 10, 2, 0), (2027, 148, 11, 2, 2), (2027, 148, 13, 2, 6);",
        )
        .unwrap();
        c
    };
    let ranked = |c: &Connection| {
        c.prepare("SELECT DriverID FROM Races_DriverStandings WHERE SeasonID = 2027 AND RaceFormula = 2 ORDER BY Position")
            .unwrap()
            .query_map([], |r| r.get::<_, i64>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>()
    };
    let repaired = level();
    super::shift::repair_feeder_season(&repaired).unwrap();
    let triggered = level();
    triggered
        .execute_batch("UPDATE Player_State SET CurrentSeason = 2026")
        .unwrap();
    super::shift::repair_feeder_season(&triggered).unwrap();
    triggered
        .execute_batch("UPDATE Player_State SET CurrentSeason = 2027, Day = Day + 1")
        .unwrap();
    assert_eq!(ranked(&repaired), [11, 10, 13, 12]);
    assert_eq!(ranked(&triggered), ranked(&repaired));
}

#[test]
fn every_feeder_repair_write_keeps_the_save_as_it_was_just_before_over_an_older_copy() {
    let d = Dir::new("feeder-backup");
    let plain = d.0.join("plain.db");
    feeder_season_db()
        .execute("VACUUM INTO ?1", [plain.to_str().unwrap()])
        .unwrap();
    let db = std::fs::read(&plain).unwrap();
    let path = d.0.join("autosave.sav");
    std::fs::write(
        &path,
        crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    )
    .unwrap();
    let kept = d.0.join("autosave.sav.swofty-pre-feeder");
    std::fs::write(&kept, b"another career's autosave").unwrap();
    let before = std::fs::read(&path).unwrap();
    assert!(super::start::repair_feeder(&d.0, &path).unwrap());
    assert_eq!(std::fs::read(&kept).unwrap(), before);
    let history = saves::backups(&d.0);
    assert_eq!(history.len(), 1);
    assert_eq!(std::fs::read(&history[0]).unwrap(), before);
    assert!(!super::start::repair_feeder(&d.0, &path).unwrap());
    assert_eq!(std::fs::read(&kept).unwrap(), before);
}

#[test]
fn play_writes_the_feeder_season_trigger_into_a_save_that_needs_nothing_else() {
    let d = Dir::new("feeder-trigger-kept");
    let first = feeder_season_db();
    first
        .execute_batch(
            "UPDATE Player_State SET Day = 46100, CurrentSeason = 2026;
             DELETE FROM Races_DriverStandings WHERE SeasonID = 2027;",
        )
        .unwrap();
    let plain = d.0.join("plain.db");
    first
        .execute("VACUUM INTO ?1", [plain.to_str().unwrap()])
        .unwrap();
    let db = std::fs::read(&plain).unwrap();
    let path = d.0.join("autosave.sav");
    std::fs::write(
        &path,
        crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    )
    .unwrap();
    assert!(super::start::repair_feeder(&d.0, &path).unwrap());
    let kept = Db::open(&saves::read(&path).unwrap().db).unwrap();
    assert_eq!(
        q(
            &kept.conn,
            "SELECT count(*) FROM sqlite_master WHERE type = 'trigger' AND name = 'SW_FeederSeasonStandings2_OnDay'"
        ),
        1
    );
    assert!(!super::start::repair_feeder(&d.0, &path).unwrap());
}

fn stuck_feeder_save(d: &Dir) -> PathBuf {
    let plain = d.0.join("plain.db");
    feeder_season_db()
        .execute("VACUUM INTO ?1", [plain.to_str().unwrap()])
        .unwrap();
    let db = std::fs::read(&plain).unwrap();
    let path = d.0.join("autosave.sav");
    std::fs::write(
        &path,
        crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    )
    .unwrap();
    path
}

const RACE_CLAIM: [&str; 3] = ["RaceWeekendInProgress", "SessionInProgress", "WeekendStage"];
const NO_WEEKEND: &str = "CREATE TABLE Save_Weekend (RaceID INTEGER, WeekendStage INTEGER);";
const OPEN_WEEKEND: &str = "CREATE TABLE Save_Weekend (RaceID INTEGER, WeekendStage INTEGER);
     INSERT INTO Save_Weekend VALUES (3, 9);";
const DESCRIPTIONS: [(&str, i32); 3] = [("MetaData", 0), ("m_metadataBackup", 0), ("m_metadataBackup", 1)];

fn claim_a_race(save: &mut saves::Save, on: bool) {
    use crate::games::f1_manager_24::saves::gvas::{Value, build};
    for (meta, index) in DESCRIPTIONS {
        let Some(Value::Struct(fields)) = save.gvas.get_mut(meta, index).map(|p| &mut p.value) else {
            panic!("no {meta} {index}");
        };
        fields.push(build::flag(RACE_CLAIM[0], on));
        fields.push(build::flag(RACE_CLAIM[1], on));
        fields.push(build::prop(RACE_CLAIM[2], Value::Int8(9)));
    }
}

fn claims(save: &saves::Save) -> [bool; 3] {
    DESCRIPTIONS.map(|(meta, index)| {
        let has = RACE_CLAIM.map(|field| save.gvas.get(meta, index).unwrap().field(field).is_some());
        assert!(has == [has[0]; 3], "{meta} {index}: {has:?}");
        has[0]
    })
}

fn with_sql(db: &[u8], sql: &str) -> Vec<u8> {
    let db = Db::open(db).unwrap();
    db.conn.execute_batch(sql).unwrap();
    db.bytes().unwrap()
}

#[test]
fn a_new_season_describes_the_older_copy_it_replaced_like_the_career() {
    use crate::games::f1_manager_24::{career::tests::fixture_db, saves::tests::career_file};
    for (sql, left) in [(NO_WEEKEND, false), (OPEN_WEEKEND, true), ("", true)] {
        let bytes = with_sql(&fixture_db(), sql);
        let mut save = saves::Save::parse(&career_file([&bytes, &bytes, b"oldest"])).unwrap();
        claim_a_race(&mut save, true);
        super::start::refresh(&Db::open(&bytes).unwrap(), &mut save).unwrap();
        let back = saves::Save::parse(&save.to_bytes()).unwrap();
        assert_eq!(claims(&back), [left, left, true], "after `{sql}`");
    }
}

#[test]
fn a_repair_takes_a_race_weekend_only_from_a_description_whose_database_has_none_open() {
    let d = Dir::new("feeder-claim");
    let path = stuck_feeder_save(&d);
    let stuck = saves::read(&path).unwrap();
    let all = [NO_WEEKEND, OPEN_WEEKEND, ""];
    for (on, [main, first, second], left) in [
        (true, all, [false, true, true]),
        (true, [OPEN_WEEKEND, "", NO_WEEKEND], [true, true, false]),
        (true, ["", NO_WEEKEND, OPEN_WEEKEND], [true, false, true]),
        (false, [NO_WEEKEND; 3], [true; 3]),
    ] {
        let mut save = stuck.clone();
        save.db = with_sql(&stuck.db, main);
        save.older = [
            with_sql(&stuck.older[0], first),
            with_sql(&stuck.older[1], second),
        ];
        claim_a_race(&mut save, on);
        std::fs::write(&path, save.to_bytes()).unwrap();
        assert_eq!(claims(&saves::read(&path).unwrap()), [true; 3]);
        assert!(super::start::repair_feeder(&d.0, &path).unwrap());
        let back = saves::read(&path).unwrap();
        assert_eq!(claims(&back), left, "said on: {on}, main `{main}`");
        assert_ne!(back.db, save.db);
        assert_eq!(back.meta().unwrap().day, save.meta().unwrap().day);
    }
}

#[test]
fn no_save_is_repaired_while_the_game_runs() {
    let d = Dir::new("feeder-running");
    let path = stuck_feeder_save(&d);
    let before = std::fs::read(&path).unwrap();
    let (notice, log) = super::start::repair_feeder_all(&d.0, &d.0, &|| true);
    assert_eq!(notice, None);
    assert!(log[0].contains("is running"), "{log:?}");
    assert_eq!(super::start::release_stuck(&d.0, &d.0, &|| true), None);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(saves::backups(&d.0).is_empty());
    assert!(!d.0.join("autosave.sav.swofty-pre-feeder").exists());
    let (notice, _) = super::start::repair_feeder_all(&d.0, &d.0, &|| false);
    assert!(notice.unwrap().contains("autosave"));
    assert_ne!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_save_written_or_a_game_started_during_its_repair_is_left_as_it_is() {
    let d = Dir::new("feeder-raced");
    let path = stuck_feeder_save(&d);
    let (save, held) = saves::read_held(&path).unwrap();
    let mut changed = save.clone();
    changed.db.push(0);
    let sibling = d.0.join("autosave.sav.swofty-pre-feeder");
    for newer_on_call in [1, 2] {
        std::fs::write(&path, &held).unwrap();
        let calls = std::cell::Cell::new(0);
        let write_under_it = || {
            calls.set(calls.get() + 1);
            if calls.get() == newer_on_call {
                std::fs::write(&path, b"the game's newer autosave").unwrap();
            }
            false
        };
        let refused =
            saves::write_repair(&d.0, &path, &changed, &held, &sibling, &write_under_it).unwrap_err();
        assert!(refused.to_string().contains("changed"), "{refused}");
        assert_eq!(std::fs::read(&path).unwrap(), b"the game's newer autosave");
    }
    std::fs::write(&path, &held).unwrap();
    let calls = std::cell::Cell::new(0);
    let starts_late = || {
        calls.set(calls.get() + 1);
        calls.get() == 2
    };
    let refused = saves::write_repair(&d.0, &path, &changed, &held, &sibling, &starts_late).unwrap_err();
    assert!(refused.to_string().contains("is running"), "{refused}");
    assert_eq!(std::fs::read(&path).unwrap(), held);
    assert!(
        std::fs::read_dir(&d.0).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("swofty-tmp"))
    );
}

#[test]
fn an_older_feeder_trigger_is_replaced_and_a_newer_one_is_kept() {
    let triggers = |c: &Connection| {
        c.prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>()
    };
    let with = |name: &str| {
        let c = feeder_season_db();
        c.execute_batch(&format!(
            "CREATE TRIGGER {name} AFTER UPDATE OF Day ON Player_State BEGIN SELECT 1; END;"
        ))
        .unwrap();
        c
    };
    let older = with("SW_FeederSeasonStandings_OnDay");
    assert!(
        super::shift::repair_save_facts(&older, &mut Vec::new(), &mut Vec::new(), &mut Vec::new()).unwrap()
            > 0
    );
    assert_eq!(triggers(&older), ["SW_FeederSeasonStandings2_OnDay"]);
    let newer = with("SW_FeederSeasonStandings3_OnDay");
    super::shift::repair_feeder_season(&newer).unwrap();
    assert_eq!(triggers(&newer), ["SW_FeederSeasonStandings3_OnDay"]);
}

#[test]
fn a_rolled_back_feeder_season_repair_does_not_say_it_added_the_trigger() {
    let c = feeder_season_db();
    c.execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON Races_DriverStandings BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    )
    .unwrap();
    let (mut skipped, mut facts) = (Vec::new(), Vec::new());
    super::shift::repair_save_facts(&c, &mut skipped, &mut Vec::new(), &mut facts).unwrap();
    assert!(
        skipped.iter().any(|s| s.starts_with(super::shift::FEEDER_SEASON)),
        "{skipped:?}"
    );
    assert!(
        !facts.iter().any(|f| f.starts_with(super::shift::FEEDER_SEASON)),
        "{facts:?}"
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM sqlite_master WHERE name = 'SW_FeederSeasonStandings2_OnDay'"
        ),
        0
    );
}

#[test]
fn a_career_a_session_put_into_a_slot_is_repaired_and_the_autosave_is_left_as_it_is() {
    let d = Dir::new("feeder-placed");
    let autosave = stuck_feeder_save(&d);
    let stuck = std::fs::read(&autosave).unwrap();
    let slot = d.0.join("save3.sav");
    std::fs::write(&slot, &stuck).unwrap();
    let (notice, _, _) = super::start::repair_slots(&d.0, &d.0, &|| false);
    assert!(notice.unwrap().contains("save3"));
    assert_eq!(std::fs::read(&autosave).unwrap(), stuck);
    let placed = Db::open(&saves::read(&slot).unwrap().db).unwrap();
    assert_eq!(
        q(
            &placed.conn,
            "SELECT count(*) FROM Races_DriverStandings WHERE SeasonID = 2027 AND RaceFormula IN (2, 3)"
        ),
        7
    );
}

#[test]
fn a_feeder_formula_missing_a_driver_who_raced_is_filled_and_ranked_again() {
    let partly = || {
        let c = feeder_season_db();
        c.execute_batch(
            "INSERT INTO Races_DriverStandings VALUES (2027, 12, 10, 1, 0, 0, 2), (2027, 20, 10, 1, 0, 0, 3), (2027, 21, 7, 2, 0, 0, 3);",
        )
        .unwrap();
        c
    };
    let filled = "2026:2:10:100:1 2026:2:12:50:2 2026:3:20:30:1 2027:1:5:25:1 \
                  2027:2:10:25:1 2027:2:11:20:2 2027:2:13:15:3 2027:2:12:10:4 \
                  2027:3:20:10:1 2027:3:21:7:2";
    let repaired = partly();
    assert_eq!(super::shift::repair_feeder_season(&repaired).unwrap(), 3);
    assert_eq!(feeder_season_state(&repaired), filled);
    assert_eq!(super::shift::repair_feeder_season(&repaired).unwrap(), 0);
    let triggered = partly();
    triggered
        .execute_batch("UPDATE Player_State SET CurrentSeason = 2026")
        .unwrap();
    super::shift::repair_feeder_season(&triggered).unwrap();
    triggered
        .execute_batch("UPDATE Player_State SET CurrentSeason = 2027, Day = Day + 1")
        .unwrap();
    assert_eq!(feeder_season_state(&triggered), filled);
}

#[test]
fn the_feeder_season_repair_runs_inside_the_save_repair_and_a_second_run_changes_nothing() {
    let c = feeder_season_db();
    let mut skipped = Vec::new();
    let mut done = Vec::new();
    super::shift::repair_save_done(&c, &mut skipped, &mut done).unwrap();
    assert!(done.contains(&super::shift::FEEDER_SEASON), "{done:?}");
    assert!(
        !skipped.iter().any(|s| s.starts_with(super::shift::FEEDER_SEASON)),
        "{skipped:?}"
    );
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM Races_DriverStandings WHERE SeasonID = 2027 AND RaceFormula IN (2, 3)"
        ),
        7
    );
    let state = feeder_season_state(&c);
    let mut again = Vec::new();
    super::shift::repair_save_done(&c, &mut Vec::new(), &mut again).unwrap();
    assert!(!again.contains(&super::shift::FEEDER_SEASON), "{again:?}");
    assert_eq!(feeder_season_state(&c), state);
    let fresh = feeder_season_db();
    let mut facts = Vec::new();
    super::shift::repair_save_facts(&fresh, &mut Vec::new(), &mut Vec::new(), &mut facts).unwrap();
    assert_eq!(
        facts
            .iter()
            .filter(|f| f.starts_with(super::shift::FEEDER_SEASON))
            .count(),
        1,
        "{facts:?}"
    );
    let mut later = Vec::new();
    super::shift::repair_save_facts(&fresh, &mut Vec::new(), &mut Vec::new(), &mut later).unwrap();
    assert!(
        !later.iter().any(|f| f.starts_with(super::shift::FEEDER_SEASON)),
        "{later:?}"
    );
}

const CUSTOM_TEAM_SQL: &str = "
    UPDATE Player SET TeamID = 32, CustomTeamEnabled = 1, CustomTeamLogoBase64 = 'TEAMLOGO', CustomTeamCarLiveryBase64 = 'TEAMLIVERY';
    UPDATE Teams SET TeamName = 'Test Racing', TeamNameLocKey = '[TeamName_F1_CustomTeam]' WHERE TeamID = 32;
    UPDATE Teams_Colours SET Colour = 4278190335 WHERE TeamID = 32 AND ColourID = (SELECT min(ColourID) FROM Teams_Colours WHERE TeamID = 32);
    INSERT OR IGNORE INTO Races_TeamStandings (SeasonID, TeamID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula)
      VALUES (2024, 32, 0, 11, 0, 0, 1);
";

struct Custom {
    season: Season,
    taken: i64,
    free: i64,
}

fn custom_team_career(tag: &str, year: i64) -> Option<Custom> {
    let fx = fixtures()?;
    let dir = Dir::new(tag);
    let season = season_db(&fx, &dir.0, year);
    let volta = std::fs::read(fx.join("volta.db")).unwrap();
    let mut fresh = saves::read(&fx.join("fresh.sav")).unwrap();
    let db = Db::open(&fresh.db).unwrap();
    db.conn
        .execute("ATTACH DATABASE ?1 AS s", [season.to_str().unwrap()])
        .unwrap();
    let pick = |sql: &str| q(&db.conn, sql);
    let taken = pick(
        "SELECT m.StaffID FROM main.Staff_Contracts m JOIN s.Staff_Contracts s ON s.StaffID = m.StaffID AND s.ContractType = 0 \
         WHERE m.ContractType = 0 AND m.TeamID BETWEEN 1 AND 10 AND m.PosInTeam IN (1, 2) \
         AND s.TeamID BETWEEN 1 AND 10 AND s.PosInTeam IN (1, 2) AND s.TeamID <> m.TeamID ORDER BY m.StaffID LIMIT 1",
    );
    let free = pick(
        "SELECT StaffID FROM main.Staff_DriverData WHERE HasSuperLicense = 1 AND StaffID NOT IN (SELECT StaffID FROM main.Staff_Contracts WHERE ContractType = 0) \
         AND StaffID NOT IN (SELECT StaffID FROM s.Staff_Contracts WHERE ContractType = 0) ORDER BY StaffID DESC LIMIT 1",
    );
    let spare = pick(
        "SELECT StaffID FROM main.Staff_DriverData WHERE HasSuperLicense = 1 AND StaffID NOT IN (SELECT StaffID FROM main.Staff_Contracts WHERE ContractType = 0) \
         AND StaffID NOT IN (SELECT StaffID FROM s.Staff_Contracts WHERE ContractType = 0) AND StaffID <> (SELECT max(StaffID) FROM main.Staff_DriverData WHERE HasSuperLicense = 1 AND StaffID NOT IN (SELECT StaffID FROM main.Staff_Contracts WHERE ContractType = 0) AND StaffID NOT IN (SELECT StaffID FROM s.Staff_Contracts WHERE ContractType = 0)) ORDER BY StaffID DESC LIMIT 1",
    );
    let seat = db
        .conn
        .query_row(
            "SELECT TeamID, PosInTeam FROM main.Staff_Contracts WHERE StaffID = ?1 AND ContractType = 0",
            [taken],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .unwrap();
    db.conn.execute_batch("DETACH DATABASE s").unwrap();
    assert!(taken > 0 && free > 0 && spare > 0 && taken != free);
    db.conn.execute_batch(CUSTOM_TEAM_SQL).unwrap();
    db.conn
        .execute_batch(&format!(
            "UPDATE Staff_Contracts SET StaffID = {spare} WHERE StaffID = {taken} AND ContractType = 0 AND TeamID = {} AND PosInTeam = {}",
            seat.0, seat.1
        ))
        .unwrap();
    for (pos, staff) in [(1, taken), (2, free)] {
        db.conn
            .execute_batch(&format!(
                "INSERT INTO Staff_Contracts (StaffID, ContractType, TeamID, PosInTeam, StartDay, EndSeason, Salary, StartingBonus, RaceBonus, RaceBonusTargetPos, BreakoutClause, AffiliateDualRoleClause) \
                 VALUES ({staff}, 0, 32, {pos}, 45340, 2026, 5000000, 0, 0, 1, 0.5, 0);\
                 INSERT OR IGNORE INTO Races_DriverStandings (SeasonID, DriverID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula) VALUES (2024, {staff}, 0, {}, 0, 0, 1)",
                20 + pos
            ))
            .unwrap();
    }
    fresh.db = db.bytes().unwrap();
    fresh.older[0] = fresh.db.clone();
    let (started, done) = rewrite_save(&fresh, &season, &volta, "2026-12-20T00:00:00Z").unwrap();
    Some(Custom {
        season: Season {
            _dir: dir,
            fx,
            season,
            fresh,
            started,
            done,
        },
        taken,
        free,
    })
}

#[test]
fn a_create_a_team_career_keeps_its_team_and_takes_the_2021_season_for_everyone_else() {
    let Some(c) = custom_team_career("cat-2021", 2021) else {
        return;
    };
    let db = open(&c.season);
    let conn = &db.conn;
    assert!(c.season.done.custom_team);
    assert_eq!(q(conn, "SELECT CurrentSeason FROM Player_State"), 2021);
    assert_eq!(q(conn, "SELECT TeamID FROM Player"), 32);
    assert_eq!(q(conn, "SELECT CustomTeamEnabled FROM Player"), 1);
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Player WHERE CustomTeamLogoBase64 = 'TEAMLOGO' AND CustomTeamCarLiveryBase64 = 'TEAMLIVERY'"
        ),
        1
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Teams WHERE TeamID = 32 AND TeamName = 'Test Racing' AND IsCustomTeam = 1"
        ),
        1
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Teams_Colours WHERE TeamID = 32 AND Colour = 4278190335"
        ),
        1
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM (SELECT * FROM f.Buildings_HQ WHERE TeamID = 32 EXCEPT SELECT * FROM main.Buildings_HQ WHERE TeamID = 32)"
        ),
        0
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM (SELECT * FROM f.Parts_CarLoadout WHERE TeamID = 32 EXCEPT SELECT * FROM main.Parts_CarLoadout WHERE TeamID = 32)"
        ),
        0
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM (SELECT * FROM s.Teams WHERE TeamID BETWEEN 1 AND 10 EXCEPT SELECT * FROM main.Teams)"
        ),
        0
    );
    assert_eq!(
        q(
            conn,
            &format!(
                "SELECT count(*) FROM Staff_Contracts WHERE TeamID = 32 AND ContractType = 0 AND StaffID IN ({}, {})",
                c.taken, c.free
            )
        ),
        2
    );
    assert_eq!(
        q(
            conn,
            &format!(
                "SELECT count(*) FROM Staff_Contracts WHERE StaffID = {} AND ContractType = 0",
                c.taken
            )
        ),
        1
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Staff_Contracts k JOIN Staff_DriverData d USING (StaffID) WHERE k.ContractType = 0 AND k.PosInTeam IN (1, 2) AND (k.TeamID BETWEEN 1 AND 10 OR k.TeamID = 32) AND d.AssignedCarNumber <> k.PosInTeam"
        ),
        0,
        "every race driver is in the car slot of his seat"
    );
    for team in 1..=10 {
        assert_eq!(
            q(
                conn,
                &format!(
                    "SELECT count(DISTINCT PosInTeam) FROM Staff_Contracts k JOIN Staff_GameData g USING (StaffID) WHERE k.TeamID = {team} AND k.ContractType = 0 AND g.StaffType = 0 AND k.PosInTeam IN (1, 2)"
                )
            ),
            2,
            "team {team} has two race seats"
        );
    }
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Races_TeamStandings WHERE SeasonID = 2021 AND RaceFormula = 1"
        ),
        11
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(DISTINCT Position) FROM Races_TeamStandings WHERE SeasonID = 2021 AND RaceFormula = 1"
        ),
        11
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Races_TeamStandings WHERE SeasonID = 2024"
        ),
        0
    );
    assert_eq!(
        q(
            conn,
            &format!(
                "SELECT count(*) FROM Races_DriverStandings WHERE SeasonID = 2021 AND RaceFormula = 1 AND DriverID IN ({}, {})",
                c.taken, c.free
            )
        ),
        2
    );
    assert_eq!(
        q(
            conn,
            "SELECT EngineManufacturer FROM Parts_TeamHistory WHERE TeamID = 32 AND SeasonID = 2021"
        ),
        q(
            conn,
            "SELECT EngineManufacturer FROM f.Parts_TeamHistory WHERE TeamID = 32 AND SeasonID = 2024"
        )
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Parts_TeamHistory WHERE TeamID = 32 AND SeasonID > 2021"
        ),
        0
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Board_SeasonObjectives WHERE TeamID = 32 AND SeasonID = 2021"
        ),
        1
    );
    assert_eq!(
        q(
            conn,
            "SELECT min(EndSeason) FROM Staff_Contracts WHERE TeamID = 32"
        ),
        2023
    );
    assert_eq!(
        q(
            conn,
            "SELECT CAST(Value AS INTEGER) FROM Swofty_Career WHERE Key = 'custom_team'"
        ),
        1
    );
    assert_eq!(q(conn, "SELECT count(*) FROM pragma_foreign_key_check"), 0);
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM pragma_integrity_check WHERE integrity_check <> 'ok'"
        ),
        0
    );
}

#[test]
fn a_create_a_team_career_in_2026_has_no_cadillac_and_frees_its_drivers() {
    let Some(c) = custom_team_career("cat-2026", 2026) else {
        return;
    };
    let db = open(&c.season);
    let conn = &db.conn;
    assert_eq!(q(conn, "SELECT CurrentSeason FROM Player_State"), 2026);
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Teams WHERE TeamID = 32 AND TeamName = 'Test Racing' AND IsCustomTeam = 1"
        ),
        1
    );
    assert_eq!(
        q(conn, "SELECT count(*) FROM Teams WHERE TeamName LIKE 'Cadillac%'"),
        0
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Staff_Contracts WHERE StaffID IN (8, 17) AND TeamID = 32"
        ),
        0
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Staff_Contracts WHERE StaffID IN (8, 17) AND ContractType = 0 AND TeamID NOT BETWEEN 1 AND 10"
        ),
        0
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Staff_Contracts WHERE TeamID = 32 AND ContractType = 0 AND PosInTeam IN (1, 2)"
        ),
        2
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Parts_Designs WHERE TeamID = 32 AND DesignID > (SELECT max(DesignID) FROM f.Parts_Designs)"
        ),
        0
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM (SELECT * FROM f.Buildings_HQ WHERE TeamID = 32 EXCEPT SELECT * FROM main.Buildings_HQ WHERE TeamID = 32)"
        ),
        0
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Races_TeamStandings WHERE SeasonID = 2026 AND RaceFormula = 1"
        ),
        11
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Staff_Contracts k JOIN Staff_DriverData d USING (StaffID) WHERE k.ContractType = 0 AND k.PosInTeam IN (1, 2) AND (k.TeamID BETWEEN 1 AND 10 OR k.TeamID = 32) AND d.AssignedCarNumber <> k.PosInTeam"
        ),
        0,
        "every race driver is in the car slot of his seat"
    );
    for team in 1..=10 {
        assert_eq!(
            q(
                conn,
                &format!(
                    "SELECT count(DISTINCT PosInTeam) FROM Staff_Contracts k JOIN Staff_GameData g USING (StaffID) WHERE k.TeamID = {team} AND k.ContractType = 0 AND g.StaffType = 0 AND k.PosInTeam IN (1, 2)"
                )
            ),
            2,
            "team {team} has two race seats"
        );
    }
    assert_eq!(
        q(
            conn,
            "SELECT Fired FROM Custom_S33_TriggerState WHERE TriggerName = 'SAVE_INIT_COMPLETE'"
        ),
        1
    );
    assert_eq!(q(conn, "SELECT count(*) FROM pragma_foreign_key_check"), 0);
}

#[test]
fn a_career_with_one_of_the_ten_stock_teams_still_gets_cadillac_on_team_32_in_2026_and_no_custom_team_marker()
{
    let Some(s) = season("not-cat-2026", 2026) else {
        return;
    };
    let db = open(&s);
    let conn = &db.conn;
    assert!(!s.done.custom_team);
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Teams WHERE TeamID = 32 AND TeamName LIKE 'Cadillac%'"
        ),
        1
    );
    assert_eq!(
        q(
            conn,
            "SELECT count(*) FROM Swofty_Career WHERE Key = 'custom_team'"
        ),
        0
    );
    assert_eq!(
        q(conn, "SELECT count(*) FROM Player WHERE CustomTeamEnabled = 1"),
        0
    );
}

#[test]
fn a_start_in_any_year_2008_to_2019_moves_every_day_back_keeps_the_calendar_anchors_and_the_sentinels() {
    let Some(fx) = fixtures().filter(|fx| fx.join("volta.db").is_file()) else {
        eprintln!(
            "SKIPPED, NOT COVERED: seasons-fixtures/volta.db is missing, so the 2008-2019 shift checks did not run"
        );
        return;
    };
    let mut proven = 0;
    for year in 2008_i64..=2019 {
        if !fx.join(format!("addon-{year}/db.json")).is_file() {
            continue;
        }
        let dir = Dir::new(&format!("back-{year}"));
        let season = season_db(&fx, &dir.0, year);
        let volta = std::fs::read(fx.join("volta.db")).unwrap();
        let fresh = saves::read(&fx.join("fresh.sav")).unwrap();
        let (started, done) = rewrite_save(&fresh, &season, &volta, "2026-12-14T00:00:00Z").unwrap();
        assert_eq!((done.year, done.base), (year, 2024), "{year}");
        assert_eq!(done.delta, dates::delta(2024, year), "{year}");
        assert!(done.delta > 0, "{year}");
        let db = Db::open(&started.db).unwrap();
        let c = &db.conn;
        let anchor = Db::open(&fresh.db).unwrap();
        assert_eq!(q(c, "SELECT CurrentSeason FROM Player_State"), year, "{year}");
        assert_eq!(
            q(c, "SELECT count(*) FROM pragma_foreign_key_check"),
            0,
            "{year} foreign keys"
        );
        assert_eq!(
            q(
                c,
                "SELECT count(*) FROM pragma_integrity_check WHERE integrity_check <> 'ok'"
            ),
            0,
            "{year}"
        );
        let day = q(c, "SELECT Day FROM Player_State");
        assert_eq!(dates::civil(day).0, year, "{year}");
        assert_eq!(
            (day - dates::week_1_monday(year)).rem_euclid(7),
            (45340 - dates::JAN_1_2024).rem_euclid(7),
            "{year} weekday of the start day"
        );
        let races = q(c, &format!("SELECT count(*) FROM Races WHERE SeasonID = {year}"));
        assert!(races > 0, "{year}");
        assert_eq!(races, done.races, "{year}");
        assert_eq!(
            q(c, &format!("SELECT count(*) FROM Races WHERE SeasonID <> {year}")),
            0,
            "{year} races of other seasons"
        );
        let first = q(c, &format!("SELECT MIN(Day) FROM Races WHERE SeasonID = {year}"));
        assert_eq!(dates::civil(first).0, year, "{year}");
        assert!(first > day, "{year}");
        let template_weekday = q(
            c,
            &format!(
                "SELECT count(*) FROM Races r JOIN Races_Templates t ON t.TrackID = r.TrackID \
                 WHERE r.SeasonID = {year} AND r.Day <> {} + 7 * t.WeekOfYear + t.StartingWeekDay + 2",
                dates::week_1_monday(year)
            ),
        );
        assert_eq!(
            template_weekday, 0,
            "{year} a race is not on its template's week and weekday"
        );

        let on = |d: i64| {
            q(
                c,
                &format!("SELECT count(*) FROM Seasons_Deadlines WHERE Day = {d}"),
            )
        };
        assert_eq!(on(dates::serial(year, 1, 1)), 2, "{year} Jan 1 deadlines");
        assert_eq!(
            on(dates::serial(year + 1, 1, 1)),
            2,
            "{year} next Jan 1 deadlines"
        );
        assert_eq!(
            q(
                c,
                &format!(
                    "SELECT count(*) FROM Seasons_Deadlines WHERE Day = {} AND DeadlineType IN (2, 5)",
                    dates::serial(year, 12, 31)
                )
            ),
            2,
            "{year} Dec 31 deadlines"
        );
        assert_eq!(
            q(
                c,
                &format!("SELECT count(*) FROM Seasons_Deadlines WHERE SeasonID <> {year}")
            ),
            0,
            "{year}"
        );
        assert_eq!(
            q(c, "SELECT count(*) FROM Seasons_Deadlines"),
            q(&anchor.conn, "SELECT count(*) FROM Seasons_Deadlines"),
            "{year}"
        );

        let list = |conn: &rusqlite::Connection, sql: &str| -> Vec<i64> {
            conn.prepare(sql)
                .and_then(|mut s| {
                    s.query_map([], |r| r.get::<_, i64>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()
                })
                .unwrap_or_default()
        };
        for (t, cols) in DAYS {
            for col in *cols {
                let keep =
                    format!("SELECT {col} FROM {t} WHERE {col} < 40000 OR {col} >= {NEVER_DAY} ORDER BY 1");
                let (before, after_keep) = (list(&anchor.conn, &keep), list(c, &keep));
                assert!(
                    before.iter().all(|d| after_keep.contains(d)),
                    "{year} {t}.{col} kept values moved: {before:?} -> {after_keep:?}"
                );
                if year > 2009 {
                    assert_eq!(before, after_keep, "{year} {t}.{col} kept values moved");
                }
                let all = format!(
                    "SELECT DISTINCT {col} FROM {t} WHERE {col} > 40000 AND {col} < {NEVER_DAY} ORDER BY 1"
                );
                let after = list(c, &all);
                assert!(after.iter().all(|d| *d > 0), "{year} {t}.{col}");
            }
        }
        let plan = list(
            c,
            &format!(
                "SELECT DISTINCT Day FROM Staff_PitCrew_DevelopmentPlan WHERE Day >= {} ORDER BY Day",
                dates::serial(year, 1, 1)
            ),
        );
        let feb1 = dates::serial(year, 2, 1);
        let feb_days = dates::serial(year, 3, 1) - feb1;
        assert_eq!(
            plan,
            (feb1..feb1 + feb_days).collect::<Vec<i64>>(),
            "{year} pit crew plan follows the calendar"
        );
        assert!(plan.iter().all(|d| dates::civil(*d).0 == year), "{year}");

        let w1 = dates::week_1_monday(year);
        let (weeks, first_day, length) = (
            q(c, "SELECT WeeksBeforeFirstRace FROM Seasons_PreSeasonTesting"),
            q(c, "SELECT FirstDayOfWeek FROM Seasons_PreSeasonTesting"),
            q(c, "SELECT Length FROM Seasons_PreSeasonTesting"),
        );
        let race_week = first - (first - w1).rem_euclid(7);
        let start = race_week - 7 * weeks + first_day;
        let deadline = |kind: i64| {
            q(
                c,
                &format!(
                    "SELECT Day FROM Seasons_Deadlines WHERE SeasonID = {year} AND DeadlineType = {kind}"
                ),
            )
        };
        assert_eq!(deadline(11), start, "{year} testing start");
        assert_eq!(deadline(12), start + length - 1, "{year} testing end");
        assert_eq!(deadline(15), start + length - 1, "{year} testing end 15");
        assert!(dates::civil(start).0 == year, "{year} testing falls in the year");
        if exists_table(c, "Swofty_Engines") {
            let wrong = q(
                c,
                "SELECT count(*) FROM Swofty_Engines e JOIN Parts_Enum_EngineManufacturers em ON em.Value = e.EngineManufacturer \
                 JOIN Parts_CarLoadout l ON l.TeamID = e.TeamID AND l.PartType IN (0, 1, 2) AND l.DesignID IS NOT NULL \
                 JOIN Parts_Designs_StatValues mine ON mine.DesignID = l.DesignID \
                 JOIN Parts_Designs_StatValues src ON src.PartStat = mine.PartStat \
                  AND src.DesignID = CASE l.PartType WHEN 0 THEN em.EngineDesignID WHEN 1 THEN em.ErsDesignID ELSE em.GearboxDesignID END \
                 WHERE l.DesignID NOT IN (SELECT EngineDesignID FROM Parts_Enum_EngineManufacturers UNION SELECT ErsDesignID FROM Parts_Enum_EngineManufacturers UNION SELECT GearboxDesignID FROM Parts_Enum_EngineManufacturers) \
                 AND NOT EXISTS (SELECT 1 FROM Swofty_Engines w WHERE w.TeamID = em.TeamID AND w.EngineManufacturer <> em.Value) \
                 AND (mine.Value IS NOT src.Value OR mine.UnitValue IS NOT src.UnitValue)",
            );
            assert_eq!(wrong, 0, "{year} a team's power unit differs from its supplier's");
            assert!(
                done.repairs.iter().any(|r| r.contains("power unit")),
                "{year} no note about the fitted units"
            );
        }
        proven += 1;
    }
    println!("proven years: {proven}");
}

fn exists_table(c: &Connection, name: &str) -> bool {
    q(
        c,
        &format!("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = '{name}'"),
    ) > 0
}

const FOREIGN_TRIGGER: &str = "CREATE TRIGGER Foreign_Calendar AFTER INSERT ON Races BEGIN \
     UPDATE Races SET Day = (SELECT Day FROM Races_Templates WHERE TrackID = -1) WHERE RaceID = NEW.RaceID; END";

#[test]
fn a_trigger_of_the_base_database_breaks_the_races_it_fires_on() {
    let d = Dir::new("trigger-fires");
    let c = race_children_fixture(&d);
    c.execute_batch(FOREIGN_TRIGGER).unwrap();
    let e = races(&c, 2024, 2020, 44928).unwrap_err();
    assert!(
        e.to_string().contains("NOT NULL constraint failed: Races.Day"),
        "{e}"
    );
}

#[test]
fn the_races_are_written_with_the_base_triggers_held_and_the_triggers_come_back() {
    let d = Dir::new("trigger-held");
    let c = race_children_fixture(&d);
    c.execute_batch(FOREIGN_TRIGGER).unwrap();
    let held = hold_triggers(&c).unwrap();
    assert_eq!(held.len(), 1);
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM main.sqlite_master WHERE type = 'trigger'"
        ),
        0
    );
    races(&c, 2024, 2020, 44928).unwrap();
    assert_eq!(
        q(&c, "SELECT count(*) FROM Races WHERE SeasonID = 2020 AND Day > 0"),
        2
    );
    release_triggers(&c, &held).unwrap();
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM main.sqlite_master WHERE type = 'trigger' AND name = 'Foreign_Calendar'"
        ),
        1
    );
}

#[test]
fn a_held_trigger_the_season_defines_again_keeps_the_seasons_text() {
    let d = Dir::new("trigger-season");
    let c = race_children_fixture(&d);
    c.execute_batch(FOREIGN_TRIGGER).unwrap();
    let held = hold_triggers(&c).unwrap();
    c.execute_batch("CREATE TRIGGER Foreign_Calendar AFTER DELETE ON Races BEGIN SELECT 1; END")
        .unwrap();
    release_triggers(&c, &held).unwrap();
    assert_eq!(
        q(
            &c,
            "SELECT count(*) FROM main.sqlite_master WHERE type = 'trigger' AND sql LIKE '%AFTER DELETE%'"
        ),
        1
    );
}

#[test]
fn the_cadillac_repair_never_touches_a_created_team_beside_the_team_the_player_manages() {
    let c = cadillac_db([(13, 32), (99, 32)], 7);
    c.execute_batch(
        "INSERT INTO Staff_DriverData VALUES (99);\
         ALTER TABLE Player ADD COLUMN CustomTeamEnabled INTEGER;\
         UPDATE Player SET CustomTeamEnabled = 1;",
    )
    .unwrap();
    assert_eq!(super::shift::repair_cadillac(&c).unwrap(), 0);
    assert_eq!(cadillac_seats(&c), vec![(13, 1), (99, 2)]);
}

#[test]
fn the_design_screen_shows_the_scores_of_every_start_design_in_every_season_pack() {
    let Some(fx) = fixtures().filter(|fx| fx.join("volta.db").is_file()) else {
        eprintln!(
            "SKIPPED, NOT COVERED: seasons-fixtures/fresh.sav or volta.db is missing, so the design screen check did not run"
        );
        return;
    };
    let volta = std::fs::read(fx.join("volta.db")).unwrap();
    let fresh = saves::read(&fx.join("fresh.sav")).unwrap();
    let mut packs = 0;
    for year in 2008_i64..=2026 {
        if !fx.join(format!("addon-{year}/db.json")).is_file() {
            eprintln!("NOT COVERED: no pack for {year}");
            continue;
        }
        let dir = Dir::new(&format!("design-screen-{year}"));
        let season = season_db(&fx, &dir.0, year);
        let told = |notes: &[String]| notes.iter().any(|n| n.contains("design screen shows the scores"));
        let (_, plain) = rewrite_save(&fresh, &season, &volta, "2026-12-27T00:00:00Z").unwrap();
        assert!(!told(&plain.repairs), "{year}: {:?}", plain.repairs);
        super::figures::SCORES_IN_TEST.set(true);
        let (started, done) = rewrite_save(&fresh, &season, &volta, "2026-12-27T00:00:00Z").unwrap();
        super::figures::SCORES_IN_TEST.set(false);
        assert!(told(&done.repairs), "{year}: {:?}", done.repairs);
        let db = Db::open(&started.db).unwrap();
        let (designs, worst): (i64, f64) = db
            .conn
            .query_row(
                "SELECT count(*), max(abs(v.Value - 800 * v.ExpertiseEffect \
                   - 100 * COALESCE((SELECT sum(Value) FROM Parts_Designs_StaffEffects e WHERE e.DesignID = v.DesignID AND e.PartStat = v.PartStat), 0) \
                   - 100 * COALESCE((SELECT sum(Value) FROM Parts_Designs_BuildingEffects e WHERE e.DesignID = v.DesignID AND e.PartStat = v.PartStat), 0))) \
                 FROM Parts_Designs_StatValues v JOIN Parts_Designs d USING (DesignID) \
                 WHERE d.PartType BETWEEN 3 AND 8 AND d.DesignNumber = 1 AND v.PartStat <> 15",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(designs > 300, "{year}: only {designs} stats");
        assert!(worst <= 0.55, "{year}: a stat is {worst} off");
        packs += 1;
    }
    assert!(packs > 0, "no season pack in seasons-fixtures");
}

const BROKEN: &str = "the rewrite leaves 4 foreign key violations (0 before): Races_DriverStandings";

#[test]
fn a_broken_database_names_the_players_database_mods_and_keeps_the_reason_as_detail() {
    let players: Vec<String> = [
        "~mods/Real Names/DataBase/names_P.pak",
        "~mods/Real Names/DataBase/names_P.utoc",
        "Saved/Paks/Big [Modular]/DataBase/big_P.pak",
        "zz_database_P.pak",
        "zz_more_database_P.pak",
        "zz_helmets_P.pak",
        "Saved/Paks/Notes/database.txt",
        "~mods/Old/names_database_P.pak.bak",
        "LogicMods/DataBaseViewer/viewer_P.pak",
    ]
    .map(String::from)
    .to_vec();
    let (status, body) = start_refused(BROKEN.into(), &players, None);
    assert_eq!((status, body["code"].as_str()), (500, Some("start_failed")));
    let shown = body["error"].as_str().unwrap();
    for named in [
        "Saved/Paks/Big [Modular]",
        "zz_database_P.pak",
        "zz_more_database_P.pak",
        "1 more",
    ] {
        assert!(shown.contains(named), "{shown}");
    }
    let advice =
        "Close the game, move them out of its Paks folders, press Play again, then start a new career";
    assert!(shown.ends_with(advice), "{shown}");
    assert!(shown.contains("most likely replace"), "{shown}");
    assert!(
        !shown.contains("Notes") && !shown.contains("Old") && !shown.contains("Viewer"),
        "{shown}"
    );
    assert!(
        !shown.contains("foreign key") && !shown.contains("helmets"),
        "{shown}"
    );
    assert_eq!(body["detail"].as_str(), Some(BROKEN));
}

#[test]
fn a_broken_database_without_such_mods_asks_for_logs_and_other_refusals_keep_their_words() {
    let players = [
        "zz_helmets_P.pak",
        "database.txt",
        "Saved/Paks/DataBase/db_P.pak.bak",
        "LogicMods/Modular/modular_P.pak",
    ]
    .map(String::from);
    for why in [
        BROKEN,
        "season rewrite: NOT NULL constraint failed: Player.TeamID",
        "season rewrite: Query returned no rows",
    ] {
        let (_, body) = start_refused(why.into(), &players, None);
        let shown = body["error"].as_str().unwrap();
        assert!(shown.contains("Send Logs") && !shown.contains(why), "{shown}");
        assert_eq!(body["detail"].as_str(), Some(why));
    }
    let (_, body) = start_refused("no career type nope".into(), &players, None);
    assert_eq!(body["error"].as_str(), Some("no career type nope"));
    assert!(body.get("detail").is_none());
}
