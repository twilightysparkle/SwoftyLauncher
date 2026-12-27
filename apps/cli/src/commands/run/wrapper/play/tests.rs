use swofty_core::session::{
    LOADER_FALLBACK, LOADER_LOG, PERF_FALLBACK, PERF_LOG, SessionEnd, keep_game_logs,
};

use crate::commands::run::tests::{STALE, session_dir};

use super::*;

#[test]
fn keeps_the_loader_and_perf_logs_this_session_wrote() {
    let dir = session_dir("keep-logs");
    let game = dir.join("game");
    let session = dir.join("session");
    std::fs::create_dir_all(&session).unwrap();
    let loader = game.join(LOADER_LOG);
    let perf = game.join(PERF_LOG);
    let touch = |path: &Path, at: SystemTime| {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    };
    let launched = SystemTime::now();
    std::fs::write(&loader, STALE).unwrap();
    std::fs::write(&perf, "Swofty Launcher performance report\nold\n").unwrap();
    touch(&perf, launched - Duration::from_secs(600));
    let before = LogMark::read(&loader);
    let fallback = dir.join(LOADER_FALLBACK);
    let perf_fallback = dir.join(PERF_FALLBACK);
    keep_game_logs(&dir, &game, &session, before.as_ref(), launched);
    assert!(!session.join("loader.log").exists());
    assert!(!session.join("perf.log").exists());

    std::fs::create_dir_all(fallback.parent().unwrap()).unwrap();
    std::fs::write(&fallback, "attached in the data folder\n").unwrap();
    std::fs::write(
        &perf_fallback,
        "Swofty Launcher performance report\nan earlier session\n",
    )
    .unwrap();
    touch(&perf_fallback, launched - Duration::from_secs(600));
    keep_game_logs(&dir, &game, &session, before.as_ref(), launched);
    assert_eq!(
        std::fs::read_to_string(session.join("loader.log")).unwrap(),
        "attached in the data folder\n"
    );
    assert!(!session.join("perf.log").exists());

    std::fs::write(
        &perf_fallback,
        "Swofty Launcher performance report\nin the data folder\n",
    )
    .unwrap();
    touch(&perf_fallback, launched + Duration::from_secs(1));
    keep_game_logs(&dir, &game, &session, before.as_ref(), launched);
    assert_eq!(
        std::fs::read_to_string(session.join("perf.log")).unwrap(),
        "Swofty Launcher performance report\nin the data folder\n"
    );

    std::fs::write(&loader, "fresh\n").unwrap();
    std::fs::write(&perf, "Swofty Launcher performance report\nnew\n").unwrap();
    touch(&perf, launched + Duration::from_secs(1));
    keep_game_logs(&dir, &game, &session, before.as_ref(), launched);
    assert_eq!(
        std::fs::read_to_string(session.join("loader.log")).unwrap(),
        "fresh\n"
    );
    assert_eq!(
        std::fs::read_to_string(session.join("perf.log")).unwrap(),
        "Swofty Launcher performance report\nnew\n"
    );

    std::fs::write(
        fallback.with_file_name("crash-20261101-125350.txt"),
        "Swofty crash report\n",
    )
    .unwrap();
    keep_game_logs(&dir, &game, &session, before.as_ref(), launched);
    assert!(session.join("game-logs/crash-20261101-125350.txt").is_file());
    assert!(!fallback.with_file_name("crash-20261101-125350.txt").exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[cfg(unix)]
#[test]
fn a_game_ended_by_a_signal_has_no_exit_code_and_says_why() {
    let status = Command::new("sh").args(["-c", "kill -9 $$"]).status().unwrap();
    assert_eq!(status.code(), None);
    let end = SessionEnd::resolve(status.code(), &why_no_code(status), None, None);
    assert_eq!(
        (end.end, end.exit_code),
        (swofty_core::session::Ending::Unknown, None)
    );
    assert_eq!(
        end.reason,
        "the game's process was ended by signal 9, which leaves no exit code"
    );
}

#[test]
fn the_ea_session_env_file_carries_the_launcher_saves_switch() {
    use swofty_core::saves::launcher::OFF_ENV;
    let root = session_dir("ea-launcher-saves-off");
    let dir = root.join("game");
    std::fs::write(dir.join(GAME_EXE), "exe").unwrap();
    let g = Game {
        identity: swofty_core::game_folder::baseline::Identity::detect(&dir, Some(1)).unwrap(),
        dir,
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let session = root.join("session");
    std::fs::create_dir_all(&session).unwrap();
    let file = |config: &Config, request: &LaunchRequest| {
        let env = game_env(&store, config, request, &g, &session, false, false).unwrap();
        session_env::Contents::new(&request.id, 1_700_000_000, &env, &config.launch.env)
    };
    let once = LaunchRequest {
        id: "once".into(),
        steam_saves_once: true,
        ..Default::default()
    };
    let config = Config::default();
    assert_eq!(
        file(&config, &once).env.get(OFF_ENV).map(String::as_str),
        Some("off")
    );
    let mut off = Config::default();
    off.launch.env.insert(OFF_ENV.to_owned(), "off".to_owned());
    assert_eq!(
        file(&off, &LaunchRequest::default())
            .env
            .get(OFF_ENV)
            .map(String::as_str),
        Some("off")
    );
    if std::env::var_os(OFF_ENV).is_none() {
        assert_eq!(file(&config, &LaunchRequest::default()).env.get(OFF_ENV), None);
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn env_txt_hides_keys_and_tokens_and_the_game_still_gets_them() {
    let root = session_dir("env-txt-secrets");
    let dir = root.join("game");
    std::fs::write(dir.join(GAME_EXE), "exe").unwrap();
    let g = Game {
        identity: swofty_core::game_folder::baseline::Identity::detect(&dir, Some(1)).unwrap(),
        dir,
        user_reg: None,
    };
    let store = Store::new(root.join("data"));
    let session = root.join("session");
    std::fs::create_dir_all(&session).unwrap();
    let pem = "-----BEGIN PRIVATE KEY-----\nplanted-pem\n-----END PRIVATE KEY-----\n";
    let set = [
        ("SWOFTY_T_API_KEY", "planted-key", "[redacted]"),
        ("SWOFTY_T_DEPLOY", pem, "[redacted]"),
        ("SWOFTY_T_EMPTY", "", ""),
        ("SWOFTY_T_LINES", "one\r\ntwo", "one\\r\\ntwo"),
        ("SWOFTY_T_PLAIN", "a=b", "a=b"),
        ("SWOFTY_T_TOKEN", "planted\nuser=token", "[redacted]"),
    ];
    let mut config = Config::default();
    for (name, value, _) in set {
        config.launch.env.insert(name.to_owned(), value.to_owned());
    }
    let env = game_env(
        &store,
        &config,
        &LaunchRequest::default(),
        &g,
        &session,
        false,
        false,
    )
    .unwrap();
    let listed = std::fs::read_to_string(session.join("env.txt")).unwrap();
    for (name, value, shown) in set {
        assert_eq!(env.get(name).map(String::as_str), Some(value), "{name}");
        assert!(listed.lines().any(|l| l == format!("{name}={shown}")), "{name}");
    }
    assert_eq!(listed.lines().count(), env.len());
    assert!(!listed.contains("planted") && !listed.contains("user=token"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_game_the_session_closed_for_an_ea_update_ends_stopped_and_is_no_failed_launch() {
    use swofty_core::diagnostics::launch;
    use swofty_core::session::{Ending, SessionRecord};
    let root = session_dir("ea-updated-end");
    let game = root.join("game");
    let store = Store::new(root.join("data"));
    let dir = root.join("session");
    std::fs::create_dir_all(&dir).unwrap();
    let played = Played {
        code: Some(0),
        unread: String::new(),
        via_ea: true,
        closed: Some(crate::stores::ea::CLOSED),
        second: false,
        ended: 120.0,
    };
    assert_eq!(
        end_session(&store, &game, &dir, played, SystemTime::now(), None).unwrap(),
        0
    );
    let record = SessionRecord::read(&dir);
    assert_eq!(
        record.ended,
        Some(120.0),
        "the time the game ended, not the time it was recorded"
    );
    let end = record.end.unwrap();
    assert_eq!(end.end, Ending::Stopped);
    assert!(
        end.reason.starts_with(crate::stores::ea::CLOSED),
        "{}",
        end.reason
    );
    assert_eq!(launch::Failure::read(&store.root), None);
    let quit = Played {
        code: Some(0),
        unread: String::new(),
        via_ea: true,
        closed: None,
        second: false,
        ended: 240.0,
    };
    end_session(&store, &game, &dir, quit, SystemTime::now(), None).unwrap();
    assert!(
        launch::Failure::read(&store.root).is_some(),
        "an early clean exit is a failed launch"
    );
    std::fs::remove_dir_all(&root).ok();
}
