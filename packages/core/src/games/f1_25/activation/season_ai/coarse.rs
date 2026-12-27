//! A season's pace for tracks whose AI data has fewer steps than the game's: the season's and the 2025 data are
//! read at the track's own steps the way the game reads them, and only how they differ goes into the track's.

use std::collections::BTreeMap;

use swofty_formats::pkg::{Node, Pkg, Val, Value};

use super::{
    FP32, VpBlock, VpSet, axes, f32_of, field, floats, put_floats, rescale_laps, sets, sets_mut, speed_ratio,
};

const SWITCH: &str = "SWOFTY_COARSE_SEASON_PACE";

/// Whether coarse data is given a season's pace: only when `SWOFTY_COARSE_SEASON_PACE` is `1` in the game's
/// environment, where `launch.env` in config.json overrides the launcher's own environment. It was not timed or
/// driven in the game yet.
pub fn wanted(launch_env: &BTreeMap<String, String>) -> bool {
    asked(launch_env, std::env::var(SWITCH).ok().as_deref())
}

fn asked(launch_env: &BTreeMap<String, String>, own: Option<&str>) -> bool {
    launch_env.get(SWITCH).map(String::as_str).or(own) == Some("1")
}

const GRIPS: [f32; 3] = [0.5, 0.75, 1.0];
const CORNER_SETS: usize = 18;
/// Of the 2025 and the 2026 cars, whose laps come in one more mode.
const LAP_SETS: [usize; 2] = [72, 108];
/// Where a lap set's head has the engine's efficiency, the difficulty, the mass and the grip.
const EFFICIENCY: usize = 4;
const DIFFICULTY: usize = 8;
const MASS: usize = 20;
const GRIP: usize = 24;
/// The slowest speed in m/s a ratio is made of, and how far a season's speeds may be from the 2025 ones. Data
/// outside is not used at all.
const SLOWEST: f32 = 1.0;
const RATIOS: std::ops::RangeInclusive<f32> = 0.5..=1.5;

struct Corner {
    weather: Value,
    grip: f32,
    mass: f32,
    radii: Vec<f32>,
    speeds: Vec<f32>,
}

fn corner_sets(pkg: &Pkg) -> Option<Vec<Corner>> {
    let corner = |set: &Node| {
        let number = |key: &str| f32_of(field(set, key)?.as_val()?);
        let corner = Corner {
            weather: field(set, "weather_tyre")?.as_val()?.value.clone(),
            grip: number("grip")?,
            mass: number("mass")?,
            radii: floats(field(set, "distanceList")?)?,
            speeds: floats(field(set, "speedList")?)?,
        };
        (!corner.radii.is_empty() && corner.radii.len() == corner.speeds.len()).then_some(corner)
    };
    sets(pkg)?.iter().map(corner).collect()
}

fn at(set: &VpSet, offset: usize) -> f32 {
    f32::from_le_bytes(set.head[offset..offset + 4].try_into().expect("4 bytes"))
}

/// The different values in order, None when one is no number, as in damaged data.
fn steps(values: impl Iterator<Item = f32>) -> Option<Vec<f32>> {
    let finite = |v: f32| v.is_finite().then_some(v);
    let mut steps: Vec<f32> = values.map(finite).collect::<Option<_>>()?;
    steps.sort_by(f32::total_cmp);
    steps.dedup();
    Some(steps)
}

/// Whether the data has exactly the coarse layout: every combination of its steps once.
pub(super) fn is_coarse(corners: &Pkg, laps: &[VpBlock]) -> bool {
    corner_sets(corners).is_some_and(|sets| coarse_corners(&sets))
        && !laps.is_empty()
        && laps.iter().all(|block| coarse_laps(&block.sets))
}

fn coarse_corners(sets: &[Corner]) -> bool {
    let Some(masses) = steps(sets.iter().map(|s| s.mass)) else {
        return false;
    };
    let once = |weather: &str, grip: f32, mass: f32| {
        let same = |s: &&Corner| s.weather == Value::Str(weather.into()) && s.grip == grip && s.mass == mass;
        sets.iter().filter(same).count() == 1
    };
    sets.len() == CORNER_SETS
        && masses.len() == 3
        && ["Dry", "Wet"].iter().all(|weather| {
            GRIPS
                .iter()
                .all(|grip| masses.iter().all(|mass| once(weather, *grip, *mass)))
        })
}

fn coarse_laps(sets: &[VpSet]) -> bool {
    let steps_at = |offset| steps(sets.iter().map(|s| at(s, offset)));
    let mut heads: Vec<[u8; 28]> = sets
        .iter()
        .map(|s| s.head[..28].try_into().expect("28 bytes"))
        .collect();
    heads.sort_unstable();
    heads.dedup();
    LAP_SETS.contains(&sets.len())
        && heads.len() == sets.len()
        && steps_at(EFFICIENCY) == Some(vec![1.0])
        && steps_at(DIFFICULTY) == Some(vec![0.0, 1.0])
        && steps_at(MASS).is_some_and(|masses| masses.len() == 3)
        && steps_at(GRIP) == Some(GRIPS.to_vec())
        && sets
            .iter()
            .all(|s| s.times.len() > 1 && s.times.len() == sets[0].times.len())
}

/// The two steps the game reads a corner table between at `x` (0x1406a2130 and 0x1406a21b0 of 1.0.141): past
/// either end still the last two, so the table goes on in a line.
fn around(steps: &[f32], x: f32) -> Option<(usize, usize)> {
    let last = steps.len().checked_sub(1)?;
    if last == 0 {
        return Some((0, 0));
    }
    let high = steps.partition_point(|s| *s < x).clamp(1, last);
    Some((high - 1, high))
}

/// The game's blend of two steps, linear and without limits of its own (0x14068fd10 for corners, 0x1438a8b30
/// for laps).
fn between(x: f32, (low, a): (f32, f32), (high, b): (f32, f32)) -> f32 {
    match low == high || a == b {
        true => a,
        false => a + (x - low) / (high - low) * (b - a),
    }
}

/// `x` of the steps `from` as the same place among the steps `to`: a season's cars have their own masses, and
/// each stands for the 2025 one at its place.
fn same_place(from: &[f32], to: &[f32], x: f32) -> Option<f32> {
    if from.len() != to.len() {
        return None;
    }
    let (low, high) = around(from, x)?;
    Some(between(x, (from[low], to[low]), (from[high], to[high])))
}

/// The speed of the corner table `sets` as the game reads it: over the grip, the mass and the radius.
fn corner_speed(sets: &[&Corner], grip: f32, mass: f32, radius: f32) -> Option<f32> {
    let blend = |steps: &[f32], x: f32, of: &dyn Fn(f32) -> Option<f32>| {
        let (low, high) = around(steps, x)?;
        let (low, high) = (steps[low], steps[high]);
        Some(between(x, (low, of(low)?), (high, of(high)?)))
    };
    let grips = steps(sets.iter().map(|s| s.grip))?;
    let masses = steps(sets.iter().map(|s| s.mass))?;
    blend(&grips, grip, &|g| {
        blend(&masses, mass, &|m| {
            let set = sets.iter().find(|s| s.grip == g && s.mass == m)?;
            let (low, high) = around(&set.radii, radius)?;
            let point = |i: usize| (set.radii[i], set.speeds[i]);
            Some(between(radius, point(low), point(high)))
        })
    })
}

fn of_weather<'a>(sets: &'a [Corner], weather: &Value) -> Vec<&'a Corner> {
    sets.iter().filter(|c| c.weather == *weather).collect()
}

/// The added track's corner table at the season's pace, in its own layout.
pub(super) fn corners(added: &Pkg, season: &Pkg, stock: &Pkg) -> Option<Pkg> {
    let (a, s, r) = (corner_sets(added)?, corner_sets(season)?, corner_sets(stock)?);
    let masses = |sets: &[Corner]| steps(sets.iter().map(|s| s.mass));
    let (season_masses, stock_masses) = (masses(&s)?, masses(&r)?);
    let mut out = added.clone();
    for (node, set) in sets_mut(&mut out)?.iter_mut().zip(&a) {
        let (s, r) = (of_weather(&s, &set.weather), of_weather(&r, &set.weather));
        let mass = same_place(&stock_masses, &season_masses, set.mass)?;
        let scaled = |(radius, speed): (&f32, &f32)| {
            let season = corner_speed(&s, set.grip, mass, *radius)?;
            let stock = corner_speed(&r, set.grip, set.mass, *radius)?;
            let usable = season >= SLOWEST && stock >= SLOWEST && RATIOS.contains(&(season / stock));
            usable.then(|| speed * season / stock)
        };
        let speeds: Vec<f32> = set
            .radii
            .iter()
            .zip(&set.speeds)
            .map(scaled)
            .collect::<Option<_>>()?;
        let node = node.as_obj_mut()?;
        put_floats(node.get_mut("speedList")?, &speeds)?;
        node.get_mut("mass")?.as_val_mut()?.value = Val::raw(FP32, mass.to_le_bytes()).value;
    }
    Some(out)
}

/// The lap of `sets` as the game reads it, over each of `axes` (its place in the head and the value). Past
/// either end it takes the last step (0x1438a6fe0).
fn lap(sets: &[&VpSet], axes: &[(usize, f32)]) -> Option<Vec<f32>> {
    let Some(((offset, x), rest)) = axes.split_first() else {
        return sets.first().map(|s| s.times.clone());
    };
    let steps = steps(sets.iter().map(|s| at(s, *offset)))?;
    let x = x.clamp(*steps.first()?, *steps.last()?);
    let (low, high) = around(&steps, x)?;
    let (low, high) = (steps[low], steps[high]);
    let of = |step: f32| {
        let sets: Vec<&VpSet> = sets.iter().copied().filter(|s| at(s, *offset) == step).collect();
        lap(&sets, rest)
    };
    if x == low {
        return of(low);
    }
    if x == high {
        return of(high);
    }
    let (a, b) = (of(low)?, of(high)?);
    let blended = a.iter().zip(&b).map(|(a, b)| between(x, (low, *a), (high, *b)));
    (a.len() == b.len()).then(|| blended.collect())
}

/// The lap of `block` for the use and at the steps of `set`, but for its mass.
fn lap_at(block: &VpBlock, set: &VpSet, mass: f32) -> Option<Vec<f32>> {
    let same_use = |s: &&VpSet| s.head[..4] == set.head[..4] && s.head[12..20] == set.head[12..20];
    let sets: Vec<&VpSet> = block.sets.iter().filter(same_use).collect();
    lap(
        &sets,
        &[
            (EFFICIENCY, at(set, EFFICIENCY)),
            (GRIP, at(set, GRIP)),
            (MASS, mass),
            (DIFFICULTY, at(set, DIFFICULTY)),
        ],
    )
}

/// The added track's velocity profile at the season's pace, in its own layout.
pub(super) fn laps(
    added: &[VpBlock],
    season: &[VpBlock],
    stock: &[VpBlock],
    lap_metres: Option<f32>,
) -> Option<Vec<u8>> {
    if added.len() != season.len() || season.len() != stock.len() {
        return None;
    }
    let masses = |block: &VpBlock| steps(block.sets.iter().map(|s| at(s, MASS)));
    let (mut at_season, mut at_stock) = (Vec::new(), Vec::new());
    for ((a, s), r) in added.iter().zip(season).zip(stock) {
        let (season_masses, stock_masses) = (masses(s)?, masses(r)?);
        let block = |sets| VpBlock {
            version: a.version,
            hash: a.hash,
            sets,
        };
        let (mut of_season, mut of_stock) = (Vec::new(), Vec::new());
        for set in &a.sets {
            let mass = same_place(&stock_masses, &season_masses, at(set, MASS))?;
            let mut head = set.head;
            head[MASS..MASS + 4].copy_from_slice(&mass.to_le_bytes());
            let season = VpSet {
                head,
                times: lap_at(s, set, mass)?,
            };
            let stock = VpSet {
                head: set.head,
                times: lap_at(r, set, at(set, MASS))?,
            };
            debug_assert_eq!(axes(&season), axes(&stock));
            let ratios = speed_ratio(&stock.times, &season.times);
            if !ratios.iter().all(|(_, ratio)| RATIOS.contains(ratio)) {
                return None;
            }
            of_season.push(season);
            of_stock.push(stock);
        }
        at_season.push(block(of_season));
        at_stock.push(block(of_stock));
    }
    rescale_laps(added, &at_season, &at_stock, lap_metres)
}

#[cfg(test)]
pub(crate) mod tests;
