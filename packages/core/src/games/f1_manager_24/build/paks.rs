//! The prebuilt containers of `pak` addons, placed as they are under names that keep the load order:
//! `zzzz_swofty_<id>_<rank>_P.*`. The rank is the chunk version the game reads between the last two `_`
//! ([`super::mount`]): it counts up one for each set along the load order, an addon's sets by name, so the mount
//! order of the sets is their place in the load order whatever the addons hold. An addon whose manifest lists `paks` mounts only the listed sets whose option values hold ([`OnAddon::mounted_sets`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use swofty_formats::unreal::iostore::{self, ChunkKind, Container, ContainerWriter};
use swofty_formats::unreal::pak::PakWriter;

use super::Placed;
use super::addons::{Kind, OnAddon};
use super::stock;
use crate::games::f1_manager_24::pak_import;
use crate::games::{Conflict, Won};
use crate::{Result, io_err};

/// How every set the launcher writes or places is named.
pub const SET_PREFIX: &str = "zzzz_swofty_";

/// The files of one container set.
pub const EXTENSIONS: &[&str] = &["pak", "utoc", "ucas"];

/// The id as a file name part: `_` would read as a chunk version before `_P` and move the set up the mount order.
fn name_part(id: &str) -> String {
    id.replace('_', "-")
}

/// The highest rank a set gets: the loader's own chunk version ([`super::hook::LOADER`], 9999) stays above it.
const MAX_RANK: usize = 9_998;

/// The name of the set at `rank` (from 1) of the addon `id`, without its extension.
pub fn set_name(id: &str, rank: usize) -> String {
    format!("zzzz_swofty_{}_{rank}_P", name_part(id))
}

/// The container ids the game's own `pakchunk<n>-Windows` containers have: a cooked set copied from one keeps it.
fn stock_ids() -> Vec<u64> {
    (0..16)
        .map(|n| iostore::package_id(&format!("pakchunk{n}-Windows")))
        .collect()
}

type Sets = BTreeMap<String, Vec<(String, PathBuf)>>;

/// The container sets in `addon`'s `paks/` folder that it mounts, by name, with each file's extension and path.
fn sets_of(addon: &OnAddon) -> (Sets, Vec<String>) {
    let mut sets: Sets = BTreeMap::new();
    for (rel, src) in super::ui::files_under(&addon.dir.join("paks")) {
        if rel.contains('/') {
            continue;
        }
        let Some((stem, ext)) = rel.rsplit_once('.') else {
            continue;
        };
        let ext = ext.to_ascii_lowercase();
        if EXTENSIONS.contains(&ext.as_str()) {
            sets.entry(stem.to_owned()).or_default().push((ext, src));
        }
    }
    let mut lines = Vec::new();
    if let Some(chosen) = addon.mounted_sets() {
        sets.retain(|stem, _| chosen.contains(&stem.as_str()));
        for want in chosen.iter().filter(|c| !sets.contains_key(**c)) {
            lines.push(format!("{}: paks/{want} is not in the addon's folder", addon.id));
        }
    }
    (sets, lines)
}

/// The `.utoc` of each container set the addons in `on` mount, in load order.
pub fn containers(on: &[OnAddon]) -> Vec<PathBuf> {
    on.iter()
        .filter(|a| a.carries(Kind::Pak))
        .flat_map(|a| {
            sets_of(a)
                .0
                .into_values()
                .flatten()
                .filter(|(ext, _)| ext == "utoc")
                .map(|(_, src)| src)
        })
        .collect()
}

/// The game files the `pak` addons on leave out of their sets: the shared track data a track pack replaced whole.
pub fn dropped(on: &[OnAddon]) -> Vec<String> {
    on.iter()
        .filter(|a| a.carries(Kind::Pak))
        .flat_map(|a| pak_import::dropped(&a.dir))
        .collect()
}

/// `utoc`'s container without the packages in `drop` (cooked file paths) and their bulk data, written as the set
/// `base` into `dir` with the original companion pak. `None` when the container holds none of them.
pub fn without(
    utoc: &Path,
    base: &str,
    dir: &Path,
    drop: &[String],
    new_id: bool,
) -> Result<Option<[PathBuf; 3]>> {
    let container = Arc::new(Container::open(utoc, Some(&stock::key()))?);
    let dropped: Vec<u64> = drop
        .iter()
        .filter_map(|p| iostore::package_name(p))
        .map(|n| iostore::package_id(&n))
        .collect();
    let holds =
        |path: &str| iostore::package_name(path).is_some_and(|n| dropped.contains(&iostore::package_id(&n)));
    if !new_id && !container.files().iter().any(|f| holds(&f.path)) {
        return Ok(None);
    }
    let mut writer = ContainerWriter::new(base);
    for file in container.files().iter().filter(|f| !holds(&f.path)) {
        let (source, chunk) = (Arc::clone(&container), file.chunk);
        let data = move || source.read_chunk(&chunk);
        match file.chunk.kind() {
            Some(ChunkKind::ExportBundleData) => {
                let store = container.store_entry(file.chunk.id())?.ok_or_else(|| {
                    crate::Error::Other(format!("{} has no store entry in {}", file.path, utoc.display()))
                })?;
                writer.add_package_later(&file.path, data, store)?;
            }
            _ => writer.add_file_later(&file.path, data)?,
        }
    }
    let paths = ["utoc", "ucas", "pak"].map(|ext| dir.join(format!("{base}.{ext}")));
    writer.write_files(&paths[0], &paths[1])?;
    let pak = utoc.with_extension("pak");
    let bytes = match std::fs::read(&pak) {
        Ok(bytes) => bytes,
        Err(_) => PakWriter::new(super::MOUNT).to_bytes()?,
    };
    std::fs::write(&paths[2], bytes).map_err(|e| {
        for path in &paths {
            std::fs::remove_file(path).ok();
        }
        io_err(&paths[2])(e)
    })?;
    Ok(Some(paths))
}

/// Each `pak` addon's container sets from its `paks/` folder, named for `~mods/`, in load order. A set that holds
/// a package in `rewritten` (one the build writes into the generated set) is placed without it, written into
/// `dir`: which of two containers holding the same package wins the engine's mount is not something to rely on,
/// so the game only ever sees the build's copy.
pub fn placed(
    on: &[OnAddon],
    dir: &Path,
    rewritten: &[String],
) -> Result<(Vec<Placed>, Vec<String>, Vec<String>)> {
    let mut out = Vec::new();
    let mut lines = Vec::new();
    let mut warnings = Vec::new();
    let mut taken: BTreeSet<u64> = BTreeSet::new();
    let mut rank = 0;
    for addon in on.iter().filter(|a| a.carries(Kind::Pak)) {
        let (sets, missing) = sets_of(addon);
        lines.extend(missing);
        for (stem, mut files) in sets {
            if rank >= MAX_RANK {
                warnings.push(format!(
                    "{}: paks/{stem} is left out: too many pak sets",
                    addon.id
                ));
                continue;
            }
            let id = files
                .iter()
                .find(|(ext, _)| ext == "utoc")
                .and_then(|(_, utoc)| Container::open(utoc, Some(&stock::key())).ok())
                .map(|c| c.container_id);
            let new_id = id.is_some_and(|id| !taken.insert(id) || stock_ids().contains(&id));
            let base = set_name(&addon.id, rank + 1);
            let mut leave = rewritten.to_vec();
            leave.extend(pak_import::dropped(&addon.dir));
            if (!leave.is_empty() || new_id)
                && let Some((_, utoc)) = files.iter().find(|(ext, _)| ext == "utoc")
            {
                match without(utoc, &base, dir, &leave, new_id) {
                    Ok(Some(paths)) => {
                        lines.push(match leave.is_empty() {
                            true => format!("{}: paks/{stem} given its own container id", addon.id),
                            false => format!(
                                "{}: paks/{stem} placed without the packages the build writes",
                                addon.id
                            ),
                        });
                        files = ["utoc", "ucas", "pak"]
                            .into_iter()
                            .map(String::from)
                            .zip(paths)
                            .collect();
                    }
                    Ok(None) => {}
                    Err(e) if super::out_of_space(&e) => return Err(e),
                    Err(e) => {
                        warnings.push(format!("{}: paks/{stem} is left out: {e}", addon.id));
                        continue;
                    }
                }
            }
            rank += 1;
            lines.push(format!("{}: paks/{stem} as {base}", addon.id));
            out.extend(files.into_iter().map(|(ext, src)| Placed {
                name: format!("{base}.{ext}"),
                src,
            }));
        }
    }
    Ok((out, lines, warnings))
}

/// The game files two pak addons both have, as one conflict for each pair of them: the one later in the load order
/// wins the mount.
pub fn overlaps(on: &[OnAddon]) -> (Vec<Conflict>, Vec<String>) {
    let mut claims: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (n, addon) in on.iter().enumerate().filter(|(_, a)| a.carries(Kind::Pak)) {
        let mut mine: BTreeSet<String> = BTreeSet::new();
        for (stem, files) in sets_of(addon).0 {
            let mut set = pak_import::Set {
                stem,
                ..Default::default()
            };
            for (ext, src) in files {
                match ext.as_str() {
                    "pak" => set.pak = Some(src),
                    "utoc" => set.utoc = Some(src),
                    _ => set.ucas = Some(src),
                }
            }
            let Ok(info) = pak_import::inspect(&set) else {
                continue;
            };
            let left: Vec<String> = pak_import::dropped(&addon.dir)
                .iter()
                .filter_map(|f| iostore::package_name(f))
                .collect();
            mine.extend(
                info.files
                    .iter()
                    .filter(|f| !iostore::package_name(f).is_some_and(|n| left.contains(&n)))
                    .map(|f| f.to_ascii_lowercase()),
            );
        }
        for path in mine {
            claims.entry(path).or_default().push(n);
        }
    }
    let mut pairs: BTreeMap<(usize, usize), Vec<String>> = BTreeMap::new();
    for (path, addons) in claims.iter().filter(|(_, a)| a.len() > 1) {
        for (i, a) in addons.iter().enumerate() {
            for b in &addons[i + 1..] {
                pairs.entry((*a, *b)).or_default().push(path.clone());
            }
        }
    }
    let mut conflicts = Vec::new();
    let mut warnings = Vec::new();
    for ((a, b), paths) in pairs {
        let (first, second) = (&on[a].id, &on[b].id);
        warnings.push(format!(
            "{first} and {second} both have {} game file(s), such as {}; {second} loads later and wins them",
            paths.len(),
            paths[0]
        ));
        conflicts.push(Conflict {
            registry: "pak".to_owned(),
            target: format!("{} game file(s), such as {}", paths.len(), paths[0]),
            addons: vec![first.clone(), second.clone()],
            winner: second.clone(),
            by: Won::LoadOrder,
        });
    }
    (conflicts, warnings)
}
