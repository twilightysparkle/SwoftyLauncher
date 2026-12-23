use semver::VersionReq;

use super::*;
use crate::Result;

#[test]
fn live_graphs_allow_shared_labels_with_strict_bounds() {
    use crate::manifest::{GraphColour, MAX_GRAPHS};
    use serde_json::json;
    let mut doc: serde_json::Value = serde_json::from_str(GRID24).unwrap();
    doc["options"] = json!([{
        "id":"throttle","type":"toggle","default":true,"binds":"native",
        "graph":{"id":"pedal","label":"Throttle","x":"ms"}
    }]);
    let parse = |d: &serde_json::Value| AddonManifest::parse(&d.to_string());
    assert!(parse(&doc).is_err());
    doc["operations"] = json!({"native":[{"dll":"native/grid.dll"}]});
    let m = parse(&doc).unwrap();
    assert_eq!(m.options[0].graph.as_ref().unwrap().colour, GraphColour::White);
    for (field, value) in [
        ("label", json!("  ")),
        ("label", json!("two\nlines")),
        ("label", json!("я".repeat(25))),
        ("id", json!("a/b")),
        ("id", json!("x".repeat(41))),
        ("x", json!("minutes")),
        ("colour", json!("pink")),
        ("samples", json!([0, 1])),
        ("url", json!("https://example.com")),
    ] {
        let mut bad = doc.clone();
        bad["options"][0]["graph"][field] = value;
        assert!(parse(&bad).is_err(), "{field}");
    }
    for (field, value) in [
        ("hidden", json!(true)),
        ("binds", json!("db")),
        ("graph", json!(null)),
    ] {
        let mut bad = doc.clone();
        bad["options"][0][field] = value;
        assert!(parse(&bad).is_err(), "{field}");
    }
    let mut full = m.clone();
    full.options[0].graph.as_mut().unwrap().label = "я".repeat(24);
    for i in 0..MAX_GRAPHS {
        let mut other = full.options[0].clone();
        other.id = format!("option_{i}");
        if i > 0 {
            other.graph.as_mut().unwrap().id = format!("preview_{i}");
        }
        full.options.push(other);
    }
    full.validate().unwrap();
    full.options[1].graph.as_mut().unwrap().x = crate::manifest::GraphAxis::Percent;
    assert!(full.validate().is_err(), "shared IDs must agree");
    full.options[1].graph.as_mut().unwrap().id = "extra".into();
    assert!(full.validate().is_err(), "too many IDs");
}

#[test]
fn actions_are_native_buttons_without_values() {
    use serde_json::json;
    let mut doc: serde_json::Value = serde_json::from_str(GRID24).unwrap();
    doc["options"] = json!([{"id":"calibrate","type":"action","binds":"native","in_session":true}]);
    let parse = |d: &serde_json::Value| AddonManifest::parse(&d.to_string());
    assert!(parse(&doc).is_err());
    doc["operations"] = json!({"native":[{"dll":"native/grid.dll"}]});
    let m = parse(&doc).unwrap();
    let o = &m.options[0];
    assert!(o.states().is_empty());
    assert!(o.normalise(&json!(true)).is_none());
    assert!(serde_json::to_value(o).unwrap().get("default").is_none());
    assert_eq!(
        parse(&serde_json::to_value(&m).unwrap()).unwrap().options,
        m.options
    );
    for (field, value) in [
        ("binds", json!("db")),
        ("min", json!(1)),
        ("step", json!(1)),
        ("max", json!(2)),
        ("default", json!(null)),
        ("default", json!(false)),
        ("values", json!(["x"])),
        ("command", json!("run")),
        ("url", json!("https://example.com")),
        ("payload", json!({})),
        ("hidden", json!(true)),
        ("needs", json!([{"id":"other.addon"}])),
    ] {
        let mut bad = doc.clone();
        bad["options"][0][field] = value;
        assert!(parse(&bad).is_err(), "{field}");
    }
    let mut full = m.clone();
    full.options = (0..crate::option::MAX_ACTIONS)
        .map(|i| {
            let mut row = o.clone();
            row.id = format!("button_{i}");
            row
        })
        .collect();
    full.validate().unwrap();
    full.options.push(o.clone());
    assert!(full.validate().is_err());
}

#[test]
fn keybinds_are_bound_native_inputs_with_canonical_defaults() {
    let m = with_toggle(
        r#"{"id":"shift","type":"keybind","default":"wheel.up","binds":"native","in_session":true}"#,
    )
    .unwrap();
    let o = m.options.last().unwrap();
    let states = o.states();
    assert!(states.len() < 256);
    for (i, s) in states.iter().enumerate() {
        assert_eq!(o.index(&s.value), Some(i));
        assert_eq!(o.normalise(&s.value).as_ref(), Some(&s.value));
        assert_eq!(o.text(&s.value), s.text);
    }
    for (key, label) in [
        ("key.49", "1"),
        ("key.187", "="),
        ("pad.rb", "Pad RB"),
        ("none", "Unassigned"),
        ("mouse.x2", "Mouse 5"),
        ("wheel.down", "Wheel down"),
    ] {
        assert_eq!(o.text(&key.into()), label);
    }
    for bad in [
        "key.01",
        "key.27",
        "key.999",
        "pad.unknown",
        "mouse.x3",
        "wheel.left",
        "CTRL+A",
        "",
    ] {
        let mut o = o.clone();
        o.default = bad.into();
        assert!(o.validate().is_err());
    }
    for invalid in [
        r#"{"id":"x","type":"keybind","binds":"native"}"#,
        r#"{"id":"x","type":"keybind","binds":"db","default":"none"}"#,
        r#"{"id":"x","type":"keybind","binds":"native","default":"none","min":1}"#,
        r#"{"id":"x","type":"keybind","binds":"native","default":"none","values":["none"]}"#,
    ] {
        assert!(with_toggle(invalid).is_err());
    }
    let mut full = m.clone();
    full.options = (0..crate::option::MAX_KEYBINDS)
        .map(|i| {
            let mut row = o.clone();
            row.id = format!("action_{i}");
            row
        })
        .collect();
    full.validate().unwrap();
    full.options.push(o.clone());
    assert!(full.validate().is_err());
}

use serde_json::{Value, json};

fn conditional(options: Value) -> Result<AddonManifest> {
    let mut doc: Value = serde_json::from_str(GRID24).unwrap();
    doc["options"] = options;
    AddonManifest::parse(&doc.to_string())
}

#[test]
fn visible_when_can_hide_plugin_maintained_values() {
    let rows = json!([
        {"id":"distance","type":"slider","min":0.0,"max":100.0,"step":1.0,"default":0,
         "binds":"native","in_session":true,"visible_when":false},
        {"id":"use_measurement","type":"toggle","default":true,"binds":"native",
         "visible_when":{"option":"distance","not_equals":0}}
    ]);
    let m = conditional(rows.clone()).unwrap();
    assert!(m.options[0].visible_when.is_never());
    assert_eq!(serde_json::to_value(&m).unwrap()["options"], rows);
    assert_eq!(
        crate::option::visibility_tests(&m.options).unwrap()[1][0].source,
        0
    );
}

#[test]
fn visible_when_validates_the_source_type_and_round_trips() {
    let options = json!([
        {"id":"brake", "type":"choice", "binds":"native", "default":"off",
         "values":["off", {"value":"x1","label":"Side 1"}]},
        {"id":"rise", "type":"slider", "binds":"native", "min":0.0, "max":1.0, "step":0.1, "default":0.5,
         "visible_when":{"option":"brake","not_equals":"off"}},
        {"id":"curve", "type":"toggle", "binds":"native", "default":true,
         "visible_when":{"option":"rise","equals":0.3}},
        {"id":"strength", "type":"toggle", "binds":"db", "default":false,
         "visible_when":{"option":"curve","equals":true}}
    ]);
    let manifest = conditional(options.clone()).unwrap();
    assert_eq!(serde_json::to_value(manifest).unwrap()["options"], options);
}

#[test]
fn visible_when_rejects_bad_conditions() {
    for bad in [
        json!(null),
        json!({}),
        json!({"option":"mode"}),
        json!({"option":"missing","equals":true}),
        json!({"option":"child","equals":false}),
        json!({"option":"mode","equals":"on","not_equals":"off"}),
        json!({"option":"mode","equals":"on","extra":false}),
        json!({"option":"mode","equals":"On label"}),
        json!({"option":"mode","not_equals":"absent"}),
        json!({"option":"mode","equals":true}),
        json!({"option":"mode","equals":["on"]}),
        json!({"option":"active","equals":"true"}),
        json!({"option":"active","not_equals":0}),
        json!({"option":"level","equals":11}),
        json!({"option":"level","not_equals":3}),
    ] {
        let opts = json!([
            {"id":"mode","type":"choice","default":"off","values":["off",{"value":"on","label":"On label"}],"binds":"db"},
            {"id":"active","type":"toggle","default":false,"binds":"native"},
            {"id":"level","type":"slider","default":0,"min":0,"max":10,"step":2,"binds":"native"},
            {"id":"child","type":"toggle","default":false,"binds":"db","visible_when":bad}
        ]);
        assert!(conditional(opts).is_err(), "{bad}");
    }
}

#[test]
fn visible_when_allows_four_links_and_forward_references_but_no_cycles() {
    let mut rows = vec![json!({"id":"root","type":"toggle","binds":"native","default":true})];
    for i in 1..=5 {
        let parent = rows.last().unwrap()["id"].clone();
        rows.push(json!({"id":format!("child{i}"),"type":"toggle","default":true,
                        "binds":"native","visible_when":{"option":parent,"equals":true}}));
    }
    assert!(
        conditional(json!(rows))
            .unwrap_err()
            .to_string()
            .contains("visible_when")
    );
    rows.pop();
    rows.reverse();
    assert!(conditional(json!(rows)).is_ok());
    rows[3]["visible_when"]["option"] = json!("child2");
    assert!(
        conditional(json!(rows))
            .unwrap_err()
            .to_string()
            .contains("cycle")
    );
}

#[test]
fn an_option_can_be_hidden_from_addon_settings() {
    let m = AddonManifest::parse(GRID24).unwrap();
    assert!(!m.options[0].hidden);
    assert!(
        serde_json::to_value(&m).unwrap()["options"][0]
            .get("hidden")
            .is_none()
    );
    let m =
        AddonManifest::parse(&GRID24.replace(r#""binds": "db" }]"#, r#""binds": "db", "hidden": true }]"#))
            .unwrap();
    assert!(m.options[0].hidden);
    assert_eq!(serde_json::to_value(&m).unwrap()["options"][0]["hidden"], true);
}

fn with_toggle(option: &str) -> Result<AddonManifest> {
    AddonManifest::parse(&GRID24.replace(r#""binds": "db" }]"#, &format!(r#""binds": "db" }}, {option}]"#)))
}

#[test]
fn a_toggle_needs_addons_by_id_or_with_a_version_range() {
    let m = with_toggle(
        r#"{ "id": "istanbul_park", "type": "toggle", "default": true, "binds": "db",
                 "needs": ["track.istanbul_park", { "id": "swofty.std", "version": ">=1.8.0" }] }"#,
    )
    .unwrap();
    let needs = &m.options[1].needs;
    assert_eq!(needs[0].id, "track.istanbul_park");
    assert_eq!(needs[0].version, VersionReq::STAR);
    assert_eq!(needs[1].to_string(), "swofty.std >=1.8.0");
    let json = serde_json::to_value(&m).unwrap();
    assert_eq!(
        json["options"][1]["needs"],
        serde_json::json!(["track.istanbul_park", { "id": "swofty.std", "version": ">=1.8.0" }])
    );
    assert_eq!(AddonManifest::parse(&json.to_string()).unwrap(), m);
    assert!(json["options"][0].get("needs").is_none());
}

#[test]
fn a_bad_need_is_a_manifest_error() {
    let err = |needs: &str| {
        with_toggle(&format!(
                r#"{{ "id": "istanbul_park", "type": "toggle", "default": false, "binds": "db", "needs": {needs} }}"#
            ))
            .unwrap_err()
            .to_string()
    };
    assert!(err(r#"["Istanbul Park"]"#).contains(r#""Istanbul Park" is not an addon id"#));
    assert!(
        err(r#"[{ "id": "track.istanbul_park", "versoin": "1" }]"#).contains(r#""versoin" is not a key"#)
    );
    assert!(err(r#"[{ "id": "track.istanbul_park", "version": "soon" }]"#).contains(r#"version "soon""#));
    assert!(err(r#"[{ "version": "1" }]"#).contains("an addon needs its id"));
    assert!(err("[3]").contains("3 is not an addon id"));
    assert!(
        err(r#"["swofty.f1-2026-grid24"]"#).contains("option istanbul_park: needs names the addon itself")
    );
    let choice = AddonManifest::parse(&GRID24.replace(
        r#""binds": "db" }]"#,
        r#""binds": "db", "needs": ["track.istanbul_park"] }]"#,
    ))
    .unwrap_err()
    .to_string();
    assert!(
        choice.contains("option team_livery: needs is only for a toggle"),
        "{choice}"
    );
    let reserved = with_toggle(r#"{ "id": "addon", "type": "toggle", "default": false, "binds": "db" }"#)
        .unwrap_err()
        .to_string();
    assert!(
        reserved.contains("option addon: the id addon is reserved"),
        "{reserved}"
    );
}

fn with_choice(count: usize) -> Result<AddonManifest> {
    let values: Vec<String> = (0..count).map(|i| format!("\"{}\"", 2000 + i)).collect();
    with_toggle(&format!(
        r#"{{ "id": "start_season", "type": "choice", "default": "2000", "binds": "native", "values": [{}] }}"#,
        values.join(", ")
    ))
}

#[test]
fn a_choice_takes_up_to_32_values() {
    assert_eq!(with_choice(17).unwrap().options[1].values.len(), 17);
    assert_eq!(with_choice(32).unwrap().options[1].values.len(), 32);
    assert!(with_choice(33).is_err());
}
