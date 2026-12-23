use super::super::profile::PlanListing;
use super::*;

#[test]
fn a_build_holds_a_set_only_with_its_addons_and_no_other_track() {
    let plan: PlanListing = serde_json::from_value(serde_json::json!({
        "addons": {"mod.okayama": "1.2.0", "swofty.look": "1.0.0"},
        "tracks": [{"code": "okayama", "addon": "mod.okayama"}],
    }))
    .unwrap();
    let set = |addons: &[(&str, &str)]| {
        addons
            .iter()
            .map(|(id, v)| (id.to_string(), v.to_string()))
            .collect::<BTreeMap<_, _>>()
    };
    assert!(plan.holds(&set(&[("mod.okayama", "1.2.0")])));
    assert!(!plan.holds(&set(&[("mod.okayama", "1.1.0")])), "another version");
    assert!(
        !plan.holds(&set(&[("mod.okayama", "1.2.0"), ("mod.sepang", "1.0.0")])),
        "an addon the build lacks"
    );
    assert!(
        !plan.holds(&set(&[("swofty.look", "1.0.0")])),
        "a track of an addon outside the set"
    );
    let old: PlanListing = serde_json::from_value(serde_json::json!({"tracks": []})).unwrap();
    assert!(
        !old.holds(&set(&[("mod.okayama", "1.2.0")])),
        "a plan from before"
    );
}

#[test]
fn a_track_without_a_row_in_the_build_is_the_games_to_add() {
    let plan: PlanListing = serde_json::from_value(serde_json::json!({
        "tracks": [
            {"code": "okayama", "name": "Okayama", "addon": "mod.okayama"},
            {"code": "sepang", "name": "Sepang", "addon": "mod.sepang"},
        ],
        "recorded": ["mod.other", "mod.sepang"],
    }))
    .unwrap();
    let listed = [crate::launcher::ProfileTrack {
        code: "okayama".into(),
        stat_id: 43,
        events: Vec::new(),
        playable: true,
        modded: true,
        name: None,
        addon: None,
    }];
    assert_eq!(plan.in_game(&listed), ["Sepang", "mod.other"]);
}

#[test]
fn events_resolve_through_activities_and_packages_name_modded_tracks() {
    let added = [PlanTrack {
        code: "okayama".into(),
        name: Some("Okayama".into()),
        addon: Some("teamsimplified.mods".into()),
    }];
    let tracks = list(&db(), &added);
    let by = |c: &str| tracks.iter().find(|t| t.code == c).unwrap();
    assert_eq!(tracks.len(), 3);
    assert_eq!(by("suzuka").stat_id, 13);
    assert_eq!(by("suzuka").events, ["rw_suzuka", "rw_suzuka_26"]);
    assert!(!by("suzuka").modded);
    assert!(by("suzuka").playable && by("okayama").playable && !by("bahrain24").playable);
    assert!(by("bahrain24").modded && by("bahrain24").name.is_none() && by("bahrain24").events.is_empty());
    let o = by("okayama");
    assert_eq!(
        (o.stat_id, o.modded, o.name.as_deref()),
        (43, true, Some("Okayama"))
    );
    assert_eq!(o.addon.as_deref(), Some("teamsimplified.mods"));
}
