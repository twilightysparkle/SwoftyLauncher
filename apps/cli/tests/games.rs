use std::path::{Path, PathBuf};
use std::process::Command;

struct Root(PathBuf);

impl Root {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!("swofty-cli-games-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(root.join("steam/steamapps")).unwrap();
        Self(root)
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn library(&self) -> PathBuf {
        let lib = self.0.join("lib2");
        self.write(
            "steam/steamapps/libraryfolders.vdf",
            &format!(
                r#""libraryfolders" {{ "0" {{ "path" "{}" }} "1" {{ "path" "{}" }} }}"#,
                vdf_path(&self.0.join("steam")),
                vdf_path(&lib)
            ),
        );
        lib
    }

    fn app(&self, lib: &Path, app_id: u32, installdir: &str, buildid: &str, exe: &str) -> PathBuf {
        let rel = lib.strip_prefix(&self.0).unwrap().display().to_string();
        self.write(
            &format!("{rel}/steamapps/appmanifest_{app_id}.acf"),
            &format!(
                r#""AppState" {{ "appid" "{app_id}" "installdir" "{installdir}" "buildid" "{buildid}" }}"#
            ),
        );
        self.write(&format!("{rel}/steamapps/common/{installdir}/{exe}"), "MZ");
        lib.join("steamapps").join("common").join(installdir)
    }

    fn games(&self, args: &[&str]) -> String {
        let mut all = vec!["games"];
        all.extend_from_slice(args);
        self.ok(&all)
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_swofty"))
            .args(args)
            .env("SWOFTY_DATA_DIR", self.0.join("data"))
            .env("SWOFTY_STEAM_ROOT_ONLY", self.0.join("steam"))
            .env("SWOFTY_OC2_CORE_DIR", self.0.join("dist"))
            .env("SWOFTY_F1M_IGNORE_PROCESSES", "1")
            .env("SWOFTY_F1M_SAVED_DIR", self.0.join("saved"))
            .env_remove("SWOFTY_F1M_PLACE")
            .env("SWOFTY_USAGE", "0")
            .env_remove("SWOFTY_STEAM_ROOT")
            .env_remove("LD_PRELOAD")
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn fails(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(!out.status.success(), "{args:?} succeeded");
        String::from_utf8(out.stderr).unwrap()
    }

    fn oc2_addon(&self, rel: &str, id: &str, game: &str) -> PathBuf {
        self.write(
            &format!("{rel}/swofty.json"),
            &serde_json::json!({
                "id": id, "name": "Hello Kitchen", "version": "0.1.0", "author": "Swofty",
                "compat": { "game": game, "std": ">=0.1.0" }, "assemblies": ["HelloKitchen.dll"],
            })
            .to_string(),
        );
        self.write(&format!("{rel}/HelloKitchen.dll"), "MZ");
        self.0.join(rel)
    }

    fn core(&self) {
        self.write("dist/core.json", r#"{"core":"0.1.0","std":"0.1.0"}"#);
        self.write("dist/core/Swofty.Overcooked2.Core.dll", "MZ");
        self.write("dist/doorstop/linux_x64/libdoorstop.so", "ELF");
        self.write("dist/doorstop/windows_x86/winhttp.dll", "MZ");
        self.write("dist/doorstop/windows_x64/winhttp.dll", "MZ");
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn vdf_path(p: &Path) -> String {
    p.display().to_string().replace('\\', "\\\\")
}

#[test]
fn games_json_lists_f1_25_not_found_and_overcooked_2_found_on_steam() {
    let root = Root::new("json");
    let lib = root.library();
    let oc2 = root.app(&lib, 728_880, "Overcooked! 2", "123", "Overcooked2.exe");
    let json: serde_json::Value = serde_json::from_str(&root.games(&["--json"])).unwrap();
    assert_eq!(
        json,
        serde_json::json!([
            { "id": "f1_25", "name": "F1 25", "support": "full", "found": [] },
            {
                "id": "overcooked_2",
                "name": "Overcooked 2",
                "support": "full",
                "found": [{ "dir": oc2, "store": "steam", "build_id": 123 }]
            },
            { "id": "f1_manager_24", "name": "F1 Manager 2024", "support": "full", "found": [] }
        ])
    );
}

#[test]
fn games_finds_f1_25_where_swofty_game_list_does() {
    let root = Root::new("f1");
    let lib = root.library();
    let f1 = root.app(&lib, 3_059_520, "F1 25", "25251167", "F1_25.exe");
    root.app(&lib, 728_880, "Overcooked! 2", "123", "F1_25.exe");
    let json: serde_json::Value = serde_json::from_str(&root.games(&["--json"])).unwrap();
    assert_eq!(
        json[0]["found"],
        serde_json::json!([{ "dir": f1, "store": "steam", "build_id": 25_251_167 }])
    );
    assert_eq!(json[1]["found"], serde_json::json!([]));
}

#[test]
fn games_says_every_game_is_supported() {
    let root = Root::new("text");
    let lib = root.library();
    let oc2 = root.app(&lib, 728_880, "Overcooked! 2", "123", "Overcooked2.exe");
    assert_eq!(
        root.games(&[]),
        format!(
            "F1 25: supported\n  not found\nOvercooked 2: supported\n  Steam      {}\nF1 Manager 2024: supported\n  not \
             found\n",
            oc2.display()
        )
    );
}

#[test]
fn games_finds_the_overcooked_2_linux_build() {
    let root = Root::new("linux");
    let lib = root.library();
    let oc2 = root.app(&lib, 728_880, "Overcooked! 2", "20236421", "Overcooked2.x86_64");
    let json: serde_json::Value = serde_json::from_str(&root.games(&["--json"])).unwrap();
    assert_eq!(
        json[1]["found"],
        serde_json::json!([{ "dir": oc2, "store": "steam", "build_id": 20_236_421 }])
    );
}

#[test]
fn overcooked_2_addons_install_list_disable_enable_and_remove() {
    let root = Root::new("oc2-addons");
    fn with<'a>(rest: &[&'a str]) -> Vec<&'a str> {
        [&["--game", "overcooked_2"][..], rest].concat()
    }
    assert!(
        root.ok(&with(&["addons", "list"]))
            .starts_with("no Overcooked 2 addons installed in ")
    );
    let src = root.oc2_addon("src/hello", "swofty.hello-kitchen", "overcooked_2");
    let src = src.display().to_string();
    assert_eq!(
        root.ok(&with(&["addons", "install", &src])),
        "installed swofty.hello-kitchen 0.1.0 (on)\n"
    );
    let line = |state: &str| {
        format!(
            "{:32} {:10} {state:9} Hello Kitchen\n",
            "swofty.hello-kitchen", "0.1.0"
        )
    };
    assert_eq!(root.ok(&with(&["addons", "list"])), line("enabled"));
    assert_eq!(
        root.ok(&with(&["addons", "disable", "swofty.hello-kitchen"])),
        "disabled swofty.hello-kitchen\n"
    );
    assert_eq!(root.ok(&with(&["addons", "list"])), line("disabled"));
    assert_eq!(
        root.ok(&with(&["addons", "enable", "swofty.hello-kitchen"])),
        "enabled swofty.hello-kitchen\n"
    );
    let enabled = std::fs::read_to_string(root.0.join("data/games/overcooked_2/enabled.json")).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&enabled).unwrap(),
        serde_json::json!({ "enabled": ["swofty.hello-kitchen"] })
    );
    assert!(
        root.fails(&with(&["addons", "disable", "a.nope"]))
            .contains("no addon named a.nope")
    );
    let removed = root.ok(&with(&["addons", "remove", "swofty.hello-kitchen"]));
    let kept = removed
        .strip_prefix(
            "removed swofty.hello-kitchen\nyour earlier copy of Hello Kitchen stays for 14 days in ",
        )
        .unwrap_or_else(|| panic!("{removed}"));
    assert!(
        Path::new(kept.trim_end()).join("swofty.json").is_file(),
        "{removed}"
    );
    assert!(
        !root
            .0
            .join("data/games/overcooked_2/addons/swofty.hello-kitchen")
            .exists()
    );
    assert!(!root.0.join("data/addons/swofty.hello-kitchen").exists());
}

#[test]
fn each_game_refuses_the_others_addons() {
    let root = Root::new("cross");
    let f1 = root.oc2_addon("src/f1", "a.f1", "f1_25").display().to_string();
    let oc2 = root
        .oc2_addon("src/oc2", "a.oc2", "overcooked_2")
        .display()
        .to_string();
    let e = root.fails(&["--game", "overcooked_2", "addons", "install", &f1]);
    assert!(e.contains("is an addon for F1 25, not Overcooked 2"), "{e}");
    let e = root.fails(&["addons", "install", &oc2]);
    assert!(e.contains("is an addon for Overcooked 2, not F1 25"), "{e}");
}

#[test]
fn f1_25_commands_are_refused_for_overcooked_2_and_play_is_refused_for_f1_25() {
    let root = Root::new("scope");
    let e = root.fails(&["--game", "overcooked_2", "build"]);
    assert!(
        e.contains(
            "this command is for F1 25; for Overcooked 2 use addons, levels, play, games or run (its Steam launch option)"
        ),
        "{e}"
    );
    let e = root.fails(&["play", "--dry-run"]);
    assert!(e.contains("F1 25 plays through Steam or the EA app"), "{e}");
    let e = root.fails(&["--game", "minecraft", "games"]);
    assert!(e.contains("minecraft is not a game the launcher knows"), "{e}");
}

#[test]
#[cfg(not(windows))]
fn play_dry_run_prints_the_session_and_the_contract_environment() {
    let root = Root::new("play");
    root.core();
    let lib = root.library();
    let game = root.app(&lib, 728_880, "Overcooked! 2", "20236421", "Overcooked2.x86_64");
    let src = root.oc2_addon("src/hello", "swofty.hello-kitchen", "overcooked_2");
    root.ok(&[
        "--game",
        "overcooked_2",
        "addons",
        "install",
        &src.display().to_string(),
    ]);
    let out = root.ok(&["--game", "overcooked_2", "play", "--dry-run"]);
    let dist = root.0.join("dist");
    for want in [
        format!("cwd {}", game.display()),
        "env SteamAppId=728880".to_owned(),
        "env SteamGameId=728880".to_owned(),
        "env DOORSTOP_ENABLED=1".to_owned(),
        format!(
            "env DOORSTOP_TARGET_ASSEMBLY={}",
            dist.join("core/Swofty.Overcooked2.Core.dll").display()
        ),
        "env SWOFTY_OC2_SESSION=".to_owned(),
        "\"id\": \"swofty.hello-kitchen\"".to_owned(),
        "\"schema\": 1".to_owned(),
    ] {
        assert!(out.contains(&want), "{want} not in\n{out}");
    }
    assert!(!root.0.join("data/games/overcooked_2/sessions").exists());
}

#[test]
#[cfg(windows)]
fn play_dry_run_on_windows_places_doorstop_next_to_the_exe() {
    let root = Root::new("play-windows");
    root.core();
    let lib = root.library();
    let game = root.app(&lib, 728_880, "Overcooked! 2", "20236421", "Overcooked2.exe");
    let out = root.ok(&["--game", "overcooked_2", "play", "--dry-run"]);
    for want in [
        format!("cwd {}", game.display()),
        "env SteamAppId=728880".to_owned(),
        "env SWOFTY_OC2_SESSION=".to_owned(),
        format!("place {}", game.join("winhttp.dll").display()),
        format!("run {} -logFile ", game.join("Overcooked2.exe").display()),
        "player.log -swofty-session ".to_owned(),
        format!(
            "session.json --doorstop-enabled true --doorstop-target-assembly {}",
            root.0
                .join("dist")
                .join("core")
                .join("Swofty.Overcooked2.Core.dll")
                .display()
        ),
    ] {
        assert!(out.contains(&want), "{want} not in\n{out}");
    }
    assert!(!out.contains("doorstop_config.ini"), "{out}");
    assert!(!game.join("winhttp.dll").exists());
    assert!(!root.0.join("data/games/overcooked_2/sessions").exists());
}

#[test]
fn removing_the_steam_launch_option_says_when_there_is_nothing_to_take_out() {
    let root = Root::new("remove-option");
    let lib = root.library();
    root.app(&lib, 728_880, "Overcooked! 2", "20236421", "Overcooked2.x86_64");
    root.write(
        "steam/userdata/1/config/localconfig.vdf",
        "\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t}\n}\n",
    );
    let out = root.ok(&["--game", "overcooked_2", "play", "--remove-steam-option"]);
    assert!(
        out.contains("Overcooked 2's Steam launch option has no part of the launcher in it"),
        "{out}"
    );
    let e = root.fails(&[
        "--game",
        "overcooked_2",
        "play",
        "--remove-steam-option",
        "--direct",
    ]);
    assert!(e.contains("cannot be used with"), "{e}");
}

#[test]
#[cfg(not(windows))]
fn the_steam_launch_option_puts_the_core_in_steam_s_command_and_becomes_it() {
    use std::os::unix::fs::PermissionsExt;
    let root = Root::new("steam-wrap");
    root.core();
    let lib = root.library();
    let game = root.app(&lib, 728_880, "Overcooked! 2", "20236421", "Overcooked2.x86_64");
    let src = root.oc2_addon("src/hello", "swofty.hello-kitchen", "overcooked_2");
    root.ok(&[
        "--game",
        "overcooked_2",
        "addons",
        "install",
        &src.display().to_string(),
    ]);
    let dump = root.0.join("dump.txt");
    root.write(
        "steam/ubuntu12_32/reaper",
        "#!/bin/sh\nwhile [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"\n",
    );
    let reaper = root.0.join("steam/ubuntu12_32/reaper");
    std::fs::set_permissions(&reaper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let game_exe = game.join("Overcooked2.x86_64");
    std::fs::write(
        &game_exe,
        "#!/bin/sh\n{ for a in \"$@\"; do echo \"arg $a\"; done; env | sed 's/^/env /'; } > \"$DUMP\"\nexit 7\n",
    )
    .unwrap();
    std::fs::set_permissions(&game_exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let exe = game.join("Overcooked2.x86_64").display().to_string();
    let out = Command::new(env!("CARGO_BIN_EXE_swofty"))
        .args(["--game", "overcooked_2", "run", "--"])
        .args([
            reaper.display().to_string().as_str(),
            "SteamLaunch",
            "AppId=728880",
            "--",
            &exe,
        ])
        .env("SWOFTY_DATA_DIR", root.0.join("data"))
        .env("SWOFTY_STEAM_ROOT_ONLY", root.0.join("steam"))
        .env("SWOFTY_OC2_CORE_DIR", root.0.join("dist"))
        .env("SWOFTY_USAGE", "0")
        .env("DUMP", &dump)
        .env_remove("LD_PRELOAD")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(7),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let dump = std::fs::read_to_string(&dump).unwrap();
    let args: Vec<&str> = dump.lines().filter_map(|l| l.strip_prefix("arg ")).collect();
    let env = |key: &str| {
        dump.lines()
            .find_map(|l| l.strip_prefix("env ")?.strip_prefix(&format!("{key}=")))
            .unwrap_or_else(|| panic!("{key} not in\n{dump}"))
            .to_owned()
    };
    let session = PathBuf::from(env("SWOFTY_OC2_SESSION"));
    let dir = session.parent().unwrap();
    assert_eq!(
        args,
        [
            "-logFile",
            &dir.join("player.log").display().to_string(),
            "-swofty-session",
            &session.display().to_string(),
        ]
    );
    let dist = root.0.join("dist");
    assert_eq!(env("DOORSTOP_ENABLED"), "1");
    assert_eq!(
        env("DOORSTOP_TARGET_ASSEMBLY"),
        dist.join("core/Swofty.Overcooked2.Core.dll")
            .display()
            .to_string()
    );
    assert_eq!(
        env("LD_PRELOAD"),
        dist.join("doorstop/linux_x64/libdoorstop.so")
            .display()
            .to_string()
    );
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&session).unwrap()).unwrap();
    assert_eq!(json["addons"][0]["id"], "swofty.hello-kitchen");
    assert_eq!(json["game_dir"], serde_json::json!(game));
    assert!(dir.join("steam-launch.log").is_file());

    let e = root.fails(&["--game", "overcooked_2", "run"]);
    assert!(e.contains("is Overcooked 2's Steam launch option"), "{e}");
}

fn level_json(id: &str, name: &str, version: u32) -> String {
    serde_json::json!({
        "schema": 1, "game": "overcooked_2", "id": id, "name": name, "description": "Two kitchens, one hatch.",
        "author": "swofty", "version": version, "base": { "scene": "Scene_World1_Level1", "title": "1-1" },
        "players": { "min": 1, "max": 4 }, "time_limit": 180, "core": ">=0.2.0", "layout": { "objects": [] }
    })
    .to_string()
}

impl Root {
    fn level(&self, rel: &str, id: &str, name: &str) -> PathBuf {
        self.write(&format!("{rel}/level.json"), &level_json(id, name, 3));
        std::fs::write(
            self.0.join(rel).join("thumbnail.png"),
            b"\x89PNG\r\n\x1a\n\0\0\0\0",
        )
        .unwrap();
        self.0.join(rel)
    }
}

fn with_oc2<'a>(rest: &[&'a str]) -> Vec<&'a str> {
    [&["--game", "overcooked_2"][..], rest].concat()
}

#[test]
fn levels_mine_lists_the_editor_levels_and_upload_needs_the_discord_sign_in() {
    let root = Root::new("levels-mine");
    assert!(
        root.ok(&with_oc2(&["levels", "mine"]))
            .contains("make one in the game: MODS > LEVEL EDITOR")
    );
    root.level(
        "data/games/overcooked_2/levels/mine/a1b2c3d4e5f6",
        "a1b2c3d4e5f6",
        "Pass the Plates",
    );
    root.write(
        "data/games/overcooked_2/levels/downloaded/0123456789ab/level.json",
        "{}",
    );
    let out = root.ok(&with_oc2(&["levels", "mine"]));
    let mut lines = out.lines();
    let first = lines.next().unwrap();
    assert!(
        first.starts_with("a1b2c3d4e5f6 v3    mine       Pass the Plates (1-1, 1-4 players)"),
        "{out}"
    );
    assert!(
        lines
            .next()
            .unwrap()
            .starts_with("0123456789ab ?     unusable   "),
        "{out}"
    );
    let e = root.fails(&with_oc2(&["levels", "upload", "a1b2c3d4e5f6"]));
    assert!(e.contains("sign in with Discord in Swofty Launcher first"), "{e}");
    let e = root.fails(&["levels", "mine"]);
    assert!(e.contains("F1 25 has no custom levels"), "{e}");
}

#[test]
#[cfg(not(windows))]
fn levels_play_starts_the_game_with_the_level_in_its_session() {
    use std::os::unix::fs::PermissionsExt;
    let root = Root::new("levels-play");
    root.core();
    let level = root.level("src/plates", "a1b2c3d4e5f6", "Pass the Plates");
    root.write("game/Overcooked2.x86_64", "#!/bin/sh\nexit 0\n");
    let exe = root.0.join("game/Overcooked2.x86_64");
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let game = root.0.join("game").display().to_string();
    let out = root.ok(&with_oc2(&[
        "levels",
        "play",
        &level.display().to_string(),
        "--game-dir",
        &game,
    ]));
    assert!(out.contains("to play Pass the Plates"), "{out}");
    let session = out
        .lines()
        .find_map(|l| l.strip_prefix("session "))
        .map(PathBuf::from)
        .unwrap();
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(session.join("session.json")).unwrap()).unwrap();
    assert_eq!(json["play_level"], serde_json::json!(level));
    assert_eq!(json["inbox"], serde_json::json!(session.join("inbox")));
    assert_eq!(
        json["levels_dir"],
        serde_json::json!(root.0.join("data/games/overcooked_2/levels"))
    );
    assert!(session.join("outbox").is_dir());
    let e = root.fails(&with_oc2(&["levels", "play", "not-a-level"]));
    assert!(
        e.contains("not-a-level is not a level folder or a level id"),
        "{e}"
    );
}

#[test]
#[cfg(not(windows))]
fn a_level_plays_only_once_every_addon_it_lists_is_installed_and_on() {
    use std::os::unix::fs::PermissionsExt;
    let root = Root::new("levels-addons");
    root.core();
    let mut level: serde_json::Value =
        serde_json::from_str(&level_json("a1b2c3d4e5f6", "Taco Night", 1)).unwrap();
    level["schema"] = 2.into();
    level["addons"] =
        serde_json::json!([{"id": "swofty.hello", "version": "0.1.0", "name": "Hello Kitchen"}]);
    root.write(
        "data/games/overcooked_2/levels/mine/a1b2c3d4e5f6/level.json",
        &level.to_string(),
    );
    let out = root.ok(&with_oc2(&["levels", "mine"]));
    assert!(out.contains("needs Hello Kitchen 0.1.0"), "{out}");
    root.write("game/Overcooked2.x86_64", "#!/bin/sh\nexit 0\n");
    let exe = root.0.join("game/Overcooked2.x86_64");
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let game = root.0.join("game").display().to_string();
    let play = with_oc2(&["levels", "play", "a1b2c3d4e5f6", "--game-dir", &game]);
    let e = root.fails(&play);
    assert!(
        e.contains(
            "Taco Night needs addons that aren't installed and on: Hello Kitchen 0.1.0 (not installed)"
        ),
        "{e}"
    );
    let addon = root.oc2_addon("src/hello", "swofty.hello", "overcooked_2");
    root.ok(&with_oc2(&["addons", "install", &addon.display().to_string()]));
    root.ok(&with_oc2(&["addons", "disable", "swofty.hello"]));
    assert!(root.fails(&play).contains("Hello Kitchen 0.1.0 (off)"));
    root.ok(&with_oc2(&["addons", "enable", "swofty.hello"]));
    assert!(root.ok(&play).contains("to play Taco Night"));
}

#[test]
fn levels_list_and_download_read_the_levels_server() {
    use std::io::{BufRead, BufReader, Write};
    let root = Root::new("levels-list");
    let src = root.level("src/plates", "a1b2c3d4e5f6", "Pass the Plates");
    let (_, zip) = swofty_core::games::overcooked_2::levels::package::pack(&src).unwrap();
    let mut entry: serde_json::Value =
        serde_json::from_str(&level_json("a1b2c3d4e5f6", "Pass the Plates", 3)).unwrap();
    entry.as_object_mut().unwrap().remove("layout");
    entry["uploader"] = serde_json::json!({"id": "1", "name": "chef", "avatar": null});
    entry["plays"] = 12.into();
    entry["downloads"] = 7.into();
    entry["size"] = zip.len().into();
    entry["sha256"] = swofty_core::game_folder::baseline::sha256_bytes(&zip).into();
    let list = serde_json::json!({ "levels": [entry.clone()] }).to_string();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).ok();
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).unwrap_or(0) <= 2 {
                    break;
                }
            }
            let path = line.split_whitespace().nth(1).unwrap_or_default().to_owned();
            let body: Vec<u8> = match path.as_str() {
                p if p.starts_with("/v1/levels?") => list.clone().into_bytes(),
                "/v1/levels/a1b2c3d4e5f6" => entry.to_string().into_bytes(),
                "/v1/levels/a1b2c3d4e5f6/download" => zip.clone(),
                _ => Vec::new(),
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).ok();
            stream.write_all(&body).ok();
        }
    });
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_swofty"))
            .args(with_oc2(args))
            .env("SWOFTY_DATA_DIR", root.0.join("data"))
            .env("SWOFTY_REGISTRY_URL", &base)
            .env("SWOFTY_USAGE", "0")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let out = run(&["levels", "list", "--sort", "plays"]);
    assert!(
        out.lines()
            .nth(1)
            .unwrap()
            .starts_with("a1b2c3d4e5f6    3     12         7  Pass the Plates by chef (1-1, 1-4 players)"),
        "{out}"
    );
    let out = run(&["levels", "download", "a1b2c3d4e5f6"]);
    let dir = [
        "data",
        "games",
        "overcooked_2",
        "levels",
        "downloaded",
        "a1b2c3d4e5f6",
    ]
    .iter()
    .fold(root.0.clone(), |dir, part| dir.join(part));
    assert_eq!(out, format!("downloaded a1b2c3d4e5f6 v3 to {}\n", dir.display()));
    assert!(dir.join("level.json").is_file() && dir.join("thumbnail.png").is_file());
    assert!(run(&["levels", "mine"]).contains("downloaded"));
}

#[test]
fn f1_manager_24_addons_build_restore_and_a_dry_run_play() {
    let root = Root::new("f1m");
    fn with<'a>(rest: &[&'a str]) -> Vec<&'a str> {
        [&["--game", "f1_manager_24"][..], rest].concat()
    }
    root.write(
        "src/overlay/swofty.json",
        r#"{"id":"swofty.f1m-overlay","name":"Overlay","version":"1.0.0","compat":{"game":"f1_manager_24"},"kind":"ui"}"#,
    );
    root.write(
        "src/overlay/ui/swofty/addons/swofty.f1m-overlay/main.js",
        "define([], () => {});",
    );
    root.write("game/F1Manager24.exe", "MZ");
    root.write("game/F1Manager24/Content/Paks/global.utoc", "x");
    let src = root.0.join("src/overlay").display().to_string();
    let game = root.0.join("game").display().to_string();
    let out = root.ok(&with(&["addons", "install", &src]));
    assert!(out.contains("installed swofty.f1m-overlay 1.0.0 (on)"), "{out}");
    assert!(root.ok(&with(&["addons", "list"])).contains("swofty.f1m-overlay"));
    root.ok(&with(&["build", "--game", &game]));
    let out = root.ok(&with(&["play", "--dry-run", "--dir", &game]));
    assert!(out.contains(&format!("copy {game}")), "{out}");
    let saved_paks = root.0.join("saved").join("Paks");
    assert!(
        out.contains(&format!(
            "place {}",
            saved_paks.join("zzzz_swofty_P.pak").display()
        )),
        "{out}"
    );
    assert!(!out.contains("~mods"), "{out}");
    let out = root.ok(&with(&["restore"]));
    assert!(out.starts_with("restored: "), "{out}");
    let e = root.fails(&with(&["apply"]));
    assert!(
        e.contains(
            "this command is for F1 25; for F1 Manager 2024 use addons, play, build, restore, career or games"
        ),
        "{e}"
    );
}
