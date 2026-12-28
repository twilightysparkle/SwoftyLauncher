//! A car's velocity profile rebuilt for a track that got longer: a track's 2026 data can have another number of
//! steps than the data of the older cars, which then brake where the older layout had its corners.

use super::{SPACING, VpBlock, VpSet, axes, drive, parse_vp, speed_ratio, write_vp};

/// The number of times of the first set of a profile, which is a lap.
pub(crate) fn lap_steps(data: &[u8]) -> Option<usize> {
    let count = data.get(40..44)?;
    Some(u32::from_le_bytes(count.try_into().ok()?) as usize)
}

fn steps(block: &VpBlock) -> usize {
    block.sets.iter().map(|s| s.times.len()).max().unwrap_or(0)
}

fn number(set: &VpSet, at: usize) -> f32 {
    f32::from_le_bytes(set.head[at..at + 4].try_into().expect("4 bytes"))
}

const DIFFICULTY: usize = 8;
const GRIP: usize = 20;
const WEATHER: usize = 24;

/// What a set stands for, in terms two cars' tables share: the values of the difficulty and grip axes differ
/// between cars and tracks, their order doesn't.
struct Role {
    flag: [u8; 4],
    boost: bool,
    weather: f32,
    grip: usize,
    mode: [u8; 4],
    difficulty: usize,
}

fn roles(sets: &[VpSet]) -> Vec<Role> {
    let order = |at: usize| {
        let mut values: Vec<f32> = sets.iter().map(|s| number(s, at)).collect();
        values.sort_by(f32::total_cmp);
        values.dedup();
        values
    };
    let (grips, difficulties) = (order(GRIP), order(DIFFICULTY));
    let rank = |values: &[f32], v: f32| values.partition_point(|x| x.total_cmp(&v).is_lt());
    sets.iter()
        .map(|s| Role {
            flag: s.head[..4].try_into().expect("4 bytes"),
            boost: number(s, 4) != 1.0,
            weather: number(s, WEATHER),
            grip: rank(&grips, number(s, GRIP)),
            mode: s.head[16..20].try_into().expect("4 bytes"),
            difficulty: rank(&difficulties, number(s, DIFFICULTY)),
        })
        .collect()
}

/// For each set of `own` the set of `other` nearest in what it stands for.
fn matching(own: &[VpSet], other: &[VpSet]) -> Vec<usize> {
    let theirs = roles(other);
    roles(own)
        .iter()
        .filter_map(|k| {
            let far = |r: &Role| {
                (
                    r.flag != k.flag,
                    r.boost != k.boost,
                    ((r.weather - k.weather).abs() * 1000.0) as u32,
                    r.grip.abs_diff(k.grip),
                    r.mode != k.mode,
                    r.difficulty.abs_diff(k.difficulty),
                )
            };
            (0..theirs.len()).min_by_key(|j| far(&theirs[*j]))
        })
        .collect()
}

fn same_layout(a: &[VpSet], b: &[VpSet]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| axes(a) == axes(b))
}

/// The car's profile `own` with each lap that has another number of steps than `target`, the 2026 profile of
/// the same track, rebuilt from it: the 2026 lap at the speeds the car has against the 2026 one at a track where
/// both have the same number of steps, `reference` being the car's profile there and `reference_target` the 2026
/// one. The sets and what they are for stay the car's own. None when there is nothing to rebuild or the profiles
/// don't allow it.
pub(crate) fn refit(own: &[u8], target: &[u8], reference: &[u8], reference_target: &[u8]) -> Option<Vec<u8>> {
    let mut out = parse_vp(own)?;
    let target = parse_vp(target)?;
    let reference = parse_vp(reference)?;
    let reference_target = parse_vp(reference_target)?;
    if [target.len(), reference.len(), reference_target.len()] != [out.len(); 3] {
        return None;
    }
    let mut rebuilt = false;
    for (((block, target), reference), reference_target) in
        out.iter_mut().zip(&target).zip(&reference).zip(&reference_target)
    {
        if steps(block) == steps(target) {
            continue;
        }
        if steps(reference) != steps(reference_target)
            || !same_layout(&block.sets, &reference.sets)
            || !same_layout(&target.sets, &reference_target.sets)
        {
            return None;
        }
        let matched = matching(&block.sets, &target.sets);
        if matched.len() != block.sets.len() {
            return None;
        }
        for ((set, car), j) in block.sets.iter_mut().zip(&reference.sets).zip(matched) {
            let curve = speed_ratio(&reference_target.sets[j].times, &car.times);
            if curve.is_empty() {
                return None;
            }
            set.times = drive(&target.sets[j].times, SPACING, &curve);
        }
        rebuilt = true;
    }
    rebuilt.then(|| write_vp(&out))
}
