//! Crashes a season, career or car addon's own data causes, each seen in game with a season addon and traced to one
//! data rule it broke. The fault addresses are listed for Steam build 26566308 (1.0.145) and for the older KB build
//! where it is known; an address seen on only one of them was found on the other by a unique byte match of the code
//! around it. The addresses on the EA app's 1.0.145 were read the same way from the running game's code: the function
//! around each is the same there, instruction for instruction. [`OWN_SETUP_MODE_AT`] and [`STANDINGS_PRESET_AT`] have
//! none, so those crashes fall through to the other rules on the EA app.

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
/// 1.0.145 (fn 0x140c154f0 + 0x28b), KB, then EA app 1.0.145.
pub(super) const EMPTY_SETUP_TAB_AT: [u64; 3] = [0xc1577b, 0xc14cbb, 0xc140cb];

/// One crash on a database row an addon added or pointed at: the fault addresses on Steam 1.0.145, on KB and on EA
/// app 1.0.145, and what the player reads. The game looks a row or one of its keys up by name, tests the result for
/// null and reads through it, so what faults is a value that is neither null nor a pointer. A missing row or key
/// most likely put it there; a bad reference in the one field read at that address fails the same way.
pub(super) struct RowCrash {
    pub id: &'static str,
    pub at: [u64; 3],
    /// When the game crashes, as in "while it loaded its database".
    pub when: &'static str,
    /// What the addon's data lacks.
    pub cause: &'static str,
    /// What its author has to change.
    pub fix: &'static str,
}

/// `Team_Load_Recognition` (fn 0x141060f00, KB 0x141060240): the career recognition rows of a team without a career
/// slot. Seen with a 13th team; the same addon without that one row reached the main menu.
pub(super) const RECOGNITION_TEAM: RowCrash = RowCrash {
    id: "season_recognition_team",
    at: [0x1062e36, 0x1062176, 0x105d086],
    when: "while it loaded its database, before the main menu",
    cause: "a recognition row (recognition.RecognitionDataGroup, team_modifiers) for a team that has no place in the \
            career",
    fix: "Ask its author to give recognition team_modifiers rows only to the teams of the career's own list.",
};

/// `Sess_Parse_EntrantTemplateRef` (fn 0x1424dffe0, KB 0x1424de3e0): an entrant reference to a row nobody adds. Adding
/// the missing row ended the crash.
pub(super) const ENTRANT_REFERENCE: RowCrash = RowCrash {
    id: "season_entrant_reference",
    at: [0x24e0016, 0x24de416, 0x24d9396],
    when: "while it loaded its database, before the main menu",
    cause: "a driver pool or entrant list that refers to an entrant (entrant_reference) no row has",
    fix: "Ask its author to add a row for every entrant the season's pools and lists refer to.",
};

/// `Ai_Build_DataFileNamesFromRow` (fn 0x140611c70, KB 0x140611c30) under `Sess_Loader_CollectVehicleAssetGroups`: a
/// vehicle package folder of an addon's own without its table in `ai.asset_data`. Adding the table ended the crash.
pub(super) const AI_ASSET_DATA: RowCrash = RowCrash {
    id: "season_ai_asset_data",
    at: [0x611d12, 0x611cd2, 0x612722],
    when: "as the session loaded its cars",
    cause: "cars in a vehicle package folder of their own without the folder's AI table (ai.asset_data.<folder>)",
    fix: "Ask its author to add an ai.asset_data table for the folder, with one row for every car in it.",
};

/// `Career_ActivityOnTrackCutscene_BuildFromGdb` (fn 0x141279460, KB 0x141278e20): an activity row copied without all of
/// its source's keys. The same row with all 17 keys ended the crash.
pub(super) const ACTIVITY_KEYS: RowCrash = RowCrash {
    id: "season_activity_keys",
    at: [0x12797c0, 0x1279180, 0x1273a10],
    when: "while it loaded its database, before the main menu",
    cause: "a career event row (schedule.activities.activity_on_track_cutscene) that lacks some of the keys \
            its stock rows have",
    fix: "Ask its author to copy every key of the stock row (list them with swofty db), nested ones included.",
};

/// `Ent_EntrantsSystem_LoadDriverRecordsFromGdb` (fn 0x142465740, KB 0x142463b40): a driver row copied without all of
/// its source's keys, the rev lights configuration first. The cause is read from the code and the copied keys, not from a run with the keys added.
pub(super) const DRIVER_KEYS: RowCrash = RowCrash {
    id: "season_driver_keys",
    at: [0x24679d2, 0x2465dd2, 0x2460d52],
    when: "while it loaded its database, before the main menu",
    cause: "most likely a driver row (entrants.drivers) that lacks some of the keys its stock rows have, such as \
            rev_lights_configuration",
    fix: "Ask its author to list the full names of the rev_lights_configuration and date_of_birth keys in the \
          fields of the op file, then build the addon again.",
};

pub(super) const ROW_CRASHES: [&RowCrash; 5] = [
    &RECOGNITION_TEAM,
    &ENTRANT_REFERENCE,
    &AI_ASSET_DATA,
    &ACTIVITY_KEYS,
    &DRIVER_KEYS,
];

/// Where the game's animation sampler (`Ne_NeAnimPacketL3fp16ntk_SampleConstantTracksMasked`) writes past a driver's
/// joints when the head and the suit of the driver use different bodies: Steam 1.0.145, KB, then EA app 1.0.145. Seen
/// three times as the grid loaded; giving the drivers a head with the suit's body ended the crash.
pub(super) const DRIVER_BODY_AT: [u64; 3] = [0x3a3deb2, 0x3a3b8e2, 0x3a2aed2];

/// The access of [`DRIVER_BODY_AT`]'s fault. The sampler also faults there on other data, which another address tells.
pub(super) const DRIVER_BODY_WRITE: &str = "writing 0x12f0";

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

pub(super) fn row_crash(f: &Fatal) -> Option<&'static RowCrash> {
    ROW_CRASHES.into_iter().find(|c| faulted_at(f, &c.at))
}

pub(super) fn row_data(c: &RowCrash) -> Diagnosis {
    Diagnosis {
        id: c.id,
        title: "A season or car addon's database rows crashed F1 25".to_owned(),
        what: format!("F1 25 crashed {}. An addon has {}.", c.when, c.cause),
        steps: vec![
            "Turn off the season or car addon you added or updated last, and press Play again.".to_owned(),
            c.fix.to_owned(),
            SEND_LOGS.to_owned(),
        ],
    }
}

pub(super) fn driver_body_crash(f: &Fatal) -> bool {
    faulted_at(f, &DRIVER_BODY_AT) && f.record.iter().any(|l| l.trim_end().ends_with(DRIVER_BODY_WRITE))
}

pub(super) fn driver_body() -> Diagnosis {
    Diagnosis {
        id: "season_driver_body",
        title: "A driver's head and suit don't fit together".to_owned(),
        what: "F1 25 crashed as it loaded the drivers of a race. This crash comes when a season gives a driver a race \
               suit made for its own body model and a head made for another one, such as a stock head."
            .to_owned(),
        steps: vec![
            "Turn off the season or driver addon you raced with, or update it, and press Play again.".to_owned(),
            "Ask its author to give every driver of the season a head with the same body as the suit, placeholders and \
             reserve drivers included."
                .to_owned(),
            SEND_LOGS.to_owned(),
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
    if let Some(c) = row_crash(f) {
        return Some(row_data(c));
    }
    if driver_body_crash(f) {
        return Some(driver_body());
    }
    if empty_setup_tab_crash(f) {
        return Some(empty_setup_tab(e, f));
    }
    let (code, message) = heap_error(e)?;
    race_heap_full(code, &message).then(race_heap)
}
