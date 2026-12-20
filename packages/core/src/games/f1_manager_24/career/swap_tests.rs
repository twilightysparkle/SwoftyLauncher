use std::path::{Path, PathBuf};

use serde_json::json;

use super::swap::{Custom, customs_of};
use super::tests::fixture_db;
use super::*;
use crate::games::f1_manager_24::build::addons::Folder;
use crate::games::f1_manager_24::build::records::Schemas;
use crate::games::f1_manager_24::saves::tests::{career_file, temp};
use crate::games::f1_manager_24::tracks::careers;

/// The columns a track slot takes from its base track, and what a save's templates keep, for custom tracks; a past
/// race in the Paul Ricard slot without results, which a custom track there takes away; Monaco in its country.
const TRACK_ROWS: &str = "
ALTER TABLE Races_Tracks ADD COLUMN CountryID INTEGER;
ALTER TABLE Races_Tracks ADD COLUMN Laps INTEGER;
ALTER TABLE Races_Tracks ADD COLUMN FirstRace INTEGER;
ALTER TABLE Races_Tracks ADD COLUMN TrackLength REAL;
ALTER TABLE Races_Tracks ADD COLUMN TypeOfTrack INTEGER;
ALTER TABLE Races_Tracks ADD COLUMN PitLaneTimeLoss REAL;
ALTER TABLE Races_Tracks ADD COLUMN GreenFlagTimeLoss REAL;
ALTER TABLE Races_Tracks ADD COLUMN SafetyCarTimeLoss REAL;
ALTER TABLE Races_Tracks ADD COLUMN StartFinishLineOffset REAL;
ALTER TABLE Races_Tracks ADD COLUMN SprintLaps INTEGER;
ALTER TABLE Races_Tracks ADD COLUMN FastestLap REAL;
ALTER TABLE Races_Tracks ADD COLUMN FastestLapDriverID INTEGER;
ALTER TABLE Races_Tracks ADD COLUMN FastestLapYear INTEGER;
ALTER TABLE Races_Tracks ADD COLUMN SafetyCarChance REAL;
ALTER TABLE Races_Tracks ADD COLUMN ProfileText TEXT;
ALTER TABLE Races_Tracks ADD COLUMN LastWinner INTEGER;
ALTER TABLE Races_Tracks ADD COLUMN LastPolePosition INTEGER;
ALTER TABLE Races_Tracks ADD COLUMN MostWins INTEGER;
ALTER TABLE Races_Tracks ADD COLUMN IsF2Race INTEGER;
ALTER TABLE Races_Tracks ADD COLUMN IsF3Race INTEGER;
ALTER TABLE Races_Templates ADD COLUMN TemperatureSkew REAL NOT NULL DEFAULT 0;
ALTER TABLE Races_Templates ADD COLUMN Disabled INTEGER NOT NULL DEFAULT 0;
UPDATE Races_Tracks SET CountryID = 1 WHERE TrackID = 10;
UPDATE Races_Tracks SET CountryID = 2, Laps = 78, TrackLength = 3.337 WHERE TrackID = 6;
INSERT INTO Races_Tracks (TrackID, Name) VALUES (29, 'Swofty29');
INSERT INTO Seasons VALUES (2021);
INSERT INTO Races VALUES (5, 2021, 44460, 29, 2, 0, 20, 1, 0, 20, 1, 0, 20, 1, 0);
";

/// The test career with `sql` run on its database first.
fn save_with(name: &str, sql: &str) -> PathBuf {
    let t = temp(name);
    let db = t.join("career.db");
    std::fs::write(&db, fixture_db()).unwrap();
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch(sql).unwrap();
    drop(conn);
    let bytes = std::fs::read(&db).unwrap();
    let path = t.join("save0.sav");
    std::fs::write(&path, career_file([&bytes, b"older".as_slice(), b"oldest"])).unwrap();
    path
}

/// Each race of 2025 by RaceID: its track, day, format and the race session's sky, temperature and rain.
fn races(career: &Career) -> Vec<(i64, i64, i64, i64, i64, f64, f64)> {
    career
        .db
        .conn
        .prepare(
            "SELECT RaceID, TrackID, Day, WeekendType, WeatherStateRace, TemperatureRace, RainRace FROM Races \
             WHERE SeasonID = 2025 ORDER BY RaceID",
        )
        .unwrap()
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

fn monaco_reverse() -> Custom {
    Custom {
        addon: "x.monaco-reverse".into(),
        addon_name: "Monaco Reverse".into(),
        version: "1.0.0".into(),
        track: serde_json::from_value(
            json!({ "slot": "new", "id": 29, "base": "monaco", "layout": "reverse",
            "name": "Monaco Reverse", "country": "Monaco" }),
        )
        .unwrap(),
        slot: 29,
        base: 6,
        flag: None,
        photo: None,
    }
}

#[test]
fn a_round_takes_another_track_with_its_weather_and_keeps_its_day_and_format() {
    let path = save_with("swap-replace", "");
    let mut career = Career::open(&path).unwrap();
    let before = races(&career);
    let made = career.swap_track(3, 6, &[]).unwrap();
    assert!(made[0].label.contains("round 3"), "{}", made[0].label);
    assert!(
        made[0].label.contains("Silverstone to Monaco"),
        "{}",
        made[0].label
    );
    let after = races(&career);
    assert_eq!(after[0], before[0]);
    assert_eq!(after[1], before[1]);
    assert_eq!(after[2], (3, 6, 45753, 1, 2, 23.0, 0.0));
    assert!(career.dirty());

    career.undo().unwrap();
    assert_eq!(races(&career), before);
}

#[test]
fn a_track_already_on_the_calendar_trades_rounds_with_its_weather() {
    let path = save_with("swap-trade", "");
    let mut career = Career::open(&path).unwrap();
    let before = races(&career);
    let made = career.swap_track(2, 10, &[]).unwrap();
    assert!(
        made[0].label.contains("rounds 2 and 3 trade tracks"),
        "{}",
        made[0].label
    );
    let after = races(&career);
    assert_eq!(after[1], (2, 10, 45739, 0, 4, 18.0, 0.5));
    assert_eq!(after[2], (3, 1, 45753, 1, 2, 20.0, 0.3));
    let practice: (i64, f64, f64) = career
        .db
        .conn
        .query_row(
            "SELECT WeatherStatePractice, TemperaturePractice, RainPractice FROM Races WHERE RaceID = 3",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(practice, (1, 22.0, 0.1));

    career.swap_track(3, 10, &[]).unwrap();
    assert_eq!(races(&career), before);
}

#[test]
fn a_round_run_or_started_and_a_track_without_a_weekend_stay_as_they_are() {
    let path = save_with("swap-refused", "UPDATE Races SET State = 1 WHERE RaceID = 3;");
    let mut career = Career::open(&path).unwrap();
    let before = races(&career);
    let refused = |r: Result<Vec<Change>>| r.unwrap_err().to_string();
    assert!(refused(career.swap_track(1, 6, &[])).contains("round 1 has been run"));
    assert!(refused(career.swap_track(3, 6, &[])).contains("round 3's weekend has started"));
    assert!(refused(career.swap_track(2, 2, &[])).contains("can't move: round 1 has been run"));
    assert!(refused(career.swap_track(2, 10, &[])).contains("can't move: round 3's weekend"));
    assert!(refused(career.swap_track(4, 6, &[])).contains("only the 2025 calendar"));
    assert!(refused(career.swap_track(2, 1, &[])).contains("already at Albert Park"));
    assert!(refused(career.swap_track(2, 8, &[])).contains("no race weekend for Paul Ricard"));
    assert_eq!(races(&career), before);
    assert!(!career.dirty());
}

#[test]
fn a_custom_track_goes_into_the_career_in_its_own_slot() {
    let path = save_with("swap-custom", TRACK_ROWS);
    let mut career = Career::open(&path).unwrap();
    let customs = [monaco_reverse()];

    let offer = career.swap_offer(&[]).unwrap();
    assert_eq!(offer.season, 2025);
    let rounds: Vec<(i64, i64, &str, bool)> = offer
        .rounds
        .iter()
        .map(|r| (r.race, r.round, r.name.as_str(), r.fixed.is_none()))
        .collect();
    assert_eq!(
        rounds,
        [
            (1, 1, "Bahrain", false),
            (2, 2, "Albert Park", true),
            (3, 3, "Silverstone", true)
        ]
    );
    assert_eq!(offer.round(3).unwrap().country, Some(1));
    let tracks: Vec<i64> = offer.choices.iter().map(|c| c.track).collect();
    assert_eq!(tracks, [1, 2, 11, 6, 10]);
    assert_eq!(offer.choice(10).unwrap().race, Some(3));
    assert_eq!(offer.choice(6).unwrap().race, None);
    assert!(offer.prompts.is_empty());
    assert!(offer.unbacked.is_empty());

    let offer = career.swap_offer(&customs).unwrap();
    let custom = offer.choice(29).unwrap();
    assert_eq!(
        (custom.name.as_str(), custom.custom, custom.country, custom.photo),
        ("Monaco Reverse", Some(0), Some(2), 6)
    );
    assert_eq!(offer.choices[0].track, 29);
    assert_eq!(offer.prompts.len(), 1);
    assert_eq!(offer.prompts[0].race, Some(3), "nearest Monaco's week");

    let made = career.swap_track(3, 29, &customs).unwrap();
    assert!(
        made[0].label.contains("Silverstone to Monaco Reverse"),
        "{}",
        made[0].label
    );
    assert_eq!(races(&career)[2], (3, 29, 45753, 1, 2, 23.0, 0.0));
    let slot: (i64, i64, f64, i64) = career
        .db
        .conn
        .query_row(
            "SELECT t.CountryID, t.Laps, t.TrackLength, rt.Disabled FROM Races_Tracks t \
             JOIN Races_Templates rt ON rt.TrackID = t.TrackID WHERE t.TrackID = 29",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(slot, (2, 78, 3.337, 1));
    let past: i64 = career
        .db
        .conn
        .query_row(
            "SELECT count(*) FROM Races WHERE TrackID = 29 AND SeasonID = 2021",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(past, 0);

    let offer = career.swap_offer(&customs).unwrap();
    let round = offer.round(3).unwrap();
    assert_eq!(
        (round.name.as_str(), round.custom, round.photo),
        ("Monaco Reverse", Some(0), 6)
    );
    assert!(offer.prompts.is_empty());
    assert!(offer.unbacked.is_empty());

    let off = career.swap_offer(&[]).unwrap();
    assert_eq!(off.round(3).unwrap().name, "Swofty29");
    assert_eq!(off.unbacked, [3]);
    assert!(off.choice(29).is_none());

    career.swap_track(3, 10, &[]).unwrap();
    assert_eq!(races(&career)[2].1, 10);
    assert!(career.swap_offer(&[]).unwrap().unbacked.is_empty());
}

#[test]
fn the_editor_names_a_custom_tracks_slot_after_its_track_and_the_save_keeps_the_slots_name() {
    let path = save_with("swap-names", TRACK_ROWS);
    let mut career = Career::open(&path).unwrap();
    let customs = [monaco_reverse()];
    career.swap_track(3, 29, &customs).unwrap();
    assert_eq!(career.view("calendar").unwrap().rows[2].label, "Swofty29");

    career.name_tracks(&customs).unwrap();
    assert_eq!(career.view("calendar").unwrap().rows[2].label, "Monaco Reverse");
    assert_eq!(
        career.view("weather").unwrap().rows[2].label,
        "Round 3 Monaco Reverse"
    );
    career.undo().unwrap();
    assert_eq!(career.view("calendar").unwrap().rows[2].label, "Silverstone");
    let made = career.swap_track(3, 29, &customs).unwrap();
    assert!(made[0].label.contains("to Monaco Reverse"), "{}", made[0].label);
    let back = career.swap_track(3, 10, &customs).unwrap();
    assert!(
        back[0].label.contains("from Monaco Reverse to Silverstone"),
        "{}",
        back[0].label
    );
    career.discard().unwrap();
    career.swap_track(3, 29, &customs).unwrap();
    assert_eq!(career.view("calendar").unwrap().rows[2].label, "Monaco Reverse");

    let out = temp("swap-names-export").join("career.db");
    career.export(&out).unwrap();
    let raw = rusqlite::Connection::open(&out).unwrap();
    let name: String = raw
        .query_row("SELECT Name FROM Races_Tracks WHERE TrackID = 29", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_ne!(name, "Monaco Reverse");
    let named: i64 = raw
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'track_names'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(named, 0);
}

#[test]
fn a_round_on_a_track_that_is_off_goes_back_to_the_stock_track_raced_nearest_its_week() {
    let path = save_with("swap-back", TRACK_ROWS);
    let saves = path.parent().unwrap().to_path_buf();
    let root = saves.join("data");
    let mut career = Career::open(&path).unwrap();
    career.swap_track(3, 29, &[monaco_reverse()]).unwrap();
    assert_eq!(
        swap::back(&career.db, 3).unwrap(),
        Some((10, "Silverstone".to_owned()))
    );
    assert_eq!(swap::back(&career.db, 1).unwrap(), None, "run");
    assert_eq!(swap::back(&career.db, 2).unwrap(), None, "at a stock track");
    career.save(&root).unwrap();

    let found = careers::at_risk_with(&root, &saves, &Schemas::built_in());
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].slot.as_str(), found[0].round, found[0].races.as_slice()),
        ("new_29", Some(3), [3].as_slice())
    );
    assert_eq!(found[0].back.as_deref(), Some("Silverstone"));
    careers::put_back(&root, &path, &found[0].races).unwrap();
    let after = Career::open(&path).unwrap();
    assert_eq!(races(&after)[2].1, 10);
    assert!(careers::at_risk_with(&root, &saves, &Schemas::built_in()).is_empty());
    let mut after = after;
    assert!(after.put_back(&[3]).is_err(), "Silverstone stays");
}

#[test]
fn a_custom_track_fits_the_round_at_its_base_track() {
    let path = save_with("swap-fits", TRACK_ROWS);
    let career = Career::open(&path).unwrap();
    let mut custom = monaco_reverse();
    custom.base = 10;
    let offer = career.swap_offer(&[custom.clone()]).unwrap();
    assert_eq!(offer.prompts[0].race, Some(3));
    custom.base = 1;
    let offer = career.swap_offer(&[custom]).unwrap();
    assert_eq!(offer.prompts[0].race, Some(2));
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn the_custom_tracks_come_from_the_track_addons_on() {
    let root = temp("swap-customs");
    let game = root.join("games/f1_manager_24");
    let addon = game.join("addons/x.bahrain-reverse");
    write(
        &addon.join("swofty.json"),
        r#"{ "id": "x.bahrain-reverse", "name": "Bahrain Reverse", "version": "0.1.4", "author": "Someone",
             "kind": ["track"], "compat": { "game": "f1_manager_24", "std": "^1" } }"#,
    );
    write(
        &addon.join("registry/track.json"),
        r#"{ "records": [{ "registry": "track", "key": "bahrain-reverse", "data": {
             "slot": "new", "id": 43, "base": "bahrain", "layout": "reverse", "name": "Bahrain Reverse",
             "country": "Bahrain", "art": { "flag": "art/flag.svg", "thumbnail": "../outside.png" } } }] }"#,
    );
    write(&addon.join("art/flag.svg"), "<svg id='flag'/>");
    write(&root.join("games/outside.png"), "not here");
    let off = game.join("addons/x.off");
    write(
        &off.join("swofty.json"),
        r#"{ "id": "x.off", "name": "Off", "version": "1.0.0", "kind": ["track"],
             "compat": { "game": "f1_manager_24", "std": "^1" } }"#,
    );
    write(
        &off.join("registry/track.json"),
        r#"{ "records": [{ "registry": "track", "key": "off", "data": { "slot": "new", "id": 36, "base": "monaco",
             "name": "Off" } }] }"#,
    );
    let new = game.join("addons/x.new");
    write(
        &new.join("swofty.json"),
        r#"{ "id": "x.new", "name": "New", "version": "1.0.0", "kind": ["track"],
             "compat": { "game": "f1_manager_24", "std": "^1" } }"#,
    );
    write(
        &new.join("registry/track.json"),
        r#"{ "records": [{ "registry": "track", "key": "new", "data": { "slot": "new", "id": 29, "base": "bahrain",
             "name": "New" } }] }"#,
    );
    write(
        &game.join("enabled.json"),
        r#"{ "enabled": ["x.bahrain-reverse", "x.new"] }"#,
    );
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24/std/schemas");
    let mut schemas = Schemas::built_in();
    assert!(customs_of(&Folder::new(&root), &schemas).is_empty());
    schemas.insert("track", crate::read_json(&repo.join("track.json")).unwrap());

    let found = customs_of(&Folder::new(&root), &schemas);
    assert_eq!(
        found.len(),
        match crate::games::f1_manager_24::tracks::NEW_SLOTS {
            true => 2,
            false => 1,
        },
        "a track at an id of its own waits for track slots"
    );
    let c = &found[0];
    assert_eq!(
        (c.addon.as_str(), c.addon_name.as_str(), c.version.as_str()),
        ("x.bahrain-reverse", "Bahrain Reverse", "0.1.4")
    );
    assert_eq!(
        (c.slot, c.base, c.track.name.as_str()),
        (43, 2, "Bahrain Reverse")
    );
    let flag = c.flag.as_ref().unwrap();
    assert_eq!(
        (flag.bytes.as_slice(), flag.ext.as_str()),
        (b"<svg id='flag'/>".as_slice(), "svg")
    );
    assert!(c.photo.is_none(), "a picture outside the addon isn't read");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_round_and_a_choice_name_their_country_for_a_search() {
    let path = save_with("swap-place", TRACK_ROWS);
    let career = Career::open(&path).unwrap();
    let offer = career.swap_offer(&[]).unwrap();
    let silverstone = offer.choice(10).unwrap();
    assert_eq!(silverstone.place, "United Kingdom");
    assert_eq!(
        offer.rounds.iter().find(|r| r.track == 10).unwrap().place,
        "United Kingdom"
    );
}

fn cat_like(name: &str) -> Career {
    let path = save_with(name, "UPDATE Races SET State = 0 WHERE RaceID = 1");
    Career::open(&path).unwrap()
}

#[test]
fn a_round_goes_on_a_calendar_whose_races_already_have_rows() {
    let mut career = cat_like("round-rows");
    let rows = |career: &Career| -> i64 {
        career
            .db
            .conn
            .query_row("SELECT count(*) FROM Races_Results", [], |r| r.get(0))
            .unwrap()
    };
    let before = rows(&career);
    assert!(before > 0);
    assert!(
        career
            .calendar_locked()
            .unwrap()
            .unwrap()
            .contains("Races_Results already has rows")
    );
    assert_eq!(career.rounds_full().unwrap(), None);
    assert!(career.free_days().unwrap().contains(&45773));

    let (race, made) = career.add_round(6, 45773, &[]).unwrap();
    assert_eq!(made[0].label, "Calendar: round added on 2025-04-26");
    assert_eq!(race, 5);
    assert_eq!(rows(&career), before);
    assert_eq!(
        career
            .db
            .conn
            .query_row(
                "SELECT count(*) FROM Races_Results WHERE RaceID = ?1",
                [race],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(races(&career).len(), 4);
    assert!(career.calendar_locked().unwrap().is_some());

    career.undo().unwrap();
    assert_eq!(races(&career).len(), 3);
}

#[test]
fn a_full_calendar_says_how_to_change_a_round_instead() {
    let mut career = cat_like("round-full");
    career
        .db
        .conn
        .execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 40) \
             INSERT INTO Races SELECT 100 + i, 2025, 45900 + 7 * i, 2, 0, 0, 20, 1, 0, 20, 1, 0, 20, 1, 0 FROM n",
        )
        .unwrap();
    let why = career.rounds_full().unwrap().unwrap();
    assert!(why.contains("the most it takes"), "{why}");
    assert!(why.contains("put the track in a round's place"), "{why}");
    let err = career.add_round(6, 45773, &[]).unwrap_err().to_string();
    assert_eq!(err, why);
}
