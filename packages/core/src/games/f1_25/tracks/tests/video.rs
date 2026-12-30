use super::*;
use crate::stdlib::deps::Std;

fn addon_with(root: &std::path::Path, track: &str, video: Option<(&str, &[u8])>) -> BTreeMap<String, Std> {
    std::fs::create_dir_all(root.join("mod.v/registry")).unwrap();
    let field = match video {
        Some((rel, bytes)) => {
            let at = root.join("mod.v").join(rel);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, bytes).unwrap();
            format!(r#", "video": "{rel}""#)
        }
        None => String::new(),
    };
    std::fs::write(
        root.join("mod.v/registry/track.json"),
        format!(r#"{{ "track": {{ "{track}": {{ "code": "{track}", "base": "game/melbourne", "files": "t/"{field} }} }} }}"#),
    )
    .unwrap();
    let s = Std {
        id: "mod.v".into(),
        name: "mod.v".into(),
        version: semver::Version::new(1, 0, 0),
        registry: None,
        lock: None,
        data_files: vec!["registry/track.json".into()],
        records: Vec::new(),
        files: Default::default(),
        unreadable: Vec::new(),
        older_tracks: Vec::new(),
    };
    BTreeMap::from([("mod.v".to_owned(), s)])
}

fn bink() -> Vec<u8> {
    let mut b = vec![0; 36];
    b[..4].copy_from_slice(b"KB2j");
    b[8..12].copy_from_slice(&477u32.to_le_bytes());
    b[28] = 30;
    b[32] = 1;
    b
}

#[test]
fn the_race_clock_uses_the_frame_count_and_rational_rate() {
    use super::super::video::duration;
    for (frames, fps, den, expected) in [
        (477u32, 30u32, 1u32, Some(16)),
        (794, 50, 1, Some(16)),
        (600, 30000, 1001, Some(21)),
        (0, 30, 1, None),
        (477, 0, 1, None),
        (1, 30, 0, None),
        (u32::MAX, 1, 1, None),
        (u32::MAX, 1, u32::MAX, None),
    ] {
        let mut bytes = [0; 36];
        for (off, value) in [(8, frames), (28, fps), (32, den)] {
            bytes[off..off + 4].copy_from_slice(&value.to_le_bytes());
        }
        assert_eq!(duration(&bytes), expected);
    }
}

fn addon_with_fields(root: &std::path::Path, fields: &str, files: &[&str]) -> BTreeMap<String, Std> {
    let std16 = addon_with(root, "ring", None);
    for rel in files {
        let at = root.join("mod.v").join(rel);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, bink()).unwrap();
    }
    let f = root.join("mod.v/registry/track.json");
    let text = std::fs::read_to_string(&f).unwrap();
    std::fs::write(
        &f,
        text.replace(r#""files": "t/""#, &format!(r#""files": "t/", {fields}"#)),
    )
    .unwrap();
    std16
}

fn run(
    root: &std::path::Path,
    std16: &BTreeMap<String, Std>,
    kept: &[&str],
) -> (Vec<TrackVideo>, Vec<String>) {
    let kept = kept.iter().map(|c| ("mod.v".into(), c.to_string())).collect();
    track_videos(root, &["mod.v".to_owned()], std16, &kept)
}

fn scratch(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("swofty-track-video-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    root
}

#[test]
fn a_track_manifest_and_a_record_share_video_validation_and_fallbacks() {
    let root = scratch("manifest");
    for fields in [
        r#""video": "all.bk2""#,
        r#""video": {"f1_2026": "all.bk2", "f2": "f2.bk2"}, "time_trial_video": "all.bk2""#,
        r#""video": {"f1": "all.bk2", "f2": "absent.bk2"}"#,
        r#""video": {"f2": "f2.bk2"}, "time_trial_video": {"f2": "f2.bk2"}"#,
        r#""time_trial_video": {"f1_2026": "all.bk2"}"#,
        r#""broadcast_intro": true"#,
        r#""broadcast_intro": "true", "video": "../outside.bk2""#,
    ] {
        let standard = addon_with_fields(&root, fields, &["all.bk2", "f2.bk2"]);
        let (expected, notes) = run(&root, &standard, &["ring"]);
        let pkg: TrackPackage =
            serde_json::from_str(&format!(r#"{{"track_code":"ring", "erp":"ring.erp", {fields}}}"#)).unwrap();
        let mut warnings = Vec::new();
        let video = package_video(&root.join("mod.v"), "mod.v", &pkg, &mut warnings);
        assert_eq!(video.as_ref(), expected.first(), "{fields}");
        assert_eq!(warnings, notes, "{fields}");
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_value_is_below_videos_and_unique_by_addon_and_code() {
    assert_eq!(
        video_value("mod.okayama", "okayama"),
        "track_map/swofty/mod.okayama/okayama.bk2"
    );
    assert_ne!(video_value("a.b", "c"), video_value("a.b", "d"));
    assert_ne!(video_value("a", "c"), video_value("b", "c"));
    assert_eq!(
        video_value("Me/../x", "Ring 1"),
        "track_map/swofty/me_.._x/ring_1.bk2"
    );
}

#[test]
fn long_paths_use_one_short_name_for_all_three_circuit_intros() {
    let root = scratch("long");
    let addon = "sample.endurance_circuit";
    let code = "endurance_circuit";
    let pkg: TrackPackage = serde_json::from_value(serde_json::json!({
        "track_code": code,
        "erp": "track.erp",
        "video": {"f1": "a.bk2", "f2": "b.bk2"},
        "time_trial_video": "a.bk2"
    }))
    .unwrap();
    std::fs::create_dir_all(&root).unwrap();
    for file in ["a.bk2", "b.bk2"] {
        std::fs::write(root.join(file), bink()).unwrap();
    }
    let mut warnings = Vec::new();
    let video = package_video(&root, addon, &pkg, &mut warnings).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(video.code, code);
    let value = video.value.as_deref().unwrap();
    assert_eq!(value, video_value(addon, code));
    assert_ne!(value, video_value("another.endurance_circuit", code));
    assert_ne!(value, video_value(addon, "endurance_circuit_b"));
    let name = value.strip_prefix("track_map/swofty/").unwrap();
    assert!(name.ends_with(".bk2") && !name.contains('/'));
    let paths: Vec<_> = video
        .placed
        .iter()
        .map(|p| p.game_path.strip_prefix("videos/").unwrap())
        .collect();
    assert_eq!(
        paths,
        [
            value,
            &format!("track_map/26/swofty/{name}"),
            &format!("track_map/swofty/f2/{name}"),
            "track_select/endurance_circuit.bk2",
            "track_select/26/endurance_circuit.bk2",
        ]
    );
    assert!(paths[..3].iter().all(|p| p.len() <= 63));
}

#[test]
fn a_director_path_of_exactly_63_bytes_keeps_the_existing_layout() {
    let code = "endurance_circuit";
    let value = video_value("mod.endurance_circuit", code);
    assert_eq!(
        value,
        "track_map/swofty/mod.endurance_circuit/endurance_circuit.bk2"
    );
    assert_eq!(video_path_26(&value).len(), "videos/".len() + 63);
    let longer = video_value("mods.endurance_circuit", code);
    assert!(video_path_26(&longer).len() <= "videos/".len() + 63);
}

#[test]
fn a_bink_2_file_in_the_addon_is_placed_for_a_kept_track() {
    let root = scratch("ok");
    let bytes = bink();
    let std16 = addon_with(&root, "ring", Some(("videos/ring.bk2", &bytes)));
    let (videos, warnings) = run(&root, &std16, &["ring"]);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(videos.len(), 1);
    let v = &videos[0];
    assert_eq!(
        (
            v.id.as_str(),
            v.code.as_str(),
            v.value.as_deref().unwrap(),
            v.placed[0].game_path.as_str(),
            v.placed[1].game_path.as_str()
        ),
        (
            "mod.v/ring",
            "ring",
            "track_map/swofty/mod.v/ring.bk2",
            "videos/track_map/swofty/mod.v/ring.bk2",
            "videos/track_map/26/swofty/mod.v/ring.bk2"
        )
    );
    assert_eq!(v.placed.len(), 2);
    assert_eq!(
        v.placed
            .iter()
            .map(|p| (p.slot, p.named_by.as_str()))
            .collect::<Vec<_>>(),
        [(Slot::Intro, "video"), (Slot::Intro26, "video")]
    );
    assert!(
        v.placed
            .iter()
            .all(|p| p.source == root.join("mod.v/videos/ring.bk2"))
    );
    let (none, quiet) = run(&root, &std16, &[]);
    assert!(
        none.is_empty() && quiet.is_empty(),
        "a track the build leaves out gets nothing"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_record_without_a_video_gets_nothing() {
    let root = scratch("none");
    let std16 = addon_with(&root, "ring", None);
    let (videos, warnings) = run(&root, &std16, &["ring"]);
    assert!(videos.is_empty() && warnings.is_empty());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn an_opening_without_a_map_does_not_change_the_video_row() {
    let root = scratch("opening");
    let std16 = addon_with_fields(&root, r#""broadcast_intro": true"#, &[]);
    let (videos, warnings) = run(&root, &std16, &["ring"]);
    assert!(warnings.is_empty());
    assert_eq!(videos.len(), 1);
    assert!(videos[0].broadcast_intro);
    assert!(videos[0].value.is_none() && videos[0].placed.is_empty());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_bad_clock_uses_the_other_f1_map_but_never_substitutes_it_for_f2() {
    let root = scratch("clock");
    let fields = r#""video": {"f1":"a.bk2","f1_2026":"b.bk2","f2":"c.bk2"},"time_trial_video":"a.bk2""#;
    let std16 = addon_with_fields(&root, fields, &["a.bk2", "b.bk2", "c.bk2"]);
    std::fs::write(root.join("mod.v/a.bk2"), b"KB2j").unwrap();
    std::fs::write(root.join("mod.v/c.bk2"), b"KB2j").unwrap();
    let (videos, warnings) = run(&root, &std16, &["ring"]);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings.iter().all(|w| w.contains("Bink 2 duration")));
    assert_eq!(videos[0].placed.len(), 4);
    assert_eq!(videos[0].placed[0].named_by, "video.f1_2026");
    assert_eq!(videos[0].placed[1].named_by, "video.f1_2026");
    assert_eq!(videos[0].placed[2].named_by, "time_trial_video");
    let kept = BTreeSet::from([("another.addon".to_owned(), "ring".to_owned())]);
    let (none, quiet) = track_videos(&root, &["mod.v".into()], &std16, &kept);
    assert!(none.is_empty() && quiet.is_empty());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn each_unusable_video_is_a_warning_and_the_track_keeps_its_base_s() {
    let root = scratch("bad");
    let bink = {
        let mut b = b"KB2j".to_vec();
        b.extend([0u8; 8]);
        b
    };
    let cases: [(&str, Option<&[u8]>, &str); 7] = [
        ("videos/ring.bk2", None, "is not in the addon"),
        ("videos/ring.mp4", Some(&bink), "is not a .bk2 file"),
        ("../ring.bk2", Some(&bink), "leaves the addon's folder"),
        (
            "videos/ring.bk2",
            Some(b"BIK1 old"),
            "is not a Bink 2 file (it does not start with KB2)",
        ),
        ("videos/ring.bk2", Some(b"KB"), "is not a Bink 2 file"),
        ("videos/ring.bk2", Some(b""), "is not a Bink 2 file"),
        ("videos/", None, "is not a .bk2 file"),
    ];
    for (rel, bytes, why) in cases {
        std::fs::remove_dir_all(&root).ok();
        let std16 = addon_with(
            &root,
            "ring",
            bytes.map(|b| (rel, b)).filter(|(r, _)| !r.starts_with("..")),
        );
        if bytes.is_none() || rel.starts_with("..") {
            let f = root.join("mod.v/registry/track.json");
            let text = std::fs::read_to_string(&f).unwrap();
            std::fs::write(
                &f,
                text.replace(r#""files": "t/""#, &format!(r#""files": "t/", "video": "{rel}""#)),
            )
            .unwrap();
        }
        let (videos, warnings) = run(&root, &std16, &["ring"]);
        assert!(videos.is_empty(), "{rel}");
        assert_eq!(warnings.len(), 1, "{rel}: {warnings:?}");
        assert!(
            warnings[0].starts_with("track mod.v/ring: video ")
                && warnings[0].contains(why)
                && warnings[0].ends_with("; this intro is ignored"),
            "{rel}: {}",
            warnings[0]
        );
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_video_over_the_size_cap_is_refused() {
    let root = scratch("big");
    let bytes = bink();
    let std16 = addon_with(&root, "ring", Some(("videos/ring.bk2", &bytes)));
    let f = std::fs::OpenOptions::new()
        .write(true)
        .open(root.join("mod.v/videos/ring.bk2"))
        .unwrap();
    f.set_len(MAX_VIDEO_BYTES + 1).unwrap();
    let (videos, warnings) = run(&root, &std16, &["ring"]);
    assert!(videos.is_empty());
    assert!(
        warnings[0].contains("MB, over the 256 MB a circuit intro may be"),
        "{warnings:?}"
    );
    f.set_len(MAX_VIDEO_BYTES).unwrap();
    let (videos, _) = run(&root, &std16, &["ring"]);
    assert_eq!(videos.len(), 1);
    std::fs::remove_dir_all(&root).ok();
}

fn placed(videos: &[TrackVideo]) -> Vec<(Slot, String, String)> {
    videos
        .iter()
        .flat_map(|v| &v.placed)
        .map(|p| {
            (
                p.slot,
                p.named_by.clone(),
                p.source.file_name().unwrap().to_string_lossy().into_owned(),
            )
        })
        .collect()
}

#[test]
fn a_video_is_a_string_for_every_box_or_an_object_with_a_key_per_box() {
    let parse = |json: &str| VideoSet::parse("video", &serde_json::from_str(json).unwrap());
    assert_eq!(
        parse(r#""videos/a.bk2""#),
        Ok(VideoSet {
            every: Some("videos/a.bk2".into()),
            ..Default::default()
        })
    );
    assert_eq!(
        parse(r#"{ "f1": "a.bk2", "f1_2026": "b.bk2" }"#),
        Ok(VideoSet {
            every: None,
            f1: Some("a.bk2".into()),
            f1_2026: Some("b.bk2".into()),
            f2: None,
        })
    );
    assert_eq!(
        parse(r#"{ "f1_2026": "b.bk2" }"#).unwrap().f1_2026.as_deref(),
        Some("b.bk2")
    );
    for (json, why) in [
        ("{}", "video is an object with no f1 or f1_2026 or f2 key"),
        (r#"{ "f1": 3 }"#, "video.f1 is not a string"),
        (r#"{ "f1_2026": null }"#, "video.f1_2026 is not a string"),
        (r#"{ "f2": true }"#, "video.f2 is not a string"),
        (
            r#"{ "f3": "a.bk2" }"#,
            "video.f3 is not a box key; the keys are f1, f1_2026, f2",
        ),
        ("3", "video is not a string or an object"),
        ("[\"a.bk2\"]", "video is not a string or an object"),
    ] {
        assert_eq!(parse(json), Err(why.to_owned()), "{json}");
    }
    let f2 = parse(r#"{ "f1": "a.bk2", "f2": "c.bk2" }"#).unwrap();
    assert_eq!(pick(&f2, Slot::IntroF2), Some(("f2", "c.bk2")));
    assert_eq!(pick(&f2, Slot::Intro26), Some(("f1", "a.bk2")));
    let tt = VideoSet::parse("time_trial_video", &serde_json::json!({ "f2": "c.bk2" })).unwrap_err();
    assert!(tt.starts_with("time_trial_video.f2 is not a box key"), "{tt}");
}

fn pick(s: &VideoSet, slot: Slot) -> Option<(&'static str, &str)> {
    s.candidates(slot).first().copied()
}

#[test]
fn a_box_without_its_own_key_falls_back_to_f1_then_the_string() {
    let set = |every: Option<&str>, f1: Option<&str>, f1_2026: Option<&str>| VideoSet {
        every: every.map(str::to_owned),
        f1: f1.map(str::to_owned),
        f1_2026: f1_2026.map(str::to_owned),
        f2: None,
    };
    let all = set(Some("e"), Some("a"), Some("b"));
    assert_eq!(pick(&all, Slot::IntroF2), None);
    assert_eq!(pick(&all, Slot::Intro), Some(("f1", "a")));
    assert_eq!(pick(&all, Slot::Intro26), Some(("f1_2026", "b")));
    let no_26 = set(Some("e"), Some("a"), None);
    assert_eq!(pick(&no_26, Slot::Intro26), Some(("f1", "a")));
    let string_only = set(Some("e"), None, None);
    assert_eq!(pick(&string_only, Slot::Intro), Some(("", "e")));
    assert_eq!(pick(&string_only, Slot::Intro26), Some(("", "e")));
    let no_f1 = set(Some("e"), None, Some("b"));
    assert_eq!(pick(&no_f1, Slot::Intro26), Some(("f1_2026", "b")));
    assert_eq!(pick(&no_f1, Slot::Intro), Some(("", "e")));
    let only_26 = set(None, None, Some("b"));
    assert_eq!(
        pick(&only_26, Slot::Intro),
        Some(("f1_2026", "b")),
        "the row is shared, so the other boxes play the one intro there is"
    );
    assert_eq!(
        pick(&only_26, Slot::Wall),
        None,
        "a Time Trial background of the F1 2026 box alone is not given to the other boxes"
    );
    assert_eq!(pick(&only_26, Slot::Wall26), Some(("f1_2026", "b")));
    assert_eq!(pick(&no_26, Slot::Wall26), Some(("f1", "a")));
}

#[test]
fn each_slot_is_placed_from_the_file_its_fallback_names() {
    let root = scratch("slots");
    let std16 = addon_with_fields(
        &root,
        r#""video": { "f1": "videos/a.bk2", "f1_2026": "videos/b.bk2" }, "time_trial_video": "videos/c.bk2""#,
        &["videos/a.bk2", "videos/b.bk2", "videos/c.bk2"],
    );
    let (videos, warnings) = run(&root, &std16, &["ring"]);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        placed(&videos),
        [
            (Slot::Intro, "video.f1".to_owned(), "a.bk2".to_owned()),
            (Slot::Intro26, "video.f1_2026".to_owned(), "b.bk2".to_owned()),
            (Slot::Wall, "time_trial_video".to_owned(), "c.bk2".to_owned()),
            (Slot::Wall26, "time_trial_video".to_owned(), "c.bk2".to_owned()),
        ]
    );
    let paths: Vec<&str> = videos[0].placed.iter().map(|p| p.game_path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "videos/track_map/swofty/mod.v/ring.bk2",
            "videos/track_map/26/swofty/mod.v/ring.bk2",
            "videos/track_select/ring.bk2",
            "videos/track_select/26/ring.bk2",
        ]
    );
    assert_eq!(
        videos[0].value.as_deref(),
        Some("track_map/swofty/mod.v/ring.bk2")
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_time_trial_background_alone_leaves_the_circuit_intro_row_alone() {
    let root = scratch("wall-only");
    let std16 = addon_with_fields(
        &root,
        r#""time_trial_video": { "f1_2026": "videos/w.bk2" }"#,
        &["videos/w.bk2"],
    );
    let (videos, warnings) = run(&root, &std16, &["ring"]);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(videos.len(), 1);
    assert_eq!(videos[0].value, None, "no TrackVideo row is written for it");
    assert_eq!(
        placed(&videos),
        [(
            Slot::Wall26,
            "time_trial_video.f1_2026".to_owned(),
            "w.bk2".to_owned()
        )]
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_key_with_an_unusable_file_is_dropped_and_the_box_falls_back() {
    let root = scratch("fallback");
    let std16 = addon_with_fields(
        &root,
        r#""video": { "f1": "videos/a.bk2", "f1_2026": "videos/gone.bk2" }"#,
        &["videos/a.bk2"],
    );
    let (videos, warnings) = run(&root, &std16, &["ring"]);
    assert_eq!(
        placed(&videos),
        [
            (Slot::Intro, "video.f1".to_owned(), "a.bk2".to_owned()),
            (Slot::Intro26, "video.f1".to_owned(), "a.bk2".to_owned()),
        ]
    );
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(
        warnings[0],
        "track mod.v/ring: video.f1_2026 videos/gone.bk2 is not in the addon; this intro is ignored"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn f2_only_places_one_unique_file_and_leaves_the_track_video_row_alone() {
    let root = scratch("f2");
    let std16 = addon_with_fields(
        &root,
        r#""video": { "f2": "videos/map.bk2" }"#,
        &["videos/map.bk2"],
    );
    assert!(run(&root, &std16, &[]).0.is_empty());
    let (videos, warnings) = run(&root, &std16, &["ring"]);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        placed(&videos),
        [(Slot::IntroF2, "video.f2".to_owned(), "map.bk2".to_owned())]
    );
    assert_eq!(videos[0].value, None);
    assert_eq!(
        videos[0].placed[0].game_path,
        "videos/track_map/swofty/f2/mod.v/ring.bk2"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn an_unusable_f2_file_never_takes_an_f1_slot_or_its_fallback() {
    for (i, file) in ["missing.bk2", "../clip.bk2", "bad.bk2", "clip.mp4"]
        .iter()
        .enumerate()
    {
        let root = scratch(&format!("f2-bad-{i}"));
        let fields = format!(r#""video": {{ "f1": "a.bk2", "f2": "{file}" }}"#);
        let std16 = addon_with_fields(&root, &fields, &["a.bk2"]);
        std::fs::write(root.join("mod.v/bad.bk2"), b"BIK").unwrap();
        let (videos, warnings) = run(&root, &std16, &["ring"]);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("video.f2") && warnings[0].ends_with("its F2 intro is skipped"));
        assert_eq!(videos[0].value, Some(video_value("mod.v", "ring")));
        assert_eq!(videos[0].placed.len(), 2);
        assert!(videos[0].placed.iter().all(|p| p.named_by == "video.f1"));
        std::fs::remove_dir_all(&root).ok();
    }
}

#[test]
fn a_video_field_that_can_not_be_read_is_one_warning_and_places_nothing() {
    let root = scratch("unreadable");
    let std16 = addon_with_fields(
        &root,
        r#""video": { "f1": "videos/a.bk2", "f3": "videos/f2.bk2" }, "time_trial_video": 4"#,
        &["videos/a.bk2", "videos/f2.bk2"],
    );
    let (videos, warnings) = run(&root, &std16, &["ring"]);
    assert!(videos.is_empty(), "{videos:?}");
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings[0].starts_with("track mod.v/ring: video.f3 is not a box key")
            && warnings[0].ends_with("; this intro is ignored"),
        "{}",
        warnings[0]
    );
    assert_eq!(
        warnings[1],
        "track mod.v/ring: time_trial_video is not a string or an object; it gets no Time Trial background of its own"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_file_two_keys_name_is_checked_once() {
    let root = scratch("once");
    let std16 = addon_with_fields(
        &root,
        r#""video": "videos/bad.mp4", "time_trial_video": { "f1": "videos/bad.mp4", "f1_2026": "videos/bad.mp4" }"#,
        &[],
    );
    let (videos, warnings) = run(&root, &std16, &["ring"]);
    assert!(videos.is_empty());
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains("videos/bad.mp4 is not a .bk2 file"),
        "{warnings:?}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_time_trial_background_is_named_for_the_code_in_the_box_s_video_folder() {
    assert_eq!(wall_path("okayama", false), "videos/track_select/okayama.bk2");
    assert_eq!(wall_path("okayama", true), "videos/track_select/26/okayama.bk2");
    assert_eq!(wall_path("Okayama 2", false), "videos/track_select/okayama_2.bk2");
}
