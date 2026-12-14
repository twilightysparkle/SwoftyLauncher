//! `<game>/swofty/registry/index.json`, written by the build so the core
//! finds the addons without code and every addon's data files. The format
//! (`packages/sdk/std/index.schema.json`):
//!
//! ```json
//! {
//!   "version": 1,
//!   "profile": "Tails what-if",
//!   "order": ["swofty.core", "swofty.progressive", "mod.esp"],
//!   "data": { "mod.esp": ["addons/mod.esp/registry/layers.json", "addons/mod.esp/registry/sounds.json"] },
//!   "registry": { "mod.esp": "addons/mod.esp/registry.json" },
//!   "addons": { "mod.esp": { "name": "ESP", "version": "1.0.0", "code": false } }
//! }
//! ```
//!
//! - `profile`: the launcher profile the build is for.
//! - `order`: every addon on in the profile, in load order.
//! - `data`: each addon's data files, by addon in load order and by path
//!   within one, as paths under `<game>/swofty/`. The build places each file
//!   there.
//! - `registry`: each addon's `registry.json`, placed the same way, for the
//!   guards, `saves` and the `service` and `hook` requirements the core
//!   checks in game.
//! - `addons`: the name, version and whether it has code (native DLLs in
//!   its operations) of every addon in `data` or `registry`.
//!
//! Object keys are written in load order; readers take the order from
//! `order`. A profile with no data files and no `registry.json` gets no
//! index, so its build is the same as on 1.5.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::ser::{Serialize, SerializeMap, SerializeStruct, Serializer};

use super::deps::Std;
use crate::build::ADDONS_DIR;
use crate::install::LOADER_DIR;
use crate::manifest::AddonManifest;

pub const VERSION: u32 = 1;
/// The index's path in the game folder.
pub const PATH: &str = "swofty/registry/index.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub code: bool,
    pub data: Vec<String>,
    pub registry: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Index {
    pub profile: String,
    pub order: Vec<String>,
    pub addons: Vec<Entry>,
}

/// The index and the files the build places for it: game path to source path.
pub struct Placed {
    pub index: Index,
    pub files: BTreeMap<String, PathBuf>,
    /// The data files the build writes itself (a track's deploy limit profiles): game path to the file's text.
    pub generated: BTreeMap<String, String>,
}

impl Placed {
    /// An index with no addon yet, for a profile whose only data files are the build's own.
    pub fn empty(profile: &str, order: &[String]) -> Self {
        Self {
            index: Index {
                profile: profile.to_owned(),
                order: order.to_vec(),
                addons: Vec::new(),
            },
            files: BTreeMap::new(),
            generated: BTreeMap::new(),
        }
    }

    /// Lists the data file `rel` (a path in the addon's folder that the addon does not ship) under the addon `m`,
    /// with the text the build writes for it. The addon gets an entry in load order when it has none.
    pub fn add_generated(&mut self, m: &AddonManifest, rel: &str, text: String) {
        let id = &m.id;
        let at = match self.index.addons.iter().position(|e| &e.id == id) {
            Some(at) => at,
            None => {
                let place = |x: &str| self.index.order.iter().position(|o| o == x).unwrap_or(usize::MAX);
                let mine = place(id);
                let at = self
                    .index
                    .addons
                    .iter()
                    .position(|e| place(&e.id) > mine)
                    .unwrap_or(self.index.addons.len());
                self.index.addons.insert(
                    at,
                    Entry {
                        id: id.clone(),
                        name: m.name.clone(),
                        version: m.version.to_string(),
                        code: !m.operations.native.is_empty(),
                        data: Vec::new(),
                        registry: None,
                    },
                );
                at
            }
        };
        let path = under_loader(id, rel);
        if !self.index.addons[at].data.contains(&path) {
            self.index.addons[at].data.push(path.clone());
        }
        self.generated.insert(format!("{LOADER_DIR}/{path}"), text);
    }
}

fn under_loader(id: &str, rel: &str) -> String {
    format!("{ADDONS_DIR}/{id}/{rel}")
}

impl Index {
    /// The index for the addons `order` (with their 1.6 files in `std`), or `None` when none of
    /// them has a data file or a `registry.json`.
    pub fn plan(
        profile: &str,
        order: &[String],
        manifests: &BTreeMap<String, AddonManifest>,
        std: &BTreeMap<String, Std>,
        addon_dir: impl Fn(&str) -> PathBuf,
    ) -> Option<Placed> {
        let mut index = Index {
            profile: profile.to_owned(),
            order: order.to_vec(),
            addons: Vec::new(),
        };
        let mut files = BTreeMap::new();
        for id in order {
            let (Some(s), Some(m)) = (std.get(id), manifests.get(id)) else {
                continue;
            };
            let has_registry = s.registry.is_some();
            if s.data_files.is_empty() && !has_registry && s.files.files.is_empty() {
                continue;
            }
            let dir = addon_dir(id);
            let data: Vec<String> = s.data_files.iter().map(|rel| under_loader(id, rel)).collect();
            for rel in s.data_files.iter().chain(&s.files.files) {
                files.insert(format!("{LOADER_DIR}/{}", under_loader(id, rel)), dir.join(rel));
            }
            let registry = has_registry.then(|| under_loader(id, super::manifest::FILE));
            if let Some(r) = &registry {
                files.insert(format!("{LOADER_DIR}/{r}"), dir.join(super::manifest::FILE));
            }
            index.addons.push(Entry {
                id: id.clone(),
                name: m.name.clone(),
                version: m.version.to_string(),
                code: !m.operations.native.is_empty(),
                data,
                registry,
            });
        }
        (!index.addons.is_empty()).then_some(Placed {
            index,
            files,
            generated: BTreeMap::new(),
        })
    }

    /// What the build hash counts for the index: the index itself, each data file and
    /// `registry.json` whole, and each other placed file as [`Self::stamp_file`] has it.
    pub fn stamp(placed: &Placed) -> crate::Result<Vec<u8>> {
        let mut out = placed.index.to_json().into_bytes();
        for (rel, src) in &placed.files {
            out.extend(Self::stamp_file(rel, src)?);
        }
        out.extend(Self::stamp_generated(placed));
        Ok(out)
    }

    /// The share of [`Self::stamp`] of the data files the build writes itself: each one's path and text.
    pub fn stamp_generated(placed: &Placed) -> Vec<u8> {
        let mut out = Vec::new();
        for (rel, text) in &placed.generated {
            out.extend(format!("std {rel};{text}").bytes());
        }
        out
    }

    /// One placed file's share of [`Self::stamp`]: a data file whole, another file of at most
    /// [`CONTENT_STAMP_MAX`] bytes by its SHA-256 and a larger one by its size and modified time. A build
    /// hook that writes the same logos on every build moves their modified times, which gave every build a
    /// new hash, so no build was ever reused.
    pub fn stamp_file(rel: &str, src: &std::path::Path) -> crate::Result<Vec<u8>> {
        use sha2::Digest;
        let mut out = format!("std {rel};").into_bytes();
        if rel.ends_with(".json") {
            out.extend(std::fs::read(src).map_err(crate::io_err(src))?);
            return Ok(out);
        }
        let meta = std::fs::metadata(src).map_err(crate::io_err(src))?;
        if meta.is_file() && meta.len() <= CONTENT_STAMP_MAX {
            let data = std::fs::read(src).map_err(crate::io_err(src))?;
            let sha = crate::game_folder::baseline::hex(&sha2::Sha256::digest(&data));
            out.extend(format!("{}|sha256 {sha};", meta.len()).bytes());
        } else {
            out.extend(format!("{}|{:?};", meta.len(), meta.modified().ok()).bytes());
        }
        Ok(out)
    }

    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("serialisable");
        text.push('\n');
        text
    }
}

/// The largest placed file [`Index::stamp_file`] keys by its bytes.
const CONTENT_STAMP_MAX: u64 = 4 << 20;

struct Ordered<'a, F>(&'a [Entry], F);

impl<F, T> Serialize for Ordered<'_, F>
where
    F: Fn(&Entry) -> Option<T>,
    T: Serialize,
{
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(None)?;
        for e in self.0 {
            if let Some(v) = (self.1)(e) {
                map.serialize_entry(&e.id, &v)?;
            }
        }
        map.end()
    }
}

#[derive(serde::Serialize)]
struct About {
    name: String,
    version: String,
    code: bool,
}

impl Serialize for Index {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("Index", 6)?;
        st.serialize_field("version", &VERSION)?;
        st.serialize_field("profile", &self.profile)?;
        st.serialize_field("order", &self.order)?;
        st.serialize_field(
            "data",
            &Ordered(&self.addons, |e: &Entry| {
                (!e.data.is_empty()).then(|| e.data.clone())
            }),
        )?;
        st.serialize_field("registry", &Ordered(&self.addons, |e: &Entry| e.registry.clone()))?;
        st.serialize_field(
            "addons",
            &Ordered(&self.addons, |e: &Entry| {
                Some(About {
                    name: e.name.clone(),
                    version: e.version.clone(),
                    code: e.code,
                })
            }),
        )?;
        st.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(id: &str, native: bool) -> AddonManifest {
        let ops = if native {
            r#""operations": { "native": [ { "dll": "native/x.dll" } ] },"#
        } else {
            ""
        };
        serde_json::from_str(&format!(
            r#"{{ "schema_version": 1, "id": "{id}", "name": "Name {id}", "version": "1.2.0", "author": "a",
                 {ops} "compat": {{ "game": "f1_25" }} }}"#
        ))
        .unwrap()
    }

    fn std_of(m: &AddonManifest, data: &[&str], registry: bool) -> Std {
        let mut s = Std::bare(m);
        s.data_files = data.iter().map(|d| d.to_string()).collect();
        s.registry = registry.then(Default::default);
        s
    }

    #[test]
    fn a_data_file_the_build_writes_is_listed_under_its_addon_in_load_order() {
        let order: Vec<String> = ["a.data", "t.track", "z.late"].map(String::from).to_vec();
        let ms: BTreeMap<String, AddonManifest> = ["a.data", "t.track", "z.late"]
            .into_iter()
            .map(|id| (id.to_owned(), manifest(id, false)))
            .collect();
        let std: BTreeMap<String, Std> = [
            ("a.data", std_of(&ms["a.data"], &["registry/layers.json"], false)),
            ("t.track", std_of(&ms["t.track"], &[], false)),
            ("z.late", std_of(&ms["z.late"], &["registry/sounds.json"], false)),
        ]
        .into_iter()
        .map(|(id, s)| (id.to_owned(), s))
        .collect();
        let mut placed = Index::plan("P", &order, &ms, &std, |id| {
            PathBuf::from("/store/addons").join(id)
        })
        .unwrap();
        let before = Index::stamp_generated(&placed);
        placed.add_generated(
            &ms["t.track"],
            "registry/swofty-track-ers-ring.json",
            "{}\n".to_owned(),
        );
        placed.add_generated(
            &ms["a.data"],
            "registry/swofty-track-ers-oval.json",
            "{}\n".to_owned(),
        );
        placed.add_generated(
            &ms["a.data"],
            "registry/swofty-track-ers-oval.json",
            "{ }\n".to_owned(),
        );
        let ids: Vec<&str> = placed.index.addons.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["a.data", "t.track", "z.late"]);
        assert_eq!(
            placed.index.addons[0].data,
            [
                "addons/a.data/registry/layers.json",
                "addons/a.data/registry/swofty-track-ers-oval.json"
            ]
        );
        assert_eq!(
            placed.index.addons[1].data,
            ["addons/t.track/registry/swofty-track-ers-ring.json"]
        );
        assert_eq!(placed.index.addons[1].name, "Name t.track");
        assert_eq!(
            placed.generated["swofty/addons/a.data/registry/swofty-track-ers-oval.json"],
            "{ }\n"
        );
        assert_eq!(placed.generated.len(), 2);
        assert_ne!(Index::stamp_generated(&placed), before);

        let mut alone = Placed::empty("P", &order);
        alone.add_generated(
            &ms["t.track"],
            "registry/swofty-track-ers-ring.json",
            "{}\n".to_owned(),
        );
        assert_eq!(alone.index.addons.len(), 1);
        assert!(
            alone
                .index
                .to_json()
                .contains("addons/t.track/registry/swofty-track-ers-ring.json")
        );
    }

    #[test]
    fn lists_data_files_and_registry_files_in_load_order() {
        let order: Vec<String> = ["swofty.core", "z.code", "a.data", "m.old"]
            .map(String::from)
            .to_vec();
        let ms: BTreeMap<String, AddonManifest> = [
            ("swofty.core", false),
            ("z.code", true),
            ("a.data", false),
            ("m.old", false),
        ]
        .into_iter()
        .map(|(id, n)| (id.to_owned(), manifest(id, n)))
        .collect();
        let std: BTreeMap<String, Std> = [
            ("swofty.core", std_of(&ms["swofty.core"], &[], false)),
            ("z.code", std_of(&ms["z.code"], &[], true)),
            (
                "a.data",
                std_of(
                    &ms["a.data"],
                    &["registry/layers.json", "registry/sounds.json"],
                    true,
                ),
            ),
            ("m.old", std_of(&ms["m.old"], &[], false)),
        ]
        .into_iter()
        .map(|(id, s)| (id.to_owned(), s))
        .collect();
        let placed = Index::plan("Tails what-if", &order, &ms, &std, |id| {
            std::path::Path::new("/store/addons").join(id)
        })
        .unwrap();
        assert_eq!(
            placed.index.to_json(),
            r#"{
  "version": 1,
  "profile": "Tails what-if",
  "order": [
    "swofty.core",
    "z.code",
    "a.data",
    "m.old"
  ],
  "data": {
    "a.data": [
      "addons/a.data/registry/layers.json",
      "addons/a.data/registry/sounds.json"
    ]
  },
  "registry": {
    "z.code": "addons/z.code/registry.json",
    "a.data": "addons/a.data/registry.json"
  },
  "addons": {
    "z.code": {
      "name": "Name z.code",
      "version": "1.2.0",
      "code": true
    },
    "a.data": {
      "name": "Name a.data",
      "version": "1.2.0",
      "code": false
    }
  }
}
"#
        );
        assert_eq!(
            placed.files.keys().collect::<Vec<_>>(),
            [
                "swofty/addons/a.data/registry.json",
                "swofty/addons/a.data/registry/layers.json",
                "swofty/addons/a.data/registry/sounds.json",
                "swofty/addons/z.code/registry.json",
            ]
        );
        assert_eq!(
            placed.files["swofty/addons/a.data/registry/sounds.json"],
            std::path::Path::new("/store/addons/a.data/registry/sounds.json")
        );
    }

    #[test]
    fn places_the_files_records_name_and_counts_them_in_the_stamp() {
        let root = std::env::temp_dir().join(format!("swofty-index-files-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let put = |rel: &str, body: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        };
        put(
            "mod.esp/registry/sounds.json",
            r#"{ "engine_sound": { "v10_screamer": { "bundle": "sounds/v10_screamer.bdl" } } }"#,
        );
        put("mod.esp/sounds/v10_screamer.bdl", "bundle one");
        put(
            "t.code/registry.lock.json",
            r#"{ "provides": {}, "needs": [], "files": ["data/years.json", "../x"] }"#,
        );
        put("t.code/data/years.json", "{}");
        put("m.old/data/x.bin", "old");
        let ms: BTreeMap<String, AddonManifest> = [("mod.esp", false), ("t.code", true), ("m.old", false)]
            .into_iter()
            .map(|(id, n)| (id.to_owned(), manifest(id, n)))
            .collect();
        let std: BTreeMap<String, Std> = ms
            .iter()
            .map(|(id, m)| (id.clone(), Std::read(&root.join(id), m)))
            .collect();
        assert_eq!(std["t.code"].files.missing, ["../x"]);
        let order: Vec<String> = ["mod.esp", "t.code", "m.old"].map(String::from).to_vec();
        let placed = Index::plan("p", &order, &ms, &std, |id| root.join(id)).unwrap();
        assert_eq!(
            placed.files.keys().collect::<Vec<_>>(),
            [
                "swofty/addons/mod.esp/registry/sounds.json",
                "swofty/addons/mod.esp/sounds/v10_screamer.bdl",
                "swofty/addons/t.code/data/years.json",
            ]
        );
        assert_eq!(
            placed
                .index
                .addons
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            ["mod.esp", "t.code"]
        );
        assert!(!placed.index.to_json().contains("v10_screamer.bdl"));
        let before = Index::stamp(&placed).unwrap();
        assert_eq!(before, Index::stamp(&placed).unwrap());
        // A build hook that writes the same bytes again leaves the stamp as it was.
        let bundle = root.join("mod.esp/sounds/v10_screamer.bdl");
        let bytes = std::fs::read(&bundle).unwrap();
        std::fs::remove_file(&bundle).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&bundle, &bytes).unwrap();
        assert_eq!(before, Index::stamp(&placed).unwrap());
        let mut flipped = bytes.clone();
        flipped[0] ^= 1;
        std::fs::write(&bundle, &flipped).unwrap();
        assert_ne!(before, Index::stamp(&placed).unwrap());
        put("mod.esp/sounds/v10_screamer.bdl", "a longer second bundle");
        assert_ne!(before, Index::stamp(&placed).unwrap());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_profile_without_std_files_gets_no_index() {
        let order: Vec<String> = vec!["swofty.core".into(), "m.old".into()];
        let ms: BTreeMap<String, AddonManifest> = ["swofty.core", "m.old"]
            .map(|id| (id.to_owned(), manifest(id, false)))
            .into_iter()
            .collect();
        let std: BTreeMap<String, Std> = ms.iter().map(|(id, m)| (id.clone(), Std::bare(m))).collect();
        assert!(
            Index::plan("default", &order, &ms, &std, |id| std::path::Path::new("/s")
                .join(id))
            .is_none()
        );
    }

    #[test]
    fn matches_its_schema_file() {
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../sdk/std/index.schema.json")).unwrap();
        let required: Vec<&str> = schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(required, ["version", "profile", "order", "data"]);
        let props = schema["properties"].as_object().unwrap();
        for key in ["version", "profile", "order", "data", "registry", "addons"] {
            assert!(props.contains_key(key), "{key}");
        }
        assert_eq!(schema["properties"]["version"]["const"], VERSION);
    }
}
