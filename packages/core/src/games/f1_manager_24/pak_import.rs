//! Pak mods that come without a `swofty.json`: a `.pak`, `.utoc` and `.ucas` set dropped loose, in a folder or in a
//! zip or rar. Each is checked, then made into a local `pak` addon, `local.<name>`, with its sets in `paks/` and an
//! `import.json` that says what was found, so it is placed, ordered, turned off and removed like any pak addon.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use swofty_formats::unreal::Compression;
use swofty_formats::unreal::iostore::Container;
use swofty_formats::unreal::pak::PakReader;

use super::build::paks::EXTENSIONS;
use super::track_pack;
use crate::games::NotReady;
use crate::games::store::valid_id;
use crate::manifest::MANIFEST_FILE;
use crate::{Error, Result, io_err};

/// The report an import writes into the addon's folder.
pub const REPORT_FILE: &str = "import.json";

/// The prefix of an imported addon's id.
pub const ID_PREFIX: &str = "local.";

/// How many folders down an archive or folder may hold a set.
const DEPTH: usize = 6;

/// How many folders down the other files' names are still read, to tell a script mod by them: one that mirrors the
/// game's folder puts them under `<name>/F1Manager24/Binaries/Win64/ue4ss/Mods/<mod>/Scripts`.
const NAME_DEPTH: usize = 12;

/// The game's own folders a mounted file has to be under for the game to find it.
const ROOTS: [&str; 2] = ["f1manager24/", "engine/"];

/// The UI modules of the community F1 Manager 2024 multiplayer mod, which can't run beside Swofty multiplayer.
const COMMUNITY_MULTIPLAYER: &str = "project/mods/multiplayer/";

/// The three files of one set, as found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Set {
    pub stem: String,
    pub pak: Option<PathBuf>,
    pub utoc: Option<PathBuf>,
    pub ucas: Option<PathBuf>,
    /// It was in a `LogicMods` folder.
    pub logic_mods: bool,
}

impl Set {
    fn slot(&mut self, ext: &str) -> &mut Option<PathBuf> {
        match ext {
            "pak" => &mut self.pak,
            "utoc" => &mut self.utoc,
            _ => &mut self.ucas,
        }
    }

    fn files(&self) -> impl Iterator<Item = (&'static str, &PathBuf)> {
        [("pak", &self.pak), ("utoc", &self.utoc), ("ucas", &self.ucas)]
            .into_iter()
            .filter_map(|(ext, p)| p.as_ref().map(|p| (ext, p)))
    }
}

/// What a set that can be mounted holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetInfo {
    /// The game files it replaces or adds, from the container's directory index and the pak's index.
    pub files: Vec<String>,
    /// The part of `files` that came from the `.pak`, not the container.
    pub pak_files: Vec<String>,
    pub iostore: bool,
    pub container_id: Option<u64>,
    /// It has no `.pak` beside its container, which the engine mounts it through, so an empty one is made.
    pub stub: bool,
    pub warnings: Vec<String>,
}

fn extension(path: &Path) -> Option<&'static str> {
    if path
        .file_name()
        .is_some_and(|n| crate::games::is_apple_double(&n.to_string_lossy()))
    {
        return None;
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    EXTENSIONS.iter().find(|e| **e == ext).copied()
}

/// A single file of a set: `.pak`, `.utoc` or `.ucas`.
pub fn is_loose(path: &Path) -> bool {
    extension(path).is_some()
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The sets the files hold: those in one folder with one name, in any case, together.
pub fn sets_in(files: &[PathBuf]) -> Vec<Set> {
    let mut by: BTreeMap<(PathBuf, String), Set> = BTreeMap::new();
    for path in files {
        let Some(ext) = extension(path) else {
            continue;
        };
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let stem = stem_of(path);
        let set = by.entry((dir.clone(), stem.to_ascii_lowercase())).or_default();
        if set.stem.is_empty() {
            set.stem = stem;
        }
        set.logic_mods |= dir
            .components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case("LogicMods"));
        let slot = set.slot(ext);
        if slot.is_none() {
            *slot = Some(path.clone());
        }
    }
    by.into_values().collect()
}

fn refusal_of(what: &str, e: &swofty_formats::Error) -> String {
    let text = e.to_string();
    if text.contains("no AES key") {
        return format!("{what} is encrypted, and the game can't open it without the key its maker used");
    }
    if text.contains("TOC version") {
        return format!(
            "{what} was made for another Unreal Engine than F1 Manager 2024's 5.1 ({})",
            text.rsplit(": ").next().unwrap_or(&text)
        );
    }
    format!("{what} can't be read: {text}")
}

fn under_roots(path: &str) -> bool {
    let lower = path.trim_start_matches("../").to_ascii_lowercase();
    ROOTS.iter().any(|r| lower.starts_with(r))
}

/// A container's file path with the project folder the mod was cooked in (`energyarrows/`, `F1m24/`) as the
/// game's own: the engine finds a package by its name under `Content/`, so the folder above it doesn't matter.
fn game_path(path: &str) -> String {
    match path.split_once("/Content/") {
        Some((root, rest)) if !root.eq_ignore_ascii_case("engine") && !root.contains('/') => {
            format!("F1Manager24/Content/{rest}")
        }
        _ => path.to_owned(),
    }
}

fn compression_known(c: &Compression) -> bool {
    match c {
        Compression::Other(name) => name.eq_ignore_ascii_case("lz4"),
        _ => true,
    }
}

/// Checks `set` the way the game would meet it: the three files belong together, nothing is encrypted, the
/// container is Unreal 5.1's, everything is whole, and the files are where the game looks for them. `Err` is why
/// the game can't use it.
pub fn inspect(set: &Set) -> std::result::Result<SetInfo, String> {
    let name = &set.stem;
    let mut info = SetInfo::default();
    match (&set.utoc, &set.ucas) {
        (Some(_), None) => {
            return Err(format!(
                "{name}.ucas is missing: a set is a .pak, a .utoc and a .ucas together"
            ));
        }
        (None, Some(_)) => {
            return Err(format!(
                "{name}.utoc is missing: a set is a .pak, a .utoc and a .ucas together"
            ));
        }
        (None, None) if set.pak.is_none() => return Err(format!("{name} has no files")),
        _ => {}
    }
    if let Some(utoc) = &set.utoc {
        let what = format!("{name}.utoc");
        let container = Container::open(utoc, None).map_err(|e| refusal_of(&what, &e))?;
        if container
            .compression_methods()
            .iter()
            .any(|c| !compression_known(c))
        {
            return Err(format!(
                "{what} is compressed with a method F1 Manager 2024 doesn't have"
            ));
        }
        if container.data_end() > container.data_len() {
            return Err(format!(
                "{name}.ucas is cut off: {} bytes are there and {what} needs {}",
                container.data_len(),
                container.data_end()
            ));
        }
        if let Err(e) = container.header() {
            return Err(format!(
                "{what} has no container header Unreal 5.1 reads ({e}): it was cooked with another engine version"
            ));
        }
        if container.files().is_empty() {
            info.warnings.push(format!(
                "{what} has no directory index, so its files can't be listed or checked for conflicts"
            ));
        }
        info.files = container.files().iter().map(|f| game_path(&f.path)).collect();
        info.iostore = true;
        info.container_id = Some(container.container_id);
    }
    match &set.pak {
        Some(pak) => {
            let what = format!("{name}.pak");
            let reader = PakReader::open(pak, None).map_err(|e| refusal_of(&what, &e))?;
            if reader.encrypted_index || reader.entries().iter().any(|e| e.encrypted) {
                return Err(format!(
                    "{what} is encrypted, and the game can't open it without the key its maker used"
                ));
            }
            if reader
                .entries()
                .iter()
                .any(|e| e.compression.as_ref().is_some_and(|c| !compression_known(c)))
            {
                return Err(format!(
                    "{what} is compressed with a method F1 Manager 2024 doesn't have"
                ));
            }
            if !reader.entries().is_empty() && !reader.mount.starts_with("../../../") {
                info.warnings.push(format!(
                    "{what} mounts at {:?}, not ../../../ like the game's own; its files may not be found",
                    reader.mount
                ));
            }
            if !info.iostore
                && reader.entries().iter().any(|e| {
                    matches!(
                        e.path.rsplit('.').next(),
                        Some("uasset" | "uexp" | "umap" | "ubulk")
                    )
                })
            {
                info.warnings.push(format!(
                    "{what} holds Unreal packages in a plain pak, which F1 Manager 2024 loads from IoStore containers only; the game likely ignores them"
                ));
            }
            info.pak_files = reader.entries().iter().map(|e| e.path.clone()).collect();
            info.files.extend(info.pak_files.iter().cloned());
        }
        None => info.stub = true,
    }
    if info.files.is_empty() && info.iostore {
        info.warnings
            .push(format!("{name} lists no files, so what it changes is not known"));
    }
    if !info.iostore && !info.files.is_empty() {
        let outside = info.files.iter().filter(|f| !under_roots(f)).count();
        if outside == info.files.len() {
            return Err(format!(
                "none of {name}'s {} file(s) is under F1Manager24/ or Engine/ (it starts {:?}), so the game never finds them: it was packed for another project or with the wrong mount point",
                info.files.len(),
                info.files[0]
            ));
        }
        if outside > 0 {
            info.warnings.push(format!(
                "{outside} of {name}'s files are not under F1Manager24/ or Engine/ and are never found by the game"
            ));
        }
    }
    if info
        .files
        .iter()
        .any(|f| f.to_ascii_lowercase().contains(COMMUNITY_MULTIPLAYER))
    {
        info.warnings.push(format!(
            "{name} has the community F1 Manager 2024 multiplayer mod's screens; they run beside Swofty multiplayer badly: turn this one off to use Swofty rooms"
        ));
    }
    if set.logic_mods {
        info.warnings.push(format!(
            "{name} was in a LogicMods folder: those are Blueprint mods that a script loader (UE4SS) starts, which the launcher doesn't have; the game only mounts the files"
        ));
    }
    Ok(info)
}

const SCRIPT_NAMES: [&str; 5] = [
    "ue4ss.dll",
    "dwmapi.dll",
    "ue4ss-settings.ini",
    "mods.txt",
    "xinput1_3.dll",
];

fn script_mod(others: &[String]) -> bool {
    others.iter().any(|n| {
        let lower = n.to_ascii_lowercase();
        let file = lower.rsplit(['/', '\\']).next().unwrap_or(&lower);
        SCRIPT_NAMES.contains(&file)
            || file.ends_with(".lua")
            || lower.contains("ue4ss/")
            || file == "setup.exe"
            || file == "install.ps1"
    })
}

/// Whether the file is a readme a pack's maker wrote for the player.
fn is_readme(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    name.starts_with("readme") && (name.ends_with(".txt") || name.ends_with(".md"))
}

fn collect(
    dir: &Path,
    depth: usize,
    files: &mut Vec<PathBuf>,
    others: &mut Vec<String>,
    texts: &mut Vec<PathBuf>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("ue4ss")) {
                others.push("ue4ss/".into());
            }
            if depth < NAME_DEPTH {
                collect(&path, depth + 1, files, others, texts);
            }
        } else if is_loose(&path) {
            if depth <= DEPTH {
                files.push(path);
            }
        } else {
            if is_readme(&path) {
                texts.push(path.clone());
            }
            others.push(
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );
        }
    }
}

/// The files of the sets `source` names: a loose file brings the files of its set beside it.
fn gather(sources: &[PathBuf]) -> (Vec<PathBuf>, Vec<String>, Vec<PathBuf>) {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut others = Vec::new();
    let mut texts = Vec::new();
    for source in sources {
        if source.is_dir() {
            collect(source, 0, &mut files, &mut others, &mut texts);
            continue;
        }
        let (Some(dir), true) = (source.parent(), is_loose(source)) else {
            continue;
        };
        let stem = stem_of(source).to_ascii_lowercase();
        let mut beside: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_loose(p) && stem_of(p).to_ascii_lowercase() == stem)
            .collect();
        beside.sort();
        files.extend(beside);
    }
    files.sort();
    files.dedup();
    (files, others, texts)
}

/// `!Red Bull 2027 Concept by Proto_P` as the Library names it: `Red Bull 2027 Concept by Proto`.
pub fn display_name(label: &str) -> String {
    let mut text = label.trim().to_owned();
    for tail in ["_P", "_p"] {
        if let Some(rest) = text.strip_suffix(tail) {
            text = rest.to_owned();
        }
    }
    let spaced: String = text.chars().map(|c| if c == '_' { ' ' } else { c }).collect();
    let words: Vec<&str> = spaced
        .trim_matches(|c: char| !c.is_alphanumeric())
        .split_whitespace()
        .collect();
    match words.is_empty() {
        true => "Imported paks".to_owned(),
        false => words.join(" "),
    }
}

/// The addon id for `label`: `local.` and its words in lower case, joined by `-`.
pub fn id_for(label: &str) -> String {
    let mut slug = String::new();
    for c in display_name(label).chars() {
        match c.is_ascii_alphanumeric() {
            true => slug.push(c.to_ascii_lowercase()),
            false if !slug.ends_with('-') => slug.push('-'),
            false => {}
        }
    }
    let slug = slug.trim_matches('-');
    let slug = &slug[..slug.len().min(48)];
    let slug = slug.trim_end_matches('-');
    format!("{ID_PREFIX}{}", if slug.is_empty() { "paks" } else { slug })
}

fn file_stem_safe(stem: &str) -> String {
    let safe: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = safe.trim_matches(|c| c == '.' || c == '_').to_owned();
    if safe.is_empty() { "set".to_owned() } else { safe }
}

#[derive(Debug, Serialize, Deserialize)]
struct Report {
    source: String,
    sets: Vec<ReportSet>,
    #[serde(default)]
    warnings: Vec<String>,
    /// Game files of the sets that Play leaves out of them: the shared data assets a track pack replaced whole.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    drop: Vec<String>,
    /// The tracks the sets bring, with the ids they were given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tracks: Vec<ReportTrack>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ReportTrack {
    name: String,
    id: u32,
    level: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct ReportSet {
    set: String,
    files: usize,
    iostore: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    container: Option<String>,
}

/// What turns an imported addon into a track addon.
struct Circuits {
    entries: Vec<track_pack::Entry>,
    drop: Vec<String>,
    /// The files the pack's UI pak holds for the pictures, by their path in the pak, with the pak they are in.
    art: Vec<(PathBuf, String, String)>,
}

fn write_addon(
    dir: &Path,
    id: &str,
    label: &str,
    sets: Vec<(Set, SetInfo)>,
    mut warnings: Vec<String>,
    circuits: Option<Circuits>,
) -> Result<()> {
    let paks = dir.join("paks");
    std::fs::create_dir_all(&paks).map_err(io_err(&paks))?;
    let mut used: Vec<String> = Vec::new();
    let mut report = Vec::new();
    for (set, info) in sets {
        let base = file_stem_safe(&set.stem);
        let mut stem = base.clone();
        let mut n = 1;
        while used.iter().any(|u| u.eq_ignore_ascii_case(&stem)) {
            n += 1;
            stem = format!("{base}_{n}");
        }
        used.push(stem.clone());
        for (ext, src) in set.files() {
            let to = paks.join(format!("{stem}.{ext}"));
            std::fs::copy(src, &to).map_err(io_err(&to))?;
        }
        if info.stub {
            let to = paks.join(format!("{stem}.pak"));
            let bytes = swofty_formats::unreal::pak::PakWriter::new(super::build::MOUNT)
                .to_bytes()
                .map_err(Error::from)?;
            std::fs::write(&to, bytes).map_err(io_err(&to))?;
        }
        warnings.extend(info.warnings.iter().cloned());
        report.push(ReportSet {
            set: stem,
            files: info.files.len(),
            iostore: info.iostore,
            container: info.container_id.map(|c| format!("{c:016x}")),
        });
    }
    let files: usize = report.iter().map(|s| s.files).sum();
    let mut manifest = serde_json::json!({
        "schema_version": 1,
        "id": id,
        "name": display_name(label),
        "version": "1.0.0",
        "author": "Imported",
        "description": format!(
            "Imported pak files: {} set(s), {files} game file(s). Placed as they are, in the Library's order.",
            report.len()
        ),
        "kind": ["pak"],
        "compat": { "game": "f1_manager_24" },
    });
    let mut drop = Vec::new();
    let mut tracks = Vec::new();
    if let Some(circuits) = circuits {
        track_pack::write(dir, &circuits.entries, &circuits.art)?;
        manifest["kind"] = serde_json::json!(["track"]);
        manifest["category"] = serde_json::json!("tracks");
        manifest["native"] = serde_json::json!(["track.slots"]);
        manifest["compat"] = serde_json::json!({ "game": "f1_manager_24", "std": "^1" });
        let names: Vec<&str> = circuits.entries.iter().map(|e| e.name.as_str()).collect();
        manifest["name"] = serde_json::json!(names.join(", "));
        manifest["description"] = serde_json::json!(format!(
            "Imported track pack ({}): {} set(s), {files} game file(s). Each circuit has a track id of its own, \
             not the one its maker used; put it in a career with the DB Editor's Calendar.",
            names.join(", "),
            report.len()
        ));
        drop = circuits.drop;
        tracks = circuits
            .entries
            .iter()
            .map(|e| ReportTrack {
                name: e.name.clone(),
                id: e.id,
                level: e.level.package.clone(),
            })
            .collect();
    }
    let path = dir.join(MANIFEST_FILE);
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&manifest).map_err(|e| Error::Other(e.to_string()))?,
    )
    .map_err(io_err(&path))?;
    let note = Report {
        source: label.to_owned(),
        sets: report,
        warnings,
        drop,
        tracks,
    };
    crate::write_json(&dir.join(REPORT_FILE), &note)
}

/// The addons the sets make, each with its name, what its id comes from and its sets: sets in one folder are one
/// addon, named for the archive or folder when it has no other folder with sets, else for their own folder, so an
/// archive of variants to pick one of gives an addon for each. Loose files make an addon for each set.
fn groups_of(sets: Vec<Set>, label: Option<&str>) -> Vec<(String, String, Vec<Set>)> {
    let Some(label) = label else {
        return sets
            .into_iter()
            .map(|s| (s.stem.clone(), s.stem.clone(), vec![s]))
            .collect();
    };
    let mut by_dir: BTreeMap<PathBuf, Vec<Set>> = BTreeMap::new();
    for set in sets {
        let dir = set
            .files()
            .next()
            .and_then(|(_, p)| p.parent())
            .map(Path::to_path_buf)
            .unwrap_or_default();
        by_dir.entry(dir).or_default().push(set);
    }
    if by_dir.len() == 1 {
        let sets = by_dir.into_values().next().unwrap_or_default();
        return vec![(label.to_owned(), label.to_owned(), sets)];
    }
    by_dir
        .into_iter()
        .map(|(dir, sets)| {
            let own = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = if own.is_empty() { label.to_owned() } else { own };
            (name.clone(), format!("{label} {name}"), sets)
        })
        .collect()
}

/// The ids the tracks of this import are given.
struct Ids {
    store: Option<PathBuf>,
    ledger: track_pack::Ledger,
    used: BTreeMap<u32, String>,
    taken: std::collections::BTreeSet<u32>,
}

impl Ids {
    fn new(store: Option<&Path>) -> Self {
        Self {
            store: store.map(Path::to_path_buf),
            ledger: store.map(track_pack::Ledger::load).unwrap_or_default(),
            used: store.map_or_else(BTreeMap::new, |s| {
                let mut used = track_pack::used_ids(&s.join(crate::games::store::ADDONS_DIR));
                for (key, id) in crate::games::f1_manager_24::tracks::ids::Known::at(s).store {
                    let owner = key.split_once('/').map_or(key.as_str(), |k| k.0).to_owned();
                    used.entry(id).or_insert(owner);
                }
                used
            }),
            taken: Default::default(),
        }
    }

    fn give(&mut self, identity: &str, addon: &str) -> Result<u32> {
        let id = track_pack::allocate(&mut self.ledger, identity, addon, &self.used, &self.taken)?;
        self.taken.insert(id);
        Ok(id)
    }

    fn save(&self) -> Result<()> {
        match &self.store {
            Some(store) => {
                std::fs::create_dir_all(store).map_err(io_err(store))?;
                self.ledger.save(store)
            }
            None => Ok(()),
        }
    }
}

/// The files a set's container holds, not its pak.
fn container_files(info: &SetInfo) -> &[String] {
    &info.files[..info.files.len() - info.pak_files.len()]
}

/// Whether the sets hold nothing but the game's shared track data, which a track pack replaces whole and the build
/// writes by itself: a hub, which is of no use alone.
fn hub_only(sets: &[(Set, SetInfo)]) -> bool {
    sets.iter().all(|(set, info)| {
        set.utoc.is_some()
            && !container_files(info).is_empty()
            && container_files(info).iter().all(|f| track_pack::is_shared(f))
    })
}

fn game_file(path: &str) -> String {
    format!(
        "F1Manager24/Content/{}",
        track_pack::content_path(path).unwrap_or(path)
    )
}

/// Makes `good`, the usable sets of one pack, a track addon when they hold a circuit's level: each circuit gets an id
/// of its own, the sets keep their order by the numbers in their names, and what the build writes for every track or
/// the pack needs a loader for is left out. `None` when they hold no circuit, or one that takes a stock track's place
/// (which stays a pak addon, with a note).
fn circuits(
    good: &mut Vec<(Set, SetInfo)>,
    texts: &[PathBuf],
    ids: &mut Ids,
    notes: &mut Vec<String>,
) -> Result<Option<(Circuits, String)>> {
    let all: Vec<String> = good
        .iter()
        .flat_map(|(_, i)| container_files(i).to_vec())
        .collect();
    let levels = track_pack::persistent_levels(&all);
    if levels.is_empty() {
        return Ok(None);
    }
    if let Some((level, key)) = levels
        .iter()
        .find_map(|l| track_pack::stock_folder(&l.folder).map(|k| (l, k)))
    {
        notes.push(format!(
            "{} is the game's own {key} level: this pack takes that track's place for every career, so it is imported as \
             it is and not as a track of its own id (it would have to be moved to a folder of its own first)",
            level.package
        ));
        return Ok(None);
    }
    let known: Vec<(String, String)> = levels
        .iter()
        .map(|l| (track_pack::key_for(&l.folder), track_pack::identity(&l.package)))
        .collect();
    let (levels, parts) = track_pack::main_levels(levels);
    notes.extend(parts.iter().map(|l| {
        format!(
            "{} is a further level of the same circuit: its files stay in, and the circuit is one track",
            l.package
        )
    }));
    let addon = format!("{}track-{}", ID_PREFIX, track_pack::key_for(&levels[0].folder));
    let mut drop = std::collections::BTreeSet::new();
    let mut kept = Vec::new();
    let mut pictures: Option<(String, BTreeMap<&'static str, String>, PathBuf)> = None;
    for (set, mut info) in good.drain(..) {
        if let (Some(pak), Some(found)) = (&set.pak, track_pack::minimap_files(&info.pak_files))
            && pictures.as_ref().is_none_or(|p| found.1.len() > p.1.len())
        {
            pictures = Some((found.0, found.1, pak.clone()));
        }
        let held = container_files(&info).to_vec();
        if set.utoc.is_none() {
            notes.push(format!(
                "{}.pak is a plain pak of UI files, loader text and config for the pack's own track ids: left out, its minimap pictures are kept",
                set.stem
            ));
            continue;
        }
        if held.iter().all(|f| track_pack::is_shared(f)) {
            notes.push(format!(
                "{} holds only the game's shared track data, which the build writes by itself: left out",
                set.stem
            ));
            continue;
        }
        drop.extend(
            held.iter()
                .filter(|f| track_pack::is_shared(f))
                .map(|f| game_file(f)),
        );
        if info
            .pak_files
            .iter()
            .any(|f| !f.to_ascii_lowercase().contains("/img/minimap/"))
        {
            notes.push(format!(
                "{}.pak's UI scripts, config and text are left out: a track of its own id has its names and pictures from the track record",
                set.stem
            ));
        }
        info.stub = true;
        kept.push((set, info));
    }
    kept.sort_by_key(|(set, _)| {
        (
            track_pack::priority(&set.stem).unwrap_or(0),
            set.stem.to_ascii_lowercase(),
        )
    });
    for (n, (set, _)) in kept.iter_mut().enumerate() {
        set.stem = format!("{:03}_{}", n + 1, set.stem);
    }
    *good = kept;
    let text: String = texts
        .iter()
        .filter_map(|t| std::fs::read(t).ok())
        .map(|b| String::from_utf8_lossy(&b[..b.len().min(1 << 16)]).into_owned())
        .collect::<Vec<_>>()
        .join("\n");
    let facts = match levels.len() {
        1 => track_pack::readme_facts(&text),
        _ => track_pack::Facts::default(),
    };
    let single = levels.len() == 1;
    let mut entries = Vec::new();
    let mut art = Vec::new();
    for level in levels {
        // A career keeps the id of the first of the circuit's levels that was given one.
        let identity = known
            .iter()
            .find(|(key, known)| {
                *key == track_pack::key_for(&level.folder) && ids.ledger.tracks.contains_key(known)
            })
            .map_or_else(
                || track_pack::identity(&level.package),
                |(_, known)| known.clone(),
            );
        let id = ids.give(&identity, &addon)?;
        let name = track_pack::track_name(&level.folder);
        let mut minimaps = BTreeMap::new();
        if let Some((from, files, pak)) = &pictures
            && (single || from.eq_ignore_ascii_case(&level.folder.replace(['_', ' '], "")))
        {
            for (field, entry) in files {
                let dest = format!("art/minimap-{}.svg", field.replace('_', "-"));
                minimaps.insert(*field, dest.clone());
                art.push((pak.clone(), entry.clone(), dest));
            }
        }
        entries.push(track_pack::Entry {
            level,
            id,
            name,
            facts: facts.clone(),
            minimaps,
        });
    }
    ids.save()?;
    Ok(Some((
        Circuits {
            entries,
            drop: drop.into_iter().collect(),
            art,
        },
        addon,
    )))
}

/// Makes the addon folders for the sets `sources` hold, in `scratch`: one addon for the folder or archive `label`
/// names, else one for each set of loose files. Sets that can't be used are left out with a note; when none can,
/// the error says why of each. A mod that is only scripts is refused as one. Without the data folder's game folder
/// a circuit is given an id only against the other circuits of this import: see [`adopt_in`].
pub fn adopt(sources: &[PathBuf], label: Option<&str>, scratch: &Path) -> Result<Vec<PathBuf>> {
    adopt_with(None, sources, label, scratch)
}

/// [`adopt`] with the game's folder in the data folder `store`, whose installed addons and ledger of imported
/// tracks decide the ids a circuit may have.
pub fn adopt_in(
    store: &Path,
    sources: &[PathBuf],
    label: Option<&str>,
    scratch: &Path,
) -> Result<Vec<PathBuf>> {
    adopt_with(Some(store), sources, label, scratch)
}

fn adopt_with(
    store: Option<&Path>,
    sources: &[PathBuf],
    label: Option<&str>,
    scratch: &Path,
) -> Result<Vec<PathBuf>> {
    let (files, others, texts) = gather(sources);
    let sets = sets_in(&files);
    if sets.is_empty() {
        return match script_mod(&others) {
            true => Err(Error::Other(format!(
                "{} is a script mod (UE4SS or a Lua mod with its own installer), not pak files. The launcher imports .pak, .utoc and .ucas sets only. Install a mod like this by hand, the way its maker describes",
                label.unwrap_or("it")
            ))),
            false => Ok(Vec::new()),
        };
    }
    let groups = groups_of(sets, label);
    let mut ids = Ids::new(store);
    let mut out: Vec<PathBuf> = Vec::new();
    let mut taken: Vec<String> = Vec::new();
    let mut refused: Vec<String> = Vec::new();
    for (label, from, sets) in groups {
        let mut good = Vec::new();
        let mut notes = Vec::new();
        for set in sets {
            match inspect(&set) {
                Ok(info) => good.push((set, info)),
                Err(why) => {
                    notes.push(format!("{} was left out: {why}", set.stem));
                    refused.push(why);
                }
            }
        }
        if good.is_empty() {
            continue;
        }
        if hub_only(&good) {
            refused.push(format!(
                "{label} holds only the game's shared track data (a hub that gives a pack's tracks their ids), which can't be used alone"
            ));
            continue;
        }
        if !others.is_empty() && script_mod(&others) {
            notes.push(
                "script files that came with it (UE4SS, Lua) were left out; only the pak sets are imported"
                    .into(),
            );
        }
        let circuits = circuits(&mut good, &texts, &mut ids, &mut notes)?;
        let (circuits, mut id) = match circuits {
            Some((c, id)) => (Some(c), id),
            None => (None, id_for(&from)),
        };
        if good.is_empty() {
            continue;
        }
        let base = id.clone();
        let mut n = 1;
        while taken.contains(&id) {
            n += 1;
            id = format!("{base}-{n}");
        }
        if !valid_id(&id) {
            return Err(Error::Other(format!("{label} can't be named as an addon")));
        }
        taken.push(id.clone());
        let dir = scratch.join(&id);
        write_addon(&dir, &id, &label, good, notes, circuits)?;
        out.push(dir);
    }
    match (out.is_empty(), refused.is_empty()) {
        (true, false) => Err(Error::Other(refused.join("; "))),
        _ => Ok(out),
    }
}

/// The game files of the addon in `dir` that Play leaves out of its sets: the shared track data a track pack
/// replaced whole, which the build writes with an entry for every track.
pub fn dropped(dir: &Path) -> Vec<String> {
    crate::read_json::<Report>(&dir.join(REPORT_FILE))
        .map(|r| r.drop)
        .unwrap_or_default()
}

/// What the import of the addon in `dir` said: the files it left out and what to look out for.
pub fn notes(dir: &Path) -> Vec<String> {
    crate::read_json::<Report>(&dir.join(REPORT_FILE))
        .map(|r| r.warnings)
        .unwrap_or_default()
}

/// The sets of an imported addon that can't be used any more, as the Library shows them.
pub fn not_ready(dir: &Path) -> Vec<NotReady> {
    if !dir.join(REPORT_FILE).is_file() {
        return Vec::new();
    }
    let mut files = Vec::new();
    collect(
        &dir.join("paks"),
        DEPTH,
        &mut files,
        &mut Vec::new(),
        &mut Vec::new(),
    );
    sets_in(&files)
        .iter()
        .filter_map(|s| inspect(s).err())
        .map(NotReady::Pak)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use swofty_formats::unreal::iostore::{self, ChunkId, ChunkKind, ContainerWriter};
    use swofty_formats::unreal::pak::PakWriter;

    use super::*;
    use crate::games::f1_manager_24::addons::Store;

    const LIVERY: &str = "F1Manager24/Content/Cars/Team/Textures/T_RedBull_livery.ubulk";
    const WHEEL: &str = "F1Manager24/Content/Cars/Team/Textures/T_RedBull_wheel.ubulk";

    struct Dir(PathBuf);

    impl Dir {
        fn new(tag: &str) -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("swofty-f1m-pakimport-{tag}-{}-{n}", std::process::id()));
            std::fs::remove_dir_all(&dir).ok();
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn sub(&self, name: &str) -> PathBuf {
            let dir = self.0.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    fn make_set(dir: &Path, stem: &str, paths: &[&str]) -> [PathBuf; 3] {
        let mut writer = ContainerWriter::new(stem);
        for (i, path) in paths.iter().enumerate() {
            let data = vec![i as u8 + 1; 200];
            match ChunkKind::for_path(path) {
                Some(ChunkKind::ExportBundleData) => {
                    let name = iostore::package_name(path).unwrap();
                    let id = ChunkId::new(iostore::package_id(&name), 0, ChunkKind::ExportBundleData);
                    writer.add_chunk(id, Some(path), data);
                }
                _ => writer.add_file(path, data).unwrap(),
            }
        }
        writer.write_set(dir, &PakWriter::new("../../../")).unwrap()
    }

    #[test]
    fn an_apple_double_file_is_no_part_of_a_set() {
        let files = [PathBuf::from("m/Livery_P.pak"), PathBuf::from("m/._Livery_P.pak")];
        assert!(!is_loose(&files[1]));
        let stems: Vec<String> = sets_in(&files).into_iter().map(|s| s.stem).collect();
        assert_eq!(stems, ["Livery_P"]);
    }

    fn zip_of(path: &Path, files: &[(&str, Vec<u8>)]) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, bytes) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn names_an_addon_after_the_file_it_came_in() {
        assert_eq!(
            display_name("!Red Bull 2027 Concept by Proto_P"),
            "Red Bull 2027 Concept by Proto"
        );
        assert_eq!(
            id_for("!Red Bull 2027 Concept by Proto_P"),
            "local.red-bull-2027-concept-by-proto"
        );
        assert_eq!(display_name("!bmwperezbyJMLN_P"), "bmwperezbyJMLN");
        assert_eq!(id_for("!bmwperezbyJMLN_P"), "local.bmwperezbyjmln");
        assert_eq!(id_for("__P"), "local.imported-paks");
        assert!(valid_id(&id_for("Ünï côde ... name")));
        assert!(id_for(&"x".repeat(200)).len() <= ID_PREFIX.len() + 48);
    }

    #[test]
    fn groups_files_into_sets_by_folder_and_name_in_any_case() {
        let files: Vec<PathBuf> = [
            "a/Mod_P.pak",
            "a/mod_p.UTOC",
            "a/MOD_P.ucas",
            "b/Mod_P.pak",
            "a/Other.pak",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        let sets = sets_in(&files);
        assert_eq!(sets.len(), 3);
        let a = sets.iter().find(|s| s.utoc.is_some()).unwrap();
        assert!(a.pak.is_some() && a.ucas.is_some());
        assert_eq!(a.stem, "Mod_P");
    }

    #[test]
    fn a_whole_set_is_read_and_its_files_listed() {
        let d = Dir::new("whole");
        let [utoc, ucas, pak] = make_set(&d.0, "!Red Bull_P", &[LIVERY, WHEEL]);
        let set = Set {
            stem: "!Red Bull_P".into(),
            pak: Some(pak),
            utoc: Some(utoc),
            ucas: Some(ucas),
            logic_mods: false,
        };
        let info = inspect(&set).unwrap();
        assert!(info.iostore && !info.stub);
        assert_eq!(info.files.len(), 2);
        assert!(info.files.iter().any(|f| f == LIVERY), "{:?}", info.files);
        assert!(info.container_id.is_some());
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    }

    #[test]
    fn a_container_without_its_pak_gets_an_empty_one() {
        let d = Dir::new("stub");
        let [utoc, ucas, pak] = make_set(&d.0, "Mod_P", &[LIVERY]);
        std::fs::remove_file(pak).unwrap();
        let sets = sets_in(&[utoc, ucas]);
        assert!(inspect(&sets[0]).unwrap().stub);
        let out = d.sub("out");
        let made = adopt(std::slice::from_ref(&d.0), Some("Mod_P"), &out).unwrap();
        assert_eq!(made.len(), 1);
        assert!(made[0].join("paks/Mod_P.pak").is_file());
        assert!(made[0].join("paks/Mod_P.ucas").is_file());
        assert!(not_ready(&made[0]).is_empty(), "{:?}", not_ready(&made[0]));
    }

    #[test]
    fn refuses_what_the_game_cant_load() {
        let d = Dir::new("refuse");
        let set_in = |name: &str| {
            let dir = d.sub(name);
            let [utoc, ucas, pak] = make_set(&dir, "Mod_P", &[LIVERY]);
            Set {
                stem: "Mod_P".into(),
                pak: Some(pak),
                utoc: Some(utoc),
                ucas: Some(ucas),
                logic_mods: false,
            }
        };

        let mut set = set_in("no-ucas");
        std::fs::remove_file(set.ucas.take().unwrap()).unwrap();
        assert!(inspect(&set).unwrap_err().contains("Mod_P.ucas is missing"));

        let mut set = set_in("no-utoc");
        std::fs::remove_file(set.utoc.take().unwrap()).unwrap();
        assert!(inspect(&set).unwrap_err().contains("Mod_P.utoc is missing"));

        let set = set_in("encrypted");
        let mut toc = std::fs::read(set.utoc.as_ref().unwrap()).unwrap();
        toc[80] |= 0x02;
        std::fs::write(set.utoc.as_ref().unwrap(), toc).unwrap();
        assert!(inspect(&set).unwrap_err().contains("encrypted"));

        let set = set_in("newer");
        let mut toc = std::fs::read(set.utoc.as_ref().unwrap()).unwrap();
        toc[16] = 8;
        std::fs::write(set.utoc.as_ref().unwrap(), toc).unwrap();
        let why = inspect(&set).unwrap_err();
        assert!(
            why.contains("another Unreal Engine") && why.contains("5.1"),
            "{why}"
        );

        let set = set_in("cut");
        let ucas = std::fs::OpenOptions::new()
            .write(true)
            .open(set.ucas.as_ref().unwrap())
            .unwrap();
        ucas.set_len(40).unwrap();
        assert!(inspect(&set).unwrap_err().contains("cut off"));

        let set = set_in("junk");
        std::fs::write(set.pak.as_ref().unwrap(), b"not a pak at all").unwrap();
        assert!(inspect(&set).unwrap_err().contains("Mod_P.pak can't be read"));

        let dir = d.sub("wrong-root");
        let [utoc, ucas, pak] = make_set(&dir, "Mod_P", &["Other/Content/T_a.ubulk"]);
        let set = Set {
            stem: "Mod_P".into(),
            pak: Some(pak),
            utoc: Some(utoc),
            ucas: Some(ucas),
            logic_mods: false,
        };
        let info = inspect(&set).unwrap();
        assert_eq!(info.files, ["F1Manager24/Content/T_a.ubulk"]);

        let mut plain = PakWriter::new("../../../");
        plain.add("Other/Content/UIGameface/a.js", vec![1; 4]);
        let path = d.sub("plain").join("Plain_P.pak");
        std::fs::write(&path, plain.to_bytes().unwrap()).unwrap();
        let why = inspect(&sets_in(&[path])[0]).unwrap_err();
        assert!(why.contains("under F1Manager24/ or Engine/"), "{why}");
    }

    #[test]
    fn a_plain_pak_of_packages_and_a_logicmods_folder_and_the_community_multiplayer_are_warned_about() {
        let d = Dir::new("warn");
        let mut pak = PakWriter::new("../../../");
        pak.add("F1Manager24/Content/Cars/Thing.uasset", vec![1; 10]);
        pak.add(
            "F1Manager24/Content/UIGameface/project/mods/Multiplayer/a.js",
            vec![1; 10],
        );
        let logic = d.sub("LogicMods");
        std::fs::write(logic.join("Plain_P.pak"), pak.to_bytes().unwrap()).unwrap();
        let sets = sets_in(&[logic.join("Plain_P.pak")]);
        let info = inspect(&sets[0]).unwrap();
        let text = info.warnings.join("\n");
        assert!(text.contains("plain pak"), "{text}");
        assert!(text.contains("multiplayer mod"), "{text}");
        assert!(text.contains("LogicMods"), "{text}");
    }

    #[test]
    fn dropped_loose_files_become_one_addon_a_set_with_its_files_placed() {
        let d = Dir::new("loose");
        let root = d.sub("data");
        let incoming = d.sub("incoming");
        let [utoc, ucas, pak] = make_set(&incoming, "!bmwperezbyJMLN_P", &[LIVERY, WHEEL]);
        let store = Store::new(&root);
        let installed = store.install_many(&[utoc, ucas, pak]);
        assert_eq!(installed.len(), 1);
        let a = installed.into_iter().next().unwrap().unwrap();
        assert_eq!(a.manifest.id, "local.bmwperezbyjmln");
        assert_eq!(a.manifest.name, "bmwperezbyJMLN");
        assert!(a.enabled);
        assert!(a.dir.join("swofty.json").is_file());
        for ext in EXTENSIONS {
            assert!(
                a.dir.join(format!("paks/bmwperezbyJMLN_P.{ext}")).is_file(),
                "{ext}"
            );
        }
        assert_eq!(store.on().len(), 1);
        assert!(not_ready(&a.dir).is_empty());
        let report: Report = crate::read_json(&a.dir.join(REPORT_FILE)).unwrap();
        assert_eq!(report.sets[0].files, 2);
    }

    #[test]
    fn dropping_only_the_pak_brings_the_files_beside_it() {
        let d = Dir::new("beside");
        let incoming = d.sub("incoming");
        make_set(&incoming, "Solo_P", &[LIVERY]);
        let store = Store::new(&d.sub("data"));
        let one = store.install(&incoming.join("Solo_P.pak"));
        let a = one.into_iter().next().unwrap().unwrap();
        assert!(a.dir.join("paks/Solo_P.ucas").is_file());
    }

    #[test]
    fn a_zip_or_a_folder_of_sets_is_one_addon_named_after_it() {
        let d = Dir::new("archive");
        let src = d.sub("src");
        let [utoc, ucas, pak] = make_set(&src, "!Red Bull 2027 Concept by Proto_P", &[LIVERY]);
        let bytes = |p: &PathBuf| std::fs::read(p).unwrap();
        let name = |ext: &str| format!("!Red Bull 2027 Concept by Proto_P.{ext}");
        let zip = d.0.join("!Red Bull 2027 Concept by Proto_P.zip");
        zip_of(
            &zip,
            &[
                (&name("utoc"), bytes(&utoc)),
                (&name("pak"), bytes(&pak)),
                (&name("ucas"), bytes(&ucas)),
            ],
        );
        let store = Store::new(&d.sub("data"));
        let a = store.install(&zip).into_iter().next().unwrap().unwrap();
        assert_eq!(a.manifest.id, "local.red-bull-2027-concept-by-proto");
        assert_eq!(a.manifest.name, "Red Bull 2027 Concept by Proto");
        let paks = std::fs::read_dir(a.dir.join("paks")).unwrap().count();
        assert_eq!(paks, 3);

        let nested = d.sub("Pack/~mods");
        make_set(&nested, "A_P", &[LIVERY]);
        make_set(&nested, "B_P", &[WHEEL]);
        let b = store
            .install(&d.0.join("Pack"))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(b.manifest.id, "local.pack");
        assert_eq!(std::fs::read_dir(b.dir.join("paks")).unwrap().count(), 6);
        assert_eq!(store.on().len(), 2);
    }

    #[test]
    fn an_archive_of_variants_to_pick_one_of_makes_an_addon_for_each() {
        let d = Dir::new("variants");
        let root = d.sub("Season Update");
        for variant in ["Lite Version", "Realistic Version"] {
            let dir = root.join(variant);
            std::fs::create_dir_all(&dir).unwrap();
            make_set(&dir, "Database_P", &[LIVERY]);
        }
        let store = Store::new(&d.sub("data"));
        let all = store.install(&root);
        let ids: Vec<String> = all
            .iter()
            .map(|a| a.as_ref().unwrap().manifest.id.clone())
            .collect();
        assert_eq!(
            ids,
            [
                "local.season-update-lite-version",
                "local.season-update-realistic-version"
            ]
        );
        assert_eq!(all[0].as_ref().unwrap().manifest.name, "Lite Version");
    }

    #[test]
    fn a_script_mod_is_refused_and_scripts_next_to_paks_are_left_out() {
        let d = Dir::new("scripts");
        let store = Store::new(&d.sub("data"));
        let scripts = d.0.join("Engineer.zip");
        zip_of(
            &scripts,
            &[
                ("Engineer/Setup.exe", vec![1; 8]),
                ("Engineer/main.lua", vec![1; 8]),
                ("Engineer/payload/dwmapi.dll", vec![1; 8]),
            ],
        );
        let why = store
            .install(&scripts)
            .into_iter()
            .next()
            .unwrap()
            .unwrap_err()
            .to_string();
        assert!(why.contains("script mod"), "{why}");

        let src = d.sub("src");
        let [utoc, ucas, pak] = make_set(&src, "Mix_P", &[LIVERY]);
        let mixed = d.0.join("Mix.zip");
        zip_of(
            &mixed,
            &[
                ("Mix_P.utoc", std::fs::read(utoc).unwrap()),
                ("Mix_P.ucas", std::fs::read(ucas).unwrap()),
                ("Mix_P.pak", std::fs::read(pak).unwrap()),
                ("ue4ss/Mods/x/scripts/main.lua", vec![1; 4]),
            ],
        );
        let a = store.install(&mixed).into_iter().next().unwrap().unwrap();
        assert!(
            notes(&a.dir).iter().any(|n| n.contains("script files")),
            "{:?}",
            notes(&a.dir)
        );
    }

    #[test]
    fn a_script_mod_laid_out_like_the_games_folder_is_named_as_one() {
        let d = Dir::new("deep-script");
        let store = Store::new(&d.sub("data"));
        let mods = "DynamicWeather_1.1/F1Manager24/Binaries/Win64/ue4ss/Mods/Weather";
        for (n, file) in ["Scripts/main.lua", "dlls/main.dll"].iter().enumerate() {
            let zip = d.0.join(format!("DynamicWeather_{n}.zip"));
            let entry = format!("{mods}/{file}");
            zip_of(&zip, &[(entry.as_str(), vec![1; 4])]);
            let why = store
                .install(&zip)
                .into_iter()
                .next()
                .unwrap()
                .unwrap_err()
                .to_string();
            assert!(why.contains("is a script mod"), "{why}");
            assert!(why.contains("by hand, the way its maker describes"), "{why}");
        }
    }

    #[test]
    fn an_archive_of_nothing_the_game_takes_says_what_it_looks_for_and_a_7z_says_so() {
        let d = Dir::new("nothing");
        let store = Store::new(&d.sub("data"));
        let zip = d.0.join("readme.zip");
        zip_of(&zip, &[("readme.txt", vec![1; 4])]);
        let why = store
            .install(&zip)
            .into_iter()
            .next()
            .unwrap()
            .unwrap_err()
            .to_string();
        assert!(
            why.contains("has no .pak, .utoc or .ucas files and no swofty.json"),
            "{why}"
        );
        let seven = d.0.join("mod.7z");
        std::fs::write(&seven, b"7z").unwrap();
        let why = store
            .install(&seven)
            .into_iter()
            .next()
            .unwrap()
            .unwrap_err()
            .to_string();
        assert!(why.contains("7z archive"), "{why}");
    }

    #[test]
    fn a_set_that_goes_bad_after_the_import_shows_as_not_ready() {
        let d = Dir::new("bad-later");
        let incoming = d.sub("incoming");
        make_set(&incoming, "Solo_P", &[LIVERY]);
        let store = Store::new(&d.sub("data"));
        let a = store.install(&incoming.join("Solo_P.pak")).remove(0).unwrap();
        std::fs::remove_file(a.dir.join("paks/Solo_P.ucas")).unwrap();
        let why = not_ready(&a.dir);
        assert!(
            matches!(&why[..], [NotReady::Pak(t)] if t.contains("Solo_P.ucas is missing")),
            "{why:?}"
        );
    }

    #[test]
    fn sets_that_cant_be_used_are_left_out_beside_the_ones_that_can() {
        let d = Dir::new("partial");
        let src = d.sub("src");
        make_set(&src, "Good_P", &[LIVERY]);
        let [_, ucas, _] = make_set(&src, "Bad_P", &[WHEEL]);
        std::fs::remove_file(ucas).unwrap();
        let made = adopt(&[src], Some("Both"), &d.sub("out")).unwrap();
        assert_eq!(made.len(), 1);
        let said = notes(&made[0]);
        assert!(said.iter().any(|n| n.contains("Bad_P was left out")), "{said:?}");
        assert!(made[0].join("paks/Good_P.pak").is_file());
        assert!(!made[0].join("paks/Bad_P.pak").exists());
    }

    const SHARED_FILES: [&str; 4] = [
        "F1Manager24/Content/RaceSim/RaceTrackDataAsset.uasset",
        "F1Manager24/Content/RaceSim/AutogeneratedRaceTrackDataAsset.uasset",
        "F1Manager24/Content/RaceSim/AI/AutogeneratedRaceSimAIDataAsset.uasset",
        "F1Manager24/Content/Cinematics/GlobalCinematicsDataAsset.uasset",
    ];

    fn plain_pak(path: &Path, files: &[(&str, &[u8])]) {
        let mut pak = PakWriter::new("../../../");
        for (name, bytes) in files {
            pak.add(*name, bytes.to_vec());
        }
        std::fs::write(path, pak.to_bytes().unwrap()).unwrap();
    }

    fn circuit_pack(dir: &Path, folder: &str, level: &str, number: u32) {
        let base = format!("F1Manager24/Content/Circuits/{folder}");
        let mut files = vec![
            format!("{base}/{level}.umap"),
            format!("{base}/S3D/Cells/S3D_C00.umap"),
            format!("{base}/WeekendFlowCinematics_{folder}.uasset"),
        ];
        files.extend(SHARED_FILES.iter().map(|f| (*f).to_owned()));
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        make_set(dir, &format!("F1M_{folder}_{number}_P"), &refs);
        make_set(dir, &format!("TrackHub{number}_9999_P"), &SHARED_FILES);
        let ui = "F1Manager24/Content/UIGameface";
        plain_pak(
            &dir.join(format!("TrackHub{number}_UI_9999_P.pak")),
            &[
                (
                    &format!("{ui}/img/minimap/minimap{folder}Large.svg"),
                    b"<svg large/>",
                ),
                (
                    &format!("{ui}/img/minimap/minimap{folder}LargeDark.svg"),
                    b"<svg dark/>",
                ),
                (&format!("{ui}/js/project/utils/TrackUtil.js"), b"patched"),
                ("F1Manager24/Config/DefaultGame.ini", b"[x]"),
            ],
        );
    }

    fn track_records(dir: &Path) -> Vec<serde_json::Value> {
        let doc: serde_json::Value = crate::read_json(&dir.join("registry/track.json")).unwrap();
        doc["records"].as_array().unwrap().clone()
    }

    #[test]
    fn a_track_pack_becomes_a_track_with_an_id_of_its_own() {
        let d = Dir::new("circuit");
        let src = d.sub("Sepang Mod/~Sepang30");
        circuit_pack(&src, "Sepang", "Lvl_Imola", 99);
        std::fs::write(d.0.join("Sepang Mod/README_EN.txt"), "Sepang: 56 laps, 5.543 km.").unwrap();
        let store = Store::new(&d.sub("data"));
        let a = store
            .install(&d.0.join("Sepang Mod"))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(a.manifest.id, "local.track-sepang");
        assert_eq!(a.manifest.name, "Sepang");
        let manifest: serde_json::Value = crate::read_json(&a.dir.join("swofty.json")).unwrap();
        assert_eq!(manifest["kind"], serde_json::json!(["track"]));
        assert_eq!(manifest["native"], serde_json::json!(["track.slots"]));
        let records = track_records(&a.dir);
        assert_eq!(records.len(), 1);
        let data = &records[0]["data"];
        let id = data["id"].as_u64().unwrap() as u32;
        assert!(track_pack::POOL.contains(&id), "{id}");
        assert_eq!(data["slot"], "new");
        assert_eq!(data["level"], "/Game/Circuits/Sepang/Lvl_Imola");
        assert_eq!(data["laps"], 56);
        assert_eq!(data["minimap"]["large"], "art/minimap-large.svg");
        assert_eq!(
            std::fs::read(a.dir.join("art/minimap-large-dark.svg")).unwrap(),
            b"<svg dark/>"
        );
        let mut sets: Vec<String> = std::fs::read_dir(a.dir.join("paks"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        sets.sort();
        assert_eq!(
            sets,
            [
                "001_F1M_Sepang_99_P.pak",
                "001_F1M_Sepang_99_P.ucas",
                "001_F1M_Sepang_99_P.utoc"
            ],
            "the hub and the UI pak are left out"
        );
        let mut dropped = dropped(&a.dir);
        dropped.sort();
        assert_eq!(dropped.len(), 4);
        assert!(
            dropped.iter().all(|f| f.starts_with("F1Manager24/Content/")),
            "{dropped:?}"
        );
        let said = notes(&a.dir).join("\n");
        assert!(
            said.contains("TrackHub99_9999_P holds only the game's shared track data"),
            "{said}"
        );
        assert!(said.contains("TrackHub99_UI_9999_P.pak is a plain pak"), "{said}");
        assert!(not_ready(&a.dir).is_empty());
        assert!(crate::games::f1_manager_24::tracks::not_ready(&a.dir).is_empty());
        assert!(crate::games::f1_manager_24::tracks::own_id_tracks(&a.dir));
        let ledger = track_pack::Ledger::load(&store.dir);
        assert_eq!(ledger.tracks["/game/circuits/sepang/lvl_imola"], id);
    }

    #[test]
    fn a_circuit_imported_again_keeps_its_id_and_another_gets_its_own() {
        crate::games::f1_manager_24::native::switch_api_on_for_test();
        let d = Dir::new("again");
        let store = Store::new(&d.sub("data"));
        let one = d.sub("one/~Sepang30");
        circuit_pack(&one, "Sepang", "Lvl_Imola", 99);
        let two = d.sub("two/~Istanbul31");
        circuit_pack(&two, "Istanbul", "Lvl_Imola", 100);
        let id_of = |a: &crate::games::f1_manager_24::addons::Stored| {
            track_records(&a.dir)[0]["data"]["id"].as_u64().unwrap()
        };
        let first = store
            .install(&d.0.join("one"))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let sepang = id_of(&first);
        let settle = || {
            use crate::games::f1_manager_24::build::{
                addons::{Folder, Source},
                records::Schemas,
            };
            Folder::new(&d.0.join("data")).track_ids(&Schemas::built_in());
            crate::games::f1_manager_24::tracks::ids::Known::at(&store.dir).store
        };
        assert_eq!(settle().into_values().collect::<Vec<_>>(), [sepang as u32]);
        store.uninstall(&first.manifest.id).unwrap();
        let second = store
            .install(&d.0.join("two"))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let istanbul = id_of(&second);
        assert_ne!(sepang, istanbul, "a removed circuit's id stays its own");
        let back = store
            .install(&d.0.join("one"))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(id_of(&back), sepang);
        assert_eq!(store.on().len(), 2);
        let given: std::collections::BTreeSet<u32> = settle().into_values().collect();
        assert_eq!(given, [sepang as u32, istanbul as u32].into());
    }

    #[test]
    fn an_id_a_track_addon_already_takes_is_never_given() {
        let d = Dir::new("taken");
        let store = Store::new(&d.sub("data"));
        let published = store.addons_dir().join("pajko.f1m-hockenheim/registry");
        std::fs::create_dir_all(&published).unwrap();
        let line = |id: u32| {
            format!(
                r#"{{"records":[{{"registry":"track","key":"t","data":{{"slot":"new","id":{id},"base":"bahrain","name":"T"}}}}]}}"#
            )
        };
        std::fs::write(published.join("track.json"), line(127)).unwrap();
        let src = d.sub("src/~Sepang30");
        circuit_pack(&src, "Sepang", "Lvl_Imola", 99);
        let a = store
            .install(&d.0.join("src"))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(track_records(&a.dir)[0]["data"]["id"], 126);
    }

    #[test]
    fn a_circuit_with_several_levels_gets_one_record() {
        let d = Dir::new("levels");
        let src = d.sub("Madring");
        let base = "F1Manager24/Content/Circuits/Madring";
        let levels: Vec<String> = ["Lvl_Madring_Day", "Lvl_Madring", "Lvl_Madring_Night"]
            .iter()
            .map(|l| format!("{base}/{l}.umap"))
            .collect();
        let refs: Vec<&str> = levels.iter().map(String::as_str).collect();
        make_set(&src, "zzz_Madring_9_P", &refs);
        let made = adopt(&[src], Some("Madring"), &d.sub("out")).unwrap();
        assert_eq!(made.len(), 1);
        let records = track_records(&made[0]);
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0]["key"], "madring");
        assert_eq!(records[0]["data"]["level"], "/Game/Circuits/Madring/Lvl_Madring");
        let said = notes(&made[0]).join("\n");
        assert!(said.contains("Lvl_Madring_Night is a further level"), "{said}");
    }

    #[test]
    fn a_circuit_once_imported_as_several_tracks_keeps_the_id_its_careers_race() {
        let d = Dir::new("levels-again");
        let store = Store::new(&d.sub("data"));
        std::fs::create_dir_all(&store.dir).unwrap();
        let mut ledger = track_pack::Ledger::default();
        ledger.tracks.insert("/game/circuits/madring/lvl_a".into(), 127);
        ledger
            .tracks
            .insert("/game/circuits/madring/lvl_madring".into(), 126);
        ledger.save(&store.dir).unwrap();
        let src = d.sub("src/~Madring");
        let base = "F1Manager24/Content/Circuits/Madring";
        let levels = [format!("{base}/Lvl_A.umap"), format!("{base}/Lvl_Madring.umap")];
        make_set(&src, "zzz_Madring_9_P", &[&levels[0], &levels[1]]);
        let a = store
            .install(&d.0.join("src"))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let records = track_records(&a.dir);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["data"]["id"], 127);
        assert_eq!(records[0]["data"]["level"], "/Game/Circuits/Madring/Lvl_Madring");
    }

    #[test]
    fn several_circuits_in_one_pack_each_take_an_id_and_the_patches_keep_their_numbered_order() {
        let d = Dir::new("many");
        let src = d.sub("Pack");
        let level = "F1Manager24/Content/Circuits/Hockenheim/Lvl_Hockenheim.umap";
        let other = "F1Manager24/Content/Circuits/Fuji/Lvl_Fuji.umap";
        make_set(&src, "zzz_Hk_SlotProbe03_999_P", &[level, SHARED_FILES[0]]);
        make_set(&src, "zzz_Hk_Gameplay02_1022_P", &[level]);
        make_set(&src, "zzz_Hk_AudioFix01_1007_P", &[other]);
        let made = adopt(&[src], Some("Pack"), &d.sub("out")).unwrap();
        assert_eq!(made.len(), 1);
        let records = track_records(&made[0]);
        let ids: Vec<u64> = records
            .iter()
            .map(|r| r["data"]["id"].as_u64().unwrap())
            .collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
        let mut stems: Vec<String> = std::fs::read_dir(made[0].join("paks"))
            .unwrap()
            .flatten()
            .filter_map(|e| {
                e.file_name()
                    .to_string_lossy()
                    .strip_suffix(".utoc")
                    .map(str::to_owned)
            })
            .collect();
        stems.sort();
        assert_eq!(
            stems,
            [
                "001_zzz_Hk_SlotProbe03_999_P",
                "002_zzz_Hk_AudioFix01_1007_P",
                "003_zzz_Hk_Gameplay02_1022_P"
            ]
        );
    }

    #[test]
    fn a_pack_that_replaces_a_stock_level_stays_a_pak_addon_with_a_note() {
        let d = Dir::new("miami");
        let src = d.sub("TrackBridge");
        make_set(
            &src,
            "TrackBridge_Korea_Miami_1199_P",
            &[
                "F1Manager24/Content/Circuits/Miami/Lvl_Miami.umap",
                "F1Manager24/Content/TrackBridge/KoreaFresh/Meshes/M.uasset",
            ],
        );
        let made = adopt(&[src], Some("TrackBridge"), &d.sub("out")).unwrap();
        let manifest: serde_json::Value = crate::read_json(&made[0].join("swofty.json")).unwrap();
        assert_eq!(manifest["kind"], serde_json::json!(["pak"]));
        assert!(!made[0].join("registry").exists());
        let said = notes(&made[0]).join("\n");
        assert!(said.contains("is the game's own miami level"), "{said}");
    }

    #[test]
    fn a_hub_of_shared_track_data_alone_is_refused() {
        let d = Dir::new("hub");
        let src = d.sub("sepang_base");
        make_set(&src, "TrackHub30_9999_P", &SHARED_FILES);
        let why = adopt(&[src], Some("hub"), &d.sub("out")).unwrap_err().to_string();
        assert!(why.contains("shared track data"), "{why}");
    }

    fn on(
        id: &str,
        dir: &Path,
        kind: super::super::build::addons::Kind,
    ) -> super::super::build::addons::OnAddon {
        super::super::build::addons::OnAddon {
            id: id.into(),
            name: id.into(),
            version: "1.0.0".into(),
            author: String::new(),
            kinds: vec![kind],
            entry: None,
            option_list: Vec::new(),
            saved: Default::default(),
            dir: dir.to_path_buf(),
            native: Vec::new(),
            paks: Vec::new(),
            career_look: None,
            custom_team: false,
            requires: Vec::new(),
        }
    }

    #[test]
    fn what_a_track_pack_drops_is_no_conflict_with_the_pak_that_has_those_files() {
        use super::super::build::addons::Kind;
        let d = Dir::new("drops");
        let store = Store::new(&d.sub("data"));
        let src = d.sub("src/~Sepang30");
        circuit_pack(&src, "Sepang", "Lvl_Imola", 99);
        let a = store
            .install(&d.0.join("src"))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let other = d.sub("other");
        let paks_dir = d.sub("other/paks");
        make_set(&paks_dir, "More_Action_P", &SHARED_FILES);
        let paks = super::super::build::paks::overlaps(&[
            on("local.more", &other, Kind::Pak),
            on(&a.manifest.id, &a.dir, Kind::Track),
        ]);
        assert!(paks.0.is_empty(), "{:?}", paks.0);
    }
}
