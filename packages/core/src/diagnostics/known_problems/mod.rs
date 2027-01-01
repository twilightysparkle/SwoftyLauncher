//! Crash causes the Send Logs triage keeps finding, recognised from a crashed
//! session's own files: the `[crash]`, `[overlay]` and `[offline] module:`
//! lines of its loader.log, the crash report the core wrote, and the files in
//! the game folder. The launcher shows the cause and its fix when one of the
//! rules here matches, and Send Logs and the support Discord when none does.
//! An addon whose changes don't apply to an F1 25 older than the newest
//! update is recognised from the build's error, for the launch's failure.

mod broken_addons;
mod career;
mod coop_list;
mod crash_record;
mod dll_blocked;
mod dropped_addons;
mod evidence;
mod game_version;
mod graphics;
mod hang;
mod hooks;
mod logos;
mod memory;
mod overlay_rival;
mod package_ids;
mod render_slots;
mod saves;
mod season_data;
mod session_exit;
mod slow_init;
mod sound_bundle;
mod stall;
mod startup;
mod stuck_loading;
mod system;
mod track_data;
mod tyres;
pub mod weekend;
mod withdrawn;
mod wording;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use crate::diagnostics::{memory_end, start_memory};
use crate::session::SessionRecord;
use crate::store::Store;

use broken_addons::{
    aggressive_ai, aggressive_ai_crash, anim_clip_crash, anim_clip_nan, marshal_lights, marshal_lights_crash,
    pitlane, pitlane_crash, skip_cutscenes, skip_cutscenes_crash, td_wheel_off, td_wheel_off_anim,
    td_wheel_off_anim_crash, td_wheel_off_crash, tyre_curve_crash, tyre_curve_nan, unloaded_ai_line,
    unloaded_ai_line_crash,
};
pub use career::stuck_weekend;
use career::{
    calendar_event_missing, career_content_off, career_driver_missing, career_over_grid, career_track_crash,
    entrant_list_crash, imported_calendar_crash, imported_calendar_empty_season, missing_entrant_list,
    missing_track_stat, morph_driver_crash, null_vehicle_crash, race_driver_missing, retirement_driver_crash,
    sent_to_team_hq, sent_to_team_hq_crash, sequencer_record_crash, third_car_line, third_car_line_crash,
    weekends_track_crash, weekends_track_record_bad_index,
};
pub use coop_list::{NO_COOP_LIST, NO_ENTRANT_LIST, no_coop_list, no_entrant_list};
pub(crate) use crash_record::stamp as log_time;
use crash_record::{Fatal, fatal, loaded_modules, wine};
pub use dll_blocked::dll_blocked;
pub use dropped_addons::dropped_addons;
pub(crate) use evidence::read_perf;
pub use evidence::{Evidence, copy_capped, read_capped};
use evidence::{evidence, evidence_with};
pub use game_version::{LATEST_GAME_VERSION, older_game, outdated_exe, outdated_game};
use graphics::graphics_mods;
use hang::{hang, hang_watchdog};
pub use logos::unbuilt_logos;
pub use overlay_rival::hidden_overlay;
pub(crate) use package_ids::{DATABASE_FILE as PACKAGE_DATABASE_FILE, PACKAGE_TABLE};
pub use package_ids::{PACKAGE_ID_MAX, PackageIds};
pub use saves::unsaved_profile;
pub(crate) use slow_init::slow_start;
use stall::BOOT_STALL_SECS;
pub use stall::stalled;
pub(crate) use stall::{addon_stall, last_screen, perf_start_screen};
use system::{
    APP_CONTROL, app_control, hardware_settings, hardware_settings_crash, low_disk, low_disk_space,
    quit_fault, quit_fault_diagnosis,
};
pub use tyres::unplaced_tyres;
use withdrawn::{noted, withdrawn_crash};

/// The markers in a loader log that the notices computed after a run match on, for the lines Send Logs keeps
/// from a part of a long log it leaves out: the tyre check, the team logo cache, the Co-op career load that
/// was stopped, the profile save writes and load, the stuck weekend line, the game's fatal exception line,
/// the hang watchdog's register, the refused graphics memory line, and the lines of a start held for the save
/// and of the first load-stall report. Left out, because they are matched by their order or their count in
/// the whole log, not by one line: the weekend and session-load flow lines (a session load clears a stuck
/// weekend), the module, hardware and overlay lines (read from the start, which is always kept), the pitlane,
/// addon init timing and thread-stamp checks, and the indented lines of a crash record.
pub fn log_needles() -> &'static [&'static str] {
    &[
        tyres::TYRES_UNPLACED,
        logos::LOGOS_UNWRITABLE,
        coop_list::COOP_STOPPED,
        coop_list::LIST_STOPPED,
        saves::KEPT_WRITE_FAILED,
        saves::HIGHLIGHTS_PUT_BACK,
        stall::PROFILE_LOAD,
        weekend::NEVER_RAN,
        crash_record::FATAL_LINE,
        hang::WATCHDOG_MS,
        memory_end::HEAP_FAILURE,
        stuck_loading::HELD_FOR_SAVE,
        stuck_loading::STALL_REPORT,
    ]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnosis {
    /// A stable name for the rule that matched, for logs and Send Logs.
    pub id: &'static str,
    pub title: String,
    pub what: String,
    pub steps: Vec<String>,
}

impl Diagnosis {
    /// What happened, then its steps, as one paragraph.
    pub fn text(&self) -> String {
        std::iter::once(&self.what)
            .chain(&self.steps)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Whether Windows had no memory left: the game reported it, or a graphics allocation failed with less than
    /// 1 GB left, or with more left but nearly full, when the game was refused a whole graphics heap and
    /// its log doesn't show the graphics card over its budget. Any other has a title of its own and doesn't count.
    pub fn windows_ran_out(&self) -> bool {
        self.title == memory::WINDOWS_MEMORY
    }
}

/// The cause of the crash `session` ended with, when a rule recognises it.
pub fn crash(session: &SessionRecord, game: Option<&Path>, store: &Store) -> Option<Diagnosis> {
    let addons = store.addons().unwrap_or_default();
    let mut e = evidence_with(session, game, store, &addons).with_packed(store, &addons);
    e.full_drive = start_memory::full_drive();
    diagnose(&e)
}

/// Why `session`, which ended without a crash, never got going, when a rule
/// recognises it.
pub fn stall(session: &SessionRecord, game: Option<&Path>, store: &Store) -> Option<Diagnosis> {
    perf_start_screen(&read_perf(&session.dir)?).filter(|s| *s >= BOOT_STALL_SECS)?;
    stalled(&evidence(session, game, store))
}

/// The frame generation freeze the newest of `sessions`, newest first, ended in. Older sessions don't count.
pub(crate) fn newest_frame_generation_freeze(
    sessions: &[PathBuf],
    game: Option<&Path>,
    store: &Store,
) -> Option<Diagnosis> {
    let found = crash(&SessionRecord::read(sessions.first()?), game, store)?;
    (found.id == "frame_generation_freeze").then_some(found)
}

/// Why the career of `session`, which ended without a crash, can't go on: it
/// ended in a race weekend that started with no session run.
pub fn stuck(session: &SessionRecord, game: Option<&Path>, store: &Store) -> Option<Diagnosis> {
    stuck_weekend(&evidence(session, game, store))
}

/// Why `session`, which ended without a crash, ran with cars that had no
/// tyres, when its log names them.
pub fn tyres(session: &SessionRecord, game: Option<&Path>, store: &Store) -> Option<Diagnosis> {
    unplaced_tyres(&evidence(session, game, store))
}

/// Why `session`, which ended without a crash, ran without its addons' team
/// logos, when its log says the game could not write them.
pub fn logos(session: &SessionRecord, game: Option<&Path>, store: &Store) -> Option<Diagnosis> {
    let move_hint = game.map_or("", |g| {
        crate::game_folder::copies::move_hint(crate::install::Source::detect(g))
    });
    unbuilt_logos(
        &evidence(session, game, store),
        crate::platform::run_as_admin::elevated,
        move_hint,
    )
}

/// Why `session`, which ended without a crash, could not save the profile,
/// when its log says the kept careers could not be written back.
pub fn saves(session: &SessionRecord, game: Option<&Path>, store: &Store) -> Option<Diagnosis> {
    unsaved_profile(&evidence(session, game, store))
}

/// Why `session`, which ended without a crash, drew no overlay, when its log says RivaTuner Statistics Server
/// held the game's Present while an overlay addon was on.
pub fn overlay_hidden(session: &SessionRecord, game: Option<&Path>, store: &Store) -> Option<Diagnosis> {
    let addons = store.addons().unwrap_or_default();
    let e = evidence_with(session, game, store, &addons);
    let painters: Vec<String> = e
        .enabled
        .iter()
        .filter_map(|id| addons.get(id))
        .filter(|m| crate::diagnostics::overlay_guard::draws_over_the_game(m))
        .map(|m| m.name.clone())
        .collect();
    hidden_overlay(&e, &painters)
}

/// Which addons' hooks the core left out of `session`, which ended without a crash, because they conflict.
pub fn dropped(session: &SessionRecord, game: Option<&Path>, store: &Store) -> Option<Diagnosis> {
    dropped_addons(&evidence(session, game, store))
}

/// [`dropped`], once per set of addons. `fresh` is whether the player is shown it now.
pub fn dropped_news(
    session: &SessionRecord,
    game: Option<&Path>,
    store: &Store,
    fresh: bool,
) -> Option<Diagnosis> {
    let e = evidence(session, game, store);
    if e.loader.is_empty() {
        return None;
    }
    let name = session.dir.file_name()?.to_string_lossy();
    let record = store.root.join("state/dropped-addons.json");
    dropped_addons::news(&record, &name, dropped_addons::conflicting(&e), fresh)
        .then(|| dropped_addons(&e))
        .flatten()
}

/// Why the core closed F1 25 at a session load in `session`: this PC has no entrant list for it.
pub fn coop_list_missing(session: &SessionRecord, game: Option<&Path>, store: &Store) -> Option<Diagnosis> {
    let e = evidence(session, game, store);
    no_coop_list(&e).or_else(|| no_entrant_list(&e))
}

/// Why `session` ran without a DLL Swofty placed, when its log says Windows blocked loading it.
pub fn blocked(session: &SessionRecord, game: Option<&Path>, store: &Store) -> Option<Diagnosis> {
    let addons = store.addons().unwrap_or_default();
    dll_blocked(&evidence_with(session, game, store, &addons))
}

/// The cause of a crash, from the first rule that recognises it. A crash no
/// rule recognises names the withdrawn addons that are on, or, on an F1 25
/// older than [`LATEST_GAME_VERSION`], is put down to the old build. Any other
/// diagnosis ends with a step naming the withdrawn addons that are on.
pub fn diagnose(e: &Evidence) -> Option<Diagnosis> {
    let outdated = || {
        let mut d = outdated_exe(e.game_version.as_deref())?;
        d.what = format!(
            "Your F1 25 is {}. Mods are made for {LATEST_GAME_VERSION}, the latest update, and F1 25 crashed on \
             the older one.",
            e.game_version.as_deref().unwrap_or_default().trim()
        );
        Some(d)
    };
    let d = matched(e)
        .or_else(|| withdrawn_crash(e))
        .or_else(outdated)
        .or_else(|| graphics::graphics_mods_installed(&Crash::new(e)))?;
    Some(noted(d, e))
}

/// A crash as the rules read it: the evidence, with what every rule needs from it worked out once.
struct Crash<'a> {
    evidence: &'a Evidence,
    fatal: Fatal,
    /// Graphics mods in the game folder, by tool.
    mods: Vec<(&'static str, Vec<String>)>,
    /// False when the game ran under Wine or Proton.
    on_windows: bool,
}

impl<'a> Crash<'a> {
    fn new(evidence: &'a Evidence) -> Self {
        let loaded = loaded_modules(&evidence.loader);
        Self {
            evidence,
            fatal: fatal(evidence),
            mods: graphics_mods(&evidence.game_files, &loaded),
            on_windows: !wine(evidence, &loaded),
        }
    }
}

type Rule = fn(&Crash) -> Option<Diagnosis>;

/// The crash rules, tried in order; the first that recognises the crash names its cause.
const RULES: &[Rule] = &[
    |c| low_disk(&c.evidence.loader).map(|(drive, free, need)| low_disk_space(&drive, free, need)),
    |c| (c.evidence.code == Some(APP_CONTROL)).then(app_control),
    |c| dll_blocked(c.evidence),
    |c| quit_fault(c.evidence).then(|| stuck_weekend(c.evidence).unwrap_or_else(quit_fault_diagnosis)),
    startup::slow_load,
    graphics::two_frame_generations,
    hooks::crash_in_hook,
    startup::storage_startup,
    startup::packed_game_data,
    |c| aggressive_ai_crash(c.evidence, &c.fatal).then(|| aggressive_ai(c.evidence)),
    |c| skip_cutscenes_crash(c.evidence, &c.fatal).then(|| skip_cutscenes(c.evidence)),
    hooks::stray_jump,
    memory::heap_exhausted,
    |c| {
        let (code, message) = memory::heap_error(c.evidence)?;
        track_data::track_info_heap(code, &message)
            .then(|| track_data::track_info_tiles(c.evidence, Some(&c.fatal)))
    },
    graphics::frame_generation_freeze,
    |c| hang_watchdog(c.evidence, &c.fatal).then(|| hang(c.evidence, &c.fatal, &c.mods, c.on_windows)),
    |c| pitlane_crash(c.evidence, &c.fatal).then(|| pitlane(c.evidence)),
    |c| td_wheel_off_crash(c.evidence, &c.fatal).then(|| td_wheel_off(c.evidence)),
    |c| tyre_curve_crash(c.evidence, &c.fatal).then(tyre_curve_nan),
    |c| td_wheel_off_anim_crash(c.evidence, &c.fatal).then(|| td_wheel_off_anim(c.evidence)),
    |c| anim_clip_crash(c.evidence, &c.fatal).then(anim_clip_nan),
    |c| unloaded_ai_line_crash(&c.fatal).then(|| unloaded_ai_line(c.evidence, &c.fatal)),
    |c| sound_bundle::sound_bundle_crash(&c.fatal).then(|| sound_bundle::sound_bundle(c.evidence)),
    |c| track_data::track_data_crash(&c.fatal).map(|t| track_data::track_data(c.evidence, &c.fatal, t)),
    |c| marshal_lights_crash(c.evidence, &c.fatal).then(|| marshal_lights(c.evidence, &c.fatal)),
    |c| hardware_settings_crash(c.evidence, &c.fatal).then(|| hardware_settings(c.evidence)),
    |c| entrant_list_crash(c.evidence, &c.fatal).then(|| missing_entrant_list(c.evidence)),
    |c| sent_to_team_hq_crash(c.evidence, &c.fatal).then(|| sent_to_team_hq(c.evidence, &c.fatal)),
    |c| {
        let content_off = !c.evidence.off.is_empty() || missing_track_stat(&c.evidence.loader).is_some();
        (content_off && career_track_crash(c.evidence, &c.fatal)).then(|| career_content_off(c.evidence))
    },
    |c| sequencer_record_crash(&c.fatal).then(|| calendar_event_missing(c.evidence)),
    |c| morph_driver_crash(&c.fatal).then(career_driver_missing),
    |c| retirement_driver_crash(&c.fatal).then(race_driver_missing),
    |c| weekends_track_crash(&c.fatal).then(weekends_track_record_bad_index),
    |c| imported_calendar_crash(c.evidence, &c.fatal).then(|| imported_calendar_empty_season(c.evidence)),
    |c| third_car_line_crash(c.evidence, &c.fatal).then(|| third_car_line(c.evidence)),
    |c| season_data::season_data(c.evidence, &c.fatal),
    |c| null_vehicle_crash(&c.fatal).then(career_over_grid),
    graphics::texture_upload_crash,
    render_slots::render_slots,
    session_exit::session_exit,
    graphics::device_removed,
    graphics::out_of_graphics_memory,
    graphics::graphics_mod_crash,
    graphics::driver_crash,
    graphics::frame_generation_crash,
    memory::froze_nearly_full,
];

fn matched(e: &Evidence) -> Option<Diagnosis> {
    let crash = Crash::new(e);
    RULES.iter().find_map(|rule| rule(&crash))
}
