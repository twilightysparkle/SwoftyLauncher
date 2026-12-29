use super::*;
use crate::gate::{COVERABLE, GIB, Gate, ONLINE, PAUSED, VIEW_KNOWN};
use crate::testing::{TempDir, frame, jpeg};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

const ADDON: &str = "swofty.f1-broadcast-overlay";
const ID: &str = "0123456789abcdef0123456789abcdef";
const ID2: &str = "fedcba9876543210fedcba9876543210";
const GOLDEN: &[u8] = include_bytes!("../tests/fixtures/five-frames.swseq");

#[derive(Default)]
struct Shared {
    starts: Vec<Start>,
    queue: VecDeque<Recv>,
    alive: bool,
    kills: u32,
    beats: u32,
    refuse: Option<String>,
    /// Kills and memory reads, in order.
    calls: Vec<&'static str>,
    samples: u32,
    /// The process count before a kill; 0 after it.
    processes: Option<u32>,
    stderr: Option<String>,
}

struct FakeHost(Rc<RefCell<Shared>>);

impl Host for FakeHost {
    fn recv(&mut self, _wait: Duration) -> Recv {
        let mut s = self.0.borrow_mut();
        if !s.alive {
            return Recv::Gone;
        }
        s.queue.pop_front().unwrap_or(Recv::Idle)
    }

    fn beat(&mut self) -> bool {
        self.0.borrow_mut().beats += 1;
        true
    }

    fn kill(&mut self) {
        let mut s = self.0.borrow_mut();
        s.kills += 1;
        s.alive = false;
        s.queue.clear();
        s.calls.push("kill");
        s.processes = s.processes.map(|_| 0);
    }

    fn sample(&mut self) {
        self.0.borrow_mut().samples += 1;
    }

    fn processes(&mut self) -> Option<u32> {
        self.0.borrow().processes
    }

    fn peak_memory(&mut self) -> Option<u64> {
        self.0.borrow_mut().calls.push("peak");
        Some(7_000_000)
    }

    fn stderr_tail(&mut self) -> Option<String> {
        self.0.borrow().stderr.clone()
    }
}

struct FakeSpawn(Rc<RefCell<Shared>>);

impl Spawn for FakeSpawn {
    fn spawn(&mut self, start: &Start) -> Result<Box<dyn Host>, String> {
        let mut s = self.0.borrow_mut();
        if let Some(why) = &s.refuse {
            return Err(why.clone());
        }
        s.starts.push(start.clone());
        s.alive = true;
        if s.processes == Some(0) {
            s.processes = Some(5);
        }
        Ok(Box::new(FakeHost(self.0.clone())))
    }
}

fn game_path(path: &Path) -> String {
    format!("game:{}", path.display())
}

fn open_inputs() -> Inputs {
    let gate = Gate {
        pid: 1,
        seq: 1,
        written_ms: 5_000_000,
        flags: VIEW_KNOWN | COVERABLE,
        held_ms: 60_000,
        gpu_budget: 12 * GIB,
        gpu_usage: 4 * GIB,
        vendor: 0x10de,
        device: 0x2684,
    };
    Inputs {
        gate: Some(gate),
        now_ms: 5_000_100,
        gpu_free: gate.gpu_headroom(),
        ram_free: Some(20 * GIB),
    }
}

struct Harness {
    _dir: TempDir,
    paths: Paths,
    shared: Rc<RefCell<Shared>>,
    clock: Rc<Cell<Instant>>,
    sup: Supervisor,
    inputs: Inputs,
}

impl Harness {
    fn new(name: &str) -> Self {
        Self::with(name, None)
    }

    fn with(name: &str, unavailable: Option<String>) -> Self {
        let dir = TempDir::new(name);
        let paths = Paths::new(dir.path().join("data"));
        let addon = paths.data.join("addons").join(ADDON);
        std::fs::create_dir_all(addon.join("web")).unwrap();
        std::fs::write(addon.join("web/index.html"), "<!doctype html>").unwrap();
        let shared = Rc::new(RefCell::new(Shared::default()));
        let clock = Rc::new(Cell::new(Instant::now()));
        let sup = Self::supervisor(&paths, &shared, &clock, unavailable);
        Self {
            _dir: dir,
            paths,
            shared,
            clock,
            sup,
            inputs: open_inputs(),
        }
    }

    fn supervisor(
        paths: &Paths,
        shared: &Rc<RefCell<Shared>>,
        clock: &Rc<Cell<Instant>>,
        unavailable: Option<String>,
    ) -> Supervisor {
        let addons = HashMap::from([(ADDON.to_owned(), paths.data.join("addons").join(ADDON))]);
        let config = Config {
            paths: paths.clone(),
            addons: Box::new(move |id| addons.get(id).cloned()),
            game_path,
            unavailable,
        };
        let clock = clock.clone();
        Supervisor::new(
            config,
            Box::new(FakeSpawn(shared.clone())),
            Box::new(move || clock.get()),
        )
    }

    /// A new session on the same data folder, as after the game restarts.
    fn restart(&mut self) {
        self.sup.shutdown("stop: game closed");
        self.sup = Self::supervisor(&self.paths, &self.shared, &self.clock, None);
    }

    fn request(&self, id: &str, page: &str) -> PathBuf {
        std::fs::create_dir_all(self.paths.job_dir(ADDON)).unwrap();
        let path = self.paths.job_file(ADDON, id);
        let text =
            serde_json::json!({"version": 1, "addon": ADDON, "job": id, "page": page, "input": {"n": 1}});
        std::fs::write(&path, text.to_string()).unwrap();
        path
    }

    fn tick(&mut self) {
        let inputs = self.inputs;
        self.sup.tick(&inputs);
    }

    fn advance(&self, by: Duration) {
        self.clock.set(self.clock.get() + by);
    }

    fn send(&self, event: FromHost, payload: Vec<u8>) {
        self.shared
            .borrow_mut()
            .queue
            .push_back(Recv::Event(event, payload));
    }

    fn send_frames(&self, range: std::ops::Range<u8>) {
        for i in range {
            let bytes = frame(i);
            self.send(
                FromHost::Frame {
                    i: u32::from(i),
                    len: bytes.len() as u32,
                },
                bytes,
            );
        }
    }

    fn pump(&mut self) {
        for _ in 0..4 {
            self.sup.pump(Duration::ZERO);
        }
    }

    fn state(&self, id: &str) -> State {
        state::read(&self.paths.state_file(ADDON, id)).expect("a state file")
    }

    fn phase(&self, id: &str) -> Option<Phase> {
        self.sup.phase(ADDON, id)
    }

    fn starts(&self) -> Vec<u32> {
        self.shared.borrow().starts.iter().map(|s| s.start).collect()
    }

    fn kills(&self) -> u32 {
        self.shared.borrow().kills
    }

    fn gate(&mut self, f: impl FnOnce(&mut Inputs)) {
        self.inputs = open_inputs();
        f(&mut self.inputs);
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.paths.host_log()).unwrap_or_default()
    }
}

fn expected_pack(n: u8) -> Vec<u8> {
    let dir = TempDir::new("supervisor-expected");
    let path = dir.path().join("p.swseq");
    let mut w = Writer::create(&path, u32::from(n)).unwrap();
    for i in 0..n {
        w.append(&frame(i)).unwrap();
    }
    w.finish().unwrap();
    std::fs::read(path).unwrap()
}

fn set_mtime(path: &Path, at: SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(at)
        .unwrap();
}

#[test]
fn a_job_renders_while_the_gate_is_open_and_ends_done() {
    let mut h = Harness::new("sup-render");
    h.request(ID, "web/index.html");
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Rendering));
    assert_eq!(h.state(ID).state, Phase::Rendering);
    let start = h.shared.borrow().starts[0].clone();
    assert_eq!(start.start, 0);
    assert_eq!(start.page, "web/index.html");
    assert_eq!(start.input, serde_json::json!({"n": 1}));
    assert_eq!(start.parent, std::process::id());
    assert_eq!(
        start.root,
        std::fs::canonicalize(h.paths.data.join("addons").join(ADDON)).unwrap()
    );
    h.send(FromHost::Prepared { frames: 3 }, vec![]);
    h.send_frames(0..3);
    h.send(FromHost::Done, vec![]);
    h.pump();
    assert_eq!(h.phase(ID), Some(Phase::Done));
    let pack = h.paths.pack(ADDON, ID);
    assert_eq!(
        h.state(ID),
        State {
            state: Phase::Done,
            frame: 3,
            frames: 3,
            pack: Some(game_path(&pack)),
            error: None,
        }
    );
    assert_eq!(std::fs::read(&pack).unwrap(), expected_pack(3));
    assert!(!pack::part_path(&pack).exists());
    assert_eq!(h.kills(), 1, "the process is ended once the pack is done");
    let log = h.log();
    assert!(log.contains(&format!("start {ADDON}/{ID} at frame 0/?")), "{log}");
    assert!(log.contains(&format!("done {ADDON}/{ID} 3 frames")), "{log}");
    h.tick();
    assert_eq!(h.starts().len(), 1);
}

#[test]
fn a_closed_gate_kills_the_render_and_it_resumes_from_the_first_missing_frame() {
    let mut h = Harness::new("sup-resume");
    h.request(ID, "web/index.html");
    h.tick();
    h.send(FromHost::Prepared { frames: 5 }, vec![]);
    h.send_frames(0..2);
    h.pump();
    h.gate(|i| i.gate.as_mut().unwrap().flags = VIEW_KNOWN);
    h.tick();
    assert_eq!(h.kills(), 1, "killed on the first check after the gate closed");
    assert_eq!(h.phase(ID), Some(Phase::Queued));
    let state = h.state(ID);
    assert_eq!((state.state, state.frame, state.frames), (Phase::Queued, 2, 5));
    assert!(pack::part_path(&h.paths.pack(ADDON, ID)).is_file());
    h.advance(Duration::from_secs(30));
    h.tick();
    assert_eq!(h.starts(), [0], "nothing starts while the player drives");
    h.gate(|_| {});
    h.tick();
    assert_eq!(h.starts(), [0, 2]);
    h.send(FromHost::Prepared { frames: 5 }, vec![]);
    h.send_frames(2..5);
    h.send(FromHost::Done, vec![]);
    h.pump();
    assert_eq!(h.phase(ID), Some(Phase::Done));
    assert_eq!(std::fs::read(h.paths.pack(ADDON, ID)).unwrap(), GOLDEN);
    assert!(h.log().contains("stop: the player is driving"));
}

/// A gate rule's name and how it closes the gate.
type Rule = (&'static str, fn(&mut Inputs));

#[test]
fn every_gate_rule_stops_a_running_render() {
    let cases: [Rule; 10] = [
        ("no gate", |i| i.gate = None),
        ("stale", |i| i.now_ms += 500),
        ("view unknown", |i| i.gate.as_mut().unwrap().flags = COVERABLE),
        ("driving", |i| i.gate.as_mut().unwrap().flags = VIEW_KNOWN),
        ("paused only", |i| {
            i.gate.as_mut().unwrap().flags = VIEW_KNOWN | PAUSED
        }),
        ("online", |i| i.gate.as_mut().unwrap().flags |= ONLINE),
        ("not held", |i| i.gate.as_mut().unwrap().held_ms = 100),
        ("gpu low", |i| i.gpu_free = Some(GIB - 1)),
        ("gpu unknown", |i| i.gpu_free = None),
        ("ram low", |i| i.ram_free = Some(3 * GIB - 1)),
    ];
    for (name, close) in cases {
        let mut h = Harness::new("sup-rules");
        h.request(ID, "web/index.html");
        h.tick();
        assert_eq!(h.starts().len(), 1, "{name}");
        h.gate(close);
        h.tick();
        assert_eq!(h.kills(), 1, "{name}");
        assert_eq!(h.phase(ID), Some(Phase::Queued), "{name}");
    }
}

#[test]
fn a_render_goes_on_with_less_room_than_it_needs_to_start() {
    let mut h = Harness::new("sup-room");
    h.gate(|i| i.ram_free = Some(4 * GIB));
    h.request(ID, "web/index.html");
    h.tick();
    assert!(h.starts().is_empty(), "6 GiB to start");
    h.gate(|_| {});
    h.tick();
    assert_eq!(h.starts().len(), 1);
    h.gate(|i| {
        i.ram_free = Some(4 * GIB);
        i.gpu_free = Some(2 * GIB);
    });
    h.tick();
    assert_eq!(h.kills(), 0, "3 GiB of RAM and 1 GiB of GPU memory to go on");
}

#[test]
fn a_job_that_cannot_run_for_10_minutes_fails() {
    let mut h = Harness::new("sup-give-up");
    h.gate(|i| i.gate.as_mut().unwrap().flags = VIEW_KNOWN);
    h.request(ID, "web/index.html");
    h.tick();
    h.advance(Duration::from_secs(599));
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Queued));
    h.advance(Duration::from_secs(1));
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Failed));
    assert_eq!(
        h.state(ID).error.as_deref(),
        Some("waited too long (the player is driving)")
    );
    assert!(h.starts().is_empty());
}

#[test]
fn no_gpu_number_for_30_s_is_unavailable() {
    let mut h = Harness::new("sup-no-gpu");
    h.gate(|i| i.gpu_free = None);
    h.request(ID, "web/index.html");
    h.tick();
    h.advance(GPU_UNKNOWN_FOR - Duration::from_secs(1));
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Queued));
    h.gate(|i| i.gate.as_mut().unwrap().flags = VIEW_KNOWN);
    h.tick();
    h.gate(|i| i.gpu_free = None);
    h.advance(Duration::from_secs(1));
    h.tick();
    assert_eq!(
        h.phase(ID),
        Some(Phase::Queued),
        "a GPU number in between starts the 30 s again"
    );
    h.advance(GPU_UNKNOWN_FOR);
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Unavailable));
    assert_eq!(
        h.state(ID).error.as_deref(),
        Some("no GPU memory number from the game")
    );
    assert!(h.starts().is_empty());
}

#[test]
fn progress_resets_the_10_minute_wait() {
    let mut h = Harness::new("sup-wait-reset");
    h.request(ID, "web/index.html");
    h.tick();
    h.send(FromHost::Prepared { frames: 5 }, vec![]);
    h.send_frames(0..1);
    h.pump();
    h.gate(|i| i.gate.as_mut().unwrap().flags = VIEW_KNOWN);
    h.advance(Duration::from_secs(400));
    h.tick();
    h.advance(Duration::from_secs(400));
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Queued), "400 s since it stopped");
    h.advance(Duration::from_secs(200));
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Failed));
}

#[test]
fn a_bad_frame_fails_the_job_and_drops_its_part() {
    let mut h = Harness::new("sup-bad-frame");
    h.request(ID, "web/index.html");
    h.tick();
    h.send(FromHost::Prepared { frames: 3 }, vec![]);
    h.send_frames(0..1);
    let small = jpeg(1, 1280, 720);
    h.send(
        FromHost::Frame {
            i: 1,
            len: small.len() as u32,
        },
        small,
    );
    h.pump();
    assert_eq!(h.phase(ID), Some(Phase::Failed));
    assert_eq!(h.state(ID).error.as_deref(), Some("frame 1: not 1920x1080"));
    assert!(!pack::part_path(&h.paths.pack(ADDON, ID)).exists());
    assert!(!h.paths.pack(ADDON, ID).exists());
    assert_eq!(h.kills(), 1);
}

#[test]
fn frames_out_of_order_or_past_the_count_fail_the_job() {
    for (name, frames, sends) in [("skipped", 3u32, vec![1u8]), ("past the count", 1, vec![0, 1])] {
        let mut h = Harness::new("sup-order");
        h.request(ID, "web/index.html");
        h.tick();
        h.send(FromHost::Prepared { frames }, vec![]);
        for i in sends {
            let bytes = frame(i);
            h.send(
                FromHost::Frame {
                    i: u32::from(i),
                    len: bytes.len() as u32,
                },
                bytes,
            );
        }
        h.pump();
        assert_eq!(h.phase(ID), Some(Phase::Failed), "{name}");
    }
}

#[test]
fn a_page_error_or_an_early_end_fails_the_job() {
    let mut h = Harness::new("sup-page-error");
    h.request(ID, "web/index.html");
    h.tick();
    h.send(
        FromHost::Error {
            text: "TypeError: engine is undefined".into(),
        },
        vec![],
    );
    h.pump();
    assert_eq!(
        h.state(ID).error.as_deref(),
        Some("page error: TypeError: engine is undefined")
    );
    let mut h = Harness::new("sup-early-end");
    h.request(ID, "web/index.html");
    h.tick();
    h.send(FromHost::Prepared { frames: 3 }, vec![]);
    h.send_frames(0..1);
    h.send(FromHost::Done, vec![]);
    h.pump();
    assert_eq!(
        h.state(ID).error.as_deref(),
        Some("the page stopped at frame 1 of 3")
    );
}

#[test]
fn crashes_are_retried_and_the_third_in_a_row_fails() {
    let mut h = Harness::new("sup-crash");
    h.request(ID, "web/index.html");
    for n in 1..=2 {
        h.tick();
        h.shared.borrow_mut().alive = false;
        h.pump();
        assert_eq!(h.phase(ID), Some(Phase::Queued), "crash {n}");
    }
    h.tick();
    h.send(FromHost::Prepared { frames: 5 }, vec![]);
    h.send_frames(0..1);
    h.pump();
    h.send(
        FromHost::Crashed {
            why: "gpu process".into(),
        },
        vec![],
    );
    h.pump();
    assert_eq!(
        h.phase(ID),
        Some(Phase::Queued),
        "a frame in between starts the count again"
    );
    for _ in 0..2 {
        h.tick();
        h.shared.borrow_mut().alive = false;
        h.pump();
    }
    assert_eq!(h.phase(ID), Some(Phase::Failed));
    assert!(
        h.state(ID)
            .error
            .unwrap()
            .starts_with("the render process ended 3 times")
    );
    assert_eq!(h.starts(), [0, 0, 0, 1, 1]);
}

#[test]
fn a_silent_render_process_is_killed_and_the_heartbeat_goes_every_2_s() {
    let mut h = Harness::new("sup-stall");
    h.request(ID, "web/index.html");
    h.tick();
    h.advance(Duration::from_millis(1999));
    h.tick();
    assert_eq!(h.shared.borrow().beats, 0);
    h.advance(Duration::from_millis(1));
    h.tick();
    assert_eq!(h.shared.borrow().beats, 1);
    h.advance(Duration::from_secs(2));
    h.tick();
    assert_eq!(h.shared.borrow().beats, 2);
    h.advance(STALL);
    h.tick();
    assert_eq!(h.kills(), 1);
    assert_eq!(h.phase(ID), Some(Phase::Queued));
    assert!(h.log().contains("crash: no answer for 60 s"));
}

#[test]
fn deleting_the_job_file_cancels_it() {
    let mut h = Harness::new("sup-cancel");
    let file = h.request(ID, "web/index.html");
    h.tick();
    h.send(FromHost::Prepared { frames: 3 }, vec![]);
    h.send_frames(0..1);
    h.pump();
    std::fs::remove_file(file).unwrap();
    h.advance(SCAN_EVERY);
    h.tick();
    assert_eq!(h.kills(), 1);
    assert_eq!(h.phase(ID), None);
    assert!(!h.paths.state_file(ADDON, ID).exists());
    assert!(!pack::part_path(&h.paths.pack(ADDON, ID)).exists());
    assert!(h.log().contains("stop: cancelled"));
}

#[test]
fn no_host_makes_every_job_unavailable() {
    let mut h = Harness::with("sup-no-host", Some("SWOFTY_NO_RENDER=1".into()));
    h.request(ID, "web/index.html");
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Unavailable));
    assert_eq!(h.state(ID).error.as_deref(), Some("SWOFTY_NO_RENDER=1"));
    assert!(h.starts().is_empty());
}

#[test]
fn a_host_that_cannot_start_makes_every_job_unavailable() {
    let mut h = Harness::new("sup-spawn-fails");
    h.shared.borrow_mut().refuse = Some("no render host at /x/swofty-ads".into());
    h.request(ID, "web/index.html");
    h.request(ID2, "web/index.html");
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Unavailable));
    assert_eq!(h.phase(ID2), Some(Phase::Unavailable));
}

#[test]
fn no_webview_runtime_makes_every_job_unavailable_and_nothing_starts_again() {
    let mut h = Harness::new("sup-no-webview");
    let old = h.request(ID, "web/index.html");
    set_mtime(&old, SystemTime::now() - Duration::from_secs(60));
    h.request(ID2, "web/index.html");
    h.tick();
    h.send(
        FromHost::Unavailable {
            why: "no WebView2 runtime".into(),
        },
        vec![],
    );
    h.pump();
    assert_eq!(h.state(ID).state, Phase::Unavailable);
    assert_eq!(h.state(ID).error.as_deref(), Some("no WebView2 runtime"));
    assert_eq!(h.state(ID2).state, Phase::Unavailable);
    for _ in 0..3 {
        h.advance(SCAN_EVERY);
        h.tick();
    }
    assert_eq!(h.starts().len(), 1);
    assert_eq!(h.kills(), 1);
}

#[test]
fn a_pack_already_made_is_reused_without_a_render() {
    let mut h = Harness::new("sup-reuse");
    let pack = h.paths.pack(ADDON, ID);
    std::fs::create_dir_all(pack.parent().unwrap()).unwrap();
    std::fs::write(&pack, expected_pack(2)).unwrap();
    h.request(ID, "web/index.html");
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Done));
    let state = h.state(ID);
    assert_eq!((state.frames, state.pack), (2, Some(game_path(&pack))));
    assert!(h.starts().is_empty());
}

#[test]
fn a_job_that_fails_its_checks_never_renders() {
    let mut h = Harness::new("sup-refused");
    h.request(ID, "../../../etc/passwd");
    h.request(ID2, "web/missing.html");
    h.tick();
    assert_eq!(h.state(ID).error.as_deref(), Some("the page path is not allowed"));
    assert_eq!(h.state(ID2).error.as_deref(), Some("the page is missing"));
    assert!(h.starts().is_empty());
}

#[test]
fn an_addon_not_enabled_gets_nothing_even_with_a_pack_in_the_cache() {
    let mut h = Harness::new("sup-not-enabled");
    let other = "someone.not-enabled";
    std::fs::create_dir_all(h.paths.data.join("addons").join(other).join("web")).unwrap();
    std::fs::write(
        h.paths.data.join("addons").join(other).join("web/index.html"),
        "x",
    )
    .unwrap();
    std::fs::create_dir_all(h.paths.job_dir(other)).unwrap();
    let text =
        serde_json::json!({"version": 1, "addon": other, "job": ID, "page": "web/index.html", "input": {}});
    std::fs::write(h.paths.job_file(other, ID), text.to_string()).unwrap();
    let pack = h.paths.pack(other, ID);
    std::fs::create_dir_all(pack.parent().unwrap()).unwrap();
    std::fs::write(pack, expected_pack(1)).unwrap();
    h.tick();
    let state = state::read(&h.paths.state_file(other, ID)).unwrap();
    assert_eq!(state.state, Phase::Failed);
    assert_eq!(
        state.error.as_deref(),
        Some("the add-on is not installed and enabled")
    );
    assert_eq!(state.pack, None);
    assert!(h.starts().is_empty());
}

#[test]
fn jobs_render_one_at_a_time_oldest_first() {
    let mut h = Harness::new("sup-order-jobs");
    h.request(ID, "web/index.html");
    let older = h.request(ID2, "web/index.html");
    set_mtime(&older, SystemTime::now() - Duration::from_secs(60));
    h.tick();
    h.tick();
    assert_eq!(h.shared.borrow().starts.len(), 1);
    assert_eq!(h.phase(ID2), Some(Phase::Rendering));
    assert_eq!(h.phase(ID), Some(Phase::Queued));
    h.send(FromHost::Prepared { frames: 1 }, vec![]);
    h.send_frames(0..1);
    h.send(FromHost::Done, vec![]);
    h.pump();
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Rendering));
}

#[test]
fn a_changed_frame_count_starts_the_pack_over_once() {
    let mut h = Harness::new("sup-recount");
    h.request(ID, "web/index.html");
    h.tick();
    h.send(FromHost::Prepared { frames: 5 }, vec![]);
    h.send_frames(0..2);
    h.pump();
    h.gate(|i| i.gate.as_mut().unwrap().flags = VIEW_KNOWN);
    h.tick();
    h.gate(|_| {});
    h.tick();
    h.send(FromHost::Prepared { frames: 4 }, vec![]);
    h.pump();
    assert_eq!(h.phase(ID), Some(Phase::Queued));
    assert!(!pack::part_path(&h.paths.pack(ADDON, ID)).exists());
    h.tick();
    assert_eq!(h.starts(), [0, 2, 0]);
    h.send(FromHost::Prepared { frames: 4 }, vec![]);
    h.send_frames(0..4);
    h.send(FromHost::Done, vec![]);
    h.pump();
    assert_eq!(h.phase(ID), Some(Phase::Done));
    assert_eq!(std::fs::read(h.paths.pack(ADDON, ID)).unwrap(), expected_pack(4));
}

#[test]
fn the_game_closing_leaves_the_job_to_resume_next_session() {
    let mut h = Harness::new("sup-session");
    h.request(ID, "web/index.html");
    h.tick();
    h.send(FromHost::Prepared { frames: 5 }, vec![]);
    h.send_frames(0..3);
    h.pump();
    h.restart();
    assert_eq!(h.kills(), 1);
    let state = h.state(ID);
    assert_eq!((state.state, state.frame, state.frames), (Phase::Queued, 3, 5));
    h.tick();
    assert_eq!(h.starts(), [0, 3]);
    h.send(FromHost::Prepared { frames: 5 }, vec![]);
    h.send_frames(3..5);
    h.send(FromHost::Done, vec![]);
    h.pump();
    assert_eq!(std::fs::read(h.paths.pack(ADDON, ID)).unwrap(), GOLDEN);
}

#[test]
fn a_failure_stands_until_the_job_is_asked_for_again() {
    let mut h = Harness::new("sup-failed-stays");
    let file = h.request(ID, "web/index.html");
    set_mtime(&file, SystemTime::now() - Duration::from_secs(60));
    h.tick();
    h.send(FromHost::Error { text: "boom".into() }, vec![]);
    h.pump();
    h.restart();
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Failed));
    assert_eq!(h.starts().len(), 1);
    set_mtime(&file, SystemTime::now() + Duration::from_secs(60));
    h.advance(SCAN_EVERY);
    h.tick();
    assert_eq!(h.phase(ID), Some(Phase::Rendering));
    assert_eq!(h.starts().len(), 2);
}

#[test]
fn the_cache_keeps_three_packs_and_an_evicted_job_fails() {
    let mut h = Harness::new("sup-cache");
    let ids: Vec<String> = (1..=4u8).map(|n| format!("{n:0>32}")).collect();
    let old = SystemTime::now() - Duration::from_secs(3600);
    for id in &ids {
        let file = h.request(id, "web/index.html");
        set_mtime(&file, old);
    }
    for (n, id) in ids.iter().enumerate() {
        h.tick();
        assert_eq!(h.phase(id), Some(Phase::Rendering), "{n}");
        h.send(FromHost::Prepared { frames: 1 }, vec![]);
        h.send_frames(0..1);
        h.send(FromHost::Done, vec![]);
        h.pump();
        let pack = h.paths.pack(ADDON, id);
        set_mtime(&pack, old + Duration::from_secs(n as u64));
    }
    assert!(!h.paths.pack(ADDON, &ids[0]).exists());
    assert_eq!(h.phase(&ids[0]), Some(Phase::Failed));
    for id in &ids[1..] {
        assert!(h.paths.pack(ADDON, id).exists());
        assert_eq!(h.phase(id), Some(Phase::Done));
    }
}

#[test]
fn three_silent_render_processes_in_a_row_make_the_session_unavailable() {
    let mut h = Harness::new("sup-silent");
    h.shared.borrow_mut().stderr = Some("Gtk-WARNING: cannot open display".into());
    let old = h.request(ID, "web/index.html");
    set_mtime(&old, SystemTime::now() - Duration::from_secs(60));
    h.request(ID2, "web/index.html");
    for n in 1..=2 {
        h.tick();
        h.shared.borrow_mut().alive = false;
        h.pump();
        assert_eq!(h.phase(ID), Some(Phase::Queued), "silent run {n}");
    }
    h.tick();
    h.shared.borrow_mut().alive = false;
    h.pump();
    let why = "the render process ended 3 times without a word: Gtk-WARNING: cannot open display";
    for id in [ID, ID2] {
        assert_eq!(h.state(id).state, Phase::Unavailable, "{id}");
        assert_eq!(h.state(id).error.as_deref(), Some(why), "{id}");
    }
    assert!(h.log().contains(&format!("unavailable: {why}")));
    for _ in 0..3 {
        h.advance(SCAN_EVERY);
        h.tick();
    }
    assert_eq!(h.starts().len(), 3, "nothing starts again this session");
}

#[test]
fn a_webview_that_cannot_start_makes_the_session_unavailable_not_the_job_failed() {
    let mut h = Harness::new("sup-no-build");
    h.request(ID, "web/index.html");
    h.tick();
    h.send(
        FromHost::Unavailable {
            why: "the webview didn't start: no GL".into(),
        },
        vec![],
    );
    h.pump();
    assert_eq!(h.state(ID).state, Phase::Unavailable);
    assert_eq!(
        h.state(ID).error.as_deref(),
        Some("the webview didn't start: no GL")
    );
}

#[test]
fn memory_is_sampled_while_rendering_and_read_after_the_kill() {
    let mut h = Harness::new("sup-sample");
    h.shared.borrow_mut().processes = Some(5);
    h.request(ID, "web/index.html");
    h.tick();
    h.advance(Duration::from_millis(249));
    h.tick();
    assert_eq!(h.shared.borrow().samples, 0);
    h.advance(Duration::from_millis(1));
    h.tick();
    assert_eq!(h.shared.borrow().samples, 1);
    h.advance(SAMPLE_EVERY);
    h.tick();
    assert_eq!(h.shared.borrow().samples, 2);
    h.send(FromHost::Prepared { frames: 1 }, vec![]);
    h.send_frames(0..1);
    h.send(FromHost::Done, vec![]);
    h.pump();
    assert_eq!(h.phase(ID), Some(Phase::Done));
    assert_eq!(
        h.shared.borrow().calls,
        ["kill", "peak"],
        "killed first, then read"
    );
    assert!(
        h.log()
            .contains("peak 7 MB, 5 processes at most, 0 left after the kill"),
        "{}",
        h.log()
    );
}

#[test]
fn a_pack_that_cannot_be_finished_fails_the_job_and_leaves_no_part() {
    let mut h = Harness::new("sup-unfinished");
    h.request(ID, "web/index.html");
    h.tick();
    h.send(FromHost::Prepared { frames: 1 }, vec![]);
    h.send_frames(0..1);
    h.pump();
    let pack = h.paths.pack(ADDON, ID);
    assert!(pack::part_path(&pack).is_file());
    std::fs::create_dir_all(pack.join("in-the-way")).unwrap();
    h.send(FromHost::Done, vec![]);
    h.pump();
    assert_eq!(h.phase(ID), Some(Phase::Failed));
    assert!(h.state(ID).error.unwrap().starts_with("can't finish the pack"));
    assert!(!pack::part_path(&pack).exists());
}

/// Renders `ID` from a job file a minute old to `done`.
fn render_done(h: &mut Harness) {
    let job = h.request(ID, "web/index.html");
    set_mtime(&job, SystemTime::now() - Duration::from_secs(60));
    h.tick();
    h.send(FromHost::Prepared { frames: 1 }, vec![]);
    h.send_frames(0..1);
    h.send(FromHost::Done, vec![]);
    h.pump();
    assert_eq!(h.phase(ID), Some(Phase::Done));
}

/// The add-on asks for `ID` again: a new job file, newer than the finish.
fn ask_again(h: &mut Harness) {
    let job = h.request(ID, "web/index.html");
    set_mtime(&job, SystemTime::now() + Duration::from_secs(1));
    h.advance(SCAN_EVERY);
    h.tick();
}

#[test]
fn a_done_job_asked_for_again_after_its_pack_went_renders_again() {
    let mut h = Harness::new("sup-done-gone");
    render_done(&mut h);
    // The pack goes, the core reports the job failed, and the add-on cancels it and asks again within one scan.
    std::fs::remove_file(h.paths.pack(ADDON, ID)).unwrap();
    std::fs::remove_file(h.paths.state_file(ADDON, ID)).unwrap();
    ask_again(&mut h);
    assert_eq!(h.phase(ID), Some(Phase::Rendering));
    assert_eq!(h.state(ID).state, Phase::Rendering);
    assert_eq!(h.starts(), [0, 0]);
    assert!(h.log().contains(&format!("asked again {ADDON}/{ID}")));
}

#[test]
fn a_done_job_cancelled_and_asked_for_again_with_its_pack_kept_is_done_again() {
    let mut h = Harness::new("sup-done-cancelled");
    render_done(&mut h);
    std::fs::remove_file(h.paths.state_file(ADDON, ID)).unwrap();
    ask_again(&mut h);
    assert_eq!(h.state(ID).state, Phase::Done);
    assert_eq!(h.starts().len(), 1, "the pack is reused");
}

#[test]
fn a_done_job_whose_file_is_rewritten_stays_done() {
    let mut h = Harness::new("sup-done-rewritten");
    render_done(&mut h);
    ask_again(&mut h);
    assert_eq!(h.phase(ID), Some(Phase::Done));
    assert_eq!(h.starts().len(), 1);
    assert!(!h.log().contains("asked again"));
}
