use std::collections::{BTreeSet, HashMap};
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
use crate::store::Store;
use crate::{Result, io_err};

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

/// What a source contributes to the build hash: the digest of a file of at most `max` bytes, else its size and
/// modified time. A folder is its files, which the caller stamps one by one.
fn source_stamp(path: &Path, meta: &std::fs::Metadata, max: u64, digests: &mut Digests) -> Result<Vec<u8>> {
    if meta.is_dir() {
        return Ok(b"dir".to_vec());
    }
    Ok(match meta.is_file() && meta.len() <= max {
        true => format!("{}|sha256 {}", meta.len(), digests.sha256(path, meta)?),
        false => format!("{}|{:?}", meta.len(), meta.modified().ok()),
    }
    .into_bytes())
}

/// The digest of everything a build reads; two builds with the same hash make the same overlay.
pub(super) struct BuildHash(Sha256, Digests, Sha256, std::time::Instant);

impl BuildHash {
    #[cfg(test)]
    pub fn new() -> Self {
        Self::with_digests(Digests::none())
    }

    /// A build hash that reuses the small sources' digests in `digests`.
    pub fn with_digests(digests: Digests) -> Self {
        Self(Sha256::new(), digests, Sha256::new(), std::time::Instant::now())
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
        self.0.update(data.as_ref());
        self.2.update(data.as_ref());
    }

    pub fn json(&mut self, value: &impl Serialize) {
        self.update(serde_json::to_vec(value).expect("serialisable"));
    }

    /// Notes in the Play log the digest of what went into the hash since the last mark, so two Plays'
    /// logs show which input gave them different build hashes.
    pub fn mark(&mut self, label: &str) {
        use sha2::digest::FixedOutputReset;
        let part = hex(&self.2.finalize_fixed_reset());
        let took = self.3.elapsed().as_millis();
        self.3 = std::time::Instant::now();
        crate::diagnostics::phases::note(format!("hash part {label} {} {took} ms", &part[..12]));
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

    /// The files `ops` of `addon` read, by size and modified time.
    pub fn sources(&mut self, store: &Store, addon: &str, ops: &[AssetOp]) -> Result<()> {
        crate::diagnostics::phases::time_part("build.hash_sources", || self.sources_of(store, addon, ops))
    }

    fn sources_of(&mut self, store: &Store, addon: &str, ops: &[AssetOp]) -> Result<()> {
        // Many resource edits read the same archive or directory. Inspect each source
        // once per batch, but feed every occurrence into the digest in its original order.
        // Keep this local: a helper can change cache/data sources before the next batch.
        let mut stamps = HashMap::<PathBuf, Vec<u8>>::new();
        for src in ops.iter().flat_map(AssetOp::sources) {
            let path = src.resolve(&super::source_dir(store, addon, src.root))?;
            if !stamps.contains_key(&path) {
                let max = content_stamp_max(src.root);
                let meta = std::fs::metadata(&path).map_err(io_err(&path))?;
                let mut stamp = source_stamp(&path, &meta, max, &mut self.1)?;
                if meta.is_dir() {
                    for (rel, p) in loader_files(&path)? {
                        let meta = std::fs::metadata(&p).map_err(io_err(&p))?;
                        stamp.extend_from_slice(rel.as_bytes());
                        stamp.extend_from_slice(b"|");
                        stamp.extend_from_slice(&source_stamp(&p, &meta, max, &mut self.1)?);
                    }
                }
                stamps.insert(path.clone(), stamp);
            }
            self.update(src.path.as_bytes());
            self.update(b"|");
            self.update(&stamps[&path]);
        }
        Ok(())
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
