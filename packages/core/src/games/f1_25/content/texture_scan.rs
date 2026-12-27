use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use swofty_formats::erp::ErpFile;

use super::texture_check::shortfall;
use crate::games::{ShortTexture, TextureFault};
use crate::platform::background::{self, Background};
use crate::store::Store;

const CACHE: &str = "texture-sizes.json";
const RULE: u32 = 2;

#[derive(Default, Serialize, Deserialize)]
struct Cache {
    rule: u32,
    files: BTreeMap<String, Seen>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Seen {
    len: u64,
    modified: u128,
    short: Vec<(String, u64, u64, TextureFault)>,
}

/// The textures in the archives `addons` supply whose data does not match their headers. Of an archive
/// only its index and each surface's header and stream descriptor are read, and it is read again only once its
/// size or time changes. On a hard drive the first pass can take minutes, so nothing may wait for it. A file that
/// cannot be read is skipped: the build reports it.
pub fn short_textures(store: &Store, addons: &[String]) -> Vec<ShortTexture> {
    let _background = Background::begin();
    scan(store, addons, true)
}

/// Those of [`short_textures`] already found, without reading any archive.
pub fn known_short_textures(store: &Store, addons: &[String]) -> Vec<ShortTexture> {
    scan(store, addons, false)
}

fn scan(store: &Store, addons: &[String], reading: bool) -> Vec<ShortTexture> {
    let addons_dir = store.root.join("addons");
    let interrupts = background::interrupts(&addons_dir);
    let at = store.root.join("cache").join(CACHE);
    let mut cache: Cache = std::fs::read(&at)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|cache: &Cache| cache.rule == RULE)
        .unwrap_or_default();
    cache.rule = RULE;
    let mut out = Vec::new();
    for id in addons {
        let roots = [
            store.addon_dir(id),
            store.addon_data_dir(id),
            store.root.join("addon-storage").join(id),
            store.addon_cache_dir(id),
        ];
        let mut changed = false;
        for root in &roots {
            let mut archives = Vec::new();
            find(root, &mut archives);
            archives.sort();
            for (path, len, modified) in archives {
                let key = path.to_string_lossy().into_owned();
                let seen = match cache.files.get(&key) {
                    Some(seen) if seen.len == len && seen.modified == modified => seen.clone(),
                    _ if reading => {
                        let Some(short) =
                            read(&path, root, &|| background::interrupts(&addons_dir) != interrupts)
                        else {
                            if changed {
                                save(&at, &cache);
                            }
                            return out;
                        };
                        let seen = Seen { len, modified, short };
                        changed = true;
                        cache.files.insert(key, seen.clone());
                        seen
                    }
                    _ => continue,
                };
                let file = path.strip_prefix(root).unwrap_or(&path);
                let file = file.to_string_lossy().replace('\\', "/");
                out.extend(
                    seen.short
                        .into_iter()
                        .map(|(texture, have, need, fault)| ShortTexture {
                            addon: id.clone(),
                            file: file.clone(),
                            texture,
                            have,
                            need,
                            fault,
                        }),
                );
            }
        }
        if changed {
            save(&at, &cache);
        }
    }
    out
}

/// Written aside and moved into place, so a launcher that closes or a reader never meets half a cache.
fn save(at: &Path, cache: &Cache) {
    let aside = at.with_extension(format!("{}.tmp", std::process::id()));
    if let Ok(bytes) = serde_json::to_vec(cache)
        && let Some(dir) = at.parent()
        && std::fs::create_dir_all(dir).is_ok()
        && std::fs::write(&aside, bytes).is_ok()
        && std::fs::rename(&aside, at).is_err()
    {
        std::fs::remove_file(&aside).ok();
    }
}

fn find(dir: &Path, out: &mut Vec<(PathBuf, u64, u128)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            find(&path, out);
        } else if crate::erp::is_archive_name(&entry.file_name().to_string_lossy())
            && let Ok(meta) = entry.metadata()
        {
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            out.push((path, meta.len(), modified));
        }
    }
}

/// `None` once an addon is about to be moved or removed: the pass ends so no file of it stays open.
fn read(
    path: &Path,
    root: &Path,
    interrupted: &dyn Fn() -> bool,
) -> Option<Vec<(String, u64, u64, TextureFault)>> {
    let Ok(file) = ErpFile::open(path) else {
        return Some(Vec::new());
    };
    let Ok(mut data) = std::fs::File::open(path) else {
        return Some(Vec::new());
    };
    let len = data.metadata().map_or(0, |m| m.len());
    let beside = path.parent().unwrap_or(root);
    let side_len = |rel: &str| {
        [root, beside]
            .iter()
            .find_map(|dir| std::fs::metadata(dir.join(rel)).ok().map(|m| m.len()))
    };
    let mut out = Vec::new();
    for res in file.erp.resources.iter().filter(|r| r.kind() == "GfxSurfaceRes") {
        if interrupted() {
            return None;
        }
        let (Ok(head), Some(pixels)) = (file.fragment_data(&mut data, res, 0), res.fragments.get(1)) else {
            continue;
        };
        let stored = pixels.packed().unwrap_or(0);
        let left = len.saturating_sub(file.data_off.saturating_add(pixels.offset));
        if left < stored {
            out.push((res.name.clone(), left, stored, TextureFault::Short));
            continue;
        }
        let descriptor = file.fragment_data(&mut data, res, 2).ok();
        if let Some((have, need, fault)) = shortfall(&head, pixels.size, descriptor.as_deref(), &side_len) {
            out.push((res.name.clone(), have, need, fault));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests;
