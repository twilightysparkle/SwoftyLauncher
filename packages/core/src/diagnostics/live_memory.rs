//! How much memory the PC and this process have at the moment, for the log lines around long work and a window
//! that stopped answering.

use std::time::{Duration, Instant};

/// MEMORYSTATUSEX.
#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
pub(crate) struct MemoryStatus {
    length: u32,
    load: u32,
    pub(crate) total_phys: u64,
    pub(crate) avail_phys: u64,
    pub(crate) total_page_file: u64,
    pub(crate) avail_page_file: u64,
    total_virtual: u64,
    avail_virtual: u64,
    avail_extended_virtual: u64,
}

#[cfg(windows)]
pub(crate) fn status() -> Option<MemoryStatus> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
    }
    let mut status = MemoryStatus {
        length: std::mem::size_of::<MemoryStatus>() as u32,
        ..MemoryStatus::default()
    };
    // SAFETY: `status` is a MEMORYSTATUSEX with its length set, and it
    // outlives the call.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    ok.then_some(status)
}

/// This process's working set and private bytes.
#[cfg(windows)]
fn own_bytes() -> Option<(u64, u64)> {
    use std::ffi::c_void;

    /// PROCESS_MEMORY_COUNTERS_EX.
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        peak_paged_pool: usize,
        paged_pool: usize,
        peak_non_paged_pool: usize,
        non_paged_pool: usize,
        page_file: usize,
        peak_page_file: usize,
        private: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(process: *mut c_void, counters: *mut Counters, size: u32) -> i32;
    }
    let size = std::mem::size_of::<Counters>() as u32;
    let mut counters = Counters {
        size,
        ..Counters::default()
    };
    // SAFETY: `counters` is a PROCESS_MEMORY_COUNTERS_EX of `size` bytes that
    // outlives the call, and the handle is this process's pseudo handle.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) } != 0;
    ok.then_some((counters.working_set as u64, counters.private as u64))
}

#[cfg(windows)]
fn private_bytes() -> Option<u64> {
    own_bytes().map(|(_, private)| private)
}

/// This process's own memory in MiB, as `give_back_freed` reports it: anonymous memory resident and swapped on
/// Linux, working set and private commit on Windows.
type Own = [(&'static str, u64); 2];

#[cfg(target_os = "linux")]
fn own_mib() -> Option<Own> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let (resident, swapped) = super::launcher_memory::anonymous_kib(&status);
    Some([("resident", resident >> 10), ("swapped", swapped >> 10)])
}

#[cfg(windows)]
fn own_mib() -> Option<Own> {
    let (working_set, private) = own_bytes()?;
    Some([
        ("working set", working_set >> 20),
        ("private commit", private >> 20),
    ])
}

#[cfg(not(any(target_os = "linux", windows)))]
fn own_mib() -> Option<Own> {
    None
}

/// glibc keeps what was freed in its arenas, one per thread that allocated, until asked for it back.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn release() {
    // SAFETY: `malloc_trim` takes no pointer and may run while other threads allocate.
    unsafe { libc::malloc_trim(0) };
}

/// Compacts the process's heap, which decommits what it can of the freed blocks. The working set is left alone:
/// emptying it only moves pages to the page file.
#[cfg(windows)]
fn release() {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetProcessHeap() -> *mut c_void;
        fn HeapCompact(heap: *mut c_void, flags: u32) -> usize;
    }
    // SAFETY: the handle is this process's own heap, and compacting it moves no block of ours.
    unsafe {
        HeapCompact(GetProcessHeap(), 0);
    }
}

#[cfg(not(any(all(target_os = "linux", target_env = "gnu"), windows)))]
fn release() {}

/// Runs `drop_owned` and hands the memory this process has freed back to the system, for a process that is about to
/// wait a long time after heavy work. Says what it held before and after and how long that took; `None` where the
/// figures can't be read.
pub fn give_back_freed(drop_owned: impl FnOnce()) -> Option<String> {
    let before = own_mib();
    let started = Instant::now();
    drop_owned();
    release();
    let took = started.elapsed();
    Some(given_back_line(before?, own_mib()?, took))
}

fn given_back_line(before: Own, after: Own, took: Duration) -> String {
    let [first, second] = [0, 1].map(|i| format!("{} {} -> {}", before[i].0, before[i].1, after[i].1));
    format!(
        "the wrapper before the game starts, giving freed memory back, MiB {first}, {second}; took {} ms",
        took.as_millis()
    )
}

/// How long Windows has run without a restart.
#[cfg(windows)]
pub(crate) fn uptime() -> Option<Duration> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount64() -> u64;
    }
    // SAFETY: the call takes nothing and can't fail.
    Some(Duration::from_millis(unsafe { GetTickCount64() }))
}

#[cfg(not(windows))]
pub(crate) fn uptime() -> Option<Duration> {
    None
}

/// The bytes in the Windows kernel's paged and nonpaged pools, which no process holds.
#[cfg(windows)]
fn kernel_pools() -> Option<(u64, u64)> {
    /// PERFORMANCE_INFORMATION.
    #[repr(C)]
    #[derive(Default)]
    struct Performance {
        size: u32,
        commit_total: usize,
        commit_limit: usize,
        commit_peak: usize,
        physical_total: usize,
        physical_available: usize,
        system_cache: usize,
        kernel_total: usize,
        kernel_paged: usize,
        kernel_nonpaged: usize,
        page_size: usize,
        handles: u32,
        processes: u32,
        threads: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn K32GetPerformanceInfo(info: *mut Performance, size: u32) -> i32;
    }
    let size = std::mem::size_of::<Performance>() as u32;
    let mut info = Performance {
        size,
        ..Performance::default()
    };
    // SAFETY: `info` is a PERFORMANCE_INFORMATION of `size` bytes that outlives the call.
    let ok = unsafe { K32GetPerformanceInfo(&mut info, size) } != 0;
    let bytes = |pages: usize| pages as u64 * info.page_size as u64;
    ok.then(|| (bytes(info.kernel_paged), bytes(info.kernel_nonpaged)))
}

#[cfg(not(windows))]
fn kernel_pools() -> Option<(u64, u64)> {
    None
}

fn windows_text(up: Option<Duration>, pools: Option<(u64, u64)>) -> String {
    let up = up.map_or_else(String::new, |up| {
        format!("; Windows up {} h", up.as_secs() / 3600)
    });
    let pools = pools.map_or_else(String::new, |(paged, nonpaged)| {
        format!(
            "; Windows kernel {} MB paged, {} MB nonpaged",
            mb(paged),
            mb(nonpaged)
        )
    });
    up + &pools
}

/// How long Windows has run and what its kernel holds, to go after the memory line.
pub fn windows() -> String {
    windows_text(uptime(), kernel_pools())
}

fn mb(bytes: u64) -> u64 {
    bytes >> 20
}

fn text(process: Option<u64>, ram_free: u64, commit_free: u64) -> String {
    let process = process.map_or_else(String::new, |b| format!("launcher {} MB, ", mb(b)));
    format!(
        "{process}RAM free {} MB, commit free {} MB",
        mb(ram_free),
        mb(commit_free)
    )
}

/// The memory line, or nothing where it can't be read.
#[cfg(windows)]
pub fn now() -> Option<String> {
    status().map(|s| text(private_bytes(), s.avail_phys, s.avail_page_file))
}

#[cfg(not(windows))]
pub fn now() -> Option<String> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let own = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb = |from: &str, key: &str| {
        let line = from.lines().find_map(|l| l.strip_prefix(key))?;
        line.trim()
            .trim_end_matches("kB")
            .trim()
            .parse::<u64>()
            .ok()
            .map(|k| k * 1024)
    };
    let ram = kb(&meminfo, "MemAvailable:")?;
    let swap = kb(&meminfo, "SwapFree:").unwrap_or(0);
    Some(text(kb(&own, "VmRSS:"), ram, ram + swap))
}

const STALL_SECS: u64 = 10;
const STALL_AGAIN_SECS: u64 = 30;

/// What to log for a window whose UI thread last answered `age` seconds ago; `reported` is the age last logged.
pub fn stall_line(age: u64, reported: &mut u64) -> Option<String> {
    if age < STALL_SECS {
        let was = std::mem::take(reported);
        return (was > 0).then(|| format!("ui: the window answers again after at least {was} s"));
    }
    if *reported > 0 && age < *reported + STALL_AGAIN_SECS {
        return None;
    }
    *reported = age;
    let memory = now().map_or_else(String::new, |m| format!("; {m}"));
    Some(format!("ui: the window has not answered for {age} s{memory}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stalled_window_is_logged_once_then_now_and_again_until_it_answers() {
        let mut reported = 0;
        assert_eq!(stall_line(3, &mut reported), None);
        assert!(stall_line(12, &mut reported).unwrap().contains("for 12 s"));
        assert_eq!(stall_line(17, &mut reported), None);
        assert!(stall_line(42, &mut reported).unwrap().contains("for 42 s"));
        assert_eq!(
            stall_line(1, &mut reported).as_deref(),
            Some("ui: the window answers again after at least 42 s")
        );
        assert_eq!(stall_line(1, &mut reported), None);
    }

    #[test]
    fn the_time_since_a_restart_and_the_kernels_memory_follow_the_line() {
        let up = Some(Duration::from_secs(366 * 3600 + 1500));
        assert_eq!(
            windows_text(up, Some((3700 << 20, 3900 << 20))),
            "; Windows up 366 h; Windows kernel 3700 MB paged, 3900 MB nonpaged"
        );
        assert_eq!(windows_text(None, None), "");
    }

    #[test]
    fn the_line_names_each_figure_in_megabytes() {
        assert_eq!(
            text(Some(3 << 30), 1 << 30, 2 << 20),
            "launcher 3072 MB, RAM free 1024 MB, commit free 2 MB"
        );
        assert_eq!(text(None, 0, 0), "RAM free 0 MB, commit free 0 MB");
    }

    #[test]
    fn the_given_back_line_keeps_each_figure_apart() {
        assert_eq!(
            given_back_line(
                [("resident", 1400), ("swapped", 60)],
                [("resident", 210), ("swapped", 55)],
                Duration::from_millis(85),
            ),
            "the wrapper before the game starts, giving freed memory back, MiB resident 1400 -> 210, \
             swapped 60 -> 55; took 85 ms"
        );
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn freed_memory_goes_back_to_the_system() {
        // Small blocks come from an arena. Every 256th stays, so the arena can't shrink from its end.
        let blocks: Vec<Vec<u8>> = (0..256 << 10).map(|_| vec![1; 1024]).collect();
        let kept: Vec<Vec<u8>> = blocks.into_iter().step_by(256).collect();
        let held = || own_mib().unwrap().iter().map(|(_, mib)| mib).sum::<u64>();
        let before = held();
        release();
        let after = held();
        assert!(after + 150 < before, "{before} MiB before, {after} MiB after");
        assert_eq!(kept.len(), 1024);
    }
}
