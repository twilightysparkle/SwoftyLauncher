//! Steam-style incremental/delta addon updates via HTTP `Range` requests on
//! remote ZIP / ZIP64 `.swoftyaddon` archives.
//!
//! Fetches only the ZIP End-of-Central-Directory (with ZIP64 support for >4 GB
//! archives) and Central Directory, compares each entry's `(size, crc32)`
//! against the currently installed addon on disk, reuses unchanged files
//! locally (via hardlink or copy), and downloads only coalesced byte ranges
//! for new or modified entries. Of a large changed `.erp` that the package
//! holds uncompressed, it downloads only the parts the installed one lacks
//! (see [`parts`]). Any unsupported server, >75% delta, or CRC mismatch
//! transparently falls back to the full `.swoftyaddon` download.

mod parts;
mod zip_remote;

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use flate2::Crc;
use flate2::read::DeflateDecoder;
use ureq::ResponseExt;

use crate::catalog::{DOWNLOAD_LIMIT, Stage, Version, agent_name, body_timeout};
use crate::manifest::MANIFEST_FILE;
use crate::updates::transfer;

use zip_remote::{
    ByteRange, EocdLocate, MAX_CHUNK_SIZE, MERGE_GAP, METHOD_DEFLATE, METHOD_STORED, RemoteEntry, TAIL_SIZE,
    coalesce_ranges, enclosed_path, parse_central_directory, parse_eocd, parse_local_header_data_offset,
    parse_zip64_eocd,
};

/// Archives smaller than 512 KB are downloaded whole in one request.
pub(crate) const MIN_DELTA_ARCHIVE_SIZE: u64 = 512 * 1024;

const READ_BUF: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeltaStats {
    pub downloaded_bytes: u64,
    pub full_bytes: u64,
    pub reused_files: usize,
    pub downloaded_files: usize,
    /// Of the downloaded files, those the installed archive gave parts of.
    pub files_in_parts: usize,
    pub total_files: usize,
    pub range_requests: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DeltaOutcome {
    Applied(DeltaStats),
    Fallback(String),
}

/// Attempts an incremental update of `v` into `dest_dir` by reusing unchanged
/// files from `existing_dir`. Always returns `DeltaOutcome::Fallback` (cleaning
/// up `dest_dir` and restoring UI progress size) instead of failing when the
/// server does not support `Range` or any delta check does not pass.
pub(crate) fn download_delta(
    v: &Version,
    existing_dir: &Path,
    dest_dir: &Path,
    progress: &dyn Fn(Stage),
) -> DeltaOutcome {
    download_delta_with_threshold(v, existing_dir, dest_dir, MIN_DELTA_ARCHIVE_SIZE, progress)
}

pub(crate) fn download_delta_with_threshold(
    v: &Version,
    existing_dir: &Path,
    dest_dir: &Path,
    min_archive_size: u64,
    progress: &dyn Fn(Stage),
) -> DeltaOutcome {
    if !existing_dir.is_dir() {
        return DeltaOutcome::Fallback("no previous version installed".into());
    }
    if v.size < min_archive_size {
        return DeltaOutcome::Fallback("archive is below the delta threshold".into());
    }
    if v.size > DOWNLOAD_LIMIT {
        return DeltaOutcome::Fallback("archive exceeds the download limit".into());
    }

    progress(Stage::Checking);
    let mut announced_delta: Option<u64> = None;
    let outcome = run_delta(v, existing_dir, dest_dir, progress, &mut announced_delta);
    match outcome {
        Ok(stats) => DeltaOutcome::Applied(stats),
        Err(reason) => {
            std::fs::remove_dir_all(dest_dir).ok();
            if let Some(delta_size) = announced_delta {
                // Restore the UI's expected total back to the full archive size.
                progress(Stage::Delta {
                    download: v.size,
                    full: delta_size,
                });
                progress(Stage::Downloading(0));
            }
            DeltaOutcome::Fallback(reason)
        }
    }
}

// At most three 16 MiB chunk buffers per update. Larger entries stream to disk.
const MAX_WORKERS: usize = 3;

fn fetch_chunks(
    chunks: &[ByteRange],
    fetch: impl Fn(&ByteRange, &dyn Fn(Stage)) -> Result<(u64, usize), String> + Sync,
    stop: &AtomicBool,
    downloaded: &mut u64,
    progress: &dyn Fn(Stage),
) -> Result<usize, String> {
    use std::sync::{Mutex, mpsc::sync_channel};

    let pending = Mutex::new(chunks.iter());
    let (tx, rx) = sync_channel(32);
    std::thread::scope(|scope| {
        for _ in 0..chunks.len().min(MAX_WORKERS) {
            let tx = tx.clone();
            let (fetch, pending) = (&fetch, &pending);
            scope.spawn(move || {
                loop {
                    let Some(chunk) = pending.lock().unwrap().next() else {
                        break;
                    };
                    let last = std::cell::Cell::new(0);
                    let report = |stage| {
                        if let Stage::Downloading(n) = stage
                            && n - last.get() >= READ_BUF as u64
                        {
                            let _ = tx.send(Ok((n - last.replace(n), 0)));
                        }
                    };
                    match fetch(chunk, &report) {
                        Ok((bytes, count)) => {
                            let _ = tx.send(Ok((bytes - last.get(), count)));
                        }
                        Err(err) => {
                            *pending.lock().unwrap() = [].iter();
                            // Sent first, so the caller reports this error and not a stopped worker's.
                            let _ = tx.send(Err(err));
                            stop.store(true, Ordering::Release);
                            break;
                        }
                    }
                }
            });
        }
        drop(tx);
        // The caller's progress callback can hold UI state and need not be Sync.
        let mut requests = 0;
        for message in rx {
            let (delta, count) = message?;
            requests += count;
            if delta > 0 {
                *downloaded += delta;
                progress(Stage::Downloading(*downloaded));
            }
        }
        Ok(requests)
    })
}

fn run_delta(
    v: &Version,
    existing_dir: &Path,
    dest_dir: &Path,
    progress: &dyn Fn(Stage),
    announced_delta: &mut Option<u64>,
) -> std::result::Result<DeltaStats, String> {
    let mut range_requests = 0usize;
    let mut metadata_bytes = 0u64;

    // 1. Fetch tail (up to 65,557 bytes) and capture final redirected CDN URL.
    let tail_len = v.size.min(TAIL_SIZE);
    let tail_start = v.size - tail_len;
    let (tail, resolved_url) = fetch_range_bytes(&v.url, tail_start, v.size, v.size)?;
    range_requests += 1;
    metadata_bytes += tail.len() as u64;

    // 2. Parse EOCD (and ZIP64 locator + ZIP64 EOCD record if present).
    let cd_loc = match parse_eocd(&tail, tail_start, v.size)? {
        EocdLocate::Ready(loc) => loc,
        EocdLocate::NeedZip64Eocd { offset } => {
            let (rec, _) = fetch_range_bytes(&resolved_url, offset, offset + 56, v.size)?;
            range_requests += 1;
            metadata_bytes += rec.len() as u64;
            parse_zip64_eocd(&rec, v.size)?
        }
    };

    // 3. Fetch Central Directory (reusing tail buffer if it already contains the CD).
    let cd_bytes: Vec<u8> = if cd_loc.cd_offset >= tail_start && cd_loc.cd_offset + cd_loc.cd_size <= v.size {
        let start = (cd_loc.cd_offset - tail_start) as usize;
        let end = start + cd_loc.cd_size as usize;
        tail[start..end].to_vec()
    } else {
        let (cd, _) = fetch_range_bytes(
            &resolved_url,
            cd_loc.cd_offset,
            cd_loc.cd_offset + cd_loc.cd_size,
            v.size,
        )?;
        range_requests += 1;
        metadata_bytes += cd.len() as u64;
        cd
    };

    let entries = parse_central_directory(&cd_bytes, cd_loc.entries_total)?;
    if entries.is_empty() {
        return Err("archive has no entries".into());
    }

    // 4. Validate all entry paths and detect optional single top-level wrapper folder.
    let mut safe_paths: Vec<Option<PathBuf>> = Vec::with_capacity(entries.len());
    for entry in &entries {
        if entry.is_dir {
            // Directory entries may normalize to empty (e.g. "./"); validate non-empty ones.
            let p = enclosed_path(&entry.name);
            if p.is_none() && !entry.name.trim_matches(['/', '\\', '.']).is_empty() {
                return Err(format!("unsafe directory path in archive: {}", entry.name));
            }
            safe_paths.push(p);
        } else {
            let Some(p) = enclosed_path(&entry.name) else {
                return Err(format!("unsafe file path in archive: {}", entry.name));
            };
            safe_paths.push(Some(p));
        }
    }

    let wrapper = detect_wrapper_prefix(&entries)?;

    // Reject duplicate file paths (case-insensitive / normalized) to avoid ambiguity.
    let mut seen_keys = BTreeSet::new();
    for (entry, path) in entries.iter().zip(&safe_paths) {
        if entry.is_dir {
            continue;
        }
        let Some(p) = path else { continue };
        let key = p.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
        if !seen_keys.insert(key) {
            return Err(format!("archive contains duplicate entry path: {}", entry.name));
        }
    }

    // 5. Compare entries against existing installed addon on disk.
    let existing_index = crate::addons::files::read_index(existing_dir);
    let mut reuse: Vec<(usize, PathBuf, PathBuf)> = Vec::new();
    let mut needed: Vec<usize> = Vec::new();
    let mut total_files = 0usize;

    for (idx, entry) in entries.iter().enumerate() {
        if entry.is_dir {
            continue;
        }
        let Some(rel) = safe_paths[idx].as_ref() else {
            continue;
        };
        total_files += 1;

        let installed_rel = strip_wrapper(rel, wrapper.as_deref());
        let existing_path = existing_dir.join(&installed_rel);
        if can_reuse(&existing_path, &installed_rel, entry, existing_index.as_ref()) {
            reuse.push((idx, existing_path, rel.clone()));
        } else {
            if entry.method != METHOD_STORED && entry.method != METHOD_DEFLATE {
                return Err(format!(
                    "unsupported compression method {} for {}",
                    entry.method, entry.name
                ));
            }
            needed.push(idx);
        }
    }

    // Of a large changed archive, only the parts the installed one lacks. One that can't be split stays in `needed`.
    let mut split: Vec<parts::Parts> = Vec::new();
    needed.retain(|&idx| {
        let entry = &entries[idx];
        if !parts::may_split(entry) {
            return true;
        }
        let rel = safe_paths[idx].as_ref().expect("file entry has path");
        let installed = existing_dir.join(strip_wrapper(rel, wrapper.as_deref()));
        let side = dest_dir.with_extension(format!("{idx}.parts"));
        let plan = parts::Parts::plan(idx, entry, &installed, side, &mut |range| {
            let end = range.end.min(cd_loc.cd_offset);
            let (bytes, _) = fetch_range_bytes(&resolved_url, range.start, end, v.size)?;
            range_requests += 1;
            metadata_bytes += bytes.len() as u64;
            Ok(bytes)
        });
        plan.map(|p| split.push(p)).is_none()
    });

    if reuse.is_empty() && split.is_empty() {
        return Err("no unchanged files to reuse".into());
    }

    // 6. Plan coalesced HTTP Range requests and check the 75% threshold.
    let chunks = coalesce_ranges(&entries, cd_loc.cd_offset, &needed, MERGE_GAP, MAX_CHUNK_SIZE);
    let part_ranges: Vec<ByteRange> = split.iter().flat_map(parts::Parts::ranges).collect();
    let chunks_bytes: u64 = chunks.iter().chain(&part_ranges).map(ByteRange::len).sum();
    let mut planned_download = metadata_bytes.saturating_add(chunks_bytes);

    if planned_download.saturating_mul(4) > v.size.saturating_mul(3) {
        return Err(format!(
            "delta download ({planned_download} bytes) exceeds 75% of full archive ({} bytes)",
            v.size
        ));
    }

    // Announce the reduced delta download size to the progress tracker.
    *announced_delta = Some(planned_download);
    progress(Stage::Delta {
        download: planned_download,
        full: v.size,
    });
    let mut downloaded_so_far = metadata_bytes;
    progress(Stage::Downloading(downloaded_so_far));

    // 7. Prepare staging directory and create directory entries + reused files.
    if dest_dir.exists() {
        std::fs::remove_dir_all(dest_dir).map_err(|e| format!("could not clean delta staging dir: {e}"))?;
    }
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("could not create delta staging dir: {e}"))?;

    for (entry, path) in entries.iter().zip(&safe_paths) {
        if entry.is_dir
            && let Some(rel) = path
        {
            let dir = dest_dir.join(rel);
            std::fs::create_dir_all(&dir)
                .map_err(|e| format!("could not create dir {}: {e}", dir.display()))?;
        }
    }

    for (_, src, rel) in &reuse {
        let dst = dest_dir.join(rel);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("could not create parent dir {}: {e}", parent.display()))?;
        }
        link_or_copy(src, &dst)?;
    }

    // Each validated entry belongs to just one chunk. Join all writers
    // before fallback can clean the staging directory.
    let stop = AtomicBool::new(false);
    let fetch = |chunk: &ByteRange, progress: &dyn Fn(Stage)| {
        let mut downloaded = 0;
        let mut range_requests = 0;
        if chunk.entry_indices.len() == 1 && chunk.len() > MAX_CHUNK_SIZE {
            let idx = chunk.entry_indices[0];
            let entry = &entries[idx];
            let rel = safe_paths[idx].as_ref().expect("file entry has path");
            let dst = dest_dir.join(rel);
            range_requests += 1;
            stream_single_entry(
                &resolved_url,
                chunk,
                entry,
                v.size,
                &dst,
                &stop,
                &mut downloaded,
                progress,
            )?;
        } else {
            let buf = fetch_range_streaming(
                &resolved_url,
                chunk.start,
                chunk.end,
                v.size,
                &mut range_requests,
                &mut downloaded,
                progress,
            )?;
            for &idx in &chunk.entry_indices {
                let entry = &entries[idx];
                let rel = safe_paths[idx].as_ref().expect("file entry has path");
                let dst = dest_dir.join(rel);
                extract_from_chunk(
                    &resolved_url,
                    chunk.start,
                    &buf,
                    entry,
                    v.size,
                    &dst,
                    &mut range_requests,
                    &mut downloaded,
                    progress,
                )?;
            }
        }
        Ok((downloaded, range_requests))
    };
    range_requests += fetch_chunks(&chunks, fetch, &stop, &mut downloaded_so_far, progress)?;

    // 8. Fetch the missing parts of the split archives, and put each together.
    range_requests += fetch_parts(
        &split,
        &part_ranges,
        &resolved_url,
        v.size,
        &stop,
        &mut downloaded_so_far,
        progress,
    )?;
    for archive in &mut split {
        let entry = &entries[archive.entry];
        let dst = dest_dir.join(safe_paths[archive.entry].as_ref().expect("file entry has path"));
        if archive.write(&dst, entry.crc32)? {
            continue;
        }
        // A piece named as the installed one holds other bytes. Most often that is a small one.
        let mut announce = |more: &[ByteRange]| {
            let full = planned_download;
            planned_download += more.iter().map(ByteRange::len).sum::<u64>();
            *announced_delta = Some(planned_download);
            progress(Stage::Delta {
                download: planned_download,
                full,
            });
        };
        if let Some(again) = archive.doubted() {
            announce(&again);
            range_requests += fetch_parts(
                std::slice::from_ref(archive),
                &again,
                &resolved_url,
                v.size,
                &stop,
                &mut downloaded_so_far,
                progress,
            )?;
            if archive.write(&dst, entry.crc32)? {
                continue;
            }
        }
        let whole = coalesce_ranges(
            &entries,
            cd_loc.cd_offset,
            &[archive.entry],
            MERGE_GAP,
            MAX_CHUNK_SIZE,
        );
        announce(&whole);
        range_requests += fetch_chunks(&whole, fetch, &stop, &mut downloaded_so_far, progress)?;
    }

    progress(Stage::Downloading(downloaded_so_far));

    Ok(DeltaStats {
        downloaded_bytes: downloaded_so_far,
        full_bytes: v.size,
        reused_files: reuse.len(),
        downloaded_files: needed.len() + split.len(),
        files_in_parts: split.len(),
        total_files,
        range_requests,
    })
}

/// Downloads `ranges` of the archives in `split`; how many requests that took.
fn fetch_parts(
    split: &[parts::Parts],
    ranges: &[ByteRange],
    url: &str,
    total: u64,
    stop: &AtomicBool,
    downloaded: &mut u64,
    progress: &dyn Fn(Stage),
) -> Result<usize, String> {
    let fetch = |range: &ByteRange, progress: &dyn Fn(Stage)| {
        let (mut bytes, mut requests) = (0, 0);
        let got = fetch_range_streaming(
            url,
            range.start,
            range.end,
            total,
            &mut requests,
            &mut bytes,
            progress,
        )?;
        let archive = split
            .iter()
            .find(|p| range.entry_indices == [p.entry])
            .ok_or("a part of no archive")?;
        archive.keep(range, &got)?;
        Ok((bytes, requests))
    };
    fetch_chunks(ranges, fetch, stop, downloaded, progress)
}

fn detect_wrapper_prefix(entries: &[RemoteEntry]) -> std::result::Result<Option<String>, String> {
    let mut root_manifest = false;
    let mut nested_dirs: Vec<String> = Vec::new();
    for e in entries {
        if e.is_dir {
            continue;
        }
        let norm = e.name.replace('\\', "/");
        if norm == MANIFEST_FILE {
            root_manifest = true;
        } else if let Some(dir) = norm.strip_suffix(MANIFEST_FILE).and_then(|d| d.strip_suffix('/'))
            && !dir.is_empty()
            && !dir.contains('/')
        {
            nested_dirs.push(dir.to_owned());
        }
    }
    if root_manifest {
        return Ok(None);
    }
    match nested_dirs.as_slice() {
        [one] => Ok(Some(one.clone())),
        _ => Err(format!("archive does not have a single {MANIFEST_FILE}")),
    }
}

fn strip_wrapper(rel: &Path, wrapper: Option<&str>) -> PathBuf {
    match wrapper {
        Some(dir) => rel
            .strip_prefix(dir)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| rel.to_path_buf()),
        None => rel.to_path_buf(),
    }
}

fn can_reuse(
    existing_path: &Path,
    installed_rel: &Path,
    entry: &RemoteEntry,
    index: Option<&crate::addons::files::Index>,
) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(existing_path) else {
        return false;
    };
    if !meta.is_file() || meta.len() != entry.uncompressed_size {
        return false;
    }
    // Fast negative check via .swofty-files.json: if the file hasn't been modified
    // since install and its recorded CRC-32 differs, skip reading it from disk.
    if let Some(index) = index {
        let key = installed_rel.to_string_lossy().replace('\\', "/");
        if let Some(listed) = index.files.get(&key)
            && listed.modified != 0
            && listed.size == meta.len()
            && file_modified_nanos(&meta) == listed.modified
            && listed.crc32 != entry.crc32
        {
            return false;
        }
    }
    // Always verify actual on-disk CRC-32 before reusing so local corruption is
    // automatically healed by re-downloading the affected entry.
    file_crc32(existing_path).is_ok_and(|(size, crc)| size == entry.uncompressed_size && crc == entry.crc32)
}

fn file_modified_nanos(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX))
}

fn file_crc32(path: &Path) -> std::io::Result<(u64, u32)> {
    let mut f = File::open(path)?;
    let mut crc = Crc::new();
    let mut buf = vec![0u8; READ_BUF];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        crc.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, crc.sum()))
}

pub(crate) fn link_or_copy(src: &Path, dst: &Path) -> std::result::Result<(), String> {
    if std::fs::hard_link(src, dst).is_ok() {
        return Ok(());
    }
    std::fs::copy(src, dst)
        .map(|_| ())
        .map_err(|e| format!("could not copy unchanged file {}: {e}", dst.display()))
}

fn open_range(
    url: &str,
    start: u64,
    end_exclusive: u64,
    expected_total: u64,
    timeout: Duration,
) -> std::result::Result<(ureq::Body, String), String> {
    if end_exclusive <= start {
        return Err("empty byte range requested".into());
    }
    let end_inclusive = end_exclusive - 1;
    let range_hdr = format!("bytes={start}-{end_inclusive}");
    let request = || {
        static CLIENT: std::sync::LazyLock<ureq::Agent> =
            std::sync::LazyLock::new(ureq::Agent::new_with_defaults);
        CLIENT
            .get(url)
            .header("User-Agent", agent_name())
            .header("Accept-Encoding", "identity")
            .header("Range", &range_hdr)
            .config()
            .timeout_resolve(Some(Duration::from_secs(15)))
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_send_request(Some(Duration::from_secs(30)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .timeout_recv_body(Some(timeout))
            .http_status_as_error(false)
            .build()
            .call()
    };
    let (result, _) = transfer::send(request);
    let response = result.map_err(|e| format!("range request failed: {e}"))?;
    let status = response.status().as_u16();
    if status != 206 {
        return Err(format!(
            "server returned HTTP {status} instead of 206 Partial Content"
        ));
    }
    let content_range = response
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok());
    if !matches_content_range(content_range, start, end_inclusive, expected_total) {
        return Err(format!(
            "unexpected Content-Range {:?} for bytes {start}-{end_inclusive}/{expected_total}",
            content_range
        ));
    }
    let final_url = response.get_uri().to_string();
    Ok((response.into_body(), final_url))
}

pub(crate) fn matches_content_range(
    header: Option<&str>,
    start: u64,
    end_inclusive: u64,
    expected_total: u64,
) -> bool {
    let Some(raw) = header else {
        return false;
    };
    let Some((span, total)) = raw.trim().strip_prefix("bytes ").and_then(|s| s.split_once('/')) else {
        return false;
    };
    let Some((first, last)) = span.split_once('-') else {
        return false;
    };
    let (Ok(first), Ok(last)) = (first.trim().parse::<u64>(), last.trim().parse::<u64>()) else {
        return false;
    };
    let total_ok = total.trim().parse::<u64>().ok() == Some(expected_total);
    first == start && last == end_inclusive && total_ok
}

fn fetch_range_bytes(
    url: &str,
    start: u64,
    end_exclusive: u64,
    expected_total: u64,
) -> std::result::Result<(Vec<u8>, String), String> {
    let expected_len = (end_exclusive - start) as usize;
    let (mut body, final_url) = open_range(
        url,
        start,
        end_exclusive,
        expected_total,
        body_timeout(end_exclusive - start),
    )?;
    let mut out = Vec::with_capacity(expected_len);
    body.with_config()
        .limit(expected_len as u64)
        .reader()
        .read_to_end(&mut out)
        .map_err(|e| format!("failed reading range body: {e}"))?;
    if out.len() != expected_len {
        return Err(format!(
            "short range read: got {} bytes, expected {expected_len}",
            out.len()
        ));
    }
    Ok((out, final_url))
}

fn fetch_range_streaming(
    url: &str,
    start: u64,
    end_exclusive: u64,
    expected_total: u64,
    requests: &mut usize,
    downloaded: &mut u64,
    progress: &dyn Fn(Stage),
) -> std::result::Result<Vec<u8>, String> {
    let expected_len = (end_exclusive - start) as usize;
    let mut out = Vec::with_capacity(expected_len);
    let mut buf = vec![0u8; READ_BUF];
    // A single slow connection can keep an otherwise finished update waiting.
    // Give the first buffered range a short budget, then allow the normal
    // download timeout for its missing suffix on slower connections.
    for timeout in [Duration::from_secs(20), body_timeout(expected_len as u64)] {
        let from = start + out.len() as u64;
        *requests += 1;
        let (mut body, _) = open_range(url, from, end_exclusive, expected_total, timeout)?;
        let mut reader = body.with_config().limit(end_exclusive - from).reader();
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    out.extend_from_slice(&buf[..n]);
                    *downloaded += n as u64;
                    progress(Stage::Downloading(*downloaded));
                }
                Err(e) if transfer::broken(&e) && out.len() < expected_len => break,
                Err(e) => return Err(format!("failed reading range chunk: {e}")),
            }
        }
        if out.len() == expected_len {
            return Ok(out);
        }
    }
    Err(format!(
        "short range chunk: got {} bytes, expected {expected_len}",
        out.len()
    ))
}

#[allow(clippy::too_many_arguments)]
fn extract_from_chunk(
    url: &str,
    chunk_start: u64,
    buf: &[u8],
    entry: &RemoteEntry,
    expected_total: u64,
    dst: &Path,
    range_requests: &mut usize,
    downloaded: &mut u64,
    progress: &dyn Fn(Stage),
) -> std::result::Result<(), String> {
    let rel_off = (entry.local_header_offset - chunk_start) as usize;
    if rel_off + 30 > buf.len() {
        return Err(format!(
            "local file header for {} falls outside fetched chunk",
            entry.name
        ));
    }
    let data_offset = parse_local_header_data_offset(&buf[rel_off..rel_off + 30], entry.local_header_offset)?;
    let data_end = data_offset
        .checked_add(entry.compressed_size)
        .ok_or_else(|| format!("entry {} payload offset overflow", entry.name))?;
    let chunk_end = chunk_start + buf.len() as u64;
    if data_offset >= chunk_start && data_end <= chunk_end {
        let s = (data_offset - chunk_start) as usize;
        let e = (data_end - chunk_start) as usize;
        decompress_and_verify(&buf[s..e], entry, dst)
    } else {
        // Rare fallback if a local extra field pushed the payload past our chunk bound.
        let payload = fetch_range_streaming(
            url,
            data_offset,
            data_end,
            expected_total,
            range_requests,
            downloaded,
            progress,
        )?;
        decompress_and_verify(&payload[..], entry, dst)
    }
}

/// Streams a single large entry (> `MAX_CHUNK_SIZE`) directly from the HTTP
/// response body to disk without buffering the whole entry in memory. Gives up
/// once `stop` is set: another range failed, and the full download follows.
#[allow(clippy::too_many_arguments)]
fn stream_single_entry(
    url: &str,
    chunk: &ByteRange,
    entry: &RemoteEntry,
    expected_total: u64,
    dst: &Path,
    stop: &AtomicBool,
    downloaded: &mut u64,
    progress: &dyn Fn(Stage),
) -> std::result::Result<(), String> {
    let (mut body, _) = open_range(
        url,
        chunk.start,
        chunk.end,
        expected_total,
        body_timeout(chunk.len()),
    )?;
    let mut reader = ProgressReader {
        inner: body.with_config().limit(chunk.len()).reader(),
        stop,
        downloaded,
        progress,
    };

    let mut header = [0u8; 30];
    reader
        .read_exact(&mut header)
        .map_err(|e| format!("failed reading local header for {}: {e}", entry.name))?;
    let data_offset = parse_local_header_data_offset(&header, entry.local_header_offset)?;
    let skip = data_offset
        .checked_sub(entry.local_header_offset + 30)
        .ok_or_else(|| format!("invalid local header length for {}", entry.name))?;
    if skip > 0 {
        std::io::copy(&mut reader.by_ref().take(skip), &mut std::io::sink())
            .map_err(|e| format!("failed skipping local header extras for {}: {e}", entry.name))?;
    }
    let payload = reader.take(entry.compressed_size);
    decompress_and_verify(payload, entry, dst)
}

struct ProgressReader<'a, R> {
    inner: R,
    stop: &'a AtomicBool,
    downloaded: &'a mut u64,
    progress: &'a dyn Fn(Stage),
}

impl<R: Read> Read for ProgressReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.stop.load(Ordering::Acquire) {
            return Err(std::io::Error::other("another range of the update failed"));
        }
        let n = self.inner.read(buf)?;
        if n > 0 {
            *self.downloaded += n as u64;
            (self.progress)(Stage::Downloading(*self.downloaded));
        }
        Ok(n)
    }
}

fn decompress_and_verify(
    compressed: impl Read,
    entry: &RemoteEntry,
    dst: &Path,
) -> std::result::Result<(), String> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create dir {}: {e}", parent.display()))?;
    }
    let mut out = File::create(dst).map_err(|e| format!("could not create {}: {e}", dst.display()))?;
    let mut crc = Crc::new();
    let written = match entry.method {
        METHOD_STORED => {
            if entry.compressed_size != entry.uncompressed_size {
                return Err(format!(
                    "{}: stored entry size mismatch ({} vs {})",
                    entry.name, entry.compressed_size, entry.uncompressed_size
                ));
            }
            copy_with_crc(
                compressed,
                &mut out,
                &mut crc,
                entry.uncompressed_size,
                &entry.name,
            )?
        }
        METHOD_DEFLATE => {
            let decoder = DeflateDecoder::new(compressed);
            copy_with_crc(decoder, &mut out, &mut crc, entry.uncompressed_size, &entry.name)?
        }
        m => return Err(format!("{}: unsupported compression method {m}", entry.name)),
    };
    if written != entry.uncompressed_size {
        return Err(format!(
            "{}: unpacked {written} bytes, expected {}",
            entry.name, entry.uncompressed_size
        ));
    }
    if crc.sum() != entry.crc32 {
        return Err(format!(
            "{}: CRC-32 mismatch (got {:08x}, expected {:08x})",
            entry.name,
            crc.sum(),
            entry.crc32
        ));
    }
    out.flush()
        .map_err(|e| format!("failed flushing {}: {e}", dst.display()))?;
    Ok(())
}

fn copy_with_crc(
    mut reader: impl Read,
    out: &mut File,
    crc: &mut Crc,
    limit: u64,
    name: &str,
) -> std::result::Result<u64, String> {
    let mut buf = vec![0u8; READ_BUF];
    let mut total = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("{name}: decompression failed: {e}"))?;
        if n == 0 {
            break;
        }
        total = total
            .checked_add(n as u64)
            .ok_or_else(|| format!("{name}: uncompressed size overflow"))?;
        if total > limit {
            return Err(format!(
                "{name}: decompressed data exceeded declared size ({limit} bytes)"
            ));
        }
        crc.update(&buf[..n]);
        out.write_all(&buf[..n])
            .map_err(|e| format!("{name}: write failed: {e}"))?;
    }
    Ok(total)
}
