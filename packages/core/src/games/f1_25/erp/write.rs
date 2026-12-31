use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use swofty_formats::erp::{Packer, Resource};

use super::checks::{is_handling, is_programme};
use super::{Archive, ErpBuild, fail, pack, served_at_runtime};
use crate::cache::archive_entry::{ArchiveEntry, Linked};
use crate::content::runtime_assets::{foreign_argument, layout_change};
use crate::parallel::{readers, try_in_parallel};
use crate::{Error, Result};

pub(super) const HANDLING_WHY: &str =
    "a car handling file is read from the game file, as a hand copy puts it";
pub(super) const PROGRAMME_WHY: &str =
    "a practice programme is read from the game file, so that it loads with its track";

/// Why `r` is read from the game file and never through the in-game loader.
fn game_file_why(r: &Resource) -> Option<&'static str> {
    if is_handling(r) {
        Some(HANDLING_WHY)
    } else if is_programme(r) {
        Some(PROGRAMME_WHY)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resized {
    pub erp: String,
    pub resources: Vec<(String, String)>,
}

/// The archives a runtime-route build writes whole instead of the in-game loader patching them.
#[derive(Debug, Default)]
pub struct BuiltIn {
    /// The archives outside the asset groups, which the in-game loader never patches.
    pub outside: Vec<String>,
    /// The archives whose changes alter a stock entry's layout, or hold a resource the game reads from the
    /// game file.
    pub resized: Vec<Resized>,
    /// Those of them that came from the cache.
    pub linked: Links,
}

/// The files a build linked to archives earlier builds wrote, by their paths.
pub type Links = BTreeMap<PathBuf, Linked>;

/// The write of one archive: the archive as the ops left it, the file it goes to and the cache of
/// archives earlier builds wrote. A write owns all it reads and writes, so the writes of different
/// archives share nothing.
struct ArchiveWrite {
    rel: String,
    archive: Archive,
    path: PathBuf,
    cache: Option<PathBuf>,
}

impl ArchiveWrite {
    fn new(out: &Path, rel: String, archive: Archive, cache: Option<&Path>) -> Self {
        Self {
            path: out.join(&rel),
            rel,
            archive,
            cache: cache.map(Path::to_path_buf),
        }
    }

    fn entry(&self) -> Option<ArchiveEntry> {
        self.archive.cache_entry(self.cache.as_deref()?)
    }

    /// Links the archive from the cache `entry` an earlier build wrote and marks the entry used, leaving
    /// the archive's write time as it was; what it linked. Without hard links nothing is cached.
    fn link(&self, entry: Option<&ArchiveEntry>) -> Result<Option<Linked>> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(crate::io_err(dir))?;
        }
        Ok(entry.and_then(|e| e.link(&self.path)))
    }

    /// Writes the archive, its fragments compressed, and keeps it in the cache at `entry`.
    fn write(self, entry: Option<ArchiveEntry>) -> Result<()> {
        let Self {
            rel, archive, path, ..
        } = self;
        archive.write_to(&path).map_err(|e| match e {
            swofty_formats::Error::IoAt { .. } => Error::Formats(e),
            swofty_formats::Error::Io(source) => Error::Formats(swofty_formats::Error::IoAt {
                path: path.clone(),
                source,
            }),
            e => fail(format!("{rel}: {e}")),
        })?;
        if let Some(e) = entry {
            e.keep(&path);
        }
        Ok(())
    }
}

/// Runs `writes`: links from the cache each archive an earlier build wrote the same, compresses the
/// pending fragments of the others and of `more` together, one batch per level across all of them,
/// and writes those archives. The archives in the order of `writes`, and those that came from the cache.
/// `cancel` runs before each archive. Where every drive is an SSD several archives are linked, and then
/// several written, at once.
fn run_all<'r>(
    writes: Vec<ArchiveWrite>,
    packer: &Packer,
    more: impl IntoIterator<Item = &'r mut Resource>,
    cancel: Cancel,
) -> Result<(Vec<String>, Links)> {
    let threads = at_once(&writes);
    let kept = try_in_parallel(&writes, threads, |write| {
        cancel()?;
        let entry = write.entry();
        let linked = write.link(entry.as_ref())?;
        Ok::<_, Error>((entry, linked))
    })?;
    let mut runs: Vec<_> = writes
        .into_iter()
        .zip(kept)
        .map(|(write, (entry, linked))| (write, entry, linked))
        .collect();
    let mut owned: Vec<&mut Resource> = runs
        .iter_mut()
        .filter(|(_, _, linked)| linked.is_none())
        .flat_map(|(write, _, _)| write.archive.written_mut())
        .collect();
    for r in more {
        owned.push(r);
    }
    crate::now_doing("compressing the changed fragments");
    pack::settle(packer, owned)?;
    let written = runs.iter().map(|(write, ..)| write.rel.clone()).collect();
    let links = runs
        .iter()
        .filter_map(|(write, _, linked)| Some((write.path.clone(), linked.clone()?)))
        .collect();
    // A write takes its archive with it, so the memory of each is free again once it is written.
    let left: Vec<_> = runs
        .into_iter()
        .filter(|(_, _, linked)| linked.is_none())
        .map(|(write, entry, _)| Mutex::new(Some((write, entry))))
        .collect();
    try_in_parallel(&left, threads, |slot| {
        cancel()?;
        let taken = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        let (write, entry) = taken.expect("each archive is written once");
        crate::now_doing(format!("writing {}", write.rel));
        write.write(entry)
    })?;
    Ok((written, links))
}

/// What stops a build the player cancelled, asked from each thread that writes archives.
pub type Cancel<'a> = &'a (dyn Fn() -> Result<()> + Sync);

/// How many of `writes` run at once: one where a drive they read or write may be a hard disk, and where two
/// go to one file, as two names that differ in case alone do on Windows.
fn at_once(writes: &[ArchiveWrite]) -> usize {
    let mut taken = HashSet::new();
    if !writes.iter().all(|w| taken.insert(w.rel.to_ascii_lowercase())) {
        return 1;
    }
    let folders: HashSet<&Path> = writes
        .iter()
        .flat_map(|w| [w.archive.file.path.parent(), w.path.parent(), w.cache.as_deref()])
        .flatten()
        .collect();
    readers(folders)
}

impl ErpBuild<'_> {
    /// Compresses every written fragment still pending, one batch per level across all the archives, for
    /// a caller that copies the resources out instead of writing the archives; how many it compressed.
    pub fn settle(&mut self) -> Result<usize> {
        let packer = self.packer.clone();
        pack::settle(&packer, self.erps.values_mut().flat_map(|a| a.written_mut()))
    }

    // The in-game loader reads a replaced resource with the stock entry's
    // layout, so an archive whose changes alter a stock entry's type, argument
    // or fragment sizes is rewritten whole instead, and leaves the runtime set.
    pub fn resized(&self) -> Vec<Resized> {
        let mut found = Vec::new();
        for (rel, a) in &self.erps {
            let stock = &a.file.erp;
            let resources: Vec<(String, String)> = a
                .written()
                .filter(|r| !foreign_argument(r, stock))
                .filter_map(|r| {
                    layout_change(r, stock)
                        .or_else(|| game_file_why(r).map(str::to_owned))
                        .map(|why| (r.name.clone(), why))
                })
                .collect();
            if !resources.is_empty() {
                found.push(Resized {
                    erp: rel.clone(),
                    resources,
                });
            }
        }
        found
    }

    // The in-game loader patches only archives the asset groups list, through the
    // manifest's name map; the engine opens any other archive, such as the shader
    // packages Simplified Studio packs mods into, through a hashed path an overlay never
    // reaches. Those are written whole: the stock archive with every addon's resources,
    // linked from `cache` when an earlier build wrote the same. The archives written and
    // how many came from the cache.
    pub fn take_outside(&mut self, out: &Path, cache: Option<&Path>) -> Result<(Vec<String>, usize)> {
        let outside = self.outside();
        let writes = outside.iter().map(|rel| self.write_of(out, rel, cache)).collect();
        let (_, links) = run_all(writes, &self.packer, std::iter::empty(), &|| Ok(()))?;
        Ok((outside, links.len()))
    }

    fn outside(&self) -> Vec<String> {
        self.erps
            .iter()
            .filter(|(rel, a)| !served_at_runtime(rel) && !a.untouched())
            .map(|(rel, _)| rel.clone())
            .collect()
    }

    fn write_of(&mut self, out: &Path, rel: &str, cache: Option<&Path>) -> ArchiveWrite {
        self.reading = None;
        let archive = self.erps.remove(rel).expect("an archive of the build");
        ArchiveWrite::new(out, rel.to_owned(), archive, cache)
    }

    /// Writes whole the archives [`Self::resized`] finds, linking from `cache` the ones an earlier
    /// build wrote the same; those archives and how many came from the cache.
    pub fn take_resized(&mut self, out: &Path, cache: Option<&Path>) -> Result<(Vec<Resized>, usize)> {
        let found = self.resized();
        let writes = found.iter().map(|r| self.write_of(out, &r.erp, cache)).collect();
        let (_, links) = run_all(writes, &self.packer, std::iter::empty(), &|| Ok(()))?;
        Ok((found, links.len()))
    }

    /// Takes out and writes whole the archives [`Self::take_outside`] and then [`Self::take_resized`]
    /// take, linking from `cache` the ones an earlier build wrote the same, and compresses the pending
    /// fragments of the archives left, which the runtime overlay copies out, in the same batches.
    pub fn take_built_in(&mut self, out: &Path, cache: Option<&Path>, cancel: Cancel) -> Result<BuiltIn> {
        let outside = self.outside();
        let mut writes: Vec<ArchiveWrite> =
            outside.iter().map(|rel| self.write_of(out, rel, cache)).collect();
        let resized = self.resized();
        writes.extend(resized.iter().map(|r| self.write_of(out, &r.erp, cache)));
        let packer = self.packer.clone();
        let left = self.erps.values_mut().flat_map(|a| a.written_mut());
        let (_, linked) = run_all(writes, &packer, left, cancel)?;
        Ok(BuiltIn {
            outside,
            resized,
            linked,
        })
    }

    pub fn write(self, out: &Path) -> Result<Vec<String>> {
        Ok(self.write_cached(out, None, &|| Ok(()))?.0)
    }

    /// Write the changed archives to `out`, linking from `cache` the ones an
    /// earlier build wrote the same; the archives written and those that came
    /// from the cache. `cancel` runs before each archive.
    pub fn write_cached(
        self,
        out: &Path,
        cache: Option<&Path>,
        cancel: Cancel,
    ) -> Result<(Vec<String>, Links)> {
        drop(self.reading);
        let writes: Vec<ArchiveWrite> = self
            .erps
            .into_iter()
            .filter(|(_, a)| !a.untouched())
            .map(|(rel, archive)| ArchiveWrite::new(out, rel, archive, cache))
            .collect();
        run_all(writes, &self.packer, std::iter::empty(), cancel)
    }
}
