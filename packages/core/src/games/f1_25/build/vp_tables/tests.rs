use std::path::{Path, PathBuf};

use swofty_formats::erp::{ErpFile, Packer};

use super::*;
use crate::activation::season_ai::tests::{resource, write_archive};
use crate::install::Plan;

const SEASON: &str = "sw_2008_vehicle_package";
const SPACING: f32 = 5.0;

/// The speeds of a lap of `steps`, slowest at `corners`, in metres from the line.
fn lap(steps: usize, corners: &[usize]) -> Vec<f32> {
    (0..steps - 1)
        .map(|i| {
            let away = corners.iter().map(|c| (i * 5).abs_diff(*c)).min().unwrap_or(1000);
            (30.0 + away as f32 * 0.2).min(80.0)
        })
        .collect()
}

/// A velocity table: a block of laps and one of pit lane runs, each with a set for every difficulty in `axis`
/// and every mode in `modes`, the car at `pace` of `speeds`.
fn table(speeds: &[f32], pace: f32, axis: [f32; 2], modes: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    for speeds in [speeds, &speeds[..40]] {
        out.extend(3u32.to_le_bytes());
        out.extend(0xa35bu32.to_le_bytes());
        out.extend((2 * modes.len() as u32).to_le_bytes());
        for mode in modes {
            for (difficulty, share) in [(axis[0], 1.0), (axis[1], 0.9)] {
                let mut head = [0u8; 32];
                head[4..8].copy_from_slice(&1.0f32.to_le_bytes());
                head[8..12].copy_from_slice(&difficulty.to_le_bytes());
                head[16..20].copy_from_slice(&mode.to_le_bytes());
                head[20..24].copy_from_slice(&800.0f32.to_le_bytes());
                head[24..28].copy_from_slice(&1.0f32.to_le_bytes());
                head[28..32].copy_from_slice(&(speeds.len() as u32 + 1).to_le_bytes());
                out.extend(head);
                let mut t = 0.0f32;
                out.extend(t.to_le_bytes());
                for s in speeds {
                    t += SPACING / (s * pace * share);
                    out.extend(t.to_le_bytes());
                }
            }
        }
    }
    out
}

/// The times of every set of a table.
fn sets(data: &[u8]) -> Vec<Vec<f32>> {
    let u32_at = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
    let (mut at, mut out) = (0, Vec::new());
    while at < data.len() {
        let n = u32_at(at + 8);
        at += 12;
        for _ in 0..n {
            let count = u32_at(at + 28);
            at += 32;
            out.push(
                data[at..at + 4 * count]
                    .chunks_exact(4)
                    .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                    .collect(),
            );
            at += 4 * count;
        }
    }
    out
}

/// Where the lap is slowest, in metres, one for each corner.
fn minima(times: &[f32]) -> Vec<usize> {
    let speeds: Vec<f32> = times.windows(2).map(|w| SPACING / (w[1] - w[0])).collect();
    (40..speeds.len() - 40)
        .filter(|&i| {
            let near = &speeds[i - 20..=i + 20];
            let around = &speeds[i - 40..=i + 40];
            near.iter().all(|s| speeds[i] <= *s) && around.iter().any(|s| *s > speeds[i] + 4.0)
        })
        .map(|i| i * 5)
        .collect()
}

const OLD: [usize; 4] = [835, 1715, 2110, 2525];
const NEW: [usize; 4] = [495, 1530, 1900, 2325];
const ELSEWHERE: [usize; 4] = [700, 1200, 2600, 3900];

fn archive(path: &Path, data: Vec<u8>) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    write_archive(path, vec![resource("car.vp_times", "VPTimes", data)])
}

fn data(path: &Path) -> Vec<u8> {
    let file = ErpFile::open(path).unwrap();
    let table = file.load(&file.erp.resources[0]).unwrap();
    table.fragments[0].data().unwrap()
}

#[test]
fn older_cars_get_the_longer_tracks_braking_zones_and_other_tracks_stay() {
    let dir = std::env::temp_dir().join(format!("swofty-vp-tables-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let game = dir.join("game");
    let at = |track: &str, package: &str| game.join(rel(track, package, "ferrari"));
    let later = |speeds: &[f32]| table(speeds, 1.0, [1.0, 0.4], &[0, 1, 2]);
    let old = |speeds: &[f32], pace: f32| table(speeds, pace, [1.0, 0.3], &[0, 1]);
    let new_lap = lap(1067, &NEW);
    let (old_lap, flat) = (lap(925, &OLD), lap(1154, &ELSEWHERE));
    archive(&at("madrid", LATER_AI), later(&new_lap));
    archive(&at("madrid", STOCK_AI), old(&old_lap, 0.99));
    for track in ["melbourne", "monza"] {
        archive(&at(track, LATER_AI), later(&flat));
        archive(&at(track, STOCK_AI), old(&flat, 0.99));
    }
    let mut plan = Plan::default();
    for (track, speeds) in [("madrid", &old_lap), ("melbourne", &flat), ("monza", &flat)] {
        let src = archive(&dir.join(format!("season-{track}.erp")), old(speeds, 0.92));
        plan.added.insert(rel(track, SEASON, "ferrari"), src);
    }
    // Another layout at the mended track, and the old length at a track whose own data fits: both stay.
    let own_layout = lap(1000, &NEW);
    for (track, speeds) in [("madrid", &own_layout), ("monza", &old_lap)] {
        let src = archive(&dir.join(format!("other-{track}.erp")), old(speeds, 0.95));
        plan.added
            .insert(rel(track, "sw_2009_vehicle_package", "ferrari"), src);
    }
    // A file the build puts over a stock one stays, though it holds no velocity table.
    for track in ["madrid", "monza"] {
        archive(&game.join(rel(track, STOCK_AI, "williams")), old(&old_lap, 0.99));
    }
    let bare = dir.join("bare.erp");
    write_archive(&bare, vec![resource("car.copd", "AICornering", vec![0; 16])]);
    plan.data.insert(rel("madrid", STOCK_AI, "williams"), bare);
    let asked = std::cell::RefCell::new(Vec::new());
    let original = |rel: &str| {
        asked.borrow_mut().push(rel.to_owned());
        Some(game.join(rel)).filter(|p| p.is_file())
    };
    let packer = Packer::default();
    let install = Install {
        tracks: &game.join(ASSET_ROOT).join("environment_package/tracks"),
        original: &original,
        steps: &dir.join("cache/steps.json"),
        edits: &dir.join("cache/archives"),
        out: &dir.join("out"),
        packer: &packer,
    };

    let done = rebuild(&install, &plan, &BTreeSet::new()).unwrap();

    assert_eq!(done.warnings, Vec::<String>::new());
    let files: BTreeMap<&str, &PathBuf> = done.files.iter().map(|(r, p)| (r.as_str(), p)).collect();
    let (season, stock) = (
        rel("madrid", SEASON, "ferrari"),
        rel("madrid", STOCK_AI, "ferrari"),
    );
    assert_eq!(
        files.keys().copied().collect::<Vec<_>>(),
        vec![stock.as_str(), season.as_str()]
    );
    for (rel, pace) in [(&stock, 0.99f32), (&season, 0.92)] {
        let got = sets(&data(files[rel.as_str()]));
        assert_eq!(
            got.iter().map(Vec::len).collect::<Vec<_>>(),
            [1067, 1067, 1067, 1067, 41, 41, 41, 41]
        );
        assert_eq!(minima(&got[0]), NEW, "{rel}");
        let want: f32 = new_lap.iter().map(|s| SPACING / (s * pace)).sum();
        let end = got[0].last().copied().unwrap();
        assert!((end - want).abs() / want < 0.005, "{rel}: {end} vs {want}");
    }
    assert_eq!(
        done.lines,
        ["velocity tables: madrid: 2 AI table(s) rebuilt from the 2026 ones to 1067 steps"]
    );

    // Beyond the first team, nothing of a track whose own data fits is looked at.
    assert!(!asked.borrow().contains(&rel("monza", STOCK_AI, "williams")));

    let skipped = rebuild(&install, &plan, &BTreeSet::from(["madrid".to_owned()])).unwrap();
    assert!(skipped.files.is_empty());
    std::fs::remove_dir_all(&dir).ok();
}
