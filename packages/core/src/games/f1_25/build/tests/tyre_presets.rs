use super::*;
use crate::game_db::tyre_preset_ids::tests::{add, added, ops, stock};

#[test]
fn preset_ids_kept_by_an_earlier_build_are_given_up_and_a_removed_addon_leaves_no_gap() {
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-preset-ids-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    std::fs::write(dir.join(GVDB), stock().to_bytes()).unwrap();
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir,
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    for (id, rows) in [
        ("t.first", vec![add(1, "first_null", None)]),
        ("t.second", vec![add(1, "second_null", None)]),
    ] {
        let src = root.join("src").join(id);
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "{id}", "name": "{id}", "version": "1.0.0", "author": "t",
                     "compat": {{ "game": "f1_25" }}, "operations": {{ "database": ["db.json"] }} }}"#
            ),
        )
        .unwrap();
        std::fs::write(src.join("db.json"), ops(&rows)).unwrap();
        store.install_addon(&src).unwrap();
        store
            .update_profile("default", |p| p.set_enabled(id, true))
            .unwrap();
    }
    let kept = crate::row_ids::path(&store.root);
    let key = "t.first/tyres.mandatory_tyre_presets.TyresPerSessionPreset/first_null";
    std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
    std::fs::write(
        &kept,
        format!(r#"{{ "version": 2, "rows": {{ "{key}": {{ "id": 8, "from": "next" }} }} }}"#),
    )
    .unwrap();
    let presets =
        |built: &Built| added(&Gvdb::parse(&std::fs::read(&built.plan.data[GVDB]).unwrap()).unwrap());

    let both = build(&store, "default", &game).unwrap();
    assert_eq!(
        presets(&both),
        [("first_null".to_owned(), 14), ("second_null".to_owned(), 15)]
    );
    assert!(!std::fs::read_to_string(&kept).unwrap().contains(key));

    store
        .update_profile("default", |p| p.set_enabled("t.first", false))
        .unwrap();
    let one = build(&store, "default", &game).unwrap();
    assert_eq!(presets(&one), [("second_null".to_owned(), 14)]);
    std::fs::remove_dir_all(&root).ok();
}
