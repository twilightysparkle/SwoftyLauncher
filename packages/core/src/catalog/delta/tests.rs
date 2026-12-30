use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

use super::zip_remote::*;
use super::*;
use crate::catalog::requires::{self, Event};
use crate::catalog::{Addon, Stage, Version};
use crate::store::Store;

fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("swofty-delta-{name}-{}-{n}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn manifest_json(id: &str, version: &str) -> Vec<u8> {
    serde_json::json!({
        "schema_version": 1,
        "id": id,
        "name": format!("Test {id}"),
        "version": version,
        "author": "tester",
        "compat": { "game": "f1_25" }
    })
    .to_string()
    .into_bytes()
}

fn build_zip(files: &[(&str, &[u8], CompressionMethod, bool)]) -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut cursor);
        for (name, data, method, large) in files {
            let opts = SimpleFileOptions::default()
                .compression_method(*method)
                .large_file(*large);
            zw.start_file(*name, opts).unwrap();
            zw.write_all(data).unwrap();
        }
        zw.finish().unwrap();
    }
    cursor.into_inner()
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Deterministic incompressible-ish pseudo-random bytes so compressed size stays realistic.
fn pseudo_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed ^ 0x9e37_79b9_7f4a_7c15;
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push((x & 0xff) as u8);
    }
    out
}

#[derive(Clone)]
struct ServerStats {
    interrupt: Arc<std::sync::atomic::AtomicBool>,
    active: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    bytes_sent: Arc<AtomicU64>,
    requests: Arc<AtomicUsize>,
    redirect_hits: Arc<AtomicUsize>,
    range_headers: Arc<Mutex<Vec<Option<String>>>>,
}

impl ServerStats {
    fn new() -> Self {
        Self {
            interrupt: Arc::default(),
            active: Arc::default(),
            peak: Arc::default(),
            bytes_sent: Arc::new(AtomicU64::new(0)),
            requests: Arc::new(AtomicUsize::new(0)),
            redirect_hits: Arc::new(AtomicUsize::new(0)),
            range_headers: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

fn spawn_range_server(data: Vec<u8>, support_range: bool, with_redirect: bool) -> (String, ServerStats) {
    range_server(data, support_range, with_redirect, Duration::ZERO)
}

fn range_server(
    data: Vec<u8>,
    support_range: bool,
    with_redirect: bool,
    delay: Duration,
) -> (String, ServerStats) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let stats = ServerStats::new();
    let st = stats.clone();
    let payload = Arc::new(data);

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let payload = payload.clone();
            let st = st.clone();
            std::thread::spawn(move || {
                let mut stream = stream;
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                if reader.read_line(&mut req_line).is_err() || req_line.is_empty() {
                    return;
                }
                let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let mut range_hdr: Option<String> = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("range")
                    {
                        range_hdr = Some(v.trim().to_owned());
                    }
                }

                if with_redirect && path == "/download" {
                    st.redirect_hits.fetch_add(1, Ordering::Relaxed);
                    let resp = format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{addr}/cdn/addon.swoftyaddon\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return;
                }

                st.requests.fetch_add(1, Ordering::Relaxed);
                st.range_headers.lock().unwrap().push(range_hdr.clone());

                let total = payload.len();
                if support_range && let Some(r) = range_hdr.as_deref().and_then(|s| s.strip_prefix("bytes="))
                {
                    let (a, b) = r.split_once('-').unwrap();
                    let start: usize = a.parse().unwrap();
                    let end: usize = if b.is_empty() {
                        total - 1
                    } else {
                        b.parse::<usize>().unwrap().min(total - 1)
                    };
                    let active = st.active.fetch_add(1, Ordering::SeqCst) + 1;
                    st.peak.fetch_max(active, Ordering::SeqCst);
                    std::thread::sleep(delay);
                    st.active.fetch_sub(1, Ordering::SeqCst);
                    let slice = &payload[start..=end];
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        slice.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    if st.interrupt.swap(false, Ordering::Relaxed) {
                        stream.write_all(&slice[..slice.len() / 2]).unwrap();
                        return;
                    }
                    let _ = stream.write_all(slice);
                    st.bytes_sent.fetch_add(slice.len() as u64, Ordering::Relaxed);
                } else {
                    let head =
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n");
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&payload);
                    st.bytes_sent.fetch_add(total as u64, Ordering::Relaxed);
                }
            });
        }
    });

    let url = if with_redirect {
        format!("http://{addr}/download")
    } else {
        format!("http://{addr}/cdn/addon.swoftyaddon")
    };
    (url, stats)
}

#[test]
fn parses_synthetic_zip64_over_4gb_eocd_and_cd() {
    // Simulate a 5.48 GB archive where CD and entry offsets are > 4 GB.
    let total_size: u64 = 5_477_765_629;
    let entry_lhoff: u64 = 4_500_000_123;
    let entry_usize: u64 = 5_000_000_000;
    let entry_csize: u64 = 4_200_000_000;
    let name = b"cars/big_1990.erp";

    // Build ZIP64 extra field (header_id = 0x0001, 24 bytes: usize + csize + lhoff).
    let mut extra = Vec::new();
    extra.extend_from_slice(&0x0001u16.to_le_bytes());
    extra.extend_from_slice(&24u16.to_le_bytes());
    extra.extend_from_slice(&entry_usize.to_le_bytes());
    extra.extend_from_slice(&entry_csize.to_le_bytes());
    extra.extend_from_slice(&entry_lhoff.to_le_bytes());

    // Build Central Directory entry.
    let mut cd = Vec::new();
    cd.extend_from_slice(&CD_ENTRY_SIG);
    cd.extend_from_slice(&45u16.to_le_bytes()); // version made by
    cd.extend_from_slice(&45u16.to_le_bytes()); // version needed
    cd.extend_from_slice(&0u16.to_le_bytes()); // flags
    cd.extend_from_slice(&METHOD_DEFLATE.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes()); // mtime
    cd.extend_from_slice(&0u16.to_le_bytes()); // mdate
    cd.extend_from_slice(&0x1234_5678u32.to_le_bytes()); // crc32
    cd.extend_from_slice(&u32::MAX.to_le_bytes()); // csize -> zip64
    cd.extend_from_slice(&u32::MAX.to_le_bytes()); // usize -> zip64
    cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
    cd.extend_from_slice(&(extra.len() as u16).to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes()); // comment len
    cd.extend_from_slice(&0u16.to_le_bytes()); // disk start
    cd.extend_from_slice(&0u16.to_le_bytes()); // internal attr
    cd.extend_from_slice(&0u32.to_le_bytes()); // external attr
    cd.extend_from_slice(&u32::MAX.to_le_bytes()); // lhoff -> zip64
    cd.extend_from_slice(name);
    cd.extend_from_slice(&extra);

    let cd_size = cd.len() as u64;
    let z64_eocd_size = 56u64;
    let z64_loc_size = 20u64;
    let eocd_size = 22u64;
    let z64_eocd_offset = total_size - eocd_size - z64_loc_size - z64_eocd_size;
    let cd_offset = z64_eocd_offset - cd_size;

    // Build tail containing ZIP64 EOCD + ZIP64 Locator + standard EOCD.
    let mut tail = Vec::new();
    // ZIP64 EOCD (56 bytes)
    tail.extend_from_slice(&ZIP64_EOCD_SIG);
    tail.extend_from_slice(&44u64.to_le_bytes()); // size of remaining record
    tail.extend_from_slice(&45u16.to_le_bytes());
    tail.extend_from_slice(&45u16.to_le_bytes());
    tail.extend_from_slice(&0u32.to_le_bytes()); // disk
    tail.extend_from_slice(&0u32.to_le_bytes()); // cd disk
    tail.extend_from_slice(&1u64.to_le_bytes()); // entries on disk
    tail.extend_from_slice(&1u64.to_le_bytes()); // entries total
    tail.extend_from_slice(&cd_size.to_le_bytes());
    tail.extend_from_slice(&cd_offset.to_le_bytes());
    // ZIP64 Locator (20 bytes)
    tail.extend_from_slice(&ZIP64_LOCATOR_SIG);
    tail.extend_from_slice(&0u32.to_le_bytes());
    tail.extend_from_slice(&z64_eocd_offset.to_le_bytes());
    tail.extend_from_slice(&1u32.to_le_bytes());
    // Standard EOCD (22 bytes) with 0xFFFFFFFF sentinels
    tail.extend_from_slice(&EOCD_SIG);
    tail.extend_from_slice(&0u16.to_le_bytes());
    tail.extend_from_slice(&0u16.to_le_bytes());
    tail.extend_from_slice(&1u16.to_le_bytes());
    tail.extend_from_slice(&1u16.to_le_bytes());
    tail.extend_from_slice(&(cd_size as u32).to_le_bytes());
    tail.extend_from_slice(&u32::MAX.to_le_bytes());
    tail.extend_from_slice(&0u16.to_le_bytes());

    let tail_start = total_size - tail.len() as u64;
    let located = parse_eocd(&tail, tail_start, total_size).unwrap();
    assert_eq!(
        located,
        EocdLocate::Ready(CentralDirLocation {
            cd_offset,
            cd_size,
            entries_total: 1,
        })
    );

    let entries = parse_central_directory(&cd, 1).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "cars/big_1990.erp");
    assert_eq!(entries[0].crc32, 0x1234_5678);
    assert_eq!(entries[0].uncompressed_size, entry_usize);
    assert_eq!(entries[0].compressed_size, entry_csize);
    assert_eq!(entries[0].local_header_offset, entry_lhoff);
}

#[test]
fn parses_real_zipwriter_zip64_entries() {
    let zip_bytes = build_zip(&[
        (
            "swofty.json",
            &manifest_json("t.z64", "1.0.0"),
            CompressionMethod::Deflated,
            true,
        ),
        (
            "data/a.bin",
            &pseudo_bytes(1, 32 * 1024),
            CompressionMethod::Stored,
            true,
        ),
    ]);
    let total = zip_bytes.len() as u64;
    let EocdLocate::Ready(loc) = parse_eocd(&zip_bytes, 0, total).unwrap() else {
        panic!("expected Ready");
    };
    let cd = &zip_bytes[loc.cd_offset as usize..(loc.cd_offset + loc.cd_size) as usize];
    let entries = parse_central_directory(cd, loc.entries_total).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].name, "swofty.json");
    assert_eq!(entries[1].name, "data/a.bin");
    assert_eq!(entries[1].uncompressed_size, 32 * 1024);
}

#[test]
fn coalesces_nearby_ranges_and_splits_distant_or_oversized_ones() {
    let entries = vec![
        RemoteEntry {
            name: "a".into(),
            is_dir: false,
            method: METHOD_DEFLATE,
            crc32: 1,
            compressed_size: 1_000,
            uncompressed_size: 2_000,
            local_header_offset: 0,
            name_len: 1,
        },
        RemoteEntry {
            name: "b".into(),
            is_dir: false,
            method: METHOD_DEFLATE,
            crc32: 2,
            compressed_size: 1_000,
            uncompressed_size: 2_000,
            local_header_offset: 50_000, // within 128 KB gap of entry 0
            name_len: 1,
        },
        RemoteEntry {
            name: "c".into(),
            is_dir: false,
            method: METHOD_DEFLATE,
            crc32: 3,
            compressed_size: 1_000,
            uncompressed_size: 2_000,
            local_header_offset: 500_000, // > 128 KB gap from entry 1
            name_len: 1,
        },
        RemoteEntry {
            name: "d".into(),
            is_dir: false,
            method: METHOD_DEFLATE,
            crc32: 4,
            compressed_size: 20 * 1024 * 1024, // > 16 MB max chunk
            uncompressed_size: 20 * 1024 * 1024,
            local_header_offset: 502_000,
            name_len: 1,
        },
    ];
    let cd_offset = 502_000 + 20 * 1024 * 1024 + 100;
    let ranges = coalesce_ranges(&entries, cd_offset, &[0, 1, 2, 3], MERGE_GAP, MAX_CHUNK_SIZE);
    // Entries 0 and 1 merge into one range; entry 2 is separate; entry 3 exceeds max chunk so separate.
    assert_eq!(ranges.len(), 3);
    assert_eq!(ranges[0].entry_indices, vec![0, 1]);
    assert_eq!(ranges[0].start, 0);
    assert_eq!(ranges[1].entry_indices, vec![2]);
    assert_eq!(ranges[2].entry_indices, vec![3]);
}

#[test]
fn e2e_multi_mb_incremental_update_reuses_unchanged_handles_add_modify_delete_and_redirects() {
    let root = scratch("e2e");
    let store = Store::new(root.clone());

    // Build a realistic ~2 MB v1 addon with 8 big unchanged files + 1 modified + 1 deleted.
    let unchanged: Vec<(String, Vec<u8>)> = (0..8)
        .map(|i| {
            let mut bytes = pseudo_bytes(100 + i, 256 * 1024);
            bytes[..4].copy_from_slice(b"ERPK");
            (format!("assets/track_{i}.erp"), bytes)
        })
        .collect();
    let deleted_bytes = pseudo_bytes(999, 16 * 1024);
    let modified_v1 = b"old handling parameters v1".to_vec();
    let modified_v2 = b"new handling parameters v2 - updated!".to_vec();
    let added_v2 = b"brand new track config added in v2".to_vec();

    let m1 = manifest_json("swofty.season-test", "1.0.0");
    let m2 = manifest_json("swofty.season-test", "1.0.1");

    let mut v1_entries: Vec<(&str, &[u8], CompressionMethod, bool)> = vec![
        ("swofty.json", &m1, CompressionMethod::Deflated, false),
        (
            "cars/handling.json",
            &modified_v1,
            CompressionMethod::Deflated,
            false,
        ),
        (
            "legacy/removed.bin",
            &deleted_bytes,
            CompressionMethod::Stored,
            false,
        ),
    ];
    for (name, data) in &unchanged {
        v1_entries.push((name.as_str(), data.as_slice(), CompressionMethod::Deflated, false));
    }
    let v1_zip = build_zip(&v1_entries);

    let mut v2_entries: Vec<(&str, &[u8], CompressionMethod, bool)> = vec![
        ("swofty.json", &m2, CompressionMethod::Deflated, false),
        (
            "cars/handling.json",
            &modified_v2,
            CompressionMethod::Deflated,
            false,
        ),
        ("cars/added.json", &added_v2, CompressionMethod::Deflated, false),
    ];
    for (name, data) in &unchanged {
        v2_entries.push((name.as_str(), data.as_slice(), CompressionMethod::Deflated, false));
    }
    let v2_zip = build_zip(&v2_entries);
    assert!(v2_zip.len() as u64 > MIN_DELTA_ARCHIVE_SIZE * 3);

    // 1. Install v1 via full download.
    let (v1_url, v1_stats) = spawn_range_server(v1_zip.clone(), true, false);
    let v1 = Version {
        version: semver::Version::new(1, 0, 0),
        launcher: None,
        game: "f1_25".into(),
        size: v1_zip.len() as u64,
        sha256: sha256_hex(&v1_zip),
        url: v1_url,
        published_at: String::new(),
        changelog: String::new(),
        native: false,
        yanked: false,
        coop: false,
        requires: Some(Vec::new()),
        platforms: Vec::new(),
    };
    let addon_v1 = Addon {
        id: "swofty.season-test".into(),
        name: "Season Test".into(),
        author: "tester".into(),
        summary: String::new(),
        description: String::new(),
        category: None,
        kind: Vec::new(),
        homepage: None,
        repository: None,
        icon: None,
        publisher: None,
        publishers: Vec::new(),
        downloads: 0,
        downloads_30d: 0,
        comments: 0,
        coop_only: false,
        subcategories: Vec::new(),
        stars: 0,
        level_content: false,
        trend: None,
        created_at: String::new(),
        updated_at: String::new(),
        latest: Some(v1.clone()),
        versions: vec![v1.clone()],
        media: Vec::new(),
    };
    requires::install(&store, &[addon_v1], &addon_v1_clone(&v1), &v1, &|_| {}).unwrap();
    assert_eq!(v1_stats.bytes_sent.load(Ordering::Relaxed), v1_zip.len() as u64);

    // 2. Update to v2 through a 302 redirect (like api.f1.swofty.net -> cdn.swofty.net).
    let (v2_url, v2_stats) = spawn_range_server(v2_zip.clone(), true, true);
    let v2 = Version {
        version: semver::Version::new(1, 0, 1),
        size: v2_zip.len() as u64,
        sha256: sha256_hex(&v2_zip),
        url: v2_url,
        ..v1.clone()
    };
    let addon_v2 = addon_v1_clone(&v2);

    let stages = Mutex::new(Vec::<Stage>::new());
    let installed = requires::install(&store, std::slice::from_ref(&addon_v2), &addon_v2, &v2, &|e| {
        if let Event::Stage(s) = e {
            stages.lock().unwrap().push(s);
        }
    })
    .unwrap();
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].version, semver::Version::new(1, 0, 1));

    // Verify massive byte savings (< 5% of the ~2 MB archive)!
    let sent = v2_stats.bytes_sent.load(Ordering::Relaxed);
    assert!(
        sent < v2_zip.len() as u64 / 20,
        "expected <5% bytes transferred, sent {sent} of {} bytes",
        v2_zip.len()
    );
    // Verify 302 redirect endpoint was hit ONLY ONCE (all subsequent Range calls went directly to CDN).
    assert_eq!(v2_stats.redirect_hits.load(Ordering::Relaxed), 1);

    // Verify Stage::Checking and Stage::Delta were emitted cleanly.
    let seen = stages.into_inner().unwrap();
    assert!(seen.contains(&Stage::Checking), "{seen:?}");
    assert!(
        seen.iter().any(|s| matches!(s, Stage::Delta { download, full } if *full == v2_zip.len() as u64 && *download < *full / 10)),
        "{seen:?}"
    );

    // Verify installed v2 files are byte-for-byte identical to v2 archive (including deletions!).
    let addon_dir = store.addons_dir().join("swofty.season-test");
    assert!(!addon_dir.join("legacy/removed.bin").exists());
    assert_eq!(std::fs::read(addon_dir.join("swofty.json")).unwrap(), m2);
    assert_eq!(
        std::fs::read(addon_dir.join("cars/handling.json")).unwrap(),
        modified_v2
    );
    assert_eq!(
        std::fs::read(addon_dir.join("cars/added.json")).unwrap(),
        added_v2
    );
    for (name, expected) in &unchanged {
        assert_eq!(std::fs::read(addon_dir.join(name)).unwrap(), *expected);
    }
    // Verify .swofty-files.json passes full integrity verification with 0 damage.
    let damage = crate::addons::files::verify(&addon_dir, &installed[0]);
    assert!(damage.is_empty(), "{damage:?}");

    std::fs::remove_dir_all(&root).ok();
}

fn addon_v1_clone(v: &Version) -> Addon {
    Addon {
        id: "swofty.season-test".into(),
        name: "Season Test".into(),
        author: "tester".into(),
        summary: String::new(),
        description: String::new(),
        category: None,
        kind: Vec::new(),
        homepage: None,
        repository: None,
        icon: None,
        publisher: None,
        publishers: Vec::new(),
        downloads: 0,
        downloads_30d: 0,
        comments: 0,
        coop_only: false,
        subcategories: Vec::new(),
        stars: 0,
        level_content: false,
        trend: None,
        created_at: String::new(),
        updated_at: String::new(),
        latest: Some(v.clone()),
        versions: vec![v.clone()],
        media: Vec::new(),
    }
}

#[test]
fn falls_back_cleanly_when_server_ignores_range_header() {
    let root = scratch("no-range");
    let existing = root.join("existing");
    let dest = root.join("dest");
    std::fs::create_dir_all(&existing).unwrap();
    let big = pseudo_bytes(42, 600 * 1024);
    std::fs::write(existing.join("big.bin"), &big).unwrap();
    std::fs::write(existing.join("swofty.json"), manifest_json("t.nr", "1.0.0")).unwrap();

    let m2 = manifest_json("t.nr", "1.0.1");
    let zip_bytes = build_zip(&[
        ("swofty.json", &m2, CompressionMethod::Deflated, false),
        ("big.bin", &big, CompressionMethod::Stored, false),
    ]);
    let (url, _) = spawn_range_server(zip_bytes.clone(), false, false);
    let v = Version {
        version: semver::Version::new(1, 0, 1),
        launcher: None,
        game: "f1_25".into(),
        size: zip_bytes.len() as u64,
        sha256: sha256_hex(&zip_bytes),
        url,
        published_at: String::new(),
        changelog: String::new(),
        native: false,
        yanked: false,
        coop: false,
        requires: None,
        platforms: Vec::new(),
    };
    let outcome = download_delta_with_threshold(&v, &existing, &dest, 1024, &|_| {});
    assert!(
        matches!(outcome, DeltaOutcome::Fallback(ref r) if r.contains("206 Partial Content")),
        "{outcome:?}"
    );
    assert!(!dest.exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn falls_back_when_more_than_75_percent_changed() {
    let root = scratch("over-75");
    let existing = root.join("existing");
    let dest = root.join("dest");
    std::fs::create_dir_all(&existing).unwrap();
    let small_same = b"unchanged tiny file".to_vec();
    std::fs::write(existing.join("same.txt"), &small_same).unwrap();
    std::fs::write(existing.join("big.bin"), pseudo_bytes(1, 600 * 1024)).unwrap();

    let big_changed = pseudo_bytes(2, 600 * 1024);
    let m2 = manifest_json("t.big", "2.0.0");
    let zip_bytes = build_zip(&[
        ("swofty.json", &m2, CompressionMethod::Deflated, false),
        ("same.txt", &small_same, CompressionMethod::Stored, false),
        ("big.bin", &big_changed, CompressionMethod::Stored, false),
    ]);
    let (url, _) = spawn_range_server(zip_bytes.clone(), true, false);
    let v = Version {
        version: semver::Version::new(2, 0, 0),
        launcher: None,
        game: "f1_25".into(),
        size: zip_bytes.len() as u64,
        sha256: sha256_hex(&zip_bytes),
        url,
        published_at: String::new(),
        changelog: String::new(),
        native: false,
        yanked: false,
        coop: false,
        requires: None,
        platforms: Vec::new(),
    };
    let outcome = download_delta_with_threshold(&v, &existing, &dest, 1024, &|_| {});
    assert!(
        matches!(outcome, DeltaOutcome::Fallback(ref r) if r.contains("75%")),
        "{outcome:?}"
    );
    assert!(!dest.exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn falls_back_and_restores_progress_on_crc_mismatch() {
    let root = scratch("crc-mismatch");
    let existing = root.join("existing");
    let dest = root.join("dest");
    std::fs::create_dir_all(&existing).unwrap();
    let unchanged = pseudo_bytes(7, 300 * 1024);
    std::fs::write(existing.join("same.bin"), &unchanged).unwrap();

    let m2 = manifest_json("t.crc", "1.0.1");
    let changed = b"hello world payload that will be corrupted in transit".to_vec();
    let mut zip_bytes = build_zip(&[
        ("swofty.json", &m2, CompressionMethod::Stored, false),
        // Keep the corrupt payload in a different range from the manifest.
        ("same.bin", &unchanged, CompressionMethod::Stored, false),
        ("changed.txt", &changed, CompressionMethod::Stored, false),
    ]);
    // Corrupt one byte of `changed.txt`'s stored payload inside the zip without updating CD CRC.
    let needle = b"corrupted in transit";
    let pos = zip_bytes.windows(needle.len()).position(|w| w == needle).unwrap();
    zip_bytes[pos] ^= 0xff;

    let (url, _) = spawn_range_server(zip_bytes.clone(), true, false);
    let v = Version {
        version: semver::Version::new(1, 0, 1),
        launcher: None,
        game: "f1_25".into(),
        size: zip_bytes.len() as u64,
        sha256: sha256_hex(&zip_bytes),
        url,
        published_at: String::new(),
        changelog: String::new(),
        native: false,
        yanked: false,
        coop: false,
        requires: None,
        platforms: Vec::new(),
    };

    let stages = Mutex::new(Vec::<Stage>::new());
    let outcome = download_delta_with_threshold(&v, &existing, &dest, 1024, &|s| {
        stages.lock().unwrap().push(s);
    });
    assert!(
        matches!(outcome, DeltaOutcome::Fallback(ref r) if r.contains("CRC-32 mismatch")),
        "{outcome:?}"
    );
    assert!(!dest.exists());
    // Ensure Delta was announced and then restored back to v.size on fallback.
    let seen = stages.into_inner().unwrap();
    let deltas: Vec<(u64, u64)> = seen
        .iter()
        .filter_map(|s| match *s {
            Stage::Delta { download, full } => Some((download, full)),
            _ => None,
        })
        .collect();
    assert_eq!(deltas.len(), 2, "{seen:?}");
    assert_eq!(deltas[1].0, v.size);
    assert_eq!(deltas[1].1, deltas[0].0);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn interrupted_range_fetches_only_the_missing_suffix() {
    let data = pseudo_bytes(3, 8192);
    let (url, server) = spawn_range_server(data.clone(), true, false);
    server.interrupt.store(true, Ordering::Relaxed);
    let mut downloaded = 10;
    let mut requests = 0;
    let got = fetch_range_streaming(&url, 100, 8100, 8192, &mut requests, &mut downloaded, &|_| {}).unwrap();
    assert_eq!(got, data[100..8100]);
    assert_eq!((requests, downloaded), (2, 8010));
    let headers = server.range_headers.lock().unwrap();
    assert_eq!(headers[1].as_deref(), Some("bytes=4100-8099"));
}

#[test]
fn a_failed_range_stops_a_large_entry_still_streaming() {
    let range = |start| ByteRange {
        start,
        end: start + 1,
        entry_indices: vec![0],
    };
    let stop = AtomicBool::new(false);
    let streaming = std::sync::Barrier::new(2);
    let fetch = |chunk: &ByteRange, progress: &dyn Fn(Stage)| {
        streaming.wait();
        if chunk.start == 0 {
            return Err("server trouble".to_owned());
        }
        let mut downloaded = 0;
        let mut endless = ProgressReader {
            inner: std::io::repeat(0),
            stop: &stop,
            downloaded: &mut downloaded,
            progress,
        };
        let stopped = std::io::copy(&mut endless, &mut std::io::sink()).unwrap_err();
        Err(stopped.to_string())
    };
    let got = fetch_chunks(&[range(0), range(1)], fetch, &stop, &mut 0, &|_| {});
    assert_eq!(got.unwrap_err(), "server trouble");
}

#[test]
fn fragmented_update_overlaps_ranges_and_reports_total_bytes() {
    let root = scratch("fragmented");
    let existing = root.join("existing");
    let dest = root.join("dest");
    std::fs::create_dir_all(&existing).unwrap();
    let names: Vec<_> = (0..30).map(|i| format!("asset{i}.bin")).collect();
    let data = pseudo_bytes(42, 1024 * 1024);
    let manifest = manifest_json("t.fragmented", "1.0.1");
    std::fs::write(existing.join("swofty.json"), &manifest).unwrap();
    let mut files = vec![(
        "swofty.json",
        manifest.as_slice(),
        CompressionMethod::Stored,
        false,
    )];
    for (i, name) in names.iter().enumerate() {
        if i % 2 == 0 {
            std::fs::write(existing.join(name), &data).unwrap();
        }
        files.push((name.as_str(), data.as_slice(), CompressionMethod::Stored, false));
    }
    let zip_bytes = build_zip(&files);
    let (url, server) = range_server(zip_bytes.clone(), true, false, Duration::from_millis(50));
    let v = Version {
        version: semver::Version::new(1, 0, 1),
        launcher: None,
        game: "f1_25".into(),
        size: zip_bytes.len() as u64,
        sha256: sha256_hex(&zip_bytes),
        url,
        published_at: String::new(),
        changelog: String::new(),
        native: false,
        yanked: false,
        coop: false,
        requires: None,
        platforms: Vec::new(),
    };
    let start = std::time::Instant::now();
    let last = std::cell::Cell::new(0);
    let outcome = download_delta(&v, &existing, &dest, &|stage| {
        if let Stage::Downloading(n) = stage {
            assert!(n >= last.replace(n));
        }
    });
    let peak = server.peak.load(Ordering::SeqCst);
    eprintln!("fragmented delta {:?}, peak {peak}", start.elapsed());
    let DeltaOutcome::Applied(stats) = outcome else {
        panic!("{outcome:?}")
    };
    assert_eq!(last.get(), stats.downloaded_bytes);
    assert_eq!(stats.range_requests, 16);
    assert_eq!(stats.reused_files, 16);
    for name in names {
        assert_eq!(std::fs::read(dest.join(name)).unwrap(), data);
    }
    std::fs::remove_dir_all(root).unwrap();
    assert!((2..=3).contains(&peak));
}

#[test]
fn heals_corrupted_local_file_instead_of_reusing_it() {
    let root = scratch("heal-local");
    let existing = root.join("existing");
    let dest = root.join("dest");
    std::fs::create_dir_all(&existing).unwrap();

    let good_a = pseudo_bytes(11, 200 * 1024);
    let good_b = pseudo_bytes(22, 40 * 1024);
    let mut bad_b = good_b.clone();
    bad_b[123] ^= 0x55; // same size, corrupted byte!

    std::fs::write(existing.join("a.bin"), &good_a).unwrap();
    std::fs::write(existing.join("b.bin"), &bad_b).unwrap();

    let m2 = manifest_json("t.heal", "1.0.1");
    let zip_bytes = build_zip(&[
        ("swofty.json", &m2, CompressionMethod::Deflated, false),
        ("a.bin", &good_a, CompressionMethod::Stored, false),
        ("b.bin", &good_b, CompressionMethod::Deflated, false),
    ]);
    let (url, _) = spawn_range_server(zip_bytes.clone(), true, false);
    let v = Version {
        version: semver::Version::new(1, 0, 1),
        launcher: None,
        game: "f1_25".into(),
        size: zip_bytes.len() as u64,
        sha256: sha256_hex(&zip_bytes),
        url,
        published_at: String::new(),
        changelog: String::new(),
        native: false,
        yanked: false,
        coop: false,
        requires: None,
        platforms: Vec::new(),
    };
    let DeltaOutcome::Applied(stats) = download_delta_with_threshold(&v, &existing, &dest, 1024, &|_| {})
    else {
        panic!("expected delta to apply");
    };
    assert_eq!(stats.reused_files, 1); // a.bin reused
    assert_eq!(stats.downloaded_files, 2); // swofty.json + corrupted b.bin re-downloaded!
    assert_eq!(std::fs::read(dest.join("b.bin")).unwrap(), good_b);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn handles_single_top_level_wrapper_folder_in_archive() {
    let root = scratch("wrapper");
    let existing = root.join("existing");
    let dest = root.join("dest");
    std::fs::create_dir_all(existing.join("assets")).unwrap();

    let unchanged = pseudo_bytes(55, 250 * 1024);
    std::fs::write(existing.join("assets/car.erp"), &unchanged).unwrap();

    let m2 = manifest_json("t.wrap", "1.0.1");
    let zip_bytes = build_zip(&[
        ("MyAddon/swofty.json", &m2, CompressionMethod::Deflated, false),
        (
            "MyAddon/assets/car.erp",
            &unchanged,
            CompressionMethod::Stored,
            false,
        ),
    ]);
    let (url, _) = spawn_range_server(zip_bytes.clone(), true, false);
    let v = Version {
        version: semver::Version::new(1, 0, 1),
        launcher: None,
        game: "f1_25".into(),
        size: zip_bytes.len() as u64,
        sha256: sha256_hex(&zip_bytes),
        url,
        published_at: String::new(),
        changelog: String::new(),
        native: false,
        yanked: false,
        coop: false,
        requires: None,
        platforms: Vec::new(),
    };
    let DeltaOutcome::Applied(stats) = download_delta_with_threshold(&v, &existing, &dest, 1024, &|_| {})
    else {
        panic!("expected wrapped delta to apply");
    };
    assert_eq!(stats.reused_files, 1);
    assert_eq!(stats.downloaded_files, 1);
    assert_eq!(std::fs::read(dest.join("MyAddon/swofty.json")).unwrap(), m2);
    assert_eq!(
        std::fs::read(dest.join("MyAddon/assets/car.erp")).unwrap(),
        unchanged
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn virtual_5gb_zip64_range_server_end_to_end() {
    // Proves 64-bit HTTP Range requests (> 4 GB offsets) work end-to-end without allocating 5 GB.
    let root = scratch("v5gb");
    let existing = root.join("existing");
    let dest = root.join("dest");
    std::fs::create_dir_all(&existing).unwrap();

    let unchanged_data = b"represents 5GB of unchanged season assets".to_vec();
    let mut uc_crc = Crc::new();
    uc_crc.update(&unchanged_data);
    std::fs::write(existing.join("unchanged.erp"), &unchanged_data).unwrap();

    let manifest_bytes = manifest_json("swofty.f1-1990", "0.1.18");
    let mut m_crc = Crc::new();
    m_crc.update(&manifest_bytes);

    // Place manifest's local file header + payload past 4.5 GB!
    let manifest_lhoff: u64 = 4_500_000_000;
    let mut local_manifest = Vec::new();
    let m_name = b"swofty.json";
    local_manifest.extend_from_slice(&LOCAL_HEADER_SIG);
    local_manifest.extend_from_slice(&45u16.to_le_bytes());
    local_manifest.extend_from_slice(&0u16.to_le_bytes());
    local_manifest.extend_from_slice(&METHOD_STORED.to_le_bytes());
    local_manifest.extend_from_slice(&0u16.to_le_bytes());
    local_manifest.extend_from_slice(&0u16.to_le_bytes());
    local_manifest.extend_from_slice(&m_crc.sum().to_le_bytes());
    local_manifest.extend_from_slice(&(manifest_bytes.len() as u32).to_le_bytes());
    local_manifest.extend_from_slice(&(manifest_bytes.len() as u32).to_le_bytes());
    local_manifest.extend_from_slice(&(m_name.len() as u16).to_le_bytes());
    local_manifest.extend_from_slice(&0u16.to_le_bytes());
    local_manifest.extend_from_slice(m_name);
    local_manifest.extend_from_slice(&manifest_bytes);

    // Build Central Directory with 2 entries (entry 0 unchanged at offset 0, entry 1 manifest at 4.5 GB).
    let mut cd = Vec::new();
    // Entry 0: unchanged.erp
    let u_name = b"unchanged.erp";
    cd.extend_from_slice(&CD_ENTRY_SIG);
    cd.extend_from_slice(&45u16.to_le_bytes());
    cd.extend_from_slice(&45u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&METHOD_STORED.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&uc_crc.sum().to_le_bytes());
    cd.extend_from_slice(&(unchanged_data.len() as u32).to_le_bytes());
    cd.extend_from_slice(&(unchanged_data.len() as u32).to_le_bytes());
    cd.extend_from_slice(&(u_name.len() as u16).to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(u_name);

    // Entry 1: swofty.json with ZIP64 local_header_offset = 4_500_000_000
    let mut z64_extra = Vec::new();
    z64_extra.extend_from_slice(&0x0001u16.to_le_bytes());
    z64_extra.extend_from_slice(&8u16.to_le_bytes());
    z64_extra.extend_from_slice(&manifest_lhoff.to_le_bytes());

    cd.extend_from_slice(&CD_ENTRY_SIG);
    cd.extend_from_slice(&45u16.to_le_bytes());
    cd.extend_from_slice(&45u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&METHOD_STORED.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&m_crc.sum().to_le_bytes());
    cd.extend_from_slice(&(manifest_bytes.len() as u32).to_le_bytes());
    cd.extend_from_slice(&(manifest_bytes.len() as u32).to_le_bytes());
    cd.extend_from_slice(&(m_name.len() as u16).to_le_bytes());
    cd.extend_from_slice(&(z64_extra.len() as u16).to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(&u32::MAX.to_le_bytes());
    cd.extend_from_slice(m_name);
    cd.extend_from_slice(&z64_extra);

    let cd_offset: u64 = 5_477_403_454;
    let cd_size = cd.len() as u64;
    let z64_eocd_offset = cd_offset + cd_size;
    let total_size = z64_eocd_offset + 56 + 20 + 22;

    let mut trailer = Vec::new();
    trailer.extend_from_slice(&cd);
    // ZIP64 EOCD
    trailer.extend_from_slice(&ZIP64_EOCD_SIG);
    trailer.extend_from_slice(&44u64.to_le_bytes());
    trailer.extend_from_slice(&45u16.to_le_bytes());
    trailer.extend_from_slice(&45u16.to_le_bytes());
    trailer.extend_from_slice(&0u32.to_le_bytes());
    trailer.extend_from_slice(&0u32.to_le_bytes());
    trailer.extend_from_slice(&2u64.to_le_bytes());
    trailer.extend_from_slice(&2u64.to_le_bytes());
    trailer.extend_from_slice(&cd_size.to_le_bytes());
    trailer.extend_from_slice(&cd_offset.to_le_bytes());
    // ZIP64 Locator
    trailer.extend_from_slice(&ZIP64_LOCATOR_SIG);
    trailer.extend_from_slice(&0u32.to_le_bytes());
    trailer.extend_from_slice(&z64_eocd_offset.to_le_bytes());
    trailer.extend_from_slice(&1u32.to_le_bytes());
    // EOCD
    trailer.extend_from_slice(&EOCD_SIG);
    trailer.extend_from_slice(&0u16.to_le_bytes());
    trailer.extend_from_slice(&0u16.to_le_bytes());
    trailer.extend_from_slice(&2u16.to_le_bytes());
    trailer.extend_from_slice(&2u16.to_le_bytes());
    trailer.extend_from_slice(&(cd_size as u32).to_le_bytes());
    trailer.extend_from_slice(&u32::MAX.to_le_bytes());
    trailer.extend_from_slice(&0u16.to_le_bytes());

    // Sparse virtual 5.48 GB server mapping just the 2 populated regions.
    let mut regions: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
    regions.insert(manifest_lhoff, local_manifest);
    regions.insert(cd_offset, trailer);
    let regions = Arc::new(regions);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let regions_bg = regions.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let mut range_hdr = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("range")
                {
                    range_hdr = v.trim().to_owned();
                }
            }
            let (a, b) = range_hdr.strip_prefix("bytes=").unwrap().split_once('-').unwrap();
            let start: u64 = a.parse().unwrap();
            let end: u64 = b.parse().unwrap();
            let len = (end - start + 1) as usize;
            let mut out = vec![0u8; len];
            for (&reg_start, reg_data) in regions_bg.iter() {
                let reg_end = reg_start + reg_data.len() as u64;
                let ov_start = start.max(reg_start);
                let ov_end = (end + 1).min(reg_end);
                if ov_start < ov_end {
                    let dst_off = (ov_start - start) as usize;
                    let src_off = (ov_start - reg_start) as usize;
                    let n = (ov_end - ov_start) as usize;
                    out[dst_off..dst_off + n].copy_from_slice(&reg_data[src_off..src_off + n]);
                }
            }
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total_size}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&out);
        }
    });

    let v = Version {
        version: semver::Version::new(0, 1, 18),
        launcher: None,
        game: "f1_25".into(),
        size: total_size,
        sha256: "00".repeat(32),
        url: format!("http://{addr}/f1-1990.swoftyaddon"),
        published_at: String::new(),
        changelog: String::new(),
        native: false,
        yanked: false,
        coop: false,
        requires: None,
        platforms: Vec::new(),
    };

    let DeltaOutcome::Applied(stats) = download_delta(&v, &existing, &dest, &|_| {}) else {
        panic!("expected 5.48 GB ZIP64 delta to succeed");
    };
    assert_eq!(stats.reused_files, 1);
    assert_eq!(stats.downloaded_files, 1);
    assert!(
        stats.downloaded_bytes < 150_000,
        "downloaded {} bytes",
        stats.downloaded_bytes
    );
    assert_eq!(std::fs::read(dest.join("swofty.json")).unwrap(), manifest_bytes);
    assert_eq!(std::fs::read(dest.join("unchanged.erp")).unwrap(), unchanged_data);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
#[ignore = "hits live api.f1.swofty.net and cdn.swofty.net"]
fn live_cdn_zip64_f1_1990_range_parse_and_extract() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let url = "https://api.f1.swofty.net/v1/addons/swofty.f1-1990/versions/0.1.18/download";
    let total_size: u64 = 5_477_765_629;
    let tail_start = total_size - TAIL_SIZE;
    let (tail, resolved_url) = fetch_range_bytes(url, tail_start, total_size, total_size).unwrap();
    assert!(
        resolved_url.starts_with("https://cdn.swofty.net/"),
        "expected CDN redirect, got {resolved_url}"
    );
    let EocdLocate::Ready(loc) = parse_eocd(&tail, tail_start, total_size).unwrap() else {
        panic!("expected ZIP64 EOCD inside tail");
    };
    assert!(loc.cd_offset > u32::MAX as u64, "expected >4 GB CD offset");
    let (cd, _) = fetch_range_bytes(
        &resolved_url,
        loc.cd_offset,
        loc.cd_offset + loc.cd_size,
        total_size,
    )
    .unwrap();
    let entries = parse_central_directory(&cd, loc.entries_total).unwrap();
    let idx = entries
        .iter()
        .position(|e| e.name == "swofty.json")
        .expect("swofty.json in CD");
    let ranges = coalesce_ranges(&entries, loc.cd_offset, &[idx], MERGE_GAP, MAX_CHUNK_SIZE);
    assert_eq!(ranges.len(), 1);
    let r = &ranges[0];
    let mut downloaded = (tail.len() + cd.len()) as u64;
    let mut reqs = 2usize;
    let buf = fetch_range_streaming(
        &resolved_url,
        r.start,
        r.end,
        total_size,
        &mut reqs,
        &mut downloaded,
        &|_| {},
    )
    .unwrap();
    let dir = scratch("live-cdn");
    let dst = dir.join("swofty.json");
    extract_from_chunk(
        &resolved_url,
        r.start,
        &buf,
        &entries[idx],
        total_size,
        &dst,
        &mut reqs,
        &mut downloaded,
        &|_| {},
    )
    .unwrap();
    let text = std::fs::read_to_string(&dst).unwrap();
    assert!(text.contains("\"swofty.f1-1990\""), "{text}");
    assert!(text.contains("\"0.1.18\""), "{text}");
    eprintln!(
        "LIVE CDN ZIP64 OK: parsed {} entries from 5.48 GB archive and extracted swofty.json in {} bytes ({:.4}% of archive)",
        entries.len(),
        downloaded,
        downloaded as f64 / total_size as f64 * 100.0
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// An archive with one resource per piece: its name, its data and the hash its index gives.
fn erp_of(pieces: &[(String, Vec<u8>, u8)]) -> Vec<u8> {
    use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, MAGIC, Resource, ZSTD, kind};
    let mut header = [0u8; HEADER_LEN];
    header[..4].copy_from_slice(MAGIC);
    header[4..8].copy_from_slice(&3u32.to_le_bytes());
    let resources = pieces
        .iter()
        .map(|(name, data, hash)| Resource {
            name: name.clone(),
            kind: kind("Texture").unwrap(),
            unk: vec![0; 4],
            fragments: vec![Fragment::new(*b"temp", 1 << 20, 0x10, ZSTD, data.clone())],
            hash: [*hash; 16],
        })
        .collect();
    Erp {
        header,
        version: 3,
        resources,
    }
    .to_bytes()
    .unwrap()
}

/// 60 pieces of 100 KB, with a small one after every tenth.
fn track_pieces() -> Vec<(String, Vec<u8>, u8)> {
    let mut out = Vec::new();
    for i in 0..60u8 {
        out.push((
            format!("eaid://track/{i}"),
            pseudo_bytes(500 + u64::from(i), 100_000),
            i,
        ));
        if i % 10 == 0 {
            out.push((
                format!("eaid://track/small{i}"),
                pseudo_bytes(900 + u64::from(i), 40),
                i,
            ));
        }
    }
    out
}

struct TrackUpdate {
    outcome: DeltaOutcome,
    sent: u64,
    stages: Vec<Stage>,
    installed: Option<Vec<u8>>,
}

/// Updates an addon that holds the archive `old` to one that holds `new`, in a package of these two files.
fn update_track(old: &[u8], new: &[u8], method: CompressionMethod) -> TrackUpdate {
    let root = scratch("parts");
    let (existing, dest) = (root.join("existing"), root.join("new.delta"));
    std::fs::create_dir_all(existing.join("track")).unwrap();
    std::fs::write(existing.join("track/a.erp"), old).unwrap();
    std::fs::write(existing.join("swofty.json"), manifest_json("t.track", "1.0.0")).unwrap();
    let zip_bytes = build_zip(&[
        (
            "swofty.json",
            &manifest_json("t.track", "1.0.1"),
            CompressionMethod::Deflated,
            false,
        ),
        ("track/a.erp", new, method, false),
    ]);
    let (url, server) = spawn_range_server(zip_bytes.clone(), true, false);
    let v = Version {
        version: semver::Version::new(1, 0, 1),
        launcher: None,
        game: "f1_25".into(),
        size: zip_bytes.len() as u64,
        sha256: sha256_hex(&zip_bytes),
        url,
        published_at: String::new(),
        changelog: String::new(),
        native: false,
        yanked: false,
        coop: false,
        requires: None,
        platforms: Vec::new(),
    };
    let stages = Mutex::new(Vec::new());
    let outcome = download_delta(&v, &existing, &dest, &|s| stages.lock().unwrap().push(s));
    let stages = stages.into_inner().unwrap();
    if let DeltaOutcome::Applied(stats) = &outcome {
        let told: Vec<u64> = stages
            .iter()
            .filter_map(|s| match s {
                Stage::Downloading(n) => Some(*n),
                _ => None,
            })
            .collect();
        assert!(told.is_sorted(), "{told:?}");
        assert_eq!(told.last(), Some(&stats.downloaded_bytes));
        assert_eq!(std::fs::read(existing.join("track/a.erp")).unwrap(), old);
    }
    let left: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .filter(|n| n != "existing" && n != "new.delta")
        .collect();
    assert!(left.is_empty(), "{left:?}");
    let installed = std::fs::read(dest.join("track/a.erp")).ok();
    let sent = server.bytes_sent.load(Ordering::Relaxed);
    std::fs::remove_dir_all(&root).ok();
    TrackUpdate {
        outcome,
        sent,
        stages,
        installed,
    }
}

fn in_parts(update: &TrackUpdate) -> usize {
    match &update.outcome {
        DeltaOutcome::Applied(stats) => stats.files_in_parts,
        DeltaOutcome::Fallback(why) => panic!("{why}"),
    }
}

fn announced(update: &TrackUpdate) -> usize {
    update
        .stages
        .iter()
        .filter(|s| matches!(s, Stage::Delta { .. }))
        .count()
}

#[test]
fn a_changed_archive_downloads_only_the_pieces_the_installed_one_lacks() {
    let old = track_pieces();
    let mut new = old.clone();
    new.swap(3, 40);
    new.remove(20);
    new[30].1 = pseudo_bytes(1, 120_000);
    new[30].2 = 200;
    new.push(("eaid://track/added".into(), pseudo_bytes(2, 50_000), 201));
    let mut bytes = erp_of(&new);
    // Bytes no piece names are downloaded too.
    bytes.extend(pseudo_bytes(3, 500));
    let update = update_track(&erp_of(&old), &bytes, CompressionMethod::Stored);
    assert_eq!(in_parts(&update), 1);
    assert_eq!(announced(&update), 1);
    assert!(update.installed.as_ref() == Some(&bytes));
    assert!(update.sent < 400_000, "{} bytes sent", update.sent);
}

#[test]
fn a_small_piece_changed_under_its_old_hash_is_fetched_when_the_checksum_shows_it() {
    let old = track_pieces();
    let mut new = old.clone();
    new[1].1 = pseudo_bytes(4, 40);
    let bytes = erp_of(&new);
    let update = update_track(&erp_of(&old), &bytes, CompressionMethod::Stored);
    assert_eq!(in_parts(&update), 1);
    assert_eq!(announced(&update), 2);
    assert!(update.installed.as_ref() == Some(&bytes));
    assert!(update.sent < 400_000, "{} bytes sent", update.sent);
}

#[test]
fn an_archive_its_pieces_can_not_make_is_fetched_whole() {
    let old = track_pieces();
    let mut new = old.clone();
    new[5].1 = pseudo_bytes(5, 100_000);
    let bytes = erp_of(&new);
    // A large piece changed under its old hash, and an installed archive that is damaged.
    let mut damaged = bytes.clone();
    let at = damaged.len() / 2;
    damaged[at] ^= 0xff;
    for installed in [erp_of(&old), damaged] {
        let update = update_track(&installed, &bytes, CompressionMethod::Stored);
        assert!(update.installed.as_ref() == Some(&bytes));
        assert_eq!(announced(&update), 3);
        assert!(
            update.sent > bytes.len() as u64 && update.sent < bytes.len() as u64 * 11 / 10,
            "{} bytes sent",
            update.sent
        );
    }
}

#[test]
fn only_a_large_archive_the_package_holds_as_it_is_comes_in_parts() {
    let old = track_pieces();
    let mut new = old.clone();
    new[5].1 = pseudo_bytes(6, 100_000);
    new[5].2 = 200;
    let (was, now) = (erp_of(&old), erp_of(&new));
    let whole = |old: &[u8], new: &[u8], method| {
        let update = update_track(old, new, method);
        assert!(
            matches!(&update.outcome, DeltaOutcome::Fallback(why) if why.contains("no unchanged files")),
            "{:?}",
            update.outcome
        );
    };
    whole(&was, &now, CompressionMethod::Deflated);
    whole(
        &erp_of(&old[..20]),
        &erp_of(&new[..20]),
        CompressionMethod::Stored,
    );
    whole(&was, &pseudo_bytes(7, 5_000_000), CompressionMethod::Stored);
    whole(&pseudo_bytes(8, 5_000_000), &now, CompressionMethod::Stored);
    let other: Vec<_> = new
        .iter()
        .map(|(name, data, hash)| (name.clone(), data.clone(), hash ^ 0x80))
        .collect();
    whole(&was, &erp_of(&other), CompressionMethod::Stored);
    // An index that names data past the end of its archive.
    whole(&was, &now[..now.len() - 1000], CompressionMethod::Stored);
}
