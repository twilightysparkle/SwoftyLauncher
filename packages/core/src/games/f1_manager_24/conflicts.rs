//! The standalone online mod that makes Swofty Std native's core turn every capability off, track and career crash
//! protection included. The core looks for it by the same rules ([`find`]); the launcher says so before Play and can
//! move it aside into the data folder's backups.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::play::INNER_EXE;
use crate::{Result, io_err};

pub const MOD_NAME: &str = "F1M24OnlineNative";
/// Where the data folder keeps what was moved aside.
pub const ASIDE: &str = "games/f1_manager_24/mod-backups";
const UE4SS_FOLDERS: [&str; 2] = ["ue4ss/Mods", "Mods"];
const UI_MODULES: &[u8] = b"project/mods/Multiplayer/";
const PAK_TAIL: u64 = 8 << 20;
/// The dlls next to the game's exe that load UE4SS: `dwmapi.dll` in its current releases, `xinput1_3.dll` in older ones.
pub const UE4SS_PROXIES: [&str; 2] = ["dwmapi.dll", "xinput1_3.dll"];
/// The mods UE4SS ships and turns on by itself. None of them changes a car.
const UE4SS_OWN: [&str; 10] = [
    "ActorDumperMod",
    "BPML_GenericFunctions",
    "BPModLoaderMod",
    "CheatManagerEnablerMod",
    "ConsoleCommandsMod",
    "ConsoleEnablerMod",
    "jsbLuaProfilerMod",
    "Keybinds",
    "LineTraceMod",
    "SplitScreenMod",
];
/// UE4SS mods players found hiding the wheels of the season cars; the warning names them first.
const UE4SS_CAR_MODS: [&str; 1] = ["2021tyres"];

/// An installed mod the core refuses to run next to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub name: String,
    pub path: PathBuf,
    pub folder: bool,
}

impl Conflict {
    /// What it is, for the line: its folder or pak.
    pub fn what(&self) -> String {
        format!("{} ({})", self.name, self.path.display())
    }
}

/// The line Play, the page and the summary show for `found`, which names each folder or pak.
pub fn line(found: &[Conflict]) -> String {
    format!(
        "{} installed: SWOFTY crash protection and custom tracks are OFF while it is installed, so the game can crash \
         at start with a career that races a track it has no data for. Move it aside to turn them back on",
        found.iter().map(Conflict::what).collect::<Vec<_>>().join(" and ")
    )
}

fn is_ours_or_stock(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("global.")
        || (n.starts_with("pakchunk") && n.contains("-windows."))
        || n.starts_with("zzzz_swofty_")
}

fn pak_has_ui_modules(pak: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(pak) else {
        return false;
    };
    let Ok(size) = f.metadata().map(|m| m.len()) else {
        return false;
    };
    let take = size.min(PAK_TAIL);
    let mut tail = Vec::new();
    f.seek(SeekFrom::Start(size - take)).is_ok()
        && f.take(take).read_to_end(&mut tail).is_ok()
        && tail.windows(UI_MODULES.len()).any(|w| w == UI_MODULES)
}

/// Every conflict the core would find in the copy in `game_dir`: the mod's UE4SS folder next to the exe, and each pak of
/// the game's `Content/Paks` (also `~mods` and `LogicMods`) that holds its UI modules, such as the community
/// multiplayer mod's pak.
pub fn find(game_dir: &Path) -> Vec<Conflict> {
    let mut out = Vec::new();
    let exe = game_dir.join(INNER_EXE);
    let Some(exe_dir) = exe.parent() else {
        return out;
    };
    for mods in UE4SS_FOLDERS {
        let dir = exe_dir.join(mods).join(MOD_NAME);
        if dir.is_dir() {
            out.push(Conflict {
                name: MOD_NAME.to_owned(),
                path: dir,
                folder: true,
            });
        }
    }
    let Some(paks) = exe_dir
        .parent()
        .and_then(Path::parent)
        .map(|p| p.join("Content").join("Paks"))
    else {
        return out;
    };
    for dir in [paks.clone(), paks.join("~mods"), paks.join("LogicMods")] {
        let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pak"))
                    && !p
                        .file_name()
                        .is_some_and(|n| is_ours_or_stock(&n.to_string_lossy()))
            })
            .collect();
        found.sort();
        for pak in found.into_iter().filter(|p| pak_has_ui_modules(p)) {
            out.push(Conflict {
                name: pak
                    .file_name()
                    .map_or_else(|| MOD_NAME.to_owned(), |n| n.to_string_lossy().into_owned()),
                path: pak,
                folder: false,
            });
        }
    }
    out
}

/// UE4SS in a copy of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ue4ss {
    /// Its folder: `ue4ss/` next to the exe, or the exe's own folder in its old layout.
    pub dir: PathBuf,
    /// The dll next to the exe that loads it; none when nothing does.
    pub loader: Option<&'static str>,
    /// Whether it has a `Mods/mods.txt`.
    pub listed: bool,
    /// The mods on: `Name : 1` in `mods.txt`, or a mod folder with an `enabled.txt`.
    pub on: Vec<String>,
    /// Those of `on` that `mods.txt` doesn't turn on: their folder's `enabled.txt` does.
    pub by_folder: Vec<String>,
    /// The mods `mods.txt` turns off.
    pub off: Vec<String>,
}

impl Ue4ss {
    /// The mods on that aren't UE4SS's own, those known to change cars first.
    pub fn players_mods(&self) -> Vec<String> {
        let own = |m: &String| UE4SS_OWN.iter().any(|o| o.eq_ignore_ascii_case(m));
        let car = |m: &String| UE4SS_CAR_MODS.iter().any(|c| c.eq_ignore_ascii_case(m));
        let mut out: Vec<String> = self.on.iter().filter(|m| !own(m) && car(m)).cloned().collect();
        out.extend(self.on.iter().filter(|m| !own(m) && !car(m)).cloned());
        out
    }
}

/// UE4SS in the copy in `game_dir`, read from its folder next to the exe; none when it isn't installed.
pub fn ue4ss(game_dir: &Path) -> Option<Ue4ss> {
    let exe = game_dir.join(INNER_EXE);
    let exe_dir = exe.parent()?;
    let nested = exe_dir.join("ue4ss");
    let dir = if nested.join("UE4SS.dll").is_file() || nested.join("Mods").is_dir() {
        nested
    } else if exe_dir.join("UE4SS.dll").is_file() {
        exe_dir.to_path_buf()
    } else {
        return None;
    };
    let loader = UE4SS_PROXIES.iter().copied().find(|d| exe_dir.join(d).is_file());
    let mods = dir.join("Mods");
    let text = std::fs::read_to_string(mods.join("mods.txt")).ok();
    let (mut on, off) = text.as_deref().map(ue4ss_mods).unwrap_or_default();
    let mut flagged: Vec<String> = std::fs::read_dir(&mods)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("enabled.txt").is_file())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter(|name| !on.iter().any(|m| m.eq_ignore_ascii_case(name)))
        .collect();
    flagged.sort();
    on.extend(flagged.iter().cloned());
    Some(Ue4ss {
        dir,
        loader,
        listed: text.is_some(),
        on,
        by_folder: flagged,
        off,
    })
}

/// The mods UE4SS's `mods.txt` turns on (`Name : 1`) and off, skipping its `;` comments.
pub fn ue4ss_mods(text: &str) -> (Vec<String>, Vec<String>) {
    let (mut on, mut off) = (Vec::new(), Vec::new());
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        let Some((name, flag)) = line.split_once(':') else {
            continue;
        };
        match flag.trim() == "1" {
            true => on.push(name.trim().to_owned()),
            false => off.push(name.trim().to_owned()),
        }
    }
    (on, off)
}

/// The warning Play and the page show when a dll loads UE4SS and an addon on asks for `career.looks`: whichever of UE4SS
/// and the native core gets the game's engine tick first keeps it, so the season's cars load only some of the time. None
/// otherwise.
pub fn ue4ss_line(root: &Path, game_dir: &Path) -> Option<String> {
    let found = ue4ss(game_dir)?;
    let loader = found.loader?;
    let store = super::addons::Store::new(root);
    let looks = store.on().iter().any(|a| {
        a.manifest
            .native
            .iter()
            .any(|n| n == super::build::records::CAREER_LOOKS)
    });
    if !looks {
        return None;
    }
    let last = super::play::session_since(&store, game_dir, 0)
        .is_some_and(|session| super::native::ue4ss_kept_looks_off(&session));
    let does = match last {
        true => "did stop season liveries and cars from loading last time",
        false => "can stop season liveries and cars from loading",
    };
    let mut line = format!(
        "UE4SS is installed and {does}. To fix it, close the game and move {loader} out of {}. UE4SS mods don't run \
         while it is out.",
        super::native::win64_dir(game_dir).display()
    );
    let mods = found.players_mods();
    if !mods.is_empty() && wheels_on(root) {
        line.push_str(&format!(
            " That includes {}, which can hide the wheels of the season cars.",
            mods.join(", ")
        ));
    }
    Some(line)
}

/// Whether an addon on has a `car.wheels` record in its `registry/` files.
fn wheels_on(root: &Path) -> bool {
    let store = super::addons::Store::new(root);
    store.enabled().iter().any(|id| {
        let dir = store.addons_dir().join(id).join(super::build::records::DIR);
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .any(|p| {
                crate::read_json::<Value>(&p).is_ok_and(|doc| {
                    doc.get("records").and_then(Value::as_array).is_some_and(|list| {
                        list.iter().any(|r| {
                            r.get("registry").and_then(Value::as_str) == Some(super::build::wheels::REGISTRY)
                        })
                    })
                })
            })
    })
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to).map_err(io_err(to))?;
    for e in std::fs::read_dir(from).map_err(io_err(from))?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_tree(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst).map_err(io_err(&dst))?;
        }
    }
    Ok(())
}

/// Moves the conflicting mod into the data folder `root`'s backups, to `<time>/<name>`, with a note of where it came
/// from so [`put_back`] can return it. The copy is made whole before the original goes. Gives the backup's path.
pub fn move_aside(root: &Path, conflict: &Conflict) -> Result<PathBuf> {
    let stamp = crate::games::f1_25::saves::backup::stamp(crate::time::now_secs());
    let mut dir = root.join(ASIDE).join(&stamp);
    let mut n = 1;
    while dir.exists() {
        n += 1;
        dir = root.join(ASIDE).join(format!("{stamp}-{n}"));
    }
    let name = conflict
        .path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    let to = dir.join(&name);
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    if conflict.folder {
        copy_tree(&conflict.path, &to)?;
        std::fs::remove_dir_all(&conflict.path).map_err(io_err(&conflict.path))?;
    } else {
        std::fs::copy(&conflict.path, &to).map_err(io_err(&to))?;
        std::fs::remove_file(&conflict.path).map_err(io_err(&conflict.path))?;
    }
    let from = dir.join("from.txt");
    std::fs::write(&from, conflict.path.to_string_lossy().as_bytes()).map_err(io_err(&from))?;
    Ok(to)
}

/// The mods moved aside that can still be put back, newest first: where each is now and where it came from.
pub fn asides(root: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root.join(ASIDE))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("from.txt").is_file())
        .collect();
    dirs.sort();
    dirs.reverse();
    dirs.into_iter()
        .filter_map(|d| {
            let from = PathBuf::from(std::fs::read_to_string(d.join("from.txt")).ok()?);
            let kept = d.join(from.file_name()?);
            kept.exists().then_some((kept, from))
        })
        .collect()
}

/// Puts a mod moved aside back where it came from, unless something is there now.
pub fn put_back(kept: &Path, from: &Path) -> Result<()> {
    if from.exists() {
        return Err(crate::Error::Other(format!(
            "{} is there already; nothing is overwritten",
            from.display()
        )));
    }
    if let Some(parent) = from.parent() {
        std::fs::create_dir_all(parent).map_err(io_err(parent))?;
    }
    if kept.is_dir() {
        copy_tree(kept, from)?;
        std::fs::remove_dir_all(kept).map_err(io_err(kept))?;
    } else {
        std::fs::copy(kept, from).map_err(io_err(from))?;
        std::fs::remove_file(kept).map_err(io_err(kept))?;
    }
    if let Some(dir) = kept.parent() {
        std::fs::remove_file(dir.join("from.txt")).ok();
        std::fs::remove_dir(dir).ok();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("swofty-f1m-conflicts-{tag}-{}-{n}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn game(dir: &Path) -> PathBuf {
        let game = dir.join("game");
        std::fs::create_dir_all(game.join(INNER_EXE).parent().unwrap()).unwrap();
        std::fs::create_dir_all(game.join("F1Manager24/Content/Paks")).unwrap();
        game
    }

    fn ue4ss_with(game: &Path, mods: &str) {
        let win64 = game.join(INNER_EXE).parent().unwrap().to_path_buf();
        std::fs::write(win64.join("dwmapi.dll"), b"MZ").unwrap();
        std::fs::create_dir_all(win64.join("ue4ss/Mods")).unwrap();
        std::fs::write(win64.join("ue4ss/UE4SS.dll"), b"MZ").unwrap();
        std::fs::write(win64.join("ue4ss/Mods/mods.txt"), mods).unwrap();
    }

    fn season_with_wheels(root: &Path, on: bool) {
        season(root, &["career.looks"], true, on);
    }

    fn season(root: &Path, native: &[&str], wheels: bool, on: bool) {
        let addon = root.join("games/f1_manager_24/addons/swofty.f1m-seasons-2018");
        std::fs::create_dir_all(addon.join("registry")).unwrap();
        std::fs::write(
            addon.join(crate::manifest::MANIFEST_FILE),
            serde_json::json!({
                "id": "swofty.f1m-seasons-2018",
                "name": "SWOFTY 2018",
                "version": "1.0.2",
                "compat": { "game": "f1_manager_24" },
                "native": native,
            })
            .to_string(),
        )
        .unwrap();
        let registry = match wheels {
            true => "car.wheels",
            false => "car.data",
        };
        std::fs::write(
            addon.join("registry/car-wheels.json"),
            format!(r#"{{"records":[{{"registry":"{registry}","key":"2018","data":{{}}}}]}}"#),
        )
        .unwrap();
        let enabled = match on {
            true => r#"{"enabled":["swofty.f1m-seasons-2018"]}"#,
            false => r#"{"enabled":[]}"#,
        };
        std::fs::write(root.join("games/f1_manager_24/enabled.json"), enabled).unwrap();
    }

    #[test]
    fn mods_txt_lists_the_mods_on_and_off_without_comments() {
        let (on, off) = ue4ss_mods(
            "; Built-in keybinds, do not move up!\nCheatManagerEnablerMod : 1\nConsoleCommandsMod : 1\n\
             BPModLoaderMod : 0\n\n  F1MCarTweaks :1\nnot a mod line\n",
        );
        assert_eq!(
            on,
            ["CheatManagerEnablerMod", "ConsoleCommandsMod", "F1MCarTweaks"]
        );
        assert_eq!(off, ["BPModLoaderMod"]);
    }

    #[test]
    fn bare_ue4ss_next_to_a_season_without_wheels_warns_with_the_loader_and_its_folder() {
        let dir = temp("b");
        let game = game(&dir);
        let root = dir.join("data");
        season(&root, &["career.looks"], false, true);
        ue4ss_with(&game, "Keybinds : 1\n2021tyres : 1\n");
        let line = ue4ss_line(&root, &game).unwrap();
        assert_eq!(
            line,
            format!(
                "UE4SS is installed and can stop season liveries and cars from loading. To fix it, close the game \
                 and move dwmapi.dll out of {}. UE4SS mods don't run while it is out.",
                crate::games::f1_manager_24::native::win64_dir(&game).display()
            )
        );
    }

    #[test]
    fn a_season_with_wheels_and_mods_of_the_players_own_gets_one_line_naming_them() {
        let dir = temp("w");
        let game = game(&dir);
        let root = dir.join("data");
        season_with_wheels(&root, true);
        ue4ss_with(&game, "BPModLoaderMod : 1\n2021Q2 : 1\n2021tyres : 1\nOld : 0\n");
        let line = ue4ss_line(&root, &game).unwrap();
        assert_eq!(line.matches("UE4SS is installed").count(), 1, "{line}");
        assert!(
            line.ends_with(" That includes 2021tyres, 2021Q2, which can hide the wheels of the season cars."),
            "{line}"
        );
    }

    #[test]
    fn ue4ss_says_nothing_with_no_loader_or_no_addon_on_that_needs_the_looks() {
        let dir = temp("q");
        let game = game(&dir);
        let root = dir.join("data");
        ue4ss_with(&game, "2021tyres : 1\n");
        assert_eq!(ue4ss_line(&root, &game), None);
        season_with_wheels(&root, false);
        assert_eq!(ue4ss_line(&root, &game), None);
        season(&root, &["race.rules"], true, true);
        assert_eq!(ue4ss_line(&root, &game), None);
        season_with_wheels(&root, true);
        assert!(ue4ss_line(&root, &game).is_some());
        std::fs::remove_file(game.join(INNER_EXE).parent().unwrap().join("dwmapi.dll")).unwrap();
        assert_eq!(ue4ss_line(&root, &game), None);
    }

    #[test]
    fn the_line_says_it_did_when_the_last_session_refused_the_looks_for_ue4ss() {
        let dir = temp("l");
        let game = game(&dir);
        let root = dir.join("data");
        season_with_wheels(&root, true);
        ue4ss_with(&game, "");
        let sessions = crate::games::f1_manager_24::addons::Store::new(&root).sessions_dir();
        let session = |name: &str, started: i64, log: &str| {
            let at = sessions.join(name);
            std::fs::create_dir_all(&at).unwrap();
            let record = serde_json::json!({
                "launcher": "1", "game_dir": game, "started": started, "addons": [], "applied": [],
            });
            std::fs::write(
                at.join(crate::games::f1_manager_24::play::SESSION_FILE),
                record.to_string(),
            )
            .unwrap();
            std::fs::write(at.join("native.log"), log).unwrap();
        };
        session(
            "20260101-000000",
            1,
            "1 capability career.looks: unavailable: conflicting mod UE4SS (dwmapi.dll in Win64)\n",
        );
        let line = ue4ss_line(&root, &game).unwrap();
        assert!(line.contains("did stop season liveries"), "{line}");
        session("20260102-000000", 2, "1 capability career.looks: ok\n");
        let line = ue4ss_line(&root, &game).unwrap();
        assert!(line.contains("can stop season liveries"), "{line}");
    }

    #[test]
    fn a_mod_folder_with_enabled_txt_counts_as_on() {
        let dir = temp("e");
        let game = game(&dir);
        ue4ss_with(&game, "");
        let mods = game.join(INNER_EXE).parent().unwrap().join("ue4ss/Mods/CarSwap");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("enabled.txt"), b"").unwrap();
        let found = ue4ss(&game).unwrap();
        assert_eq!(found.loader, Some("dwmapi.dll"));
        assert!(found.listed);
        assert_eq!(found.on, ["CarSwap"]);
        assert_eq!(found.by_folder, ["CarSwap"]);
    }

    #[test]
    fn a_clean_copy_has_no_conflict() {
        let dir = temp("t");
        let game = game(&dir);
        std::fs::write(game.join("F1Manager24/Content/Paks/pakchunk0-Windows.pak"), b"x").unwrap();
        assert!(find(&game).is_empty());
    }

    #[test]
    fn the_ue4ss_folder_and_a_pak_with_the_ui_modules_are_conflicts() {
        let dir = temp("t");
        let game = game(&dir);
        let pak = game.join("F1Manager24/Content/Paks/f1mp_P.pak");
        std::fs::write(&pak, b"..project/mods/Multiplayer/main.js..").unwrap();
        let found = find(&game);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].path.clone(), found[0].folder), (pak.clone(), false));
        let mods = game.join("F1Manager24/Binaries/Win64/ue4ss/Mods").join(MOD_NAME);
        std::fs::create_dir_all(&mods).unwrap();
        let found = find(&game);
        assert_eq!(found.len(), 2, "the folder and the pak, each named");
        assert_eq!((found[0].path.clone(), found[0].folder), (mods, true));
        let text = line(&found);
        assert!(
            text.contains(MOD_NAME) && text.contains("f1mp_P.pak") && text.contains("custom tracks are OFF")
        );
    }

    #[test]
    fn moving_it_aside_keeps_a_whole_copy_and_put_back_returns_it_and_never_overwrites() {
        let dir = temp("t");
        let game = game(&dir);
        let mods = game.join("F1Manager24/Binaries/Win64/ue4ss/Mods").join(MOD_NAME);
        std::fs::create_dir_all(mods.join("scripts")).unwrap();
        std::fs::write(mods.join("scripts/main.lua"), b"lua").unwrap();
        let root = dir.join("data");
        let kept = move_aside(&root, &find(&game)[0]).unwrap();
        assert!(!mods.exists());
        assert_eq!(std::fs::read(kept.join("scripts/main.lua")).unwrap(), b"lua");
        assert!(find(&game).is_empty());
        let listed = asides(&root);
        assert_eq!(listed, vec![(kept.clone(), mods.clone())]);
        std::fs::create_dir_all(&mods).unwrap();
        assert!(put_back(&kept, &mods).is_err());
        std::fs::remove_dir_all(&mods).unwrap();
        put_back(&kept, &mods).unwrap();
        assert_eq!(std::fs::read(mods.join("scripts/main.lua")).unwrap(), b"lua");
        assert!(asides(&root).is_empty());
    }
}
