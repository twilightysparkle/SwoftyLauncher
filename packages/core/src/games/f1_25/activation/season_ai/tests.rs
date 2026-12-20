use std::path::{Path, PathBuf};

use swofty_formats::erp::{Erp, ErpFile, Fragment, HEADER_LEN, MAGIC, Packer, Resource, STORED};
use swofty_formats::pkg::{Arr, Node, Obj, Pkg, Val};

use super::*;

fn fp(v: f32) -> Node {
    Node::Val(Val::raw(FP32, v.to_le_bytes()))
}

fn list(values: &[f32]) -> Node {
    Node::Arr(Arr::new(values.iter().map(|v| fp(*v)).collect()))
}

fn table(variation: &str, mass: f32, speeds: &[&[f32]]) -> Pkg {
    let sets = speeds
        .iter()
        .enumerate()
        .map(|(i, s)| {
            Node::Obj(Obj::new(vec![
                (Val::str("grip"), fp(0.5 + 0.1 * i as f32)),
                (Val::str("weather_tyre"), Node::Val(Val::str("Dry"))),
                (Val::str("mass"), fp(mass)),
                (Val::str("speedList"), list(s)),
                (Val::str("timeList"), list(&vec![0.0; s.len()])),
            ]))
        })
        .collect();
    Pkg {
        name: *b"AITP",
        root: Node::Obj(Obj::new(vec![
            (Val::str("variation"), Node::Val(Val::str(variation))),
            (Val::str("vehicle"), Node::Val(Val::str("ferrari"))),
            (Val::str("sampleSetList"), Node::Arr(Arr::new(sets))),
        ])),
        vca: Vec::new(),
        layout: None,
    }
}

fn speeds_of(pkg: &Pkg) -> Vec<Vec<f32>> {
    sets(pkg)
        .unwrap()
        .iter()
        .map(|s| floats(field(s, "speedList").unwrap()).unwrap())
        .collect()
}

fn reparsed(pkg: &Pkg) -> Pkg {
    Pkg::parse(&pkg.to_bytes().unwrap()).unwrap()
}

#[test]
fn corner_speeds_follow_the_season_cars_on_the_added_tracks_corners() {
    let stock = table("medium", 800.0, &[&[50.0, 60.0, 70.0], &[55.0, 66.0, 77.0]]);
    let season = table("medium", 636.0, &[&[45.0, 54.0, 63.0], &[49.5, 59.4, 69.3]]);
    let added = table("medium", 800.0, &[&[40.0, 60.0, 80.0], &[44.0, 66.0, 88.0]]);
    let out = reparsed(&rescale_corners(&added, &season, &stock).unwrap());
    let got = speeds_of(&out);
    let want = [[36.0, 54.0, 72.0], [39.6, 59.4, 79.2]];
    for (g, w) in got.iter().zip(want) {
        for (a, b) in g.iter().zip(w) {
            assert!((a - b).abs() < 1e-3, "{g:?} vs {w:?}");
        }
    }
    let mass = |p: &Pkg| floats_field(sets(p).unwrap()[0].clone(), "mass");
    assert_eq!(
        mass(&out),
        mass(&season),
        "the table keeps the season's mass axis"
    );
}

fn floats_field(set: Node, key: &str) -> Option<f32> {
    f32_of(field(&set, key)?.as_val()?)
}

#[test]
fn corner_speeds_are_left_when_the_tables_do_not_line_up() {
    let stock = table("medium", 800.0, &[&[50.0, 60.0], &[55.0, 66.0]]);
    let season = table("medium", 636.0, &[&[45.0, 54.0], &[49.5, 59.4]]);
    let fewer = table("medium", 800.0, &[&[40.0, 60.0]]);
    assert!(rescale_corners(&fewer, &season, &stock).is_none());
    let longer = table("medium", 800.0, &[&[40.0, 60.0, 80.0], &[44.0, 66.0, 88.0]]);
    assert!(rescale_corners(&longer, &season, &stock).is_none());
    let mut other_grip = table("medium", 800.0, &[&[40.0, 60.0], &[44.0, 66.0]]);
    let grip = sets_mut(&mut other_grip).unwrap()[1]
        .as_obj_mut()
        .unwrap()
        .get_mut("grip")
        .unwrap();
    *grip = fp(0.95);
    assert!(rescale_corners(&other_grip, &season, &stock).is_none());
}

fn vp_set(mass: f32, grip: f32, speeds: &[f32]) -> VpSet {
    let mut head = [0u8; 32];
    head[4..8].copy_from_slice(&1.0f32.to_le_bytes());
    head[8..12].copy_from_slice(&1.0f32.to_le_bytes());
    head[20..24].copy_from_slice(&mass.to_le_bytes());
    head[24..28].copy_from_slice(&grip.to_le_bytes());
    let mut times = vec![0.0];
    for s in speeds {
        times.push(times.last().unwrap() + SPACING / s);
    }
    VpSet { head, times }
}

fn vp_block(mass: f32, speeds: &[f32]) -> Vec<u8> {
    write_vp(&[
        VpBlock {
            version: 3,
            hash: 0xa35b,
            sets: vec![vp_set(mass, 1.0, speeds), vp_set(mass, 0.9, speeds)],
        },
        VpBlock {
            version: 3,
            hash: 0xa35b,
            sets: vec![vp_set(mass, 1.0, &speeds[..32]), vp_set(mass, 0.9, &speeds[..32])],
        },
    ])
}

fn lap(data: &[u8]) -> Vec<Vec<f32>> {
    parse_vp(data)
        .unwrap()
        .iter()
        .flat_map(|b| b.sets.iter().map(|s| s.times.clone()))
        .collect()
}

#[test]
fn a_velocity_profile_is_scaled_by_the_season_to_2025_speed_ratio() {
    let stock_speeds: Vec<f32> = (0..40).map(|i| 30.0 + (i % 8) as f32 * 8.0).collect();
    let season_speeds: Vec<f32> = stock_speeds.iter().map(|s| s * 0.9).collect();
    let stock = vp_block(800.0, &stock_speeds);
    let season = vp_block(636.0, &season_speeds);
    let added_speeds: Vec<f32> = stock_speeds.iter().map(|s| s * 1.02).collect();
    let added = vp_block(800.0, &added_speeds);
    let out = rescale_vp(&added, &season, &stock).unwrap();
    let blocks = parse_vp(&out).unwrap();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].hash, 0xa35b);
    assert_eq!(
        blocks[0].sets[0].head[20..24],
        636.0f32.to_le_bytes(),
        "the season's mass"
    );
    let got = lap(&out)[0].last().copied().unwrap();
    let want: f32 = added_speeds.iter().map(|s| SPACING / (s * 0.9)).sum();
    assert!((got - want).abs() / want < 0.01, "{got} vs {want}");
    let stock_lap: f32 = stock_speeds.iter().map(|s| SPACING / s).sum();
    assert!(got > stock_lap, "slower than the 2025 lap on the same corners");
    assert_eq!(parse_vp(&out).unwrap()[1].sets[0].times.len(), 33);
}

#[test]
fn a_velocity_profile_with_other_sets_is_left() {
    let speeds: Vec<f32> = (0..40).map(|i| 30.0 + (i % 8) as f32 * 8.0).collect();
    let stock = vp_block(800.0, &speeds);
    let season = vp_block(636.0, &speeds);
    let mut fewer = parse_vp(&vp_block(800.0, &speeds)).unwrap();
    fewer[0].sets.pop();
    assert!(rescale_vp(&write_vp(&fewer), &season, &stock).is_none());
    assert!(rescale_vp(&stock, &season[..season.len() - 3], &stock).is_none());
    assert!(rescale_vp(&[], &[], &[]).is_none());
}

#[test]
fn the_ratio_curve_is_clamped_outside_the_speeds_the_reference_drives() {
    let curve = [(7.5, 0.95), (12.5, 0.9)];
    assert_eq!(ratio_at(&curve, 1.0), 0.95);
    assert_eq!(ratio_at(&curve, 90.0), 0.9);
    assert!((ratio_at(&curve, 10.0) - 0.925).abs() < 1e-6);
    assert_eq!(ratio_at(&[], 10.0), 1.0);
}

fn resource(name: &str, kind: &str, raw: Vec<u8>) -> Resource {
    Resource {
        name: name.to_owned(),
        kind: swofty_formats::erp::kind(kind).unwrap(),
        unk: vec![0; 4],
        fragments: vec![Fragment::new(*b"temp", raw.len() as u64, 0x10, STORED, raw)],
        hash: [0; 16],
    }
}

const KINDS: [(&str, &str); 7] = [
    ("acpd", "AIAcceleration"),
    ("brpd", "AIBraking"),
    ("crpd", "AICruising"),
    ("thpd", "AIThrottle"),
    ("copd", "AICornering"),
    ("vp_times", "VPTimes"),
    ("brakelinesettings", "AIBrakeSettings"),
];

#[allow(clippy::too_many_arguments)]
fn archive(
    dir: &Path,
    name: &str,
    track: &str,
    team: &str,
    variation: &str,
    mass: f32,
    corner: f32,
    vp: &[u8],
    brake: u8,
) -> PathBuf {
    let at = format!("eaid://environment_package/tracks/{track}/ai/sw_2008_vehicle_package/{team}/{team}");
    let docs = |ext: &str| match ext {
        "vp_times" => vp.to_vec(),
        "brakelinesettings" => vec![brake; 16],
        "copd" => table(
            variation,
            mass,
            &[&[corner, corner * 1.5], &[corner * 1.1, corner * 1.6]],
        )
        .to_bytes()
        .unwrap(),
        _ => table(variation, mass, &[&[mass, mass * 2.0]]).to_bytes().unwrap(),
    };
    let resources = KINDS
        .iter()
        .map(|(ext, kind)| resource(&format!("{at}.{ext}"), kind, docs(ext)))
        .collect();
    let mut header = [0u8; HEADER_LEN];
    header[..4].copy_from_slice(MAGIC);
    header[4..8].copy_from_slice(&3u32.to_le_bytes());
    let bytes = Erp {
        header,
        version: 3,
        resources,
    }
    .to_bytes()
    .unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("swofty-season-ai-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn stand_ins(dir: &Path, variation: &str) -> Vec<Resource> {
    let speeds: Vec<f32> = (0..40).map(|i| 30.0 + (i % 8) as f32 * 8.0).collect();
    let path = archive(
        dir,
        "added.erp",
        "added",
        "ferrari",
        variation,
        800.0,
        40.0,
        &vp_block(800.0, &speeds),
        7,
    );
    let file = ErpFile::open(&path).unwrap();
    file.erp.resources.iter().map(|r| file.load(r).unwrap()).collect()
}

fn reference(dir: &Path, track: &str, variation: &str, donor_brake: u8) -> Reference {
    let speeds: Vec<f32> = (0..40).map(|i| 30.0 + (i % 8) as f32 * 8.0).collect();
    let slow: Vec<f32> = speeds.iter().map(|s| s * 0.9).collect();
    let season = archive(
        dir,
        &format!("season-{track}.erp"),
        track,
        "ferrari",
        variation,
        636.0,
        36.0,
        &vp_block(636.0, &slow),
        7,
    );
    let stock = archive(
        dir,
        &format!("stock-{track}.erp"),
        track,
        "ferrari",
        variation,
        800.0,
        40.0,
        &vp_block(800.0, &speeds),
        donor_brake,
    );
    let other = archive(
        dir,
        &format!("other-{track}.erp"),
        track,
        "ferrari",
        variation,
        800.0,
        90.0,
        &vp_block(800.0, &speeds),
        99,
    );
    Reference {
        track: track.to_owned(),
        season,
        stock: vec![("williams".into(), other), ("ferrari".into(), stock)],
    }
}

fn team(refs: Vec<Reference>) -> SeasonAi {
    SeasonAi {
        package: "sw_2008_vehicle_package".into(),
        team: "ferrari".into(),
        refs,
    }
}

fn data(resources: &[Resource], ext: &str) -> Vec<u8> {
    resources
        .iter()
        .find(|r| r.name.ends_with(&format!(".{ext}")))
        .unwrap()
        .fragments[0]
        .data()
        .unwrap()
}

#[test]
fn an_added_tracks_stand_in_takes_the_season_tables_and_scaled_corners() {
    let dir = dir("apply");
    let mut resources = stand_ins(&dir, "medium");
    let before_brake = data(&resources, "brakelinesettings");
    let refs = vec![reference(&dir, "melbourne", "medium", 7)];
    let used = apply(&mut resources, &team(refs), "ferrari", &Packer::default()).unwrap();
    assert_eq!(used.as_deref(), Some("melbourne"));
    let acpd = Pkg::parse(&data(&resources, "acpd")).unwrap();
    assert_eq!(floats_field(sets(&acpd).unwrap()[0].clone(), "mass"), Some(636.0));
    let copd = Pkg::parse(&data(&resources, "copd")).unwrap();
    let got = speeds_of(&copd);
    assert!((got[0][0] - 36.0).abs() < 1e-3, "{got:?}");
    assert!((got[0][1] - 54.0).abs() < 1e-3, "{got:?}");
    let vp = parse_vp(&data(&resources, "vp_times")).unwrap();
    assert_eq!(vp[0].sets[0].head[20..24], 636.0f32.to_le_bytes());
    assert_eq!(
        data(&resources, "brakelinesettings"),
        before_brake,
        "the brake lines stay the added track's"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_reference_of_another_downforce_level_is_not_used() {
    let dir = dir("level");
    let mut resources = stand_ins(&dir, "low");
    let before = data(&resources, "copd");
    let refs = vec![reference(&dir, "melbourne", "medium", 7)];
    assert_eq!(
        apply(&mut resources, &team(refs), "ferrari", &Packer::default()).unwrap(),
        None
    );
    assert_eq!(data(&resources, "copd"), before);
    let refs = vec![
        reference(&dir, "melbourne", "medium", 7),
        reference(&dir, "monza", "low", 7),
    ];
    let used = apply(&mut resources, &team(refs), "ferrari", &Packer::default()).unwrap();
    assert_eq!(used.as_deref(), Some("monza"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_reference_without_a_matching_2025_original_is_not_used() {
    let dir = dir("original");
    let mut resources = stand_ins(&dir, "medium");
    let before = data(&resources, "copd");
    let refs = vec![reference(&dir, "melbourne", "medium", 8)];
    assert_eq!(
        apply(&mut resources, &team(refs), "ferrari", &Packer::default()).unwrap(),
        None
    );
    assert_eq!(data(&resources, "copd"), before);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
#[ignore = "reads a season's AI archives and the game's 2025 ones: SEASON_AI_SEASON, SEASON_AI_STOCK, SEASON_AI_TEAM"]
fn the_scaling_predicts_the_seasons_own_data_on_a_track_it_was_left_out_for() {
    let var = |n: &str| std::env::var(n).unwrap();
    let (season, stock, team) = (
        PathBuf::from(var("SEASON_AI_SEASON")),
        PathBuf::from(var("SEASON_AI_STOCK")),
        var("SEASON_AI_TEAM"),
    );
    let (from, to) = (var("SEASON_AI_FROM"), var("SEASON_AI_TO"));
    let at = |root: &Path, track: &str| root.join(track).join(format!("{team}.erp"));
    let stock_at = |track: &str| {
        stock
            .join(track)
            .join(format!("ai/f1_2025_vehicle_package/{team}/{team}.erp"))
    };
    let reference = Reference {
        track: from.clone(),
        season: at(&season, &from),
        stock: vec![(team.clone(), stock_at(&from))],
    };
    let file = ErpFile::open(&stock_at(&to)).unwrap();
    let mut resources: Vec<Resource> = file.erp.resources.iter().map(|r| file.load(r).unwrap()).collect();
    let ai = SeasonAi {
        package: "p".into(),
        team: team.clone(),
        refs: vec![reference],
    };
    assert_eq!(
        apply(&mut resources, &ai, &team, &Packer::default())
            .unwrap()
            .as_deref(),
        Some(from.as_str())
    );
    let actual = ErpFile::open(&at(&season, &to)).unwrap();
    let real = |ext: &str| {
        let r = actual
            .erp
            .resources
            .iter()
            .find(|r| r.name.ends_with(&format!(".{ext}")))
            .unwrap();
        actual.load(r).unwrap().fragments[0].data().unwrap()
    };
    let (got, want) = (
        speeds_of(&Pkg::parse(&data(&resources, "copd")).unwrap()),
        speeds_of(&Pkg::parse(&real("copd")).unwrap()),
    );
    let err = got
        .iter()
        .flatten()
        .zip(want.iter().flatten())
        .map(|(a, b)| ((a / b) - 1.0).abs())
        .fold(0.0f32, f32::max);
    let mean = got
        .iter()
        .flatten()
        .zip(want.iter().flatten())
        .map(|(a, b)| ((a / b) - 1.0).abs())
        .sum::<f32>()
        / got.iter().flatten().count() as f32;
    for ext in CAR_TABLES {
        assert_eq!(data(&resources, ext), real(ext), "{ext}");
    }
    let (g, w) = (lap(&data(&resources, "vp_times")), lap(&real("vp_times")));
    let lap_err = g
        .iter()
        .zip(&w)
        .map(|(a, b)| (a.last().unwrap() / b.last().unwrap() - 1.0).abs())
        .sum::<f32>()
        / g.len() as f32;
    eprintln!("copd max rel err {err:.4} mean {mean:.4}; vp lap mean rel err {lap_err:.4}");
    assert!(mean < 0.02 && lap_err < 0.03);
}
