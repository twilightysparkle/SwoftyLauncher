//! Rolling a game folder back to its baseline from the journals of earlier installs, and which of them a
//! later build stranded.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::files::drop_partial;
use super::wine_override::remove_override;
use super::{Drift, Installer, RolledBack};
use crate::diagnostics::phases;
use crate::game_folder::baseline::Hashes;
use crate::game_folder::journal::{Journal, Op, State};
use crate::game_folder::placed::{self, Placed};
use crate::parallel::{DELETING, over_files};
use crate::stdlib::careers;
use crate::{Result, addons::storage as addon_storage, io_err, with_retry};

/// Deletes the files `j` created in `game` that still hold what it wrote, on several threads, and says for each entry
/// whether its file is gone. `hashes` tells without reading any: a file it doesn't know, one that holds something else
/// and one that can't be deleted now stay for the rollback, which goes over what is left one by one. A rollback cut
/// short here is done again from the journal, which takes a file that is gone for rolled back.
fn delete_created(game: &Path, j: &Journal, hashes: &Hashes) -> Vec<bool> {
    over_files(&j.entries, DELETING, |e| {
        if e.op != Op::CreateFile || e.after.is_none() {
            return false;
        }
        let path = game.join(&e.path);
        if hashes.known(&path) != e.after {
            return false;
        }
        drop_partial(&path);
        crate::remove_placed(&path).is_ok()
    })
}

impl<'a> Installer<'a> {
    pub fn recover(&self) -> Result<Vec<Drift>> {
        Ok(self.roll_back(false)?.into_iter().flat_map(|r| r.drift).collect())
    }

    /// Roll back every open journal, or only the ones a `swofty run` session
    /// opened, oldest first.
    pub fn roll_back(&self, sessions_only: bool) -> Result<Vec<RolledBack>> {
        self.roll_back_preserving(sessions_only, false)
    }

    pub(crate) fn roll_back_preserving(
        &self,
        sessions_only: bool,
        keep_retained: bool,
    ) -> Result<Vec<RolledBack>> {
        let mut hashes = phases::time("rollback.hashes_load", || Hashes::load(self.data));
        let out = self.roll_back_with(sessions_only, keep_retained, &mut hashes);
        phases::time("rollback.hashes_save", || hashes.save());
        out
    }

    pub(super) fn roll_back_with(
        &self,
        sessions_only: bool,
        keep_retained: bool,
        hashes: &mut Hashes,
    ) -> Result<Vec<RolledBack>> {
        let mut out = Vec::new();
        for j in Journal::open(self.data)? {
            if (sessions_only && !j.session)
                || (keep_retained && j.retained_build.is_some() && self.owns_session(&j))
            {
                continue;
            }
            let (id, profile, session) = (j.id.clone(), j.profile.clone(), j.session);
            let changes = j.entries.len();
            let (drift, kept) = self.rollback(j, hashes)?;
            out.push(RolledBack {
                id,
                profile,
                session,
                changes,
                drift,
                kept,
            });
        }
        if Journal::open(self.data)?.is_empty() {
            crate::game_folder::recovery::release_owner(self.data, &self.game.dir)?;
        }
        Ok(out)
    }

    /// A journal written for a game folder that no longer has the game, as
    /// after Steam moved the library or the game was reinstalled elsewhere.
    /// Only the files here that still hold exactly what it wrote are its to
    /// roll back; the rest stay and are reported.
    pub(super) fn stranded(&self, j: &Journal) -> bool {
        j.game.as_deref().is_some_and(|was| {
            !was.join(crate::GAME_EXE).is_file() && !crate::game_folder::copies::same_dir(was, &self.game.dir)
        })
    }

    pub(super) fn save_session_changes(&self, j: &Journal) -> Result<Vec<String>> {
        let ids = addon_storage::ids(j.entries.iter().map(|e| e.path.as_str()));
        let started = std::time::Instant::now();
        let kept = self.keep_storage(&ids, std::slice::from_ref(j))?;
        for id in &ids {
            addon_storage::save_current(self.data, id)?;
        }
        phases::record("rollback.storage", started.elapsed());
        phases::time("rollback.careers", || {
            careers::sync(self.data, Some(&self.game.dir), Some(&j.profile)).ok();
            careers::keep(self.data, &self.game.dir).ok();
            if j.session {
                let log = crate::diagnostics::known_problems::read_capped(
                    &self.game.dir.join(crate::session::LOADER_LOG),
                )
                .unwrap_or_default();
                careers::record_session(self.data, &j.profile, &log, || {
                    crate::build::stock_max_ids(self.data, self.game)
                })
                .ok();
            }
        });
        Ok(kept)
    }

    pub(super) fn rollback(&self, j: Journal, hashes: &mut Hashes) -> Result<(Vec<Drift>, Vec<String>)> {
        let kept = self.save_session_changes(&j)?;
        let started = std::time::Instant::now();
        let mut report = Vec::new();
        let stranded = self.stranded(&j);
        let same_build = j.build_id == self.game.identity.build_id;
        let left = |path: &str| {
            if stranded {
                Drift::Stranded(path.to_owned())
            } else {
                Drift::LeftInPlace(path.to_owned())
            }
        };
        let deleted = delete_created(&self.game.dir, &j, hashes);
        for (e, _) in j
            .entries
            .iter()
            .zip(deleted)
            .rev()
            .filter(|(_, deleted)| !deleted)
        {
            match e.op {
                Op::ReplaceFile => {
                    let path = self.path(&e.path);
                    drop_partial(&path);
                    let now = hashes.sha256_opt(&path)?;
                    let before = e.before.as_deref().expect("replace-file has before");
                    if now.as_deref() == Some(before) {
                        continue;
                    }
                    // A game file that is gone was moved aside by the install and its replacement never took
                    // its name, as after a power cut; nothing of the player's is lost by putting it back.
                    let ours = (now == e.after && (same_build || !stranded))
                        || (!stranded && same_build && (e.state == State::Pending || now.is_none()));
                    if ours {
                        self.put_original(before, &path, hashes)?;
                    } else {
                        report.push(left(&e.path));
                    }
                }
                Op::CreateFile => {
                    let path = self.path(&e.path);
                    drop_partial(&path);
                    match hashes.sha256_opt(&path)? {
                        None => {}
                        Some(now)
                            if Some(&now) == e.after.as_ref()
                                || (!stranded
                                    && (e.state == State::Pending
                                        || e.path == crate::content::shaders::LIVE_FILE)) =>
                        {
                            with_retry(&path, || crate::remove_placed(&path))?;
                        }
                        Some(_) => report.push(left(&e.path)),
                    }
                }
                Op::CreateDir => {
                    let path = self.path(&e.path);
                    if path.is_dir() && std::fs::read_dir(&path).map_err(io_err(&path))?.next().is_none() {
                        with_retry(&path, || std::fs::remove_dir(&path))?;
                    }
                }
                Op::RegistryOverride => {
                    let path = PathBuf::from(&e.path);
                    let text = std::fs::read_to_string(&path).map_err(io_err(&path))?;
                    if let Some(out) = remove_override(&text) {
                        std::fs::write(&path, out).map_err(io_err(&path))?;
                    }
                }
            }
        }
        self.drop_originals(
            j.entries
                .iter()
                .filter(|e| e.op == Op::ReplaceFile)
                .filter_map(|e| e.before.as_deref()),
        );
        phases::record("rollback.files", started.elapsed());
        let started = std::time::Instant::now();
        let mut placed = Placed::load(self.data)?;
        for e in &j.entries {
            match e.op {
                Op::ReplaceFile | Op::CreateFile => placed.remove(&e.path),
                Op::RegistryOverride => placed.registry = None,
                Op::CreateDir => {}
            }
        }
        placed.save(self.data)?;
        j.close()?;
        phases::record("rollback.state", started.elapsed());
        Ok((report, kept))
    }

    /// Move what the addons `ids` wrote through the storage API out of their
    /// game folders to `addon-storage/` in the data folder: every file there
    /// that neither `placed.json` nor one of `open` records the launcher
    /// placing.
    pub(super) fn keep_storage(&self, ids: &BTreeSet<String>, open: &[Journal]) -> Result<Vec<String>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut managed: BTreeSet<String> = Placed::load(self.data)?.files.into_keys().collect();
        managed.extend(
            open.iter()
                .flat_map(|j| j.entries.iter().map(|e| placed::key(&e.path))),
        );
        let mut kept = Vec::new();
        for id in ids {
            kept.extend(addon_storage::keep(self.data, &self.game.dir, id, &managed)?);
        }
        Ok(kept)
    }
}
