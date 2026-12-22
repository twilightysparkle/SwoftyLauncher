//! What in this computer's copy of F1 Manager 2024 keeps it out of a room, found on disk before the game starts. The
//! native core refuses the same things once the game runs, when the player is in the room already.

use std::path::Path;

use crate::games::f1_manager_24::{build, build_support, conflicts, native};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    /// The exe is not the file the store installs, though it is a version the native core knows: something changed or
    /// replaced it.
    ChangedExe { epic: bool },
    /// The community multiplayer mod is installed ([`conflicts::find`]), next to which the native core turns off.
    OnlineMod,
}

/// What a look at the copy found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub block: Option<Block>,
    /// The dll that loads UE4SS with the game, when it is set up to. The native core runs next to it in most sessions, and in some UE4SS
    /// takes the engine tick first and every capability is off, so it is only named.
    pub ue4ss: Option<&'static str>,
    /// The technical reason, for the log.
    pub detail: Option<String>,
}

/// Looks at the copy in `game_dir`. Hashes its exe (550 MB, seconds on a slow disk) when its size or time changed since
/// the last look, so never on the UI thread.
pub fn find(root: &Path, game_dir: &Path) -> Found {
    find_with(&build::build_dir(root), game_dir, |stamp| {
        build_support::builds()
            .iter()
            .find(|b| b.pe_timestamp == stamp)
            .map(|b| (b.sha256, b.distribution == "Epic"))
    })
}

/// [`find`] with `known` telling a version's own SHA-256, and whether it is Epic's, by the exe's PE timestamp.
fn find_with(
    cache_dir: &Path,
    game_dir: &Path,
    known: impl Fn(u32) -> Option<(&'static str, bool)>,
) -> Found {
    let exe = native::exe(game_dir);
    let ue4ss = conflicts::ue4ss(game_dir).and_then(|u| u.loader);
    let changed = build_support::identity(&exe)
        .and_then(|(_, stamp)| known(stamp))
        .and_then(|(own, epic)| {
            let sha = native::exe_sha256(cache_dir, &exe).ok()?;
            (!sha.eq_ignore_ascii_case(own)).then_some((sha, epic))
        });
    if let Some((sha, epic)) = changed {
        return Found {
            block: Some(Block::ChangedExe { epic }),
            ue4ss,
            detail: Some(format!(
                "{} has a known build's PE timestamp but sha256 {sha}",
                exe.display()
            )),
        };
    }
    let mods = conflicts::find(game_dir);
    Found {
        block: (!mods.is_empty()).then_some(Block::OnlineMod),
        ue4ss,
        detail: (!mods.is_empty()).then(|| conflicts::line(&mods)),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const STAMP: u32 = 1_739_474_423;

    fn exe_bytes(stamp: u32, tail: &[u8]) -> Vec<u8> {
        let mut out = vec![0; 0x200];
        out[..2].copy_from_slice(b"MZ");
        out[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        out[0x80..0x84].copy_from_slice(b"PE\0\0");
        out[0x88..0x8c].copy_from_slice(&stamp.to_le_bytes());
        out.extend_from_slice(tail);
        out
    }

    struct Copy(PathBuf);

    impl Copy {
        fn new(name: &str, stamp: u32) -> Self {
            let dir = std::env::temp_dir().join(format!("swofty-f1m-block-{name}-{}", std::process::id()));
            std::fs::remove_dir_all(&dir).ok();
            let copy = Self(dir);
            std::fs::create_dir_all(native::win64_dir(&copy.game())).unwrap();
            std::fs::write(native::exe(&copy.game()), exe_bytes(stamp, b"stock")).unwrap();
            copy
        }

        fn game(&self) -> PathBuf {
            self.0.join("game")
        }

        fn look(&self, own: &'static str, epic: bool) -> Found {
            find_with(&self.0.join("cache"), &self.game(), |s| {
                (s == STAMP).then_some((own, epic))
            })
        }

        fn sha(&self) -> &'static str {
            let sha = crate::game_folder::baseline::sha256_file(&native::exe(&self.game())).unwrap();
            Box::leak(sha.into_boxed_str())
        }
    }

    impl Drop for Copy {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn the_stores_own_exe_is_let_in_and_a_changed_one_is_not() {
        let copy = Copy::new("changed", STAMP);
        let own = copy.sha();
        assert_eq!(copy.look(own, false), Found::default());

        std::fs::write(native::exe(&copy.game()), exe_bytes(STAMP, b"other, longer")).unwrap();
        let found = copy.look(own, false);
        assert_eq!(found.block, Some(Block::ChangedExe { epic: false }));
        assert!(found.detail.unwrap().contains(copy.sha()));
        assert_eq!(copy.look(own, true).block, Some(Block::ChangedExe { epic: true }));

        std::fs::write(native::exe(&copy.game()), exe_bytes(STAMP, b"stock")).unwrap();
        assert_eq!(copy.look(own, false), Found::default());
    }

    #[test]
    fn a_version_nobody_knows_and_a_missing_exe_are_not_called_changed() {
        let copy = Copy::new("unknown", STAMP + 1);
        assert_eq!(copy.look("00", false), Found::default());
        std::fs::remove_file(native::exe(&copy.game())).unwrap();
        assert_eq!(copy.look("00", false), Found::default());
    }

    #[test]
    fn the_community_mod_blocks_and_ue4ss_alone_is_only_named() {
        let copy = Copy::new("mods", STAMP);
        let own = copy.sha();
        let win64 = native::win64_dir(&copy.game());
        std::fs::create_dir_all(win64.join("ue4ss/Mods")).unwrap();
        assert_eq!(copy.look(own, false).ue4ss, None, "nothing loads it");
        std::fs::write(win64.join("dwmapi.dll"), b"MZ").unwrap();
        let found = copy.look(own, false);
        assert_eq!((found.ue4ss, found.block), (Some("dwmapi.dll"), None));

        std::fs::create_dir_all(win64.join("ue4ss/Mods").join(conflicts::MOD_NAME)).unwrap();
        assert_eq!(copy.look(own, false).block, Some(Block::OnlineMod));
    }
}
