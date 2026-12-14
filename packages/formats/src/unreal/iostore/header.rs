use crate::bytes::Reader;
use crate::unreal::archive::{count, put_i32, put_len, put_u32, put_u64};
use crate::{Error, Result};

const SIGNATURE: u32 = 0x496f_436e;
/// `EIoContainerHeaderVersion::OptionalSegmentPackages`, the UE 5.1 layout F1 Manager 2024 uses.
pub const VERSION: u32 = 2;
const ENTRY_SIZE: usize = 24;

/// What the package store knows about one package: its export and export bundle counts, the packages it imports
/// and the shader maps it needs. The loader reads these from the container header, not from the package.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoreEntry {
    pub export_count: i32,
    pub export_bundle_count: i32,
    pub imported_packages: Vec<u64>,
    pub shader_map_hashes: Vec<[u8; 20]>,
}

/// The container header chunk (versions 1 and 2, UE 5.1): the packages in the container with their store entries.
/// Redirects and localized packages are not kept; a written header has none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContainerHeader {
    pub container_id: u64,
    pub packages: Vec<(u64, StoreEntry)>,
    pub optional_packages: Vec<(u64, StoreEntry)>,
}

fn ids(r: &mut Reader) -> Result<Vec<u64>> {
    let n = count(r, 8)?;
    (0..n).map(|_| r.u64()).collect()
}

fn view(entries: &[u8], field: usize) -> Result<(usize, usize)> {
    let mut r = Reader::new(entries, field);
    let n = r.u32()? as usize;
    let offset = r.u32()? as usize;
    Ok((n, field + offset))
}

fn entries(data: &[u8], ids: &[u64]) -> Result<Vec<(u64, StoreEntry)>> {
    if data.len() < ids.len() * ENTRY_SIZE {
        return Err(Error::Format(format!(
            "the container header lists {} packages but has {} bytes of store entries",
            ids.len(),
            data.len()
        )));
    }
    let mut out = Vec::with_capacity(ids.len());
    for (i, &id) in ids.iter().enumerate() {
        let at = i * ENTRY_SIZE;
        let mut r = Reader::new(data, at);
        let export_count = r.u32()? as i32;
        let export_bundle_count = r.u32()? as i32;
        let (n, start) = view(data, at + 8)?;
        let mut r = Reader::new(data, start);
        let imported_packages = (0..n).map(|_| r.u64()).collect::<Result<_>>()?;
        let (n, start) = view(data, at + 16)?;
        let mut r = Reader::new(data, start);
        let shader_map_hashes = (0..n).map(|_| r.array()).collect::<Result<_>>()?;
        out.push((
            id,
            StoreEntry {
                export_count,
                export_bundle_count,
                imported_packages,
                shader_map_hashes,
            },
        ));
    }
    Ok(out)
}

fn put_entries(out: &mut Vec<u8>, packages: &[(u64, StoreEntry)]) -> Result<()> {
    let mut table = vec![0; packages.len() * ENTRY_SIZE];
    let mut tail = Vec::new();
    for (i, (_, e)) in packages.iter().enumerate() {
        let at = i * ENTRY_SIZE;
        table[at..at + 4].copy_from_slice(&e.export_count.to_le_bytes());
        table[at + 4..at + 8].copy_from_slice(&e.export_bundle_count.to_le_bytes());
        let mut field = |pos: usize, n: usize, bytes: &[u8], tail: &mut Vec<u8>| {
            let offset = if n == 0 {
                0
            } else {
                (table.len() + tail.len() - pos) as u32
            };
            table[pos..pos + 4].copy_from_slice(&(n as u32).to_le_bytes());
            table[pos + 4..pos + 8].copy_from_slice(&offset.to_le_bytes());
            tail.extend_from_slice(bytes);
        };
        let imports: Vec<u8> = e
            .imported_packages
            .iter()
            .flat_map(|id| id.to_le_bytes())
            .collect();
        field(at + 8, e.imported_packages.len(), &imports, &mut tail);
        let hashes: Vec<u8> = e.shader_map_hashes.concat();
        field(at + 16, e.shader_map_hashes.len(), &hashes, &mut tail);
    }
    table.extend_from_slice(&tail);
    put_len(out, table.len())?;
    out.extend_from_slice(&table);
    Ok(())
}

impl ContainerHeader {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data, 0);
        if r.u32()? != SIGNATURE {
            return Err(Error::Magic {
                offset: 0,
                expected: "an IoStore container header (IoCn)",
            });
        }
        let version = r.u32()?;
        if !(1..=2).contains(&version) {
            return Err(Error::Format(format!(
                "container header version {version} is not supported (only 1 and 2 are)"
            )));
        }
        let container_id = r.u64()?;
        let package_ids = ids(&mut r)?;
        let n = count(&mut r, 1)?;
        let packages = entries(r.take(n)?, &package_ids)?;
        let optional_packages = if version >= 2 {
            let optional_ids = ids(&mut r)?;
            let n = count(&mut r, 1)?;
            entries(r.take(n)?, &optional_ids)?
        } else {
            Vec::new()
        };
        Ok(Self {
            container_id,
            packages,
            optional_packages,
        })
    }

    pub fn entry(&self, package_id: u64) -> Option<&StoreEntry> {
        self.packages
            .iter()
            .find(|(id, _)| *id == package_id)
            .map(|(_, e)| e)
    }

    /// The version 2 layout, packages sorted by id, padded to a whole AES block like the engine's own headers.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        put_u32(&mut out, SIGNATURE);
        put_u32(&mut out, VERSION);
        put_u64(&mut out, self.container_id);
        for list in [&self.packages, &self.optional_packages] {
            let mut list = list.clone();
            list.sort_by_key(|(id, _)| *id);
            put_len(&mut out, list.len())?;
            for (id, _) in &list {
                put_u64(&mut out, *id);
            }
            put_entries(&mut out, &list)?;
        }
        put_u32(&mut out, 0);
        put_i32(&mut out, 0);
        put_i32(&mut out, 0);
        out.resize(crate::unreal::align16(out.len()), 0);
        Ok(out)
    }
}
