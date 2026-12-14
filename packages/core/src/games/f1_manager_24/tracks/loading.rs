//! The picture a track shows while its level loads. The loading screen is the Async Loading Screen plugin's, and it
//! shows the image its `DefaultGame.ini` lists at the slot's TrackID (`DefaultLoadingScreen` `Images`). A slot with
//! an image of its own gets the addon's PNG in place of that cooked texture: the stock package with its pixels
//! swapped, at the stock size and format (one inline mip, 3840x2160, mostly DXT1), so the list needs no change. A
//! track at an id of its own gets a copy of a stock one under a name of its own, and the generated pak carries the
//! game's `DefaultGame.ini` with the list grown to that id, the stock entries as they are. The Sochi slot (16) shows
//! the generic `Loading01`, which the startup screen shares, so it keeps it.

use std::collections::BTreeMap;

use swofty_formats::bc7_enc;
use swofty_formats::unreal::zen::Package as Zen;

use crate::{Error, Result};

/// The game's own config file that holds the loading screen's settings, below the mount root.
pub const CONFIG: &str = "F1Manager24/Config/DefaultGame.ini";
/// The slot whose loading picture a track at an id of its own copies: one DXT1 mip like most.
pub const TEMPLATE: u32 = 8;
const SECTION: &[u8] = b"[/Script/AsyncLoadingScreen.LoadingScreenSettings]";
const SETTING: &[u8] = b"DefaultLoadingScreen=";
const LIST: &[u8] = b"Background=(Images=(";

/// The stock `Images` list below `/Game/`, by TrackID; `None` where the slot shows the generic `Loading/Loading01`.
const IMAGES: [Option<&str>; 27] = [
    None,
    Some("Loading/Tracks/Albert_Park/AlbertPark"),
    Some("Loading/Tracks/Bahrain/Bahrain"),
    Some("Loading/Tracks/Shanghai/Shanghai"),
    Some("Loading/Tracks/Baku/Baku"),
    Some("Loading/Tracks/Barcelona/Barcelona"),
    Some("Loading/Tracks/Monaco/Monaco"),
    Some("Loading/Tracks/Gilles_Villeneuve/GIllesVIlleneuve"),
    Some("Loading/Tracks/Paul_Ricard/PaulRicard"),
    Some("Loading/Tracks/Red_Bull_Ring/RedBullRing"),
    Some("Loading/Tracks/Silverstone/Silverstone"),
    Some("Loading/Tracks/Jeddah/Jeddah"),
    Some("Loading/Tracks/Hungaroring/Hungaroring"),
    Some("Loading/Tracks/Spa/Spa"),
    Some("Loading/Tracks/Monza/Monza"),
    Some("Loading/Tracks/Marina_Bay/MarinaBay"),
    None,
    Some("Loading/Tracks/Suzuka/Suzuka"),
    Some("Loading/Tracks/Hermanos_Rodriguez/HermanosRodriguez"),
    Some("Loading/Tracks/COTA/Cota"),
    Some("Loading/Tracks/Interlagos/Interlagos"),
    Some("Loading/Tracks/Yas_Marina/YasMarina"),
    Some("Loading/Tracks/Miami/Miami"),
    Some("Loading/Tracks/Zandvoort/Zandvoort"),
    Some("Loading/Tracks/Imola/Imola"),
    Some("Loading/Tracks/Vegas/Vegas"),
    Some("Loading/Tracks/Qatar/Qatar"),
];

const BULKDATA_FORCE_INLINE: u32 = 0x40;
const BULKDATA_SIZE_64BIT: u32 = 0x2000;

/// The cooked package of the loading image that only the slot `id` shows, below the mount root.
pub fn package(id: u32) -> Option<String> {
    IMAGES
        .get(id as usize)
        .copied()
        .flatten()
        .map(|p| format!("F1Manager24/Content/{p}.uasset"))
}

/// The loading picture of the slot past the stock tracks whose level folder is `folder`: its package below the mount
/// root, its package name and the object path the loading screen's list names it by.
pub fn own(folder: &str) -> (String, String, String) {
    let name = format!("/Game/Loading/Tracks/{folder}/{folder}");
    let object = format!("{name}.{folder}");
    (
        format!("F1Manager24/Content/Loading/Tracks/{folder}/{folder}.uasset"),
        name,
        object,
    )
}

/// The game's `DefaultGame.ini`, `ini`, with the loading screen's `Images` list grown to the highest id in `own`, each
/// id there showing its object path and the ids between showing the list's first, generic picture. Every other byte,
/// the stock entries among them, stays as it is.
pub fn images(ini: &[u8], own: &BTreeMap<u32, String>) -> Result<Vec<u8>> {
    let bad = |why: &str| Error::Other(format!("{CONFIG}: the loading screen's list {why}"));
    let find = |from: usize, what: &[u8]| {
        ini.get(from..)
            .and_then(|rest| rest.windows(what.len()).position(|w| w == what))
            .map(|at| from + at)
    };
    let section = find(0, SECTION).ok_or_else(|| bad("has no section of its own"))?;
    let end = find(section + SECTION.len(), b"\n[").unwrap_or(ini.len());
    let line = find(section, SETTING)
        .filter(|&at| at < end && (at == 0 || ini[at - 1] == b'\n'))
        .ok_or_else(|| bad("has no DefaultLoadingScreen"))?;
    let line_end = find(line, b"\n").unwrap_or(ini.len());
    let mut at = find(line, LIST)
        .filter(|&at| at < line_end)
        .ok_or_else(|| bad("has no Background Images"))?
        + LIST.len();
    let mut entries = Vec::new();
    while ini.get(at) == Some(&b'"') {
        let close = find(at + 1, b"\"")
            .filter(|&c| c < line_end)
            .ok_or_else(|| bad("has an open quote"))?;
        entries.push(&ini[at..=close]);
        at = close + 1;
        match ini.get(at) {
            Some(b',') => at += 1,
            Some(b')') => break,
            _ => return Err(bad("isn't quoted paths")),
        }
    }
    if ini.get(at) != Some(&b')') || entries.len() != super::COUNT_ID as usize {
        return Err(bad(&format!(
            "has {} pictures, not the {} the stock tracks have",
            entries.len(),
            super::COUNT_ID
        )));
    }
    let Some((&last, _)) = own.last_key_value() else {
        return Ok(ini.to_vec());
    };
    if let Some((&id, _)) = own.first_key_value().filter(|(id, _)| **id < super::COUNT_ID) {
        return Err(bad(&format!("keeps track id {id}'s stock picture")));
    }
    let mut grown = Vec::new();
    for id in super::COUNT_ID..=last {
        grown.push(b',');
        match own.get(&id) {
            Some(path) if path.bytes().all(|c| c.is_ascii_graphic() && c != b'"') => {
                grown.extend_from_slice(format!("\"{path}\"").as_bytes())
            }
            Some(path) => return Err(bad(&format!("can't name {path}"))),
            None => grown.extend_from_slice(entries[0]),
        }
    }
    let mut out = ini[..at].to_vec();
    out.extend_from_slice(&grown);
    out.extend_from_slice(&ini[at..]);
    Ok(out)
}

/// The stock loading texture package `stock` showing the PNG `png` instead, cropped to the texture's shape.
pub fn texture(stock: &[u8], png: &[u8]) -> Result<Vec<u8>> {
    let picture = decode(png)?;
    let zen = Zen::parse(stock)?;
    let mut why = Error::Other(format!("{} has no exports", zen.name));
    for i in 0..zen.exports().len() {
        match pixels(zen.export_data(i)?, &picture) {
            Ok(bytes) => return Ok(zen.replace_export(i, &bytes)?),
            Err(e) => why = e,
        }
    }
    Err(why)
}

/// A decoded picture, 8-bit RGBA.
struct Picture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn decode(png: &[u8]) -> Result<Picture> {
    let bad = |e: String| Error::Other(format!("the loading art isn't a PNG the build reads: {e}"));
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| bad(e.to_string()))?;
    let mut buf = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or_else(|| bad("too large".into()))?
    ];
    let info = reader.next_frame(&mut buf).map_err(|e| bad(e.to_string()))?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err(bad("indexed colour is not expanded".into())),
    };
    Ok(Picture {
        width: info.width,
        height: info.height,
        rgba,
    })
}

/// The pixel formats a loading texture is swapped in, by the name its platform data gives.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Format {
    Dxt1,
    Dxt5,
    Bc7,
    Bgra8,
}

impl Format {
    fn of(name: &str) -> Option<Format> {
        match name {
            "PF_DXT1" => Some(Format::Dxt1),
            "PF_DXT5" => Some(Format::Dxt5),
            "PF_BC7" => Some(Format::Bc7),
            "PF_B8G8R8A8" => Some(Format::Bgra8),
            _ => None,
        }
    }

    fn size(self, width: u32, height: u32) -> usize {
        let blocks = width.div_ceil(4) as usize * height.div_ceil(4) as usize;
        match self {
            Format::Dxt1 => blocks * 8,
            Format::Dxt5 | Format::Bc7 => blocks * 16,
            Format::Bgra8 => width as usize * height as usize * 4,
        }
    }
}

/// Where the one mip of a Texture2D export's platform data is: its size, format and inline bytes.
#[derive(Debug, PartialEq)]
struct Mip {
    width: u32,
    height: u32,
    format: Format,
    at: usize,
    len: usize,
}

/// The platform data's pixel format FString (`PF_...`, its length before it): where its length is, and its name.
fn pixel_format(export: &[u8]) -> Option<(usize, &str)> {
    (4..export.len().saturating_sub(3)).find_map(|i| {
        if &export[i..i + 3] != b"PF_" {
            return None;
        }
        let n = u32::from_le_bytes(export[i - 4..i].try_into().ok()?) as usize;
        let (last, text) = export
            .get(i..i + n)
            .filter(|_| (4..=32).contains(&n))?
            .split_last()?;
        let named = *last == 0 && text.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_');
        named
            .then(|| std::str::from_utf8(text).ok().map(|t| (i - 4, t)))
            .flatten()
    })
}

fn mip(export: &[u8]) -> Result<Mip> {
    let bad = |why: &str| Error::Other(format!("the stock loading texture {why}"));
    let (f, name) = pixel_format(export).ok_or_else(|| bad("has no pixel format"))?;
    let format =
        Format::of(name).ok_or_else(|| bad(&format!("is {name}, not DXT1, DXT5, BC7 or B8G8R8A8")))?;
    let int = |at: usize| {
        export
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| bad("is cut short"))
    };
    if f < 12 {
        return Err(bad("has no size before its pixel format"));
    }
    let (width, height) = (int(f - 12)?, int(f - 8)?);
    let after = f + 4 + name.len() + 1;
    let (first, mips, flags) = (int(after)?, int(after + 4)?, int(after + 8)?);
    let (count, size) = (int(after + 12)?, int(after + 16)?);
    if first != 0 || mips != 1 {
        return Err(bad(&format!("has {mips} mips from mip {first}, not one")));
    }
    if flags & BULKDATA_FORCE_INLINE == 0 || flags & BULKDATA_SIZE_64BIT != 0 {
        return Err(bad(&format!(
            "keeps its pixels outside the package (bulk data flags {flags:#x})"
        )));
    }
    let len = format.size(width, height);
    let at = after + 28;
    if count as usize != len || size as usize != len {
        return Err(bad(&format!(
            "has {size} bytes of pixels for {width}x{height}, not {len}"
        )));
    }
    if at + len > export.len() {
        return Err(bad("is cut short"));
    }
    Ok(Mip {
        width,
        height,
        format,
        at,
        len,
    })
}

fn pixels(export: &[u8], picture: &Picture) -> Result<Vec<u8>> {
    let m = mip(export)?;
    let rgb = cover(picture, m.width, m.height);
    let blocks = match m.format {
        Format::Dxt1 => bc1(&rgb, m.width, m.height),
        Format::Dxt5 => bc1(&rgb, m.width, m.height)
            .chunks(8)
            .flat_map(|colour| {
                [255, 255, 0, 0, 0, 0, 0, 0]
                    .into_iter()
                    .chain(colour.iter().copied())
            })
            .collect(),
        Format::Bc7 => {
            if m.width % 4 != 0 || m.height % 4 != 0 {
                return Err(Error::Other(format!(
                    "the stock loading texture is BC7 at {}x{}, not a whole number of blocks",
                    m.width, m.height
                )));
            }
            let rgba: Vec<u8> = rgb.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
            bc7_enc::encode_rgba(&rgba, m.width as usize, m.height as usize)?
        }
        Format::Bgra8 => rgb.chunks(3).flat_map(|p| [p[2], p[1], p[0], 255]).collect(),
    };
    let mut out = export.to_vec();
    out[m.at..m.at + m.len].copy_from_slice(&blocks);
    Ok(out)
}

/// The picture scaled to cover `width` x `height` and cropped to its middle, bilinear, on black where it is clear;
/// 8-bit RGB.
fn cover(p: &Picture, width: u32, height: u32) -> Vec<u8> {
    let (sw, sh) = (p.width as f32, p.height as f32);
    let scale = (width as f32 / sw).max(height as f32 / sh);
    let (ox, oy) = (
        (sw - width as f32 / scale) / 2.0,
        (sh - height as f32 / scale) / 2.0,
    );
    let at = |x: usize, y: usize, c: usize| {
        let i = (y * p.width as usize + x) * 4;
        p.rgba[i + c] as f32 * p.rgba[i + 3] as f32 / 255.0
    };
    let mut out = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height {
        let fy = ((y as f32 + 0.5) / scale + oy - 0.5).clamp(0.0, sh - 1.0);
        let (y0, ty) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(p.height as usize - 1);
        for x in 0..width {
            let fx = ((x as f32 + 0.5) / scale + ox - 0.5).clamp(0.0, sw - 1.0);
            let (x0, tx) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(p.width as usize - 1);
            for c in 0..3 {
                let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
                let bottom = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
                out.push((top * (1.0 - ty) + bottom * ty).round() as u8);
            }
        }
    }
    out
}

/// 8-bit RGB pixels as DXT1 (BC1) blocks, opaque: each block's ends on its colours' main axis, every pixel the
/// nearest of the four colours between them.
fn bc1(rgb: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut out = Vec::with_capacity(w.div_ceil(4) * h.div_ceil(4) * 8);
    for by in (0..h).step_by(4) {
        for bx in (0..w).step_by(4) {
            let mut block = [[0f32; 3]; 16];
            for (k, px) in block.iter_mut().enumerate() {
                let (x, y) = ((bx + k % 4).min(w - 1), (by + k / 4).min(h - 1));
                let i = (y * w + x) * 3;
                *px = [rgb[i] as f32, rgb[i + 1] as f32, rgb[i + 2] as f32];
            }
            out.extend_from_slice(&bc1_block(&block));
        }
    }
    out
}

fn bc1_block(px: &[[f32; 3]; 16]) -> [u8; 8] {
    let mean = px.iter().fold([0f32; 3], |m, p| {
        [m[0] + p[0] / 16.0, m[1] + p[1] / 16.0, m[2] + p[2] / 16.0]
    });
    let mut cov = [[0f32; 3]; 3];
    for p in px {
        let d = [p[0] - mean[0], p[1] - mean[1], p[2] - mean[2]];
        for (i, row) in cov.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v += d[i] * d[j];
            }
        }
    }
    let widest = (0..3)
        .max_by(|&a, &b| cov[a][a].total_cmp(&cov[b][b]))
        .unwrap_or(0);
    let mut axis = [0, 1, 2].map(|i| if i == widest { 1f32 } else { 0.0 });
    for _ in 0..8 {
        let next = [0, 1, 2].map(|i| cov[i][0] * axis[0] + cov[i][1] * axis[1] + cov[i][2] * axis[2]);
        let n = (next[0] * next[0] + next[1] * next[1] + next[2] * next[2]).sqrt();
        if n < 1e-6 {
            break;
        }
        axis = next.map(|v| v / n);
    }
    let along =
        |p: &[f32; 3]| (p[0] - mean[0]) * axis[0] + (p[1] - mean[1]) * axis[1] + (p[2] - mean[2]) * axis[2];
    let (lo, hi) = px
        .iter()
        .map(along)
        .fold((f32::MAX, f32::MIN), |(l, h), t| (l.min(t), h.max(t)));
    let end = |t: f32| [0, 1, 2].map(|i| (mean[i] + axis[i] * t).clamp(0.0, 255.0));
    let (mut c0, mut c1) = (to565(end(hi)), to565(end(lo)));
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    let (p0, p1) = (from565(c0), from565(c1));
    let palette = [
        p0,
        p1,
        [0, 1, 2].map(|i| (2.0 * p0[i] + p1[i]) / 3.0),
        [0, 1, 2].map(|i| (p0[i] + 2.0 * p1[i]) / 3.0),
    ];
    let mut indices = 0u32;
    if c0 != c1 {
        for (k, p) in px.iter().enumerate() {
            let dist = |q: &[f32; 3]| (0..3).map(|i| (p[i] - q[i]) * (p[i] - q[i])).sum::<f32>();
            let best = (0..4)
                .min_by(|&a, &b| dist(&palette[a]).total_cmp(&dist(&palette[b])))
                .unwrap_or(0);
            indices |= (best as u32) << (2 * k);
        }
    }
    let mut out = [0u8; 8];
    out[..2].copy_from_slice(&c0.to_le_bytes());
    out[2..4].copy_from_slice(&c1.to_le_bytes());
    out[4..].copy_from_slice(&indices.to_le_bytes());
    out
}

fn to565(c: [f32; 3]) -> u16 {
    let q = |v: f32, top: f32| ((v * top / 255.0).round() as u16).min(top as u16);
    (q(c[0], 31.0) << 11) | (q(c[1], 63.0) << 5) | q(c[2], 31.0)
}

fn from565(c: u16) -> [f32; 3] {
    let (r, g, b) = ((c >> 11) & 31, (c >> 5) & 63, c & 31);
    [
        ((r << 3) | (r >> 2)) as f32,
        ((g << 2) | (g >> 4)) as f32,
        ((b << 3) | (b >> 2)) as f32,
    ]
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use swofty_formats::texture::{Codec, decode_pixels};

    use super::super::SLOTS;
    use super::*;
    use crate::games::f1_manager_24::build::stock::{Paks, Stock};

    fn png_of(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, width, height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(rgba).unwrap();
        }
        out
    }

    const DXT1: &[u8] = b"\x08\0\0\0PF_DXT1\0";

    fn export(width: u32, height: u32, format: &[u8], mips: u32, flags: u32) -> (Vec<u8>, usize, usize) {
        let name = std::str::from_utf8(&format[4..format.len() - 1]).unwrap();
        let len = Format::of(name).map_or(8, |f| f.size(width, height));
        let mut e = vec![0xAB; 20];
        for v in [width, height, 1] {
            e.extend_from_slice(&v.to_le_bytes());
        }
        e.extend_from_slice(format);
        for v in [0, mips, flags, len as u32, len as u32] {
            e.extend_from_slice(&v.to_le_bytes());
        }
        e.extend_from_slice(&815u64.to_le_bytes());
        let at = e.len();
        e.extend(std::iter::repeat_n(0x11, len));
        for v in [width, height, 1] {
            e.extend_from_slice(&v.to_le_bytes());
        }
        (e, at, len)
    }

    fn max_error(a: &[u8], b: &[u8]) -> u8 {
        a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
    }

    #[test]
    fn every_stock_slot_but_sochi_has_a_loading_image_of_its_own() {
        for s in SLOTS {
            assert_eq!(package(s.id).is_none(), s.key == "sochi", "{}", s.key);
        }
        assert_eq!(
            package(8).as_deref(),
            Some("F1Manager24/Content/Loading/Tracks/Paul_Ricard/PaulRicard.uasset")
        );
        assert_eq!(package(0), None);
        assert_eq!(package(29), None);
    }

    #[test]
    fn dxt1_keeps_flat_colours_and_gradients_close() {
        let (w, h) = (8u32, 8u32);
        let mut rgb = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgb.extend_from_slice(&if x < 4 && y < 4 {
                    [200, 30, 40]
                } else if x >= 4 && y < 4 {
                    [0, 0, 0]
                } else {
                    [(x * 30) as u8, (x * 20 + y * 2) as u8, 128]
                });
            }
        }
        let decoded = decode_pixels(Codec::Bc1, w, h, &bc1(&rgb, w, h)).unwrap();
        let back: Vec<u8> = decoded.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        assert!(decoded.chunks(4).all(|p| p[3] == 255));
        assert!(max_error(&back[..12], &rgb[..12]) <= 4, "{:?}", &back[..12]);
        assert!(max_error(&back, &rgb) <= 16, "{back:?}");
    }

    #[test]
    fn the_picture_covers_the_texture_from_its_middle() {
        let columns = [
            [255, 0, 0],
            [255, 0, 0],
            [0, 255, 0],
            [0, 255, 0],
            [0, 0, 255],
            [0, 0, 255],
        ];
        let rgba: Vec<u8> = (0..2)
            .flat_map(|_| columns.iter().flat_map(|c| [c[0], c[1], c[2], 255]))
            .collect();
        let p = Picture {
            width: 6,
            height: 2,
            rgba,
        };
        assert_eq!(cover(&p, 2, 2), [0, 255, 0].repeat(4));
        let wide = cover(&p, 12, 4);
        assert_eq!(&wide[..3], &[255, 0, 0]);
        assert_eq!(&wide[wide.len() - 3..], &[0, 0, 255]);
        let clear = Picture {
            width: 1,
            height: 1,
            rgba: vec![255, 255, 255, 0],
        };
        assert_eq!(cover(&clear, 1, 1), [0, 0, 0]);
    }

    #[test]
    fn the_texture_takes_the_png_in_place_of_its_pixels() {
        let png = png_of(16, 8, &[30, 120, 220, 255].repeat(16 * 8));
        let formats: [(&[u8], Codec); 3] = [
            (DXT1, Codec::Bc1),
            (b"\x08\0\0\0PF_DXT5\0", Codec::Bc3),
            (b"\x07\0\0\0PF_BC7\0", Codec::Bc7),
        ];
        for (format, codec) in formats {
            let (e, at, len) = export(8, 4, format, 1, 0x48);
            let out = pixels(&e, &decode(&png).unwrap()).unwrap();
            assert_eq!(out.len(), e.len());
            assert_eq!(&out[..at], &e[..at]);
            assert_eq!(&out[at + len..], &e[at + len..]);
            let decoded = decode_pixels(codec, 8, 4, &out[at..at + len]).unwrap();
            for p in decoded.chunks(4) {
                assert!(max_error(p, &[30, 120, 220, 255]) <= 4, "{codec:?} {p:?}");
            }
        }
        let (e, at, len) = export(8, 4, b"\x0c\0\0\0PF_B8G8R8A8\0", 1, 0x48);
        let out = pixels(&e, &decode(&png).unwrap()).unwrap();
        assert_eq!((out.len(), len), (e.len(), 8 * 4 * 4));
        assert_eq!(&out[at..at + len], [220, 120, 30, 255].repeat(8 * 4));
    }

    #[test]
    fn a_texture_other_than_one_inline_mip_in_a_known_format_is_refused() {
        let picture = decode(&png_of(1, 1, &[1, 2, 3, 255])).unwrap();
        let cases = [
            (
                export(8, 4, b"\x0d\0\0\0PF_FloatRGBA\0", 1, 0x48).0,
                "is PF_FloatRGBA, not DXT1",
            ),
            (vec![0; 64], "has no pixel format"),
            (export(8, 4, DXT1, 2, 0x48).0, "has 2 mips"),
            (export(8, 4, DXT1, 1, 0x100).0, "outside the package"),
        ];
        for (e, why) in cases {
            let err = pixels(&e, &picture).unwrap_err().to_string();
            assert!(err.contains(why), "{why}: {err}");
        }
        let (mut short, _, _) = export(8, 4, DXT1, 1, 0x48);
        short.truncate(short.len() - 20);
        assert!(
            pixels(&short, &picture)
                .unwrap_err()
                .to_string()
                .contains("is cut short")
        );
    }

    fn stock_mip(package: &[u8]) -> Result<(Mip, Vec<u8>)> {
        let zen = Zen::parse(package)?;
        let mut why = Error::Other(format!("{} has no exports", zen.name));
        for i in 0..zen.exports().len() {
            let data = zen.export_data(i)?;
            match mip(data) {
                Ok(m) => return Ok((m, data.to_vec())),
                Err(e) => why = Error::Other(format!("export {i} of {}: {e}", zen.exports().len())),
            }
        }
        Err(why)
    }

    #[test]
    fn the_real_loading_images_take_a_png_in_place() {
        let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
            return;
        };
        let paks = Paks::new(&game_dir);
        let mut wrong = Vec::new();
        for s in SLOTS {
            if let Some(rel) = package(s.id) {
                match paks.package(&rel).and_then(|p| stock_mip(&p)) {
                    Ok((m, _)) if (m.width, m.height) == (3840, 2160) => {}
                    Ok((m, _)) => wrong.push(format!("{rel}: {}x{}", m.width, m.height)),
                    Err(e) => wrong.push(format!("{rel}: {e}")),
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        let rel = package(8).unwrap();
        let stock = paks.package(&rel).unwrap();
        let mut rgba = [30, 120, 220, 255].repeat(64 * 36);
        rgba[..4].copy_from_slice(&[250, 250, 250, 255]);
        let out = texture(&stock, &png_of(64, 36, &rgba)).unwrap();
        assert_eq!(out.len(), stock.len());
        let (m, data) = stock_mip(&out).unwrap();
        let decoded = decode_pixels(Codec::Bc1, m.width, m.height, &data[m.at..m.at + m.len]).unwrap();
        let px = |x: usize, y: usize| &decoded[(y * 3840 + x) * 4..(y * 3840 + x) * 4 + 3];
        assert!(
            max_error(px(1920, 1080), &[30, 120, 220]) <= 4,
            "{:?}",
            px(1920, 1080)
        );
        assert!(
            max_error(px(3839, 2159), &[30, 120, 220]) <= 4,
            "{:?}",
            px(3839, 2159)
        );
        assert!(px(0, 0).iter().all(|&c| c > 200), "{:?}", px(0, 0));
        assert_eq!(Zen::parse(&out).unwrap().name, Zen::parse(&stock).unwrap().name);
        let (_, name, object) = own("Swofty38");
        let renamed = Zen::parse(&out).unwrap().rename(&name).unwrap();
        let zen = Zen::parse(&renamed).unwrap();
        assert_eq!(zen.name, name);
        assert!(zen.names.iter().any(|n| n == "Swofty38"));
        assert!(
            !zen.names.iter().any(|n| n.contains("PaulRicard")),
            "{:?}",
            zen.names
        );
        assert_eq!(stock_mip(&renamed).unwrap().0, m);
        let ini = paks.file(CONFIG).unwrap();
        let grown = images(
            &ini,
            &BTreeMap::from([(29, object.clone()), (38, object.clone())]),
        )
        .unwrap();
        let list = listed(&grown);
        assert_eq!(
            (list.len(), list[0].as_str()),
            (39, "\"/Game/Loading/Loading01.Loading01\"")
        );
        assert_eq!(list[..27], listed(&ini)[..]);
        assert_eq!(list[38], format!("\"{object}\""));
        assert_eq!(
            grown.len() - ini.len(),
            list[27..].iter().map(|e| e.len() + 1).sum::<usize>()
        );
    }

    fn ini(pictures: usize) -> Vec<u8> {
        let list: Vec<String> = (0..pictures)
            .map(|i| format!("\"/Game/Loading/P{i}.P{i}\""))
            .collect();
        format!(
            "[/Script/Engine.Other]\r\nA=1\r\n[/Script/AsyncLoadingScreen.LoadingScreenSettings]\r\n\
             StartupLoadingScreen=(Background=(Images=(\"/Game/Startup.Startup\"),ImageStretch=Fill))\r\n\
             DefaultLoadingScreen=(Shown=True,Background=(Images=({}),ImageStretch=Fill),Layout=ALSL_Center)\r\n\
             [Internationalization]\r\nB=2\r\n",
            list.join(",")
        )
        .into_bytes()
    }

    fn own_paths(ids: &[u32]) -> BTreeMap<u32, String> {
        ids.iter()
            .map(|&id| (id, own(&format!("Swofty{id}")).2))
            .collect()
    }

    fn listed(ini: &[u8]) -> Vec<String> {
        let text = String::from_utf8_lossy(ini);
        let line = text
            .lines()
            .find(|l| l.starts_with("DefaultLoadingScreen="))
            .unwrap();
        let list = &line[line.find("Background=(Images=(").unwrap() + 20..];
        list[..list.find(')').unwrap()]
            .split(',')
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn a_new_id_names_its_own_copy_of_a_stock_picture() {
        assert_eq!(
            own("Swofty38"),
            (
                "F1Manager24/Content/Loading/Tracks/Swofty38/Swofty38.uasset".to_owned(),
                "/Game/Loading/Tracks/Swofty38/Swofty38".to_owned(),
                "/Game/Loading/Tracks/Swofty38/Swofty38.Swofty38".to_owned()
            )
        );
        assert!(package(TEMPLATE).is_some_and(|p| p.ends_with("PaulRicard.uasset")));
    }

    #[test]
    fn the_list_grows_to_the_highest_new_id_and_keeps_every_stock_byte() {
        let stock = ini(27);
        let grown = images(&stock, &own_paths(&[38, 29])).unwrap();
        let list = listed(&grown);
        assert_eq!(list.len(), 39);
        assert_eq!(list[..27], listed(&stock)[..]);
        assert_eq!(list[29], "\"/Game/Loading/Tracks/Swofty29/Swofty29.Swofty29\"");
        assert_eq!(list[38], "\"/Game/Loading/Tracks/Swofty38/Swofty38.Swofty38\"");
        for i in [27, 28, 30, 37] {
            assert_eq!(list[i], list[0], "{i}");
        }
        let end = b"),ImageStretch=Fill),Layout";
        let at = stock.windows(end.len()).position(|w| w == end).unwrap();
        let added = grown.len() - stock.len();
        assert_eq!(&grown[..at], &stock[..at]);
        assert_eq!(&grown[at + added..], &stock[at..]);
        assert_eq!(images(&stock, &BTreeMap::new()).unwrap(), stock);
    }

    #[test]
    fn a_list_unlike_the_stock_one_is_refused() {
        let cases = [
            (ini(26), own_paths(&[38]), "has 26 pictures, not the 27"),
            (
                b"[/Script/Engine.Other]\r\nA=1\r\n".to_vec(),
                own_paths(&[38]),
                "no section",
            ),
            (ini(27), own_paths(&[16]), "keeps track id 16's stock picture"),
            (
                ini(27),
                BTreeMap::from([(29, "/Game/A \"B\".B".to_owned())]),
                "can't name",
            ),
        ];
        for (ini, own, why) in cases {
            let err = images(&ini, &own).unwrap_err().to_string();
            assert!(err.contains(why), "{why}: {err}");
        }
    }

    #[test]
    fn a_file_that_isnt_a_png_is_refused() {
        let err = decode(b"not a png").err().unwrap().to_string();
        assert!(err.contains("isn't a PNG the build reads"), "{err}");
    }
}
