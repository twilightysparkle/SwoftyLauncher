use super::*;

fn ea_file() -> Vec<u8> {
    let table = b"certificate O=Electronic Arts, Inc.";
    let mut pe = vec![0u8; 0x200];
    pe[..2].copy_from_slice(b"MZ");
    pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    pe[0x98..0x9a].copy_from_slice(&0x20bu16.to_le_bytes());
    let dir = 0x98 + 112 + 32;
    let at = pe.len() as u32;
    pe[dir..dir + 4].copy_from_slice(&at.to_le_bytes());
    pe[dir + 4..dir + 8].copy_from_slice(&(table.len() as u32).to_le_bytes());
    pe.extend_from_slice(table);
    pe
}

fn state(d: &Path) -> InPlace {
    put_eas_back(d, &d.join("game")).0
}

#[test]
fn eas_file_comes_back_from_an_unfinished_session() {
    let d = temp("as-installed");
    let (journal, launcher, parked, hook) = staged(&d);
    std::fs::write(&parked, ea_file()).unwrap();
    assert_eq!(state(&d), InPlace::Eas);
    assert_eq!(std::fs::read(&launcher).unwrap(), ea_file());
    assert!(!parked.exists() && !hook.exists() && !journal.exists());
    assert_eq!(state(&d), InPlace::Eas, "with nothing left to put back");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_backup_with_no_record_left_comes_back() {
    let d = temp("as-installed-no-record");
    let (journal, launcher, parked, _) = staged(&d);
    std::fs::write(&parked, ea_file()).unwrap();
    std::fs::remove_file(&journal).unwrap();
    std::fs::remove_file(&launcher).unwrap();
    assert_eq!(state(&d), InPlace::Eas);
    assert!(!parked.exists());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_missing_backup_needs_a_repair_and_the_repair_clears_it() {
    let d = temp("as-installed-no-backup");
    let (_, launcher, parked, _) = staged(&d);
    std::fs::remove_file(&parked).unwrap();
    for _ in 0..2 {
        assert_eq!(state(&d), InPlace::NoBackup);
        assert!(!launcher.exists(), "offline play's file is out");
    }
    std::fs::write(&launcher, ea_file()).unwrap();
    assert_eq!(state(&d), InPlace::Eas);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_file_of_someone_else_stays_and_is_not_held_against_the_start() {
    let d = temp("as-installed-other");
    let (_, launcher, parked, _) = staged(&d);
    std::fs::write(&launcher, "someone else's").unwrap();
    for _ in 0..2 {
        assert_eq!(state(&d), InPlace::Other);
        assert_eq!(std::fs::read_to_string(&launcher).unwrap(), "someone else's");
        assert_eq!(std::fs::read_to_string(&parked).unwrap(), "genuine");
    }
    std::fs::write(&launcher, ea_file()).unwrap();
    assert_eq!(state(&d), InPlace::Eas, "an EA update's file");
    assert_eq!(std::fs::read(&launcher).unwrap(), ea_file());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn an_empty_place_offline_play_never_touched_is_not_its_doing() {
    let d = temp("as-installed-nothing");
    std::fs::create_dir_all(d.join("game")).unwrap();
    assert_eq!(state(&d), InPlace::Nothing);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_record_of_another_copy_says_nothing_about_this_one() {
    let d = temp("as-installed-other-copy");
    let (_, _, parked, _) = staged(&d);
    std::fs::remove_file(&parked).unwrap();
    let second = d.join("second");
    std::fs::create_dir_all(&second).unwrap();
    assert_eq!(put_eas_back(&d, &second).0, InPlace::Nothing);
    std::fs::write(second.join(EAC_EXE), ea_file()).unwrap();
    assert_eq!(put_eas_back(&d, &second).0, InPlace::Eas);
    std::fs::remove_dir_all(&d).ok();
}

#[cfg(unix)]
#[test]
fn a_blocked_file_is_not_back_until_the_block_is_gone() {
    use std::os::unix::fs::PermissionsExt;
    let d = temp("as-installed-blocked");
    let (_, launcher, parked, _) = staged(&d);
    std::fs::write(&parked, ea_file()).unwrap();
    let game = d.join("game");
    std::fs::set_permissions(&game, std::fs::Permissions::from_mode(0o555)).unwrap();
    let blocked = put_eas_back(&d, &game);
    std::fs::set_permissions(&game, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(blocked.0, InPlace::NotBack);
    assert!(!blocked.1.is_empty());
    assert_eq!(std::fs::read_to_string(&launcher).unwrap(), "stub");
    assert_eq!(state(&d), InPlace::Eas);
    assert_eq!(std::fs::read(&launcher).unwrap(), ea_file());
    std::fs::remove_dir_all(&d).ok();
}
