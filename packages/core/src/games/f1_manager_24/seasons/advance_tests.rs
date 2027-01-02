use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::{Value, json};

use super::advance::{
    CTX_STEP, DUE, Due, FEEDER_GRID, FEEDER_STALE, FEEDER_STANDINGS, FEEDER_WEEKENDS, IDENTITY, LISTED, Look,
    MARKER_STEP, MARKET, Outcome, PACE, PACE_DELTA, REHIDE, ROW, SEASON_STAFF, STAFF_STEP, VISIBLE, YOUR_CAR,
    advance_save_while, align, apply, built_packs, look, paced, policy, snapshot,
};
use crate::games::f1_manager_24::build::addons::OnAddon;
use crate::games::f1_manager_24::build::{Built, SAVED_FILE};
use crate::games::f1_manager_24::saves::tests::career_file;

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-advance-{tag}-{}", std::process::id()));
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

const SCHEMA: &str = "CREATE TABLE Swofty_Career (Key TEXT PRIMARY KEY NOT NULL, Value TEXT);\
     CREATE TABLE Player_State (CurrentSeason INTEGER);\
     CREATE TABLE Races (RaceID INTEGER PRIMARY KEY, SeasonID INTEGER, State INTEGER);\
     CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY);\
     CREATE TABLE Staff (StaffID INTEGER PRIMARY KEY, TeamID INTEGER REFERENCES Teams (TeamID));";

/// The database at `path`, which never waits for the disk: each statement is a transaction of its own, and waiting after
/// each takes seconds on Windows.
fn opened(path: impl AsRef<Path>) -> Connection {
    let c = Connection::open(path).unwrap();
    c.execute_batch("PRAGMA synchronous = OFF").unwrap();
    c
}

fn pack(dir: &Path, year: i64) -> PathBuf {
    let path = dir.join(format!("pack-{year}.db"));
    std::fs::remove_file(&path).ok();
    let c = opened(&path);
    c.execute_batch(SCHEMA).unwrap();
    c.execute_batch(&format!(
        "INSERT INTO Swofty_Career VALUES ('career', 'swofty.f1m-seasons-{year}/{year}'), ('year', '{year}'), ('name', '{year} Season');\
         INSERT INTO Teams VALUES (1), (2);"
    ))
    .unwrap();
    path
}

fn settings() -> Value {
    json!({ "end_year": "2026", "market": "real" })
}

fn career(year: i64, season: i64, played: bool) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
    c.execute_batch(SCHEMA).unwrap();
    c.execute_batch(&format!(
        "INSERT INTO Swofty_Career VALUES ('career', 'swofty.f1m-seasons-{year}/{year}'), ('year', '{year}');\
         INSERT INTO Player_State VALUES ({season});\
         INSERT INTO Teams VALUES (1), (2), (32);\
         INSERT INTO Staff VALUES (1, 1), (2, 32);\
         INSERT INTO Races VALUES (1, {season}, {});",
        i64::from(played)
    ))
    .unwrap();
    let marker = json!({ "start": year, "settings": settings(), "applied": year });
    c.execute(
        "INSERT INTO Swofty_Career VALUES (?1, ?2)",
        rusqlite::params![ROW, marker.to_string()],
    )
    .unwrap();
    c
}

fn text(c: &Connection, key: &str) -> String {
    c.query_row("SELECT Value FROM Swofty_Career WHERE Key = ?1", [key], |r| {
        r.get(0)
    })
    .unwrap()
}

fn due(c: &Connection) -> Due {
    match look(c).unwrap() {
        Look::Due(due) => due,
        other => panic!("not due: {other:?}"),
    }
}

fn run(c: &Connection, d: &Dir, due: &Due, steps: &[&str]) -> crate::Result<()> {
    apply(
        c,
        due,
        &pack(&d.0, due.year),
        &pack(&d.0, due.from),
        Some(&[steps, &[MARKER_STEP]].concat()),
    )
}

fn applied(c: &Connection) -> i64 {
    serde_json::from_str::<Value>(&text(c, ROW)).unwrap()["applied"]
        .as_i64()
        .unwrap()
}

#[test]
fn the_advance_applies_once_and_moves_the_marker() {
    let d = Dir::new("once");
    let c = career(2022, 2023, false);
    let due = due(&c);
    assert_eq!((due.year, due.from), (2023, 2022));
    run(&c, &d, &due, &["INSERT INTO main.Teams VALUES (3);"]).unwrap();
    assert_eq!(text(&c, "career"), "swofty.f1m-seasons-2023/2023");
    assert_eq!(text(&c, "year"), "2023");
    assert_eq!(text(&c, "name"), "2023 Season");
    assert_eq!(applied(&c), 2023);
    let marker: Value = serde_json::from_str(&text(&c, ROW)).unwrap();
    assert_eq!(marker["start"], 2022);
    assert_eq!(marker["settings"], settings());
    assert_eq!(look(&c).unwrap(), Look::Nothing);
}

#[test]
fn the_advance_puts_figures_back_on_the_line_only_in_a_career_no_room_shares() {
    let d = Dir::new("figures");
    for (shared, figure, marked) in [(false, 100.0, 1), (true, 90.0, 0)] {
        let c = career(2022, 2023, false);
        c.execute_batch(
            "CREATE TABLE Parts_Designs (DesignID INTEGER PRIMARY KEY, PartType INTEGER NOT NULL);\
             CREATE TABLE Parts_Designs_StatValues (DesignID INTEGER, PartStat INTEGER, Value REAL, UnitValue REAL);\
             INSERT INTO Parts_Designs VALUES (1, 0);\
             INSERT INTO Parts_Designs_StatValues VALUES (1, 10, 1000, 90);",
        )
        .unwrap();
        if shared {
            c.execute_batch("CREATE TABLE Swofty_Lineage (CareerID TEXT)")
                .unwrap();
        }
        let due = due(&c);
        run(&c, &d, &due, &[]).unwrap();
        let got: (f64, i64) = c
            .query_row(
                "SELECT UnitValue, (SELECT count(*) FROM Swofty_Career WHERE Key = 'part_figures') \
                 FROM Parts_Designs_StatValues",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(got, (figure, marked), "shared {shared}");
    }
}

#[test]
fn the_policy_steps_see_the_years_and_the_settings() {
    let d = Dir::new("temp");
    let c = career(2022, 2023, false);
    let due = due(&c);
    run(
        &c,
        &d,
        &due,
        &[
            "INSERT INTO main.Teams SELECT v * 10 FROM temp._p WHERE k = 'to';\
           INSERT INTO main.Teams SELECT 500 FROM temp._p WHERE k = 'market' AND v = 'real';\
           INSERT INTO main.Teams SELECT TeamID + 1000 FROM s.Teams;\
           INSERT INTO main.Teams SELECT TeamID + 2000 FROM v.Teams;",
        ],
    )
    .unwrap();
    let teams: i64 = c
        .query_row(
            "SELECT count(*) FROM Teams WHERE TeamID IN (20230, 500, 1001, 1002, 2001, 2002)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(teams, 6);
}

#[test]
fn a_season_with_a_round_already_played_is_refused_and_a_plain_career_is_left_alone() {
    let c = career(2022, 2023, true);
    assert!(matches!(look(&c).unwrap(), Look::Refused(why) if why.contains("2023")));
    let plain = career(2022, 2023, false);
    plain
        .execute("DELETE FROM Swofty_Career WHERE Key = ?1", [ROW])
        .unwrap();
    assert_eq!(look(&plain).unwrap(), Look::Nothing);
    assert_eq!(look(&career(2022, 2022, false)).unwrap(), Look::Nothing);
}

#[test]
fn a_foreign_key_error_rolls_the_whole_advance_back() {
    let d = Dir::new("fk");
    let c = career(2022, 2023, false);
    let due = due(&c);
    let err = run(
        &c,
        &d,
        &due,
        &[
            "INSERT INTO main.Teams VALUES (9);",
            "INSERT INTO main.Staff VALUES (9, 99);",
        ],
    )
    .unwrap_err();
    assert!(err.to_string().to_lowercase().contains("foreign key"));
    assert_eq!(text(&c, "year"), "2022");
    assert_eq!(applied(&c), 2022);
    let nine: i64 = c
        .query_row("SELECT count(*) FROM Teams WHERE TeamID = 9", [], |r| r.get(0))
        .unwrap();
    assert_eq!(nine, 0);
    assert!(matches!(look(&c).unwrap(), Look::Due(_)));
}

#[test]
fn a_failing_step_rolls_back_and_leaves_the_databases_detached() {
    let d = Dir::new("sql");
    let c = career(2022, 2023, false);
    let due = due(&c);
    assert!(run(&c, &d, &due, &["INSERT INTO main.Nope VALUES (1);"]).is_err());
    assert_eq!(text(&c, "year"), "2022");
    run(&c, &d, &due, &[]).unwrap();
    assert_eq!(text(&c, "year"), "2023");
}

#[test]
fn a_skipped_year_keeps_the_last_applied_year_as_the_basis() {
    let d = Dir::new("skip");
    let c = career(2022, 2024, false);
    let due = due(&c);
    assert_eq!((due.year, due.from), (2024, 2022));
    run(&c, &d, &due, &[]).unwrap();
    assert_eq!(applied(&c), 2024);
    assert_eq!(text(&c, "career"), "swofty.f1m-seasons-2024/2024");
}

#[test]
fn nothing_is_applied_past_the_end_year() {
    let c = career(2022, 2024, false);
    let mut marker: Value = serde_json::from_str(&text(&c, ROW)).unwrap();
    marker["settings"]["end_year"] = json!("2023");
    c.execute(
        "UPDATE Swofty_Career SET Value = ?1 WHERE Key = ?2",
        rusqlite::params![marker.to_string(), ROW],
    )
    .unwrap();
    assert_eq!(look(&c).unwrap(), Look::Nothing);
    marker["settings"]["end_year"] = json!("2024");
    c.execute(
        "UPDATE Swofty_Career SET Value = ?1 WHERE Key = ?2",
        rusqlite::params![marker.to_string(), ROW],
    )
    .unwrap();
    assert!(matches!(look(&c).unwrap(), Look::Due(_)));
}

#[test]
fn a_create_a_team_team_and_its_staff_survive_an_advance_that_touches_other_teams() {
    let d = Dir::new("cat");
    let c = career(2025, 2026, false);
    let due = due(&c);
    run(
        &c,
        &d,
        &due,
        &["DELETE FROM main.Staff WHERE TeamID = 1; DELETE FROM main.Teams WHERE TeamID = 1;"],
    )
    .unwrap();
    let kept: i64 = c
        .query_row(
            "SELECT count(*) FROM Teams t JOIN Staff s USING (TeamID) WHERE t.TeamID = 32",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, 1);
    assert_eq!(text(&c, "year"), "2026");
}

fn addon(options: &[(&str, &str)], saved: &[(&str, &str)]) -> OnAddon {
    OnAddon {
        id: super::advance::ADDON.into(),
        name: "Progressive".into(),
        version: "1.0.0".into(),
        author: "swofty".into(),
        kinds: Vec::new(),
        entry: None,
        option_list: options
            .iter()
            .map(|(id, default)| json!({ "id": id, "default": default }))
            .collect(),
        saved: saved.iter().map(|(k, v)| (k.to_string(), json!(v))).collect(),
        dir: PathBuf::new(),
        native: Vec::new(),
        paks: Vec::new(),
        career_look: None,
        custom_team: false,
        requires: Vec::new(),
    }
}

#[test]
fn a_new_career_snapshots_the_addons_options_only_while_progressive_is_on() {
    let opts = [("progressive", "on"), ("end_year", "2026"), ("market", "real")];
    let marker = snapshot(&addon(&opts, &[("market", "game")]), 2022).unwrap();
    assert_eq!(marker["start"], 2022);
    assert_eq!(marker["applied"], 2022);
    assert_eq!(
        marker["settings"],
        json!({ "progressive": "on", "end_year": "2026", "market": "game" })
    );
    assert!(snapshot(&addon(&opts, &[("progressive", "off")]), 2022).is_none());
    let mut other = addon(&opts, &[]);
    other.id = "swofty.other".into();
    assert!(snapshot(&other, 2022).is_none());
}

const FEEDER_SCHEMA: &str = "CREATE TABLE Swofty_Career (Key TEXT PRIMARY KEY NOT NULL, Value TEXT);\
     CREATE TABLE Player (TeamID INTEGER, CustomTeamEnabled INTEGER);\
     CREATE TABLE Player_State (CurrentSeason INTEGER, Day INTEGER);\
     CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY, Formula INTEGER, TeamName TEXT, TeamNameLocKey TEXT, Location TEXT,\
       CountryID INTEGER, PredictedRanking INTEGER, FirstYearWithCurrentBranding INTEGER);\
     CREATE TABLE Teams_Colours (ColourID INTEGER PRIMARY KEY, TeamID INTEGER, Colour INTEGER);\
     CREATE TABLE Staff_Contracts (StaffID INTEGER, ContractType INTEGER, TeamID INTEGER, PosInTeam INTEGER, StartDay INTEGER,\
       EndSeason INTEGER, Salary INTEGER, StartingBonus INTEGER, RaceBonus INTEGER, RaceBonusTargetPos INTEGER,\
       BreakoutClause REAL, AffiliateDualRoleClause INTEGER, PRIMARY KEY (StaffID, ContractType, TeamID));\
     CREATE TABLE Staff_PerformanceStats_StartOfMonth (StaffID INTEGER, StatID INTEGER, Val INTEGER);\
     CREATE TABLE Staff_DriverNumbers (Number INTEGER PRIMARY KEY, CurrentHolder INTEGER);\
     CREATE TABLE Staff_RaceEngineerDriverAssignments (RaceEngineerID INTEGER, DriverID INTEGER, DaysTogether INTEGER,\
       RelationshipLevel INTEGER, IsCurrentAssignment INTEGER);\
     CREATE TABLE Staff_CareerHistory (StaffID INTEGER, TeamID INTEGER, StartDay INTEGER, EndDay INTEGER, PosInTeam INTEGER,\
       PRIMARY KEY (StaffID, TeamID, StartDay));\
     CREATE TABLE Races (RaceID INTEGER PRIMARY KEY, SeasonID INTEGER, State INTEGER);\
     CREATE TABLE Races_DriverStandings (SeasonID INTEGER, DriverID INTEGER, Points INTEGER, Position INTEGER,\
       LastPointsChange INTEGER, LastPositionChange INTEGER, RaceFormula INTEGER, PRIMARY KEY (SeasonID, DriverID, RaceFormula));\
     CREATE TABLE Races_TeamStandings (SeasonID INTEGER, TeamID INTEGER, Points INTEGER, Position INTEGER,\
       LastPointsChange INTEGER, LastPositionChange INTEGER, RaceFormula INTEGER, PRIMARY KEY (SeasonID, TeamID));\
     CREATE TABLE Races_FeatureRaceResults (SeasonID INTEGER, RaceFormula INTEGER);\
     CREATE TABLE Races_Tracks (TrackID INTEGER PRIMARY KEY, IsF2Race INTEGER, IsF3Race INTEGER);\
     CREATE TABLE Races_FeederSeries_RaceLength (TrackID INTEGER, RaceFormula INTEGER, SprintLength INTEGER, FeatureLength INTEGER);\
     CREATE TABLE Scouting (TeamID INTEGER, StaffID INTEGER);\
     CREATE TABLE Scouting_Staff_Bookmark (TeamID INTEGER, StaffID INTEGER);\
     CREATE TABLE Scouting_Staff_CommonData (TeamID INTEGER, StaffID INTEGER);";

const JUNIOR_LIST: &str =
    "CREATE TABLE Custom_SW_Juniors (StaffID INTEGER PRIMARY KEY, ReturnSeason INTEGER NOT NULL)";

const PLAYER: i64 = 2;
const RIVAL: i64 = 1;
const SEATS: [(i64, i64); 7] = [(11, 1), (11, 2), (12, 1), (12, 2), (22, 1), (22, 2), (22, 3)];
const DAY: i64 = 44927;

fn staff_tables() -> String {
    STAFF_STEP
        .lines()
        .filter_map(|line| line.strip_prefix("INSERT OR IGNORE INTO main.\""))
        .map(|rest| {
            let (table, rest) = rest.split_once("\" (").unwrap();
            let (columns, _) = rest.split_once(')').unwrap();
            format!("CREATE TABLE {table} ({columns});")
        })
        .collect()
}

fn world(c: &Connection) {
    c.execute_batch(FEEDER_SCHEMA).unwrap();
    c.execute_batch(&staff_tables()).unwrap();
    c.execute_batch(
        "INSERT INTO Teams (TeamID, Formula) VALUES (1, 1), (2, 1), (11, 2), (12, 2), (22, 3), (32, 1);\
         INSERT INTO Races_Tracks VALUES (1, 1, 0);",
    )
    .unwrap();
}

fn person(c: &Connection, id: i64, name: &str, born: i64) {
    c.execute(
        "INSERT INTO Staff_BasicData (StaffID, FirstName, LastName, DOB, DOB_ISO, IsGeneratedStaff) VALUES (?1, ?2, 'Driver', ?3, ?3, 0)",
        rusqlite::params![id, name, born],
    )
    .unwrap();
    c.execute_batch(&format!(
        "INSERT INTO Staff_GameData (StaffID, StaffType, Retired) VALUES ({id}, 0, 0);\
         INSERT INTO Staff_DriverData (StaffID, HasSuperLicense) VALUES ({id}, 0);\
         INSERT INTO Staff_PerformanceStats VALUES ({id}, 1, 50, 100);"
    ))
    .unwrap();
}

fn driver(c: &Connection, id: i64) {
    person(c, id, &format!("D{id}"), DAY - 19 * 366);
}

fn sign(c: &Connection, id: i64, team: i64, pos: i64, kind: i64) {
    c.execute_batch(&format!(
        "INSERT INTO Staff_Contracts VALUES ({id}, {kind}, {team}, {pos}, 1, 2025, 100, 0, 0, 1, 0.5, 0)"
    ))
    .unwrap();
}

struct Season {
    dir: Dir,
    c: Connection,
    s: PathBuf,
    v: PathBuf,
}

impl Season {
    fn new(tag: &str) -> Self {
        let dir = Dir::new(tag);
        let (s, v) = (dir.0.join("s.db"), dir.0.join("v.db"));
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
        world(&c);
        c.execute_batch(&format!(
            "INSERT INTO Player VALUES ({PLAYER}, 0);\
             INSERT INTO Player_State VALUES (2023, {DAY});\
             INSERT INTO Swofty_Career VALUES ('year', '2022');\
             INSERT INTO Races_DriverStandings VALUES (2022, 101, 25, 1, 0, 0, 2), (2023, 101, 0, 0, 0, 0, 2);"
        ))
        .unwrap();
        for (path, year) in [(&s, 2023), (&v, 2022)] {
            let pack = opened(path);
            world(&pack);
            pack.execute_batch(&format!(
                "INSERT INTO Swofty_Career VALUES ('year', '{year}'); {JUNIOR_LIST}"
            ))
            .unwrap();
        }
        let season = Self { dir, c, s, v };
        for (i, (team, pos)) in SEATS.iter().enumerate() {
            let id = 101 + i as i64;
            driver(&season.c, id);
            sign(&season.c, id, *team, *pos, 0);
            driver(&season.pack(), id);
        }
        season
    }

    fn pack(&self) -> Connection {
        opened(&self.s)
    }

    fn lists(&self, ids: [i64; 7]) {
        let pack = self.pack();
        for (id, (team, pos)) in ids.into_iter().zip(SEATS) {
            let known: i64 = pack
                .query_row(
                    "SELECT count(*) FROM Staff_BasicData WHERE StaffID = ?1",
                    [id],
                    |r| r.get(0),
                )
                .unwrap();
            if known == 0 {
                driver(&pack, id);
            }
            sign(&pack, id, team, pos, 0);
        }
    }

    fn advance(&self, market: &str) {
        let due = Due {
            year: 2023,
            from: 2022,
            settings: [("market".to_owned(), Value::String(market.into()))]
                .into_iter()
                .collect(),
        };
        let steps = [
            CTX_STEP,
            STAFF_STEP,
            VISIBLE,
            FEEDER_GRID,
            FEEDER_STANDINGS,
            FEEDER_WEEKENDS,
            MARKER_STEP,
        ];
        apply(&self.c, &due, &self.s, &self.v, Some(&steps)).unwrap();
    }

    fn numbers(&self, q: &str) -> Vec<i64> {
        self.c
            .prepare(q)
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn grid(&self) -> Vec<i64> {
        self.numbers(
            "SELECT StaffID FROM Staff_Contracts WHERE ContractType = 0 AND TeamID BETWEEN 11 AND 31 ORDER BY TeamID, PosInTeam",
        )
    }

    fn contracts(&self, id: i64) -> Vec<i64> {
        self.numbers(&format!(
            "SELECT TeamID * 100 + PosInTeam * 10 + ContractType FROM Staff_Contracts WHERE StaffID = {id} ORDER BY 1"
        ))
    }
}

#[test]
fn every_feeder_seat_takes_the_seasons_driver_and_the_rest_are_free() {
    let d = Season::new("grid");
    d.lists([105, 201, 101, 106, 202, 107, 102]);
    d.advance("real");
    assert_eq!(d.grid(), [105, 201, 101, 106, 202, 107, 102]);
    assert!(d.contracts(103).is_empty() && d.contracts(104).is_empty());
    assert_eq!(
        d.numbers("SELECT count(*) FROM Staff_PerformanceStats WHERE StaffID IN (201, 202)"),
        [2]
    );
    assert_eq!(
        d.numbers("SELECT FeederSeriesAssignedCarNumber FROM Staff_DriverData WHERE StaffID IN (105, 201, 102) ORDER BY StaffID"),
        [3, 1, 2]
    );
    assert_eq!(
        d.numbers(
            "SELECT DriverID FROM Races_DriverStandings WHERE SeasonID = 2023 AND RaceFormula = 2 ORDER BY 1"
        ),
        [101, 105, 106, 201]
    );
    assert_eq!(
        d.numbers(
            "SELECT DriverID FROM Races_DriverStandings WHERE SeasonID = 2023 AND RaceFormula = 3 ORDER BY 1"
        ),
        [102, 107, 202]
    );
    assert_eq!(
        d.numbers("SELECT TeamID FROM Races_TeamStandings WHERE SeasonID = 2023 ORDER BY 1"),
        [11, 12, 22]
    );
    assert_eq!(
        d.numbers("SELECT Points FROM Races_DriverStandings WHERE SeasonID = 2022"),
        [25]
    );
}

#[test]
fn feeder_teams_take_the_seasons_name_ranking_and_colours_with_their_line_ups() {
    let d = Season::new("teams");
    d.c.execute_batch(
        "UPDATE Teams SET TeamName = 'Old', PredictedRanking = 30, CountryID = 1 WHERE TeamID = 11;\
         INSERT INTO Teams_Colours VALUES (7, 1, 5), (1011, 11, 5);",
    )
    .unwrap();
    d.pack()
        .execute_batch(
            "UPDATE Teams SET TeamName = 'New', PredictedRanking = 12, CountryID = 2 WHERE TeamID = 11;\
             INSERT INTO Teams_Colours VALUES (7, 1, 9), (1012, 12, 6);",
        )
        .unwrap();
    d.advance("real");
    assert_eq!(
        d.numbers(
            "SELECT PredictedRanking + CountryID * 100 FROM Teams WHERE TeamID = 11 AND TeamName = 'New'"
        ),
        [212]
    );
    assert_eq!(
        d.numbers("SELECT ColourID FROM Teams_Colours ORDER BY 1"),
        [7, 1011, 1012]
    );
}

#[test]
fn a_driver_who_only_loses_a_seat_is_a_free_agent() {
    let d = Season::new("free");
    d.lists([201, 102, 103, 104, 105, 106, 107]);
    d.advance("real");
    assert!(d.contracts(101).is_empty());
    assert_eq!(
        d.numbers("SELECT Retired FROM Staff_GameData WHERE StaffID = 101"),
        [0]
    );
}

#[test]
fn a_retired_flag_is_never_added_up() {
    let d = Season::new("flags");
    driver(&d.pack(), 201);
    driver(&d.c, 201);
    let v = opened(&d.v);
    driver(&v, 201);
    hide(&v, "201");
    let flag = MARKET
        .lines()
        .find(|l| l.starts_with("UPDATE main.\"Staff_GameData\" AS m SET \"Retired\""))
        .unwrap();
    let due = Due {
        year: 2023,
        from: 2022,
        settings: Default::default(),
    };
    apply(&d.c, &due, &d.s, &d.v, Some(&[CTX_STEP, flag, MARKER_STEP])).unwrap();
    assert_eq!(
        d.numbers("SELECT Retired FROM Staff_GameData WHERE StaffID = 201"),
        [0]
    );
}

#[test]
fn a_season_adds_only_its_feeder_drivers_while_the_market_is_the_games() {
    let d = Season::new("onlyfeeder");
    d.lists([201, 102, 103, 104, 105, 106, 107]);
    driver(&d.pack(), 300);
    d.advance("game");
    assert_eq!(
        d.numbers("SELECT StaffID FROM Staff_GameData WHERE StaffID IN (201, 300)"),
        [201]
    );
}

#[test]
fn a_junior_the_player_released_stays_visible() {
    let d = Season::new("released");
    d.pack()
        .execute_batch("INSERT INTO Custom_SW_Juniors VALUES (101, 2030), (102, 2030), (103, 2030)")
        .unwrap();
    sign(&d.c, 101, PLAYER, 3, 0);
    d.c.execute_batch(&format!(
        "DELETE FROM Staff_Contracts WHERE StaffID IN (102, 103);\
         INSERT INTO Staff_CareerHistory VALUES (103, {PLAYER}, 1, 2, 3);"
    ))
    .unwrap();
    let due = Due {
        year: 2023,
        from: 2022,
        settings: [("my_drivers".to_owned(), Value::String("real".into()))]
            .into_iter()
            .collect(),
    };
    let steps = [CTX_STEP, LISTED, MARKET, DUE, REHIDE, MARKER_STEP];
    for _ in 0..3 {
        apply(&d.c, &due, &d.s, &d.v, Some(&steps)).unwrap();
        assert!(d.contracts(101).iter().all(|c| c / 100 != PLAYER));
        assert_eq!(
            d.numbers("SELECT Retired FROM Staff_GameData WHERE StaffID IN (101, 102, 103) ORDER BY StaffID"),
            [0, 1, 0]
        );
        assert_eq!(
            d.numbers("SELECT StaffID FROM Custom_SW_Juniors ORDER BY 1"),
            [102]
        );
    }
    assert_eq!(
        d.numbers("SELECT EndDay FROM Staff_CareerHistory WHERE StaffID = 101"),
        [DAY]
    );
}

#[test]
fn staff_take_the_seasons_birth_date_and_nobody_retires_over_it() {
    let d = Season::new("newey");
    for (id, kind) in [(332, 1), (401, 0)] {
        for c in [&d.c, &d.pack()] {
            driver(c, id);
            c.execute_batch(&format!(
                "UPDATE Staff_GameData SET StaffType = {kind}, RetirementAge = 60 WHERE StaffID = {id};\
                 UPDATE Staff_BasicData SET DOB = 26376, DOB_ISO = '1972-03-18' WHERE StaffID = {id};"
            ))
            .unwrap();
        }
    }
    d.pack()
        .execute_batch(
            "UPDATE Staff_BasicData SET DOB = 21545, DOB_ISO = '1958-12-26' WHERE StaffID IN (332, 401)",
        )
        .unwrap();
    let lines: Vec<&str> = IDENTITY
        .lines()
        .filter(|l| l.starts_with("UPDATE main.Staff_"))
        .filter(|l| l.contains("DOB"))
        .collect();
    let steps = [CTX_STEP, &lines.join("\n"), MARKER_STEP];
    let due = Due {
        year: 2026,
        from: 2025,
        settings: Default::default(),
    };
    apply(&d.c, &due, &d.s, &d.v, Some(&steps)).unwrap();
    assert_eq!(
        d.numbers("SELECT DOB FROM Staff_BasicData WHERE StaffID IN (332, 401) ORDER BY StaffID"),
        [21545, 26376]
    );
    assert_eq!(
        d.numbers("SELECT RetirementAge FROM Staff_GameData WHERE StaffID IN (332, 401) ORDER BY StaffID"),
        [69, 60]
    );
}

#[test]
fn the_new_season_decides_who_is_still_too_young() {
    let d = Season::new("early");
    let ids = [401, 402, 403, 404, 405];
    for id in ids {
        driver(&d.c, id);
        driver(&d.pack(), id);
    }
    d.c.execute_batch(&format!(
        "{JUNIOR_LIST}; INSERT INTO Custom_SW_Juniors VALUES (405, 2023);\
         INSERT INTO Scouting VALUES ({PLAYER}, 402), ({RIVAL}, 403);"
    ))
    .unwrap();
    hide(&d.c, "405");
    sign(&d.c, 404, RIVAL, 5, 0);
    d.pack()
        .execute_batch(
            "INSERT INTO Custom_SW_Juniors VALUES (401, 2027), (402, 2027), (403, 2027), (404, 2027), (405, 2027)",
        )
        .unwrap();
    hide(&d.pack(), "401, 402, 403, 404, 405");
    let due = Due {
        year: 2023,
        from: 2022,
        settings: Default::default(),
    };
    let steps = [CTX_STEP, STAFF_STEP, LISTED, DUE, REHIDE, MARKER_STEP];
    apply(&d.c, &due, &d.s, &d.v, Some(&steps)).unwrap();
    assert_eq!(
        d.numbers("SELECT Retired FROM Staff_GameData WHERE StaffID BETWEEN 401 AND 405 ORDER BY StaffID"),
        [1, 0, 1, 0, 1]
    );
    assert_eq!(
        d.numbers("SELECT StaffID * 10000 + ReturnSeason FROM Custom_SW_Juniors ORDER BY 1"),
        [4_012_027, 4_032_027, 4_052_027]
    );
}

#[test]
fn an_f1_seat_never_goes_to_someone_retired() {
    let d = Season::new("f1-retired");
    for id in [200, 201, 202, 300] {
        driver(&d.c, id);
        driver(&d.pack(), id);
    }
    d.c.execute_batch("UPDATE Staff_DriverData SET HasSuperLicense = 1 WHERE StaffID IN (201, 300)")
        .unwrap();
    hide(&d.c, "200");
    hide(&d.pack(), "201");
    sign(&d.c, 202, PLAYER, 1, 0);
    sign(&d.pack(), 200, RIVAL, 1, 0);
    sign(&d.pack(), 202, RIVAL, 2, 0);
    let due = Due {
        year: 2023,
        from: 2022,
        settings: Default::default(),
    };
    let steps = [CTX_STEP, MARKET, MARKER_STEP];
    apply(&d.c, &due, &d.s, &d.v, Some(&steps)).unwrap();
    assert_eq!(d.contracts(200), [110]);
    assert_eq!(d.contracts(300), [120]);
    assert!(d.contracts(201).is_empty());
    assert_eq!(
        d.numbers("SELECT Retired FROM Staff_GameData WHERE StaffID IN (200, 201) ORDER BY StaffID"),
        [0, 0]
    );
}

const FLAGS: &str = "SELECT d.HasSuperLicense * 100 + d.HasRacedEnoughToJoinF1 * 10 + g.Retired FROM Staff_DriverData d \
     JOIN Staff_GameData g USING (StaffID) WHERE d.StaffID IN (101, 102, 103) ORDER BY d.StaffID";

fn clean_up(d: &Season) {
    let due = Due {
        year: 2023,
        from: 2022,
        settings: Default::default(),
    };
    let flags = MARKET.split("DROP TABLE").next().unwrap();
    apply(&d.c, &due, &d.s, &d.v, Some(&[flags, MARKER_STEP])).unwrap();
}

fn flags(d: &Season, id: i64, license: i64, raced: i64, retired: i64) {
    d.c.execute_batch(&format!(
        "UPDATE Staff_DriverData SET HasSuperLicense = {license}, HasRacedEnoughToJoinF1 = {raced} WHERE StaffID = {id};\
         UPDATE Staff_GameData SET Retired = {retired} WHERE StaffID = {id};"
    ))
    .unwrap();
}

#[test]
fn flags_an_earlier_advance_added_up_are_corrected() {
    let d = Season::new("cleanup");
    flags(&d, 101, -1, -1, -1);
    flags(&d, 102, 2, 2, 2);
    flags(&d, 103, 1, 1, 0);
    clean_up(&d);
    assert_eq!(d.numbers(FLAGS), [0, 121, 110]);
}

#[test]
fn a_healthy_saves_flags_stay_as_they_are() {
    let d = Season::new("healthy");
    flags(&d, 101, 0, 0, 1);
    flags(&d, 102, 1, 2, 0);
    flags(&d, 103, 1, 1, 0);
    let before = d.numbers(FLAGS);
    clean_up(&d);
    assert_eq!(d.numbers(FLAGS), before);
}

#[test]
fn a_seasons_flagged_people_are_exempt_from_the_saves_age_trigger() {
    let d = Season::new("flagged");
    d.c.execute_batch("CREATE TABLE Custom_SW_SeasonStaff (StaffID INTEGER PRIMARY KEY)")
        .unwrap();
    d.lists([201, 102, 103, 104, 105, 106, 107]);
    d.pack()
        .execute_batch("UPDATE Staff_BasicData SET IsGeneratedStaff = 1 WHERE StaffID IN (102, 201)")
        .unwrap();
    driver(&d.c, 900);
    d.c.execute_batch("UPDATE Staff_BasicData SET IsGeneratedStaff = 1 WHERE StaffID IN (102, 900)")
        .unwrap();
    let due = Due {
        year: 2023,
        from: 2022,
        settings: [("market".to_owned(), Value::String("real".into()))]
            .into_iter()
            .collect(),
    };
    d.c.execute_batch(&format!("ATTACH DATABASE '{}' AS s", d.s.display()))
        .unwrap();
    assert!(policy(&d.c, &due).unwrap().contains(&SEASON_STAFF));
    d.c.execute_batch("DETACH DATABASE s").unwrap();
    apply(
        &d.c,
        &due,
        &d.s,
        &d.v,
        Some(&[CTX_STEP, STAFF_STEP, SEASON_STAFF, MARKER_STEP]),
    )
    .unwrap();
    assert_eq!(
        d.numbers("SELECT StaffID FROM Custom_SW_SeasonStaff ORDER BY 1"),
        [102, 201]
    );
}

#[test]
fn a_birth_date_moves_only_forward_from_what_the_last_season_held() {
    let d = Season::new("born");
    let v = opened(&d.v);
    let born = |c: &Connection, id: i64, day: i64| {
        c.execute_batch(&format!(
            "UPDATE Staff_BasicData SET DOB = {day}, DOB_ISO = {day} WHERE StaffID = {id}"
        ))
        .unwrap();
    };
    for (id, held, last, season) in [
        (401, 100, 100, 465),
        (402, 100, 100, 50),
        (403, 100, 300, 665),
        (404, 100, 300, 200),
    ] {
        for (c, day) in [(&d.c, held), (&v, last), (&d.pack(), season)] {
            driver(c, id);
            born(c, id, day);
        }
    }
    let line = IDENTITY
        .lines()
        .find(|l| l.starts_with("UPDATE main.Staff_BasicData AS m SET DOB"))
        .unwrap();
    let due = Due {
        year: 2023,
        from: 2022,
        settings: Default::default(),
    };
    apply(&d.c, &due, &d.s, &d.v, Some(&[CTX_STEP, line, MARKER_STEP])).unwrap();
    let dates = "SELECT DOB FROM Staff_BasicData WHERE StaffID BETWEEN 401 AND 404 AND DOB = CAST(DOB_ISO AS INTEGER) ORDER BY StaffID";
    assert_eq!(d.numbers(dates), [465, 100, 100, 100]);
}

#[test]
fn drivers_the_player_signed_keep_what_they_have_and_their_seats_are_filled() {
    let d = Season::new("signed");
    sign(&d.c, 101, PLAYER, 3, 0);
    sign(&d.c, 102, PLAYER, 5, 3);
    d.c.execute_batch("DELETE FROM Staff_Contracts WHERE StaffID = 103")
        .unwrap();
    sign(&d.c, 103, PLAYER, 1, 0);
    driver(&d.c, 300);
    d.lists([102, 103, 101, 104, 105, 106, 107]);
    d.advance("real");
    assert_eq!(d.contracts(101), [230, 1110]);
    assert_eq!(d.contracts(102), [253, 1120]);
    assert_eq!(d.contracts(103), [210]);
    let grid = d.grid();
    assert_eq!(grid.len(), 7);
    assert_eq!(&grid[..2], [101, 102]);
    assert!(grid.contains(&300) && !grid.contains(&103));
    let mut once = grid.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), 7);
}

#[test]
fn an_ai_signing_holds_a_feeder_driver_only_while_the_market_is_the_games() {
    for (market, seat) in [("game", 101), ("real", 201)] {
        let d = Season::new(market);
        sign(&d.c, 101, RIVAL, 4, 0);
        d.lists([201, 102, 103, 104, 105, 106, 107]);
        d.advance(market);
        assert_eq!(d.grid()[0], seat, "{market}");
    }
}

#[test]
fn a_driver_in_an_f1_race_seat_has_no_feeder_contract() {
    let d = Season::new("promoted");
    sign(&d.c, 101, RIVAL, 1, 0);
    d.lists([101, 102, 103, 104, 105, 106, 107]);
    driver(&d.c, 300);
    d.advance("real");
    assert_eq!(d.contracts(101), [110]);
    assert_eq!(d.grid()[0], 300);
}

#[test]
fn a_create_a_team_signing_is_left_alone() {
    let d = Season::new("cat-junior");
    d.c.execute_batch("UPDATE Player SET TeamID = 32, CustomTeamEnabled = 1")
        .unwrap();
    sign(&d.c, 101, 32, 5, 0);
    d.lists([201, 102, 103, 104, 105, 106, 107]);
    d.advance("real");
    assert_eq!(d.contracts(101), [1110, 3250]);
    assert_eq!(d.grid()[0], 101);
}

#[test]
fn a_hidden_junior_comes_out_when_the_season_newly_lists_them() {
    let d = Season::new("visible");
    let v = opened(&d.v);
    for id in [401, 402] {
        driver(&d.c, id);
        driver(&d.pack(), id);
        driver(&v, id);
    }
    d.c.execute_batch("UPDATE Staff_GameData SET Retired = 1 WHERE StaffID IN (401, 402)")
        .unwrap();
    v.execute_batch("UPDATE Staff_GameData SET Retired = 1 WHERE StaffID IN (401, 402)")
        .unwrap();
    d.pack()
        .execute_batch("UPDATE Staff_GameData SET Retired = 1 WHERE StaffID = 402")
        .unwrap();
    d.lists([101, 102, 103, 104, 105, 106, 107]);
    d.advance("real");
    assert_eq!(
        d.numbers("SELECT Retired FROM Staff_GameData WHERE StaffID IN (401, 402) ORDER BY StaffID"),
        [0, 1]
    );
}

const TRIGGER: &str =
    "CREATE TRIGGER SW_Juniors_Return_OnDay AFTER UPDATE OF Day ON Player_State BEGIN SELECT 1; END";

fn hide(c: &Connection, ids: &str) {
    c.execute_batch(&format!(
        "UPDATE Staff_GameData SET Retired = 1 WHERE StaffID IN ({ids})"
    ))
    .unwrap();
}

#[test]
fn juniors_the_season_still_keeps_back_stay_hidden_unless_the_save_uses_them() {
    let d = Season::new("hidden");
    for id in [401, 402, 403] {
        driver(&d.c, id);
        driver(&d.pack(), id);
    }
    d.c.execute_batch(&format!(
        "{JUNIOR_LIST}; INSERT INTO Custom_SW_Juniors VALUES (401, 2023), (402, 2027);"
    ))
    .unwrap();
    hide(&d.c, "401, 402");
    sign(&d.c, 403, PLAYER, 5, 0);
    d.pack()
        .execute_batch(&format!(
            "INSERT INTO Custom_SW_Juniors VALUES (402, 2025), (403, 2025), (101, 2030); {TRIGGER}"
        ))
        .unwrap();
    hide(&d.pack(), "402, 403, 101");
    d.lists([201, 102, 103, 104, 105, 106, 107]);
    let due = Due {
        year: 2023,
        from: 2022,
        settings: serde_json::Map::new(),
    };
    let steps = [
        CTX_STEP,
        STAFF_STEP,
        LISTED,
        DUE,
        FEEDER_GRID,
        FEEDER_STANDINGS,
        REHIDE,
        MARKER_STEP,
    ];
    apply(&d.c, &due, &d.s, &d.v, Some(&steps)).unwrap();
    assert_eq!(
        d.numbers(
            "SELECT Retired FROM Staff_GameData WHERE StaffID IN (101, 401, 402, 403) ORDER BY StaffID"
        ),
        [1, 0, 1, 0]
    );
    assert_eq!(
        d.numbers("SELECT StaffID * 10000 + ReturnSeason FROM Custom_SW_Juniors ORDER BY 1"),
        [1_012_030, 4_022_025]
    );
    assert_eq!(
        d.numbers("SELECT count(*) FROM sqlite_master WHERE name = 'SW_Juniors_Return_OnDay'"),
        [1]
    );
}

#[test]
fn a_driver_who_retired_in_the_save_stays_retired() {
    let d = Season::new("retired");
    hide(&d.c, "101");
    d.lists([101, 102, 103, 104, 105, 106, 107]);
    driver(&d.c, 300);
    d.advance("real");
    assert_eq!(d.grid()[0], 300);
    assert_eq!(
        d.numbers("SELECT Retired FROM Staff_GameData WHERE StaffID = 101"),
        [1]
    );
}

#[test]
fn a_young_driver_a_season_had_retired_before_the_career_raced_takes_their_seat() {
    let d = Season::new("unraced");
    d.c.execute_batch("DELETE FROM Races_DriverStandings").unwrap();
    hide(&d.c, "101");
    d.lists([101, 102, 103, 104, 105, 106, 107]);
    d.advance("real");
    assert_eq!(d.grid()[0], 101);
    assert_eq!(
        d.numbers("SELECT Retired FROM Staff_GameData WHERE StaffID = 101"),
        [0]
    );
}

#[test]
fn seated_drivers_take_the_seasons_licences_and_a_new_engineer_pairing() {
    let d = Season::new("licence");
    person(&d.c, 900, "Engineer", 0);
    d.c.execute_batch(
        "UPDATE Staff_GameData SET StaffType = 2 WHERE StaffID = 900;\
         INSERT INTO Staff_RaceEngineerDriverAssignments VALUES (900, 101, 5, 3, 1);",
    )
    .unwrap();
    sign(&d.c, 900, 11, 1, 0);
    d.lists([201, 102, 103, 104, 105, 106, 107]);
    d.pack()
        .execute_batch("UPDATE Staff_DriverData SET HasSuperLicense = 1, HasWonF3 = 1 WHERE StaffID = 102")
        .unwrap();
    d.advance("real");
    assert_eq!(
        d.numbers("SELECT HasSuperLicense * 10 + HasWonF3 FROM Staff_DriverData WHERE StaffID = 102"),
        [11]
    );
    assert_eq!(
        d.numbers(
            "SELECT DriverID * 10 + IsCurrentAssignment FROM Staff_RaceEngineerDriverAssignments WHERE RaceEngineerID = 900 ORDER BY 1"
        ),
        [1010, 2011]
    );
}

#[test]
fn a_new_person_whose_id_the_save_has_given_away_gets_another_and_keeps_it() {
    let d = Season::new("align");
    person(&d.c, 500, "Generated", 0);
    d.c.execute_batch(
        "UPDATE Staff_BasicData SET IsGeneratedStaff = 1, DOB_ISO = '1970-01-01' WHERE StaffID = 500",
    )
    .unwrap();
    d.lists([500, 102, 103, 104, 105, 106, 107]);
    d.advance("real");
    let moved = d.grid()[0];
    assert!(moved > 500);
    assert_eq!(d.contracts(moved), [1110]);
    assert!(d.contracts(500).is_empty());

    let other = d.dir.0.join("t.db");
    world(&opened(&other));
    let c = &d.c;
    c.execute_batch(&format!("ATTACH DATABASE '{}' AS s", other.display()))
        .unwrap();
    c.execute_batch(&format!("ATTACH DATABASE '{}' AS v", d.v.display()))
        .unwrap();
    c.execute_batch(
        "INSERT INTO s.Staff_BasicData (StaffID, FirstName, LastName, DOB_ISO) \
         SELECT 600, FirstName, LastName, DOB_ISO FROM main.Staff_BasicData WHERE StaffID = 101",
    )
    .unwrap();
    align(c).unwrap();
    let found: i64 = c
        .query_row("SELECT StaffID FROM s.Staff_BasicData", [], |r| r.get(0))
        .unwrap();
    assert_eq!(found, 101);
}

#[test]
fn a_name_written_another_way_is_the_same_person_and_a_namesake_is_not() {
    let d = Season::new("names");
    let other = d.dir.0.join("t.db");
    world(&opened(&other));
    let c = &d.c;
    c.execute_batch(&format!("ATTACH DATABASE '{}' AS s", other.display()))
        .unwrap();
    c.execute_batch(&format!("ATTACH DATABASE '{}' AS v", d.v.display()))
        .unwrap();
    let plain = "'[STRING_LITERAL:Value=|Will|]', '[STRING_LITERAL:Value=|Stevens|]'";
    let key = "'[StaffName_Forename_Male_Will_sw]', '[StaffName_Surname_Stevens_sw]'";
    c.execute_batch(&format!(
        "INSERT INTO main.Staff_BasicData (StaffID, FirstName, LastName, DOB_ISO, CountryID, IsGeneratedStaff) VALUES \
           (30000, {plain}, '1991-06-28', 1, 1), (2038, 'G', 'Generated', '1970-01-01', 1, 1);\
         INSERT INTO s.Staff_BasicData (StaffID, FirstName, LastName, DOB_ISO, CountryID, IsGeneratedStaff) VALUES \
           (2038, {key}, '1991-06-28', 1, 0), (600, {key}, '1980-01-01', 1, 0), (601, {key}, NULL, 2, 0);"
    ))
    .unwrap();
    align(c).unwrap();
    let ids: Vec<i64> = c
        .prepare("SELECT StaffID FROM s.Staff_BasicData ORDER BY StaffID")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(ids, [600, 601, 30000]);
}

#[test]
fn feeder_weekends_follow_the_season_where_it_differs() {
    let d = Season::new("weekends");
    opened(&d.v)
        .execute_batch("UPDATE Races_Tracks SET IsF2Race = 1, IsF3Race = 0")
        .unwrap();
    d.pack()
        .execute_batch("UPDATE Races_Tracks SET IsF2Race = 0, IsF3Race = 1")
        .unwrap();
    d.lists([101, 102, 103, 104, 105, 106, 107]);
    d.advance("real");
    assert_eq!(
        d.numbers("SELECT IsF2Race * 10 + IsF3Race FROM Races_Tracks"),
        [1]
    );
}

#[test]
fn the_feeder_steps_run_only_for_a_season_with_line_ups_and_before_its_first_feeder_race() {
    let d = Season::new("policy");
    d.c.execute_batch(&format!("ATTACH DATABASE '{}' AS s", d.s.display()))
        .unwrap();
    let due = Due {
        year: 2023,
        from: 2022,
        settings: serde_json::Map::new(),
    };
    let has = |step: &'static str| policy(&d.c, &due).unwrap().contains(&step);
    assert!(has(FEEDER_GRID) && has(FEEDER_STANDINGS) && has(FEEDER_WEEKENDS) && has(LISTED));
    d.c.execute_batch("INSERT INTO Races_FeatureRaceResults VALUES (2023, 2)")
        .unwrap();
    assert!(
        !has(FEEDER_GRID)
            && !has(FEEDER_STANDINGS)
            && !has(FEEDER_WEEKENDS)
            && has(LISTED)
            && has(FEEDER_STALE)
    );
    d.c.execute_batch("DELETE FROM Races_FeatureRaceResults; DROP TABLE s.Custom_SW_Juniors")
        .unwrap();
    assert!(!has(FEEDER_GRID) && !has(LISTED) && !has(VISIBLE));
    d.c.execute_batch("UPDATE s.Swofty_Career SET Value = '2026' WHERE Key = 'year'")
        .unwrap();
    assert!(has(FEEDER_GRID) && has(VISIBLE));
}

#[test]
fn a_save_lists_its_custom_tables_unless_its_feeder_teams_are_old() {
    let dir = Dir::new("tables");
    let path = dir.0.join("save.db");
    let c = opened(&path);
    c.execute_batch(&format!("{SCHEMA} {JUNIOR_LIST}")).unwrap();
    let tables = || {
        crate::games::f1_manager_24::saves::career_type::custom_tables(&std::fs::read(&path).unwrap())
            .unwrap()
    };
    assert_eq!(tables(), ["Custom_SW_Juniors"]);
    c.execute_batch(FEEDER_STALE).unwrap();
    assert!(tables().is_empty());
}

#[test]
fn a_season_pack_with_the_broken_junior_trigger_gives_the_career_the_readable_one() {
    use super::juniors::{NAME, broken, readable};
    let d = Season::new("broken-trigger");
    d.pack().execute_batch(&broken()).unwrap();
    d.lists([101, 102, 103, 104, 105, 106, 107]);
    d.advance("real");
    let held: String =
        d.c.query_row("SELECT sql FROM sqlite_master WHERE name = ?1", [NAME], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(held, readable(broken()));
}

#[test]
fn a_season_change_never_calculates_with_an_engine_supplier() {
    let history: Vec<&str> = include_str!("advance_10_identity.sql")
        .lines()
        .filter(|l| l.contains("Parts_TeamHistory"))
        .collect();
    for (from, to) in [(2020, 2021), (2025, 2026)] {
        let c = Connection::open_in_memory().unwrap();
        let table = "Parts_TeamHistory (SeasonID INTEGER, TeamID INTEGER, EngineManufacturer INTEGER, PRIMARY KEY (SeasonID, TeamID))";
        c.execute_batch(&format!(
            "ATTACH DATABASE ':memory:' AS s; ATTACH DATABASE ':memory:' AS v;\
             CREATE TABLE main.{table}; CREATE TABLE s.{table}; CREATE TABLE v.{table};\
             CREATE TABLE s.Parts_Enum_EngineManufacturers (Value INTEGER PRIMARY KEY);\
             INSERT INTO s.Parts_Enum_EngineManufacturers VALUES (1), (2), (3), (4);\
             CREATE TEMP TABLE _cat (TeamID INTEGER PRIMARY KEY);\
             INSERT INTO temp._cat VALUES (32);\
             CREATE TEMP TABLE _p (k TEXT, v INTEGER);\
             INSERT INTO temp._p VALUES ('from', {from}), ('to', {to});\
             INSERT INTO v.Parts_TeamHistory VALUES ({from}, 1, 2), ({from}, 2, 2), ({from}, 3, 2), ({from}, 32, 2);\
             INSERT INTO s.Parts_TeamHistory VALUES ({from}, 1, 4), ({from}, 2, 4), ({from}, 3, 4), ({to}, 1, 4), ({to}, 2, 4), ({to}, 3, 4);\
             INSERT INTO main.Parts_TeamHistory VALUES ({from}, 1, 3), ({from}, 2, 2), ({from}, 3, 9), ({from}, 32, 3), ({to}, 32, 3);"
        ))
        .unwrap();
        for line in &history {
            c.execute_batch(line).unwrap();
        }
        let used = |season: i64, team: i64| -> i64 {
            c.query_row(
                "SELECT EngineManufacturer FROM main.Parts_TeamHistory WHERE SeasonID = ?1 AND TeamID = ?2",
                [season, team],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!((used(from, 1), used(to, 1)), (3, 3), "edited, {from} to {to}");
        assert_eq!((used(from, 2), used(to, 2)), (4, 4), "untouched, {from} to {to}");
        assert_eq!(
            (used(from, 3), used(to, 3)),
            (4, 4),
            "unknown supplier, {from} to {to}"
        );
        assert_eq!(used(to, 32), 3);
    }
}

#[test]
fn a_season_change_keeps_the_created_team_and_the_team_the_player_manages() {
    for (team, kept, reset) in [(32, "32", "1,9"), (9, "9,32", "1")] {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(&format!(
            "ATTACH DATABASE ':memory:' AS s;\
             CREATE TABLE Player (TeamID INTEGER, CustomTeamEnabled INTEGER);\
             INSERT INTO Player VALUES ({team}, 1);\
             CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY);\
             INSERT INTO Teams VALUES (1), (9), (32);\
             CREATE TABLE Staff_Contracts (StaffID INTEGER, ContractType INTEGER, TeamID INTEGER);\
             CREATE TABLE s.Staff_Contracts (StaffID INTEGER, ContractType INTEGER, TeamID INTEGER);\
             CREATE TABLE s.Staff_GameData (StaffID INTEGER, StaffType INTEGER);\
             CREATE TABLE s.Swofty_Career (Key TEXT, Value TEXT);\
             CREATE TEMP TABLE _p (k TEXT, v TEXT);\
             INSERT INTO temp._p VALUES ('my_drivers', 'keep'), ('your_car', 'follow');"
        ))
        .unwrap();
        c.execute_batch(include_str!("advance_00_ctx.sql")).unwrap();
        let teams = |table: &str| -> String {
            c.query_row(
                &format!(
                    "SELECT group_concat(TeamID) FROM (SELECT TeamID FROM temp.{table} ORDER BY TeamID)"
                ),
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(teams("_keep"), kept);
        assert_eq!(teams("_pace_reset"), reset);
    }
}

#[test]
fn a_season_change_moves_the_design_screen_as_far_as_the_score() {
    let teams = "CREATE TABLE {db}.Parts_TeamExpertise (TeamID INTEGER, PartType INTEGER, PartStat INTEGER,
           Expertise decimal(8,4), SeasonStartExpertise decimal(8,4), NextSeasonExpertise decimal(8,4));
         CREATE TABLE {db}.Parts_Designs_StatValues (DesignID INTEGER, PartStat INTEGER, Value decimal(8,4),
           UnitValue decimal(8,4), DesignFocus decimal(8,4), ExpertiseGain decimal(8,4), ExpertiseEffect decimal(8,4));";
    for (step, off, to, moved) in [
        (PACE, false, 700.0, 0.25),
        (PACE_DELTA, false, 700.0, 0.25),
        (YOUR_CAR, false, 700.0, 0.25),
        (PACE, false, 700.4, 0.2505),
        (PACE_DELTA, false, 700.4, 0.2505),
        (YOUR_CAR, false, 700.4, 0.2505),
        (PACE, true, 700.4, 0.2004),
        (PACE_DELTA, true, 700.4, 0.2004),
        (YOUR_CAR, true, 700.4, 0.2004),
    ] {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("ATTACH ':memory:' AS s; ATTACH ':memory:' AS v")
            .unwrap();
        for db in ["main", "s", "v"] {
            c.execute_batch(&teams.replace("{db}", db)).unwrap();
        }
        c.execute_batch(
            "CREATE TEMP TABLE _pace_reset AS SELECT 1 AS TeamID;
             CREATE TEMP TABLE _pace_follow AS SELECT 1 AS TeamID;
             CREATE TABLE main.Parts_Designs (DesignID INTEGER PRIMARY KEY, TeamID INTEGER, PartType INTEGER);
             CREATE TABLE main.Parts_CarLoadout (TeamID INTEGER, DesignID INTEGER);
             INSERT INTO main.Parts_Designs VALUES (100, 1, 3), (101, 1, 3);
             INSERT INTO main.Parts_CarLoadout VALUES (1, 100);
             INSERT INTO main.Parts_Designs_StatValues VALUES (100, 3, 400, 40, 0.7, 0, 0.3), (101, 3, 400, 40, 0.5, 0, 0.3);
             INSERT INTO main.Parts_TeamExpertise VALUES (1, 3, 3, 500, 500, 500);
             INSERT INTO v.Parts_TeamExpertise VALUES (1, 3, 3, 500, 500, 500);",
        )
        .unwrap();
        c.execute(
            "INSERT INTO s.Parts_TeamExpertise VALUES (1, 3, 3, ?1, ?1, ?1)",
            [to],
        )
        .unwrap();
        c.execute_batch(&paced(step, off)).unwrap();
        let read = |design: i64| -> (f64, f64) {
            c.query_row(
                "SELECT Value, ExpertiseEffect FROM main.Parts_Designs_StatValues WHERE DesignID = ?1",
                [design],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        let (score, effect) = read(100);
        assert!((score - (to - 100.0)).abs() < 1e-9, "{score}");
        assert!(
            (effect - 0.3 - moved).abs() < 1e-9,
            "off {off}, to {to}: {effect}"
        );
        assert_eq!(read(101), (400.0, 0.3));
    }
}

fn stock_season(c: &Connection) -> Vec<&'static str> {
    let due = Due {
        year: 2024,
        from: 2023,
        settings: serde_json::Map::new(),
    };
    policy(c, &due).unwrap()
}

#[test]
fn the_games_own_season_brings_its_feeder_line_ups_and_releases_only_juniors_a_career_holds_back() {
    let c = career(2023, 2024, false);
    c.execute_batch(
        "ATTACH ':memory:' AS s; CREATE TABLE s.Swofty_Career (Key TEXT, Value TEXT);\
         INSERT INTO s.Swofty_Career VALUES ('year', '2024');",
    )
    .unwrap();
    let steps = stock_season(&c);
    for step in [FEEDER_GRID, FEEDER_STANDINGS, VISIBLE] {
        assert!(steps.contains(&step));
    }
    assert!(
        !steps.contains(&DUE),
        "no empty list is made for a career without one"
    );
    c.execute_batch(JUNIOR_LIST).unwrap();
    assert!(stock_season(&c).contains(&DUE));
}

#[test]
fn the_games_own_season_adds_its_feeder_drivers_while_the_market_is_the_games() {
    let d = Season::new("stock");
    d.pack()
        .execute_batch("DROP TABLE Custom_SW_Juniors; UPDATE Swofty_Career SET Value = '2024'")
        .unwrap();
    d.lists([105, 201, 101, 106, 202, 107, 102]);
    let due = Due {
        year: 2024,
        from: 2022,
        settings: [("market".to_owned(), Value::String("game".into()))]
            .into_iter()
            .collect(),
    };
    let steps = [CTX_STEP, STAFF_STEP, FEEDER_GRID, FEEDER_STANDINGS, MARKER_STEP];
    apply(&d.c, &due, &d.s, &d.v, Some(&steps)).unwrap();
    assert_eq!(d.grid(), [105, 201, 101, 106, 202, 107, 102]);
}

#[test]
fn only_2024_falls_back_to_the_games_own_data() {
    let d = Dir::new("stock-pack");
    let build = crate::games::f1_manager_24::build::build_dir(&d.0);
    std::fs::create_dir_all(&build).unwrap();
    let stock = pack(&d.0, 2024);
    let built = Built {
        stock_career: Some(stock.clone()),
        ..Built::default()
    };
    crate::write_json(&build.join(SAVED_FILE), &built).unwrap();
    let packs = built_packs(&d.0);
    assert_eq!(packs(2024), Some(stock));
    assert_eq!((packs(2023), packs(2027)), (None, None));
}

fn save_due(d: &Dir, from: i64, season: i64) -> PathBuf {
    let db = d.0.join("career.db");
    std::fs::remove_file(&db).ok();
    let c = opened(&db);
    c.execute_batch(SCHEMA).unwrap();
    c.execute_batch(&format!(
        "INSERT INTO Swofty_Career VALUES ('career', 'swofty.f1m-seasons-{from}/{from}'), ('year', '{from}');\
         INSERT INTO Player_State VALUES ({season});"
    ))
    .unwrap();
    let marker = json!({ "start": from, "settings": settings(), "applied": from });
    c.execute(
        "INSERT INTO Swofty_Career VALUES (?1, ?2)",
        rusqlite::params![ROW, marker.to_string()],
    )
    .unwrap();
    drop(c);
    let bytes = std::fs::read(&db).unwrap();
    let path = d.0.join("save0.sav");
    std::fs::write(&path, career_file([&bytes, &bytes, &bytes])).unwrap();
    path
}

#[test]
fn missing_games_own_data_is_not_called_a_season_pack() {
    let d = Dir::new("stock-said");
    let left = |from, season, have: Option<i64>| {
        let path = save_due(&d, from, season);
        let packs = |year| (Some(year) == have).then(|| d.0.join("unused.db"));
        match advance_save_while(&d.0, &path, &packs, &|| false).unwrap() {
            Outcome::Left(why) => why,
            other => panic!("{other:?}"),
        }
    };
    let why = left(2023, 2024, Some(2023));
    assert!(
        why.starts_with("the game's own 2024 data could not be prepared"),
        "{why}"
    );
    let why = left(2024, 2025, Some(2025));
    assert!(
        why.starts_with("the game's own 2024 data the career was last on"),
        "{why}"
    );
    let why = left(2025, 2026, None);
    assert!(why.starts_with("the 2026 season pack is not built"), "{why}");
}

#[test]
fn an_end_year_saved_as_a_decimal_still_ends_the_career_there() {
    for (end, season, due) in [
        (json!("2025.0"), 2025, true),
        (json!("2025.0"), 2026, false),
        (json!(2023.0), 2024, false),
    ] {
        let c = career(2022, season, false);
        let marker = json!({ "start": 2022, "settings": { "end_year": end }, "applied": 2022 });
        c.execute(
            "UPDATE Swofty_Career SET Value = ?1 WHERE Key = ?2",
            rusqlite::params![marker.to_string(), ROW],
        )
        .unwrap();
        assert_eq!(
            matches!(look(&c).unwrap(), Look::Due(_)),
            due,
            "{end} in {season}"
        );
    }
}

#[test]
fn a_new_career_snapshots_options_the_addon_declares_as_records() {
    let d = Dir::new("option-records");
    std::fs::create_dir_all(d.0.join("registry")).unwrap();
    std::fs::write(
        d.0.join("registry/options.json"),
        json!({ "records": [
            { "registry": "option", "key": "progressive", "data": { "type": "toggle", "default": true } },
            { "registry": "option", "key": "end_year", "data": { "type": "slider", "default": 2026 } },
            { "registry": "option", "key": "market", "data": { "default": "game" } }
        ] })
        .to_string(),
    )
    .unwrap();
    let mut declared = addon(&[("market", "real")], &[]);
    declared.dir = d.0.clone();
    declared.saved.insert("end_year".into(), json!(2025.0));
    let marker = snapshot(&declared, 2022).unwrap();
    assert_eq!(
        marker["settings"],
        json!({ "progressive": "true", "end_year": "2025.0", "market": "real" })
    );
}
