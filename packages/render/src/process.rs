//! Starting and killing the render process.
//!
//! Windows: the process starts below normal priority (which the processes it starts inherit) with no console, and
//! before it is told anything it goes into a job object that holds every process it starts (the WebView2 browser,
//! GPU and renderer processes): together they may use 3 GiB, and they all die when the job is terminated or its
//! last handle closes, which happens when `swofty run` exits in any way.
//!
//! Linux: the process starts in its own process group at nice 19 and gets SIGKILL when the thread that started it
//! ends. Killing sends SIGKILL to the whole group, which holds the WebKitGTK web and network processes. The group's
//! memory and size are read every 250 ms while it renders, as nothing is left to read once it is killed.
//!
//! The process waits for the `start` line before it does anything, and ends itself when the heartbeat on its stdin
//! stops or its parent is gone.

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, sync_channel};
use std::time::Duration;

use crate::protocol::{self, Start, ToHost};
use crate::supervisor::{Host, Recv, Spawn};
use crate::{HOST_ENV, NO_RENDER_ENV, Paths};

/// After a kill, how long to wait for the job object to empty, so the next render process never finds the last
/// one's WebView2 processes holding `<data>/render/webview`.
#[cfg(windows)]
pub const KILL_WAIT: Duration = Duration::from_secs(2);
/// How much of the end of the render process's stderr a reason quotes.
const STDERR_TAIL: u64 = 160;

/// The program that hosts the webview, and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    pub program: PathBuf,
    pub args: Vec<OsString>,
}

/// The render host's file name beside the running program.
#[cfg(windows)]
pub const HOST_FILE: &str = "swofty-launcher.exe";
#[cfg(not(windows))]
pub const HOST_FILE: &str = "swofty-ads";

/// The argument that starts the render host's mode.
#[cfg(windows)]
pub const HOST_MODE: &str = "render-host";
#[cfg(not(windows))]
pub const HOST_MODE: &str = "render";

/// Finds the render host: `SWOFTY_NO_RENDER=1` refuses; then `SWOFTY_RENDER_HOST`, `chosen`, the program beside
/// the running one, and `<data>/bin/`.
pub fn locate(data: &Path, chosen: Option<&Path>) -> Result<Located, String> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    locate_with(
        std::env::var_os(NO_RENDER_ENV),
        std::env::var_os(HOST_ENV),
        chosen,
        beside.as_deref(),
        data,
    )
}

pub fn locate_with(
    no_render: Option<OsString>,
    from_env: Option<OsString>,
    chosen: Option<&Path>,
    beside: Option<&Path>,
    data: &Path,
) -> Result<Located, String> {
    if no_render.is_some_and(|v| v == "1") {
        return Err(format!("{NO_RENDER_ENV}=1"));
    }
    let candidates = from_env
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .into_iter()
        .chain(chosen.map(Path::to_path_buf))
        .chain(beside.map(|dir| dir.join(HOST_FILE)))
        .chain(Some(data.join("bin").join(HOST_FILE)));
    for program in candidates {
        if program.is_file() {
            let args = vec![HOST_MODE.into(), "--data".into(), data.as_os_str().to_owned()];
            return Ok(Located { program, args });
        }
    }
    Err(format!("no render host ({HOST_FILE})"))
}

/// Starts render processes from a located host.
pub struct ProcessSpawner {
    pub located: Located,
    pub paths: Paths,
}

impl Spawn for ProcessSpawner {
    fn spawn(&mut self, start: &Start) -> Result<Box<dyn Host>, String> {
        let host = ProcessHost::start(&self.located, &self.paths.host_stderr(), start)?;
        Ok(Box::new(host))
    }
}

/// A running render process.
pub struct ProcessHost {
    child: Child,
    stdin: Option<ChildStdin>,
    events: Receiver<Recv>,
    /// The reader said the stream closed; it drops its sender only after that, so the channel can still look open.
    gone: bool,
    #[cfg(windows)]
    job: windows_job::Job,
    killed: bool,
    /// The process was waited for, so its id may belong to another process now.
    #[cfg(unix)]
    reaped: bool,
    stderr_log: PathBuf,
    /// The most memory the group used, by the samples taken while it ran.
    #[cfg(target_os = "linux")]
    peak: Option<u64>,
    /// The group's size at the last sample.
    #[cfg(target_os = "linux")]
    processes: Option<u32>,
}

impl ProcessHost {
    /// Starts the process, confines it, then sends it `start`. Its stderr goes to `stderr_log`, replaced each time.
    pub fn start(located: &Located, stderr_log: &Path, start: &Start) -> Result<Self, String> {
        if let Some(dir) = stderr_log.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let stderr = crate::file::create_fresh(stderr_log, false)
            .map(Stdio::from)
            .unwrap_or_else(|_| Stdio::null());
        let mut command = Command::new(&located.program);
        command
            .args(&located.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr);
        confine(&mut command);
        let mut child = command
            .spawn()
            .map_err(|e| format!("can't start {}: {e}", located.program.display()))?;
        #[cfg(windows)]
        let job = match windows_job::Job::new().and_then(|job| job.assign(&child).map(|()| job)) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("can't put the render process in a job object: {e}"));
            }
        };
        let stdout = child.stdout.take();
        let (tx, events) = sync_channel(2);
        // From here on, dropping `host` kills the process.
        let mut host = Self {
            stdin: child.stdin.take(),
            child,
            events,
            gone: false,
            #[cfg(windows)]
            job,
            killed: false,
            #[cfg(unix)]
            reaped: false,
            stderr_log: stderr_log.to_path_buf(),
            #[cfg(target_os = "linux")]
            peak: None,
            #[cfg(target_os = "linux")]
            processes: None,
        };
        let stdout = stdout.ok_or("no stdout")?;
        std::thread::Builder::new()
            .name("render-host-out".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    let recv = match protocol::read(&mut reader) {
                        Ok(Some((event, payload))) => Recv::Event(event, payload),
                        Ok(None) | Err(_) => Recv::Gone,
                    };
                    let gone = matches!(recv, Recv::Gone);
                    if tx.send(recv).is_err() || gone {
                        return;
                    }
                }
            })
            .map_err(|e| format!("can't start a reader thread: {e}"))?;
        if !host.send(&ToHost::Start(start.clone())) {
            return Err("the render process closed its input".into());
        }
        Ok(host)
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    fn send(&mut self, command: &ToHost) -> bool {
        let Some(stdin) = self.stdin.as_mut() else {
            return false;
        };
        stdin
            .write_all(command.line().as_bytes())
            .and_then(|()| stdin.flush())
            .is_ok()
    }

    /// Waits up to `wait` for the process to end by itself.
    pub fn wait_exit(&mut self, wait: Duration) -> Option<std::process::ExitStatus> {
        let until = std::time::Instant::now() + wait;
        loop {
            if let Ok(Some(status)) = self.child.try_wait() {
                #[cfg(unix)]
                {
                    self.reaped = true;
                }
                return Some(status);
            }
            if std::time::Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Host for ProcessHost {
    fn recv(&mut self, wait: Duration) -> Recv {
        if self.gone {
            return Recv::Gone;
        }
        let recv = if wait.is_zero() {
            match self.events.try_recv() {
                Ok(recv) => recv,
                Err(TryRecvError::Empty) => Recv::Idle,
                Err(TryRecvError::Disconnected) => Recv::Gone,
            }
        } else {
            match self.events.recv_timeout(wait) {
                Ok(recv) => recv,
                Err(RecvTimeoutError::Timeout) => Recv::Idle,
                Err(RecvTimeoutError::Disconnected) => Recv::Gone,
            }
        };
        self.gone = matches!(recv, Recv::Gone);
        recv
    }

    fn beat(&mut self) -> bool {
        self.send(&ToHost::Beat)
    }

    fn kill(&mut self) {
        if self.killed {
            return;
        }
        self.killed = true;
        self.stdin = None;
        #[cfg(windows)]
        self.job.terminate();
        #[cfg(unix)]
        if !self.reaped {
            kill_group(self.child.id());
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.after_kill();
    }

    fn sample(&mut self) {
        if !self.killed {
            self.platform_sample();
        }
    }

    fn processes(&mut self) -> Option<u32> {
        self.platform_processes()
    }

    fn peak_memory(&mut self) -> Option<u64> {
        self.platform_peak_memory()
    }

    fn stderr_tail(&mut self) -> Option<String> {
        tail(&self.stderr_log, STDERR_TAIL)
    }
}

impl ProcessHost {
    /// Waits for the job to empty: TerminateJobObject only starts the processes' end.
    #[cfg(windows)]
    fn after_kill(&mut self) {
        let until = std::time::Instant::now() + KILL_WAIT;
        while self.job.active_processes().is_some_and(|n| n > 0) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The group is gone; its last sample is no longer its size.
    #[cfg(target_os = "linux")]
    fn after_kill(&mut self) {
        self.processes = None;
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn after_kill(&mut self) {}

    /// The job keeps its own numbers.
    #[cfg(windows)]
    fn platform_sample(&mut self) {}

    #[cfg(target_os = "linux")]
    fn platform_sample(&mut self) {
        let (processes, bytes) = group_usage(self.child.id());
        self.processes = Some(processes);
        if bytes > 0 {
            self.peak = Some(self.peak.map_or(bytes, |p| p.max(bytes)));
        }
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn platform_sample(&mut self) {}

    #[cfg(windows)]
    fn platform_processes(&self) -> Option<u32> {
        self.job.active_processes()
    }

    #[cfg(target_os = "linux")]
    fn platform_processes(&self) -> Option<u32> {
        self.processes
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn platform_processes(&self) -> Option<u32> {
        None
    }

    #[cfg(windows)]
    fn platform_peak_memory(&self) -> Option<u64> {
        self.job.peak_memory()
    }

    #[cfg(target_os = "linux")]
    fn platform_peak_memory(&self) -> Option<u64> {
        self.peak
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn platform_peak_memory(&self) -> Option<u64> {
        None
    }
}

/// The last `bytes` of a file on one line, control characters dropped. `None` when there is nothing.
fn tail(path: &Path, bytes: u64) -> Option<String> {
    let mut file = crate::file::no_follow(OpenOptions::new().read(true))
        .open(path)
        .ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(bytes))).ok()?;
    let mut end = Vec::new();
    file.take(bytes).read_to_end(&mut end).ok()?;
    let text = crate::hostlog::clean(&String::from_utf8_lossy(&end));
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

impl Drop for ProcessHost {
    fn drop(&mut self) {
        self.kill();
    }
}

#[cfg(windows)]
fn confine(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
}

#[cfg(unix)]
fn confine(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    let parent = std::process::id() as libc::pid_t;
    command.process_group(0);
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        command.pre_exec(move || {
            #[cfg(target_os = "linux")]
            {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL as libc::c_ulong, 0, 0, 0);
                if libc::getppid() != parent {
                    libc::_exit(1);
                }
            }
            let _ = parent;
            libc::setpriority(libc::PRIO_PROCESS, 0, 19);
            Ok(())
        });
    }
}

#[cfg(not(any(windows, unix)))]
fn confine(_command: &mut Command) {}

/// SIGKILL to the process group the render process leads.
#[cfg(unix)]
fn kill_group(pid: u32) {
    if let Ok(pid) = libc::pid_t::try_from(pid)
        && pid > 1
    {
        // SAFETY: a plain syscall; a negative pid names the process group.
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
    }
}

/// How many processes the group `pgid` leads holds, and the sum of their peak resident memory.
#[cfg(target_os = "linux")]
fn group_usage(pgid: u32) -> (u32, u64) {
    let mut processes = 0u32;
    let mut total = 0u64;
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        if stat_pgrp(&stat) != Some(pgid) {
            continue;
        }
        processes += 1;
        let Ok(status) = std::fs::read_to_string(format!("/proc/{pid}/status")) else {
            continue;
        };
        if let Some(kb) = status
            .lines()
            .find_map(|l| l.strip_prefix("VmHWM:"))
            .and_then(|v| v.split_whitespace().next())
            .and_then(|v| v.parse::<u64>().ok())
        {
            total += kb * 1024;
        }
    }
    (processes, total)
}

/// The process group in a `/proc/<pid>/stat` line (field 5, after the `(comm)` that may hold spaces).
#[cfg(target_os = "linux")]
fn stat_pgrp(stat: &str) -> Option<u32> {
    stat.rsplit_once(')')?.1.split_whitespace().nth(2)?.parse().ok()
}

#[cfg(windows)]
mod windows_job {
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
        JOB_OBJECT_LIMIT_JOB_MEMORY, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, QueryInformationJobObject,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows::core::PCWSTR;

    /// What the render process and everything it starts may use together.
    pub const MEMORY_LIMIT: usize = 3 << 30;

    /// A job object handle, closed (and its processes killed) on drop.
    pub struct Job(isize);

    impl Job {
        pub fn new() -> windows::core::Result<Self> {
            // SAFETY: plain Win32 calls on a handle this struct owns.
            unsafe {
                let handle = CreateJobObjectW(None, PCWSTR::null())?;
                let job = Self(handle.0 as isize);
                let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                    | JOB_OBJECT_LIMIT_JOB_MEMORY
                    | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
                limits.JobMemoryLimit = MEMORY_LIMIT;
                SetInformationJobObject(
                    job.handle(),
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )?;
                Ok(job)
            }
        }

        pub fn handle(&self) -> HANDLE {
            HANDLE(self.0 as *mut core::ffi::c_void)
        }

        pub fn assign(&self, child: &Child) -> windows::core::Result<()> {
            // SAFETY: both handles are open for the call.
            unsafe { AssignProcessToJobObject(self.handle(), HANDLE(child.as_raw_handle())) }
        }

        pub fn terminate(&self) {
            // SAFETY: the handle is open.
            let _ = unsafe { TerminateJobObject(self.handle(), 1) };
        }

        pub fn limits(&self) -> Option<JOBOBJECT_EXTENDED_LIMIT_INFORMATION> {
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            // SAFETY: `info` is the size given.
            unsafe {
                QueryInformationJobObject(
                    Some(self.handle()),
                    JobObjectExtendedLimitInformation,
                    (&raw mut info).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                    None,
                )
            }
            .ok()?;
            Some(info)
        }

        pub fn peak_memory(&self) -> Option<u64> {
            self.limits()
                .map(|i| i.PeakJobMemoryUsed as u64)
                .filter(|&b| b > 0)
        }

        pub fn active_processes(&self) -> Option<u32> {
            use windows::Win32::System::JobObjects::{
                JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
            };
            let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
            // SAFETY: `info` is the size given.
            unsafe {
                QueryInformationJobObject(
                    Some(self.handle()),
                    JobObjectBasicAccountingInformation,
                    (&raw mut info).cast(),
                    size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                    None,
                )
            }
            .ok()?;
            Some(info.ActiveProcesses)
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is ours; closing the last one kills what is left in the job.
            let _ = unsafe { CloseHandle(self.handle()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn start() -> Start {
        Start {
            root: PathBuf::from("/nowhere"),
            page: "index.html".into(),
            input: serde_json::Value::Null,
            start: 0,
            parent: std::process::id(),
        }
    }

    #[test]
    fn the_host_is_found_in_order_and_no_render_refuses() {
        let dir = TempDir::new("locate");
        let data = dir.path().join("data");
        let beside = dir.path().join("app");
        let chosen = dir.path().join("chosen-host");
        let from_env = dir.path().join("env-host");
        std::fs::create_dir_all(data.join("bin")).unwrap();
        std::fs::create_dir_all(&beside).unwrap();
        let program = |l: Result<Located, String>| l.map(|l| l.program);
        assert!(locate_with(None, None, None, Some(&beside), &data).is_err());
        std::fs::write(data.join("bin").join(HOST_FILE), "").unwrap();
        assert_eq!(
            program(locate_with(None, None, None, Some(&beside), &data)),
            Ok(data.join("bin").join(HOST_FILE))
        );
        std::fs::write(beside.join(HOST_FILE), "").unwrap();
        assert_eq!(
            program(locate_with(None, None, None, Some(&beside), &data)),
            Ok(beside.join(HOST_FILE))
        );
        std::fs::write(&chosen, "").unwrap();
        assert_eq!(
            program(locate_with(None, None, Some(&chosen), Some(&beside), &data)),
            Ok(chosen.clone())
        );
        std::fs::write(&from_env, "").unwrap();
        let found = locate_with(
            None,
            Some(from_env.clone().into()),
            Some(&chosen),
            Some(&beside),
            &data,
        )
        .unwrap();
        assert_eq!(found.program, from_env);
        assert_eq!(
            found.args,
            vec![
                OsString::from(HOST_MODE),
                "--data".into(),
                data.clone().into_os_string()
            ]
        );
        assert_eq!(
            locate_with(
                Some("1".into()),
                Some(from_env.into()),
                None,
                Some(&beside),
                &data
            ),
            Err("SWOFTY_NO_RENDER=1".into())
        );
        assert!(locate_with(Some("0".into()), None, None, Some(&beside), &data).is_ok());
    }

    #[cfg(target_os = "linux")]
    fn sh(script: &str) -> Located {
        Located {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
        }
    }

    #[cfg(target_os = "linux")]
    fn gone(pid: u32) -> bool {
        // A zombie is dead too: it only waits for its new parent to reap it.
        match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Err(_) => true,
            Ok(stat) => stat
                .rsplit_once(')')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z')),
        }
    }

    #[cfg(target_os = "linux")]
    fn wait_for(what: impl Fn() -> bool) -> bool {
        for _ in 0..250 {
            if what() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn killing_the_host_kills_everything_it_started() {
        let dir = TempDir::new("process-group");
        let pids = dir.path().join("pids");
        let script = format!("sleep 60 & echo $! > '{}'; sleep 60", pids.display());
        let mut host = ProcessHost::start(&sh(&script), &dir.path().join("stderr.log"), &start()).unwrap();
        assert!(wait_for(
            || std::fs::read_to_string(&pids).is_ok_and(|t| t.ends_with('\n'))
        ));
        let grandchild: u32 = std::fs::read_to_string(pids).unwrap().trim().parse().unwrap();
        let stat = std::fs::read_to_string(format!("/proc/{grandchild}/stat")).unwrap();
        assert_eq!(
            stat_pgrp(&stat),
            Some(host.id()),
            "the grandchild is in the host's group"
        );
        assert!(!gone(grandchild));
        host.sample();
        assert!(
            host.processes().is_some_and(|n| n >= 2),
            "the sample counts the group"
        );
        assert!(host.peak_memory().is_some_and(|b| b > 0));
        host.kill();
        assert!(wait_for(|| gone(grandchild)), "the grandchild outlived the kill");
        assert_eq!(host.processes(), None, "no stale count after the kill");
        assert!(
            host.peak_memory().is_some(),
            "the peak sampled before the kill stays"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_end_of_stderr_is_kept_and_a_link_there_is_not_followed() {
        let dir = TempDir::new("process-stderr");
        let outside = dir.path().join("outside.txt");
        std::fs::write(&outside, "keep").unwrap();
        let log = dir.path().join("stderr.log");
        std::os::unix::fs::symlink(&outside, &log).unwrap();
        let script = r#"read line; printf 'starting\nGtk-WARNING: \033[1mcannot open display\r\n' >&2"#;
        let mut host = ProcessHost::start(&sh(script), &log, &start()).unwrap();
        let mut ended = false;
        for _ in 0..100 {
            if matches!(host.recv(Duration::from_millis(50)), Recv::Gone) {
                ended = true;
                break;
            }
        }
        assert!(ended);
        assert_eq!(
            host.stderr_tail().as_deref(),
            Some("starting Gtk-WARNING: [1mcannot open display")
        );
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep");
        assert!(!crate::file::is_link(&log));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_host_runs_at_nice_19_and_reads_its_start_line() {
        let dir = TempDir::new("process-nice");
        let got = dir.path().join("got");
        let script = format!("head -n 1 > '{}'; sleep 60", got.display());
        let mut host = ProcessHost::start(&sh(&script), &dir.path().join("stderr.log"), &start()).unwrap();
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", host.id())).unwrap();
        let nice: i32 = stat
            .rsplit_once(')')
            .unwrap()
            .1
            .split_whitespace()
            .nth(16)
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(nice, 19);
        assert!(wait_for(
            || std::fs::read_to_string(&got).is_ok_and(|t| t.ends_with('\n'))
        ));
        let line = std::fs::read_to_string(got).unwrap();
        assert_eq!(ToHost::parse(&line), Some(ToHost::Start(start())));
        host.kill();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_host_dies_with_the_thread_that_started_it() {
        let dir = TempDir::new("process-pdeathsig");
        let stderr = dir.path().join("stderr.log");
        let mut host =
            std::thread::spawn(move || ProcessHost::start(&sh("sleep 60"), &stderr, &start()).unwrap())
                .join()
                .unwrap();
        let status = host
            .wait_exit(Duration::from_secs(5))
            .expect("the host outlived its parent thread");
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(libc::SIGKILL));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn events_arrive_and_a_closed_stream_is_gone() {
        let dir = TempDir::new("process-events");
        let script = r#"read line; printf '{"ev":"prepared","frames":2}\n{"ev":"frame","i":0,"len":3}\nabc'"#;
        let mut host = ProcessHost::start(&sh(script), &dir.path().join("stderr.log"), &start()).unwrap();
        let mut seen = Vec::new();
        for _ in 0..100 {
            match host.recv(Duration::from_millis(50)) {
                Recv::Event(e, p) => seen.push((e, p)),
                Recv::Idle => {}
                Recv::Gone => break,
            }
        }
        use crate::protocol::FromHost;
        assert_eq!(
            seen,
            vec![
                (FromHost::Prepared { frames: 2 }, vec![]),
                (FromHost::Frame { i: 0, len: 3 }, b"abc".to_vec())
            ]
        );
        assert!(matches!(host.recv(Duration::ZERO), Recv::Gone));
    }

    #[cfg(windows)]
    #[test]
    fn the_host_and_its_children_live_in_a_job_that_kills_them_all() {
        let dir = TempDir::new("process-job");
        let located = Located {
            program: "cmd.exe".into(),
            args: vec!["/c".into(), "ping -n 60 127.0.0.1 >nul".into()],
        };
        let mut host = ProcessHost::start(&located, &dir.path().join("stderr.log"), &start()).unwrap();
        let limits = host.job.limits().unwrap();
        let flags = limits.BasicLimitInformation.LimitFlags.0;
        use windows::Win32::System::JobObjects::{
            JOB_OBJECT_LIMIT_JOB_MEMORY, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        assert_ne!(flags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE.0, 0);
        assert_ne!(flags & JOB_OBJECT_LIMIT_JOB_MEMORY.0, 0);
        assert_eq!(limits.JobMemoryLimit, windows_job::MEMORY_LIMIT);
        let mut both = false;
        for _ in 0..250 {
            if host.job.active_processes().is_some_and(|n| n >= 2) {
                both = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(both, "cmd and the ping it started are both in the job");
        host.kill();
        assert_eq!(host.processes(), Some(0), "the kill waits for the job to empty");
    }

    #[cfg(windows)]
    #[test]
    fn closing_the_job_kills_its_processes() {
        let job = windows_job::Job::new().unwrap();
        let mut child = Command::new("cmd.exe")
            .args(["/c", "ping -n 60 127.0.0.1 >nul"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        job.assign(&child).unwrap();
        drop(job);
        let mut ended = false;
        for _ in 0..250 {
            if child.try_wait().unwrap().is_some() {
                ended = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(ended, "the job's last handle closed but its process lives");
    }
}
