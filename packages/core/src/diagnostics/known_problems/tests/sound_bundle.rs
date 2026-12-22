use super::*;

fn fault_log(at: &str, read: &str) -> String {
    format!(
        "2026-12-22 17:23:28.760 [2] [crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 2, 951 s after load, at {at}
2026-12-22 17:23:28.760 [2] [crash]   {read}
2026-12-22 17:23:28.760 [2] [crash]   stack:
2026-12-22 17:23:28.760 [2] [crash]   #0  {at}
2026-12-22 17:23:30.000 [2] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at {at} reached the top-level filter; passing it to the game's filter
"
    )
}

#[test]
fn the_sound_bundle_fault_names_the_bad_file() {
    for at in ["0x452b4f2", "0x4521782", "0x4528c82"] {
        let frame = format!("F1_25.exe+{at} .tls$ fn base+0x0+0x1");
        let mut e = ev(&fault_log(&frame, "reading 0x0"), &[]);
        e.sound_bundles = vec!["ferrari_2025.bdl".to_owned()];
        let d = diagnose(&e).unwrap();
        assert_eq!(d.id, "sound_bundle", "{at}");
        assert!(d.what.contains("ferrari_2025.bdl"), "{}", d.what);
        assert_eq!(d.steps.len(), 1);
    }
}

#[test]
fn without_a_bad_file_in_the_game_folder_sound_addons_are_suggested() {
    let log = fault_log("F1_25.exe+0x452b4f2 .tls$ fn base+0x0+0x1", "reading 0x0");
    let d = diagnose(&ev(&log, &[])).unwrap();
    assert_eq!(d.steps.len(), 2);
}

#[test]
fn another_access_at_that_address_is_not_named() {
    let log = fault_log("F1_25.exe+0x452b4f2 .tls$ fn base+0x0+0x1", "reading 0x10");
    assert_ne!(diagnose(&ev(&log, &[])).map(|d| d.id), Some("sound_bundle"));
}
