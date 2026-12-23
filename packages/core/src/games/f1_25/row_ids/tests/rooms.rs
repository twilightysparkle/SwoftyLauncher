use super::super::rooms::{Rooms, note_start, rooms_path};
use super::*;

fn data(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("swofty-room-ids-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    dir
}

fn host(ferrari: i64) -> Overrides {
    Overrides {
        rows: BTreeMap::from([(
            "classic".to_owned(),
            BTreeMap::from([("entrants.teams.team/cs_ferrari".to_owned(), ferrari + 50)]),
        )]),
        registry: BTreeMap::from([(
            "season".to_owned(),
            BTreeMap::from([("team.identity:season/ferrari".to_owned(), ferrari)]),
        )]),
        order: vec!["season".into()],
        options: BTreeMap::from([(
            "season".to_owned(),
            BTreeMap::from([("laps".to_owned(), serde_json::json!(5))]),
        )]),
        career: false,
    }
}

fn ferrari(rooms: &Rooms, at: i64) -> Option<i64> {
    let ids = rooms.at(at)?;
    assert_eq!(
        ids.rows["classic"]["entrants.teams.team/cs_ferrari"],
        ids.registry["season"]["team.identity:season/ferrari"] + 50
    );
    Some(ids.registry["season"]["team.identity:season/ferrari"])
}

#[test]
fn each_rooms_ids_are_found_by_the_time_it_ran() {
    let data = data("times");
    note_start(&data, Some(&host(500)), 100).unwrap();
    note_start(&data, Some(&host(657)), 200).unwrap();
    note_start(&data, None, 300).unwrap();
    note_start(&data, Some(&host(500)), 400).unwrap();
    let rooms = Rooms::read(&data).unwrap();
    assert_eq!(ferrari(&rooms, 99), None, "before the first room");
    assert_eq!(ferrari(&rooms, 100), Some(500));
    assert_eq!(ferrari(&rooms, 199), Some(500));
    assert_eq!(ferrari(&rooms, 250), Some(657));
    assert_eq!(
        ferrari(&rooms, 350),
        None,
        "a start on the install's own ids ends the room's"
    );
    assert_eq!(ferrari(&rooms, 9000), Some(500));
    assert_eq!(rooms.sets.len(), 2, "the same host's ids are kept once");
    let text = std::fs::read_to_string(rooms_path(&data)).unwrap();
    assert!(!text.contains("laps"), "only ids are kept: {text}");
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn an_install_that_never_joined_a_room_gets_no_file() {
    let data = data("none");
    note_start(&data, None, 100).unwrap();
    note_start(&data, Some(&Overrides::default()), 200).unwrap();
    assert!(!rooms_path(&data).exists());
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_damaged_file_does_not_keep_a_room_from_being_noted() {
    let data = data("damaged");
    let file = rooms_path(&data);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{ not json").unwrap();
    note_start(&data, Some(&host(500)), 100).unwrap();
    assert_eq!(ferrari(&Rooms::read(&data).unwrap(), 100), Some(500));
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_newer_launchers_file_is_left_as_it_is() {
    let data = data("newer");
    let file = rooms_path(&data);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let newer = r#"{"version":2,"sets":[{"rows":{},"registry":{"season":{"team.identity:season/ferrari":500}}}],"starts":[{"at":100,"set":0,"room":"x"}],"hosts":["y"]}"#;
    std::fs::write(&file, newer).unwrap();
    note_start(&data, Some(&host(657)), 200).unwrap();
    note_start(&data, None, 300).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn the_oldest_starts_go_first_and_take_their_ids_with_them() {
    let data = data("trim");
    note_start(&data, Some(&host(1000)), 0).unwrap();
    for at in 1..=400 {
        note_start(&data, Some(&host(500 + at % 2)), at).unwrap();
    }
    let rooms = Rooms::read(&data).unwrap();
    assert_eq!((rooms.starts.len(), rooms.sets.len()), (400, 2));
    assert_eq!(ferrari(&rooms, 0), None);
    assert_eq!((ferrari(&rooms, 1), ferrari(&rooms, 400)), (Some(501), Some(500)));
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn only_so_many_hosts_ids_are_kept() {
    let data = data("hosts");
    for at in 0..70 {
        note_start(&data, Some(&host(500 + at)), at).unwrap();
    }
    let rooms = Rooms::read(&data).unwrap();
    assert_eq!(rooms.sets.len(), 60);
    assert_eq!((ferrari(&rooms, 9), ferrari(&rooms, 10)), (None, Some(510)));
    assert_eq!(ferrari(&rooms, 69), Some(569));
    std::fs::remove_dir_all(&data).ok();
}
