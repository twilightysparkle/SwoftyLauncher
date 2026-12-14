//! Localization resources as UE 5.1 writes them: a culture's compiled text (`.locres`, versions with hashed keys) and
//! a localization target's list of cultures (`.locmeta`). A resource reads into its entries, takes new text for them,
//! and writes back with its string table rebuilt.

use crate::bytes::Reader;
use crate::unreal::archive::{count, i64, put_len, put_string, put_u8, put_u32, put_u64, string};
use crate::unreal::cityhash::city_hash64;
use crate::{Error, Result};

const LOCRES_MAGIC: [u32; 4] = [0x7574_140e, 0xfc03_4a67, 0x9d90_154a, 0x1b7f_37c3];
const LOCMETA_MAGIC: [u32; 4] = [0xa14c_ee4f, 0x8355_4868, 0xbd46_4c6c, 0x7c50_da70];
/// `Optimized_CRC32`: keys carry their hash and the header counts the entries. Later versions only change the hash.
const HASHED_KEYS: u8 = 2;
const NEWEST: u8 = 3;

/// The reflected CRC-32 table `FCrc::StrCrc32` uses (polynomial 0xEDB88320).
const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// `FCrc::StrCrc32`: each character as four bytes, low first.
fn str_crc32(s: &str) -> u32 {
    let mut crc = !0u32;
    for c in s.encode_utf16() {
        let mut ch = u32::from(c);
        for _ in 0..4 {
            crc = (crc >> 8) ^ CRC_TABLE[((crc ^ ch) & 0xFF) as usize];
            ch >>= 8;
        }
    }
    !crc
}

/// The hash a resource of `version` stores for a namespace or key `s`: `FCrc::StrCrc32` for `Optimized_CRC32` (2),
/// CityHash64 of the UTF-16 text folded to 32 bits the way `GetTypeHash(uint64)` folds it for
/// `Optimized_CityHash64_UTF16` (3).
pub fn key_hash(version: u8, s: &str) -> u32 {
    match version {
        HASHED_KEYS => str_crc32(s),
        _ => {
            let bytes: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let h = city_hash64(&bytes);
            (h as u32).wrapping_add(((h >> 32) as u32).wrapping_mul(23))
        }
    }
}

/// One localized string: its namespace and key with the hashes the file stores for them, the hash of the source
/// text it was translated from, and the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub namespace: String,
    pub namespace_hash: u32,
    pub key: String,
    pub key_hash: u32,
    pub source_hash: u32,
    pub text: String,
}

/// A namespace's keys as `LocRes::to_bytes` writes them, each with its string table index; the first gives the
/// namespace's name and hash.
struct Namespace<'a> {
    first: &'a Entry,
    keys: Vec<(&'a Entry, usize)>,
}

/// A culture's `.locres`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocRes {
    pub version: u8,
    /// In file order, each namespace's keys together.
    pub entries: Vec<Entry>,
}

fn magic(r: &mut Reader, want: [u32; 4], name: &'static str) -> Result<()> {
    let at = r.pos;
    for w in want {
        if r.u32()? != w {
            return Err(Error::Magic {
                offset: at,
                expected: name,
            });
        }
    }
    Ok(())
}

fn put_magic(out: &mut Vec<u8>, magic: [u32; 4]) {
    for m in magic {
        put_u32(out, m);
    }
}

impl LocRes {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data, 0);
        magic(&mut r, LOCRES_MAGIC, "a locres GUID")?;
        let version = r.u8()?;
        if !(HASHED_KEYS..=NEWEST).contains(&version) {
            return Err(Error::Format(format!(
                "locres version {version} is not one with hashed keys ({HASHED_KEYS} to {NEWEST})"
            )));
        }
        let strings_at = i64(&mut r)?;
        let strings_at = usize::try_from(strings_at)
            .ok()
            .filter(|&at| at <= data.len())
            .ok_or_else(|| {
                Error::Format(format!("locres string table offset {strings_at} is out of range"))
            })?;
        let mut strings = Reader::new(data, strings_at);
        let texts: Vec<String> = (0..count(&mut strings, 8)?)
            .map(|_| {
                let text = string(&mut strings)?;
                strings.u32()?;
                Ok(text)
            })
            .collect::<Result<_>>()?;
        r.u32()?;
        let mut entries = Vec::new();
        for _ in 0..count(&mut r, 8)? {
            let namespace_hash = r.u32()?;
            let namespace = string(&mut r)?;
            for _ in 0..count(&mut r, 16)? {
                let key_hash = r.u32()?;
                let key = string(&mut r)?;
                let source_hash = r.u32()?;
                let at = r.pos;
                let index = r.u32()? as usize;
                let text = texts
                    .get(index)
                    .ok_or_else(|| {
                        Error::Format(format!("locres string index {index} at {at:#x} is out of range"))
                    })?
                    .clone();
                entries.push(Entry {
                    namespace: namespace.clone(),
                    namespace_hash,
                    key,
                    key_hash,
                    source_hash,
                    text,
                });
            }
        }
        Ok(Self { version, entries })
    }

    pub fn get(&self, namespace: &str, key: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.namespace == namespace && e.key == key)
    }

    /// Gives `key` new text; false when the resource has no such key.
    pub fn set(&mut self, namespace: &str, key: &str, text: &str) -> bool {
        match self
            .entries
            .iter_mut()
            .find(|e| e.namespace == namespace && e.key == key)
        {
            Some(e) => {
                e.text = text.to_owned();
                true
            }
            None => false,
        }
    }

    /// Adds `entry`, or takes its text and hashes when the key is already there. An entry for a key this culture
    /// lacks comes from another culture of the same target, whose hashes are the same.
    pub fn insert(&mut self, entry: Entry) {
        match self
            .entries
            .iter_mut()
            .find(|e| e.namespace == entry.namespace && e.key == entry.key)
        {
            Some(e) => *e = entry,
            None => {
                let at = self
                    .entries
                    .iter()
                    .rposition(|e| e.namespace == entry.namespace)
                    .map_or(self.entries.len(), |i| i + 1);
                self.entries.insert(at, entry);
            }
        }
    }

    /// The resource with one string table entry per distinct text, counting the keys that use it.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut texts: Vec<(&str, u32)> = Vec::new();
        let mut index_of = std::collections::HashMap::new();
        let mut namespaces: Vec<Namespace> = Vec::new();
        for e in &self.entries {
            let index = *index_of.entry(e.text.as_str()).or_insert_with(|| {
                texts.push((e.text.as_str(), 0));
                texts.len() - 1
            });
            texts[index].1 += 1;
            match namespaces.iter_mut().find(|n| n.first.namespace == e.namespace) {
                Some(n) => n.keys.push((e, index)),
                None => namespaces.push(Namespace {
                    first: e,
                    keys: vec![(e, index)],
                }),
            }
        }
        let mut out = Vec::new();
        put_magic(&mut out, LOCRES_MAGIC);
        put_u8(&mut out, self.version);
        let strings_at = out.len();
        put_u64(&mut out, 0);
        put_len(&mut out, self.entries.len())?;
        put_len(&mut out, namespaces.len())?;
        for n in &namespaces {
            put_u32(&mut out, n.first.namespace_hash);
            put_string(&mut out, &n.first.namespace)?;
            put_len(&mut out, n.keys.len())?;
            for (e, index) in &n.keys {
                put_u32(&mut out, e.key_hash);
                put_string(&mut out, &e.key)?;
                put_u32(&mut out, e.source_hash);
                put_len(&mut out, *index)?;
            }
        }
        let at = out.len() as u64;
        out[strings_at..strings_at + 8].copy_from_slice(&at.to_le_bytes());
        put_len(&mut out, texts.len())?;
        for (text, uses) in texts {
            put_string(&mut out, text)?;
            put_u32(&mut out, uses);
        }
        Ok(out)
    }
}

/// A localization target's `.locmeta`: its native culture and the cultures it was compiled for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocMeta {
    pub native_culture: String,
    /// The native culture's resource, relative to the target's folder (`en/Volta.locres`).
    pub native_locres: String,
    pub cultures: Vec<String>,
}

impl LocMeta {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data, 0);
        magic(&mut r, LOCMETA_MAGIC, "a locmeta GUID")?;
        let version = r.u8()?;
        let native_culture = string(&mut r)?;
        let native_locres = string(&mut r)?;
        let cultures = if version >= 1 {
            (0..count(&mut r, 4)?)
                .map(|_| string(&mut r))
                .collect::<Result<_>>()?
        } else {
            vec![native_culture.clone()]
        };
        Ok(Self {
            native_culture,
            native_locres,
            cultures,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(namespace: &str, key: &str, text: &str) -> Entry {
        Entry {
            namespace: namespace.into(),
            namespace_hash: namespace.len() as u32 + 1,
            key: key.into(),
            key_hash: key.len() as u32 * 7,
            source_hash: text.len() as u32 * 13,
            text: text.into(),
        }
    }

    fn stock() -> LocRes {
        LocRes {
            version: NEWEST,
            entries: vec![
                entry("", "TRACK_NAME_16", "SOCHI AUTODROM"),
                entry("", "TRACK_NAME_CIRCUIT_LIST_16", "SOCHI AUTODROM"),
                entry("", "TRACK_COUNTRY_16", "Russia"),
                entry("Menu", "OK", "OK"),
            ],
        }
    }

    #[test]
    fn writes_what_it_reads() {
        let bytes = stock().to_bytes().unwrap();
        assert_eq!(&bytes[..4], &LOCRES_MAGIC[0].to_le_bytes());
        assert_eq!(bytes[16], NEWEST);
        let back = LocRes::parse(&bytes).unwrap();
        assert_eq!(back, stock());
        assert_eq!(back.to_bytes().unwrap(), bytes);
    }

    #[test]
    fn shares_one_string_between_keys() {
        let bytes = stock().to_bytes().unwrap();
        let at = u64::from_le_bytes(bytes[17..25].try_into().unwrap()) as usize;
        assert_eq!(u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()), 3);
        let mut r = Reader::new(&bytes, at + 4);
        assert_eq!(string(&mut r).unwrap(), "SOCHI AUTODROM");
        assert_eq!(r.u32().unwrap(), 2);
    }

    #[test]
    fn takes_new_text_for_a_key_another_shares() {
        let mut res = stock();
        assert!(res.set("", "TRACK_NAME_16", "Bahrain Reverse"));
        assert!(!res.set("", "TRACK_NAME_99", "nothing"));
        let back = LocRes::parse(&res.to_bytes().unwrap()).unwrap();
        assert_eq!(back.get("", "TRACK_NAME_16").unwrap().text, "Bahrain Reverse");
        assert_eq!(
            back.get("", "TRACK_NAME_CIRCUIT_LIST_16").unwrap().text,
            "SOCHI AUTODROM"
        );
        assert_eq!(back.get("", "TRACK_NAME_16").unwrap().key_hash, 13 * 7);
    }

    #[test]
    fn inserts_a_key_in_its_namespace() {
        let mut res = stock();
        res.insert(entry("", "RACE_NAME_16", "巴林反向大奖赛"));
        res.insert(entry("Other", "A", "a"));
        let back = LocRes::parse(&res.to_bytes().unwrap()).unwrap();
        let keys: Vec<&str> = back.entries.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "TRACK_NAME_16",
                "TRACK_NAME_CIRCUIT_LIST_16",
                "TRACK_COUNTRY_16",
                "RACE_NAME_16",
                "OK",
                "A"
            ]
        );
        assert_eq!(back.get("", "RACE_NAME_16").unwrap().text, "巴林反向大奖赛");
        res.insert(entry("", "RACE_NAME_16", "Bahrain Reverse Grand Prix"));
        assert_eq!(res.entries.len(), 6);
        assert_eq!(
            res.get("", "RACE_NAME_16").unwrap().text,
            "Bahrain Reverse Grand Prix"
        );
    }

    #[test]
    fn rejects_other_files_and_versions() {
        assert!(matches!(LocRes::parse(&[0; 32]), Err(Error::Magic { .. })));
        let mut bytes = stock().to_bytes().unwrap();
        bytes[16] = 1;
        assert!(LocRes::parse(&bytes).is_err());
        let mut bytes = stock().to_bytes().unwrap();
        bytes[17..25].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(LocRes::parse(&bytes).is_err());
    }

    #[test]
    fn reads_the_cultures_of_a_locmeta() {
        let mut out = Vec::new();
        put_magic(&mut out, LOCMETA_MAGIC);
        put_u8(&mut out, 1);
        put_string(&mut out, "en").unwrap();
        put_string(&mut out, "en/Volta.locres").unwrap();
        put_len(&mut out, 3).unwrap();
        for c in ["de", "en", "zh-Hans"] {
            put_string(&mut out, c).unwrap();
        }
        let meta = LocMeta::parse(&out).unwrap();
        assert_eq!(meta.native_culture, "en");
        assert_eq!(meta.native_locres, "en/Volta.locres");
        assert_eq!(meta.cultures, ["de", "en", "zh-Hans"]);
    }
}
