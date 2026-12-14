use super::super::track_data::*;
use super::*;

const NORDSCHLEIFE: (&str, &str) = ("vmknolle.nordschleife", "Nordschleife 24h");
const FACTS: &str = "2026-12-01 21:10:02.100 [1] [apply] facts: mode grand_prix, session race, track vmknolle.nordschleife/nordschleife\n";

fn fault_log(facts: &str, at: &str, read: &str) -> String {
    format!(
        "{facts}2026-12-01 21:10:40.000 [2] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 2, 300 s after load, at {at}
2026-12-01 21:10:40.000 [2] [crash]   {read}
2026-12-01 21:10:40.000 [2] [crash]   stack:
2026-12-01 21:10:40.000 [2] [crash]   #0  {at}
2026-12-01 21:10:40.001 [2] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at {at} reached the top-level filter; passing it to the game's filter
"
    )
}

fn on_track(log: &str) -> Evidence {
    let mut e = with_names(ev(log, &[]), &[NORDSCHLEIFE]);
    e.tracks = vec![NORDSCHLEIFE.0.to_owned()];
    e
}

#[test]
fn each_track_data_fault_names_its_cause_and_the_sessions_track_on_both_builds() {
    for c in TRACK_DATA_CRASHES {
        for at in c.at {
            let frame = format!("{at}.tls$ fn base+0x0+0x1");
            let d = diagnose(&on_track(&fault_log(FACTS, &frame, c.read))).unwrap();
            assert_eq!(d.id, c.id, "{at}");
            assert!(
                d.title.starts_with("Nordschleife 24h's track data crashed F1 25"),
                "{}",
                d.title
            );
            assert!(d.what.contains(c.cause), "{}", d.what);
            assert_eq!(d.steps[1], c.fix);
        }
    }
}

#[test]
fn a_track_data_fault_on_another_access_is_not_named() {
    let log = fault_log(FACTS, "F1_25.exe+0x6406de .tls$ fn base+0x0+0x1", "reading 0x10");
    assert_ne!(diagnose(&on_track(&log)).map(|d| d.id), Some(CORNER_SPANS.id));
}

#[test]
fn without_a_session_line_the_track_is_told_from_the_one_track_addon() {
    let log = fault_log("", "F1_25.exe+0x45f661a .tls$ fn base+0x0+0x1", "reading 0x60");
    let d = diagnose(&on_track(&log)).unwrap();
    assert_eq!(d.id, ROUTE_OUTSIDE_LIMITS.id);
    assert!(d.what.contains("Nordschleife 24h"), "{}", d.what);
}

const TRACK_INFO: &str = "\
2026-11-18 22:41:07.310 [9] [crash] Ne heap error 0x16 (fatal) on thread 9: Failed to find address 0000000409720020; heap 0000000061A20000 'TRACK_INFO'
2026-11-18 22:41:07.311 [8] [crash] writing a crash report: fatal Ne heap error 0x16 in heap 'TRACK_INFO': Failed to find address 0000000409720020
";

#[test]
fn a_track_info_heap_error_names_the_height_tiles() {
    let d = diagnose(&on_track(TRACK_INFO)).unwrap();
    assert_eq!(d.id, "track_info_tiles");
    assert!(d.what.contains("100 TrackInfo height tiles"), "{}", d.what);
    assert!(d.steps[1].contains("SWOFTY_TRACKINFO_TILES"), "{:?}", d.steps);
}

#[test]
fn only_the_track_info_heap_counts() {
    assert!(track_info_heap(0x16, "'TRACK_INFO': Failed"));
    assert!(!track_info_heap(0xc, "'TRACK_INFO': Allocation error"));
    assert!(!track_info_heap(0x16, "'GAME_DEFAULT': Failed"));
}
