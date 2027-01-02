use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::diagnostics::close_fault::froze_for_good;
use crate::diagnostics::memory_end::MemoryEnd;
use crate::diagnostics::overlay_guard::{Removal, SessionOverlay};
use crate::games::TextureFault;

use super::crash_record::{NEAR_FRAMES, crash_holds, crash_line, stamp, thread};
use super::evidence::Evidence;
use super::hang::{hang_watchdog, renders_on_amd, stuck_in_fsr_frame_gen, stuck_in_smooth_motion};
use super::memory::{KEEP_YEARS, NOT_RESPONDING, froze_nearly_full, needs_all_years};
use super::wording::{SEND_LOGS, VERIFY, list, name};
use super::{Crash, Diagnosis};

pub(super) fn gpu_removed(e: &Evidence) -> bool {
    crash_holds(
        e,
        &[
            "887a0005",
            "887a0006",
            "887a0007",
            "dxgi_error_device_removed",
            "dxgi_error_device_hung",
            "dxgi_error_device_reset",
        ],
    )
}

pub(super) fn out_of_memory(e: &Evidence) -> bool {
    crash_holds(e, &["8007000e", "e_outofmemory"])
}

/// The most of the end of a session's Proton log that is searched.
const PROTON_LOG_TAIL: u64 = 1 << 20;

/// How close to the end of the Proton log, in lines and in seconds of its own clock, a failure has to be for it to
/// explain how the session ended. An earlier one was survived.
const PROTON_LAST_LINES: usize = 200;
const PROTON_LAST_SECS: f64 = 60.0;

/// The time a Wine log line starts with, as in `365.255:0178:02f0:warn:`.
fn wine_time(line: &str) -> Option<f64> {
    line.split_once(':')?.0.parse().ok()
}

/// Whether vkd3d-proton, which runs the game's D3D12 under Proton, ran out of device memory for a command buffer
/// at the end of the Proton log at `path`. The game is not given the error: it carries on and crashes. A missing
/// log is not one.
pub(super) fn vkd3d_out_of_memory(path: &Path) -> bool {
    let tail = || -> std::io::Result<Vec<u8>> {
        let mut file = std::fs::File::open(path)?;
        let len = file.metadata()?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(PROTON_LOG_TAIL)))?;
        let mut bytes = Vec::new();
        file.take(PROTON_LOG_TAIL).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    tail().is_ok_and(|bytes| {
        let text = String::from_utf8_lossy(&bytes);
        let end = text.lines().rev().find_map(wine_time);
        text.lines().rev().take(PROTON_LAST_LINES).any(|l| {
            l.contains("vkd3d-proton:")
                && l.contains("Failed to ")
                && l.contains("command buffer")
                && l.trim_end().trim_end_matches('.').ends_with("vr -2")
                && end
                    .zip(wine_time(l))
                    .is_none_or(|(end, at)| end - at <= PROTON_LAST_SECS)
        })
    })
}

const NO_GRAPHICS_MEMORY: &str = "F1 25 couldn't allocate memory for graphics";

/// The names of the addons that drew with Swofty's overlay in the session.
pub(super) fn painters(e: &Evidence, overlay: &SessionOverlay) -> Vec<String> {
    overlay
        .painters
        .iter()
        .filter(|id| !e.builtin.contains(*id))
        .map(|id| e.names.get(id).cloned().unwrap_or_else(|| id.clone()))
        .collect()
}

/// Graphics drivers' user-mode DLLs, by the start of their name.
pub(super) const DRIVERS: &[(&str, &str)] = &[
    ("nvwgf2um", "NVIDIA"),
    ("nvd3dum", "NVIDIA"),
    ("nvoglv", "NVIDIA"),
    ("nvlddmkm", "NVIDIA"),
    ("amdxc64", "AMD"),
    ("amdxx64", "AMD"),
    ("atidxx64", "AMD"),
    ("igd12umd", "Intel"),
    ("igd10iumd", "Intel"),
    ("igdumdim", "Intel"),
    ("igc64", "Intel"),
];

/// The game's frame generation DLLs.
pub(super) const FRAME_GEN: &[(&str, &str)] = &[
    ("nvngx_dlssg", "DLSS Frame Generation"),
    ("sl.dlss_g", "DLSS Frame Generation"),
    ("libxess_fg", "XeSS frame generation"),
];

/// Modules that mean the crash happened in graphics code.
pub(super) fn graphics(module: &str) -> bool {
    module.starts_with("sl.")
        || module.starts_with("nvngx")
        || module.starts_with("dxgi")
        || module.starts_with("d3d1")
        || module.starts_with("dxcore")
        || module.starts_with("libxess")
        || module.starts_with("amd_fidelityfx")
        || DRIVERS.iter().any(|(p, _)| module.starts_with(p))
}

/// Names in `loaded` that only graphics mods use; Windows and the drivers
/// ship DLLs named like the others (dxgi.dll, nvapi64.dll).
pub(super) fn distinctive(name: &str) -> bool {
    let f = name.to_ascii_lowercase();
    f.starts_with("reshade")
        || f.starts_with("optiscaler")
        || f.starts_with("specialk")
        || f.starts_with("dlssg_to_fsr3")
        || f.ends_with(".asi")
        || f.ends_with(".addon64")
        || f.ends_with(".addon")
}

/// Files in the game folder that F1 25 doesn't ship and that hook its
/// graphics, plus the distinctive ones among the game's loaded modules,
/// grouped by the tool they come from.
pub(super) fn graphics_mods(game_files: &[String], loaded: &[String]) -> Vec<(&'static str, Vec<String>)> {
    let mut files = game_files.to_vec();
    for m in loaded.iter().filter(|m| distinctive(m)) {
        if !files.iter().any(|f| f.eq_ignore_ascii_case(m)) {
            files.push(m.clone());
        }
    }
    let files = &files;
    let mut groups: Vec<(&'static str, Vec<String>)> = Vec::new();
    let mut add = |tool: &'static str, name: &str| match groups.iter_mut().find(|(t, _)| *t == tool) {
        Some((_, names)) => names.push(name.to_owned()),
        None => groups.push((tool, vec![name.to_owned()])),
    };
    let reshade = files.iter().any(|f| {
        let f = f.to_ascii_lowercase();
        f == "reshade.ini" || f.starts_with("reshade64") || f.ends_with(".addon64") || f.ends_with(".addon")
    });
    let optiscaler = files
        .iter()
        .any(|f| f.to_ascii_lowercase().starts_with("optiscaler"));
    for name in files {
        let f = name.to_ascii_lowercase();
        let tool = if f.starts_with("optiscaler")
            || f == "nvngx.dll"
            || f == "fakenvapi.ini"
            || f == "nvapi64.dll"
            || f.starts_with("dlssg_to_fsr3")
            || f == "amdxc64.dll"
            || f == "libxess_dx11.dll"
        {
            "OptiScaler"
        } else if f == "reshade.ini"
            || f.starts_with("reshade64")
            || f.ends_with(".addon64")
            || f.ends_with(".addon")
            || f == "reshade-shaders"
        {
            "ReShade"
        } else if f == "dxgi.dll" || f == "d3d12.dll" || f == "d3d11.dll" {
            if optiscaler {
                "OptiScaler"
            } else if reshade {
                "ReShade"
            } else {
                "a graphics mod"
            }
        } else if f.starts_with("specialk") {
            "Special K"
        } else if f.ends_with(".asi") || f == "winmm.dll" || f == "dinput8.dll" {
            "an ASI loader"
        } else {
            continue;
        };
        add(tool, name);
    }
    groups
}

pub(super) fn tools(groups: &[(&'static str, Vec<String>)]) -> String {
    let names: Vec<String> = groups.iter().map(|(t, _)| (*t).to_owned()).collect();
    list(&names)
}

pub(super) fn move_out(groups: &[(&'static str, Vec<String>)]) -> String {
    let files: Vec<String> = groups.iter().flat_map(|(_, f)| f.iter().cloned()).collect();
    format!(
        "Close Swofty Launcher, then move {} out of the F1 25 folder into a folder of their own, so you can put \
         them back later.",
        list(&files)
    )
}

pub(super) fn driver_steps() -> Vec<String> {
    vec![
        "Update your graphics driver, or reinstall it cleanly. If you installed a new driver in the last few days, \
         try the one before it."
            .to_owned(),
        "Set any graphics card overclock or undervolt (MSI Afterburner, the NVIDIA app's tuning, AMD Adrenalin) \
         back to stock."
            .to_owned(),
        "Turn off frame generation (DLSS, FSR or XeSS frame generation) in F1 25's graphics settings.".to_owned(),
        "On a graphics card with 8 GB of memory or less, lower Texture Quality, or play with fewer car, livery \
         and track addons."
            .to_owned(),
    ]
}

/// The archive resources two car packs must both replace to count as full ones.
pub(super) const CAR_PACK_RESOURCES: usize = 1000;

/// Whether the game's graphics settings had frame generation on, as Swofty's
/// overlay last read them. A crash as the graphics start leaves only the line
/// from "at start".
pub(super) fn frame_gen_on(loader: &str) -> bool {
    loader
        .lines()
        .rev()
        .find(|l| l.contains("[overlay] ") && l.contains("the game's hardware settings"))
        .is_some_and(|l| l.contains("have frame generation on"))
}

/// F1 25's wait for the graphics card as a frame starts: the wait, then its caller.
const FRAME_START_WAIT: [&str; 2] = ["fn base+0x39f6720+0xe27", "fn base+0x43d5ac0+0xb68"];

/// The frames of each thread in a load-stall report of a frozen session, with the thread's first line. The report
/// lists the threads as Windows does, so the first of the table is the game's main thread.
fn frozen_threads(report: &str) -> Vec<(&str, Vec<&str>)> {
    if !report.lines().any(|l| l.starts_with("the session froze: ")) {
        return Vec::new();
    }
    let Some((_, table)) = report.split_once("\n== Threads (") else {
        return Vec::new();
    };
    table
        .split("\nthread ")
        .skip(1)
        .map(|block| {
            let mut lines = block.lines();
            let head = lines.next().unwrap_or_default();
            (
                head,
                lines.take_while(|l| l.trim_start().starts_with('#')).collect(),
            )
        })
        .collect()
}

/// Whether the main thread of a frozen session is in the frame start's wait for the graphics card.
fn main_waits_at_frame_start(report: &str) -> bool {
    frozen_threads(report).first().is_some_and(|(_, frames)| {
        frames
            .windows(2)
            .any(|w| w[0].contains(FRAME_START_WAIT[0]) && w[1].contains(FRAME_START_WAIT[1]))
    })
}

/// Whether a load-stall report of a frozen session shows the game waiting for the graphics card: the main thread in
/// the frame start's wait, or Streamline's present thread stopped inside Steam's overlay.
fn froze_on_graphics(report: &str) -> bool {
    main_waits_at_frame_start(report)
        || frozen_threads(report).iter().any(|(head, frames)| {
            let has = |what: &str| frames.iter().any(|l| l.contains(what));
            head.contains("\"sl.pacer\"")
                && has("[WaitForSingleObject")
                && has("gameoverlayrenderer64.dll+")
                && has("sl.dlss_g.dll+")
        })
}

/// A session that froze for good, waiting for the graphics card with frame generation on. A freeze another rule
/// says more about is left to it; Windows' memory being nearly full says less than the main thread's wait does.
pub(super) fn frame_generation_freeze(c: &Crash) -> Option<Diagnosis> {
    let e = c.evidence;
    let closed_frozen = e.code == Some(NOT_RESPONDING) || hang_watchdog(e, &c.fatal);
    if !(closed_frozen
        && frame_gen_on(&e.loader)
        && e.stall.as_deref().is_some_and(froze_on_graphics)
        && froze_for_good(&e.loader)
        && !MemoryEnd::read(&e.loader).refused())
        || stuck_in_fsr_frame_gen(e)
        || stuck_in_smooth_motion(e)
        || device_removed(c).is_some()
        || out_of_graphics_memory(c).is_some()
        || (froze_nearly_full(c).is_some() && !e.stall.as_deref().is_some_and(main_waits_at_frame_start))
    {
        return None;
    }
    let upscaler = if renders_on_amd(e) {
        "Your upscaler"
    } else {
        "DLSS"
    };
    let memory = MemoryEnd::read(&e.loader)
        .nearly_full()
        .filter(|_| c.on_windows)
        .map(|percent| format!(" Windows also had {percent}% of its memory limit in use at the last check."))
        .unwrap_or_default();
    let mut steps = vec![format!(
        "In F1 25's graphics settings, turn frame generation off, then play again. {upscaler} can stay on."
    )];
    if !c.mods.is_empty() {
        steps.push(move_out(&c.mods));
    }
    steps.push(SEND_LOGS.to_owned());
    Some(Diagnosis {
        id: "frame_generation_freeze",
        title: "F1 25 froze while frame generation was on".to_owned(),
        what: format!(
            "F1 25 stopped drawing: it was waiting for the graphics card and never got an answer. Frame \
             generation (NVIDIA DLSS Frame Generation, or FSR's or XeSS's) is on in F1 25's graphics \
             settings, and it may be the cause.{memory}"
        ),
        steps,
    })
}

/// Two or more full car packs that replace each other's cars in the build, by name.
pub(super) fn car_packs(e: &Evidence) -> Vec<String> {
    let mut packs: Vec<&String> = Vec::new();
    for p in e.conflicts.iter().filter(|p| {
        p.resources >= CAR_PACK_RESOURCES && p.items.iter().any(|i| i.contains("vehicle_package/teams/"))
    }) {
        for id in [&p.winner, &p.loser] {
            if !packs.contains(&id) {
                packs.push(id);
            }
        }
    }
    if packs.len() < 2 {
        return Vec::new();
    }
    packs.sort_by_key(|id| e.enabled.iter().position(|x| x == *id));
    packs.iter().map(|id| name(e, id)).collect()
}

/// What the addons in the profile and the game's settings add to a graphics
/// card crash: sentences for what happened, and their steps.
pub(super) fn graphics_causes(e: &Evidence) -> (String, Vec<String>) {
    let mut what = String::new();
    let mut steps = Vec::new();
    let packs = car_packs(e);
    if !packs.is_empty() {
        what.push_str(&format!(
            " {} are all full car packs, and they replace each other's cars. Several on at once can load more \
             than the graphics card can take.",
            list(&packs)
        ));
        steps.push(format!("Keep only one of {} on in your profile.", list(&packs)));
    }
    if frame_gen_on(&e.loader) {
        what.push_str(" Frame generation was on in F1 25's graphics settings.");
        steps.push(FRAME_GEN_OFF.to_owned());
    }
    (what, steps)
}

pub(super) const FRAME_GEN_OFF: &str =
    "Turn off frame generation (DLSS, FSR or XeSS frame generation) in F1 25's graphics settings.";

fn invalid_call(e: &Evidence) -> bool {
    crash_holds(e, &["887a0001", "dxgi_error_invalid_call"])
}

/// The game's texture upload, which copies every mip level a header declares.
const TEXTURE_UPLOAD: &[&str] = &["fn base+0x39bd2c0+", "fn base+0x39bc600+"];

/// The diagnosis naming a texture of the addons that does not match its header: one the game cannot create
/// first, as only that one is very likely what failed.
fn short_texture(e: &Evidence, id: &'static str, title: &str, happened: &str) -> Option<Diagnosis> {
    let first = e
        .short_textures
        .iter()
        .find(|t| t.fault == TextureFault::Short)
        .or_else(|| e.short_textures.first())?;
    let who = name(e, &first.addon);
    let others = e.short_textures.iter().filter(|t| t.fault == first.fault).count() - 1;
    let more = match others {
        0 => String::new(),
        n => format!(" {n} more texture(s) in your addons are like it."),
    };
    let found = match first.fault {
        TextureFault::Short => format!(
            "The addon {who} has an incomplete texture, {}: it holds {} bytes where its header needs {}.{more} \
             This is very likely the cause, and not a fault of your graphics card.",
            first.place(),
            first.have,
            first.need
        ),
        TextureFault::StaleStream => format!(
            "The addon {who} has a texture, {}, whose stream information does not match its header.{more} It is \
             a possible cause.",
            first.place()
        ),
    };
    Some(Diagnosis {
        id,
        title: title.to_owned(),
        what: format!("{happened} {found}"),
        steps: vec![
            format!("Turn off {who} in your profile, or update it, then play again."),
            format!("Tell the author of {who} about the texture above."),
        ],
    })
}

pub(super) fn texture_upload_crash(c: &Crash) -> Option<Diagnosis> {
    if !crash_holds(c.evidence, TEXTURE_UPLOAD) {
        return None;
    }
    short_texture(
        c.evidence,
        "short_texture",
        "F1 25 crashed loading a texture",
        "F1 25 crashed while it copied a texture to the graphics card.",
    )
}

pub(super) fn device_removed(c: &Crash) -> Option<Diagnosis> {
    let (e, mods) = (c.evidence, &c.mods);
    let invalid = invalid_call(e);
    if !c.on_windows || !(invalid || gpu_removed(e)) {
        return None;
    }
    if invalid
        && let Some(found) = short_texture(
            e,
            "gpu_invalid_call",
            "F1 25 made a graphics call Windows rejected",
            "Windows stopped F1 25's graphics after an invalid call (DXGI_ERROR_INVALID_CALL).",
        )
    {
        return Some(found);
    }
    let overlay = SessionOverlay::scan(&e.loader).unwrap_or_default();
    let addons = match overlay.removal {
        Some(Removal::AfterDraw { .. }) if overlay.drew => painters(e, &overlay),
        _ => Vec::new(),
    };
    if overlay.removal == Some(Removal::AfterDraw { at_present: true }) && !addons.is_empty() {
        let mut steps = vec![format!(
            "Turn off {} in your profile, then play again.",
            list(&addons)
        )];
        steps.extend(driver_steps().into_iter().take(2));
        return Some(Diagnosis {
            id: "gpu_removed_overlay",
            title: "Your graphics card stopped responding while Swofty's overlay was drawing".to_owned(),
            what: format!(
                "Windows reset the graphics driver (DXGI_ERROR_DEVICE_REMOVED) shortly after Swofty's in-game \
                 overlay drew for {}, and F1 25 can't recover from that, so it closed. The overlay is \
                 experimental.",
                list(&addons)
            ),
            steps,
        });
    }
    if invalid {
        return Some(invalid_graphics_call(e, mods));
    }
    let (causes, mut steps) = graphics_causes(e);
    if !mods.is_empty() {
        steps.insert(0, move_out(mods));
    }
    let frame_gen = steps.iter().any(|s| s == FRAME_GEN_OFF);
    steps.extend(
        driver_steps()
            .into_iter()
            .filter(|s| !frame_gen || !s.starts_with("Turn off frame generation")),
    );
    if !addons.is_empty() {
        steps.push(format!(
            "If it keeps happening, turn off {} in your profile for one session.",
            list(&addons)
        ));
    }
    let also = if mods.is_empty() {
        String::new()
    } else {
        format!(
            " Your game folder also has {} installed, which hooks F1 25's graphics.",
            tools(mods)
        )
    };
    let cause = if causes.is_empty() {
        " This comes from the graphics card or its driver, not from Swofty's code."
    } else {
        causes.as_str()
    };
    Some(Diagnosis {
        id: "gpu_removed",
        title: "Your graphics driver stopped responding".to_owned(),
        what: format!(
            "Windows reset the graphics driver while F1 25 was running (DXGI_ERROR_DEVICE_REMOVED). F1 25 can't \
             recover from that, so it closed.{cause}{also}"
        ),
        steps,
    })
}

fn invalid_graphics_call(e: &Evidence, mods: &[(&'static str, Vec<String>)]) -> Diagnosis {
    let mut steps = vec![
        "Turn off the addons you added or updated last, then play again, to find the one that causes it."
            .to_owned(),
        VERIFY.to_owned(),
    ];
    let mut also = String::new();
    if !mods.is_empty() {
        steps.insert(0, move_out(mods));
        also = format!(
            " Your game folder also has {} installed, which hooks F1 25's graphics.",
            tools(mods)
        );
    }
    if frame_gen_on(&e.loader) {
        steps.push(FRAME_GEN_OFF.to_owned());
    }
    Diagnosis {
        id: "gpu_invalid_call",
        title: "F1 25 made a graphics call Windows rejected".to_owned(),
        what: format!(
            "Windows stopped F1 25's graphics after an invalid call (DXGI_ERROR_INVALID_CALL). The game or an \
             addon asked for something that can't be done, so this is not a sign of a failing graphics card. \
             A broken file in an addon is a likely cause.{also}"
        ),
        steps,
    }
}

pub(super) fn out_of_graphics_memory(c: &Crash) -> Option<Diagnosis> {
    let e = c.evidence;
    // A game that froze after it was refused graphics memory leaves no crash record.
    let refused = MemoryEnd::read(&e.loader).refused();
    let proton = !c.on_windows && e.vulkan_out_of_memory;
    let froze = (refused || proton) && e.code == Some(NOT_RESPONDING);
    if !(proton || (c.on_windows && (froze || out_of_memory(e)))) {
        return None;
    }
    // A D3D allocation also needs Windows commit. Don't infer a full graphics card from
    // E_OUTOFMEMORY alone when the last system sample shows very little headroom.
    if let Some(percent) = super::memory::commit_percent(e).filter(|p| c.on_windows && *p >= 90) {
        let mut d = super::memory::windows_memory(e);
        if !super::memory::commit_used_up(e) && (!refused || super::memory::graphics_memory_over(e)) {
            d.title = NO_GRAPHICS_MEMORY.to_owned();
        }
        d.what = if froze {
            format!(
                "Windows had {percent}% of its memory limit in use at the last check. F1 25 couldn't get memory for \
                 its graphics, then stopped responding. That is probably why it froze."
            )
        } else {
            format!(
                "Windows had already committed {percent}% of its memory limit at the last check. \
                 F1 25 then failed to allocate a graphics resource. Close memory-heavy apps before trying again."
            )
        };
        return Some(d);
    }
    let (causes, mut steps) = graphics_causes(e);
    steps.extend([
        "Lower Texture Quality, and the resolution if it's above your screen's, in F1 25's graphics settings."
            .to_owned(),
        if needs_all_years(e) {
            KEEP_YEARS.to_owned()
        } else {
            "Play with fewer car, livery and track addons on at once, for example only the Classic Seasons years \
             you race."
                .to_owned()
        },
        "Close other programs, especially web browsers, while you play.".to_owned(),
        "On a laptop with integrated graphics, give the graphics more memory if its settings allow it (often \
         called UMA frame buffer size)."
            .to_owned(),
    ]);
    let what = if causes.is_empty() {
        " Car, livery and track addons use a lot of graphics memory, and several at once can use more than the \
         graphics card has."
    } else {
        causes.as_str()
    };
    let (title, ended) = if proton {
        (
            if froze {
                NO_GRAPHICS_MEMORY
            } else {
                "F1 25 ran out of graphics memory"
            },
            "F1 25 ran out of graphics memory. On a Steam Deck, and other PCs without a separate graphics card, \
             graphics memory is shared with the computer's normal memory.",
        )
    } else if froze {
        (
            NO_GRAPHICS_MEMORY,
            "F1 25 couldn't get memory for its graphics (E_OUTOFMEMORY), then stopped responding. That is probably \
             why it froze.",
        )
    } else {
        (
            "F1 25 ran out of graphics memory",
            "The game couldn't get the memory it asked for (E_OUTOFMEMORY), so it closed.",
        )
    };
    Some(Diagnosis {
        id: "out_of_memory",
        title: title.to_owned(),
        what: format!("{ended}{what}"),
        steps,
    })
}

/// The loader's lines once the game made a DXGI factory or a D3D12 device, or a swapchain: what a graphics mod in
/// the game folder hooks.
const GRAPHICS_STARTED: &[&str] = &[
    "[d3d12] the first D3D12CreateDevice ",
    "[d3d12] the first CreateDXGIFactory",
    "[d3d12] D3D12CreateDevice ",
    "[d3d12] CreateDXGIFactory",
    "[overlay] drawing on swapchain ",
];

/// Whether a DXGI factory, a D3D12 device or a swapchain was made before the crash: by the game on any thread, or
/// by the core's own D3D12 arm on the thread that crashed, as its arm runs beside the game's start.
pub(super) fn graphics_started(c: &Crash) -> bool {
    let e = c.evidence;
    let crash = crash_line(e, &c.fatal);
    let (crashed, on) = (crash.and_then(stamp), crash.and_then(thread));
    e.loader
        .lines()
        .filter(|l| made_graphics(l, on))
        .any(|l| match (crashed, stamp(l)) {
            (Some(crashed), Some(at)) => at <= crashed,
            _ => true,
        })
}

fn made_graphics(line: &str, crashed_on: Option<u32>) -> bool {
    let probe = line.contains("probe device made");
    let made = probe
        || GRAPHICS_STARTED.iter().any(|m| line.contains(m))
        || (line.contains("[d3d12] swapchain ") && line.contains(" created through "));
    let core = probe || line.contains("the core's own");
    made && (!core || (crashed_on.is_some() && thread(line) == crashed_on))
}

/// The files the crash's nearest frames are in that were loaded from the game folder, lower case and relative to
/// it, by the crash report's stack addresses and loaded modules. A module's name alone does not tell: Windows,
/// DXVK and the game ship DLLs named like the mods'.
fn game_folder_frames(report: &str) -> Vec<String> {
    let mut section = "";
    let mut frames = Vec::new();
    let mut modules: Vec<(u64, u64, String)> = Vec::new();
    for line in report.lines() {
        if let Some(name) = line.strip_prefix("== ") {
            section = name;
        } else if section.starts_with("Stack (") {
            let mut words = line.split_whitespace();
            if words.next().is_some_and(|w| w.starts_with('#'))
                && let Some(address) = words.next().and_then(|w| u64::from_str_radix(w, 16).ok())
            {
                frames.push(address);
            }
        } else if section.starts_with("Loaded modules")
            && let Some((range, rest)) = line.split_once("  stamp ")
            && let Some((_, path)) = rest.split_once("  ")
        {
            let mut words = range.split_whitespace().map(|w| u64::from_str_radix(w, 16).ok());
            if let (Some(Some(base)), Some(Some(size))) = (words.next(), words.next()) {
                modules.push((base, base.saturating_add(size), path.trim().to_ascii_lowercase()));
            }
        }
    }
    let exe = format!("\\{}", crate::GAME_EXE.to_ascii_lowercase());
    let Some(game) = modules.iter().find_map(|(_, _, path)| path.strip_suffix(&exe)) else {
        return Vec::new();
    };
    frames
        .iter()
        .take(NEAR_FRAMES)
        .filter_map(|at| modules.iter().find(|(base, end, _)| (*base..*end).contains(at)))
        .filter_map(|(_, _, path)| path.strip_prefix(game)?.strip_prefix('\\'))
        .map(str::to_owned)
        .collect()
}

/// The graphics mods of the game folder whose own modules are at or near the fault: loaded from the mod's files in
/// the game folder, or named like nothing else is.
fn faulting_mods(c: &Crash) -> Vec<(&'static str, Vec<String>)> {
    let in_game = c
        .evidence
        .report
        .as_deref()
        .map(game_folder_frames)
        .unwrap_or_default();
    let at_fault = |file: &String| {
        let file = file.to_ascii_lowercase();
        in_game.iter().any(|path| {
            path.split('\\').next() == Some(file.as_str()) || path.rsplit('\\').next() == Some(file.as_str())
        }) || (distinctive(&file) && c.fatal.near().any(|m| m == file))
    };
    c.mods
        .iter()
        .filter(|(_, files)| files.iter().any(at_fault))
        .cloned()
        .collect()
}

/// Whether the crash is one a graphics mod could have a part in: in graphics code, or before the window opened
/// with the graphics already started. The first value is whether the window had opened.
fn during_graphics(c: &Crash) -> Option<bool> {
    let started = crate::diagnostics::launch::LoaderSeen::scan(&c.evidence.loader).window;
    let in_graphics = c.fatal.near().any(graphics);
    (in_graphics || (!started && graphics_started(c))).then_some(started)
}

pub(super) fn graphics_mod_crash(c: &Crash) -> Option<Diagnosis> {
    let mods = faulting_mods(c);
    if mods.is_empty() {
        return None;
    }
    let when = if crate::diagnostics::launch::LoaderSeen::scan(&c.evidence.loader).window {
        "in its graphics code"
    } else {
        "while it was setting up its graphics, before its window opened"
    };
    Some(Diagnosis {
        id: "graphics_mods",
        title: format!("{} in your game folder crashed F1 25", tools(&mods)),
        what: format!(
            "Your F1 25 folder has {} installed. It changes how F1 25 draws, and F1 25 crashed {when}.",
            tools(&mods)
        ),
        steps: vec![
            move_out(&mods),
            VERIFY.to_owned(),
            "Press Play. If F1 25 starts, you can put the files back one at a time to find the one that breaks \
             it."
                .to_owned(),
        ],
    })
}

/// For a graphics crash nothing else explains, with graphics mods installed that are not at the fault.
pub(super) fn graphics_mods_installed(c: &Crash) -> Option<Diagnosis> {
    let mods = &c.mods;
    if mods.is_empty() {
        return None;
    }
    let doing = if during_graphics(c)? {
        "drawing"
    } else {
        "setting up its graphics"
    };
    Some(Diagnosis {
        id: "graphics_mods_installed",
        title: format!("F1 25 crashed while {doing}, with {} installed", tools(mods)),
        what: format!(
            "Your F1 25 folder has {} installed, which changes how F1 25 draws. Nothing in this crash shows that \
             it caused it.",
            tools(mods)
        ),
        steps: vec![
            format!(
                "If it keeps happening, try without these files. {}",
                move_out(mods)
            ),
            VERIFY.to_owned(),
        ],
    })
}

pub(super) fn driver_crash(c: &Crash) -> Option<Diagnosis> {
    let module = c.fatal.module.as_deref().filter(|_| c.on_windows)?;
    let (_, vendor) = DRIVERS.iter().find(|(p, _)| module.starts_with(p))?;
    Some(Diagnosis {
        id: "graphics_driver",
        title: format!("F1 25 crashed inside your {vendor} graphics driver"),
        what: format!("The crash happened in {module}, part of the {vendor} graphics driver."),
        steps: driver_steps(),
    })
}

/// The start of the name of the library behind NVIDIA Smooth Motion.
pub(super) const SMOOTH_MOTION: &str = "nvpresent";

/// The crash in Streamline as the game starts its graphics with NVIDIA Smooth Motion and its own frame generation
/// both on: Smooth Motion's library and DLSS Frame Generation's are both on the stack.
pub(super) fn two_frame_generations(c: &Crash) -> Option<Diagnosis> {
    let f = &c.fatal;
    let on_stack = |prefix: &str| f.stack.iter().any(|m| m.starts_with(prefix));
    let streamline = f.module.as_deref().is_some_and(|m| m.starts_with("sl."));
    if !(streamline && on_stack(SMOOTH_MOTION) && on_stack("sl.dlss_g") && frame_gen_on(&c.evidence.loader)) {
        return None;
    }
    Some(Diagnosis {
        id: "two_frame_generations",
        title: "F1 25 probably crashed because two kinds of frame generation were on".to_owned(),
        what: "NVIDIA Smooth Motion and F1 25's own Frame Generation were both on, and F1 25 crashed in their code. \
               In the crashes like this that we have seen, F1 25 closed each time it started."
            .to_owned(),
        steps: vec![
            "Turn off one of the two: Smooth Motion for F1 25 in the NVIDIA app, or Frame Generation in F1 25's \
             graphics settings. F1 25 may close before you reach its settings, so try Smooth Motion first."
                .to_owned(),
            "Press Play again.".to_owned(),
        ],
    })
}

pub(super) fn frame_generation_crash(c: &Crash) -> Option<Diagnosis> {
    let e = c.evidence;
    let module = c.fatal.module.as_deref()?;
    let (_, what) = FRAME_GEN.iter().find(|(p, _)| module.starts_with(p))?;
    let overlay = SessionOverlay::scan(&e.loader).unwrap_or_default();
    let mut steps = vec![format!(
        "Turn off {what} in F1 25's graphics settings, then play again."
    )];
    let mut also = String::new();
    if overlay.drew && !painters(e, &overlay).is_empty() {
        let addons = list(&painters(e, &overlay));
        also = format!(
            " Swofty's in-game overlay was drawing for {addons} at the time, and it is experimental."
        );
        steps.insert(0, format!("Turn off {addons} in your profile."));
    }
    steps.push("Update your graphics driver.".to_owned());
    Some(Diagnosis {
        id: "frame_generation",
        title: format!("F1 25 crashed in {what}"),
        what: format!("The crash happened in {module}, the game's {what} code.{also}"),
        steps,
    })
}
