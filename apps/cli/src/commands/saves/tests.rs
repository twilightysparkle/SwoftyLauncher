use std::path::{Path, PathBuf};

use swofty_core::GAME_EXE;
use swofty_core::game_folder::baseline::Identity;
use swofty_core::install::Game;
use swofty_core::saves::plain::{Plain, inject};
use swofty_core::saves::vault::Reason;

use super::session::before_session_at;
use super::*;

const DATA: &str = "savegame@profile#NXDSMWW.BWW";
const INDEX: &str = "savegame@profile#QKRHMYXE";

struct Fixture {
    root: PathBuf,
    store: Store,
    game: Game,
    steam: Location,
}

fn fixture(name: &str) -> Fixture {
    let root = std::env::temp_dir().join(format!("swofty-cli-saves-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(GAME_EXE), "exe").unwrap();
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir,
        user_reg: None,
    };
    let remote = root.join("steam/userdata/843502855/3059520/remote");
    std::fs::create_dir_all(&remote).unwrap();
    std::fs::write(remote.join(DATA), [1u8; 900]).unwrap();
    std::fs::write(remote.join(INDEX), [7u8; 416]).unwrap();
    Fixture {
        store: Store::new(root.join("data")),
        steam: Location::steam(&remote).unwrap(),
        game,
        root,
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn the_first_play_copies_the_steam_save_into_an_empty_store_and_plays_on_it() {
    let f = fixture("first");
    let b = before_session_at(
        &f.store,
        "default",
        &f.game,
        "s1",
        None,
        false,
        Some(f.steam.clone()),
    )
    .unwrap();
    let store = launcher_saves::remote_dir(&f.store.root, "default");
    assert_eq!(b.loc.layout, vault::Layout::Launcher);
    assert_eq!(b.loc.dir, store);
    assert_eq!(names(&store), [DATA, INDEX]);
    assert_eq!(std::fs::read(store.join(DATA)).unwrap(), vec![1u8; 900]);
    assert_eq!(names(&f.steam.dir), [DATA, INDEX]);
    let snaps = Vault::open(&f.store.root, "launcher-default")
        .unwrap()
        .list()
        .unwrap();
    assert!(
        snaps
            .iter()
            .any(|s| s.reason == Reason::Imported && s.layout == vault::Layout::Launcher)
    );
    std::fs::remove_dir_all(&f.root).ok();
}

#[test]
fn a_store_with_files_is_not_reseeded() {
    let f = fixture("kept");
    let store = launcher_saves::remote_dir(&f.store.root, "default");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::write(store.join(DATA), b"launcher career").unwrap();
    let b = before_session_at(
        &f.store,
        "default",
        &f.game,
        "s1",
        None,
        false,
        Some(f.steam.clone()),
    )
    .unwrap();
    assert_eq!(b.loc.layout, vault::Layout::Launcher);
    assert_eq!(names(&store), [DATA]);
    assert_eq!(std::fs::read(store.join(DATA)).unwrap(), b"launcher career");
    std::fs::remove_dir_all(&f.root).ok();
}

#[test]
fn one_session_on_steam_saves_and_a_profile_with_the_setting_off_use_steam() {
    let f = fixture("steam");
    let b = before_session_at(
        &f.store,
        "default",
        &f.game,
        "s1",
        None,
        true,
        Some(f.steam.clone()),
    )
    .unwrap();
    assert_eq!(b.loc.layout, vault::Layout::Steam);
    assert!(!launcher_saves::remote_dir(&f.store.root, "default").exists());
    f.store
        .update_profile("default", |p| {
            p.launcher_saves = false;
            Ok(())
        })
        .unwrap();
    let b = before_session_at(
        &f.store,
        "default",
        &f.game,
        "s2",
        None,
        false,
        Some(f.steam.clone()),
    )
    .unwrap();
    assert_eq!(b.loc.layout, vault::Layout::Steam);
    assert!(!launcher_saves::remote_dir(&f.store.root, "default").exists());
    std::fs::remove_dir_all(&f.root).ok();
}

#[test]
fn a_profile_with_launcher_saves_off_leaves_an_after_play_version_of_the_steam_save() {
    let f = fixture("after-steam");
    f.store
        .update_profile("default", |p| {
            p.launcher_saves = false;
            Ok(())
        })
        .unwrap();
    let b = before_session_at(
        &f.store,
        "default",
        &f.game,
        "s1",
        None,
        false,
        Some(f.steam.clone()),
    )
    .unwrap();
    std::fs::write(f.steam.dir.join(DATA), [9u8; 1200]).unwrap();
    after_session(Some(b));
    let snaps = Vault::of(&f.store.root, &f.steam).unwrap().list().unwrap();
    let last = snaps.iter().find(|s| s.reason == Reason::AfterSession).unwrap();
    assert_eq!(last.layout, vault::Layout::Steam);
    assert_eq!(last.session_id.as_deref(), Some("s1"));
    std::fs::remove_dir_all(&f.root).ok();
}

#[test]
fn the_vanilla_profile_always_plays_on_steam_saves() {
    let f = fixture("vanilla");
    let b = before_session_at(
        &f.store,
        "vanilla",
        &f.game,
        "s1",
        None,
        false,
        Some(f.steam.clone()),
    )
    .unwrap();
    assert_eq!(b.loc.layout, vault::Layout::Steam);
    assert!(!launcher_saves::root(&f.store.root).exists());
    std::fs::remove_dir_all(&f.root).ok();
}

#[test]
fn the_ea_copy_plays_on_the_launcher_saves_of_its_profile() {
    let f = fixture("ea");
    let ea_dir = f
        .root
        .join("pfx/drive_c/users/steamuser/AppData/Local/F1 25/savegame/ea/profile");
    std::fs::create_dir_all(&ea_dir).unwrap();
    std::fs::write(ea_dir.join("NXDSMWW.BWW"), [3u8; 64]).unwrap();
    let ea = Location::ea(&ea_dir, "steamuser");
    let b = before_session_at(&f.store, "default", &f.game, "s1", None, false, Some(ea)).unwrap();
    assert_eq!(b.loc.layout, vault::Layout::LauncherEa);
    let stored = launcher_saves::ea_dir(&f.store.root, "default");
    assert_eq!(std::fs::read(stored.join("NXDSMWW.BWW")).unwrap(), [3u8; 64]);
    std::fs::remove_dir_all(&f.root).ok();
}

fn play(f: &Fixture, profile: &str, session: &str) -> Option<super::session::Before> {
    before_session_at(
        &f.store,
        profile,
        &f.game,
        session,
        None,
        false,
        Some(f.steam.clone()),
    )
}

fn ask_restore(f: &Fixture, source: &str) -> std::path::PathBuf {
    let root = Plain::of_source(&f.store.root, source).root;
    inject::ask(&root, 3, "gm_my_team", true, 50).unwrap();
    root
}

fn newest(f: &Fixture, source: &str) -> vault::Snapshot {
    let snaps = Vault::open(&f.store.root, source).unwrap().list().unwrap();
    snaps.into_iter().max_by_key(|s| s.at).unwrap()
}

#[test]
fn a_waiting_restore_pins_the_copy_of_the_save_from_right_before_it() {
    let f = fixture("restore-pin");
    let source = play(&f, "default", "s1").unwrap().loc.source;
    let vault = Vault::open(&f.store.root, &source).unwrap();
    let pinned = |v: &Vault| {
        v.list()
            .unwrap()
            .into_iter()
            .filter(|s| s.pinned.iter().any(|p| p == vault::BEFORE_RESTORE))
            .collect::<Vec<_>>()
    };
    assert!(pinned(&vault).is_empty(), "no restore waits");
    let root = ask_restore(&f, &source);
    play(&f, "default", "s2").unwrap();
    assert_eq!(pinned(&vault).len(), 1, "the unchanged save's version is pinned");
    assert_eq!(inject::pending(&root).len(), 1, "the restore still runs");
    let store = launcher_saves::remote_dir(&f.store.root, "default");
    std::fs::write(store.join(DATA), [5u8; 901]).unwrap();
    play(&f, "default", "s3").unwrap();
    assert!(
        pinned(&vault)
            .iter()
            .any(|s| s.files.iter().any(|x| x.size == 901)),
        "the changed save's version is pinned"
    );
    std::fs::remove_dir_all(&f.root).ok();
}

#[test]
fn a_restore_does_not_run_when_the_save_could_not_be_copied() {
    let f = fixture("restore-no-copy");
    let source = play(&f, "default", "s1").unwrap().loc.source;
    let root = ask_restore(&f, &source);
    let blobs = Vault::open(&f.store.root, &source).unwrap().dir.join("blobs");
    std::fs::remove_dir_all(&blobs).unwrap();
    std::fs::write(&blobs, b"in the way").unwrap();
    let store = launcher_saves::remote_dir(&f.store.root, "default");
    std::fs::write(store.join(DATA), [5u8; 901]).unwrap();
    play(&f, "default", "s2");
    assert!(inject::pending(&root).is_empty());
    let answers = inject::answers(&root);
    assert_eq!(answers.len(), 1);
    assert!(!answers[0].ok);
    assert_eq!(answers[0].detail, inject::NO_COPY);
    assert_eq!(inject::Refused::read(&f.store.root).unwrap().modes, ["my_team"]);
    assert_eq!(std::fs::read(store.join(DATA)).unwrap(), [5u8; 901]);
    std::fs::remove_file(&blobs).unwrap();
    ask_restore(&f, &source);
    play(&f, "default", "s3").unwrap();
    assert_eq!(inject::pending(&root).len(), 1, "with a copy the restore runs");
    assert_eq!(inject::Refused::read(&f.store.root), None);
    std::fs::remove_dir_all(&f.root).ok();
}

#[test]
fn a_vanilla_session_leaves_a_waiting_restore_waiting_and_pins_nothing_for_it() {
    let f = fixture("restore-vanilla");
    let source = f.steam.source.clone();
    let root = ask_restore(&f, &source);
    play(&f, "vanilla", "s1").unwrap();
    assert_eq!(inject::pending(&root).len(), 1);
    assert!(
        !newest(&f, &source)
            .pinned
            .iter()
            .any(|p| p == vault::BEFORE_RESTORE)
    );
    std::fs::remove_dir_all(&f.root).ok();
}

#[test]
fn a_restore_gets_its_copy_when_no_steam_save_folder_is_found() {
    let f = fixture("restore-no-steam");
    let store = launcher_saves::remote_dir(&f.store.root, "default");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::write(store.join(DATA), b"launcher career").unwrap();
    let root = ask_restore(&f, "launcher-default");
    let b = before_session_at(&f.store, "default", &f.game, "s1", None, false, None).unwrap();
    assert_eq!(b.loc.dir, store);
    assert_eq!(inject::pending(&root).len(), 1, "the restore runs");
    let copy = newest(&f, "launcher-default");
    assert!(copy.pinned.iter().any(|p| p == vault::BEFORE_RESTORE));
    assert_eq!(copy.files.len(), 1);
    std::fs::remove_dir_all(&f.root).ok();
}

#[test]
fn a_restore_into_a_save_that_is_not_found_does_not_run() {
    let f = fixture("restore-no-save");
    f.store
        .update_profile("default", |p| {
            p.launcher_saves = false;
            Ok(())
        })
        .unwrap();
    swofty_core::saves::plain::remember_copy_source(&f.store.root, &f.steam.source);
    let root = ask_restore(&f, &f.steam.source);
    assert!(before_session_at(&f.store, "default", &f.game, "s1", None, false, None).is_none());
    assert!(inject::pending(&root).is_empty());
    assert_eq!(inject::Refused::read(&f.store.root).unwrap().modes, ["my_team"]);
    std::fs::remove_dir_all(&f.root).ok();
}
