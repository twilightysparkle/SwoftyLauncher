use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use zip::ZipArchive;

use super::{MAX_ARCHIVE, invalid};
use crate::{Result, io_err};

pub(super) const MAX_MANIFEST: u64 = 64 * 1024;
const MAX_EXPANDED: u64 = 4 * 1024 * 1024 * 1024;
const MAX_FILES: usize = 40_000;

pub(crate) fn safe_component(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.ends_with(['.', ' '])
        && !name
            .bytes()
            .any(|b| b.is_ascii_control() || b"<>:\"/\\|?*".contains(&b))
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p).is_some_and(|n| {
                matches!(
                    n,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

pub(crate) fn relative(path: &str) -> Result<PathBuf> {
    if path.len() > 512 || !path.split('/').all(safe_component) {
        return Err(invalid(format!("invalid portable Tool path {path:?}")));
    }
    Ok(path.into())
}

pub(super) fn open(path: &Path) -> Result<ZipArchive<File>> {
    let file = File::open(path).map_err(io_err(path))?;
    if !file.metadata().map_err(io_err(path))?.is_file()
        || file.metadata().map_err(io_err(path))?.len() > MAX_ARCHIVE
    {
        return Err(invalid("expected a ZIP file of at most 2 GiB"));
    }
    let zip = ZipArchive::new(file).map_err(|e| invalid(format!("{}: {e}", path.display())))?;
    if zip.len() > MAX_FILES {
        return Err(invalid("Tool ZIP has too many entries"));
    }
    Ok(zip)
}

pub(super) fn manifest<T: serde::de::DeserializeOwned>(zip: &mut ZipArchive<File>, name: &str) -> Result<T> {
    let entry = zip
        .by_name(name)
        .map_err(|_| invalid(format!("the ZIP needs {name} at its root")))?;
    let mut data = Vec::new();
    entry
        .take(MAX_MANIFEST + 1)
        .read_to_end(&mut data)
        .map_err(io_err(name))?;
    if data.len() as u64 > MAX_MANIFEST {
        return Err(invalid(format!("{name} exceeds 64 KiB")));
    }
    serde_json::from_slice(&data).map_err(|e| invalid(format!("{name}: {e}")))
}

pub(super) fn unpack(zip: &mut ZipArchive<File>, dest: &Path) -> Result<()> {
    let mut seen = BTreeMap::<String, String>::new();
    let mut remaining = MAX_EXPANDED;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| invalid(format!("ZIP entry: {e}")))?;
        let is_dir = entry.is_dir();
        let raw = std::str::from_utf8(entry.name_raw()).map_err(|_| invalid("Tool paths must use UTF-8"))?;
        let name = if is_dir {
            raw.strip_suffix('/').unwrap_or(raw)
        } else {
            raw
        };
        let rel = relative(name)?;
        let mode = entry.unix_mode().unwrap_or_default();
        let file_type = mode & 0o170000;
        if file_type != 0 && file_type != if is_dir { 0o040000 } else { 0o100000 } {
            return Err(invalid(format!(
                "Tool ZIP entry {name:?} is a link or special file"
            )));
        }
        for (index, _) in name.match_indices('/').chain(std::iter::once((name.len(), ""))) {
            let prefix = &name[..index];
            let spelling = seen
                .entry(prefix.to_lowercase())
                .or_insert_with(|| prefix.to_owned());
            if spelling != prefix {
                return Err(invalid(format!(
                    "Tool ZIP paths {spelling:?} and {prefix:?} collide"
                )));
            }
        }
        let path = dest.join(rel);
        if is_dir {
            fs::create_dir_all(&path).map_err(io_err(&path))?;
            continue;
        }
        let len = entry.size();
        if len > remaining {
            return Err(invalid("Tool ZIP expands past 4 GiB"));
        }
        let parent = path.parent().expect("validated relative path");
        fs::create_dir_all(parent).map_err(io_err(parent))?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io_err(&path))?;
        let written = io::copy(&mut entry.by_ref().take(len + 1), &mut file).map_err(io_err(&path))?;
        if written != len {
            return Err(invalid(format!("ZIP size mismatch for {}", path.display())));
        }
        remaining -= written;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o644 | (mode & 0o111)))
                .map_err(io_err(&path))?;
        }
        file.sync_all().map_err(io_err(&path))?;
    }
    Ok(())
}
