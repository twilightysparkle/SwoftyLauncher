//! Cooked zen packages as UE 5.1 writes them: the package summary, name map, import map, export map and export bundles,
//! enough to read one export's serialized bytes, to swap them for bytes of another length, and to change the name map
//! or the package's own name.

use crate::bytes::Reader;
use crate::unreal::archive::{put_u32, put_u64};
use crate::unreal::cityhash::{city_hash64, name_id};
use crate::unreal::iostore::StoreEntry;
use crate::{Error, Result};

const SUMMARY_SIZE: usize = 44;
const EXPORT_SIZE: usize = 72;
const BUNDLE_SIZE: usize = 16;
const COMMAND_SERIALIZE: u32 = 1;
/// The summary's header size and section offsets, which move when the name map changes size.
const SHIFTED: [usize; 6] = [4, 24, 28, 32, 36, 40];
const PUBLIC_EXPORT_HASH: usize = 56;
const MAPPED_INDEX_MASK: u32 = 0x3fff_ffff;

/// One entry of the export map. `serial_offset` is as stored: UE counts it in the cooked package, so the first
/// export starts at the summary's cooked header size, while some mod tools count it from the end of the zen header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    pub serial_offset: u64,
    pub serial_size: u64,
    pub name: String,
    /// The export this one sits in, as an export index; `None` for a top-level object.
    pub outer: Option<usize>,
    pub class_index: u64,
    pub public_export_hash: u64,
}

/// One name of a name map as stored: its hash, whether it is UTF-16, and its bytes.
#[derive(Debug, Clone, Copy)]
struct StoredName<'a> {
    hash: u64,
    wide: bool,
    bytes: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Bundle {
    serial_offset: u64,
    first: u32,
    count: u32,
}

#[derive(Debug, Clone)]
pub struct Package<'a> {
    data: &'a [u8],
    pub header_size: usize,
    pub flags: u32,
    pub name: String,
    pub names: Vec<String>,
    pub imports: Vec<u64>,
    exports: Vec<Export>,
    /// Each export's name as stored: its index in the name map and its number (0 for none, else the suffix + 1).
    export_names: Vec<(usize, u32)>,
    /// Where each export's bytes start, from the end of the header: the loader reads them in export bundle order,
    /// one after the other from each bundle's serial offset, which need not follow the exports' cooked offsets.
    data_at: Vec<usize>,
    name_map: usize,
    hashes: usize,
    import_map: usize,
    export_map: usize,
    commands: Vec<(u32, u32)>,
    bundles: Vec<Bundle>,
    graph: usize,
}

fn names(r: &mut Reader) -> Result<Vec<String>> {
    let n = r.u32()? as usize;
    if n == 0 {
        return Ok(Vec::new());
    }
    let string_bytes = r.u32()? as usize;
    let _hash_version = r.u64()?;
    if n > r.data.len() / 10 {
        return Err(Error::Format(format!("the name map count {n} is out of range")));
    }
    r.take(8 * n)?;
    let headers = r.take(2 * n)?.to_vec();
    let start = r.pos;
    let mut out = Vec::with_capacity(n);
    for h in headers.chunks_exact(2) {
        let wide = h[0] & 0x80 != 0;
        let len = ((h[0] & 0x7f) as usize) << 8 | h[1] as usize;
        if wide {
            if (r.pos - start) % 2 == 1 {
                r.take(1)?;
            }
            let units: Vec<u16> = r
                .take(2 * len)?
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            out.push(String::from_utf16_lossy(&units));
        } else {
            out.push(r.take(len)?.iter().map(|&b| b as char).collect());
        }
    }
    if r.pos - start > string_bytes {
        return Err(Error::Format("the name map strings overrun their size".into()));
    }
    Ok(out)
}

impl<'a> Package<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        let mut r = Reader::new(data, 0);
        let has_versioning = r.u32()? != 0;
        let header_size = r.u32()? as usize;
        let name_index = r.u32()? as usize;
        let _name_number = r.u32()?;
        let flags = r.u32()?;
        let cooked_header_size = r.u32()? as u64;
        let mut offsets = [0usize; 5];
        for o in &mut offsets {
            *o = r.u32()? as usize;
        }
        let [hashes_at, imports_at, exports_at, bundle_entries_at, graph_at] = offsets;
        let ordered = SUMMARY_SIZE <= hashes_at
            && hashes_at <= imports_at
            && imports_at <= exports_at
            && exports_at <= bundle_entries_at
            && bundle_entries_at <= graph_at
            && graph_at <= header_size
            && header_size <= data.len();
        if !ordered {
            return Err(Error::Format(
                "the zen package summary offsets are out of order or past the data, so this is not a UE 5.1 cooked package"
                    .into(),
            ));
        }
        if has_versioning {
            r.take(4 + 4 + 4 + 4)?;
            let n = r.u32()? as usize;
            r.take(n.checked_mul(20).ok_or(Error::Eof(r.pos))?)?;
        }
        let name_map = r.pos;
        let names = names(&mut r)?;
        if r.pos > hashes_at {
            return Err(Error::Format("the name map runs into the import map".into()));
        }
        let name = names.get(name_index).cloned().ok_or_else(|| {
            Error::Format(format!(
                "the package name is name {name_index}, past the name map"
            ))
        })?;

        let mut r = Reader::new(data, imports_at);
        let imports = (0..(exports_at - imports_at) / 8)
            .map(|_| r.u64())
            .collect::<Result<Vec<_>>>()?;

        let mut exports = Vec::new();
        let mut export_names = Vec::new();
        let count = (bundle_entries_at - exports_at) / EXPORT_SIZE;
        for i in 0..count {
            let mut r = Reader::new(data, exports_at + i * EXPORT_SIZE);
            let serial_offset = r.u64()?;
            let serial_size = r.u64()?;
            let name_at = (r.u32()? & MAPPED_INDEX_MASK) as usize;
            let number = r.u32()?;
            let outer = r.u64()?;
            let class_index = r.u64()?;
            r.u64()?;
            r.u64()?;
            let public_export_hash = r.u64()?;
            let name = names.get(name_at).cloned().unwrap_or_default();
            exports.push(Export {
                serial_offset,
                serial_size,
                name,
                outer: (outer >> 62 == 0 && (outer as usize) < count).then_some(outer as usize),
                class_index,
                public_export_hash,
            });
            export_names.push((name_at, number));
        }

        let mut r = Reader::new(data, bundle_entries_at);
        let commands = (0..(graph_at - bundle_entries_at) / 8)
            .map(|_| Ok((r.u32()?, r.u32()?)))
            .collect::<Result<Vec<_>>>()?;
        let mut bundles = Vec::new();
        let mut covered = 0usize;
        let mut r = Reader::new(data, graph_at);
        while covered < commands.len() {
            if r.pos + BUNDLE_SIZE > header_size {
                return Err(Error::Format(
                    "the export bundle headers run past the package header".into(),
                ));
            }
            let b = Bundle {
                serial_offset: r.u64()?,
                first: r.u32()?,
                count: r.u32()?,
            };
            if b.first as usize != covered || b.count == 0 {
                return Err(Error::Format(format!(
                    "export bundle {} covers commands {}..{}, expected to start at {covered}",
                    bundles.len(),
                    b.first,
                    b.first as u64 + b.count as u64
                )));
            }
            covered += b.count as usize;
            bundles.push(b);
        }
        if covered != commands.len() {
            return Err(Error::Format(
                "the export bundles do not cover the bundle entries".into(),
            ));
        }
        for &(export, _) in &commands {
            if export as usize >= exports.len() {
                return Err(Error::Format(format!(
                    "a bundle entry names export {export}, past the export map"
                )));
            }
        }

        let serial_base = if exports.iter().all(|e| e.serial_offset >= cooked_header_size) {
            cooked_header_size
        } else {
            0
        };
        let mut data_at: Vec<Option<u64>> = vec![None; exports.len()];
        for b in &bundles {
            let mut at = b.serial_offset;
            for &(export, command) in &commands[b.first as usize..(b.first + b.count) as usize] {
                if command == COMMAND_SERIALIZE {
                    data_at[export as usize] = Some(at);
                    at = at.saturating_add(exports[export as usize].serial_size);
                }
            }
        }
        let data_at: Vec<u64> = data_at
            .iter()
            .zip(&exports)
            .map(|(at, e)| at.unwrap_or(e.serial_offset.saturating_sub(serial_base)))
            .collect();
        let data_len = (data.len() - header_size) as u64;
        for (i, e) in exports.iter().enumerate() {
            let end = data_at[i].checked_add(e.serial_size);
            if end.is_none_or(|end| end > data_len) {
                return Err(Error::Format(format!(
                    "export {i} ({}) lies outside the package's {data_len} bytes of export data",
                    e.name
                )));
            }
        }
        Ok(Self {
            data,
            header_size,
            flags,
            name,
            names,
            imports,
            exports,
            export_names,
            data_at: data_at.into_iter().map(|at| at as usize).collect(),
            name_map,
            hashes: hashes_at,
            import_map: imports_at,
            export_map: exports_at,
            commands,
            bundles,
            graph: graph_at,
        })
    }

    pub fn exports(&self) -> &[Export] {
        &self.exports
    }

    pub fn export_bundle_count(&self) -> usize {
        self.bundles.len()
    }

    pub fn export_data(&self, export: usize) -> Result<&'a [u8]> {
        let e = self
            .exports
            .get(export)
            .ok_or_else(|| Error::Format(format!("the package has no export {export}")))?;
        let start = self.data_at(export);
        Ok(&self.data[start..start + e.serial_size as usize])
    }

    fn data_at(&self, export: usize) -> usize {
        self.header_size + self.data_at[export]
    }

    /// The store entry a container header needs for this package, when it imports no other packages. A package
    /// that does needs the imported package ids from the container it was cooked into.
    pub fn standalone_store_entry(&self) -> Result<StoreEntry> {
        const PACKAGE_IMPORT: u64 = 2;
        if self.imports.iter().any(|&i| i >> 62 == PACKAGE_IMPORT) {
            return Err(Error::Format(format!(
                "{} imports other packages, so its store entry has to come from the container it was cooked into",
                self.name
            )));
        }
        Ok(StoreEntry {
            export_count: self.exports.len() as i32,
            export_bundle_count: self.bundles.len() as i32,
            imported_packages: Vec::new(),
            shader_map_hashes: Vec::new(),
        })
    }

    /// The package with export `export`'s serialized bytes replaced by `bytes`, of any length. The exports after
    /// it move, so their offsets, and the export bundles' serial offsets, are rewritten.
    pub fn replace_export(&self, export: usize, bytes: &[u8]) -> Result<Vec<u8>> {
        let old = self
            .exports
            .get(export)
            .ok_or_else(|| Error::Format(format!("the package has no export {export}")))?;
        let old_end = old.serial_offset + old.serial_size;
        for (i, e) in self.exports.iter().enumerate() {
            let overlaps = e.serial_offset < old_end && e.serial_offset + e.serial_size > old.serial_offset;
            if i != export && overlaps && e.serial_size > 0 {
                return Err(Error::Format(format!(
                    "export {i} overlaps export {export}, so the package cannot be resized"
                )));
            }
        }

        let start = self.data_at(export);
        let end = start + old.serial_size as usize;
        let mut out = Vec::with_capacity(self.data.len() - (end - start) + bytes.len());
        out.extend_from_slice(&self.data[..start]);
        out.extend_from_slice(bytes);
        out.extend_from_slice(&self.data[end..]);

        let new_size = bytes.len() as u64;
        for (i, e) in self.exports.iter().enumerate() {
            let at = self.export_map + i * EXPORT_SIZE;
            if i == export {
                out[at + 8..at + 16].copy_from_slice(&new_size.to_le_bytes());
            } else if e.serial_offset > old.serial_offset
                || (e.serial_offset == old.serial_offset && i > export)
            {
                let moved = e.serial_offset - old.serial_size + new_size;
                out[at..at + 8].copy_from_slice(&moved.to_le_bytes());
            }
        }
        let holder = self.bundles.iter().position(|b| {
            self.commands[b.first as usize..(b.first + b.count) as usize]
                .iter()
                .any(|&(e, command)| e as usize == export && command == COMMAND_SERIALIZE)
        });
        if let Some(holder) = holder {
            for (i, b) in self.bundles.iter().enumerate().skip(holder + 1) {
                let at = self.graph + i * BUNDLE_SIZE;
                let moved = b.serial_offset - old.serial_size + new_size;
                out[at..at + 8].copy_from_slice(&moved.to_le_bytes());
            }
        }
        Ok(out)
    }

    /// Export `export`'s path inside the package with the name map `names`, as its public export hash is made
    /// from: the names of its outers and its own, joined by `/`, such as `Lvl_Bahrain_C/ReceiveBeginPlay`.
    fn export_path(&self, names: &[String], export: usize) -> String {
        let mut parts = Vec::new();
        let mut at = Some(export);
        while let Some(i) = at.filter(|_| parts.len() <= self.exports.len()) {
            let (name, number) = self.export_names[i];
            let name = names.get(name).map_or("", String::as_str);
            parts.push(match number {
                0 => name.to_owned(),
                n => format!("{name}_{}", n - 1),
            });
            at = self.exports[i].outer;
        }
        parts.reverse();
        parts.join("/")
    }

    /// The package under the name `name`, such as `/Game/Circuits/Sochi/Lvl_Sochi` for a copy of
    /// `/Game/Circuits/Bahrain/Lvl_Bahrain`. Every use of the old package name and of its last path part (the
    /// asset's own name, `Lvl_Bahrain`) changes, and so does the public export hash of every export whose path
    /// changes with it, so other packages find the asset under its new name. Objects named after the asset with
    /// more to their names (`Lvl_Bahrain_C`) keep them.
    pub fn rename(&self, name: &str) -> Result<Vec<u8>> {
        self.renamed(name, &[])
    }

    /// [`Package::rename`] that also changes the names `also` lists, each exact name to its new one, such as the
    /// class `BP_Wheel_C` of a blueprint copy that [`Package::rename`] keeps. The public export hash of every export
    /// whose path changes follows.
    pub fn renamed(&self, name: &str, also: &[(&str, &str)]) -> Result<Vec<u8>> {
        let short = |n: &str| n.rsplit('/').next().unwrap_or(n).to_owned();
        let (old_name, old_short, new_short) = (self.name.clone(), short(&self.name), short(name));
        let names: Vec<String> = self
            .names
            .iter()
            .map(|n| match n {
                n if *n == old_name => name.to_owned(),
                n if *n == old_short => new_short.clone(),
                n => also
                    .iter()
                    .find(|(from, _)| *from == n)
                    .map_or_else(|| n.clone(), |(_, to)| (*to).to_owned()),
            })
            .collect();
        let mut hashes = Vec::new();
        for (i, e) in self.exports.iter().enumerate() {
            let (old, new) = (self.export_path(&self.names, i), self.export_path(&names, i));
            if e.public_export_hash == 0 || old == new {
                continue;
            }
            if name_id(&old) != e.public_export_hash {
                return Err(Error::Format(format!(
                    "export {i} ({old}) has a public export hash that is not its path's, so it cannot be renamed"
                )));
            }
            hashes.push((i, name_id(&new)));
        }
        self.rewrite_names(&names, &hashes)
    }

    /// The imported public export hashes, as the import map indexes them: the hash of each object another package
    /// is asked for by, made from its path inside that package.
    pub fn imported_hashes(&self) -> Result<Vec<u64>> {
        let mut r = Reader::new(self.data, self.hashes);
        (0..(self.import_map - self.hashes) / 8)
            .map(|_| r.u64())
            .collect()
    }

    /// The package with every imported public export hash that `changes` lists (old, new) replaced. Its size and
    /// layout stay as they are, so it asks the same imported packages for the objects under their new names; the
    /// store entry's imported package ids are the caller's.
    pub fn with_imported_hashes(&self, changes: &[(u64, u64)]) -> Vec<u8> {
        let mut out = self.data.to_vec();
        for at in (self.hashes..self.import_map).step_by(8) {
            let old = u64::from_le_bytes(out[at..at + 8].try_into().expect("8 bytes"));
            if let Some(&(_, new)) = changes.iter().find(|&&(from, _)| from == old) {
                out[at..at + 8].copy_from_slice(&new.to_le_bytes());
            }
        }
        out
    }

    /// The package with the name map `names` in place of its own. `names` keeps the meaning of every index the
    /// package uses, so it is the old map with some names changed and perhaps new ones at the end. Unchanged names
    /// keep their stored bytes and hashes; changed and new ones must be ASCII and are hashed as Unreal hashes names
    /// (CityHash64 of the lowercased name).
    pub fn with_names(&self, names: &[String]) -> Result<Vec<u8>> {
        self.rewrite_names(names, &[])
    }

    fn rewrite_names(&self, names: &[String], public_hashes: &[(usize, u64)]) -> Result<Vec<u8>> {
        if names.len() < self.names.len() {
            return Err(Error::Format(format!(
                "a new name map of {} names would drop names the package uses ({} now)",
                names.len(),
                self.names.len()
            )));
        }
        let (hash_version, stored) = self.stored_names()?;
        let mut hashes = Vec::with_capacity(8 * names.len());
        let mut headers = Vec::with_capacity(2 * names.len());
        let mut strings = Vec::new();
        for (i, n) in names.iter().enumerate() {
            let (hash, wide, bytes) = match stored.get(i) {
                Some(s) if self.names[i] == *n => (s.hash, s.wide, s.bytes.to_vec()),
                _ if n.is_ascii() => (
                    city_hash64(n.to_ascii_lowercase().as_bytes()),
                    false,
                    n.as_bytes().to_vec(),
                ),
                _ => return Err(Error::Format(format!("the new name {n:?} is not ASCII"))),
            };
            let len = if wide { bytes.len() / 2 } else { bytes.len() };
            if len > 0x7fff {
                return Err(Error::Format(format!(
                    "the name {n:?} is too long for a name map"
                )));
            }
            put_u64(&mut hashes, hash);
            headers.push((len >> 8) as u8 | if wide { 0x80 } else { 0 });
            headers.push(len as u8);
            if wide && strings.len() % 2 == 1 {
                strings.push(0);
            }
            strings.extend_from_slice(&bytes);
        }
        let mut map = Vec::with_capacity(16 + hashes.len() + headers.len() + strings.len());
        put_u32(&mut map, names.len() as u32);
        put_u32(&mut map, strings.len() as u32);
        put_u64(&mut map, hash_version);
        map.extend_from_slice(&hashes);
        map.extend_from_slice(&headers);
        map.extend_from_slice(&strings);

        let delta = map.len() as i64 - (self.hashes - self.name_map) as i64;
        let mut out = Vec::with_capacity((self.data.len() as i64 + delta) as usize);
        out.extend_from_slice(&self.data[..self.name_map]);
        out.extend_from_slice(&map);
        out.extend_from_slice(&self.data[self.hashes..]);
        for at in SHIFTED {
            let v = u32::from_le_bytes(out[at..at + 4].try_into().expect("4 bytes")) as i64 + delta;
            out[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes());
        }
        let export_map = (self.export_map as i64 + delta) as usize;
        for &(i, hash) in public_hashes {
            let at = export_map + i * EXPORT_SIZE + PUBLIC_EXPORT_HASH;
            out[at..at + 8].copy_from_slice(&hash.to_le_bytes());
        }
        Ok(out)
    }

    /// The name map as stored: its hash version and its names.
    fn stored_names(&self) -> Result<(u64, Vec<StoredName<'a>>)> {
        let mut r = Reader::new(self.data, self.name_map);
        let n = r.u32()? as usize;
        if n == 0 {
            return Ok((0xc164_0000, Vec::new()));
        }
        r.u32()?;
        let hash_version = r.u64()?;
        let hashes = r.take(8 * n)?;
        let headers = r.take(2 * n)?;
        let start = r.pos;
        let mut out = Vec::with_capacity(n);
        for (h, hash) in headers.chunks_exact(2).zip(hashes.chunks_exact(8)) {
            let wide = h[0] & 0x80 != 0;
            let len = ((h[0] & 0x7f) as usize) << 8 | h[1] as usize;
            if wide && (r.pos - start) % 2 == 1 {
                r.take(1)?;
            }
            let bytes = r.take(if wide { 2 * len } else { len })?;
            out.push(StoredName {
                hash: u64::from_le_bytes(hash.try_into().expect("8 bytes")),
                wide,
                bytes,
            });
        }
        if r.pos != self.hashes {
            return Err(Error::Format(format!(
                "{} bytes lie between the name map and the import hashes, so the name map cannot be rewritten",
                self.hashes as i64 - r.pos as i64
            )));
        }
        Ok((hash_version, out))
    }

    /// Where in export `export` a byte array (an `i32` count and that many bytes) starting with `prefix` begins:
    /// the offset of its count, from the start of the export's bytes.
    pub fn find_byte_array(&self, export: usize, prefix: &[u8]) -> Result<Option<usize>> {
        let data = self.export_data(export)?;
        let mut from = 0;
        while let Some(i) = find(&data[from..], prefix).map(|i| i + from) {
            if i >= 4 {
                let n = u32::from_le_bytes(data[i - 4..i].try_into().expect("4 bytes")) as usize;
                if n >= prefix.len() && i + n <= data.len() {
                    return Ok(Some(i - 4));
                }
            }
            from = i + 1;
        }
        Ok(None)
    }

    /// The bytes of the byte array whose count is at `at` in export `export` (see [`Package::find_byte_array`]).
    pub fn byte_array(&self, export: usize, at: usize) -> Result<&'a [u8]> {
        let data = self.export_data(export)?;
        let (start, n) = array_at(data, at)?;
        Ok(&data[start..start + n])
    }

    /// The package with the byte array at `at` in export `export` replaced by `bytes`, its count and the export's
    /// size updated.
    pub fn replace_byte_array(&self, export: usize, at: usize, bytes: &[u8]) -> Result<Vec<u8>> {
        let data = self.export_data(export)?;
        let (start, n) = array_at(data, at)?;
        let count = i32::try_from(bytes.len())
            .map_err(|_| Error::Format(format!("{} bytes do not fit a byte array", bytes.len())))?;
        let mut new = Vec::with_capacity(data.len() - n + bytes.len());
        new.extend_from_slice(&data[..at]);
        new.extend_from_slice(&count.to_le_bytes());
        new.extend_from_slice(bytes);
        new.extend_from_slice(&data[start + n..]);
        self.replace_export(export, &new)
    }
}

fn array_at(data: &[u8], at: usize) -> Result<(usize, usize)> {
    let n = Reader::new(data, at).u32()? as i32;
    let start = at + 4;
    if n < 0 || start + n as usize > data.len() {
        return Err(Error::Format(format!(
            "the byte array at {at:#x} claims {n} bytes, past the export's {} bytes",
            data.len()
        )));
    }
    Ok((start, n as usize))
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::unreal::archive::{put_u32, put_u64};
    use crate::unreal::cityhash::city_hash64;

    const SCRIPT_IMPORT: u64 = 0x4000_0000_0000_0001;
    const COOKED_HEADER_SIZE: u64 = 0x300;

    pub(crate) fn export_bytes(i: usize, size: usize) -> Vec<u8> {
        (0..size).map(|b| (b as u8).wrapping_mul(13) ^ i as u8).collect()
    }

    pub(crate) fn package_with(
        name: &str,
        exports: &[Vec<u8>],
        bundles: &[&[(u32, u32)]],
        imports: &[u64],
    ) -> Vec<u8> {
        package_with_hashes(name, exports, bundles, &[], imports)
    }

    /// [`package_with`] that also holds the imported public export hashes `hashes`.
    pub(crate) fn package_with_hashes(
        name: &str,
        exports: &[Vec<u8>],
        bundles: &[&[(u32, u32)]],
        hashes: &[u64],
        imports: &[u64],
    ) -> Vec<u8> {
        let mut names: Vec<String> = (0..exports.len()).map(|i| format!("Export{i}")).collect();
        names.push(name.to_owned());
        let mut name_map = Vec::new();
        put_u32(&mut name_map, names.len() as u32);
        put_u32(&mut name_map, names.iter().map(String::len).sum::<usize>() as u32);
        put_u64(&mut name_map, 0xc164_0000);
        for n in &names {
            put_u64(&mut name_map, city_hash64(n.to_lowercase().as_bytes()));
        }
        for n in &names {
            name_map.extend_from_slice(&(n.len() as u16).to_be_bytes());
        }
        for n in &names {
            name_map.extend_from_slice(n.as_bytes());
        }

        let hashes_at = SUMMARY_SIZE + name_map.len();
        let imports_at = hashes_at + 8 * hashes.len();
        let exports_at = imports_at + 8 * imports.len();
        let entries_at = exports_at + EXPORT_SIZE * exports.len();
        let commands: Vec<(u32, u32)> = bundles.iter().flat_map(|b| b.iter().copied()).collect();
        let graph_at = entries_at + 8 * commands.len();
        let header_size = graph_at + BUNDLE_SIZE * bundles.len() + 4;

        let mut out = Vec::new();
        for v in [
            0,
            header_size as u32,
            names.len() as u32 - 1,
            0,
            0x8000_2200,
            COOKED_HEADER_SIZE as u32,
        ] {
            put_u32(&mut out, v);
        }
        for v in [hashes_at, imports_at, exports_at, entries_at, graph_at] {
            put_u32(&mut out, v as u32);
        }
        out.extend_from_slice(&name_map);
        for &h in hashes {
            put_u64(&mut out, h);
        }
        for &i in imports {
            put_u64(&mut out, i);
        }
        let mut at = COOKED_HEADER_SIZE;
        for (i, e) in exports.iter().enumerate() {
            put_u64(&mut out, at);
            put_u64(&mut out, e.len() as u64);
            put_u32(&mut out, i as u32);
            put_u32(&mut out, 0);
            put_u64(&mut out, u64::MAX);
            put_u64(&mut out, SCRIPT_IMPORT);
            put_u64(&mut out, u64::MAX);
            put_u64(&mut out, SCRIPT_IMPORT + 1);
            put_u64(&mut out, 0x1000 + i as u64);
            put_u32(&mut out, 0xb);
            put_u32(&mut out, 0);
            at += e.len() as u64;
        }
        for &(e, c) in &commands {
            put_u32(&mut out, e);
            put_u32(&mut out, c);
        }
        let mut first = 0;
        let mut serial = 0u64;
        for b in bundles {
            put_u64(&mut out, serial);
            put_u32(&mut out, first);
            put_u32(&mut out, b.len() as u32);
            first += b.len() as u32;
            for &(e, c) in b.iter() {
                if c == COMMAND_SERIALIZE {
                    serial += exports[e as usize].len() as u64;
                }
            }
        }
        put_u32(&mut out, 0);
        assert_eq!(out.len(), header_size);
        for &(e, c) in &commands {
            if c == COMMAND_SERIALIZE {
                out.extend_from_slice(&exports[e as usize]);
            }
        }
        out
    }

    /// A package with exports of the given sizes: one bundle creates them all, a second serializes them in `order`.
    pub(crate) fn sample_package(name: &str, sizes: &[usize], order: &[u32]) -> Vec<u8> {
        let exports: Vec<Vec<u8>> = sizes
            .iter()
            .enumerate()
            .map(|(i, &n)| export_bytes(i, n))
            .collect();
        let creates: Vec<(u32, u32)> = (0..sizes.len() as u32).map(|e| (e, 0)).collect();
        let serializes: Vec<(u32, u32)> = order.iter().map(|&e| (e, COMMAND_SERIALIZE)).collect();
        package_with(name, &exports, &[&creates, &serializes], &[SCRIPT_IMPORT])
    }

    fn volta(db: &[u8]) -> Vec<u8> {
        let mut e = vec![0x00, 0x05];
        e.extend_from_slice(&0x150u32.to_le_bytes());
        e.extend_from_slice(&(db.len() as u32).to_le_bytes());
        e.extend_from_slice(db);
        e.extend_from_slice(&[0; 4]);
        package_with(
            "/Game/Database/Volta",
            &[e],
            &[&[(0, 0)], &[(0, 1)]],
            &[SCRIPT_IMPORT],
        )
    }

    fn db(n: usize, salt: u8) -> Vec<u8> {
        let mut d = b"SQLite format 3\0".to_vec();
        d.extend((0..n).map(|i| (i as u8) ^ salt));
        d
    }

    #[test]
    fn reads_the_summary_names_and_exports() {
        let data = sample_package("/Game/Things/Thing", &[5, 0, 300], &[2, 0, 1]);
        let p = Package::parse(&data).unwrap();
        assert_eq!(p.name, "/Game/Things/Thing");
        assert_eq!(p.names.len(), 4);
        assert_eq!(p.imports, [SCRIPT_IMPORT]);
        assert_eq!(p.exports().len(), 3);
        assert_eq!(p.exports()[2].name, "Export2");
        assert_eq!(p.exports()[2].serial_offset, COOKED_HEADER_SIZE + 5);
        assert_eq!(p.export_bundle_count(), 2);
        assert_eq!(p.export_data(2).unwrap(), export_bytes(2, 300));
        assert_eq!(p.export_data(0).unwrap(), export_bytes(0, 5));
        assert_eq!(p.export_data(1).unwrap(), b"");
        assert!(p.export_data(3).is_err());
    }

    #[test]
    fn resizes_an_export_and_moves_the_rest() {
        let exports: Vec<Vec<u8>> = [40, 7, 0, 90, 12]
            .iter()
            .enumerate()
            .map(|(i, &n)| export_bytes(i, n))
            .collect();
        let bundles: &[&[(u32, u32)]] = &[
            &[(3, 0), (4, 0)],
            &[(3, 1)],
            &[(0, 0), (1, 0), (2, 0)],
            &[(4, 1), (1, 1)],
            &[(0, 1), (2, 1)],
        ];
        let data = package_with("/Game/P", &exports, bundles, &[]);
        let p = Package::parse(&data).unwrap();
        for (target, size) in [(1, 1000), (1, 0), (3, 3), (0, 41), (2, 5), (4, 0)] {
            let new = vec![0xa5; size];
            let out = p.replace_export(target, &new).unwrap();
            let q = Package::parse(&out).unwrap();
            assert_eq!(out.len(), data.len() - exports[target].len() + size);
            for (i, export) in exports.iter().enumerate() {
                let want = if i == target { &new } else { export };
                assert_eq!(
                    q.export_data(i).unwrap(),
                    &want[..],
                    "export {i} after resizing {target}"
                );
            }
            let mut rebuilt = exports.clone();
            rebuilt[target] = new.clone();
            assert_eq!(
                out,
                package_with("/Game/P", &rebuilt, bundles, &[]),
                "resizing {target}"
            );
        }
        assert!(p.replace_export(9, b"").is_err());
    }

    #[test]
    fn reads_offsets_counted_from_the_header_end_like_mod_tools_write() {
        let sizes = [30, 0, 70];
        let data = sample_package("/Game/Mod", &sizes, &[0, 1, 2]);
        let p = Package::parse(&data).unwrap();
        let mut modded = data.clone();
        for i in 0..sizes.len() {
            let at = p.export_map + i * EXPORT_SIZE;
            let offset = p.exports()[i].serial_offset - COOKED_HEADER_SIZE;
            modded[at..at + 8].copy_from_slice(&offset.to_le_bytes());
        }
        let q = Package::parse(&modded).unwrap();
        assert_eq!(q.exports()[2].serial_offset, 30);
        for (i, &n) in sizes.iter().enumerate() {
            assert_eq!(q.export_data(i).unwrap(), export_bytes(i, n));
        }
        let out = q.replace_export(0, &[7; 3]).unwrap();
        let r = Package::parse(&out).unwrap();
        assert_eq!(r.exports()[2].serial_offset, 3);
        assert_eq!(r.export_data(0).unwrap(), [7; 3]);
        assert_eq!(r.export_data(2).unwrap(), export_bytes(2, 70));
    }

    #[test]
    fn swaps_the_database_in_a_volta_like_package() {
        let old = db(5000, 1);
        let data = volta(&old);
        let p = Package::parse(&data).unwrap();
        let at = p.find_byte_array(0, b"SQLite format 3\0").unwrap().unwrap();
        assert_eq!(at, 6);
        assert_eq!(p.byte_array(0, at).unwrap(), old);
        for n in [10, 5000, 123_456] {
            let new = db(n, 2);
            let out = p.replace_byte_array(0, at, &new).unwrap();
            assert_eq!(out, volta(&new));
            let q = Package::parse(&out).unwrap();
            assert_eq!(q.byte_array(0, at).unwrap(), new);
        }
        assert!(p.find_byte_array(0, b"nothing like it").unwrap().is_none());
        assert!(p.byte_array(0, 0).is_err());
    }

    fn set_export(data: &mut [u8], export_map: usize, export: usize, field: usize, v: u64) {
        let at = export_map + export * EXPORT_SIZE + field;
        data[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }

    /// A package `/Game/Maps/Old` whose export 0 is the asset `Old` and export 1 sits in it, both public.
    fn level_like() -> Vec<u8> {
        let exports = [export_bytes(0, 30), export_bytes(1, 5)];
        let data = package_with(
            "/Game/Maps/Old",
            &exports,
            &[&[(0, 0), (1, 0)], &[(0, 1), (1, 1)]],
            &[SCRIPT_IMPORT],
        );
        let p = Package::parse(&data).unwrap();
        let mut names = p.names.clone();
        names[0] = "Old".into();
        let mut data = p.with_names(&names).unwrap();
        let map = Package::parse(&data).unwrap().export_map;
        set_export(&mut data, map, 0, PUBLIC_EXPORT_HASH, name_id("Old"));
        set_export(&mut data, map, 1, 24, 0);
        set_export(&mut data, map, 1, PUBLIC_EXPORT_HASH, name_id("Old/Export1"));
        data
    }

    #[test]
    fn rewrites_the_name_map_and_moves_what_follows() {
        let data = sample_package("/Game/Things/Thing", &[5, 0, 300], &[2, 0, 1]);
        let p = Package::parse(&data).unwrap();
        assert_eq!(p.with_names(&p.names).unwrap(), data);

        let mut names = p.names.clone();
        names[1] = "AMuchLongerNameThanBefore".into();
        names.push("ERaceTrack::Sochi".into());
        let out = p.with_names(&names).unwrap();
        let q = Package::parse(&out).unwrap();
        assert_eq!(q.names, names);
        assert_eq!(q.name, "/Game/Things/Thing");
        assert_eq!(q.imports, p.imports);
        assert_eq!(q.exports()[1].name, "AMuchLongerNameThanBefore");
        for (i, n) in [5, 0, 300].into_iter().enumerate() {
            assert_eq!(q.export_data(i).unwrap(), export_bytes(i, n));
        }
        let (_, stored) = q.stored_names().unwrap();
        for (n, s) in names.iter().zip(stored) {
            assert_eq!(s.hash, city_hash64(n.to_lowercase().as_bytes()), "{n}");
            assert!(!s.wide);
            assert_eq!(s.bytes, n.as_bytes());
        }
        assert!(p.with_names(&names[..2]).is_err());
        names[0] = "Not ASCII \u{e9}".into();
        assert!(p.with_names(&names).is_err());
    }

    #[test]
    fn renames_a_package_its_asset_and_their_public_export_hashes() {
        let data = level_like();
        let p = Package::parse(&data).unwrap();
        assert_eq!(p.exports()[1].outer, Some(0));
        assert_eq!(p.exports()[0].outer, None);
        let out = p.rename("/Game/Elsewhere/New").unwrap();
        let q = Package::parse(&out).unwrap();
        assert_eq!(q.name, "/Game/Elsewhere/New");
        assert_eq!(q.exports()[0].name, "New");
        assert_eq!(q.exports()[0].public_export_hash, name_id("New"));
        assert_eq!(q.exports()[1].public_export_hash, name_id("New/Export1"));
        assert_eq!(q.export_data(0).unwrap(), export_bytes(0, 30));
        assert_eq!(q.export_data(1).unwrap(), export_bytes(1, 5));
        assert_eq!(q.rename("/Game/Maps/Old").unwrap(), data);

        let mut wrong = data.clone();
        set_export(&mut wrong, p.export_map, 0, PUBLIC_EXPORT_HASH, 0x1234);
        assert!(
            Package::parse(&wrong)
                .unwrap()
                .rename("/Game/Elsewhere/New")
                .is_err()
        );
    }

    #[test]
    fn refuses_packages_that_do_not_add_up() {
        let data = sample_package("/Game/A", &[10, 10], &[0, 1]);
        assert!(Package::parse(&data[..data.len() - 1]).is_err());
        let mut bad = data.clone();
        bad[4..8].copy_from_slice(&(data.len() as u32 + 1).to_le_bytes());
        assert!(Package::parse(&bad).is_err());
        assert!(Package::parse(&[0; 20]).is_err());

        let p = Package::parse(&data).unwrap();
        let mut overlapping = data.clone();
        let at = p.export_map + EXPORT_SIZE;
        overlapping[at..at + 8].copy_from_slice(&(COOKED_HEADER_SIZE + 5).to_le_bytes());
        let q = Package::parse(&overlapping).unwrap();
        assert!(q.replace_export(0, b"x").is_err());

        let imports = package_with(
            "/Game/B",
            &[vec![1]],
            &[&[(0, 0), (0, 1)]],
            &[0x8000_0000_0000_0000],
        );
        assert!(
            Package::parse(&imports)
                .unwrap()
                .standalone_store_entry()
                .is_err()
        );
    }

    #[test]
    fn renames_extra_names_and_the_public_export_hashes_that_follow() {
        let exports = [export_bytes(0, 30), export_bytes(1, 5)];
        let data = package_with(
            "/Game/Maps/BP_Old",
            &exports,
            &[&[(0, 0), (1, 0)], &[(0, 1), (1, 1)]],
            &[SCRIPT_IMPORT],
        );
        let p = Package::parse(&data).unwrap();
        let mut names = p.names.clone();
        names[0] = "BP_Old_C".into();
        let mut data = p.with_names(&names).unwrap();
        let map = Package::parse(&data).unwrap().export_map;
        set_export(&mut data, map, 0, PUBLIC_EXPORT_HASH, name_id("BP_Old_C"));
        set_export(&mut data, map, 1, 24, 0);
        set_export(&mut data, map, 1, PUBLIC_EXPORT_HASH, name_id("BP_Old_C/Export1"));

        let p = Package::parse(&data).unwrap();
        let kept_bytes = p.rename("/Game/Elsewhere/BP_New").unwrap();
        let kept = Package::parse(&kept_bytes).unwrap();
        assert_eq!(kept.exports()[0].name, "BP_Old_C");
        assert_eq!(kept.exports()[0].public_export_hash, name_id("BP_Old_C"));

        let out = p
            .renamed("/Game/Elsewhere/BP_New", &[("BP_Old_C", "BP_New_C")])
            .unwrap();
        let q = Package::parse(&out).unwrap();
        assert_eq!(q.name, "/Game/Elsewhere/BP_New");
        assert_eq!(q.exports()[0].name, "BP_New_C");
        assert_eq!(q.exports()[0].public_export_hash, name_id("BP_New_C"));
        assert_eq!(q.exports()[1].public_export_hash, name_id("BP_New_C/Export1"));
        assert_eq!(q.export_data(0).unwrap(), export_bytes(0, 30));
        assert_eq!(q.export_data(1).unwrap(), export_bytes(1, 5));
        assert_eq!(p.renamed("/Game/Maps/BP_Old", &[]).unwrap(), data);
    }

    #[test]
    fn changes_imported_public_export_hashes_in_place() {
        let exports = [export_bytes(0, 12), export_bytes(1, 7)];
        let hashes = [0x11, 0x22, 0x33, 0x44];
        let data = package_with_hashes(
            "/Game/Things/Thing",
            &exports,
            &[&[(0, 0), (1, 0)], &[(0, 1), (1, 1)]],
            &hashes,
            &[SCRIPT_IMPORT, 0x2000_0000_0000_0001],
        );
        let p = Package::parse(&data).unwrap();
        assert_eq!(p.imported_hashes().unwrap(), hashes);
        assert_eq!(p.imports, [SCRIPT_IMPORT, 0x2000_0000_0000_0001]);

        let out = p.with_imported_hashes(&[(0x22, 0x222), (0x44, 0x444), (0x99, 0x999)]);
        assert_eq!(out.len(), data.len());
        let q = Package::parse(&out).unwrap();
        assert_eq!(q.imported_hashes().unwrap(), [0x11, 0x222, 0x33, 0x444]);
        assert_eq!(q.imports, p.imports);
        assert_eq!(q.names, p.names);
        for (i, n) in [12, 7].into_iter().enumerate() {
            assert_eq!(q.export_data(i).unwrap(), export_bytes(i, n));
        }
        assert_eq!(p.with_imported_hashes(&[]), data);
        let none = package_with(
            "/Game/Things/Other",
            &exports,
            &[&[(0, 0), (1, 0)], &[(0, 1), (1, 1)]],
            &[SCRIPT_IMPORT],
        );
        assert!(
            Package::parse(&none)
                .unwrap()
                .imported_hashes()
                .unwrap()
                .is_empty()
        );
    }
}
