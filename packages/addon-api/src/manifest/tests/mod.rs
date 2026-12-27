mod compat;
mod hud;
mod kind;
mod launcher;
mod operations;
mod options;
mod postfx;
mod shader;

use semver::{Version, VersionReq};

use super::*;

const GRID24: &str = r#"{
      "schema_version": 1,
      "id": "swofty.f1-2026-grid24",
      "name": "F1 2026 - 24-Car Grid",
      "version": "1.0.0",
      "author": "swofty",
      "kind": ["database"],
      "compat": { "game": "f1_25", "game_builds": [">=25251167"], "launcher": ">=0.1.0", "seasons": ["f1_2026"] },
      "requires": [{ "id": "swofty.core", "version": ">=0.1.0" }],
      "conflicts": [{ "id": "*", "touches": "db:entrants.entrant_lists.entrant_list_34.*" }],
      "load_after": ["swofty.track.*"],
      "options": [{ "id": "team_livery", "type": "choice", "default": "titlesponsor",
                    "values": ["titlesponsor", { "value": "tier01", "label": "Tier 1" }, "replica"], "binds": "db" }],
      "operations": { "database": ["db/grid24.json"] }
    }"#;

#[test]
fn time_trial_accepts_only_the_unranked_string() {
    let old = AddonManifest::parse(GRID24).unwrap();
    assert_eq!(old.time_trial, None);
    assert!(serde_json::to_value(&old).unwrap().get("time_trial").is_none());
    let with = |value: &str| {
        let field = format!(r#""time_trial": {value}, "operations":"#);
        AddonManifest::parse(&GRID24.replace(r#""operations":"#, &field))
    };
    let m = with(r#""unranked""#).unwrap();
    assert_eq!(m.time_trial, Some(TimeTrial::Unranked));
    assert_eq!(serde_json::to_value(&m).unwrap()["time_trial"], "unranked");
    for bad in [
        r#""ranked""#,
        r#""Unranked""#,
        "true",
        "false",
        "null",
        "0",
        "[]",
        r#"{"unranked":null}"#,
    ] {
        assert!(with(bad).is_err(), "{bad}");
    }
}

#[test]
fn source_url_is_the_repository_when_it_is_https() {
    let with = |value: &str| {
        let field = format!(r#""repository": {value}, "operations":"#);
        AddonManifest::parse(&GRID24.replace(r#""operations":"#, &field)).unwrap()
    };
    let m = with(r#""https://github.com/me/my-addon""#);
    assert_eq!(m.source_url(), Some("https://github.com/me/my-addon"));
    for not_a_link in [r#""http://example.com/a""#, r#""javascript:alert(1)""#, r#""  ""#] {
        assert_eq!(with(not_a_link).source_url(), None, "{not_a_link}");
    }
    assert_eq!(AddonManifest::parse(GRID24).unwrap().source_url(), None);
}

#[test]
fn a_manifest_without_a_repository_writes_no_repository_field() {
    let m = AddonManifest::parse(GRID24).unwrap();
    assert!(!serde_json::to_string(&m).unwrap().contains("repository"));
}

#[test]
fn parses_design_example() {
    let m = AddonManifest::parse(GRID24).unwrap();
    assert_eq!(m.version, Version::new(1, 0, 0));
    assert!(m.compat.accepts_build(25_251_167));
    assert!(!m.compat.accepts_build(25_000_000));
    assert!(m.compat.accepts_launcher(&Version::new(1, 0, 9)));
    let newer = Compat {
        launcher: Some(VersionReq::parse(">=1.0.9").unwrap()),
        ..m.compat.clone()
    };
    assert!(newer.accepts_launcher(&Version::new(1, 0, 9)));
    assert!(!newer.accepts_launcher(&Version::new(1, 0, 8)));
    assert_eq!(m.options[0].binds, Binds::Db);
}

#[test]
fn rejects_bad_ids_and_paths() {
    assert!(!valid_id("Grid24"));
    assert!(!valid_id("single"));
    assert!(valid_id("author.mod-name"));
    assert!(!relative_inside("../escape.json"));
    assert!(!relative_inside("/abs.json"));
    assert!(relative_inside("db/ops.json"));
    let bad = GRID24.replace("db/grid24.json", "../grid24.json");
    assert!(AddonManifest::parse(&bad).is_err());
}

#[test]
fn rejects_unknown_fields() {
    let bad = GRID24.replace("\"kind\"", "\"kinds\"");
    assert!(AddonManifest::parse(&bad).is_err());
}

#[test]
fn coop_is_optional_and_round_trips() {
    let m = AddonManifest::parse(GRID24).unwrap();
    assert_eq!((m.coop, m.coop()), (None, false));
    assert!(serde_json::to_value(&m).unwrap().get("coop").is_none());
    let with = |extra: &str| {
        GRID24.replace(
            r#""author": "swofty","#,
            &format!(r#""author": "swofty", {extra},"#),
        )
    };
    let m = AddonManifest::parse(&with(r#""coop": true"#)).unwrap();
    assert_eq!((m.coop, m.coop()), (Some(true), true));
    assert_eq!(serde_json::to_value(&m).unwrap()["coop"], true);
    assert_eq!(
        AddonManifest::parse(&serde_json::to_value(&m).unwrap().to_string()).unwrap(),
        m
    );
    assert!(!AddonManifest::parse(&with(r#""coop": false"#)).unwrap().coop());
    assert!(
        AddonManifest::parse(&with(r#""coop": false, "category": "helmets""#))
            .unwrap()
            .coop()
    );
    assert!(AddonManifest::parse(&with(r#""coop": "yes""#)).is_err());
}

#[test]
fn a_track_without_code_is_coop_unless_it_says_no() {
    let coop = |extra: serde_json::Value| {
        let mut m = serde_json::json!({
            "schema_version": 1,
            "id": "demo.track",
            "name": "Track",
            "version": "1.0.0",
            "author": "swofty",
            "category": "tracks",
        });
        m.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        AddonManifest::parse(&m.to_string()).unwrap().coop()
    };
    let native = serde_json::json!({"native": [{"dll": "native/p.dll"}]});
    assert!(coop(serde_json::json!({})));
    assert!(!coop(serde_json::json!({"coop": false})));
    assert!(!coop(serde_json::json!({"operations": native})));
    assert!(coop(serde_json::json!({"operations": native, "coop": true})));
    let program = serde_json::json!({"linux": "bin/helper", "windows": "bin/helper.exe"});
    assert!(coop(serde_json::json!({"launcher": {"program": program}})));
    assert!(!coop(
        serde_json::json!({"launcher": {"program": program, "build": true}})
    ));
    assert!(!coop(serde_json::json!({"category": "cars"})));
}
