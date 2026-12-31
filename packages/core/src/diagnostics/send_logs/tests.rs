use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::files::*;
use super::overcooked_2::{BOX_SENT, PLAYER_LOG_CAP};
use super::summary::*;
use super::system::*;
use super::upload::{SendError, Sent, Stage, multipart, payload};
use super::*;
use crate::session::{LOADER_FALLBACK, LOADER_LOG, PERF_LOG};

fn tmp(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("swofty-sendlogs-{name}-{}-{n}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(path: &Path, data: impl AsRef<[u8]>) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, data).unwrap();
}

fn noise(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

fn fake_data(root: &Path) -> (Store, PathBuf) {
    let data = root.join("data");
    put(&data.join("state/launcher-run.log"), "launcher line\n");
    put(&data.join("state/wrapper-run.log"), "wrapper line\n");
    put(&data.join("state/offline.log"), "offline line\n");
    put(&data.join("state/placed.json"), "{}");
    put(&data.join("state/journal/1.json"), "{}");
    for (i, s) in [
        "20261017-090000",
        "20261018-090000",
        "20261019-090000",
        "20261020-090000",
    ]
    .iter()
    .enumerate()
    {
        let dir = data.join("sessions").join(s);
        put(&dir.join("loader.log"), format!("loader {i}\n"));
        put(&dir.join("exit_code"), "0\n");
        put(&dir.join("steam_command.txt"), "steam -applaunch 3059520\n");
        put(
            &dir.join("env.txt"),
            "HOME=/home/player\nDISCORD_TOKEN=abc123\nOPENAI_API_KEY=sk-live\nPATH=/usr/bin\n",
        );
        put(&dir.join("game-logs/loader.prev.log"), "previous\n");
    }
    put(&data.join("sessions/orphaned-logs/loader.log"), "orphan\n");
    put(&data.join("sessions/latest.txt"), "x");
    put(&data.join("cache/addons/t.helper/helper.log"), "helper says hi\n");
    put(
        &data.join("cache/addons/t.quiet/other.txt"),
        "no helper log here\n",
    );
    put(
        &data.join("addons/t.helper/swofty.json"),
        r#"{"schema_version":1,"id":"t.helper","name":"Helper","version":"1.2.3","author":"t","compat":{"game":"f1_25"}}"#,
    );
    put(
        &data.join("profiles/default.json"),
        r#"{"schema_version":1,"name":"default","addons":[{"id":"t.helper","enabled":false}]}"#,
    );
    put(
        &data.join("config.json"),
        r#"{"active_profile":"default","launch":{"env":{"STEAM_API_KEY":"k-123","DXVK_HUD":"1"},"winedebug":"-all"},
            "updates":{"check":true,"github_token":"ghp_secret"},"password":"hunter2","discord_username":"swofty"}"#,
    );
    let game = root.join("game");
    put(&game.join(SNAPSHOT), r#"{"status":{"career":true}}"#);
    (Store::new(&data), game)
}

fn report(game: &Path) -> Report {
    Report {
        name: "swofty".into(),
        message: "It crashed on the grid".into(),
        game: GameInfo {
            dir: Some(game.to_path_buf()),
            build_id: Some(20_553_335),
            version: Some("1.17.0".into()),
        },
        room: None,
        automatic: None,
        overcooked_2: None,
        f1_manager_24: None,
    }
}

fn names(zip: &[u8]) -> BTreeSet<String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    (0..z.len())
        .map(|i| z.by_index(i).unwrap().name().unwrap().into_owned())
        .collect()
}

fn entry(zip: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn collects_the_logs_the_developers_need() {
    let root = tmp("collect");
    let (store, game) = fake_data(&root);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261020-101010");
    assert_eq!(bundle.file_name(), "swofty-logs-swofty-20261020-101010.zip");
    let zip = bundle.zip().unwrap();
    let mut want: BTreeSet<String> = [
        "summary.txt",
        "config.json",
        "addons.json",
        "addons/t.helper/helper.log",
        "game/career-editor/snapshot.json",
        "state/launcher-run.log",
        "state/wrapper-run.log",
        "state/offline.log",
    ]
    .map(String::from)
    .into();
    for s in ["20261018-090000", "20261019-090000", "20261020-090000"] {
        for f in [
            "env.txt",
            "exit_code",
            "game-logs/loader.prev.log",
            "loader.log",
            "steam_command.txt",
        ] {
            want.insert(format!("sessions/{s}/{f}"));
        }
    }
    let mut got = names(&zip);
    if cfg!(windows) {
        got.remove("windows/application-events.txt");
        // EA App diagnostics come from the host account, not the fake data root.
        got.retain(|path| !path.starts_with("ea-app/"));
    }
    assert_eq!(got, want);
    let addons: Value = serde_json::from_str(&entry(&zip, "addons.json")).unwrap();
    let helper = addons["installed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "t.helper")
        .unwrap();
    assert_eq!(helper["version"], "1.2.3");
    let default = addons["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "default")
        .unwrap();
    assert_eq!(default["active"], true);
    assert!(
        default["addons"]
            .as_array()
            .unwrap()
            .contains(&json!({"id": "t.helper", "name": "Helper", "enabled": false}))
    );
    let summary = entry(&zip, "summary.txt");
    for want in [
        "swofty",
        "2026-10-20 10:10:10 UTC",
        "It crashed on the grid",
        "1.17.0 (Steam build 20553335)",
        "state/launcher-run.log",
    ] {
        assert!(summary.contains(want), "{want} missing from:\n{summary}");
    }
    assert!(
        bundle
            .listing()
            .iter()
            .any(|l| l.starts_with("sessions/20261020-090000/env.txt"))
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn includes_the_db_editor_packages_the_active_profile_runs() {
    use crate::dbedit::package::Package;
    let root = tmp("dbpackages");
    let (store, game) = fake_data(&root);
    let on = Package::create(&store, "On").unwrap();
    let off = Package::create(&store, "Off").unwrap();
    store
        .update_profile("default", |p| {
            p.set_enabled(&on.id, true)?;
            p.set_enabled(&off.id, false)
        })
        .unwrap();
    let zip = Bundle::collect_with(&store, &report(&game), Limits::default(), "x")
        .zip()
        .unwrap();
    let got: Vec<String> = names(&zip)
        .into_iter()
        .filter(|n| n.starts_with("db-packages/"))
        .collect();
    assert_eq!(got, ["db-packages/dbedit.on.json"]);
    assert!(entry(&zip, "db-packages/dbedit.on.json").contains("swofty-db-package"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn includes_the_data_folder_move_files_beside_the_default_folder() {
    let root = tmp("datamove");
    let (store, game) = fake_data(&root);
    let default = root.join("beside").join("Swofty");
    let side = crate::data::relocate::sibling_files(&default);
    put(&side[0], "2026-11-25 10:00:00 [1] copying");
    put(&side[1], "{\"from\":\"a\"}");
    put(&side[3], "[]");
    let bundle = Bundle::collect_in(&store, &report(&game), Limits::default(), "x", &default);
    let zip = bundle.zip().unwrap();
    let got: Vec<String> = names(&zip)
        .into_iter()
        .filter(|n| n.starts_with("data-move/"))
        .collect();
    assert_eq!(
        got,
        [
            "data-move/swofty-data-history.json",
            "data-move/swofty-data-move.json",
            "data-move/swofty-data-move.log"
        ]
    );
    assert!(entry(&zip, "data-move/swofty-data-move.log").contains("copying"));
    let summary = entry(&zip, "summary.txt");
    assert!(
        summary.contains("journal present, pending delete none"),
        "{summary}"
    );
    put(&side[0], noise(2 << 20, 7));
    let big = Bundle::collect_in(&store, &report(&game), Limits::default(), "x", &default);
    let log = big
        .entries
        .iter()
        .find(|e| e.path == "data-move/swofty-data-move.log")
        .unwrap();
    assert!(log.data.len() < 300 << 10);
    let none = Bundle::collect_in(
        &store,
        &report(&game),
        Limits::default(),
        "x",
        &root.join("empty").join("Swofty"),
    );
    assert!(none.entries.iter().all(|e| !e.path.starts_with("data-move/")));
    assert!(entry(&none.zip().unwrap(), "summary.txt").contains("journal none, pending delete none"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn redacts_secrets_from_config_and_environment() {
    let root = tmp("redact");
    let (store, game) = fake_data(&root);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261020-101010");
    let zip = bundle.zip().unwrap();
    let config = entry(&zip, "config.json");
    for secret in ["k-123", "ghp_secret", "hunter2"] {
        assert!(!config.contains(secret), "{secret} leaked:\n{config}");
    }
    let v: Value = serde_json::from_str(&config).unwrap();
    assert_eq!(v["launch"]["env"]["STEAM_API_KEY"], "[redacted]");
    assert_eq!(v["launch"]["env"]["DXVK_HUD"], "1");
    assert_eq!(v["updates"]["github_token"], "[redacted]");
    assert_eq!(v["updates"]["check"], true);
    assert_eq!(v["active_profile"], "default");
    let env = entry(&zip, "sessions/20261020-090000/env.txt");
    assert_eq!(
        env,
        "HOME=/home/<user>\nDISCORD_TOKEN=[redacted]\nOPENAI_API_KEY=[redacted]\nPATH=/usr/bin\n"
    );
    let notes: Vec<_> = bundle
        .entries
        .iter()
        .filter(|e| e.path == "config.json")
        .collect();
    assert_eq!(notes[0].note.as_deref(), Some("secrets redacted"));
    put(&store.config_path(), "{ not json");
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let config = String::from_utf8(
        bundle
            .entries
            .iter()
            .find(|e| e.path == "config.json")
            .unwrap()
            .data
            .clone(),
    )
    .unwrap();
    assert!(config.starts_with("config.json is not valid JSON"));
    assert!(!config.contains("not json"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_page_this_machine_serves_loses_its_token() {
    let red = |s: &str| redact_page_tokens(s.as_bytes()).map(|v| String::from_utf8(v).unwrap());
    assert_eq!(
        red("[steward] test mode: page http://127.0.0.1:51234/?t=0123456789abcdef0123456789abcdef (browser not opened)\n")
            .as_deref(),
        Some("[steward] test mode: page http://127.0.0.1:51234/?t=[redacted] (browser not opened)\n")
    );
    assert_eq!(
        red(r#"{"schema":1,"url":"http://localhost:8080/x?a=1&t=abc#top","port":8080}"#).as_deref(),
        Some(r#"{"schema":1,"url":"http://localhost:8080/x?a=1&t=[redacted]#top","port":8080}"#)
    );
    assert_eq!(
        red("a HTTP://127.0.0.1/?t=1 and http://127.0.0.1:2/?t=2&u=3").as_deref(),
        Some("a HTTP://127.0.0.1/?t=[redacted] and http://127.0.0.1:2/?t=[redacted]&u=3")
    );
    for kept in [
        "page server on 127.0.0.1:51234",
        "https://example.com/?t=public",
        "http://127.0.0.1:51234/?t=",
        "http://127.0.0.1:51234/?at=1&tt=2",
        "t=1 http://localhost/ ?t=2",
    ] {
        assert_eq!(red(kept), None, "{kept}");
    }
    assert_eq!(
        redact_page_tokens(b"\xff\xfe http://127.0.0.1/?t=1 \xff"),
        Some(b"\xff\xfe http://127.0.0.1/?t=[redacted] \xff".to_vec()),
        "bytes that aren't text stay as they are"
    );
}

#[test]
fn a_bundle_never_carries_the_stewarding_pages_token() {
    let root = tmp("steward-token");
    let (store, game) = fake_data(&root);
    let token = "0123456789abcdef0123456789abcdef";
    let url = format!("http://127.0.0.1:51234/?t={token}");
    put(
        &game.join("swofty/addons/swofty.league-stewarding/steward.json"),
        format!(r#"{{"schema":1,"url":"{url}","port":51234,"started":1795000000}}"#),
    );
    put(
        &game.join(LOADER_LOG),
        format!("[steward] test mode: page {url} (browser not opened)\n"),
    );
    put(
        &store.sessions_dir().join("20261020-090000/loader.log"),
        format!("earlier game\n[steward] test mode: page {url} (browser not opened)\n"),
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let zip = bundle.zip().unwrap();
    for name in names(&zip) {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip.as_slice())).unwrap();
        let mut data = Vec::new();
        z.by_name(&name).unwrap().read_to_end(&mut data).unwrap();
        assert!(
            !data.windows(token.len()).any(|w| w == token.as_bytes()),
            "{name} carries the token"
        );
    }
    assert!(entry(&zip, "game/loader.log").contains("?t=[redacted]"));
    assert!(entry(&zip, "sessions/20261020-090000/loader.log").contains("?t=[redacted]"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn secret_names_and_webhook_values() {
    for n in [
        "token",
        "API_KEY",
        "github_token",
        "Password",
        "client_secret",
        "AUTH",
        "oauth_code",
        "SWOFTY_LOG_WEBHOOK",
    ] {
        assert!(secret_name(n), "{n}");
    }
    for n in [
        "HOME",
        "PATH",
        "author",
        "active_profile",
        "winedebug",
        "PWD",
        "DXVK_HUD",
    ] {
        assert!(!secret_name(n), "{n}");
    }
    assert_eq!(
        redact_env("X=https://discord.com/api/webhooks/1/abc\r\nY=1\n"),
        "X=[redacted]\r\nY=1\n"
    );
}

#[test]
fn a_secret_spanning_lines_is_hidden_whole_and_the_next_variable_survives() {
    let pem =
        "-----BEGIN PRIVATE KEY-----\nMIIEaaaa\nNAME=looks/like+one\nQUJD=\n-----END PRIVATE KEY-----\n";
    for (old, want) in [
        (
            format!("HOME=/home/player\nDEPLOY_KEY={pem}PATH=/usr/bin\n"),
            "HOME=/home/player\nDEPLOY_KEY=[redacted]\nPATH=/usr/bin\n",
        ),
        (
            format!("PATH=/usr/bin\nSSH_KEY={pem}"),
            "PATH=/usr/bin\nSSH_KEY=[redacted]\n",
        ),
        (
            format!("DEPLOY={pem}PATH=/usr/bin\n"),
            "DEPLOY=[redacted]\nPATH=/usr/bin\n",
        ),
        (
            format!("DEPLOY=first\n{pem}PATH=/usr/bin\n"),
            "DEPLOY=first\n[redacted]\nPATH=/usr/bin\n",
        ),
        (
            "A_KEY=QUJD\nREVG\nR0g=\nSUo==\nProgramFiles(x86)=C:\\x\n".to_owned(),
            "A_KEY=[redacted]\nProgramFiles(x86)=C:\\x\n",
        ),
        (
            "A_KEY=QUJD\nREVG\nB_TOKEN=x\ny\n".to_owned(),
            "A_KEY=[redacted]\nB_TOKEN=[redacted]\n",
        ),
    ] {
        assert_eq!(redact_env(&old), want);
        assert_eq!(redact_env(&old.replace('\n', "\r\n")), want.replace('\n', "\r\n"));
        assert_eq!(redact_env(want), want);
    }
}

#[test]
fn variables_without_a_secret_and_already_redacted_ones_stay_as_they_are() {
    let text = "A=1\nEMPTY=\nLINES=one\ntwo\n  three=\nX_TOKEN=[redacted]\nY=\nZ=2";
    assert_eq!(redact_env(text), text);
}

#[test]
fn caps_big_files_and_the_whole_bundle() {
    let root = tmp("caps");
    let (store, game) = fake_data(&root);
    let lines: String = (0..400)
        .map(|i| format!("line {i:04} of the launcher log\n"))
        .collect();
    put(&store.root.join("state/launcher-run.log"), &lines);
    let limits = Limits {
        file: 1024,
        total: 1 << 20,
        ..Limits::default()
    };
    let bundle = Bundle::collect_with(&store, &report(&game), limits, "x");
    let log = bundle
        .entries
        .iter()
        .find(|e| e.path == "state/launcher-run.log")
        .unwrap();
    let text = String::from_utf8(log.data.clone()).unwrap();
    assert!(text.starts_with("[swofty: kept the last 1.0 KB of "), "{text}");
    assert!(text.ends_with("line 0399 of the launcher log\n"));
    assert!(text.lines().nth(1).unwrap().starts_with("line "));
    assert!(log.data.len() <= 1024 + 64);
    assert!(log.note.as_deref().unwrap().starts_with("last 1.0 KB of"));

    let limits = Limits {
        file: 1024,
        total: 2048,
        ..Limits::default()
    };
    let bundle = Bundle::collect_with(&store, &report(&game), limits, "x");
    let used: usize = bundle.entries.iter().skip(1).map(|e| e.data.len()).sum();
    assert!(used <= 2048 + 64, "{used}");
    assert!(!bundle.skipped.is_empty());
    assert!(
        bundle
            .skipped
            .iter()
            .any(|s| s.contains("reached its 2.0 KB limit")),
        "{:?}",
        bundle.skipped
    );
    let summary = String::from_utf8(bundle.entries[0].data.clone()).unwrap();
    assert!(summary.contains("Left out"));
    std::fs::remove_dir_all(&root).ok();
}

fn noisy_bundle(sizes: &[usize]) -> Bundle {
    Bundle {
        stem: "swofty-logs-t-20261020-101010".into(),
        name: "t".into(),
        message: "help".into(),
        launcher: "1.0.12".into(),
        os: "Linux".into(),
        game: "1.17.0".into(),
        entries: sizes
            .iter()
            .enumerate()
            .map(|(i, &n)| Entry {
                path: format!("f{i}.bin"),
                data: noise(n, i as u64 + 1),
                note: None,
            })
            .collect(),
        skipped: Vec::new(),
        automatic: false,
    }
}

#[test]
fn splits_a_big_bundle_into_standalone_zips() {
    let bundle = noisy_bundle(&[600 << 10, 600 << 10, 600 << 10, 100 << 10]);
    let one = bundle.parts(8 << 20).unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].file_name, "swofty-logs-t-20261020-101010.zip");
    let parts = bundle.parts(1 << 20).unwrap();
    assert!(parts.len() >= 3, "{}", parts.len());
    let mut seen = BTreeSet::new();
    for (i, p) in parts.iter().enumerate() {
        assert!(p.data.len() <= 1 << 20, "part {} is {}", p.index, p.data.len());
        assert_eq!((p.index, p.total), (i + 1, parts.len()));
        assert_eq!(
            p.file_name,
            format!("swofty-logs-t-20261020-101010-part{}.zip", i + 1)
        );
        seen.extend(names(&p.data));
    }
    assert_eq!(seen, (0..4).map(|i| format!("f{i}.bin")).collect());
}

#[derive(Debug, Clone)]
struct Got {
    head: String,
    body: Vec<u8>,
}

impl Got {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
        })
    }

    fn parts(&self) -> Vec<(String, Vec<u8>)> {
        let ct = self.header("content-type").unwrap();
        let boundary = format!("--{}", ct.split_once("boundary=").unwrap().1);
        let mut out = Vec::new();
        let b = boundary.as_bytes();
        let mut starts: Vec<usize> = self
            .body
            .windows(b.len())
            .enumerate()
            .filter(|(_, w)| *w == b)
            .map(|(i, _)| i)
            .collect();
        starts.push(self.body.len());
        for pair in starts.windows(2) {
            let chunk = &self.body[pair[0] + b.len()..pair[1]];
            if chunk.starts_with(b"--") {
                break;
            }
            let chunk = &chunk[2..chunk.len() - 2];
            let split = chunk.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            out.push((
                String::from_utf8_lossy(&chunk[..split]).into_owned(),
                chunk[split + 4..].to_vec(),
            ));
        }
        out
    }
}

type Responder = Box<dyn Fn(usize, &Got) -> (u16, String) + Send>;

fn serve(expect: usize, respond: Responder) -> (String, std::thread::JoinHandle<Vec<Got>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let handle = std::thread::spawn(move || {
        let mut got = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(30);
        while got.len() < expect && Instant::now() < deadline {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 64 << 10];
            let head_end = loop {
                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break i;
                }
                let n = stream.read(&mut chunk).unwrap();
                assert!(n > 0, "client closed early");
                buf.extend_from_slice(&chunk[..n]);
            };
            let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
            let mut req = Got {
                head,
                body: Vec::new(),
            };
            let len: usize = req.header("content-length").unwrap().parse().unwrap();
            let mut body = buf[head_end + 4..].to_vec();
            while body.len() < len {
                let n = stream.read(&mut chunk).unwrap();
                assert!(n > 0, "client closed early");
                body.extend_from_slice(&chunk[..n]);
            }
            req.body = body;
            let (code, reply) = respond(got.len(), &req);
            write!(
                stream,
                "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
            stream.flush().unwrap();
            got.push(req);
        }
        got
    });
    (format!("http://127.0.0.1:{port}/v1/logs"), handle)
}

fn collect_stages() -> (Arc<Mutex<Vec<Stage>>>, impl Fn(Stage)) {
    let stages = Arc::new(Mutex::new(Vec::new()));
    let sink = stages.clone();
    (stages, move |s| sink.lock().unwrap().push(s))
}

#[test]
fn posts_multipart_with_payload_json_and_the_zip() {
    let root = tmp("multipart");
    let (store, game) = fake_data(&root);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261020-101010");
    let (url, server) = serve(1, Box::new(|_, _| (204, String::new())));
    let hook = LogServer::new(Some(&url)).unwrap();
    let (stages, progress) = collect_stages();
    assert_eq!(
        hook.send(&bundle, &progress),
        Ok(Sent {
            parts: 1,
            reference: None
        })
    );
    let got = server.join().unwrap();
    assert_eq!(got.len(), 1);
    assert!(got[0].head.starts_with("POST /v1/logs HTTP/1.1"));
    assert!(!bundle.automatic);
    assert_eq!(got[0].header(KIND_HEADER).as_deref(), Some("manual"));
    assert!(
        got[0]
            .header("content-type")
            .unwrap()
            .starts_with("multipart/form-data; boundary=")
    );
    let parts = got[0].parts();
    assert_eq!(parts.len(), 2);
    assert!(parts[0].0.contains("name=\"payload_json\""));
    assert!(parts[0].0.contains("Content-Type: application/json"));
    let payload: Value = serde_json::from_slice(&parts[0].1).unwrap();
    let content = payload["content"].as_str().unwrap();
    assert!(
        content.starts_with("**Logs from `swofty`**\nLauncher "),
        "{content}"
    );
    assert!(content.contains("F1 25 1.17.0 (Steam build 20553335)"));
    assert!(content.ends_with(">>> It crashed on the grid"));
    assert!(!content.contains("part"));
    assert_eq!(payload["allowed_mentions"], json!({"parse": []}));
    assert_eq!(
        payload["attachments"][0]["filename"],
        "swofty-logs-swofty-20261020-101010.zip"
    );
    assert!(
        parts[1]
            .0
            .contains("name=\"files[0]\"; filename=\"swofty-logs-swofty-20261020-101010.zip\"")
    );
    assert!(parts[1].0.contains("Content-Type: application/zip"));
    assert_eq!(parts[1].1, bundle.zip().unwrap());
    assert!(names(&parts[1].1).contains("summary.txt"));
    let stages = stages.lock().unwrap();
    assert_eq!(stages.last(), Some(&Stage::Sent { parts: 1 }));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn sends_parts_and_waits_out_rate_limits() {
    let bundle = noisy_bundle(&[700 << 10, 700 << 10, 700 << 10]);
    let (url, server) = serve(
        4,
        Box::new(|i, _| match i {
            1 => (
                429,
                r#"{"message":"You are being rate limited.","retry_after":0.05,"global":false}"#.into(),
            ),
            _ => (200, "{}".into()),
        }),
    );
    let hook = LogServer::new(Some(&url)).unwrap();
    let (stages, progress) = collect_stages();
    let sent = hook.send_with(&bundle, 1 << 20, Duration::from_secs(30), &progress);
    assert_eq!(
        sent,
        Ok(Sent {
            parts: 3,
            reference: None
        })
    );
    let got = server.join().unwrap();
    assert_eq!(got.len(), 4);
    let labels: Vec<String> = got
        .iter()
        .map(|g| {
            let p: Value = serde_json::from_slice(&g.parts()[0].1).unwrap();
            p["content"].as_str().unwrap().lines().next().unwrap().to_owned()
        })
        .collect();
    assert_eq!(
        labels,
        [
            "**Logs from `t`** · part 1/3",
            "**Logs from `t`** · part 2/3",
            "**Logs from `t`** · part 2/3",
            "**Logs from `t`** · part 3/3",
        ]
    );
    for g in &got {
        assert!(g.body.len() < (1 << 20) + 4096);
    }
    assert!(stages.lock().unwrap().contains(&Stage::Waiting { secs: 1 }));
}

#[test]
fn every_part_says_whether_the_launcher_sent_the_bundle_by_itself() {
    for (automatic, kind) in [(true, "automatic"), (false, "manual")] {
        let bundle = Bundle {
            automatic,
            ..noisy_bundle(&[700 << 10, 700 << 10, 700 << 10])
        };
        let (url, server) = serve(3, Box::new(|_, _| (200, "{}".into())));
        let hook = LogServer::new(Some(&url)).unwrap();
        let sent = hook.send_with(&bundle, 1 << 20, Duration::from_secs(30), &|_| {});
        assert_eq!(sent.map(|s| s.parts), Ok(3));
        let kinds: Vec<Option<String>> = server
            .join()
            .unwrap()
            .iter()
            .map(|g| g.header(KIND_HEADER))
            .collect();
        assert_eq!(kinds, vec![Some(kind.to_owned()); 3], "{kind}");
    }
}

#[test]
fn halves_the_part_size_when_the_server_says_too_big() {
    let bundle = noisy_bundle(&[700 << 10, 700 << 10]);
    let (url, server) = serve(
        4,
        Box::new(|_, g| {
            if g.body.len() > 1_100_000 {
                (
                    413,
                    r#"{"message":"Request entity too large","code":40005}"#.into(),
                )
            } else {
                (204, String::new())
            }
        }),
    );
    let hook = LogServer::new(Some(&url)).unwrap();
    let (_, progress) = collect_stages();
    assert_eq!(
        hook.send_with(&bundle, 4 << 20, Duration::from_secs(30), &progress)
            .map(|s| s.parts),
        Ok(2)
    );
    let got = server.join().unwrap();
    assert_eq!(got.len(), 4);
    assert!(got[0].body.len() > 1_100_000 && got[1].body.len() > 1_100_000);

    let (url, server) = serve(1, Box::new(|_, _| (413, String::new())));
    let hook = LogServer::new(Some(&url)).unwrap();
    assert_eq!(
        hook.send_with(&bundle, 1 << 20, Duration::from_secs(30), &progress),
        Err(SendError::TooBig)
    );
    server.join().unwrap();
}

#[test]
fn an_automatic_bundle_says_so_and_names_the_room() {
    let root = tmp("automatic");
    let (store, game) = fake_data(&root);
    let crashed = store.root.join("sessions/20261020-090000");
    let room = RoomRun {
        code: Some("K7Q2PX".into()),
        step: Some("in_lobby".into()),
        phase: Some("racing".into()),
        host: false,
        launched: true,
    };
    room.write(&crashed).unwrap();
    let automatic = Automatic {
        session: "20261020-090000".into(),
        room: Some(room.clone()),
        not_responding: false,
    };
    let sent = Report::automatic("swofty".into(), report(&game).game, None, automatic.clone());
    assert_eq!(sent.message, automatic.message());
    let bundle = Bundle::collect_with(&store, &sent, Limits::default(), "20261020-101010");
    assert!(bundle.automatic);
    let zip = bundle.zip().unwrap();
    let summary = entry(&zip, "summary.txt");
    let line = |k: &str, v: &str| format!("{k:16} {v}\n");
    assert!(summary.starts_with(&format!(
        "{}{}{}{}",
        line("Discord username", "swofty"),
        line(
            "Sent",
            "automatically by the launcher after F1 25 crashed; the player wasn't asked"
        ),
        line("Room", &room.describe()),
        line("Crashed session", "sessions/20261020-090000"),
    )));
    assert!(summary.contains(&format!("What went wrong\n{}", automatic.message())));
    assert_eq!(
        entry(&zip, "sessions/20261020-090000/room.json"),
        std::fs::read_to_string(crashed.join(automatic::ROOM_FILE)).unwrap()
    );
    let part = &bundle.parts(PART_LIMIT).unwrap()[0];
    let content = upload::content(&bundle, part);
    assert!(
        content.starts_with("**Logs from `swofty`**\nLauncher "),
        "{content}"
    );
    assert!(
        content.ends_with(&format!(">>> {}", automatic.message())),
        "{content}"
    );

    assert!(!summary.contains("Room steps"));

    let with_steps = Report {
        room: Some(json!({"steps": [
            {"id": "lobby", "state": "done"},
            {"id": "race", "state": "failed", "problem": {"code": "game_crashed"}},
        ]})),
        ..sent
    };
    let bundle = Bundle::collect_with(&store, &with_steps, Limits::default(), "20261020-101010");
    let summary = entry(&bundle.zip().unwrap(), "summary.txt");
    assert!(summary.contains(&line("Room steps", "lobby done, race failed (game_crashed)")));

    let asked = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261020-101010");
    let summary = entry(&asked.zip().unwrap(), "summary.txt");
    assert!(!summary.contains("automatically by the launcher"));
    assert!(!summary.contains("Crashed session"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn keeps_the_id_the_log_server_gives_the_first_part() {
    let bundle = noisy_bundle(&[700 << 10, 700 << 10]);
    let (url, server) = serve(
        2,
        Box::new(|i, _| match i {
            0 => (200, json!({"ok": true, "id": "1311204"}).to_string()),
            _ => (200, json!({"ok": true, "id": "1311205"}).to_string()),
        }),
    );
    let hook = LogServer::new(Some(&url)).unwrap();
    let (_, progress) = collect_stages();
    assert_eq!(
        hook.send_with(&bundle, 1 << 20, Duration::from_secs(30), &progress),
        Ok(Sent {
            parts: 2,
            reference: Some("1311204".into())
        })
    );
    server.join().unwrap();

    let (url, server) = serve(
        1,
        Box::new(|_, _| (200, json!({"ok": true, "id": 42}).to_string())),
    );
    let hook = LogServer::new(Some(&url)).unwrap();
    let small = noisy_bundle(&[10]);
    assert_eq!(
        hook.send_with(&small, 1 << 20, Duration::from_secs(30), &progress)
            .map(|s| s.reference),
        Ok(Some("42".into()))
    );
    server.join().unwrap();

    let (url, server) = serve(1, Box::new(|_, _| (200, "not json".into())));
    let hook = LogServer::new(Some(&url)).unwrap();
    assert_eq!(
        hook.send_with(&small, 1 << 20, Duration::from_secs(30), &progress)
            .map(|s| s.reference),
        Ok(None)
    );
    server.join().unwrap();
}

#[test]
fn reports_server_errors() {
    let hook = LogServer::new(Some("http://127.0.0.1:1/v1/logs")).unwrap();
    let bundle = noisy_bundle(&[10]);
    let (_, progress) = collect_stages();
    let err = hook
        .send_with(&bundle, 1 << 20, Duration::from_secs(5), &progress)
        .unwrap_err();
    assert!(matches!(err, SendError::Unreachable(_)), "{err:?}");
    assert!(
        err.to_string().starts_with("Couldn't reach the log server"),
        "{err}"
    );

    let (url, server) = serve(
        1,
        Box::new(|_, _| {
            (
                429,
                json!({"message": "too many logs sent from this network; try again later", "retry_after": 600.0})
                    .to_string(),
            )
        }),
    );
    let hook = LogServer::new(Some(&url)).unwrap();
    let err = hook
        .send_with(&bundle, 1 << 20, Duration::from_secs(5), &progress)
        .unwrap_err();
    server.join().unwrap();
    assert_eq!(err, SendError::RateLimited);

    let (url, server) = serve(
        3,
        Box::new(|_, _| {
            (
                503,
                json!({"message": "sending logs is not set up on this server"}).to_string(),
            )
        }),
    );
    let hook = LogServer::new(Some(&url)).unwrap();
    let err = hook
        .send_with(&bundle, 1 << 20, Duration::from_secs(5), &progress)
        .unwrap_err();
    server.join().unwrap();
    assert_eq!(
        err.to_string(),
        "The log server answered HTTP 503: sending logs is not set up on this server"
    );
}

#[test]
fn disabled_without_a_log_server_at_build_time() {
    assert!(LogServer::new(None).is_none());
    assert!(LogServer::new(Some("")).is_none());
    assert!(LogServer::new(Some("   ")).is_none());
    assert!(LogServer::new(Some("not a url")).is_none());
    if option_env!("SWOFTY_LOGS_URL").is_none() && std::env::var_os("SWOFTY_LOGS_URL").is_none() {
        assert!(!available());
        let (_, progress) = collect_stages();
        assert_eq!(send(&noisy_bundle(&[1]), &progress), Err(SendError::Unavailable));
        assert_eq!(
            SendError::Unavailable.to_string(),
            "Sending logs isn't available in this build"
        );
    }
}

#[test]
fn checks_the_name_and_message() {
    assert_eq!(check_name("  swofty  "), Ok("swofty".into()));
    assert!(check_name(" a ").is_err());
    assert!(check_name("").is_err());
    assert!(check_name(&"x".repeat(32)).is_ok());
    assert!(check_name(&"x".repeat(33)).is_err());
    assert_eq!(
        check_message("  it froze on the grid  "),
        Ok("it froze on the grid".into())
    );
    assert!(check_message("   ").is_err());
    assert_eq!(
        check_message("  it broke  "),
        Err("Describe what went wrong in at least 10 characters".into())
    );
    assert!(check_message(&"m".repeat(MESSAGE_MIN)).is_ok());
    assert!(check_message(&"m".repeat(1000)).is_ok());
    assert!(check_message(&"m".repeat(1001)).is_err());
    assert_eq!(utc_stamp(0), "19700101-000000");
    assert_eq!(utc_stamp(1_792_467_946), "20261020-034546");
    let mut b = noisy_bundle(&[1]);
    b.name = "we`ird @everyone".into();
    b.message = "m".repeat(1000);
    let part = &b.parts(1 << 20).unwrap()[0];
    let p: Value = serde_json::from_str(&payload(&b, part)).unwrap();
    let content = p["content"].as_str().unwrap();
    assert!(content.chars().count() <= 2000);
    assert!(content.starts_with("**Logs from `weird @everyone`**"));
    assert!(content.ends_with(&"m".repeat(1000)));
    assert_eq!(b.stem, "swofty-logs-t-20261020-101010");
    let (ct, body) = multipart("{}", "a\".zip", b"zip");
    assert!(ct.starts_with("multipart/form-data; boundary=swofty-logs-"));
    assert!(String::from_utf8_lossy(&body).contains("filename=\"a_.zip\""));
}

const PERF: &str = "Swofty Launcher performance report
written 2026-10-21 09:14:02 UTC, F1 25 build 25251167, launcher 1.0.12

== Summary
uptime: 00:12:41
frames: 41230
fps: 54.2 average, 31.0 1% low
frame times: 18.4 ms average, 33.1 ms p99, 212.6 ms worst
slow frames: 412 over 33.3 ms (1.0%)
swofty time: 0.41 ms per frame (2.2% of the frame)
worst call: swofty.career-editor menu_tick 48.2 ms at 00:03:12
hitches: 7 over 100 ms

== Addons
addon                         calls   total ms  per frame  worst ms
swofty.core                  412300     1803.2      0.044       3.1
swofty.career-editor          41230     9120.7      0.221      48.2
xanpavle.re-optimization        206       12.4      0.000       1.9

== Hooks
hook                    addon                  calls   total ms  worst ms
ui_menu_update          swofty.career-editor   41230     8911.0      48.2
renderer_settings_read  xanpavle.re-optimization 206       12.4       1.9

== Hitches
00:03:12.418  212.6 ms  swofty.career-editor menu_tick 48.2 ms
00:07:55.020  140.1 ms  (no addon call over 1 ms)

== Timeline
00:00:00  loader attached
00:00:41  main menu
00:03:12  career menu
";

#[test]
fn splits_a_perf_report_into_sections() {
    for text in [PERF.to_owned(), PERF.replace('\n', "\r\n")] {
        let s = perf::sections(&text);
        let titles: Vec<_> = s.iter().map(|s| s.title).collect();
        assert_eq!(titles, ["Summary", "Addons", "Hooks", "Hitches", "Timeline"]);
        assert_eq!(s[0].header, "== Summary");
        assert_eq!(s[0].lines.len(), 8);
        assert_eq!(s[0].lines[0], "uptime: 00:12:41");
        assert_eq!(s[1].lines.len(), 4);
        assert!(s[1].lines[2].starts_with("swofty.career-editor          41230"));
        assert_eq!(s[4].lines.last(), Some(&"00:03:12  career menu"));
    }
    let lenient = perf::sections("junk\n== Summary ==\nfps: 60\n\n\n==Not a header\n");
    assert_eq!(lenient.len(), 1);
    assert_eq!(lenient[0].title, "Summary");
    assert_eq!(lenient[0].lines, ["fps: 60", "", "", "==Not a header"]);
    assert!(perf::sections("").is_empty());
}

#[test]
fn excerpts_the_pacing_section_between_the_summary_and_addons() {
    let text = "== Summary\nuptime: 60 s\n\n== Pacing (last 2 minute(s), one row a minute, local time at its end)\ntime fps\n\
                14:02:00 117\n\n== Addons\nowner calls\n\n== Hooks\nx\n";
    let lines = perf::excerpt(text, PERF_LINES);
    assert_eq!(
        lines,
        [
            "== Summary",
            "uptime: 60 s",
            "",
            "== Pacing (last 2 minute(s), one row a minute, local time at its end)",
            "time fps",
            "14:02:00 117",
            "",
            "== Addons",
            "owner calls"
        ]
    );
}

const LOADER_MINUTES: &str = "\
2026-11-14 10:00:01.000 [  812] [perf] gpu engine use: sampled from the GPU Engine counters every 5 s (first read 31 ms)
2026-11-14 10:00:02.000 [  812] [perf] gpu 0: the driver gives no engine performance data (0xc00000bb); no core clock
2026-11-14 10:01:00.000 [  812] [perf] last 60 s: pacing: 7000 frame(s) 117 fps; frame times p50 8.38 ms, p99 10.12, p99.9 \
14.88, max 21.4 ms; 0.8% uneven (over 20% and 1 ms off the previous one), change p99 1.88 ms; 3 over 2x the median, 0 over 50 \
ms, 0 over 250 ms; 2 spike(s) over 2x the running average
2026-11-14 10:01:00.000 [  812] [perf] last 60 s: verdict: smooth in frame times; GPU bound (3D engine 98% busy)
2026-11-14 10:01:00.500 [  812] [perf] display: the game's window is on \\\\.\\DISPLAY1 (2560x1440 at 144 Hz)
2026-11-14 10:02:00.000 [  812] [perf] last 60 s: pacing: 6900 frame(s) 115 fps; frame times p50 8.62 ms, p99 30.12, p99.9 \
70.88, max 80.0 ms; 12.0% uneven (over 20% and 1 ms off the previous one), change p99 9.88 ms; 30 over 2x the median, 2 over 50 \
ms, 0 over 250 ms; 25 spike(s) over 2x the running average
2026-11-14 10:02:00.000 [  812] [perf] last 60 s: verdict: stutter (2 frame(s) over 50 ms, 25 spike(s) over 2x the running \
average); judder (12% of frames over 20% off the previous one); display mismatch (VSync off at 115 presents/s on a 144 Hz \
display: tearing and uneven motion unless FreeSync or G-Sync is on)
2026-11-14 10:02:30.000 [  812] [perf] overlay module in the game: RTSSHooks64.dll
2026-11-14 10:02:31.000 [  812] [perf] gpu engine use: sampled from the GPU Engine counters every 5 s (first read 31 ms)
2026-11-14 10:03:00.000 [  812] [perf] last 60 s: pacing: 7100 frame(s) 118 fps; frame times p50 8.38 ms, p99 9.88, p99.9 \
10.12, max 12.0 ms; 0.5% uneven (over 20% and 1 ms off the previous one), change p99 1.12 ms; 0 over 2x the median, 0 over 50 \
ms, 0 over 250 ms; 0 spike(s) over 2x the running average
2026-11-14 10:03:00.000 [  812] [perf] last 60 s: presents: 7100 (118.3/s, 1.00 per game frame); intervals p50 8.38 ms
2026-11-14 10:03:00.000 [  812] [perf] last 60 s: gpu 0: clocks and sensors unavailable; 3D engine busy 97%
2026-11-14 10:03:00.000 [  812] [perf] last 60 s: cpu: system load 31-44% (average 38%)
2026-11-14 10:03:00.000 [  812] [perf] last 60 s: other processes: 0.40 cores in total
2026-11-14 10:03:00.000 [  812] [perf] last 60 s: verdict: smooth in frame times; GPU bound (3D engine 97% busy)
2026-11-14 10:04:00.000 [  812] [perf] last 60 s: verdict: too few frames to judge (3)
";

#[test]
fn a_minute_without_presents_is_not_a_smooth_one() {
    let mut verdicts = perf::Verdicts::default();
    verdicts.add("no presents: nothing reached the screen (42 frame(s) ticked)");
    assert_eq!(
        (verdicts.judged, verdicts.smooth, verdicts.no_presents),
        (1, 0, 1)
    );
    assert!(verdicts.text().ends_with("0 background load; 1 with no presents"));
}

#[test]
fn smoothness_counts_verdicts_and_keeps_the_newest_and_roughest_minutes() {
    let out = perf::smoothness(LOADER_MINUTES);
    assert_eq!(
        out[0],
        "  verdicts: 3 minute(s) judged: 2 smooth in frame times, 1 stutter, 1 judder; 2 GPU bound, 0 CPU bound; 1 display \
         mismatch; 0 background load (1 with too few frames)"
    );
    assert!(
        out[1].starts_with("  newest display: 2026-11-14 10:01:00.500"),
        "{out:?}"
    );
    assert_eq!(out[2], "  newest minute:");
    assert!(
        out[3].ends_with("[perf] last 60 s: verdict: too few frames to judge (3)"),
        "{out:?}"
    );
    assert!(out[4].contains("pacing: 7100 frame(s)"), "{out:?}");
    assert!(out[5].contains("presents: 7100"), "{out:?}");
    assert!(out[6].contains("gpu 0: clocks"), "{out:?}");
    assert!(out[7].contains("cpu: system load"), "{out:?}");
    assert!(out[8].contains("other processes: 0.40"), "{out:?}");
    assert!(
        out[9].starts_with("  roughest minute: 2026-11-14 10:02:00.000") && out[9].contains("25 spike(s)"),
        "{out:?}"
    );
    assert_eq!(out.len(), 13, "{out:?}");
    assert!(out[10].contains("gpu engine use: sampled"));
    assert!(out[11].contains("the driver gives no engine performance data"));
    assert!(out[12].contains("overlay module in the game: RTSSHooks64.dll"));
    assert_eq!(
        perf::smoothness("[perf] last 60 s: 10 frame(s) (60 fps, p99 1.0 ms, 0 over 50 ms)\n"),
        ["  no [perf] verdict lines (a core older than this launcher, or the game ran for under a minute)"]
    );
}

#[test]
fn verdicts_count_each_part_once() {
    let mut v = perf::Verdicts::default();
    v.add("smooth in frame times; CPU bound (busiest game thread 0.95 cores); background load (1.20 cores in other processes)");
    v.add("judder (11% of frames over 20% off the previous one)");
    assert_eq!(
        (v.judged, v.smooth, v.judder, v.cpu, v.background, v.gpu),
        (2, 1, 1, 1, 1, 0)
    );
    assert!(!v.text().contains("too few frames"));
}

#[test]
fn summary_lists_the_addon_writes_that_stalled() {
    let root = tmp("stalled-writes");
    let (store, game) = fake_data(&root);
    put(
        &game.join("swofty/loader.log"),
        "[ 1] [write] pit: a write of 5 byte(s) is still not done after 1.0 s; the game goes on\n\
         [ 1] [write] pit: a write of 5 byte(s) that was waited for ended well after 3.0 s\n",
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261021-130000");
    let summary = summary_of(&bundle);
    assert!(
        summary.contains(
            "\nStalled add-on writes\ngame/loader.log: 1 stalled write(s)\n  [ 1] [write] pit: a write of 5"
        ),
        "{summary}"
    );
    assert!(!summary.contains("ended well"), "{summary}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn summary_says_how_the_game_started_in_one_line() {
    let root = tmp("game-start");
    let (store, game) = fake_data(&root);
    put(
        &game.join("swofty/loader.log"),
        "[ 1] [apply] team.logo: 40 team logo record(s) from data files, 3 from code\n\
         [ 1] [perf] step 5373.8 ms: logo total\n\
         [ 2] [start] the game window watch has a window from 31.6 s after the process started\n\
         [ 2] [start] the game window does not respond (Windows' own check; silent for about 5.1 s), in front\n\
         [ 2] [start] the game window answers again after 21.4 s, in front\n\
         [ 1] [start] the first graphics device came 16.2 s after the database edits, the core's own wait for it 0.0 s\n",
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261021-130000");
    let summary = summary_of(&bundle);
    assert!(
        summary.contains(
            "\nGame start, game/loader.log: team logos 5.4 s (records: 40 from data files, 3 from code), \
             first graphics device 16.2 s after the database edits (the core's own wait 0.0 s), \
             longest without an answer 21.4 s (no window for the first 31.6 s)\n"
        ),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn summary_does_not_read_a_start_with_no_window_as_one_that_answered() {
    let root = tmp("game-start-no-window");
    let (store, game) = fake_data(&root);
    put(
        &game.join("swofty/loader.log"),
        "[ 1] [perf] step 5373.8 ms: logo total\n",
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261021-130000");
    let summary = summary_of(&bundle);
    assert!(
        summary.contains("longest without an answer not known (no window logged)\n"),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

/// A path as a bundle shows it: the temp folder is in the user's folder on Windows.
fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    super::user_folder::hide_user_folders(text.as_bytes(), &super::user_folder::this_user())
        .map_or(text, |v| String::from_utf8_lossy(&v).into_owned())
}

#[test]
fn an_older_start_line_keeps_its_silence_and_takes_only_numbers() {
    let root = tmp("game-start-old");
    let (store, game) = fake_data(&root);
    let mut log = String::from(
        "[ 1] [perf] step 5373.8 ms: logo total\n\
         [ 1] [apply] team.logo: many team logo record(s) from data files, all from code\n\
         [ 2] [start] the game window answers again after 21.4 s, in front\n\
         [ 2] [start] the first graphics device came soon s after the database edits, the core's own wait for it x s\n\
         [ 2] [start] the game window watch has a window from noon s after the process started\n",
    );
    // The start's lines stay in reach of a log far longer than its end.
    log.push_str(&"[ 3] [perf] filler\n".repeat(1_200_000));
    put(&game.join("swofty/loader.log"), &log);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261021-130000");
    let summary = summary_of(&bundle);
    assert!(
        summary.contains(
            "\nGame start, game/loader.log: team logos 5.4 s, first graphics device not logged, \
             longest without an answer 21.4 s (window not logged)\n"
        ),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn summary_has_a_smoothness_section_from_the_loader_log() {
    let root = tmp("smooth");
    let (store, game) = fake_data(&root);
    put(&game.join("swofty/loader.log"), LOADER_MINUTES);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261021-130000");
    let summary = summary_of(&bundle);
    assert!(
        summary.contains("\nSmoothness\ngame/loader.log\n  verdicts: 3 minute(s) judged"),
        "{summary}"
    );
    assert!(summary.find("\nGraphics and memory\n") < summary.find("\nSmoothness\n"));
    assert!(summary.find("\nSmoothness\n") < summary.find("\nCrash\n"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn excerpts_the_summary_and_addons_sections_in_the_line_cap() {
    let lines = perf::excerpt(PERF, PERF_LINES);
    assert_eq!(lines.first().map(String::as_str), Some("== Summary"));
    assert_eq!(lines[1], "uptime: 00:12:41");
    assert_eq!(lines[9], "");
    assert_eq!(lines[10], "== Addons");
    assert_eq!(
        lines.last().map(String::as_str),
        Some("xanpavle.re-optimization        206       12.4      0.000       1.9")
    );
    assert!(
        !lines
            .iter()
            .any(|l| l.contains("Hooks") || l.contains("loader attached"))
    );

    let rows: String = (0..100)
        .map(|i| format!("t.addon{i:03}  {i}  0.1  0.0  0.1\n"))
        .collect();
    let long = format!("{PERF}\n== Addons\n{rows}");
    let lines = perf::excerpt(&long, PERF_LINES);
    assert_eq!(lines.len(), PERF_LINES);
    assert!(
        lines.last().unwrap().ends_with("more lines in the file]"),
        "{lines:?}"
    );

    let other = perf::excerpt(
        "Swofty Launcher performance report\n== Frames\nfps: 60\n\n",
        PERF_LINES,
    );
    assert_eq!(
        other,
        ["Swofty Launcher performance report", "== Frames", "fps: 60"]
    );
    assert_eq!(perf::excerpt("\n\n", PERF_LINES), ["(the report is empty)"]);
}

fn summary_of(bundle: &Bundle) -> String {
    assert_eq!(bundle.entries[0].path, "summary.txt");
    String::from_utf8(bundle.entries[0].data.clone()).unwrap()
}

#[test]
fn bundles_the_running_games_logs_first_with_its_performance_summary() {
    let root = tmp("live");
    let (store, game) = fake_data(&root);
    put(&game.join("swofty/loader.log"), "live loader line\n");
    put(&game.join("swofty/perf.log"), PERF);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261021-091500");
    let order: Vec<_> = bundle.entries.iter().take(5).map(|e| e.path.as_str()).collect();
    assert_eq!(
        order,
        [
            "summary.txt",
            "config.json",
            "addons.json",
            "game/loader.log",
            "game/perf.log"
        ]
    );
    let zip = bundle.zip().unwrap();
    assert_eq!(entry(&zip, "game/loader.log"), "live loader line\n");
    assert_eq!(entry(&zip, "game/perf.log"), PERF);
    let summary = summary_of(&bundle);
    let excerpt = perf::excerpt(PERF, PERF_LINES).join("\n");
    assert!(
        summary.contains(&format!(
            "\n\nPerformance\nFrom game/perf.log\n{excerpt}\n\nAddons\n"
        )),
        "{summary}"
    );
    let addons = summary
        .split_once("\nAddons\n")
        .and_then(|(_, rest)| rest.split_once("\nFiles\n"))
        .map(|(block, _)| block)
        .unwrap_or_else(|| panic!("{summary}"));
    let (on, off) = addons
        .split_once("\n  Off:\n")
        .unwrap_or_else(|| panic!("{addons}"));
    assert!(
        on.starts_with("  Active profile: default, 1 of 2 addons on\n"),
        "{addons}"
    );
    assert!(
        on.contains("     1. SwoftyMod ")
            && on.contains(&format!("({}), built in", crate::addons::builtin::CORE_ID)),
        "{addons}"
    );
    assert!(
        off.contains("        Helper 1.2.3 (t.helper), installed\n"),
        "{addons}"
    );
    assert!(summary.find("\nPerformance\n") < summary.find("\nFiles\n"));
    crate::catalog::withdrawn::Checks(
        [(
            "t.helper".to_owned(),
            crate::catalog::withdrawn::Check {
                version: semver::Version::new(1, 2, 3),
                withdrawn: true,
                checked: 1,
            },
        )]
        .into(),
    )
    .save(&store.root)
    .unwrap();
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261021-091501");
    let summary = summary_of(&bundle);
    assert!(
        summary.contains("        Helper 1.2.3 (t.helper), installed, withdrawn from Discover\n"),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn leaves_out_live_logs_the_newest_session_already_kept() {
    let root = tmp("kept");
    let (store, game) = fake_data(&root);
    let newest = store.sessions_dir().join("20261020-090000");
    let perf = PERF.replace("uptime: 00:12:41", "uptime: 00:02:00");
    put(&game.join("swofty/loader.log"), "loader 3\n");
    put(&game.join("swofty/perf.log"), &perf);
    put(&newest.join("perf.log"), &perf);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    assert!(
        !bundle
            .entries
            .iter()
            .any(|e| e.path.starts_with("game/") && e.path.ends_with(".log"))
    );
    assert!(bundle.skipped.is_empty(), "{:?}", bundle.skipped);
    let summary = summary_of(&bundle);
    assert!(
        summary
            .contains("Performance\nFrom sessions/20261020-090000/perf.log\n== Summary\nuptime: 00:02:00\n"),
        "{summary}"
    );

    put(&game.join("swofty/perf.log"), PERF);
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(game.join("swofty/perf.log"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    assert!(bundle.entries.iter().any(|e| e.path == "game/perf.log"));
    assert!(summary_of(&bundle).contains("From sessions/20261020-090000/perf.log\n"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn reads_the_performance_report_from_the_data_folder_when_the_game_folder_refused_it() {
    let root = tmp("perf-fallback");
    let (store, game) = fake_data(&root);
    put(&store.root.join(crate::session::PERF_FALLBACK), PERF);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    assert!(!bundle.entries.iter().any(|e| e.path == "game/perf.log"));
    let zip = bundle.zip().unwrap();
    assert_eq!(entry(&zip, "state/perf-fallback.log"), PERF);
    let summary = summary_of(&bundle);
    assert!(
        summary.contains("\n\nPerformance\nFrom state/perf-fallback.log\n"),
        "{summary}"
    );

    put(&game.join("swofty/perf.log"), PERF);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    assert!(
        summary_of(&bundle).contains("\n\nPerformance\nFrom game/perf.log\n"),
        "the game folder's report comes first"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn finds_the_configured_game_when_the_launcher_has_not_probed_it() {
    let root = tmp("detect");
    let (store, game) = fake_data(&root);
    put(&game.join(crate::GAME_EXE), "exe");
    put(&game.join("swofty/loader.log"), "live loader line\n");
    let config = serde_json::json!({
        "games": { "active": game, "added": [game] },
    });
    put(&store.root.join("config.json"), config.to_string());
    let unprobed = Report {
        game: GameInfo::default(),
        ..report(&game)
    };
    let bundle = Bundle::collect_with(&store, &unprobed, Limits::default(), "x");
    assert_ne!(bundle.game, "not found");
    let zip = bundle.zip().unwrap();
    assert_eq!(entry(&zip, "game/loader.log"), "live loader line\n");
    let summary = summary_of(&bundle);
    assert!(
        summary.contains("F1 25            found, version unknown"),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn says_when_there_is_no_launch_or_game_session() {
    let root = tmp("nosession");
    let store = Store::new(root.join("data"));
    put(&store.sessions_dir().join("latest.txt"), "x");
    put(&store.sessions_dir().join("orphaned-logs/loader.log"), "orphan\n");
    put(&store.root.join("state/offline.log"), "offline line\n");
    let collect = || {
        summary_of(&Bundle::collect_with(
            &store,
            &report(&root),
            Limits::default(),
            "x",
        ))
    };
    let none = "\nGame sessions    none found: no launch log in state/ and no session in sessions/\n";
    assert!(!has_session(&store));
    assert!(collect().contains(none), "{}", collect());
    for launch in LAUNCH_LOGS {
        put(&store.root.join(launch), "launch line\n");
        assert!(has_session(&store), "{launch}");
        assert!(!collect().contains("Game sessions"), "{}", collect());
        std::fs::remove_file(store.root.join(launch)).unwrap();
    }
    put(&store.sessions_dir().join("20261020-090000/exit_code"), "0");
    assert!(has_session(&store));
    assert!(!collect().contains("Game sessions"), "{}", collect());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn says_when_there_is_no_performance_report() {
    let root = tmp("noperf");
    let (store, game) = fake_data(&root);
    put(&store.sessions_dir().join("20261017-090000/perf.log"), PERF);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let summary = summary_of(&bundle);
    assert!(
        summary.contains(
            "\nPerformance\nNo performance report was found (an older launcher, or the game never reached the menus)\n\nAddons\n"
        ),
        "{summary}"
    );
    put(&store.sessions_dir().join("20261019-090000/perf.log"), PERF);
    let summary = summary_of(&Bundle::collect_with(
        &store,
        &report(&game),
        Limits::default(),
        "x",
    ));
    assert!(
        summary.contains("From sessions/20261019-090000/perf.log\n== Summary\n"),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

const CRASH: &str = "Swofty crash report

written      2026-10-21 12:26:16.158 local time
reason       unhandled ACCESS_VIOLATION (0xc0000005) writing 0x10 at F1_25.exe+0x3962704 in Ne_Heap_FreeTreeRemove+0x1c4
thread       36
process      pid 32, 2.7 s after the core loaded

== Exception
  ACCESS_VIOLATION (0xc0000005), flags 0x0, at F1_25.exe+0x3962704
  writing 0x10: free (unallocated) region

== Registers
  rax=0000000000000000 rbx=0000000000000000

== Stack (unwound with the modules' exception data)
  #0  0000000143962704  F1_25.exe+0x3962704 in Ne_Heap_FreeTreeRemove+0x1c4
  #1  0000000143963f5f  F1_25.exe+0x3963f5f in Ne_Heap_DeallocateNonSmall+0xfdf
  #2  0000000140809502  F1_25.exe+0x809502

== Ne heap
  heap object 0x140034300 'MainHeap': range 0x1000 +0x10000, guard 32 bytes

== Game state (from the black box)
  last flow      race load (1.2 s before this report)
  track and car count: core does not read them

== Minidump
  crash-20261021-122616.dmp, 0.1 MB, thread stacks and registers
";

#[test]
fn includes_the_newest_crash_report_and_minidump() {
    let root = tmp("crash");
    let (store, game) = fake_data(&root);
    let loader = game.join("swofty");
    put(
        &loader.join("crash-20261021-090000.txt"),
        "Swofty crash report\n\nreason older\n",
    );
    put(&loader.join("crash-20261021-122616.txt"), CRASH);
    put(&loader.join("crash-20261021-122616.dmp"), noise(200_000, 7));
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261021-130000");
    let names: Vec<_> = bundle.entries.iter().map(|e| e.path.clone()).collect();
    assert!(
        names.contains(&"crash/crash-20261021-122616.txt".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"crash/crash-20261021-122616.dmp".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"crash/earlier/crash-20261021-090000.txt".to_string()),
        "the earlier report is kept apart: {names:?}"
    );
    let zip = bundle.zip().unwrap();
    assert_eq!(entry(&zip, "crash/crash-20261021-122616.txt"), CRASH);
    let mut dump = Vec::new();
    zip::ZipArchive::new(std::io::Cursor::new(&zip))
        .unwrap()
        .by_name("crash/crash-20261021-122616.dmp")
        .unwrap()
        .read_to_end(&mut dump)
        .unwrap();
    assert_eq!(
        dump,
        noise(200_000, 7),
        "the minidump is sent byte for byte, not redacted"
    );
    let summary = summary_of(&bundle);
    assert!(summary.contains("\nCrash\n"), "{summary}");
    assert!(
        summary.contains("reason       unhandled ACCESS_VIOLATION"),
        "{summary}"
    );
    assert!(summary.contains("Ne_Heap_DeallocateNonSmall"), "{summary}");
    assert!(summary.contains("last flow      race load"), "{summary}");
    assert!(summary.find("\nCrash\n") < summary.find("\nPerformance\n"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn keeps_the_last_five_crash_reports_and_lists_the_dumps() {
    let root = tmp("crashmany");
    let (store, game) = fake_data(&root);
    let loader = game.join("swofty");
    for d in 1..=7 {
        put(
            &loader.join(format!("crash-2026102{d}-090000.txt")),
            format!("Swofty crash report\n\nreason number {d}\n"),
        );
        put(
            &loader.join(format!("crash-2026102{d}-090000.dmp")),
            noise(1000, d),
        );
    }
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261021-130000");
    let names: Vec<_> = bundle.entries.iter().map(|e| e.path.clone()).collect();
    assert!(
        names.contains(&"crash/crash-20261027-090000.txt".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"crash/crash-20261027-090000.dmp".to_string()),
        "{names:?}"
    );
    for d in 3..=6 {
        let n = format!("crash/earlier/crash-2026102{d}-090000.txt");
        assert!(names.contains(&n), "{n} missing: {names:?}");
    }
    assert!(!names.iter().any(|n| n.contains("crash-20261022")), "{names:?}");
    assert!(!names.iter().any(|n| n.contains("crash-20261021")), "{names:?}");
    assert!(
        !names.contains(&"crash/earlier/crash-20261026-090000.dmp".to_string()),
        "older dumps are listed, not sent"
    );
    let zip = bundle.zip().unwrap();
    let listing = entry(&zip, "crash/dumps.txt");
    assert!(listing.contains("crash-20261026-090000.dmp"), "{listing}");
    assert!(listing.contains("report in crash/earlier/"), "{listing}");
    assert!(listing.contains("report and minidump in crash/"), "{listing}");
    assert_eq!(listing.lines().count(), 6, "{listing}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn crash_files_survive_a_bundle_filled_by_other_logs() {
    let root = tmp("crashfull");
    let (store, game) = fake_data(&root);
    let loader = game.join("swofty");
    put(&loader.join("crash-20261124-234944.txt"), CRASH);
    put(&loader.join("crash-20261124-234944.dmp"), noise(200_000, 5));
    put(
        &loader.join("loader.log"),
        String::from_utf8(vec![b'a'; 3 << 20]).unwrap(),
    );
    let limits = Limits {
        file: FILE_CAP,
        total: 1 << 20,
        ..Limits::default()
    };
    let bundle = Bundle::collect_with(&store, &report(&game), limits, "x");
    let names: Vec<_> = bundle.entries.iter().map(|e| e.path.clone()).collect();
    assert!(
        names.contains(&"crash/crash-20261124-234944.txt".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"crash/crash-20261124-234944.dmp".to_string()),
        "{names:?}"
    );
    let zip = bundle.zip().unwrap();
    let listing = entry(&zip, "crash/dumps.txt");
    assert!(!listing.contains("left out"), "{listing}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn crash_reports_ignore_an_exhausted_budget_and_dumps_say_why_a_dump_is_missing() {
    let root = tmp("crashnone");
    let (store, game) = fake_data(&root);
    let loader = game.join("swofty");
    put(&loader.join("crash-20261124-100000.txt"), CRASH);
    put(&loader.join("crash-20261124-100000.dmp"), noise(1000, 6));
    std::thread::sleep(std::time::Duration::from_millis(50));
    put(&loader.join("crash-20261124-234944.txt"), CRASH);
    put(&loader.join("crash-20261124-234944.dmp"), noise(200_000, 5));
    let limits = Limits {
        file: FILE_CAP,
        total: 100_000,
        ..Limits::default()
    };
    let bundle = Bundle::collect_with(&store, &report(&game), limits, "x");
    let names: Vec<_> = bundle.entries.iter().map(|e| e.path.clone()).collect();
    assert!(
        names.contains(&"crash/crash-20261124-234944.txt".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"crash/earlier/crash-20261124-100000.txt".to_string()),
        "{names:?}"
    );
    assert!(!names.iter().any(|n| n.ends_with(".dmp")), "{names:?}");
    let zip = bundle.zip().unwrap();
    let listing = entry(&zip, "crash/dumps.txt");
    assert!(
        listing.contains("minidump left out") && listing.contains("too big"),
        "{listing}"
    );
    assert!(
        listing.contains("minidump not sent, only the newest is"),
        "{listing}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn oversized_minidump_cannot_block_a_room_report() {
    let root = tmp("room-dump-relay");
    let (store, game) = fake_data(&root);
    let loader = game.join("swofty");
    let dump = loader.join("crash-20261021-122616.dmp");
    put(&loader.join("crash-20261021-122616.txt"), CRASH);
    put(&game.join(NET_TRACE), "room disconnected");
    let file = std::fs::File::create(&dump).unwrap();
    file.set_len((12 << 20) + 1).unwrap();
    drop(file);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let zip = bundle.zip().unwrap();
    assert!(!names(&zip).iter().any(|n| n.ends_with(".dmp")));
    assert!(entry(&zip, "crash/dumps.txt").contains("minidump left out"));
    assert!(entry(&zip, "crash/crash-20261021-122616.txt").contains("Swofty crash report"));
    assert!(entry(&zip, "game/net-trace.log").contains("room disconnected"));
    assert_eq!(std::fs::metadata(&dump).unwrap().len(), (12 << 20) + 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn skips_a_minidump_too_big_for_the_bundle() {
    let root = tmp("crashbig");
    let (store, game) = fake_data(&root);
    let loader = game.join("swofty");
    put(&loader.join("crash-20261021-122616.txt"), CRASH);
    put(&loader.join("crash-20261021-122616.dmp"), noise(2 << 20, 3));
    let limits = Limits {
        file: FILE_CAP,
        total: 1 << 20,
        ..Limits::default()
    };
    let bundle = Bundle::collect_with(&store, &report(&game), limits, "x");
    assert!(
        bundle
            .entries
            .iter()
            .any(|e| e.path == "crash/crash-20261021-122616.txt"),
        "the report still goes"
    );
    assert!(
        !bundle.entries.iter().any(|e| e.path.ends_with(".dmp")),
        "the dump is not included"
    );
    assert!(
        bundle
            .skipped
            .iter()
            .any(|s| s.contains("crash-20261021-122616.dmp") && s.contains("too big")),
        "{:?}",
        bundle.skipped
    );
    assert!(
        summary_of(&bundle).contains("crash-20261021-122616.dmp"),
        "the skip is noted in the summary"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn finds_a_crash_report_kept_in_a_session_folder() {
    let root = tmp("crashsess");
    let (store, game) = fake_data(&root);
    let newest = store.sessions_dir().join("20261020-090000");
    put(&newest.join("game-logs/crash-20261020-093000.txt"), CRASH);
    put(
        &newest.join("game-logs/crash-20261020-093000.dmp"),
        noise(50_000, 9),
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let names: Vec<_> = bundle.entries.iter().map(|e| e.path.clone()).collect();
    assert!(
        names.contains(&"crash/crash-20261020-093000.txt".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"crash/crash-20261020-093000.dmp".to_string()),
        "{names:?}"
    );
    assert!(
        !names
            .iter()
            .any(|n| n.starts_with("sessions/") && n.contains("crash-")),
        "the crash files are not also added as redacted session text: {names:?}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn sends_the_newest_early_report_but_not_as_a_crash() {
    let root = tmp("early-report");
    let (store, game) = fake_data(&root);
    put(&game.join("swofty/jump-20261227-123300.txt"), "newest\n");
    put(&game.join("swofty/jump-20261227-123000.txt"), "older\n");
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let sent: Vec<_> = bundle
        .entries
        .iter()
        .map(|e| e.path.as_str())
        .filter(|n| n.contains("jump-") || n.starts_with("crash/"))
        .collect();
    assert_eq!(sent, ["game/jump-20261227-123300.txt"]);
    assert_eq!(newest_crash(&store, Some(&game), &[]), None);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn sends_load_stall_reports_from_the_game_folder_and_sessions_but_not_as_a_crash() {
    let root = tmp("stall");
    let (store, game) = fake_data(&root);
    put(
        &game.join("swofty/stall-20261112-123300.txt"),
        "== Load stall report 1 of at most 2\n",
    );
    put(&game.join("swofty/stall-20261112-123130.txt"), "older\n");
    put(&game.join("swofty/stall-20261112-123000.txt"), "oldest\n");
    let newest = store.sessions_dir().join("20261020-090000");
    put(&newest.join("game-logs/stall-20261020-093000.txt"), "kept\n");
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let names: Vec<_> = bundle.entries.iter().map(|e| e.path.clone()).collect();
    let live: Vec<_> = names.iter().filter(|n| n.starts_with("game/stall-")).collect();
    assert_eq!(live.len(), 2, "{names:?}");
    assert!(
        names.contains(&"game/stall-20261112-123300.txt".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"sessions/20261020-090000/game-logs/stall-20261020-093000.txt".to_string()),
        "{names:?}"
    );
    assert!(
        !names.iter().any(|n| n.starts_with("crash/")),
        "a stall is not a crash: {names:?}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn sends_the_career_editor_snapshot_a_game_that_cant_write_its_folder_left_in_the_data_folder() {
    let root = tmp("snapshot-kept");
    let (store, game) = fake_data(&root);
    std::fs::File::options()
        .write(true)
        .open(game.join(SNAPSHOT))
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    let kept = crate::addons::storage::addon_dir(&store.root, "swofty.career-editor").join("snapshot.json");
    put(&kept, r#"{"status":{"career":false}}"#);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261020-101010");
    assert_eq!(
        entry(&bundle.zip().unwrap(), "game/career-editor/snapshot.json"),
        r#"{"status":{"career":false}}"#
    );
}

#[test]
fn sends_the_loaders_fallback_log_and_says_why_it_was_used() {
    let root = tmp("fallback");
    let (store, game) = fake_data(&root);
    let fallback = "2026-10-24 16:34:40.020 [ 1416] swofty loader (version.dll proxy) attached, pid 24676\r\n\
         2026-10-24 16:34:40.020 [ 1416] log: C:\\Program Files\\EA Games\\F1 25\\swofty\\loader.log could not be \
         opened (error 5); this is the fallback log C:\\Users\\id\\AppData\\Local\\Swofty\\state\\loader-fallback.log\r\n\
         2026-10-24 16:34:40.021 [ 1416] process: user id (S-1-5-21-1-2-3-1001), medium integrity, not elevated, \
         UAC virtualization off, __COMPAT_LAYER=(unset)\r\n";
    put(&store.root.join(LOADER_FALLBACK), fallback);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    assert!(names(&bundle.zip().unwrap()).contains(LOADER_FALLBACK));
    let why = "logged in the data folder: C:\\Program Files\\EA Games\\F1 25\\swofty\\loader.log could not be \
               opened (error 5); the game runs as user id (S-1-5-21-1-2-3-1001), medium integrity, not elevated, UAC \
               virtualization off, __COMPAT_LAYER=(unset)\n";
    let summary = summary_of(&bundle);
    assert!(
        summary.contains(&format!(
            "\nMod loader\n  state/loader-fallback.log                mod loader attached\n  {:40} {why}",
            ""
        )),
        "{summary}"
    );
    put(&store.sessions_dir().join("20261020-090000/loader.log"), fallback);
    let summary = summary_of(&Bundle::collect_with(
        &store,
        &report(&game),
        Limits::default(),
        "x",
    ));
    assert!(
        summary.contains(&format!(
            "\nMod loader\n  sessions/20261020-090000                 mod loader attached\n  {:40} {why}",
            ""
        )),
        "the live fallback is the newest session's, so the session's line stands for it: {summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn names_the_game_files_windows_virtualised() {
    let root = tmp("virtualised");
    let copy = root.join("VirtualStore/Program Files/EA Games/F1 25");
    assert_eq!(virtualised(&copy), None);
    for rel in [
        "version.dll",
        "EAAntiCheat.GameServiceLauncher.exe",
        "swofty/addons/core/swofty_core.dll",
    ] {
        put(&copy.join(rel), "x");
    }
    let line = virtualised(&copy).unwrap();
    assert!(
        line.starts_with("Windows keeps 3 file(s) written to the game folder in "),
        "{line}"
    );
    assert!(
        line.ends_with(
            ", where F1 25 doesn't read them: EAAntiCheat.GameServiceLauncher.exe, swofty/addons/core/swofty_core.dll, \
             version.dll"
        ),
        "{line}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn says_when_the_mod_loader_never_attached() {
    let root = tmp("noloader");
    let (store, game) = fake_data(&root);
    let sessions = store.sessions_dir();
    put(
        &sessions.join("20261020-090000/loader.log"),
        "01:12:12.575 [stub] [offline] session launcher invoked, args: <none>\n\
         01:12:13.901 [stub] [offline] game image at 0x140000000, patching\n",
    );
    put(
        &sessions.join("20261019-090000/loader.log"),
        "2026-10-19 21:16:05.789 [ 2548] swofty loader (version.dll proxy) attached, pid 14088\n",
    );
    let summary = summary_of(&Bundle::collect_with(
        &store,
        &report(&game),
        Limits::default(),
        "x",
    ));
    assert!(
        summary.contains(
            "\nMod loader\n  sessions/20261020-090000                 mod loader never attached \
             (version.dll not loaded)\n  sessions/20261019-090000                 \
             mod loader attached\n"
        ),
        "{summary}"
    );
    crate::diagnostics::quarantine::Report::new(
        crate::diagnostics::quarantine::Stage::InGame,
        vec!["version.dll".into()],
        &game,
    )
    .write(&store.root)
    .unwrap();
    let summary = summary_of(&Bundle::collect_with(
        &store,
        &report(&game),
        Limits::default(),
        "x",
    ));
    assert!(
        summary.contains("\nMod loader\n  last launch: Mods did not load (version.dll)\n"),
        "{summary}"
    );
    assert!(!summary.contains("  found: "), "{summary}");
    let mut blocked = crate::diagnostics::quarantine::Report::new(
        crate::diagnostics::quarantine::Stage::InGame,
        vec!["version.dll".into()],
        &game,
    );
    blocked.cause = Some(Box::new(crate::diagnostics::quarantine::Cause::SmartAppControl {
        seen: true,
    }));
    blocked.write(&store.root).unwrap();
    let summary = summary_of(&Bundle::collect_with(
        &store,
        &report(&game),
        Limits::default(),
        "x",
    ));
    assert!(
        summary.contains(
            "\n  last launch: Mods did not load (version.dll)\n  found: Smart App Control blocked version.dll \
             (the [loader] lines in state/wrapper-run.log say more)\n"
        ),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn names_a_program_windows_blocked() {
    let root = tmp("blocked");
    let (store, game) = fake_data(&root);
    let cli = std::path::Path::new(r"C:\Swofty\bin\swofty.exe");
    let block = crate::platform::app_control::Block::from_code(cli, 4551).unwrap();
    crate::diagnostics::launch::Failure::new(crate::diagnostics::launch::Cause::Blocked(block))
        .write(&store.root)
        .unwrap();
    let summary = summary_of(&Bundle::collect_with(
        &store,
        &report(&game),
        Limits::default(),
        "x",
    ));
    assert!(
        summary.contains(
            "\nMod loader\n  last launch: Windows blocked a Swofty program (Smart App Control or an app \
             control policy blocked swofty.exe)\n  blocked: C:\\Swofty\\bin\\swofty.exe (os error 4551)\n"
        ),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn names_the_programs_set_to_run_as_administrator() {
    let root = tmp("run-as-admin");
    let (store, game) = fake_data(&root);
    let r = crate::platform::run_as_admin::RunAsAdmin::new(
        [std::path::PathBuf::from(r"D:\Games\F1 25\F1_25.exe")],
        true,
    );
    crate::diagnostics::launch::Failure::new(crate::diagnostics::launch::Cause::RunAsAdmin(r))
        .write(&store.root)
        .unwrap();
    let summary = summary_of(&Bundle::collect_with(
        &store,
        &report(&game),
        Limits::default(),
        "x",
    ));
    assert!(
        summary.contains(
            "\n  last launch: A program is set to run as administrator (Windows won't start F1_25.exe: it is \
             set to run as administrator)\n  set to run as administrator (os error 740): D:\\Games\\F1 \
             25\\F1_25.exe\n"
        ),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn sends_the_newest_addon_logs() {
    let root = tmp("addon-logs");
    let (store, game) = fake_data(&root);
    let dir = store.root.join("addon-data/teamsimplified.mods/logs");
    std::fs::create_dir_all(&dir).unwrap();
    let base = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    for i in 0..7 {
        let path = dir.join(format!("convert-{i}.log"));
        std::fs::write(&path, format!("conversion {i}\n")).unwrap();
        let f = std::fs::File::options().write(true).open(&path).unwrap();
        f.set_modified(base + std::time::Duration::from_secs(i * 60))
            .unwrap();
    }
    std::fs::write(dir.join("notes.txt"), "not a log").unwrap();
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261020-101010");
    let zip = bundle.zip().unwrap();
    let logs: Vec<String> = names(&zip)
        .into_iter()
        .filter(|n| n.starts_with("addons/teamsimplified.mods/logs/"))
        .collect();
    assert_eq!(
        logs,
        (2..7)
            .map(|i| format!("addons/teamsimplified.mods/logs/convert-{i}.log"))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        entry(&zip, "addons/teamsimplified.mods/logs/convert-6.log"),
        "conversion 6\n"
    );
    std::fs::remove_dir_all(&root).ok();
}

fn aged(path: &Path, base: std::time::SystemTime, secs: u64) {
    put(path, "zip");
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(base + Duration::from_secs(secs))
        .unwrap();
}

fn listed(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn keeps_the_zip_in_the_data_folder() {
    let root = tmp("keep");
    let (store, game) = fake_data(&root);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261020-101010");
    let dir = kept_dir(&store);
    assert_eq!(dir, store.root.join("logs"));
    let path = bundle.save(&dir, KEPT).unwrap();
    assert_eq!(path, dir.join("swofty-logs-swofty-20261020-101010.zip"));
    assert_eq!(listed(&dir), BTreeSet::from([bundle.file_name()]));
    let kept = std::fs::read(&path).unwrap();
    assert_eq!(names(&kept), names(&bundle.zip().unwrap()));
    assert_eq!(entry(&kept, "state/launcher-run.log"), "launcher line\n");
    let again = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261020-101011");
    assert!(
        !names(&again.zip().unwrap())
            .iter()
            .any(|n| n.contains("swofty-logs-")),
        "a kept bundle went into the next one"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn keeps_only_the_newest_bundles() {
    let root = tmp("prune");
    let dir = root.join("logs");
    let base = std::time::SystemTime::now() - Duration::from_secs(3600);
    for i in 0..12 {
        aged(
            &dir.join(format!("swofty-logs-p{i:02}-20261020-1010{i:02}.zip")),
            base,
            i * 60,
        );
    }
    aged(&dir.join("notes.txt"), base, 0);
    aged(&dir.join("swofty-logs-left-20261019-000000.zip.tmp"), base, 0);
    std::fs::create_dir_all(dir.join("swofty-logs-folder.zip")).unwrap();
    let bundle = noisy_bundle(&[100]);
    let path = bundle.save(&dir, 10).unwrap();
    let kept: BTreeSet<String> = listed(&dir)
        .into_iter()
        .filter(|n| n.starts_with("swofty-logs-") && n.ends_with(".zip"))
        .collect();
    let mut want: BTreeSet<String> = (3..12)
        .map(|i| format!("swofty-logs-p{i:02}-20261020-1010{i:02}.zip"))
        .collect();
    want.insert(bundle.file_name());
    want.insert("swofty-logs-folder.zip".into());
    assert_eq!(kept, want);
    assert!(dir.join("notes.txt").is_file());
    assert!(dir.join("swofty-logs-left-20261019-000000.zip.tmp").is_file());
    assert!(path.is_file());

    let old = dir.join("swofty-logs-p03-20261020-101003.zip");
    let removed = prune(&dir, 3, &old);
    assert!(old.is_file(), "pruning never removes the bundle just written");
    assert_eq!(removed.len(), 7, "{removed:?}");
    let left: BTreeSet<String> = listed(&dir)
        .into_iter()
        .filter(|n| n.ends_with(".zip") && dir.join(n).is_file())
        .collect();
    assert_eq!(
        left,
        BTreeSet::from([
            "swofty-logs-p03-20261020-101003.zip".to_owned(),
            "swofty-logs-p11-20261020-101011.zip".to_owned(),
            bundle.file_name(),
        ])
    );
    assert!(prune(&root.join("missing"), 3, &old).is_empty());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn lists_the_addons_by_name_in_load_order_with_their_source_and_settings() {
    let root = tmp("addon-list");
    let (store, game) = fake_data(&root);
    put(
        &store.addons_dir().join("mod.cars/swofty.json"),
        r#"{"schema_version":1,"id":"mod.cars","name":"Cars › Classic","version":"1.0.0","author":"t","compat":{"game":"f1_25"},
            "origin":{"tool":"teamsimplified.mods","file":"Cars.zip"}}"#,
    );
    put(
        &store.addons_dir().join("t.grid/swofty.json"),
        r#"{"schema_version":1,"id":"t.grid","name":"Grid","version":"0.2.0","author":"t","compat":{"game":"f1_25"},
            "options":[{"id":"cars","type":"slider","label":"Cars","default":22,"min":22,"max":30,"step":1,"binds":"db"},
                       {"id":"api_token","type":"choice","default":"a","values":["a","b"],"binds":"native"}]}"#,
    );
    put(
        &store.root.join("profiles/default.json"),
        r#"{"schema_version":1,"name":"default","addons":[{"id":"t.grid","enabled":true},{"id":"mod.cars","enabled":true},
            {"id":"t.helper","enabled":false}],"options":{"t.grid":{"cars":26,"api_token":"b"}}}"#,
    );
    put(
        &store.root.join("profiles/test.json"),
        r#"{"schema_version":1,"name":"test","addons":[{"id":"mod.cars","enabled":true}]}"#,
    );
    let pairs = r#"{"profile":"default","built_at":1.0,"pairs":[{"winner":"t.grid","loser":"mod.cars","database":1,"resources":0,"files":0,"items":["tracks.Track_3.laps"]}]}"#;
    put(&crate::profile::conflicts::path(&store, "default"), pairs);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261023-120000");
    let summary = summary_of(&bundle);
    let addons = summary
        .split_once("\nAddons\n")
        .and_then(|(_, rest)| rest.split_once("\nFiles\n"))
        .map(|(block, _)| block)
        .unwrap_or_else(|| panic!("{summary}"));
    let on: Vec<&str> = addons
        .lines()
        .filter(|l| l.trim_start().starts_with(char::is_numeric))
        .collect();
    assert_eq!(on.len(), 3, "{addons}");
    assert!(on[1].ends_with("2. Grid 0.2.0 (t.grid), installed"), "{addons}");
    assert!(
        on[2].ends_with("3. Cars › Classic 1.0.0 (mod.cars), imported from Cars.zip"),
        "{addons}"
    );
    assert!(
        addons.contains(
            "(t.grid), installed\n          Cars: 26 (default 22)\n          api_token: [redacted] (default [redacted])\n"
        ),
        "{addons}"
    );
    assert!(
        addons.contains("Off:\n        Helper 1.2.3 (t.helper), installed\n"),
        "{addons}"
    );
    assert!(
        addons.contains("Other profiles: vanilla (0 on), test (2 on)"),
        "{addons}"
    );
    let zip = bundle.zip().unwrap();
    assert_eq!(entry(&zip, "conflicts.json"), pairs);
    let json: Value = serde_json::from_str(&entry(&zip, "addons.json")).unwrap();
    let cars = json["installed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "mod.cars")
        .unwrap();
    assert_eq!(cars["source"], "imported from Cars.zip");
    assert_eq!(cars["origin"]["file"], "Cars.zip");
    let default = json["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "default")
        .unwrap();
    let grid = default["addons"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "t.grid")
        .unwrap();
    assert_eq!(grid["name"], "Grid");
    assert_eq!(grid["options"]["cars"], 26);
    assert_eq!(grid["options"]["api_token"], "[redacted]");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn names_the_overlay_addons_and_whether_the_overlay_drew() {
    let root = tmp("overlay");
    let (store, game) = fake_data(&root);
    put(
        &store.root.join("addons/kizi.pitlane/swofty.json"),
        r#"{"schema_version":1,"id":"kizi.pitlane","name":"Manual Pit Lane","version":"0.2.3","author":"kizi",
            "compat":{"game":"f1_25"},"experimental_features":["overlay"]}"#,
    );
    put(
        &store.root.join("profiles/default.json"),
        r#"{"schema_version":1,"name":"default","addons":[{"id":"t.helper","enabled":true},{"id":"kizi.pitlane","enabled":true}]}"#,
    );
    put(
        &store.root.join("sessions/20261020-090000/loader.log"),
        "1 [overlay] present hook armed: Present (vt+0x40)\n\
         2 [overlay] api: kizi.pitlane on_paint -> ok (token 1)\n\
         3 [overlay] renderer up: 2560x1440, 4 buffer(s), format 24\n",
    );
    put(
        &store.root.join("sessions/20261019-090000/loader.log"),
        "1 [overlay] api: kizi.pitlane on_paint -> ok (token 1)\n\
         2 [overlay] drawing on swapchain 0000000012345678 with the DIRECT queue 00000000AAAA\n\
         3 [overlay] first overlay frame submitted: 96 vertices\n\
         4 [overlay] the GPU was removed (present 0x887a0005, reason 0x887a0006) 4.8 s after the overlay last drew \
         (swapchain by F1_25.exe); the overlay stops drawing\n",
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261021-091500");
    let zip = bundle.zip().unwrap();
    let summary = summary_of(&bundle);
    let overlay = summary
        .split_once("\nOverlay\n")
        .and_then(|(_, rest)| rest.split_once("\n\nCrash\n"))
        .map(|(block, _)| block)
        .unwrap_or_else(|| panic!("{summary}"));
    let lines: Vec<&str> = overlay.lines().collect();
    assert_eq!(
        lines[0],
        "  Addons that draw over the game: Manual Pit Lane (kizi.pitlane)"
    );
    assert!(
        lines.contains(
            &"  sessions/20261020-090000                 drew on 2560x1440, 4 buffer(s), format 24; on_paint by kizi.pitlane"
        ),
        "{overlay}"
    );
    assert!(
        lines.contains(
            &"  sessions/20261019-090000                 drew on 0000000012345678 with the DIRECT queue 00000000AAAA; \
              on_paint by kizi.pitlane; the GPU was \
              removed (present 0x887a0005, reason 0x887a0006) 4.8 s after the overlay last drew (swapchain by \
              F1_25.exe); the overlay stops drawing"
        ),
        "{overlay}"
    );
    assert!(
        lines.contains(&"  sessions/20261018-090000                 no [overlay] lines"),
        "{overlay}"
    );
    let addons: serde_json::Value = serde_json::from_str(&entry(&zip, "addons.json")).unwrap();
    let pitlane = addons["installed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "kizi.pitlane")
        .unwrap();
    assert_eq!(pitlane["experimental_features"], serde_json::json!(["overlay"]));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn sends_the_room_logs_trace_and_state_without_secrets() {
    // No session module is loaded in this process: the files an earlier run wrote are redacted by the
    // launcher alone.
    const CREDENTIAL: &str = "dGVzdC1jcmVkZW50aWFsLTEyMzQ1Njc4OQ==";
    const ACCOUNT: &str = "lowercase-account-token-0001";
    let root = tmp("room");
    let (store, game) = fake_data(&root);
    assert!(!crate::online::multiplayer::client::is_loaded());
    crate::online::multiplayer::client::know_secret(ACCOUNT);
    put(
        &store.root.join(crate::online::multiplayer::client::LOG_FILE),
        format!(
            "20261026-101010.000Z room ABCD opened: 1 member(s)\n20261026-101011.000Z leaked {CREDENTIAL} and \
             {ACCOUNT}\n20261026-101012.000Z fingerprint {}\n",
            "a1".repeat(32)
        ),
    );
    put(
        &store.root.join(crate::online::multiplayer::client::LOG_PREVIOUS),
        format!("20261026-090000.000Z phase: in the lobby, key={CREDENTIAL}\n"),
    );
    put(
        &game.join(crate::online::multiplayer::client::GAME_STATUS_FILE),
        r#"{"pid":42,"self":2,"base":41000,"game_port":21414}"#,
    );
    put(&game.join(NET_TRACE), "# swofty net trace\nbind s=1 port=21414\n");
    put(
        &store
            .root
            .join(crate::online::multiplayer::client::PRINTS_DIR)
            .join("ABCD-20261026-101010.json"),
        format!(
            r#"{{"room":"ABCD","host":{{"note":"{CREDENTIAL}","credential":"short-one","who":"{ACCOUNT}"}}}}"#
        ),
    );
    let mut r = report(&game);
    r.room = Some(serde_json::json!({
        "phase": {"phase": "in_lobby"},
        "room": {"code": "ABCD"},
        "session_token": "tok-should-go",
        "last_error": format!("relay said {CREDENTIAL}"),
    }));
    let bundle = Bundle::collect_with(&store, &r, Limits::default(), "20261026-101010");
    let zip = bundle.zip().unwrap();
    let got = names(&zip);
    for want in [
        "state/multiplayer.log",
        "state/multiplayer.1.log",
        "game/netplay.json",
        "game/net-trace.log",
        "multiplayer/session.json",
        "state/multiplayer-prints/ABCD-20261026-101010.json",
    ] {
        assert!(got.contains(want), "no {want} in {got:?}");
    }
    let log = entry(&zip, "state/multiplayer.log");
    assert!(log.contains("room ABCD opened"), "{log}");
    assert!(log.contains(&"a1".repeat(32)), "a digest stays readable: {log}");
    assert!(entry(&zip, "game/netplay.json").contains("\"game_port\":21414"));
    assert!(entry(&zip, "game/net-trace.log").contains("bind s=1 port=21414"));
    let room = entry(&zip, "multiplayer/session.json");
    assert!(room.contains("\"code\": \"ABCD\""), "{room}");
    for name in &got {
        let text = entry(&zip, name);
        for secret in [CREDENTIAL, ACCOUNT, "tok-should-go", "short-one"] {
            assert!(!text.contains(secret), "{name} carries {secret}: {text}");
        }
    }
}

#[test]
fn large_room_trace_fits_the_relay_and_keeps_the_last_event() {
    let root = tmp("long-room-trace");
    let (store, game) = fake_data(&root);
    let trace = game.join(NET_TRACE);
    put(&trace, "first event\n");
    let mut file = std::fs::File::create(&trace).unwrap();
    file.write_all(&vec![b'x'; 16 << 20]).unwrap();
    file.write_all(b"\nlast event\n").unwrap();
    drop(file);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261026-101010");
    let trace = entry(&bundle.zip().unwrap(), "game/net-trace.log");
    assert!(trace.len() <= 12 << 20);
    assert!(trace.ends_with("last event\n"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn leaves_out_room_files_that_are_not_there() {
    let root = tmp("no-room");
    let (store, game) = fake_data(&root);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261026-101010");
    let got = names(&bundle.zip().unwrap());
    for absent in [
        "state/multiplayer.log",
        "game/netplay.json",
        "game/net-trace.log",
        "multiplayer/session.json",
    ] {
        assert!(!got.contains(absent), "{absent} in {got:?}");
    }
}

#[test]
fn memory_names_the_page_file_when_windows_gives_the_commit_limit() {
    let gb = 1024 * 1024 * 1024;
    assert_eq!(
        memory_text(16 * gb, Some(35 * gb)),
        ", 16 GB memory, 19 GB page file (35 GB commit limit)"
    );
    assert_eq!(memory_text(32 * gb, None), ", 32 GB memory");
}

#[test]
fn bundles_the_cores_registry_reports_and_the_career_index() {
    let root = tmp("registry-reports");
    let (store, game) = fake_data(&root);
    put(
        &game.join("swofty/registry/effective.json"),
        "{\"career.season\":{}}\n",
    );
    put(
        &game.join("swofty/registry/conflicts.json"),
        "{\"registry\":[]}\n",
    );
    put(
        &game.join("swofty/registry/room.json"),
        "{\"presize\":\"applied\"}\n",
    );
    put(&game.join("swofty/careers/index.json"), "{\"careers\":[]}\n");
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261028-120000");
    let zip = bundle.zip().unwrap();
    assert_eq!(
        entry(&zip, "game/registry/effective.json"),
        "{\"career.season\":{}}\n"
    );
    assert_eq!(entry(&zip, "game/registry/conflicts.json"), "{\"registry\":[]}\n");
    assert_eq!(
        entry(&zip, "game/registry/room.json"),
        "{\"presize\":\"applied\"}\n"
    );
    assert_eq!(entry(&zip, "game/careers/index.json"), "{\"careers\":[]}\n");
    assert!(
        !bundle
            .entries
            .iter()
            .any(|e| e.path == "game/registry/catalog.json")
    );
}

#[test]
fn bundles_the_entitlements_from_the_game_folder_and_the_data_folder() {
    let root = tmp("entitlements");
    let (store, game) = fake_data(&root);
    put(&game.join("swofty/entitlements.json"), "{\"f1_2026\": false}\n");
    put(&store.root.join("entitlements.json"), "{\"f1_2026\": true}\n");
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261028-120000");
    let zip = bundle.zip().unwrap();
    assert_eq!(entry(&zip, "game/entitlements.json"), "{\"f1_2026\": false}\n");
    assert_eq!(
        entry(&zip, "game/state/entitlements.json"),
        "{\"f1_2026\": true}\n"
    );
}

#[test]
fn the_cores_reports_in_the_data_folder_win_over_the_game_folders() {
    let root = tmp("registry-reports-data");
    let (store, game) = fake_data(&root);
    put(&game.join("swofty/registry/effective.json"), "{\"old\":1}\n");
    put(&game.join("swofty/registry/room.json"), "{\"old\":1}\n");
    put(&store.root.join("registry/effective.json"), "{\"new\":1}\n");
    put(
        &store.root.join("careers/index.json"),
        "{\"careers\":[{\"career\":\"a\"}]}\n",
    );
    put(&game.join("swofty/careers/index.json"), "{\"careers\":[]}\n");
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261028-120000");
    let zip = bundle.zip().unwrap();
    assert_eq!(entry(&zip, "game/registry/effective.json"), "{\"new\":1}\n");
    assert_eq!(entry(&zip, "game/registry/room.json"), "{\"old\":1}\n");
    assert_eq!(
        entry(&zip, "game/careers/index.json"),
        "{\"careers\":[{\"career\":\"a\"}]}\n"
    );
}

#[test]
fn carries_the_blocked_record_when_there_is_one() {
    let root = tmp("blocked-record");
    let (store, game) = fake_data(&root);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261020-101010");
    assert!(!bundle.entries.iter().any(|e| e.path == "state/blocked.json"));
    put(&store.root.join("state/blocked.json"), "{\"files\":[]}");
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261020-101010");
    assert!(bundle.entries.iter().any(|e| e.path == "state/blocked.json"));
}

#[test]
fn finds_a_crash_report_left_in_the_data_folder() {
    let root = tmp("crashfallback");
    let (store, game) = fake_data(&root);
    put(&store.root.join("state/crash-20261101-125350.txt"), CRASH);
    put(
        &store.root.join("state/crash-20261101-125350.dmp"),
        noise(50_000, 3),
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let names: Vec<_> = bundle.entries.iter().map(|e| e.path.clone()).collect();
    assert!(
        names.contains(&"crash/crash-20261101-125350.txt".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"crash/crash-20261101-125350.dmp".to_string()),
        "{names:?}"
    );
    assert!(!summary_of(&bundle).contains("No crash report was found"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_logged_crash_report_that_is_missing_is_not_reported_as_never_written() {
    let root = tmp("crashunsaved");
    let (store, game) = fake_data(&root);
    let path = "C:\\Users\\id\\AppData\\Local\\Swofty\\state\\crash-20261101-125350.txt";
    put(
        &store.root.join("state/loader-fallback.log"),
        format!(
            "2026-11-01 12:53:50.100 [5] [crash] crash report {path}: boom; minidump failed (error 5)\r\n"
        ),
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let summary = summary_of(&bundle);
    assert!(!summary.contains("No crash report was found"), "{summary}");
    assert!(
        summary.contains(&format!(
            "A crash report was started ({}) but could not be saved",
            path.replace("\\id\\", "\\<user>\\")
        )),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn no_crash_line_and_no_file_still_says_none_was_written() {
    let root = tmp("crashnone");
    let (store, game) = fake_data(&root);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    assert!(summary_of(&bundle).contains("No crash report was found"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_fast_fail_exit_without_a_crash_report_is_named_with_the_loader_log_tail() {
    let root = tmp("fastfail");
    let (store, game) = fake_data(&root);
    let session = store.root.join("sessions").join("20261020-090000");
    put(&session.join("exit_code"), "-1073740791\n");
    put(
        &session.join("loader.log"),
        "[core] up\n[crash] crash log armed\n[loader] last line before the end\n",
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let summary = summary_of(&bundle);
    assert!(
        summary.contains(
            "F1 25 stopped itself after detecting a corrupted stack or an invalid call (0xc0000409).\n\
             Last loader.log lines:\n  [core] up\n  [crash] crash log armed\n  [loader] last line before the end\n"
        ),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_clean_exit_adds_no_fast_fail_sentence() {
    let root = tmp("fastfailclean");
    let (store, game) = fake_data(&root);
    let session = store.root.join("sessions").join("20261020-090000");
    put(&session.join("exit_code"), "0\n");
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    assert!(!summary_of(&bundle).contains("stopped itself"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn saves_excerpt_keeps_the_save_source_and_slot_lines() {
    let text = "1 [core] up\n\
        2 [saves] launcher saves are off for profile main: the game reads Steam's saves natively\n\
        3 [saves] sandbox: FileRead profile (call 1)\n\
        4 [saves] profile load 1: manager 0 slot 0: gm_driver_career id=3 key=0000000000abcdef career=dc-000b0000\n";
    let lines = super::summary::saves_excerpt(text, 10);
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("reads Steam's saves natively"));
    assert!(lines[1].contains("career=dc-000b0000"));
    assert_eq!(super::summary::saves_excerpt(text, 1).len(), 1);
}

#[test]
fn lobby_excerpt_keeps_the_newest_lobby_lines() {
    let text = "1 [core] up\n\
        2 [lobby] scenario flips: 5 <-> 14\n\
        3 [saves] profile load 1\n\
        4 [lobby] ACTOR_MISC_POOL 50%: 32 of 64 MiB allocated\n";
    let lines = super::summary::lobby_excerpt(text, 10);
    assert_eq!(lines.len(), 2);
    let newest = super::summary::lobby_excerpt(text, 1);
    assert!(newest.len() == 1 && newest[0].contains("ACTOR_MISC_POOL"));
    let long = format!("1 [lobby] {}\n", "é".repeat(5000));
    let cut = super::summary::lobby_excerpt(&long, 1);
    assert_eq!(cut[0].chars().count(), super::summary::LOBBY_LINE_CHARS + 2);
}

#[test]
fn summary_names_the_stub_an_antivirus_blocked() {
    let root = tmp("stub-av");
    let (store, game) = fake_data(&root);
    let mut bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    assert_eq!(bundle.stub_blocked_line(Some(&game)), None);

    bundle.entries.push(Entry {
        path: "ea-app/EAEgsProxy.log".into(),
        data: b"20\t[2026-11-01T01:57:04.895Z]\tERROR   \t(eax::services::process::ProcessWin::createProcess)\t[PROCESS] \
          Create Process: Operation did not complete successfully because the file contains a virus or \
          potentially unwanted software. | exe=[C:\\F1 25\\F1 25\\EAAntiCheat.GameServiceLauncher.exe] | OS \
          ErrorCode:  0xe1\n"
            .to_vec(),
        note: None,
    });
    let line = bundle.stub_blocked_line(Some(&game)).unwrap();
    assert!(
        line.starts_with("offline: EAAntiCheat.GameServiceLauncher.exe was blocked by antivirus (error 225)"),
        "{line}"
    );

    put(&game.join("EAAntiCheat.GameServiceLauncher.exe.bak"), "real");
    let plain = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    assert_eq!(plain.stub_blocked_line(Some(&game)), None);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_cut_loader_log_keeps_its_start_and_its_end() {
    let dir = tmp("loader-cut");
    let path = dir.join("loader.log");
    let lines: Vec<String> = (0..400)
        .map(|i| format!("line {i:04} of the loader log\n"))
        .collect();
    let log = lines.concat();
    put(&path, &log);
    let len = log.len() as u64;

    assert_eq!(kept_head(&path, 5 << 20), LOADER_KEEP);
    assert_eq!(kept_head(&path, 1024), 512);
    assert_eq!(kept_head(&path, 256), 0);
    assert_eq!(kept_head(&dir.join("loader.prev.log"), 1024), 512);
    assert_eq!(kept_head(&dir.join("launcher-app.log"), 1024), 0);

    for cap in [len, len + 1, 5 << 20] {
        let (data, cut) = read_cut(&path, cap, kept_head(&path, cap)).unwrap();
        assert_eq!(cut, Cut::None);
        assert_eq!(data, log.as_bytes());
    }

    for cap in [1024, 2000, len - 1] {
        let (data, cut) = read_cut(&path, cap, kept_head(&path, cap)).unwrap();
        assert!(data.len() as u64 <= cap, "{} over {cap}", data.len());
        let text = String::from_utf8(data).unwrap();
        let got: Vec<&str> = text.split_inclusive('\n').collect();
        let gap = got
            .iter()
            .position(|l| l.starts_with("[swofty: left out "))
            .unwrap();
        let (head, tail) = (&got[..gap], &got[gap + 1..]);
        assert!(!head.is_empty() && !tail.is_empty());
        assert_eq!(head, &lines[..head.len()]);
        assert_eq!(tail, &lines[lines.len() - tail.len()..]);
        let left: usize = lines[head.len()..lines.len() - tail.len()]
            .iter()
            .map(String::len)
            .sum();
        assert!(
            got[gap].starts_with(&format!("[swofty: left out {left} bytes (")),
            "{}",
            got[gap]
        );
        assert!(got[gap].ends_with(&format!(" of {} here]\n", size(len))));
        let (head_len, tail_len) = (head.concat().len() as u64, tail.concat().len() as u64);
        assert_eq!(
            cut,
            Cut::Middle {
                head: head_len,
                tail: tail_len
            }
        );
        assert!(head_len <= cap / 2 && head_len + 64 > cap / 2);
    }

    let (data, cut) = read_cut(&path, 1024, 0).unwrap();
    assert_eq!(cut, Cut::Tail);
    assert!(data.ends_with(b"line 0399 of the loader log\n") && data.len() <= 1024);
}

const STAGE_LINE: &str = "2026-11-22 22:49:43.000 [ 5116] stage: window (USER32!RegisterClassExW from \
                          00000001439f2670 (.tls$)), addons were loaded at the early stage\n";

fn staged_log(before: usize, hooks: usize, after: usize) -> Vec<String> {
    let mut lines =
        vec!["2026-11-22 22:49:36.133 [ 5116] swofty loader (version.dll proxy) attached\n".to_owned()];
    lines.extend(
        (0..before).map(|i| format!("2026-11-22 22:49:42.888 [ 5116] [assets] overlay: route {i:05}\n")),
    );
    lines.push(STAGE_LINE.to_owned());
    lines.extend(
        (0..hooks).map(|i| format!("2026-11-22 22:49:43.001 [ 5116] [hooks] attach after on point {i:03}\n")),
    );
    lines.extend(
        (0..after).map(|i| format!("2026-11-22 22:49:54.349 [22268] [assets] registered group {i:05}\n")),
    );
    lines.push("2026-11-22 23:17:04.636 [ 5116] the last line\n".to_owned());
    lines
}

#[test]
fn a_cut_loader_log_keeps_its_window_stage() {
    let dir = tmp("loader-window");
    let path = dir.join("loader.log");
    let lines = staged_log(400, 12, 400);
    let log = lines.concat();
    put(&path, &log);
    let len = log.len() as u64;
    let stage = lines.iter().position(|l| l == STAGE_LINE).unwrap();

    for cap in [4096, 6000, 9000] {
        let (data, cut) = read_cut(&path, cap, kept_head(&path, cap)).unwrap();
        assert!(data.len() as u64 <= cap, "{} over {cap}", data.len());
        let text = String::from_utf8(data).unwrap();
        let got: Vec<&str> = text.split_inclusive('\n').collect();
        let gaps: Vec<usize> = got
            .iter()
            .enumerate()
            .filter(|(_, l)| l.starts_with("[swofty: left out "))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(gaps.len(), 2, "{text}");
        let (head, window, tail) = (&got[..gaps[0]], &got[gaps[0] + 1..gaps[1]], &got[gaps[1] + 1..]);
        assert_eq!(head, &lines[..head.len()]);
        assert!(head.len() < stage);
        assert_eq!(window, &lines[stage..stage + window.len()]);
        assert!(window.len() > 12, "{cap}: {} window line(s)", window.len());
        assert_eq!(tail, &lines[lines.len() - tail.len()..]);
        assert!(stage + window.len() < lines.len() - tail.len());
        let bytes = |l: &[String]| l.iter().map(String::len).sum::<usize>();
        let first = bytes(&lines[head.len()..stage]);
        let second = bytes(&lines[stage + window.len()..lines.len() - tail.len()]);
        assert!(got[gaps[0]].starts_with(&format!("[swofty: left out {first} bytes (")));
        assert!(got[gaps[1]].starts_with(&format!("[swofty: left out {second} bytes (")));
        assert!(got[gaps[1]].ends_with(&format!(" of {} here]\n", size(len))));
        assert_eq!(
            cut,
            Cut::Window {
                head: head.concat().len() as u64,
                window: window.concat().len() as u64,
                tail: tail.concat().len() as u64,
            }
        );
        assert!(window.concat().len() as u64 <= (cap - head.concat().len() as u64) / 2);
    }
}

const TYRE_LINE: &str = "2026-11-22 23:00:00.000 [22268] [tyres] car 24 (team 7, AI): fitted tyres were never \
                         placed on the wheels\n";

fn kept_for_known_problems(text: &str) -> Vec<&str> {
    let got: Vec<&str> = text.split_inclusive('\n').collect();
    let mut kept = Vec::new();
    for (i, l) in got.iter().enumerate() {
        if l.starts_with("[swofty: ") && l.contains("from the part left out, kept for known problems") {
            let n: usize = l["[swofty: ".len()..].split(' ').next().unwrap().parse().unwrap();
            assert_eq!(got[i + 1..].iter().take(n).copied().collect::<Vec<_>>().len(), n);
            kept.extend(&got[i + 1..i + 1 + n]);
        }
    }
    kept
}

#[test]
fn a_cut_loader_log_keeps_the_known_problem_lines_of_the_part_it_leaves_out() {
    let dir = tmp("loader-evidence");
    let path = dir.join("loader.log");
    let mut lines: Vec<String> = (0..2000)
        .map(|i| format!("line {i:04} of the loader log\n"))
        .collect();
    lines[900] = TYRE_LINE.to_owned();
    lines[901] = TYRE_LINE.replace("car 24", "car 25");
    let log = lines.concat();
    put(&path, &log);
    let cap = 6000;
    let (data, cut) = read_cut(&path, cap, kept_head(&path, cap)).unwrap();
    assert!(data.len() as u64 <= cap, "{} over {cap}", data.len());
    assert!(matches!(cut, Cut::Middle { .. }));
    let text = String::from_utf8(data).unwrap();
    assert_eq!(
        kept_for_known_problems(&text),
        [lines[900].as_str(), lines[901].as_str()]
    );
    let gap = text.find("[swofty: left out ").unwrap();
    let block = text
        .find("[swofty: 2 line(s) from the part left out, kept for known problems]\n")
        .unwrap();
    assert!(gap < block && block < text.find(&lines[900]).unwrap());
    assert!(text.ends_with(lines.last().unwrap()));
}

#[test]
fn physics_lines_have_a_limit_of_their_own_and_keep_their_first_and_last() {
    let dir = tmp("loader-physics");
    let path = dir.join("loader.log");
    let mut lines: Vec<String> = (0..2000)
        .map(|i| format!("line {i:04} of the loader log\n"))
        .collect();
    for (i, line) in lines.iter_mut().enumerate().skip(400).take(300) {
        *line =
            format!("2026-12-30 13:19:00.000 [22268] [phys] step {i:04}: linear velocity was not finite\n");
    }
    lines[900] = TYRE_LINE.to_owned();
    put(&path, lines.concat());
    let cap = 8000;
    let (data, _) = read_cut(&path, cap, kept_head(&path, cap)).unwrap();
    assert!(data.len() as u64 <= cap, "{} over {cap}", data.len());
    let text = String::from_utf8(data).unwrap();
    assert_eq!(kept_for_known_problems(&text), [lines[900].as_str()]);
    assert!(text.contains(&lines[400]) && text.contains(&lines[699]));
    assert!(!text.contains(&lines[550]));
    assert!(text.contains("physics line(s) between these left out]\n"));
}

#[test]
fn a_cut_loader_log_keeps_the_known_problem_lines_of_both_parts_around_its_window_stage() {
    let dir = tmp("loader-evidence-window");
    let path = dir.join("loader.log");
    let mut lines = staged_log(400, 12, 400);
    let stage = lines.iter().position(|l| l == STAGE_LINE).unwrap();
    lines[100] = TYRE_LINE.replace("car 24", "car 10");
    let late = stage + 300;
    lines[late] = TYRE_LINE.replace("car 24", "car 11");
    let (first, second) = (lines[100].clone(), lines[late].clone());
    put(&path, lines.concat());
    let cap = 9000;
    let (data, cut) = read_cut(&path, cap, kept_head(&path, cap)).unwrap();
    assert!(data.len() as u64 <= cap, "{} over {cap}", data.len());
    assert!(matches!(cut, Cut::Window { .. }));
    let text = String::from_utf8(data).unwrap();
    assert_eq!(kept_for_known_problems(&text), [first.as_str(), second.as_str()]);
    assert_eq!(text.matches("kept for known problems]").count(), 2);
    assert!(text.find(&first).unwrap() < text.find(STAGE_LINE).unwrap());
    assert!(text.find(STAGE_LINE).unwrap() < text.find(&second).unwrap());
}

#[test]
fn a_cut_loader_log_with_no_known_problem_lines_is_cut_as_before() {
    let dir = tmp("loader-evidence-none");
    let path = dir.join("loader.log");
    let lines: Vec<String> = (0..2000)
        .map(|i| format!("line {i:04} of the loader log\n"))
        .collect();
    let log = lines.concat();
    put(&path, &log);
    let cap = 6000;
    let (data, _) = read_cut(&path, cap, kept_head(&path, cap)).unwrap();
    let text = String::from_utf8(data).unwrap();
    assert!(!text.contains("known problems"));
    assert_eq!(text.matches("[swofty: left out ").count(), 1);
    let got: Vec<&str> = text.split_inclusive('\n').collect();
    let gap = got
        .iter()
        .position(|l| l.starts_with("[swofty: left out "))
        .unwrap();
    assert_eq!(&got[..gap], &lines[..gap]);
    assert_eq!(&got[gap + 1..], &lines[lines.len() - (got.len() - gap - 1)..]);
    assert!(got.concat().len() as u64 > cap - 300);
}

#[test]
fn the_known_problem_lines_a_cut_loader_log_keeps_stay_within_their_limit() {
    let dir = tmp("loader-evidence-cap");
    let path = dir.join("loader.log");
    let mut lines: Vec<String> = (0..3000)
        .map(|i| format!("line {i:04} of the loader log\n"))
        .collect();
    for (i, line) in lines.iter_mut().enumerate().take(2900).skip(100) {
        *line = TYRE_LINE.replace("car 24", &format!("car {i}"));
    }
    put(&path, lines.concat());
    for cap in [6000, 40_000, 200_000] {
        let (data, _) = read_cut(&path, cap, kept_head(&path, cap)).unwrap();
        assert!(data.len() as u64 <= cap, "{} over {cap}", data.len());
        let text = String::from_utf8(data).unwrap();
        let kept = kept_for_known_problems(&text);
        let bytes: usize = kept.iter().map(|l| l.len()).sum();
        let room = EVIDENCE_KEEP.min((cap - cap / 2 - GAP_NOTE) / 4) as usize;
        assert!(!kept.is_empty() && bytes <= room, "{cap}: {bytes} over {room}");
        assert!(text.contains("more such lines were left out"), "{cap}");
        assert!(text.ends_with(lines.last().unwrap()));
    }
}

/// One line of each kind around a session load, as the loader writes them.
const SESSION_LINES: [&str; 13] = [
    "2026-11-22 23:00:00.000 [ 1892] [career] flow \"StateLoadSession\" Entering -> Updating\n",
    "2026-11-22 23:00:00.001 [ 1892] [game] NETWORK: [makeTyreAllocationExitDecision] is playing false, \
     areAnyLocalSpectators true, should show screen false, showing screen false\n",
    "2026-11-22 23:00:00.002 [ 1892] [game] NETWORK: setMyRaceStatus: LoadingSession\n",
    "2026-11-22 23:00:00.003 [ 1892] [game] NETWORK-READY: sendPlayerReady: playerIx: 0, player ready: 1, \
     monitor policy: 12, apocalypse time  60.0\n",
    "2026-11-22 23:00:00.004 [ 1892] [game] NETWORK-READY: handlePlayerMessage: MESSAGE Player IX 25 monitor 12 \
     ready 1 at time +274.184, apocalypse time 60.0\n",
    "2026-11-22 23:00:00.005 [ 1892] [game] NETWORK-READY: Policy triggers super-ready for time +285.883: \
     network time: +255.883\n",
    "2026-11-22 23:00:00.006 [ 1892] [game] NETWORK: Ready System reports an Apocalypse: kicking timed-out \
     players.\n",
    "2026-11-22 23:00:00.007 [ 1892] [game] NETWORK: [presence(1), hash(1)] is not in monitor. Kicking ...\n",
    "2026-11-22 23:00:00.008 [ 1892] [game] NETWORK: GameSessionManager::onConnectionLeft(1)\n",
    "2026-11-22 23:00:00.009 [ 1892] [game] NETWORK: Handling eSystemMessageID_KickRequest\n",
    "2026-11-22 23:00:00.010 [ 1892] [game] NETWORK: onLeavingSession: reason: 12, custom kick reason 11.\n",
    "2026-11-22 23:00:00.011 [ 1892] [stall] load-stall report 1 of at most 3: a load sits still\n",
    "2026-11-22 23:00:00.012 [ 1892] [career] flow \"StateSession\" None -> Entering\n",
];

#[test]
fn a_cut_loader_log_keeps_the_session_load_lines_of_the_part_it_leaves_out() {
    for needle in SESSION_LOAD {
        assert_eq!(
            SESSION_LINES.iter().filter(|l| l.contains(needle)).count(),
            1,
            "{needle}"
        );
    }
    let dir = tmp("loader-session-load");
    let path = dir.join("loader.log");
    let mut lines: Vec<String> = (0..4000)
        .map(|i| format!("line {i:04} of the loader log\n"))
        .collect();
    for (i, line) in SESSION_LINES.iter().enumerate() {
        lines[1800 + 10 * i] = (*line).to_owned();
    }
    lines[1855] = TYRE_LINE.to_owned();
    lines[1856] = "2026-11-22 23:00:00.006 [ 1892] [stall] thread 7, priority 8, waiting\n".to_owned();
    put(&path, lines.concat());
    let cap = 40_000;
    let (data, cut) = read_cut(&path, cap, kept_head(&path, cap)).unwrap();
    assert!(data.len() as u64 <= cap, "{} over {cap}", data.len());
    assert!(matches!(cut, Cut::Middle { .. }));
    let text = String::from_utf8(data).unwrap();
    let mut wanted = SESSION_LINES.to_vec();
    wanted.insert(6, TYRE_LINE);
    assert_eq!(kept_for_known_problems(&text), wanted);
    assert!(text.contains(
        "[swofty: 14 line(s) from the part left out, kept for known problems and session loads]\n"
    ));
    assert!(text.ends_with(lines.last().unwrap()));
}

#[test]
fn a_cut_loader_log_keeps_the_session_load_lines_of_both_parts_around_its_window_stage() {
    let dir = tmp("loader-session-load-window");
    let path = dir.join("loader.log");
    let mut lines = staged_log(400, 12, 400);
    let stage = lines.iter().position(|l| l == STAGE_LINE).unwrap();
    lines[150] = SESSION_LINES[0].to_owned();
    lines[stage + 200] = SESSION_LINES[12].to_owned();
    put(&path, lines.concat());
    let cap = 9000;
    let (data, cut) = read_cut(&path, cap, kept_head(&path, cap)).unwrap();
    assert!(data.len() as u64 <= cap, "{} over {cap}", data.len());
    assert!(matches!(cut, Cut::Window { .. }));
    let text = String::from_utf8(data).unwrap();
    assert_eq!(
        kept_for_known_problems(&text),
        [SESSION_LINES[0], SESSION_LINES[12]]
    );
}

#[test]
fn many_session_loads_leave_the_known_problem_lines_their_room() {
    let dir = tmp("loader-session-load-cap");
    let path = dir.join("loader.log");
    let mut lines: Vec<String> = (0..9000)
        .map(|i| format!("line {i:04} of the loader log\n"))
        .collect();
    for line in lines.iter_mut().take(8000).skip(1000) {
        *line = SESSION_LINES[3].to_owned();
    }
    lines[7000] = TYRE_LINE.to_owned();
    put(&path, lines.concat());
    for cap in [40_000, 400_000] {
        let (data, _) = read_cut(&path, cap, kept_head(&path, cap)).unwrap();
        assert!(data.len() as u64 <= cap, "{} over {cap}", data.len());
        let text = String::from_utf8(data).unwrap();
        let kept = kept_for_known_problems(&text);
        let bytes: usize = kept
            .iter()
            .filter(|l| **l == SESSION_LINES[3])
            .map(|l| l.len())
            .sum();
        assert!(bytes > 0 && bytes as u64 <= SESSION_KEEP, "{cap}: {bytes}");
        assert_eq!(kept.iter().filter(|l| **l == TYRE_LINE).count(), 1, "{cap}");
        assert!(text.contains("limit for session loads was reached"), "{cap}");
        assert!(text.ends_with(lines.last().unwrap()));
    }
}

#[test]
fn a_window_stage_inside_the_kept_ends_changes_nothing() {
    let dir = tmp("loader-window-ends");
    let path = dir.join("loader.log");
    for (before, after) in [(2, 400), (400, 2)] {
        let log = staged_log(before, 3, after).concat();
        put(&path, &log);
        let (data, cut) = read_cut(&path, 4096, kept_head(&path, 4096)).unwrap();
        assert!(matches!(cut, Cut::Middle { .. }), "{before}/{after}: {cut:?}");
        let text = String::from_utf8(data).unwrap();
        assert_eq!(text.matches("[swofty: left out ").count(), 1);
        assert_eq!(text.matches(STAGE_LINE).count(), 1);
    }

    let log = staged_log(400, 3, 400).concat();
    put(&path, &log);
    let (_, cut) = read_cut(&path, 1024, 0).unwrap();
    assert_eq!(cut, Cut::Tail);
    let (data, cut) = read_cut(&path, log.len() as u64, kept_head(&path, 4096)).unwrap();
    assert_eq!(cut, Cut::None);
    assert_eq!(data, log.as_bytes());
}

#[test]
fn finds_the_window_stage_line_across_search_chunks() {
    let dir = tmp("loader-window-chunks");
    let path = dir.join("loader.log");
    let needle = b"] stage: window (";
    let prefix = STAGE_LINE.find("] stage").unwrap();
    let filler = "2026-11-22 22:49:42.888 [ 5116] [assets] overlay: route filler\n";
    for straddle in [0_usize, 5, needle.len() - 1] {
        let stage = (1 << 20) - straddle - prefix;
        let mut log = filler.repeat(stage / filler.len() - 1);
        let pad = stage - log.len() - 1;
        log.push_str(&"x".repeat(pad));
        log.push('\n');
        assert_eq!(log.len(), stage);
        log.push_str(STAGE_LINE);
        log.push_str(&filler.repeat(20));
        put(&path, &log);
        let (stage, len) = (stage as u64, log.len() as u64);
        for from in [0, 1000, stage - 10, stage] {
            let found = find_line(&path, from, len, needle).unwrap();
            assert_eq!(found, Some(stage.max(from)), "straddle {straddle}, from {from}");
        }
        assert_eq!(find_line(&path, stage + 1, len, needle).unwrap(), Some(stage + 1));
        assert_eq!(
            find_line(&path, stage + prefix as u64 + 1, len, needle).unwrap(),
            None
        );
        assert_eq!(find_line(&path, 0, stage + prefix as u64, needle).unwrap(), None);
        assert_eq!(
            find_line(&path, 0, stage + prefix as u64 + 1, needle).unwrap(),
            Some(stage)
        );
    }
}

#[test]
fn bundles_the_window_stage_of_a_long_session_loader_log() {
    let root = tmp("loader-window-bundle");
    let (store, game) = fake_data(&root);
    put(
        &store.root.join("sessions/20261122-224936/loader.log"),
        staged_log(400, 12, 400).concat(),
    );
    let limits = Limits {
        file: 4096,
        total: 1 << 20,
        ..Limits::default()
    };
    let bundle = Bundle::collect_with(&store, &report(&game), limits, "x");
    let entry = bundle
        .entries
        .iter()
        .find(|e| e.path == "sessions/20261122-224936/loader.log")
        .unwrap();
    let text = String::from_utf8(entry.data.clone()).unwrap();
    assert!(text.contains(STAGE_LINE), "{text}");
    assert!(text.contains("[hooks] attach after on point 011\n"));
    assert!(text.ends_with("the last line\n"));
    assert!(entry.data.len() <= 4096);
    let note = entry.note.as_deref().unwrap();
    assert!(
        note.starts_with("first ") && note.contains(" from the window stage and last "),
        "{note}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_cut_loader_log_that_is_not_text_is_still_cut_to_its_cap() {
    let dir = tmp("loader-cut-bytes");
    let path = dir.join("loader.log");
    let mut log = vec![0xff_u8; 3000];
    log.extend_from_slice(b"\xfe\xfd tail \xc3\n");
    put(&path, &log);
    let (data, cut) = read_cut(&path, 1024, kept_head(&path, 1024)).unwrap();
    assert!(matches!(cut, Cut::Middle { head: 513, .. }), "{cut:?}");
    assert!(data.len() <= 1024);
    assert!(data.starts_with(&[0xff; 512]) && data.ends_with(b" tail \xc3\n"));
    assert!(String::from_utf8_lossy(&data).contains("\n[swofty: left out "));

    put(&path, noise(4000, 7));
    let (data, _) = read_cut(&path, 1024, kept_head(&path, 1024)).unwrap();
    assert!(data.len() <= 1024);
}

#[test]
fn bundles_the_start_of_a_long_session_loader_log() {
    let root = tmp("loader-head");
    let (store, game) = fake_data(&root);
    let mut log = String::from("boot: swofty loader attached\n");
    log.push_str(&"filler line of the session\n".repeat(400));
    log.push_str("the last line before the crash\n");
    put(&store.root.join("sessions/20261020-090000/loader.log"), &log);
    let limits = Limits {
        file: 1024,
        total: 1 << 20,
        ..Limits::default()
    };
    let bundle = Bundle::collect_with(&store, &report(&game), limits, "x");
    let entry = bundle
        .entries
        .iter()
        .find(|e| e.path == "sessions/20261020-090000/loader.log")
        .unwrap();
    let text = String::from_utf8(entry.data.clone()).unwrap();
    assert!(text.starts_with("boot: swofty loader attached\n"), "{text}");
    assert!(text.ends_with("the last line before the crash\n"));
    assert_eq!(text.matches("\n[swofty: left out ").count(), 1);
    assert!(entry.data.len() <= 1024);
    let note = entry.note.as_deref().unwrap();
    assert!(
        note.starts_with("first ") && note.contains(" and last "),
        "{note}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn reads_both_ends_of_a_log_bigger_than_the_cap() {
    let dir = tmp("read-ends");
    let path = dir.join("loader.log");
    let mut log = String::from("1 [overlay] present hook armed: Present (vt+0x40)\n");
    log.push_str(&"2 [game] filler line\n".repeat(500));
    log.push_str("3 [overlay] first overlay frame submitted: 96 vertices\n");
    put(&path, &log);
    let head_only = read_head(&path, 1024).unwrap();
    let missed =
        crate::diagnostics::overlay_guard::SessionOverlay::scan(&String::from_utf8_lossy(&head_only))
            .unwrap();
    assert!(!missed.drew);
    let ends = read_ends(&path, 1024, 1024).unwrap();
    let seen =
        crate::diagnostics::overlay_guard::SessionOverlay::scan(&String::from_utf8_lossy(&ends)).unwrap();
    assert!(seen.armed && seen.drew);
    assert_eq!(read_ends(&path, 1 << 20, 1 << 20).unwrap(), log.as_bytes());
}

#[test]
fn bundles_the_stat_id_files_and_summarises_the_package_ids() {
    let root = tmp("registry-ids");
    let (store, game) = fake_data(&root);
    put(
        &store.root.join("registry/ids.json"),
        "{\"version\":1,\"ids\":{\"vehicle.package\":{\"gone.x/pkg_1\":1,\"gone.x/pkg_2\":2}}}\n",
    );
    put(
        &store.root.join("registry/row-ids.json"),
        "{\"version\":2,\"rows\":{\"b/entrants.vehicles.vehicle_packages.vehicle_package/p\":{\"id\":3,\"from\":\"new\"}}}\n",
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261028-120000");
    let zip = bundle.zip().unwrap();
    assert!(entry(&zip, "game/registry/ids.json").contains("gone.x/pkg_1"));
    assert!(entry(&zip, "game/registry/row-ids.json").contains("\"id\":3"));
    assert!(entry(&zip, "summary.txt").contains("3 of 254 used, highest 3, 3 held by addons not installed"));
}

#[test]
fn system_excerpt_takes_the_boot_lines_and_the_newest_minute() {
    let head =
        "boot\n[system] gpu 0: Card A, driver 1.2, dedicated VRAM 8192 MiB\n[system] ram: 32768 MiB\nother\n";
    let tail = "[perf] last 60 s: memory: old\nx\n[perf] last 60 s: memory: RAM 1/2 MiB; VRAM 3/4 MiB\nend\n";
    let out = super::system::system_excerpt(head, tail, 12);
    assert_eq!(out.len(), 3, "{out:?}");
    assert!(out[0].contains("Card A") && out[1].contains("[system] ram"));
    assert!(
        out[2].starts_with("  newest minute: ") && out[2].contains("VRAM 3/4"),
        "{out:?}"
    );
    assert!(super::system::system_excerpt("none\n", "none\n", 12).is_empty());
    assert_eq!(super::system::system_excerpt(head, tail, 1).len(), 2);
}

#[test]
fn summary_has_a_graphics_section_from_the_loader_log() {
    let root = tmp("gfx");
    let (store, game) = fake_data(&root);
    put(
        &game.join("swofty/loader.log"),
        "[system] gpu 0: Card A, driver 1.2, dedicated VRAM 8192 MiB\n[perf] last 60 s: memory: RAM 1/2 MiB\n",
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "20261021-130000");
    let summary = summary_of(&bundle);
    assert!(summary.contains("\nGraphics and memory\n"), "{summary}");
    assert!(summary.contains("Card A, driver 1.2"), "{summary}");
    assert!(summary.find("\nGraphics and memory\n") < summary.find("\nCrash\n"));
    std::fs::remove_dir_all(&root).ok();
}

fn layout_store(root: &Path) -> (Store, PathBuf) {
    let (store, game) = fake_data(root);
    let data = store.root.clone();
    let on = crate::dbedit::package::Package::create(&store, "On").unwrap();
    store
        .update_profile("default", |p| p.set_enabled(&on.id, true))
        .unwrap();
    put(
        &crate::profile::conflicts::path(&store, "default"),
        r#"{"conflicts":[]}"#,
    );
    put(&data.join("state/multiplayer.log"), "room line\n");
    put(&data.join("state/not-stock.json"), "{}");
    put(&data.join("state/blocked.json"), "{}");
    put(
        &data.join("state/stall-20261020-085500.txt"),
        "stall in the data folder\n",
    );
    put(&data.join("state/multiplayer-prints/print-1.json"), "{}");
    put(&data.join("addon-data/t.conv/logs/convert.log"), "converted\n");
    put(&data.join("careers/index.json"), "{}");
    for name in crate::stdlib::reports::SENT {
        put(&crate::stdlib::reports::path(&data, name), "{}");
    }
    let session = data.join("sessions/20261020-090000");
    put(&session.join("perf.log"), "perf\n");
    put(&session.join("crash-20261019-080000.txt"), "an earlier crash\n");
    put(&game.join(LOADER_LOG), "live loader\n");
    put(&game.join(PERF_LOG), "live perf\n");
    put(
        &game.join(crate::online::multiplayer::client::GAME_STATUS_FILE),
        "{}",
    );
    put(&game.join(NET_TRACE), "trace\n");
    put(&game.join("swofty/stall-20261020-090500.txt"), "stall\n");
    put(
        &game.join("swofty/crash-20261020-091000.txt"),
        "the newest crash\n",
    );
    put(&game.join("swofty/crash-20261020-091000.dmp"), [0u8; 64]);
    (store, game)
}

#[test]
fn the_bundle_keeps_its_file_names_and_their_order() {
    let root = tmp("layout");
    let (store, game) = layout_store(&root);
    let earlier = store
        .root
        .join("sessions/20261020-090000/crash-20261019-080000.txt");
    std::fs::File::options()
        .write(true)
        .open(&earlier)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    let mut with_room = report(&game);
    with_room.room = Some(json!({"room": "abc"}));
    let bundle = Bundle::collect_with(&store, &with_room, Limits::default(), "20261020-101010");
    assert_eq!(bundle.stem, "swofty-logs-swofty-20261020-101010");
    assert_eq!(bundle.file_name(), "swofty-logs-swofty-20261020-101010.zip");
    let got: Vec<String> = bundle
        .entries
        .iter()
        .map(|e| e.path.clone())
        .filter(|p| !p.starts_with("ea-app/") && p != "windows/application-events.txt")
        .collect();
    let mut want: Vec<String> = [
        "summary.txt",
        "config.json",
        "addons.json",
        "conflicts.json",
        "db-packages/dbedit.on.json",
        "game/loader.log",
        "game/perf.log",
        "game/registry/effective.json",
        "game/registry/conflicts.json",
        "game/registry/catalog.json",
        "game/registry/room.json",
        "game/registry/ids.json",
        "game/registry/row-ids.json",
        "game/careers/index.json",
        "game/netplay.json",
        "game/net-trace.log",
        "game/stall-20261020-090500.txt",
        "state/stall-20261020-085500.txt",
        "multiplayer/session.json",
        "addons/t.helper/helper.log",
        "addons/t.conv/logs/convert.log",
        "game/career-editor/snapshot.json",
        "state/launcher-run.log",
        "state/wrapper-run.log",
        "state/multiplayer.log",
        "state/offline.log",
        "state/multiplayer-prints/print-1.json",
        "state/not-stock.json",
        "state/blocked.json",
    ]
    .map(String::from)
    .into();
    for s in ["20261020-090000", "20261019-090000", "20261018-090000"] {
        for f in [
            "env.txt",
            "exit_code",
            "game-logs/loader.prev.log",
            "loader.log",
            "perf.log",
            "steam_command.txt",
        ] {
            if f == "perf.log" && s != "20261020-090000" {
                continue;
            }
            want.push(format!("sessions/{s}/{f}"));
        }
    }
    want.extend(
        [
            "crash/crash-20261020-091000.txt",
            "crash/crash-20261020-091000.dmp",
            "crash/earlier/crash-20261019-080000.txt",
            "crash/dumps.txt",
        ]
        .map(String::from),
    );
    assert_eq!(got, want);
    let summary = summary_of(&bundle);
    let headings: Vec<&str> = summary
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with(' ') && !l.contains("  "))
        .filter(|l| {
            [
                "What went wrong",
                "Car package ids",
                "Mod loader",
                "Overlay",
                "Graphics and memory",
                "Crash",
                "Saves",
                "Game files against Steam",
                "Performance",
                "Addons",
                "Files",
                "Left out",
            ]
            .contains(l)
        })
        .collect();
    assert_eq!(
        headings,
        [
            "What went wrong",
            "Car package ids",
            "Mod loader",
            "Overlay",
            "Graphics and memory",
            "Crash",
            "Saves",
            "Game files against Steam",
            "Performance",
            "Addons",
            "Files",
        ]
    );
    let parts: Vec<String> = bundle
        .parts(1 << 10)
        .unwrap()
        .into_iter()
        .map(|p| p.file_name)
        .collect();
    assert!(parts.len() > 1, "{parts:?}");
    for (i, p) in parts.iter().enumerate() {
        assert_eq!(
            *p,
            format!("swofty-logs-swofty-20261020-101010-part{}.zip", i + 1)
        );
    }
    let kept = bundle.save(&kept_dir(&store), KEPT).unwrap();
    assert_eq!(
        kept,
        store.root.join("logs/swofty-logs-swofty-20261020-101010.zip")
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn names_the_addon_that_held_up_the_start() {
    let root = tmp("slowinit");
    let (store, game) = fake_data(&root);
    put(
        &store.sessions_dir().join("20261114-203050/loader.log"),
        "2026-11-14 20:30:54.598 [38576] addon offline_quiet.dll: loading D:\\SteamLibrary\\steamapps\\common\\F1 25\\swofty\\addons\\twilight.offline-quiet\\native\\offline_quiet.dll\n\
         2026-11-14 20:30:54.600 [38576] addon offline_quiet.dll: loaded at 00007ffb032e0000, calling SwoftyAddonInit (API v9)\n\
         2026-11-14 20:31:04.612 [38576] [perf] step 10012.0 ms: addon init offline_quiet.dll\n\
         2026-11-14 20:31:04.612 [38576] [perf] slow addon init 10012 ms: offline_quiet.dll\n\
         2026-11-14 20:31:04.612 [38576] addon offline_quiet.dll: SwoftyAddonInit returned 1 (ok)\n",
    );
    let summary = summary_of(&Bundle::collect_with(
        &store,
        &report(&game),
        Limits::default(),
        "x",
    ));
    let perf = &summary[summary.find("\nPerformance\n").unwrap()..summary.find("\nAddons\n").unwrap()];
    assert!(
        perf.ends_with(
            "\n  start: twilight.offline-quiet held up F1 25's start by 10 seconds (sessions/20261114-203050)\n"
        ),
        "{perf}"
    );
    std::fs::remove_dir_all(&root).ok();
}

const OC2_CORE_LOG: &str = "\
22:24:23 [core] Swofty Core 0.3.0 for Overcooked 2 (std 0.3.0, Harmony 2.3.6, Doorstop 4.5.0)
22:24:23 [core] session /data/games/overcooked_2/sessions/20261129-112423/session.json from launcher 1.10.75, 1 addon(s)
22:24:24 [core] Overcooked 2 build 66.678012
22:24:25 [core] error: t.bad failed: Bad.Load threw InvalidOperationException: boom
22:24:25 [core] addons: 1 loaded, 1 failed
22:24:39 [core] main menu shown
22:24:53 [core] in Steam lobby 109775240000000001 as host
22:25:10 [core] holding the load of s_dlc_01 until every Swofty player has the level
22:25:20 [core] warning: Sam didn't confirm the level was dropped; loading s_dlc_01 anyway
22:25:21 [core] sent the held load of s_dlc_01
22:26:00 [t.cafe] warning: no spinner model
22:27:16 [core] main menu button swofty.levels clicked
";

const OC2_PLAYER_LOG: &str = "\
Initialize engine version: 2017.4.8f1 (5ab7f4878ef1)
[Swofty] 22:24:25 [core] error: t.bad failed: Bad.Load threw InvalidOperationException: boom
NullReferenceException: Object reference not set to an instance of an object
  at Kitchen.Tick () [0x00000] in <filename unknown>:0
UnityEngine.DebugLogHandler:Internal_LogException(Exception, Object)
NullReferenceException: Object reference not set to an instance of an object
  at Kitchen.Tick () [0x00000] in <filename unknown>:0
";

/// An Overcooked 2 data folder under `data`: one addon on, a saved level, a level folder that can't be read and a
/// session for each of `sessions` with what a session that reached the main menu online writes. Gives the newest.
fn fake_overcooked_2(data: &Path, sessions: &[&str]) -> PathBuf {
    let oc2 = data.join("games/overcooked_2");
    put(&oc2.join("enabled.json"), r#"{"enabled":["t.cafe","t.gone"]}"#);
    put(
        &oc2.join("addons/t.cafe/swofty.json"),
        r#"{"id":"t.cafe","name":"Cafe","version":"1.0.1","author":"t","compat":{"game":"overcooked_2","std":"^0.3"},"assemblies":["Cafe.dll"]}"#,
    );
    put(&oc2.join("addons/t.cafe/Cafe.dll"), "MZ");
    put(&oc2.join("addons/t.broken/swofty.json"), "{");
    put(
        &oc2.join("levels/mine/0123456789ab/level.json"),
        r#"{"schema":2,"game":"overcooked_2","id":"0123456789ab","name":"Floss Rush","version":3,"base":{"scene":"s_tutorial_01","title":"Tutorial"},"players":{"min":1,"max":4}}"#,
    );
    put(
        &oc2.join("levels/mine/0123456789ab/thumbnail.png"),
        b"\x89PNG\r\n\x1a\nthumb",
    );
    put(&oc2.join("levels/mine/broken/level.json"), "not json");
    std::fs::create_dir_all(oc2.join("levels/downloaded")).unwrap();
    for name in sessions {
        let dir = oc2.join("sessions").join(name);
        put(&dir.join("core.log"), OC2_CORE_LOG);
        put(&dir.join("player.log"), OC2_PLAYER_LOG);
        put(&dir.join("output.log"), "[S_API] SteamAPI_Init(): Loaded OK.\n");
        put(
            &dir.join("session.json"),
            json!({
                "schema": 1,
                "launcher": "1.10.75",
                "game_dir": "C:\\Games\\Overcooked! 2",
                "data_dir": oc2,
                "log": dir.join("core.log"),
                "status": dir.join("status.json"),
                "addons": [{"id": "t.cafe", "name": "Cafe", "version": "1.0.1", "dir": oc2.join("addons/t.cafe"), "assemblies": ["Cafe.dll"]}],
                "levels_dir": oc2.join("levels"),
                "inbox": dir.join("inbox"),
            })
            .to_string(),
        );
        put(
            &dir.join("status.json"),
            r#"{"core":"0.3.0","std":"0.3.0","loaded":["t.cafe"],"failed":[{"id":"t.bad","error":"Bad.Load threw InvalidOperationException: boom"}],"main_menu":true}"#,
        );
        std::fs::create_dir_all(dir.join("inbox")).unwrap();
        put(
            &dir.join("outbox/1764415493000-000.json"),
            r#"{"event":"level_refused","id":"0123456789ab","reason":"Sam has no Cafe"}"#,
        );
    }
    oc2.join("sessions").join(sessions.iter().max().unwrap())
}

fn steam_copy(dir: &Path) -> crate::games::Found {
    crate::games::Found {
        game: crate::game::GameId::Overcooked2,
        dir: dir.to_path_buf(),
        store: Some(crate::game::StoreId::Steam { app_id: 728_880 }),
        build_id: Some(12_345),
    }
}

#[test]
fn bundles_the_newest_overcooked_2_sessions_and_says_what_they_show() {
    let root = tmp("oc2");
    let (store, game) = fake_data(&root);
    let newest = fake_overcooked_2(
        &store.root,
        &[
            "20261126-080000",
            "20261127-080000",
            "20261128-080000",
            "20261129-112423",
        ],
    );
    for i in 0..BOX_SENT + 2 {
        put(
            &newest.join(format!("inbox/1764415400{i:03}-000.json")),
            format!(r#"{{"cmd":"play_level","dir":"/levels/{i}"}}"#),
        );
    }
    let mut report = report(&game);
    report.overcooked_2 = Some(steam_copy(Path::new("/games/Overcooked! 2")));
    let bundle = Bundle::collect_with(&store, &report, Limits::default(), "20261129-120000");
    let zip = bundle.zip().unwrap();
    let got: BTreeSet<String> = names(&zip)
        .into_iter()
        .filter(|n| n.starts_with("overcooked_2/"))
        .collect();
    let mut want: BTreeSet<String> = ["overcooked_2/addons.json", "overcooked_2/levels.txt"]
        .map(String::from)
        .into();
    for s in ["20261127-080000", "20261128-080000", "20261129-112423"] {
        for f in [
            "core.log",
            "output.log",
            "player.log",
            "session.json",
            "status.json",
            "outbox/1764415493000-000.json",
        ] {
            want.insert(format!("overcooked_2/sessions/{s}/{f}"));
        }
    }
    for i in 0..BOX_SENT {
        want.insert(format!(
            "overcooked_2/sessions/20261129-112423/inbox/1764415400{i:03}-000.json"
        ));
    }
    assert_eq!(got, want);
    let left_out = "overcooked_2/sessions/20261129-112423/inbox/: 2 more file(s) left out after the first 20";
    assert!(
        bundle.skipped.iter().any(|s| s == left_out),
        "{:?}",
        bundle.skipped
    );
    assert_eq!(
        entry(&zip, "overcooked_2/sessions/20261129-112423/core.log"),
        OC2_CORE_LOG
    );
    assert!(
        entry(
            &zip,
            "overcooked_2/sessions/20261129-112423/outbox/1764415493000-000.json"
        )
        .contains("Sam has no Cafe")
    );
    let addons: Value = serde_json::from_str(&entry(&zip, "overcooked_2/addons.json")).unwrap();
    assert_eq!(addons["enabled"], json!(["t.cafe", "t.gone"]));
    assert_eq!(addons["enabled_not_installed"], json!(["t.gone"]));
    assert_eq!(addons["installed"][0]["id"], "t.cafe");
    assert_eq!(addons["installed"][0]["std"], "^0.3");
    assert_eq!(addons["installed"][0]["missing"], json!([]));
    assert_eq!(addons["unreadable"][0]["id"], "t.broken");
    let levels = entry(&zip, "overcooked_2/levels.txt");
    assert!(
        levels.contains(
            "\nmine/ (2 folder(s))\n  0123456789ab  \"Floss Rush\" v3 on Tutorial, 1 to 4 player(s)  (level.json 166 B, \
             thumbnail.png 13 B)\n  broken  can't be read: "
        ),
        "{levels}"
    );
    assert!(levels.contains("\ndownloaded/ (0 folder(s))\n"), "{levels}");

    let summary = summary_of(&bundle);
    assert!(
        summary.contains(
            "\nOvercooked 2     found at /games/Overcooked! 2 (Steam build 12345), newest session 2026-11-29 11:24:23 UTC\n"
        ),
        "{summary}"
    );
    assert!(!summary.contains("Game sessions"), "{summary}");
    let at = summary.find("\nOvercooked 2\n").expect("an Overcooked 2 section");
    assert!(
        at < summary.find("\nMod loader\n").unwrap(),
        "the game played last comes first:\n{summary}"
    );
    let section = &summary[at..summary.find("\nMod loader\n").unwrap()];
    for want in [
        "\n  Copy Play uses   found at /games/Overcooked! 2 (Steam build 12345)\n",
        "\n  Sessions         3 kept, newest 20261129-112423: started 2026-11-29 11:24:23 UTC\n",
        "\n  Launcher         1.10.75 (session.json)\n",
        "\n  Game folder      C:\\Games\\Overcooked! 2 (session.json)\n",
        "\n  Addons on        1: Cafe 1.0.1 (t.cafe)\n",
        "\n  Game build       66.678012 (core.log)\n",
        "\n  Core             0.3.0, std 0.3.0 (status.json)\n",
        "\n  Addons loaded    1 loaded (t.cafe), 1 failed\n",
        "\n  Addon failed     t.bad: Bad.Load threw InvalidOperationException: boom\n",
        "\n  Main menu        reached\n",
        "\n  Inbox, outbox    22 and 1 file(s) not handled yet\n",
        "\n  Installed        1 addon(s), 2 on (enabled.json): Cafe 1.0.1 (t.cafe), t.gone (not installed)\n",
        "\n  Can't be used    t.broken: ",
        "\n  Levels           2 in mine/, 0 in downloaded/ (overcooked_2/levels.txt)\n",
        "\n  core.log warnings and errors (3)\n\
         \x20   22:24:25 [core] error: t.bad failed: Bad.Load threw InvalidOperationException: boom\n\
         \x20   22:25:20 [core] warning: Sam didn't confirm the level was dropped; loading s_dlc_01 anyway\n\
         \x20   22:26:00 [t.cafe] warning: no spinner model\n",
        "\n  core.log online lines (5)\n\
         \x20   22:24:23 [core] session /data/games/overcooked_2/sessions/20261129-112423/session.json from launcher \
         1.10.75, 1 addon(s)\n\
         \x20   22:24:53 [core] in Steam lobby 109775240000000001 as host\n\
         \x20   22:25:10 [core] holding the load of s_dlc_01 until every Swofty player has the level\n\
         \x20   22:25:20 [core] warning: Sam didn't confirm the level was dropped; loading s_dlc_01 anyway\n\
         \x20   22:25:21 [core] sent the held load of s_dlc_01\n",
        "\n  player.log exceptions (1 kind(s), 2 in all)\n\
         \x20   NullReferenceException: Object reference not set to an instance of an object (2 times)\n",
        "\n  Earlier sessions\n\
         \x20   20261128-080000  started 2026-11-28 08:00:00 UTC  core 0.3.0, 1 loaded (t.cafe), 1 failed, main menu reached\n\
         \x20   20261127-080000  started 2026-11-27 08:00:00 UTC  core 0.3.0, 1 loaded (t.cafe), 1 failed, main menu reached\n",
    ] {
        assert!(section.contains(want), "{want} missing from:\n{section}");
    }
    assert!(!section.contains("output.log"), "{section}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_big_player_log_keeps_its_start_and_end_and_says_it_was_cut() {
    let root = tmp("oc2-big");
    let (store, game) = fake_data(&root);
    let dir = store.root.join("games/overcooked_2/sessions/20261001-080000");
    let lines: String = (0..200_000)
        .map(|i| format!("player line {i:06} from Unity\n"))
        .collect();
    assert!(lines.len() as u64 > 2 * PLAYER_LOG_CAP);
    put(&dir.join("player.log"), &lines);
    put(
        &dir.join("output.log"),
        "[Swofty] Swofty Core could not start: System.IO.FileNotFoundException: Swofty.Overcooked2.Std\n",
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let log = bundle
        .entries
        .iter()
        .find(|e| e.path == "overcooked_2/sessions/20261001-080000/player.log")
        .unwrap();
    assert!(log.data.len() as u64 <= PLAYER_LOG_CAP, "{}", log.data.len());
    let text = String::from_utf8(log.data.clone()).unwrap();
    assert!(
        text.starts_with("player line 000000 from Unity\n"),
        "{}",
        &text[..64]
    );
    assert!(text.ends_with("player line 199999 from Unity\n"));
    let gap = text
        .lines()
        .find(|l| l.starts_with("[swofty: left out "))
        .expect("a line where the log was cut");
    assert!(
        gap.ends_with(&format!("of {} here]", size(lines.len() as u64))),
        "{gap}"
    );
    let note = log.note.as_deref().unwrap();
    assert!(note.starts_with("first 64.0 KB and last "), "{note}");

    let summary = summary_of(&bundle);
    assert!(
        summary.contains("\nOvercooked 2     not found, newest session 2026-10-01 08:00:00 UTC\n"),
        "{summary}"
    );
    let at = summary.find("\nOvercooked 2\n").unwrap();
    assert!(
        summary.find("\nPerformance\n").unwrap() < at && at < summary.find("\nAddons\n").unwrap(),
        "F1 25 played last, so its sections come first:\n{summary}"
    );
    for want in [
        "\n  Copy Play uses   not found\n",
        "\n  session.json     could not be read: ",
        "\n  Core             no status.json: the core never got as far as loading the addons\n",
        "\n  Inbox, outbox    0 and 0 file(s) not handled yet\n",
        "\n  Installed        0 addon(s), 0 on (enabled.json)\n",
        "\n  core.log: none, so the core never started",
        "\n  output.log Swofty lines (1)\n\
         \x20   [Swofty] Swofty Core could not start: System.IO.FileNotFoundException: Swofty.Overcooked2.Std\n",
        "\n  player.log exceptions: none\n",
    ] {
        assert!(summary.contains(want), "{want} missing from:\n{summary}");
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_player_who_never_ran_overcooked_2_gets_one_line_about_it() {
    let root = tmp("oc2-none");
    let (store, game) = fake_data(&root);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    assert!(
        !bundle.entries.iter().any(|e| e.path.starts_with("overcooked_2/")),
        "{:?}",
        bundle.listing()
    );
    let summary = summary_of(&bundle);
    let lines: Vec<&str> = summary.lines().filter(|l| l.contains("Overcooked 2")).collect();
    assert_eq!(
        lines,
        ["Overcooked 2     not found, never started from the launcher"],
        "{summary}"
    );

    let mut found = report(&game);
    found.overcooked_2 = Some(steam_copy(Path::new("/games/Overcooked! 2")));
    let summary = summary_of(&Bundle::collect_with(&store, &found, Limits::default(), "x"));
    let lines: Vec<&str> = summary.lines().filter(|l| l.contains("Overcooked 2")).collect();
    assert_eq!(
        lines,
        [
            "Overcooked 2     found at /games/Overcooked! 2 (Steam build 12345), never started from the launcher"
        ],
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn an_overcooked_2_session_counts_as_a_game_session() {
    let root = tmp("oc2-session");
    let store = Store::new(root.join("data"));
    let none = "\nGame sessions    none found: no launch log in state/ and no session in sessions/\n";
    let collect = || {
        summary_of(&Bundle::collect_with(
            &store,
            &report(&root),
            Limits::default(),
            "x",
        ))
    };
    assert!(!has_session(&store));
    assert!(collect().contains(none), "{}", collect());
    put(
        &store
            .root
            .join("games/overcooked_2/sessions/20261129-112423/core.log"),
        OC2_CORE_LOG,
    );
    assert!(has_session(&store));
    assert!(!collect().contains("Game sessions"), "{}", collect());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_overcooked_2_copy_is_the_one_picked_else_the_first_found() {
    let info = &swofty_addon::game::OVERCOOKED_2;
    let copies = vec![steam_copy(Path::new("/a")), steam_copy(Path::new("/b"))];
    let pick = |p: Option<&str>| {
        crate::games::detect::play_copy(info, &copies, p.map(Path::new)).map(|f| f.dir.clone())
    };
    assert_eq!(pick(Some("/b")), Some(PathBuf::from("/b")));
    assert_eq!(pick(Some("/gone")), Some(PathBuf::from("/a")));
    assert_eq!(pick(None), Some(PathBuf::from("/a")));
    assert_eq!(crate::games::detect::play_copy(info, &[], None), None);
}

#[test]
fn bundles_f1_manager_24_addons_kept_files_sessions_and_the_unreal_log() {
    let root = tmp("f1m");
    let (store, game) = fake_data(&root);
    let f1m = store.root.join("games/f1_manager_24");
    put(
        &f1m.join("addons/t.livery/swofty.json"),
        r#"{"id":"t.livery","name":"Livery","version":"1.2.0","compat":{"game":"f1_manager_24"},"kind":"pak"}"#,
    );
    put(&f1m.join("addons/t.livery/paks/livery_P.pak"), "pak");
    put(&f1m.join("enabled.json"), r#"{"enabled":["t.livery"]}"#);
    let copy_dir = root.join("lib/steamapps/common/F1 Manager 2024");
    put(
        &f1m.join("applied.json"),
        serde_json::to_string(&json!({
            "game_dir": copy_dir,
            "files": [{"name": "zzzz_swofty_1_t.livery_livery_P.pak", "sha256": "ab"}],
            "inputs": "x",
        }))
        .unwrap(),
    );
    put(
        &f1m.join("sessions/20261212-201500/session.json"),
        serde_json::to_string(&json!({
            "launcher": "1.11.5",
            "game_dir": copy_dir,
            "started": 1,
            "addons": ["t.livery 1.2.0"],
            "applied": [],
        }))
        .unwrap(),
    );
    put(&copy_dir.join("F1Manager24.exe"), "MZ");
    put(
        &copy_dir.join("F1Manager24/Content/Paks/pakchunk0-Windows.pak"),
        "stock",
    );
    put(
        &copy_dir.join("F1Manager24/Content/Paks/~mods/zzzz_swofty_1_t.livery_livery_P.pak"),
        "pak",
    );
    let mut community = swofty_formats::unreal::pak::PakWriter::new("../../../");
    community.add(
        "F1Manager24/Content/UIGameface/js/config/RequireConfig.js",
        b"var require = { baseUrl: 'js/', paths: { mod: '../mod' } };".to_vec(),
    );
    std::fs::write(
        copy_dir.join("F1Manager24/Content/Paks/~mods/community_P.pak"),
        community.to_bytes().unwrap(),
    )
    .unwrap();
    let saved = root
        .join("lib/steamapps/compatdata/2591280/pfx/drive_c/users/steamuser/AppData/Local/F1Manager24/Saved");
    put(
        &saved.join("Logs/F1Manager24.log"),
        "LogInit: Display: Engine 5.1\n[2026.12.12-20.43.11:000][  0]LogRHI: Error: Out of video memory\n",
    );
    put(
        &saved.join("Crashes/UECC-Windows-0/CrashContext.runtime-xml"),
        "<FGenericCrashContext><ErrorMessage>an older crash</ErrorMessage></FGenericCrashContext>",
    );
    let older = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    std::fs::File::open(saved.join("Crashes/UECC-Windows-0"))
        .and_then(|f| f.set_modified(older))
        .ok();
    let context: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain(
            "<FGenericCrashContext><RuntimeProperties><ErrorMessage>Unhandled Exception: EXCEPTION_ACCESS_VIOLATION reading address 0x0000000000000010\n\n</ErrorMessage></RuntimeProperties></FGenericCrashContext>"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        )
        .collect();
    put(
        &saved.join("Crashes/UECC-Windows-1/CrashContext.runtime-xml"),
        context,
    );
    put(&saved.join("Crashes/UECC-Windows-1/UEMinidump.dmp"), "MDMP");
    put(&saved.join("Crashes/UECC-Windows-1/CrashReportClient.ini"), "[x]");
    put(
        &saved.join("Swofty/loader.log"),
        "00:00:00.000 armed: race.read\n",
    );
    put(
        &saved.join("Swofty/native.log"),
        "00:00:01.000 race.read: unavailable: ue.objects\n",
    );
    put(&saved.join("Swofty/notes.txt"), "not a log");
    put(&saved.join("Swofty/crash-context.1.log"), "record 1\n");
    put(
        &saved.join("Swofty/looks-guard.json"),
        "{\"state\":\"applied\",\"strikes\":0,\"cool\":0,\"at_ms\":1}",
    );
    put(&saved.join("Swofty/looks-fault.flag"), "");
    let mut found = report(&game);
    found.f1_manager_24 = Some(crate::games::Found {
        game: crate::game::GameId::F1Manager24,
        dir: copy_dir.clone(),
        store: Some(crate::game::StoreId::Steam { app_id: 2_591_280 }),
        build_id: Some(777),
    });
    let bundle = Bundle::collect_with(&store, &found, Limits::default(), "x");
    let listing: BTreeSet<String> = bundle
        .entries
        .iter()
        .map(|e| e.path.clone())
        .filter(|p| p.starts_with("f1_manager_24/"))
        .collect();
    let mut want: BTreeSet<String> = [
        "f1_manager_24/addons.json",
        "f1_manager_24/applied.json",
        "f1_manager_24/native/win64-listing.txt",
        "f1_manager_24/sessions/20261212-201500/session.json",
    ]
    .map(String::from)
    .into();
    if cfg!(not(windows)) {
        want.insert("f1_manager_24/logs/F1Manager24.log".into());
        want.insert("f1_manager_24/crash/UECC-Windows-1/CrashContext.runtime-xml".into());
        want.insert("f1_manager_24/crash/UECC-Windows-1/UEMinidump.dmp".into());
        want.insert("f1_manager_24/native/crash-context.1.log".into());
        want.insert("f1_manager_24/native/loader.log".into());
        want.insert("f1_manager_24/native/looks-guard.json".into());
        want.insert("f1_manager_24/native/native.log".into());
    }
    assert_eq!(listing, want);
    // A session file that alone fills the bundle leaves the crash files whole.
    put(
        &store
            .root
            .join("games/f1_manager_24/sessions/20261212-201500/big.log"),
        "x\n".repeat(200_000),
    );
    let limits = Limits {
        total: 100_000,
        ..Limits::default()
    };
    let full = Bundle::collect_with(&store, &found, limits, "x");
    if cfg!(not(windows)) {
        for path in [
            "f1_manager_24/crash/UECC-Windows-1/CrashContext.runtime-xml",
            "f1_manager_24/native/crash-context.1.log",
        ] {
            let of = |b: &Bundle| b.entries.iter().find(|e| e.path == path).map(|e| e.data.clone());
            assert!(of(&bundle).is_some(), "{path}");
            assert_eq!(of(&full), of(&bundle), "{path}");
        }
    }
    let addons: Value = serde_json::from_slice(
        &bundle
            .entries
            .iter()
            .find(|e| e.path == "f1_manager_24/addons.json")
            .unwrap()
            .data,
    )
    .unwrap();
    assert_eq!(addons["installed"][0]["kinds"], json!(["pak"]));
    assert_eq!(addons["enabled"], json!(["t.livery"]));
    let summary = summary_of(&bundle);
    let mut wants = vec![
        format!(
            "\nF1 Manager 2024  found at {} (Steam build 777), newest session 2026-12-12 20:15:00 UTC\n",
            shown(&copy_dir)
        ),
        "\n  Addons on        1: t.livery 1.2.0\n".to_owned(),
        "\n  Files kept       1 in F1Manager24/Content/Paks/~mods (applied.json): zzzz_swofty_1_t.livery_livery_P.pak\n"
            .to_owned(),
        "\n  Player's paks    1: ~mods/community_P.pak\n".to_owned(),
        "\n  Over Std's files ~mods/community_P.pak (mount order 103) has js/config/RequireConfig.js; Swofty Std's loader \
         zzzz_swofty_loader_9999_P.pak is mount order 1000001 in Saved/Paks, older launchers put it in zzzz_swofty_P.pak at 101\n"
            .to_owned(),
        "\n  Installed        1 addon(s), 1 on (enabled.json): Livery 1.2.0 (t.livery)\n".to_owned(),
    ];
    if cfg!(not(windows)) {
        wants.push("\n    [2026.12.12-20.43.11:000][  0]LogRHI: Error: Out of video memory\n".to_owned());
        wants.push("\n  Newest crash     UECC-Windows-1 at ".to_owned());
        wants.push(", 2 report(s) in Saved/Crashes (f1_manager_24/crash/)\n".to_owned());
        wants.push(
            "\n  Crash message    Unhandled Exception: EXCEPTION_ACCESS_VIOLATION reading address 0x0000000000000010\n"
                .to_owned(),
        );
    }
    for want in &wants {
        assert!(summary.contains(want.as_str()), "{want} missing from:\n{summary}");
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn an_f1_manager_24_crash_played_last_keeps_its_minidump_when_f1_25_logs_fill_the_budget() {
    let root = tmp("f1m-dump-first");
    let (store, game) = fake_data(&root);
    put(
        &store.root.join("sessions/20261020-090000/loader.log"),
        String::from_utf8(vec![b'a'; 3 << 20]).unwrap(),
    );
    let f1m = store.root.join("games/f1_manager_24");
    let copy_dir = root.join("lib/steamapps/common/F1 Manager 2024");
    put(&copy_dir.join("F1Manager24.exe"), "MZ");
    put(
        &f1m.join("sessions/20261214-111817/session.json"),
        serde_json::to_string(
            &json!({"launcher": "1.12.0", "game_dir": copy_dir, "started": 1, "addons": [], "applied": []}),
        )
        .unwrap(),
    );
    let saved = root
        .join("lib/steamapps/compatdata/2591280/pfx/drive_c/users/steamuser/AppData/Local/F1Manager24/Saved");
    put(
        &saved.join("Crashes/UECC-Windows-1/CrashContext.runtime-xml"),
        "<FGenericCrashContext><ErrorMessage>Unhandled Exception</ErrorMessage></FGenericCrashContext>",
    );
    put(
        &saved.join("Crashes/UECC-Windows-1/UEMinidump.dmp"),
        noise(300_000, 9),
    );
    let mut found = report(&game);
    found.f1_manager_24 = Some(crate::games::Found {
        game: crate::game::GameId::F1Manager24,
        dir: copy_dir,
        store: Some(crate::game::StoreId::Steam { app_id: 2_591_280 }),
        build_id: Some(777),
    });
    let limits = Limits {
        file: FILE_CAP,
        total: 1 << 20,
        ..Limits::default()
    };
    let bundle = Bundle::collect_with(&store, &found, limits, "x");
    let names: Vec<_> = bundle.entries.iter().map(|e| e.path.clone()).collect();
    if cfg!(not(windows)) {
        assert!(
            names.contains(&"f1_manager_24/crash/UECC-Windows-1/UEMinidump.dmp".to_string()),
            "{names:?}"
        );
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn bundles_the_notes_of_refused_multiplayer_uploads_and_never_their_saves() {
    let root = tmp("f1m-rejected");
    let (store, game) = fake_data(&root);
    let rejected = store.root.join("games/f1_manager_24/mp/rejected");
    for i in 0..7 {
        put(
            &rejected.join(format!("100{i}-000001-user-stale.json")),
            format!(r#"{{"user":"u{i}","at":{i},"code":"stale","why":"old"}}"#),
        );
        put(&rejected.join(format!("100{i}-000001-user-stale.sav")), "SAVE");
    }
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let listing: Vec<String> = bundle
        .entries
        .iter()
        .map(|e| e.path.clone())
        .filter(|p| p.starts_with("f1_manager_24/rejected/"))
        .collect();
    assert_eq!(listing.len(), 5, "{listing:?}");
    assert!(listing.iter().all(|p| p.ends_with(".json")), "{listing:?}");
    assert!(listing.iter().any(|p| p.contains("1006-")));
    assert!(!listing.iter().any(|p| p.contains("1001-")));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn bundles_the_two_newest_live_session_logs_and_the_launch_trace() {
    let root = tmp("f1m-live-logs");
    let (store, game) = fake_data(&root);
    let mp = store.root.join("games/f1_manager_24/mp");
    let base = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 24 * 60 * 60);
    for (i, name) in ["old", "mid", "new"].iter().enumerate() {
        let path = mp.join(format!("live/{name}.jsonl"));
        put(&path, format!(r#"{{"at":{i},"kind":"event"}}"#));
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(base + std::time::Duration::from_secs(60 * i as u64))
            .unwrap();
    }
    put(&mp.join("launch-trace.log"), "1 hub: launcher asks create\n");
    put(&mp.join("launch-trace.1.log"), "1 loadGame save0\n");
    put(&mp.join("launch-trace.3.log"), "1 loadGame save0\n");
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let names: Vec<&str> = bundle.entries.iter().map(|e| e.path.as_str()).collect();
    assert!(names.contains(&"f1_manager_24/live/new.jsonl"), "{names:?}");
    assert!(names.contains(&"f1_manager_24/live/mid.jsonl"), "{names:?}");
    assert!(!names.contains(&"f1_manager_24/live/old.jsonl"), "{names:?}");
    for trace in ["launch-trace.log", "launch-trace.1.log", "launch-trace.3.log"] {
        let name = format!("f1_manager_24/{trace}");
        assert!(names.contains(&name.as_str()), "{name}: {names:?}");
    }
    std::fs::remove_dir_all(&root).ok();
}

/// One line of each kind [`ROOM_LINES`] names, as the module writes them.
const ROOM_SAID: [&str; 36] = [
    r#"{"at_ms":1,"dir":"received","from":"a","msg":{"car":4,"command":"release","id":7,"kind":"command","second":2.5}}"#,
    r#"{"at_ms":2,"dir":"sent","msg":{"id":7,"kind":"command_result","reason":null,"status":"ok"},"to":"a"}"#,
    r#"{"at_ms":3,"data":{"car":5,"command":"pit"},"dir":"event","event":"race.local_command"}"#,
    r#"{"at_ms":4,"dir":"notice","notice":{"kind":"stuck","text":"x"}}"#,
    r#"{"at_ms":5,"dir":"sent","msg":{"kind":"notice","notice":{"text":"x"}},"to":"all"}"#,
    r#"{"at_ms":6,"dir":"sent","msg":{"kind":"starting","stage":4},"to":"all"}"#,
    r#"{"at_ms":7,"dir":"sent","msg":{"kind":"session","session":{}},"to":"all"}"#,
    r#"{"at_ms":8,"dir":"sent","msg":{"kind":"session_end","session":{}},"to":"all"}"#,
    r#"{"at_ms":9,"dir":"sent","msg":{"kind":"stage","past":false,"stage":5},"to":"all"}"#,
    r#"{"at_ms":10,"dir":"sent","msg":{"day":45340,"kind":"career","round":3},"to":"all"}"#,
    r#"{"at_ms":11,"dir":"received","from":"a","msg":{"kind":"bye"}}"#,
    r#"{"at_ms":12,"data":{},"dir":"event","event":"state_changed"}"#,
    r#"{"at_ms":13,"data":{},"dir":"event","event":"weekend_stage_changed"}"#,
    r#"{"at_ms":14,"data":{},"dir":"event","event":"session_ended"}"#,
    r#"{"at_ms":15,"data":{},"dir":"event","event":"day_advanced"}"#,
    r#"{"at_ms":16,"counts":true,"dir":"press","loaded":true,"stage":5,"why":null}"#,
    r#"{"at_ms":17,"dir":"received","from":"a","msg":{"kind":"ready","stage":5}}"#,
    r#"{"at_ms":18,"dir":"received","from":"a","msg":{"kind":"unready"}}"#,
    r#"{"at_ms":19,"dir":"sent","msg":{"kind":"blocked","why":"x"},"to":"a"}"#,
    r#"{"at_ms":20,"dir":"sent","msg":{"kind":"stale","round":3},"to":"a"}"#,
    r#"{"at_ms":21,"data":{},"dir":"event","event":"session_started"}"#,
    r#"{"at_ms":22,"dir":"event","event":"continue_pressed"}"#,
    r#"{"at_ms":23,"data":{"why":"x"},"dir":"emit","event":"gate.drop"}"#,
    r#"{"at_ms":24,"dir":"serve","status":"ok"}"#,
    r#"{"at_ms":25,"dir":"link","lost":"a","permitted":false}"#,
    r#"{"also_failed":0,"at_ms":26,"dir":"send_error","error":"x","to":"a"}"#,
    r#"{"at_ms":27,"dir":"read_timeout"}"#,
    r#"{"after_s":30,"at_ms":28,"dir":"late","id":1}"#,
    r#"{"at_ms":29,"career":"waits","dir":"hold","held_ms":0,"screen":"career","settled_ms":0}"#,
    r#"{"at_ms":30,"day":45341,"dir":"day","how":"load","ms":900}"#,
    r#"{"at_ms":31,"dir":"unsent","next":45342,"since":45341,"tables":["Finance_TeamBalance"]}"#,
    r#"{"at_ms":32,"dir":"ai","spent":1,"undone":0}"#,
    r#"{"args":{},"at_ms":33,"capability":"career.live","dir":"call","id":4,"method":"import"}"#,
    r#"{"args":{"teams":[1]},"at_ms":34,"capability":"career.humans","dir":"call","id":2,"method":"set_human_teams"}"#,
    r#"{"at_ms":35,"dir":"answer","id":4,"status":{"reason":"the game is loading","status":"busy"}}"#,
    r#"{"at_ms":36,"car":0,"damage":0,"dir":"car","fuel":85.6,"lap":4.74,"lap_fuel":null,"pit":0,"why":"minute"}"#,
];

#[test]
fn a_flood_of_orders_or_refusals_leaves_the_course_of_the_room_its_place() {
    let dir = tmp("f1m-room-course");
    let path = dir.join("room.jsonl");
    let (order, refusal) = (ROOM_SAID[0], ROOM_SAID[34]);
    let course = &ROOM_SAID[3..34];
    let lines = room_log(40_000, |i| match i {
        20_000.. if i < 20_000 + course.len() => Some(course[i - 20_000].to_owned()),
        _ if i % 3 == 0 => Some(order.to_owned()),
        _ if i % 3 == 1 => Some(refusal.to_owned()),
        _ => None,
    });
    put(&path, lines.concat());
    for cap in [40_000, 1 << 20, 5 << 20] {
        let (data, ..) = read_cut_within(&path, cap, 4096, SCAN, &ROOM_LINES).unwrap();
        assert!(data.len() as u64 <= cap, "{} over {cap}", data.len());
        let text = String::from_utf8(data).unwrap();
        for line in course {
            assert!(text.contains(line), "{cap}: {line}");
        }
        assert!(text.contains("limit for the room's orders was reached"), "{cap}");
        assert!(
            text.contains("limit for the game's refusals was reached"),
            "{cap}"
        );
        assert!(!text.contains("limit for the room's lines was reached"), "{cap}");
        assert!(text.ends_with(lines.last().unwrap()));
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_newest_room_logs_get_only_the_room_the_other_files_leave() {
    let root = tmp("f1m-room-room");
    let (store, game) = fake_data(&root);
    let f1m = store.root.join("games/f1_manager_24");
    put(&f1m.join("sessions/20261225-090000/exit_code"), "0\n");
    put(&f1m.join("mp/live/room.jsonl"), room_log(4000, |_| None).concat());
    let whole = std::fs::metadata(f1m.join("mp/live/room.jsonl")).unwrap().len();
    let collect = |total: u64| {
        let limits = Limits {
            total,
            ..Limits::default()
        };
        Bundle::collect_with(&store, &report(&game), limits, "x")
    };
    let sizes = |bundle: &Bundle| -> Vec<(String, u64)> {
        bundle
            .entries
            .iter()
            .filter(|e| e.path != "summary.txt")
            .map(|e| (e.path.clone(), e.data.len() as u64))
            .collect()
    };
    let room = "f1_manager_24/live/room.jsonl";
    let ample = sizes(&collect(super::TOTAL_CAP));
    let others: u64 = ample.iter().filter(|(p, _)| p != room).map(|(_, n)| n).sum();
    assert_eq!(ample.iter().find(|(p, _)| p == room).unwrap().1, whole);
    for spare in [1 << 20, 2 << 20] {
        let bundle = collect(others + spare);
        let tight = sizes(&bundle);
        let names = |s: &[(String, u64)]| s.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>();
        assert_eq!(names(&tight), names(&ample), "{spare}");
        for ((path, n), (_, full)) in tight.iter().zip(&ample) {
            match path == room {
                true => assert!(*n <= spare && *n > spare - (8 << 10), "{spare}: {n}"),
                false => assert_eq!(n, full, "{spare}: {path}"),
            }
        }
    }
    std::fs::remove_dir_all(&root).ok();
}

/// A long room's log of `boards` boards, with `said` at the places it names.
fn room_log(boards: usize, said: impl Fn(usize) -> Option<String>) -> Vec<String> {
    let filler = "x".repeat(900);
    (0..boards)
        .map(|i| {
            said(i).unwrap_or_else(|| {
                format!(
                    r#"{{"at_ms":{i},"dir":"sent","msg":{{"board":{{"command":null,"x":"{filler}"}},"kind":"board"}}}}"#
                )
            }) + "\n"
        })
        .collect()
}

#[test]
fn a_cut_room_log_keeps_the_orders_and_the_course_of_the_part_it_leaves_out() {
    for needle in ROOM_LINES.iter().flat_map(|g| g.lines) {
        assert_eq!(
            ROOM_SAID.iter().filter(|l| l.contains(needle)).count(),
            1,
            "{needle}"
        );
    }
    let root = tmp("f1m-room-lines");
    let (store, game) = fake_data(&root);
    let lines = room_log(9000, |i| {
        (i >= 500 && i % 50 == 0)
            .then(|| ROOM_SAID.get(i / 50 - 10))
            .flatten()
            .map(|l| (*l).to_owned())
    });
    put(
        &store.root.join("games/f1_manager_24/mp/live/room.jsonl"),
        lines.concat(),
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let sent = bundle
        .entries
        .iter()
        .find(|e| e.path == "f1_manager_24/live/room.jsonl")
        .unwrap();
    assert!(sent.data.len() <= 5 << 20, "{}", sent.data.len());
    assert!(
        sent.data.len() > (5 << 20) - (8 << 10),
        "the few kept lines cost the log's end no more than their own room: {}",
        sent.data.len()
    );
    let text = std::str::from_utf8(&sent.data).unwrap();
    assert!(text.starts_with(lines[0].as_str()));
    assert!(text.ends_with(lines.last().unwrap()));
    assert!(text.contains(
        "[swofty: 36 line(s) from the part left out, kept for known problems and the room's orders, notices \
         and stages]\n"
    ));
    let kept: Vec<&str> = kept_for_known_problems(text)
        .iter()
        .map(|l| l.trim_end())
        .collect();
    assert_eq!(kept, ROOM_SAID);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_room_log_full_of_orders_stays_within_its_limit_and_keeps_its_known_problems() {
    let dir = tmp("f1m-room-lines-cap");
    let path = dir.join("room.jsonl");
    let order = ROOM_SAID[0].to_owned();
    let mut lines = room_log(12_000, |i| (i % 2 == 0).then(|| order.clone()));
    lines[5001] = TYRE_LINE.to_owned();
    put(&path, lines.concat());
    for cap in [40_000, 1 << 20] {
        let (data, ..) = read_cut_within(&path, cap, 4096, SCAN, &ROOM_LINES).unwrap();
        assert!(data.len() as u64 <= cap, "{} over {cap}", data.len());
        let text = String::from_utf8(data).unwrap();
        let kept = kept_for_known_problems(&text);
        let orders: usize = kept.iter().filter(|l| **l != TYRE_LINE).map(|l| l.len()).sum();
        assert!(orders > 0 && orders as u64 <= ROOM_KEEP, "{cap}: {orders}");
        assert_eq!(kept.iter().filter(|l| **l == TYRE_LINE).count(), 1, "{cap}");
        assert!(text.contains("limit for the room's orders was reached"), "{cap}");
        assert!(text.ends_with(lines.last().unwrap()));
    }
    let (data, ..) = read_cut_within(&path, 40_000, 4096, SCAN, &[]).unwrap();
    let text = String::from_utf8(data).unwrap();
    assert_eq!(
        kept_for_known_problems(&text),
        [TYRE_LINE],
        "another log keeps no such lines"
    );
}

#[test]
fn a_set_up_said_again_and_again_leaves_the_race_of_a_cut_room_log_its_place() {
    let dir = tmp("f1m-room-resent");
    let path = dir.join("room.jsonl");
    let practice = |i: usize| match i % 3 {
        0 => format!(
            r#"{{"at_ms":{i},"dir":"received","from":"a","msg":{{"args":{{"fuel":5.5}},"car":8,"command":"car_setup","id":{i},"kind":"command","stage":5}}}}"#
        ),
        1 => format!(
            r#"{{"at_ms":{i},"dir":"sent","msg":{{"id":{i},"kind":"command_result","reason":"a later order took its place","result":null,"status":"replaced"}},"to":"a"}}"#
        ),
        _ => format!(
            r#"{{"args":{{"fuel":5.5}},"at_ms":{i},"car":8,"command":"car_setup","dir":"event","event":"race.local_command"}}"#
        ),
    };
    let race = r#"{"at_ms":9000,"dir":"received","from":"a","msg":{"args":{"fuel":101.5},"car":8,"command":"car_setup","id":9000,"kind":"command","stage":9}}"#;
    let car = r#"{"at_ms":9001,"car":8,"dir":"car","fuel":98.5,"lap":0.5,"why":"minute"}"#;
    let lines = room_log(12_000, |i| match i {
        1000..7000 => Some(practice(i)),
        7000 => Some(race.to_owned()),
        7001 => Some(car.to_owned()),
        _ => None,
    });
    put(&path, lines.concat());
    let (data, ..) = read_cut_within(&path, 1 << 20, 4096, SCAN, &ROOM_LINES).unwrap();
    let text = String::from_utf8(data).unwrap();
    let kept: Vec<&str> = kept_for_known_problems(&text)
        .iter()
        .map(|l| l.trim_end())
        .collect();
    assert_eq!(kept.len(), 5, "each repeated line once: {}", kept.len());
    assert_eq!(&kept[3..], [race, car]);
    assert!(!text.contains("more such lines were left out"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_set_up_changed_back_is_kept_in_a_cut_room_log() {
    let dir = tmp("f1m-room-changed-back");
    let path = dir.join("room.jsonl");
    let order = |i: usize, fuel: &str| {
        format!(
            r#"{{"at_ms":{i},"dir":"received","from":"a","msg":{{"args":{{"fuel":{fuel}}},"car":8,"command":"car_setup","id":{i},"kind":"command","stage":9}}}}"#
        )
    };
    let said = [order(1000, "101.5"), order(1001, "98.5"), order(1003, "101.5")];
    let lines = room_log(12_000, |i| match i {
        1000 | 1001 => Some(said[i - 1000].clone()),
        1002 => Some(order(i, "98.5")),
        1003 => Some(said[2].clone()),
        _ => None,
    });
    put(&path, lines.concat());
    let (data, ..) = read_cut_within(&path, 1 << 20, 4096, SCAN, &ROOM_LINES).unwrap();
    let text = String::from_utf8(data).unwrap();
    let kept: Vec<&str> = kept_for_known_problems(&text)
        .iter()
        .map(|l| l.trim_end())
        .collect();
    assert_eq!(kept, said);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn bundles_every_room_log_of_the_last_day_up_to_the_limit() {
    let root = tmp("f1m-day-of-rooms");
    let (store, game) = fake_data(&root);
    let f1m = store.root.join("games/f1_manager_24");
    put(&f1m.join("sessions/20261225-090000/exit_code"), "0\n");
    let live = f1m.join("mp/live");
    let room = |name: &str, hours: u64, text: &str| {
        let path = live.join(format!("{name}.jsonl"));
        put(&path, text);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 60 * 60))
            .unwrap();
    };
    let sent = || {
        let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
        let rooms: Vec<String> = bundle
            .entries
            .iter()
            .filter_map(|e| e.path.strip_prefix("f1_manager_24/live/"))
            .map(str::to_owned)
            .collect();
        (rooms, bundle)
    };
    room("d", 0, "{}");
    room("a", 1, "{}");
    room("b", 2, "{}");
    room("c", 3, r#"{"url":"http://127.0.0.1:4000/?t=0123456789abcdef"}"#);
    room("day-before", 25, "{}");
    let (rooms, bundle) = sent();
    assert_eq!(rooms, ["d.jsonl", "a.jsonl", "b.jsonl", "c.jsonl"]);
    assert_eq!(
        entry(&bundle.zip().unwrap(), "f1_manager_24/live/c.jsonl"),
        r#"{"url":"http://127.0.0.1:4000/?t=[redacted]"}"#
    );
    let at = |start: &str| {
        bundle
            .entries
            .iter()
            .rposition(|e| e.path.starts_with(start))
            .unwrap()
    };
    assert!(at("f1_manager_24/live/a.jsonl") < at("sessions/"));
    assert!(at("f1_manager_24/live/b.jsonl") > at("sessions/"));
    let summary = summary_of(&bundle);
    assert!(!summary.contains("more room log(s)"), "{summary}");

    for i in 0..10 {
        room(&format!("big{i}"), 4 + i, &"x".repeat(3 << 20));
    }
    let (rooms, bundle) = sent();
    let summary = summary_of(&bundle);
    let big: Vec<&str> = rooms
        .iter()
        .map(String::as_str)
        .filter(|r| r.starts_with("big"))
        .collect();
    assert_eq!(
        big,
        [
            "big0.jsonl",
            "big1.jsonl",
            "big2.jsonl",
            "big3.jsonl",
            "big4.jsonl",
            "big5.jsonl",
            "big6.jsonl"
        ]
    );
    assert!(
        summary.contains("3 more room log(s) of the last 24 hours, left out"),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_player_who_never_ran_f1_manager_24_gets_one_line_and_no_folder() {
    let root = tmp("f1m-none");
    let (store, game) = fake_data(&root);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    assert!(
        !bundle
            .entries
            .iter()
            .any(|e| e.path.starts_with("f1_manager_24/"))
    );
    let summary = summary_of(&bundle);
    let lines: Vec<&str> = summary
        .lines()
        .filter(|l| l.contains("F1 Manager 2024"))
        .collect();
    assert_eq!(
        lines,
        ["F1 Manager 2024  not found, never started from the launcher"],
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn bundles_f1_manager_24_ue4ss_mods_and_log_and_names_them_in_the_summary() {
    let root = tmp("f1m-ue4ss");
    let (store, game) = fake_data(&root);
    let f1m = store.root.join("games/f1_manager_24");
    let copy_dir = root.join("lib/steamapps/common/F1 Manager 2024");
    put(&copy_dir.join("F1Manager24.exe"), "MZ");
    put(
        &f1m.join("sessions/20261221-110000/session.json"),
        serde_json::to_string(
            &json!({"launcher": "1.12.62", "game_dir": copy_dir, "started": 1, "addons": [], "applied": []}),
        )
        .unwrap(),
    );
    let win64 = copy_dir.join("F1Manager24/Binaries/Win64");
    put(&win64.join("F1Manager24.exe"), "MZ");
    put(&win64.join("dwmapi.dll"), "MZ");
    put(&win64.join("ue4ss/UE4SS.dll"), "MZ");
    put(&win64.join("ue4ss/UE4SS.log"), "[UE4SS] Starting mods\n");
    put(
        &win64.join("ue4ss/Mods/mods.txt"),
        "; comment\nCarTweaks : 1\nBPModLoaderMod : 0\n",
    );
    let mut found = report(&game);
    found.f1_manager_24 = Some(crate::games::Found {
        game: crate::game::GameId::F1Manager24,
        dir: copy_dir.clone(),
        store: Some(crate::game::StoreId::Steam { app_id: 2_591_280 }),
        build_id: Some(777),
    });
    let bundle = Bundle::collect_with(&store, &found, Limits::default(), "x");
    let listing: BTreeSet<String> = bundle.entries.iter().map(|e| e.path.clone()).collect();
    assert!(listing.contains("f1_manager_24/ue4ss/mods.txt"), "{listing:?}");
    assert!(listing.contains("f1_manager_24/ue4ss/UE4SS.log"), "{listing:?}");
    let summary = summary_of(&bundle);
    let want = format!(
        "\n  UE4SS            in {} (dwmapi.dll loads it); mods on 1: CarTweaks; off 1: BPModLoaderMod\n",
        shown(&win64.join("ue4ss"))
    );
    assert!(summary.contains(&want), "{want} missing from:\n{summary}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn compares_two_logs_a_block_at_a_time() {
    let dir = tmp("same-blocks");
    let (a, b) = (dir.join("a.log"), dir.join("b.log"));
    let mut data = noise(1000, 7);
    put(&a, &data);
    put(&b, &data);
    assert!(same_contents_by(&a, &b, 16));
    *data.last_mut().unwrap() ^= 1;
    put(&b, &data);
    assert!(!same_contents_by(&a, &b, 16));
    data.pop();
    put(&b, &data);
    assert!(!same_contents_by(&a, &b, 16));
    assert!(!same_contents_by(&a, &dir.join("none.log"), 16));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_log_that_grew_past_the_length_compared_is_different() {
    let (kept, grown) = (b"one line\n".as_slice(), b"one line\nanother\n".as_slice());
    let len = kept.len() as u64;
    assert!(same_to_end(kept, kept, len, 4).unwrap());
    assert!(!same_to_end(grown, kept, len, 4).unwrap());
    assert!(!same_to_end(kept, grown, len, 4).unwrap());
    assert!(!same_to_end(grown, grown, len, 4).unwrap());
}

#[test]
fn a_log_without_line_breaks_is_searched_within_the_limits() {
    let dir = tmp("no-breaks");
    let path = dir.join("loader.log");
    put(&path, "x".repeat(8000));
    let within = |line, bytes| {
        let scan = Scan { line, bytes };
        read_cut_within(&path, 1024, 128, scan, &[]).unwrap()
    };
    let (data, _, missed) = within(64, 1 << 20);
    assert!(data.len() <= 1024);
    assert_eq!(
        missed,
        Missed {
            long_lines: 1,
            bytes: 0
        }
    );
    let (_, _, missed) = within(64, 1000);
    assert!(missed.bytes > 6000, "{missed:?}");
    assert!(missed.note().unwrap().contains("not searched for known problems"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn files_not_reached_in_time_are_left_out_and_named() {
    let root = tmp("late");
    let (store, game) = fake_data(&root);
    put(&store.root.join("state/launcher-run.log"), "a line\n");
    let limits = Limits {
        time: std::time::Duration::ZERO,
        ..Limits::default()
    };
    let bundle = Bundle::collect_with(&store, &report(&game), limits, "x");
    assert!(!bundle.entries.iter().any(|e| e.path == "state/launcher-run.log"));
    let summary = String::from_utf8(bundle.entries[0].data.clone()).unwrap();
    assert!(summary.contains("collecting took longer than 0 s"), "{summary}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_report_without_the_hud_layout_file_says_so() {
    let root = tmp("no-hud-layout");
    let (store, game) = fake_data(&root);
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let summary = summary_of(&bundle);
    assert!(
        summary.contains("HUD layout file  not found in the game's Documents folder\n"),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(not(windows))]
#[test]
fn a_report_carries_the_hud_layout_file_from_the_games_prefix() {
    let root = tmp("hud-layout");
    let (store, game) = fake_data(&root);
    let prefix = root.join("prefix");
    put(&prefix.join("user.reg"), "");
    let xml = r#"<HudConfigSets version="1"><HudConfigSet><HudElements>
        <HudElement key="647083312" enabled="true" opacity="1.000000" />
        <HudElement key="647083313" enabled="false" opacity="1.000000" />
    </HudElements></HudConfigSet></HudConfigSets>"#;
    put(
        &prefix
            .join("drive_c/users/steamuser/Documents/My Games/F1 25/hud_customisation/hud_customisation.xml"),
        xml,
    );
    put(
        &store.root.join("config.json"),
        serde_json::json!({ "launch": { "ea_prefix": prefix } }).to_string(),
    );
    let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
    let sent = bundle
        .entries
        .iter()
        .find(|e| e.path == "hud_customisation/hud_customisation.xml")
        .unwrap();
    assert_eq!(sent.data, xml.as_bytes());
    let summary = summary_of(&bundle);
    assert!(
        summary.contains(
            "HUD layout file  linked speed dials differ: race: dial_f1 on at 1.00, but dial_f2 off at 1.00\n"
        ),
        "{summary}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(not(windows))]
#[test]
fn a_hud_layout_file_too_big_or_linked_is_not_called_missing() {
    let root = tmp("hud-layout-left-out");
    let (store, game) = fake_data(&root);
    let prefix = root.join("prefix");
    put(&prefix.join("user.reg"), "");
    put(
        &store.root.join("config.json"),
        serde_json::json!({ "launch": { "ea_prefix": prefix } }).to_string(),
    );
    let file = prefix
        .join("drive_c/users/steamuser/Documents/My Games/F1 25/hud_customisation/hud_customisation.xml");
    let left_out = |why: &str| {
        let bundle = Bundle::collect_with(&store, &report(&game), Limits::default(), "x");
        assert!(bundle.entries.iter().all(|e| e.path != super::hud::ENTRY));
        let summary = summary_of(&bundle);
        assert!(
            summary.contains(&format!("HUD layout file  there, but not sent: {why}")),
            "{summary}"
        );
    };
    put(&file, " ".repeat((super::hud::CAP + 1) as usize));
    left_out("too big to send");
    std::fs::remove_file(&file).unwrap();
    put(&root.join("elsewhere.xml"), "<HudConfigSets />");
    std::os::unix::fs::symlink(root.join("elsewhere.xml"), &file).unwrap();
    left_out("a link or not a file");
    std::fs::remove_dir_all(&root).ok();
}
