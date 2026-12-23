//! Epic copies installed through Heroic Games Launcher (Legendary) on Linux: finding them, the URI that starts one
//! and the per-game environment override that has Wine load the native loader.
//!
//! A game's Heroic settings are `GamesConfig/<app name>.json` in Heroic's config folder (`~/.config/heroic`, or
//! `~/.var/app/com.heroicgameslauncher.hgl/config/heroic` for its Flatpak): `{ "<app name>": { …,
//! "enviromentOptions": [{ "key", "value" }] }, "version": "v0", "explicit": true }`, Heroic's own spelling, as its
//! `src/backend/game_config.ts` reads and writes them. A game without settings of its own falls back to
//! `defaultSettings` in Heroic's `config.json`. Heroic reads a game's settings once and keeps them until it closes.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::{Value, json};

use crate::game_folder::copies::same_dir;

pub const FLATPAK_ID: &str = "com.heroicgameslauncher.hgl";
pub const ENV_KEY: &str = "WINEDLLOVERRIDES";
/// The name Heroic runs under.
pub const PROCESS: &str = "heroic";

/// A game Legendary installed: its Epic app name, folder, and the Heroic config folder that manages it, when
/// Heroic does (a Legendary of its own has none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroicApp {
    pub app_name: String,
    pub dir: PathBuf,
    pub config_root: Option<PathBuf>,
}

impl HeroicApp {
    /// The `heroic://` URI that has Heroic start the game, with `args` for the game.
    pub fn launch_uri(&self, args: &[String]) -> Option<String> {
        let safe = |s: &str| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        };
        let mut uri = format!("heroic://launch?appName={}&runner=legendary", self.app_name);
        for a in args {
            uri.push_str("&arg=");
            uri.extend(a.bytes().map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
                b => format!("%{b:02X}"),
            }));
        }
        safe(&self.app_name).then_some(uri)
    }

    /// Heroic's settings file for the game.
    pub fn config_path(&self) -> Option<PathBuf> {
        Some(
            self.config_root
                .as_ref()?
                .join("GamesConfig")
                .join(format!("{}.json", self.app_name)),
        )
    }
}

fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// The `installed.json` files of Legendary on this computer: Heroic's own, in its flatpak or not, and a Legendary of
/// its own. Linux only.
pub fn installed_files() -> Vec<PathBuf> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let Some(config) = config_home() else {
        return Vec::new();
    };
    let flatpak =
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".var/app").join(FLATPAK_ID).join("config"));
    let mut out = vec![config.join("heroic/legendaryConfig/legendary/installed.json")];
    out.extend(flatpak.map(|f| f.join("heroic/legendaryConfig/legendary/installed.json")));
    out.push(config.join("legendary/installed.json"));
    out.retain(|p| p.is_file());
    out
}

/// The Heroic config folder an `installed.json` lies in, when it is Heroic's own.
fn config_root_of(installed: &Path) -> Option<PathBuf> {
    let root = installed.parent()?.parent()?.parent()?;
    (root.file_name()? == "heroic").then(|| root.to_path_buf())
}

/// The games of the `installed.json` files whose launch exe is `exe` and is in the folder.
pub fn apps(files: &[PathBuf], exe: &str) -> Vec<HeroicApp> {
    let mut out: Vec<HeroicApp> = Vec::new();
    for file in files {
        let Some(Value::Object(games)) = std::fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            continue;
        };
        let mut names: Vec<&String> = games.keys().collect();
        names.sort();
        for name in names {
            let game = &games[name];
            let (Some(path), Some(launch)) = (
                game.get("install_path").and_then(Value::as_str),
                game.get("executable").and_then(Value::as_str),
            ) else {
                continue;
            };
            let launch = PathBuf::from(launch.replace('\\', "/"));
            let named = launch
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(exe));
            let dir = PathBuf::from(path);
            if named && dir.join(&launch).is_file() && !out.iter().any(|o| same_dir(&o.dir, &dir)) {
                out.push(HeroicApp {
                    app_name: game
                        .get("app_name")
                        .and_then(Value::as_str)
                        .unwrap_or(name)
                        .to_owned(),
                    dir,
                    config_root: config_root_of(file),
                });
            }
        }
    }
    out
}

/// The game in `game_dir` among the `installed.json` files.
pub fn app_in(files: &[PathBuf], exe: &str, game_dir: &Path) -> Option<HeroicApp> {
    apps(files, exe).into_iter().find(|a| same_dir(&a.dir, game_dir))
}

/// Heroic's own settings file, whose `defaultSettings` a game without settings of its own falls back to.
fn global_path(app: &HeroicApp) -> Option<PathBuf> {
    Some(app.config_root.as_ref()?.join("config.json"))
}

/// The value of the entry named `key` among Heroic environment entries, without the quotes Heroic takes off. The
/// name matches exactly, as Wine reads its variables.
fn env_value(list: &[Value], key: &str) -> Option<String> {
    list.iter()
        .find(|e| e.get("key").and_then(Value::as_str) == Some(key))
        .map(|e| {
            e.get("value")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim_matches('"')
                .to_owned()
        })
}

/// `doc`, a Heroic settings document for `app` (null when the game has none), with the `WINEDLLOVERRIDES`
/// environment entry having Wine load the game folder's `version.dll` first, as
/// [`crate::session::with_version_override`] makes it, and that entry's value; `None` when it already does. A game
/// without environment entries of its own takes Heroic's defaults (`global`, Heroic's `config.json`), as Heroic
/// does, so they stay. Every other setting stays as it is.
pub fn with_override(doc: &Value, app: &str, global: &Value) -> crate::Result<Option<(Value, String)>> {
    let odd = |what: &str| {
        crate::Error::Other(format!(
            "Heroic's settings for {app} have {what}, which Heroic never writes, so the launcher leaves them \
             alone"
        ))
    };
    let mut doc = match doc {
        Value::Null => json!({ "version": "v0", "explicit": true }),
        Value::Object(_) => doc.clone(),
        _ => return Err(odd("no settings object")),
    };
    let settings = doc
        .as_object_mut()
        .and_then(|d| {
            d.entry(app.to_owned())
                .or_insert_with(|| json!({}))
                .as_object_mut()
        })
        .ok_or_else(|| odd(&format!("`{app}` as something other than an object")))?;
    let defaults = || {
        global
            .get("defaultSettings")
            .and_then(|d| d.get("enviromentOptions"))
            .filter(|l| l.is_array())
            .cloned()
            .unwrap_or_else(|| json!([]))
    };
    let list = settings
        .entry("enviromentOptions")
        .or_insert_with(defaults)
        .as_array_mut()
        .ok_or_else(|| odd("`enviromentOptions` as something other than a list"))?;
    let Some(value) = crate::session::with_version_override(env_value(list, ENV_KEY).as_deref()) else {
        return Ok(None);
    };
    let entry = Value::String(value.clone());
    match list
        .iter_mut()
        .find(|e| e.get("key").and_then(Value::as_str) == Some(ENV_KEY))
    {
        Some(e) => e["value"] = entry,
        None => list.push(json!({ "key": ENV_KEY, "value": entry })),
    }
    Ok(Some((doc, value)))
}

/// A Heroic JSON file: null when there is none, an error when it can't be read or isn't JSON.
fn load(path: &Path) -> crate::Result<Value> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| {
            crate::Error::Other(format!(
                "{} isn't JSON the launcher can read ({e}), so it leaves the file alone",
                path.display()
            ))
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
        Err(e) => Err(crate::io_err(path)(e)),
    }
}

/// Whether Heroic starts the game with Wine loading the native loader: the game's settings, or Heroic's defaults
/// for a game without environment entries of its own, have the override.
pub fn has_override(app: &HeroicApp) -> bool {
    let Some(path) = app.config_path() else {
        return false;
    };
    let global = global_path(app)
        .and_then(|p| load(&p).ok())
        .unwrap_or(Value::Null);
    load(&path)
        .and_then(|doc| with_override(&doc, &app.app_name, &global))
        .is_ok_and(|next| next.is_none())
}

/// The prefix explicitly selected for this game in Heroic's per-game settings.
pub fn wine_prefix(app: &HeroicApp) -> Option<PathBuf> {
    app.launch_uri(&[])?;
    let doc = read(app)?;
    let prefix = PathBuf::from(doc.get(&app.app_name)?.get("winePrefix")?.as_str()?);
    prefix.is_absolute().then_some(prefix)
}

fn read(app: &HeroicApp) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(app.config_path()?).ok()?).ok()
}

/// Sets the override ([`with_override`]) in the game's Heroic settings file, `GamesConfig/<app name>.json`, keeping
/// every other setting. The file is written whole beside the old one and moved over it, so a cut write leaves the
/// old file; a linked file is written where the link points, and a file that isn't JSON is left alone. Gives the
/// value set, none when the settings already have it.
pub fn set_override(app: &HeroicApp) -> crate::Result<Option<String>> {
    let Some(path) = app.config_path() else {
        return Err(crate::Error::Other(
            "this copy isn't managed by Heroic, so there are no Heroic settings to change".into(),
        ));
    };
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    let global = global_path(app)
        .and_then(|p| load(&p).ok())
        .unwrap_or(Value::Null);
    let Some((next, value)) = with_override(&load(&path)?, &app.app_name, &global)? else {
        return Ok(None);
    };
    crate::write_json_shared(&path, &next)?;
    Ok(Some(value))
}

/// Whether a process is Heroic: its own program (the deb, rpm, AppImage, Flatpak and AUR `-bin` packages), or the
/// system's Electron running Heroic's app, as the packages built from source start it (Arch's and CachyOS's
/// `electron43 /usr/lib/heroic-games-launcher/app.asar`, the AUR's `/usr/lib/heroic/app.asar`, nixpkgs'
/// `share/heroic/resources/app.asar`). A game Heroic started, its Legendary and another program given a path with
/// `heroic` in it are not.
fn is_heroic(comm: &str, cmdline: &[u8]) -> bool {
    let mut args = cmdline
        .split(|&b| b == 0)
        .filter(|a| !a.is_empty())
        .map(String::from_utf8_lossy);
    let program = args.next().unwrap_or_default();
    let program = program.rsplit(['/', '\\']).next().unwrap_or_default();
    if comm == PROCESS || program.eq_ignore_ascii_case(PROCESS) {
        return true;
    }
    let electron = program
        .strip_prefix("electron")
        .is_some_and(|version| version.bytes().all(|b| b.is_ascii_digit()));
    electron
        && args
            .find(|a| !a.starts_with('-'))
            .is_some_and(|a| is_heroic_app(&a))
}

fn is_heroic_app(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let mut up = path.rsplit('/');
    if up.next() != Some("app.asar") {
        return false;
    }
    let folder = match up.next() {
        Some("resources") => up.next(),
        folder => folder,
    };
    matches!(folder, Some("heroic" | "heroic-games-launcher"))
}

fn processes() -> Vec<u32> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    crate::platform::process::matching(is_heroic)
}

/// Whether Heroic runs on this computer, in its Flatpak or not. Heroic keeps the settings it read for a game until
/// it closes, so a change to the file reaches the game at Heroic's next start.
pub fn open() -> bool {
    !processes().is_empty()
}

/// Whether a Heroic that runs was already running at `time`, so it may hold settings it read before then.
pub fn open_since_before(time: SystemTime) -> bool {
    processes()
        .into_iter()
        .any(|pid| crate::platform::process::started_at(pid).is_none_or(|started| started < time))
}

/// The settings file [`set_override`] last wrote, and when.
#[derive(serde::Serialize, serde::Deserialize)]
struct Written {
    config: PathBuf,
    modified: SystemTime,
}

const WRITTEN_FILE: &str = "heroic-override.json";

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Keeps under `root` that the launcher has just written `app`'s settings file.
pub fn note_written(root: &Path, app: &HeroicApp) -> crate::Result<()> {
    let Some((config, modified)) = app.config_path().and_then(|p| modified(&p).map(|m| (p, m))) else {
        return Ok(());
    };
    crate::write_json(&root.join(WRITTEN_FILE), &Written { config, modified })
}

/// When the launcher wrote `app`'s settings file, if nothing has written it since. Heroic writes a game's file when
/// it first reads it and at every change in it, so a file still as the launcher left it has not been read by a Heroic
/// that was not running yet, and may not have been read again by one that was.
pub fn unread_since(root: &Path, app: &HeroicApp) -> Option<SystemTime> {
    let written: Written = crate::read_json(&root.join(WRITTEN_FILE)).ok()?;
    let config = app.config_path()?;
    (written.config == config && modified(&config) == Some(written.modified)).then_some(written.modified)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("swofty-heroic-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&p).ok();
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn the_uri_is_the_query_style_with_encoded_args() {
        let app = HeroicApp {
            app_name: "03c9fe3b2869452ba8433ee7708a3e93".into(),
            dir: PathBuf::new(),
            config_root: None,
        };
        assert_eq!(
            app.launch_uri(&["-dx12".into(), "a b".into()]).unwrap(),
            "heroic://launch?appName=03c9fe3b2869452ba8433ee7708a3e93&runner=legendary&arg=-dx12&arg=a%20b"
        );
        let bad = HeroicApp {
            app_name: "x&y".into(),
            ..app
        };
        assert!(bad.launch_uri(&[]).is_none());
    }

    #[test]
    fn an_installed_game_is_found_by_its_exe_and_keeps_its_app_name() {
        let t = tmp("find");
        let game = t.join("Games/F1Manager2024");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("F1Manager24.exe"), b"MZ").unwrap();
        let heroic = t.join("heroic");
        std::fs::create_dir_all(heroic.join("GamesConfig")).unwrap();
        std::fs::create_dir_all(heroic.join("legendaryConfig/legendary")).unwrap();
        let file = heroic.join("legendaryConfig/legendary/installed.json");
        std::fs::write(
            &file,
            json!({
                "03c9": { "app_name": "03c9", "install_path": game, "executable": "F1Manager24.exe" },
                "other": { "app_name": "other", "install_path": t, "executable": "Other.exe" },
            })
            .to_string(),
        )
        .unwrap();
        let found = apps(std::slice::from_ref(&file), "F1Manager24.exe");
        assert_eq!(
            found,
            vec![HeroicApp {
                app_name: "03c9".into(),
                dir: game.clone(),
                config_root: Some(heroic.clone()),
            }]
        );
        assert_eq!(
            found[0].config_path().unwrap(),
            heroic.join("GamesConfig/03c9.json")
        );
        assert!(app_in(&[file], "F1Manager24.exe", &game).is_some());
        std::fs::remove_dir_all(&t).ok();
    }

    #[test]
    fn a_missing_exe_is_not_a_copy() {
        let t = tmp("noexe");
        let file = t.join("installed.json");
        std::fs::write(
            &file,
            json!({ "a": { "install_path": t, "executable": "F1Manager24.exe" } }).to_string(),
        )
        .unwrap();
        assert!(apps(&[file], "F1Manager24.exe").is_empty());
        std::fs::remove_dir_all(&t).ok();
    }

    fn set(doc: &Value, global: &Value) -> Option<(Value, String)> {
        with_override(doc, "app", global).unwrap()
    }

    #[test]
    fn the_override_is_added_merged_and_left_alone_when_set() {
        let (none, value) = set(&Value::Null, &Value::Null).unwrap();
        assert_eq!(value, "version=n,b");
        assert_eq!(
            none["app"]["enviromentOptions"],
            json!([{ "key": "WINEDLLOVERRIDES", "value": "version=n,b" }])
        );
        assert_eq!(none["version"], "v0");
        let other = json!({
            "app": {
                "wineVersion": { "name": "x" },
                "launcherArgs": "-skip",
                "enviromentOptions": [
                    { "key": "FOO", "value": "1" },
                    { "key": "WINEDLLOVERRIDES", "value": "\"dxgi=n\"" },
                ],
            },
            "version": "v0",
            "explicit": true,
        });
        let (merged, value) = set(&other, &Value::Null).unwrap();
        assert_eq!(value, "dxgi=n;version=n,b");
        assert_eq!(
            merged["app"]["enviromentOptions"],
            json!([
                { "key": "FOO", "value": "1" },
                { "key": "WINEDLLOVERRIDES", "value": "dxgi=n;version=n,b" },
            ])
        );
        let mut rest = merged.clone();
        rest["app"]["enviromentOptions"] = other["app"]["enviromentOptions"].clone();
        assert_eq!(rest, other, "every other setting stays");
        assert!(set(&merged, &Value::Null).is_none());
        for done in ["version=n", "dxgi=n;version=n,b", "\"Version.dll=b\""] {
            let doc =
                json!({ "app": { "enviromentOptions": [{ "key": "WINEDLLOVERRIDES", "value": done }] } });
            assert!(set(&doc, &Value::Null).is_none(), "{done}");
        }
    }

    #[test]
    fn only_the_exact_variable_name_counts_as_wine_reads_it() {
        let doc = json!({
            "app": { "enviromentOptions": [{ "key": "winedlloverrides", "value": "version=n,b" }] },
        });
        let (next, _) = set(&doc, &Value::Null).unwrap();
        assert_eq!(
            next["app"]["enviromentOptions"],
            json!([
                { "key": "winedlloverrides", "value": "version=n,b" },
                { "key": "WINEDLLOVERRIDES", "value": "version=n,b" },
            ])
        );
    }

    #[test]
    fn a_game_without_entries_of_its_own_keeps_heroics_default_entries() {
        let global = json!({ "defaultSettings": { "enviromentOptions": [
            { "key": "DXVK_ASYNC", "value": "1" },
            { "key": "WINEDLLOVERRIDES", "value": "dxgi=n" },
        ] } });
        let doc = json!({ "app": { "winePrefix": "/p" }, "version": "v0", "explicit": true });
        let (next, value) = set(&doc, &global).unwrap();
        assert_eq!(value, "dxgi=n;version=n,b");
        assert_eq!(
            next["app"]["enviromentOptions"],
            json!([
                { "key": "DXVK_ASYNC", "value": "1" },
                { "key": "WINEDLLOVERRIDES", "value": "dxgi=n;version=n,b" },
            ])
        );
        assert_eq!(next["app"]["winePrefix"], "/p");
        let global = json!({ "defaultSettings": { "enviromentOptions": [
            { "key": "WINEDLLOVERRIDES", "value": "version=n,b" },
        ] } });
        assert!(set(&doc, &global).is_none(), "Heroic's defaults already have it");
        let own = json!({ "app": { "enviromentOptions": [] } });
        let (next, _) = set(&own, &global).unwrap();
        assert_eq!(
            next["app"]["enviromentOptions"],
            json!([{ "key": "WINEDLLOVERRIDES", "value": "version=n,b" }]),
            "a list of the game's own, even empty, is what Heroic uses"
        );
    }

    #[test]
    fn settings_in_a_shape_heroic_never_writes_are_refused() {
        for doc in [
            json!([1]),
            json!({ "app": "x" }),
            json!({ "app": { "enviromentOptions": {} } }),
        ] {
            assert!(with_override(&doc, "app", &Value::Null).is_err(), "{doc}");
        }
    }

    fn heroic_app(t: &Path) -> HeroicApp {
        HeroicApp {
            app_name: "03c9".into(),
            dir: t.to_path_buf(),
            config_root: Some(t.to_path_buf()),
        }
    }

    #[test]
    fn set_override_writes_the_settings_file_once() {
        let t = tmp("set");
        let app = heroic_app(&t);
        assert!(!has_override(&app));
        assert_eq!(set_override(&app).unwrap().as_deref(), Some("version=n,b"));
        assert!(has_override(&app));
        let written = std::fs::read(app.config_path().unwrap()).unwrap();
        assert_eq!(set_override(&app).unwrap(), None);
        assert_eq!(std::fs::read(app.config_path().unwrap()).unwrap(), written);
        let names: Vec<_> = std::fs::read_dir(t.join("GamesConfig"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names, ["03c9.json"], "no temporary file stays");
        std::fs::remove_dir_all(&t).ok();
    }

    #[test]
    fn set_override_keeps_the_other_settings_and_heroics_defaults() {
        let t = tmp("keep");
        let app = heroic_app(&t);
        std::fs::write(
            t.join("config.json"),
            json!({ "defaultSettings": { "enviromentOptions": [{ "key": "FOO", "value": "1" }] } })
                .to_string(),
        )
        .unwrap();
        let before = json!({
            "03c9": { "winePrefix": "/home/p/Games/Heroic/Prefixes/F1M", "wineVersion": { "type": "proton" } },
            "version": "v0",
            "explicit": true,
        });
        let path = app.config_path().unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_vec_pretty(&before).unwrap()).unwrap();
        assert_eq!(set_override(&app).unwrap().as_deref(), Some("version=n,b"));
        let after: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut expected = before;
        expected["03c9"]["enviromentOptions"] = json!([
            { "key": "FOO", "value": "1" },
            { "key": "WINEDLLOVERRIDES", "value": "version=n,b" },
        ]);
        assert_eq!(after, expected);
        std::fs::remove_dir_all(&t).ok();
    }

    #[test]
    fn set_override_leaves_a_file_it_cannot_read_alone() {
        let t = tmp("torn");
        let app = heroic_app(&t);
        let path = app.config_path().unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{\"03c9\": {").unwrap();
        assert!(set_override(&app).is_err());
        assert!(!has_override(&app));
        assert_eq!(std::fs::read(&path).unwrap(), b"{\"03c9\": {");
        std::fs::remove_dir_all(&t).ok();
    }

    #[cfg(unix)]
    #[test]
    fn set_override_writes_through_a_linked_settings_file() {
        let t = tmp("link");
        let app = heroic_app(&t);
        let real = t.join("dotfiles/03c9.json");
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::write(&real, json!({ "03c9": { "launcherArgs": "-x" } }).to_string()).unwrap();
        let path = app.config_path().unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&real, &path).unwrap();
        assert!(set_override(&app).unwrap().is_some());
        assert!(std::fs::symlink_metadata(&path).unwrap().file_type().is_symlink());
        let after: Value = serde_json::from_slice(&std::fs::read(&real).unwrap()).unwrap();
        assert_eq!(after["03c9"]["launcherArgs"], "-x");
        assert_eq!(after["03c9"]["enviromentOptions"][0]["value"], "version=n,b");
        std::fs::remove_dir_all(&t).ok();
    }

    fn line(args: &[&str]) -> Vec<u8> {
        args.iter()
            .flat_map(|a| a.bytes().chain(std::iter::once(0)))
            .collect()
    }

    #[test]
    fn heroic_is_known_by_its_program_or_by_the_app_electron_runs() {
        for (comm, args) in [
            ("heroic", &["/opt/Heroic/heroic"][..]),
            ("heroic", &["/app/bin/heroic/heroic", "--ozone-platform=x11"]),
            ("heroic", &["/tmp/.mount_HeroicAb/heroic"]),
            (
                "electron",
                &[
                    "/usr/lib/electron43/electron",
                    "/usr/lib/heroic-games-launcher/app.asar",
                ],
            ),
            (
                "electron",
                &[
                    "/usr/lib/electron43/electron",
                    "--enable-features=X",
                    "/usr/lib/heroic/app.asar",
                ],
            ),
            (
                "electron",
                &[
                    "/nix/store/x-electron-43/libexec/electron/electron",
                    "/nix/store/y-heroic/share/heroic/resources/app.asar",
                ],
            ),
            (
                "electron43",
                &["electron43", "/usr/lib/heroic/app.asar", "heroic://launch"],
            ),
        ] {
            assert!(is_heroic(comm, &line(args)), "{args:?}");
        }
        for (comm, args) in [
            (
                "wine64-preloader",
                &[
                    "/home/p/.config/heroic/tools/proton/GE/files/bin/wine64",
                    "C:\\g\\F1Manager24.exe",
                ][..],
            ),
            (
                "F1Manager24.exe",
                &["Z:\\home\\p\\Games\\Heroic\\F1Manager24.exe"],
            ),
            (
                "legendary",
                &[
                    "/usr/lib/heroic-games-launcher/app.asar.unpacked/build/bin/x64/linux/legendary",
                    "launch",
                ],
            ),
            ("bash", &["bash", "/usr/bin/heroic-helper.sh"]),
            ("nvim", &["nvim", "/home/p/src/heroic/app.asar"]),
            (
                "electron",
                &[
                    "/usr/lib/electron43/electron",
                    "/usr/lib/code/out/cli.js",
                    "/home/p/heroic/app.asar",
                ],
            ),
            (
                "electron",
                &["/usr/lib/electron43/electron", "/usr/lib/other/app.asar"],
            ),
            ("electron", &["/usr/lib/electron43/electron"]),
        ] {
            assert!(!is_heroic(comm, &line(args)), "{args:?}");
        }
    }

    #[test]
    fn a_file_as_the_launcher_left_it_is_unread_until_something_writes_it() {
        let t = tmp("written");
        let app = heroic_app(&t);
        assert!(unread_since(&t, &app).is_none());
        set_override(&app).unwrap();
        note_written(&t, &app).unwrap();
        let at = unread_since(&t, &app).unwrap();
        std::fs::File::options()
            .write(true)
            .open(app.config_path().unwrap())
            .unwrap()
            .set_modified(at + std::time::Duration::from_secs(5))
            .unwrap();
        assert!(unread_since(&t, &app).is_none());
        std::fs::remove_dir_all(&t).ok();
    }
}
