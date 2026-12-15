//! The prebuilt containers of `pak` addons, placed as they are under names that keep the load order:
//! `zzzz_swofty_<nnn>_<id>_P.*`, with the set's place in the addon, both numbers zero-padded to three digits so the names keep their order, after the id when it has more than one. An addon
//! whose manifest lists `paks` mounts only the listed sets whose option values hold ([`OnAddon::mounted_sets`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use swofty_formats::unreal::iostore::{self, ChunkKind, Container, ContainerWriter};
use swofty_formats::unreal::pak::PakWriter;

use super::Placed;
use super::addons::{Kind, OnAddon};
use super::stock;
use crate::{Result, io_err};

/// The files of one container set.
pub const EXTENSIONS: &[&str] = &["pak", "utoc", "ucas"];

/// The id as a file name part: `_` would read as a chunk version before `_P` and move the set up the mount order.
fn name_part(id: &str) -> String {
    id.replace('_', "-")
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

/// `utoc`'s container without the packages in `drop` (cooked file paths) and their bulk data, written as the set
/// `base` into `dir` with the original companion pak. `None` when the container holds none of them.
pub fn without(utoc: &Path, base: &str, dir: &Path, drop: &[String]) -> Result<Option<[PathBuf; 3]>> {
    let container = Container::open(utoc, Some(&stock::key()))?;
    let dropped: Vec<u64> = drop
        .iter()
        .filter_map(|p| iostore::package_name(p))
        .map(|n| iostore::package_id(&n))
        .collect();
    let holds =
        |path: &str| iostore::package_name(path).is_some_and(|n| dropped.contains(&iostore::package_id(&n)));
    if !container.files().iter().any(|f| holds(&f.path)) {
        return Ok(None);
    }
    let mut writer = ContainerWriter::new(base);
    for file in container.files().iter().filter(|f| !holds(&f.path)) {
        let data = container.read_chunk(&file.chunk)?;
        match file.chunk.kind() {
            Some(ChunkKind::ExportBundleData) => {
                let store = container.store_entry(file.chunk.id())?.ok_or_else(|| {
                    crate::Error::Other(format!("{} has no store entry in {}", file.path, utoc.display()))
                })?;
                writer.add_package(&file.path, data, store)?;
            }
            _ => writer.add_file(&file.path, data)?,
        }
    }
    let (toc, cas) = writer.to_bytes()?;
    let paths = ["utoc", "ucas", "pak"].map(|ext| dir.join(format!("{base}.{ext}")));
    std::fs::write(&paths[0], toc).map_err(io_err(&paths[0]))?;
    std::fs::write(&paths[1], cas).map_err(io_err(&paths[1]))?;
    let pak = utoc.with_extension("pak");
    let bytes = match std::fs::read(&pak) {
        Ok(bytes) => bytes,
        Err(_) => PakWriter::new(super::MOUNT).to_bytes()?,
    };
    std::fs::write(&paths[2], bytes).map_err(io_err(&paths[2]))?;
    Ok(Some(paths))
}

/// Each `pak` addon's container sets from its `paks/` folder, named for `~mods/`, in load order. A set that holds
/// a package in `rewritten` (one the build writes into the generated set) is placed without it, written into
/// `dir`: which of two containers holding the same package wins the engine's mount is not something to rely on,
/// so the game only ever sees the build's copy.
pub fn placed(on: &[OnAddon], dir: &Path, rewritten: &[String]) -> (Vec<Placed>, Vec<String>, Vec<String>) {
    let mut out = Vec::new();
    let mut lines = Vec::new();
    let mut warnings = Vec::new();
    for (n, addon) in on.iter().enumerate().filter(|(_, a)| a.carries(Kind::Pak)) {
        let (sets, missing) = sets_of(addon);
        lines.extend(missing);
        if sets.is_empty() {
            continue;
        }
        let several = sets.len() > 1;
        for (m, (stem, mut files)) in sets.into_iter().enumerate() {
            let base = match several {
                true => format!("zzzz_swofty_{:03}_{}_{:03}_P", n + 1, name_part(&addon.id), m + 1),
                false => format!("zzzz_swofty_{:03}_{}_P", n + 1, name_part(&addon.id)),
            };
            if !rewritten.is_empty()
                && let Some((_, utoc)) = files.iter().find(|(ext, _)| ext == "utoc")
            {
                match without(utoc, &base, dir, rewritten) {
                    Ok(Some(paths)) => {
                        lines.push(format!(
                            "{}: paks/{stem} placed without the packages the build writes",
                            addon.id
                        ));
                        files = ["utoc", "ucas", "pak"]
                            .into_iter()
                            .map(String::from)
                            .zip(paths)
                            .collect();
                    }
                    Ok(None) => {}
                    Err(e) => {
                        warnings.push(format!("{}: paks/{stem} is left out: {e}", addon.id));
                        continue;
                    }
                }
            }
            lines.push(format!("{}: paks/{stem} as {base}", addon.id));
            out.extend(files.into_iter().map(|(ext, src)| Placed {
                name: format!("{base}.{ext}"),
                src,
            }));
        }
    }
    (out, lines, warnings)
}
