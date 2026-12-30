//! The files a build writes and later reuses: flushed to the disk before anything says they are whole, and
//! looked at before an archive among them is used again. A crash or power loss otherwise leaves a file with
//! its full size and zeros for contents.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use swofty_formats::erp::{ErpFile, MAGIC, ZSTD};

use crate::{Result, io_err};

/// Flushes the data of each of `files`, several at a time where the drive reads from many places at no cost.
/// `before` runs ahead of each file, and its error ends the flush.
pub(crate) fn flush(files: &[PathBuf], before: &(dyn Fn() -> Result<()> + Sync)) -> Result<()> {
    let threads = crate::parallel::readers(files.first().and_then(|f| f.parent()));
    crate::parallel::try_in_parallel(files, threads, |file| {
        before()?;
        crate::sync_file(file)
    })
    .map(|_| ())
}

/// Writes `body` to `marker`, the file that says the folder `dir` is whole, after every file in `dir` is on
/// the disk. Where that fails there is no marker, so the folder is made again the next time.
pub(crate) fn mark(dir: &Path, marker: &Path, body: &[u8]) {
    if let Err(e) = try_mark(dir, marker, body) {
        std::fs::remove_file(marker).ok();
        eprintln!("swofty-core: {} is made again next time: {e}", dir.display());
    }
}

fn try_mark(dir: &Path, marker: &Path, body: &[u8]) -> Result<()> {
    let mut files = Vec::new();
    walk(dir, &mut files)?;
    flush(&files, &|| Ok(()))?;
    std::fs::write(marker, body).map_err(io_err(marker))?;
    crate::sync_file(marker)?;
    crate::sync_dir(marker.parent());
    Ok(())
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir).map_err(io_err(dir))? {
        let entry = entry.map_err(io_err(dir))?;
        let path = entry.path();
        match entry.file_type().map_err(io_err(&path))?.is_dir() {
            true => walk(&path, files)?,
            false => files.push(path),
        }
    }
    Ok(())
}

/// Why the archive at `path` is not whole, going by its first bytes, its index and the start of its last zstd
/// frame: the file is empty or starts with zeros, its index does not read, a fragment the index names ends
/// past the file, or that frame is zeros. None for a whole archive, and for a file this can't judge: one that
/// is missing or can't be opened, is not named `.erp`, or holds something else than an archive.
pub(crate) fn damaged(path: &Path) -> Option<&'static str> {
    if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("erp")) {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let mut head = Vec::new();
    (&mut file).take(4).read_to_end(&mut head).ok()?;
    if head.is_empty() {
        return Some("it is empty");
    }
    if head.iter().all(|&b| b == 0) {
        return Some("it starts with zeros");
    }
    if head != MAGIC.as_slice() {
        return None;
    }
    let Ok(archive) = ErpFile::open(path) else {
        return Some("its index does not read");
    };
    let len = file.metadata().ok()?.len();
    let mut last = None;
    for f in archive.erp.resources.iter().flat_map(|r| &r.fragments) {
        let packed = f.packed()?;
        let at = archive.data_off.checked_add(f.offset);
        if at
            .and_then(|at| at.checked_add(packed))
            .is_none_or(|end| end > len)
        {
            return Some("it is cut short");
        }
        if f.compression == ZSTD && packed >= 4 {
            last = last.max(at);
        }
    }
    if let Some(at) = last {
        let mut frame = [0; 4];
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut frame).ok()?;
        if frame == [0; 4] {
            return Some("its last compressed block is zeros");
        }
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, Resource, STORED};

    pub(crate) fn archive_of(resources: Vec<Resource>) -> Vec<u8> {
        let mut header = [0u8; HEADER_LEN];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&3u32.to_le_bytes());
        Erp {
            header,
            version: 3,
            resources,
        }
        .to_bytes()
        .unwrap()
    }

    fn archive() -> Vec<u8> {
        let frame = [[0x28, 0xb5, 0x2f, 0xfd].as_slice(), &[7; 60]].concat();
        let resources = [("eaid://t/a", STORED, vec![5; 64]), ("eaid://t/b", ZSTD, frame)]
            .into_iter()
            .map(|(name, compression, bytes)| Resource {
                name: name.into(),
                kind: swofty_formats::erp::kind("UILayout").unwrap(),
                unk: vec![0; 4],
                fragments: vec![Fragment::new(*b"temp", 64, 0x10, compression, bytes)],
                hash: [0; 16],
            })
            .collect();
        archive_of(resources)
    }

    /// Fills `path` with zeros from `from` on, keeping its size and write time, as a crash can leave it.
    pub(crate) fn zero_in_place(path: &Path, from: u64) {
        let meta = std::fs::metadata(path).unwrap();
        let mut bytes = std::fs::read(path).unwrap();
        bytes[from as usize..].fill(0);
        std::fs::write(path, &bytes).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(meta.modified().unwrap()).unwrap();
    }

    #[test]
    fn a_cut_short_or_zeroed_archive_is_damaged_and_a_whole_one_is_not() {
        let dir = std::env::temp_dir().join(format!("swofty-durable-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.erp");
        let whole = archive();
        let len = whole.len() as u64;
        std::fs::write(&path, &whole).unwrap();
        assert_eq!(damaged(&path), None);

        for cut in [0, 20, len - 1] {
            std::fs::write(&path, &whole[..cut as usize]).unwrap();
            assert!(damaged(&path).is_some(), "cut to {cut} of {len}");
        }
        for from in [0, len - 64] {
            std::fs::write(&path, &whole).unwrap();
            zero_in_place(&path, from);
            assert_eq!(std::fs::metadata(&path).unwrap().len(), len);
            assert!(damaged(&path).is_some(), "zeros from {from} of {len}");
        }

        std::fs::write(&path, b"something else").unwrap();
        assert_eq!(damaged(&path), None);
        assert_eq!(damaged(&dir.join("missing.erp")), None);
        std::fs::write(dir.join("a.bin"), [0; 16]).unwrap();
        assert_eq!(damaged(&dir.join("a.bin")), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_folder_is_marked_once_its_files_are_flushed() {
        let dir = std::env::temp_dir().join(format!("swofty-durable-mark-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.erp"), archive()).unwrap();
        mark(&dir, &dir.join(".done"), b"2");
        assert_eq!(std::fs::read(dir.join(".done")).unwrap(), b"2");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_with_a_file_that_cannot_be_flushed_is_not_marked() {
        let dir = std::env::temp_dir().join(format!("swofty-durable-unflushed-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(dir.join("gone"), dir.join("a.erp")).unwrap();
        mark(&dir, &dir.join(".done"), b"2");
        assert!(!dir.join(".done").exists());
        std::fs::remove_dir_all(&dir).ok();
    }
}
