use std::path::PathBuf;
use std::time::Duration;

use swofty_core::cache::cleanup;
use swofty_core::game_folder::recovery::{self, SessionLock, Unfinished};
use swofty_core::install::Game;
use swofty_core::platform::process::{game_processes, game_running_in};
use swofty_core::store::Store;
use swofty_i18n::{fill, tr, trf, trn};

use super::discovery::discover;

/// At launcher start: put back what an unfinished `swofty run` session left
/// in the game folder, unless a session is still live. A `swofty apply`
/// install stays.
pub fn recover_stale(store: &Store) -> Result<Unfinished, String> {
    // The start-up restore and the status probe take turns, so the second one sees what the first could not finish.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let skipped = |why| {
        Ok(Unfinished {
            skipped: recovery::session_left_open(&store.root).then_some(why),
            ..Unfinished::default()
        })
    };
    let running = || !game_processes().is_empty();
    // Both before the game folder is looked for: an error there must not count a live session's journal.
    if running() {
        return skipped(recovery::SKIPPED_RUNNING);
    }
    if SessionLock::held_elsewhere(&store.root) {
        return skipped(recovery::SKIPPED_HELD);
    }
    let Some(install) = discover(store) else {
        return skipped("F1 25 was not found");
    };
    let g = Game::locate(&store.root, install.dir).map_err(|e| e.to_string())?;
    recovery::recover_unfinished(&store.root, &g, &running).map_err(|e| e.to_string())
}

/// How long Restore game folder waits for a Play that still holds the game
/// folder: its build, or its start or roll back with F1 25 closed.
const RESTORE_WAIT: recovery::Wait = recovery::Wait {
    build: Duration::from_secs(15 * 60),
    other: Duration::from_secs(120),
};

/// The Restore game folder button: what `swofty restore` does, once a Play
/// that still holds the game folder lets go of it.
pub fn restore(store: &Store, dir: PathBuf) -> Result<String, String> {
    let done = restore_folder(store, dir.clone())?;
    Ok(
        match recovery::left_open_elsewhere(&store.root, &dir).map_err(|e| e.to_string())? {
            Some(other) => trf!(
                "{restored} Mods may still be applied to the copy of F1 25 in {folder}.",
                restored = done,
                folder = other.display().to_string()
            ),
            None => done,
        },
    )
}

fn restore_folder(store: &Store, dir: PathBuf) -> Result<String, String> {
    let g = Game::locate(&store.root, dir).map_err(|e| e.to_string())?;
    let running = || game_running_in(&g.dir);
    let lock = recovery::wait_for_lock(&store.root, RESTORE_WAIT, &running).map_err(|e| e.to_string())?;
    let helpers = store.helpers().pause();
    let done = recovery::restore_locked(&lock, &store.root, &g).map_err(|e| e.to_string())?;
    drop(helpers);
    drop(lock);
    if !done.left.is_empty() {
        let left: Vec<String> = done.left.iter().map(ToString::to_string).collect();
        return Err(trf!(
            "Not everything could be restored: {left}",
            left = left.join("; ")
        ));
    }
    Ok(match done.set_aside.len() {
        0 => tr("The game folder matches the original game files.").to_owned(),
        n => fill(
            &trn(
                n,
                "The game folder matches the original game files. {count} file was moved to {folder}.",
                "The game folder matches the original game files. {count} files were moved to {folder}.",
            ),
            &[(
                "folder",
                recovery::set_aside_dir(&store.root).display().to_string(),
            )],
        ),
    })
}

/// Settings' Clear cache: clears the build cache, restoring the game folder first as Restore game folder does when
/// mods may still be applied. Nothing is cleared unless every file is back. Returns the bytes freed, and what the
/// restore said when one ran.
pub fn clear_build_cache(store: &Store) -> Result<(u64, Option<String>), String> {
    let dir = discover(store).map(|install| install.dir);
    clear_after_restore(store, dir)
}

pub(super) fn clear_after_restore(
    store: &Store,
    dir: Option<PathBuf>,
) -> Result<(u64, Option<String>), String> {
    if !game_processes().is_empty() {
        return Err(tr("Close F1 25 first").to_owned());
    }
    let applied = || cleanup::applied(&store.root).map_err(|e| e.to_string());
    // A restore writes the originals over every file that differs, mods installed by hand too.
    let restored = match dir {
        ref dir
            if !applied()?
                && !dir.as_deref().map_or(Ok(false), |dir| {
                    recovery::moved_into(&store.root, dir).map_err(|e| e.to_string())
                })? =>
        {
            None
        }
        Some(dir) => {
            let done = restore_folder(store, dir.clone())
                .map_err(|why| trf!("Nothing was cleared. {error}", error = why))?;
            if applied()?
                && let Some(other) = recovery::claimed_copy(&store.root, &dir)
                    .or(recovery::left_open_elsewhere(&store.root, &dir).map_err(|e| e.to_string())?)
            {
                return Err(trf!(
                    "{restored} The build cache was not cleared: mods may still be applied to the copy of F1 25 \
                     in {folder}. Switch to that copy, then clear the cache again.",
                    restored = done,
                    folder = other.display().to_string()
                ));
            }
            Some(done)
        }
        // With no game folder to restore, only a journal folder with no trace of an install is safe.
        None => {
            return Err(tr(
                "Nothing was cleared: mods may still be applied to F1 25, and its folder was not found.",
            )
            .to_owned());
        }
    };
    let _helpers = store.helpers().pause();
    match cleanup::clear(&store.root) {
        Ok(freed) => Ok((freed, restored)),
        Err(e) => Err(match restored {
            Some(done) => trf!(
                "The mods were removed from F1 25, but the build cache was not cleared. {restored} {error}",
                restored = done,
                error = e.to_string()
            ),
            None => e.to_string(),
        }),
    }
}
