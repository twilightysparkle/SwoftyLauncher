//! The SHA-256 of each small build source, kept between builds of a profile so an unchanged Play does not
//! read every source again. An entry is reused only while the file's size, modified time and change time
//! all match. A write to the file moves its change time (the inode's ctime on Linux, ChangeTime on Windows),
//! and copying tools never set that time back, even ones that restore the modified time, as `cp -p` does.
//! A file system that keeps no change time keeps no digests.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::game_folder::baseline::hex;
use crate::parallel::{LOOKING, over_files, readers, try_in_parallel};
use crate::{Result, io_err};

const VERSION: u32 = 1;

/// A file changed this recently may be written again within the same tick of the file system's clock,
/// leaving all three times as they were, so its digest is not kept.
pub(super) const SETTLED: Duration = Duration::from_secs(2);

/// When a file was last written and when its inode last changed, in nanoseconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Times {
    pub modified: i128,
    pub changed: i128,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    size: u64,
    times: Times,
    sha256: String,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    version: u32,
    entries: BTreeMap<String, Entry>,
}

/// The digests a build may reuse and the ones it computed, saved for the next build.
#[derive(Default)]
pub(super) struct Digests {
    at: Option<PathBuf>,
    kept: BTreeMap<String, Entry>,
    used: BTreeMap<String, Entry>,
    settled: Duration,
    #[cfg(test)]
    pub read: usize,
}

impl Digests {
    /// No digests kept: every source is read.
    #[cfg(test)]
    pub fn none() -> Self {
        Self::default()
    }

    /// The digests saved at `at`; none when the file is missing, unreadable or of another version.
    pub fn load(at: PathBuf) -> Self {
        let kept = std::fs::read(&at)
            .ok()
            .and_then(|data| serde_json::from_slice::<File>(&data).ok())
            .filter(|f| f.version == VERSION)
            .map(|f| f.entries)
            .unwrap_or_default();
        Self {
            at: Some(at),
            kept,
            settled: SETTLED,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub fn settled_after(mut self, settled: Duration) -> Self {
        self.settled = settled;
        self
    }

    /// The SHA-256 of the file at `path`, whose metadata is `meta`: the kept one when its size, modified
    /// time and change time are unchanged, else read from the file. A path that is not UTF-8 is always read.
    #[cfg(test)]
    pub fn sha256(&mut self, path: &Path, meta: &std::fs::Metadata) -> Result<String> {
        self.sha256_at(path, meta, times(path, meta))
    }

    /// [`Digests::sha256`] with the file's `times`, which a caller with many files looks up on several threads.
    pub fn sha256_at(
        &mut self,
        path: &Path,
        meta: &std::fs::Metadata,
        times: Option<Times>,
    ) -> Result<String> {
        let found = match self.known(path, meta, times) {
            Some(found) => found,
            None => {
                #[cfg(test)]
                {
                    self.read += 1;
                }
                read(path, times, self.settled)?
            }
        };
        Ok(self.take(found))
    }

    /// [`Digests::sha256`] of each of `files`, which are in `folders`, in their order. They are looked up on several
    /// threads, and so are the ones to read where the drive gains from it.
    pub fn sha256_all(
        &mut self,
        files: &[(&Path, &std::fs::Metadata)],
        folders: &BTreeSet<PathBuf>,
    ) -> Result<Vec<String>> {
        let looked = over_files(files, LOOKING, |(path, meta)| {
            let times = times(path, meta);
            (times, self.known(path, meta, times))
        });
        let unknown: Vec<(&Path, Option<Times>)> = (files.iter().zip(&looked))
            .filter(|(_, (_, known))| known.is_none())
            .map(|((path, _), (times, _))| (*path, *times))
            .collect();
        let threads = match unknown.len() {
            0 | 1 => 1,
            _ => readers(folders.iter().map(PathBuf::as_path)),
        };
        let settled = self.settled;
        let mut fresh =
            try_in_parallel(&unknown, threads, |(path, times)| read(path, *times, settled))?.into_iter();
        #[cfg(test)]
        {
            self.read += unknown.len();
        }
        Ok(looked
            .into_iter()
            .map(|(_, known)| {
                self.take(
                    known
                        .or_else(|| fresh.next())
                        .expect("every unknown file is read"),
                )
            })
            .collect())
    }

    /// The kept digest of the file at `path`, when its size and both times are unchanged.
    fn known(&self, path: &Path, meta: &std::fs::Metadata, times: Option<Times>) -> Option<Found> {
        let (key, times) = (key(path.to_str()?, cfg!(windows)), times?);
        let entry = (self.used.get(&key).or(self.kept.get(&key)))
            .filter(|e| e.size == meta.len() && e.times == times)?
            .clone();
        Some(Found {
            sha256: entry.sha256.clone(),
            keep: Some((key, entry)),
        })
    }

    fn take(&mut self, found: Found) -> String {
        self.used.extend(found.keep);
        found.sha256
    }

    /// Saves the digests this build used, when they differ from the ones it loaded.
    pub fn save(&self) {
        let Some(at) = &self.at else { return };
        if self.used == self.kept {
            return;
        }
        let file = File {
            version: VERSION,
            entries: self.used.clone(),
        };
        if crate::write_json_shared(at, &file).is_err() {
            std::fs::remove_file(at).ok();
        }
    }
}

/// A file's digest, and what is kept of it for the next build.
struct Found {
    sha256: String,
    keep: Option<(String, Entry)>,
}

/// The digest of the bytes of the file at `path`, kept only when it last changed `settled` ago and not while it was read.
fn read(path: &Path, times: Option<Times>, settled_after: Duration) -> Result<Found> {
    let data = std::fs::read(path).map_err(io_err(path))?;
    let sha256 = hex(&Sha256::digest(&data));
    let keep = path.to_str().zip(times).and_then(|(name, times)| {
        let entry = Entry {
            size: data.len() as u64,
            times,
            sha256: sha256.clone(),
        };
        let same = settled(&times, settled_after) && times_of(path) == Some(times);
        same.then(|| (key(name, cfg!(windows)), entry))
    });
    Ok(Found { sha256, keep })
}

/// The key a file's digest is kept under, one for every spelling of its path: on Windows a path may use
/// either separator and any case, as an op's path joined onto a folder does beside the same file found by
/// walking that folder.
pub(super) fn key(path: &str, windows: bool) -> String {
    match windows {
        true => path.replace('/', "\\").to_lowercase(),
        false => path.to_owned(),
    }
}

pub(super) fn settled(t: &Times, after: Duration) -> bool {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i128);
    now - t.changed.max(t.modified) >= after.as_nanos() as i128
}

pub(super) fn times_of(path: &Path) -> Option<Times> {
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
