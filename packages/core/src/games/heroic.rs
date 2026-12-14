//! Epic copies installed through Heroic Games Launcher (Legendary) on Linux: finding them, the URI that starts one
//! and the per-game environment override that has Wine load the native loader.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::game_folder::copies::same_dir;

pub const FLATPAK_ID: &str = "com.heroicgameslauncher.hgl";
pub const ENV_KEY: &str = "WINEDLLOVERRIDES";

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

/// The environment entries of a Heroic settings document for `app`, as `(key, value)`.
fn entries<'a>(doc: &'a Value, app: &str) -> Vec<(&'a str, &'a str)> {
    doc.get(app)
        .and_then(|a| a.get("enviromentOptions"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| Some((e.get("key")?.as_str()?, e.get("value")?.as_str()?)))
        .collect()
}

/// `doc`, a Heroic settings document for `app` (null when the game has none), with the `WINEDLLOVERRIDES`
/// environment entry having Wine load the game folder's `version.dll` first, as [`crate::session::with_version_override`]
/// makes it; `None` when it already does.
pub fn with_override(doc: &Value, app: &str) -> Option<Value> {
    let current = entries(doc, app)
        .into_iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(ENV_KEY))
        .map(|(_, v)| v.trim_matches('"').to_owned());
    let value = crate::session::with_version_override(current.as_deref())?;
    let mut doc = match doc {
        Value::Object(_) => doc.clone(),
        _ => json!({ "version": "v0", "explicit": false }),
    };
    let settings = doc
        .as_object_mut()?
        .entry(app.to_owned())
        .or_insert_with(|| json!({}));
    let list = settings
        .as_object_mut()?
        .entry("enviromentOptions")
        .or_insert_with(|| json!([]))
        .as_array_mut()?;
    match list.iter_mut().find(|e| {
        e.get("key")
            .and_then(Value::as_str)
            .is_some_and(|k| k.eq_ignore_ascii_case(ENV_KEY))
    }) {
        Some(e) => e["value"] = Value::String(value),
        None => list.push(json!({ "key": ENV_KEY, "value": value })),
    }
    Some(doc)
}

/// Whether the game's Heroic settings already have Wine load the native loader.
pub fn has_override(app: &HeroicApp) -> bool {
    let doc = read(app).unwrap_or(Value::Null);
    with_override(&doc, &app.app_name).is_none()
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

/// Sets the override in the game's Heroic settings file, written whole beside the old one so a cut write leaves
/// the old file; gives whether it changed anything.
pub fn set_override(app: &HeroicApp) -> crate::Result<bool> {
    let Some(path) = app.config_path() else {
        return Err(crate::Error::Other(
            "this copy isn't managed by Heroic, so there are no Heroic settings to change".into(),
        ));
    };
    let doc = read(app).unwrap_or(Value::Null);
    let Some(next) = with_override(&doc, &app.app_name) else {
        return Ok(false);
    };
    let text = serde_json::to_vec_pretty(&next).map_err(|e| crate::Error::Other(e.to_string()))?;
    let tmp = path.with_extension("json.swofty");
    std::fs::write(&tmp, text).map_err(crate::io_err(&tmp))?;
    std::fs::rename(&tmp, &path).map_err(crate::io_err(&path))?;
    Ok(true)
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

    #[test]
    fn the_override_is_added_merged_and_left_alone_when_set() {
        let none = with_override(&Value::Null, "app").unwrap();
        assert_eq!(
            none["app"]["enviromentOptions"],
            json!([{ "key": "WINEDLLOVERRIDES", "value": "version=n,b" }])
        );
        assert_eq!(none["version"], "v0");
        let other = json!({ "app": { "wineVersion": {"name": "x"}, "enviromentOptions": [
            { "key": "FOO", "value": "1" },
            { "key": "winedlloverrides", "value": "\"dxgi=n\"" },
        ] }, "version": "v0", "explicit": true });
        let merged = with_override(&other, "app").unwrap();
        assert_eq!(
            merged["app"]["enviromentOptions"][1]["value"],
            "dxgi=n;version=n,b"
        );
        assert_eq!(merged["app"]["enviromentOptions"][0]["value"], "1");
        assert_eq!(merged["app"]["wineVersion"]["name"], "x");
        assert_eq!(merged["explicit"], true);
        assert!(with_override(&merged, "app").is_none());
    }

    #[test]
    fn set_override_writes_the_settings_file_once() {
        let t = tmp("set");
        std::fs::create_dir_all(t.join("GamesConfig")).unwrap();
        let app = HeroicApp {
            app_name: "03c9".into(),
            dir: t.clone(),
            config_root: Some(t.clone()),
        };
        assert!(!has_override(&app));
        assert!(set_override(&app).unwrap());
        assert!(has_override(&app));
        assert!(!set_override(&app).unwrap());
        std::fs::remove_dir_all(&t).ok();
    }
}
