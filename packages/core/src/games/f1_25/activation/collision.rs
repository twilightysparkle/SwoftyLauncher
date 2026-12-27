//! What an added track's collision tiles must keep to for F1 25 to read them right.
//!
//! The game rebuilds the leaf list of a tile in the older format (0x20002) as it loads. It keeps where each
//! leaf starts in 15 bits, in steps of 4 bytes, and how many triangles a leaf has in one byte, and checks
//! neither. Newer tiles carry a finished list.

/// The resource kind of a track's collision, a JPAK of `.vcqtc` tiles.
pub const KIND: &str = "TRN~";
const OLDER_FORMAT: usize = 0x20002;
const MOST_BYTES: usize = 0x8000 * 4;
/// The first leaf start the game can't keep: with every bit set it means an empty leaf.
pub(super) const FIRST_LOST_START: usize = 0x7fff * 4;
const CLOSE_BYTES: usize = MOST_BYTES / 10 * 9;
pub(super) const MOST_LEAF_TRIANGLES: usize = 255;
const NAMED_TILES: usize = 3;
/// The most bytes read for one leaf and for all leaves of a tile. Real tiles stay far below both; a damaged one
/// past them is left out, so it can't hold up a build.
const LONGEST_LEAF: usize = 0x2000;
const MOST_LEAF_READS: usize = 0x10_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileList {
    pub name: String,
    /// How large the game's rebuilt leaf list gets.
    pub bytes: usize,
    /// Leaves that start where the game can't point to.
    pub lost: usize,
    /// Leaves with more triangles than the game can count.
    pub crowded: usize,
}

pub(super) fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    usize::try_from(u32::from_le_bytes(bytes.try_into().ok()?)).ok()
}

impl TileList {
    /// Whether the game reads the tile wrong, not only close to it.
    pub fn is_wrong(&self) -> bool {
        self.lost > 0 || self.crowded > 0
    }
}

/// An older tile in a JPAK.
pub(super) struct Packed<'a> {
    pub name: String,
    pub data: &'a [u8],
    /// Where `data` starts in the JPAK.
    pub start: usize,
    /// Where the JPAK keeps the offset of its name, its size, its start and its size again.
    pub entry: usize,
}

/// The older tiles of a JPAK. A file that lies outside the data is left out.
pub(super) fn tiles(jpak: &[u8]) -> Vec<Packed<'_>> {
    if !jpak.starts_with(b"JPAK") {
        return Vec::new();
    }
    let count = u32_at(jpak, 8).unwrap_or(0);
    (0..count)
        .map(|i| 0x20 + i * 0x20)
        .map_while(|entry| Some((entry, jpak.get(entry..entry + 0x10)?)))
        .filter_map(|(entry, fields)| {
            let name = jpak.get(u32_at(fields, 0)?..)?;
            let name = String::from_utf8_lossy(&name[..name.iter().position(|b| *b == 0)?]).into_owned();
            let start = u32_at(fields, 8)?;
            let data = jpak.get(start..start.checked_add(u32_at(fields, 4)?)?)?;
            let older = name.ends_with(".vcqtc") && u32_at(data, 0) == Some(OLDER_FORMAT);
            older.then_some(Packed {
                name,
                data,
                start,
                entry,
            })
        })
        .collect()
}

/// How much of the game's rebuilt list a leaf of `count` triangles takes.
pub(super) fn list_bytes(count: usize) -> usize {
    (6 + 2 * count).next_multiple_of(4) + 4 * count
}

/// How many triangles an older leaf lists: a 2-byte index, then one step per byte up to 0xff, where 0xfe adds
/// to the next step instead of ending one.
fn leaf_triangles(leaf: &[u8], read: &mut usize) -> Option<usize> {
    let steps = leaf.get(2..)?;
    let end = steps.iter().take(LONGEST_LEAF).position(|b| *b == 0xff)?;
    *read += end + 1;
    (*read <= MOST_LEAF_READS).then(|| 1 + steps[..end].iter().filter(|b| **b != 0xfe).count())
}

pub(super) fn tile_list(name: &str, tile: &[u8]) -> Option<TileList> {
    let (nodes, triangles, leaves) = (u32_at(tile, 0x30)?, u32_at(tile, 0x38)?, u32_at(tile, 0x40)?);
    let mut list = TileList {
        name: name.to_owned(),
        bytes: 0,
        lost: 0,
        crowded: 0,
    };
    let mut read = 0;
    for node in tile.get(nodes..triangles)?.chunks_exact(2) {
        if node[0] & 0x80 == 0 || node == [0xff, 0xff] {
            continue;
        }
        let at = usize::from(u16::from_be_bytes([node[0] & 0x7f, node[1]]));
        let count = leaf_triangles(tile.get(leaves + at..)?, &mut read)?;
        list.lost += usize::from(list.bytes >= FIRST_LOST_START);
        list.crowded += usize::from(count > MOST_LEAF_TRIANGLES);
        list.bytes += list_bytes(count);
    }
    Some(list)
}

/// The tiles in the older format whose rebuilt leaf list is over a limit of the game or close to one.
pub fn tiles_to_mend(jpak: &[u8]) -> Vec<TileList> {
    tiles(jpak)
        .into_iter()
        .filter_map(|tile| tile_list(&tile.name, tile.data))
        .filter(|t| t.is_wrong() || t.bytes >= CLOSE_BYTES)
        .collect()
}

fn named(tiles: &[&TileList], detail: impl Fn(&TileList) -> String) -> String {
    let mut text: Vec<String> = tiles
        .iter()
        .take(NAMED_TILES)
        .map(|t| format!("{} ({})", t.name, detail(t)))
        .collect();
    match tiles.len().saturating_sub(NAMED_TILES) {
        0 => {}
        1 => text.push("1 more tile".to_owned()),
        n => text.push(format!("{n} more tiles")),
    }
    text.join(", ")
}

pub fn messages(who: &str, tiles: &[TileList]) -> Vec<String> {
    let mut notes = Vec::new();
    let lost: Vec<_> = tiles.iter().filter(|t| t.lost > 0).collect();
    if !lost.is_empty() {
        notes.push(format!(
            "{who} has collision tiles too detailed for the older tile format they are in: {}. F1 25 can use at most \
             {MOST_BYTES} bytes per tile and reads wrong data past that, so cars there can lose their position and \
             the game can crash. Ask the track's author to split these tiles into smaller ones.",
            named(&lost, |t| format!("{} bytes", t.bytes))
        ));
    }
    let crowded: Vec<_> = tiles.iter().filter(|t| t.crowded > 0).collect();
    if !crowded.is_empty() {
        notes.push(format!(
            "{who} has collision tiles with more than {MOST_LEAF_TRIANGLES} triangles in one spot: {}. F1 25 can't \
             count more there, so some of the ground or walls can be missing. Ask the track's author to split these \
             spots further.",
            named(&crowded, |t| match t.crowded {
                1 => "1 spot".to_owned(),
                n => format!("{n} spots"),
            })
        ));
    }
    let close: Vec<_> = tiles
        .iter()
        .filter(|t| t.lost == 0 && t.bytes >= CLOSE_BYTES)
        .collect();
    if !close.is_empty() {
        notes.push(format!(
            "{who} works, but has collision tiles close to the {MOST_BYTES} bytes F1 25 can use in the older tile \
             format: {}. For the track's author: split them before adding detail there.",
            named(&close, |t| format!("{} bytes", t.bytes))
        ));
    }
    notes
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An older tile with one leaf per entry of `leaves`, each listing that many triangles.
    pub fn older_tile(leaves: &[usize]) -> Vec<u8> {
        let mut nodes = Vec::new();
        let mut lists: Vec<u8> = Vec::new();
        let mut placed = std::collections::BTreeMap::new();
        for count in leaves {
            let at = *placed.entry(*count).or_insert_with(|| {
                let at = lists.len();
                lists.extend([0, 0]);
                lists.extend(vec![1; count - 1]);
                lists.push(0xff);
                at
            });
            nodes.extend((0x8000 | u16::try_from(at).unwrap()).to_be_bytes());
        }
        nodes.extend([0xff, 0xff]);
        let mut tile = vec![0; 0x90];
        let mut set = |at: usize, value: usize| {
            tile[at..at + 4].copy_from_slice(&u32::try_from(value).unwrap().to_le_bytes());
        };
        set(0, OLDER_FORMAT);
        set(0x30, 0x90);
        set(0x38, 0x90 + nodes.len());
        set(0x40, 0x90 + nodes.len());
        tile.extend(nodes);
        tile.extend(lists);
        tile
    }

    pub fn jpak(tiles: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = b"JPAK".to_vec();
        out.extend([0; 4]);
        out.extend(u32::try_from(tiles.len()).unwrap().to_le_bytes());
        out.extend([0; 4]);
        let mut rest = Vec::new();
        let start = 16 + 32 * tiles.len();
        for (name, tile) in tiles {
            out.extend([0; 16]);
            let name_at = start + rest.len();
            rest.extend(name.as_bytes());
            rest.push(0);
            let data_at = start + rest.len();
            rest.extend(tile);
            for value in [name_at, tile.len(), data_at, tile.len()] {
                out.extend(u32::try_from(value).unwrap().to_le_bytes());
            }
        }
        out.extend(rest);
        out
    }

    #[test]
    fn a_leaf_counts_its_steps_without_the_long_ones() {
        assert_eq!(leaf_triangles(&[0, 9, 0xff], &mut 0), Some(1));
        assert_eq!(leaf_triangles(&[0, 9, 1, 0xfe, 3, 0xff, 1], &mut 0), Some(3));
        assert_eq!(leaf_triangles(&[0, 9, 1], &mut 0), None);
    }

    #[test]
    fn a_tile_that_takes_too_much_reading_is_left_out() {
        let within = older_tile(&[8000; 100]);
        assert_eq!(tile_list("qt_00.vcqtc", &within).unwrap().crowded, 100);
        assert_eq!(tile_list("qt_00.vcqtc", &older_tile(&[8000; 140])), None);
        assert_eq!(tile_list("qt_00.vcqtc", &older_tile(&[0x2002])), None);
    }

    #[test]
    fn tiles_over_a_limit_or_close_to_one_are_found() {
        let mut newer = older_tile(&[60; 400]);
        newer[0] = 4;
        let found = tiles_to_mend(&jpak(&[
            ("qtsign.vcqtc", newer),
            ("qt_00.vcqtc", older_tile(&[60; 300])),
            ("qt_01.vcqtc", older_tile(&[60; 330])),
            ("qt_10.vcqtc", older_tile(&[60; 360])),
            ("qt_11.vcqtc", older_tile(&[255, 256])),
        ]));
        let tile = |name: &str, bytes, lost, crowded| TileList {
            name: name.to_owned(),
            bytes,
            lost,
            crowded,
        };
        assert_eq!(
            found,
            [
                tile("qt_01.vcqtc", 330 * 368, 0, 0),
                tile("qt_10.vcqtc", 360 * 368, 3, 0),
                tile("qt_11.vcqtc", 1536 + 1544, 0, 1),
            ]
        );
    }

    #[test]
    fn a_leaf_that_starts_on_the_last_step_is_lost() {
        let mut leaves = vec![84; 254];
        leaves.extend([168, 1]);
        let list = tile_list("qt_00.vcqtc", &older_tile(&leaves)).unwrap();
        assert_eq!((list.bytes, list.lost), (FIRST_LOST_START - 4 + 12, 0));
        leaves[254] = 169;
        let list = tile_list("qt_00.vcqtc", &older_tile(&leaves)).unwrap();
        assert_eq!((list.bytes, list.lost), (FIRST_LOST_START + 12, 1));
    }

    #[test]
    fn a_damaged_pack_is_left_alone() {
        let whole = jpak(&[("qt_10.vcqtc", older_tile(&[60; 360]))]);
        for end in [0, 3, 10, 40, 60, 200, whole.len() - 1] {
            assert!(tiles_to_mend(&whole[..end]).is_empty(), "{end}");
        }
        assert_eq!(tiles_to_mend(&whole).len(), 1);
    }

    #[test]
    fn the_warnings_name_the_tiles_and_what_to_do() {
        let tile = |name: &str, bytes, lost, crowded| TileList {
            name: name.to_owned(),
            bytes,
            lost,
            crowded,
        };
        assert_eq!(
            messages(
                "Test Ring",
                &[
                    tile("qt_00.vcqtc", 188_404, 512, 0),
                    tile("qt_01.vcqtc", 9000, 0, 1),
                    tile("qt_10.vcqtc", 127_616, 0, 0),
                ]
            ),
            [
                "Test Ring has collision tiles too detailed for the older tile format they are in: qt_00.vcqtc (188404 \
                 bytes). F1 25 can use at most 131072 bytes per tile and reads wrong data past that, so cars there can \
                 lose their position and the game can crash. Ask the track's author to split these tiles into smaller \
                 ones.",
                "Test Ring has collision tiles with more than 255 triangles in one spot: qt_01.vcqtc (1 spot). F1 25 \
                 can't count more there, so some of the ground or walls can be missing. Ask the track's author to split \
                 these spots further.",
                "Test Ring works, but has collision tiles close to the 131072 bytes F1 25 can use in the older tile \
                 format: qt_10.vcqtc (127616 bytes). For the track's author: split them before adding detail there.",
            ]
        );
        let many: Vec<_> = (0..5)
            .map(|i| tile(&format!("qt_{i}.vcqtc"), 140_000, 9, 0))
            .collect();
        let notes = messages("Test Ring", &many);
        assert!(
            notes[0].contains("qt_2.vcqtc (140000 bytes), 2 more tiles. F1 25"),
            "{notes:?}"
        );
        assert!(messages("Test Ring", &[]).is_empty());
    }
}
