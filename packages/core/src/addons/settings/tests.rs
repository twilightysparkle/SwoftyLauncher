use std::collections::BTreeMap;

use serde_json::Value;

use crate::content::track_package::TrackPackage;
use crate::profile::Profile;

use super::render::*;
use super::requests::*;
use super::session::*;
use super::*;
use crate::manifest::AddonManifest;

fn manifest() -> AddonManifest {
    AddonManifest::parse(
            r#"{
              "schema_version": 1, "id": "a.grid", "name": "Grid", "version": "1.0.0", "author": "a",
              "compat": { "game": "f1_25" },
              "options": [
                { "id": "livery", "type": "choice", "default": "title", "binds": "db",
                  "values": ["title", { "value": "tier01", "label": "Tier 1" }, "replica"] },
                { "id": "audi", "type": "toggle", "default": false, "binds": "db" },
                { "id": "offset", "type": "slider", "min": -1, "max": 1, "step": 0.25, "default": 0, "binds": "native" },
                { "id": "count", "type": "slider", "min": 0, "max": 10, "step": 2, "default": 4, "binds": "native" }
              ],
              "operations": { "native": [{ "dll": "native/grid.dll" }] }
            }"#,
        )
        .unwrap()
}

fn installed() -> BTreeMap<String, AddonManifest> {
    let mut m = BTreeMap::from([(
        crate::addons::builtin::CORE_ID.to_owned(),
        crate::addons::builtin::core_manifest(),
    )]);
    m.insert("a.grid".into(), manifest());
    m
}

#[test]
fn lists_the_early_plugins_of_enabled_addons() {
    let mut installed = installed();
    let early = AddonManifest::parse(
        r#"{
              "schema_version": 1, "id": "a.early", "name": "Early", "version": "1.0.0", "author": "a",
              "compat": { "game": "f1_25" },
              "operations": { "native": [
                { "dll": "native/early.dll", "capabilities": ["assets"], "early": true },
                { "dll": "native/late.dll", "capabilities": ["log"] }
              ] }
            }"#,
    )
    .unwrap();
    installed.insert("a.early".into(), early);
    let mut p = Profile::new("x");
    let s = SessionSettings::build(&p, &installed, None).unwrap();
    assert!(s.early_plugins.is_empty());
    assert!(serde_json::to_value(&s).unwrap().get("early_plugins").is_none());
    p.set_enabled("a.early", true).unwrap();
    let s = SessionSettings::build(&p, &installed, None).unwrap();
    assert_eq!(s.early_plugins, ["early.dll"]);
    assert_eq!(
        serde_json::to_value(&s).unwrap()["early_plugins"],
        serde_json::json!(["early.dll"])
    );
}

#[test]
fn djb2_matches_the_game() {
    assert_eq!(djb2("swofty_set"), 0x5fdf279c);
    assert_eq!(djb2("swofty_settings"), 0x90c2d901);
    assert_eq!(djb2(""), 0x1505);
}

#[test]
fn slider_grids_and_text() {
    let m = manifest();
    let offset = &m.options[2];
    let states = offset.states();
    assert_eq!(states.len(), 9);
    assert_eq!(states[0].text, "-1.00");
    assert_eq!(states[5].value, serde_json::json!(0.25));
    assert_eq!(offset.normalise(&serde_json::json!(0.26)), None);
    assert_eq!(
        offset.normalise(&serde_json::json!(0.5000000001)),
        Some(serde_json::json!(0.5))
    );
    let count = &m.options[3];
    assert_eq!(
        count.states().iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
        ["0", "2", "4", "6", "8", "10"]
    );
    assert_eq!(
        count.normalise(&serde_json::json!(6.0)),
        Some(serde_json::json!(6))
    );
    assert_eq!(count.text(&serde_json::json!(8)), "8");
    assert_eq!(m.options[0].text(&serde_json::json!("tier01")), "Tier 1");
}

#[test]
fn rejects_bad_options() {
    let base = |opt: &str| {
        format!(
            r#"{{"schema_version":1,"id":"a.b","name":"B","version":"1.0.0","author":"a",
                "compat":{{"game":"f1_25"}},"options":[{opt}]}}"#
        )
    };
    for bad in [
        r#"{"id":"Bad","type":"toggle","default":true,"binds":"native"}"#,
        r#"{"id":"t","type":"toggle","default":1,"binds":"native"}"#,
        r#"{"id":"s","type":"slider","min":0,"max":10,"default":0,"binds":"native"}"#,
        r#"{"id":"s","type":"slider","min":0,"max":10,"step":3,"default":0,"binds":"native"}"#,
        r#"{"id":"s","type":"slider","min":0,"max":1000,"step":1,"default":0,"binds":"native"}"#,
        r#"{"id":"s","type":"slider","min":0,"max":10,"step":1,"default":0.5,"binds":"native"}"#,
        r#"{"id":"c","type":"choice","values":[],"default":"a","binds":"db"}"#,
        r#"{"id":"c","type":"choice","values":["a","a"],"default":"a","binds":"db"}"#,
        r#"{"id":"c","type":"choice","values":["a"],"default":"b","binds":"db"}"#,
        r#"{"id":"c","type":"string","default":"b","binds":"db"}"#,
    ] {
        assert!(
            AddonManifest::parse(&base(bad)).is_err(),
            "{bad} should be rejected"
        );
    }
}

#[test]
fn session_file_lists_built_maps_in_order() {
    let p = Profile::new("x");
    let pkg = |code: &str, name: &str| {
        TrackPackage::parse(
                format!(
                    r#"{{"track_code":"{code}","track_name":"{name}","version":"1.0.0","author_name":"a","erp":"{code}.erp","description":"d","activation":{{"copy_from_track":"melbourne"}}}}"#
                )
                .as_bytes(),
            )
            .unwrap()
    };
    let packages = [pkg("okayama", "Okayama"), pkg("bahrain24", "Sepang")];
    let mut s = SessionSettings::build(&p, &installed(), None).unwrap();
    s.set_maps(packages.iter().map(|p| (p, "")));
    let codes: Vec<&str> = s.maps.iter().map(|m| m.code.as_str()).collect();
    assert_eq!(codes, ["okayama", "bahrain24"]);
    assert_eq!(s.maps[1].name, "Sepang");
    assert_eq!(
        (s.maps[0].author.as_str(), s.maps[0].description.as_str()),
        ("a", "d")
    );
}

#[test]
fn an_action_has_no_setting_or_template_value() {
    let mut m = manifest();
    m.options.insert(
        1,
        serde_json::from_str(r#"{"id":"calibrate","type":"action","binds":"native","in_session":true}"#)
            .unwrap(),
    );
    m.validate().unwrap();
    let mut p = Profile::new("one");
    p.set_enabled(&m.id, true).unwrap();
    let before = serde_json::to_value(&p).unwrap();
    for bad in [Value::Null, true.into(), 0.into(), "run".into()] {
        assert!(p.set_option(&m, "calibrate", bad).is_err());
    }
    let installed = BTreeMap::from([(m.id.clone(), m.clone())]);
    let settings = SessionSettings::build(&p, &installed, None).unwrap();
    let rows = &settings.addons[0].options;
    assert_eq!(rows[1].id, "calibrate");
    assert!(rows[1].states.is_empty());
    assert_eq!(rows[2].id, "audi");
    assert_eq!(before, serde_json::to_value(&p).unwrap());
    assert!(render_text("{{calibrate}}", &m, &p, &OnAddons::default()).is_err());
}

#[test]
fn map_rows_only_shift_the_home_page_after_linking_the_build() {
    let mut m = manifest();
    m.options = serde_json::from_value(serde_json::json!([
        {"id":"enabled","type":"toggle","default":true,"binds":"native","in_session":true},
        {"id":"level","type":"toggle","default":true,"binds":"native","in_session":true,
         "visible_when":{"option":"enabled","equals":true}}
    ]))
    .unwrap();
    m.validate().unwrap();
    let mut profile = Profile::new("x");
    profile.set_enabled(&m.id, true).unwrap();
    let id = m.id.clone();
    let mut s = SessionSettings::build(&profile, &BTreeMap::from([(id.clone(), m)]), None).unwrap();
    let exported = s.addons[0].option_pages.clone().unwrap();
    assert_eq!(exported.home, exported.pause);
    assert_eq!(exported.home[1].option, Some(1));
    let package = TrackPackage::parse(
        br#"{"track_code":"okayama","erp":"okayama.erp","activation":{"copy_from_track":"melbourne"}}"#,
    )
    .unwrap();
    s.set_maps(std::iter::once((&package, id.as_str())));
    let built = s.addons[0].option_pages.as_ref().unwrap();
    assert_eq!(built.home[0].option, None);
    assert_eq!(built.home[1..], exported.home);
    assert_eq!(built.pause, exported.pause);
}

#[test]
fn visible_when_filters_rows_without_touching_profile_or_session_values() {
    let mut m = manifest();
    m.options = serde_json::from_value(serde_json::json!([
        {"id":"master","type":"toggle","default":false,"binds":"native","hidden":true},
        {"id":"auto_center","type":"toggle","default":true,"binds":"native","in_session":true,
         "visible_when":{"option":"master","equals":true}},
        {"id":"center_speed","type":"slider","default":100,"min":5,"max":500,"step":5,
         "binds":"native","in_session":true,"visible_when":{"option":"auto_center","not_equals":false}}
    ]))
    .unwrap();
    m.validate().unwrap();
    let mut p = Profile::new("x");
    p.set_enabled(&m.id, true).unwrap();
    let on = OnAddons::default();
    let rows = |p: &Profile| {
        on.visible_options(p, &m)
            .into_iter()
            .map(|o| o.id.as_str())
            .collect::<Vec<_>>()
    };
    // A hidden flag keeps the source out of the game's page, but the launcher still offers it.
    assert_eq!(rows(&p), ["master"]);
    p.set_option(&m, "master", true.into()).unwrap();
    assert_eq!(rows(&p), ["master", "auto_center", "center_speed"]);
    p.set_option(&m, "center_speed", 150.into()).unwrap();
    p.set_option(&m, "auto_center", false.into()).unwrap();
    assert_eq!(rows(&p), ["master", "auto_center"]);
    assert_eq!(p.option(&m, &m.options[2]), 150);
    let settings = SessionSettings::build(&p, &BTreeMap::from([(m.id.clone(), m.clone())]), None).unwrap();
    let opts = &settings.addons[0].options;
    assert_eq!(opts.len(), 3);
    assert_eq!(opts[2].current, 29);
    assert!(!opts[2].hidden);
    let pages = serde_json::to_value(&settings.addons[0].option_pages).unwrap();
    assert_eq!(
        pages["home"],
        serde_json::json!([
            {"option":1,"heading":false}, {"option":2,"heading":false}
        ])
    );
    assert_eq!(pages["home"], pages["pause"]);
    let wire = serde_json::to_value(opts).unwrap();
    assert!(wire[0].get("visible_when").is_none());
    assert_eq!(
        wire[2]["visible_when"],
        serde_json::json!([
            {"source":1,"state":0,"negate":true},
            {"source":0,"state":1,"negate":false}
        ])
    );
    p.set_option(&m, "auto_center", true.into()).unwrap();
    assert_eq!(rows(&p).last(), Some(&"center_speed"));
    assert_eq!(p.option(&m, &m.options[2]), 150);
    let mut off = on;
    off.force_off(&m.id, "master");
    assert_eq!(off.visible_options(&p, &m).len(), 1);
    assert_eq!(p.option(&m, &m.options[0]), true);
    m.options[0].visible_when = serde_json::from_str("false").unwrap();
    m.options[0].hidden = false;
    m.options[0].in_session = true;
    m.validate().unwrap();
    assert_eq!(OnAddons::default().visible_options(&p, &m).len(), 2);
    let settings = SessionSettings::build(&p, &BTreeMap::from([(m.id.clone(), m)]), None).unwrap();
    let source = &settings.addons[0].options[0];
    assert!(source.hidden && source.in_session);
    assert_eq!(source.current, 1);
}

#[test]
fn keybind_conflicts_are_per_addon_and_keep_both_values_until_the_player_decides() {
    let mut m = manifest();
    m.options=serde_json::from_value(serde_json::json!([
        {"id":"up","type":"keybind","default":"wheel.up","binds":"native","in_session":true},
        {"id":"down","type":"keybind","default":"wheel.down","binds":"native","in_session":true},
        {"id":"gas","type":"keybind","default":"none","binds":"native","in_session":true},
        {"id":"time","type":"slider","default":10,"min":0,"max":100,"step":1,"binds":"native","in_session":true,
         "visible_when":{"option":"gas","not_equals":"none"}}
    ])).unwrap();
    m.validate().unwrap();
    let mut p = Profile::new("one");
    p.set_enabled(&m.id, true).unwrap();
    let on = OnAddons::default();
    assert_eq!(on.visible_options(&p, &m).len(), 3);
    assert_eq!(
        p.binding_conflict(&m, "gas", &"wheel.up".into()).unwrap().id,
        "up"
    );
    assert!(p.binding_conflict(&m, "up", &"none".into()).is_none());
    assert!(p.set_option(&m, "gas", "key.012".into()).is_err());
    p.set_option(&m, "gas", "pad.rt".into()).unwrap();
    assert_eq!(on.visible_options(&p, &m).len(), 4);
    let settings = SessionSettings::build(&p, &BTreeMap::from([(m.id.clone(), m.clone())]), None).unwrap();
    let gas = &settings.addons[0].options[2];
    assert_eq!(gas.states[gas.current].value, "pad.rt");
    assert_eq!(p.option(&m, &m.options[0]), "wheel.up");
    p.set_option(&m, "gas", "none".into()).unwrap();
    assert_eq!(on.visible_options(&p, &m).len(), 3);
}

#[test]
fn sections_only_change_display_order() {
    let mut addons = installed();
    let options = &mut addons.get_mut("a.grid").unwrap().options;
    fn sections(o: &AddonOption) -> Option<&str> {
        o.section.as_deref()
    }
    assert_eq!(
        option_sections(options, sections),
        [(None, options.iter().collect())]
    );
    options[0].section = Some("Team".into());
    options[1].section = Some("Advanced".into());
    options[3].section = Some(" Team ".into());
    assert_eq!(
        option_sections(options, sections),
        [
            (None, vec![&options[2]]),
            (Some("Team"), vec![&options[0], &options[3]]),
            (Some("Advanced"), vec![&options[1]]),
        ]
    );
    let settings = SessionSettings::build(&Profile::new("x"), &addons, None).unwrap();
    let json = serde_json::to_value(&settings.addons[1].options).unwrap();
    assert_eq!(json[0]["section"], "Team");
    assert!(json[2].get("section").is_none());
    assert_eq!(json[3]["states"][0]["command"], "swofty_set:a.grid:count:0");
}

#[test]
fn session_file_lists_every_addon_with_states_and_commands() {
    let mut p = Profile::new("x");
    let m = manifest();
    p.set_option(&m, "livery", serde_json::json!("replica")).unwrap();
    let s = SessionSettings::build(&p, &installed(), Some("Z:\\r.json".into())).unwrap();
    assert_eq!(s.addons[0].id, crate::addons::builtin::CORE_ID);
    assert!(s.addons[0].locked && s.addons[0].enabled);
    let grid = &s.addons[1];
    assert!(!grid.enabled && !grid.locked);
    assert_eq!(grid.author, "a");
    assert_eq!(grid.dlls, ["grid.dll"]);
    assert_eq!(grid.enable_commands[1], "swofty_enable:a.grid:1");
    assert_eq!(grid.options[0].current, 2);
    assert_eq!(grid.options[0].states[2].command, "swofty_set:a.grid:livery:2");
    assert_eq!(grid.options[2].current, 4);
    assert!(s.commands().any(|c| c == RESTART_COMMAND));
    let json = serde_json::to_value(&s).unwrap();
    assert_eq!(json["addons"][1]["options"][0]["type"], "choice");
    assert!(json.get("mods").is_none());
    assert_eq!(serde_json::from_value::<SessionSettings>(json).unwrap(), s);
    assert!(SessionSettings::build(&Profile::vanilla(), &installed(), None).is_err());
}

#[test]
fn mods_list_serialises_under_its_own_key_and_round_trips() {
    let mut s = SessionSettings::build(&Profile::new("x"), &installed(), None).unwrap();
    assert!(serde_json::to_value(&s).unwrap().get("mods").is_none());
    s.set_mods(
        [SessionMod {
            id: "ts.sauber".into(),
            name: "Sauber 2026".into(),
            version: "1.2.0".into(),
            author: "Team Simplified".into(),
            description: String::new(),
        }]
        .into_iter(),
    );
    let json = serde_json::to_value(&s).unwrap();
    assert_eq!(json["mods"][0]["id"], "ts.sauber");
    assert_eq!(json["mods"][0]["name"], "Sauber 2026");
    assert_eq!(serde_json::from_value::<SessionSettings>(json).unwrap(), s);
}

#[test]
fn managed_addon_is_locked_in_game() {
    let mut installed = installed();
    let managed = AddonManifest::parse(
        r#"{"schema_version":1,"id":"teamsimplified.mods","name":"Simplified for Swofty",
                "version":"0.5.0","author":"Team Simplified","compat":{"game":"f1_25"}}"#,
    )
    .unwrap();
    installed.insert("teamsimplified.mods".into(), managed);
    let mut p = Profile::new("x");
    p.set_enabled("teamsimplified.mods", true).unwrap();
    let s = SessionSettings::build(&p, &installed, None).unwrap();
    let a = s.addons.iter().find(|a| a.id == "teamsimplified.mods").unwrap();
    assert!(a.locked && a.enabled);
    let grid = s.addons.iter().find(|a| a.id == "a.grid").unwrap();
    assert!(!grid.locked);
}

fn screens_manifest(id: &str, screens: &str) -> AddonManifest {
    AddonManifest::parse(&format!(
        r#"{{ "schema_version": 1, "id": "{id}", "name": "S", "version": "1.0.0", "author": "a",
                 "compat": {{ "game": "f1_25" }}, "operations": {{ "screens": [{screens}] }} }}"#
    ))
    .unwrap()
}

#[test]
fn session_file_lists_enabled_screens_and_omits_an_empty_ui_block() {
    let mut addons = installed();
    addons.insert(
            "a.pages".into(),
            screens_manifest(
                "a.pages",
                r#"{ "name": "swofty_addon_0", "file": "ui/page0.ui", "flow": "flow_options", "anchor": "settings_container", "view_model": true },
                   { "name": "swofty_addon_1", "file": "ui/page1.ui", "flow": "flow_options" }"#,
            ),
        );
    addons.insert(
        "b.off".into(),
        screens_manifest("b.off", r#"{ "name": "off_page", "file": "ui/off.ui" }"#),
    );
    let mut p = Profile::new("x");
    let none = SessionSettings::build(&p, &addons, None).unwrap();
    assert_eq!(none.ui, None);
    assert!(serde_json::to_value(&none).unwrap().get("ui").is_none());
    p.set_enabled("a.pages", true).unwrap();
    let s = SessionSettings::build(&p, &addons, None).unwrap();
    let ui = s.ui.as_ref().unwrap();
    assert!(ui.register && !ui.strict && ui.recover);
    let names: Vec<&str> = ui.screens.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["swofty_addon_0", "swofty_addon_1"]);
    assert_eq!(ui.screens[0].file, "ui/swofty_addon_0.ui");
    assert_eq!(ui.screens[0].anchor.as_deref(), Some("settings_container"));
    assert!(ui.screens[0].view_model && !ui.screens[1].view_model);
    let json = serde_json::to_value(&s).unwrap();
    assert_eq!(json["ui"]["screens"][1]["flow"], "flow_options");
    assert!(json["ui"]["screens"][1].get("anchor").is_none());
    let back: SessionSettings = serde_json::from_value(json).unwrap();
    assert_eq!(back, s);
    addons.insert(
        "c.clash".into(),
        screens_manifest("c.clash", r#"{ "name": "swofty_addon_0", "file": "ui/x.ui" }"#),
    );
    p.set_enabled("c.clash", true).unwrap();
    assert!(SessionSettings::build(&p, &addons, None).is_err());
}

#[test]
fn merges_requests_and_tracks_rebuilds() {
    let addons = installed();
    let mut p = Profile::new("x");
    p.set_enabled("a.grid", true).unwrap();
    assert!(p.rebuild_pending(&addons).is_empty());
    let req: Requests = serde_json::from_str(
        r#"{"schema":1,"profile":"x","seq":2,
                "options":{"a.grid":{"livery":"tier01","offset":0.5,"nope":1},"z.missing":{"a":1}},
                "enabled":{"a.grid":false,"swofty.core":false},"relaunch":true}"#,
    )
    .unwrap();
    let out = merge(&mut p, &addons, &req);
    assert_eq!(
        out.changed,
        [
            "a.grid.livery = Tier 1",
            "a.grid.offset = 0.50",
            "a.grid disabled"
        ]
    );
    assert_eq!(out.skipped.len(), 3);
    assert!(out.relaunch);
    assert_eq!(merge(&mut p, &addons, &req).changed, Vec::<String>::new());
    assert!(p.rebuild_pending(&addons).is_empty());
    p.set_enabled("a.grid", true).unwrap();
    assert_eq!(p.rebuild_pending(&addons), ["a.grid.livery"]);
    p.mark_built(&addons);
    assert!(p.rebuild_pending(&addons).is_empty());
    p.set_option(&addons["a.grid"], "livery", serde_json::json!("title"))
        .unwrap();
    assert_eq!(p.rebuild_pending(&addons), ["a.grid.livery"]);
    assert!(!p.options.contains_key("a.grid") || !p.options["a.grid"].contains_key("livery"));
}

#[test]
fn renders_database_ops_from_options() {
    let m = manifest();
    let mut p = Profile::new("x");
    p.set_option(&m, "count", serde_json::json!(8)).unwrap();
    let mut doc = serde_json::json!({"schema_version": 1, "ops": [
        {"op": "set", "select": "t.r", "field": "n", "value": "{{count}}"},
        {"op": "set", "select": "t.r", "field": "l", "value": "{{ livery }}-{{audi}}", "when": {"livery": "title"}},
        {"op": "set", "select": "t.r", "field": "a", "value": "1", "when": {"audi": true}}
    ]});
    render_ops(&mut doc, &m, &p, &OnAddons::default()).unwrap();
    let ops = doc["ops"].as_array().unwrap();
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0]["value"], "8");
    assert_eq!(ops[1]["value"], "title-false");
    assert!(ops[1].get("when").is_none());
    let mut bad = serde_json::json!({"ops": [{"op": "set", "value": "{{missing}}"}]});
    assert!(render_ops(&mut bad, &m, &p, &OnAddons::default()).is_err());
    let mut bad = serde_json::json!({"ops": [{"op": "set", "value": "x", "when": {"livery": "nope"}}]});
    assert!(render_ops(&mut bad, &m, &p, &OnAddons::default()).is_err());
}

#[test]
fn renders_material_values_from_options() {
    use crate::asset::{AssetOp, FileKind, OpFile};
    use crate::ops::ErpOp;
    let m = AddonManifest::parse(
            r#"{
              "schema_version": 1, "id": "a.paint", "name": "Paint", "version": "1.0.0", "author": "a",
              "compat": { "game": "f1_25" },
              "options": [
                { "id": "coat", "type": "choice", "default": "1 1 1", "binds": "db",
                  "values": [{ "value": "1 1 1", "label": "Clear" }, { "value": "0, 1, 0", "label": "Green" }] },
                { "id": "flakes", "type": "slider", "min": 0, "max": 1, "step": 0.25, "default": 0, "binds": "db" },
                { "id": "matte", "type": "toggle", "default": false, "binds": "db" }
              ]
            }"#,
        )
        .unwrap();
    let mut p = Profile::new("x");
    p.set_option(&m, "coat", serde_json::json!("0, 1, 0")).unwrap();
    p.set_option(&m, "flakes", serde_json::json!(0.75)).unwrap();
    p.set_option(&m, "matte", serde_json::json!(true)).unwrap();
    let mut doc = serde_json::json!({"schema_version": 1, "ops": [{
        "op": "set-material", "erp": "a.erp", "resource": "eaid://a/paint.material",
        "params": {
            "me_lacquerColour": "{{coat}}",
            "me_flakesStrength": "{{flakes}}",
            "me_flakesColourInfluence": ["{{flakes}}", 0, "{{matte}}"],
            "me_lacquerRoughness": 0.1
        }
    }]});
    render_ops(&mut doc, &m, &p, &OnAddons::default()).unwrap();
    let file = OpFile::from_value(doc, FileKind::Erp).unwrap();
    let AssetOp::Erp(ErpOp::SetMaterial { params, .. }) = &file.ops[0] else {
        panic!("{:?}", file.ops[0]);
    };
    let values = |k: &str| params[k].values().unwrap();
    assert_eq!(values("me_lacquerColour"), [0.0, 1.0, 0.0]);
    assert_eq!(values("me_flakesStrength"), [0.75]);
    assert_eq!(values("me_flakesColourInfluence"), [0.75, 0.0, 1.0]);
    assert_eq!(values("me_lacquerRoughness"), [0.1]);
    p.set_option(&m, "coat", serde_json::json!("1 1 1")).unwrap();
    let mut doc = serde_json::json!({"schema_version": 1, "ops": [{"op": "set-material", "erp": "a.erp", "resource": "r",
            "params": {"me_x": "{{coat}} x"}}]});
    render_ops(&mut doc, &m, &p, &OnAddons::default()).unwrap();
    let file = OpFile::from_value(doc, FileKind::Erp).unwrap();
    let AssetOp::Erp(ErpOp::SetMaterial { params, .. }) = &file.ops[0] else {
        panic!();
    };
    assert_eq!(params["me_x"].values().unwrap_err(), "\"x\" is not a number");
}

fn addon(id: &str, version: &str) -> AddonManifest {
    AddonManifest::parse(&format!(
        r#"{{ "schema_version": 1, "id": "{id}", "name": "{id}", "version": "{version}", "author": "a",
                 "compat": {{ "game": "f1_25" }} }}"#
    ))
    .unwrap()
}

fn rounds() -> AddonManifest {
    AddonManifest::parse(
            r#"{
              "schema_version": 1, "id": "miguel.f2-revamp", "name": "F2 Revamp", "version": "1.0.0", "author": "a",
              "compat": { "game": "f1_25" },
              "options": [
                { "id": "sprint", "type": "toggle", "default": false, "binds": "db" },
                { "id": "istanbul_park", "type": "toggle", "default": false, "binds": "db",
                  "needs": ["track.istanbul_park"] },
                { "id": "imola", "type": "toggle", "default": true, "binds": "native",
                  "needs": [{ "id": "track.imola", "version": ">=2.0.0" }] }
              ],
              "operations": { "database": ["db/rounds.json"] }
            }"#,
        )
        .unwrap()
}

fn kept(doc: &Value) -> Vec<&str> {
    doc["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["field"].as_str().unwrap())
        .collect()
}

#[test]
fn an_op_with_when_addon_applies_only_while_that_addon_is_on() {
    let m = rounds();
    let mut p = Profile::new("x");
    let doc = serde_json::json!({"schema_version": 1, "ops": [
        {"op": "set", "select": "t.r", "field": "always", "value": "1"},
        {"op": "set", "select": "t.r", "field": "round", "value": "1", "when": {"addon": "track.istanbul_park"}},
        {"op": "set", "select": "t.r", "field": "sprint", "value": "1",
         "when": {"addon": "track.istanbul_park", "sprint": true}},
        {"op": "set", "select": "t.r", "field": "v2", "value": "1",
         "when": {"addon": {"id": "track.istanbul_park", "version": ">=2.0.0"}}},
        {"op": "set", "select": "t.r", "field": "both", "value": "1",
         "when": {"addon": ["track.istanbul_park", "track.imola"]}}
    ]});
    let render = |p: &Profile, on: &[AddonManifest]| {
        let mut doc = doc.clone();
        render_ops(&mut doc, &m, p, &OnAddons::new(on)).unwrap();
        doc
    };
    assert_eq!(kept(&render(&p, &[])), ["always"]);
    let istanbul = addon("track.istanbul_park", "1.4.0");
    let out = render(&p, std::slice::from_ref(&istanbul));
    assert_eq!(kept(&out), ["always", "round"]);
    assert!(out["ops"][1].get("when").is_none());
    p.set_option(&m, "sprint", serde_json::json!(true)).unwrap();
    assert_eq!(kept(&render(&p, &[])), ["always"]);
    assert_eq!(
        kept(&render(&p, std::slice::from_ref(&istanbul))),
        ["always", "round", "sprint"]
    );
    let on = [
        addon("track.istanbul_park", "2.1.0"),
        addon("track.imola", "1.0.0"),
    ];
    assert_eq!(
        kept(&render(&p, &on)),
        ["always", "round", "sprint", "v2", "both"]
    );
}

#[test]
fn a_whole_op_file_applies_only_while_its_when_holds() {
    let m = rounds();
    let mut p = Profile::new("x");
    let doc = serde_json::json!({"schema_version": 1, "when": {"addon": "track.istanbul_park", "sprint": true},
    "ops": [
        {"op": "set", "select": "t.r", "field": "round", "value": "1"},
        {"op": "set", "select": "t.r", "field": "laps", "value": "1", "when": {"addon": "track.imola"}}
    ]});
    let istanbul = [addon("track.istanbul_park", "1.0.0")];
    let mut off = doc.clone();
    render_ops(&mut off, &m, &p, &OnAddons::new(&istanbul)).unwrap();
    assert!(kept(&off).is_empty());
    assert!(off.get("when").is_none());
    p.set_option(&m, "sprint", serde_json::json!(true)).unwrap();
    let mut on = doc.clone();
    render_ops(&mut on, &m, &p, &OnAddons::new(&istanbul)).unwrap();
    assert_eq!(kept(&on), ["round"]);
    let file = crate::asset::OpFile::from_value(on, crate::asset::FileKind::Database).unwrap();
    assert_eq!(file.ops.len(), 1);
}

#[test]
fn a_bad_when_addon_names_the_addon_and_the_problem() {
    let m = rounds();
    let p = Profile::new("x");
    let err = |when: Value| {
        let mut doc = serde_json::json!({"ops": [{"op": "set", "value": "1", "when": when}]});
        render_ops(&mut doc, &m, &p, &OnAddons::default())
            .unwrap_err()
            .to_string()
    };
    assert!(
        err(serde_json::json!({"addon": "Istanbul Park"}))
            .contains(r#"miguel.f2-revamp: when.addon: "Istanbul Park" is not an addon id"#)
    );
    assert!(
        err(serde_json::json!({"addon": {"id": "track.istanbul_park", "versoin": "2"}}))
            .contains(r#"when.addon: "versoin" is not a key of an addon"#)
    );
    assert!(err(serde_json::json!({"addon": []})).contains("when.addon: lists no addon"));
    assert!(err(serde_json::json!({"adon": "track.istanbul_park"})).contains("unknown option adon"));
    let mut file = serde_json::json!({"when": {"addon": 4}, "ops": []});
    let e = render_ops(&mut file, &m, &p, &OnAddons::default())
        .unwrap_err()
        .to_string();
    assert!(e.contains("when.addon: 4 is not an addon id"), "{e}");
}

#[test]
fn an_option_that_needs_an_addon_is_off_while_it_is_off_and_keeps_its_value() {
    let m = rounds();
    let istanbul = &m.options[1];
    let mut p = Profile::new("x");
    p.set_option(&m, "istanbul_park", serde_json::json!(true))
        .unwrap();
    let none = OnAddons::default();
    assert_eq!(none.missing(istanbul).unwrap().to_string(), "track.istanbul_park");
    assert_eq!(none.value(&p, &m, istanbul), false);
    assert_eq!(p.option(&m, istanbul), true);
    let on = OnAddons::new(&[addon("track.istanbul_park", "1.0.0")]);
    assert!(on.missing(istanbul).is_none());
    assert_eq!(on.value(&p, &m, istanbul), true);
    let doc = serde_json::json!({"ops": [
        {"op": "set", "select": "t.r", "field": "round", "value": "{{istanbul_park}}"},
        {"op": "set", "select": "t.r", "field": "only", "value": "1", "when": {"istanbul_park": true}}
    ]});
    let mut off = doc.clone();
    render_ops(&mut off, &m, &p, &none).unwrap();
    assert_eq!(kept(&off), ["round"]);
    assert_eq!(off["ops"][0]["value"], "false");
    let mut back = doc.clone();
    render_ops(&mut back, &m, &p, &on).unwrap();
    assert_eq!(kept(&back), ["round", "only"]);
    assert_eq!(back["ops"][0]["value"], "true");
    assert_eq!(render_text("{{istanbul_park}}", &m, &p, &none).unwrap(), "false");
}

#[test]
fn a_toggle_on_by_default_that_needs_an_addon_follows_it() {
    let m = rounds();
    let imola = &m.options[2];
    let p = Profile::new("x");
    assert_eq!(OnAddons::default().value(&p, &m, imola), false);
    assert_eq!(
        OnAddons::new(&[addon("track.imola", "1.9.0")]).value(&p, &m, imola),
        false
    );
    assert_eq!(
        OnAddons::new(&[addon("track.imola", "1.9.0")])
            .missing(imola)
            .unwrap()
            .to_string(),
        "track.imola >=2.0.0"
    );
    assert_eq!(
        OnAddons::new(&[addon("track.imola", "2.0.0")]).value(&p, &m, imola),
        true
    );
}

#[test]
fn the_session_file_shows_an_option_off_and_hidden_while_an_addon_it_needs_is_off() {
    let mut installed = installed();
    installed.insert("miguel.f2-revamp".into(), rounds());
    installed.insert(
        "track.istanbul_park".into(),
        addon("track.istanbul_park", "1.0.0"),
    );
    let m = &installed["miguel.f2-revamp"];
    let mut p = Profile::new("x");
    p.set_enabled("miguel.f2-revamp", true).unwrap();
    p.set_option(m, "istanbul_park", serde_json::json!(true)).unwrap();
    let option = |s: &SessionSettings| {
        let a = s.addons.iter().find(|a| a.id == "miguel.f2-revamp").unwrap();
        a.options
            .iter()
            .find(|o| o.id == "istanbul_park")
            .unwrap()
            .clone()
    };
    let off = option(&SessionSettings::build(&p, &installed, None).unwrap());
    assert_eq!((off.current, off.hidden), (0, true));
    p.set_enabled("track.istanbul_park", true).unwrap();
    let on = option(&SessionSettings::build(&p, &installed, None).unwrap());
    assert_eq!((on.current, on.hidden), (1, false));
}

#[test]
fn the_session_file_copies_each_addons_mfd_rows_and_page_enabled_or_not() {
    let pit = AddonManifest::parse(
        r#"{
          "schema_version": 1, "id": "a.pit", "name": "Pit", "version": "1.0.0", "author": "a",
          "compat": { "game": "f1_25" },
          "hud": {
            "mfd_rows": [
              { "id": "front", "page": "pit_settings", "label": "FRONT", "values": ["-1", "0", "+1"], "default": 1 },
              { "id": "gaps", "page": "addon", "label": "GAPS", "values": ["ASK"] }
            ],
            "mfd_page": { "title": "RADIO" }
          }
        }"#,
    )
    .unwrap();
    let mut installed = installed();
    installed.insert("a.pit".into(), pit);
    let s = SessionSettings::build(&Profile::new("x"), &installed, None).unwrap();
    let a = s.addons.iter().find(|a| a.id == "a.pit").unwrap();
    assert!(!a.enabled);
    assert_eq!(
        a.mfd_rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["front", "gaps"]
    );
    assert_eq!(a.mfd_page.as_ref().unwrap().title, "RADIO");
    let json = serde_json::to_value(&s).unwrap();
    let addons = json["addons"].as_array().unwrap();
    let ours = addons.iter().find(|a| a["id"] == "a.pit").unwrap();
    assert_eq!(
        ours["mfd_rows"][0],
        serde_json::json!({
            "id": "front", "page": "pit_settings", "label": "FRONT", "values": ["-1", "0", "+1"],
            "default": 1, "read_only": false
        })
    );
    assert_eq!(ours["mfd_page"], serde_json::json!({ "title": "RADIO" }));
    let grid = addons.iter().find(|a| a["id"] == "a.grid").unwrap();
    assert!(grid.get("mfd_rows").is_none() && grid.get("mfd_page").is_none());
    assert_eq!(serde_json::from_value::<SessionSettings>(json).unwrap(), s);
}
