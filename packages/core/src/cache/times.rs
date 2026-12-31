//! When a file last changed, for what is kept about it between builds.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// When a file was last written and when its inode last changed, in nanoseconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Times {
    pub modified: i128,
    pub changed: i128,
}

pub(crate) fn times_of(path: &Path) -> Option<Times> {
    let meta = std::fs::metadata(path).ok()?;
    times(path, &meta)
}

#[cfg(unix)]
pub(crate) fn times(_: &Path, meta: &std::fs::Metadata) -> Option<Times> {
    use std::os::unix::fs::MetadataExt;
    let ns = |secs: i64, nanos: i64| secs as i128 * 1_000_000_000 + nanos as i128;
    Some(Times {
        modified: ns(meta.mtime(), meta.mtime_nsec()),
        changed: ns(meta.ctime(), meta.ctime_nsec()),
    })
}

#[cfg(windows)]
pub(crate) fn times(path: &Path, _: &std::fs::Metadata) -> Option<Times> {
    let info = win32::basic_info(path).filter(|i| i.change != 0)?;
    let ns = |filetime: i64| (filetime as i128 - win32::UNIX_EPOCH) * 100;
    Some(Times {
        modified: ns(info.last_write),
        changed: ns(info.change),
    })
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn times(_: &Path, _: &std::fs::Metadata) -> Option<Times> {
    None
}

#[cfg(windows)]
mod win32 {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    /// 1970-01-01 in FILETIME units, 100 ns since 1601-01-01.
    pub const UNIX_EPOCH: i128 = 116_444_736_000_000_000;
    const FILE_BASIC_INFO: i32 = 0;

    #[repr(C)]
    #[derive(Default)]
    pub struct BasicInfo {
        pub creation: i64,
        pub last_access: i64,
        pub last_write: i64,
        pub change: i64,
        pub attributes: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(file: *mut c_void, class: i32, info: *mut c_void, size: u32) -> i32;
    }

    pub fn basic_info(path: &Path) -> Option<BasicInfo> {
        let file = std::fs::File::open(path).ok()?;
        let mut info = BasicInfo::default();
        // SAFETY: the handle is open for the call, and `info` is a FILE_BASIC_INFO of the size passed.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FILE_BASIC_INFO,
                (&mut info as *mut BasicInfo).cast(),
                std::mem::size_of::<BasicInfo>() as u32,
            )
        };
        (ok != 0).then_some(info)
    }
}
