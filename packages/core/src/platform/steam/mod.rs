pub mod client;
mod library;
pub mod licences;
pub mod options;
mod proton;
mod saves;
pub mod vdf;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use crate::install::Source;
use crate::platform::ensure::SteamClient;
use crate::platform::{ClientNote, ClientReady, ClientStart, LaunchPlatform};
use crate::{GAME_EXE, STEAM_APP_ID};
use vdf::Vdf;

pub(crate) use library::isolated_root;
pub use library::{
    copy_in, drive_roots, find_app, find_app_in, find_game, find_game_in, in_steam_library, libraries,
    registered_roots, root_of_game, root_of_game_in, steam_roots,
};
pub use proton::{
    ProtonPick, ProtonSearch, compat_tool, compat_tool_for, find_proton, find_proton_in, newest_proton,
    pick_proton, system_compat_dirs,
};
pub use saves::{
    SaveSearch, active_user, find_save_dir, save_dir, save_dir_with, search_save, search_save_in,
};

/// Steam, as a [`LaunchPlatform`].
pub struct Steam;

impl LaunchPlatform for Steam {
    fn name(&self) -> &'static str {
        "Steam"
    }

    fn source(&self) -> Source {
        Source::Steam
    }

    fn installed(&self, dir: &Path) -> bool {
        dir.join("EAJavelinInstaller_installscript.vdf").is_file() || in_steam_library(dir)
    }

    fn installs(&self) -> Vec<PathBuf> {
        find_game().map(|g| g.dir).into_iter().collect()
    }

    fn client_running(&self) -> bool {
        client::status().state != client::State::Stopped
    }

    fn move_hint(&self) -> &'static str {
        " in Steam (Properties > Installed Files > Move install folder)"
    }

    fn ensure_client(
        &self,
        start: ClientStart<'_>,
        note: &mut dyn FnMut(ClientNote),
    ) -> Result<ClientReady, String> {
        let mut detect = client::status;
        SteamClient::for_launch(start, &mut detect).ensure(start.allowed, note)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GameInstall {
    pub steam_root: PathBuf,
    pub library: PathBuf,
    pub dir: PathBuf,
    pub build_id: Option<u64>,
    pub compatdata: Option<PathBuf>,
}

impl GameInstall {
    pub fn exe(&self) -> PathBuf {
        self.dir.join(GAME_EXE)
    }

    pub fn prefix(&self) -> Option<PathBuf> {
        self.compatdata.as_ref().map(|c| c.join("pfx"))
    }
}

fn read_vdf(path: &Path) -> Option<Vdf> {
    vdf::parse(&std::fs::read_to_string(path).ok()?)
}

const VALIDATING: u64 = 0x2_0000;
// EAppState bits for a running update, uninstall or backup, and the stages of
// a download: Steam is writing the game's files.
const CHANGING: u64 = 0x100
    | 0x400
    | 0x800
    | 0x1000
    | 0x1_0000
    | 0x4_0000
    | 0x8_0000
    | 0x10_0000
    | 0x20_0000
    | 0x40_0000
    | 0x80_0000;

/// What Steam is doing to the game's files: "verifying" while it validates
/// them, "updating" while it changes them any other way, None when it leaves
/// them alone. Steam keeps the `StateFlags` of the app manifest as they were
/// while it verifies, so a running Steam's content log, which records every
/// state change, is read first.
pub fn busy(install: &GameInstall) -> Option<&'static str> {
    let running = client::status().state != client::State::Stopped;
    running
        .then(|| log_busy(&install.steam_root.join("logs/content_log.txt")))
        .flatten()
        .or_else(|| manifest_busy(install))
}

/// The game's last state in Steam's content log: busy while an update runs,
/// and verifying when the update is a check of the installed files.
fn log_busy(log: &Path) -> Option<&'static str> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(log).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(256 * 1024))).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let last = |what: &str| {
        let key = format!("AppID {STEAM_APP_ID} {what} : ");
        text.lines()
            .rev()
            .find_map(|l| l.split_once(key.as_str()).map(|(_, state)| state.to_owned()))
    };
    if !last("state changed")?.contains("Update Running") {
        return None;
    }
    Some(
        if last("App update changed").is_some_and(|u| u.contains("Verifying")) {
            "verifying"
        } else {
            "updating"
        },
    )
}

fn manifest_busy(install: &GameInstall) -> Option<&'static str> {
    let acf = read_vdf(
        &install
            .library
            .join("steamapps")
            .join(format!("appmanifest_{STEAM_APP_ID}.acf")),
    )?;
    let flags: u64 = acf.path(&["AppState", "StateFlags"])?.str()?.parse().ok()?;
    if flags & VALIDATING != 0 {
        Some("verifying")
    } else if flags & CHANGING != 0 {
        Some("updating")
    } else {
        None
    }
}

pub const STEAMVR_APP_ID: u32 = 250_820;

pub fn steamvr_installed(steam_root: &Path) -> bool {
    libraries(steam_root).iter().any(|lib| {
        lib.join(format!("steamapps/appmanifest_{STEAMVR_APP_ID}.acf"))
            .is_file()
    })
}

pub fn launch_options(steam_root: &Path) -> Vec<(String, String)> {
    app_launch_options(steam_root, STEAM_APP_ID)
}

/// Where a Steam user's launch options are: `userdata/<user>/config/localconfig.vdf`.
pub const LOCALCONFIG: &str = "config/localconfig.vdf";

/// The keys of an app's launch options in `localconfig.vdf`.
pub fn launch_options_path(app_id: &str) -> [&str; 7] {
    [
        "UserLocalConfigStore",
        "Software",
        "Valve",
        "Steam",
        "apps",
        app_id,
        "LaunchOptions",
    ]
}

/// Each Steam user of `steam_root` with a `localconfig.vdf`, and that file.
pub fn user_configs(steam_root: &Path) -> Vec<(String, PathBuf)> {
    let mut users: Vec<(String, PathBuf)> = std::fs::read_dir(steam_root.join("userdata"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|u| {
            (
                u.file_name().to_string_lossy().into_owned(),
                u.path().join(LOCALCONFIG),
            )
        })
        .filter(|(_, file)| file.is_file())
        .collect();
    users.sort();
    users
}

/// The launch options each Steam user of `steam_root` set for the app `app_id`; a user who set none is left out.
pub fn app_launch_options(steam_root: &Path, app_id: u32) -> Vec<(String, String)> {
    let app = app_id.to_string();
    user_configs(steam_root)
        .into_iter()
        .filter_map(|(user, file)| {
            let opts = read_vdf(&file)?
                .path(&launch_options_path(&app))?
                .str()?
                .to_owned();
            Some((user, opts))
        })
        .collect()
}

/// A Steam user's launch options for an app, as [`set_launch_options`] found and left them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchOptionsChange {
    pub user: String,
    pub file: PathBuf,
    pub before: String,
    pub after: String,
    /// The copy of the file from before the launcher first changed it, when this change wrote the file.
    pub backup: Option<PathBuf>,
}

/// The copy of a `localconfig.vdf` from before the launcher first changed it, beside it; later changes keep it.
pub const LOCALCONFIG_BACKUP: &str = "localconfig.vdf.swofty-backup";

/// A Steam user's `localconfig.vdf` with an app's launch options changed, not written yet.
struct Edit {
    change: LaunchOptionsChange,
    edited: Option<String>,
}

/// What [`set_launch_options`] makes of every Steam user's file, without writing any: an error, naming the file,
/// when a file can't be read or doesn't read as a Steam config file, when `change` refuses a user's options, or
/// when the changed file wouldn't read back with the new options.
fn edits(
    steam_root: &Path,
    app_id: u32,
    change: &dyn Fn(&str) -> crate::Result<String>,
) -> crate::Result<Vec<Edit>> {
    let app = app_id.to_string();
    let path = launch_options_path(&app);
    let broken = |file: &Path| {
        crate::Error::Other(format!(
            "{} doesn't read as a Steam config file; set the launch options in Steam instead",
            file.display()
        ))
    };
    user_configs(steam_root)
        .into_iter()
        .map(|(user, file)| {
            let src = std::fs::read_to_string(&file).map_err(crate::io_err(&file))?;
            let read = |text: &str| {
                vdf::parse(text).map(|v| v.path(&path).and_then(Vdf::str).unwrap_or_default().to_owned())
            };
            let before = read(&src).ok_or_else(|| broken(&file))?;
            let after = change(&before)?;
            let edited = vdf::set_str(&src, &path, &after).ok_or_else(|| broken(&file))?;
            if read(&edited).as_deref() != Some(after.as_str()) {
                return Err(broken(&file));
            }
            Ok(Edit {
                edited: (after != before).then_some(edited),
                change: LaunchOptionsChange {
                    user,
                    file,
                    before,
                    after,
                    backup: None,
                },
            })
        })
        .collect()
}

/// Every Steam user's launch options for the app `app_id` as [`set_launch_options`] would leave them, with nothing
/// written: the check to make before closing Steam for the change.
pub fn plan_launch_options(
    steam_root: &Path,
    app_id: u32,
    change: impl Fn(&str) -> crate::Result<String>,
) -> crate::Result<Vec<LaunchOptionsChange>> {
    edits(steam_root, app_id, &change).map(|e| e.into_iter().map(|e| e.change).collect())
}

/// Sets the launch options of the app `app_id` for every Steam user of `steam_root` to what `change` makes of
/// the current ones (empty when there are none). Every file is read and changed in memory first, so a file that
/// can't be changed leaves them all as they were. Only the options' own bytes change, and the file from before
/// the launcher first changed it is kept in [`LOCALCONFIG_BACKUP`]. Steam keeps these files in memory and writes
/// them back when it exits, so this runs while Steam is closed.
pub fn set_launch_options(
    steam_root: &Path,
    app_id: u32,
    change: impl Fn(&str) -> crate::Result<String>,
) -> crate::Result<Vec<LaunchOptionsChange>> {
    let mut out = Vec::new();
    for Edit { mut change, edited } in edits(steam_root, app_id, &change)? {
        if let Some(edited) = edited {
            let file = &change.file;
            let backup = file.with_file_name(LOCALCONFIG_BACKUP);
            if !backup.exists() {
                std::fs::copy(file, &backup).map_err(crate::io_err(&backup))?;
            }
            let part = file.with_file_name("localconfig.vdf.swofty-part");
            std::fs::write(&part, &edited).map_err(crate::io_err(&part))?;
            std::fs::rename(&part, file).map_err(crate::io_err(file))?;
            change.backup = Some(backup);
        }
        out.push(change);
    }
    Ok(out)
}

pub fn wrapper_installed(launch_options: &str) -> bool {
    launch_options.contains("swofty")
        && launch_options.contains("run")
        && launch_options.contains("%command%")
}
