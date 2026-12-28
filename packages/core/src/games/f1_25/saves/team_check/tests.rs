use super::*;
use crate::saves::bag::{List, Text, encode};
use crate::saves::plain::fixture::fnv;
use crate::saves::vault::{Meta, Reason};

const CAR: u32 = 0x4005;
const TEAM: u32 = 0x4005;
const SLOTS: &str = "my_team_career_26_SaveSlotGameModeComponent";
const CARS: &str = "entrants_system_entrants_system";

fn text(s: &str) -> Value {
    Value::Sstr(Text::new(s))
}

fn bag(entries: Vec<(&str, Value)>) -> Bag {
    let mut out = Bag::new();
    for (key, value) in entries {
        out.push(key, value);
    }
    out
}

fn list(items: Vec<Bag>) -> Value {
    let mut out = List::new();
    out.items = items.into_iter().map(Value::Bag).collect();
    Value::List(out)
}

fn slots(careers: &[(&str, u32, u32)]) -> Bag {
    let slots = careers
        .iter()
        .map(|(name, car, team)| {
            bag(vec![
                ("name", text(name)),
                ("info_date", Value::U64(100)),
                ("info_vehicle", Value::U32(*car)),
                ("info_team", Value::U32(*team)),
            ])
        })
        .collect();
    bag(vec![("data", Value::Bag(bag(vec![("slots", list(slots))])))])
}

fn entrants(cars: &[(u32, &str, &str)], teams: &[(u32, &str)]) -> Bag {
    let cars = cars
        .iter()
        .map(|(id, file, name)| {
            bag(vec![
                ("stat_id", Value::U32(*id)),
                ("file_name", text(file)),
                ("display_name", text(name)),
            ])
        })
        .collect();
    let teams = teams
        .iter()
        .map(|(id, name)| bag(vec![("stat_id", Value::U32(*id)), ("display_name", text(name))]))
        .collect();
    let table = |items| Value::Bag(bag(vec![("list", list(items))]));
    bag(vec![(
        "data",
        Value::Bag(bag(vec![("vehicles", table(cars)), ("teams", table(teams))])),
    )])
}

fn own_entrants() -> Bag {
    entrants(&[(CAR, "myteam_a", "Mine")], &[(TEAM, "Mine")])
}

fn needs() -> Vec<Needs> {
    careers_of(&slots(&[("Old", CAR, TEAM)])).unwrap()
}

#[test]
fn a_career_keeps_its_car_and_team_when_both_are_still_there() {
    let now = entrants_of(&own_entrants());
    assert!(lost(&needs(), &now, &now).is_empty());
}

#[test]
fn a_missing_or_taken_car_or_team_is_lost() {
    let then = entrants_of(&own_entrants());
    for now in [
        entrants(&[], &[(TEAM, "Mine")]),
        entrants(&[(CAR, "myteam_a", "Another")], &[(TEAM, "Mine")]),
        entrants(&[(CAR, "myteam_a", "Mine")], &[]),
        entrants(&[(CAR, "myteam_a", "Mine")], &[(TEAM, "Another")]),
    ] {
        assert_eq!(lost(&needs(), &then, &entrants_of(&now)), ["Old"]);
    }
}

#[test]
fn a_team_the_copy_never_listed_and_a_stock_team_say_nothing() {
    let then = entrants_of(&entrants(&[(CAR, "myteam_a", "Mine")], &[]));
    assert!(lost(&needs(), &then, &then).is_empty());
    let stock = careers_of(&slots(&[("Stock", 5, 7)])).unwrap();
    assert!(lost(&stock, &then, &Entrants::default()).is_empty());
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("swofty-team-check-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_save(at: &Location, containers: Vec<(&str, Bag)>) {
    let mut held = Bag::new();
    for (name, content) in containers {
        held.push(name, Value::Bag(content));
    }
    let save = bag(vec![("uid", Value::U64(1)), ("containers", Value::Bag(held))]);
    let root = bag(vec![("save_game", Value::Bag(save))]);
    let stream = encode(&root).unwrap();
    let sealed = crate::saves::codec::DecodedData {
        iv: [3u8; 16],
        header: crate::saves::codec::STREAM_HEADER,
        frame: Vec::new(),
        stream: Vec::new(),
    };
    std::fs::create_dir_all(&at.dir).unwrap();
    std::fs::write(at.data_file(), sealed.reseal(&stream, 3).unwrap()).unwrap();
}

fn generation(data: &Path, n: u64, containers: &[(&str, Bag)]) {
    let plain = Plain::of_source(data, "launcher-default");
    let dir = plain.generation_dir(n);
    std::fs::create_dir_all(dir.join("containers")).unwrap();
    let listed: Vec<serde_json::Value> = containers
        .iter()
        .map(|(name, content)| {
            let bytes = encode(content).unwrap();
            std::fs::write(dir.join("containers").join(format!("{}.bag", fnv(name))), &bytes).unwrap();
            serde_json::json!({
                "name": name, "fnv64": fnv(name), "bytes": bytes.len(), "sha256": "x",
                "registered": true, "source": "game"
            })
        })
        .collect();
    let manifest = serde_json::json!({
        "schema": 1, "generation": n, "event": "save", "written_at": n, "containers": listed
    });
    std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    std::fs::write(plain.root.join("CURRENT"), n.to_string()).unwrap();
}

#[test]
fn a_restore_is_checked_against_the_newest_entrants() {
    let data = scratch("restore");
    let modes = ["my_team_career_26".to_owned()];
    let check = |n| restore_check(&data, "launcher-default", n, &modes);
    generation(
        &data,
        1,
        &[(SLOTS, slots(&[("Old", CAR, TEAM)])), (CARS, own_entrants())],
    );
    assert_eq!(check(1), Verdict::Kept);
    generation(&data, 2, &[(SLOTS, slots(&[])), (CARS, entrants(&[], &[]))]);
    assert_eq!(check(1), Verdict::Lost(vec!["Old".to_owned()]));
    assert_eq!(check(9), Verdict::Unchecked);
    let driver = ["driver_career_26".to_owned()];
    assert_eq!(
        restore_check(&data, "launcher-default", 9, &driver),
        Verdict::Kept
    );
}

#[test]
fn a_copy_over_a_save_names_the_careers_it_would_strip() {
    let data = scratch("copy");
    let from = Location::of_source(&data, "launcher-other").unwrap();
    let to = Location::of_source(&data, "launcher-default").unwrap();
    assert_eq!(copy_check(&from, &to), Verdict::Kept);
    write_save(
        &to,
        vec![(SLOTS, slots(&[("Old", CAR, TEAM)])), (CARS, own_entrants())],
    );
    write_save(&from, vec![(CARS, entrants(&[], &[]))]);
    assert_eq!(copy_check(&from, &to), Verdict::Lost(vec!["Old".to_owned()]));
    write_save(&from, vec![(CARS, own_entrants())]);
    assert_eq!(copy_check(&from, &to), Verdict::Kept);
    std::fs::write(from.data_file(), b"not a save").unwrap();
    assert_eq!(copy_check(&from, &to), Verdict::Unchecked);
}

#[test]
fn a_whole_version_is_safer_only_when_it_still_holds_the_team() {
    let data = scratch("version");
    let modes = ["my_team_career_26".to_owned()];
    generation(
        &data,
        1,
        &[(SLOTS, slots(&[("Old", CAR, TEAM)])), (CARS, own_entrants())],
    );
    let save = Location::of_source(&data, "launcher-default").unwrap();
    let vault = Vault::open(&data, "launcher-default").unwrap();
    let version = |entrants: Bag, now: i64| {
        write_save(&save, vec![(CARS, entrants)]);
        let taken = vault.snapshot(&save, Meta::new(Reason::Manual), now).unwrap();
        taken.snapshot().unwrap().id.clone()
    };
    let kept = version(own_entrants(), 100);
    let stripped = version(entrants(&[], &[]), 200);
    let holds = |id: &str| version_holds(&data, "launcher-default", id, 1, &modes);
    assert!(holds(&kept));
    assert!(!holds(&stripped));
    assert!(!holds("no-such-version"));
}
