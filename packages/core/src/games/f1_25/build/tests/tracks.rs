use super::*;

pub(super) fn record_track_game(root: &Path) -> Game {
    use swofty_formats::gvdb::Record;
    let dir = root.join("game");
    std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    for s in &SLOTS[..4] {
        let slot = dir.join(slot_file(s));
        std::fs::create_dir_all(slot.parent().unwrap()).unwrap();
        std::fs::write(&slot, archive(&["eaid://ui_package/slot.uil"], 0)).unwrap();
    }
    let res = "tracks.track_resource.TrackResource_0";
    let set = "track_data.game_setup.TrackDataSet_0";
    let layer = "track_data.track_layers.TrackLayer_0";
    let records = vec![
        Record::new("tracks._Track_instancecount_", 0, "2"),
        Record::new("tracks.Track_0._metadata_", 2, "melbourne"),
        Record::new("tracks.Track_0.statId", 0, "5"),
        Record::new("tracks.Track_0.track_resource", 2, "2019"),
        Record::new("tracks.Track_0._TrackVideo_instancecount_", 0, "1"),
        Record::new("tracks.Track_0.TrackVideo_0.value", 2, "track_map/melbourne.bk2"),
        Record::new("tracks.Track_0.length_metres", 0, "5278"),
        Record::new("tracks.Track_0.fuel_burn_per_lap", 1, "2.0"),
        Record::new("tracks.Track_1._metadata_", 2, "sochi"),
        Record::new("tracks.Track_1.statId", 0, "9"),
        Record::new("tracks.Track_1.track_resource", 2, "2019"),
        Record::new("tracks.track_resource._TrackResource_instancecount_", 0, "1"),
        Record::new(&format!("{res}._metadata_"), 2, "2019"),
        Record::new(&format!("{res}.iblAssetGroupsRoot"), 2, "probes/"),
        Record::new(&format!("{res}.iblKey"), 2, "key_2019.assetgroup"),
        Record::new("track_data.game_setup._TrackDataSet_instancecount_", 0, "1"),
        Record::new(&format!("{set}._metadata_"), 2, "f1"),
        Record::new(&format!("{set}._TrackData_instancecount_"), 0, "1"),
        Record::new(&format!("{set}.TrackData_0._metadata_"), 2, "melbourne"),
        Record::new(&format!("{set}.TrackData_0.track"), 2, "melbourne"),
        Record::new("track_data.track_layers._TrackLayer_instancecount_", 0, "1"),
        Record::new(&format!("{layer}._metadata_"), 2, "f1_26"),
        Record::new(&format!("{layer}.game_setup_modes"), 2, "f1_26"),
        Record::new(&format!("{layer}.is_invalid"), 2, "False"),
        Record::new(&format!("{layer}.seasons"), 2, "season_2026"),
        Record::new(&format!("{layer}.weekend_formats"), 2, "default"),
        Record::new(
            &format!("{layer}.worldEri"),
            2,
            "eaid://environment_package/tracks/[FILENAME]/wep/[FILENAME]_f1_26.wep",
        ),
    ];
    std::fs::write(dir.join(GVDB), Gvdb::new(records).to_bytes()).unwrap();
    Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir: dir.clone(),
        user_reg: None,
    }
}

#[test]
fn a_track_record_places_the_files_only_and_the_build_writes_the_track_files() {
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-trackrecord-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = record_track_game(&root);
    let store = Store::new(root.join("data"));
    let install = |id: &str, code: &str, name: &str, ops: bool, record: Option<&str>| {
        let src = root.join("src").join(id);
        std::fs::create_dir_all(src.join("track")).unwrap();
        let operations = match ops {
            true => r#"{ "assets": ["ops.json"] }"#,
            false => "{}",
        };
        std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "{id}", "name": "{name}", "version": "1.0.0", "author": "t",
                     "compat": {{ "game": "f1_25" }}, "operations": {operations} }}"#
            ),
        )
        .unwrap();
        if ops {
            std::fs::write(
                src.join("ops.json"),
                r#"{ "schema_version": 1, "ops": [{"op":"track.add","source":"track"}] }"#,
            )
            .unwrap();
            std::fs::write(
                src.join("track/manifest.json"),
                format!(
                    r#"{{ "track_code": "{code}", "track_name": "{name}", "erp": "{code}.erp",
                         "activation": {{ "copy_from_track": "melbourne", "copy_slot": "melbourne" }} }}"#
                ),
            )
            .unwrap();
        }
        if let Some(record) = record {
            std::fs::create_dir_all(src.join("registry")).unwrap();
            std::fs::write(src.join("registry/track.json"), record).unwrap();
        }
        let world = format!("eaid://environment_package/tracks/{code}/wep/{code}_common.wep");
        std::fs::write(
            src.join(format!("track/{code}.erp")),
            archive_of("WEP", &[&world], 0),
        )
        .unwrap();
        store.install_addon(&src).unwrap();
        store
            .update_profile("default", |p| p.set_enabled(id, true))
            .unwrap();
    };
    install("mod.okayama", "okayama", "Okayama", true, None);
    install("mod.sochi", "sochi", "Sochi Autodrom", true, None);
    install(
        "mod.testring",
        "testring",
        "Test Ring",
        true,
        Some(
            r#"{ "track": { "testring": { "code": "testring", "base": "game/melbourne", "files": "track/",
                                            "provides": ["venue/sepang"] } } }"#,
        ),
    );
    install(
        "mod.ring2",
        "ring2",
        "Ring Two",
        false,
        Some(
            r#"{ "track": { "ring2": { "code": "ring2", "name": "Ring Two", "base": "game/melbourne",
                                         "files": "track/" } } }"#,
        ),
    );

    let built = build(&store, "default", &game).unwrap();
    for code in ["testring", "ring2"] {
        let line = format!("{code}: files only; its track record adds its rows in game");
        assert!(built.lines.contains(&line), "{:?}", built.lines);
    }
    let out = Gvdb::parse(&std::fs::read(&built.plan.data[GVDB]).unwrap()).unwrap();
    assert_eq!(out.get_text("tracks._Track_instancecount_").as_deref(), Some("3"));
    let labels: Vec<String> = (0..3)
        .filter_map(|i| out.get_text(&format!("tracks.Track_{i}._metadata_")))
        .collect();
    assert_eq!(labels, ["melbourne", "sochi", "okayama"]);
    let placed: Vec<&String> = built
        .plan
        .data
        .keys()
        .filter(|k| k.contains("invitational_image"))
        .collect();
    assert_eq!(placed.len(), 4, "{placed:?}");

    let older: crate::tracks::OlderTracks = crate::read_json(&crate::stdlib::reports::path(
        &store.root,
        crate::tracks::OLDER_FILE,
    ))
    .unwrap();
    assert_eq!(older.profile, "default");
    let entry = |code: &str| {
        let t = older.tracks.iter().find(|t| t.code == code).unwrap();
        (t.addon.as_str(), t.slot.as_deref(), t.stat_id, t.venue.as_deref())
    };
    assert_eq!(older.tracks.len(), 2, "{:?}", older.tracks);
    assert_eq!(
        entry("okayama"),
        ("mod.okayama", None, Some(10), Some("venue/okayama"))
    );
    assert_eq!(
        entry("sochi"),
        ("mod.sochi", Some("game/sochi"), Some(9), Some("venue/sochi"))
    );
    let facts = crate::activation::facts::read(&store.root).unwrap();
    assert_eq!((facts.profile.as_str(), facts.layers.len()), ("default", 1));
    assert_eq!(facts.layers[0].world, "f1_26");
    let mut codes: Vec<&String> = facts.tracks.keys().collect();
    codes.sort();
    assert_eq!(codes, ["okayama", "ring2", "sochi", "testring"]);
    let written = std::fs::metadata(crate::activation::facts::path(&store.root))
        .unwrap()
        .modified()
        .unwrap();
    let again = build(&store, "default", &game).unwrap();
    assert_eq!(again.buildhash, built.buildhash);
    let kept = std::fs::metadata(crate::activation::facts::path(&store.root))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(
        kept, written,
        "a reused build with the same inputs keeps the facts file"
    );
    std::fs::remove_dir_all(&root).ok();
}

/// A game with one stock track, whose database already has a row for the test ring with the stat id `there`, and one
/// for a track of no addon with 60, if that is some, and a store whose default profile has the addon that adds the
/// test ring.
fn test_ring(root: &Path, there: Option<i64>) -> (Game, Store) {
    use swofty_formats::gvdb::Record;
    std::fs::remove_dir_all(root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    let slot = dir.join(slot_file(SLOTS[0]));
    std::fs::create_dir_all(slot.parent().unwrap()).unwrap();
    std::fs::write(&slot, archive(&["eaid://ui_package/slot.uil"], 0)).unwrap();
    let res = "tracks.track_resource.TrackResource_0";
    let set = "track_data.game_setup.TrackDataSet_0";
    let mut records = vec![
        Record::new(
            "tracks._Track_instancecount_",
            0,
            if there.is_some() { "3" } else { "1" },
        ),
        Record::new("tracks.Track_0._metadata_", 2, "melbourne"),
        Record::new("tracks.Track_0.statId", 0, "5"),
        Record::new("tracks.Track_0.track_resource", 2, "2019"),
        Record::new("tracks.track_resource._TrackResource_instancecount_", 0, "1"),
        Record::new(&format!("{res}._metadata_"), 2, "2019"),
        Record::new(&format!("{res}.iblAssetGroupsRoot"), 2, "probes/"),
        Record::new(&format!("{res}.iblKey"), 2, "key_2019.assetgroup"),
        Record::new("track_data.game_setup._TrackDataSet_instancecount_", 0, "1"),
        Record::new(&format!("{set}._metadata_"), 2, "f1"),
        Record::new(&format!("{set}._TrackData_instancecount_"), 0, "1"),
        Record::new(&format!("{set}.TrackData_0._metadata_"), 2, "melbourne"),
        Record::new(&format!("{set}.TrackData_0.track"), 2, "melbourne"),
    ];
    if let Some(id) = there {
        records.extend([
            Record::new("tracks.Track_1._metadata_", 2, "testring"),
            Record::new("tracks.Track_1.statId", 0, id.to_string()),
            Record::new("tracks.Track_1.track_resource", 2, "2019"),
            Record::new("tracks.Track_2._metadata_", 2, "leftover"),
            Record::new("tracks.Track_2.statId", 0, "60"),
            Record::new("tracks.Track_2.track_resource", 2, "2019"),
        ]);
    }
    std::fs::write(dir.join(GVDB), Gvdb::new(records).to_bytes()).unwrap();
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir: dir.clone(),
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let src = root.join("src").join("mod.testring");
    std::fs::create_dir_all(src.join("track")).unwrap();
    std::fs::write(
        src.join("swofty.json"),
        r#"{ "schema_version": 1, "id": "mod.testring", "name": "Test Ring", "version": "1.0.0", "author": "t",
             "compat": { "game": "f1_25" }, "operations": { "assets": ["ops.json"] } }"#,
    )
    .unwrap();
    std::fs::write(
        src.join("ops.json"),
        r#"{ "schema_version": 1, "ops": [{"op":"track.add","source":"track"}] }"#,
    )
    .unwrap();
    std::fs::write(
        src.join("track/manifest.json"),
        r#"{ "track_code": "testring", "track_name": "Test Ring", "erp": "testring.erp",
             "activation": { "copy_from_track": "melbourne", "copy_slot": "melbourne" } }"#,
    )
    .unwrap();
    let world = "eaid://environment_package/tracks/testring/wep/testring_common.wep";
    std::fs::write(src.join("track/testring.erp"), archive_of("WEP", &[world], 0)).unwrap();
    store.install_addon(&src).unwrap();
    store
        .update_profile("default", |p| p.set_enabled("mod.testring", true))
        .unwrap();
    (game, store)
}

fn test_ring_id(b: &Built) -> String {
    let db = Gvdb::parse(&std::fs::read(&b.plan.data[GVDB]).unwrap()).unwrap();
    db.get_text("tracks.Track_1.statId").unwrap()
}

#[test]
fn a_track_rows_stat_id_is_an_added_row_id_and_a_lent_one_is_the_one_the_build_gives() {
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-tracklent-{}", std::process::id()));
    let (game, store) = test_ring(&root, None);
    let row = crate::row_ids::track_row("testring");

    let own = build(&store, "default", &game).unwrap();
    assert_eq!(test_ring_id(&own), "6");
    assert_eq!(own.row_ids["mod.testring"][&row], 6, "{:?}", own.row_ids);
    let outputs: BTreeMap<String, BTreeMap<String, fingerprint::Output>> =
        crate::read_json(&store.root.join(fingerprint::OUTPUTS_FILE)).unwrap();
    assert_eq!(outputs["default"]["mod.testring"].row_ids[&row], 6);
    let kept = std::fs::read(crate::row_ids::path(&store.root)).unwrap();

    let host = crate::row_ids::Overrides {
        rows: BTreeMap::from([("mod.testring".to_owned(), BTreeMap::from([(row.clone(), 40)]))]),
        ..Default::default()
    };
    crate::row_ids::lend(Some(host));
    let lent = build(&store, "default", &game);
    crate::row_ids::lend(None);
    let lent = lent.unwrap();
    assert_eq!(test_ring_id(&lent), "40");
    assert_eq!(lent.row_ids["mod.testring"][&row], 40);
    assert_eq!(
        std::fs::read(crate::row_ids::path(&store.root)).unwrap(),
        kept,
        "row-ids.json keeps the player's own id"
    );
    let back = build(&store, "default", &game).unwrap();
    assert_eq!(test_ring_id(&back), "6");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_track_that_cant_take_the_hosts_id_refuses_a_careers_build_and_no_race_rooms() {
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-trackheld-{}", std::process::id()));
    let (game, store) = test_ring(&root, None);
    let career = crate::online::multiplayer::matching::CAREER_PROFILE;
    store.save_profile(&crate::profile::Profile::new(career)).unwrap();
    store
        .update_profile(career, |p| p.set_enabled("mod.testring", true))
        .unwrap();
    let row = crate::row_ids::track_row("testring");
    let as_guest = |profile: &str| {
        crate::row_ids::lend(Some(crate::row_ids::Overrides {
            rows: BTreeMap::from([("mod.testring".to_owned(), BTreeMap::from([(row.clone(), 5)]))]),
            ..Default::default()
        }));
        let built = build(&store, profile, &game);
        crate::row_ids::lend(None);
        built
    };
    let race = as_guest("default").unwrap();
    assert_eq!(test_ring_id(&race), "6", "Melbourne has 5");
    let refused = as_guest(career).err().unwrap().to_string();
    assert!(
        refused.contains("testring") && refused.contains("melbourne"),
        "{refused}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_track_row_the_game_already_has_is_told_and_takes_the_hosts_id_for_one_build() {
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-trackthere-{}", std::process::id()));
    let (game, store) = test_ring(&root, Some(43));
    let shipped = std::fs::read(game.dir.join(GVDB)).unwrap();
    let row = crate::row_ids::track_row("testring");
    let in_room = |id: i64, career: bool| {
        crate::row_ids::lend(Some(crate::row_ids::Overrides {
            rows: BTreeMap::from([("mod.testring".to_owned(), BTreeMap::from([(row.clone(), id)]))]),
            career,
            ..Default::default()
        }));
        let built = build(&store, "default", &game);
        crate::row_ids::lend(None);
        built
    };
    let own = |when: &str| {
        let b = build(&store, "default", &game).unwrap();
        assert_eq!(test_ring_id(&b), "43", "{when}");
        assert_eq!(b.game_rows["mod.testring"][&row], 43, "{when}");
        assert!(!b.row_ids.contains_key("mod.testring"), "{when}");
        let outputs: BTreeMap<String, BTreeMap<String, fingerprint::Output>> =
            crate::read_json(&store.root.join(fingerprint::OUTPUTS_FILE)).unwrap();
        assert_eq!(outputs["default"]["mod.testring"].game_rows[&row], 43, "{when}");
        let kept = std::fs::read_to_string(crate::row_ids::path(&store.root)).unwrap_or_default();
        assert!(!kept.contains("testring"), "{when}: {kept}");
    };
    own("alone");

    let lent = in_room(70, false).unwrap();
    assert_eq!(test_ring_id(&lent), "70");
    assert_eq!(lent.game_rows["mod.testring"][&row], 70);
    own("after a room");

    // A guest of a co-op career builds the career's profile with the host's ids, lent like any room's.
    let career = crate::online::multiplayer::matching::CAREER_PROFILE;
    store.save_profile(&crate::profile::Profile::new(career)).unwrap();
    store
        .update_profile(career, |p| p.set_enabled("mod.testring", true))
        .unwrap();
    crate::row_ids::lend(Some(crate::row_ids::Overrides {
        rows: BTreeMap::from([("mod.testring".to_owned(), BTreeMap::from([(row.clone(), 71)]))]),
        ..Default::default()
    }));
    let guest = build(&store, career, &game);
    crate::row_ids::lend(None);
    assert_eq!(test_ring_id(&guest.unwrap()), "71");
    own("alone after a career as a guest: the solo saves' id");

    let leftover_id = |b: &Built| {
        let db = Gvdb::parse(&std::fs::read(&b.plan.data[GVDB]).unwrap()).unwrap();
        db.get_text("tracks.Track_2.statId").unwrap()
    };
    let off = |b: &Built| b.lines.iter().any(|l| l.contains("SWOFTY_TRACK_MOVES=1"));
    let kept = in_room(60, false).unwrap();
    assert_eq!(
        (test_ring_id(&kept), leftover_id(&kept)),
        ("43".into(), "60".into())
    );
    assert!(off(&kept), "{:?}", kept.lines);
    own("after a clash with the move off");

    crate::row_ids::move_game_tracks(true);
    let clash = in_room(60, false).unwrap();
    assert!(!off(&clash), "{:?}", clash.lines);
    assert_eq!(test_ring_id(&clash), "60");
    assert_eq!(leftover_id(&clash), "150", "the leftover had 60 and gives it up");
    assert_eq!(clash.game_rows["mod.testring"][&row], 60);
    assert!(
        clash
            .lines
            .iter()
            .any(|l| l.contains("testring") && l.contains("leftover")),
        "{:?}",
        clash.lines
    );
    own("after a clash");
    assert_eq!(leftover_id(&build(&store, "default", &game).unwrap()), "60");

    crate::row_ids::lend(Some(crate::row_ids::Overrides {
        rows: BTreeMap::from([("mod.testring".to_owned(), BTreeMap::from([(row.clone(), 60)]))]),
        ..Default::default()
    }));
    let in_career = build(&store, career, &game).unwrap();
    crate::row_ids::lend(None);
    assert_eq!(leftover_id(&in_career), "60", "a career's save may hold it");
    assert_eq!(test_ring_id(&in_career), "43");

    let host = in_room(70, true).unwrap();
    assert_eq!(test_ring_id(&host), "43", "a career's save may hold it");
    assert_eq!(host.game_rows["mod.testring"][&row], 43);
    assert_eq!(std::fs::read(game.dir.join(GVDB)).unwrap(), shipped);

    for id in [18, 255, 300] {
        let (game, store) = test_ring(&root, Some(id));
        let untold = build(&store, "default", &game).unwrap();
        assert_eq!(test_ring_id(&untold), id.to_string());
        assert!(!untold.game_rows.contains_key("mod.testring"), "{id}");
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn an_addons_track_gets_the_id_a_room_host_gives_it_from_a_track_of_the_game() {
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-trackaside-{}", std::process::id()));
    let (game, store) = test_ring(&root, Some(43));
    let mut db = Gvdb::parse(&std::fs::read(game.dir.join(GVDB)).unwrap()).unwrap();
    db.set("tracks.Track_1._metadata_", "hockenheim", None).unwrap();
    std::fs::write(game.dir.join(GVDB), db.to_bytes()).unwrap();
    let shipped = std::fs::read(game.dir.join(GVDB)).unwrap();
    let row = crate::row_ids::track_row("testring");
    let id = |b: &Built, i: usize| {
        let db = Gvdb::parse(&std::fs::read(&b.plan.data[GVDB]).unwrap()).unwrap();
        assert_eq!(
            db.get_text("tracks.Track_3._metadata_").as_deref(),
            Some("testring")
        );
        db.get_text(&format!("tracks.Track_{i}.statId")).unwrap()
    };
    let alone = build(&store, "default", &game).unwrap();
    assert_eq!((id(&alone, 1), id(&alone, 3)), ("43".into(), "61".into()));
    // A track that is off keeps 150, and the host's core adds one with 149.
    let path = crate::row_ids::path(&store.root);
    let mut ids: serde_json::Value = crate::read_json(&path).unwrap();
    ids["rows"][format!("mod.off/{}", crate::row_ids::track_row("off"))] =
        serde_json::json!({ "id": 150, "from": "next" });
    crate::write_json(&path, &ids).unwrap();
    let kept = std::fs::read(&path).unwrap();

    crate::row_ids::lend(Some(crate::row_ids::Overrides {
        rows: BTreeMap::from([("mod.testring".to_owned(), BTreeMap::from([(row.clone(), 43)]))]),
        registry: BTreeMap::from([(
            "mod.testring".to_owned(),
            BTreeMap::from([("track:mod.testring/record".to_owned(), 149)]),
        )]),
        ..Default::default()
    }));
    crate::row_ids::move_game_tracks(true);
    let in_room = build(&store, "default", &game);
    crate::row_ids::lend(None);
    let in_room = in_room.unwrap();
    assert_eq!((id(&in_room, 1), id(&in_room, 3)), ("148".into(), "43".into()));
    assert_eq!(in_room.row_ids["mod.testring"][&row], 43);

    let after = build(&store, "default", &game).unwrap();
    assert_eq!((id(&after, 1), id(&after, 3)), ("43".into(), "61".into()));
    assert_eq!(std::fs::read(game.dir.join(GVDB)).unwrap(), shipped);
    assert_eq!(std::fs::read(&path).unwrap(), kept);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn skips_removals_of_the_records_a_track_adds() {
    use swofty_formats::gvdb::Record;
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-trackremove-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    let slot = dir.join(slot_file(SLOTS[0]));
    std::fs::create_dir_all(slot.parent().unwrap()).unwrap();
    std::fs::write(&slot, archive(&["eaid://ui_package/slot.uil"], 0)).unwrap();
    let res = "tracks.track_resource.TrackResource_0";
    let set = "track_data.game_setup.TrackDataSet_0";
    let records = vec![
        Record::new("tracks._Track_instancecount_", 0, "1"),
        Record::new("tracks.Track_0._metadata_", 2, "melbourne"),
        Record::new("tracks.Track_0.statId", 0, "5"),
        Record::new("tracks.Track_0.track_resource", 2, "2019"),
        Record::new("tracks.track_resource._TrackResource_instancecount_", 0, "1"),
        Record::new(&format!("{res}._metadata_"), 2, "2019"),
        Record::new(&format!("{res}.iblAssetGroupsRoot"), 2, "probes/"),
        Record::new(&format!("{res}.iblKey"), 2, "key_2019.assetgroup"),
        Record::new("track_data.game_setup._TrackDataSet_instancecount_", 0, "1"),
        Record::new(&format!("{set}._metadata_"), 2, "f1"),
        Record::new(&format!("{set}._TrackData_instancecount_"), 0, "1"),
        Record::new(&format!("{set}.TrackData_0._metadata_"), 2, "melbourne"),
        Record::new(&format!("{set}.TrackData_0.track"), 2, "melbourne"),
        Record::new("stock.key_0", 0, "0"),
    ];
    std::fs::write(dir.join(GVDB), Gvdb::new(records).to_bytes()).unwrap();
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir: dir.clone(),
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let install = |id: &str, name: &str, ops: &str, track: bool| {
        let src = root.join("src").join(id);
        std::fs::create_dir_all(src.join("track")).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "{id}", "name": "{name}", "version": "1.0.0", "author": "t",
                     "compat": {{ "game": "f1_25" }}, "operations": {{ "assets": ["ops.json"] }} }}"#
            ),
        )
        .unwrap();
        std::fs::write(
            src.join("ops.json"),
            format!(r#"{{ "schema_version": 1, "ops": [{ops}] }}"#),
        )
        .unwrap();
        if track {
            std::fs::write(
                src.join("track/manifest.json"),
                r#"{ "track_code": "testring", "track_name": "Test Ring", "erp": "testring.erp",
                     "activation": { "copy_from_track": "melbourne", "copy_slot": "melbourne" } }"#,
            )
            .unwrap();
            let world = "eaid://environment_package/tracks/testring/wep/testring_common.wep";
            std::fs::write(src.join("track/testring.erp"), archive_of("WEP", &[world], 0)).unwrap();
        }
        store.install_addon(&src).unwrap();
        store
            .update_profile("default", |p| p.set_enabled(id, true))
            .unwrap();
    };
    let track_keys = [
        "tracks.Track_1._metadata_",
        "tracks.Track_1.statId",
        "tracks.track_resource.TrackResource_1.iblKey",
        &format!("{set}.TrackData_1.track"),
    ];
    let remove =
        |key: &str| format!(r#"{{"op":"db.remove-record","key":"{key}","allow_stock_removal":true}},"#);
    let mut ops: String = track_keys.iter().map(|k| remove(k)).collect();
    ops += &remove("stock.key_0");
    ops += r#"{"op":"db.put-record","key":"mod.key_0","type":0,"value":"3130"},"#;
    ops += r#"{"op":"db.remove-record","key":"mod.key_0"}"#;
    install("t.orlen", "Scuderia AlphaTauri ORLEN", &ops, false);
    install(
        "mod.testring",
        "Test Ring",
        r#"{"op":"track.add","source":"track"}"#,
        true,
    );

    let built = build(&store, "default", &game).unwrap();
    let cloned = "testring: testring: new track row cloned from melbourne".to_owned();
    assert!(built.lines.contains(&cloned), "{:?}", built.lines);
    let line = "Scuderia AlphaTauri ORLEN: 4 removal(s) of database records the tracks add skipped; \
                the game crashes when a record it reads is missing";
    assert_eq!(
        built
            .warnings
            .iter()
            .filter(|w| w.contains("removal(s)"))
            .collect::<Vec<_>>(),
        [line],
        "{:?}",
        built.warnings
    );
    let out = Gvdb::parse(&std::fs::read(&built.plan.data[GVDB]).unwrap()).unwrap();
    for key in track_keys {
        assert!(out.get(key).is_some(), "{key}");
    }
    assert_eq!(out.get_text("tracks._Track_instancecount_").as_deref(), Some("2"));
    assert!(out.get("stock.key_0").is_none());
    assert!(out.get("mod.key_0").is_none());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn an_added_track_gets_the_stock_ai_data_and_difficulties_of_a_seasons_own_ai_folder() {
    use swofty_formats::gvdb::Record;
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-ownai-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    let slot = dir.join(slot_file(SLOTS[0]));
    std::fs::create_dir_all(slot.parent().unwrap()).unwrap();
    std::fs::write(&slot, archive(&["eaid://ui_package/slot.uil"], 0)).unwrap();
    let res = "tracks.track_resource.TrackResource_0";
    let set = "track_data.game_setup.TrackDataSet_0";
    let packages = "entrants.vehicles.vehicle_packages";
    let difficulty = |row: usize, folder: &str, field: &str| {
        format!("tracks.Track_{row}.ai_track_difficulties.{folder}.{field}")
    };
    let records = vec![
        Record::new("tracks._Track_instancecount_", 0, "1"),
        Record::new("tracks.Track_0._metadata_", 2, "melbourne"),
        Record::new("tracks.Track_0.statId", 0, "5"),
        Record::new("tracks.Track_0.track_resource", 2, "2019"),
        Record::new(&difficulty(0, "f1_2025_vehicle_package", "time"), 8, "90.5,89.5"),
        Record::new(
            &difficulty(0, "f1_2025_vehicle_package", "max_slider_position"),
            0,
            "110",
        ),
        Record::new("tracks.track_resource._TrackResource_instancecount_", 0, "1"),
        Record::new(&format!("{res}._metadata_"), 2, "2019"),
        Record::new(&format!("{res}.iblAssetGroupsRoot"), 2, "probes/"),
        Record::new(&format!("{res}.iblKey"), 2, "key_2019.assetgroup"),
        Record::new("track_data.game_setup._TrackDataSet_instancecount_", 0, "1"),
        Record::new(&format!("{set}._metadata_"), 2, "f1"),
        Record::new(&format!("{set}._TrackData_instancecount_"), 0, "1"),
        Record::new(&format!("{set}.TrackData_0._metadata_"), 2, "melbourne"),
        Record::new(&format!("{set}.TrackData_0.track"), 2, "melbourne"),
        Record::new(&format!("{packages}._vehicle_package_instancecount_"), 0, "2"),
        Record::new(&format!("{packages}.vehicle_package_0._metadata_"), 2, "f1_2025"),
        Record::new(
            &format!("{packages}.vehicle_package_0.ai_package_folder"),
            2,
            "f1_2025_vehicle_package",
        ),
        Record::new(
            &format!("{packages}.vehicle_package_1._metadata_"),
            2,
            "f1cg_f1_2013",
        ),
        Record::new(
            &format!("{packages}.vehicle_package_1.ai_package_folder"),
            2,
            "f1cg_f1_2013_vehicle_package",
        ),
    ];
    std::fs::write(dir.join(GVDB), Gvdb::new(records).to_bytes()).unwrap();
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir: dir.clone(),
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let ai = "eaid://environment_package/tracks/testring/ai";
    let game_ai = "eaid://environment_package/tracks/silverstone/ai/f1_2025_vehicle_package";
    for team in ["lotus", "mclaren"] {
        let path = dir.join(crate::activation::place::stock_line_archive(team));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let line = format!("{game_ai}/{team}/{team}.acpd");
        std::fs::write(path, archive_of("WEP", &[&line], 0)).unwrap();
    }
    let install = |id: &str, ops: &str, track: bool| {
        let src = root.join("src").join(id);
        std::fs::create_dir_all(src.join("track")).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "{id}", "name": "{id}", "version": "1.0.0", "author": "t",
                     "compat": {{ "game": "f1_25" }}, "operations": {{ "assets": ["ops.json"] }} }}"#
            ),
        )
        .unwrap();
        std::fs::write(
            src.join("ops.json"),
            format!(r#"{{ "schema_version": 1, "ops": [{ops}] }}"#),
        )
        .unwrap();
        if track {
            std::fs::write(
                src.join("track/manifest.json"),
                r#"{ "track_code": "testring", "track_name": "Test Ring", "erp": "testring.erp",
                     "activation": { "copy_from_track": "melbourne", "copy_slot": "melbourne" } }"#,
            )
            .unwrap();
            let names = [
                "eaid://environment_package/tracks/testring/wep/testring_common.wep".to_owned(),
                format!("{ai}/f1_2025_vehicle_package/mclaren/mclaren.vp_times"),
                format!("{ai}/f1_2025_vehicle_package/lotus/lotus.vp_times"),
            ];
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            std::fs::write(src.join("track/testring.erp"), archive_of("WEP", &names, 0)).unwrap();
        }
        store.install_addon(&src).unwrap();
        store
            .update_profile("default", |p| p.set_enabled(id, true))
            .unwrap();
    };
    let put = |key: &str, tag: u8, value: &str| {
        let hex: String = value.bytes().map(|b| format!("{b:02x}")).collect();
        format!(r#"{{"op":"db.put-record","key":"{key}","type":{tag},"value":"{hex}"}}"#)
    };
    let own = "sw_test_vehicle_package";
    let ops = [
        put(&format!("{packages}.vehicle_package_1.ai_package_folder"), 2, own),
        put(&format!("ai.asset_data.{own}._asset_data_instancecount_"), 0, "2"),
        put(
            &format!("ai.asset_data.{own}.asset_data_0._metadata_"),
            2,
            "mclaren",
        ),
        put(
            &format!("ai.asset_data.{own}.asset_data_1._metadata_"),
            2,
            "cater",
        ),
        put(&difficulty(0, own, "time"), 8, "95.5,94.5"),
        put(&difficulty(0, own, "max_slider_position"), 0, "110"),
    ]
    .join(",");
    install("t.season", &ops, false);
    let copy = format!(
        r#"{{"op":"erp.copy-resource","from_erp":"{}","erp":"{}","resource":"{game_ai}/lotus/lotus.acpd",
             "as":"{ai}/f1_2025_vehicle_package/lotus/lotus.acpd"}}"#,
        crate::activation::place::stock_line_archive("lotus"),
        crate::activation::place::track_file("testring"),
    );
    let track = format!(r#"{{"op":"track.add","source":"track"}},{copy}"#);
    install("mod.testring", &track, true);

    let built = build(&store, "default", &game).unwrap();
    for line in [
        format!("testring: AI difficulty for {own} stands in with the track's f1_2025_vehicle_package"),
        format!(
            "testring: AI data for 2 teams of {own} stands in with the track's f1_2025_vehicle_package data of \
             the team of the same name; cater with lotus's"
        ),
    ] {
        assert!(built.lines.contains(&line), "{line}\n{:?}", built.lines);
    }
    let out = Gvdb::parse(&std::fs::read(&built.plan.data[GVDB]).unwrap()).unwrap();
    assert_eq!(
        out.get_text("tracks.Track_1._metadata_").as_deref(),
        Some("testring")
    );
    assert_eq!(
        out.get_text(&difficulty(1, own, "time")).as_deref(),
        Some("90.5,89.5")
    );
    assert_eq!(
        out.get_text(&difficulty(1, own, "max_slider_position"))
            .as_deref(),
        Some("110")
    );
    assert_eq!(
        out.get_text(&difficulty(0, own, "time")).as_deref(),
        Some("95.5,94.5")
    );
    let placed: BTreeSet<String> = built
        .plan
        .data
        .values()
        .chain(built.plan.added.values())
        .filter_map(|p| swofty_formats::erp::ErpFile::open(p).ok())
        .flat_map(|f| f.erp.resources.iter().map(|r| r.name.clone()).collect::<Vec<_>>())
        .filter(|n| n.starts_with(&format!("{ai}/{own}/")))
        .collect();
    assert_eq!(
        placed,
        BTreeSet::from([
            format!("{ai}/{own}/cater/cater.acpd"),
            format!("{ai}/{own}/cater/cater.vp_times"),
            format!("{ai}/{own}/mclaren/mclaren.acpd"),
            format!("{ai}/{own}/mclaren/mclaren.vp_times"),
        ])
    );
    let fallback = "testring: it has no AI lines for f1_2025_vehicle_package/mclaren; the game's silverstone \
                    ones stand in";
    assert!(
        built.warnings.iter().any(|w| w == fallback),
        "{:?}",
        built.warnings
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn keeps_the_track_changes_a_whole_database_mod_carries_back() {
    use swofty_formats::gvdb::Record;
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-trackkeep-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    let slot = dir.join(slot_file(SLOTS[0]));
    std::fs::create_dir_all(slot.parent().unwrap()).unwrap();
    std::fs::write(&slot, archive(&["eaid://ui_package/slot.uil"], 0)).unwrap();
    let res = "tracks.track_resource.TrackResource_0";
    let set = "track_data.game_setup.TrackDataSet_0";
    let list = "content_sets.content_set_0.available_tracks_0.tracks";
    let records = vec![
        Record::new("tracks._Track_instancecount_", 0, "1"),
        Record::new("tracks.Track_0._metadata_", 2, "melbourne"),
        Record::new("tracks.Track_0.statId", 0, "5"),
        Record::new("tracks.Track_0.track_resource", 2, "2019"),
        Record::new("tracks.track_resource._TrackResource_instancecount_", 0, "1"),
        Record::new(&format!("{res}._metadata_"), 2, "2019"),
        Record::new(&format!("{res}.iblAssetGroupsRoot"), 2, "probes/"),
        Record::new(&format!("{res}.iblKey"), 2, "key_2019.assetgroup"),
        Record::new("track_data.game_setup._TrackDataSet_instancecount_", 0, "1"),
        Record::new(&format!("{set}._metadata_"), 2, "f1"),
        Record::new(&format!("{set}._TrackData_instancecount_"), 0, "1"),
        Record::new(&format!("{set}.TrackData_0._metadata_"), 2, "melbourne"),
        Record::new(&format!("{set}.TrackData_0.track"), 2, "melbourne"),
        Record::new("content_sets._content_set_instancecount_", 0, "1"),
        Record::new("content_sets.content_set_0._metadata_", 2, "2025"),
        Record::new(
            "content_sets.content_set_0._available_tracks_instancecount_",
            0,
            "1",
        ),
        Record::new(list, 13, "melbourne"),
        Record::new("stock.key_0", 0, "0"),
    ];
    std::fs::write(dir.join(GVDB), Gvdb::new(records).to_bytes()).unwrap();
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir: dir.clone(),
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let install = |id: &str, name: &str, ops: &str, track: bool| {
        let src = root.join("src").join(id);
        std::fs::create_dir_all(src.join("track")).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "{id}", "name": "{name}", "version": "1.0.0", "author": "t",
                     "compat": {{ "game": "f1_25" }}, "operations": {{ "assets": ["ops.json"] }} }}"#
            ),
        )
        .unwrap();
        std::fs::write(
            src.join("ops.json"),
            format!(r#"{{ "schema_version": 1, "ops": [{ops}] }}"#),
        )
        .unwrap();
        if track {
            std::fs::write(
                src.join("track/manifest.json"),
                r#"{ "track_code": "testring", "track_name": "Test Ring", "erp": "testring.erp",
                     "activation": { "copy_from_track": "melbourne", "copy_slot": "melbourne" } }"#,
            )
            .unwrap();
            let world = "eaid://environment_package/tracks/testring/wep/testring_common.wep";
            std::fs::write(src.join("track/testring.erp"), archive_of("WEP", &[world], 0)).unwrap();
        }
        store.install_addon(&src).unwrap();
        store
            .update_profile("default", |p| p.set_enabled(id, true))
            .unwrap();
    };
    install(
        "mod.testring",
        "Test Ring",
        r#"{"op":"track.add","source":"track"}"#,
        true,
    );
    let put = |key: &str, ty: u8, value: &str| {
        let hex: String = value.bytes().map(|b| format!("{b:02x}")).collect();
        format!(r#"{{"op":"db.put-record","key":"{key}","type":{ty},"value":"{hex}"}}"#)
    };
    let ops = [
        put(list, 13, "melbourne"),
        put("tracks._Track_instancecount_", 0, "1"),
        put("stock.key_0", 0, "7"),
    ]
    .join(",");
    install("t.orlen", "Scuderia AlphaTauri ORLEN", &ops, false);

    let built = build(&store, "default", &game).unwrap();
    let line =
        "Scuderia AlphaTauri ORLEN: kept the tracks' changes to 2 database value(s) it sets back to the \
                game's own"
            .to_owned();
    assert!(built.lines.contains(&line), "{:?}", built.lines);
    let out = Gvdb::parse(&std::fs::read(&built.plan.data[GVDB]).unwrap()).unwrap();
    assert_eq!(out.get_text(list).as_deref(), Some("melbourne,testring"));
    assert_eq!(out.get_text("tracks._Track_instancecount_").as_deref(), Some("2"));
    assert_eq!(out.get_text("stock.key_0").as_deref(), Some("7"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_tracks_keep_their_menu_pictures_over_an_addon_that_ships_its_own() {
    use swofty_formats::erp::{Erp, ErpFile, Fragment, HEADER_LEN, MAGIC, Resource, STORED};
    use swofty_formats::gvdb::Record;
    use swofty_formats::pkg::{Arr, Node, Obj, Pkg, Val};
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-menus-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    let write = |rel: &str, data: Vec<u8>| {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    };
    for slot in [SLOTS[0], SLOTS[1], crate::activation::ui::PICTURE_SLOT] {
        write(&slot_file(slot), archive(&["eaid://ui_package/slot.uil"], 0));
    }
    let res = "tracks.track_resource.TrackResource_0";
    let set = "track_data.game_setup.TrackDataSet_0";
    let records = vec![
        Record::new("tracks._Track_instancecount_", 0, "1"),
        Record::new("tracks.Track_0._metadata_", 2, "melbourne"),
        Record::new("tracks.Track_0.statId", 0, "5"),
        Record::new("tracks.Track_0.track_resource", 2, "2019"),
        Record::new("tracks.track_resource._TrackResource_instancecount_", 0, "1"),
        Record::new(&format!("{res}._metadata_"), 2, "2019"),
        Record::new(&format!("{res}.iblAssetGroupsRoot"), 2, "probes/"),
        Record::new(&format!("{res}.iblKey"), 2, "key_2019.assetgroup"),
        Record::new("track_data.game_setup._TrackDataSet_instancecount_", 0, "1"),
        Record::new(&format!("{set}._metadata_"), 2, "f1"),
        Record::new(&format!("{set}._TrackData_instancecount_"), 0, "1"),
        Record::new(&format!("{set}.TrackData_0._metadata_"), 2, "melbourne"),
        Record::new(&format!("{set}.TrackData_0.track"), 2, "melbourne"),
    ];
    std::fs::write(dir.join(GVDB), Gvdb::new(records).to_bytes()).unwrap();

    let resource = |name: &str, kind: &str, fragments: Vec<Vec<u8>>| {
        let mut r = Resource {
            name: name.into(),
            kind: swofty_formats::erp::kind(kind).unwrap(),
            unk: vec![0; 4],
            fragments: fragments
                .into_iter()
                .map(|data| Fragment::new(*b"temp", data.len() as u64, 0x10, STORED, data))
                .collect(),
            hash: [0; 16],
        };
        r.hash = r.content_hash().unwrap();
        r
    };
    let surface = |name: &str, slices: &[u8]| {
        let mut head = vec![0u8; 40];
        head[12..16].copy_from_slice(&2u32.to_le_bytes());
        head[16..20].copy_from_slice(&2u32.to_le_bytes());
        head[28..32].copy_from_slice(&(slices.len() as u32).to_le_bytes());
        let data = slices.iter().flat_map(|b| [*b; 4]).collect();
        resource(&format!("{name}.image"), "GfxSurfaceRes", vec![head, data])
    };
    let view = |name: &str, slices: u32| {
        let mut v = vec![0u8; 0x18];
        v[0x14..].copy_from_slice(&slices.to_le_bytes());
        resource(name, "GfxSurfaceRes", vec![v])
    };
    let erp_of = |resources: Vec<Resource>| {
        let mut header = [0u8; HEADER_LEN];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&3u32.to_le_bytes());
        Erp {
            header,
            version: 3,
            resources,
        }
        .to_bytes()
        .unwrap()
    };
    let obj = |pairs: Vec<(&str, Node)>| {
        Node::Obj(Obj::new(
            pairs.into_iter().map(|(k, v)| (Val::str(k), v)).collect(),
        ))
    };
    let list = |names: &[&str]| {
        let items = names
            .iter()
            .map(|n| {
                obj(vec![
                    ("Name", Node::Val(Val::str(*n))),
                    ("Value", Node::Val(Val::str("ui_package/stock.tif"))),
                ])
            })
            .collect();
        obj(vec![("Contents", Node::Arr(Arr::new(items)))])
    };
    let in_contents = |key: &str, inner: Node| obj(vec![(key, obj(vec![("Contents", inner)]))]);
    let pkg = |name: &str, root: Node| {
        let data = Pkg {
            name: *b"UIDB",
            root,
            vca: Vec::new(),
            layout: None,
        }
        .to_bytes()
        .unwrap();
        resource(name, "UIDB", vec![data])
    };
    const OVERRIDES: &str = "eaid://ui_package/databases/overrides.uidb";
    const MINIMAP: &str = "eaid://ui_package/databases/minimap.uidb";
    const UIDTA: &str = "eaid://ui_package/art/texture_arrays/ui_dynamic_texture_loading.uidta";
    const FLAGS: &str =
        "eaid://ui_package/art/texture_arrays/overrides.uidb/overrides.tracks.flags_circle.texarray";
    const TRACKS: &str =
        "eaid://ui_package/art/texture_arrays/overrides.uidb/overrides.fe_world.tracks.texarray";
    const LOGO: &str = "eaid://ui_package/art/textures/team_logo.tif";
    let stock = ["bahrain", "blank", "melbourne"];
    let overrides = obj(vec![(
        "overrides",
        obj(vec![(
            "Contents",
            obj(vec![
                (
                    "tracks",
                    obj(vec![("Contents", obj(vec![("flags_circle", list(&stock))]))]),
                ),
                (
                    "fe_world",
                    obj(vec![("Contents", obj(vec![("tracks", list(&stock))]))]),
                ),
            ]),
        )]),
    )]);
    let entry = obj(vec![("Name", Node::Val(Val::str("bahrain")))]);
    let minimap = in_contents(
        "hud",
        in_contents("minimap", in_contents("tracks", Node::Arr(Arr::new(vec![entry])))),
    );
    let ui = |rel: &str| format!("2025_asset_groups/ui_package/{rel}");
    let (front, hub) = (ui("common_front_end.erp"), ui("flow_career_hub.erp"));
    for rel in crate::activation::ui::UI_ERPS {
        let resources = match *rel {
            "databases.erp" => vec![pkg(OVERRIDES, overrides.clone()), pkg(MINIMAP, minimap.clone())],
            "flow_race.erp" => vec![pkg(MINIMAP, minimap.clone())],
            "persistent.erp" => vec![pkg(
                UIDTA,
                obj(vec![("TextureArrays", Node::Arr(Arr::new(Vec::new())))]),
            )],
            "common_front_end.erp" => vec![
                view(FLAGS, 3),
                surface(FLAGS, &[0, 1, 2]),
                view(TRACKS, 3),
                surface(TRACKS, &[0, 1, 2]),
                surface(LOGO, &[0]),
            ],
            "flow_career_hub.erp" => vec![view(FLAGS, 3), surface(FLAGS, &[0, 1, 2])],
            _ => vec![view("eaid://ui_package/other.tif", 1)],
        };
        write(&ui(rel), erp_of(resources));
    }
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir: dir.clone(),
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let install = |id: &str, ops: &str, files: Vec<(&str, Vec<u8>)>| {
        let src = root.join("src").join(id);
        std::fs::create_dir_all(src.join("track")).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "{id}", "name": "{id}", "version": "1.0.0", "author": "t",
                     "compat": {{ "game": "f1_25" }}, "operations": {{ "assets": ["ops.json"] }} }}"#
            ),
        )
        .unwrap();
        std::fs::write(
            src.join("ops.json"),
            format!(r#"{{ "schema_version": 1, "ops": [{ops}] }}"#),
        )
        .unwrap();
        for (rel, data) in files {
            std::fs::write(src.join(rel), data).unwrap();
        }
        store.install_addon(&src).unwrap();
        store
            .update_profile("default", |p| p.set_enabled(id, true))
            .unwrap();
    };
    for (code, pixel) in [("ring_a", 0xa0u8), ("ring_b", 0xb0)] {
        let picture = |key: &str| format!("eaid://ui_package/art/textures/track_installer/{code}/{key}.tif");
        let images = serde_json::json!({ "resources": {
            "flag_circle": picture("flag_circle"),
            "preview_small": picture("preview_small"),
        } });
        let manifest = serde_json::json!({
            "track_code": code,
            "track_name": code,
            "erp": format!("{code}.erp"),
            "activation": { "copy_from_track": "melbourne", "copy_slot": "melbourne" },
            "ui": { "images_file": "images.json" },
        });
        let world = format!("eaid://environment_package/tracks/{code}/wep/{code}_common.wep");
        let archive = erp_of(vec![
            resource(&world, "WEP", vec![vec![0]]),
            view(&picture("flag_circle"), 1),
            surface(&picture("flag_circle"), &[pixel]),
            view(&picture("preview_small"), 1),
            surface(&picture("preview_small"), &[pixel + 1]),
        ]);
        install(
            &format!("mod.{code}"),
            r#"{"op":"track.add","source":"track"}"#,
            vec![
                ("track/manifest.json", manifest.to_string().into_bytes()),
                ("track/images.json", images.to_string().into_bytes()),
                (&format!("track/{code}.erp"), archive),
            ],
        );
    }
    install(
        "t.pack",
        &format!(
            r#"{{"op":"erp.overlay","erps":["{front}"],"source":"front.erp"}},
               {{"op":"erp.overlay","erps":["{hub}"],"source":"hub.erp"}}"#
        ),
        vec![
            (
                "front.erp",
                erp_of(vec![
                    view(FLAGS, 4),
                    surface(FLAGS, &[0, 1, 2, 9]),
                    view(TRACKS, 2),
                    surface(TRACKS, &[0, 9]),
                    surface(LOGO, &[7]),
                ]),
            ),
            (
                "hub.erp",
                erp_of(vec![view(FLAGS, 4), surface(FLAGS, &[0, 1, 2, 9])]),
            ),
        ],
    );

    let built = build(&store, "default", &game).unwrap();
    assert!(
        built.warnings.contains(&kept_menus_line("t.pack")),
        "{:#?}",
        built.warnings
    );
    let slices = |rel: &str, name: &str| {
        let file = ErpFile::open(&built.plan.data[rel]).unwrap();
        let r = file.load(file.erp.find(name).unwrap()).unwrap();
        let data = r.fragments.last().unwrap().data().unwrap();
        match name.ends_with(".image") {
            true => data.chunks(4).map(|c| c[0]).collect::<Vec<u8>>(),
            false => data[0x14..0x18].to_vec(),
        }
    };
    let image = |name: &str| format!("{name}.image");
    assert_eq!(slices(&front, &image(FLAGS)), [0, 1, 2, 0xa0, 0xb0]);
    assert_eq!(slices(&front, FLAGS), 5u32.to_le_bytes());
    assert_eq!(slices(&front, &image(TRACKS)), [0, 1, 2, 0xa1, 0xb1]);
    assert_eq!(slices(&front, TRACKS), 5u32.to_le_bytes());
    assert_eq!(slices(&hub, &image(FLAGS)), [0, 1, 2, 0xa0, 0xb0]);
    assert_eq!(slices(&front, &image(LOGO)), [7]);
    let db = ErpFile::open(&built.plan.data[&ui("databases.erp")]).unwrap();
    let res = db.load(db.erp.find(OVERRIDES).unwrap()).unwrap();
    let pkg = Pkg::parse(&res.fragments[0].data().unwrap()).unwrap();
    let names = |a: &str, b: &str| -> Vec<String> {
        let mut cur = &pkg.root;
        for p in ["overrides", "Contents", a, "Contents", b, "Contents"] {
            cur = cur.as_obj().unwrap().get(p).unwrap();
        }
        cur.as_arr()
            .unwrap()
            .items
            .iter()
            .map(|n| {
                let name = n.as_obj().unwrap().get("Name").unwrap();
                name.as_val().unwrap().as_str().unwrap().to_owned()
            })
            .collect()
    };
    let indexed = ["bahrain", "blank", "melbourne", "ring_a", "ring_b"];
    assert_eq!(names("tracks", "flags_circle"), indexed);
    assert_eq!(names("fe_world", "tracks"), indexed);
    let pair = built
        .report
        .pairs
        .iter()
        .find(|p| p.loser == "t.pack")
        .unwrap_or_else(|| panic!("{:#?}", built.report.pairs));
    assert_eq!((pair.winner.as_str(), pair.resources), ("mod.ring_b", 6));
    assert!(pair.items.contains(&format!("{front}:{}", image(FLAGS))));
    assert_eq!(
        crate::profile::conflicts::last(&store, "default").unwrap().pairs,
        built.report.pairs
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn leaves_out_a_track_package_without_a_base_track() {
    use swofty_formats::gvdb::Record;
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-left-out-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    let weekend = "schedule.activities.activity_race_weekend_0.track";
    let records = vec![
        Record::new("tracks._Track_instancecount_", 0, "1"),
        Record::new("tracks.Track_0._metadata_", 2, "melbourne"),
        Record::new("tracks.Track_0.laps", 0, "58"),
        Record::new(
            "schedule.activities._activity_race_weekend_instancecount_",
            0,
            "1",
        ),
        Record::new(
            "schedule.activities.activity_race_weekend_0._metadata_",
            2,
            "rw_melbourne",
        ),
        Record::new(weekend, 2, "melbourne"),
        Record::new("entrants.teams._team_instancecount_", 0, "1"),
        Record::new("entrants.teams.team_0._metadata_", 2, "mclaren_26"),
        Record::new("entrants.teams.team_0.stat_id", 0, "100"),
    ];
    std::fs::write(dir.join(GVDB), Gvdb::new(records).to_bytes()).unwrap();
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir: dir.clone(),
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let addon = |id: &str, name: &str, ops: &str, track: Option<&str>| {
        let src = root.join("src").join(id);
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "{id}", "name": "{name}", "version": "1.0.0", "author": "t",
                     "compat": {{ "game": "f1_25" }}, "operations": {{ "assets": ["ops.json"] }} }}"#
            ),
        )
        .unwrap();
        std::fs::write(
            src.join("ops.json"),
            format!(r#"{{ "schema_version": 1, "ops": [{ops}] }}"#),
        )
        .unwrap();
        if let Some(manifest) = track {
            std::fs::create_dir_all(src.join("track")).unwrap();
            std::fs::write(src.join("track/manifest.json"), manifest).unwrap();
        }
        store.install_addon(&src).unwrap();
    };
    addon(
        "mod.portimao",
        "Portimao",
        r#"{"op":"track.add","source":"track"},
           {"op":"db.set","select":"tracks.Track[_metadata_=portimao]","field":"laps","value":"66"}"#,
        Some(r#"{ "track_code": "portimao", "track_name": "Portimao", "erp": "portimao.erp" }"#),
    );
    addon(
        "t.calendar",
        "Calendar",
        r#"{"op":"db.set","select":"schedule.activities.activity_race_weekend[_metadata_=rw_melbourne]","field":"track","value":"portimao"},
           {"op":"db.set","select":"entrants.teams.team[_metadata_=mclaren_26]","field":"stat_id","value":"7"}"#,
        None,
    );
    let left_out = "Portimao (mod.portimao): track Portimao is left out; its manifest.json doesn't say which track it replaces or copies. Import a fixed version, or ask its author for one";
    let restored =
        "race weekend rw_melbourne: races at melbourne again; track portimao is left out of this build";

    store
        .update_profile("default", |p| p.set_enabled("t.calendar", true))
        .unwrap();
    let without = build(&store, "default", &game).unwrap();
    assert!(
        !without.warnings.iter().any(|w| w.contains("left out")),
        "{:?}",
        without.warnings
    );
    let off = "Calendar sets race weekend rw_melbourne to portimao, which is off: turn Portimao on; until then \
               this build puts back melbourne";
    assert!(
        without.warnings.iter().any(|w| w == off),
        "{:?}",
        without.warnings
    );
    let out = Gvdb::parse(&std::fs::read(&without.plan.data[GVDB]).unwrap()).unwrap();
    assert_eq!(out.get_text(weekend).as_deref(), Some("melbourne"));

    store
        .update_profile("default", |p| p.set_enabled("mod.portimao", true))
        .unwrap();
    for pass in ["built", "reused"] {
        let built = build(&store, "default", &game).unwrap();
        let reused = built.lines.iter().any(|l| l.ends_with("reusing it"));
        assert_eq!(reused, pass == "reused");
        let warnings = &built.warnings;
        assert!(warnings.iter().any(|w| w == left_out), "{pass}: {warnings:?}");
        assert!(warnings.iter().any(|w| w == restored), "{pass}: {warnings:?}");
        assert!(
            warnings
                .iter()
                .any(|w| w.starts_with("Portimao: change skipped: ") && w.contains("portimao")),
            "{pass}: {warnings:?}"
        );
        let out = Gvdb::parse(&std::fs::read(&built.plan.data[GVDB]).unwrap()).unwrap();
        assert_eq!(out.get_text(weekend).as_deref(), Some("melbourne"), "{pass}");
        assert_eq!(
            out.get_text("tracks.Track_0.laps").as_deref(),
            Some("58"),
            "{pass}"
        );
        assert_eq!(
            out.get_text("tracks._Track_instancecount_").as_deref(),
            Some("1"),
            "{pass}"
        );
        assert_eq!(
            out.get_text("entrants.teams.team_0.stat_id").as_deref(),
            Some("7"),
            "{pass}"
        );
        let plan: serde_json::Value = crate::read_json(&built.overlay.join(PLAN_FILE)).unwrap();
        assert_eq!(plan["tracks"], serde_json::json!([]), "{pass}");
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn leaves_out_the_tracks_the_game_s_track_lists_have_no_room_for() {
    use swofty_formats::gvdb::Record;
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-track-room-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    let stock: Vec<String> = (0..64)
        .map(|i| format!("stock_{i:02}"))
        .chain(["madrid".to_owned()])
        .collect();
    let mut records = vec![
        Record::new("tracks._Track_instancecount_", 0, stock.len().to_string()),
        Record::new("track_data.game_setup._TrackDataSet_instancecount_", 0, "1"),
        Record::new("track_data.game_setup.TrackDataSet_0._metadata_", 2, "f1"),
        Record::new(
            "track_data.game_setup.TrackDataSet_0._TrackData_instancecount_",
            0,
            stock.len().to_string(),
        ),
    ];
    for (i, code) in stock.iter().enumerate() {
        records.push(Record::new(
            &format!("tracks.Track_{i}._metadata_"),
            2,
            code.as_str(),
        ));
        records.push(Record::new(
            &format!("track_data.game_setup.TrackDataSet_0.TrackData_{i}.track"),
            2,
            code.as_str(),
        ));
    }
    std::fs::write(dir.join(GVDB), Gvdb::new(records).to_bytes()).unwrap();
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir: dir.clone(),
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let codes: Vec<String> = (0..22).map(|i| format!("added_{i:02}")).collect();
    for code in &codes {
        let id = format!("mod.{code}");
        let src = root.join("src").join(&id);
        std::fs::create_dir_all(src.join("track")).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "{id}", "name": "{code}", "version": "1.0.0", "author": "t",
                     "compat": {{ "game": "f1_25" }}, "operations": {{ "assets": ["ops.json"] }} }}"#
            ),
        )
        .unwrap();
        std::fs::write(
            src.join("ops.json"),
            r#"{ "schema_version": 1, "ops": [{"op":"track.add","source":"track"}] }"#,
        )
        .unwrap();
        std::fs::write(
            src.join("track/manifest.json"),
            format!(
                r#"{{ "track_code": "{code}", "track_name": "{code}", "erp": "{code}.erp",
                     "activation": {{ "copy_from_track": "stock_00" }} }}"#
            ),
        )
        .unwrap();
        store.install_addon(&src).unwrap();
        store
            .update_profile("default", |p| p.set_enabled(&id, true))
            .unwrap();
    }
    let built = build(&store, "default", &game).unwrap();
    let notice = built
        .warnings
        .iter()
        .find(|w| w.starts_with("Too many tracks: "))
        .unwrap_or_else(|| panic!("{:?}", built.warnings));
    assert!(
        notice.starts_with(
            "Too many tracks: 22 track(s) are left out of this build because the game has room for 64 tracks, \
             64 of its own and 0 added ones"
        ),
        "{notice}"
    );
    assert!(notice.contains(": added_00, added_01, "), "{notice}");
    for code in &codes {
        let line = format!(
            "{code} (mod.{code}): track {code} is left out; the game has room for 64 tracks, 64 of its own and \
             0 added ones, and the track addons before it in the load order fill them. Turn some track addons \
             off to make room for it"
        );
        assert!(built.warnings.contains(&line), "{line}: {:?}", built.warnings);
    }
    if let Some(db) = built.plan.data.get(GVDB) {
        let out = Gvdb::parse(&std::fs::read(db).unwrap()).unwrap();
        assert_eq!(
            out.get_text("tracks._Track_instancecount_").as_deref(),
            Some("65")
        );
    }

    let career = |id: &str, name: &str, track: &str| {
        let src = root.join("src").join(id);
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "{id}", "name": "{name}", "version": "1.0.0", "author": "t",
                     "compat": {{ "game": "f1_25" }}, "operations": {{ "assets": ["ops.json"] }} }}"#
            ),
        )
        .unwrap();
        std::fs::write(
            src.join("ops.json"),
            format!(
                r#"{{ "schema_version": 1, "ops": [{{"op":"db.set",
                     "select":"track_data.game_setup.TrackDataSet[_metadata_=f1].TrackData[track={track}]",
                     "field":"track","value":"{track}"}}] }}"#
            ),
        )
        .unwrap();
        store.install_addon(&src).unwrap();
        store
            .update_profile("default", |p| p.set_enabled(id, true))
            .unwrap();
    };
    career("t.career", "Career", "added_21");
    let built = build(&store, "default", &game).unwrap();
    let skipped = "Career: change skipped: track_data.game_setup.TrackDataSet[_metadata_=f1].TrackData[track=added_21]: \
                   no row matches in track_data.game_setup.TrackDataSet_0.TrackData; it changes track added_21, \
                   which is left out of this build because the game has room for 64 tracks. Turn some track \
                   addons off to make room for it";
    assert!(
        built.warnings.iter().any(|w| w == skipped),
        "{:?}",
        built.warnings
    );

    career("t.other", "Other", "nowhere");
    let e = build(&store, "default", &game).unwrap_err().to_string();
    assert!(
        e.contains("applying t.other: track_data.game_setup.TrackDataSet[_metadata_=f1].TrackData[track=nowhere]: no row matches"),
        "{e}"
    );
    std::fs::remove_dir_all(&root).ok();
}

// A game whose database lists `stock` tracks with TrackData, and madrid.
fn track_room_game(root: &Path, stock: usize) -> Game {
    use swofty_formats::gvdb::Record;
    let dir = root.join("game");
    std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    let codes: Vec<String> = (0..stock)
        .map(|i| format!("stock_{i:02}"))
        .chain(["madrid".to_owned()])
        .collect();
    let mut records = vec![
        Record::new("tracks._Track_instancecount_", 0, codes.len().to_string()),
        Record::new("track_data.game_setup._TrackDataSet_instancecount_", 0, "1"),
        Record::new("track_data.game_setup.TrackDataSet_0._metadata_", 2, "f1"),
        Record::new(
            "track_data.game_setup.TrackDataSet_0._TrackData_instancecount_",
            0,
            codes.len().to_string(),
        ),
    ];
    for (i, code) in codes.iter().enumerate() {
        records.push(Record::new(
            &format!("tracks.Track_{i}._metadata_"),
            2,
            code.as_str(),
        ));
        records.push(Record::new(
            &format!("track_data.game_setup.TrackDataSet_0.TrackData_{i}.track"),
            2,
            code.as_str(),
        ));
    }
    std::fs::write(
        dir.join(GVDB),
        Gvdb {
            records: records.into(),
        }
        .to_bytes(),
    )
    .unwrap();
    Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir,
        user_reg: None,
    }
}

// Installs and turns on a track addon `mod.<code>`; `launcher` goes into its manifest as is.
fn track_room_addon(store: &Store, root: &Path, code: &str, launcher: &str) {
    track_room_addon_as(store, root, &format!("mod.{code}"), code, launcher);
}

fn track_room_addon_as(store: &Store, root: &Path, id: &str, code: &str, launcher: &str) {
    let src = root.join("src").join(id);
    std::fs::create_dir_all(src.join("track")).unwrap();
    std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "{id}", "name": "{code}", "version": "1.0.0", "author": "t",
                     "compat": {{ "game": "f1_25" }}, "operations": {{ "assets": ["ops.json"] }}{launcher} }}"#
            ),
        )
        .unwrap();
    std::fs::write(
        src.join("ops.json"),
        r#"{ "schema_version": 1, "ops": [{"op":"track.add","source":"track"}] }"#,
    )
    .unwrap();
    std::fs::write(
        src.join("track/manifest.json"),
        format!(
            r#"{{ "track_code": "{code}", "track_name": "{code}", "erp": "{code}.erp",
                     "activation": {{ "copy_from_track": "stock_00" }} }}"#
        ),
    )
    .unwrap();
    store.install_addon(&src).unwrap();
    store
        .update_profile("default", |p| p.set_enabled(id, true))
        .unwrap();
}

#[test]
fn a_round_at_a_removed_addons_track_names_the_one_other_copy_that_is_on() {
    use crate::stdlib::careers::Why;
    let root = std::env::temp_dir().join(format!("swofty-career-copy-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let store = Store::new(root.join("data"));
    let game = career_track_game(&root, &store, &[("ring", 44)]);
    let why = || {
        let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
        let rounds = career_of(&[("0", 44)]);
        let found = career_tracks(&store, "default", &game, &all, &rounds, false).unwrap();
        assert_eq!(found.missing.len(), 1, "{:?}", found.missing);
        assert_eq!(found.missing[0].track.as_deref(), Some("ring"));
        found.missing[0].why.clone()
    };
    assert_eq!(why(), Why::NotInstalled);
    track_room_addon_as(&store, &root, "a.ring", "ring", "");
    assert_eq!(why(), Why::OtherCopy("ring".into()));
    store
        .update_profile("default", |p| p.set_enabled("a.ring", false))
        .unwrap();
    assert_eq!(why(), Why::NotInstalled);
    store
        .update_profile("default", |p| p.set_enabled("a.ring", true))
        .unwrap();
    track_room_addon_as(&store, &root, "b.ring", "ring", "");
    let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
    let twice = career_tracks(&store, "default", &game, &all, &career_of(&[("0", 44)]), false);
    assert!(matches!(twice, Err(Error::TrackTwice(_))), "{twice:?}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_track_check_fits_34_tracks_like_the_build_without_building() {
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-track-check-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = track_room_game(&root, 64);
    let store = Store::new(root.join("data"));
    let codes: Vec<String> = (0..34).map(|i| format!("added_{i:02}")).collect();
    for code in &codes {
        track_room_addon(&store, &root, code, "");
    }
    let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
    let started = std::time::Instant::now();
    let check = track_limit(&store, "default", &game, &all, false).unwrap();
    let took = started.elapsed();
    assert_eq!(check.added, 34);
    assert!(check.fitted);
    let limit = check.limit.clone().expect("no room for added tracks");
    assert_eq!(limit.names, codes);
    assert_eq!(limit.stock, 64);
    assert!(
        !store.overlays_dir("default").exists(),
        "the check built the profile"
    );
    assert!(
        !crate::profile::conflicts::path(&store, "default").exists(),
        "the check wrote a build report"
    );
    assert!(took < std::time::Duration::from_secs(10), "{took:?}");

    let built = build(&store, "default", &game).unwrap();
    assert_eq!(built.track_limit, check.limit);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_career_whose_calendar_races_more_tracks_than_fit_names_the_ones_it_cannot_load_without() {
    let root = std::env::temp_dir().join(format!("swofty-build-career-limit-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = track_room_game(&root, 43);
    let store = Store::new(root.join("data"));
    let codes: Vec<String> = (0..24).map(|i| format!("added_{i:02}")).collect();
    for code in &codes {
        track_room_addon(&store, &root, code, "");
    }
    let weekends = |codes: &[String]| -> Vec<String> { codes.iter().map(|c| format!("rw_{c}")).collect() };
    let check = |racing: &[String], others: &[String]| {
        store
            .update_profile("default", |p| {
                p.calendar.racing = weekends(racing);
                p.calendar.others = weekends(others);
                Ok(())
            })
            .unwrap();
        let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
        track_limit(&store, "default", &game, &all, false)
            .unwrap()
            .limit
            .unwrap()
    };
    let fits = check(&codes[18..], &codes[..3]);
    assert_eq!(fits.names, codes[15..18].to_vec());
    assert!(fits.racing.is_empty() && fits.calendar.is_empty());
    let given_up = check(&codes[3..], &codes[..3]);
    assert_eq!(given_up.calendar, codes[..3].to_vec());
    assert!(given_up.racing.is_empty());
    let full = check(&codes, &[]);
    assert_eq!(full.racing, codes[21..].to_vec());
    assert_eq!(full.calendar, full.racing);
    store
        .update_profile("default", |p| {
            p.calendar.unsure = weekends(&codes[21..23]);
            Ok(())
        })
        .unwrap();
    let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
    let limit = |game: &Game| {
        track_limit(&store, "default", game, &all, false)
            .unwrap()
            .limit
            .unwrap()
    };
    let unsure = limit(&game);
    assert_eq!(unsure.racing, codes[23..].to_vec());
    assert_eq!(unsure.names, full.names);
    store
        .update_profile("default", |p| {
            p.calendar = crate::profile::CareerCalendar {
                racing: weekends(&codes[..21]),
                others: weekends(&codes[21..]),
                waiting: weekends(&codes[22..]),
                ..Default::default()
            };
            Ok(())
        })
        .unwrap();
    let waits = limit(&game);
    assert_eq!(waits.waiting, codes[22..].to_vec());
    assert!(waits.racing.is_empty());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_track_check_under_the_fill_mark_reads_no_database() {
    let root = std::env::temp_dir().join(format!("swofty-build-track-check-few-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = track_room_game(&root, 43);
    let store = Store::new(root.join("data"));
    for i in 0..21 {
        track_room_addon(&store, &root, &format!("added_{i:02}"), "");
    }
    std::fs::remove_file(game.dir.join(GVDB)).unwrap();
    let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
    let check = track_limit(&store, "default", &game, &all, false).unwrap();
    assert_eq!(check.added, 21);
    assert!(!check.fitted);
    assert_eq!(check.limit, None);
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn the_track_check_never_starts_an_addon_program_and_still_finds_the_limit() {
    let root = std::env::temp_dir().join(format!("swofty-build-track-check-helper-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = track_room_game(&root, 43);
    let store = Store::new(root.join("data"));
    let hung = r#", "launcher": { "program": { "linux": "bin/helper", "macos": "bin/helper" },
                       "sections": [{ "id": "items", "title": "Items", "icon": "package" }], "build": true }"#;
    let codes: Vec<String> = (0..28).map(|i| format!("added_{i:02}")).collect();
    for (i, code) in codes.iter().enumerate() {
        track_room_addon(&store, &root, code, if i == 3 { hung } else { "" });
    }
    let started_mark = root.join("helper-started");
    let program = store.addons_dir().join("mod.added_03").join("bin/helper");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(
        &program,
        format!("#!/bin/sh\ntouch '{}'\nsleep 30\n", started_mark.display()),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert!(store.registry().unwrap().get("mod.added_03").unwrap().helper);
    let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
    let started = std::time::Instant::now();
    let check = track_limit(&store, "default", &game, &all, false).unwrap();
    let took = started.elapsed();
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
    assert!(!started_mark.exists(), "the check started the addon's program");
    assert_eq!(check.added, 28);
    let limit = check.limit.expect("7 tracks past the room for 21");
    assert_eq!(limit.names, codes[21..].to_vec());
    assert_eq!(limit.addons.len(), 7);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_track_add_movie_keeps_the_activation_and_database_ops_until_a_record_takes_over() {
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-package-video-{}", std::process::id()));
    let game = record_track_game(&root);
    let store = Store::new(root.join("data"));
    let src = root.join("src");
    let dir = src.join("track");
    std::fs::create_dir_all(dir.join("movies")).unwrap();
    std::fs::write(
        src.join("swofty.json"),
        r#"{
        "schema_version":1, "id":"mod.ring", "name":"Test Ring", "version":"1.0.0", "author":"t",
        "compat":{"game":"f1_25"}, "operations":{"assets":["ops.json"], "database":["fuel.json"]}
    }"#,
    )
    .unwrap();
    std::fs::write(
        src.join("ops.json"),
        r#"{"schema_version":1,"ops":[{"op":"track.add","source":"track"}]}"#,
    )
    .unwrap();
    std::fs::write(
        src.join("fuel.json"),
        r#"{"schema_version":1,"strict":true,"ops":[
        {"op":"set","select":"tracks.Track[_metadata_=ring]","field":"fuel_burn_per_lap","value":"1.5"}
    ]}"#,
    )
    .unwrap();
    std::fs::write(dir.join("manifest.json"), r#"{
        "track_code":"ring", "erp":"ring.erp",
        "activation":{"copy_from_track":"melbourne","track_overrides":[{"path":"length_metres","value":"4500"}]},
        "video":{"f1":"movies/race.bk2","f2":"movies/race.bk2"}, "time_trial_video":{"f1_2026":"movies/race.bk2"}
    }"#).unwrap();
    let world = "eaid://environment_package/tracks/ring/wep/ring_common.wep";
    std::fs::write(dir.join("ring.erp"), archive_of("WEP", &[world], 0)).unwrap();
    let mut bink = [0; 36];
    bink[..4].copy_from_slice(b"KB2j");
    bink[8..12].copy_from_slice(&477u32.to_le_bytes());
    bink[28] = 30;
    bink[32] = 1;
    std::fs::write(dir.join("movies/race.bk2"), bink).unwrap();
    store.install_addon(&src).unwrap();
    store
        .update_profile("default", |p| p.set_enabled("mod.ring", true))
        .unwrap();
    let built = build(&store, "default", &game).unwrap();
    let source = store.addons_dir().join("mod.ring/track/movies/race.bk2");
    for path in [
        "videos/track_map/swofty/mod.ring/ring.bk2",
        "videos/track_map/26/swofty/mod.ring/ring.bk2",
        "videos/track_map/swofty/f2/mod.ring/ring.bk2",
        "videos/track_select/26/ring.bk2",
    ] {
        assert_eq!(built.plan.added[path], source);
    }
    assert!(!built.plan.added.contains_key("videos/track_select/ring.bk2"));
    let db = Gvdb::parse(&std::fs::read(&built.plan.data[GVDB]).unwrap()).unwrap();
    let get = |path| db.get_text(path).unwrap();
    assert_eq!(get("tracks._Track_instancecount_"), "3");
    assert_eq!(get("tracks.Track_2.length_metres"), "4500");
    assert_eq!(get("tracks.Track_2.fuel_burn_per_lap"), "1.5");
    assert_eq!(
        get("tracks.Track_0.TrackVideo_0.value"),
        "track_map/melbourne.bk2"
    );
    assert_eq!(
        get("tracks.Track_2.TrackVideo_0.value"),
        "track_map/swofty/mod.ring/ring.bk2"
    );
    assert_eq!(
        crate::tracks::read_older(&store.root, "default")[0].stat_id,
        Some(10)
    );

    // Keep track.add for placement. A record supplies its own paths or no movies at all.
    std::fs::create_dir_all(src.join("registry")).unwrap();
    std::fs::write(
        src.join("registry/track.json"),
        r#"{
        "track":{"ring":{"code":"ring","base":"game/melbourne","video":{"f2":"track/movies/race.bk2"}}}
    }"#,
    )
    .unwrap();
    std::fs::write(src.join("fuel.json"), r#"{"schema_version":1,"ops":[]}"#).unwrap();
    store.install_addon(&src).unwrap();
    let recorded = build(&store, "default", &game).unwrap();
    assert!(crate::tracks::read_older(&store.root, "default").is_empty());
    assert_eq!(
        recorded
            .plan
            .added
            .keys()
            .filter(|k| k.starts_with("videos/track_"))
            .count(),
        1
    );
    assert_eq!(
        recorded.plan.added["videos/track_map/swofty/f2/mod.ring/ring.bk2"],
        source
    );
    std::fs::remove_dir_all(&root).ok();
}

fn record_addon_with_video(store: &Store, root: &Path, id: &str, code: &str, video: Option<(&str, &[u8])>) {
    let src = root.join("src").join(id);
    std::fs::create_dir_all(src.join("track")).unwrap();
    std::fs::create_dir_all(src.join("registry")).unwrap();
    std::fs::write(
        src.join("swofty.json"),
        format!(
            r#"{{ "schema_version": 1, "id": "{id}", "name": "{code}", "version": "1.0.0", "author": "t",
                 "compat": {{ "game": "f1_25" }}, "operations": {{}} }}"#
        ),
    )
    .unwrap();
    let field = match video {
        Some((rel, bytes)) => {
            let at = src.join(rel);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, bytes).unwrap();
            format!(r#", "video": "{rel}""#)
        }
        None => String::new(),
    };
    std::fs::write(
        src.join("registry/track.json"),
        format!(
            r#"{{ "track": {{ "{code}": {{ "code": "{code}", "base": "game/melbourne", "files": "track/"{field} }} }} }}"#
        ),
    )
    .unwrap();
    let world = format!("eaid://environment_package/tracks/{code}/wep/{code}_common.wep");
    std::fs::write(
        src.join(format!("track/{code}.erp")),
        archive_of("WEP", &[&world], 0),
    )
    .unwrap();
    store.install_addon(&src).unwrap();
    store
        .update_profile("default", |p| p.set_enabled(id, true))
        .unwrap();
}

#[test]
fn a_track_record_s_circuit_intro_is_placed_under_videos_and_named_in_the_track_facts() {
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-trackvideo-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = record_track_game(&root);
    let store = Store::new(root.join("data"));
    let mut bink = b"KB2j".to_vec();
    bink.extend([0u8; 64]);
    bink[8..12].copy_from_slice(&477u32.to_le_bytes());
    bink[28] = 30;
    bink[32] = 1;
    record_addon_with_video(
        &store,
        &root,
        "mod.vid",
        "vidring",
        Some(("videos/vidring.bk2", &bink)),
    );
    record_addon_with_video(&store, &root, "mod.plain", "plainring", None);
    record_addon_with_video(
        &store,
        &root,
        "mod.fake",
        "fakering",
        Some(("videos/fake.bk2", b"BIK1 not bink 2")),
    );
    record_addon_with_video(&store, &root, "mod.gone", "gonering", None);
    let gone = root.join("src/mod.gone/registry/track.json");
    std::fs::write(
        &gone,
        std::fs::read_to_string(&gone)
            .unwrap()
            .replace("\"files\"", "\"video\": \"videos/none.bk2\", \"files\""),
    )
    .unwrap();
    store.install_addon(&root.join("src/mod.gone")).unwrap();

    let built = build(&store, "default", &game).unwrap();
    let placed = "videos/track_map/swofty/mod.vid/vidring.bk2";
    let placed_26 = "videos/track_map/26/swofty/mod.vid/vidring.bk2";
    for at in [placed, placed_26] {
        assert_eq!(
            built.plan.added[at],
            store.addons_dir().join("mod.vid/videos/vidring.bk2")
        );
    }
    assert_eq!(
        built
            .plan
            .added
            .keys()
            .filter(|k| k.starts_with("videos/track_map/"))
            .count(),
        2,
        "{:?}",
        built.plan.added.keys().collect::<Vec<_>>()
    );
    for (label, at) in [
        ("circuit intro", placed),
        ("circuit intro of the F1 2026 box", placed_26),
    ] {
        assert!(
            built
                .lines
                .iter()
                .any(|l| l.starts_with(&format!("vidring: {label} "))
                    && l.ends_with(&format!("(video) goes in {at}"))),
            "{label}: {:?}",
            built.lines
        );
    }
    assert!(
        built.lines.contains(
            &"vidring: its TrackVideo row will hold track_map/swofty/mod.vid/vidring.bk2".to_owned()
        ),
        "{:?}",
        built.lines
    );
    for (id, why) in [
        ("mod.fake/fakering", "is not a Bink 2 file"),
        ("mod.gone/gonering", "is not in the addon"),
    ] {
        let line = built
            .warnings
            .iter()
            .find(|w| w.starts_with(&format!("track {id}: video ")))
            .unwrap_or_else(|| panic!("{:?}", built.warnings));
        assert!(
            line.contains(why) && line.ends_with("this intro is ignored"),
            "{line}"
        );
    }
    assert!(
        !built
            .warnings
            .iter()
            .any(|w| w.starts_with("track mod.plain/") || w.starts_with("track mod.vid/")),
        "{:?}",
        built.warnings
    );
    let facts = crate::activation::facts::read(&store.root).unwrap();
    let video = |code: &str| facts.tracks[code].video.clone();
    assert_eq!(
        video("vidring").as_deref(),
        Some("track_map/swofty/mod.vid/vidring.bk2")
    );
    for code in ["plainring", "fakering", "gonering"] {
        assert_eq!(video(code), None, "{code}");
    }
    let again = build(&store, "default", &game).unwrap();
    assert_eq!(again.buildhash, built.buildhash);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_track_record_s_per_box_videos_go_to_each_box_s_own_slot() {
    if loader_dir().is_some() {
        return;
    }
    let root = std::env::temp_dir().join(format!("swofty-build-trackvideos-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = record_track_game(&root);
    let store = Store::new(root.join("data"));
    let bink = |tag: u8| {
        let mut b = b"KB2j".to_vec();
        b.extend([tag; 64]);
        b[8..12].copy_from_slice(&477u32.to_le_bytes());
        b[28..32].copy_from_slice(&30u32.to_le_bytes());
        b[32..36].copy_from_slice(&1u32.to_le_bytes());
        b
    };
    record_addon_with_video(&store, &root, "mod.many", "manyring", None);
    let src = root.join("src/mod.many");
    for (name, tag) in [("a", 1u8), ("b", 2), ("c", 3), ("d", 4)] {
        std::fs::create_dir_all(src.join("videos")).unwrap();
        std::fs::write(src.join(format!("videos/{name}.bk2")), bink(tag)).unwrap();
    }
    let json = src.join("registry/track.json");
    let plain = std::fs::read_to_string(&json).unwrap();
    let with = |fields: &str| plain.replace("\"files\"", &format!("{fields}, \"files\""));
    std::fs::write(
        &json,
        with(r#""video": { "f1": "videos/a.bk2", "f1_2026": "videos/b.bk2", "f2": "videos/d.bk2" }, "time_trial_video": "videos/c.bk2""#),
    )
    .unwrap();
    store.install_addon(&src).unwrap();

    let built = build(&store, "default", &game).unwrap();
    let from = |tag: &str| store.addons_dir().join("mod.many/videos").join(tag);
    let f2 = "videos/track_map/swofty/f2/mod.many/manyring.bk2";
    let expect = [
        ("videos/track_map/swofty/mod.many/manyring.bk2", "a.bk2"),
        ("videos/track_map/26/swofty/mod.many/manyring.bk2", "b.bk2"),
        (f2, "d.bk2"),
        ("videos/track_select/manyring.bk2", "c.bk2"),
        ("videos/track_select/26/manyring.bk2", "c.bk2"),
    ];
    for (at, file) in expect {
        assert_eq!(built.plan.added[at], from(file), "{at}");
    }
    let videos = |k: &&String| k.starts_with("videos/track_");
    assert_eq!(
        built.plan.added.keys().filter(videos).count(),
        expect.len(),
        "{:?}",
        built.plan.added.keys().collect::<Vec<_>>()
    );
    for (label, named_by) in [
        ("circuit intro", "video.f1"),
        ("circuit intro of the F1 2026 box", "video.f1_2026"),
        ("F2 circuit intro", "video.f2"),
        ("Time Trial background", "time_trial_video"),
        ("Time Trial background of the F1 2026 box", "time_trial_video"),
    ] {
        assert!(
            built
                .lines
                .iter()
                .any(|l| l.starts_with(&format!("manyring: {label} "))
                    && l.contains(&format!("({named_by}) goes in videos/"))),
            "{label}: {:?}",
            built.lines
        );
    }
    let facts = crate::activation::facts::read(&store.root).unwrap();
    assert_eq!(
        facts.tracks["manyring"].video.as_deref(),
        Some("track_map/swofty/mod.many/manyring.bk2")
    );
    let again = build(&store, "default", &game).unwrap();
    assert_eq!(again.buildhash, built.buildhash);
    std::fs::write(src.join("videos/c.bk2"), bink(9)).unwrap();
    store.install_addon(&src).unwrap();
    assert_ne!(
        build(&store, "default", &game).unwrap().buildhash,
        built.buildhash,
        "a changed Time Trial background is a new build"
    );

    std::fs::write(&json, with(r#""video": { "f2": "videos/d.bk2" }"#)).unwrap();
    store.install_addon(&src).unwrap();
    let only_f2 = build(&store, "default", &game).unwrap();
    assert_eq!(only_f2.plan.added.keys().filter(videos).count(), 1);
    assert_eq!(only_f2.plan.added[f2], from("d.bk2"));
    let facts = crate::activation::facts::read(&store.root).unwrap();
    assert_eq!(facts.tracks["manyring"].video, None, "F2 needs no F1 row");

    std::fs::write(&json, with(r#""time_trial_video": "videos/c.bk2""#)).unwrap();
    store.install_addon(&src).unwrap();
    let only_wall = build(&store, "default", &game).unwrap();
    assert_eq!(only_wall.plan.added.keys().filter(videos).count(), 2);
    let facts = crate::activation::facts::read(&store.root).unwrap();
    assert_eq!(
        facts.tracks["manyring"].video, None,
        "a record with no circuit intro keeps its base's row"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn an_addon_editing_one_teams_ai_data_reaches_that_teams_archive_and_removal_leaves_nothing() {
    use swofty_formats::erp::{Entry, ErpFile, Fragment, STORED};

    use crate::asset::Features;
    use crate::games::f1_25::build::archives::stage_erps;
    use crate::games::f1_25::build::tracks::{SplitLater, split_into_plan};
    use crate::install::Installer;
    use crate::planner::Planner;

    let root = std::env::temp_dir().join(format!("swofty-split-ai-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(dir.join("2025_asset_groups/environment_package/tracks/melbourne")).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir: dir.clone(),
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let main = crate::activation::place::track_file("testring");
    let ai = "eaid://environment_package/tracks/testring/ai/f1_2025_vehicle_package";
    let world = "eaid://environment_package/tracks/testring/wep/testring_common.wep";
    let resources = [
        world.to_owned(),
        format!("{ai}/lotus/lotus.vp_times"),
        format!("{ai}/mclaren/mclaren.vp_times"),
    ];
    let resources: Vec<&str> = resources.iter().map(String::as_str).collect();
    let placed = root.join("data/cache/maps/testring/stamp").join(&main);
    std::fs::create_dir_all(placed.parent().unwrap()).unwrap();
    std::fs::write(&placed, archive_of("WEP", &resources, 0)).unwrap();

    let mut built = Built {
        overlay: root.join("data/cache/overlay/default/hash"),
        ..Built::default()
    };
    built.plan.profile = "default".into();
    built.plan.added.insert(main.clone(), placed.clone());
    let edited = built.overlay.join(&main);
    std::fs::create_dir_all(edited.parent().unwrap()).unwrap();
    let file = ErpFile::open(&placed).unwrap();
    let target = format!("{ai}/mclaren/mclaren.vp_times");
    let entries = file
        .erp
        .resources
        .iter()
        .map(|r| {
            if r.name != target {
                return Entry::Copy(r);
            }
            let mut changed = file.load(r).unwrap();
            changed.fragments = vec![Fragment::new(*b"temp", 5, 0x10, STORED, vec![42; 5])];
            Entry::Owned(changed)
        })
        .collect();
    file.write(entries, &edited).unwrap();
    stage_erps(&mut built, &BTreeMap::new(), vec![main.clone()]).unwrap();

    let folder = |team: &str| {
        (
            format!("f1_2025_vehicle_package/{team}"),
            format!(
                "2025_asset_groups/environment_package/tracks/testring/ai/f1_2025_vehicle_package/{team}/{team}.erp"
            ),
        )
    };
    let track = SplitLater {
        code: "testring".into(),
        main: main.clone(),
        files: BTreeMap::from([folder("lotus"), folder("mclaren")]),
    };
    let features = Features::default();
    let opt_in = BTreeSet::new();
    let mut planner = Planner::new(&features, &opt_in);
    split_into_plan(&mut built, &mut planner, &store, &game, &track).unwrap();
    assert!(!edited.exists());
    let held = |rel: &str| {
        let file = ErpFile::open(&built.plan.added[rel]).unwrap();
        file.erp
            .resources
            .iter()
            .map(|r| (r.name.clone(), file.load(r).unwrap().fragments[0].data().unwrap()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        held(&main).iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        [world]
    );
    assert_eq!(held(&folder("mclaren").1), [(target.clone(), vec![42; 5])]);
    assert_eq!(held(&folder("lotus").1).len(), 1);
    assert_ne!(held(&folder("lotus").1)[0].1, [42u8; 5]);

    let installer = Installer::new(&store.root, &game);
    installer.apply(&built.plan).unwrap();
    for rel in [&main, &folder("lotus").1, &folder("mclaren").1] {
        assert!(dir.join(rel).is_file(), "{rel}");
    }
    installer.restore().unwrap();
    assert!(
        !dir.join("2025_asset_groups/environment_package/tracks/testring")
            .exists()
    );
    assert!(
        dir.join("2025_asset_groups/environment_package/tracks/melbourne")
            .is_dir()
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_team_folder_the_addons_changes_leave_empty_loads_the_track_archive() {
    use crate::asset::{Features, Kind};
    use crate::games::f1_25::build::tracks::{SplitLater, split_into_plan};
    use crate::planner::Planner;

    let root = std::env::temp_dir().join(format!("swofty-split-empty-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir: dir.clone(),
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let main = crate::activation::place::track_file("testring");
    let teams = "2025_asset_groups/environment_package/tracks/testring/ai/f1_2025_vehicle_package";
    let lotus = format!("{teams}/lotus/lotus.erp");
    let mclaren = format!("{teams}/mclaren/mclaren.erp");
    let group = |team: &str| {
        format!(
            "asset_groups/environment_package/tracks/testring/ai/f1_2025_vehicle_package/{team}/{team}.assetgroup"
        )
    };
    let world = "eaid://environment_package/tracks/testring/wep/testring_common.wep";
    let lotus_data =
        "eaid://environment_package/tracks/testring/ai/f1_2025_vehicle_package/lotus/lotus.vp_times";
    let features = Features {
        stable: BTreeSet::from([Kind::Group]),
        ..Features::default()
    };
    let opt_in = BTreeSet::new();
    for (names, expected) in [
        (vec![world, lotus_data], [lotus.as_str(), main.as_str()]),
        (vec![world], [main.as_str(), main.as_str()]),
    ] {
        let mut built = Built {
            overlay: root.join("data/cache/overlay/default/hash"),
            ..Built::default()
        };
        let placed = root.join("data/cache/maps/testring/stamp").join(&main);
        std::fs::create_dir_all(placed.parent().unwrap()).unwrap();
        std::fs::write(&placed, archive_of("WEP", &names, 0)).unwrap();
        built.plan.added.insert(main.clone(), placed);
        let mut planner = Planner::new(&features, &opt_in);
        for (team, erp) in [("lotus", &lotus), ("mclaren", &mclaren)] {
            planner.push(Op {
                op: AssetOp::Group(GroupOp::Register {
                    group: group(team),
                    erp: Some(erp.clone()),
                    erps: Vec::new(),
                    deps: Vec::new(),
                    template: None,
                }),
                origin: Origin {
                    addon: "mod.testring".into(),
                    item: None,
                },
            });
        }
        let track = SplitLater {
            code: "testring".into(),
            main: main.clone(),
            files: BTreeMap::from([
                ("f1_2025_vehicle_package/lotus".to_owned(), lotus.clone()),
                ("f1_2025_vehicle_package/mclaren".to_owned(), mclaren.clone()),
            ]),
        };
        split_into_plan(&mut built, &mut planner, &store, &game, &track).unwrap();
        let registered: Vec<String> = planner
            .finish()
            .runtime
            .into_iter()
            .filter_map(|op| match op.op {
                AssetOp::Group(GroupOp::Register { erp, .. }) => erp,
                _ => None,
            })
            .collect();
        assert_eq!(registered, expected);
        for erp in &registered {
            assert!(built.plan.added[erp].is_file(), "{erp}");
        }
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_track_in_a_stock_tracks_place_gives_the_stock_team_files_back_on_vanilla() {
    use crate::asset::Features;
    use crate::games::f1_25::build::tracks::{SplitLater, split_into_plan};
    use crate::install::Installer;
    use crate::planner::Planner;

    let root = std::env::temp_dir().join(format!("swofty-split-stock-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
    let main = crate::activation::place::track_file("melbourne");
    let teams = "2025_asset_groups/environment_package/tracks/melbourne/ai/f1_2025_vehicle_package";
    let mclaren = format!("{teams}/mclaren/mclaren.erp");
    let lotus = format!("{teams}/lotus/lotus.erp");
    let ai = "eaid://environment_package/tracks/melbourne/ai/f1_2025_vehicle_package";
    let names = [
        "eaid://environment_package/tracks/melbourne/wep/melbourne_common.wep".to_owned(),
        format!("{ai}/lotus/lotus.vp_times"),
        format!("{ai}/mclaren/mclaren.vp_times"),
    ];
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let stock = [
        (main.clone(), archive_of("WEP", &names[..1], 1)),
        (mclaren.clone(), archive_of("WEP", &names[2..], 1)),
        (lotus.clone(), archive_of("WEP", &names[1..2], 1)),
    ];
    for (rel, bytes) in &stock {
        std::fs::create_dir_all(dir.join(rel).parent().unwrap()).unwrap();
        std::fs::write(dir.join(rel), bytes).unwrap();
    }
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir: dir.clone(),
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let placed = root.join("data/cache/maps/melbourne/stamp").join(&main);
    std::fs::create_dir_all(placed.parent().unwrap()).unwrap();
    std::fs::write(&placed, archive_of("WEP", &names, 2)).unwrap();
    let edited = root.join("data/cache/overlay/default/hash").join(&lotus);
    std::fs::create_dir_all(edited.parent().unwrap()).unwrap();
    std::fs::write(&edited, archive_of("WEP", &names[1..2], 3)).unwrap();
    let mut built = Built {
        overlay: root.join("data/cache/overlay/default/hash"),
        ..Built::default()
    };
    built.plan.profile = "default".into();
    built.plan.data.insert(main.clone(), placed);
    built.plan.data.insert(lotus.clone(), edited.clone());
    let track = SplitLater {
        code: "melbourne".into(),
        main: main.clone(),
        files: BTreeMap::from([
            ("f1_2025_vehicle_package/lotus".to_owned(), lotus.clone()),
            ("f1_2025_vehicle_package/mclaren".to_owned(), mclaren.clone()),
        ]),
    };
    let features = Features::default();
    let opt_in = BTreeSet::new();
    let mut planner = Planner::new(&features, &opt_in);
    split_into_plan(&mut built, &mut planner, &store, &game, &track).unwrap();
    assert!(built.plan.added.is_empty(), "{:?}", built.plan.added);
    assert_eq!(built.plan.data[&lotus], edited);

    let installer = Installer::new(&store.root, &game);
    installer.apply(&built.plan).unwrap();
    for (rel, bytes) in &stock {
        let now = std::fs::read(dir.join(rel)).unwrap();
        assert_ne!(&now, bytes, "{rel}");
        assert_eq!(now, std::fs::read(&built.plan.data[rel]).unwrap(), "{rel}");
    }
    installer.restore().unwrap();
    for (rel, bytes) in &stock {
        assert_eq!(&std::fs::read(dir.join(rel)).unwrap(), bytes, "{rel}");
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_track_in_a_stock_tracks_place_keeps_its_own_ai_data_over_another_addons_stock_edit() {
    use crate::asset::Features;
    use crate::games::f1_25::build::tracks::keep_track_ai;
    use crate::planner::Planner;

    let teams = "2025_asset_groups/environment_package/tracks/melbourne/ai/f1_2025_vehicle_package";
    let mclaren = format!("{teams}/mclaren/mclaren.erp");
    let lotus = format!("{teams}/lotus/lotus.erp");
    let other = format!("{teams}/williams/williams.erp");
    let op = |addon: &str, json: String| Op {
        op: serde_json::from_str(&json).unwrap(),
        origin: Origin {
            addon: addon.into(),
            item: None,
        },
    };
    let remove = |addon: &str, erp: &str| {
        let json = format!(r#"{{"op":"erp.remove-resource","erp":"{erp}","resource":"eaid://a"}}"#);
        op(addon, json)
    };
    let put = |addon: &str, target: &str| {
        let json = format!(r#"{{"op":"file.put","source":"team.erp","target":"{target}"}}"#);
        op(addon, json)
    };
    let features = Features::default();
    let opt_in = BTreeSet::new();
    let mut planner = Planner::new(&features, &opt_in);
    planner.push(remove("ai-mod", &mclaren));
    planner.push(remove("ai-mod", &other));
    planner.push(remove("layout", &mclaren));
    planner.push(put("pace-mod", &lotus));
    planner.push(put("layout", &lotus));
    planner.push(remove("tune", &mclaren));
    let manifest = |id: &str, requires: &str| {
        let json = format!(
            r#"{{"schema_version":1,"id":"{id}","name":"{id}","version":"1.0.0","author":"t",
                "compat":{{"game":"f1_25"}},"requires":[{requires}]}}"#
        );
        (
            id.to_owned(),
            serde_json::from_str::<AddonManifest>(&json).unwrap(),
        )
    };
    let addons = BTreeMap::from([
        manifest("layout", ""),
        manifest("ai-mod", ""),
        manifest("pace-mod", ""),
        manifest("tune", r#"{"id":"layout"}"#),
    ]);

    let files = BTreeMap::from([
        ("f1_2025_vehicle_package/lotus".to_owned(), lotus.clone()),
        ("f1_2025_vehicle_package/mclaren".to_owned(), mclaren.clone()),
    ]);
    let mut built = Built::default();
    keep_track_ai(
        &mut built,
        &mut planner,
        "melbourne",
        &files,
        "layout",
        &addons,
        |_| true,
    );
    let changes = planner.changes();
    assert!(
        changes.get("pace-mod").is_none_or(|c| *c == Default::default()),
        "{changes:?}"
    );

    let erp: Vec<_> = planner
        .erp_ops()
        .iter()
        .map(|op| op.origin.addon.as_str())
        .collect();
    assert_eq!(erp, ["ai-mod", "layout", "tune"]);
    let puts: Vec<_> = planner.file_puts().map(|(by, _, _)| by.addon.as_str()).collect();
    assert_eq!(puts, ["layout"]);
    let warned = |addon: &str, team: &str| {
        format!(
            "{addon}: its change to the AI data of {team} is left out at melbourne; layout replaces that \
             stock track and its own AI data is used"
        )
    };
    assert_eq!(
        built.warnings,
        [warned("pace-mod", "lotus"), warned("ai-mod", "mclaren")]
    );

    let main = crate::activation::place::track_file("melbourne");
    planner.retarget_archive_edits(&mclaren, &main);
    let targets: Vec<_> = planner
        .erp_ops()
        .iter()
        .flat_map(|op| match &op.op {
            AssetOp::Erp(e) => crate::erp::writes(e),
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(targets, [other.as_str(), main.as_str(), main.as_str()]);
}

#[test]
fn team_edits_follow_the_track_archive_through_a_build_that_edits_it() {
    use swofty_formats::erp::ErpFile;

    use super::archives::install_ops;
    use crate::addons::builtin::LoaderPin;
    use crate::planner::Target;

    let root = std::env::temp_dir().join(format!("swofty-build-team-edits-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let _pin = LoaderPin::none();
    crate::games::f1_25::build::setup::PINNED_FEATURES.set(Some(crate::asset::Features {
        stable: BTreeSet::from([crate::asset::Kind::Group]),
        ..Default::default()
    }));
    let game = record_track_game(&root);
    let store = Store::new(root.join("data"));

    let code = "testring";
    let main = crate::activation::place::track_file(code);
    let teams = "2025_asset_groups/environment_package/tracks/testring/ai/f1_2025_vehicle_package";
    let lotus = format!("{teams}/lotus/lotus.erp");
    let mclaren = format!("{teams}/mclaren/mclaren.erp");
    let ai = "eaid://environment_package/tracks/testring/ai/f1_2025_vehicle_package";
    let world = "eaid://environment_package/tracks/testring/wep/testring_common.wep";
    let lotus_data = format!("{ai}/lotus/lotus.vp_times");
    let mclaren_data = format!("{ai}/mclaren/mclaren.vp_times");
    let copied = "eaid://environment_package/tracks/testring/wep/testring_copy.wep";
    let whole = archive_of("WEP", &[world, &lotus_data, &mclaren_data], 0);
    record_addon_with_video(&store, &root, "mod.track", code, None);
    std::fs::write(store.addons_dir().join("mod.track/track/testring.erp"), &whole).unwrap();

    let replace = |erp: &str, resource: &str, source: &str| {
        format!(
            r#"{{"op":"erp.replace-resource","erp":"{erp}","resource":"{resource}","source":"{source}"}}"#
        )
    };
    let copy = format!(
        r#"{{"op":"erp.copy-resource","from_erp":"{lotus}","erp":"{main}","resource":"{lotus_data}","as":"{copied}"}}"#
    );
    install_ops(
        &store,
        &root,
        "mod.tune",
        "Tune",
        &[replace(&mclaren, &mclaren_data, "tune.bin"), copy].join(","),
        &[("tune.bin", vec![7; 5])],
    );
    install_ops(
        &store,
        &root,
        "mod.main",
        "Main",
        &replace(&main, &mclaren_data, "main.bin"),
        &[("main.bin", vec![9; 5])],
    );

    let held = |built: &Built, rel: &str| {
        let src = built
            .plan
            .added
            .get(rel)
            .or_else(|| built.plan.data.get(rel))
            .unwrap_or_else(|| panic!("{rel}: {:?}", built.warnings));
        let file = ErpFile::open(src).unwrap();
        file.erp
            .resources
            .iter()
            .map(|r| (r.name.clone(), file.load(r).unwrap().fragments[0].data().unwrap()))
            .collect::<BTreeMap<_, _>>()
    };
    let built = build(&store, "default", &game).unwrap();
    assert_eq!(held(&built, &mclaren)[&mclaren_data], [9; 5]);
    let kept = held(&built, &main);
    assert_eq!(kept[copied], held(&built, &lotus)[&lotus_data]);
    assert!(!kept.contains_key(&mclaren_data), "{:?}", kept.keys());
    let conflict = built
        .conflicts
        .iter()
        .find(|c| matches!(&c.target, Target::Resource { erp, uri } if *erp == main && *uri == mclaren_data))
        .unwrap_or_else(|| panic!("{:?}", built.conflicts));
    assert_eq!(conflict.winner.addon, "mod.main");
    assert_eq!(conflict.overridden[0].addon, "mod.tune");

    let put = format!(r#"{{"op":"file.put","source":"whole.erp","target":"{main}"}}"#);
    install_ops(&store, &root, "mod.put", "Put", &put, &[("whole.erp", whole)]);
    let refused = build(&store, "default", &game).unwrap_err().to_string();
    assert!(
        refused.contains("mod.put puts the whole file, and an added track changes it too"),
        "{refused}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_build_leaves_a_stock_team_edit_out_of_a_track_in_a_stock_tracks_place() {
    let (built, held) = build_over_a_stock_team_file("stock-place", false);
    assert_ne!(held["mclaren"], [7; 5]);
    assert_eq!(held["sauber"], [7; 5]);
    let left_out: Vec<_> = built
        .warnings
        .iter()
        .filter(|w| w.contains("is left out at"))
        .collect();
    assert_eq!(left_out.len(), 1, "{left_out:?}");
    assert!(left_out[0].starts_with("Tune: its change to the AI data of mclaren "));
    assert!(
        built
            .conflicts
            .iter()
            .all(|c| !c.target.to_string().contains("mclaren")),
        "{:?}",
        built.conflicts
    );
}

#[test]
fn a_leftover_common_archive_does_not_make_an_added_track_replace_a_stock_one() {
    let (built, held) = build_over_a_stock_team_file("leftover-common", true);
    assert_eq!(held["mclaren"], [7; 5]);
    assert!(
        built.warnings.iter().all(|w| !w.contains("is left out at")),
        "{:?}",
        built.warnings
    );
}

/// The added track `testring` has mclaren, sauber and haas folders over a game that ships a mclaren team file
/// only; `mod.tune` edits mclaren and sauber and puts haas. The track's common archive is the game's own, or
/// one an earlier session added.
fn build_over_a_stock_team_file(name: &str, leftover: bool) -> (Built, BTreeMap<String, Vec<u8>>) {
    use swofty_formats::erp::ErpFile;

    use super::archives::install_ops;
    use crate::addons::builtin::LoaderPin;
    use crate::install::Installer;

    let root = std::env::temp_dir().join(format!("swofty-build-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let _pin = LoaderPin::none();
    crate::games::f1_25::build::setup::PINNED_FEATURES.set(Some(crate::asset::Features {
        stable: BTreeSet::from([crate::asset::Kind::Group]),
        ..Default::default()
    }));
    let game = record_track_game(&root);
    let store = Store::new(root.join("data"));

    let code = "testring";
    let teams = "2025_asset_groups/environment_package/tracks/testring/ai/f1_2025_vehicle_package";
    let file = |team: &str| format!("{teams}/{team}/{team}.erp");
    let data = |team: &str| {
        format!(
            "eaid://environment_package/tracks/testring/ai/f1_2025_vehicle_package/{team}/{team}.vp_times"
        )
    };
    let world = "eaid://environment_package/tracks/testring/wep/testring_common.wep";
    let common = crate::activation::place::stock_track_file(code);
    let shipped = archive_of("WEP", &[world], 1);
    let put_in_game = |rel: &str, bytes: &[u8]| {
        std::fs::create_dir_all(game.dir.join(rel).parent().unwrap()).unwrap();
        std::fs::write(game.dir.join(rel), bytes).unwrap();
    };
    put_in_game(&file("mclaren"), &archive_of("WEP", &[&data("mclaren")], 1));
    if leftover {
        let source = root.join("leftover.erp");
        std::fs::write(&source, &shipped).unwrap();
        let mut earlier = Built::default();
        earlier.plan.profile = "default".into();
        earlier.plan.added.insert(common.clone(), source);
        Installer::new(&store.root, &game).apply(&earlier.plan).unwrap();
    } else {
        put_in_game(&common, &shipped);
    }
    record_addon_with_video(&store, &root, "mod.track", code, None);
    std::fs::write(
        store.addons_dir().join("mod.track/track/testring.erp"),
        archive_of(
            "WEP",
            &[world, &data("mclaren"), &data("sauber"), &data("haas")],
            0,
        ),
    )
    .unwrap();
    let edit = |team: &str| {
        format!(
            r#"{{"op":"erp.replace-resource","erp":"{}","resource":"{}","source":"tune.bin"}}"#,
            file(team),
            data(team)
        )
    };
    let haas = archive_of("WEP", &[&data("haas")], 2);
    let put = format!(
        r#"{{"op":"file.put","source":"haas.erp","target":"{}"}}"#,
        file("haas")
    );
    install_ops(
        &store,
        &root,
        "mod.tune",
        "Tune",
        &[edit("mclaren"), edit("sauber"), put].join(","),
        &[("tune.bin", vec![7; 5]), ("haas.erp", haas.clone())],
    );

    let built = build(&store, "default", &game).unwrap();
    let source = |rel: &str| {
        built
            .plan
            .added
            .get(rel)
            .or_else(|| built.plan.data.get(rel))
            .unwrap_or_else(|| panic!("{rel}: {:?}", built.warnings))
            .clone()
    };
    assert_eq!(std::fs::read(source(&file("haas"))).unwrap(), haas);
    let held = ["mclaren", "sauber"]
        .into_iter()
        .map(|team| {
            let erp = ErpFile::open(&source(&file(team))).unwrap();
            let bytes = erp.load(&erp.erp.resources[0]).unwrap().fragments[0]
                .data()
                .unwrap();
            (team.to_owned(), bytes)
        })
        .collect();
    std::fs::remove_dir_all(&root).ok();
    (built, held)
}

#[test]
fn a_left_out_stock_edit_does_not_stay_the_winner_of_a_conflict() {
    use crate::asset::Features;
    use crate::planner::{Planner, Target};

    let mclaren = "2025_asset_groups/environment_package/tracks/melbourne/ai/f1_2025_vehicle_package/mclaren/mclaren.erp";
    let features = Features::default();
    let opt_in = BTreeSet::new();
    let mut planner = Planner::new(&features, &opt_in);
    for addon in ["layout", "tune", "ai-mod"] {
        let json = format!(
            r#"{{"op":"erp.replace-resource","erp":"{mclaren}","resource":"eaid://a","source":"a.bin"}}"#
        );
        planner.push(Op {
            op: serde_json::from_str(&json).unwrap(),
            origin: Origin {
                addon: addon.into(),
                item: None,
            },
        });
    }
    planner.drop_archive_edits(mclaren, |addon| addon != "ai-mod");

    let conflicts = planner.finish().conflicts;
    let target = Target::Resource {
        erp: mclaren.to_owned(),
        uri: "eaid://a".to_owned(),
    };
    let [conflict] = conflicts.as_slice() else {
        panic!("{conflicts:?}");
    };
    assert_eq!(conflict.target, target);
    assert_eq!(conflict.winner.addon, "tune");
    let overridden: Vec<_> = conflict.overridden.iter().map(|o| o.addon.as_str()).collect();
    assert_eq!(overridden, ["layout"]);
}

/// The game of [`track_room_game`] with 43 tracks and madrid, each with its place as its stat id, and `row-ids.json`
/// keeping `ids` for the added tracks.
fn career_track_game(root: &Path, store: &Store, ids: &[(&str, i64)]) -> Game {
    use swofty_formats::gvdb::Record;
    let game = track_room_game(root, 43);
    let path = game.dir.join(GVDB);
    let db = Gvdb::parse(&std::fs::read(&path).unwrap()).unwrap();
    let mut records: Vec<Record> = db.records.iter().cloned().collect();
    records.extend((0..44).map(|i| Record::new(&format!("tracks.Track_{i}.statId"), 0, i.to_string())));
    std::fs::write(&path, Gvdb::new(records).to_bytes()).unwrap();
    let rows: serde_json::Map<String, serde_json::Value> = ids
        .iter()
        .map(|(code, id)| {
            let key = format!("mod.{code}/tracks.Track/{code}");
            (key, serde_json::json!({ "id": id, "from": "next" }))
        })
        .collect();
    let file = crate::row_ids::path(&store.root);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        serde_json::json!({ "version": 2, "rows": rows }).to_string(),
    )
    .unwrap();
    game
}

fn career_of(rounds: &[(&str, i64)]) -> crate::stdlib::careers::ListSave {
    use crate::stdlib::careers::{CareerRounds, ListSave, Round};
    ListSave {
        rounds: vec![CareerRounds {
            mode: "driver_career_26".into(),
            key: "6e1c".into(),
            name: "Career Save 1".into(),
            rounds: rounds
                .iter()
                .enumerate()
                .map(|(i, (weekend, track))| Round {
                    number: i + 1,
                    weekend: (*weekend).into(),
                    track: *track,
                    current: i == 0,
                })
                .collect(),
        }],
        ..ListSave::default()
    }
}

#[test]
fn a_career_round_whose_track_is_off_or_removed_is_missing_and_one_whose_track_is_on_is_not() {
    use crate::stdlib::careers::Why;
    let root = std::env::temp_dir().join(format!("swofty-career-tracks-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let store = Store::new(root.join("data"));
    let game = career_track_game(&root, &store, &[("on", 44), ("off", 45), ("gone", 46)]);
    track_room_addon(&store, &root, "on", "");
    track_room_addon(&store, &root, "off", "");
    store
        .update_profile("default", |p| p.set_enabled("mod.off", false))
        .unwrap();
    let kept = std::fs::read(crate::row_ids::path(&store.root)).unwrap();
    let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
    let check = |rounds: &[(&str, i64)]| {
        career_tracks(&store, "default", &game, &all, &career_of(rounds), false).unwrap()
    };
    let found = check(&[
        ("0", 3),
        ("1", 44),
        ("2", 45),
        ("3", 46),
        ("4", 90),
        ("rw_on_26", 91),
        ("rw_nowhere", 92),
    ]);
    let got: Vec<_> = found
        .missing
        .iter()
        .map(|r| (r.round, r.id, r.track.as_deref(), r.why.clone()))
        .collect();
    assert_eq!(
        got,
        [
            (3, 45, Some("off"), Why::Off),
            (4, 46, Some("gone"), Why::NotInstalled),
            (5, 90, None, Why::Unknown),
            (7, 92, Some("nowhere"), Why::Unknown),
        ]
    );
    assert!(found.unsure.is_empty(), "{:?}", found.unsure);
    assert_eq!(check(&[("0", 3), ("1", 44)]), CareerTracks::default());
    assert_eq!(check(&[]), CareerTracks::default());
    assert_eq!(std::fs::read(crate::row_ids::path(&store.root)).unwrap(), kept);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_career_round_whose_track_has_another_id_by_now_says_so_while_its_addon_is_installed() {
    use crate::stdlib::careers::Why;
    let root = std::env::temp_dir().join(format!("swofty-career-moved-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let store = Store::new(root.join("data"));
    let game = career_track_game(&root, &store, &[("on", 44), ("off", 45), ("gone", 46)]);
    track_room_addon(&store, &root, "on", "");
    track_room_addon(&store, &root, "off", "");
    store
        .update_profile("default", |p| p.set_enabled("mod.off", false))
        .unwrap();
    let file = crate::row_ids::path(&store.root);
    let mut ids: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    ids["aliases"] = serde_json::json!({
        "mod.on/tracks.Track/on": [50],
        "mod.off/tracks.Track/off": [51],
        "mod.gone/tracks.Track/gone": [52],
    });
    std::fs::write(&file, ids.to_string()).unwrap();
    let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
    let rounds = career_of(&[("0", 44), ("1", 50), ("2", 51), ("3", 52)]);
    let found = career_tracks(&store, "default", &game, &all, &rounds, false).unwrap();
    let got: Vec<_> = found
        .missing
        .iter()
        .map(|r| (r.id, r.track.as_deref(), r.why.clone()))
        .collect();
    assert_eq!(
        got,
        [
            (50, Some("on"), Why::Moved),
            (51, Some("off"), Why::Moved),
            (52, Some("gone"), Why::NotInstalled),
        ]
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_career_round_at_a_track_the_full_lists_leave_out_is_missing() {
    use crate::stdlib::careers::Why;
    let root = std::env::temp_dir().join(format!("swofty-career-room-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let store = Store::new(root.join("data"));
    let codes: Vec<String> = (0..22).map(|i| format!("added_{i:02}")).collect();
    let ids: Vec<(&str, i64)> = codes.iter().map(String::as_str).zip(44..).collect();
    let game = career_track_game(&root, &store, &ids);
    for code in &codes {
        track_room_addon(&store, &root, code, "");
    }
    let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
    let found = career_tracks(
        &store,
        "default",
        &game,
        &all,
        &career_of(&[("0", 44), ("1", 65)]),
        false,
    )
    .unwrap();
    assert_eq!(found.missing.len(), 1, "{:?}", found.missing);
    let r = &found.missing[0];
    assert_eq!(
        (r.round, r.track.as_deref(), r.why.clone()),
        (2, Some("added_21"), Why::NoRoom)
    );
    std::fs::remove_dir_all(&root).ok();
}

// Gives `game` an exe the core's track limit guard is proven on, by its size and its link time.
#[cfg(unix)]
fn proven_exe(game: &Game) {
    use std::io::Write;
    let (size, stamp) = crate::build_support::BUILD_1_0_145;
    let mut pe = vec![0u8; 0x200];
    pe[..2].copy_from_slice(b"MZ");
    pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    pe[0x88..0x8c].copy_from_slice(&stamp.to_le_bytes());
    let mut file = std::fs::File::create(game.dir.join(crate::GAME_EXE)).unwrap();
    file.write_all(&pe).unwrap();
    file.set_len(size).unwrap();
    assert_eq!(
        crate::build_support::identity(&game.dir.join(crate::GAME_EXE)),
        Some((size, stamp))
    );
}

#[cfg(unix)]
fn track_limit_switch(store: &Store, value: &str) {
    let mut config = store.config();
    config
        .launch
        .env
        .insert("SWOFTY_TRACK_LIMIT_GUARD".into(), value.into());
    store.save_config(&config).unwrap();
}

#[cfg(unix)]
#[test]
fn the_raised_track_limit_is_off_unless_it_is_turned_on_and_never_holds_in_a_room() {
    use crate::tracks::{KeptTo64, TrackRoom};
    let root = std::env::temp_dir().join(format!("swofty-build-track-switch-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = track_room_game(&root, 43);
    let store = Store::new(root.join("data"));
    for i in 0..22 {
        track_room_addon(&store, &root, &format!("added_{i:02}"), "");
    }
    let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
    let check = |room| track_limit(&store, "default", &game, &all, room).unwrap();
    let before = check(false);
    assert_eq!(before.limit.as_ref().unwrap().names, ["added_21"]);
    proven_exe(&game);
    for value in [None, Some("0"), Some("off")] {
        if let Some(value) = value {
            track_limit_switch(&store, value);
        }
        for room in [false, true] {
            let off = check(room);
            assert_eq!((off.room, &off.limit), (TrackRoom::Listed, &before.limit));
        }
    }
    track_limit_switch(&store, "1");
    let on = check(false);
    assert_eq!((on.room, on.limit), (TrackRoom::StatIds, None));
    let room = check(true);
    assert_eq!(room.room, TrackRoom::Listed);
    let limit = room.limit.unwrap();
    assert_eq!(limit.names, ["added_21"]);
    assert_eq!(limit.kept_to_64, Some(KeptTo64::Room));
    // Turned off again, the next build is fitted to 64 like before the switch.
    track_limit_switch(&store, "0");
    let off = check(false);
    assert_eq!((off.room, off.limit), (TrackRoom::Listed, before.limit));
    std::fs::remove_dir_all(&root).ok();
}

// The core stops at the black screen on a build made for more tracks with its guard off, so Play may never take such
// a build up again once the switch is off.
#[test]
fn a_build_that_lifts_the_track_limit_is_not_reused_for_one_that_does_not() {
    use super::super::tracks::Tracks;
    let hash = |lifts_limit| {
        let mut hash = BuildHash::new();
        let mut tracks = Tracks::default();
        if lifts_limit {
            tracks.lifts_limit = true;
        }
        tracks.hash(&mut hash, Path::new("")).unwrap();
        hash.finish()
    };
    assert_eq!(hash(true), hash(true));
    assert_ne!(hash(true), hash(false));
}

#[cfg(unix)]
#[test]
fn a_career_round_past_the_limit_in_force_is_missing_at_64_tracks_and_at_254() {
    use crate::stdlib::careers::Why;
    let root = std::env::temp_dir().join(format!("swofty-career-limits-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let store = Store::new(root.join("data"));
    // The made-up game has 44 track rows, so 210 added tracks fit the 254 ids and the last one doesn't.
    let codes: Vec<String> = (0..211).map(|i| format!("added_{i:03}")).collect();
    let ids: Vec<(&str, i64)> = codes.iter().map(String::as_str).zip(44..).collect();
    let game = career_track_game(&root, &store, &ids);
    proven_exe(&game);
    for code in &codes {
        track_room_addon(&store, &root, code, "");
    }
    let all = crate::stdlib::deps::read_all(&store, &store.addons().unwrap());
    let rounds = career_of(&[("0", 44), ("1", 64), ("2", 65), ("3", 253), ("4", 254)]);
    let missing_in = |room: bool| -> Vec<(usize, String, Why)> {
        career_tracks(&store, "default", &game, &all, &rounds, room)
            .unwrap()
            .missing
            .into_iter()
            .map(|r| (r.round, r.track.unwrap(), r.why))
            .collect()
    };
    let missing = || missing_in(false);
    assert_eq!(
        missing(),
        [
            (3, "added_021".into(), Why::NoRoom),
            (4, "added_209".into(), Why::NoRoom),
            (5, "added_210".into(), Why::NoRoom),
        ]
    );
    track_limit_switch(&store, "1");
    assert_eq!(missing(), [(5, "added_210".into(), Why::NoRoom)]);
    assert_eq!(
        missing_in(true).len(),
        3,
        "a room holds 64 tracks with the switch on"
    );
    // The last start said the guard failed, so this one holds 64 again.
    let session = store.sessions_dir().join("20261227-010000");
    std::fs::create_dir_all(&session).unwrap();
    std::fs::write(
        session.join("loader.log"),
        "[tracks] track limit guard: the hook failed: no room for a trampoline\n",
    )
    .unwrap();
    assert_eq!(missing().len(), 3);
    std::fs::remove_dir_all(&root).ok();
}

/// A game and a store of its own for a build whose added tracks load in asset groups of their own.
pub(super) fn tracks_in_groups(name: &str) -> (PathBuf, crate::addons::builtin::LoaderPin, Game, Store) {
    let root = std::env::temp_dir().join(format!("swofty-build-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let pin = crate::addons::builtin::LoaderPin::none();
    crate::games::f1_25::build::setup::PINNED_FEATURES.set(Some(crate::asset::Features {
        stable: BTreeSet::from([crate::asset::Kind::Group]),
        ..Default::default()
    }));
    let game = record_track_game(&root);
    let store = Store::new(root.join("data"));
    (root, pin, game, store)
}

fn stock_ai(code: &str, team: &str) -> (String, String) {
    let at = format!("environment_package/tracks/{code}/ai/f1_2025_vehicle_package/{team}/{team}");
    (
        format!("2025_asset_groups/{at}.erp"),
        format!("eaid://{at}.vp_times"),
    )
}

/// Adds a track with AI data for `teams`, and `more` other files so that it takes longer to place.
pub(super) fn add_track(store: &Store, root: &Path, code: &str, teams: &[&str], more: usize) {
    // An addon's id is lower case, and two codes can differ in their case alone.
    let id = match code.to_ascii_lowercase() {
        lower if lower == code => format!("mod.{code}"),
        lower => format!("mod.{lower}.capital"),
    };
    record_addon_with_video(store, root, &id, code, None);
    let at = format!("eaid://environment_package/tracks/{code}");
    let mut names = vec![format!("{at}/wep/{code}_common.wep")];
    names.extend(teams.iter().map(|team| stock_ai(code, team).1));
    names.extend((0..more).map(|n| format!("{at}/wep/more_{n}.wep")));
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let erp = store.addons_dir().join(format!("{id}/track/{code}.erp"));
    std::fs::write(erp, archive_of("WEP", &names, 0)).unwrap();
}

/// What a build without anything kept from an earlier one gives when it places `at_once` tracks at once.
fn placed_at_once(store: &Store, game: &Game, at_once: usize) -> crate::Result<Built> {
    std::fs::remove_dir_all(store.root.join("cache")).ok();
    crate::games::f1_25::build::tracks::AT_ONCE.set(Some(at_once));
    let built = build(store, "default", game);
    crate::games::f1_25::build::tracks::AT_ONCE.set(None);
    built
}

/// The files in the plan of `built`, each with where it comes from and its bytes.
fn files_of(built: &Built) -> BTreeMap<String, (PathBuf, Vec<u8>)> {
    let plan = &built.plan;
    plan.added
        .iter()
        .chain(&plan.data)
        .chain(&plan.loader)
        .map(|(rel, src)| (rel.clone(), (src.clone(), std::fs::read(src).unwrap())))
        .collect()
}

#[test]
fn tracks_placed_at_once_build_the_same_as_one_by_one() {
    use super::archives::install_ops;

    let (root, _pin, game, store) = tracks_in_groups("at-once");
    // The first takes the longest, so the others are placed before it.
    add_track(&store, &root, "okayama", &["mclaren", "lotus"], 600);
    add_track(&store, &root, "okayama_short", &["mclaren"], 0);
    add_track(&store, &root, "aring", &["mclaren", "lotus"], 0);
    add_track(&store, &root, "bring", &["lotus"], 30);
    add_track(&store, &root, "cring", &[], 0);
    let (team, data) = stock_ai("okayama_short", "mclaren");
    let main = crate::activation::place::track_file("aring");
    let replace = |erp: &str, resource: &str| {
        format!(
            r#"{{"op":"erp.replace-resource","erp":"{erp}","resource":"{resource}","source":"tune.bin"}}"#
        )
    };
    let ops = [
        replace(&team, &data),
        replace(&main, &stock_ai("aring", "lotus").1),
    ]
    .join(",");
    install_ops(
        &store,
        &root,
        "mod.tune",
        "Tune",
        &ops,
        &[("tune.bin", vec![7; 5])],
    );

    let one = placed_at_once(&store, &game, 1).unwrap();
    let placed: Vec<&str> = one
        .lines
        .iter()
        .filter_map(|l| Some(l.split_once(": track archive goes in ")?.0))
        .collect();
    assert_eq!(placed, ["okayama", "okayama_short", "aring", "bring", "cring"]);
    let files = files_of(&one);
    let ops = |built: &Built| format!("{:?} {:?}", built.conflicts, built.waiting);
    for at_once in [2, 4] {
        let several = placed_at_once(&store, &game, at_once).unwrap();
        assert_eq!(several.lines, one.lines, "{at_once} at once");
        assert_eq!(several.warnings, one.warnings, "{at_once} at once");
        assert_eq!(ops(&several), ops(&one), "{at_once} at once");
        assert!(files_of(&several) == files, "{at_once} at once");
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn of_several_tracks_that_cant_be_placed_the_first_gives_the_error() {
    let (root, _pin, game, store) = tracks_in_groups("at-once-error");
    for code in ["aring", "bring", "cring", "dring"] {
        add_track(&store, &root, code, &["mclaren"], 0);
    }
    // The first broken one takes the longest to fail.
    for (code, more) in [("bring", 600), ("dring", 0)] {
        let names: Vec<String> = (0..=more).map(|n| format!("eaid://elsewhere_{n}.wep")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let erp = store.addons_dir().join(format!("mod.{code}/track/{code}.erp"));
        std::fs::write(erp, archive_of("WEP", &names, 0)).unwrap();
    }
    let error = |at_once| placed_at_once(&store, &game, at_once).unwrap_err().to_string();
    let one = error(1);
    assert!(one.contains("bring.erp has no "), "{one}");
    assert_eq!(error(4), one);
    std::fs::remove_dir_all(&root).ok();
}

/// Builds with four tracks placed at once and `starts` called as each starts, keeping what is cached.
fn placed_with(
    store: &Store,
    game: &Game,
    starts: impl Fn(&str) + Send + Sync + 'static,
) -> std::thread::Result<crate::Result<Built>> {
    use crate::games::f1_25::build::tracks::{AT_ONCE, STARTS};
    AT_ONCE.set(Some(4));
    STARTS.set(Some(Arc::new(starts)));
    let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(store, "default", game)));
    AT_ONCE.set(None);
    STARTS.set(None);
    built
}

const EIGHT: [&str; 8] = [
    "aring", "bring", "cring", "dring", "ering", "fring", "gring", "hring",
];

#[test]
fn a_cancel_while_tracks_are_placed_starts_no_more_and_the_next_build_is_whole() {
    let (root, _pin, game, store) = tracks_in_groups("at-once-cancel");
    for code in EIGHT {
        add_track(&store, &root, code, &["mclaren"], 0);
    }
    let whole = placed_at_once(&store, &game, 1).unwrap();
    let files = files_of(&whole);
    std::fs::remove_dir_all(store.root.join("cache")).unwrap();

    let started = Arc::new(std::sync::Mutex::new(BTreeSet::new()));
    let (seen, data) = (Arc::clone(&started), store.root.clone());
    // The player cancels once the first four are all on their way, and none goes on before that. A cancel any earlier
    // could stop one of them before it starts, and the others would wait for it forever.
    let together = std::sync::Barrier::new(4);
    let cancelled = placed_with(&store, &game, move |code| {
        seen.lock().unwrap().insert(code.to_owned());
        if EIGHT[..4].contains(&code) {
            together.wait();
            if code == "bring" {
                crate::game_folder::busy::request_cancel(&data).unwrap();
            }
            together.wait();
        }
    })
    .unwrap();
    assert!(
        matches!(cancelled, Err(Error::Cancelled)),
        "{:?}",
        cancelled.err()
    );
    let first: BTreeSet<String> = EIGHT[..4].iter().map(|code| code.to_string()).collect();
    assert_eq!(*started.lock().unwrap(), first);

    crate::game_folder::busy::clear_cancel(&store.root);
    let next = placed_with(&store, &game, |_| {}).unwrap().unwrap();
    assert_eq!(next.lines, whole.lines);
    assert_eq!(next.warnings, whole.warnings);
    assert!(files_of(&next) == files);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_panic_while_tracks_are_placed_ends_the_build_and_the_next_one_is_whole() {
    let (root, _pin, game, store) = tracks_in_groups("at-once-panic");
    for code in EIGHT {
        add_track(&store, &root, code, &["mclaren"], 0);
    }
    let whole = placed_at_once(&store, &game, 1).unwrap();
    let files = files_of(&whole);
    std::fs::remove_dir_all(store.root.join("cache")).unwrap();

    let why = placed_with(&store, &game, |code| assert_ne!(code, "bring", "a broken track"))
        .map(|_| ())
        .unwrap_err();
    let why = why.downcast_ref::<String>().unwrap();
    assert!(why.contains("a broken track"), "{why}");

    let next = placed_with(&store, &game, |_| {}).unwrap().unwrap();
    assert_eq!(next.lines, whole.lines);
    assert!(files_of(&next) == files);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_track_is_placed_by_what_the_tracks_before_it_leave_in_the_plan() {
    use super::archives::install_ops;

    let (root, _pin, game, store) = tracks_in_groups("at-once-before");
    // `aring` replaces a stock track, so the tune's change to its AI data is left out, and with it the only
    // thing that reads the archive of `bring`.
    let (team, data) = stock_ai("aring", "mclaren");
    let common = "eaid://environment_package/tracks/aring/wep/aring_common.wep";
    for (rel, name) in [
        (team.clone(), data.as_str()),
        (crate::activation::place::stock_track_file("aring"), common),
    ] {
        let path = game.dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, archive_of("WEP", &[name], 1)).unwrap();
    }
    add_track(&store, &root, "aring", &["mclaren"], 0);
    add_track(&store, &root, "bring", &["lotus"], 0);
    // The AI groups of `Cring` stand for those of `cring` too: Windows takes both as one folder.
    add_track(&store, &root, "Cring", &["mclaren"], 0);
    add_track(&store, &root, "cring", &["mclaren"], 0);
    let main = crate::activation::place::track_file("bring");
    let copy = format!(
        r#"{{"op":"erp.copy-resource","from_erp":"{main}","erp":"{team}","resource":"{}","as":"{data}"}}"#,
        stock_ai("bring", "lotus").1
    );
    install_ops(&store, &root, "mod.tune", "Tune", &copy, &[]);

    let maps = store.root.join("cache/maps");
    let mut built = Vec::new();
    for at_once in [1, 4] {
        let one = placed_at_once(&store, &game, at_once).unwrap();
        assert!(
            one.warnings
                .iter()
                .any(|w| w.starts_with("Tune: its change to the AI data of mclaren is left out")),
            "{:?}",
            one.warnings
        );
        for rel in [&main, &stock_ai("bring", "lotus").0] {
            let src = one.plan.added.get(rel);
            assert!(
                src.is_some_and(|src| src.starts_with(&maps)),
                "nothing edits it, so it is split where it is placed: {rel} from {src:?}"
            );
        }
        let own_ai = |code: &str| {
            let line = format!("{code}: 1 team AI folder(s) go in archives of their own");
            one.lines.contains(&line)
        };
        assert!(own_ai("Cring") && !own_ai("cring"), "{:?}", one.lines);
        built.push((one.lines, one.warnings, one.plan.added));
    }
    assert_eq!(built[0], built[1]);
    std::fs::remove_dir_all(&root).ok();
}
