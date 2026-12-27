use std::path::Path;

use swofty_formats::erp::ErpFile;

use super::{ASSET_GROUPS, unread};
use crate::Result;
use crate::addons::builtin::loader_files;

pub fn served_at_runtime(rel: &str) -> bool {
    rel.starts_with(ASSET_GROUPS)
}

/// The raw index of the archive at `path`, without reading its resources.
pub fn index_of(path: &Path) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 0x30];
    f.read_exact(&mut head).ok()?;
    if &head[..4] != b"ERPK" {
        return None;
    }
    let at = u64::from_le_bytes(head[0x10..0x18].try_into().ok()?);
    let len = u64::from_le_bytes(head[0x18..0x20].try_into().ok()?);
    if len > 1 << 28 {
        return None;
    }
    let mut index = vec![0; len as usize];
    f.seek(SeekFrom::Start(at)).ok()?;
    f.read_exact(&mut index).ok()?;
    Some(index)
}

/// Whether `name`, a file name or a path with `/`, is the `._` AppleDouble file macOS leaves beside a file it
/// copies. It holds none of that file, and the launcher leaves it where it is.
pub fn is_apple_double(name: &str) -> bool {
    name.rsplit('/').next().is_some_and(|file| file.starts_with("._"))
}

/// Whether `name`, a file name or a path with `/`, is a game archive by its name: `.erp` in either case, and
/// not an AppleDouble file.
pub fn is_archive_name(name: &str) -> bool {
    !is_apple_double(name) && name.to_ascii_lowercase().ends_with(".erp")
}

/// Every archive under `dir`, as `rel/<path>`.
pub fn erp_files(dir: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let path = e.path();
        let child = format!("{rel}/{name}");
        if path.is_dir() {
            erp_files(&path, &child, out);
        } else if is_archive_name(&name) {
            out.push(child);
        }
    }
}

fn index_needle(name: &str) -> Vec<u8> {
    let mut needle = ((name.len() + 1) as u16).to_le_bytes().to_vec();
    needle.extend_from_slice(name.as_bytes());
    needle.push(0);
    needle
}

/// A resource name as an archive index spells it, ready to look for in any number of indexes.
pub struct IndexName(memchr::memmem::Finder<'static>);

impl IndexName {
    pub fn new(name: &str) -> Self {
        Self(memchr::memmem::Finder::new(&index_needle(name)).into_owned())
    }

    /// Whether the archive index `index` lists the name, matched as an index spells it.
    pub fn in_index(&self, index: &[u8]) -> bool {
        self.0.find(index).is_some()
    }
}

/// Whether the archive index `index` lists a resource named `name`, matched as an index spells it.
pub fn index_holds(index: &[u8], name: &str) -> bool {
    IndexName::new(name).in_index(index)
}

/// The asset group folder of a resource name, such as `2025_asset_groups/ui_package` for
/// `eaid://ui_package/...`.
pub fn group_dir(name: &str) -> Option<String> {
    let group = name.strip_prefix("eaid://")?.split('/').next()?;
    (!group.is_empty()).then(|| format!("{ASSET_GROUPS}/{group}"))
}

pub fn mipmap_path(target: &str, rel: &str) -> String {
    format!("{}/{rel}", target.trim_end_matches('/'))
}

pub fn mipmap_names(from: &Path) -> Vec<String> {
    if !from.is_dir() {
        return Vec::new();
    }
    loader_files(from)
        .map(|files| files.into_keys().collect())
        .unwrap_or_default()
}

pub fn overlay_names(path: &Path) -> Result<Vec<String>> {
    let file = ErpFile::open(path).map_err(unread(path.display()))?;
    Ok(file.erp.resources.iter().map(|r| r.name.clone()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows_scan(index: &[u8], name: &str) -> bool {
        let needle = index_needle(name);
        index
            .windows(needle.len())
            .any(|w| w[0] == needle[0] && w == needle.as_slice())
    }

    #[test]
    fn an_apple_double_file_is_not_an_archive() {
        for name in [
            "ferrari.erp",
            "FERRARI.ERP",
            "a/._b/ferrari.erp",
            "._a.erp/ferrari.erp",
        ] {
            assert!(is_archive_name(name), "{name}");
        }
        for name in ["._ferrari.erp", "teams/ferrari/wep/._ferrari.erp", "ferrari.bdl"] {
            assert!(!is_archive_name(name), "{name}");
        }
        let dir = std::env::temp_dir().join(format!("swofty-erp-files-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("wep")).unwrap();
        for name in ["wep/ferrari.erp", "wep/._ferrari.erp"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let mut found = Vec::new();
        erp_files(&dir, "cars", &mut found);
        assert_eq!(found, ["cars/wep/ferrari.erp"]);
        assert!(dir.join("wep/._ferrari.erp").is_file());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_name_is_found_in_an_index_exactly_where_a_scan_of_every_window_finds_it() {
        let mut index = vec![0u8; 40];
        for name in ["eaid://a/b", "eaid://a/bc", "x"] {
            index.extend(index_needle(name));
            index.extend([7, 0, 1]);
        }
        for name in ["eaid://a/b", "eaid://a/bc", "x", "eaid://a/", "y", ""] {
            assert_eq!(index_holds(&index, name), windows_scan(&index, name), "{name}");
        }
        assert!(index_holds(&index, "eaid://a/b"));
        assert!(!index_holds(&index, "eaid://a/"));
    }
}
