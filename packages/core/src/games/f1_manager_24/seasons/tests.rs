use std::path::{Path, PathBuf};

use md5::Digest;
use rusqlite::Connection;
use serde_json::json;

use super::dates;
use super::routes::{Career, Place};
use super::shift::{DAYS, delta_table, races, rewrite};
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
            (1, 1, 11, 180.0, "a2".to_owned()),
            (2, 1, 20, 200.0, "bx".to_owned()),
            (4, 1, 40, 400.0, "d".to_owned()),
            (5, 1, 50, 500.0, "e".to_owned()),
            (9, 9, 90, 900.0, "own".to_owned()),
        ]
    );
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
