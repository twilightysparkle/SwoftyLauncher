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
    assert_eq!(read(&path, &dir, &|| false).map(|f| f.short.len()), Some(1));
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

fn binding_archive(bindings: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut kind = [0u8; 16];
    kind[..13].copy_from_slice(b"GfxMatBindRes");
    let mut header = [0u8; HEADER_LEN];
    header[..4].copy_from_slice(MAGIC);
    header[4..8].copy_from_slice(&4u32.to_le_bytes());
    let mut erp = Erp {
        header,
        version: 4,
        resources: bindings
            .iter()
            .map(|(name, data)| Resource {
                name: (*name).into(),
                kind,
                unk: vec![0; 6],
                fragments: vec![Fragment::new(
                    *b"temp",
                    data.len() as u64,
                    0,
                    STORED,
                    data.clone(),
                )],
                hash: [0; 16],
            })
            .collect(),
    };
    erp.to_bytes().unwrap()
}

fn slots(names: &[&str]) -> Vec<u8> {
    let pairs: Vec<(String, String)> = names
        .iter()
        .map(|n| ((*n).to_owned(), format!("eaid://{n}.material")))
        .collect();
    emb::write(&pairs)
}

#[test]
fn a_car_binding_without_a_body_slot_is_named_by_its_car() {
    let dir = std::env::temp_dir().join(format!("swofty-binding-scan-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let store = Store::new(dir.clone());
    let at = store.addon_dir("a.addon").join("cars/two.erp");
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    let bytes = binding_archive(&[
        (
            "eaid://p/teams/good/idf/good.emb?context=1",
            slots(&["body", "wing"]),
        ),
        ("eaid://p/teams/bare/idf/bare.emb?context=1", slots(&["wing"])),
        ("eaid://p/teams/bare/idf/bare.emb?context=30", slots(&["wing"])),
        ("eaid://p/teams/odd/idf/odd.emb?context=1", vec![1, 2, 3]),
        ("eaid://p/teams/bare/idf/wheel.emb?context=1", slots(&["rim"])),
        ("eaid://p/helmets/idf/helmets.emb?context=1", slots(&["shell"])),
    ]);
    std::fs::write(&at, bytes).unwrap();
    let ids = ["a.addon".to_owned()];
    assert_eq!(known_car_bindings(&store, &ids), Vec::new());
    short_textures(&store, &ids);
    let expected = CarBindings {
        addon: "a.addon".into(),
        cars: vec!["bare".into()],
        unread: 1,
    };
    assert_eq!(known_car_bindings(&store, &ids), vec![expected]);
    std::fs::write(
        &at,
        binding_archive(&[("eaid://p/teams/bare/idf/bare.emb?context=1", slots(&["body"]))]),
    )
    .unwrap();
    short_textures(&store, &ids);
    assert_eq!(known_car_bindings(&store, &ids), Vec::new());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_binding_over_the_limit_is_unreadable() {
    let dir = std::env::temp_dir().join(format!("swofty-binding-limit-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let store = Store::new(dir.clone());
    let at = store.addon_dir("a.addon").join("car.erp");
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    let mut big = slots(&["wing"]);
    big.resize(MAX_BINDING as usize + 1, 0);
    let bytes = binding_archive(&[("eaid://p/teams/big/idf/big.emb?context=1", big)]);
    std::fs::write(&at, bytes).unwrap();
    let ids = ["a.addon".to_owned()];
    short_textures(&store, &ids);
    let expected = CarBindings {
        addon: "a.addon".into(),
        cars: Vec::new(),
        unread: 1,
    };
    assert_eq!(known_car_bindings(&store, &ids), vec![expected]);
    std::fs::remove_dir_all(&dir).ok();
}
