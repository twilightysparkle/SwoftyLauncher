use super::*;

const GAME_HEAP: &str = "\
2026-10-27 14:21:24.880 [17796] [crash] Ne heap error 0xc (fatal) on thread 17796: Allocation error. Requested size:3528, Free Memory:829408, Largest Free Block:1392, HeapSize:204472320, Alignment: 8; heap 00000000636F4590 'GAME_DEFAULT', capacity 204472320
2026-10-27 14:21:24.880 [16100] [crash] writing a crash report: fatal Ne heap error 0xc in heap 'GAME_DEFAULT': Allocation error. Requested size:3528
2026-10-27 14:21:25.000 [17796] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at F1_25.exe+0x39182a4 .xtls Ne_FatalAbort+0x4 reached the top-level filter; passing it to the game's filter
";

#[test]
fn a_full_game_heap_while_saving_says_so() {
    let mut e = ev(GAME_HEAP, &[]);
    assert!(!diagnose(&e).unwrap().what.contains("saving"));
    e.report = Some(
        "== Stack\n  #9  00000001439340f9 F1_25.exe+0x39340f9 .xtls Game_SaveData_WriteBag+0x39\n".to_owned(),
    );
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "game_heap");
    assert!(
        d.what.contains("while the game was saving your career"),
        "{}",
        d.what
    );
}

const REPLAY_STATE: &str = "\
2026-11-02 05:10:01.100 [4000] [replay] session has 24 cars, the recorder holds 22; CannedEventsSystem needs 1032 bytes of replay state and its holder has 1024, so it is not recorded (replay and flashback lose its state; the session keeps all its cars)
2026-11-02 05:21:24.880 [17796] [crash] Ne heap error 0xc (fatal) on thread 17796: Allocation error. Requested size:3747052065449325568, Free Memory:829408, Largest Free Block:1392, HeapSize:204472320, Alignment: 8; heap 00000000636F4590 'GAME_DEFAULT', capacity 204472320
";

#[test]
fn an_absurd_heap_request_after_a_dropped_replay_state_is_the_replay_crash() {
    let d = diagnose(&ev(REPLAY_STATE, &[])).unwrap();
    assert_eq!(d.id, "replay_state");
    assert!(d.steps[0].contains("Flashbacks off"), "{:?}", d.steps);
    assert!(d.what.contains("not a memory problem"), "{}", d.what);
    let without = REPLAY_STATE.lines().skip(1).collect::<Vec<_>>().join("\n");
    assert_eq!(diagnose(&ev(&without, &[])).unwrap().id, "game_heap");
    let small = REPLAY_STATE.replace("3747052065449325568", "3528");
    assert_eq!(diagnose(&ev(&small, &[])).unwrap().id, "game_heap");
}

#[test]
fn a_full_game_heap_names_sepang_first() {
    let mut e = with_names(
        ev(GAME_HEAP, &[]),
        &[
            ("mod.hockenheim", "Hockenheim"),
            ("mod.portimao", "Portimao"),
            ("mod.bahrain24", "Sepang"),
            ("swofty.classic-seasons", "Classic Seasons"),
            ("swofty.classic-seasons-2016", "Classic Seasons 2016"),
            ("swofty.classic-seasons-2017", "Classic Seasons 2017"),
        ],
    );
    e.tracks = vec!["mod.hockenheim".into(), "mod.bahrain24".into()];
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "game_heap");
    assert!(
        d.what
            .contains("your profile has Sepang, Hockenheim and 2 Classic Seasons years on"),
        "{}",
        d.what
    );
    assert!(
        d.steps[0].starts_with("Turn off Sepang in your profile"),
        "{}",
        d.steps[0]
    );
    assert!(
            d.steps[0].ends_with(
                "In a My Team career whose next round is at Sepang, change that round with the Career Mode Editor first: \
                 the career won't load while that track is off."
            ),
            "{}",
            d.steps[0]
        );
    e.tracks = vec!["mod.hockenheim".into(), "mod.portimao".into()];
    let d = diagnose(&e).unwrap();
    assert!(
        d.steps[0].contains("Turn off Hockenheim and Portimao in your profile")
            && d.steps[0].contains("next round is at one of them,"),
        "{}",
        d.steps[0]
    );
    let d = diagnose(&ev(GAME_HEAP, &[])).unwrap();
    assert_eq!(d.id, "game_heap");
    assert_eq!(d.steps.len(), 1);
}

#[test]
fn a_full_game_heap_in_progressive_keeps_every_year_and_never_moves_a_round() {
    let mut e = with_names(
        ev(GAME_HEAP, &[]),
        &[
            ("mod.bahrain24", "Sepang"),
            ("swofty.progressive", "Progressive Career"),
            ("swofty.classic-seasons-2016", "Classic Seasons 2016"),
        ],
    );
    e.tracks = vec!["mod.bahrain24".into()];
    let d = diagnose(&e).unwrap();
    let all = d.steps.join(" ");
    assert!(
        !all.contains("Career Mode Editor") && !all.contains("you race"),
        "{all}"
    );
    assert!(all.contains("Keep every Classic Seasons year on"), "{all}");
    assert!(
        d.steps[0].starts_with("For Grand Prix and Time Trial, turn off Sepang"),
        "{all}"
    );
    assert!(d.steps[0].contains("Keep it on for a career"), "{all}");
}

const SMALL_RAM: &str = "\
2026-11-25 10:00:00.000 [4000] [heap] heap 'GAME_DEFAULT' (virtual 1, pagesize 1): size 408944640 -> 671088640 bytes (640 MiB, default for a machine under 12 GiB)
";

#[test]
fn a_full_game_heap_in_swofty_progressive_keeps_the_season_packs() {
    let mut e = with_names(
        ev(GAME_HEAP, &[]),
        &[
            ("mod.bahrain24", "Sepang"),
            ("swofty.swofty-seasons-progressive", "Progressive Career"),
            ("swofty.swofty-seasons-2010", "SWOFTY 2010"),
        ],
    );
    e.tracks = vec!["mod.bahrain24".into()];
    let d = diagnose(&e).unwrap();
    let all = d.steps.join(" ");
    assert!(all.contains("Keep the SWOFTY season packs on"), "{all}");
    assert!(!all.contains("fewer imported tracks and season addons"), "{all}");
    assert!(!all.contains("Career Mode Editor"), "{all}");
    assert!(
        d.steps[0].starts_with("For Grand Prix and Time Trial, turn off Sepang"),
        "{all}"
    );
}

const SMALL_RAM_ARMED: &str = "\
2026-11-25 16:43:15.077 [19700] [heap] GAME_DEFAULT heap armed: 640 MiB instead of the game's 390 MiB when system/memory_map.xml is read
";

#[test]
fn a_full_game_heap_after_the_small_pc_armed_line_offers_the_heap_setting() {
    let loader = format!("{SMALL_RAM_ARMED}{GAME_HEAP}");
    let d = diagnose(&ev(&loader, &[])).unwrap();
    assert!(d.what.contains("under 12 GB of RAM"), "{}", d.what);
    assert!(
        d.steps.last().unwrap().contains("%LOCALAPPDATA%\\Swofty"),
        "{:?}",
        d.steps
    );
}

#[test]
fn a_full_game_heap_after_a_1024_mib_armed_line_keeps_its_text() {
    let loader = format!(
        "2026-11-25 16:43:15.077 [19700] [heap] GAME_DEFAULT heap armed: 1024 MiB instead of the game's 390 MiB when system/memory_map.xml is read\n{GAME_HEAP}"
    );
    let d = diagnose(&ev(&loader, &[])).unwrap();
    assert!(d.what.contains("doesn't change that"), "{}", d.what);
}

#[test]
fn a_full_game_heap_on_a_small_pc_says_so_and_offers_the_heap_setting() {
    let loader = format!("{SMALL_RAM}{GAME_HEAP}");
    let d = diagnose(&ev(&loader, &[])).unwrap();
    assert_eq!(d.id, "game_heap");
    assert!(d.what.contains("under 12 GB of RAM"), "{}", d.what);
    assert!(!d.what.contains("doesn't change that"), "{}", d.what);
    assert!(
        d.steps
            .last()
            .unwrap()
            .contains("\"SWOFTY_GAME_HEAP_MB\": \"1024\""),
        "{:?}",
        d.steps
    );
}

#[test]
fn a_full_game_heap_on_a_normal_pc_keeps_its_text() {
    let d = diagnose(&ev(GAME_HEAP, &[])).unwrap();
    assert!(
        d.what.contains("More memory in your PC doesn't change that."),
        "{}",
        d.what
    );
    assert!(
        !d.steps.join(" ").contains("SWOFTY_GAME_HEAP_MB"),
        "{:?}",
        d.steps
    );
}

const COMMIT: &str = "\
2026-10-27 13:35:41.000 [15812] [crash] Ne heap error 0x58 (fatal) on thread 15812: FATAL ERROR : allocateAligned / useAddressSpace(block = 0xcdfe3a80, allocSize = 2088976) failed.Out of physical memory or Virtual memory problem; heap 0000000064243050 'RENDERER_INTERNAL'
2026-10-27 13:35:41.100 [15812] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at F1_25.exe+0x39182a4 .xtls Ne_FatalAbort+0x4 reached the top-level filter; passing it to the game's filter
";

#[test]
fn windows_running_out_of_memory_is_not_the_graphics_card() {
    let mut e = with_names(
        ev(COMMIT, &[]),
        &[("swofty.classic-seasons-2019", "Classic Seasons 2019")],
    );
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "windows_out_of_memory");
    assert!(d.windows_ran_out());
    assert!(d.what.contains("not the graphics card's"), "{}", d.what);
    assert!(d.steps[0].contains("page file"), "{}", d.steps[0]);
    assert!(d.steps[2].contains("1 Classic Seasons year on"), "{}", d.steps[2]);
    let warned = COMMIT
        .replace("0x58 (fatal)", "0x58 (not fatal)")
        .replace("Ne_FatalAbort", "Other");
    e.loader = warned;
    assert_eq!(diagnose(&e), None);
    e.loader =
        format!("{COMMIT}2026-10-21 07:05:50.000 [1] [offline] module: winex11.drv @ 0x6ffffde80000\n");
    assert_eq!(diagnose(&e), None);
}

const REFUSED_HEAP: &str = "\
2026-12-25 20:07:37.127 [24328] [perf] last 60 s: memory: RAM 13456/16219 MiB used, commit 28567/31118 MiB used; game working set 5005 MiB, private 12564 MiB; VRAM gpu 0 3671/5187 MiB local used/budget, 843/7448 MiB shared
2026-12-25 20:07:56.742 [23504] [render] graphics heap failure 1: CreateHeap of 128.0 MiB returned 0x8007000e, 0.8 s ago
2026-12-25 20:08:37.294 [24328] [perf] last 60 s: memory: RAM 14678/16219 MiB used, commit 31035/31118 MiB used; game working set 6890 MiB, private 14980 MiB; VRAM gpu 0 5820/4732 MiB local used/budget, 846/7448 MiB shared
";

#[test]
fn a_freeze_after_refused_graphics_memory_names_windows_memory() {
    let mut e = ev(REFUSED_HEAP, &[]);
    e.code = Some(0xcfff_ffff);
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "windows_out_of_memory");
    assert!(d.windows_ran_out());
    assert!(
        d.what.contains("99% of its memory limit") && d.what.ends_with("That is probably why it froze."),
        "{}",
        d.what
    );
    assert!(d.steps[0].contains("page file"), "{}", d.steps[0]);
}

#[test]
fn a_freeze_after_refused_graphics_memory_with_room_in_windows_names_the_card() {
    let mut e = ev(
        &REFUSED_HEAP.replace("commit 31035/31118", "commit 20000/31118"),
        &[],
    );
    e.code = Some(0xcfff_ffff);
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "out_of_memory");
    assert_eq!(d.title, "F1 25 couldn't allocate memory for graphics");
    assert!(
        d.what
            .contains("then stopped responding. That is probably why it froze."),
        "{}",
        d.what
    );
}

#[test]
fn a_freeze_long_after_refused_graphics_memory_is_not_out_of_memory() {
    let later =
        |time: &str| format!("{REFUSED_HEAP}2026-12-25 {time} [24328] [saves] profile load finished\n");
    let mut e = ev(&later("20:12:50.000"), &[]);
    e.code = Some(0xcfff_ffff);
    assert_eq!(diagnose(&e).unwrap().id, "windows_out_of_memory");
    e.loader = later("20:28:37.000");
    assert_eq!(diagnose(&e), None);
}

#[test]
fn refused_graphics_memory_without_a_readable_time_is_not_out_of_memory() {
    let mut e = ev(&REFUSED_HEAP.replace("2026-12-25 20:0", "?"), &[]);
    e.code = Some(0xcfff_ffff);
    assert_eq!(diagnose(&e), None);
}

#[test]
fn a_freeze_or_refused_memory_alone_is_not_out_of_memory() {
    let mut e = ev(REFUSED_HEAP, &[]);
    assert_eq!(diagnose(&e), None);
    e.code = Some(0xcfff_ffff);
    let roomy = REFUSED_HEAP.replace("commit 31035/31118", "commit 20000/31118");
    e.loader = roomy.replace("graphics heap failure", "graphics heap");
    assert_eq!(diagnose(&e), None);
    e.loader = roomy.replace("0x8007000e", "0x887a0005");
    assert_eq!(diagnose(&e), None);
    e.loader =
        format!("{REFUSED_HEAP}2026-12-25 20:05:50.000 [1] [offline] module: winex11.drv @ 0x6ffffde80000\n");
    assert_eq!(diagnose(&e), None);
}

/// A freeze with 2.6 GB of Windows' memory limit left at the last check and room on the graphics card.
const REFUSED_WITH_SOME_LEFT: &str = "\
2026-12-26 02:33:28.770 [36104] [perf] last 60 s: memory: RAM 26442/32648 MiB used, commit 54391/57024 MiB used; game working set 6461 MiB, private 14043 MiB; VRAM gpu 0 6502/15419 MiB local used/budget, 301/15556 MiB shared
2026-12-26 02:33:44.519 [39984] [render] graphics heap failure 1: CreateHeap of 128.0 MiB returned 0x8007000e, 0.5 s ago
2026-12-26 02:33:59.522 [39984] [stall] end of load-stall report 1
";

fn froze(log: &str) -> Evidence {
    let mut e = ev(log, &[]);
    e.code = Some(0xcfff_ffff);
    e
}

#[test]
fn a_heap_refused_with_room_on_the_card_is_windows_running_out() {
    let d = diagnose(&froze(REFUSED_WITH_SOME_LEFT)).unwrap();
    assert_eq!(
        (d.id, d.title.as_str()),
        ("windows_out_of_memory", "Windows ran out of memory")
    );
    assert!(d.windows_ran_out());
    assert!(d.what.contains("95% of its memory limit"), "{}", d.what);

    let over = diagnose(&froze(
        &REFUSED_WITH_SOME_LEFT.replace("6502/15419", "15500/15419"),
    ))
    .unwrap();
    assert_eq!(over.title, "F1 25 couldn't allocate memory for graphics");
    assert!(!over.windows_ran_out());
}

#[test]
fn a_freeze_with_windows_nearly_full_does_not_claim_the_cause() {
    let log = REFUSED_WITH_SOME_LEFT.replace("graphics heap failure", "graphics heap");
    let d = diagnose(&froze(&log)).unwrap();
    assert_eq!(
        (d.id, d.title.as_str()),
        ("windows_nearly_out_of_memory", "F1 25 stopped responding")
    );
    assert!(!d.windows_ran_out());
    assert!(
        d.what.contains("nearly out of memory: it had 95%") && d.what.contains("doesn't show the cause"),
        "{}",
        d.what
    );
    assert!(d.steps[0].contains("page file"), "{}", d.steps[0]);

    assert_eq!(diagnose(&froze(&log.replace("54391/", "40000/"))), None);
    assert_eq!(diagnose(&froze(&log.replace("02:33:59", "02:40:59"))), None);
    assert_eq!(diagnose(&ev(&log, &[])), None);
    let wine = format!("{log}2026-12-26 02:33:59.600 [1] [offline] module: winex11.drv @ 0x6ffffde80000\n");
    assert_eq!(diagnose(&froze(&wine)), None);
}

#[test]
fn a_drive_too_full_for_the_page_file_is_named_first() {
    let mut e = froze(REFUSED_WITH_SOME_LEFT);
    assert!(!diagnose(&e).unwrap().steps[0].contains("Free up space"));
    e.full_drive = Some('D');
    let step = &diagnose(&e).unwrap().steps[0];
    assert!(step.starts_with("Free up space on drive D: first."), "{step}");
    assert!(step.contains("Let Windows manage the page file"), "{step}");
}

const PARTICLE_HEAP: &str = "\
2026-11-30 16:16:24.482 [26292] [crash] Ne heap error 0xc (fatal) on thread 26292: Allocation error. Requested size:2384, Free Memory:106448, Largest Free Block:1712, HeapSize:27262976, Alignment: 16; heap 000000006E8A03E0 'PARAMETER_STUDIO', capacity 27262976, used 54419504, free 106448, largest free 1712
2026-11-30 16:16:24.482 [16168] [crash] writing a crash report: fatal Ne heap error 0xc in heap 'PARAMETER_STUDIO': Allocation error. Requested size:2384, Free Memory:106448, Largest Free Block:1712, HeapSize:27262976, Alignment: 16
";

#[test]
fn a_full_particle_heap_is_not_the_game_heap() {
    let d = diagnose(&ev(PARTICLE_HEAP, &[])).unwrap();
    assert_eq!(d.id, "particle_heap");
    assert!(d.what.contains("smoke, spray and spark effects"), "{}", d.what);
    assert!(d.steps[0].contains("main menu"), "{:?}", d.steps);
}

#[test]
fn a_full_particle_heap_is_read_from_the_crash_report_too() {
    let mut e = ev("", &[]);
    e.report = Some(
        "reason       fatal Ne heap error 0xc in heap 'PARAMETER_STUDIO': Allocation error. Requested size:2384, Free Memory:106448\n"
            .to_owned(),
    );
    assert_eq!(diagnose(&e).unwrap().id, "particle_heap");
}

#[test]
fn a_wait_for_the_graphics_card_with_frame_generation_on_is_not_hidden_by_nearly_full_memory() {
    let log = REFUSED_WITH_SOME_LEFT.replace("graphics heap failure", "graphics heap");
    let mut e = froze(&format!("{}{log}", super::graphics::FG_ON));
    e.stall = Some(super::graphics::FENCE_STALL.to_owned());
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "frame_generation_freeze");
    assert!(d.what.contains("of its memory limit in use"), "{}", d.what);
    e.stall = Some(super::graphics::OVERLAY_STALL.to_owned());
    assert_eq!(diagnose(&e).unwrap().id, "windows_nearly_out_of_memory");
}
