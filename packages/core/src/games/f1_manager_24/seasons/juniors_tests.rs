use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use rusqlite::types::Value;

use super::juniors::{NAME, broken, may_hold, mend, readable};
use super::start::{repair_feeder_all, repair_juniors, repair_slots};
use crate::games::f1_manager_24::build::careers::stamp;
use crate::games::f1_manager_24::career::db::Db;
use crate::games::f1_manager_24::game_sqlite::{self, tests::asked};
use crate::games::f1_manager_24::saves::{self, tests::career_file};
use crate::games::f1_manager_24::volta::{self, Change, Named};

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-juniors-{tag}-{}", std::process::id()));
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

const TABLES: &str = "CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER);
    INSERT INTO Player_State VALUES (39814, 2009);
    CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY, Formula INTEGER);
    INSERT INTO Teams VALUES (1, 1), (11, 2), (22, 3);
    CREATE TABLE Staff_DriverData (StaffID INTEGER PRIMARY KEY);
    INSERT INTO Staff_DriverData VALUES (5), (10), (11), (12), (20), (21);
    CREATE TABLE Staff_Contracts (StaffID INTEGER, ContractType INTEGER, TeamID INTEGER);
    INSERT INTO Staff_Contracts VALUES (5, 0, 1), (10, 0, 11), (11, 0, 11), (20, 0, 22), (21, 3, 22), (90, 0, 11);
    CREATE TABLE Races_FeatureRaceResults (SeasonID INTEGER, RaceFormula INTEGER);
    CREATE TABLE Races_DriverStandings (SeasonID INTEGER, DriverID INTEGER, Points INTEGER, Position INTEGER,
      LastPointsChange INTEGER, LastPositionChange INTEGER, RaceFormula INTEGER, PRIMARY KEY (SeasonID, DriverID, RaceFormula));
    INSERT INTO Races_DriverStandings VALUES (2009, 5, 0, 1, 0, 0, 1), (2009, 10, 0, 1, 0, 0, 2), (2009, 12, 0, 2, 0, 0, 2),
      (2009, 21, 7, 1, 0, 0, 3), (2009, 20, 0, 2, 0, 0, 2), (2008, 12, 0, 1, 0, 0, 2);";
const OTHER: &str =
    "CREATE TRIGGER SW_Juniors_Return_OnDay AFTER UPDATE OF Day ON Player_State BEGIN SELECT 1; END";

fn career(dir: &Dir, file: &str, trigger: &str) -> PathBuf {
    let path = dir.0.join(file);
    let c = Connection::open(&path).unwrap();
    c.execute_batch(TABLES).unwrap();
    stamp(&c, &[("career", "swofty.f1m-seasons-2009/2009".into())]).unwrap();
    c.execute_batch(&format!("PRAGMA user_version = 336; {OTHER}; {trigger}"))
        .unwrap();
    path
}

fn content(bytes: &[u8]) -> BTreeSet<String> {
    let db = Db::open(bytes).unwrap();
    let mut out = BTreeSet::new();
    let version: i64 = db
        .conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    out.insert(format!("version {version}"));
    for (kind, name, sql) in game_sqlite::schema(&db.conn).unwrap() {
        if name != NAME {
            out.insert(format!("{kind} {name} {sql}"));
        }
        if kind != "table" {
            continue;
        }
        let mut rows = db
            .conn
            .prepare(&format!("SELECT rowid, * FROM \"{name}\""))
            .unwrap();
        let columns = rows.column_count();
        let mut rows = rows.query([]).unwrap();
        while let Some(row) = rows.next().unwrap() {
            let cells: Vec<Value> = (0..columns).map(|i| row.get(i).unwrap()).collect();
            out.insert(format!("{name} {cells:?}"));
        }
    }
    out
}

fn held(bytes: &[u8]) -> String {
    let db = Db::open(bytes).unwrap();
    db.conn
        .query_row("SELECT sql FROM sqlite_master WHERE name = ?1", [NAME], |r| {
            r.get(0)
        })
        .unwrap()
}

fn game_opens(dir: &Dir, bytes: &[u8]) -> Option<Result<String, String>> {
    let path = dir.0.join("asked.db");
    std::fs::write(&path, bytes).unwrap();
    asked(&path, "SELECT CurrentSeason FROM Player_State")
}

fn standings_after_a_day(path: &Path) -> Vec<(i64, i64, i64, i64)> {
    let c = Connection::open(path).unwrap();
    c.execute_batch("UPDATE Player_State SET Day = Day + 1").unwrap();
    c.prepare("SELECT SeasonID, DriverID, Position, RaceFormula FROM Races_DriverStandings ORDER BY 1, 4, 2")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn a_save_with_the_broken_trigger_opens_again_and_nothing_else_in_it_changes() {
    let d = Dir::new("mended");
    let db = std::fs::read(career(&d, "broken.db", &broken())).unwrap();
    let plain = std::fs::read(career(&d, "plain.db", "")).unwrap();
    assert!(may_hold(&db) && !may_hold(&plain));
    if let Some(said) = game_opens(&d, &db) {
        assert!(said.unwrap_err().contains("malformed database schema"));
    }
    let before = career_file([&db, &db, &plain]);
    let (autosave, slot, other) = (
        d.0.join("autosave.sav"),
        d.0.join("save0.sav"),
        d.0.join("save1.sav"),
    );
    std::fs::write(&autosave, &before).unwrap();
    std::fs::write(&slot, &before).unwrap();
    let healthy = career_file([&plain, &plain, &plain]);
    std::fs::write(&other, &healthy).unwrap();

    let (notice, _) = repair_feeder_all(&d.0, &d.0, &|| false);
    let notice = notice.unwrap();
    assert!(notice.contains("autosave") && notice.contains("save0") && !notice.contains("save1"));
    assert!(!notice.contains("Could not finish"), "{notice}");
    for path in [&autosave, &slot] {
        let save = saves::read(path).unwrap();
        for (now, was) in [(&save.db, &db), (&save.older[0], &db), (&save.older[1], &plain)] {
            assert_eq!(content(now), content(was));
            if let Some(said) = game_opens(&d, now) {
                assert_eq!(said.unwrap(), "2009");
            }
        }
        assert_eq!(held(&save.db), readable(broken()));
        assert_eq!(held(&save.older[0]), readable(broken()));
        assert_eq!(save.older[1], plain);
        let kept = format!("{}.swofty-pre-trigger", path.display());
        assert_eq!(std::fs::read(kept).unwrap(), before);
    }
    assert_eq!(saves::backups(&d.0).len(), 2);
    assert_eq!(std::fs::read(&other).unwrap(), healthy);

    let after = std::fs::read(&slot).unwrap();
    assert_eq!(repair_feeder_all(&d.0, &d.0, &|| false).0, None);
    assert_eq!(std::fs::read(&slot).unwrap(), after);
}

/// Puts a broken autosave, which the game opens on its way to the main menu, and a broken slot in each of `folders`.
#[cfg(target_os = "linux")]
fn broken_saves(d: &Dir, folders: &[PathBuf]) {
    std::fs::remove_file(d.0.join("broken.db")).ok();
    let db = std::fs::read(career(d, "broken.db", &broken())).unwrap();
    let before = career_file([&db, &db, &db]);
    for folder in folders {
        std::fs::create_dir_all(folder).unwrap();
        for name in ["autosave.sav", "save3.sav"] {
            std::fs::write(folder.join(name), &before).unwrap();
        }
    }
}

#[cfg(target_os = "linux")]
fn all_repaired(folders: &[PathBuf]) {
    for path in folders
        .iter()
        .flat_map(|f| ["autosave.sav", "save3.sav"].map(|n| f.join(n)))
    {
        let save = saves::read(&path).unwrap();
        assert_eq!(held(&save.db), readable(broken()), "{}", path.display());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn the_save_folders_of_a_steam_and_of_a_heroic_copy_are_repaired_without_the_pack() {
    use crate::games::f1_manager_24::{SAVED_DIR, fix_careers, save_folders};
    let d = Dir::new("folders");
    let steam = d.0.join("lib/steamapps/common/F1 Manager 2024");
    let epic = d.0.join("Games/F1Manager2024");
    let prefix = d.0.join("prefix");
    let heroic = d.0.join("heroic");
    for (path, text) in [
        (
            heroic.join("legendaryConfig/legendary/installed.json"),
            serde_json::json!({ "f1m": { "app_name": "f1m", "install_path": epic, "executable": "F1Manager24.exe" } }),
        ),
        (
            heroic.join("GamesConfig/f1m.json"),
            serde_json::json!({ "f1m": { "winePrefix": prefix } }),
        ),
    ] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text.to_string()).unwrap();
    }
    std::fs::create_dir_all(&epic).unwrap();
    std::fs::write(epic.join("F1Manager24.exe"), b"MZ").unwrap();
    std::fs::create_dir_all(&steam).unwrap();
    let legendary = [heroic.join("legendaryConfig/legendary/installed.json")];
    let saves_in = |local: PathBuf| local.join("AppData/Local").join(SAVED_DIR).join("SaveGames");
    let of_steam = [saves_in(
        d.0.join("lib/steamapps/compatdata/2591280/pfx/drive_c/users/steamuser"),
    )];
    let of_epic = ["first", "second"].map(|user| saves_in(prefix.join("drive_c/users").join(user)));
    for (copy, folders) in [(&steam, of_steam.as_slice()), (&epic, of_epic.as_slice())] {
        broken_saves(&d, folders);
        let found = save_folders(copy, &legendary);
        assert_eq!(
            found,
            folders
                .iter()
                .map(|f| f.canonicalize().unwrap())
                .collect::<Vec<_>>()
        );
        let fix = fix_careers(&d.0.join("data"), &found, &|| false);
        assert!(fix.repaired.unwrap().contains("autosave"));
        all_repaired(folders);
        assert_eq!(fix_careers(&d.0.join("data"), &found, &|| false).repaired, None);
    }
}

#[test]
fn a_copy_that_never_saved_has_nothing_to_repair_and_says_so() {
    let d = Dir::new("nosaves");
    let fix = crate::games::f1_manager_24::fix_careers(&d.0, &[d.0.join("SaveGames")], &|| false);
    assert_eq!(fix.repaired, None);
    assert!(fix.log[0].contains("no save folder was found"), "{:?}", fix.log);
}

#[test]
fn a_rooms_career_is_repaired_in_its_slot_and_a_running_game_keeps_its_saves() {
    let d = Dir::new("room");
    let db = std::fs::read(career(&d, "broken.db", &broken())).unwrap();
    let before = career_file([&db, &db, &db]);
    let (autosave, slot) = (d.0.join("autosave.sav"), d.0.join("save4.sav"));
    std::fs::write(&autosave, &before).unwrap();
    std::fs::write(&slot, &before).unwrap();
    repair_feeder_all(&d.0, &d.0, &|| true);
    assert_eq!(std::fs::read(&slot).unwrap(), before);
    assert!(repair_slots(&d.0, &d.0, &|| false).0.unwrap().contains("save4"));
    assert_eq!(held(&saves::read(&slot).unwrap().db), readable(broken()));
    assert_eq!(std::fs::read(&autosave).unwrap(), before);
}

#[test]
fn only_the_packs_own_text_is_replaced() {
    let d = Dir::new("exact");
    let changed = broken().replace("Points=0", "Points<1");
    let path = career(&d, "changed.db", &changed);
    let c = Connection::open(&path).unwrap();
    assert!(!mend(&c).unwrap());
    assert_eq!(readable(changed.clone()), changed);
    assert_eq!(held(&std::fs::read(&path).unwrap()), changed);
}

#[test]
fn the_replacement_does_what_the_broken_trigger_meant() {
    let d = Dir::new("same");
    let meant = standings_after_a_day(&career(&d, "broken.db", &broken()));
    let does = standings_after_a_day(&career(&d, "mended.db", &readable(broken())));
    assert_eq!(does, meant);
    assert_eq!(
        does,
        [
            (2008, 12, 1, 2),
            (2009, 5, 1, 1),
            (2009, 10, 1, 2),
            (2009, 11, 2, 2),
            (2009, 20, 1, 3),
            (2009, 21, 2, 3)
        ]
    );
}

fn change(id: &str, sql: String) -> Named {
    Named {
        id: id.into(),
        file: "registry/db.json".into(),
        change: Change::Sql(vec![sql]),
    }
}

#[test]
fn a_pack_with_the_broken_trigger_goes_in_with_the_one_the_game_can_read() {
    let d = Dir::new("corrected");
    let stock = std::fs::read(career(&d, "stock.db", "")).unwrap();
    let sql = format!("INSERT INTO Teams VALUES (77, 1); {}", broken());
    let built = volta::apply(&stock, &[change("a.pack/juniors", sql)], &d.0.join("work")).unwrap();
    assert_eq!(built.applied, ["a.pack/juniors"]);
    assert!(built.failed.is_empty() && built.unreadable.is_empty());
    assert!(built.notes[0].contains(NAME), "{:?}", built.notes);
    assert_eq!(held(&built.db), readable(broken()));
    assert!(content(&built.db).iter().any(|row| row.contains("Integer(77)")));
    if let Some(said) = game_opens(&d, &built.db) {
        assert_eq!(said.unwrap(), "2009");
    }
}

#[test]
fn only_the_part_the_game_cannot_read_counts_as_unreadable() {
    let d = Dir::new("refused");
    let stock = std::fs::read(career(&d, "stock.db", "")).unwrap();
    let unreadable = "CREATE TABLE Extra (n); CREATE TRIGGER X AFTER UPDATE OF Day ON Player_State \
                      BEGIN DELETE FROM Extra AS e WHERE e.n = 1; END";
    let built = volta::apply(
        &stock,
        &[
            change("a.pack/bad", unreadable.into()),
            change("a.pack/wrong", "INSERT INTO Extra VALUES (1)".into()),
            change("b.pack/good", "INSERT INTO Teams VALUES (77, 1)".into()),
            change("c.pack/wrong", "INSERT INTO Nowhere VALUES (1)".into()),
        ],
        &d.0.join("work"),
    )
    .unwrap();
    let ids = |list: &[volta::Failed]| list.iter().map(|f| f.id.clone()).collect::<Vec<_>>();
    assert_eq!(built.applied, ["b.pack/good"]);
    assert_eq!(ids(&built.unreadable), ["a.pack/bad"]);
    assert_eq!(ids(&built.failed), ["a.pack/wrong", "c.pack/wrong"]);
    let why = &built.unreadable[0].error;
    assert!(
        why.contains("trigger X") && why.contains("DELETE FROM Extra AS"),
        "{why}"
    );
    if let Some(said) = game_opens(&d, &built.db) {
        assert_eq!(said.unwrap(), "2009");
    }
}

#[test]
fn a_second_repair_keeps_the_first_backup_and_a_failed_one_leaves_none() {
    let d = Dir::new("again");
    let db = std::fs::read(career(&d, "broken.db", &broken())).unwrap();
    let plain = std::fs::read(career(&d, "plain.db", "")).unwrap();
    let path = d.0.join("save0.sav");
    let first = career_file([&db, &db, &db]);
    std::fs::write(&path, &first).unwrap();
    for _ in 0..2 {
        let calls = std::cell::Cell::new(0);
        let locked = || {
            calls.set(calls.get() + 1);
            calls.get() == 2
        };
        repair_juniors(&d.0, &path, &locked).unwrap_err();
        assert!(saves::backups(&d.0).is_empty());
        assert!(!d.0.join("save0.sav.swofty-pre-trigger").exists());
        assert_eq!(std::fs::read(&path).unwrap(), first);
    }
    assert!(repair_juniors(&d.0, &path, &|| false).unwrap());
    let second = career_file([&db, &plain, &plain]);
    std::fs::write(&path, &second).unwrap();
    assert!(repair_juniors(&d.0, &path, &|| false).unwrap());
    let kept = |name: &str| std::fs::read(d.0.join(name)).unwrap();
    assert_eq!(kept("save0.sav.swofty-pre-trigger"), first);
    assert_eq!(kept("save0.sav.swofty-pre-trigger-2"), second);
}
