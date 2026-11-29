//! The Proton that runs the Windows build of Overcooked 2 on Linux: the one Steam is set to run the game with, its
//! Wine prefix and the Steam install it talks to, as Steam would start it.

use std::path::{Path, PathBuf};

use crate::platform::steam;
use crate::{Error, Result, io_err};

/// Picks the Proton folder (the one holding `proton`) over what Steam is set to.
pub const ENV: &str = "SWOFTY_OC2_PROTON";
pub const APP_ID: u32 = 728_880;
/// The prefix of a copy outside a Steam library, in the game's folder of the launcher's data.
pub const OWN_PREFIX: &str = "proton";
/// The Steam Linux Runtime Proton 8 and later run in (Steam's tool 1628350).
const RUNTIME: &str = "SteamLinuxRuntime_sniper";
/// The runtime's command Steam starts a Proton game through.
pub const RUNTIME_ENTRY: &str = "_v2-entry-point";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proton {
    /// The folder holding the `proton` script.
    pub dir: PathBuf,
    /// `STEAM_COMPAT_DATA_PATH`: the folder whose `pfx` is the Wine prefix.
    pub compat_data: PathBuf,
    /// `STEAM_COMPAT_CLIENT_INSTALL_PATH`: the Steam install the game's Steam API reaches.
    pub steam_root: PathBuf,
    /// The Steam Linux Runtime Steam runs this Proton in, when Steam has it: the game runs inside it too, as from
    /// Steam (without it the Windows build hangs on its intro video).
    pub runtime: Option<PathBuf>,
    /// The `steamapps` of the library the copy is in.
    pub library: Option<PathBuf>,
}

impl Proton {
    pub fn script(&self) -> PathBuf {
        self.dir.join("proton")
    }

    /// The environment Steam gives Proton for the copy in `game_dir`.
    pub fn env(&self, game_dir: &Path) -> Vec<(String, String)> {
        let tools = std::iter::once(self.dir.display().to_string())
            .chain(self.runtime.iter().map(|r| r.display().to_string()))
            .collect::<Vec<_>>()
            .join(":");
        let mut env = vec![
            (
                "STEAM_COMPAT_DATA_PATH".to_owned(),
                self.compat_data.display().to_string(),
            ),
            (
                "STEAM_COMPAT_CLIENT_INSTALL_PATH".to_owned(),
                self.steam_root.display().to_string(),
            ),
            (
                "STEAM_COMPAT_INSTALL_PATH".to_owned(),
                game_dir.display().to_string(),
            ),
            ("STEAM_COMPAT_APP_ID".to_owned(), APP_ID.to_string()),
            ("STEAM_COMPAT_TOOL_PATHS".to_owned(), tools),
        ];
        if let Some(library) = &self.library {
            env.push((
                "STEAM_COMPAT_LIBRARY_PATHS".to_owned(),
                library.display().to_string(),
            ));
        }
        env
    }
}

/// The Proton for the copy in `game_dir`, with the launcher's data folder `root`.
pub fn find(game_dir: &Path, root: &Path) -> Result<Proton> {
    find_in(
        game_dir,
        root,
        &steam::steam_roots(),
        std::env::var_os(ENV).map(PathBuf::from),
    )
}

/// [`find`] over the Steam installs `roots`; `picked` is a Proton folder named by [`ENV`]. The copy's own Steam
/// install comes first, else the first one. The prefix is Steam's for the game when the copy is in a Steam
/// library, else the launcher's own, so a folder copy never shares a prefix Steam made for something else.
pub fn find_in(game_dir: &Path, root: &Path, roots: &[PathBuf], picked: Option<PathBuf>) -> Result<Proton> {
    let owner = steam::root_of_game_in(game_dir, roots);
    let steam_root = owner.clone().or_else(|| roots.first().cloned()).ok_or_else(|| {
        Error::Other(
            "Steam is not installed: the Windows build of Overcooked 2 runs under Steam's Proton on Linux"
                .into(),
        )
    })?;
    let library = owner
        .is_some()
        .then(|| game_dir.parent().and_then(Path::parent).map(Path::to_path_buf))
        .flatten();
    let dir = match picked.filter(|p| !p.as_os_str().is_empty()) {
        Some(dir) if dir.join("proton").is_file() => dir,
        Some(dir) => {
            return Err(Error::Other(format!(
                "{ENV} is {}, which has no proton script",
                dir.display()
            )));
        }
        None => pick(&steam_root, library.as_deref().and_then(Path::parent))?,
    };
    let compat_data = match &library {
        Some(steamapps) => steamapps.join("compatdata").join(APP_ID.to_string()),
        None => super::addons::Store::new(root).dir.join(OWN_PREFIX),
    };
    let runtime = runtime_for(&dir, &steam_root, library.as_deref());
    Ok(Proton {
        dir,
        compat_data: std::path::absolute(&compat_data).unwrap_or(compat_data),
        steam_root,
        runtime,
        library,
    })
}

/// The runtime beside the Proton in `dir`, else in the copy's library, else in any of Steam's libraries.
fn runtime_for(dir: &Path, steam_root: &Path, library: Option<&Path>) -> Option<PathBuf> {
    let common = |steamapps: &Path| steamapps.join("common").join(RUNTIME);
    dir.parent()
        .map(|c| c.join(RUNTIME))
        .into_iter()
        .chain(library.map(common))
        .chain(
            steam::libraries(steam_root)
                .iter()
                .map(|l| common(&l.join("steamapps"))),
        )
        .find(|r| r.join(RUNTIME_ENTRY).is_file())
}

/// The Proton Steam is set to run the game with, else its default, else the newest one it has.
fn pick(steam_root: &Path, library: Option<&Path>) -> Result<PathBuf> {
    let tool = steam::compat_tool_for(steam_root, APP_ID);
    let search = steam::find_proton(steam_root, library, tool.as_deref().unwrap_or_default());
    if let Some(found) = search.found.clone().filter(|_| tool.is_some()) {
        return Ok(found);
    }
    steam::newest_proton(&search).ok_or_else(|| {
        let looked: Vec<String> = search.searched.iter().map(|p| p.display().to_string()).collect();
        Error::Other(format!(
            "no Proton to run the Windows build of Overcooked 2 with{}; install Proton in Steam (search the \
             Library for Proton). Looked in {}",
            tool.map(|t| format!(" (Steam names {t})")).unwrap_or_default(),
            looked.join(", ")
        ))
    })
}

/// Makes the prefix folder Proton fills on its first run.
pub fn ensure(proton: &Proton) -> Result<()> {
    std::fs::create_dir_all(&proton.compat_data).map_err(io_err(&proton.compat_data))
}
