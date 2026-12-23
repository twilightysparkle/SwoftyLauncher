//! The DB Editor's pictures, read from the player's own copy of the game: staff faces, team logos, country flags and
//! track photos are UI textures in its IoStore containers. Nothing here ships with the launcher; a picture the copy doesn't have
//! falls back to initials and the team's colour on the page.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};

use swofty_formats::texture::{Codec, decode_pixels};
use swofty_formats::unreal::AesKey;
use swofty_formats::unreal::iostore::{ChunkId, ChunkKind, Container, package_id, package_name};
use swofty_formats::unreal::zen::Package;

use super::super::build::stock;
use super::super::tracks::SLOTS;
use super::db::{Db, sql};
use super::dress::Logo;
use super::names;
use crate::{Error, Result};

/// Where the game keeps its UI textures, in lowercase.
const UI: &str = "f1manager24/content/uitextures/";

/// The largest side of a face picture the page draws, in pixels.
pub const FACE_SIDE: u32 = 192;
/// The largest side of a logo or flag picture the page draws, in pixels.
pub const BADGE_SIDE: u32 = 96;
/// The largest side of a track photo the page draws, in pixels.
pub const PHOTO_SIDE: u32 = 320;

/// The largest logo file of a pack that is read, in bytes.
pub(super) const PACK_LOGO_BYTES: u64 = 8 * 1024 * 1024;
/// The longest side of a pack's logo that is shown, in pixels.
pub(super) const PACK_LOGO_SIDE: u32 = 2048;

const BULKDATA_UNUSED: u32 = 0x20;
const BULKDATA_FORCE_INLINE: u32 = 0x40;
const BULKDATA_SEPARATE_FILE: u32 = 0x100;
const BULKDATA_OPTIONAL: u32 = 0x800;
const BULKDATA_MEMORY_MAPPED: u32 = 0x1000;
const BULKDATA_SIZE_64BIT: u32 = 0x2000;
const BULKDATA_AT_END: u32 = 0x1;
const HAS_OPT_DATA: u32 = 1 << 30;

/// The logo each team of a new career has in the game's files, by TeamID.
const TEAM_LOGOS: &[(i64, &str)] = &[
    (1, "ferrari"),
    (2, "mclaren"),
    (3, "redbull"),
    (4, "mercedes"),
    (5, "alpine"),
    (6, "williams"),
    (7, "haas"),
    (8, "alphatauri"),
    (9, "alpharomeo"),
    (10, "astonmartin"),
    (11, "premaracing"),
    (12, "virtuosiracing"),
    (13, "carlin"),
    (14, "hitech"),
    (15, "artgrandprix"),
    (16, "mpmotorsport"),
    (17, "charouz"),
    (18, "dams"),
    (19, "camposracing"),
    (20, "vanamersfoortracing"),
    (21, "trident"),
    (22, "premaracing"),
    (23, "trident"),
    (24, "artgrandprix"),
    (25, "hitech"),
    (26, "vanamersfoortracing"),
    (27, "mpmotorsport"),
    (28, "camposracing"),
    (29, "carlin"),
    (30, "jenzermotorsport"),
    (31, "charouz"),
];

/// A decoded picture: RGBA, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// What kind of picture a texture is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A real person's face, found by name.
    Named,
    /// One of the faces the game gives the people it makes up.
    Generated,
    Logo,
    Flag,
    /// A track's photo, by the UI's name for its slot.
    Track,
}

/// The face a person of the career has: a real person's by name, or a made-up person's by the look the game gave
/// them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Face {
    Named {
        first: String,
        last: String,
    },
    Generated {
        female: bool,
        look: i64,
        older: bool,
        index: i64,
    },
}

/// The pictures a career shows: every person's face, every team's logo, every country's flag and every track slot's
/// photo, by the key of its picture.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    pub faces: Vec<(i64, Face)>,
    pub teams: Vec<i64>,
    /// The logos a season pack gives teams, over the game's own.
    pub season_logos: BTreeMap<i64, Logo>,
    pub countries: Vec<(i64, String)>,
    pub tracks: Vec<(i64, String)>,
}

/// The pictures found for a [`Wanted`], as PNG files' bytes by StaffID, TeamID, CountryID and TrackID.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pictures {
    pub faces: HashMap<i64, Vec<u8>>,
    pub logos: HashMap<i64, Vec<u8>>,
    pub flags: HashMap<i64, Vec<u8>>,
    pub tracks: HashMap<i64, Vec<u8>>,
}

/// What the career in `db` shows pictures of.
pub fn wanted(db: &Db) -> Result<Wanted> {
    let faces = db
        .conn
        .prepare(
            "SELECT StaffID, FirstName, LastName, Gender, IsGeneratedStaff, FaceType, FaceIndex, AgeType \
             FROM Staff_BasicData",
        )
        .and_then(|mut s| {
            s.query_map([], |r| {
                let generated: i64 = r.get(4)?;
                let look: Option<i64> = r.get(5)?;
                let index: Option<i64> = r.get(6)?;
                let face = match (generated, look, index) {
                    (1, Some(look), Some(index)) => Face::Generated {
                        female: r.get::<_, i64>(3)? == 1,
                        look,
                        older: r.get::<_, Option<i64>>(7)?.unwrap_or(1) == 1,
                        index,
                    },
                    _ => Face::Named {
                        first: names::pretty(&r.get::<_, String>(1)?),
                        last: names::pretty(&r.get::<_, String>(2)?),
                    },
                };
                Ok((r.get(0)?, face))
            })?
            .collect()
        })
        .map_err(sql)?;
    let teams = db
        .conn
        .prepare("SELECT TeamID FROM Teams ORDER BY TeamID")
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(sql)?;
    let countries = db
        .conn
        .prepare("SELECT CountryID, EnumName FROM Countries ORDER BY CountryID")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    let tracks = SLOTS.iter().map(|s| (i64::from(s.id), plain_key(s.ui))).collect();
    Ok(Wanted {
        faces,
        teams,
        season_logos: BTreeMap::new(),
        countries,
        tracks,
    })
}

/// Countries whose flag the game keeps under another name, by their keys.
const FLAG_NAMES: &[(&str, &str)] = &[
    ("unitedkingdom", "britain"),
    ("unitedstates", "usa"),
    ("unitedarabemirates", "abudhabi"),
];

/// The key of a country's flag, from the country's `EnumName`.
pub fn flag_key(country: &str) -> String {
    let key = plain_key(country);
    FLAG_NAMES
        .iter()
        .find(|(c, _)| *c == key)
        .map_or(key, |(_, flag)| (*flag).to_owned())
}

/// The key a team logo or a flag is found by: lowercase letters and digits only.
pub fn plain_key(name: &str) -> String {
    names::folded(name)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// A named face's file name as a key: `4K_FF_HD_TK_Adrian_Newey` and `Adrian_Newey_TN` are both `adrian_newey`.
fn named_key(stem: &str) -> String {
    let mut s = stem.to_ascii_lowercase();
    if let Some(rest) = s.strip_prefix("4k_ff_hd_") {
        s = rest.get(3..).unwrap_or(rest).to_owned();
    }
    loop {
        let cut = ["_premultiplied", "_tn", "_tk"]
            .iter()
            .find_map(|end| s.strip_suffix(end).map(str::to_owned));
        match cut {
            Some(c) => s = c,
            None => break,
        }
    }
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect()
}

/// Where a texture file sorts and its key: `(kind, key, rank)`, where a lower rank wins between two files with the
/// same key. None for any other file.
fn classify(path: &str) -> Option<(Kind, String, u8)> {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    let stem = lower.strip_prefix(UI)?.strip_suffix(".uasset")?;
    let (dir, name) = stem.rsplit_once('/')?;
    if dir.starts_with("staffphotos/faces/named") {
        return Some((Kind::Named, named_key(name), 0));
    }
    if let Some(sub) = dir.strip_prefix("staffphotos/faces/") {
        let (gender, look) = sub.split_once('/')?;
        let g = match gender {
            "male" => 'm',
            "female" => 'f',
            _ => return None,
        };
        let look: u8 = look.strip_prefix("ft")?.parse().ok()?;
        let mut parts = name.split('_').skip(2);
        let number: u32 = parts.next()?.parse().ok()?;
        let age = parts.next()?.chars().next().filter(|c| matches!(c, 'a' | 'y'))?;
        return Some((Kind::Generated, format!("{g}{look}{age}{number:03}"), 0));
    }
    match dir {
        "teamlogos/standard" => Some((Kind::Logo, plain_key(name), 0)),
        "teamlogos/small" => Some((Kind::Logo, plain_key(name), 1)),
        "flags" => Some((
            Kind::Flag,
            plain_key(name.strip_prefix("flag").unwrap_or(name)),
            0,
        )),
        "tracks" => Some((Kind::Track, plain_key(name), 0)),
        _ => None,
    }
}

/// The keys a face may be found by, best first.
fn face_keys(face: &Face) -> Vec<String> {
    match face {
        Face::Named { first, last } => {
            let key = |name: &str| {
                plain_key(name)
                    .trim_end_matches(|c: char| c.is_ascii_digit())
                    .to_owned()
            };
            let (f, l) = (key(first), key(last));
            if l.is_empty() {
                return Vec::new();
            }
            let initial: String = f.chars().take(1).collect();
            vec![format!("{f}_{l}"), format!("{initial}_{l}"), l]
        }
        Face::Generated {
            female,
            look,
            older,
            index,
        } => vec![format!(
            "{}{look}{}{:03}",
            if *female { 'f' } else { 'm' },
            if *older { 'a' } else { 'y' },
            // The game's list of the older women of group 0 has no eighth picture: the ninth follows the seventh.
            index + 1 + i64::from(*female && *look == 0 && *older && *index >= 7)
        )],
    }
}

/// The logo a team has in the game's files.
pub fn team_logo(team: i64) -> Option<&'static str> {
    TEAM_LOGOS.iter().find(|(id, _)| *id == team).map(|(_, key)| *key)
}

/// A team's logo: the season pack's, else the game's own, which `game` reads by its key.
pub(super) fn team_picture(
    season: Option<&Logo>,
    team: i64,
    mut game: impl FnMut(String) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let pack = match season {
        Some(Logo::File(path)) => pack_logo(path),
        Some(Logo::Game(key)) => game(key.clone()),
        None => None,
    };
    pack.or_else(|| team_logo(team).and_then(|key| game(key.to_owned())))
}

/// The bytes of a pack's PNG logo; none when it is too large or doesn't decode.
fn pack_logo(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(PACK_LOGO_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > PACK_LOGO_BYTES {
        return None;
    }
    let mut reader = png::Decoder::new(std::io::Cursor::new(&bytes)).read_info().ok()?;
    let info = reader.info();
    if info.width > PACK_LOGO_SIDE || info.height > PACK_LOGO_SIDE {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    reader.next_frame(&mut pixels).ok()?;
    drop(reader);
    Some(bytes)
}

struct Found {
    rank: u8,
    container: usize,
    path: String,
}

/// The game's pictures, found by name in its containers.
pub struct Art {
    containers: Vec<Container>,
    found: HashMap<(Kind, String), Found>,
}

impl std::fmt::Debug for Art {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Art")
            .field("pictures", &self.found.len())
            .finish()
    }
}

impl Art {
    /// Opens the base containers of the copy in `game_dir` and finds its pictures.
    pub fn open(game_dir: &Path) -> Result<Art> {
        let key = AesKey::new(stock::aes_key());
        let dir = stock::paks_dir(game_dir);
        let mut utocs: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(crate::io_err(&dir))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("utoc")))
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| crate::games::f1_manager_24::applied::stock_pak(&n.to_string_lossy()))
            })
            .collect();
        utocs.sort();
        let mut art = Art {
            containers: Vec::new(),
            found: HashMap::new(),
        };
        for utoc in utocs {
            let Ok(c) = Container::open(&utoc, Some(&key)) else {
                continue;
            };
            let at = art.containers.len();
            for f in c.files() {
                let Some((kind, name, rank)) = classify(&f.path) else {
                    continue;
                };
                let better = art
                    .found
                    .get(&(kind, name.clone()))
                    .is_none_or(|old| rank < old.rank);
                if better {
                    let path = f.path.clone();
                    art.found.insert(
                        (kind, name),
                        Found {
                            rank,
                            container: at,
                            path,
                        },
                    );
                }
            }
            art.containers.push(c);
        }
        if art.found.is_empty() {
            return Err(Error::Other(format!("no game pictures in {}", dir.display())));
        }
        Ok(art)
    }

    /// How many pictures of `kind` the copy has.
    pub fn count(&self, kind: Kind) -> usize {
        self.found.keys().filter(|(k, _)| *k == kind).count()
    }

    /// The keys of every picture of `kind`.
    pub fn keys(&self, kind: Kind) -> Vec<String> {
        let mut out: Vec<String> = self
            .found
            .keys()
            .filter(|(k, _)| *k == kind)
            .map(|(_, n)| n.clone())
            .collect();
        out.sort();
        out
    }

    pub fn has(&self, kind: Kind, key: &str) -> bool {
        self.found.contains_key(&(kind, key.to_owned()))
    }

    /// The picture a face is found by, if the copy has one.
    pub fn face(&self, face: &Face) -> Option<(Kind, String)> {
        let kind = match face {
            Face::Named { .. } => Kind::Named,
            Face::Generated { .. } => Kind::Generated,
        };
        face_keys(face)
            .into_iter()
            .find(|k| self.has(kind, k))
            .map(|k| (kind, k))
    }

    /// The picture of `kind` found by `key`, decoded and made no larger than `side` pixels on its longer side.
    pub fn picture(&self, kind: Kind, key: &str, side: u32) -> Result<Picture> {
        let found = self
            .found
            .get(&(kind, key.to_owned()))
            .ok_or_else(|| Error::Other(format!("the game has no picture for {key}")))?;
        let c = &self.containers[found.container];
        let path = &found.path;
        let entry = c
            .file(path)
            .ok_or_else(|| Error::Other(format!("{path} is not in its container")))?;
        let data = c.read_chunk(&entry.chunk)?;
        let id = package_name(path).map_or(entry.chunk.id(), |n| package_id(&n));
        let bulk = |kind: ChunkKind| -> Option<Vec<u8>> {
            let chunk = ChunkId::new(id, 0, kind);
            self.containers
                .iter()
                .find_map(|c| c.find(&chunk).and_then(|_| c.read_chunk(&chunk).ok()))
        };
        let face = matches!(kind, Kind::Named | Kind::Generated);
        let limit = if face { side * 4 } else { side };
        let mut picture =
            decode_texture(&data, &bulk, limit).map_err(|e| Error::Other(format!("{path}: {e}")))?;
        if path.to_ascii_lowercase().contains("premultiplied") {
            unpremultiply(&mut picture.rgba);
        }
        if face {
            picture = crop_head(picture);
        }
        Ok(shrink(picture, side))
    }

    /// The picture of `face` as a PNG file's bytes, if the copy has one.
    pub fn face_png(&self, face: &Face) -> Option<Vec<u8>> {
        let (kind, key) = self.face(face)?;
        png(&self.picture(kind, &key, FACE_SIDE).ok()?).ok()
    }

    /// Every picture of `wanted` the copy has, as PNG files' bytes; each texture is decoded once.
    pub fn pictures(&self, wanted: &Wanted) -> Pictures {
        let mut made: HashMap<(Kind, String), Option<Vec<u8>>> = HashMap::new();
        let mut get = |kind: Kind, key: String, side: u32| -> Option<Vec<u8>> {
            made.entry((kind, key.clone()))
                .or_insert_with(|| self.picture(kind, &key, side).ok().and_then(|p| png(&p).ok()))
                .clone()
        };
        let mut out = Pictures::default();
        for (staff, face) in &wanted.faces {
            if let Some(bytes) = self.face(face).and_then(|(kind, key)| get(kind, key, FACE_SIDE)) {
                out.faces.insert(*staff, bytes);
            }
        }
        for team in &wanted.teams {
            let season = wanted.season_logos.get(team);
            if let Some(bytes) = team_picture(season, *team, |key| get(Kind::Logo, key, BADGE_SIDE)) {
                out.logos.insert(*team, bytes);
            }
        }
        for (country, name) in &wanted.countries {
            let key = flag_key(name);
            if self.has(Kind::Flag, &key)
                && let Some(bytes) = get(Kind::Flag, key, BADGE_SIDE)
            {
                out.flags.insert(*country, bytes);
            }
        }
        for (track, key) in &wanted.tracks {
            if self.has(Kind::Track, key)
                && let Some(bytes) = get(Kind::Track, key.clone(), PHOTO_SIDE)
            {
                out.tracks.insert(*track, bytes);
            }
        }
        out
    }
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> std::result::Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.data.len())
            .ok_or_else(|| format!("the texture ends at {} reading {n} bytes", self.pos))?;
        let out = &self.data[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn u32(&mut self) -> std::result::Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4 bytes")))
    }

    fn i32(&mut self) -> std::result::Result<i32, String> {
        Ok(self.u32()? as i32)
    }

    fn i64(&mut self) -> std::result::Result<i64, String> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().expect("8 bytes")))
    }
}

/// Where the platform data of a cooked texture starts: the pixel format string `PF_...`, with its size before it.
fn find_format(data: &[u8]) -> Option<usize> {
    (12..data.len().saturating_sub(8)).find(|&i| {
        let len = u32::from_le_bytes(data[i..i + 4].try_into().expect("4 bytes")) as usize;
        (4..=32).contains(&len)
            && data.get(i + 4..i + 7) == Some(b"PF_")
            && data.get(i + 3 + len) == Some(&0)
            && data[i + 4..i + 3 + len]
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
    })
}

/// One mip of a cooked texture: its size, and where its pixels are.
struct Mip {
    width: u32,
    height: u32,
    flags: u32,
    size: usize,
    offset: i64,
    /// The pixels' range in the export, when they are inline.
    inline: Option<(usize, usize)>,
}

impl Mip {
    fn has_pixels(&self) -> bool {
        self.size > 0
            && self.flags & BULKDATA_UNUSED == 0
            && (self.inline.is_some() || self.flags & BULKDATA_SEPARATE_FILE != 0)
    }
}

/// Decodes the cooked texture in the package `data`: its largest mip no larger than `side`, else its smallest.
/// `bulk` reads the package's bulk data chunk of a kind, for mips kept outside the package.
fn decode_texture(
    data: &[u8],
    bulk: &dyn Fn(ChunkKind) -> Option<Vec<u8>>,
    side: u32,
) -> std::result::Result<Picture, String> {
    let package = Package::parse(data).map_err(|e| e.to_string())?;
    let biggest = (0..package.exports().len())
        .max_by_key(|&i| package.exports()[i].serial_size)
        .ok_or("the package has no exports")?;
    let export = package.export_data(biggest).map_err(|e| e.to_string())?;
    let at = find_format(export).ok_or("no pixel format in the texture")?;
    let mut r = Cursor {
        data: export,
        pos: at - 12,
    };
    let (_width, _height, packed) = (r.i32()?, r.i32()?, r.u32()?);
    let len = r.u32()? as usize;
    let format = String::from_utf8_lossy(&r.take(len)?[..len - 1]).into_owned();
    if packed & HAS_OPT_DATA != 0 {
        r.take(8)?;
    }
    let _first_mip = r.i32()?;
    let count = r.i32()?;
    if !(1..=16).contains(&count) {
        return Err(format!("{count} mips at {}", r.pos));
    }
    let mut mips = Vec::new();
    for _ in 0..count {
        let flags = r.u32()?;
        let (_elements, size) = match flags & BULKDATA_SIZE_64BIT {
            0 => (r.i32()? as i64, r.i32()? as i64),
            _ => (r.i64()?, r.i64()?),
        };
        let offset = r.i64()?;
        let size = size.max(0) as usize;
        let here =
            flags & (BULKDATA_SEPARATE_FILE | BULKDATA_AT_END) == 0 || flags & BULKDATA_FORCE_INLINE != 0;
        let inline = match here && flags & BULKDATA_UNUSED == 0 {
            true => {
                let start = r.pos;
                r.take(size)?;
                Some((start, size))
            }
            false => None,
        };
        let (w, h, _depth) = (r.i32()?, r.i32()?, r.i32()?);
        mips.push(Mip {
            width: w.max(1) as u32,
            height: h.max(1) as u32,
            flags,
            size,
            offset,
            inline,
        });
    }
    let mip = mips
        .iter()
        .find(|m| m.has_pixels() && m.width.max(m.height) <= side)
        .or_else(|| mips.iter().rev().find(|m| m.has_pixels()))
        .ok_or_else(|| format!("no mip of the {format} texture has its pixels here"))?;
    let pixels_of = match mip.inline {
        Some((start, size)) => export[start..start + size].to_vec(),
        None => {
            let kind = match mip.flags {
                f if f & BULKDATA_OPTIONAL != 0 => ChunkKind::OptionalBulkData,
                f if f & BULKDATA_MEMORY_MAPPED != 0 => ChunkKind::MemoryMappedBulkData,
                _ => ChunkKind::BulkData,
            };
            let chunk = bulk(kind).ok_or_else(|| format!("the texture's {kind:?} is not in the game"))?;
            let start = usize::try_from(mip.offset).map_err(|_| "a negative mip offset".to_owned())?;
            chunk
                .get(start..start + mip.size)
                .ok_or("the mip runs past its bulk data")?
                .to_vec()
        }
    };
    pixels(&format, mip.width, mip.height, &pixels_of)
}

fn pixels(format: &str, width: u32, height: u32, data: &[u8]) -> std::result::Result<Picture, String> {
    let n = (width * height) as usize;
    let rgba = match format {
        "PF_B8G8R8A8" => {
            let src = data.get(..n * 4).ok_or("the mip is short")?;
            src.chunks_exact(4)
                .flat_map(|p| [p[2], p[1], p[0], p[3]])
                .collect()
        }
        "PF_R8G8B8A8" => data.get(..n * 4).ok_or("the mip is short")?.to_vec(),
        "PF_G8" => {
            let src = data.get(..n).ok_or("the mip is short")?;
            src.iter().flat_map(|&g| [g, g, g, 255]).collect()
        }
        other => {
            let codec = match other {
                "PF_DXT1" => Codec::Bc1,
                "PF_DXT5" => Codec::Bc3,
                "PF_BC5" => Codec::Bc5,
                "PF_BC7" => Codec::Bc7,
                _ => return Err(format!("pixel format {other} is not read")),
            };
            decode_pixels(codec, width, height, data).map_err(|e| e.to_string())?
        }
    };
    Ok(Picture { width, height, rgba })
}

/// Undoes premultiplied alpha, which the game's face textures are stored with.
fn unpremultiply(rgba: &mut [u8]) {
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

/// A face texture cut to a square around the head: the game draws its faces small at the top of a frame made for a
/// body below them.
fn crop_head(p: Picture) -> Picture {
    let (w, h) = (p.width as usize, p.height as usize);
    let solid = |x: usize, y: usize| p.rgba[(y * w + x) * 4 + 3] > 16;
    let rows: Vec<usize> = (0..h).filter(|&y| (0..w).any(|x| solid(x, y))).collect();
    let cols: Vec<usize> = (0..w).filter(|&x| (0..h).any(|y| solid(x, y))).collect();
    let (Some(&top), Some(&bottom), Some(&left), Some(&right)) =
        (rows.first(), rows.last(), cols.first(), cols.last())
    else {
        return p;
    };
    let size = (right - left + 1).max(bottom - top + 1);
    let side = (size + size / 12).min(w.min(h));
    let x0 = (left + right).div_ceil(2).saturating_sub(side / 2).min(w - side);
    let y0 = top.saturating_sub(size / 24).min(h - side);
    let mut rgba = Vec::with_capacity(side * side * 4);
    for y in y0..y0 + side {
        rgba.extend_from_slice(&p.rgba[(y * w + x0) * 4..(y * w + x0 + side) * 4]);
    }
    Picture {
        width: side as u32,
        height: side as u32,
        rgba,
    }
}

/// The picture made no larger than `side` on its longer side, each pixel the average of the block it covers.
fn shrink(p: Picture, side: u32) -> Picture {
    let k = p.width.max(p.height).div_ceil(side.max(1));
    if k <= 1 {
        return p;
    }
    let (w, h) = ((p.width / k).max(1), (p.height / k).max(1));
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for dy in 0..k {
                for dx in 0..k {
                    let (sx, sy) = ((x * k + dx).min(p.width - 1), (y * k + dy).min(p.height - 1));
                    let at = ((sy * p.width + sx) * 4) as usize;
                    for (s, v) in sum.iter_mut().zip(&p.rgba[at..at + 4]) {
                        *s += *v as u32;
                    }
                }
            }
            rgba.extend(sum.map(|s| (s / (k * k)) as u8));
        }
    }
    Picture {
        width: w,
        height: h,
        rgba,
    }
}

/// The picture as a PNG file's bytes.
pub fn png(p: &Picture) -> Result<Vec<u8>> {
    let bad = |e: png::EncodingError| Error::Other(format!("png: {e}"));
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, p.width, p.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut w = enc.write_header().map_err(bad)?;
        w.write_image_data(&p.rgba).map_err(bad)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_countrys_flag_may_go_by_another_name() {
        assert_eq!(flag_key("UnitedKingdom"), "britain");
        assert_eq!(flag_key("UnitedStates"), "usa");
        assert_eq!(flag_key("NewZealand"), "newzealand");
    }

    #[test]
    fn faces_logos_and_flags_sort_by_their_folders() {
        let ui = "F1Manager24/Content/UITextures/";
        let cases = [
            (
                "StaffPhotos/Faces/Named/Drivers/F2/Isack_Hadjar_TK.uasset",
                Some((Kind::Named, "isack_hadjar", 0)),
            ),
            (
                "StaffPhotos/Faces/Named/Staff/4K_FF_HD_TK_Adrian_Newey.uasset",
                Some((Kind::Named, "adrian_newey", 0)),
            ),
            (
                "StaffPhotos/Faces/Named/Drivers/F1/Magnussen_TN.uasset",
                Some((Kind::Named, "magnussen", 0)),
            ),
            (
                "StaffPhotos/Faces/Female/FT0/AI_H_007_AF_FTO_premultiplied.uasset",
                Some((Kind::Generated, "f0a007", 0)),
            ),
            (
                "StaffPhotos/Faces/Male/FT3/AI_H_018_YM_FT3_premultiplied.uasset",
                Some((Kind::Generated, "m3y018", 0)),
            ),
            ("StaffPhotos/Faces/MissingFace.uasset", None),
            (
                "TeamLogos/Standard/RedBull.uasset",
                Some((Kind::Logo, "redbull", 0)),
            ),
            ("TeamLogos/Small/RedBull.uasset", Some((Kind::Logo, "redbull", 1))),
            ("TeamLogos/Full/Ferrari.uasset", None),
            ("Flags/flagBritain.uasset", Some((Kind::Flag, "britain", 0))),
            (
                "Tracks/GreatBritain.uasset",
                Some((Kind::Track, "greatbritain", 0)),
            ),
            ("Logos/F1White.uasset", None),
        ];
        for (path, want) in cases {
            let got = classify(&format!("{ui}{path}"));
            let want = want.map(|(k, n, r)| (k, n.to_owned(), r));
            assert_eq!(got, want, "{path}");
        }
    }

    #[test]
    fn a_face_is_found_by_its_full_name_then_its_initial_then_its_surname() {
        let named = Face::Named {
            first: "Xavier".into(),
            last: "MarcosPadros".into(),
        };
        assert_eq!(
            face_keys(&named),
            ["xavier_marcospadros", "x_marcospadros", "marcospadros"]
        );
        let accented = Face::Named {
            first: "Sergio".into(),
            last: "Pérez".into(),
        };
        assert_eq!(face_keys(&accented)[0], "sergio_perez");
        let made_up = Face::Generated {
            female: true,
            look: 4,
            older: false,
            index: 6,
        };
        assert_eq!(face_keys(&made_up), ["f4y007"]);
    }

    #[test]
    fn every_team_of_a_new_career_has_a_logo() {
        assert_eq!(team_logo(3), Some("redbull"));
        assert_eq!(team_logo(30), Some("jenzermotorsport"));
        assert_eq!(team_logo(32), None);
        assert!((1..=31).all(|t| team_logo(t).is_some()));
    }

    #[test]
    fn a_pixel_format_string_marks_the_platform_data() {
        let mut data = vec![0u8; 16];
        data.extend(64i32.to_le_bytes());
        data.extend(32i32.to_le_bytes());
        data.extend(1u32.to_le_bytes());
        data.extend(12u32.to_le_bytes());
        data.extend(b"PF_B8G8R8A8\0");
        data.extend([0; 8]);
        assert_eq!(find_format(&data), Some(28));
    }

    #[test]
    fn pictures_turn_into_rgba_lose_premultiplied_alpha_and_shrink() {
        let p = pixels("PF_B8G8R8A8", 1, 1, &[1, 2, 3, 4]).unwrap();
        assert_eq!(p.rgba, [3, 2, 1, 4]);
        assert!(pixels("PF_FloatRGBA", 1, 1, &[0; 8]).is_err());
        let mut half = [50, 100, 0, 128];
        unpremultiply(&mut half);
        assert_eq!(half, [100, 199, 0, 128]);
        let big = Picture {
            width: 4,
            height: 2,
            rgba: [
                [0, 0, 0, 255],
                [100, 100, 100, 255],
                [0, 0, 0, 255],
                [0, 0, 0, 255],
            ]
            .repeat(2)
            .concat(),
        };
        let small = shrink(big, 2);
        assert_eq!((small.width, small.height), (2, 1));
        assert_eq!(&small.rgba[..4], [50, 50, 50, 255]);
        let mut frame = Picture {
            width: 8,
            height: 8,
            rgba: vec![0; 8 * 8 * 4],
        };
        for (x, y) in [(3, 1), (4, 1), (3, 2), (4, 2)] {
            frame.rgba[(y * 8 + x) * 4 + 3] = 255;
        }
        let head = crop_head(frame);
        assert_eq!((head.width, head.height), (2, 2));
        assert!(head.rgba.chunks_exact(4).all(|p| p[3] == 255));
    }

    #[test]
    fn a_made_up_face_is_the_picture_at_its_place_in_the_games_list() {
        let key = |female, look, older, index| {
            face_keys(&Face::Generated {
                female,
                look,
                older,
                index,
            })
        };
        assert_eq!(key(false, 0, true, 7), ["m0a008"]);
        assert_eq!(key(true, 0, false, 7), ["f0y008"]);
        assert_eq!(key(true, 1, true, 7), ["f1a008"]);
        assert_eq!(key(true, 0, true, 6), ["f0a007"]);
        assert_eq!(key(true, 0, true, 7), ["f0a009"], "the game has no eighth one");
        assert_eq!(key(true, 0, true, 8), ["f0a010"]);
    }

    #[test]
    fn a_career_wants_every_persons_face_and_every_teams_logo() {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-art-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("career.db");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE Staff_BasicData (StaffID INTEGER PRIMARY KEY, FirstName TEXT, LastName TEXT, \
               Gender INTEGER, IsGeneratedStaff INTEGER, FaceType INTEGER, FaceIndex INTEGER, AgeType INTEGER);
             INSERT INTO Staff_BasicData VALUES
               (1, '[StaffName_Forename_Male_Lando]', '[StaffName_Surname_Norris]', 0, 0, NULL, NULL, NULL),
               (2, 'Ning', 'Ji', 1, 1, 4, 7, 1);
             CREATE TABLE Teams (TeamID INTEGER PRIMARY KEY);
             INSERT INTO Teams VALUES (2), (1);
             CREATE TABLE Countries (CountryID INTEGER PRIMARY KEY, EnumName TEXT);
             INSERT INTO Countries VALUES (7, 'Britain');",
        )
        .unwrap();
        drop(conn);
        let db = Db::open(&std::fs::read(&path).unwrap()).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let w = wanted(&db).unwrap();
        assert_eq!(
            w.faces,
            [
                (
                    1,
                    Face::Named {
                        first: "Lando".into(),
                        last: "Norris".into()
                    }
                ),
                (
                    2,
                    Face::Generated {
                        female: true,
                        look: 4,
                        older: true,
                        index: 7
                    }
                ),
            ]
        );
        assert_eq!(w.teams, [1, 2]);
        assert_eq!(w.countries, [(7, "Britain".to_owned())]);
        assert_eq!(w.tracks.len(), 26);
        assert!(w.tracks.contains(&(10, "greatbritain".to_owned())));
        assert!(w.tracks.contains(&(16, "russia".to_owned())));
    }

    /// Reads the pictures of real careers from a copy of the game when `F1M_GAME_DIR` names one and
    /// `SWOFTY_F1M_SAVES` a folder of saves; `F1M_ART_DUMP` names a folder to write some of what it read into.
    #[test]
    fn real_careers_find_their_faces_logos_and_flags_in_the_game_copy() {
        let (Some(dir), Some(saves)) = (
            std::env::var_os("F1M_GAME_DIR"),
            std::env::var_os("SWOFTY_F1M_SAVES"),
        ) else {
            eprintln!(
                "skipped: set F1M_GAME_DIR to a copy of F1 Manager 2024 and SWOFTY_F1M_SAVES to its saves"
            );
            return;
        };
        let art = Art::open(Path::new(&dir)).unwrap();
        eprintln!(
            "named {}, generated {}, logos {}, flags {}",
            art.count(Kind::Named),
            art.count(Kind::Generated),
            art.count(Kind::Logo),
            art.count(Kind::Flag)
        );
        let save = Path::new(&saves).join("autosave.sav");
        let career = super::super::Career::open(&save).unwrap();
        let w = wanted(career.db()).unwrap();
        let missing: Vec<String> = w
            .faces
            .iter()
            .filter(|(_, f)| art.face(f).is_none())
            .map(|(id, f)| format!("{id} {f:?}"))
            .collect();
        eprintln!(
            "{} of {} faces missing: {:#?}",
            missing.len(),
            w.faces.len(),
            &missing[..missing.len().min(60)]
        );
        let started = std::time::Instant::now();
        let pictures = art.pictures(&w);
        eprintln!(
            "decoded {} faces, {} logos, {} flags in {:?}",
            pictures.faces.len(),
            pictures.logos.len(),
            pictures.flags.len(),
            started.elapsed()
        );
        let no_flag: Vec<&str> = w
            .countries
            .iter()
            .filter(|(c, _)| !pictures.flags.contains_key(c))
            .map(|(_, n)| n.as_str())
            .collect();
        eprintln!("countries without a flag: {no_flag:?}");
        if let Some(out) = std::env::var_os("F1M_ART_DUMP").map(PathBuf::from) {
            std::fs::create_dir_all(&out).unwrap();
            for id in [12, 102, 2, 197, 85] {
                if let Some(bytes) = pictures.faces.get(&id) {
                    std::fs::write(out.join(format!("face-{id}.png")), bytes).unwrap();
                }
            }
            for (id, bytes) in pictures.logos.iter().filter(|(id, _)| **id <= 3) {
                std::fs::write(out.join(format!("logo-{id}.png")), bytes).unwrap();
            }
            for (id, bytes) in pictures.flags.iter().take(3) {
                std::fs::write(out.join(format!("flag-{id}.png")), bytes).unwrap();
            }
        }
        assert_eq!(
            pictures.logos.len(),
            31,
            "every team but the custom one has its logo"
        );
        assert!(pictures.flags.len() >= 40, "{} flags", pictures.flags.len());
        assert!(
            pictures.faces.len() * 10 >= w.faces.len() * 8,
            "{} faces",
            pictures.faces.len()
        );
    }
}
