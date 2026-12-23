use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use swofty_formats::bxml::{Document, Element};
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

/// The AI data tried when no 2025 original fits: a season whose AI data is built from the game's 2026 cars' has
/// their sample sets, which the 2025 data doesn't line up with.
pub const LATER_AI: &str = "f1_2026_vehicle_package";

/// How far a corner's brake line modifier may be from the game's for the game's data to still count as the
/// original of a season's.
const MODIFIER_LIMIT: f32 = 0.05;
const CAR_TABLES: [&str; 4] = ["acpd", "brpd", "crpd", "thpd"];
const SPACING: f32 = 5.0;
const BIN: f32 = 5.0;
const BINS: usize = 28;
const MIN_PER_BIN: usize = 3;
const FP32: [u8; 4] = *b"fp32";
/// The zstd level of a scaled velocity profile, one of several MB for every team on every added track:
/// level 19 takes over thirty times as long for a frame under 1% smaller.
const VP_LEVEL: i32 = 3;

/// A track the season ships AI data for that the game has its own 2025 data for too: the pair shows how the
/// season's cars differ from the 2025 ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub track: String,
    pub season: PathBuf,
    pub stock: Vec<(String, Original)>,
}

/// One of the game's own AI archives. Its clones share what was read from it, so a build that tries many
/// teams against it opens it once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Original {
    pub path: PathBuf,
    read: Arc<Opened>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Opened {
    brake: OnceLock<Vec<u8>>,
    tables: OnceLock<Tables>,
}

/// What a season's data is compared with, read only from an archive whose brake lines matched.
#[derive(Debug, PartialEq, Eq)]
struct Tables {
    copd: Option<Vec<u8>>,
    vp: Option<Vec<u8>>,
}

impl Original {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            read: Arc::default(),
        }
    }

    /// The archive's tables, when `same` takes its brake lines for those of `brake`.
    fn matching(&self, brake: &[u8], same: SameBrakeLines) -> Option<&Tables> {
        let mut file = None;
        let own = match self.read.brake.get() {
            Some(own) => own,
            None => {
                let opened = file.insert(ErpFile::open(&self.path).ok()?);
                let own = data_of(opened, "brakelinesettings")?;
                self.read.brake.get_or_init(|| own)
            }
        };
        if !same(brake, own) {
            return None;
        }
        if let Some(tables) = self.read.tables.get() {
            return Some(tables);
        }
        let file = match file {
            Some(file) => file,
            None => ErpFile::open(&self.path).ok()?,
        };
        let tables = Tables {
            copd: data_of(&file, "copd"),
            vp: data_of(&file, "vp_times"),
        };
        Some(self.read.tables.get_or_init(|| tables))
    }
}

/// The AI team of an addon's own folder with the references to scale its data on an added track from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeasonAi {
    pub package: String,
    pub team: String,
    pub refs: Vec<Reference>,
    /// The same pairs against the game's [`LATER_AI`] data.
    pub later: Vec<Reference>,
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
    corners(added, season, stock, false)
}

/// [`rescale_corners`], reading an added table with another number of corner radii at the season's radii when
/// `resample` is set: an older track's tables have more of them than the game's.
fn corners(added: &Pkg, season: &Pkg, stock: &Pkg, resample: bool) -> Option<Pkg> {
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
        let (mut va, vs, vr) = (speeds(&a[i])?, speeds(&s[i])?, speeds(&r[i])?);
        if resample && va.len() != vs.len() {
            let radii = |set: &Node| floats(field(set, "distanceList")?);
            let (from, to) = (radii(&a[i])?, radii(&s[i])?);
            if from.len() != va.len() || to.len() != vs.len() {
                return None;
            }
            let curve: Vec<(f32, f32)> = from.into_iter().zip(va).collect();
            va = to.iter().map(|radius| ratio_at(&curve, *radius)).collect();
        }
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
/// the flag, whether the engine runs above its base efficiency, the mode and grip. How far above it runs is
/// the team's own number (1.2179 for Sauber, 1.229 for Lotus), and an added track's stand-in is often another
/// team's data than the one the season's data was made from.
fn axes(set: &VpSet) -> [u8; 20] {
    let mut key = [0; 20];
    key[..4].copy_from_slice(&set.head[..4]);
    key[4] = u8::from(set.head[4..8] != 1.0f32.to_le_bytes());
    key[8..16].copy_from_slice(&set.head[12..20]);
    key[16..].copy_from_slice(&set.head[24..28]);
    key
}

fn lap_speeds(times: &[f32], spacing: f32) -> Vec<f32> {
    times
        .windows(2)
        .map(|w| match w[1] > w[0] {
            true => spacing / (w[1] - w[0]),
            false => 0.0,
        })
        .collect()
}

/// The metres between two times of an added track's lap of `len` times (the first at 0) when the lap is
/// `lap_metres` long: a stock track steps every `SPACING` metres, a long added track may step further (it has
/// about as many steps as a stock lap), and its speeds, which pick the ratio, must be its true ones.
fn spacing_of(len: usize, lap_metres: Option<f32>) -> f32 {
    match lap_metres {
        Some(m) if m > 0.0 && len > 1 => m / (len - 1) as f32,
        _ => SPACING,
    }
}

/// How much faster or slower the season's cars drive than the 2025 ones at a given 2025 speed, in `BIN` wide
/// steps of speed, from a lap of each at the reference track.
fn speed_ratio(stock: &[f32], season: &[f32]) -> Vec<(f32, f32)> {
    let (sa, ss) = (lap_speeds(stock, SPACING), lap_speeds(season, SPACING));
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
/// own masses and the added track's own difficulty axis. The added track's longest sets are its laps, which
/// step `lap_metres` / steps apart when its length is known; its shorter ones (the pit lane) and the
/// references step every `SPACING` metres. None when the three profiles don't have the same sets.
pub fn rescale_vp(added: &[u8], season: &[u8], stock: &[u8], lap_metres: Option<f32>) -> Option<Vec<u8>> {
    let (added, season, stock) = (parse_vp(added)?, parse_vp(season)?, parse_vp(stock)?);
    if added.len() != season.len() || season.len() != stock.len() || added.is_empty() {
        return None;
    }
    let lap_len = added.iter().flat_map(|b| &b.sets).map(|s| s.times.len()).max()?;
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
            let spacing = match sa.times.len() == lap_len {
                true => spacing_of(lap_len, lap_metres),
                false => SPACING,
            };
            let mut times = Vec::with_capacity(sa.times.len());
            let mut t = sa.times[0];
            times.push(t);
            for speed in lap_speeds(&sa.times, spacing) {
                let scaled = match speed > 0.0 {
                    true => (speed * ratio_at(&curve, speed).clamp(0.5, 1.5)).max(0.1),
                    false => 0.1,
                };
                t += spacing / scaled;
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

fn pkg_from(data: &[u8]) -> Option<Pkg> {
    is_pkg(data).then(|| Pkg::parse(data).ok()).flatten()
}

fn pkg_of(file: &ErpFile, ext: &str) -> Option<Pkg> {
    pkg_from(&data_of(file, ext)?)
}

type SameBrakeLines = fn(&[u8], &[u8]) -> bool;

fn close(a: &[u8], b: &[u8]) -> bool {
    let number = |v: &[u8]| std::str::from_utf8(v).ok()?.trim().parse::<f32>().ok();
    matches!((number(a), number(b)), (Some(x), Some(y)) if y > 0.0 && (x / y - 1.0).abs() <= MODIFIER_LIMIT)
}

fn alike(a: &Element, b: &Element, in_modifiers: bool) -> bool {
    let in_modifiers = in_modifiers || a.name == b"curvature_modifiers";
    a.kind == b.kind
        && a.name == b.name
        && a.attrs.len() == b.attrs.len()
        && a.children.len() == b.children.len()
        && a.attrs.iter().zip(&b.attrs).all(|((key, v), (other, w))| {
            key == other && (v == w || (in_modifiers && key == b"modifier" && close(v, w)))
        })
        && a.children
            .iter()
            .zip(&b.children)
            .all(|(c, d)| alike(c, d, in_modifiers))
}

/// Whether two brake line settings are the same but for corner modifiers within [`MODIFIER_LIMIT`].
fn near_brake_lines(season: &[u8], stock: &[u8]) -> bool {
    season == stock
        || matches!(
            (Document::parse(season), Document::parse(stock)),
            (Ok(a), Ok(b)) if alike(&a.root, &b.root, false)
        )
}

fn stock_donor<'a>(
    reference: &ErpFile,
    r: &'a Reference,
    from: &str,
    same: SameBrakeLines,
) -> Option<&'a Tables> {
    let brake = data_of(reference, "brakelinesettings")?;
    let first = r.stock.iter().filter(|(t, _)| t == from);
    let rest = r.stock.iter().filter(|(t, _)| t != from);
    first
        .chain(rest)
        .find_map(|(_, original)| original.matching(&brake, same))
}

struct Scaled {
    tables: Vec<(&'static str, Vec<u8>)>,
    copd: Vec<u8>,
    vp: Vec<u8>,
}

/// How closely a reference has to match: the data of the game's own year matches exactly.
#[derive(Clone, Copy)]
struct Fit {
    same_brake_lines: SameBrakeLines,
    resample_corners: bool,
}

fn scale_from(
    resources: &[Resource],
    r: &Reference,
    from: &str,
    lap_metres: Option<f32>,
    fit: Fit,
) -> Option<Scaled> {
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
    let stock = stock_donor(&season, r, from, fit.same_brake_lines)?;
    let copd = corners(
        &Pkg::parse(&added("copd")?).ok()?,
        &pkg_of(&season, "copd")?,
        &pkg_from(stock.copd.as_deref()?)?,
        fit.resample_corners,
    )?;
    let vp = rescale_vp(
        &added("vp_times")?,
        &data_of(&season, "vp_times")?,
        stock.vp.as_deref()?,
        lap_metres,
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
/// 2025 data. `lap_metres` is the added track's lap length, when known. Returns the reference track it took
/// them from, or None when no reference fits and the data stays at 2025 pace.
pub fn apply(
    resources: &mut [Resource],
    team: &SeasonAi,
    from: &str,
    lap_metres: Option<f32>,
    packer: &Packer,
) -> Result<Option<String>> {
    let fit = Fit {
        same_brake_lines: |a, b| a == b,
        resample_corners: false,
    };
    apply_refs(resources, &team.refs, from, lap_metres, packer, fit)
}

/// [`apply`] for the track's [`LATER_AI`] stand-in, whose originals may differ in their corner modifiers and
/// whose corner tables may have another number of radii.
pub fn apply_later(
    resources: &mut [Resource],
    team: &SeasonAi,
    from: &str,
    lap_metres: Option<f32>,
    packer: &Packer,
) -> Result<Option<String>> {
    let fit = Fit {
        same_brake_lines: near_brake_lines,
        resample_corners: true,
    };
    apply_refs(resources, &team.later, from, lap_metres, packer, fit)
}

fn apply_refs(
    resources: &mut [Resource],
    refs: &[Reference],
    from: &str,
    lap_metres: Option<f32>,
    packer: &Packer,
    fit: Fit,
) -> Result<Option<String>> {
    let mut refs: Vec<&Reference> = refs.iter().collect();
    refs.sort_by(|a, b| a.track.cmp(&b.track));
    for r in refs {
        let Some(scaled) = scale_from(resources, r, from, lap_metres, fit) else {
            continue;
        };
        let mut set = |ext: &str, data: &[u8], level: i32| -> Result<bool> {
            let end = format!(".{ext}");
            match resources.iter_mut().find(|x| x.name.ends_with(&end)) {
                Some(res) => set_fragment_at(packer, res, 0, data, level).map(|()| true),
                None => Ok(false),
            }
        };
        for (ext, data) in &scaled.tables {
            set(ext, data, ZSTD_LEVEL)?;
        }
        set("copd", &scaled.copd, ZSTD_LEVEL)?;
        set("vp_times", &scaled.vp, VP_LEVEL)?;
        return Ok(Some(r.track.clone()));
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
