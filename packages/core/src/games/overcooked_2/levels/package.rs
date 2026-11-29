//! A level as the server takes and gives it: a zip of `level.json` and `thumbnail.png` at its root.

use std::io::{Cursor, Read, Write};
use std::path::Path;

use super::{Envelope, LEVEL_FILE, LEVEL_LIMIT, THUMBNAIL_FILE, THUMBNAIL_LIMIT, ZIP_LIMIT};
use crate::{Error, Result, io_err};

/// The level folder `dir` zipped for upload, with its envelope. It needs its thumbnail, and the zip must fit the
/// server's limit.
pub fn pack(dir: &Path) -> Result<(Envelope, Vec<u8>)> {
    let envelope = super::read(dir)?;
    let thumbnail = super::thumbnail(dir)?.ok_or_else(|| {
        Error::Other(format!(
            "{} has no {THUMBNAIL_FILE}; save the level in the editor again to capture one",
            envelope.name
        ))
    })?;
    let level = dir.join(LEVEL_FILE);
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, path) in [(LEVEL_FILE, &level), (THUMBNAIL_FILE, &thumbnail)] {
        let bytes = std::fs::read(path).map_err(io_err(path))?;
        zip.start_file(name, options)?;
        zip.write_all(&bytes).map_err(io_err(path))?;
    }
    let bytes = zip.finish()?.into_inner();
    if bytes.len() as u64 > ZIP_LIMIT {
        return Err(Error::Other(format!(
            "{} zips to {} bytes, over the {ZIP_LIMIT}-byte limit; a smaller thumbnail helps",
            envelope.name,
            bytes.len()
        )));
    }
    Ok((envelope, bytes))
}

/// The file of a level a zip entry is: `level.json` or `thumbnail.png`, at the root or in one folder.
fn level_file(name: &str) -> Option<&'static str> {
    let name = name.replace('\\', "/");
    let parts: Vec<&str> = name.split('/').filter(|p| !p.is_empty()).collect();
    let file = match parts.as_slice() {
        [file] | [_, file] => *file,
        _ => return None,
    };
    [LEVEL_FILE, THUMBNAIL_FILE].into_iter().find(|f| *f == file)
}

/// Writes the `level.json` and `thumbnail.png` of the level zip `bytes` into `dest`; every other entry is left out.
pub fn unpack(bytes: &[u8], dest: &Path) -> Result<()> {
    if bytes.len() as u64 > ZIP_LIMIT {
        return Err(Error::Other(format!(
            "the level zip is {} bytes, over the {ZIP_LIMIT}-byte limit",
            bytes.len()
        )));
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut found = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let Some(file) = level_file(&entry.name()?) else {
            continue;
        };
        if found.iter().any(|(f, _)| *f == file) {
            return Err(Error::Other(format!("the level zip holds {file} twice")));
        }
        let limit = if file == LEVEL_FILE {
            LEVEL_LIMIT
        } else {
            THUMBNAIL_LIMIT
        };
        let mut data = Vec::new();
        (&mut entry)
            .take(limit + 1)
            .read_to_end(&mut data)
            .map_err(|e| Error::Other(format!("reading {file} from the level zip: {e}")))?;
        if data.len() as u64 > limit {
            return Err(Error::Other(format!(
                "{file} in the level zip is over the {limit}-byte limit"
            )));
        }
        found.push((file, data));
    }
    if !found.iter().any(|(f, _)| *f == LEVEL_FILE) {
        return Err(Error::Other(format!("the level zip has no {LEVEL_FILE}")));
    }
    std::fs::create_dir_all(dest).map_err(io_err(dest))?;
    for (file, data) in found {
        let to = dest.join(file);
        std::fs::write(&to, data).map_err(io_err(&to))?;
    }
    Ok(())
}
