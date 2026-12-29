//! The job queue and the render process's life. One job renders at a time, oldest first, and only while the
//! gate allows it. When the gate closes the process is killed at once; the job resumes later in a new process
//! from the first frame not yet written. A job that can't run for 10 minutes fails.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::Paths;
use crate::gate::{self, Block, Inputs};
use crate::hostlog::HostLog;
use crate::job::{self, Found, Job};
use crate::pack::{self, AppendError, MAX_COUNT, Writer};
use crate::protocol::{FromHost, Start};
use crate::state::{self, Phase, State};

pub const GIVE_UP: Duration = Duration::from_secs(600);
pub const BEAT_EVERY: Duration = Duration::from_secs(2);
/// A render process that sends nothing for this long is killed and counted as a crash.
pub const STALL: Duration = Duration::from_secs(60);
pub const SCAN_EVERY: Duration = Duration::from_secs(1);
/// Crashes in a row, with no frame written between them, before a job fails.
pub const MAX_CRASHES: u32 = 3;
/// How often a rendering job's state file is rewritten.
pub const STATE_EVERY: Duration = Duration::from_millis(250);
/// A fresh gate with no GPU memory number for this long while a job waits makes this session `unavailable`.
pub const GPU_UNKNOWN_FOR: Duration = Duration::from_secs(30);
/// How often the render process's memory and process count are read while it renders.
pub const SAMPLE_EVERY: Duration = Duration::from_millis(250);
/// Render processes in a row that end without sending anything before this session is `unavailable`: the host
/// can't run on this PC, whatever the job.
pub const MAX_SILENT_RUNS: u32 = 3;
/// Events handled before the gate is checked again.
const EVENTS_PER_PUMP: usize = 8;

pub enum Recv {
    Event(FromHost, Vec<u8>),
    /// Nothing within the wait.
    Idle,
    /// The process ended.
    Gone,
}

/// A running render process.
pub trait Host {
    fn recv(&mut self, wait: Duration) -> Recv;
    /// Sends the heartbeat. False when the process can't be reached.
    fn beat(&mut self) -> bool;
    /// Kills the process and everything it started, at once.
    fn kill(&mut self);
    /// Reads the process's memory and size now; called every [`SAMPLE_EVERY`] while it renders.
    fn sample(&mut self) {}
    /// How many processes it and its children are, when known.
    fn processes(&mut self) -> Option<u32> {
        None
    }
    /// The most memory the process and its children used, when known.
    fn peak_memory(&mut self) -> Option<u64> {
        None
    }
    /// The end of what the process wrote to stderr, on one line.
    fn stderr_tail(&mut self) -> Option<String> {
        None
    }
}

/// Starts render processes.
pub trait Spawn {
    fn spawn(&mut self, start: &Start) -> Result<Box<dyn Host>, String>;
}

/// The folder of an add-on installed and enabled in the running profile, by id.
pub type Addons = Box<dyn Fn(&str) -> Option<PathBuf> + Send>;

pub struct Config {
    pub paths: Paths,
    pub addons: Addons,
    /// A path as the game sees it (`Z:\…` under Proton).
    pub game_path: fn(&Path) -> String,
    /// Set when this PC can't render at all: every job is `unavailable` with this reason.
    pub unavailable: Option<String>,
}

type Key = (String, String);

struct Entry {
    requested: SystemTime,
    /// When the job became `done`.
    finished: Option<SystemTime>,
    phase: Phase,
    job: Option<Job>,
    writer: Option<Writer>,
    frames: u32,
    written: u32,
    crashes: u32,
    resets: u32,
    waiting: Option<Instant>,
    pack: Option<String>,
    error: Option<String>,
}

impl Entry {
    fn new(requested: SystemTime) -> Self {
        Self {
            requested,
            finished: None,
            phase: Phase::Queued,
            job: None,
            writer: None,
            frames: 0,
            written: 0,
            crashes: 0,
            resets: 0,
            waiting: None,
            pack: None,
            error: None,
        }
    }

    fn state(&self) -> State {
        State {
            state: self.phase,
            frame: self.written,
            frames: self.frames,
            pack: self.pack.clone().filter(|_| self.phase == Phase::Done),
            error: self
                .error
                .clone()
                .filter(|_| matches!(self.phase, Phase::Failed | Phase::Unavailable)),
        }
    }
}

struct Running {
    key: Key,
    host: Box<dyn Host>,
    started: Instant,
    first: u32,
    last_event: Instant,
    last_beat: Instant,
    last_state: Instant,
    last_frame: Option<Instant>,
    frame_ms: Vec<u32>,
    last_sample: Instant,
    most_processes: Option<u32>,
    /// Whether the process sent anything.
    heard: bool,
}

/// What an event leads to, worked out while the job's entry is borrowed.
enum Next {
    Keep,
    Fail(String),
    Crash(String),
    Requeue(String),
    Finished,
    Unavailable(String),
}

pub struct Supervisor {
    config: Config,
    spawn: Box<dyn Spawn>,
    clock: Box<dyn Fn() -> Instant>,
    jobs: BTreeMap<Key, Entry>,
    running: Option<Running>,
    log: HostLog,
    last_scan: Option<Instant>,
    unavailable: Option<String>,
    gpu_unknown: Option<Instant>,
    /// Render processes in a row that ended without sending anything.
    silent_runs: u32,
}

impl Supervisor {
    pub fn new(config: Config, spawn: Box<dyn Spawn>, clock: Box<dyn Fn() -> Instant>) -> Self {
        let log = HostLog::open(config.paths.host_log());
        for line in crate::cache::clean_at_start(&config.paths, SystemTime::now()) {
            log.line(&line);
        }
        let unavailable = config.unavailable.clone();
        if let Some(why) = &unavailable {
            log.line(&format!("unavailable: {why}"));
        }
        Self {
            config,
            spawn,
            clock,
            jobs: BTreeMap::new(),
            running: None,
            log,
            last_scan: None,
            unavailable,
            gpu_unknown: None,
            silent_runs: 0,
        }
    }

    fn now(&self) -> Instant {
        (self.clock)()
    }

    /// Whether a job waits or renders, so the gate is worth reading.
    pub fn busy(&self) -> bool {
        self.running.is_some() || self.jobs.values().any(|e| e.phase == Phase::Queued)
    }

    pub fn rendering(&self) -> bool {
        self.running.is_some()
    }

    /// The phase of a job, as its state file has it.
    pub fn phase(&self, addon: &str, id: &str) -> Option<Phase> {
        self.jobs.get(&(addon.to_owned(), id.to_owned())).map(|e| e.phase)
    }

    /// Scans for jobs once a second, then stops, starts or gives up on a render as the gate says, and sends
    /// the heartbeat.
    pub fn tick(&mut self, inputs: &Inputs) {
        let now = self.now();
        if inputs.gpu_free.is_some() {
            self.gpu_unknown = None;
        }
        if self.last_scan.is_none_or(|t| now.duration_since(t) >= SCAN_EVERY) {
            self.last_scan = Some(now);
            self.scan();
        }
        if let Some(mut run) = self.running.take() {
            if let Err(block) = gate::check(inputs, gate::Phase::Continue) {
                self.requeue(run, &format!("stop: {}", block.text()));
                return;
            }
            if now.duration_since(run.last_event) >= STALL {
                self.crash(run, "no answer for 60 s");
                return;
            }
            if now.duration_since(run.last_beat) >= BEAT_EVERY {
                run.last_beat = now;
                run.host.beat();
            }
            if now.duration_since(run.last_sample) >= SAMPLE_EVERY {
                run.last_sample = now;
                run.host.sample();
                if let Some(n) = run.host.processes() {
                    run.most_processes = Some(run.most_processes.map_or(n, |m| m.max(n)));
                }
            }
            self.running = Some(run);
            return;
        }
        let Some(key) = self.head() else {
            return;
        };
        if let Some(why) = self.unavailable.clone() {
            self.mark_unavailable(&why);
            return;
        }
        match gate::check(inputs, gate::Phase::Start) {
            Ok(()) => self.start(key),
            Err(block) => {
                if block == Block::GpuUnknown {
                    let since = *self.gpu_unknown.get_or_insert(now);
                    if now.duration_since(since) >= GPU_UNKNOWN_FOR {
                        let why = "no GPU memory number from the game".to_owned();
                        self.unavailable = Some(why.clone());
                        self.log.line(&format!("unavailable: {why}"));
                        self.mark_unavailable(&why);
                        return;
                    }
                }
                let Some(e) = self.jobs.get_mut(&key) else {
                    return;
                };
                let since = *e.waiting.get_or_insert(now);
                if now.duration_since(since) >= GIVE_UP {
                    self.fail(None, &key, format!("waited too long ({})", block.text()));
                }
            }
        }
    }

    /// Handles what the render process sent, waiting up to `wait` for the first event.
    pub fn pump(&mut self, wait: Duration) {
        let Some(mut run) = self.running.take() else {
            return;
        };
        let mut wait = wait;
        for _ in 0..EVENTS_PER_PUMP {
            match run.host.recv(wait) {
                Recv::Event(event, payload) => match self.on_event(run, event, payload) {
                    Some(r) => run = r,
                    None => return,
                },
                Recv::Idle => break,
                Recv::Gone => {
                    self.gone(run);
                    return;
                }
            }
            wait = Duration::ZERO;
        }
        self.running = Some(run);
    }

    /// Stops any render, as when the game exits. Its job stays queued for the next session.
    pub fn shutdown(&mut self, why: &str) {
        if let Some(run) = self.running.take() {
            let key = run.key.clone();
            self.end_run(run, why);
            if let Some(e) = self.jobs.get_mut(&key) {
                e.phase = Phase::Queued;
            }
            self.write_state(&key);
        }
    }

    fn head(&self) -> Option<Key> {
        self.jobs
            .iter()
            .filter(|(_, e)| e.phase == Phase::Queued)
            .min_by(|a, b| (a.1.requested, a.0).cmp(&(b.1.requested, b.0)))
            .map(|(k, _)| k.clone())
    }

    fn scan(&mut self) {
        let found = job::scan(&self.config.paths);
        let gone: Vec<Key> = self
            .jobs
            .keys()
            .filter(|k| !found.iter().any(|f| f.addon == k.0 && f.id == k.1))
            .cloned()
            .collect();
        for key in gone {
            self.cancel(&key);
        }
        for f in found {
            let key = (f.addon.clone(), f.id.clone());
            let asked_again = self.jobs.get(&key).map(|e| self.asked_again(&key, e, &f));
            match asked_again {
                Some(true) => {
                    self.log.line(&format!("asked again {}/{}", key.0, key.1));
                    self.jobs.remove(&key);
                    self.admit(f, false);
                }
                Some(false) => {}
                None => self.admit(f, true),
            }
        }
    }

    /// Takes a job file in. Every job is checked first ([`job::load`]); a job that fails the checks never renders
    /// and never gets a pack. Then an earlier failure stands unless the job was asked for again since, a pack
    /// already made is reused, and anything else is queued, resuming its unfinished pack.
    fn admit(&mut self, f: Found, first_sight: bool) {
        let key = (f.addon.clone(), f.id.clone());
        let mut e = Entry::new(f.requested);
        let job = match job::load(&f, &*self.config.addons) {
            Ok(job) => job,
            Err(why) => {
                self.jobs.insert(key.clone(), e);
                self.fail(None, &key, why);
                return;
            }
        };
        let state_path = self.config.paths.state_file(&key.0, &key.1);
        let old = state::read(&state_path);
        let old_failed = old.as_ref().is_some_and(|s| s.state == Phase::Failed)
            && std::fs::metadata(state_path)
                .and_then(|m| m.modified())
                .is_ok_and(|at| at >= f.requested);
        if first_sight && old_failed {
            e.phase = Phase::Failed;
            e.error = old.and_then(|s| s.error);
            self.jobs.insert(key, e);
            return;
        }
        let pack_path = self.config.paths.pack(&key.0, &key.1);
        if pack_path.is_file() {
            e.phase = Phase::Done;
            e.finished = Some(SystemTime::now());
            e.frames = pack::count(&pack_path).unwrap_or(0);
            e.written = e.frames;
            e.pack = Some((self.config.game_path)(&pack_path));
            self.jobs.insert(key.clone(), e);
            self.write_state(&key);
            return;
        }
        match Writer::resume(&pack_path) {
            Ok(Some(w)) => {
                e.frames = w.frames();
                e.written = w.written();
                e.writer = Some(w);
            }
            Ok(None) => {}
            Err(err) => {
                self.log.line(&format!(
                    "can't read the unfinished pack of {}/{}: {err}",
                    key.0, key.1
                ));
                let _ = std::fs::remove_file(pack::part_path(&pack_path));
            }
        }
        self.log
            .line(&format!("queued {}/{} page {}", key.0, key.1, job.page));
        e.job = Some(job);
        self.jobs.insert(key.clone(), e);
        if let Some(why) = self.unavailable.clone() {
            self.set_unavailable(&key, &why);
        } else {
            self.write_state(&key);
        }
    }

    /// Whether a job seen before was asked for again and its answer no longer stands. A failed or unavailable job
    /// whose file is newer is tried again. A done one is too when its file is newer than its finish and its pack
    /// or its state file is gone: the add-on cancelled it (or the core saw the pack go) and asked again within one
    /// scan, so the job file never went missing.
    fn asked_again(&self, key: &Key, e: &Entry, f: &Found) -> bool {
        match e.phase {
            Phase::Failed | Phase::Unavailable => f.requested > e.requested,
            Phase::Done => {
                f.requested > e.finished.unwrap_or(e.requested)
                    && (!self.config.paths.pack(&key.0, &key.1).is_file()
                        || !self.config.paths.state_file(&key.0, &key.1).is_file())
            }
            Phase::Queued | Phase::Rendering => false,
        }
    }

    fn cancel(&mut self, key: &Key) {
        if self.running.as_ref().is_some_and(|r| &r.key == key)
            && let Some(run) = self.running.take()
        {
            self.end_run(run, "stop: cancelled");
        }
        if let Some(e) = self.jobs.remove(key) {
            if let Some(w) = e.writer {
                w.discard();
            }
            let _ = std::fs::remove_file(self.config.paths.state_file(&key.0, &key.1));
            if !matches!(e.phase, Phase::Done | Phase::Failed | Phase::Unavailable) {
                self.log.line(&format!("cancelled {}/{}", key.0, key.1));
            }
        }
    }

    fn start(&mut self, key: Key) {
        let now = self.now();
        let Some(e) = self.jobs.get_mut(&key) else {
            return;
        };
        let Some(job) = e.job.clone() else {
            return;
        };
        let first = e.writer.as_ref().map_or(0, Writer::written);
        let start = Start {
            root: job.root.clone(),
            page: job.page.clone(),
            input: job.input.clone(),
            start: first,
            parent: std::process::id(),
        };
        match self.spawn.spawn(&start) {
            Ok(host) => {
                e.phase = Phase::Rendering;
                let frames = if e.frames > 0 {
                    e.frames.to_string()
                } else {
                    "?".to_owned()
                };
                self.log
                    .line(&format!("start {}/{} at frame {first}/{frames}", key.0, key.1));
                self.running = Some(Running {
                    key: key.clone(),
                    host,
                    started: now,
                    first,
                    last_event: now,
                    last_beat: now,
                    last_state: now,
                    last_frame: None,
                    frame_ms: Vec::new(),
                    last_sample: now,
                    most_processes: None,
                    heard: false,
                });
                self.write_state(&key);
            }
            Err(why) => {
                self.unavailable = Some(why.clone());
                self.log.line(&format!("unavailable: {why}"));
                self.mark_unavailable(&why);
            }
        }
    }

    fn on_event(&mut self, mut run: Running, event: FromHost, payload: Vec<u8>) -> Option<Running> {
        let now = self.now();
        run.last_event = now;
        run.heard = true;
        self.silent_runs = 0;
        let pack_path = self.config.paths.pack(&run.key.0, &run.key.1);
        let Some(e) = self.jobs.get_mut(&run.key) else {
            self.end_run(run, "stop: the job is gone");
            return None;
        };
        let next = match event {
            FromHost::Prepared { frames } => {
                if !(1..=MAX_COUNT).contains(&frames) {
                    Next::Fail(format!("prepare gave {frames} frames"))
                } else {
                    match e.writer.as_ref().map(Writer::frames) {
                        Some(n) if n == frames => {
                            e.frames = frames;
                            e.waiting = None;
                            Next::Keep
                        }
                        Some(n) => {
                            if let Some(w) = e.writer.take() {
                                w.discard();
                            }
                            e.written = 0;
                            e.frames = 0;
                            e.resets += 1;
                            if e.resets > 1 {
                                Next::Fail("the page's frame count keeps changing".into())
                            } else {
                                Next::Requeue(format!(
                                    "stop: the page now has {frames} frames, not {n}; starting over"
                                ))
                            }
                        }
                        None if run.first > 0 => {
                            Next::Fail("frames are missing from the unfinished pack".into())
                        }
                        None => match Writer::create(&pack_path, frames) {
                            Ok(w) => {
                                e.writer = Some(w);
                                e.frames = frames;
                                e.waiting = None;
                                Next::Keep
                            }
                            Err(err) => Next::Fail(format!("can't write the pack: {err}")),
                        },
                    }
                }
            }
            FromHost::Frame { i, .. } => match e.writer.as_mut() {
                None => Next::Fail("a frame before prepare".into()),
                Some(w) if i != w.written() => {
                    Next::Fail(format!("frame {i} out of order, {} expected", w.written()))
                }
                Some(w) => match w.append(&payload) {
                    Ok(()) => {
                        e.written = w.written();
                        e.crashes = 0;
                        e.waiting = None;
                        if let Some(at) = run.last_frame {
                            run.frame_ms
                                .push(now.duration_since(at).as_millis().min(u128::from(u32::MAX)) as u32);
                        }
                        run.last_frame = Some(now);
                        Next::Keep
                    }
                    Err(AppendError::Frame(err)) => Next::Fail(format!("frame {i}: {}", err.text())),
                    Err(err) => Next::Fail(err.to_string()),
                },
            },
            FromHost::Done => {
                if e.writer.as_ref().is_some_and(|w| w.written() == w.frames()) {
                    Next::Finished
                } else {
                    Next::Fail(format!("the page stopped at frame {} of {}", e.written, e.frames))
                }
            }
            FromHost::Error { text } => Next::Fail(job::short(&format!("page error: {text}"))),
            FromHost::Crashed { why } => Next::Crash(why),
            FromHost::Unavailable { why } => Next::Unavailable(why),
        };
        match next {
            Next::Keep => {
                if now.duration_since(run.last_state) >= STATE_EVERY {
                    run.last_state = now;
                    let key = run.key.clone();
                    self.write_state(&key);
                }
                Some(run)
            }
            Next::Fail(why) => {
                let key = run.key.clone();
                self.fail(Some(run), &key, why);
                None
            }
            Next::Crash(why) => {
                self.crash(run, &why);
                None
            }
            Next::Requeue(why) => {
                self.requeue(run, &why);
                None
            }
            Next::Finished => {
                self.finish(run);
                None
            }
            Next::Unavailable(why) => {
                self.unavailable_run(run, &why);
                None
            }
        }
    }

    /// The process ended by itself. One that never sent anything counts towards [`MAX_SILENT_RUNS`]; at that,
    /// the session is `unavailable` as if the process had sent `unavailable` (the same [`Self::unavailable_run`]),
    /// with the end of its stderr as the reason.
    fn gone(&mut self, mut run: Running) {
        if run.heard {
            self.crash(run, "the render process ended");
            return;
        }
        self.silent_runs += 1;
        if self.silent_runs < MAX_SILENT_RUNS {
            self.crash(run, "the render process ended without a word");
            return;
        }
        let said = run
            .host
            .stderr_tail()
            .unwrap_or_else(|| "nothing on stderr".into());
        let why = format!(
            "the render process ended {} times without a word: {said}",
            self.silent_runs
        );
        self.unavailable_run(run, &why);
    }

    /// Ends the run, and every job in this session is `unavailable` with `why`.
    fn unavailable_run(&mut self, run: Running, why: &str) {
        self.end_run(run, &format!("stop: {why}"));
        self.unavailable = Some(why.to_owned());
        self.log.line(&format!("unavailable: {why}"));
        self.mark_unavailable(why);
    }

    fn finish(&mut self, run: Running) {
        let key = run.key.clone();
        self.end_run(run, "done");
        let Some(e) = self.jobs.get_mut(&key) else {
            return;
        };
        let Some(w) = e.writer.take() else {
            return;
        };
        let bytes = w.bytes();
        match w.finish() {
            Ok(path) => {
                e.phase = Phase::Done;
                e.finished = Some(SystemTime::now());
                e.pack = Some((self.config.game_path)(&path));
                self.log.line(&format!(
                    "done {}/{} {} frames, {:.1} MB",
                    key.0,
                    key.1,
                    e.frames,
                    bytes as f64 / 1e6
                ));
                self.write_state(&key);
                self.enforce_cache();
            }
            Err(err) => self.fail(None, &key, format!("can't finish the pack: {err}")),
        }
    }

    /// Deletes packs past the cache's limit. A done job whose pack goes fails, so the add-on can ask again.
    fn enforce_cache(&mut self) {
        for line in crate::cache::enforce(&self.config.paths, SystemTime::now()) {
            self.log.line(&line);
        }
        let evicted: Vec<Key> = self
            .jobs
            .iter()
            .filter(|(k, e)| e.phase == Phase::Done && !self.config.paths.pack(&k.0, &k.1).is_file())
            .map(|(k, _)| k.clone())
            .collect();
        for key in evicted {
            self.fail(None, &key, "the pack was deleted to keep the cache at 3".into());
        }
    }

    /// Kills the process, then logs the run: why it stopped, frames, time per frame, peak memory, and how many
    /// processes it had at most and after the kill.
    fn end_run(&mut self, mut run: Running, why: &str) {
        run.host.kill();
        let peak = run.host.peak_memory();
        let left = run.host.processes();
        let now = self.now();
        let written = self.jobs.get(&run.key).map_or(run.first, |e| e.written);
        let frames = written.saturating_sub(run.first);
        let mut line = format!(
            "{why} {}/{}: {frames} frames in {:.1} s",
            run.key.0,
            run.key.1,
            now.duration_since(run.started).as_secs_f64()
        );
        if !run.frame_ms.is_empty() {
            let mut ms = run.frame_ms.clone();
            ms.sort_unstable();
            let avg = ms.iter().map(|&m| u64::from(m)).sum::<u64>() / ms.len() as u64;
            let p95 = ms[(ms.len() - 1) * 95 / 100];
            line.push_str(&format!(", {avg} ms/frame (p95 {p95}, max {})", ms[ms.len() - 1]));
        }
        if let Some(peak) = peak {
            line.push_str(&format!(", peak {} MB", peak / 1_000_000));
        }
        if let Some(most) = run.most_processes {
            line.push_str(&format!(", {most} processes at most"));
        }
        if let Some(left) = left {
            line.push_str(&format!(", {left} left after the kill"));
        }
        self.log.line(&line);
    }

    fn requeue(&mut self, run: Running, why: &str) {
        let key = run.key.clone();
        self.end_run(run, why);
        let now = self.now();
        if let Some(e) = self.jobs.get_mut(&key) {
            e.phase = Phase::Queued;
            e.waiting.get_or_insert(now);
        }
        self.write_state(&key);
    }

    fn crash(&mut self, run: Running, why: &str) {
        let key = run.key.clone();
        let crashes = self.jobs.get_mut(&key).map_or(0, |e| {
            e.crashes += 1;
            e.crashes
        });
        if crashes >= MAX_CRASHES {
            self.fail(
                Some(run),
                &key,
                format!("the render process ended {crashes} times ({why})"),
            );
        } else {
            self.requeue(run, &format!("crash: {why}"));
        }
    }

    fn fail(&mut self, run: Option<Running>, key: &Key, why: String) {
        if let Some(run) = run {
            self.end_run(run, "stop: failed");
        }
        let why = job::short(&why);
        if let Some(e) = self.jobs.get_mut(key) {
            e.phase = Phase::Failed;
            e.error = Some(why.clone());
            if let Some(w) = e.writer.take() {
                w.discard();
            }
        }
        self.log.line(&format!("failed {}/{}: {why}", key.0, key.1));
        self.write_state(key);
    }

    fn set_unavailable(&mut self, key: &Key, why: &str) {
        if let Some(e) = self.jobs.get_mut(key) {
            e.phase = Phase::Unavailable;
            e.error = Some(job::short(why));
            e.writer = None;
        }
        self.write_state(key);
    }

    fn mark_unavailable(&mut self, why: &str) {
        let keys: Vec<Key> = self
            .jobs
            .iter()
            .filter(|(_, e)| matches!(e.phase, Phase::Queued | Phase::Rendering))
            .map(|(k, _)| k.clone())
            .collect();
        for key in keys {
            self.set_unavailable(&key, why);
        }
    }

    fn write_state(&self, key: &Key) {
        let Some(e) = self.jobs.get(key) else {
            return;
        };
        let path = self.config.paths.state_file(&key.0, &key.1);
        if let Err(err) = state::write(&path, &e.state()) {
            self.log.line(&format!("can't write {}: {err}", path.display()));
        }
    }
}

#[cfg(test)]
#[path = "supervisor_tests.rs"]
mod tests;
