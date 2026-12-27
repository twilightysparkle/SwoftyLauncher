//! Which points a thinned AI line keeps, by the older rule and by the one a line file asks for with `"thinning": 2`.

use swofty_formats::unreal::iostore::StoreEntry;

use super::super::super::{Planned, lap_ratio, level, plan, reverse};
use super::super::thin;
use super::*;
use crate::games::f1_manager_24::build::addons::{Kind, OnAddon};
use crate::games::f1_manager_24::build::apply::Ctx;
use crate::games::f1_manager_24::build::records::{Record, Resolved};
use crate::games::f1_manager_24::car_data::tests::zen;

/// The points of [`winding`] the older rule keeps, which every line file without the field stays on.
const OLD_LAP: &[usize] = &[
    0, 5, 9, 11, 15, 20, 25, 29, 32, 34, 37, 48, 51, 54, 61, 63, 67, 75, 80, 83, 86, 88, 91, 94, 107, 111,
    121, 125, 128, 131, 133, 144, 149, 150, 157, 165, 169, 173, 177, 186, 189, 192, 202, 203, 214, 224, 228,
    230, 232, 237, 245, 255, 265, 268, 271, 275, 283, 287, 288, 292, 308, 311, 313, 317, 323, 327, 331, 342,
    352, 361, 365, 367, 369, 372, 376, 381, 391, 397, 408, 411, 413, 416, 423, 426, 437, 446, 451, 455, 461,
    464, 467, 471, 480, 490, 497, 503, 506, 508, 511, 514, 518, 526, 531, 532, 535, 538, 548, 552, 555, 562,
    564, 568, 576, 577, 584, 589, 592, 595, 604, 609, 613, 626, 628, 633,
];
const OLD_PIT: &[usize] = &[0, 5, 10, 13, 17, 22, 25, 30, 35, 39, 45, 52, 56, 60];
/// The ones the newer rule keeps.
const NEW_LAP: &[usize] = &[
    0, 5, 9, 11, 15, 20, 26, 29, 32, 36, 40, 45, 48, 51, 53, 61, 63, 66, 75, 80, 83, 88, 92, 96, 106, 110,
    117, 121, 123, 128, 133, 140, 143, 146, 149, 150, 152, 162, 169, 173, 177, 186, 189, 192, 199, 202, 203,
    206, 214, 224, 228, 232, 236, 245, 255, 259, 265, 268, 271, 275, 282, 285, 287, 288, 291, 298, 308, 313,
    317, 323, 327, 331, 337, 342, 353, 361, 365, 369, 374, 384, 393, 399, 408, 413, 418, 423, 426, 428, 438,
    446, 451, 456, 461, 464, 467, 471, 480, 489, 493, 500, 504, 508, 511, 515, 523, 529, 531, 532, 536, 541,
    548, 552, 555, 562, 564, 566, 576, 577, 580, 584, 589, 594, 604, 609, 622, 626, 628, 630, 634,
];
const NEW_PIT: &[usize] = &[
    0, 1, 6, 8, 9, 11, 14, 17, 19, 22, 25, 30, 35, 39, 41, 45, 50, 52, 53, 56, 59, 60,
];

/// A made-up 6 km lap with a point every 9 m: 59 of its points have to stay, so few are left for its long, quick
/// bends, which is where the older rule drew a real track's line off the road. The pit lane runs 20 m inside it.
fn winding(widths: [f32; 2]) -> AiLine {
    let at = |i: usize, inside: f64| {
        let a = std::f64::consts::TAU * i as f64 / 640.0;
        let r = 80000.0 + 12000.0 * (4.0 * a).sin() + 6000.0 * (9.0 * a).sin() + 1200.0 * (23.0 * a).sin()
            - inside;
        [r * a.cos(), r * a.sin(), 0.0].map(|v: f64| (v * 10.0 + 0.5).floor() / 10.0)
    };
    let lap: Vec<[f64; 3]> = (0..640).map(|i| at(i, 0.0)).collect();
    let pit: Vec<[f64; 3]> = (0..=60)
        .map(|i| at(20 + i, 2000.0 * (i.min(60 - i) as f64 / 8.0).min(1.0)))
        .collect();
    AiLine {
        start: lap[0],
        pit_stops: vec![pit[25], pit[35]],
        widths: vec![widths; lap.len()],
        lap,
        pit,
        ..AiLine::default()
    }
}

fn asked(ai: &AiLine) -> AiLine {
    AiLine {
        thinning: Some(THINNING),
        ..ai.clone()
    }
}

/// What `run` makes with [`thin::thin`] on `threads` threads.
fn on_threads<T>(threads: usize, run: impl FnOnce() -> T) -> T {
    thin::ON.set(Some(threads));
    let made = run();
    thin::ON.set(None);
    made
}

/// What `run` makes when no search ends at a round that changes nothing.
fn without_the_stop<T>(run: impl FnOnce() -> T) -> T {
    thin::RUN_ON.set(true);
    let made = run();
    thin::RUN_ON.set(false);
    made
}

/// The curve the game runs through `nodes`.
fn drawn(nodes: &[[f64; 3]], closed: bool) -> Vec<[f64; 3]> {
    let n = nodes.len();
    let near = |i: usize, d: usize| match closed {
        true => nodes[(i + d + n - 1) % n],
        false => nodes[(i + d).clamp(1, n) - 1],
    };
    let mut out = Vec::new();
    for i in 0..if closed { n } else { n - 1 } {
        for s in 0..24 {
            let u = s as f64 / 24.0;
            let [a, b, c, d] = [0, 1, 2, 3].map(|d| near(i, d));
            let a = if a == b {
                [2.0 * b[0] - c[0], 2.0 * b[1] - c[1], 2.0 * b[2] - c[2]]
            } else {
                a
            };
            let d = if d == c {
                [2.0 * c[0] - b[0], 2.0 * c[1] - b[1], 2.0 * c[2] - b[2]]
            } else {
                d
            };
            out.push(catmull(a, b, c, d, u));
        }
    }
    out.push(if closed { nodes[0] } else { nodes[n - 1] });
    out
}

/// How far, in metres, `curve` passes `q` by: on its right (+), on its left (-).
fn passes(q: [f64; 3], curve: &[[f64; 3]]) -> f64 {
    let (k, _, _, away) = project(curve, &(0..curve.len()).collect::<Vec<usize>>(), false, q);
    let (a, b) = (curve[k], curve[k + 1]);
    match (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]) > 0.0 {
        true => -away,
        false => away,
    }
}

/// How far `made`'s curve is from the points of `ai`: the furthest on the lap, the most a car hangs over an edge of
/// the lap (0 when it never does), and the furthest in the pit lane.
fn off(made: &Component, ai: &AiLine) -> [f64; 3] {
    let pos: Vec<[f64; 3]> = made.nodes.iter().map(|n| n.pos).collect();
    let (lap, pit) = pos.split_at(made.track_nodes as usize);
    let (lap, pit) = (drawn(lap, true), drawn(pit, false));
    let mut out = [0.0f64; 3];
    for (q, w) in ai.lap.iter().zip(&ai.widths) {
        let e = passes(*q, &lap);
        let room = f64::from(w[usize::from(e <= 0.0)]) - 1.0;
        out[0] = out[0].max(e.abs());
        out[1] = out[1].max(e.abs() - room);
    }
    for q in &ai.pit[1..ai.pit.len() - 1] {
        out[2] = out[2].max(passes(*q, &pit).abs());
    }
    out
}

/// The furthest `made`'s curve passes above or below a point of `ai`, on the lap or in the pit lane.
fn above_or_below(made: &Component, ai: &AiLine) -> f64 {
    let pos: Vec<[f64; 3]> = made.nodes.iter().map(|n| n.pos).collect();
    let (lap, pit) = pos.split_at(made.track_nodes as usize);
    let mut worst = 0.0f64;
    for (points, curve) in [
        (&ai.lap[..], drawn(lap, true)),
        (&ai.pit[1..ai.pit.len() - 1], drawn(pit, false)),
    ] {
        let all: Vec<usize> = (0..curve.len()).collect();
        for q in points {
            let (k, on, ..) = project(&curve, &all, false, *q);
            let (a, b) = (curve[k], curve[k + 1]);
            let z = a[2] + (b[2] - a[2]) * on / metres(a, b).max(1e-9);
            worst = worst.max((z - q[2]).abs() / 100.0);
        }
    }
    worst
}

/// Which points of `ai` the nodes of `made` stand on, on the lap and in the pit lane.
fn kept(made: &Component, ai: &AiLine) -> (Vec<usize>, Vec<usize>) {
    let t = made.track_nodes as usize;
    let on = |points: &[[f64; 3]], nodes: &[Node]| -> Vec<usize> {
        nodes
            .iter()
            .map(|n| points.iter().position(|q| *q == n.pos).unwrap())
            .collect()
    };
    let last = made.nodes.len() - 2;
    let mut lane = on(&ai.pit, &made.nodes[t + 2..last]);
    lane.insert(0, 0);
    lane.push(ai.pit.len() - 1);
    (on(&ai.lap, &made.nodes[..t]), lane)
}

#[test]
fn a_line_file_without_the_field_keeps_the_points_it_always_did() {
    let ai = winding([3.0, 3.0]);
    let made = from_ai(&ai, &oval()).unwrap();
    let (lap, pit) = kept(&made, &ai);
    assert_eq!((lap.as_slice(), pit.as_slice()), (OLD_LAP, OLD_PIT));
}

#[test]
fn a_line_file_that_asks_for_it_keeps_the_car_on_the_road_where_the_older_rule_does_not() {
    for widths in [[3.0, 3.0], [1.3, 8.0], [8.0, 1.3]] {
        let ai = winding(widths);
        let host = oval();
        let (old, new) = (from_ai(&ai, &host).unwrap(), from_ai(&asked(&ai), &host).unwrap());
        let (was, is) = (off(&old, &ai), off(&new, &ai));
        println!("{widths:?}: {was:.2?} -> {is:.2?}");
        assert!(was[0] > 2.0 && was[1] > 0.3 && was[2] > 1.5, "{was:?}");
        assert!(is[0] < 1.6 && is[1] < 0.25 && is[2] < 0.6, "{is:?}");
        if widths == [3.0, 3.0] {
            assert!(is[0] < 0.8 && is[1] == 0.0, "{is:?}");
            let (lap, pit) = kept(&new, &ai);
            assert_eq!((lap.as_slice(), pit.as_slice()), (NEW_LAP, NEW_PIT));
        }
    }
}

#[test]
fn a_line_file_that_asks_for_it_keeps_the_line_near_the_road_in_height_over_crests() {
    let mut ai = winding([3.0, 3.0]);
    let crest = |i: usize| {
        let a = std::f64::consts::TAU * i as f64 / 640.0;
        (1000.0 * (31.0 * a).sin() + 0.5).floor() / 10.0
    };
    for (i, q) in ai.lap.iter_mut().enumerate() {
        q[2] = crest(i);
    }
    for (i, q) in ai.pit.iter_mut().enumerate() {
        q[2] = crest(20 + i);
    }
    ai.start = ai.lap[0];
    ai.pit_stops = vec![ai.pit[25], ai.pit[35]];
    let host = oval();
    let (old, new) = (from_ai(&ai, &host).unwrap(), from_ai(&asked(&ai), &host).unwrap());
    let (was, is) = (above_or_below(&old, &ai), above_or_below(&new, &ai));
    println!("{was:.2} -> {is:.2}, {:.2?}", off(&new, &ai));
    assert!(was > 0.7 && is < 0.3, "{was} -> {is}");
    assert_eq!(off(&new, &ai)[1], 0.0);
}

/// On these made-up laps holding the height at 15 or 30 cm takes the car 7 to 35 cm over the edge, and leaving the
/// height alone keeps it on the road.
#[test]
fn a_crest_never_costs_the_car_the_road_beside_it() {
    let host = oval();
    for k in [4, 84, 131] {
        let ai = made_lap(k);
        let (old, new) = (from_ai(&ai, &host).unwrap(), from_ai(&asked(&ai), &host).unwrap());
        let (was, is) = (off(&old, &ai)[1], off(&new, &ai)[1]);
        println!(
            "lap {k}: {was:.2} -> {is:.2}, {:.2} high",
            above_or_below(&new, &ai)
        );
        assert!(was > 0.02 && is <= 0.02, "lap {k}: {was} -> {is}");
    }
}

#[test]
fn a_line_thinned_by_its_curve_is_a_whole_race_line_with_the_same_corners_and_marks() {
    let ai = winding([3.0, 3.0]);
    let host = oval();
    let (old, new) = (from_ai(&ai, &host).unwrap(), from_ai(&asked(&ai), &host).unwrap());
    valid(&new);
    reaches_past_the_last_pit_node(&new);
    falls_to_each_apex(&new);
    assert!(new.nodes.len() <= THIN_BY_CURVE, "{} nodes", new.nodes.len());
    assert!((lap_metres(&new) - lap_metres(&old)).abs() < 15.0);
    assert_eq!(new.corners, old.corners);
    let marks = |c: &Component| [c.finish, c.start, c.pit_entrance, c.pit_exit].map(|k| c.nodes[idx(k)].pos);
    assert_eq!(marks(&new), marks(&old));
    let apexes = |c: &Component| -> Vec<([f64; 3], f32)> {
        c.nodes[..c.track_nodes as usize]
            .iter()
            .filter(|n| n.node_type == 0 && n.max_speed < FLAT_OUT)
            .map(|n| (n.pos, n.max_speed))
            .collect()
    };
    assert_eq!(apexes(&new), apexes(&old));
    assert_eq!(Component::parse(&new.to_bytes()).unwrap(), new);
}

#[test]
fn a_line_with_few_points_is_not_thinned_whatever_its_file_asks_for() {
    let mut ai = winding([3.0, 3.0]);
    ai.lap = ai.lap.iter().copied().step_by(8).collect();
    ai.widths.clear();
    ai.pit = ai.pit.iter().copied().step_by(4).collect();
    let host = oval();
    assert_eq!(from_ai(&asked(&ai), &host).unwrap(), from_ai(&ai, &host).unwrap());
}

#[test]
fn a_line_file_that_asks_for_a_rule_this_launcher_lacks_says_to_update_it() {
    let line = |more: &str| {
        format!(r#"{{"lap": [[0, 0, 0]], "pit": [[0, 0, 0]], "start": [0, 0, 0]{more}}}"#).into_bytes()
    };
    let asks = |more: &str| match read(&line(more)) {
        Ok(Source::Ai(ai)) => Ok(ai.thinning),
        Ok(Source::Splice(_)) => panic!("a splice"),
        Err(e) => Err(e.to_string()),
    };
    assert_eq!(asks(""), Ok(None));
    assert_eq!(asks(r#", "thinning": 2"#), Ok(Some(2)));
    for newer in [
        r#", "thinning": 3"#,
        r#", "thinning": 3, "something_new": true"#,
        r#", "thinning": "curve""#,
    ] {
        assert_eq!(asks(newer), Err(NEWER.to_owned()), "{newer}");
    }
    assert!(
        asks(r#", "something_new": true"#)
            .unwrap_err()
            .contains("did not match any variant")
    );
    assert!(read(b"not json").is_err());
}

/// What the older and the newer rule keep of each lap of [`made_lap`], a lap to a line: the race line's nodes, then the
/// lap's and the pit lane's kept points as bits in hex digits, lowest first, for the one rule and for the other. A
/// version of both rules in another language wrote it, so the two check each other.
const MADE_LAPS: &str = include_str!("made_laps.txt");

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) % n
    }

    fn thousandths(&mut self, n: u64) -> f64 {
        self.below(n) as f64 / 1000.0
    }
}

/// Made-up lap `k`: 60 to 440 points over up to six waves, hills, crests, a road of changing width, a pit lane, and on some
/// a start or finish between two points.
fn made_lap(k: usize) -> AiLine {
    use std::f64::consts::TAU;
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15u64.wrapping_mul(k as u64 + 1));
    let d = &mut dice;
    let (least, more) = [(60, 30), (150, 60), (200, 100), (250, 100), (300, 140)][k % 5];
    let n = (least + d.below(more)) as usize;
    let step = 500 + d.below(900);
    let radius = (n as u64 * step) as f64 / TAU;
    let waves: Vec<(f64, f64, f64)> = (0..3 + d.below(3))
        .map(|_| {
            let h = (2 + d.below(24)) as f64;
            (h, radius * d.below(1100) as f64 / 1000.0 / h, d.thousandths(6283))
        })
        .collect();
    let hill = d.below(1500) as f64;
    let turned = d.thousandths(6283);
    let inside = (1500 + d.below(1500)) as f64;
    let m = [25, 40, 50, 60, 60][k % 5] + d.below(15) as usize;
    let from = 5 + d.below((n - m - 10) as u64) as usize;
    let w: Vec<f32> = (0..8).map(|_| (17 + d.below(110)) as f32 / 16.0).collect();
    let crests = (6 + d.below(24)) as f64;
    let crest = d.below(150) as f64;
    let at = |i: usize, off: f64| {
        let a = TAU * i as f64 / n as f64;
        let wave = waves
            .iter()
            .fold(0.0, |sum, (h, b, p)| sum + b * (h * a + p).sin());
        let r = radius + wave - off;
        let z = hill * (2.0 * a + turned).sin() + crest * (crests * a + turned).sin();
        [r * a.cos(), r * a.sin(), z].map(|v| (v * 10.0 + 0.5).floor() / 10.0)
    };
    let lap: Vec<[f64; 3]> = (0..n).map(|i| at(i, 0.0)).collect();
    let pit: Vec<[f64; 3]> = (0..=m)
        .map(|i| at(from + i, inside * (i.min(m - i) as f64 / 8.0).min(1.0)))
        .collect();
    let between = |i: usize, f: u64| {
        let (a, b) = (lap[i], lap[(i + 1) % n]);
        [0, 1, 2].map(|j| a[j] + (b[j] - a[j]) * f as f64 / 8.0)
    };
    let s = d.below(n as u64) as usize;
    let start = between(s, d.below(8));
    let finish = (d.below(3) != 0).then(|| {
        let e = d.below(n as u64) as usize;
        between(e, d.below(8))
    });
    let pit_stops = match d.below(4) {
        0 => Vec::new(),
        _ => {
            let b = m / 3 + d.below(4) as usize;
            vec![pit[b], pit[b + m / 4]]
        }
    };
    AiLine {
        start,
        finish,
        pit_stops,
        widths: (0..n).map(|i| [w[i * 4 / n], w[4 + i * 4 / n]]).collect(),
        lap,
        pit,
        ..AiLine::default()
    }
}

/// The nodes of `made` and which points of `ai` they stand on, as [`MADE_LAPS`] has them.
fn kept_bits(made: &Component, ai: &AiLine) -> String {
    let t = made.track_nodes as usize;
    let bits = |points: &[[f64; 3]], nodes: &[Node], ends: bool| -> String {
        points
            .chunks(4)
            .enumerate()
            .map(|(c, four)| {
                let on = |j: usize, q: &[f64; 3]| {
                    let i = c * 4 + j;
                    (ends && (i == 0 || i + 1 == points.len())) || nodes.iter().any(|n| n.pos == *q)
                };
                let v = four
                    .iter()
                    .enumerate()
                    .fold(0, |v, (j, q)| v | (u32::from(on(j, q)) << j));
                char::from_digit(v, 16).unwrap()
            })
            .collect()
    };
    format!(
        "{} {} {}",
        made.nodes.len(),
        bits(&ai.lap, &made.nodes[..t], false),
        bits(&ai.pit, &made.nodes[t + 2..made.nodes.len() - 2], true)
    )
}

/// How far (metres) before the first pit stop the limiter zone the game makes of `c` begins, and how far behind the
/// last one it ends. A line file's zone is 40 m around the stops, out to the first kept node behind it.
fn limiter_around_stops(c: &Component) -> Option<[f64; 2]> {
    let (Some(start), Some(end)) = game_limiter(c) else {
        return None;
    };
    let line = line_of(c);
    let stops = || {
        c.pit_stops
            .iter()
            .map(|q| line.arc(idx(q.node), q.distance as f64, false))
    };
    Some([
        stops().fold(f64::INFINITY, f64::min) - line.arc(start, 0.0, false),
        line.arc(end, 0.0, false) - stops().fold(f64::NEG_INFINITY, f64::max),
    ])
}

/// Whether the limiter zone the game makes of `c` holds every pit stop's nearest point of `ai`'s pit lane and each kept
/// point up to 25 m along the lane from it.
fn limiter_covers_stops(c: &Component, ai: &AiLine) -> bool {
    let (Some(start), Some(end)) = game_limiter(c) else {
        return false;
    };
    let metres = |a: &[f64; 3], b: &[f64; 3]| {
        let d = [0, 1, 2].map(|i| (a[i] - b[i]) / 100.0);
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    };
    let mut along = vec![0.0];
    for two in ai.pit.windows(2) {
        along.push(along[along.len() - 1] + metres(&two[0], &two[1]));
    }
    let node =
        |j: usize| (c.track_nodes as usize + 2..c.nodes.len() - 2).find(|&k| c.nodes[k].pos == ai.pit[j]);
    ai.pit_stops.iter().all(|q| {
        let stop = (0..ai.pit.len())
            .min_by(|&a, &b| metres(&ai.pit[a], q).total_cmp(&metres(&ai.pit[b], q)))
            .unwrap();
        node(stop).is_some()
            && (0..ai.pit.len())
                .filter(|&j| (along[j] - along[stop]).abs() <= 25.0)
                .filter_map(node)
                .all(|k| (start..=end).contains(&k))
    })
}

/// Checks every sixteenth made-up lap from `first`, so that each test stays short on a slow runner. The points are held
/// against the other version's, every other lap on 4 threads; four laps are also made on both, and with no early stop.
fn made_laps_from(first: usize) {
    let host = oval();
    let rows: Vec<&str> = MADE_LAPS.lines().collect();
    assert_eq!(rows.len(), 100);
    for (k, row) in rows.iter().enumerate().skip(first).step_by(16) {
        let ai = made_lap(k);
        let threads = if k % 2 == 0 { 4 } else { 1 };
        let old = from_ai(&ai, &host).unwrap();
        let new = on_threads(threads, || from_ai(&asked(&ai), &host).unwrap());
        let seen = thin::SEEN.take();
        // Every fifth made-up lap is so short that all its points stay and nothing is searched.
        assert_eq!(seen.len(), if k % 5 == 0 { 0 } else { 12 }, "lap {k} searches");
        assert!(seen.iter().all(|s| s.end != thin::End::Limit), "lap {k} {seen:?}");
        if k % 25 == 1 {
            let other = on_threads(5 - threads, || from_ai(&asked(&ai), &host).unwrap());
            assert!(other == new, "lap {k} on 1 and 4 threads");
        }
        if k % 25 == 1 || seen.iter().any(|s| s.end == thin::End::Repeated) {
            same_without_the_stop(&ai, &new, &seen, &format!("lap {k}"));
        }
        let got = format!("{} {}", kept_bits(&old, &ai), kept_bits(&new, &ai));
        assert_eq!(got, *row, "lap {k}");
        assert_eq!(game_limiter(&new), marked_limiter(&new), "lap {k}");
        assert!(limiter_covers_stops(&new, &ai), "lap {k}");
        assert!(limiter_covers_stops(&old, &ai), "lap {k}, older rule");
    }
}

/// Every search that stood still keeps the points the full number of rounds keeps, and every other one doesn't change.
fn same_without_the_stop(ai: &AiLine, made: &Component, seen: &[thin::Seen], name: &str) {
    let host = oval();
    thin::SEEN.take();
    let full = without_the_stop(|| on_threads(4, || from_ai(&asked(ai), &host).unwrap()));
    let whole = thin::SEEN.take();
    assert!(full == *made, "{name} without the stop");
    assert_eq!(seen.len(), whole.len(), "{name}");
    for (i, (s, w)) in seen.iter().zip(&whole).enumerate() {
        assert_eq!(s.kept, w.kept, "{name} search {i}");
        let (end, rounds) = match s.end {
            thin::End::Repeated => (thin::End::Limit, thin::ROUNDS),
            end => (end, s.rounds),
        };
        assert_eq!((w.end, w.rounds), (end, rounds), "{name} search {i}");
    }
}

/// Made-up lap `k` with its first quarter as narrow as the car: the searches `still`, and no others, come to stand still.
fn stands_still(k: usize, still: &[usize]) {
    let host = oval();
    let mut ai = made_lap(k);
    let n = ai.lap.len();
    for w in ai.widths.iter_mut().take(n.div_ceil(4)) {
        *w = [1.0; 2];
    }
    let new = on_threads(4, || from_ai(&asked(&ai), &host).unwrap());
    let seen = thin::SEEN.take();
    let stood: Vec<usize> = (0..seen.len())
        .filter(|&i| seen[i].end == thin::End::Repeated)
        .collect();
    assert_eq!(stood, still, "lap {k}");
    assert!(seen.iter().all(|s| s.end != thin::End::Limit), "lap {k}");
    same_without_the_stop(&ai, &new, &seen, &format!("lap {k}"));
}

#[test]
fn searches_that_stand_still_end_with_the_points_all_rounds_keep_on_lap_21() {
    stands_still(21, &[6, 8, 10]);
}

#[test]
fn searches_that_stand_still_end_with_the_points_all_rounds_keep_on_lap_91() {
    stands_still(91, &[3, 7, 11]);
}

#[test]
fn searches_that_stand_still_end_with_the_points_all_rounds_keep_on_lap_141() {
    stands_still(141, &[2, 3, 7, 10, 11]);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_first_made_up_laps() {
    made_laps_from(0);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_second_made_up_laps() {
    made_laps_from(1);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_third_made_up_laps() {
    made_laps_from(2);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_fourth_made_up_laps() {
    made_laps_from(3);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_fifth_made_up_laps() {
    made_laps_from(4);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_sixth_made_up_laps() {
    made_laps_from(5);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_seventh_made_up_laps() {
    made_laps_from(6);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_eighth_made_up_laps() {
    made_laps_from(7);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_ninth_made_up_laps() {
    made_laps_from(8);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_tenth_made_up_laps() {
    made_laps_from(9);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_eleventh_made_up_laps() {
    made_laps_from(10);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_twelfth_made_up_laps() {
    made_laps_from(11);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_thirteenth_made_up_laps() {
    made_laps_from(12);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_fourteenth_made_up_laps() {
    made_laps_from(13);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_fifteenth_made_up_laps() {
    made_laps_from(14);
}

#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_sixteenth_made_up_laps() {
    made_laps_from(15);
}

#[test]
fn the_switch_for_the_older_rule_thins_a_marked_line_as_an_unmarked_one() {
    let ai = winding([3.0, 3.0]);
    let host = oval();
    let old = from_ai(&ai, &host).unwrap();
    let marked = asked(&ai);
    assert_ne!(from_ai(&marked, &host).unwrap(), old);
    // SAFETY: nextest runs every test in a process of its own.
    unsafe { std::env::set_var(OLD_THINNING_ENV, "1") };
    let switched = from_ai(&marked, &host);
    unsafe { std::env::remove_var(OLD_THINNING_ENV) };
    assert_eq!(switched.unwrap(), old);
}

/// A game whose every level is a made-up one with [`oval`] as its race line.
struct Ovals;

impl Stock for Ovals {
    fn size(&self, rel: &str) -> Result<u64> {
        Err(Error::Other(format!("{rel}: no sizes here")))
    }

    fn file(&self, rel: &str) -> Result<Vec<u8>> {
        Err(Error::Other(format!("{rel}: no files here")))
    }

    fn package(&self, _: &str) -> Result<Vec<u8>> {
        let level = zen("/Game/Circuits/Bahrain/RaceTrackSpline", &[]);
        Ok(Zen::parse(&level)?.replace_export(0, &oval().to_bytes())?)
    }

    fn store_entry(&self, _: &str) -> Result<StoreEntry> {
        Ok(StoreEntry::default())
    }
}

/// Runs `run` with a track record on Bahrain whose layout is `layout`, with `file` as the addon's file of that name
/// and `more` in its data.
fn with_track<T>(
    layout: &str,
    file: &[u8],
    more: serde_json::Value,
    run: impl FnOnce(&Record, &Ctx) -> T,
) -> T {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("swofty-f1m-line-once-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(layout), file).unwrap();
    let on = [OnAddon {
        id: "x.track".into(),
        name: "X".into(),
        version: "0.1.0".into(),
        author: "X".into(),
        kinds: vec![Kind::Track],
        entry: None,
        option_list: Vec::new(),
        saved: Default::default(),
        dir: dir.clone(),
        native: Vec::new(),
        paks: Vec::new(),
        career_look: None,
        custom_team: false,
        requires: Vec::new(),
    }];
    let mut data = json!({ "slot": "new", "id": 29, "base": "bahrain", "layout": layout, "name": "X" });
    data.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    let record = Record::new(&on[0], (0, 0), "track", "x", data, "registry/track.json");
    let resolved = Resolved::default();
    let cx = Ctx {
        stock: &Ovals,
        on: &on,
        resolved: &resolved,
        work: &dir,
        culture: None,
        own_ids_off: None,
    };
    let made = run(&record, &cx);
    std::fs::remove_dir_all(&dir).ok();
    made
}

/// What a rebuild makes of a track's race line: the level's line, when the track takes the base's level, and the
/// lap's length over the base's.
fn rebuilt(p: &Planned, cx: &Ctx) -> (Option<Vec<u8>>, f64) {
    let made = level(p, cx, &mut Vec::new()).unwrap();
    let line = made.map(|l| Zen::parse(&l.data).unwrap().export_data(0).unwrap().to_vec());
    (line, lap_ratio(p, cx).unwrap())
}

/// `ai` as a line file that asks for the newer rule.
fn line_file(ai: &AiLine) -> Vec<u8> {
    json!({ "thinning": 2, "lap": ai.lap, "pit": ai.pit, "start": ai.start, "pit_stops": ai.pit_stops,
        "widths": ai.widths })
    .to_string()
    .into_bytes()
}

#[test]
fn a_rebuild_makes_a_tracks_line_once_and_its_lap_keeps_its_length() {
    let file = line_file(&winding([3.0, 3.0]));
    let want = build(&read(&file).unwrap(), &oval()).unwrap();
    let ratio = reverse::lap_metres(&want) / reverse::lap_metres(&oval());
    assert!((ratio - 1.0).abs() > 0.1, "{ratio}");
    with_track("x.line.json", &file, json!({}), |r, cx| {
        BUILT.set(0);
        let kept = plan(r, cx).unwrap();
        let (line, once) = rebuilt(&kept, cx);
        assert_eq!(BUILT.get(), 1, "the level and the lap's length share a line");
        assert_eq!(line.unwrap(), want.to_bytes());
        let apart = lap_ratio(&plan(r, cx).unwrap(), cx).unwrap();
        assert_eq!(BUILT.get(), 2, "a line made for the lap's length alone");
        assert_eq!((once, once), (apart, ratio));
    });
}

#[test]
fn a_track_with_a_level_of_its_own_keeps_its_laps_length() {
    let file = line_file(&winding([3.0, 3.0]));
    let want = build(&read(&file).unwrap(), &oval()).unwrap();
    let ratio = reverse::lap_metres(&want) / reverse::lap_metres(&oval());
    let own = json!({ "level": "/Game/SwoftyTracks/X/Lvl_X" });
    with_track("x.line.json", &file, own, |r, cx| {
        BUILT.set(0);
        assert_eq!(rebuilt(&plan(r, cx).unwrap(), cx), (None, ratio));
        assert_eq!(BUILT.get(), 1);
    });
}

#[test]
fn a_reversed_and_a_finished_line_keep_their_laps_length_too() {
    let turned = reverse::reverse(&oval());
    let ratio = reverse::lap_metres(&turned) / reverse::lap_metres(&oval());
    with_track("reverse", b"", json!({}), |r, cx| {
        let made = rebuilt(&plan(r, cx).unwrap(), cx);
        assert_eq!(made, (Some(turned.to_bytes()), ratio));
    });
    let longer = from_ai(&winding([3.0, 3.0]), &oval()).unwrap();
    let ratio = reverse::lap_metres(&longer) / reverse::lap_metres(&oval());
    assert!((ratio - 1.0).abs() > 0.1, "{ratio}");
    with_track("x.bin", &longer.to_bytes(), json!({}), |r, cx| {
        let made = rebuilt(&plan(r, cx).unwrap(), cx);
        assert_eq!(made, (Some(longer.to_bytes()), ratio));
    });
}

/// Every line file `<track>.json` of the folder `F1M_THINNING_DIR` by both rules, against that folder's `expected.txt`
/// with a track's name and then a line as [`MADE_LAPS`] has them. Real tracks' lines are not in this repository.
#[test]
fn both_rules_keep_the_points_another_version_of_them_keeps_on_the_real_tracks() {
    let Some(dir) = std::env::var_os("F1M_THINNING_DIR").map(PathBuf::from) else {
        return;
    };
    let host = oval();
    let expected = std::fs::read_to_string(dir.join("expected.txt")).unwrap();
    let mut wrong = Vec::new();
    for row in expected.lines() {
        let (name, want) = row.split_once(' ').unwrap();
        let Source::Ai(ai) = read(&std::fs::read(dir.join(format!("{name}.json"))).unwrap()).unwrap() else {
            panic!("{name} is a splice");
        };
        assert_eq!(ai.thinning, None, "{name}");
        let old = from_ai(&ai, &host).unwrap();
        let new = on_threads(4, || from_ai(&asked(&ai), &host).unwrap());
        let text = std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap();
        let file = text.replacen('{', "{\"thinning\": 2,", 1);
        let rebuild = |threads: usize| {
            with_track("x.line.json", file.as_bytes(), json!({}), |r, cx| {
                BUILT.set(0);
                let from = std::time::Instant::now();
                let made = on_threads(threads, || rebuilt(&plan(r, cx).unwrap(), cx));
                let ms = from.elapsed().as_millis();
                (made, ms, BUILT.get(), thin::SEEN.take())
            })
        };
        let (four, four_ms, lines, side) = rebuild(4);
        let (one, one_ms, _, alone) = rebuild(1);
        let (full, _, _, whole) = without_the_stop(|| rebuild(4));
        let steps = |s: &[thin::Seen]| {
            s.iter()
                .map(|s| (s.added, s.rounds, s.end, s.kept.clone()))
                .collect::<Vec<_>>()
        };
        let stops = full == four
            && whole.len() == alone.len()
            && alone
                .iter()
                .zip(&whole)
                .all(|(s, w)| s.end != thin::End::Limit && s.kept == w.kept);
        let same = four == one && steps(&side) == steps(&alone) && four.0 == Some(new.to_bytes());
        for ((s, beside), w) in alone.iter().zip(&side).zip(&whole) {
            println!(
                "SEARCH {name} height {} side {} | points put in {} rounds {} {:?} | without the stop rounds {} {:?}, same points {} | ms alone {} beside others {}",
                s.high,
                s.wide,
                s.added,
                s.rounds,
                s.end,
                w.rounds,
                w.end,
                s.kept == w.kept,
                s.ms,
                beside.ms
            );
        }
        let slowest = alone.iter().max_by_key(|s| s.ms).unwrap();
        println!(
            "REBUILD {name} same on 1 and 4 threads {same} | searches {} | lines made {lines} | lap over the base's {:.4} | slowest search height {} side {} rounds {} ms {} | ms on 1 thread {one_ms} on 4 threads {four_ms}",
            alone.len(),
            four.1,
            slowest.high,
            slowest.wide,
            slowest.rounds,
            slowest.ms
        );
        let got = format!("{} {}", kept_bits(&old, &ai), kept_bits(&new, &ai));
        let n = ai.lap.len();
        let fine = AiLine {
            lap: drawn(&ai.lap, true).into_iter().take(n * 24).step_by(6).collect(),
            widths: (0..n * 4)
                .map(|i| {
                    let (a, b) = (ai.widths[i / 4], ai.widths[(i / 4 + 1) % n]);
                    [0, 1].map(|j| a[j] + (b[j] - a[j]) * (i % 4) as f32 / 4.0)
                })
                .collect(),
            ..(*ai).clone()
        };
        println!(
            "TRACK {name} same {} | old {}+{} new {}+{} | lap, over the edge, pit: old {:.2?} new {:.2?} | above or below: old {:.2} new {:.2}",
            got == want,
            old.track_nodes,
            old.pit_nodes,
            new.track_nodes,
            new.pit_nodes,
            off(&old, &fine),
            off(&new, &fine),
            above_or_below(&old, &fine),
            above_or_below(&new, &fine),
        );
        let (before, faults) = (limiter_faults(&old), limiter_faults(&new));
        println!(
            "LIMITER {name} around the stops old {:.1?} new {:.1?} | faults old {before:?} new {faults:?}",
            limiter_around_stops(&old),
            limiter_around_stops(&new),
        );
        if got != want
            || !same
            || !stops
            || lines != 1
            || before.len() != faults.len()
            || !limiter_covers_stops(&new, &ai)
        {
            wrong.push(name);
        }
    }
    assert!(
        wrong.is_empty(),
        "other points or another limiter zone on {wrong:?}"
    );
}
