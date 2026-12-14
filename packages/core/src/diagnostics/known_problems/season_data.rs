//! Crashes a season, career or car addon's own data causes, each seen in game with a season addon and traced to one
//! data rule it broke. The fault addresses are listed for Steam build 26566308 (1.0.145) and for the older KB build
//! where it is known; an address seen on only one of them was found on the other by a unique byte match of the code
//! around it. The EA app's builds are not mapped, so a crash there falls through to the other rules.

use super::Diagnosis;
use super::crash_record::{Fatal, crash_time, frame_rva, stamp};
use super::evidence::Evidence;
use super::memory::heap_error;
use super::wording::{SEND_LOGS, name};

/// The shared setup mode Swofty's core adds for every addon car.
const SHARED_SETUP_MODE: &str = crate::addons::builtin::CORE_MODE;

/// Where the session start faults, right after the core's `Sess_Setup_VehicleComponents` trace, when the cars of the
/// session use a setup mode an addon added for itself (`mov r8, [rdx+0x10]`, reading -1): Steam 1.0.145, then KB
/// (`Game_GameModule_OnSessionEnter`, fn 0x14aafc7b0).
pub(super) const OWN_SETUP_MODE_AT: [u64; 2] = [0xa7b6674, 0xaafc834];

/// Where Team HQ's standings and trophies tab faults (Steam 1.0.145 fn 0x14a7c40c0) when it reads a standings preset
/// past the game's preset list: two faults on Steam 1.0.145 (`reading 0x10`, `reading 0xffffffffffffffff`, the read
/// changes with the memory behind the list), then the second on KB.
pub(super) const STANDINGS_PRESET_AT: [u64; 3] = [0xa7c41eb, 0xa7c4225, 0xab01ec5];

/// Where `Game_CarSetupVm_BuildSetupGroupList` reads a slider index past the tab's rows (`mov rcx, [rsi+r15+0x90]`):
/// its loop reads the first index before it tests the count, so a tab built with no rows reads past them. Steam
/// 1.0.145 (fn 0x140c154f0 + 0x28b), then KB.
pub(super) const EMPTY_SETUP_TAB_AT: [u64; 2] = [0xc1577b, 0xc14cbb];

/// The core's line as a setup layout's scope starts, as in `[setups] layout vmknolle.season-1950/f50_setup entered:`.
pub(super) const LAYOUT_ENTERED: &str = "[setups] layout ";

/// The race heap's name in the game's heap error.
pub(super) const RACE_HEAP: &str = "'RACE'";

/// Whether F1 25 faulted at one of `rvas` of its own code, as the nearest stack frame.
fn faulted_at(f: &Fatal, rvas: &[u64]) -> bool {
    f.module.as_deref() == Some("f1_25.exe")
        && f.frames
            .first()
            .and_then(|l| frame_rva(l))
            .is_some_and(|rva| rvas.contains(&rva))
}

pub(super) fn own_setup_mode_crash(f: &Fatal) -> bool {
    faulted_at(f, &OWN_SETUP_MODE_AT)
}

pub(super) fn own_setup_mode() -> Diagnosis {
    Diagnosis {
        id: "season_own_setup_mode",
        title: "A season's own setup mode crashed F1 25 as the session started".to_owned(),
        what: format!(
            "F1 25 crashed as the session started, right after it set up the cars. This crash comes when a season \
             or car addon gives its cars a setup mode of its own (game_setup_modes and entrant_setup_modes) \
             instead of the shared {SHARED_SETUP_MODE} mode."
        ),
        steps: vec![
            "Turn off the season or car addon you raced with, or update it, and press Play again.".to_owned(),
            format!(
                "Ask its author to build the season with the shared setup mode {SHARED_SETUP_MODE} instead of its \
                 own."
            ),
        ],
    }
}

pub(super) fn standings_preset_crash(f: &Fatal) -> bool {
    faulted_at(f, &STANDINGS_PRESET_AT)
}

pub(super) fn standings_preset() -> Diagnosis {
    Diagnosis {
        id: "career_standings_preset",
        title: "A career's standings preset likely crashed F1 25 in Team HQ".to_owned(),
        what: "F1 25 crashed as Team HQ opened its standings and trophies tab. The likely cause is a standings \
               preset (session_standing_preset) that a career or season addon adds with a stat_id other than its \
               row number: the game finds a preset by its stat_id without checking it, so it reads past the \
               presets."
            .to_owned(),
        steps: vec![
            "Turn off the career or season addon this career was started with, and press Play again.".to_owned(),
            "Ask its author to give every session_standing_preset row it adds a stat_id equal to the row's index."
                .to_owned(),
            SEND_LOGS.to_owned(),
        ],
    }
}

pub(super) fn empty_setup_tab_crash(f: &Fatal) -> bool {
    faulted_at(f, &EMPTY_SETUP_TAB_AT)
}

/// The addon whose setup layout the core entered last before the crash, from its [`LAYOUT_ENTERED`] line.
pub(super) fn entered_layout_addon(e: &Evidence, f: &Fatal) -> Option<String> {
    let end = crash_time(e, f);
    e.loader
        .lines()
        .rev()
        .filter(|l| end.is_none_or(|end| stamp(l).is_none_or(|t| t <= end)))
        .find_map(|l| {
            let rest = &l[l.find(LAYOUT_ENTERED)? + LAYOUT_ENTERED.len()..];
            let (id, _) = rest.split_once(" entered")?;
            let (addon, _) = id.split_once('/')?;
            (!addon.is_empty() && !addon.contains(' ')).then(|| addon.to_owned())
        })
}

pub(super) fn empty_setup_tab(e: &Evidence, f: &Fatal) -> Diagnosis {
    let addon = entered_layout_addon(e, f).map(|id| name(e, &id));
    let (title, off) = match &addon {
        Some(addon) => (
            format!("{addon}'s setup layout crashed F1 25"),
            format!("Turn {addon} off in your profile, or update it, and press Play again."),
        ),
        None => (
            "An addon's setup layout crashed F1 25".to_owned(),
            "Turn off the addon that changes the car setup screen, or update it, and press Play again."
                .to_owned(),
        ),
    };
    Diagnosis {
        id: "setup_layout_empty_tab",
        title,
        what: "F1 25 crashed as it built the car setup screen. The addon's setup layout (setup.layout) leaves a \
               setup tab with no rows, and the game can't build a tab without one."
            .to_owned(),
        steps: vec![
            off,
            "Ask its author to give every tab of the setup layout at least one row; a row the season locks can fill \
             a tab it doesn't use."
                .to_owned(),
        ],
    }
}

/// Whether the game ended on its race heap filling up (`Ne heap error 0xc in heap 'RACE'`).
pub(super) fn race_heap_full(code: u32, message: &str) -> bool {
    code == 0xc && message.contains(RACE_HEAP)
}

pub(super) fn race_heap() -> Diagnosis {
    Diagnosis {
        id: "race_heap",
        title: "F1 25 ran out of memory for the drivers of a race".to_owned(),
        what: "F1 25 keeps a fixed amount of memory for the cars and drivers of a race (its RACE heap), and it \
               filled up as the session loaded, so the game closed. Addons that give drivers their own heads, \
               helmets or name textures use a lot of it. It is a limit in the game, not your PC's memory: the game \
               gives it 20 MiB, and Swofty's core raises that to 64 MiB."
            .to_owned(),
        steps: vec![
            "Give the heap more room: in Swofty's config.json, set SWOFTY_RACE_HEAP_MB to 128 or 256 (up to 512) \
             under \"env\" in \"launch\", and press Play again."
                .to_owned(),
            "Turn off some of the addons that give drivers their own heads, helmets or name textures (season, \
             driver and helmet packs), and press Play again."
                .to_owned(),
            SEND_LOGS.to_owned(),
        ],
    }
}

/// The season data crash `e` ended with, when one of the rules here recognises it.
pub(super) fn season_data(e: &Evidence, f: &Fatal) -> Option<Diagnosis> {
    if own_setup_mode_crash(f) {
        return Some(own_setup_mode());
    }
    if standings_preset_crash(f) {
        return Some(standings_preset());
    }
    if empty_setup_tab_crash(f) {
        return Some(empty_setup_tab(e, f));
    }
    let (code, message) = heap_error(e)?;
    race_heap_full(code, &message).then(race_heap)
}
