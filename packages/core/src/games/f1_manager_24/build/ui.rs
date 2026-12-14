//! The files the generated pak holds under `/Game/UIGameface/`: the in-game core under `swofty/`, then every
//! addon's `ui/` files in load order. An addon's own files live in `swofty/addons/<id>/`; a file anywhere else
//! outside `swofty/` overrides the game's own, and when two addons override one file it is a conflict of the
//! `ui.file` registry: the player's pick wins, else the later addon.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::addons::{Kind, OnAddon};
use super::records::{Picks, Resolved};
use crate::games::{Conflict, Won};
use serde_json::Value;

/// Where the generated pak's UI files go below its mount point.
pub const UI_ROOT: &str = "F1Manager24/Content/UIGameface";
/// The core's folder under the UI root, where nothing but the core and the addons' own folders goes.
pub const CORE: &str = "swofty";

/// Who put a file in the UI tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    Core,
    Build,
    Addon(String),
}

/// Where a file's bytes come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Src {
    Path(PathBuf),
    Bytes(Vec<u8>),
}

impl Src {
    pub fn read(&self) -> crate::Result<Vec<u8>> {
        match self {
            Self::Path(p) => std::fs::read(p).map_err(crate::io_err(p)),
            Self::Bytes(b) => Ok(b.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiFile {
    pub owner: Owner,
    pub src: Src,
}

/// The registry a file two addons put over the same game file is a conflict in; the target is its path.
pub const UI_FILE: &str = "ui.file";

/// The UI tree of one build, by path below `/Game/UIGameface/`.
#[derive(Debug, Clone, Default)]
pub struct Tree {
    pub files: BTreeMap<String, UiFile>,
    pub conflicts: Vec<Conflict>,
    pub warnings: Vec<String>,
}

/// Every file under `dir`, as `/`-separated paths below it, skipping hidden files and folders.
pub fn files_under(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((at, rel)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = e.path();
            let child = match rel.is_empty() {
                true => name,
                false => format!("{rel}/{name}"),
            };
            if path.is_dir() {
                stack.push((path, child));
            } else if path.is_file() {
                out.push((child, path));
            }
        }
    }
    out.sort();
    out
}

/// Whether a core file goes in the game under `swofty/`: everything but its docs, its loader, which goes over the
/// game's own, and the registries' schemas, which only the build reads.
fn ships(rel: &str) -> bool {
    !rel.to_ascii_lowercase().ends_with(".md") && !rel.starts_with("hook/") && !rel.starts_with("schemas/")
}

impl Tree {
    /// The core's files from `core_dir`, under `swofty/`, and its loader over the game's `RequireConfig.js`.
    pub fn core(&mut self, core_dir: &Path) {
        for (rel, src) in files_under(core_dir).into_iter().filter(|(r, _)| ships(r)) {
            self.files.insert(
                format!("{CORE}/{rel}"),
                UiFile {
                    owner: Owner::Core,
                    src: Src::Path(src),
                },
            );
        }
        let hook = crate::games::core_dir::under(core_dir, super::hook::SOURCE);
        match hook.is_file() {
            true => {
                self.files.insert(
                    super::hook::TARGET.to_owned(),
                    UiFile {
                        owner: Owner::Core,
                        src: Src::Path(hook),
                    },
                );
            }
            false => self.warnings.push(format!(
                "the core has no {}, so the game won't load it",
                super::hook::SOURCE
            )),
        }
    }

    /// The `ui/` files of each addon, in load order; of two addons' files over one game file, the one `picks`
    /// gives it to, else the later one.
    pub fn addons(&mut self, on: &[OnAddon], picks: &Picks) {
        let mut overrides: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();
        for addon in on.iter().filter(|a| a.carries(Kind::Ui)) {
            let own = format!("{CORE}/addons/{}/", addon.id);
            for (rel, src) in files_under(&addon.dir.join("ui")) {
                if rel == super::hook::TARGET && self.files.contains_key(&rel) {
                    self.warnings.push(format!(
                        "{}: ui/{rel} is left out: the core loads through that file",
                        addon.id
                    ));
                    continue;
                }
                if rel.starts_with(&format!("{CORE}/")) && !rel.starts_with(&own) {
                    self.warnings.push(format!(
                        "{}: ui/{rel} is left out: an addon's files under swofty/ go in {own}",
                        addon.id
                    ));
                    continue;
                }
                if !rel.starts_with(&own) {
                    overrides.entry(rel).or_default().push((addon.id.clone(), src));
                    continue;
                }
                self.files.insert(
                    rel,
                    UiFile {
                        owner: Owner::Addon(addon.id.clone()),
                        src: Src::Path(src),
                    },
                );
            }
        }
        for (rel, mut claims) in overrides {
            let (winner, by) = match claims.len() {
                1 => (0, Won::LoadOrder),
                _ => {
                    let order: Vec<(&str, i64, usize)> = claims
                        .iter()
                        .enumerate()
                        .map(|(i, (id, _))| (id.as_str(), 0, i))
                        .collect();
                    super::records::settle(&order, &format!("{UI_FILE}/{rel}"), picks)
                }
            };
            if claims.len() > 1 {
                self.conflicts.push(Conflict {
                    registry: UI_FILE.to_owned(),
                    target: rel.clone(),
                    addons: claims.iter().map(|(id, _)| id.clone()).collect(),
                    winner: claims[winner].0.clone(),
                    by,
                });
            }
            let (id, src) = claims.swap_remove(winner);
            self.files.insert(
                rel,
                UiFile {
                    owner: Owner::Addon(id),
                    src: Src::Path(src),
                },
            );
        }
    }

    /// Puts the build's own `bytes` at `rel`, over whatever was there.
    /// The path under `/Game/UIGameface/` of the addon's file `rel`, which the runtime reads as
    /// `swofty/addons/<id>/<rel>`: the file the addon's `ui/` folder put there, else the file beside its
    /// `swofty.json`, copied in. `None` when neither exists.
    pub fn addon_file(&mut self, addon: &OnAddon, rel: &str) -> Option<String> {
        let rel = rel.replace('\\', "/");
        let rel = rel.trim_start_matches('/').trim_start_matches("./");
        let path = format!("{CORE}/addons/{}/{rel}", addon.id);
        if !self.files.contains_key(&path) && crate::games::store::inside(rel) {
            let from = rel.split('/').fold(addon.dir.clone(), |p, part| p.join(part));
            if let Ok(bytes) = std::fs::read(from) {
                self.put(&path, bytes);
            }
        }
        self.files.contains_key(&path).then_some(path)
    }

    /// Packs the files the runtime records name (`image` and `menu.entry` icons, `font` files) the way
    /// [`Tree::addon_file`] does, with a warning for one that is nowhere.
    pub fn record_files(&mut self, on: &[OnAddon], resolved: &Resolved, warnings: &mut Vec<String>) {
        for (registry, fields) in [
            ("image", &["file"][..]),
            ("font", &["file"]),
            ("menu.entry", &["icon"]),
        ] {
            for r in resolved.of(registry) {
                let Some(addon) = on.iter().find(|a| a.id == r.addon) else {
                    continue;
                };
                let mut names: Vec<&str> = fields
                    .iter()
                    .filter_map(|f| r.data.get(*f).and_then(Value::as_str))
                    .collect();
                if registry == "font" {
                    names.extend(
                        r.data
                            .get("files")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(|f| f.get("file").and_then(Value::as_str)),
                    );
                }
                for rel in names {
                    let outside = rel.starts_with(&format!("{CORE}/")) || rel.contains("..") || {
                        let scheme = rel.split_once(':').map(|(s, _)| s);
                        scheme.is_some_and(|s| {
                            !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
                        })
                    };
                    if outside {
                        continue;
                    }
                    if self.addon_file(addon, rel).is_none() {
                        warnings.push(format!(
                            "{}: {}: {registry} {}: {rel} is not a file in the addon's folder or its ui/swofty/addons/{}/ folder",
                            r.addon, r.file, r.key, addon.id
                        ));
                    }
                }
            }
        }
    }

    pub fn put(&mut self, rel: &str, bytes: Vec<u8>) {
        self.files.insert(
            rel.to_owned(),
            UiFile {
                owner: Owner::Build,
                src: Src::Bytes(bytes),
            },
        );
    }

    /// How many files replace the game's own: every file outside `swofty/`.
    pub fn overrides(&self) -> usize {
        self.files
            .keys()
            .filter(|k| !k.starts_with(&format!("{CORE}/")))
            .count()
    }
}
