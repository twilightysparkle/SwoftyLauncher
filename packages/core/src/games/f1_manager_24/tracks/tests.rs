use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::{Value, json};
use swofty_formats::unreal::iostore::{Container, StoreEntry};
use swofty_formats::unreal::locres::{Entry, LocMeta, LocRes, key_hash};
use swofty_formats::unreal::zen::Package as Zen;

use super::*;
use crate::games::NotReady;
use crate::games::f1_manager_24::build::addons::Kind;
use crate::games::f1_manager_24::build::records::Resolved;
use crate::games::f1_manager_24::build::stock::{self, Paks, Stock};
use crate::games::f1_manager_24::volta;

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("swofty-f1m-tracks-{tag}-{}-{n}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, rel: &str, bytes: &[u8]) {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn addon(dir: &Path) -> OnAddon {
    OnAddon {
        id: "swofty.f1m-bahrain-reverse".into(),
        name: "Bahrain Reverse".into(),
        version: "0.1.0".into(),
        author: "Swofty".into(),
        kinds: vec![Kind::Track],
        entry: None,
        option_list: Vec::new(),
        saved: Default::default(),
        dir: dir.to_path_buf(),
        native: Vec::new(),
        paks: Vec::new(),
        career_look: None,
        custom_team: false,
        requires: Vec::new(),
    }
}

fn record(on: &OnAddon, data: Value) -> Record {
    Record::new(
        on,
        (0, 0),
        "track",
        "bahrain-reverse",
        data,
        "registry/track.json",
    )
}

fn planned<'a>(r: &'a Record, on: &'a OnAddon) -> Planned<'a> {
    let track: Track = serde_json::from_value(r.data.clone()).unwrap();
    Planned {
        record: r,
        slot: track.slots().unwrap().0,
        base: track.slots().unwrap().1,
        track,
        addon: on,
        index: 0,
        line: OnceCell::new(),
    }
}

fn schema() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../../games/f1_manager_24/std/schemas/track.json"
    ))
    .unwrap()
}

fn keys(v: &Value) -> Vec<String> {
    v["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_slots_are_the_schemas_in_id_order() {
    let schema = schema();
    let p = &schema["properties"];
    let all: Vec<String> = SLOTS
        .iter()
        .map(|s| s.key)
        .chain(["new"])
        .map(str::to_owned)
        .collect();
    let raced: Vec<String> = SLOTS
        .iter()
        .filter(|s| s.raced)
        .map(|s| s.key.to_owned())
        .collect();
    assert_eq!(keys(&p["slot"]), all);
    assert_eq!(keys(&p["base"]), raced);
    assert_eq!(keys(&p["calendar"]["properties"]["replaces"]), raced);
    for (i, s) in SLOTS.iter().enumerate() {
        assert_eq!(s.id as usize, i + 1, "{}", s.key);
    }
    assert_eq!(SLOTS.iter().filter(|s| !s.raced).count(), 2);
}

#[test]
fn the_schema_takes_cooked_levels_by_package_name() {
    use crate::games::f1_manager_24::build::schema::check;
    let schema = schema();
    let with =
        |levels: Value| json!({ "slot": "new", "id": 36, "base": "bahrain", "name": "X", "levels": levels });
    let jerez = "/Game/SwoftyTracks/Jerez/Lvl_Jerez";
    assert_eq!(check(&schema, &with(json!({ "add": [jerez] }))), Ok(()));
    assert_eq!(
        check(&schema, &with(json!({ "add": [jerez], "keep": [] }))),
        Ok(())
    );
    assert!(check(&schema, &with(json!({ "add": [] }))).is_err());
    assert!(check(&schema, &with(json!({ "keep": ["Lighting"] }))).is_err());
    assert!(
        check(
            &schema,
            &with(json!({ "add": ["/Game/Swofty.Tracks/Lvl_Jerez"] }))
        )
        .is_err()
    );
    for bad in [
        "/Engine/Lvl_Jerez",
        "/Game//Jerez/Lvl_Jerez",
        "/Game/SwoftyTracks/Jerez/",
        "/Game/",
        "/Game",
    ] {
        assert!(check(&schema, &with(json!({ "add": [bad] }))).is_err(), "{bad}");
        assert!(!tiles::level_name_ok(bad), "{bad}");
    }
    assert!(tiles::level_name_ok(jerez));
    let track: Track = serde_json::from_value(with(json!({ "add": [jerez] }))).unwrap();
    assert_eq!(track.levels.unwrap().keep(), ["Lighting_High", "Lighting_Mobile"]);
}

#[test]
fn the_schema_takes_a_cameras_file() {
    use crate::games::f1_manager_24::build::schema::check;
    let schema = schema();
    let with = |cameras: Value| json!({ "slot": "new", "id": 36, "base": "bahrain", "name": "X", "cameras": cameras });
    assert_eq!(check(&schema, &with(json!("cameras/jerez.cameras.json"))), Ok(()));
    assert!(check(&schema, &with(json!("cameras/jerez.txt"))).is_err());
    assert!(check(&schema, &with(json!(3))).is_err());
    let track: Track = serde_json::from_value(with(json!("cameras/x.json"))).unwrap();
    assert_eq!(track.cameras.as_deref(), Some("cameras/x.json"));
    let track: Track =
        serde_json::from_value(json!({ "slot": "new", "id": 29, "base": "bahrain", "name": "X" })).unwrap();
    assert_eq!(track.cameras, None);
}

#[test]
fn a_track_runs_its_sessions_by_day_or_night() {
    use crate::games::f1_manager_24::build::schema::check;
    let schema = schema();
    let with =
        |time: Value| json!({ "slot": "new", "id": 36, "base": "bahrain", "name": "X", "time_of_day": time });
    let read = |v: Value| serde_json::from_value::<Track>(v).unwrap().time_of_day;
    for (time, want) in [("day", TimeOfDay::Day), ("night", TimeOfDay::Night)] {
        assert_eq!(check(&schema, &with(json!(time))), Ok(()), "{time}");
        assert_eq!(read(with(json!(time))), Some(want));
    }
    for bad in [json!("dusk"), json!("Day"), json!(true)] {
        assert!(check(&schema, &with(bad.clone())).is_err(), "{bad}");
    }
    assert_eq!(
        read(json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "X" })),
        None
    );
}

#[test]
fn a_slot_names_its_level() {
    let s = Slot::by_key("montreal").unwrap();
    assert_eq!(
        s.package(),
        "/Game/Circuits/GillesVilleneuve/Lvl_GillesVilleneuve"
    );
    assert_eq!(
        s.level(),
        "F1Manager24/Content/Circuits/GillesVilleneuve/Lvl_GillesVilleneuve.umap"
    );
    assert_eq!(Slot::by_key("nowhere"), None);
}

#[test]
fn a_new_id_is_count_or_a_swofty_name_with_its_own_level() {
    let count = Slot::new_id(COUNT_ID).unwrap();
    assert_eq!((count.name, count.key, count.raced), ("COUNT", "new_27", false));
    assert!(count.is_new() && !count.native());
    let s = Slot::new_id(29).unwrap();
    assert_eq!(s.name, "Swofty29");
    assert_eq!(s.package(), "/Game/Circuits/Swofty29/Lvl_Swofty29");
    assert!(s.native());
    assert!(std::ptr::eq(s, Slot::new_id(29).unwrap()));
    assert_eq!(Slot::new_id(LAST_ID).unwrap().name, "Swofty127");
    for no in [0, 26, MAX_ID, LAST_ID + 1] {
        assert_eq!(Slot::new_id(no), None, "{no}");
    }
    let track = |v: Value| {
        serde_json::from_value::<Track>(v)
            .unwrap()
            .slots()
            .map(|(s, _)| s.id)
    };
    assert_eq!(
        track(json!({ "slot": "new", "id": 29, "base": "bahrain", "name": "T" })).unwrap(),
        29
    );
    assert!(track(json!({ "slot": "new", "base": "bahrain", "name": "T" })).is_err());
    assert!(track(json!({ "slot": "new", "id": 28, "base": "bahrain", "name": "T" })).is_err());
    assert!(!SLOTS.iter().any(Slot::is_new));
}

#[test]
fn a_track_reads_its_layout() {
    let read = |v: Value| serde_json::from_value::<Track>(v).unwrap().layout();
    let base = json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "X" });
    assert_eq!(read(base.clone()), Layout::Base);
    let mut v = base.clone();
    v["layout"] = json!("reverse");
    assert_eq!(read(v.clone()), Layout::Reverse);
    v["layout"] = json!("lines/x.bin");
    assert_eq!(read(v), Layout::File("lines/x.bin".into()));
}

fn stock_db(dir: &Dir) -> Vec<u8> {
    let path = dir.0.join("stock.db");
    std::fs::remove_file(&path).ok();
    let c = Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE TABLE Races_Tracks (TrackID INTEGER PRIMARY KEY, Name TEXT, CountryID INTEGER, Laps INTEGER,
            FirstRace INTEGER, TrackLength REAL, TypeOfTrack INTEGER, FastestLap REAL, FastestLapDriverID INTEGER NOT NULL, FastestLapYear INTEGER,
            SafetyCarChance REAL, PitLaneTimeLoss REAL, GreenFlagTimeLoss REAL, SafetyCarTimeLoss REAL,
            StartFinishLineOffset REAL, SprintLaps INTEGER, ProfileText TEXT, LastWinner INTEGER, LastPolePosition INTEGER,
            MostWins INTEGER, IsF2Race INTEGER, IsF3Race INTEGER);
         CREATE TABLE Staff_DriverData (StaffID INTEGER PRIMARY KEY);
         INSERT INTO Staff_DriverData VALUES (259), (1), (10);
         INSERT INTO Races_Tracks VALUES (2, 'Bahrain', 12, 57, 2004, 5.412, 2, 91.447, 259, 2005, 0.71, 22, 20, 16, 0.246, 19, 'p', 1, 2, 3, 1, 1);
         INSERT INTO Races_Tracks VALUES (16, 'Sochi', 139, 53, 2014, 5.848, 2, 95.761, 1, 2019, 0.86, 26, 24, 17, 0, 18, 's', 1, 2, 3, 0, 0);
         CREATE TABLE Races_Templates (TrackID INTEGER PRIMARY KEY, RainMin REAL, RainMax REAL, TemperatureMin REAL,
            TemperatureMax REAL, WeekOfYear INTEGER, TemperatureSkew REAL, WeekendType INTEGER,
            StartingWeekDay INTEGER, Disabled INTEGER NOT NULL DEFAULT 0);
         INSERT INTO Races_Templates VALUES (2, 0, 0, 18.9, 26.2, 8, 0, 0, 3, 0);
         CREATE TABLE Parts_RecommendedTrackStats (TrackID INTEGER, CarStat INTEGER, IsCrucial INTEGER,
            FOREIGN KEY (TrackID) REFERENCES Races_Tracks (TrackID));
         INSERT INTO Parts_RecommendedTrackStats VALUES (2, 1, 1), (2, 4, 0), (16, 9, 1);
         CREATE TABLE Races_Strategies (StrategyID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, DriverID INTEGER,
            StintID INTEGER, TrackID INTEGER, EndingLap INTEGER, FOREIGN KEY (TrackID) REFERENCES Races_Tracks (TrackID));
         INSERT INTO Races_Strategies VALUES (1, 7, 1, 2, 20), (2, 7, 2, 2, 57), (3, 7, 1, 16, 53);
         CREATE TABLE Races (RaceID INTEGER PRIMARY KEY, SeasonID INTEGER, TrackID INTEGER,
            FOREIGN KEY (TrackID) REFERENCES Races_Tracks (TrackID));
         INSERT INTO Races VALUES (27, 2021, 2), (18, 2021, 16), (40, 2019, 16);
         CREATE TABLE Races_Results (RaceID INTEGER, FinishingPos INTEGER, DriverID INTEGER,
            FOREIGN KEY (RaceID) REFERENCES Races (RaceID));
         INSERT INTO Races_Results VALUES (27, 1, 7), (40, 1, 7);
         CREATE TABLE Player_Record (FirstWinTrackID INTEGER, FOREIGN KEY (FirstWinTrackID) REFERENCES Races_Tracks (TrackID));
         INSERT INTO Player_Record VALUES (2);
         CREATE TABLE Board_Confidence_RaceHistory (Day INTEGER PRIMARY KEY NOT NULL, TrackID INTEGER NOT NULL,
            Performance INTEGER NOT NULL, FOREIGN KEY (TrackID) REFERENCES Races_Tracks (TrackID));
         INSERT INTO Board_Confidence_RaceHistory VALUES (45550, 2, 3);",
    )
    .unwrap();
    drop(c);
    std::fs::read(path).unwrap()
}

fn track_tables(dir: &Dir) -> Vec<tables::Table> {
    let path = dir.0.join("tables.db");
    std::fs::write(&path, stock_db(dir)).unwrap();
    tables::track_tables(&Connection::open(path).unwrap()).unwrap()
}

fn applied(dir: &Dir, changes: &[Named]) -> Connection {
    let out = volta::apply(&stock_db(dir), changes, &dir.0.join("work")).unwrap();
    assert!(out.failed.is_empty(), "{:?}", out.failed);
    let path = dir.0.join("out.db");
    std::fs::write(&path, &out.db).unwrap();
    Connection::open(path).unwrap()
}

#[test]
fn a_free_slot_takes_its_base_rows_and_stays_out_of_the_calendar() {
    let dir = Dir::new("free");
    let on = addon(&dir.0);
    let r = record(
        &on,
        json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "Bahrain Reverse", "laps": 50,
        "db": { "SafetyCarChance": 0.5 } }),
    );
    let c = applied(&dir, &database(&planned(&r, &on), &track_tables(&dir)));
    let row: (String, i64, i64, i64, f64, f64, i64) = c
        .query_row(
            "SELECT Name, CountryID, Laps, FirstRace, TrackLength, SafetyCarChance, IsF2Race FROM Races_Tracks \
             WHERE TrackID = 43",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .unwrap();
    assert_eq!(row, ("Swofty43".into(), 12, 50, 2004, 5.412, 0.5, 1));
    let templates: Vec<(i64, i64, i64)> = c
        .prepare("SELECT TrackID, WeekOfYear, Disabled FROM Races_Templates ORDER BY TrackID")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(templates, vec![(2, 8, 0), (43, 8, 1)]);
    let stats: Vec<(i64, i64)> = c
        .prepare(
            "SELECT CarStat, IsCrucial FROM Parts_RecommendedTrackStats WHERE TrackID = 43 ORDER BY CarStat",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(stats, vec![(1, 1), (4, 0)]);
    let strategies: Vec<(i64, i64, i64, i64)> = c
        .prepare("SELECT StrategyID, StintID, TrackID, EndingLap FROM Races_Strategies ORDER BY StrategyID")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(
        strategies,
        vec![
            (1, 1, 2, 20),
            (2, 2, 2, 57),
            (3, 1, 16, 53),
            (4, 1, 43, 18),
            (5, 2, 43, 50)
        ]
    );
    let races: Vec<i64> = c
        .prepare("SELECT RaceID FROM Races ORDER BY RaceID")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(races, vec![18, 27, 40], "the stock Sochi races stay");
}

#[test]
fn the_track_tables_are_the_ones_keyed_by_track_id() {
    let dir = Dir::new("tables");
    let got = track_tables(&dir);
    let want = [
        ("Parts_RecommendedTrackStats", vec!["CarStat", "IsCrucial"]),
        ("Races_Strategies", vec!["DriverID", "StintID", "EndingLap"]),
    ];
    let want: Vec<tables::Table> = want
        .into_iter()
        .map(|(name, columns)| tables::Table {
            name: name.into(),
            columns: columns.into_iter().map(String::from).collect(),
        })
        .collect();
    assert_eq!(got, want);
}

#[test]
fn a_track_never_takes_a_stock_race_off_the_calendar() {
    let dir = Dir::new("replaces");
    let on = addon(&dir.0);
    let r = record(
        &on,
        json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "Bahrain Reverse",
        "calendar": { "replaces": "bahrain" } }),
    );
    let cx_stock = Paks::new(Path::new("/nonexistent"));
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &cx_stock,
        on: std::slice::from_ref(&on),
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: None,
    };
    let mut out = Out::default();
    Tracks.apply(std::slice::from_ref(&r), &cx, &mut out);
    assert_eq!(out.dropped.len(), 1);
    assert!(
        out.dropped[0].text.contains("calendar.replaces"),
        "{:?}",
        out.dropped[0].text
    );

    let r = record(
        &on,
        json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "Bahrain Reverse",
        "calendar": { "sprint": true } }),
    );
    let c = applied(&dir, &database(&planned(&r, &on), &track_tables(&dir)));
    let templates: Vec<(i64, i64, i64, i64, f64)> = c
        .prepare("SELECT TrackID, WeekOfYear, WeekendType, Disabled, TemperatureMax FROM Races_Templates ORDER BY TrackID")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(templates, vec![(2, 8, 0, 0, 26.2), (43, 8, 1, 1, 26.2)]);
}

/// The stock fixture as a career save in 2025: Bahrain's lap record is the career's, and the player has a race in the
/// Sochi slot that hasn't run.
fn save(dir: &Dir) -> Connection {
    let path = dir.0.join("save.db");
    std::fs::write(&path, stock_db(dir)).unwrap();
    let c = Connection::open(path).unwrap();
    c.execute_batch(
        "CREATE TABLE Player_State (CurrentSeason INTEGER, Day INTEGER);
         INSERT INTO Player_State VALUES (2025, 45737);
         UPDATE Races_Tracks SET FastestLap = 90.5, FastestLapDriverID = 10, FastestLapYear = 2025 WHERE TrackID = 2;
         INSERT INTO Races_Tracks (TrackID, Name, FastestLapDriverID) VALUES (43, 'Swofty43', 1);
         INSERT INTO Races VALUES (160, 2025, 43);",
    )
    .unwrap();
    c
}

fn rows<T: rusqlite::types::FromSql>(c: &Connection, sql: &str) -> Vec<T> {
    c.prepare(sql)
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

#[test]
fn a_record_holder_the_database_lacks_falls_back_to_the_bases_then_the_lowest() {
    let dir = Dir::new("holder");
    let on = addon(&dir.0);
    let build = |id: u32, holder: Option<i64>| {
        let db = holder.map_or(json!({}), |h| json!({ "FastestLapDriverID": h }));
        let r = record(
            &on,
            json!({ "slot": "new", "id": id, "base": "bahrain", "name": "T", "laps": 50, "db": db }),
        );
        applied(&dir, &database(&planned(&r, &on), &track_tables(&dir)))
    };
    let holder = |c: &Connection, id: u32| {
        rows::<i64>(
            c,
            &format!("SELECT FastestLapDriverID FROM Races_Tracks WHERE TrackID = {id}"),
        )[0]
    };
    assert_eq!(holder(&build(43, Some(10)), 43), 10, "a real holder stays");
    assert_eq!(
        holder(&build(44, Some(257)), 44),
        259,
        "a missing one takes the base's"
    );
    assert_eq!(holder(&build(45, None), 45), 259);
}

#[test]
fn a_save_without_the_record_holder_takes_a_valid_one() {
    let dir = Dir::new("saveholder");
    let c = save(&dir);
    let track: Track = serde_json::from_value(
        json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "Fuji", "laps": 50,
        "db": { "FastestLapDriverID": 257 } }),
    )
    .unwrap();
    let holder = |c: &Connection| {
        rows::<i64>(
            c,
            "SELECT FastestLapDriverID FROM Races_Tracks WHERE TrackID = 43",
        )[0]
    };
    prepare_save(&c, &track).unwrap();
    assert_eq!(
        holder(&c),
        10,
        "the base's holder, as the pack's is not in the save"
    );
    c.execute_batch("DELETE FROM Staff_DriverData WHERE StaffID = 10; UPDATE Races_Tracks SET FastestLapDriverID = 257 WHERE TrackID = 43")
        .unwrap();
    prepare_save(&c, &track).unwrap();
    assert_eq!(holder(&c), 1, "the lowest StaffID when the base's is gone too");
}

#[test]
fn a_career_save_takes_the_slots_rows_and_keeps_its_own() {
    let dir = Dir::new("save");
    let c = save(&dir);
    let track: Track = serde_json::from_value(
        json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "Bahrain Reverse",
        "laps": 50 }),
    )
    .unwrap();
    prepare_save(&c, &track).unwrap();
    let row = |c: &Connection| -> (i64, i64, f64, i64, f64) {
        c.query_row(
            "SELECT CountryID, Laps, FastestLap, FastestLapYear, SafetyCarChance FROM Races_Tracks WHERE TrackID = 43",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap()
    };
    assert_eq!(row(&c), (12, 50, 90.5, 2025, 0.71));
    let templates =
        "SELECT TrackID || ':' || WeekOfYear || ':' || Disabled FROM Races_Templates ORDER BY TrackID";
    assert_eq!(rows::<String>(&c, templates), vec!["2:8:0", "43:8:1"]);
    assert_eq!(
        rows::<i64>(&c, "SELECT RaceID FROM Races ORDER BY RaceID"),
        vec![18, 27, 40, 160]
    );
    assert_eq!(
        rows::<i64>(
            &c,
            "SELECT CarStat FROM Parts_RecommendedTrackStats WHERE TrackID = 43 ORDER BY CarStat"
        ),
        vec![1, 4]
    );
    assert_eq!(
        rows::<i64>(&c, "SELECT TrackID FROM Board_Confidence_RaceHistory"),
        vec![2]
    );

    c.execute_batch(
        "UPDATE Races_Tracks SET FastestLap = 99.9, SafetyCarChance = 0.2 WHERE TrackID = 43;
         UPDATE Races_Templates SET Disabled = 0 WHERE TrackID = 43;",
    )
    .unwrap();
    prepare_save(&c, &track).unwrap();
    assert_eq!(row(&c), (12, 50, 99.9, 2025, 0.2));
    assert_eq!(rows::<String>(&c, templates), vec!["2:8:0", "43:8:0"]);
    assert_eq!(
        rows::<i64>(
            &c,
            "SELECT count(*) FROM Parts_RecommendedTrackStats WHERE TrackID = 43"
        ),
        vec![2]
    );
}

#[test]
fn names_and_pictures_become_runtime_records() {
    let dir = Dir::new("pictures");
    dir.file("art/medium.svg", b"<svg/>");
    dir.file("art/flag.svg", b"<svg id='flag'/>");
    let on = addon(&dir.0);
    let r = record(
        &on,
        json!({ "slot": "new", "id": 43, "base": "bahrain", "layout": "reverse", "name": "Bahrain Reverse",
        "country": "Bahrain", "minimap": { "medium": "art/medium.svg" },
        "art": { "flag": "art/flag.svg", "header": "../outside.png" },
        "translations": { "fr": { "name": "Bahreïn Inversé", "country": "Bahrain" } } }),
    );
    let p = planned(&r, &on);
    let mut out = Out::default();
    names(&p, &mut out);
    pictures(&p, &mut out);
    let got: Vec<(String, String, Value)> = out
        .records
        .iter()
        .map(|r| (r.registry.clone(), r.key.clone(), r.data.clone()))
        .collect();
    assert!(got.contains(&(
        "string".into(),
        "TRACK_NAME_43".into(),
        json!({ "en": "Bahrain Reverse", "fr": "Bahreïn Inversé" })
    )));
    assert!(got.contains(&(
        "string".into(),
        "RACE_NAME_43".into(),
        json!({ "en": "Bahrain Reverse Grand Prix" })
    )));
    assert!(got.contains(&(
        "string".into(),
        "TRACK_COUNTRY_43".into(),
        json!({ "en": "Bahrain" })
    )));
    assert!(!got.iter().any(|g| g.1 == "TRACK_CITY_43"));
    assert!(got.contains(&(
        "image".into(),
        "track.43.minimap.medium".into(),
        json!({ "file": "swofty/tracks/new_43/minimap-medium.svg" })
    )));
    assert!(got.contains(&(
        "image".into(),
        "track.43.minimap.minimap".into(),
        json!({ "file": "coui://UIGameFace/img/minimap/minimapBahrainMinimap.svg" })
    )));
    assert!(got.contains(&(
        "image".into(),
        "track.43.flag".into(),
        json!({ "file": "swofty/tracks/new_43/flag.svg" })
    )));
    assert!(!got.iter().any(|g| g.1 == "track.43.background"));
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert!(out.ui.contains(&(
        "swofty/tracks/new_43/minimap-medium.svg".into(),
        b"<svg/>".to_vec()
    )));
    assert!(
        out.records
            .iter()
            .all(|r| r.addon == on.id && r.order.1 >= 1_000_000)
    );
}

#[test]
fn the_loading_art_takes_the_slots_own_loading_image() {
    let dir = Dir::new("loading");
    dir.file("art/loading.png", b"not read until the stock image is");
    let on = vec![addon(&dir.0)];
    let stock = Files::default();
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &stock,
        on: &on,
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: None,
    };
    let art = json!({ "loading": "art/loading.png" });
    let own = record(
        &on[0],
        json!({ "slot": "new", "id": 38, "base": "bahrain", "name": "Night", "art": art }),
    );
    let err = loading_art(&planned(&own, &on[0]), "art/loading.png", &cx)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("F1Manager24/Content/Loading/Tracks/Paul_Ricard/PaulRicard.uasset"),
        "a new id copies the template's picture: {err}"
    );
}

/// Stock files by path, for the game text: only `file` has anything.
#[derive(Default)]
struct Files(BTreeMap<String, Vec<u8>>);

impl Stock for Files {
    fn size(&self, rel: &str) -> crate::Result<u64> {
        Err(crate::Error::Other(format!("{rel}: no sizes here")))
    }

    fn file(&self, rel: &str) -> crate::Result<Vec<u8>> {
        self.0
            .get(rel)
            .cloned()
            .ok_or_else(|| crate::Error::Other(format!("{rel}: not in the fake paks")))
    }

    fn package(&self, rel: &str) -> crate::Result<Vec<u8>> {
        Err(crate::Error::Other(format!("{rel}: no packages here")))
    }

    fn store_entry(&self, rel: &str) -> crate::Result<StoreEntry> {
        Err(crate::Error::Other(format!("{rel}: no store entries here")))
    }
}

fn fstring(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as i32 + 1).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

fn locmeta(cultures: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for m in [0xa14c_ee4f_u32, 0x8355_4868, 0xbd46_4c6c, 0x7c50_da70] {
        out.extend_from_slice(&m.to_le_bytes());
    }
    out.push(1);
    fstring(&mut out, "en");
    fstring(&mut out, "en/Volta.locres");
    out.extend_from_slice(&(cultures.len() as i32).to_le_bytes());
    for c in cultures {
        fstring(&mut out, c);
    }
    out
}

fn text_entry(key: &str, text: &str) -> Entry {
    Entry {
        namespace: String::new(),
        namespace_hash: 0x1234,
        key: key.into(),
        key_hash: key.bytes().map(u32::from).sum(),
        source_hash: 0x5678,
        text: text.into(),
    }
}

fn locres(entries: &[(&str, &str)]) -> Vec<u8> {
    LocRes {
        version: 3,
        entries: entries.iter().map(|(k, t)| text_entry(k, t)).collect(),
    }
    .to_bytes()
    .unwrap()
}

fn texts(files: &[(String, Vec<u8>)], culture: &str) -> LocRes {
    let path = strings::path(culture);
    let (_, bytes) = files.iter().find(|(p, _)| *p == path || p == culture).unwrap();
    LocRes::parse(bytes).unwrap()
}

fn game_text() -> Files {
    let mut stock = Files::default();
    let target = strings::TARGET;
    stock.0.insert(
        format!("{target}/Volta.locmeta"),
        locmeta(&["en", "fr", "zh-Hans"]),
    );
    stock.0.insert(
        format!("{target}/en/Volta.locres"),
        locres(&[
            ("TRACK_NAME_2", "BAHRAIN INTERNATIONAL CIRCUIT"),
            ("TRACK_COUNTRY_2", "Bahrain"),
            ("TRACK_CITY_2", "Sakhir"),
            ("TRACK_NAME_16", "SOCHI AUTODROM"),
            ("TRACK_NAME_SHORT_16", "Sochi"),
            ("TRACK_NAME_CIRCUIT_LIST_16", "SOCHI AUTODROM"),
            ("RACE_NAME_16", "RUSSIAN GRAND PRIX"),
            ("TRACK_COUNTRY_16", "Russia"),
            ("TRACK_CITY_16", "Russia"),
            ("RACE_NAME_YEAR", "{Race} {Year}"),
        ]),
    );
    stock.0.insert(
        format!("{target}/fr/Volta.locres"),
        locres(&[
            ("TRACK_COUNTRY_2", "Bahreïn"),
            ("TRACK_CITY_2", "Sakhir"),
            ("TRACK_NAME_16", "AUTODROME DE SOTCHI"),
            ("TRACK_NAME_SHORT_16", "Sotchi"),
            ("TRACK_NAME_CIRCUIT_LIST_16", "AUTODROME DE SOTCHI"),
            ("RACE_NAME_16", "GRAND PRIX DE RUSSIE"),
            ("TRACK_COUNTRY_16", "Russie"),
            ("TRACK_CITY_16", "Russie"),
        ]),
    );
    stock.0.insert(
        format!("{target}/zh-Hans/Volta.locres"),
        locres(&[
            ("TRACK_COUNTRY_2", "巴林"),
            ("TRACK_NAME_SHORT_16", "索契"),
            ("TRACK_COUNTRY_16", "俄罗斯"),
            ("TRACK_CITY_16", "俄罗斯"),
        ]),
    );
    stock
}

fn reverse_with_french() -> Track {
    serde_json::from_value(json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "Bahrain Reverse",
        "translations": { "fr": { "name": "Bahreïn Inversé", "race_name": "Grand Prix de Bahreïn Inversé" } } }))
    .unwrap()
}

#[test]
fn the_names_go_into_every_culture_of_the_game_text() {
    let dir = Dir::new("text-all");
    let track = reverse_with_french();
    let files = strings::localized(&[(&track, 16, 2)], &game_text(), strings::Cultures::All, &dir.0).unwrap();
    let cultures: Vec<&str> = files.iter().map(|(c, _)| c.as_str()).collect();
    assert_eq!(cultures, ["en", "fr", "zh-Hans"]);
    assert_eq!(strings::cultures(&game_text()).unwrap(), cultures);
    assert_eq!(
        strings::path("zh-Hans"),
        "F1Manager24/Content/Localization/Volta/zh-Hans/Volta.locres"
    );
    let text = |culture: &str, key: &str| texts(&files, culture).get("", key).map(|e| e.text.clone());
    for (key, en, fr, zh) in [
        (
            "TRACK_NAME_16",
            "Bahrain Reverse",
            "Bahreïn Inversé",
            "Bahrain Reverse",
        ),
        (
            "TRACK_NAME_SHORT_16",
            "Bahrain Reverse",
            "Bahreïn Inversé",
            "Bahrain Reverse",
        ),
        (
            "TRACK_NAME_CIRCUIT_LIST_16",
            "Bahrain Reverse",
            "Bahreïn Inversé",
            "Bahrain Reverse",
        ),
        (
            "RACE_NAME_16",
            "Bahrain Reverse Grand Prix",
            "Grand Prix de Bahreïn Inversé",
            "Bahrain Reverse Grand Prix",
        ),
        ("TRACK_COUNTRY_16", "Bahrain", "Bahreïn", "巴林"),
        ("TRACK_CITY_16", "Sakhir", "Sakhir", "Sakhir"),
    ] {
        assert_eq!(text("en", key).as_deref(), Some(en), "{key}");
        assert_eq!(text("fr", key).as_deref(), Some(fr), "{key}");
        assert_eq!(text("zh-Hans", key).as_deref(), Some(zh), "{key}");
    }
    assert_eq!(
        text("en", "TRACK_NAME_2").as_deref(),
        Some("BAHRAIN INTERNATIONAL CIRCUIT")
    );
    assert_eq!(text("en", "RACE_NAME_YEAR").as_deref(), Some("{Race} {Year}"));
    assert_eq!(text("fr", "RACE_NAME_YEAR"), None);
    let zh = texts(&files, "zh-Hans");
    let added = zh.get("", "RACE_NAME_16").unwrap();
    assert_eq!(
        added,
        &Entry {
            text: "Bahrain Reverse Grand Prix".into(),
            ..text_entry("RACE_NAME_16", "")
        }
    );
    assert_eq!(zh.entries.len(), 7);
}

#[test]
fn a_culture_without_text_takes_its_parents_then_the_english() {
    let track: Track = serde_json::from_value(json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "Bahrain Reverse",
        "translations": { "es": { "name": "Baréin Inverso" }, "es-MX": { "race_name": "Gran Premio de Baréin Inverso" } } }))
    .unwrap();
    let text = |culture: &str, key: &str| {
        track
            .keyed(culture)
            .into_iter()
            .find(|(prefix, _)| *prefix == key)
            .and_then(|(_, text)| text)
    };
    assert_eq!(text("es-MX", "TRACK_NAME").as_deref(), Some("Baréin Inverso"));
    assert_eq!(
        text("es-MX", "RACE_NAME").as_deref(),
        Some("Gran Premio de Baréin Inverso")
    );
    assert_eq!(
        text("es", "RACE_NAME").as_deref(),
        Some("Bahrain Reverse Grand Prix")
    );
    assert_eq!(text("de", "TRACK_NAME").as_deref(), Some("Bahrain Reverse"));
    assert_eq!(text("es-MX", "TRACK_COUNTRY"), None);
}

#[test]
fn a_build_derives_english_and_the_players_culture() {
    let dir = Dir::new("text-player");
    let track = reverse_with_french();
    let stock = game_text();
    let derived = |culture: Option<&str>| -> Vec<String> {
        strings::localized(
            &[(&track, 16, 2)],
            &stock,
            strings::Cultures::Player(culture),
            &dir.0,
        )
        .unwrap()
        .into_iter()
        .map(|(c, _)| c)
        .collect()
    };
    assert_eq!(derived(Some("fr")), ["en", "fr"]);
    assert_eq!(derived(Some("zh-Hans")), ["en", "zh-Hans"]);
    assert_eq!(derived(Some("fr-FR")), ["en", "fr"]);
    assert_eq!(derived(Some("ko")), ["en"]);
    assert_eq!(derived(None), ["en"]);
}

#[test]
fn derived_text_is_kept_until_what_it_comes_from_changes() {
    let dir = Dir::new("text-cache");
    let track = reverse_with_french();
    let mut stock = game_text();
    let fr = strings::Cultures::Player(Some("fr"));
    let first = strings::localized(&[(&track, 16, 2)], &stock, fr, &dir.0).unwrap();
    let cached = || -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    let files = cached();
    assert_eq!(files.len(), 2);
    assert!(files[0].starts_with("en-") && files[1].starts_with("fr-"));
    std::fs::write(dir.0.join(&files[1]), b"kept").unwrap();
    let again = strings::localized(&[(&track, 16, 2)], &stock, fr, &dir.0).unwrap();
    assert_eq!(again[0], first[0]);
    assert_eq!(again[1].1, b"kept");
    stock.0.insert(
        format!("{}/fr/Volta.locres", strings::TARGET),
        locres(&[("TRACK_NAME_16", "AUTODROME DE SOTCHI")]),
    );
    let changed = strings::localized(&[(&track, 16, 2)], &stock, fr, &dir.0).unwrap();
    assert_eq!(
        texts(&changed, "fr").get("", "TRACK_NAME_16").unwrap().text,
        "Bahreïn Inversé"
    );
    let now = cached();
    assert_eq!(now.len(), 2);
    assert_eq!(now[0], files[0]);
    assert_ne!(now[1], files[1]);
    let other = serde_json::from_value::<Track>(
        json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "Sakhir Back" }),
    )
    .unwrap();
    let renamed = strings::localized(&[(&other, 16, 2)], &stock, fr, &dir.0).unwrap();
    assert_eq!(
        texts(&renamed, "en").get("", "TRACK_NAME_16").unwrap().text,
        "Sakhir Back"
    );
}

#[test]
fn a_copy_without_the_game_text_is_an_error() {
    let dir = Dir::new("text-none");
    let track: Track = serde_json::from_value(
        json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "Bahrain Reverse" }),
    )
    .unwrap();
    let cultures = strings::Cultures::Player(None);
    assert!(strings::localized(&[(&track, 16, 2)], &Files::default(), cultures, &dir.0).is_err());
}

#[test]
fn the_games_culture_is_its_steam_language() {
    let dir = Dir::new("culture");
    let game = dir.0.join("steamapps/common/F1 Manager 2024");
    std::fs::create_dir_all(&game).unwrap();
    assert_eq!(stock::game_culture(&game), None);
    let manifest = |language: &str| {
        let acf = format!(
            "\"AppState\"\n{{\n\t\"appid\"\t\t\"2591280\"\n\t\"UserConfig\"\n\t{{\n\t\t\"language\"\t\t\"{language}\"\n\t}}\n}}\n"
        );
        dir.file("steamapps/appmanifest_2591280.acf", acf.as_bytes());
    };
    manifest("french");
    assert_eq!(stock::steam_culture(&game), Some("fr"));
    manifest("schinese");
    assert_eq!(stock::steam_culture(&game), Some("zh-Hans"));
    manifest("latam");
    assert_eq!(stock::steam_culture(&game), Some("es-MX"));
    manifest("korean");
    assert_eq!(stock::steam_culture(&game), None);
    assert_eq!(stock::culture_of("Brazilian"), Some("pt"));
}

#[test]
fn the_games_own_settings_can_name_its_culture() {
    let dir = Dir::new("culture-ini");
    assert_eq!(stock::config_culture(&dir.0), None);
    let ini = "Config/Windows/GameUserSettings.ini";
    dir.file(ini, b"[/Script/Engine.GameUserSettings]\nCulture=de\n");
    assert_eq!(stock::config_culture(&dir.0), None);
    dir.file(
        ini,
        b"[Internationalization]\r\nLanguage=it\r\n\r\n[ScalabilityGroups]\r\nsg.ResolutionQuality=100\r\n",
    );
    assert_eq!(stock::config_culture(&dir.0).as_deref(), Some("it"));
    dir.file(ini, b"[Internationalization]\nLanguage=it\nCulture = fr-FR\n");
    assert_eq!(stock::config_culture(&dir.0).as_deref(), Some("fr-FR"));
}

/// The game's own Bahrain built into the own id 43, driven the other way.
#[test]
fn the_real_bahrain_builds_into_an_id_of_its_own_reversed() {
    let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
        return;
    };
    let paks = Paks::new(&game_dir);
    let dir = Dir::new("real");
    let on = vec![addon(&dir.0)];
    let r = record(
        &on[0],
        json!({ "slot": "new", "id": 43, "base": "bahrain", "layout": "reverse",
        "name": "Bahrain Reverse",
        "translations": { "zh-Hans": { "name": "巴林反向" }, "zh": { "name": "巴林反向" } } }),
    );
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &on,
        resolved: &resolved,
        work: &dir.0,
        culture: Some("zh-Hans"),
        own_ids_off: None,
    };
    let mut out = Out::default();
    Tracks.apply(std::slice::from_ref(&r), &cx, &mut out);
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert!(
        out.warnings[0].contains("no text in \"zh\"") && out.warnings[0].contains("zh-Hans, zh-Hant"),
        "{:?}",
        out.warnings
    );
    let name = out.records.iter().find(|r| r.key == "TRACK_NAME_43").unwrap();
    assert_eq!(
        name.data,
        json!({ "en": "Bahrain Reverse", "zh-Hans": "巴林反向" })
    );
    assert!(!out.records.iter().any(|r| r.key == "TRACK_COUNTRY_43"));
    assert_eq!(out.files.len(), 2);
    assert!(
        out.lines
            .iter()
            .any(|l| l.starts_with("track names in en, zh-Hans; ")),
        "{:?}",
        out.lines
    );
    let stock_en = LocRes::parse(
        &paks
            .file(&format!("{}/en/Volta.locres", strings::TARGET))
            .unwrap(),
    )
    .unwrap();
    let en = texts(&out.files, "en");
    assert_eq!(en.get("", "TRACK_NAME_43").unwrap().text, "Bahrain Reverse");
    assert_eq!(
        en.get("", "RACE_NAME_43").unwrap().text,
        "Bahrain Reverse Grand Prix"
    );
    assert_eq!(
        en.get("", "TRACK_COUNTRY_43").unwrap().text,
        stock_en.get("", "TRACK_COUNTRY_2").unwrap().text
    );
    assert_eq!(
        en.entries.len(),
        stock_en.entries.len() + 6,
        "six keys added for the track"
    );
    for e in &stock_en.entries {
        let kept = en.get(&e.namespace, &e.key).unwrap();
        assert_eq!(
            (kept.text.as_str(), kept.key_hash, kept.source_hash),
            (e.text.as_str(), e.key_hash, e.source_hash),
            "{}",
            e.key
        );
    }
    let zh = texts(&out.files, "zh-Hans");
    assert_eq!(
        zh.get("", "RACE_NAME_43").unwrap().key_hash,
        key_hash(stock_en.version, "RACE_NAME_43")
    );
    assert_eq!(zh.get("", "TRACK_NAME_43").unwrap().text, "巴林反向");
    let stock_zh = LocRes::parse(&paks.file(&strings::path("zh-Hans")).unwrap()).unwrap();
    let base_country = stock_zh
        .get("", "TRACK_COUNTRY_2")
        .or_else(|| stock_en.get("", "TRACK_COUNTRY_2"))
        .unwrap();
    assert_eq!(zh.get("", "TRACK_COUNTRY_43").unwrap().text, base_country.text);
    let paths: Vec<&str> = out.packages.iter().map(|p| p.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "F1Manager24/Content/Circuits/Swofty43/Lvl_Swofty43.umap",
            assets::TRACK_DATA,
            assets::AUTOGENERATED,
            assets::RACES_PS,
            assets::CINEMATICS,
            audio::SCENE_MANAGER
        ]
    );
    let level = Zen::parse(&out.packages[0].data).unwrap();
    assert_eq!(level.name, "/Game/Circuits/Swofty43/Lvl_Swofty43");
    let bahrain = paks
        .store_entry("F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap")
        .unwrap();
    assert_eq!(out.packages[0].store.as_ref(), Some(&bahrain));
    let at = level
        .exports()
        .iter()
        .position(|e| e.name == "RaceTrackSpline")
        .unwrap();
    let line = component::Component::parse(level.export_data(at).unwrap()).unwrap();
    assert_eq!((line.track_nodes, line.pit_nodes), (108, 17));
    assert_eq!(
        (line.start, line.finish, line.pit_entrance, line.pit_exit),
        (1, 0, 100, 4)
    );
    assert_eq!(line.edges.len(), 338);
    for p in out.packages[1..].iter().filter(|p| p.path != assets::RACES_PS) {
        let zen = Zen::parse(&p.data).unwrap();
        assert!(
            zen.names.iter().any(|n| n == "ERaceTrack::Swofty43"),
            "{}",
            p.path
        );
    }
    let db = volta::apply(
        &volta::stock_db(&game_dir).unwrap(),
        &out.db,
        &dir.0.join("volta"),
    )
    .unwrap();
    assert!(db.failed.is_empty(), "{:?}", db.failed);
    let path = dir.0.join("built.db");
    std::fs::write(&path, &db.db).unwrap();
    let c = Connection::open(path).unwrap();
    let keyed: Vec<String> = c
        .prepare(
            "SELECT m.name FROM sqlite_master m, pragma_foreign_key_list(m.name) f WHERE m.type = 'table' \
             AND f.\"table\" = 'Races_Tracks' AND f.\"from\" = 'TrackID' ORDER BY m.name",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert!(
        keyed.iter().any(|t| t == "Parts_RecommendedTrackStats"),
        "{keyed:?}"
    );
    for table in keyed
        .iter()
        .filter(|t| !["Races", "Seasons_PreSeasonTesting"].contains(&t.as_str()))
    {
        let rows = |id: u32| -> i64 {
            c.query_row(
                &format!("SELECT count(*) FROM \"{table}\" WHERE TrackID = {id}"),
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(rows(43), rows(2), "{table}");
    }
    let empty: i64 = c
        .query_row(
            "SELECT count(*) FROM Races WHERE TrackID = 43 AND RaceID NOT IN (SELECT RaceID FROM Races_Results)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(empty, 0);
}

/// A container set in the addon's `paks/` that lists `levels` by their package paths, as a cook would.
fn paks_holding(dir: &Dir, stem: &str, levels: &[&str]) {
    use swofty_formats::unreal::iostore::{ChunkId, ChunkKind, ContainerWriter, package_id};
    use swofty_formats::unreal::pak::PakWriter;
    let mut writer = ContainerWriter::new(stem);
    for level in levels {
        let rel = level.strip_prefix("/Game/").unwrap();
        writer.add_chunk(
            ChunkId::new(package_id(level), 0, ChunkKind::ExportBundleData),
            Some(&format!("F1Manager24/Content/{rel}.umap")),
            b"cooked level".to_vec(),
        );
    }
    let paks = dir.0.join("paks");
    std::fs::create_dir_all(&paks).unwrap();
    writer.write_set(&paks, &PakWriter::new("../../../")).unwrap();
}

fn composition_of(level: &Zen) -> Vec<u8> {
    let at = level
        .exports()
        .iter()
        .position(|e| e.name == "WorldComposition")
        .unwrap();
    level.export_data(at).unwrap().to_vec()
}

#[test]
fn a_track_addon_places_its_paks() {
    use crate::games::f1_manager_24::build::paks;
    let dir = Dir::new("track-paks");
    paks_holding(&dir, "Scenery", &["/Game/SwoftyTracks/TestLoop/Lvl_TestLoop"]);
    let on = vec![addon(&dir.0)];
    assert_eq!(on[0].kinds, [Kind::Track]);
    let (placed, _, _) = paks::placed(&on, &dir.0, &[]).unwrap();
    let mut names: Vec<&str> = placed.iter().map(|p| p.name.as_str()).collect();
    names.sort();
    assert_eq!(
        names,
        [
            "zzzz_swofty_swofty.f1m-bahrain-reverse_1_P.pak",
            "zzzz_swofty_swofty.f1m-bahrain-reverse_1_P.ucas",
            "zzzz_swofty_swofty.f1m-bahrain-reverse_1_P.utoc",
        ]
    );
}

#[test]
fn levels_that_cannot_stream_are_left_out() {
    let ours = "/Game/SwoftyTracks/TestLoop/Lvl_TestLoop";
    let levels = |add: &[&str]| Levels {
        add: add.iter().map(|a| (*a).to_owned()).collect(),
        keep: None,
    };
    let dir = Dir::new("levels-problem");
    let on = addon(&dir.0);
    let why = levels_problem(&on, &levels(&[ours])).unwrap();
    assert!(why.contains("no container in the addon's paks/ holds"), "{why}");
    paks_holding(&dir, "Scenery", &[ours]);
    assert_eq!(levels_problem(&on, &levels(&[ours])), None);
    let why = levels_problem(&on, &levels(&[ours, "/Game/SwoftyTracks/TestLoop/Lvl_Other"])).unwrap();
    assert!(
        why.ends_with("holds /Game/SwoftyTracks/TestLoop/Lvl_Other"),
        "{why}"
    );
    let why = levels_problem(&on, &levels(&["/Game/SwoftyTracks/testloop/Lvl_TestLoop"])).unwrap();
    assert!(
        why.ends_with("holds /Game/SwoftyTracks/testloop/Lvl_TestLoop"),
        "{why}"
    );
    dir.file("paks/Broken.utoc", b"not a container");
    let why = levels_problem(&on, &levels(&["/Game/SwoftyTracks/TestLoop/Lvl_Other"])).unwrap();
    assert!(why.contains("(could not read paks/Broken.utoc: "), "{why}");
    assert_eq!(levels_problem(&on, &levels(&[ours])), None);
    let why = levels_problem(&on, &levels(&["/Game/SwoftyTracks//Lvl"])).unwrap();
    assert!(why.contains("is not /Game followed by segments"), "{why}");
    let mut ui = addon(&dir.0);
    ui.kinds = vec![Kind::Ui];
    let why = levels_problem(&ui, &levels(&[ours])).unwrap();
    assert!(why.contains("places no paks/"), "{why}");
}

#[test]
fn levels_keep_only_the_lighting_by_default() {
    let levels = Levels {
        add: vec!["/Game/SwoftyTracks/TestLoop/Lvl_TestLoop".into()],
        keep: None,
    };
    assert_eq!(levels.keep(), ["Lighting_High", "Lighting_Mobile"]);
}

/// The game's own Bahrain built into the Paul Ricard slot with an addon's cooked level in place of its scenery: the
/// level streams Bahrain's lighting and the addon's level, and keeps Bahrain's race line.
#[test]
fn the_real_bahrain_streams_an_addons_level_in_the_paul_ricard_slot() {
    let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
        return;
    };
    let paks = Paks::new(&game_dir);
    let dir = Dir::new("levels");
    let ours = "/Game/SwoftyTracks/TestLoop/Lvl_TestLoop";
    paks_holding(&dir, "Scenery", &[ours]);
    let on = vec![addon(&dir.0)];
    let r = record(
        &on[0],
        json!({ "slot": "new", "id": 36, "base": "bahrain", "name": "Test Loop",
        "levels": { "add": [ours] }, "time_of_day": "day" }),
    );
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &on,
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: None,
    };
    let mut out = Out::default();
    Tracks.apply(std::slice::from_ref(&r), &cx, &mut out);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert!(
        out.lines
            .iter()
            .any(|l| l.contains("streams /Game/SwoftyTracks/TestLoop/Lvl_TestLoop")),
        "{:?}",
        out.lines
    );
    assert!(
        out.lines
            .iter()
            .any(|l| l.ends_with("runs its sessions in daylight")),
        "{:?}",
        out.lines
    );
    let (slot, base) = (Slot::new_id(36).unwrap(), Slot::by_key("bahrain").unwrap());
    let day = assets::track_data(
        &paks.package(assets::TRACK_DATA).unwrap(),
        &[(slot, base)],
        &[],
        &[(slot, TimeOfDay::Day)],
        &[],
    )
    .unwrap();
    let built = out
        .packages
        .iter()
        .find(|p| p.path == assets::TRACK_DATA)
        .unwrap();
    assert!(built.data == day);
    assert_eq!(
        out.packages[0].path,
        "F1Manager24/Content/Circuits/Swofty36/Lvl_Swofty36.umap"
    );
    let level = Zen::parse(&out.packages[0].data).unwrap();
    assert_eq!(level.name, "/Game/Circuits/Swofty36/Lvl_Swofty36");
    let c = tiles::Composition::parse(&composition_of(&level)).unwrap();
    let streamed: Vec<&str> = c
        .tiles
        .iter()
        .map(|t| level.names[t.package.index as usize].as_str())
        .collect();
    assert_eq!(
        streamed,
        [
            "/Game/Circuits/Bahrain/Levels/Lvl_Lighting_High",
            "/Game/Circuits/Bahrain/Levels/Lvl_Lighting_Mobile",
            ours,
        ]
    );
    assert_eq!(c.streaming, vec![0; 3]);
    let bahrain = paks
        .package("F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap")
        .unwrap();
    let bahrain = Zen::parse(&bahrain).unwrap();
    let line = |z: &Zen| {
        let at = z
            .exports()
            .iter()
            .position(|e| e.name == "RaceTrackSpline")
            .unwrap();
        z.export_data(at).unwrap().to_vec()
    };
    assert!(line(&level) == line(&bahrain));
    let pictures: Vec<&str> = out
        .records
        .iter()
        .filter(|r| r.registry == "image")
        .map(|r| r.key.as_str())
        .collect();
    assert!(
        !pictures.iter().any(|k| k.contains(".minimap.")),
        "a track with its own scenery takes none of the base's minimaps: {pictures:?}"
    );
}

/// A record with a `cameras` file gets the base's level with its cameras moved and its line kept; the same record
/// without one leaves the base's level alone.
#[test]
fn the_real_bahrain_places_a_cameras_file_and_is_left_alone_without_one() {
    let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
        return;
    };
    let paks = Paks::new(&game_dir);
    let stock = paks
        .package("F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap")
        .unwrap();
    let line = |data: &[u8]| {
        let z = Zen::parse(data).unwrap();
        let at = z
            .exports()
            .iter()
            .position(|e| e.name == "RaceTrackSpline")
            .unwrap();
        z.export_data(at).unwrap().to_vec()
    };
    let nodes = component::Component::parse(&line(&stock)).unwrap().nodes;
    let p = |i: usize| nodes[i].pos;
    let up = |i: usize, h: f64| [p(i)[0], p(i)[1], p(i)[2] + h];
    let dir = Dir::new("cameras");
    let file = json!({
        "main": [
            { "at": up(0, 500.0), "look": p(5), "from": p(0), "to": p(50) },
            { "at": up(50, 500.0), "look": p(55), "from": p(50), "to": p(0) }
        ],
        "helicams": [{ "at": up(20, 5000.0), "start": p(20), "tangent": [1000.0, 0.0, 0.0] }]
    });
    dir.file("cameras/c.json", file.to_string().as_bytes());
    let on = vec![addon(&dir.0)];
    let resolved = Resolved::default();
    let build = |data: Value| {
        let r = record(&on[0], data);
        let cx = Ctx {
            stock: &paks,
            on: &on,
            resolved: &resolved,
            work: &dir.0,
            culture: None,
            own_ids_off: None,
        };
        let mut out = Out::default();
        Tracks.apply(std::slice::from_ref(&r), &cx, &mut out);
        out
    };
    let level_of = |out: &Out| {
        out.packages
            .iter()
            .find(|p| p.path == "F1Manager24/Content/Circuits/Swofty29/Lvl_Swofty29.umap")
            .map(|p| p.data.clone())
    };
    let placed = build(
        json!({ "slot": "new", "id": 29, "base": "bahrain", "name": "Bahrain", "cameras": "cameras/c.json" }),
    );
    assert!(placed.warnings.is_empty(), "{:?}", placed.warnings);
    assert!(
        placed
            .lines
            .iter()
            .any(|l| l.ends_with("places its cameras from cameras/c.json")),
        "{:?}",
        placed.lines
    );
    let level = level_of(&placed).unwrap();
    assert!(level != stock);
    assert!(line(&level) == line(&stock));
    assert_eq!(
        Zen::parse(&level).unwrap().name,
        "/Game/Circuits/Swofty29/Lvl_Swofty29"
    );
    assert!(
        !placed
            .packages
            .iter()
            .any(|p| p.path == "F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap"),
        "the base's level stays the game's"
    );
    cameras::check(&level).unwrap();
    let plain = build(json!({ "slot": "new", "id": 29, "base": "bahrain", "name": "Bahrain" }));
    assert!(plain.warnings.is_empty(), "{:?}", plain.warnings);
    assert!(level_of(&plain).is_some());
}

/// An added level no container of the addon holds leaves the base's scenery as it is, and the rest still builds.
#[test]
fn the_real_bahrain_keeps_its_scenery_when_an_added_level_is_missing() {
    let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
        return;
    };
    let paks = Paks::new(&game_dir);
    let dir = Dir::new("levels-missing");
    let on = vec![addon(&dir.0)];
    let r = record(
        &on[0],
        json!({ "slot": "new", "id": 36, "base": "bahrain", "name": "Test Loop",
        "levels": { "add": ["/Game/SwoftyTracks/TestLoop/Lvl_TestLoop"] } }),
    );
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &on,
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: None,
    };
    let mut out = Out::default();
    Tracks.apply(std::slice::from_ref(&r), &cx, &mut out);
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert!(
        out.warnings[0].contains("its levels are left out and the bahrain scenery stays"),
        "{:?}",
        out.warnings
    );
    assert!(
        !out.lines.iter().any(|l| l.contains(" streams ")),
        "{:?}",
        out.lines
    );
    let level = Zen::parse(&out.packages[0].data).unwrap();
    assert_eq!(level.name, "/Game/Circuits/Swofty36/Lvl_Swofty36");
    let bahrain = paks
        .package("F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap")
        .unwrap();
    assert!(composition_of(&level) == composition_of(&Zen::parse(&bahrain).unwrap()));
}

#[test]
fn a_new_slot_names_its_stock_base_for_the_native_loader() {
    let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
        return;
    };
    let paks = Paks::new(&game_dir);
    let dir = Dir::new("slot-base");
    let on = vec![addon(&dir.0)];
    let r = record(
        &on[0],
        json!({ "slot": "new", "id": 29, "base": "jeddah", "name": "Slot 29 Test" }),
    );
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &on,
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: None,
    };
    let mut out = Out::default();
    Tracks.apply(std::slice::from_ref(&r), &cx, &mut out);
    assert_eq!(
        out.track_slots,
        [("Swofty29".to_owned(), 29, 11)],
        "{:?}",
        out.warnings
    );
}

#[test]
fn the_real_bahrain_builds_a_line_file_in_its_own_slot() {
    let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
        return;
    };
    let paks = Paks::new(&game_dir);
    let dir = Dir::new("line");
    dir.file(
        "short.line.json",
        br#"{ "cuts": [{ "from": [-11858, -54254], "via": [[-11438, -53467], [-11233, -51704], [-11959, -49133],
            [-12799, -47554], [-14367, -44625], [-15594, -41896]], "to": [-16133, -40500] }] }"#,
    );
    let on = vec![addon(&dir.0)];
    let r = record(
        &on[0],
        json!({ "slot": "new", "id": 29, "base": "bahrain", "layout": "short.line.json", "name": "Bahrain Short",
        "laps": 81, "length_km": 3.79 }),
    );
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &on,
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: None,
    };
    let mut out = Out::default();
    Tracks.apply(std::slice::from_ref(&r), &cx, &mut out);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert!(
        out.lines
            .iter()
            .any(|l| l.contains("the line in short.line.json")),
        "{:?}",
        out.lines
    );
    let level = out
        .packages
        .iter()
        .find(|p| p.path == "F1Manager24/Content/Circuits/Swofty29/Lvl_Swofty29.umap")
        .unwrap();
    let zen = Zen::parse(&level.data).unwrap();
    assert_eq!(zen.name, "/Game/Circuits/Swofty29/Lvl_Swofty29");
    let at = zen
        .exports()
        .iter()
        .position(|e| e.name == "RaceTrackSpline")
        .unwrap();
    let line = component::Component::parse(zen.export_data(at).unwrap()).unwrap();
    assert!(line.track_nodes < 100, "{}", line.track_nodes);
    assert_eq!(line.pit_nodes, 17);
}

fn career_db(dir: &Dir, sql: &str) -> Vec<u8> {
    let path = dir.0.join("career.db");
    std::fs::remove_file(&path).ok();
    let c = Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE TABLE Player_State (CurrentSeason INTEGER);
         INSERT INTO Player_State VALUES (2025);
         CREATE TABLE Races (RaceID INTEGER PRIMARY KEY, SeasonID INTEGER, Day INTEGER, TrackID INTEGER, State INTEGER);
         CREATE TABLE Races_Templates (TrackID INTEGER, Disabled INTEGER);
         INSERT INTO Races VALUES (11, 2021, 44300, 8, 2), (18, 2021, 44400, 16, 0), (94, 2022, 44700, 8, 2),
             (150, 2025, 45700, 1, 2), (151, 2025, 45714, 3, 0), (152, 2025, 45728, 5, 0);",
    )
    .unwrap();
    c.execute_batch(sql).unwrap();
    drop(c);
    std::fs::read(&path).unwrap()
}

#[test]
fn a_career_races_in_a_free_slot_while_a_race_there_is_to_come_or_its_template_is_on() {
    let dir = Dir::new("unrun");
    let open = |bytes: Vec<u8>| {
        let path = dir.0.join("open.db");
        std::fs::write(&path, bytes).unwrap();
        Connection::open(path).unwrap()
    };
    let stock = open(career_db(
        &dir,
        "INSERT INTO Races_Templates VALUES (2, 0), (16, 1);",
    ));
    assert_eq!(careers::unrun(&stock).unwrap(), vec![]);
    let swapped = open(career_db(
        &dir,
        "UPDATE Races SET TrackID = 16 WHERE RaceID = 152; UPDATE Races SET TrackID = 8, State = 1 WHERE RaceID = 151;
         INSERT INTO Races VALUES (160, 2025, 45800, 16, 0), (161, 2025, 45690, 16, 2);
         INSERT INTO Races_Templates VALUES (2, 1), (16, 0);",
    ));
    assert_eq!(
        careers::unrun(&swapped).unwrap(),
        vec![
            careers::Unrun {
                slot: 8,
                races: vec![151],
                round: Some(3),
                day: Some(45714),
                template: false
            },
            careers::Unrun {
                slot: 16,
                races: vec![152, 160],
                round: Some(4),
                day: Some(45728),
                template: true
            },
        ]
    );
}

#[test]
fn a_career_left_racing_in_a_free_slot_is_at_risk_until_a_track_addon_takes_it() {
    let dir = Dir::new("at-risk");
    let saves = dir.0.join("SaveGames");
    let db = career_db(&dir, "UPDATE Races SET TrackID = 16 WHERE RaceID = 151;");
    dir.file(
        "SaveGames/save2.sav",
        &crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    );
    let root = dir.0.join("data");
    let addon = |id: &str, slot: &str| {
        let at = format!("data/games/f1_manager_24/addons/{id}");
        dir.file(
            &format!("{at}/swofty.json"),
            json!({ "id": id, "name": "Bahrain Reverse addon", "version": "0.1.4", "kind": ["track"],
                "compat": { "game": "f1_manager_24", "std": "^1" } })
            .to_string()
            .as_bytes(),
        );
        dir.file(
            &format!("{at}/registry/track.json"),
            json!({ "records": [{ "registry": "track", "key": "bahrain-reverse",
                "data": { "slot": slot, "base": "bahrain", "layout": "reverse", "name": "Bahrain Reverse" } }] })
            .to_string()
            .as_bytes(),
        );
    };
    addon("swofty.f1m-bahrain-reverse", "sochi");
    let mut schemas = crate::games::f1_manager_24::build::records::Schemas::built_in();
    schemas.insert("track", schema());
    let found = careers::at_risk_with(&root, &saves, &schemas);
    assert_eq!(found.len(), 1);
    assert_eq!(
        (
            found[0].slot.as_str(),
            found[0].track.as_deref(),
            found[0].round,
            found[0].races.as_slice()
        ),
        ("sochi", None, Some(2), [151].as_slice()),
        "a track addon in the stock Sochi slot no longer takes it: the round is for the rounds migration"
    );
    dir.file(
        "data/games/f1_manager_24/enabled.json",
        br#"{"enabled": ["swofty.f1m-bahrain-reverse"]}"#,
    );
    assert_eq!(careers::at_risk_with(&root, &saves, &schemas).len(), 1);
    let addons = root.join("games/f1_manager_24/addons");
    assert_eq!(
        not_ready(&addons.join("swofty.f1m-bahrain-reverse")),
        vec![NotReady::StockTrack("sochi".into())]
    );
    addon("swofty.f1m-bahrain-short", "bahrain");
    assert_eq!(
        not_ready(&addons.join("swofty.f1m-bahrain-short")),
        vec![NotReady::StockTrack("bahrain".into())]
    );
    dir.file(
        "data/games/f1_manager_24/addons/swofty.f1m-slot29-test/registry/track.json",
        json!({ "records": [{ "registry": "track", "key": "slot29",
            "data": { "slot": "new", "id": 29, "base": "bahrain", "name": "Slot 29 Test" } }] })
        .to_string()
        .as_bytes(),
    );
    assert_eq!(
        not_ready(&addons.join("swofty.f1m-slot29-test")),
        match NEW_SLOTS {
            true => vec![],
            false => vec![NotReady::NewTrackId(29)],
        }
    );
}

/// The game's own Bahrain built into the new id 29: both race-sim maps get an entry keyed `ERaceTrack::Swofty29`
/// (found again by a second build over the first), the track map's pointing at `Lvl_Swofty29`, and the names get keys
/// of their own with the hash the game's text uses.
#[test]
fn the_real_bahrain_gets_entries_and_names_at_a_new_id() {
    let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
        return;
    };
    let paks = Paks::new(&game_dir);
    let pairs = [(Slot::new_id(29).unwrap(), Slot::by_key("bahrain").unwrap())];
    fn track_data(stock: &[u8], pairs: &[(&Slot, &Slot)]) -> Result<Vec<u8>> {
        assets::track_data(stock, pairs, &[], &[], &[])
    }
    fn autogenerated(stock: &[u8], pairs: &[(&Slot, &Slot)]) -> Result<Vec<u8>> {
        assets::autogenerated(stock, pairs, &[])
    }
    for (rel, merge) in [
        (
            assets::TRACK_DATA,
            track_data as fn(&[u8], &[(&Slot, &Slot)]) -> Result<Vec<u8>>,
        ),
        (
            assets::AUTOGENERATED,
            autogenerated as fn(&[u8], &[(&Slot, &Slot)]) -> Result<Vec<u8>>,
        ),
    ] {
        let stock = paks.package(rel).unwrap();
        let built = merge(&stock, &pairs).unwrap();
        let zen = Zen::parse(&built).unwrap();
        assert!(zen.names.iter().any(|n| n == "ERaceTrack::Swofty29"), "{rel}");
        assert_eq!(
            zen.export_data(0).unwrap().len(),
            Zen::parse(&stock).unwrap().export_data(0).unwrap().len() + 8 + stock_value(&paks, rel),
            "{rel}"
        );
        assert_eq!(merge(&built, &pairs).unwrap(), built, "{rel}");
        if rel == assets::TRACK_DATA {
            assert!(
                zen.names
                    .iter()
                    .any(|n| n == "/Game/Circuits/Swofty29/Lvl_Swofty29")
            );
            assert!(zen.names.iter().any(|n| n == "Lvl_Swofty29"));
        }
    }
    let meta = LocMeta::parse(&paks.file(&format!("{}/Volta.locmeta", strings::TARGET)).unwrap()).unwrap();
    let native = LocRes::parse(
        &paks
            .file(&format!("{}/{}", strings::TARGET, meta.native_locres))
            .unwrap(),
    )
    .unwrap();
    for e in &native.entries {
        assert_eq!(key_hash(native.version, &e.key), e.key_hash, "{}", e.key);
    }
    let dir = Dir::new("new-id-names");
    let track: Track = serde_json::from_value(
        json!({ "slot": "new", "id": 29, "base": "bahrain", "layout": "reverse", "name": "Slot 29 Test" }),
    )
    .unwrap();
    let texts =
        strings::localized(&[(&track, 29, 2)], &paks, strings::Cultures::Player(None), &dir.0).unwrap();
    let en = LocRes::parse(&texts[0].1).unwrap();
    let name = en.get("", "TRACK_NAME_29").unwrap();
    assert_eq!(name.text, "Slot 29 Test");
    assert_eq!(name.key_hash, key_hash(en.version, "TRACK_NAME_29"));
    assert!(
        en.get("", "TRACK_NAME_2")
            .is_some_and(|e| e.text != "Slot 29 Test")
    );
}

/// The size of Bahrain's value in the map of the stock package `rel`: from its key to Shanghai's.
fn stock_value(paks: &Paks, rel: &str) -> usize {
    let stock = paks.package(rel).unwrap();
    let zen = Zen::parse(&stock).unwrap();
    let data = zen.export_data(0).unwrap();
    let key = |name: &str| {
        let idx = zen.names.iter().position(|n| n == name).unwrap() as u32;
        let mut k = idx.to_le_bytes().to_vec();
        k.extend_from_slice(&[0; 4]);
        data.windows(8).position(|w| w == k.as_slice()).unwrap()
    };
    key("ERaceTrack::Shanghai") - key("ERaceTrack::Bahrain") - 8
}

#[test]
fn a_career_with_rounds_in_a_free_slot_is_found_once_an_own_id_addon_is_on_and_two_ask() {
    let dir = Dir::new("migrate-find");
    let saves = dir.0.join("SaveGames");
    let db = career_db(
        &dir,
        "UPDATE Races SET TrackID = 16 WHERE RaceID = 151; UPDATE Races SET TrackID = 8 WHERE RaceID = 152;",
    );
    dir.file(
        "SaveGames/save2.sav",
        &crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    );
    dir.file(
        "SaveGames/autosave.sav",
        &crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    );
    let root = dir.0.join("data");
    let addon = |id: &str, key: &str, name: &str, at: u32| {
        let dir_of = format!("data/games/f1_manager_24/addons/{id}");
        dir.file(
            &format!("{dir_of}/swofty.json"),
            json!({ "id": id, "name": name, "version": "0.2.0", "kind": ["track"],
                "compat": { "game": "f1_manager_24", "std": "^1" } })
            .to_string()
            .as_bytes(),
        );
        dir.file(
            &format!("{dir_of}/registry/track.json"),
            json!({ "records": [{ "registry": "track", "key": key,
                "data": { "slot": "new", "id": at, "base": "bahrain", "layout": "reverse", "name": name } }] })
            .to_string()
            .as_bytes(),
        );
    };
    let mut schemas = crate::games::f1_manager_24::build::records::Schemas::built_in();
    schemas.insert("track", schema());
    addon(
        "twilight.f1m-bahrain-reverse",
        "bahrain-reverse",
        "Bahrain Reverse",
        43,
    );
    addon("twilight.f1m-saudi-reverse", "saudi-reverse", "Saudi Reverse", 44);
    addon("pajko.f1m-jerez", "jerez", "Jerez", 36);
    assert_eq!(careers::to_migrate_with(&root, &saves, &schemas), vec![], "off");
    assert_eq!(
        careers::standins_with(
            &crate::games::f1_manager_24::build::addons::Folder::new(&root),
            Some(&saves),
            &schemas
        )
        .iter()
        .map(|t| t.id)
        .collect::<Vec<_>>(),
        vec![8, 16],
        "off addons no save races get no stand-in, but the stock ids with no autogenerated data do"
    );
    dir.file(
        "data/games/f1_manager_24/enabled.json",
        br#"{"enabled": ["twilight.f1m-bahrain-reverse"]}"#,
    );
    let found = careers::to_migrate_with(&root, &saves, &schemas);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].slot, found[0].slot_name.as_str()), (16, "Sochi"));
    assert_eq!(found[0].saves.len(), 2, "autosave and save2 are one career");
    assert_eq!(found[0].choices.len(), 1);
    assert!(!found[0].ask() && found[0].choices[0].on && found[0].choices[0].to == 43);
    dir.file(
        "data/games/f1_manager_24/enabled.json",
        br#"{"enabled": ["twilight.f1m-bahrain-reverse", "twilight.f1m-saudi-reverse"]}"#,
    );
    let found = careers::to_migrate_with(&root, &saves, &schemas);
    assert_eq!(found.len(), 2);
    let eight = found.iter().find(|c| c.slot == 8).unwrap();
    assert!(!eight.ask(), "only Saudi Reverse is on, so it is the one answer");
    assert_eq!(
        eight.choices.iter().map(|c| (c.to, c.on)).collect::<Vec<_>>(),
        vec![(44, true), (36, false)]
    );
    dir.file(
        "data/games/f1_manager_24/enabled.json",
        br#"{"enabled": ["twilight.f1m-saudi-reverse", "pajko.f1m-jerez"]}"#,
    );
    let found = careers::to_migrate_with(&root, &saves, &schemas);
    assert_eq!(found.len(), 1, "Sochi has no addon on now");
    assert_eq!(
        found[0]
            .choices
            .iter()
            .map(|c| (c.to, c.name.as_str(), c.on))
            .collect::<Vec<_>>(),
        vec![(44, "Saudi Arabia Reverse", true), (36, "Jerez", true)]
    );
    assert!(found[0].ask(), "two installed addons on claim the slot");
}

#[test]
fn a_track_in_a_stock_slot_is_left_out() {
    let dir = Dir::new("additive");
    let paks = Paks::new(Path::new("/nonexistent"));
    let on = vec![addon(&dir.0)];
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &on,
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: None,
    };
    for slot in ["sochi", "paul_ricard", "bahrain", "monaco"] {
        let r = record(&on[0], json!({ "slot": slot, "base": "bahrain", "name": "X" }));
        let mut out = Out::default();
        Tracks.apply(std::slice::from_ref(&r), &cx, &mut out);
        assert_eq!(out.dropped.len(), 1, "{slot}");
        assert!(
            out.dropped[0].text.contains("needs an update"),
            "{}",
            out.dropped[0].text
        );
    }
}

fn rows_of(c: &Connection, new: &[u32]) -> std::collections::BTreeMap<String, Vec<String>> {
    let tables: Vec<String> = c
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name <> 'sqlite_sequence' ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let mut out = std::collections::BTreeMap::new();
    for t in tables {
        let columns: Vec<String> = c
            .prepare(&format!(
                "SELECT name FROM pragma_table_info('{}')",
                t.replace('\'', "''")
            ))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let quoted: Vec<String> = columns.iter().map(|n| format!("quote(\"{n}\")")).collect();
        let keyed = columns.iter().any(|n| n == "TrackID");
        let ids: Vec<String> = new.iter().map(u32::to_string).collect();
        let mut parts: Vec<String> = Vec::new();
        if keyed && !ids.is_empty() {
            parts.push(format!("\"TrackID\" NOT IN ({})", ids.join(", ")));
        }
        if !ids.is_empty() && columns.iter().any(|n| n == "StaffID") {
            parts.push("\"StaffID\" < 536".to_owned());
        }
        if !ids.is_empty() && t != "Races" && columns.iter().any(|n| n == "RaceID") {
            parts.push(format!(
                "\"RaceID\" NOT IN (SELECT RaceID FROM Races WHERE TrackID IN ({}))",
                ids.join(", ")
            ));
        }
        let filter = match parts.is_empty() {
            true => String::new(),
            false => format!(" WHERE {}", parts.join(" AND ")),
        };
        let sql = format!(
            "SELECT {} FROM \"{}\"{filter}",
            quoted.join(" || ',' || "),
            t.replace('"', "\"\"")
        );
        let mut rows: Vec<String> = c
            .prepare(&sql)
            .unwrap()
            .query_map([], |r| r.get::<_, Option<String>>(0))
            .unwrap()
            .map(|r| r.unwrap().unwrap_or_default())
            .collect();
        rows.sort();
        out.insert(t, rows);
    }
    out
}

/// Every track addon of the folders in `F1M_TRACK_ADDONS` (each holding addon folders) built at once into the player's
/// own game: what the build overrides keeps every stock entry, row and key byte for byte, and the rest is new.
#[test]
fn every_track_addon_built_at_once_leaves_every_stock_entry_as_it_is() {
    let (Some(game_dir), Some(roots)) = (
        std::env::var_os("F1M_GAME_DIR").map(PathBuf::from),
        std::env::var_os("F1M_TRACK_ADDONS"),
    ) else {
        return;
    };
    let paks = Paks::new(&game_dir);
    let dir = Dir::new("additive-all");
    let mut on: Vec<OnAddon> = Vec::new();
    let mut records: Vec<Record> = Vec::new();
    for root in std::env::split_paths(&roots) {
        let mut folders: Vec<PathBuf> = std::fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.join("registry/track.json").is_file())
            .collect();
        folders.sort();
        for folder in folders {
            let manifest: Value = crate::read_json(&folder.join("swofty.json")).unwrap();
            let mut a = addon(&folder);
            a.id = manifest["id"].as_str().unwrap().to_owned();
            let doc: Value = crate::read_json(&folder.join("registry/track.json")).unwrap();
            for (n, r) in doc["records"].as_array().unwrap().iter().enumerate() {
                records.push(Record::new(
                    &a,
                    (on.len(), n),
                    "track",
                    r["key"].as_str().unwrap(),
                    r["data"].clone(),
                    "registry/track.json",
                ));
            }
            on.push(a);
        }
    }
    assert!(on.len() >= 4, "{} track addons found", on.len());
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &on,
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: None,
    };
    let mut out = Out::default();
    Tracks.apply(&records, &cx, &mut out);
    let dropped: Vec<&str> = out.dropped.iter().map(|d| d.text.as_str()).collect();
    assert!(dropped.is_empty(), "{dropped:?}");
    assert_eq!(out.track_slots.len(), records.len());
    let ids: Vec<u32> = out.track_slots.iter().map(|t| t.1).collect();
    let new: Vec<&Slot> = ids.iter().map(|&i| Slot::new_id(i).unwrap()).collect();

    let levels: Vec<String> = new.iter().map(|s| s.level()).collect();
    for p in &out.packages {
        let ok = [assets::TRACK_DATA, assets::AUTOGENERATED, assets::CINEMATICS].contains(&p.path.as_str())
            || levels.contains(&p.path)
            || p.path.starts_with("F1Manager24/Content/Loading/Tracks/");
        assert!(ok, "{} overrides a stock file", p.path);
    }
    for rel in [assets::TRACK_DATA, assets::AUTOGENERATED] {
        let built = out.packages.iter().find(|p| p.path == rel).unwrap();
        let stock = assets::stock_values(&paks.package(rel).unwrap(), &new).unwrap();
        let after = assets::stock_values(&built.data, &new).unwrap();
        assert!(stock.len() >= 24, "{rel}: {} stock entries", stock.len());
        assert_eq!(stock.len(), after.len());
        for (a, b) in stock.iter().zip(&after) {
            assert!(a == b, "{rel}: the stock entry {} changed", a.0);
        }
    }
    let cin = out
        .packages
        .iter()
        .find(|p| p.path == assets::CINEMATICS)
        .unwrap();
    let stock = assets::cinematic_values(&paks.package(assets::CINEMATICS).unwrap()).unwrap();
    let after = assets::cinematic_values(&cin.data).unwrap();
    for (s, a) in stock.iter().zip(&after) {
        assert!(a.starts_with(s), "a stock cinematic changed");
        for added in &a[s.len()..] {
            assert!(added.0.starts_with("ERaceTrack::Swofty"), "{}", added.0);
        }
    }

    let suffixes: Vec<String> = ids.iter().map(|i| format!("_{i}")).collect();
    for (path, bytes) in out.files.iter().filter(|f| f.0 == loading::CONFIG) {
        let stock = paks.file(path).unwrap();
        let at = stock.iter().zip(bytes).take_while(|(a, b)| a == b).count();
        assert!(
            bytes.len() >= stock.len() && bytes.ends_with(&stock[at..]),
            "{path}: a stock byte changed"
        );
    }
    for (path, bytes) in out.files.iter().filter(|f| f.0 != loading::CONFIG) {
        let culture = path.split('/').nth_back(1).unwrap();
        assert_eq!(path, &strings::path(culture), "{path} is not a track's text");
        let built = LocRes::parse(bytes).unwrap();
        let stock = LocRes::parse(&paks.file(path).unwrap()).unwrap();
        for e in &stock.entries {
            let kept = built.get(&e.namespace, &e.key).unwrap();
            assert!(
                (kept.text.as_str(), kept.key_hash, kept.source_hash)
                    == (e.text.as_str(), e.key_hash, e.source_hash),
                "{culture}: the stock key {} changed",
                e.key
            );
        }
        for e in &built.entries {
            let added = stock.get(&e.namespace, &e.key).is_none();
            assert!(
                !added || suffixes.iter().any(|s| e.key.ends_with(s)),
                "{culture}: {} added",
                e.key
            );
        }
    }
    for r in &out.records {
        let own = match r.registry.as_str() {
            "string" => suffixes.iter().any(|s| r.key.ends_with(s)),
            "image" => ids.iter().any(|i| r.key.starts_with(&format!("track.{i}."))),
            _ => false,
        };
        assert!(
            own,
            "the runtime record {} {} is not one of a track's own",
            r.registry, r.key
        );
    }

    let stock_db = volta::stock_db(&game_dir).unwrap();
    let built = volta::apply(&stock_db, &out.db, &dir.0.join("volta")).unwrap();
    assert!(built.failed.is_empty(), "{:?}", built.failed);
    let (a, b) = (dir.0.join("stock.db"), dir.0.join("built.db"));
    std::fs::write(&a, &stock_db).unwrap();
    std::fs::write(&b, &built.db).unwrap();
    let stock_rows = rows_of(&Connection::open(a).unwrap(), &ids);
    let built_rows = rows_of(&Connection::open(b).unwrap(), &ids);
    assert_eq!(
        stock_rows.keys().collect::<Vec<_>>(),
        built_rows.keys().collect::<Vec<_>>()
    );
    for (table, rows) in &stock_rows {
        assert!(rows == &built_rows[table], "{table}: a stock row changed");
    }
    let c = Connection::open(dir.0.join("built.db")).unwrap();
    if ids.contains(&36) {
        let (time, driver, year, first, kind): (f64, i64, i64, i64, i64) = c
            .query_row(
                "SELECT FastestLap, FastestLapDriverID, FastestLapYear, FirstRace, TypeOfTrack FROM Races_Tracks \
                 WHERE TrackID = 36",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!((time, driver, year, first, kind), (83.135, 536, 1997, 1986, 0));
        let name: String = c
            .query_row(
                "SELECT LastName FROM Staff_BasicData WHERE StaffID = 536",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(name, "Frentzen");
        let past: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM Races WHERE TrackID = 36 AND SeasonID < 2024",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(past, 0, "a track that never hosted a race has no history");
    }
    if ids.contains(&38) {
        let results: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM Races_Results r JOIN Races x ON x.RaceID = r.RaceID WHERE x.TrackID = 38 \
                 AND x.SeasonID = 2020",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(results, 20);
    }
    if ids.contains(&43) {
        let (time, year): (f64, i64) = c
            .query_row(
                "SELECT FastestLap, FastestLapYear FROM Races_Tracks WHERE TrackID = 43",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((time, year), (0.0, 0), "a reverse layout has no lap record");
    }
}

#[test]
fn a_career_racing_at_an_own_id_is_at_risk_until_its_addon_is_on() {
    let dir = Dir::new("own-at-risk");
    let saves = dir.0.join("SaveGames");
    let db = career_db(
        &dir,
        "INSERT INTO Races_Templates VALUES (31, 1);
         UPDATE Races SET TrackID = 31 WHERE RaceID = 151; UPDATE Races SET TrackID = 77 WHERE RaceID = 152;",
    );
    dir.file(
        "SaveGames/save2.sav",
        &crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    );
    let root = dir.0.join("data");
    let schemas = crate::games::f1_manager_24::build::records::Schemas::built_in();
    let found = careers::at_risk_with(&root, &saves, &schemas);
    let got: Vec<_> = found
        .iter()
        .map(|c| (c.slot.as_str(), c.track.as_deref(), c.round, c.races.as_slice()))
        .collect();
    assert_eq!(
        got,
        [
            (
                "new_31",
                Some("Autopolis (mod.f1m-autopolis)"),
                Some(2),
                [151].as_slice()
            ),
            ("new_77", None, Some(3), [152].as_slice()),
        ]
    );
    assert!(
        careers::line(&found[0]).contains("track id 31"),
        "{}",
        careers::line(&found[0])
    );
    assert!(careers::line(&found[1]).contains("install the addon with that track"));
    let stand = careers::standins_with(
        &crate::games::f1_manager_24::build::addons::Folder::new(&root),
        Some(&saves),
        &schemas,
    );
    assert_eq!(
        stand
            .iter()
            .map(|s| (s.id, s.name.as_str(), s.base, s.addon.is_none()))
            .collect::<Vec<_>>(),
        vec![
            (31, "Autopolis (not installed)", 2, true),
            (77, "77 (not installed)", 2, true)
        ]
    );
}

#[test]
fn migrate_all_moves_real_careers_to_their_addons_ids_and_backs_each_up() {
    let Ok(samples) = std::env::var("SWOFTY_F1M_SAMPLES") else {
        eprintln!("skipped: set SWOFTY_F1M_SAMPLES to a folder with an F1 Manager 2024 career");
        return;
    };
    let Some(sample) = crate::games::f1_manager_24::saves::list(Path::new(&samples))
        .into_iter()
        .next()
    else {
        eprintln!("skipped: no career in {samples}");
        return;
    };
    let dir = Dir::new("migrate-all");
    let root = dir.0.join("data");
    let saves = dir.0.join("SaveGames");
    std::fs::create_dir_all(&saves).unwrap();
    let setup = dir.0.join("setup");
    let mut firsts: Vec<i64> = Vec::new();
    for (name, slot, nth) in [("save2.sav", 16, 0), ("save3.sav", 8, 1)] {
        let path = saves.join(name);
        std::fs::copy(&sample.path, &path).unwrap();
        let mut career = crate::games::f1_manager_24::career::Career::open(&path).unwrap();
        let race: i64 = career
            .db()
            .conn
            .query_row(
                "SELECT RaceID FROM Races WHERE State = 0 ORDER BY Day LIMIT 1 OFFSET ?1",
                [nth],
                |r| r.get(0),
            )
            .unwrap();
        career
            .write(|w| {
                w.label("test");
                let was: i64 = w
                    .db()
                    .conn
                    .query_row("SELECT TrackID FROM Races WHERE RaceID = ?1", [race], |r| {
                        r.get(0)
                    })
                    .map_err(|e| crate::Error::Other(e.to_string()))?;
                w.db()
                    .conn
                    .execute("UPDATE Races SET TrackID = ?1 WHERE RaceID = ?2", [slot, race])
                    .map_err(|e| crate::Error::Other(e.to_string()))?;
                w.noted(
                    crate::games::f1_manager_24::career::edit::Edit {
                        table: "Races".into(),
                        rowid: race,
                        column: "TrackID".into(),
                        value: crate::games::f1_manager_24::career::db::Cell::Int(slot),
                    },
                    crate::games::f1_manager_24::career::db::Cell::Int(was),
                );
                Ok(())
            })
            .unwrap();
        career.save(&setup).unwrap();
        firsts.push(race);
    }
    let track_of = |name: &str, race: i64| -> i64 {
        crate::games::f1_manager_24::career::Career::open(&saves.join(name))
            .unwrap()
            .db()
            .conn
            .query_row("SELECT TrackID FROM Races WHERE RaceID = ?1", [race], |r| {
                r.get(0)
            })
            .unwrap()
    };
    let rows_of = |name: &str, track: i64| -> i64 {
        crate::games::f1_manager_24::career::Career::open(&saves.join(name))
            .unwrap()
            .db()
            .conn
            .query_row(
                "SELECT count(*) FROM Races_Tracks WHERE TrackID = ?1",
                [track],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(
        (track_of("save2.sav", firsts[0]), track_of("save3.sav", firsts[1])),
        (16, 8)
    );
    let addon = |id: &str, key: &str, name: &str, at: u32| {
        let dir_of = format!("data/games/f1_manager_24/addons/{id}");
        dir.file(
            &format!("{dir_of}/swofty.json"),
            json!({ "id": id, "name": name, "version": "0.2.0", "kind": ["track"],
                "compat": { "game": "f1_manager_24", "std": "^1" } })
            .to_string()
            .as_bytes(),
        );
        dir.file(
            &format!("{dir_of}/registry/track.json"),
            json!({ "records": [{ "registry": "track", "key": key,
                "data": { "slot": "new", "id": at, "base": "bahrain", "layout": "reverse", "name": name } }] })
            .to_string()
            .as_bytes(),
        );
    };
    addon(
        "twilight.f1m-bahrain-reverse",
        "bahrain-reverse",
        "Bahrain Reverse",
        43,
    );
    addon("twilight.f1m-saudi-reverse", "saudi-reverse", "Saudi Reverse", 44);
    addon("pajko.f1m-jerez", "jerez", "Jerez", 36);
    dir.file(
        "data/games/f1_manager_24/enabled.json",
        br#"{"enabled": ["twilight.f1m-bahrain-reverse", "twilight.f1m-saudi-reverse", "pajko.f1m-jerez"]}"#,
    );
    let mut schemas = crate::games::f1_manager_24::build::records::Schemas::built_in();
    schemas.insert("track", schema());
    let found = careers::to_migrate_with(&root, &saves, &schemas);
    assert_eq!(found.len(), 2, "{found:?}");
    let key = found[0].key.clone();
    assert!(found.iter().all(|c| c.key == key));

    let none = careers::migrate_all_with(&root, &saves, &[], &schemas).unwrap();
    assert_eq!(
        none.len(),
        1,
        "the slot 16 career moves on its own, the slot 8 one waits: {none:?}"
    );
    assert_eq!(track_of("save2.sav", firsts[0]), 43);
    assert_eq!(track_of("save3.sav", firsts[1]), 8);
    assert!(rows_of("save2.sav", 43) > 0, "the save has the track's own rows");
    assert_eq!(crate::games::f1_manager_24::saves::backups(&root).len(), 1);

    let lines = careers::migrate_all_with(&root, &saves, &[(key, 8, 44)], &schemas).unwrap();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(track_of("save3.sav", firsts[1]), 44);
    assert!(rows_of("save3.sav", 44) > 0);
    assert_eq!(crate::games::f1_manager_24::saves::backups(&root).len(), 2);
    let again = careers::migrate_all_with(&root, &saves, &[], &schemas).unwrap();
    assert!(again.is_empty(), "{again:?}");
    assert_eq!(crate::games::f1_manager_24::saves::backups(&root).len(), 2);
    let before = crate::games::f1_manager_24::career::Career::open(
        &crate::games::f1_manager_24::saves::backups(&root)[0],
    )
    .unwrap();
    assert!(
        before
            .db()
            .conn
            .query_row("SELECT count(*) FROM Races WHERE TrackID IN (16, 8)", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap()
            >= 1
    );
}

/// More Action's variants (`F1M_MOREACTION_UTOC`, the `.utoc` of each of its sets, `:` apart) carries its own `RaceTrackDataAsset`
/// with the stock tracks' values changed. A build over it keeps every one of those entries and adds the own id's.
#[test]
fn a_track_at_an_own_id_is_added_to_the_race_track_table_a_pak_addon_mounts() {
    let (Some(game_dir), Some(utocs)) = (
        std::env::var_os("F1M_GAME_DIR").map(PathBuf::from),
        std::env::var("F1M_MOREACTION_UTOC").ok(),
    ) else {
        return;
    };
    for utoc in utocs.split(':') {
        own_id_track_over_more_action(&game_dir, Path::new(utoc));
    }
}

/// A track mod's TrackHub container (`F1M_TRACKHUB_UTOC`) carries its own `RaceTrackDataAsset` with an entry of its
/// own. A build over it keeps that entry and adds the own id's.
#[test]
fn a_track_a_players_track_hub_pak_added_to_the_race_track_table_is_kept() {
    let (Some(game_dir), Some(utoc)) = (
        std::env::var_os("F1M_GAME_DIR").map(PathBuf::from),
        std::env::var_os("F1M_TRACKHUB_UTOC").map(PathBuf::from),
    ) else {
        return;
    };
    let base = Paks::new(&game_dir);
    let layered = stock::Layered::new(&base, &[]).over_race_tables(&utoc);
    for rel in [assets::TRACK_DATA, assets::AUTOGENERATED] {
        assets::readable(&layered.package(rel).unwrap()).unwrap();
    }
    let theirs = layered.package(assets::TRACK_DATA).unwrap();
    assert_ne!(theirs, base.package(assets::TRACK_DATA).unwrap());
    let slot = Slot::new_id(37).unwrap();
    let made = assets::track_data(&theirs, &[(slot, &SLOTS[11])], &[], &[], &[]).unwrap();
    let tracks = |bytes: &[u8]| -> Vec<String> {
        Zen::parse(bytes)
            .unwrap()
            .names
            .into_iter()
            .filter(|n| n.starts_with("ERaceTrack::"))
            .collect()
    };
    let (before, after) = (tracks(&theirs), tracks(&made));
    assert!(before.iter().all(|n| after.contains(n)));
    assert!(after.contains(&format!("ERaceTrack::{}", slot.name)));
}

fn own_id_track_over_more_action(game_dir: &Path, utoc: &Path) {
    let base = Paks::new(game_dir);
    let layered = stock::Layered::new(&base, &[utoc.to_path_buf()]);
    let stock_bytes = base.package(assets::TRACK_DATA).unwrap();
    let modded = layered.package(assets::TRACK_DATA).unwrap();
    assert_ne!(
        modded, stock_bytes,
        "the mod's table is the one the build starts from"
    );
    assert_eq!(layered.used(), [assets::TRACK_DATA]);
    assert_eq!(
        layered.package(assets::AUTOGENERATED).unwrap(),
        base.package(assets::AUTOGENERATED).unwrap()
    );
    assert_eq!(
        layered.store_entry(assets::AUTOGENERATED).unwrap(),
        base.store_entry(assets::AUTOGENERATED).unwrap()
    );

    let out = std::env::temp_dir().join(format!("moreaction-without-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let key = stock::key();
    let whole = Container::open(utoc, Some(&key)).unwrap();
    let paths = crate::games::f1_manager_24::build::paks::without(
        utoc,
        "zzzz_swofty_2_a_P",
        &out,
        &[assets::TRACK_DATA.to_owned()],
        false,
    )
    .unwrap()
    .expect("the set holds the race track table");
    let cut = Container::open(&paths[0], None).unwrap();
    assert!(cut.file(assets::TRACK_DATA).is_none());
    assert_eq!(cut.files().len() + 1, whole.files().len());
    for f in cut.files() {
        assert_eq!(
            cut.read(&f.path).unwrap(),
            whole.read(&f.path).unwrap(),
            "{}",
            f.path
        );
    }
    std::fs::remove_dir_all(&out).unwrap();

    let new = Slot::new_id(29).unwrap();
    let pairs = [(new, Slot::by_key("bahrain").unwrap())];
    let built = assets::track_data(&modded, &pairs, &[], &[], &[]).unwrap();
    let zen = Zen::parse(&built).unwrap();
    assert!(zen.names.iter().any(|n| n == "ERaceTrack::Swofty29"));

    let mods_values = assets::stock_values(&modded, &[new]).unwrap();
    let after = assets::stock_values(&built, &[new]).unwrap();
    let stock_values = assets::stock_values(&stock_bytes, &[new]).unwrap();
    assert!(mods_values.len() >= 24);
    assert_eq!(mods_values.len(), after.len());
    for (a, b) in mods_values.iter().zip(&after) {
        assert!(a == b, "the mod's entry {} changed", a.0);
    }
    let changed = mods_values
        .iter()
        .zip(&stock_values)
        .filter(|(m, s)| m != s)
        .count();
    assert!(changed > 0, "the mod changes some stock track's entry");
    let alone = assets::track_data(&stock_bytes, &pairs, &[], &[], &[]).unwrap();
    let alone_values = assets::stock_values(&alone, &[new]).unwrap();
    assert!(
        alone_values.iter().zip(&after).any(|(a, b)| a != b),
        "without the layer the mod's values would be gone"
    );
    assert_eq!(
        zen.export_data(0).unwrap().len(),
        Zen::parse(&modded).unwrap().export_data(0).unwrap().len()
            + 8
            + mods_values.iter().find(|v| v.0 == "Bahrain").unwrap().1.len()
    );
    assert_eq!(assets::track_data(&built, &pairs, &[], &[], &[]).unwrap(), built);
    for base_slot in SLOTS.iter().filter(|s| mods_values.iter().any(|v| v.0 == s.name)) {
        for (time, ratio) in [(TimeOfDay::Day, 0.8), (TimeOfDay::Night, 1.2)] {
            let pairs = [(new, base_slot)];
            let in_stock = assets::track_data(&stock_bytes, &pairs, &[], &[(new, time)], &[(new, ratio)]);
            let built = assets::track_data(&modded, &pairs, &[], &[(new, time)], &[(new, ratio)]);
            assert_eq!(
                in_stock.is_ok(),
                built.is_ok(),
                "{} over {}: the stock {:?}, the mod's {:?}",
                base_slot.name,
                utoc.display(),
                in_stock.err(),
                built.as_ref().err()
            );
            let Ok(built) = built else {
                continue;
            };
            let after = assets::stock_values(&built, &[new]).unwrap();
            assert!(
                mods_values.iter().zip(&after).all(|(a, b)| a == b),
                "{}",
                base_slot.name
            );
        }
    }
}

/// Own ids no addon on builds get entries in both race-sim maps copied from their base, the stock entries stay byte for
/// byte, and the slots come out without a level of their own.
#[test]
fn stand_ins_get_data_entries_and_no_level_and_leave_every_stock_entry_as_it_is() {
    let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
        return;
    };
    let paks = Paks::new(&game_dir);
    let dir = Dir::new("standins");
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &[],
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: None,
    };
    let mut out = Out {
        standins: vec![
            StandIn {
                id: 29,
                name: "Off Track".to_owned(),
                base: 5,
                addon: Some(("x.off".to_owned(), "Off".to_owned())),
            },
            StandIn {
                id: 31,
                name: "31 (not installed)".to_owned(),
                base: 2,
                addon: None,
            },
        ],
        ..Out::default()
    };
    Tracks.apply(&[], &cx, &mut out);
    assert!(out.dropped.is_empty(), "{:?}", out.dropped);
    assert_eq!(
        out.standin_slots,
        vec![("Swofty29".to_owned(), 29, 5), ("Swofty31".to_owned(), 31, 2)]
    );
    assert!(out.track_slots.is_empty());
    let paths: Vec<&str> = out.packages.iter().map(|p| p.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            assets::TRACK_DATA,
            assets::AUTOGENERATED,
            assets::RACES_PS,
            audio::SCENE_MANAGER
        ]
    );
    let new = [Slot::new_id(29).unwrap(), Slot::new_id(31).unwrap()];
    for rel in [assets::TRACK_DATA, assets::AUTOGENERATED] {
        let built = out.packages.iter().find(|p| p.path == rel).unwrap();
        let zen = Zen::parse(&built.data).unwrap();
        for id in [29, 31] {
            assert!(
                zen.names.iter().any(|n| *n == format!("ERaceTrack::Swofty{id}")),
                "{rel} {id}"
            );
        }
        let stock = assets::stock_values(&paks.package(rel).unwrap(), &new).unwrap();
        let after = assets::stock_values(&built.data, &new).unwrap();
        assert!(stock.len() >= 24, "{rel}");
        assert_eq!(stock, after, "{rel}: a stock entry changed");
    }
    let sound = out
        .packages
        .iter()
        .find(|p| p.path == audio::SCENE_MANAGER)
        .unwrap();
    let zen = Zen::parse(&sound.data).unwrap();
    for id in [29, 31] {
        assert!(
            zen.names.iter().any(|n| *n == format!("ERaceTrack::Swofty{id}")),
            "{id}"
        );
    }
}

#[test]
fn own_id_tracks_are_left_out_with_one_line_when_the_native_loader_cannot_take_them() {
    let dir = Dir::new("own-ids-off");
    let on = vec![addon(&dir.0)];
    let r = record(
        &on[0],
        json!({ "slot": "new", "id": 29, "base": "jeddah", "name": "Slot 29 Test" }),
    );
    let paks = Paks::new(Path::new("/nonexistent"));
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &on,
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: Some("this copy's game build (abcdef012345) isn't supported by the native loader yet"),
    };
    let mut out = Out::default();
    Tracks.apply(std::slice::from_ref(&r), &cx, &mut out);
    assert!(
        out.dropped.is_empty(),
        "no problem, so Play isn't refused: {:?}",
        out.dropped
    );
    assert!(out.track_slots.is_empty() && out.packages.is_empty() && out.files.is_empty());
    let left: Vec<&String> = out.lines.iter().filter(|l| l.contains("left out")).collect();
    assert_eq!(left.len(), 1, "{:?}", out.lines);
    assert!(left[0].contains("Slot 29 Test") && left[0].contains("isn't supported by the native loader"));
}

/// A stand-in's entries are copied from the table a pak addon mounts (`F1M_MOREACTION_UTOC`, as above), through the
/// same stock the build gives the tracks, and the mod's own entries stay as it made them.
#[test]
fn stand_ins_copy_the_table_a_pak_addon_mounts_and_keep_its_entries() {
    let (Some(game_dir), Some(utocs)) = (
        std::env::var_os("F1M_GAME_DIR").map(PathBuf::from),
        std::env::var("F1M_MOREACTION_UTOC").ok(),
    ) else {
        return;
    };
    for utoc in utocs.split(':') {
        let base = Paks::new(&game_dir);
        let layered = stock::Layered::new(&base, &[PathBuf::from(utoc)]);
        let dir = Dir::new("standins-layered");
        let resolved = Resolved::default();
        let cx = Ctx {
            stock: &layered,
            on: &[],
            resolved: &resolved,
            work: &dir.0,
            culture: None,
            own_ids_off: None,
        };
        let mut out = Out {
            standins: vec![StandIn {
                id: 29,
                name: "Off Track".to_owned(),
                base: 5,
                addon: Some(("x.off".to_owned(), "Off".to_owned())),
            }],
            ..Out::default()
        };
        Tracks.apply(&[], &cx, &mut out);
        assert!(out.dropped.is_empty(), "{:?}", out.dropped);
        let built = out
            .packages
            .iter()
            .find(|p| p.path == assets::TRACK_DATA)
            .expect("the track table is rebuilt");
        let zen = Zen::parse(&built.data).unwrap();
        assert!(zen.names.iter().any(|n| n == "ERaceTrack::Swofty29"));
        let modded = layered.package(assets::TRACK_DATA).unwrap();
        assert_ne!(modded, base.package(assets::TRACK_DATA).unwrap());
        let new = [Slot::new_id(29).unwrap()];
        assert_eq!(
            assets::stock_values(&modded, &new).unwrap(),
            assets::stock_values(&built.data, &new).unwrap(),
            "the mod's entries changed"
        );
        assert_eq!(
            built.store,
            Some(layered.store_entry(assets::TRACK_DATA).unwrap())
        );
    }
}

#[test]
fn steams_launch_option_is_asked_for_a_capability_or_a_dll_not_for_scripts() {
    crate::games::f1_manager_24::native::switch_api_on_for_test();
    use crate::games::f1_manager_24::{addons::Store, play::native_asked_in};
    let dir = Dir::new("native-asked");
    let root = dir.0.join("data");
    let asked = |extra: serde_json::Value| {
        let mut manifest = json!({ "id": "a.f1m-addon", "name": "Addon", "version": "1.0.0", "kind": ["ui"],
            "compat": { "game": "f1_manager_24", "std": "^1" } });
        manifest
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        dir.file(
            "data/games/f1_manager_24/addons/a.f1m-addon/swofty.json",
            manifest.to_string().as_bytes(),
        );
        Store::new(&root).set_enabled("a.f1m-addon", true).unwrap();
        assert_eq!(Store::new(&root).on().len(), 1, "{manifest}");
        native_asked_in(&root, None)
    };
    dir.file("data/games/f1_manager_24/addons/a.f1m-addon/ui/main.js", b"");
    dir.file(
        "data/games/f1_manager_24/addons/a.f1m-addon/native/addon.dll",
        b"",
    );
    assert!(!asked(json!({})));
    assert!(asked(json!({ "native": ["race.read"] })));
    assert!(asked(
        json!({ "operations": { "native": [{ "dll": "native/addon.dll" }] } })
    ));
}

#[test]
fn a_stand_in_is_made_only_for_an_id_a_save_races_and_only_then_is_native_asked() {
    let dir = Dir::new("standins-raced");
    let saves = dir.0.join("SaveGames");
    let db = career_db(
        &dir,
        "INSERT INTO Races_Templates VALUES (31, 1);
         UPDATE Races SET TrackID = 31 WHERE RaceID = 151; UPDATE Races SET TrackID = 77 WHERE RaceID = 152;",
    );
    dir.file(
        "SaveGames/save2.sav",
        &crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    );
    let root = dir.0.join("data");
    let addon = |id: &str, key: &str, name: &str, at: u32| {
        let dir_of = format!("data/games/f1_manager_24/addons/{id}");
        dir.file(
            &format!("{dir_of}/swofty.json"),
            json!({ "id": id, "name": name, "version": "0.2.0", "kind": ["track"],
                "compat": { "game": "f1_manager_24", "std": "^1" } })
            .to_string()
            .as_bytes(),
        );
        dir.file(
            &format!("{dir_of}/registry/track.json"),
            json!({ "records": [{ "registry": "track", "key": key,
                "data": { "slot": "new", "id": at, "base": "bahrain", "layout": "reverse", "name": name } }] })
            .to_string()
            .as_bytes(),
        );
    };
    let mut schemas = crate::games::f1_manager_24::build::records::Schemas::built_in();
    schemas.insert("track", schema());
    addon("a.f1m-raced", "raced", "Raced", 31);
    addon("b.f1m-quiet", "quiet", "Quiet", 44);
    let folder = crate::games::f1_manager_24::build::addons::Folder::new(&root);
    let got = |saves_dir: Option<&Path>| {
        careers::standins_with(&folder, saves_dir, &schemas)
            .iter()
            .map(|t| (t.id, t.addon.as_ref().map(|a| a.0.clone())))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        got(Some(&saves)),
        vec![(31, Some("a.f1m-raced".to_owned())), (77, None)],
        "the raced off addon and the raced id nobody has, not the quiet addon"
    );
    assert_eq!(got(None), vec![], "without a saves folder nothing is raced");
    assert!(!crate::games::f1_manager_24::play::native_asked_in(&root, None));
    let empty = dir.0.join("EmptySaves");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(!crate::games::f1_manager_24::play::standins_asked_in(
        &root,
        Some(&empty)
    ));
}

#[test]
fn the_newest_career_naming_tracks_without_track_slots_is_found_moved_aside_and_put_back() {
    let dir = Dir::new("unloadable");
    let saves = dir.0.join("SaveGames");
    let db = career_db(
        &dir,
        "UPDATE Races SET TrackID = 34 WHERE RaceID = 151; UPDATE Races SET TrackID = 35 WHERE RaceID = 152;
         INSERT INTO Races VALUES (153, 2025, 45742, 39, 0);",
    );
    let file = crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]);
    dir.file("SaveGames/Autosave.sav", &file);
    let root = dir.0.join("data");
    let found = careers::unloadable(&root, &saves, true, &dir.0)
        .expect("the career races at Hanoi, Hockenheim and Sepang");
    assert_eq!(found.tracks, ["Hanoi (34)", "Hockenheim (35)", "Sepang (39)"]);
    assert_eq!(found.save, saves.join("Autosave.sav"));

    let aside = careers::move_aside(&root, &found.save).unwrap();
    assert!(!found.save.exists(), "the game no longer sees the save");
    assert_eq!(
        std::fs::read(&aside.backup).unwrap(),
        file,
        "its whole copy is in the backups"
    );
    assert!(
        aside
            .backup
            .starts_with(root.join(crate::games::f1_manager_24::saves::BACKUPS))
    );
    assert_eq!(careers::asides(&root), vec![aside.clone()]);
    assert!(careers::unloadable(&root, &saves, true, &dir.0).is_none());

    std::fs::write(&found.save, b"another save").unwrap();
    assert!(
        careers::restore_aside(&aside).is_err(),
        "never over a save that is there"
    );
    std::fs::remove_file(&found.save).unwrap();
    let said = careers::restore_aside(&aside).unwrap();
    assert!(said.contains("is back in the saves folder"), "{said}");
    assert_eq!(std::fs::read(&found.save).unwrap(), file);
    assert!(aside.backup.is_file(), "the backup stays");
    assert!(careers::asides(&root).is_empty());
}

#[test]
fn a_career_that_races_only_the_games_own_tracks_is_not_offered_to_move_aside() {
    let dir = Dir::new("unloadable-stock");
    let db = career_db(&dir, "UPDATE Races SET TrackID = 2 WHERE RaceID = 151;");
    dir.file(
        "SaveGames/Autosave.sav",
        &crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    );
    for own_ids_off in [true, false] {
        assert!(
            careers::unloadable(&dir.0.join("data"), &dir.0.join("SaveGames"), own_ids_off, &dir.0).is_none()
        );
    }
}

fn steam_layout_save(dir: &Dir, sql: &str) -> PathBuf {
    let db = career_db(dir, sql);
    dir.file(
        "SaveGames/Autosave.sav",
        &crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    );
    dir.0.join("SaveGames")
}

#[test]
fn only_a_copy_that_cannot_take_the_tracks_is_offered_to_move_a_career_aside() {
    let dir = Dir::new("steam-covered");
    let saves = steam_layout_save(
        &dir,
        "UPDATE Races SET TrackID = 34 WHERE RaceID = 151; UPDATE Races SET TrackID = 35 WHERE RaceID = 152;
         INSERT INTO Races VALUES (153, 2025, 45742, 39, 0);",
    );
    let root = dir.0.join("data");
    assert_eq!(careers::needing_files(&root, &saves), 1);
    assert_eq!(
        careers::needing(&root, &saves),
        ["Autosave/14AB3A7D80C56D21706021A9BEE6A2C5"]
    );
    assert!(
        careers::unloadable_with(&root, &saves, false, || false).is_none(),
        "stand-ins cover every track on such a copy"
    );
    let off = careers::unloadable_with(&root, &saves, true, || false).expect("an Epic copy can't");
    assert_eq!(off.tracks, ["Hanoi (34)", "Hockenheim (35)", "Sepang (39)"]);
    assert!(off.needs_steam);

    let conflict = careers::unloadable_with(&root, &saves, false, || true)
        .expect("the community multiplayer mod disables native track slots on Steam");
    assert!(!conflict.needs_steam);
    assert!(conflict.blocked_by_community_mod);

    let dir = Dir::new("steam-free-slot");
    let saves = steam_layout_save(&dir, "UPDATE Races SET TrackID = 8 WHERE RaceID = 151;");
    assert!(careers::unloadable_with(&dir.0.join("data"), &saves, true, || false).is_none());
}

#[test]
fn careers_on_the_games_own_tracks_and_unreadable_saves_need_no_files() {
    let dir = Dir::new("needing-none");
    let saves = steam_layout_save(&dir, "UPDATE Races SET TrackID = 2 WHERE RaceID = 151;");
    dir.file("SaveGames/Broken.sav", b"not a career");
    assert_eq!(careers::needing_files(&dir.0.join("data"), &saves), 0);
}

#[test]
fn a_later_save_can_mirror_strategies_after_losing_the_stock_season() {
    let dir = Dir::new("save-strategy-season");
    let c = save(&dir);
    c.execute_batch(
        "PRAGMA foreign_keys = OFF;
         CREATE TABLE Seasons (SeasonID INTEGER PRIMARY KEY, PrizePool INTEGER NOT NULL DEFAULT 500000000);
         INSERT INTO Seasons VALUES (2025, 42);
         ALTER TABLE Races_Strategies ADD COLUMN SeasonID INTEGER REFERENCES Seasons(SeasonID);
         UPDATE Races_Strategies SET SeasonID = 2021 WHERE TrackID = 2;
         PRAGMA foreign_keys = ON;",
    )
    .unwrap();
    let track: Track = serde_json::from_value(
        json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "Bahrain Reverse", "laps": 50 }),
    )
    .unwrap();
    prepare_save(&c, &track).unwrap();
    assert_eq!(
        rows::<i64>(&c, "SELECT SeasonID FROM Races_Strategies WHERE TrackID = 43"),
        vec![2021, 2021]
    );
    assert!(rows::<String>(&c, "PRAGMA foreign_key_check(Races_Strategies)").is_empty());
    assert_eq!(
        rows::<i64>(&c, "SELECT PrizePool FROM Seasons ORDER BY SeasonID"),
        vec![500_000_000, 42]
    );
    c.execute_batch("UPDATE Seasons SET PrizePool = 17 WHERE SeasonID = 2021")
        .unwrap();
    prepare_save(&c, &track).unwrap();
    assert_eq!(
        rows::<i64>(&c, "SELECT PrizePool FROM Seasons ORDER BY SeasonID"),
        vec![17, 42]
    );
}

#[test]
fn every_own_track_id_a_career_database_has_in_any_table_is_referenced() {
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Player_State (CurrentSeason INTEGER);\
         CREATE TABLE Races (RaceID INTEGER PRIMARY KEY, TrackID INTEGER, State INTEGER, SeasonID INTEGER);\
         CREATE TABLE Races_Templates (TrackID INTEGER PRIMARY KEY, Disabled INTEGER);\
         CREATE TABLE Races_Tracks (TrackID INTEGER PRIMARY KEY);\
         CREATE TABLE Other (X INTEGER);\
         INSERT INTO Races VALUES (1, 2, 2, 2025), (2, 36, 2, 2025), (3, 28, 0, 2025), (4, 44, 0, 2025), (5, 900, 0, 2025);\
         INSERT INTO Races_Templates VALUES (2, 0), (39, 1);\
         INSERT INTO Races_Tracks VALUES (2), (28), (35), (36);",
    )
    .unwrap();
    assert_eq!(careers::referenced(&c).unwrap(), vec![35, 36, 39, 44]);
}

#[test]
fn the_two_stock_ids_without_autogenerated_data_count_only_in_races_to_come_and_templates_that_are_on() {
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Player_State (CurrentSeason INTEGER);\
         INSERT INTO Player_State VALUES (2025);\
         CREATE TABLE Races (RaceID INTEGER PRIMARY KEY, SeasonID INTEGER, TrackID INTEGER, State INTEGER);\
         CREATE TABLE Races_Templates (TrackID INTEGER, Disabled INTEGER);\
         CREATE TABLE Races_Tracks (TrackID INTEGER PRIMARY KEY);\
         INSERT INTO Races VALUES (1, 2021, 8, 2), (2, 2021, 16, 0), (3, 2025, 27, 0), (4, 2025, 1, 0);\
         INSERT INTO Races_Templates VALUES (8, 1), (16, 1);\
         INSERT INTO Races_Tracks VALUES (8), (16), (27);",
    )
    .unwrap();
    assert_eq!(careers::referenced(&c).unwrap(), vec![27]);
    c.execute_batch(
        "INSERT INTO Races VALUES (5, 2026, 8, 0); UPDATE Races_Templates SET Disabled = 0 WHERE TrackID = 16;",
    )
    .unwrap();
    assert_eq!(careers::referenced(&c).unwrap(), vec![8, 16, 27]);
}

#[test]
fn a_save_racing_count_or_a_stock_id_without_data_gets_a_stand_in_copying_hungaroring() {
    let dir = Dir::new("standins-gaps");
    let saves = dir.0.join("SaveGames");
    let db = career_db(
        &dir,
        "INSERT INTO Races_Templates VALUES (16, 0);
         UPDATE Races SET TrackID = 27 WHERE RaceID = 151; UPDATE Races SET TrackID = 8 WHERE RaceID = 152;",
    );
    dir.file(
        "SaveGames/save1.sav",
        &crate::games::f1_manager_24::saves::tests::career_file([&db, &db, &db]),
    );
    let root = dir.0.join("data");
    let folder = crate::games::f1_manager_24::build::addons::Folder::new(&root);
    let schemas = crate::games::f1_manager_24::build::records::Schemas::built_in();
    let got: Vec<_> = careers::standins_with(&folder, Some(&saves), &schemas)
        .into_iter()
        .map(|s| (s.id, s.name, s.base))
        .collect();
    assert_eq!(
        got,
        vec![
            (8, "PaulRicard (no track data)".to_owned(), careers::FALLBACK_BASE),
            (16, "Sochi (no track data)".to_owned(), careers::FALLBACK_BASE),
            (27, "27 (no track data)".to_owned(), careers::FALLBACK_BASE),
        ]
    );
    assert_eq!(
        SLOTS.iter().find(|s| s.id == careers::FALLBACK_BASE).unwrap().key,
        "hungaroring"
    );
    let bare = careers::check_with(&root, &saves, &schemas, true);
    assert!(bare.iter().all(|l| !l.contains("stand-in")), "{bare:?}");
    assert!(bare.iter().any(|l| l.contains("the vanilla profile")), "{bare:?}");
    assert!(careers::needing_files(&root, &saves) > 0);
    let lines = careers::check_with(&root, &saves, &schemas, false);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines
            .iter()
            .all(|l| l.contains("stand-in") && l.contains("hungaroring")),
        "{lines:?}"
    );
    assert!(lines[2].contains("TrackID 27"), "{lines:?}");
    assert!(std::fs::read(saves.join("save1.sav")).is_ok());
}

#[test]
fn a_team_with_no_teams_row_and_a_track_id_past_the_last_are_reported_and_a_clean_career_says_nothing() {
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY);\
         CREATE TABLE Player (TeamID INTEGER);\
         CREATE TABLE Staff_Contracts (StaffID INTEGER, TeamID INTEGER);\
         CREATE TABLE Races (RaceID INTEGER PRIMARY KEY, TrackID INTEGER);\
         CREATE TABLE Races_Templates (TrackID INTEGER, Disabled INTEGER);\
         INSERT INTO Teams VALUES (1), (2);\
         INSERT INTO Player VALUES (1);\
         INSERT INTO Staff_Contracts VALUES (1, 1), (2, 2), (3, -1), (4, 0);\
         INSERT INTO Races VALUES (1, 5);",
    )
    .unwrap();
    assert_eq!(careers::uncovered(&c).unwrap(), Vec::<String>::new());
    c.execute_batch(
        "INSERT INTO Staff_Contracts VALUES (5, 11), (6, 11); INSERT INTO Races VALUES (2, 200);",
    )
    .unwrap();
    let found = careers::uncovered(&c).unwrap();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("TrackID 200"));
    assert!(found[1].contains("Staff_Contracts.TeamID = 11 on 2 row(s)"));
}

#[test]
fn own_ids_off_drops_only_the_stand_ins_that_need_the_native_loader() {
    let at = |id, base| crate::games::f1_manager_24::build::apply::StandIn {
        id,
        name: format!("t{id}"),
        base,
        addon: None,
    };
    let all = [at(8, 12), at(27, 12), at(29, 2)];
    let (kept, line) = crate::games::f1_manager_24::build::standins_to_build(&all, Some("why"));
    assert_eq!(kept.iter().map(|s| s.id).collect::<Vec<_>>(), [8, 27]);
    assert!(line.unwrap().contains("t29 (id 29)"));
    let (kept, line) = crate::games::f1_manager_24::build::standins_to_build(&all[..2], Some("why"));
    assert_eq!((kept.len(), line), (2, None));
}

/// Every id a save references has an entry in both race data maps after the build, the stock entries are the same, and
/// a stand-in for `COUNT` or a stock id copies Hungaroring's entry with its level.
#[test]
fn the_built_race_data_has_an_entry_for_count_paul_ricard_and_sochi_and_keeps_every_stock_entry() {
    let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
        return;
    };
    let paks = Paks::new(&game_dir);
    let dir = Dir::new("standins-gaps-data");
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &[],
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: Some("no native loader"),
    };
    let stand = |id| crate::games::f1_manager_24::build::apply::StandIn {
        id,
        name: format!("{id} (no track data)"),
        base: careers::FALLBACK_BASE,
        addon: None,
    };
    let mut out = Out {
        standins: vec![stand(8), stand(16), stand(27)],
        ..Out::default()
    };
    Tracks.apply(&[], &cx, &mut out);
    assert!(out.dropped.is_empty(), "{:?}", out.dropped);
    assert!(out.standin_slots.is_empty(), "no native slot is armed for them");
    let hungary = SLOTS.iter().find(|s| s.id == careers::FALLBACK_BASE).unwrap();
    for rel in [assets::TRACK_DATA, assets::AUTOGENERATED] {
        let stock = paks.package(rel).unwrap();
        let built = out
            .packages
            .iter()
            .find(|p| p.path == rel)
            .map_or(stock.clone(), |p| p.data.clone());
        let gaps = [
            (SLOTS.iter().find(|s| s.id == 8).unwrap(), hungary),
            (SLOTS.iter().find(|s| s.id == 16).unwrap(), hungary),
            (Slot::new_id(27).unwrap(), hungary),
        ];
        let again = assets::fill(&built, &gaps, &gaps).unwrap();
        assert_eq!(
            again, built,
            "{rel}: every gap has its entry, and filling again changes nothing"
        );
        let zen = Zen::parse(&built).unwrap();
        assert!(zen.names.iter().any(|n| n == "ERaceTrack::COUNT"), "{rel}");
        let new = [Slot::new_id(27).unwrap()];
        let before = assets::stock_values(&stock, &new).unwrap();
        let after = assets::stock_values(&built, &new).unwrap();
        assert!(
            before.iter().all(|v| after.contains(v)),
            "{rel}: a stock entry changed"
        );
        let value = |name: &str| after.iter().find(|v| v.0 == name).map(|v| v.1.clone());
        for name in ["PaulRicard", "Sochi"] {
            if before.iter().all(|v| v.0 != name) {
                assert_eq!(
                    value(name),
                    value("Hungaroring"),
                    "{rel}: {name} copies Hungaroring"
                );
            }
        }
    }
}

#[test]
fn the_hash_is_the_same_in_every_install_and_follows_the_files() {
    crate::games::f1_manager_24::native::switch_api_on_for_test();
    let (one, two) = (Dir::new("hash-one"), Dir::new("hash-two"));
    for dir in [&one, &two] {
        dir.file("art/flag.svg", b"<svg/>");
    }
    let data = |id: u32| json!({ "slot": "new", "id": id, "base": "jeddah", "name": "X", "art": { "flag": "art/flag.svg" } });
    let hash = |dir: &Dir, id: u32| {
        let track: Track = serde_json::from_value(data(id)).unwrap();
        track_hash(
            &data(id),
            &track,
            &dir.0,
            &mut Hashes::open(dir.0.join("hashes.json")),
            &mut Reading::default(),
        )
    };
    assert_eq!(hash(&one, 29), hash(&two, 45));
    two.file("art/flag.svg", b"<svg></svg>");
    assert_ne!(hash(&one, 29), hash(&two, 29));
}

/// Its time in CI's `junit.xml` is what a quarter of a gigabyte of a track's containers takes on the first Play.
#[test]
fn reading_a_quarter_gigabyte_of_track_files_shows_how_far_it_is_and_is_done_once() {
    crate::games::f1_manager_24::native::switch_api_on_for_test();
    let dir = Dir::new("hash-large");
    dir.file("paks/large.ucas", b"");
    let path = dir.0.join("paks/large.ucas");
    let large = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    large.set_len(256 << 20).unwrap();
    drop(large);
    let mut hashes = Hashes::open(dir.0.join("hashes.json"));
    let mut reading = Reading {
        done: 0,
        total: 512 << 20,
    };
    assert_eq!(reading.sha256(&path, &mut hashes).len(), 64);
    let seen = crate::counted().unwrap();
    assert_eq!((seen.what.as_str(), seen.done, seen.total), (READING, 256, 512));
    assert!(hashes.known(&path).is_some(), "the next build reads none of it");
    reading.sha256(&path, &mut hashes);
    assert_eq!(reading.done, 256 << 20);
}

#[test]
fn the_loader_takes_a_list_with_a_slot_for_every_own_id_and_no_more() {
    use crate::games::f1_manager_24::native::{
        TRACK_SLOT_IDS, TRACK_SLOTS_MAX, TrackSlot, track_slots_problem,
    };
    assert_eq!(TRACK_SLOTS_MAX, TRACK_SLOT_IDS.count());
    let all: Vec<TrackSlot> = TRACK_SLOT_IDS
        .map(|id| TrackSlot {
            name: format!("Swofty{id}"),
            id,
            base: 2,
            content: true,
        })
        .collect();
    assert_eq!(all.len(), 99);
    assert_eq!(track_slots_problem(&all), None);
    let mut over = all.clone();
    over.push(TrackSlot {
        name: "Extra".into(),
        id: 29,
        base: 2,
        content: true,
    });
    assert!(track_slots_problem(&over).unwrap().contains("keeps 99"));
}

/// The round count the game shows is the current season's races, which are the calendar the player plays, and only
/// before the season has any, the templates that are on.
#[test]
fn the_round_count_statement_counts_the_seasons_races_and_falls_back_to_the_templates() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE Player_State (CurrentSeason INTEGER);\
         INSERT INTO Player_State VALUES (2025);\
         CREATE TABLE Races (RaceID INTEGER PRIMARY KEY, SeasonID INTEGER, TrackID INTEGER);\
         CREATE TABLE Races_Templates (TrackID INTEGER PRIMARY KEY, Disabled INTEGER);",
    )
    .unwrap();
    for t in 1..=24 {
        c.execute("INSERT INTO Races_Templates VALUES (?1, 0)", [t])
            .unwrap();
    }
    for t in 25..=26 {
        c.execute("INSERT INTO Races_Templates VALUES (?1, 1)", [t])
            .unwrap();
    }
    let count = |c: &Connection, sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(
        count(&c, assets::ROUND_COUNT_SQL),
        24,
        "no races yet: the templates that are on"
    );
    for race in 1..=30 {
        c.execute(
            "INSERT INTO Races VALUES (?1, 2025, ?2)",
            [race, (race - 1) % 24 + 1],
        )
        .unwrap();
    }
    c.execute("INSERT INTO Races VALUES (100, 2024, 1)", []).unwrap();
    assert_eq!(
        count(&c, assets::ROUND_COUNT_SQL),
        30,
        "a 30 round calendar over 24 templates"
    );
    c.execute("UPDATE Races_Templates SET Disabled = 1", []).unwrap();
    assert_eq!(
        count(&c, assets::ROUND_COUNT_SQL),
        30,
        "templates a pack turned off don't lower it"
    );
}

/// The cooked statements asset has the count statement replaced and nothing else changed.
#[test]
fn the_games_statements_asset_gets_the_round_count_statement_and_keeps_its_other_statements() {
    let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
        return;
    };
    let paks = Paks::new(&game_dir);
    let stock = paks.package(assets::RACES_PS).unwrap();
    let built = assets::races_ps(&stock).unwrap();
    assert_ne!(built, stock);
    let zen = Zen::parse(&built).unwrap();
    let data = zen.export_data(0).unwrap();
    let has = |d: &[u8], s: &str| d.windows(s.len()).any(|w| w == s.as_bytes());
    assert!(has(data, assets::ROUND_COUNT_SQL));
    assert!(!has(
        data,
        "SELECT COUNT(*) FROM Races_Templates WHERE Disabled == 0\0"
    ));
    assert!(has(data, "SELECT COUNT(RaceID) FROM Races WHERE TrackID = ?1"));
    assert_eq!(assets::races_ps(&built).unwrap(), built, "again changes nothing");
}

#[test]
fn a_track_in_a_stock_slot_or_with_a_taken_id_is_left_out() {
    let dir = Dir::new("additive");
    let paks = Paks::new(Path::new("/nonexistent"));
    let one = addon(&dir.0);
    let mut two = addon(&dir.0);
    two.id = "swofty.f1m-other".to_owned();
    let on = vec![one, two];
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &on,
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: None,
    };
    for slot in ["sochi", "paul_ricard", "bahrain", "monaco"] {
        let r = record(&on[0], json!({ "slot": slot, "base": "bahrain", "name": "X" }));
        let mut out = Out::default();
        Tracks.apply(std::slice::from_ref(&r), &cx, &mut out);
        assert_eq!(out.dropped.len(), 1, "{slot}");
        assert!(
            out.dropped[0].text.contains("needs an update"),
            "{}",
            out.dropped[0].text
        );
    }

    let mut a = record(
        &on[0],
        json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "A" }),
    );
    a.id = "swofty.f1m-bahrain-reverse:track:a".to_owned();
    let mut b = record(
        &on[1],
        json!({ "slot": "new", "id": 43, "base": "bahrain", "name": "B" }),
    );
    b.id = "swofty.f1m-other:track:b".to_owned();
    b.addon = "swofty.f1m-other".to_owned();
    let mut out = Out::default();
    Tracks.apply(&[a, b], &cx, &mut out);
    assert!(
        out.warnings.iter().any(|w| w.starts_with("swofty.f1m-other:")
            && w.contains("is refused")
            && w.contains("swofty.f1m-bahrain-reverse:track:a")
            && w.contains("track id 43")),
        "the first takes the id and the second is refused, naming both: {:?}",
        out.warnings
    );
    assert!(
        out.dropped
            .iter()
            .all(|d| !d.text.contains("swofty.f1m-other:track:b")),
        "{:?}",
        out.dropped
    );
}

#[test]
fn two_tracks_with_one_id_keep_the_first_and_refuse_the_second_with_a_warning() {
    let dir = Dir::new("same-id");
    let on = vec![addon(&dir.0)];
    let make = |key: &str, order: u32| {
        Record::new(
            &on[0],
            (0, order as usize),
            "track",
            key,
            json!({ "slot": "new", "id": 29, "base": "jeddah", "name": key }),
            "registry/track.json",
        )
    };
    let (first, second) = (make("first", 0), make("second", 1));
    let paks = Paks::new(Path::new("/nonexistent"));
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &paks,
        on: &on,
        resolved: &resolved,
        work: &dir.0,
        culture: None,
        own_ids_off: None,
    };
    let mut out = Out::default();
    Tracks.apply(&[first.clone(), second.clone()], &cx, &mut out);
    let refused: Vec<&String> = out.warnings.iter().filter(|w| w.contains("is refused")).collect();
    assert_eq!(refused.len(), 1, "{:?}", out.warnings);
    assert!(
        refused[0].contains("track second") && refused[0].contains(&first.id),
        "{refused:?}"
    );
    assert!(
        out.dropped.iter().all(|d| !d.text.contains("refused")),
        "refusing the second does not stop Play: {:?}",
        out.dropped
    );
}
