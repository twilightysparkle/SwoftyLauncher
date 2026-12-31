use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::Metadata;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::digests::Digests;
use crate::addons::builtin::{loader_dir, loader_files};
use crate::asset::{AssetOp, Op};
use crate::erp::reads;
use crate::game_folder::baseline::hex;
use crate::install::Game;
use crate::manifest::AddonManifest;
use crate::parallel::{LOOKING, over_files};
use crate::store::Store;
use crate::{Result, io_err};

/// What the build hash counts of each source the ops of one addon read.
pub(super) type SourceStamps = HashMap<PathBuf, Vec<u8>>;

/// Sources at most this big are stamped by their bytes: build hooks rewrite small generated files on every
/// build, which moves their modified time without changing them.
const CONTENT_STAMP_MAX: u64 = 1 << 20;

/// Sources a build hook wrote, in an addon's data or cache folder, are stamped by their bytes up to this size:
/// a hook that writes a texture or archive of a few MB on every build would otherwise give every build a new
/// hash, so no build was ever reused. Reading them is cheap next to building again, and an unchanged file's
/// digest is kept between builds.
const HOOK_CONTENT_STAMP_MAX: u64 = 64 << 20;

/// The largest source of `root` stamped by its bytes rather than its size and modified time.
fn content_stamp_max(root: crate::asset::Root) -> u64 {
    match root {
        crate::asset::Root::Addon => CONTENT_STAMP_MAX,
        crate::asset::Root::Data | crate::asset::Root::Cache => HOOK_CONTENT_STAMP_MAX,
    }
}

/// Whether `path` is in an addon's data or cache folder of the launcher's data folder at `root`, where build
/// hooks write.
pub(super) fn hook_written(root: &Path, path: &Path) -> bool {
    path.starts_with(root.join("addon-data")) || path.starts_with(root.join("cache").join("addons"))
}

/// The largest file keyed by its bytes: [`HOOK_CONTENT_STAMP_MAX`] for one a build hook wrote, else
/// [`CONTENT_STAMP_MAX`].
pub(super) fn digest_max(hook: bool) -> u64 {
    if hook {
        HOOK_CONTENT_STAMP_MAX
    } else {
        CONTENT_STAMP_MAX
    }
}

/// The SHA-256 of a file small enough to be keyed by its bytes rather than its modified time; None for a
/// larger file or a folder. `hook` raises the limit for a file a build hook wrote, as [`content_stamp_max`].
pub(super) fn small_file_digest(path: &Path, meta: &std::fs::Metadata, hook: bool) -> Result<Option<String>> {
    if !meta.is_file() || meta.len() > digest_max(hook) {
        return Ok(None);
    }
    let data = std::fs::read(path).map_err(io_err(path))?;
    Ok(Some(hex(&Sha256::digest(&data))))
}

/// A source an op reads, or a file in a folder one reads.
struct Looked {
    path: PathBuf,
    /// The largest size it is stamped by its bytes at.
    max: u64,
    meta: Metadata,
}

impl Looked {
    /// Each path with its largest size, looked up on several threads.
    fn all(paths: Vec<(PathBuf, u64)>) -> Result<Vec<Self>> {
        let metas = over_files(&paths, LOOKING, |(path, _)| {
            std::fs::metadata(path).map_err(io_err(path))
        });
        let looked = paths.into_iter().zip(metas);
        looked
            .map(|((path, max), meta)| {
                Ok(Self {
                    path,
                    max,
                    meta: meta?,
                })
            })
            .collect()
    }

    fn by_bytes(&self) -> bool {
        self.meta.is_file() && self.meta.len() <= self.max
    }
}

/// What each source contributes to the build hash: the digest of a file small enough, else its size and modified
/// time. A folder is its files, which the caller stamps too. All are in `folders`.
fn source_stamps(
    sources: &[Looked],
    folders: &BTreeSet<PathBuf>,
    digests: &mut Digests,
) -> Result<Vec<Vec<u8>>> {
    let small: Vec<(&Path, &Metadata)> = (sources.iter().filter(|s| s.by_bytes()))
        .map(|s| (s.path.as_path(), &s.meta))
        .collect();
    let mut shas = digests.sha256_all(&small, folders)?.into_iter();
    let stamp = |s: &Looked| match (s.meta.is_dir(), s.by_bytes()) {
        (true, _) => "dir".to_owned(),
        (_, true) => format!(
            "{}|sha256 {}",
            s.meta.len(),
            shas.next().expect("one for each small file")
        ),
        _ => format!("{}|{:?}", s.meta.len(), s.meta.modified().ok()),
    };
    Ok(sources.iter().map(stamp).map(String::into_bytes).collect())
}

/// The digest of everything a build reads; two builds with the same hash make the same overlay.
pub(super) struct BuildHash(Sha256, Digests);

impl BuildHash {
    #[cfg(test)]
    pub fn new() -> Self {
        Self::with_digests(Digests::none())
    }

    /// A build hash that reuses the small sources' digests in `digests`.
    pub fn with_digests(digests: Digests) -> Self {
        Self(Sha256::new(), digests)
    }

    /// Keeps the small sources' digests for the next build.
    pub fn save_digests(&self) {
        self.1.save();
    }

    #[cfg(test)]
    pub fn digests(&self) -> &Digests {
        &self.1
    }

    pub fn update(&mut self, data: impl AsRef<[u8]>) {
        self.0.update(data);
    }

    pub fn json(&mut self, value: &impl Serialize) {
        self.0.update(serde_json::to_vec(value).expect("serialisable"));
    }

    /// The file at `path` by its size and modified time, or as missing.
    pub fn stamp(&mut self, label: &str, path: &Path) {
        match std::fs::metadata(path) {
            Ok(meta) => self.update(format!("{label}|{}|{:?};", meta.len(), meta.modified().ok())),
            Err(_) => self.update(format!("{label}|missing;")),
        }
    }

    pub fn stamp_tree(&mut self, label: &str, path: &Path) -> Result<()> {
        if path.is_dir() {
            for (rel, p) in loader_files(path)? {
                self.stamp(&format!("{label}/{rel}"), &p);
            }
        } else {
            self.stamp(label, path);
        }
        Ok(())
    }

    /// The files `ops` of `addon` read, by size and modified time, and each one's stamp.
    pub fn sources(&mut self, store: &Store, addon: &str, ops: &[AssetOp]) -> Result<SourceStamps> {
        crate::diagnostics::phases::time_part("build.hash_sources", || self.sources_of(store, addon, ops))
    }

    fn sources_of(&mut self, store: &Store, addon: &str, ops: &[AssetOp]) -> Result<SourceStamps> {
        // Many resource edits read the same archive or directory. Inspect each source
        // once per batch, but feed every occurrence into the digest in its original order.
        // Keep this local: a helper can change cache/data sources before the next batch.
        let (mut reads, mut paths) = (Vec::new(), Vec::new());
        let (mut seen, mut folders) = (HashSet::new(), BTreeSet::new());
        for src in ops.iter().flat_map(AssetOp::sources) {
            let folder = super::source_dir(store, addon, src.root);
            let path = src.resolve(&folder)?;
            if seen.insert(path.clone()) {
                paths.push((path.clone(), content_stamp_max(src.root)));
                folders.insert(folder);
            }
            reads.push((src, path));
        }
        let sources = Looked::all(paths)?;
        let (mut names, mut inside) = (Vec::new(), Vec::new());
        for (at, folder) in sources.iter().enumerate().filter(|(_, s)| s.meta.is_dir()) {
            for (rel, path) in loader_files(&folder.path)? {
                names.push((at, rel));
                inside.push((path, folder.max));
            }
        }
        let mut stamps = source_stamps(&sources, &folders, &mut self.1)?;
        let inside = source_stamps(&Looked::all(inside)?, &folders, &mut self.1)?;
        for ((at, rel), stamp) in names.iter().zip(inside) {
            stamps[*at].extend_from_slice(rel.as_bytes());
            stamps[*at].extend_from_slice(b"|");
            stamps[*at].extend_from_slice(&stamp);
        }
        let stamps: SourceStamps = sources.into_iter().map(|s| s.path).zip(stamps).collect();
        for (src, path) in &reads {
            self.update(src.path.as_bytes());
            self.update(b"|");
            self.update(&stamps[path]);
        }
        Ok(stamps)
    }

    /// What a build depends on without reading it through an op: the game and pipeline versions, the
    /// loader's features, addon plugins and the game archives ERP ops change.
    pub fn unread(
        &mut self,
        store: &Store,
        game: &Game,
        order: &[&AddonManifest],
        erp_ops: &[Op],
        resolve: &dyn Fn(&str) -> PathBuf,
    ) -> Result<()> {
        crate::diagnostics::phases::time_part("build.hash_unread", || {
            self.unread_of(store, game, order, erp_ops, resolve)
        })
    }

    fn unread_of(
        &mut self,
        store: &Store,
        game: &Game,
        order: &[&AddonManifest],
        erp_ops: &[Op],
        resolve: &dyn Fn(&str) -> PathBuf,
    ) -> Result<()> {
        self.update(format!("game {};", game.identity.key()));
        self.update(format!("pipeline {};", env!("SWOFTY_PIPELINE")));
        if super::frames::off() {
            self.update("frames off;");
        }
        if let Some(off) = crate::games::f1_25::row_count_switches() {
            self.update(format!("{off};"));
        }
        if let Some(dir) = loader_dir() {
            self.stamp("loader features", &dir.join(crate::planner::FEATURES_FILE));
        }
        for m in order.iter().filter(|m| !store.is_builtin(&m.id)) {
            let dir = store.addons_dir().join(&m.id);
            for n in &m.operations.native {
                for rel in std::iter::once(&n.dll).chain(&n.files) {
                    let rel = rel.trim_end_matches('/');
                    self.stamp_tree(&format!("{}/{rel}", m.id), &dir.join(rel))?;
                }
            }
        }
        let read: BTreeSet<&str> = erp_ops
            .iter()
            .filter_map(|op| match &op.op {
                AssetOp::Erp(e) => Some(reads(e)),
                _ => None,
            })
            .flatten()
            .collect();
        for rel in read {
            self.stamp(rel, &resolve(rel));
        }
        Ok(())
    }

    pub fn finalize(self) -> sha2::digest::Output<Sha256> {
        self.0.finalize()
    }

    /// The build hash an overlay folder is named by.
    pub fn finish(self) -> String {
        hex(&self.finalize())[..16].to_owned()
    }
}
