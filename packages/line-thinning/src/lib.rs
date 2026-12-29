//! Which points of an AI line a race line keeps when its file asks for `"thinning": 2`. The game runs a centripetal
//! Catmull-Rom curve through the nodes, so the points are picked by how far that curve leaves the line through every
//! point of the file, counted against the room a car has beside it (little where the track's edge is near, more in the
//! middle of a wide straight) and against a limit above or below it. Files without the field keep the older rule
//! ([`simplify`]), point for point, since a room's games need the same number of nodes.
//!
//! It is a crate of its own so that dev and test builds can optimize it without the rest of `swofty-core`.

use std::collections::{BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// Thinning keeps lap points at most this far apart along the line, in metres.
pub const THIN_GAP: f64 = 150.0;
/// Thinning keeps pit lane points at most this far apart along the lane, in metres.
pub const THIN_PIT_GAP: f64 = 60.0;
/// Half a car, in metres.
const HALF_CAR: f64 = 1.0;
/// The least a curve may leave the line by, in metres, where the line itself has no room left.
const LEAST: f64 = 0.05;
/// How far the curve may leave a pit lane, in metres: its file has no widths, and its walls are near.
const LANE: f64 = 0.35;
/// How far the curve may pass above or below the line, in metres; each is tried with each of [`WIDE`], since holding the
/// height can cost points the track's edge needs, and the edge comes first.
const HIGH: [f64; 3] = [0.15, 0.3, f64::INFINITY];
/// A curve no further above or below the line than this is as good as any, in metres.
const NEAR: f64 = 0.2;
/// How far the curve may leave the lap where there is room, in metres; each is tried and the best result kept.
const WIDE: [f64; 4] = [0.6, 0.8, 1.0, 1.2];
/// Samples of the line to each of its pieces.
const SAMPLES: usize = 4;
/// Straight steps the curve between two nodes is measured by.
const STEPS: usize = 16;
/// How far over the edge a car may hang before it counts, in metres.
const OVER: f64 = 0.02;
/// Rounds of moving points at most; the searches seen so far end or stand still after 1 to 43.
pub const ROUNDS: usize = 400;
/// Searches at a time at most.
const THREADS: usize = 4;

/// The line to thin: its lap with the room either side (right, left) in metres and the points it has to keep, its pit
/// lane with the points it has to keep, and the lap points the lane leaves from and joins at.
pub struct Whole<'a> {
    pub lap: &'a [[f64; 3]],
    pub widths: Vec<[f64; 2]>,
    pub anchors: &'a [usize],
    pub pit: &'a [[f64; 3]],
    pub stops: &'a [usize],
    pub entrance: usize,
    pub exit: usize,
}

/// The kept points of the lap and of the pit lane, in order.
type Kept = [Vec<usize>; 2];

/// A piece of the curve: the nodes before it, at its two ends and after it. A pit lane's first and last piece go by a
/// lap point, which is counted from [`ON_LAP`].
type Piece = [usize; 4];
const ON_LAP: usize = 1 << 32;

/// How far apart `a` and `b`, in centimetres, are in metres.
pub fn metres(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() / 100.0
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// The point `u` of the way from `b` to `c` on the centripetal curve through `a`, `b`, `c` and `d`. An end without a
/// neighbour (`a` on `b`, `d` on `c`) runs straight.
fn curve([a, b, c, d]: [[f64; 3]; 4], u: f64) -> [f64; 3] {
    let knot = |p, q| metres(p, q).max(1e-9).sqrt();
    let (before, here, after) = (knot(a, b), knot(b, c), knot(c, d));
    let chord = sub(c, b);
    let (ab, ac, bd, cd) = (sub(b, a), sub(c, a), sub(d, b), sub(d, c));
    let mut out = [0.0; 3];
    let (u2, u3) = (u * u, u * u * u);
    for i in 0..3 {
        let first = match a == b {
            true => chord[i],
            false => (ab[i] / before - ac[i] / (before + here) + chord[i] / here) * here,
        };
        let last = match c == d {
            true => chord[i],
            false => (chord[i] / here - bd[i] / (here + after) + cd[i] / after) * here,
        };
        out[i] = (2.0 * u3 - 3.0 * u2 + 1.0) * b[i]
            + (u3 - 2.0 * u2 + u) * first
            + (3.0 * u2 - 2.0 * u3) * c[i]
            + (u3 - u2) * last;
    }
    out
}

/// How far the curve `steps` runs to the right (+) or left (-) of `q`, in metres on the ground, and how far above (+) or
/// below (-) it.
fn beside(q: [f64; 3], steps: &[[f64; 3]]) -> (f64, f64) {
    let mut best = (f64::INFINITY, 0.0, 0.0);
    for w in steps.windows(2) {
        let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let (rx, ry) = (q[0] - w[0][0], q[1] - w[0][1]);
        let u = ((rx * dx + ry * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
        let (gx, gy) = (rx - u * dx, ry - u * dy);
        let away = gx * gx + gy * gy;
        if away < best.0 {
            best = (away, dx * gy - dy * gx, w[0][2] + u * (w[1][2] - w[0][2]) - q[2]);
        }
    }
    let away = best.0.sqrt() / 100.0;
    (if best.1 > 0.0 { -away } else { away }, best.2 / 100.0)
}

/// The lap or the pit lane as its file has it.
struct Row {
    pos: Vec<[f64; 3]>,
    closed: bool,
    fixed: BTreeSet<usize>,
    gap: f64,
    /// The line through every point, [`SAMPLES`] to a piece, and the room for a car at each (right, left).
    line: Vec<[f64; 3]>,
    room: Vec<[f64; 2]>,
    /// Metres along the line to each point.
    at: Vec<f64>,
    /// Each piece's samples with how far the curve is off them, sideways and in height.
    off: HashMap<Piece, Vec<(usize, f64, f64)>>,
    /// How far each piece is off, as a share of what is allowed.
    share: HashMap<Piece, f64>,
}

impl Row {
    fn new(pos: Vec<[f64; 3]>, closed: bool, fixed: &[usize], gap: f64, widths: Option<&[[f64; 2]]>) -> Self {
        let n = pos.len();
        let mut fixed: BTreeSet<usize> = fixed.iter().copied().collect();
        if !closed {
            fixed.extend([0, n - 1]);
        }
        let near = |k: isize| match closed {
            true => pos[k.rem_euclid(n as isize) as usize],
            false => pos[k.clamp(0, n as isize - 1) as usize],
        };
        let mut line = Vec::new();
        let mut room = Vec::new();
        for k in 0..if closed { n } else { n - 1 } {
            let i = k as isize;
            for s in 0..SAMPLES {
                let u = s as f64 / SAMPLES as f64;
                line.push(curve([near(i - 1), near(i), near(i + 1), near(i + 2)], u));
                room.push(match widths {
                    Some(w) => {
                        let (a, b) = (w[k], w[(k + 1) % n]);
                        [0, 1].map(|j| a[j] + (b[j] - a[j]) * u - HALF_CAR)
                    }
                    None => [LANE; 2],
                });
            }
        }
        let mut at = vec![0.0];
        for k in 0..n {
            at.push(at[k] + metres(pos[k], pos[(k + 1) % n]));
        }
        Self {
            pos,
            closed,
            fixed,
            gap,
            line,
            room,
            at,
            off: HashMap::new(),
            share: HashMap::new(),
        }
    }

    /// Whether `b` and `c` may follow each other: no further apart than the gap, unless no point is between them.
    fn joins(&self, b: usize, c: usize) -> bool {
        let n = self.pos.len();
        let far = match c >= b {
            true => self.at[c] - self.at[b],
            false => self.at[n] - self.at[b] + self.at[c],
        };
        far <= self.gap || (c + n - b) % n == 1
    }

    fn off(&mut self, piece: Piece, before: [f64; 3], after: [f64; 3]) -> &[(usize, f64, f64)] {
        let (pos, line) = (&self.pos, &self.line);
        self.off.entry(piece).or_insert_with(|| {
            let [_, b, c, _] = piece;
            let end = if c > b { c } else { c + pos.len() };
            let steps: Vec<[f64; 3]> = (0..=STEPS)
                .map(|s| curve([before, pos[b], pos[c], after], s as f64 / STEPS as f64))
                .collect();
            (b * SAMPLES + 1..end * SAMPLES)
                .map(|j| j % line.len())
                .map(|j| {
                    let (e, h) = beside(line[j], &steps);
                    (j, e, h)
                })
                .collect()
        })
    }

    fn share(&mut self, piece: Piece, before: [f64; 3], after: [f64; 3], wide: f64, high: f64) -> f64 {
        if let Some(&share) = self.share.get(&piece) {
            return share;
        }
        let closed = self.closed;
        let room = std::mem::take(&mut self.room);
        let share = self
            .off(piece, before, after)
            .iter()
            .map(|&(j, e, h)| {
                let room = room[j][usize::from(e <= 0.0)];
                let room = if closed { room.clamp(LEAST, wide) } else { room };
                (e.abs() / room).max(h.abs() / high)
            })
            .fold(0.0, f64::max);
        self.room = room;
        self.share.insert(piece, share);
        share
    }
}

/// The weight of a piece: the worst one counts most by far.
fn weight(share: f64) -> f64 {
    let v = share * share;
    let v = v * v;
    v * v
}

struct Search {
    rows: [Row; 2],
    entrance: usize,
    exit: usize,
    most: usize,
    wide: f64,
    high: f64,
    /// The points the last search put in and the rounds it moved them for.
    #[cfg(any(test, feature = "test-hooks"))]
    steps: [usize; 2],
    #[cfg(any(test, feature = "test-hooks"))]
    end: End,
    /// Whether a round that changes nothing doesn't end the search.
    #[cfg(any(test, feature = "test-hooks"))]
    run_on: bool,
}

impl Search {
    fn new(whole: &Whole, most: usize) -> Self {
        let mut lane = whole.pit.to_vec();
        let last = lane.len() - 1;
        (lane[0], lane[last]) = (whole.lap[whole.entrance], whole.lap[whole.exit]);
        Self {
            rows: [
                Row::new(
                    whole.lap.to_vec(),
                    true,
                    whole.anchors,
                    THIN_GAP,
                    Some(&whole.widths),
                ),
                Row::new(lane, false, whole.stops, THIN_PIT_GAP, None),
            ],
            entrance: whole.entrance,
            exit: whole.exit,
            most,
            wide: WIDE[0],
            high: HIGH[0],
            #[cfg(any(test, feature = "test-hooks"))]
            steps: [0; 2],
            #[cfg(any(test, feature = "test-hooks"))]
            end: End::Limit,
            #[cfg(any(test, feature = "test-hooks"))]
            run_on: false,
        }
    }

    fn piece(&self, w: usize, kept: &Kept, i: usize) -> (Piece, [f64; 3], [f64; 3]) {
        let (k, lap) = (&kept[w], &self.rows[0].pos);
        let m = k.len();
        if w == 0 {
            let (a, d) = (k[(i + m - 1) % m], k[(i + 2) % m]);
            return ([a, k[i], k[(i + 1) % m], d], lap[a], lap[d]);
        }
        let on_lap = |node: usize, step: usize| {
            let at = kept[0].binary_search(&node).unwrap_or_else(|at| at);
            let q = kept[0][(at + step) % kept[0].len()];
            (ON_LAP + q, lap[q])
        };
        let lane = &self.rows[1].pos;
        let (a, before) = match i {
            0 => on_lap(self.entrance, kept[0].len() - 1),
            _ => (k[i - 1], lane[k[i - 1]]),
        };
        let (d, after) = match k.get(i + 2) {
            Some(&d) => (d, lane[d]),
            None => on_lap(self.exit, 1),
        };
        ([a, k[i], k[i + 1], d], before, after)
    }

    fn share(&mut self, w: usize, kept: &Kept, i: usize) -> f64 {
        let (piece, before, after) = self.piece(w, kept, i);
        self.rows[w].share(piece, before, after, self.wide, self.high)
    }

    fn cost(&mut self, kept: &Kept) -> f64 {
        let mut sum = [0.0; 2];
        for (w, sum) in sum.iter_mut().enumerate() {
            for i in 0..kept[w].len() - w {
                *sum += weight(self.share(w, kept, i));
            }
        }
        sum[0] + sum[1]
    }

    /// The cost of the pieces `from` to `to` of row `w`; with the lap's, also that of the lane's end pieces, which
    /// lean on lap points.
    fn part(&mut self, w: usize, kept: &Kept, from: isize, to: isize) -> f64 {
        let n = (kept[w].len() - w) as isize;
        let pieces: BTreeSet<usize> = match w {
            0 => (from..=to).map(|i| i.rem_euclid(n) as usize).collect(),
            _ => (from.max(0)..=to.min(n - 1)).map(|i| i as usize).collect(),
        };
        let mut sum = 0.0;
        for i in pieces {
            sum += weight(self.share(w, kept, i));
        }
        if w == 0 {
            let mut ends = 0.0;
            for i in BTreeSet::from([0, kept[1].len() - 2]) {
                ends += weight(self.share(1, kept, i));
            }
            sum += ends;
        }
        sum
    }

    /// The points left out of piece `i` of row `w`.
    fn left_out(&self, w: usize, kept: &Kept, i: usize) -> Vec<(usize, usize, usize)> {
        let len = self.rows[w].pos.len();
        let (b, c) = (kept[w][i], kept[w][(i + 1) % kept[w].len()]);
        let end = if c > b { c } else { c + len };
        (b + 1..end).map(|j| (w, i, j % len)).collect()
    }

    /// The points left out of the `n` worst pieces, as row, piece and point; for a piece without any, which bends
    /// with its neighbours, those of the two beside it.
    fn worst(&mut self, kept: &Kept, n: usize) -> Vec<(usize, usize, usize)> {
        let mut pieces = Vec::new();
        for w in 0..2 {
            for i in 0..kept[w].len() - w {
                let share = self.share(w, kept, i);
                if share > 0.0 {
                    pieces.push((share, w, i));
                }
            }
        }
        pieces.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let mut found = 0;
        for (_, w, i) in pieces {
            let m = kept[w].len() - w;
            let near = match (self.left_out(w, kept, i).is_empty(), w) {
                (false, _) => vec![i],
                (true, 0) => vec![(i + m - 1) % m, (i + 1) % m],
                (true, _) => [i.checked_sub(1), Some(i + 1).filter(|&q| q < m)]
                    .into_iter()
                    .flatten()
                    .collect(),
            };
            let mut any = false;
            for q in near {
                let points = self.left_out(w, kept, q);
                if !points.is_empty() && seen.insert((w, q)) {
                    any = true;
                    out.extend(points);
                }
            }
            found += usize::from(any);
            if found == n {
                break;
            }
        }
        out
    }

    /// `kept`, which costs `now`, with point `j` put into piece `i` of row `w`, and what that costs.
    fn added(&mut self, kept: &Kept, now: f64, (w, i, j): (usize, usize, usize)) -> (f64, Kept) {
        let with = put(kept, w, j);
        let old = self.part(w, kept, i as isize - 1, i as isize + 1);
        let at = with[w].binary_search(&j).unwrap_or_else(|at| at) as isize;
        (now - old + self.part(w, &with, at - 2, at + 1), with)
    }

    fn solve(&mut self, start: &Kept, wide: f64, high: f64) -> Kept {
        (self.wide, self.high) = (wide, high);
        for row in &mut self.rows {
            row.share.clear();
        }
        #[cfg(any(test, feature = "test-hooks"))]
        {
            self.steps = [0; 2];
            self.end = End::Limit;
        }
        let mut kept = start.clone();
        let mut now = self.cost(&kept);
        while kept[0].len() + kept[1].len() + 2 < self.most {
            let mut best: Option<(f64, Kept)> = None;
            for x in self.worst(&kept, 1) {
                let t = self.added(&kept, now, x);
                if best.as_ref().is_none_or(|b| t.0 < b.0) {
                    best = Some(t);
                }
            }
            let Some((_, next)) = best else { break };
            #[cfg(any(test, feature = "test-hooks"))]
            {
                self.steps[0] += 1;
            }
            kept = next;
            now = self.cost(&kept);
        }
        for _ in 0..ROUNDS {
            let Some(next) = self.better(&kept, now) else {
                #[cfg(any(test, feature = "test-hooks"))]
                {
                    self.end = End::Ended;
                }
                break;
            };
            // A point taken out can cost so much more than the whole line that the sums lose their small digits, and
            // putting the same point back looks like a gain. Every later round would do the same, so stopping here
            // leaves the points as they are and the rule keeps its number. The rounding can also hide a real gain, but
            // other sums could keep other points, and that takes a new number.
            let still = next == kept;
            #[cfg(any(test, feature = "test-hooks"))]
            let still = still && !self.run_on;
            if still {
                #[cfg(any(test, feature = "test-hooks"))]
                {
                    self.end = End::Repeated;
                }
                break;
            }
            #[cfg(any(test, feature = "test-hooks"))]
            {
                self.steps[1] += 1;
            }
            kept = next;
            now = self.cost(&kept);
        }
        kept
    }

    /// The best single change to `kept`, which costs `now`: a point moved by up to three, or one taken out and
    /// another put into one of the worst pieces.
    fn better(&mut self, kept: &Kept, now: f64) -> Option<Kept> {
        let mut best: (f64, Option<Kept>) = (now * (1.0 - 1e-4), None);
        let mut out = Vec::new();
        for w in 0..2 {
            let (m, n) = (kept[w].len(), self.rows[w].pos.len());
            for i in 0..m {
                let j = kept[w][i];
                if self.rows[w].fixed.contains(&j) {
                    continue;
                }
                let (lo, hi) = (kept[w][(i + m - 1) % m], kept[w][(i + 1) % m]);
                let old = self.part(w, kept, i as isize - 2, i as isize + 1);
                let without = cut(kept, w, i);
                let (from, span) = (((j + n - lo) % n) as isize, ((hi + n - lo) % n) as isize);
                for d in [-3, -2, -1, 1, 2, 3] {
                    if !(1..span).contains(&(from + d)) {
                        continue;
                    }
                    let x = (j as isize + d).rem_euclid(n as isize) as usize;
                    if !self.rows[w].joins(lo, x) || !self.rows[w].joins(x, hi) {
                        continue;
                    }
                    let moved = put(&without, w, x);
                    let at = moved[w].binary_search(&x).unwrap_or_else(|at| at) as isize;
                    let t = now - old + self.part(w, &moved, at - 2, at + 1);
                    if t < best.0 {
                        best = (t, Some(moved));
                    }
                }
                if self.rows[w].joins(lo, hi) {
                    let at = without[w].binary_search(&lo).unwrap_or_else(|at| at) as isize;
                    out.push((now - old + self.part(w, &without, at - 1, at + 1), w, i));
                }
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        for (cost, w, i) in out {
            let without = cut(kept, w, i);
            for x in self.worst(&without, 4) {
                let (t, with) = self.added(&without, cost, x);
                if t < best.0 {
                    best = (t, Some(with));
                }
            }
        }
        best.1
    }

    /// How good `kept` is, less being better: first the metres of lap a car hangs over an edge the line keeps it off,
    /// to a tenth, then how far it passes above or below the line, beyond [`NEAR`], and then the furthest it is beside
    /// it, with a metre for each kilometre of it over half a metre off.
    fn verdict(&mut self, kept: &Kept) -> (f64, f64, f64) {
        let (mut over, mut far, mut worst, mut tall) = (0.0, 0.0, 0.0f64, NEAR);
        for i in 0..kept[0].len() {
            let (piece, before, after) = self.piece(0, kept, i);
            for (j, e, h) in self.rows[0].off(piece, before, after).to_vec() {
                let row = &self.rows[0];
                let step = metres(row.line[j], row.line[(j + 1) % row.line.len()]);
                if e.abs() - row.room[j][usize::from(e <= 0.0)].max(0.0) > OVER {
                    over += step;
                }
                if e.abs() > 0.5 {
                    far += step;
                }
                worst = worst.max(e.abs());
                tall = tall.max(h.abs());
            }
        }
        for i in 0..kept[1].len() - 1 {
            let (piece, before, after) = self.piece(1, kept, i);
            for (_, _, h) in self.rows[1].off(piece, before, after) {
                tall = tall.max(h.abs());
            }
        }
        ((over * 10.0 + 0.5).floor(), tall, worst + far / 1000.0)
    }
}

fn put(kept: &Kept, w: usize, j: usize) -> Kept {
    let mut out = kept.clone();
    let at = out[w].binary_search(&j).unwrap_or_else(|at| at);
    out[w].insert(at, j);
    out
}

fn cut(kept: &Kept, w: usize, i: usize) -> Kept {
    let mut out = kept.clone();
    out[w].remove(i);
    out
}

/// How many searches run at a time on a computer with `cores`: never on more than half of them.
fn threads(cores: usize) -> usize {
    (cores / 2).clamp(1, THREADS)
}

/// What `work` makes of the jobs 0 to `jobs`, in that order whichever is done first, on `threads` threads with this one
/// among them. Each thread keeps a `state` for its jobs. A job that panics stops the rest, and its panic goes on here:
/// the first one's in job order, as if they had run one after another.
fn in_order<S, T: Send>(
    jobs: usize,
    threads: usize,
    state: impl Fn() -> S + Sync,
    work: impl Fn(&mut S, usize) -> T + Sync,
) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let done = Mutex::new(Vec::new());
    let run = || {
        let mut own = None;
        while !failed.load(Ordering::Relaxed) {
            let job = next.fetch_add(1, Ordering::Relaxed);
            if job >= jobs {
                break;
            }
            let made = catch_unwind(AssertUnwindSafe(|| work(own.get_or_insert_with(&state), job)));
            if made.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
            done.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((job, made));
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads.min(jobs) {
            // One that doesn't start leaves its jobs to the others.
            std::thread::Builder::new()
                .name("line thinning".into())
                .spawn_scoped(scope, run)
                .ok();
        }
        run();
    });
    let mut done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    done.sort_by_key(|d| d.0);
    done.into_iter()
        .map(|(_, made)| made.unwrap_or_else(|why| resume_unwind(why)))
        .collect()
}

/// Why a search stopped moving points: no change was a gain, a round changed nothing, or [`ROUNDS`] were up.
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    Ended,
    Repeated,
    Limit,
}

/// What one search did, for the tests.
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Debug, Clone)]
pub struct Seen {
    pub high: f64,
    pub wide: f64,
    pub added: usize,
    pub rounds: usize,
    pub end: End,
    pub kept: [Vec<usize>; 2],
    pub ms: u128,
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// The threads [`thin`] uses instead of the computer's share, whether its searches run on after a round that changes
    /// nothing, and what the last ones did.
    pub static ON: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    pub static RUN_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub static SEEN: std::cell::RefCell<Vec<Seen>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct Found {
    verdict: (f64, f64, f64),
    kept: Kept,
    #[cfg(any(test, feature = "test-hooks"))]
    seen: Seen,
}

/// The points of the lap and of the pit lane to keep, at most `most` nodes with the two more a pit lane's ends take, or
/// as many as the points that have to stay and the gaps between them need.
/// Every anchor and stop stays, and no two in a row are further apart than the older rule has them. When no limit keeps
/// the car on the road everywhere, the choice with the fewest metres over the edge wins, however far above or below the
/// line its curve is.
pub fn thin(whole: &Whole, most: usize) -> (Vec<usize>, Vec<usize>) {
    let start = [
        simplify(whole.lap, whole.anchors, true, f64::INFINITY, THIN_GAP),
        simplify(whole.pit, whole.stops, false, f64::INFINITY, THIN_PIT_GAP),
    ];
    let limits: Vec<(f64, f64)> = HIGH
        .into_iter()
        .flat_map(|high| WIDE.map(|wide| (high, wide)))
        .collect();
    let on = threads(std::thread::available_parallelism().map_or(1, |n| n.get()));
    #[cfg(any(test, feature = "test-hooks"))]
    let on = ON.get().unwrap_or(on);
    #[cfg(any(test, feature = "test-hooks"))]
    let run_on = RUN_ON.get();
    let found = in_order(
        limits.len(),
        on,
        || Search::new(whole, most),
        |search, i| {
            let (high, wide) = limits[i];
            #[cfg(any(test, feature = "test-hooks"))]
            let from = std::time::Instant::now();
            #[cfg(any(test, feature = "test-hooks"))]
            {
                search.run_on = run_on;
            }
            let kept = search.solve(&start, wide, high);
            Found {
                verdict: search.verdict(&kept),
                #[cfg(any(test, feature = "test-hooks"))]
                seen: Seen {
                    high,
                    wide,
                    added: search.steps[0],
                    rounds: search.steps[1],
                    end: search.end,
                    kept: kept.clone(),
                    ms: from.elapsed().as_millis(),
                },
                kept,
            }
        },
    );
    #[cfg(any(test, feature = "test-hooks"))]
    SEEN.set(found.iter().map(|f| f.seen.clone()).collect());
    let mut best: Option<Found> = None;
    for f in found {
        if best.as_ref().is_none_or(|b| f.verdict < b.verdict) {
            best = Some(f);
        }
    }
    let [lap, pit] = best.map_or(start, |b| b.kept);
    (lap, pit)
}

/// How far `q` is from the segment `a`-`b` on the ground, in metres.
fn off_chord(q: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let u = if len2 < 1e-9 {
        0.0
    } else {
        (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    };
    ((q[0] - a[0] - u * dx).powi(2) + (q[1] - a[1] - u * dy).powi(2)).sqrt() / 100.0
}

/// Which points of the polyline `pos` (closed when `closed`, else its ends kept) to keep: `anchors`, and enough more
/// that no point left out is further than `tol` metres on the ground from the line through the kept ones, nor any
/// two kept in a row further apart than `gap` metres along it.
pub fn simplify(pos: &[[f64; 3]], anchors: &[usize], closed: bool, tol: f64, gap: f64) -> Vec<usize> {
    let n = pos.len();
    let mut keep = vec![false; n];
    for &a in anchors {
        keep[a % n] = true;
    }
    if !closed || !keep.contains(&true) {
        keep[0] = true;
        keep[n - 1] = !closed;
    }
    let at = |i: usize| pos[i % n];
    let fixed: Vec<usize> = (0..n).filter(|&i| keep[i]).collect();
    let mut todo: Vec<(usize, usize)> = fixed.windows(2).map(|w| (w[0], w[1])).collect();
    if closed {
        todo.push((fixed[fixed.len() - 1], fixed[0] + n));
    }
    while let Some((lo, hi)) = todo.pop() {
        if hi <= lo + 1 {
            continue;
        }
        let arcs: Vec<f64> = (lo..hi)
            .scan(0.0, |s, i| {
                *s += metres(at(i), at(i + 1));
                Some(*s)
            })
            .collect();
        let (far, worst) = (lo + 1..hi)
            .map(|i| (off_chord(at(i), at(lo), at(hi)), i))
            .fold((-1.0, lo + 1), |b, x| if x.0 > b.0 { x } else { b });
        let total = arcs[arcs.len() - 1];
        let mid = match (far > tol, total > gap) {
            (true, _) => worst,
            (false, true) => (lo + 1..hi)
                .min_by(|&a, &b| {
                    (arcs[a - lo - 1] - total / 2.0)
                        .abs()
                        .total_cmp(&(arcs[b - lo - 1] - total / 2.0).abs())
                })
                .unwrap_or(lo + 1),
            (false, false) => continue,
        };
        keep[mid % n] = true;
        todo.push((lo, mid));
        todo.push((mid, hi));
    }
    (0..n).filter(|&i| keep[i]).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;
    use std::time::Duration;

    use super::*;

    #[test]
    fn at_most_four_threads_and_never_more_than_half_of_the_cores() {
        let on = [1, 2, 3, 4, 6, 8, 12, 32].map(threads);
        assert_eq!(on, [1, 1, 1, 2, 3, 4, 4, 4]);
    }

    #[test]
    fn the_searches_come_back_in_order_whichever_is_done_first() {
        let slow_first = |i: usize| std::thread::sleep(Duration::from_millis(24 - 2 * i as u64));
        for on in [1, 4] {
            let made = in_order(
                12,
                on,
                || (),
                |(), i| {
                    slow_first(i);
                    i
                },
            );
            assert_eq!(made, (0..12).collect::<Vec<_>>(), "{on}");
        }
        let four = Barrier::new(4);
        in_order(
            4,
            4,
            || (),
            |(), _| {
                four.wait();
            },
        );
    }

    #[test]
    fn a_failing_search_ends_the_thinning_with_its_own_message() {
        for on in [1, 4] {
            let ended = catch_unwind(|| {
                in_order(
                    12,
                    on,
                    || (),
                    |(), i| {
                        if i == 2 {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        assert!(i != 2 && i != 3, "search {i} failed");
                        i
                    },
                )
            });
            let why = ended.unwrap_err();
            assert_eq!(why.downcast_ref::<String>().unwrap(), "search 2 failed", "{on}");
        }
    }
}
