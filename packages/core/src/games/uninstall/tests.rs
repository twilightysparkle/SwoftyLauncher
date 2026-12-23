use std::path::{Path, PathBuf};

use crate::games::f1_manager_24::{applied, native};

fn tree(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("swofty-uninstall-{tag}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn file(root: &Path, rel: &str, bytes: &[u8]) -> PathBuf {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn sweep_takes_the_launchers_files_out_when_the_record_is_gone() {
    let t = tree("sweep");
    let game = t.join("game");
    let saved = t.join("Saved/Paks");
    let paks = [
        file(&saved, "zzzz_swofty_1_t.startup_P.pak", b"a"),
        file(&saved, "zzzz_swofty_1_t.startup_P.utoc", b"b"),
        file(&saved, "zzzz_swofty_1_t.startup_P.ucas", b"c"),
        file(&saved, "zzzz_swofty_2_t.x_P.pak.swofty-part", b"d"),
    ];
    let loader = file(
        &native::win64_dir(&game),
        "version.dll",
        b"MZ swofty std native loader",
    );
    let core = file(&native::native_dir(&game), "swofty_std.dll", b"core");
    let lines = applied::sweep_in(&game, Some(&saved));
    assert!(!lines.is_empty());
    for p in paks.iter().chain([&loader, &core]) {
        assert!(!p.exists(), "{} survived", p.display());
    }
    assert!(!saved.exists());
    assert!(!native::native_dir(&game).exists());
    assert!(!native::win64_dir(&game).join("swofty").exists());
}

#[test]
fn sweep_leaves_the_players_own_files() {
    let t = tree("sweep-keep");
    let game = t.join("game");
    let saved = t.join("Saved/Paks");
    let mine = file(&saved, "my_skin_P.pak", b"mine");
    let save = file(&t, "Saved/SaveGames/career.sav", b"save");
    let other = file(&native::win64_dir(&game), "version.dll", b"another mod's proxy");
    let notes = file(&native::win64_dir(&game), "swofty/notes.txt", b"notes");
    let kept = file(
        &saved,
        "swofty-changed-zzzz_swofty_1_t.startup_P.pak.kept",
        b"changed",
    );
    file(&saved, "zzzz_swofty_1_t.startup_P.pak", b"a");
    applied::sweep_in(&game, Some(&saved));
    for p in [&mine, &save, &other, &notes, &kept] {
        assert!(p.exists(), "{} was removed", p.display());
    }
    assert!(!saved.join("zzzz_swofty_1_t.startup_P.pak").exists());
}

#[test]
fn sweep_takes_the_paks_out_of_the_mods_folder_too() {
    let t = tree("sweep-mods");
    let game = t.join("game");
    let mods = applied::mods_dir(&game);
    let pak = file(&mods, "zzzz_swofty_1_t.livery_P.pak", b"a");
    applied::sweep_in(&game, None);
    assert!(!pak.exists());
    assert!(!mods.exists());
}
