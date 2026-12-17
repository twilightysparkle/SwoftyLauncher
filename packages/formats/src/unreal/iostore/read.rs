use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;

use super::header::{ContainerHeader, StoreEntry};
use super::{
    ChunkId, ChunkKind, FLAG_ENCRYPTED, FLAG_INDEXED, FLAG_SIGNED, TOC_HEADER_SIZE, TOC_MAGIC, package_id,
    package_name,
};
use crate::bytes::Reader;
use crate::unreal::archive::{count, string};
use crate::unreal::{AesKey, Compression, align16, relative};
use crate::{Error, Result, io_at};

const NONE: u32 = u32::MAX;

#[derive(Debug, Clone, Copy)]
struct Block {
    offset: u64,
    compressed: u32,
    uncompressed: u32,
    method: u8,
}

/// A file the directory index names, with the chunk it is stored in. `path` starts at the game root, like
/// `F1Manager24/Content/Database/Volta.uasset`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: String,
    pub chunk: ChunkId,
    pub size: u64,
}

pub struct Container<R = File> {
    pub version: u8,
    pub container_id: u64,
    pub flags: u8,
    pub block_size: u32,
    pub mount: String,
    ids: Vec<ChunkId>,
    spans: Vec<(u64, u64)>,
    seeds: Vec<i32>,
    overflow: Vec<u32>,
    by_id: HashMap<ChunkId, usize>,
    blocks: Vec<Block>,
    methods: Vec<Compression>,
    hashes: Vec<[u8; 32]>,
    files: Vec<FileEntry>,
    by_path: HashMap<String, usize>,
    ucas: Mutex<R>,
    ucas_len: u64,
    key: Option<AesKey>,
}

impl<R> std::fmt::Debug for Container<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Container")
            .field("version", &self.version)
            .field("container_id", &format_args!("{:016x}", self.container_id))
            .field("flags", &self.flags)
            .field("chunks", &self.ids.len())
            .field("files", &self.files.len())
            .finish()
    }
}

/// The FNV-1 style hash the TOC's perfect hash table is built with.
pub(crate) fn hash_with_seed(seed: u32, id: &ChunkId) -> u64 {
    let mut hash = if seed != 0 {
        seed as u64
    } else {
        0xcbf2_9ce4_8422_2325
    };
    for &b in &id.0 {
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3) ^ b as u64;
    }
    hash
}

fn be40(b: &[u8]) -> u64 {
    b.iter().fold(0, |v, &x| v << 8 | x as u64)
}

fn le(b: &[u8]) -> u64 {
    b.iter().rev().fold(0, |v, &x| v << 8 | x as u64)
}

impl Container<File> {
    /// Opens a `.utoc` and the `.ucas` next to it.
    pub fn open(utoc: &Path, key: Option<&AesKey>) -> Result<Self> {
        let toc = std::fs::read(utoc).map_err(io_at(utoc))?;
        let ucas_path = utoc.with_extension("ucas");
        let ucas = File::open(&ucas_path).map_err(io_at(&ucas_path))?;
        Self::parse(&toc, ucas, key).map_err(|e| match e {
            Error::Format(m) => Error::Format(format!("{}: {m}", utoc.display())),
            e => e,
        })
    }
}

impl<R: Read + Seek> Container<R> {
    pub fn parse(toc: &[u8], mut ucas: R, key: Option<&AesKey>) -> Result<Self> {
        if !toc.starts_with(TOC_MAGIC) {
            return Err(Error::Magic {
                offset: 0,
                expected: "an IoStore TOC",
            });
        }
        let mut h = Reader::new(toc, 16);
        let version = h.u8()?;
        if !(3..=5).contains(&version) {
            return Err(Error::Format(format!(
                "TOC version {version} is not supported (3 to 5 are)"
            )));
        }
        h.take(3)?;
        let header_size = h.u32()? as usize;
        let entry_count = h.u32()? as usize;
        let block_count = h.u32()? as usize;
        let block_entry_size = h.u32()? as usize;
        let method_count = h.u32()? as usize;
        let method_length = h.u32()? as usize;
        let block_size = h.u32()?;
        let directory_size = h.u32()? as usize;
        let partitions = h.u32()?;
        let container_id = h.u64()?;
        h.take(16)?;
        let flags = h.u8()?;
        h.take(3)?;
        let seed_count = h.u32()? as usize;
        let _partition_size = h.u64()?;
        let overflow_count = h.u32()? as usize;
        if header_size != TOC_HEADER_SIZE || block_entry_size != 12 || block_size == 0 {
            return Err(Error::Format(format!(
                "TOC header size {header_size}, block entry size {block_entry_size} or block size {block_size} is not what UE 5 writes"
            )));
        }
        if partitions > 1 {
            return Err(Error::Format(format!(
                "the container is split into {partitions} partitions, which is not supported"
            )));
        }
        let (seed_count, overflow_count) = match version {
            5 => (seed_count, overflow_count),
            4 => (seed_count, 0),
            _ => (0, 0),
        };
        let encrypted = flags & FLAG_ENCRYPTED != 0;
        let key = key.cloned();
        if encrypted && key.is_none() {
            return Err(Error::Format(
                "the container is encrypted and no AES key was given".into(),
            ));
        }

        let mut r = Reader::new(toc, header_size);
        let ids = (0..entry_count)
            .map(|_| r.array().map(ChunkId))
            .collect::<Result<Vec<_>>>()?;
        let spans = (0..entry_count)
            .map(|_| {
                let b = r.take(10)?;
                Ok((be40(&b[..5]), be40(&b[5..])))
            })
            .collect::<Result<Vec<_>>>()?;
        let seeds = (0..seed_count)
            .map(|_| r.u32().map(|v| v as i32))
            .collect::<Result<Vec<_>>>()?;
        let overflow = (0..overflow_count).map(|_| r.u32()).collect::<Result<Vec<_>>>()?;
        let blocks = (0..block_count)
            .map(|_| {
                let b = r.take(12)?;
                Ok(Block {
                    offset: le(&b[..5]),
                    compressed: le(&b[5..8]) as u32,
                    uncompressed: le(&b[8..11]) as u32,
                    method: b[11],
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let methods = (0..method_count)
            .map(|_| {
                let name = r.take(method_length)?;
                let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
                Ok(Compression::from_name(&String::from_utf8_lossy(&name[..end])))
            })
            .collect::<Result<Vec<_>>>()?;
        if flags & FLAG_SIGNED != 0 {
            let hash_size = r.u32()? as usize;
            r.take(hash_size * 2)?;
            r.take(block_count * 20)?;
        }
        let mut mount = String::new();
        let mut files = Vec::new();
        if flags & FLAG_INDEXED != 0 && directory_size > 0 {
            let mut index = r.take(directory_size)?.to_vec();
            if let (true, Some(key)) = (encrypted, &key) {
                key.decrypt(&mut index)?;
            }
            let (m, list) = directory(&index).map_err(|e| match (encrypted, e) {
                (true, Error::Format(m)) => {
                    Error::Format(format!("{m} (the container is encrypted: is the AES key right?)"))
                }
                (true, Error::Eof(at)) => Error::Format(format!(
                    "the directory index ends early at {at:#x} (the container is encrypted: is the AES key right?)"
                )),
                (_, e) => e,
            })?;
            mount = m;
            let base = relative(&mount).to_owned();
            for (path, toc_index) in list {
                let i = toc_index as usize;
                let (chunk, size) = ids.get(i).map(|id| (*id, spans[i].1)).ok_or_else(|| {
                    Error::Format(format!("{path} points at TOC entry {i}, past the table"))
                })?;
                files.push(FileEntry {
                    path: format!("{base}{path}"),
                    chunk,
                    size,
                });
            }
        }
        let hashes = (0..entry_count)
            .map(|_| {
                let hash: [u8; 32] = r.array()?;
                r.u8()?;
                Ok(hash)
            })
            .collect::<Result<Vec<_>>>()
            .unwrap_or_default();

        let ucas_len = ucas.seek(SeekFrom::End(0))?;
        let by_id = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let by_path = files
            .iter()
            .enumerate()
            .map(|(i, f)| (f.path.to_ascii_lowercase(), i))
            .collect();
        Ok(Self {
            version,
            container_id,
            flags,
            block_size,
            mount,
            ids,
            spans,
            seeds,
            overflow,
            by_id,
            blocks,
            methods,
            hashes,
            files,
            by_path,
            ucas: Mutex::new(ucas),
            ucas_len,
            key,
        })
    }

    pub fn files(&self) -> &[FileEntry] {
        &self.files
    }

    pub fn chunk_ids(&self) -> &[ChunkId] {
        &self.ids
    }

    /// The 32-byte hash field of each chunk's TOC entry, in TOC order.
    pub fn chunk_hashes(&self) -> &[[u8; 32]] {
        &self.hashes
    }

    pub fn file(&self, path: &str) -> Option<&FileEntry> {
        let key = relative(path).replace('\\', "/").to_ascii_lowercase();
        self.by_path.get(&key).map(|&i| &self.files[i])
    }

    /// Finds a chunk the way the engine does: through the perfect hash table when the TOC has one, else by id.
    pub fn find(&self, id: &ChunkId) -> Option<usize> {
        if self.seeds.is_empty() {
            return self.by_id.get(id).copied();
        }
        self.perfect_slot(id).or_else(|| {
            self.overflow
                .iter()
                .map(|&i| i as usize)
                .find(|&i| self.ids.get(i) == Some(id))
        })
    }

    pub(crate) fn perfect_slot(&self, id: &ChunkId) -> Option<usize> {
        let n = self.ids.len() as u64;
        let seed = *self
            .seeds
            .get((hash_with_seed(0, id) % self.seeds.len() as u64) as usize)?;
        let slot = match seed {
            0 => return None,
            s if s < 0 => (-(s as i64) - 1) as usize,
            s => (hash_with_seed(s as u32, id) % n) as usize,
        };
        (self.ids.get(slot) == Some(id)).then_some(slot)
    }

    /// The compression methods the TOC lists, in the order blocks name them (1-based).
    pub fn compression_methods(&self) -> &[Compression] {
        &self.methods
    }

    /// Where the last block of the container ends in the `.ucas`; a `.ucas` shorter than this is cut off.
    pub fn data_end(&self) -> u64 {
        let encrypted = self.flags & FLAG_ENCRYPTED != 0;
        self.blocks
            .iter()
            .map(|b| {
                let stored = match encrypted {
                    true => align16(b.compressed as usize) as u64,
                    false => b.compressed as u64,
                };
                b.offset + stored
            })
            .max()
            .unwrap_or(0)
    }

    /// The length of the `.ucas`.
    pub fn data_len(&self) -> u64 {
        self.ucas_len
    }

    pub fn has_perfect_hash(&self) -> bool {
        !self.seeds.is_empty()
    }

    pub fn read_chunk(&self, id: &ChunkId) -> Result<Vec<u8>> {
        let i = self
            .find(id)
            .ok_or_else(|| Error::Format(format!("{id:?} is not in the container")))?;
        self.read_index(i)
    }

    fn read_index(&self, i: usize) -> Result<Vec<u8>> {
        let (offset, len) = self.spans[i];
        if len == 0 {
            return Ok(Vec::new());
        }
        let bs = self.block_size as u64;
        let first = (offset / bs) as usize;
        let last = ((offset + len - 1) / bs) as usize;
        let blocks = self
            .blocks
            .get(first..=last)
            .ok_or_else(|| Error::Format(format!("chunk {:?} runs past the block table", self.ids[i])))?;
        let mut ucas = self.ucas.lock().unwrap_or_else(|p| p.into_inner());
        let mut out = Vec::with_capacity((last - first + 1) * bs as usize);
        for b in blocks {
            let stored = match self.flags & FLAG_ENCRYPTED != 0 {
                true => align16(b.compressed as usize) as u64,
                false => b.compressed as u64,
            };
            if b.offset + stored > self.ucas_len {
                return Err(Error::Format(format!(
                    "a block of chunk {:?} at {:#x} runs past the end of the .ucas",
                    self.ids[i], b.offset
                )));
            }
            let mut data = vec![0; stored as usize];
            ucas.seek(SeekFrom::Start(b.offset))?;
            ucas.read_exact(&mut data)?;
            if let (true, Some(key)) = (self.flags & FLAG_ENCRYPTED != 0, &self.key) {
                key.decrypt(&mut data)?;
            }
            data.truncate(b.compressed as usize);
            if b.method == 0 {
                if data.len() != b.uncompressed as usize {
                    return Err(Error::Format(format!(
                        "a stored block of chunk {:?} has {} bytes, not {}",
                        self.ids[i],
                        data.len(),
                        b.uncompressed
                    )));
                }
                out.extend_from_slice(&data);
            } else {
                let method = self.methods.get(b.method as usize - 1).ok_or_else(|| {
                    Error::Format(format!(
                        "a block names compression method {}, which the TOC does not list",
                        b.method
                    ))
                })?;
                out.extend_from_slice(&method.decompress(&data, b.uncompressed as usize)?);
            }
        }
        let start = (offset - first as u64 * bs) as usize;
        let end = start + len as usize;
        if end > out.len() {
            return Err(Error::Format(format!(
                "chunk {:?} needs {end} bytes but its blocks hold {}",
                self.ids[i],
                out.len()
            )));
        }
        out.truncate(end);
        out.drain(..start);
        Ok(out)
    }

    /// Reads the file at `path` (with or without the `../../../` prefix, any case).
    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        let file = self
            .file(path)
            .ok_or_else(|| Error::Format(format!("{path} is not in the container")))?;
        self.read_chunk(&file.chunk)
    }

    /// Reads a package's export bundle chunk, named by package (`/Game/Database/Volta`) or by file
    /// (`F1Manager24/Content/Database/Volta.uasset`).
    pub fn read_package(&self, name: &str) -> Result<Vec<u8>> {
        let package = if name.contains('.') {
            package_name(name).ok_or_else(|| Error::Format(format!("{name} is not a cooked package path")))?
        } else {
            name.to_owned()
        };
        self.read_chunk(&ChunkId::new(
            package_id(&package),
            0,
            ChunkKind::ExportBundleData,
        ))
    }

    pub fn has_chunk(&self, id: &ChunkId) -> bool {
        self.find(id).is_some()
    }

    pub fn header(&self) -> Result<ContainerHeader> {
        let id = ChunkId::new(self.container_id, 0, ChunkKind::ContainerHeader);
        ContainerHeader::parse(&self.read_chunk(&id)?)
    }

    pub fn store_entry(&self, package_id: u64) -> Result<Option<StoreEntry>> {
        Ok(self.header()?.entry(package_id).cloned())
    }
}

fn directory(index: &[u8]) -> Result<(String, Vec<(String, u32)>)> {
    let mut r = Reader::new(index, 0);
    let mount = string(&mut r)?;
    let n = count(&mut r, 16)?;
    let dirs = (0..n)
        .map(|_| Ok([r.u32()?, r.u32()?, r.u32()?, r.u32()?]))
        .collect::<Result<Vec<_>>>()?;
    let n = count(&mut r, 12)?;
    let files = (0..n)
        .map(|_| Ok([r.u32()?, r.u32()?, r.u32()?]))
        .collect::<Result<Vec<_>>>()?;
    let n = count(&mut r, 4)?;
    let names = (0..n).map(|_| string(&mut r)).collect::<Result<Vec<_>>>()?;
    let name = |i: u32| -> Result<&str> {
        names
            .get(i as usize)
            .map(String::as_str)
            .ok_or_else(|| Error::Format(format!("the directory index names string {i}, past the table")))
    };
    let mut out = Vec::with_capacity(files.len());
    if dirs.is_empty() {
        return Ok((mount, out));
    }
    let mut stack = vec![(0u32, String::new())];
    let mut seen = 0usize;
    while let Some((d, prefix)) = stack.pop() {
        seen += 1;
        if seen > dirs.len() {
            return Err(Error::Format("the directory index has a loop".into()));
        }
        let [dir_name, child, _, first_file] = *dirs.get(d as usize).ok_or_else(|| {
            Error::Format(format!("the directory index names directory {d}, past the table"))
        })?;
        let here = if dir_name == NONE {
            prefix
        } else {
            format!("{prefix}{}/", name(dir_name)?)
        };
        let mut f = first_file;
        let mut steps = 0;
        while f != NONE {
            let [file_name, next, toc] = *files.get(f as usize).ok_or_else(|| {
                Error::Format(format!("the directory index names file {f}, past the table"))
            })?;
            out.push((format!("{here}{}", name(file_name)?), toc));
            f = next;
            steps += 1;
            if steps > files.len() {
                return Err(Error::Format("the directory index has a loop".into()));
            }
        }
        let mut c = child;
        let mut steps = 0;
        while c != NONE {
            stack.push((c, here.clone()));
            c = dirs.get(c as usize).ok_or_else(|| {
                Error::Format(format!("the directory index names directory {c}, past the table"))
            })?[2];
            steps += 1;
            if steps > dirs.len() {
                return Err(Error::Format("the directory index has a loop".into()));
            }
        }
    }
    Ok((mount, out))
}
