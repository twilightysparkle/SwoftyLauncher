//! The checksums of the refits a profile's last build placed, taken on threads while the build edits the archives. A
//! refit is placed only while it still has the checksum it was kept with, and reading them all takes about as long as
//! those edits do.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use super::digests::{SETTLED, Times, settled, times_of};
use crate::cache::archive_entry::{Sum, seen, sum_while};

/// The checksums taken ahead of the step that links the refits. Dropping it stops the threads.
#[derive(Default)]
pub(super) struct Ahead {
    refits: Arc<Refits>,
    workers: Vec<JoinHandle<()>>,
}

#[derive(Default)]
struct Refits {
    /// The kept archives in the order they are read, each with what was read once it was. A thread that needs one
    /// being read waits for it, and reads one that isn't itself.
    paths: Vec<PathBuf>,
    checked: HashMap<PathBuf, OnceLock<Option<Checked>>>,
    next: AtomicUsize,
    /// No other archive is started.
    enough: AtomicBool,
    /// The one being read is given up too.
    stop: AtomicBool,
    settled: Duration,
}

/// The checksum of a file, and the times it had both before and after it was read.
#[derive(Clone, Copy)]
struct Checked {
    sum: Sum,
    times: Times,
}

impl Ahead {
    /// Starts on the refits in `cache` whose paths there are listed at `list`. Nothing is started where a
    /// drive is slower at reading several files at once: the rest of the build reads from it meanwhile.
    pub fn start(cache: &Path, list: &Path) -> Self {
        let refits: Vec<PathBuf> = crate::read_json(list).unwrap_or_default();
        match crate::parallel::readers([cache]) {
            0 | 1 => Self::default(),
            threads => Self::on(cache, &refits, threads, SETTLED),
        }
    }

    pub(super) fn on(cache: &Path, refits: &[PathBuf], threads: usize, settled: Duration) -> Self {
        let paths: Vec<PathBuf> = refits
            .iter()
            .filter(|p| p.components().all(|c| matches!(c, Component::Normal(_))))
            .map(|p| cache.join(p))
            .collect();
        let refits = Arc::new(Refits {
            checked: paths.iter().map(|p| (p.clone(), OnceLock::new())).collect(),
            paths,
            settled,
            ..Refits::default()
        });
        let workers = (0..threads.min(refits.paths.len()))
            .filter_map(|_| {
                let refits = Arc::clone(&refits);
                std::thread::Builder::new()
                    .name("refit checksums".into())
                    .spawn(move || refits.work())
                    .ok()
            })
            .collect();
        Self { refits, workers }
    }

    /// Starts no other archive: the threads that link the refits read the rest.
    pub fn enough(&self) {
        self.refits.enough.store(true, Relaxed);
    }

    /// The checksum of the kept archive at `path`, waited for while it is being read; None when it wasn't read, or the
    /// file was written, linked or replaced since.
    pub fn sum(&self, path: &Path) -> Option<Sum> {
        let checked = (*self.refits.checked.get(path)?.get_or_init(|| None))?;
        (times_of(path) == Some(checked.times)).then_some(checked.sum)
    }

    #[cfg(test)]
    pub fn finish(&mut self) {
        for worker in self.workers.drain(..) {
            worker.join().unwrap();
        }
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.enough();
        self.refits.stop.store(true, Relaxed);
        for worker in self.workers.drain(..) {
            worker.join().ok();
        }
    }
}

impl Refits {
    fn work(&self) {
        while !self.enough.load(Relaxed)
            && let Some(path) = self.paths.get(self.next.fetch_add(1, Relaxed))
        {
            self.checked[path].get_or_init(|| self.check(path));
        }
    }

    /// Reads the archive at `path`. One written this recently may be written again without its times moving, so it is
    /// left to the step that links it, as is one that didn't change since a build read it.
    fn check(&self, path: &Path) -> Option<Checked> {
        if seen(path).is_some() {
            return None;
        }
        let times = times_of(path).filter(|t| settled(t, self.settled))?;
        let sum = sum_while(path, || !self.stop.load(Relaxed))?;
        (times_of(path) == Some(times)).then_some(Checked { sum, times })
    }
}
