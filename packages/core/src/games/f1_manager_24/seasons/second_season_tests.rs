use rusqlite::Connection;

use super::second_season::{repair, repair_later};

const TODAY: i64 = 44197;

fn career(extra: &str) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Swofty_Career (Key TEXT PRIMARY KEY, Value TEXT);
         INSERT INTO Swofty_Career VALUES ('career', 'swofty.f1m-seasons-2020/2020');
         CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER);
         CREATE TABLE Races_Templates (TrackID INTEGER PRIMARY KEY, WeekOfYear INTEGER, WeekendType INTEGER,
           StartingWeekDay INTEGER, TemperatureMin REAL, TemperatureMax REAL, Disabled INTEGER);
         CREATE TABLE Races (RaceID INTEGER PRIMARY KEY AUTOINCREMENT, SeasonID INTEGER, Day INTEGER, TrackID INTEGER,
           State INTEGER, RainPractice REAL, TemperaturePractice REAL, WeatherStatePractice INTEGER,
           RainQualifying REAL, TemperatureQualifying REAL, WeatherStateQualifying INTEGER, RainRace REAL,
           TemperatureRace REAL, WeatherStateRace INTEGER, WeekendType INTEGER);
         CREATE TABLE Races_PracticeResults (RaceID INTEGER);
         CREATE TABLE Races_QualifyingResults (RaceID INTEGER);
         CREATE TABLE Races_Results (RaceID INTEGER);
         CREATE TABLE Sponsorship_RaceBonuses (RaceID INTEGER);
         CREATE TABLE Parts_InspectionResults (RaceID INTEGER);
         CREATE TABLE Save_Weekend (RaceID INTEGER);
         CREATE TABLE Seasons_Deadlines (SeasonID INTEGER, DeadlineType INTEGER, Day INTEGER,
           PRIMARY KEY (SeasonID, DeadlineType, Day));
         CREATE TABLE Seasons_PreSeasonTesting (PeriodID INTEGER, TrackID INTEGER, WeeksBeforeFirstRace INTEGER,
           FirstDayOfWeek INTEGER, Length INTEGER);
         INSERT INTO Seasons_PreSeasonTesting VALUES (1, 2, 1, 3, 3);",
    )
    .unwrap();
    c.execute("INSERT INTO Player_State VALUES (?1, 2021)", [TODAY])
        .unwrap();
    for track in (1..=26).chain([38]) {
        c.execute(
            "INSERT INTO Races_Templates VALUES (?1, 30, 0, 4, 10, 20, 0)",
            [track],
        )
        .unwrap();
    }
    for (n, track) in [9, 12, 10, 5, 13, 14, 24, 2, 21].into_iter().enumerate() {
        c.execute(
            "INSERT INTO Races (SeasonID, Day, TrackID, State, TemperatureRace) VALUES (2021, ?1, ?2, 0, 31)",
            [44381 + 14 * n as i64, track],
        )
        .unwrap();
    }
    for n in 0..8 {
        c.execute(
            "INSERT INTO Seasons_Deadlines VALUES (2021, 16, ?1)",
            [44381 + 22 * n],
        )
        .unwrap();
    }
    c.execute_batch(
        "INSERT INTO Seasons_Deadlines VALUES (2021, 1, 44367), (2021, 11, 44371), (2021, 12, 44373),
           (2021, 15, 44197);",
    )
    .unwrap();
    c.execute_batch(extra).unwrap();
    c
}

fn days(c: &Connection, q: &str) -> Vec<i64> {
    c.prepare(q)
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

const CALENDAR: &str = "SELECT Day FROM Races WHERE SeasonID = 2021 ORDER BY Day";

#[test]
fn a_2020_career_gets_the_2021_calendar_once() {
    let c = career("");
    let mut facts = Vec::new();
    assert!(repair(&c, &mut facts).unwrap() > 0);
    assert_eq!(facts.len(), 1);
    let races = days(&c, CALENDAR);
    assert_eq!((races.len(), races[0], races[16]), (17, 44283, 44542));
    let kind = |k: i64| {
        days(
            &c,
            &format!("SELECT Day FROM Seasons_Deadlines WHERE DeadlineType = {k} ORDER BY Day"),
        )
    };
    assert_eq!(kind(1), [44270]);
    assert_eq!(kind(11), [44273]);
    assert_eq!(kind(12), [44275]);
    assert_eq!(kind(15), [44197]);
    let periods = kind(16);
    assert_eq!((periods.len(), periods[0], periods[7]), (8, 44276, 44528));
    assert_eq!(
        days(
            &c,
            "SELECT CAST(TemperatureRace AS INTEGER) FROM Races WHERE TrackID = 2"
        ),
        [31]
    );
    assert_eq!(repair(&c, &mut facts).unwrap(), 0);
    assert_eq!(days(&c, CALENDAR), races);
}

#[test]
fn other_careers_and_started_seasons_are_left_alone() {
    for extra in [
        "UPDATE Swofty_Career SET Value = 'swofty.f1m-seasons-2019/2019'",
        "CREATE TABLE Swofty_Lineage (CareerID TEXT)",
        "UPDATE Player_State SET CurrentSeason = 2020",
        "INSERT INTO Races_PracticeResults SELECT RaceID FROM Races LIMIT 1",
        "UPDATE Races SET State = 2 WHERE TrackID = 9",
        "UPDATE Races SET TrackID = 1 WHERE TrackID = 9",
        "UPDATE Player_State SET Day = 44270",
    ] {
        let c = career(extra);
        let before = days(&c, CALENDAR);
        assert_eq!(repair(&c, &mut Vec::new()).unwrap(), 0, "{extra}");
        assert_eq!(days(&c, CALENDAR), before, "{extra}");
    }
}

const SHORT: &str = "UPDATE Races_Templates SET Disabled = TrackID NOT IN (2, 5, 9, 10, 12, 13, 14, 21, 24)";
const ENABLED: &str = "SELECT count(*) FROM Races_Templates WHERE Disabled = 0";

fn short(extra: &str) -> Connection {
    career(&format!("{SHORT};{extra}"))
}

#[test]
fn a_later_year_gets_the_templates_once_and_keeps_its_races() {
    for year in [
        "UPDATE Player_State SET Day = 44180, CurrentSeason = 2020",
        "UPDATE Player_State SET Day = 44300",
        "UPDATE Player_State SET Day = 44800, CurrentSeason = 2022",
    ] {
        let c = short(year);
        let before = days(&c, CALENDAR);
        let mut facts = Vec::new();
        assert!(repair_later(&c, &mut facts).unwrap() > 0, "{year}");
        assert_eq!(days(&c, ENABLED), [17], "{year}");
        assert_eq!(days(&c, CALENDAR), before, "{year}");
        assert_eq!(repair_later(&c, &mut facts).unwrap(), 0, "{year}");
        assert_eq!(facts.len(), 1);
    }
}

#[test]
fn a_2020_season_gets_the_trigger_and_it_fires_after_the_last_round() {
    let c = short("UPDATE Player_State SET Day = 43900, CurrentSeason = 2020");
    assert_eq!(repair_later(&c, &mut Vec::new()).unwrap(), 1);
    assert_eq!(repair_later(&c, &mut Vec::new()).unwrap(), 0);
    c.execute("UPDATE Player_State SET Day = 44179", []).unwrap();
    assert_eq!(days(&c, ENABLED), [9]);
    c.execute("UPDATE Player_State SET Day = 44180", []).unwrap();
    assert_eq!(days(&c, ENABLED), [17]);
}

#[test]
fn other_templates_and_careers_are_left_alone() {
    for extra in [
        "UPDATE Races_Templates SET Disabled = 0 WHERE TrackID = 1",
        "UPDATE Races_Templates SET Disabled = 1 WHERE TrackID = 9",
        "UPDATE Swofty_Career SET Value = 'swofty.f1m-seasons-2019/2019'",
        "CREATE TABLE Swofty_Lineage (CareerID TEXT)",
    ] {
        let c = short(extra);
        let before = days(&c, ENABLED);
        assert_eq!(repair_later(&c, &mut Vec::new()).unwrap(), 0, "{extra}");
        assert_eq!(days(&c, ENABLED), before, "{extra}");
    }
}
