//! A modded session's game files must come back out of the game folder
//! however the session ends, and the next start must finish what an
//! unfinished session left. Everything runs on throwaway folders.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use swofty_core::game_folder::baseline::{Identity, sha256_bytes};
use swofty_core::game_folder::busy;
use swofty_core::game_folder::journal::Journal;
use swofty_core::game_folder::placed::Placed;
use swofty_core::game_folder::recovery::{self, Blocked, Notice, Scope, SessionLock};
use swofty_core::install::{Drift, Game, Installer, OVERRIDE_HEADER, Plan};

const GVDB: &str = "game_package/gamedatabases/gamedatabases.2025.bin";
const UI: &str = "2025_asset_groups/ui_package/flow_frontend.erp";
const CORE: &str = "swofty/addons/core/swofty_core.dll";
const SETTINGS: &str = "swofty/settings.json";
const MIP: &str =
    "environment_package/tracks/suzuka24/mipmaps/f55b20d9a14b_pit_perch_ferrari_b_n.tif.2025.mipmaps";
const ARCHIVE: &str = "2025_asset_groups/environment_package/tracks/okayama/wep/okayama_common.erp";
const LAUNCHER: &str = "EAAntiCheat.GameServiceLauncher.exe";
const REG: &str = "WINE REGISTRY Version 2\n;; All keys relative to \\\\User\n\n[Software\\\\Wine] 1700000000\n\"Version\"=\"win10\"\n";

struct Fixture {
    root: PathBuf,
    game: PathBuf,
    data: PathBuf,
    reg: PathBuf,
    src: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("swofty-session-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let f = Self {
            game: root.join("game"),
            data: root.join("data"),
            reg: root.join("pfx/user.reg"),
            src: root.join("src"),
            root,
        };
        for (rel, body) in [
            ("F1_25.exe", "exe-v1"),
            (GVDB, "db-v1"),
            (UI, "ui-v1"),
            (LAUNCHER, "anticheat"),
            ("environment_package/tracks/suzuka/suzuka.erp", "stock-suzuka"),
        ] {
            write(&f.game.join(rel), body);
        }
        write(&f.reg, REG);
        for (name, body) in [
            ("db", "db-modded"),
            ("ui", "ui-modded"),
            ("proxy", "proxy"),
            ("core", "core"),
            ("settings", "{}"),
            ("mip", "mip-ferrari"),
            ("archive", "okayama"),
            ("stub", "session-launcher"),
        ] {
            write(&f.src.join(name), body);
        }
        f
    }

    fn game(&self) -> Game {
        Game {
            dir: self.game.clone(),
            user_reg: Some(self.reg.clone()),
            identity: Identity::detect(&self.game, Some(1)).unwrap(),
        }
    }

    fn plan(&self) -> Plan {
        Plan {
            profile: "MODDED".into(),
            data: BTreeMap::from([
                (GVDB.to_owned(), self.src.join("db")),
                (UI.to_owned(), self.src.join("ui")),
            ]),
            added: BTreeMap::from([
                (MIP.to_owned(), self.src.join("mip")),
                (ARCHIVE.to_owned(), self.src.join("archive")),
            ]),
            loader: BTreeMap::from([
                ("version.dll".to_owned(), self.src.join("proxy")),
                (CORE.to_owned(), self.src.join("core")),
                (SETTINGS.to_owned(), self.src.join("settings")),
            ]),
            registry_override: true,
        }
    }

    fn session(&self, game: &Game) {
        let inst = Installer {
            session: true,
            ..Installer::new(&self.data, game)
        };
        inst.apply(&self.plan()).unwrap();
    }

    /// What the game and the offline play extension leave while a session
    /// runs: the loader's logs, a diagnostic dump, a crash report with its
    /// minidump, and the staged anti-cheat launcher with its journal.
    fn play(&self) {
        write(&self.game.join("swofty/loader.log"), "loader attached\n");
        write(&self.game.join("swofty/offline.log"), "[offline] launched\n");
        write(&self.game.join("swofty/ea-rdata.dump"), "dump");
        write(
            &self.game.join("swofty/crash-20261021-120000.txt"),
            "Swofty crash report\n",
        );
        write(&self.game.join("swofty/crash-20261021-120000.dmp"), "MDMP");
        std::fs::create_dir_all(self.game.join("swofty/mods/core")).unwrap();
        let launcher = self.game.join(LAUNCHER);
        let parked = self.game.join(format!("{LAUNCHER}.bak"));
        std::fs::rename(&launcher, &parked).unwrap();
        std::fs::copy(self.src.join("stub"), &launcher).unwrap();
        let journal = swofty_core::offline::journal_path(&self.data);
        let lines = [
            serde_json::json!({"op": "meta", "game_dir": self.game, "created_utc": "", "schema_version": "1"}),
            serde_json::json!({"op": "rename", "from": launcher, "to": parked}),
            serde_json::json!({"op": "copy", "from": self.src.join("stub"), "to": launcher,
                "sha256": sha256_bytes(b"session-launcher")}),
        ];
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        write(&journal, &text);
    }

    fn snapshot(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        walk(&self.game, &self.game, &mut out);
        out.retain(|k, _| !k.starts_with("swofty-cache"));
        out.insert(
            "<user.reg>".into(),
            sha256_bytes(&std::fs::read(&self.reg).unwrap()),
        );
        out
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.game.join(rel)).unwrap()
    }

    /// The game folder moved by hand while a session was open.
    fn move_game(&self) -> Game {
        let to = self.root.join("moved/F1 25");
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::rename(&self.game, &to).unwrap();
        Game {
            identity: Identity::detect(&to, Some(1)).unwrap(),
            dir: to,
            user_reg: Some(self.reg.clone()),
        }
    }

    fn snapshot_of(&self, game: &Path) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        walk(game, game, &mut out);
        out.retain(|k, _| !k.starts_with("swofty-cache"));
        out.insert(
            "<user.reg>".into(),
            sha256_bytes(&std::fs::read(&self.reg).unwrap()),
        );
        out
    }

    fn lose_journals(&self) {
        std::fs::remove_dir_all(Journal::dir(&self.data)).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

fn write(path: &Path, body: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let rel = e
            .path()
            .strip_prefix(base)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if e.path().is_dir() {
            out.insert(format!("{rel}/"), "dir".into());
            walk(base, &e.path(), out);
        } else {
            out.insert(rel, sha256_bytes(&std::fs::read(e.path()).unwrap()));
        }
    }
}

#[test]
fn a_session_that_crashed_is_rolled_back_at_the_next_start() {
    let f = Fixture::new("crash");
    let original = f.snapshot();
    let game = f.game();
    let wrapper = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    f.session(&game);
    f.play();
    assert_eq!(f.read(MIP), "mip-ferrari");
    assert!(std::fs::read_to_string(&f.reg).unwrap().contains(OVERRIDE_HEADER));

    // The wrapper dies with the game (killed before its rollback): nothing is
    // undone, and its lock goes with it.
    drop(wrapper);
    let open = Journal::open(&f.data).unwrap();
    assert_eq!(open.len(), 1);
    assert!(open[0].session);
    let drift = Installer::new(&f.data, &game).verify().unwrap();
    assert!(
        drift.contains(&Drift::OpenJournal(open[0].id.clone())),
        "{drift:?}"
    );

    let lock = SessionLock::try_acquire(&f.data)
        .unwrap()
        .expect("no session is live");
    let r = recovery::recover(&lock, &f.data, &game, Scope::Sessions).unwrap();
    assert!(r.recovered());
    let lines = r.lines();
    assert!(
        lines.contains(&"rolled back the offline play staging".to_owned()),
        "{lines:?}"
    );
    assert!(
        lines.contains(&format!(
            "rolled back journal {} (18 change(s) for profile MODDED) that a session left open",
            open[0].id
        )),
        "{lines:?}"
    );
    assert_eq!(r.logs, 5);

    assert_eq!(f.snapshot(), original);
    assert_eq!(Installer::new(&f.data, &game).verify().unwrap(), []);
    assert!(Journal::open(&f.data).unwrap().is_empty());
    assert!(!Placed::path(&f.data).exists());
    let orphaned = f.data.join("sessions/orphaned-logs");
    assert_eq!(
        std::fs::read_to_string(orphaned.join("loader.log")).unwrap(),
        "loader attached\n"
    );
    assert_eq!(Notice::read(&f.data).unwrap().lines, lines);

    let again = recovery::recover(&lock, &f.data, &game, Scope::Sessions).unwrap();
    assert!(!again.recovered());
    assert!(again.lines().is_empty());
}

#[test]
fn a_session_rolled_back_when_the_game_exits_leaves_the_folder_byte_identical() {
    let f = Fixture::new("exit");
    let original = f.snapshot();
    let game = f.game();
    for _ in 0..2 {
        f.session(&game);
        f.play();
        swofty_core::offline::restore_pending(&f.data, &f.game).unwrap();
        let inst = Installer::new(&f.data, &game);
        let done = inst.roll_back(false).unwrap();
        assert_eq!(done.len(), 1);
        assert!(done[0].drift.is_empty());
        let logs = f.data.join("sessions/one/game-logs");
        assert_eq!(inst.tidy(&logs).unwrap(), 5);
        assert!(logs.join("crash-20261021-120000.txt").is_file());
        assert!(logs.join("crash-20261021-120000.dmp").is_file());
        assert_eq!(f.snapshot(), original);
        assert_eq!(inst.verify().unwrap(), []);
    }
}

#[test]
fn tidy_removes_the_launcher_saves_status_and_nothing_else_of_the_loaders() {
    let f = Fixture::new("status");
    let game = f.game();
    let status = f.game.join("swofty").join("launcher-saves.json");
    write(&status, "{}");
    let other = f.game.join("swofty").join("keep.json");
    write(&other, "{}");
    let inst = Installer::new(&f.data, &game);
    inst.tidy(&f.data.join("sessions").join("logs")).unwrap();
    assert!(!status.exists());
    assert!(other.is_file());
}

#[test]
fn a_live_session_is_never_rolled_back_underneath_it() {
    let f = Fixture::new("live");
    let game = f.game();
    let wrapper = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    f.session(&game);
    assert!(SessionLock::held_elsewhere(&f.data));
    assert!(SessionLock::try_acquire(&f.data).unwrap().is_none());
    assert_eq!(
        recovery::restore(&f.data, &game).unwrap_err().to_string(),
        recovery::SESSION_HELD
    );
    assert_eq!(f.read(GVDB), "db-modded");
    drop(wrapper);
    assert!(!SessionLock::held_elsewhere(&f.data));
}

fn play_build(data: &Path) -> busy::Busy {
    let b = busy::Busy {
        pid: std::process::id().wrapping_add(1),
        ..busy::Busy::new("default", vec!["swofty.classic-seasons".into()])
    };
    b.write(data).unwrap();
    b
}

#[test]
fn a_restore_pressed_while_play_checks_the_game_files_waits_for_it_then_restores() {
    let f = Fixture::new("restore-waits-build");
    let game = f.game();
    let wrapper = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    f.session(&game);
    play_build(&f.data);
    let data = f.data.clone();
    let play = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        drop(wrapper);
        busy::Busy::clear(&data);
    });
    let wait = recovery::Wait {
        build: std::time::Duration::from_secs(30),
        other: std::time::Duration::ZERO,
    };
    let lock = recovery::wait_for_lock(&f.data, wait, &|| false).unwrap();
    play.join().unwrap();
    let done = recovery::restore_locked(&lock, &f.data, &game).unwrap();
    assert!(done.left.is_empty(), "{:?}", done.left);
    assert_eq!(f.read(GVDB), "db-v1");
}

#[test]
fn a_restore_gets_a_lock_let_go_between_its_try_and_its_look_at_what_holds_it() {
    let f = Fixture::new("restore-last-try");
    let held = std::cell::RefCell::new(SessionLock::try_acquire(&f.data).unwrap());
    assert!(held.borrow().is_some());
    // The wait asks for the game right after it found the lock held and no build at work.
    let let_go = || {
        held.borrow_mut().take();
        false
    };
    recovery::wait_for_lock(&f.data, recovery::Wait::NONE, &let_go).unwrap();
    assert!(held.borrow().is_none());

    let _held = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let err = recovery::wait_for_lock(&f.data, recovery::Wait::NONE, &|| false).unwrap_err();
    assert_eq!(err.to_string(), recovery::SESSION_HELD);
}

#[test]
fn a_restore_that_outwaits_its_limit_names_the_build_still_running() {
    let f = Fixture::new("restore-names-build");
    let _wrapper = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let b = play_build(&f.data);
    let wait = recovery::Wait {
        build: std::time::Duration::from_millis(300),
        other: std::time::Duration::ZERO,
    };
    let err = recovery::wait_for_lock(&f.data, wait, &|| false)
        .unwrap_err()
        .to_string();
    assert_eq!(err, b.restore_text());
    assert!(
        err.starts_with("Play is still building the mods for profile default, started under a minute ago;"),
        "{err}"
    );
    assert!(err.contains("cancel the build"), "{err}");
}

#[test]
fn a_restore_while_f1_25_runs_says_to_close_it_without_waiting() {
    let f = Fixture::new("restore-game-runs");
    let _wrapper = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let wait = recovery::Wait {
        build: std::time::Duration::from_secs(600),
        other: std::time::Duration::from_secs(600),
    };
    let start = std::time::Instant::now();
    let err = recovery::wait_for_lock(&f.data, wait, &|| true)
        .unwrap_err()
        .to_string();
    assert_eq!(err, recovery::GAME_RUNNING);
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn a_restore_waits_for_a_session_that_is_putting_the_game_files_back() {
    let f = Fixture::new("restore-waits-rollback");
    let game = f.game();
    let wrapper = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let rollback = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        drop(wrapper);
    });
    let wait = recovery::Wait {
        build: std::time::Duration::ZERO,
        other: std::time::Duration::from_secs(30),
    };
    let lock = recovery::wait_for_lock(&f.data, wait, &|| false).unwrap();
    rollback.join().unwrap();
    recovery::restore_locked(&lock, &f.data, &game).unwrap();
}

#[test]
fn launcher_start_keeps_a_swofty_apply_install() {
    let f = Fixture::new("apply");
    let original = f.snapshot();
    let game = f.game();
    Installer::new(&f.data, &game).apply(&f.plan()).unwrap();
    let lock = SessionLock::try_acquire(&f.data).unwrap().unwrap();

    let r = recovery::recover(&lock, &f.data, &game, Scope::Sessions).unwrap();
    assert!(!r.recovered());
    assert_eq!(f.read(GVDB), "db-modded");
    assert_eq!(f.read(MIP), "mip-ferrari");

    let r = recovery::recover(&lock, &f.data, &game, Scope::All).unwrap();
    assert_eq!(r.journals.len(), 1);
    assert!(!r.journals[0].session);
    assert_eq!(f.snapshot(), original);
}

#[test]
fn leftovers_whose_journal_was_lost_are_proven_ours_and_cleared() {
    let f = Fixture::new("lost");
    let original = f.snapshot();
    let game = f.game();
    f.session(&game);
    // A session from before the placed-files record, whose journal is gone:
    // only the bytes on disk are left to go by.
    f.lose_journals();
    std::fs::remove_file(Placed::path(&f.data)).unwrap();

    let inst = Installer {
        session: true,
        ..Installer::new(&f.data, &game)
    };
    let Err(swofty_core::Error::Leftovers(found)) = inst.apply(&f.plan()) else {
        panic!("the leftovers must stop the install");
    };
    assert!(found.iter().all(|c| c.owned), "{found:?}");
    let paths: Vec<&str> = found.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            UI,
            GVDB,
            ARCHIVE,
            MIP,
            CORE,
            SETTINGS,
            "swofty/state.json",
            "version.dll"
        ]
    );
    assert!(found[0].replaced && !found[2].replaced);
    assert!(Journal::open(&f.data).unwrap().is_empty(), "nothing is written");

    let cleared = inst.clear(&found).unwrap();
    assert!(cleared.contains(&format!("removed {MIP}")), "{cleared:?}");
    assert!(
        cleared.contains(&format!("put the original {GVDB} back")),
        "{cleared:?}"
    );
    assert_eq!(f.read(GVDB), "db-v1");
    assert!(!f.game.join("environment_package/tracks/suzuka24").exists());
    assert!(f.game.join("environment_package/tracks/suzuka").is_dir());

    inst.apply(&f.plan()).unwrap();
    assert_eq!(f.read(MIP), "mip-ferrari");
    inst.roll_back(true).unwrap();
    std::fs::write(&f.reg, REG).unwrap();
    assert_eq!(f.snapshot(), original);
    assert_eq!(inst.verify().unwrap(), []);
}

#[test]
fn the_placed_record_proves_leftovers_after_an_addon_update() {
    let f = Fixture::new("record");
    let original = f.snapshot();
    let game = f.game();
    f.session(&game);
    f.lose_journals();
    // The addon was updated since: the leftovers no longer match what the
    // profile places, but they match what the launcher recorded writing.
    write(&f.src.join("mip"), "mip-ferrari-v2");
    write(&f.src.join("db"), "db-modded-v2");

    let inst = Installer::new(&f.data, &game);
    let Err(swofty_core::Error::Leftovers(found)) = inst.apply(&f.plan()) else {
        panic!("the leftovers must stop the install");
    };
    assert!(found.iter().all(|c| c.owned), "{found:?}");
    inst.clear(&found).unwrap();
    inst.apply(&f.plan()).unwrap();
    assert_eq!(f.read(MIP), "mip-ferrari-v2");
    assert_eq!(f.read(GVDB), "db-modded-v2");
    inst.roll_back(false).unwrap();
    assert_eq!(f.snapshot(), original);
    assert_eq!(inst.verify().unwrap(), []);
}

#[test]
fn the_next_start_sweeps_recorded_leftovers_before_anything_is_built() {
    let f = Fixture::new("sweep");
    let original = f.snapshot();
    let game = f.game();
    f.session(&game);
    f.lose_journals();

    let lock = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let r = recovery::recover(&lock, &f.data, &game, Scope::Sessions).unwrap();
    assert!(r.recovered());
    assert!(r.swept.contains(&format!("removed {MIP}")), "{:?}", r.swept);
    assert!(
        r.swept.contains(&format!("put the original {UI} back")),
        "{:?}",
        r.swept
    );
    assert!(
        r.swept
            .contains(&"removed the version.dll override from the Proton prefix".to_owned())
    );
    assert_eq!(f.snapshot(), original);
    assert_eq!(Installer::new(&f.data, &game).verify().unwrap(), []);
}

#[test]
fn a_hand_copied_file_is_never_deleted_or_overwritten() {
    let f = Fixture::new("hand");
    let original = f.snapshot();
    let game = f.game();
    let inst = Installer::new(&f.data, &game);
    f.session(&game);
    inst.roll_back(false).unwrap();
    assert_eq!(f.snapshot(), original);

    write(&f.game.join(MIP), "a mod copied in by hand");
    write(&f.game.join(GVDB), "edited by another tool");
    let Err(swofty_core::Error::Leftovers(found)) = inst.apply(&f.plan()) else {
        panic!("files of unknown provenance must stop the install");
    };
    let paths: Vec<(&str, bool)> = found.iter().map(|c| (c.path.as_str(), c.owned)).collect();
    assert_eq!(paths, [(GVDB, false), (MIP, false)]);
    assert_eq!(
        swofty_core::Error::Leftovers(found.clone()).to_string(),
        format!("{GVDB} is not the original, and swofty did not write it (and 1 more)")
    );
    assert!(inst.clear(&found).unwrap().is_empty());
    assert_eq!(f.read(MIP), "a mod copied in by hand");
    assert_eq!(f.read(GVDB), "edited by another tool");
    assert!(Journal::open(&f.data).unwrap().is_empty());

    let blocked = Blocked::record(&f.data, &f.game, &found).unwrap();
    let explain = blocked.explain(&f.data);
    assert!(
        explain.starts_with(
            "Restore game folder (swofty restore) rolls back swofty's own changes and moves these files to"
        ),
        "{explain}"
    );
    assert!(
        explain.ends_with("the game's original files go back in their place"),
        "{explain}"
    );
    let done = recovery::restore(&f.data, &game).unwrap();
    assert_eq!(done.left, []);
    let kept: Vec<String> = done
        .set_aside
        .iter()
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();
    assert_eq!(kept, ["edited by another tool", "a mod copied in by hand"]);
    assert!(done.set_aside[1].ends_with(MIP));
    assert!(Blocked::read(&f.data).is_none());
    assert_eq!(f.snapshot(), original);

    inst.apply(&f.plan()).unwrap();
    assert_eq!(f.read(MIP), "mip-ferrari");
}

#[test]
fn third_party_dlls_in_the_game_folder_never_stop_a_session_and_stay_in_place() {
    let f = Fixture::new("third-party-dlls");
    for rel in [
        "dxgi.dll",
        "d3d12.dll",
        "nvngx_dlss.dll",
        "reshade-shaders/addon64.dll",
    ] {
        write(&f.game.join(rel), "a third-party dll");
    }
    let original = f.snapshot();
    let game = f.game();
    let wrapper = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    f.session(&game);
    assert_eq!(f.read("dxgi.dll"), "a third-party dll");
    drop(wrapper);

    let lock = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let r = recovery::recover(&lock, &f.data, &game, Scope::Sessions).unwrap();
    assert!(r.problems.is_empty(), "{:?}", r.problems);
    assert_eq!(f.snapshot(), original);
    drop(lock);

    let done = recovery::restore(&f.data, &game).unwrap();
    assert_eq!(done.left, []);
    assert!(done.set_aside.is_empty(), "{:?}", done.set_aside);
    assert_eq!(f.snapshot(), original);
}

#[test]
fn placed_paths_compare_like_the_game_folder() {
    let mut p = Placed::default();
    p.insert("Swofty\\Addons/core/x.dll", "ab".into(), false);
    assert!(p.wrote("Swofty/Addons/core/x.dll", "ab"));
    assert_eq!(p.wrote("swofty/addons/core/x.dll", "ab"), cfg!(windows));
}

#[test]
fn a_build_cancelled_mid_copy_leaves_the_game_folder_as_it_was() {
    let f = Fixture::new("cancel");
    let original = f.snapshot();
    let game = f.game();
    let wrapper = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let seen = std::cell::RefCell::new(Vec::new());
    let progress = |done: usize, total: usize| {
        let cached = seen.borrow().iter().any(|&(d, t)| d == t);
        seen.borrow_mut().push((done, total));
        if done == 2 && cached {
            busy::request_cancel(&f.data).unwrap();
        }
    };
    let inst = Installer {
        session: true,
        progress: &progress,
        ..Installer::new(&f.data, &game)
    };
    let Err(swofty_core::Error::Cancelled) = inst.apply(&f.plan()) else {
        panic!("the cancel must stop the copy");
    };
    let seen = seen.into_inner();
    assert_eq!(seen.last(), Some(&(2, 8)), "{seen:?}");
    assert_eq!(f.read(GVDB), "db-modded", "the copy stopped between files");
    assert_ne!(f.snapshot(), original);

    let done = Installer::new(&f.data, &game).roll_back(false).unwrap();
    assert_eq!(done.len(), 1);
    drop(wrapper);
    assert_eq!(f.snapshot(), original);
    assert!(Journal::open(&f.data).unwrap().is_empty());
    assert!(!SessionLock::held_elsewhere(&f.data));
}

#[test]
fn a_build_cancelled_while_it_copies_to_the_game_drive_leaves_the_game_folder_and_keeps_the_copies() {
    let f = Fixture::new("cancel-cache");
    let original = f.snapshot();
    let game = f.game();
    let _wrapper = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let seen = std::cell::RefCell::new(Vec::new());
    let progress = |done: usize, total: usize| {
        seen.borrow_mut().push((done, total));
        if done == 2 {
            busy::request_cancel(&f.data).unwrap();
        }
    };
    let inst = Installer {
        session: true,
        progress: &progress,
        free_space: |_| Some(1 << 40),
        ..Installer::new(&f.data, &game)
    };
    let Err(swofty_core::Error::Cancelled) = inst.apply(&f.plan()) else {
        panic!("the cancel must stop the copy to the game drive");
    };
    let seen = seen.into_inner();
    let total = seen[0].1;
    assert!(total > 2, "{seen:?}");
    assert_eq!(seen, [(1, total), (2, total)]);
    assert_eq!(f.read(GVDB), "db-v1", "nothing was placed yet");
    Installer::new(&f.data, &game).roll_back(false).unwrap();
    assert_eq!(f.snapshot(), original);

    busy::clear_cancel(&f.data);
    let lines = std::cell::RefCell::new(Vec::new());
    let out = |line: &str| lines.borrow_mut().push(line.to_owned());
    let inst = Installer {
        session: true,
        out: &out,
        free_space: |_| Some(1 << 40),
        ..Installer::new(&f.data, &game)
    };
    inst.apply(&f.plan()).unwrap();
    let lines = lines.into_inner();
    let went_on = format!("{} copied into it, 2 reused", total - 2);
    assert!(lines.iter().any(|l| l.contains(&went_on)), "{lines:?}");
    assert_eq!(f.read(GVDB), "db-modded");
}

#[test]
fn a_build_whose_process_died_is_cleaned_up_by_the_next_session() {
    let f = Fixture::new("died");
    let original = f.snapshot();
    let game = f.game();
    let wrapper = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let mut b = busy::Busy::new("MODDED", vec!["mod.a".into()]);
    b.pid = b.pid.wrapping_add(1);
    b.step = busy::Step::Copying;
    b.done = 3;
    b.total = 7;
    b.since = 1_793_154_000.5;
    b.write(&f.data).unwrap();
    let inst = Installer {
        session: true,
        stop_after: Some(4),
        ..Installer::new(&f.data, &game)
    };
    inst.apply(&f.plan()).unwrap_err();
    assert_eq!(
        busy::Busy::live(&f.data).as_ref(),
        Some(&b),
        "busy while its process holds the lock"
    );
    drop(wrapper);
    assert_eq!(busy::Busy::live(&f.data), None, "its process is gone");
    busy::request_cancel(&f.data).unwrap();

    let lock = SessionLock::try_acquire(&f.data)
        .unwrap()
        .expect("no session is live");
    let r = recovery::recover(&lock, &f.data, &game, Scope::Sessions).unwrap();
    assert!(r.recovered());
    assert!(
        r.lines().contains(
            &"the last Play stopped while copying the mods into the game folder (3 of 7 files); Play starts the build again"
                .to_owned()
        ),
        "{:?}",
        r.lines()
    );
    assert_eq!(f.snapshot(), original);
    assert_eq!(busy::Busy::read(&f.data), None);
    assert!(
        !busy::cancel_requested(&f.data),
        "an old cancel never stops the next build"
    );
}

#[test]
fn a_session_whose_game_folder_was_moved_is_rolled_back_where_its_files_are() {
    let f = Fixture::new("moved");
    let original = f.snapshot();
    let game = f.game();
    f.session(&game);
    f.play();
    assert_eq!(
        Journal::open(&f.data).unwrap()[0].game.as_deref(),
        Some(f.game.as_path())
    );
    let moved = f.move_game();

    let lock = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let r = recovery::recover(&lock, &f.data, &moved, Scope::Sessions).unwrap();
    assert!(r.problems.is_empty(), "{:?}", r.problems);
    assert!(r.offline);
    let lines = r.lines();
    assert!(
        lines[0].starts_with(&format!(
            "offline play's record was for F1 25 in {}, which is gone",
            f.game.display()
        )),
        "{lines:?}"
    );
    assert!(r.journals.iter().all(|j| j.drift.is_empty()), "{lines:?}");
    assert_eq!(f.snapshot_of(&moved.dir), original);
    assert!(Journal::open(&f.data).unwrap().is_empty());
    assert!(!swofty_core::offline::journal_path(&f.data).exists());
}

#[test]
fn a_moved_folder_whose_files_changed_rolls_back_only_what_is_ours() {
    let f = Fixture::new("moved-changed");
    let game = f.game();
    f.session(&game);
    f.play();
    let moved = f.move_game();
    write(&moved.dir.join(GVDB), "db-from-elsewhere");
    write(&moved.dir.join(LAUNCHER), "another program");
    std::fs::remove_file(moved.dir.join(format!("{LAUNCHER}.bak"))).unwrap();

    let lock = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let r = recovery::recover(&lock, &f.data, &moved, Scope::Sessions).unwrap();
    assert_eq!(r.journals.len(), 1);
    assert_eq!(
        r.journals[0].drift,
        [Drift::Stranded(GVDB.into())],
        "{:?}",
        r.lines()
    );
    assert!(Journal::open(&f.data).unwrap().is_empty());
    assert_eq!(
        std::fs::read_to_string(moved.dir.join(GVDB)).unwrap(),
        "db-from-elsewhere"
    );
    assert_eq!(std::fs::read_to_string(moved.dir.join(UI)).unwrap(), "ui-v1");
    assert!(!moved.dir.join("version.dll").exists());
    assert!(
        r.lines().iter().any(|l| l
            == &format!("{GVDB} is not what the earlier session wrote in the old game folder nor its original; left in place")),
        "{:?}",
        r.lines()
    );
    assert!(
        r.problems
            .iter()
            .any(|p| p.contains("doesn't hold the files it placed")),
        "{:?}",
        r.problems
    );
    assert!(swofty_core::offline::journal_path(&f.data).exists());
    drop(lock);
    let restore = recovery::restore(&f.data, &moved).unwrap_err().to_string();
    assert!(
        restore.contains("offline play's record is for F1 25 in"),
        "{restore}"
    );
}

#[test]
fn a_record_for_a_folder_still_there_is_left_alone() {
    let f = Fixture::new("not-moved");
    let game = f.game();
    f.session(&game);
    f.play();
    let journal = swofty_core::offline::journal_path(&f.data);
    let before = std::fs::read_to_string(&journal).unwrap();
    let other = f.root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    assert_eq!(recovery::relocate_offline(&f.data, &other).unwrap(), None);
    assert_eq!(recovery::relocate_offline(&f.data, &f.game).unwrap(), None);
    assert_eq!(std::fs::read_to_string(&journal).unwrap(), before);
}

#[test]
fn a_record_for_a_folder_that_is_gone_closes_on_a_copy_without_its_files() {
    let f = Fixture::new("moved-other-copy");
    let game = f.game();
    f.session(&game);
    f.play();
    std::fs::remove_dir_all(&f.game).unwrap();
    let other = f.root.join("other/F1 25");
    for (rel, body) in [
        ("F1_25.exe", "exe-v1"),
        (GVDB, "db-v2"),
        (UI, "ui-v2"),
        (LAUNCHER, "anticheat"),
    ] {
        write(&other.join(rel), body);
    }
    let copy = Game {
        identity: Identity::detect(&other, Some(1)).unwrap(),
        dir: other.clone(),
        user_reg: Some(f.reg.clone()),
    };

    let lock = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let r = recovery::recover(&lock, &f.data, &copy, Scope::Sessions).unwrap();
    assert!(Journal::open(&f.data).unwrap().is_empty());
    assert_eq!(std::fs::read_to_string(other.join(GVDB)).unwrap(), "db-v2");
    assert!(
        r.problems
            .iter()
            .any(|p| p.contains("doesn't hold the files it placed")),
        "{:?}",
        r.problems
    );
}

/// A PC that stops mid-session can leave the offline play journal zero-filled.
/// Play's recovery and Restore game folder both still put the folder back.
#[test]
fn a_zero_filled_offline_journal_never_stops_recovery_or_restore() {
    for restore in [false, true] {
        let f = Fixture::new(if restore {
            "zeroed-restore"
        } else {
            "zeroed-recover"
        });
        let original = f.snapshot();
        let game = f.game();
        f.session(&game);
        f.play();
        let journal = swofty_core::offline::journal_path(&f.data);
        let len = std::fs::metadata(&journal).unwrap().len() as usize;
        std::fs::write(&journal, vec![0; len]).unwrap();

        if restore {
            let done = recovery::restore(&f.data, &game).unwrap();
            assert!(done.left.is_empty(), "{:?}", done.left);
            assert!(
                done.notes
                    .iter()
                    .any(|n| n.starts_with("skipped 1 unfinished line(s)")),
                "{:?}",
                done.notes
            );
        } else {
            let lock = SessionLock::try_acquire(&f.data).unwrap().unwrap();
            let r = recovery::recover(&lock, &f.data, &game, Scope::Sessions).unwrap();
            assert!(r.problems.is_empty(), "{:?}", r.problems);
            assert!(r.offline);
            assert!(
                r.lines().iter().any(|l| l.starts_with("restored EAAntiCheat")),
                "{:?}",
                r.lines()
            );
        }
        assert!(!journal.exists());
        assert_eq!(
            std::fs::read_to_string(f.game.join(LAUNCHER)).unwrap(),
            "anticheat"
        );
        assert!(!f.game.join(format!("{LAUNCHER}.bak")).exists());
        let now = f.snapshot();
        assert_eq!(now.get(LAUNCHER), original.get(LAUNCHER));
        assert_eq!(now.get(GVDB), original.get(GVDB));
    }
}

#[cfg(unix)]
#[test]
fn an_offline_restore_a_locked_file_stopped_stays_recorded_until_the_next_start_finishes_it() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new("offline-locked");
    let game = f.game();
    f.play();
    std::fs::remove_dir_all(f.game.join("swofty")).unwrap();
    let journal = swofty_core::offline::journal_path(&f.data);

    // A folder that refuses deletes stands in for the running F1 25 or EA
    // app that holds the staged launcher on Windows. Root ignores the mode.
    std::fs::set_permissions(&f.game, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(f.game.join("probe"), "x").is_ok() {
        std::fs::set_permissions(&f.game, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let lock = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    let locked = recovery::recover(&lock, &f.data, &game, Scope::Sessions);
    std::fs::set_permissions(&f.game, std::fs::Permissions::from_mode(0o755)).unwrap();
    let locked = locked.unwrap();
    assert!(!locked.offline);
    assert!(!locked.complete());
    assert!(
        locked
            .problems
            .iter()
            .any(|p| p.contains(LAUNCHER) && p.contains("still locked after 5 retries")),
        "{:?}",
        locked.problems
    );
    assert!(journal.exists());
    assert_eq!(f.read(LAUNCHER), "session-launcher");

    let next = recovery::recover(&lock, &f.data, &game, Scope::Sessions).unwrap();
    assert!(next.offline);
    assert!(next.complete(), "{:?}", next.problems);
    assert!(!journal.exists());
    assert_eq!(f.read(LAUNCHER), "anticheat");
    assert!(!f.game.join(format!("{LAUNCHER}.bak")).exists());
}

fn assert_left_modded(f: &Fixture, done: &recovery::Unfinished, why: &str) {
    assert_eq!(done.skipped, Some(why));
    assert!(done.lines.is_empty() && done.stuck.is_empty(), "{done:?}");
    assert_eq!(f.read(GVDB), "db-modded");
    assert_eq!(f.read(MIP), "mip-ferrari");
    assert_eq!(Journal::open(&f.data).unwrap().len(), 1);
}

#[test]
fn launcher_start_restores_an_unfinished_session_and_touches_no_save() {
    let f = Fixture::new("unfinished");
    let save = f
        .root
        .join("pfx/drive_c/users/steamuser/Documents/My Games/F1 25/savefile");
    write(&save, "career");
    let original = f.snapshot();
    let game = f.game();
    f.session(&game);
    f.play();

    let done = recovery::recover_unfinished(&f.data, &game, &|| false).unwrap();
    assert_eq!((done.skipped, &done.stuck), (None, &Vec::new()), "{done:?}");
    assert!(!done.lines.is_empty() && !done.folder_moved);
    assert_eq!(f.snapshot(), original);
    assert_eq!(std::fs::read_to_string(&save).unwrap(), "career");
}

#[test]
fn launcher_start_never_restores_under_a_running_game() {
    let f = Fixture::new("unfinished-running");
    let game = f.game();
    f.session(&game);
    let done = recovery::recover_unfinished(&f.data, &game, &|| true).unwrap();
    assert_left_modded(&f, &done, recovery::SKIPPED_RUNNING);
}

#[test]
fn launcher_start_never_restores_under_a_live_session() {
    let f = Fixture::new("unfinished-live");
    let game = f.game();
    let _other = SessionLock::try_acquire(&f.data).unwrap().unwrap();
    f.session(&game);
    let done = recovery::recover_unfinished(&f.data, &game, &|| false).unwrap();
    assert_left_modded(&f, &done, recovery::SKIPPED_HELD);
}

#[test]
fn launcher_start_says_that_a_swofty_apply_install_stays() {
    let f = Fixture::new("unfinished-apply");
    let game = f.game();
    Installer::new(&f.data, &game).apply(&f.plan()).unwrap();
    let done = recovery::recover_unfinished(&f.data, &game, &|| false).unwrap();
    assert!(done.stuck.is_empty(), "{done:?}");
    assert!(
        done.lines
            .contains(&"profile MODDED stays in the game folder: swofty apply installed it".to_owned()),
        "{done:?}"
    );
    assert_eq!(f.read(GVDB), "db-modded");
}

#[test]
fn launcher_start_says_what_it_could_not_put_back() {
    let f = Fixture::new("unfinished-stuck");
    let game = f.game();
    f.session(&game);
    f.play();
    let moved = f.move_game();
    write(&moved.dir.join(LAUNCHER), "another program");
    std::fs::remove_file(moved.dir.join(format!("{LAUNCHER}.bak"))).unwrap();
    let done = recovery::recover_unfinished(&f.data, &moved, &|| false).unwrap();
    assert!(
        done.stuck
            .iter()
            .any(|p| p.contains("doesn't hold the files it placed")),
        "{done:?}"
    );
    assert!(done.folder_moved, "{done:?}");
}
