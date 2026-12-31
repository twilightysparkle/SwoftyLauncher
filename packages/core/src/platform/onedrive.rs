//! Whether a folder lies inside OneDrive, which holds and locks files the launcher has to change, and what to tell
//! the player then.

use std::path::{Path, PathBuf};

/// The variables OneDrive sets to its folders.
const ENVS: [&str; 3] = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"];

pub fn holds(path: &Path) -> bool {
    let roots: Vec<String> = ENVS.iter().filter_map(|k| std::env::var(k).ok()).collect();
    within(&path.to_string_lossy(), &roots)
}

fn parts(path: &str) -> Vec<String> {
    path.split(['/', '\\'])
        .filter(|p| !p.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn within(path: &str, roots: &[String]) -> bool {
    let path = parts(path);
    path.iter()
        .any(|p| p == "onedrive" || p.starts_with("onedrive - "))
        || roots.iter().any(|root| {
            let root = parts(root);
            !root.is_empty() && path.starts_with(&root)
        })
}

/// What to do when a file of a game folder inside OneDrive stayed locked, `in_loader` for one in its loader
/// folder. Renaming that folder comes last: it holds what the add-ons saved, which the rename sets aside.
pub(crate) fn locked_advice(in_loader: bool) -> String {
    let mut advice =
        "F1 25 is inside OneDrive, which is the likely cause. Quit OneDrive, then press Play again. \
                      Moving F1 25 out of OneDrive stops this for good."
            .to_owned();
    if in_loader {
        advice.push_str(
            " Only if it still fails with OneDrive quit: rename the folder swofty inside the F1 25 folder to \
             swofty-old, then press Play again. Keep swofty-old: it holds your add-ons' settings.",
        );
    }
    advice
}

/// True the first time it is asked about a game folder inside OneDrive, for a hint shown once.
pub fn hint_due(data: &Path, game: &Path) -> bool {
    if !holds(game) {
        return false;
    }
    let seen = data.join("state/onedrive-hint.json");
    let mut told: Vec<PathBuf> = crate::read_json(&seen).unwrap_or_default();
    if told.iter().any(|t| t == game) {
        return false;
    }
    told.push(game.to_owned());
    crate::write_json(&seen, &told).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_in_onedrive_is_told_by_its_path_or_its_root() {
        let none: [String; 0] = [];
        assert!(within(
            r"c:/users/p/onedrive/gaming\steamapps\common\F1 25",
            &none
        ));
        assert!(within(r"C:\Users\p\OneDrive - Contoso\Games\F1 25", &none));
        assert!(!within(r"D:\SteamLibrary\steamapps\common\F1 25", &none));
        assert!(!within(r"D:\OneDriveBackup\F1 25", &none));
        let moved = [r"D:\Cloud\Files".to_owned()];
        assert!(within(r"d:\cloud\files\F1 25", &moved));
        assert!(!within(r"d:\cloud\other\F1 25", &moved));
    }

    #[test]
    fn the_rename_is_offered_last_and_only_for_the_loader_folder() {
        assert!(!locked_advice(false).contains("swofty-old"));
        let advice = locked_advice(true);
        assert!(advice.find("Quit OneDrive") < advice.find("rename"));
        assert!(advice.contains("Keep swofty-old"));
    }

    #[test]
    fn the_hint_comes_once_for_each_game_folder() {
        let data = std::env::temp_dir().join(format!("swofty-onedrive-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        let game = data.join("OneDrive/F1 25");
        assert!(hint_due(&data, &game));
        assert!(!hint_due(&data, &game));
        assert!(hint_due(&data, &data.join("OneDrive/other/F1 25")));
        std::fs::remove_dir_all(&data).ok();
    }
}
