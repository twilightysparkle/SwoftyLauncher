use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;

use super::{Block, Entry, FLAG_DELETED, FLAG_ENCRYPTED, MAGIC, Version};
use crate::bytes::Reader;
use crate::unreal::archive::{bool32, count, i32, i64, string};
use crate::unreal::{AesKey, Compression, align16, relative};
use crate::{Error, Result, io_at};

struct Footer {
    version: Version,
    encrypted_index: bool,
    index_offset: u64,
    index_size: u64,
    methods: Vec<String>,
}

pub struct PakReader<R = File> {
    pub version: Version,
    pub mount: String,
    pub encrypted_index: bool,
    entries: Vec<Entry>,
    by_path: HashMap<String, usize>,
    file: Mutex<R>,
    len: u64,
    key: Option<AesKey>,
}

impl<R> std::fmt::Debug for PakReader<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PakReader")
            .field("version", &self.version)
            .field("mount", &self.mount)
            .field("entries", &self.entries.len())
            .finish()
    }
}

impl PakReader<File> {
    pub fn open(path: &Path, key: Option<&AesKey>) -> Result<Self> {
        let file = File::open(path).map_err(io_at(path))?;
        Self::new(file, key).map_err(|e| match e {
            Error::Io(source) => Error::IoAt {
                path: path.to_path_buf(),
                source,
            },
            Error::Format(m) => Error::Format(format!("{}: {m}", path.display())),
            e => e,
        })
    }
}

fn read_at(file: &mut (impl Read + Seek), len: u64, offset: u64, size: u64) -> Result<Vec<u8>> {
    let end = offset.checked_add(size).ok_or(Error::Eof(offset as usize))?;
    if end > len {
        return Err(Error::Format(format!(
            "{size} byte(s) at {offset:#x} run past the end of the file ({len:#x})"
        )));
    }
    let mut buf = vec![0; size as usize];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut buf)?;
    Ok(buf)
}

fn footer(tail: &[u8]) -> Result<Footer> {
    for (size, magic_at) in [(221, 17), (222, 17), (189, 17), (61, 17), (45, 1), (44, 0)] {
        let Some(f) = tail.len().checked_sub(size).map(|s| &tail[s..]) else {
            continue;
        };
        let mut r = Reader::new(f, magic_at);
        if r.u32()? != MAGIC {
            continue;
        }
        let Some(version) = Version::from_footer(r.u32()?, size) else {
            continue;
        };
        let encrypted_index = version >= Version::V4 && f[magic_at - 1] != 0;
        let index_offset = r.u64()?;
        let index_size = r.u64()?;
        r.take(20)?;
        if version == Version::V9 {
            r.u8()?;
        }
        let mut methods = Vec::new();
        for _ in 0..version.method_slots() {
            let name = r.take(32)?;
            let end = name.iter().position(|&b| b == 0).unwrap_or(32);
            methods.push(String::from_utf8_lossy(&name[..end]).into_owned());
        }
        return Ok(Footer {
            version,
            encrypted_index,
            index_offset,
            index_size,
            methods,
        });
    }
    Err(Error::Format("no pak footer at the end of the file".into()))
}

fn compression(version: Version, methods: &[String], method: u32) -> Result<Option<Compression>> {
    if method == 0 {
        return Ok(None);
    }
    if version >= Version::V8A {
        let name = methods
            .get(method as usize - 1)
            .filter(|n| !n.is_empty())
            .ok_or_else(|| {
                Error::Format(format!(
                    "an entry names compression method {method}, which the footer does not list"
                ))
            })?;
        return Ok(Some(Compression::from_name(name)));
    }
    Ok(Some(match method & 0x0f {
        0x01 => Compression::Zlib,
        0x02 => Compression::Gzip,
        0x04 => Compression::Oodle,
        m => Compression::Other(format!("legacy method {m:#x}")),
    }))
}

fn record(r: &mut Reader, version: Version, methods: &[String]) -> Result<(Entry, u8)> {
    let offset = r.u64()?;
    let size = r.u64()?;
    let uncompressed_size = r.u64()?;
    let method = if version == Version::V8A {
        r.u8()? as u32
    } else {
        r.u32()?
    };
    if version == Version::V1 {
        r.u64()?;
    }
    r.take(20)?;
    let compression = compression(version, methods, method)?;
    let mut blocks = Vec::new();
    let mut flags = 0;
    let mut block_size = 0;
    if version >= Version::V3 {
        if method != 0 {
            let n = count(r, 16)?;
            let base = if version >= Version::V5 { offset } else { 0 };
            for _ in 0..n {
                let start = r.u64()?;
                let end = r.u64()?;
                blocks.push(Block {
                    start: base + start,
                    end: base + end,
                });
            }
        }
        flags = r.u8()?;
        block_size = r.u32()?;
    }
    let entry = Entry {
        path: String::new(),
        offset,
        size,
        uncompressed_size,
        compression,
        encrypted: flags & FLAG_ENCRYPTED != 0,
        blocks,
        block_size,
    };
    Ok((entry, flags))
}

fn decode(encoded: &[u8], at: usize, version: Version, methods: &[String]) -> Result<Entry> {
    let mut r = Reader::new(encoded, at);
    let bits = r.u32()?;
    let mut block_size = (bits & 0x3f) << 11;
    if bits & 0x3f == 0x3f {
        block_size = r.u32()?;
    }
    let wide =
        |r: &mut Reader, narrow: bool| -> Result<u64> { if narrow { Ok(r.u32()? as u64) } else { r.u64() } };
    let offset = wide(&mut r, bits & (1 << 31) != 0)?;
    let uncompressed_size = wide(&mut r, bits & (1 << 30) != 0)?;
    let method = (bits >> 23) & 0x3f;
    let size = if method != 0 {
        wide(&mut r, bits & (1 << 29) != 0)?
    } else {
        uncompressed_size
    };
    let encrypted = bits & (1 << 22) != 0;
    let n = ((bits >> 6) & 0xffff) as usize;
    let mut blocks = Vec::with_capacity(n);
    let mut start = offset + version.header_size(method != 0, n);
    if n == 1 && !encrypted {
        blocks.push(Block {
            start,
            end: start + size,
        });
    } else {
        for _ in 0..n {
            let len = r.u32()? as u64;
            blocks.push(Block {
                start,
                end: start + len,
            });
            start += if encrypted {
                align16(len as usize) as u64
            } else {
                len
            };
        }
    }
    Ok(Entry {
        path: String::new(),
        offset,
        size,
        uncompressed_size,
        compression: compression(version, methods, method)?,
        encrypted,
        blocks,
        block_size,
    })
}

impl<R: Read + Seek> PakReader<R> {
    pub fn new(mut file: R, key: Option<&AesKey>) -> Result<Self> {
        let len = file.seek(SeekFrom::End(0))?;
        let tail = read_at(&mut file, len, len.saturating_sub(256), len.min(256))?;
        let footer = footer(&tail)?;
        let version = footer.version;
        let key = key.cloned();
        let blob = |file: &mut R, offset: u64, size: u64| -> Result<Vec<u8>> {
            let mut data = read_at(file, len, offset, size)?;
            if footer.encrypted_index {
                let key = key.as_ref().ok_or_else(|| {
                    Error::Format("the pak index is encrypted and no AES key was given".into())
                })?;
                key.decrypt(&mut data)?;
            }
            Ok(data)
        };
        let index = blob(&mut file, footer.index_offset, footer.index_size)?;
        let wrong_key = |e: Error| match (footer.encrypted_index, e) {
            (true, Error::Format(m)) => {
                Error::Format(format!("{m} (the pak index is encrypted: is the AES key right?)"))
            }
            (true, Error::Eof(at)) => Error::Format(format!(
                "the pak index ends early at {at:#x} (it is encrypted: is the AES key right?)"
            )),
            (_, e) => e,
        };
        let mut r = Reader::new(&index, 0);
        let mount = string(&mut r).map_err(wrong_key)?;
        let base = relative(&mount).to_owned();
        let mut entries = Vec::new();
        if version < Version::V10 {
            let n = count(&mut r, 1).map_err(wrong_key)?;
            for _ in 0..n {
                let name = string(&mut r).map_err(wrong_key)?;
                let (mut e, flags) = record(&mut r, version, &footer.methods).map_err(wrong_key)?;
                if flags & FLAG_DELETED == 0 {
                    e.path = format!("{base}{name}");
                    entries.push(e);
                }
            }
        } else {
            let parse = |r: &mut Reader| -> Result<_> {
                let _count = i32(r)?;
                let _seed = r.u64()?;
                if bool32(r)? {
                    r.take(8 + 8 + 20)?;
                }
                let directory = if bool32(r)? {
                    let offset = i64(r)? as u64;
                    let size = i64(r)? as u64;
                    r.take(20)?;
                    Some((offset, size))
                } else {
                    None
                };
                let n = count(r, 1)?;
                let encoded = r.take(n)?.to_vec();
                let n = count(r, 1)?;
                let mut files = Vec::with_capacity(n);
                for _ in 0..n {
                    files.push(record(r, version, &footer.methods)?);
                }
                Ok((directory, encoded, files))
            };
            let (directory, encoded, files) = parse(&mut r).map_err(wrong_key)?;
            let (offset, size) = directory.ok_or_else(|| {
                Error::Format("the pak has no full directory index, so its file names are unknown".into())
            })?;
            let dir = blob(&mut file, offset, size).map_err(wrong_key)?;
            let mut r = Reader::new(&dir, 0);
            let mut walk = || -> Result<()> {
                let dirs = count(&mut r, 1)?;
                for _ in 0..dirs {
                    let dir = string(&mut r)?;
                    let dir = dir.trim_start_matches('/');
                    let n = count(&mut r, 1)?;
                    for _ in 0..n {
                        let name = string(&mut r)?;
                        let at = i32(&mut r)?;
                        let entry = match at {
                            i32::MIN | i32::MAX => continue,
                            at if at >= 0 => decode(&encoded, at as usize, version, &footer.methods)?,
                            at => {
                                let (e, flags) = files.get((-(at as i64) - 1) as usize).ok_or_else(|| {
                                    Error::Format(format!("{dir}{name} points at entry {at}, past the list"))
                                })?;
                                if flags & FLAG_DELETED != 0 {
                                    continue;
                                }
                                e.clone()
                            }
                        };
                        entries.push(Entry {
                            path: format!("{base}{dir}{name}"),
                            ..entry
                        });
                    }
                }
                Ok(())
            };
            walk().map_err(wrong_key)?;
        }
        let by_path = entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.path.to_ascii_lowercase(), i))
            .collect();
        Ok(Self {
            version,
            mount,
            encrypted_index: footer.encrypted_index,
            entries,
            by_path,
            file: Mutex::new(file),
            len,
            key,
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The entry at `path`, which may carry the `../../../` prefix or not; case does not matter.
    pub fn entry(&self, path: &str) -> Option<&Entry> {
        let key = relative(path).replace('\\', "/").to_ascii_lowercase();
        self.by_path.get(&key).map(|&i| &self.entries[i])
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        let entry = self
            .entry(path)
            .ok_or_else(|| Error::Format(format!("{path} is not in the pak")))?;
        self.read_entry(entry)
    }

    pub fn read_entry(&self, e: &Entry) -> Result<Vec<u8>> {
        let mut file = self.file.lock().unwrap_or_else(|p| p.into_inner());
        let file = &mut *file;
        let stored = |file: &mut R, start: u64, size: u64| -> Result<Vec<u8>> {
            if !e.encrypted {
                return read_at(file, self.len, start, size);
            }
            let key = self
                .key
                .as_ref()
                .ok_or_else(|| Error::Format(format!("{} is encrypted and no AES key was given", e.path)))?;
            let mut data = read_at(file, self.len, start, align16(size as usize) as u64)?;
            key.decrypt(&mut data)?;
            data.truncate(size as usize);
            Ok(data)
        };
        let Some(method) = &e.compression else {
            let start = e.offset + self.version.header_size(false, 0);
            return stored(file, start, e.size);
        };
        let total = e.uncompressed_size as usize;
        let mut out = Vec::with_capacity(total);
        for b in &e.blocks {
            let len = b.end.checked_sub(b.start).ok_or_else(|| {
                Error::Format(format!(
                    "{} has a compressed block that ends before it starts",
                    e.path
                ))
            })?;
            let packed = stored(file, b.start, len)?;
            let left = total - out.len();
            let want = match e.block_size as usize {
                0 => left,
                n => n.min(left),
            };
            let block = method.decompress(&packed, want).map_err(|err| match err {
                Error::Format(m) => Error::Format(format!("{}: {m}", e.path)),
                err => err,
            })?;
            out.extend_from_slice(&block);
        }
        if out.len() != total {
            return Err(Error::Format(format!(
                "{} unpacked to {} of {total} bytes",
                e.path,
                out.len()
            )));
        }
        Ok(out)
    }
}
