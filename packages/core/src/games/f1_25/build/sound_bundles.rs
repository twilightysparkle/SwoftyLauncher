//! The game's engine sound bundles, `audio/2025/bundles/*.bdl`. The game reads one without checking what it is, so
//! a file there that is not a bundle crashes it as soon as a car that uses it loads.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

use serde_json::Value;

use crate::game_folder::stock::STEAM_VERIFY_URL;
use crate::store::Store;

const DIR: &str = "audio/2025/bundles";
const MAGIC: [u8; 4] = *b"bndl";

/// The bundles in the game folder that don't start as one, by file name, sorted.
pub fn damaged(game: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(game.join(DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            name.ends_with(".bdl") && !crate::games::is_apple_double(&name)
        })
        .filter(|e| not_a_bundle(&e.path()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

fn not_a_bundle(path: &Path) -> bool {
    let mut head = [0; 4];
    match File::open(path).and_then(|mut f| f.read_exact(&mut head)) {
        Ok(()) => head != MAGIC,
        Err(e) => e.kind() == ErrorKind::UnexpectedEof,
    }
}

/// The file name of the bundle the game file `rel` is, in lower case.
fn bundle_name(rel: &str) -> Option<String> {
    let rel = rel.replace('\\', "/").to_ascii_lowercase();
    let name = rel.strip_prefix(DIR)?.strip_prefix('/')?;
    name.ends_with(".bdl").then(|| name.to_owned())
}

/// The stock bundles an addon's data file gives its own file to: a layer on `game/<name>` that sets `bundle`.
fn layered(text: &str) -> Vec<String> {
    let Ok(data) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    data.get("engine_sound")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, record)| record.get("bundle").is_some_and(Value::is_string))
        .filter_map(|(key, _)| key.strip_prefix("game/"))
        .map(|name| format!("{}.bdl", name.to_ascii_lowercase()))
        .collect()
}

/// The bundles an addon supplies, in lower case: the game files `rels` the build replaces or adds, and the stock
/// sounds the data files `data` give a file of their own.
fn supplied<'a>(
    rels: impl Iterator<Item = &'a String>,
    data: impl Iterator<Item = String>,
) -> BTreeSet<String> {
    rels.filter_map(|rel| bundle_name(rel))
        .chain(data.flat_map(|text| layered(&text)))
        .collect()
}

/// Takes out of `files` the bundles `profile`'s addons supply: those its last build replaces or adds, and the
/// stock sounds its on addons' data files give a file of their own.
pub fn drop_supplied(files: &mut Vec<String>, store: &Store, profile: &str) {
    if files.is_empty() {
        return;
    }
    let plan = crate::cache::latest_plan(&store.overlays_dir(profile))
        .and_then(|path| crate::read_json::<Value>(&path).ok())
        .unwrap_or_default();
    let rels: Vec<String> = ["replace", "add", "loader"]
        .iter()
        .filter_map(|key| plan.get(key).and_then(Value::as_object))
        .flat_map(|files| files.keys().cloned())
        .collect();
    let dirs = store
        .profile(profile)
        .map(|p| p.enabled().map(|id| store.addon_dir(id)).collect::<Vec<_>>())
        .unwrap_or_default();
    let supplied = supplied(rels.iter(), data_files(dirs.into_iter()));
    files.retain(|f| !supplied.contains(&f.to_ascii_lowercase()));
}

fn data_files(addon_dirs: impl Iterator<Item = std::path::PathBuf>) -> impl Iterator<Item = String> {
    addon_dirs.flat_map(|dir| {
        crate::stdlib::data::files(&dir)
            .into_iter()
            .filter_map(move |rel| std::fs::read_to_string(dir.join(rel)).ok())
    })
}

/// What to tell a player about the bundles `files`, or `None` when there are none.
pub fn warning(files: &[String]) -> Option<String> {
    let (what, which) = match files {
        [] => return None,
        [one] => (
            format!("{one} in the game folder ({DIR}) is not a sound bundle"),
            "it",
        ),
        _ => (
            format!(
                "{} in the game folder ({DIR}) are not sound bundles",
                files.join(", ")
            ),
            "one of them",
        ),
    };
    Some(format!(
        "{what}, so F1 25 crashes when it loads a car that uses {which}; verify the game files in Steam (open \
         {STEAM_VERIFY_URL}) or repair F1 25 in the EA app (Library > F1 25 > Manage > Repair)"
    ))
}

/// The warning for the game folder's bad bundles that none of the build's addons supplies.
pub(super) fn check(
    game: &Path,
    plan: [&BTreeMap<String, std::path::PathBuf>; 3],
    addon_dirs: impl Iterator<Item = std::path::PathBuf>,
) -> Option<String> {
    let mut files = damaged(game);
    if files.is_empty() {
        return None;
    }
    let supplied = supplied(plan.into_iter().flat_map(BTreeMap::keys), data_files(addon_dirs));
    files.retain(|f| !supplied.contains(&f.to_ascii_lowercase()));
    warning(&files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::Build;

    fn game(name: &str, files: &[(&str, &[u8])]) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("swofty-bundles-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(root.join(DIR)).unwrap();
        for (file, body) in files {
            std::fs::write(root.join(DIR).join(file), body).unwrap();
        }
        root
    }

    #[test]
    fn a_good_bundle_is_not_named() {
        let root = game(
            "good",
            &[
                ("ferrari_2025.bdl", b"bndlw\0\0\0"),
                ("._ferrari_2025.bdl", b"\0\x05\x16\x07"),
                ("notes.txt", b"RIFF"),
            ],
        );
        assert!(damaged(&root).is_empty());
        assert_eq!(check(&root, [&BTreeMap::new(); 3], std::iter::empty()), None);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_wrong_or_empty_file_is_named_with_what_to_do() {
        let root = game(
            "wrong",
            &[
                ("ferrari_2025.bdl", b"RIFF\xb8\x84\x10\x01FEV "),
                ("honda_2025.bdl", b""),
                ("short.bdl", b"bn"),
            ],
        );
        assert_eq!(
            damaged(&root),
            ["ferrari_2025.bdl", "honda_2025.bdl", "short.bdl"]
        );
        let text = warning(&["ferrari_2025.bdl".to_owned()]).unwrap();
        assert!(
            text.starts_with("ferrari_2025.bdl in the game folder (audio/2025/bundles) is not"),
            "{text}"
        );
        assert!(
            text.contains("verify the game files in Steam") && text.contains("Manage > Repair"),
            "{text}"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_missing_folder_or_file_is_not_named() {
        let root = game("missing", &[]);
        assert!(damaged(&root).is_empty());
        assert!(damaged(&root.join("nothing")).is_empty());
        assert!(!not_a_bundle(&root.join(DIR).join("gone.bdl")));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_bundle_an_addon_supplies_is_left_alone() {
        let root = game(
            "supplied",
            &[("audi_2026.bdl", b"RIFF"), ("Ferrari_2025.bdl", b"RIFF")],
        );
        let addon = root.join("mod.v10");
        std::fs::create_dir_all(addon.join("registry")).unwrap();
        std::fs::write(
            addon.join("registry/layers.json"),
            r#"{ "engine_sound": { "game/audi_2026": { "bundle": "sounds/v10.bdl" },
                                   "game/ferrari_2025": { "bundle": { "stock": "audio/2025/bundles/ferrari_2025.bdl" } } } }"#,
        )
        .unwrap();
        let text = check(&root, [&BTreeMap::new(); 3], std::iter::once(addon.clone())).unwrap();
        assert!(text.starts_with("Ferrari_2025.bdl "), "{text}");
        let replaced = BTreeMap::from([("audio/2025/bundles/ferrari_2025.bdl".to_owned(), addon.clone())]);
        let plan = [&replaced, &BTreeMap::new(), &BTreeMap::new()];
        assert_eq!(check(&root, plan, std::iter::once(addon)), None);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_profiles_last_build_tells_which_bundles_its_addons_supply() {
        let root = game(
            "profile",
            &[("ferrari_2025.bdl", b"RIFF"), ("honda_2025.bdl", b"RIFF")],
        );
        let store = Store::new(root.join("data"));
        store.create_profile("p", None).unwrap();
        assert_eq!(
            crate::games::f1_25::Pipeline.unsupplied_sound_files(&root, &store, "p"),
            ["ferrari_2025.bdl", "honda_2025.bdl"]
        );
        let build = store.overlay_dir("p", "h1");
        std::fs::create_dir_all(&build).unwrap();
        std::fs::write(
            build.join(crate::build::PLAN_FILE),
            r#"{ "replace": { "audio/2025/bundles/ferrari_2025.bdl": "x" } }"#,
        )
        .unwrap();
        assert_eq!(
            crate::games::f1_25::Pipeline.unsupplied_sound_files(&root, &store, "p"),
            ["honda_2025.bdl"]
        );
        std::fs::remove_dir_all(&root).ok();
    }
}
