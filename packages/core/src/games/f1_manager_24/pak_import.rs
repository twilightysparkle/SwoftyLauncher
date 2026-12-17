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
    pub iostore: bool,
    pub container_id: Option<u64>,
    /// It has no `.pak` beside its container, which the engine mounts it through, so an empty one is made.
    pub stub: bool,
    pub warnings: Vec<String>,
}

fn extension(path: &Path) -> Option<&'static str> {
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
            info.files.extend(reader.entries().iter().map(|e| e.path.clone()));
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

fn collect(dir: &Path, depth: usize, files: &mut Vec<PathBuf>, others: &mut Vec<String>) {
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
            if depth < DEPTH {
                collect(&path, depth + 1, files, others);
            }
        } else if is_loose(&path) {
            files.push(path);
        } else {
            others.push(
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );
        }
    }
}

/// The files of the sets `source` names: a loose file brings the files of its set beside it.
fn gather(sources: &[PathBuf]) -> (Vec<PathBuf>, Vec<String>) {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut others = Vec::new();
    for source in sources {
        if source.is_dir() {
            collect(source, 0, &mut files, &mut others);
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
    (files, others)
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
}

#[derive(Debug, Serialize, Deserialize)]
struct ReportSet {
    set: String,
    files: usize,
    iostore: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    container: Option<String>,
}

fn write_addon(
    dir: &Path,
    id: &str,
    label: &str,
    sets: Vec<(Set, SetInfo)>,
    mut warnings: Vec<String>,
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
    let manifest = serde_json::json!({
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

/// Makes the addon folders for the sets `sources` hold, in `scratch`: one addon for the folder or archive `label`
/// names, else one for each set of loose files. Sets that can't be used are left out with a note; when none can,
/// the error says why of each. A mod that is only scripts is refused as one.
pub fn adopt(sources: &[PathBuf], label: Option<&str>, scratch: &Path) -> Result<Vec<PathBuf>> {
    let (files, others) = gather(sources);
    let sets = sets_in(&files);
    if sets.is_empty() {
        return match script_mod(&others) {
            true => Err(Error::Other(format!(
                "{} is a script mod (UE4SS or a Lua mod with its own installer), not pak files. The launcher imports .pak, .utoc and .ucas sets only",
                label.unwrap_or("it")
            ))),
            false => Ok(Vec::new()),
        };
    }
    let groups = groups_of(sets, label);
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
        if !others.is_empty() && script_mod(&others) {
            notes.push(
                "script files that came with it (UE4SS, Lua) were left out; only the pak sets are imported"
                    .into(),
            );
        }
        let mut id = id_for(&from);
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
        write_addon(&dir, &id, &label, good, notes)?;
        out.push(dir);
    }
    match (out.is_empty(), refused.is_empty()) {
        (true, false) => Err(Error::Other(refused.join("; "))),
        _ => Ok(out),
    }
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
    collect(&dir.join("paks"), DEPTH, &mut files, &mut Vec::new());
    sets_in(&files)
        .iter()
        .filter_map(|s| inspect(s).err())
        .map(NotReady::Pak)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use swofty_formats::unreal::iostore::ContainerWriter;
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
            writer.add_file(path, vec![i as u8 + 1; 200]).unwrap();
        }
        writer.write_set(dir, &PakWriter::new("../../../")).unwrap()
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
    fn an_archive_of_nothing_the_game_takes_keeps_its_old_error_and_a_7z_says_so() {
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
        assert!(why.contains("has no swofty.json"), "{why}");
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
}
