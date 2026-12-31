//! Rolling a game folder back to its baseline from the journals of earlier installs, and which of them a
//! later build stranded.

use super::folders::Folders;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::files::drop_partial;
use super::wine_override::remove_override;
use super::{Drift, Game, Installer, RolledBack};
use crate::diagnostics::phases;
use crate::game_folder::baseline::Hashes;
use crate::game_folder::copies::same_dir;
use crate::game_folder::journal::{Journal, Op, State};
use crate::game_folder::placed::{self, Placed};
use crate::game_folder::recovery;
use crate::parallel::{DELETING, over_files};
use crate::stdlib::careers;
use crate::{Error, Result, addons::storage as addon_storage, io_err, with_retry};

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
        let mut visited = Vec::new();
        let open = Journal::open(self.data)?;
        let mine: BTreeSet<String> = open
            .iter()
            .filter(|j| j.game.as_deref().is_some_and(|was| same_dir(was, &self.game.dir)))
            .flat_map(|j| j.entries.iter().map(|e| placed::key(&e.path)))
            .collect();
        for j in open {
            if sessions_only && !j.session {
                continue;
            }
            let mut done = RolledBack {
                id: j.id.clone(),
                profile: j.profile.clone(),
                session: j.session,
                changes: j.entries.len(),
                drift: Vec::new(),
                kept: Vec::new(),
                left_open: None,
            };
            let why = if let Some(dir) = self.other_copy(&j).map(Path::to_path_buf) {
                match self.roll_back_there(&dir, j, keep_retained, hashes) {
                    Ok(None) => continue,
                    Ok(Some((drift, kept))) => {
                        (done.drift, done.kept) = (drift, kept);
                        visited.push(dir);
                        None
                    }
                    Err(e) => Some(format!("F1 25 in {}: {e}", dir.display())),
                }
            } else if self.unreachable(&j, &mine) {
                j.game
                    .as_deref()
                    .map(|dir| format!("F1 25 in {} is not there", dir.display()))
            } else {
                if keep_retained && j.retained_build.is_some() && self.owns_session(&j) {
                    continue;
                }
                (done.drift, done.kept) = self.rollback(j, hashes)?;
                None
            };
            if let Some(why) = &why {
                eprintln!("rollback: journal {} stays open: {why}", done.id);
            }
            done.left_open = why;
            out.push(done);
        }
        // A damaged journal names no game folder, so the claims stay: one of them may say whose it is.
        if !Journal::any_damaged(self.data)? {
            let left = Journal::open(self.data)?;
            for dir in std::iter::once(&self.game.dir).chain(&visited) {
                let open = left
                    .iter()
                    .any(|j| same_dir(j.game.as_deref().unwrap_or(&self.game.dir), dir));
                if !open {
                    recovery::release_owner(self.data, dir)?;
                }
            }
        }
        Ok(out)
    }

    /// Rolls `j` back in `dir`, the other copy of the game it was written for. None when that copy keeps its
    /// retained install. An error leaves the journal open, to be tried again.
    fn roll_back_there(
        &self,
        dir: &Path,
        j: Journal,
        keep_retained: bool,
        hashes: &mut Hashes,
    ) -> Result<Option<(Vec<Drift>, Vec<String>)>> {
        recovery::refuse_foreign_session(self.data, dir)?;
        if (self.running)(dir) {
            return Err(Error::Other("F1 25 is running from it".into()));
        }
        let game = Game::locate(self.data, dir.to_path_buf())?;
        let there = Installer::new(self.data, &game);
        if keep_retained && j.retained_build.is_some() && there.owns_session(&j) {
            return Ok(None);
        }
        there.rollback(j, hashes).map(Some)
    }

    /// The game folder `j` was written for, when that is not this one and still has the game. Its journal is
    /// rolled back there: this folder never got those files.
    fn other_copy<'j>(&self, j: &'j Journal) -> Option<&'j Path> {
        j.game
            .as_deref()
            .filter(|was| was.join(crate::GAME_EXE).is_file() && !same_dir(was, &self.game.dir))
    }

    /// Whether the copy `j` was written for can't be reached, as on an unplugged drive: not even the folder
    /// that held it is there, and this folder holds no file it added, as it would after a move. `mine` are
    /// the paths this folder's own journals record.
    fn unreachable(&self, j: &Journal, mine: &BTreeSet<String>) -> bool {
        j.out_of_reach() && !j.added_files_in(&self.game.dir, mine)
    }

    /// Whether `j` is of another copy of the game, and so says nothing about this folder.
    pub(super) fn of_another_copy(&self, j: &Journal) -> bool {
        self.other_copy(j).is_some() || self.unreachable(j, &BTreeSet::new())
    }

    /// The open journals that are about this game folder.
    pub(crate) fn own_journals(&self) -> Result<Vec<Journal>> {
        let mut open = Journal::open(self.data)?;
        open.retain(|j| !self.of_another_copy(j));
        Ok(open)
    }

    /// A journal written for a game folder that no longer has the game, as
    /// after Steam moved the library or the game was reinstalled elsewhere.
    /// Only the files here that still hold exactly what it wrote are its to
    /// roll back; the rest stay and are reported.
    pub(super) fn stranded(&self, j: &Journal) -> bool {
        j.game
            .as_deref()
            .is_some_and(|was| !was.join(crate::GAME_EXE).is_file() && !same_dir(was, &self.game.dir))
    }

    pub(super) fn save_session_changes(&self, j: &Journal, folders: &mut Folders) -> Result<Vec<String>> {
        let ids = addon_storage::ids(j.entries.iter().map(|e| e.path.as_str()));
        let started = std::time::Instant::now();
        // Asked first: keeping the storage removes a folder it empties.
        let gone: Vec<&String> = ids
            .iter()
            .filter(|id| !addon_storage::game_dir(&self.game.dir, id).is_dir())
            .collect();
        let kept = self.keep_storage(&ids, std::slice::from_ref(j), folders)?;
        for id in gone {
            if addon_storage::reload_lost(self.data, id)? {
                eprintln!(
                    "addon storage: {id}: its folder in the game folder is gone, so what its storage lacked is from \
                     the copy saved before the session"
                );
            }
        }
        for id in &ids {
            addon_storage::save_current(self.data, id)?;
        }
        phases::record("rollback.storage", started.elapsed());
        phases::time("rollback.careers", || {
            // Empty once the profile was deleted while this copy was gone.
            let profile = Some(j.profile.as_str()).filter(|p| !p.is_empty());
            careers::sync(self.data, Some(&self.game.dir), profile).ok();
            careers::keep(self.data, &self.game.dir).ok();
            if j.session
                && let Some(profile) = profile
            {
                let log = crate::diagnostics::known_problems::read_capped(
                    &self.game.dir.join(crate::session::LOADER_LOG),
                )
                .unwrap_or_default();
                let built = careers::Built {
                    since_ms: j.created_ms(),
                    addons: &j.addons,
                };
                careers::record_session(self.data, profile, &log, &built, || {
                    crate::build::stock_max_ids(self.data, self.game)
                })
                .ok();
            }
        });
        Ok(kept)
    }

    pub(super) fn rollback(&self, j: Journal, hashes: &mut Hashes) -> Result<(Vec<Drift>, Vec<String>)> {
        let mut folders = self.folders_of(std::slice::from_ref(&j));
        let kept = self.save_session_changes(&j, &mut folders)?;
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
        // Every file, the game's own among them, goes back before any folder is removed.
        let (made, rest): (Vec<_>, Vec<_>) = j
            .entries
            .iter()
            .zip(deleted)
            .rev()
            .filter(|(_, deleted)| !deleted)
            .map(|(e, _)| e)
            .partition(|e| e.op == Op::CreateDir);
        for e in rest.into_iter().chain(made) {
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
                        folders.remove(&path)?;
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
        // The record of a path another open journal names is that journal's too.
        let others: BTreeSet<String> = Journal::open(self.data)?
            .iter()
            .filter(|other| other.id != j.id)
            .flat_map(|other| other.entries.iter().map(|e| placed::key(&e.path)))
            .collect();
        let mut placed = Placed::load(self.data)?;
        for e in &j.entries {
            match e.op {
                Op::ReplaceFile | Op::CreateFile if others.contains(&placed::key(&e.path)) => {}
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

    /// What removes the folders a restore of the `open` journals leaves empty.
    pub(super) fn folders_of(&self, open: &[Journal]) -> Folders<'_> {
        let made = open
            .iter()
            .flat_map(|j| &j.entries)
            .filter(|e| e.op == Op::CreateDir)
            .map(|e| placed::key(&e.path))
            .collect();
        Folders::new().made_by_us(&self.game.dir, made)
    }

    /// Move what the addons `ids` wrote through the storage API out of their
    /// game folders to `addon-storage/` in the data folder: every file there
    /// that neither `placed.json` nor one of `open` records the launcher
    /// placing.
    pub(super) fn keep_storage(
        &self,
        ids: &BTreeSet<String>,
        open: &[Journal],
        folders: &mut Folders,
    ) -> Result<Vec<String>> {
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
            kept.extend(addon_storage::keep_in(
                self.data,
                &self.game.dir,
                id,
                &managed,
                folders,
            )?);
        }
        Ok(kept)
    }
}
