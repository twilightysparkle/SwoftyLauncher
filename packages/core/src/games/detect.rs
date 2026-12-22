//! Finding a game's install folders: by its store ids and exe, or through a game's own detection.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use swofty_addon::game::{GameId, GameInfo, StoreId};

use crate::game_folder::copies::same_dir;
use crate::platform::steam;
use crate::session::Config;

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub game: GameId,
    pub dir: PathBuf,
    pub store: Option<StoreId>,
    pub build_id: Option<u64>,
}

/// The copy Play uses among `found`: the one the player picked while it is still there, else the first. A pick saved
/// as the game's nested folder is the copy around it ([`game_root`]).
pub fn play_copy<'a>(info: &GameInfo, found: &'a [Found], picked: Option<&Path>) -> Option<&'a Found> {
    picked
        .map(|p| game_root(info, p))
        .and_then(|p| found.iter().find(|f| same_dir(&f.dir, &p)))
        .or_else(|| found.first())
}

/// Where detection looks: the launcher's config (for folders the player added), the Steam roots and the
/// folders of Epic Games Launcher manifests.
pub struct Probe<'a> {
    pub config: &'a Config,
    pub steam_roots: Vec<PathBuf>,
    pub epic_manifests: Vec<PathBuf>,
    pub legendary_installs: Vec<PathBuf>,
}

impl<'a> Probe<'a> {
    pub fn here(config: &'a Config) -> Self {
        Self {
            config,
            steam_roots: steam::steam_roots(),
            epic_manifests: epic_manifest_dirs(),
            legendary_installs: super::heroic::installed_files(),
        }
    }
}

pub trait Detect: Sync {
    fn find(&self, info: &'static GameInfo, probe: &Probe<'_>) -> Vec<Found>;
}

/// A game found by its store ids, with one of its exes in the folder.
pub struct ByStores;

impl Detect for ByStores {
    fn find(&self, info: &'static GameInfo, probe: &Probe<'_>) -> Vec<Found> {
        let mut out: Vec<Found> = Vec::new();
        let has_exe = |dir: &Path| info.exes.iter().any(|e| dir.join(e).is_file());
        let mut folders: Vec<PathBuf> = probe
            .config
            .game_folders
            .get(info.id)
            .into_iter()
            .flatten()
            .map(|d| game_root(info, d))
            .collect();
        folders.retain(|d| holds_exe(info, d));
        for store in info.stores {
            match *store {
                StoreId::Steam { app_id } => {
                    for root in &probe.steam_roots {
                        if let Some(g) = steam::find_app_in(root, app_id)
                            && has_exe(&g.dir)
                        {
                            push(&mut out, info.game, g.dir, Some(*store), g.build_id);
                        }
                    }
                }
                StoreId::Epic { exe } => {
                    for dir in epic_installs(&probe.epic_manifests, exe) {
                        push(&mut out, info.game, dir, Some(*store), None);
                    }
                    for app in super::heroic::apps(&probe.legendary_installs, exe) {
                        push(&mut out, info.game, app.dir, Some(*store), None);
                    }
                }
                StoreId::EaApp { .. } => {}
            }
        }
        for dir in folders {
            push(&mut out, info.game, dir, None, None);
        }
        out
    }
}

/// Where a game's exe can be under an install folder: at its root, or in the game's `Binaries/Win64`, bare or in the
/// folder named for the game.
const EXE_PLACES: [&str; 3] = ["", "Binaries/Win64", "F1Manager24/Binaries/Win64"];

/// F1 Manager 2024's folder for its own files inside the install folder.
const NESTED_GAME_FOLDER: &str = "F1Manager24";

/// Whether `dir` has the shape of that nested folder: named for the game, with the game's paks right below it.
fn is_nested_game_folder(dir: &Path) -> bool {
    dir.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(NESTED_GAME_FOLDER))
        && dir.join("Content/Paks").is_dir()
}

/// The install folder for a folder the player picked: when `dir` is the game's own nested folder (no exe at its root,
/// and either the folder around it holds the launcher exe at its root or `dir` holds the game's `Content/Paks`), that
/// folder around it, since an addon build reads the game's files as `<install folder>/<game folder>/...`.
pub fn game_root(info: &GameInfo, dir: &Path) -> PathBuf {
    let at_root = |d: &Path| info.exes.iter().any(|e| d.join(e).is_file());
    match dir.parent() {
        Some(parent) if !at_root(dir) && (at_root(parent) || is_nested_game_folder(dir)) => {
            parent.to_path_buf()
        }
        _ => dir.to_path_buf(),
    }
}

/// Whether `dir` holds one of the game's exes at its root or under `Binaries/Win64`.
pub fn holds_exe(info: &GameInfo, dir: &Path) -> bool {
    info.exes.iter().any(|e| holds_named(dir, e))
}

fn holds_named(dir: &Path, exe: &str) -> bool {
    EXE_PLACES.iter().any(|p| dir.join(p).join(exe).is_file())
}

/// Adds `dir` to the folders of `info`'s game the player added by hand and makes it the copy Play uses, when it holds
/// the game's exe; the error names the file expected.
pub fn add_folder(config: &mut Config, info: &GameInfo, dir: &Path) -> Result<(), String> {
    let root = game_root(info, dir);
    let dir = root.as_path();
    if !holds_exe(info, dir) {
        return Err(format!(
            "{} is not in {}",
            info.exes.first().copied().unwrap_or("the game's exe"),
            dir.display()
        ));
    }
    let list = config.game_folders.entry(info.id.to_owned()).or_default();
    if !list.iter().any(|d| same_dir(d, dir)) {
        list.push(dir.to_path_buf());
    }
    config.game_copies.insert(info.id.to_owned(), dir.to_path_buf());
    Ok(())
}

fn push(out: &mut Vec<Found>, game: GameId, dir: PathBuf, store: Option<StoreId>, build_id: Option<u64>) {
    if !out.iter().any(|f| same_dir(&f.dir, &dir)) {
        out.push(Found {
            game,
            dir,
            store,
            build_id,
        });
    }
}

fn epic_manifest_dirs() -> Vec<PathBuf> {
    if !cfg!(windows) || steam::isolated_root().is_some() {
        return Vec::new();
    }
    let mut dirs = Vec::new();
    if let Some(p) = std::env::var_os("ProgramData") {
        dirs.push(PathBuf::from(p).join(r"Epic\EpicGamesLauncher\Data\Manifests"));
    }
    if let Some(p) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(p).join("com.epicgames.eglv2"));
    }
    dirs
}

/// A game the Epic Games Launcher installed: its folder and the three ids its launch URI names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicApp {
    pub dir: PathBuf,
    pub namespace: String,
    pub item: String,
    pub app: String,
}

impl EpicApp {
    /// The Epic Games Launcher URI that starts the game, with the launcher signing it in: `None` when the manifest
    /// lacked an id.
    pub fn launch_uri(&self) -> Option<String> {
        let ids = [&self.namespace, &self.item, &self.app];
        ids.iter()
            .all(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_alphanumeric()))
            .then(|| {
                format!(
                    "com.epicgames.launcher://apps/{}%3A{}%3A{}?action=launch&silent=true",
                    self.namespace, self.item, self.app
                )
            })
    }
}

/// The install folders of the Epic Games Launcher manifests (`*.item`) in `dirs` whose launch exe is
/// `exe` and is in the folder.
pub fn epic_installs(dirs: &[PathBuf], exe: &str) -> Vec<PathBuf> {
    epic_apps(dirs, exe).into_iter().map(|a| a.dir).collect()
}

/// The games of the manifests in `dirs` (classic `*.item` files or EGL v2 `installations.jsonl`) whose launch exe
/// is `exe` and is in the folder, with their ids.
pub fn epic_apps(dirs: &[PathBuf], exe: &str) -> Vec<EpicApp> {
    let mut out: Vec<EpicApp> = Vec::new();
    let mut push_unique = |app: EpicApp| {
        if !out.iter().any(|o| same_dir(&o.dir, &app.dir)) {
            out.push(app);
        }
    };
    for dir in dirs {
        if dir.is_file() {
            for app in eglv2_installations(dir, exe) {
                push_unique(app);
            }
            continue;
        }
        let mut items: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("item")))
            .collect();
        items.sort();
        for app in items.iter().filter_map(|i| epic_item(i, exe)) {
            push_unique(app);
        }
        let jsonl = dir.join("installations.jsonl");
        if jsonl.is_file() {
            for app in eglv2_installations(&jsonl, exe) {
                push_unique(app);
            }
        }
    }
    out
}

/// The Epic game in `game_dir` among the manifests in `dirs`.
pub fn epic_app_in(dirs: &[PathBuf], exe: &str, game_dir: &Path) -> Option<EpicApp> {
    epic_apps(dirs, exe)
        .into_iter()
        .find(|a| same_dir(&a.dir, game_dir))
}

/// Where the Epic Games Launcher keeps its manifests on this computer.
pub fn epic_dirs() -> Vec<PathBuf> {
    epic_manifest_dirs()
}

fn epic_app_if_matches(
    dir: PathBuf,
    launch_executable: &str,
    namespace: String,
    item: String,
    app: String,
    exe: &str,
) -> Option<EpicApp> {
    let launch = PathBuf::from(launch_executable.replace('\\', "/"));
    let named = launch
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(exe));
    let launched = named && dir.join(&launch).is_file();
    (launched || holds_named(&dir, exe)).then_some(EpicApp {
        dir,
        namespace,
        item,
        app,
    })
}

fn epic_item(path: &Path, exe: &str) -> Option<EpicApp> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Item {
        install_location: PathBuf,
        launch_executable: String,
        #[serde(default)]
        catalog_namespace: String,
        #[serde(default)]
        catalog_item_id: String,
        #[serde(default)]
        app_name: String,
    }
    let item: Item = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    epic_app_if_matches(
        item.install_location,
        &item.launch_executable,
        item.catalog_namespace,
        item.catalog_item_id,
        item.app_name,
        exe,
    )
}

fn eglv2_installations(path: &Path, exe: &str) -> Vec<EpicApp> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Entry {
        #[serde(default)]
        installation_id: String,
        #[serde(default)]
        complete: Option<bool>,
        #[serde(default)]
        uninstalled: Option<bool>,
        #[serde(default)]
        dir: Option<PathBuf>,
        #[serde(default)]
        launch_executable: String,
        #[serde(default)]
        namespace: String,
        #[serde(default)]
        item_id: String,
        #[serde(default)]
        artifact_id: String,
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut latest: Vec<(String, Entry)> = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<Entry>(line) else {
            continue;
        };
        if entry.dir.is_none() && entry.installation_id.is_empty() {
            continue;
        }
        let key = if entry.installation_id.is_empty() {
            format!("line:{idx}")
        } else {
            entry.installation_id.clone()
        };
        if let Some(pos) = latest.iter().position(|(k, _)| k == &key) {
            latest[pos].1 = entry;
        } else {
            latest.push((key, entry));
        }
    }
    latest
        .into_iter()
        .filter_map(|(_, entry)| {
            if entry.complete == Some(false) || entry.uninstalled == Some(true) {
                return None;
            }
            let dir = entry.dir?;
            epic_app_if_matches(
                dir,
                &entry.launch_executable,
                entry.namespace,
                entry.item_id,
                entry.artifact_id,
                exe,
            )
        })
        .collect()
}
