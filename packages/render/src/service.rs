//! The render service: a thread in `swofty run`, the process that follows the game. It reads the gate every 50 ms
//! while a job waits or renders, and stops (killing any render) when dropped, as when the game exits. One service
//! renders per data folder: a second `swofty run` on it doesn't start one.

use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::Paths;
use crate::gate::{Gate, Inputs};
use crate::process::{self, ProcessSpawner};
use crate::protocol::Start;
use crate::supervisor::{Config, Host, Spawn, Supervisor};

/// How often the gate is read while a job waits or renders.
pub const TICK: Duration = Duration::from_millis(50);

pub struct Options {
    /// The launcher data folder.
    pub data: PathBuf,
    /// The folders of the add-ons installed and enabled in the running profile, by id.
    pub addons: HashMap<String, PathBuf>,
    /// A path as the game sees it (`Z:\…` under Proton).
    pub game_path: fn(&Path) -> String,
    /// A render host to use instead of the one beside the running program.
    pub host: Option<PathBuf>,
}

pub struct Service {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// Released after the thread ends, so the next service never meets this one's render process.
    _lock: File,
}

impl Service {
    /// Starts the service, unless another process already runs one for this data folder (`WouldBlock`).
    pub fn start(options: Options) -> io::Result<Self> {
        let lock = lock(&Paths::new(&options.data))?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("render-service".into())
            .spawn(move || run(options, &flag))?;
        Ok(Self {
            stop,
            thread: Some(thread),
            _lock: lock,
        })
    }
}

/// The data folder's service lock, held until the file is closed.
fn lock(paths: &Paths) -> io::Result<File> {
    let path = paths.service_lock();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = crate::file::no_follow(
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false),
    )
    .open(&path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "another `swofty run` renders for this data folder",
        )),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct NoHost(String);

impl Spawn for NoHost {
    fn spawn(&mut self, _start: &Start) -> Result<Box<dyn Host>, String> {
        Err(self.0.clone())
    }
}

/// The gate and the memory numbers now.
pub fn inputs(paths: &Paths) -> Inputs {
    let gate = Gate::read(&paths.gate());
    Inputs {
        gate,
        now_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64),
        gpu_free: gate.and_then(|g| g.gpu_headroom()),
        ram_free: crate::memory::available(),
    }
}

fn run(options: Options, stop: &AtomicBool) {
    let paths = Paths::new(&options.data);
    let (spawn, unavailable): (Box<dyn Spawn>, Option<String>) =
        match process::locate(&options.data, options.host.as_deref()) {
            Ok(located) => (
                Box::new(ProcessSpawner {
                    located,
                    paths: paths.clone(),
                }),
                None,
            ),
            Err(why) => (Box::new(NoHost(why.clone())), Some(why)),
        };
    let addons = options.addons;
    let config = Config {
        paths: paths.clone(),
        addons: Box::new(move |id| addons.get(id).cloned()),
        game_path: options.game_path,
        unavailable,
    };
    let mut supervisor = Supervisor::new(config, spawn, Box::new(Instant::now));
    while !stop.load(Ordering::Relaxed) {
        let now = if supervisor.busy() {
            inputs(&paths)
        } else {
            Inputs::default()
        };
        supervisor.tick(&now);
        if supervisor.rendering() {
            supervisor.pump(TICK);
        } else {
            std::thread::sleep(TICK);
        }
    }
    supervisor.shutdown("stop: the game closed");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::{COVERABLE, GIB, VIEW_KNOWN};
    use crate::testing::TempDir;

    #[test]
    fn inputs_come_from_the_gate_file() {
        let dir = TempDir::new("service-inputs");
        let paths = Paths::new(dir.path());
        assert_eq!(inputs(&paths).gate, None);
        assert_eq!(inputs(&paths).gpu_free, None);
        let gate = Gate {
            pid: 9,
            seq: 3,
            written_ms: 1,
            flags: VIEW_KNOWN | COVERABLE,
            held_ms: 6000,
            gpu_budget: 10 * GIB,
            gpu_usage: 3 * GIB,
            vendor: 0x1002,
            device: 0x744c,
        };
        std::fs::create_dir_all(paths.render()).unwrap();
        std::fs::write(paths.gate(), gate.to_bytes()).unwrap();
        let read = inputs(&paths);
        assert_eq!(read.gate, Some(gate));
        assert_eq!(read.gpu_free, Some(7 * GIB));
        assert!(read.now_ms > 1_700_000_000_000);
    }

    #[test]
    fn with_no_host_a_job_is_unavailable_and_the_service_stops_when_dropped() {
        let dir = TempDir::new("service-no-host");
        let data = dir.path().to_path_buf();
        let addon = data.join("addons/a.b");
        std::fs::create_dir_all(addon.join("web")).unwrap();
        std::fs::write(addon.join("web/index.html"), "x").unwrap();
        let paths = Paths::new(&data);
        std::fs::create_dir_all(paths.job_dir("a.b")).unwrap();
        let id = "0123456789abcdef0123456789abcdef";
        let job = serde_json::json!({"version": 1, "addon": "a.b", "job": id, "page": "web/index.html", "input": {}});
        std::fs::write(paths.job_file("a.b", id), job.to_string()).unwrap();
        let service = Service::start(Options {
            data: data.clone(),
            addons: HashMap::from([("a.b".to_owned(), addon)]),
            game_path: |p| p.display().to_string(),
            host: Some(data.join("no-such-host")),
        })
        .unwrap();
        let mut state = None;
        for _ in 0..100 {
            state = crate::state::read(&paths.state_file("a.b", id));
            if state.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(service);
        let state = state.expect("a state file");
        assert_eq!(state.state, crate::state::Phase::Unavailable);
        assert!(state.error.unwrap().starts_with("no render host"));
    }

    #[test]
    fn one_service_renders_per_data_folder() {
        let dir = TempDir::new("service-lock");
        let options = || Options {
            data: dir.path().to_path_buf(),
            addons: HashMap::new(),
            game_path: |p| p.display().to_string(),
            host: Some(dir.path().join("no-such-host")),
        };
        let first = Service::start(options()).unwrap();
        let second = Service::start(options())
            .err()
            .expect("a second service is refused");
        assert_eq!(second.kind(), io::ErrorKind::WouldBlock);
        drop(first);
        let third = Service::start(options()).expect("the lock goes with the first service");
        drop(third);
    }
}
