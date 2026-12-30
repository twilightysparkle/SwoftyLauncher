//! The downloads in the shared downloads folder that installs running at once use together.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};

use super::install::Event;
use crate::Result;
use crate::catalog::delta::{DeltaOutcome, download_delta};
use crate::catalog::{Addon, Version, download_resumable, file_name, log};

pub(super) type Zips = RefCell<BTreeMap<(String, semver::Version), PathBuf>>;

/// A download in the shared downloads folder that installs running at once use
/// together: one of them downloads it while the others wait, and the last one
/// done with it deletes it.
#[derive(Default)]
pub(super) struct Shared {
    pub(super) users: usize,
    pub(super) busy: bool,
    pub(super) ready: bool,
    pub(super) artifact: PathBuf,
}

pub(super) static SHARED: Mutex<BTreeMap<PathBuf, Shared>> = Mutex::new(BTreeMap::new());

pub(super) static SHARED_CHANGED: Condvar = Condvar::new();

pub(super) fn shared() -> MutexGuard<'static, BTreeMap<PathBuf, Shared>> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn fetch(
    root: &Path,
    dir: &Path,
    zips: &Zips,
    addon: &Addon,
    v: &Version,
    progress: &dyn Fn(Event),
) -> Result<PathBuf> {
    let key = (addon.id.clone(), v.version.clone());
    if let Some(path) = zips.borrow().get(&key) {
        return Ok(path.clone());
    }
    let path = dir.join(file_name(addon, v));
    let mut all = shared();
    all.entry(path.clone()).or_default().users += 1;
    loop {
        let slot = all.get_mut(&path).expect("held while this install uses it");
        if slot.ready {
            let artifact = if slot.artifact.as_os_str().is_empty() {
                path.clone()
            } else {
                slot.artifact.clone()
            };
            zips.borrow_mut().insert(key, artifact.clone());
            return Ok(artifact);
        }
        if !slot.busy {
            slot.busy = true;
            break;
        }
        all = SHARED_CHANGED.wait(all).unwrap_or_else(|e| e.into_inner());
    }
    drop(all);
    progress(Event::Addon(addon, v));

    let existing = root.join("addons").join(&addon.id);
    let delta_dir = path.with_extension("delta");
    let result: Result<PathBuf> = if existing.is_dir() {
        match download_delta(v, &existing, &delta_dir, &|s| progress(Event::Stage(s))) {
            DeltaOutcome::Applied(stats) => {
                log(
                    root,
                    &format!(
                        "delta: {} {}: downloaded {} of {} bytes (reused {}/{} files, {} in parts, {} range requests)",
                        addon.id,
                        v.version,
                        stats.downloaded_bytes,
                        stats.full_bytes,
                        stats.reused_files,
                        stats.total_files,
                        stats.files_in_parts,
                        stats.range_requests
                    ),
                );
                Ok(delta_dir)
            }
            DeltaOutcome::Fallback(reason) => {
                log(
                    root,
                    &format!(
                        "delta: {} {}: falling back to full download ({reason})",
                        addon.id, v.version
                    ),
                );
                download_full(v, &path, root, progress).map(|()| path.clone())
            }
        }
    } else {
        download_full(v, &path, root, progress).map(|()| path.clone())
    };

    let artifact = result.as_ref().cloned().unwrap_or_else(|_| path.clone());
    zips.borrow_mut().insert(key, artifact.clone());
    let mut all = shared();
    if let Some(slot) = all.get_mut(&path) {
        slot.busy = false;
        slot.ready = result.is_ok();
        slot.artifact = artifact;
    }
    SHARED_CHANGED.notify_all();
    result
}

fn download_full(v: &Version, path: &Path, root: &Path, progress: &dyn Fn(Event)) -> Result<()> {
    let part = path.with_extension("zip.part");
    let held = || std::fs::metadata(&part).is_ok_and(|m| m.len() > 0);
    let result = download_resumable(v, &part, root, &|s| progress(Event::Stage(s))).and_then(|()| {
        crate::with_retry(path, || std::fs::rename(&part, path)).inspect_err(|_| {
            crate::updates::transfer::discard(&part);
        })
    });
    if result.is_err() && !held() {
        crate::updates::transfer::discard(&part);
    }
    result
}

/// Lets go of the downloads one install used, deleting each that no other
/// running install still uses.
pub(super) fn release(zips: Zips) {
    let mut all = shared();
    for path in zips.into_inner().into_values() {
        let slot_key = path.with_extension("zip");
        let Some(slot) = all.get_mut(&slot_key) else {
            continue;
        };
        slot.users -= 1;
        if slot.users == 0 {
            let artifact = if slot.artifact.as_os_str().is_empty() {
                path
            } else {
                slot.artifact.clone()
            };
            all.remove(&slot_key);
            if artifact.is_dir() {
                std::fs::remove_dir_all(&artifact).ok();
            } else {
                std::fs::remove_file(&artifact).ok();
            }
        }
    }
    SHARED_CHANGED.notify_all();
}
