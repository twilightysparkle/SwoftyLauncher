//! How the in-game core loads: every Gameface view loads `js/config/RequireConfig.js` first, and the game's own is
//! a one-line RequireJS config, so the build carries the core's own copy (`hook/RequireConfig.js` in the core
//! folder), which maps `swofty/` and requires `swofty/core`. It goes in a pak of its own, [`LOADER`], whose chunk
//! version puts it above every pak a player puts in the game folder ([`super::mount`]): a UI mod that ships its own
//! `RequireConfig.js` would win over the generated pak in `Saved/Paks/` and keep the core from starting. The player's
//! file that would win without ours ([`Rival`]) goes in front of the core's, which takes its settings over
//! ([`merged`]), so the mod keeps working. Only the stock entry's size in the pak index is checked, to warn when the
//! game's file is no longer the one-liner ours replaces.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use swofty_formats::unreal::pak::{PakReader, PakWriter};

use super::mount::{self, Folder};
use super::stock::{self, Stock};
use super::ui::UI_ROOT;
use crate::{Result, io_err};

/// The core's copy, in the core folder.
pub const SOURCE: &str = "hook/RequireConfig.js";
/// Where it goes below `/Game/UIGameface/`.
pub const TARGET: &str = "js/config/RequireConfig.js";
/// The size of the game's own file in build 17356935: `var require = { baseUrl: 'js/', paths: {} };` and its
/// source map line.
pub const STOCK_SIZE: u64 = 98;
/// The pak that holds the loader, without its extension. Its chunk version 9999 gives it the mount order 1000001 in
/// `Saved/Paks/`, over any player's pak short of chunk version 9999.
pub const LOADER: &str = "zzzz_swofty_loader_9999_P";
/// What every pak the launcher places starts with.
const OURS: &str = "zzzz_swofty_";
/// The game files the core needs as the game has them, below `/Game/UIGameface/`: the loader, the RequireJS that reads
/// it, and the pages of the views the core runs in, which load both.
pub const BOOT: &[&str] = &[
    TARGET,
    "js/common/lib/require.js",
    "Frontend.html",
    "TeamManagement.html",
    "RaceWeekend.html",
];
/// What the core's loader holds that no one else's does.
const OWN_MARK: &str = "swofty/core";

/// A warning when the game's own `RequireConfig.js` isn't the file ours replaces, or can't be checked.
pub fn check(stock: &dyn Stock) -> Option<String> {
    match stock.size(&format!("{UI_ROOT}/{TARGET}")) {
        Ok(STOCK_SIZE) => None,
        Ok(size) => Some(format!(
            "the game's {TARGET} is {size} bytes, not the {STOCK_SIZE} of the one-line config the core's replaces; the game may have changed it"
        )),
        Err(e) => Some(format!("the game's {TARGET} can't be checked: {e}")),
    }
}

/// A pak that isn't the game's or the launcher's and holds some of the [`BOOT`] files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rival {
    /// Where the player finds it: its path below `Content/Paks/`, or `Saved/Paks/<name>`.
    pub pak: String,
    pub path: PathBuf,
    pub order: u64,
    /// The [`BOOT`] files it holds.
    pub files: Vec<String>,
    /// Its `RequireConfig.js`, when it has one.
    pub config: Option<Vec<u8>>,
}

impl Rival {
    /// Its place and order, such as `SwapDrivers_UI_P.pak (mount order 103)`.
    pub fn named(&self) -> String {
        format!("{} (mount order {})", self.pak, self.order)
    }
}

fn ours_or_stock(name: &str, top: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with(OURS) || (top && super::super::applied::stock_pak(&lower))
}

fn paks_under(dir: &Path, rel: &str, out: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let path = e.path();
        let child = match rel.is_empty() {
            true => name.clone(),
            false => format!("{rel}/{name}"),
        };
        if path.is_dir() {
            paks_under(&path, &child, out);
        } else if name.to_ascii_lowercase().ends_with(".pak") && !ours_or_stock(&name, rel.is_empty()) {
            out.push((child, path));
        }
    }
}

/// The [`BOOT`] files the pak at `path` holds, and its `RequireConfig.js`. `None` when it doesn't read.
fn boot_files(path: &Path) -> Option<(Vec<String>, Option<Vec<u8>>)> {
    let reader = PakReader::open(path, Some(&stock::key())).ok()?;
    let files: Vec<String> = BOOT
        .iter()
        .filter(|f| reader.entry(&format!("{UI_ROOT}/{f}")).is_some())
        .map(|f| (*f).to_owned())
        .collect();
    let config = files
        .iter()
        .any(|f| f == TARGET)
        .then(|| reader.read(&format!("{UI_ROOT}/{TARGET}")).ok())
        .flatten();
    Some((files, config))
}

/// Every pak in the game's `Content/Paks/` folder `content` (and its subfolders) and in its `Saved/Paks/` folder
/// `saved` that is neither the game's nor the launcher's and holds a [`BOOT`] file, the one that wins first; and a
/// line for each pak that can't be read.
pub fn rivals_in(content: &Path, saved: Option<&Path>) -> (Vec<Rival>, Vec<String>) {
    let mut found = Vec::new();
    let mut unread = Vec::new();
    for (folder, dir) in [(Folder::Content, Some(content)), (Folder::Saved, saved)] {
        let Some(dir) = dir else { continue };
        let mut paks = Vec::new();
        paks_under(dir, "", &mut paks);
        for (rel, path) in paks {
            let pak = match folder {
                Folder::Content => rel.clone(),
                Folder::Saved => format!("{}/{rel}", folder.label()),
            };
            match boot_files(&path) {
                Some((files, config)) if !files.is_empty() => found.push(Rival {
                    pak,
                    order: mount::order(folder, &rel),
                    path,
                    files,
                    config,
                }),
                Some(_) => {}
                None => unread.push(format!(
                    "{pak} can't be read to check it for the files Swofty Std needs"
                )),
            }
        }
    }
    found.sort_by(|a, b| mount::wins((b.order, &b.pak), (a.order, &a.pak)));
    (found, unread)
}

/// [`rivals_in`] for the copy in `game_dir`.
pub fn rivals(game_dir: &Path) -> (Vec<Rival>, Vec<String>) {
    let saved = super::super::saved_dir(game_dir).map(|d| d.join(super::super::SAVED_PAKS));
    rivals_in(&stock::paks_dir(game_dir), saved.as_deref())
}

/// The `RequireConfig.js` that wins among `rivals` and the launcher's `own` paks (each with its order and file),
/// which the game would use without the core's: the one with the highest mount order.
pub fn winning<'a>(
    rivals: &'a [Rival],
    own: &'a [(u64, String, Vec<u8>)],
) -> Option<(String, u64, &'a [u8])> {
    let theirs = rivals
        .iter()
        .filter_map(|r| r.config.as_deref().map(|c| (r.order, r.pak.as_str(), c)));
    let addons = own.iter().map(|(o, p, c)| (*o, p.as_str(), c.as_slice()));
    theirs
        .chain(addons)
        .max_by(|a, b| mount::wins((a.0, a.1), (b.0, b.1)))
        .map(|(o, p, c)| (p.to_owned(), o, c))
}

/// The loader the build places: the core's `ours`, behind `theirs` when a player's `RequireConfig.js` would win
/// without it. The core's reads the `require` config `theirs` sets and keeps its paths, settings, `deps` and
/// `callback`. A copy of the core's own is never put in front of it.
pub fn merged(ours: &[u8], theirs: Option<&[u8]>) -> Vec<u8> {
    let Some(theirs) = theirs.filter(|t| !String::from_utf8_lossy(t).contains(OWN_MARK)) else {
        return ours.to_vec();
    };
    let mut out = theirs.to_vec();
    out.extend_from_slice(b"\n;\n");
    out.extend_from_slice(ours.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(ours));
    out
}

/// A fingerprint of `rivals` for the build's inputs: a player's pak that comes, goes or changes builds again.
pub fn fingerprint(rivals: &[Rival]) -> String {
    rivals
        .iter()
        .map(|r| {
            let sha = r.config.as_deref().map_or_else(String::new, |c| {
                crate::game_folder::baseline::hex(&Sha256::digest(c))
            });
            format!("rival {} {} [{}] {sha}", r.pak, r.order, r.files.join(","))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Writes [`LOADER`]`.pak` into `dir` with `loader` as the game's `RequireConfig.js`.
pub fn write(dir: &Path, loader: Vec<u8>) -> Result<PathBuf> {
    let mut writer = PakWriter::new(super::MOUNT);
    writer.add(format!("{UI_ROOT}/{TARGET}"), loader);
    let path = dir.join(format!("{LOADER}.pak"));
    std::fs::write(&path, writer.to_bytes()?).map_err(io_err(&path))?;
    Ok(path)
}
