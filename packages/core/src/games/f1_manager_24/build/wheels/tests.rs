use serde_json::json;
use swofty_formats::unreal::cityhash::name_id;
use swofty_formats::unreal::iostore::{Container, ContainerWriter, StoreEntry, package_id};
use swofty_formats::unreal::pak::PakWriter;
use swofty_formats::unreal::zen::Package as Zen;

use super::mesh::{self, Bounds, Hub};
use super::*;
use crate::games::f1_manager_24::build::MOUNT;
use crate::games::f1_manager_24::car_data::tests::{
    Data, Game24, car_names, entry, record, table as cars, zen_hashed,
};
use crate::games::f1_manager_24::car_data::{self, CarData};

const YEAR: u32 = 2022;
const NEW: &str = "/Game/Swofty/Seasons/2022/Cars/Wheels";

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

struct Ex {
    name: &'static str,
    outer: Option<usize>,
    public: bool,
    data: Vec<u8>,
}

fn path_of(exports: &[Ex], i: usize) -> String {
    match exports[i].outer {
        Some(o) => format!("{}/{}", path_of(exports, o), exports[i].name),
        None => exports[i].name.to_owned(),
    }
}

/// A cooked package as UE 5.1 writes them, with the exports `exports` (a public one has its path's hash), the imported
/// public export hashes `hashes` and the names `others` beside the package's and the exports'.
fn package(name: &str, exports: &[Ex], hashes: &[u64], others: &[&str]) -> Vec<u8> {
    let mut names = vec![name.to_owned()];
    names.extend(exports.iter().map(|e| e.name.to_owned()));
    names.extend(others.iter().map(|n| (*n).to_owned()));
    let mut map = Vec::new();
    put_u32(&mut map, names.len() as u32);
    put_u32(&mut map, names.iter().map(String::len).sum::<usize>() as u32);
    put_u64(&mut map, 0xc164_0000);
    for n in &names {
        put_u64(
            &mut map,
            swofty_formats::unreal::cityhash::city_hash64(n.to_lowercase().as_bytes()),
        );
    }
    for n in &names {
        map.extend_from_slice(&(n.len() as u16).to_be_bytes());
    }
    for n in &names {
        map.extend_from_slice(n.as_bytes());
    }
    let n = exports.len();
    let hashes_at = 44 + map.len();
    let imports_at = hashes_at + 8 * hashes.len();
    let exports_at = imports_at + 8;
    let entries_at = exports_at + 72 * n;
    let graph_at = entries_at + 16 * n;
    let header_size = graph_at + 32 + 4;
    let mut out = Vec::new();
    for v in [0, header_size as u32, 0, 0, 0x8000_2200, 0x300] {
        put_u32(&mut out, v);
    }
    for v in [hashes_at, imports_at, exports_at, entries_at, graph_at] {
        put_u32(&mut out, v as u32);
    }
    out.extend_from_slice(&map);
    for &h in hashes {
        put_u64(&mut out, h);
    }
    put_u64(&mut out, 0x4000_0000_0000_0001);
    let mut at = 0x300u64;
    for (i, e) in exports.iter().enumerate() {
        put_u64(&mut out, at);
        put_u64(&mut out, e.data.len() as u64);
        put_u32(&mut out, i as u32 + 1);
        put_u32(&mut out, 0);
        put_u64(&mut out, e.outer.map_or(u64::MAX, |o| o as u64));
        put_u64(&mut out, 0x4000_0000_0000_0001);
        put_u64(&mut out, u64::MAX);
        put_u64(&mut out, 0x4000_0000_0000_0002);
        put_u64(
            &mut out,
            if e.public {
                name_id(&path_of(exports, i))
            } else {
                0
            },
        );
        put_u32(&mut out, 0xb);
        put_u32(&mut out, 0);
        at += e.data.len() as u64;
    }
    for command in [0u32, 1] {
        for i in 0..n as u32 {
            put_u32(&mut out, i);
            put_u32(&mut out, command);
        }
    }
    for (serial, first) in [(0u64, 0u32), (0, n as u32)] {
        put_u64(&mut out, serial);
        put_u32(&mut out, first);
        put_u32(&mut out, n as u32);
    }
    put_u32(&mut out, 0);
    assert_eq!(out.len(), header_size);
    for e in exports {
        out.extend_from_slice(&e.data);
    }
    out
}

/// One LOD's buffers as the engine writes them (before the index buffers): positions on rings of `radii` about the hub
/// axis, tangent frames pointing around and out, and UVs. `high` picks 16-bit tangent frames.
fn lod(count: usize, hub: Hub, radii: &[f32], high: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for v in [12, count as u32, 12, count as u32] {
        put_u32(&mut out, v);
    }
    let mut frames = Vec::new();
    for i in 0..count {
        let r = radii[i % radii.len()];
        let angle = i as f32 * 0.7;
        let (c, s) = (angle.cos(), angle.sin());
        let along = ((i % 5) as f32 - 2.0) * 3.0 + 19.0;
        let p = match hub {
            Hub::Y => [r * c, along, r * s],
            Hub::Z => [r * c, r * s, along],
        };
        for x in p {
            out.extend_from_slice(&x.to_le_bytes());
        }
        let (n, t) = match hub {
            Hub::Y => ([c * 0.6, 0.8, s * 0.6], [-s, 0.0, c]),
            Hub::Z => ([c * 0.6, s * 0.6, 0.8], [-s, c, 0.0]),
        };
        frames.push((t, n));
    }
    out.extend_from_slice(&[0xaa, 0xbb]);
    for v in [2, count as u32, 0, u32::from(high)] {
        put_u32(&mut out, v);
    }
    put_u32(&mut out, if high { 16 } else { 8 });
    put_u32(&mut out, count as u32);
    for (t, n) in &frames {
        for row in [t, n] {
            for c in row {
                if high {
                    out.extend_from_slice(&((c * 32767.0).round() as i16).to_le_bytes());
                } else {
                    out.push((c * 127.0).round() as i8 as u8);
                }
            }
            out.extend_from_slice(&if high {
                32767i16.to_le_bytes().to_vec()
            } else {
                vec![127]
            });
        }
    }
    put_u32(&mut out, 8);
    put_u32(&mut out, count as u32);
    out.extend((0..8 * count).map(|i| (i as u8).wrapping_mul(7)));
    out
}

fn doubles(values: &[f64]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A static mesh export: LODs with the vertex counts `counts`, and the bounds the engine keeps (twice the bounds
/// and sphere, once the box) from the first LOD's points.
fn mesh_export(counts: &[usize], hub: Hub, radii: &[f32], high: bool) -> Vec<u8> {
    let lods: Vec<Vec<u8>> = counts.iter().map(|&c| lod(c, hub, radii, high)).collect();
    let first = mesh::lods(&lods[0]);
    let bounds = Bounds::of(&lods[0], &first[0]);
    let mut out = vec![0x5a; 23];
    out.extend(doubles(&bounds.sphere()));
    out.extend([0x11; 13]);
    for l in &lods {
        out.extend(l);
        out.extend([0x22; 7]);
    }
    out.extend(doubles(&bounds.cuboid()));
    out.push(1);
    out.extend([0x33; 9]);
    out.extend(doubles(&bounds.sphere()));
    out.extend([0x44; 16]);
    out
}

fn bulk_of(m: &Mesh) -> Vec<u8> {
    (0..64).map(|i| (i as u8) ^ m.stock.len() as u8).collect()
}

fn stock_mesh_package(m: &Mesh, high: bool) -> Vec<u8> {
    let radii: &[f32] = match m.tyre {
        true => &[0.4, 6.0, 24.7, 25.5, 27.0, 30.0, 36.11],
        false => &[0.4, 24.7, 30.0, 37.16],
    };
    let ex = |name, outer, public, data| Ex {
        name,
        outer,
        public,
        data,
    };
    let short: &'static str = Box::leak(format!("SM_Generic2023_{}", m.stock).into_boxed_str());
    package(
        &stock_mesh(m),
        &[
            ex("BodySetup", Some(2), false, vec![9; 40]),
            ex("NavCollision", Some(2), false, vec![8; 11]),
            ex(short, None, true, mesh_export(m.counts, m.hub, radii, high)),
        ],
        &[],
        &[],
    )
}

fn names_of(b: &Blueprint) -> (String, String, String) {
    let class = format!("BP_{}_C", b.stock);
    (
        class.clone(),
        format!("Default__{class}"),
        format!("Default__{class}/WheelComponent"),
    )
}

fn stock_blueprint_package(b: &Blueprint) -> Vec<u8> {
    let (class, cdo, _) = names_of(b);
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let hashes = [
        name_id(&format!("SM_Generic2023_{}", MESHES[b.tyre].stock)),
        name_id("BP_BaseCar2022_WheelBase_C"),
        name_id(&format!("SM_Generic2023_{}", MESHES[b.blur].stock)),
    ];
    package(
        &stock_blueprint(b),
        &[
            Ex {
                name: leak(class),
                outer: None,
                public: true,
                data: vec![1; 20],
            },
            Ex {
                name: leak(cdo),
                outer: None,
                public: true,
                data: vec![2; 10],
            },
            Ex {
                name: "WheelComponent",
                outer: Some(1),
                public: true,
                data: vec![3; 6],
            },
            Ex {
                name: "SCS_Node",
                outer: Some(0),
                public: false,
                data: vec![4; 6],
            },
        ],
        &hashes,
        &[],
    )
}

const OTHER_IMPORTS: [u64; 2] = [0x1111, 0x9999_0000_0000_0001];

fn blueprint_entry(b: &Blueprint) -> StoreEntry {
    let ids = [
        OTHER_IMPORTS[0],
        package_id(&stock_mesh(&MESHES[b.tyre])),
        OTHER_IMPORTS[1],
        package_id(&stock_mesh(&MESHES[b.blur])),
    ];
    StoreEntry {
        export_count: 4,
        export_bundle_count: 2,
        imported_packages: ids.to_vec(),
        shader_map_hashes: Vec::new(),
    }
}

fn data_asset_hashes() -> Vec<u64> {
    BLUEPRINTS
        .iter()
        .flat_map(|b| {
            let (class, cdo, component) = names_of(b);
            [name_id(&class), name_id(&cdo), name_id(&component)]
        })
        .chain([0xfeed])
        .collect()
}

fn data_asset_entry() -> StoreEntry {
    let mut ids: Vec<u64> = BLUEPRINTS
        .iter()
        .map(|b| package_id(&stock_blueprint(b)))
        .collect();
    ids.push(0x4242);
    StoreEntry {
        export_count: 1,
        export_bundle_count: 2,
        imported_packages: ids,
        shader_map_hashes: Vec::new(),
    }
}

/// The game with the car data table's stock assets and the stock wheels.
fn game(t: &car_data::Table) -> Game24 {
    let mut g = Game24::with(t);
    for m in &MESHES {
        let rel = file_of(&stock_mesh(m), "uasset");
        g.packages.insert(rel.clone(), stock_mesh_package(m, false));
        g.stores.insert(rel, entry(7));
        g.packages.insert(file_of(&stock_mesh(m), "ubulk"), bulk_of(m));
    }
    for b in &BLUEPRINTS {
        let rel = file_of(&stock_blueprint(b), "uasset");
        g.packages.insert(rel.clone(), stock_blueprint_package(b));
        g.stores.insert(rel, blueprint_entry(b));
    }
    let da = format!("{STOCK_ROOT}Cars/DA_CarDataAsset.uasset");
    let others: Vec<String> = t.teams.iter().flat_map(car_names).collect();
    g.packages.insert(
        da.clone(),
        zen_hashed("/Game/Cars/DA_CarDataAsset", &others, &data_asset_hashes()),
    );
    g.stores.insert(da, data_asset_entry());
    g
}

fn season_data_asset(t: &car_data::Table, g: &Game24) -> Package {
    let packages = car_data::make(t, g).unwrap();
    packages
        .into_iter()
        .find(|p| {
            p.path
                == file_of(
                    &format!("/Game/Swofty/Seasons/{YEAR}/Cars/DA_CarDataAsset"),
                    "uasset",
                )
        })
        .unwrap()
}

fn wheels(year: u32) -> Table {
    serde_json::from_value(json!({ "year": year })).unwrap()
}

fn find<'a>(made: &'a Made, name: &str) -> &'a Package {
    let path = file_of(name, "uasset");
    made.packages
        .iter()
        .find(|p| p.path == path)
        .unwrap_or_else(|| panic!("{path} is not made"))
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn the_defaults_are_the_13_inch_wheel_of_2008_to_2021() {
    let t = wheels(2021);
    assert_eq!(
        t.rim,
        Span {
            from: 24.70,
            to: 18.85
        }
    );
    assert_eq!(
        t.tread,
        Span {
            from: 36.11,
            to: 33.60
        }
    );
    assert_eq!(t.band, 27.0);
    let r = t.remap().unwrap();
    assert!(near(r.shift(), 2.51));
    assert!(near(r.radius(0.0), 0.0));
    assert!(near(r.radius(24.70), 18.85));
    assert!(near(r.radius(27.0), 27.0 - 2.51));
    assert!(near(r.radius(36.11), 33.60));
    assert!(near(r.radius(30.0), 30.0 - 2.51));
    assert!(near(
        r.radius(25.85),
        18.85 + 1.15 * (27.0 - 2.51 - 18.85) / (27.0 - 24.70)
    ));
    assert!(near(r.slope(10.0), 18.85 / 24.70));
    assert!(near(r.slope(26.0), (27.0 - 2.51 - 18.85) / (27.0 - 24.70)));
    assert!(near(r.slope(33.0), 1.0));
}

#[test]
fn a_table_that_isnt_a_wheel_is_refused_and_unknown_fields_are_not_taken() {
    let bad = |v: serde_json::Value| serde_json::from_value::<Table>(v).unwrap().remap().is_err();
    assert!(bad(json!({ "year": 2021, "rim": { "from": 18.0, "to": 24.0 } })));
    assert!(bad(json!({ "year": 2021, "band": 20.0 })));
    assert!(bad(
        json!({ "year": 2021, "tread": { "from": 36.11, "to": 40.0 } })
    ));
    assert!(bad(json!({ "year": 2021, "band": 40.0 })));
    assert!(bad(json!({ "year": 2021, "rim": { "from": 24.7, "to": 0.0 } })));
    assert!(serde_json::from_value::<Table>(json!({ "year": 2021, "radius": 3 })).is_err());
    assert!(serde_json::from_value::<Table>(json!({ "rim": { "from": 1, "to": 2 } })).is_err());
}

fn first_lod(data: &[u8]) -> mesh::Lod {
    mesh::lods(data)[0]
}

#[test]
fn a_tyre_keeps_its_vertices_uvs_and_layout_and_takes_the_new_radii() {
    let remap = wheels(2021).remap().unwrap();
    for high in [false, true] {
        let counts = [300, 120, 40];
        let radii = [0.4, 6.0, 24.7, 25.5, 27.0, 30.0, 36.11];
        let before = mesh_export(&counts, Hub::Y, &radii, high);
        let after = mesh::reshaped(&before, &remap, Hub::Y, &counts, Some(36.11)).unwrap();
        assert_eq!(after.len(), before.len());
        let (old, new) = (mesh::lods(&before), mesh::lods(&after));
        assert_eq!(old.len(), 3);
        assert_eq!(new.len(), 3);
        for (o, n) in old.iter().zip(&new) {
            assert_eq!(o.vertices, n.vertices);
            for v in 0..o.vertices {
                let (p, q) = (mesh::position(&before, o, v), mesh::position(&after, n, v));
                let r = f64::from(p[0]).hypot(f64::from(p[2]));
                let moved = f64::from(q[0]).hypot(f64::from(q[2]));
                assert!(near(moved, remap.radius(r)), "{high} {v}: {r} -> {moved}");
                assert_eq!(p[1], q[1], "the hub axis stays");
                if r > 1.0 {
                    let (a, b) = (
                        f64::from(p[2]).atan2(f64::from(p[0])),
                        f64::from(q[2]).atan2(f64::from(q[0])),
                    );
                    assert!((a - b).abs() < 1e-4, "the angle stays");
                }
                let (t, n2) = (mesh::decode(&after, n, v, 0), mesh::decode(&after, n, v, 1));
                let (lt, ln) = (
                    t.iter().map(|c| c * c).sum::<f32>().sqrt(),
                    n2.iter().map(|c| c * c).sum::<f32>().sqrt(),
                );
                assert!(
                    (lt - 1.0).abs() < 0.05 && (ln - 1.0).abs() < 0.05,
                    "unit frames {lt} {ln}"
                );
                let dot: f32 = t.iter().zip(&n2).map(|(a, b)| a * b).sum();
                assert!(dot.abs() < 0.05, "orthogonal frames {dot}");
            }
        }
        let top = mesh::radius(&after, &new[0], Hub::Y);
        assert!(near(top, 33.60), "{top}");
        let mut allowed = vec![false; before.len()];
        let mut allow = |from: usize, len: usize| allowed[from..from + len].fill(true);
        for l in &old {
            allow(l.positions, 12 * l.vertices);
            allow(l.tangents, (if l.high_precision { 16 } else { 8 }) * l.vertices);
        }
        let first = Bounds::of(&before, &old[0]);
        for what in [doubles(&first.sphere()), doubles(&first.cuboid())] {
            for (at, w) in before.windows(what.len()).enumerate() {
                if w == what.as_slice() {
                    allow(at, what.len());
                }
            }
        }
        let outside = (0..before.len())
            .filter(|&i| before[i] != after[i] && !allowed[i])
            .count();
        assert_eq!(outside, 0, "only the vertex buffers and the bounds change");
    }
}

#[test]
fn the_uv_buffers_are_not_touched() {
    let remap = wheels(2021).remap().unwrap();
    let counts = [64];
    let before = mesh_export(&counts, Hub::Y, &[0.4, 24.7, 30.0, 36.11], false);
    let after = mesh::reshaped(&before, &remap, Hub::Y, &counts, Some(36.11)).unwrap();
    let uv = lod(64, Hub::Y, &[0.4, 24.7, 30.0, 36.11], false);
    let uv = &uv[uv.len() - 8 * 64..];
    let find = |data: &[u8]| data.windows(uv.len()).position(|w| w == uv);
    assert!(find(&before).is_some());
    assert_eq!(find(&before), find(&after));
}

#[test]
fn the_bounds_follow_the_new_first_lod() {
    let remap = wheels(2021).remap().unwrap();
    let counts = [200, 80];
    let before = mesh_export(&counts, Hub::Y, &[0.4, 24.7, 30.0, 36.11], false);
    let after = mesh::reshaped(&before, &remap, Hub::Y, &counts, Some(36.11)).unwrap();
    let bounds = Bounds::of(&after, &first_lod(&after));
    let old = Bounds::of(&before, &first_lod(&before));
    assert_ne!(bounds, old);
    let bytes = |d: &[f64]| doubles(d);
    let count =
        |data: &[u8], what: Vec<u8>| data.windows(what.len()).filter(|w| *w == what.as_slice()).count();
    assert_eq!(count(&after, bytes(&bounds.sphere())), 2);
    assert_eq!(count(&after, bytes(&bounds.cuboid())), 1);
    assert_eq!(count(&after, bytes(&old.sphere())), 0);
    assert_eq!(count(&after, bytes(&old.cuboid())), 0);
    assert!(
        bounds.sphere()[3] < old.sphere()[3],
        "the half size across the tyre shrank"
    );
    assert!(near(bounds.sphere()[4], old.sphere()[4]), "the half width stays");
}

#[test]
fn a_mesh_that_isnt_the_stock_one_is_refused() {
    let remap = wheels(2021).remap().unwrap();
    let radii = [0.4, 24.7, 30.0, 36.11];
    let before = mesh_export(&[100, 50], Hub::Y, &radii, false);
    let why = mesh::reshaped(&before, &remap, Hub::Y, &[100, 49], Some(36.11)).unwrap_err();
    assert!(why.contains("[100, 50]"), "{why}");
    let why = mesh::reshaped(&before, &remap, Hub::Y, &[100, 50], Some(30.0)).unwrap_err();
    assert!(why.contains("across the hub axis"), "{why}");
    assert!(mesh::reshaped(&before, &remap, Hub::Y, &[100, 50], None).is_ok());
    let mut broken = before.clone();
    let at = before
        .windows(8)
        .position(|w| w == 36.11f64.to_le_bytes())
        .is_none();
    assert!(at, "no stray double in the fixture");
    let sphere = doubles(&Bounds::of(&before, &first_lod(&before)).sphere());
    let from = before
        .windows(sphere.len())
        .position(|w| w == sphere.as_slice())
        .unwrap();
    broken[from + 15] ^= 0x40;
    let why = mesh::reshaped(&broken, &remap, Hub::Y, &[100, 50], Some(36.11)).unwrap_err();
    assert!(why.contains("bounds"), "{why}");
    assert!(mesh::reshaped(&[1, 2, 3], &remap, Hub::Y, &[100], None).is_err());
}

#[test]
fn a_blur_cup_turns_about_z() {
    let remap = wheels(2021).remap().unwrap();
    let counts = [64, 40];
    let before = mesh_export(&counts, Hub::Z, &[0.4, 24.7, 30.0, 37.16], false);
    let after = mesh::reshaped(&before, &remap, Hub::Z, &counts, None).unwrap();
    let (old, new) = (first_lod(&before), first_lod(&after));
    for v in 0..old.vertices {
        let (p, q) = (mesh::position(&before, &old, v), mesh::position(&after, &new, v));
        let r = f64::from(p[0]).hypot(f64::from(p[1]));
        assert!(near(f64::from(q[0]).hypot(f64::from(q[1])), remap.radius(r)));
        assert_eq!(p[2], q[2]);
    }
}

#[test]
fn the_seasons_wheels_are_made_from_the_games_own_packages() {
    let cars = cars();
    let g = game(&cars);
    let da = season_data_asset(&cars, &g);
    let t = wheels(YEAR);
    let made = make(&t, &g, &da).unwrap();
    assert_eq!(made.packages.len(), 10);
    assert_eq!(made.files.len(), 6);
    assert_eq!(made.data_asset.path, da.path);

    for m in &MESHES {
        let name = format!("{NEW}/SM_Wheel{YEAR}_{}", m.season);
        let p = find(&made, &name);
        let z = Zen::parse(&p.data).unwrap();
        assert_eq!(z.name, name);
        let stock = Zen::parse(&g.packages[&file_of(&stock_mesh(m), "uasset")]).unwrap();
        let top = z.exports().iter().position(|e| e.outer.is_none()).unwrap();
        assert_eq!(z.exports()[top].name, format!("SM_Wheel{YEAR}_{}", m.season));
        assert_eq!(
            z.exports()[top].public_export_hash,
            name_id(&z.exports()[top].name)
        );
        assert_eq!(z.exports()[0].serial_size, stock.exports()[0].serial_size);
        let data = z.export_data(top).unwrap();
        let lods = mesh::lods(data);
        assert_eq!(lods.iter().map(|l| l.vertices).collect::<Vec<_>>(), m.counts);
        if m.tyre {
            assert!(near(mesh::radius(data, &lods[0], m.hub), 33.60));
        }
        assert_eq!(p.store, Some(entry(7)), "the stock store entry stays");
        let (path, bytes) = made
            .files
            .iter()
            .find(|(f, _)| *f == file_of(&name, "ubulk"))
            .unwrap();
        assert!(path.ends_with(".ubulk"));
        assert_eq!(*bytes, bulk_of(m), "the bulk data is the game's");
    }

    for b in &BLUEPRINTS {
        let name = format!("{NEW}/BP_Wheel{YEAR}_{}", b.season);
        let p = find(&made, &name);
        let z = Zen::parse(&p.data).unwrap();
        assert_eq!(z.name, name);
        assert_eq!(z.exports()[0].name, format!("BP_Wheel{YEAR}_{}_C", b.season));
        assert_eq!(
            z.exports()[1].name,
            format!("Default__BP_Wheel{YEAR}_{}_C", b.season)
        );
        for (i, e) in z.exports().iter().enumerate() {
            let want = [0, 1, 2].contains(&i).then(|| {
                let parts = match e.outer {
                    Some(o) => format!("{}/{}", z.exports()[o].name, e.name),
                    None => e.name.clone(),
                };
                name_id(&parts)
            });
            assert_eq!(e.public_export_hash, want.unwrap_or(0), "export {i}");
        }
        let tyre = format!("SM_Wheel{YEAR}_{}", MESHES[b.tyre].season);
        let blur = format!("SM_Wheel{YEAR}_{}", MESHES[b.blur].season);
        let hashes = z.imported_hashes().unwrap();
        assert_eq!(
            hashes,
            [
                name_id(&tyre),
                name_id("BP_BaseCar2022_WheelBase_C"),
                name_id(&blur)
            ]
        );
        let store = p.store.clone().unwrap();
        assert_eq!(
            store.imported_packages,
            [
                OTHER_IMPORTS[0],
                package_id(&format!("{NEW}/{tyre}")),
                OTHER_IMPORTS[1],
                package_id(&format!("{NEW}/{blur}")),
            ]
        );
        assert_eq!(store.export_count, 4);
    }

    let z = Zen::parse(&made.data_asset.data).unwrap();
    assert_eq!(z.name, "/Game/Swofty/Seasons/2022/Cars/DA_CarDataAsset");
    let mut want = Vec::new();
    for b in &BLUEPRINTS {
        let class = format!("BP_Wheel{YEAR}_{}_C", b.season);
        want.extend([
            name_id(&class),
            name_id(&format!("Default__{class}")),
            name_id(&format!("Default__{class}/WheelComponent")),
        ]);
    }
    want.push(0xfeed);
    assert_eq!(z.imported_hashes().unwrap(), want);
    let store = made.data_asset.store.clone().unwrap();
    let mut ids: Vec<u64> = BLUEPRINTS
        .iter()
        .map(|b| package_id(&format!("{NEW}/BP_Wheel{YEAR}_{}", b.season)))
        .collect();
    ids.push(0x4242);
    assert_eq!(store.imported_packages, ids);
    assert_eq!(z.names, Zen::parse(&da.data).unwrap().names);
    assert_eq!(
        z.exports()[0].public_export_hash,
        Zen::parse(&da.data).unwrap().exports()[0].public_export_hash
    );
}

#[test]
fn two_builds_of_the_same_game_are_byte_equal() {
    let cars = cars();
    let g = game(&cars);
    let da = season_data_asset(&cars, &g);
    let (a, b) = (
        make(&wheels(YEAR), &g, &da).unwrap(),
        make(&wheels(YEAR), &g, &da).unwrap(),
    );
    assert_eq!(a.packages, b.packages);
    assert_eq!(a.files, b.files);
    assert_eq!(a.data_asset, b.data_asset);
}

fn refusal(g: &Game24, cars: &car_data::Table) -> String {
    let da = season_data_asset(cars, g);
    make(&wheels(YEAR), g, &da).unwrap_err().join("; ")
}

#[test]
fn a_game_that_isnt_what_the_table_was_written_for_refuses_the_season_and_says_what() {
    let cars = cars();
    let stock = |g: &mut Game24, m: &Mesh, f: &dyn Fn(Vec<u8>) -> Vec<u8>| {
        let rel = file_of(&stock_mesh(m), "uasset");
        let old = g.packages[&rel].clone();
        g.packages.insert(rel, f(old));
    };

    let mut g = game(&cars);
    g.packages.remove(&file_of(&stock_mesh(&MESHES[2]), "ubulk"));
    let why = refusal(&g, &cars);
    assert!(
        why.contains("SM_Generic2023_WheelRear_A_Left.ubulk can't be read"),
        "{why}"
    );

    let mut g = game(&cars);
    g.packages.insert(
        file_of(&stock_mesh(&MESHES[0]), "uasset"),
        stock_mesh_package(&MESHES[1], false),
    );
    let why = refusal(&g, &cars);
    assert!(
        why.contains(
            "not /Game/Cars/TeamCars/TeamCars2023/Generic/Models/WheelFront/SM_Generic2023_WheelFront_A_Left"
        ),
        "{why}"
    );

    let mut g = game(&cars);
    let m = Mesh {
        counts: &[5808, 4028, 2563, 1218, 430],
        ..MESHES[0]
    };
    stock(&mut g, &MESHES[0], &|_| stock_mesh_package(&m, false));
    let why = refusal(&g, &cars);
    assert!(
        why.contains("isn't the wheel mesh this build reshapes") && why.contains("430"),
        "{why}"
    );

    let mut g = game(&cars);
    g.packages
        .remove(&file_of(&stock_blueprint(&BLUEPRINTS[1]), "uasset"));
    let why = refusal(&g, &cars);
    assert!(
        why.contains("BP_WheelFront_A_Right.uasset can't be read"),
        "{why}"
    );

    let mut g = game(&cars);
    let rel = file_of(&stock_blueprint(&BLUEPRINTS[0]), "uasset");
    let mut e = blueprint_entry(&BLUEPRINTS[0]);
    e.imported_packages[1] = 5;
    g.stores.insert(rel, e);
    let why = refusal(&g, &cars);
    assert!(
        why.contains("doesn't import the package it was built for"),
        "{why}"
    );

    let mut g = game(&cars);
    let rel = format!("{STOCK_ROOT}Cars/DA_CarDataAsset.uasset");
    let others: Vec<String> = cars.teams.iter().flat_map(car_names).collect();
    let mut hashes = data_asset_hashes();
    hashes[0] = 1;
    g.packages
        .insert(rel, zen_hashed("/Game/Cars/DA_CarDataAsset", &others, &hashes));
    let why = refusal(&g, &cars);
    assert!(
        why.contains("doesn't ask for the stock wheel blueprints"),
        "{why}"
    );

    let mut g = game(&cars);
    let rel = format!("{STOCK_ROOT}Cars/DA_CarDataAsset.uasset");
    let mut e = data_asset_entry();
    e.imported_packages[2] = 5;
    g.stores.insert(rel, e);
    let why = refusal(&g, &cars);
    assert!(
        why.contains("doesn't import the package it was built for"),
        "{why}"
    );
}

fn season_record(year: u32) -> serde_json::Value {
    json!({ "registry": REGISTRY, "key": year.to_string(), "data": { "year": year } })
}

#[test]
fn a_builds_wheels_join_the_seasons_container_and_the_game_reads_them_back() {
    let cars = cars();
    let d = Data::new("wheels");
    d.addon("a.season", "1.0.0", json!([record(&cars), season_record(YEAR)]));
    let g = game(&cars);
    let built = d.build_with(&g, "stock 1", vec![Box::new(CarData), Box::new(Wheels)]);
    assert!(built.problems.is_empty(), "{:?}", built.problems);
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    assert!(
        built
            .lines
            .iter()
            .any(|l| l.starts_with("car wheels 2022: 11 packages")),
        "{:?}",
        built.lines
    );
    let utoc = &built
        .files
        .iter()
        .find(|f| f.name == "zzzz_swofty_looks2022_P.utoc")
        .unwrap()
        .src;
    let c = Container::open(utoc, None).unwrap();
    let files: Vec<String> = c.files().iter().map(|f| f.path.clone()).collect();
    assert_eq!(files.len(), 13 + 10 + 6, "{files:?}");
    let bulk = format!("{STOCK_ROOT}Swofty/Seasons/2022/Cars/Wheels/SM_Wheel2022_FrontLeft.ubulk");
    assert!(files.contains(&bulk), "{files:?}");
    assert_eq!(c.read(&bulk).unwrap(), bulk_of(&MESHES[0]));
    let bp = c
        .read(&format!(
            "{STOCK_ROOT}Swofty/Seasons/2022/Cars/Wheels/BP_Wheel2022_RearRight.uasset"
        ))
        .unwrap();
    assert_eq!(
        Zen::parse(&bp).unwrap().name,
        format!("{NEW}/BP_Wheel2022_RearRight")
    );
    let da = c
        .read(&format!(
            "{STOCK_ROOT}Swofty/Seasons/2022/Cars/DA_CarDataAsset.uasset"
        ))
        .unwrap();
    assert!(
        Zen::parse(&da)
            .unwrap()
            .imported_hashes()
            .unwrap()
            .contains(&name_id("BP_Wheel2022_RearRight_C"))
    );
    let id = package_id(&format!("{NEW}/BP_Wheel2022_RearRight"));
    assert_eq!(
        c.store_entry(package_id("/Game/Swofty/Seasons/2022/Cars/DA_CarDataAsset"))
            .unwrap()
            .unwrap()
            .imported_packages[3],
        id
    );
}

#[test]
fn a_season_without_car_data_or_with_a_game_that_changed_leaves_the_wheels_out_with_a_reason() {
    let cars = cars();
    let d = Data::new("wheels-refused");
    d.addon("a.season", "1.0.0", json!([season_record(YEAR)]));
    let built = d.build_with(&game(&cars), "stock 1", vec![Box::new(CarData), Box::new(Wheels)]);
    assert!(
        built
            .problems
            .iter()
            .any(|p| p.text.contains("2022 season's wheels can't be made")
                && p.text.contains("needs the season's car.data record")
                && p.turn_off.iter().any(|c| c.id == "a.season")),
        "{:?}",
        built.problems
    );

    let d = Data::new("wheels-changed");
    d.addon("a.season", "1.0.0", json!([record(&cars), season_record(YEAR)]));
    let mut g = game(&cars);
    g.packages.remove(&file_of(&stock_mesh(&MESHES[3]), "uasset"));
    let built = d.build_with(&g, "stock 1", vec![Box::new(CarData), Box::new(Wheels)]);
    assert!(
        built
            .problems
            .iter()
            .any(|p| p.text.contains("2022 season's wheels can't be made")
                && p.text.contains("SM_Generic2023_WheelRear_A_Right.uasset")),
        "{:?}",
        built.problems
    );

    let d = Data::new("wheels-shape");
    d.addon(
        "a.season",
        "1.0.0",
        json!([record(&cars), { "registry": REGISTRY, "key": "2022", "data": { "year": 2022, "wheel": 1 } }]),
    );
    let built = d.build_with(&game(&cars), "stock 1", vec![Box::new(CarData), Box::new(Wheels)]);
    assert!(
        built.problems.iter().any(|p| p.text.contains("wheel")),
        "{:?}",
        built.problems
    );
}

#[test]
fn wheels_that_fail_on_a_pak_addons_file_name_that_addon() {
    let cars = cars();
    let d = Data::new("wheels-from-an-addon");
    d.addon("a.season", "1.0.0", json!([record(&cars), season_record(YEAR)]));
    let manifest = json!({
        "id": "b.cars",
        "name": "B Cars",
        "version": "1.0.0",
        "kind": "pak",
        "compat": { "game": "f1_manager_24" },
    });
    d.file("addons/b.cars/swofty.json", manifest.to_string().as_bytes());
    let rel = file_of(&stock_mesh(&MESHES[0]), "uasset");
    let mut writer = ContainerWriter::new("Cars_P");
    writer
        .add_package(&rel, b"not a package".to_vec(), entry(7))
        .unwrap();
    let out = d.0.join("cars");
    std::fs::create_dir_all(&out).unwrap();
    let written = writer.write_set(&out, &PakWriter::new(MOUNT)).unwrap();
    for src in written {
        let name = src.file_name().unwrap().to_string_lossy().into_owned();
        d.file(
            &format!("addons/b.cars/paks/{name}"),
            &std::fs::read(&src).unwrap(),
        );
    }
    d.file(
        "enabled.json",
        json!({ "enabled": ["a.season", "b.cars"] })
            .to_string()
            .as_bytes(),
    );
    let built = d.build_with(&game(&cars), "stock 1", vec![Box::new(CarData), Box::new(Wheels)]);
    let problem = built
        .problems
        .iter()
        .find(|p| p.text.contains("2022 season's wheels can't be made"))
        .unwrap();
    assert!(
        problem.text.contains("B Cars replaces SM_Generic2023_"),
        "{}",
        problem.text
    );
    let off: Vec<&str> = problem.turn_off.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(off, ["b.cars"]);
}

#[test]
fn the_registry_is_build_only() {
    assert!(crate::games::f1_manager_24::build::records::BUILD_ONLY.contains(&REGISTRY));
}

/// Reads the real game: `SWOFTY_F1M_GAME` is the game folder, `SWOFTY_F1M_TABLE` a JSON file with a season's `car.data`
/// data. Makes the season's car data and wheels from the game's own files and checks what comes out. Run with
/// `--ignored`.
#[test]
#[ignore = "needs the game on this machine"]
fn the_games_own_wheels_make_a_season() {
    let (Some(game), Some(table)) = (
        std::env::var_os("SWOFTY_F1M_GAME"),
        std::env::var_os("SWOFTY_F1M_TABLE"),
    ) else {
        panic!("set SWOFTY_F1M_GAME and SWOFTY_F1M_TABLE");
    };
    let cars: car_data::Table = serde_json::from_slice(&std::fs::read(table).unwrap()).unwrap();
    let stock = crate::games::f1_manager_24::build::stock::Paks::new(std::path::Path::new(&game));
    let data = car_data::make(&cars, &stock).unwrap();
    let da = data
        .into_iter()
        .find(|p| {
            p.path
                == file_of(
                    &format!("/Game/Swofty/Seasons/{}/Cars/DA_CarDataAsset", cars.year),
                    "uasset",
                )
        })
        .unwrap();
    let t = wheels(cars.year);
    let made = make(&t, &stock, &da).unwrap();
    assert_eq!(made.packages.len(), 10);
    assert_eq!(made.files.len(), 6);
    for m in MESHES.iter().filter(|m| m.tyre) {
        let p = find(&made, &t.mesh(m));
        let z = Zen::parse(&p.data).unwrap();
        let at = z.exports().iter().position(|e| e.outer.is_none()).unwrap();
        let data = z.export_data(at).unwrap();
        let lods = mesh::lods(data);
        let top = mesh::radius(data, &lods[0], m.hub);
        assert!((top - 33.6).abs() < 0.1, "{} {top}", m.season);
    }
}

#[test]
fn low_precision_tangent_frames_are_signed_bytes() {
    let l = mesh::Lod {
        vertices: 1,
        positions: 0,
        tangents: 0,
        high_precision: false,
    };
    let mut data = vec![0u8; 16];
    mesh::encode(&mut data, &l, 0, 1, [1.0, 0.0, -0.25]);
    assert_eq!(data[4..7], [127, 0, 0xe0]);
    let back = mesh::decode(&data, &l, 0, 1);
    assert!((back[0] - 1.0).abs() < 1e-6 && back[1] == 0.0 && (back[2] + 0.252).abs() < 0.01);
    mesh::encode(&mut data, &l, 0, 0, [0.0, -1.0, 0.0]);
    assert_eq!(data[0..3], [0, 0x81, 0]);
}
