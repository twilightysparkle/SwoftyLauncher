//! What Play keeps for a copy between sessions: the files it placed in the folder [`super::files_dir`] names (the
//! game folder's `F1Manager24/Content/Paks/~mods/`, or `Paks/` in the game's own `Saved` folder), where the game
//! loads them, so a start from Steam's library has the addons too. When an addon on asks for native capabilities,
//! the Swofty Std native files go beside the game's exe ([`super::native`]), named `@win64/<path>` here: the one
//! place in the game folder the launcher puts files in.
//!
//! An apply writes down what it is about to put in and take out before it changes anything, writes each file under
//! a temporary name and renames it over the old one, and records what it placed, and where, once it is done. An
//! apply cut short is settled the next time: every file it named that holds bytes the launcher wrote is kept as the
//! launcher's, and the rest is the player's. A file is only replaced or taken out while it still holds what the
//! launcher put there, or is one of the launcher's own that a lost record left behind ([`left_by_lost_record`]),
//! and nothing outside that folder and those native files is ever touched.
//!
//! A program can hold the launcher's own `version.dll` or `swofty_std.dll` so that the new file can't be renamed over
//! it. The old one then takes an [`OLD`] name and the new one its place; the next apply or restore deletes it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::addons::Store;
use super::native;
use super::plugins;
use crate::game_folder::baseline::{Hashes, sha256_opt};
use crate::platform::ClientNote;
use crate::{Error, Result, io_err};

/// The folder of the copy the files go in when Play keeps them in the game folder ([`super::Place::Mods`]).
pub const MODS_DIR: &str = "F1Manager24/Content/Paks/~mods";
/// The folder of the copy with the game's own paks.
pub const PAKS_DIR: &str = "F1Manager24/Content/Paks";
/// What the last apply placed, in the game's data folder.
pub const APPLIED_FILE: &str = "applied.json";
/// The apply under way, in the game's data folder.
pub const APPLYING_FILE: &str = "applying.json";
/// The ending of a file being written, before it is renamed to its own name.
pub const PART: &str = ".swofty-part";
/// The ending of a native file of the launcher's that was held when a new one took its place.
pub const OLD: &str = ".swofty-old";
/// The digests of the files an apply read, kept with their sizes and times so the next apply reads only what changed.
const HASHES_FILE: &str = "hashes.json";
/// How the name of every pak file Play places in the folder starts ([`super::build`]).
const PAK_PREFIX: &str = "zzzz_swofty_";
/// The start and the end of the name a changed pak is kept under: one that isn't the launcher's own in any version of
/// it, so none deletes it, and that the game doesn't load.
const KEPT: (&str, &str) = ("swofty-changed-", ".kept");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Its name in the folder, or `@win64/<path>` for a native file ([`target`]).
    pub name: String,
    pub sha256: String,
}

/// A file Play wants in the folder (or beside the game's exe, [`target`]), and the file it is copied from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub name: String,
    pub src: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    pub game_dir: PathBuf,
    /// The folder the files are in; empty in a record from before Play could keep them outside the game folder,
    /// which kept them in `~mods/`.
    #[serde(default)]
    pub dir: PathBuf,
    pub files: Vec<File>,
    /// What the files were made from ([`super::addons::inputs`]); empty when it isn't known.
    #[serde(default)]
    pub inputs: String,
    /// Copies the launcher placed under a name it has since replaced or found changed; one of them on disk again is
    /// still the launcher's.
    #[serde(default)]
    pub past: Vec<File>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Applying {
    game_dir: PathBuf,
    #[serde(default)]
    dir: PathBuf,
    put: Vec<File>,
    take: Vec<File>,
}

impl Applied {
    pub fn path(store: &Store) -> PathBuf {
        store.dir.join(APPLIED_FILE)
    }

    pub fn read(store: &Store) -> Option<Self> {
        crate::read_json(&Self::path(store)).ok()
    }

    pub(super) fn write(&self, store: &Store) -> Result<()> {
        std::fs::create_dir_all(&store.dir).map_err(io_err(&store.dir))?;
        crate::write_json(&Self::path(store), self)
    }

    /// The folder the files are in.
    pub fn files_dir(&self) -> PathBuf {
        or_mods(&self.dir, &self.game_dir)
    }

    /// Where its file `name` is.
    pub fn target(&self, name: &str) -> PathBuf {
        target(&self.game_dir, &self.files_dir(), name)
    }

    fn sha(&self, name: &str) -> Option<&str> {
        self.files
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.sha256.as_str())
    }

    /// Whether `sha` is a copy of `name` the launcher placed: the one it has now, or one it placed before.
    fn holds(&self, name: &str, sha: &str) -> bool {
        self.sha(name) == Some(sha) || self.past.iter().any(|f| f.name == name && f.sha256 == sha)
    }

    /// Whether the record names `name` at all, now or in the past.
    fn knows(&self, name: &str) -> bool {
        self.files.iter().chain(&self.past).any(|f| f.name == name)
    }
}

/// The record an apply or a restore leaves: `files` placed in `dir` for `game_dir`, with the copies `before` placed
/// and no longer has kept in `past`.
fn next(before: &Applied, game_dir: &Path, dir: &Path, files: Vec<File>, inputs: &str) -> Applied {
    let mut past = before.past.clone();
    for f in &before.files {
        if !past.contains(f) {
            past.push(f.clone());
        }
    }
    past.retain(|p| !files.contains(p));
    Applied {
        game_dir: game_dir.to_path_buf(),
        dir: dir.to_path_buf(),
        files,
        inputs: inputs.to_owned(),
        past,
    }
}

fn applying_path(store: &Store) -> PathBuf {
    store.dir.join(APPLYING_FILE)
}

fn or_mods(dir: &Path, game_dir: &Path) -> PathBuf {
    if dir.as_os_str().is_empty() {
        mods_dir(game_dir)
    } else {
        dir.to_path_buf()
    }
}

pub fn mods_dir(game_dir: &Path) -> PathBuf {
    MODS_DIR
        .split('/')
        .fold(game_dir.to_path_buf(), |p, part| p.join(part))
}

fn part_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(PART);
    path.with_file_name(name)
}

fn old_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(OLD);
    path.with_file_name(name)
}

/// The two native files that run inside the game, which another program may hold after it closed.
fn run_in_game() -> [String; 2] {
    [
        native::win64_name(native::LOADER),
        native::win64_name(&format!("{}/{}", native::NATIVE_DIR, native::CORE)),
    ]
}

/// Deletes the old native files left beside the new ones ([`OLD`]); one still held stays for the next time.
fn drop_old(game_dir: &Path) -> Vec<String> {
    run_in_game()
        .iter()
        .map(|name| old_of(&target(game_dir, &mods_dir(game_dir), name)))
        .filter(|old| crate::remove_placed(old).is_ok())
        .map(|old| format!("took {} out", old.display()))
        .collect()
}

/// Why a held file named `file` stopped the apply, with `running` when the game has a process left.
pub(super) fn held_message(file: &str, running: bool) -> String {
    match running {
        true => {
            "F1 Manager is still closing. Close it in Task Manager or restart your PC, then press Play again."
                .to_owned()
        }
        false => format!(
            "Another program is holding {file}, often an antivirus. Restart your PC, then press Play again."
        ),
    }
}

/// Renames `part` to `path`. When that is refused and `ours` says `path` holds a copy the record has, the old file is
/// renamed aside first, and put back if the new one still can't take its place. Gives whether it was renamed aside.
fn move_in(path: &Path, part: &Path, ours: bool, rename: Rename) -> std::io::Result<bool> {
    let refused = match rename(part, path) {
        Ok(()) => return Ok(false),
        Err(e) => e,
    };
    if !ours || !crate::is_locked_file_error(&refused) {
        return Err(refused);
    }
    let old = old_of(path);
    std::fs::remove_file(&old).ok();
    rename(path, &old)?;
    if let Err(e) = rename(part, path) {
        rename(&old, path)?;
        return Err(e);
    }
    Ok(true)
}

type Rename<'a> = &'a dyn Fn(&Path, &Path) -> std::io::Result<()>;

/// A name a file Play places can have: one plain file name.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && !name.ends_with(PART)
}

/// A name the journal takes: a plain file name in the folder, or `@win64/` and a path of plain names under the game's
/// exe folder, at most three deep, or one more for a plugin's DLL.
fn placeable(name: &str) -> bool {
    match name.strip_prefix(native::WIN64) {
        Some(rel) => {
            let parts: Vec<&str> = rel.split('/').collect();
            let plugin = parts.len() == 4
                && parts[..3].join("/") == format!("{}/{}", native::NATIVE_DIR, plugins::PLUGINS_DIR);
            (parts.len() <= 3 || plugin) && parts.iter().all(|p| plain(p))
        }
        None => plain(name),
    }
}

/// Where the file the journal names `name` is, for the copy in `game_dir` with its files in `mods`.
pub fn target(game_dir: &Path, mods: &Path, name: &str) -> PathBuf {
    match name.strip_prefix(native::WIN64) {
        Some(rel) => rel
            .split('/')
            .fold(native::win64_dir(game_dir), |p, part| p.join(part)),
        None => mods.join(name),
    }
}

/// Takes out the folders the native file `name` was in once they are empty, up to the game's exe folder.
fn prune(game_dir: &Path, name: &str) {
    if !native::is_native(name) {
        return;
    }
    let stop = native::win64_dir(game_dir);
    let mut dir = target(game_dir, &stop, name).parent().map(Path::to_path_buf);
    while let Some(d) = dir.filter(|d| d.starts_with(&stop) && *d != stop) {
        if std::fs::remove_dir(&d).is_err() {
            break;
        }
        dir = d.parent().map(Path::to_path_buf);
    }
}

/// Whether `name` is a pak name Play gives the files it places in the folder.
fn is_launchers_pak(name: &str) -> bool {
    !name.contains('/') && !name.ends_with(PART) && name.to_ascii_lowercase().starts_with(PAK_PREFIX)
}

/// The place in the load order in the name of an addon's pak, `50` in `zzzz_swofty_a.b_50_P.pak`: Play places the paks
/// in this order, which their names as text aren't in from 100 on.
fn rank(name: &str) -> Option<u32> {
    let (name, _) = name.rsplit_once("_P.")?;
    name.rsplit_once('_')?.1.parse().ok()
}

/// Whether the file `name` at `path` is the launcher's own whichever record placed it: a pak with the launcher's
/// [`PAK_PREFIX`], or one of its native files ([`native::is_launchers`]).
fn is_launchers(name: &str, path: &Path) -> bool {
    is_launchers_pak(name) || native::is_launchers(name, path)
}

/// Whether the native file `name` at `path` is the launcher's own whatever the record says ([`native::is_launchers`]):
/// a file in the core's folder, or a loader with the loader's words. A copy of one the record holds another digest
/// for is a stale copy of the launcher's, not another mod's.
fn launchers_native(name: &str, path: &Path) -> bool {
    native::is_native(name) && native::is_launchers(name, path)
}

/// Whether the file `name` at `path`, holding bytes the record `before` doesn't hold for it, is the launcher's own, so
/// Play replaces it like any copy it placed: a native file of the launcher's ([`launchers_native`]) always, and a pak
/// when a lost record (a new data folder or a reinstall) left it, which is when the record doesn't name it at all
/// ([`is_launchers`]). A pak the record names was changed since, and is the player's.
fn left_by_lost_record(before: Option<&Applied>, name: &str, path: &Path) -> bool {
    launchers_native(name, path) || (!before.is_some_and(|b| b.knows(name)) && is_launchers(name, path))
}

/// The paks with the launcher's own names in `mods` that neither `wanted` nor the files `before` has placed now name,
/// as they are on disk: ones a lost record left behind, and copies the launcher took out before that are back (an
/// apply and another program putting files back at the same time). They still load in every start of the game, and
/// part of a season's paks crashes it. One the record names with other bytes was changed since: it is the player's, so
/// it is kept under a name the game doesn't load.
fn strays(mods: &Path, wanted: &[Wanted], before: &Applied, going: &mut Going) -> Result<()> {
    let mut names: Vec<String> = std::fs::read_dir(mods)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| is_launchers_pak(n))
        .filter(|n| !wanted.iter().any(|w| &w.name == n) && before.sha(n).is_none())
        .collect();
    names.sort_by(|a, b| (rank(a), a).cmp(&(rank(b), b)));
    for name in names {
        let path = mods.join(&name);
        let Some(sha256) = sha256_opt(&path)? else {
            continue;
        };
        if before.knows(&name) && !before.holds(&name, &sha256) {
            going.keep(File { name, sha256 }, path)?;
        } else {
            going.files.push(File { name, sha256 });
        }
    }
    Ok(())
}

/// The files an apply or a restore takes out, in the order they were placed: the launcher's own, which are deleted,
/// and the paks among them that changed, which are the player's and get a name the game doesn't load.
#[derive(Default)]
struct Going {
    files: Vec<File>,
    changed: Vec<(PathBuf, PathBuf)>,
}

impl Going {
    /// Adds the changed pak `file` at `path`.
    fn keep(&mut self, file: File, path: PathBuf) -> Result<()> {
        let to = kept_name(&path, &file.sha256)?;
        self.changed.push((path, to));
        self.files.push(file);
        Ok(())
    }

    fn kept_as(&self, path: &Path) -> Option<&PathBuf> {
        self.changed
            .iter()
            .find(|(from, _)| from == path)
            .map(|(_, to)| to)
    }

    /// The ones that are the launcher's, for the record of an apply that may be cut short: a changed one named there
    /// would be taken for the launcher's own afterwards.
    fn ours(&self, game_dir: &Path, mods: &Path) -> Vec<File> {
        self.files
            .iter()
            .filter(|f| self.kept_as(&target(game_dir, mods, &f.name)).is_none())
            .cloned()
            .collect()
    }

    /// Takes the file at `path` out of what the game loads, and gives the name a changed one is kept under. The same
    /// bytes are kept once.
    fn take(&self, path: &Path) -> std::io::Result<Option<PathBuf>> {
        match self.kept_as(path) {
            Some(to) if !to.exists() => std::fs::rename(path, to)?,
            _ => std::fs::remove_file(path)?,
        }
        Ok(self.kept_as(path).cloned())
    }
}

/// The name beside the pak at `path`, holding the bytes of `sha`, to keep it under ([`KEPT`]): the first that nothing
/// has or that holds the same bytes already.
fn kept_name(path: &Path, sha: &str) -> Result<PathBuf> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let (start, end) = KEPT;
    let mut n = 1;
    loop {
        let number = if n == 1 { String::new() } else { format!("-{n}") };
        let to = path.with_file_name(format!("{start}{name}{number}{end}"));
        if sha256_opt(&to)?.is_none_or(|d| d == sha) {
            return Ok(to);
        }
        n += 1;
    }
}

/// The files of `wanted` that a file the launcher didn't place stands in the way of, for the copy in `game_dir` with
/// its files in `mods`: one there now that holds other bytes than the launcher's record of it, and wasn't left by a
/// lost record ([`left_by_lost_record`]).
pub fn foreign(store: &Store, game_dir: &Path, mods: &Path, wanted: &[Wanted]) -> Result<Vec<PathBuf>> {
    let before = Applied::read(store).filter(|a| a.game_dir == game_dir && a.files_dir() == mods);
    let mut out = Vec::new();
    for w in wanted {
        let path = target(game_dir, mods, &w.name);
        if let Some(d) = sha256_opt(&path)?
            && !before.as_ref().is_some_and(|b| b.holds(&w.name, &d))
            && !left_by_lost_record(before.as_ref(), &w.name, &path)
        {
            out.push(path);
        }
    }
    Ok(out)
}

/// Settles an apply that was cut short: the files it named that hold bytes the launcher wrote are recorded as the
/// launcher's, its half-written files are deleted, and the record's inputs are cleared so the next apply finishes
/// the job. Gives a line for what it did.
pub fn settle(store: &Store) -> Vec<String> {
    let Some(applying) = crate::read_json::<Applying>(&applying_path(store)).ok() else {
        return Vec::new();
    };
    let mods = or_mods(&applying.dir, &applying.game_dir);
    let before = Applied::read(store).filter(|a| a.game_dir == applying.game_dir && a.files_dir() == mods);
    let mut names: Vec<&str> = applying
        .put
        .iter()
        .chain(&applying.take)
        .map(|f| f.name.as_str())
        .chain(
            before
                .iter()
                .flat_map(|b| b.files.iter().map(|f| f.name.as_str())),
        )
        .collect();
    names.sort_unstable_by_key(|n| (rank(n), *n));
    names.dedup();
    let mut files = Vec::new();
    for name in names {
        let path = target(&applying.game_dir, &mods, name);
        std::fs::remove_file(part_of(&path)).ok();
        let Ok(Some(sha)) = sha256_opt(&path) else {
            continue;
        };
        let ours = applying
            .put
            .iter()
            .chain(&applying.take)
            .any(|f| f.name == name && f.sha256 == sha)
            || before.as_ref().is_some_and(|b| b.holds(name, &sha));
        if ours {
            files.push(File {
                name: name.to_owned(),
                sha256: sha,
            });
        } else if let Some(f) = before
            .as_ref()
            .and_then(|b| b.files.iter().find(|f| f.name == name))
        {
            files.push(f.clone());
        }
    }
    let settled = next(
        before.as_ref().unwrap_or(&Applied::default()),
        &applying.game_dir,
        &mods,
        files,
        "",
    );
    let mut lines = vec![format!(
        "settled an apply to {} that was cut short; {} file(s) there are the launcher's",
        mods.display(),
        settled.files.len()
    )];
    match settled.write(store) {
        Ok(()) => {
            std::fs::remove_file(applying_path(store)).ok();
        }
        Err(e) => lines.push(format!("could not record the settled apply: {e}")),
    }
    lines
}

/// Brings the folder `mods` that the copy in `game_dir` loads to `wanted`, made from `inputs`: writes the files
/// that are new or changed, takes out the ones the launcher placed that aren't wanted any more (and the paks with
/// its names it has no use for, [`strays`]), and leaves alone the ones that already hold the wanted bytes. Files the
/// launcher placed for another copy or in another folder come out of it first. Refuses, before changing anything, to
/// replace a file in `mods` the launcher didn't place, unless a lost record left it ([`left_by_lost_record`]). Gives
/// a line for each change.
pub fn apply(
    store: &Store,
    game_dir: &Path,
    mods: &Path,
    wanted: &[Wanted],
    inputs: &str,
) -> Result<Vec<String>> {
    apply_renaming(store, game_dir, mods, wanted, inputs, &|from, to| {
        std::fs::rename(from, to)
    })
}

/// [`apply`], with the rename that puts a file in its place.
pub(super) fn apply_renaming(
    store: &Store,
    game_dir: &Path,
    mods: &Path,
    wanted: &[Wanted],
    inputs: &str,
    rename: Rename,
) -> Result<Vec<String>> {
    let mut lines = settle(store);
    lines.extend(drop_old(game_dir));
    if let Some(bad) = wanted.iter().find(|w| !placeable(&w.name)) {
        return Err(Error::Other(format!(
            "{:?} is not a file name Play can place",
            bad.name
        )));
    }
    let mut before = Applied::read(store).unwrap_or_default();
    if !before.files.is_empty() && (before.game_dir != game_dir || before.files_dir() != mods) {
        lines.extend(take_out(store, &before)?.0);
        before = Applied::default();
    }
    let mut hashes = Hashes::open(store.dir.join(HASHES_FILE));
    let mut keep = Vec::new();
    let mut put = Vec::new();
    for w in wanted {
        let sha = hashes.sha256(&w.src)?;
        let path = target(game_dir, mods, &w.name);
        let on_disk = hashes.sha256_opt(&path)?;
        match on_disk {
            Some(d) if before.holds(&w.name, &d) && d == sha => keep.push(File {
                name: w.name.clone(),
                sha256: sha,
            }),
            Some(d) if !before.holds(&w.name, &d) && !left_by_lost_record(Some(&before), &w.name, &path) => {
                return Err(Error::Other(format!(
                    "{} isn't a file the launcher placed; move it out of {} and press Play again",
                    path.display(),
                    path.parent().unwrap_or(mods).display()
                )));
            }
            _ => put.push((
                w,
                File {
                    name: w.name.clone(),
                    sha256: sha,
                },
            )),
        }
    }
    let mut going = Going::default();
    let mut kept = Vec::new();
    for f in &before.files {
        if wanted.iter().any(|w| w.name == f.name) {
            continue;
        }
        let path = target(game_dir, mods, &f.name);
        match hashes.sha256_opt(&path)? {
            Some(d) if d == f.sha256 => going.files.push(f.clone()),
            Some(d) if before.holds(&f.name, &d) => going.files.push(File {
                name: f.name.clone(),
                sha256: d,
            }),
            Some(d) if launchers_native(&f.name, &path) => going.files.push(File {
                name: f.name.clone(),
                sha256: d,
            }),
            Some(d) if is_launchers_pak(&f.name) => going.keep(
                File {
                    name: f.name.clone(),
                    sha256: d,
                },
                path,
            )?,
            Some(_) => {
                lines.push(format!(
                    "left {}: it changed since the launcher placed it",
                    path.display()
                ));
                kept.push(f.clone());
            }
            None => {}
        }
    }
    strays(mods, wanted, &before, &mut going)?;
    hashes.save();
    let placed: Vec<&File> = keep.iter().chain(put.iter().map(|(_, f)| f)).collect();
    let files = wanted
        .iter()
        .filter_map(|w| placed.iter().find(|f| f.name == w.name).map(|f| (*f).clone()))
        .chain(kept)
        .collect();
    let after = next(&before, game_dir, mods, files, inputs);
    if put.is_empty() && going.files.is_empty() {
        if before != after {
            after.write(store)?;
        }
        return Ok(lines);
    }
    let applying = Applying {
        game_dir: game_dir.to_path_buf(),
        dir: mods.to_path_buf(),
        put: put.iter().map(|(_, f)| f.clone()).collect(),
        take: going.ours(game_dir, mods),
    };
    std::fs::create_dir_all(&store.dir).map_err(io_err(&store.dir))?;
    crate::write_json(&applying_path(store), &applying)?;
    for (w, f) in &put {
        let path = target(game_dir, mods, &w.name);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io_err(dir))?;
        }
        let part = part_of(&path);
        let replaced = path.exists();
        std::fs::copy(&w.src, &part).map_err(io_err(&part))?;
        let ours = run_in_game().contains(&w.name)
            && hashes
                .sha256_opt(&path)?
                .is_some_and(|d| before.holds(&w.name, &d));
        match move_in(&path, &part, ours, rename) {
            Ok(false) => {}
            Ok(true) => lines.push(format!(
                "{} is held by another program; renamed it to {}",
                path.display(),
                old_of(&path).display()
            )),
            Err(e) if run_in_game().contains(&w.name) && crate::is_locked_file_error(&e) => {
                std::fs::remove_file(&part).ok();
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                return Err(Error::Other(held_message(
                    &file,
                    !super::play::running().is_empty(),
                )));
            }
            Err(e) => return Err(io_err(&path)(e)),
        }
        hashes.wrote(&path, &f.sha256);
        lines.push(format!(
            "{} {} ({})",
            if replaced { "replaced" } else { "placed" },
            path.display(),
            &f.sha256[..12]
        ));
    }
    if going.files.iter().any(|f| native::is_native(&f.name)) {
        native::revoke_grant(game_dir)?;
    }
    lines.extend(remove(game_dir, mods, &going.files, &|path| going.take(path))?);
    after.write(store)?;
    std::fs::remove_file(applying_path(store)).ok();
    hashes.save();
    Ok(lines)
}

/// Takes the files `take` of the copy in `game_dir`, whose paks are in `mods`, out with `out`, the last placed first,
/// and stops at the first that can't go: an addon's later paks need its earlier ones, so the files left behind still
/// have what they need. `out` gives the name a changed file is kept under. Gives a line for each file; the error names
/// every one still there and every one kept.
pub(super) fn remove(
    game_dir: &Path,
    mods: &Path,
    take: &[File],
    out: &dyn Fn(&Path) -> std::io::Result<Option<PathBuf>>,
) -> Result<Vec<String>> {
    let mut lines = Vec::new();
    let mut kept = String::new();
    for (at, f) in take.iter().enumerate().rev() {
        let path = target(game_dir, mods, &f.name);
        match out(&path) {
            Ok(Some(to)) => {
                let line = format!(
                    "kept {} as {}: it changed since the launcher placed it, and the game no longer loads it",
                    path.display(),
                    to.display()
                );
                kept.push_str(&format!(". {line}"));
                lines.push(line);
            }
            Ok(None) => {
                prune(game_dir, &f.name);
                lines.push(format!("took {} out", path.display()));
            }
            Err(e) => {
                let left: Vec<&str> = take[..=at].iter().map(|f| f.name.as_str()).collect();
                return Err(Error::Other(format!(
                    "could not take {} out ({e}); close the program that uses it and press Play again. Still in the \
                     game's folders: {}{kept}",
                    path.display(),
                    left.join(", ")
                )));
            }
        }
    }
    Ok(lines)
}

/// Takes every file of `applied` that still holds what the launcher put there out of its folder, and the paks with
/// the launcher's names it has no use for ([`strays`]), then the folder itself once it is empty. Gives the
/// lines, and the files it left because they changed since.
fn take_out(store: &Store, applied: &Applied) -> Result<(Vec<String>, Vec<File>)> {
    let mods = applied.files_dir();
    if applied.files.iter().any(|f| native::is_native(&f.name)) {
        native::revoke_grant(&applied.game_dir)?;
    }
    let mut lines = drop_old(&applied.game_dir);
    let mut kept = Vec::new();
    let mut going = Going::default();
    for f in &applied.files {
        let path = applied.target(&f.name);
        std::fs::remove_file(part_of(&path)).ok();
        match sha256_opt(&path)? {
            Some(d) if applied.holds(&f.name, &d) || launchers_native(&f.name, &path) => {
                going.files.push(File {
                    name: f.name.clone(),
                    sha256: d,
                })
            }
            Some(d) if is_launchers_pak(&f.name) => going.keep(
                File {
                    name: f.name.clone(),
                    sha256: d,
                },
                path,
            )?,
            Some(_) => {
                lines.push(format!(
                    "left {}: it changed since the launcher placed it",
                    path.display()
                ));
                kept.push(f.clone());
            }
            None => {}
        }
    }
    strays(&mods, &[], applied, &mut going)?;
    let applying = Applying {
        game_dir: applied.game_dir.clone(),
        dir: mods.clone(),
        put: Vec::new(),
        take: going.ours(&applied.game_dir, &mods),
    };
    if !going.files.is_empty() {
        std::fs::create_dir_all(&store.dir).map_err(io_err(&store.dir))?;
        crate::write_json(&applying_path(store), &applying)?;
    }
    lines.extend(remove(&applied.game_dir, &mods, &going.files, &|path| {
        going.take(path)
    })?);
    if std::fs::remove_dir(&mods).is_ok() {
        lines.push(format!("removed the empty {}", mods.display()));
    }
    Ok((lines, kept))
}

/// Takes every file the launcher placed back out of the folder it placed them in, and the folder once it is empty,
/// so the copy loads only the game's own files and the player's. The record keeps `inputs` (the addons on now), so
/// the files go back in at the next Play or addon change, not before. Gives a line for each thing done or left.
pub fn restore(store: &Store, inputs: &str) -> Result<Vec<String>> {
    let mut lines = settle(store);
    let running = !super::play::running().is_empty();
    lines.extend(super::stand_in::take_out(store, running));
    let Some(applied) = Applied::read(store) else {
        lines.push("the launcher has placed nothing in a copy of F1 Manager 2024".into());
        return Ok(lines);
    };
    let (taken, kept) = take_out(store, &applied)?;
    lines.extend(taken);
    next(&applied, &applied.game_dir, &applied.files_dir(), kept, inputs).write(store)?;
    std::fs::remove_file(applying_path(store)).ok();
    if lines.is_empty() {
        lines.push(format!(
            "nothing of the launcher's is left in {}",
            applied.files_dir().display()
        ));
    }
    Ok(lines)
}

pub fn sweep(game_dir: &Path) -> Vec<String> {
    let saved = super::saved_dir(game_dir).map(|d| d.join(super::SAVED_PAKS));
    sweep_in(game_dir, saved.as_deref())
}

pub fn sweep_in(game_dir: &Path, saved_paks: Option<&Path>) -> Vec<String> {
    let mut lines = Vec::new();
    for dir in std::iter::once(mods_dir(game_dir)).chain(saved_paks.map(Path::to_path_buf)) {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let base = name.strip_suffix(PART).unwrap_or(&name);
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_file())
                && is_launchers_pak(base)
                && std::fs::remove_file(&path).is_ok()
            {
                lines.push(format!("took {} out", path.display()));
            }
        }
        if std::fs::remove_dir(&dir).is_ok() {
            lines.push(format!("removed the empty {}", dir.display()));
        }
    }
    lines.extend(super::stand_in::restore(
        game_dir,
        !super::play::running().is_empty(),
    ));
    super::stand_in::forget_lock(game_dir);
    let loader_name = native::win64_name(native::LOADER);
    let loader = target(game_dir, &mods_dir(game_dir), &loader_name);
    if is_launchers(&loader_name, &loader) && std::fs::remove_file(&loader).is_ok() {
        lines.push(format!("took {} out", loader.display()));
    }
    lines.extend(drop_old(game_dir));
    let native_dir = native::native_dir(game_dir);
    if native_dir.is_dir() && std::fs::remove_dir_all(&native_dir).is_ok() {
        lines.push(format!("took {} out", native_dir.display()));
    }
    if let Some(parent) = native_dir.parent()
        && std::fs::remove_dir(parent).is_ok()
    {
        lines.push(format!("removed the empty {}", parent.display()));
    }
    lines
}

/// Whether `name` is one of the game's own pak files: `global.*` or `pakchunk*-Windows.*`.
pub(crate) fn stock_pak(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("global.") || (lower.starts_with("pakchunk") && lower.contains("-windows."))
}

/// The hand-placed pak files (from [`players_paks`]) whose names say they replace the game's databases or base data:
/// a `Database`, `DataBase` or `Modular` folder or file, of the [`replacing_paks`] ones. A season shift is built on the game's own database, so a
/// changed one can break a new career.
pub fn database_overrides(players: &[String]) -> Vec<&String> {
    replacing_paks(players)
        .into_iter()
        .filter(|p| {
            let lower = p.to_ascii_lowercase();
            lower.contains("database") || lower.contains("modular")
        })
        .collect()
}

pub fn database_override_note(players: &[String]) -> Option<String> {
    let found = database_overrides(players);
    if found.is_empty() {
        return None;
    }
    Some(format!(
        "These files in the game's Paks folders change its databases, which can make a new career or a season start fail: {}. They are not from the launcher; remove them to play SWOFTY seasons.",
        found.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(", ")
    ))
}

/// The hand-placed pak files (from [`players_paks`]) that can replace the game's files: the containers the game
/// mounts, but for `LogicMods` folders, whose Blueprint mods add to the game, and the launcher's own leftovers.
pub fn replacing_paks(players: &[String]) -> Vec<&String> {
    players
        .iter()
        .filter(|p| {
            let lower = p.to_ascii_lowercase();
            let name = lower.rsplit('/').next().unwrap_or(&lower);
            matches!(name.rsplit_once('.'), Some((_, "pak" | "utoc" | "ucas")))
                && !lower.split('/').any(|part| part == "logicmods")
                && !name.starts_with(PAK_PREFIX)
        })
        .collect()
}

/// What a warning calls the hand-placed pak at `path`: its folder under the Paks folder (under `~mods` the one
/// below), or the set itself when it is in none.
fn pak_label(path: &str) -> String {
    let (saved, rest) = match path.strip_prefix("Saved/Paks/") {
        Some(rest) => ("Saved/Paks/", rest),
        None => ("", path),
    };
    let parts: Vec<&str> = rest.split('/').collect();
    let keep = if parts.len() > 1 && parts[0].eq_ignore_ascii_case("~mods") {
        2
    } else {
        1
    };
    let mut label = format!("{saved}{}", parts[..keep].join("/"));
    if keep == parts.len()
        && let Some((stem, _)) = label.rsplit_once('.')
    {
        label = format!("{stem}.pak");
    }
    label
}

const PAKS_NAMED: usize = 4;

const DATABASES_NAMED: usize = 3;

/// What the game shows when a season start is refused because the database it was built from is broken: the
/// player's own database paks to move out, or without any, Send Logs. None for a refusal of another kind, whose
/// `reason` is shown as it is.
pub fn season_refusal(reason: &str, players: &[String]) -> Option<String> {
    let lower = reason.to_ascii_lowercase();
    let broken = ["foreign key", "not null constraint", "query returned no rows"];
    if !broken.iter().any(|b| lower.contains(b)) {
        return None;
    }
    let found: std::collections::BTreeSet<String> = database_overrides(players)
        .into_iter()
        .map(|p| pak_label(p))
        .collect();
    if found.is_empty() {
        return Some(
            "This season couldn't be built because the career database didn't pass its check. Press Send Logs in \
             Swofty Launcher so we can look into it"
                .to_owned(),
        );
    }
    let mut named: Vec<String> = found.iter().take(DATABASES_NAMED).cloned().collect();
    if found.len() > DATABASES_NAMED {
        named.push(format!("{} more", found.len() - DATABASES_NAMED));
    }
    Some(format!(
        "This season couldn't be built because mods you added yourself most likely replace the game's database: \
         {}. Close the game, move them out of its Paks folders, press Play again, then start a new career",
        named.join(", ")
    ))
}

fn replacing_paks_note(players: &[String]) -> Option<String> {
    let databases = database_overrides(players);
    let found: std::collections::BTreeSet<String> = replacing_paks(players)
        .into_iter()
        .filter(|p| !databases.contains(p))
        .map(|p| pak_label(p))
        .collect();
    if found.is_empty() {
        return None;
    }
    let mut named = found
        .iter()
        .take(PAKS_NAMED)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if found.len() > PAKS_NAMED {
        named = format!("{named} and {} more", found.len() - PAKS_NAMED);
    }
    let saved_paks = match cfg!(windows) {
        true => r"%LOCALAPPDATA%\F1Manager24\Saved\Paks",
        false => "the Saved/Paks folder in the game's Proton prefix",
    };
    let in_saved = found.iter().filter(|f| f.starts_with("Saved/Paks/")).count();
    let mut places = Vec::new();
    if in_saved < found.len() {
        places.push("F1Manager24/Content/Paks");
    }
    if in_saved > 0 {
        places.push(saved_paks);
    }
    let places = places.join(" and ");
    Some(format!(
        "Mods in the game's Paks folders can replace its files: {named}. With a season addon they can make the game crash, and other players in a room don't see them. Before you play a season, move them out of {places}."
    ))
}

/// What Play says about the player's own paks: the database ones in the log, as the check before the start raises
/// them, and with a season addon on a warning for the others that can replace files.
pub fn players_paks_notes(players: &[String], season_on: bool) -> Vec<ClientNote> {
    let database = database_override_note(players).map(ClientNote::Log);
    let others = replacing_paks_note(players).filter(|_| season_on);
    database
        .into_iter()
        .chain(others.map(ClientNote::GameFiles))
        .collect()
}

/// The files in the folders the copy loads paks from (its `Content/Paks/` and `Paks/` in its `Saved` folder) that
/// are neither the game's own nor ones the launcher placed (`ours`): mods the player put there by hand, which the
/// launcher leaves alone. Paths relative to `Content/Paks/`, or starting `Saved/Paks/`, sorted.
pub fn players_paks(game_dir: &Path, ours: Option<&Applied>) -> Vec<String> {
    struct Walk<'a> {
        ours: Option<&'a Applied>,
        ours_dir: Option<PathBuf>,
        stock_dir: PathBuf,
        out: Vec<String>,
    }
    impl Walk<'_> {
        fn walk(&mut self, dir: &Path, rel: &str) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = if rel.is_empty() {
                    name.clone()
                } else {
                    format!("{rel}/{name}")
                };
                let Ok(kind) = entry.file_type() else { continue };
                let placed = self.ours_dir.as_deref() == Some(dir)
                    && (name.ends_with(PART) || self.ours.is_some_and(|a| a.sha(&name).is_some()));
                if kind.is_dir() {
                    self.walk(&entry.path(), &path);
                } else if !(placed
                    || crate::games::is_apple_double(&name)
                    || (dir == self.stock_dir && stock_pak(&name)))
                {
                    self.out.push(path);
                }
            }
        }
    }
    let paks = PAKS_DIR
        .split('/')
        .fold(game_dir.to_path_buf(), |p, part| p.join(part));
    let mut walk = Walk {
        ours,
        ours_dir: ours.map(Applied::files_dir),
        stock_dir: paks.clone(),
        out: Vec::new(),
    };
    walk.walk(&paks, "");
    if let Some(saved) = super::saved_dir(game_dir) {
        walk.walk(&saved.join(super::SAVED_PAKS), "Saved/Paks");
    }
    walk.out.sort();
    walk.out
}
