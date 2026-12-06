//! Remote ZIP and ZIP64 metadata parsing and HTTP byte-range planning.
//!
//! Parses only the End-of-Central-Directory (including ZIP64 Locator + ZIP64 EOCD),
//! the Central Directory (including ZIP64 extended information extra fields `0x0001`),
//! and Local File Headers so an incremental update only downloads changed entries.

use std::path::PathBuf;

pub(crate) const EOCD_SIG: [u8; 4] = *b"PK\x05\x06";
pub(crate) const ZIP64_LOCATOR_SIG: [u8; 4] = *b"PK\x06\x07";
pub(crate) const ZIP64_EOCD_SIG: [u8; 4] = *b"PK\x06\x06";
pub(crate) const CD_ENTRY_SIG: [u8; 4] = *b"PK\x01\x02";
pub(crate) const LOCAL_HEADER_SIG: [u8; 4] = *b"PK\x03\x04";

pub(crate) const METHOD_STORED: u16 = 0;
pub(crate) const METHOD_DEFLATE: u16 = 8;

/// Maximum EOCD size: 22-byte fixed record + 65,535-byte comment.
/// Fetching 65,557 bytes from the tail guarantees the EOCD (and usually the ZIP64
/// locator + ZIP64 EOCD record) is present in a single Range request.
pub(crate) const TAIL_SIZE: u64 = 65_557;
pub(crate) const MAX_CD_SIZE: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_ENTRIES: u64 = 500_000;

/// Gaps up to 128 KB between changed entries are merged into one HTTP Range request.
pub(crate) const MERGE_GAP: u64 = 128 * 1024;
/// Maximum size of a coalesced multi-entry chunk; single entries larger than this
/// are fetched in their own streamed Range request.
pub(crate) const MAX_CHUNK_SIZE: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CentralDirLocation {
    pub cd_offset: u64,
    pub cd_size: u64,
    pub entries_total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EocdLocate {
    Ready(CentralDirLocation),
    NeedZip64Eocd { offset: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RemoteEntry {
    pub name: String,
    pub is_dir: bool,
    pub method: u16,
    pub crc32: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub local_header_offset: u64,
    pub name_len: u16,
}

/// An exclusive byte range `[start, end)` covering one or more needed ZIP entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ByteRange {
    pub start: u64,
    pub end: u64,
    pub entry_indices: Vec<usize>,
}

impl ByteRange {
    pub(crate) fn len(&self) -> u64 {
        self.end.saturating_sub(self.start)
    }
}

fn read_u16(buf: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(buf.get(off..off + 2)?.try_into().ok()?))
}

fn read_u32(buf: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(off..off + 4)?.try_into().ok()?))
}

fn read_u64(buf: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(buf.get(off..off + 8)?.try_into().ok()?))
}

/// Locates the Central Directory from the tail bytes of a ZIP/ZIP64 archive.
pub(crate) fn parse_eocd(
    tail: &[u8],
    tail_start: u64,
    total_size: u64,
) -> std::result::Result<EocdLocate, String> {
    if tail.len() < 22 {
        return Err("archive tail is smaller than a ZIP EOCD record".into());
    }
    let mut eocd_pos = None;
    for pos in (0..=tail.len() - 22).rev() {
        if tail[pos..pos + 4] == EOCD_SIG {
            let comment_len = read_u16(tail, pos + 20).unwrap_or(u16::MAX) as usize;
            if pos + 22 + comment_len == tail.len() {
                eocd_pos = Some(pos);
                break;
            }
        }
    }
    let Some(pos) = eocd_pos else {
        return Err("ZIP end-of-central-directory record not found".into());
    };

    let disk = read_u16(tail, pos + 4).unwrap();
    let cd_disk = read_u16(tail, pos + 6).unwrap();
    let entries_total = read_u16(tail, pos + 10).unwrap() as u64;
    let cd_size = read_u32(tail, pos + 12).unwrap() as u64;
    let cd_offset = read_u32(tail, pos + 16).unwrap() as u64;

    // Check for ZIP64 EOCD Locator immediately preceding the EOCD (20 bytes).
    if pos >= 20 && tail[pos - 20..pos - 16] == ZIP64_LOCATOR_SIG {
        let loc_disk = read_u32(tail, pos - 16).unwrap();
        let z64_eocd_offset = read_u64(tail, pos - 12).unwrap();
        let total_disks = read_u32(tail, pos - 4).unwrap();
        if loc_disk != 0 || total_disks > 1 {
            return Err("multi-disk ZIP64 archives are not supported".into());
        }
        if z64_eocd_offset >= tail_start
            && let Some(rel) = (z64_eocd_offset - tail_start).try_into().ok()
            && rel + 56 <= tail.len()
        {
            let loc = parse_zip64_eocd(&tail[rel..], total_size)?;
            return Ok(EocdLocate::Ready(loc));
        }
        if z64_eocd_offset.saturating_add(56) > total_size {
            return Err("ZIP64 EOCD offset is outside the archive".into());
        }
        return Ok(EocdLocate::NeedZip64Eocd {
            offset: z64_eocd_offset,
        });
    }

    if disk != 0 || cd_disk != 0 {
        return Err("multi-disk ZIP archives are not supported".into());
    }
    if cd_offset == u32::MAX as u64 || cd_size == u32::MAX as u64 || entries_total == u16::MAX as u64 {
        return Err("ZIP64 sentinel values without a ZIP64 locator".into());
    }
    validate_cd_location(
        CentralDirLocation {
            cd_offset,
            cd_size,
            entries_total,
        },
        total_size,
    )
    .map(EocdLocate::Ready)
}

/// Parses a 56-byte (minimum) ZIP64 End-of-Central-Directory record.
pub(crate) fn parse_zip64_eocd(
    record: &[u8],
    total_size: u64,
) -> std::result::Result<CentralDirLocation, String> {
    if record.len() < 56 || record[0..4] != ZIP64_EOCD_SIG {
        return Err("invalid ZIP64 end-of-central-directory signature".into());
    }
    let disk = read_u32(record, 16).unwrap();
    let cd_disk = read_u32(record, 20).unwrap();
    if disk != 0 || cd_disk != 0 {
        return Err("multi-disk ZIP64 archives are not supported".into());
    }
    let entries_total = read_u64(record, 32).unwrap();
    let cd_size = read_u64(record, 40).unwrap();
    let cd_offset = read_u64(record, 48).unwrap();
    validate_cd_location(
        CentralDirLocation {
            cd_offset,
            cd_size,
            entries_total,
        },
        total_size,
    )
}

fn validate_cd_location(
    loc: CentralDirLocation,
    total_size: u64,
) -> std::result::Result<CentralDirLocation, String> {
    if loc.cd_size > MAX_CD_SIZE {
        return Err(format!("central directory is too large ({} bytes)", loc.cd_size));
    }
    if loc.entries_total > MAX_ENTRIES {
        return Err(format!("archive has too many entries ({})", loc.entries_total));
    }
    if loc
        .cd_offset
        .checked_add(loc.cd_size)
        .is_none_or(|end| end > total_size)
    {
        return Err("central directory extends past the end of the archive".into());
    }
    Ok(loc)
}

/// Parses all entries from the raw Central Directory bytes.
pub(crate) fn parse_central_directory(
    cd: &[u8],
    expected_entries: u64,
) -> std::result::Result<Vec<RemoteEntry>, String> {
    let mut entries = Vec::with_capacity((expected_entries as usize).min(16_384));
    let mut pos = 0usize;
    while pos < cd.len() {
        if pos + 46 > cd.len() || cd[pos..pos + 4] != CD_ENTRY_SIG {
            return Err(format!("corrupt central directory header at byte {pos}"));
        }
        let flags = read_u16(cd, pos + 8).unwrap();
        if flags & 1 != 0 {
            return Err("encrypted ZIP entries are not supported for delta updates".into());
        }
        let method = read_u16(cd, pos + 10).unwrap();
        let crc32 = read_u32(cd, pos + 16).unwrap();
        let csize_32 = read_u32(cd, pos + 20).unwrap();
        let usize_32 = read_u32(cd, pos + 24).unwrap();
        let name_len = read_u16(cd, pos + 28).unwrap();
        let extra_len = read_u16(cd, pos + 30).unwrap();
        let comment_len = read_u16(cd, pos + 32).unwrap();
        let disk_start_16 = read_u16(cd, pos + 34).unwrap();
        let lhoff_32 = read_u32(cd, pos + 42).unwrap();

        let name_start = pos + 46;
        let name_end = name_start + name_len as usize;
        let extra_end = name_end + extra_len as usize;
        let next = extra_end + comment_len as usize;
        if next > cd.len() {
            return Err(format!("truncated central directory entry at byte {pos}"));
        }

        let name = std::str::from_utf8(&cd[name_start..name_end])
            .map_err(|_| format!("non-UTF-8 entry name at byte {pos}"))?
            .to_owned();

        let mut uncompressed_size = usize_32 as u64;
        let mut compressed_size = csize_32 as u64;
        let mut local_header_offset = lhoff_32 as u64;

        let needs_z64 =
            usize_32 == u32::MAX || csize_32 == u32::MAX || lhoff_32 == u32::MAX || disk_start_16 == u16::MAX;
        if needs_z64 {
            parse_zip64_extra(
                &cd[name_end..extra_end],
                usize_32 == u32::MAX,
                csize_32 == u32::MAX,
                lhoff_32 == u32::MAX,
                disk_start_16 == u16::MAX,
                &mut uncompressed_size,
                &mut compressed_size,
                &mut local_header_offset,
            )?;
        }

        let is_dir = name.ends_with('/') || name.ends_with('\\');
        entries.push(RemoteEntry {
            name,
            is_dir,
            method,
            crc32,
            compressed_size,
            uncompressed_size,
            local_header_offset,
            name_len,
        });
        pos = next;
    }
    if entries.len() as u64 != expected_entries {
        return Err(format!(
            "central directory had {} entries, EOCD listed {expected_entries}",
            entries.len()
        ));
    }
    Ok(entries)
}

#[allow(clippy::too_many_arguments)]
fn parse_zip64_extra(
    extra: &[u8],
    need_usize: bool,
    need_csize: bool,
    need_lhoff: bool,
    need_disk: bool,
    uncompressed_size: &mut u64,
    compressed_size: &mut u64,
    local_header_offset: &mut u64,
) -> std::result::Result<(), String> {
    let mut pos = 0usize;
    while pos + 4 <= extra.len() {
        let header_id = read_u16(extra, pos).unwrap();
        let data_len = read_u16(extra, pos + 2).unwrap() as usize;
        let data_start = pos + 4;
        let data_end = data_start + data_len;
        if data_end > extra.len() {
            return Err("truncated ZIP extra field".into());
        }
        if header_id == 0x0001 {
            let mut z = data_start;
            if need_usize {
                *uncompressed_size = read_u64(extra, z)
                    .filter(|_| z + 8 <= data_end)
                    .ok_or("truncated ZIP64 uncompressed size")?;
                z += 8;
            }
            if need_csize {
                *compressed_size = read_u64(extra, z)
                    .filter(|_| z + 8 <= data_end)
                    .ok_or("truncated ZIP64 compressed size")?;
                z += 8;
            }
            if need_lhoff {
                *local_header_offset = read_u64(extra, z)
                    .filter(|_| z + 8 <= data_end)
                    .ok_or("truncated ZIP64 local header offset")?;
                z += 8;
            }
            if need_disk {
                let disk = read_u32(extra, z)
                    .filter(|_| z + 4 <= data_end)
                    .ok_or("truncated ZIP64 disk start")?;
                if disk != 0 {
                    return Err("multi-disk ZIP64 entry is not supported".into());
                }
            }
            return Ok(());
        }
        pos = data_end;
    }
    Err("missing ZIP64 extra field for 64-bit entry".into())
}

/// Parses a 30-byte Local File Header and returns the absolute file offset where
/// the entry's compressed payload begins.
pub(crate) fn parse_local_header_data_offset(
    header_30: &[u8],
    local_header_offset: u64,
) -> std::result::Result<u64, String> {
    if header_30.len() < 30 || header_30[0..4] != LOCAL_HEADER_SIG {
        return Err(format!(
            "invalid local file header signature at offset {local_header_offset}"
        ));
    }
    let name_len = read_u16(header_30, 26).unwrap() as u64;
    let extra_len = read_u16(header_30, 28).unwrap() as u64;
    local_header_offset
        .checked_add(30)
        .and_then(|o| o.checked_add(name_len))
        .and_then(|o| o.checked_add(extra_len))
        .ok_or_else(|| "local file header offset overflow".into())
}

/// Safe relative path for an archive entry, rejecting `..`, drive letters, NULs,
/// and absolute paths.
pub(crate) fn enclosed_path(name: &str) -> Option<PathBuf> {
    if name.starts_with('/') || name.starts_with('\\') || name.contains('\0') {
        return None;
    }
    let mut out = PathBuf::new();
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => return None,
            p if p.contains(':') => return None,
            p => out.push(p),
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Computes coalesced HTTP byte ranges covering all `needed` entry indices.
///
/// Uses the sorted local-header offsets of ALL entries in the archive (plus
/// `cd_offset`) to tightly bound each entry's local header + payload span without
/// extra HTTP round-trips.
pub(crate) fn coalesce_ranges(
    all_entries: &[RemoteEntry],
    cd_offset: u64,
    needed: &[usize],
    merge_gap: u64,
    max_chunk_size: u64,
) -> Vec<ByteRange> {
    if needed.is_empty() {
        return Vec::new();
    }

    // Collect all unique local header offsets in ascending order to bound each entry.
    let mut offsets: Vec<u64> = all_entries.iter().map(|e| e.local_header_offset).collect();
    offsets.push(cd_offset);
    offsets.sort_unstable();
    offsets.dedup();

    // Build sorted (start, end, entry_idx) spans for needed entries.
    let mut spans: Vec<(u64, u64, usize)> = needed
        .iter()
        .map(|&idx| {
            let e = &all_entries[idx];
            let start = e.local_header_offset;
            let next_off = offsets
                .partition_point(|&o| o <= start)
                .checked_sub(0)
                .and_then(|p| offsets.get(p).copied())
                .unwrap_or(cd_offset);
            // Upper bound: local header (30) + name + max u16 extra (65535) + compressed payload.
            let max_end = start
                .saturating_add(30)
                .saturating_add(e.name_len as u64)
                .saturating_add(u16::MAX as u64)
                .saturating_add(e.compressed_size);
            let end = next_off.min(max_end).min(cd_offset).max(start);
            (start, end, idx)
        })
        .collect();
    spans.sort_unstable_by_key(|&(start, _, idx)| (start, idx));

    let mut chunks: Vec<ByteRange> = Vec::new();
    for (start, end, idx) in spans {
        if let Some(last) = chunks.last_mut() {
            let gap = start.saturating_sub(last.end);
            let merged_end = last.end.max(end);
            let merged_len = merged_end.saturating_sub(last.start);
            if gap <= merge_gap && merged_len <= max_chunk_size {
                last.end = merged_end;
                last.entry_indices.push(idx);
                continue;
            }
        }
        chunks.push(ByteRange {
            start,
            end,
            entry_indices: vec![idx],
        });
    }
    chunks
}
