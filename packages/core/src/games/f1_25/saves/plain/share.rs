//! Keeps the containers that stay the same from one generation to the next once on the disk. The core writes every
//! container again for each generation, and a save changes a few of about seventy.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::Plain;
use crate::game_folder::baseline::sha256_file;
use crate::parallel::{in_parallel, readers};
use crate::platform::disk::file_id;

/// A shared file that gets damaged is damaged in every generation that has it, so each this many generation numbers in
/// a row share among themselves only. Far fewer than the links NTFS allows a file.
const TOGETHER: u64 = 128;

/// The smallest container worth a link. Most are smaller, and all of those together are a few MB.
const LEAST: u64 = 16 << 10;

/// How long the launcher shares at one start; it goes on at the next.
const AT_START: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shared {
    /// How many files became a link to one that says the same.
    pub files: usize,
    pub freed: u64,
    /// Time ran out before every generation was looked at.
    pub more: bool,
}

impl Plain {
    /// Makes the files of a container that has the same bytes in several generations hard links to one of them, which
    /// still has the checksum their manifests state. One that doesn't is replaced too. Every writer of the store
    /// writes a new file and none changes one in place, so a generation written later leaves the shared ones as they
    /// are. The containers that free the most go first. The caller holds the session lock and has checked that F1 25
    /// is closed.
    pub fn share_held(&self, until: Instant) -> Shared {
        self.share_from(LEAST, until)
    }

    /// [`Self::share_held`] for the containers of `least` bytes and more.
    pub(super) fn share_from(&self, least: u64, until: Instant) -> Shared {
        let mut same: BTreeMap<(u64, String, String, u64), Vec<PathBuf>> = BTreeMap::new();
        for m in self.generations() {
            for c in m.containers.iter().filter(|c| c.bytes >= least) {
                let together = m.generation / TOGETHER;
                let key = (together, c.file(), c.sha256.to_ascii_lowercase(), c.bytes);
                same.entry(key).or_default().push(self.bag_path(m.generation, c));
            }
        }
        let mut same: Vec<Same> = same
            .into_iter()
            .filter(|(_, paths)| paths.len() > 1)
            .map(|((_, _, sha256, bytes), paths)| Same { sha256, bytes, paths })
            .collect();
        same.sort_by_key(|s| std::cmp::Reverse(s.bytes * s.paths.len() as u64));
        let (more, no_links) = (AtomicBool::new(false), AtomicBool::new(false));
        let done = in_parallel(&same, readers([self.root.as_path()]), |s| {
            if no_links.load(Ordering::Relaxed) {
                return Linked::default();
            }
            if Instant::now() >= until {
                more.store(true, Ordering::Relaxed);
                return Linked::default();
            }
            one_file(&s.paths, &s.sha256).unwrap_or_else(|| {
                no_links.store(true, Ordering::Relaxed);
                Linked::default()
            })
        });
        Shared {
            files: done.iter().map(|d| d.linked).sum(),
            freed: done.iter().zip(&same).map(|(d, s)| d.gone as u64 * s.bytes).sum(),
            more: more.into_inner(),
        }
    }
}

/// The files of a container that has the same bytes in several generations.
struct Same {
    sha256: String,
    bytes: u64,
    paths: Vec<PathBuf>,
}

#[derive(Default)]
struct Linked {
    linked: usize,
    /// How many files on the disk no name is left of.
    gone: usize,
}

/// Makes every one of `paths` a link to the one most of them are, of those with the checksum `sha256`. None when the
/// drive has no hard links.
fn one_file(paths: &[PathBuf], sha256: &str) -> Option<Linked> {
    let mut out = Linked::default();
    let mut files: BTreeMap<(u64, u128), Vec<&PathBuf>> = BTreeMap::new();
    for path in paths {
        let Some(id) = file_id(path) else {
            return Some(out);
        };
        files.entry(id).or_default().push(path);
    }
    let mut files: Vec<Vec<&PathBuf>> = files.into_values().collect();
    if files.len() < 2 {
        return Some(out);
    }
    files.sort_by_key(|names| std::cmp::Reverse(names.len()));
    let Some(good) = files
        .iter()
        .position(|names| sha256_file(names[0]).is_ok_and(|is| is == sha256))
    else {
        return Some(out);
    };
    let good = files.swap_remove(good)[0];
    for names in files {
        let mut left = names.len();
        for path in names {
            match link_over(good, path) {
                Ok(()) => (out.linked, left) = (out.linked + 1, left - 1),
                Err(Refused::Link) => return None,
                Err(Refused::Replace) => {}
            }
        }
        out.gone += usize::from(left == 0);
    }
    Some(out)
}

enum Refused {
    Link,
    Replace,
}

/// Puts a link to `good` in place of the file at `path`, which stays as it was when that fails.
fn link_over(good: &Path, path: &Path) -> Result<(), Refused> {
    let tmp = path.with_extension("bag.sharing");
    std::fs::remove_file(&tmp).ok();
    std::fs::hard_link(good, &tmp).map_err(|_| Refused::Link)?;
    std::fs::rename(&tmp, path).map_err(|_| {
        std::fs::remove_file(&tmp).ok();
        Refused::Replace
    })
}

/// [`Plain::share_held`] on every plain store under `data`, for a few seconds in all. Lines for the launcher log.
pub fn share_all_held(data: &Path) -> Vec<String> {
    let until = Instant::now() + AT_START;
    let mut out = Vec::new();
    for root in super::prune::roots(data) {
        let shared = Plain::at(&root).share_held(until);
        if shared.files > 0 {
            out.push(format!(
                "saves: {} container file(s) of the plain store {} now share one that is the same, {} MB freed{}",
                shared.files,
                root.display(),
                shared.freed >> 20,
                match shared.more {
                    true => "; the rest follows at the next launcher start",
                    false => "",
                }
            ));
        }
    }
    out
}
