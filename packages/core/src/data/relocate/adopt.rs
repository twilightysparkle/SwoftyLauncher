//! Pointing the launcher at an addons-and-saves folder it found, instead of the
//! empty one it made. The empty folder is set aside, never deleted.
//!
//! [`adopt`] checks the folder and writes a journal; [`recover`](super::recover)
//! does the switch at the next start, before the log opens. A folder inside an
//! install folder is moved out to the default path instead of linked to, so an
//! update can never find the launcher's own folder holding it.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::{
    Error, Journal, Kind, Location, Ops, Recovered, Spot, copy, exists, history, link, spot, within,
};
use crate::platform::process::same_path;

/// What [`adopt`] set up, for the player to read before the restart.
#[derive(Debug, Clone, PartialEq)]
pub struct Adoption {
    pub found: PathBuf,
    pub fresh: Option<PathBuf>,
    pub moves_out: bool,
    pub kept: Vec<String>,
}

pub fn adopt(
    loc: &Location,
    found: &Path,
    installs: &[PathBuf],
    bundled: &[String],
) -> Result<Adoption, Error> {
    if let Some(env) = &loc.env {
        return Err(Error::EnvSet(env.clone()));
    }
    if !found.is_absolute() {
        return Err(Error::NotAbsolute);
    }
    super::refuse_while_pending(&loc.default)?;
    if super::find::looks_like_data(found, bundled).is_none() {
        return Err(Error::NoAddons(found.to_path_buf()));
    }
    let linked = link::target(&loc.default);
    let current = loc.current();
    if same_path(found, &current) || crate::game_folder::copies::same_dir(found, &current) {
        return Err(Error::AlreadyThere(current));
    }
    if within(&loc.default, found) && !same_path(found, &loc.default) {
        return Err(Error::ContainsCurrent(loc.default.clone()));
    }
    if within(found, &loc.default) && !same_path(found, &loc.default) && linked.is_none() {
        return Err(Error::InsideCurrent(loc.default.clone()));
    }
    let moves_out = installs
        .iter()
        .chain(loc.install.iter())
        .any(|root| within(found, root) || same_path(found, root));
    if moves_out && found.parent().is_none() {
        return Err(Error::DriveRoot(found.to_path_buf()));
    }
    let fresh = (linked.is_none() && exists(&loc.default)).then(|| fresh_name(&loc.default));
    let kept = fresh
        .as_ref()
        .map(|_| unmatched(&loc.default, found, bundled))
        .unwrap_or_default();
    Journal {
        from: linked.clone().unwrap_or_else(|| loc.default.clone()),
        to: found.to_path_buf(),
        default: loc.default.clone(),
        linked: linked.is_some(),
        aside: fresh.clone().unwrap_or_else(|| fresh_name(&loc.default)),
        to_existed: false,
        kind: if moves_out { Kind::Relocate } else { Kind::Adopt },
        rename: false,
        synced: true,
        unfinished: false,
    }
    .save()?;
    history::record(&loc.default, &current, "before using a found folder");
    history::record(&loc.default, found, "found folder");
    Ok(Adoption {
        found: found.to_path_buf(),
        fresh,
        moves_out,
        kept,
    })
}

fn unmatched(fresh: &Path, found: &Path, bundled: &[String]) -> Vec<String> {
    let here = super::find::looks_like_data(fresh, bundled);
    let there = super::find::looks_like_data(found, bundled);
    let ids = |f: &Option<super::find::Found>| -> Vec<String> {
        f.as_ref().map(|f| f.names.clone()).unwrap_or_default()
    };
    let there = ids(&there);
    ids(&here).into_iter().filter(|n| !there.contains(n)).collect()
}

pub(super) fn fresh_name(default: &Path) -> PathBuf {
    let name = default
        .file_name()
        .map_or_else(|| "swofty".to_owned(), |n| n.to_string_lossy().into_owned());
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let stamp = crate::diagnostics::send_logs::utc_stamp(secs);
    let base = format!("{name}.fresh-{}", &stamp[..13]);
    std::iter::once(default.with_file_name(&base))
        .chain((2..).map(|i| default.with_file_name(format!("{base}-{i}"))))
        .find(|p| p.symlink_metadata().is_err())
        .unwrap_or_else(|| default.with_file_name(base))
}

pub(super) fn switch(j: &Journal, ops: &Ops) -> Result<Recovered, Error> {
    match j.kind {
        Kind::Relocate => relocate(j, ops),
        _ => point(j, ops),
    }
}

fn clear_default(j: &Journal) -> Result<(), Error> {
    match spot(&j.default) {
        Spot::Folder if !exists(&j.aside) => super::set_aside(j, &j.aside).map(|_| ()),
        // A power cut while the link was made leaves an empty folder where it goes.
        Spot::Folder => std::fs::remove_dir(&j.default)
            .map_err(|e| Error::io(format!("Could not replace {}", j.default.display()), e)),
        Spot::Link(_) => link::remove(&j.default)
            .map_err(|e| Error::io(format!("Could not replace {}", j.default.display()), e)),
        _ => Ok(()),
    }
}

fn restore(j: &Journal, ops: &Ops) {
    if exists(&j.default) {
        return;
    }
    if exists(&j.aside) {
        std::fs::rename(&j.aside, &j.default).ok();
    } else if j.linked && exists(&j.from) {
        (ops.link)(&j.from, &j.default).ok();
    }
}

fn point(j: &Journal, ops: &Ops) -> Result<Recovered, Error> {
    if matches!(spot(&j.default), Spot::Link(t) if same_path(&t, &j.to)) {
        return Ok(done(j));
    }
    if !exists(&j.to) {
        return Err(Error::Io(format!("{} is missing.", j.to.display())));
    }
    clear_default(j)?;
    if let Some(parent) = j.default.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    if let Err(e) = (ops.link)(&j.to, &j.default) {
        restore(j, ops);
        return Err(Error::io(
            format!("Could not point {} to {}", j.default.display(), j.to.display()),
            e,
        ));
    }
    Ok(done(j))
}

fn relocate(j: &Journal, ops: &Ops) -> Result<Recovered, Error> {
    // Once a copy has started, no failure may drop the record: the default folder can be partly filled.
    resume(j, ops).map_err(|e| match e {
        e if !j.unfinished || matches!(e, Error::Unfinished { .. }) => e,
        e => unfinished(j, e.to_string()),
    })
}

fn resume(j: &Journal, ops: &Ops) -> Result<Recovered, Error> {
    if !exists(&j.to) {
        // Only a rename takes the old folder away with the move still recorded and nothing marked. An older launcher
        // marked nothing, so its record can't tell that from a drive unplugged in the middle of a copy.
        if j.synced && !j.unfinished && exists(&j.aside) && matches!(spot(&j.default), Spot::Folder) {
            return Ok(done(j));
        }
        restore(j, ops);
        return Err(unfinished(j, format!("{} can't be reached", j.to.display())));
    }
    let folder = matches!(spot(&j.default), Spot::Folder);
    // With no folder set aside, one that holds copied files is the copy, not the folder to set aside.
    let (copied, used) = if folder && !j.linked && !exists(&j.aside) {
        copy::traces(&j.to, &j.default)
    } else {
        (false, false)
    };
    if !(folder && (j.linked || exists(&j.aside) || copied)) {
        clear_default(j)?;
    }
    if let Some(parent) = j.default.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let moved = if exists(&j.default) {
        None
    } else {
        (ops.rename)(&j.to, &j.default).ok()
    };
    let mut left = None;
    let mut differs = false;
    if used {
        // Filling it could bring back what the player removed since, so both stay as they are.
        left = Some(j.to.clone());
        differs = true;
    } else if moved.is_none() {
        let made = !exists(&j.default);
        // Nothing is ever removed from a default folder that was there, nor is a different file in it replaced: a
        // launcher before this one deleted `to` with the move still recorded, so `to` can be what is left of a folder
        // whose only whole copy is the default one, and that may have been used since.
        let mark = Journal {
            unfinished: true,
            ..j.clone()
        };
        // On disk before the first byte, so a launcher that dies in the copy leaves it said.
        if !j.unfinished
            && let Err(e) = mark.save()
        {
            restore(j, ops);
            return Err(unfinished(j, e.to_string()));
        }
        let never = AtomicBool::new(false);
        let copied = copy::fill(&j.to, &j.default, !j.synced, &never, &mut |_, _| (ops.wrote)())
            .map_err(|e| match e {
                copy::Stop::Cancelled => Error::Io("The move was cancelled.".into()),
                copy::Stop::Io(e) => Error::Io(format!(
                    "Could not copy {} to {}: {e}",
                    j.to.display(),
                    j.default.display()
                )),
            })
            .and_then(|kept| match copy::covers(&j.to, &j.default) {
                Ok(()) if !kept => Ok(()),
                checked => Err(Error::Mismatch {
                    from: j.to.clone(),
                    reason: checked.err().unwrap_or_else(|| "files differ".into()),
                }),
            });
        match copied {
            // The move is over before anything is deleted, so a start cut short from here leaves only a leftover.
            Ok(()) => {
                history::record(&j.default, &j.to, history::OLD_COPY);
                if !j.commit() || (ops.remove)(&j.to).is_err() {
                    left = Some(j.to.clone());
                } else {
                    history::forget(&j.default, &j.to);
                }
            }
            Err(e) if made => {
                if copy::remove(&j.default).is_err() && exists(&j.default) {
                    return Err(unfinished(j, e.to_string()));
                }
                restore(j, ops);
                return Err(Error::Stopped(e.to_string()));
            }
            // The folder in use differs from what is in `to`: both stay.
            Err(Error::Mismatch { .. }) => {
                left = Some(j.to.clone());
                differs = true;
            }
            // The default folder is partly filled and in use by now, so the move stays recorded for the next start.
            Err(e) => return Err(unfinished(j, e.to_string())),
        }
    }
    if let Some(left) = &left {
        history::record(&j.default, left, history::OLD_COPY);
    }
    let mut finished = done(j);
    finished.to = j.default.clone();
    finished.leftover = left;
    finished.differs = differs;
    Ok(finished)
}

fn unfinished(j: &Journal, reason: String) -> Error {
    Error::Unfinished {
        from: j.to.clone(),
        to: j.default.clone(),
        reason,
    }
}

fn done(j: &Journal) -> Recovered {
    j.clear();
    Recovered {
        to: j.to.clone(),
        leftover: None,
        differs: false,
        adopted: true,
    }
}
