//! The levels a circuit streams: the `WorldComposition_0` export of `Lvl_<Track>.umap`. Stock circuits are world
//! compositions whose cooked tile list sits after the export's (empty) property block: the world root, then each
//! tile's package name, placement, bounds and streaming layer, then one null streaming-level slot per tile. A track
//! with its own scenery keeps a few of the base's tiles (its lighting, the full-screen map) and adds the cooked levels
//! its addon brings in `paks/`, which the game streams like any stock tile.

use std::path::Path;

use swofty_formats::unreal::iostore::Container;
use swofty_formats::unreal::zen::Package as Zen;

use crate::{Error, Result};

/// The streaming layer stock circuits put their always-there tiles on.
pub const ALWAYS_LOADED: &str = "Always_Loaded";
/// What the stock always-loaded tiles stream within, in centimetres.
pub const ALWAYS_DISTANCE: i32 = 1_000_000;
/// The base tiles a track with its own scenery keeps unless it says otherwise: the lighting levels (the sky, sun,
/// fog and post-process). Not the full-screen map, which draws the base track's outline.
pub const DEFAULT_KEEP: [&str; 2] = ["Lighting_High", "Lighting_Mobile"];

/// A name as an export stores it: its index in the package's name map and its number (0 for none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Name {
    pub index: u32,
    pub number: u32,
}

/// One streaming level of the composition, as `FWorldCompositionTile` serializes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub package: Name,
    pub position: [i32; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub bounds_valid: u8,
    pub layer: String,
    pub layer_reserved: [i32; 3],
    pub streaming_distance: i32,
    pub distance_streaming: u32,
    pub hide_in_tile_view: u32,
    pub parent: String,
    /// The LOD settings, 20 bytes each, kept as read.
    pub lods: Vec<[u8; 20]>,
    pub z_order: i32,
    pub lod_packages: Vec<Name>,
}

impl Tile {
    /// A tile for a level the addon brings: always loaded, at the origin, with bounds that hold any circuit.
    pub fn always_loaded(package: Name) -> Self {
        Self {
            package,
            position: [0; 3],
            bounds_min: [-500_000.0, -500_000.0, -100_000.0],
            bounds_max: [500_000.0, 500_000.0, 100_000.0],
            bounds_valid: 1,
            layer: ALWAYS_LOADED.to_owned(),
            layer_reserved: [0; 3],
            streaming_distance: ALWAYS_DISTANCE,
            distance_streaming: 1,
            hide_in_tile_view: 0,
            parent: "None".to_owned(),
            lods: Vec::new(),
            z_order: 0,
            lod_packages: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Composition {
    /// The unversioned property header and the object's GUID flag, kept as read.
    pub head: Vec<u8>,
    pub root: String,
    pub tiles: Vec<Tile>,
    /// The streaming level each tile had when cooked: object indices, null in every stock circuit.
    pub streaming: Vec<i32>,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.data.len())
            .ok_or_else(|| {
                Error::Other(format!(
                    "the world composition ends at {} in the middle of a value at {}",
                    self.data.len(),
                    self.pos
                ))
            })?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("N bytes"))
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.array()?))
    }

    fn name(&mut self) -> Result<Name> {
        Ok(Name {
            index: self.u32()?,
            number: self.u32()?,
        })
    }

    fn count(&mut self, size: usize) -> Result<usize> {
        let at = self.pos;
        let n = self.i32()?;
        if n < 0 || n as usize > (self.data.len() - self.pos) / size.max(1) {
            return Err(Error::Other(format!("count {n} at {at} is out of range")));
        }
        Ok(n as usize)
    }

    fn string(&mut self) -> Result<String> {
        let at = self.pos;
        let n = self.i32()?;
        let s = match n {
            0 => String::new(),
            n if n > 0 => self.take(n as usize)?.iter().map(|&b| b as char).collect(),
            n => {
                let units = n.unsigned_abs() as usize;
                let bytes = self.take(
                    units
                        .checked_mul(2)
                        .ok_or_else(|| Error::Other(format!("string at {at}")))?,
                )?;
                let units: Vec<u16> = bytes
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                String::from_utf16_lossy(&units)
            }
        };
        Ok(s.strip_suffix('\0').map(str::to_owned).unwrap_or(s))
    }
}

fn put_string(out: &mut Vec<u8>, s: &str) {
    if s.is_empty() {
        out.extend_from_slice(&0i32.to_le_bytes());
    } else if s.is_ascii() {
        out.extend_from_slice(&(s.len() as i32 + 1).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    } else {
        let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
        out.extend_from_slice(&(-(units.len() as i32)).to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
    }
}

fn put_name(out: &mut Vec<u8>, n: Name) {
    out.extend_from_slice(&n.index.to_le_bytes());
    out.extend_from_slice(&n.number.to_le_bytes());
}

impl Composition {
    /// Reads a `WorldComposition` export. Its property block must be empty, as in every stock circuit: the tile list
    /// is found by reading past it.
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader { data, pos: 0 };
        loop {
            let fragment = r.u16()?;
            if fragment >> 9 != 0 {
                return Err(Error::Other(
                    "the world composition has properties set, which this can't read past".into(),
                ));
            }
            if fragment & 0x100 != 0 {
                break;
            }
        }
        if r.u32()? != 0 {
            return Err(Error::Other("the world composition has an object GUID".into()));
        }
        let head = data[..r.pos].to_vec();
        let root = r.string()?;
        let n = r.count(8)?;
        let mut tiles = Vec::with_capacity(n);
        for _ in 0..n {
            let package = r.name()?;
            let position = [r.i32()?, r.i32()?, r.i32()?];
            let bounds_min = [r.f64()?, r.f64()?, r.f64()?];
            let bounds_max = [r.f64()?, r.f64()?, r.f64()?];
            let bounds_valid = r.u8()?;
            let layer = r.string()?;
            let layer_reserved = [r.i32()?, r.i32()?, r.i32()?];
            let streaming_distance = r.i32()?;
            let distance_streaming = r.u32()?;
            let hide_in_tile_view = r.u32()?;
            let parent = r.string()?;
            let lod_count = r.count(20)?;
            let lods = (0..lod_count).map(|_| r.array()).collect::<Result<Vec<_>>>()?;
            let z_order = r.i32()?;
            let lod_package_count = r.count(8)?;
            let lod_packages = (0..lod_package_count)
                .map(|_| r.name())
                .collect::<Result<Vec<_>>>()?;
            tiles.push(Tile {
                package,
                position,
                bounds_min,
                bounds_max,
                bounds_valid,
                layer,
                layer_reserved,
                streaming_distance,
                distance_streaming,
                hide_in_tile_view,
                parent,
                lods,
                z_order,
                lod_packages,
            });
        }
        let n = r.count(4)?;
        let streaming = (0..n).map(|_| r.i32()).collect::<Result<Vec<_>>>()?;
        if r.pos != data.len() {
            return Err(Error::Other(format!(
                "the world composition has {} bytes after its tile list",
                data.len() - r.pos
            )));
        }
        Ok(Self {
            head,
            root,
            tiles,
            streaming,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.head.clone();
        put_string(&mut out, &self.root);
        out.extend_from_slice(&(self.tiles.len() as i32).to_le_bytes());
        for t in &self.tiles {
            put_name(&mut out, t.package);
            for v in t.position {
                out.extend_from_slice(&v.to_le_bytes());
            }
            for v in t.bounds_min.iter().chain(&t.bounds_max) {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.push(t.bounds_valid);
            put_string(&mut out, &t.layer);
            for v in t.layer_reserved {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend_from_slice(&t.streaming_distance.to_le_bytes());
            out.extend_from_slice(&t.distance_streaming.to_le_bytes());
            out.extend_from_slice(&t.hide_in_tile_view.to_le_bytes());
            put_string(&mut out, &t.parent);
            out.extend_from_slice(&(t.lods.len() as i32).to_le_bytes());
            for l in &t.lods {
                out.extend_from_slice(l);
            }
            out.extend_from_slice(&t.z_order.to_le_bytes());
            out.extend_from_slice(&(t.lod_packages.len() as i32).to_le_bytes());
            for &n in &t.lod_packages {
                put_name(&mut out, n);
            }
        }
        out.extend_from_slice(&(self.streaming.len() as i32).to_le_bytes());
        for v in &self.streaming {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }

    /// Keeps the tiles whose package names contain one of `keep` and adds an always-loaded tile for each of `add`,
    /// with one null streaming slot per tile. `name_of` gives a tile's package name; `add` are names already in the
    /// package's name map.
    pub fn restream(&mut self, keep: &[String], add: &[Name], name_of: impl Fn(Name) -> String) {
        self.tiles.retain(|t| {
            let name = name_of(t.package);
            keep.iter().any(|k| name.contains(k.as_str()))
        });
        for &package in add {
            if !self.tiles.iter().any(|t| t.package == package) {
                self.tiles.push(Tile::always_loaded(package));
            }
        }
        self.streaming = vec![0; self.tiles.len()];
    }
}

/// A name as Unreal stores it: a trailing `_<number>` with no leading zero becomes the name's number (plus one), so
/// `Lvl_Track_2` is `Lvl_Track` numbered 3 while `Lvl_Track_02` stays whole.
pub fn split_number(name: &str) -> (&str, u32) {
    if let Some((base, digits)) = name.rsplit_once('_')
        && !base.is_empty()
        && !digits.is_empty()
        && digits.len() < 10
        && digits.bytes().all(|b| b.is_ascii_digit())
        && (digits == "0" || !digits.starts_with('0'))
        && let Ok(n) = digits.parse::<u32>()
    {
        return (base, n + 1);
    }
    (name, 0)
}

/// The level package `level` streaming the base tiles whose names contain one of `keep` and the levels `add` (package
/// names, added to its name map), in place of its own tile list.
pub fn restream_level(level: &[u8], keep: &[String], add: &[String]) -> Result<Vec<u8>> {
    let zen = Zen::parse(level)?;
    let mut names = zen.names.clone();
    let mut added = Vec::with_capacity(add.len());
    for a in add {
        if !level_name_ok(a) {
            return Err(Error::Other(format!("levels.add: {a:?} is not {LEVEL_NAME}")));
        }
        let (base, number) = split_number(a);
        let index = match names.iter().position(|n| n == base) {
            Some(i) => i,
            None => {
                names.push(base.to_owned());
                names.len() - 1
            }
        };
        added.push(Name {
            index: index as u32,
            number,
        });
    }
    let renamed;
    let zen = if names.len() != zen.names.len() {
        renamed = zen.with_names(&names)?;
        Zen::parse(&renamed)?
    } else {
        zen
    };
    let at = zen
        .exports()
        .iter()
        .position(|e| e.name == "WorldComposition")
        .ok_or_else(|| {
            Error::Other(format!(
                "{} has no WorldComposition export: levels needs a base built as a World Composition (bahrain, \
                 jeddah, marina_bay, yas_marina, vegas, qatar), not a World Partition",
                zen.name
            ))
        })?;
    let mut composition = Composition::parse(zen.export_data(at)?)?;
    composition.restream(keep, &added, |n| {
        let base = zen.names.get(n.index as usize).map_or("", String::as_str);
        match n.number {
            0 => base.to_owned(),
            k => format!("{base}_{}", k - 1),
        }
    });
    Ok(zen.replace_export(at, &composition.to_bytes())?)
}

/// What a cooked level's package name must be, for messages.
pub const LEVEL_NAME: &str = "/Game followed by segments of A-Z, a-z, 0-9, _ and - joined by single slashes";

/// Whether `name` is a package name a track can stream: `/Game`, then one or more `/segment`s of `[A-Za-z0-9_-]+`.
pub fn level_name_ok(name: &str) -> bool {
    name.strip_prefix("/Game/").is_some_and(|rest| {
        rest.split('/').all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
    })
}

/// The levels of `add` that no container in the addon's `paks/` folder holds, matched case for case as the game
/// looks packages up, and the containers there that couldn't be read (as `paks/<file>: <why>`). Only the top level
/// of `paks/` counts, as only it is placed.
pub fn missing_in(addon_dir: &Path, add: &[String]) -> (Vec<String>, Vec<String>) {
    let mut held = Vec::new();
    let mut unreadable = Vec::new();
    if let Ok(entries) = std::fs::read_dir(addon_dir.join("paks")) {
        for e in entries.flatten() {
            let path = e.path();
            if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("utoc")) {
                continue;
            }
            match Container::open(&path, None) {
                Ok(c) => held.extend(
                    c.files()
                        .iter()
                        .filter_map(|f| swofty_formats::unreal::iostore::package_name(&f.path)),
                ),
                Err(err) => unreadable.push(format!("paks/{}: {err}", e.file_name().to_string_lossy())),
            }
        }
    }
    unreadable.sort();
    let missing = add.iter().filter(|a| !held.contains(a)).cloned().collect();
    (missing, unreadable)
}

/// The files of the containers in the addon's `paks/` that hold any of `levels`, as paths in the addon.
pub fn holding(addon_dir: &Path, levels: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    if levels.is_empty() {
        return out;
    }
    let Ok(entries) = std::fs::read_dir(addon_dir.join("paks")) else {
        return out;
    };
    for e in entries.flatten() {
        let path = e.path();
        if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("utoc")) {
            continue;
        }
        let holds = Container::open(&path, None).is_ok_and(|c| {
            c.files()
                .iter()
                .filter_map(|f| swofty_formats::unreal::iostore::package_name(&f.path))
                .any(|name| levels.contains(&name))
        });
        if !holds {
            continue;
        }
        for ext in ["utoc", "ucas", "pak"] {
            let file = path.with_extension(ext);
            if let Some(name) = file.file_name().filter(|_| file.is_file()) {
                out.push(format!("paks/{}", name.to_string_lossy()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(index: u32) -> Name {
        Name { index, number: 0 }
    }

    fn composition() -> Composition {
        let mut lighting = Tile::always_loaded(name(1));
        lighting.layer = "PlatformLighting".into();
        lighting.streaming_distance = 50_000;
        lighting.distance_streaming = 0;
        let mut landscape = Tile::always_loaded(name(2));
        landscape.position = [302_400, 504_000, 0];
        landscape.lods.push([7; 20]);
        landscape.lod_packages.push(Name { index: 3, number: 2 });
        Composition {
            head: vec![0x05, 0x01, 0, 0, 0, 0],
            root: "/Game/Circuits/Bahrain/".into(),
            tiles: vec![lighting, landscape, Tile::always_loaded(name(4))],
            streaming: vec![0; 3],
        }
    }

    fn names(n: Name) -> String {
        [
            "/Game/Circuits/Bahrain/Lvl_Bahrain",
            "/Game/Circuits/Bahrain/Levels/Lvl_Lighting_High",
            "/Game/Circuits/Bahrain/Landscape/Lvl_Bahrain_DTM_X3_Y5",
            "/Game/Circuits/Bahrain/Landscape/Lvl_Bahrain_DTM_X3_Y5_LOD",
            "/Game/Circuits/Bahrain/FullScreenMap/Lvl_Bahrain_FullScreenMap",
            "/Game/SwoftyTracks/Test/Lvl_Test",
        ][n.index as usize]
            .to_owned()
    }

    #[test]
    fn a_composition_reads_back_what_it_writes() {
        let c = composition();
        let bytes = c.to_bytes();
        assert_eq!(Composition::parse(&bytes).unwrap(), c);
        assert_eq!(&bytes[..6], &[0x05, 0x01, 0, 0, 0, 0]);
    }

    #[test]
    fn restreaming_keeps_the_named_tiles_and_adds_the_addons_levels() {
        let mut c = composition();
        let keep: Vec<String> = DEFAULT_KEEP.iter().map(|s| (*s).to_owned()).collect();
        c.restream(&keep, &[name(5)], names);
        let kept: Vec<String> = c.tiles.iter().map(|t| names(t.package)).collect();
        assert_eq!(
            kept,
            [
                "/Game/Circuits/Bahrain/Levels/Lvl_Lighting_High",
                "/Game/SwoftyTracks/Test/Lvl_Test",
            ]
        );
        assert_eq!(c.tiles[1], Tile::always_loaded(name(5)));
        assert_eq!(c.streaming, vec![0; 2]);
        assert_eq!(Composition::parse(&c.to_bytes()).unwrap(), c);
    }

    #[test]
    fn a_composition_with_properties_is_refused() {
        let mut bytes = composition().to_bytes();
        bytes[0..2].copy_from_slice(&0x0305u16.to_le_bytes());
        assert!(Composition::parse(&bytes).is_err());
    }

    #[test]
    fn names_split_their_numbers_as_unreal_does() {
        assert_eq!(split_number("/Game/T/Lvl_Track_2"), ("/Game/T/Lvl_Track", 3));
        assert_eq!(split_number("/Game/T/Lvl_Track_0"), ("/Game/T/Lvl_Track", 1));
        assert_eq!(split_number("/Game/T/Lvl_Track_02"), ("/Game/T/Lvl_Track_02", 0));
        assert_eq!(split_number("/Game/T/Lvl_Track"), ("/Game/T/Lvl_Track", 0));
        assert_eq!(split_number("/Game/T/Lvl_"), ("/Game/T/Lvl_", 0));
    }

    #[test]
    fn level_names_are_game_paths_of_plain_segments() {
        for ok in ["/Game/SwoftyTracks/Jerez/Lvl_Jerez", "/Game/Lvl", "/Game/A-b_9/C"] {
            assert!(level_name_ok(ok), "{ok}");
        }
        for bad in [
            "/Game/",
            "/Game",
            "/Game//Lvl",
            "/Game/T/",
            "/Game/T//Lvl",
            "/Game/Swofty.Tracks/Lvl",
            "/Game/T/Lvl Jerez",
            "/Game\\T\\Lvl",
            "/Engine/Lvl",
            "Game/T/Lvl",
            "/Game/T/Lv\u{e9}l",
        ] {
            assert!(!level_name_ok(bad), "{bad}");
        }
    }

    #[test]
    fn trailing_bytes_are_refused() {
        let mut bytes = composition().to_bytes();
        bytes.push(0);
        assert!(Composition::parse(&bytes).is_err());
    }
}
