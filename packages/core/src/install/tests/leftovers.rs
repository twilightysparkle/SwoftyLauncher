//! Restores of a session whose folders Windows will not remove.

use std::path::PathBuf;

use super::super::*;
use crate::addons::storage;
use crate::game_folder::baseline::{Identity, Objects, sha256_bytes};
use crate::game_folder::journal::{Journal, Op};

struct Session {
    root: PathBuf,
    data: PathBuf,
    game: Game,
}

impl Session {
    /// A committed journal that replaced `a.erp` and made `swofty/ui/menu.bin`, with the game folder as
    /// the install left it.
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("swofty-leftovers-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let data = root.join("data");
        let dir = root.join("OneDrive/F1 25");
        std::fs::create_dir_all(dir.join("swofty/ui")).unwrap();
        for (rel, body) in [
            (crate::GAME_EXE, "exe"),
            ("a.erp", "mod"),
            ("swofty/ui/menu.bin", "placed"),
        ] {
            std::fs::write(dir.join(rel), body).unwrap();
        }
        let src = root.join("orig");
        std::fs::write(&src, "stock").unwrap();
        let objects = Objects {
            root: data.join("baseline/objects"),
        };
        let stock = objects.put_file(&src).unwrap();
        let mut j = Journal::create(&data, "MODDED", "1", true).unwrap();
        j.game = Some(dir.clone());
        j.begin_all([
            (
                Op::ReplaceFile,
                "a.erp".to_owned(),
                Some(stock),
                Some(sha256_bytes(b"mod")),
            ),
            (Op::CreateDir, "swofty".to_owned(), None, None),
            (Op::CreateDir, "swofty/ui".to_owned(), None, None),
            (
                Op::CreateFile,
                "swofty/ui/menu.bin".to_owned(),
                None,
                Some(sha256_bytes(b"placed")),
            ),
        ])
        .unwrap();
        for i in 0..4 {
            j.done(i).unwrap();
        }
        j.commit().unwrap();
        let game = Game {
            dir,
            user_reg: None,
            identity: Identity {
                build_id: "1".into(),
                exe_sha256: sha256_bytes(b"exe"),
            },
        };
        Self { root, data, game }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.game.dir.join(rel)
    }

    fn roll_back(&self) -> crate::Result<()> {
        Installer::new(&self.data, &self.game).roll_back(true).map(|_| ())
    }

    fn assert_restored(&self) {
        assert_eq!(std::fs::read_to_string(self.path("a.erp")).unwrap(), "stock");
        assert!(!self.path("swofty/ui/menu.bin").exists());
        assert!(Journal::open(&self.data).unwrap().is_empty());
        assert!(
            Installer::new(&self.data, &self.game)
                .verify()
                .unwrap()
                .is_empty()
        );
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

const ADDON: &str = "a.b";

/// A session of an add-on with saved settings, handed to its game folder as the install does.
fn addon_session(name: &str) -> (Session, PathBuf, PathBuf) {
    let s = Session::new(name);
    let storage = storage::addon_dir(&s.data, ADDON);
    std::fs::create_dir_all(&storage).unwrap();
    std::fs::write(storage.join("settings.json"), "mine").unwrap();
    std::fs::write(storage.join("ghosts.bin"), "laps").unwrap();
    storage::load_profile(&s.data, ADDON, "MODDED").unwrap();
    storage::save_current(&s.data, ADDON).unwrap();
    storage::put_back(&s.data, &s.game.dir, ADDON, &Default::default()).unwrap();
    let dir = s.path("swofty/addons/a.b");
    std::fs::write(dir.join("addon.dll"), "placed").unwrap();
    let mut j = Journal::open(&s.data).unwrap().remove(0);
    j.begin_all([(
        Op::CreateFile,
        "swofty/addons/a.b/addon.dll".to_owned(),
        None,
        Some(sha256_bytes(b"placed")),
    )])
    .unwrap();
    j.done(4).unwrap();
    j.commit().unwrap();
    let copy = storage::profile_dir(&s.data, ADDON, "MODDED").join("settings.json");
    (s, storage.join("settings.json"), copy)
}

#[test]
fn settings_survive_a_loader_folder_renamed_aside() {
    let (s, stored, copy) = addon_session("settings-renamed");
    std::fs::rename(s.path("swofty"), s.path("swofty-old")).unwrap();
    s.roll_back().unwrap();
    assert_eq!(std::fs::read_to_string(&stored).unwrap(), "mine");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "mine");
}

#[test]
fn the_data_folder_marker_alone_does_not_count_as_settings() {
    let (s, stored, copy) = addon_session("settings-marker");
    std::fs::create_dir_all(stored.parent().unwrap()).unwrap();
    std::fs::write(stored.with_file_name(storage::MARK), "").unwrap();
    std::fs::rename(s.path("swofty"), s.path("swofty-old")).unwrap();
    s.roll_back().unwrap();
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "mine");
    assert_eq!(
        std::fs::read_to_string(copy.with_file_name("ghosts.bin")).unwrap(),
        "laps"
    );
}

#[test]
fn a_file_written_in_the_data_folder_wins_and_the_others_come_back() {
    let (s, stored, copy) = addon_session("settings-merge");
    std::fs::create_dir_all(stored.parent().unwrap()).unwrap();
    std::fs::write(stored.with_file_name(storage::MARK), "").unwrap();
    std::fs::write(&stored, "new").unwrap();
    std::fs::rename(s.path("swofty"), s.path("swofty-old")).unwrap();
    assert!(storage::reload_lost(&s.data, ADDON).unwrap());
    assert!(!storage::reload_lost(&s.data, ADDON).unwrap());
    s.roll_back().unwrap();
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "new");
    assert_eq!(
        std::fs::read_to_string(copy.with_file_name("ghosts.bin")).unwrap(),
        "laps"
    );
}

#[test]
fn settings_the_addon_deleted_stay_deleted() {
    let (s, stored, copy) = addon_session("settings-deleted");
    std::fs::remove_file(s.path("swofty/addons/a.b/settings.json")).unwrap();
    std::fs::remove_file(s.path("swofty/addons/a.b/ghosts.bin")).unwrap();
    s.roll_back().unwrap();
    assert!(!stored.exists());
    assert!(!copy.exists());
}

#[cfg(unix)]
fn writable(dir: &std::path::Path, yes: bool) {
    use std::os::unix::fs::PermissionsExt;
    let mode = if yes { 0o755 } else { 0o555 };
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
#[test]
fn an_empty_folder_that_cannot_be_removed_does_not_stop_the_restore() {
    let s = Session::new("refused");
    writable(&s.path("swofty"), false);
    let done = s.roll_back();
    writable(&s.path("swofty"), true);
    done.unwrap();
    assert!(s.path("swofty/ui").is_dir());
    s.assert_restored();
}

#[cfg(unix)]
#[test]
fn a_placed_file_that_cannot_be_removed_keeps_the_journal_open() {
    let s = Session::new("held");
    writable(&s.path("swofty/ui"), false);
    let done = s.roll_back();
    writable(&s.path("swofty/ui"), true);
    let why = done.unwrap_err().to_string();
    assert!(why.contains("swofty-old"), "{why}");
    assert!(s.path("swofty/ui/menu.bin").is_file());
    assert_eq!(Journal::open(&s.data).unwrap().len(), 1);
    s.roll_back().unwrap();
    s.assert_restored();
}

/// What an older launcher left when a folder stopped it: the placed files gone, the folders and the
/// game's own files not yet seen to.
#[test]
fn a_restore_stopped_at_a_folder_is_finished_by_the_next() {
    let s = Session::new("older");
    std::fs::remove_file(s.path("swofty/ui/menu.bin")).unwrap();
    #[cfg(windows)]
    {
        let ui = s.path("swofty/ui");
        let mut perms = std::fs::metadata(&ui).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&ui, perms).unwrap();
    }
    s.roll_back().unwrap();
    assert!(!s.path("swofty").exists());
    s.assert_restored();
}

#[test]
fn a_stop_after_the_games_files_are_back_is_finished_by_the_next_restore() {
    let s = Session::new("between");
    std::fs::write(s.path("a.erp"), "stock").unwrap();
    std::fs::remove_file(s.path("swofty/ui/menu.bin")).unwrap();
    s.roll_back().unwrap();
    s.assert_restored();
    s.roll_back().unwrap();
    s.assert_restored();
}

#[test]
fn a_loader_folder_renamed_aside_does_not_stop_the_restore() {
    let s = Session::new("renamed");
    std::fs::rename(s.path("swofty"), s.path("swofty-old")).unwrap();
    s.roll_back().unwrap();
    assert!(s.path("swofty-old/ui/menu.bin").is_file());
    assert!(!s.path("swofty").exists());
    s.assert_restored();
}
