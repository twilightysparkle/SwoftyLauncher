use super::*;

const PAINT: &str = "eaid://f1_2026_vehicle_package/teams/mclaren/textures/mclaren_paint_d.tif.image";
const STREAMED: &[u8] = b"a/b.mipmaps";

fn head(width: u32, slices: u32) -> Vec<u8> {
    let mut head = vec![0u8; 40];
    for (at, v) in [
        (0, 2),
        (8, 70),
        (12, width),
        (16, width),
        (20, 1),
        (24, 1),
        (28, slices),
    ] {
        head[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    head
}

fn paint(width: u32, slices: u32, pixels: usize) -> Resource {
    surface(PAINT, &head(width, slices), &vec![7; pixels])
}

/// The pixel bytes left in the build, who was left out, and the addons whose short textures it still lists.
type Built = (usize, Vec<(String, Option<String>)>, Vec<String>);

/// Puts each addon's copy in turn over a stock 64x64 texture.
fn built(case: &str, copies: &[(&str, Resource)]) -> Built {
    let root = std::env::temp_dir().join(format!("swofty-erpshort-{case}-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(root.join("game")).unwrap();
    std::fs::write(root.join("game/a.erp"), archive(vec![paint(64, 1, 4096)])).unwrap();
    let game = root.join("game");
    let original = |rel: &str| game.join(rel);
    let mut b = ErpBuild::new(&original);
    for (i, (addon, copy)) in copies.iter().enumerate() {
        let file = format!("{i}.erp");
        std::fs::write(root.join(&file), archive(vec![copy.clone()])).unwrap();
        let put = erp_ops(&format!(
            r#"{{"schema_version":1,"ops":[{{"op":"put-resource","source":"{file}","erp":"a.erp","resource":"{PAINT}"}}]}}"#
        ))
        .remove(0);
        b.apply_for(&put, addon, &|s: &Source| Ok(s.resolve(&root)?))
            .unwrap();
    }
    let left = b
        .drop_short_textures()
        .unwrap()
        .into_iter()
        .map(|l| (l.origin, l.instead))
        .collect();
    let listed = b.short_written().into_iter().map(|t| t.addon).collect();
    let out = root.join("out");
    b.write(&out).unwrap();
    let pixels = match std::fs::read(out.join("a.erp")) {
        Ok(bytes) => data(&Erp::parse(&bytes).unwrap().resources[0])[1].len(),
        Err(_) => 4096,
    };
    std::fs::remove_dir_all(&root).ok();
    (pixels, left, listed)
}

fn out(origin: &str, instead: Option<&str>) -> (String, Option<String>) {
    (origin.to_owned(), instead.map(str::to_owned))
}

fn kept(pixels: usize) -> Built {
    (pixels, Vec::new(), Vec::new())
}

#[test]
fn a_texture_short_of_its_header_gives_way_to_the_games_own() {
    let found = built("short", &[("livery", paint(8096, 1, 10_920))]);
    assert_eq!(found, (4096, vec![out("livery", None)], Vec::new()));
}

#[test]
fn exact_longer_streamed_and_array_textures_stay() {
    assert_eq!(built("exact", &[("a", paint(128, 1, 16_384))]), kept(16_384));
    assert_eq!(built("longer", &[("a", paint(128, 1, 20_000))]), kept(20_000));
    let mut streamed = paint(32, 1, 1024);
    streamed.fragments.push(Fragment::new(
        *b"temp",
        STREAMED.len() as u64,
        0x10,
        STORED,
        STREAMED.to_vec(),
    ));
    streamed.hash = streamed.content_hash().unwrap();
    assert_eq!(built("streamed", &[("a", streamed)]), kept(1024));
    let array = built("array", &[("a (item)", paint(64, 51, 45 * 4096))]);
    assert_eq!(array, (45 * 4096, Vec::new(), vec!["a".to_owned()]));
}

#[test]
fn the_complete_copy_under_a_short_one_is_used() {
    let found = built(
        "lower",
        &[("fix", paint(128, 1, 16_384)), ("livery", paint(8096, 1, 10_920))],
    );
    assert_eq!(found, (16_384, vec![out("livery", Some("fix"))], Vec::new()));
}

#[test]
fn pixels_swapped_under_another_addons_larger_header_give_way_to_its_copy() {
    let root = std::env::temp_dir().join(format!("swofty-erpshort-swap-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.erp"), archive(vec![paint(64, 1, 4096)])).unwrap();
    std::fs::write(root.join("fix.erp"), archive(vec![paint(128, 1, 16_384)])).unwrap();
    std::fs::write(root.join("pixels.bin"), [7u8; 1000]).unwrap();
    let original = |rel: &str| root.join(rel);
    let mut b = ErpBuild::new(&original);
    for (addon, op) in [
        ("fix", r#""op":"put-resource","source":"fix.erp""#),
        (
            "livery",
            r#""op":"replace-resource","source":"pixels.bin","fragment":1"#,
        ),
    ] {
        let ops = erp_ops(&format!(
            r#"{{"schema_version":1,"ops":[{{{op},"erp":"a.erp","resource":"{PAINT}"}}]}}"#
        ));
        b.apply_for(&ops[0], addon, &|s: &Source| Ok(s.resolve(&root)?))
            .unwrap();
    }
    let left = b.drop_short_textures().unwrap();
    std::fs::remove_dir_all(&root).ok();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].origin, "livery");
    assert_eq!(left[0].instead.as_deref(), Some("fix"));
}

#[test]
fn two_short_copies_give_way_to_the_games_own() {
    let (pixels, left, _) = built(
        "both",
        &[("fix", paint(512, 1, 100)), ("livery", paint(8096, 1, 10_920))],
    );
    assert_eq!(pixels, 4096);
    assert_eq!(left, [out("livery", None), out("fix", None)]);
}

fn descriptor(path: &str) -> Vec<u8> {
    let mut out = vec![path.len() as u8];
    out.extend_from_slice(path.as_bytes());
    out.push(0);
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

#[test]
fn the_left_out_addons_mipmap_file_goes_with_its_texture() {
    let root = std::env::temp_dir().join(format!("swofty-erpshort-mips-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    for dir in ["fix", "livery"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
        std::fs::write(root.join(dir).join("paint.mipmaps"), dir).unwrap();
    }
    std::fs::write(root.join("livery/other.mipmaps"), "other").unwrap();
    std::fs::write(root.join("a.erp"), archive(vec![paint(64, 1, 4096)])).unwrap();
    let mut streamed = paint(8096, 1, 1000);
    let data = descriptor("cars/textures/paint.mipmaps");
    streamed
        .fragments
        .push(Fragment::new(*b"temp", data.len() as u64, 0x10, STORED, data));
    streamed.hash = streamed.content_hash().unwrap();
    std::fs::write(root.join("livery.erp"), archive(vec![streamed])).unwrap();
    let original = |rel: &str| root.join(rel);
    let mut b = ErpBuild::new(&original);
    let put = format!(r#"{{"op":"put-resource","source":"livery.erp","erp":"a.erp","resource":"{PAINT}"}}"#);
    for (addon, op) in [
        (
            "fix",
            r#"{"op":"add-mipmaps","source":"fix","target":"cars/textures"}"#,
        ),
        (
            "livery",
            r#"{"op":"add-mipmaps","source":"livery","target":"cars/textures"}"#,
        ),
        ("livery", put.as_str()),
    ] {
        let ops = erp_ops(&format!(r#"{{"schema_version":1,"ops":[{op}]}}"#));
        b.apply_for(&ops[0], addon, &|s: &Source| Ok(s.resolve(&root)?))
            .unwrap();
    }
    b.drop_short_textures().unwrap();
    let mips = b.take_mipmaps();
    assert_eq!(
        mips["cars/textures/paint.mipmaps"],
        root.join("fix/paint.mipmaps")
    );
    assert_eq!(
        mips["cars/textures/other.mipmaps"],
        root.join("livery/other.mipmaps")
    );
    std::fs::remove_dir_all(&root).ok();
}
