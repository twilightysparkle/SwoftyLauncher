use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use md5::{Digest, Md5};

use super::gvas::build::{file, prop, prop_at};
use super::gvas::{Text, Value};
use super::*;

/// Real career saves to read back byte for byte: a folder of `.sav` files.
const REAL: &str = "SWOFTY_F1M_SAVES";

fn meta(db: &[u8], day: i64, first: &str) -> Value {
    meta_of(db, day, first, "14AB3A7D80C56D21706021A9BEE6A2C5")
}

fn meta_of(db: &[u8], day: i64, first: &str, career_id: &str) -> Value {
    Value::Struct(vec![
        prop("Checksum", Value::Str(Text::new(hex(&Md5::digest(db).into())))),
        prop("Day", Value::Int64(day)),
        prop("Team", Value::Str(Text::new("[TeamName_F1_McLaren]"))),
        prop("TeamID", Value::Int8(2)),
        prop("TrackID", Value::Int8(1)),
        prop("CurrentRace", Value::Int8(3)),
        prop("RacesInSeason", Value::Int8(24)),
        prop("FirstName", Value::Str(Text::new(first))),
        prop("LastName", Value::Str(Text::new("Driver"))),
        prop("CareerID", Value::Str(Text::new(career_id))),
    ])
}

/// [`career_file`] of the career `career_id`.
pub(crate) fn career_file_of(dbs: [&[u8]; 3], career_id: &str) -> Vec<u8> {
    described(
        dbs,
        meta_of(dbs[0], 45737, "Test", career_id),
        meta_of(dbs[1], 45705, "Test", career_id),
    )
}

/// A career save holding `dbs` (the career's database, then the two older copies), packed the way the game packs
/// them.
pub(crate) fn career_file(dbs: [&[u8]; 3]) -> Vec<u8> {
    described(dbs, meta(dbs[0], 45737, "Test"), meta(dbs[1], 45705, "Test"))
}

/// A career save like [`career_file`]'s whose description and first older description are `main` and `older`.
pub(crate) fn described(dbs: [&[u8]; 3], main: Value, older: Value) -> Vec<u8> {
    let mut out = file(
        CAREER_CLASS,
        &[
            prop("MetaData", main),
            prop_at("m_metadataBackup", 0, "StructProperty", older),
            prop_at(
                "m_metadataBackup",
                1,
                "StructProperty",
                meta(dbs[2], 45590, "Test"),
            ),
        ],
    );
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
    dbs.iter().for_each(|d| z.write_all(d).unwrap());
    let stream = z.finish().unwrap();
    out.extend_from_slice(&[0; 4]);
    for n in [stream.len(), dbs[0].len(), dbs[1].len(), dbs[2].len()] {
        out.extend_from_slice(&(n as u32).to_le_bytes());
    }
    out.extend_from_slice(&stream);
    out
}

pub(crate) fn temp(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("swofty-f1m-{name}-{}-{n}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn checksum(save: &Save, name: &str, index: i32) -> String {
    let p = save.gvas.get(name, index).unwrap();
    p.field("Checksum").and_then(Value::str).unwrap().to_owned()
}

#[test]
fn reads_a_career_save_and_writes_it_back_byte_for_byte() {
    let bytes = career_file([b"main database", b"older one", b"oldest"]);
    let save = Save::parse(&bytes).unwrap();
    assert_eq!(save.db, b"main database");
    assert_eq!(save.older, [b"older one".to_vec(), b"oldest".to_vec()]);
    let meta = save.meta().unwrap();
    assert_eq!(meta.day, 45737);
    assert_eq!(meta.team_id, 2);
    assert_eq!(meta.team, "[TeamName_F1_McLaren]");
    assert_eq!(meta.checksum, hex(&Md5::digest(b"main database").into()));
    assert_eq!(save.to_bytes(), bytes);
}

#[test]
fn a_changed_database_is_packed_again_with_its_checksum() {
    let bytes = career_file([b"main database", b"older one", b"oldest"]);
    let mut save = Save::parse(&bytes).unwrap();
    let older_sum = checksum(&save, "m_metadataBackup", 0);
    save.db = b"a longer main database after an edit".to_vec();
    let again = Save::parse(&save.to_bytes()).unwrap();
    assert_eq!(again.db, b"a longer main database after an edit");
    assert_eq!(again.older, save.older);
    assert_eq!(
        again.meta().unwrap().checksum,
        hex(&Md5::digest(b"a longer main database after an edit").into())
    );
    assert_eq!(checksum(&again, "m_metadataBackup", 0), older_sum);
    assert_eq!(again.to_bytes(), save.to_bytes());
}

#[test]
fn the_load_screen_description_can_change() {
    let mut save = Save::parse(&career_file([b"a", b"b", b"c"])).unwrap();
    assert!(save.set_meta("FirstName", Value::Str(Text::new("Oscar"))));
    assert!(save.set_meta("TeamID", Value::Int8(5)));
    assert!(save.set_meta("TrackID", Value::Int64(7)));
    assert!(!save.set_meta("TeamID", Value::Int64(300)));
    assert!(!save.set_meta("TeamID", Value::Str(Text::new("5"))));
    assert!(!save.set_meta("FirstName", Value::Int8(3)));
    let again = Save::parse(&save.to_bytes()).unwrap();
    let meta = again.meta().unwrap();
    assert_eq!(
        (meta.first_name.as_str(), meta.team_id, meta.track_id),
        ("Oscar", 5, 7)
    );
    let block = again.gvas.get(META, 0).unwrap();
    assert_eq!(block.field("TrackID"), Some(&Value::Int8(7)));
    assert_eq!(again.db, b"a");
}

fn without(meta: Value, gone: &[&str]) -> Value {
    let Value::Struct(props) = meta else {
        unreachable!()
    };
    Value::Struct(
        props
            .into_iter()
            .filter(|p| !gone.contains(&p.name.as_str()))
            .collect(),
    )
}

fn with_day(meta: Value, day: gvas::Property) -> Value {
    let Value::Struct(mut props) = meta else {
        unreachable!()
    };
    let at = props.iter().position(|p| p.name == "Day").unwrap();
    props[at] = day;
    Value::Struct(props)
}

#[test]
fn a_description_the_game_wrote_without_a_day_gets_the_day_where_the_game_writes_it() {
    let dbs: [&[u8]; 3] = [b"a", b"b", b"c"];
    let fresh = described(
        dbs,
        without(meta(dbs[0], 0, "Test"), &["Day"]),
        without(meta(dbs[1], 0, "Test"), &["Day"]),
    );
    let mut save = Save::parse(&fresh).unwrap();
    assert_eq!(save.meta().unwrap().day, 0);
    assert!(save.gvas.get(META, 0).unwrap().field("Day").is_none());
    assert!(save.set_meta("Day", Value::Int64(46069)));
    save.mirror_meta();
    assert_eq!(
        save.to_bytes(),
        described(dbs, meta(dbs[0], 46069, "Test"), meta(dbs[1], 46069, "Test")),
        "Day is added as the Int64 field the game writes, after Checksum, in both descriptions"
    );
    assert_eq!(Save::parse(&save.to_bytes()).unwrap().meta().unwrap().day, 46069);
}

#[test]
fn a_description_leaves_out_a_default_field_and_never_gains_a_field_the_game_does_not_declare() {
    let dbs: [&[u8]; 3] = [b"a", b"b", b"c"];
    let bytes = described(
        dbs,
        without(
            meta(dbs[0], 45340, "Test"),
            &["TrackID", "CurrentRace", "LastName"],
        ),
        meta(dbs[1], 45340, "Test"),
    );
    let mut save = Save::parse(&bytes).unwrap();
    assert!(save.set_meta("CurrentRace", Value::Int8(0)));
    assert!(save.set_meta("LastName", Value::Str(Text::new(""))));
    assert!(!save.set_meta("Season", Value::Int64(2026)));
    assert!(!save.set_meta("ExternallyModified", Value::Int8(1)));
    assert_eq!(
        save.to_bytes(),
        bytes,
        "a default stays out, as the game writes it"
    );
    assert!(save.set_meta("CurrentRace", Value::Int8(1)));
    assert!(save.set_meta("TrackID", Value::Int64(2)));
    let names: Vec<String> = match &save.gvas.get(META, 0).unwrap().value {
        Value::Struct(props) => props.iter().map(|p| p.name.clone()).collect(),
        _ => unreachable!(),
    };
    assert_eq!(
        names,
        [
            "Checksum",
            "Day",
            "Team",
            "TeamID",
            "TrackID",
            "CurrentRace",
            "RacesInSeason",
            "FirstName",
            "CareerID"
        ]
    );
    let meta = Save::parse(&save.to_bytes()).unwrap().meta().unwrap();
    assert_eq!((meta.track_id, meta.current_race), (2, 1));
}

#[test]
fn a_day_of_another_integer_kind_is_read_and_written_in_its_own_kind() {
    let dbs: [&[u8]; 3] = [b"a", b"b", b"c"];
    let int = with_day(meta(dbs[0], 0, "Test"), prop("Day", Value::Int(45340)));
    let mut save = Save::parse(&described(dbs, int, meta(dbs[1], 45340, "Test"))).unwrap();
    assert_eq!(save.meta().unwrap().day, 45340);
    assert!(save.set_meta("Day", Value::Int64(46069)));
    let again = Save::parse(&save.to_bytes()).unwrap();
    assert_eq!(again.meta().unwrap().day, 46069);
    let day = again.gvas.get(META, 0).unwrap().field_property("Day").unwrap();
    assert_eq!(
        (day.kind.as_str(), &day.value),
        ("IntProperty", &Value::Int(46069))
    );

    let unsigned = with_day(
        meta(dbs[0], 0, "Test"),
        prop_at(
            "Day",
            0,
            "UInt32Property",
            Value::Raw(45340u32.to_le_bytes().to_vec()),
        ),
    );
    let mut save = Save::parse(&described(dbs, unsigned, meta(dbs[1], 45340, "Test"))).unwrap();
    assert_eq!(save.meta().unwrap().day, 45340);
    assert!(save.set_meta("Day", Value::Int64(46069)));
    assert!(!save.set_meta("Day", Value::Int64(-1)));
    let again = Save::parse(&save.to_bytes()).unwrap();
    assert_eq!(again.meta().unwrap().day, 46069);
    let day = again.gvas.get(META, 0).unwrap().field_property("Day").unwrap();
    assert_eq!(day.value, Value::Raw(46069u32.to_le_bytes().to_vec()));

    let float = with_day(
        meta(dbs[0], 0, "Test"),
        prop_at(
            "Day",
            0,
            "FloatProperty",
            Value::Raw(45340f32.to_le_bytes().to_vec()),
        ),
    );
    let mut save = Save::parse(&described(dbs, float, meta(dbs[1], 45340, "Test"))).unwrap();
    assert_eq!(save.meta().unwrap().day, 0);
    assert!(
        !save.set_meta("Day", Value::Int64(46069)),
        "a Day that is not an integer is not overwritten, so the read-back check still fails"
    );
}

#[test]
fn refuses_saves_it_cannot_write_back() {
    let bytes = career_file([b"a", b"b", b"c"]);
    let mut cut = bytes.clone();
    cut.pop();
    assert!(Save::parse(&cut).is_err());
    let mut longer = bytes.clone();
    longer.push(0);
    assert!(Save::parse(&longer).is_err());
    let other = file("/Script/RaceGame.CustomisationGallerySaveGame", &[]);
    let err = Save::parse(&other).unwrap_err().to_string();
    assert!(err.contains("not a career save"), "{err}");
}

#[test]
fn lists_career_saves_newest_first_and_writes_with_a_backup() {
    let t = temp("saves");
    let dir = t.join("SaveGames");
    std::fs::create_dir_all(&dir).unwrap();
    let one = career_file([b"one", b"b", b"c"]);
    std::fs::write(dir.join("save0.sav"), &one).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(dir.join("autosave.sav"), career_file([b"two", b"b", b"c"])).unwrap();
    std::fs::write(
        dir.join("customisation.sav"),
        file("/Script/RaceGame.CustomisationGallerySaveGame", &[]),
    )
    .unwrap();
    std::fs::write(dir.join("steam_autocloud.vdf"), "x").unwrap();
    let listed = list(&dir);
    let names: Vec<&str> = listed.iter().map(|l| l.name.as_str()).collect();
    assert!(
        names == ["autosave", "save0"] || names == ["save0", "autosave"],
        "{names:?}"
    );
    assert!(
        listed
            .iter()
            .all(|l| l.meta.as_ref().is_some_and(|m| m.day == 45737))
    );

    let root = t.join("data");
    let path = dir.join("save0.sav");
    let mut save = read(&path).unwrap();
    save.db = b"edited".to_vec();
    let backup = write(&root, &path, &save).unwrap().unwrap();
    assert!(backup.starts_with(root.join(BACKUPS)));
    assert_eq!(std::fs::read(&backup).unwrap(), one);
    assert_eq!(read(&path).unwrap().db, b"edited");
    let second = write(&root, &path, &read(&path).unwrap()).unwrap().unwrap();
    assert_ne!(second, backup);
    assert_eq!(backups(&root).len(), 2);
    assert!(
        std::fs::read_dir(&dir).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("swofty-tmp"))
    );

    let fresh = dir.join("save9.sav");
    assert_eq!(write(&root, &fresh, &save).unwrap(), None);
    assert_eq!(read(&fresh).unwrap().db, b"edited");
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn a_repair_write_keeps_the_saves_age_so_the_newest_save_stays_the_newest() {
    let t = temp("aged");
    let dir = t.join("SaveGames");
    std::fs::create_dir_all(&dir).unwrap();
    let root = t.join("data");
    let old = dir.join("save3.sav");
    let new = dir.join("autosave.sav");
    std::fs::write(&old, career_file([b"one", b"b", b"c"])).unwrap();
    std::fs::write(&new, career_file([b"two", b"b", b"c"])).unwrap();
    let hour = std::time::Duration::from_secs(3600);
    let set = |p: &Path, at: std::time::SystemTime| {
        std::fs::OpenOptions::new()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(at)
            .unwrap()
    };
    let now = std::time::SystemTime::now();
    set(&old, now - hour * 3);
    set(&new, now - hour);
    for path in [&new, &old] {
        let mut save = read(path).unwrap();
        save.db = b"repaired".to_vec();
        write_aged(&root, path, &save).unwrap().unwrap();
        assert_eq!(read(path).unwrap().db, b"repaired");
    }
    let names: Vec<String> = list(&dir).into_iter().map(|l| l.name).collect();
    assert_eq!(names, ["autosave", "save3"]);
    assert_eq!(backups(&root).len(), 2);
    let mut save = read(&old).unwrap();
    save.db = b"edited".to_vec();
    write(&root, &old, &save).unwrap();
    let names: Vec<String> = list(&dir).into_iter().map(|l| l.name).collect();
    assert_eq!(names, ["save3", "autosave"]);
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn the_saves_folder_sits_in_local_app_data() {
    assert_eq!(
        in_prefix(Path::new("/c/2591280/pfx")),
        Path::new("/c/2591280/pfx/drive_c/users/steamuser/AppData/Local/F1Manager24/Saved/SaveGames")
    );
}

#[test]
fn real_saves_read_back_byte_for_byte() {
    let Ok(dir) = std::env::var(REAL) else {
        eprintln!("skipped: set {REAL} to a folder of F1 Manager 2024 saves");
        return;
    };
    let mut read_any = false;
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        let path = e.path();
        if path.extension().is_none_or(|x| x != "sav") || peek(&path).unwrap().header.class != CAREER_CLASS {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let save = Save::parse(&bytes).unwrap();
        assert!(save.db.starts_with(b"SQLite format 3\0"), "{}", path.display());
        assert_eq!(
            save.meta().unwrap().checksum,
            hex(&digest(&save.db)),
            "{}",
            path.display()
        );
        assert_eq!(
            checksum(&save, "m_metadataBackup", 0),
            hex(&digest(&save.older[0]))
        );
        assert_eq!(
            checksum(&save, "m_metadataBackup", 1),
            hex(&digest(&save.older[1]))
        );
        assert!(
            save.to_bytes() == bytes,
            "{} does not write back the same",
            path.display()
        );
        read_any = true;
    }
    assert!(read_any, "no career saves in {dir}");
}

fn sqlite(dir: &Path, name: &str, marker: bool) -> Vec<u8> {
    let path = dir.join(name);
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY); INSERT INTO Teams VALUES (1);")
        .unwrap();
    if marker {
        career_type::stamp_marker(&conn);
    }
    drop(conn);
    std::fs::read(&path).unwrap()
}

#[test]
fn a_saves_career_type_comes_from_its_marker_then_the_index_then_stock_and_is_cached() {
    let t = temp("career-type");
    let dir = t.join("SaveGames");
    let root = t.join("data");
    std::fs::create_dir_all(&dir).unwrap();
    let plain = sqlite(&t, "plain.db", false);
    let marked = sqlite(&t, "marked.db", true);
    std::fs::write(
        dir.join("stock.sav"),
        career_file_of([&plain, &plain, &plain], "AA"),
    )
    .unwrap();
    std::fs::write(
        dir.join("season.sav"),
        career_file_of([&marked, &plain, &plain], "BB"),
    )
    .unwrap();
    std::fs::write(dir.join("indexed.sav"), career_file([&plain, &plain, &plain])).unwrap();

    let by_name = |listed: Vec<Listed>| -> BTreeMap<String, Listed> {
        listed.into_iter().map(|l| (l.name.clone(), l)).collect()
    };
    assert!(list(&dir).iter().all(|l| l.career.is_none()));
    let got = by_name(career_type::typed(&root, list(&dir)));
    assert_eq!(
        got["stock"].career.as_ref().unwrap(),
        &career_type::CareerType::stock()
    );
    let season = got["season"].career.as_ref().unwrap();
    assert_eq!(
        (season.id.as_str(), season.name.as_str(), season.year, season.from),
        (
            "s.season/2021",
            "2021 Season",
            Some(2021),
            career_type::Origin::Marker
        )
    );
    assert_eq!(season.addon.as_deref(), Some("s.season"));
    let cache = root.join(career_type::DIR).join("marker-cache.json");
    let kept = || -> usize {
        let kept: BTreeMap<String, serde_json::Value> = crate::read_json(&cache).unwrap();
        kept.len()
    };
    assert_eq!(kept(), 3);
    // A look at one save says nothing about the others, which would all be read again.
    career_type::of(&root, &dir.join("stock.sav")).unwrap();
    career_type::newest_career(&root, &dir).unwrap();
    assert_eq!(kept(), 3);

    std::fs::remove_file(dir.join("season.sav")).unwrap();
    std::fs::write(
        dir.join("season.sav"),
        career_file_of([&plain, &plain, &plain], "CC"),
    )
    .unwrap();
    let got = by_name(career_type::typed(&root, list(&dir)));
    assert!(got["season"].career.as_ref().unwrap().is_stock());

    career_type::index(
        &root,
        "14AB3A7D80C56D21706021A9BEE6A2C5",
        career_type::Indexed {
            career: "s.season/2020".into(),
            addon: "s.season".into(),
            name: None,
            year: Some(2020),
            version: "1.0.0".into(),
            created: "2026-12-14T00:00:00Z".into(),
        },
    )
    .unwrap();
    let got = by_name(career_type::typed(&root, list(&dir)));
    let indexed = got["indexed"].career.as_ref().unwrap();
    assert_eq!(
        (indexed.id.as_str(), indexed.name.as_str()),
        ("s.season/2020", "2020")
    );
    assert_eq!(indexed.from, career_type::Origin::Index);
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn the_games_create_a_team_flag_types_a_save_without_the_launchers() {
    let t = temp("career-own-team");
    let dir = t.join("SaveGames");
    let root = t.join("data");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, flag, marker) in [("normal", 0, true), ("own", 1, true), ("stockown", 1, false)] {
        let file = format!("{name}.db");
        sqlite(&t, &file, marker);
        let conn = rusqlite::Connection::open(t.join(&file)).unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE Player (TeamID INTEGER, CustomTeamEnabled INTEGER); INSERT INTO Player VALUES (1, {flag});"
        ))
        .unwrap();
        drop(conn);
        let db = std::fs::read(t.join(&file)).unwrap();
        std::fs::write(dir.join(format!("{name}.sav")), career_file([&db, &db, &db])).unwrap();
    }
    let expected = [("normal", false), ("own", true), ("stockown", true)];
    for _ in ["read", "cached"] {
        let got: BTreeMap<_, _> = career_type::typed(&root, list(&dir))
            .into_iter()
            .map(|l| (l.name, l.career.unwrap().custom_team))
            .collect();
        for (name, own) in expected {
            assert_eq!(got[name], own, "{name}");
        }
    }
    for (name, own) in expected {
        let read = career_type::read_type(&root, &dir.join(format!("{name}.sav"))).unwrap();
        assert_eq!(read.custom_team, own, "{name}");
    }
    std::fs::remove_dir_all(&t).ok();
}

/// The database `name` of a career, as the room module leaves it: with its table, and with a row in it when `row`.
fn rooms_db(dir: &Path, name: &str, marker: bool, row: bool) -> Vec<u8> {
    sqlite(dir, name, marker);
    let path = dir.join(name);
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        "CREATE TABLE Swofty_Lineage (CareerID TEXT NOT NULL, BaseMD5 TEXT NOT NULL, Version INTEGER NOT NULL, \
         TeamID INTEGER NOT NULL, Day INTEGER NOT NULL);",
    )
    .unwrap();
    if row {
        conn.execute_batch("INSERT INTO Swofty_Lineage VALUES ('AA', 'md5', 1, 2, 45354);")
            .unwrap();
    }
    drop(conn);
    std::fs::read(&path).unwrap()
}

/// Which of the saves in `dir` are a room's, by name.
fn rooms_in(root: &Path, dir: &Path) -> BTreeMap<String, bool> {
    career_type::typed(root, list(dir))
        .into_iter()
        .map(|l| (l.name, l.room))
        .collect()
}

#[test]
fn a_rooms_career_is_told_by_the_modules_table_in_any_slot_and_season() {
    let t = temp("room-careers");
    let (dir, root) = (t.join("SaveGames"), t.join("data"));
    std::fs::create_dir_all(&dir).unwrap();
    let plain = sqlite(&t, "plain.db", false);
    let season = sqlite(&t, "season.db", true);
    let hosted = rooms_db(&t, "hosted.db", false, true);
    let hosted_season = rooms_db(&t, "hosted-season.db", true, true);
    for (name, db) in [
        ("save1", &plain),
        ("save2", &season),
        ("save3", &hosted),
        ("save4", &hosted_season),
        ("autosave", &hosted),
    ] {
        std::fs::write(dir.join(format!("{name}.sav")), career_file([db, &plain, &plain])).unwrap();
    }
    let rooms = |save1| {
        BTreeMap::from(
            [
                ("save1", save1),
                ("save2", false),
                ("save3", true),
                ("save4", true),
                ("autosave", true),
            ]
            .map(|(n, r)| (n.to_owned(), r)),
        )
    };
    assert_eq!(rooms_in(&root, &dir), rooms(false));
    assert_eq!(rooms_in(&root, &dir), rooms(false), "from the cache");

    // A launcher that didn't look for rooms wrote the cache: its entries are read again.
    let cache = root.join(career_type::DIR).join("marker-cache.json");
    let mut held: serde_json::Value = crate::read_json(&cache).unwrap();
    for entry in held.as_object_mut().unwrap().values_mut() {
        assert!(entry.as_object_mut().unwrap().remove("room").is_some());
    }
    crate::write_json(&cache, &held).unwrap();
    assert_eq!(rooms_in(&root, &dir), rooms(false));

    std::fs::write(dir.join("save1.sav"), career_file([&hosted, &hosted, &plain])).unwrap();
    assert_eq!(rooms_in(&root, &dir), rooms(true), "a room took the slot");
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn a_players_own_save_used_for_a_room_stays_the_players() {
    let t = temp("room-own-save");
    let (dir, root) = (t.join("SaveGames"), t.join("data"));
    std::fs::create_dir_all(&dir).unwrap();
    let own = sqlite(&t, "own.db", false);
    let room = rooms_db(&t, "room.db", false, true);
    // The room's copy goes into a slot of its own and keeps the CareerID.
    std::fs::write(dir.join("save1.sav"), career_file_of([&own, &own, &own], "AA")).unwrap();
    std::fs::write(dir.join("save2.sav"), career_file_of([&room, &own, &own], "AA")).unwrap();
    assert_eq!(
        rooms_in(&root, &dir),
        BTreeMap::from([("save1".to_owned(), false), ("save2".to_owned(), true)])
    );
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn a_save_that_cannot_be_told_stays_the_players() {
    let t = temp("room-unknown");
    let (dir, root) = (t.join("SaveGames"), t.join("data"));
    std::fs::create_dir_all(&dir).unwrap();
    let empty = rooms_db(&t, "empty.db", false, false);
    let plain = sqlite(&t, "plain.db", false);
    std::fs::write(dir.join("save1.sav"), career_file([&empty, &plain, &plain])).unwrap();
    let junk = b"no database".to_vec();
    std::fs::write(dir.join("save2.sav"), career_file([&junk, &plain, &plain])).unwrap();
    let mut cut = career_file([&plain, &plain, &plain]);
    cut.truncate(cut.len() - 40);
    std::fs::write(dir.join("save3.sav"), cut).unwrap();
    let got = rooms_in(&root, &dir);
    assert_eq!(got.len(), 3);
    assert!(got.values().all(|room| !room), "{got:?}");
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn stamping_a_save_writes_the_marker_with_a_new_checksum_a_backup_and_an_index_entry() {
    let t = temp("stamp");
    let dir = t.join("SaveGames");
    let root = t.join("data");
    std::fs::create_dir_all(&dir).unwrap();
    let plain = sqlite(&t, "plain.db", false);
    let path = dir.join("save0.sav");
    let before = career_file([&plain, &plain, &plain]);
    std::fs::write(&path, &before).unwrap();
    let rows = [
        ("career", "s.season/2021".to_owned()),
        ("addon", "s.season".to_owned()),
        ("version", "1.0.0".to_owned()),
        ("year", "2021".to_owned()),
        ("name", "2021 Season".to_owned()),
        ("created", "2026-12-14T01:02:03Z".to_owned()),
    ];
    let backup = career_type::stamp(&root, &path, &rows).unwrap().unwrap();
    assert_eq!(std::fs::read(&backup).unwrap(), before);
    let save = read(&path).unwrap();
    assert_eq!(save.older, [plain.clone(), plain.clone()]);
    assert_eq!(checksum(&save, "MetaData", 0), hex(&Md5::digest(&save.db).into()));
    assert_eq!(
        checksum(&save, "m_metadataBackup", 0),
        hex(&Md5::digest(&plain).into())
    );
    let marker = career_type::marker_of(&save.db).unwrap().unwrap();
    assert_eq!(marker["created"], "2026-12-14T01:02:03Z");
    assert_eq!(marker["career"], "s.season/2021");
    let typed = career_type::of(&root, &path).unwrap();
    assert_eq!(
        (typed.id.as_str(), typed.created.as_deref()),
        ("s.season/2021", Some("2026-12-14T01:02:03Z"))
    );
    let index: serde_json::Value = crate::read_json(&root.join(career_type::DIR).join("index.json")).unwrap();
    assert_eq!(
        index["careers"]["14AB3A7D80C56D21706021A9BEE6A2C5"]["type"],
        "s.season/2021"
    );
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn saves_of_a_type_whose_addon_is_off_or_missing_warn_and_an_addon_lists_its_types() {
    let t = temp("career-warn");
    let dir = t.join("SaveGames");
    let root = t.join("data");
    std::fs::create_dir_all(&dir).unwrap();
    let plain = sqlite(&t, "plain.db", false);
    let marked = sqlite(&t, "marked.db", true);
    std::fs::write(dir.join("a.sav"), career_file([&marked, &plain, &plain])).unwrap();
    std::fs::write(dir.join("b.sav"), career_file_of([&plain, &plain, &plain], "BB")).unwrap();
    let addon = root.join("games/f1_manager_24/addons/s.season");
    std::fs::create_dir_all(addon.join("registry")).unwrap();
    std::fs::write(
        addon.join("swofty.json"),
        serde_json::json!({ "id": "s.season", "name": "SWOFTY 2021", "version": "1.0.0", "author": "S",
            "compat": { "game": "f1_manager_24" }, "kind": "ui" })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        addon.join("registry/career.json"),
        r#"{"records":[{"registry":"career","key":"2021","data":{"name":"2021 Season","year":2021}},
            {"registry":"db","key":"x","data":{}}]}"#,
    )
    .unwrap();

    let off = career_type::careers_in(&root, Some(&dir));
    assert_eq!(off.warnings.len(), 1);
    let w = &off.warnings[0];
    assert_eq!(
        (
            w.save.as_str(),
            w.career.as_str(),
            w.addon_name.as_str(),
            w.installed
        ),
        ("a", "2021 Season", "SWOFTY 2021", true)
    );
    let types = &off.of_addon["s.season"];
    assert_eq!(
        (types[0].id.as_str(), types[0].saves.as_slice()),
        ("s.season/2021", ["a".to_owned()].as_slice())
    );

    std::fs::write(
        root.join("games/f1_manager_24/enabled.json"),
        r#"{"enabled":["s.season"]}"#,
    )
    .unwrap();
    let on = career_type::careers_in(&root, Some(&dir));
    assert!(on.warnings.is_empty() && !on.unread);
    std::fs::create_dir_all(addon.join("ui")).unwrap();
    let said = || career_type::seasons_to_hint(&root, &dir);
    assert!(said().is_empty(), "it has a career");
    let career = std::fs::read(dir.join("a.sav")).unwrap();
    std::fs::remove_file(dir.join("a.sav")).unwrap();
    assert_eq!(
        said(),
        [career_type::NoCareer {
            season: "SWOFTY 2021".to_owned(),
            restart: false
        }]
    );
    assert!(said().is_empty(), "said once");
    std::fs::write(dir.join("a.sav"), &career).unwrap();
    assert!(said().is_empty());
    std::fs::remove_file(dir.join("a.sav")).unwrap();
    assert_eq!(said().len(), 1, "said again once it has no career again");
    assert!(career_type::seasons_to_hint(&root, &dir.join("gone")).is_empty());
    std::fs::write(dir.join("a.sav"), &career).unwrap();
    for unreadable in [dir.join("gone"), dir.join("a.sav")] {
        let none = career_type::careers_in(&root, Some(&unreadable));
        assert!(none.warnings.is_empty() && none.unread);
    }
    assert!(career_type::careers_in(&root, None).unread);

    let mut moved = super::read(&dir.join("a.sav")).unwrap();
    career_type::stamp_save(
        &mut moved,
        &[
            ("career", "swofty.f1m-seasons-2024/2024".into()),
            ("addon", "swofty.f1m-seasons-2024".into()),
        ],
    )
    .unwrap();
    std::fs::write(dir.join("c.sav"), moved.to_bytes()).unwrap();

    std::fs::remove_dir_all(&addon).unwrap();
    let missing = career_type::careers_in(&root, Some(&dir));
    assert_eq!(missing.warnings.len(), 1, "2024 is the game's own season");
    assert_eq!(
        (
            missing.warnings[0].installed,
            missing.warnings[0].addon_name.as_str()
        ),
        (false, "s.season")
    );
    assert!(missing.of_addon.is_empty());
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn a_save_that_lost_its_marker_stays_stock_and_an_unreadable_one_is_noted_and_not_cached() {
    let t = temp("career-type-kept");
    let dir = t.join("SaveGames");
    let root = t.join("data");
    std::fs::create_dir_all(&dir).unwrap();
    let plain = sqlite(&t, "plain.db", false);
    let marked = sqlite(&t, "marked.db", true);
    let season = career_file_of([&marked, &plain, &plain], "SEASON");
    std::fs::write(dir.join("autosave.sav"), &season).unwrap();
    let ids = |root: &Path| -> BTreeMap<String, (String, career_type::Origin)> {
        career_type::typed(root, list(&dir))
            .into_iter()
            .map(|l| {
                let c = l.career.unwrap();
                (l.name, (c.id, c.from))
            })
            .collect()
    };
    assert_eq!(
        ids(&root)["autosave"],
        ("s.season/2021".to_owned(), career_type::Origin::Marker)
    );

    std::fs::write(
        dir.join("autosave.sav"),
        career_file_of([&plain, &plain, &plain], "SEASON"),
    )
    .unwrap();
    assert_eq!(
        ids(&root)["autosave"].1,
        career_type::Origin::Stock,
        "a save whose database has no marker is a stock career, not the season of an earlier save with its CareerID"
    );
    assert!(
        !root.join(career_type::DIR).join("index.json").exists(),
        "reading a marker doesn't write the careers index"
    );

    std::fs::write(dir.join("autosave.sav"), &season[..season.len() - 40]).unwrap();
    assert_eq!(ids(&root)["autosave"].1, career_type::Origin::Stock);
    let cache: BTreeMap<String, serde_json::Value> =
        crate::read_json(&root.join(career_type::DIR).join("marker-cache.json")).unwrap();
    assert!(
        !cache.contains_key(&dir.join("autosave.sav").display().to_string()),
        "an unreadable save is not cached as having no marker"
    );

    std::fs::write(dir.join("autosave.sav"), &season).unwrap();
    assert_eq!(ids(&root)["autosave"].1, career_type::Origin::Marker);
    std::fs::remove_dir_all(&t).ok();
}

/// A player's saves folder with a save of the room, `room`, and a newer career of the player's own, `own`: each a
/// season's when true, a stock career's when false. Gives the data folder, the saves folder and the room's save.
fn room_and_own(name: &str, room: Option<bool>, own: Option<bool>) -> (PathBuf, PathBuf, Option<PathBuf>) {
    let t = temp(name);
    let (root, dir) = (t.join("data"), t.join("SaveGames"));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, season: bool, age: u64| {
        let db = sqlite(&t, &format!("{file}.db"), season);
        let path = dir.join(format!("{file}.sav"));
        std::fs::write(&path, career_file_of([&db, &db, &db], file)).unwrap();
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
        let opened = std::fs::File::options().write(true).open(&path).unwrap();
        opened.set_modified(at).unwrap();
        path
    };
    let slot = room.map(|season| write("save4", season, 7200));
    if let Some(season) = own {
        write("autosave", season, 60);
    }
    (root, dir, slot)
}

fn rooms_look(root: &Path, dir: &Path, slot: Option<&Path>, said: Option<&look::Kind>) -> look::Look {
    look::start_as(root, Some(look::Look::of_room(root, slot, said)));
    let got = look::current(root, dir);
    look::start_as(root, None);
    got
}

#[test]
fn a_guest_with_a_newer_season_save_plays_a_stock_room_with_the_stock_look() {
    let (root, dir, slot) = room_and_own("look-stock-room", Some(false), Some(true));
    assert_eq!(look::current(&root, &dir).id_or_stock(), "s.season/2021");
    let look = rooms_look(&root, &dir, slot.as_deref(), None);
    assert_eq!(look.id_or_stock(), career_type::STOCK);
    assert_eq!(look.why, "the room's save save4 is career stock");
    assert_eq!(
        look::current(&root, &dir).id_or_stock(),
        "s.season/2021",
        "their own career after the room"
    );
}

#[test]
fn a_guest_with_a_newer_stock_save_plays_a_season_room_with_that_seasons_look() {
    let (root, dir, slot) = room_and_own("look-season-room", Some(true), Some(false));
    assert_eq!(look::current(&root, &dir).id_or_stock(), career_type::STOCK);
    let look = rooms_look(&root, &dir, slot.as_deref(), None);
    assert_eq!(look.id_or_stock(), "s.season/2021");
    assert!(!look.custom_team);
}

#[test]
fn a_guest_without_saves_plays_with_the_look_the_room_names_or_none() {
    let (root, dir, _) = room_and_own("look-no-saves", None, None);
    let said = look::Kind {
        id: "s.season/2021".to_owned(),
        custom_team: true,
    };
    let look = rooms_look(&root, &dir, None, Some(&said));
    assert_eq!((look.id_or_stock(), look.custom_team), ("s.season/2021", true));
    let look = rooms_look(&root, &dir, None, None);
    assert_eq!(look.id_or_stock(), career_type::STOCK);
    assert!(look.why.contains("isn't known"), "{}", look.why);

    let (root, dir, _) = room_and_own("look-no-room-save", None, Some(true));
    let look = rooms_look(&root, &dir, None, None);
    assert_eq!(
        look.id_or_stock(),
        career_type::STOCK,
        "an own career says nothing about the room's"
    );
}

#[test]
fn a_rooms_save_that_cant_be_read_is_not_taken_for_a_stock_career_when_the_room_names_one() {
    let (root, dir, slot) = room_and_own("look-unreadable", Some(true), Some(false));
    let slot = slot.unwrap();
    std::fs::write(&slot, b"not a save").unwrap();
    let said = look::Kind {
        id: "s.season/2021".to_owned(),
        custom_team: false,
    };
    assert_eq!(
        rooms_look(&root, &dir, Some(&slot), Some(&said)).id_or_stock(),
        "s.season/2021"
    );
}

#[test]
fn a_rooms_new_career_is_built_with_its_own_look() {
    let (root, dir, _) = room_and_own("look-new", None, Some(true));
    look::start_as(&root, Some(look::Look::of_new(None)));
    assert_eq!(look::current(&root, &dir).id_or_stock(), career_type::STOCK);
    look::start_as(&root, Some(look::Look::of_new(Some("a.b/2026"))));
    assert_eq!(look::current(&root, &dir).id_or_stock(), "a.b/2026");
    look::start_as(&root, None);
}

#[test]
fn a_save_never_seen_with_a_marker_and_unreadable_is_stock() {
    let t = temp("career-type-unseen");
    let dir = t.join("SaveGames");
    std::fs::create_dir_all(&dir).unwrap();
    let marked = sqlite(&t, "marked.db", true);
    let plain = sqlite(&t, "plain.db", false);
    let file = career_file_of([&marked, &plain, &plain], "SEASON");
    std::fs::write(dir.join("autosave.sav"), &file[..file.len() - 40]).unwrap();
    let got = career_type::typed(&t.join("data"), list(&dir));
    assert!(got[0].career.as_ref().unwrap().is_stock());
    std::fs::remove_dir_all(&t).ok();
}
