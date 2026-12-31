use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::buildhash::{digest_max, hook_written, small_file_digest};
use super::digests::{Digests, times};
use super::inputs::source_digests_path;
use super::{Built, SAVED_FILE, SAVED_VERSION};
use crate::addons::builtin::{loader_dir, loader_files};
use crate::addons::settings::SessionSettings;
use crate::asset::Op;
use crate::diagnostics::phases;
use crate::game_folder::baseline::Baseline;
use crate::install::Game;
use crate::parallel::{LOOKING, over_files};
use crate::planner::Conflict;
use crate::profile::conflicts::Report;
use crate::store::Store;
use crate::{Result, io_err};

/// The record of a finished build in its overlay folder, which a later build with the same
/// build hash reuses instead of building again.
#[derive(Serialize, Deserialize)]
pub(super) struct Saved {
    version: u32,
    buildhash: String,
    data: BTreeMap<String, PathBuf>,
    added: BTreeMap<String, PathBuf>,
    loader: BTreeMap<String, PathBuf>,
    registry_override: bool,
    sizes: BTreeMap<PathBuf, u64>,
    #[serde(default)]
    stamps: BTreeMap<PathBuf, (u128, u64)>,
    /// The SHA-256 of each small source: a build hook rewrites its small outputs on every build, which
    /// moves their stamps but leaves them the same file.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    digests: BTreeMap<PathBuf, String>,
    settings: Option<SessionSettings>,
    lines: Vec<String>,
    warnings: Vec<String>,
    conflicts: Vec<Conflict>,
    waiting: Vec<Op>,
    #[serde(default)]
    report: Option<Report>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    row_ids: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    game_rows: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    sponsors: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decal_sets: Option<Vec<String>>,
}

fn output_stamp(meta: &std::fs::Metadata) -> (u128, u64) {
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    #[cfg(unix)]
    let ino = std::os::unix::fs::MetadataExt::ino(meta);
    #[cfg(not(unix))]
    let ino = 0;
    (modified, ino)
}

impl Saved {
    pub(super) fn of(store: &Store, built: &Built, lines: usize, warnings: usize) -> Result<Self> {
        let mut sizes = BTreeMap::new();
        let mut stamps = BTreeMap::new();
        let mut digests = BTreeMap::new();
        // The build hash just read most sources an addon or hook wrote, so their digests are kept there.
        let mut kept = Digests::load(source_digests_path(store, &built.plan.profile));
        let sources: Vec<&PathBuf> = built
            .plan
            .data
            .values()
            .chain(built.plan.added.values())
            .collect();
        let looked = over_files(&sources, LOOKING, |src| {
            let meta = std::fs::metadata(src).map_err(io_err(src))?;
            let small = meta.is_file() && meta.len() <= digest_max(hook_written(&store.root, src));
            let times = small.then(|| times(src, &meta));
            Ok::<_, crate::Error>((meta, times))
        });
        for (src, looked) in sources.into_iter().zip(looked) {
            let (meta, small) = looked?;
            sizes.insert(src.clone(), meta.len());
            stamps.insert(src.clone(), output_stamp(&meta));
            if let Some(times) = small {
                digests.insert(src.clone(), kept.sha256_at(src, &meta, times)?);
            }
        }
        Ok(Self {
            version: SAVED_VERSION,
            buildhash: built.buildhash.clone(),
            data: built.plan.data.clone(),
            added: built.plan.added.clone(),
            loader: built_files(&built.plan.loader, loader_dir().as_deref()),
            registry_override: built.plan.registry_override,
            sizes,
            stamps,
            digests,
            settings: built.settings.clone(),
            lines: built.lines[lines..].to_vec(),
            warnings: built.warnings[warnings..].to_vec(),
            conflicts: built.conflicts.clone(),
            waiting: built.waiting.clone(),
            report: Some(built.report.clone()),
            row_ids: built.row_ids.clone(),
            game_rows: built.game_rows.clone(),
            sponsors: built.sponsors.clone(),
            decal_sets: built.decal_sets.clone(),
        })
    }

    pub(super) fn load(overlay: &Path, buildhash: &str) -> Option<Self> {
        let why = match crate::read_json::<Self>(&overlay.join(SAVED_FILE)) {
            Ok(saved) if saved.version == SAVED_VERSION && saved.buildhash == buildhash => {
                return Some(saved);
            }
            Ok(saved) if saved.version != SAVED_VERSION => "it was saved in another format",
            Ok(_) => "it was saved for other inputs",
            Err(_) => "nothing was saved for it",
        };
        phases::note(format!("reuse no {buildhash}: {why}"));
        None
    }

    /// Whether this saved build still holds, with the reason in the Play log either way.
    pub(super) fn usable(&self, store: &Store, game: &Game) -> bool {
        self.usable_with_install(store, game, false)
    }

    pub(super) fn usable_with_install(&self, store: &Store, game: &Game, retained: bool) -> bool {
        match self.unusable(store, game, retained) {
            None => {
                phases::note(format!("reuse yes {}", self.buildhash));
                true
            }
            Some(why) => {
                phases::note(format!("reuse no {}: {why}", self.buildhash));
                false
            }
        }
    }

    /// The first of the archives this build placed from the cache that is not whole. The others come from
    /// addons, whose files are flushed as they are unpacked, and are not opened.
    fn damaged_archive(&self, store: &Store) -> Option<(&Path, &'static str)> {
        let cache = store.root.join("cache");
        let archives: Vec<&PathBuf> = [&self.data, &self.added, &self.loader]
            .into_iter()
            .flat_map(BTreeMap::values)
            .filter(|p| p.starts_with(&cache) && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("erp")))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let looked = over_files(&archives, LOOKING, |p| crate::durable::damaged(p));
        archives
            .into_iter()
            .zip(looked)
            .find_map(|(p, why)| Some((p.as_path(), why?)))
    }

    // The game folder decides whether a file is replaced or added, so a saved
    // plan only holds while each file it adds is still absent and each file it
    // replaces is still a game file. A file it adds in `swofty/` may be there:
    // an addon's helper writes it, and the install compares its bytes.
    fn unusable(&self, store: &Store, game: &Game, retained: bool) -> Option<String> {
        if let Some((p, why)) = self.damaged_archive(store) {
            return Some(format!("{} is damaged: {why}", p.display()));
        }
        let sizes: Vec<_> = self.sizes.iter().collect();
        let metas = over_files(&sizes, LOOKING, |(p, _)| std::fs::metadata(p).ok());
        let mut looked = BTreeMap::new();
        for ((p, len), meta) in sizes.into_iter().zip(metas) {
            match meta {
                Some(m) if m.is_file() && m.len() == *len => looked.insert(p, m),
                Some(_) => return Some(format!("{} changed size", p.display())),
                None => return Some(format!("{} is gone", p.display())),
            };
        }
        for (p, stamp) in &self.stamps {
            let Some(meta) = looked.remove(p).or_else(|| std::fs::metadata(p).ok()) else {
                return Some(format!("{} is gone", p.display()));
            };
            if output_stamp(&meta) == *stamp {
                continue;
            }
            let same = self.digests.get(p).is_some_and(|want| {
                small_file_digest(p, &meta, hook_written(&store.root, p))
                    .ok()
                    .flatten()
                    .as_ref()
                    == Some(want)
            });
            if !same {
                return Some(format!("{} was changed after the build", p.display()));
            }
        }
        if let Some(p) = self.loader.values().find(|p| !p.is_file()) {
            return Some(format!("{} is gone", p.display()));
        }
        let absent: Vec<&String> = self
            .added
            .keys()
            .filter(|rel| !retained && !crate::install::in_loader_dir(rel))
            .collect();
        let there = over_files(&absent, LOOKING, |rel| {
            std::fs::symlink_metadata(game.dir.join(rel)).is_ok()
        });
        if let Some((rel, _)) = absent.into_iter().zip(there).find(|(_, there)| *there) {
            return Some(format!("{rel} is already in the game folder"));
        }
        let Ok(baseline) = Baseline::load_or_new(&store.root, &game.identity) else {
            return Some("the record of the original game files can't be read".to_owned());
        };
        self.data
            .keys()
            .find(|rel| {
                crate::install::in_loader_dir(rel)
                    || (!baseline.files.contains_key(*rel) && !game.dir.join(rel).is_file())
            })
            .map(|rel| format!("{rel} is not a game file"))
    }

    /// The loader's own files come from the launcher's loader folder as it is
    /// now: a launcher update changes them without changing what the build
    /// wrote. The rest of the placed files, such as screens, runtime assets and
    /// addon plugins, are the saved ones.
    pub(super) fn restore(self, built: &mut Built) -> Result<()> {
        built.plan.data = self.data;
        built.plan.added = self.added;
        built.plan.loader = self.loader;
        if let Some(dir) = loader_dir() {
            built.plan.loader.extend(loader_files(&dir)?);
        }
        built.plan.registry_override = self.registry_override;
        built.settings = self.settings;
        built.lines.push(format!(
            "build: nothing changed since overlay {} was built; reusing it",
            built.buildhash
        ));
        built.lines.extend(self.lines);
        built.warnings.extend(self.warnings);
        built.report = match self.report {
            Some(report) => report,
            None => crate::profile::conflicts::summarise(&built.plan.profile, &self.conflicts, &|_| None).0,
        };
        built.report.built_at = crate::profile::conflicts::now();
        built.conflicts = self.conflicts;
        built.waiting = self.waiting;
        built.row_ids = self.row_ids;
        built.sponsors = self.sponsors;
        built.decal_sets = self.decal_sets;
        built.game_rows = self.game_rows;
        Ok(())
    }
}

/// The placed files that do not come from the loader folder `loader`.
pub(super) fn built_files(
    placed: &BTreeMap<String, PathBuf>,
    loader: Option<&Path>,
) -> BTreeMap<String, PathBuf> {
    placed
        .iter()
        .filter(|(_, src)| loader.is_none_or(|dir| !src.starts_with(dir)))
        .map(|(rel, src)| (rel.clone(), src.clone()))
        .collect()
}
