use std::path::{Path, PathBuf};

use swofty_formats::bxml::{Document, Element, Kind};
use swofty_formats::erp::{Erp, ErpFile, Fragment, HEADER_LEN, MAGIC, Packer, Resource, STORED};
use swofty_formats::pkg::{Arr, Node, Obj, Pkg, Val};

use super::*;

fn apply(
    resources: &mut [Resource],
    team: &SeasonAi,
    from: &str,
    lap_metres: Option<f32>,
    packer: &Packer,
) -> Result<Option<String>> {
    let shape = Shape::of(resources, false);
    super::apply(resources, team, from, Some(&shape), lap_metres, packer)
}

fn apply_later(
    resources: &mut [Resource],
    team: &SeasonAi,
    from: &str,
    lap_metres: Option<f32>,
    packer: &Packer,
) -> Result<Option<String>> {
    let shape = Shape::of(resources, false);
    super::apply_later(resources, team, from, Some(&shape), lap_metres, packer)
}

/// How often `references` were scaled from in full.
pub(crate) fn times_scaled(references: &[Reference]) -> usize {
    let scaled = |r: &Reference| r.tried.scaled.load(std::sync::atomic::Ordering::Relaxed);
    references.iter().map(scaled).sum()
}

fn fp(v: f32) -> Node {
    Node::Val(Val::raw(FP32, v.to_le_bytes()))
}

fn list(values: &[f32]) -> Node {
    Node::Arr(Arr::new(values.iter().map(|v| fp(*v)).collect()))
}

pub(crate) fn table(variation: &str, mass: f32, speeds: &[&[f32]]) -> Pkg {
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

#[test]
fn only_a_later_original_reads_an_added_table_with_more_radii() {
    let with_radii = |speeds: &[f32], radii: &[f32]| {
        let mut pkg = table("medium", 800.0, &[speeds]);
        let set = sets_mut(&mut pkg).unwrap()[0].as_obj_mut().unwrap();
        set.items.push((Val::str("distanceList"), list(radii)));
        pkg
    };
    let stock = with_radii(&[50.0, 70.0], &[100.0, 300.0]);
    let season = with_radii(&[45.0, 63.0], &[100.0, 300.0]);
    let added = with_radii(&[40.0, 60.0, 80.0], &[100.0, 200.0, 300.0]);
    assert!(rescale_corners(&added, &season, &stock).is_none());
    let got = speeds_of(&reparsed(&corners(&added, &season, &stock, true).unwrap()));
    assert!(
        (got[0][0] - 36.0).abs() < 1e-3 && (got[0][1] - 72.0).abs() < 1e-3,
        "{got:?}"
    );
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

pub(crate) fn vp_block(mass: f32, speeds: &[f32]) -> Vec<u8> {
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
    let out = rescale_vp(&added, &season, &stock, None).unwrap();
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
fn a_long_added_lap_with_longer_steps_takes_the_ratio_of_its_true_speeds() {
    // The season car is 5 % slower than the 2025 one at 20 m/s and 20 % slower at 80 m/s.
    let stock_speeds: Vec<f32> = (0..40).map(|i| if i % 2 == 0 { 20.0 } else { 80.0 }).collect();
    let season_speeds: Vec<f32> = stock_speeds
        .iter()
        .map(|s| if *s < 50.0 { s * 0.95 } else { s * 0.8 })
        .collect();
    let (stock, season) = (vp_block(800.0, &stock_speeds), vp_block(636.0, &season_speeds));
    // A lap of 100 steps of 20 m at 80 m/s: 0.25 s a step, which 5 m steps would read as 20 m/s.
    let added = vp_block(800.0, &[SPACING / 0.25; 100]);
    let lap_of = |metres| {
        lap(&rescale_vp(&added, &season, &stock, metres).unwrap())[0]
            .last()
            .copied()
            .unwrap()
    };
    let (read_as_5m, true_speeds) = (lap_of(None), lap_of(Some(2000.0)));
    assert!((read_as_5m - 25.0 / 0.95).abs() < 0.05, "{read_as_5m}");
    // The curve's points sit at the bin centres, 22.5 and 82.5 m/s, so 80 m/s takes a ratio between them.
    let at_80 = 0.95 + (0.8 - 0.95) * (80.0 - 22.5) / (82.5 - 22.5);
    assert!((true_speeds - 25.0 / at_80).abs() < 0.05, "{true_speeds}");
    let pit = |metres| {
        parse_vp(&rescale_vp(&added, &season, &stock, metres).unwrap()).unwrap()[1].sets[0]
            .times
            .clone()
    };
    assert_eq!(
        pit(None),
        pit(Some(2000.0)),
        "the shorter pit lane sets keep 5 m steps"
    );
    assert_eq!(spacing_of(101, Some(2000.0)), 20.0);
    assert_eq!(spacing_of(101, None), SPACING);
    assert_eq!(spacing_of(1, Some(2000.0)), SPACING);
}

#[test]
fn a_stand_in_of_another_team_than_the_seasons_donor_is_scaled() {
    let speeds: Vec<f32> = (0..40).map(|i| 30.0 + (i % 8) as f32 * 8.0).collect();
    let slow: Vec<f32> = speeds.iter().map(|s| s * 0.9).collect();
    // Each lap set runs at base efficiency and at the team's own one.
    let team = |mass, efficiency: f32, speeds: &[f32]| {
        let mut boosted = vp_set(mass, 1.0, speeds);
        boosted.head[4..8].copy_from_slice(&efficiency.to_le_bytes());
        let sets = vec![vp_set(mass, 1.0, speeds), boosted];
        write_vp(&[VpBlock {
            version: 3,
            hash: 0xa35b,
            sets,
        }])
    };
    let (stock, season) = (team(800.0, 1.2179, &speeds), team(636.0, 1.2179, &slow));
    let out = rescale_vp(&team(800.0, 1.229, &speeds), &season, &stock, None).unwrap();
    let want: f32 = slow.iter().map(|s| SPACING / s).sum();
    for lap in lap(&out) {
        let got = lap.last().copied().unwrap();
        assert!((got - want).abs() / want < 0.01, "{got} vs {want}");
    }
    let efficiency = |i: usize| parse_vp(&out).unwrap()[0].sets[i].head[4..8].to_vec();
    assert_eq!(efficiency(0), 1.0f32.to_le_bytes());
    assert_eq!(
        efficiency(1),
        1.2179f32.to_le_bytes(),
        "the season's own efficiency"
    );
    // A base set never pairs with a boosted one.
    let mut swapped = parse_vp(&stock).unwrap();
    swapped[0].sets.swap(0, 1);
    assert!(rescale_vp(&write_vp(&swapped), &season, &stock, None).is_none());
}

#[test]
fn a_velocity_profile_with_other_sets_is_left() {
    let speeds: Vec<f32> = (0..40).map(|i| 30.0 + (i % 8) as f32 * 8.0).collect();
    let stock = vp_block(800.0, &speeds);
    let season = vp_block(636.0, &speeds);
    let mut fewer = parse_vp(&vp_block(800.0, &speeds)).unwrap();
    fewer[0].sets.pop();
    assert!(rescale_vp(&write_vp(&fewer), &season, &stock, None).is_none());
    assert!(rescale_vp(&stock, &season[..season.len() - 3], &stock, None).is_none());
    assert!(rescale_vp(&[], &[], &[], None).is_none());
}

#[test]
fn the_ratio_curve_is_clamped_outside_the_speeds_the_reference_drives() {
    let curve = [(7.5, 0.95), (12.5, 0.9)];
    assert_eq!(ratio_at(&curve, 1.0), 0.95);
    assert_eq!(ratio_at(&curve, 90.0), 0.9);
    assert!((ratio_at(&curve, 10.0) - 0.925).abs() < 1e-6);
    assert_eq!(ratio_at(&[], 10.0), 1.0);
}

pub(crate) fn resource(name: &str, kind: &str, raw: Vec<u8>) -> Resource {
    Resource {
        name: name.to_owned(),
        kind: swofty_formats::erp::kind(kind).unwrap(),
        unk: vec![0; 4],
        fragments: vec![Fragment::new(*b"temp", raw.len() as u64, 0x10, STORED, raw)],
        hash: [0; 16],
    }
}

pub(crate) const KINDS: [(&str, &str); 7] = [
    ("acpd", "AIAcceleration"),
    ("brpd", "AIBraking"),
    ("crpd", "AICruising"),
    ("thpd", "AIThrottle"),
    ("copd", "AICornering"),
    ("vp_times", "VPTimes"),
    ("brakelinesettings", "AIBrakeSettings"),
];

/// The AI data of one team as the resources at `at`, the folder and name they share.
pub(crate) fn ai_data(
    at: &str,
    variation: &str,
    mass: f32,
    corner: f32,
    vp: &[u8],
    brake: u8,
) -> Vec<Resource> {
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
    KINDS
        .iter()
        .map(|(ext, kind)| resource(&format!("{at}.{ext}"), kind, docs(ext)))
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn archive(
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
    write_archive(&dir.join(name), ai_data(&at, variation, mass, corner, vp, brake))
}

pub(crate) fn write_archive(path: &Path, resources: Vec<Resource>) -> PathBuf {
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
    std::fs::write(path, bytes).unwrap();
    path.to_owned()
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

fn zstd_stand_ins(dir: &Path) -> Vec<Resource> {
    let mut resources = stand_ins(dir, "medium");
    for f in resources.iter_mut().flat_map(|r| &mut r.fragments) {
        let raw = f.data().unwrap();
        Packer::default().put(f, &raw, true, ZSTD_LEVEL).unwrap();
        f.compression = swofty_formats::erp::ZSTD;
    }
    resources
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
    Reference::new(
        track.to_owned(),
        Original::new(season),
        vec![
            ("williams".into(), Original::new(other)),
            ("ferrari".into(), Original::new(stock)),
        ],
    )
}

fn team(refs: Vec<Reference>) -> SeasonAi {
    SeasonAi {
        package: "sw_2008_vehicle_package".into(),
        team: "ferrari".into(),
        refs,
        later: Vec::new(),
        coarse_pace: false,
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
    let used = apply(&mut resources, &team(refs), "ferrari", None, &Packer::default()).unwrap();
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
fn a_scaled_velocity_profile_is_compressed_lightly_and_reads_back_the_same() {
    let dir = dir("level-of-vp");
    let ai = team(vec![reference(&dir, "melbourne", "medium", 7)]);
    let packer = Packer::default();
    let mut plain = stand_ins(&dir, "medium");
    let mut packed = zstd_stand_ins(&dir);
    for resources in [&mut plain, &mut packed] {
        apply(resources, &ai, "ferrari", None, &packer).unwrap().unwrap();
    }
    for (ext, _) in KINDS {
        assert_eq!(data(&plain, ext), data(&packed, ext), "{ext}");
    }
    let vp = packed.iter().find(|r| r.name.ends_with(".vp_times")).unwrap();
    let want = packer.compress_at(&data(&plain, "vp_times"), VP_LEVEL).unwrap();
    assert_eq!(vp.fragments[0].raw(), Some(&want[..]));
    assert_eq!(VP_LEVEL, 3);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn stand_ins_scaled_on_several_threads_are_the_same_bytes() {
    let dir = dir("threads");
    let added = zstd_stand_ins(&dir);
    let reference = reference(&dir, "melbourne", "medium", 7);
    let scaled = |threads: usize| {
        let unread = |original: &Original| Original::new(original.path.clone());
        let stock = reference.stock.iter();
        let ai = team(vec![Reference::new(
            reference.track.clone(),
            unread(&reference.season),
            stock
                .map(|(from, original)| (from.clone(), unread(original)))
                .collect(),
        )]);
        let packer = Packer::default();
        let teams = [
            "ferrari", "williams", "ferrari", "williams", "ferrari", "williams",
        ];
        crate::activation::place::in_parallel(&teams, threads, |from| {
            let mut resources = added.clone();
            let used = apply(&mut resources, &ai, from, None, &packer).unwrap();
            assert_eq!(used.as_deref(), Some("melbourne"));
            format!("{resources:?}")
        })
    };
    let one = scaled(1);
    assert_eq!(scaled(4), one);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_original_is_opened_once_however_many_stand_ins_try_it() {
    let dir = dir("once");
    let refs = vec![reference(&dir, "melbourne", "medium", 7)];
    let ai = team(refs);
    let packer = Packer::default();
    let used = apply(&mut stand_ins(&dir, "medium"), &ai, "williams", None, &packer).unwrap();
    assert_eq!(used.as_deref(), Some("melbourne"));
    for (_, original) in &ai.refs[0].stock {
        std::fs::remove_file(&original.path).unwrap();
    }
    for from in ["williams", "ferrari"] {
        let used = apply(&mut stand_ins(&dir, "medium"), &ai.clone(), from, None, &packer).unwrap();
        assert_eq!(used.as_deref(), Some("melbourne"), "{from}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_archive_that_could_not_be_read_is_tried_again_for_the_next_team() {
    let dir = dir("unread");
    let packer = Packer::default();
    let data_off = |path: &Path| ErpFile::open(path).unwrap().data_off as usize;
    for cut_to_index in [false, true] {
        let ai = team(vec![reference(&dir, "melbourne", "medium", 7)]);
        let used = || apply(&mut stand_ins(&dir, "medium"), &ai, "ferrari", None, &packer).unwrap();
        for path in [&ai.refs[0].season.path, &ai.refs[0].stock[1].1.path] {
            let whole = std::fs::read(path).unwrap();
            match cut_to_index {
                true => std::fs::write(path, &whole[..data_off(path)]).unwrap(),
                false => std::fs::remove_file(path).unwrap(),
            }
            assert_eq!(used(), None, "{} is unreadable", path.display());
            std::fs::write(path, whole).unwrap();
        }
        assert_eq!(used().as_deref(), Some("melbourne"));
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// The shapes and brake lines are known, so only the later read fails.
#[test]
fn tables_that_could_not_be_read_are_not_taken_for_a_miss() {
    let dir = dir("unread-tables");
    let shape = Shape::of(&stand_ins(&dir, "medium"), false);
    let paths: [fn(&Reference) -> &PathBuf; 2] = [|r| &r.season.path, |r| &r.stock[1].1.path];
    for path in paths {
        let ai = team(vec![reference(&dir, "melbourne", "medium", 7)]);
        let used = || {
            let resources = &mut stand_ins(&dir, "medium");
            apply(resources, &ai, "ferrari", None, &Packer::default()).unwrap()
        };
        let path = path(&ai.refs[0]);
        assert!(ai.refs[0].may_fit("ferrari", &shape, Fit::Same));
        let whole = std::fs::read(path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(used(), None);
        std::fs::write(path, whole).unwrap();
        assert_eq!(used().as_deref(), Some("melbourne"));
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_reference_of_another_downforce_level_is_not_used() {
    let dir = dir("level");
    let mut resources = stand_ins(&dir, "low");
    let before = data(&resources, "copd");
    let refs = vec![reference(&dir, "melbourne", "medium", 7)];
    assert_eq!(
        apply(&mut resources, &team(refs), "ferrari", None, &Packer::default()).unwrap(),
        None
    );
    assert_eq!(data(&resources, "copd"), before);
    let refs = vec![
        reference(&dir, "melbourne", "medium", 7),
        reference(&dir, "monza", "low", 7),
    ];
    let used = apply(&mut resources, &team(refs), "ferrari", None, &Packer::default()).unwrap();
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
        apply(&mut resources, &team(refs), "ferrari", None, &Packer::default()).unwrap(),
        None
    );
    assert_eq!(data(&resources, "copd"), before);
    std::fs::remove_dir_all(&dir).ok();
}

fn brake_lines(modifier: &str, gate: &str) -> Vec<u8> {
    let element = |name: &str, attrs: &[(&str, &str)], children| Element {
        kind: Kind::Element,
        pad: 0,
        name: name.as_bytes().to_vec(),
        attrs: attrs
            .iter()
            .map(|(k, v)| (k.as_bytes().to_vec(), v.as_bytes().to_vec()))
            .collect(),
        children,
        end_pad: 0,
    };
    let data = element("data", &[("grip", "1.0"), ("modifier", modifier)], Vec::new());
    let root = element(
        "brake_line_settings",
        &[],
        vec![
            element("brake_line", &[("gate", gate)], Vec::new()),
            element("curvature_modifiers", &[], vec![data]),
        ],
    );
    Document {
        root,
        tail: Vec::new(),
    }
    .to_bytes()
}

#[test]
fn brake_lines_may_differ_only_in_close_corner_modifiers() {
    let stock = brake_lines("1.170000", "4");
    assert!(near_brake_lines(&stock, &stock));
    assert!(near_brake_lines(&brake_lines("1.1586", "4"), &stock));
    assert!(!near_brake_lines(&brake_lines("1.0500", "4"), &stock));
    assert!(!near_brake_lines(&brake_lines("1.170000", "5"), &stock));
    assert!(!near_brake_lines(&[7; 16], &[8; 16]));
}

#[test]
fn a_later_stand_in_takes_its_references_from_the_later_data() {
    let dir = dir("later");
    let mut resources = stand_ins(&dir, "medium");
    let ai = SeasonAi {
        later: vec![reference(&dir, "melbourne", "medium", 7)],
        ..team(Vec::new())
    };
    let packer = Packer::default();
    assert_eq!(
        apply(&mut resources, &ai, "ferrari", None, &packer).unwrap(),
        None
    );
    let used = apply_later(&mut resources, &ai, "ferrari", None, &packer).unwrap();
    assert_eq!(used.as_deref(), Some("melbourne"));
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
    let reference = Reference::new(
        from.clone(),
        Original::new(at(&season, &from)),
        vec![(team.clone(), Original::new(stock_at(&from)))],
    );
    let file = ErpFile::open(&stock_at(&to)).unwrap();
    let mut resources: Vec<Resource> = file.erp.resources.iter().map(|r| file.load(r).unwrap()).collect();
    let ai = SeasonAi {
        package: "p".into(),
        team: team.clone(),
        refs: vec![reference],
        later: Vec::new(),
        coarse_pace: false,
    };
    assert_eq!(
        apply(&mut resources, &ai, &team, None, &Packer::default())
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
