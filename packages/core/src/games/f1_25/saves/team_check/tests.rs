use super::*;
use crate::saves::bag::{List, Text, encode};
use crate::saves::plain::fixture::fnv;
use crate::saves::team_carry::{
    Fix, Refusal, State, broken, can_carry, carry, merge, read_back, recover_into_profile, recover_with,
    repair, restore_with_team,
};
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
                ("slot_guid", Value::U64(name.bytes().map(u64::from).sum())),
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
    // Writes follow faster than the file system's clock ticks, so each takes a time of its own.
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(at.data_file())
        .unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000 + n))
        .unwrap();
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
        "schema": 1, "generation": n, "event": "save", "written_at": 4_000_000_000u64 + n, "containers": listed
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
fn a_whole_version_is_safer_only_when_it_holds_the_career_with_its_car_and_team() {
    let data = scratch("version");
    let modes = ["my_team_career_26".to_owned()];
    generation(
        &data,
        1,
        &[(SLOTS, slots(&[("Old", CAR, TEAM)])), (CARS, own_entrants())],
    );
    let save = Location::of_source(&data, "launcher-default").unwrap();
    let vault = Vault::open(&data, "launcher-default").unwrap();
    let version = |careers: &[(&str, u32, u32)], entrants: Bag, now: i64| {
        write_save(&save, vec![(SLOTS, slots(careers)), (CARS, entrants)]);
        let taken = vault.snapshot(&save, Meta::new(Reason::Manual), now).unwrap();
        taken.snapshot().unwrap().id.clone()
    };
    let safer = |at| safer_version(&data, "launcher-default", 1, &modes, at).unwrap();
    let without_career = version(&[], own_entrants(), 100);
    assert_eq!(safer(100), (without_career, 100, false));
    let without_team = version(&[("Old", CAR, TEAM)], entrants(&[], &[]), 200);
    assert_eq!(safer(200), (without_team, 200, false));
    let kept = version(&[("Old", CAR, TEAM)], own_entrants(), 50);
    assert_eq!(safer(200), (kept, 50, true));
}

fn scene(name: &str, current: Bag) -> (std::path::PathBuf, Location) {
    let data = scratch(name);
    let careers = slots(&[("Old", CAR, TEAM)]);
    generation(&data, 1, &[(SLOTS, careers.clone()), (CARS, own_entrants())]);
    generation(&data, 2, &[(SLOTS, careers.clone()), (CARS, current.clone())]);
    let save = Location::of_source(&data, "launcher-default").unwrap();
    write_save(&save, vec![(SLOTS, careers), (CARS, current)]);
    (data, save)
}

fn newer() -> Bag {
    entrants(&[(0x4006, "myteam_b", "Newer")], &[(0x4006, "Newer")])
}

#[test]
fn a_merge_adds_only_what_is_missing_and_changes_nothing_there() {
    let merged = merge(&newer(), &own_entrants(), &needs()).unwrap().unwrap();
    let both = entrants(
        &[(0x4006, "myteam_b", "Newer"), (CAR, "myteam_a", "Mine")],
        &[(0x4006, "Newer"), (TEAM, "Mine")],
    );
    assert_eq!(merged, both);
    assert!(read_back(&newer(), &merged).is_some());
    assert_eq!(merge(&both, &own_entrants(), &needs()), Ok(None));
}

#[test]
fn a_merge_refuses_a_taken_number_and_an_entry_no_side_has() {
    let taken = entrants(&[(CAR, "myteam_b", "Newer")], &[(TEAM, "Newer")]);
    assert_eq!(merge(&taken, &own_entrants(), &needs()), Err(Refusal::Taken));
    let empty = entrants(&[], &[]);
    assert_eq!(merge(&empty, &empty, &needs()), Err(Refusal::Missing));
}

#[test]
fn bytes_that_changed_an_entry_do_not_read_back() {
    let renamed = entrants(&[(0x4006, "myteam_b", "Renamed")], &[(0x4006, "Newer")]);
    assert!(read_back(&newer(), &renamed).is_none());
}

#[test]
fn carrying_keeps_the_save_first_and_writes_nothing_when_the_number_is_taken() {
    let (data, _) = scene("carry", newer());
    let plain = Plain::of_source(&data, "launcher-default");
    let request = carry(&data, "launcher-default", &needs(), &own_entrants(), 10).unwrap();
    assert_eq!(request.unwrap().generation, 3);
    assert!(plain.pending().is_empty());
    let kept = Vault::open(&data, "launcher-default").unwrap().list().unwrap();
    assert_eq!(kept.len(), 1);

    let (data, _) = scene(
        "taken",
        entrants(&[(CAR, "myteam_b", "Newer")], &[(TEAM, "Newer")]),
    );
    let plain = Plain::of_source(&data, "launcher-default");
    assert!(carry(&data, "launcher-default", &needs(), &own_entrants(), 10).is_err());
    assert_eq!(plain.newest().unwrap().generation, 2);
    assert!(plain.pending().is_empty());
}

const GM: &str = "gm_my_team_career_26";

/// [`scene`] with both halves of the mode in each generation, as a restore takes them.
fn whole(name: &str, current: Bag) -> std::path::PathBuf {
    let data = scratch(name);
    let careers = slots(&[("Old", CAR, TEAM)]);
    for (n, entrants) in [(1, own_entrants()), (2, current.clone())] {
        let containers = [(GM, Bag::new()), (SLOTS, careers.clone()), (CARS, entrants)];
        generation(&data, n, &containers);
    }
    let save = Location::of_source(&data, "launcher-default").unwrap();
    write_save(&save, vec![(SLOTS, careers), (CARS, current)]);
    data
}

#[test]
fn a_restore_with_the_team_asks_for_both_halves_and_the_entrants_at_once() {
    let modes = ["my_team_career_26".to_owned()];
    let data = whole("whole", newer());
    let plain = Plain::of_source(&data, "launcher-default");
    assert!(can_carry(&data, "launcher-default", 1, &modes));
    restore_with_team(&data, "launcher-default", 1, &modes, 10).unwrap();
    let mut asked: Vec<(String, u64, bool)> = plain
        .pending()
        .into_iter()
        .map(|r| (r.container, r.generation, r.base_sha256.is_some()))
        .collect();
    asked.sort();
    let want = [(CARS, 3, true), (GM, 1, false), (SLOTS, 1, false)];
    assert_eq!(asked, want.map(|(c, n, based)| (c.to_owned(), n, based)));
    assert_eq!(
        Vault::open(&data, "launcher-default")
            .unwrap()
            .list()
            .unwrap()
            .len(),
        1
    );

    let data = whole(
        "whole-taken",
        entrants(&[(CAR, "myteam_b", "Newer")], &[(TEAM, "Newer")]),
    );
    let plain = Plain::of_source(&data, "launcher-default");
    assert!(!can_carry(&data, "launcher-default", 1, &modes));
    assert!(restore_with_team(&data, "launcher-default", 1, &modes, 10).is_err());
    assert!(plain.pending().is_empty());
    assert_eq!(plain.newest().unwrap().generation, 2);
}

#[test]
fn a_repair_asks_for_the_entrants_only() {
    let data = whole("repair", newer());
    let guid = needs()[0].guid.unwrap();
    repair(&data, "launcher-default", guid, &State::Generation(1), 10).unwrap();
    let pending = Plain::of_source(&data, "launcher-default").pending();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].container, CARS);
}

/// A save of two files kept as a version, after which the save changed.
fn versioned(name: &str) -> (std::path::PathBuf, Location, String, Vec<u8>) {
    let data = scratch(name);
    let save = Location::of_source(&data, "launcher-default").unwrap();
    write_save(
        &save,
        vec![(SLOTS, slots(&[("Old", CAR, TEAM)])), (CARS, own_entrants())],
    );
    std::fs::write(save.path_of("profile/QKRHMYXE").unwrap(), b"settings").unwrap();
    let held = std::fs::read(save.data_file()).unwrap();
    let vault = Vault::open(&data, "launcher-default").unwrap();
    let taken = vault.snapshot(&save, Meta::new(Reason::Manual), 100).unwrap();
    let id = taken.snapshot().unwrap().id.clone();
    write_save(&save, vec![(CARS, newer())]);
    (data, save, id, held)
}

fn profiles(data: &Path) -> Vec<String> {
    crate::store::Store::new(data.to_path_buf())
        .profile_names()
        .unwrap()
}

fn no_trace(data: &Path) {
    assert!(!profiles(data).iter().any(|p| p.contains("recovered")));
    let left: Vec<String> = std::fs::read_dir(crate::saves::launcher::root(data))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("recovered"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_recovered_profile_gets_the_whole_version_and_the_old_save_stays() {
    let (data, save, id, held) = versioned("recover");
    let now = std::fs::read(save.data_file()).unwrap();
    let name = recover_into_profile(&data, "launcher-default", &id, 200).unwrap();
    assert_eq!(name, "default-recovered");
    assert!(profiles(&data).contains(&name));
    let new = crate::saves::launcher::location(&data, &name);
    assert_eq!(std::fs::read(new.data_file()).unwrap(), held);
    let settings = new.path_of("profile/QKRHMYXE").unwrap();
    assert_eq!(std::fs::read(settings).unwrap(), b"settings");
    assert_eq!(std::fs::read(save.data_file()).unwrap(), now);
}

#[test]
fn a_recovery_that_stops_part_way_leaves_no_profile_and_no_save() {
    let (data, _, id, _) = versioned("recover-stops");
    let files = std::cell::Cell::new(0);
    let second_fails = |from: &Path, to: &Path| {
        files.set(files.get() + 1);
        match files.get() {
            1 => std::fs::copy(from, to),
            _ => Err(std::io::Error::other("stopped")),
        }
    };
    assert!(recover_with(&data, "launcher-default", &id, 200, &second_fails).is_err());
    assert_eq!(files.get(), 2);
    no_trace(&data);
}

#[test]
fn a_recovery_on_a_full_disk_leaves_no_profile_and_no_save() {
    let (data, _, id, _) = versioned("recover-full");
    let full = |_: &Path, to: &Path| {
        std::fs::write(to, b"par")?;
        Err(std::io::Error::from(std::io::ErrorKind::StorageFull))
    };
    assert!(recover_with(&data, "launcher-default", &id, 200, &full).is_err());
    no_trace(&data);
}

#[test]
fn a_version_that_holds_only_a_steam_leftover_is_not_recovered() {
    let (data, _, id, _) = versioned("recover-leftover");
    let vault = Vault::open(&data, "launcher-default").unwrap();
    let mut version = vault.find(&id).unwrap();
    version.files.truncate(1);
    version.files[0].name = "profile/NXDSMWW.BWW.stmp".into();
    let manifest = vault.dir.join("snapshots").join(format!("{id}.json"));
    crate::write_json(&manifest, &version).unwrap();
    assert!(recover_into_profile(&data, "launcher-default", &id, 200).is_err());
    no_trace(&data);
}

#[test]
fn a_recovery_takes_the_next_name_when_one_is_taken() {
    let (data, _, id, _) = versioned("recover-taken");
    crate::store::Store::new(data.clone())
        .create_profile("Default-Recovered", None)
        .unwrap();
    let left = crate::saves::launcher::root(&data).join("default-recovered-2");
    std::fs::create_dir_all(left).unwrap();
    let name = recover_into_profile(&data, "launcher-default", &id, 200).unwrap();
    assert_eq!(name, "default-recovered-3");
}

#[test]
fn a_save_is_read_again_only_when_its_file_changes() {
    let data = scratch("cache");
    let save = Location::of_source(&data, "launcher-default").unwrap();
    write_save(&save, vec![(CARS, own_entrants())]);
    let path = save.data_file();
    let stamp = std::fs::metadata(&path).unwrap().modified().unwrap();
    let size = std::fs::metadata(&path).unwrap().len() as usize;
    let rewrite = |bytes: usize| {
        std::fs::write(&path, vec![0u8; bytes]).unwrap();
        let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(stamp).unwrap();
    };
    assert!(save_parts(&path).is_some());
    rewrite(size);
    assert!(save_parts(&path).is_some());
    rewrite(size + 1);
    assert!(save_parts(&path).is_none());
}

#[test]
fn a_shared_number_with_another_name_gets_no_row() {
    let data = scratch("renamed");
    let careers = slots(&[("Old", CAR, TEAM), ("Copy", CAR, TEAM)]);
    generation(&data, 1, &[(SLOTS, careers.clone()), (CARS, own_entrants())]);
    let save = Location::of_source(&data, "launcher-default").unwrap();
    let renamed = entrants(&[(CAR, "myteam_a", "Renamed")], &[(TEAM, "Renamed")]);
    write_save(&save, vec![(SLOTS, careers), (CARS, renamed)]);
    assert!(broken(&data, "launcher-default", true).is_empty());
}

#[test]
fn a_broken_career_is_repaired_only_when_allowed_and_else_goes_to_a_new_profile() {
    let (data, save) = scene("broken", newer());
    let vault = Vault::open(&data, "launcher-default").unwrap();
    let careers = slots(&[("Old", CAR, TEAM)]);
    write_save(&save, vec![(SLOTS, careers.clone()), (CARS, own_entrants())]);
    assert!(broken(&data, "launcher-default", true).is_empty());
    let taken_at = vault.snapshot(&save, Meta::new(Reason::Manual), 100).unwrap();
    let version = taken_at.snapshot().unwrap().id.clone();
    write_save(&save, vec![(SLOTS, careers), (CARS, newer())]);
    let fix = |carry| broken(&data, "launcher-default", carry)[0].fix.clone();
    assert!(matches!(
        fix(true),
        Some(Fix::Repair {
            from: State::Generation(1),
            ..
        })
    ));
    assert_eq!(fix(false), Some(Fix::Profile { version, at: 100 }));
}

#[test]
fn a_change_that_never_reached_the_game_can_be_asked_for_again() {
    let (data, _) = scene("again", newer());
    for (at, generation) in [(10, 3), (20, 4)] {
        let request = carry(&data, "launcher-default", &needs(), &own_entrants(), at).unwrap();
        assert_eq!(request.unwrap().generation, generation);
    }
}

#[test]
fn a_career_no_copy_ever_held_whole_is_not_called_broken() {
    let data = scratch("never");
    let save = Location::of_source(&data, "launcher-default").unwrap();
    write_save(
        &save,
        vec![(SLOTS, slots(&[("Old", CAR, TEAM)])), (CARS, newer())],
    );
    assert!(broken(&data, "launcher-default", true).is_empty());
}

#[test]
fn a_recovery_whose_add_on_storage_step_fails_leaves_no_profile_and_no_save() {
    let (data, _, id, _) = versioned("recover-storage");
    let record = data
        .join(crate::addons::storage::PROFILES_DIR)
        .join(".created.json");
    std::fs::create_dir_all(record).unwrap();
    assert!(recover_into_profile(&data, "launcher-default", &id, 200).is_err());
    no_trace(&data);
    assert!(profiles(&data).contains(&"default".to_owned()));
}

#[test]
fn a_read_that_failed_is_tried_again() {
    let data = scratch("failed-read");
    let path = data.join("file");
    std::fs::write(&path, b"x").unwrap();
    assert!(cached(&path, || None).is_none());
    let parts = SaveParts {
        careers: None,
        entrants: None,
    };
    assert!(cached(&path, || Some(parts)).is_some());
}
