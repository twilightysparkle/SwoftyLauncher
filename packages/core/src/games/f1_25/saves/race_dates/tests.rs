use std::path::{Path, PathBuf};

use super::*;
use crate::saves::vault::{Location, Meta, Reason};

const DATA: &str = "savegame@profile#NXDSMWW.BWW";
const INDEX: &str = "savegame@profile#QKRHMYXE";
const T0: i64 = 1_798_800_000;
const PROFILE: &str = "kok";

const WARNED: &str = "\
2027-01-01 18:48:59.000 [  432] [saves] career dates: gm_driver_career slot id 5 key 00000000000000ab, round 2: 0 race weekend(s) in its save data at profile save
2027-01-01 18:48:59.000 [  432] [saves] race dates lost: gm_driver_career slot id 5 key 00000000000000ab, round 2: this profile save writes it with no race weekend, it had 17 at the profile load
";

const FINE: &str = "\
2027-01-01 13:57:39.000 [  432] [saves] career dates: gm_driver_career slot id 5 key 00000000000000ab, round 2: 17 race weekend(s) in its save data at profile save
";

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("swofty-race-dates-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn store(root: &Path) -> Store {
    let data = root.join("data");
    std::fs::create_dir_all(data.join("profiles")).unwrap();
    std::fs::write(data.join(format!("profiles/{PROFILE}.json")), "{}").unwrap();
    Store::new(data)
}

fn put(loc: &Location, bytes: &[u8]) {
    std::fs::create_dir_all(&loc.dir).unwrap();
    std::fs::write(loc.dir.join(DATA), bytes).unwrap();
    std::fs::write(loc.dir.join(INDEX), [7u8; 416]).unwrap();
}

/// A session that starts on the save in `loc`, leaves `wrote` there and logs `loader`.
fn session(store: &Store, loc: &Location, stamp: &str, loader: &str, wrote: &[u8], at: i64) -> String {
    let v = Vault::of(&store.root, loc).unwrap();
    let mut meta = Meta::new(Reason::BeforeSession).profile(PROFILE);
    meta.session_id = Some(format!("req-{stamp}"));
    let before = v.before_session(loc, meta.clone(), at).unwrap();
    put(loc, wrote);
    meta.reason = Reason::AfterSession;
    v.after_session(loc, meta, at + 600).unwrap();
    let dir = store.sessions_dir().join(stamp);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("request_id"), format!("req-{stamp}\n")).unwrap();
    std::fs::write(dir.join("loader.log"), loader).unwrap();
    before.taken.snapshot().unwrap().id.clone()
}

#[test]
fn the_version_from_before_a_session_that_lost_race_dates_is_pinned_once() {
    let root = tmp("pin");
    let s = store(&root);
    let loc = crate::saves::launcher::location(&s.root, PROFILE);
    put(&loc, &[1u8; 2_000]);
    let fine = session(&s, &loc, "20270101-112027", FINE, &[2u8; 2_001], T0);
    assert!(sweep(&s, 1, T0 + 1_000).is_empty());
    let lost = session(&s, &loc, "20270101-163241", WARNED, &[3u8; 2_002], T0 + 3_000);

    let lines = sweep(&s, 1, T0 + 10_000);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("session 20270101-163241"), "{}", lines[0]);
    let v = Vault::of(&s.root, &loc).unwrap();
    assert_eq!(v.find(&lost).unwrap().pinned, [PIN]);
    assert!(v.find(&fine).unwrap().pinned.is_empty());
    assert!(sweep(&s, AT_START, T0 + 11_000).is_empty());
}

#[test]
fn only_the_newest_sessions_not_checked_yet_are_read() {
    let root = tmp("limit");
    let s = store(&root);
    let loc = crate::saves::launcher::location(&s.root, PROFILE);
    put(&loc, &[1u8; 2_000]);
    let ids: Vec<String> = (0..5u8)
        .map(|i| {
            let stamp = format!("20270101-1{i}0000");
            let at = T0 + i64::from(i) * 3_000;
            session(&s, &loc, &stamp, WARNED, &[i + 2; 2_001], at)
        })
        .collect();

    assert_eq!(sweep(&s, AT_START, T0 + 20_000).len(), AT_START);
    let v = Vault::of(&s.root, &loc).unwrap();
    let pinned: Vec<bool> = ids
        .iter()
        .map(|id| !v.find(id).unwrap().pinned.is_empty())
        .collect();
    assert_eq!(pinned, [false, false, true, true, true]);
    assert!(sweep(&s, AT_START, T0 + 21_000).is_empty(), "older ones are left");

    session(&s, &loc, "20270101-200000", WARNED, &[9u8; 2_001], T0 + 30_000);
    session(&s, &loc, "20270101-210000", FINE, &[10u8; 2_001], T0 + 33_000);
    assert!(sweep(&s, 1, T0 + 40_000).is_empty(), "only the one just ended");
}
