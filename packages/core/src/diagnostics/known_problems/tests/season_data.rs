use super::super::season_data::*;
use super::*;

const SEASON: (&str, &str) = ("vmknolle.season-1950", "Season 1950");

fn fault_log(before: &str, at: u64, read: &str) -> String {
    let frame = format!("F1_25.exe+{at:#x} .trace fn base+0x0+0x1");
    format!(
        "{before}2026-11-28 16:51:19.904 [2] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 2, 441 s after load, at {frame}
2026-11-28 16:51:19.904 [2] [crash]   {read}
2026-11-28 16:51:19.907 [2] [crash]   stack:
2026-11-28 16:51:19.907 [2] [crash]   #0  {frame}
2026-11-28 16:51:19.908 [2] [crash]   #1  swofty_core.dll+0x5e923e
2026-11-28 16:51:19.910 [2] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at {frame} reached the top-level filter; passing it to the game's filter
"
    )
}

fn season_on(log: &str) -> Evidence {
    let mut e = with_names(ev(log, &[]), &[SEASON]);
    e.enabled = vec![SEASON.0.to_owned()];
    e
}

#[test]
fn an_own_setup_mode_fault_names_the_shared_mode_on_both_builds() {
    for at in OWN_SETUP_MODE_AT {
        let d = diagnose(&season_on(&fault_log("", at, "reading 0xffffffffffffffff"))).unwrap();
        assert_eq!(d.id, "season_own_setup_mode", "{at:#x}");
        assert!(d.steps[1].contains("swofty_f1"), "{:?}", d.steps);
    }
}

#[test]
fn a_standings_preset_fault_names_the_stat_id_rule_for_every_address() {
    for at in STANDINGS_PRESET_AT {
        let d = diagnose(&season_on(&fault_log("", at, "reading 0x10"))).unwrap();
        assert_eq!(d.id, "career_standings_preset", "{at:#x}");
        assert!(d.what.contains("session_standing_preset"), "{}", d.what);
        assert!(
            d.steps[1].contains("stat_id equal to the row's index"),
            "{:?}",
            d.steps
        );
    }
}

const LAYOUT: &str = "\
2026-11-28 16:44:09.176 [1] [setups] layout hooks armed: layouts are read when the setup screen opens, probe off
2026-11-28 16:51:19.903 [2] [setups] 1 setup layout(s): 1 from the registry, 0 from SWOFTY_SETUP_LAYOUT_FILE
2026-11-28 16:51:19.904 [2] [setups] layout vmknolle.season-1950/f50_setup entered: 0 cell swap(s), 10 text(s)
";

#[test]
fn an_empty_setup_tab_fault_names_the_layouts_addon_on_every_build() {
    for at in EMPTY_SETUP_TAB_AT {
        let d = diagnose(&season_on(&fault_log(LAYOUT, at, "reading 0xc0be595b60"))).unwrap();
        assert_eq!(d.id, "setup_layout_empty_tab", "{at:#x}");
        assert_eq!(d.title, "Season 1950's setup layout crashed F1 25");
        assert!(d.steps[0].starts_with("Turn Season 1950 off"), "{:?}", d.steps);
        assert!(d.steps[1].contains("at least one row"), "{:?}", d.steps);
    }
}

#[test]
fn an_empty_setup_tab_fault_without_a_layout_line_names_no_addon() {
    let at = EMPTY_SETUP_TAB_AT[0];
    let d = diagnose(&season_on(&fault_log("", at, "reading 0xc0be595b60"))).unwrap();
    assert_eq!(d.id, "setup_layout_empty_tab");
    assert_eq!(d.title, "An addon's setup layout crashed F1 25");
}

#[test]
fn a_layout_entered_after_the_crash_is_not_named() {
    let late =
        "2026-11-28 16:52:00.000 [2] [setups] layout other.addon/late entered: 0 cell swap(s), 0 text(s)\n";
    let log = format!(
        "{}{late}",
        fault_log(LAYOUT, EMPTY_SETUP_TAB_AT[0], "reading 0x8")
    );
    let d = diagnose(&season_on(&log)).unwrap();
    assert_eq!(d.title, "Season 1950's setup layout crashed F1 25");
}

#[test]
fn a_fault_near_but_not_at_a_season_address_is_not_named() {
    let log = fault_log("", EMPTY_SETUP_TAB_AT[0] + 1, "reading 0x8");
    let id = diagnose(&season_on(&log)).map(|d| d.id);
    assert_ne!(id, Some("setup_layout_empty_tab"));
}

#[test]
fn a_missing_row_fault_names_its_table_on_every_build() {
    for c in ROW_CRASHES {
        for at in c.at {
            let d = diagnose(&season_on(&fault_log("", at, "reading 0xffffffffffffffff"))).unwrap();
            assert_eq!(d.id, c.id, "{at:#x}");
            assert!(d.what.contains(c.when) && d.what.contains(c.cause), "{}", d.what);
            assert_eq!(d.steps[1], c.fix);
        }
    }
}

#[test]
fn the_ea_apps_entrant_reference_crash_is_named() {
    let d = diagnose(&season_on(&fault_log("", 0x24d9396, "reading 0x161000005c"))).unwrap();
    assert_eq!(d.id, "season_entrant_reference");
}

#[test]
fn row_crash_addresses_and_ids_are_unique() {
    let mut at: Vec<u64> = ROW_CRASHES.iter().flat_map(|c| c.at).collect();
    at.extend(DRIVER_BODY_AT);
    at.extend(EMPTY_SETUP_TAB_AT);
    let mut ids: Vec<&str> = ROW_CRASHES.iter().map(|c| c.id).collect();
    let (n, m) = (at.len(), ids.len());
    at.sort_unstable();
    at.dedup();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!((at.len(), ids.len()), (n, m));
}

#[test]
fn a_driver_body_fault_needs_its_own_write() {
    for at in DRIVER_BODY_AT {
        let d = diagnose(&season_on(&fault_log("", at, DRIVER_BODY_WRITE))).unwrap();
        assert_eq!(d.id, "season_driver_body", "{at:#x}");
        let other = diagnose(&season_on(&fault_log("", at, "writing 0x40"))).map(|d| d.id);
        assert_ne!(other, Some("season_driver_body"), "{at:#x}");
    }
}

const RACE_HEAP_LOG: &str = "\
2026-12-12 01:14:55.100 [7] [crash] Ne heap error 0xc (fatal) on thread 7: Requested size 1963, Free Memory 73712, Largest Free Block 1728; heap 000000006CB5F0B0 'RACE', capacity 20971520, used 20897808
2026-12-12 01:14:55.101 [6] [crash] writing a crash report: fatal Ne heap error 0xc in heap 'RACE': Requested size 1963, Free Memory 73712, Largest Free Block 1728
";

#[test]
fn a_full_race_heap_names_the_driver_parts() {
    let d = diagnose(&season_on(RACE_HEAP_LOG)).unwrap();
    assert_eq!(d.id, "race_heap");
    assert!(d.what.contains("heads, helmets or name textures"), "{}", d.what);
    assert!(d.steps[0].contains("SWOFTY_RACE_HEAP_MB"), "{:?}", d.steps);
}

#[test]
fn a_full_race_heap_is_read_from_the_crash_report() {
    let mut e = season_on("");
    e.report = Some(
        "reason       fatal Ne heap error 0xc in heap 'RACE': Requested size 1963, Free Memory 73712, Largest Free Block 1728\n"
            .to_owned(),
    );
    assert_eq!(diagnose(&e).map(|d| d.id), Some("race_heap"));
}

#[test]
fn only_a_full_race_heap_counts() {
    assert!(race_heap_full(0xc, "in heap 'RACE': Requested size 1963"));
    assert!(!race_heap_full(0x16, "in heap 'RACE': Failed to find address"));
    assert!(!race_heap_full(
        0xc,
        "in heap 'GAME_DEFAULT': Requested size 1963"
    ));
}
