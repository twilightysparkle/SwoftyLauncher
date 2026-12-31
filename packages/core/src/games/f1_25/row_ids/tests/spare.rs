use super::super::spare::PACKAGE_TABLE;
use super::*;

use crate::stdlib::careers::addons_in_use;

fn data(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("swofty-spare-{}-{name}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    for (file, text) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

fn rows(entries: &[(&str, i64)]) -> String {
    let rows: serde_json::Map<String, serde_json::Value> = entries
        .iter()
        .map(|(addon, id)| {
            (
                format!("{addon}/{PACKAGE_TABLE}/row{id}"),
                serde_json::json!({ "id": id, "from": "next" }),
            )
        })
        .collect();
    serde_json::json!({ "version": 2, "rows": rows }).to_string()
}

fn set(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn ids_of_add_ons_not_installed_are_given_away_before_those_of_add_ons_that_are_off() {
    let file = rows(&[
        ("off", 182),
        ("off", 183),
        ("on", 184),
        ("used", 185),
        ("gone", 188),
        ("gone", 189),
    ]);
    let dir = data("order", &[("registry/row-ids.json", &file)]);
    let (mut store, _) = Store::load(&dir, None, "default", None);
    store.building(["on".to_owned()]);
    assert_eq!(
        store.spare_package_ids(&set(&["off", "on", "used"]), &set(&["used"])),
        [188, 189, 182, 183]
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_package_row_takes_back_the_id_it_lent_to_a_record() {
    let file = rows(&[("off", 182)]);
    let ids = r#"{"ids":{"vehicle.package":{"x/borrower":{"id":182},"x/own":{"id":200}}}}"#;
    let dir = data(
        "return",
        &[("registry/row-ids.json", &file), ("registry/ids.json", ids)],
    );
    let (store, _) = Store::load(&dir, None, "default", None);
    assert_eq!(store.get(&format!("off/{PACKAGE_TABLE}/row182")), Some(182));
    let pinned = &store.pinned[PACKAGE_TABLE];
    assert!(!pinned.contains_key(&182), "{pinned:?}");
    assert!(pinned.contains_key(&200), "{pinned:?}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_index_that_does_not_read_leaves_every_add_on_in_use() {
    let index = r#"{"careers":[
        {"career":"a","profile":"default","addons":[{"id":"mine"},{"id":"seen","why":"database rows in the save"}]},
        {"career":"b","profile":"other","addons":[{"id":"theirs"}]},
        {"career":"c","addons":[{"id":"unstamped"}]},
        {"career":"d","profile":"default","status":"deleted","addons":[{"id":"deleted"}]}
    ]}"#;
    let dir = data("careers", &[("careers/index.json", index)]);
    assert_eq!(addons_in_use(&dir, "default"), Some(set(&["mine", "unstamped"])));
    std::fs::write(dir.join("careers/index.json"), "{").unwrap();
    assert_eq!(addons_in_use(&dir, "default"), None);
    for wrong in [
        "{}",
        r#"{"careers":3}"#,
        r#"{"careers":["a"]}"#,
        r#"{"careers":[{"addons":[]}]}"#,
        r#"{"careers":[{"career":"a","addons":"mine"}]}"#,
        "7",
    ] {
        std::fs::write(dir.join("careers/index.json"), wrong).unwrap();
        assert_eq!(addons_in_use(&dir, "default"), None, "{wrong}");
    }
    std::fs::remove_file(dir.join("careers/index.json")).unwrap();
    assert_eq!(addons_in_use(&dir, "default"), Some(set(&[])));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_build_writes_the_ids_for_the_core_unless_a_room_lends_its_own() {
    let dir = data("build", &[("registry/row-ids.json", &rows(&[("off", 182)]))]);
    let (store, _) = Store::load(&dir, None, "default", None);
    let installed = Some(set(&["off"]));
    assert!(
        store
            .spare_ids_for_build(&dir, "default", installed.clone(), true)
            .is_empty()
    );
    assert!(store.spare_ids_for_build(&dir, "default", None, false).is_empty());
    let ids = store.spare_ids_for_build(&dir, "default", installed, false);
    assert_eq!(ids, [182]);
    let overlay = dir.join("overlay");
    assert_eq!(write_spare_ids(&overlay, &[]).unwrap(), None);
    let (rel, file) = write_spare_ids(&overlay, &ids).unwrap().unwrap();
    assert!(rel.ends_with("/spare_ids.json"), "{rel}");
    let written: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(written, serde_json::json!({ "vehicle.package": [182] }));
    std::fs::remove_dir_all(&dir).ok();
}
