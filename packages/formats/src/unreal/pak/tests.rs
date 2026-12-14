use std::io::{Cursor, Write};

use super::*;
use crate::unreal::archive::{put_i32, put_len, put_string, put_u8, put_u32, put_u64};
use crate::unreal::{AesKey, align16};

const KEY: &str = "0x0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20";
const BLOCK: usize = 0x1000;

fn key() -> AesKey {
    AesKey::from_hex(KEY).unwrap()
}

fn content(n: usize, salt: u32) -> Vec<u8> {
    (0..n as u32)
        .map(|i| ((i / 7) ^ salt).wrapping_mul(31) as u8)
        .collect()
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(data).unwrap();
    z.finish().unwrap()
}

struct File<'a> {
    path: &'a str,
    data: Vec<u8>,
    zlib: bool,
    encrypted: bool,
}

fn file(path: &str, data: Vec<u8>, zlib: bool, encrypted: bool) -> File<'_> {
    File {
        path,
        data,
        zlib,
        encrypted,
    }
}

struct Stored {
    offset: u64,
    size: u64,
    method: u32,
    blocks: Vec<(u64, u64)>,
    flags: u8,
    block_size: u32,
}

fn record(out: &mut Vec<u8>, version: Version, s: &Stored, offset: u64, full: u64) {
    put_u64(out, offset);
    put_u64(out, s.size);
    put_u64(out, full);
    if version == Version::V8A {
        put_u8(out, s.method as u8);
    } else {
        put_u32(out, s.method);
    }
    if version == Version::V1 {
        put_u64(out, 0);
    }
    out.extend_from_slice(&[0xab; 20]);
    if version >= Version::V3 {
        if s.method != 0 {
            put_len(out, s.blocks.len()).unwrap();
            let base = if version >= Version::V5 { s.offset } else { 0 };
            for &(a, b) in &s.blocks {
                put_u64(out, a - base);
                put_u64(out, b - base);
            }
        }
        put_u8(out, s.flags);
        put_u32(out, s.block_size);
    }
}

fn store(out: &mut Vec<u8>, version: Version, f: &File, key: &AesKey) -> Stored {
    let offset = out.len() as u64;
    let method = u32::from(f.zlib);
    let mut parts: Vec<Vec<u8>> = if f.zlib {
        f.data.chunks(BLOCK).map(zlib).collect()
    } else {
        vec![f.data.clone()]
    };
    let n = if f.zlib { parts.len() } else { 0 };
    let header = version.header_size(f.zlib, n);
    let mut at = offset + header;
    let mut blocks = Vec::new();
    let mut size = 0;
    for p in &mut parts {
        let len = p.len() as u64;
        blocks.push((at, at + len));
        size += len;
        if f.encrypted {
            p.resize(align16(p.len()), 0);
            key.encrypt(p).unwrap();
        }
        at += p.len() as u64;
    }
    let s = Stored {
        offset,
        size,
        method,
        blocks: if f.zlib { blocks } else { Vec::new() },
        flags: if f.encrypted { FLAG_ENCRYPTED } else { 0 },
        block_size: if f.zlib { BLOCK as u32 } else { 0 },
    };
    let mut head = Vec::new();
    record(&mut head, version, &s, 0, f.data.len() as u64);
    assert_eq!(head.len() as u64, header);
    out.extend_from_slice(&head);
    for p in parts {
        out.extend_from_slice(&p);
    }
    s
}

fn footer(out: &mut Vec<u8>, version: Version, encrypted_index: bool, index_offset: u64, index_size: u64) {
    if version >= Version::V7 {
        out.extend_from_slice(&[0; 16]);
    }
    if version >= Version::V4 {
        put_u8(out, encrypted_index as u8);
    }
    put_u32(out, MAGIC);
    put_u32(out, version.major());
    put_u64(out, index_offset);
    put_u64(out, index_size);
    out.extend_from_slice(&[0; 20]);
    if version == Version::V9 {
        put_u8(out, 0);
    }
    for i in 0..version.method_slots() {
        let mut name = [0u8; 32];
        if i == 0 {
            name[..4].copy_from_slice(b"Zlib");
        }
        out.extend_from_slice(&name);
    }
}

fn seal(mut data: Vec<u8>, key: Option<&AesKey>) -> Vec<u8> {
    if let Some(key) = key {
        data.resize(align16(data.len()), 0);
        key.encrypt(&mut data).unwrap();
    }
    data
}

fn legacy(version: Version, mount: &str, files: &[File], index_key: Option<&AesKey>) -> Vec<u8> {
    let key = key();
    let mut out = vec![0xee; 5];
    let stored: Vec<Stored> = files.iter().map(|f| store(&mut out, version, f, &key)).collect();
    let mut index = Vec::new();
    put_string(&mut index, mount).unwrap();
    put_len(&mut index, files.len()).unwrap();
    for (f, s) in files.iter().zip(&stored) {
        put_string(&mut index, f.path).unwrap();
        record(&mut index, version, s, s.offset, f.data.len() as u64);
    }
    let index = seal(index, index_key);
    let index_offset = out.len() as u64;
    out.extend_from_slice(&index);
    footer(
        &mut out,
        version,
        index_key.is_some(),
        index_offset,
        index.len() as u64,
    );
    out
}

fn encode(s: &Stored, full: u64) -> Vec<u8> {
    let encrypted = s.flags & FLAG_ENCRYPTED != 0;
    let packed = (s.block_size >> 11) & 0x3f;
    let mut bits = 1 << 31 | 1 << 30 | 1 << 29 | s.method << 23 | (s.blocks.len() as u32) << 6;
    bits |= if packed << 11 == s.block_size {
        packed
    } else {
        0x3f
    };
    if encrypted {
        bits |= 1 << 22;
    }
    let mut out = Vec::new();
    put_u32(&mut out, bits);
    if packed << 11 != s.block_size {
        put_u32(&mut out, s.block_size);
    }
    put_u32(&mut out, s.offset as u32);
    put_u32(&mut out, full as u32);
    if s.method != 0 {
        put_u32(&mut out, s.size as u32);
    }
    if s.blocks.len() > 1 || (encrypted && !s.blocks.is_empty()) {
        for &(a, b) in &s.blocks {
            put_u32(&mut out, (b - a) as u32);
        }
    }
    out
}

fn modern(
    version: Version,
    mount: &str,
    files: &[File],
    listed: &[usize],
    index_key: Option<&AesKey>,
) -> Vec<u8> {
    let key = key();
    let mut out = Vec::new();
    let stored: Vec<Stored> = files.iter().map(|f| store(&mut out, version, f, &key)).collect();
    let mut encoded = Vec::new();
    let mut list = Vec::new();
    let mut at = Vec::new();
    for (i, (f, s)) in files.iter().zip(&stored).enumerate() {
        if listed.contains(&i) {
            at.push(-(list.len() as i32) - 1);
            record(&mut list, version, s, s.offset, f.data.len() as u64);
        } else {
            at.push(encoded.len() as i32);
            encoded.extend_from_slice(&encode(s, f.data.len() as u64));
        }
    }
    let mut dirs: std::collections::BTreeMap<String, Vec<(String, i32)>> = Default::default();
    for (f, &a) in files.iter().zip(&at) {
        let (d, n) = match f.path.rfind('/') {
            Some(i) => (&f.path[..=i], &f.path[i + 1..]),
            None => ("/", f.path),
        };
        dirs.entry(d.into()).or_default().push((n.into(), a));
    }
    dirs.entry("gone/".into())
        .or_default()
        .push(("deleted.txt".into(), i32::MIN));
    let mut dir = Vec::new();
    put_len(&mut dir, dirs.len()).unwrap();
    for (d, names) in &dirs {
        put_string(&mut dir, d).unwrap();
        put_len(&mut dir, names.len()).unwrap();
        for (n, a) in names {
            put_string(&mut dir, n).unwrap();
            put_i32(&mut dir, *a);
        }
    }
    let dir = seal(dir, index_key);
    let dir_offset = out.len() as u64;
    out.extend_from_slice(&dir);
    let mut index = Vec::new();
    put_string(&mut index, mount).unwrap();
    put_len(&mut index, files.len()).unwrap();
    put_u64(&mut index, 7);
    put_u32(&mut index, 0);
    put_u32(&mut index, 1);
    put_u64(&mut index, dir_offset);
    put_u64(&mut index, dir.len() as u64);
    index.extend_from_slice(&[0; 20]);
    put_len(&mut index, encoded.len()).unwrap();
    index.extend_from_slice(&encoded);
    put_len(&mut index, listed.len()).unwrap();
    index.extend_from_slice(&list);
    let index = seal(index, index_key);
    let index_offset = out.len() as u64;
    out.extend_from_slice(&index);
    footer(
        &mut out,
        version,
        index_key.is_some(),
        index_offset,
        index.len() as u64,
    );
    out
}

fn check(pak: &PakReader<Cursor<Vec<u8>>>, files: &[File], prefix: &str) {
    assert_eq!(pak.entries().len(), files.len());
    for f in files {
        let path = format!("{prefix}{}", f.path);
        let e = pak.entry(&path).unwrap_or_else(|| panic!("{path} is missing"));
        assert_eq!(e.encrypted, f.encrypted, "{path}");
        assert_eq!(e.compression.is_some(), f.zlib, "{path}");
        assert_eq!(pak.read(&path).unwrap(), f.data, "{path}");
    }
}

fn sample_files() -> Vec<File<'static>> {
    vec![
        file(
            "F1Manager24/Content/UIGameface/js/a.js",
            content(1000, 1),
            false,
            false,
        ),
        file(
            "F1Manager24/Content/UIGameface/js/big.js",
            content(3 * BLOCK + 77, 2),
            true,
            false,
        ),
        file("F1Manager24/Content/secret.bin", content(333, 3), false, true),
        file(
            "F1Manager24/Content/secret_packed.bin",
            content(2 * BLOCK + 5, 4),
            true,
            true,
        ),
        file("root.txt", content(BLOCK - 1, 5), true, false),
    ]
}

#[test]
fn reads_legacy_paks_of_every_version() {
    for version in [
        Version::V1,
        Version::V2,
        Version::V3,
        Version::V4,
        Version::V5,
        Version::V6,
        Version::V7,
        Version::V8A,
        Version::V8B,
        Version::V9,
    ] {
        let files: Vec<File> = sample_files()
            .into_iter()
            .filter(|f| version >= Version::V3 || (!f.zlib && !f.encrypted))
            .collect();
        let data = legacy(version, "../../../", &files, None);
        let pak = PakReader::new(Cursor::new(data), Some(&key())).unwrap();
        assert_eq!(pak.version, version);
        assert_eq!(pak.mount, "../../../");
        check(&pak, &files, "");
    }
}

#[test]
fn reads_an_encrypted_legacy_index_with_a_deep_mount() {
    let files = sample_files();
    let data = legacy(Version::V4, "../../../Engine/", &files, Some(&key()));
    assert!(PakReader::new(Cursor::new(data.clone()), None).is_err());
    let pak = PakReader::new(Cursor::new(data), Some(&key())).unwrap();
    assert!(pak.encrypted_index);
    check(&pak, &files, "Engine/");
    assert!(pak.entry("../../../Engine/root.txt").is_some());
    assert!(pak.entry("/engine/ROOT.TXT").is_some());
}

#[test]
fn reads_encoded_entries_and_the_full_directory_index() {
    for version in [Version::V10, Version::V11] {
        for index_key in [None, Some(key())] {
            let files = sample_files();
            let data = modern(version, "../../../", &files, &[2], index_key.as_ref());
            let pak = PakReader::new(Cursor::new(data), Some(&key())).unwrap();
            assert_eq!(pak.version, version);
            check(&pak, &files, "");
        }
    }
}

#[test]
fn reports_a_wrong_key() {
    let files = sample_files();
    let data = modern(Version::V11, "../../../", &files, &[], Some(&key()));
    let wrong = AesKey::new([9; 32]);
    let err = PakReader::new(Cursor::new(data), Some(&wrong))
        .unwrap_err()
        .to_string();
    assert!(err.contains("AES key"), "{err}");
}

#[test]
fn rejects_data_that_is_not_a_pak() {
    assert!(PakReader::new(Cursor::new(vec![0; 300]), None).is_err());
    assert!(PakReader::new(Cursor::new(Vec::new()), None).is_err());
}

#[test]
fn writes_a_v11_pak_it_reads_back() {
    let mut w = PakWriter::new("../../../");
    w.add(
        "F1Manager24/Content/UIGameface/js/project/main.js",
        b"old".to_vec(),
    );
    w.add(
        "F1Manager24/Content/UIGameface/swofty/registry.json",
        b"{}".to_vec(),
    );
    w.add(
        "/F1Manager24/Content/UIGameface/img/Montréal.svg",
        content(5000, 9),
    );
    w.add("readme.txt", Vec::new());
    w.add(
        "f1manager24/content/uigameface/js/project/MAIN.js",
        b"new".to_vec(),
    );
    assert_eq!(w.len(), 4);
    let data = w.to_bytes().unwrap();

    let pak = PakReader::new(Cursor::new(data.clone()), None).unwrap();
    assert_eq!(pak.version, Version::V11);
    assert!(!pak.encrypted_index);
    assert_eq!(pak.mount, "../../../");
    assert_eq!(pak.entries().len(), 4);
    assert_eq!(
        pak.read("F1Manager24/Content/UIGameface/js/project/main.js")
            .unwrap(),
        b"new"
    );
    assert_eq!(
        pak.read("../../../F1Manager24/Content/UIGameface/img/Montréal.svg")
            .unwrap(),
        content(5000, 9)
    );
    assert_eq!(pak.read("readme.txt").unwrap(), b"");
    assert!(pak.read("F1Manager24/Content/missing.js").is_err());

    let tail = &data[data.len() - 221..];
    let mut r = crate::bytes::Reader::new(tail, 17);
    assert_eq!(r.u32().unwrap(), MAGIC);
    assert_eq!(r.u32().unwrap(), 11);
    let index_offset = r.u64().unwrap() as usize;
    let index_size = r.u64().unwrap() as usize;
    let hash: [u8; 20] = r.array().unwrap();
    let index = &data[index_offset..index_offset + index_size];
    let want: [u8; 20] = sha1::Sha1::digest(index).into();
    assert_eq!(hash, want);
    assert!(tail[61..].iter().all(|&b| b == 0));
}

#[test]
fn writes_the_path_hashes_and_every_parent_directory() {
    use crate::bytes::Reader;
    use crate::unreal::archive::{count, i32, string};

    let mut w = PakWriter::new("../../../");
    w.add("A/B/c.txt", b"c".to_vec());
    w.add("A/d.txt", b"d".to_vec());
    w.add("e.txt", b"e".to_vec());
    let data = w.to_bytes().unwrap();
    let tail = &data[data.len() - 221..];
    let mut r = Reader::new(tail, 25);
    let index_offset = r.u64().unwrap() as usize;
    let mut r = Reader::new(&data, index_offset);
    assert_eq!(string(&mut r).unwrap(), "../../../");
    assert_eq!(i32(&mut r).unwrap(), 3);
    let seed = r.u64().unwrap();
    assert_eq!(r.u32().unwrap(), 1);
    let hashes_offset = r.u64().unwrap() as usize;
    r.u64().unwrap();
    r.take(20).unwrap();
    assert_eq!(r.u32().unwrap(), 1);
    let dir_offset = r.u64().unwrap() as usize;

    let mut h = Reader::new(&data, hashes_offset);
    let n = count(&mut h, 12).unwrap();
    let mut got = Vec::new();
    for _ in 0..n {
        got.push((h.u64().unwrap(), i32(&mut h).unwrap()));
    }
    assert_eq!(h.u32().unwrap(), 0);
    assert_eq!(got[0].0, fnv64_path("A/B/c.txt", seed));
    assert_eq!(got[2].0, fnv64_path("e.txt", seed));

    let mut d = Reader::new(&data, dir_offset);
    let n = count(&mut d, 1).unwrap();
    let mut dirs = Vec::new();
    for _ in 0..n {
        let dir = string(&mut d).unwrap();
        let files = count(&mut d, 1).unwrap();
        let mut names = Vec::new();
        for _ in 0..files {
            names.push(string(&mut d).unwrap());
            i32(&mut d).unwrap();
        }
        dirs.push((dir, names));
    }
    assert_eq!(
        dirs,
        [
            ("/".to_string(), vec!["e.txt".to_string()]),
            ("A/".to_string(), vec!["d.txt".to_string()]),
            ("A/B/".to_string(), vec!["c.txt".to_string()]),
        ]
    );
}

#[test]
fn hashes_paths_like_unreal() {
    assert_eq!(
        fnv64_path("minimapBahrainBackground.svg", 0xba72_b38c),
        0x8e74_fc2e_2b16_c83b
    );
}

#[test]
fn rejects_paths_a_pak_cannot_hold() {
    let mut w = PakWriter::new("../../../");
    w.add("A/../b.txt", b"x".to_vec());
    assert!(w.to_bytes().is_err());
    let mut w = PakWriter::new("../../../");
    w.add("A/", b"x".to_vec());
    assert!(w.to_bytes().is_err());
}

use sha1::Digest;
