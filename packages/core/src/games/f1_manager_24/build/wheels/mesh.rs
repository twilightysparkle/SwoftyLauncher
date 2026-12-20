//! The stock wheel meshes reshaped in place. A cooked static mesh keeps each LOD's vertex positions, tangent frames and
//! UVs in buffers of their own, so a rim and tyre of other proportions is a rewrite of the position buffer and of the
//! tangent frames in the bytes that are already there: the vertex count, the index buffers and the UVs stay, which
//! keeps the tyre's compound band, logos, wear and wet or inter textures where they were. The mesh's bounds follow.

use super::Remap;

/// The axis a wheel mesh spins about, as the plane its radius lies in: the tyres' hub axis is y, the blur cups' is z.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hub {
    Y,
    Z,
}

impl Hub {
    fn plane(self) -> (usize, usize, usize) {
        match self {
            Hub::Y => (0, 2, 1),
            Hub::Z => (0, 1, 2),
        }
    }
}

/// One LOD's vertex buffers inside an export: where its positions and tangent frames start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lod {
    pub vertices: usize,
    pub(super) positions: usize,
    pub(super) tangents: usize,
    pub(super) high_precision: bool,
}

const POSITION_STRIDE: u32 = 12;
const MAX_VERTICES: u32 = 5_000_000;
const MAX_EXTENT: f32 = 5000.0;

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The position buffer at `at`, when one starts there: `[12, count, 12, count]` and then `count` finite vertices.
fn lod_at(data: &[u8], at: usize) -> Option<Lod> {
    let (stride, count) = (u32_at(data, at)?, u32_at(data, at + 4)?);
    if stride != POSITION_STRIDE
        || u32_at(data, at + 8)? != stride
        || u32_at(data, at + 12)? != count
        || !(3..MAX_VERTICES).contains(&count)
    {
        return None;
    }
    let vertices = count as usize;
    let positions = at + 16;
    let end = positions + 12 * vertices;
    let floats = data.get(positions..end)?;
    let sane = floats.chunks_exact(4).all(|c| {
        let v = f32::from_le_bytes(c.try_into().expect("4 bytes"));
        v.is_finite() && v.abs() < MAX_EXTENT
    });
    if !sane {
        return None;
    }
    let header = end + 2;
    let (texcoords, count_again, _, high) = (
        u32_at(data, header)?,
        u32_at(data, header + 4)?,
        u32_at(data, header + 8)?,
        u32_at(data, header + 12)?,
    );
    let (stride, tangent_count) = (u32_at(data, header + 16)?, u32_at(data, header + 20)?);
    let high_precision = high != 0;
    let expected = if high_precision { 16 } else { 8 };
    if texcoords == 0 || count_again != count || tangent_count != count || stride != expected {
        return None;
    }
    let tangents = header + 24;
    data.get(tangents..tangents + expected as usize * vertices)?;
    Some(Lod {
        vertices,
        positions,
        tangents,
        high_precision,
    })
}

/// Every LOD's buffers in `data`, in the order they are stored.
pub fn lods(data: &[u8]) -> Vec<Lod> {
    let marker = POSITION_STRIDE.to_le_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at + 16 <= data.len() {
        if data[at..at + 4] != marker {
            at += 1;
            continue;
        }
        match lod_at(data, at) {
            Some(lod) => {
                at = lod.positions + 12 * lod.vertices;
                found.push(lod);
            }
            None => at += 4,
        }
    }
    found
}

pub fn position(data: &[u8], lod: &Lod, v: usize) -> [f32; 3] {
    let at = lod.positions + 12 * v;
    std::array::from_fn(|i| f32::from_le_bytes(data[at + 4 * i..at + 4 * i + 4].try_into().expect("4 bytes")))
}

fn put_position(data: &mut [u8], lod: &Lod, v: usize, p: [f32; 3]) {
    let at = lod.positions + 12 * v;
    for (i, c) in p.iter().enumerate() {
        data[at + 4 * i..at + 4 * i + 4].copy_from_slice(&c.to_le_bytes());
    }
}

/// The LOD's vertex farthest from the hub axis: the tyre's radius.
pub fn radius(data: &[u8], lod: &Lod, hub: Hub) -> f64 {
    let (a, b, _) = hub.plane();
    (0..lod.vertices)
        .map(|v| {
            let p = position(data, lod, v);
            f64::from(p[a]).hypot(f64::from(p[b]))
        })
        .fold(0.0, f64::max)
}

pub fn decode(data: &[u8], lod: &Lod, v: usize, row: usize) -> [f32; 3] {
    if lod.high_precision {
        let at = lod.tangents + 16 * v + 8 * row;
        std::array::from_fn(|i| {
            f32::from(i16::from_le_bytes([data[at + 2 * i], data[at + 2 * i + 1]])) / 32767.0
        })
    } else {
        let at = lod.tangents + 8 * v + 4 * row;
        std::array::from_fn(|i| f32::from(data[at + i] as i8) / 127.0)
    }
}

pub(super) fn encode(data: &mut [u8], lod: &Lod, v: usize, row: usize, n: [f64; 3]) {
    if lod.high_precision {
        let at = lod.tangents + 16 * v + 8 * row;
        for (i, c) in n.iter().enumerate() {
            let q = (c * 32767.0).round_ties_even().clamp(-32767.0, 32767.0) as i16;
            data[at + 2 * i..at + 2 * i + 2].copy_from_slice(&q.to_le_bytes());
        }
    } else {
        let at = lod.tangents + 8 * v + 4 * row;
        for (i, c) in n.iter().enumerate() {
            data[at + i] = (c * 127.0).round_ties_even().clamp(-127.0, 127.0) as i8 as u8;
        }
    }
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let len = v.iter().map(|c| c * c).sum::<f64>().sqrt().max(1e-9);
    v.map(|c| c / len)
}

/// Reshapes one LOD: positions by the radial remap, normals by the inverse of its stretch and tangents by the stretch,
/// both along the radius and around it.
fn reshape(data: &mut [u8], lod: &Lod, remap: &Remap, hub: Hub) {
    let (a, b, axis) = hub.plane();
    for v in 0..lod.vertices {
        let p = position(data, lod, v).map(f64::from);
        let r = p[a].hypot(p[b]);
        let safe = r.max(1e-6);
        let (rx, rz) = (p[a] / safe, p[b] / safe);
        let moved = remap.radius(r);
        let mut q = p;
        q[a] = rx * moved;
        q[b] = rz * moved;
        put_position(data, lod, v, q.map(|c| c as f32));

        let ratio = if r > 1e-6 {
            moved / safe
        } else {
            remap.rim_to / remap.rim_from
        };
        let along = remap.slope(r);
        let split = |t: [f32; 3]| {
            let t = t.map(f64::from);
            (t[a] * rx + t[b] * rz, -t[a] * rz + t[b] * rx, t[axis])
        };
        let join = |radial: f64, around: f64, along_hub: f64| {
            let mut o = [0.0; 3];
            o[a] = radial * rx - around * rz;
            o[b] = radial * rz + around * rx;
            o[axis] = along_hub;
            unit(o)
        };
        let (nr, nt, na) = split(decode(data, lod, v, 1));
        let n2 = join(nr / along, nt / ratio, na);
        let (tr, tt, ta) = split(decode(data, lod, v, 0));
        let t = join(tr * along, tt * ratio, ta);
        let dot: f64 = t.iter().zip(&n2).map(|(x, y)| x * y).sum();
        let t2 = unit(std::array::from_fn(|i| t[i] - n2[i] * dot));
        encode(data, lod, v, 1, n2);
        encode(data, lod, v, 0, t2);
    }
}

/// How far a stock tyre's radius may be from the table's tread.
pub const RADIUS_SLACK: f64 = 0.2;

const BOUNDS_SIZE: usize = 56;
const BOUNDS_TOLERANCE: f64 = 1e-4;

/// A LOD's box and bounding sphere, the way the engine makes them from the points: the box, its centre and half size,
/// and the distance of the farthest point from the centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    min: [f64; 3],
    max: [f64; 3],
    origin: [f64; 3],
    extent: [f64; 3],
    radius: f64,
}

impl Bounds {
    pub fn of(data: &[u8], lod: &Lod) -> Self {
        let mut min = [f64::MAX; 3];
        let mut max = [f64::MIN; 3];
        let points: Vec<[f64; 3]> = (0..lod.vertices)
            .map(|v| position(data, lod, v).map(f64::from))
            .collect();
        for p in &points {
            for (i, c) in p.iter().enumerate() {
                min[i] = min[i].min(*c);
                max[i] = max[i].max(*c);
            }
        }
        let origin = std::array::from_fn(|i| (min[i] + max[i]) * 0.5);
        let extent = std::array::from_fn(|i| (max[i] - min[i]) * 0.5);
        let radius = points
            .iter()
            .map(|p| (0..3).map(|i| (p[i] - origin[i]).powi(2)).sum::<f64>())
            .fold(0.0, f64::max)
            .sqrt();
        Self {
            min,
            max,
            origin,
            extent,
            radius,
        }
    }

    pub fn sphere(&self) -> [f64; 7] {
        let [o, e] = [self.origin, self.extent];
        [o[0], o[1], o[2], e[0], e[1], e[2], self.radius]
    }

    pub fn cuboid(&self) -> [f64; 6] {
        let [lo, hi] = [self.min, self.max];
        [lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]]
    }
}

fn doubles<const N: usize>(data: &[u8], at: usize) -> Option<[f64; N]> {
    let raw = data.get(at..at + 8 * N)?;
    let mut out = [0.0; N];
    for (o, c) in out.iter_mut().zip(raw.chunks_exact(8)) {
        *o = f64::from_le_bytes(c.try_into().ok()?);
    }
    Some(out)
}

fn near(found: &[f64], want: &[f64]) -> bool {
    found
        .iter()
        .zip(want)
        .all(|(f, w)| (f - w).abs() < BOUNDS_TOLERANCE)
}

fn put_doubles(data: &mut [u8], at: usize, values: &[f64]) {
    for (i, v) in values.iter().enumerate() {
        data[at + 8 * i..at + 8 * i + 8].copy_from_slice(&v.to_le_bytes());
    }
}

/// Where in `data` the bounds `old` are stored: the bounds and sphere (the mesh's own and the render data's) and the
/// box the render data keeps, each by its values, which are those of the LOD0 vertices.
fn bounds_at(data: &[u8], old: &Bounds) -> (Vec<usize>, Vec<usize>) {
    let (sphere, cuboid) = (old.sphere(), old.cuboid());
    let (mut spheres, mut boxes) = (Vec::new(), Vec::new());
    for at in 0..data.len().saturating_sub(BOUNDS_SIZE) {
        if doubles::<7>(data, at).is_some_and(|f| near(&f, &sphere)) {
            spheres.push(at);
        }
        if doubles::<6>(data, at).is_some_and(|f| near(&f, &cuboid)) {
            boxes.push(at);
        }
    }
    (spheres, boxes)
}

/// How many bounds spheres and boxes a stock wheel mesh holds.
const SPHERES: usize = 2;
const BOXES: usize = 1;

/// `data`, one static mesh export, with every LOD reshaped by `remap` and the bounds that held the old LOD0's now
/// holding the new one's. The vertex counts must be `counts`, one per LOD, and the first LOD's radius `tread` (within
/// `slack`) unless the mesh is a blur cup (`tread` is `None`); anything else is not the stock mesh and is refused.
pub fn reshaped(
    data: &[u8],
    remap: &Remap,
    hub: Hub,
    counts: &[usize],
    tread: Option<f64>,
) -> Result<Vec<u8>, String> {
    let found = lods(data);
    let have: Vec<usize> = found.iter().map(|l| l.vertices).collect();
    if have != counts {
        return Err(format!(
            "its LODs have {have:?} vertices, not the {counts:?} of the game's mesh"
        ));
    }
    if let Some(tread) = tread {
        let top = radius(data, &found[0], hub);
        if (top - tread).abs() > RADIUS_SLACK {
            return Err(format!(
                "its tyre is {top:.2} cm across the hub axis, not the {tread:.2} of the game's mesh"
            ));
        }
    }
    let old = Bounds::of(data, &found[0]);
    let (spheres, boxes) = bounds_at(data, &old);
    if spheres.len() != SPHERES || boxes.len() != BOXES {
        return Err(format!(
            "it holds its bounds {} and {} times, not the {SPHERES} and {BOXES} of the game's mesh",
            spheres.len(),
            boxes.len()
        ));
    }
    let mut out = data.to_vec();
    for lod in &found {
        reshape(&mut out, lod, remap, hub);
    }
    let new = Bounds::of(&out, &found[0]);
    for at in spheres {
        put_doubles(&mut out, at, &new.sphere());
    }
    for at in boxes {
        put_doubles(&mut out, at, &new.cuboid());
    }
    debug_assert_eq!(out.len(), data.len());
    Ok(out)
}
