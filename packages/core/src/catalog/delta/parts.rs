//! One big archive of an update, fetched in parts. An `.erp` starts with an index that names each piece of its data
//! with its sizes and its resource's hash, so the pieces the installed copy already holds are taken from there and
//! only the others are downloaded.
//!
//! The hash is what the tool that wrote the archive put there, and some tools keep an old one for changed data. So
//! a match is a guess: the caller checks the finished file against the CRC-32 the package lists.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use flate2::Crc;
use swofty_formats::erp::{Erp, ErpFile, HEADER_LEN, MAGIC, STORED};

use super::READ_BUF;
use super::zip_remote::{
    ByteRange, MAX_CHUNK_SIZE, MERGE_GAP, METHOD_STORED, RemoteEntry, parse_local_header_data_offset,
};

/// An archive smaller than this is fetched whole: reading its index first takes a request of its own.
pub(super) const MIN_SIZE: u64 = 4 * 1024 * 1024;
/// A larger index is not read.
const MAX_INDEX: u64 = 64 * 1024 * 1024;
/// How much more than the installed archive's index the first request for the new one asks for.
const INDEX_GROWTH: u64 = 64 * 1024;
/// A piece up to this size can have the same size and hash as the installed one and still hold other bytes.
const SMALL: u64 = 4096;

/// Bytes of the installed archive the new one holds too.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    to: Range<u64>,
    from: u64,
    /// Looked at first when the finished file is wrong: small, or stored without compression, where a change
    /// leaves the size as it was.
    doubtful: bool,
}

/// Downloaded bytes of the new archive, and where the side file holds them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fetched {
    to: Range<u64>,
    at: u64,
}

/// An archive being put together from the installed one and downloaded parts.
pub(super) struct Parts {
    pub(super) entry: usize,
    installed: PathBuf,
    /// Holds what was downloaded until the archive is written. It lies outside the update's folder, whose every
    /// file is installed, and goes with this value.
    side: PathBuf,
    /// Where the archive starts in the package.
    start: u64,
    len: u64,
    index: Vec<u8>,
    kept: Vec<Kept>,
    fetched: Vec<Fetched>,
}

impl Drop for Parts {
    fn drop(&mut self) {
        std::fs::remove_file(&self.side).ok();
    }
}

/// Whether the entry can be fetched in parts: it is a large archive the package holds as it is.
pub(super) fn may_split(entry: &RemoteEntry) -> bool {
    entry.method == METHOD_STORED
        && entry.compressed_size == entry.uncompressed_size
        && entry.uncompressed_size >= MIN_SIZE
        && entry.name.to_ascii_lowercase().ends_with(".erp")
}

impl Parts {
    /// What `entry`, number `number` of the package, needs beyond the archive `installed`, or none when it is
    /// better fetched whole. `fetch` downloads a range of the package. Nothing is written before
    /// [`Parts::write`], which `side` is for.
    pub(super) fn plan(
        number: usize,
        entry: &RemoteEntry,
        installed: &Path,
        side: PathBuf,
        fetch: &mut dyn FnMut(Range<u64>) -> Result<Vec<u8>, String>,
    ) -> Option<Self> {
        let old = ErpFile::open(installed).ok()?;
        let (start, index) = fetch_index(entry, old.data_off, fetch)?;
        let len = entry.uncompressed_size;
        let kept = match_pieces(&Erp::from_index(&index).ok()?, index.len() as u64, len, &old)?;
        let mut parts = Self {
            entry: number,
            installed: installed.to_owned(),
            side,
            start,
            len,
            index,
            kept,
            fetched: Vec::new(),
        };
        let missing = parts.missing();
        let download: u64 = missing.iter().map(|r| r.end - r.start).sum();
        if download.saturating_mul(4) > len.saturating_mul(3) {
            return None;
        }
        parts.expect(missing);
        Some(parts)
    }

    /// The ranges of the package to download.
    pub(super) fn ranges(&self) -> Vec<ByteRange> {
        self.ranges_of(&self.fetched)
    }

    fn ranges_of(&self, fetched: &[Fetched]) -> Vec<ByteRange> {
        let mut out = Vec::new();
        for f in fetched {
            let mut at = f.to.start;
            while at < f.to.end {
                let end = f.to.end.min(at + MAX_CHUNK_SIZE);
                out.push(ByteRange {
                    start: self.start + at,
                    end: self.start + end,
                    entry_indices: vec![self.entry],
                });
                at = end;
            }
        }
        out
    }

    /// Keeps the downloaded bytes of `range`, one of those asked for.
    pub(super) fn keep(&self, range: &ByteRange, bytes: &[u8]) -> Result<(), String> {
        let at = range.start - self.start;
        let to = self
            .fetched
            .iter()
            .rev()
            .find(|f| f.to.contains(&at))
            .ok_or("a part no one asked for")?;
        let write = || {
            let mut side = File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&self.side)?;
            side.seek(SeekFrom::Start(to.at + (at - to.to.start)))?;
            side.write_all(bytes)
        };
        write().map_err(|e| format!("could not write {}: {e}", self.side.display()))
    }

    /// Writes the archive to `dst` and says whether it has the checksum `crc32`.
    pub(super) fn write(&self, dst: &Path, crc32: u32) -> Result<bool, String> {
        let at = |path: &Path| {
            let path = path.to_owned();
            move |e: std::io::Error| format!("could not read or write {}: {e}", path.display())
        };
        if let Some(dir) = dst.parent() {
            std::fs::create_dir_all(dir).map_err(at(dir))?;
        }
        let mut old = File::open(&self.installed).map_err(at(&self.installed))?;
        let mut side = match self.fetched.is_empty() {
            true => None,
            false => Some(File::open(&self.side).map_err(at(&self.side))?),
        };
        let mut out = File::create(dst).map_err(at(dst))?;
        let mut crc = Crc::new();
        crc.update(&self.index);
        out.write_all(&self.index).map_err(at(dst))?;
        let mut buf = vec![0; READ_BUF];
        for (len, source, from) in self.sources()? {
            let (file, path) = match (source, side.as_mut()) {
                (Source::Side, Some(side)) => (side, &self.side),
                (Source::Side, None) => return Err("nothing was downloaded".into()),
                (Source::Installed, _) => (&mut old, &self.installed),
            };
            file.seek(SeekFrom::Start(from)).map_err(at(path))?;
            let mut left = len;
            while left > 0 {
                let n = left.min(buf.len() as u64) as usize;
                file.read_exact(&mut buf[..n]).map_err(at(path))?;
                crc.update(&buf[..n]);
                out.write_all(&buf[..n]).map_err(at(dst))?;
                left -= n as u64;
            }
        }
        Ok(crc.sum() == crc32)
    }

    /// The ranges to download so that no doubtful piece comes from the installed archive any more; none when that is
    /// no better than fetching the archive whole.
    pub(super) fn doubted(&mut self) -> Option<Vec<ByteRange>> {
        let doubtful = self
            .kept
            .iter()
            .filter(|k| k.doubtful && !self.fetched.iter().any(|f| f.to.contains(&k.to.start)))
            .map(|k| k.to.clone())
            .collect();
        let again = merged(doubtful);
        let download: u64 = again.iter().map(|r| r.end - r.start).sum();
        if download == 0 || download > self.len / 2 {
            return None;
        }
        let before = self.fetched.len();
        self.expect(again);
        Some(self.ranges_of(&self.fetched[before..]))
    }

    fn expect(&mut self, ranges: Vec<Range<u64>>) {
        let mut at = self.fetched.last().map_or(0, |f| f.at + (f.to.end - f.to.start));
        for to in ranges {
            let len = to.end - to.start;
            self.fetched.push(Fetched { to, at });
            at += len;
        }
    }

    /// What neither the index nor the installed archive holds.
    fn missing(&self) -> Vec<Range<u64>> {
        let mut out = Vec::new();
        let mut at = self.index.len() as u64;
        for k in &self.kept {
            if k.to.start > at {
                out.push(at..k.to.start);
            }
            at = k.to.end;
        }
        if at < self.len {
            out.push(at..self.len);
        }
        merged(out)
    }

    /// Where the bytes after the index come from, in order: how many, which file, and where in it. What was
    /// downloaded goes before what is installed.
    fn sources(&self) -> Result<Vec<(u64, Source, u64)>, String> {
        let mut fetched: Vec<&Fetched> = self.fetched.iter().collect();
        fetched.sort_by_key(|f| f.to.start);
        let (mut next, mut kept) = (fetched.into_iter().peekable(), self.kept.iter().peekable());
        let mut widest: Option<&Fetched> = None;
        let mut out = Vec::new();
        let mut at = self.index.len() as u64;
        while at < self.len {
            while let Some(f) = next.next_if(|f| f.to.start <= at) {
                if widest.is_none_or(|w| f.to.end > w.to.end) {
                    widest = Some(f);
                }
            }
            while kept.next_if(|k| k.to.end <= at).is_some() {}
            let end;
            if let Some(f) = widest.filter(|f| f.to.end > at) {
                end = f.to.end;
                out.push((end - at, Source::Side, f.at + (at - f.to.start)));
            } else if let Some(k) = kept.peek().filter(|k| k.to.start <= at) {
                end = next.peek().map_or(k.to.end, |f| f.to.start.min(k.to.end));
                out.push((end - at, Source::Installed, k.from + (at - k.to.start)));
            } else {
                return Err(format!("no source for byte {at} of the archive"));
            }
            at = end;
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Installed,
    Side,
}

/// Where the archive `entry` starts in the package, and its index. The first request guesses the index's length
/// from `before`, the installed archive's.
fn fetch_index(
    entry: &RemoteEntry,
    before: u64,
    fetch: &mut dyn FnMut(Range<u64>) -> Result<Vec<u8>, String>,
) -> Option<(u64, Vec<u8>)> {
    let header = entry.local_header_offset;
    let named = 30 + u64::from(entry.name_len);
    let guess = before
        .saturating_add(INDEX_GROWTH)
        .min(entry.uncompressed_size)
        .min(MAX_INDEX);
    let first = fetch(header..header.checked_add(named + guess)?).ok()?;
    let start = parse_local_header_data_offset(first.get(..30)?, header).ok()?;
    let mut index = first.get((start - header) as usize..)?.to_vec();
    if index.len() < HEADER_LEN || &index[..4] != MAGIC {
        return None;
    }
    let len = u64::from_le_bytes(index[0x20..0x28].try_into().expect("8 bytes"));
    if len < HEADER_LEN as u64 || len > MAX_INDEX || len > entry.uncompressed_size {
        return None;
    }
    if len > index.len() as u64 {
        index.extend(fetch(start.checked_add(index.len() as u64)?..start.checked_add(len)?).ok()?);
    }
    index.truncate(len as usize);
    Some((start, index))
}

/// The pieces of the `len` bytes long archive `new`, whose data starts at `data`, that `old` holds by their name, sizes
/// and hash, in order and apart from each other. None for an index that points outside its archive.
fn match_pieces(new: &Erp, data: u64, len: u64, old: &ErpFile) -> Option<Vec<Kept>> {
    let old_len = std::fs::metadata(&old.path).ok()?.len();
    let mut have = HashMap::new();
    for (key, offset, size) in pieces(&old.erp) {
        let from = old.data_off.checked_add(offset)?;
        if from.checked_add(size)? <= old_len {
            have.insert(key, from);
        }
    }
    let mut all: Vec<_> = pieces(new).collect();
    all.sort_by_key(|(_, offset, _)| *offset);
    let mut kept: Vec<Kept> = Vec::new();
    let mut at = data;
    for (key, offset, size) in all {
        let start = data.checked_add(offset)?;
        let end = start.checked_add(size)?;
        if end > len {
            return None;
        }
        // Two pieces that share bytes: the first one brought them.
        if start < at || size == 0 {
            continue;
        }
        at = end;
        let Some(&from) = have.get(&key) else { continue };
        let doubtful = size <= SMALL || key.compression == STORED;
        match kept.last_mut() {
            Some(k)
                if k.to.end == start && k.from + (start - k.to.start) == from && k.doubtful == doubtful =>
            {
                k.to.end = end;
            }
            _ => kept.push(Kept {
                to: start..end,
                from,
                doubtful,
            }),
        }
    }
    Some(kept)
}

/// What names a piece of an archive's data.
#[derive(PartialEq, Eq, Hash)]
struct Key<'a> {
    resource: &'a str,
    kind: [u8; 16],
    hash: [u8; 16],
    number: usize,
    name: [u8; 4],
    size: u64,
    packed: u64,
    flags: u32,
    compression: u8,
}

/// Each piece of `erp` with where it starts in the data and how many bytes it takes there.
fn pieces(erp: &Erp) -> impl Iterator<Item = (Key<'_>, u64, u64)> {
    erp.resources.iter().flat_map(|r| {
        r.fragments.iter().enumerate().filter_map(|(number, f)| {
            let packed = f.packed()?;
            let key = Key {
                resource: &r.name,
                kind: r.kind,
                hash: r.hash,
                number,
                name: f.name,
                size: f.size,
                packed,
                flags: f.flags,
                compression: f.compression,
            };
            Some((key, f.offset, packed))
        })
    })
}

/// `ranges`, which are in order, with those less than [`MERGE_GAP`] apart as one: a request costs more than the bytes
/// between them.
fn merged(ranges: Vec<Range<u64>>) -> Vec<Range<u64>> {
    let mut out: Vec<Range<u64>> = Vec::new();
    for r in ranges {
        match out.last_mut() {
            Some(last) if r.start - last.end <= MERGE_GAP => last.end = r.end,
            _ => out.push(r),
        }
    }
    out
}
