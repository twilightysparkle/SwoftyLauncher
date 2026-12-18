//! Replacing and deleting an addon or level folder whole. The old folder is renamed aside before anything in it is
//! deleted, so on Windows, where a folder can't be renamed while a program has a file in it open (the game holding
//! an addon's assembly), the change fails before anything is lost instead of leaving half a folder. A rename that
//! meets a file still briefly in use (an antivirus reading the files just copied) is tried again first.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Error, Result, waiting_out_locks};

const ASIDE: &str = ".old-";

fn aside(dir: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    dir.with_file_name(format!("{ASIDE}{name}-{}-{n}", std::process::id()))
}

fn in_use(what: &str, dir: &Path, e: &std::io::Error) -> Error {
    Error::Other(format!(
        "could not {what} {}: {e}; if the game or another Swofty Launcher window is open, close it and try \
         again; if neither is, your antivirus may still be checking the files, so try again in a minute",
        dir.display()
    ))
}

/// Deletes the folders an earlier change set aside in `parent` and could not delete then.
pub fn clear_aside(parent: &Path) {
    for entry in std::fs::read_dir(parent).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(ASIDE) {
            std::fs::remove_dir_all(entry.path()).ok();
        }
    }
}

/// Puts the folder `staging` at `dest`, replacing the folder there.
pub fn swap_in(staging: &Path, dest: &Path) -> Result<()> {
    let old = dest.exists().then(|| aside(dest));
    if let Some(old) = &old
        && let Err(e) = waiting_out_locks(|| std::fs::rename(dest, old))
    {
        return Err(in_use("replace", dest, &e));
    }
    if let Err(e) = waiting_out_locks(|| std::fs::rename(staging, dest)) {
        if let Some(old) = &old {
            waiting_out_locks(|| std::fs::rename(old, dest)).ok();
        }
        return Err(in_use("replace", dest, &e));
    }
    if let Some(old) = old {
        std::fs::remove_dir_all(&old).ok();
    }
    if let Some(parent) = dest.parent() {
        clear_aside(parent);
    }
    Ok(())
}

/// Deletes the folder `dir` whole.
pub fn remove(dir: &Path) -> Result<()> {
    let old = aside(dir);
    if let Err(e) = waiting_out_locks(|| std::fs::rename(dir, &old)) {
        return Err(in_use("remove", dir, &e));
    }
    std::fs::remove_dir_all(&old).ok();
    if let Some(parent) = dir.parent() {
        clear_aside(parent);
    }
    Ok(())
}
