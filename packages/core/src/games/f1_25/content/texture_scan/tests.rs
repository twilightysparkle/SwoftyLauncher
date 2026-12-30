use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, MAGIC, Resource, STORED};

use super::*;

fn archive(pixels: usize) -> Vec<u8> {
    let mut head = vec![0u8; 40];
    for (at, v) in [(0, 2u32), (8, 52), (12, 64), (16, 64), (20, 1), (24, 1), (28, 1)] {
        head[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    let fragment = |data: Vec<u8>| Fragment::new(*b"temp", data.len() as u64, 0, STORED, data);
    let mut kind = [0u8; 16];
    kind[..13].copy_from_slice(b"GfxSurfaceRes");
    let mut header = [0u8; HEADER_LEN];
    header[..4].copy_from_slice(MAGIC);
    header[4..8].copy_from_slice(&4u32.to_le_bytes());
    let mut erp = Erp {
        header,
        version: 4,
        resources: vec![Resource {
            name: "eaid://a.tif.image".into(),
            kind,
            unk: vec![0; 6],
            fragments: vec![fragment(head), fragment(vec![0; pixels])],
            hash: [0; 16],
        }],
    };
    erp.to_bytes().unwrap()
}

#[test]
fn a_short_texture_is_found_until_its_file_is_replaced() {
    let dir = std::env::temp_dir().join(format!("swofty-texture-scan-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let store = Store::new(dir.clone());
    let at = store.addon_dir("a.addon").join("kit/helmet.erp");
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(&at, archive(2047)).unwrap();
    std::fs::write(at.with_file_name("._helmet.erp"), archive(2047)).unwrap();
    let ids = ["a.addon".to_owned()];
    assert_eq!(known_short_textures(&store, &ids), Vec::new());
    for _ in 0..2 {
        let found = short_textures(&store, &ids);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            (found[0].file.as_str(), found[0].have, found[0].need),
            ("kit/helmet.erp", 2047, 2048)
        );
        assert_eq!(found[0].fault, TextureFault::Short);
        assert_eq!(known_short_textures(&store, &ids), found);
    }
    std::fs::write(&at, archive(2048)).unwrap();
    assert_eq!(short_textures(&store, &ids), Vec::new());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_read_ends_when_an_addon_is_about_to_change() {
    let dir = std::env::temp_dir().join(format!("swofty-texture-interrupt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("helmet.erp");
    std::fs::write(&path, archive(2047)).unwrap();
    assert!(read(&path, &dir, &|| true).is_none());
    assert_eq!(read(&path, &dir, &|| false).map(|s| s.len()), Some(1));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_texture_a_build_left_out_is_not_warned_about_again_for_that_profile() {
    let dir = std::env::temp_dir().join(format!("swofty-texture-left-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let store = Store::new(dir.clone());
    let at = store.addon_dir("a.addon").join("kit/helmet.erp");
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(&at, archive(2047)).unwrap();
    let overlay = store.overlay_dir("p", "h");
    let left = LeftOut {
        erp: "a.erp".into(),
        resource: "eaid://a.tif.image".into(),
        origin: "a.addon (kit)".into(),
        instead: None,
    };
    save_built(&overlay, &[left], &|_| "Addon".to_owned(), Vec::new());
    std::fs::write(overlay.join(crate::build::PLAN_FILE), "{}").unwrap();
    let ids = ["a.addon".to_owned()];
    let build = crate::games::def(swofty_addon::game::GameId::F1_25)
        .build
        .expect("F1 25 builds");
    assert_eq!(build.short_textures(&store, "p", &ids), Vec::new());
    assert_eq!(build.known_short_textures(&store, "p", &ids), Vec::new());
    assert_eq!(build.short_textures(&store, "other", &ids).len(), 1);
    let mut warnings = vec![
        "incomplete texture: Addon: a.tif.image in kit/helmet.erp: 2047".to_owned(),
        "incomplete texture: Addon: b.tif.image in kit/helmet.erp: 2047".to_owned(),
    ];
    drop_left_out_warnings(&overlay, &mut warnings);
    assert_eq!(warnings.len(), 1);
    std::fs::remove_dir_all(&dir).ok();
}
