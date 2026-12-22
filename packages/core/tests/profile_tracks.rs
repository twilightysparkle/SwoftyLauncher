use std::path::PathBuf;

use swofty_core::activation::db::{Registry, TrackHost, activate};
use swofty_core::content::track_package::TrackPackage;
use swofty_core::game_folder::baseline::Identity;
use swofty_core::install::Game;
use swofty_core::tracks::{PlanTrack, for_profile, list};
use swofty_formats::gvdb::Gvdb;

const GVDB: &str = "game_package/gamedatabases/gamedatabases.2025.bin";

fn game_dir() -> Option<PathBuf> {
    std::env::var_os("F1_25_DIR")
        .map(PathBuf::from)
        .filter(|d| d.join(GVDB).is_file())
}

fn package(code: &str, from: Option<&str>, slot: Option<&str>, name: &str) -> TrackPackage {
    let json = serde_json::json!({
        "track_code": code,
        "track_name": name,
        "erp": format!("{code}.erp"),
        "activation": { "copy_from_track": from, "copy_slot": slot },
    });
    TrackPackage::parse(&serde_json::to_vec(&json).unwrap()).unwrap()
}

fn activated(dir: &std::path::Path) -> (Gvdb, Vec<PlanTrack>) {
    let mut db = Gvdb::parse(&std::fs::read(dir.join(GVDB)).unwrap()).unwrap();
    let reg = Registry::builtin();
    let lists = std::collections::BTreeSet::new();
    let pkgs = [
        package("bahrain24", Some("bahrain"), None, "Sepang"),
        package("testring", Some("melbourne"), Some("melbourne"), "Test Ring"),
    ];
    let mut plan = Vec::new();
    for pkg in &pkgs {
        activate(&mut db, pkg, &reg, Some(&TrackHost::Natural), &lists).unwrap();
        plan.push(PlanTrack {
            code: pkg.track_code.clone(),
            name: pkg.track_name.clone(),
            addon: Some("teamsimplified.mods".into()),
        });
    }
    (db, plan)
}

#[test]
fn stock_events_and_installed_tracks_resolve_to_track_ids() {
    let Some(dir) = game_dir() else {
        eprintln!("F1_25_DIR is not set; skipping");
        return;
    };
    let stock = Gvdb::parse(&std::fs::read(dir.join(GVDB)).unwrap()).unwrap();
    let before = list(&stock, &[]);
    assert_eq!(before.len(), 43);
    assert!(before.iter().all(|t| !t.modded));
    let by =
        |v: &[swofty_core::launcher::ProfileTrack], c: &str| v.iter().find(|t| t.code == c).cloned().unwrap();
    let suzuka = by(&before, "suzuka");
    assert_eq!(suzuka.stat_id, 13);
    assert_eq!(suzuka.events, ["rw_suzuka", "rw_suzuka_26"]);
    assert_eq!(by(&before, "monaco").events, ["rw_monaco", "rw_monaco_26"]);
    assert_eq!(by(&before, "monaco").stat_id, 5);
    assert_eq!(
        by(&before, "bahrain").events,
        ["rw_bahrain", "rw_bahrain_beta", "rw_bahrain_26"]
    );
    assert!(by(&before, "bahrain24").events.is_empty());
    let playable: Vec<&str> = before
        .iter()
        .filter(|t| t.playable)
        .map(|t| t.code.as_str())
        .collect();
    assert_eq!(playable.len(), 28, "{playable:?}");
    assert!(!by(&before, "portimao").playable && !by(&before, "bahrain24").playable);
    let events: usize = before.iter().map(|t| t.events.len()).sum();
    assert_eq!(events, 63, "every fixed event names a track");

    let (db, plan) = activated(&dir);
    let after = list(&db, &plan);
    assert_eq!(after.len(), 44);
    let sepang = by(&after, "bahrain24");
    assert_eq!((sepang.stat_id, sepang.modded, sepang.playable), (35, true, true));
    assert_eq!(sepang.name.as_deref(), Some("Sepang"));
    assert!(sepang.events.is_empty(), "activation adds no fixed event");
    let ring = by(&after, "testring");
    assert_eq!((ring.stat_id, ring.modded, ring.playable), (43, true, true));
    assert_eq!(ring.name.as_deref(), Some("Test Ring"));
    assert!(ring.events.is_empty());
    assert_eq!(by(&after, "melbourne").stat_id, 0);
    assert!(!by(&after, "melbourne").modded);
    assert_eq!(after.iter().filter(|t| t.modded).count(), 2);
    let unnamed = list(&db, &[]);
    assert!(
        by(&unnamed, "testring").modded,
        "the cloned resource row marks a track without a plan"
    );
}

#[test]
fn the_profiles_latest_build_supplies_the_tracks() {
    let Some(dir) = game_dir() else {
        eprintln!("F1_25_DIR is not set; skipping");
        return;
    };
    let data = std::env::temp_dir().join(format!("swofty-profile-tracks-{}", std::process::id()));
    std::fs::remove_dir_all(&data).ok();
    let game = Game {
        dir: dir.clone(),
        user_reg: None,
        identity: Identity {
            build_id: "test".into(),
            exe_sha256: "0".repeat(64),
        },
    };
    let none = for_profile(&data, &game, "default").unwrap();
    assert!(!none.built);
    assert_eq!(none.tracks.len(), 43);

    let (db, plan) = activated(&dir);
    let overlay = data.join("cache/overlay/default/abc123");
    std::fs::create_dir_all(overlay.join("game_package/gamedatabases")).unwrap();
    std::fs::write(overlay.join(GVDB), db.to_bytes()).unwrap();
    std::fs::write(
        overlay.join("plan.json"),
        serde_json::to_vec(
            &serde_json::json!({ "profile": "default", "buildhash": "abc123", "tracks": plan }),
        )
        .unwrap(),
    )
    .unwrap();
    let built = for_profile(&data, &game, "default").unwrap();
    assert!(built.built);
    assert_eq!(built.buildhash.as_deref(), Some("abc123"));
    let ring = built.tracks.iter().find(|t| t.code == "testring").unwrap();
    assert_eq!((ring.stat_id, ring.name.as_deref()), (43, Some("Test Ring")));
    let other = for_profile(&data, &game, "other").unwrap();
    assert!(!other.built && other.tracks.len() == 43);
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn copy_slot_alone_activates_like_the_full_pair() {
    let Some(dir) = game_dir() else {
        eprintln!("F1_25_DIR is not set; skipping");
        return;
    };
    let stock = std::fs::read(dir.join(GVDB)).unwrap();
    let reg = Registry::builtin();
    let lists = std::collections::BTreeSet::new();
    let build = |pkg: &TrackPackage| {
        let mut db = Gvdb::parse(&stock).unwrap();
        let report = activate(&mut db, pkg, &reg, Some(&TrackHost::Natural), &lists).unwrap();
        (db, report.lines)
    };
    let (pair, pair_lines) = build(&package(
        "testring",
        Some("melbourne"),
        Some("melbourne"),
        "Test Ring",
    ));
    let (slot, slot_lines) = build(&package("testring", None, Some("melbourne"), "Test Ring"));
    assert_eq!(slot_lines, pair_lines);
    assert!(
        slot_lines
            .iter()
            .any(|l| l.starts_with("track data: testring cloned from melbourne in ")),
        "{slot_lines:?}"
    );
    assert!(
        slot.to_bytes() == pair.to_bytes(),
        "copy_slot alone builds the same database"
    );
    let plan = [PlanTrack {
        code: "testring".into(),
        name: Some("Test Ring".into()),
        addon: Some("teamsimplified.mods".into()),
    }];
    let ring = list(&slot, &plan)
        .into_iter()
        .find(|t| t.code == "testring")
        .unwrap();
    assert!(ring.modded && ring.playable);
}

#[test]
fn a_track_nationality_the_game_has_no_row_for_becomes_default() {
    let Some(dir) = game_dir() else {
        eprintln!("F1_25_DIR is not set; skipping");
        return;
    };
    let stock = std::fs::read(dir.join(GVDB)).unwrap();
    let reg = Registry::builtin();
    let lists = std::collections::BTreeSet::new();
    let build = |nationality: &str| {
        let json = serde_json::json!({
            "track_code": "nycsgp",
            "track_name": "Manhattan Street Circuit",
            "erp": "nycsgp.erp",
            "activation": {
                "copy_from_track": "suzuka",
                "copy_slot": "suzuka",
                "track_overrides": [{ "path": "nationality", "value": nationality }],
            },
        });
        let pkg = TrackPackage::parse(&serde_json::to_vec(&json).unwrap()).unwrap();
        let mut db = Gvdb::parse(&stock).unwrap();
        let report = activate(&mut db, &pkg, &reg, Some(&TrackHost::Natural), &lists).unwrap();
        let row = (0..)
            .map(|i| format!("tracks.Track_{i}"))
            .take_while(|r| db.get(&format!("{r}._metadata_")).is_some())
            .find(|r| db.get_text(&format!("{r}._metadata_")).as_deref() == Some("nycsgp"))
            .unwrap();
        (db.get_text(&format!("{row}.nationality")), report.warnings)
    };
    let (usa, warnings) = build("usa");
    assert_eq!(usa.as_deref(), Some("usa"));
    assert!(
        warnings.iter().all(|w| !w.contains("nationality")),
        "{warnings:?}"
    );
    let (wrong, warnings) = build("united_states");
    assert_eq!(wrong.as_deref(), Some("default"));
    assert!(
        warnings
            .iter()
            .any(|w| w == "nationality united_states is not an entrants.nationality row, default used"),
        "{warnings:?}"
    );
}

#[test]
fn manifest_names_point_every_cloned_row_at_the_tracks_own_keys() {
    use std::collections::{BTreeMap, BTreeSet};

    let Some(dir) = game_dir() else {
        eprintln!("F1_25_DIR is not set; skipping");
        return;
    };
    let json = serde_json::json!({
        "track_code": "testring",
        "track_name": "Test Ring",
        "erp": "testring.erp",
        "activation": {
            "copy_from_track": "melbourne",
            "overrides": [{ "path": "TrackNameData_0.title", "value": "lng_track_jpn_gp_title_short" }],
        },
        "names": {
            "title": { "eng": "Test Ring", "ger": "Testring" },
            "gp_long_name": "Test Ring Grand Prix",
            "gp_long_name_multiline": { "eng": "Test Ring\nGrand Prix", "ger": "Großer Preis\nvon Testring" }
        },
    });
    let pkg = TrackPackage::parse(&serde_json::to_vec(&json).unwrap()).unwrap();
    let card = pkg.name_key("gp_long_name_multiline");
    assert_eq!(card, "lng_swofty_track_testring_gp_long_name_multiline");
    let strings = pkg.name_strings();
    for (lang, text) in [
        ("ger", "Großer Preis\nvon Testring"),
        ("fre", "Test Ring\nGrand Prix"),
    ] {
        assert!(
            strings
                .iter()
                .any(|(l, k, v)| l == lang && k == &card && v == text)
        );
    }
    let mut db = Gvdb::parse(&std::fs::read(dir.join(GVDB)).unwrap()).unwrap();
    let reg = Registry::builtin();
    let report = activate(
        &mut db,
        &pkg,
        &reg,
        Some(&TrackHost::Natural),
        &std::collections::BTreeSet::new(),
    )
    .unwrap();
    assert!(
        report.warnings.iter().all(|w| !w.contains("TrackNameData")),
        "{:?}",
        report.warnings
    );
    let mut named = BTreeSet::new();
    let mut donor_blocks = BTreeSet::new();
    let mut donor_rows = 0;
    let mut inherited = BTreeMap::new();
    for set in (0..).map(|i| format!("track_data.game_setup.TrackDataSet_{i}")) {
        let Some(n) = db.get_text(&format!("{set}._TrackData_instancecount_")) else {
            break;
        };
        let label = db.get_text(&format!("{set}._metadata_")).unwrap();
        for r in (0..n.parse::<usize>().unwrap()).map(|j| format!("{set}.TrackData_{j}")) {
            let name = |f: &str| db.get_text(&format!("{r}.TrackNameData_0.{f}"));
            let has_names = || {
                db.get_text(&format!("{r}._TrackNameData_instancecount_"))
                    .is_some_and(|n| n != "0")
            };
            match db.get_text(&format!("{r}._metadata_")).as_deref() {
                Some("testring") if !has_names() => {
                    // Season and sprint rows can inherit the entire block, e.g. f2_2026 -> f2.
                    assert!(
                        name("title").is_none()
                            && name("gp_long_name").is_none()
                            && name("gp_long_name_multiline").is_none(),
                        "{label}"
                    );
                    let parent = db.get_text(&format!("{set}.parent_data_set")).unwrap();
                    inherited.insert(label.clone(), parent);
                }
                Some("testring") => {
                    named.insert(label.clone());
                    assert_eq!(name("title").as_deref(), Some("lng_swofty_track_testring_title"));
                    assert_eq!(
                        name("gp_long_name").as_deref(),
                        Some("lng_swofty_track_testring_gp_long_name")
                    );
                    assert_eq!(name("gp_long_name_multiline").as_ref(), Some(&card));
                }
                Some("melbourne") => {
                    donor_rows += 1;
                    if has_names() {
                        donor_blocks.insert(label.clone());
                    }
                    for field in ["title", "gp_long_name", "gp_long_name_multiline"] {
                        assert!(!name(field).unwrap_or_default().starts_with("lng_swofty_"));
                    }
                }
                _ => {}
            }
        }
    }
    assert!(!named.is_empty(), "no cloned testring names");
    assert_eq!(
        named.len() + inherited.len(),
        donor_rows,
        "missing cloned data set"
    );
    assert_eq!(
        named, donor_blocks,
        "activation changed which data sets own names"
    );
    for label in inherited.keys() {
        let resolved = std::iter::successors(Some(label), |s| inherited.get(*s))
            .take(inherited.len() + 1)
            .any(|s| named.contains(s));
        assert!(resolved, "{label} has no parent with the track's own names");
    }
}
