//! The content the game has shown it owns: `entitlements.json`, written by the core as the game starts. The core
//! writes it in `<game>/swofty/`, and in the launcher's data folder when the game folder refuses the write (an
//! EA app copy under Program Files). Readers take the newer of the two files.

use std::path::{Path, PathBuf};

pub const FILE: &str = "entitlements.json";
const GAME_DIR: &str = "swofty";

pub fn game_path(game: &Path) -> PathBuf {
    game.join(GAME_DIR).join(FILE)
}

pub fn data_path(data: &Path) -> PathBuf {
    data.join(FILE)
}

/// The copies Send Logs bundles, by their name in the bundle: the game folder's and the data folder's, each when it exists.
pub fn sent(data: &Path, game: Option<&Path>) -> Vec<(&'static str, PathBuf)> {
    [
        ("game/entitlements.json", game.map(game_path)),
        ("game/state/entitlements.json", Some(data_path(data))),
    ]
    .into_iter()
    .filter_map(|(name, file)| Some((name, file.filter(|f| f.is_file())?)))
    .collect()
}

/// The file to read: whichever of the game folder's and the data folder's was written last, the game
/// folder's on a tie.
pub fn found(data: Option<&Path>, game: Option<&Path>) -> Option<PathBuf> {
    let stamped = |p: PathBuf| {
        let at = std::fs::metadata(&p)
            .ok()
            .filter(|m| m.is_file())?
            .modified()
            .ok();
        Some((p, at))
    };
    let from_game = game.map(game_path).and_then(stamped);
    let from_data = data.map(data_path).and_then(stamped);
    match (from_game, from_data) {
        (Some(g), Some(d)) => Some(if d.1 > g.1 { d.0 } else { g.0 }),
        (Some(one), None) | (None, Some(one)) => Some(one.0),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File, FileTimes};
    use std::time::{Duration, SystemTime};

    fn put(path: &Path, text: &str, age_secs: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        let at = SystemTime::now() - Duration::from_secs(age_secs);
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(FileTimes::new().set_modified(at))
            .unwrap();
    }

    #[test]
    fn takes_the_newer_file_and_the_game_folders_on_a_tie_or_alone() {
        let root = std::env::temp_dir().join(format!("swofty-entitlements-{}", std::process::id()));
        let (data, game) = (root.join("data"), root.join("game"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&game).unwrap();
        assert_eq!(found(Some(&data), Some(&game)), None);
        assert_eq!(found(None, None), None);
        put(&game_path(&game), "g", 10);
        assert_eq!(found(Some(&data), Some(&game)), Some(game_path(&game)));
        assert_eq!(found(None, Some(&game)), Some(game_path(&game)));
        fs::remove_file(game_path(&game)).unwrap();
        put(&data_path(&data), "d", 10);
        assert_eq!(found(Some(&data), Some(&game)), Some(data_path(&data)));
        assert_eq!(found(None, Some(&game)), None);
        put(&game_path(&game), "g", 100);
        assert_eq!(found(Some(&data), Some(&game)), Some(data_path(&data)));
        put(&game_path(&game), "g", 1);
        assert_eq!(found(Some(&data), Some(&game)), Some(game_path(&game)));
        fs::remove_dir_all(&root).ok();
    }
}
