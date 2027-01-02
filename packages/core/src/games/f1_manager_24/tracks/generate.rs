//! A race line worked out from where it runs. A [`Draft`] is the lap and the pit lane as points in the level, each
//! with what is known about it; [`generate`] works out the rest from the shape (corner speeds, braking and corner
//! stretches, track widths, the pit lane mapping, where the marks go) into a `RaceSimTrackComponent`.
//!
//! [`splice`] drafts a layout on a stock track's own roads: its line with stretches cut out and links run instead.
//! [`from_ai`] drafts one from another game's AI line put in the level's frame.

use std::collections::BTreeMap;

use serde::Deserialize;
use swofty_line_thinning::{self as thin, THIN_GAP, THIN_PIT_GAP, simplify};

use super::component::{Component, Edge, Node, PitMapping, Position};
use super::reverse::{Line, idx, metres};
use crate::{Error, Result};

const FLAT_OUT: f32 = 400.0;
/// How far apart the nodes of a new link are, in metres.
const SPACING: f64 = 20.0;
/// A cut ending this close to a node, in metres, ends at the node.
const SNAP: f64 = 2.0;
/// A step of the pit lane mapping this far along the lap, in metres, in one metre of pit lane is the pit lane
/// running straight across a stretch of the lap, not driving beside it.
const SHORTCUT: f64 = 30.0;
/// The most lap, in metres, a metre of pit lane is spread over when a shortcut is smoothed out.
const SHORTCUT_SLOPE: f64 = 4.0;
/// A bend tighter than this radius, in metres, is a corner.
const CORNER: f64 = 250.0;
/// A corner faster than this, in km/h, is taken flat out.
const FLAT_CORNER: f32 = 300.0;
/// Braking for a corner starts at most this far before its apex, in metres.
const BRAKING: f64 = 45.0;
/// Half the stretch a bend's radius is measured over, in metres.
const BEND: f64 = 15.0;
/// Nodes this far after a link joins the line, in metres, are worked out again from the new shape.
const SETTLE: f64 = 30.0;
/// The most nodes, lap and pit lane together, a race line may have. The game hangs loading a level whose line has
/// 357 (an AI line kept point for point) and loads one with 143; stock lines have at most 153.
pub const MAX_NODES: usize = 200;
/// An AI line with more nodes than this is thinned to about it, the stock lines' density.
const THIN_TO: usize = 150;
/// The rule for thinning an AI line whose file asks for it, picked by the curve the game runs through the nodes
/// ([`thin`]). A file without the field keeps the older one, since a room's games need the same nodes.
const THINNING: u64 = 2;
/// An AI line thinned by [`THINNING`] keeps at most this many nodes, as many as the longest stock line; more only when
/// the points that have to stay and the gaps between them need more.
const THIN_BY_CURVE: usize = 153;
/// Set to anything, it thins every AI line by the older rule, for a comparison on one PC: in a room the two games'
/// lines would have different nodes, and the guest would not see the host's race.
pub const OLD_THINNING_ENV: &str = "SWOFTY_F1M_OLD_THINNING";
/// What a line file that asks for a rule this launcher doesn't have says.
const NEWER: &str = "This track needs a newer launcher. Update the launcher and try again.";
/// Thinning keeps any point further than this from the line through the kept ones, in metres on the ground, at
/// first; it widens until the line is down to [`THIN_TO`].
const THIN_TOLERANCE: f64 = 1.5;
/// A dynamic line offset from the host stays this far inside the track's narrower side, in metres.
const OFFSET_MARGIN: f32 = 1.0;
/// The runoff either side (inside, outside) of an AI line point without its own, in metres from the track's edge to
/// the barriers: the median of the stock lines away from the street tracks.
const RUNOFF: [f32; 2] = [9.1, 10.8];
/// The most runoff a stock line has, in metres.
const MAX_RUNOFF: f32 = 20.0;
/// An AI line's bends are measured this far either side of a point, in metres: about a stock line's node spacing,
/// over which the stock lines' corner types and dynamic line offsets go with the radius.
const REACH: f64 = 45.0;
/// A flat out stretch of an AI line is a bend where its radius is under this, in metres, and a straight where it is
/// wider: about where the stock lines' corner types turn from one to the other.
const STRAIGHT_RADIUS: f64 = 150.0;
/// A dynamic line offset worked out from the shape moves the line this share of the way to the middle of the track
/// in a bend at least as tight as [`OFFSET_BEND`], and less in wider ones, as the stock lines' offsets do.
const OFFSET_SHARE: f64 = 0.25;
/// See [`OFFSET_SHARE`], in metres.
const OFFSET_BEND: f64 = 200.0;
/// A worked out dynamic line offset is at most this, in metres; the stock lines' stay within about 3.
const MAX_OFFSET: f64 = 3.0;
/// A worked out high risk kerb is a corner stretch's point nearest an edge, where the line runs this close to it in
/// metres in a bend tighter than twice [`CORNER`].
const KERB_EDGE: f32 = 2.0;

/// A point of a draft line.
#[derive(Debug, Clone, Default)]
pub struct Point {
    pub pos: [f64; 3],
    /// The node as the line this one follows has it; `None` to work it out from the shape.
    pub node: Option<Node>,
    /// The edges from this point on towards the next, by metres from it.
    pub edges: Vec<Edge>,
    /// The track's width either side of the line (inside, outside) in metres, for a point without edges.
    pub width: Option<[f32; 2]>,
    pub incident: Option<[u8; 11]>,
    /// The edge the line this one follows links the node back to (its `previous_edge`); `None`, or one no longer
    /// there, links the node by the usual rule.
    pub previous: Option<Previous>,
}

/// A node's `previous_edge` as a line has it: the edge `rank` of the node `back` nodes before it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Previous {
    pub back: usize,
    pub rank: usize,
    pub edge: Edge,
}

impl Previous {
    /// Node `k`'s previous edge in `line`, when it is on that node or one before it on the same part of the line.
    fn of(line: &Component, k: usize) -> Option<Previous> {
        let at = idx(line.nodes[k].previous_edge);
        let edge = *line.edges.get(at)?;
        let (n, t) = (idx(edge.node), line.track_nodes as usize);
        let back = match (k < t, n < t) {
            (true, true) => (k + t - n) % t,
            (false, false) if n <= k => k - n,
            _ => return None,
        };
        let rank = line.edges[..at].iter().filter(|e| e.node == edge.node).count();
        Some(Previous { back, rank, edge })
    }
}

/// Where a mark goes on the line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    At(Position),
    /// The point of the line nearest this point of the level, and as far to the side.
    Near([f64; 3]),
    /// A share of the lap from the finish line, or of the pit lane from its entry.
    Share(f64),
}

#[derive(Debug, Clone, Default)]
pub struct Marks {
    pub grid: Vec<Mark>,
    pub sectors: Vec<Mark>,
    pub marshal_sectors: Vec<Mark>,
    /// Each DRS zone's detection point, start and end.
    pub drs: Vec<(Option<Mark>, Mark, Mark)>,
    pub garages: Vec<Mark>,
    pub pit_stops: Vec<Mark>,
    pub pit_lane_red_flags: Vec<Mark>,
    pub safety_car: Vec<Mark>,
    pub pit_lane_starts: Vec<Mark>,
}

/// A race line before its nodes are worked out. Lap indices are into `lap`; pit lane node indices count on from
/// the lap's, as the component's do.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub lap: Vec<Point>,
    /// From entry to exit: copies of the lap points before and at the entry, the lane, and copies of the lap
    /// points at and after the exit.
    pub pit: Vec<Point>,
    pub pit_entrance: usize,
    pub pit_exit: usize,
    pub finish: usize,
    pub start: usize,
    pub pit_loop: usize,
    pub pit_lane_start_trigger: usize,
    pub marks: Marks,
    /// The pit lane mapping as far as it is known from the entry; the rest is worked out every metre.
    pub pit_lane_mapping: Vec<PitMapping>,
}

/// A stretch of the lap cut out and a link run instead: leaving the line at its point nearest `from`, through
/// `via`, joining it again at its point nearest `to`. Points are in the level, in centimetres.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    pub from: [f64; 2],
    #[serde(default)]
    pub via: Vec<[f64; 2]>,
    pub to: [f64; 2],
}

/// A layout on a stock track's own roads: its line with stretches cut out.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Splice {
    #[serde(default)]
    pub cuts: Vec<Cut>,
    /// The pit lane leaving its own line at `from` for a link to the lap at `to`, for a pit exit on a stretch cut
    /// out.
    #[serde(default)]
    pub pit_exit: Option<Cut>,
}

/// Another game's AI line in the level's frame, in centimetres.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiLine {
    /// The racing line round the lap, in driving order.
    pub lap: Vec<[f64; 3]>,
    /// The track's width either side of each lap point (inside, outside) in metres; left out, the host's usual.
    #[serde(default)]
    pub widths: Vec<[f32; 2]>,
    /// The pit lane, from where it leaves the lap to where it joins it again.
    pub pit: Vec<[f64; 3]>,
    /// The start line, and the finish line too when `finish` is left out.
    pub start: [f64; 3],
    #[serde(default)]
    pub finish: Option<[f64; 3]>,
    /// Marks left out are put where the host has them, by share of the lap or the pit lane.
    #[serde(default)]
    pub grid: Vec<[f64; 3]>,
    #[serde(default)]
    pub garages: Vec<[f64; 3]>,
    #[serde(default)]
    pub pit_stops: Vec<[f64; 3]>,
    #[serde(default)]
    pub sectors: Vec<[f64; 3]>,
    /// Each DRS zone's detection point, start and end.
    #[serde(default)]
    pub drs: Vec<[[f64; 3]; 3]>,
    /// Each lap point's dynamic line offset in metres; left out, the host's by share of the lap, kept inside the
    /// track's narrower side.
    #[serde(default)]
    pub offsets: Vec<f32>,
    /// Each lap point's high risk kerb flag; left out, the host's by share of the lap.
    #[serde(default)]
    pub kerbs: Vec<u8>,
    /// Each lap point's runoff either side (inside, outside): metres from the track's edge to the first barrier or
    /// wall, 0 for a wall at the edge, at most 20; left out, the stock tracks' usual away from the streets.
    #[serde(default)]
    pub runoff: Vec<[f32; 2]>,
    /// Works out the dynamic line offsets and high risk kerbs the line doesn't carry from its own shape and widths
    /// instead of taking the host's by share of the lap.
    #[serde(default)]
    pub from_shape: bool,
    /// The real circuit's turns in lap order from the finish line: turn 1 first, or, where the finish line is not
    /// before turn 1, the first turn after it and on round to the one before it. Given, the lap has one corner per
    /// turn, numbered as the circuit numbers them, instead of one per bend worked out from the shape; speeds, braking
    /// and corner types still come from the shape.
    #[serde(default)]
    pub corners: Vec<Turn>,
    /// Which rule thins a line with too many points for the game: 2 picks them by the curve the game runs through the
    /// nodes and the room beside it; left out, the older rule.
    #[serde(default)]
    pub thinning: Option<u64>,
}

/// One of a real circuit's turns: its number and how far its apex is along the lap from the finish line, in metres.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub turn: u8,
    pub at: f64,
}

/// A line file of an addon: an AI line, or cuts in the base track's own line.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Source {
    Ai(Box<AiLine>),
    Splice(Splice),
}

/// The line file `data` holds.
pub fn read(data: &[u8]) -> Result<Source> {
    #[derive(Deserialize)]
    struct Asks {
        #[serde(default)]
        thinning: Option<serde_json::Value>,
    }
    let asks = serde_json::from_slice::<Asks>(data).ok().and_then(|a| a.thinning);
    if asks.is_some_and(|rule| rule.as_u64() != Some(THINNING)) {
        return Err(Error::Other(NEWER.into()));
    }
    serde_json::from_slice(data).map_err(|e| Error::Other(e.to_string()))
}

/// The race line `source` describes, on the base track whose line is `base`.
pub fn build(source: &Source, base: &Component) -> Result<Component> {
    #[cfg(test)]
    tests::BUILT.set(tests::BUILT.get() + 1);
    let line = match source {
        Source::Ai(ai) => from_ai(ai, base)?,
        Source::Splice(spec) => generate(&splice(base, spec)?, base)?,
    };
    fits(&line)?;
    Ok(line)
}

/// Refuses a line with more than [`MAX_NODES`] nodes, which the game hangs loading.
pub fn fits(line: &Component) -> Result<()> {
    let n = line.nodes.len();
    if n > MAX_NODES {
        return Err(Error::Other(format!(
            "the race line has {n} nodes ({} lap, {} pit lane), and the game hangs loading a line with more \
             than {MAX_NODES} (stock lines have at most 153)",
            line.track_nodes, line.pit_nodes
        )));
    }
    Ok(())
}

fn lerp(a: [f64; 3], b: [f64; 3], f: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * f,
        a[1] + (b[1] - a[1]) * f,
        a[2] + (b[2] - a[2]) * f,
    ]
}

/// `d` metres from `a` towards `b`.
fn along(a: [f64; 3], b: [f64; 3], d: f64) -> [f64; 3] {
    let len = metres(a, b);
    if len < 1e-9 { a } else { lerp(a, b, d / len) }
}

/// The unit direction from `a` to `b` on the ground.
fn heading(a: [f64; 3], b: [f64; 3]) -> [f64; 2] {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-9 {
        [1.0, 0.0]
    } else {
        [dx / len, dy / len]
    }
}

/// The radius in metres of the circle through three points, on the ground.
fn radius(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let ab = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    let bc = ((c[0] - b[0]).powi(2) + (c[1] - b[1]).powi(2)).sqrt();
    let ca = ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt();
    let cross = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
    if cross < 1e-6 {
        f64::INFINITY
    } else {
        ab * bc * ca / (2.0 * cross) / 100.0
    }
}

/// The point of the polyline through `pos[nodes]` (closed when `closed`) nearest `q` on the ground: its node, metres
/// on from it, metres to the side, and metres away.
fn project(pos: &[[f64; 3]], nodes: &[usize], closed: bool, q: [f64; 3]) -> (usize, f64, f64, f64) {
    let segs = if closed {
        nodes.len()
    } else {
        nodes.len().saturating_sub(1)
    };
    let mut best = (f64::INFINITY, nodes[0], 0.0, 0.0);
    for i in 0..segs.max(1) {
        let a = pos[nodes[i]];
        let b = pos[nodes[(i + 1) % nodes.len()]];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let u = if len2 < 1e-9 {
            0.0
        } else {
            (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
        };
        let away = ((q[0] - a[0] - u * dx).powi(2) + (q[1] - a[1] - u * dy).powi(2)).sqrt();
        if away < best.0 {
            let side = if len2 < 1e-9 {
                0.0
            } else {
                (dx * (q[1] - a[1]) - dy * (q[0] - a[0])) / len2.sqrt()
            };
            best = (away, nodes[i], u * metres(a, b), side / 100.0);
        }
    }
    (best.1, best.2, best.3, best.0 / 100.0)
}

/// Where a position is in the level.
fn world(pos: &[[f64; 3]], line: &Line, at: &Position) -> [f64; 3] {
    let k = idx(at.node);
    let (a, b) = (pos[k], pos[line.next(k)]);
    let on = along(a, b, at.distance as f64);
    let [hx, hy] = heading(a, b);
    let off = at.off_line as f64 * 100.0;
    if metres(a, b) < 1e-9 {
        on
    } else {
        [on[0] - hy * off, on[1] + hx * off, on[2]]
    }
}

fn position((node, distance, off_line): (usize, f64, f64)) -> Position {
    Position {
        node: node as i32,
        distance: distance as f32,
        off_line: off_line as f32,
    }
}

/// Points every [`SPACING`] metres along a smooth curve through `ctrl`, leaving the first along `t_in` and reaching
/// the last along `t_out`; the ends themselves left out.
fn curve(ctrl: &[[f64; 3]], t_in: [f64; 2], t_out: [f64; 2]) -> Vec<[f64; 3]> {
    const STEPS: usize = 32;
    let n = ctrl.len();
    let reach = |a: [f64; 3], b: [f64; 3]| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    let before = reach(ctrl[0], ctrl[1]);
    let after = reach(ctrl[n - 2], ctrl[n - 1]);
    let first = [
        ctrl[0][0] - t_in[0] * before,
        ctrl[0][1] - t_in[1] * before,
        ctrl[0][2],
    ];
    let last = [
        ctrl[n - 1][0] + t_out[0] * after,
        ctrl[n - 1][1] + t_out[1] * after,
        ctrl[n - 1][2],
    ];
    let pts: Vec<[f64; 3]> = std::iter::once(first)
        .chain(ctrl.iter().copied())
        .chain(std::iter::once(last))
        .collect();
    let mut dense = vec![ctrl[0]];
    for w in pts.windows(4) {
        for s in 1..=STEPS {
            dense.push(catmull(w[0], w[1], w[2], w[3], s as f64 / STEPS as f64));
        }
    }
    let mut at = vec![0.0];
    for w in dense.windows(2) {
        at.push(at[at.len() - 1] + metres(w[0], w[1]));
    }
    let total = at[at.len() - 1];
    let count = (total / SPACING).round().max(1.0) as usize;
    (1..count)
        .map(|i| {
            let s = total * i as f64 / count as f64;
            let j = at.partition_point(|&x| x <= s).clamp(1, dense.len() - 1);
            let span = at[j] - at[j - 1];
            let f = if span < 1e-9 { 0.0 } else { (s - at[j - 1]) / span };
            lerp(dense[j - 1], dense[j], f)
        })
        .collect()
}

/// A centripetal Catmull-Rom spline from `p1` to `p2`, at `u` of the way.
fn catmull(p0: [f64; 3], p1: [f64; 3], p2: [f64; 3], p3: [f64; 3], u: f64) -> [f64; 3] {
    let knot = |a: [f64; 3], b: [f64; 3]| metres(a, b).sqrt().max(1e-6);
    let t1 = knot(p0, p1);
    let t2 = t1 + knot(p1, p2);
    let t3 = t2 + knot(p2, p3);
    let t = t1 + (t2 - t1) * u;
    let mix = |a: [f64; 3], b: [f64; 3], ta: f64, tb: f64| lerp(a, b, (t - ta) / (tb - ta));
    let a1 = mix(p0, p1, 0.0, t1);
    let a2 = mix(p1, p2, t1, t2);
    let a3 = mix(p2, p3, t2, t3);
    let b1 = mix(a1, a2, 0.0, t2);
    let b2 = mix(a2, a3, t1, t3);
    mix(b1, b2, t1, t2)
}

/// The race line `draft` describes, with its incident totals counted; the properties it doesn't model (the debug and
/// dynamic line settings and the barriers) are `host`'s.
pub fn generate(draft: &Draft, host: &Component) -> Result<Component> {
    let (t, p) = (draft.lap.len(), draft.pit.len());
    if t < 3 || p < 4 {
        return Err(Error::Other(format!(
            "a race line needs at least 3 lap points and 4 pit lane points, not {t} and {p}"
        )));
    }
    for (what, at) in [
        ("pit entrance", draft.pit_entrance),
        ("pit exit", draft.pit_exit),
        ("finish", draft.finish),
        ("start", draft.start),
        ("pit lane start trigger", draft.pit_lane_start_trigger),
    ] {
        if at >= t {
            return Err(Error::Other(format!(
                "the {what} is node {at}, past the lap's {t}"
            )));
        }
    }
    if !(t..t + p).contains(&draft.pit_loop) {
        return Err(Error::Other(format!(
            "the pit loop is node {}, not in the pit lane",
            draft.pit_loop
        )));
    }
    let pos: Vec<[f64; 3]> = draft.lap.iter().chain(&draft.pit).map(|q| q.pos).collect();
    let line = Line::new(&pos, t, p);
    let mut nodes: Vec<Node> = draft
        .lap
        .iter()
        .chain(&draft.pit)
        .map(|q| match q.node {
            Some(n) => Node { pos: q.pos, ..n },
            None => Node {
                pos: q.pos,
                max_speed: FLAT_OUT,
                corner_type: 3,
                ..Node::default()
            },
        })
        .collect();
    let fresh: Vec<bool> = draft.lap.iter().map(|q| q.node.is_none()).collect();
    let starts = corners(&mut nodes, &fresh, &line, &pos, t);
    let corners = number(&mut nodes, &fresh, &starts, draft.finish, t);
    let (edges, last_race) = edges(draft, t);
    previous_edges(&mut nodes, &edges, t, last_race);
    for (k, q) in draft.lap.iter().chain(&draft.pit).enumerate() {
        let Some(was) = q.previous else { continue };
        let n = match k < t {
            true => (k + t - was.back % t) % t,
            false if k >= t + was.back => k - was.back,
            false => continue,
        };
        let at = (0..edges.len())
            .filter(|&i| idx(edges[i].node) == n)
            .nth(was.rank)
            .filter(|&i| {
                edges[i]
                    == Edge {
                        node: edges[i].node,
                        ..was.edge
                    }
            });
        if let Some(i) = at {
            nodes[k].previous_edge = i as i32;
        }
    }

    let lap_nodes: Vec<usize> = (0..t).collect();
    let pit_nodes: Vec<usize> = (t..t + p).collect();
    let on_lap = |m: &Mark| match *m {
        Mark::At(at) => at,
        Mark::Near(q) => {
            let (k, d, off, _) = project(&pos, &lap_nodes, true, q);
            position((k, d, off))
        }
        Mark::Share(f) => position({
            let (k, d) = line.at_arc(line.lap_at[draft.finish] + f * line.lap);
            (k, d, 0.0)
        }),
    };
    let on_pit = |m: &Mark| match *m {
        Mark::At(at) => at,
        Mark::Near(q) => {
            let (k, d, off, _) = project(&pos, &pit_nodes, false, q);
            position((k, d, off))
        }
        Mark::Share(f) => position({
            let (k, d) = line.at_pit_arc(f * line.pit_at[p - 1]);
            (k, d, 0.0)
        }),
    };
    let by_lap = |marks: &[Mark]| marks.iter().map(on_lap).collect::<Vec<Position>>();
    let zones: Vec<(Option<Position>, Position, Position)> = draft
        .marks
        .drs
        .iter()
        .map(|(d, s, e)| (d.as_ref().map(on_lap), on_lap(s), on_lap(e)))
        .collect();
    let marks = &draft.marks;
    let mut incidents: Vec<(i32, [u8; 11])> = draft
        .lap
        .iter()
        .chain(&draft.pit)
        .enumerate()
        .filter_map(|(k, q)| q.incident.map(|f| (k as i32, f)))
        .collect();
    incidents.sort_by_key(|(k, _)| *k);

    let reach = Reach::new(&edges, last_race, &line, t);
    let pit_lane_mapping = mapping(draft, &line, &pos, t, p, &reach);
    let mut c = Component {
        nodes,
        edges,
        last_race_edge: last_race as i32,
        pit_stops: marks.pit_stops.iter().map(on_pit).collect(),
        pit_lane_red_flags: marks.pit_lane_red_flags.iter().map(on_pit).collect(),
        garages: marks.garages.iter().map(on_pit).collect(),
        grid: marks.grid.iter().map(on_lap).collect(),
        drs_detection: zones.iter().filter_map(|z| z.0).collect(),
        drs_start: zones.iter().map(|z| z.1).collect(),
        drs_end: zones.iter().map(|z| z.2).collect(),
        sectors: by_lap(&marks.sectors),
        marshal_sectors: by_lap(&marks.marshal_sectors),
        safety_car: marks.safety_car.iter().map(on_pit).collect(),
        pit_lane_starts: marks.pit_lane_starts.iter().map(on_pit).collect(),
        track_nodes: t as i32,
        pit_nodes: p as i32,
        corners,
        pit_entrance: draft.pit_entrance as i32,
        pit_exit: draft.pit_exit as i32,
        finish: draft.finish as i32,
        pit_loop: draft.pit_loop as i32,
        start: draft.start as i32,
        pit_lane_start_trigger: draft.pit_lane_start_trigger as i32,
        pit_lane_mapping,
        incidents,
        tail: host.tail.clone(),
        tail_properties: host.tail_properties.clone(),
        ..Component::default()
    };
    c.track_incidents = c.count_incidents();
    Ok(c)
}

/// Speeds, braking and corner types for the nodes worked out from the shape: each bend tighter than [`CORNER`] has
/// an apex speed from its radius, and the nodes before it back to the apex before, kept ones too, brake for it.
/// Gives where each new corner's stretch starts.
fn corners(nodes: &mut [Node], fresh: &[bool], line: &Line, pos: &[[f64; 3]], t: usize) -> Vec<bool> {
    let mut starts = vec![false; t];
    if !fresh.iter().any(|f| *f) {
        return starts;
    }
    let point = |s: f64| {
        let (k, d) = line.at_arc(s);
        along(pos[k], pos[(k + 1) % t], d)
    };
    let r: Vec<f64> = (0..t)
        .map(|k| radius(point(line.lap_at[k] - BEND), pos[k], point(line.lap_at[k] + BEND)))
        .collect();
    let back = |k: usize| (k + t - 1) % t;
    let mut apexes: Vec<usize> = (0..t)
        .filter(|&k| fresh[k] && r[k] < CORNER && r[k] <= r[back(k)] && r[k] < r[(k + 1) % t])
        .collect();
    apexes.sort_by(|&a, &b| r[a].total_cmp(&r[b]));
    let mut kept: Vec<usize> = Vec::new();
    for a in apexes {
        if kept
            .iter()
            .all(|&b| line.fwd(a, b).min(line.fwd(b, a)) > BEND * 2.0)
        {
            kept.push(a);
        }
    }
    for k in (0..t).filter(|&k| fresh[k]) {
        nodes[k].corner_type = if r[k] < CORNER * 1.6 { 2 } else { 3 };
    }
    let mut apex = vec![false; t];
    for &a in &kept {
        apex[a] = ((14.0 * r[a].powf(0.6)) as f32) < FLAT_CORNER;
    }
    for a in kept {
        let speed = (14.0 * r[a].powf(0.6)) as f32;
        if speed >= FLAT_CORNER {
            continue;
        }
        let class = match speed {
            s if s < 140.0 => 0,
            s if s < 200.0 => 1,
            _ => 2,
        };
        let mut first = a;
        if nodes[a].node_type != 2 {
            nodes[a].node_type = 0;
        }
        nodes[a].max_speed = nodes[a].max_speed.min(speed);
        nodes[a].corner_type = class;
        let mut k = back(a);
        while k != a && !apex[k] && line.fwd(k, a) <= BRAKING {
            let v = speed * (1.0 + line.fwd(k, a) as f32 / 35.0);
            if v >= FLAT_OUT {
                break;
            }
            nodes[k].max_speed = nodes[k].max_speed.min(v);
            if nodes[k].node_type != 2 {
                nodes[k].node_type = 1;
            }
            if fresh[k] {
                nodes[k].corner_type = class;
            }
            first = k;
            k = back(k);
        }
        let mut k = (a + 1) % t;
        while k != a && fresh[k] && line.fwd(a, k) <= BEND * 2.0 {
            nodes[k].corner_type = class;
            k = (k + 1) % t;
        }
        starts[first] = true;
    }
    starts
}

/// Numbers the corner stretches round the lap, the first after the finish line 1: a kept node starts a stretch
/// where it has another corner number than the kept node before it, and a new corner where its braking starts.
/// Gives how many there are.
fn number(nodes: &mut [Node], fresh: &[bool], new: &[bool], finish: usize, t: usize) -> u8 {
    let start: Vec<bool> = (0..t)
        .map(|k| {
            let j = (k + t - 1) % t;
            new[k] || (!fresh[k] && !fresh[j] && nodes[k].corner_number != nodes[j].corner_number)
        })
        .collect();
    let count = start.iter().filter(|s| **s).count();
    let Some(first) = (1..=t).map(|i| (finish + i) % t).find(|&k| start[k]) else {
        for n in nodes.iter_mut().take(t) {
            n.corner_number = 1;
        }
        return 1;
    };
    let mut c = 0;
    for i in 0..t {
        let k = (first + i) % t;
        if start[k] {
            c += 1;
        }
        nodes[k].corner_number = c.min(u8::MAX as usize) as u8;
    }
    count.min(u8::MAX as usize) as u8
}

/// The edges, from the finish line round the lap and then along the pit lane, and the index of the last lap edge.
fn edges(draft: &Draft, t: usize) -> (Vec<Edge>, usize) {
    let own = |q: &Point, node: usize| -> Vec<Edge> {
        let made = q
            .width
            .filter(|_| q.edges.is_empty())
            .map(|[inside, outside]| Edge {
                inside,
                outside,
                ..Edge::default()
            });
        q.edges
            .iter()
            .copied()
            .chain(made)
            .map(|e| Edge {
                node: node as i32,
                ..e
            })
            .collect()
    };
    let mut lap: Vec<Edge> = draft
        .lap
        .iter()
        .enumerate()
        .flat_map(|(k, q)| own(q, k))
        .collect();
    let order = |n: i32| (idx(n) + t - draft.finish) % t;
    lap.sort_by(|a, b| {
        order(a.node)
            .cmp(&order(b.node))
            .then(a.distance.total_cmp(&b.distance))
    });
    let last_race = lap.len().saturating_sub(1);
    lap.extend(draft.pit.iter().enumerate().flat_map(|(j, q)| own(q, t + j)));
    (lap, last_race)
}

/// Each node's `previous_edge`, as the stock lines have it: on the lap the last edge at the node, or else the last of
/// the node before; in the pit lane between the entry and exit copies the last edge of the node before; the first
/// pit lane edge elsewhere.
pub fn previous_edges(nodes: &mut [Node], edges: &[Edge], t: usize, last_race: usize) {
    let first_pit = last_race + 1;
    let total = nodes.len();
    let last_of = |range: std::ops::Range<usize>, k: usize, at_node: bool| {
        range
            .rev()
            .find(|&i| idx(edges[i].node) == k && (!at_node || edges[i].distance.abs() < 1e-3))
    };
    for (k, node) in nodes.iter_mut().enumerate() {
        node.previous_edge = match k {
            _ if k < t => last_of(0..last_race + 1, k, true)
                .or_else(|| last_of(0..last_race + 1, (k + t - 1) % t, false))
                .unwrap_or(first_pit),
            _ if k > t && k + 2 < total => last_of(first_pit..edges.len(), k - 1, false).unwrap_or(first_pit),
            _ => first_pit,
        } as i32;
    }
}

/// The pit lane mapping: the draft's, and then a point every metre on to [`mapping_end`], each with the lap point
/// beside it. A draft mapping that already reaches the exit copy is the base's own and stays as it is.
fn mapping(
    draft: &Draft,
    line: &Line,
    pos: &[[f64; 3]],
    t: usize,
    p: usize,
    reach: &Reach,
) -> Vec<PitMapping> {
    let mut out = draft.pit_lane_mapping.clone();
    let kept = out.len();
    let (mut s, mut near) = match out.last() {
        Some(m) => (
            line.arc(idx(m.pit_node), m.pit_distance as f64, false) + 1.0,
            Some(line.arc(idx(m.track_node), m.track_distance as f64, false)),
        ),
        None => (line.pit_at[1], None),
    };
    if s - 1.0 + 1e-3 >= line.pit_at[p - 2] {
        return out;
    }
    let end = mapping_end(line, p);
    while s <= end + 1e-6 {
        out.push(pit_point(pos, line, t, p, reach, s, &mut near));
        s += 1.0;
    }
    spread_shortcuts(&mut out, kept, line);
    out
}

/// Where a pit lane runs straight across a loop of the lap, the lap point nearest it jumps from one side of the loop
/// to the other between two entries a metre apart. The stretch of pit lane before such a step takes the lap points
/// between its start and the step at an even pace instead, at most [`SHORTCUT_SLOPE`] metres of lap to the metre
/// where it can. Entries before `kept` are the base's and stay as they are.
fn spread_shortcuts(map: &mut [PitMapping], kept: usize, line: &Line) {
    let arcs: Vec<f64> = map
        .iter()
        .map(|m| line.arc(idx(m.track_node), m.track_distance as f64, false))
        .collect();
    let first = kept.saturating_sub(1);
    for i in first + 1..map.len() {
        let step = (arcs[i] - arcs[i - 1]).rem_euclid(line.lap);
        if step <= SHORTCUT || step > line.lap / 2.0 {
            continue;
        }
        let n = ((step / SHORTCUT_SLOPE).ceil() as usize).min(i - first);
        let from = arcs[i - n];
        let span = (arcs[i] - from).rem_euclid(line.lap);
        for k in 1..n {
            let (node, distance) = line.at_arc(from + span * k as f64 / n as f64);
            map[i - n + k].track_node = node as i32;
            map[i - n + k].track_distance = distance as f32;
        }
    }
}

/// Where a pit lane mapping must run to: a metre past the last pit node, counted in whole metres from the entry
/// copy. The game reads the entry `floor(x)` and the one after it for a car `x` metres past the entry copy, with no
/// bounds check, so a mapping that stops at the exit copy is read past its end by a car finishing the pit lane.
pub(super) fn mapping_end(line: &Line, p: usize) -> f64 {
    line.pit_at[1] + (line.pit_at[p - 1] - line.pit_at[1]).floor() + 1.0
}

/// The pit lane mapping entry `s` metres along the pit lane: the lap point beside it, looked for around `near` (the
/// lap arc of the entry before), and how far to the side the pit lane is. Past the last pit node the point is that
/// node's. A lap point at the end of a segment is the next node's, at 0 m, as the stock lines have it (so the entry
/// copy maps to the pit entrance itself).
pub(super) fn pit_point(
    pos: &[[f64; 3]],
    line: &Line,
    t: usize,
    p: usize,
    reach: &Reach,
    s: f64,
    near: &mut Option<f64>,
) -> PitMapping {
    let last = line.pit_at[p - 1];
    let (pn, pd) = match s > last {
        true => (t + p - 1, s - last),
        false => line.at_pit_arc(s),
    };
    let q = world(pos, line, &position((pn, pd.min(line.seg_len(pn)), 0.0)));
    let lap_nodes: Vec<usize> = (0..t).collect();
    let window: Vec<usize> = match *near {
        Some(at) => lap_nodes
            .iter()
            .copied()
            .filter(|&k| {
                let ahead = (line.lap_at[k] - at).rem_euclid(line.lap);
                ahead < 400.0 || line.lap - ahead < 100.0 + line.lap_len[k]
            })
            .collect(),
        None => lap_nodes.clone(),
    };
    let (tn, td, side, away) = match window.is_empty() {
        true => project(pos, &lap_nodes, true, q),
        false => project_on(pos, &window, t, q),
    };
    let (tn, td) = match td + 1e-6 >= line.seg_len(tn) {
        true => (line.next(tn), 0.0),
        false => (tn, td),
    };
    *near = Some(line.arc(tn, td, false));
    let mut entry = PitMapping {
        pit_node: pn as i32,
        track_node: tn as i32,
        pit_distance: pd as f32,
        track_distance: td as f32,
        off_track: side as f32,
        intersect: 0,
    };
    entry.intersect = reach.closes(line, &entry, away, side);
    entry
}

/// The widths along a line, by metres along the lap and along the pit lane, as (inside, outside), running evenly
/// from one edge to the next.
#[derive(Debug, Default)]
pub(super) struct Reach {
    lap: Vec<(f64, [f64; 2])>,
    pit: Vec<(f64, [f64; 2])>,
}

impl Reach {
    pub(super) fn new(edges: &[Edge], last_race: usize, line: &Line, t: usize) -> Self {
        let mut reach = Self::default();
        for (i, e) in edges.iter().enumerate() {
            let pit = i > last_race;
            if pit != (idx(e.node) >= t) {
                continue;
            }
            let at = line.arc(idx(e.node), e.distance as f64, false);
            let width = [e.inside as f64, e.outside as f64];
            match pit {
                true => reach.pit.push((at, width)),
                false => reach.lap.push((at, width)),
            }
        }
        reach.lap.sort_by(|a, b| a.0.total_cmp(&b.0));
        reach.pit.sort_by(|a, b| a.0.total_cmp(&b.0));
        reach
    }

    /// An entry's `intersect`: whether the pit lane there is still joined to the track, its centre `away` metres
    /// from the racing line being less than the track's width on that `side` and its own width towards the track
    /// together. Gives the stock lines' own flags, so a pit lane behind a wall beside a narrow straight is clear.
    pub(super) fn closes(&self, line: &Line, m: &PitMapping, away: f64, side: f64) -> u8 {
        let (track, pit) = match side >= 0.0 {
            true => (0, 1),
            false => (1, 0),
        };
        let along = line.arc(idx(m.track_node), m.track_distance as f64, false);
        let lane = line.arc(idx(m.pit_node), m.pit_distance as f64, false);
        let reach = edge_width(&self.lap, along, Some(line.lap), track, 6.0)
            + edge_width(&self.pit, lane, None, pit, 2.0);
        (away < reach) as u8
    }
}

/// The width on `side` at `s` metres, between the edges either side of it: round the lap when `lap` gives its
/// length, else held past the first and last edge; `usual` where there are no edges.
fn edge_width(rows: &[(f64, [f64; 2])], s: f64, lap: Option<f64>, side: usize, usual: f64) -> f64 {
    let (Some(&first), Some(&last)) = (rows.first(), rows.last()) else {
        return usual;
    };
    let i = rows.partition_point(|r| r.0 <= s);
    let before = match i.checked_sub(1) {
        Some(k) => rows[k],
        None => (last.0 - lap.unwrap_or(0.0), last.1),
    };
    let after = match rows.get(i) {
        Some(&r) => r,
        None => (first.0 + lap.unwrap_or(0.0), first.1),
    };
    if lap.is_none() && (i == 0 || i == rows.len()) {
        return if i == 0 { first.1[side] } else { last.1[side] };
    }
    let u = ((s - before.0) / (after.0 - before.0).max(1e-9)).clamp(0.0, 1.0);
    before.1[side] + (after.1[side] - before.1[side]) * u
}

/// [`project`] onto the lap segments starting at `nodes`.
fn project_on(pos: &[[f64; 3]], nodes: &[usize], t: usize, q: [f64; 3]) -> (usize, f64, f64, f64) {
    nodes
        .iter()
        .map(|&k| project(pos, &[k, (k + 1) % t], false, q))
        .min_by(|a, b| a.3.total_cmp(&b.3))
        .unwrap_or((0, 0.0, 0.0, f64::INFINITY))
}

/// Where a cut leaves or joins the lap: its arc, and the node it is at or the segment it is on and how far along.
#[derive(Debug, Clone, Copy)]
struct End {
    arc: f64,
    node: usize,
    on: Option<f64>,
}

fn end_on(line: &Line, pos: &[[f64; 3]], nodes: &[usize], closed: bool, q: [f64; 2]) -> End {
    let (k, d, _, _) = project(pos, nodes, closed, [q[0], q[1], 0.0]);
    let len = line.seg_len(k);
    if d < SNAP {
        End {
            arc: line.arc(k, 0.0, false),
            node: k,
            on: None,
        }
    } else if len - d < SNAP {
        let n = line.next(k);
        End {
            arc: line.arc(k, len, false),
            node: n,
            on: None,
        }
    } else {
        End {
            arc: line.arc(k, d, false),
            node: k,
            on: Some(d),
        }
    }
}

/// The base track's width at `d` metres on from lap node `k`, the same either side, from its edges there.
fn width_at(by_node: &BTreeMap<usize, Vec<Edge>>, k: usize, d: f64, t: usize) -> [f32; 2] {
    let mut j = k;
    for _ in 0..t {
        if let Some(e) = by_node
            .get(&j)
            .and_then(|es| es.iter().rev().find(|e| j != k || e.distance as f64 <= d))
        {
            let w = (e.inside + e.outside) / 2.0;
            return [w, w];
        }
        j = (j + t - 1) % t;
    }
    [6.0, 6.0]
}

/// A draft of `base`'s line with `spec`'s stretches cut out and its links run instead. What the cuts keep keeps the
/// base's nodes, edges and marks; marks on a stretch cut out move by their share of the lap (sectors), as far
/// before their zone (DRS detection), or are left out (marshal sectors, DRS zones).
pub fn splice(base: &Component, spec: &Splice) -> Result<Draft> {
    let (t, p) = (base.track_nodes as usize, base.pit_nodes as usize);
    if base.nodes.len() != t + p || t < 3 || p < 4 {
        return Err(Error::Other("the base line's node counts don't add up".into()));
    }
    let pos: Vec<[f64; 3]> = base.nodes.iter().map(|n| n.pos).collect();
    let line = Line::new(&pos, t, p);
    let lap_nodes: Vec<usize> = (0..t).collect();
    let mut by_node: BTreeMap<usize, Vec<Edge>> = BTreeMap::new();
    for e in &base.edges {
        by_node.entry(idx(e.node)).or_default().push(*e);
    }
    let incident: BTreeMap<usize, [u8; 11]> = base.incidents.iter().map(|(k, f)| (idx(*k), *f)).collect();

    let ends: Vec<(End, End)> = spec
        .cuts
        .iter()
        .map(|c| {
            (
                end_on(&line, &pos, &lap_nodes, true, c.from),
                end_on(&line, &pos, &lap_nodes, true, c.to),
            )
        })
        .collect();
    let fwd = |a: f64, b: f64| (b - a).rem_euclid(line.lap);
    let mut removed = vec![false; t];
    for (i, (from, to)) in ends.iter().enumerate() {
        let span = fwd(from.arc, to.arc);
        if span < SNAP || span > line.lap - SNAP {
            return Err(Error::Other(format!(
                "cut {} leaves and joins the lap at the same place",
                i + 1
            )));
        }
        for (k, gone) in removed.iter_mut().enumerate() {
            let x = fwd(from.arc, line.lap_at[k]);
            if x > 1e-6 && x < span - 1e-6 {
                if *gone {
                    return Err(Error::Other(format!("cut {} overlaps another", i + 1)));
                }
                *gone = true;
            }
        }
    }
    for (i, (from, to)) in ends.iter().enumerate() {
        if removed[from.node] || (to.on.is_none() && removed[to.node]) {
            return Err(Error::Other(format!("cut {} overlaps another", i + 1)));
        }
    }
    for (what, k) in [
        ("finish line", base.finish),
        ("start line", base.start),
        ("pit entrance", base.pit_entrance),
    ] {
        if removed[idx(k)] {
            return Err(Error::Other(format!(
                "the {what} (node {k}) is on a stretch cut out"
            )));
        }
    }
    if removed[idx(base.pit_exit)] && spec.pit_exit.is_none() {
        return Err(Error::Other(format!(
            "the pit exit (node {}) is on a stretch cut out; give the layout a pit_exit link",
            base.pit_exit
        )));
    }

    let mut leaves = vec![None; t];
    for (from, _) in &ends {
        leaves[from.node] = Some(from.on.unwrap_or(0.0));
    }
    let kept_edges = |k: usize, limit: Option<f64>| -> Vec<Edge> {
        by_node
            .get(&k)
            .map(|es| {
                es.iter()
                    .filter(|e| limit.is_none_or(|l| e.distance.abs() < 1e-3 || (e.distance as f64) < l))
                    .copied()
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut lap: Vec<Point> = Vec::new();
    let mut new_of = vec![None; t];
    let mut joins: Vec<(usize, f64, usize)> = Vec::new();
    let mut joined: Vec<(Option<usize>, usize)> = Vec::new();
    for k in 0..t {
        if !removed[k] {
            new_of[k] = Some(lap.len());
            lap.push(Point {
                pos: pos[k],
                node: Some(base.nodes[k]),
                edges: kept_edges(k, leaves[k]),
                width: None,
                incident: incident.get(&k).copied(),
                previous: Previous::of(base, k),
            });
        }
        for (c, (from, to)) in spec.cuts.iter().zip(&ends) {
            if from.node != k {
                continue;
            }
            let next = (k + 1) % t;
            let (start, t_in) = match from.on {
                Some(d) => {
                    let at = along(pos[k], pos[next], d);
                    lap.push(Point {
                        pos: at,
                        width: Some(width_at(&by_node, k, d, t)),
                        ..Point::default()
                    });
                    (at, heading(pos[k], pos[next]))
                }
                None => (pos[k], heading(pos[(k + t - 1) % t], pos[k])),
            };
            let tn = (to.node + 1) % t;
            let (finish, t_out) = match to.on {
                Some(d) => (along(pos[to.node], pos[tn], d), heading(pos[to.node], pos[tn])),
                None => (pos[to.node], heading(pos[to.node], pos[tn])),
            };
            let width = width_at(&by_node, k, from.on.unwrap_or(0.0), t);
            let mut ctrl = vec![start];
            for (i, v) in c.via.iter().enumerate() {
                let f = (i + 1) as f64 / (c.via.len() + 1) as f64;
                ctrl.push([v[0], v[1], start[2] + (finish[2] - start[2]) * f]);
            }
            ctrl.push(finish);
            for q in curve(&ctrl, t_in, t_out) {
                lap.push(Point {
                    pos: q,
                    width: Some(width),
                    ..Point::default()
                });
            }
            if let Some(d) = to.on {
                let mut edges = vec![Edge {
                    inside: width[0],
                    outside: width[1],
                    ..Edge::default()
                }];
                edges.extend(
                    by_node
                        .get(&to.node)
                        .into_iter()
                        .flatten()
                        .filter(|e| e.distance as f64 > d)
                        .map(|e| Edge {
                            distance: e.distance - d as f32,
                            ..*e
                        }),
                );
                joins.push((to.node, d, lap.len()));
                joined.push((Some(lap.len()), to.node));
                lap.push(Point {
                    pos: finish,
                    edges,
                    ..Point::default()
                });
            } else {
                joined.push((None, to.node));
            }
        }
    }
    let settle: Vec<usize> = joined
        .iter()
        .filter_map(|&(at, node)| at.or(new_of[node]))
        .collect();
    let nt = lap.len();
    let new_pos: Vec<[f64; 3]> = lap.iter().map(|q| q.pos).collect();
    let mut at = vec![0.0];
    for k in 0..nt {
        at.push(at[k] + metres(new_pos[k], new_pos[(k + 1) % nt]));
    }
    for &j in &settle {
        let mut k = j;
        while (at[k] - at[j]).rem_euclid(at[nt]) <= SETTLE {
            lap[k].node = None;
            k = (k + 1) % nt;
            if k == j {
                break;
            }
        }
    }

    let lap_pos = |q: &Position| -> Option<Position> {
        let (k, d) = (idx(q.node), q.distance as f64);
        if k >= t {
            return None;
        }
        if let Some(i) = new_of[k] {
            if leaves[k].is_some_and(|l| d > l + 1e-6) {
                return None;
            }
            return Some(Position { node: i as i32, ..*q });
        }
        joins
            .iter()
            .find(|(n, from, _)| *n == k && d >= *from)
            .map(|&(_, from, i)| Position {
                node: i as i32,
                distance: (d - from) as f32,
                off_line: q.off_line,
            })
    };
    let base_share = |q: &Position| {
        (line.arc(idx(q.node), q.distance as f64, false) - line.lap_at[idx(base.finish)]).rem_euclid(line.lap)
            / line.lap
    };

    let pit_inner: Vec<usize> = (t + 1..t + p - 1).collect();
    let exit_cut = spec
        .pit_exit
        .as_ref()
        .map(|c| (c, end_on(&line, &pos, &pit_inner, false, c.from)));
    let (pit_keep, pit_leaves) = match &exit_cut {
        Some((_, from)) => (from.node - t, Some(from.on.unwrap_or(0.0))),
        None => (p - 1, None),
    };
    let mut pit: Vec<Point> = (0..=pit_keep)
        .map(|j| Point {
            pos: pos[t + j],
            node: Some(base.nodes[t + j]),
            edges: kept_edges(t + j, if j == pit_keep { pit_leaves } else { None }),
            width: None,
            incident: incident.get(&(t + j)).copied(),
            previous: Previous::of(base, t + j),
        })
        .collect();
    let pit_exit = match &exit_cut {
        None => new_of[idx(base.pit_exit)]
            .ok_or_else(|| Error::Other("the pit exit is on a stretch cut out".into()))?,
        Some((c, from)) => {
            let k = from.node;
            let width = pit
                .iter()
                .rev()
                .find_map(|q| q.edges.last())
                .map(|e| [e.inside, e.outside])
                .unwrap_or([2.0, 2.0]);
            let (start, t_in) = match from.on {
                Some(d) => {
                    let q = along(pos[k], pos[k + 1], d);
                    pit.push(Point {
                        pos: q,
                        width: Some(width),
                        ..Point::default()
                    });
                    (q, heading(pos[k], pos[k + 1]))
                }
                None => (pos[k], heading(pos[k - 1], pos[k])),
            };
            let lap_all: Vec<usize> = (0..nt).collect();
            let (e, _, _, _) = project(&new_pos, &lap_all, true, [c.to[0], c.to[1], 0.0]);
            let e = if metres(new_pos[e], [c.to[0], c.to[1], new_pos[e][2]])
                > metres(
                    new_pos[(e + 1) % nt],
                    [c.to[0], c.to[1], new_pos[(e + 1) % nt][2]],
                ) {
                (e + 1) % nt
            } else {
                e
            };
            let finish = new_pos[e];
            let mut ctrl = vec![start];
            for (i, v) in c.via.iter().enumerate() {
                let f = (i + 1) as f64 / (c.via.len() + 1) as f64;
                ctrl.push([v[0], v[1], start[2] + (finish[2] - start[2]) * f]);
            }
            ctrl.push(finish);
            for q in curve(&ctrl, t_in, heading(new_pos[e], new_pos[(e + 1) % nt])) {
                pit.push(Point {
                    pos: q,
                    width: Some(width),
                    ..Point::default()
                });
            }
            for n in [e, (e + 1) % nt] {
                pit.push(Point {
                    pos: new_pos[n],
                    node: lap[n].node.map(|node| Node {
                        corner_number: 0,
                        node_type: 0,
                        ..node
                    }),
                    ..Point::default()
                });
            }
            e
        }
    };
    let pit_pos = |q: &Position| -> Option<Position> {
        let k = idx(q.node);
        if k < t || k > t + pit_keep {
            return None;
        }
        if k == t + pit_keep && pit_leaves.is_some_and(|l| q.distance as f64 > l + 1e-6) {
            return None;
        }
        Some(Position {
            node: (nt + k - t) as i32,
            ..*q
        })
    };

    let mut pit_lane_mapping = Vec::new();
    let mut beside = Vec::new();
    let new_lap: Vec<usize> = (0..nt).collect();
    for m in &base.pit_lane_mapping {
        let Some(pit_at) = pit_pos(&position((idx(m.pit_node), m.pit_distance as f64, 0.0))) else {
            break;
        };
        let track = position((idx(m.track_node), m.track_distance as f64, 0.0));
        let entry = match lap_pos(&track) {
            Some(tr) => PitMapping {
                pit_node: pit_at.node,
                track_node: tr.node,
                pit_distance: pit_at.distance,
                track_distance: tr.distance,
                ..*m
            },
            None => {
                let q = world(
                    &pos,
                    &line,
                    &position((idx(m.pit_node), m.pit_distance as f64, 0.0)),
                );
                let (k, d, side, away) = project(&new_pos, &new_lap, true, q);
                beside.push((pit_lane_mapping.len(), away, side));
                PitMapping {
                    pit_node: pit_at.node,
                    track_node: k as i32,
                    pit_distance: pit_at.distance,
                    track_distance: d as f32,
                    off_track: away as f32,
                    intersect: 0,
                }
            }
        };
        pit_lane_mapping.push(entry);
    }

    let kept = |what: &str, k: i32| {
        new_of[idx(k)].ok_or_else(|| Error::Other(format!("the {what} (node {k}) is on a stretch cut out")))
    };
    let lap_marks = |ps: &[Position]| ps.iter().filter_map(lap_pos).map(Mark::At).collect::<Vec<_>>();
    let pit_marks = |ps: &[Position]| ps.iter().filter_map(pit_pos).map(Mark::At).collect::<Vec<_>>();
    let grid = base
        .grid
        .iter()
        .map(|q| {
            lap_pos(q)
                .map(Mark::At)
                .ok_or_else(|| Error::Other("the grid is on a stretch cut out".into()))
        })
        .collect::<Result<Vec<_>>>()?;
    let sectors = base
        .sectors
        .iter()
        .map(|q| lap_pos(q).map_or_else(|| Mark::Share(base_share(q)), Mark::At))
        .collect();
    let drs = base
        .drs_start
        .iter()
        .zip(&base.drs_end)
        .enumerate()
        .filter_map(|(i, (start, end))| {
            let (s, e) = (lap_pos(start)?, lap_pos(end)?);
            let detection = base.drs_detection.get(i).map(|d| {
                lap_pos(d).unwrap_or_else(|| {
                    let gap = (line.arc(idx(start.node), start.distance as f64, false)
                        - line.arc(idx(d.node), d.distance as f64, false))
                    .rem_euclid(line.lap);
                    let arc = (at[idx(s.node)] + s.distance as f64 - gap).rem_euclid(at[nt]);
                    let k = at.partition_point(|&x| x <= arc).saturating_sub(1).min(nt - 1);
                    Position {
                        node: k as i32,
                        distance: (arc - at[k]) as f32,
                        off_line: d.off_line,
                    }
                })
            });
            Some((detection.map(Mark::At), Mark::At(s), Mark::At(e)))
        })
        .collect();
    let pit_loop = idx(base.pit_loop);
    if pit_loop < t || pit_loop > t + pit_keep {
        return Err(Error::Other(format!(
            "the pit loop (node {pit_loop}) is on a stretch cut out"
        )));
    }
    let trigger = (0..t)
        .map(|i| (idx(base.pit_lane_start_trigger) + i) % t)
        .find_map(|k| new_of[k])
        .unwrap_or(0);

    let mut draft = Draft {
        lap,
        pit,
        pit_entrance: kept("pit entrance", base.pit_entrance)?,
        pit_exit,
        finish: kept("finish line", base.finish)?,
        start: kept("start line", base.start)?,
        pit_loop: nt + pit_loop - t,
        pit_lane_start_trigger: trigger,
        marks: Marks {
            grid,
            sectors,
            marshal_sectors: lap_marks(&base.marshal_sectors),
            drs,
            garages: pit_marks(&base.garages),
            pit_stops: pit_marks(&base.pit_stops),
            pit_lane_red_flags: pit_marks(&base.pit_lane_red_flags),
            safety_car: pit_marks(&base.safety_car),
            pit_lane_starts: pit_marks(&base.pit_lane_starts),
        },
        pit_lane_mapping,
    };
    if !beside.is_empty() {
        let (edges, last_race) = edges(&draft, nt);
        let pos: Vec<[f64; 3]> = draft.lap.iter().chain(&draft.pit).map(|q| q.pos).collect();
        let line = Line::new(&pos, nt, draft.pit.len());
        let reach = Reach::new(&edges, last_race, &line, nt);
        for (i, away, side) in beside {
            let m = &mut draft.pit_lane_mapping[i];
            m.intersect = reach.closes(&line, m, away, side);
        }
    }
    Ok(draft)
}

/// The middle value of `xs`, or `None` for none.
fn median(mut xs: Vec<f32>) -> Option<f32> {
    xs.sort_by(|a, b| a.total_cmp(b));
    xs.get(xs.len() / 2).copied()
}

/// A lap point of an AI line before it is thinned.
#[derive(Debug, Clone, Copy)]
struct Dense {
    pos: [f64; 3],
    width: [f32; 2],
    runoff: [f32; 2],
    offset: Option<f32>,
    kerb: Option<u8>,
}

/// Speeds, braking, corner types and corner numbers for a lap through `pos` worked out on every point, so that a
/// bend is measured on its own shape and not on the corner a thinned node makes; and where each corner's stretch
/// starts.
fn shape(pos: &[[f64; 3]], finish: usize) -> (Vec<Node>, Vec<bool>) {
    let t = pos.len();
    let all: Vec<[f64; 3]> = pos.iter().copied().chain(std::iter::once(pos[0])).collect();
    let line = Line::new(&all, t, 1);
    let mut nodes: Vec<Node> = pos
        .iter()
        .map(|&q| Node {
            pos: q,
            max_speed: FLAT_OUT,
            corner_type: 3,
            ..Node::default()
        })
        .collect();
    let fresh = vec![true; t];
    let starts = corners(&mut nodes, &fresh, &line, pos, t);
    number(&mut nodes, &fresh, &starts, finish, t);
    (nodes, starts)
}

/// Numbers the points of the lap through `pos` by the real circuit's `turns` in place of the corners worked out
/// from its shape. Each turn's stretch starts at the first worked out corner start (`starts`) between halfway from
/// the turn before and its apex; without one, [`BRAKING`] before its apex, or halfway if that is nearer. A stretch
/// runs to the next turn's, and the last turn's runs on over the finish line to the first's. The stretches are
/// numbered 1 on from the finish line, as a race line's corners are; [`from_ai`] turns them round to the circuit's
/// numbers when its first turn is not turn 1. Gives the point each turn's stretch starts at.
fn number_turns(
    nodes: &mut [Node],
    starts: &[bool],
    pos: &[[f64; 3]],
    finish: usize,
    turns: &[Turn],
) -> Result<Vec<usize>> {
    let t = pos.len();
    let mut lap_at = vec![0.0];
    for k in 0..t {
        lap_at.push(lap_at[k] + metres(pos[k], pos[(k + 1) % t]));
    }
    let lap = lap_at[t];
    let from_finish = |k: usize| (lap_at[k] - lap_at[finish]).rem_euclid(lap);
    if turns.len() > u8::MAX as usize {
        return Err(Error::Other(format!(
            "the AI line has {} corners, and a race line numbers at most {}",
            turns.len(),
            u8::MAX
        )));
    }
    let first = turns.first().map_or(1, |turn| (turn.turn as usize).max(1));
    for (i, turn) in turns.iter().enumerate() {
        if turn.turn as usize != (first - 1 + i) % turns.len() + 1 {
            return Err(Error::Other(format!(
                "the AI line's corners are turns 1 to {n} in lap order from the finish line, starting at any of them \
                 and running on from turn {n} to turn 1, and corner {} is turn {}",
                i + 1,
                turn.turn,
                n = turns.len()
            )));
        }
        if !(turn.at > 0.0 && turn.at < lap) {
            return Err(Error::Other(format!(
                "turn {} is {} m from the finish line, off the {lap:.0} m lap",
                turn.turn, turn.at
            )));
        }
        if i > 0 && turn.at <= turns[i - 1].at {
            return Err(Error::Other(format!(
                "turn {} at {} m comes before turn {} at {} m",
                turn.turn,
                turn.at,
                turns[i - 1].turn,
                turns[i - 1].at
            )));
        }
    }
    let order: Vec<usize> = (1..t).map(|i| (finish + i) % t).collect();
    let mut first: Vec<usize> = Vec::with_capacity(turns.len());
    for (i, turn) in turns.iter().enumerate() {
        let before = match i {
            0 => turns[turns.len() - 1].at - lap,
            _ => turns[i - 1].at,
        };
        let half = (before + turn.at) / 2.0;
        let floor = first.last().map_or(0.0, |&k| from_finish(k));
        let after = |k: usize, from: f64| from_finish(k) > floor && from_finish(k) >= from;
        let at = order
            .iter()
            .copied()
            .find(|&k| starts[k] && after(k, half) && from_finish(k) <= turn.at)
            .or_else(|| {
                order
                    .iter()
                    .copied()
                    .find(|&k| after(k, (turn.at - BRAKING).max(half)))
            })
            .ok_or_else(|| {
                Error::Other(format!(
                    "turn {} at {} m has no lap point of its own before the finish line",
                    turn.turn, turn.at
                ))
            })?;
        first.push(at);
    }
    for (i, &at) in first.iter().enumerate() {
        let end = first.get(i + 1).copied().unwrap_or(first[0]);
        let mut k = at;
        loop {
            nodes[k].corner_number = (i + 1) as u8;
            k = (k + 1) % t;
            if k == end {
                break;
            }
        }
    }
    Ok(first)
}

/// The race line of another game's AI line, on the host track whose line is `host`: widths, marks left out, the pit
/// limiter, and the dynamic line offsets and high risk kerbs the AI line doesn't carry take after the host's (the
/// offsets kept inside the track's narrower side), or with `from_shape` are worked out from the line's own shape.
/// Runoff the line doesn't carry is the stock tracks' usual, and the host's barriers are left out, since they stand
/// where the host's roads run. Corner speeds and braking are worked out on every point of the AI line; a line with
/// more nodes than [`THIN_TO`] is then thinned to about that (by [`thin`] when its file asks for it), keeping the
/// start, finish, pit ends, apexes and braking starts, and each kept lap node takes the slowest speed, the widths and runoff of the points from it to the next
/// kept one, and, where it is flat out and not just past an apex, a bend's or a straight's type by the radius most of
/// that stretch has.
pub fn from_ai(ai: &AiLine, host: &Component) -> Result<Component> {
    if ai.lap.len() < 3 || ai.pit.len() < 2 {
        return Err(Error::Other(
            "an AI line needs at least 3 lap points and 2 pit lane points".into(),
        ));
    }
    for (what, n) in [
        ("offsets", ai.offsets.len()),
        ("kerbs", ai.kerbs.len()),
        ("runoffs", ai.runoff.len()),
    ] {
        if n != 0 && n != ai.lap.len() {
            return Err(Error::Other(format!(
                "the AI line has {n} {what} for {} lap points",
                ai.lap.len()
            )));
        }
    }
    let (ht, hp) = (host.track_nodes as usize, host.pit_nodes as usize);
    let host_pos: Vec<[f64; 3]> = host.nodes.iter().map(|n| n.pos).collect();
    let host_line = Line::new(&host_pos, ht, hp);
    let lap_edges = &host.edges[..(host.last_race_edge.max(0) as usize + 1).min(host.edges.len())];
    let pit_edges = &host.edges[lap_edges.len()..];
    let usual = |es: &[Edge], fallback: [f32; 2]| match (
        median(es.iter().map(|e| e.inside).collect()),
        median(es.iter().map(|e| e.outside).collect()),
    ) {
        (Some(i), Some(o)) => [i, o],
        _ => fallback,
    };
    let lap_width = usual(lap_edges, [6.0, 6.0]);
    let pit_width = usual(pit_edges, [2.0, 2.0]);

    let mut pts: Vec<Dense> = ai
        .lap
        .iter()
        .enumerate()
        .map(|(i, &q)| Dense {
            pos: q,
            width: ai.widths.get(i).copied().unwrap_or(lap_width),
            runoff: ai
                .runoff
                .get(i)
                .map_or(RUNOFF, |r| r.map(|v| v.clamp(0.0, MAX_RUNOFF))),
            offset: ai.offsets.get(i).copied(),
            kerb: ai.kerbs.get(i).copied(),
        })
        .collect();
    let insert = |pts: &mut Vec<Dense>, q: [f64; 3]| -> usize {
        let pos: Vec<[f64; 3]> = pts.iter().map(|x| x.pos).collect();
        let all: Vec<usize> = (0..pos.len()).collect();
        let (k, d, _, _) = project(&pos, &all, true, q);
        let next = (k + 1) % pos.len();
        let len = metres(pos[k], pos[next]);
        if d < SNAP {
            k
        } else if len - d < SNAP {
            next
        } else {
            let at = Dense {
                pos: along(pos[k], pos[next], d),
                ..pts[k]
            };
            pts.insert(k + 1, at);
            k + 1
        }
    };
    let at = insert(&mut pts, ai.start);
    let start_q = pts[at].pos;
    let at = insert(&mut pts, ai.finish.unwrap_or(ai.start));
    let finish_q = pts[at].pos;
    let dense: Vec<[f64; 3]> = pts.iter().map(|x| x.pos).collect();
    let dt = dense.len();
    let near = |pos: &[[f64; 3]], q: [f64; 3]| {
        (0..pos.len())
            .min_by(|&a, &b| metres(pos[a], q).total_cmp(&metres(pos[b], q)))
            .unwrap_or(0)
    };
    let ends = [
        near(&dense, start_q),
        near(&dense, finish_q),
        near(&dense, ai.pit[0]),
        near(&dense, ai.pit[ai.pit.len() - 1]),
    ];
    if ends[2] == ends[3] {
        return Err(Error::Other(
            "the pit lane leaves and joins the lap at the same node".into(),
        ));
    }
    let (mut shaped, mut starts) = shape(&dense, ends[1]);
    if !ai.corners.is_empty() {
        for k in number_turns(&mut shaped, &starts, &dense, ends[1], &ai.corners)? {
            starts[k] = true;
        }
    }
    let bend = bends(&dense);
    if ai.from_shape {
        from_shape(&mut pts, &shaped, &bend);
    }
    let mut anchors = ends.to_vec();
    anchors.extend(
        (0..dt).filter(|&k| starts[k] || (shaped[k].max_speed < FLAT_OUT && shaped[k].node_type == 0)),
    );
    let mut stops: Vec<usize> = ai.pit_stops.iter().map(|&q| near(&ai.pit, q)).collect();
    let mut lane_at = vec![0.0];
    for w in ai.pit.windows(2) {
        lane_at.push(lane_at[lane_at.len() - 1] + metres(w[0], w[1]));
    }
    let lane_points: Vec<usize> = (0..ai.pit.len()).collect();
    let (zone_lo, zone_hi) = match ai
        .pit_stops
        .iter()
        .map(|&q| {
            let (k, d, _, _) = project(&ai.pit, &lane_points, false, q);
            lane_at[k] + d
        })
        .fold(None, |r: Option<(f64, f64)>, s| {
            Some(r.map_or((s, s), |(a, b)| (a.min(s), b.max(s))))
        }) {
        Some((a, b)) => (a - 37.0, b + 37.0),
        None => (lane_at[ai.pit.len() - 1] * 0.3, lane_at[ai.pit.len() - 1] * 0.7),
    };
    stops.extend(lane_points.iter().copied().find(|&j| lane_at[j] >= zone_lo));
    stops.extend(lane_points.iter().copied().rev().find(|&j| lane_at[j] <= zone_hi));
    let by_curve = ai.thinning == Some(THINNING) && std::env::var_os(OLD_THINNING_ENV).is_none();
    let (kept, lane) = match dt + ai.pit.len() + 2 > THIN_TO {
        true if by_curve => thin::thin(
            &thin::Whole {
                lap: &dense,
                widths: pts.iter().map(|x| x.width.map(f64::from)).collect(),
                anchors: &anchors,
                pit: &ai.pit,
                stops: &stops,
                entrance: ends[2],
                exit: ends[3],
            },
            THIN_BY_CURVE,
        ),
        false => (
            (0..dt).collect::<Vec<usize>>(),
            (0..ai.pit.len()).collect::<Vec<usize>>(),
        ),
        true => {
            let mut tol = THIN_TOLERANCE;
            loop {
                let kept = simplify(&dense, &anchors, true, tol, THIN_GAP);
                let lane = simplify(&ai.pit, &stops, false, tol, THIN_PIT_GAP);
                if kept.len() + lane.len() + 2 <= THIN_TO || tol > 40.0 {
                    break (kept, lane);
                }
                tol *= 1.5;
            }
        }
    };
    let mut dense_at = vec![0.0];
    for j in 0..dt {
        dense_at.push(dense_at[j] + metres(dense[j], dense[(j + 1) % dt]));
    }
    let unwrapped = |j: usize| match j < dt {
        true => dense_at[j],
        false => dense_at[dt] + dense_at[j - dt],
    };
    let share = |j: usize| (dense_at[j % dt] - dense_at[ends[1]]).rem_euclid(dense_at[dt]) / dense_at[dt];
    let host_finish = host_line.lap_at[idx(host.finish)];
    let host_share = |k: usize| (host_line.lap_at[k] - host_finish).rem_euclid(host_line.lap) / host_line.lap;
    let host_offset = |f: f64| {
        let (k, d) = host_line.at_arc(host_finish + f * host_line.lap);
        let u = (d / host_line.lap_len[k].max(1e-6)).clamp(0.0, 1.0) as f32;
        let (a, b) = (
            host.nodes[k].dynamic_line_offset,
            host.nodes[(k + 1) % ht].dynamic_line_offset,
        );
        a + (b - a) * u
    };
    let host_kerbs: Vec<(f64, u8)> = (0..ht)
        .filter(|&k| host.nodes[k].high_risk_kerb != 0)
        .map(|k| (host_share(k), host.nodes[k].high_risk_kerb))
        .collect();
    let lap: Vec<Point> = kept
        .iter()
        .enumerate()
        .map(|(i, &k)| {
            let end = kept.get(i + 1).copied().unwrap_or(kept[0] + dt);
            let mut node = shaped[k];
            for j in k..end {
                node.max_speed = node.max_speed.min(shaped[j % dt].max_speed);
            }
            if node.corner_type >= 2 && node.max_speed >= FLAT_OUT {
                let bent: f64 = (k..end)
                    .filter(|&j| bend[j % dt] < STRAIGHT_RADIUS)
                    .map(|j| unwrapped(j + 1) - unwrapped(j))
                    .sum();
                node.corner_type = if bent * 2.0 > unwrapped(end) - unwrapped(k) {
                    2
                } else {
                    3
                };
            }
            let scale = metres(dense[k], dense[end % dt]) / (unwrapped(end) - unwrapped(k)).max(1e-6);
            let (lo, hi) = (share(k), share(end));
            let narrower = (pts[k].width[0].min(pts[k].width[1]) - OFFSET_MARGIN).max(0.0);
            node.dynamic_line_offset = pts[k]
                .offset
                .unwrap_or_else(|| host_offset(lo))
                .clamp(-narrower, narrower);
            node.high_risk_kerb = match ai.kerbs.is_empty() && !ai.from_shape {
                false => (k..end).filter_map(|j| pts[j % dt].kerb).max().unwrap_or(0),
                true => host_kerbs
                    .iter()
                    .filter(|&&(f, _)| match lo <= hi {
                        true => f >= lo && f < hi,
                        false => f >= lo || f < hi,
                    })
                    .map(|&(_, v)| v)
                    .max()
                    .unwrap_or(0),
            };
            Point {
                pos: dense[k],
                node: Some(node),
                edges: (k..end)
                    .map(|j| Edge {
                        inside: pts[j % dt].width[0],
                        outside: pts[j % dt].width[1],
                        inside_offset: pts[j % dt].runoff[0],
                        outside_offset: pts[j % dt].runoff[1],
                        distance: ((unwrapped(j) - unwrapped(k)) * scale) as f32,
                        ..Edge::default()
                    })
                    .collect(),
                ..Point::default()
            }
        })
        .collect();
    let pos: Vec<[f64; 3]> = lap.iter().map(|q| q.pos).collect();
    let t = pos.len();
    let kept_at = |d: usize| kept.iter().position(|&k| k == d).unwrap_or(0);
    let [start, finish, entrance, exit] = ends.map(kept_at);
    let mut pit: Vec<Point> = vec![
        Point {
            pos: pos[(entrance + t - 1) % t],
            ..Point::default()
        },
        Point {
            pos: pos[entrance],
            width: Some(pts[ends[2]].width),
            ..Point::default()
        },
    ];
    pit.extend(lane[1..lane.len() - 1].iter().map(|&j| Point {
        pos: ai.pit[j],
        width: Some(pit_width),
        ..Point::default()
    }));
    pit.push(Point {
        pos: pos[exit],
        ..Point::default()
    });
    pit.push(Point {
        pos: pos[(exit + 1) % t],
        ..Point::default()
    });
    let p = pit.len();

    let all_pos: Vec<[f64; 3]> = lap.iter().chain(&pit).map(|q| q.pos).collect();
    let line = Line::new(&all_pos, t, p);
    let pit_len = line.pit_at[p - 1];
    let pit_nodes: Vec<usize> = (t..t + p).collect();
    let pit_arc = |q: [f64; 3]| {
        let (k, d, _, _) = project(&all_pos, &pit_nodes, false, q);
        line.arc(k, d, false) - line.pit_at[0]
    };
    let (lo, hi) = match ai
        .pit_stops
        .iter()
        .map(|&q| pit_arc(q))
        .fold(None, |r: Option<(f64, f64)>, s| {
            Some(r.map_or((s, s), |(a, b)| (a.min(s), b.max(s))))
        }) {
        Some((a, b)) => ((a - 40.0).max(0.0), (b + 40.0).min(pit_len)),
        None => (pit_len * 0.25, pit_len * 0.75),
    };
    let limiter = host.nodes[ht..]
        .iter()
        .filter(|n| n.node_type == 2)
        .map(|n| n.max_speed)
        .fold(f32::INFINITY, f32::min);
    let limiter = if limiter.is_finite() { limiter } else { 80.0 };
    for (q, &s) in pit.iter_mut().zip(&line.pit_at).take(p - 2).skip(2) {
        if s >= lo && s <= hi {
            q.node = Some(Node {
                pos: q.pos,
                max_speed: limiter,
                node_type: 2,
                corner_type: 3,
                ..Node::default()
            });
        }
    }

    let host_start = host_line.lap_at[idx(host.start)];
    let lap_share = |q: &Position| {
        (host_line.arc(idx(q.node), q.distance as f64, false) - host_finish).rem_euclid(host_line.lap)
            / host_line.lap
    };
    let host_pit_len = host_line.pit_at[hp - 1].max(1e-6);
    let at_pit_share = |q: &Position| {
        let share = (host_line.arc(idx(q.node), q.distance as f64, false) / host_pit_len).clamp(0.0, 1.0);
        let (k, d) = line.at_pit_arc(share * pit_len);
        Mark::At(Position {
            node: k as i32,
            distance: d as f32,
            off_line: q.off_line,
        })
    };
    let given = |qs: &[[f64; 3]]| qs.iter().map(|&q| Mark::Near(q)).collect::<Vec<_>>();
    let or_host = |qs: &[[f64; 3]], from: &[Position]| match qs.is_empty() {
        false => given(qs),
        true => from.iter().map(at_pit_share).collect(),
    };
    let grid = match ai.grid.is_empty() {
        false => given(&ai.grid),
        true => host
            .grid
            .iter()
            .map(|q| {
                let behind = (host_start - host_line.arc(idx(q.node), q.distance as f64, false))
                    .rem_euclid(host_line.lap);
                let (k, d) = line.at_arc(line.lap_at[start] - behind);
                Mark::At(Position {
                    node: k as i32,
                    distance: d as f32,
                    off_line: q.off_line,
                })
            })
            .collect(),
    };
    let sectors = match ai.sectors.is_empty() {
        false => given(&ai.sectors),
        true => host.sectors.iter().map(|q| Mark::Share(lap_share(q))).collect(),
    };
    let first_stop = ai.pit_stops.first().map(|&q| pit_arc(q)).unwrap_or(lo);
    let pit_loop = (2..p - 2)
        .min_by(|&a, &b| {
            (line.pit_at[a] - first_stop)
                .abs()
                .total_cmp(&(line.pit_at[b] - first_stop).abs())
        })
        .unwrap_or(2);
    let release = line.release_node(
        entrance,
        start,
        exit,
        host_line.fwd(idx(host.pit_lane_start_trigger), idx(host.pit_exit)),
    );
    let mut lap = lap;
    for (k, flags) in &host.incidents {
        let k = idx(*k);
        if k < ht {
            let share = (host_line.lap_at[k] - host_finish).rem_euclid(host_line.lap) / host_line.lap;
            let (n, _) = line.at_arc(line.lap_at[finish] + share * line.lap);
            let cur = lap[n].incident.get_or_insert([0; 11]);
            for (c, f) in cur.iter_mut().zip(flags) {
                *c = (*c).max(*f);
            }
        }
    }

    let draft = Draft {
        lap,
        pit,
        pit_entrance: entrance,
        pit_exit: exit,
        finish,
        start,
        pit_loop: t + pit_loop,
        pit_lane_start_trigger: release,
        marks: Marks {
            grid,
            sectors,
            marshal_sectors: host
                .marshal_sectors
                .iter()
                .map(|q| Mark::Share(lap_share(q)))
                .collect(),
            drs: ai
                .drs
                .iter()
                .map(|[d, s, e]| (Some(Mark::Near(*d)), Mark::Near(*s), Mark::Near(*e)))
                .collect(),
            garages: or_host(&ai.garages, &host.garages),
            pit_stops: or_host(&ai.pit_stops, &host.pit_stops),
            pit_lane_red_flags: host.pit_lane_red_flags.iter().map(at_pit_share).collect(),
            safety_car: host.safety_car.iter().map(at_pit_share).collect(),
            pit_lane_starts: host.pit_lane_starts.iter().map(at_pit_share).collect(),
        },
        pit_lane_mapping: Vec::new(),
    };
    let mut built = generate(&draft, host)?;
    built.without_barriers()?;
    if let Some(first) = ai.corners.first().filter(|turn| turn.turn > 1) {
        let count = ai.corners.len();
        for n in built.nodes.iter_mut() {
            if (1..=count).contains(&(n.corner_number as usize)) {
                n.corner_number =
                    ((n.corner_number as usize - 1 + first.turn as usize - 1) % count + 1) as u8;
            }
        }
    }
    Ok(built)
}

/// The radius at each point of the closed lap through `pos`, measured [`REACH`] either side, in metres.
fn bends(pos: &[[f64; 3]]) -> Vec<f64> {
    let t = pos.len();
    let all: Vec<[f64; 3]> = pos.iter().copied().chain(std::iter::once(pos[0])).collect();
    let line = Line::new(&all, t, 1);
    let point = |s: f64| {
        let (k, d) = line.at_arc(s);
        along(pos[k], pos[(k + 1) % t], d)
    };
    (0..t)
        .map(|k| {
            radius(
                point(line.lap_at[k] - REACH),
                pos[k],
                point(line.lap_at[k] + REACH),
            )
        })
        .collect()
}

/// Dynamic line offsets and high risk kerbs, where the lap's points carry none, from its shape and widths. An offset
/// moves the line towards the middle of the track in bends, as the stock lines' do; each corner stretch's kerb is its
/// point nearest an edge where the line runs within [`KERB_EDGE`] of it in a bend.
fn from_shape(pts: &mut [Dense], shaped: &[Node], bend: &[f64]) {
    let mut nearest: BTreeMap<u8, (f32, usize)> = BTreeMap::new();
    for (k, x) in pts.iter_mut().enumerate() {
        let [inside, outside] = x.width;
        let middle = f64::from(inside - outside) / 2.0;
        let offset = OFFSET_SHARE * middle * (OFFSET_BEND / bend[k]).min(1.0);
        x.offset
            .get_or_insert(offset.clamp(-MAX_OFFSET, MAX_OFFSET) as f32);
        let edge = inside.min(outside);
        if edge <= KERB_EDGE && bend[k] < CORNER * 2.0 {
            let at = nearest.entry(shaped[k].corner_number).or_insert((edge, k));
            if edge < at.0 {
                *at = (edge, k);
            }
        }
    }
    if pts.iter().all(|x| x.kerb.is_none()) {
        for x in pts.iter_mut() {
            x.kerb = Some(0);
        }
        for (_, k) in nearest.into_values() {
            pts[k].kerb = Some(1);
        }
    }
}

#[cfg(test)]
mod tests;
