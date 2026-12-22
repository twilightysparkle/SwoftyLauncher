use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use super::header::{ContainerHeader, StoreEntry};
use super::{ChunkId, ChunkKind, FLAG_INDEXED, TOC_HEADER_SIZE, TOC_MAGIC, package_id, package_name};
use crate::unreal::archive::{put_len, put_string, put_u8, put_u32, put_u64};
use crate::unreal::cityhash::name_id;
use crate::unreal::pak::PakWriter;
use crate::unreal::{relative, zen};
use crate::{Error, Result, io_at};

const BLOCK_SIZE: u32 = 0x10000;
const VERSION: u8 = 5;
const NONE: u32 = u32::MAX;

struct Chunk {
    id: ChunkId,
    path: Option<String>,
    data: Data,
}

type Load = Box<dyn Fn() -> Result<Vec<u8>> + Send + Sync>;

enum Data {
    Held(Vec<u8>),
    Later(Load),
}

impl Data {
    fn load(&self) -> Result<Cow<'_, [u8]>> {
        Ok(match self {
            Self::Held(data) => Cow::Borrowed(data),
            Self::Later(load) => Cow::Owned(load()?),
        })
    }
}

/// Writes an uncompressed, unencrypted IoStore container: its `.utoc` (with a directory index and no perfect hash
/// table, which the engine then looks chunks up in by id) and `.ucas`, with a container header chunk listing every
/// package added with [`ContainerWriter::add_package`].
pub struct ContainerWriter {
    name: String,
    mount: String,
    chunks: Vec<Chunk>,
    packages: Vec<(u64, StoreEntry)>,
}

impl ContainerWriter {
    /// `name` is the container's file name without extension, such as `zzzz_swofty_P`: the engine derives the
    /// container id from it.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            mount: "../../../".into(),
            chunks: Vec::new(),
            packages: Vec::new(),
        }
    }

    pub fn container_id(&self) -> u64 {
        name_id(&self.name)
    }

    /// Adds a cooked package (`.uasset` or `.umap` zen bytes) at `path`, such as
    /// `F1Manager24/Content/Database/Volta.uasset`, with its store entry. Returns the package id.
    pub fn add_package(&mut self, path: &str, data: Vec<u8>, store: StoreEntry) -> Result<u64> {
        self.package(path, Data::Held(data), store)
    }

    /// [`ContainerWriter::add_package`] with bytes that `load` reads only as the container is written, so they
    /// are held one chunk at a time.
    pub fn add_package_later(
        &mut self,
        path: &str,
        load: impl Fn() -> Result<Vec<u8>> + Send + Sync + 'static,
        store: StoreEntry,
    ) -> Result<u64> {
        self.package(path, Data::Later(Box::new(load)), store)
    }

    fn package(&mut self, path: &str, data: Data, store: StoreEntry) -> Result<u64> {
        if ChunkKind::for_path(path) != Some(ChunkKind::ExportBundleData) {
            return Err(Error::Format(format!("{path} is not a .uasset or .umap package")));
        }
        let name = package_name(path)
            .ok_or_else(|| Error::Format(format!("{path} is not under a Content folder")))?;
        let id = package_id(&name);
        self.chunk(ChunkId::new(id, 0, ChunkKind::ExportBundleData), Some(path), data);
        self.packages.retain(|(p, _)| *p != id);
        self.packages.push((id, store));
        Ok(id)
    }

    /// Adds a package whose store entry follows from the package alone, which holds when it imports no other
    /// packages (only script classes).
    pub fn add_standalone_package(&mut self, path: &str, data: Vec<u8>) -> Result<u64> {
        let store = zen::Package::parse(&data)?.standalone_store_entry()?;
        self.add_package(path, data, store)
    }

    /// Adds a package's bulk data file (`.ubulk`, `.m.ubulk` or `.uptnl`) at `path`.
    pub fn add_file(&mut self, path: &str, data: Vec<u8>) -> Result<()> {
        self.file(path, Data::Held(data))
    }

    /// [`ContainerWriter::add_file`] with bytes that `load` reads only as the container is written.
    pub fn add_file_later(
        &mut self,
        path: &str,
        load: impl Fn() -> Result<Vec<u8>> + Send + Sync + 'static,
    ) -> Result<()> {
        self.file(path, Data::Later(Box::new(load)))
    }

    fn file(&mut self, path: &str, data: Data) -> Result<()> {
        let kind = match ChunkKind::for_path(path) {
            Some(ChunkKind::ExportBundleData) | None => {
                return Err(Error::Format(format!(
                    "{path} is not a bulk data file; add packages with add_package"
                )));
            }
            Some(kind) => kind,
        };
        let name = package_name(path)
            .ok_or_else(|| Error::Format(format!("{path} is not under a Content folder")))?;
        self.chunk(ChunkId::new(package_id(&name), 0, kind), Some(path), data);
        Ok(())
    }

    /// Adds a chunk, listed in the directory index at `path` when one is given. A chunk with the same id replaces
    /// the earlier one.
    pub fn add_chunk(&mut self, id: ChunkId, path: Option<&str>, data: Vec<u8>) {
        self.chunk(id, path, Data::Held(data));
    }

    fn chunk(&mut self, id: ChunkId, path: Option<&str>, data: Data) {
        let path = path.map(|p| relative(p).replace('\\', "/"));
        self.chunks.retain(|c| c.id != id);
        self.chunks.push(Chunk { id, path, data });
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    pub fn write(&self, utoc: &mut impl Write, ucas: &mut impl Write) -> Result<()> {
        let header = self.header_chunk()?;
        let chunks: Vec<&Chunk> = self.chunks.iter().chain([&header]).collect();
        let mut stored = Vec::with_capacity(chunks.len());
        for c in &chunks {
            let data = c.data.load()?;
            ucas.write_all(&data)?;
            stored.push((data.len() as u64, chunk_hash(&data)));
        }
        utoc.write_all(&self.toc(&chunks, &stored)?)?;
        Ok(())
    }

    pub fn to_bytes(&self) -> Result<(Vec<u8>, Vec<u8>)> {
        let (mut toc, mut cas) = (Vec::new(), Vec::new());
        self.write(&mut toc, &mut cas)?;
        Ok((toc, cas))
    }

    /// Writes `<name>.utoc`, `<name>.ucas` and the companion `<name>.pak` the engine mounts the container
    /// through, into `dir`. The pak carries the loose (non-package) files; it may be empty.
    pub fn write_set(&self, dir: &Path, pak: &PakWriter) -> Result<[PathBuf; 3]> {
        let paths = ["utoc", "ucas", "pak"].map(|ext| dir.join(format!("{}.{ext}", self.name)));
        self.write_files(&paths[0], &paths[1])?;
        removing_on_failure(&paths, || {
            std::fs::write(&paths[2], pak.to_bytes()?).map_err(io_at(&paths[2]))
        })?;
        Ok(paths)
    }

    /// [`ContainerWriter::write`] into the files `utoc` and `ucas`; neither is left when it fails.
    pub fn write_files(&self, utoc: &Path, ucas: &Path) -> Result<()> {
        removing_on_failure(&[utoc, ucas], || self.create_files(utoc, ucas))
    }

    fn create_files(&self, utoc: &Path, ucas: &Path) -> Result<()> {
        let paths = [utoc, ucas];
        let create = |p: &Path| File::create(p).map(BufWriter::new).map_err(io_at(p));
        let (mut utoc, mut ucas) = (create(paths[0])?, create(paths[1])?);
        self.write(&mut utoc, &mut ucas).map_err(|e| match e {
            Error::Io(source) => Error::IoAt {
                path: paths[1].to_path_buf(),
                source,
            },
            e => e,
        })?;
        utoc.flush().map_err(io_at(paths[0]))?;
        ucas.flush().map_err(io_at(paths[1]))?;
        Ok(())
    }

    fn header_chunk(&self) -> Result<Chunk> {
        let header = ContainerHeader {
            container_id: self.container_id(),
            packages: self.packages.clone(),
            optional_packages: Vec::new(),
        };
        Ok(Chunk {
            id: ChunkId::new(self.container_id(), 0, ChunkKind::ContainerHeader),
            path: None,
            data: Data::Held(header.to_bytes()?),
        })
    }

    /// The TOC for `chunks` stored back to back in the .ucas, each starting a new block of the virtual stream.
    fn toc(&self, chunks: &[&Chunk], stored: &[(u64, [u8; 32])]) -> Result<Vec<u8>> {
        let bs = BLOCK_SIZE as u64;
        let mut cas_at = 0u64;
        let mut spans = Vec::with_capacity(chunks.len());
        let mut blocks = Vec::new();
        let mut virtual_at = 0u64;
        for &(len, _) in stored {
            spans.push((virtual_at, len));
            for at in (0..len).step_by(BLOCK_SIZE as usize) {
                let part = (len - at).min(bs);
                blocks.push((cas_at, part as u32));
                cas_at += part;
            }
            virtual_at += len.div_ceil(bs) * bs;
        }
        if virtual_at >= 1 << 40 || cas_at >= 1 << 40 {
            return Err(Error::Format(
                "the container is too large for 40-bit offsets".into(),
            ));
        }

        let directory = self.directory(chunks)?;

        let mut toc = Vec::new();
        toc.extend_from_slice(TOC_MAGIC);
        put_u8(&mut toc, VERSION);
        toc.extend_from_slice(&[0; 3]);
        put_u32(&mut toc, TOC_HEADER_SIZE as u32);
        put_u32(&mut toc, chunks.len() as u32);
        put_u32(&mut toc, blocks.len() as u32);
        put_u32(&mut toc, 12);
        put_u32(&mut toc, 0);
        put_u32(&mut toc, 32);
        put_u32(&mut toc, BLOCK_SIZE);
        put_u32(&mut toc, directory.len() as u32);
        put_u32(&mut toc, 1);
        put_u64(&mut toc, self.container_id());
        toc.extend_from_slice(&[0; 16]);
        put_u8(&mut toc, FLAG_INDEXED);
        toc.extend_from_slice(&[0; 3]);
        put_u32(&mut toc, 0);
        put_u64(&mut toc, u64::MAX);
        put_u32(&mut toc, 0);
        put_u32(&mut toc, 0);
        toc.extend_from_slice(&[0; 40]);
        debug_assert_eq!(toc.len(), TOC_HEADER_SIZE);

        for c in chunks {
            toc.extend_from_slice(&c.id.0);
        }
        for &(offset, len) in &spans {
            toc.extend_from_slice(&offset.to_be_bytes()[3..]);
            toc.extend_from_slice(&len.to_be_bytes()[3..]);
        }
        for &(offset, len) in &blocks {
            toc.extend_from_slice(&offset.to_le_bytes()[..5]);
            toc.extend_from_slice(&len.to_le_bytes()[..3]);
            toc.extend_from_slice(&len.to_le_bytes()[..3]);
            put_u8(&mut toc, 0);
        }
        toc.extend_from_slice(&directory);
        for (_, hash) in stored {
            toc.extend_from_slice(hash);
            put_u8(&mut toc, 0);
        }
        Ok(toc)
    }

    fn directory(&self, chunks: &[&Chunk]) -> Result<Vec<u8>> {
        #[derive(Default)]
        struct Dir {
            dirs: BTreeMap<String, Dir>,
            files: Vec<(String, u32)>,
        }
        let mut root = Dir::default();
        for (i, c) in chunks.iter().enumerate() {
            let Some(path) = &c.path else { continue };
            let mut parts: Vec<&str> = path.split('/').collect();
            let file = parts.pop().filter(|f| !f.is_empty());
            let file = match file {
                Some(f) if !parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") => f,
                _ => {
                    return Err(Error::Format(format!(
                        "{path:?} is not a file path a container can hold"
                    )));
                }
            };
            let mut dir = &mut root;
            for p in parts {
                dir = dir.dirs.entry(p.to_owned()).or_default();
            }
            dir.files.push((file.to_owned(), i as u32));
        }

        let mut strings: Vec<String> = Vec::new();
        let mut string_at: BTreeMap<String, u32> = BTreeMap::new();
        let mut intern = |s: &str| -> u32 {
            if let Some(&i) = string_at.get(s) {
                return i;
            }
            let i = strings.len() as u32;
            strings.push(s.to_owned());
            string_at.insert(s.to_owned(), i);
            i
        };
        let mut dirs: Vec<[u32; 4]> = vec![[NONE; 4]];
        let mut files: Vec<[u32; 3]> = Vec::new();
        let mut queue = vec![(0usize, &root)];
        while let Some((at, dir)) = queue.pop() {
            let mut next_file = NONE;
            for (name, toc) in dir.files.iter().rev() {
                files.push([intern(name), next_file, *toc]);
                next_file = files.len() as u32 - 1;
            }
            dirs[at][3] = next_file;
            let mut next_dir = NONE;
            let mut children = Vec::new();
            for (name, child) in dir.dirs.iter().rev() {
                dirs.push([intern(name), NONE, next_dir, NONE]);
                next_dir = dirs.len() as u32 - 1;
                children.push((next_dir as usize, child));
            }
            dirs[at][1] = next_dir;
            queue.extend(children);
        }

        let mut out = Vec::new();
        put_string(&mut out, &self.mount)?;
        put_len(&mut out, dirs.len())?;
        for d in &dirs {
            for v in d {
                put_u32(&mut out, *v);
            }
        }
        put_len(&mut out, files.len())?;
        for f in &files {
            for v in f {
                put_u32(&mut out, *v);
            }
        }
        put_len(&mut out, strings.len())?;
        for s in &strings {
            put_string(&mut out, s)?;
        }
        Ok(out)
    }
}

/// Runs `write` and, when it fails, deletes `files`, so no part of a set is left behind.
fn removing_on_failure(files: &[impl AsRef<Path>], write: impl FnOnce() -> Result<()>) -> Result<()> {
    write().inspect_err(|_| {
        for file in files {
            std::fs::remove_file(file).ok();
        }
    })
}

/// The chunk hash UE 5.1 stores in the TOC: the first 20 bytes of the chunk's BLAKE3 hash, zero-padded.
pub(crate) fn chunk_hash(data: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    out[..20].copy_from_slice(&blake3::hash(data).as_bytes()[..20]);
    out
}
