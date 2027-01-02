use std::path::PathBuf;

use serde_json::json;
use swofty_formats::unreal::zen::Package as Zen;

use super::*;
use crate::games::f1_manager_24::build::stock::{Paks, Stock};

mod thinning;

thread_local! {
    /// How many race lines [`build`] was asked for on this thread.
    pub(super) static BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn at(node: usize, distance: f32, off_line: f32) -> Position {
    Position {
        node: node as i32,
        distance,
        off_line,
    }
}

/// A 30 m by 1 m grid of lap points: a 300 m straight east, a half circle of 50 m radius, a straight back west and a
/// half circle back, with a pit lane 20 m south of the first straight.
fn oval() -> Component {
    let mut lap = Vec::new();
    for i in 0..10 {
        lap.push([i as f64 * 3000.0, 0.0, 0.0]);
    }
    for i in 0..8 {
        let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * i as f64 / 8.0;
        lap.push([30000.0 + 5000.0 * a.cos(), 5000.0 + 5000.0 * a.sin(), 0.0]);
    }
    for i in 0..10 {
        lap.push([30000.0 - i as f64 * 3000.0, 10000.0, 0.0]);
    }
    for i in 0..8 {
        let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * i as f64 / 8.0;
        lap.push([5000.0 * a.cos(), 5000.0 + 5000.0 * a.sin(), 0.0]);
    }
    let t = lap.len();
    let mut pos = lap.clone();
    pos.push(lap[0]);
    pos.push(lap[1]);
    for x in [6000.0, 9000.0, 12000.0, 15000.0] {
        pos.push([x, -2000.0, 0.0]);
    }
    pos.push(lap[6]);
    pos.push(lap[7]);
    let p = pos.len() - t;
    let nodes = pos
        .iter()
        .enumerate()
        .map(|(k, &q)| {
            let bend = (10..18).contains(&k) || (28..36).contains(&k);
            Node {
                pos: q,
                max_speed: if bend {
                    120.0
                } else if (t + 2..t + p - 2).contains(&k) {
                    80.0
                } else {
                    400.0
                },
                node_type: if (t + 2..t + p - 2).contains(&k) { 2 } else { 0 },
                corner_type: if bend { 0 } else { 3 },
                corner_number: match k {
                    _ if k >= t => 0,
                    10..=27 => 1,
                    _ => 2,
                },
                ..Node::default()
            }
        })
        .collect();
    let mut edges: Vec<Edge> = (0..t)
        .map(|k| (k + 2) % t)
        .map(|k| Edge {
            inside: 6.0,
            outside: 5.0,
            node: k as i32,
            ..Edge::default()
        })
        .collect();
    edges.extend((t + 1..t + p - 2).map(|k| Edge {
        inside: 2.0,
        outside: 2.0,
        node: k as i32,
        ..Edge::default()
    }));
    let mut c = Component {
        nodes,
        edges,
        last_race_edge: t as i32 - 1,
        pit_stops: vec![at(t + 3, 10.0, 7.0), at(t + 3, 20.0, 7.0)],
        garages: vec![at(t + 3, 10.0, 15.0), at(t + 3, 20.0, 15.0)],
        grid: vec![
            at(1, 25.0, 0.5),
            at(1, 17.0, 8.0),
            at(1, 9.0, 0.5),
            at(1, 1.0, 8.0),
        ],
        drs_detection: vec![at(20, 0.0, 0.0)],
        drs_start: vec![at(24, 0.0, 0.0)],
        drs_end: vec![at(27, 10.0, 0.0)],
        sectors: vec![at(12, 5.0, 0.0), at(30, 5.0, 0.0)],
        marshal_sectors: vec![at(5, 0.0, 0.0), at(15, 0.0, 0.0), at(25, 0.0, 0.0)],
        safety_car: vec![at(t + 4, 5.0, 5.0)],
        track_nodes: t as i32,
        pit_nodes: p as i32,
        corners: 2,
        pit_entrance: 1,
        pit_exit: 6,
        finish: 2,
        pit_loop: (t + 3) as i32,
        start: 2,
        pit_lane_start_trigger: 4,
        incidents: vec![(12, [1; 11])],
        ..Component::default()
    };
    previous_edges(&mut c.nodes, &c.edges, t, t - 1);
    c.track_incidents = c.count_incidents();
    c
}

/// What every race line holds to: indices in range, edges in order and linked, marks on their lines, corner
/// stretches numbered, the pit lane copies where they join the lap, the pit lane mapping a metre at a time.
fn valid(c: &Component) {
    let (t, p) = (c.track_nodes as usize, c.pit_nodes as usize);
    assert_eq!(c.nodes.len(), t + p);
    for k in [
        c.finish,
        c.start,
        c.pit_entrance,
        c.pit_exit,
        c.pit_lane_start_trigger,
    ] {
        assert!((0..t as i32).contains(&k), "{k}");
    }
    assert!((t as i32..(t + p) as i32).contains(&c.pit_loop));
    assert_eq!(c.nodes[t + 1].pos, c.nodes[idx(c.pit_entrance)].pos);
    assert_eq!(c.nodes[t + p - 2].pos, c.nodes[idx(c.pit_exit)].pos);
    let pos: Vec<[f64; 3]> = c.nodes.iter().map(|n| n.pos).collect();
    let line = Line::new(&pos, t, p);
    let last = idx(c.last_race_edge);
    let order = |e: &Edge| ((idx(e.node) + t - idx(c.finish)) % t, e.distance);
    for w in c.edges[..=last].windows(2) {
        assert!(order(&w[0]) <= order(&w[1]), "{w:?}");
    }
    assert!(c.edges[..=last].iter().all(|e| idx(e.node) < t));
    assert!(c.edges[last + 1..].iter().all(|e| idx(e.node) >= t));
    for n in &c.nodes {
        assert!(idx(n.previous_edge) < c.edges.len());
        assert!(n.pos.iter().all(|x| x.is_finite()));
    }
    for n in &c.nodes[..t] {
        assert!((1..=c.corners).contains(&n.corner_number), "{n:?}");
    }
    let on = |q: &Position, pit: bool| {
        let k = idx(q.node);
        assert_eq!(k >= t, pit, "{q:?}");
        assert!(
            k < t + p && q.distance >= 0.0 && q.distance as f64 <= line.seg_len(k) + 0.01,
            "{q:?}"
        );
    };
    for q in c.grid.iter().chain(&c.sectors).chain(&c.marshal_sectors) {
        on(q, false);
    }
    for q in c.drs_detection.iter().chain(&c.drs_start).chain(&c.drs_end) {
        on(q, false);
    }
    for q in c
        .garages
        .iter()
        .chain(&c.pit_stops)
        .chain(&c.safety_car)
        .chain(&c.pit_lane_red_flags)
    {
        on(q, true);
    }
    let arcs: Vec<f64> = c
        .pit_lane_mapping
        .iter()
        .map(|m| line.arc(idx(m.pit_node), m.pit_distance as f64, false))
        .collect();
    assert!(!arcs.is_empty());
    for w in arcs.windows(2) {
        assert!(w[1] > w[0] && w[1] - w[0] <= 1.0 + 1e-3, "{w:?}");
    }
    assert!(c.pit_lane_mapping.iter().all(|m| idx(m.track_node) < t));
    assert!(
        c.incidents
            .iter()
            .all(|(k, f)| idx(*k) < t + p && f[1..].iter().all(|&s| s <= 2)),
        "{:?}",
        c.incidents
    );
    assert_eq!(c.track_incidents, c.count_incidents());
    reaches_the_exit_copy(c);
}

/// What every stock pit lane mapping holds to: it starts at the entry copy and the game can read the entry after the
/// one for any car up to the exit copy.
fn reaches_the_exit_copy(c: &Component) {
    let (t, p) = (c.track_nodes as usize, c.pit_nodes as usize);
    let line = line_of(c);
    let m = &c.pit_lane_mapping;
    let first = line.arc(idx(m[0].pit_node), m[0].pit_distance as f64, false);
    assert!((first - line.pit_at[1]).abs() < 1e-3, "{:?}", m[0]);
    let need = (line.pit_at[p - 2] - line.pit_at[1]).floor() as usize + 2;
    assert!(m.len() >= need, "{} entries for {need} (t {t})", m.len());
}

/// What a pit lane mapping this builds holds to: an entry every whole metre from the entry copy to a metre past the
/// last pit node, so a car anywhere on the pit lane finds both entries it reads.
fn reaches_past_the_last_pit_node(c: &Component) {
    let p = c.pit_nodes as usize;
    let line = line_of(c);
    let m = &c.pit_lane_mapping;
    for (n, e) in m.iter().enumerate() {
        let at = line.arc(idx(e.pit_node), e.pit_distance as f64, false) - line.pit_at[1];
        assert!((at - n as f64).abs() < 1e-3, "entry {n} at {at} m");
    }
    let need = (line.pit_at[p - 1] - line.pit_at[1]).floor() as usize + 2;
    assert!(m.len() >= need, "{} entries for {need}", m.len());
}

/// The share of the pit lane mapping, where the pit lane is more than 3 m from the lap, whose `off_track` is on the
/// side of the lap the pit lane really is.
fn on_its_side(c: &Component) -> f64 {
    let (t, p) = (c.track_nodes as usize, c.pit_nodes as usize);
    let pos: Vec<[f64; 3]> = c.nodes.iter().map(|n| n.pos).collect();
    let line = line_of(c);
    let reach = Reach::new(&c.edges, idx(c.last_race_edge), &line, t);
    let mut near = None;
    let (mut away, mut right) = (0, 0);
    for e in &c.pit_lane_mapping {
        let s = line.arc(idx(e.pit_node), e.pit_distance as f64, false);
        let here = pit_point(&pos, &line, t, p, &reach, s, &mut near);
        if here.off_track.abs() > 3.0 {
            away += 1;
            if here.off_track.signum() == e.off_track.signum() {
                right += 1;
            }
        }
    }
    match away {
        0 => 1.0,
        _ => right as f64 / away as f64,
    }
}

fn line_of(c: &Component) -> Line {
    let pos: Vec<[f64; 3]> = c.nodes.iter().map(|n| n.pos).collect();
    Line::new(&pos, c.track_nodes as usize, c.pit_nodes as usize)
}

fn lap_metres(c: &Component) -> f64 {
    let pos: Vec<[f64; 3]> = c.nodes.iter().map(|n| n.pos).collect();
    Line::new(&pos, c.track_nodes as usize, c.pit_nodes as usize).lap
}

#[test]
fn a_splice_without_cuts_keeps_the_line() {
    let host = oval();
    let made = generate(&splice(&host, &Splice::default()).unwrap(), &host).unwrap();
    valid(&made);
    assert_eq!(made.nodes, host.nodes);
    assert_eq!(made.edges, host.edges);
    assert_eq!(
        (
            made.grid.clone(),
            made.sectors.clone(),
            made.marshal_sectors.clone()
        ),
        (
            host.grid.clone(),
            host.sectors.clone(),
            host.marshal_sectors.clone()
        )
    );
    assert_eq!(
        (
            made.drs_detection.clone(),
            made.drs_start.clone(),
            made.drs_end.clone()
        ),
        (
            host.drs_detection.clone(),
            host.drs_start.clone(),
            host.drs_end.clone()
        )
    );
    assert_eq!(
        (made.garages.clone(), made.pit_stops.clone()),
        (host.garages.clone(), host.pit_stops.clone())
    );
    assert_eq!(made.corners, 2);
    assert_eq!(made.incidents, host.incidents);
}

#[test]
fn a_cut_runs_a_link_and_brakes_for_its_corners() {
    let host = oval();
    let spec = Splice {
        cuts: vec![Cut {
            from: [21000.0, 0.0],
            via: vec![[25000.0, 2500.0], [25000.0, 7500.0]],
            to: [21000.0, 10000.0],
        }],
        pit_exit: None,
    };
    let made = generate(&splice(&host, &spec).unwrap(), &host).unwrap();
    valid(&made);
    assert!(lap_metres(&made) < lap_metres(&host) - 50.0);
    let t = made.track_nodes as usize;
    assert!(
        made.nodes[..t]
            .iter()
            .any(|n| n.node_type == 1 && n.max_speed < 200.0)
    );
    assert!(made.corners >= 2);
    assert_eq!(made.grid, host.grid);
    assert_eq!(made.drs_start.len(), 1);
    assert_eq!(made.drs_detection.len(), 1);
}

#[test]
fn a_cut_over_the_finish_line_is_an_error() {
    let host = oval();
    let spec = Splice {
        cuts: vec![Cut {
            from: [12000.0, 10000.0],
            via: Vec::new(),
            to: [12000.0, 0.0],
        }],
        pit_exit: None,
    };
    let e = splice(&host, &spec).unwrap_err().to_string();
    assert!(e.contains("cut out"), "{e}");
}

#[test]
fn an_ai_line_becomes_a_race_line_like_its_hosts() {
    let host = oval();
    let t = host.track_nodes as usize;
    let lap: Vec<[f64; 3]> = host.nodes[..t].iter().map(|n| n.pos).collect();
    let ai = AiLine {
        lap: lap.clone(),
        pit: vec![
            lap[1],
            [6000.0, -2000.0, 0.0],
            [9000.0, -2000.0, 0.0],
            [12000.0, -2000.0, 0.0],
            [15000.0, -2000.0, 0.0],
            lap[6],
        ],
        start: lap[2],
        ..AiLine::default()
    };
    let made = from_ai(&ai, &host).unwrap();
    valid(&made);
    assert_eq!(made.track_nodes, host.track_nodes);
    assert_eq!((made.pit_entrance, made.pit_exit, made.start), (1, 6, 2));
    assert_eq!(made.grid.len(), host.grid.len());
    assert!(made.nodes[t..].iter().any(|n| n.node_type == 2));
    assert!(made.corners >= 2, "{}", made.corners);
    let lap_edges = &made.edges[..=made.last_race_edge as usize];
    assert!(
        lap_edges
            .iter()
            .all(|e| [e.inside_offset, e.outside_offset] == RUNOFF)
    );
    assert!(
        made.edges[lap_edges.len()..]
            .iter()
            .all(|e| e.inside_offset == 0.0 && e.outside_offset == 0.0)
    );

    let ai = AiLine {
        runoff: vec![[0.0, 25.0]; lap.len()],
        ..ai
    };
    let made = from_ai(&ai, &host).unwrap();
    assert!(
        made.edges[..=made.last_race_edge as usize]
            .iter()
            .all(|e| e.inside_offset == 0.0 && e.outside_offset == MAX_RUNOFF)
    );
    let ai = AiLine {
        runoff: vec![[1.0, 1.0]],
        ..ai
    };
    assert!(from_ai(&ai, &host).is_err());
}

#[test]
fn a_pit_lane_behind_a_wall_beside_the_straight_is_only_flagged_where_it_joins() {
    let host = oval();
    let t = host.track_nodes as usize;
    let lap: Vec<[f64; 3]> = host.nodes[..t].iter().map(|n| n.pos).collect();
    let ai = AiLine {
        lap: lap.clone(),
        widths: vec![[4.0, 4.0]; t],
        pit: vec![
            lap[1],
            [6000.0, -1000.0, 0.0],
            [9000.0, -1000.0, 0.0],
            [12000.0, -1000.0, 0.0],
            [15000.0, -1000.0, 0.0],
            lap[6],
        ],
        start: lap[2],
        ..AiLine::default()
    };
    let made = from_ai(&ai, &host).unwrap();
    valid(&made);
    let map = &made.pit_lane_mapping;
    assert_eq!(map[0].intersect, 1);
    assert_eq!(map[map.len() - 1].intersect, 1);
    assert!(map.iter().any(|m| m.off_track.abs() > 9.0));
    for m in map {
        if m.off_track.abs() > 8.1 {
            assert_eq!(m.intersect, 0, "{m:?}");
        }
        if m.off_track.abs() < 5.9 {
            assert_eq!(m.intersect, 1, "{m:?}");
        }
    }
}

#[test]
fn pit_lane_starters_are_let_go_the_hosts_distance_before_the_exit() {
    let host = oval();
    let before = line_of(&host).fwd(idx(host.pit_lane_start_trigger), idx(host.pit_exit));
    let made = from_ai(&dense_oval(), &host).unwrap();
    valid(&made);
    let line = line_of(&made);
    let ahead = line.fwd(idx(made.pit_lane_start_trigger), idx(made.pit_exit));
    assert!(
        ahead >= before - 1e-3 && ahead < before + THIN_GAP,
        "{ahead} m before the exit, the host's is {before}"
    );
}

#[test]
fn the_release_node_stays_between_the_start_line_and_the_pit_exit() {
    let (pos, t, p) = square_with_a_shortcut();
    let line = Line::new(&pos, t, p);
    assert_eq!(line.release_node(10, 20, 60, 100.0), 50);
    assert_eq!(line.release_node(10, 20, 60, 105.0), 49);
    assert_eq!(line.release_node(10, 20, 60, 5000.0), 20);
    assert_eq!(line.release_node(110, 70, 10, 50.0), 5);
    assert_eq!(line.release_node(10, 20, 60, 0.0), 60);
}

#[test]
fn the_real_bahrain_flags_are_the_rules_own() {
    let Some(c) = real_bahrain() else {
        return;
    };
    let line = line_of(&c);
    let reach = Reach::new(&c.edges, idx(c.last_race_edge), &line, c.track_nodes as usize);
    for m in &c.pit_lane_mapping {
        let side = m.off_track as f64;
        assert_eq!(reach.closes(&line, m, side.abs(), side), m.intersect, "{m:?}");
    }
}

/// Every corner's speeds fall steadily to its apex: along each corner stretch, from where it starts to its slowest
/// node, no node is faster than the one before it.
fn falls_to_each_apex(c: &Component) {
    let t = c.track_nodes as usize;
    let n = &c.nodes[..t];
    let number = |k: usize| n[k % t].corner_number;
    for s in (0..t).filter(|&k| number(k) != number(k + t - 1)) {
        let stretch: Vec<usize> = (s..s + t)
            .take_while(|&k| number(k) == number(s))
            .map(|k| k % t)
            .collect();
        let slowest = (0..stretch.len())
            .min_by(|&a, &b| n[stretch[a]].max_speed.total_cmp(&n[stretch[b]].max_speed))
            .unwrap();
        for w in stretch[..=slowest].windows(2) {
            assert!(
                n[w[1]].max_speed <= n[w[0]].max_speed,
                "corner {}: node {} at {} km/h after node {} at {} km/h",
                number(s),
                w[1],
                n[w[1]].max_speed,
                w[0],
                n[w[0]].max_speed
            );
        }
    }
}

/// An oval of 300 m straights and 50 m radius bends with a point every 3 m, and a pit lane 20 m south of the first
/// straight with a point every 3 m: far more points than a race line may have.
fn dense_oval() -> AiLine {
    let mut lap = Vec::new();
    let arc = |cx: f64, from: f64, lap: &mut Vec<[f64; 3]>| {
        for i in 0..52 {
            let a = from + std::f64::consts::PI * i as f64 / 52.0;
            lap.push([cx + 5000.0 * a.cos(), 5000.0 + 5000.0 * a.sin(), 0.0]);
        }
    };
    for i in 0..100 {
        lap.push([i as f64 * 300.0, 0.0, 0.0]);
    }
    arc(30000.0, -std::f64::consts::FRAC_PI_2, &mut lap);
    for i in 0..100 {
        lap.push([30000.0 - i as f64 * 300.0, 10000.0, 0.0]);
    }
    arc(0.0, std::f64::consts::FRAC_PI_2, &mut lap);
    let mut pit = Vec::new();
    for i in 0..10 {
        pit.push([3000.0 + i as f64 * 300.0, -i as f64 * 200.0, 0.0]);
    }
    for i in 0..30 {
        pit.push([6000.0 + i as f64 * 300.0, -2000.0, 0.0]);
    }
    for i in 0..11 {
        pit.push([15000.0 + i as f64 * 300.0, -2000.0 + i as f64 * 200.0, 0.0]);
    }
    AiLine {
        lap,
        pit,
        start: [1500.0, 0.0, 0.0],
        pit_stops: vec![[9000.0, -2000.0, 0.0], [11000.0, -2000.0, 0.0]],
        ..AiLine::default()
    }
}

#[test]
fn a_dense_ai_line_is_thinned_to_the_stock_density_with_speeds_falling_to_each_apex() {
    let host = oval();
    let ai = dense_oval();
    assert!(ai.lap.len() + ai.pit.len() > MAX_NODES);
    let made = build(&Source::Ai(Box::new(ai.clone())), &host).unwrap();
    valid(&made);
    reaches_past_the_last_pit_node(&made);
    falls_to_each_apex(&made);
    assert!(made.nodes.len() <= THIN_TO, "{} nodes", made.nodes.len());
    assert!(made.track_nodes > 20, "{}", made.track_nodes);
    assert!((lap_metres(&made) - 914.0).abs() < 15.0, "{}", lap_metres(&made));
    let t = made.track_nodes as usize;
    let apexes: Vec<f32> = made.nodes[..t]
        .iter()
        .filter(|n| n.node_type == 0 && n.max_speed < FLAT_OUT)
        .map(|n| n.max_speed)
        .collect();
    assert!(
        apexes.len() >= 2 && apexes.iter().all(|v| (120.0..175.0).contains(v)),
        "{apexes:?}"
    );
    assert!(made.corners >= 2, "{}", made.corners);
    let limiter = made.nodes[t..].iter().filter(|n| n.node_type == 2).count();
    assert!(limiter >= 3, "{limiter} limiter nodes");
    assert_eq!(
        made.edges.iter().filter(|e| idx(e.node) < t).count(),
        ai.lap.len()
    );
    for e in &made.edges {
        let k = idx(e.node);
        let next = if k < t {
            (k + 1) % t
        } else {
            (k + 1).min(made.nodes.len() - 1)
        };
        let len = metres(made.nodes[k].pos, made.nodes[next].pos) as f32;
        assert!(e.distance <= len + 1e-3, "{e:?} on a {len} m segment");
    }
    assert_eq!(Component::parse(&made.to_bytes()).unwrap(), made);
}

#[test]
fn a_race_line_over_the_node_budget_is_refused() {
    assert!(fits(&oval()).is_ok());
    let over = Component {
        nodes: vec![Node::default(); MAX_NODES + 1],
        track_nodes: MAX_NODES as i32 - 9,
        pit_nodes: 10,
        ..Component::default()
    };
    let err = fits(&over).unwrap_err().to_string();
    assert!(err.contains("201 nodes") && err.contains("hangs"), "{err}");
}

#[test]
fn an_ai_line_takes_its_hosts_line_offsets_and_kerbs_by_share_unless_it_has_its_own() {
    let mut host = oval();
    let t = host.track_nodes as usize;
    for (index, node) in host.nodes[..t].iter_mut().enumerate() {
        node.dynamic_line_offset = if (10..18).contains(&index) { 9.0 } else { -2.0 };
    }
    host.nodes[14].high_risk_kerb = 1;
    host.nodes[30].high_risk_kerb = 1;
    let mut ai = dense_oval();
    let made = from_ai(&ai, &host).unwrap();
    let mt = made.track_nodes as usize;
    let lap = &made.nodes[..mt];
    assert_eq!(lap.iter().filter(|n| n.high_risk_kerb != 0).count(), 2);
    assert!(lap.iter().any(|n| n.dynamic_line_offset == -2.0));
    assert!(lap.iter().any(|n| n.dynamic_line_offset > 3.0));
    assert!(lap.iter().all(|n| n.dynamic_line_offset.abs() <= 4.0 + 1e-4));

    ai.offsets = vec![0.5; ai.lap.len()];
    ai.kerbs = vec![0; ai.lap.len()];
    ai.kerbs[10] = 1;
    let made = from_ai(&ai, &host).unwrap();
    let lap = &made.nodes[..made.track_nodes as usize];
    assert!(lap.iter().all(|n| n.dynamic_line_offset == 0.5));
    assert_eq!(lap.iter().filter(|n| n.high_risk_kerb != 0).count(), 1);
    ai.kerbs.pop();
    assert!(from_ai(&ai, &host).is_err());
}

#[test]
fn an_ai_line_from_its_own_shape_moves_towards_the_middle_in_bends_with_a_kerb_each_corner() {
    let mut host = oval();
    let t = host.track_nodes as usize;
    for node in &mut host.nodes[..t] {
        node.dynamic_line_offset = 2.5;
    }
    host.nodes[3].high_risk_kerb = 1;
    let mut ai = dense_oval();
    ai.widths = vec![[2.0, 10.0]; ai.lap.len()];
    ai.from_shape = true;
    let made = from_ai(&ai, &host).unwrap();
    let lap = &made.nodes[..made.track_nodes as usize];
    assert!(
        lap.iter()
            .all(|n| (-1.0 - 1e-4..=0.0).contains(&n.dynamic_line_offset)),
        "{:?}",
        lap.iter().map(|n| n.dynamic_line_offset).collect::<Vec<_>>()
    );
    assert!(lap.iter().any(|n| n.dynamic_line_offset < -0.99));
    let straight = |n: &&Node| (10000.0..=20000.0).contains(&n.pos[0]) && n.pos[1] % 10000.0 == 0.0;
    assert!(lap.iter().filter(straight).count() >= 2);
    assert!(
        lap.iter()
            .filter(straight)
            .all(|n| n.dynamic_line_offset == 0.0 && n.corner_type == 3)
    );
    assert_eq!(
        lap.iter().filter(|n| n.high_risk_kerb != 0).count(),
        made.corners as usize
    );
}

#[test]
fn an_ai_line_with_the_real_turns_numbers_one_corner_per_turn_from_the_finish_line() {
    let host = oval();
    let mut ai = dense_oval();
    let shaped = from_ai(&ai, &host).unwrap();
    let turns = [(1, 360.0), (2, 590.0), (3, 820.0)];
    ai.corners = turns.iter().map(|&(turn, at)| Turn { turn, at }).collect();
    let made = build(&Source::Ai(Box::new(ai.clone())), &host).unwrap();
    valid(&made);
    assert_eq!(made.corners, 3, "worked out from the shape: {}", shaped.corners);
    let t = made.track_nodes as usize;
    let line = line_of(&made);
    let finish = line.lap_at[made.finish as usize];
    let from_finish = |k: usize| (line.lap_at[k] - finish).rem_euclid(line.lap);
    let mut order: Vec<usize> = (0..t).collect();
    order.sort_by(|&a, &b| from_finish(a).total_cmp(&from_finish(b)));
    let numbers: Vec<u8> = order.iter().map(|&k| made.nodes[k].corner_number).collect();
    let first = numbers.iter().position(|&n| n == 1).unwrap();
    assert!(numbers[..first].iter().all(|&n| n == 3), "{numbers:?}");
    assert!(
        numbers[first..]
            .windows(2)
            .all(|w| w[1] == w[0] || w[1] == w[0] + 1),
        "{numbers:?}"
    );
    for (turn, at) in turns {
        let k = (0..t)
            .min_by(|&a, &b| {
                (from_finish(a) - at)
                    .abs()
                    .total_cmp(&(from_finish(b) - at).abs())
            })
            .unwrap();
        assert_eq!(
            made.nodes[k].corner_number,
            turn,
            "the node {} m from the finish",
            from_finish(k)
        );
    }

    for bad in [
        vec![(1, 360.0), (3, 590.0)],
        vec![(1, 590.0), (2, 360.0)],
        vec![(1, 360.0), (2, 5000.0)],
        vec![(1, 0.0)],
    ] {
        ai.corners = bad.iter().map(|&(turn, at)| Turn { turn, at }).collect();
        assert!(from_ai(&ai, &host).is_err(), "{bad:?}");
    }
}

#[test]
fn an_ai_line_whose_finish_line_is_past_turn_one_numbers_its_corners_as_the_circuit_does() {
    let host = oval();
    let mut ai = dense_oval();
    let turns = [(3, 360.0), (1, 590.0), (2, 820.0)];
    ai.corners = turns.iter().map(|&(turn, at)| Turn { turn, at }).collect();
    let made = build(&Source::Ai(Box::new(ai.clone())), &host).unwrap();
    valid(&made);
    assert_eq!(made.corners, 3);
    let t = made.track_nodes as usize;
    let line = line_of(&made);
    let finish = line.lap_at[made.finish as usize];
    let from_finish = |k: usize| (line.lap_at[k] - finish).rem_euclid(line.lap);
    let mut order: Vec<usize> = (0..t).collect();
    order.sort_by(|&a, &b| from_finish(a).total_cmp(&from_finish(b)));
    let numbers: Vec<u8> = order.iter().map(|&k| made.nodes[k].corner_number).collect();
    assert!(numbers.iter().all(|n| (1..=3).contains(n)), "{numbers:?}");
    for (turn, at) in turns {
        let k = (0..t)
            .min_by(|&a, &b| {
                (from_finish(a) - at)
                    .abs()
                    .total_cmp(&(from_finish(b) - at).abs())
            })
            .unwrap();
        assert_eq!(
            made.nodes[k].corner_number,
            turn,
            "the node {} m from the finish",
            from_finish(k)
        );
    }

    for bad in [
        vec![(2, 360.0), (1, 590.0), (3, 820.0)],
        vec![(3, 360.0), (2, 590.0), (1, 820.0)],
        vec![(2, 360.0), (3, 590.0), (4, 820.0)],
        vec![(0, 360.0), (1, 590.0), (2, 820.0)],
    ] {
        ai.corners = bad.iter().map(|&(turn, at)| Turn { turn, at }).collect();
        assert!(from_ai(&ai, &host).is_err(), "{bad:?}");
    }
}

/// The port of a circuit's AI line from `F1M_AI_LINES_DIR/<name>.line.json`, a line file as an addon has it; `None`
/// without it.
fn port_line(name: &str) -> Option<AiLine> {
    let dir = std::env::var_os("F1M_AI_LINES_DIR")?;
    let bytes = std::fs::read(PathBuf::from(dir).join(format!("{name}.line.json"))).unwrap();
    Some(serde_json::from_slice(&bytes).unwrap())
}

#[test]
fn the_dense_jerez_line_on_bahrain_is_thinned_under_the_budget_with_speeds_falling_to_each_apex() {
    let (Some(base), Some(ai)) = (real_bahrain(), port_line("jerez")) else {
        return;
    };
    assert!(ai.lap.len() + ai.pit.len() > MAX_NODES);
    let made = build(&Source::Ai(Box::new(ai)), &base).unwrap();
    valid(&made);
    reaches_past_the_last_pit_node(&made);
    falls_to_each_apex(&made);
    assert!(made.nodes.len() <= THIN_TO, "{} nodes", made.nodes.len());
    let km = lap_metres(&made) / 1000.0;
    assert!((4.1..4.5).contains(&km), "{km}");
    assert!((8..=20).contains(&made.corners), "{}", made.corners);
    let t = made.track_nodes as usize;
    let kerbs = made.nodes[..t].iter().filter(|n| n.high_risk_kerb != 0).count();
    let base_kerbs = base.nodes[..base.track_nodes as usize]
        .iter()
        .filter(|n| n.high_risk_kerb != 0)
        .count();
    assert!(
        kerbs + 3 >= base_kerbs && kerbs <= base_kerbs,
        "{kerbs} of {base_kerbs}"
    );
    assert!(made.nodes[..t].iter().any(|n| n.dynamic_line_offset != 0.0));
    assert!(made.nodes[t..].iter().any(|n| n.node_type == 2));
    assert_eq!(made.pit_lane_mapping[0].track_node, made.pit_entrance);
    assert_eq!(made.pit_lane_mapping[0].track_distance, 0.0);
    assert_eq!(Component::parse(&made.to_bytes()).unwrap(), made);
    let straight = made.nodes[..t].iter().filter(|n| n.corner_type == 3).count() as f64 / t as f64;
    assert!(straight >= 0.3, "{straight:.2} of the lap nodes are straight");
    assert!(
        made.edges[..=made.last_race_edge as usize]
            .iter()
            .all(|e| [e.inside_offset, e.outside_offset] == RUNOFF)
    );
    assert_eq!(made.tail_properties, [27, 33]);
    assert_eq!(made.tail, [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

    let mut ai = port_line("jerez").unwrap();
    ai.from_shape = true;
    let made = build(&Source::Ai(Box::new(ai)), &base).unwrap();
    valid(&made);
    let lap = &made.nodes[..made.track_nodes as usize];
    let kerbs = lap.iter().filter(|n| n.high_risk_kerb != 0).count();
    assert!((3..=made.corners as usize).contains(&kerbs), "{kerbs} kerbs");
    assert!(lap.iter().all(|n| n.dynamic_line_offset.abs() <= 3.0));
    assert!(lap.iter().filter(|n| n.dynamic_line_offset.abs() > 0.5).count() >= 10);
}

/// A stock level's race line: from `F1M_LINES_DIR/<level name>.bin` (the level's RaceTrackSpline export) when set,
/// else from the game in `F1M_GAME_DIR`; `None` with neither.
fn real_line(level: &str) -> Option<Component> {
    if let Some(dir) = std::env::var_os("F1M_LINES_DIR") {
        let name = std::path::Path::new(level).file_stem().unwrap();
        let bytes = std::fs::read(PathBuf::from(dir).join(name).with_extension("bin")).unwrap();
        return Some(Component::parse(&bytes).unwrap());
    }
    let game_dir = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from)?;
    let bytes = Paks::new(&game_dir).package(level).unwrap();
    let level = Zen::parse(&bytes).unwrap();
    let at = level
        .exports()
        .iter()
        .position(|e| e.name == "RaceTrackSpline")
        .unwrap();
    Some(Component::parse(level.export_data(at).unwrap()).unwrap())
}

fn real_bahrain() -> Option<Component> {
    real_line("F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap")
}

fn first_difference(a: &str, b: &str) -> String {
    let at = a
        .bytes()
        .zip(b.bytes())
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    let from = at.saturating_sub(150);
    format!(
        "made …{}… stock …{}…",
        &a[from..(at + 150).min(a.len())],
        &b[from..(at + 150).min(b.len())]
    )
}

#[test]
fn every_real_line_without_its_barriers_reads_back_with_an_empty_barrier_list() {
    for slot in super::super::SLOTS.iter().filter(|s| s.raced) {
        let Some(line) = real_line(&slot.level()) else {
            return;
        };
        let mut bare = line.clone();
        bare.without_barriers().unwrap();
        assert_eq!(bare.tail_properties.last(), Some(&33), "{}", slot.key);
        assert!(bare.tail_properties.iter().all(|&k| k <= 33), "{}", slot.key);
        assert_eq!(bare.tail[bare.tail.len() - 12..], [0; 12], "{}", slot.key);
        assert_eq!(
            line.tail[..bare.tail.len() - 12],
            bare.tail[..bare.tail.len() - 12],
            "{}",
            slot.key
        );
        assert_eq!(Component::parse(&bare.to_bytes()).unwrap(), bare, "{}", slot.key);
    }
}

#[test]
fn every_real_line_splices_back_into_itself_and_reverses_into_a_valid_line() {
    let mut report = Vec::new();
    for slot in super::super::SLOTS.iter().filter(|s| s.raced) {
        let Some(line) = real_line(&slot.level()) else {
            return;
        };
        let made = generate(&splice(&line, &Splice::default()).unwrap(), &line).unwrap();
        let mut incidents = line.incidents.clone();
        incidents.sort_by_key(|(k, _)| *k);
        assert!(made.nodes.iter().all(|n| idx(n.previous_edge) < made.edges.len()));
        let differ: Vec<(usize, i32, i32)> = (0..line.nodes.len())
            .filter(|&k| made.nodes[k] != line.nodes[k])
            .map(|k| (k, made.nodes[k].previous_edge, line.nodes[k].previous_edge))
            .collect();
        if !differ.is_empty() {
            report.push(format!("{}: nodes {differ:?}", slot.key));
        }
        let mut fields = Vec::new();
        macro_rules! same {
            ($($f:ident),*) => {$(
                if made.$f != line.$f {
                    let (a, b) = (format!("{:?}", made.$f), format!("{:?}", line.$f));
                    fields.push(format!("{} {}", stringify!($f), first_difference(&a, &b)));
                }
            )*};
        }
        same!(
            edges,
            last_race_edge,
            pit_stops,
            pit_lane_red_flags,
            garages,
            grid,
            drs_detection,
            drs_start,
            drs_end,
            sectors,
            marshal_sectors,
            safety_car,
            pit_lane_starts,
            track_nodes,
            pit_nodes,
            corners,
            pit_entrance,
            pit_exit,
            finish,
            pit_loop,
            start,
            pit_lane_start_trigger,
            pit_lane_mapping,
            track_incidents,
            tail,
            tail_properties
        );
        if made.incidents != incidents {
            fields.push("incidents".into());
        }
        if !fields.is_empty() {
            report.push(format!("{}: {}", slot.key, fields.join("; ")));
        }
        valid(&super::super::reverse::reverse(&line));
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

/// The pit limiter zone as the game works it out when a level loads: over the pit nodes from the entry copy to the
/// one before the exit copy, the slowest speed so far, the last node it starts at and the last it ends at.
fn game_limiter(c: &Component) -> (Option<usize>, Option<usize>) {
    let (t, p) = (c.track_nodes as usize, c.pit_nodes as usize);
    let (mut slowest, mut start, mut end) = (400.0_f32, None, None);
    for k in t + 1..t + p - 2 {
        let speed = c.nodes[k].max_speed;
        if speed > 0.0 {
            slowest = slowest.min(speed);
        }
        if speed != slowest {
            continue;
        }
        if c.nodes[k + 1].max_speed > slowest {
            end = Some(if c.nodes[k].node_type == 0 { k } else { k + 1 });
        }
        if c.nodes[k - 1].max_speed > slowest {
            start = Some(k);
        }
    }
    (start, end)
}

/// The pit limiter zone the nodes are marked with: the run at the lowest speed among those that hold one.
fn marked_limiter(c: &Component) -> (Option<usize>, Option<usize>) {
    let t = c.track_nodes as usize;
    let holding = |k: &usize| c.nodes[*k].node_type == 2;
    let low = (t..c.nodes.len())
        .filter(holding)
        .map(|k| c.nodes[k].max_speed)
        .fold(f32::INFINITY, f32::min);
    let limited = |k: usize| c.nodes.get(k).is_some_and(|n| n.max_speed == low);
    let Some(start) = (t..c.nodes.len()).filter(holding).find(|&k| limited(k)) else {
        return (None, None);
    };
    let mut last = start;
    while limited(last + 1) {
        last += 1;
    }
    let end = if c.nodes[last].node_type == 0 {
        last
    } else {
        last + 1
    };
    (Some(start), Some(end))
}

/// How far (metres) into the pit lane the game stands pit lane starter `n`, 7.8 m apart back from the line's own
/// pit lane start or else from the end of the limiter zone. The game's pit lane begins at the entry copy, the second
/// pit node: under 0 is on the lap.
fn pit_lane_starter(c: &Component, n: usize) -> f64 {
    let line = line_of(c);
    let from = match (c.pit_lane_starts.first(), game_limiter(c).1) {
        (Some(q), _) => line.arc(idx(q.node), q.distance as f64, false),
        (None, Some(end)) => line.arc(end, 0.0, false),
        (None, None) => f64::NEG_INFINITY,
    };
    from - line.arc(c.track_nodes as usize + 1, 0.0, false) - 2.9 - 7.8 * (n - 1) as f64
}

/// What is wrong with the pit limiter zone the game makes of `c`.
fn limiter_faults(c: &Component) -> Vec<String> {
    let mut faults = Vec::new();
    let (game, marked) = (game_limiter(c), marked_limiter(c));
    if game != marked || game.0.is_none() || game.1.is_none() {
        faults.push(format!("the game's limiter zone is {game:?}, not {marked:?}"));
    }
    for n in [1, 22] {
        let at = pit_lane_starter(c, n);
        if at < 0.0 {
            faults.push(format!(
                "pit lane starter {n} stands on the lap, {:.1} m before the pit lane",
                -at
            ));
        }
    }
    faults
}

/// The oval with a long pit lane that leaves the lap in a corner of `exit_speed` and has `inner` as its nodes'
/// speeds and types between the copies.
fn oval_with_pit_exit_in_a_corner(exit_speed: f32, after_exit: f32, inner: &[(f32, u8)]) -> Component {
    let mut c = oval();
    let t = c.track_nodes as usize;
    let (entry, exit) = (c.nodes[t..t + 2].to_vec(), c.nodes[c.nodes.len() - 2..].to_vec());
    let host = c.nodes[t + 2];
    c.nodes.truncate(t);
    c.nodes[idx(c.pit_exit)].max_speed = exit_speed;
    c.nodes[idx(c.pit_exit) + 1].max_speed = after_exit;
    c.nodes.extend(entry);
    for (n, &(max_speed, node_type)) in inner.iter().enumerate() {
        c.nodes.push(Node {
            pos: [6000.0 + 6000.0 * n as f64, -2000.0, 0.0],
            max_speed,
            node_type,
            ..host
        });
    }
    c.nodes.extend(exit);
    let last = c.nodes.len() - 1;
    c.nodes[last - 1].max_speed = exit_speed;
    c.nodes[last].max_speed = after_exit;
    c.pit_nodes = (c.nodes.len() - t) as i32;
    c
}

#[test]
fn a_reversed_pit_lane_entered_in_a_corner_slower_than_the_limiter_keeps_its_limiter_zone() {
    let free = [
        (400.0, 0),
        (400.0, 2),
        (80.0, 2),
        (80.0, 2),
        (80.0, 2),
        (80.0, 0),
        (220.0, 1),
    ];
    let touching = [(80.0, 2); 7];
    for (what, exit_speed, after_exit, inner, zone) in [
        ("a corner under the limiter", 78.0, 400.0, free, 3..=6),
        ("a corner at the limiter", 80.0, 400.0, free, 3..=6),
        ("a corner just over the limiter", 81.0, 400.0, free, 3..=6),
        ("a corner over the limiter", 120.0, 400.0, free, 3..=6),
        ("a limiter from the first node", 78.0, 400.0, touching, 2..=8),
        ("the same, slower before it", 78.0, 60.0, touching, 2..=8),
    ] {
        let line = oval_with_pit_exit_in_a_corner(exit_speed, after_exit, &inner);
        let t = line.track_nodes as usize;
        let back = super::super::reverse::reverse(&line);
        assert_eq!(
            game_limiter(&back),
            (Some(t + zone.start()), Some(t + zone.end())),
            "{what}"
        );
        assert_eq!(limiter_faults(&back), Vec::<String>::new(), "{what}");
    }
}

#[test]
fn a_slow_node_before_the_limiter_zone_is_no_part_of_it_on_the_reversed_line() {
    let pit_lane = |slow: f32| {
        let inner = [
            (400.0, 2),
            (400.0, 0),
            (slow, 0),
            (400.0, 0),
            (80.0, 2),
            (80.0, 2),
            (80.0, 2),
            (80.0, 0),
            (220.0, 1),
        ];
        oval_with_pit_exit_in_a_corner(120.0, 400.0, &inner)
    };
    let without = super::super::reverse::reverse(&pit_lane(400.0));
    let t = without.track_nodes as usize;
    for slow in [78.0, 80.0, 81.0] {
        let line = pit_lane(slow);
        let mut back = super::super::reverse::reverse(&line);
        assert_eq!(game_limiter(&back), (Some(t + 3), Some(t + 6)), "{slow}");
        assert_eq!(limiter_faults(&back), Vec::<String>::new(), "{slow}");
        assert_eq!(back.nodes[t + 8].max_speed, 81.0, "{slow}");
        back.nodes[t + 8].max_speed = 400.0;
        assert_eq!(back, without, "{slow}: only the slow node may differ");
    }
}

#[test]
fn every_real_line_and_its_reverse_keep_the_limiter_zone_the_game_works_out() {
    let mut report = Vec::new();
    let (mut tested, mut all) = (0, 0);
    for slot in super::super::SLOTS.iter().filter(|s| s.raced) {
        all += 1;
        let Some(line) = real_line(&slot.level()) else {
            continue;
        };
        tested += 1;
        let back = super::super::reverse::reverse(&line);
        println!(
            "{}: limiter {:?}, reversed {:?}",
            slot.key,
            game_limiter(&line),
            game_limiter(&back)
        );
        for (what, c) in [("stock", &line), ("reversed", &back)] {
            report.extend(
                limiter_faults(c)
                    .into_iter()
                    .map(|f| format!("{} {what}: {f}", slot.key)),
            );
        }
    }
    println!("tested {tested} of {all} real lines and their reverses");
    assert!(report.is_empty(), "{}", report.join("\n"));
}

#[test]
fn a_built_pit_lane_mapping_runs_past_the_last_pit_node_and_so_does_its_reverse() {
    let host = oval();
    let made = generate(&splice(&host, &Splice::default()).unwrap(), &host).unwrap();
    reaches_past_the_last_pit_node(&made);
    assert_eq!(on_its_side(&made), 1.0);
    let back = super::super::reverse::reverse(&made);
    valid(&back);
    reaches_past_the_last_pit_node(&back);
    assert_eq!(on_its_side(&back), 1.0);
}

#[test]
fn every_real_pit_lane_mapping_reaches_the_exit_copy_and_its_reverse_runs_past_the_last_pit_node() {
    let mut report = Vec::new();
    for slot in super::super::SLOTS.iter().filter(|s| s.raced) {
        let Some(line) = real_line(&slot.level()) else {
            return;
        };
        reaches_the_exit_copy(&line);
        let back = super::super::reverse::reverse(&line);
        reaches_past_the_last_pit_node(&back);
        let (stock, reversed) = (on_its_side(&line), on_its_side(&back));
        if stock < 0.9 || reversed < 0.9 {
            report.push(format!(
                "{}: pit lane on its side {stock:.2}, reversed {reversed:.2}",
                slot.key
            ));
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

#[test]
fn every_real_line_adds_up_to_its_incident_totals_and_so_does_its_reverse() {
    let mut report = Vec::new();
    for slot in super::super::SLOTS.iter().filter(|s| s.raced) {
        let Some(line) = real_line(&slot.level()) else {
            return;
        };
        let back = super::super::reverse::reverse(&line);
        for (what, c) in [("stock", &line), ("reversed", &back)] {
            if c.track_incidents != c.count_incidents() {
                report.push(format!(
                    "{} {what}: kept {:?}, counted {:?}",
                    slot.key,
                    c.track_incidents,
                    c.count_incidents()
                ));
            }
        }
        assert_eq!(Component::parse(&back.to_bytes()).unwrap(), back);
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

#[test]
fn the_real_bahrain_line_spliced_without_cuts_is_itself() {
    let Some(base) = real_bahrain() else {
        return;
    };
    let made = generate(&splice(&base, &Splice::default()).unwrap(), &base).unwrap();
    valid(&made);
    let mut incidents = base.incidents.clone();
    incidents.sort_by_key(|(k, _)| *k);
    assert_eq!(made.incidents, incidents);
    assert_eq!(made.edges, base.edges);
    let differ: Vec<usize> = (0..base.nodes.len())
        .filter(|&k| made.nodes[k] != base.nodes[k])
        .collect();
    assert!(
        differ.is_empty(),
        "{:?}",
        differ
            .iter()
            .map(|&k| (k, made.nodes[k], base.nodes[k]))
            .collect::<Vec<_>>()
    );
    assert_eq!(made.pit_lane_mapping, base.pit_lane_mapping);
    assert_eq!(made, Component { incidents, ..base });
}

#[test]
fn the_real_bahrain_short_and_shorter_cut_through_the_infield() {
    let Some(base) = real_bahrain() else {
        return;
    };
    let link = json!({ "from": [-11858, -54254], "via": [[-11438, -53467], [-11233, -51704], [-11959, -49133],
        [-12799, -47554], [-14367, -44625], [-15594, -41896]], "to": [-16133, -40500] });
    let short: Source = serde_json::from_value(json!({ "cuts": [link] })).unwrap();
    let made = build(&short, &base).unwrap();
    valid(&made);
    let km = lap_metres(&made) / 1000.0;
    assert!((3.6..3.9).contains(&km), "{km}");
    assert_eq!(made.pit_nodes, base.pit_nodes);
    assert_eq!(made.grid.len(), base.grid.len());
    assert_eq!(made.drs_start.len(), 2);
    assert_eq!(made.sectors.len(), 2);
    assert!(
        made.corners > 5 && made.corners < base.corners,
        "{}",
        made.corners
    );
    assert_eq!(Component::parse(&made.to_bytes()).unwrap(), made);

    let shorter: Source = serde_json::from_value(json!({
        "cuts": [{ "from": [-38133, -45171], "via": [[-37920, -46051], [-36188, -49203], [-33312, -51361],
            [-30738, -52226], [-27168, -52824], [-23505, -53423]], "to": [-22551, -53715] }, link],
        "pit_exit": { "from": [-36970, -48251], "via": [[-36729, -48769], [-35997, -49646], [-35554, -50009],
            [-34603, -50644]], "to": [-34113, -50940] } }))
    .unwrap();
    let made = build(&shorter, &base).unwrap();
    valid(&made);
    let km = lap_metres(&made) / 1000.0;
    assert!((3.5..3.85).contains(&km), "{km}");
    assert_ne!(made.pit_exit, base.pit_exit);
    assert_eq!(made.garages.len(), base.garages.len());
    assert_eq!(made.pit_stops.len(), base.pit_stops.len());
    assert_eq!(Component::parse(&made.to_bytes()).unwrap(), made);
}

#[test]
fn the_real_bahrain_from_its_own_ai_line_is_like_it() {
    let Some(base) = real_bahrain() else {
        return;
    };
    let (t, p) = (base.track_nodes as usize, base.pit_nodes as usize);
    let pos: Vec<[f64; 3]> = base.nodes.iter().map(|n| n.pos).collect();
    let ai = AiLine {
        lap: pos[..t].to_vec(),
        pit: pos[t + 1..t + p - 1].to_vec(),
        start: pos[idx(base.start)],
        finish: Some(pos[idx(base.finish)]),
        ..AiLine::default()
    };
    let made = from_ai(&ai, &base).unwrap();
    valid(&made);
    assert_eq!(made.track_nodes, base.track_nodes);
    assert_eq!(
        (made.finish, made.start, made.pit_entrance, made.pit_exit),
        (base.finish, base.start, base.pit_entrance, base.pit_exit)
    );
    assert!((lap_metres(&made) - lap_metres(&base)).abs() < 1.0);
    assert!(made.corners >= 8, "{}", made.corners);
    assert_eq!(made.grid.len(), base.grid.len());
    assert_eq!(Component::parse(&made.to_bytes()).unwrap(), made);
}

/// A 300 m square lap with a point every 10 m, and a pit lane that leaves its south side at x = 150 and runs straight
/// north across the square to its north side, so the lap point nearest it jumps ahead twice.
fn square_with_a_shortcut() -> (Vec<[f64; 3]>, usize, usize) {
    let mut pos: Vec<[f64; 3]> = Vec::new();
    pos.extend((0..30).map(|i| [i as f64 * 1000.0, 0.0, 0.0]));
    pos.extend((0..30).map(|i| [30000.0, i as f64 * 1000.0, 0.0]));
    pos.extend((0..30).map(|i| [30000.0 - i as f64 * 1000.0, 30000.0, 0.0]));
    pos.extend((0..30).map(|i| [0.0, 30000.0 - i as f64 * 1000.0, 0.0]));
    let t = pos.len();
    let lap = pos.clone();
    pos.extend([
        lap[14],
        lap[15],
        [15000.0, 10000.0, 0.0],
        [15000.0, 20000.0, 0.0],
        lap[75],
        lap[76],
    ]);
    let p = pos.len() - t;
    (pos, t, p)
}

fn lap_steps(map: &[PitMapping], line: &Line) -> Vec<f64> {
    let arcs: Vec<f64> = map
        .iter()
        .map(|m| line.arc(idx(m.track_node), m.track_distance as f64, false))
        .collect();
    arcs.windows(2)
        .map(|w| (w[1] - w[0] + line.lap / 2.0).rem_euclid(line.lap) - line.lap / 2.0)
        .collect()
}

#[test]
fn a_pit_lane_across_a_loop_of_the_lap_maps_to_the_lap_at_an_even_pace() {
    let (pos, t, p) = square_with_a_shortcut();
    let line = Line::new(&pos, t, p);
    let mut near = None;
    let raw: Vec<PitMapping> = (0..=311)
        .map(|s| {
            let s = line.pit_at[1] + s as f64;
            pit_point(&pos, &line, t, p, &Reach::default(), s, &mut near)
        })
        .collect();
    let worst = lap_steps(&raw, &line).into_iter().fold(0.0, f64::max);
    assert!(
        worst > SHORTCUT,
        "the pit lane was meant to cut across the lap: {worst}"
    );

    let made = mapping(&Draft::default(), &line, &pos, t, p, &Reach::default());
    assert_eq!(made.len(), raw.len());
    for step in lap_steps(&made, &line) {
        assert!((0.0..=SHORTCUT).contains(&step), "a step of {step} m");
    }
    assert_eq!(made[0].pit_node, raw[0].pit_node);
    assert_eq!(made[0].track_node, raw[0].track_node);
    assert_eq!(made[311].track_node, raw[311].track_node);
}
