use super::broken_addons::{ea_1_0_145, steam_1_0_145};
use super::crash_record::{Fatal, crash_time, frames_start_with, stamp};
use super::evidence::Evidence;
use super::wording::{SEND_LOGS, name};
use super::{Crash, Diagnosis};

struct Shape {
    fault: u64,
    tail: [u64; 4],
}

const STEAM: Shape = Shape {
    fault: 0x133db6e2,
    tail: [0x42fb742, 0x4169697, 0x44a5726, 0x3ac3203],
};
const EA: Shape = Shape {
    fault: 0x11b3d2eb,
    tail: [0x42ef6a2, 0x415d887, 0x449a0d6, 0x3ab0223],
};
const SIBLING_FAULT: u64 = 0x43700c6;
/// Driver Display, whose wheel screen puts more than 255 elements under one parent: the game leaves some of them
/// behind as it takes the screen down, and faults when it releases one. [`DRIVER_DISPLAY_GROUPED`] splits them into
/// groups.
const DRIVER_DISPLAY: &str = "sedz.driver-display";
const DRIVER_DISPLAY_GROUPED: semver::Version = semver::Version::new(2, 3, 22);
const GUARD_ARMED: &str = "] [ui] root children guard armed";
const EXITING: &str = "\"StateSession\" Updating -> Exiting";
const EXIT_SECS: f64 = 5.0;

fn tail_at(f: &Fatal, tail: &[u64]) -> bool {
    (1..f.frames.len()).any(|skip| frames_start_with(f, skip, tail))
}

fn after_exit(e: &Evidence, f: &Fatal) -> bool {
    let Some(end) = crash_time(e, f) else {
        return false;
    };
    e.loader
        .lines()
        .filter(|l| l.contains(EXITING))
        .filter_map(stamp)
        .any(|t| t <= end && end - t <= EXIT_SECS)
}

fn exit_write(e: &Evidence, f: &Fatal, fault: u64, tail: &[u64]) -> bool {
    frames_start_with(f, 0, &[fault])
        && tail_at(f, tail)
        && f.record.iter().any(|l| l.trim_start().starts_with("writing 0x"))
        && after_exit(e, f)
}

fn session_exit_crash(e: &Evidence, f: &Fatal) -> bool {
    if steam_1_0_145(e) {
        exit_write(e, f, STEAM.fault, &STEAM.tail) || exit_write(e, f, SIBLING_FAULT, &STEAM.tail)
    } else {
        ea_1_0_145(e) && exit_write(e, f, EA.fault, &EA.tail)
    }
}

pub(super) fn session_exit(c: &Crash) -> Option<Diagnosis> {
    session_exit_crash(c.evidence, &c.fatal).then(|| {
        let guarded = c.evidence.loader.contains(GUARD_ARMED);
        if !guarded && ungrouped_driver_display(c.evidence) {
            driver_display(&name(c.evidence, DRIVER_DISPLAY))
        } else {
            unknown_screen()
        }
    })
}

fn ungrouped_driver_display(e: &Evidence) -> bool {
    e.enabled.iter().any(|id| id == DRIVER_DISPLAY)
        && e.versions
            .get(DRIVER_DISPLAY)
            .is_some_and(|v| semver::Version::parse(v.trim()).is_ok_and(|v| v < DRIVER_DISPLAY_GROUPED))
}

fn driver_display(addon: &str) -> Diagnosis {
    Diagnosis {
        id: "session_exit_fault",
        title: format!("{addon} crashed F1 25 as a session ended"),
        what: format!(
            "F1 25 crashed as a session ended and the next one was loading. {addon}'s wheel screen triggers \
             it: it puts more items in one group than the game can clean up when it closes the screen."
        ),
        steps: vec![
            "Update SwoftyLauncher to its newest version.".to_owned(),
            format!("Until then, turn off {addon} in your profile."),
            SEND_LOGS.to_owned(),
        ],
    }
}

fn unknown_screen() -> Diagnosis {
    Diagnosis {
        id: "session_exit_fault",
        title: "F1 25 crashed as a session ended".to_owned(),
        what: "F1 25 crashed as a session ended and the next one was loading, for example after qualifying. \
               This is a fault inside the game as it closes the session's screens."
            .to_owned(),
        steps: vec!["Press Play again.".to_owned(), SEND_LOGS.to_owned()],
    }
}
