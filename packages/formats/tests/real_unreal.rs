use std::path::{Path, PathBuf};

use swofty_formats::unreal::iostore::{
    ChunkId, ChunkKind, Container, ContainerWriter, package_id, package_name,
};
use swofty_formats::unreal::pak::{PakReader, PakWriter, Version};
use swofty_formats::unreal::zen::Package;
use swofty_formats::unreal::{AesKey, Compression};

const SQLITE: &[u8] = b"SQLite format 3\0";

fn paks() -> Option<(PathBuf, AesKey)> {
    let Some(dir) = std::env::var_os("F1M_GAME_DIR") else {
        eprintln!("F1M_GAME_DIR is not set; skipping");
        return None;
    };
    let Some(key) = std::env::var_os("F1M_AES_KEY") else {
        eprintln!("F1M_AES_KEY is not set; skipping");
        return None;
    };
    let key = AesKey::from_hex(&key.to_string_lossy()).expect("F1M_AES_KEY is 64 hex digits");
    Some((PathBuf::from(dir).join("F1Manager24/Content/Paks"), key))
}

fn samples() -> Option<PathBuf> {
    match std::env::var_os("F1M_SAMPLES_DIR") {
        Some(d) => Some(PathBuf::from(d)),
        None => {
            eprintln!("F1M_SAMPLES_DIR is not set; skipping");
            None
        }
    }
}

fn with_ext(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == ext))
        .collect();
    out.sort();
    out
}

fn container_with(dir: &Path, key: &AesKey, path: &str) -> Container {
    for utoc in with_ext(dir, "utoc") {
        let c = Container::open(&utoc, Some(key)).unwrap();
        if c.file(path).is_some() {
            return c;
        }
    }
    panic!("no container holds {path}");
}

fn volta_container(dir: &Path, key: &AesKey) -> Container {
    container_with(dir, key, "F1Manager24/Content/Database/Volta.uasset")
}

#[test]
fn opens_every_stock_pak() {
    let Some((dir, key)) = paks() else { return };
    let mut total = 0;
    for path in with_ext(&dir, "pak") {
        let pak = PakReader::open(&path, Some(&key)).unwrap();
        assert_eq!(pak.version, Version::V11, "{}", path.display());
        assert!(pak.encrypted_index, "{}", path.display());
        total += pak.entries().len();
        assert!(PakReader::open(&path, None).is_err());
    }
    assert!(total > 9000, "{total} entries");
}

#[test]
fn reads_compressed_encrypted_stock_files() {
    let Some((dir, key)) = paks() else { return };
    let pak = PakReader::open(&dir.join("pakchunk0-Windows.pak"), Some(&key)).unwrap();
    let pick = |ext: &str, n: usize| -> Vec<&swofty_formats::unreal::pak::Entry> {
        pak.entries()
            .iter()
            .filter(|e| e.path.contains("/UIGameface/") && e.path.ends_with(ext))
            .take(n)
            .collect()
    };
    let scripts = pick(".js", 40);
    let images = pick(".png", 20);
    assert!(!scripts.is_empty() && !images.is_empty());
    let mut oodle = 0;
    for e in scripts.iter().chain(&images) {
        let data = pak
            .read_entry(e)
            .unwrap_or_else(|err| panic!("{}: {err}", e.path));
        assert_eq!(data.len() as u64, e.uncompressed_size, "{}", e.path);
        if e.path.ends_with(".png") {
            assert!(data.starts_with(b"\x89PNG"), "{}", e.path);
        } else {
            assert!(std::str::from_utf8(&data).is_ok(), "{} is not UTF-8", e.path);
        }
        oodle += (e.compression == Some(Compression::Oodle)) as usize;
    }
    assert!(oodle > 0, "no Oodle entries among the files read");
}

#[test]
fn opens_every_stock_container_and_finds_its_chunks() {
    let Some((dir, key)) = paks() else { return };
    let mut files = 0;
    let mut checked = 0;
    for utoc in with_ext(&dir, "utoc") {
        let c = Container::open(&utoc, Some(&key)).unwrap();
        for (i, id) in c.chunk_ids().iter().enumerate() {
            assert_eq!(c.find(id), Some(i), "{}: chunk {i}", utoc.display());
        }
        for f in c.files() {
            if f.chunk.kind() != Some(ChunkKind::ExportBundleData) || f.path.contains("/Plugins/") {
                continue;
            }
            let name = package_name(&f.path).unwrap();
            assert_eq!(f.chunk.id(), package_id(&name), "{}", f.path);
            checked += 1;
        }
        files += c.files().len();
    }
    assert!(
        files > 70_000 && checked > 60_000,
        "{files} files, {checked} package ids checked"
    );
}

#[test]
fn reads_the_global_container() {
    let Some((dir, key)) = paks() else { return };
    let c = Container::open(&dir.join("global.utoc"), Some(&key)).unwrap();
    let id = c.chunk_ids()[0];
    assert_eq!(id.kind(), Some(ChunkKind::ScriptObjects));
    assert!(!c.read_chunk(&id).unwrap().is_empty());
}

#[test]
fn reads_stock_volta_and_its_store_entry() {
    let Some((dir, key)) = paks() else { return };
    let c = volta_container(&dir, &key);
    let data = c.read_package("/Game/Database/Volta").unwrap();
    let i = c
        .find(&ChunkId::new(
            package_id("/Game/Database/Volta"),
            0,
            ChunkKind::ExportBundleData,
        ))
        .unwrap();
    let hash = blake3::hash(&data);
    assert_eq!(&c.chunk_hashes()[i][..20], &hash.as_bytes()[..20]);

    let p = Package::parse(&data).unwrap();
    assert_eq!(p.name, "/Game/Database/Volta");
    let at = p.find_byte_array(0, SQLITE).unwrap().unwrap();
    let db = p.byte_array(0, at).unwrap();
    assert!(db.len() > 3_000_000);
    let entry = c.store_entry(package_id(&p.name)).unwrap().unwrap();
    assert_eq!(entry.export_count as usize, p.exports().len());
    assert_eq!(entry.export_bundle_count as usize, p.export_bundle_count());
    assert_eq!(p.standalone_store_entry().unwrap(), entry);
}

#[test]
fn reads_stock_race_track_data() {
    let Some((dir, key)) = paks() else { return };
    let path = "F1Manager24/Content/RaceSim/RaceTrackDataAsset.uasset";
    let c = container_with(&dir, &key, path);
    let data = c.read_package("/Game/RaceSim/RaceTrackDataAsset").unwrap();
    assert_eq!(data, c.read(path).unwrap());
    let p = Package::parse(&data).unwrap();
    assert_eq!(p.name, "/Game/RaceSim/RaceTrackDataAsset");
    assert_eq!(p.exports().len(), 1);
    let export = p.export_data(0).unwrap();
    assert_eq!(export.len() as u64, p.exports()[0].serial_size);
    assert_eq!(p.header_size + export.len(), data.len());
}

#[test]
fn rebuilds_volta_with_a_new_database() {
    let Some((dir, key)) = paks() else { return };
    let c = volta_container(&dir, &key);
    let data = c.read_package("/Game/Database/Volta").unwrap();
    let p = Package::parse(&data).unwrap();
    let at = p.find_byte_array(0, SQLITE).unwrap().unwrap();
    let mut db = p.byte_array(0, at).unwrap().to_vec();
    db.extend_from_slice(&[0x5a; 4096 * 3]);
    let patched = p.replace_byte_array(0, at, &db).unwrap();
    let entry = c.store_entry(package_id(&p.name)).unwrap().unwrap();

    let mut w = ContainerWriter::new("zzzz_swofty_P");
    w.add_package(
        "F1Manager24/Content/Database/Volta.uasset",
        patched.clone(),
        entry.clone(),
    )
    .unwrap();
    let out = std::env::temp_dir().join(format!("swofty-real-volta-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let mut pak = PakWriter::new("../../../");
    pak.add(
        "F1Manager24/Content/UIGameface/swofty/registry.json",
        b"{}".to_vec(),
    );
    let [utoc, _, pak_path] = w.write_set(&out, &pak).unwrap();

    let back = Container::open(&utoc, None).unwrap();
    let read = back
        .read("../../../F1Manager24/Content/Database/Volta.uasset")
        .unwrap();
    assert_eq!(read, patched);
    let q = Package::parse(&read).unwrap();
    assert_eq!(q.byte_array(0, at).unwrap(), db);
    assert_eq!(
        back.store_entry(package_id("/Game/Database/Volta")).unwrap(),
        Some(entry)
    );
    assert_eq!(PakReader::open(&pak_path, None).unwrap().entries().len(), 1);
    std::fs::remove_dir_all(&out).unwrap();
}

#[test]
fn reads_the_sepang_sample() {
    let Some(dir) = samples() else { return };
    let base = dir.join("sepang/SepangReplaceBahrain/SepangMod_1109_P");
    let c = Container::open(&base.with_extension("utoc"), None).unwrap();
    assert_eq!(c.files().len(), 452);
    assert!(!c.has_perfect_hash());
    for (i, id) in c.chunk_ids().iter().enumerate() {
        let data = c.read_chunk(id).unwrap();
        assert_eq!(
            &c.chunk_hashes()[i][..20],
            &blake3::hash(&data).as_bytes()[..20],
            "chunk {i}"
        );
    }
    let header = c.header().unwrap();
    assert_eq!(header.packages.len(), 333);
    let volta = c.read("F1Manager24/Content/Database/Volta.uasset").unwrap();
    let p = Package::parse(&volta).unwrap();
    let at = p.find_byte_array(0, SQLITE).unwrap().unwrap();
    assert_eq!(p.byte_array(0, at).unwrap().len(), 3_649_536);
    assert_eq!(
        header.entry(package_id("/Game/Database/Volta")).cloned(),
        Some(p.standalone_store_entry().unwrap())
    );
    for f in c.files() {
        if f.chunk.kind() == Some(ChunkKind::ExportBundleData) {
            Package::parse(&c.read_chunk(&f.chunk).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", f.path));
        }
    }

    let pak = PakReader::open(&base.with_extension("pak"), None).unwrap();
    assert_eq!(pak.version, Version::V11);
    assert_eq!(pak.entries().len(), 10);
    for e in pak.entries() {
        assert!(pak.read_entry(e).unwrap().starts_with(b"<svg"), "{}", e.path);
    }
}

#[test]
fn reads_the_broadcast_v3_paks() {
    let Some(dir) = samples() else { return };
    let paks = dir.join("broadcast/F1M24-2026 Broadcast Graphics");
    let extracted = dir.join("broadcast-x");
    let mut compared = 0;
    for path in with_ext(&paks, "pak") {
        let pak = PakReader::open(&path, None).unwrap();
        assert_eq!(pak.version, Version::V3, "{}", path.display());
        let stem = path.file_stem().unwrap();
        for e in pak.entries() {
            let data = pak
                .read_entry(e)
                .unwrap_or_else(|err| panic!("{}: {err}", e.path));
            assert_eq!(data.len() as u64, e.uncompressed_size);
            if let Ok(want) = std::fs::read(extracted.join(stem).join(&e.path)) {
                assert_eq!(data, want, "{}", e.path);
                compared += 1;
            }
        }
    }
    assert!(compared > 50, "{compared} files compared");
}

#[test]
fn renames_a_stock_level_like_the_track_lane_reference() {
    let Some((dir, key)) = paks() else { return };
    let Some(reference) = std::env::var_os("F1M_RENAME_REFERENCE") else {
        eprintln!("F1M_RENAME_REFERENCE is not set; skipping");
        return;
    };
    let path = "F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap";
    let stock = container_with(&dir, &key, path).read(path).unwrap();
    let p = Package::parse(&stock).unwrap();
    let renamed = p.rename("/Game/Circuits/Sochi/Lvl_Sochi").unwrap();
    assert!(
        renamed == std::fs::read(reference).unwrap(),
        "the rename differs from the reference"
    );
    let q = Package::parse(&renamed).unwrap();
    assert_eq!(q.name, "/Game/Circuits/Sochi/Lvl_Sochi");
    assert_eq!(q.exports().len(), p.exports().len());
    assert_eq!(q.rename("/Game/Circuits/Bahrain/Lvl_Bahrain").unwrap(), stock);
}
