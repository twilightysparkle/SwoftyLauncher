use super::Diagnosis;
use super::evidence::Evidence;
use super::stall::{BOOT_STALL_SECS, minutes, start_screen_secs};

/// What the core logs while a direct start keeps the game before the main menu because no save has loaded.
pub(super) const HELD_FOR_SAVE: &str = "is held before the main menu: waiting for the profile load";

/// The first report the core's load-stall watch writes, once a loading screen hasn't moved for 45 seconds.
pub(super) const STALL_REPORT: &str = "load-stall report 1 of";

const ROOM_START: &str = "[direct] room start: ";
const SAVE_LOADED: &str = "start: setting up the target";

/// How long on Loading... counts as stuck without a stall report. Starts that do reach the main menu leave the
/// screen sooner in 99 of 100 cases.
const STUCK_SECS: f64 = 120.0;

fn room_start(e: &Evidence) -> bool {
    e.loader.contains(ROOM_START)
}

/// A room start the core held on Loading... to the end, because F1 25 never loaded the save.
pub(super) fn save_not_loaded(e: &Evidence) -> Option<Diagnosis> {
    let secs = start_screen_secs(e).filter(|s| *s >= BOOT_STALL_SECS)?;
    let held = e.loader.rfind(HELD_FOR_SAVE)?;
    if !room_start(e) || e.loader[held..].contains(SAVE_LOADED) {
        return None;
    }
    Some(Diagnosis {
        id: "save_not_loaded",
        title: "F1 25 didn't load your save, so the room couldn't start".to_owned(),
        what: format!(
            "A room only starts once F1 25 has loaded your save. This time it didn't, and F1 25 stayed on \
             Loading... for {}.",
            minutes(secs)
        ),
        steps: vec![
            "Start F1 25 once from the launcher without a room and check your careers.".to_owned(),
            "If a career is missing, don't play on, and press Send Logs.".to_owned(),
            "If your careers are all there, try the room again. If it gets stuck again, press Send Logs."
                .to_owned(),
        ],
    })
}

/// A start that ended on Loading... after Press any button, for a cause no other rule recognises. The game's lines
/// about assets it could not find and its "device not supported" message are no sign of one: starts that reach the
/// main menu log them too.
pub(super) fn stuck_loading(e: &Evidence) -> Option<Diagnosis> {
    let secs = start_screen_secs(e).filter(|s| *s >= BOOT_STALL_SECS)?;
    if secs < STUCK_SECS && !e.loader.contains(STALL_REPORT) {
        return None;
    }
    let first = match room_start(e) {
        true => "Start F1 25 once from the launcher without a room.",
        false => "Press Play again. If it gets stuck again, turn off your addons and try once more.",
    };
    Some(Diagnosis {
        id: "stuck_loading",
        title: "F1 25 didn't get past Loading...".to_owned(),
        what: format!(
            "F1 25 stayed on Loading... for {} and never reached the main menu. The launcher couldn't tell why.",
            minutes(secs)
        ),
        steps: vec![
            first.to_owned(),
            "If it still gets stuck on Loading..., press Send Logs after that start.".to_owned(),
        ],
    })
}
