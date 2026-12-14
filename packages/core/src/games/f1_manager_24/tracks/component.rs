//! The race line of a level: the `RaceSimTrackComponent` export (named `RaceTrackSpline`) in `Lvl_<Track>.umap`,
//! which the race sim drives on. It is serialized with unversioned properties: each struct starts with a header
//! saying which of its fields follow, in declaration order, and which of those are zero and so left out.
//!
//! Distances along the line are metres from a node towards the next one; positions are centimetres. The first
//! `track_nodes` nodes are the lap in driving order, the last `pit_nodes` the pit lane from entry to exit.

use crate::{Error, Result};

/// The incidents map and the totals of it, the component's last property this reads and writes. Those after it
/// (the debug and dynamic line settings, the barrier splines) are kept as they are.
const INCIDENTS: usize = 24;
const TRACK_INCIDENTS: usize = 25;
/// An incidents map entry's fields: whether it is locked, then a severity per kind of incident.
const INCIDENT_FLAGS: usize = 11;
const INCIDENT_KINDS: usize = INCIDENT_FLAGS - 1;
/// `BarrierSplines`: the walls a car can hit, in the level's own coordinates.
const BARRIER_SPLINES: usize = 33;
/// The bytes after the last property; zero in every stock line.
const TRAILER: usize = 8;

/// How many bytes a property after the incident totals and before the barriers takes: the wet line and dynamic line
/// pace debug switches, then the dynamic line's offset, distances from the edge, smoothing passes and own node weight.
fn before_barriers(k: usize) -> Option<usize> {
    match k {
        26 | 27 => Some(1),
        28..=32 => Some(4),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Node {
    pub pos: [f64; 3],
    /// km/h; 400 is flat out.
    pub max_speed: f32,
    /// 1 marks braking into a corner, 2 holding a speed (the pit limiter).
    pub node_type: u8,
    pub corner_type: u8,
    /// The corner whose stretch the node is in, from that corner's braking to the next one's.
    pub corner_number: u8,
    pub dynamic_line_offset: f32,
    pub previous_edge: i32,
    pub high_risk_kerb: u8,
}

/// The track's width at a point, in metres either side of the line; inside is the right of the driving direction.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Edge {
    pub inside: f32,
    pub outside: f32,
    pub inside_offset: f32,
    pub outside_offset: f32,
    pub inside_type: u8,
    pub outside_type: u8,
    pub node: i32,
    pub distance: f32,
    pub off_line: f32,
}

/// A point on the line: a node, metres on from it, and metres to the side.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Position {
    pub node: i32,
    pub distance: f32,
    pub off_line: f32,
}

/// Where a point of the pit lane is beside the track, one every metre of the pit lane.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PitMapping {
    pub pit_node: i32,
    pub track_node: i32,
    pub pit_distance: f32,
    pub track_distance: f32,
    pub off_track: f32,
    pub intersect: u8,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Component {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub last_race_edge: i32,
    pub pit_stops: Vec<Position>,
    pub pit_lane_red_flags: Vec<Position>,
    pub garages: Vec<Position>,
    pub grid: Vec<Position>,
    pub drs_detection: Vec<Position>,
    pub drs_start: Vec<Position>,
    pub drs_end: Vec<Position>,
    pub sectors: Vec<Position>,
    pub marshal_sectors: Vec<Position>,
    pub safety_car: Vec<Position>,
    pub pit_lane_starts: Vec<Position>,
    pub track_nodes: i32,
    pub pit_nodes: i32,
    pub corners: u8,
    pub pit_entrance: i32,
    pub pit_exit: i32,
    pub finish: i32,
    pub pit_loop: i32,
    pub start: i32,
    pub pit_lane_start_trigger: i32,
    pub pit_lane_mapping: Vec<PitMapping>,
    /// Per node, flags for the kinds of incident that can happen there.
    pub incidents: Vec<(i32, [u8; INCIDENT_FLAGS])>,
    pub track_incidents: TrackIncidents,
    /// The properties after the incident totals, as read, and which they are.
    pub tail: Vec<u8>,
    pub tail_properties: Vec<usize>,
}

/// Totals of the incidents map and the nodes: per kind of incident, how many map entries have it minor (severity 1)
/// and how many have it at all, and how many nodes are high-risk kerbs. Every stock line matches its map and nodes.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TrackIncidents {
    pub minor: [u8; INCIDENT_KINDS],
    pub any: [u8; INCIDENT_KINDS],
    pub high_risk_kerbs: u32,
}

/// One field of an unversioned header: its index and whether it is zero (left out).
pub type Field = (usize, bool);

fn header(r: &mut Reader) -> Result<Vec<Field>> {
    let mut fragments = Vec::new();
    loop {
        let v = r.u16()?;
        fragments.push(((v & 0x7f) as usize, v & 0x80 != 0, (v >> 9) as usize));
        if v & 0x100 != 0 {
            break;
        }
    }
    let zeros: usize = fragments.iter().filter(|f| f.1).map(|f| f.2).sum();
    let mask: u64 = match zeros {
        0 => 0,
        1..=8 => r.u8()? as u64,
        9..=16 => r.u16()? as u64,
        17..=64 => {
            let mut m = 0u64;
            for w in 0..zeros.div_ceil(32) {
                m |= (r.u32()? as u64) << (32 * w);
            }
            m
        }
        _ => {
            return Err(Error::Other(format!(
                "an unversioned header with {zeros} zero fields"
            )));
        }
    };
    let mut fields = Vec::new();
    let (mut k, mut bit) = (0, 0);
    for (skip, zero, num) in fragments {
        k += skip;
        for _ in 0..num {
            let is_zero = zero && mask >> bit & 1 == 1;
            if zero {
                bit += 1;
            }
            fields.push((k, is_zero));
            k += 1;
        }
    }
    Ok(fields)
}

/// Where the fields of the struct whose unversioned header starts at `at` begin.
pub fn fields_at(data: &[u8], at: usize) -> Result<usize> {
    header_at(data, at).map(|(_, pos)| pos)
}

/// The fields the unversioned header at `at` lists, and where they begin.
pub fn header_at(data: &[u8], at: usize) -> Result<(Vec<Field>, usize)> {
    let mut r = Reader { data, pos: at };
    let fields = header(&mut r)?;
    Ok((fields, r.pos))
}

/// A header saying every field in `present` follows and none is zero.
fn put_header(out: &mut Vec<u8>, present: &[usize]) {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &k in present {
        match runs.last_mut() {
            Some((start, n)) if *start + *n == k => *n += 1,
            _ => runs.push((k, 1)),
        }
    }
    let mut fragments = Vec::new();
    let mut prev = 0;
    for (start, n) in runs {
        let mut skip = start - prev;
        while skip > 127 {
            fragments.push((127, 0));
            skip -= 127;
        }
        let mut left = n;
        while left > 127 {
            fragments.push((skip, 127));
            skip = 0;
            left -= 127;
        }
        fragments.push((skip, left));
        prev = start + n;
    }
    if fragments.is_empty() {
        fragments.push((0, 0));
    }
    let last = fragments.len() - 1;
    for (i, (skip, n)) in fragments.into_iter().enumerate() {
        let v = skip as u16 | (n as u16) << 9 | if i == last { 0x100 } else { 0 };
        out.extend_from_slice(&v.to_le_bytes());
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let b = self.data.get(self.pos..self.pos + N).ok_or_else(|| {
            Error::Other(format!(
                "the race line ends at {} in the middle of a value",
                self.data.len()
            ))
        })?;
        self.pos += N;
        Ok(b.try_into().expect("N bytes"))
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.take()?))
    }
    fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.take()?))
    }
    fn count(&mut self) -> Result<usize> {
        let n = self.i32()?;
        if n < 0 || n as usize > self.data.len() - self.pos {
            return Err(Error::Other(format!(
                "a race line array of {n} items at {}",
                self.pos
            )));
        }
        Ok(n as usize)
    }
    fn array<T>(&mut self, zero: bool, item: impl Fn(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        if zero {
            return Ok(Vec::new());
        }
        let n = self.count()?;
        (0..n).map(|_| item(self)).collect()
    }
}

/// Reads a struct with an unversioned header, calling `field` for each field present and not zero.
fn read_struct<T: Default>(
    r: &mut Reader,
    zero: bool,
    mut field: impl FnMut(&mut Reader, &mut T, usize) -> Result<()>,
) -> Result<T> {
    let mut out = T::default();
    if zero {
        return Ok(out);
    }
    for (k, is_zero) in header(r)? {
        if !is_zero {
            field(r, &mut out, k)?;
        }
    }
    Ok(out)
}

fn track_incidents(r: &mut Reader, zero: bool) -> Result<TrackIncidents> {
    read_struct(r, zero, |r, t: &mut TrackIncidents, k| {
        match k {
            _ if k < INCIDENT_KINDS => {
                (t.minor[k], t.any[k]) = read_struct(r, false, |r, v: &mut (u8, u8), f| {
                    match f {
                        0 => v.0 = r.u8()?,
                        1 => v.1 = r.u8()?,
                        _ => return Err(unknown("incident totals", f)),
                    }
                    Ok(())
                })?;
            }
            INCIDENT_KINDS => t.high_risk_kerbs = r.u32()?,
            _ => return Err(unknown("track incidents", k)),
        }
        Ok(())
    })
}

fn unknown(what: &str, k: usize) -> Error {
    Error::Other(format!(
        "the race line's {what} has a field {k} this does not know"
    ))
}

fn node(r: &mut Reader) -> Result<Node> {
    read_struct(r, false, |r, n: &mut Node, k| {
        match k {
            0 => n.pos = [r.f64()?, r.f64()?, r.f64()?],
            1 => n.max_speed = r.f32()?,
            2 => n.node_type = r.u8()?,
            3 => n.corner_type = r.u8()?,
            4 => n.corner_number = r.u8()?,
            5 => n.dynamic_line_offset = r.f32()?,
            6 => n.previous_edge = r.i32()?,
            7 => n.high_risk_kerb = r.u8()?,
            _ => return Err(unknown("node", k)),
        }
        Ok(())
    })
}

fn edge(r: &mut Reader) -> Result<Edge> {
    read_struct(r, false, |r, e: &mut Edge, k| {
        match k {
            0 => {
                let (inside, outside) = read_struct(r, false, |r, v: &mut (f32, f32), k| {
                    match k {
                        0 => v.0 = r.f32()?,
                        1 => v.1 = r.f32()?,
                        _ => return Err(unknown("edge data", k)),
                    }
                    Ok(())
                })?;
                (e.inside, e.outside) = (inside, outside);
            }
            1 => {
                let off = read_struct(r, false, |r, v: &mut (f32, f32, u8, u8), k| {
                    match k {
                        0 => v.0 = r.f32()?,
                        1 => v.1 = r.f32()?,
                        2 => v.2 = r.u8()?,
                        3 => v.3 = r.u8()?,
                        _ => return Err(unknown("off-track data", k)),
                    }
                    Ok(())
                })?;
                (e.inside_offset, e.outside_offset, e.inside_type, e.outside_type) = off;
            }
            2 => e.node = r.i32()?,
            3 => e.distance = r.f32()?,
            4 => e.off_line = r.f32()?,
            _ => return Err(unknown("edge", k)),
        }
        Ok(())
    })
}

fn position(r: &mut Reader) -> Result<Position> {
    read_struct(r, false, |r, p: &mut Position, k| {
        match k {
            0 => p.node = r.i32()?,
            1 => p.distance = r.f32()?,
            2 => p.off_line = r.f32()?,
            _ => return Err(unknown("position", k)),
        }
        Ok(())
    })
}

fn pit_mapping(r: &mut Reader) -> Result<PitMapping> {
    read_struct(r, false, |r, m: &mut PitMapping, k| {
        match k {
            0 => m.pit_node = r.i32()?,
            1 => m.track_node = r.i32()?,
            2 => m.pit_distance = r.f32()?,
            3 => m.track_distance = r.f32()?,
            4 => m.off_track = r.f32()?,
            5 => m.intersect = r.u8()?,
            _ => return Err(unknown("pit lane mapping", k)),
        }
        Ok(())
    })
}

impl Component {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader { data, pos: 0 };
        let mut c = Component::default();
        let fields = header(&mut r)?;
        let mut tail_at = None;
        for &(k, zero) in &fields {
            if k > TRACK_INCIDENTS {
                if zero {
                    return Err(Error::Other(format!(
                        "the race line's property {k} is zero, which this cannot keep"
                    )));
                }
                tail_at.get_or_insert(r.pos);
                c.tail_properties.push(k);
                continue;
            }
            let positions = |r: &mut Reader| r.array(zero, position);
            let int = |r: &mut Reader| if zero { Ok(0) } else { r.i32() };
            match k {
                0 => c.nodes = r.array(zero, node)?,
                1 => c.edges = r.array(zero, edge)?,
                2 => c.last_race_edge = int(&mut r)?,
                3 => c.pit_stops = positions(&mut r)?,
                4 => c.pit_lane_red_flags = positions(&mut r)?,
                5 => c.garages = positions(&mut r)?,
                6 => c.grid = positions(&mut r)?,
                7 => c.drs_detection = positions(&mut r)?,
                8 => c.drs_start = positions(&mut r)?,
                9 => c.drs_end = positions(&mut r)?,
                10 => c.sectors = positions(&mut r)?,
                11 => c.marshal_sectors = positions(&mut r)?,
                12 => c.safety_car = positions(&mut r)?,
                13 => c.pit_lane_starts = positions(&mut r)?,
                14 => c.track_nodes = int(&mut r)?,
                15 => c.pit_nodes = int(&mut r)?,
                16 => c.corners = if zero { 0 } else { r.u8()? },
                17 => c.pit_entrance = int(&mut r)?,
                18 => c.pit_exit = int(&mut r)?,
                19 => c.finish = int(&mut r)?,
                20 => c.pit_loop = int(&mut r)?,
                21 => c.start = int(&mut r)?,
                22 => c.pit_lane_start_trigger = int(&mut r)?,
                23 => c.pit_lane_mapping = r.array(zero, pit_mapping)?,
                TRACK_INCIDENTS => c.track_incidents = track_incidents(&mut r, zero)?,
                INCIDENTS if zero => {}
                INCIDENTS => {
                    r.i32()?;
                    let n = r.count()?;
                    for _ in 0..n {
                        let key = r.i32()?;
                        let mut flags = [0; INCIDENT_FLAGS];
                        for (f, is_zero) in header(&mut r)? {
                            if f >= INCIDENT_FLAGS {
                                return Err(unknown("incident flags", f));
                            }
                            if !is_zero {
                                flags[f] = r.u8()?;
                            }
                        }
                        c.incidents.push((key, flags));
                    }
                }
                _ => return Err(unknown("race line", k)),
            }
        }
        c.tail = data[tail_at.unwrap_or(r.pos)..].to_vec();
        let (t, p) = (c.track_nodes, c.pit_nodes);
        if t < 3 || p < 2 || (t + p) as usize != c.nodes.len() {
            return Err(Error::Other(format!(
                "the race line has {} nodes, not the {t} track and {p} pit nodes it counts",
                c.nodes.len()
            )));
        }
        Ok(c)
    }

    /// The component's bytes, every field written out.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let present: Vec<usize> = (0..=TRACK_INCIDENTS)
            .chain(self.tail_properties.iter().copied())
            .collect();
        put_header(&mut out, &present);
        let array = |out: &mut Vec<u8>, n: usize| out.extend_from_slice(&(n as i32).to_le_bytes());
        let int = |out: &mut Vec<u8>, v: i32| out.extend_from_slice(&v.to_le_bytes());
        let f32s = |out: &mut Vec<u8>, v: f32| out.extend_from_slice(&v.to_le_bytes());
        let positions = |out: &mut Vec<u8>, ps: &[Position]| {
            array(out, ps.len());
            for p in ps {
                put_header(out, &[0, 1, 2]);
                int(out, p.node);
                f32s(out, p.distance);
                f32s(out, p.off_line);
            }
        };
        array(&mut out, self.nodes.len());
        for n in &self.nodes {
            put_header(&mut out, &[0, 1, 2, 3, 4, 5, 6, 7]);
            for v in n.pos {
                out.extend_from_slice(&v.to_le_bytes());
            }
            f32s(&mut out, n.max_speed);
            out.extend_from_slice(&[n.node_type, n.corner_type, n.corner_number]);
            f32s(&mut out, n.dynamic_line_offset);
            int(&mut out, n.previous_edge);
            out.push(n.high_risk_kerb);
        }
        array(&mut out, self.edges.len());
        for e in &self.edges {
            put_header(&mut out, &[0, 1, 2, 3, 4]);
            put_header(&mut out, &[0, 1]);
            f32s(&mut out, e.inside);
            f32s(&mut out, e.outside);
            put_header(&mut out, &[0, 1, 2, 3]);
            f32s(&mut out, e.inside_offset);
            f32s(&mut out, e.outside_offset);
            out.extend_from_slice(&[e.inside_type, e.outside_type]);
            int(&mut out, e.node);
            f32s(&mut out, e.distance);
            f32s(&mut out, e.off_line);
        }
        int(&mut out, self.last_race_edge);
        for ps in [
            &self.pit_stops,
            &self.pit_lane_red_flags,
            &self.garages,
            &self.grid,
            &self.drs_detection,
            &self.drs_start,
            &self.drs_end,
            &self.sectors,
            &self.marshal_sectors,
            &self.safety_car,
            &self.pit_lane_starts,
        ] {
            positions(&mut out, ps);
        }
        int(&mut out, self.track_nodes);
        int(&mut out, self.pit_nodes);
        out.push(self.corners);
        for v in [
            self.pit_entrance,
            self.pit_exit,
            self.finish,
            self.pit_loop,
            self.start,
            self.pit_lane_start_trigger,
        ] {
            int(&mut out, v);
        }
        array(&mut out, self.pit_lane_mapping.len());
        for m in &self.pit_lane_mapping {
            put_header(&mut out, &[0, 1, 2, 3, 4, 5]);
            int(&mut out, m.pit_node);
            int(&mut out, m.track_node);
            f32s(&mut out, m.pit_distance);
            f32s(&mut out, m.track_distance);
            f32s(&mut out, m.off_track);
            out.push(m.intersect);
        }
        int(&mut out, 0);
        array(&mut out, self.incidents.len());
        let flags: Vec<usize> = (0..INCIDENT_FLAGS).collect();
        for (key, f) in &self.incidents {
            int(&mut out, *key);
            put_header(&mut out, &flags);
            out.extend_from_slice(f);
        }
        let kinds: Vec<usize> = (0..=INCIDENT_KINDS).collect();
        put_header(&mut out, &kinds);
        for (minor, any) in self.track_incidents.minor.iter().zip(&self.track_incidents.any) {
            put_header(&mut out, &[0, 1]);
            out.extend_from_slice(&[*minor, *any]);
        }
        out.extend_from_slice(&self.track_incidents.high_risk_kerbs.to_le_bytes());
        out.extend_from_slice(&self.tail);
        out
    }

    /// The incident totals the incidents map and the nodes add up to, which the race sim keeps beside them.
    pub fn count_incidents(&self) -> TrackIncidents {
        let mut out = TrackIncidents {
            high_risk_kerbs: self.nodes.iter().filter(|n| n.high_risk_kerb != 0).count() as u32,
            ..TrackIncidents::default()
        };
        for (_, flags) in &self.incidents {
            for (k, &severity) in flags[1..].iter().enumerate() {
                out.minor[k] = out.minor[k].saturating_add(u8::from(severity == 1));
                out.any[k] = out.any[k].saturating_add(u8::from(severity != 0));
            }
        }
        out
    }

    /// Leaves out the barriers and the component's own placement, for a line that runs elsewhere in the level than
    /// the one it was read from: `BarrierSplines` becomes empty (as in a Sepang mod that races), and the properties
    /// after it, the component's relative location, rotation and scale, go, so its points are where they are in the
    /// level. The dynamic line settings before the barriers stay. A line made in code, with nothing after its
    /// incident totals, is left as it is.
    pub fn without_barriers(&mut self) -> Result<()> {
        if self.tail.is_empty() {
            return Ok(());
        }
        let mut tail = Vec::new();
        let mut properties = Vec::new();
        for &k in self.tail_properties.iter().take_while(|&&k| k < BARRIER_SPLINES) {
            let size = before_barriers(k).ok_or_else(|| {
                Error::Other(format!(
                    "the race line's property {k} comes before its barriers, and this does not know its size"
                ))
            })?;
            let bytes = self
                .tail
                .get(tail.len()..tail.len() + size)
                .ok_or_else(|| Error::Other(format!("the race line ends inside its property {k}")))?;
            tail.extend_from_slice(bytes);
            properties.push(k);
        }
        if self.tail.len() < tail.len() + TRAILER {
            return Err(Error::Other("the race line ends before its barriers".into()));
        }
        tail.extend_from_slice(&0i32.to_le_bytes());
        tail.extend_from_slice(&self.tail[self.tail.len() - TRAILER..]);
        properties.push(BARRIER_SPLINES);
        self.tail = tail;
        self.tail_properties = properties;
        Ok(())
    }

    /// The `n`th node's lap or pit lane: the first `track_nodes` are the lap.
    pub fn is_pit(&self, n: usize) -> bool {
        n >= self.track_nodes as usize
    }
}
