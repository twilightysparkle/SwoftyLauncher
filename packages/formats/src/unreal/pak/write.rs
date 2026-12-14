use std::collections::BTreeMap;
use std::io::Write;

use sha1::{Digest, Sha1};

use super::{MAGIC, Version, fnv64_path};
use crate::unreal::archive::{put_i32, put_len, put_string, put_u8, put_u32, put_u64};
use crate::{Error, Result};

/// Writes a v11 pak with every entry stored as is (no compression, no encryption), with the encoded entry list,
/// the path hash index and the full directory index the engine looks files up in.
#[derive(Debug, Clone)]
pub struct PakWriter {
    mount: String,
    files: Vec<(String, Vec<u8>)>,
}

fn sha1(data: &[u8]) -> [u8; 20] {
    Sha1::digest(data).into()
}

impl PakWriter {
    /// `mount` is the pak's mount point, normally `../../../` so paths start at the game root.
    pub fn new(mount: impl Into<String>) -> Self {
        let mut mount = mount.into();
        if !mount.ends_with('/') {
            mount.push('/');
        }
        Self {
            mount,
            files: Vec::new(),
        }
    }

    pub fn mount(&self) -> &str {
        &self.mount
    }

    /// Adds a file at `path` relative to the mount point. A second file at the same path (any case) replaces the
    /// first.
    pub fn add(&mut self, path: impl Into<String>, data: impl Into<Vec<u8>>) {
        let path = path.into().replace('\\', "/");
        let path = path.trim_start_matches('/').to_owned();
        let data = data.into();
        match self.files.iter_mut().find(|(p, _)| p.eq_ignore_ascii_case(&path)) {
            Some(slot) => *slot = (path, data),
            None => self.files.push((path, data)),
        }
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn write(&self, out: &mut impl Write) -> Result<()> {
        out.write_all(&self.to_bytes()?)?;
        Ok(())
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        const SEED: u64 = 0;
        let mut out = Vec::new();
        let mut encoded = Vec::new();
        let mut hashes = Vec::new();
        let mut dirs: BTreeMap<String, Vec<(String, i32)>> = BTreeMap::new();
        dirs.insert("/".into(), Vec::new());
        for (path, data) in &self.files {
            let (dir, name) = match path.rfind('/') {
                Some(i) => (&path[..=i], &path[i + 1..]),
                None => ("/", path.as_str()),
            };
            if name.is_empty() || path.split('/').any(|part| part == ".." || part == ".") {
                return Err(Error::Format(format!(
                    "{path:?} is not a file path a pak can hold"
                )));
            }
            let offset = out.len() as u64;
            let size = data.len() as u64;
            put_u64(&mut out, 0);
            put_u64(&mut out, size);
            put_u64(&mut out, size);
            put_u32(&mut out, 0);
            out.extend_from_slice(&sha1(data));
            put_u8(&mut out, 0);
            put_u32(&mut out, 0);
            out.extend_from_slice(data);

            let at = i32::try_from(encoded.len())
                .map_err(|_| Error::Format("too many entries for one pak".into()))?;
            let narrow_offset = offset <= u32::MAX as u64;
            let narrow_size = size <= u32::MAX as u64;
            let bits = (narrow_offset as u32) << 31 | (narrow_size as u32) << 30 | (narrow_size as u32) << 29;
            put_u32(&mut encoded, bits);
            if narrow_offset {
                put_u32(&mut encoded, offset as u32);
            } else {
                put_u64(&mut encoded, offset);
            }
            if narrow_size {
                put_u32(&mut encoded, size as u32);
            } else {
                put_u64(&mut encoded, size);
            }

            hashes.push((fnv64_path(path, SEED), at));
            dirs.entry(dir.to_owned())
                .or_default()
                .push((name.to_owned(), at));
            let mut parent = dir.trim_end_matches('/');
            while let Some(i) = parent.rfind('/') {
                parent = &parent[..i];
                dirs.entry(format!("{parent}/")).or_default();
            }
        }

        let mut path_hashes = Vec::new();
        put_len(&mut path_hashes, hashes.len())?;
        for (hash, at) in hashes {
            put_u64(&mut path_hashes, hash);
            put_i32(&mut path_hashes, at);
        }
        put_u32(&mut path_hashes, 0);

        let mut directory = Vec::new();
        put_len(&mut directory, dirs.len())?;
        for (dir, files) in &dirs {
            put_string(&mut directory, dir)?;
            put_len(&mut directory, files.len())?;
            for (name, at) in files {
                put_string(&mut directory, name)?;
                put_i32(&mut directory, *at);
            }
        }

        let index_offset = out.len() as u64;
        let mut head = Vec::new();
        put_string(&mut head, &self.mount)?;
        put_len(&mut head, self.files.len())?;
        put_u64(&mut head, SEED);
        let fixed = head.len() + 4 + 36 + 4 + 36 + 4 + encoded.len() + 4;
        let hashes_offset = index_offset + fixed as u64;
        let directory_offset = hashes_offset + path_hashes.len() as u64;
        let mut index = head;
        put_u32(&mut index, 1);
        put_u64(&mut index, hashes_offset);
        put_u64(&mut index, path_hashes.len() as u64);
        index.extend_from_slice(&sha1(&path_hashes));
        put_u32(&mut index, 1);
        put_u64(&mut index, directory_offset);
        put_u64(&mut index, directory.len() as u64);
        index.extend_from_slice(&sha1(&directory));
        put_len(&mut index, encoded.len())?;
        index.extend_from_slice(&encoded);
        put_i32(&mut index, 0);
        debug_assert_eq!(index.len(), fixed);

        out.extend_from_slice(&index);
        out.extend_from_slice(&path_hashes);
        out.extend_from_slice(&directory);
        out.extend_from_slice(&[0; 16]);
        put_u8(&mut out, 0);
        put_u32(&mut out, MAGIC);
        put_u32(&mut out, Version::V11.major());
        put_u64(&mut out, index_offset);
        put_u64(&mut out, index.len() as u64);
        out.extend_from_slice(&sha1(&index));
        out.extend_from_slice(&[0; 32 * 5]);
        Ok(out)
    }
}
