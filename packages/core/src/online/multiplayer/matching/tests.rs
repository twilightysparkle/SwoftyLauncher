use std::cell::RefCell;
use std::collections::BTreeMap;

use serde_json::json;

use super::*;
use crate::online::multiplayer::types::{CareerKind, MY_TEAM_EXISTING_ADDON, PROGRESSIVE_ADDON, RoomAddon};

fn sha(c: char) -> String {
    c.to_string().repeat(64)
}

fn version(v: &str, sha256: &str, size: u64) -> catalog::Version {
    catalog::Version {
        version: semver::Version::parse(v).unwrap(),
        launcher: None,
        game: "f1_25".into(),
        size,
        sha256: sha256.into(),
        url: format!("http://localhost/{v}"),
        published_at: String::new(),
        changelog: String::new(),
        native: false,
        yanked: false,
        coop: false,
        platforms: Vec::new(),
        requires: Some(Vec::new()),
    }
}

fn listed(id: &str, name: &str, versions: Vec<catalog::Version>) -> Addon {
    Addon {
        id: id.into(),
        name: name.into(),
        author: "a".into(),
        summary: String::new(),
        description: String::new(),
        category: None,
        kind: Vec::new(),
        homepage: None,
        repository: None,
        icon: None,
        publisher: None,
        publishers: Vec::new(),
        downloads: 0,
        downloads_30d: 0,
        comments: 0,
        coop_only: false,
        subcategories: Vec::new(),
        stars: 0,
        level_content: false,
        trend: None,
        created_at: String::new(),
        updated_at: String::new(),
        latest: versions.first().cloned(),
        versions,
        media: Vec::new(),
    }
}

fn host(id: &str, name: &str, v: &str, registry: Option<&str>, order: Option<usize>) -> HostAddon {
    HostAddon {
        id: id.into(),
        name: name.into(),
        version: semver::Version::parse(v).unwrap(),
        registry: registry.map(str::to_owned),
        content: None,
        order,
        builtin: false,
    }
}

fn have(v: &str, from: Option<&str>) -> Have {
    Have {
        version: semver::Version::parse(v).unwrap(),
        from: from.map(str::to_owned),
    }
}

fn exe(sha: &str) -> HostGame<'_> {
    HostGame {
        exe_sha256: Some(sha),
        version: None,
    }
}

fn own(have: &[(&str, Have)], catalog: Vec<Addon>) -> Own {
    Own {
        launcher: "1.10.14".into(),
        exe_sha256: Some(sha('e')),
        game_version: None,
        dlc: None,
        have: have.iter().map(|(id, h)| ((*id).to_owned(), h.clone())).collect(),
        catalog,
    }
}

fn manifest(id: &str, v: &str, requires: &[&str], cosmetic: bool) -> AddonManifest {
    let requires: Vec<serde_json::Value> = requires
        .iter()
        .map(|id| json!({ "id": id, "version": "*" }))
        .collect();
    let mut doc = json!({
        "schema_version": 1,
        "id": id,
        "name": format!("{id} name"),
        "version": v,
        "author": "a",
        "compat": { "game": "f1_25" },
        "requires": requires,
    });
    if cosmetic {
        doc["multiplayer"] = json!("cosmetic");
    }
    serde_json::from_value(doc).unwrap()
}

fn installed(list: &[AddonManifest]) -> BTreeMap<String, AddonManifest> {
    list.iter().map(|m| (m.id.clone(), m.clone())).collect()
}

#[test]
fn an_addon_installed_at_the_hosts_version_needs_nothing() {
    let plan = plan(
        &[host("x.a", "A", "1.0.0", Some(&sha('a')), Some(0))],
        Some("1.10.14"),
        exe(&sha('e')),
        None,
        &own(&[("x.a", have("1.0.0", Some(&sha('a'))))], Vec::new()),
    );
    assert_eq!(plan, Plan::default());
}

#[test]
fn a_missing_addon_installs_from_the_addon_browser_when_it_lists_the_hosts_copy() {
    let season = listed("x.s", "SWOFTY 2012", vec![version("1.2.0", &sha('b'), 40 << 20)]);
    let plan = plan(
        &[host("x.s", "SWOFTY 2012", "1.2.0", Some(&sha('b')), Some(1))],
        None,
        HostGame::default(),
        None,
        &own(&[], vec![season]),
    );
    assert!(plan.blockers.is_empty());
    assert_eq!(plan.installs.len(), 1);
    assert_eq!(plan.installs[0].name(), "SWOFTY 2012");
    assert_eq!(plan.installs[0].replaces, None);
    assert_eq!(plan.bytes(), 40 << 20);
}

#[test]
fn another_version_installs_the_hosts_and_replaces_the_players_copy() {
    let dm = listed(
        "x.dm",
        "Driver Manager",
        vec![version("0.1.4", &sha('d'), 1), version("0.1.3", &sha('c'), 1)],
    );
    let plan = plan(
        &[host("x.dm", "Driver Manager", "0.1.3", Some(&sha('c')), None)],
        None,
        HostGame::default(),
        None,
        &own(&[("x.dm", have("0.1.4", Some(&sha('d'))))], vec![dm]),
    );
    assert_eq!(plan.installs.len(), 1);
    assert_eq!(plan.installs[0].version.version, semver::Version::new(0, 1, 3));
    assert_eq!(plan.installs[0].replaces, Some(semver::Version::new(0, 1, 4)));
}

#[test]
fn the_same_version_from_another_download_is_reinstalled_only_when_the_hosts_is_listed() {
    let a = listed("x.a", "A", vec![version("1.0.0", &sha('a'), 1)]);
    let mine = [("x.a", have("1.0.0", Some(&sha('z'))))];
    let wanted = [host("x.a", "A", "1.0.0", Some(&sha('a')), None)];
    let listed_plan = plan(&wanted, None, HostGame::default(), None, &own(&mine, vec![a]));
    assert_eq!(listed_plan.installs.len(), 1);
    let unlisted = plan(&wanted, None, HostGame::default(), None, &own(&mine, Vec::new()));
    assert_eq!(
        unlisted,
        Plan::default(),
        "the module's comparison warns of that copy instead"
    );
}

#[test]
fn an_addon_the_addon_browser_does_not_list_at_the_hosts_version_blocks_the_match() {
    let a = listed("x.a", "A", vec![version("2.0.0", &sha('a'), 1)]);
    let other = listed("x.b", "B", vec![version("1.0.0", &sha('9'), 1)]);
    let plan = plan(
        &[
            host("x.a", "A", "1.0.0", Some(&sha('a')), None),
            host("x.b", "B", "1.0.0", Some(&sha('b')), None),
            host("x.file", "From a file", "1.0.0", None, None),
        ],
        None,
        HostGame::default(),
        None,
        &own(&[], vec![a, other]),
    );
    assert!(plan.installs.is_empty());
    let why: Vec<(&str, Unlisted)> = plan
        .blockers
        .iter()
        .map(|b| match b {
            Blocker::Addon { name, why, .. } => (name.as_str(), *why),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        why,
        [
            ("A", Unlisted::NotListed),
            ("B", Unlisted::OtherCopy),
            ("From a file", Unlisted::NotListed)
        ]
    );
}

#[test]
fn the_ea_and_steam_copies_of_one_game_version_match() {
    let (steam, ea) = (sha('e'), sha('f'));
    let mut me = own(&[], Vec::new());
    me.game_version = Some("1.0.145.2472".into());
    let ea_host = HostGame {
        exe_sha256: Some(&ea),
        version: Some("1.0.145.2472"),
    };
    assert!(plan(&[], None, ea_host, None, &me).blockers.is_empty());
    let host = HostPrint {
        exe_sha256: ea.clone(),
        game_version: Some("1.0.145.2472".into()),
        ..HostPrint::default()
    };
    assert!(plan_for(&host, &me).blockers.is_empty());
    let older = HostGame {
        exe_sha256: Some(&steam),
        version: Some("1.0.141.7865"),
    };
    assert_eq!(plan(&[], None, older, None, &me).blockers, [Blocker::Game]);
    assert_eq!(plan(&[], None, exe(&ea), None, &me).blockers, [Blocker::Game]);
    me.game_version = None;
    assert_eq!(plan(&[], None, ea_host, None, &me).blockers, [Blocker::Game]);
}

#[test]
fn another_launcher_or_game_build_blocks_the_match() {
    let me = own(&[], Vec::new());
    let other = plan(&[], Some("1.10.12"), exe(&sha('f')), None, &me);
    assert_eq!(
        other.blockers,
        [
            Blocker::Launcher {
                host: "1.10.12".into(),
                host_older: true
            },
            Blocker::Game
        ]
    );
    for (host, host_older) in [("1.10.15", false), ("1.9.20", true), ("dev", false)] {
        assert_eq!(
            plan(&[], Some(host), HostGame::default(), None, &me).blockers,
            [Blocker::Launcher {
                host: host.into(),
                host_older
            }],
            "{host}"
        );
    }
    assert!(
        plan(&[], Some("1.10.14"), exe(&sha('E')), None, &me)
            .blockers
            .is_empty()
    );
    let mut core = host(CORE_ID, "Core", "9.0.0", None, Some(0));
    core.builtin = true;
    let builtin = plan(&[core], None, HostGame::default(), None, &me);
    assert!(matches!(builtin.blockers[..], [Blocker::Builtin { .. }]));
}

#[test]
fn a_room_listing_with_versions_reads_as_the_hosts_addons() {
    let mut a = RoomAddon {
        id: "x.a".into(),
        name: "A".into(),
        version: Some("1.2.0".into()),
        registry: Some(sha('a')),
        order: Some(3),
        builtin: false,
    };
    let listing = RoomAddons {
        count: 1,
        list: vec![a.clone()],
        ..RoomAddons::default()
    };
    let read = listed_addons(&listing).unwrap();
    assert_eq!(read, [host("x.a", "A", "1.2.0", Some(&sha('a')), Some(3))]);
    a.version = None;
    let old = RoomAddons {
        count: 1,
        list: vec![a],
        ..RoomAddons::default()
    };
    assert!(listed_addons(&old).is_none(), "a server that lists no versions");
    assert!(listed_addons(&RoomAddons::default()).is_none());
}

fn two_installs() -> (Plan, Vec<Addon>) {
    let a = listed("x.a", "A", vec![version("1.0.0", &sha('a'), 10)]);
    let b = listed("x.b", "B", vec![version("2.0.0", &sha('b'), 30)]);
    let p = plan(
        &[
            host("x.a", "A", "1.0.0", Some(&sha('a')), Some(0)),
            host("x.b", "B", "2.0.0", Some(&sha('b')), Some(1)),
        ],
        None,
        HostGame::default(),
        None,
        &own(&[], vec![a.clone(), b.clone()]),
    );
    (p, vec![a, b])
}

#[test]
fn installs_run_one_by_one_and_report_addons_and_bytes() {
    let (plan, latest) = two_installs();
    let seen = RefCell::new(Vec::new());
    let done = RefCell::new(Vec::new());
    install_all(
        &plan,
        &latest,
        &semver::Version::new(1, 10, 14),
        &|a, v, bytes| {
            bytes(v.size / 2);
            done.borrow_mut().push(a.id.clone());
            Ok(())
        },
        &|p| seen.borrow_mut().push((p.done, p.total, p.bytes, p.total_bytes)),
    )
    .unwrap();
    assert_eq!(done.into_inner(), ["x.a", "x.b"]);
    let seen = seen.into_inner();
    assert_eq!(seen.first(), Some(&(0, 2, 0, 40)));
    assert!(seen.contains(&(0, 2, 5, 40)));
    assert!(seen.contains(&(1, 2, 25, 40)));
    assert_eq!(seen.last(), Some(&(2, 2, 40, 40)));
}

#[test]
fn an_install_the_addon_browser_no_longer_lists_or_lists_another_copy_of_fails_before_downloading() {
    let (plan, mut latest) = two_installs();
    let downloads = RefCell::new(0);
    let fake = |_: &Addon, _: &catalog::Version, _: &dyn Fn(u64)| {
        *downloads.borrow_mut() += 1;
        Ok(())
    };
    let launcher = semver::Version::new(1, 10, 14);
    latest[1].versions = vec![version("2.0.0", &sha('x'), 30)];
    latest[1].latest = latest[1].versions.first().cloned();
    let err = install_all(&plan, &latest, &launcher, &fake, &|_| {}).unwrap_err();
    assert_eq!(err, "Discover's B 2.0.0 is no longer the host's copy");
    assert_eq!(*downloads.borrow(), 1, "A went in before B failed");
    latest.remove(1);
    let err = install_all(&plan, &latest, &launcher, &fake, &|_| {}).unwrap_err();
    assert_eq!(err, "Discover no longer lists B 2.0.0");
}

#[test]
fn a_failed_download_names_the_addon_and_a_retry_runs_the_plan_again() {
    let (plan, latest) = two_installs();
    let launcher = semver::Version::new(1, 10, 14);
    let fail = RefCell::new(true);
    let install = |a: &Addon, _: &catalog::Version, _: &dyn Fn(u64)| {
        if a.id == "x.b" && *fail.borrow() {
            return Err("the download's SHA-256 is not the listed one".to_owned());
        }
        Ok(())
    };
    let err = install_all(&plan, &latest, &launcher, &install, &|_| {}).unwrap_err();
    assert_eq!(err, "B 2.0.0: the download's SHA-256 is not the listed one");
    *fail.borrow_mut() = false;
    assert!(install_all(&plan, &latest, &launcher, &install, &|_| {}).is_ok());
}

#[test]
fn the_room_profile_turns_on_exactly_the_hosts_addons_in_the_hosts_order_with_its_options() {
    let all = installed(&[
        manifest(CORE_ID, "1.0.0", &[], false),
        manifest("x.season", "1.2.0", &[], false),
        manifest("x.career", "1.0.0", &["x.season"], false),
        manifest("x.extra", "1.0.0", &[], false),
        manifest("x.old", "0.9.0", &[], false),
        manifest("x.hud", "1.0.0", &[], true),
        manifest("x.needy", "1.0.0", &["x.gone"], false),
    ]);
    let wanted = [
        host("x.career", "Career", "1.0.0", None, Some(2)),
        host("x.season", "Season", "1.2.0", None, Some(1)),
        host("x.old", "Old", "1.0.0", None, Some(3)),
        host("x.needy", "Needy", "1.0.0", None, None),
    ];
    let mut options = BTreeMap::new();
    options.insert(
        "x.career".to_owned(),
        BTreeMap::from([("laps".to_owned(), json!(5))]),
    );
    options.insert(
        "x.extra".to_owned(),
        BTreeMap::from([("on".to_owned(), json!(true))]),
    );
    let mut kept = Profile::new(ROOM_PROFILE);
    kept.state.insert("x.season".into(), json!({"built": 1}));
    let p = room_profile(
        &wanted,
        &options,
        &["x.hud".into(), "x.extra".into()],
        &all,
        Some(&kept),
    );
    assert_eq!(p.name, ROOM_PROFILE);
    let on: Vec<&str> = p.enabled().collect();
    assert_eq!(on, [CORE_ID, "x.season", "x.career", "x.hud"]);
    assert!(p.has("x.extra") && p.has("x.old"), "the rest are listed, off");
    assert_eq!(p.options.keys().collect::<Vec<_>>(), ["x.career"]);
    assert_eq!(p.options["x.career"]["laps"], json!(5));
    assert_eq!(p.state, kept.state);
    assert!(crate::profile::resolver::resolve(&p, &all).is_ok());
}

#[test]
fn a_matched_profile_keeps_the_players_own_cosmetic_option_values() {
    let slider = |id: &str, cosmetic: bool| {
        let mut o = json!({ "id": id, "type": "slider", "min": 1, "max": 10, "step": 1, "default": 5, "binds": "native" });
        if cosmetic {
            o["multiplayer"] = json!("cosmetic");
        }
        o
    };
    let with = |id: &str, cosmetic: bool, options: serde_json::Value| {
        let mut doc = serde_json::to_value(manifest(id, "1.0.0", &[], cosmetic)).unwrap();
        doc["options"] = options;
        serde_json::from_value::<AddonManifest>(doc).unwrap()
    };
    let mut kerbs = slider("kerbs", true);
    kerbs["binds"] = json!("db");
    let values = |list: &[(&str, i32)]| -> BTreeMap<String, serde_json::Value> {
        list.iter().map(|(id, v)| ((*id).to_owned(), json!(v))).collect()
    };
    let all = installed(&[
        manifest(CORE_ID, "1.0.0", &[], false),
        with(
            "x.season",
            false,
            json!([
                slider("laps", false),
                slider("wear", false),
                slider("hud", true),
                slider("lights", true),
                kerbs
            ]),
        ),
        with("x.mouse", true, json!([slider("sensitivity", false)])),
        with("x.look", true, json!([slider("size", false)])),
        with("x.off", true, json!([slider("size", false)])),
    ]);
    let mut own = Profile::new("mine");
    own.options = BTreeMap::from([
        (
            "x.season".to_owned(),
            values(&[("laps", 9), ("wear", 9), ("hud", 2), ("lights", 9), ("kerbs", 9)]),
        ),
        ("x.mouse".to_owned(), values(&[("sensitivity", 8)])),
        ("x.look".to_owned(), values(&[("size", 4)])),
        ("x.off".to_owned(), values(&[("size", 3)])),
    ]);
    let given = BTreeMap::from([
        ("x.season".to_owned(), values(&[("laps", 7), ("lights", 1)])),
        ("x.look".to_owned(), values(&[("size", 6)])),
    ]);
    let wanted = vec![
        host("x.season", "Season", "1.0.0", None, Some(1)),
        host("x.look", "Look", "1.0.0", None, Some(2)),
    ];
    let set = CareerProfile {
        rev: 1,
        addons: wanted.clone(),
        options: given.clone(),
    };
    let mine = ["x.mouse".to_owned(), "x.look".to_owned()];
    for mut p in [
        room_profile(&wanted, &given, &mine, &all, None),
        career_profile(&set, &[], &mine, &all, None),
    ] {
        keep_own_options(&mut p, &own, &all);
        assert_eq!(
            p.options["x.season"],
            values(&[("laps", 7), ("hud", 2), ("lights", 1)]),
            "given values stay, a gameplay or database option without one keeps its default, another cosmetic one is the player's"
        );
        assert_eq!(p.options["x.mouse"], values(&[("sensitivity", 8)]));
        assert_eq!(
            p.options["x.look"],
            values(&[("size", 4)]),
            "cosmetic, in the host's list too"
        );
        assert!(!p.options.contains_key("x.off"), "an addon that isn't on");
    }
}

/// An addon with an option of each sort a career takes from the host or leaves alone.
fn with_options(id: &str) -> AddonManifest {
    let slider = |id: &str, more: serde_json::Value| {
        let mut o = json!({ "id": id, "type": "slider", "label": id.to_uppercase(), "min": 1, "max": 30, "step": 1,
            "default": 15, "binds": "db" });
        o.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        o
    };
    let mut doc = serde_json::to_value(manifest(id, "1.0.0", &[], false)).unwrap();
    doc["options"] = json!([
        slider("minutes", json!({})),
        slider("wear", json!({ "binds": "native" })),
        slider("view", json!({ "binds": "native", "multiplayer": "cosmetic" })),
        slider("probe", json!({ "binds": "native", "hidden": true })),
        slider("start", json!({ "binds": "native" })),
        { "id": "mode", "type": "choice", "values": ["short", "long"], "default": "short", "binds": "db" },
        { "id": "key", "type": "keybind", "default": "none", "binds": "native" },
        { "id": "open", "type": "action", "binds": "native" },
    ]);
    doc["career_setup"] = json!({ "route": "x", "options": ["start"] });
    serde_json::from_value(doc).unwrap()
}

fn given(values: &serde_json::Value) -> BTreeMap<String, serde_json::Value> {
    serde_json::from_value(values.clone()).unwrap()
}

#[test]
fn a_career_takes_the_hosts_values_that_count_and_nothing_else() {
    let m = with_options("x.quali");
    let take = |values: serde_json::Value| career_options(&m, &given(&values), CareerKind::Standard, None);
    let taken =
        take(json!({ "minutes": 10, "mode": "long", "view": 2, "probe": 2, "start": 2, "key": "f7" }));
    assert_eq!(
        taken.values,
        Some(given(&json!({
            "minutes": 10, "wear": 15, "probe": 15, "start": 15, "mode": "long", "key": "none", "open": null
        }))),
        "every option the match counts, with the host's database values and the rest at their defaults"
    );
    let changed: Vec<(&str, String)> = taken
        .changed
        .iter()
        .map(|(o, v)| (o.id.as_str(), o.text(v)))
        .collect();
    assert_eq!(
        changed,
        [("minutes", "10".to_owned()), ("mode", "long".to_owned())]
    );
    assert!(taken.refused.is_empty());
    assert_eq!(
        take(json!({ "wear": 3 })).values.unwrap()["wear"],
        json!(3),
        "a gameplay option that doesn't bind the database is part of the match too"
    );

    for nothing in [
        json!({}),
        json!({ "minutes": 15, "mode": "short" }),
        json!({ "view": 2, "key": "f7" }),
    ] {
        assert_eq!(take(nothing), CareerOptions::default());
    }

    let bad = take(json!({ "minutes": 99, "wear": "3", "mode": "medium", "gone": 1 }));
    assert_eq!(
        (bad.values, bad.changed.len()),
        (None, 0),
        "all at their defaults"
    );
    assert_eq!(bad.refused.len(), 4, "a log line for each: {:?}", bad.refused);
    let mixed = take(json!({ "minutes": 99, "wear": 3 }));
    let values = mixed.values.unwrap();
    assert_eq!((&values["minutes"], &values["wear"]), (&json!(15), &json!(3)));
    assert_eq!(mixed.refused.len(), 1);

    let plain = manifest("x.plain", "1.0.0", &[], false);
    let none = career_options(
        &plain,
        &given(&json!({ "minutes": 10 })),
        CareerKind::Standard,
        None,
    );
    assert_eq!(
        (none.values, none.refused.len()),
        (None, 1),
        "an addon without options"
    );
    let mut look = m.clone();
    look.multiplayer = Some(Multiplayer::Cosmetic);
    let own = career_options(
        &look,
        &given(&json!({ "minutes": 10 })),
        CareerKind::Standard,
        None,
    );
    assert_eq!(own, CareerOptions::default(), "each player's own");
}

#[test]
fn values_the_room_server_would_not_take_stay_out_of_the_set() {
    let mut doc = serde_json::to_value(manifest("x.text", "1.0.0", &[], false)).unwrap();
    doc["options"] = json!([{ "id": "words", "type": "text", "default": "", "binds": "native" }]);
    let m: AddonManifest = serde_json::from_value(doc).unwrap();
    let take = |text: String| {
        let values = BTreeMap::from([("words".to_owned(), json!(text))]);
        career_options(&m, &values, CareerKind::Standard, None)
    };
    assert!(take("a".repeat(8000)).values.is_some());
    for long in ["a".repeat(8192), "\u{96e8}".repeat(1400)] {
        let taken = take(long);
        assert_eq!(
            (taken.values, taken.changed.len(), taken.refused.len()),
            (None, 0, 1)
        );
    }
}

#[test]
fn both_players_games_have_exactly_the_values_the_set_records() {
    let all = installed(
        &[manifest(CORE_ID, "1.0.0", &[], false), with_options("x.quali"), {
            let mut m = with_options(PROGRESSIVE_ADDON);
            m.options[5].id = "rnd_mode".into();
            m
        }],
    );
    let setup = json!({ "start_year": 2014, "single_season": false, "rnd_mode": "long" });
    for (kind, setup) in [
        (CareerKind::Standard, None),
        (CareerKind::Progressive, Some(&setup)),
    ] {
        let mut set = CareerProfile {
            rev: 1,
            addons: Vec::new(),
            options: BTreeMap::new(),
        };
        for (i, id) in ["x.quali", PROGRESSIVE_ADDON].into_iter().enumerate() {
            set.addons.push(host(id, id, "1.0.0", None, Some(i)));
            let taken = career_options(&all[id], &given(&json!({ "minutes": 10 })), kind, setup);
            set.options.insert(id.to_owned(), taken.values.unwrap());
        }
        let recorded = set.options.clone();
        let set = with_setup(set, kind, setup);
        let mut other = Profile::new("mine");
        other.options.insert(
            "x.quali".into(),
            given(&json!({ "minutes": 20, "wear": 1, "view": 4, "probe": 3 })),
        );
        for own in [Profile::new("mine"), other] {
            let mut p = career_profile(&set, &[], &[], &all, None);
            keep_own_options(&mut p, &own, &all);
            for (id, values) in &recorded {
                assert_eq!(&counted_options(&all[id], &p), values, "{kind:?} {id}");
            }
        }
    }
}

#[test]
fn the_room_profile_is_hidden_and_a_player_cannot_name_one_like_it() {
    assert!(is_room_profile(ROOM_PROFILE));
    assert!(!is_room_profile("room"));
    assert!(crate::profile::valid_name(ROOM_PROFILE));
    assert!(!crate::profile::valid_new_name(ROOM_PROFILE));
    assert!(is_room_profile(CAREER_PROFILE));
    assert!(crate::profile::valid_name(CAREER_PROFILE));
    assert!(!crate::profile::valid_new_name(CAREER_PROFILE));
}

#[test]
fn the_career_profile_plays_the_set_and_keeps_left_out_addons_off_even_cosmetic_ones() {
    let all = installed(&[
        manifest(CORE_ID, "1.0.0", &[], false),
        manifest("x.season", "1.2.0", &[], false),
        manifest("x.career", "1.0.0", &["x.season"], false),
        manifest("x.hud", "1.0.0", &[], true),
        manifest("x.hacked", "1.0.0", &[], true),
        manifest("x.cheat", "1.0.0", &[], false),
    ]);
    let mut core = host(CORE_ID, "Core", "0.9.0", None, None);
    core.builtin = true;
    let set = CareerProfile {
        rev: 2,
        addons: vec![
            core,
            host("x.career", "Career", "1.0.0", None, Some(2)),
            host("x.season", "Season", "1.2.0", None, Some(1)),
        ],
        options: BTreeMap::from([(
            "x.career".to_owned(),
            BTreeMap::from([("laps".to_owned(), json!(5))]),
        )]),
    };
    let own = ["x.hud".into(), "x.hacked".into(), "x.cheat".into()];
    let p = career_profile(&set, &["x.hacked".into(), "x.cheat".into()], &own, &all, None);
    assert_eq!(p.name, CAREER_PROFILE);
    let on: Vec<&str> = p.enabled().collect();
    assert_eq!(
        on,
        [CORE_ID, "x.season", "x.career", "x.hud"],
        "the set in its order, then the player's own cosmetic addons the set didn't leave out"
    );
    assert!(p.has("x.hacked") && p.has("x.cheat"), "listed, off");
    assert_eq!(p.options["x.career"]["laps"], json!(5));
    assert!(
        p.launcher_saves,
        "a career plays on the career profile's own saves"
    );
}

#[test]
fn a_career_set_needs_its_addons_but_never_the_launchers_own() {
    let season = listed("x.s", "Season", vec![version("1.2.0", &sha('b'), 10)]);
    let mut core = host(CORE_ID, "Core", "0.1.0", None, None);
    core.builtin = true;
    let set = CareerProfile {
        rev: 1,
        addons: vec![
            core,
            host("x.s", "Season", "1.2.0", Some(&sha('b')), Some(0)),
            host("x.gone", "Gone", "1.0.0", Some(&sha('c')), Some(1)),
        ],
        options: BTreeMap::new(),
    };
    let plan = career_plan(&set, &own(&[(CORE_ID, have("0.2.0", None))], vec![season]));
    assert_eq!(plan.installs.len(), 1);
    assert_eq!(plan.installs[0].addon.id, "x.s");
    assert_eq!(
        plan.blockers,
        [Blocker::Addon {
            name: "Gone".into(),
            version: semver::Version::new(1, 0, 0),
            why: Unlisted::NotListed,
        }],
        "a built-in core of another version is no blocker"
    );
}

#[test]
fn each_host_addon_gets_its_need_in_the_hosts_order() {
    let b = listed("x.b", "B", vec![version("2.0.0", &sha('b'), 1)]);
    let needs = needs(
        &[
            host("x.a", "A", "1.0.0", Some(&sha('a')), Some(0)),
            host("x.b", "B", "2.0.0", Some(&sha('b')), Some(1)),
            host("x.c", "C", "1.0.0", None, None),
        ],
        None,
        &own(&[("x.a", have("1.0.0", None))], vec![b]),
    );
    assert_eq!(needs[0], Need::Have, "a copy from a file at the host's version");
    assert!(matches!(&needs[1], Need::Install(i) if i.version.version == semver::Version::new(2, 0, 0)));
    assert!(matches!(
        &needs[2],
        Need::Blocked(Blocker::Addon {
            why: Unlisted::NotListed,
            ..
        })
    ));
}

#[test]
fn copies_are_the_same_or_differ_only_when_both_sides_named_their_contents() {
    let listed = host("x.a", "A", "1.0.0", Some(&sha('a')), None);
    let with = |content: Option<&str>| HostAddon {
        content: content.map(str::to_owned),
        ..listed.clone()
    };
    assert_eq!(copies(&with(Some("c1")), Some("c1")), Copies::Same);
    assert_eq!(copies(&with(Some("c1")), Some("c2")), Copies::Differ);
    assert_eq!(copies(&with(None), Some("c1")), Copies::Unknown, "an older host");
    assert_eq!(copies(&with(Some("c1")), None), Copies::Unknown);
}

#[test]
fn only_the_same_version_with_other_files_differs_and_unsaid_contents_are_unsure() {
    use crate::online::multiplayer::fingerprint::{AddonPrint, Fingerprint, Source};
    let print = |id: &str, v: &str, content: Option<&str>| AddonPrint {
        id: id.into(),
        name: id.into(),
        version: semver::Version::parse(v).unwrap(),
        source: Source::Content(sha('a')),
        registry: None,
        content: content.map(str::to_owned),
        inputs: None,
        order: None,
        detail: None,
        stat_ids: BTreeMap::new(),
    };
    let game = crate::game_folder::baseline::Identity {
        build_id: "1".into(),
        exe_sha256: sha('e'),
    };
    let mine = Fingerprint::new(
        game,
        None,
        vec![
            print("x.same", "1.0.0", Some("c1")),
            print("x.differs", "1.0.0", Some("c2")),
            print("x.older", "0.9.0", Some("c2")),
            print("x.unsaid", "1.0.0", None),
        ],
        BTreeMap::new(),
        None,
    );
    let hosts = ["x.same", "x.differs", "x.older", "x.unsaid", "x.cosmetic"].map(|id| HostAddon {
        content: Some("c1".into()),
        ..host(id, &id.to_uppercase(), "1.0.0", None, None)
    });
    let names = |list: &[HostAddon]| list.iter().map(|h| h.id.clone()).collect::<Vec<_>>();
    let compared = compare_copies(&hosts, &mine);
    assert_eq!(names(&compared.differing), ["x.differs"]);
    assert_eq!(names(&compared.unsure), ["x.unsaid"]);

    let older = |own: &str| {
        let mut hosts = hosts.clone();
        for h in &mut hosts {
            h.content = None;
            h.registry = Some(own.into());
        }
        let mut mine = mine.clone();
        for a in &mut mine.addons {
            a.registry = Some(sha('d'));
        }
        compare_copies(&hosts, &mine)
    };
    assert_eq!(
        older(&sha('D')),
        Compared::default(),
        "one download, whoever names it"
    );
    assert_eq!(
        names(&older(&sha('f')).unsure),
        ["x.same", "x.differs", "x.unsaid"],
        "an older host can't be compared with"
    );
}

#[test]
fn a_host_print_without_contents_still_reads() {
    let old = json!({ "id": "x.a", "name": "A", "version": "1.0.0", "registry": null, "order": 0, "builtin": false });
    let read: HostAddon = serde_json::from_value(old).unwrap();
    assert_eq!(read.content, None);
    assert_eq!(serde_json::to_value(&read).unwrap().get("content"), None);
}

#[test]
fn only_the_addon_browsers_listed_download_of_the_installed_version_counts_as_listed() {
    let catalog = vec![listed(
        "t.hud",
        "Timing HUD",
        vec![version("1.2.0", &sha('a'), 10)],
    )];
    let m = manifest("t.hud", "1.2.0", &[], false);
    assert!(is_listed(&catalog, &m, Some(&sha('a'))));
    assert!(is_listed(&catalog, &m, Some(&sha('A'))), "case doesn't matter");
    assert!(!is_listed(&catalog, &m, None), "installed from a file");
    assert!(!is_listed(&catalog, &m, Some(&sha('b'))), "another download");
    let older = manifest("t.hud", "1.1.0", &[], false);
    assert!(
        !is_listed(&catalog, &older, Some(&sha('a'))),
        "a version Discover doesn't list"
    );
    let other = manifest("league.steward", "1.0.0", &[], false);
    assert!(
        !is_listed(&catalog, &other, Some(&sha('a'))),
        "an addon Discover doesn't list"
    );
}

#[test]
fn a_progressive_careers_setup_becomes_its_addons_options_on_both_games() {
    assert_eq!(
        CareerKind::Progressive.addons(),
        [PROGRESSIVE_ADDON, MY_TEAM_EXISTING_ADDON],
        "the set carries the addon Progressive requires"
    );
    let setup = json!({"start_year": 2012, "single_season": false, "rnd_mode": "hybrid"});
    let wanted = BTreeMap::from([
        ("career_type".to_owned(), json!("progressive")),
        ("rnd_mode".to_owned(), json!("hybrid")),
        ("start_season".to_owned(), json!("2012")),
    ]);
    assert_eq!(CareerKind::Progressive.setup_options(Some(&setup)), wanted);
    assert_eq!(
        CareerKind::Progressive.setup_options(Some(&json!({"start_year": 2014, "single_season": true}))),
        BTreeMap::from([
            ("career_type".to_owned(), json!("single")),
            ("start_season".to_owned(), json!("2014")),
        ])
    );
    assert!(CareerKind::Standard.setup_options(Some(&setup)).is_empty());
    assert!(CareerKind::Progressive.setup_options(None).is_empty());

    let bare = CareerProfile {
        rev: 1,
        addons: vec![host(
            PROGRESSIVE_ADDON,
            "Progressive Career",
            "0.12.0",
            None,
            None,
        )],
        options: BTreeMap::new(),
    };
    let played = with_setup(bare.clone(), CareerKind::Progressive, Some(&setup));
    assert_eq!(
        played.options[PROGRESSIVE_ADDON], wanted,
        "a set without the addon's options"
    );
    let mut theirs = bare;
    theirs.options.insert(
        PROGRESSIVE_ADDON.to_owned(),
        BTreeMap::from([
            ("start_season".to_owned(), json!("2025")),
            ("season_visuals".to_owned(), json!(true)),
        ]),
    );
    let played = with_setup(theirs, CareerKind::Progressive, Some(&setup));
    assert_eq!(played.options[PROGRESSIVE_ADDON]["start_season"], json!("2012"));
    assert_eq!(played.options[PROGRESSIVE_ADDON]["season_visuals"], json!(true));
    assert_eq!(
        with_setup(played.clone(), CareerKind::Standard, Some(&setup)),
        played
    );
}

#[test]
fn a_progressive_careers_seasons_follow_the_season_it_plays() {
    use crate::online::multiplayer::types::{load_rank, progressive_season, season_addons};
    let whole = json!({"start_year": 2008, "single_season": false});
    let seasons = |now: Option<u16>| CareerKind::Progressive.seasons_at(Some(&whole), now);
    assert_eq!(
        seasons(None),
        [2008, 2009],
        "a new career starts in its starting season"
    );
    assert_eq!(
        seasons(Some(2013)),
        [2013, 2014],
        "the season it plays and the next"
    );
    assert_eq!(seasons(Some(2024)), [2024], "2025 needs no season addon");
    assert_eq!(seasons(Some(2003)), [2008, 2009], "never before its start");
    let single = json!({"start_year": 2012, "single_season": true});
    assert_eq!(
        CareerKind::Progressive.seasons_at(Some(&single), Some(2013)),
        [2012],
        "a single season stays on its season"
    );
    assert!(CareerKind::F12026.seasons_at(Some(&whole), Some(2013)).is_empty());
    assert_eq!(
        CareerKind::Progressive.set_addons_at(Some(&whole), Some(2013))[..4],
        season_addons(&[2013, 2014])
    );

    let shared =
        |entry: serde_json::Value| json!({PROGRESSIVE_ADDON: {"version": 1, "data": {"entry": entry}}});
    assert_eq!(
        progressive_season(&shared(json!({"start": 2008, "applied_year": 2011, "season": 3}))),
        Some(2011)
    );
    assert_eq!(
        progressive_season(&shared(json!({"start": 2008, "applied_year": 0}))),
        Some(2008),
        "before Progressive applied a season, the career is in its first"
    );
    assert_eq!(
        progressive_season(&json!({"other.addon": {"version": 1, "data": {}}})),
        None
    );
    assert_eq!(progressive_season(&json!([])), None);

    let mut ids: Vec<String> = [
        "swofty.coop-career-editor",
        "swofty.swofty-seasons-2009-real",
        PROGRESSIVE_ADDON,
        "swofty.swofty-seasons-2010",
        "swofty.swofty-seasons-2009",
        "x.extra",
    ]
    .map(str::to_owned)
    .to_vec();
    ids.sort_by_key(|id| load_rank(id));
    assert_eq!(
        ids,
        [
            "swofty.swofty-seasons-2009",
            "swofty.swofty-seasons-2009-real",
            "swofty.swofty-seasons-2010",
            "swofty.coop-career-editor",
            PROGRESSIVE_ADDON,
            "x.extra",
        ]
    );
}

#[test]
fn a_careers_set_is_made_from_the_career_and_its_seasons_alone() {
    use crate::online::multiplayer::types::{
        COOP_EDITOR_ADDON, F1_2026_ADDON, companion_addon, season_addon, season_of,
    };
    let ids = |kind: CareerKind, setup: serde_json::Value| kind.set_addons(Some(&setup));
    assert_eq!(
        ids(
            CareerKind::Progressive,
            json!({"start_year": 2008, "single_season": false})
        ),
        [
            season_addon(2008),
            companion_addon(2008),
            season_addon(2009),
            companion_addon(2009),
            PROGRESSIVE_ADDON.to_owned(),
            MY_TEAM_EXISTING_ADDON.to_owned(),
            COOP_EDITOR_ADDON.to_owned(),
        ]
    );
    assert_eq!(
        CareerKind::Progressive.seasons(Some(&json!({"start_year": 2012, "single_season": true}))),
        [2012],
        "a single season plays its starting season every year"
    );
    assert_eq!(
        CareerKind::Progressive.seasons(Some(&json!({"start_year": 2024}))),
        [2024],
        "2025 needs no season addon"
    );
    assert!(
        CareerKind::Progressive
            .seasons(Some(&json!({"start_year": 2025})))
            .is_empty()
    );
    assert_eq!(
        ids(CareerKind::F12026, json!({"start_year": 2008})),
        [F1_2026_ADDON, COOP_EDITOR_ADDON]
    );
    assert_eq!(CareerKind::Standard.set_addons(None), [COOP_EDITOR_ADDON]);
    assert_eq!(season_of("swofty.swofty-seasons-2008"), Some((2008, false)));
    assert_eq!(season_of("swofty.swofty-seasons-2008-real"), Some((2008, true)));
    assert_eq!(season_of("swofty.swofty-seasons-progressive"), None);

    let launcher = semver::Version::new(1, 10, 130);
    let offered = |id: &str, c: char| listed(id, id, vec![version("1.0.0", &sha(c), 1)]);
    let catalog = vec![
        offered(&season_addon(2008), 'a'),
        offered(&companion_addon(2008), 'b'),
        offered(&season_addon(2009), 'c'),
        offered(PROGRESSIVE_ADDON, 'd'),
        offered(MY_TEAM_EXISTING_ADDON, 'e'),
        offered(COOP_EDITOR_ADDON, 'f'),
    ];
    let setup = json!({"start_year": 2008, "single_season": false});
    let none = own(&[], Vec::new());
    let (none, launcher) = (&none, &launcher);
    let offer = |catalog: &[Addon]| {
        let catalog = catalog.to_vec();
        move |id: &str| needed_candidate(id, none, &catalog, launcher)
    };
    let set = career_candidates(&ids(CareerKind::Progressive, setup.clone()), offer(&catalog)).unwrap();
    assert_eq!(
        set.iter().map(|c| (c.id.as_str(), c.order)).collect::<Vec<_>>(),
        [
            (season_addon(2008).as_str(), Some(0)),
            (companion_addon(2008).as_str(), Some(1)),
            (season_addon(2009).as_str(), Some(2)),
            (PROGRESSIVE_ADDON, Some(3)),
            (MY_TEAM_EXISTING_ADDON, Some(4)),
            (COOP_EDITOR_ADDON, Some(5)),
        ],
        "a Real Liveries companion Discover doesn't offer is left out"
    );
    assert!(
        set.iter().all(|c| c.options.is_none() && !c.cosmetic),
        "no option values from anyone's profile"
    );
    let without = &catalog[1..];
    assert_eq!(
        career_candidates(&ids(CareerKind::Progressive, setup), offer(without)),
        Err(vec![season_addon(2008)]),
        "a career isn't made without its starting season"
    );
}

#[test]
fn a_kinds_addon_is_a_candidate_from_the_installed_copy_or_the_newest_listed_one() {
    let catalog = vec![listed(
        "x.k",
        "Kind",
        vec![version("1.1.0", &sha('b'), 1), version("1.0.0", &sha('a'), 1)],
    )];
    let launcher = semver::Version::new(1, 10, 128);
    let none = own(&[], Vec::new());
    let newest = needed_candidate("x.k", &none, &catalog, &launcher).unwrap();
    assert_eq!(
        (newest.version.as_str(), newest.registry.clone()),
        ("1.1.0", Some(sha('b')))
    );
    assert!(!newest.builtin && !newest.cosmetic && newest.order.is_none());
    let mine = own(&[("x.k", have("1.0.0", Some(&sha('a'))))], Vec::new());
    assert_eq!(
        needed_candidate("x.k", &mine, &catalog, &launcher)
            .unwrap()
            .version,
        "1.0.0"
    );
    let hand = own(&[("x.k", have("1.0.0", None))], Vec::new());
    assert_eq!(
        needed_candidate("x.k", &hand, &catalog, &launcher)
            .unwrap()
            .version,
        "1.1.0",
        "a copy that isn't Discover's isn't the one the set names"
    );
    assert_eq!(needed_candidate("x.gone", &none, &catalog, &launcher), None);
    let merged = with_room_addons(
        catalog.clone(),
        vec![listed("x.room", "Room", Vec::new()), catalog[0].clone()],
    );
    assert_eq!(
        merged.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["x.k", "x.room"]
    );
}

/// A store with the profile `mine`, and the Addon Browser's listing of what [`add`] installs from it.
struct Rig {
    store: Store,
    listing: Vec<Addon>,
}

impl Rig {
    fn new(name: &str) -> Rig {
        let root = std::env::temp_dir().join(format!("swofty-room-cosmetic-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let store = Store::new(root.join("data"));
        store.create_profile("mine", None).unwrap();
        Rig {
            store,
            listing: Vec::new(),
        }
    }

    /// Installs `id`, from the Addon Browser when `listed`, and turns it on in `mine`.
    fn add(&mut self, id: &str, cosmetic: bool, from_browser: bool) {
        let src = self.store.root.join("../src").join(id);
        std::fs::create_dir_all(&src).unwrap();
        let mut doc = json!({
            "schema_version": 1,
            "id": id,
            "name": format!("{id} name"),
            "version": "1.0.0",
            "author": "a",
            "compat": { "game": "f1_25" },
        });
        if cosmetic {
            doc["multiplayer"] = json!("cosmetic");
            doc["options"] = json!([
                { "id": "amount", "type": "slider", "min": 0, "max": 10, "step": 1, "default": 5, "binds": "native" },
            ]);
        }
        std::fs::write(src.join("swofty.json"), doc.to_string()).unwrap();
        std::fs::write(src.join("look.dds"), "stock").unwrap();
        self.store.install_addon(&src).unwrap();
        if from_browser {
            let v = version("1.0.0", &sha('a'), 1);
            catalog::record_install(&self.store, id, &v).unwrap();
            self.listing.push(listed(id, id, vec![v]));
        }
        self.store
            .update_profile("mine", |p| p.set_enabled(id, true))
            .unwrap();
    }

    fn file(&self, id: &str, rel: &str) -> std::path::PathBuf {
        self.store.addons_dir().join(id).join(rel)
    }

    fn room(&self, addons: &[HostAddon]) -> (Profile, Vec<LeftOff>) {
        let listing = || Some(self.listing.clone());
        write_room_profile(
            &self.store,
            addons,
            &BTreeMap::new(),
            "mine",
            listing,
            &ReadWatch::default(),
        )
        .unwrap()
    }

    fn career(&self) -> (Profile, Vec<LeftOff>) {
        let set = CareerProfile {
            rev: 1,
            addons: Vec::new(),
            options: BTreeMap::new(),
        };
        let calendar = CareerCalendar {
            racing: vec!["rw_mugello_26".to_owned()],
            others: vec!["rw_sochi_26".to_owned()],
            waiting: vec!["rw_sochi_26".to_owned()],
            unsure: vec!["rw_mugello_26".to_owned()],
        };
        let written = write_career_profile(&self.store, &set, &[], calendar.clone(), "mine", || {
            Some(self.listing.clone())
        })
        .unwrap();
        assert_eq!(written.0.calendar, calendar);
        let read = self.store.profile(CAREER_PROFILE).unwrap();
        assert_eq!(read.calendar, calendar);
        written
    }
}

fn on(p: &Profile) -> Vec<&str> {
    p.enabled().filter(|id| id.starts_with("x.")).collect()
}

fn why(left_off: &[LeftOff]) -> Vec<(&str, Barred)> {
    let mut out: Vec<(&str, Barred)> = left_off.iter().map(|l| (l.id.as_str(), l.why)).collect();
    out.sort_by_key(|(id, _)| *id);
    out
}

#[test]
fn a_rooms_game_takes_only_the_addon_browsers_cosmetic_addons_as_installed() {
    let mut rig = Rig::new("kept");
    rig.add("x.listed", true, true);
    rig.add("x.file", true, false);
    rig.add("x.copy", true, true);
    catalog::record_install(&rig.store, "x.copy", &version("1.0.0", &sha('b'), 1)).unwrap();
    rig.add("x.edited", true, true);
    std::fs::write(rig.file("x.edited", "look.dds"), "other").unwrap();
    rig.add("x.extra", true, true);
    std::fs::write(rig.file("x.extra", "more.dds"), "x").unwrap();
    rig.add("x.old", true, true);
    std::fs::remove_file(rig.file("x.old", crate::addons::files::INDEX_FILE)).unwrap();
    rig.add("x.gameplay", false, false);

    let (p, left_off) = rig.room(&[host("x.gameplay", "Gameplay", "1.0.0", None, Some(0))]);
    assert_eq!(on(&p), ["x.gameplay", "x.listed"]);
    assert!(p.compared.is_empty());
    assert_eq!(
        why(&left_off),
        [
            ("x.copy", Barred::NotListed),
            ("x.edited", Barred::Changed),
            ("x.extra", Barred::Changed),
            ("x.file", Barred::NotListed),
            ("x.old", Barred::NoList),
        ]
    );

    let check = room_check(&rig.store, "mine", || Some(rig.listing.clone())).unwrap();
    assert!(check.unlisted.contains(&"x.gameplay name".to_owned()));
    assert!(check.barred.iter().all(|l| l.id != "x.gameplay"));
    assert_eq!(check.barred.len(), 5);
    assert!(check.listing);
}

#[test]
fn a_private_race_rooms_host_lists_the_cosmetic_addons_that_arent_the_addon_browsers() {
    let mut rig = Rig::new("host");
    rig.add("x.listed", true, true);
    rig.add("x.file", true, false);
    rig.add("x.edited", true, true);
    std::fs::write(rig.file("x.edited", "look.dds"), "other").unwrap();
    rig.add("x.gameplay", false, false);
    let mine = rig.store.profile("mine").unwrap();
    let compares = |listing: Option<Vec<Addon>>| host_compares(&rig.store, &mine, || listing).unwrap();
    assert_eq!(compares(Some(rig.listing.clone())), ["x.file", "x.edited"]);
    assert_eq!(
        compares(None),
        ["x.listed", "x.file", "x.edited"],
        "what can't be checked is compared"
    );
}

#[test]
fn a_host_who_starts_without_the_listing_stops_naming_browser_addons_once_it_is_there() {
    let mut rig = Rig::new("host-listing");
    rig.add("x.listed", true, true);
    rig.add("x.file", true, false);
    let mine = rig.store.profile("mine").unwrap();
    let compares = HostCompares::default();
    assert_eq!(
        compares.ids(&rig.store, &mine, || None).unwrap(),
        ["x.listed", "x.file"]
    );
    assert_eq!(
        compares
            .ids(&rig.store, &mine, || Some(rig.listing.clone()))
            .unwrap(),
        ["x.file"]
    );
    let kept = compares.ids(&rig.store, &mine, || panic!("read again")).unwrap();
    assert_eq!(kept, ["x.file"]);
}

#[test]
fn a_joiner_plays_the_hosts_cosmetic_addons_as_the_host_does_and_leaves_their_own_off() {
    let mut rig = Rig::new("joiner");
    rig.add("x.listed", true, true);
    rig.add("x.file", true, false);
    rig.add("x.extra", true, false);
    let installed = rig.store.addons().unwrap();
    for id in ["x.listed", "x.file"] {
        rig.store
            .update_profile("mine", |p| p.set_option(&installed[id], "amount", json!(2)))
            .unwrap();
    }
    let named = [host("x.file", "File", "1.0.0", None, None)];
    let options = BTreeMap::from([(
        "x.file".to_owned(),
        BTreeMap::from([("amount".to_owned(), json!(9))]),
    )]);
    let join = |listing: Option<Vec<Addon>>| {
        write_room_profile(
            &rig.store,
            &named,
            &options,
            "mine",
            || listing,
            &ReadWatch::default(),
        )
        .unwrap()
    };

    let (p, left_off) = join(Some(rig.listing.clone()));
    assert_eq!(on(&p), ["x.file", "x.listed"]);
    assert_eq!(p.compared, ["x.file"]);
    assert_eq!(p.options["x.file"]["amount"], json!(9));
    assert_eq!(p.options["x.listed"]["amount"], json!(2));
    assert_eq!(why(&left_off), [("x.extra", Barred::NotListed)]);

    let (p, left_off) = join(None);
    assert_eq!(on(&p), ["x.file"], "the host's list is enough without Discover");
    assert_eq!(p.compared, ["x.file"]);
    assert_eq!(
        why(&left_off),
        [
            ("x.extra", Barred::Unreachable),
            ("x.listed", Barred::Unreachable)
        ]
    );
}

#[test]
fn a_hosts_cosmetic_addon_from_a_file_that_isnt_here_is_named_as_missing() {
    let named = [host("x.file", "File", "1.0.0", None, None)];
    let missing = plan(&named, None, HostGame::default(), None, &own(&[], Vec::new()));
    assert!(missing.installs.is_empty());
    assert_eq!(
        missing.blockers,
        [Blocker::Addon {
            name: "File".into(),
            version: semver::Version::new(1, 0, 0),
            why: Unlisted::NotListed,
        }]
    );
    let here = own(&[("x.file", have("1.0.0", None))], Vec::new());
    assert_eq!(
        plan(&named, None, HostGame::default(), None, &here),
        Plan::default()
    );
}

#[test]
fn without_a_listing_a_cosmetic_addon_is_left_off_as_unchecked() {
    let mut rig = Rig::new("offline");
    rig.add("x.listed", true, true);
    let (p, left_off) = write_room_profile(
        &rig.store,
        &[],
        &BTreeMap::new(),
        "mine",
        || None,
        &ReadWatch::default(),
    )
    .unwrap();
    assert!(on(&p).is_empty());
    assert_eq!(why(&left_off), [("x.listed", Barred::Unreachable)]);
    let check = room_check(&rig.store, "mine", || None).unwrap();
    assert!(!check.listing);
}

#[test]
fn a_stop_leaves_the_saved_room_profile_as_it_is() {
    let mut rig = Rig::new("stopped");
    rig.add("x.listed", true, true);
    rig.add("x.file", false, false);
    let named = [host("x.file", "File", "1.0.0", None, None)];
    let (saved, _) = rig.room(&named);
    assert_eq!(on(&saved), ["x.file", "x.listed"]);
    for while_listing in [false, true] {
        let watch = ReadWatch::default();
        let mut asked = false;
        if !while_listing {
            watch.stop();
        }
        let listing = || {
            asked = true;
            watch.stop();
            Some(rig.listing.clone())
        };
        let end = write_room_profile(&rig.store, &[], &BTreeMap::new(), "mine", listing, &watch);
        assert!(matches!(end, Err(crate::Error::Cancelled)), "{end:?}");
        assert!(asked);
        assert_eq!(rig.store.profile(ROOM_PROFILE).unwrap(), saved);
    }
}

#[test]
fn a_resumed_career_checks_the_players_cosmetic_addons_again() {
    let mut rig = Rig::new("resume");
    rig.add("x.hud", true, true);
    let (first, left_off) = rig.career();
    assert_eq!(on(&first), ["x.hud"]);
    assert!(left_off.is_empty());

    std::fs::write(rig.file("x.hud", "look.dds"), "other").unwrap();
    rig.add("x.new", true, false);
    let (resumed, left_off) = rig.career();
    assert!(on(&resumed).is_empty());
    assert!(resumed.compared.is_empty());
    assert_eq!(
        why(&left_off),
        [("x.hud", Barred::Changed), ("x.new", Barred::NotListed)]
    );
}

#[test]
fn a_game_started_again_turns_off_what_changed_since_the_profile_was_written() {
    let mut rig = Rig::new("again");
    rig.add("x.hud", true, true);
    rig.add("x.other", true, true);
    rig.career();
    let listing = rig.listing.clone();
    let again = || turn_off_barred(&rig.store, CAREER_PROFILE, || Some(listing.clone())).unwrap();
    assert!(again().is_empty());
    std::fs::write(rig.file("x.hud", "look.dds"), "other").unwrap();
    assert_eq!(why(&again()), [("x.hud", Barred::Changed)]);
    assert_eq!(on(&rig.store.profile(CAREER_PROFILE).unwrap()), ["x.other"]);
}

#[test]
fn the_addon_the_launcher_keeps_goes_by_its_version_alone() {
    use crate::online::multiplayer::fingerprint::{AddonPrint, Fingerprint, Source};
    use crate::updates::managed::{ID, NAME};

    let theirs = HostAddon {
        content: Some("import::c1".into()),
        ..host(ID, NAME, "0.14.6", None, None)
    };
    let same = own(&[(ID, have("0.14.6", None))], Vec::new());
    assert_eq!(needs(std::slice::from_ref(&theirs), None, &same), [Need::Have]);
    for (mine, me) in [
        (Some("0.14.5"), own(&[(ID, have("0.14.5", None))], Vec::new())),
        (None, own(&[], Vec::new())),
    ] {
        assert_eq!(
            needs(std::slice::from_ref(&theirs), None, &me),
            [Need::Blocked(Blocker::Managed {
                name: NAME.into(),
                version: theirs.version.clone(),
                mine: mine.map(|v| semver::Version::parse(v).unwrap()),
            })]
        );
    }
    let game = crate::game_folder::baseline::Identity {
        build_id: "1".into(),
        exe_sha256: sha('e'),
    };
    let print = AddonPrint {
        id: ID.into(),
        name: NAME.into(),
        version: theirs.version.clone(),
        source: Source::Built("b".into()),
        registry: None,
        content: Some("import::c2".into()),
        inputs: None,
        order: None,
        detail: None,
        stat_ids: BTreeMap::new(),
    };
    let mine = Fingerprint::new(game, None, vec![print], BTreeMap::new(), None);
    assert_eq!(compare_copies(&[theirs], &mine), Compared::default());
}

#[test]
fn a_recent_listing_checks_the_installed_addons_unless_one_is_newer_than_it() {
    let at = |path: &std::path::Path, ago: u64| {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(ago);
        file.set_modified(then).unwrap();
    };
    let mut rig = Rig::new("recent");
    rig.add("x.listed", true, true);
    rig.add("x.file", true, false);
    assert!(recent_for_installed(&rig.store).is_none(), "nothing saved");
    let saved = catalog::cache_path(&rig.store.root);
    std::fs::create_dir_all(saved.parent().unwrap()).unwrap();
    std::fs::write(&saved, json!({ "addons": &rig.listing }).to_string()).unwrap();
    at(&saved, 30);
    assert_eq!(recent_for_installed(&rig.store).as_ref(), Some(&rig.listing));

    rig.add("x.new", true, true);
    let noted = rig.store.registry_install_path("x.new");
    assert!(
        recent_for_installed(&rig.store).is_none(),
        "installed after the listing was saved"
    );
    at(&noted, 40);
    assert!(
        recent_for_installed(&rig.store).is_some(),
        "installed before it, so it was taken off the Addon Browser"
    );
    at(&saved, 400);
    assert!(recent_for_installed(&rig.store).is_none(), "too old");
}

#[test]
fn a_newer_listing_may_have_the_hosts_copy_unless_this_player_has_that_download() {
    let (theirs, mine) = (sha('a'), sha('b'));
    let host = |v: &str, registry: Option<&str>| [host("x.k", "K", v, registry, None)];
    let with = |mine: Option<Have>, listed_sha: &str| {
        let have: Vec<(&str, Have)> = mine.into_iter().map(|h| ("x.k", h)).collect();
        own(
            &have,
            vec![listed("x.k", "K", vec![version("1.0.0", listed_sha, 1)])],
        )
    };
    let new = host("1.1.0", Some(&theirs));
    for (from, why) in [
        (None, "not installed"),
        (Some(have("1.0.0", Some(&mine))), "an older version"),
        (
            Some(have("1.1.0", Some(&mine))),
            "another download of that version",
        ),
        (Some(have("1.1.0", None)), "that version from a file"),
    ] {
        assert!(may_be_listed_since(&new, &with(from, &mine)), "{why}");
    }
    let had = with(Some(have("1.1.0", Some(&theirs.to_uppercase()))), &mine);
    assert!(!may_be_listed_since(&new, &had), "the host's own download");
    let listed_already = with(Some(have("1.0.0", Some(&mine))), &theirs);
    assert!(!may_be_listed_since(
        &host("1.0.0", Some(&theirs)),
        &listed_already
    ));
    assert!(
        may_be_listed_since(&host("1.0.0", Some(&theirs)), &with(None, &mine)),
        "listed with other files"
    );
    assert!(
        !may_be_listed_since(&host("1.1.0", None), &with(None, &mine)),
        "the host's copy isn't from the Addon Browser"
    );
    let builtin = HostAddon {
        builtin: true,
        ..new[0].clone()
    };
    assert!(!may_be_listed_since(&[builtin], &with(None, &mine)));
}
