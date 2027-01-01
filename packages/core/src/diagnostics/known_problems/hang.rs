use std::collections::BTreeMap;

use crate::diagnostics::memory_end::NEARLY_FULL;

use super::Diagnosis;
use super::crash_record::{Fatal, crash_lines, module_at, raw_crash_lines, record_at, stamp, thread};
use super::evidence::Evidence;
use super::graphics::{DRIVERS, FRAME_GEN, FRAME_GEN_OFF, SMOOTH_MOTION, driver_steps, move_out, tools};
use super::memory::{commit_percent, graphics_memory_over, page_file_step};
use super::stall::boot_stall;
use super::wording::{SEND_LOGS, name};

/// F1 25's hang watchdog limit in milliseconds, which it holds in r15 when it
/// closes the game.
pub(super) const WATCHDOG_MS: &str = "r15=0000000000007530";

/// How long before the watchdog fired the game had surely stopped moving on.
pub(super) const STALL_SECS: f64 = 28.0;

/// The earliest before the watchdog fired that the freeze can have started.
pub(super) const FREEZE_SECS: f64 = 36.0;

/// The least time between two log lines of one addon on one thread, across
/// the freeze, that counts as the addon keeping that thread busy.
pub(super) const BUSY_GAP_SECS: f64 = 20.0;

/// The lines an addon logs in the stalled time to count as the one busy.
pub(super) const BUSY_LINES: usize = 5;

/// Whether the game's own hang watchdog closed it: it writes to address 1
/// with its 30 s limit in r15.
pub(super) fn hang_watchdog(e: &Evidence, f: &Fatal) -> bool {
    let trap = |lines: &mut dyn Iterator<Item = &str>| {
        let (mut write, mut rax, mut limit) = (false, false, false);
        for l in lines {
            let t = l.trim_start();
            write |= t == "writing 0x1" || t.starts_with("writing 0x1:");
            rax |= t.starts_with("rax=0000000000000001 ");
            limit |= l.contains(WATCHDOG_MS);
        }
        write && rax && limit
    };
    let report = e.report.as_deref().is_some_and(|r| {
        let mut section = "";
        trap(&mut r.lines().filter(|l| {
            if let Some(name) = l.strip_prefix("== ") {
                section = name;
            }
            section == "Exception" || section == "Registers"
        }))
    });
    trap(&mut f.record.iter().map(String::as_str)) || report
}

/// The addon that kept a game thread busy while the game froze: one whose
/// consecutive lines on a thread are far apart across the stall, or the one
/// that logged the most in it.
pub(super) fn busy_addon(e: &Evidence, f: &Fatal, built_in: bool) -> Option<String> {
    let end = stamp(raw_crash_lines(&e.loader).get(f.at?)?)?;
    let ids: Vec<&String> = if e.enabled.is_empty() {
        e.names.keys().collect()
    } else {
        e.enabled.iter().collect()
    };
    let ids: Vec<&String> = ids
        .into_iter()
        .filter(|id| e.builtin.contains(*id) == built_in)
        .collect();
    let addon_of = |rest: &str| -> Option<&String> {
        let tag = rest.strip_prefix('[')?.split(']').next()?;
        if let Some((_, api)) = rest.split_once("] api: ") {
            let id = api.split(' ').next()?;
            return ids.iter().find(|i| i.as_str() == id).copied();
        }
        ids.iter()
            .find(|id| id.as_str() == tag || id.rsplit('.').next() == Some(tag))
            .copied()
    };
    let mut counts: BTreeMap<&String, usize> = BTreeMap::new();
    let mut last: BTreeMap<&str, (f64, &String)> = BTreeMap::new();
    let mut gap = None;
    for line in e.loader.lines() {
        let Some(t) = stamp(line) else { continue };
        if t > end {
            break;
        }
        let Some((thread, rest)) = line.get(24..).and_then(|r| r.split_once("] ")) else {
            continue;
        };
        match addon_of(rest) {
            Some(a) => {
                if t >= end - STALL_SECS {
                    *counts.entry(a).or_default() += 1;
                    if last
                        .get(thread)
                        .is_some_and(|(at, b)| *b == a && t - at > BUSY_GAP_SECS && end - at <= FREEZE_SECS)
                    {
                        gap = Some(a);
                    }
                }
                last.insert(thread, (t, a));
            }
            None => {
                last.remove(thread);
            }
        }
    }
    gap.or_else(|| {
        counts
            .into_iter()
            .filter(|(_, n)| *n >= BUSY_LINES)
            .max_by_key(|(_, n)| *n)
            .map(|(a, _)| a)
    })
    .cloned()
}

/// A graphics driver error the game hit in the minute before it froze: the
/// module, its vendor and the frame generation on its stack.
pub(super) fn driver_error_before(
    e: &Evidence,
    f: &Fatal,
) -> Option<(String, &'static str, Option<&'static str>)> {
    let at = f.at?;
    let crash = crash_lines(&e.loader);
    let raw = raw_crash_lines(&e.loader);
    let end = stamp(raw.get(at)?)?;
    (0..at).rev().find_map(|i| {
        let l = crash[i];
        if !l.contains("first-chance") || stamp(raw[i]).is_none_or(|t| end - t > 2.0 * STALL_SECS) {
            return None;
        }
        let module = module_at(&l[l.find(" at ")? + 4..])?;
        let vendor = DRIVERS.iter().find(|(p, _)| module.starts_with(p))?.1;
        let frame_gen = record_at(&crash, i)
            .filter_map(module_at)
            .find_map(|m| FRAME_GEN.iter().find(|(p, _)| m.starts_with(p)).map(|(_, w)| *w));
        Some((module, vendor, frame_gen))
    })
}

fn graphics_mods_note(mods: &[(&'static str, Vec<String>)]) -> String {
    format!(
        " Your game folder has {} installed, which hooks F1 25's graphics.",
        tools(mods)
    )
}

/// AMD's frame generation DLL, which FSR frame generation presents F1 25's frames through.
const FSR_FRAME_GEN: &str = "amd_fidelityfx_dx12";

/// The Windows modules a thread can be waiting in for the code that called them.
const WAITS: &[&str] = &[
    "ntdll.dll",
    "kernelbase.dll",
    "kernel32.dll",
    "d3d12.dll",
    "d3d12core.dll",
];

/// Whether the crash report shows the thread that presents the game's frames, which the watchdog waits for,
/// inside AMD's frame generation. That thread is the one that created the frame generation swapchain.
pub(super) fn stuck_in_fsr_frame_gen(e: &Evidence) -> bool {
    let presenter = e
        .loader
        .lines()
        .rev()
        .find(|l| {
            l.contains("[d3d12] swapchain ")
                && l.contains(" created through ")
                && l.contains(&format!("frame generation: {FSR_FRAME_GEN}"))
        })
        .and_then(thread);
    let (Some(presenter), Some(report)) = (presenter, e.report.as_deref()) else {
        return false;
    };
    let head = format!("  thread {presenter}, ");
    report
        .lines()
        .skip_while(|l| *l != "== Threads")
        .skip_while(|l| !l.starts_with(&head))
        .skip(1)
        .take_while(|l| l.trim_start().starts_with('#'))
        .filter_map(module_at)
        .find(|m| !WAITS.contains(&m.as_str()))
        .is_some_and(|m| m.starts_with(FSR_FRAME_GEN))
}

/// Whether the crash report shows the freeze with NVIDIA Smooth Motion: its pacer thread is stopped in a window call
/// that DXGI makes, while another thread waits in its library.
pub(super) fn stuck_in_smooth_motion(e: &Evidence) -> bool {
    let Some(report) = e.report.as_deref() else {
        return false;
    };
    let mut threads: Vec<(bool, Vec<String>)> = Vec::new();
    for l in report
        .lines()
        .skip_while(|l| *l != "== Threads")
        .skip(1)
        .take_while(|l| !l.starts_with("== "))
    {
        if l.starts_with("  thread ") {
            threads.push((l.contains("\"nvp."), Vec::new()));
        } else if l.trim_start().starts_with('#')
            && let Some((_, modules)) = threads.last_mut()
        {
            modules.extend(module_at(l));
        }
    }
    let stopped = threads.iter().any(|(own, modules)| {
        *own && modules.first().is_some_and(|m| m == "win32u.dll") && modules.iter().any(|m| m == "dxgi.dll")
    });
    let waits = threads.iter().any(|(own, modules)| {
        !own && modules
            .iter()
            .find(|m| !WAITS.contains(&m.as_str()))
            .is_some_and(|m| m.starts_with(SMOOTH_MOTION))
    });
    stopped && waits
}

/// The number and PCI vendor of each graphics card in the log's `[system]` lines, without Windows' software adapter.
fn graphics_cards(loader: &str) -> Vec<(&str, &str)> {
    loader
        .lines()
        .filter(|l| !l.contains("software adapter"))
        .filter_map(|l| {
            let (index, rest) = l.split_once("[system] gpu ")?.1.split_once(": ")?;
            let vendor = rest.split_once("(vendor ")?.1.split(' ').next()?;
            Some((index, vendor))
        })
        .collect()
}

/// Whether F1 25 renders on an AMD graphics card. The newest `[perf]` minute line about a card names the one the
/// game's swapchain is on; without one, every card in the PC has to be AMD.
pub(super) fn renders_on_amd(e: &Evidence) -> bool {
    let cards = graphics_cards(&e.loader);
    let used = e.loader.lines().rev().find_map(|l| {
        let (_, rest) = l.split_once("[perf] last ")?;
        Some(rest.split_once(" s: gpu ")?.1.split_once(": ")?.0)
    });
    let mut vendors = cards
        .iter()
        .filter(|(index, _)| used.is_none_or(|u| u == *index))
        .map(|(_, vendor)| *vendor)
        .peekable();
    vendors.peek().is_some() && vendors.all(|v| v == "0x1002")
}

fn driver_error_note(module: &str, vendor: &str, frame_gen: Option<&str>) -> String {
    let during = frame_gen.map(|w| format!(" during {w}")).unwrap_or_default();
    format!(" Just before, F1 25 hit an error in {module}, part of the {vendor} graphics driver{during}.")
}

/// The freeze in AMD's frame generation ([`stuck_in_fsr_frame_gen`]).
fn frame_gen_hang(e: &Evidence, f: &Fatal) -> Diagnosis {
    let off = e
        .loader
        .lines()
        .rev()
        .find(|l| l.contains("[overlay] the game's hardware settings"))
        .is_some_and(|l| l.contains("have frame generation off"));
    let mut what =
        "F1 25 stopped responding for 30 seconds while it waited in AMD's frame generation code, so its \
                    own watchdog closed it."
            .to_owned();
    let mut steps = Vec::new();
    if off {
        what.push_str(" Frame Generation is off in your graphics settings, but F1 25 still used that code.");
        steps.push("Restart F1 25 and play again.".to_owned());
    } else {
        steps.push("Turn Frame Generation off in F1 25's graphics settings, then restart F1 25.".to_owned());
        if renders_on_amd(e) {
            what.push_str(
                " On AMD graphics cards F1 25 can use that code even with Frame Generation off, so turning it off \
                 may not stop the freeze.",
            );
        }
    }
    let over = graphics_memory_over(e);
    if over {
        what.push_str(" F1 25 was also using more graphics memory than Windows gave it.");
        steps.push("Set Texture Quality one step lower in F1 25's graphics settings.".to_owned());
    }
    if let Some(percent) = commit_percent(e).filter(|p| *p >= 90) {
        what.push_str(&format!(" Windows had {percent}% of its memory limit in use."));
        steps.push("Close other programs while you play.".to_owned());
    }
    if let Some((module, vendor, frame_gen)) = driver_error_before(e, f) {
        what.push_str(&driver_error_note(&module, vendor, frame_gen));
        steps.extend(driver_steps().into_iter().filter(|s| {
            !s.starts_with("Turn off frame generation") && !(over && s.contains("lower Texture Quality"))
        }));
    }
    if off {
        steps.push(SEND_LOGS.to_owned());
    }
    Diagnosis {
        id: "hang_frame_generation",
        title: "F1 25 froze in frame generation and closed itself".to_owned(),
        what,
        steps,
    }
}

/// The freeze with NVIDIA Smooth Motion ([`stuck_in_smooth_motion`]).
fn smooth_motion_hang() -> Diagnosis {
    Diagnosis {
        id: "hang_smooth_motion",
        title: "F1 25 froze and closed itself, probably because of NVIDIA Smooth Motion".to_owned(),
        what: "F1 25 stopped responding, so its own watchdog closed it. When it closed, F1 25 was waiting for NVIDIA \
               Smooth Motion, and Smooth Motion was stopped while it changed F1 25's window."
            .to_owned(),
        steps: vec![
            "Turn off Smooth Motion for F1 25 in the NVIDIA app, then restart F1 25.".to_owned(),
            SEND_LOGS.to_owned(),
        ],
    }
}

pub(super) fn hang(
    e: &Evidence,
    f: &Fatal,
    mods: &[(&'static str, Vec<String>)],
    on_windows: bool,
) -> Diagnosis {
    let known = if stuck_in_fsr_frame_gen(e) {
        Some(frame_gen_hang(e, f))
    } else {
        stuck_in_smooth_motion(e).then(smooth_motion_hang)
    };
    if let Some(mut d) = known {
        if !mods.is_empty() {
            d.what.push_str(&graphics_mods_note(mods));
            d.steps.push(move_out(mods));
        }
        return d;
    }
    let mut what =
        "F1 25 stopped responding for 30 seconds, so its own watchdog closed it. It froze rather than \
                    crashed."
            .to_owned();
    let mut steps = Vec::new();
    if let Some(addon) = busy_addon(e, f, false) {
        let addon = name(e, &addon);
        what.push_str(&format!(" {addon} kept the game busy while it froze."));
        steps.push(format!("Turn off {addon} in your profile, then play again."));
    } else if let Some(addon) = busy_addon(e, f, true) {
        let addon = name(e, &addon);
        what.push_str(&format!(
            " The freeze happened inside the launcher's own code ({addon}, which is built in and can't be turned off)."
        ));
        steps.push(SEND_LOGS.to_owned());
    } else if let Some((addon, _)) = boot_stall(e) {
        what.push_str(&format!(
            " It never got past Loading... after Press any button, which {addon} is known to cause."
        ));
        steps.push(format!("Turn off {addon} in your profile, then play again."));
    } else if let Some((module, vendor, frame_gen)) = driver_error_before(e, f) {
        what.push_str(&driver_error_note(&module, vendor, frame_gen));
        if frame_gen.is_some() {
            steps.push(FRAME_GEN_OFF.to_owned());
        }
        steps.extend(
            driver_steps()
                .into_iter()
                .filter(|s| frame_gen.is_none() || !s.starts_with("Turn off frame generation")),
        );
    }
    if !mods.is_empty() {
        what.push_str(&graphics_mods_note(mods));
        steps.insert(0, move_out(mods));
    }
    if steps.is_empty() {
        steps.push(
            "Press Play again. If F1 25 freezes at the same place again, turn off the addons you turned on last."
                .to_owned(),
        );
        steps.push(
            "Close other programs while you play, especially ones that record or draw over the screen."
                .to_owned(),
        );
    }
    if let Some(percent) = commit_percent(e).filter(|p| *p >= NEARLY_FULL) {
        what.push_str(&format!(
            " Windows was nearly out of memory: it had {percent}% of its memory limit in use at the last check."
        ));
        if on_windows {
            steps.push(page_file_step(e));
        }
    }
    Diagnosis {
        id: "hang_watchdog",
        title: "F1 25 froze and closed itself".to_owned(),
        what,
        steps,
    }
}
