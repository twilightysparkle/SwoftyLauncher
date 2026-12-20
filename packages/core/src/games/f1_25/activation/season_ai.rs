use std::path::PathBuf;

use swofty_formats::erp::{ErpFile, Packer, Resource, ZSTD_LEVEL};
use swofty_formats::pkg::{Node, Pkg, Val, Value, is_pkg};

use crate::Result;
use crate::games::f1_25::erp::pack::set_fragment_at;

/// The AI folders of the game's own 2025 teams: the donors an addon's own folder is built from.
pub const STOCK_TEAMS: &[&str] = &[
    "ferrari",
    "williams",
    "lotus",
    "mclaren",
    "mercedes",
    "redbull",
    "force_india",
    "sauber",
    "toro_rosso",
    "haas",
    "gm_cadillac",
    "myteam_ferrari",
    "myteam_honda",
    "myteam_mercedes",
    "myteam_redbull",
    "myteam_renault",
];

const CAR_TABLES: [&str; 4] = ["acpd", "brpd", "crpd", "thpd"];
const SPACING: f32 = 5.0;
const BIN: f32 = 5.0;
const BINS: usize = 28;
const MIN_PER_BIN: usize = 3;
const FP32: [u8; 4] = *b"fp32";

/// A track the season ships AI data for that the game has its own 2025 data for too: the pair shows how the
/// season's cars differ from the 2025 ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub track: String,
    pub season: PathBuf,
    pub stock: Vec<(String, PathBuf)>,
}

/// The AI team of an addon's own folder with the references to scale its data on an added track from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeasonAi {
    pub package: String,
    pub team: String,
    pub refs: Vec<Reference>,
}

fn f32_of(v: &Val) -> Option<f32> {
    match (&v.value, v.ty) {
        (Value::Raw(b), FP32) if b.len() >= 4 => Some(f32::from_le_bytes(b[..4].try_into().ok()?)),
        _ => None,
    }
}

fn floats(node: &Node) -> Option<Vec<f32>> {
    node.as_arr()?
        .items
        .iter()
        .map(|n| n.as_val().and_then(f32_of))
        .collect()
}

fn put_floats(node: &mut Node, values: &[f32]) -> Option<()> {
    let items = &mut node.as_arr_mut()?.items;
    if items.len() != values.len() {
        return None;
    }
    for (n, v) in items.iter_mut().zip(values) {
        let val = n.as_val_mut()?;
        if val.ty != FP32 {
            return None;
        }
        val.value = Value::Raw(v.to_le_bytes().to_vec());
    }
    Some(())
}

fn sets(pkg: &Pkg) -> Option<&[Node]> {
    Some(&pkg.root.as_obj()?.get("sampleSetList")?.as_arr()?.items)
}

fn sets_mut(pkg: &mut Pkg) -> Option<&mut Vec<Node>> {
    Some(
        &mut pkg
            .root
            .as_obj_mut()?
            .get_mut("sampleSetList")?
            .as_arr_mut()?
            .items,
    )
}

fn field<'a>(set: &'a Node, key: &str) -> Option<&'a Node> {
    set.as_obj()?.get(key)
}

fn same_axes(a: &Node, b: &Node) -> bool {
    let key = |s: &Node, k: &str| match field(s, k) {
        Some(Node::Val(v)) => Some(v.value.clone()),
        _ => None,
    };
    ["grip", "weather_tyre"].iter().all(|k| key(a, k) == key(b, k))
}

pub fn variation(pkg: &Pkg) -> Option<String> {
    Some(
        pkg.root
            .as_obj()?
            .get("variation")?
            .as_val()?
            .as_str()?
            .to_owned(),
    )
}

/// The season's corner speeds on an added track: the season's own table at the reference track with each speed
/// scaled by how much faster the added track's 2025 table is than the 2025 table at the reference. The cars'
/// corner speed ratio to the 2025 cars doesn't depend on the track, only on the downforce level, so the 2025
/// table of any track carries the track's corners into the season's cars. None when the three tables don't
/// have the same sample sets.
pub fn rescale_corners(added: &Pkg, season: &Pkg, stock: &Pkg) -> Option<Pkg> {
    let (a, s, r) = (sets(added)?, sets(season)?, sets(stock)?);
    if a.len() != s.len() || s.len() != r.len() {
        return None;
    }
    let mut out = season.clone();
    let target = sets_mut(&mut out)?;
    for (i, node) in target.iter_mut().enumerate() {
        if !same_axes(&a[i], &r[i]) || !same_axes(&s[i], &r[i]) {
            return None;
        }
        let speeds = |set: &Node| floats(field(set, "speedList")?);
        let (va, vs, vr) = (speeds(&a[i])?, speeds(&s[i])?, speeds(&r[i])?);
        if va.len() != vs.len() || vs.len() != vr.len() {
            return None;
        }
        let scaled: Vec<f32> = (0..vs.len())
            .map(|j| match vr[j] > 0.0 {
                true => vs[j] * va[j] / vr[j],
                false => vs[j],
            })
            .collect();
        put_floats(node.as_obj_mut()?.get_mut("speedList")?, &scaled)?;
    }
    Some(out)
}

#[derive(Debug, Clone, PartialEq)]
pub struct VpSet {
    head: [u8; 32],
    times: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VpBlock {
    version: u32,
    hash: u32,
    sets: Vec<VpSet>,
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

pub fn parse_vp(data: &[u8]) -> Option<Vec<VpBlock>> {
    let mut blocks = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let (version, hash, n) = (
            u32_at(data, at)?,
            u32_at(data, at + 4)?,
            u32_at(data, at + 8)? as usize,
        );
        at += 12;
        let mut sets = Vec::with_capacity(n);
        for _ in 0..n {
            let head: [u8; 32] = data.get(at..at + 32)?.try_into().ok()?;
            let count = u32_at(data, at + 28)? as usize;
            at += 32;
            let raw = data.get(at..at + 4 * count)?;
            let times = raw
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes(c.try_into().expect("4 bytes")))
                .collect();
            at += 4 * count;
            sets.push(VpSet { head, times });
        }
        blocks.push(VpBlock { version, hash, sets });
    }
    Some(blocks)
}

pub fn write_vp(blocks: &[VpBlock]) -> Vec<u8> {
    let mut out = Vec::new();
    for b in blocks {
        out.extend(b.version.to_le_bytes());
        out.extend(b.hash.to_le_bytes());
        out.extend((b.sets.len() as u32).to_le_bytes());
        for s in &b.sets {
            let mut head = s.head;
            head[28..32].copy_from_slice(&(s.times.len() as u32).to_le_bytes());
            out.extend(head);
            for t in &s.times {
                out.extend(t.to_le_bytes());
            }
        }
    }
    out
}

/// What a set is for besides its place on the difficulty and mass axes, which each track tunes for itself:
/// the flag, engine efficiency, mode and grip.
fn axes(set: &VpSet) -> [u8; 20] {
    let mut key = [0; 20];
    key[..8].copy_from_slice(&set.head[..8]);
    key[8..16].copy_from_slice(&set.head[12..20]);
    key[16..].copy_from_slice(&set.head[24..28]);
    key
}

fn lap_speeds(times: &[f32]) -> Vec<f32> {
    times
        .windows(2)
        .map(|w| match w[1] > w[0] {
            true => SPACING / (w[1] - w[0]),
            false => 0.0,
        })
        .collect()
}

/// How much faster or slower the season's cars drive than the 2025 ones at a given 2025 speed, in `BIN` wide
/// steps of speed, from a lap of each at the reference track.
fn speed_ratio(stock: &[f32], season: &[f32]) -> Vec<(f32, f32)> {
    let (sa, ss) = (lap_speeds(stock), lap_speeds(season));
    let mut sum = [0.0f64; BINS];
    let mut count = [0usize; BINS];
    for (a, s) in sa.iter().zip(&ss) {
        if *a <= 0.0 || *s <= 0.0 {
            continue;
        }
        let bin = ((*a / BIN) as usize).min(BINS - 1);
        sum[bin] += (*s / *a) as f64;
        count[bin] += 1;
    }
    (0..BINS)
        .filter(|b| count[*b] >= MIN_PER_BIN)
        .map(|b| ((b as f32 + 0.5) * BIN, (sum[b] / count[b] as f64) as f32))
        .collect()
}

fn ratio_at(curve: &[(f32, f32)], speed: f32) -> f32 {
    let Some(((x0, y0), (x1, y1))) = curve.first().copied().zip(curve.last().copied()) else {
        return 1.0;
    };
    if speed <= x0 {
        return y0;
    }
    if speed >= x1 {
        return y1;
    }
    let i = curve.partition_point(|(x, _)| *x <= speed);
    let ((xa, ya), (xb, yb)) = (curve[i - 1], curve[i]);
    ya + (yb - ya) * (speed - xa) / (xb - xa)
}

/// The season's velocity profile on an added track: each set's lap along the added track's 2025 profile with its
/// speeds scaled by the season-to-2025 speed ratio the reference track shows for that set, under the season's
/// own masses and the added track's own difficulty axis. None when the three profiles don't have the same sets.
pub fn rescale_vp(added: &[u8], season: &[u8], stock: &[u8]) -> Option<Vec<u8>> {
    let (added, season, stock) = (parse_vp(added)?, parse_vp(season)?, parse_vp(stock)?);
    if added.len() != season.len() || season.len() != stock.len() || added.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(added.len());
    for ((a, s), r) in added.iter().zip(&season).zip(&stock) {
        if a.sets.len() != s.sets.len() || s.sets.len() != r.sets.len() {
            return None;
        }
        let mut block = VpBlock {
            version: a.version,
            hash: a.hash,
            sets: Vec::with_capacity(a.sets.len()),
        };
        for ((sa, ss), sr) in a.sets.iter().zip(&s.sets).zip(&r.sets) {
            if axes(sa) != axes(sr) || axes(ss) != axes(sr) || sa.times.is_empty() {
                return None;
            }
            let curve = speed_ratio(&sr.times, &ss.times);
            if curve.is_empty() {
                return None;
            }
            let mut times = Vec::with_capacity(sa.times.len());
            let mut t = sa.times[0];
            times.push(t);
            for speed in lap_speeds(&sa.times) {
                let scaled = match speed > 0.0 {
                    true => (speed * ratio_at(&curve, speed).clamp(0.5, 1.5)).max(0.1),
                    false => 0.1,
                };
                t += SPACING / scaled;
                times.push(t);
            }
            let mut head = ss.head;
            head[8..12].copy_from_slice(&sa.head[8..12]);
            block.sets.push(VpSet { head, times });
        }
        out.push(block);
    }
    Some(write_vp(&out))
}

fn named<'a>(file: &'a ErpFile, ext: &str) -> Option<&'a Resource> {
    let end = format!(".{ext}");
    file.erp.resources.iter().find(|r| r.name.ends_with(&end))
}

fn data_of(file: &ErpFile, ext: &str) -> Option<Vec<u8>> {
    file.load(named(file, ext)?).ok()?.fragments.first()?.data().ok()
}

fn pkg_of(file: &ErpFile, ext: &str) -> Option<Pkg> {
    let data = data_of(file, ext)?;
    is_pkg(&data).then(|| Pkg::parse(&data).ok()).flatten()
}

fn stock_donor(reference: &ErpFile, r: &Reference, from: &str) -> Option<ErpFile> {
    let brake = data_of(reference, "brakelinesettings")?;
    let first = r.stock.iter().filter(|(t, _)| t == from);
    let rest = r.stock.iter().filter(|(t, _)| t != from);
    first.chain(rest).find_map(|(_, path)| {
        let file = ErpFile::open(path).ok()?;
        (data_of(&file, "brakelinesettings")? == brake).then_some(file)
    })
}

struct Scaled {
    tables: Vec<(&'static str, Vec<u8>)>,
    copd: Vec<u8>,
    vp: Vec<u8>,
}

fn scale_from(resources: &[Resource], r: &Reference, from: &str) -> Option<Scaled> {
    let find = |ext: &str| {
        let end = format!(".{ext}");
        resources.iter().find(|x| x.name.ends_with(&end))
    };
    let added = |ext: &str| find(ext)?.fragments.first()?.data().ok();
    let added_acpd = Pkg::parse(&added("acpd")?).ok()?;
    let season = ErpFile::open(&r.season).ok()?;
    let season_acpd = pkg_of(&season, "acpd")?;
    if variation(&added_acpd)? != variation(&season_acpd)? {
        return None;
    }
    let stock = stock_donor(&season, r, from)?;
    let copd = rescale_corners(
        &Pkg::parse(&added("copd")?).ok()?,
        &pkg_of(&season, "copd")?,
        &pkg_of(&stock, "copd")?,
    )?;
    let vp = rescale_vp(
        &added("vp_times")?,
        &data_of(&season, "vp_times")?,
        &data_of(&stock, "vp_times")?,
    )?;
    let tables = CAR_TABLES
        .iter()
        .map(|ext| Some((*ext, data_of(&season, ext)?)))
        .collect::<Option<Vec<_>>>()?;
    Some(Scaled {
        tables,
        copd: copd.to_bytes().ok()?,
        vp,
    })
}

/// Gives the AI data an added track's 2025 stand-in `resources` hold for a season team the season's own pace:
/// the season's car tables of the same downforce level, corner speeds and velocity profile scaled from the
/// 2025 data. Returns the reference track it took them from, or None when no reference fits and the data
/// stays at 2025 pace.
pub fn apply(
    resources: &mut [Resource],
    team: &SeasonAi,
    from: &str,
    packer: &Packer,
) -> Result<Option<String>> {
    let mut refs: Vec<&Reference> = team.refs.iter().collect();
    refs.sort_by(|a, b| a.track.cmp(&b.track));
    for r in refs {
        let Some(scaled) = scale_from(resources, r, from) else {
            continue;
        };
        let mut set = |ext: &str, data: &[u8]| -> Result<bool> {
            let end = format!(".{ext}");
            match resources.iter_mut().find(|x| x.name.ends_with(&end)) {
                Some(res) => set_fragment_at(packer, res, 0, data, ZSTD_LEVEL).map(|()| true),
                None => Ok(false),
            }
        };
        for (ext, data) in &scaled.tables {
            set(ext, data)?;
        }
        set("copd", &scaled.copd)?;
        set("vp_times", &scaled.vp)?;
        return Ok(Some(r.track.clone()));
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
