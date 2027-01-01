//! What of an old data folder the new one lacks, by name.
//!
//! Everything is compared but what [`LEFT_OUT`] and [`passing`] name, so a folder nothing here knows of is compared and
//! keeps the old folder. Contents aren't compared, since playing changes them.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::copy;

/// Never compared: downloaded, rebuilt, logged, or used up by a single start. Each is a path in the data folder or in a
/// game's folder in it, and stands for everything below it.
pub(super) const LEFT_OUT: &[&str] = &[
    // Downloaded.
    "downloads",
    "extensions",
    "modules",
    "bin",
    ".update",
    // Rebuilt, or made again on demand.
    "cache",
    "baseline",
    "baseline-retired",
    "ads",
    "multiplayer",
    "launcher-api",
    "set-aside/replaced-addons",
    "timetrial/ticks",
    "timetrial/integrity",
    // Logged.
    "logs",
    "sessions",
    "test-runs",
    "timetrial/sent",
    "timetrial/rejected",
    // Used up by a single start or launch.
    "tools/launches",
    "tt/inbox",
    "tt/outbox",
    "tt/toast",
    "state/build.json",
    "state/cancel-build",
    "state/dropped-addons.json",
    "state/exe_hash.json",
    "state/fingerprint-hashes.json",
    "state/fingerprint-outputs.json",
    "state/game-link",
    "state/hashes.json",
    "state/hosted-room.json",
    "state/launch.json",
    "state/launch-failed.json",
    "state/launch-stage.txt",
    "state/multiplayer-prints",
    "state/offline",
    "state/ownership-files.json",
    "state/requests",
    "state/room-plugin.json",
    "state/runtime-libs",
    "state/save-notice.json",
    "state/save-source",
    "state/session-env.json",
    "state/vault-notice.json",
];

/// What a session uses up or a start thins out. The comparison that lets a delete begin asks for these; one that
/// resumes a delete does not, since a session may lie between the two.
const USED_UP: &[&str] = &[
    crate::games::f1_25::saves::vault::DIR,
    crate::games::f1_25::saves::backup::DIR,
    "laps",
    "timetrial/outbox",
    "tt/replays",
    "state/journal",
    "state/journal-damaged",
    "state/placed.json",
    "state/recovered.json",
    "state/room-row-ids.json",
    "career-pending.json",
    "applying.json",
];

/// The folders that tell one data folder from another, besides the add-on folders. Any data folder may have the rest.
const TELLING: &[&str] = &[
    "profiles",
    crate::games::f1_25::saves::launcher::DIR,
    "careers",
    "career-backups",
    crate::addons::storage::DIR,
    crate::addons::storage::PROFILES_DIR,
    "addon-data",
    "set-aside",
    "dbedit",
    "tools/workspaces",
    "levels",
    "mod-backups",
    "mp",
];

/// Where a lap goes as it is sent, each time under the same name.
const LAPS: [&str; 4] = ["laps", "timetrial/outbox", "timetrial/sent", "timetrial/rejected"];

/// Requests a profile load takes once, and marks of work in progress.
const ONE_TIME: [&str; 4] = [
    "inject.json",
    "inject.applying.json",
    "remap-checked.json",
    "split.copying",
];

/// What the names of the folders an install, update or removal works in start with. A start finishes or deletes the
/// ones left behind, so a move's new folder may well lack them.
const SWAPS: [&str; 8] = [
    crate::store::swap::OLD_PREFIX,
    crate::store::swap::STAGING_PREFIX,
    crate::store::swap::SCRATCH_PREFIX,
    crate::games::store::folders::LEGACY,
    crate::games::store::folders::REMOVED,
    crate::games::store::folders::STAGING,
    crate::games::store::folders::UNPACK,
    crate::games::store::folders::REPLACED,
];

/// What [`lacking`] found.
pub(super) struct Compared {
    pub(super) missing: Vec<String>,
    /// A start's thinned out saves are all that is left to know the new folder by, and they are not compared.
    pub(super) blind: bool,
}

/// What of `old` has that `new` doesn't, by name: every add-on folder and every file and link, but for [`LEFT_OUT`]
/// and [`passing`] names. A `resumed` delete also leaves out [`USED_UP`], the plain save generations and the files
/// inside add-on folders. An error when either side can't be read. No link is followed.
pub(super) fn lacking(old: &Path, new: &Path, resumed: bool) -> io::Result<Compared> {
    let mut missing = Vec::new();
    let mut known = false;
    let mut thinned = false;

    let games = Path::new(crate::games::store::GAMES_DIR);
    let bases = std::iter::once(PathBuf::new()).chain(
        children(&old.join(games))?
            .into_iter()
            .map(|name| games.join(name))
            .filter(|base| std::fs::symlink_metadata(old.join(base)).is_ok_and(|m| m.is_dir())),
    );
    let mut missing_addons = Vec::new();
    for base in bases {
        let had = addon_folders(&old.join(&base))?;
        let has = addon_folders(&new.join(&base))?;
        known |= !had.is_empty();
        missing_addons.extend(had.difference(&has).map(|name| base.join("addons").join(name)));
    }
    missing.extend(missing_addons.iter().map(|p| p.display().to_string()));

    let has: BTreeSet<PathBuf> = names(new)?.iter().map(|f| migrated(f)).collect();
    for file in names(old)? {
        let (base, rel) = split(&file);
        let addon = rel.starts_with("addons") || rel.starts_with("mods");
        let plain = plain_store(&rel);
        thinned |= plain
            || rel.starts_with(crate::games::f1_25::saves::vault::DIR)
            || rel.starts_with(crate::games::f1_25::saves::backup::DIR);
        if resumed && (addon || used_up(&rel)) {
            continue;
        }
        known |= !plain && TELLING.iter().any(|t| rel.starts_with(t));
        let now = migrated(&file);
        if missing_addons.iter().any(|a| now.starts_with(a)) {
            continue;
        }
        if has.contains(&now) {
            if !addon {
                readable(&old.join(&file))?;
                readable(&new.join(&now))?;
            }
        } else if !sent_or_aged(old, new, &base, &rel) {
            missing.push(file.display().to_string());
        }
    }
    Ok(Compared {
        missing,
        blind: resumed && thinned && !known,
    })
}

/// A file's game folder within the data folder, empty for one outside them, and its path in that.
fn split(file: &Path) -> (PathBuf, PathBuf) {
    let mut parts = file.components();
    if let (Some(games), Some(game)) = (parts.next(), parts.next())
        && games.as_os_str() == crate::games::store::GAMES_DIR
        && parts.clone().next().is_some()
    {
        let base = Path::new(games.as_os_str()).join(game.as_os_str());
        return (base, parts.as_path().to_path_buf());
    }
    (PathBuf::new(), file.to_path_buf())
}

/// An older launcher's add-ons are in `mods`, which this one moves to `addons`.
fn migrated(file: &Path) -> PathBuf {
    let (base, rel) = split(file);
    match rel.strip_prefix("mods") {
        Ok(rest) => base.join("addons").join(rest),
        Err(_) => file.to_path_buf(),
    }
}

/// Whether the file or folder `file` of the data folder is never compared.
fn left_out(file: &Path) -> bool {
    let (_, rel) = split(file);
    copy::lock_file(file)
        || copy::volatile_cache(file)
        || copy::webview_profile(file)
        || file.file_name().is_some_and(passing)
        || LEFT_OUT.iter().any(|l| rel.starts_with(l))
}

/// Whether a name is one of a lock, a log, a file or folder being written or swapped, or a one-time request.
fn passing(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    [".lock", ".log", ".tmp", copy::UNFINISHED]
        .iter()
        .any(|end| name.ends_with(end))
        || SWAPS.iter().any(|p| name.starts_with(p))
        || ONE_TIME.contains(&&*name)
}

fn used_up(rel: &Path) -> bool {
    USED_UP.iter().any(|u| rel.starts_with(u))
        || plain_store(rel)
            && rel
                .components()
                .any(|c| c.as_os_str() == crate::games::f1_25::saves::plain::GENERATIONS)
}

/// Whether a file is in a plain store: one of a Steam or EA account, or of the launcher saves.
fn plain_store(rel: &Path) -> bool {
    use crate::games::f1_25::saves::plain::{DIR, EA_DIR};
    rel.starts_with(DIR)
        || rel.starts_with(crate::games::f1_25::saves::launcher::DIR)
            && rel
                .components()
                .any(|c| c.as_os_str() == DIR || c.as_os_str() == EA_DIR)
}

/// Whether the lap `rel`, which `new` doesn't have where `old` does, is gone for a reason: it was sent on, or it has
/// waited so long that a start deletes it.
fn sent_or_aged(old: &Path, new: &Path, base: &Path, rel: &Path) -> bool {
    let (Some(name), true) = (rel.file_name(), LAPS[..2].iter().any(|l| rel.starts_with(l))) else {
        return false;
    };
    let sent = LAPS
        .iter()
        .any(|l| super::exists(&new.join(base).join(l).join(name)));
    let aged = std::fs::metadata(old.join(base).join(rel))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| SystemTime::now().duration_since(at).ok())
        .is_some_and(|age| age.as_secs() > crate::online::timetrial::queue::OUTBOX_SECS);
    sent || aged
}

/// The files and links below `root` that are compared, by their path from it.
fn names(root: &Path) -> io::Result<BTreeSet<PathBuf>> {
    fn walk(folder: &Path, rel: &Path, out: &mut BTreeSet<PathBuf>) -> io::Result<()> {
        for name in children(folder)? {
            let (path, rel) = (folder.join(&name), rel.join(&name));
            if left_out(&rel) {
                continue;
            }
            let meta = std::fs::symlink_metadata(&path).map_err(|e| named(&path, e))?;
            if meta.is_dir() {
                walk(&path, &rel, out)?;
            } else {
                out.insert(rel);
            }
        }
        Ok(())
    }
    let mut out = BTreeSet::new();
    walk(root, Path::new(""), &mut out)?;
    Ok(out)
}

/// The names in `folder`, none when there is no such folder.
fn children(folder: &Path) -> io::Result<BTreeSet<OsString>> {
    match std::fs::read_dir(folder) {
        Ok(read) => read.map(|e| e.map(|e| e.file_name())).collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(e) => Err(named(folder, e)),
    }
}

/// The add-on folders of the data or game folder `base`, each of which can be listed. An older launcher's add-ons are
/// in `mods`, which this one moves to `addons`.
fn addon_folders(base: &Path) -> io::Result<BTreeSet<OsString>> {
    let mut out = BTreeSet::new();
    for folder in ["addons", "mods"] {
        let folder = base.join(folder);
        for name in children(&folder)? {
            if SWAPS
                .iter()
                .any(|p| name.as_encoded_bytes().starts_with(p.as_bytes()))
            {
                continue;
            }
            let path = folder.join(&name);
            let kind = std::fs::symlink_metadata(&path)
                .map_err(|e| named(&path, e))?
                .file_type();
            if kind.is_dir() {
                children(&path)?;
            }
            if kind.is_dir() || kind.is_symlink() {
                out.insert(name);
            }
        }
    }
    Ok(out)
}

fn readable(file: &Path) -> io::Result<()> {
    // A link is a name like any other here, and is not followed.
    if std::fs::symlink_metadata(file).is_ok_and(|m| m.is_symlink()) {
        return Ok(());
    }
    std::fs::File::open(file).map(drop).map_err(|e| named(file, e))
}

fn named(path: &Path, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{}: {e}", path.display()))
}
