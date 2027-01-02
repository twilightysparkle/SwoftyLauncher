use std::path::{Path, PathBuf};

use swofty_addon::game::{GameId, StoreId, Support};

use super::*;
use crate::games::{Capabilities, Found, Probe, def};
use crate::session::Config;

const STEAM: StoreId = StoreId::Steam { app_id: 2_591_280 };

static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Tree(PathBuf, #[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Tree {
    fn new(tag: &str) -> Self {
        let hold = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("swofty-f1m-{tag}-{}-{n}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir, hold)
    }

    fn file(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn steam_root(&self) -> PathBuf {
        let root = self.0.join("steam");
        self.file(
            "steam/steamapps/libraryfolders.vdf",
            format!(
                r#""libraryfolders" {{ "0" {{ "path" "{}" }} }}"#,
                root.display().to_string().replace('\\', "\\\\")
            )
            .as_bytes(),
        );
        root
    }

    fn steam_copy(&self, buildid: &str, exes: &[&str]) -> PathBuf {
        self.file(
            "steam/steamapps/appmanifest_2591280.acf",
            format!(
                r#""AppState" {{ "appid" "2591280" "installdir" "F1 Manager 2024" "buildid" "{buildid}" }}"#
            )
            .as_bytes(),
        );
        let dir = self.0.join("steam/steamapps/common/F1 Manager 2024");
        std::fs::create_dir_all(&dir).unwrap();
        for exe in exes {
            self.file(
                &Path::new("steam/steamapps/common/F1 Manager 2024")
                    .join(exe)
                    .to_string_lossy(),
                b"MZ",
            );
        }
        dir
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn probe<'a>(config: &'a Config, steam_roots: &[PathBuf], epic: &[PathBuf]) -> Probe<'a> {
    Probe {
        config,
        steam_roots: steam_roots.to_vec(),
        epic_manifests: epic.to_vec(),
        legendary_installs: Vec::new(),
    }
}

#[test]
fn it_is_the_def_its_game_id_names() {
    let d = def(GameId::F1Manager24);
    assert!(std::ptr::eq(d, &DEF));
    assert_eq!(d.info.id, "f1_manager_24");
    assert_eq!(d.info.name, "F1 Manager 2024");
    assert_eq!(d.info.support, Support::Full);
    assert_eq!(
        d.caps(),
        Capabilities {
            play: true,
            build: true,
            native_core: true,
            online: false,
            time_trial: false,
            addons: true,
            levels: false,
        }
    );
}

#[test]
fn a_steam_copy_is_found_by_its_root_exe_with_its_build_id() {
    let t = Tree::new("steam");
    let root = t.steam_root();
    let dir = t.steam_copy(
        "17356935",
        &["F1Manager24.exe", "F1Manager24/Binaries/Win64/F1Manager24.exe"],
    );
    let config = Config::default();
    assert_eq!(
        DEF.find(&probe(&config, std::slice::from_ref(&root), &[])),
        vec![Found {
            game: GameId::F1Manager24,
            dir,
            store: Some(STEAM),
            build_id: Some(17_356_935),
        }]
    );
}

#[test]
fn a_steam_folder_without_the_root_exe_is_not_a_copy() {
    let t = Tree::new("no-exe");
    let root = t.steam_root();
    t.steam_copy("17356935", &["F1Manager24/Binaries/Win64/F1Manager24.exe"]);
    let config = Config::default();
    assert!(DEF.find(&probe(&config, &[root], &[])).is_empty());
}

#[test]
fn an_epic_copy_is_found_by_its_manifest() {
    let t = Tree::new("epic");
    let dir = t.0.join("Epic/F1Manager2024");
    t.file("Epic/F1Manager2024/F1Manager24.exe", b"MZ");
    let item = serde_json::json!({
        "InstallLocation": dir,
        "LaunchExecutable": "F1Manager24.exe",
    });
    t.file("Manifests/f1m.item", item.to_string().as_bytes());
    let config = Config::default();
    assert_eq!(
        DEF.find(&probe(&config, &[], &[t.0.join("Manifests")])),
        vec![Found {
            game: GameId::F1Manager24,
            dir,
            store: Some(StoreId::Epic {
                exe: "F1Manager24.exe"
            }),
            build_id: None,
        }]
    );
}

fn ui_addon(t: &Tree, rel: &str, id: &str, game: &str) -> PathBuf {
    t.file(
        &format!("{rel}/swofty.json"),
        serde_json::json!({
            "id": id,
            "name": format!("Addon {id}"),
            "version": "1.0.0",
            "author": "swofty",
            "compat": { "game": game },
            "kind": ["ui"],
            "options": [{ "id": "size", "type": "slider", "default": 2, "min": 1, "max": 5 }],
        })
        .to_string()
        .as_bytes(),
    );
    t.file(
        &format!("{rel}/ui/swofty/addons/{id}/main.js"),
        b"define([], function () {});",
    );
    t.0.join(rel)
}

#[test]
fn addons_install_list_toggle_and_uninstall_in_the_games_own_store() {
    use crate::games::Addons as _;
    let t = Tree::new("store");
    let data = t.0.join("data");
    let src = ui_addon(&t, "src/overlay", "swofty.f1m-overlay", "f1_manager_24");
    let installed = SHELF.install(&data, &src);
    assert!(installed[0].is_ok(), "{installed:?}");
    assert!(
        data.join("games/f1_manager_24/addons/swofty.f1m-overlay/ui")
            .is_dir()
    );
    let listing = SHELF.list(&data);
    assert_eq!(listing.addons.len(), 1);
    assert!(listing.addons[0].enabled);
    assert_eq!(listing.addons[0].manifest.compat.game, "f1_manager_24");
    SHELF.set_enabled(&data, "swofty.f1m-overlay", false).unwrap();
    assert!(!SHELF.list(&data).addons[0].enabled);
    SHELF.uninstall(&data, "swofty.f1m-overlay").unwrap();
    assert!(SHELF.list(&data).addons.is_empty());
    assert_eq!(
        SHELF.feed(&data),
        crate::catalog::Feed::game("f1_manager_24", data.join("games/f1_manager_24/catalog.json"))
    );
}

#[test]
fn another_games_addon_an_unknown_kind_or_a_missing_folder_is_refused() {
    use crate::games::Addons as _;
    let t = Tree::new("refused");
    let data = t.0.join("data");
    let oc2 = ui_addon(&t, "src/oc2", "a.kitchen", "overcooked_2");
    let e = SHELF.install(&data, &oc2).remove(0).unwrap_err().to_string();
    assert!(
        e.contains("is an addon for Overcooked 2, not F1 Manager 2024"),
        "{e}"
    );
    let odd = ui_addon(&t, "src/odd", "a.odd", "f1_manager_24");
    let text = std::fs::read_to_string(odd.join("swofty.json")).unwrap();
    std::fs::write(
        odd.join("swofty.json"),
        text.replace(r#"["ui"]"#, r#"["ui","shader"]"#),
    )
    .unwrap();
    let e = SHELF.install(&data, &odd).remove(0).unwrap_err().to_string();
    assert!(e.contains("shader is not a kind of F1 Manager 2024 addon"), "{e}");
    let bare = ui_addon(&t, "src/bare", "a.bare", "f1_manager_24");
    std::fs::remove_dir_all(bare.join("ui")).unwrap();
    let e = SHELF.install(&data, &bare).remove(0).unwrap_err().to_string();
    assert!(e.contains("lists ui but the addon doesn't have it"), "{e}");
    assert!(SHELF.list(&data).addons.is_empty());
}

#[test]
fn option_values_are_the_players_over_the_manifests_defaults() {
    let t = Tree::new("options");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    store
        .install_folder(&ui_addon(&t, "src/o", "a.opts", "f1_manager_24"), None)
        .unwrap();
    let a = store.on().remove(0);
    assert_eq!(addons::options(&store, &a)["size"], 2);
    t.file(
        "data/games/f1_manager_24/addon-data/a.opts/options.json",
        br#"{"size": 5}"#,
    );
    assert_eq!(addons::options(&store, &a)["size"], 5);
}

/// Every file under `dir` with its bytes, by path relative to it.
fn snapshot(dir: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, root: &Path, out: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                out.insert(
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    std::fs::read(&path).unwrap(),
                );
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn arm_known(build_dir: &Path, game: &Path, dist: Option<&Path>, built: &mut build::Built) -> Result<()> {
    native::arm_with(build_dir, game, dist, built, |_| {
        build_support::by_identity(553_445_376, 1_739_474_423)
    })
}

fn idle() -> Vec<play::Running> {
    Vec::new()
}

fn game(t: &Tree) -> PathBuf {
    t.file("game/F1Manager24.exe", b"MZ root");
    t.file("game/F1Manager24/Binaries/Win64/F1Manager24.exe", b"MZ game");
    t.file(
        "game/F1Manager24/Content/Paks/pakchunk0-Windows.pak",
        b"stock pak",
    );
    t.file("game/F1Manager24/Content/Paks/global.utoc", b"stock toc");
    t.0.join("game")
}

fn wanted(t: &Tree, name: &str, bytes: &[u8]) -> applied::Wanted {
    applied::Wanted {
        name: name.into(),
        src: t.file(&format!("build/{name}"), bytes),
    }
}

#[test]
fn a_rebuild_under_renamed_sets_takes_the_old_names_out() {
    let t = Tree::new("rename");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let old = vec![
        wanted(&t, "zzzz_swofty_2_x_P.pak", b"old"),
        wanted(&t, "zzzz_swofty_3_y_1_P.pak", b"old y"),
    ];
    applied::apply(&store, &game, &mods, &old, "before").unwrap();
    assert!(mods.join("zzzz_swofty_2_x_P.pak").is_file());
    let new = vec![
        wanted(&t, "zzzz_swofty_002_x_P.pak", b"old"),
        wanted(&t, "zzzz_swofty_003_y_001_P.pak", b"old y"),
    ];
    applied::apply(&store, &game, &mods, &new, "after").unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&mods)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["zzzz_swofty_002_x_P.pak", "zzzz_swofty_003_y_001_P.pak"]);
}

#[test]
fn an_apply_keeps_the_digests_it_read_and_still_sees_a_file_changed_since() {
    let t = Tree::new("apply_digests");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let first = vec![wanted(&t, "zzzz_swofty_P.pak", b"pak one")];
    applied::apply(&store, &game, &mods, &first, "inputs").unwrap();
    assert!(store.dir.join("hashes.json").is_file());
    assert!(
        applied::apply(&store, &game, &mods, &first, "inputs")
            .unwrap()
            .is_empty()
    );
    std::fs::write(mods.join("zzzz_swofty_P.pak"), b"someone else's pak").unwrap();
    let err = applied::apply(&store, &game, &mods, &first, "inputs").unwrap_err();
    assert!(
        err.to_string().contains("isn't a file the launcher placed"),
        "{err}"
    );
}

#[test]
fn apply_places_the_build_keeps_it_and_restore_leaves_the_copy_as_it_was() {
    let t = Tree::new("apply");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let stock = snapshot(&game);
    let mods = applied::mods_dir(&game);
    let first = vec![
        wanted(&t, "zzzz_swofty_P.pak", b"pak one"),
        wanted(&t, "zzzz_swofty_P.utoc", b"toc one"),
    ];
    let lines = applied::apply(&store, &game, &mods, &first, "inputs one").unwrap();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(std::fs::read(mods.join("zzzz_swofty_P.pak")).unwrap(), b"pak one");
    assert!(!store.dir.join(applied::APPLYING_FILE).exists());
    let record = applied::Applied::read(&store).unwrap();
    assert_eq!(record.inputs, "inputs one");
    assert_eq!(record.files.len(), 2);

    assert!(
        applied::apply(&store, &game, &mods, &first, "inputs one")
            .unwrap()
            .is_empty()
    );

    let second = vec![wanted(&t, "zzzz_swofty_P.pak", b"pak two")];
    let lines = applied::apply(&store, &game, &mods, &second, "inputs two").unwrap();
    assert!(lines.iter().any(|l| l.starts_with("replaced")), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.starts_with("took") && l.contains("utoc")),
        "{lines:?}"
    );
    assert_eq!(std::fs::read(mods.join("zzzz_swofty_P.pak")).unwrap(), b"pak two");
    assert!(!mods.join("zzzz_swofty_P.utoc").exists());
    let names: Vec<String> = std::fs::read_dir(&mods)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["zzzz_swofty_P.pak"]);

    let lines = applied::restore(&store, "inputs two").unwrap();
    assert!(lines.iter().any(|l| l.contains("removed the empty")), "{lines:?}");
    assert_eq!(snapshot(&game), stock);
    assert!(!mods.exists());
    let record = applied::Applied::read(&store).unwrap();
    assert!(record.files.is_empty());
    assert_eq!(record.inputs, "inputs two");
}

#[test]
fn a_file_in_mods_the_launcher_did_not_place_is_never_replaced_and_one_the_player_changed_is_kept() {
    let t = Tree::new("players");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    t.file("game/F1Manager24/Content/Paks/~mods/mod_P.pak", b"someone else's");
    let e = applied::apply(&store, &game, &mods, &[wanted(&t, "mod_P.pak", b"ours")], "i")
        .unwrap_err()
        .to_string();
    assert!(e.contains("isn't a file the launcher placed"), "{e}");
    assert_eq!(std::fs::read(mods.join("mod_P.pak")).unwrap(), b"someone else's");
    std::fs::remove_file(mods.join("mod_P.pak")).unwrap();

    applied::apply(
        &store,
        &game,
        &mods,
        &[wanted(&t, "zzzz_swofty_P.pak", b"ours")],
        "i",
    )
    .unwrap();
    std::fs::write(mods.join("zzzz_swofty_P.pak"), b"the player's now").unwrap();
    let lines = applied::restore(&store, "i").unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l.contains("changed since the launcher placed it")),
        "{lines:?}"
    );
    assert!(!mods.join("zzzz_swofty_P.pak").exists());
    assert_eq!(
        std::fs::read(mods.join("swofty-changed-zzzz_swofty_P.pak.kept")).unwrap(),
        b"the player's now"
    );
    assert!(
        game.join("F1Manager24/Content/Paks/pakchunk0-Windows.pak")
            .is_file()
    );
}

#[test]
fn a_placed_pak_that_changed_stays_while_it_is_wanted_and_is_kept_unloaded_after() {
    let t = Tree::new("changed-kept");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let both = vec![
        wanted(&t, "zzzz_swofty_P.pak", b"pak one"),
        wanted(&t, "zzzz_swofty_P.utoc", b"toc one"),
    ];
    applied::apply(&store, &game, &mods, &both, "a").unwrap();
    std::fs::write(mods.join("zzzz_swofty_P.utoc"), b"the player's").unwrap();

    let e = applied::apply(&store, &game, &mods, &both, "b")
        .unwrap_err()
        .to_string();
    assert!(e.contains("isn't a file the launcher placed"), "{e}");
    assert_eq!(
        std::fs::read(mods.join("zzzz_swofty_P.utoc")).unwrap(),
        b"the player's"
    );

    let lines = applied::apply(&store, &game, &mods, &both[..1], "c").unwrap();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("kept") && lines[0].contains("changed since"),
        "{lines:?}"
    );
    assert!(!mods.join("zzzz_swofty_P.utoc").exists());
    assert_eq!(
        std::fs::read(mods.join("swofty-changed-zzzz_swofty_P.utoc.kept")).unwrap(),
        b"the player's"
    );
    let record = applied::Applied::read(&store).unwrap();
    assert_eq!(record.files.len(), 1, "{record:?}");
    applied::apply(&store, &game, &mods, &both, "d").unwrap();
    assert_eq!(
        std::fs::read(mods.join("zzzz_swofty_P.utoc")).unwrap(),
        b"toc one"
    );
}

#[test]
fn no_part_of_a_season_another_launcher_changed_stays_loadable_when_it_is_turned_off() {
    for restore in [false, true] {
        let t = Tree::new(if restore {
            "half-set-restore"
        } else {
            "half-set-apply"
        });
        let store = addons::Store::new(&t.0.join("data"));
        let game = game(&t);
        let mods = applied::mods_dir(&game);
        let season = [
            wanted(&t, "zzzz_swofty_P.pak", b"merged"),
            wanted(&t, "zzzz_swofty_a.b_50_P.pak", b"skeleton"),
            wanted(&t, "zzzz_swofty_a.b_51_P.pak", b"chassis"),
        ];
        applied::apply(&store, &game, &mods, &season, "season").unwrap();
        std::fs::write(mods.join("zzzz_swofty_a.b_51_P.pak"), b"chassis two").unwrap();
        if restore {
            applied::restore(&store, "off").unwrap();
        } else {
            applied::apply(&store, &game, &mods, &season[..1], "off").unwrap();
        }
        let mut names: Vec<String> = std::fs::read_dir(&mods)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let kept = "swofty-changed-zzzz_swofty_a.b_51_P.pak.kept";
        let want: &[&str] = if restore {
            &[kept]
        } else {
            &[kept, "zzzz_swofty_P.pak"]
        };
        assert_eq!(names, want);
        assert_eq!(std::fs::read(mods.join(kept)).unwrap(), b"chassis two");
        let record = applied::Applied::read(&store).unwrap();
        assert!(
            record.files.iter().all(|f| f.name == "zzzz_swofty_P.pak"),
            "{record:?}"
        );
    }
}

#[test]
fn an_older_copy_of_ours_on_disk_is_replaced_by_the_next_apply_and_not_called_foreign() {
    let t = Tree::new("older-ours");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let pak = |bytes: &[u8]| vec![wanted(&t, "zzzz_swofty_P.pak", bytes)];
    applied::apply(&store, &game, &mods, &pak(b"pak one"), "a").unwrap();
    applied::apply(&store, &game, &mods, &pak(b"pak two"), "b").unwrap();
    std::fs::write(mods.join("zzzz_swofty_P.pak"), b"pak one").unwrap();

    let foreign = applied::foreign(&store, &game, &mods, &pak(b"pak two")).unwrap();
    assert!(foreign.is_empty(), "{foreign:?}");
    let lines = applied::apply(&store, &game, &mods, &pak(b"pak two"), "c").unwrap();
    assert!(lines.iter().any(|l| l.starts_with("replaced")), "{lines:?}");
    assert_eq!(std::fs::read(mods.join("zzzz_swofty_P.pak")).unwrap(), b"pak two");
}

#[test]
fn an_apply_cut_short_is_settled_and_finished_by_the_next_one() {
    let t = Tree::new("settle");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let one = wanted(&t, "zzzz_swofty_P.pak", b"pak one");
    applied::apply(&store, &game, &mods, std::slice::from_ref(&one), "one").unwrap();
    let sha = |b: &[u8]| crate::game_folder::baseline::sha256_bytes(b);
    t.file(
        "data/games/f1_manager_24/applying.json",
        serde_json::json!({
            "game_dir": game,
            "put": [
                { "name": "zzzz_swofty_P.pak", "sha256": sha(b"pak two") },
                { "name": "zzzz_swofty_P.ucas", "sha256": sha(b"cas two") },
            ],
            "take": [],
        })
        .to_string()
        .as_bytes(),
    );
    t.file(
        "game/F1Manager24/Content/Paks/~mods/zzzz_swofty_P.ucas",
        b"cas two",
    );
    t.file(
        "game/F1Manager24/Content/Paks/~mods/zzzz_swofty_P.pak.swofty-part",
        b"pak t",
    );
    let lines = applied::settle(&store);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(!store.dir.join(applied::APPLYING_FILE).exists());
    assert!(!mods.join("zzzz_swofty_P.pak.swofty-part").exists());
    let record = applied::Applied::read(&store).unwrap();
    assert_eq!(record.inputs, "");
    let mut names: Vec<&str> = record.files.iter().map(|f| f.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["zzzz_swofty_P.pak", "zzzz_swofty_P.ucas"]);

    applied::apply(
        &store,
        &game,
        &mods,
        &[wanted(&t, "zzzz_swofty_P.pak", b"pak two")],
        "two",
    )
    .unwrap();
    assert!(!mods.join("zzzz_swofty_P.ucas").exists());
    assert_eq!(std::fs::read(mods.join("zzzz_swofty_P.pak")).unwrap(), b"pak two");
}

#[test]
fn files_placed_in_another_copy_come_out_of_it_when_play_moves_to_a_new_one() {
    let t = Tree::new("moved");
    let store = addons::Store::new(&t.0.join("data"));
    let old = game(&t);
    let new = t.0.join("other");
    t.file("other/F1Manager24/Content/Paks/global.utoc", b"stock toc");
    let p = [wanted(&t, "zzzz_swofty_P.pak", b"p")];
    applied::apply(&store, &old, &applied::mods_dir(&old), &p, "a").unwrap();
    applied::apply(&store, &new, &applied::mods_dir(&new), &p, "b").unwrap();
    assert!(!applied::mods_dir(&old).exists());
    assert!(applied::mods_dir(&new).join("zzzz_swofty_P.pak").is_file());
}

#[test]
fn the_players_own_paks_are_listed_apart_from_the_games_and_the_launchers() {
    let t = Tree::new("own-paks");
    let game = game(&t);
    t.file("game/F1Manager24/Content/Paks/~mods/zzzz_swofty_P.pak", b"ours");
    t.file("game/F1Manager24/Content/Paks/~mods/community_P.pak", b"theirs");
    t.file("game/F1Manager24/Content/Paks/SepangReplaceBahrain_P.utoc", b"x");
    t.file("game/F1Manager24/Content/Paks/mods/broadcast_P.pak", b"x");
    t.file(
        "game/F1Manager24/Content/Paks/mods/._broadcast_P.pak",
        b"\0\x05\x16\x07",
    );
    let ours = applied::Applied {
        game_dir: game.clone(),
        dir: applied::mods_dir(&game),
        files: vec![applied::File {
            name: "zzzz_swofty_P.pak".into(),
            sha256: "ab".into(),
        }],
        inputs: String::new(),
        past: Vec::new(),
    };
    assert_eq!(
        applied::players_paks(&game, Some(&ours)),
        [
            "SepangReplaceBahrain_P.utoc",
            "mods/broadcast_P.pak",
            "~mods/community_P.pak"
        ]
    );
}

#[test]
fn the_game_play_follows_is_its_own_exe_started_since_the_request() {
    use play::{Running, inner_command, started_game};
    assert!(inner_command(
        r"Z:\games\F1 Manager 2024\F1Manager24\Binaries\Win64\F1Manager24.exe F1Manager24"
    ));
    assert!(!inner_command(r"Z:\games\F1 Manager 2024\F1Manager24.exe"));
    let since = std::time::SystemTime::now();
    let old = since - std::time::Duration::from_secs(60);
    let running = [
        Running {
            pid: 1,
            inner: false,
            started: Some(since),
        },
        Running {
            pid: 2,
            inner: true,
            started: Some(old),
        },
        Running {
            pid: 3,
            inner: true,
            started: Some(since),
        },
    ];
    assert_eq!(started_game(&running, since), Some(3));
    assert_eq!(started_game(&running[..2], since), None);
}

#[derive(Default)]
struct FakeHost {
    asked: Vec<String>,
    running: Vec<play::Running>,
    starts: Vec<play::Running>,
    shows_after: std::time::Duration,
    launching: bool,
    launched: Option<std::time::Instant>,
    heroic_open: bool,
    /// When the open Heroic started; none for one that ran all along.
    heroic_since: Option<std::time::SystemTime>,
    room: bool,
}

impl play::Host for FakeHost {
    fn running(&mut self) -> Vec<play::Running> {
        match self.launched {
            Some(at) if at.elapsed() < self.shows_after => Vec::new(),
            _ => self.running.clone(),
        }
    }

    fn launching(&mut self) -> bool {
        self.launching
    }

    fn heroic_open(&mut self) -> bool {
        self.heroic_open
    }

    fn heroic_open_since_before(&mut self, time: std::time::SystemTime) -> bool {
        self.heroic_open && self.heroic_since.is_none_or(|since| since < time)
    }

    fn room_waits(&mut self) -> bool {
        self.room
    }

    fn bring_up(
        &mut self,
        _install: &crate::platform::steam::GameInstall,
        _start_store: bool,
        _note: crate::games::Note<'_>,
    ) -> crate::Result<()> {
        self.asked.push("bring up".into());
        Ok(())
    }

    fn applaunch(
        &mut self,
        install: &crate::platform::steam::GameInstall,
        args: &[String],
    ) -> crate::Result<()> {
        self.asked
            .push(format!("applaunch {} {}", install.dir.display(), args.join(" ")));
        self.running = std::mem::take(&mut self.starts);
        self.launched = Some(std::time::Instant::now());
        Ok(())
    }

    fn open_uri(&mut self, uri: &str) -> crate::Result<()> {
        self.asked.push(format!("open {uri}"));
        self.running = std::mem::take(&mut self.starts);
        self.launched = Some(std::time::Instant::now());
        Ok(())
    }

    fn spawn(&mut self, game_dir: &Path) -> crate::Result<()> {
        self.asked.push(format!("spawn {}", game_dir.display()));
        self.running = std::mem::take(&mut self.starts);
        Ok(())
    }

    fn wait(&self) -> crate::platform::steam::client::Wait {
        crate::platform::steam::client::Wait {
            timeout: std::time::Duration::from_millis(300),
            poll: std::time::Duration::from_millis(10),
        }
    }
}

#[test]
fn play_applies_writes_the_session_asks_steam_and_follows_the_games_own_exe() {
    let t = Tree::new("play");
    let data = t.0.join("data");
    let game = game(&t);
    let store = addons::Store::new(&data);
    store
        .install_folder(&ui_addon(&t, "src/o", "a.ui", "f1_manager_24"), None)
        .unwrap();
    let install = crate::platform::steam::GameInstall {
        steam_root: t.0.join("steam"),
        library: t.0.join("steam"),
        dir: game.clone(),
        build_id: Some(17_356_935),
        compatdata: None,
    };
    let mut host = FakeHost {
        asked: Vec::new(),
        running: Vec::new(),
        starts: vec![
            play::Running {
                pid: 41,
                inner: false,
                started: Some(std::time::SystemTime::now()),
            },
            play::Running {
                pid: 42,
                inner: true,
                started: Some(std::time::SystemTime::now() + std::time::Duration::from_secs(1)),
            },
        ],
        ..FakeHost::default()
    };
    let mut notes = Vec::new();
    let started = play::start_with(
        &data,
        &game,
        &play::Route::Steam(install),
        true,
        &mut host,
        &mut |n| notes.push(format!("{n:?}")),
    )
    .unwrap();
    assert_eq!(
        host.asked,
        [
            "bring up".to_owned(),
            format!(
                "applaunch {} {}",
                game.display(),
                play::steam_args(cfg!(target_os = "linux"), &[]).join(" ")
            )
        ]
    );
    assert_eq!(started.pid(), 42);
    assert_eq!(started.exe, game.join(play::INNER_EXE));
    assert!(started.placed.is_empty() && started.record.is_none());
    let session: play::Session = crate::read_json(&started.session.join(play::SESSION_FILE)).unwrap();
    assert_eq!(session.addons, ["a.ui 1.0.0"]);
    assert_eq!(session.game_dir, game);
    assert!(applied::Applied::read(&store).is_some());

    let e = play::start_with(&data, &game, &play::Route::Direct, true, &mut host, &mut |_| {})
        .unwrap_err()
        .to_string();
    assert!(e.contains("already running (pid 41)"), "{e}");
}

#[test]
fn play_refuses_a_build_that_left_records_out_and_the_swofty_card_says_why_before_play() {
    use crate::games::Addons as _;
    let t = Tree::new("play-refuses");
    let data = t.0.join("data");
    let game = game(&t);
    let stock = snapshot(&game);
    let src = ui_addon(&t, "src/o", "a.ui", "f1_manager_24");
    t.file(
        "src/o/registry/broken.json",
        serde_json::json!({ "records": [
            { "registry": "nope", "key": "x", "data": {} },
            { "registry": "option", "key": "big", "data": { "type": "slider", "default": 1 } }
        ] })
        .to_string()
        .as_bytes(),
    );
    let store = addons::Store::new(&data);
    store.install_folder(&src, None).unwrap();

    let problems = SHELF.core_problems(&data);
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert_eq!(
        problems[0],
        "a.ui: registry/broken.json: nope x is left out: this launcher doesn't know the nope registry"
    );
    assert!(
        problems[1].starts_with("a.ui: registry/broken.json: option big is left out"),
        "{problems:?}"
    );
    assert_eq!(
        problems[2],
        "Turn off Addon a.ui in the Library to play without it."
    );

    let mut host = FakeHost::default();
    let e = play::start_with(&data, &game, &play::Route::Direct, true, &mut host, &mut |_| {})
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("isn't whole, so nothing was placed in the game"),
        "{e}"
    );
    assert!(e.contains(&problems[0]) && e.contains(&problems[1]), "{e}");
    assert!(e.ends_with(&format!(". {}", problems[2])), "{e}");
    assert!(
        host.asked.is_empty() && host.launched.is_none(),
        "{:?}",
        host.asked
    );
    assert!(applied::Applied::read(&store).is_none());
    assert_eq!(snapshot(&game), stock);

    let lines = play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("isn't whole") && l.contains(&problems[0])),
        "{lines:?}"
    );
    assert!(applied::Applied::read(&store).is_none());

    std::fs::remove_file(data.join("games/f1_manager_24/addons/a.ui/registry/broken.json")).unwrap();
    assert!(SHELF.core_problems(&data).is_empty());
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    assert!(applied::Applied::read(&store).is_some());
}

#[test]
fn play_asks_steam_for_d3d12_on_linux_unless_the_players_launch_options_choose() {
    assert_eq!(play::steam_args(true, &[]), ["-dx12"]);
    assert_eq!(
        play::steam_args(true, &["gamemoderun %command%".into()]),
        ["-dx12"]
    );
    assert!(play::steam_args(true, &["%command% -dx11".into()]).is_empty());
    assert!(play::steam_args(true, &["PROTON_LOG=1 %command% -D3D12".into()]).is_empty());
    assert!(play::steam_args(true, &["".into(), "%command% --vulkan".into()]).is_empty());
    assert!(play::steam_args(false, &[]).is_empty());
}

#[test]
fn a_game_that_never_starts_gives_up_in_time() {
    let t = Tree::new("never");
    let data = t.0.join("data");
    let game = game(&t);
    let mut host = FakeHost {
        asked: Vec::new(),
        running: Vec::new(),
        starts: Vec::new(),
        ..FakeHost::default()
    };
    let e = play::start_with(&data, &game, &play::Route::Direct, true, &mut host, &mut |_| {})
        .unwrap_err()
        .to_string();
    assert!(e.contains("didn't start within"), "{e}");
    assert_eq!(host.asked, [format!("spawn {}", game.display())]);
}

fn steam_install(t: &Tree, game: &Path) -> crate::platform::steam::GameInstall {
    crate::platform::steam::GameInstall {
        steam_root: t.0.join("steam"),
        library: t.0.join("steam"),
        dir: game.to_path_buf(),
        build_id: Some(17_356_935),
        compatdata: None,
    }
}

fn late_game(shows_after_ms: u64, launching: bool) -> FakeHost {
    FakeHost {
        starts: vec![play::Running {
            pid: 42,
            inner: true,
            started: Some(std::time::SystemTime::now() + std::time::Duration::from_secs(1)),
        }],
        shows_after: std::time::Duration::from_millis(shows_after_ms),
        launching,
        ..FakeHost::default()
    }
}

#[test]
fn an_epic_start_gets_as_long_as_a_steam_one_only_while_a_room_waits_for_it() {
    let t = Tree::new("epic-late");
    let data = t.0.join("data");
    let game = game(&t);
    let route = play::Route::Epic(epic_app("ns", "item", "app"));
    let e = play::start_with(
        &data,
        &game,
        &route,
        true,
        &mut late_game(500, false),
        &mut |_| {},
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("didn't start within 0 s"), "{e}");

    let mut host = late_game(500, false);
    host.room = true;
    let started = play::start_with(&data, &game, &route, true, &mut host, &mut |_| {}).unwrap();
    assert_eq!(started.pid(), 42);

    let asked = std::time::Instant::now();
    let mut host = late_game(60_000, false);
    host.room = true;
    let e = play::start_with(&data, &game, &route, true, &mut host, &mut |_| {})
        .unwrap_err()
        .to_string();
    assert!(e.contains("didn't start within"), "{e}");
    assert!(
        asked.elapsed() >= std::time::Duration::from_millis(900),
        "{:?}",
        asked.elapsed()
    );
}

#[test]
fn play_keeps_waiting_while_steam_is_still_starting_the_game_up_to_three_times_as_long() {
    let t = Tree::new("launching");
    let data = t.0.join("data");
    let game = game(&t);
    let route = play::Route::Steam(steam_install(&t, &game));
    let mut notes = Vec::new();
    let mut host = late_game(500, true);
    let started = play::start_with(&data, &game, &route, true, &mut host, &mut |n| {
        notes.push(format!("{n:?}"))
    })
    .unwrap();
    assert_eq!(started.pid(), 42);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("Steam is still starting F1 Manager 2024")),
        "{notes:?}"
    );

    let mut host = late_game(500, false);
    let e = play::start_with(&data, &game, &route, true, &mut host, &mut |_| {})
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("didn't start within 0 s; if it starts later the launcher follows it"),
        "{e}"
    );

    let asked = std::time::Instant::now();
    let mut host = late_game(60_000, true);
    let e = play::start_with(&data, &game, &route, true, &mut host, &mut |_| {})
        .unwrap_err()
        .to_string();
    assert!(e.contains("didn't start within"), "{e}");
    assert!(
        asked.elapsed() >= std::time::Duration::from_millis(900),
        "{:?}",
        asked.elapsed()
    );
}

#[test]
fn a_game_that_starts_after_play_gave_up_is_followed_with_that_plays_session() {
    let t = Tree::new("follow");
    let data = t.0.join("data");
    let game = game(&t);
    let pressed = std::time::SystemTime::now();
    let mut host = late_game(60_000, false);
    play::start_with(
        &data,
        &game,
        &play::Route::Steam(steam_install(&t, &game)),
        true,
        &mut host,
        &mut |_| {},
    )
    .unwrap_err();
    let late = [
        play::Running {
            pid: 41,
            inner: false,
            started: Some(std::time::SystemTime::now()),
        },
        play::Running {
            pid: 42,
            inner: true,
            started: Some(std::time::SystemTime::now()),
        },
    ];
    assert!(play::follow_with(&data, &game, pressed, &late[..1]).is_none());
    let followed = play::follow_with(&data, &game, pressed, &late).unwrap();
    assert_eq!(followed.pid(), 42);
    assert_eq!(followed.exe, game.join(play::INNER_EXE));
    assert!(followed.placed.is_empty() && followed.record.is_none());
    let session: play::Session = crate::read_json(&followed.session.join(play::SESSION_FILE)).unwrap();
    assert_eq!(session.game_dir, game);

    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
    assert!(play::follow_with(&data, &game, later, &late).is_none());
    assert!(play::follow_with(&data, &t.0.join("other"), pressed, &late).is_none());
}

#[test]
fn tidy_applies_when_the_addons_change_and_waits_while_the_game_runs() {
    let t = Tree::new("tidy");
    let data = t.0.join("data");
    let game = game(&t);
    let store = addons::Store::new(&data);
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    let alone = applied::Applied::read(&store).unwrap();
    assert!(!alone.files.is_empty());
    assert!(play::tidy_with(&data, &idle, Some(&game), Place::Mods).is_empty());
    store
        .install_folder(&ui_addon(&t, "src/o", "a.ui", "f1_manager_24"), None)
        .unwrap();
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    let first = applied::Applied::read(&store).unwrap();
    assert_eq!(first.game_dir, game);
    assert_ne!(first.inputs, alone.inputs);
    let busy = [play::Running {
        pid: 9,
        inner: true,
        started: None,
    }];
    store.set_enabled("a.ui", false).unwrap();
    play::tidy_with(&data, &|| busy.to_vec(), Some(&game), Place::Mods);
    assert_eq!(applied::Applied::read(&store).unwrap(), first);
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    let after = applied::Applied::read(&store).unwrap();
    assert_eq!(after.inputs, alone.inputs);
    let names = |a: &applied::Applied| a.files.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&after), names(&alone));
    assert!(play::tidy_with(&data, &idle, Some(&game), Place::Mods).is_empty());
}

#[test]
fn a_tidy_stopped_mid_build_rebuilds_even_after_the_change_is_taken_back() {
    let t = Tree::new("tidy-taken-back");
    let data = t.0.join("data");
    let game = game(&t);
    let store = addons::Store::new(&data);
    let tidy = || play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    let built = || build::saved(&build::build_dir(&data));
    tidy();
    let applied = applied::Applied::read(&store).unwrap();
    assert!(built().is_some());
    store
        .install_folder(&ui_addon(&t, "src/o", "a.ui", "f1_manager_24"), None)
        .unwrap();
    play::CHANGE_AFTER.set(Some(3));
    let yielding = play::yielding();
    assert!(tidy().iter().any(|l| l == play::GAVE_WAY));
    drop(yielding);
    play::CHANGE_AFTER.set(None);
    assert!(built().is_none());
    store.set_enabled("a.ui", false).unwrap();
    let launcher = crate::updates::release::current_version().to_string();
    assert_eq!(
        addons::inputs(&store, &game, &applied.dir, &launcher),
        applied.inputs
    );
    tidy();
    assert!(built().is_some());
}

#[test]
fn the_build_play_starts_does_not_give_way() {
    let t = Tree::new("play-no-yield");
    let data = t.0.join("data");
    let game = game(&t);
    play::CHANGE_AFTER.set(Some(0));
    play::apply_into(&data, &game, &applied::mods_dir(&game)).unwrap();
    let yielding = play::yielding();
    addons::Store::new(&data)
        .install_folder(&ui_addon(&t, "src/o", "a.ui", "f1_manager_24"), None)
        .unwrap();
    let stopped = play::apply_into(&data, &game, &applied::mods_dir(&game)).unwrap_err();
    assert_eq!(stopped.to_string(), play::GAVE_WAY);
    drop(yielding);
    play::CHANGE_AFTER.set(None);
}

#[test]
fn a_held_tidy_leaves_the_rebuild_for_later_but_still_takes_the_files_out_for_vanilla() {
    let t = Tree::new("tidy-held");
    let data = t.0.join("data");
    let game = game(&t);
    let store = addons::Store::new(&data);
    let held = || play::tidy_holding(&data, &idle, Some(&game), Place::Mods, true);
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    let alone = applied::Applied::read(&store).unwrap();
    store
        .install_folder(&ui_addon(&t, "src/o", "a.ui", "f1_manager_24"), None)
        .unwrap();
    held();
    assert_eq!(applied::Applied::read(&store).unwrap(), alone);
    store.switch_profile("vanilla").unwrap();
    held();
    assert!(applied::Applied::read(&store).unwrap().files.is_empty());
}

#[test]
fn tidy_leaves_the_files_while_another_launcher_process_starts_the_game() {
    let t = Tree::new("tidy-starting");
    let data = t.0.join("data");
    let game = game(&t);
    let store = addons::Store::new(&data);
    let file = data.join(addons::GAME_DIR).join(play::STARTING_FILE);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let now = crate::catalog::now_secs();
    let other = std::process::id() + 1;
    std::fs::write(&file, format!("{other} {}", now + 60)).unwrap();
    assert!(play::tidy_with(&data, &idle, Some(&game), Place::Mods).is_empty());
    assert!(
        applied::Applied::read(&store).is_none(),
        "nothing was placed under a live marker"
    );
    std::fs::write(&file, format!("{other} {}", now - 5)).unwrap();
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    assert!(
        applied::Applied::read(&store).is_some(),
        "an expired marker no longer holds it back"
    );
}

#[test]
fn the_cores_startup_intro_is_placed_by_default_with_no_addons() {
    let t = Tree::new("core-alone");
    let data = t.0.join("data");
    let game = game(&t);
    let stock = snapshot(&game);
    let store = addons::Store::new(&data);
    assert!(store.on().is_empty());
    let mods = applied::mods_dir(&game);
    let dry = play::dry_run(&data, &game, Default::default()).unwrap();
    assert!(dry.iter().any(|l| l.starts_with("place ")), "{dry:?}");
    let lines = play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    assert!(
        lines
            .iter()
            .any(|l| l == "movie startup: the Swofty startup intro"),
        "{lines:?}"
    );
    let placed = applied::Applied::read(&store).unwrap();
    assert!(!placed.files.is_empty() && placed.files.iter().all(|f| mods.join(&f.name).is_file()));
    assert!(play::tidy_with(&data, &idle, Some(&game), Place::Mods).is_empty());

    use crate::games::Addons;
    SHELF
        .set_core_option(&data, "startup_intro", false.into())
        .unwrap();
    let lines = play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    assert!(!lines.iter().any(|l| l.contains("Swofty startup intro")));
    let updated = applied::Applied::read(&store).unwrap();
    assert_ne!(placed.inputs, updated.inputs);
    let pak = updated.files.iter().find(|f| f.name.ends_with(".pak")).unwrap();
    let file = std::fs::File::open(mods.join(&pak.name)).unwrap();
    let reader = swofty_formats::unreal::pak::PakReader::new(file, None).unwrap();
    assert!(
        !reader
            .entries()
            .iter()
            .any(|e| e.path.starts_with("F1Manager24/Content/Movies/Title/"))
    );
    drop(reader);
    assert!(play::tidy_with(&data, &idle, Some(&game), Place::Mods).is_empty());

    applied::restore(&store, "i").unwrap();
    assert!(applied::Applied::read(&store).unwrap().files.is_empty());
    assert_eq!(snapshot(&game), stock);
}

#[test]
fn the_core_exposes_and_validates_the_startup_intro_toggle() {
    use crate::games::Addons;
    let t = Tree::new("core-options");
    let data = t.0.join("data");
    let options = SHELF.core_options(&data);
    let intro = options.iter().find(|o| o.id == "startup_intro").unwrap();
    assert!(!intro.hidden);
    assert_eq!(intro.value, true);
    assert_eq!(intro.default, true);
    SHELF
        .set_core_option(&data, "startup_intro", false.into())
        .unwrap();
    assert!(
        SHELF
            .set_core_option(&data, "startup_intro", "yes".into())
            .is_err()
    );
    assert!(SHELF.set_core_option(&data, "unknown", true.into()).is_err());
    assert_eq!(SHELF.core_options(&data)[0].value, false);
}

#[test]
fn an_addons_options_come_from_its_manifest_and_its_option_records_and_set_where_the_build_reads_them() {
    use crate::games::Addons;
    let t = Tree::new("addon-options");
    let data = t.0.join("data");
    let src = ui_addon(&t, "src/o", "a.opts", "f1_manager_24");
    t.file(
        "src/o/registry/options.json",
        serde_json::json!({ "records": [
            { "registry": "option", "key": "tower", "data": {
                "type": "toggle", "label": "Timing Tower", "description": "The tower.", "default": true } },
            { "registry": "option", "key": "corner", "data": {
                "type": "choice", "label": "Corner", "default": "left",
                "values": [{ "value": "left", "label": "Left" }, "right"] } },
            { "registry": "option", "key": "size", "data": { "type": "toggle", "default": false } },
            { "registry": "option", "layer": "b.other/size", "data": { "default": 9 } },
            { "registry": "ui.element", "key": "race.timing_tower", "data": { "mode": "hide" } }
        ] })
        .to_string()
        .as_bytes(),
    );
    let store = addons::Store::new(&data);
    store.install_folder(&src, None).unwrap();
    let listed = |data: &Path| -> Vec<(String, serde_json::Value)> {
        SHELF
            .addon_options(data, "a.opts")
            .into_iter()
            .map(|o| (o.id, o.value))
            .collect()
    };
    assert_eq!(
        listed(&data),
        [
            ("size".to_owned(), 2.into()),
            ("tower".to_owned(), true.into()),
            ("corner".to_owned(), "left".into())
        ]
    );
    let tower = SHELF
        .addon_options(&data, "a.opts")
        .into_iter()
        .find(|o| o.id == "tower")
        .unwrap();
    assert_eq!(
        (tower.label.as_str(), tower.description.as_deref()),
        ("Timing Tower", Some("The tower."))
    );

    SHELF
        .set_addon_option(&data, "a.opts", "tower", false.into())
        .unwrap();
    SHELF
        .set_addon_option(&data, "a.opts", "corner", "right".into())
        .unwrap();
    assert_eq!(
        listed(&data)[1..],
        [
            ("tower".to_owned(), false.into()),
            ("corner".to_owned(), "right".into())
        ]
    );
    let a = store.on().remove(0);
    let values = addons::options(&store, &a);
    assert_eq!(
        (&values["tower"], &values["corner"], &values["size"]),
        (&false.into(), &"right".into(), &2.into())
    );

    assert!(
        SHELF
            .set_addon_option(&data, "a.opts", "corner", "middle".into())
            .is_err()
    );
    assert!(
        SHELF
            .set_addon_option(&data, "a.opts", "tower", "off".into())
            .is_err()
    );
    let e = SHELF
        .set_addon_option(&data, "a.opts", "nope", true.into())
        .unwrap_err()
        .to_string();
    assert!(e.contains("a.opts has no option nope"), "{e}");
    assert!(SHELF.addon_options(&data, "b.missing").is_empty());
    assert_eq!(listed(&data)[2], ("corner".to_owned(), "right".into()));
}

#[test]
fn the_listing_has_the_last_builds_conflicts_and_a_pick_is_kept_and_changes_the_inputs() {
    use crate::games::{Addons, Conflict, Won};
    let t = Tree::new("conflicts");
    let data = t.0.join("data");
    let game = game(&t);
    let store = addons::Store::new(&data);
    for id in ["a.track", "b.track"] {
        store
            .install_folder(&ui_addon(&t, &format!("src/{id}"), id, "f1_manager_24"), None)
            .unwrap();
    }
    assert!(SHELF.list(&data).conflicts.is_empty());
    t.file(
        "data/games/f1_manager_24/build/built.json",
        serde_json::json!({
            "hash": "h",
            "files": [],
            "lines": [],
            "warnings": [],
            "conflicts": [
                {
                    "registry": "track",
                    "target": "sochi",
                    "addons": ["a.track", "b.track"],
                    "winner": "b.track",
                    "by": "load_order",
                },
                {
                    "registry": "ui.file",
                    "target": "js/common/Main.js",
                    "addons": ["a.track", "b.track"],
                    "winner": "a.track",
                    "by": "pick",
                },
            ],
        })
        .to_string()
        .as_bytes(),
    );
    let track = Conflict {
        registry: "track".into(),
        target: "sochi".into(),
        addons: vec!["a.track".into(), "b.track".into()],
        winner: "b.track".into(),
        by: Won::LoadOrder,
    };
    let file = Conflict {
        registry: "ui.file".into(),
        target: "js/common/Main.js".into(),
        addons: vec!["a.track".into(), "b.track".into()],
        winner: "a.track".into(),
        by: Won::Pick,
    };
    assert_eq!(SHELF.list(&data).conflicts, [track.clone(), file]);
    assert!(track.lost_by("a.track") && !track.lost_by("b.track") && !track.lost_by("c.other"));
    assert_eq!(track.key(), "track/sochi");

    let before = addons::inputs(&store, &game, &applied::mods_dir(&game), "1.0.0");
    SHELF.pick(&data, &track.key(), Some("a.track")).unwrap();
    assert_eq!(
        store.picks().get("track/sochi").map(String::as_str),
        Some("a.track")
    );
    assert_ne!(
        addons::inputs(&store, &game, &applied::mods_dir(&game), "1.0.0"),
        before
    );
    let e = SHELF
        .pick(&data, "track/sochi", Some("c.gone"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("no addon named c.gone"), "{e}");
    SHELF.pick(&data, "track/sochi", None).unwrap();
    assert!(store.picks().is_empty());
}

#[test]
fn moving_play_to_another_folder_takes_the_files_out_of_mods_and_leaves_the_game_folder_as_it_was() {
    let t = Tree::new("saved-paks");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let stock = snapshot(&game);
    let mods = applied::mods_dir(&game);
    let saved = t.0.join("saved/Paks");
    let p = [wanted(&t, "zzzz_swofty_P.pak", b"p")];
    applied::apply(&store, &game, &mods, &p, "a").unwrap();
    assert!(mods.join("zzzz_swofty_P.pak").is_file());

    let lines = applied::apply(&store, &game, &saved, &p, "b").unwrap();
    assert!(lines.iter().any(|l| l.starts_with("took")), "{lines:?}");
    assert_eq!(snapshot(&game), stock);
    assert_eq!(std::fs::read(saved.join("zzzz_swofty_P.pak")).unwrap(), b"p");
    assert_eq!(applied::Applied::read(&store).unwrap().files_dir(), saved);

    let lines = applied::restore(&store, "b").unwrap();
    assert!(lines.iter().any(|l| l.contains("removed the empty")), "{lines:?}");
    assert!(!saved.exists());
    assert_eq!(snapshot(&game), stock);
}

#[test]
fn a_record_from_before_the_folder_was_written_down_is_for_mods() {
    let t = Tree::new("old-record");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    t.file("game/F1Manager24/Content/Paks/~mods/zzzz_swofty_P.pak", b"p");
    t.file(
        "data/games/f1_manager_24/applied.json",
        serde_json::json!({
            "game_dir": game,
            "files": [{
                "name": "zzzz_swofty_P.pak",
                "sha256": crate::game_folder::baseline::sha256_bytes(b"p"),
            }],
            "inputs": "a",
        })
        .to_string()
        .as_bytes(),
    );
    let record = applied::Applied::read(&store).unwrap();
    assert_eq!(record.files_dir(), applied::mods_dir(&game));
    applied::restore(&store, "a").unwrap();
    assert!(!applied::mods_dir(&game).exists());
}

#[cfg(not(windows))]
#[test]
fn the_saved_paks_place_is_in_the_proton_prefix_of_the_copys_library() {
    let game = Path::new("/lib/steamapps/common/F1 Manager 2024");
    assert_eq!(
        Place::Mods.dir(game).unwrap(),
        game.join("F1Manager24/Content/Paks/~mods")
    );
    assert_eq!(
        Place::SavedPaks.dir(game).unwrap(),
        Path::new(
            "/lib/steamapps/compatdata/2591280/pfx/drive_c/users/steamuser/AppData/Local/F1Manager24/Saved/Paks"
        )
    );
}

#[cfg(not(windows))]
#[test]
fn the_players_own_paks_in_the_saved_folder_are_listed_too() {
    let t = Tree::new("saved-own-paks");
    t.file("lib/steamapps/common/F1 Manager 2024/F1Manager24.exe", b"MZ");
    let game = t.0.join("lib/steamapps/common/F1 Manager 2024");
    let paks = Place::SavedPaks.dir(&game).unwrap();
    std::fs::create_dir_all(&paks).unwrap();
    std::fs::write(paks.join("zzzz_swofty_P.pak"), b"ours").unwrap();
    std::fs::write(paks.join("theirs_P.pak"), b"theirs").unwrap();
    let ours = applied::Applied {
        game_dir: game.clone(),
        dir: paks,
        files: vec![applied::File {
            name: "zzzz_swofty_P.pak".into(),
            sha256: "ab".into(),
        }],
        inputs: String::new(),
        past: Vec::new(),
    };
    assert_eq!(
        applied::players_paks(&game, Some(&ours)),
        ["Saved/Paks/theirs_P.pak"]
    );
}

#[test]
fn the_kept_files_say_whether_they_are_outside_the_game_folder() {
    use crate::games::{Launch, Setup};
    let t = Tree::new("kept-where");
    let root = t.0.join("data");
    let store = addons::Store::new(&root);
    let game = game(&t);
    let p = [wanted(&t, "zzzz_swofty_P.pak", b"p")];
    applied::apply(&store, &game, &applied::mods_dir(&game), &p, "a").unwrap();
    assert_eq!(
        Play.made_setup(&root, &game),
        Some(Setup::KeptFiles {
            files: 1,
            outside: false
        })
    );
    applied::apply(&store, &game, &t.0.join("saved/Paks"), &p, "b").unwrap();
    assert_eq!(
        Play.made_setup(&root, &game),
        Some(Setup::KeptFiles {
            files: 1,
            outside: true
        })
    );
    let with_native = [p[0].clone(), wanted(&t, "@win64/version.dll", b"MZ loader")];
    applied::apply(&store, &game, &t.0.join("saved/Paks"), &with_native, "c").unwrap();
    assert_eq!(
        Play.made_setup(&root, &game),
        Some(Setup::KeptFiles {
            files: 2,
            outside: false
        }),
        "native files are in the game folder, so the kept files aren't all outside it"
    );
}

fn dist(t: &Tree) -> PathBuf {
    t.file("dist/version.dll", b"MZ loader");
    t.file("dist/swofty/native/swofty_std.dll", b"MZ core");
    t.0.join("dist")
}

#[test]
fn native_files_are_found_by_env_then_in_the_bundle_beside_bin_then_up_a_checkout() {
    let t = Tree::new("native-dist");
    assert_eq!(
        native::find_dist_for(Some(t.0.join("anywhere")), Some(&t.0.join("x/swofty"))),
        Some(t.0.join("anywhere"))
    );
    let exes = ["swofty", "swofty-launcher", "swofty-launcher.exe"];
    for (i, name) in exes.into_iter().enumerate() {
        let exe = t.file(&format!("bundle{i}/bin/{name}"), b"");
        let bundled = t.0.join(format!("bundle{i}/native/f1_manager_24"));
        t.file(
            &format!("bundle{i}/native/f1_manager_24/version.dll"),
            b"MZ loader",
        );
        assert_eq!(
            native::find_dist_for(None, Some(&exe)),
            None,
            "the loader alone is not the native files"
        );
        t.file(
            &format!("bundle{i}/native/f1_manager_24/swofty/native/swofty_std.dll"),
            b"MZ core",
        );
        assert_eq!(
            native::find_dist_for(None, Some(&exe)),
            Some(bundled.clone()),
            "{name}: native/f1_manager_24 beside bin/, where release.yml packs it"
        );
        assert_eq!(
            native::find_dist_for(Some(PathBuf::new()), Some(&exe)),
            Some(bundled),
            "an empty variable is no variable"
        );
    }
    t.file("repo/native/dist-f1m/version.dll", b"MZ loader");
    t.file("repo/native/dist-f1m/swofty/native/swofty_std.dll", b"MZ core");
    assert_eq!(
        native::find_dist_for(None, Some(&t.0.join("repo/target/debug/swofty"))),
        Some(t.0.join("repo/native/dist-f1m"))
    );
    assert_eq!(native::find_dist_for(None, None), None);
}

fn native_addon(t: &Tree, rel: &str, id: &str, native: serde_json::Value) -> PathBuf {
    t.file(
        &format!("{rel}/swofty.json"),
        serde_json::json!({
            "id": id,
            "name": format!("Addon {id}"),
            "version": "1.0.0",
            "compat": { "game": "f1_manager_24" },
            "kind": ["ui"],
            "native": native,
        })
        .to_string()
        .as_bytes(),
    );
    t.file(
        &format!("{rel}/ui/swofty/addons/{id}/main.js"),
        b"define([], function () {});",
    );
    t.0.join(rel)
}

fn sha(bytes: &[u8]) -> String {
    crate::game_folder::baseline::sha256_bytes(bytes)
}

#[test]
fn an_unknown_native_name_is_a_warning_and_the_listing_carries_the_list() {
    let t = Tree::new("native-manifest");
    let dir = native_addon(
        &t,
        "src/mp",
        "swofty.mp",
        serde_json::json!(["race.read", "teleport"]),
    );
    let m = manifest::Manifest::load(&dir).unwrap();
    assert_eq!(m.native, ["race.read", "teleport"]);
    let warnings = m.warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("\"teleport\""), "{warnings:?}");
    assert_eq!(native::unknown(&["game".into(), "x".into()]), ["x"]);
    let bad = native_addon(&t, "src/bad", "swofty.bad", serde_json::json!("race.read"));
    assert!(
        manifest::Manifest::load(&bad).is_err(),
        "native that is not a list is refused"
    );

    let store = addons::Store::new(&t.0.join("data"));
    store.install_folder(&dir, None).unwrap();
    let on = store.on();
    let listed = crate::games::store::installed(&on[0]);
    assert_eq!(listed.native, ["race.read", "teleport"]);
    let plain = ui_addon(&t, "src/ui", "a.ui", "f1_manager_24");
    let m = manifest::Manifest::load(&plain).unwrap();
    assert!(m.native.is_empty() && m.warnings().is_empty());
    let json = serde_json::to_value(&m).unwrap();
    assert!(json.get("native").is_none(), "an empty list is not written");
}

#[test]
fn arm_json_lists_the_known_capabilities_each_addon_asked_for() {
    let asks = vec![
        (
            "b".to_owned(),
            vec!["race.read".to_owned(), "game".into(), "x".into(), "game".into()],
        ),
        ("a".to_owned(), vec!["race.read".to_owned()]),
        ("c".to_owned(), vec!["x".to_owned()]),
    ];
    let arm = native::arm_of(&asks, "ABCDEF").unwrap();
    assert_eq!(arm.schema, 1);
    assert_eq!(arm.exe_sha256, "abcdef");
    assert_eq!(arm.capabilities, ["game", "race.read"]);
    assert_eq!(
        arm.addons.len(),
        2,
        "an addon with only unknown names is left out"
    );
    assert_eq!(arm.addons["b"], ["game", "race.read"]);
    assert_eq!(arm.addons["a"], ["race.read"]);
    assert!(native::arm_of(&asks[2..], "abc").is_none());
    assert!(native::arm_of(&[], "abc").is_none());
}

#[test]
fn arm_json_lists_the_core_career_script_when_an_addon_asks_for_race_rules() {
    let asks = vec![(
        "swofty.f1m-seasons-2008".to_owned(),
        vec!["race.rules".to_owned()],
    )];
    let arm = native::arm_of(&asks, "abc").unwrap();
    assert_eq!(arm.addons["swofty.std.career"], ["race.rules"]);
    assert_eq!(arm.capabilities, ["race.rules"]);
    let both = vec![
        ("a".to_owned(), vec!["career.looks".to_owned()]),
        ("b".to_owned(), vec!["race.rules".to_owned()]),
    ];
    let arm = native::arm_of(&both, "abc").unwrap();
    assert_eq!(arm.addons["swofty.std.career"], ["career.looks", "race.rules"]);
}

#[test]
fn arm_json_lists_the_core_career_script_when_an_addon_asks_for_career_looks() {
    let asks = vec![("swofty.f1m-cars-2020".to_owned(), vec!["career.looks".to_owned()])];
    let arm = native::arm_of(&asks, "abc").unwrap();
    assert_eq!(arm.addons["swofty.std.career"], ["career.looks"]);
    assert_eq!(arm.addons["swofty.f1m-cars-2020"], ["career.looks"]);
    let other = vec![("a".to_owned(), vec!["race.read".to_owned()])];
    assert!(
        !native::arm_of(&other, "abc")
            .unwrap()
            .addons
            .contains_key("swofty.std.career")
    );
}

#[test]
fn the_build_arms_the_native_files_only_while_an_addon_asks() {
    let t = Tree::new("native-arm");
    let game = game(&t);
    let build_dir = t.0.join("build");
    let dist = dist(&t);
    let staged = build_dir.join("native").join(native::ARM_FILE);
    let asks = vec![(
        "swofty.mp".to_owned(),
        vec!["career.live".to_owned(), "race.read".into(), "teleport".into()],
    )];

    let mut built = build::Built {
        native: asks.clone(),
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, Some(&dist), &mut built).unwrap();
    let names: Vec<&str> = built.files.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "@win64/version.dll",
            "@win64/swofty/native/swofty_std.dll",
            "@win64/swofty/native/arm.json"
        ]
    );
    assert_eq!(built.files[0].src, dist.join("version.dll"));
    assert_eq!(built.files[2].src, staged);
    let arm: native::Arm = crate::read_json(&staged).unwrap();
    assert_eq!(arm.exe_sha256, sha(b"MZ game"));
    assert_eq!(arm.capabilities, ["career.live", "race.read"]);
    assert!(
        built.warnings.iter().any(|w| w.contains("\"teleport\"")),
        "{:?}",
        built.warnings
    );
    assert!(
        !built
            .warnings
            .iter()
            .any(|w| w.contains("not a build Swofty Std native knows")),
        "{:?}",
        built.warnings
    );
    let mut unknown = build::Built {
        native: asks.clone(),
        ..build::Built::default()
    };
    let other = t.0.join("build-unknown");
    native::arm_with(&other, &game, Some(&dist), &mut unknown, build_support::by_sha).unwrap();
    assert!(
        unknown.files.is_empty(),
        "an exe the loader doesn't know gets neither version.dll nor swofty/native"
    );
    assert!(
        !other.join("native").join(native::ARM_FILE).exists(),
        "and no arm.json is left staged"
    );
    assert!(
        unknown
            .warnings
            .iter()
            .any(|w| w.contains("not a build Swofty Std native knows")
                && w.contains("not placed in this copy")),
        "{:?}",
        unknown.warnings
    );
    assert!(
        built
            .lines
            .iter()
            .any(|l| l.starts_with("native: career.live, race.read armed")),
        "{:?}",
        built.lines
    );

    let mut none = build::Built::default();
    arm_known(&build_dir, &game, Some(&dist), &mut none).unwrap();
    assert!(none.files.is_empty() && none.warnings.is_empty());
    assert!(
        !staged.exists(),
        "with no addon asking, arm.json comes out of the build folder"
    );

    let mut missing = build::Built {
        native: asks.clone(),
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, Some(&t.0.join("nowhere")), &mut missing).unwrap();
    assert!(missing.files.is_empty());
    assert!(
        missing.warnings.iter().any(|w| w.contains("not installed")),
        "{:?}",
        missing.warnings
    );
    assert!(!staged.exists());

    std::fs::create_dir_all(native::win64_dir(&game).join("ue4ss/Mods/F1M24OnlineNative")).unwrap();
    let mut clash = build::Built {
        native: asks,
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, Some(&dist), &mut clash).unwrap();
    assert_eq!(clash.files.len(), 3);
    assert!(
        clash
            .warnings
            .iter()
            .any(|w| w.contains("community multiplayer mod")),
        "{:?}",
        clash.warnings
    );
}

#[test]
fn the_exe_hash_is_kept_until_the_exe_changes() {
    let t = Tree::new("native-exe");
    let exe = t.file("game/F1Manager24.exe", b"MZ one");
    let cache = t.0.join("cache");
    assert_eq!(native::exe_sha256(&cache, &exe).unwrap(), sha(b"MZ one"));
    let record = cache.join(native::EXE_HASH_FILE);
    let mut saved: serde_json::Value = crate::read_json(&record).unwrap();
    saved["sha256"] = "kept".into();
    crate::write_json(&record, &saved).unwrap();
    assert_eq!(
        native::exe_sha256(&cache, &exe).unwrap(),
        "kept",
        "an unchanged exe isn't hashed again"
    );
    std::fs::write(&exe, b"MZ two, longer").unwrap();
    assert_eq!(native::exe_sha256(&cache, &exe).unwrap(), sha(b"MZ two, longer"));
}

#[test]
fn native_files_go_beside_the_exe_and_restore_leaves_only_the_games_own_files() {
    let t = Tree::new("native-apply");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let stock = snapshot(&game);
    let win64 = native::win64_dir(&game);
    let saved = t.0.join("saved/Paks");
    let want = vec![
        wanted(&t, "zzzz_swofty_P.pak", b"pak"),
        wanted(&t, "@win64/version.dll", b"MZ loader"),
        wanted(&t, "@win64/swofty/native/swofty_std.dll", b"MZ core"),
        wanted(&t, "@win64/swofty/native/arm.json", b"{}"),
    ];
    let lines = applied::apply(&store, &game, &saved, &want, "i").unwrap();
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert_eq!(std::fs::read(saved.join("zzzz_swofty_P.pak")).unwrap(), b"pak");
    assert_eq!(std::fs::read(win64.join("version.dll")).unwrap(), b"MZ loader");
    assert_eq!(
        std::fs::read(win64.join("swofty/native/arm.json")).unwrap(),
        b"{}"
    );
    assert_eq!(
        applied::target(&game, &saved, "@win64/version.dll"),
        win64.join("version.dll")
    );
    assert!(
        applied::foreign(&store, &game, &saved, &want).unwrap().is_empty(),
        "the launcher's own files are not foreign"
    );
    native::write_grant(
        &game,
        &["race.puppet"],
        Some("room-1"),
        crate::catalog::now_secs(),
        3600,
    )
    .unwrap();

    let lines = applied::apply(&store, &game, &saved, &want[..1], "j").unwrap();
    assert_eq!(
        lines.iter().filter(|l| l.starts_with("took")).count(),
        3,
        "{lines:?}"
    );
    assert!(
        !win64.join("swofty").exists(),
        "the emptied native folders and the grant come out too"
    );
    assert!(win64.join("F1Manager24.exe").is_file());

    applied::apply(&store, &game, &saved, &want, "k").unwrap();
    native::write_grant(&game, &["race.control"], None, crate::catalog::now_secs(), 60).unwrap();
    let lines = applied::restore(&store, "k").unwrap();
    for rel in [
        "version.dll",
        "swofty/native/swofty_std.dll",
        "swofty/native/arm.json",
    ] {
        let path = rel.split('/').fold(win64.clone(), |p, c| p.join(c));
        assert!(
            lines.contains(&format!("took {} out", path.display())),
            "restore names {rel} by its path: {lines:?}"
        );
    }
    assert_eq!(
        snapshot(&game),
        stock,
        "after restore the game folder holds only the game's own files"
    );
    assert!(!saved.exists());

    let src = t.file("build/x", b"x");
    for bad in [
        "@win64/../evil.dll",
        "@win64/a/b/c/d.dll",
        "@win64/",
        "@win64/a//b.dll",
    ] {
        let w = applied::Wanted {
            name: bad.into(),
            src: src.clone(),
        };
        assert!(
            applied::apply(&store, &game, &saved, &[w], "l").is_err(),
            "{bad} is refused"
        );
    }
}

#[test]
fn another_mods_version_dll_is_never_replaced() {
    let t = Tree::new("native-foreign");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let theirs = t.file("game/F1Manager24/Binaries/Win64/version.dll", b"another mod");
    let mods = applied::mods_dir(&game);
    let want = [wanted(&t, "@win64/version.dll", b"MZ loader")];
    assert_eq!(
        applied::foreign(&store, &game, &mods, &want).unwrap(),
        std::slice::from_ref(&theirs)
    );
    let e = applied::apply(&store, &game, &mods, &want, "i")
        .unwrap_err()
        .to_string();
    assert!(e.contains("isn't a file the launcher placed"), "{e}");
    assert!(e.contains(&native::win64_dir(&game).display().to_string()), "{e}");
    assert_eq!(std::fs::read(&theirs).unwrap(), b"another mod");
}

#[test]
fn the_launchers_own_native_files_left_by_a_lost_record_are_replaced_not_called_foreign() {
    let t = Tree::new("native-own-lost-record");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let loader = t.file(
        "game/F1Manager24/Binaries/Win64/version.dll",
        b"MZ old\0swofty std native loader (version.dll proxy), pid %lu\0",
    );
    let core = t.file(
        "game/F1Manager24/Binaries/Win64/swofty/native/swofty_std.dll",
        b"MZ old core",
    );
    let arm = t.file(
        "game/F1Manager24/Binaries/Win64/swofty/native/arm.json",
        b"{\"old\":true}",
    );
    let want = [
        wanted(&t, "@win64/version.dll", b"MZ new loader"),
        wanted(&t, "@win64/swofty/native/swofty_std.dll", b"MZ new core"),
        wanted(&t, "@win64/swofty/native/arm.json", b"{\"new\":true}"),
    ];
    assert!(applied::foreign(&store, &game, &mods, &want).unwrap().is_empty());
    assert!(play::native_placed(&data, &game));
    applied::apply(&store, &game, &mods, &want, "i").unwrap();
    assert_eq!(std::fs::read(&loader).unwrap(), b"MZ new loader");
    assert_eq!(std::fs::read(&core).unwrap(), b"MZ new core");
    assert_eq!(std::fs::read(&arm).unwrap(), b"{\"new\":true}");
}

#[test]
fn a_record_naming_our_arm_json_with_an_old_digest_does_not_turn_native_off_and_play_replaces_it() {
    let t = Tree::new("native-own-stale-record");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let loader_bytes: &[u8] = b"MZ loader\0swofty std native loader (version.dll proxy), pid %lu\0";
    let first = [
        wanted(&t, "@win64/version.dll", loader_bytes),
        wanted(&t, "@win64/swofty/native/swofty_std.dll", b"MZ core"),
        wanted(&t, "@win64/swofty/native/arm.json", b"{\"v\":1}"),
    ];
    applied::apply(&store, &game, &mods, &first, "i").unwrap();
    let arm = native::win64_dir(&game).join("swofty/native/arm.json");
    std::fs::write(&arm, b"{\"somebody\":\"else\"}").unwrap();
    let second = [
        wanted(&t, "@win64/version.dll", loader_bytes),
        wanted(&t, "@win64/swofty/native/swofty_std.dll", b"MZ core two"),
        wanted(&t, "@win64/swofty/native/arm.json", b"{\"v\":2}"),
    ];
    assert!(
        applied::foreign(&store, &game, &mods, &second)
            .unwrap()
            .is_empty()
    );
    applied::apply(&store, &game, &mods, &second, "j").unwrap();
    assert_eq!(std::fs::read(&arm).unwrap(), b"{\"v\":2}");
    assert_eq!(
        std::fs::read(native::win64_dir(&game).join("version.dll")).unwrap(),
        loader_bytes
    );
    assert_eq!(
        std::fs::read(native::win64_dir(&game).join("swofty/native/swofty_std.dll")).unwrap(),
        b"MZ core two"
    );
}

#[test]
fn a_changed_arm_json_of_ours_is_taken_out_with_the_rest_when_native_is_not_wanted() {
    let t = Tree::new("native-own-stale-take");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let first = [
        wanted(&t, "@win64/swofty/native/swofty_std.dll", b"MZ core"),
        wanted(&t, "@win64/swofty/native/arm.json", b"{\"v\":1}"),
    ];
    applied::apply(&store, &game, &mods, &first, "i").unwrap();
    let arm = native::win64_dir(&game).join("swofty/native/arm.json");
    std::fs::write(&arm, b"{\"edited\":true}").unwrap();
    let lines = applied::apply(&store, &game, &mods, &[], "j").unwrap();
    assert!(lines.iter().all(|l| !l.starts_with("left")), "{lines:?}");
    assert!(!arm.exists());
}

#[test]
fn a_version_dll_without_the_loaders_words_stays_another_mods_even_when_the_record_names_it() {
    let t = Tree::new("native-other-loader-named");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let loader_bytes: &[u8] = b"MZ loader\0swofty std native loader (version.dll proxy), pid %lu\0";
    let want = [
        wanted(&t, "@win64/version.dll", loader_bytes),
        wanted(&t, "@win64/swofty/native/arm.json", b"{\"v\":1}"),
    ];
    applied::apply(&store, &game, &mods, &want, "i").unwrap();
    let theirs = native::win64_dir(&game).join("version.dll");
    std::fs::write(&theirs, b"another mod's proxy").unwrap();
    assert_eq!(
        applied::foreign(&store, &game, &mods, &want).unwrap(),
        std::slice::from_ref(&theirs)
    );
    assert!(applied::apply(&store, &game, &mods, &want, "j").is_err());
    assert_eq!(std::fs::read(&theirs).unwrap(), b"another mod's proxy");
}

#[test]
fn a_version_dll_without_the_loaders_words_stays_another_mods_beside_our_core_folder() {
    let t = Tree::new("native-own-other-loader");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let theirs = t.file(
        "game/F1Manager24/Binaries/Win64/version.dll",
        b"MZ swofty std native",
    );
    t.file(
        "game/F1Manager24/Binaries/Win64/swofty/native/swofty_std.dll",
        b"MZ old core",
    );
    let want = [
        wanted(&t, "@win64/version.dll", b"MZ new loader"),
        wanted(&t, "@win64/swofty/native/swofty_std.dll", b"MZ new core"),
    ];
    assert_eq!(
        applied::foreign(&store, &game, &mods, &want).unwrap(),
        std::slice::from_ref(&theirs)
    );
    assert!(applied::apply(&store, &game, &mods, &want, "i").is_err());
    assert_eq!(std::fs::read(&theirs).unwrap(), b"MZ swofty std native");
    assert!(!native::is_launchers("@win64/swofty/nativeother/x.dll", &theirs));
    assert!(!native::is_launchers("zzzz_swofty_P.pak", &theirs));
}

#[test]
fn the_launchers_paks_left_by_a_lost_record_are_replaced_or_taken_out_and_the_players_stay() {
    let t = Tree::new("paks-own-lost-record");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    t.file(
        "game/F1Manager24/Content/Paks/~mods/zzzz_swofty_P.pak",
        b"old merged",
    );
    t.file(
        "game/F1Manager24/Content/Paks/~mods/zzzz_swofty_001_a.b_001_P.pak",
        b"old a.b",
    );
    t.file("game/F1Manager24/Content/Paks/~mods/mod_P.pak", b"the player's");
    let want = [
        wanted(&t, "zzzz_swofty_P.pak", b"new merged"),
        wanted(&t, "zzzz_swofty_001_c.d_P.pak", b"new c.d"),
    ];
    assert!(applied::foreign(&store, &game, &mods, &want).unwrap().is_empty());
    let lines = applied::apply(&store, &game, &mods, &want, "i").unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("took") && l.contains("zzzz_swofty_001_a.b_001_P.pak")),
        "{lines:?}"
    );
    assert_eq!(
        std::fs::read(mods.join("zzzz_swofty_P.pak")).unwrap(),
        b"new merged"
    );
    let mut names: Vec<String> = std::fs::read_dir(&mods)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["mod_P.pak", "zzzz_swofty_001_c.d_P.pak", "zzzz_swofty_P.pak"]
    );
    assert_eq!(applied::Applied::read(&store).unwrap().files.len(), 2);

    t.file(
        "game/F1Manager24/Content/Paks/~mods/zzzz_swofty_009_e.f_P.utoc",
        b"another old one",
    );
    applied::restore(&store, "i").unwrap();
    let names: Vec<String> = std::fs::read_dir(&mods)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["mod_P.pak"]);
}

#[test]
fn paks_the_launcher_took_out_before_come_out_again_and_a_changed_one_is_kept_unloaded() {
    let t = Tree::new("paks-own-back-again");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let names = || {
        let mut names: Vec<String> = std::fs::read_dir(&mods)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let season = [
        wanted(&t, "zzzz_swofty_P.pak", b"merged"),
        wanted(&t, "zzzz_swofty_a.b_50_P.pak", b"skeleton"),
        wanted(&t, "zzzz_swofty_a.b_51_P.ucas", b"chassis"),
        wanted(&t, "zzzz_swofty_a.b_52_P.pak", b"livery"),
    ];
    applied::apply(&store, &game, &mods, &season, "season").unwrap();
    let lines = applied::apply(&store, &game, &mods, &season[..1], "stock").unwrap();
    assert_eq!(lines.len(), 3, "{lines:?}");
    for (line, name) in lines.iter().zip(["b_52_P.pak", "b_51_P.ucas", "b_50_P.pak"]) {
        assert!(
            line.contains(name),
            "the pak the others need goes last: {lines:?}"
        );
    }
    assert_eq!(names(), ["zzzz_swofty_P.pak"]);

    std::fs::write(mods.join("zzzz_swofty_a.b_51_P.ucas"), b"chassis").unwrap();
    std::fs::write(mods.join("zzzz_swofty_a.b_52_P.pak"), b"the player's").unwrap();
    let lines = applied::apply(&store, &game, &mods, &season[..1], "stock").unwrap();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[0].starts_with("kept")
            && lines[0].contains("b_52_P.pak")
            && lines[0].contains("no longer loads"),
        "{lines:?}"
    );
    let kept = "swofty-changed-zzzz_swofty_a.b_52_P.pak.kept";
    assert_eq!(names(), [kept, "zzzz_swofty_P.pak"]);
    assert_eq!(std::fs::read(mods.join(kept)).unwrap(), b"the player's");
    let again = applied::apply(&store, &game, &mods, &season[..1], "stock").unwrap();
    assert!(again.is_empty(), "{again:?}");

    std::fs::write(mods.join("zzzz_swofty_a.b_52_P.pak"), b"the player's").unwrap();
    applied::apply(&store, &game, &mods, &season[..1], "stock").unwrap();
    assert_eq!(
        names(),
        [kept, "zzzz_swofty_P.pak"],
        "the same bytes are kept once"
    );

    std::fs::write(mods.join("zzzz_swofty_a.b_51_P.ucas"), b"chassis").unwrap();
    std::fs::write(mods.join("zzzz_swofty_a.b_52_P.pak"), b"another").unwrap();
    applied::restore(&store, "stock").unwrap();
    let second = "swofty-changed-zzzz_swofty_a.b_52_P.pak-2.kept";
    assert_eq!(names(), [second, kept]);
    assert_eq!(std::fs::read(mods.join(kept)).unwrap(), b"the player's");
    assert_eq!(std::fs::read(mods.join(second)).unwrap(), b"another");
}

#[test]
fn leftover_paks_go_by_their_place_in_the_load_order_not_by_their_names() {
    let t = Tree::new("paks-own-rank-order");
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    for name in ["a.b_50_P.pak", "a.b_99_P.pak", "a.b_100_P.pak"] {
        t.file(
            &format!("game/F1Manager24/Content/Paks/~mods/zzzz_swofty_{name}"),
            b"old",
        );
    }
    let lines = applied::apply(&store, &game, &mods, &[], "i").unwrap();
    assert_eq!(lines.len(), 3, "{lines:?}");
    for (line, name) in lines.iter().zip(["_100_P.pak", "_99_P.pak", "_50_P.pak"]) {
        assert!(line.contains(name), "{lines:?}");
    }
}

#[test]
fn a_file_that_cant_be_taken_out_keeps_the_ones_it_needs_and_the_error_names_them() {
    let t = Tree::new("paks-take-locked");
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let names = ["a_50_P.pak", "a_51_P.ucas", "a_52_P.pak"];
    let take = names.map(|name| {
        t.file(&format!("game/F1Manager24/Content/Paks/~mods/{name}"), b"ours");
        applied::File {
            name: name.into(),
            sha256: String::new(),
        }
    });
    let asked = std::cell::RefCell::new(Vec::new());
    let delete = |path: &Path| {
        asked
            .borrow_mut()
            .push(path.file_name().unwrap().to_string_lossy().into_owned());
        if path.ends_with("a_51_P.ucas") {
            return Err(std::io::Error::other("in use"));
        }
        if path.ends_with("a_52_P.pak") {
            let to = path.with_file_name("a_52_P.pak.kept");
            std::fs::rename(path, &to)?;
            return Ok(Some(to));
        }
        std::fs::remove_file(path).map(|()| None)
    };
    let e = applied::remove(&game, &mods, &take, &delete)
        .unwrap_err()
        .to_string();
    assert_eq!(*asked.borrow(), ["a_52_P.pak", "a_51_P.ucas"]);
    assert!(e.contains("(in use)"), "{e}");
    assert!(e.contains("a_50_P.pak, a_51_P.ucas"), "{e}");
    assert!(
        e.contains("a_52_P.pak.kept"),
        "the error says where a changed one went: {e}"
    );
    assert!(mods.join("a_50_P.pak").exists() && mods.join("a_51_P.ucas").exists());
    assert!(!mods.join("a_52_P.pak").exists());
}

#[test]
fn vanilla_leaves_a_pak_that_came_back_while_the_game_runs_and_takes_it_out_after() {
    let t = Tree::new("profiles-vanilla-back-again");
    let data = t.0.join("data");
    let game = game(&t);
    let store = addons::Store::new(&data);
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    let placed = applied::Applied::read(&store).unwrap();
    let pak = placed
        .files
        .iter()
        .find(|f| f.name.starts_with("zzzz_swofty"))
        .unwrap();
    let path = placed.target(&pak.name);
    let bytes = std::fs::read(&path).unwrap();

    store.switch_profile("vanilla").unwrap();
    applied::restore(&store, "older").unwrap();
    assert!(applied::Applied::read(&store).unwrap().files.is_empty());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();

    let asked = std::cell::Cell::new(0);
    let starts = || {
        asked.set(asked.get() + 1);
        let game = play::Running {
            pid: 9,
            inner: true,
            started: None,
        };
        if asked.get() == 1 { Vec::new() } else { vec![game] }
    };
    let lines = play::tidy_with(&data, &starts, Some(&game), Place::Mods);
    assert!(lines.iter().any(|l| l == play::WAITS), "{lines:?}");
    assert!(path.exists());
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    assert!(!path.exists());
}

#[test]
fn native_is_not_placed_while_another_mods_loader_is_in_the_game() {
    let t = Tree::new("native-placed-foreign");
    let data = t.0.join("data");
    let game = game(&t);
    assert!(
        play::native_placed(&data, &game),
        "a copy never placed passes, the start places it"
    );
    t.file("game/F1Manager24/Binaries/Win64/version.dll", b"another mod");
    assert!(!play::native_placed(&data, &game));
}

#[test]
fn native_is_not_placed_once_a_file_the_launcher_placed_is_gone() {
    let t = Tree::new("native-placed-lost");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    let game = game(&t);
    let mods = applied::mods_dir(&game);
    let want = [wanted(&t, "@win64/version.dll", b"MZ loader")];
    applied::apply(&store, &game, &mods, &want, "i").unwrap();
    assert!(play::native_placed(&data, &game));
    std::fs::remove_file(native::win64_dir(&game).join("version.dll")).unwrap();
    assert!(!play::native_placed(&data, &game));
}

#[test]
fn the_room_report_counts_the_native_core_only_while_this_copys_files_are_ours() {
    let t = Tree::new("native-report");
    let data = t.0.join("data");
    let game = game(&t);
    let dist = dist(&t);
    unsafe { std::env::set_var(native::ENV, &dist) };
    let placed = |report: Option<multiplayer::report::Report>| report.map(|r| r.native);
    assert_eq!(placed(multiplayer::report::of(&data, Some(&game))), Some(true));
    t.file("game/F1Manager24/Binaries/Win64/version.dll", b"another mod");
    let report = multiplayer::report::of(&data, Some(&game)).unwrap();
    unsafe { std::env::remove_var(native::ENV) };
    assert!(!report.native);
    assert!(report.capabilities.values().all(|state| *state == "unavailable"));
}

#[test]
fn play_places_native_writes_the_session_file_and_keeps_a_fresh_grant() {
    let t = Tree::new("native-play");
    let data = t.0.join("data");
    let game = game(&t);
    let dist = dist(&t);
    let store = addons::Store::new(&data);
    store
        .install_folder(
            &native_addon(&t, "src/mp", "swofty.mp", serde_json::json!(["race.control"])),
            None,
        )
        .unwrap();
    // SAFETY: this test is the only one that sets the native folder variable.
    unsafe {
        std::env::set_var(native::ENV, &dist);
        std::env::set_var("SWOFTY_TEST_ANY_BUILD", "1");
    }
    let host = |pid| FakeHost {
        asked: Vec::new(),
        running: Vec::new(),
        starts: vec![play::Running {
            pid,
            inner: true,
            started: None,
        }],
        ..FakeHost::default()
    };
    let mut notes = Vec::new();
    let first = play::start_with(&data, &game, &play::Route::Direct, true, &mut host(7), &mut |n| {
        notes.push(format!("{n:?}"))
    });
    let first = first.unwrap();
    let win64 = native::win64_dir(&game);
    assert_eq!(std::fs::read(win64.join("version.dll")).unwrap(), b"MZ loader");
    assert!(play::armed(&data, &game));
    assert_eq!(first.placed, [native::grant_path(&game)]);
    let g = native::read_grant(&game).unwrap();
    assert!(g.capabilities.is_empty(), "a plain start grants nothing");
    assert_eq!(g.log.as_deref(), Some(native::game_path(&first.session).as_str()));
    assert!(
        notes.iter().any(|n| n.contains("names the session folder")),
        "{notes:?}"
    );
    first.finish();
    assert!(
        !native::grant_path(&game).exists(),
        "the game's exit takes session.json out"
    );

    let written = native::write_grant(
        &game,
        &["race.control"],
        Some("room-7"),
        crate::catalog::now_secs(),
        3600,
    )
    .unwrap();
    let second = play::start_with(
        &data,
        &game,
        &play::Route::Direct,
        true,
        &mut host(8),
        &mut |_| {},
    )
    .unwrap();
    let g = native::read_grant(&game).unwrap();
    assert_eq!(g.capabilities, ["race.control"]);
    assert_eq!(g.nonce, written.nonce);
    assert_eq!(g.room.as_deref(), Some("room-7"));
    assert_eq!(
        g.log.as_deref(),
        Some(native::game_path(&second.session).as_str())
    );
    second.finish();

    let lines = play::dry_run(&data, &game, crate::games::How::default()).unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("keep") && l.contains("version.dll")),
        "{lines:?}"
    );
    assert!(lines.iter().any(|l| l.contains("session.json")), "{lines:?}");

    applied::restore(&store, "").unwrap();
    std::fs::write(win64.join("version.dll"), b"another mod").unwrap();
    let lines = play::apply_now(&data, &game).unwrap();
    unsafe { std::env::remove_var(native::ENV) };
    assert!(
        lines.iter().any(|l| l.contains("native capabilities are off")),
        "{lines:?}"
    );
    assert!(!play::armed(&data, &game));
    assert_eq!(std::fs::read(win64.join("version.dll")).unwrap(), b"another mod");
    assert!(
        files_dir(&game).unwrap().join("zzzz_swofty_P.pak").is_file(),
        "the addons still go in"
    );
}

#[test]
fn a_session_grant_takes_only_session_scoped_capabilities_and_goes_stale() {
    let t = Tree::new("native-grant");
    let game = game(&t);
    let e = native::grant(&["race.read"], None, 0, 60)
        .unwrap_err()
        .to_string();
    assert!(e.contains("not a session-scoped"), "{e}");
    let g = native::grant(&["career.live", "career.live"], None, 100, i64::MAX).unwrap();
    assert_eq!(g.capabilities, ["career.live"]);
    assert_eq!(
        g.expires,
        100 + native::GRANT_LIFE,
        "a grant lasts at most 12 hours"
    );
    assert!(g.nonce.len() == 32 && g.nonce.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(g.nonce, native::grant(&[], None, 100, 60).unwrap().nonce);

    let now = 1_800_000_000;
    native::write_grant(&game, &["race.puppet"], None, now, 3600).unwrap();
    assert!(!native::stale_grant(&game, now + 5));
    assert!(native::stale_grant(&game, now + native::GRANT_PICKUP + 1));
    let session = t.0.join("session");
    native::start_session(&game, &session, now + native::GRANT_PICKUP + 1).unwrap();
    let g = native::read_grant(&game).unwrap();
    assert!(
        g.capabilities.is_empty(),
        "a start long after the grant was written doesn't keep it"
    );
    assert!(native::revoke_grant(&game).unwrap());
    assert!(!native::revoke_grant(&game).unwrap());
    assert!(!native::stale_grant(&game, now));

    play::tidy_with(&t.0.join("data"), &idle, Some(&game), Place::Mods);
    let long_ago = crate::catalog::now_secs() - 2 * native::GRANT_PICKUP;
    native::write_grant(&game, &["race.puppet"], None, long_ago, 3600).unwrap();
    let lines = play::tidy_with(&t.0.join("data"), &idle, Some(&game), Place::Mods);
    assert!(lines.iter().any(|l| l.contains("session grant")), "{lines:?}");
    assert!(
        !native::grant_path(&game).exists(),
        "tidy takes out a grant no start picked up"
    );

    if !cfg!(windows) {
        assert_eq!(
            native::game_path(Path::new("/home/p/data/s1")),
            "Z:\\home\\p\\data\\s1"
        );
    }
}

#[test]
fn a_grant_written_before_a_slow_build_is_still_there_for_the_start() {
    let t = Tree::new("slow-pickup");
    let game = game(&t);
    let now = crate::catalog::now_secs();
    native::write_grant(&game, &["race.puppet"], Some("room-9"), now, native::GRANT_LIFE).unwrap();
    let later = now + 1500;
    assert!(!native::stale_grant(&game, later), "a slow build is not stale");
    let session = t.0.join("session");
    native::start_session(&game, &session, later).unwrap();
    let g = native::read_grant(&game).unwrap();
    assert_eq!(g.capabilities, ["race.puppet"]);
    assert_eq!(g.room.as_deref(), Some("room-9"));
}

#[test]
fn a_live_grant_is_a_fresh_grant_of_something() {
    let t = Tree::new("native-live-grant");
    let game = game(&t);
    let now = 1_800_000_000;
    assert!(native::live_grant(&game, now).is_none(), "missing");
    let written = native::write_grant(&game, &["race.control"], Some("r1"), now, 3600).unwrap();
    let live = native::live_grant(&game, now + 10).expect("fresh");
    assert_eq!(live.nonce, written.nonce);
    assert_eq!(live.capabilities, ["race.control"]);
    assert!(native::live_grant(&game, now + 3600).is_none(), "expired");
    assert!(
        native::live_grant(&game, now - 3600).is_none(),
        "issued an hour after the clock"
    );
    native::write_grant(&game, &[], None, now, 3600).unwrap();
    assert!(native::live_grant(&game, now + 10).is_none(), "empty");
    std::fs::write(native::grant_path(&game), "{not json").unwrap();
    assert!(native::live_grant(&game, now + 10).is_none(), "unreadable");
}

#[test]
fn a_tidy_from_any_process_takes_out_only_a_grant_no_running_launcher_holds() {
    let t = Tree::new("native-owner");
    let game = game(&t);
    let data = t.0.join("data");
    let now = crate::catalog::now_secs();
    let tidy = || play::tidy_with(&data, &idle, Some(&game), Place::Mods);

    let g = native::write_grant(&game, &["career.live"], Some("F1-ABC123"), now, 3600).unwrap();
    let me = native::Owner::current().unwrap();
    assert_eq!(g.owner.as_ref(), Some(&me));
    assert!(me.alive());
    let lines = tidy();
    assert!(!lines.iter().any(|l| l.contains("session grant")), "{lines:?}");
    assert_eq!(
        native::read_grant(&game).unwrap().nonce,
        g.nonce,
        "another process's tidy, a CLI's say, keeps a running launcher's grant"
    );

    let dead = native::Grant {
        owner: Some(native::Owner {
            pid: u32::MAX - 7,
            started: me.started,
        }),
        ..g.clone()
    };
    crate::write_json(&native::grant_path(&game), &dead).unwrap();
    assert!(tidy().iter().any(|l| l.contains("session grant")));
    assert!(
        native::read_grant(&game).is_none(),
        "a closed launcher's grant goes at the next tidy"
    );

    let reused = native::Grant {
        owner: Some(native::Owner {
            pid: me.pid,
            started: me.started - 3_600_000,
        }),
        ..g.clone()
    };
    crate::write_json(&native::grant_path(&game), &reused).unwrap();
    tidy();
    assert!(
        native::read_grant(&game).is_none(),
        "a pid the system gave to another process doesn't hold it"
    );

    let none = native::Grant { owner: None, ..g };
    crate::write_json(&native::grant_path(&game), &none).unwrap();
    tidy();
    assert!(
        native::read_grant(&game).is_none(),
        "a grant that names no owner goes"
    );

    std::fs::create_dir_all(native::native_dir(&game)).unwrap();
    let mut bad: serde_json::Value = serde_json::to_value(&dead).unwrap();
    bad["owner"] = serde_json::json!("launcher");
    crate::write_json(&native::grant_path(&game), &bad).unwrap();
    tidy();
    assert!(
        !native::grant_path(&game).exists(),
        "nor one whose owner doesn't read"
    );
}

#[test]
fn the_launch_option_gets_the_version_override_once() {
    let cases = [
        ("", "WINEDLLOVERRIDES=\"version=n,b\" %command%"),
        (
            "PROTON_LOG=1 %command%",
            "WINEDLLOVERRIDES=\"version=n,b\" PROTON_LOG=1 %command%",
        ),
        (
            "WINEDLLOVERRIDES=\"dxgi=n\" %command% -x",
            "WINEDLLOVERRIDES=\"dxgi=n;version=n,b\" %command% -x",
        ),
        (
            "-skipintro",
            "WINEDLLOVERRIDES=\"version=n,b\" %command% -skipintro",
        ),
    ];
    for (before, after) in cases {
        assert_eq!(native::with_override(before), after, "{before}");
        assert!(native::has_override(after), "{after}");
        assert!(!native::has_override(before), "{before}");
    }
    assert!(native::has_override("WINEDLLOVERRIDES=version=n %command%"));

    let t = Tree::new("native-options");
    let root = t.steam_root();
    t.file(
        "steam/userdata/1/config/localconfig.vdf",
        b"\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"2591280\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"PROTON_LOG=1 %command%\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n",
    );
    assert!(play::override_missing(&root));
    crate::platform::steam::set_launch_options(&root, play::APP_ID, |o| Ok(native::with_override(o)))
        .unwrap();
    assert!(!play::override_missing(&root));
    assert_eq!(
        crate::platform::steam::app_launch_options(&root, play::APP_ID),
        [(
            "1".to_owned(),
            "WINEDLLOVERRIDES=\"version=n,b\" PROTON_LOG=1 %command%".to_owned()
        )]
    );
}

#[cfg(not(windows))]
#[test]
fn an_addon_turned_on_while_the_game_runs_writes_nothing_until_it_exits() {
    use std::cell::Cell;
    let t = Tree::new("waits-for-exit");
    let data = t.0.join("data");
    t.file("lib/steamapps/common/F1 Manager 2024/F1Manager24.exe", b"MZ root");
    t.file(
        "lib/steamapps/common/F1 Manager 2024/F1Manager24/Content/Paks/pakchunk0-Windows.pak",
        b"stock pak",
    );
    let game = t.0.join("lib/steamapps/common/F1 Manager 2024");
    let saved = Place::SavedPaks.dir(&game).unwrap();
    let stock = snapshot(&game);
    let store = addons::Store::new(&data);
    let game_up = || {
        vec![play::Running {
            pid: 7,
            inner: true,
            started: None,
        }]
    };
    store
        .install_folder(&ui_addon(&t, "src/o", "a.ui", "f1_manager_24"), None)
        .unwrap();
    assert!(play::tidy_with(&data, &game_up, Some(&game), Place::SavedPaks).is_empty());
    assert!(applied::Applied::read(&store).is_none());
    assert!(!saved.exists());
    assert_eq!(snapshot(&game), stock);
    assert!(play::waits_with(&data, &game_up, Some(&game), Place::SavedPaks));
    assert!(!play::waits_with(&data, &idle, Some(&game), Place::SavedPaks));

    let asked = Cell::new(0);
    let starts_during_the_build = || {
        asked.set(asked.get() + 1);
        if asked.get() == 1 { Vec::new() } else { game_up() }
    };
    let lines = play::tidy_with(&data, &starts_during_the_build, Some(&game), Place::SavedPaks);
    assert_eq!(lines, [play::WAITS]);
    assert_eq!(asked.get(), 2);
    assert!(applied::Applied::read(&store).is_none());
    assert!(!saved.exists());
    assert_eq!(snapshot(&game), stock);

    let lines = play::tidy_with(&data, &idle, Some(&game), Place::SavedPaks);
    let kept = applied::Applied::read(&store).unwrap();
    assert!(!kept.files.is_empty(), "{lines:?}");
    assert!(
        kept.files.iter().all(|f| saved.join(&f.name).is_file()),
        "{lines:?}"
    );
    assert_eq!(snapshot(&game), stock);
    assert!(!play::waits_with(&data, &game_up, Some(&game), Place::SavedPaks));
}

#[cfg(not(windows))]
#[test]
fn files_an_earlier_play_kept_in_mods_move_to_the_saved_paks_folder_at_the_next_tidy() {
    use crate::games::{Launch, Setup};
    let t = Tree::new("move-to-saved");
    let data = t.0.join("data");
    t.file("lib/steamapps/common/F1 Manager 2024/F1Manager24.exe", b"MZ root");
    t.file(
        "lib/steamapps/common/F1 Manager 2024/F1Manager24/Content/Paks/pakchunk0-Windows.pak",
        b"stock pak",
    );
    let game = t.0.join("lib/steamapps/common/F1 Manager 2024");
    let stock = snapshot(&game);
    let store = addons::Store::new(&data);
    store
        .install_folder(&ui_addon(&t, "src/o", "a.ui", "f1_manager_24"), None)
        .unwrap();
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    let mods = applied::mods_dir(&game);
    let kept: Vec<String> = applied::Applied::read(&store)
        .unwrap()
        .files
        .iter()
        .map(|f| f.name.clone())
        .collect();
    assert!(!kept.is_empty() && kept.iter().all(|n| mods.join(n).is_file()));
    assert!(matches!(
        Play.made_setup(&data, &game),
        Some(Setup::KeptFiles { outside: false, .. })
    ));

    let lines = play::tidy_with(&data, &idle, Some(&game), Place::SavedPaks);
    let saved = Place::SavedPaks.dir(&game).unwrap();
    assert!(lines.iter().any(|l| l.contains("removed the empty")), "{lines:?}");
    assert!(kept.iter().all(|n| saved.join(n).is_file()), "{lines:?}");
    assert_eq!(snapshot(&game), stock);
    assert!(matches!(
        Play.made_setup(&data, &game),
        Some(Setup::KeptFiles { outside: true, .. })
    ));
    assert!(play::tidy_with(&data, &idle, Some(&game), Place::SavedPaks).is_empty());
}

fn track_slot(name: &str, id: u8) -> native::TrackSlot {
    native::TrackSlot {
        name: name.to_owned(),
        id,
        base: 2,
        content: true,
    }
}

#[test]
fn track_slots_take_new_identifiers_at_29_and_up() {
    assert_eq!(native::track_slots_problem(&[]), None);
    assert_eq!(
        native::track_slots_problem(&[track_slot("Autopolis", 29), track_slot("_Jerez2", 127)]),
        None
    );
    for bad in [
        vec![track_slot("Autopolis", 28)],
        vec![track_slot("Autopolis", 128)],
        vec![track_slot("Autopolis", 255)],
        vec![track_slot("9Lives", 29)],
        vec![track_slot("Twin Ring", 29)],
        vec![track_slot("", 29)],
        vec![track_slot(&"a".repeat(64), 29)],
        vec![track_slot("count", 29)],
        vec![track_slot("ERaceTrack_MAX", 29)],
        vec![track_slot("Autopolis", 29), track_slot("autopolis", 30)],
        vec![track_slot("Autopolis", 29), track_slot("Jerez", 29)],
        vec![native::TrackSlot {
            base: 0,
            ..track_slot("Autopolis", 29)
        }],
        vec![native::TrackSlot {
            base: 27,
            ..track_slot("Autopolis", 29)
        }],
    ] {
        assert!(native::track_slots_problem(&bad).is_some(), "{bad:?}");
    }
}

#[test]
fn arm_json_carries_track_slots_only_while_an_addon_asks_for_them() {
    let t = Tree::new("native-track-slots");
    let game = game(&t);
    let build_dir = t.0.join("build");
    let dist = dist(&t);
    let staged = build_dir.join("native").join(native::ARM_FILE);

    let mut built = build::Built {
        native: vec![("swofty.tracks".to_owned(), vec!["track.slots".to_owned()])],
        track_slots: vec![track_slot("Jerez", 30), track_slot("Autopolis", 29)],
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, Some(&dist), &mut built).unwrap();
    let arm: native::Arm = crate::read_json(&staged).unwrap();
    assert_eq!(arm.capabilities, ["track.slots", "track.ai_base"]);
    assert_eq!(
        arm.track_slots,
        [track_slot("Autopolis", 29), track_slot("Jerez", 30)],
        "in id order"
    );
    assert!(
        built
            .lines
            .iter()
            .any(|l| l == "native: track.slots adds Autopolis=29, Jerez=30"),
        "{:?}",
        built.lines
    );

    let mut check_only = build::Built {
        native: vec![("swofty.tracks".to_owned(), vec!["track.slots".to_owned()])],
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, Some(&dist), &mut check_only).unwrap();
    let text = std::fs::read_to_string(&staged).unwrap();
    assert!(
        text.contains("track.slots") && !text.contains("track_slots"),
        "the capability with no names: the loader only checks the enum: {text}"
    );

    let mut unasked = build::Built {
        native: vec![("swofty.mp".to_owned(), vec!["race.read".to_owned()])],
        track_slots: vec![track_slot("Autopolis", 29)],
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, Some(&dist), &mut unasked).unwrap();
    let arm: native::Arm = crate::read_json(&staged).unwrap();
    assert_eq!(
        arm.track_slots,
        [track_slot("Autopolis", 29)],
        "a track at its own id arms the slots itself"
    );
    assert_eq!(arm.capabilities, ["race.read", "track.slots", "track.ai_base"]);

    let mut alone = build::Built {
        track_slots: vec![track_slot("Autopolis", 29)],
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, Some(&dist), &mut alone).unwrap();
    let arm: native::Arm = crate::read_json(&staged).unwrap();
    assert_eq!(arm.capabilities, ["track.slots", "track.ai_base"]);
    assert_eq!(arm.track_slots, [track_slot("Autopolis", 29)]);

    let mut bad = build::Built {
        native: vec![("swofty.tracks".to_owned(), vec!["track.slots".to_owned()])],
        track_slots: vec![track_slot("Autopolis", 29), track_slot("Jerez", 29)],
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, Some(&dist), &mut bad).unwrap();
    let arm: native::Arm = crate::read_json(&staged).unwrap();
    assert_eq!(arm.capabilities, ["track.slots"]);
    assert!(arm.track_slots.is_empty());
    assert!(
        bad.warnings.iter().any(|w| w.contains("left stock")),
        "{:?}",
        bad.warnings
    );
}

#[test]
fn a_placed_build_arms_the_track_guard_by_itself_and_warns_on_an_exe_it_does_not_know() {
    let t = Tree::new("native-track-guard");
    let game = game(&t);
    let build_dir = t.0.join("build");
    let dist = dist(&t);
    let staged = build_dir.join("native").join(native::ARM_FILE);
    let placed = || {
        vec![build::Placed {
            name: "zzzz_swofty_P.pak".to_owned(),
            src: t.0.join("pak"),
        }]
    };

    let mut modded = build::Built {
        files: placed(),
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, Some(&dist), &mut modded).unwrap();
    let arm: native::Arm = crate::read_json(&staged).unwrap();
    assert_eq!(
        arm.capabilities,
        [
            "career.guard",
            "track.guard",
            "heap.guard",
            "sql.guard",
            "track.entry",
            "track.fallback",
            "career.advance_lock",
            "string.guard",
            "career.season_rollover",
            "career.board_objectives"
        ]
    );
    assert_eq!(
        arm.addons.keys().collect::<Vec<_>>(),
        [
            "swofty.advance-lock",
            "swofty.board-objectives",
            "swofty.career-guard",
            "swofty.heap-guard",
            "swofty.season-rollover",
            "swofty.sql-guard",
            "swofty.string-guard",
            "swofty.track-entry",
            "swofty.track-fallback",
            "swofty.track-guard"
        ]
    );
    assert!(arm.track_slots.is_empty());
    assert!(
        modded
            .files
            .iter()
            .any(|f| f.name == native::win64_name(native::LOADER)),
        "the loader goes in with the guard"
    );

    let mut asking = build::Built {
        files: placed(),
        native: vec![("swofty.mp".to_owned(), vec!["race.read".to_owned()])],
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, Some(&dist), &mut asking).unwrap();
    let arm: native::Arm = crate::read_json(&staged).unwrap();
    assert_eq!(
        arm.capabilities,
        [
            "race.read",
            "career.guard",
            "track.guard",
            "heap.guard",
            "sql.guard",
            "track.entry",
            "track.fallback",
            "career.advance_lock",
            "string.guard",
            "career.season_rollover",
            "career.board_objectives"
        ]
    );

    let mut vanilla = build::Built::default();
    arm_known(&build_dir, &game, Some(&dist), &mut vanilla).unwrap();
    assert!(
        !staged.exists(),
        "a copy with nothing placed gets no native files"
    );

    let mut no_dist = build::Built {
        files: placed(),
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, None, &mut no_dist).unwrap();
    assert!(
        !staged.exists() && no_dist.warnings.is_empty(),
        "{:?}",
        no_dist.warnings
    );

    let mut unknown = build::Built {
        files: placed(),
        ..build::Built::default()
    };
    native::arm_with(&build_dir, &game, Some(&dist), &mut unknown, |_| None).unwrap();
    assert!(!staged.exists());
    assert!(
        unknown
            .warnings
            .iter()
            .any(|w| w.contains("the crash guard is not placed")),
        "{:?}",
        unknown.warnings
    );
}

fn options_of(data: &Path, id: &str) -> Option<serde_json::Value> {
    let path = data.join(format!("games/f1_manager_24/addon-data/{id}/options.json"));
    std::fs::read(path)
        .ok()
        .map(|b| serde_json::from_slice(&b).unwrap())
}

#[test]
fn a_store_without_profiles_gets_the_default_one_from_its_live_files() {
    let t = Tree::new("profiles-default");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    for id in ["a.one", "a.two", "a.three"] {
        store
            .install_folder(&ui_addon(&t, &format!("src/{id}"), id, "f1_manager_24"), None)
            .unwrap();
    }
    store.set_enabled("a.two", false).unwrap();
    store.set_enabled("a.one", false).unwrap();
    store.set_enabled("a.one", true).unwrap();
    addons::set_option(&store, "a.one", "size", 4.into()).unwrap();

    assert_eq!(store.profile_names().unwrap(), ["vanilla", "default"]);
    assert_eq!(store.active_profile(), "default");
    let p = store.profile("default").unwrap();
    let order: Vec<(&str, bool)> = p.addons.iter().map(|a| (a.id.as_str(), a.enabled)).collect();
    assert_eq!(order, [("a.three", true), ("a.one", true)]);
    assert_eq!(p.options["a.one"]["size"], 4);
    assert_eq!(store.enabled(), ["a.three", "a.one"]);
    assert!(store.profile("vanilla").unwrap().addons.is_empty());
}

#[test]
fn a_switch_keeps_the_live_files_in_the_profile_left_and_writes_the_next_ones() {
    let t = Tree::new("profiles-switch");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    for id in ["a.one", "a.two"] {
        store
            .install_folder(&ui_addon(&t, &format!("src/{id}"), id, "f1_manager_24"), None)
            .unwrap();
    }
    store.set_enabled("a.two", false).unwrap();
    addons::set_option(&store, "a.one", "size", 4.into()).unwrap();

    store.create_profile("race", None).unwrap();
    store.switch_profile("race").unwrap();
    assert_eq!(store.active_profile(), "race");
    assert!(store.enabled().is_empty());
    assert_eq!(options_of(&data, "a.one"), None);
    store.set_enabled("a.two", true).unwrap();
    addons::set_option(&store, "a.two", "size", 3.into()).unwrap();

    store.switch_profile("default").unwrap();
    assert_eq!(store.enabled(), ["a.one"]);
    assert_eq!(options_of(&data, "a.one").unwrap()["size"], 4);
    assert_eq!(options_of(&data, "a.two"), None);
    let race = store.profile("race").unwrap();
    assert_eq!(race.enabled().collect::<Vec<_>>(), ["a.two"]);
    assert_eq!(race.options["a.two"]["size"], 3);

    store.create_profile("copy", Some("default")).unwrap();
    let copy = store.profile("copy").unwrap();
    assert_eq!(copy.enabled().collect::<Vec<_>>(), ["a.one"]);
    assert_eq!(copy.options["a.one"]["size"], 4);

    let mut order = store.profile("default").unwrap();
    order.set_enabled("a.two", true).unwrap();
    order.move_addon("a.two", -1).unwrap();
    store.save_profile(&order).unwrap();
    assert_eq!(store.enabled(), ["a.two", "a.one"]);
    let e = store.save_profile(&race).unwrap_err().to_string();
    assert!(e.contains("race is not the active profile"), "{e}");
}

#[test]
fn a_profile_written_whole_keeps_the_order_and_options_of_addons_that_install_later() {
    let t = Tree::new("profiles-replace");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    let install = |id: &str| {
        store
            .install_folder(&ui_addon(&t, &format!("src/{id}"), id, "f1_manager_24"), None)
            .unwrap();
    };
    install("a.one");
    install("a.three");
    let size = |n: i32| std::collections::BTreeMap::from([("size".to_owned(), serde_json::json!(n))]);

    store.create_profile("shared", None).unwrap();
    let mut p = store.profile("shared").unwrap();
    for id in ["a.one", "a.two", "a.three"] {
        p.add_addon(id).unwrap();
        p.set_enabled(id, true).unwrap();
    }
    p.options.insert("a.one".into(), size(2));
    p.options.insert("a.two".into(), size(7));
    store.replace_profile(&p).unwrap();
    assert_eq!(store.active_profile(), "default");
    assert_eq!(store.enabled(), ["a.one", "a.three"]);
    assert_eq!(options_of(&data, "a.one"), None);

    store.switch_profile("shared").unwrap();
    assert_eq!(store.enabled(), ["a.one", "a.three"]);
    assert_eq!(options_of(&data, "a.one").unwrap()["size"], 2);
    assert_eq!(store.profile("shared").unwrap().options["a.two"]["size"], 7);

    install("a.two");
    assert_eq!(store.enabled(), ["a.one", "a.two", "a.three"]);
    assert_eq!(options_of(&data, "a.two").unwrap()["size"], 7);

    let mut again = store.profile("shared").unwrap();
    again.options.insert("a.three".into(), size(5));
    again.options.remove("a.one");
    store.replace_profile(&again).unwrap();
    assert_eq!(options_of(&data, "a.three").unwrap()["size"], 5);
    assert_eq!(options_of(&data, "a.one"), None);
}

#[test]
fn profiles_are_renamed_and_deleted_as_f1_25_s_are() {
    let t = Tree::new("profiles-names");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    store
        .install_folder(&ui_addon(&t, "src/a.one", "a.one", "f1_manager_24"), None)
        .unwrap();
    let e = store.delete_profile("default").unwrap_err().to_string();
    assert!(e.contains("default is the only profile"), "{e}");
    for (name, why) in [
        ("Default", "a profile named default already exists"),
        ("vanilla", "is not a valid profile name"),
        ("no spaces", "is not a valid profile name"),
        ("-x", "starts with -"),
    ] {
        let e = store.create_profile(name, None).unwrap_err().to_string();
        assert!(e.contains(why), "{name}: {e}");
    }
    assert!(store.rename_profile("vanilla", "plain").is_err());
    assert!(store.delete_profile("vanilla").is_err());

    store.rename_profile("default", "main").unwrap();
    assert_eq!(store.profile_names().unwrap(), ["vanilla", "main"]);
    assert_eq!(store.active_profile(), "main");
    assert_eq!(store.enabled(), ["a.one"]);
    store.rename_profile("main", "Main").unwrap();
    assert_eq!(store.active_profile(), "Main");

    store.create_profile("race", None).unwrap();
    let plan = store.plan_profile_deletion("Main").unwrap();
    assert_eq!(plan.switch_to.as_deref(), Some("race"));
    assert_eq!(store.plan_profile_deletion("race").unwrap().switch_to, None);
    store.delete_profile("Main").unwrap();
    assert_eq!(store.active_profile(), "race");
    assert!(store.enabled().is_empty());
    assert_eq!(store.profile_names().unwrap(), ["vanilla", "race"]);
}

#[test]
fn an_uninstalled_addon_leaves_every_profile() {
    let t = Tree::new("profiles-uninstall");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    store
        .install_folder(&ui_addon(&t, "src/a.one", "a.one", "f1_manager_24"), None)
        .unwrap();
    addons::set_option(&store, "a.one", "size", 4.into()).unwrap();
    store.create_profile("copy", Some("default")).unwrap();
    store.uninstall("a.one").unwrap();
    for name in ["default", "copy"] {
        let p = store.profile(name).unwrap();
        assert!(p.addons.is_empty() && p.options.is_empty(), "{name}: {p:?}");
    }
}

#[test]
fn an_update_keeps_an_addon_on_or_off_in_its_place_and_a_new_one_comes_on() {
    let t = Tree::new("update-state");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    let version: semver::Version = "1.0.0".parse().unwrap();
    let install = |id: &str| {
        let src = ui_addon(&t, &format!("src/{id}"), id, "f1_manager_24");
        store.install_folder(&src, Some((id, &version))).unwrap().enabled
    };
    for id in ["a.first", "a.off", "a.last"] {
        assert!(install(id), "{id} is new");
    }
    store.create_profile("race", Some("default")).unwrap();
    store.set_enabled("a.off", false).unwrap();
    let options = store.addon_data_dir("a.off").join("options.json");
    std::fs::create_dir_all(options.parent().unwrap()).unwrap();
    std::fs::write(&options, br#"{"size":4}"#).unwrap();
    let race = store.profile("race").unwrap();

    assert!(install("a.first"));
    assert!(!install("a.off"));
    assert_eq!(store.enabled(), ["a.first", "a.last"]);
    assert_eq!(std::fs::read(&options).unwrap(), br#"{"size":4}"#);
    assert_eq!(store.profile("race").unwrap(), race);

    assert!(install("a.required"));
    assert_eq!(store.enabled(), ["a.first", "a.last", "a.required"]);
}

#[test]
fn the_vanilla_profile_places_nothing_not_even_the_intro() {
    let t = Tree::new("profiles-vanilla");
    let data = t.0.join("data");
    let game = game(&t);
    let stock = snapshot(&game);
    let store = addons::Store::new(&data);
    store
        .install_folder(&ui_addon(&t, "src/a.ui", "a.ui", "f1_manager_24"), None)
        .unwrap();
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    let placed = applied::Applied::read(&store).unwrap();
    assert!(!placed.files.is_empty());

    store.switch_profile("vanilla").unwrap();
    assert!(store.vanilla_active());
    let e = store.set_enabled("a.ui", true).unwrap_err().to_string();
    assert!(e.contains("plays without addons"), "{e}");
    let later = ui_addon(&t, "src/a.later", "a.later", "f1_manager_24");
    assert!(!store.install_folder(&later, None).unwrap().enabled);
    let dry = play::dry_run(&data, &game, Default::default()).unwrap();
    assert!(!dry.iter().any(|l| l.starts_with("place ")), "{dry:?}");

    let busy = [play::Running {
        pid: 9,
        inner: true,
        started: None,
    }];
    play::tidy_with(&data, &|| busy.to_vec(), Some(&game), Place::Mods);
    assert_eq!(applied::Applied::read(&store).unwrap(), placed);
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    assert!(applied::Applied::read(&store).unwrap().files.is_empty());
    assert_eq!(snapshot(&game), stock);
    assert!(play::tidy_with(&data, &idle, Some(&game), Place::Mods).is_empty());

    store.switch_profile("default").unwrap();
    assert_eq!(store.enabled(), ["a.ui"]);
    play::tidy_with(&data, &idle, Some(&game), Place::Mods);
    let back = applied::Applied::read(&store).unwrap();
    assert_eq!(
        back.files.iter().map(|f| &f.name).collect::<Vec<_>>(),
        placed.files.iter().map(|f| &f.name).collect::<Vec<_>>()
    );
}

fn epic_app(ns: &str, item: &str, app: &str) -> crate::games::detect::EpicApp {
    crate::games::detect::EpicApp {
        dir: PathBuf::from("epic"),
        namespace: ns.into(),
        item: item.into(),
        app: app.into(),
    }
}

#[test]
fn an_epic_copy_keeps_its_ids_and_starts_through_the_launcher_uri() {
    let t = Tree::new("epic-ids");
    let dir = t.0.join("Epic/F1Manager2024");
    t.file("Epic/F1Manager2024/F1Manager24.exe", b"MZ");
    let item = serde_json::json!({
        "InstallLocation": dir,
        "LaunchExecutable": "F1Manager24.exe",
        "CatalogNamespace": "53ea1f0a585f4fbc9c8adc6b76af1165",
        "CatalogItemId": "93bae60779234528837028190b8495ff",
        "AppName": "03c9fe3b2869452ba8433ee7708a3e93",
    });
    t.file("Manifests/f1m.item", item.to_string().as_bytes());
    let apps = crate::games::detect::epic_apps(&[t.0.join("Manifests")], "F1Manager24.exe");
    assert_eq!(apps.len(), 1);
    assert_eq!(
        apps[0].launch_uri().unwrap(),
        "com.epicgames.launcher://apps/53ea1f0a585f4fbc9c8adc6b76af1165%3A93bae60779234528837028190b8495ff%3A03c9fe3b2869452ba8433ee7708a3e93?action=launch&silent=true"
    );
    assert!(epic_app("", "b", "c").launch_uri().is_none());
    assert!(epic_app("a&b", "b", "c").launch_uri().is_none());
}

#[test]
fn an_epic_start_opens_the_launcher_uri_never_the_exe_and_follows_the_game() {
    let t = Tree::new("epic-start");
    let data = t.0.join("data");
    let game = game(&t);
    let app = epic_app("ns", "item", "app");
    let mut host = FakeHost {
        starts: vec![play::Running {
            pid: 9,
            inner: true,
            started: Some(std::time::SystemTime::now() + std::time::Duration::from_secs(1)),
        }],
        ..FakeHost::default()
    };
    let started = play::start_with(
        &data,
        &game,
        &play::Route::Epic(app),
        true,
        &mut host,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(
        host.asked,
        ["open com.epicgames.launcher://apps/ns%3Aitem%3Aapp?action=launch&silent=true"]
    );
    assert_eq!(started.pid(), 9);
}

#[test]
fn a_heroic_start_opens_the_heroic_uri_with_the_dx12_argument_on_linux() {
    let t = Tree::new("heroic-start");
    let data = t.0.join("data");
    let game = game(&t);
    let app = crate::games::heroic::HeroicApp {
        app_name: "abc123".into(),
        dir: game.clone(),
        config_root: Some(t.0.join("heroic")),
    };
    let mut host = FakeHost {
        starts: vec![play::Running {
            pid: 9,
            inner: true,
            started: Some(std::time::SystemTime::now() + std::time::Duration::from_secs(1)),
        }],
        ..FakeHost::default()
    };
    play::start_with(
        &data,
        &game,
        &play::Route::Heroic(app),
        true,
        &mut host,
        &mut |_| {},
    )
    .unwrap();
    let dx = if cfg!(target_os = "linux") {
        "&arg=-dx12"
    } else {
        ""
    };
    assert_eq!(
        host.asked,
        [format!(
            "open heroic://launch?appName=abc123&runner=legendary{dx}"
        )]
    );
}

#[test]
fn a_heroic_start_with_native_on_has_heroic_give_wine_the_version_override() {
    let t = Tree::new("heroic-native");
    let data = t.0.join("data");
    let game = game(&t);
    let dist = dist(&t);
    addons::Store::new(&data)
        .install_folder(
            &native_addon(&t, "src/mp", "swofty.mp", serde_json::json!(["race.control"])),
            None,
        )
        .unwrap();
    // SAFETY: the tests that set these variables hold the tree lock.
    unsafe {
        std::env::set_var(native::ENV, &dist);
        std::env::set_var("SWOFTY_TEST_ANY_BUILD", "1");
    }
    let theirs = serde_json::json!({
        "abc123": {
            "winePrefix": "/home/p/Games/Heroic/Prefixes/F1M",
            "enviromentOptions": [{ "key": "WINEDLLOVERRIDES", "value": "dxgi=n" }],
        },
        "version": "v0",
        "explicit": true,
    });
    let settings = t.file(
        "heroic/GamesConfig/abc123.json",
        serde_json::to_vec_pretty(&theirs).unwrap().as_slice(),
    );
    let app = crate::games::heroic::HeroicApp {
        app_name: "abc123".into(),
        dir: game.clone(),
        config_root: Some(t.0.join("heroic")),
    };
    let route = play::Route::Heroic(app);
    let host = |open| FakeHost {
        starts: vec![play::Running {
            pid: 9,
            inner: true,
            started: None,
        }],
        heroic_open: open,
        ..FakeHost::default()
    };
    let mut ours = theirs.clone();
    ours["abc123"]["enviromentOptions"] =
        serde_json::json!([{ "key": "WINEDLLOVERRIDES", "value": "dxgi=n;version=n,b" }]);
    let read = || serde_json::from_slice::<serde_json::Value>(&std::fs::read(&settings).unwrap()).unwrap();
    let set = "native: set WINEDLLOVERRIDES=dxgi=n;version=n,b in Heroic's settings for F1 Manager 2024";

    let mut open = host(true);
    let mut notes = Vec::new();
    let err = play::start_with(&data, &game, &route, true, &mut open, &mut |n| {
        notes.push(format!("{n:?}"))
    })
    .unwrap_err();
    assert!(err.to_string().starts_with(play::HEROIC_OPEN), "{err}");
    assert!(
        open.asked.is_empty(),
        "an open Heroic would start the game without the change"
    );
    assert_eq!(read(), ours);
    assert!(notes.iter().any(|n| n.contains(set)), "{notes:?}");

    let mut again = host(true);
    let err = play::start_with(&data, &game, &route, true, &mut again, &mut |_| {}).unwrap_err();
    assert!(
        err.to_string().starts_with(play::HEROIC_OPEN),
        "the same Heroic still holds what it read: {err}"
    );
    assert!(again.asked.is_empty());

    std::fs::write(&settings, serde_json::to_vec_pretty(&theirs).unwrap()).unwrap();
    let mut closed = host(false);
    let mut notes = Vec::new();
    let started = play::start_with(&data, &game, &route, true, &mut closed, &mut |n| {
        notes.push(format!("{n:?}"))
    })
    .unwrap();
    assert_eq!(closed.asked.len(), 1);
    assert!(closed.asked[0].starts_with("open heroic://launch?appName=abc123"));
    assert_eq!(read(), ours, "Heroic, started by the link, reads the change");
    assert!(notes.iter().any(|n| n.contains(set)), "{notes:?}");
    started.finish();

    let written = std::fs::read(&settings).unwrap();
    let mut notes = Vec::new();
    let mut restarted = FakeHost {
        heroic_since: Some(std::time::SystemTime::now() + std::time::Duration::from_secs(1)),
        ..host(true)
    };
    let started = play::start_with(&data, &game, &route, true, &mut restarted, &mut |n| {
        notes.push(format!("{n:?}"))
    })
    .unwrap();
    unsafe { std::env::remove_var(native::ENV) };
    assert_eq!(
        std::fs::read(&settings).unwrap(),
        written,
        "settings that have it stay as they are"
    );
    assert!(
        notes.iter().any(|n| n.contains(
            "native: Heroic's settings for F1 Manager 2024 already have WINEDLLOVERRIDES with version=n,b"
        )),
        "{notes:?}"
    );
    started.finish();
}

#[cfg(target_os = "linux")]
#[test]
fn on_linux_a_heroic_copy_routes_through_heroic_and_a_plain_folder_is_refused() {
    let t = Tree::new("heroic-route");
    let game = game(&t);
    let heroic = t.0.join("heroic");
    std::fs::create_dir_all(heroic.join("legendaryConfig/legendary")).unwrap();
    let file = heroic.join("legendaryConfig/legendary/installed.json");
    std::fs::write(
        &file,
        serde_json::json!({ "abc": { "app_name": "abc", "install_path": game, "executable": "F1Manager24.exe" } })
            .to_string(),
    )
    .unwrap();
    let how = crate::games::How {
        direct: false,
        start_store: true,
    };
    let route = play::route_among(&game, how, &[], std::slice::from_ref(&file)).unwrap();
    assert!(matches!(route, play::Route::Heroic(a) if a.app_name == "abc"));
    assert!(play::route_among(&game, how, &[], &[]).is_err());
}

#[test]
fn a_heroic_copy_is_found_through_the_store_detection() {
    let t = Tree::new("heroic-find");
    let game = game(&t);
    let file = t.file(
        "heroic/legendaryConfig/legendary/installed.json",
        serde_json::json!({ "abc": { "app_name": "abc", "install_path": game, "executable": "F1Manager24.exe" } })
            .to_string()
            .as_bytes(),
    );
    let config = Config::default();
    let probe = Probe {
        config: &config,
        steam_roots: Vec::new(),
        epic_manifests: Vec::new(),
        legendary_installs: vec![file],
    };
    let found = DEF.find(&probe);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].dir, game);
    assert!(matches!(found[0].store, Some(StoreId::Epic { .. })));
}

fn relaunching(grace_ms: u64) -> crate::games::Followed {
    crate::games::Followed::new(100, play::EXE).relaunching(crate::games::Relaunch::new(
        std::time::Duration::from_millis(grace_ms),
        play::hold,
    ))
}

#[test]
fn a_followed_game_without_relaunch_ends_with_its_pid() {
    let f = crate::games::Followed::new(100, play::EXE);
    let now = std::time::Instant::now();
    assert!(f.running_among(&[100, 7], now));
    assert!(
        !f.running_among(&[7], now),
        "another process of the name isn't the game"
    );
    assert!(!f.running_among(&[], now));
}

#[test]
fn a_relaunched_game_keeps_the_session_by_its_exe_name_through_the_gap() {
    let f = relaunching(60_000);
    let now = std::time::Instant::now();
    assert!(f.running_among(&[100], now));
    assert!(
        f.running_among(&[], now + std::time::Duration::from_secs(5)),
        "in the gap"
    );
    assert!(
        f.running_among(&[222], now + std::time::Duration::from_secs(6)),
        "the restart has another pid"
    );
    assert!(
        f.running_among(&[], now + std::time::Duration::from_secs(50)),
        "the gap counts from the restart's last sighting"
    );
    assert!(
        !f.running_among(&[], now + std::time::Duration::from_secs(70)),
        "past the grace it is over"
    );
}

#[test]
fn the_gap_of_a_relaunch_holds_back_the_restore_until_the_grace_is_over() {
    let t = Tree::new("hold");
    let data = t.0.join("data");
    let f = relaunching(60_000);
    assert!(f.running_among(&[], std::time::Instant::now()));
    let e = play::restore(&data).unwrap_err().to_string();
    assert!(e.contains("starting"), "{e}");
}

#[test]
fn the_restore_waits_for_a_starting_game_and_any_process_of_it() {
    let t = Tree::new("hold-start");
    let data = t.0.join("data");
    play::hold(std::time::Duration::from_secs(30));
    let e = play::restore(&data).unwrap_err().to_string();
    assert!(e.contains("starting"), "{e}");
}

#[test]
fn the_route_choice_follows_the_stores_without_cfg() {
    let steam = |t: &Tree| steam_install(t, Path::new("g"));
    let t = Tree::new("choose");
    let epic = || Some(epic_app("ns", "item", "app"));
    let heroic = || {
        Some(crate::games::heroic::HeroicApp {
            app_name: "abc".into(),
            dir: PathBuf::from("g"),
            config_root: Some(PathBuf::from("h")),
        })
    };
    assert!(matches!(
        play::choose(true, None, epic(), None, false),
        Ok(play::Route::Epic(_))
    ));
    assert!(matches!(
        play::choose(true, None, epic(), None, true),
        Ok(play::Route::Direct)
    ));
    assert!(matches!(
        play::choose(true, Some(steam(&t)), epic(), None, false),
        Ok(play::Route::Steam(_))
    ));
    assert!(matches!(
        play::choose(true, None, Some(epic_app("", "item", "app")), None, false),
        Ok(play::Route::Direct)
    ));
    assert!(matches!(
        play::choose(true, None, None, None, false),
        Ok(play::Route::Direct)
    ));
    assert!(matches!(
        play::choose(false, None, None, heroic(), false),
        Ok(play::Route::Heroic(_))
    ));
    assert!(play::choose(false, None, None, heroic(), true).is_err());
    assert!(play::choose(false, None, epic(), None, false).is_err());
    assert!(play::choose(false, None, None, None, false).is_err());
    let no_root = crate::games::heroic::HeroicApp {
        config_root: None,
        ..heroic().unwrap()
    };
    assert!(play::choose(false, None, None, Some(no_root), false).is_err());
}

#[test]
fn the_native_loader_gate_names_why_own_id_tracks_are_off() {
    let t = Tree::new("native-unknown-exe");
    let game = game(&t);
    let build_dir = t.0.join("build");
    let dist = dist(&t);
    let why = native::own_ids_off(&build_dir, &game, Some(&dist)).unwrap();
    assert!(why.contains("isn't one the native loader knows yet"), "{why}");
    let why = native::own_ids_off(&build_dir, &game, None).unwrap();
    assert!(why.contains("isn't installed"), "{why}");
}

#[test]
fn arm_no_longer_refuses_a_build_it_cannot_arm_the_tracks_for() {
    let t = Tree::new("native-no-problem");
    let game = game(&t);
    let mut built = build::Built {
        native: vec![("swofty.mp".to_owned(), vec!["race.read".to_owned()])],
        ..build::Built::default()
    };
    arm_known(&t.0.join("build"), &game, Some(&dist(&t)), &mut built).unwrap();
    assert!(built.problems.is_empty());
}

#[test]
fn stand_ins_are_left_out_with_a_log_line_when_own_ids_are_off() {
    let stand = vec![build::apply::StandIn {
        id: 29,
        name: "Autopolis".to_owned(),
        base: 5,
        addon: Some(("x.auto".to_owned(), "Auto".to_owned())),
    }];
    let (made, line) = build::standins_to_build(&stand, None);
    assert_eq!((made.len(), line), (1, None));
    let (made, line) = build::standins_to_build(&stand, Some("the game build isn't supported"));
    assert!(made.is_empty());
    let line = line.unwrap();
    assert!(
        line.contains("stand-ins left out")
            && line.contains("Autopolis (id 29)")
            && line.contains("isn't supported"),
        "{line}"
    );
    assert_eq!(build::standins_to_build(&[], Some("why")), (Vec::new(), None));
}

fn epic_item(t: &Tree, dir: &Path, launch: &str) {
    let item = serde_json::json!({ "InstallLocation": dir, "LaunchExecutable": launch });
    t.file("Manifests/f1m.item", item.to_string().as_bytes());
}

#[test]
fn an_epic_item_naming_another_exe_falls_back_to_the_exe_in_the_install_folder() {
    let t = Tree::new("epic-fallback");
    let dir = t.0.join("Epic/F1Manager2024");
    t.file(
        "Epic/F1Manager2024/F1Manager24/Binaries/Win64/F1Manager24.exe",
        b"MZ",
    );
    epic_item(
        &t,
        &dir,
        "F1Manager24/Binaries/Win64/F1Manager24-Win64-Shipping.exe",
    );
    let config = Config::default();
    let found = DEF.find(&probe(&config, &[], &[t.0.join("Manifests")]));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].dir, dir);
}

#[test]
fn an_epic_item_with_no_game_exe_in_its_folder_is_not_a_copy() {
    let t = Tree::new("epic-empty");
    let dir = t.0.join("Epic/F1Manager2024");
    t.file("Epic/F1Manager2024/readme.txt", b"x");
    epic_item(&t, &dir, "F1Manager24.exe");
    let config = Config::default();
    assert!(
        DEF.find(&probe(&config, &[], &[t.0.join("Manifests")]))
            .is_empty()
    );
}

#[test]
fn settings_and_play_find_the_same_epic_only_copy() {
    let t = Tree::new("epic-same");
    let dir = t.0.join("Epic/F1Manager2024");
    t.file("Epic/F1Manager2024/F1Manager24.exe", b"MZ");
    epic_item(&t, &dir, "F1Manager24.exe");
    let config = Config::default();
    let p = probe(&config, &[], &[t.0.join("Manifests")]);
    let settings_copies = DEF.find(&p);
    let settings_copy = crate::games::detect::play_copy(DEF.info, &settings_copies, None).cloned();
    assert_eq!(settings_copy.as_ref().map(|f| &f.dir), Some(&dir));
    assert_eq!(DEF.play_copy_in(&p), settings_copy);
}

#[test]
fn a_folder_added_by_hand_is_a_copy_when_it_holds_the_game_exe() {
    let t = Tree::new("added");
    let dir = t.0.join("Mine/F1 Manager 2024");
    t.file("Mine/F1 Manager 2024/Binaries/Win64/F1Manager24.exe", b"MZ");
    let mut config = Config::default();
    crate::games::detect::add_folder(&mut config, DEF.info, &dir).unwrap();
    assert_eq!(config.game_copies.get("f1_manager_24"), Some(&dir));
    let found = DEF.find(&probe(&config, &[], &[]));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].dir, dir);
    assert_eq!(found[0].store, None);
    assert_eq!(
        DEF.play_copy_in(&probe(&config, &[], &[])).map(|f| f.dir),
        Some(dir.clone())
    );
    crate::games::detect::add_folder(&mut config, DEF.info, &dir).unwrap();
    assert_eq!(config.game_folders["f1_manager_24"].len(), 1);
}

#[test]
fn the_games_nested_folder_is_added_as_the_install_folder_around_it() {
    let t = Tree::new("added-nested");
    let root = t.0.join("Epic/F1Manager2024");
    t.file("Epic/F1Manager2024/F1Manager24.exe", b"MZ");
    t.file(
        "Epic/F1Manager2024/F1Manager24/Binaries/Win64/F1Manager24.exe",
        b"MZ",
    );
    let mut config = Config::default();
    crate::games::detect::add_folder(&mut config, DEF.info, &root.join("F1Manager24")).unwrap();
    assert_eq!(config.game_copies.get("f1_manager_24"), Some(&root));
    assert_eq!(config.game_folders["f1_manager_24"], vec![root.clone()]);
    crate::games::detect::add_folder(&mut config, DEF.info, &root).unwrap();
    assert_eq!(config.game_folders["f1_manager_24"].len(), 1);
}

fn saved_folders(config: &mut Config, dirs: &[&Path], picked: &Path) {
    config.game_folders.insert(
        "f1_manager_24".into(),
        dirs.iter().map(|d| d.to_path_buf()).collect(),
    );
    config
        .game_copies
        .insert("f1_manager_24".into(), picked.to_path_buf());
}

#[test]
fn a_saved_nested_folder_is_read_as_the_steam_copy_around_it() {
    let t = Tree::new("saved-nested-steam");
    let steam = t.steam_root();
    let root = t.steam_copy(
        "1",
        &["F1Manager24.exe", "F1Manager24/Binaries/Win64/F1Manager24.exe"],
    );
    let nested = root.join("F1Manager24");
    let mine = t.0.join("Mine");
    t.file("Mine/F1Manager24.exe", b"MZ");
    let mut config = Config::default();
    saved_folders(&mut config, &[&nested, &mine, &root], &nested);
    let p = probe(&config, &[steam], &[]);
    let found = DEF.find(&p);
    assert_eq!(
        found.iter().map(|f| f.dir.clone()).collect::<Vec<_>>(),
        vec![root.clone(), mine]
    );
    let copy = DEF.play_copy_in(&p).unwrap();
    assert_eq!(copy.dir, root);
    assert!(copy.store.is_some());
}

#[test]
fn a_nested_folder_is_known_by_its_shape_when_the_folder_around_it_has_no_exe() {
    let t = Tree::new("saved-nested-shape");
    let root = t.0.join("Epic/F1Manager2024");
    t.file(
        "Epic/F1Manager2024/F1Manager24/Binaries/Win64/F1Manager24.exe",
        b"MZ",
    );
    t.file("Epic/F1Manager2024/F1Manager24/Content/Paks/global.utoc", b"x");
    let nested = root.join("F1Manager24");
    let mut config = Config::default();
    saved_folders(&mut config, &[&nested], &nested);
    let p = probe(&config, &[], &[]);
    assert_eq!(DEF.play_copy_in(&p).map(|f| f.dir), Some(root.clone()));
    assert_eq!(DEF.find(&p).len(), 1);
    let mut added = Config::default();
    crate::games::detect::add_folder(&mut added, DEF.info, &nested).unwrap();
    assert_eq!(added.game_folders["f1_manager_24"], vec![root]);
}

#[test]
fn an_install_folder_named_for_the_game_is_not_taken_for_the_nested_one() {
    let t = Tree::new("named-root");
    let root = t.0.join("Games/F1Manager24");
    t.file(
        "Games/F1Manager24/F1Manager24/Binaries/Win64/F1Manager24.exe",
        b"MZ",
    );
    t.file("Games/F1Manager24/F1Manager24/Content/Paks/global.utoc", b"x");
    assert_eq!(crate::games::detect::game_root(DEF.info, &root), root);
}

#[test]
fn a_folder_without_the_games_paks_is_refused_once_before_the_build() {
    let t = Tree::new("no-paks");
    t.file("game/F1Manager24.exe", b"MZ");
    let game = t.0.join("game");
    let e = build::run(&t.0.join("data"), &game).unwrap_err().to_string();
    assert_eq!(
        e,
        format!(
            "this isn't the game's folder: {} has no F1Manager24/Content/Paks; choose the folder that holds \
             F1Manager24.exe and the F1Manager24 folder",
            game.display()
        )
    );
}

#[test]
fn a_folder_without_the_game_exe_is_refused_naming_the_exe() {
    let t = Tree::new("added-bad");
    let dir = t.0.join("Mine/Other");
    t.file("Mine/Other/F1_25.exe", b"MZ");
    let mut config = Config::default();
    let err = crate::games::detect::add_folder(&mut config, DEF.info, &dir).unwrap_err();
    assert!(err.contains("F1Manager24.exe"), "{err}");
    assert!(config.game_folders.is_empty() && config.game_copies.is_empty());
}

fn epic_copy(t: &Tree) -> PathBuf {
    let game = game(t);
    let exe = native::exe(&game);
    let mut pe = vec![0u8; 0x200];
    pe[..2].copy_from_slice(b"MZ");
    pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    pe[0x88..0x8c].copy_from_slice(&1_700_000_000u32.to_le_bytes());
    std::fs::write(&exe, pe).unwrap();
    game
}

#[test]
fn an_epic_copy_the_native_loader_does_not_know_can_not_take_tracks_of_their_own() {
    let t = Tree::new("epic-no-slots");
    let game = epic_copy(&t);
    assert!(
        native::own_ids_unavailable(&game),
        "an unknown build has no track.slots"
    );
    assert_eq!(
        build_support::check(&native::exe(&game)),
        build_support::Support::Unsupported
    );
    let play = Play;
    assert!(Launch::own_ids_unavailable(&play, &game));
    assert!(
        Launch::native_note(&play, &game).is_some_and(|n| n.contains("custom tracks need the Steam copy")
            || n.contains("Custom tracks need the Steam copy"))
    );
    assert!(
        !native::own_ids_unavailable(&t.0.join("nowhere")),
        "an exe that can't be read says nothing"
    );
}

#[test]
fn the_launchers_native_files_and_the_empty_swofty_folder_come_out_on_remove_addon_files() {
    let t = Tree::new("epic-restore");
    let store = addons::Store::new(&t.0.join("data"));
    let game = epic_copy(&t);
    let win64 = native::win64_dir(&game);
    let saved = t.0.join("saved/Paks");
    let want = vec![
        wanted(&t, "zzzz_swofty_P.pak", b"pak"),
        wanted(&t, "@win64/version.dll", b"MZ loader"),
        wanted(&t, "@win64/swofty/native/swofty_std.dll", b"MZ core"),
        wanted(&t, "@win64/swofty/native/arm.json", b"{}"),
    ];
    applied::apply(&store, &game, &saved, &want, "i").unwrap();
    assert!(win64.join("swofty/native").is_dir());
    applied::restore(&store, "i").unwrap();
    assert!(!win64.join("version.dll").exists());
    assert!(!win64.join("swofty/native").exists());
    assert!(!win64.join("swofty").exists(), "the empty swofty folder goes too");
    assert!(win64.join("F1Manager24.exe").is_file());
}

#[test]
fn restore_leaves_a_swofty_folder_that_holds_a_file_the_launcher_did_not_place() {
    let t = Tree::new("epic-restore-foreign");
    let store = addons::Store::new(&t.0.join("data"));
    let game = epic_copy(&t);
    let win64 = native::win64_dir(&game);
    let saved = t.0.join("saved/Paks");
    let want = vec![wanted(&t, "@win64/swofty/native/arm.json", b"{}")];
    applied::apply(&store, &game, &saved, &want, "i").unwrap();
    std::fs::write(win64.join("swofty/notes.txt"), b"mine").unwrap();
    applied::restore(&store, "i").unwrap();
    assert!(!win64.join("swofty/native").exists());
    assert_eq!(std::fs::read(win64.join("swofty/notes.txt")).unwrap(), b"mine");
}

#[test]
fn heroic_saved_follows_the_configured_wine_or_proton_prefix() {
    for sub in ["drive_c/users/player", "pfx/drive_c/users/steamuser"] {
        let t = Tree::new("heroic-saved");
        let app = crate::games::heroic::HeroicApp {
            app_name: "manager".into(),
            dir: t.0.join("moved/game"),
            config_root: Some(t.0.join("heroic")),
        };
        let prefix = t.0.join("Prefixes/F1 Manager");
        let cfg = serde_json::json!({"manager": {"winePrefix": prefix}});
        t.file("heroic/GamesConfig/manager.json", cfg.to_string().as_bytes());
        assert_eq!(heroic_saved(&app), None);
        let users = prefix.join(sub).parent().unwrap().to_owned();
        let local = prefix.join(sub).join("AppData/Local");
        std::fs::create_dir_all(&local).unwrap();
        let saved = local.canonicalize().unwrap().join(SAVED_DIR);
        assert_eq!(heroic_saved(&app).as_ref(), Some(&saved));
        assert!(!saved.exists());
        std::fs::create_dir_all(saved.join("SaveGames")).unwrap();
        std::fs::create_dir_all(users.join("Public/AppData/Local")).unwrap();
        assert_eq!(heroic_saved(&app), Some(saved));
        std::fs::create_dir_all(users.join("another/AppData/Local/F1Manager24/Saved")).unwrap();
        assert_eq!(heroic_saved(&app), None);
    }
}

#[test]
fn a_copy_with_an_egstore_folder_is_followed_through_the_epic_restart() {
    let t = Tree::new("egstore");
    t.file("Epic/F1Manager2024/F1Manager24.exe", b"MZ");
    let epic = t.0.join("Epic/F1Manager2024");
    assert!(!play::relaunches(&epic));
    std::fs::create_dir_all(epic.join(".egstore")).unwrap();
    assert!(play::relaunches(&epic));
    let steam = t.0.join("Steam/F1Manager2024");
    t.file("Steam/F1Manager2024/F1Manager24.exe", b"MZ");
    assert!(!play::relaunches(&steam));
}

#[test]
fn a_copy_in_another_accounts_folder_is_named_before_its_exe_starts() {
    let other = |game: &str| play::other_account(Path::new(game), Path::new("/Users/User"));
    let said = other("/Users/Sam/Epic Games/F1Manager2024")
        .unwrap()
        .replace('\\', "/");
    assert!(said.contains(" in /Users/Sam, the folder"), "{said}");
    for own in [
        "/Users/User/Epic Games/F1Manager2024",
        "/users/USER/Epic Games/F1Manager2024",
        "/Users/Public/F1Manager2024",
        "/Program Files/Epic Games/F1Manager2024",
        "/Games/F1Manager2024",
        "/Users/F1Manager2024",
        "/",
    ] {
        assert_eq!(other(own), None, "{own}");
    }
    assert_eq!(
        play::other_account(Path::new("/Users/Sam/Game"), Path::new("")),
        None
    );
}

#[test]
fn a_restart_counts_only_when_it_runs_from_the_game_folder() {
    let dir = Path::new(r"E:\Games\F1Manager2024");
    assert!(crate::games::runs_from(
        r#""E:\Games\F1Manager2024\F1Manager24\Binaries\Win64\F1Manager24.exe" -EpicPortal"#,
        dir
    ));
    assert!(crate::games::runs_from(
        "e:/games/f1manager2024/F1Manager24.exe",
        dir
    ));
    assert!(!crate::games::runs_from(r"D:\Other\F1Manager24.exe", dir));
}

#[test]
fn a_rebuild_names_which_of_its_inputs_changed() {
    let parts = |lines: &[&str]| lines.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>();
    let old = "launcher 1.13.6\npicks 1\na.one 1.0.0 5 0\na.two 1.0.0 5 0";
    let same = parts(&["launcher 1.13.6", "picks 1", "a.one 1.0.0 5 0", "a.two 1.0.0 5 0"]);
    assert_eq!(addons::changed_inputs(old, &same), "nothing");
    let order = parts(&["launcher 1.13.6", "picks 1", "a.two 1.0.0 5 0", "a.one 1.0.0 5 0"]);
    assert_eq!(addons::changed_inputs(old, &order), "load order");
    let new = parts(&["launcher 1.13.8", "picks 1", "a.one 1.0.1 6 0", "a.new 1.0.0 5 0"]);
    assert_eq!(
        addons::changed_inputs(old, &new),
        "launcher version, version of a.one, manifest of a.one, enabled add-ons (a.new on), \
         enabled add-ons (a.two off)"
    );
}

#[test]
fn paks_that_replace_the_database_are_named_and_others_are_not() {
    let players: Vec<String> = [
        "Saved/Paks/F1 Manager 2026 [Modular]/DataBase/Lite Version/Sector33DatabaseLite_P.pak",
        "Saved/Paks/CMDesigns 2026 My Team/cars_P.pak",
        "Content/Paks/zz_helmets_P.pak",
    ]
    .map(String::from)
    .to_vec();
    let found = applied::database_overrides(&players);
    assert_eq!(found, vec![&players[0]]);
    let note = applied::database_override_note(&players).unwrap();
    assert!(note.contains("Sector33DatabaseLite_P.pak") && note.contains("remove them"));
    assert!(!note.contains("helmets"));
    assert_eq!(applied::database_override_note(&players[1..]), None);
}

#[test]
fn hand_placed_mods_are_warned_about_only_with_a_season_on() {
    use crate::platform::ClientNote;
    let players: Vec<String> = [
        "Cars/cars_P.pak",
        "Cars/cars_P.ucas",
        "Helmets/helmets_P.utoc",
        "Liveries/one/a_P.pak",
        "Saved/Paks/UI/ui_P.pak",
        "Teams Extra/teams_P.pak",
        "loose_P.ucas",
        "loose_P.utoc",
        "~mods/extra/b_P.pak",
        "LogicMods/logic_P.pak",
        "notes/readme.txt",
        "zzzz_swofty_old_P.pak",
    ]
    .map(String::from)
    .to_vec();
    assert!(applied::players_paks_notes(&players, false).is_empty());
    let warned = |players: &[String]| match &applied::players_paks_notes(players, true)[..] {
        [ClientNote::GameFiles(line)] => line.clone(),
        other => panic!("one warning: {other:?}"),
    };
    let line = warned(&players);
    assert!(
        line.contains(": Cars, Helmets, Liveries, Saved/Paks/UI and 3 more."),
        "{line}"
    );
    let content = warned(&players[..1]);
    assert!(
        content.contains("out of F1Manager24/Content/Paks.") && !content.contains("Saved"),
        "{content}"
    );
    let saved = warned(&players[4..5]);
    assert!(
        saved.contains("Saved") && !saved.contains("Content/Paks"),
        "{saved}"
    );
    let harmless = ["LogicMods/logic_P.pak", "notes/readme.txt"].map(String::from);
    assert!(applied::players_paks_notes(&harmless, true).is_empty());

    let database = ["DataBase/db_P.pak".to_owned()];
    for season_on in [false, true] {
        assert!(matches!(
            applied::players_paks_notes(&database, season_on)[..],
            [ClientNote::Log(_)]
        ));
    }
}

#[test]
fn a_season_is_on_while_an_addon_with_a_career_type_is() {
    use crate::games::Addons as _;
    let t = Tree::new("season-on");
    let data = t.0.join("data");
    let src = ui_addon(&t, "src/o", "a.ui", "f1_manager_24");
    t.file(
        "src/o/registry/career.json",
        serde_json::json!({ "records": [
            { "registry": "career", "key": "2021", "data": { "name": "2021 Season", "year": 2021 } }
        ] })
        .to_string()
        .as_bytes(),
    );
    let players = ["Cars/cars_P.pak".to_owned()];
    let warned = || !play::players_paks_said(&data, &players).is_empty();
    assert!(!warned());
    addons::Store::new(&data).install_folder(&src, None).unwrap();
    assert!(warned());
    SHELF.set_enabled(&data, "a.ui", false).unwrap();
    assert!(!warned());
}

#[test]
fn other_launcher_processes_are_found_without_this_one_and_named_in_the_notice() {
    assert_eq!(play::other_launchers_among(&[12, 7, 12, 99], 99), vec![7, 12]);
    assert!(play::other_launchers_among(&[5], 5).is_empty());
    assert_eq!(play::other_launchers_line(&[]), None);
    let line = play::other_launchers_line(&[7, 12]).unwrap();
    assert!(
        line.starts_with("Another Swofty Launcher is running (pid 7, 12)")
            && line.contains("close every launcher window"),
        "{line}"
    );
}

#[test]
fn an_addon_update_and_removal_wait_for_the_apply_that_reads_the_addons() {
    let t = Tree::new("update-waits");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    store
        .install_folder(&ui_addon(&t, "src/one", "a.wait", "f1_manager_24"), None)
        .unwrap();
    let held = play::applying();
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            let again = addons::Store::new(&data);
            again
                .install_folder(&ui_addon(&t, "src/two", "a.wait", "f1_manager_24"), None)
                .unwrap();
            again.uninstall("a.wait").unwrap();
            done.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!done.load(std::sync::atomic::Ordering::SeqCst));
        assert!(store.addons_dir().join("a.wait").is_dir());
        drop(held);
    });
    assert!(done.load(std::sync::atomic::Ordering::SeqCst));
    assert!(!store.addons_dir().join("a.wait").exists());
}

#[test]
fn the_players_own_copy_stays_when_a_file_goes_over_it_or_after_an_uninstall() {
    use crate::store::replaced;
    let t = Tree::new("keep-own");
    let data = t.0.join("data");
    let store = addons::Store::new(&data);
    let source = |name: &str, code: &str| {
        let dir = ui_addon(&t, &format!("{name}/a.one"), "a.one", "f1_manager_24");
        std::fs::write(dir.join("own.txt"), code).unwrap();
        dir
    };
    let code = |dir: &Path| std::fs::read_to_string(dir.join("own.txt")).unwrap();
    let kept = || {
        replaced::take_news(&data)
            .into_iter()
            .map(|(_, at)| at)
            .collect::<Vec<_>>()
    };
    let install = |src: &Path| store.install(src).remove(0).unwrap().dir;
    let (mine, host) = (source("mine", "mine"), source("host", "host"));

    let dest = install(&mine);
    install(&mine);
    assert!(kept().is_empty(), "nothing was there, then the same files");
    install(&host);
    let over = kept();
    assert_eq!((over.len(), &*code(&over[0]), &*code(&dest)), (1, "mine", "host"));
    assert!(over[0].starts_with(replaced::dir(&data, "f1_manager_24")));

    install(&over[0]);
    assert_eq!((code(&dest), kept().len()), ("mine".to_owned(), 1));
    store.uninstall("a.one").unwrap();
    let removed = kept();
    assert_eq!((removed.len(), &*code(&removed[0])), (1, "mine"));
    crate::games::recover_interrupted_installs(&data);
    assert!(!dest.exists());
    install(&host);
    assert_eq!((&*code(&removed[0]), &*code(&dest)), ("mine", "host"));
}

#[test]
fn play_places_nothing_when_a_track_is_left_out_while_building() {
    use crate::games::Addons as _;
    let t = Tree::new("track-left-out");
    let data = t.0.join("data");
    let game = game(&t);
    let stock = snapshot(&game);
    let src = ui_addon(&t, "src/o", "a.track", "f1_manager_24");
    t.file(
        "src/o/registry/track.json",
        serde_json::json!({ "records": [{ "registry": "track", "key": "korea", "data": {
            "slot": "sochi", "base": "bahrain", "layout": "lines/korea.line.json", "name": "Korea" } }] })
        .to_string()
        .as_bytes(),
    );
    t.file(
        "src/o/lines/korea.line.json",
        br#"{ "lap": [[0, 0, 0]], "pit": [[0, 0, 0]], "start": [0, 0, 0], "thinning": 2 }"#,
    );
    let store = addons::Store::new(&data);
    store.install_folder(&src, None).unwrap();
    assert!(SHELF.core_problems(&data).is_empty(), "only the build finds it");

    let mut host = FakeHost::default();
    let e = play::start_with(&data, &game, &play::Route::Direct, true, &mut host, &mut |_| {})
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("isn't whole, so nothing was placed in the game"),
        "{e}"
    );
    assert!(e.contains("track korea is left out"), "{e}");
    assert!(
        host.asked.is_empty() && host.launched.is_none(),
        "{:?}",
        host.asked
    );
    assert!(applied::Applied::read(&store).is_none());
    assert_eq!(snapshot(&game), stock);
}

fn built_with_a_plugin(t: &Tree) -> build::Built {
    build::Built {
        plugins: vec![plugins::Shipped {
            src: t.file("addon/native/x.dll", b"MZ plugin"),
            plugin: plugins::Plugin {
                file: "000-you.mod-0.dll".into(),
                addon: "you.mod".into(),
                name: "Mod".into(),
                version: "1.0.0".into(),
                dir: "dir".into(),
                data: "data".into(),
                options: serde_json::Map::new(),
            },
        }],
        ..build::Built::default()
    }
}

#[test]
fn a_plugin_is_placed_with_plugins_json_and_restore_and_the_sweep_take_it_out() {
    crate::games::f1_manager_24::native::switch_api_on_for_test();
    let t = Tree::new("plugins-apply");
    let game = game(&t);
    let dist = dist(&t);
    t.file("dist/version.dll", &[b"MZ ", native::LOADER_MARK].concat());
    let build_dir = t.0.join("build");
    let mut built = built_with_a_plugin(&t);
    arm_known(&build_dir, &game, Some(&dist), &mut built).unwrap();
    let names: Vec<&str> = built.files.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "@win64/version.dll",
            "@win64/swofty/native/swofty_std.dll",
            "@win64/swofty/native/arm.json",
            "@win64/swofty/native/plugins.json",
            "@win64/swofty/native/plugins/000-you.mod-0.dll",
        ]
    );
    let arm: native::Arm = crate::read_json(&build_dir.join("native").join(native::ARM_FILE)).unwrap();
    assert_eq!(arm.capabilities.iter().filter(|c| *c == native::API).count(), 1);
    assert!(!arm.addons.contains_key("you.mod"));
    let listed: plugins::PluginsFile = crate::read_json(&built.files[3].src).unwrap();
    assert_eq!(listed.schema, plugins::SCHEMA);
    assert_eq!(listed.plugins, [built.plugins[0].plugin.clone()]);

    let store = addons::Store::new(&t.0.join("data"));
    let mods = applied::mods_dir(&game);
    let wanted: Vec<applied::Wanted> = built
        .files
        .iter()
        .map(|p| applied::Wanted {
            name: p.name.clone(),
            src: p.src.clone(),
        })
        .collect();
    let dll = native::native_dir(&game).join("plugins/000-you.mod-0.dll");
    let before = snapshot(&game);
    applied::apply(&store, &game, &mods, &wanted, "x").unwrap();
    assert!(dll.is_file());
    applied::restore(&store, "x").unwrap();
    assert_eq!(snapshot(&game), before);
    assert!(!native::native_dir(&game).exists());

    applied::apply(&store, &game, &mods, &wanted, "x").unwrap();
    applied::sweep_in(&game, None);
    assert_eq!(snapshot(&game), before);
}

#[test]
fn scripts_alone_place_the_core_for_api_and_nothing_else_is_armed() {
    crate::games::f1_manager_24::native::switch_api_on_for_test();
    let t = Tree::new("api-scripts");
    let game = game(&t);
    let dist = dist(&t);
    let build_dir = t.0.join("build");
    let mut built = build::Built {
        scripts: true,
        ..build::Built::default()
    };
    arm_known(&build_dir, &game, Some(&dist), &mut built).unwrap();
    let arm: native::Arm = crate::read_json(&build_dir.join("native").join(native::ARM_FILE)).unwrap();
    assert_eq!(arm.capabilities, [native::API]);
    assert!(arm.addons.is_empty());
    assert_eq!(built.files.len(), 3);
    assert_eq!(arm.backups, native::game_path(&t.0.join("career-backups")));
}

#[test]
fn the_core_is_told_the_launchers_own_folder_of_career_backups() {
    let root = Path::new("data");
    assert_eq!(
        build::build_dir(root).with_file_name(saves::BACKUPS_DIR),
        root.join(saves::BACKUPS)
    );
    assert_eq!(
        native::arm_of(&[("a".into(), vec!["career.live".into()])], "abc")
            .unwrap()
            .backups,
        ""
    );
}

#[test]
fn an_unknown_game_build_gets_no_plugin_and_one_warning_says_so() {
    crate::games::f1_manager_24::native::switch_api_on_for_test();
    let t = Tree::new("plugins-unknown");
    let game = game(&t);
    let dist = dist(&t);
    let mut built = built_with_a_plugin(&t);
    native::arm_with(&t.0.join("build"), &game, Some(&dist), &mut built, |_| None).unwrap();
    assert!(built.files.is_empty());
    let said = built
        .warnings
        .iter()
        .filter(|w| w.contains("DLLs are not placed"))
        .count();
    assert_eq!(said, 1, "{:?}", built.warnings);
}

const CORE_NAME: &str = "@win64/swofty/native/swofty_std.dll";

fn refused() -> std::io::Error {
    std::io::Error::from(std::io::ErrorKind::PermissionDenied)
}

// A core placed once, and a new one to place over it.
fn placed_core(t: &Tree) -> (addons::Store, PathBuf, PathBuf, Vec<applied::Wanted>) {
    let store = addons::Store::new(&t.0.join("data"));
    let game = game(t);
    let mods = applied::mods_dir(&game);
    let old = [wanted(t, CORE_NAME, b"old core")];
    applied::apply(&store, &game, &mods, &old, "a").unwrap();
    let core = applied::target(&game, &mods, CORE_NAME);
    (store, game, core, vec![wanted(t, CORE_NAME, b"new core")])
}

fn aside(core: &Path) -> PathBuf {
    core.with_file_name("swofty_std.dll.swofty-old")
}

// Refuses to rename anything onto `core` while the file there is still in place.
fn held<'a>(core: &'a Path) -> impl Fn(&Path, &Path) -> std::io::Result<()> + 'a {
    move |from, to| match to == core && core.exists() {
        true => Err(refused()),
        false => std::fs::rename(from, to),
    }
}

#[test]
fn a_new_core_is_renamed_over_the_old_one() {
    let t = Tree::new("core_over");
    let (store, game, core, new) = placed_core(&t);
    let mods = applied::mods_dir(&game);
    applied::apply(&store, &game, &mods, &new, "b").unwrap();
    assert_eq!(std::fs::read(&core).unwrap(), b"new core");
    assert!(!aside(&core).exists());
}

#[test]
fn a_held_core_is_renamed_aside_and_deleted_by_the_next_apply() {
    let t = Tree::new("core_aside");
    let (store, game, core, new) = placed_core(&t);
    let mods = applied::mods_dir(&game);
    applied::apply_renaming(&store, &game, &mods, &new, "b", &held(&core)).unwrap();
    assert_eq!(std::fs::read(&core).unwrap(), b"new core");
    assert_eq!(std::fs::read(aside(&core)).unwrap(), b"old core");
    assert!(applied::foreign(&store, &game, &mods, &new).unwrap().is_empty());
    applied::apply(&store, &game, &mods, &new, "b").unwrap();
    assert!(!aside(&core).exists());

    std::fs::write(aside(&core), b"old core").unwrap();
    applied::restore(&store, "b").unwrap();
    assert!(!core.exists() && !aside(&core).exists());
}

#[test]
fn a_core_that_cannot_be_renamed_aside_stays_and_the_message_is_plain() {
    let t = Tree::new("core_stays");
    let (store, game, core, new) = placed_core(&t);
    let mods = applied::mods_dir(&game);
    let e = applied::apply_renaming(&store, &game, &mods, &new, "b", &|_, _| Err(refused()))
        .unwrap_err()
        .to_string();
    assert_eq!(e, applied::held_message("swofty_std.dll", false));
    assert_eq!(std::fs::read(&core).unwrap(), b"old core");
    assert!(applied::held_message("swofty_std.dll", true).starts_with("F1 Manager is still closing."));
}

#[test]
fn the_old_core_is_put_back_when_the_new_one_cannot_take_its_place() {
    let t = Tree::new("core_back");
    let (store, game, core, new) = placed_core(&t);
    let mods = applied::mods_dir(&game);
    let rename = |from: &Path, to: &Path| match from.to_string_lossy().ends_with(applied::PART) {
        true => Err(refused()),
        false => std::fs::rename(from, to),
    };
    applied::apply_renaming(&store, &game, &mods, &new, "b", &rename).unwrap_err();
    assert_eq!(std::fs::read(&core).unwrap(), b"old core");
    assert!(!aside(&core).exists());
    applied::apply(&store, &game, &mods, &new, "b").unwrap();
    assert_eq!(std::fs::read(&core).unwrap(), b"new core");
}

#[test]
fn with_the_api_off_a_dll_and_scripts_change_nothing_about_what_play_places() {
    let t = Tree::new("api-off");
    let game = game(&t);
    let dist = dist(&t);
    let places = |dir: &str, mut built: build::Built| {
        arm_known(&t.0.join(dir).join("build"), &game, Some(&dist), &mut built).unwrap();
        let names: Vec<String> = built.files.iter().map(|p| p.name.clone()).collect();
        let arm = t.0.join(dir).join("build/native").join(native::ARM_FILE);
        (names, std::fs::read_to_string(arm).ok(), built.warnings)
    };
    let asked = || build::Built {
        native: [("you.mod".to_owned(), vec!["game".to_owned()])].into(),
        ..build::Built::default()
    };
    let mut with = built_with_a_plugin(&t);
    with.scripts = true;
    with.native = asked().native;
    assert_eq!(places("with", with), places("without", asked()));

    let mut alone = built_with_a_plugin(&t);
    alone.scripts = true;
    assert_eq!(places("alone", alone), places("bare", build::Built::default()));
}
