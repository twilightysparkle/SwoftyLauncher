use super::*;

#[test]
fn hud_mfd_rows_name_toggle_or_choice_options() {
    let with = |hud: &str| GRID24.replace(r#""operations":"#, &format!(r#""hud": {hud}, "operations":"#));
    let m = AddonManifest::parse(&with(
        r#"{ "mfd": { "title": "LIVERY", "rows": ["team_livery"] } }"#,
    ))
    .unwrap();
    let mfd = m.hud.unwrap().mfd.unwrap();
    assert_eq!(mfd.title.as_deref(), Some("LIVERY"));
    assert_eq!(mfd.rows, ["team_livery"]);
    for (bad, why) in [
        (r#"{ "mfd": { "rows": [] } }"#, "rows must list"),
        (r#"{ "mfd": { "rows": ["missing"] } }"#, "names no option"),
        (
            r#"{ "mfd": { "rows": ["team_livery", "team_livery"] } }"#,
            "listed twice",
        ),
        (
            r#"{ "mfd": { "title": "", "rows": ["team_livery"] } }"#,
            "title must be",
        ),
        (
            r#"{ "mfd": { "rows": ["team_livery"], "page": 2 } }"#,
            "unknown field",
        ),
    ] {
        let e = AddonManifest::parse(&with(bad)).unwrap_err().to_string();
        assert!(e.contains(why), "{bad}: {e}");
    }
    let slider = GRID24
        .replace(
            r#""type": "choice", "default": "titlesponsor","#,
            r#""type": "slider", "default": 1, "min": 0, "max": 2, "step": 1,"#,
        )
        .replace(
            r#""values": ["titlesponsor", { "value": "tier01", "label": "Tier 1" }, "replica"], "#,
            "",
        );
    let e = AddonManifest::parse(&slider.replace(
        r#""operations":"#,
        r#""hud": { "mfd": { "rows": ["team_livery"] } }, "operations":"#,
    ))
    .unwrap_err()
    .to_string();
    assert!(e.contains("only toggle and choice"), "{e}");
}

#[test]
fn hud_mfd_rows_take_values_a_default_and_a_page() {
    let with = |hud: &str| GRID24.replace(r#""operations":"#, &format!(r#""hud": {hud}, "operations":"#));
    let m = AddonManifest::parse(&with(
        r#"{ "mfd_rows": [
            { "id": "front", "page": "pit_settings", "label": "FRONT PRESSURE", "values": ["-1", "0", "+1"], "default": 1, "icon": "tyres" },
            { "id": "traffic", "page": "pit_settings", "label": "PITTING INTO TRAFFIC", "values": ["LOW", "MEDIUM", "HIGH"], "read_only": true },
            { "id": "map", "page": "car_settings", "label": "ENGINE MAP", "values": ["1", "2"] },
            { "id": "gaps", "page": "addon", "label": "GAPS", "values": ["ASK"] }
        ], "mfd_page": { "title": "RADIO" } }"#,
    ))
    .unwrap();
    let hud = m.hud.unwrap();
    let rows = hud.mfd_rows.unwrap();
    assert_eq!(
        rows[0],
        HudMfdRow {
            id: "front".into(),
            page: MfdRowPage::PitSettings,
            label: "FRONT PRESSURE".into(),
            values: vec!["-1".into(), "0".into(), "+1".into()],
            default: 1,
            read_only: false,
            icon: Some(MfdRowIcon::Tyres),
        }
    );
    assert_eq!(MfdRowIcon::Tyres.texture(), "tyre_select");
    assert!(rows[1].read_only && rows[1].default == 0 && rows[1].icon.is_none());
    assert_eq!(rows[2].page, MfdRowPage::CarSettings);
    assert_eq!(rows[3].values, ["ASK"]);
    assert_eq!(hud.mfd_page.unwrap().title, "RADIO");
    assert!(!hud.pit_info);
}

#[test]
fn hud_pit_info_is_a_flag_of_its_own() {
    let with = |hud: &str| GRID24.replace(r#""operations":"#, &format!(r#""hud": {hud}, "operations":"#));
    let m = AddonManifest::parse(&with(r#"{ "pit_info": true }"#)).unwrap();
    let hud = m.hud.unwrap();
    assert!(hud.pit_info && hud.mfd_rows.is_none());
    let back = serde_json::to_value(&hud).unwrap();
    assert_eq!(back, serde_json::json!({ "pit_info": true }));
    let off = serde_json::to_value(crate::manifest::Hud::default()).unwrap();
    assert_eq!(off, serde_json::json!({}));
    assert!(AddonManifest::parse(&with(r#"{ "pit_info": "yes" }"#)).is_err());
}

#[test]
fn hud_mfd_rows_reject_bad_ids_texts_defaults_and_full_pages() {
    let with = |hud: &str| GRID24.replace(r#""operations":"#, &format!(r#""hud": {hud}, "operations":"#));
    let row = |id: &str, page: &str, label: &str, values: &str| {
        format!(r#"{{ "id": "{id}", "page": "{page}", "label": "{label}", "values": {values} }}"#)
    };
    let rows = |list: Vec<String>| format!(r#"{{ "mfd_rows": [{}] }}"#, list.join(", "));
    let pit = |id: &str| row(id, "pit_settings", "A", r#"["NO", "YES"]"#);
    let long_id = "a".repeat(MFD_ROW_ID_MAX + 1);
    let long_label = "A".repeat(MFD_ROW_LABEL_MAX + 1);
    let long_value = "V".repeat(MFD_ROW_VALUE_MAX + 1);
    let thirteen = format!("[{}]", vec![r#""x""#; MFD_ROW_VALUES_MAX + 1].join(", "));
    for (bad, why) in [
        (r#"{ "mfd_rows": [] }"#.to_owned(), "hud.mfd_rows: list at least one row"),
        (rows(vec![pit("Serve")]), "hud.mfd_rows: [0].id \"Serve\" must be"),
        (rows(vec![pit(&long_id)]), "must be 1 to 32"),
        (rows(vec![pit("a"), pit("a")]), "hud.mfd_rows: [1].id a is listed twice"),
        (rows(vec![row("a", "pit_settings", " ", r#"["x"]"#)]), "[0].label must be 1 to 24"),
        (rows(vec![row("a", "pit_settings", &long_label, r#"["x"]"#)]), "[0].label must be 1 to 24"),
        (rows(vec![row("a", "pit_settings", "A", "[]")]), "[0].values must list 1 to 12"),
        (rows(vec![row("a", "pit_settings", "A", &thirteen)]), "[0].values must list 1 to 12"),
        (
            rows(vec![row("a", "pit_settings", "A", &format!(r#"["{long_value}"]"#))]),
            "[0].values[0] must be 1 to 16",
        ),
        (
            r#"{ "mfd_rows": [{ "id": "a", "page": "pit_settings", "label": "A", "values": ["x"], "default": 1 }] }"#
                .to_owned(),
            "[0].default 1 is past the last value",
        ),
        (rows(vec![row("a", "garage", "A", r#"["x"]"#)]), "unknown variant"),
        (
            r#"{ "mfd_rows": [{ "id": "a", "page": "pit_settings", "label": "A", "values": ["x"], "icon": "ers" }] }"#
                .to_owned(),
            "unknown variant `ers`",
        ),
        (
            rows(vec![pit("a"), pit("b"), pit("c"), pit("d"), pit("e")]),
            "the pit_settings page holds 4 rows, 5 listed",
        ),
        (
            rows(vec![row("a", "addon", "A", r#"["ASK"]"#)]),
            "give it a hud.mfd_page title",
        ),
        (
            format!(r#"{{ "mfd_rows": [{}], "mfd_page": {{ "title": "RADIO" }} }}"#, pit("a")),
            "hud.mfd_page names a page no row",
        ),
        (
            format!(
                r#"{{ "mfd_rows": [{}], "mfd_page": {{ "title": " " }} }}"#,
                row("a", "addon", "A", r#"["ASK"]"#)
            ),
            "hud.mfd_page.title must be 1 to 24",
        ),
        (
            r#"{ "mfd_rows": [{ "id": "a", "page": "pit_settings", "label": "A", "values": ["x"], "colour": 1 }] }"#
                .to_owned(),
            "unknown field",
        ),
    ] {
        let e = AddonManifest::parse(&with(&bad)).unwrap_err().to_string();
        assert!(e.contains(why), "{bad}: {e}");
    }
    let label = "Ä".repeat(MFD_ROW_LABEL_MAX);
    assert!(AddonManifest::parse(&with(&rows(vec![row("a", "car_settings", &label, r#"["x"]"#)]))).is_ok());
}
