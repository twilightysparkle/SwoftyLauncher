use std::path::{Path, PathBuf};

use md5::Digest;
use rusqlite::Connection;
use serde_json::json;

use super::dates;
use super::routes::{Career, Place};
use super::shift::{
    DAYS, NEVER_DAY, current_season_objectives, delta_table, drop_orphans, previous_season, races, rewrite,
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
        assert_eq!(deadline(11), start);
        assert_eq!(deadline(12), start + length - 1);
        assert_eq!(deadline(15), start + length - 1);
    }
}

#[test]
fn play_fixes_only_the_newest_season_save_that_is_still_at_its_first_tutorial_dialog() {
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
    assert!(super::start::release_newest(&d.0, &d.0).is_none());
    assert_eq!(std::fs::read(&older).unwrap(), before);
    assert!(!super::start::release_backup(&older).exists());

    set(&older, 3_000_000);
    let said = super::start::release_newest(&d.0, &d.0).unwrap();
    assert!(said.contains("save1"));
    assert_eq!(
        std::fs::read(super::start::release_backup(&older)).unwrap(),
        before
    );
    assert!(super::start::release_newest(&d.0, &d.0).is_none());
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
