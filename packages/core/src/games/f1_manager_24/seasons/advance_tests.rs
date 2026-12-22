use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::{Value, json};

use super::advance::{Due, Look, MARKER_STEP, ROW, apply, look, snapshot};
use crate::games::f1_manager_24::build::addons::OnAddon;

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

fn pack(dir: &Path, year: i64) -> PathBuf {
    let path = dir.join(format!("pack-{year}.db"));
    std::fs::remove_file(&path).ok();
    let c = Connection::open(&path).unwrap();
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
