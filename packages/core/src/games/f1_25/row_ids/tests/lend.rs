use super::*;

#[test]
fn a_tests_lend_never_reaches_a_build_in_another_test() {
    let host = Overrides {
        order: vec!["a".into()],
        ..Default::default()
    };
    lend(Some(host.clone()));
    let elsewhere = std::thread::spawn(lent).join().unwrap();
    assert_eq!((lent(), elsewhere), (Some(host), None));
    lend(None);
}

#[test]
fn the_hosts_order_fills_the_places_its_addons_held_and_is_part_of_the_cache_key() {
    let host = Overrides {
        order: vec!["c".into(), "a".into()],
        options: BTreeMap::from([(
            "a".to_owned(),
            BTreeMap::from([("laps".to_owned(), serde_json::json!(5))]),
        )]),
        ..Default::default()
    };
    let own: Vec<String> = ["a", "x", "c"].map(String::from).to_vec();
    assert_eq!(host.arranged(&own), ["c", "x", "a"]);
    assert!(!host.is_empty());
    let stamp = host.stamp(&own).unwrap();
    assert!(
        stamp.contains("room settings") && stamp.contains("laps"),
        "{stamp}"
    );
    assert_eq!(
        host.stamp(&["x".to_owned()]),
        None,
        "an addon outside the build adds nothing"
    );
    let other = Overrides {
        options: BTreeMap::from([(
            "a".to_owned(),
            BTreeMap::from([("laps".to_owned(), serde_json::json!(6))]),
        )]),
        ..host.clone()
    };
    assert_ne!(other.stamp(&own), host.stamp(&own));
}

#[test]
fn the_hosts_ids_are_used_for_one_build_and_never_written() {
    let (data, own) = players_store("lend-apply");
    assert_eq!(
        own.ids,
        BTreeMap::from([("a1".into(), 11), ("a2".into(), 12), ("b1".into(), 13)])
    );
    let before = std::fs::read(path(&data)).unwrap();
    let (mut store, _) = Store::load(&data, None, "default", None);
    let host = host_ids(&[("a", "a1", 21), ("a", "a2", 22), ("b", "b1", 23)]);
    assert_eq!(store.lend(&host, &order(&["a", "b"])), Ok(3));
    let lent = build(VEHICLES, 10, &[("a", &["a1", "a2"]), ("b", &["b1"])], store);
    assert_eq!(
        lent.ids,
        BTreeMap::from([("a1".into(), 21), ("a2".into(), 22), ("b1".into(), 23)])
    );
    assert_eq!(lent.store.lent_missed(None), None);
    lent.store.save(&data).unwrap();
    assert_eq!(
        std::fs::read(path(&data)).unwrap(),
        before,
        "row-ids.json is as the player's own build left it"
    );
    let (own_again, _) = Store::load(&data, None, "default", None);
    let again = build(VEHICLES, 10, &[("a", &["a1", "a2"]), ("b", &["b1"])], own_again);
    assert_eq!(
        again.ids, own.ids,
        "the next normal build has the player's own ids"
    );
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn two_addons_that_swap_ids_with_the_host_are_not_a_collision() {
    let (data, _) = players_store("lend-swap");
    let (mut store, _) = Store::load(&data, None, "default", None);
    let host = host_ids(&[("a", "a1", 13), ("b", "b1", 11)]);
    assert_eq!(store.lend(&host, &order(&["a", "b"])), Ok(2));
    let lent = build(VEHICLES, 10, &[("a", &["a1", "a2"]), ("b", &["b1"])], store);
    assert_eq!(lent.ids["a1"], 13);
    assert_eq!(lent.ids["b1"], 11);
    assert_eq!(lent.store.lent_missed(None), None);
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_row_the_build_no_longer_adds_gives_its_id_to_the_host() {
    let (data, _) = players_store("lend-stale");
    let before = std::fs::read(path(&data)).unwrap();
    let (mut store, _) = Store::load(&data, None, "default", None);
    let host = host_ids(&[("a", "a1", 13)]);
    assert_eq!(store.lend(&host, &order(&["a", "b"])), Ok(1));
    assert_eq!(
        store.lent_moved(),
        ["entrants.vehicles.vehicle/b1 of b (stat id 13)"]
    );
    let lent = build(VEHICLES, 10, &[("a", &["a1", "a2"]), ("b", &[])], store);
    assert_eq!(lent.ids["a1"], 13);
    assert_eq!(lent.store.lent_missed(None), None);
    lent.store.save(&data).unwrap();
    assert_eq!(
        std::fs::read(path(&data)).unwrap(),
        before,
        "row-ids.json keeps b1 at 13"
    );
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_row_the_build_adds_with_a_hosts_id_is_refused_and_one_of_an_addon_left_out_is_not() {
    let (data, _) = players_store("lend-collide");
    let (mut store, _) = Store::load(&data, None, "default", None);
    let host = host_ids(&[("a", "a1", 13)]);
    assert_eq!(store.lend(&host, &order(&["a", "b"])), Ok(1));
    let lent = build(VEHICLES, 10, &[("a", &["a1", "a2"]), ("b", &["b1"])], store);
    let err = lent.store.lent_missed(None).unwrap();
    assert!(
        err.contains("stat id 13") && err.contains("a1") && err.contains("b1 of b"),
        "{err}"
    );
    let (mut store, _) = Store::load(&data, None, "default", None);
    assert_eq!(store.lend(&host, &order(&["a"])), Ok(1));
    assert!(
        store.lent_moved().is_empty(),
        "a row of an addon left out is not reported"
    );
    let lent = build(VEHICLES, 10, &[("a", &["a1", "a2"])], store);
    assert_eq!(lent.ids["a1"], 13);
    assert_eq!(lent.store.lent_missed(None), None);
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_host_id_the_game_registry_holds_is_refused() {
    let data = data_dir("lend-pinned");
    let (mut store, _) = Store::load(&data, None, "default", None);
    store.pinned.insert(
        "entrants.vehicles.vehicle".into(),
        HashMap::from([(40, "a/a_record".to_owned())]),
    );
    let err = store
        .lend(&host_ids(&[("a", "a1", 40)]), &order(&["a"]))
        .unwrap_err();
    assert!(err.contains("registry record a/a_record"), "{err}");
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn the_hosts_registry_assignment_frees_the_local_id_for_its_database_row() {
    let data = data_dir("lend-registry-record");
    let file = crate::stdlib::reports::path(&data, crate::stdlib::reports::IDS);
    let local = r#"{"version":1,"ids":{"content.package":{"season/sw_2017":{"id":135}}}}"#;
    put(&file, local);
    let (mut store, _) = Store::load(&data, None, "default", None);
    let row = "entrants.entrant_lists.entrant_list/swp_f1_2022";
    let mut host = Overrides {
        rows: BTreeMap::from([("progressive".into(), BTreeMap::from([(row.into(), 135)]))]),
        registry: BTreeMap::from([(
            "season".into(),
            BTreeMap::from([("content.package:season/sw_2017".into(), 144)]),
        )]),
        ..Default::default()
    };
    let order = order(&["progressive", "season"]);
    assert_eq!(store.lend(&host, &order), Ok(1));
    let built = build(
        ("entrants.entrant_lists", "entrant_list"),
        1,
        &[("progressive", &["swp_f1_2022"])],
        store,
    );
    assert_eq!(built.ids["swp_f1_2022"], 135);
    assert_eq!(built.store.lent_missed(None), None);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), local);

    let (mut store, _) = Store::load(&data, None, "default", None);
    host.rows.get_mut("progressive").unwrap().insert(row.into(), 144);
    let err = store.lend(&host, &order).unwrap_err();
    assert!(err.contains("registry record season/sw_2017"), "{err}");
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_lent_id_an_outside_addon_pins_is_the_one_the_build_gives() {
    let data = data_dir("lend-pinned-build");
    let (mut store, _) = Store::load(&data, None, "default", None);
    store.pinned.insert(
        "entrants.vehicles.vehicle".into(),
        HashMap::from([(13, "z.indycar/z_record".to_owned())]),
    );
    assert_eq!(store.lend(&host_ids(&[("a", "a1", 13)]), &order(&["a"])), Ok(1));
    let lent = build(VEHICLES, 10, &[("a", &["a1", "a2"])], store);
    assert_eq!(lent.ids["a1"], 13);
    assert_eq!(lent.store.lent_missed(None), None);
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_host_id_held_by_a_registry_record_of_an_addon_outside_the_build_is_lent() {
    let data = data_dir("lend-pinned-off");
    let (mut store, _) = Store::load(&data, None, "default", None);
    store.pinned.insert(
        "entrants.vehicles.vehicle".into(),
        HashMap::from([(40, "z.indycar/z_record".to_owned())]),
    );
    assert_eq!(store.lend(&host_ids(&[("a", "a1", 40)]), &order(&["a"])), Ok(1));
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn the_cache_key_names_only_the_overrides_of_addons_in_the_build() {
    let host = host_ids(&[("a", "a1", 21), ("z", "z1", 5)]);
    let with = host.stamp(&order(&["a", "b"])).unwrap();
    assert!(
        with.contains("a/entrants.vehicles.vehicle/a1") && !with.contains("z1"),
        "{with}"
    );
    assert_ne!(
        Some(with),
        host_ids(&[("a", "a1", 22)]).stamp(&order(&["a", "b"]))
    );
    assert_eq!(host.stamp(&order(&["b"])), None);
    assert_eq!(Overrides::default().stamp(&order(&["a"])), None);
}

#[test]
fn a_lent_row_leaves_the_id_aliases_alone() {
    let (data, _) = players_store("lend-aliases");
    let (mut store, _) = Store::load(&data, None, "default", None);
    let key = key("a", VEHICLES, "a1");
    store.claimed.insert(key.clone());
    store.aliases.insert(key.clone(), BTreeSet::from([5]));
    assert!(
        store
            .id_aliases()
            .tables
            .get("vehicles")
            .is_some_and(|t| t.get(&5) == Some(&11))
    );
    store
        .lend(&host_ids(&[("a", "a1", 21)]), &order(&["a", "b"]))
        .unwrap();
    assert!(store.id_aliases().is_empty(), "{:?}", store.id_aliases());
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn the_hosts_registry_ids_become_the_cores_room_file_for_the_addons_in_the_build() {
    let lent = Overrides {
        registry: BTreeMap::from([
            (
                "a".to_owned(),
                BTreeMap::from([
                    ("content.package:a/season".to_owned(), 116),
                    ("content.package.scenario:a/season".to_owned(), 26),
                ]),
            ),
            (
                "gone".to_owned(),
                BTreeMap::from([("vehicle:gone/car".to_owned(), 9)]),
            ),
        ]),
        ..Default::default()
    };
    assert!(!lent.is_empty());
    assert_eq!(
        lent.room_stat_ids(&order(&["a", "b"])).unwrap(),
        serde_json::json!({
            "version": 1,
            "ids": {
                "content.package": { "a/season": 116 },
                "content.package.scenario": { "a/season": 26 }
            }
        })
    );
    assert!(lent.room_stat_ids(&order(&["b"])).is_none());
    let stamp = lent.stamp(&order(&["a"])).unwrap();
    assert!(stamp.contains("116"), "{stamp}");
    assert_ne!(lent.stamp(&order(&["a"])), lent.stamp(&order(&["gone"])));
    let newer = Overrides {
        registry: BTreeMap::from([("a".to_owned(), BTreeMap::new())]),
        ..Default::default()
    };
    assert!(lent.merged(newer).registry["a"].is_empty());
}

#[test]
fn overrides_round_trip_through_their_file() {
    let data = data_dir("lend-file");
    let file = data.join("room.json");
    let host = host_ids(&[("a", "a1", 21)]);
    host.write(&file).unwrap();
    assert_eq!(Overrides::read(&file).unwrap(), host);
    assert_eq!(
        Overrides::read(&data.join("none.json")).unwrap(),
        Overrides::default()
    );
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_row_that_sets_its_own_id_takes_the_hosts() {
    let data = data_dir("lend-set-id");
    let rows: &[(&str, &[&str])] = &[("season", &["car_a@700", "car_b@703", "car_c@704"])];
    let (own, _) = Store::load(&data, None, "default", None);
    let own = build(VEHICLES, 10, rows, own);
    assert_eq!(
        own.ids,
        BTreeMap::from([
            ("car_a".into(), 700),
            ("car_b".into(), 703),
            ("car_c".into(), 704)
        ])
    );
    let (mut store, _) = Store::load(&data, None, "default", None);
    let host = host_ids(&[
        ("season", "car_a", 700),
        ("season", "car_b", 844),
        ("season", "car_c", 845),
    ]);
    assert_eq!(store.lend(&host, &order(&["season"])), Ok(3));
    let lent = build(VEHICLES, 10, rows, store);
    assert_eq!(
        lent.ids,
        BTreeMap::from([
            ("car_a".into(), 700),
            ("car_b".into(), 844),
            ("car_c".into(), 845)
        ]),
        "{:?}",
        lent.lines
    );
    assert!(
        lent.lines
            .iter()
            .any(|l| l.contains("stat_id 703 is 844 at the room's host; stat_id 844")),
        "{:?}",
        lent.lines
    );
    assert_eq!(lent.store.lent_missed(None), None);
    lent.store.save(&data).unwrap();
    let (again, _) = Store::load(&data, None, "default", None);
    assert_eq!(build(VEHICLES, 10, rows, again).ids, own.ids);
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_row_keeps_the_id_it_sets_where_the_host_kept_it_and_the_player_moved_it() {
    let data = data_dir("lend-set-id-host-kept");
    let (mut store, _) = Store::load(&data, None, "default", None);
    let pin = HashMap::from([(703, "z.other/car".to_owned())]);
    store
        .pinned
        .insert("entrants.vehicles.vehicle".into(), pin.clone());
    let rows: &[(&str, &[&str])] = &[("season", &["car_b@703"])];
    let own = build(VEHICLES, 10, rows, store);
    assert_ne!(own.ids["car_b"], 703, "another season installed here holds 703");
    let (mut store, _) = Store::load(&data, None, "default", None);
    store.pinned.insert("entrants.vehicles.vehicle".into(), pin);
    assert_eq!(
        store.lend(&host_ids(&[("season", "car_b", 703)]), &order(&["season"])),
        Ok(1)
    );
    assert_eq!(build(VEHICLES, 10, rows, store).ids["car_b"], 703);
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn only_cars_the_finished_game_files_number_otherwise_are_missed() {
    let mut host = host_ids(&[
        ("season", "car_a", 844),
        ("season", "car_b", 845),
        ("off", "car", 9),
    ]);
    host.rows
        .get_mut("season")
        .unwrap()
        .insert("entrants.teams.team/team_a".into(), 700);
    let built = |a: i64, b: i64| {
        BTreeMap::from([(
            "season".to_owned(),
            BTreeMap::from([
                ("entrants.vehicles.vehicle/car_a".to_owned(), a),
                ("entrants.vehicles.vehicle/car_b".to_owned(), b),
                ("entrants.teams.team/team_a".to_owned(), 1),
            ]),
        )])
    };
    let order = order(&["season", "off"]);
    assert!(host.cars_missed(&order, &built(844, 845)).is_empty());
    assert_eq!(
        host.cars_missed(&order, &built(844, 703)),
        BTreeMap::from([("season".to_owned(), 1)])
    );
    assert!(host.cars_missed(&[], &built(1, 2)).is_empty());
}

#[test]
fn a_hosts_id_another_row_sets_stays_with_that_row() {
    let data = data_dir("lend-set-id-taken");
    let first: &[(&str, &[&str])] = &[("other", &["held@844"]), ("season", &["car_b@703"])];
    let last: &[(&str, &[&str])] = &[("season", &["car_b@703"]), ("other", &["held@844"])];
    for addons in [first, last] {
        let (mut store, _) = Store::load(&data, None, "default", None);
        let host = host_ids(&[("season", "car_b", 844)]);
        assert_eq!(store.lend(&host, &order(&["season", "other"])), Ok(1));
        let built = build(VEHICLES, 10, addons, store);
        assert_eq!(built.ids["held"], 844, "{:?}", built.lines);
        assert_eq!(built.ids["car_b"], 703, "{:?}", built.lines);
        assert_eq!(built.store.lent_missed(None), None);
    }
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_row_that_moves_off_an_id_the_host_lends_keeps_every_link() {
    let data = data_dir("lend-set-id-links");
    let (mut store, _) = Store::load(&data, None, "default", None);
    let host = host_ids(&[("season", "car_a", 844), ("season", "car_b", 845)]);
    assert_eq!(store.lend(&host, &order(&["season"])), Ok(2));
    let mut gvdb = db(VEHICLES, 10);
    let features = Features::default();
    let opt_in = BTreeSet::new();
    let mut p = Planner::new(&features, &opt_in);
    p.add_fields(
        "season",
        BTreeMap::from([(
            "entrants.vehicles.vehicle".to_owned(),
            vec!["_metadata_".to_owned(), "stat_id".to_owned()],
        )]),
    );
    for json in [
        r#"{"op":"db.add-row","table":"entrants.vehicles","from":"entrants.vehicles.vehicle_0","set":{"_metadata_":"car_a","stat_id":"703"}}"#,
        r#"{"op":"db.add-row","table":"entrants.vehicles","from":"entrants.vehicles.vehicle_0","set":{"_metadata_":"car_b","stat_id":"844"}}"#,
        r#"{"op":"db.set","select":"entrants.vehicles.vehicle[stat_id=703]","field":"_metadata_","value":"a_found"}"#,
        r#"{"op":"db.set","select":"entrants.vehicles.vehicle[stat_id=844]","field":"_metadata_","value":"b_found"}"#,
    ] {
        p.push(Op {
            op: serde_json::from_str(json).unwrap(),
            origin: Origin {
                addon: "season".to_owned(),
                item: None,
            },
        });
    }
    p.keep_row_ids(store);
    let stock = gvdb.records.iter().map(|r| r.key).collect();
    p.apply_db_report(&mut gvdb, &stock, &HashSet::new(), &mut DbReport::default())
        .unwrap();
    let row = |i: usize| {
        let field = |f: &str| {
            gvdb.get_text(&format!("entrants.vehicles.vehicle_{i}.{f}"))
                .unwrap()
        };
        (field("_metadata_"), field("stat_id"))
    };
    assert_eq!(row(1), ("a_found".to_owned(), "844".to_owned()));
    assert_eq!(row(2), ("b_found".to_owned(), "845".to_owned()));
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_career_made_with_the_ids_an_addon_sets_keeps_them_on_the_host_and_the_partner() {
    let data = data_dir("lend-set-id-career");
    let rows: &[(&str, &[&str])] = &[("season", &["car_b@703", "car_c@704"])];
    let career = host_ids(&[("season", "car_b", 703), ("season", "car_c", 704)]);
    for other_season in [false, true] {
        let (mut store, _) = Store::load(&data, None, "default", None);
        if other_season {
            store.pinned.insert(
                "entrants.vehicles.vehicle".into(),
                HashMap::from([(703, "z.other/car".to_owned())]),
            );
        }
        assert_eq!(store.lend(&career, &order(&["season"])), Ok(2));
        let built = build(VEHICLES, 10, rows, store);
        assert_eq!(
            (built.ids["car_b"], built.ids["car_c"]),
            (703, 704),
            "{:?}",
            built.lines
        );
        assert_eq!(built.store.lent_missed(None), None);
    }
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_driver_that_sets_its_own_id_takes_the_hosts() {
    let data = data_dir("lend-set-id-driver");
    let (mut store, _) = Store::load(&data, None, "default", None);
    let host = Overrides {
        rows: BTreeMap::from([(
            "classic".to_owned(),
            BTreeMap::from([("entrants.drivers.driver/nasr".to_owned(), 464)]),
        )]),
        ..Default::default()
    };
    assert_eq!(store.lend(&host, &order(&["classic"])), Ok(1));
    let built = build(DRIVERS, 100, &[("classic", &["nasr@225"])], store);
    assert_eq!(built.ids["nasr"], 464, "{:?}", built.lines);
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_careers_ids_push_the_hosts_own_row_to_one_no_row_of_the_career_has() {
    let (data, own) = players_store("lend-career");
    assert_eq!(own.ids["b1"], 13);
    let (mut store, _) = Store::load(&data, None, "default", None);
    let career = Overrides {
        career: true,
        ..host_ids(&[
            ("a", "a1", 13),
            ("a", "a2", 12),
            ("gone", "g1", 14),
            ("gone", "g2", 15),
        ])
    };
    assert_eq!(store.lend(&career, &order(&["a", "b"])), Ok(2));
    let lent = build(VEHICLES, 10, &[("a", &["a1", "a2"]), ("b", &["b1"])], store);
    assert_eq!(lent.store.lent_missed(None), None);
    assert_eq!((lent.ids["a1"], lent.ids["a2"]), (13, 12));
    let b1 = lent.ids["b1"];
    assert!(![12, 13, 14, 15].contains(&b1), "b1 took {b1}");

    let host = Overrides {
        career: false,
        ..career.clone()
    };
    let both = order(&["a", "b"]);
    assert_ne!(career.stamp(&both), host.stamp(&both));
    assert_eq!(host.stamp(&order(&["b"])), None);
    assert!(career.stamp(&order(&["b"])).is_some());
    assert!(!serde_json::to_string(&host).unwrap().contains("career"));
    std::fs::remove_dir_all(&data).ok();
}
