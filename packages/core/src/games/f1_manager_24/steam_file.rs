//! Whether a Steam copy's Steam API file is the one Steam installed, going by Steam's own list of the installed
//! build, so a game update needs nothing new here.

use std::path::Path;

use crate::game_folder::baseline::DepotHashes;
use crate::game_folder::stock::Depots;
use crate::platform::steam::{self, GameInstall, vdf};

use super::play::APP_ID;

const FOLDER: &str = "Engine/Binaries/ThirdParty/Steamworks";
const FILE: &str = "steam_api64.dll";
const BESIDE: &str = "steam_api64_o.dll";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Original,
    NotOriginal,
    Missing,
    NotChecked(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamFile {
    /// From the game folder, with `/` separators.
    pub path: String,
    pub state: State,
    pub size: Option<u64>,
    /// The size of `steam_api64_o.dll` in the same folder.
    pub beside: Option<u64>,
}

/// `None` for a copy with no Steam API file to speak of.
pub fn check(game_dir: &Path) -> Option<SteamFile> {
    check_install(
        game_dir,
        steam::copy_in(APP_ID, game_dir, &steam::steam_roots()).as_ref(),
    )
}

pub fn not_original(game_dir: &Path) -> bool {
    check(game_dir).is_some_and(|f| f.state == State::NotOriginal)
}

/// [`check`] with the Steam install of the copy, `None` when Steam didn't install it.
pub fn check_install(game_dir: &Path, install: Option<&GameInstall>) -> Option<SteamFile> {
    let mut versions: Vec<String> = std::fs::read_dir(game_dir.join(FOLDER))
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    versions.sort();
    let depots = install.and_then(|i| settled(i).then(|| Depots::load_app(i, APP_ID).ok()).flatten());
    let mut found: Vec<SteamFile> = versions
        .iter()
        .filter_map(|version| {
            let rel = format!("{FOLDER}/{version}/Win64/{FILE}");
            let path = game_dir.join(&rel);
            let size = |p: &Path| std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len());
            let (size, beside) = (size(&path), size(&path.with_file_name(BESIDE)));
            if size.is_none() && beside.is_none() {
                return None;
            }
            let state = match install {
                _ if size.is_none() => State::Missing,
                None => State::NotChecked("Steam didn't install this copy"),
                Some(i) if !settled(i) => State::NotChecked("Steam is updating the game"),
                Some(_) => {
                    let listed = depots.as_ref().and_then(|d| d.stock(&rel, &path).ok().flatten());
                    judge(listed, beside.is_some() && !signed_by_valve(&path))
                }
            };
            Some(SteamFile {
                path: rel,
                state,
                size,
                beside,
            })
        })
        .collect();
    let worst = found
        .iter()
        .position(|f| f.state == State::NotOriginal)
        .unwrap_or(0);
    (!found.is_empty()).then(|| found.swap_remove(worst))
}

/// `listed` is Steam's list's answer; without one, only a file that is both unsigned and has
/// `steam_api64_o.dll` next to it counts.
fn judge(listed: Option<bool>, unsigned_with_beside: bool) -> State {
    match listed {
        Some(true) => State::Original,
        Some(false) => State::NotOriginal,
        None if unsigned_with_beside => State::NotOriginal,
        None => State::NotChecked("Steam's list of its files can't be read"),
    }
}

/// Whether Steam has finished installing: during an update the files and its list can differ.
fn settled(install: &GameInstall) -> bool {
    let acf = install
        .library
        .join("steamapps")
        .join(format!("appmanifest_{APP_ID}.acf"));
    let flags = std::fs::read_to_string(acf)
        .ok()
        .and_then(|t| vdf::parse(&t))
        .and_then(|d| {
            d.path(&["AppState", "StateFlags"])
                .and_then(vdf::Vdf::str)?
                .parse::<u32>()
                .ok()
        });
    matches!(flags, None | Some(4 | 6))
}

/// Whether the file carries a signature that names Valve. The signature itself isn't verified.
fn signed_by_valve(path: &Path) -> bool {
    let Ok(b) = std::fs::read(path) else {
        return false;
    };
    let number = |at: usize, len: usize| {
        let bytes = b.get(at..at.checked_add(len)?)?;
        Some(bytes.iter().rev().fold(0usize, |n, &x| n << 8 | usize::from(x)))
    };
    let certificate = || {
        let optional = number(0x3c, 4)?.checked_add(24)?;
        let directories = match number(optional, 2)? {
            0x20b => 112,
            0x10b => 96,
            _ => return None,
        };
        let entry = optional.checked_add(directories + 4 * 8)?;
        let (at, len) = (number(entry, 4)?, number(entry + 4, 4)?);
        b.get(at..at.checked_add(len)?)
    };
    certificate().is_some_and(|c| c.windows(5).any(|w| w == b"Valve"))
}
