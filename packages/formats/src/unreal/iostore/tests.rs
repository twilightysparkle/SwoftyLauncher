use std::io::{Cursor, Write};

use super::read::hash_with_seed;
use super::write::chunk_hash;
use super::*;
use crate::unreal::archive::{put_len, put_string, put_u8, put_u32, put_u64};
use crate::unreal::pak::{PakReader, PakWriter};
use crate::unreal::zen::{self, tests::sample_package};
use crate::unreal::{AesKey, align16};

fn key() -> AesKey {
    AesKey::new([7; 32])
}

fn content(n: usize, salt: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u8 / 3) ^ salt).collect()
}

#[test]
fn makes_chunk_ids_like_unreal() {
    let id = ChunkId::new(0xa2db_ef00_9c63_2949, 0, ChunkKind::ExportBundleData);
    assert_eq!(id.0, [0x49, 0x29, 0x63, 0x9c, 0x00, 0xef, 0xdb, 0xa2, 0, 0, 0, 1]);
    let id = ChunkId::new(5, 0x0102, ChunkKind::BulkData);
    assert_eq!(
        (id.id(), id.index(), id.kind()),
        (5, 0x0102, Some(ChunkKind::BulkData))
    );
    assert_eq!(&id.0[8..], &[1, 2, 0, 2]);
}

#[test]
fn names_packages_from_paths() {
    let cases = [
        (
            "F1Manager24/Content/Database/Volta.uasset",
            Some("/Game/Database/Volta"),
        ),
        (
            "../../../F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap",
            Some("/Game/Circuits/Bahrain/Lvl_Bahrain"),
        ),
        (
            "F1Manager24/Content/Tracks/T_Map.ubulk",
            Some("/Game/Tracks/T_Map"),
        ),
        (
            "F1Manager24/Content/Tracks/T_Map.m.ubulk",
            Some("/Game/Tracks/T_Map"),
        ),
        (
            "Engine/Content/EngineMaterials/Default.uasset",
            Some("/Engine/EngineMaterials/Default"),
        ),
        (
            "F1Manager24/Plugins/Volta/Content/UI/W.uasset",
            Some("/Volta/UI/W"),
        ),
        ("F1Manager24/Content/UIGameface/js/a.js", None),
        ("F1Manager24/Config/DefaultGame.ini", None),
    ];
    for (path, want) in cases {
        assert_eq!(package_name(path).as_deref(), want, "{path}");
    }
    assert_eq!(package_id("/Game/Database/Volta"), 0xa2db_ef00_9c63_2949);
    assert_eq!(
        ChunkKind::for_path("a/b.m.ubulk"),
        Some(ChunkKind::MemoryMappedBulkData)
    );
    assert_eq!(
        ChunkKind::for_path("a/b.UPTNL"),
        Some(ChunkKind::OptionalBulkData)
    );
}

#[test]
fn hashes_chunks_with_blake3() {
    let h = chunk_hash(b"");
    assert_eq!(
        &h[..20],
        &[
            0xaf, 0x13, 0x49, 0xb9, 0xf5, 0xf9, 0xa1, 0xa6, 0xa0, 0x40, 0x4d, 0xea, 0x36, 0xdc, 0xc9, 0x49,
            0x9b, 0xcb, 0x25, 0xc9
        ]
    );
    assert_eq!(&h[20..], &[0; 12]);
}

#[test]
fn round_trips_a_container_header() {
    let header = ContainerHeader {
        container_id: 99,
        packages: vec![
            (
                30,
                StoreEntry {
                    export_count: 3,
                    export_bundle_count: 2,
                    imported_packages: vec![10, 20],
                    shader_map_hashes: vec![[4; 20]],
                },
            ),
            (
                10,
                StoreEntry {
                    export_count: 1,
                    export_bundle_count: 2,
                    ..Default::default()
                },
            ),
        ],
        optional_packages: Vec::new(),
    };
    let bytes = header.to_bytes().unwrap();
    assert_eq!(bytes.len() % 16, 0);
    assert_eq!(&bytes[..8], &[0x6e, 0x43, 0x6f, 0x49, 2, 0, 0, 0]);
    let back = ContainerHeader::parse(&bytes).unwrap();
    assert_eq!(back.container_id, 99);
    assert_eq!(back.packages[0].0, 10);
    assert_eq!(back.entry(30), header.entry(30));
    assert_eq!(back.entry(10), header.entry(10));
    assert!(ContainerHeader::parse(&[0; 32]).is_err());
}

#[test]
fn writes_a_container_it_reads_back() {
    let volta = sample_package("/Game/Database/Volta", &[3000], &[0]);
    let track = sample_package(
        "/Game/RaceSim/RaceTrackDataAsset",
        &[70_000, 10, 200_000],
        &[2, 0, 1],
    );
    let bulk = content(150_000, 3);
    let mut w = ContainerWriter::new("zzzz_swofty_P");
    let volta_id = w
        .add_standalone_package("F1Manager24/Content/Database/Volta.uasset", volta.clone())
        .unwrap();
    w.add_standalone_package(
        "F1Manager24/Content/RaceSim/RaceTrackDataAsset.uasset",
        b"stale".to_vec(),
    )
    .unwrap_err();
    let track_id = w
        .add_standalone_package(
            "F1Manager24/Content/RaceSim/RaceTrackDataAsset.uasset",
            track.clone(),
        )
        .unwrap();
    w.add_file(
        "F1Manager24/Content/RaceSim/RaceTrackDataAsset.ubulk",
        bulk.clone(),
    )
    .unwrap();
    w.add_chunk(ChunkId::new(1, 0, ChunkKind::ExternalFile), None, Vec::new());
    assert!(w.add_file("F1Manager24/Content/a.uasset", Vec::new()).is_err());
    assert!(
        w.add_package("F1Manager24/Content/a.ubulk", Vec::new(), StoreEntry::default())
            .is_err()
    );
    assert_eq!(volta_id, 0xa2db_ef00_9c63_2949);

    let (toc, cas) = w.to_bytes().unwrap();
    let c = Container::parse(&toc, Cursor::new(cas), None).unwrap();
    assert_eq!(c.version, 5);
    assert_eq!(c.container_id, w.container_id());
    assert_eq!(c.flags, FLAG_INDEXED);
    assert!(!c.has_perfect_hash());
    assert_eq!(c.mount, "../../../");
    let mut paths: Vec<&str> = c.files().iter().map(|f| f.path.as_str()).collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "F1Manager24/Content/Database/Volta.uasset",
            "F1Manager24/Content/RaceSim/RaceTrackDataAsset.uasset",
            "F1Manager24/Content/RaceSim/RaceTrackDataAsset.ubulk",
        ]
    );
    assert_eq!(
        c.read("F1Manager24/Content/Database/Volta.uasset").unwrap(),
        volta
    );
    assert_eq!(c.read_package("/Game/RaceSim/RaceTrackDataAsset").unwrap(), track);
    assert_eq!(
        c.read_package("../../../F1Manager24/Content/Database/Volta.uasset")
            .unwrap(),
        volta
    );
    assert_eq!(
        c.read("f1manager24/content/racesim/racetrackdataasset.UBULK")
            .unwrap(),
        bulk
    );
    assert_eq!(
        c.read_chunk(&ChunkId::new(1, 0, ChunkKind::ExternalFile))
            .unwrap(),
        b""
    );
    assert!(c.read("F1Manager24/Content/missing.uasset").is_err());
    for (i, id) in c.chunk_ids().iter().enumerate() {
        let data = c.read_chunk(id).unwrap();
        assert_eq!(c.chunk_hashes()[i], chunk_hash(&data));
    }

    let header = c.header().unwrap();
    assert_eq!(header.packages.len(), 2);
    let e = c.store_entry(track_id).unwrap().unwrap();
    assert_eq!((e.export_count, e.export_bundle_count), (3, 2));
    let e = c.store_entry(volta_id).unwrap().unwrap();
    assert_eq!((e.export_count, e.export_bundle_count), (1, 2));
}

#[test]
fn chunks_read_while_writing_make_the_same_container() {
    let package = sample_package("/Game/Database/Volta", &[70_000], &[0]);
    let store = zen::Package::parse(&package)
        .unwrap()
        .standalone_store_entry()
        .unwrap();
    let bulk = content(150_000, 3);
    let (uasset, ubulk) = (
        "F1Manager24/Content/Database/Volta.uasset",
        "F1Manager24/Content/Database/Volta.ubulk",
    );
    let mut held = ContainerWriter::new("zzzz_swofty_P");
    held.add_package(uasset, package.clone(), store.clone()).unwrap();
    held.add_file(ubulk, bulk.clone()).unwrap();
    let mut later = ContainerWriter::new("zzzz_swofty_P");
    later
        .add_package_later(uasset, move || Ok(package.clone()), store)
        .unwrap();
    later.add_file_later(ubulk, move || Ok(bulk.clone())).unwrap();
    assert_eq!(later.to_bytes().unwrap(), held.to_bytes().unwrap());
}

#[test]
fn the_container_bytes_match_the_writer_that_held_every_chunk_at_once() {
    let package = sample_package("/Game/Database/Volta", &[70_000], &[0]);
    let mut w = ContainerWriter::new("zzzz_swofty_P");
    w.add_standalone_package("F1Manager24/Content/Database/Volta.uasset", package)
        .unwrap();
    for (name, len) in [
        ("empty", 0),
        ("one", 0x10000),
        ("two", 0x20000),
        ("over", 0x20001),
    ] {
        w.add_file(
            &format!("F1Manager24/Content/Database/{name}.ubulk"),
            content(len, 3),
        )
        .unwrap();
    }
    w.add_chunk(ChunkId::new(1, 0, ChunkKind::ExternalFile), None, Vec::new());
    let (toc, cas) = w.to_bytes().unwrap();
    let found = [&toc, &cas].map(|b| (b.len(), blake3::hash(b).to_hex().to_string()));
    assert_eq!(
        found,
        [
            (
                904,
                "24d4acd73245d2173459991714e05c095df32c92e17549c6f682c60b4a3a095f".to_owned()
            ),
            (
                398000,
                "e42cc647d6bd17d9016732e60392b2fe108a97fad5cc42d038ffdff643b38309".to_owned()
            ),
        ]
    );
}

#[test]
fn a_set_that_fails_part_way_leaves_no_files() {
    let dir = std::env::temp_dir().join(format!("swofty-iostore-partial-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut w = ContainerWriter::new("zzzz_swofty_P");
    w.add_file("F1Manager24/Content/a.ubulk", content(100_000, 1))
        .unwrap();
    w.add_file_later("F1Manager24/Content/b.ubulk", || {
        Err(crate::Error::Format("the disk is full".into()))
    })
    .unwrap();
    assert!(w.write_set(&dir, &PakWriter::new("../../../")).is_err());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn writes_the_companion_pak() {
    let dir = std::env::temp_dir().join(format!("swofty-iostore-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut w = ContainerWriter::new("zzzz_swofty_P");
    w.add_standalone_package(
        "F1Manager24/Content/Database/Volta.uasset",
        sample_package("/Game/Database/Volta", &[10], &[0]),
    )
    .unwrap();
    let mut pak = PakWriter::new("../../../");
    pak.add(
        "F1Manager24/Content/UIGameface/swofty/registry.json",
        b"{}".to_vec(),
    );
    let paths = w.write_set(&dir, &pak).unwrap();
    assert!(paths[0].ends_with("zzzz_swofty_P.utoc"));
    let c = Container::open(&paths[0], None).unwrap();
    assert_eq!(c.files().len(), 1);
    let p = PakReader::open(&paths[2], None).unwrap();
    assert_eq!(
        p.read("F1Manager24/Content/UIGameface/swofty/registry.json")
            .unwrap(),
        b"{}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

struct Options {
    zlib: bool,
    key: Option<AesKey>,
    perfect: bool,
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(data).unwrap();
    z.finish().unwrap()
}

fn perfect(ids: &[ChunkId]) -> (Vec<usize>, Vec<i32>) {
    let n = ids.len();
    let seeds_len = n.div_ceil(2).max(1);
    let mut buckets = vec![Vec::new(); seeds_len];
    for (i, id) in ids.iter().enumerate() {
        buckets[(hash_with_seed(0, id) % seeds_len as u64) as usize].push(i);
    }
    let mut order: Vec<usize> = (0..seeds_len).collect();
    order.sort_by_key(|&b| std::cmp::Reverse(buckets[b].len()));
    let mut seeds = vec![0i32; seeds_len];
    let mut slot_of = vec![usize::MAX; n];
    let mut free = vec![true; n];
    for &b in &order {
        if buckets[b].len() <= 1 {
            break;
        }
        let mut seed = 1u32;
        loop {
            let slots: Vec<usize> = buckets[b]
                .iter()
                .map(|&i| (hash_with_seed(seed, &ids[i]) % n as u64) as usize)
                .collect();
            let mut unique = slots.clone();
            unique.sort();
            unique.dedup();
            if unique.len() == slots.len() && slots.iter().all(|&s| free[s]) {
                for (&i, &s) in buckets[b].iter().zip(&slots) {
                    free[s] = false;
                    slot_of[i] = s;
                }
                seeds[b] = seed as i32;
                break;
            }
            seed += 1;
        }
    }
    for &b in &order {
        if buckets[b].len() == 1 {
            let s = free.iter().position(|&f| f).unwrap();
            free[s] = false;
            slot_of[buckets[b][0]] = s;
            seeds[b] = -(s as i32) - 1;
        }
    }
    (slot_of, seeds)
}

fn build(chunks: &[(ChunkId, &str, Vec<u8>)], o: &Options) -> (Vec<u8>, Vec<u8>) {
    const BS: usize = 0x1000;
    let ids: Vec<ChunkId> = chunks.iter().map(|c| c.0).collect();
    let (slot_of, seeds) = if o.perfect {
        perfect(&ids)
    } else {
        ((0..ids.len()).collect(), Vec::new())
    };
    let mut order = vec![0; ids.len()];
    for (i, &s) in slot_of.iter().enumerate() {
        order[s] = i;
    }
    let mut cas = Vec::new();
    let mut spans = vec![(0u64, 0u64); ids.len()];
    let mut blocks = Vec::new();
    let mut at = 0u64;
    for &i in &order {
        let data = &chunks[i].2;
        spans[i] = (at, data.len() as u64);
        for part in data.chunks(BS) {
            let (mut stored, method) = if o.zlib && part.len() > 100 {
                (zlib(part), 1u8)
            } else {
                (part.to_vec(), 0)
            };
            let len = stored.len();
            if let Some(k) = &o.key {
                stored.resize(align16(len), 0);
                k.encrypt(&mut stored).unwrap();
            }
            blocks.push((cas.len() as u64, len as u32, part.len() as u32, method));
            cas.extend_from_slice(&stored);
            cas.extend_from_slice(&[0xcc; 5]);
        }
        at += (data.len() as u64).div_ceil(BS as u64) * BS as u64;
    }

    let mut dir = Vec::new();
    put_string(&mut dir, "../../../F1Manager24/").unwrap();
    put_len(&mut dir, 2).unwrap();
    for v in [u32::MAX, 1, u32::MAX, u32::MAX, 0, u32::MAX, u32::MAX, 0] {
        put_u32(&mut dir, v);
    }
    put_len(&mut dir, chunks.len()).unwrap();
    for (i, slot) in slot_of.iter().enumerate() {
        let next = if i + 1 < chunks.len() {
            i as u32 + 1
        } else {
            u32::MAX
        };
        put_u32(&mut dir, i as u32 + 1);
        put_u32(&mut dir, next);
        put_u32(&mut dir, *slot as u32);
    }
    put_len(&mut dir, chunks.len() + 1).unwrap();
    put_string(&mut dir, "Content").unwrap();
    for c in chunks {
        put_string(&mut dir, c.1).unwrap();
    }
    if let Some(k) = &o.key {
        dir.resize(align16(dir.len()), 0);
        k.encrypt(&mut dir).unwrap();
    }

    let mut flags = FLAG_INDEXED;
    if o.zlib {
        flags |= FLAG_COMPRESSED;
    }
    if o.key.is_some() {
        flags |= FLAG_ENCRYPTED;
    }
    let mut toc = Vec::new();
    toc.extend_from_slice(TOC_MAGIC);
    toc.extend_from_slice(&[5, 0, 0, 0]);
    for v in [
        144,
        ids.len() as u32,
        blocks.len() as u32,
        12,
        o.zlib as u32,
        32,
        BS as u32,
        dir.len() as u32,
        1,
    ] {
        put_u32(&mut toc, v);
    }
    put_u64(&mut toc, 0x1234);
    toc.extend_from_slice(&[0; 16]);
    put_u8(&mut toc, flags);
    toc.extend_from_slice(&[0; 3]);
    put_u32(&mut toc, seeds.len() as u32);
    put_u64(&mut toc, u64::MAX);
    put_u32(&mut toc, 0);
    toc.resize(144, 0);
    for &i in &order {
        toc.extend_from_slice(&ids[i].0);
    }
    for &i in &order {
        toc.extend_from_slice(&spans[i].0.to_be_bytes()[3..]);
        toc.extend_from_slice(&spans[i].1.to_be_bytes()[3..]);
    }
    for s in &seeds {
        toc.extend_from_slice(&s.to_le_bytes());
    }
    for &(offset, c, u, m) in &blocks {
        toc.extend_from_slice(&offset.to_le_bytes()[..5]);
        toc.extend_from_slice(&c.to_le_bytes()[..3]);
        toc.extend_from_slice(&u.to_le_bytes()[..3]);
        toc.push(m);
    }
    if o.zlib {
        let mut name = [0u8; 32];
        name[..4].copy_from_slice(b"Zlib");
        toc.extend_from_slice(&name);
    }
    toc.extend_from_slice(&dir);
    for _ in &ids {
        toc.extend_from_slice(&[0; 33]);
    }
    (toc, cas)
}

fn chunks() -> Vec<(ChunkId, &'static str, Vec<u8>)> {
    (0..23u64)
        .map(|i| {
            let name: &'static str = Box::leak(format!("Asset{i}.uasset").into_boxed_str());
            let id = ChunkId::new(
                package_id(&format!("/Game/Asset{i}")),
                0,
                ChunkKind::ExportBundleData,
            );
            (id, name, content(i as usize * 1500 + 7, i as u8))
        })
        .collect()
}

#[test]
fn reads_compressed_encrypted_containers_through_the_perfect_hash() {
    for zlib in [false, true] {
        for key in [None, Some(key())] {
            for perfect in [false, true] {
                let chunks = chunks();
                let o = Options {
                    zlib,
                    key: key.clone(),
                    perfect,
                };
                let (toc, cas) = build(&chunks, &o);
                let c = Container::parse(&toc, Cursor::new(cas), key.as_ref()).unwrap();
                assert_eq!(c.has_perfect_hash(), perfect);
                assert_eq!(c.files().len(), chunks.len());
                for (id, name, data) in &chunks {
                    let path = format!("F1Manager24/Content/{name}");
                    assert_eq!(c.file(&path).unwrap().chunk, *id);
                    assert_eq!(&c.read(&path).unwrap(), data, "{path}");
                    if perfect {
                        assert!(c.perfect_slot(id).is_some());
                    }
                }
                assert!(c.find(&ChunkId::new(42, 0, ChunkKind::BulkData)).is_none());
            }
        }
    }
}

#[test]
fn refuses_an_encrypted_container_without_its_key() {
    let o = Options {
        zlib: true,
        key: Some(key()),
        perfect: true,
    };
    let (toc, cas) = build(&chunks(), &o);
    assert!(Container::parse(&toc, Cursor::new(cas.clone()), None).is_err());
    let err = Container::parse(&toc, Cursor::new(cas), Some(&AesKey::new([1; 32])))
        .unwrap_err()
        .to_string();
    assert!(err.contains("AES key"), "{err}");
}

#[test]
fn rejects_data_that_is_not_a_toc() {
    assert!(Container::parse(&[0; 200], Cursor::new(Vec::new()), None).is_err());
    let mut toc = Vec::new();
    toc.extend_from_slice(TOC_MAGIC);
    toc.push(9);
    toc.resize(144, 0);
    assert!(Container::parse(&toc, Cursor::new(Vec::new()), None).is_err());
}

#[test]
fn derives_store_entries_only_for_standalone_packages() {
    let p = sample_package("/Game/A", &[1, 2], &[0, 1]);
    let e = zen::Package::parse(&p).unwrap().standalone_store_entry().unwrap();
    assert_eq!((e.export_count, e.export_bundle_count), (2, 2));
}
