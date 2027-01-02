use super::*;

#[test]
fn a_removed_gpu_is_the_driver() {
    let d = diagnose(&ev(GPU, &["F1_25.exe", "sl.common.dll"])).unwrap();
    assert_eq!(d.id, "gpu_removed");
    assert!(d.what.contains("not from Swofty's code"), "{}", d.what);
    assert!(d.steps[0].starts_with("Update your graphics driver"));
}

#[test]
fn a_removed_gpu_with_graphics_mods_names_them_first() {
    let d = diagnose(&ev(
        GPU,
        &["F1_25.exe", "dxgi.dll", "ReShade.ini", "dlss5-feed.addon64"],
    ))
    .unwrap();
    assert_eq!(d.id, "gpu_removed");
    assert!(d.what.contains("ReShade"), "{}", d.what);
    assert!(
        d.steps[0].contains("dxgi.dll, ReShade.ini and dlss5-feed.addon64"),
        "{}",
        d.steps[0]
    );
}

/// A report's session: the overlay drew on the main menu only, the game aborted in its own
/// resource creation half a minute later, and Present had returned 0.
const GPU_LONG_AFTER_OVERLAY: &str = "\
2026-11-14 10:35:11.303 [12808] [overlay] at start the game's hardware settings (C:\\Users\\id\\Documents\\My Games\\F1 25\\hardwaresettings\\hardware_settings_config.xml) have frame generation on (frame_gen mode 1, multi_frame_gen 3); drawing before frame generation is on
2026-11-14 10:35:23.897 [12808] [overlay] api: alexs.silly-season on_paint -> ok (token 1)
2026-11-14 10:35:23.917 [12808] [overlay] api: kizi.ai-tweaks on_paint -> ok (token 2)
2026-11-14 10:35:38.567 [12808] [overlay] the game's hardware settings (C:\\Users\\id\\Documents\\My Games\\F1 25\\hardwaresettings\\hardware_settings_config.xml) have frame generation on (frame_gen mode 1, multi_frame_gen 3)
2026-11-14 10:37:02.225 [17276] [overlay] first overlay frame submitted: 2820 vertices
2026-11-14 10:37:38.712 [12808] [overlay] last 60 s: 281 frame(s) drawn, 0 skipped while the GPU still held the slot; GPU 0.031 ms per drawn frame (278 timed)
2026-11-14 10:38:11.319 [17276] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 17276, 183 s after load, at F1_25.exe+0x39182a4 .xtls Ne_FatalAbort+0x4
2026-11-14 10:38:11.319 [17276] [crash]   writing 0x1
2026-11-14 10:38:11.319 [17276] [crash]   rsi=00000001c3603440 rdi=00000000887a0005 rbp=00000000887a0006 rsp=000000007d08f470
2026-11-14 10:38:11.320 [17276] [crash]   stack:
2026-11-14 10:38:11.320 [17276] [crash]   #0  F1_25.exe+0x39182a4 .xtls Ne_FatalAbort+0x4
2026-11-14 10:38:11.320 [17276] [crash]   #1  F1_25.exe+0x39b8802 .xtls Render_Check_GfxResult+0x2f2
2026-11-14 10:38:11.320 [17276] [crash]   #2  F1_25.exe+0x39b84b5 .xtls Render_Gfx2_PlacedResourceForward_C+0x25
2026-11-14 10:38:11.320 [17276] [crash]   #3  F1_25.exe+0x39b9c46 .xtls Render_Gfx2Heap_BumpAllocPlacedResource+0x1b6
2026-11-14 10:38:11.320 [17276] [overlay] the GPU was removed (present 0x00000000, reason 0x887a0006) more than 10 s after the overlay last drew; the overlay stops drawing
2026-11-14 10:38:13.897 [17276] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at F1_25.exe+0x39182a4 .xtls Ne_FatalAbort+0x4 reached the top-level filter; passing it to the game's filter
";

/// A report's session: the device went 0.1 s after an overlay frame at a session's start, found
/// by the game's own resource creation and not by a Present.
const GPU_JUST_AFTER_OVERLAY: &str = "\
2026-11-14 11:10:28.332 [ 4324] [overlay] api: kizi.ai-tweaks on_paint -> ok (token 1)
2026-11-14 11:10:28.337 [ 4324] [overlay] api: dromodf.skip-cutscenes on_paint -> ok (token 2)
2026-11-14 11:10:28.372 [ 4324] [overlay] api: alexs.silly-season on_paint -> ok (token 3)
2026-11-14 11:10:35.253 [ 4324] [overlay] drawing on swapchain 000000007A32A040 with the direct queue 000000007BA5D780 from CreateSwapChainForHwnd (2560x1440, format 28, 3 buffer(s), created by sl.interposer.dll <- amd_fidelityfx_dx12.dll <- F1_25.exe <- KERNEL32.DLL <- ntdll.dll)
2026-11-14 11:23:28.091 [ 4324] [overlay] first overlay frame submitted: 3330 vertices
2026-11-14 11:24:34.769 [ 4324] [overlay] last 60 s: 227 frame(s) drawn, 0 skipped while the GPU still held the slot; GPU 0.038 ms per drawn frame (227 timed)
2026-11-14 11:25:46.381 [ 4324] [overlay] the GPU was removed (present 0x00000000, reason 0x887a0006) 0.1 s after the overlay last drew (swapchain by sl.interposer.dll <- amd_fidelityfx_dx12.dll <- F1_25.exe <- KERNEL32.DLL <- ntdll.dll); the overlay stops drawing
2026-11-14 11:25:46.384 [ 4324] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 4324, 949 s after load, at F1_25.exe+0x39182a4 .xtls Ne_FatalAbort+0x4
2026-11-14 11:25:46.384 [ 4324] [crash]   rsi=00000001c3603440 rdi=00000000887a0005 rbp=00000000887a0006 rsp=000000000015bdf0
2026-11-14 11:25:46.384 [ 4324] [crash]   stack:
2026-11-14 11:25:46.384 [ 4324] [crash]   #0  F1_25.exe+0x39182a4 .xtls Ne_FatalAbort+0x4
";

fn overlay_addons(log: &str) -> Evidence {
    with_names(
        ev(log, &["F1_25.exe"]),
        &[
            ("alexs.silly-season", "Silly Season"),
            ("kizi.ai-tweaks", "Contact Physics"),
            ("dromodf.skip-cutscenes", "Skip Cutscenes"),
        ],
    )
}

#[test]
fn a_gpu_removed_long_after_the_overlay_drew_is_not_the_overlay() {
    let d = diagnose(&overlay_addons(GPU_LONG_AFTER_OVERLAY)).unwrap();
    assert_eq!(d.id, "gpu_removed");
    assert_eq!(d.title, "Your graphics driver stopped responding");
    assert!(d.what.contains("Frame generation was on"), "{}", d.what);
    assert_eq!(d.steps[0], FRAME_GEN_OFF);
    let all = format!("{} {} {}", d.title, d.what, d.steps.join(" "));
    for word in ["overlay", "Silly Season", "Contact Physics"] {
        assert!(!all.contains(word), "{word}: {all}");
    }
}

#[test]
fn a_gpu_removed_before_the_overlay_drew_is_not_the_overlay() {
    let log = GPU_LONG_AFTER_OVERLAY.replace(
        "more than 10 s after the overlay last drew",
        "and the overlay had not drawn",
    );
    assert!(log.contains("and the overlay had not drawn"));
    assert_eq!(diagnose(&overlay_addons(&log)).unwrap().id, "gpu_removed");
    let unknown =
        GPU_LONG_AFTER_OVERLAY.replace("more than 10 s after the overlay last drew", "at some point");
    assert_eq!(diagnose(&overlay_addons(&unknown)).unwrap().id, "gpu_removed");
}

#[test]
fn a_gpu_the_game_found_removed_just_after_an_overlay_frame_is_the_driver() {
    let d = diagnose(&overlay_addons(GPU_JUST_AFTER_OVERLAY)).unwrap();
    assert_eq!(d.id, "gpu_removed");
    assert_eq!(d.title, "Your graphics driver stopped responding");
    assert!(!d.what.contains("overlay"), "{}", d.what);
    assert!(
        d.steps[0].starts_with("Update your graphics driver"),
        "{:?}",
        d.steps
    );
    let named: Vec<&String> = d.steps.iter().filter(|s| s.contains("Silly Season")).collect();
    assert_eq!(
        named,
        [
            "If it keeps happening, turn off Contact Physics, Skip Cutscenes and Silly Season in your profile \
                 for one session."
        ]
    );
    assert_eq!(d.steps.last(), Some(named[0]));
}

#[test]
fn a_present_that_returned_the_removal_just_after_an_overlay_frame_names_the_addons() {
    let log = GPU_JUST_AFTER_OVERLAY.replace("present 0x00000000", "present 0x887a0005");
    let d = diagnose(&overlay_addons(&log)).unwrap();
    assert_eq!(d.id, "gpu_removed_overlay");
    assert_eq!(
        d.steps[0],
        "Turn off Contact Physics, Skip Cutscenes and Silly Season in your profile, then play again."
    );
}

#[test]
fn a_removed_gpu_after_the_overlay_drew_names_the_addons() {
    let log = format!(
        "{GPU}2026-10-24 02:52:26.000 [1] [overlay] api: kizi.pitlane on_paint -> ok\n\
             2026-10-24 02:52:26.000 [1] [overlay] renderer up: d3d12 swapchain 1920x1080\n\
             2026-10-24 02:52:26.500 [1] [overlay] the GPU was removed (present 0x887a0005, reason 0x887a0006) 4.8 s after the overlay last drew; the overlay stops drawing\n"
    );
    let mut e = ev(&log, &[]);
    e.names.insert("kizi.pitlane".into(), "Manual Pit Lane".into());
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "gpu_removed_overlay");
    assert_eq!(
        d.steps[0],
        "Turn off Manual Pit Lane in your profile, then play again."
    );
}

#[test]
fn graphics_mods_before_the_window_are_named() {
    let d = diagnose(&ev(
        &crash_in("OptiPatcher.asi").replace("F1_25.exe+0x1234", "dxgi.dll+0x1234"),
        &[
            "F1_25.exe",
            "OptiScaler.ini",
            "nvngx.dll",
            "dxgi.dll",
            "OptiPatcher.asi",
        ],
    ))
    .unwrap();
    assert_eq!(d.id, "graphics_mods");
    assert!(d.title.starts_with("an ASI loader"), "{}", d.title);
    assert!(d.what.contains("before its window opened"), "{}", d.what);
    assert!(d.steps[0].contains("move OptiPatcher.asi out"), "{}", d.steps[0]);
}

#[test]
fn graphics_mods_play_no_part_in_a_game_code_crash_after_the_window() {
    let log = format!(
        "2026-10-26 14:00:00.000 [1] trigger: main window visible\n{}",
        crash_in("F1_25.exe")
    );
    assert_eq!(
        diagnose(&ev(&log, &["F1_25.exe", "dxgi.dll", "ReShade.ini"])),
        None
    );
}

/// A report's session on EA 1.0.145: F1 25 aborted in its startup sequence 0.9 s after the core loaded,
/// before its window and before it made a graphics device; the core's own probe device came after.
pub(super) const BOOT_ABORT: &str = "\
2026-11-23 00:16:08.009 [29700] trigger: KERNEL32!CreateMutexW from 0000000140178df7 (.arch) name 'Codemasters F1 25' on thread 29700, 2547 ms after attach; loading addons now (early stage)
2026-11-23 00:16:08.015 [29700] trigger armed: game IAT slot USER32!RegisterClassExW at 0000000145e4fb60 (was 00007ffd0b9dc670), in the import table the exe filled at load
2026-11-23 00:16:08.888 [29700] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 29700, 0 s after load, at F1_25.exe+0x39078c4 .arch fn base+0x39078c0+0x4
2026-11-23 00:16:08.888 [29700] [crash]   writing 0x1
2026-11-23 00:16:08.889 [29700] [crash]   stack:
2026-11-23 00:16:08.889 [29700] [crash]   #0  F1_25.exe+0x39078c4 .arch fn base+0x39078c0+0x4
2026-11-23 00:16:08.889 [29700] [crash]   #1  F1_25.exe+0x43b71d4 .arch fn base+0x43b7050+0x184
2026-11-23 00:16:08.889 [29700] [crash]   #2  F1_25.exe+0x43d8023 .arch fn base+0x43d8000+0x23
2026-11-23 00:16:08.889 [29700] [crash]   #3  F1_25.exe+0x179883 .arch fn base+0x178870+0x1013
2026-11-23 00:16:08.890 [29700] [crash]   #4  F1_25.exe+0x15c2521c .xtls fn base+0x15c25110+0x10c
2026-11-23 00:16:08.890 [29700] [crash]   #5  Activation64.dll+0x11a97
2026-11-23 00:16:08.891 [38404] [crash] writing a crash report: the game aborted itself (Ne_FatalAbort writes 0xDEADDEAD to address 1) at F1_25.exe+0x39078c4 .arch fn base+0x39078c0+0x4
2026-11-23 00:16:09.360 [29700] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at F1_25.exe+0x39078c4 .arch fn base+0x39078c0+0x4 reached the top-level filter; passing it to the game's filter
2026-11-23 00:16:11.256 [32300] [perf] step 2461.0 ms: d3d12 probe device made
2026-11-23 00:16:11.545 [32164] [d3d12] CreateDXGIFactory1 from the core's own code (thread 32164) while the D3D12 arm runs: waited for the arm, 2753 ms
";

/// The game folder of that report, with ReShade in it.
pub(super) const RESHADE_FOLDER: &[&str] = &[
    "F1_25.exe",
    "game.dat",
    "dxgi.dll",
    "ReShade.ini",
    "reshade-shaders",
];

#[test]
fn reshade_plays_no_part_in_an_abort_before_the_game_made_its_graphics() {
    assert_eq!(diagnose(&ev(BOOT_ABORT, RESHADE_FOLDER)), None);
    let device_first = BOOT_ABORT.replacen(
        "2026-11-23 00:16:08.888",
        "2026-11-23 00:16:08.500 [29700] [d3d12] the first D3D12CreateDevice from outside the D3D12 arm, from sl.interposer.dll (thread 29700): the arm had finished, 0.0 ms waited, 203.6 ms in the call (0x00000000)\n2026-11-23 00:16:08.888",
        1,
    );
    let d = diagnose(&ev(&device_first, RESHADE_FOLDER)).unwrap();
    assert_eq!(d.id, "graphics_mods_installed");
    assert_eq!(
        d.title,
        "F1 25 crashed while setting up its graphics, with ReShade installed"
    );
    let device_after = format!(
        "{BOOT_ABORT}2026-11-23 00:16:12.000 [29700] [d3d12] the first CreateDXGIFactory from outside the D3D12 arm, from sl.common.dll (thread 29700): waited for the arm, 314.6 ms waited, 1.5 ms in the call (0x00000000)\n"
    );
    assert_eq!(diagnose(&ev(&device_after, RESHADE_FOLDER)), None);
    let core_beside = BOOT_ABORT.replacen(
        "2026-11-23 00:16:08.888",
        "2026-11-23 00:16:08.300 [27628] [d3d12] CreateDXGIFactory1 from swofty_core.dll (thread 27628) while the D3D12 arm runs: passed: the core's own call\n2026-11-23 00:16:08.888",
        1,
    );
    assert_eq!(diagnose(&ev(&core_beside, RESHADE_FOLDER)), None);
    let core_crashed = BOOT_ABORT.replacen(
        "2026-11-23 00:16:08.888",
        "2026-11-23 00:16:08.300 [29700] [perf] step 1756.3 ms: d3d12 probe device made\n2026-11-23 00:16:08.888",
        1,
    );
    assert_eq!(
        diagnose(&ev(&core_crashed, RESHADE_FOLDER)).map(|d| d.id),
        Some("graphics_mods_installed")
    );
    let arm_announced = BOOT_ABORT.replacen(
        "2026-11-23 00:16:08.888",
        "2026-11-23 00:16:08.787 [29700] [d3d12] the D3D12 arm runs on a worker; the game's D3D12CreateDevice and CreateDXGIFactory calls wait for it (SWOFTY_ARM_SYNC=1 runs it in the stage)\n2026-11-23 00:16:08.888",
        1,
    );
    assert_eq!(diagnose(&ev(&arm_announced, RESHADE_FOLDER)), None);
    let in_reshade = BOOT_ABORT.replace("F1_25.exe+0x39078c4", "dxgi.dll+0x39078c4");
    assert_eq!(
        diagnose(&ev(&in_reshade, RESHADE_FOLDER)).map(|d| d.id),
        Some("graphics_mods_installed"),
        "dxgi.dll alone doesn't say whose it is"
    );
}

const REPLAY_LOADER: &str = "\
2026-11-12 17:57:27.502 [ 5736] stage: window (USER32!RegisterClassExW from 00000001439f00a0 (.xtls)), addons were loaded at the early stage
2026-11-12 18:23:14.352 [12208] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 12208, 1558 s after load, at F1_25.exe+0x1fbd2c .xtls fn base+0x1fbd00+0x2c
2026-11-12 18:23:14.352 [12208] [crash]   reading 0xffffffffffffffff
2026-11-12 18:23:14.352 [12208] [crash]   rax=40000003c3bc3180 rbx=0000000000000000 rcx=00000003c3bc31e8 rdx=00000000693af410
2026-11-12 18:23:14.353 [12208] [crash]   stack:
2026-11-12 18:23:14.353 [12208] [crash]   #0  F1_25.exe+0x1fbd2c .xtls fn base+0x1fbd00+0x2c
2026-11-12 18:23:14.353 [12208] [crash]   #1  F1_25.exe+0x3b8250 .xtls Game_Garage_ClearOverlayAllModels+0xd0
2026-11-12 18:23:14.353 [12208] [crash]   #2  F1_25.exe+0x3b80ac .xtls Car_PitStop_ApplyTyreAndWingVisuals+0x8ec
2026-11-12 18:23:14.353 [12208] [crash]   #3  F1_25.exe+0x3b7579 .xtls Car_Tyres_ApplyStateToCarPair+0x69
2026-11-12 18:23:14.353 [12208] [crash]   #4  F1_25.exe+0x7e3c9b4 .data1 fn base+0x7e3c870+0x144
2026-11-12 18:23:14.353 [12208] [crash]   #5  F1_25.exe+0x45ceeee .xtls Ne_ReplayRecordable_ReadFrom+0x151e
2026-11-12 18:23:14.353 [12208] [crash]   #6  F1_25.exe+0x45d3aee .xtls Game_ReplayStream_InterpolateBackwards+0x4ae
2026-11-12 18:23:14.353 [12208] [crash]   #7  F1_25.exe+0x45d71e4 .xtls Game_ReplaySystem_TargetTime+0x504
2026-11-12 18:23:14.353 [12208] [crash]   #8  F1_25.exe+0x45d6c56 .xtls Game_ReplaySystem_UpdateFromModule+0xc16
2026-11-12 18:23:14.353 [12208] [crash]   #9  F1_25.exe+0x2a37f0 .xtls fn base+0x2a37e0+0x10
2026-11-12 18:23:14.353 [12208] [crash]   #10 F1_25.exe+0x3ac0c33 .xtls Ne_JobQueue_TryAcquireJob+0x483
2026-11-12 18:23:14.353 [12208] [crash]   #11 F1_25.exe+0x3ac4fb3 .xtls fn base+0x3ac4a50+0x563
2026-11-12 18:23:14.353 [12208] [crash]   #12 F1_25.exe+0x391e16a .xtls fn base+0x391def0+0x27a
2026-11-12 18:23:14.353 [12208] [crash]   #13 KERNEL32.DLL+0x17374
2026-11-12 18:23:14.353 [12208] [crash]   #14 ntdll.dll+0x4cc91
2026-11-12 18:23:14.353 [12208] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at F1_25.exe+0x1fbd2c .xtls fn base+0x1fbd00+0x2c reached the top-level filter; passing it to the game's filter
";

const REPLAY_REPORT: &str = "\
Swofty crash report

reason       unhandled ACCESS_VIOLATION (0xc0000005) reading 0xffffffffffffffff at F1_25.exe+0x1fbd2c .xtls fn base+0x1fbd00+0x2c
runtime      Windows

== Exception
  ACCESS_VIOLATION (0xc0000005), flags 0x0, at F1_25.exe+0x1fbd2c .xtls fn base+0x1fbd00+0x2c

== Stack (unwound with the modules' exception data)
  #0  00000001401fbd2c rsp=00000000693af350  F1_25.exe+0x1fbd2c .xtls fn base+0x1fbd00+0x2c
  #1  00000001403b8250 rsp=00000000693af3e0  F1_25.exe+0x3b8250 .xtls Game_Garage_ClearOverlayAllModels+0xd0
  #2  00000001403b80ac rsp=00000000693af460  F1_25.exe+0x3b80ac .xtls Car_PitStop_ApplyTyreAndWingVisuals+0x8ec
  #3  00000001403b7579 rsp=00000000693af5f0  F1_25.exe+0x3b7579 .xtls Car_Tyres_ApplyStateToCarPair+0x69
  #4  0000000147e3c9b4 rsp=00000000693af640  F1_25.exe+0x7e3c9b4 .data1 fn base+0x7e3c870+0x144
  #5  00000001445ceeee rsp=00000000693af700  F1_25.exe+0x45ceeee .xtls Ne_ReplayRecordable_ReadFrom+0x151e
  #6  00000001445d3aee rsp=00000000693af870  F1_25.exe+0x45d3aee .xtls Game_ReplayStream_InterpolateBackwards+0x4ae
  #7  00000001445d71e4 rsp=00000000693af950  F1_25.exe+0x45d71e4 .xtls Game_ReplaySystem_TargetTime+0x504
  #8  00000001445d6c56 rsp=00000000693afa80  F1_25.exe+0x45d6c56 .xtls Game_ReplaySystem_UpdateFromModule+0xc16

== Return addresses found on the stack (rsp to +0x8000)
  rsp+0x88    00000001403b8250  F1_25.exe+0x3b8250 .xtls Game_Garage_ClearOverlayAllModels+0xd0
  rsp+0x3a8   00000001445ceeee  F1_25.exe+0x45ceeee .xtls Ne_ReplayRecordable_ReadFrom+0x151e
  rsp+0x3b8   00007ff8d501b6ae  KERNELBASE.dll+0x1b6ae .text fn +0x1b620+0x8e
  rsp+0x518   00000001445d3aee  F1_25.exe+0x45d3aee .xtls Game_ReplayStream_InterpolateBackwards+0x4ae
  rsp+0x528   00007ff87ef46586  d3d12.dll+0x6586 .text fn +0x64f0+0x96
  rsp+0x5f8   00000001445d71e4  F1_25.exe+0x45d71e4 .xtls Game_ReplaySystem_TargetTime+0x504
";

#[test]
fn a_graphics_module_only_in_the_stack_scan_does_not_blame_graphics_mods() {
    let mut e = ev(REPLAY_LOADER, &["F1_25.exe", "DINPUT8.dll"]);
    e.report = Some(REPLAY_REPORT.to_owned());
    assert!(diagnose(&e).is_none_or(|d| !d.id.starts_with("graphics_mods")));
    let mut through_d3d12 = ev(
        &REPLAY_LOADER.replace(
            "#3  F1_25.exe+0x3b7579 .xtls Car_Tyres_ApplyStateToCarPair+0x69",
            "#3  d3d12.dll+0x6586",
        ),
        &["F1_25.exe", "DINPUT8.dll"],
    );
    through_d3d12.report = Some(REPLAY_REPORT.to_owned());
    let d = diagnose(&through_d3d12).expect("d3d12.dll is among the near frames");
    assert_eq!(d.id, "graphics_mods_installed");
    assert_eq!(
        d.title,
        "F1 25 crashed while drawing, with an ASI loader installed"
    );
}

#[test]
fn a_stale_driver_return_does_not_blame_optiscaler_for_a_core_crash() {
    let loader = "\
2026-11-12 10:26:30.000 [11396] stage: window (USER32!RegisterClassExW from 00000001439f00a0 (.xtls)), addons were loaded at the early stage
2026-11-12 10:27:57.733 [11396] [crash] unhandled exception (0xc0000028) at ntdll.dll+0x1d3df reached the top-level filter; passing it to the game's filter
";
    let report = "\
== Exception
  exception (0xc0000028), flags 0x81, at ntdll.dll+0x1d3df .text fn +0x1d390+0x4f

== Stack (unwound with the modules' exception data)
  #0  00007ffa1a2ed3df rsp=0000000067ffd1f0  ntdll.dll+0x1d3df .text fn +0x1d390+0x4f
  #1  00007ffa1a2edaee rsp=0000000067ffd790  ntdll.dll+0x1daee .text fn +0x1da30+0xbe
  #2  00007ffa17731da2 rsp=0000000067ffdec0  ucrtbase.dll+0xb1da2 .text fn +0xb1c80+0x122
  #3  00007ffa1a43ab3f rsp=0000000067ffdf30  ntdll.dll+0x16ab3f .text fn +0x16ab30+0xf
  #4  00007ffa1a396985 rsp=0000000067ffdf60  ntdll.dll+0xc6985 .text fn +0xc6390+0x5f5
  #5  00007ffa1a43a47e rsp=0000000067ffe6c0  ntdll.dll+0x16a47e .text fn +0x16a450+0x2e
  #6  00007ff92fecfda9 rsp=0000000067ffee78  swofty_core.dll+0x64fda9 .text
  #7  3f80000000000007 rsp=0000000067ffee80  0x3f80000000000007 (no module)

== Return addresses found on the stack (rsp to +0x8000)
  rsp+0x8     00007ff9fed046d3  nvwgf2umx.dll+0x4846d3 .text fn +0x483ce0+0x9f3
  rsp+0x30    00007ffa1a2ed3df  ntdll.dll+0x1d3df .text fn +0x1d390+0x4f
  rsp+0x908   00007ff9a057f54b  D3D12Core.dll+0x3f54b .text fn +0x3f1f0+0x35b
";
    let mut e = ev(loader, &["F1_25.exe", "OptiScaler.ini", "nvngx.dll"]);
    e.report = Some(report.to_owned());
    assert!(diagnose(&e).is_none_or(|d| d.id != "graphics_mods"));
}

#[test]
fn a_crash_in_a_graphics_driver_names_the_vendor() {
    let d = diagnose(&ev(&crash_in("amdxc64.dll"), &["F1_25.exe"])).unwrap();
    assert_eq!(d.id, "graphics_driver");
    assert_eq!(d.title, "F1 25 crashed inside your AMD graphics driver");
    let mut e = ev(
        &crash_in("amdxc64.dll"),
        &["F1_25.exe", "amdxc64.dll", "OptiScaler.ini"],
    );
    e.report = Some(module_report(r"C:\Games\F1 25\amdxc64.dll"));
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "graphics_mods", "OptiScaler's own amdxc64.dll");
}

#[test]
fn a_crash_in_frame_generation_says_turn_it_off() {
    let log = format!(
        "2026-10-26 14:00:00.000 [1] trigger: main window visible\n{}",
        crash_in("libxess_fg.dll")
    );
    let d = diagnose(&ev(&log, &["F1_25.exe"])).unwrap();
    assert_eq!(d.id, "frame_generation");
    assert_eq!(
        d.steps[0],
        "Turn off XeSS frame generation in F1 25's graphics settings, then play again."
    );
}

#[test]
fn running_out_of_memory_says_so() {
    let d = diagnose(&ev(&GPU.replace("887a0005", "8007000e"), &[])).unwrap();
    assert_eq!(d.id, "out_of_memory");
}

#[test]
fn under_wine_the_windows_driver_rules_stay_out() {
    let log = format!(
        "{}2026-10-21 07:05:50.000 [1] [offline] module: winex11.drv @ 0x6ffffde80000\n",
        GPU.replace("887a0005", "8007000e")
    );
    assert_eq!(diagnose(&ev(&log, &[])), None);
}

fn car_pack(winner: &str, loser: &str, resources: usize) -> Pair {
    Pair {
        winner: winner.into(),
        loser: loser.into(),
        resources,
        items: vec![
            "2025_asset_groups/f1_2025_vehicle_package/teams/ferrari/wep/ferrari.erp:eaid://ferrari.idf"
                .into(),
        ],
        ..Pair::default()
    }
}

#[test]
fn a_removed_gpu_names_car_packs_and_frame_generation() {
    let mut e = with_names(
        ev(GPU, &["F1_25.exe"]),
        &[
            ("mod.f1-2016", "F1 2016 Cars"),
            ("mod.f1-2018", "F1 2018 Cars"),
            ("mod.livery", "Livery"),
        ],
    );
    e.conflicts = vec![
        car_pack("mod.f1-2018", "mod.f1-2016", 8902),
        car_pack("mod.livery", "mod.f1-2018", 12),
    ];
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "gpu_removed");
    assert!(!d.what.contains("not from Swofty's code"), "{}", d.what);
    assert!(
        d.what
            .contains("F1 2016 Cars and F1 2018 Cars are all full car packs"),
        "{}",
        d.what
    );
    assert_eq!(
        d.steps[0],
        "Keep only one of F1 2016 Cars and F1 2018 Cars on in your profile."
    );
    e.conflicts.clear();
    e.loader = format!(
        "2026-10-24 02:50:00.000 [1] [overlay] the game's hardware settings (x.xml) have frame generation on (frame_gen mode 1, multi_frame_gen 1)\n{GPU}"
    );
    let d = diagnose(&e).unwrap();
    assert!(d.what.contains("Frame generation was on"), "{}", d.what);
    assert_eq!(d.steps[0], FRAME_GEN_OFF);
    assert_eq!(
        d.steps.iter().filter(|s| s.contains("frame generation")).count(),
        1
    );
}

#[test]
fn graphics_allocation_with_low_system_headroom_prioritises_the_page_file() {
    let log = format!(
        "[perf] last 60 s: memory: RAM 14954/15676 MiB used, commit 30280/31353 MiB used\n{}",
        GPU.replace("887a0005", "8007000e")
    );
    let d = diagnose(&ev(&log, &[])).unwrap();
    assert_eq!(d.id, "windows_out_of_memory");
    assert!(!d.windows_ran_out());
    assert!(d.what.contains("96%"));
    assert!(d.steps[0].contains("page file"));
    let ample = log.replace("30280", "12000");
    assert_eq!(diagnose(&ev(&ample, &[])).unwrap().id, "out_of_memory");
}

/// The last checks before two crashes of one PC, with the game's own access violation after E_OUTOFMEMORY.
#[test]
fn graphics_allocation_with_windows_memory_used_up_counts_as_windows_running_out() {
    let crash = |used: u32, limit: u32| {
        let log = format!(
            "2026-12-23 14:48:21.759 [22492] [perf] last 60 s: memory: RAM 15343/16280 MiB used, commit {used}/{limit} MiB used; game working set 7862 MiB, private 15110 MiB; VRAM gpu 0 4814/11342 MiB local used/budget, 1215/7477 MiB shared
2026-12-23 14:48:26.414 [11816] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 11816, 130 s after load, at F1_25.exe+0x39badb6 .tls$ fn base+0x39bada0+0x16
2026-12-23 14:48:26.414 [11816] [crash]   writing 0x1
2026-12-23 14:48:26.415 [11816] [crash]   rsi=00000001c2e03440 rdi=000000008007000e rbp=000000008007000e rsp=000000007472d548
"
        );
        diagnose(&ev(&log, &[])).unwrap()
    };
    for (used, limit) in [(28657, 28675), (27659, 28090)] {
        let d = crash(used, limit);
        assert_eq!(d.id, "windows_out_of_memory");
        assert!(d.windows_ran_out(), "{used}/{limit}");
    }
    assert!(!crash(27066, 28090).windows_ran_out(), "1 GB was left");
    let ample = crash(20000, 28090);
    assert_eq!(ample.id, "out_of_memory");
    assert!(!ample.windows_ran_out());
}

fn short_helmet() -> crate::games::ShortTexture {
    crate::games::ShortTexture {
        addon: "kizi.ai-tweaks".into(),
        file: "helmets/helmet.erp".into(),
        texture: "eaid://a/b/helmet_d.tif.image".into(),
        have: 4_194_304,
        need: 5_592_424,
        fault: crate::games::TextureFault::Short,
    }
}

#[test]
fn an_invalid_call_is_not_blamed_on_the_graphics_card() {
    let log = GPU_LONG_AFTER_OVERLAY.replace("887a0006", "887a0001");
    let mut e = overlay_addons(&log);
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "gpu_invalid_call");
    assert!(d.what.contains("an addon is a likely cause"), "{}", d.what);
    assert!(!d.what.contains("driver"), "{}", d.what);
    e.short_textures = vec![short_helmet()];
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "gpu_invalid_call");
    assert!(
        d.what.contains("helmet_d.tif.image in helmets/helmet.erp"),
        "{}",
        d.what
    );
    assert_eq!(
        d.steps[0],
        "Turn off Contact Physics in your profile, or update it, then play again."
    );
}

#[test]
fn a_texture_upload_crash_names_the_short_texture_when_one_is_known() {
    let log = format!(
        "{}2026-11-14 10:00:00.000 [1] [crash]   #1  F1_25.exe+0x39bd4ce .tls$ fn base+0x39bd2c0+0x20e\n",
        crash_in("F1_25.exe")
    );
    let mut e = overlay_addons(&log);
    assert_eq!(diagnose(&e), None);
    e.short_textures = vec![short_helmet()];
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "short_texture");
    assert!(d.what.contains("very likely the cause"), "{}", d.what);
}

#[test]
fn an_old_stream_descriptor_is_only_a_possible_cause() {
    let log = GPU_LONG_AFTER_OVERLAY.replace("887a0006", "887a0001");
    let mut e = overlay_addons(&log);
    let stale = crate::games::ShortTexture {
        file: "cars/car.erp".into(),
        fault: crate::games::TextureFault::StaleStream,
        ..short_helmet()
    };
    e.short_textures = vec![stale.clone()];
    let d = diagnose(&e).unwrap();
    assert!(d.what.contains("a possible cause"), "{}", d.what);
    assert!(!d.what.contains("very likely"), "{}", d.what);
    e.short_textures = vec![stale, short_helmet()];
    let d = diagnose(&e).unwrap();
    assert!(d.what.contains("very likely the cause"), "{}", d.what);
    assert!(d.what.contains("helmets/helmet.erp"), "{}", d.what);
}

const TWO_FRAME_GENERATIONS: &str = "\
2026-12-20 20:44:20.000 [19640] [overlay] at start the game's hardware settings (hardware_settings_config.xml) have frame generation on (frame_gen mode 3, multi_frame_gen 0); drawing before frame generation is on
2026-12-20 20:44:25.842 [19640] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 19640, 7 s after load, at sl.common.dll+0x555ca
2026-12-20 20:44:25.842 [19640] [crash]   reading 0x0
2026-12-20 20:44:25.843 [19640] [crash]   stack:
2026-12-20 20:44:25.843 [19640] [crash]   #0  sl.common.dll+0x555ca
2026-12-20 20:44:25.843 [19640] [crash]   #1  sl.dlss_g.dll+0x23f4f
2026-12-20 20:44:25.844 [19640] [crash]   #2  sl.interposer.dll+0x25462
2026-12-20 20:44:25.844 [19640] [crash]   #3  DiscordHook64.dll+0x203f7
2026-12-20 20:44:25.844 [19640] [crash]   #4  NvPresent64.dll+0x38912
2026-12-20 20:44:25.844 [19640] [crash]   #5  F1_25.exe+0x39cbf2e
2026-12-20 20:44:26.360 [19640] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at sl.common.dll+0x555ca reached the top-level filter; passing it to the game's filter
";

#[test]
fn a_crash_with_smooth_motion_and_frame_generation_on_names_both() {
    let later = TWO_FRAME_GENERATIONS.replace("at start the game's", "the game's");
    assert_eq!(
        diagnose(&ev(&later, &["F1_25.exe"])).unwrap().id,
        "two_frame_generations"
    );
    let d = diagnose(&ev(TWO_FRAME_GENERATIONS, &["F1_25.exe"])).unwrap();
    assert_eq!(d.id, "two_frame_generations");
    assert!(d.title.contains("probably"), "{}", d.title);
    assert!(d.steps[0].starts_with("Turn off one of the two"), "{:?}", d.steps);
}

#[test]
fn two_frame_generations_need_both_to_be_on() {
    for log in [
        TWO_FRAME_GENERATIONS.replace("NvPresent64.dll", "dxgi.dll"),
        TWO_FRAME_GENERATIONS.replace("have frame generation on", "have frame generation off"),
        TWO_FRAME_GENERATIONS.replace("sl.common.dll", "F1_25.exe"),
    ] {
        let id = diagnose(&ev(&log, &["F1_25.exe"])).map(|d| d.id);
        assert_ne!(id, Some("two_frame_generations"), "{log}");
    }
}

/// Made up: a Proton start whose command list could not be closed, then a crash inside vkd3d-proton with no mod
/// on the stack.
const PROTON_LOADER: &str = "\
2027-01-01 10:00:00.000 [1] [offline] module: winex11.drv @ 0x6ffffde80000
2027-01-01 10:00:01.000 [1] trigger: main window visible
2027-01-01 10:05:00.000 [1] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 1, 300 s after load, at d3d12core.dll+0x1000
2027-01-01 10:05:00.000 [1] [crash]   stack:
2027-01-01 10:05:00.000 [1] [crash]   #0  d3d12core.dll+0x1000
2027-01-01 10:05:00.000 [1] [crash]   #1  swofty_core.dll+0x2000
2027-01-01 10:05:00.000 [1] [crash]   #2  F1_25.exe+0x3000
2027-01-01 10:05:00.100 [1] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at d3d12core.dll+0x1000 reached the top-level filter; passing it to the game's filter
";

const VKD3D_OUT_OF_MEMORY: &str = "\
1.000:0100:0200:warn:vkd3d-proton:d3d12_command_list_Close: Failed to end command buffer, vr -2.
1.000:0100:0200:warn:vkd3d-proton:hresult_from_vk_result: Out of device memory.
";

/// Made up: a crash report whose second frame is in the module at `path`.
fn module_report(path: &str) -> String {
    format!(
        "== Stack (unwound with the modules' exception data)
  #0  0000000180001000 rsp=0000000000100000  d3d12core.dll+0x1000
  #1  0000000190001000 rsp=0000000000100100  module+0x1000
== Loaded modules (3)
  0000000140000000   18434000  stamp 00000001  C:\\Games\\F1 25\\F1_25.exe
  0000000180000000     100000  stamp 00000002  C:\\windows\\system32\\d3d12core.dll
  0000000190000000     100000  stamp 00000003  {path}
"
    )
}

const OPTISCALER_FOLDER: &[&str] = &["F1_25.exe", "OptiScaler.ini", "dxgi.dll"];

fn proton_session(name: &str, loader: &str, proton_log: Option<&str>) -> Evidence {
    let root = std::env::temp_dir().join(format!("swofty-proton-{name}-{}", std::process::id()));
    let (session, game) = (root.join("session"), root.join("game"));
    std::fs::create_dir_all(&session).unwrap();
    std::fs::create_dir_all(&game).unwrap();
    for file in OPTISCALER_FOLDER {
        std::fs::write(game.join(file), "").unwrap();
    }
    std::fs::write(session.join("loader.log"), loader).unwrap();
    let record = crate::session::SessionRecord::read(&session);
    if let Some(log) = proton_log {
        std::fs::write(record.wine_log(), log).unwrap();
    }
    let e = Evidence::read(&record, Some(&game), Default::default(), None);
    std::fs::remove_dir_all(root).ok();
    e
}

#[test]
fn running_out_of_graphics_memory_under_proton_comes_before_graphics_mods() {
    let e = proton_session("oom", PROTON_LOADER, Some(VKD3D_OUT_OF_MEMORY));
    let d = diagnose(&e).unwrap();
    assert_eq!(d.id, "out_of_memory");
    assert_eq!(d.title, "F1 25 ran out of graphics memory");
    assert!(d.what.contains("Steam Deck"), "{}", d.what);
    assert!(!d.text().contains("OptiScaler"), "{}", d.text());
}

#[test]
fn graphics_mods_without_evidence_are_not_blamed() {
    for (name, log) in [
        ("none", None),
        (
            "other",
            Some("1.000:0100:0200:warn:vkd3d-proton:d3d12_command_list_Close: Error occurred.\n"),
        ),
    ] {
        let d = diagnose(&proton_session(name, PROTON_LOADER, log)).unwrap();
        assert_eq!(d.id, "graphics_mods_installed");
        assert_eq!(d.title, "F1 25 crashed while drawing, with OptiScaler installed");
        assert!(d.what.contains("Nothing in this crash shows"), "{}", d.what);
    }
}

#[test]
fn a_graphics_mod_at_the_fault_is_still_named() {
    for path in [
        r"C:\Games\F1 25\dxgi.dll",
        r"C:\Games\F1 25\OptiScaler\libxess.dll",
        r"C:\Games\F1 25\OptiScaler\amd_fidelityfx_dx12.dll",
    ] {
        let mut e = ev(PROTON_LOADER, &["F1_25.exe", "OptiScaler", "dxgi.dll"]);
        e.report = Some(module_report(path));
        let d = diagnose(&e).unwrap();
        assert_eq!(d.id, "graphics_mods", "{path}");
        assert_eq!(d.title, "OptiScaler in your game folder crashed F1 25");
    }
}

#[test]
fn a_system_or_game_dll_named_like_a_mod_s_is_not_the_mod() {
    for path in [
        r"C:\windows\system32\dxgi.dll",
        r"C:\Games\F1 25\amd_fidelityfx_dx12.dll",
    ] {
        let mut e = ev(PROTON_LOADER, &["F1_25.exe", "OptiScaler", "dxgi.dll"]);
        e.report = Some(module_report(path));
        assert!(diagnose(&e).is_none_or(|d| d.id != "graphics_mods"), "{path}");
    }
}

#[test]
fn an_earlier_survived_failure_does_not_explain_the_end() {
    let later = format!("{VKD3D_OUT_OF_MEMORY}900.000:0100:0200:warn:vkd3d-proton:later: Something else.\n");
    let noise = "1.000:0100:0200:warn:vkd3d-proton:later: Something else.\n".repeat(300);
    for (name, log) in [
        ("late", later),
        ("buried", format!("{VKD3D_OUT_OF_MEMORY}{noise}")),
    ] {
        let e = proton_session(name, PROTON_LOADER, Some(&log));
        assert!(!e.vulkan_out_of_memory, "{name}");
    }
}

#[test]
fn a_cleaned_report_still_places_a_module_in_the_game_folder() {
    let report = module_report(r"C:\Users\Jane Doe\Games\F1 25\OptiScaler\libxess.dll")
        .replace(r"C:\Games\", r"C:\Users\Jane Doe\Games\");
    let cleaned =
        crate::diagnostics::send_logs::user_folder::hide_user_folders(report.as_bytes(), &[]).unwrap();
    let cleaned = String::from_utf8(cleaned).unwrap();
    assert!(!cleaned.contains("Jane"), "{cleaned}");
    let mut e = ev(PROTON_LOADER, &["F1_25.exe", "OptiScaler", "dxgi.dll"]);
    e.report = Some(cleaned);
    assert_eq!(diagnose(&e).unwrap().id, "graphics_mods");
}

pub(super) const FG_ON: &str = "\
2026-11-14 10:35:10.000 [12808] [stall] load-stall report 1 of at most 3: the session froze: the game has drawn no \
frame for 6.1 s, 911.5 s after the session started running; written to swofty\\stall-20261114-103510.txt
2026-11-14 10:35:11.303 [12808] [overlay] at start the game's hardware settings (x.xml) have frame generation on \
(frame_gen mode 1, multi_frame_gen 3); drawing before frame generation is on
";

pub(super) const FENCE_STALL: &str = "\
== Load stall report 1 of at most 3
the session froze: the game has drawn no frame for 6.1 s, 911.5 s after the session started running

== Threads (2; 2 unwound)
thread 8132, priority 8, cpu 1 ms, waiting in ZwWaitForSingleObject
  #0  00007ffd04436474 rsp=0 ntdll.dll+0x166474 .text fn +0x166460+0x14 [ZwWaitForSingleObject+0x14]
  #1  00000001439f7547 rsp=0 F1_25.exe+0x39f7547 .tls$ fn base+0x39f6720+0xe27
  #2  00000001443d6628 rsp=0 F1_25.exe+0x43d6628 .tls$ fn base+0x43d5ac0+0xb68
";

pub(super) const OVERLAY_STALL: &str = "\
== Load stall report 1 of at most 3
the session froze: the game has drawn no frame for 6.1 s, 911.5 s after the session started running

== Threads (2; 2 unwound)
thread 20436 \"sl.pacer\", priority 10, cpu 1 ms, waiting in ZwWaitForSingleObject
  #0  00007ffd04436474 rsp=0 ntdll.dll+0x166474 .text fn +0x166460+0x14 [ZwWaitForSingleObject+0x14]
  #1  00007ffd0152427f rsp=0 KERNELBASE.dll+0x1427f .text fn +0x141d0+0xaf [WaitForSingleObjectEx+0xaf]
  #2  00007ffc8285dcff rsp=0 gameoverlayrenderer64.dll+0x6dcff .text fn +0x6d250+0xaaf
  #3  00007ffc8229eed4 rsp=0 sl.dlss_g.dll+0x3eed4 .text fn +0x3e260+0xc74
";

fn frozen(loader: &str, stall: &str) -> Evidence {
    Evidence {
        stall: Some(stall.to_owned()),
        code: Some(0xcfff_ffff),
        ..ev(loader, &["F1_25.exe"])
    }
}

#[test]
fn a_freeze_on_the_graphics_card_with_frame_generation_on_names_it() {
    for stall in [FENCE_STALL, OVERLAY_STALL] {
        let d = diagnose(&frozen(FG_ON, stall)).unwrap();
        assert_eq!(d.id, "frame_generation_freeze");
        assert!(d.what.contains("may be the cause"), "{}", d.what);
        assert!(d.steps[0].contains("DLSS can stay on"), "{}", d.steps[0]);
    }
}

#[test]
fn a_freeze_without_frame_generation_does_not_name_it() {
    let off = FG_ON.replace(
        "frame generation on (frame_gen mode 1",
        "frame generation off (frame_gen mode 0",
    );
    let named = |e: &Evidence| diagnose(e).is_some_and(|d| d.id == "frame_generation_freeze");
    assert!(!named(&frozen(&off, FENCE_STALL)));
    let elsewhere = FENCE_STALL.replace("0x43d5ac0+0xb68", "0x1000+0x1");
    assert!(!named(&frozen(FG_ON, &elsewhere)));
    let recovered = Evidence {
        code: Some(0),
        ..frozen(FG_ON, FENCE_STALL)
    };
    assert!(!named(&recovered));
}

#[test]
fn a_not_responding_close_with_a_removed_gpu_keeps_that_answer() {
    let d = diagnose(&frozen(&format!("{FG_ON}{GPU}"), FENCE_STALL)).unwrap();
    assert_eq!(d.id, "gpu_removed");
}

#[test]
fn the_gpu_wait_counts_on_the_main_thread_only() {
    let other = FENCE_STALL.replace(
        "thread 8132,",
        "thread 1, priority 8\n  #0  0 rsp=0 ntdll.dll+0x1\nthread 8132,",
    );
    assert!(diagnose(&frozen(FG_ON, &other)).is_none_or(|d| d.id != "frame_generation_freeze"));
}

#[test]
fn a_freeze_the_game_came_back_from_is_not_named() {
    let back = format!(
        "{FG_ON}2026-11-14 10:36:00.000 [12808] [career] flow \"StateSession\" Updating -> Exiting\n"
    );
    assert!(diagnose(&frozen(&back, FENCE_STALL)).is_none_or(|d| d.id != "frame_generation_freeze"));
}

#[test]
fn an_amd_card_is_told_its_upscaler_can_stay_on() {
    let amd = format!(
        "2026-11-14 10:35:00.000 [1] [system] gpu 0: AMD Radeon (vendor 0x1002 device 0x7590), driver 1\n{FG_ON}"
    );
    let d = diagnose(&frozen(&amd, FENCE_STALL)).unwrap();
    assert!(d.steps[0].contains("Your upscaler can stay on"), "{}", d.steps[0]);
}

#[test]
fn only_the_newest_session_says_it_froze() {
    let root = std::env::temp_dir().join(format!("swofty-fg-freeze-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let store = crate::store::Store::new(&root);
    let session = |name: &str, loader: &str, code: u32| {
        let dir = root.join("sessions").join(name);
        std::fs::create_dir_all(dir.join("game-logs")).unwrap();
        std::fs::write(dir.join("loader.log"), loader).unwrap();
        std::fs::write(dir.join("exit_code"), (code as i32).to_string()).unwrap();
        dir
    };
    let froze = session("20270101-150622", FG_ON, 0xcfff_ffff);
    std::fs::write(froze.join("game-logs/stall-20261114-103510.txt"), FENCE_STALL).unwrap();
    let first = session("20270102-100000", "", 0);
    let second = session("20270102-101900", "", 0);
    let found = |sessions: &[std::path::PathBuf]| newest_frame_generation_freeze(sessions, None, &store);
    assert!(found(std::slice::from_ref(&froze)).is_some());
    assert!(found(&[second, first, froze]).is_none());
    std::fs::remove_dir_all(&root).ok();
}
