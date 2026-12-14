//! Pak files, versions 1 to 11. Reading covers the legacy index, the v10+ encoded entries with their full directory
//! index, compressed blocks and AES-encrypted indexes and entries; writing makes v11 paks with stored entries.

mod read;
mod write;

#[cfg(test)]
mod tests;

pub use read::PakReader;
pub use write::PakWriter;

use super::Compression;

pub const MAGIC: u32 = 0x5a6f_12e1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Version {
    V1,
    V2,
    V3,
    V4,
    V5,
    V6,
    V7,
    V8A,
    V8B,
    V9,
    V10,
    V11,
}

impl Version {
    pub fn major(self) -> u32 {
        match self {
            Self::V1 => 1,
            Self::V2 => 2,
            Self::V3 => 3,
            Self::V4 => 4,
            Self::V5 => 5,
            Self::V6 => 6,
            Self::V7 => 7,
            Self::V8A | Self::V8B => 8,
            Self::V9 => 9,
            Self::V10 => 10,
            Self::V11 => 11,
        }
    }

    fn footer_size(self) -> usize {
        match self {
            Self::V1 | Self::V2 | Self::V3 => 44,
            Self::V4 | Self::V5 | Self::V6 => 45,
            Self::V7 => 61,
            Self::V8A => 189,
            Self::V9 => 222,
            Self::V8B | Self::V10 | Self::V11 => 221,
        }
    }

    fn from_footer(major: u32, footer_size: usize) -> Option<Self> {
        let v = match major {
            1 => Self::V1,
            2 => Self::V2,
            3 => Self::V3,
            4 => Self::V4,
            5 => Self::V5,
            6 => Self::V6,
            7 => Self::V7,
            8 if footer_size == 189 => Self::V8A,
            8 => Self::V8B,
            9 => Self::V9,
            10 => Self::V10,
            11 => Self::V11,
            _ => return None,
        };
        (v.footer_size() == footer_size).then_some(v)
    }

    fn method_slots(self) -> usize {
        match self {
            Self::V8A => 4,
            v if v >= Self::V8B => 5,
            _ => 0,
        }
    }

    /// The size of the entry record written in front of an entry's data.
    fn header_size(self, compressed: bool, blocks: usize) -> u64 {
        let mut n = 8 + 8 + 8 + 20 + if self == Self::V8A { 1 } else { 4 };
        if self == Self::V1 {
            n += 8;
        }
        if self >= Self::V3 {
            if compressed {
                n += 4 + 16 * blocks as u64;
            }
            n += 1 + 4;
        }
        n
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Block {
    start: u64,
    end: u64,
}

/// One file in a pak. `path` is relative to the game root (`F1Manager24/Content/...`): the pak's mount point with
/// its leading `../` taken off, then the file's own path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub offset: u64,
    pub size: u64,
    pub uncompressed_size: u64,
    pub compression: Option<Compression>,
    pub encrypted: bool,
    blocks: Vec<Block>,
    block_size: u32,
}

const FLAG_ENCRYPTED: u8 = 0x01;
const FLAG_DELETED: u8 = 0x02;

pub(crate) fn fnv64_path(path: &str, seed: u64) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET.wrapping_add(seed);
    for unit in path.to_lowercase().encode_utf16() {
        for b in unit.to_le_bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(PRIME);
        }
    }
    hash
}
