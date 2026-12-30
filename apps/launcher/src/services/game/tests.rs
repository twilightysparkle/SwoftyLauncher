use std::path::Path;

use swofty_core::diagnostics::launch;
use swofty_core::game_folder::baseline::{Baseline, FileRecord, Objects, Source};
use swofty_core::game_folder::journal::{Journal, Op};
use swofty_core::game_folder::recovery;
use swofty_core::install::Game;
use swofty_core::platform::app_control::Block;
use swofty_core::store::Store;

use super::import_retry::{IMPORT_RETRY_SECS, RetryGate, should_retry_import};
use super::restore::clear_after_restore;
use super::run::{
    cause_first, crash, explain, failure_line, launch_failure, not_started, run_args, short_drives,
};
use swofty_core::session::LaunchMode;

fn idle_steam() -> RetryGate {
    RetryGate {
        game_running: false,
        pending: true,
        launch_in_progress: false,
        steam_usable: true,
        ea_copy: false,
        now: 1000,
        last: 0,
    }
}

#[test]
fn a_steam_copy_with_nothing_running_retries_the_import() {
    assert!(should_retry_import(idle_steam()));
}

#[test]
fn an_ea_copy_never_retries_the_import() {
    assert!(!should_retry_import(RetryGate {
        ea_copy: true,
        ..idle_steam()
    }));
}

#[test]
fn a_launch_in_progress_never_retries_the_import() {
    assert!(!should_retry_import(RetryGate {
        launch_in_progress: true,
        ..idle_steam()
    }));
    assert!(!should_retry_import(RetryGate {
        game_running: true,
        ..idle_steam()
    }));
}

#[test]
fn the_import_retry_needs_a_usable_steam_and_a_pending_import() {
    assert!(!should_retry_import(RetryGate {
        steam_usable: false,
        ..idle_steam()
    }));
    assert!(!should_retry_import(RetryGate {
        pending: false,
        ..idle_steam()
    }));
}

#[test]
fn the_import_retries_are_spaced() {
    let g = idle_steam();
    assert!(!should_retry_import(RetryGate {
        last: g.now - IMPORT_RETRY_SECS + 1,
        ..g
    }));
    assert!(should_retry_import(RetryGate {
        last: g.now - IMPORT_RETRY_SECS,
        ..g
    }));
}

#[test]
fn a_cli_that_does_not_start_says_so_in_the_launch_log() {
    let root = std::env::temp_dir().join(format!("swofty-launcher-not-started-{}", std::process::id()));
    std::fs::create_dir_all(root.join("state")).unwrap();
    let store = Store::new(&root);
    let log = root.join("state/launcher-run.log");
    let cli = Path::new(r"C:\Swofty\bin\swofty.exe");
    let missing = std::io::Error::from_raw_os_error(2);
    assert_eq!(not_started(&store, &log, cli, &missing), missing.to_string());
    let written = std::fs::read_to_string(&log).unwrap();
    assert_eq!(
        written,
        format!("swofty-launcher: could not start {}: {missing}\n", cli.display())
    );
    assert_eq!(launch::Failure::read(&root), None);
    let blocked = std::io::Error::from_raw_os_error(4551);
    let text = not_started(&store, &log, cli, &blocked);
    let written = std::fs::read_to_string(&log).unwrap();
    match Block::of(cli, &blocked) {
        Some(b) => {
            assert_eq!(text, b.text());
            assert!(
                written.ends_with(&format!("swofty-launcher: {}\n", b.headline())),
                "{written}"
            );
            assert_eq!(
                launch::Failure::read(&root).map(|f| f.cause),
                Some(launch::Cause::Blocked(b))
            );
        }
        None => assert_eq!(text, blocked.to_string()),
    }
    assert!(written.contains("could not start"), "{written}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_failed_launch_shows_the_first_line_of_the_wrappers_error() {
    let log = "[info] installing profile default\nswofty: 2 UI edit(s) break rules the game's UI loader enforces:\n  a.erp: b.ui: page.kid: on pressed -> missing page.gone\n  a.erp: b.ui: page.kid: id\n";
    assert_eq!(
        failure_line(log).as_deref(),
        Some("2 UI edit(s) break rules the game's UI loader enforces")
    );
    assert_eq!(failure_line("[info] starting\nexit\n").as_deref(), Some("exit"));
    assert_eq!(failure_line("\n"), None);
}

#[test]
fn play_passes_a_profile_that_starts_with_a_dash_as_the_profiles_value() {
    let args = run_args(
        Path::new("/data"),
        "-swofty",
        Path::new("/games/F1 25"),
        LaunchMode::Normal,
        false,
        false,
    );
    assert_eq!(
        args,
        [
            "--data-dir=/data",
            "--profile=-swofty",
            "run",
            "--apply",
            "--game=/games/F1 25"
        ]
    );
    let vr = run_args(
        Path::new("/data"),
        "grid",
        Path::new("/g"),
        LaunchMode::Vr,
        true,
        true,
    );
    assert_eq!(
        vr,
        [
            "--data-dir=/data",
            "--profile=grid",
            "run",
            "--apply",
            "--vr",
            "--steam-saves-once",
            "--ask-missing-entrants",
            "--game=/g"
        ]
    );
}

#[test]
fn a_command_line_the_cli_refused_shows_claps_error() {
    let log = "error: unexpected argument '-s' found\n\nUsage: swofty.exe [OPTIONS] <COMMAND>\n\nFor more information, try '--help'.\n";
    assert_eq!(
        failure_line(log).as_deref(),
        Some("the swofty command refused its command line: unexpected argument '-s' found")
    );
    let tipped = "swofty: t.x: its command build has the name of a built-in command or another addon's; run it as swofty t.x:build\n\
                  error: unexpected argument '--frobnicate' found\n\n  tip: to pass '--frobnicate' as a value, use '-- --frobnicate'\n\n\
                  Usage: swofty run --apply\n\nFor more information, try '--help'.\n";
    assert_eq!(
        failure_line(tipped).as_deref(),
        Some("the swofty command refused its command line: unexpected argument '--frobnicate' found")
    );
    assert_eq!(
        failure_line("[wrapper] error: x\nswofty: the wrapper exited\n").as_deref(),
        Some("the wrapper exited")
    );
}

#[test]
fn a_launch_that_exits_without_a_word_says_how_it_exited() {
    assert_eq!(
        launch_failure("", None),
        "the launch exited before the game started"
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        let status = std::process::ExitStatus::from_raw(2 << 8);
        assert_eq!(
            launch_failure("\n", Some(status)),
            format!("the swofty command exited ({status}) before the game started, without saying why")
        );
    }
    assert_eq!(launch_failure("swofty: no room\n", None), "no room");
}

#[test]
fn a_crash_is_an_ntstatus_error_or_a_fatal_signal() {
    assert!(crash(Some(0xC000_0005_u32 as i32), None));
    assert!(crash(Some(0xC000_0409_u32 as i32), None));
    assert!(crash(Some(0xC000_00FD_u32 as i32), None));
    assert!(!crash(Some(0xC000_013A_u32 as i32), None), "Ctrl-C");
    for code in [0, 1, 3, 101, 255] {
        assert!(!crash(Some(code), None), "{code}");
    }
    for signal in [4, 6, 7, 8, 11] {
        assert!(crash(None, Some(signal)), "{signal}");
    }
    for signal in [2, 9, 15] {
        assert!(!crash(None, Some(signal)), "{signal}");
    }
    assert!(!crash(None, None));
}

#[test]
fn a_cli_that_crashed_without_its_error_says_it_crashed() {
    #[cfg(unix)]
    let crashed = {
        use std::os::unix::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(11)
    };
    #[cfg(windows)]
    let crashed = {
        use std::os::windows::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(0xC000_0005)
    };
    let said = format!(
        "the swofty command crashed ({crashed}) before the game started. Reinstall Swofty Launcher with the \
         installer from launcher.swofty.net; your addons and settings are kept"
    );
    assert_eq!(launch_failure("", Some(crashed)), said);
    assert_eq!(
        launch_failure(
            "[info] launching F1 25 directly; waiting for the wrapper, output in C:\\Swofty\\state/wrapper-run.log\n",
            Some(crashed)
        ),
        said
    );
    assert_eq!(
        launch_failure(
            "swofty: the wrapper exited (exit code: 1) before the game started: Heavier Damage conflicts with \
             Formula NASCAR. Turn one of them off on the Addons page\n",
            Some(crashed)
        ),
        "the wrapper exited (exit code: 1) before the game started: Heavier Damage conflicts with Formula \
         NASCAR. Turn one of them off on the Addons page",
        "the error the CLI wrote before it crashed"
    );
    #[cfg(windows)]
    assert_eq!(
        said,
        "the swofty command crashed (exit code: 0xc0000005) before the game started. Reinstall Swofty \
         Launcher with the installer from launcher.swofty.net; your addons and settings are kept"
    );
}

#[test]
fn a_wrapper_failure_leads_with_its_innermost_cause() {
    let blocked = "the download was blocked on this PC or network, typically by antivirus HTTPS or web \
                   scanning, a VPN or proxy, a network filter or a Wi-Fi login page; turning that off or trying \
                   another network fixes it";
    let log = format!(
        "[info] building profile default\n\
         [wrapper] downloading offline play 0.3.11 from https://x\n\
         swofty: the wrapper exited (exit code: 1) before the game started: downloading the offline play \
         extension: offline play 0.3.11: {blocked}\n\
         (could not download https://x/v0.3.11/f1op_hook.dll: io: received corrupt message of type \
         InvalidContentType)\n"
    );
    let failure = failure_line(&log).unwrap();
    assert!(
        failure.starts_with("the wrapper exited (exit code: 1)"),
        "{failure}"
    );
    assert_eq!(
        cause_first(&failure),
        format!("{blocked} (downloading the offline play extension: offline play 0.3.11)")
    );
    assert_eq!(
        cause_first(
            "the wrapper exited (exit status: 3) before the game started: version.dll already exists in the \
             game folder; run swofty restore"
        ),
        "version.dll already exists in the game folder; run swofty restore"
    );
    assert_eq!(
        cause_first(
            "the wrapper exited (signal: 9 (SIGKILL)) while the game was running: installing profile default: \
             /games/F1 25/swofty/x.erp: Permission denied (os error 13)"
        ),
        "Permission denied (os error 13) (installing profile default: /games/F1 25/swofty/x.erp)"
    );
    for kept in [
        r"the wrapper exited (exit code: 1) before the game started without output; see C:\Swofty\state\wrapper-run.log",
        "the wrapper did not start within 10 min; check the Steam launch option (swofty doctor)",
        "building profile default: reading x: missing",
        "required mod files are missing, so F1 25 did not start",
    ] {
        assert_eq!(cause_first(kept), kept);
    }
}

#[test]
fn an_addon_that_needs_a_newer_game_shows_the_update() {
    let outdated = "Classic Seasons needs F1 25 1.0.145.2472, the latest update. Your F1 25 is 1.0.136.6820. \
                    Update F1 25 in Steam or the EA app, then press Play again.";
    let log = format!(
        "[info] launching F1 25 directly; waiting for the wrapper, output in C:\\Swofty\\state/wrapper-run.log\n\
         [wrapper] [info] installing profile default\n\
         swofty: the wrapper exited (exit code: 1) before the game started: {outdated}\n\
         (applying swofty.classic-seasons: eaid://ui_package/databases/overrides.uidb: \
         overrides.Contents.teams.Contents.mp_team_select_logos.Contents: no entry [Name=vanamersfoort_26])\n"
    );
    let failure = failure_line(&log).unwrap();
    assert_eq!(
        failure,
        format!("the wrapper exited (exit code: 1) before the game started: {outdated}")
    );
    assert_eq!(cause_first(&failure), outdated);
}

#[test]
fn a_row_an_earlier_addon_removed_leads_with_that_addon() {
    let what = "Korea edits that row, but SERPS Ineos Mercedes Concept - Arabic Modder renamed it earlier in the \
                load. Turn SERPS Ineos Mercedes Concept - Arabic Modder off, or move it after Korea";
    let doing = "applying pajko.korea: track_data.game_setup.TrackDataSet[_metadata_=f2_2026]: no row matches, \
                 even after every addon's changes";
    let log = format!(
        "[info] building profile myteamporsche\n\
         swofty: the wrapper exited (exit code: 1) before the game started: {doing}: {what}\n"
    );
    let failure = failure_line(&log).unwrap();
    assert_eq!(cause_first(&failure), format!("{what} ({doing})"));
}

fn exited(code: i32) -> std::process::ExitStatus {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(code << 8)
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(code as u32)
    }
}

const EMPTY_PANIC: &str =
    "swofty: the wrapper exited (exit code: 101) before the game started without saying why; see x.log\n";

#[test]
fn an_empty_panic_names_the_drive_with_little_room_as_the_cause() {
    let short = [("C:".to_owned(), 0)];
    let said = explain(EMPTY_PANIC, Some(exited(1)), &short, &|_| None);
    assert!(
        said.contains("there is little room left. Drive C has 0.0 GB free"),
        "{said}"
    );
    assert!(said.contains("Settings > Storage"), "{said}");
}

#[test]
fn an_empty_panic_with_enough_room_asks_for_the_logs() {
    let said = explain(EMPTY_PANIC, Some(exited(1)), &[], &|_| None);
    assert!(said.contains("Press Send logs"), "{said}");
}

#[test]
fn a_crash_keeps_its_message_and_low_room_is_only_added() {
    #[cfg(unix)]
    let crashed = {
        use std::os::unix::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(11)
    };
    #[cfg(windows)]
    let crashed = exited(0xC000_0005_u32 as i32);
    let short = [("C:".to_owned(), 0)];
    let said = explain("", Some(crashed), &short, &|_| None);
    assert!(said.starts_with("the swofty command crashed"), "{said}");
    assert!(said.ends_with(". Drive C has 0.0 GB free"), "{said}");
    assert!(!said.contains("little room"), "{said}");
}

#[test]
fn an_error_without_the_swofty_prefix_stays() {
    let log = "[loader] version.dll could not load swofty_core.dll\n";
    let said = explain(log, Some(exited(1)), &[], &|_| None);
    assert_eq!(said, "[loader] version.dll could not load swofty_core.dll");
}

#[test]
fn a_full_drive_keeps_the_written_error_and_gets_the_advice() {
    let log = "swofty: the wrapper exited (exit code: 228) before the game started: a drive ran out of space: D:\\a.erp: no space\n";
    let said = explain(log, Some(exited(228)), &[], &|_| None);
    assert!(said.contains("D:\\a.erp). Free up space on drive D"), "{said}");
    let said = explain("swofty: \n", Some(exited(228)), &[], &|_| None);
    assert!(said.starts_with("a drive ran out of space"), "{said}");
}

#[test]
fn a_drive_is_named_as_explorer_names_it() {
    let paths = [std::path::PathBuf::from(r"\\?\C:\Games\F1 25")];
    let short = short_drives(paths.into_iter(), |path| {
        let name = path.to_str()?.split('\\').next()?.to_owned();
        Some((
            swofty_core::platform::disk::Volume {
                id: name.clone(),
                name,
            },
            0,
        ))
    });
    assert_eq!(short, [("C:".to_owned(), 0)]);
}

/// The finished text as the play bar leads with it, with C: low and D: at `d_free`.
fn bar_with_d(log: &str, status: std::process::ExitStatus, d_free: Option<u64>) -> String {
    let short = [("C:".to_owned(), 1_288_490_189)];
    cause_first(&explain(log, Some(status), &short, &|drive| {
        assert_eq!(drive, 'D');
        d_free
    }))
}

fn bar(log: &str, status: std::process::ExitStatus) -> String {
    bar_with_d(log, status, Some(0))
}

#[test]
fn the_play_bar_keeps_the_error_ahead_of_a_low_drive() {
    let log =
        "swofty: the wrapper exited (exit code: 1) before the game started: building the database: no room\n";
    assert_eq!(
        bar(log, exited(1)),
        "no room (building the database). Drive C has 1.2 GB free"
    );
    let log = "swofty: the wrapper exited (exit code: 0xc0000005) before the game started without saying why; see x.log\n";
    assert_eq!(
        bar(log, exited(1)),
        "the wrapper exited (exit code: 0xc0000005) before the game started without saying why; see x.log. Drive C has 1.2 GB free"
    );
    #[cfg(windows)]
    assert_eq!(
        bar("", exited(0xC000_0005_u32 as i32)),
        "the swofty command crashed (exit code: 0xc0000005) before the game started. Reinstall Swofty Launcher with \
         the installer from launcher.swofty.net; your addons and settings are kept. Drive C has 1.2 GB free"
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        let said = bar("", std::process::ExitStatus::from_raw(11));
        assert!(said.starts_with("the swofty command crashed ("), "{said}");
        assert!(
            said.ends_with("settings are kept. Drive C has 1.2 GB free"),
            "{said}"
        );
    }
}

fn full_at(path: &str) -> String {
    format!(
        "swofty: the wrapper exited (exit code: 228) before the game started: a drive ran out of space: {path}: no space\n"
    )
}

#[test]
fn an_error_that_names_a_path_points_at_its_drive_alone() {
    let advice = "then press Play again. Settings > Storage shows what takes it";
    let log = full_at(r"D:\a.erp");
    assert_eq!(
        bar(&log, exited(228)),
        format!(
            r"no space (a drive ran out of space: D:\a.erp). Drive D has 0.0 GB free. Free up space on drive D, {advice}"
        )
    );
    assert_eq!(
        bar_with_d(&log, exited(228), None),
        format!(r"no space (a drive ran out of space: D:\a.erp). Free up space on drive D, {advice}")
    );
    for path in ["/home/p/a.erp", r"\\nas\games\a.erp"] {
        assert_eq!(
            bar(&full_at(path), exited(228)),
            format!("no space (a drive ran out of space: {path}). Free up space, {advice}")
        );
    }
}

#[test]
fn the_play_bar_says_an_empty_panic_whole() {
    assert_eq!(
        bar(EMPTY_PANIC, exited(1)),
        "Swofty stopped before the game started, and there is little room left. Drive C has 1.2 GB free. Free up \
         space there, then press Play again. Settings > Storage shows what takes it"
    );
}

/// A data folder with something in its build cache, and a game folder to restore.
fn cache_and_game(name: &str) -> (std::path::PathBuf, Store, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("swofty-launcher-clear-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = root.join("game");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::write(game.join(swofty_core::GAME_EXE), "exe").unwrap();
    let data = root.join("data");
    std::fs::create_dir_all(data.join("cache")).unwrap();
    std::fs::write(data.join("cache/file"), [0; 10]).unwrap();
    let store = Store::new(data);
    (root, store, game)
}

#[test]
fn tmp_leftovers_clear() {
    let (root, store, game) = cache_and_game("tmp");
    std::fs::create_dir_all(Journal::dir(&store.root)).unwrap();
    let leftover = Journal::dir(&store.root).join("18f06e2befb8e074-19412.json.tmp");
    std::fs::write(leftover, "{ \"schema_version\": 1, ").unwrap();
    assert_eq!(clear_after_restore(&store, Some(game)), Ok((10, None)));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn open_journal_restores_first_then_clears() {
    for name in ["none", "open", "damaged"] {
        let (root, store, game) = cache_and_game(name);
        match name {
            "open" => {
                Journal::create(&store.root, "default", "test", true).unwrap();
            }
            "damaged" => {
                std::fs::create_dir_all(Journal::dir(&store.root)).unwrap();
                std::fs::write(Journal::dir(&store.root).join("1.json"), [0; 64]).unwrap();
            }
            _ => {}
        }
        let (freed, restored) = clear_after_restore(&store, Some(game)).unwrap();
        assert_eq!((freed, restored.is_some()), (10, name != "none"), "{name}");
        assert!(!store.root.join("cache/file").exists(), "{name}");
        assert!(!Journal::any_damaged(&store.root).unwrap(), "{name}");
        let retired = std::fs::read_dir(Journal::retired_dir(&store.root)).map_or(0, |files| files.count());
        assert_eq!(retired, usize::from(name == "damaged"), "{name}");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn clear_cache_names_what_could_not_be_restored_and_clears_nothing() {
    let (root, store, game) = cache_and_game("left");
    std::fs::write(game.join("changed.bin"), "someone else's").unwrap();
    let mut journal = Journal::create(&store.root, "default", "test", true).unwrap();
    journal
        .begin_all([(
            Op::ReplaceFile,
            "changed.bin".to_owned(),
            Some("a".repeat(64)),
            Some("b".repeat(64)),
        )])
        .unwrap();
    journal.done(0).unwrap();
    journal.commit().unwrap();
    std::fs::write(Journal::dir(&store.root).join("1.json"), [0; 64]).unwrap();
    let why = clear_after_restore(&store, Some(game)).unwrap_err();
    assert!(why.contains("changed.bin"), "{why}");
    assert!(store.root.join("cache/file").exists());
    assert!(
        Journal::any_damaged(&store.root).unwrap(),
        "the damaged journal stays where it was"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn clear_cache_with_nothing_applied_leaves_the_game_folder_alone() {
    let (root, store, game) = cache_and_game("vanilla");
    let changed = game.join("changed.bin");
    std::fs::write(&changed, "original").unwrap();
    let identity = Game::locate(&store.root, game.clone()).unwrap().identity;
    let objects = Objects {
        root: store.root.join("baseline/objects"),
    };
    let mut baseline = Baseline::load_or_new(&store.root, &identity).unwrap();
    let record = FileRecord {
        size: 8,
        sha256: objects.put_file(&changed).unwrap(),
        source: Source::FirstSight,
    };
    baseline.files.insert("changed.bin".to_owned(), record);
    baseline.save(&store.root).unwrap();
    std::fs::write(&changed, "a mod installed by hand").unwrap();
    assert_eq!(clear_after_restore(&store, Some(game)), Ok((10, None)));
    assert_eq!(
        std::fs::read_to_string(&changed).unwrap(),
        "a mod installed by hand"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_journal_of_a_copy_that_is_gone_does_not_keep_the_cache() {
    let (root, store, game) = cache_and_game("gone");
    let changed = game.join("changed.bin");
    std::fs::write(&changed, "a mod installed by hand").unwrap();
    let mut journal = Journal::create(&store.root, "default", "test", true).unwrap();
    journal.game = Some(root.join("drive/library/F1 25"));
    journal.save().unwrap();
    assert_eq!(clear_after_restore(&store, Some(game.clone())), Ok((10, None)));
    assert_eq!(
        std::fs::read_to_string(&changed).unwrap(),
        "a mod installed by hand"
    );
    assert_eq!(Journal::open(&store.root).unwrap().len(), 1);

    // A damaged journal is still answered for by a restore.
    std::fs::create_dir_all(store.root.join("cache")).unwrap();
    std::fs::write(store.root.join("cache/file"), [0; 10]).unwrap();
    std::fs::write(Journal::dir(&store.root).join("1.json"), [0; 64]).unwrap();
    let (freed, restored) = clear_after_restore(&store, Some(game)).unwrap();
    assert_eq!((freed, restored.is_some()), (10, true));
    assert!(!Journal::any_damaged(&store.root).unwrap());
    assert_eq!(Journal::open(&store.root).unwrap().len(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_damaged_journal_stays_while_another_copy_still_has_mods() {
    let (root, store, game) = cache_and_game("copies");
    let other = root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join(swofty_core::GAME_EXE), "exe").unwrap();
    let owner = serde_json::json!({ "data": store.root });
    std::fs::write(other.join(recovery::OWNER_FILE), owner.to_string()).unwrap();
    let mut config = store.config();
    config.games.added = vec![other.clone()];
    store.save_config(&config).unwrap();
    std::fs::create_dir_all(Journal::dir(&store.root)).unwrap();
    std::fs::write(Journal::dir(&store.root).join("1.json"), [0; 64]).unwrap();

    let why = clear_after_restore(&store, Some(game.clone())).unwrap_err();
    assert!(why.contains(&other.display().to_string()), "{why}");
    assert!(store.root.join("cache/file").exists());
    assert!(Journal::any_damaged(&store.root).unwrap());

    let (freed, restored) = clear_after_restore(&store, Some(other)).unwrap();
    assert_eq!((freed, restored.is_some()), (10, true));
    assert!(!Journal::any_damaged(&store.root).unwrap());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn clear_cache_without_a_game_folder_keeps_the_cache_while_a_journal_is_left() {
    let (root, store, _) = cache_and_game("lost");
    let journal = Journal::create(&store.root, "default", "test", true).unwrap();
    assert!(clear_after_restore(&store, None).is_err());
    assert!(store.root.join("cache/file").exists());
    journal.close().unwrap();
    assert_eq!(clear_after_restore(&store, None), Ok((10, None)));
    std::fs::remove_dir_all(root).unwrap();
}
