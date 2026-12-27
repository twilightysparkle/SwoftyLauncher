use super::*;

#[test]
fn a_track_keeps_its_stat_id_when_other_tracks_are_turned_off() {
    let all = sixteen();
    let mut store = Store::default();
    let first = track_build(&mut store, &refs(&all), &[]);
    assert_eq!(first["sokol"], STOCK_TRACKS + 9);
    let few: Vec<_> = all
        .iter()
        .filter(|(_, c)| c == "sokol" || c == "t2" || c == "t13")
        .cloned()
        .collect();
    let second = track_build(&mut store, &refs(&few), &[]);
    assert_eq!(second["sokol"], first["sokol"]);
    assert_eq!(second["t13"], first["t13"]);
    let only: Vec<_> = all.iter().filter(|(_, c)| c == "sokol").cloned().collect();
    assert_eq!(
        track_build(&mut store, &refs(&only), &[])["sokol"],
        first["sokol"]
    );
}

#[test]
fn a_turned_off_tracks_stat_id_is_never_given_to_another_track() {
    let all = sixteen();
    let mut store = Store::default();
    let first = track_build(&mut store, &refs(&all), &[]);
    let off: Vec<_> = all.iter().filter(|(_, c)| c == "t14").cloned().collect();
    let mut with_new = refs(&off);
    with_new.insert(0, ("mod.fresh", "fresh"));
    let second = track_build(&mut store, &with_new, &[]);
    assert!(!first.values().any(|id| *id == second["fresh"]));
    assert_ne!(second["fresh"], first["t14"]);
    assert_ne!(second["fresh"], first["t13"]);
    let again = track_build(&mut store, &refs(&all), &[]);
    assert_eq!(again["t13"], first["t13"]);
    assert_eq!(again["t14"], first["t14"]);
    let ids: BTreeSet<i64> = again.values().copied().collect();
    assert_eq!(ids.len(), again.len());
}

#[test]
fn a_track_without_a_kept_id_takes_the_id_the_last_build_gave_it() {
    let mut store = Store::default();
    let on = [("mod.sokol", "sokol"), ("mod.other", "other")];
    let got = track_build(&mut store, &on, &[("sokol", 48), ("other", 48)]);
    assert_eq!(got["sokol"], 48);
    assert_ne!(got["other"], 48);
    assert!(got["other"] >= STOCK_TRACKS);
}

#[test]
fn a_lent_track_id_is_the_one_the_build_gives_even_where_a_turned_off_track_keeps_it() {
    let mut store = Store::default();
    let own = track_build(
        &mut store,
        &[
            ("mod.lemans", "le_mans_2017"),
            ("track.bahrain_outer", "bahrain_outer"),
            ("mod.brhgp", "brhgp"),
        ],
        &[],
    );
    assert_eq!(own["le_mans_2017"], STOCK_TRACKS);
    assert_eq!(own["brhgp"], STOCK_TRACKS + 2);
    let host = Overrides {
        rows: BTreeMap::from([
            (
                "track.bahrain_outer".to_owned(),
                BTreeMap::from([(track_row("bahrain_outer"), STOCK_TRACKS)]),
            ),
            (
                "mod.brhgp".to_owned(),
                BTreeMap::from([(track_row("brhgp"), STOCK_TRACKS + 6)]),
            ),
        ]),
        ..Overrides::default()
    };
    let on = [("track.bahrain_outer", "bahrain_outer"), ("mod.brhgp", "brhgp")];
    let order: Vec<String> = on.iter().map(|(a, _)| (*a).to_owned()).collect();
    assert_eq!(store.lend(&host, &order), Ok(2));
    let lent = track_build(&mut store, &on, &[]);
    assert_eq!(lent["bahrain_outer"], STOCK_TRACKS);
    assert_eq!(lent["brhgp"], STOCK_TRACKS + 6);
    assert_eq!(store.lent_missed(None), None);
    assert!(!store.unsaved(), "row-ids.json keeps the player's own ids");
}

#[test]
fn a_row_the_game_has_takes_a_room_hosts_id_but_none_a_career_lends_its_host() {
    let lent = |career, id| {
        let mut store = Store::default();
        let host = Overrides {
            rows: BTreeMap::from([(
                "mod.hockenheim".to_owned(),
                BTreeMap::from([(track_row("hockenheim"), id)]),
            )]),
            career,
            ..Overrides::default()
        };
        store.lend(&host, &["mod.hockenheim".to_owned()]).unwrap();
        store.lent_track_id("mod.hockenheim", "hockenheim")
    };
    assert_eq!(
        Store::default().lent_track_id("mod.hockenheim", "hockenheim"),
        None
    );
    assert_eq!(lent(false, 70), Some(70));
    assert_eq!(lent(true, 70), None);
    for id in [-1, 0, 42, TRACK_STAT_MAX + 1, 300] {
        assert_eq!(lent(false, id), None, "no added track has {id}");
    }
    assert_eq!(lent(false, TRACK_STAT_MAX), Some(TRACK_STAT_MAX));
}

#[test]
fn a_lent_track_id_another_track_has_refuses_only_a_careers_build() {
    let on = [
        ("mod.lemans", "le_mans_2017"),
        ("track.bahrain_outer", "bahrain_outer"),
    ];
    let order: Vec<String> = on.iter().map(|(a, _)| (*a).to_owned()).collect();
    let lend = |career_host, id| {
        let mut store = Store::default();
        track_build(&mut store, &on, &[]);
        let host = Overrides {
            rows: BTreeMap::from([(
                "track.bahrain_outer".to_owned(),
                BTreeMap::from([(track_row("bahrain_outer"), id)]),
            )]),
            career: career_host,
            ..Overrides::default()
        };
        assert_eq!(store.lend(&host, &order), Ok(1));
        let ids = track_build(&mut store, &on, &[]);
        let holder = |id: i64| (id == 3).then(|| "leftover".to_owned());
        (ids, store.lent_missed(None), store.lent_missed(Some(&holder)))
    };
    // The id of a track the build adds: that one gives way.
    let (ids, room, career) = lend(false, STOCK_TRACKS);
    assert_eq!((room, career), (None, None));
    assert_eq!(ids["bahrain_outer"], STOCK_TRACKS);
    assert_ne!(ids["le_mans_2017"], STOCK_TRACKS);
    // The id of a row the game has: the lent track gets another.
    let (ids, room, career) = lend(false, 3);
    assert_eq!(room, None);
    let why = career.unwrap();
    assert!(
        why.contains("bahrain_outer") && why.contains("leftover"),
        "a career's guest: {why}"
    );
    assert!(ids["bahrain_outer"] >= STOCK_TRACKS && ids["bahrain_outer"] != ids["le_mans_2017"]);

    assert!(
        lend(true, 3).2.unwrap().contains("bahrain_outer"),
        "a career's host"
    );
}

#[test]
fn track_stat_ids_stay_within_what_the_game_reads() {
    let mut store = Store::default();
    let (id, _) = store
        .track_stat_id("mod.a", "a", Some(300), 250, &|_| false)
        .unwrap();
    assert_eq!(id, 250);
    let err = store.track_stat_id("mod.b", "b", None, 0, &|_| true).unwrap_err();
    assert!(err.contains("254"), "{err}");
}

#[test]
fn a_full_track_pool_lends_the_id_of_a_track_whose_addon_is_off() {
    let mut store = Store::default();
    for i in 0..=TRACK_STAT_MAX {
        store
            .track_stat_id(&format!("mod.t{i}"), "t", None, 0, &|_| false)
            .unwrap();
    }
    let off = store.get("mod.t7/tracks.Track/t").unwrap();
    let on: Vec<String> = (0..=TRACK_STAT_MAX)
        .filter(|i| *i != 7)
        .map(|i| format!("mod.t{i}"))
        .chain(["mod.new".to_owned()])
        .collect();
    store.building(on.clone());
    let before: Vec<i64> = (0..=TRACK_STAT_MAX)
        .filter(|i| *i != 7)
        .map(|i| store.get(&format!("mod.t{i}/tracks.Track/t")).unwrap())
        .collect();
    // The new track asks first: no track of the build has asked yet, and none of them lends its id.
    let (id, why) = store.track_stat_id("mod.new", "t", None, 0, &|_| false).unwrap();
    assert_eq!(id, off);
    assert!(why.contains("mod.t7"), "{why}");
    assert_eq!(store.get("mod.t7/tracks.Track/t"), None);
    let after: Vec<i64> = on
        .iter()
        .filter(|a| *a != "mod.new")
        .map(|a| store.track_stat_id(a, "t", None, 0, &|_| false).unwrap().0)
        .collect();
    assert_eq!(after, before);

    let mut full = Store::default();
    for i in 0..=TRACK_STAT_MAX {
        full.track_stat_id(&format!("mod.t{i}"), "t", None, 0, &|_| false)
            .unwrap();
    }
    full.building(
        (0..=TRACK_STAT_MAX)
            .map(|i| format!("mod.t{i}"))
            .chain(["mod.x".to_owned()]),
    );
    for i in 0..=TRACK_STAT_MAX {
        full.track_stat_id(&format!("mod.t{i}"), "t", None, 0, &|_| false)
            .unwrap();
    }
    let err = full.track_stat_id("mod.x", "t", None, 0, &|_| false).unwrap_err();
    assert!(err.contains("254"), "{err}");
}

#[test]
fn a_kept_track_id_that_stock_now_holds_moves_and_is_aliased() {
    let mut store = Store::default();
    store.track_stat_id("mod.a", "a", None, 46, &|_| false).unwrap();
    store.building(["mod.a".to_owned()]);
    let (id, why) = store
        .track_stat_id("mod.a", "a", None, 47, &|id| id == 46)
        .unwrap();
    assert_eq!(id, 47);
    assert!(why.contains("46"), "{why}");
    assert_eq!(store.get("mod.a/tracks.Track/a"), Some(47));
}

/// A build that holds 64 tracks after one that held more: a saved calendar names a track by its id.
#[test]
fn a_track_a_smaller_build_leaves_out_keeps_its_id() {
    let name = |i: i64| format!("mod.t{i}");
    let mut store = Store::default();
    for i in 0..100 {
        store.track_stat_id(&name(i), "t", None, 0, &|_| false).unwrap();
    }
    let ids = |s: &Store| -> Vec<Option<i64>> {
        (0..100)
            .map(|i| s.get(&format!("mod.t{i}/tracks.Track/t")))
            .collect()
    };
    let before = ids(&store);
    // Every addon is on, the build only takes the first 64 tracks, and a new track asks after them.
    store.building((0..100).map(name).chain(["mod.new".to_owned()]));
    for i in 0..64 {
        let (id, _) = store.track_stat_id(&name(i), "t", None, 0, &|_| false).unwrap();
        assert_eq!(Some(id), before[i as usize]);
    }
    let (new, _) = store.track_stat_id("mod.new", "t", None, 0, &|_| false).unwrap();
    assert!(!before.contains(&Some(new)));
    assert_eq!(ids(&store), before);
}

#[test]
fn an_id_names_the_track_that_has_it_for_the_profile_or_had_it_before() {
    let root = std::env::temp_dir().join(format!("swofty-track-owners-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let file = crate::row_ids::path(&root);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let doc = serde_json::json!({
        "version": 2,
        "rows": {
            "a.one/tracks.Track/one": { "id": 44, "from": "next" },
            "a.two/tracks.Track/two#2": { "id": 45, "from": "next" },
            "a.car/entrants.vehicles.vehicle/car": { "id": 45, "from": "next" },
        },
        "aliases": { "a.one/tracks.Track/one": [43, 45] },
        "profiles": { "p": { "rows": { "a.two/tracks.Track/two#2": { "id": 44, "from": "next" } } } },
    });
    std::fs::write(&file, doc.to_string()).unwrap();
    let key = |addon: &str, code: &str| TrackKey {
        addon: addon.into(),
        code: code.into(),
    };
    let any = track_owners(&root, "other");
    assert_eq!(
        any.now,
        [(44, key("a.one", "one")), (45, key("a.two", "two"))].into()
    );
    assert_eq!(any.before, [(43, key("a.one", "one"))].into());
    assert_eq!(track_owners(&root, "p").now, [(44, key("a.two", "two"))].into());
    assert_eq!(track_owners(&root.join("none"), "p"), TrackOwners::default());
    std::fs::remove_dir_all(&root).ok();
}
