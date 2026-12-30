//! Moving the data folder to another place or drive.
//!
//! The new place is recorded the way the installer records it, so the two
//! agree: a link at the default data path (a junction on Windows, a symlink
//! elsewhere) that points at the folder. Nothing is read from anywhere new at
//! startup, and every path the launcher and the CLI use stays the same.
//!
//! A move runs in two parts. [`move_data`] checks the target, writes a journal
//! next to the default folder, then either renames the folder (same volume) or
//! copies it and checks the copy; the old folder is not touched by a copy.
//! [`recover`] does the switch: it brings the copy up to date, links the
//! default path to it and records the old folder for deletion. It runs first
//! thing at startup, when nothing has the old folder open, and it also
//! finishes or undoes a move that a crash cut short. [`finish_delete`] then
//! deletes the old folder once the window is up, and a later start finishes it
//! if the launcher closed first. What recovery does is logged to a file next
//! to the journal and kept for [`take_log`].

mod adopt;
mod copy;
pub mod find;
pub mod history;
pub mod link;
mod trail;

pub use trail::take as take_log;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::data::paths;
use crate::launcher::Progress;
use crate::platform::disk;
use crate::platform::process::same_path;

pub use adopt::{Adoption, adopt};
pub use copy::{Listing, listing, totals};

pub const ENV: &str = paths::ENV;
const FOLDER: &str = if cfg!(windows) { "Swofty" } else { "swofty" };
pub const JOURNAL: &str = "swofty-data-move.json";
pub const PENDING: &str = "swofty-data-delete.json";
pub fn sibling_files(default: &Path) -> [PathBuf; 4] {
    [trail::FILE, JOURNAL, PENDING, history::FILE].map(|name| default.with_file_name(name))
}

const MIN_MARGIN: u64 = 1 << 30;
const STARTUP_TRIES: u32 = 40;
const RETRY_AFTER: Duration = Duration::from_millis(250);
/// How long a start waits for the programs that still use the old folder. The ads' WebView2 ends after the launcher.
const IN_USE_FOR: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 15 });
/// How long it then looks for which ones they are.
const LOOK_FOR_USERS: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("{ENV} sets where your addons and saves are, to {}. Change that variable to move them.", .0.display())]
    EnvSet(PathBuf),
    #[error("Choose a full path.")]
    NotAbsolute,
    #[error("Your addons and saves are already in {}.", .0.display())]
    AlreadyThere(PathBuf),
    #[error("There are no addons and saves to move yet.")]
    NothingToMove,
    #[error("Choose a folder outside {}, where your addons and saves are now.", .0.display())]
    InsideCurrent(PathBuf),
    #[error("Choose a folder that does not contain {}, where your addons and saves are now.", .0.display())]
    ContainsCurrent(PathBuf),
    #[error("Updates cannot install when your addons and saves are inside the launcher folder. Choose a folder outside {}.", .0.display())]
    InsideInstall(PathBuf),
    #[error("Choose a folder that does not contain the launcher folder {}.", .0.display())]
    ContainsInstall(PathBuf),
    #[error("Your addons and saves are in the launcher's own folder, {}. To separate them, run the installer and install to a new, empty folder: it moves only the launcher's files there, and your addons and saves stay where they are.", .0.display())]
    IsInstall(PathBuf),
    #[error("The launcher is installed in {}, inside {}, where your addons and saves are. To separate them, run the installer and install to a new, empty folder outside {}: it moves the launcher there, and your addons and saves stay where they are.", .install.display(), .data.display(), .data.display())]
    HoldsInstall { data: PathBuf, install: PathBuf },
    #[error("Choose a folder outside the F1 25 folder {}.", .0.display())]
    InsideGame(PathBuf),
    #[error("Choose a folder that does not contain the F1 25 folder {}.", .0.display())]
    ContainsGame(PathBuf),
    #[error("{} is not a folder. Choose an empty folder or a new one.", .0.display())]
    NotFolder(PathBuf),
    #[error("{} is not empty. Choose an empty folder or a new one.", .0.display())]
    NotEmpty(PathBuf),
    #[error("The move did not finish: both {} and {} are there, and nothing was deleted. If your addons and saves are missing, they are in {}.", .from.display(), .to.display(), .to.display())]
    BothThere { from: PathBuf, to: PathBuf },
    #[error("Cannot write to {}: {}", .0.display(), .1)]
    NotWritable(PathBuf, String),
    #[error("Not enough free space in {}: it needs {} GB and {} GB is free.", .path.display(), disk::gb(*.need), disk::gb(*.free))]
    NotEnoughSpace { path: PathBuf, need: u64, free: u64 },
    #[error("{} points to {}, which is missing. Reconnect that drive or folder before moving your addons and saves.", .default.display(), .target.display())]
    LinkBroken { default: PathBuf, target: PathBuf },
    #[error("Choose a folder other than {}. It is where the launcher looks for your addons and saves now.", .0.display())]
    IsDefault(PathBuf),
    #[error("The move was cancelled. Your addons and saves stay in {}.", .0.display())]
    Cancelled(PathBuf),
    #[error("The copy does not match: {reason}. Your addons and saves stay in {}.", .from.display())]
    Mismatch { from: PathBuf, reason: String },
    #[error("{} is a whole drive. Choose a folder on it.", .0.display())]
    DriveRoot(PathBuf),
    #[error("{} does not hold any addons of yours.", .0.display())]
    NoAddons(PathBuf),
    #[error("Could not rename {}: {error} {}", .folder.display(), what_to_close(.programs))]
    InUse {
        folder: PathBuf,
        programs: Vec<String>,
        error: String,
    },
    #[error("{0}")]
    Io(String),
    /// Like [`Error::Io`], but trying again would not help.
    #[error("{0}")]
    Stopped(String),
    #[error("{reason}. Nothing was deleted from {}, and some of your addons and saves may still be only there. Fix that and restart Swofty Launcher to finish copying them to {}.", .from.display(), .to.display())]
    Unfinished {
        from: PathBuf,
        to: PathBuf,
        reason: String,
    },
}

fn what_to_close(programs: &[String]) -> String {
    match programs {
        [] => "Another program uses a file or folder in it. Close programs, File Explorer windows and terminals that \
               are open there, then try again."
            .to_owned(),
        all => format!(
            "These programs use files or folders in it: {}. Close them, then try again.",
            all.join(", ")
        ),
    }
}

impl Error {
    fn io(what: impl std::fmt::Display, e: impl std::fmt::Display) -> Self {
        Self::Io(format!("{what}: {e}"))
    }

    fn retryable(&self) -> bool {
        matches!(self, Self::Io(_) | Self::Mismatch { .. })
    }
}

/// Where the launcher keeps its data now, and what the target must stay clear of.
#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    pub default: PathBuf,
    pub env: Option<PathBuf>,
    pub install: Option<PathBuf>,
    pub games: Vec<PathBuf>,
}

impl Location {
    pub fn find(install: Option<PathBuf>, games: Vec<PathBuf>) -> Self {
        Self {
            default: paths::platform_data_dir(),
            env: std::env::var_os(ENV).filter(|v| !v.is_empty()).map(PathBuf::from),
            install,
            games,
        }
    }

    pub fn current(&self) -> PathBuf {
        self.env
            .clone()
            .or_else(|| link::target(&self.default))
            .unwrap_or_else(|| self.default.clone())
    }
}

/// The filesystem and the volume checks a move uses, replaceable in tests.
pub struct Ops {
    pub rename: fn(&Path, &Path) -> std::io::Result<()>,
    pub free: fn(&Path) -> Option<u64>,
    pub same_volume: fn(&Path, &Path) -> bool,
    pub link: fn(&Path, &Path) -> std::io::Result<()>,
    pub remove: fn(&Path) -> std::io::Result<()>,
    /// Called as a resumed move writes.
    pub wrote: fn(),
}

impl Ops {
    pub fn system() -> Self {
        Self {
            rename: |a, b| std::fs::rename(a, b),
            free: disk::free_space,
            same_volume: |a, b| matches!((disk::volume(a), disk::volume(b)), (Some(a), Some(b)) if a == b),
            link: link::create,
            remove: copy::remove,
            wrote: || {},
        }
    }
}

/// A checked move, ready to run.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub from: PathBuf,
    pub to: PathBuf,
    pub default: PathBuf,
    pub linked: bool,
    pub bytes: u64,
    pub files: usize,
    pub free: Option<u64>,
    pub same_volume: bool,
    to_existed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Renamed,
    Copied,
}

/// What [`move_data`] did. A copy is not switched until [`recover`] runs, at the next start.
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    pub method: Method,
    pub switched: bool,
    pub leftover: Option<PathBuf>,
}

/// A move that [`recover`] finished.
#[derive(Debug, Clone, PartialEq)]
pub struct Recovered {
    pub to: PathBuf,
    pub leftover: Option<PathBuf>,
    /// The leftover holds files that differ from the ones in use, or that those lack.
    pub differs: bool,
    pub adopted: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
enum Kind {
    #[default]
    Move,
    Adopt,
    Relocate,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Journal {
    from: PathBuf,
    to: PathBuf,
    default: PathBuf,
    linked: bool,
    aside: PathBuf,
    to_existed: bool,
    #[serde(default)]
    kind: Kind,
    /// Nothing is copied: the folder is renamed to `to`, once nothing in it is open. Recorded before the rename, so what
    /// is at the old place after it is never taken for the data folder.
    #[serde(default)]
    rename: bool,
    /// Written by a launcher that has every copied file on disk before stamping it.
    #[serde(default)]
    synced: bool,
    /// The default folder was left partly filled, so it is not all there is to have without `to`.
    #[serde(default)]
    unfinished: bool,
}

impl Journal {
    fn path(default: &Path) -> PathBuf {
        default.with_file_name(JOURNAL)
    }

    fn save(&self) -> Result<(), Error> {
        crate::write_json(&Self::path(&self.default), self)
            .map_err(|e| Error::io("Could not record the move", e))
    }

    fn clear(&self) {
        std::fs::remove_file(Self::path(&self.default)).ok();
    }

    /// [`Journal::clear`], and on disk before this returns. False when the record is still there.
    fn commit(&self) -> bool {
        self.clear();
        let path = Self::path(&self.default);
        // Windows keeps the order of these changes in its own log.
        #[cfg(unix)]
        if let Some(parent) = path.parent() {
            std::fs::File::open(parent).and_then(|d| d.sync_all()).ok();
        }
        !path.exists()
    }
}

/// Whether a move that was started has not finished at `default`.
pub fn journal_pending(default: &Path) -> bool {
    Journal::path(default).exists()
}

/// A new move would overwrite the record of one that is not finished.
fn refuse_while_pending(default: &Path) -> Result<(), Error> {
    if journal_pending(default) {
        return Err(Error::Io(
            "A move of your addons and saves is not finished. Restart Swofty Launcher to finish it.".into(),
        ));
    }
    Ok(())
}

pub(crate) fn resolved(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut at = path;
    loop {
        if let Ok(real) = std::fs::canonicalize(at) {
            return rest.iter().rev().fold(real, |p, part| p.join(part));
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                at = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// `path` with every link followed, written the way File Explorer shows it.
pub fn real_path(path: &Path) -> PathBuf {
    let real = resolved(path);
    let Some(text) = real.to_str() else {
        return real;
    };
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{share}"))
    } else if let Some(plain) = text.strip_prefix(r"\\?\") {
        PathBuf::from(plain)
    } else {
        real
    }
}

fn within(inner: &Path, outer: &Path) -> bool {
    let outer = resolved(outer);
    resolved(inner).ancestors().any(|a| same_path(a, &outer))
}

fn vacant(to: &Path) -> Result<bool, Error> {
    let Ok(meta) = to.symlink_metadata() else {
        return Ok(false);
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(Error::NotFolder(to.to_path_buf()));
    }
    match std::fs::read_dir(to).map(|mut d| d.next().is_none()) {
        Ok(true) => Ok(true),
        Ok(false) => Err(Error::NotEmpty(to.to_path_buf())),
        Err(e) => Err(Error::NotWritable(to.to_path_buf(), e.to_string())),
    }
}

fn writable(to: &Path) -> Result<(), Error> {
    let made = to
        .ancestors()
        .take_while(|a| !a.exists())
        .last()
        .map(Path::to_path_buf);
    let fail = |e: std::io::Error| Error::NotWritable(to.to_path_buf(), e.to_string());
    std::fs::create_dir_all(to).map_err(fail)?;
    let probe = to.join(format!(".swofty-write-test-{}", std::process::id()));
    let wrote = std::fs::write(&probe, b"").map_err(fail);
    std::fs::remove_file(&probe).ok();
    if let Some(made) = made {
        std::fs::remove_dir_all(made).ok();
    }
    wrote
}

/// The data folder for a folder the player picked: the folder itself when it is
/// new, empty or already called Swofty, else a Swofty folder inside it.
pub fn choose(picked: &Path) -> PathBuf {
    let empty = std::fs::read_dir(picked).is_ok_and(|mut d| d.next().is_none());
    let named = picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case(FOLDER));
    if empty || named || !picked.exists() {
        picked.to_path_buf()
    } else {
        picked.join(FOLDER)
    }
}

/// Checks that the data folder can move to `to`, and measures what moving it takes.
pub fn plan(loc: &Location, to: &Path, ops: &Ops) -> Result<Plan, Error> {
    if let Some(env) = &loc.env {
        return Err(Error::EnvSet(env.clone()));
    }
    refuse_while_pending(&loc.default)?;
    if !to.is_absolute() {
        return Err(Error::NotAbsolute);
    }
    if to.parent().is_none() {
        return Err(Error::DriveRoot(to.to_path_buf()));
    }
    let linked = link::target(&loc.default);
    if let Some(target) = &linked
        && !target.exists()
    {
        return Err(Error::LinkBroken {
            default: loc.default.clone(),
            target: target.clone(),
        });
    }
    if linked.is_some() && same_path(to, &loc.default) {
        return Err(Error::IsDefault(loc.default.clone()));
    }
    let from = linked.clone().unwrap_or_else(|| loc.default.clone());
    if same_path(to, &from) || crate::game_folder::copies::same_dir(to, &from) {
        return Err(Error::AlreadyThere(from));
    }
    if from.symlink_metadata().is_err() {
        return Err(Error::NothingToMove);
    }
    if let Some(install) = &loc.install
        && within(install, &from)
    {
        let data = real_path(&from);
        let install = real_path(install);
        return Err(if same_path(&install, &data) {
            Error::IsInstall(data)
        } else {
            Error::HoldsInstall { data, install }
        });
    }
    if within(to, &from) {
        return Err(Error::InsideCurrent(from));
    }
    if within(to, &loc.default) {
        return Err(Error::InsideCurrent(loc.default.clone()));
    }
    if within(&from, to) {
        return Err(Error::ContainsCurrent(from));
    }
    if within(&loc.default, to) {
        return Err(Error::ContainsCurrent(loc.default.clone()));
    }
    if let Some(install) = &loc.install {
        if within(to, install) {
            return Err(Error::InsideInstall(install.clone()));
        }
        if within(install, to) {
            return Err(Error::ContainsInstall(install.clone()));
        }
    }
    for game in &loc.games {
        if within(to, game) {
            return Err(Error::InsideGame(game.clone()));
        }
        if within(game, to) {
            return Err(Error::ContainsGame(game.clone()));
        }
    }
    let to_existed = vacant(to)?;
    writable(to)?;
    if !to_existed {
        std::fs::remove_dir(to).ok();
    }
    let list = listing(&from).map_err(|e| Error::io(format!("Could not read {}", from.display()), e))?;
    let (bytes, files) = totals(&list);
    let same_volume = (ops.same_volume)(&from, to);
    let free = (ops.free)(to);
    if !same_volume {
        room_for(bytes, free, to)?;
    }
    Ok(Plan {
        from,
        to: to.to_path_buf(),
        default: loc.default.clone(),
        linked: linked.is_some(),
        bytes,
        files,
        free,
        same_volume,
        to_existed,
    })
}

fn aside(default: &Path) -> PathBuf {
    let name = default
        .file_name()
        .map_or_else(|| "swofty".to_owned(), |n| n.to_string_lossy().into_owned());
    (1..)
        .map(|i| match i {
            1 => default.with_file_name(format!("{name}.old")),
            i => default.with_file_name(format!("{name}.old-{i}")),
        })
        .find(|p| p.symlink_metadata().is_err())
        .unwrap_or_else(|| default.with_file_name(format!("{name}.old")))
}

/// Moves the data folder as `plan` says. A rename finishes the move; a copy
/// leaves it for [`recover`], and until then nothing has changed for the
/// launcher. On any failure or cancel the old folder is as it was and the
/// partial copy is gone.
pub fn move_data(
    plan: &Plan,
    ops: &Ops,
    progress: &dyn Progress,
    cancel: &AtomicBool,
) -> Result<Moved, Error> {
    refuse_while_pending(&plan.default)?;
    let mut journal = Journal {
        from: plan.from.clone(),
        to: plan.to.clone(),
        default: plan.default.clone(),
        linked: plan.linked,
        aside: aside(&plan.default),
        to_existed: plan.to_existed,
        kind: Kind::Move,
        rename: plan.same_volume,
        synced: true,
        unfinished: false,
    };
    journal.save()?;
    history::record(&plan.default, &plan.from, "moved the data folder");
    if plan.same_volume {
        match rename_to_target(&journal, ops) {
            Ok(()) => {
                progress.report(1.0, "");
                return match finish(&journal, ops, 1) {
                    Ok(done) => Ok(Moved {
                        method: Method::Renamed,
                        switched: true,
                        leftover: done.leftover,
                    }),
                    Err(e) => {
                        abort(&journal, ops);
                        Err(e)
                    }
                };
            }
            // Most often this launcher itself, so the next one renames it. A copy would need the room for all of it.
            Err(e) if copy::in_use(&e) => {
                progress.report(1.0, "");
                return Ok(Moved {
                    method: Method::Renamed,
                    switched: false,
                    leftover: None,
                });
            }
            Err(_) => {}
        }
        if let Err(e) = room_for(plan.bytes, plan.free, &plan.to) {
            journal.clear();
            return Err(e);
        }
        journal.rename = false;
        journal.save().inspect_err(|_| journal.clear())?;
    }
    progress.report(0.0, "");
    let total = plan.bytes.max(1) as f32;
    let mut done = 0u64;
    let copied = copy::sync(&plan.from, &plan.to, cancel, &mut |rel, n| {
        done += n;
        progress.report((done as f32 / total).min(1.0), &rel.display().to_string());
    });
    let failed = match copied {
        Ok(()) => copy::verify(&plan.from, &plan.to)
            .err()
            .map(|reason| Error::Mismatch {
                from: plan.from.clone(),
                reason,
            }),
        Err(copy::Stop::Cancelled) => Some(Error::Cancelled(plan.from.clone())),
        Err(copy::Stop::Io(e)) => Some(Error::Io(format!(
            "Could not copy {} to {}: {e}. Your addons and saves stay in {}.",
            plan.from.display(),
            plan.to.display(),
            plan.from.display()
        ))),
    };
    match failed {
        None => Ok(Moved {
            method: Method::Copied,
            switched: false,
            leftover: None,
        }),
        Some(e) => {
            abort(&journal, ops);
            Err(e)
        }
    }
}

fn rename_to_target(j: &Journal, ops: &Ops) -> std::io::Result<()> {
    if j.to_existed && exists(&j.to) {
        std::fs::remove_dir(&j.to)?;
    }
    if let Some(parent) = j.to.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    (ops.rename)(&j.from, &j.to).inspect_err(|_| {
        if j.to_existed {
            std::fs::create_dir(&j.to).ok();
        }
    })
}

/// Whether a copy of `bytes` fits where `free` are left, with a margin.
fn room_for(bytes: u64, free: Option<u64>, to: &Path) -> Result<(), Error> {
    let need = bytes + MIN_MARGIN.max(bytes / 20);
    match free {
        Some(free) if free < need => Err(Error::NotEnoughSpace {
            path: to.to_path_buf(),
            need,
            free,
        }),
        _ => Ok(()),
    }
}

enum Spot {
    Missing,
    Link(PathBuf),
    Folder,
}

fn spot(path: &Path) -> Spot {
    match link::target(path) {
        Some(t) => Spot::Link(t),
        None if path.symlink_metadata().is_ok() => Spot::Folder,
        None => Spot::Missing,
    }
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Whether there is something in the folder `path`.
fn holds(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok_and(|mut d| d.next().is_some())
}

/// Removes the empty folder a power cut leaves at the default place: a junction is a plain folder until its target is
/// set. An empty data folder stays when nothing of it is anywhere else.
fn remove_stray(j: &Journal) {
    let elsewhere = j.linked || exists(&j.aside) || holds(&j.to);
    if elsewhere && matches!(spot(&j.default), Spot::Folder) && std::fs::remove_dir(&j.default).is_ok() {
        trail::note(
            &j.default,
            "data move: removed an empty folder where the link goes, left by a start that was cut short",
        );
    }
}

/// The old folder, wherever the move has got to. A folder at the default place isn't it when the default was a link, or
/// once the old one is aside.
fn old_folder(j: &Journal) -> Option<PathBuf> {
    if j.linked {
        exists(&j.from).then(|| j.from.clone())
    } else if exists(&j.aside) {
        Some(j.aside.clone())
    } else {
        matches!(spot(&j.default), Spot::Folder).then(|| j.default.clone())
    }
}

/// The steps from "data is in the old place" to "the default path links to the
/// new one", read from what is on disk so they can start anywhere.
fn finish(j: &Journal, ops: &Ops, tries: u32) -> Result<Recovered, Error> {
    let mut last = None;
    for attempt in 0..tries {
        if attempt > 0 {
            std::thread::sleep(RETRY_AFTER);
        }
        match switch(j, ops) {
            Ok(done) => return Ok(done),
            Err(e) if e.retryable() => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| Error::Io("The move did not finish.".into())))
}

fn switch(j: &Journal, ops: &Ops) -> Result<Recovered, Error> {
    if j.kind != Kind::Move {
        return adopt::switch(j, ops);
    }
    if matches!(spot(&j.default), Spot::Link(t) if same_path(&t, &j.to)) {
        return Ok(cleanup(j));
    }
    remove_stray(j);
    if j.rename && exists(&j.from) {
        // It was empty when the move was planned, so either it isn't the launcher's, or the folder is there already and
        // something made the old one again. The launcher opens that one, so it has to be able to find the other.
        if holds(&j.to) {
            history::record(&j.default, &j.to, "a move that found both folders");
            return Err(Error::BothThere {
                from: j.from.clone(),
                to: j.to.clone(),
            });
        }
        trail::timed(&j.default, "renaming the folder", || {
            once_free(&j.from, || rename_to_target(j, ops))
        })?;
    }
    // A rename has nothing to copy, whatever is at the old place by now.
    let source = if j.rename { None } else { old_folder(j) };
    match &source {
        Some(source) => bring_up_to_date(j, source)?,
        None if exists(&j.to) => {}
        None => return Err(Error::Io("The folder to move is missing.".into())),
    }
    match spot(&j.default) {
        Spot::Folder if source.as_ref() == Some(&j.default) => {
            let waited = trail::timed(&j.default, "setting the old folder aside", || {
                set_aside(j, &j.aside)
            })?;
            // A program may have written to the folder since the check. None has it open any more, so this is the last
            // of it.
            let late = bring_changes(j, &j.aside)?;
            if waited || late {
                check_copy(j, &j.aside)?;
            }
        }
        // Not the old folder, so nothing in it goes to the new one. It is kept beside the default place.
        Spot::Folder => {
            let kept = aside(&j.default);
            set_aside(j, &kept)?;
            trail::note(
                &j.default,
                &format!("data move: kept another folder found there as {}", kept.display()),
            );
        }
        Spot::Link(_) => trail::timed(&j.default, "removing the old link", || {
            link::remove(&j.default)
                .map_err(|e| Error::io(format!("Could not replace {}", j.default.display()), e))
        })?,
        Spot::Missing => {}
    }
    if let Some(parent) = j.default.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let linked = trail::timed(&j.default, "linking the default folder to the new one", || {
        (ops.link)(&j.to, &j.default).map_err(|e| {
            Error::io(
                format!("Could not point {} to {}", j.default.display(), j.to.display()),
                e,
            )
        })
    });
    if let Err(e) = linked {
        undo_switch(j, ops, source.is_some());
        return Err(e);
    }
    Ok(cleanup(j))
}

fn bring_up_to_date(j: &Journal, source: &Path) -> Result<(), Error> {
    bring_changes(j, source)?;
    check_copy(j, source)
}

/// Copies what `source` has that the copy hasn't, and removes what `source` no longer has. True when it copied
/// something.
fn bring_changes(j: &Journal, source: &Path) -> Result<bool, Error> {
    if !holds(source) && holds(&j.to) {
        return Err(Error::Io(format!(
            "{} is empty, but its copy {} isn't. Nothing was deleted.",
            source.display(),
            j.to.display()
        )));
    }
    let never = AtomicBool::new(false);
    let mut copied = false;
    trail::timed(&j.default, "bringing the copy up to date", || {
        copy::sync(source, &j.to, &never, &mut |_, _| copied = true).map_err(|e| match e {
            copy::Stop::Cancelled => Error::Io("The move was cancelled.".into()),
            copy::Stop::Io(e) => Error::Io(format!(
                "Could not copy {} to {}: {e}",
                source.display(),
                j.to.display()
            )),
        })
    })?;
    Ok(copied)
}

fn check_copy(j: &Journal, source: &Path) -> Result<(), Error> {
    trail::timed(&j.default, "checking the copy", || {
        let mismatch = |reason| Error::Mismatch {
            from: source.to_path_buf(),
            reason,
        };
        if j.synced {
            copy::verify(source, &j.to).map_err(mismatch)
        } else {
            copy::verify_fully(source, &j.to).map_err(|reason| Error::Stopped(mismatch(reason).to_string()))
        }
    })
}

/// Renames the default folder to `aside` [`once_free`].
fn set_aside(j: &Journal, aside: &Path) -> Result<bool, Error> {
    once_free(&j.default, || std::fs::rename(&j.default, aside))
}

/// Renames `folder` with `rename`, once the programs that use it are done: Windows refuses to while one has a file in
/// it open or works in a folder of it. True when it had to wait.
fn once_free(folder: &Path, rename: impl Fn() -> std::io::Result<()>) -> Result<bool, Error> {
    let began = std::time::Instant::now();
    let mut waited = false;
    loop {
        let e = match rename() {
            Ok(()) => return Ok(waited),
            Err(e) => e,
        };
        if !copy::in_use(&e) {
            return Err(Error::io(format!("Could not rename {}", folder.display()), e));
        }
        if began.elapsed() >= IN_USE_FOR {
            return Err(Error::InUse {
                folder: folder.to_path_buf(),
                programs: crate::platform::process::using(folder, LOOK_FOR_USERS),
                error: e.to_string(),
            });
        }
        waited = true;
        std::thread::sleep(RETRY_AFTER);
    }
}

fn undo_switch(j: &Journal, ops: &Ops, kept_old: bool) {
    if exists(&j.default) {
        return;
    }
    if j.linked {
        if kept_old {
            (ops.link)(&j.from, &j.default).ok();
        }
    } else if exists(&j.aside) {
        std::fs::rename(&j.aside, &j.default).ok();
    }
}

fn cleanup(j: &Journal) -> Recovered {
    let old = if j.linked { &j.from } else { &j.aside };
    // A rename leaves no old folder.
    let leftover = if !j.rename && exists(old) && !same_path(old, &j.to) {
        let pending = Pending {
            old: old.clone(),
            to: j.to.clone(),
            default: j.default.clone(),
        };
        match pending.save() {
            Ok(()) => {
                trail::note(
                    &j.default,
                    &format!(
                        "data move: old folder {} will be deleted after startup",
                        old.display()
                    ),
                );
                None
            }
            Err(e) => {
                trail::note(
                    &j.default,
                    &format!("data move: {e}; the old folder {} stays", old.display()),
                );
                Some(old.clone())
            }
        }
    } else {
        None
    };
    j.clear();
    Recovered {
        to: j.to.clone(),
        leftover,
        differs: false,
        adopted: false,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Pending {
    old: PathBuf,
    to: PathBuf,
    default: PathBuf,
}

impl Pending {
    fn path(default: &Path) -> PathBuf {
        default.with_file_name(PENDING)
    }

    fn save(&self) -> Result<(), Error> {
        crate::write_json(&Self::path(&self.default), self)
            .map_err(|e| Error::io("Could not record the old folder to delete", e))
    }

    fn safe(&self) -> bool {
        matches!(spot(&self.default), Spot::Link(t) if same_path(&t, &self.to))
            && !same_path(&self.old, &self.to)
            && !same_path(&self.old, &self.default)
            && !within(&self.to, &self.old)
            && !within(&self.default, &self.old)
    }
}

/// Whether an old data folder is waiting to be deleted after a move.
pub fn delete_pending(default: &Path) -> bool {
    Pending::path(default).exists()
}

/// Deletes the old data folder a finished move left behind. `None` when nothing
/// is waiting, `Some(None)` when it is gone, `Some(Some(old))` when it could not
/// be deleted. The record stays until the folder is gone, so a launcher that
/// closes part way finishes it at the next start. Never deletes the new folder.
pub fn finish_delete(default: &Path) -> Option<Option<PathBuf>> {
    // A move still recorded could copy from the old folder again, and take what is deleted here for deleted by the player.
    if journal_pending(default) {
        return None;
    }
    let path = Pending::path(default);
    let text = std::fs::read_to_string(&path).ok()?;
    let Ok(pending) = serde_json::from_str::<Pending>(&text) else {
        std::fs::remove_file(&path).ok();
        return Some(None);
    };
    if !pending.safe() {
        trail::note(
            default,
            &format!(
                "data move: not deleting {}, it is not safe to",
                pending.old.display()
            ),
        );
        std::fs::remove_file(&path).ok();
        return Some(None);
    }
    if !exists(&pending.old) {
        std::fs::remove_file(&path).ok();
        return Some(None);
    }
    let what = format!("deleting the old folder {}", pending.old.display());
    match trail::timed(default, &what, || copy::remove(&pending.old)) {
        Ok(()) => {
            std::fs::remove_file(&path).ok();
            Some(None)
        }
        Err(_) => Some(Some(pending.old)),
    }
}

/// [`finish_delete`] for the platform's default data folder.
pub fn finish_delete_at_start() -> Option<Option<PathBuf>> {
    finish_delete(&paths::platform_data_dir())
}

/// Puts everything back as it was before the move and removes the partial copy.
fn abort(j: &Journal, ops: &Ops) {
    if j.kind != Kind::Move {
        j.clear();
        return;
    }
    remove_stray(j);
    if !j.linked && exists(&j.aside) && exists(&j.default) {
        std::fs::rename(&j.default, aside(&j.default)).ok();
    }
    if !j.linked && !exists(&j.default) {
        if exists(&j.aside) {
            std::fs::rename(&j.aside, &j.default).ok();
        } else if exists(&j.to) && std::fs::rename(&j.to, &j.default).is_ok() && j.to_existed {
            std::fs::create_dir(&j.to).ok();
        }
    }
    if j.linked {
        if !exists(&j.from) && exists(&j.to) && std::fs::rename(&j.to, &j.from).is_ok() && j.to_existed {
            std::fs::create_dir(&j.to).ok();
        }
        if exists(&j.from) && !matches!(spot(&j.default), Spot::Link(t) if same_path(&t, &j.from)) {
            if exists(&j.default) && link::remove(&j.default).is_err() {
                std::fs::rename(&j.default, aside(&j.default)).ok();
            }
            (ops.link)(&j.from, &j.default).ok();
        }
    }
    let back = if j.linked { &j.from } else { &j.default };
    let old_intact = old_folder(j).is_some_and(|old| old == *back && (holds(&old) || !holds(&j.to)));
    // A rename copied nothing: what is in `to` is the folder itself, or isn't the launcher's.
    if !j.rename && old_intact && exists(&j.to) {
        if j.to_existed {
            copy::empty(&j.to).ok();
        } else {
            copy::remove(&j.to).ok();
        }
    }
    j.clear();
}

/// Finishes or undoes a move that was started and not switched: because the
/// launcher restarted after a copy, or crashed part way. `None` when no move is
/// waiting. Call it before anything opens a file in the data folder.
pub fn recover(default: &Path, ops: &Ops) -> Option<Result<Recovered, Error>> {
    recover_trying(default, ops, STARTUP_TRIES)
}

/// [`recover`], trying the switch `tries` times.
fn recover_trying(default: &Path, ops: &Ops, tries: u32) -> Option<Result<Recovered, Error>> {
    let path = Journal::path(default);
    let text = std::fs::read_to_string(&path).ok()?;
    let journal: Journal = match serde_json::from_str(&text) {
        Ok(j) => j,
        Err(e) => {
            std::fs::remove_file(&path).ok();
            trail::note(default, &format!("data move: ignored an unreadable journal: {e}"));
            return Some(Err(Error::io("Ignored an unreadable data folder move", e)));
        }
    };
    trail::note(
        default,
        &format!(
            "data move: finishing a move pending from {} to {}",
            journal.from.display(),
            journal.to.display()
        ),
    );
    let began = std::time::Instant::now();
    Some(match finish(&journal, ops, tries) {
        Ok(done) => {
            trail::note(
                default,
                &format!(
                    "data move: switched to {} in {:.1} s",
                    done.to.display(),
                    began.elapsed().as_secs_f32()
                ),
            );
            Ok(done)
        }
        Err(e @ Error::Unfinished { .. }) => {
            trail::note(default, &format!("data move: not finished yet: {e}"));
            Err(e)
        }
        Err(e) => {
            trail::note(
                default,
                &format!("data move: could not finish, putting everything back: {e}"),
            );
            abort(&journal, ops);
            Err(e)
        }
    })
}

/// Drops the record of a move that can't finish. Both folders stay as they are; the old one stays one the finder
/// can offer.
pub fn give_up(default: &Path) -> Result<(), Error> {
    let text = std::fs::read_to_string(Journal::path(default))
        .map_err(|e| Error::io("Could not read the record of the move", e))?;
    let journal: Journal =
        serde_json::from_str(&text).map_err(|e| Error::io("Could not read the record of the move", e))?;
    history::record(default, &journal.to, "kept when a move was given up");
    if !journal.commit() {
        return Err(Error::Io("Could not remove the record of the move.".into()));
    }
    trail::note(
        default,
        &format!("data move: given up, {} stays", journal.to.display()),
    );
    Ok(())
}

/// What the startup recovery reported, for the shell to show once.
pub fn startup() -> &'static std::sync::OnceLock<Option<Result<Recovered, Error>>> {
    static RESULT: std::sync::OnceLock<Option<Result<Recovered, Error>>> = std::sync::OnceLock::new();
    &RESULT
}

/// Runs [`recover`] once for the platform's default data folder and keeps the result.
pub fn recover_at_start() {
    startup().get_or_init(|| {
        let default = paths::platform_data_dir();
        if journal_pending(&default) {
            step_out_of(&default);
        }
        recover(&default, &Ops::system())
    });
}

/// Makes this process work beside `default` when it was started in it, since it would keep the folder from being
/// renamed itself.
fn step_out_of(default: &Path) {
    if let Some(parent) = default.parent()
        && std::env::current_dir().is_ok_and(|now| within(&now, default))
    {
        std::env::set_current_dir(parent).ok();
    }
}

#[cfg(test)]
mod tests;
