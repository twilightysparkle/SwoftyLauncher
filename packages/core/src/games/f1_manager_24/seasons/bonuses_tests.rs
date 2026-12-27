use std::path::PathBuf;

use rusqlite::Connection;

use crate::games::f1_manager_24::saves;

const HEALTHY: &str =
    "CREATE TABLE Effects_ActiveEffects (ActiveEffectID INTEGER PRIMARY KEY, Source INTEGER NOT NULL);
     CREATE TABLE Sponsorship_ActivePackages_SecondaryBonuses (ActiveEffectID INTEGER NOT NULL UNIQUE);
     INSERT INTO Effects_ActiveEffects VALUES (1, 1), (2, 1), (3, 0), (4, 2), (5, 3), (6, 4);
     INSERT INTO Sponsorship_ActivePackages_SecondaryBonuses VALUES (1), (2);";
const LEFT_OVER: &str = "INSERT INTO Effects_ActiveEffects VALUES (7, 1), (8, 1)";

fn effects(c: &Connection) -> Vec<i64> {
    c.prepare("SELECT ActiveEffectID FROM Effects_ActiveEffects ORDER BY 1")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn only_sponsor_bonuses_without_a_deal_are_removed() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(HEALTHY).unwrap();
    c.execute_batch(LEFT_OVER).unwrap();
    let (mut skipped, mut done, mut facts) = (Vec::new(), Vec::new(), Vec::new());
    super::shift::repair_save_facts(&c, &mut skipped, &mut done, &mut facts).unwrap();
    assert_eq!(done, vec![super::bonuses::NAME], "{skipped:?}");
    assert!(facts.iter().any(|f| f.contains("removed 2 sponsor")), "{facts:?}");
    assert_eq!(effects(&c), [1, 2, 3, 4, 5, 6]);
    assert_eq!(super::bonuses::repair(&c, &mut facts).unwrap(), 0);
}

#[test]
fn a_healthy_save_stays_byte_for_byte_and_a_repaired_one_is_kept_first() {
    let dir: PathBuf = std::env::temp_dir().join(format!("swofty-f1m-bonuses-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, sql: &str| {
        let plain = dir.join(format!("{name}.db"));
        let c = Connection::open(&plain).unwrap();
        c.execute_batch(sql).unwrap();
        drop(c);
        let db = std::fs::read(&plain).unwrap();
        let path = dir.join(format!("{name}.sav"));
        std::fs::write(&path, saves::tests::career_file([&db, &db, &db])).unwrap();
        path
    };

    let healthy = save("healthy", HEALTHY);
    let before = std::fs::read(&healthy).unwrap();
    assert!(!super::start::repair_feeder(&dir, &healthy).unwrap());
    assert_eq!(std::fs::read(&healthy).unwrap(), before);

    let piled = save("piled", &format!("{HEALTHY};{LEFT_OVER}"));
    let before = std::fs::read(&piled).unwrap();
    assert!(super::start::repair_feeder(&dir, &piled).unwrap());
    assert_eq!(
        std::fs::read(dir.join("piled.sav.swofty-pre-feeder")).unwrap(),
        before
    );
    assert!(!super::start::repair_feeder(&dir, &piled).unwrap());
    std::fs::remove_dir_all(&dir).ok();
}

const GAME_SHAPE: &str = "PRAGMA foreign_keys = ON;
     CREATE TABLE Effects_ActiveEffects (ActiveEffectID INTEGER PRIMARY KEY AUTOINCREMENT, Source INTEGER NOT NULL);
     CREATE TABLE Sponsorship_ActivePackages (TeamID INTEGER NOT NULL, SponsorID TEXT NOT NULL,
         PRIMARY KEY (TeamID, SponsorID));
     CREATE TABLE Sponsorship_ActivePackages_SecondaryBonuses (TeamID INTEGER NOT NULL, SponsorID TEXT NOT NULL,
         ActiveEffectID INTEGER NOT NULL UNIQUE REFERENCES Effects_ActiveEffects (ActiveEffectID) ON DELETE CASCADE,
         FOREIGN KEY (TeamID, SponsorID) REFERENCES Sponsorship_ActivePackages (TeamID, SponsorID) ON DELETE CASCADE);
     CREATE TABLE Swofty_Career (Key TEXT PRIMARY KEY NOT NULL, Value TEXT);
     INSERT INTO Effects_ActiveEffects VALUES (1, 1), (2, 1), (3, 1), (4, 2);
     INSERT INTO Sponsorship_ActivePackages VALUES (1, 'a'), (2, 'b');
     INSERT INTO Sponsorship_ActivePackages_SecondaryBonuses VALUES (1, 'a', 1), (1, 'a', 2), (2, 'b', 3);";
const SEASON: &str = "INSERT INTO Swofty_Career VALUES ('career', 'swofty.f1m-seasons-2017/2017')";

fn triggers(c: &Connection) -> i64 {
    c.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'trigger'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn a_season_career_ends_a_bonus_with_its_deal() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(GAME_SHAPE).unwrap();
    c.execute_batch(SEASON).unwrap();
    let mut facts = Vec::new();
    assert_eq!(super::bonuses::repair(&c, &mut facts).unwrap(), 1);
    assert!(facts[0].contains("removed 0 sponsor"), "{facts:?}");
    assert!(facts[0].contains("trigger"), "{facts:?}");
    assert_eq!(effects(&c), [1, 2, 3, 4]);

    c.execute_batch("DELETE FROM Sponsorship_ActivePackages WHERE TeamID = 1")
        .unwrap();
    assert_eq!(effects(&c), [3, 4]);
    c.execute_batch("DELETE FROM Effects_ActiveEffects WHERE ActiveEffectID = 3")
        .unwrap();
    assert_eq!(effects(&c), [4]);
    assert_eq!(super::bonuses::repair(&c, &mut facts).unwrap(), 0);
    assert_eq!(facts.len(), 1);
}

#[test]
fn a_career_of_no_season_pack_gets_no_trigger() {
    let progressive = "INSERT INTO Swofty_Career VALUES ('career', 'swofty.f1m-progressive/2010')";
    for marker in ["SELECT 1", progressive] {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(GAME_SHAPE).unwrap();
        c.execute_batch(marker).unwrap();
        assert!(!super::bonuses::install(&c).unwrap());
        assert_eq!(triggers(&c), 0);
    }
}

#[test]
fn repairing_a_season_save_twice_leaves_the_same_bytes() {
    let dir: PathBuf = std::env::temp_dir().join(format!("swofty-f1m-bonus-trigger-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let plain = dir.join("season.db");
    let c = Connection::open(&plain).unwrap();
    c.execute_batch(&format!(
        "{GAME_SHAPE}{SEASON};INSERT INTO Effects_ActiveEffects VALUES (7, 1)"
    ))
    .unwrap();
    drop(c);
    let db = std::fs::read(&plain).unwrap();
    let path = dir.join("season.sav");
    std::fs::write(&path, saves::tests::career_file([&db, &db, &db])).unwrap();
    assert!(super::start::repair_feeder(&dir, &path).unwrap());
    let once = std::fs::read(&path).unwrap();
    assert!(!super::start::repair_feeder(&dir, &path).unwrap());
    assert_eq!(std::fs::read(&path).unwrap(), once);
    std::fs::remove_dir_all(&dir).ok();
}
