use std::collections::BTreeMap;
use std::path::Path;

use swofty_formats::erp::{Packer, Resource};
use swofty_formats::pkg::{Arr, Obj};

use super::super::tests::{KINDS, resource, table, write_archive};
use super::super::{Fit, Original, Reference, SeasonAi, Shape, apply, parse_vp, write_vp};
use super::*;

const PACE: f32 = 0.9;
const STOCK_MASSES: [f32; 3] = [600.0, 800.0, 900.0];
const SEASON_MASSES: [f32; 3] = [500.0, 700.0, 780.0];
/// The last one is heavier than any 2025 car.
const TRACK_MASSES: [f32; 3] = [700.0, 800.0, 1000.0];
const TRACK_RADII: [f32; 4] = [10.0, 100.0, 420.0, 1000.0];
const FULL_GRIPS: [f32; 6] = [0.5, 0.6, 0.7, 0.8, 0.9, 1.0];
const DIFFICULTIES: [f32; 8] = [0.0, 0.365, 0.46, 0.565, 0.66, 0.805, 0.905, 1.0];

fn fp(v: f32) -> Node {
    Node::Val(Val::raw(FP32, v.to_le_bytes()))
}

fn list(values: impl Iterator<Item = f32>) -> Node {
    Node::Arr(Arr::new(values.map(fp).collect()))
}

/// The corner speed of a made-up 2025 car, linear in everything the game blends over.
fn speed(weather: &str, grip: f32, mass: f32, radius: f32) -> f32 {
    let wet = if weather == "Wet" { 3.0 } else { 0.0 };
    30.0 + 30.0 * grip - 0.01 * mass + 0.02 * radius - wet
}

fn corner_table(
    grips: &[f32],
    masses: &[f32],
    radii: &[f32],
    speed: &dyn Fn(&str, f32, usize, f32) -> f32,
) -> Pkg {
    let mut out = table("high", 0.0, &[]);
    let sets = sets_mut(&mut out).unwrap();
    for weather in ["Dry", "Wet"] {
        for (i, mass) in masses.iter().enumerate() {
            for grip in grips {
                sets.push(Node::Obj(Obj::new(vec![
                    (
                        Val::str("speedList"),
                        list(radii.iter().map(|r| speed(weather, *grip, i, *r))),
                    ),
                    (Val::str("weather_tyre"), Node::Val(Val::str(weather))),
                    (Val::str("timeList"), list(radii.iter().map(|r| r * 0.001))),
                    (Val::str("grip"), fp(*grip)),
                    (Val::str("distanceList"), list(radii.iter().copied())),
                    (Val::str("mass"), fp(*mass)),
                ])));
            }
        }
    }
    out
}

/// The times of a made-up 2025 car's lap at one step of 5 m, linear in everything the game blends over.
fn step_time(efficiency: f32, difficulty: f32, mass: f32, grip: f32) -> f32 {
    0.2 - 0.05 * grip + 0.00005 * mass - 0.01 * difficulty - 0.02 * (efficiency - 1.0)
}

struct Steps<'a> {
    modes: u32,
    efficiencies: &'a [f32],
    difficulties: &'a [f32],
    masses: &'a [f32],
    grips: &'a [f32],
}

fn lap_blocks(steps: &Steps, time: &dyn Fn(f32, f32, usize, f32) -> f32) -> Vec<VpBlock> {
    let block = |len: usize| {
        let mut sets = Vec::new();
        for (wet, mode) in (0..2u32).flat_map(|wet| (0..steps.modes).map(move |mode| (wet, mode))) {
            for (efficiency, grip) in steps
                .efficiencies
                .iter()
                .flat_map(|e| steps.grips.iter().map(move |g| (*e, *g)))
            {
                for (i, mass) in steps.masses.iter().enumerate() {
                    for difficulty in steps.difficulties {
                        let mut head = [0; 32];
                        head[..4].copy_from_slice(&wet.to_le_bytes());
                        head[EFFICIENCY..EFFICIENCY + 4].copy_from_slice(&efficiency.to_le_bytes());
                        head[DIFFICULTY..DIFFICULTY + 4].copy_from_slice(&difficulty.to_le_bytes());
                        head[16..20].copy_from_slice(&mode.to_le_bytes());
                        head[MASS..MASS + 4].copy_from_slice(&mass.to_le_bytes());
                        head[GRIP..GRIP + 4].copy_from_slice(&grip.to_le_bytes());
                        let step = time(efficiency, *difficulty, i, grip);
                        let times = (0..len).map(|n| n as f32 * step).collect();
                        sets.push(VpSet { head, times });
                    }
                }
            }
        }
        VpBlock {
            version: 3,
            hash: 7,
            sets,
        }
    };
    vec![block(40), block(12)]
}

fn full_corners(masses: &[f32], pace: f32) -> Pkg {
    corner_table(
        &FULL_GRIPS,
        masses,
        &[15.0, 100.0, 300.0, 500.0],
        &|weather, grip, i, radius| speed(weather, grip, STOCK_MASSES[i], radius) * pace,
    )
}

fn full_laps(masses: &[f32], pace: f32) -> Vec<VpBlock> {
    let steps = Steps {
        modes: 2,
        efficiencies: &[1.0, 1.229],
        difficulties: &DIFFICULTIES,
        masses,
        grips: &FULL_GRIPS,
    };
    lap_blocks(&steps, &|efficiency, difficulty, i, grip| {
        step_time(efficiency, difficulty, STOCK_MASSES[i], grip) / pace
    })
}

/// The track's own tables, of a car that is none of the 2025 ones.
fn track_corners(grips: &[f32]) -> Pkg {
    corner_table(grips, &TRACK_MASSES, &TRACK_RADII, &|_, grip, i, radius| {
        20.0 + 40.0 * grip - i as f32 + radius * 0.03
    })
}

fn track_laps(modes: u32) -> Vec<VpBlock> {
    let steps = Steps {
        modes,
        efficiencies: &[1.0],
        difficulties: &[0.0, 1.0],
        masses: &TRACK_MASSES,
        grips: &GRIPS,
    };
    lap_blocks(&steps, &|_, difficulty, i, grip| {
        0.15 - 0.04 * grip + 0.002 * i as f32 - 0.01 * difficulty
    })
}

/// A table keeps each different number once, so it grows by at most its new speeds and masses.
fn assert_no_larger_than_its_new_numbers(was: usize, now: usize) {
    let numbers = CORNER_SETS * TRACK_RADII.len() + TRACK_MASSES.len();
    assert!((was..=was + 4 * numbers).contains(&now), "{now} for {was}");
}

fn near(got: f32, want: f32) -> bool {
    (got / want - 1.0).abs() < 1e-3
}

#[test]
fn coarse_corners_take_how_the_season_differs_at_their_own_steps() {
    let track = track_corners(&GRIPS);
    let (season, stock) = (
        full_corners(&SEASON_MASSES, PACE),
        full_corners(&STOCK_MASSES, 1.0),
    );
    let out = corners(&track, &season, &stock).unwrap();
    let size = |pkg: &Pkg| pkg.to_bytes().unwrap().len();
    assert_no_larger_than_its_new_numbers(size(&track), size(&out));
    let (was, now) = (corner_sets(&track).unwrap(), corner_sets(&out).unwrap());
    assert!(coarse_corners(&now));
    for (was, now) in was.iter().zip(&now) {
        assert!(was.weather == now.weather && was.grip == now.grip && was.radii == now.radii);
        for (was, now) in was.speeds.iter().zip(&now.speeds) {
            assert!(near(*now, was * PACE), "{now} for {was}");
        }
    }
    let masses = steps(now.iter().map(|s| s.mass)).unwrap();
    assert!(
        near(masses[0], 600.0) && near(masses[1], 700.0) && near(masses[2], 860.0),
        "each mass is the season's at the same place: {masses:?}"
    );
}

#[test]
fn coarse_laps_take_how_the_season_differs_at_their_own_steps() {
    let (season, stock) = (full_laps(&SEASON_MASSES, PACE), full_laps(&STOCK_MASSES, 1.0));
    assert_eq!(season[0].sets.len(), 1152);
    for (modes, sets) in [(2, 72), (3, 108)] {
        let track = track_laps(modes);
        assert_eq!(track[0].sets.len(), sets);
        assert!(coarse_laps(&track[0].sets));
        let out = laps(&track, &season, &stock, None);
        if modes == 3 {
            assert!(out.is_none(), "the season has no lap of the third mode");
            continue;
        }
        let out = out.unwrap();
        assert_eq!(out.len(), write_vp(&track).len());
        let out = parse_vp(&out).unwrap();
        for (was, now) in track.iter().zip(&out) {
            assert!(coarse_laps(&now.sets));
            for (was, now) in was.sets.iter().zip(&now.sets) {
                assert_eq!(axes(was), axes(now));
                assert_eq!(at(was, DIFFICULTY), at(now, DIFFICULTY));
                let (was, now) = (was.times.last().unwrap(), now.times.last().unwrap());
                assert!(near(*now, was / PACE), "{now} for {was}");
            }
        }
    }
}

#[test]
fn past_the_last_step_corners_go_on_in_a_line_and_laps_stay() {
    let sets = corner_sets(&full_corners(&STOCK_MASSES, 1.0)).unwrap();
    let dry = of_weather(&sets, &Value::Str("Dry".into()));
    for (mass, radius) in [(550.0, 200.0), (1000.0, 200.0), (700.0, 10.0), (700.0, 1000.0)] {
        let got = corner_speed(&dry, 0.75, mass, radius).unwrap();
        assert!(near(got, speed("Dry", 0.75, mass, radius)), "{mass} {radius}");
    }
    let block = &full_laps(&STOCK_MASSES, 1.0)[0];
    let set = &track_laps(2)[0].sets[0];
    let last = |mass| *lap_at(block, set, mass).unwrap().last().unwrap();
    assert_eq!(last(1000.0), last(900.0));
    assert_eq!(last(100.0), last(600.0));
    let between = (last(800.0) + last(900.0)) / 2.0;
    assert!(near(last(850.0), between));
}

#[test]
fn a_season_too_far_from_the_2025_cars_is_not_used() {
    let (track, stock) = (track_corners(&GRIPS), full_corners(&STOCK_MASSES, 1.0));
    for pace in [0.0, 0.01, 0.4, 1.6, f32::NAN] {
        let season = full_corners(&SEASON_MASSES, pace);
        assert!(corners(&track, &season, &stock).is_none(), "{pace}");
    }
    for pace in [0.0, 0.01, f32::NAN] {
        let zero = full_corners(&STOCK_MASSES, pace);
        assert!(corners(&track, &stock, &zero).is_none(), "{pace} as the 2025 car");
    }
    let (track, stock) = (track_laps(2), full_laps(&STOCK_MASSES, 1.0));
    for pace in [0.4, 1.6] {
        let season = full_laps(&SEASON_MASSES, pace);
        assert!(laps(&track, &season, &stock, None).is_none(), "{pace}");
    }
}

#[test]
fn steps_that_are_no_numbers_are_refused() {
    let (track, season, stock) = (
        track_laps(2),
        full_laps(&SEASON_MASSES, PACE),
        full_laps(&STOCK_MASSES, 1.0),
    );
    let damaged = |laps: &[VpBlock], offset: usize, value: f32| {
        let mut laps = parse_vp(&write_vp(laps)).unwrap();
        laps[0].sets[5].head[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        laps
    };
    for offset in [EFFICIENCY, DIFFICULTY, MASS, GRIP] {
        for value in [f32::NAN, -f32::NAN, f32::INFINITY] {
            assert!(laps(&track, &damaged(&season, offset, value), &stock, None).is_none());
            assert!(laps(&track, &season, &damaged(&stock, offset, value), None).is_none());
            assert!(!coarse_laps(&damaged(&track, offset, value)[0].sets));
        }
    }
    let (track, stock) = (track_corners(&GRIPS), full_corners(&STOCK_MASSES, 1.0));
    let nan = f32::NAN;
    let mass = full_corners(&[500.0, 700.0, nan], PACE);
    let grip = corner_table(&[0.5, nan, 1.0], &SEASON_MASSES, &[15.0, 500.0], &|_, _, _, _| {
        40.0
    });
    for damaged in [mass, grip] {
        assert!(corners(&track, &damaged, &stock).is_none());
        assert!(corners(&track, &stock, &damaged).is_none());
    }
}

#[test]
fn only_the_exact_coarse_layout_counts() {
    let laps = track_laps(2);
    assert!(is_coarse(&track_corners(&GRIPS), &laps));
    assert!(!is_coarse(&track_corners(&[0.5, 0.7, 1.0]), &laps));
    assert!(!is_coarse(&track_corners(&[0.5, 1.0]), &laps));
    assert!(!is_coarse(&full_corners(&STOCK_MASSES, 1.0), &laps));
    assert!(!is_coarse(&track_corners(&GRIPS), &full_laps(&STOCK_MASSES, 1.0)));
    let mut twice = track_laps(2);
    twice[0].sets[1].head = twice[0].sets[0].head;
    assert!(!is_coarse(&track_corners(&GRIPS), &twice));
    let mut cut = track_laps(2);
    cut[1].sets[3].times.pop();
    assert!(!is_coarse(&track_corners(&GRIPS), &cut));
}

fn resources(at: &str, corners: &Pkg, laps: &[VpBlock], mass: f32) -> Vec<Resource> {
    let data = |ext: &str| match ext {
        "copd" => corners.to_bytes().unwrap(),
        "vp_times" => write_vp(laps),
        "brakelinesettings" => vec![7; 16],
        _ => table("high", mass, &[&[mass, mass * 2.0]]).to_bytes().unwrap(),
    };
    KINDS
        .iter()
        .map(|(ext, kind)| resource(&format!("{at}.{ext}"), kind, data(ext)))
        .collect()
}

/// A team's AI data as a track with the coarse layout ships it.
pub(crate) fn coarse_data(at: &str) -> Vec<Resource> {
    resources(at, &track_corners(&GRIPS), &track_laps(2), 700.0)
}

/// A season's data of a track of the game, with the game's own.
pub(crate) fn full_reference(dir: &Path) -> Reference {
    reference_at(dir, PACE)
}

fn reference_at(dir: &Path, pace: f32) -> Reference {
    let made = |name: &str, masses: &[f32], pace| {
        let data = resources(
            "eaid://x",
            &full_corners(masses, pace),
            &full_laps(masses, pace),
            masses[1],
        );
        Original::new(write_archive(&dir.join(name), data))
    };
    let season = made("season.erp", &SEASON_MASSES, pace);
    let stock = made("stock.erp", &STOCK_MASSES, 1.0);
    Reference::new("catalunya".into(), season, vec![("ferrari".into(), stock)])
}

#[test]
fn a_coarse_stand_in_gets_the_seasons_pace_and_keeps_its_layout() {
    let dir = std::env::temp_dir().join(format!("swofty-coarse-ai-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let season = SeasonAi {
        package: "sw_2008_vehicle_package".into(),
        team: "ferrari".into(),
        refs: vec![full_reference(&dir)],
        later: Vec::new(),
        coarse_pace: true,
    };
    let packer = Packer::default();
    let was = coarse_data("eaid://y");
    let shape = Shape::of(&was, true);
    assert!(shape.is_coarse());
    assert!(season.refs[0].may_fit("lotus", &shape, Fit::Same));
    let mut now = was.clone();
    let used = apply(&mut now, &season, "lotus", Some(&shape), None, &packer).unwrap();
    assert_eq!(used.as_deref(), Some("catalunya"));
    let size = |resources: &[Resource], ext: &str| super::super::data_in(resources, ext).unwrap().len();
    assert_eq!(size(&now, "vp_times"), size(&was, "vp_times"));
    assert_no_larger_than_its_new_numbers(size(&was, "copd"), size(&now, "copd"));
    assert!(Shape::of(&now, true).is_coarse());

    let mut unknown = resources(
        "eaid://y",
        &track_corners(&[0.5, 0.7, 1.0]),
        &track_laps(2),
        700.0,
    );
    let before = format!("{unknown:?}");
    let shape = Shape::of(&unknown, true);
    for shape in [None, Some(&shape)] {
        let used = apply(&mut unknown, &season, "lotus", shape, None, &packer).unwrap();
        assert_eq!(used, None);
        assert_eq!(format!("{unknown:?}"), before);
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// How often a reference was tried in vain for a stand-in with this data.
fn tries(season: &SeasonAi, data: &[Resource]) -> usize {
    let scaled = || {
        season.refs[0]
            .tried
            .scaled
            .load(std::sync::atomic::Ordering::Relaxed)
    };
    let before = scaled();
    let shape = Shape::of(data, true);
    let mut data = data.to_vec();
    let used = apply(&mut data, season, "lotus", Some(&shape), None, &Packer::default()).unwrap();
    assert_eq!(used, None);
    scaled() - before
}

#[test]
fn a_season_that_cannot_help_coarse_data_is_not_tried_over_and_over() {
    let dir = std::env::temp_dir().join(format!("swofty-coarse-tries-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let season = |refs| SeasonAi {
        package: "sw_2008_vehicle_package".into(),
        team: "ferrari".into(),
        refs,
        later: Vec::new(),
        coarse_pace: true,
    };
    let with_laps = |laps: &[VpBlock]| resources("eaid://y", &track_corners(&GRIPS), laps, 700.0);

    let usable = season(vec![full_reference(&dir)]);
    let more_modes = with_laps(&track_laps(3));
    assert!(Shape::of(&more_modes, true).is_coarse());
    assert_eq!(
        tries(&usable, &more_modes),
        0,
        "the season has no lap of the third mode"
    );

    let too_slow = season(vec![reference_at(&dir, 0.4)]);
    let data = with_laps(&track_laps(2));
    assert_eq!(tries(&too_slow, &data), 1);
    assert_eq!(tries(&too_slow, &data), 0, "the same data is refused again");
    let mut other = track_laps(2);
    other[0].sets[0].times[1] *= 1.01;
    assert_eq!(
        tries(&too_slow, &with_laps(&other)),
        1,
        "other data may be usable"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn coarse_data_is_left_with_the_switch_off() {
    let dir = std::env::temp_dir().join(format!("swofty-coarse-off-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let season = SeasonAi {
        package: "sw_2008_vehicle_package".into(),
        team: "ferrari".into(),
        refs: vec![full_reference(&dir)],
        later: Vec::new(),
        coarse_pace: false,
    };
    let mut data = coarse_data("eaid://y");
    let before = format!("{data:?}");
    let shape = Shape::of(&data, false);
    assert!(!shape.is_coarse());
    assert!(!season.refs[0].may_fit("lotus", &shape, Fit::Same));
    for shape in [None, Some(&shape)] {
        let used = apply(&mut data, &season, "lotus", shape, None, &Packer::default()).unwrap();
        assert_eq!(used, None);
        assert_eq!(format!("{data:?}"), before);
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_pace_is_given_only_when_asked_for() {
    let none = BTreeMap::new();
    let set = |v: &str| BTreeMap::from([(SWITCH.to_owned(), v.to_owned())]);
    assert!(!asked(&none, None));
    assert!(!asked(&none, Some("0")));
    assert!(asked(&none, Some("1")));
    assert!(asked(&set("1"), None));
    assert!(!asked(&set("0"), Some("1")));
}
