use super::*;

const WATCHDOG: &str = "\
2026-10-27 15:00:08.518 [3376] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 3376, 1083 s after load, at F1_25.exe+0x43e1113 .xtls fn base+0x43e10d0+0x43
2026-10-27 15:00:08.518 [3376] [crash]   writing 0x1
2026-10-27 15:00:08.518 [3376] [crash]   rax=0000000000000001 rbx=0000000000222200 rcx=00000000000077ae rdx=0000000000002065
2026-10-27 15:00:08.518 [3376] [crash]   r12=000000014604b4f0 r13=000000000351fe88 r14=00000000000077ae r15=0000000000007530
2026-10-27 15:00:08.519 [3376] [crash]   code: C7 00 BE CC 4B 28 48 83 C4 38 C3 CC CC 50 B8 01
2026-10-27 15:00:08.519 [3376] [crash]   stack:
2026-10-27 15:00:08.519 [3376] [crash]   #0  F1_25.exe+0x43e1113 .xtls fn base+0x43e10d0+0x43
2026-10-27 15:00:08.519 [3376] [crash]   #1  KERNEL32.DLL+0x2dda7
2026-10-27 15:00:08.520 [3376] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at F1_25.exe+0x43e1113 .xtls fn base+0x43e10d0+0x43 reached the top-level filter; passing it to the game's filter
";

#[test]
fn the_hang_watchdog_is_a_freeze() {
    let d = diagnose(&ev(WATCHDOG, &["F1_25.exe"])).unwrap();
    assert_eq!(d.id, "hang_watchdog");
    assert_eq!(d.title, "F1 25 froze and closed itself");
    assert!(d.what.contains("stopped responding for 30 seconds"), "{}", d.what);
    assert!(d.steps[0].starts_with("Press Play again"), "{:?}", d.steps);
    let other = WATCHDOG.replace("r15=0000000000007530", "r15=0000000000000000");
    assert_eq!(diagnose(&ev(&other, &["F1_25.exe"])), None);
}

#[test]
fn only_a_freeze_on_windows_gets_the_page_file_step() {
    let log = format!(
        "2026-10-27 14:59:50.000 [3376] [perf] last 60 s: memory: RAM 26442/32648 MiB used, commit 54391/57024 MiB used\n{WATCHDOG}"
    );
    let page_file = |log: &str| {
        let d = diagnose(&ev(log, &["F1_25.exe"])).unwrap();
        assert_eq!(d.id, "hang_watchdog");
        assert!(d.what.contains("it had 95% of its memory limit"), "{}", d.what);
        d.steps.iter().any(|s| s.contains("page file"))
    };
    assert!(page_file(&log));
    let wine = "2026-10-27 14:41:59.600 [1] [offline] module: winex11.drv @ 0x6ffffde80000\n";
    assert!(!page_file(&format!("{wine}{log}")));
}

fn busy_log(tag: &str) -> String {
    let mut log = String::new();
    for s in 0..8 {
        log.push_str(&format!(
            "2026-10-27 14:59:{:02}.807 [21888] [{tag}] working on item {s}\n",
            45 + s
        ));
    }
    log.push_str(WATCHDOG);
    log
}

#[test]
fn a_freeze_inside_the_core_offers_no_turn_off_step() {
    let mut e = with_names(
        ev(&busy_log("core"), &["F1_25.exe"]),
        &[("swofty.core", "Swofty Core")],
    );
    e.builtin = BTreeSet::from(["swofty.core".to_owned()]);
    let d = diagnose(&e).unwrap();
    assert!(!d.text().contains("Turn off"), "{}", d.text());
    assert!(d.steps.iter().any(|s| s.contains("Send Logs")), "{:?}", d.steps);
}

#[test]
fn a_non_builtin_suspect_keeps_its_turn_off_step() {
    let e = with_names(
        ev(&busy_log("helmet-exchange"), &["F1_25.exe"]),
        &[
            ("giggles.helmet-exchange", "Helmet Exchange"),
            ("swofty.core", "Swofty Core"),
        ],
    );
    let mut e = e;
    e.builtin = BTreeSet::from(["swofty.core".to_owned()]);
    let d = diagnose(&e).unwrap();
    assert_eq!(
        d.steps[0],
        "Turn off Helmet Exchange in your profile, then play again."
    );
}

#[test]
fn the_hang_watchdog_names_the_addon_that_kept_the_game_busy() {
    let mut log = String::new();
    for s in 0..8 {
        log.push_str(&format!(
            "2026-10-27 14:59:{:02}.807 [21888] [helmet-exchange] thumbnail requested for helmet {s}\n",
            45 + s
        ));
    }
    log.push_str("2026-10-27 14:59:58.000 [5672] [progressive] standings read\n");
    log.push_str(WATCHDOG);
    let e = with_names(
        ev(&log, &["F1_25.exe"]),
        &[
            ("giggles.helmet-exchange", "Helmet Exchange"),
            ("swofty.progressive", "Progressive Career"),
        ],
    );
    let d = diagnose(&e).unwrap();
    assert!(
        d.what.contains("Helmet Exchange kept the game busy"),
        "{}",
        d.what
    );
    assert_eq!(
        d.steps[0],
        "Turn off Helmet Exchange in your profile, then play again."
    );

    let gap = format!(
        "2026-10-27 14:59:37.896 [14804] [storage] api: swofty.progressive (progressive_cards.dll) read data/years.json -> ok\n\
             2026-10-27 14:59:53.095 [28800] [game] WARN (warn): The signal timed out\n\
             2026-10-27 15:00:06.111 [14804] [progressive] gamedb labels loaded\n{WATCHDOG}"
    );
    let e = with_names(ev(&gap, &[]), &[("swofty.progressive", "Progressive Career")]);
    assert!(
        diagnose(&e)
            .unwrap()
            .what
            .contains("Progressive Career kept the game busy")
    );

    let idle = gap.replace("14:59:37.896", "14:58:20.000");
    let e = with_names(ev(&idle, &[]), &[("swofty.progressive", "Progressive Career")]);
    assert!(!diagnose(&e).unwrap().what.contains("kept the game busy"));
}

#[test]
fn the_hang_watchdog_names_a_driver_error_and_graphics_mods() {
    let log = format!(
        "2026-10-27 14:59:36.800 [9000] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 9000, 1050 s after load, at nvwgf2umx.dll+0x93d4c2\n\
             2026-10-27 14:59:36.800 [9000] [crash]   stack:\n\
             2026-10-27 14:59:36.800 [9000] [crash]   #0  nvwgf2umx.dll+0x93d4c2\n\
             2026-10-27 14:59:36.800 [9000] [crash]   #1  sl.dlss_g.dll+0x1234\n{}",
        WATCHDOG.replace("#1 first-chance", "#2 first-chance")
    );
    let d = diagnose(&ev(&log, &["F1_25.exe"])).unwrap();
    assert_eq!(d.id, "hang_watchdog");
    assert!(
        d.what
            .contains("nvwgf2umx.dll, part of the NVIDIA graphics driver during DLSS Frame Generation"),
        "{}",
        d.what
    );
    assert_eq!(d.steps[0], FRAME_GEN_OFF);
    let d = diagnose(&ev(WATCHDOG, &["F1_25.exe", "dxgi.dll", "OptiScaler.ini"])).unwrap();
    assert!(d.what.contains("OptiScaler"), "{}", d.what);
    assert!(
        d.steps[0].contains("dxgi.dll and OptiScaler.ini"),
        "{}",
        d.steps[0]
    );
}

#[test]
fn the_hang_watchdog_on_the_loading_screen_names_the_addon_known_to_stall_it() {
    let report = "== Game state (from the black box)\n  last flow      #04fc8ffa Entering (2584.6 s before this report)\n  \
                      last screen    splash_transition (2581.5 s before this report)\n";
    let mut e = with_names(ev(WATCHDOG, &["F1_25.exe"]), &[LIVERY]);
    e.report = Some(report.to_owned());
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "hang_watchdog");
    assert!(
        d.what
            .contains("never got past Loading... after Press any button, which BP Ultimate Livery"),
        "{}",
        d.what
    );
    assert_eq!(
        d.steps[0],
        "Turn off BP Ultimate Livery in your profile, then play again."
    );
    e.report = Some(report.replace("splash_transition", "fe_home"));
    e.perf = Some(perf(SPLASH, 408));
    assert!(!diagnose(&e).unwrap().what.contains("BP Ultimate Livery"));
}

const FSR_SWAPCHAIN: &str = "\
2026-10-27 14:42:35.713 [ 7060] [d3d12] swapchain 00000001089A0490 created through CreateSwapChainForHwnd on queue 0000000137195D10 (type 0, 1920x1080, format 28, 3 buffer(s)); created by sl.interposer.dll <- amd_fidelityfx_dx12.dll <- F1_25.exe <- KERNEL32.DLL <- ntdll.dll; frame generation: amd_fidelityfx_dx12.dll
2026-10-27 14:42:36.092 [ 7060] [overlay] the game's hardware settings (hardware_settings_config.xml) have frame generation on (frame_gen mode 3, multi_frame_gen 0)
";
const NVIDIA_CARD: &str = "2026-10-27 14:42:25.630 [27080] [system] gpu 0: NVIDIA GeForce GTX 1660 SUPER (vendor 0x10de device 0x21c4), driver 32.0.16.2147, dedicated VRAM 5966 MiB\n";
const AMD_CARD: &str = "2026-10-27 14:42:25.630 [27080] [system] gpu 0: AMD Radeon RX 9060 XT (vendor 0x1002 device 0x7590), driver 32.0.32031.5009, dedicated VRAM 8093 MiB\n";
const SHORT: &str = "2026-10-27 14:59:47.605 [27080] [perf] last 61 s: memory: RAM 13869/16226 MiB used, commit 33931/35724 MiB used; game working set 935 MiB, private 13096 MiB; VRAM gpu 0 4890/4782 MiB local used/budget, 862/7451 MiB shared\n";
const PLENTY: &str = "2026-10-27 14:59:47.605 [27080] [perf] last 61 s: memory: RAM 13869/32226 MiB used, commit 23931/65724 MiB used; game working set 5935 MiB, private 13096 MiB; VRAM gpu 0 4890/9782 MiB local used/budget, 862/7451 MiB shared\n";

const FSR_WAIT: &str = "\
      #0 ntdll.dll+0x8b2af .text fn +0x8b230+0x7f
      #1 amd_fidelityfx_dx12.dll+0x2398e .text fn +0x23880+0x10e
      #2 amd_fidelityfx_dx12.dll+0x1eb6b .text fn +0x1e7a0+0x3cb
      #3 F1_25.exe+0x39f725c .tls$ fn base+0x39f6720+0xb3c
";
const JOB_WAIT: &str = "\
      #0 ntdll.dll+0x162a84 .text ZwWaitForSingleObject+0x14
      #1 KERNELBASE.dll+0x3c5af .text WaitForSingleObjectEx+0xaf
      #2 F1_25.exe+0x391f001 .tls$ fn base+0x391ef80+0x81
";

fn threads(main: &str, other: &str) -> String {
    format!(
        "== Threads\n  thread 7060, priority 8\n{main}  thread 3376, priority 8 (the reporting thread, see the stack above)\n  \
         thread 9000, priority 8\n{other}  3 thread(s)\n\n== loader.log (last 200 lines)\n"
    )
}

fn frozen(card: &str, memory: &str, main: &str, other: &str) -> Evidence {
    let mut e = ev(
        &format!("{card}{FSR_SWAPCHAIN}{memory}{WATCHDOG}"),
        &["F1_25.exe"],
    );
    e.report = Some(threads(main, other));
    e
}

#[test]
fn the_hang_watchdog_names_a_freeze_in_fsr_frame_generation() {
    let d = diagnose(&frozen(NVIDIA_CARD, SHORT, FSR_WAIT, JOB_WAIT)).unwrap();
    assert_eq!(d.id, "hang_frame_generation");
    assert_eq!(d.title, "F1 25 froze in frame generation and closed itself");
    assert!(!d.what.contains("AMD graphics cards"), "{}", d.what);
    assert_eq!(
        d.steps,
        [
            "Turn Frame Generation off in F1 25's graphics settings, then restart F1 25.",
            "Set Texture Quality one step lower in F1 25's graphics settings.",
            "Close other programs while you play.",
        ]
    );

    let d = diagnose(&frozen(NVIDIA_CARD, PLENTY, FSR_WAIT, JOB_WAIT)).unwrap();
    assert_eq!(d.steps.len(), 1, "{:?}", d.steps);
    assert!(!d.what.contains("memory"), "{}", d.what);
    let d = diagnose(&frozen(NVIDIA_CARD, "", FSR_WAIT, JOB_WAIT)).unwrap();
    assert_eq!(d.steps.len(), 1, "{:?}", d.steps);
}

#[test]
fn a_freeze_in_fsr_frame_generation_promises_nothing_on_an_amd_card() {
    let mut e = frozen(AMD_CARD, PLENTY, FSR_WAIT, JOB_WAIT);
    let d = diagnose(&e).unwrap();
    assert!(d.what.contains("may not stop the freeze"), "{}", d.what);
    assert!(
        d.steps[0].starts_with("Turn Frame Generation off"),
        "{:?}",
        d.steps
    );

    e.loader = e.loader.replace(
        "have frame generation on (frame_gen mode 3",
        "have frame generation off (frame_gen mode 0",
    );
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "hang_frame_generation");
    assert!(!d.text().contains("Turn Frame Generation off"), "{}", d.text());
    assert!(d.steps.iter().any(|s| s.contains("Send Logs")), "{:?}", d.steps);
}

#[test]
fn a_freeze_elsewhere_does_not_blame_frame_generation() {
    let generic = |e: &Evidence| {
        let d = diagnose(e).unwrap();
        assert_eq!(d.id, "hang_watchdog");
        assert!(
            !d.text().to_lowercase().contains("frame generation"),
            "{}",
            d.text()
        );
    };
    generic(&frozen(NVIDIA_CARD, SHORT, JOB_WAIT, FSR_WAIT));
    generic(&frozen(NVIDIA_CARD, SHORT, "", FSR_WAIT));
    let mut e = frozen(NVIDIA_CARD, SHORT, FSR_WAIT, JOB_WAIT);
    e.report = None;
    generic(&e);
}

#[test]
fn another_crash_during_fsr_frame_generation_is_not_a_freeze_in_it() {
    let mut e = frozen(NVIDIA_CARD, SHORT, FSR_WAIT, JOB_WAIT);
    e.loader = format!("{NVIDIA_CARD}{FSR_SWAPCHAIN}{SHORT}{}", crash_in("F1_25.exe"));
    assert!(diagnose(&e).is_none_or(|d| d.id != "hang_frame_generation" && d.id != "hang_watchdog"));
}

#[test]
fn a_freeze_in_fsr_frame_generation_keeps_the_driver_steps_after_a_driver_error() {
    let driver_error = "\
2026-10-27 14:59:36.800 [9000] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 9000, 1050 s after load, at nvwgf2umx.dll+0x93d4c2
2026-10-27 14:59:36.800 [9000] [crash]   stack:
2026-10-27 14:59:36.800 [9000] [crash]   #0  nvwgf2umx.dll+0x93d4c2
";
    let steps = |memory: &str| {
        let mut e = frozen(NVIDIA_CARD, memory, FSR_WAIT, JOB_WAIT);
        e.loader = format!(
            "{NVIDIA_CARD}{FSR_SWAPCHAIN}{driver_error}{memory}{}",
            WATCHDOG.replace("#1 first-chance", "#2 first-chance")
        );
        let d = diagnose(&e).unwrap();
        assert_eq!(d.id, "hang_frame_generation");
        assert!(
            d.what
                .contains("nvwgf2umx.dll, part of the NVIDIA graphics driver"),
            "{}",
            d.what
        );
        assert!(
            d.steps[0].starts_with("Turn Frame Generation off"),
            "{:?}",
            d.steps
        );
        assert!(!d.steps.iter().any(|s| s == FRAME_GEN_OFF), "{:?}", d.steps);
        assert!(
            d.steps
                .iter()
                .any(|s| s.starts_with("Update your graphics driver")),
            "{:?}",
            d.steps
        );
        d.steps
    };
    for memory in [SHORT, PLENTY] {
        let steps = steps(memory);
        assert_eq!(
            steps.iter().filter(|s| s.contains("Texture Quality")).count(),
            1,
            "{steps:?}"
        );
    }
    let d = diagnose(&frozen(NVIDIA_CARD, SHORT, FSR_WAIT, JOB_WAIT)).unwrap();
    assert!(!d.text().contains("graphics driver"), "{}", d.text());
}

#[test]
fn the_amd_note_follows_the_card_the_game_renders_on() {
    let both = format!("{NVIDIA_CARD}{}", AMD_CARD.replace("gpu 0:", "gpu 1:"));
    let on = |gpu: u32| {
        format!(
            "2026-10-27 14:59:47.605 [27080] [perf] last 61 s: gpu {gpu}: core 810-1845 MHz (max 2100), memory 7201 MHz\n{PLENTY}"
        )
    };
    let noted = |cards: &str, memory: &str| {
        diagnose(&frozen(cards, memory, FSR_WAIT, JOB_WAIT))
            .unwrap()
            .what
            .contains("On AMD graphics cards")
    };
    assert!(!noted(&both, &on(0)));
    assert!(noted(&both, &on(1)));
    assert!(!noted(&both, PLENTY));
    assert!(noted(AMD_CARD, PLENTY));
}

const SMOOTH_MOTION_WAIT: &str = "\
      #0 ntdll.dll+0x16a064 .text fn +0x16a050+0x14
      #1 ntdll.dll+0x618ee .text fn +0x61710+0x1de
      #2 KERNELBASE.dll+0x1ae38 .text fn +0x1ae00+0x38
      #3 NvPresent64.dll+0x1431f9 .text fn +0x1431e0+0x19
";
const PACER_STOPPED: &str = "  thread 27024, priority 15 \"nvp.pacer_0\"
      #0 win32u.dll+0x1da4 .text fn +0x1d90+0x14
      #1 USER32.dll+0x47511 .text fn +0x474bc+0x55
      #2 dxgi.dll+0x366ad .text fn +0x3628c+0x421
";
const PACER_IDLE: &str = "  thread 27024, priority 15 \"nvp.pacer_0\"
      #0 ntdll.dll+0x16a064 .text fn +0x16a050+0x14
      #1 NvPresent64.dll+0x1431f9 .text fn +0x1431e0+0x19
";

fn frozen_with_pacer(main: &str, pacer: &str) -> Evidence {
    let mut e = ev(&format!("{NVIDIA_CARD}{PLENTY}{WATCHDOG}"), &["F1_25.exe"]);
    e.report = Some(threads(main, JOB_WAIT).replace("  thread 9000", &format!("{pacer}  thread 9000")));
    e
}

#[test]
fn the_hang_watchdog_names_a_freeze_with_smooth_motion() {
    let d = diagnose(&frozen_with_pacer(SMOOTH_MOTION_WAIT, PACER_STOPPED)).unwrap();
    assert_eq!(d.id, "hang_smooth_motion");
    assert!(d.title.contains("probably"), "{}", d.title);
    assert!(d.steps[0].starts_with("Turn off Smooth Motion"), "{:?}", d.steps);
}

#[test]
fn smooth_motion_in_the_process_alone_is_not_the_freeze() {
    for (main, pacer) in [
        (SMOOTH_MOTION_WAIT, PACER_IDLE),
        (SMOOTH_MOTION_WAIT, ""),
        (JOB_WAIT, PACER_STOPPED),
        (JOB_WAIT, PACER_IDLE),
    ] {
        let d = diagnose(&frozen_with_pacer(main, pacer)).unwrap();
        assert_eq!(d.id, "hang_watchdog", "{main}{pacer}");
    }
}

fn with_frame_generation_freeze(mut e: Evidence) -> Evidence {
    e.loader = format!("{}{}", e.loader, super::graphics::FG_ON);
    e.stall = Some(super::graphics::FENCE_STALL.to_owned());
    e
}

#[test]
fn a_freeze_in_fsr_frame_generation_keeps_its_own_notice() {
    let e = with_frame_generation_freeze(frozen(NVIDIA_CARD, SHORT, FSR_WAIT, JOB_WAIT));
    assert_eq!(diagnose(&e).unwrap().id, "hang_frame_generation");
}

#[test]
fn a_freeze_with_smooth_motion_keeps_its_own_notice() {
    let e = with_frame_generation_freeze(frozen_with_pacer(SMOOTH_MOTION_WAIT, PACER_STOPPED));
    assert_eq!(diagnose(&e).unwrap().id, "hang_smooth_motion");
}
