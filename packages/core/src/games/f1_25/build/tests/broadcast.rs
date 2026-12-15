use super::*;
use std::path::PathBuf;

fn example(slot: Slot, clip: &str, source: PathBuf) -> Placed {
    Placed {
        slot,
        seconds: Some(16),
        source,
        named_by: "video".into(),
        game_path: format!("videos/track_map/swofty/{clip}.bk2"),
    }
}

fn track(code: &str, placed: Vec<Placed>) -> TrackVideo {
    TrackVideo {
        id: format!("example/{code}"),
        code: code.into(),
        value: None,
        placed,
        broadcast_intro: false,
    }
}

// A synthetic director file, with just enough fields to identify each shot.
const F2_RACE: &str = r#"<Script><Events><GameEvent name="onStartRace">
<ConditionGroup name="Talking_Points"><ConditionGroup name="GenericRace">
<ConditionGroup name="SessionIntro_F2">
  <ConditionGroup name="original">
    <Condition><Functor name="currentTrack"/><Functor type="Value" value="12"/></Condition>
    <GameAction key="opening">
      <Attribute name="CameraSequence" value="Establishing_Sequence_R"/>
      <Attribute name="UISequence" value="track_intro"/>
      <Attribute name="AnimSequence" value=""/>
      <Attribute name="AnimCameraNb" value="0"/>
      <Attribute name="DriverContext" value="Player"/>
      <Attribute name="CameraSeqOffset" value="3"/>
      <Attribute name="SceneLength" value="18"/>
      <VO value="SessionIntro"/>
    </GameAction>
    <GameAction key="weather" type="Filler">
      <Attribute name="CameraSequence" value="Intro_Filler"/>
      <Attribute name="UISequence" value="weather_intro"/>
      <Attribute name="AnimSequence" value="not set"/>
      <Attribute name="AnimCameraNb" value="0"/>
      <Attribute name="DriverContext" value="DriverInPole"/>
      <Attribute name="CameraSeqOffset" value="3"/>
      <VO/>
    </GameAction>
    <GameAction key="clip">
      <Attribute name="CameraSequence" value="Standard_Filler_03"/>
      <Attribute name="UISequence" value=""/>
      <Attribute name="AnimSequence" value=""/>
      <Attribute name="AnimCameraNb" value="0"/>
      <Attribute name="DriverContext" value="Player"/>
      <Attribute name="CameraSeqOffset" value="3"/>
      <Attribute name="VideoSequence" value="track_map/base.bk2"/>
      <Attribute name="PlayMode" value="automatic"/>
      <Attribute name="VideoSeqOffset" value="0"/>
      <Attribute name="WaitForVideo" value="1"/>
      <Attribute name="VideoLength" value="1"/>
      <Attribute name="SceneLength" value="1"/>
      <VO value="TrackIntro"/>
    </GameAction>
  </ConditionGroup>
</ConditionGroup>
</ConditionGroup></ConditionGroup></GameEvent></Events></Script>"#;

#[test]
fn a_new_circuit_gets_the_opening_weather_and_timed_map_before_the_original() {
    let mut welcome = track("intro", vec![]);
    welcome.broadcast_intro = true;
    let tracks = [
        track(
            "test-ring",
            vec![example(Slot::IntroF2, "f2/test-ring", PathBuf::new())],
        ),
        track("f1", vec![example(Slot::Intro, "f1", PathBuf::new())]),
        welcome,
    ];
    let mut warnings = vec![];
    let race = plan(F2_RACE, &tracks, &MissingCameras::new(), &mut warnings).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(race.sections.len(), 1);
    let series = &race.sections[0];
    assert_eq!(series.occupied, [12]);
    assert_eq!(series.tracks.len(), 2);
    assert_eq!(format!("{}{}", series.stock, race.tail), F2_RACE);
    assert!(race.tail.starts_with(r#"<ConditionGroup name="original""#));
    let actions = &series.tracks["example/test-ring"].actions;
    let with_root = format!("<shots>{actions}</shots>");
    let doc = Document::parse(&with_root).unwrap();
    let shots: Vec<_> = doc.root_element().children().filter(Node::is_element).collect();
    assert_eq!(shots.len(), 3);
    assert_eq!(field(shots[0], "UISequence"), Some("track_intro"));
    assert_eq!(field(shots[1], "UISequence"), Some("weather_intro"));
    assert_eq!(
        field(shots[2], "VideoSequence"),
        Some("track_map/swofty/f2/test-ring.bk2")
    );
    assert_eq!(field(shots[2], "SceneLength"), Some("18"));
    assert_eq!(field(shots[2], "VideoLength"), Some("16"));
    assert!(actions.contains("SessionIntro"));
    assert!(!actions.contains("TrackIntro"));
    let opening = &series.tracks["example/intro"].actions;
    assert!(opening.contains("weather_intro") && !opening.contains(".bk2"));
    assert!(
        plan(
            &F2_RACE.replace("weather_intro", "other"),
            &tracks,
            &MissingCameras::new(),
            &mut warnings
        )
        .is_err()
    );
}

#[test]
fn standard_and_world_openings_select_their_own_f1_maps() {
    let standard = F2_RACE.replace(F2, F1);
    let world = F2_RACE
        .replace(F2, WORLD)
        .replace(r#"value="SessionIntro""#, r#"value="SessionIntro_F1W""#);
    let tracks = [track(
        "ring",
        vec![
            example(Slot::Intro, "ring", PathBuf::new()),
            example(Slot::Intro26, "next", PathBuf::new()),
            example(Slot::IntroF2, "f2", PathBuf::new()),
        ],
    )];
    for (xml, world) in [(&standard, false), (&world, true)] {
        let race = plan(xml, &tracks, &MissingCameras::new(), &mut vec![]).unwrap();
        let actions = &race.sections[0].tracks["example/ring"].actions;
        assert!(actions.contains("/ring.bk2") && !actions.contains("/f2.bk2"));
        assert_eq!(actions.contains("SessionIntro_F1W"), world);
        assert_eq!(actions.contains("/next.bk2"), !world);
        let wrap = format!("<shots>{actions}</shots>");
        let doc = Document::parse(&wrap).unwrap();
        let seasons: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("ConditionGroup"))
            .map(|n| {
                let id = n
                    .descendants()
                    .find(|f| f.attribute("type") == Some("Value"))
                    .unwrap();
                let shot = n.children().find(|c| c.has_tag_name("GameAction")).unwrap();
                (
                    id.attribute("value").unwrap(),
                    field(shot, "VideoSequence").unwrap(),
                )
            })
            .collect();
        if world {
            assert!(seasons.is_empty());
        } else {
            assert_eq!(
                seasons,
                [
                    ("7", "track_map/swofty/ring.bk2"),
                    ("8", "track_map/swofty/next.bk2")
                ]
            );
        }
    }
}

#[test]
fn the_grid_can_cover_a_missing_camera_without_losing_the_weather_or_the_map() {
    let mut node = b"CameraSequenceStarted Camera_ChangeCamera Intro_Filler".to_vec();
    let absent = missing(&[node.clone()]);
    assert_eq!(absent, [OPEN, MAP]);
    node.extend(b" Establishing_Sequence_R Standard_Filler_03");
    assert!(missing(&[node]).is_empty());
    assert_eq!(
        missing(&[b"Establishing_Sequence_R".to_vec()]),
        [OPEN, WEATHER, MAP]
    );
    let cameras = MissingCameras::from([("ring".into(), absent)]);
    let tracks = [track(
        "ring",
        vec![example(Slot::IntroF2, "f2/ring", PathBuf::new())],
    )];
    let race = plan(F2_RACE, &tracks, &cameras, &mut Vec::new()).unwrap();
    let shots = &race.sections[0].tracks["example/ring"].actions;
    assert!(!shots.contains(OPEN) && !shots.contains(MAP));
    assert!(shots.contains(WEATHER));
    assert!(shots.contains("r_grid3_07") && shots.contains("r_grid3_01"));
    assert!(shots.contains("weather_intro") && shots.contains("f2/ring.bk2"));
}

#[test]
fn a_transient_error_reading_the_race_script_is_not_cached() {
    let mut built = Built::default();
    built.plan.loader.insert("swofty/loader".into(), "file".into());
    let mut track = track("ring", vec![]);
    track.broadcast_intro = true;
    let mut tracks = Tracks::default();
    tracks.videos.push(track);
    assert!(!stage(Path::new("missing-game"), &tracks, &mut built).unwrap());
    assert!(!built.plan.loader.contains_key(PLAN));
    assert!(built.warnings.iter().any(|w| w.contains("broadcasts skipped")));
}

#[test]
fn the_program_is_opt_in_and_yields_to_an_explicit_eca() {
    let mut built = Built::default();
    let mut v = track("alpha", vec![example(Slot::Wall, "select", PathBuf::new())]);
    let mut fitted = Tracks::default();
    fitted.videos.push(v.clone());
    stage(Path::new(""), &fitted, &mut built).unwrap();
    assert!(built.warnings.is_empty());
    assert!(!wants(&v, F1) && !wants(&v, F2));
    v.broadcast_intro = true;
    assert!(wants(&v, F1) && wants(&v, F2));
    built
        .plan
        .loader
        .insert("swofty/overlay/game/eca.xml".into(), "other".into());
    let mut fitted = Tracks::default();
    fitted.videos.push(v.clone());
    stage(Path::new(""), &fitted, &mut built).unwrap();
    assert!(!built.plan.loader.contains_key(PLAN));
    assert!(built.warnings[0].contains("another addon"));
    assert!(plan("<Events/>", &[v], &MissingCameras::new(), &mut vec![]).is_err());
}

#[test]
fn installed_race_script_preserves_the_stock_bytes_and_uses_only_the_requested_series() {
    let Some(game) = std::env::var_os("F1_25_DIR").map(PathBuf::from) else {
        return;
    };
    let xml = stock(&game).unwrap();
    let source = game.join("videos/track_map/f2/suzuka_f2.bk2");
    let mut welcome = track("welcome", vec![]);
    welcome.broadcast_intro = true;
    let tracks = [
        track(
            "single",
            vec![example(Slot::IntroF2, "f2/single", source.clone())],
        ),
        track(
            "both",
            vec![
                example(Slot::Intro, "both", source.clone()),
                example(Slot::Intro26, "26/both", source.clone()),
                example(Slot::IntroF2, "f2/both", source),
            ],
        ),
        welcome,
    ];
    let mut warnings = vec![];
    let race = plan(&xml, &tracks, &MissingCameras::new(), &mut warnings).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(race.sections.len(), 3);
    let mut original = String::new();
    for s in &race.sections {
        original.push_str(s.stock);
        assert!(s.occupied.contains(&13));
        let welcome = &s.tracks["example/welcome"].actions;
        assert!(welcome.contains("track_intro") && welcome.contains("weather_intro"));
        assert!(!welcome.contains(".bk2"));
        let actions = &s.tracks["example/both"].actions;
        assert!(actions.contains("manual") && !actions.contains(r#"value="TrackIntro""#));
        let fragment = format!("<root>{actions}</root>");
        Document::parse(&fragment).unwrap();
        if let Some(single) = s.tracks.get("example/single") {
            assert!(single.actions.contains("/f2/single.bk2"));
            assert!(actions.contains("/f2/both.bk2"));
            assert!(!actions.contains("seasonStatId"));
        } else {
            assert!(!actions.contains("/f2/"));
            assert!(actions.contains("swofty/both.bk2"));
        }
    }
    original.push_str(race.tail);
    assert_eq!(original, xml);
    let actions = race
        .sections
        .iter()
        .map(|s| &s.tracks["example/both"].actions)
        .find(|a| a.contains("seasonStatId"))
        .unwrap();
    assert!(actions.contains("swofty/26/both.bk2"));
    assert!(actions.contains(r#"name="2025" value="7""#));
    assert!(actions.contains(r#"name="2026" value="8""#));
}
