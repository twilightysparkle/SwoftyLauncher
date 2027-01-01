//! A session whose save wrote a career without the race weekends it loaded with keeps the version from before it: the
//! core warns in the loader log ([`LOST`]) and the launcher pins the session's start snapshot, so retention leaves it.
//! Nothing here reads or changes the save itself.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use memchr::memmem;
use serde::{Deserialize, Serialize};

use crate::saves::stall::{Played, played};
use crate::saves::vault::Vault;
use crate::store::Store;

pub const PIN: &str = "race-dates-lost";
/// The newest session checked, so no session's log is read twice.
pub const FILE: &str = "state/race-dates.json";
/// The sessions the launcher checks at its start, for those that ended with it closed.
pub const AT_START: usize = 3;

/// The start of the core's warning (`native/src/core/career/slot_weekends_logic.hpp`).
const LOST: &str = "[saves] race dates lost:";

#[derive(Default, Serialize, Deserialize)]
struct Checked {
    session: String,
}

fn file(store: &Store) -> PathBuf {
    store.root.join(FILE)
}

/// Pin the start snapshot of each session with the warning among the `limit` newest ones not checked yet: 1 as a
/// session ends, [`AT_START`] at launcher start. Returns the lines to log.
pub fn sweep(store: &Store, limit: usize, now: i64) -> Vec<String> {
    let checked: Checked = std::fs::read(file(store))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let new: Vec<Played> = played(store)
        .into_iter()
        .take_while(|p| p.name() > checked.session)
        .take(limit)
        .collect();
    let Some(newest) = new.first().map(Played::name) else {
        return Vec::new();
    };
    let mut out: Vec<String> = new.iter().filter_map(|p| keep(store, p, now)).collect();
    let write = serde_json::to_vec(&Checked { session: newest })
        .map_err(std::io::Error::from)
        .and_then(|b| {
            std::fs::create_dir_all(store.root.join("state"))?;
            std::fs::write(file(store), b)
        });
    if let Err(e) = write {
        out.push(format!(
            "saves: could not record the sessions checked for lost race dates: {e}"
        ));
    }
    out
}

fn keep(store: &Store, p: &Played, now: i64) -> Option<String> {
    if p.before.pinned.iter().any(|w| w == PIN) || !warned(&p.dir) {
        return None;
    }
    let vault = Vault::open(&store.root, &p.before.source).ok()?;
    Some(match vault.pin(&p.before.id, PIN, now) {
        Ok(_) => format!(
            "saves: session {} saved a career without race dates it loaded with; the career vault keeps the version from \
             before it ({})",
            p.name(),
            p.before.id
        ),
        Err(e) => format!(
            "saves: session {} saved a career without race dates it loaded with, and the version from before it could not \
             be pinned: {e}",
            p.name()
        ),
    })
}

fn warned(dir: &Path) -> bool {
    let Some(log) = ["loader.log", "game-logs/loader.log"]
        .iter()
        .find_map(|rel| std::fs::File::open(dir.join(rel)).ok())
    else {
        return false;
    };
    let lost = memmem::Finder::new(LOST);
    let mut log = BufReader::new(log);
    let mut line = Vec::new();
    while log.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        if lost.find(&line).is_some() {
            return true;
        }
        line.clear();
    }
    false
}

#[cfg(test)]
mod tests;
