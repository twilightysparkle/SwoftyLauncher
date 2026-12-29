//! Which programs use a folder, for telling the player what to close.

use std::path::Path;
use std::time::Duration;

/// The programs besides this one that have a file or folder in `folder` open or work in it, by the names of their exe
/// files. It looks for up to `patience`, so it may miss some of a large folder. Empty where the system doesn't say.
#[cfg(windows)]
pub fn using(folder: &Path, patience: Duration) -> Vec<String> {
    use std::collections::BTreeSet;
    use std::sync::Mutex;
    use std::time::Instant;

    /// Enough programs to close at once.
    const MOST: usize = 5;
    let until = Instant::now() + patience;
    let found: Mutex<BTreeSet<String>> = Mutex::default();
    let mut entries = vec![folder.to_path_buf()];
    let mut folders = entries.clone();
    while let Some(inside) = folders.pop().filter(|_| Instant::now() < until) {
        for entry in std::fs::read_dir(inside).into_iter().flatten().flatten() {
            // Links aren't followed: what they lead to is no part of the folder.
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push(entry.path());
            }
            entries.push(entry.path());
        }
    }
    crate::parallel::over_files(&entries, 8, |path| {
        let enough = || found.lock().unwrap_or_else(|e| e.into_inner()).len() >= MOST;
        if Instant::now() >= until || !win32::in_use(path) || enough() {
            return;
        }
        let names = win32::users(path)
            .into_iter()
            .filter(|&pid| pid != std::process::id())
            .filter_map(super::image::image_path)
            .filter_map(|exe| Some(Path::new(&exe).file_name()?.to_string_lossy().into_owned()));
        found.lock().unwrap_or_else(|e| e.into_inner()).extend(names);
    });
    let mut found: Vec<String> = found
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_iter()
        .collect();
    found.truncate(MOST);
    found
}

#[cfg(not(windows))]
pub fn using(_: &Path, _: Duration) -> Vec<String> {
    Vec::new()
}

#[cfg(windows)]
mod win32 {
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const READ_ATTRIBUTES: u32 = 0x80;
    const SHARING_VIOLATION: i32 = 32;

    fn open(path: &Path, access: u32, share: u32) -> std::io::Result<File> {
        OpenOptions::new()
            .access_mode(access)
            .share_mode(share)
            .custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT)
            .open(path)
    }

    /// Whether anyone has `path` open: sharing it with nobody fails then. Far quicker than [`users`].
    pub(super) fn in_use(path: &Path) -> bool {
        const GENERIC_READ: u32 = 0x8000_0000;
        open(path, GENERIC_READ, 0).is_err_and(|e| e.raw_os_error() == Some(SHARING_VIOLATION))
    }

    /// The ids of the processes that have `path` open.
    pub(super) fn users(path: &Path) -> Vec<u32> {
        const FILE_PROCESS_IDS_USING_FILE_INFORMATION: i32 = 47;
        #[link(name = "ntdll")]
        unsafe extern "system" {
            fn NtQueryInformationFile(
                file: *mut c_void,
                status: *mut [usize; 2],
                out: *mut c_void,
                len: u32,
                class: i32,
            ) -> i32;
        }
        let Ok(file) = open(path, READ_ATTRIBUTES, 7) else {
            return Vec::new();
        };
        // How many ids there are, in the size of one, and the ids.
        let mut out = [0usize; 512];
        let mut status = [0usize; 2];
        // SAFETY: the handle is open until `file` drops, and both buffers are writable, aligned and as long as stated.
        let result = unsafe {
            NtQueryInformationFile(
                file.as_raw_handle(),
                &mut status,
                out.as_mut_ptr().cast(),
                std::mem::size_of_val(&out) as u32,
                FILE_PROCESS_IDS_USING_FILE_INFORMATION,
            )
        };
        if result != 0 {
            return Vec::new();
        }
        // The count is 32 bits, with padding after it that isn't set.
        let count = (out[0] as u32 as usize).min(out.len() - 1);
        out[1..=count].iter().map(|&pid| pid as u32).collect()
    }
}
