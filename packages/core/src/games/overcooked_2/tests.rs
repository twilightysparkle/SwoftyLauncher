use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::Arc;

use super::addons::Store;
use super::core_dir::{self, CoreDir};
use super::launch::{self, Host, Os, Place};
use super::manifest::Manifest;
use super::session;
use super::*;
use crate::catalog::requires::Event;
use crate::games::Addons as _;

struct Tree(PathBuf);

impl Tree {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("swofty-oc2-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn addon(&self, rel: &str, id: &str, version: &str, game: &str) -> PathBuf {
        self.file(
            &format!("{rel}/swofty.json"),
            manifest_json(id, version, game).as_bytes(),
        );
        self.file(&format!("{rel}/{}.dll", dll(id)), b"MZ");
        self.0.join(rel)
    }

    fn core(&self) -> CoreDir {
        self.file(
            "dist/core.json",
            br#"{"core":"0.1.0","std":"0.1.0","harmony":"2.3.3","doorstop":"4.3.0"}"#,
        );
        self.file("dist/core/Swofty.Overcooked2.Core.dll", b"MZ");
        self.file("dist/doorstop/linux_x64/libdoorstop.so", b"\x7fELF");
        self.file("dist/doorstop/windows_x86/winhttp.dll", b"MZ doorstop");
        self.file("dist/doorstop/windows_x64/winhttp.dll", b"MZ doorstop x64");
        CoreDir(self.0.join("dist"))
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn dll(id: &str) -> String {
    id.rsplit('.').next().unwrap().replace('-', "")
}

fn manifest_json(id: &str, version: &str, game: &str) -> String {
    serde_json::json!({
        "id": id,
        "name": format!("Addon {id}"),
        "version": version,
        "author": "Swofty",
        "description": "Adds a Hello button to the main menu.",
        "compat": { "game": game, "std": ">=0.1.0" },
        "assemblies": [format!("{}.dll", dll(id))],
    })
    .to_string()
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[cfg(unix)]
fn exited_ok(started: &mut Started) -> bool {
    matches!(started.wait().unwrap(), crate::games::Exit::Status(s) if s.success())
}

fn linux() -> Host {
    Host {
        os: Os::Linux,
        ld_preload: None,
        wrapper: None,
        steam_run: None,
        dll_overrides: None,
        proton: None,
    }
}

#[test]
fn the_contract_example_manifest_reads_and_lists() {
    let t = Tree::new("manifest");
    t.file(
        "hello/swofty.json",
        br#"{
          "id": "swofty.hello-kitchen",
          "name": "Hello Kitchen",
          "version": "0.1.0",
          "author": "Swofty",
          "description": "Adds a Hello button to the main menu.",
          "compat": { "game": "overcooked_2", "std": ">=0.1.0" },
          "assemblies": ["HelloKitchen.dll"]
        }"#,
    );
    let m = Manifest::load(&t.0.join("hello")).unwrap();
    assert_eq!(m.id, "swofty.hello-kitchen");
    assert_eq!(m.assemblies, ["HelloKitchen.dll"]);
    assert_eq!(m.compat.std, Some(semver::VersionReq::parse(">=0.1.0").unwrap()));
    assert_eq!(m.missing(&t.0.join("hello")), ["HelloKitchen.dll"]);
    let listed = m.listing();
    assert_eq!(listed.id, "swofty.hello-kitchen");
    assert_eq!(listed.name, "Hello Kitchen");
    assert_eq!(listed.version, semver::Version::new(0, 1, 0));
    assert_eq!(listed.compat.game, "overcooked_2");
    assert_eq!(
        listed.description.as_deref(),
        Some("Adds a Hello button to the main menu.")
    );
}

#[test]
fn an_addon_with_level_content_says_so_in_the_store_listing() {
    let t = Tree::new("level-content");
    t.file(
        "taco/swofty.json",
        br#"{"id": "swofty.taco-stand", "name": "Taco Stand", "version": "1.0.0",
             "compat": {"game": "overcooked_2"}, "level_content": true}"#,
    );
    t.file(
        "plain/swofty.json",
        br#"{"id": "swofty.plain", "name": "Plain", "version": "1.0.0", "compat": {"game": "overcooked_2"}}"#,
    );
    assert!(Manifest::load(&t.0.join("taco")).unwrap().level_content);
    let plain = Manifest::load(&t.0.join("plain")).unwrap();
    assert!(!plain.level_content);
    assert!(
        serde_json::to_value(&plain)
            .unwrap()
            .get("level_content")
            .is_none()
    );
    let root = t.0.join("data");
    let store = Store::new(&root);
    store.install_folder(&t.0.join("taco"), None).unwrap();
    store.install_folder(&t.0.join("plain"), None).unwrap();
    let listing = store.listing();
    let flags: Vec<_> = listing
        .addons
        .iter()
        .map(|a| (a.manifest.id.as_str(), a.level_content))
        .collect();
    assert_eq!(flags, [("swofty.plain", false), ("swofty.taco-stand", true)]);
}

#[test]
fn a_manifest_for_another_game_or_with_paths_outside_its_folder_is_refused() {
    let t = Tree::new("manifest-bad");
    t.addon("f1", "a.f1", "1.0.0", "f1_25");
    let e = Manifest::load(&t.0.join("f1")).unwrap_err().to_string();
    assert!(e.contains("is an addon for F1 25, not Overcooked 2"), "{e}");
    t.addon("odd", "a.odd", "1.0.0", "some_game");
    let e = Manifest::load(&t.0.join("odd")).unwrap_err().to_string();
    assert!(e.contains("compat.game some_game is not overcooked_2"), "{e}");
    for (rel, text) in [
        (
            "up",
            r#"{"id":"a.up","name":"Up","version":"1.0.0","compat":{"game":"overcooked_2"},"assemblies":["../x.dll"]}"#,
        ),
        (
            "abs",
            r#"{"id":"a.abs","name":"Abs","version":"1.0.0","compat":{"game":"overcooked_2"},"assemblies":["/x.dll"]}"#,
        ),
        (
            "id",
            r#"{"id":"../evil","name":"Evil","version":"1.0.0","compat":{"game":"overcooked_2"}}"#,
        ),
        (
            "noname",
            r#"{"id":"a.b","name":" ","version":"1.0.0","compat":{"game":"overcooked_2"}}"#,
        ),
        ("nocompat", r#"{"id":"a.b","name":"B","version":"1.0.0"}"#),
    ] {
        t.file(&format!("{rel}/swofty.json"), text.as_bytes());
        assert!(Manifest::load(&t.0.join(rel)).is_err(), "{rel}");
    }
}

#[test]
fn the_core_is_found_by_env_then_beside_bin_then_up_a_checkout() {
    let t = Tree::new("core-dir");
    assert_eq!(
        core_dir::find_for(Some(t.0.join("anywhere")), Some(&t.0.join("x/swofty"))),
        Some(CoreDir(t.0.join("anywhere")))
    );
    t.file("bundle/bin/swofty-launcher", b"");
    assert_eq!(
        core_dir::find_for(None, Some(&t.0.join("bundle/bin/swofty-launcher"))),
        None
    );
    t.file(
        "bundle/cores/overcooked_2/core/Swofty.Overcooked2.Core.dll",
        b"MZ",
    );
    assert_eq!(
        core_dir::find_for(None, Some(&t.0.join("bundle/bin/swofty-launcher"))),
        Some(CoreDir(t.0.join("bundle/cores/overcooked_2")))
    );
    t.file(
        "repo/games/overcooked_2/dist/core/Swofty.Overcooked2.Core.dll",
        b"MZ",
    );
    assert_eq!(
        core_dir::find_for(None, Some(&t.0.join("repo/target/debug/swofty-launcher"))),
        Some(CoreDir(t.0.join("repo/games/overcooked_2/dist")))
    );
    assert_eq!(core_dir::find_for(Some(PathBuf::new()), None), None);
    let core = t.core();
    assert_eq!(core.versions().core.as_deref(), Some("0.1.0"));
    assert_eq!(core.versions().doorstop.as_deref(), Some("4.3.0"));
}

#[test]
fn installs_from_a_folder_and_a_zip_come_back_on_and_listed_by_name() {
    let t = Tree::new("install");
    let data = t.0.join("data");
    let store = Store::new(&data);
    t.addon("src/hello", "swofty.hello-kitchen", "0.1.0", "overcooked_2");
    let installed = store.install(&t.0.join("src/hello"));
    assert_eq!(installed.len(), 1);
    let hello = installed.into_iter().next().unwrap().unwrap();
    assert_eq!(
        hello.dir,
        data.join("games/overcooked_2/addons/swofty.hello-kitchen")
    );
    assert!(hello.dir.join("hellokitchen.dll").is_file());
    let zip = zip_of(&[
        (
            "pack/a/swofty.json",
            manifest_json("z.alpha", "1.0.0", "overcooked_2").as_bytes(),
        ),
        ("pack/a/alpha.dll", b"MZ"),
        (
            "pack/b/swofty.json",
            manifest_json("z.beta", "2.0.0", "overcooked_2").as_bytes(),
        ),
        ("pack/b/beta.dll", b"MZ"),
    ]);
    let zipped = t.file("pack.zip", &zip);
    let results = SHELF.install(&data, &zipped);
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|r| r.as_ref().is_ok_and(|a| a.enabled)));
    let listing = SHELF.list(&data);
    let names: Vec<&str> = listing.addons.iter().map(|a| a.manifest.name.as_str()).collect();
    assert_eq!(
        names,
        ["Addon swofty.hello-kitchen", "Addon z.alpha", "Addon z.beta"]
    );
    assert_eq!(store.enabled(), ["swofty.hello-kitchen", "z.alpha", "z.beta"]);
    assert!(listing.unreadable.is_empty());
    assert!(
        !data
            .join("games/overcooked_2/downloads")
            .read_dir()
            .unwrap()
            .any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".unpack"))
    );
}

#[test]
fn an_f1_addon_or_one_missing_its_assembly_is_not_installed() {
    let t = Tree::new("refuse");
    let data = t.0.join("data");
    t.addon("src/f1", "a.f1", "1.0.0", "f1_25");
    let e = SHELF
        .install(&data, &t.0.join("src/f1"))
        .remove(0)
        .unwrap_err()
        .to_string();
    assert!(e.contains("is an addon for F1 25, not Overcooked 2"), "{e}");
    t.addon("src/gone", "a.gone", "1.0.0", "overcooked_2");
    std::fs::remove_file(t.0.join("src/gone/gone.dll")).unwrap();
    let e = SHELF
        .install(&data, &t.0.join("src/gone"))
        .remove(0)
        .unwrap_err()
        .to_string();
    assert!(e.contains("lists gone.dll but the addon doesn't have it"), "{e}");
    let e = SHELF
        .install(&data, &t.0.join("nowhere"))
        .remove(0)
        .unwrap_err()
        .to_string();
    assert!(e.contains("is not there"), "{e}");
    let empty = t.file("empty.zip", &zip_of(&[("readme.txt", b"hi")]));
    let e = SHELF.install(&data, &empty).remove(0).unwrap_err().to_string();
    assert!(e.contains("has no swofty.json"), "{e}");
    assert!(SHELF.list(&data).addons.is_empty());
}

#[test]
fn the_oc2_addon_is_refused_by_the_f1_25_store() {
    let t = Tree::new("f1-refuses");
    let src = t.addon("src/hello", "swofty.hello-kitchen", "0.1.0", "overcooked_2");
    let store = crate::store::Store::new(t.0.join("data"));
    let e = store.install_addon(&src).unwrap_err().to_string();
    assert!(e.contains("is an addon for Overcooked 2, not F1 25"), "{e}");
    assert!(!store.addons_dir().join("swofty.hello-kitchen").exists());
}

#[test]
fn addons_turned_on_at_the_same_time_all_stay_on() {
    let t = Tree::new("toggle-together");
    let data = t.0.join("data");
    let store = Store::new(&data);
    let ids: Vec<String> = (0..8).map(|i| format!("a.together{i}")).collect();
    for id in &ids {
        t.addon(&format!("src/{id}"), id, "1.0.0", "overcooked_2");
        store.install(&t.0.join(format!("src/{id}"))).remove(0).unwrap();
        store.set_enabled(id, false).unwrap();
    }
    assert!(store.enabled().is_empty());
    std::thread::scope(|s| {
        for id in &ids {
            let store = store.clone();
            s.spawn(move || store.set_enabled(id, true).unwrap());
        }
    });
    let mut on = store.enabled();
    on.sort();
    assert_eq!(on, ids);
}

#[test]
fn enable_disable_and_uninstall_keep_the_load_order_and_the_addon_data() {
    let t = Tree::new("toggle");
    let data = t.0.join("data");
    let store = Store::new(&data);
    for id in ["a.one", "a.two", "a.three"] {
        t.addon(&format!("src/{id}"), id, "1.0.0", "overcooked_2");
        store.install(&t.0.join(format!("src/{id}"))).remove(0).unwrap();
    }
    SHELF.set_enabled(&data, "a.one", false).unwrap();
    SHELF.set_enabled(&data, "a.one", true).unwrap();
    assert_eq!(store.enabled(), ["a.two", "a.three", "a.one"]);
    assert!(SHELF.set_enabled(&data, "a.nope", true).is_err());
    SHELF.set_enabled(&data, "a.nope", false).unwrap();
    std::fs::create_dir_all(store.addon_data_dir("a.two")).unwrap();
    std::fs::write(store.addon_data_dir("a.two").join("save.txt"), "kept").unwrap();
    SHELF.uninstall(&data, "a.two").unwrap();
    assert_eq!(store.enabled(), ["a.three", "a.one"]);
    assert!(!store.addons_dir().join("a.two").exists());
    assert!(store.addon_data_dir("a.two").join("save.txt").is_file());
    assert!(SHELF.uninstall(&data, "a.two").is_err());
    assert!(SHELF.uninstall(&data, "../data").is_err());
    let listing = SHELF.list(&data);
    let on: Vec<(&str, bool)> = listing
        .addons
        .iter()
        .map(|a| (a.manifest.id.as_str(), a.enabled))
        .collect();
    assert_eq!(on, [("a.one", true), ("a.three", true)]);
    SHELF.set_enabled(&data, "a.three", false).unwrap();
    assert_eq!(
        store
            .on()
            .iter()
            .map(|a| a.manifest.id.as_str())
            .collect::<Vec<_>>(),
        ["a.one"]
    );
}

#[test]
fn a_broken_folder_is_listed_as_unreadable_and_left_out_of_the_session() {
    let t = Tree::new("unreadable");
    let data = t.0.join("data");
    let store = Store::new(&data);
    t.file("data/games/overcooked_2/addons/a.bad/swofty.json", b"{ not json");
    t.addon(
        "data/games/overcooked_2/addons/a.moved",
        "a.other",
        "1.0.0",
        "overcooked_2",
    );
    std::fs::create_dir_all(data.join("games/overcooked_2/addons/.staging-x")).unwrap();
    let listing = SHELF.list(&data);
    assert!(listing.addons.is_empty());
    let ids: Vec<&str> = listing.unreadable.iter().map(|u| u.id.as_str()).collect();
    assert_eq!(ids, ["a.bad", "a.moved"]);
    assert!(listing.unreadable[1].reason.contains("names a.other"));
    assert!(store.on().is_empty());
}

#[test]
fn the_session_lists_the_addons_on_in_load_order_as_the_contract_says() {
    let t = Tree::new("session");
    let data = t.0.join("data");
    let store = Store::new(&data);
    for id in ["b.second", "a.first", "c.off"] {
        t.addon(&format!("src/{id}"), id, "0.1.0", "overcooked_2");
        store.install(&t.0.join(format!("src/{id}"))).remove(0).unwrap();
    }
    store.set_enabled("c.off", false).unwrap();
    let game = t.0.join("game");
    std::fs::create_dir_all(&game).unwrap();
    let secs = crate::catalog::epoch("2026-11-29T00:15:02Z").unwrap();
    assert_eq!(session::stamp(secs), "20261129-001502");
    let written = session::write(&store, &game, "1.10.63", secs, None, launch::Paths::Host).unwrap();
    let level = t.0.join("level");
    let again = session::write(&store, &game, "1.10.63", secs, Some(&level), launch::Paths::Host).unwrap();
    assert_eq!(
        written.dir,
        data.join("games/overcooked_2/sessions/20261129-001502")
    );
    assert_eq!(
        again.dir,
        data.join("games/overcooked_2/sessions/20261129-001502-2")
    );
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&written.path).unwrap()).unwrap();
    let game_data = data.join("games").join("overcooked_2");
    let addon = |id: &str| {
        serde_json::json!({
            "id": id,
            "name": format!("Addon {id}"),
            "version": "0.1.0",
            "dir": game_data.join("addons").join(id),
            "assemblies": [format!("{}.dll", dll(id))],
        })
    };
    assert_eq!(
        json,
        serde_json::json!({
            "schema": 1,
            "launcher": "1.10.63",
            "game_dir": game,
            "data_dir": game_data,
            "log": written.dir.join("core.log"),
            "status": written.dir.join("status.json"),
            "addons": [addon("b.second"), addon("a.first")],
            "levels_dir": game_data.join("levels"),
            "inbox": written.dir.join("inbox"),
        })
    );
    for made in ["inbox", "outbox"] {
        assert!(written.dir.join(made).is_dir(), "{made}");
    }
    for made in ["levels/mine", "levels/downloaded"] {
        assert!(game_data.join(made).is_dir(), "{made}");
    }
    let again_json: serde_json::Value = serde_json::from_slice(&std::fs::read(&again.path).unwrap()).unwrap();
    assert_eq!(again_json["play_level"], serde_json::json!(level));
    assert_eq!(again_json["inbox"], serde_json::json!(again.dir.join("inbox")));
    assert_eq!(session::latest(&store), Some(again.dir.clone()));
    assert_eq!(written.status(), None);
    std::fs::write(
        written.dir.join("status.json"),
        br#"{"core":"0.1.0","std":"0.1.0","loaded":["b.second"],"failed":[{"id":"a.first","error":"boom"}],"main_menu":true}"#,
    )
    .unwrap();
    let status = written.status().unwrap();
    assert_eq!(status.loaded, ["b.second"]);
    assert_eq!(status.failed[0].error, "boom");
    assert!(status.main_menu);
}

#[test]
fn the_linux_launch_preloads_doorstop_with_the_contract_environment() {
    let t = Tree::new("plan-linux");
    let core = t.core();
    let game = t.0.join("game");
    t.file("game/Overcooked2.x86_64", b"\x7fELF");
    let session = t.0.join("data/games/overcooked_2/sessions/s/session.json");
    let plan = launch::plan(&game, &core, &session, &linux()).unwrap();
    assert_eq!(plan.program, game.join("Overcooked2.x86_64"));
    assert_eq!(plan.exe, game.join("Overcooked2.x86_64"));
    assert_eq!(plan.cwd, game);
    assert_eq!(
        plan.args,
        [
            "-logFile".to_owned(),
            session.with_file_name("player.log").display().to_string(),
            "-swofty-session".to_owned(),
            session.display().to_string(),
        ]
    );
    let env: std::collections::BTreeMap<&str, &str> =
        plan.env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let preload = core.doorstop_linux().display().to_string();
    let target = core.target_assembly().display().to_string();
    let session_text = session.display().to_string();
    assert_eq!(
        env,
        [
            ("DOORSTOP_ENABLED", "1"),
            ("DOORSTOP_TARGET_ASSEMBLY", target.as_str()),
            ("LD_PRELOAD", preload.as_str()),
            ("SWOFTY_OC2_SESSION", session_text.as_str()),
            ("SteamAppId", "728880"),
            ("SteamGameId", "728880"),
        ]
        .into_iter()
        .collect()
    );
    assert!(plan.place.is_empty());
    let chained = Host {
        ld_preload: Some("/usr/lib/overlay.so".into()),
        ..linux()
    };
    let plan = launch::plan(&game, &core, &session, &chained).unwrap();
    assert!(
        plan.env
            .contains(&("LD_PRELOAD".into(), format!("{preload}:/usr/lib/overlay.so")))
    );
}

#[test]
fn without_the_system_elf_loader_the_game_runs_through_steam_run_with_doorstop_inside() {
    let t = Tree::new("plan-wrapped");
    let core = t.core();
    let game = t.0.join("game");
    t.file("game/Overcooked2.x86_64", b"\x7fELF");
    let session = t.0.join("s/session.json");
    let host = Host {
        wrapper: Some(PathBuf::from("/run/current-system/sw/bin/steam-run")),
        ..linux()
    };
    let plan = launch::plan(&game, &core, &session, &host).unwrap();
    assert_eq!(
        plan.program,
        PathBuf::from("/run/current-system/sw/bin/steam-run")
    );
    let preload = core.doorstop_linux().display().to_string();
    assert_eq!(plan.args[0], "env");
    assert_eq!(plan.args[1], format!("LD_PRELOAD={preload}"));
    assert_eq!(
        plan.args[2],
        game.join("Overcooked2.x86_64").display().to_string()
    );
    assert_eq!(plan.args[3], "-logFile");
    assert!(!plan.env.iter().any(|(k, _)| k == "LD_PRELOAD"));
    assert!(plan.env.iter().any(|(k, v)| k == "DOORSTOP_ENABLED" && v == "1"));
    assert_eq!(plan.exe, game.join("Overcooked2.x86_64"));
}

#[test]
fn the_windows_launch_places_only_winhttp_and_turns_doorstop_on_from_its_command_line() {
    let t = Tree::new("plan-windows");
    let core = t.core();
    let game = t.0.join("game");
    t.file("game/Overcooked2.exe", b"MZ");
    let session = t.0.join("s/session.json");
    let host = Host {
        os: Os::Windows,
        ..linux()
    };
    let plan = launch::plan(&game, &core, &session, &host).unwrap();
    assert_eq!(plan.build, launch::Build::Windows);
    assert_eq!(plan.program, game.join("Overcooked2.exe"));
    assert_eq!(
        plan.args,
        [
            "-logFile".to_owned(),
            t.0.join("s").join("player.log").display().to_string(),
            "-swofty-session".to_owned(),
            session.display().to_string(),
            "--doorstop-enabled".to_owned(),
            "true".to_owned(),
            "--doorstop-target-assembly".to_owned(),
            core.target_assembly().display().to_string(),
        ]
    );
    assert!(
        !plan
            .env
            .iter()
            .any(|(k, _)| k.starts_with("DOORSTOP") || k == "LD_PRELOAD" || k.starts_with("WINE"))
    );
    assert!(
        plan.env
            .iter()
            .any(|(k, v)| k == "SWOFTY_OC2_SESSION" && *v == session.display().to_string())
    );
    assert_eq!(
        plan.place,
        [Place::Copy {
            from: core.0.join("doorstop/windows_x86/winhttp.dll"),
            to: game.join("winhttp.dll"),
        }]
    );
    let placed = plan.place().unwrap();
    assert_eq!(std::fs::read(game.join("winhttp.dll")).unwrap(), b"MZ doorstop");
    assert!(!game.join("doorstop_config.ini").exists());
    assert_eq!(plan.place().unwrap(), placed);
    let record = placed::Record::of(&plan).unwrap();
    record.write(&t.0.join("s")).unwrap();
    let mut started = Started {
        process: crate::games::Process::Spawned(
            std::process::Command::new(std::env::current_exe().unwrap())
                .arg("--list")
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        ),
        session: t.0.join("s"),
        exe: game.join("Overcooked2.exe"),
        placed,
        record: Some(placed::record_path(&t.0.join("s"))),
        serving: None,
    };
    started.wait().unwrap();
    started.finish();
    assert!(!game.join("winhttp.dll").exists());
    assert!(!placed::record_path(&t.0.join("s")).exists());
    std::fs::write(game.join("winhttp.dll"), b"someone else's loader").unwrap();
    let e = plan.place().unwrap_err().to_string();
    assert!(e.contains("is already in the game folder"), "{e}");
    assert_eq!(
        std::fs::read(game.join("winhttp.dll")).unwrap(),
        b"someone else's loader"
    );
}

#[test]
fn a_player_s_own_doorstop_settings_are_left_alone_and_overridden_only_for_the_launch() {
    let t = Tree::new("plan-ini");
    let core = t.core();
    let game = t.0.join("game");
    t.file("game/Overcooked2.exe", b"MZ");
    t.file(
        "game/doorstop_config.ini",
        b"[General]\nenabled = true\ntarget_assembly = BepInEx\\core\\BepInEx.Preloader.dll\n",
    );
    let host = Host {
        os: Os::Windows,
        ..linux()
    };
    let plan = launch::plan(&game, &core, &t.0.join("s/session.json"), &host).unwrap();
    assert!(
        plan.place
            .iter()
            .all(|p| p.path() != game.join("doorstop_config.ini"))
    );
    let target = plan
        .args
        .iter()
        .position(|a| a == "--doorstop-target-assembly")
        .unwrap();
    assert_eq!(
        plan.args[target + 1],
        core.target_assembly().display().to_string()
    );
    plan.place().unwrap();
    assert!(
        std::fs::read_to_string(game.join("doorstop_config.ini"))
            .unwrap()
            .contains("BepInEx")
    );
}

#[cfg(unix)]
fn fake_proton(t: &Tree) -> super::proton::Proton {
    use std::os::unix::fs::PermissionsExt;
    t.file("steam/steamapps/common/Proton 10.0/proton", b"#!/bin/sh\n");
    let entry = t.file(
        "steam/steamapps/common/SteamLinuxRuntime_sniper/_v2-entry-point",
        b"#!/bin/sh\nwhile [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"\n",
    );
    std::fs::set_permissions(entry, std::fs::Permissions::from_mode(0o755)).unwrap();
    super::proton::Proton {
        dir: t.0.join("steam/steamapps/common/Proton 10.0"),
        compat_data: t.0.join("data/games/overcooked_2/proton"),
        steam_root: t.0.join("steam"),
        runtime: Some(t.0.join("steam/steamapps/common/SteamLinuxRuntime_sniper")),
        library: None,
    }
}

#[cfg(unix)]
#[test]
fn the_windows_build_on_linux_runs_under_proton_with_its_paths_through_wine_s_z_drive() {
    let t = Tree::new("plan-proton");
    let core = t.core();
    let game = t.0.join("game");
    t.file("game/Overcooked2.exe", b"MZ");
    let session = t.0.join("data/games/overcooked_2/sessions/s/session.json");
    let proton = fake_proton(&t);
    let wine = |p: &std::path::Path| format!("Z:{}", p.display().to_string().replace('/', "\\"));
    let host = Host {
        proton: Some(proton.clone()),
        ..linux()
    };
    assert_eq!(launch::build_in(&game, &host).unwrap(), launch::Build::Proton);
    let plan = launch::plan(&game, &core, &session, &host).unwrap();
    assert_eq!(plan.build, launch::Build::Proton);
    let runtime = t.0.join("steam/steamapps/common/SteamLinuxRuntime_sniper");
    assert_eq!(plan.program, runtime.join("_v2-entry-point"));
    assert_eq!(plan.exe, game.join("Overcooked2.exe"));
    assert_eq!(plan.cwd, game);
    assert_eq!(
        plan.args,
        [
            "--verb=waitforexitandrun".to_owned(),
            "--".to_owned(),
            proton.dir.join("proton").display().to_string(),
            "waitforexitandrun".to_owned(),
            game.join("Overcooked2.exe").display().to_string(),
            "-logFile".to_owned(),
            wine(&session.with_file_name("player.log")),
            "-swofty-session".to_owned(),
            wine(&session),
            "--doorstop-enabled".to_owned(),
            "true".to_owned(),
            "--doorstop-target-assembly".to_owned(),
            wine(&core.target_assembly()),
        ]
    );
    let env: std::collections::BTreeMap<&str, &str> =
        plan.env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    assert_eq!(env["SWOFTY_OC2_SESSION"], wine(&session));
    assert_eq!(env["WINEDLLOVERRIDES"], "winhttp=n,b");
    assert_eq!(env["SteamAppId"], "728880");
    assert_eq!(env["STEAM_COMPAT_APP_ID"], "728880");
    assert_eq!(
        env["STEAM_COMPAT_DATA_PATH"],
        proton.compat_data.display().to_string()
    );
    assert_eq!(
        env["STEAM_COMPAT_CLIENT_INSTALL_PATH"],
        t.0.join("steam").display().to_string()
    );
    assert_eq!(env["STEAM_COMPAT_INSTALL_PATH"], game.display().to_string());
    assert_eq!(
        env["STEAM_COMPAT_TOOL_PATHS"],
        format!(
            "{}:{}",
            proton.dir.display(),
            t.0.join("steam/steamapps/common/SteamLinuxRuntime_sniper")
                .display()
        )
    );
    assert!(!env.contains_key("LD_PRELOAD") && !env.contains_key("DOORSTOP_ENABLED"));
    assert_eq!(
        plan.place,
        [Place::Copy {
            from: core.doorstop_windows(launch::Bits::X86),
            to: game.join("winhttp.dll"),
        }]
    );
    let wrapped = Host {
        steam_run: Some(PathBuf::from("/run/current-system/sw/bin/steam-run")),
        dll_overrides: Some("dxgi=n;".into()),
        ..host.clone()
    };
    let plan = launch::plan(&game, &core, &session, &wrapped).unwrap();
    assert_eq!(
        plan.program,
        PathBuf::from("/run/current-system/sw/bin/steam-run")
    );
    assert_eq!(
        plan.args[..5],
        [
            runtime.join("_v2-entry-point").display().to_string(),
            "--verb=waitforexitandrun".to_owned(),
            "--".to_owned(),
            proton.dir.join("proton").display().to_string(),
            "waitforexitandrun".to_owned(),
        ]
    );
    let bare = Host {
        proton: Some(super::proton::Proton {
            runtime: None,
            ..proton.clone()
        }),
        ..host.clone()
    };
    let unwrapped = launch::plan(&game, &core, &session, &bare).unwrap();
    assert_eq!(unwrapped.program, proton.dir.join("proton"));
    assert_eq!(unwrapped.args[0], "waitforexitandrun");
    assert!(
        plan.env
            .contains(&("WINEDLLOVERRIDES".into(), "dxgi=n;winhttp=n,b".into()))
    );
    let theirs = Host {
        dll_overrides: Some("winhttp=b".into()),
        ..host
    };
    let plan = launch::plan(&game, &core, &session, &theirs).unwrap();
    assert!(
        plan.env
            .contains(&("WINEDLLOVERRIDES".into(), "winhttp=b".into()))
    );
}

#[test]
fn the_windows_build_on_linux_without_proton_and_a_folder_without_the_game_are_refused() {
    let t = Tree::new("plan-noproton");
    let core = t.core();
    t.file("win/Overcooked2.exe", b"MZ");
    let e = launch::plan(&t.0.join("win"), &core, &t.0.join("s.json"), &linux())
        .unwrap_err()
        .to_string();
    assert!(e.contains("no Proton was found"), "{e}");
    assert!(launch::needs_proton(&t.0.join("win"), Os::Linux));
    assert!(!launch::needs_proton(&t.0.join("win"), Os::Windows));
    t.file("both/Overcooked2.exe", b"MZ");
    t.file("both/Overcooked2.x86_64", b"\x7fELF");
    assert!(!launch::needs_proton(&t.0.join("both"), Os::Linux));
    assert_eq!(
        launch::build_in(&t.0.join("both"), &linux()).unwrap(),
        launch::Build::Linux
    );
    std::fs::create_dir_all(t.0.join("empty")).unwrap();
    let e = launch::plan(&t.0.join("empty"), &core, &t.0.join("s.json"), &linux())
        .unwrap_err()
        .to_string();
    assert!(e.ends_with("has no Overcooked2.x86_64"), "{e}");
    let windows = Host {
        os: Os::Windows,
        ..linux()
    };
    let e = launch::plan(&t.0.join("empty"), &core, &t.0.join("s.json"), &windows)
        .unwrap_err()
        .to_string();
    assert!(e.ends_with("has no Overcooked2.exe"), "{e}");
}

#[test]
fn proton_is_the_one_steam_names_for_the_game_with_its_prefix_in_the_game_s_library() {
    let t = Tree::new("proton-find");
    let steam = t.0.join("steam");
    std::fs::create_dir_all(steam.join("userdata")).unwrap();
    for tool in [
        "Proton 98.0",
        "Proton 99.0",
        "Proton - Experimental",
        "GE-Proton9-20",
    ] {
        t.file(&format!("steam/steamapps/common/{tool}/proton"), b"#!/bin/sh\n");
    }
    t.file(
        "steam/steamapps/common/SteamLinuxRuntime_sniper/_v2-entry-point",
        b"",
    );
    t.file(
        "steam/steamapps/appmanifest_728880.acf",
        b"\"AppState\" { \"installdir\" \"Overcooked! 2\" }",
    );
    let game = t.0.join("steam/steamapps/common/Overcooked! 2");
    t.file("steam/steamapps/common/Overcooked! 2/Overcooked2.exe", b"MZ");
    let data = t.0.join("data");
    let roots = [steam.clone()];
    let p = super::proton::find_in(&game, &data, &roots, None).unwrap();
    assert_eq!(p.dir, steam.join("steamapps/common/Proton 99.0"));
    assert_eq!(p.steam_root, steam);
    assert_eq!(p.library, Some(steam.join("steamapps")));
    assert_eq!(
        p.compat_data,
        std::path::absolute(steam.join("steamapps/compatdata/728880")).unwrap()
    );
    assert_eq!(
        p.runtime,
        Some(steam.join("steamapps/common/SteamLinuxRuntime_sniper"))
    );
    t.file(
        "steam/config/config.vdf",
        br#""InstallConfigStore" { "Software" { "Valve" { "Steam" { "CompatToolMapping" {
            "728880" { "name" "GE-Proton9-20" "config" "" "priority" "250" }
        } } } } }"#,
    );
    let p = super::proton::find_in(&game, &data, &roots, None).unwrap();
    assert_eq!(p.dir, steam.join("steamapps/common/GE-Proton9-20"));
    let picked = steam.join("steamapps/common/Proton - Experimental");
    let p = super::proton::find_in(&game, &data, &roots, Some(picked.clone())).unwrap();
    assert_eq!(p.dir, picked);
    let e = super::proton::find_in(&game, &data, &roots, Some(t.0.join("nowhere")))
        .unwrap_err()
        .to_string();
    assert!(e.contains("has no proton script"), "{e}");
    t.file("folder/Overcooked2.exe", b"MZ");
    let p = super::proton::find_in(&t.0.join("folder"), &data, &roots, None).unwrap();
    assert_eq!(p.steam_root, steam);
    assert_eq!(p.library, None);
    assert_eq!(
        p.compat_data,
        std::path::absolute(data.join("games/overcooked_2/proton")).unwrap()
    );
    assert_eq!(
        p.runtime,
        Some(steam.join("steamapps/common/SteamLinuxRuntime_sniper"))
    );
    t.file("lib2/steamapps/common/Proton 7.0/proton", b"#!/bin/sh\n");
    t.file(
        "lib2/steamapps/common/SteamLinuxRuntime_sniper/_v2-entry-point",
        b"",
    );
    let other = t.0.join("lib2/steamapps/common/Proton 7.0");
    let p = super::proton::find_in(&t.0.join("folder"), &data, &roots, Some(other)).unwrap();
    assert_eq!(
        p.runtime,
        Some(t.0.join("lib2/steamapps/common/SteamLinuxRuntime_sniper"))
    );
    let e = super::proton::find_in(&t.0.join("folder"), &data, &[], None)
        .unwrap_err()
        .to_string();
    assert!(e.starts_with("Steam is not installed"), "{e}");
}

#[test]
fn what_an_unfinished_session_placed_comes_out_once_its_game_is_gone_and_only_while_it_is_ours() {
    let t = Tree::new("sweep");
    let core = t.core();
    let data = t.0.join("data");
    let store = Store::new(&data);
    let game = t.0.join("game");
    t.file("game/Overcooked2.exe", b"MZ");
    let host = Host {
        os: Os::Windows,
        ..linux()
    };
    let session = |name: &str| store.sessions_dir().join(name);
    let place = |name: &str| {
        std::fs::create_dir_all(session(name)).unwrap();
        let plan = launch::plan(&game, &core, &session(name).join("session.json"), &host).unwrap();
        placed::Record::of(&plan).unwrap().write(&session(name)).unwrap();
        plan.place().unwrap();
    };
    place("a");
    assert_eq!(placed::recorded(&store), [session("a")]);
    let swept = placed::sweep(&store, |_, _| true);
    assert_eq!(swept.running, [session("a")]);
    assert!(game.join("winhttp.dll").exists());
    let swept = placed::sweep(&store, |_, _| false);
    assert_eq!(swept.cleared, [session("a")]);
    assert!(swept.problems.is_empty());
    assert!(!game.join("winhttp.dll").exists());
    assert!(placed::recorded(&store).is_empty());
    assert!(!swept.lines().is_empty());
    place("b");
    std::fs::write(game.join("winhttp.dll"), b"the player's own").unwrap();
    let swept = placed::sweep(&store, |_, _| false);
    assert_eq!(swept.cleared, [session("b")]);
    assert_eq!(
        std::fs::read(game.join("winhttp.dll")).unwrap(),
        b"the player's own"
    );
    std::fs::remove_file(game.join("winhttp.dll")).unwrap();
    place("c");
    std::fs::remove_file(game.join("winhttp.dll")).unwrap();
    assert_eq!(placed::sweep(&store, |_, _| false).cleared, [session("c")]);
    assert!(placed::recorded(&store).is_empty());
    let mut record =
        placed::Record::of(&launch::plan(&game, &core, &session("d").join("s.json"), &host).unwrap())
            .unwrap();
    assert!(!placed::pid_runs(&record));
    record.pid = Some(std::process::id());
    assert!(!placed::pid_runs(&record), "this test is not Overcooked2.exe");
}

#[cfg(unix)]
#[test]
fn a_proton_play_records_doorstop_names_its_session_through_wine_and_takes_doorstop_out_after() {
    use std::os::unix::fs::PermissionsExt;
    let t = Tree::new("start-proton");
    let core = t.core();
    let data = t.0.join("data");
    t.addon("src/hello", "swofty.hello-kitchen", "0.1.0", "overcooked_2");
    Store::new(&data)
        .install(&t.0.join("src/hello"))
        .remove(0)
        .unwrap();
    t.file("game/Overcooked2.exe", b"MZ");
    let game = t.0.join("game");
    let proton = fake_proton(&t);
    t.file(
        "steam/steamapps/common/Proton 10.0/proton",
        b"#!/bin/sh\nls \"$STEAM_COMPAT_INSTALL_PATH\"\nenv | grep -E '^(SWOFTY_OC2|WINEDLLOVERRIDES|STEAM_COMPAT_DATA_PATH)' | sort\nprintf '%s\\n' \"args=$*\"\n",
    );
    std::fs::set_permissions(proton.script(), std::fs::Permissions::from_mode(0o755)).unwrap();
    let host = Host {
        proton: Some(proton.clone()),
        ..linux()
    };
    let mut started = start_with(&core, &data, &game, &host, "1.10.70", None).unwrap();
    let record = placed::Record::read(&started.session).unwrap();
    assert_eq!(record.exe, "Overcooked2.exe");
    assert_eq!(record.pid, Some(started.pid()));
    assert_eq!(record.files[0].path, game.join("winhttp.dll"));
    assert!(exited_ok(&mut started));
    started.finish();
    assert!(!game.join("winhttp.dll").exists());
    assert!(!placed::record_path(&started.session).exists());
    assert!(proton.compat_data.is_dir());
    let out = std::fs::read_to_string(started.session.join("output.log")).unwrap();
    assert!(out.contains("winhttp.dll"), "{out}");
    assert!(!out.contains("doorstop_config.ini"), "{out}");
    let shown = |p: &std::path::Path| format!("Z:{}", p.display().to_string().replace('/', "\\"));
    assert!(
        out.contains(&format!(
            "SWOFTY_OC2_SESSION={}",
            shown(&started.session.join("session.json"))
        )),
        "{out}"
    );
    assert!(out.contains("WINEDLLOVERRIDES=winhttp=n,b"), "{out}");
    assert!(
        out.contains(&format!(
            "args=waitforexitandrun {}",
            game.join("Overcooked2.exe").display()
        )),
        "{out}"
    );
    let json: session::Session =
        serde_json::from_slice(&std::fs::read(started.session.join("session.json")).unwrap()).unwrap();
    assert_eq!(json.game_dir, PathBuf::from(shown(&game)));
    assert_eq!(json.log, PathBuf::from(shown(&started.session.join("core.log"))));
    assert_eq!(json.inbox, PathBuf::from(shown(&started.session.join("inbox"))));
    assert_eq!(
        json.addons[0].dir,
        PathBuf::from(shown(
            &data.join("games/overcooked_2/addons/swofty.hello-kitchen")
        ))
    );
    assert_eq!(session::paths_of(&started.session), launch::Paths::Wine);
    let level = t.0.join("data/games/overcooked_2/levels/mine/a1b2c3d4e5f6");
    let sent = super::inbox::send(
        &started.session,
        &super::inbox::Command::PlayLevel { dir: level.clone() },
    )
    .unwrap();
    let cmd: serde_json::Value = serde_json::from_slice(&std::fs::read(sent).unwrap()).unwrap();
    assert_eq!(cmd["dir"], shown(&level));
    assert_eq!(launch::Paths::read(&shown(&level)), level);
}

#[cfg(unix)]
#[test]
fn play_writes_the_session_and_starts_the_game_with_its_environment() {
    use std::os::unix::fs::PermissionsExt;
    let t = Tree::new("start");
    let core = t.core();
    let data = t.0.join("data");
    t.addon("src/hello", "swofty.hello-kitchen", "0.1.0", "overcooked_2");
    Store::new(&data)
        .install(&t.0.join("src/hello"))
        .remove(0)
        .unwrap();
    let exe = t.file(
        "game/Overcooked2.x86_64",
        b"#!/bin/sh\nenv | grep -E '^(DOORSTOP|SWOFTY_OC2|SteamAppId|SteamGameId|LD_PRELOAD)' | sort\nprintf '%s\\n' \"cwd=$(pwd)\"\nprintf '%s\\n' \"args=$*\"\n",
    );
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let game = t.0.join("game");
    // SAFETY: this test is the only one that sets the core folder variable.
    unsafe { std::env::set_var(core_dir::ENV, &core.0) };
    let mut started = start(&data, &game, &linux(), "1.10.63", None).unwrap();
    unsafe { std::env::remove_var(core_dir::ENV) };
    assert_eq!(started.record, None);
    assert!(exited_ok(&mut started));
    started.finish();
    assert_eq!(started.game_pid(), started.pid());
    let out = std::fs::read_to_string(started.session.join("output.log")).unwrap();
    let session = started.session.join("session.json");
    assert!(
        out.contains(&format!("SWOFTY_OC2_SESSION={}", session.display())),
        "{out}"
    );
    assert!(out.contains(&format!(
        "DOORSTOP_TARGET_ASSEMBLY={}",
        core.target_assembly().display()
    )));
    assert!(out.contains(&format!("LD_PRELOAD={}", core.doorstop_linux().display())));
    assert!(out.contains("DOORSTOP_ENABLED=1"));
    assert!(out.contains("SteamAppId=728880"));
    assert!(out.contains(&format!("cwd={}", game.display())));
    assert!(out.contains(&format!(
        "args=-logFile {}",
        started.session.join("player.log").display()
    )));
    let json: session::Session = serde_json::from_slice(&std::fs::read(&session).unwrap()).unwrap();
    assert_eq!(json.addons.len(), 1);
    assert_eq!(json.addons[0].id, "swofty.hello-kitchen");
    assert!(
        started
            .session
            .starts_with(data.join("games/overcooked_2/sessions"))
    );
}

#[test]
fn the_feed_lists_overcooked_2_addons_and_saves_them_in_the_game_folder() {
    let t = Tree::new("feed");
    let feed = SHELF.feed(&t.0);
    assert!(feed.url.ends_with("/v1/addons?game=overcooked_2"), "{}", feed.url);
    assert_eq!(feed.cache, t.0.join("games/overcooked_2/catalog.json"));
    assert_ne!(feed.cache, crate::catalog::Feed::f1_25(&t.0).cache);
    assert_eq!(feed.cached(), None);
    t.file(
        "games/overcooked_2/catalog.json",
        br#"{"addons":[{"id":"swofty.hello-kitchen","name":"Hello Kitchen"}]}"#,
    );
    assert_eq!(feed.cached().unwrap()[0].id, "swofty.hello-kitchen");
    assert!(crate::catalog::cached(&t.0).is_none());
}

fn serve(files: Vec<(String, Vec<u8>)>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let files = Arc::new(files);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let files = files.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                reader.read_line(&mut request).ok();
                let path = request.split_whitespace().nth(1).unwrap_or_default().to_owned();
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) <= 2 {
                        break;
                    }
                }
                let body = files.iter().find(|(p, _)| *p == path).map(|(_, b)| b.clone());
                let (status, body) = body.map_or((404, Vec::new()), |b| (200, b));
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).ok();
                stream.write_all(&body).ok();
                stream.shutdown(std::net::Shutdown::Write).ok();
                std::io::copy(&mut reader, &mut std::io::sink()).ok();
            });
        }
    });
    base
}

fn listed(
    base: &str,
    zip: &[u8],
    id: &str,
    version: &str,
    game: &str,
) -> (crate::catalog::Addon, crate::catalog::Version) {
    let v: crate::catalog::Version = serde_json::from_value(serde_json::json!({
        "version": version,
        "game": game,
        "size": zip.len(),
        "sha256": crate::game_folder::baseline::sha256_bytes(zip),
        "url": format!("{base}/{id}.zip"),
    }))
    .unwrap();
    let addon: crate::catalog::Addon =
        serde_json::from_value(serde_json::json!({ "id": id, "name": "Hello Kitchen" })).unwrap();
    (addon, v)
}

#[test]
fn the_addon_browser_install_downloads_checks_and_installs_into_the_oc2_store() {
    let t = Tree::new("listed");
    let data = t.0.join("data");
    let good = zip_of(&[
        (
            "hello/swofty.json",
            manifest_json("swofty.hello-kitchen", "0.1.0", "overcooked_2").as_bytes(),
        ),
        ("hello/hellokitchen.dll", b"MZ"),
    ]);
    let wrong = zip_of(&[
        (
            "hello/swofty.json",
            manifest_json("swofty.other", "0.1.0", "overcooked_2").as_bytes(),
        ),
        ("hello/other.dll", b"MZ"),
    ]);
    let base = serve(vec![
        ("/swofty.hello-kitchen.zip".into(), good.clone()),
        ("/swofty.other.zip".into(), wrong.clone()),
    ]);
    let (addon, v) = listed(&base, &good, "swofty.hello-kitchen", "0.1.0", "overcooked_2");
    let events = std::cell::RefCell::new(Vec::new());
    let done = SHELF
        .install_listed(&data, &addon, &v, &|e| {
            events.borrow_mut().push(match e {
                Event::Addon(a, _) => format!("addon {}", a.id),
                Event::Stage(s) => format!("{s:?}").split('(').next().unwrap().to_owned(),
                Event::Installed(m) => format!("installed {}", m.id),
                Event::Planned(_) => "planned".into(),
            })
        })
        .unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].id, "swofty.hello-kitchen");
    let mut seen = events.into_inner();
    seen.dedup();
    assert_eq!(
        seen,
        [
            "addon swofty.hello-kitchen",
            "Downloading",
            "Verifying",
            "Installing",
            "installed swofty.hello-kitchen"
        ]
    );
    let listing = SHELF.list(&data);
    assert_eq!(listing.addons.len(), 1);
    assert!(listing.addons[0].enabled);
    assert!(
        !data
            .join("games/overcooked_2/downloads/swofty.hello-kitchen-0.1.0.zip")
            .exists()
    );
    let (other, v) = listed(&base, &wrong, "swofty.other", "0.1.0", "overcooked_2");
    let (_, mut lying) = listed(&base, &wrong, "swofty.other", "0.1.0", "overcooked_2");
    lying.sha256 = "00".repeat(32);
    assert!(SHELF.install_listed(&data, &other, &lying, &|_| {}).is_err());
    let renamed: crate::catalog::Addon =
        serde_json::from_value(serde_json::json!({ "id": "swofty.renamed", "name": "R" })).unwrap();
    let e = SHELF
        .install_listed(&data, &renamed, &v, &|_| {})
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("the registry lists swofty.renamed 0.1.0, the download holds swofty.other 0.1.0"),
        "{e}"
    );
    let (_, f1) = listed(&base, &good, "swofty.hello-kitchen", "0.1.0", "f1_25");
    let e = SHELF
        .install_listed(&data, &addon, &f1, &|_| {})
        .unwrap_err()
        .to_string();
    assert!(e.contains("for f1_25, not Overcooked 2"), "{e}");
    assert_eq!(SHELF.list(&data).addons.len(), 1);
}

#[test]
fn an_addon_id_windows_cannot_name_a_folder_for_is_refused() {
    for good in [
        "swofty.taco-stand",
        "console",
        "con_tent",
        "com10",
        "lpt",
        "a.b_c-1",
    ] {
        assert!(super::manifest::valid_id(good), "{good}");
    }
    for bad in [
        "con",
        "CON",
        "nul.addon",
        "aux",
        "prn.x",
        "com1",
        "LPT9.tools",
        "trailing.",
        ".hidden",
        "",
    ] {
        assert!(!super::manifest::valid_id(bad), "{bad}");
    }
}

#[test]
fn an_addon_whose_id_differs_only_in_case_from_an_installed_one_is_refused() {
    let t = Tree::new("case-twin");
    let data = t.0.join("data");
    let store = Store::new(&data);
    t.addon("src/a", "swofty.tacos", "1.0.0", "overcooked_2");
    t.addon("src/b", "Swofty.Tacos", "1.0.0", "overcooked_2");
    store.install(&t.0.join("src/a")).remove(0).unwrap();
    store.install(&t.0.join("src/a")).remove(0).unwrap();
    let e = store
        .install(&t.0.join("src/b"))
        .remove(0)
        .unwrap_err()
        .to_string();
    assert!(e.contains("differ only in case"), "{e}");
    let left: Vec<String> = std::fs::read_dir(store.addons_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, ["swofty.tacos"]);
}

#[test]
fn a_folder_is_replaced_or_removed_whole_and_a_failed_swap_keeps_the_old_one() {
    let t = Tree::new("folders");
    let dest = t.0.join("addons/swofty.tacos");
    t.file("addons/swofty.tacos/old.txt", b"old");
    t.file("addons/.staging/new.txt", b"new");
    super::folders::swap_in(&t.0.join("addons/.staging"), &dest).unwrap();
    assert_eq!(std::fs::read(dest.join("new.txt")).unwrap(), b"new");
    assert!(!dest.join("old.txt").exists());
    let e = super::folders::swap_in(&t.0.join("addons/.missing"), &dest)
        .unwrap_err()
        .to_string();
    assert!(e.contains("close it and try again"), "{e}");
    assert_eq!(std::fs::read(dest.join("new.txt")).unwrap(), b"new");
    t.file(
        "addons/.old-swofty.tacos-1-1/stale.txt",
        b"left by a swap Windows refused to delete",
    );
    super::folders::remove(&dest).unwrap();
    let left: Vec<_> = std::fs::read_dir(t.0.join("addons")).unwrap().flatten().collect();
    assert!(left.is_empty(), "{left:?}");
    assert!(super::folders::remove(&dest).is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn a_windows_build_under_proton_is_found_running_by_the_wine_path_of_its_session() {
    use std::os::unix::process::CommandExt;
    let t = Tree::new("running-proton");
    let data = t.0.join("data");
    let store = Store::new(&data);
    let session = std::path::absolute(store.sessions_dir().join("20261129-170000")).unwrap();
    t.file(
        "data/games/overcooked_2/sessions/20261129-170000/session.json",
        b"{}",
    );
    let wine = |p: &std::path::Path| format!("Z:{}", p.display().to_string().replace('/', "\\"));
    let mut game = std::process::Command::new("sh")
        .arg0(wine(&t.0.join("game/Overcooked2.exe")))
        .args(["-c", "sleep 30; true"])
        .env(session::ENV, wine(&session.join("session.json")))
        .spawn()
        .unwrap();
    let mut found = Vec::new();
    for _ in 0..50 {
        found = running_sessions(&store);
        if !found.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(running_pids().contains(&game.id()));
    game.kill().ok();
    game.wait().ok();
    assert_eq!(found, [session]);
}

#[cfg(windows)]
#[test]
fn a_windows_game_is_found_running_by_the_pid_its_session_recorded_and_swept_once_it_closes() {
    let t = Tree::new("running-windows");
    let core = t.core();
    let data = t.0.join("data");
    let store = Store::new(&data);
    let game = std::path::absolute(t.0.join("game")).unwrap();
    std::fs::create_dir_all(&game).unwrap();
    let system = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
    std::fs::copy(
        system.join("System32").join("ping.exe"),
        game.join("Overcooked2.exe"),
    )
    .unwrap();
    let session = std::path::absolute(store.sessions_dir().join("20261129-180000")).unwrap();
    std::fs::create_dir_all(&session).unwrap();
    let host = Host {
        os: Os::Windows,
        ..linux()
    };
    let plan = launch::plan(&game, &core, &session.join("session.json"), &host).unwrap();
    let mut record = placed::Record::of(&plan).unwrap();
    plan.place().unwrap();
    let mut pinger = std::process::Command::new(game.join("Overcooked2.exe"))
        .args(["-n", "30", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    record.pid = Some(pinger.id());
    record.write(&session).unwrap();
    assert!(placed::pid_runs(&record));
    assert_eq!(running_sessions(&store), std::slice::from_ref(&session));
    assert!(placed::sweep_here(&store).cleared.is_empty());
    assert!(game.join("winhttp.dll").exists());
    pinger.kill().ok();
    pinger.wait().ok();
    for _ in 0..250 {
        if running_sessions(&store).is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(running_sessions(&store).is_empty());
    assert_eq!(placed::sweep_here(&store).cleared, [session]);
    assert!(!game.join("winhttp.dll").exists());
}

fn pe(machine: u16) -> Vec<u8> {
    let mut exe = vec![0u8; 0x90];
    exe[..2].copy_from_slice(b"MZ");
    exe[60..64].copy_from_slice(&0x80u32.to_le_bytes());
    exe[0x80..0x84].copy_from_slice(b"PE\0\0");
    exe[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
    exe
}

#[test]
fn the_windows_launch_places_the_doorstop_built_for_the_exe_steam_s_32_bit_one_unless_it_is_64_bit() {
    let t = Tree::new("bits");
    let core = t.core();
    let game = t.0.join("game");
    let exe = game.join("Overcooked2.exe");
    t.file("game/Overcooked2.exe", &pe(0x14c));
    assert_eq!(launch::exe_bits(&exe), launch::Bits::X86);
    t.file("game/Overcooked2.exe", b"MZ");
    assert_eq!(launch::exe_bits(&exe), launch::Bits::X86);
    assert_eq!(launch::exe_bits(&game.join("missing.exe")), launch::Bits::X86);
    t.file("game/Overcooked2.exe", &pe(0x8664));
    assert_eq!(launch::exe_bits(&exe), launch::Bits::X64);
    let host = Host {
        os: Os::Windows,
        ..linux()
    };
    let plan = launch::plan(&game, &core, &t.0.join("s").join("session.json"), &host).unwrap();
    assert_eq!(
        plan.place,
        [Place::Copy {
            from: core.doorstop_windows(launch::Bits::X64),
            to: game.join("winhttp.dll"),
        }]
    );
    plan.place().unwrap();
    assert_eq!(
        std::fs::read(game.join("winhttp.dll")).unwrap(),
        b"MZ doorstop x64"
    );
}
