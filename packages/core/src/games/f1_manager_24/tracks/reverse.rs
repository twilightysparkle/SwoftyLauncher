//! A race line driven the other way round. The nodes keep their places and are numbered from the other end; the
//! start and finish lines, pit entry and exit swap; braking, corner stretches and incident spots move to the
//! other side of each apex; the pit limiter zone, DRS zones, sectors, the grid and the pit lane mapping are worked
//! out again along the new direction; and inside and outside swap.

use std::collections::BTreeMap;

pub(super) use swofty_line_thinning::metres;

use super::component::{Component, Edge, Node, PitMapping, Position};
use super::generate::{Reach, mapping_end, pit_point, previous_edges};

const FLAT_OUT: f64 = 400.0;
const NEAR: f64 = 1e-4;
/// The game takes the last run of the slowest pit nodes from the entry copy on for the limiter zone, so an entry in a
/// corner and every other slow node outside the zone have to stay this much faster (km/h) than the limiter.
const OVER_LIMITER: f32 = 1.0;

/// Distances along a line, in metres, from its node positions.
pub(super) struct Line {
    t: usize,
    p: usize,
    pub(super) lap_len: Vec<f64>,
    pit_len: Vec<f64>,
    pub(super) lap_at: Vec<f64>,
    pub(super) pit_at: Vec<f64>,
    pub(super) lap: f64,
}

fn cumulative(lens: &[f64]) -> Vec<f64> {
    let mut at = vec![0.0];
    for l in lens {
        at.push(at[at.len() - 1] + l);
    }
    at
}

impl Line {
    pub(super) fn new(pos: &[[f64; 3]], t: usize, p: usize) -> Self {
        let lap_len: Vec<f64> = (0..t).map(|k| metres(pos[k], pos[(k + 1) % t])).collect();
        let mut pit_len: Vec<f64> = (0..p - 1).map(|j| metres(pos[t + j], pos[t + j + 1])).collect();
        pit_len.push(0.0);
        let lap_at = cumulative(&lap_len);
        let pit_at = cumulative(&pit_len);
        Self {
            t,
            p,
            lap: lap_at[t],
            lap_len,
            pit_len,
            lap_at,
            pit_at,
        }
    }

    fn is_pit(&self, n: usize) -> bool {
        n >= self.t
    }

    pub(super) fn seg_len(&self, n: usize) -> f64 {
        match self.is_pit(n) {
            true => self.pit_len[n - self.t],
            false => self.lap_len[n],
        }
    }

    pub(super) fn next(&self, n: usize) -> usize {
        match self.is_pit(n) {
            true if n + 1 < self.t + self.p => n + 1,
            true => n,
            false => (n + 1) % self.t,
        }
    }

    /// How far along the lap (or the pit lane, for a pit node) a point is.
    pub(super) fn arc(&self, n: usize, d: f64, clamp: bool) -> f64 {
        let d = if clamp { d.min(self.seg_len(n)) } else { d };
        match self.is_pit(n) {
            true => self.pit_at[n - self.t] + d,
            false => self.lap_at[n] + d,
        }
    }

    pub(super) fn at_arc(&self, s: f64) -> (usize, f64) {
        let s = s.rem_euclid(self.lap);
        let k = self
            .lap_at
            .partition_point(|&x| x <= s)
            .saturating_sub(1)
            .min(self.t - 1);
        (k, s - self.lap_at[k])
    }

    pub(super) fn at_pit_arc(&self, s: f64) -> (usize, f64) {
        let s = s.clamp(0.0, self.pit_at[self.p]);
        let j = self
            .pit_at
            .partition_point(|&x| x <= s)
            .saturating_sub(1)
            .min(self.p - 1);
        (self.t + j, s - self.pit_at[j])
    }

    /// From `a` on to `b` along the lap.
    pub(super) fn fwd(&self, a: usize, b: usize) -> f64 {
        (self.lap_at[b] - self.lap_at[a]).rem_euclid(self.lap)
    }

    /// The lap node that lets the pit lane starters go: the last one `before` metres or more ahead of the pit exit,
    /// counted no further back than the start line, or the pit entrance when that is nearer the exit. Never past the
    /// exit.
    pub(super) fn release_node(&self, entrance: usize, start: usize, exit: usize, before: f64) -> usize {
        let from = match self.fwd(start, exit) <= self.fwd(entrance, exit) {
            true => start,
            false => entrance,
        };
        let most = (self.fwd(from, exit) - before).max(0.0);
        (0..self.t)
            .map(|i| (from + i) % self.t)
            .take_while(|&k| self.fwd(from, k) <= most + 1e-3)
            .last()
            .unwrap_or(from)
    }
}

struct Reverser<'a> {
    old: &'a Component,
    line: Line,
    new_pos: Vec<[f64; 3]>,
    new_line: Line,
    t: usize,
    p: usize,
}

pub(super) fn idx(n: i32) -> usize {
    n.max(0) as usize
}

impl Reverser<'_> {
    fn new_index(&self, n: usize) -> usize {
        match n >= self.t {
            true => self.t + (self.p - 1 - (n - self.t)),
            false => self.t - 1 - n,
        }
    }

    /// Where a point `d` metres on from old node `n` is on the new line.
    fn remap(&self, mut n: usize, mut d: f64) -> (usize, f64) {
        let line = &self.line;
        while d > line.seg_len(n) + NEAR && line.next(n) != n {
            d -= line.seg_len(n);
            n = line.next(n);
        }
        if d <= NEAR {
            return (self.new_index(n), 0.0);
        }
        (self.new_index(line.next(n)), (line.seg_len(n) - d).max(0.0))
    }

    fn remap_pos(&self, n: usize, d: f64, off_line: f32) -> Position {
        let (node, distance) = self.remap(n, d);
        Position {
            node: node as i32,
            distance: distance as f32,
            off_line: flip(off_line),
        }
    }

    fn remap_position(&self, p: &Position) -> Position {
        self.remap_pos(idx(p.node), p.distance as f64, p.off_line)
    }

    fn lap_order(&self, p: &Position, finish: usize) -> f64 {
        let nl = &self.new_line;
        (nl.arc(idx(p.node), p.distance as f64, false) - nl.lap_at[finish]).rem_euclid(nl.lap)
    }

    fn run(&self) -> Component {
        let o = self.old;
        let (t, p) = (self.t, self.p);
        let mut nodes = vec![Node::default(); t + p];
        for (k, n) in o.nodes.iter().enumerate() {
            nodes[self.new_index(k)] = Node {
                dynamic_line_offset: flip(n.dynamic_line_offset),
                previous_edge: 0,
                ..*n
            };
        }
        let corner_map = self.mirror_corners(&mut nodes);
        self.mirror_pit(&mut nodes);

        let start = self.new_index(idx(o.finish));
        let finish = self.new_index(idx(o.start));
        let release = self.new_line.release_node(
            self.new_index(idx(o.pit_exit)),
            start,
            self.new_index(idx(o.pit_entrance)),
            self.line.fwd(idx(o.pit_lane_start_trigger), idx(o.pit_exit)),
        );
        let (edges, last_race) = self.edges(finish);
        previous_edges(&mut nodes, &edges, t, last_race);
        let reach = Reach::new(&edges, last_race, &self.new_line, t);

        let remapped = |ps: &[Position]| ps.iter().map(|q| self.remap_position(q)).collect::<Vec<_>>();
        let pit_mirrored = |ps: &[Position]| ps.iter().map(|q| self.pit_mirror_pos(q)).collect::<Vec<_>>();
        let by_lap = |mut ps: Vec<Position>| {
            ps.sort_by(|a, b| self.lap_order(a, finish).total_cmp(&self.lap_order(b, finish)));
            ps
        };
        let (drs_detection, drs_start, drs_end) = self.drs(finish);

        let mut incidents: BTreeMap<i32, [u8; 11]> = BTreeMap::new();
        for (key, flags) in &o.incidents {
            let k = idx(*key);
            let new_key = match k < t {
                true => corner_map.get(&k).copied().unwrap_or_else(|| self.new_index(k)),
                false => self.new_index(k.min(t + p - 1)),
            };
            let cur = incidents.entry(new_key as i32).or_default();
            for (c, f) in cur.iter_mut().zip(flags) {
                *c = (*c).max(*f);
            }
        }

        let mut c = Component {
            nodes,
            edges,
            last_race_edge: last_race as i32,
            pit_stops: remapped(&o.pit_stops),
            pit_lane_red_flags: pit_mirrored(&o.pit_lane_red_flags),
            garages: remapped(&o.garages),
            grid: o.grid.iter().map(|q| self.grid_pos(q)).collect(),
            drs_detection,
            drs_start,
            drs_end,
            sectors: by_lap(remapped(&o.sectors)),
            marshal_sectors: by_lap(remapped(&o.marshal_sectors)),
            safety_car: pit_mirrored(&o.safety_car),
            pit_lane_starts: pit_mirrored(&o.pit_lane_starts),
            track_nodes: o.track_nodes,
            pit_nodes: o.pit_nodes,
            corners: o.corners,
            pit_entrance: self.new_index(idx(o.pit_exit)) as i32,
            pit_exit: self.new_index(idx(o.pit_entrance)) as i32,
            finish: finish as i32,
            pit_loop: self.new_index(idx(o.pit_loop)) as i32,
            start: start as i32,
            pit_lane_start_trigger: release as i32,
            pit_lane_mapping: self.pit_mapping(&reach),
            incidents: incidents.into_iter().collect(),
            tail: o.tail.clone(),
            tail_properties: o.tail_properties.clone(),
            ..Component::default()
        };
        c.track_incidents = c.count_incidents();
        c
    }

    /// Speeds, braking and corner stretches for the new direction: each apex keeps its speed and the approach and
    /// exit speeds swap sides; corner stretches start at their new braking points and count down. Gives where each
    /// old node's incident spot moves to (mirrored about its corner's apex).
    fn mirror_corners(&self, nodes: &mut [Node]) -> BTreeMap<usize, usize> {
        let (o, line, t) = (self.old, &self.line, self.t);
        let sp: Vec<f64> = o.nodes[..t].iter().map(|n| n.max_speed as f64).collect();
        let ty: Vec<u8> = o.nodes[..t].iter().map(|n| n.node_type).collect();
        let cn: Vec<u8> = o.nodes[..t].iter().map(|n| n.corner_number).collect();
        let c = o.corners as i64;
        let back = |k: usize, by: usize| (k + t - by % t) % t;
        let fwd = |a: usize, b: usize| line.fwd(a, b);

        let interp = |prof: &[(f64, f64)], x: f64| {
            for w in prof.windows(2) {
                let ((x0, v0), (x1, v1)) = (w[0], w[1]);
                if x <= x1 {
                    if x1 - x0 < 1e-6 {
                        return v1;
                    }
                    return v0 + (v1 - v0) * (x - x0) / (x1 - x0);
                }
            }
            FLAT_OUT
        };

        let apexes: Vec<usize> = (0..t)
            .filter(|&k| {
                let prev = sp[back(k, 1)];
                sp[k] < FLAT_OUT
                    && sp[k] <= prev
                    && sp[k] <= sp[(k + 1) % t]
                    && !(sp[k] == prev && prev < FLAT_OUT && k >= 1 && prev <= sp[back(k, 2)])
            })
            .collect();
        let mut new_sp = vec![FLAT_OUT; t];
        let mut new_ty = vec![0u8; t];
        let mut ramp_nodes = vec![false; t];
        for &a in &apexes {
            let mut prof_in = vec![(0.0, sp[a])];
            let mut ty_far = 0.0;
            let mut k = a;
            loop {
                let j = back(k, 1);
                prof_in.push((fwd(j, a), sp[j]));
                if sp[j] < sp[k] || j == a {
                    break;
                }
                if ty[j] == 1 {
                    ty_far = fwd(j, a);
                }
                ramp_nodes[j] = true;
                if sp[j] >= FLAT_OUT {
                    break;
                }
                k = j;
            }
            let mut prof_out = vec![(0.0, sp[a])];
            let mut k = a;
            loop {
                let j = (k + 1) % t;
                prof_out.push((fwd(a, j), sp[j]));
                if sp[j] < sp[k] || sp[j] >= FLAT_OUT || j == a {
                    break;
                }
                k = j;
            }
            let in_end = prof_in[prof_in.len() - 1].0;
            let mut k = (a + 1) % t;
            while fwd(a, k) < in_end && k != a {
                let x = fwd(a, k);
                new_sp[k] = new_sp[k].min(interp(&prof_in, x));
                if x <= ty_far + 1.0 {
                    new_ty[k] = 1;
                }
                k = (k + 1) % t;
            }
            let out_end = prof_out[prof_out.len() - 1].0;
            let mut k = back(a, 1);
            while fwd(k, a) < out_end && k != a {
                new_sp[k] = new_sp[k].min(interp(&prof_out, fwd(k, a)));
                k = back(k, 1);
            }
        }
        for &a in &apexes {
            new_sp[a] = new_sp[a].min(sp[a]);
            new_ty[a] = 0;
            for step in [1, t - 1] {
                let mut k = (a + step) % t;
                while sp[k] == sp[a] && k != a {
                    new_sp[k] = new_sp[k].min(sp[a]);
                    k = (k + step) % t;
                }
            }
        }
        for k in 0..t {
            if ty[k] == 1 && sp[k] >= FLAT_OUT && !ramp_nodes[k] {
                new_ty[k] = 1;
            }
        }

        let mut regions: Vec<(u8, Vec<usize>)> = Vec::new();
        for k in 0..t {
            if cn[k] != cn[back(k, 1)] && !regions.iter().any(|r| r.0 == cn[k]) {
                let mut ks = vec![k];
                let mut j = (k + 1) % t;
                while cn[j] == cn[k] && j != k {
                    ks.push(j);
                    j = (j + 1) % t;
                }
                regions.push((cn[k], ks));
            }
        }
        if regions.is_empty() {
            for k in 0..t {
                nodes[self.new_index(k)].max_speed = new_sp[k] as f32;
                nodes[self.new_index(k)].node_type = new_ty[k];
            }
            return (0..t).map(|k| (k, self.new_index(k))).collect();
        }
        let anchor: Vec<usize> = regions
            .iter()
            .map(|(_, ks)| {
                let limited = ks.iter().filter(|&&k| sp[k] < FLAT_OUT).fold(
                    None,
                    |best: Option<usize>, &k| match best {
                        Some(b) if sp[b] <= sp[k] => Some(b),
                        _ => Some(k),
                    },
                );
                let flat_braking = ks.iter().rev().find(|&&k| ty[k] == 1).copied();
                limited.or(flat_braking).unwrap_or(ks[0])
            })
            .collect();
        let mut order: Vec<usize> = (0..regions.len()).collect();
        order.sort_by(|&x, &y| line.lap_at[anchor[x]].total_cmp(&line.lap_at[anchor[y]]));
        let mut new_start = vec![0usize; regions.len()];
        for (i, &r) in order.iter().enumerate() {
            let a = anchor[r];
            let next = anchor[order[(i + 1) % order.len()]];
            let limit = if next != a { fwd(a, next) } else { line.lap };
            let mut k = a;
            loop {
                let j = (k + 1) % t;
                if fwd(a, j) >= limit || j == a {
                    break;
                }
                if new_sp[j] < FLAT_OUT || new_ty[j] == 1 {
                    k = j;
                } else {
                    break;
                }
            }
            new_start[r] = k;
        }
        let mut new_cn = vec![0u8; t];
        let mut marks: Vec<(usize, u8)> = (0..regions.len()).map(|r| (new_start[r], regions[r].0)).collect();
        marks.sort_by(|x, y| line.lap_at[y.0].total_cmp(&line.lap_at[x.0]));
        for (i, &(k0, num)) in marks.iter().enumerate() {
            let k_end = marks[(i + 1) % marks.len()].0;
            let mut k = k0;
            loop {
                new_cn[k] = (c + 1 - num as i64) as u8;
                k = back(k, 1);
                if k == k_end || k == k0 {
                    break;
                }
            }
        }
        for k in 0..t {
            let n = &mut nodes[self.new_index(k)];
            n.max_speed = new_sp[k] as f32;
            n.node_type = new_ty[k];
            n.corner_number = new_cn[k];
        }

        let mut corner_map = BTreeMap::new();
        for (r, (_, ks)) in regions.iter().enumerate() {
            let a = anchor[r];
            for &k in ks {
                let behind = fwd(k, a);
                let m = if behind < line.lap / 2.0 {
                    let (m, d) = line.at_arc(line.lap_at[a] + behind);
                    if d < line.lap_len[m] / 2.0 { m } else { (m + 1) % t }
                } else {
                    k
                };
                corner_map.insert(k, self.new_index(m));
            }
        }
        corner_map
    }

    /// The pit limiter zone, as old pit nodes: the lowest speed among the nodes that hold a speed, and the run of
    /// nodes at it from the first one that holds it. A slow node before the zone that holds nothing is none of it.
    fn limiter(&self) -> (usize, usize) {
        let (t, p) = (self.t, self.p);
        let pit = &self.old.nodes[t..t + p];
        let mut holding: Vec<usize> = (0..p).filter(|&j| pit[j].node_type == 2).collect();
        if holding.is_empty() {
            holding = (0..p).collect();
        }
        let low = holding
            .iter()
            .map(|&j| pit[j].max_speed)
            .fold(f32::INFINITY, f32::min);
        let j0 = holding
            .iter()
            .copied()
            .find(|&j| pit[j].max_speed == low)
            .unwrap_or(0);
        let mut j1 = j0;
        while j1 + 1 < p && pit[j1 + 1].max_speed == low {
            j1 += 1;
        }
        (t + j0, t + j1)
    }

    fn mirror_pit(&self, nodes: &mut [Node]) {
        let (o, t, p) = (self.old, self.t, self.p);
        let (z0, z1) = self.limiter();
        let mut before = 0;
        let mut k = z0;
        while k > t && o.nodes[k - 1].node_type == 2 {
            before += 1;
            k -= 1;
        }
        for k in t..t + p {
            nodes[self.new_index(k)].node_type = 0;
        }
        for k in z1 + 1..(z1 + 1 + before).min(t + p) {
            nodes[self.new_index(k)].node_type = 2;
        }
        for k in z0 + 1..=z1 {
            nodes[self.new_index(k)].node_type = 2;
        }
        let entry_track = idx(o.pit_exit);
        let first_speed = match o.nodes[t].max_speed {
            0.0 => FLAT_OUT as f32,
            s => s,
        };
        nodes[t].max_speed = first_speed.min(nodes[self.new_index((entry_track + 1) % t)].max_speed);
        let entry_speed = nodes[self.new_index(entry_track)].max_speed;
        let limit = o.nodes[z0].max_speed;
        nodes[t + 1].max_speed = entry_speed.max(limit + OVER_LIMITER);
        let zone = self.new_index(z1)..=self.new_index(z0);
        for k in (t + 2..t + p - 2).filter(|k| !zone.contains(k)) {
            if nodes[k].max_speed > 0.0 && nodes[k].max_speed <= limit {
                nodes[k].max_speed = limit + OVER_LIMITER;
            }
        }
    }

    /// A pit lane position mirrored about the middle of the limiter zone.
    fn pit_mirror_pos(&self, q: &Position) -> Position {
        let line = &self.line;
        let (z0, z1) = self.limiter();
        let centre = line.arc(z0, 0.0, false) + line.arc(z1, 0.0, false);
        let s = line.arc(idx(q.node), q.distance as f64, false);
        let (n, d) = line.at_pit_arc(centre - s);
        self.remap_pos(n, d, q.off_line)
    }

    /// A grid slot as far behind the new start line as it was behind the old one.
    fn grid_pos(&self, q: &Position) -> Position {
        let (o, line) = (self.old, &self.line);
        let start = line.arc(idx(o.start), 0.0, false);
        let behind = (start - line.arc(idx(q.node), q.distance as f64, false)).rem_euclid(line.lap);
        let (n, d) = line.at_arc(line.arc(idx(o.finish), 0.0, false) + behind);
        self.remap_pos(n, d, q.off_line)
    }

    /// DRS zones run between the same points the other way; detection stays as far before the zone.
    fn drs(&self, finish: usize) -> (Vec<Position>, Vec<Position>, Vec<Position>) {
        let (o, line) = (self.old, &self.line);
        let mut zones = Vec::new();
        for (i, (zs, ze)) in o.drs_start.iter().zip(&o.drs_end).enumerate() {
            let s_start = line.arc(idx(zs.node), zs.distance as f64, false);
            let s_end = line.arc(idx(ze.node), ze.distance as f64, false);
            let detection = o.drs_detection.get(i).map(|det| {
                let gap =
                    (s_start - line.arc(idx(det.node), det.distance as f64, false)).rem_euclid(line.lap);
                let (n, d) = line.at_arc(s_end + gap);
                self.remap_pos(n, d, det.off_line)
            });
            zones.push((detection, self.remap_position(ze), self.remap_position(zs)));
        }
        zones.sort_by(|a, b| {
            self.lap_order(&a.1, finish)
                .total_cmp(&self.lap_order(&b.1, finish))
        });
        (
            zones.iter().filter_map(|z| z.0).collect(),
            zones.iter().map(|z| z.1).collect(),
            zones.iter().map(|z| z.2).collect(),
        )
    }

    /// The pit lane mapping again, a point every metre from the new entry copy on to [`mapping_end`]: along the old
    /// mapping's stretch its points the other way round, the pit lane on the other side; past it, on what was the
    /// entry spur and is now the end of the pit lane, the lap point beside each.
    fn pit_mapping(&self, reach: &Reach) -> Vec<PitMapping> {
        let (o, line, nl) = (self.old, &self.line, &self.new_line);
        let (t, p) = (self.t, self.p);
        let m = &o.pit_lane_mapping;
        if m.len() < 2 {
            return Vec::new();
        }
        let mut xs = Vec::new();
        let mut ts = Vec::new();
        let mut unwrap = 0.0;
        let mut prev: Option<f64> = None;
        for e in m {
            xs.push(line.arc(idx(e.pit_node), e.pit_distance as f64, true));
            let s = line.arc(idx(e.track_node), e.track_distance as f64, true);
            if prev.is_some_and(|p| s + unwrap < p - line.lap / 2.0) {
                unwrap += line.lap;
            }
            prev = Some(s + unwrap);
            ts.push(s + unwrap);
        }
        let exit_copy = line.pit_at[p - 2];
        let from = nl.pit_at[1];
        let end = mapping_end(nl, p);
        let mut near = None;
        let mut out = Vec::new();
        let mut x = 0.0;
        while from + x <= end + 1e-6 {
            let s = exit_copy - x;
            if s < xs[0] - 1e-6 {
                out.push(pit_point(&self.new_pos, nl, t, p, reach, from + x, &mut near));
                x += 1.0;
                continue;
            }
            let j = xs
                .partition_point(|&v| v <= s)
                .saturating_sub(1)
                .min(xs.len() - 2);
            let (x0, x1) = (xs[j], xs[j + 1]);
            let f = if x1 - x0 < 1e-9 {
                0.0
            } else {
                ((s - x0) / (x1 - x0)).clamp(0.0, 1.0)
            };
            let along = ts[j] + (ts[j + 1] - ts[j]) * f;
            let off = m[j].off_track as f64 + (m[j + 1].off_track as f64 - m[j].off_track as f64) * f;
            let intersect = if f < 0.5 {
                m[j].intersect
            } else {
                m[j + 1].intersect
            };
            let (pn, pd) = line.at_pit_arc(s);
            let (npn, npd) = self.remap(pn, pd);
            let (tn, td) = line.at_arc(along);
            let (ntn, ntd) = self.remap(tn, td);
            near = Some(nl.arc(ntn, ntd, false));
            out.push(PitMapping {
                pit_node: npn as i32,
                track_node: ntn as i32,
                pit_distance: npd as f32,
                track_distance: ntd as f32,
                off_track: flip(off as f32),
                intersect,
            });
            x += 1.0;
        }
        out
    }

    /// The edges on the new line, inside and outside swapped, ordered from the finish line round the lap and then
    /// along the pit lane; and the index of the last lap edge.
    fn edges(&self, finish: usize) -> (Vec<Edge>, usize) {
        let (o, t, p) = (self.old, self.t, self.p);
        let swapped = |e: &Edge, n: usize, d: f64| Edge {
            inside: e.outside,
            outside: e.inside,
            inside_offset: e.outside_offset,
            outside_offset: e.inside_offset,
            inside_type: e.outside_type,
            outside_type: e.inside_type,
            node: n as i32,
            distance: d as f32,
            off_line: flip(e.off_line),
        };
        let exit_copy = self.new_index(t + 1);
        let mut out: Vec<Edge> = Vec::new();
        for e in &o.edges {
            let (n, d) = self.remap(idx(e.node), e.distance as f64);
            if n == exit_copy && d == 0.0 {
                continue;
            }
            out.push(swapped(e, n, d));
        }
        let entrance_copy = self.new_index(t + p - 2);
        if !out
            .iter()
            .any(|e| idx(e.node) == entrance_copy && e.distance == 0.0)
        {
            let junction = o.pit_exit;
            if let Some(src) = o.edges.iter().find(|e| e.node == junction && e.distance == 0.0) {
                out.push(swapped(src, entrance_copy, 0.0));
            }
        }
        let order = |n: usize| if n < t { (n + t - finish) % t } else { n };
        out.sort_by(|a, b| {
            order(idx(a.node))
                .cmp(&order(idx(b.node)))
                .then(a.distance.total_cmp(&b.distance))
        });
        let last_race = out.iter().rposition(|e| idx(e.node) < t).unwrap_or(0);
        (out, last_race)
    }
}

/// The length of a lap of `line`, in metres.
pub fn lap_metres(line: &Component) -> f64 {
    let (t, p) = (line.track_nodes as usize, line.pit_nodes as usize);
    let pos: Vec<[f64; 3]> = line.nodes.iter().map(|n| n.pos).collect();
    Line::new(&pos, t, p).lap
}

/// The other side of the line: `-x`, with no negative zero, so a line on the racing line stays at `0.0`.
fn flip(x: f32) -> f32 {
    0.0 - x
}

/// `old` driven the other way round.
pub fn reverse(old: &Component) -> Component {
    let (t, p) = (old.track_nodes as usize, old.pit_nodes as usize);
    let pos: Vec<[f64; 3]> = old.nodes.iter().map(|n| n.pos).collect();
    let line = Line::new(&pos, t, p);
    let mut new_pos = vec![[0.0; 3]; t + p];
    let r = Reverser {
        old,
        line,
        new_pos: Vec::new(),
        new_line: Line::new(&pos, t, p),
        t,
        p,
    };
    for (k, &q) in pos.iter().enumerate() {
        new_pos[r.new_index(k)] = q;
    }
    let r = Reverser {
        new_line: Line::new(&new_pos, t, p),
        new_pos,
        ..r
    };
    r.run()
}
