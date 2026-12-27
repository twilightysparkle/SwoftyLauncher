use super::*;

#[test]
fn the_track_lists_hold_the_stock_tracks_with_track_data_but_madrid() {
    let listed = ListedTracks::of(&stock_lists());
    assert_eq!(listed.stock(), 35);
    assert!(!listed.lists("madrid"));
    assert!(!listed.lists("bahrain24"));
    assert!(listed.lists("texas_nat"));
    assert_eq!(ListedTracks::of(&Gvdb::default()).stock(), 0);
}

#[test]
fn only_enough_added_tracks_to_fill_the_lists_read_the_database() {
    assert!(!may_fill_track_lists(21));
    assert!(may_fill_track_lists(22));
}

#[test]
fn the_tracks_past_the_track_lists_room_are_left_out_in_load_order() {
    let listed = ListedTracks::of(&stock_lists());
    let mut tracks = Vec::new();
    for slot in ["bahrain24", "miami24", "suzuka24", "paul_ricard"] {
        tracks.push(build_track(&format!("mod.{slot}"), slot, slot));
    }
    tracks.push(build_track("mod.hanoi", "hanoi", "hanoi"));
    tracks.push(build_track("mod.sochi", "sochi", "melbourne"));
    let added: Vec<String> = (0..36).map(|i| format!("added_{i:02}")).collect();
    for code in &added {
        tracks.push(build_track(&format!("mod.{code}"), code, "melbourne"));
    }
    assert_eq!(tracks.len(), 42);
    let (kept, left_out) = fit_track_lists(&listed, tracks.clone(), &BTreeSet::new(), &[], &BTreeSet::new());
    let mut want: Vec<&str> = vec![
        "bahrain24",
        "miami24",
        "suzuka24",
        "paul_ricard",
        "hanoi",
        "sochi",
    ];
    want.extend(added[..29].iter().map(String::as_str));
    assert_eq!(codes(&kept), want);
    let gone: Vec<&str> = left_out
        .iter()
        .map(|((_, p, _), _)| p.track_code.as_str())
        .collect();
    assert_eq!(gone, added[29..].iter().map(String::as_str).collect::<Vec<_>>());
    for ((_, pkg, origin), why) in &left_out {
        assert_eq!(why.code.as_deref(), Some(pkg.track_code.as_str()));
        assert_eq!(origin.addon, format!("mod.{}", pkg.track_code));
    }
    assert_eq!(
        left_out[0].1.text(),
        "track added_29 circuit is left out; the game has room for 64 tracks, 35 of its own and 29 added ones, \
         and the track addons before it in the load order fill them. Turn some track addons off to make room \
         for it"
    );
    assert_eq!(
        fit_track_lists(&listed, tracks, &BTreeSet::new(), &[], &BTreeSet::new()),
        (kept, left_out)
    );
}

#[test]
fn a_track_with_a_base_that_has_no_track_data_takes_no_room() {
    let listed = ListedTracks::of(&stock_lists());
    let mut tracks: Vec<BuildTrack> = (0..29)
        .map(|i| build_track(&format!("mod.r{i}"), &format!("r{i}"), "melbourne"))
        .collect();
    tracks.push(build_track("mod.ricard", "magny_cours", "paul_ricard"));
    tracks.push(build_track("mod.sepang", "bahrain24", "bahrain"));
    tracks.push(build_track("mod.late", "late", "suzuka"));
    let (kept, left_out) = fit_track_lists(&listed, tracks, &BTreeSet::new(), &[], &BTreeSet::new());
    assert_eq!(kept.len(), 30);
    assert!(codes(&kept).contains(&"magny_cours"));
    let gone: Vec<&str> = left_out
        .iter()
        .map(|((_, p, _), _)| p.track_code.as_str())
        .collect();
    assert_eq!(gone, ["bahrain24", "late"]);
}

#[test]
fn the_tracks_the_core_adds_take_their_room_first() {
    let listed = ListedTracks::of(&stock_lists());
    let mut tracks: Vec<BuildTrack> = (0..29)
        .map(|i| build_track(&format!("mod.r{i}"), &format!("r{i}"), "melbourne"))
        .collect();
    tracks.push(build_track("std.recorded", "recorded_a", "suzuka"));
    tracks.push(build_track("std.recorded", "recorded_b", "suzuka"));
    let recorded: BTreeSet<String> = ["std.recorded".to_owned()].into();
    let (kept, left_out) = fit_track_lists(&listed, tracks, &recorded, &[], &BTreeSet::new());
    let gone: Vec<&str> = left_out
        .iter()
        .map(|((_, p, _), _)| p.track_code.as_str())
        .collect();
    assert_eq!(gone, ["r27", "r28"]);
    assert_eq!(&codes(&kept)[27..], ["recorded_a", "recorded_b"]);
}

#[test]
fn the_track_limit_lists_each_addon_once_and_is_remembered_per_profile() {
    let listed = ListedTracks::of(&stock_lists());
    assert_eq!(TrackLimit::new(&listed, Vec::new(), Vec::new()), None);
    let limit = TrackLimit::new(
        &listed,
        vec!["A".into(), "B".into(), "C".into()],
        vec!["x.two".into(), "x.one".into(), "x.two".into()],
    )
    .unwrap();
    assert_eq!((limit.room, limit.stock), (64, 35));
    assert_eq!(limit.addons, ["x.one", "x.two"]);
    let root = std::env::temp_dir().join(format!("swofty-track-limit-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    assert!(recorded_track_limit(&root, "p").0.is_empty());
    record_track_limit(&root, "p", Some(&limit)).unwrap();
    let (addons, room) = recorded_track_limit(&root, "p");
    assert_eq!((addons.len(), room), (2, 64));
    assert!(recorded_track_limit(&root, "other").0.is_empty());
    record_track_limit(&root, "p", None).unwrap();
    assert!(recorded_track_limit(&root, "p").0.is_empty());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_full_lists_notice_names_the_tracks_left_out() {
    let listed = ListedTracks::of(&stock_lists());
    assert_eq!(track_lists_full_warning(&listed, &[]), None);
    assert_eq!(
        track_lists_full_warning(&listed, &["Mugello".into(), "Kymi Ring (Kymiring)".into()]).unwrap(),
        "Too many tracks: 2 track(s) are left out of this build because the game has room for 64 tracks, 35 \
         of its own and 29 added ones, and more stop it at a black screen after the EA logo: Mugello, Kymi \
         Ring (Kymiring). Turn some track addons off to play them"
    );
    let many: Vec<String> = (0..10).map(|i| format!("T{i}")).collect();
    assert!(
        track_lists_full_warning(&listed, &many)
            .unwrap()
            .contains(": T0, T1, T2, T3, T4, T5, T6, T7 and 2 more. Turn")
    );
}

#[test]
fn a_track_row_label_held_twice_is_read_from_its_first_record() {
    let db = Gvdb::new(vec![
        Record::new("tracks._Track_instancecount_", 0, "1"),
        rec("tracks.Track_0._metadata_", "first"),
        rec("tracks.Track_0._metadata_", "later"),
        Record::new("track_data.game_setup._TrackDataSet_instancecount_", 0, "1"),
        Record::new(&format!("{TRACK_DATA}_0._TrackData_instancecount_"), 0, "1"),
        rec(&format!("{TRACK_DATA}_0.TrackData_0.track"), "first"),
    ]);
    let listed = ListedTracks::of(&db);
    assert!(listed.lists("first"));
    assert!(!listed.lists("later"));
}

#[test]
fn the_tracks_of_season_calendars_take_their_room_before_the_load_order() {
    let listed = ListedTracks::of(&stock_lists());
    let tracks: Vec<BuildTrack> = (0..31)
        .map(|i| build_track(&format!("mod.r{i}"), &format!("r{i}"), "melbourne"))
        .collect();
    // Two of the last tracks race in a season; the lists have room for 29 added ones.
    let season: BTreeSet<String> = ["r29".to_owned(), "r30".to_owned()].into();
    let (kept, left_out) = fit_track_lists(&listed, tracks.clone(), &BTreeSet::new(), &[], &season);
    let gone: Vec<&str> = left_out
        .iter()
        .map(|((_, p, _), _)| p.track_code.as_str())
        .collect();
    assert_eq!(gone, ["r27", "r28"]);
    let kept = codes(&kept);
    assert_eq!(kept.len(), 29);
    // The kept tracks stay in load order.
    assert_eq!(&kept[..3], ["r0", "r1", "r2"]);
    assert_eq!(&kept[27..], ["r29", "r30"]);
    assert_eq!(
        left_out[0].1.why,
        "the game has room for 64 tracks, 35 of its own and 29 added ones, and the track addons before it in \
         the load order fill them"
    );
    // Without a season the load order decides, as before.
    let (_, none) = fit_track_lists(&listed, tracks, &BTreeSet::new(), &[], &BTreeSet::new());
    let gone: Vec<&str> = none.iter().map(|((_, p, _), _)| p.track_code.as_str()).collect();
    assert_eq!(gone, ["r29", "r30"]);
}

#[test]
fn a_season_track_the_lists_cannot_hold_is_left_out_and_says_so() {
    let listed = ListedTracks::of(&stock_lists());
    let tracks: Vec<BuildTrack> = (0..31)
        .map(|i| build_track(&format!("mod.r{i}"), &format!("r{i}"), "melbourne"))
        .collect();
    let season: BTreeSet<String> = (0..31).map(|i| format!("r{i}")).collect();
    let (kept, left_out) = fit_track_lists(&listed, tracks, &BTreeSet::new(), &[], &season);
    assert_eq!(kept.len(), 29);
    assert_eq!(left_out.len(), 2);
    assert_eq!(
        left_out[0].1.why,
        "the game has room for 64 tracks, 35 of its own and 29 added ones, and the tracks other season \
         calendars race at fill them first"
    );
}

#[test]
fn the_tracks_of_the_careers_calendar_take_their_room_first_in_its_order() {
    let listed = ListedTracks::of(&stock_lists());
    let tracks: Vec<BuildTrack> = (0..32)
        .map(|i| build_track(&format!("mod.r{i}"), &format!("r{i}"), "melbourne"))
        .collect();
    let season: BTreeSet<String> = ["r28".to_owned(), "r29".to_owned()].into();
    let career = [
        "rw_r31_26".to_owned(),
        "rw_monza_26".to_owned(),
        "rw_r30".to_owned(),
    ];
    let gone = |career: &[String], season: &BTreeSet<String>| -> Vec<String> {
        fit_track_lists(&listed, tracks.clone(), &BTreeSet::new(), career, season)
            .1
            .iter()
            .map(|((_, p, _), _)| p.track_code.clone())
            .collect()
    };
    assert_eq!(gone(&career, &season), ["r25", "r26", "r27"]);
    // More tracks on the calendar than the lists hold: the ones at the back of its order go, and say why.
    let full: Vec<String> = (0..32).rev().map(|i| format!("rw_r{i}_26")).collect();
    assert_eq!(gone(&full, &season), ["r0", "r1", "r2"]);
    let (_, left_out) = fit_track_lists(&listed, tracks.clone(), &BTreeSet::new(), &full, &season);
    assert_eq!(
        left_out[0].1.why,
        "the game has room for 64 tracks, 35 of its own and 29 added ones, and other tracks of the career's \
         calendar fill them first"
    );
}

/// A 2-player career with 45 track addons whose saved calendar races six of them. The game lists Sochi itself, so its
/// addon takes no place.
#[test]
fn a_career_with_45_tracks_keeps_the_six_its_calendar_races_in_any_load_order() {
    let listed = ListedTracks::of(&stock_lists());
    let raced = [
        "silveac",
        "triohon",
        "mugello",
        "anderst",
        "hockenheim_2001",
        "sochi",
    ];
    let mut tracks: Vec<BuildTrack> = (0..39)
        .map(|i| build_track(&format!("mod.r{i}"), &format!("r{i}"), "melbourne"))
        .collect();
    for code in raced {
        tracks.push(build_track(&format!("mod.{code}"), code, "melbourne"));
    }
    assert_eq!(tracks.len(), 45);
    let gone = |tracks: &[BuildTrack], career: &[String]| -> Vec<String> {
        fit_track_lists(
            &listed,
            tracks.to_vec(),
            &BTreeSet::new(),
            career,
            &BTreeSet::new(),
        )
        .1
        .iter()
        .map(|((_, p, _), _)| p.track_code.clone())
        .collect()
    };
    let before = gone(&tracks, &[]);
    assert_eq!(before.len(), 15);
    assert_eq!(before[10..], raced[..5]);
    let career: Vec<String> = ["rw_bahrain", "rw_montreal"]
        .into_iter()
        .map(str::to_owned)
        .chain(raced.iter().map(|r| format!("rw_{r}")))
        .collect();
    let now = gone(&tracks, &career);
    assert_eq!(now, (24..39).map(|i| format!("r{i}")).collect::<Vec<_>>());
    assert_eq!(
        gone(&tracks, &career),
        now,
        "the partner's PC leaves out the same"
    );
    tracks.reverse();
    let now = gone(&tracks, &career);
    assert_eq!(now.len(), 15);
    assert!(raced.iter().all(|r| !now.contains(&(*r).to_owned())));
}

#[test]
fn a_weekend_names_its_track_in_either_season_style() {
    let at = crate::tracks::weekend_is_at;
    assert!(at("rw_mugello", "mugello"));
    assert!(at("rw_mugello_26", "mugello"));
    assert!(at("rw_paul_ricard_26", "Paul-Ricard"));
    assert!(at("rw_spa_26", "spa_26"));
    assert!(!at("rw_mugello_26", "mugell"));
    assert!(!at("rw_mugello_2", "mugello"));
}

#[test]
fn past_the_lists_every_new_track_row_takes_a_stat_id() {
    let listed = ListedTracks::of(&stock_lists());
    let rows = listed.clone().with_room((TrackRoom::StatIds, None));
    let stock = rows.stock();
    assert!(
        stock > listed.stock(),
        "madrid and the rows without track data hold an id too"
    );
    let mut tracks: Vec<BuildTrack> = (0..254 - stock + 2)
        .map(|i| build_track(&format!("mod.r{i}"), &format!("r{i}"), "melbourne"))
        .collect();
    // A row the game has takes no new id; one copied from a base without track data does.
    tracks.push(build_track("mod.bahrain24", "bahrain24", "bahrain"));
    tracks.insert(0, build_track("mod.ricard", "magny_cours", "paul_ricard"));
    let (kept, left_out) = fit_track_lists(&rows, tracks, &BTreeSet::new(), &[], &BTreeSet::new());
    assert_eq!(kept.len(), 254 - stock + 1);
    let kept = codes(&kept);
    assert!(kept.contains(&"magny_cours") && kept.contains(&"bahrain24"));
    assert_eq!(left_out.len(), 3);
    assert!(
        left_out[0].1.why.starts_with(&format!(
            "the game has room for 254 tracks, {stock} of its own and {} added",
            254 - stock
        )),
        "{}",
        left_out[0].1.why
    );
    let warning = track_lists_full_warning(&rows, &["Mugello".into()]).unwrap();
    assert!(
        warning.contains("254 tracks") && !warning.contains("black screen"),
        "{warning}"
    );
    let limit = TrackLimit::new(&rows, vec!["Mugello".into()], vec!["mod.mugello".into()]).unwrap();
    assert_eq!((limit.room, limit.stock), (254, stock));
}

#[test]
fn an_exe_the_core_guard_is_not_proven_on_keeps_the_games_64_tracks() {
    use crate::build_support::{BUILD_1_0_145, BUILD_1_0_145_EA};
    assert_eq!(TrackRoom::at(None), TrackRoom::Listed);
    for (size, stamp) in [BUILD_1_0_145, BUILD_1_0_145_EA] {
        assert_eq!(TrackRoom::at(Some((size, stamp))), TrackRoom::StatIds);
        assert_eq!(TrackRoom::at(Some((size + 1, stamp))), TrackRoom::Listed);
    }
    assert_eq!(
        (TrackRoom::Listed.places(), TrackRoom::StatIds.places()),
        (64, 254)
    );
}

#[test]
fn rooms_and_a_guard_that_failed_keep_the_games_64_tracks() {
    use crate::tracks::room::{guard_on, lifts_limit};
    let raised = TrackRoom::StatIds;
    assert_eq!(raised.kept(false, || false), (TrackRoom::StatIds, None));
    assert_eq!(
        raised.kept(true, || panic!("a room holds 64 whatever the guard does")),
        (TrackRoom::Listed, Some(KeptTo64::Room))
    );
    assert_eq!(
        raised.kept(false, || true),
        (TrackRoom::Listed, Some(KeptTo64::Failed))
    );
    // After a failure the build holds 64 and still asks for the guard; a room never does.
    assert!(lifts_limit((raised, None)) && lifts_limit((TrackRoom::Listed, Some(KeptTo64::Failed))));
    assert!(!lifts_limit((TrackRoom::Listed, None)));
    assert!(!lifts_limit((TrackRoom::Listed, Some(KeptTo64::Room))));
    // Where the exe has no more room there is nothing to explain.
    assert_eq!(
        TrackRoom::Listed.kept(true, || panic!("not asked")),
        (TrackRoom::Listed, None)
    );

    let env = |v: &str| [("Swofty_Track_Limit_Guard".to_owned(), v.to_owned())].into();
    assert!(!guard_on(&Default::default(), None), "off unless it is turned on");
    assert!(!guard_on(&env("0"), None) && !guard_on(&env("off"), None) && !guard_on(&env(""), None));
    assert!(guard_on(&env("1"), None) && guard_on(&env("on"), None));
    assert!(guard_on(&Default::default(), Some("1".into())));
    // config.json's launch.env wins over the launcher's own environment.
    assert!(!guard_on(&env("0"), Some("1".into())));

    let listed = ListedTracks::of(&stock_lists()).with_room((TrackRoom::Listed, Some(KeptTo64::Failed)));
    let text = track_lists_full_warning(&listed, &["Mugello".into()]).unwrap();
    assert!(
        text.contains("room for 64 tracks") && text.ends_with(KeptTo64::Failed.text()),
        "{text}"
    );
    let limit = TrackLimit::new(&listed, vec!["Mugello".into()], vec!["mod.mugello".into()]).unwrap();
    assert_eq!(limit.kept_to_64, Some(KeptTo64::Failed));
}

#[test]
fn the_newest_session_that_names_the_guard_says_whether_it_works() {
    use crate::tracks::room::failed_last;
    let root = std::env::temp_dir().join(format!("swofty-track-guard-log-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let store = Store::new(root.clone());
    assert!(!failed_last(&store));
    let log = |session: &str, rel: &str, said: &str| {
        let path = store.sessions_dir().join(session).join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let resolved = "2026-12-27 03:57:25.045 [24416] [tracks] track limit guard: Game_Option_ListValues resolved to base+0x2ab8060";
        std::fs::write(
            path,
            format!("{resolved}\n2026-12-27 03:57:25.051 [24416] {said}\n"),
        )
        .unwrap();
    };
    log(
        "20261227-010000",
        "loader.log",
        "[tracks] track limit guard armed: the game starts with more than 64 tracks",
    );
    assert!(!failed_last(&store));
    log(
        "20261227-020000",
        "loader.log",
        "[tracks] track limit guard: the hook failed: no room for a trampoline",
    );
    assert!(failed_last(&store));
    // The session Play just made, and one whose log names no outcome, leave the last answer standing.
    std::fs::create_dir_all(store.sessions_dir().join("20261227-030000")).unwrap();
    log("20261227-030100", "loader.log", "[core] version 1.13.55");
    assert!(failed_last(&store));
    // The guard tries again at the start with 64 tracks: working there gives the room back.
    log(
        "20261227-040000",
        "game-logs/loader.log",
        "[tracks] track limit guard armed: the game starts with more than 64 tracks",
    );
    assert!(!failed_last(&store));
    log(
        "20261227-050000",
        "loader.log",
        "[tracks] track limit guard off (SWOFTY_TRACK_LIMIT_GUARD=0)",
    );
    assert!(failed_last(&store));
    std::fs::remove_dir_all(&root).ok();
}
