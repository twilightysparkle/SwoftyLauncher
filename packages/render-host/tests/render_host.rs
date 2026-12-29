//! The Windows render process, `swofty-launcher.exe render-host`, in a small program of its own, run as the render
//! service runs it: a job file, a gate that allows rendering, and WebView2 drawing a test page (`tests/render_page`)
//! into a pack. The page itself checks that the network, loopback, files and folders outside its own can't be reached.
#![cfg(windows)]

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use swofty_render::Paths;
use swofty_render::gate::{COVERABLE, GIB, Gate, VIEW_KNOWN};
use swofty_render::service::{Options, Service};
use swofty_render::state::{self, Phase};

const ADDON: &str = "swofty.render-test";
const JOB: &str = "0123456789abcdef0123456789abcdef";

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("swofty-render-host-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn host_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_render-host-test"))
}

fn host(data: &Path, stdin: Stdio) -> Child {
    Command::new(host_exe())
        .args(["render-host", "--data"])
        .arg(data)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

fn wait(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

fn start_line(root: &Path, parent: u32) -> String {
    format!(
        "{}\n",
        serde_json::json!({"op": "start", "root": root, "page": "index.html", "input": {"frames": 3}, "start": 0, "parent": parent})
    )
}

fn page_folder(data: &Path) -> PathBuf {
    let addon = data.join("addons").join(ADDON);
    std::fs::create_dir_all(&addon).unwrap();
    let page = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("render_page");
    for file in ["index.html", "page.js"] {
        std::fs::copy(page.join(file), addon.join(file)).unwrap();
    }
    std::fs::write(data.join("addons").join("secret.txt"), "secret").unwrap();
    addon
}

#[test]
fn the_host_ends_when_its_input_closes() {
    let dir = temp("closed");
    let mut child = host(&dir, Stdio::null());
    let status = wait(&mut child, Duration::from_secs(20)).expect("the host outlived its closed input");
    assert_eq!(status.code(), Some(0));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_host_ends_when_its_parent_is_gone() {
    let dir = temp("parent");
    let mut child = host(&dir, Stdio::piped());
    let mut stdin = child.stdin.take().unwrap();
    // A process id no process has.
    stdin
        .write_all(start_line(&dir, u32::MAX - 3).as_bytes())
        .unwrap();
    let status = wait(&mut child, Duration::from_secs(20)).expect("the host ran for a parent that is gone");
    assert_eq!(status.code(), Some(0));
    drop(stdin);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_host_ends_itself_when_the_heartbeat_stops() {
    let dir = temp("heartbeat");
    let addon = page_folder(&dir);
    let mut child = host(&dir, Stdio::piped());
    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(start_line(&addon, std::process::id()).as_bytes())
        .unwrap();
    let started = Instant::now();
    let status = wait(&mut child, Duration::from_secs(60)).expect("the host kept running with no heartbeat");
    assert_eq!(status.code(), Some(5), "ended by the heartbeat watchdog");
    assert!(started.elapsed() >= Duration::from_secs(5));
    drop(stdin);
    let _ = std::fs::remove_dir_all(dir);
}

/// Writes a gate that allows rendering every 100 ms, as the core does every 250 ms, until stopped.
fn open_gate(paths: &Paths, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    let gate_path = paths.gate();
    std::fs::create_dir_all(gate_path.parent().unwrap()).unwrap();
    std::thread::spawn(move || {
        let mut seq = 0;
        while !stop.load(Ordering::Relaxed) {
            seq += 1;
            let gate = Gate {
                pid: std::process::id(),
                seq,
                written_ms: SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64,
                flags: VIEW_KNOWN | COVERABLE,
                held_ms: 60_000,
                gpu_budget: 12 * GIB,
                gpu_usage: 2 * GIB,
                vendor: 0,
                device: 0,
            };
            let part = gate_path.with_extension("part");
            std::fs::write(&part, gate.to_bytes()).unwrap();
            let _ = std::fs::rename(part, &gate_path);
            std::thread::sleep(Duration::from_millis(100));
        }
    })
}

#[test]
fn a_job_renders_to_a_pack_in_webview2() {
    let data = temp("render");
    let paths = Paths::new(&data);
    let addon = page_folder(&data);
    std::fs::create_dir_all(paths.job_dir(ADDON)).unwrap();
    let job = serde_json::json!({"version": 1, "addon": ADDON, "job": JOB, "page": "index.html", "input": {"frames": 3}});
    std::fs::write(paths.job_file(ADDON, JOB), job.to_string()).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let gate = open_gate(&paths, stop.clone());
    let service = Service::start(Options {
        data: data.clone(),
        addons: HashMap::from([(ADDON.to_owned(), addon)]),
        game_path: |p| p.display().to_string(),
        host: Some(host_exe()),
    })
    .unwrap();
    let until = Instant::now() + Duration::from_secs(240);
    let mut last = None;
    while Instant::now() < until {
        last = state::read(&paths.state_file(ADDON, JOB));
        if last
            .as_ref()
            .is_some_and(|s| matches!(s.state, Phase::Done | Phase::Failed | Phase::Unavailable))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    drop(service);
    stop.store(true, Ordering::Relaxed);
    let _ = gate.join();
    let log = std::fs::read_to_string(paths.host_log()).unwrap_or_default();
    let stderr = std::fs::read_to_string(paths.host_stderr()).unwrap_or_default();
    let state = last.unwrap_or_else(|| panic!("no state file\n{log}\n{stderr}"));
    assert_eq!(state.state, Phase::Done, "{state:?}\n{log}\n{stderr}");
    assert_eq!((state.frame, state.frames), (3, 3));
    let pack = paths.pack(ADDON, JOB);
    assert_eq!(state.pack, Some(pack.display().to_string()));
    assert_eq!(swofty_render::pack::count(&pack), Some(3));
    // The run's line in host.log: the job object held the WebView2 processes while it rendered, and none after.
    let run = log
        .lines()
        .find(|l| l.contains(&format!(" done {ADDON}/{JOB}:")))
        .unwrap_or_else(|| panic!("no line for the run\n{log}"));
    let number_before = |label: &str| -> Option<u32> {
        let at = run.find(label)?;
        run[..at].rsplit(' ').next()?.parse().ok()
    };
    assert!(
        number_before(" processes at most").is_some_and(|n| n > 1),
        "{run}"
    );
    assert_eq!(number_before(" left after the kill"), Some(0), "{run}");
    let _ = std::fs::remove_dir_all(data);
}
