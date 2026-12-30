use std::path::PathBuf;

use super::fixture::*;

const GM: &str = "gm_driver_career_progressive";
const SLOT: &str = "driver_career_progressive_SaveSlotGameModeComponent";
use super::*;
use crate::saves::vault::restore::Running;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("plain-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_generation_newer_than_current_or_torn_is_ignored() {
    let d = dir("torn");
    let p = Plain::at(d.join("plain"));
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    write(&p, &career_gen(2, "save", Some("s1"), &[("0x0a", "Jacob")]));
    write(&p, &career_gen(3, "save", Some("s1"), &[("0x0a", "Jacob")]));
    current(&p, 2);
    assert_eq!(p.newest().unwrap().generation, 2);
    std::fs::remove_file(p.bag_path(2, &p.manifest(2).unwrap().containers[2])).unwrap();
    assert_eq!(p.newest().unwrap().generation, 1);
    std::fs::write(p.generation_dir(1).join("manifest.json"), "{ not json").unwrap();
    assert!(p.newest().is_none());
    assert!(p.generations().is_empty());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_generation_is_looked_at_only_when_it_is_asked_for() {
    let d = dir("lazy");
    let p = Plain::at(d.join("plain"));
    for n in 1..=3 {
        write(&p, &career_gen(n, "save", Some("s1"), &[("0x0a", "Jacob")]));
    }
    current(&p, 3);
    let mut gens = p.newest_first();
    assert_eq!(gens.next().unwrap().generation, 3);
    std::fs::remove_dir_all(p.generation_dir(2)).unwrap();
    assert_eq!(gens.next().unwrap().generation, 1);
    assert!(gens.next().is_none());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn no_current_means_no_store() {
    let d = dir("nocurrent");
    let p = Plain::at(d.join("plain"));
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    assert!(p.newest().is_none());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn careers_come_from_the_newest_generation_slots() {
    let d = dir("careers");
    let p = Plain::at(d.join("plain"));
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Old")]));
    write(
        &p,
        &career_gen(2, "save", Some("s1"), &[("0x0a", "Jacob"), ("0x0b", "Ada")]),
    );
    current(&p, 2);
    let rows = p.careers();
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .any(|r| r.mode == "driver_career_progressive" && r.slot.name == "Ada")
    );
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_load_that_lacks_a_container_the_last_save_had_is_a_loss() {
    let d = dir("loss");
    let p = Plain::at(d.join("plain"));
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    write(
        &p,
        &Gen {
            n: 2,
            event: "load",
            session: None,
            containers: pair("driver_career", "game", vec![("0x01", "Stock")]),
        },
    );
    current(&p, 2);
    let loss = p.loss(&[]).unwrap();
    assert_eq!((loss.good, loss.newest), (1, 2));
    assert_eq!(loss.modes(), ["driver_career_progressive"]);
    assert_eq!(
        loss.containers(),
        [GM, SLOT],
        "both halves of the mode go back together"
    );
    assert_eq!(loss.names(), ["Jacob, season 2, round 5"]);
    assert!(
        p.loss(&[
            PutBack {
                name: GM.into(),
                careers: 1,
                generation: 1
            },
            PutBack {
                name: SLOT.into(),
                careers: 0,
                generation: 1
            }
        ])
        .is_none()
    );
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_put_back_container_and_a_deleted_career_are_not_lost() {
    let d = dir("putback");
    let p = Plain::at(d.join("plain"));
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    write(&p, &career_gen(2, "load", None, &[("0x0a", "Jacob")]));
    current(&p, 2);
    assert!(p.loss(&[]).is_none());

    let mut injected = career_gen(3, "load", None, &[("0x0a", "Jacob")]);
    injected.containers[2].1 = "injected";
    injected.containers[3].1 = "injected";
    write(&p, &injected);
    current(&p, 3);
    assert!(p.loss(&[]).is_none());

    write(&p, &career_gen(4, "save", Some("s2"), &[]));
    current(&p, 4);
    assert!(
        p.loss(&[]).is_none(),
        "a later save without a career is a deletion"
    );
    write(&p, &career_gen(5, "load", None, &[]));
    current(&p, 5);
    assert!(p.loss(&[]).is_none(), "the deletion sticks");
    std::fs::remove_dir_all(&d).ok();
}

fn claimed(mut g: Gen<'_>) -> Gen<'_> {
    g.containers[2].1 = "game";
    g.containers[3].1 = "game";
    g
}

#[test]
fn a_career_missing_from_a_container_the_load_still_has_is_named() {
    let d = dir("career");
    let p = Plain::at(d.join("plain"));
    write(
        &p,
        &claimed(career_gen(
            1,
            "save",
            Some("s1"),
            &[("0x0a", "Jacob"), ("0x0b", "Ada")],
        )),
    );
    write(&p, &claimed(career_gen(2, "load", None, &[("0x0a", "Jacob")])));
    current(&p, 2);
    let loss = p.loss(&[]).unwrap();
    assert!(!loss.items[0].whole);
    assert_eq!(loss.items[0].careers[0].guid, "0x0b");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn the_log_lines_of_a_put_back_parse() {
    let log = "x\n[saves] put back driver_career_progressive: 2 career(s) from generation 41\nz";
    assert_eq!(
        put_backs(log),
        [PutBack {
            name: "driver_career_progressive".into(),
            careers: 2,
            generation: 41
        }]
    );
}

#[test]
fn pruning_keeps_the_newest_pinned_and_each_sessions_last_save() {
    let d = dir("prune");
    let p = Plain::at(d.join("plain"));
    for n in 1..=9 {
        let (event, session) = match n {
            1..=2 => ("save", Some("sa")),
            3..=5 => ("save", Some("sb")),
            _ => ("load", None),
        };
        write(&p, &career_gen(n, event, session, &[("0x0a", "Jacob")]));
    }
    current(&p, 9);
    p.pin(1, "restore").unwrap();
    let running = Running {
        game: true,
        ..Running::default()
    };
    assert!(
        p.prune(&d, Keep { newest: 2 }, running)
            .unwrap()
            .skipped
            .is_some()
    );
    let out = p.prune(&d, Keep { newest: 2 }, Running::default()).unwrap();
    let left: Vec<u64> = p.generations().iter().map(|m| m.generation).collect();
    assert_eq!(left, [9, 8, 5, 2, 1]);
    assert_eq!(out.removed.len(), 4);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_restore_request_pins_the_generation_and_replaces_the_pending_one() {
    let d = dir("inject");
    let p = Plain::at(d.join("plain"));
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    current(&p, 1);
    let r = p.restore_mode(1, "driver_career_progressive", 50).unwrap();
    assert_eq!(r.len(), 2);
    assert!(r.iter().all(|x| x.replace && x.generation == 1));
    assert_eq!(
        r.iter().map(|x| x.container.as_str()).collect::<Vec<_>>(),
        [GM, SLOT]
    );
    assert_eq!(p.pending(), r);
    assert_eq!(p.pins().get(&1).unwrap(), &["restore"]);
    assert!(p.restore_mode(1, "nope", 51).is_err());
    assert!(p.restore_mode(7, "driver_career", 51).is_err());
    let half = p.restore_mode(1, SLOT, 52).unwrap();
    assert_eq!(half.len(), 2, "naming either half restores the mode");
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(p.root.join("inject.json")).unwrap()).unwrap();
    assert_eq!(v["schema"], 1);
    assert_eq!(v["requests"][0]["replace"], true);
    assert_eq!(v["requests"][0]["generation"], 1);
    assert_eq!(v["requests"][1]["container"], SLOT);
    std::fs::write(
        p.root.join("injected.json"),
        r#"{"schema":1,"results":[{"id":"r1","ok":true,"detail":"d"}]}"#,
    )
    .unwrap();
    assert_eq!(p.answers()[0].detail, "d");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn requests_a_load_took_and_never_answered_are_withdrawn_once() {
    let d = dir("withdraw");
    let p = Plain::at(root_of_source(&d, "steam-123"));
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    current(&p, 1);
    assert!(
        withdraw_all_unanswered(&d).is_empty(),
        "nothing taken, nothing withdrawn"
    );
    let r = p.restore_mode(1, "driver_career_progressive", 50).unwrap();
    std::fs::rename(p.root.join(inject::INJECT), p.root.join(inject::APPLYING)).unwrap();
    std::fs::write(
        p.root.join(inject::INJECTED),
        r#"{"schema":1,"results":[{"id":"older","ok":true,"detail":"kept"}]}"#,
    )
    .unwrap();
    assert!(p.pending().is_empty());
    assert_eq!(p.applying(), r);
    let lines = withdraw_all_unanswered(&d);
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains(&r[0].id) && lines[0].contains("generation 1"));
    assert!(!p.root.join(inject::APPLYING).exists());
    let answers = p.answers();
    assert_eq!(answers.len(), 3);
    assert_eq!(answers[0].detail, "kept");
    assert!(
        answers[1..]
            .iter()
            .all(|a| !a.ok && a.detail == inject::WITHDRAWN)
    );
    assert_eq!(answers[1].id, r[0].id);
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(p.root.join(inject::INJECTED)).unwrap()).unwrap();
    assert_eq!(v["schema"], 1);
    assert!(
        withdraw_all_unanswered(&d).is_empty(),
        "a second pass finds nothing"
    );
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn roots_follow_the_contract() {
    let data = std::path::Path::new("/d");
    assert_eq!(
        root_of_source(data, "launcher-default"),
        data.join("saves/default/plain")
    );
    assert_eq!(
        root_of_source(data, "launcher-ea.default"),
        data.join("saves/default/ea-plain")
    );
    assert_eq!(root_of_source(data, "steam-123"), data.join("plain/steam-123"));
    assert_eq!(root_of_source(data, "ea-me"), data.join("plain/ea-me"));
    assert_eq!(
        root_of_launcher(data, "default", crate::install::Source::Steam),
        root_of_source(data, "launcher-default")
    );
    assert_eq!(
        root_of_launcher(data, "default", crate::install::Source::EaApp),
        root_of_source(data, "launcher-ea.default")
    );
    assert_eq!(
        root_of_launcher(data, "default", crate::install::Source::Unknown),
        root_of_source(data, "launcher-default"),
        "a copy no store installed plays the Steam layout's store, as store_of_game picks it"
    );
}

#[test]
fn every_vault_source_of_a_profile_maps_to_the_root_its_session_writes() {
    use crate::install::Source::{EaApp, Steam};
    use crate::saves::launcher::store_of_copy;
    let d = dir("session-roots");
    for copy in [Steam, EaApp] {
        assert_eq!(
            root_of_session(&d, "p", true, copy),
            Some(root_of_source(&d, &store_of_copy(&d, "p", copy).source))
        );
    }
    assert_ne!(
        root_of_session(&d, "p", true, Steam),
        root_of_session(&d, "p", true, EaApp)
    );
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_session_on_the_copys_own_save_writes_no_root_while_the_save_found_last_is_the_other_copys() {
    use crate::install::Source::{EaApp, Steam};
    let d = dir("own-roots");
    assert_eq!(root_of_session(&d, "p", false, Steam), None);
    remember_copy_source(&d, "steam-123456789");
    assert_eq!(
        root_of_session(&d, "p", false, Steam),
        Some(d.join("plain/steam-123456789"))
    );
    assert_eq!(root_of_session(&d, "p", false, EaApp), None);
    remember_copy_source(&d, "ea-steamuser");
    assert_eq!(
        root_of_session(&d, "p", false, EaApp),
        Some(d.join("plain/ea-steamuser"))
    );
    assert_eq!(root_of_session(&d, "p", false, Steam), None);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_mode_with_one_half_missing_is_lost_and_the_mode_comes_from_the_name_or_the_pair_field() {
    assert_eq!(mode_of("gm_driver_career"), "driver_career");
    assert_eq!(
        mode_of("driver_career_SaveSlotGameModeComponent"),
        "driver_career"
    );
    assert_eq!(mode_of("swofty_registry"), "swofty_registry");
    let d = dir("half");
    let p = Plain::at(d.join("plain"));
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    let mut load = career_gen(2, "load", None, &[("0x0a", "Jacob")]);
    load.containers.remove(3);
    write(&p, &load);
    current(&p, 2);
    let loss = p.loss(&[]).unwrap();
    assert_eq!(loss.items.len(), 1);
    assert!(!loss.items[0].whole);
    assert_eq!(loss.items[0].mode, "driver_career_progressive");
    assert_eq!(loss.containers(), [GM, SLOT]);

    let manifest = p.manifest(1).unwrap();
    let mut with_pair = manifest.containers[2].clone();
    with_pair.pair = Some("other".into());
    assert_eq!(with_pair.mode(), "other");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_career_guid_missing_from_either_half_of_a_mode_is_lost() {
    let d = dir("guid");
    let p = Plain::at(d.join("plain"));
    write(
        &p,
        &claimed(career_gen(
            1,
            "save",
            Some("s1"),
            &[("0x0a", "Jacob"), ("0x0b", "Ada")],
        )),
    );
    write(&p, &claimed(career_gen(2, "load", None, &[("0x0a", "Jacob")])));
    current(&p, 2);
    let loss = p.loss(&[]).unwrap();
    assert_eq!(loss.items[0].careers.len(), 1);
    assert_eq!(loss.items[0].careers[0].guid, "0x0b");
    assert!(p.careers().iter().all(|r| !r.mode.is_empty()));
    std::fs::remove_dir_all(&d).ok();
}

/// Generation 1 is a session's save with `saved` in the co-op mode and `careers` offline. Generation 2 is the load after it,
/// which has the co-op mode without careers and `left` offline.
fn coop_loss(
    name: &str,
    saved: Vec<(&str, &str)>,
    careers: &[(&str, &str)],
    left: &[(&str, &str)],
) -> Option<Loss> {
    let d = dir(name);
    let p = Plain::at(d.join("plain"));
    let mut save = claimed(career_gen(1, "save", Some("s1"), careers));
    save.containers.extend(pair("career_26_online", "game", saved));
    write(&p, &save);
    let mut load = claimed(career_gen(2, "load", None, left));
    load.containers
        .extend(pair("career_26_online", "game", Vec::new()));
    write(&p, &load);
    current(&p, 2);
    let loss = p.loss(&[]);
    std::fs::remove_dir_all(&d).ok();
    loss
}

#[test]
fn a_coop_slot_the_load_lacks_is_not_lost() {
    let kept = [("0x0a", "Jacob")];
    let temporary = vec![("0x0b", "F1® 25 Save 1"), ("0x0c", "online_career_0")];
    assert_eq!(coop_loss("coop-temporary", temporary, &kept, &kept), None);
    let numbered = vec![("0x0d", "online_career_4711")];
    assert_eq!(coop_loss("coop-numbered", numbered, &kept, &kept), None);
}

#[test]
fn a_coop_mode_the_load_lacks_is_not_lost() {
    let d = dir("coop-whole");
    let p = Plain::at(d.join("plain"));
    let mut save = career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]);
    save.containers.extend(pair(
        "career_27_online",
        "kept",
        vec![("0x0c", "online_career_0")],
    ));
    write(&p, &save);
    write(&p, &career_gen(2, "load", None, &[("0x0a", "Jacob")]));
    current(&p, 2);
    assert_eq!(p.loss(&[]), None);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn an_offline_career_lost_together_with_a_coop_slot_is_reported_alone() {
    let both = [("0x0a", "Jacob"), ("0x0b", "Ada")];
    let coop = vec![("0x0c", "online_career_0")];
    let loss = coop_loss("coop-and-offline", coop, &both, &both[..1]).unwrap();
    assert_eq!(loss.names(), ["Ada, season 2, round 5"]);
    assert_eq!(loss.modes(), ["driver_career_progressive"]);
    assert_eq!(
        loss.containers(),
        [GM, SLOT],
        "a restore leaves the co-op mode alone"
    );
}

/// Whether a career that `mode` held at the save and lacks at the load after it is reported.
fn reports_loss_of(mode: &str) -> bool {
    let d = dir(&format!("mode-{mode}"));
    let p = Plain::at(d.join("plain"));
    for (n, event, slots) in [(1, "save", vec![("0x0c", "Mine")]), (2, "load", Vec::new())] {
        write(
            &p,
            &Gen {
                n,
                event,
                session: Some("s1"),
                containers: pair(mode, "game", slots),
            },
        );
    }
    current(&p, 2);
    let modes = p.loss(&[]).map(|l| l.modes()).unwrap_or_default();
    std::fs::remove_dir_all(&d).ok();
    assert!(modes.is_empty() || modes == [mode], "{modes:?}");
    !modes.is_empty()
}

/// The mode names are the ones players' game logs list.
#[test]
fn only_coop_career_modes_are_left_out() {
    // Standard 2025, the F1 2026 season and Progressive.
    for mode in ["career_25_online", "career_26_online", "career_27_online"] {
        assert!(!reports_loss_of(mode), "{mode}");
    }
    for mode in [
        "driver_career_25",
        "driver_career_26",
        "my_team_career_25",
        "my_team_career_26",
        "challenge_career_25",
        "career_invitationals",
        "driver_career_progressive",
        "driver_career_sw_progressive",
        "my_team_career_sw_progressive",
        "driver_career_1990",
        "driver_career_16",
        "driver_career_c24",
        "driver_career_cs",
        "driver_career_f06",
        "driver_career_f2_26",
        // No game or add-on has these; they only look like a co-op mode.
        "career_online",
        "career__online",
        "career_classic_online",
        "driver_career_26_online",
    ] {
        assert!(reports_loss_of(mode), "{mode}");
    }
}

fn records<'a>() -> Vec<FixtureContainer<'a>> {
    vec![
        ("options_options", "game", Vec::new()),
        ("trophies_trophies", "game", Vec::new()),
        ("journal_entries_entry1", "game", Vec::new()),
    ]
}

#[test]
fn a_load_that_lists_no_registered_container_loses_none_of_them() {
    let d = dir("unlisted");
    let p = Plain::at(d.join("plain"));
    let mut save = claimed(career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    save.containers.extend(records());
    save.containers
        .extend(pair("driver_career_1990", "kept", Vec::new()));
    write(&p, &save);
    let mut load = Gen {
        n: 2,
        event: "load",
        session: Some("ea"),
        containers: pair("driver_career_progressive", "injected", Vec::new()),
    };
    load.containers
        .extend(pair("driver_career_1990", "injected", Vec::new()));
    write(&p, &load);
    current(&p, 2);
    assert!(
        p.loss(&[]).is_none(),
        "a core that does not capture the registered containers lists none of them"
    );

    load.n = 3;
    load.containers.truncate(2);
    write(&p, &load);
    current(&p, 3);
    let loss = p.loss(&[]).unwrap();
    assert_eq!(
        loss.modes(),
        ["driver_career_1990"],
        "a kept mode is still judged"
    );
    assert_eq!(loss.names(), ["Driver Career 1990"]);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_career_whose_addon_is_off_at_load_is_not_lost() {
    let d = dir("addon-off");
    let p = Plain::at(d.join("plain"));
    write(
        &p,
        &claimed(career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")])),
    );
    write(&p, &career_gen(2, "load", None, &[]));
    current(&p, 2);
    assert!(
        p.loss(&[]).is_none(),
        "the load kept the mode's containers unclaimed and their careers with them"
    );
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn the_games_records_and_modes_without_a_career_are_not_careers() {
    let d = dir("records");
    let p = Plain::at(d.join("plain"));
    let mut save = career_gen(1, "save", Some("s1"), &[]);
    save.containers.extend(records());
    save.containers.extend(pair("dev", "game", Vec::new()));
    write(&p, &save);
    write(
        &p,
        &Gen {
            n: 2,
            event: "load",
            session: None,
            containers: vec![("camera_camera_system", "game", Vec::new())],
        },
    );
    current(&p, 2);
    let loss = p.loss(&[]).unwrap();
    assert_eq!(loss.modes(), ["driver_career", "driver_career_progressive"]);
    assert_eq!(
        loss.names(),
        ["Stock, season 2, round 5", "Driver Career Progressive"]
    );
    std::fs::remove_dir_all(&d).ok();
}

/// 20261121-024026: an older core wrote generation 63 at a race highlights save (its root registers only
/// `ReplayHighlights_ReplayHighlights`), with the profile's kept containers in it.
fn highlights_gen<'a>(n: u64) -> Gen<'a> {
    let mut containers = vec![("ReplayHighlights_ReplayHighlights", "game", Vec::new())];
    containers.extend(pair("driver_career_progressive", "kept", vec![("0x0a", "Jacob")]));
    containers.extend(pair("driver_career_1990", "kept", Vec::new()));
    Gen {
        n,
        event: "save",
        session: Some("s1"),
        containers,
    }
}

#[test]
fn a_highlights_save_generation_is_not_a_profile_save() {
    let d = dir("highlights");
    let p = Plain::at(d.join("plain"));
    let mut profile = career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]);
    profile.containers.extend(records());
    write(&p, &profile);
    write(&p, &highlights_gen(2));
    current(&p, 2);
    let highlights = p.manifest(2).unwrap();
    assert!(!highlights.is_profile() && !highlights.is_session_save());
    assert!(p.manifest(1).unwrap().is_profile());
    assert_eq!(
        p.newest_session_save().map(|m| m.generation),
        Some(1),
        "the core puts back from the newest profile save, not the highlights one"
    );

    write(&p, &career_gen(3, "load", None, &[("0x0a", "Jacob")]));
    current(&p, 3);
    assert!(
        p.loss_between(&highlights, &p.manifest(3).unwrap(), &[])
            .is_some(),
        "judged against the highlights generation, the 1990 mode the profile never had would be lost"
    );
    assert!(
        p.loss(&[]).is_none(),
        "the highlights generation is never the last good save a load is judged against"
    );
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_generation_without_registered_containers_or_with_only_records_is_a_profile_save() {
    let kept_only = Gen {
        n: 1,
        event: "save",
        session: Some("ea"),
        containers: pair("driver_career_progressive", "kept", Vec::new()),
    };
    let d = dir("profile-shapes");
    let p = Plain::at(d.join("plain"));
    write(&p, &kept_only);
    write(
        &p,
        &Gen {
            n: 2,
            event: "save",
            session: Some("s1"),
            containers: records(),
        },
    );
    current(&p, 2);
    assert!(
        p.manifest(1).unwrap().is_session_save(),
        "the EA app copy's save generations list only kept containers"
    );
    assert!(
        p.manifest(2).unwrap().is_session_save(),
        "the options container marks the profile"
    );
    assert!(is_mode_half("gm_dev") && is_mode_half("dev_SaveSlotGameModeComponent"));
    assert!(
        !is_mode_half("gm_")
            && !is_mode_half("_SaveSlotGameModeComponent")
            && !is_mode_half("options_options")
    );
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn removing_a_kept_mode_backs_both_halves_up_pins_the_generation_and_asks_the_core() {
    let d = dir("remove");
    let p = Plain::at(d.join("plain"));
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    current(&p, 1);
    let r = p.remove_mode(1, "driver_career_progressive", 50).unwrap();
    assert_eq!(r.len(), 2);
    assert!(r.iter().all(|x| x.remove && !x.replace && x.generation == 1));
    assert_eq!(
        r.iter().map(|x| x.container.as_str()).collect::<Vec<_>>(),
        [GM, SLOT]
    );
    assert_eq!(p.pending(), r);
    assert_eq!(p.pins().get(&1).unwrap(), &["removed"]);
    let backup = p.root.join(REMOVED).join("50-driver_career_progressive");
    assert_eq!(
        std::fs::read_to_string(backup.join(format!("{GM}.bag"))).unwrap(),
        format!("bag {GM} 1")
    );
    assert!(backup.join(format!("{SLOT}.bag")).is_file());
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(p.root.join("inject.json")).unwrap()).unwrap();
    assert_eq!(v["requests"][0]["remove"], true);
    assert!(v["requests"][0].get("replace").is_some());
    let again = p.remove_mode(1, SLOT, 51).unwrap();
    assert_eq!(again, r, "asking twice keeps the same requests");
    assert!(p.remove_mode(1, "nope", 52).is_err());
    assert!(p.remove_mode(7, "driver_career_progressive", 52).is_err());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_mode_the_game_claims_cannot_be_removed() {
    let d = dir("remove-game");
    let p = Plain::at(d.join("plain"));
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    current(&p, 1);
    assert!(p.remove_mode(1, "driver_career", 50).is_err());
    assert!(p.pending().is_empty());
    assert!(!p.root.join(REMOVED).exists());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn refused_restores_are_answered_and_removals_and_rewrites_still_wait() {
    let d = dir("refuse");
    let root = d.join("plain");
    let restores = [
        inject::ask(&root, 3, GM, true, 50).unwrap(),
        inject::ask(&root, 3, SLOT, true, 50).unwrap(),
    ];
    let removal = inject::ask_remove(&root, 3, "gm_f1_world", 50).unwrap();
    let rewrite = inject::ask_based(&root, 3, "gm_my_team", true, Some("ab".to_owned()), 50).unwrap();
    assert_eq!(inject::refuse_restores(&d, &root).unwrap(), 2);
    assert_eq!(inject::pending(&root), [removal, rewrite]);
    let answers = inject::answers(&root);
    assert_eq!(
        answers.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        restores.iter().map(|r| r.id.as_str()).collect::<Vec<_>>()
    );
    assert!(answers.iter().all(|a| !a.ok && a.detail == inject::NO_COPY));
    assert_eq!(inject::refuse_restores(&d, &root).unwrap(), 0);
    let shown = inject::Refused::read(&d).unwrap();
    assert_eq!(shown.modes, ["driver_career_progressive"], "one line per mode");
    inject::Refused::clear(&d);
    assert_eq!(inject::Refused::read(&d), None);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn no_restore_is_asked_for_while_a_session_runs() {
    let d = dir("restore-session");
    let p = Plain::of_source(&d, "launcher-default");
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    current(&p, 1);
    let mode = "driver_career_progressive";
    let session = crate::game_folder::recovery::SessionLock::try_acquire(&d)
        .unwrap()
        .unwrap();
    assert!(session_runs(&d));
    assert!(ask_restore(&d, "launcher-default", 1, mode, 50).is_err());
    assert!(p.pending().is_empty());
    drop(session);
    let asked = ask_restore(&d, "launcher-default", 1, mode, 51).unwrap();
    assert_eq!(p.pending(), asked);
    assert!(!crate::game_folder::recovery::SessionLock::held_elsewhere(&d));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn no_removal_is_asked_for_while_a_session_runs() {
    let d = dir("remove-session");
    let p = Plain::of_source(&d, "launcher-default");
    write(&p, &career_gen(1, "save", Some("s1"), &[("0x0a", "Jacob")]));
    current(&p, 1);
    let mode = "driver_career_progressive";
    let session = crate::game_folder::recovery::SessionLock::try_acquire(&d)
        .unwrap()
        .unwrap();
    assert!(ask_remove(&d, "launcher-default", mode, 50).is_err());
    assert!(p.pending().is_empty());
    assert!(!p.root.join(REMOVED).exists());
    drop(session);
    let asked = ask_remove(&d, "launcher-default", mode, 51).unwrap();
    assert!(!asked.is_empty() && asked.iter().all(|r| r.remove && r.generation == 1));
    assert_eq!(p.pending(), asked);
    assert!(!crate::game_folder::recovery::SessionLock::held_elsewhere(&d));
    std::fs::remove_dir_all(&d).ok();
}

/// Generations 1 to `newest`, of a container that never changes, one that changes at 3 and one that always does.
fn mostly_the_same(p: &Plain, newest: u64) {
    for n in 1..=newest {
        let bags = [
            ("gm_still", "still".to_owned()),
            ("gm_once", format!("once {}", n >= 3)),
            ("gm_always", format!("always {n}")),
        ];
        std::fs::create_dir_all(p.generation_dir(n).join("containers")).unwrap();
        let containers: Vec<serde_json::Value> = bags
            .iter()
            .map(|(name, bytes)| {
                let file = p.generation_dir(n).join(format!("containers/{}.bag", fnv(name)));
                std::fs::write(file, bytes).unwrap();
                serde_json::json!({
                    "name": name, "fnv64": fnv(name), "bytes": bytes.len(), "source": "kept",
                    "sha256": crate::game_folder::baseline::sha256_bytes(bytes.as_bytes()),
                })
            })
            .collect();
        let manifest = serde_json::json!({
            "schema": 1, "generation": n, "event": "save", "session": "s", "containers": containers
        });
        std::fs::write(p.generation_dir(n).join("manifest.json"), manifest.to_string()).unwrap();
    }
    current(p, newest);
}

/// What the container `name` says in generation `n`, and which file it is.
fn bag_of(p: &Plain, n: u64, name: &str) -> (String, Option<(u64, u128)>) {
    let path = p.bag_path(n, p.manifest(n).unwrap().container(name).unwrap());
    let id = crate::platform::disk::file_id(&path);
    (std::fs::read_to_string(path).unwrap(), id)
}

fn in_time() -> std::time::Instant {
    std::time::Instant::now() + std::time::Duration::from_secs(600)
}

#[test]
fn containers_that_stay_the_same_share_one_file() {
    let d = dir("share");
    let p = Plain::at(d.join("plain"));
    mostly_the_same(&p, 5);
    let all = || -> Vec<String> {
        let names = ["gm_still", "gm_once", "gm_always"];
        (1..=5)
            .flat_map(|n| names.map(|name| bag_of(&p, n, name).0))
            .collect()
    };
    let before = all();
    let id = |n, name| bag_of(&p, n, name).1.unwrap();
    assert_ne!(id(1, "gm_still"), id(2, "gm_still"));

    let none = p.share_from(1, std::time::Instant::now());
    assert_eq!((none.files, none.more), (0, true));
    assert_eq!(
        p.share_held(in_time()),
        Shared::default(),
        "too small to be worth it"
    );
    let shared = p.share_from(1, in_time());
    // Four of gm_still, one of gm_once before it changed and two after.
    assert_eq!((shared.files, shared.more), (7, false));
    assert_eq!(
        shared.freed,
        4 * "still".len() as u64 + ("once false".len() + 2 * "once true".len()) as u64
    );
    assert_eq!(all(), before);
    for n in 2..=5 {
        assert_eq!(id(n, "gm_still"), id(1, "gm_still"));
        assert_ne!(id(n, "gm_always"), id(1, "gm_always"));
    }
    assert_eq!(id(1, "gm_once"), id(2, "gm_once"));
    assert_ne!(id(2, "gm_once"), id(3, "gm_once"));
    assert_eq!(p.share_from(1, in_time()), Shared::default());

    // A pruned generation takes nothing from the ones that stay.
    std::fs::remove_dir_all(p.generation_dir(1)).unwrap();
    assert_eq!(p.generations().len(), 4);
    assert_eq!(bag_of(&p, 5, "gm_still").0, "still");
    let files = std::fs::read_dir(p.generation_dir(5).join("containers")).unwrap();
    assert_eq!(files.count(), 3, "nothing is left beside the containers");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn only_a_file_with_its_checksum_is_shared() {
    let d = dir("share-damaged");
    let p = Plain::at(d.join("plain"));
    mostly_the_same(&p, 4);
    let path = |n: u64, name: &str| p.bag_path(n, p.manifest(n).unwrap().container(name).unwrap());
    // The newest generation is asked first, and has the damaged one.
    std::fs::write(path(4, "gm_still"), "stiXl").unwrap();
    std::fs::write(path(1, "gm_once"), "onceXfalse").unwrap();
    std::fs::write(path(2, "gm_once"), "once Xalse").unwrap();
    p.share_from(1, in_time());
    for n in 1..=4 {
        assert_eq!(bag_of(&p, n, "gm_still").0, "still");
    }
    assert_eq!(
        bag_of(&p, 1, "gm_once").0,
        "onceXfalse",
        "neither has its checksum"
    );
    assert_eq!(bag_of(&p, 2, "gm_once").0, "once Xalse");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn generations_far_apart_keep_files_of_their_own() {
    let d = dir("share-apart");
    let p = Plain::at(d.join("plain"));
    mostly_the_same(&p, 130);
    p.share_from(1, in_time());
    let id = |n| bag_of(&p, n, "gm_still").1.unwrap();
    assert_eq!(id(1), id(127));
    assert_eq!(id(128), id(130));
    assert_ne!(id(127), id(128));
    std::fs::remove_dir_all(&d).ok();
}
