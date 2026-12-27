//! When Windows refuses a memory request, Rust ends the program on the spot. That is no panic, and a window program has
//! nowhere to show Rust's message, so the launcher just vanished. The allocator here first writes the request to the
//! launcher's log. The program goes on after the line only where the code asked in a way that can fail.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

use swofty_core::diagnostics::live_memory;

use super::app_log;

#[global_allocator]
static MEMORY: Watched = Watched;

/// The most lines one run writes.
const LINES: u32 = 8;
/// Given back when a request is refused, so that writing the line finds memory.
const RESERVE: Layout = Layout::new::<[u64; 32 << 10]>();

static LOG: OnceLock<PathBuf> = OnceLock::new();
static KEPT: AtomicPtr<u8> = AtomicPtr::new(std::ptr::null_mut());
static WRITING: AtomicBool = AtomicBool::new(false);
static WRITTEN: AtomicU32 = AtomicU32::new(0);

struct Watched;

// SAFETY: every request goes to the system's allocator as it is and gets its answer.
unsafe impl GlobalAlloc for Watched {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps to the contract of `alloc`.
        told(unsafe { System.alloc(layout) }, layout.size())
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps to the contract of `alloc_zeroed`.
        told(unsafe { System.alloc_zeroed(layout) }, layout.size())
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller keeps to the contract of `realloc`.
        told(unsafe { System.realloc(at, layout, size) }, size)
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        // SAFETY: the caller keeps to the contract of `dealloc`.
        unsafe { System.dealloc(at, layout) }
    }
}

#[inline]
fn told(answer: *mut u8, size: usize) -> *mut u8 {
    if answer.is_null() {
        refused(size);
    }
    answer
}

/// From now on a refused request is written to `log`.
pub(super) fn watch(log: &Path) {
    if LOG.set(log.to_path_buf()).is_ok() {
        keep();
    }
}

fn keep() {
    // SAFETY: the layout has a size.
    let kept = unsafe { System.alloc(RESERVE) };
    give_back(KEPT.swap(kept, Ordering::AcqRel));
}

fn give_back(kept: *mut u8) {
    if !kept.is_null() {
        // SAFETY: only `keep` stores a block, with this layout, and the swap gave it to this caller alone.
        unsafe { System.dealloc(kept, RESERVE) };
    }
}

/// Takes no lock: the thread may hold any. Its own requests may be refused as well, so only one call writes at a time.
#[cold]
#[inline(never)]
fn refused(size: usize) {
    let Some(log) = LOG.get() else {
        return;
    };
    if WRITING.swap(true, Ordering::AcqRel) {
        return;
    }
    if WRITTEN.fetch_add(1, Ordering::Relaxed) < LINES {
        give_back(KEPT.swap(std::ptr::null_mut(), Ordering::AcqRel));
        // An allocator must not unwind.
        std::panic::catch_unwind(|| app_log::append(log, &line(size, live_memory::now(), &places()))).ok();
        keep();
    }
    WRITING.store(false, Ordering::Release);
}

fn line(size: usize, memory: Option<String>, places: &[usize]) -> String {
    let mut line = String::new();
    write!(line, "memory: a request for {size} bytes was refused").ok();
    if let Some(memory) = memory {
        write!(line, "; {memory}").ok();
    }
    for (n, place) in places.iter().enumerate() {
        line.push_str(if n == 0 { "; asked for at " } else { " < " });
        write!(line, "+{place:#x}").ok();
    }
    line
}

/// Where in the launcher's program the request came from, the innermost call first. The released program has no names,
/// so these are offsets from its start.
#[cfg(windows)]
fn places() -> Vec<usize> {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn RtlCaptureStackBackTrace(skip: u32, most: u32, places: *mut *mut c_void, hash: *mut u32) -> u16;
        fn RtlPcToFileHeader(place: *const c_void, base: *mut *mut c_void) -> *mut c_void;
    }
    let mut calls = [std::ptr::null_mut(); 32];
    // SAFETY: `calls` holds as many places as the call may write, and the hash may be left out.
    let count =
        unsafe { RtlCaptureStackBackTrace(0, calls.len() as u32, calls.as_mut_ptr(), std::ptr::null_mut()) };
    // SAFETY: no name asks for the program itself, which stays loaded.
    let program = unsafe { GetModuleHandleW(std::ptr::null()) };
    calls[..usize::from(count)]
        .iter()
        .filter(|&&call| {
            let mut base = std::ptr::null_mut();
            // SAFETY: `call` is only looked up, and `base` outlives the call.
            unsafe { RtlPcToFileHeader(call, &mut base) == program }
        })
        .map(|&call| call as usize - program as usize)
        .collect()
}

#[cfg(not(windows))]
fn places() -> Vec<usize> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG_OF_THE_CHILD: &str = "SWOFTY_TEST_OUT_OF_MEMORY_LOG";
    /// More than any PC can give, and little enough to be asked for.
    const TOO_MUCH: usize = 1 << 62;

    #[test]
    fn a_refused_request_is_in_the_log_before_the_program_ends() {
        if let Some(log) = std::env::var_os(LOG_OF_THE_CHILD) {
            watch(Path::new(&log));
            let mut may_fail = Vec::<u8>::new();
            assert!(may_fail.try_reserve_exact(TOO_MUCH - 1).is_err());
            std::hint::black_box(&may_fail);
            drop(std::hint::black_box(Vec::<u8>::with_capacity(TOO_MUCH)));
            unreachable!("the request was granted");
        }
        let log = std::env::temp_dir().join(format!("swofty-out-of-memory-{}.log", std::process::id()));
        std::fs::remove_file(&log).ok();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--test-threads=1"])
            .arg("app::out_of_memory::tests::a_refused_request_is_in_the_log_before_the_program_ends")
            .env(LOG_OF_THE_CHILD, &log)
            .output()
            .unwrap();
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        std::fs::remove_file(&log).ok();
        assert!(!child.status.success());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        for (line, size) in lines.iter().zip([TOO_MUCH - 1, TOO_MUCH]) {
            assert!(
                line.contains(&format!("memory: a request for {size} bytes was refused; ")),
                "{line}"
            );
            assert_eq!(line.contains("; asked for at +0x"), cfg!(windows), "{line}");
        }
    }

    #[test]
    fn the_line_names_the_size_the_memory_and_the_places() {
        assert_eq!(
            line(64, Some("commit free 2 MB".into()), &[0x10, 0x2f]),
            "memory: a request for 64 bytes was refused; commit free 2 MB; asked for at +0x10 < +0x2f"
        );
        assert_eq!(line(64, None, &[]), "memory: a request for 64 bytes was refused");
    }
}
