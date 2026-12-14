//! The TrackInformationSystem's height tiles (track wetness, puddles, rubber, skid marks): how many a track's
//! `tod/trackinfo_<code>.trackinfobin` holds, and the block size the build asks the in-game core for when a track
//! needs more than the game's 100 (`native/src/core/guards/tracks/trackinfo_tiles_guard.cpp`).
//!
//! F1 25 keeps the tiles in one block of 100 tiles of 128 x 128 u16 and copies every tile of the file into it with no
//! bound: a file with more than 100 tiles (tile 0 included) writes past the block and the game ends the session with
//! `Ne heap error 0x16 in heap TRACK_INFO`. The core's guard makes the block larger; it reads the size from
//! `SWOFTY_TRACKINFO_TILES` or, when that is unset, from `trackinfo_tiles` in `swofty/assets.json`, which the build
//! writes only for a profile with a track that needs it.

use std::path::Path;

use swofty_formats::erp::Erp;

use crate::{Error, Result};

/// The game's block: 100 tiles, tile 0 included.
pub const STOCK_TILES: u32 = 100;
/// The smallest block the build asks for, the guard's `on`: it leaves room for the tiles the game adds at run time.
pub const DEFAULT_TILES: u32 = 256;
/// The largest block the guard sets (16 MiB of the 52 MiB TRACK_INFO heap).
pub const MAX_TILES: u32 = 512;
/// The manifest key that asks for a block size without a large file.
pub const MANIFEST_KEY: &str = "trackinfo_tiles";
const TILE_BYTES: usize = 0x8000;
const SUFFIX: &str = ".trackinfobin";

/// How many tiles a trackinfobin holds, tile 0 included. The stock files are big-endian: a version, a count of time of
/// day records (0), a count of cell keys and that many 8-byte keys, seven floats (height range and scale, x and z
/// bounds), the tile count, then the tiles. A file with time of day records, or whose count does not fit the bytes that
/// follow, is counted by its size instead: every tile is 0x8000 bytes and the header is far smaller.
pub fn tiles(data: &[u8]) -> u32 {
    header_tiles(data).unwrap_or((data.len() / TILE_BYTES) as u32)
}

/// The tile count of a stock-layout header, when the tiles it counts follow it.
fn header_tiles(data: &[u8]) -> Option<u32> {
    let be = |at: usize| -> Option<u32> {
        data.get(at..at.checked_add(4)?)
            .map(|b| u32::from_be_bytes(b.try_into().expect("4 bytes")))
    };
    if be(4)? != 0 {
        return None;
    }
    let keys = be(8)? as usize;
    let at = 12usize.checked_add(keys.checked_mul(8)?)?.checked_add(28)?;
    let count = be(at)?;
    let fits = (count as usize)
        .checked_mul(TILE_BYTES)
        .is_some_and(|n| n <= data.len() - at - 4);
    fits.then_some(count)
}

/// The most tiles any trackinfobin in a track's archive holds; `None` when the archive has none.
pub fn archive_tiles(erp: &Path) -> Result<Option<u32>> {
    let mut most = None;
    for res in Erp::read_matching(erp, |n| n.ends_with(SUFFIX))? {
        let Some(fragment) = res.fragments.first() else {
            continue;
        };
        let n = tiles(&fragment.data()?);
        most = most.max(Some(n));
    }
    Ok(most)
}

/// The block sizes the guard can set: 128 and the multiples of 256, at most 512.
fn fit(tiles: u32) -> u32 {
    match tiles {
        0..=128 => 128,
        _ => tiles.div_ceil(256).saturating_mul(256).min(MAX_TILES),
    }
}

/// The manifest's `trackinfo_tiles`: `"on"` for 256 tiles or a number of tiles above 100, at most 512.
pub fn asked(track: &str, value: Option<&serde_json::Value>) -> Result<Option<u32>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let n = match value {
        serde_json::Value::String(s) if s == "on" => Some(DEFAULT_TILES as u64),
        serde_json::Value::Number(n) => n.as_u64(),
        _ => None,
    };
    match n {
        Some(n) if n > STOCK_TILES as u64 && n <= MAX_TILES as u64 => Ok(Some(fit(n as u32))),
        _ => Err(Error::Other(format!(
            "{track}: {MANIFEST_KEY} is {value}; give \"on\" (256 tiles) or a number of height tiles above {STOCK_TILES} and at most {MAX_TILES}"
        ))),
    }
}

/// The block a track needs: `None` when its trackinfobin fits the game's block and its manifest asks for nothing.
/// A file with more tiles than the game's block gets at least 256, so the game can still add tiles at run time.
pub fn needed(file_tiles: Option<u32>, asked: Option<u32>) -> Option<u32> {
    let file = file_tiles
        .filter(|n| *n > STOCK_TILES)
        .map(|n| fit(n).max(DEFAULT_TILES));
    file.max(asked)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stock-layout trackinfobin with `keys` cell keys and `count` tiles.
    fn file(keys: u32, count: u32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&1u32.to_be_bytes());
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend_from_slice(&keys.to_be_bytes());
        for k in 0..keys {
            b.extend_from_slice(&k.to_be_bytes());
            b.extend_from_slice(&(k + 1).to_be_bytes());
        }
        for f in [0.0f32, 50.0, 0.01, -900.0, -700.0, 900.0, 700.0] {
            b.extend_from_slice(&f.to_be_bytes());
        }
        b.extend_from_slice(&count.to_be_bytes());
        b.resize(b.len() + count as usize * TILE_BYTES, 0);
        b
    }

    #[test]
    fn the_header_gives_the_tile_count() {
        assert_eq!(tiles(&file(94, 95)), 95);
        assert_eq!(tiles(&file(105, 106)), 106);
        assert_eq!(tiles(&file(0, 0)), 0);
    }

    #[test]
    fn a_file_the_header_does_not_explain_is_counted_by_its_size() {
        let mut odd = file(120, 121);
        odd[4..8].copy_from_slice(&3u32.to_be_bytes());
        assert_eq!(tiles(&odd), 121, "time of day records: counted by size");
        let mut short = file(10, 11);
        short.truncate(short.len() - TILE_BYTES);
        assert_eq!(tiles(&short), 10, "a count past the end: counted by size");
        assert_eq!(tiles(&[0, 1, 2]), 0, "too short for a header");
    }

    #[test]
    fn only_a_track_past_the_games_block_needs_a_larger_one() {
        assert_eq!(needed(None, None), None);
        assert_eq!(needed(Some(95), None), None, "a stock-sized file changes nothing");
        assert_eq!(
            needed(Some(100), None),
            None,
            "100 tiles, tile 0 included, fit the game's block"
        );
        assert_eq!(needed(Some(101), None), Some(256));
        assert_eq!(needed(Some(256), None), Some(256));
        assert_eq!(needed(Some(257), None), Some(512));
        assert_eq!(needed(Some(900), None), Some(512), "the guard holds at most 512");
        assert_eq!(
            needed(Some(95), Some(256)),
            Some(256),
            "the manifest asks for room to grow"
        );
        assert_eq!(
            needed(Some(300), Some(256)),
            Some(512),
            "the file's need wins over a smaller ask"
        );
    }

    #[test]
    fn the_manifest_key_takes_on_or_a_number_of_tiles() {
        use serde_json::json;
        assert_eq!(asked("ring", None).unwrap(), None);
        assert_eq!(asked("ring", Some(&json!("on"))).unwrap(), Some(256));
        assert_eq!(asked("ring", Some(&json!(101))).unwrap(), Some(128));
        assert_eq!(asked("ring", Some(&json!(200))).unwrap(), Some(256));
        assert_eq!(asked("ring", Some(&json!(512))).unwrap(), Some(512));
        for bad in [
            json!(100),
            json!(513),
            json!(-1),
            json!(2.5),
            json!("off"),
            json!(true),
        ] {
            let e = asked("ring", Some(&bad)).unwrap_err().to_string();
            assert!(e.contains("ring") && e.contains(MANIFEST_KEY), "{e}");
        }
    }
}
