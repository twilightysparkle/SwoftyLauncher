//! The sponsors add-ons add, and the careers that hold one the build lacks.
//!
//! `$DATA/registry/sponsor-owners.json` keeps each added sponsor's code with the add-on that adds it and its
//! English name, from every build that had it; entries are never removed, so a career can still be told
//! about a sponsor whose add-on is off or no longer adds it. A missing or unreadable file means no warning.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Career, CareerNeeds};
use crate::manifest::AddonManifest;

const FILE: &str = "registry/sponsor-owners.json";
const MAX_BYTES: u64 = 512 * 1024;
const MAX_SPONSORS: usize = 2000;
const MAX_TEXT: usize = 128;
/// The career index field the core writes: the codes of the sponsors the player's team holds.
const CAREER_FIELD: &str = "sponsors";

/// A sponsor a career holds that the build lacks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingSponsor {
    pub name: String,
    /// The name of the add-on that adds it.
    pub addon: String,
    /// That add-on is on, so it is the sponsor that has to be added again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    pub addon: String,
    pub name: String,
    /// The code has stood for two sponsors. An add-on makes a code from the sponsor's name and can give it to
    /// another once that one is removed, and a career holds only the code, so nothing is said about it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ambiguous: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Owners {
    #[serde(default)]
    sponsors: BTreeMap<String, Owner>,
}

fn path(data: &Path) -> PathBuf {
    data.join(FILE)
}

// `None` when the file is there and does not read, so it is not written over.
fn load(data: &Path) -> Option<Owners> {
    let file = match std::fs::File::open(path(data)) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Owners::default()),
        Err(_) => return None,
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

pub fn read(data: &Path) -> BTreeMap<String, Owner> {
    load(data).unwrap_or_default().sponsors
}

/// Adds the sponsors of a build: `added` is each add-on sponsor's code and add-on, `names` the build's name
/// for each sponsor code. A failed write only loses the warning.
pub fn record(data: &Path, added: &BTreeMap<String, String>, names: &BTreeMap<String, String>) {
    let Some(mut owners) = load(data) else {
        return;
    };
    let mut changed = false;
    for (code, addon) in added {
        if code.is_empty() || code.len() > MAX_TEXT || addon.len() > MAX_TEXT {
            continue;
        }
        if !owners.sponsors.contains_key(code) && owners.sponsors.len() >= MAX_SPONSORS {
            continue;
        }
        let name = names.get(code).map_or(code.as_str(), String::as_str);
        let mut owner = Owner {
            addon: addon.clone(),
            name: name.chars().take(MAX_TEXT).collect(),
            ambiguous: false,
        };
        if let Some(was) = owners.sponsors.get(code) {
            // A name that did not read is the code, and says nothing about which sponsor it is.
            if owner.name == *code {
                owner.name.clone_from(&was.name);
            }
            owner.ambiguous =
                was.ambiguous || was.addon != owner.addon || (was.name != *code && was.name != owner.name);
        }
        if owners.sponsors.get(code) != Some(&owner) {
            owners.sponsors.insert(code.clone(), owner);
            changed = true;
        }
    }
    let size = || serde_json::to_vec_pretty(&owners).map_or(u64::MAX, |b| b.len() as u64);
    if changed && size() < MAX_BYTES {
        crate::write_json_shared(&path(data), &owners).ok();
    }
}

/// The sponsors of `career` that `present`, the codes of the build's sponsors, lacks and an add-on added.
/// Nothing when `present` is empty: the build's sponsors did not read.
fn missing(
    career: &Career,
    present: &BTreeMap<String, String>,
    owners: &BTreeMap<String, Owner>,
    on: &[String],
    installed: &BTreeMap<String, AddonManifest>,
) -> Vec<MissingSponsor> {
    if present.is_empty() {
        return Vec::new();
    }
    let codes = career
        .extra
        .get(CAREER_FIELD)
        .and_then(serde_json::Value::as_array);
    codes
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .filter(|code| !present.contains_key(*code))
        .filter_map(|code| owners.get(code).filter(|o| !o.ambiguous))
        .map(|o| MissingSponsor {
            name: o.name.clone(),
            addon: installed
                .get(&o.addon)
                .map_or_else(|| o.addon.clone(), |m| m.name.clone()),
            on: on.contains(&o.addon),
        })
        .collect()
}

pub fn mark_missing_sponsors(
    needs: &mut [CareerNeeds],
    careers: &[Career],
    present: &BTreeMap<String, String>,
    owners: &BTreeMap<String, Owner>,
    on: &[String],
    installed: &BTreeMap<String, AddonManifest>,
) {
    for n in needs {
        if let Some(career) = careers.iter().find(|c| c.career == n.career) {
            n.sponsors = missing(career, present, owners, on, installed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("swofty-sponsors-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        dir
    }

    #[test]
    fn a_sponsor_the_build_lacks_is_named_with_its_addon() {
        let data = &scratch("named");
        record(
            data,
            &map(&[("sponsor_1", "a.sponsors")]),
            &map(&[("sponsor_1", "Acme")]),
        );
        record(data, &map(&[("sponsor_2", "a.sponsors")]), &map(&[]));
        let owners = read(data);
        assert_eq!(owners.len(), 2, "an earlier build's sponsor stays");
        assert_eq!(owners["sponsor_1"].name, "Acme");
        assert_eq!(owners["sponsor_2"].name, "sponsor_2");

        let career: Career = serde_json::from_value(serde_json::json!({
            "career": "c", "sponsors": ["stock", "sponsor_1", "unknown"]
        }))
        .unwrap();
        let present = map(&[("stock", "Stock")]);
        let got = missing(&career, &present, &owners, &[], &BTreeMap::new());
        assert_eq!(
            got,
            vec![MissingSponsor {
                name: "Acme".into(),
                addon: "a.sponsors".into(),
                on: false
            }]
        );
        assert!(missing(&career, &map(&[]), &owners, &[], &BTreeMap::new()).is_empty());
        let all = map(&[("stock", "Stock"), ("sponsor_1", "Acme")]);
        assert!(missing(&career, &all, &owners, &[], &BTreeMap::new()).is_empty());
    }

    #[test]
    fn a_code_given_to_another_sponsor_says_nothing() {
        let data = &scratch("reused");
        let added = map(&[("new_sponsor", "a.sponsors")]);
        record(data, &added, &map(&[]));
        record(data, &added, &map(&[("new_sponsor", "Acme")]));
        assert!(
            !read(data)["new_sponsor"].ambiguous,
            "a name that reads later is no other sponsor"
        );
        record(data, &added, &map(&[]));
        assert_eq!(read(data)["new_sponsor"].name, "Acme");
        record(data, &added, &map(&[("new_sponsor", "Globex")]));
        record(data, &added, &map(&[("new_sponsor", "Globex")]));
        let owners = read(data);
        assert!(owners["new_sponsor"].ambiguous);
        let career: Career = serde_json::from_value(serde_json::json!({
            "career": "c", "sponsors": ["new_sponsor"]
        }))
        .unwrap();
        let present = map(&[("stock", "Stock")]);
        assert!(missing(&career, &present, &owners, &[], &BTreeMap::new()).is_empty());
    }

    #[test]
    fn a_broken_or_oversized_owner_file_warns_of_nothing_and_is_kept() {
        let data = &scratch("broken");
        std::fs::create_dir_all(data.join("registry")).unwrap();
        for bytes in [b"not json".to_vec(), vec![b' '; MAX_BYTES as usize + 1]] {
            std::fs::write(path(data), &bytes).unwrap();
            assert!(read(data).is_empty());
            record(data, &map(&[("sponsor_1", "a.sponsors")]), &map(&[]));
            assert_eq!(std::fs::read(path(data)).unwrap(), bytes);
        }
    }
}
