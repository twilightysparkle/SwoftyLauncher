use std::path::PathBuf;
#[cfg(unix)]
use std::time::SystemTime;

#[cfg(unix)]
use swofty_core::GAME_EXE;
use swofty_core::diagnostics::launch;
use swofty_core::platform::ea_app::Handoff;
use swofty_core::platform::run_as_admin as compat;
#[cfg(unix)]
use swofty_core::session::LOADER_LOG;
use swofty_core::session::LogMark;

use super::setup::{handoff_failed, refused_elevation};
#[cfg(unix)]
use super::stub::STUB_SETTLE;
#[cfg(unix)]
use super::stub::vanished_after_link;
use super::stub::waiting;
use super::stub::written_after;
use super::stub::{Gone, REFUSAL_GRACE, Refusal, VANISH_GRACE};
use super::*;

#[test]
fn the_active_copy_picks_the_store_to_start() {
    assert_eq!(store_start(Source::Steam, false), StoreStart::Steam);
    assert_eq!(store_start(Source::EaApp, false), StoreStart::EaApp);
    assert_eq!(store_start(Source::EaApp, true), StoreStart::Steam);
    assert_eq!(store_start(Source::Unknown, false), StoreStart::Steam);
}

#[test]
fn a_vanilla_session_through_the_ea_app_leaves_the_anti_cheat_launcher_alone() {
    assert!(!stages_offline(true, true));
    assert!(stages_offline(true, false));
    assert!(stages_offline(false, true));
    assert!(stages_offline(false, false));
}

#[test]
fn says_the_ea_app_is_repairing_when_it_took_offline_plays_file_out() {
    for slot in [Slot::Missing, Slot::Replaced] {
        let (line, status) = waiting(Some(slot));
        assert!(
            line.starts_with("the EA app took offline play's file out"),
            "{line}"
        );
        assert_eq!(status, "The EA app is repairing F1 25");
    }
    for slot in [Some(Slot::Staged), Some(Slot::Unknown), None] {
        let (line, status) = waiting(slot);
        assert!(
            line.starts_with("F1 25 did not start from the launch link"),
            "{line}"
        );
        assert_eq!(status, "Press Play on F1 25 in the EA app");
    }
}

#[test]
fn a_genuine_repair_still_waits_for_the_ea_app() {
    let repairing = NoGame::Wait {
        line: "the EA app took offline play's file out to repair F1 25; F1 25 starts without mods after the \
               repair",
        status: "The EA app is repairing F1 25",
    };
    assert_eq!(no_game(Some(Slot::Replaced), || None), repairing);
    assert_eq!(no_game(Some(Slot::Missing), || None), repairing);
    assert_eq!(
        no_game(Some(Slot::Replaced), || panic!("a replaced file is the EA app's")),
        repairing
    );
    let block = offline::stub_removed(Path::new("F1 25"));
    assert_eq!(
        no_game(Some(Slot::Missing), || Some(block.clone())),
        NoGame::Antivirus(block)
    );
    assert!(matches!(
        no_game(Some(Slot::Staged), || None),
        NoGame::Wait {
            status: "Press Play on F1 25 in the EA app",
            ..
        }
    ));
}

fn refused_line(time: &str) -> String {
    format!(
        "  520\t[{time}]\tPID: 100\tERROR\tExternal Launcher launch error received: masterTitleId[16425845], \
         errorCode[ErrorCreatingProcess]\n"
    )
}

fn refusal() -> Refusal {
    let link = swofty_core::catalog::epoch("2026-11-13T10:00:00Z").unwrap();
    let program = PathBuf::from(r"E:\F1 25\EAAntiCheat.GameServiceLauncher.exe");
    Refusal::new(vec!["16425845".to_owned()], program, link)
}

#[test]
fn a_refused_start_ends_the_wait_only_after_the_grace() {
    let logs = [refused_line("2026-11-13T10:00:11.000Z")];
    let mut r = refusal();
    let t0 = Instant::now();
    assert!(r.stands(&logs, false, t0).is_none());
    assert!(
        r.stands(&[], false, t0 + REFUSAL_GRACE - Duration::from_secs(1))
            .is_none()
    );
    assert!(r.stands(&[], false, t0 + REFUSAL_GRACE).is_some());
}

#[test]
fn a_game_that_starts_within_the_grace_wins() {
    let logs = [refused_line("2026-11-13T10:00:11.000Z")];
    let mut r = refusal();
    let t0 = Instant::now();
    assert!(r.stands(&logs, false, t0).is_none());
    assert!(r.stands(&logs, true, t0 + Duration::from_secs(4)).is_none());
    assert!(r.stands(&logs, false, t0 + REFUSAL_GRACE * 2).is_none());
}

#[test]
fn a_line_from_before_the_link_or_no_log_changes_nothing() {
    let old = [refused_line("2026-11-13T09:59:00.000Z")];
    let mut r = refusal();
    let t0 = Instant::now();
    for logs in [&old[..], &[]] {
        assert!(r.stands(logs, false, t0).is_none());
        assert!(r.stands(logs, false, t0 + REFUSAL_GRACE * 2).is_none());
    }
}

#[cfg(unix)]
fn ea_copy(name: &str) -> (PathBuf, PathBuf, Store, PathBuf) {
    let root = std::env::temp_dir().join(format!("swofty-ea-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = root.join("F1 25");
    std::fs::create_dir_all(game.join("__Installer")).unwrap();
    std::fs::write(
        game.join(ea_app::MARKER),
        "<contentIDs><contentID>16425845</contentID><contentID>16425845_oa</contentID></contentIDs>",
    )
    .unwrap();
    let store = Store::new(root.join("data"));
    std::fs::create_dir_all(&store.root).unwrap();
    let got = root.join("url.txt");
    let mut config = store.config();
    config.launch.ea_launch_command = Some(format!("printf %s {{url}} > '{}'", got.display()));
    store.save_config(&config).unwrap();
    (root, game, store, got)
}

#[cfg(unix)]
fn stage_journal(store: &Store, game: &Path, sha256: &str) -> PathBuf {
    let journal = offline::journal_path(&store.root);
    std::fs::create_dir_all(journal.parent().unwrap()).unwrap();
    let slot = game.join("EAAntiCheat.GameServiceLauncher.exe");
    let line = serde_json::json!({
        "op": "copy", "from": "", "to": slot.display().to_string(), "source": "stub", "sha256": sha256,
    });
    std::fs::write(&journal, format!("{line}\n")).unwrap();
    journal
}

#[cfg(unix)]
#[test]
fn a_stub_gone_seconds_after_staging_stops_before_the_launch_link() {
    let (root, game, store, got) = ea_copy("stub-gone");
    stage_journal(&store, &game, "0123");
    let session = root.join("session");
    std::fs::create_dir_all(&session).unwrap();
    let since = Instant::now();
    let err = start(&store, &game, &[], &session, &[]).err().unwrap();
    assert!(since.elapsed() >= STUB_SETTLE - Duration::from_millis(500));
    let block = offline::stub_removed(&game);
    assert_eq!(err.to_string(), block.text());
    assert!(err.to_string().contains("antivirus"), "{err}");
    assert!(err.to_string().contains(&game.display().to_string()), "{err}");
    assert_eq!(
        launch::Failure::read(&store.root).map(|f| f.cause),
        Some(launch::Cause::Blocked(block))
    );
    assert!(!got.exists(), "the launch link was sent");
    assert!(!session.join(HANDOFF_LOG).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn a_stub_in_place_after_staging_lets_the_link_go() {
    let (root, game, store, _) = ea_copy("stub-there");
    let slot = game.join("EAAntiCheat.GameServiceLauncher.exe");
    std::fs::write(&slot, "stub").unwrap();
    let sha = swofty_core::game_folder::baseline::sha256_file(&slot).unwrap();
    let journal = stage_journal(&store, &game, &sha);
    std::fs::File::options()
        .write(true)
        .open(&journal)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(30))
        .unwrap();
    let since = Instant::now();
    check_stub(&store, &game).unwrap();
    assert!(since.elapsed() < Duration::from_secs(1));
    assert_eq!(launch::Failure::read(&store.root), None);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn only_a_file_that_stays_gone_counts_as_removed() {
    let start = Instant::now();
    let mut gone = Gone::new(VANISH_GRACE);
    assert_eq!(gone.seen(true, start), None);
    assert_eq!(gone.seen(false, start), None);
    assert_eq!(gone.seen(false, start + VANISH_GRACE / 2), None);
    assert_eq!(
        gone.seen(true, start + VANISH_GRACE),
        None,
        "an EA app repair put a file there"
    );
    assert_eq!(gone.seen(false, start + VANISH_GRACE * 2), None);
    assert!(gone.seen(false, start + VANISH_GRACE * 3).is_some());
}

#[cfg(unix)]
pub(crate) fn ea_program() -> Vec<u8> {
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

/// A staged session whose stub has just left the slot, with `parked` as the
/// backup; what the wait then ends with.
#[cfg(unix)]
fn vanish(name: &str, parked: Option<&[u8]>, locked: bool) -> (PathBuf, PathBuf, Store, bool, String) {
    use std::os::unix::fs::PermissionsExt;
    let (root, game, store, _) = ea_copy(name);
    let slot = game.join("EAAntiCheat.GameServiceLauncher.exe");
    let backup = game.join("EAAntiCheat.GameServiceLauncher.exe.bak");
    std::fs::write(&slot, "stub").unwrap();
    let sha = swofty_core::game_folder::baseline::sha256_file(&slot).unwrap();
    std::fs::remove_file(&slot).unwrap();
    if let Some(bytes) = parked {
        std::fs::write(&backup, bytes).unwrap();
    }
    let journal = offline::journal_path(&store.root);
    std::fs::create_dir_all(journal.parent().unwrap()).unwrap();
    let rename = serde_json::json!({
        "op": "rename", "from": slot.display().to_string(), "to": backup.display().to_string(),
        "source": "", "sha256": "",
    });
    let copy = serde_json::json!({
        "op": "copy", "from": "", "to": slot.display().to_string(), "source": "stub", "sha256": sha,
    });
    std::fs::write(&journal, format!("{rename}\n{copy}\n")).unwrap();
    if locked {
        std::fs::set_permissions(&game, std::fs::Permissions::from_mode(0o555)).unwrap();
    }
    let err = vanished_after_link(&store, &game, Duration::ZERO)()
        .unwrap_err()
        .to_string();
    std::fs::set_permissions(&game, std::fs::Permissions::from_mode(0o755)).unwrap();
    let restored = match launch::Failure::read(&store.root).map(|f| f.cause) {
        Some(launch::Cause::Removed {
            program, restored, ..
        }) => {
            assert_eq!(program, slot);
            restored
        }
        other => panic!("{other:?}"),
    };
    (root, slot, store, restored, err)
}

#[cfg(unix)]
#[test]
fn a_stub_that_vanishes_during_the_wait_ends_it_with_eas_file_back() {
    let (root, slot, store, restored, err) = vanish("stub-vanishes", Some(&ea_program()), false);
    assert!(restored);
    assert!(err.contains("EA's file is back."), "{err}");
    assert_eq!(std::fs::read(&slot).unwrap(), ea_program());
    assert!(!offline::journal_path(&store.root).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn a_roll_back_that_leaves_no_ea_file_says_to_repair() {
    for (name, parked, locked) in [
        ("vanish-denied", Some(ea_program()), true),
        ("vanish-no-backup", None, false),
        ("vanish-stub-backup", Some(b"stub".to_vec()), false),
    ] {
        let (root, slot, _, restored, err) = vanish(name, parked.as_deref(), locked);
        assert!(!restored, "{name}");
        assert!(!slot.exists(), "{name}");
        assert!(err.contains("could not be put back"), "{name}: {err}");
        assert!(err.contains("repair F1 25 in the EA app"), "{name}: {err}");
        std::fs::remove_dir_all(&root).ok();
    }
}

/// An EA app copy with offline play's file still in the anti-cheat launcher's place, as an unfinished session
/// leaves it, with `parked` as EA's file in the backup.
#[cfg(unix)]
fn left_staged(name: &str, parked: Option<&[u8]>) -> (PathBuf, PathBuf, Store, PathBuf) {
    let (root, game, store, got) = ea_copy(name);
    std::fs::write(game.join(GAME_EXE), "game").unwrap();
    let slot = game.join("EAAntiCheat.GameServiceLauncher.exe");
    let backup = game.join("EAAntiCheat.GameServiceLauncher.exe.bak");
    std::fs::write(&slot, "stub").unwrap();
    if let Some(bytes) = parked {
        std::fs::write(&backup, bytes).unwrap();
    }
    let sha = swofty_core::game_folder::baseline::sha256_file(&slot).unwrap();
    let journal = stage_journal(&store, &game, &sha);
    let copy = std::fs::read_to_string(&journal).unwrap();
    let rename = serde_json::json!({
        "op": "rename", "from": slot.display().to_string(), "to": backup.display().to_string(),
        "source": "", "sha256": "",
    });
    std::fs::write(&journal, format!("{rename}\n{copy}")).unwrap();
    (root, game, store, got)
}

#[cfg(unix)]
fn stopped_for_eas_file(store: &Store) -> Option<bool> {
    match launch::Failure::read(&store.root)?.cause {
        launch::Cause::EaFileOut { repair } => Some(repair),
        other => panic!("{other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn a_start_as_installed_waits_until_eas_file_is_back() {
    use std::os::unix::fs::PermissionsExt;
    let (root, game, store, _) = left_staged("as-installed", Some(&ea_program()));
    std::fs::set_permissions(&game, std::fs::Permissions::from_mode(0o555)).unwrap();
    let blocked = check_as_installed(&store, &game);
    std::fs::set_permissions(&game, std::fs::Permissions::from_mode(0o755)).unwrap();
    let err = blocked.unwrap_err().to_string();
    assert!(err.contains("isn't back in the game folder yet"), "{err}");
    assert_eq!(stopped_for_eas_file(&store), Some(false));
    launch::Failure::clear(&store.root).unwrap();
    assert_eq!(
        check_as_installed(&store, &game).unwrap(),
        "as installed, with EA AntiCheat"
    );
    assert_eq!(stopped_for_eas_file(&store), None);
    let slot = game.join("EAAntiCheat.GameServiceLauncher.exe");
    assert_eq!(std::fs::read(&slot).unwrap(), ea_program());
    std::fs::write(&slot, "someone else's").unwrap();
    let how = check_as_installed(&store, &game).unwrap();
    assert!(!how.contains("with EA AntiCheat"), "{how}");
    assert_eq!(std::fs::read_to_string(&slot).unwrap(), "someone else's");
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn starting_the_installed_copy_stops_before_the_link_without_eas_file() {
    let (root, game, store, got) = left_staged("installed-no-backup", None);
    let g = Game::locate(&store.root, game).unwrap();
    let err = launch_installed(&store, &g, false, true).unwrap_err().to_string();
    assert!(err.contains("choose Repair for F1 25"), "{err}");
    assert_eq!(stopped_for_eas_file(&store), Some(true));
    assert!(!got.exists(), "the launch link was sent");
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn hands_the_link_to_the_configured_command() {
    let root = std::env::temp_dir().join(format!("swofty-ea-handoff-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = root.join("F1 25");
    std::fs::create_dir_all(game.join("__Installer")).unwrap();
    std::fs::write(
        game.join(ea_app::MARKER),
        "<contentIDs><contentID>16425845</contentID><contentID>16425845_oa</contentID></contentIDs>",
    )
    .unwrap();
    let store = Store::new(root.join("data"));
    std::fs::create_dir_all(&store.root).unwrap();
    let got = root.join("url.txt");
    let mut config = store.config();
    config.launch.ea_launch_command = Some(format!("printf %s {{url}} > '{}'", got.display()));
    store.save_config(&config).unwrap();
    let url = ea_app::install_url(&game, &["-vr".into()]).unwrap();
    let mut c = handoff(&store).unwrap().command(&url);
    assert!(c.status().unwrap().success());
    assert_eq!(
        std::fs::read_to_string(&got).unwrap(),
        "origin2://game/launch?offerIds=16425845,16425845_oa&autoDownload=1&cmdParams=-vr"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_handoff_windows_refuses_with_740_names_what_to_untick() {
    let root = std::env::temp_dir().join(format!("swofty-ea-740-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let store = Store::new(root.join("data"));
    std::fs::create_dir_all(&store.root).unwrap();
    let exe = r"C:\Program Files\Electronic Arts\EA Desktop\EA Desktop\EALauncher.exe";
    let h = Handoff::Program(vec![exe.into(), "%1".into()]);
    let c = h.command("origin2://game/launch?offerIds=16425845");
    let err = handoff_failed(&store, &c, &h, &std::io::Error::from_raw_os_error(740)).to_string();
    assert!(
        err.starts_with("EALauncher.exe is set to run as administrator, so Windows won't start it"),
        "{err}"
    );
    assert!(
        err.contains(&format!("Right-click {exe}, open Properties > Compatibility")),
        "{err}"
    );
    assert!(err.contains("\"Change settings for all users\""), "{err}");
    assert!(!err.contains("Swofty Launcher as administrator"), "{err}");
    match launch::Failure::read(&store.root).map(|f| f.cause) {
        Some(launch::Cause::RunAsAdmin(r)) => {
            assert_eq!(r.exes.first(), Some(&std::path::PathBuf::from(exe)));
            assert!(!r.game);
        }
        other => panic!("{other:?}"),
    }
    launch::Failure::clear(&store.root).unwrap();
    let err = handoff_failed(&store, &c, &h, &std::io::Error::from_raw_os_error(2)).to_string();
    assert!(
        err.starts_with(&format!("could not run {h} to hand the launch link")),
        "{err}"
    );
    assert_eq!(launch::Failure::read(&store.root), None);
    assert!(refused_elevation(&store, c.get_program(), &std::io::Error::other("x")).is_none());
    std::fs::remove_dir_all(&root).ok();
}

const REFUSED_LINE: &str = "10:06:01.380 [stub] [offline] CreateProcessW failed, error 740 \
                            (ERROR_ELEVATION_REQUIRED): Windows will only start F1_25.exe as administrator";

#[test]
fn only_the_session_launchers_lines_since_the_link_count() {
    let root = std::env::temp_dir().join(format!("swofty-ea-stub-log-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(&root).unwrap();
    let log = root.join("loader.log");
    let since = |log: &Path| (LogMark::read(log), std::fs::metadata(log).map_or(0, |m| m.len()));
    assert_eq!(written_after(&log, None, 0), "");
    std::fs::write(&log, format!("{REFUSED_LINE}\n")).unwrap();
    let (mark, from) = since(&log);
    assert!(!compat::stub_needs_elevation(&written_after(
        &log,
        mark.as_ref(),
        from
    )));
    std::fs::OpenOptions::new()
        .append(true)
        .open(&log)
        .and_then(|mut f| std::io::Write::write_all(&mut f, format!("{REFUSED_LINE}\n").as_bytes()))
        .unwrap();
    assert!(compat::stub_needs_elevation(&written_after(
        &log,
        mark.as_ref(),
        from
    )));
    std::fs::write(
        &log,
        "10:07:00.000 [stub] [offline] session launcher invoked, args: <none>\n",
    )
    .unwrap();
    let (mark, from) = since(&log);
    std::fs::write(&log, format!("{REFUSED_LINE}\n")).unwrap();
    assert!(
        compat::stub_needs_elevation(&written_after(&log, mark.as_ref(), from)),
        "a log started again counts from its start"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn a_session_launcher_windows_refuses_with_740_ends_the_wait_at_once() {
    let (root, game, store, _) = ea_copy("stub-740");
    let log = game.join(LOADER_LOG);
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    std::fs::write(&log, format!("{REFUSED_LINE} (an earlier session)\n")).unwrap();
    let mut config = store.config();
    config.launch.ea_launch_command = Some(format!(
        ": {{url}}; sleep 0.3; printf '%s\\n' '{REFUSED_LINE}' >> '{}'",
        log.display()
    ));
    store.save_config(&config).unwrap();
    let session = root.join("session");
    std::fs::create_dir_all(&session).unwrap();
    let before: Vec<u32> = game_processes().iter().map(|g| g.pid).collect();
    let since = Instant::now();
    let err = start(&store, &game, &[], &session, &before).err().unwrap();
    assert!(since.elapsed() < Duration::from_secs(10), "{:?}", since.elapsed());
    let refused = compat::game_refused_in(&[], &game);
    assert_eq!(err.to_string(), refused.text());
    assert!(
        err.to_string()
            .contains("running Swofty Launcher as administrator doesn't help"),
        "{err}"
    );
    assert_eq!(
        launch::Failure::read(&store.root).map(|f| f.cause),
        Some(launch::Cause::RunAsAdmin(refused))
    );
    assert!(!store.root.join(steam_client::STAGE_FILE).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn a_hand_off_whose_program_is_not_found_names_the_setting_and_the_quotes() {
    let status = std::process::Command::new("sh")
        .args(["-c", "/nowhere/Proton - Experimental/proton run x"])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    let hint = handoff_hint(status.code());
    assert!(hint.contains("launch.ea_launch_command"), "{hint}");
    assert!(
        hint.contains("put quotes around a path that has spaces"),
        "{hint}"
    );
    assert!(handoff_hint(Some(126)).contains("could not run"));
    assert_eq!(handoff_hint(Some(1)), "");
    assert_eq!(handoff_hint(None), "");
}

#[cfg(unix)]
#[test]
fn sees_an_update_that_replaced_the_installed_exe_or_database() {
    use swofty_core::build::GVDB;
    let (root, game, _, _) = ea_copy("updated-files");
    let db = game.join(GVDB);
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    std::fs::write(game.join(GAME_EXE), "exe 1.0.141").unwrap();
    std::fs::write(&db, "database built for 1.0.141").unwrap();
    let installed = update::Installed::read(&game);
    assert!(installed.replaced(&game).is_empty());
    std::fs::remove_file(&db).unwrap();
    std::fs::write(&db, "stock 1.0.145").unwrap();
    assert_eq!(installed.replaced(&game), [GVDB]);
    std::fs::write(game.join(GAME_EXE), "exe 1.0.145").unwrap();
    assert_eq!(installed.replaced(&game), [GAME_EXE, GVDB]);
    let same_size = update::Installed::read(&game);
    std::fs::File::options()
        .write(true)
        .open(&db)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    assert_eq!(same_size.replaced(&game), [GVDB]);
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn closes_a_game_started_on_an_update_only_over_an_installed_profile() {
    use swofty_core::build::GVDB;
    let mut game = std::process::Command::new("sleep").arg("30").spawn().unwrap();
    let pid = game.id();
    assert_eq!(update::close_if_updated(pid, &[], true), None);
    assert_eq!(update::close_if_updated(pid, &[GVDB], false), None);
    assert_eq!(
        game.try_wait().unwrap(),
        None,
        "a game with nothing to fear was closed"
    );
    let since = Instant::now();
    assert_eq!(
        update::close_if_updated(pid, &[GAME_EXE, GVDB], true),
        Some(update::Updated {
            files: vec![GAME_EXE, GVDB]
        })
    );
    let status = game.wait().unwrap();
    assert_eq!(std::os::unix::process::ExitStatusExt::signal(&status), Some(9));
    assert!(since.elapsed() < Duration::from_secs(5), "{:?}", since.elapsed());
    assert_eq!(
        update::Updated { files: vec![GVDB] }.to_string(),
        format!("the EA app updated F1 25 as it started it ({GVDB} replaced)")
    );
}
