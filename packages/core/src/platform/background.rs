use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

static INTERRUPTS: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());

/// Asks background readers to let go of their files, before an addon folder in `addons` is moved or removed.
pub fn interrupt(addons: &Path) {
    let mut held = INTERRUPTS.lock().unwrap_or_else(PoisonError::into_inner);
    *held.entry(addons.to_path_buf()).or_default() += 1;
}

/// How often [`interrupt`] has been called for `addons`; a reader ends once this moves.
pub fn interrupts(addons: &Path) -> u64 {
    let held = INTERRUPTS.lock().unwrap_or_else(PoisonError::into_inner);
    held.get(addons).copied().unwrap_or_default()
}

/// Puts this thread's disk and CPU use behind everyone else's until dropped, where Windows offers it.
pub struct Background(());

impl Background {
    #[must_use]
    pub fn begin() -> Self {
        set(true);
        Self(())
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        set(false);
    }
}

#[cfg(windows)]
fn set(on: bool) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: i32) -> i32;
    }
    const THREAD_MODE_BACKGROUND_BEGIN: i32 = 0x0001_0000;
    const THREAD_MODE_BACKGROUND_END: i32 = 0x0002_0000;
    let mode = if on {
        THREAD_MODE_BACKGROUND_BEGIN
    } else {
        THREAD_MODE_BACKGROUND_END
    };
    // SAFETY: the pseudo handle of the current thread is always valid, and both values are documented modes.
    unsafe {
        SetThreadPriority(GetCurrentThread(), mode);
    }
}

#[cfg(not(windows))]
fn set(_on: bool) {}
