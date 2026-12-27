use super::*;

fn stuck(rows: &[&str], uptime: u32, names: &[(&str, &str)]) -> Evidence {
    with_names(
        Evidence {
            perf: Some(perf(rows, uptime)),
            ..Default::default()
        },
        names,
    )
}

#[test]
fn reads_the_last_screen_from_the_perf_timeline() {
    assert_eq!(perf_start_screen(&perf(SPLASH, 408)), Some(319.0));
    let menu = [
        SPLASH[2],
        "00:01:45      27019     2404     15        271     189.46  flow #04fc8ffa Exiting; screen playercard  [x]",
        "00:02:12        653       31      0         50      11.96  screen fe_home (current)",
    ];
    assert_eq!(perf_start_screen(&perf(&menu, 408)), None);
    assert_eq!(
        timeline_row(
            "00:04:44    2585578   469557      7       1420          -  screen splash_transition (current)"
        ),
        Some((284.0, "screen splash_transition"))
    );
    assert_eq!(
        timeline_row("at          took ms   frames   slow   worst ms  swofty ms  what"),
        None
    );
}

#[test]
fn a_stall_right_after_the_profile_load_does_not_blame_the_save() {
    let load = "2026-11-04 03:32:34.875 [ 5256] [saves] profile load 1: manager 5 slot 2: gm_my_team id=16 \
                    key=66f051ee751e04d1 career=my_team:66f051ee751e04d1 flags=0x20 name=\"My Team Save 3\"\n";
    let mut e = stuck(SPLASH, 408, &[]);
    e.loader = load.into();
    let d = stalled(&e).unwrap();
    assert_eq!(d.id, "stalled_save");
    assert_eq!(d.title, "F1 25 didn't get past its start page");
    assert!(d.what.contains("for 5 minutes"), "{}", d.what);
    assert!(
        d.what
            .contains("doesn't mean that anything is wrong with your save"),
        "{}",
        d.what
    );
    assert_eq!(
        d.steps,
        [
            "Press Play again.",
            "If it happens again, press Send Logs after that start."
        ]
    );
    let text = format!("{} {}", d.what, d.steps.join(" "));
    for promise in [
        "puts back",
        "restore",
        "moves it",
        "earlier version",
        "stuck save",
    ] {
        assert!(!text.contains(promise), "{promise}: {text}");
    }
    let mut quick = stuck(SPLASH, 120, &[]);
    quick.loader = load.into();
    assert_eq!(stalled(&quick), None, "30 s is a normal load");
    assert_eq!(
        stalled(&stuck(SPLASH, 408, &[])).unwrap().id,
        "stuck_loading",
        "no profile load, no save to blame"
    );
    let mut addon = stuck(SPLASH, 408, &[LIVERY]);
    addon.loader = load.into();
    assert_eq!(
        stalled(&addon).unwrap().id,
        "boot_stall",
        "the known addon comes first"
    );
}

#[test]
fn a_boot_stuck_on_loading_names_the_addon_known_to_cause_it() {
    let d = stalled(&stuck(
        SPLASH,
        408,
        &[LIVERY, ("giggles.helmet-exchange", "Helmet Exchange")],
    ))
    .unwrap();
    assert_eq!(d.id, "boot_stall");
    assert_eq!(d.title, "BP Ultimate Livery kept F1 25 on the loading screen");
    assert!(d.what.contains("for 5 minutes"), "{}", d.what);
    assert_eq!(
        d.steps,
        ["Turn off BP Ultimate Livery in your profile, then press Play again."]
    );
    assert_eq!(
        stalled(&stuck(
            SPLASH,
            408,
            &[("giggles.helmet-exchange", "Helmet Exchange")]
        ))
        .unwrap()
        .id,
        "stuck_loading"
    );
    assert_eq!(
        stalled(&stuck(SPLASH, 120, &[LIVERY])),
        None,
        "30 s is a normal load"
    );
    let mut off = stuck(SPLASH, 408, &[LIVERY]);
    off.enabled = vec!["giggles.helmet-exchange".into()];
    assert_eq!(stalled(&off).unwrap().id, "stuck_loading", "installed but off");
    let menu = [
        SPLASH[2],
        "00:05:21        653       31      0         50      11.96  screen fe_home (current)",
    ];
    assert_eq!(stalled(&stuck(&menu, 408, &[LIVERY])), None);
}

const MISSING_ASSETS: &str = "\
2026-12-20 21:32:01.808 [35064] [game] ACTOR_ERROR_VERBOSE (error): eaid://animation_package/animations_ui/driver_select/idf/driver_idle_test_2019.idf?context=animset NOT FOUND
2026-12-20 21:32:01.808 [35064] [game] (format \"%s NOT FOUND\" logged 100 times; further repeats are suppressed)
2026-12-20 21:32:01.931 [ 1848] [popup] game message 'device_not_supported_msg'
";

const STALLED: &str = "\
2026-12-26 23:29:51.896 [16008] [stall] boot route: a load-stall report names the route, its job and their state
2026-12-26 23:31:41.462 [ 5356] [stall] load-stall report 1 of at most 2: the load has not moved for 45.2 s
";

const HELD: &str = "\
2026-12-26 23:29:51.894 [16008] [direct] room start: waiting for the profile load
2026-12-26 23:31:00.438 [16008] [direct] state 04fc8ffa is done and is held before the main menu: waiting for the profile load
";

#[test]
fn a_start_stuck_on_loading_gets_a_first_step_and_no_guess() {
    for loader in ["", MISSING_ASSETS] {
        let mut e = stuck(SPLASH, 408, &[]);
        e.loader = loader.into();
        let d = stalled(&e).unwrap();
        assert_eq!(d.id, "stuck_loading");
        assert!(d.what.contains("for 5 minutes"), "{}", d.what);
        let text = d.text();
        for guess in [
            "game files",
            "device",
            "Verify",
            "Repair",
            "not to an addon",
            "room",
        ] {
            assert!(!text.contains(guess), "{guess}: {text}");
        }
        assert!(d.steps[0].contains("Press Play again") && d.steps[1].contains("Send Logs"));
    }
    let mut room = stuck(SPLASH, 408, &[]);
    room.loader = "[direct] room start: waiting for the profile load\n".into();
    let d = stalled(&room).unwrap();
    assert_eq!(d.id, "stuck_loading");
    assert!(d.steps[0].contains("without a room"), "{}", d.steps[0]);
}

#[test]
fn a_start_the_player_quit_early_counts_as_stuck_with_a_stall_report() {
    let mut e = stuck(SPLASH, 150, &[]);
    e.loader = MISSING_ASSETS.into();
    assert_eq!(stalled(&e), None, "61 s can be a slow load");
    e.loader.push_str(STALLED.lines().next().unwrap());
    assert_eq!(stalled(&e), None, "the watch's own set-up line is no report");
    e.loader = STALLED.into();
    let d = stalled(&e).unwrap();
    assert_eq!(d.id, "stuck_loading");
    assert!(d.what.contains("61 seconds"), "{}", d.what);
    let mut quick = stuck(SPLASH, 120, &[]);
    quick.loader = STALLED.into();
    assert_eq!(stalled(&quick), None, "30 s is a normal load");
    let menu = [
        SPLASH[2],
        "00:05:21        653       31      0         50      11.96  screen fe_home (current)",
    ];
    for uptime in [330, 3000] {
        let mut e = stuck(&menu, uptime, &[]);
        e.loader = format!("{STALLED}{MISSING_ASSETS}");
        assert_eq!(stalled(&e), None, "the main menu came after all");
    }
}

#[test]
fn a_room_start_held_for_the_save_says_so() {
    let mut e = stuck(SPLASH, 408, &[LIVERY]);
    e.loader = format!("{HELD}{MISSING_ASSETS}");
    let d = stalled(&e).unwrap();
    assert_eq!(d.id, "save_not_loaded", "before the addon known to stall a boot");
    assert!(d.what.contains("for 5 minutes"), "{}", d.what);
    assert!(d.steps[0].contains("without a room") && d.steps[1].contains("don't play on"));
    assert!(d.steps[2].contains("try the room again"));

    let mut failed = stuck(SPLASH, 408, &[]);
    failed.loader = format!("[saves] profile load 1: the game could not read the file (returned 1)\n{HELD}");
    assert_eq!(
        stalled(&failed).unwrap().id,
        "save_not_loaded",
        "a load that failed is no save that stalls"
    );

    let mut late = stuck(SPLASH, 408, &[]);
    late.loader = format!("{HELD}[direct] room start: setting up the target\n");
    assert_eq!(
        stalled(&late).unwrap().id,
        "stuck_loading",
        "the save loaded after all"
    );

    let mut session = stuck(SPLASH, 408, &[]);
    session.loader = HELD.replace("room start", "session start");
    assert_eq!(
        stalled(&session).unwrap().id,
        "stuck_loading",
        "no room, no room text"
    );
}
