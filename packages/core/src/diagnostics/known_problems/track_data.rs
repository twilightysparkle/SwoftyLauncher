//! Crashes an added track's own data causes, each seen in game on community tracks and traced to one data rule the
//! track breaks. The fault addresses are on Steam build 26566308 (1.0.145), then on the KB build; the EA app's builds
//! are not mapped yet, so a crash there falls through to the other rules.

use super::Diagnosis;
use super::broken_addons::{session_track_name, track_off_step};
use super::crash_record::Fatal;
use super::evidence::Evidence;

/// One track data crash: where the game faults, the access it faults on, and what the track's author has to fix.
pub(super) struct TrackDataCrash {
    pub id: &'static str,
    /// The fault address as a stack frame writes it, on Steam 1.0.145 and on the KB build.
    pub at: [&'static str; 2],
    /// The end of the access line, as in `reading 0xb8`.
    pub read: &'static str,
    /// When the game crashes, as in "as the session started".
    pub when: &'static str,
    /// What in the track's data the game could not handle.
    pub cause: &'static str,
    /// What the author has to change.
    pub fix: &'static str,
}

/// AISplineData corner spans. `Ai_Job_UpdateCarsParallel` reads a corner span's brake line through a null when a
/// span has none, or when spans are empty, duplicated or overlap, or two brake lines sit on one gate.
pub(super) const CORNER_SPANS: TrackDataCrash = TrackDataCrash {
    id: "track_ai_corner_spans",
    at: ["F1_25.exe+0x6406de ", "F1_25.exe+0x64069e "],
    read: "reading 0xb8",
    when: "while the AI cars drove",
    cause: "a corner of its racing line has no brake line, or its corners are empty, repeated or overlap",
    fix: "Ask its author to fix the track's AI corners: every corner span needs one brake line, spans may not be \
          empty, repeated or overlap, and a gate holds at most one brake line.",
};

/// The AI routes against the track limits. As a session starts, the game looks up the track limits volume (TSD) of
/// every sample of the racing line and the pit line, and faults on one that lies in none.
pub(super) const ROUTE_OUTSIDE_LIMITS: TrackDataCrash = TrackDataCrash {
    id: "track_ai_route_outside_limits",
    at: ["F1_25.exe+0x45f661a ", "F1_25.exe+0x45f3daa "],
    read: "reading 0x60",
    when: "as the session started",
    cause: "part of its racing line or pit line lies outside the track's limits",
    fix: "Ask its author to keep the whole racing line and pit line inside the track's limits (the legal area of \
          its TrackSpace volumes), or to widen the limits where the line leaves them.",
};

/// The AI's ERS table. `Ai_Ers_DecidePushReasons` looks up the car's corner in the track's ERSBoost list; a list
/// kept from another track names corners this track lacks, and the corner record is null.
pub(super) const ERS_CORNERS: TrackDataCrash = TrackDataCrash {
    id: "track_ai_ers_corners",
    at: ["F1_25.exe+0x649859 ", "F1_25.exe+0x649819 "],
    read: "reading 0x10",
    when: "while the AI cars drove",
    cause: "its AI ERS table (ERSBoost) names corners of another track",
    fix: "Ask its author to give the track its own AI ERS table, with the corner ids of this track, or none.",
};

pub(super) const TRACK_DATA_CRASHES: [&TrackDataCrash; 3] =
    [&CORNER_SPANS, &ROUTE_OUTSIDE_LIMITS, &ERS_CORNERS];

/// The track data crash `f` is, when its fault is one of [`TRACK_DATA_CRASHES`] with the same access.
pub(super) fn track_data_crash(f: &Fatal) -> Option<&'static TrackDataCrash> {
    if f.module.as_deref() != Some("f1_25.exe") {
        return None;
    }
    let fault = f.frames.first()?;
    TRACK_DATA_CRASHES.into_iter().find(|c| {
        c.at.iter().any(|at| fault.contains(at)) && f.record.iter().any(|l| l.trim_end().ends_with(c.read))
    })
}

pub(super) fn track_data(e: &Evidence, f: &Fatal, c: &TrackDataCrash) -> Diagnosis {
    let track = session_track_name(e, f);
    let off = track_off_step(
        e,
        track.as_deref(),
        "Race on another track, or turn off the addon that changes this track's AI data.",
    );
    let (title, what) = match &track {
        Some(track) => (
            format!("{track}'s track data crashed F1 25 {}", c.when),
            format!("F1 25 crashed {} on {track}: {}.", c.when, c.cause),
        ),
        None => (
            format!("A track's data crashed F1 25 {}", c.when),
            format!("F1 25 crashed {} on an added track: {}.", c.when, c.cause),
        ),
    };
    Diagnosis {
        id: c.id,
        title,
        what,
        steps: vec![off, c.fix.to_owned()],
    }
}

/// The TrackInfo heap: the game gives a track's TrackInfo height tiles one fixed block of 100 tiles and copies every
/// tile the track ships into it without a bound, so a track with more overwrites the heap's next record, and the heap
/// check fails at the end of the session (`Ne heap error 0x16 in heap 'TRACK_INFO'`).
pub(super) fn track_info_heap(code: u32, message: &str) -> bool {
    code == 0x16 && message.contains("'TRACK_INFO'")
}

pub(super) fn track_info_tiles(e: &Evidence, f: Option<&Fatal>) -> Diagnosis {
    let track = f.and_then(|f| session_track_name(e, f));
    let on = track
        .as_deref()
        .map_or("an added track".to_owned(), str::to_owned);
    Diagnosis {
        id: "track_info_tiles",
        title: format!("{}'s height tiles crashed F1 25", track.as_deref().unwrap_or("A track")),
        what: format!(
            "F1 25 crashed as the session on {on} ended. The game keeps room for 100 TrackInfo height tiles a track \
             (wet patches, skid marks, fog), and this track ships more, so they overwrote the game's memory."
        ),
        steps: vec![
            track_off_step(
                e,
                track.as_deref(),
                "Race on another track, or turn off the addon that changes this track's TrackInfo.",
            ),
            "Ask its author to ship at most 99 height tiles. Swofty's core can give the game room for more when \
             the environment variable SWOFTY_TRACKINFO_TILES=on is set before the game starts."
                .to_owned(),
        ],
    }
}
