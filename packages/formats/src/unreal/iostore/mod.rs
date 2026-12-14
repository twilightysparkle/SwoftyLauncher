//! IoStore containers (a `.utoc` table of contents and its `.ucas` data, TOC versions 3 to 5) and the container
//! header chunk that lists each package's store entry.

mod header;
mod read;
mod write;

#[cfg(test)]
mod tests;

pub use header::{ContainerHeader, StoreEntry};
pub use read::{Container, FileEntry};
pub use write::ContainerWriter;

use super::cityhash::name_id;
use super::relative;

pub const TOC_MAGIC: &[u8; 16] = b"-==--==--==--==-";
pub const TOC_HEADER_SIZE: usize = 144;

pub const FLAG_COMPRESSED: u8 = 0x01;
pub const FLAG_ENCRYPTED: u8 = 0x02;
pub const FLAG_SIGNED: u8 = 0x04;
pub const FLAG_INDEXED: u8 = 0x08;

/// The UE 5 chunk types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ChunkKind {
    ExportBundleData = 1,
    BulkData = 2,
    OptionalBulkData = 3,
    MemoryMappedBulkData = 4,
    ScriptObjects = 5,
    ContainerHeader = 6,
    ExternalFile = 7,
    ShaderCodeLibrary = 8,
    ShaderCode = 9,
    PackageStoreEntry = 10,
    DerivedData = 11,
    EditorDerivedData = 12,
    PackageResource = 13,
}

impl ChunkKind {
    pub fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            1 => Self::ExportBundleData,
            2 => Self::BulkData,
            3 => Self::OptionalBulkData,
            4 => Self::MemoryMappedBulkData,
            5 => Self::ScriptObjects,
            6 => Self::ContainerHeader,
            7 => Self::ExternalFile,
            8 => Self::ShaderCodeLibrary,
            9 => Self::ShaderCode,
            10 => Self::PackageStoreEntry,
            11 => Self::DerivedData,
            12 => Self::EditorDerivedData,
            13 => Self::PackageResource,
            _ => return None,
        })
    }

    /// The chunk a cooked file becomes: `.uasset`/`.umap` the package itself, `.ubulk` its bulk data, `.m.ubulk`
    /// its memory-mapped bulk data and `.uptnl` its optional bulk data.
    pub fn for_path(path: &str) -> Option<Self> {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".uasset") || lower.ends_with(".umap") {
            Some(Self::ExportBundleData)
        } else if lower.ends_with(".m.ubulk") {
            Some(Self::MemoryMappedBulkData)
        } else if lower.ends_with(".ubulk") {
            Some(Self::BulkData)
        } else if lower.ends_with(".uptnl") {
            Some(Self::OptionalBulkData)
        } else {
            None
        }
    }
}

/// A 12-byte chunk id: a 64-bit id (a package id, or the container id for its header), a big-endian 16-bit index
/// and the chunk type in the last byte.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChunkId(pub [u8; 12]);

impl std::fmt::Debug for ChunkId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ChunkId({:016x}:{}:{})", self.id(), self.index(), self.0[11])
    }
}

impl ChunkId {
    pub fn new(id: u64, index: u16, kind: ChunkKind) -> Self {
        let mut b = [0; 12];
        b[..8].copy_from_slice(&id.to_le_bytes());
        b[8..10].copy_from_slice(&index.to_be_bytes());
        b[11] = kind as u8;
        Self(b)
    }

    pub fn id(&self) -> u64 {
        u64::from_le_bytes(self.0[..8].try_into().expect("8 bytes"))
    }

    pub fn index(&self) -> u16 {
        u16::from_be_bytes([self.0[8], self.0[9]])
    }

    pub fn kind(&self) -> Option<ChunkKind> {
        ChunkKind::from_u8(self.0[11])
    }
}

/// A package's id: CityHash64 of its lowercased name, for example `/Game/Database/Volta`.
pub fn package_id(name: &str) -> u64 {
    name_id(name)
}

/// The package a cooked file belongs to: `F1Manager24/Content/Database/Volta.uasset` is `/Game/Database/Volta`,
/// `Engine/Content/X.uasset` is `/Engine/X` and a plugin's `Plugins/<Name>/Content/X.uasset` is `/<Name>/X`.
pub fn package_name(path: &str) -> Option<String> {
    let path = relative(path).replace('\\', "/");
    let lower = path.to_ascii_lowercase();
    let ext = [".m.ubulk", ".uasset", ".umap", ".ubulk", ".uptnl", ".uexp"]
        .into_iter()
        .find(|e| lower.ends_with(e))?;
    let stem = &path[..path.len() - ext.len()];
    let at = stem.to_ascii_lowercase().find("/content/")?;
    let (root, rest) = (&stem[..at], &stem[at + "/content/".len()..]);
    if rest.is_empty() {
        return None;
    }
    let mount = if root.eq_ignore_ascii_case("engine") {
        "Engine"
    } else if root.to_ascii_lowercase().contains("/plugins/") {
        root.rsplit('/').next()?
    } else if !root.contains('/') && !root.is_empty() {
        "Game"
    } else {
        return None;
    };
    Some(format!("/{mount}/{rest}"))
}
