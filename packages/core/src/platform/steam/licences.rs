//! The apps in the Steam libraries on this computer, read from Steam's package cache
//! (`appcache/packageinfo.vdf`): the package info the client fetched for the licences it knows.
//!
//! The cache is machine-wide (every account that signed in on this Steam), holds family-shared licences and can
//! keep a refunded one, so an app in it reads as "in a Steam library here". An app missing from it says nothing:
//! the client may not have fetched that package yet.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const MAGIC_V27: u32 = 0x0656_5527;
const MAGIC_V28: u32 = 0x0656_5528;
const END_OF_PACKAGES: u32 = u32::MAX;

/// The app ids every package in the package caches under `roots` lists; `None` when no root has one it can read.
pub fn library_apps(roots: &[PathBuf]) -> Option<BTreeSet<u32>> {
    let mut found: Option<BTreeSet<u32>> = None;
    for apps in roots.iter().filter_map(|r| cached_apps(r)) {
        found.get_or_insert_with(BTreeSet::new).extend(apps);
    }
    found
}

/// The app ids the package cache of the Steam at `steam_root` lists.
pub fn cached_apps(steam_root: &Path) -> Option<BTreeSet<u32>> {
    package_apps(&std::fs::read(steam_root.join("appcache/packageinfo.vdf")).ok()?)
}

/// The app ids of every package in a `packageinfo.vdf`; `None` for a format this reader doesn't know.
pub fn package_apps(bytes: &[u8]) -> Option<BTreeSet<u32>> {
    let mut r = Reader { bytes, at: 0 };
    let magic = r.u32()?;
    if magic != MAGIC_V27 && magic != MAGIC_V28 {
        return None;
    }
    r.u32()?;
    let mut apps = BTreeSet::new();
    loop {
        if r.u32()? == END_OF_PACKAGES {
            return Some(apps);
        }
        r.skip(20 + 4)?;
        if magic == MAGIC_V28 {
            r.skip(8)?;
        }
        r.node(&mut apps, false)?;
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let out = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(out)
    }

    fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn cstr(&mut self) -> Option<&'a [u8]> {
        let len = self.bytes.get(self.at..)?.iter().position(|b| *b == 0)?;
        let out = self.take(len)?;
        self.skip(1)?;
        Some(out)
    }

    fn wide(&mut self) -> Option<()> {
        while self.take(2)? != [0, 0] {}
        Some(())
    }

    /// Reads one binary KeyValues node, adding the values of every `appids` node in it to `apps`.
    fn node(&mut self, apps: &mut BTreeSet<u32>, in_appids: bool) -> Option<()> {
        loop {
            let kind = self.u8()?;
            if kind == 8 || kind == 11 {
                return Some(());
            }
            let key = self.cstr()?;
            let appids = key == b"appids";
            match kind {
                0 => self.node(apps, appids)?,
                1 => self.cstr().map(|_| ())?,
                2 | 4 | 6 => {
                    let v = self.u32()?;
                    if in_appids {
                        apps.insert(v);
                    }
                }
                3 => self.skip(4)?,
                5 => self.wide()?,
                7 | 10 => self.skip(8)?,
                _ => return None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kv_int(out: &mut Vec<u8>, key: &str, v: u32) {
        out.push(2);
        out.extend(key.as_bytes());
        out.push(0);
        out.extend(v.to_le_bytes());
    }

    fn kv_open(out: &mut Vec<u8>, key: &str) {
        out.push(0);
        out.extend(key.as_bytes());
        out.push(0);
    }

    fn package(out: &mut Vec<u8>, id: u32, apps: &[u32], token: bool) {
        out.extend(id.to_le_bytes());
        out.extend([0xab; 20]);
        out.extend(7u32.to_le_bytes());
        if token {
            out.extend(0u64.to_le_bytes());
        }
        kv_open(out, &id.to_string());
        kv_int(out, "packageid", id);
        out.push(1);
        out.extend(b"name\0Some package\0");
        kv_open(out, "appids");
        for (i, app) in apps.iter().enumerate() {
            kv_int(out, &i.to_string(), *app);
        }
        out.push(8);
        kv_open(out, "depotids");
        kv_int(out, "0", 999_999);
        out.push(8);
        out.push(7);
        out.extend(b"expiry\0");
        out.extend(0u64.to_le_bytes());
        out.push(8);
        out.push(8);
    }

    fn cache(magic: u32, packages: &[(u32, &[u32])]) -> Vec<u8> {
        let mut out = magic.to_le_bytes().to_vec();
        out.extend(1u32.to_le_bytes());
        for (id, apps) in packages {
            package(&mut out, *id, apps, magic == MAGIC_V28);
        }
        out.extend(END_OF_PACKAGES.to_le_bytes());
        out
    }

    #[test]
    fn reads_the_apps_of_every_package_and_not_its_depots() {
        let bytes = cache(MAGIC_V28, &[(0, &[7, 570]), (279_940, &[728_880])]);
        let apps = package_apps(&bytes).unwrap();
        assert_eq!(apps, BTreeSet::from([7, 570, 728_880]));
        assert!(!apps.contains(&999_999));
        let old = cache(MAGIC_V27, &[(1_233_780, &[3_059_520])]);
        assert_eq!(package_apps(&old).unwrap(), BTreeSet::from([3_059_520]));
    }

    #[test]
    fn an_unknown_or_cut_cache_reads_as_unknown() {
        assert_eq!(package_apps(&cache(0x0656_5529, &[(1, &[2])])), None);
        let bytes = cache(MAGIC_V28, &[(279_940, &[728_880])]);
        assert_eq!(package_apps(&bytes[..bytes.len() - 6]), None);
        assert_eq!(package_apps(&[]), None);
    }

    #[test]
    fn the_roots_add_up_and_none_with_a_cache_is_unknown() {
        let base = std::env::temp_dir().join(format!("swofty-licences-{}", std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        let (a, b) = (base.join("a"), base.join("b"));
        for (root, apps) in [(&a, [728_880u32]), (&b, [3_059_520])] {
            std::fs::create_dir_all(root.join("appcache")).unwrap();
            std::fs::write(
                root.join("appcache/packageinfo.vdf"),
                cache(MAGIC_V28, &[(1, &apps)]),
            )
            .unwrap();
        }
        assert_eq!(library_apps(&[base.join("none")]), None);
        assert_eq!(
            library_apps(&[a, b, base.join("none")]).unwrap(),
            BTreeSet::from([728_880, 3_059_520])
        );
        std::fs::remove_dir_all(&base).ok();
    }
}
