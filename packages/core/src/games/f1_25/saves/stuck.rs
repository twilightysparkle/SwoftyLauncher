//! Career saves written inside a race weekend whose sessions never ran.
//!
//! At every Team HQ entry the core logs the career's current weekend. A weekend past not started with no session
//! complete is logged as `weekend already started, session never ran`. A load of such a save opens Team HQ with no
//! Advance, and the weekend's first session never loads. The launcher learns such a save from a session whose last
//! Team HQ weekend line is that one, with no session load after it. It is keyed by the SHA-256 of the data file,
//! `savegame@profile#NXDSMWW.BWW`, of the save the session ended on.
//!
//! ```text
//! $DATA/state/stuck-weekends.json   the saves learned so far and the sessions already read
//! ```
//!
//! [`sweep`] runs at launcher start and after every Play. While a learned save is still in its save folder,
//! [`offers`] names the newest snapshot of the same vault that is not a learned save, and the Career Saves page
//! offers to restore it. In a season with no race dates left ([`Weekend::dates_gone`]) most earlier saves end up in
//! the same place, so only a version of the stuck driver career from before the weekend of the last dated round is
//! offered: Career Mode Editor can still take the undated rounds out of it. Nothing here reads or changes the save
//! itself; the player decides.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::diagnostics::known_problems::read_capped;
use crate::game_folder::baseline::sha256_file;
use crate::saves::stall::{Played, data_entry, data_file, played};
use crate::saves::vault::{Location, Snapshot, Vault};
use crate::stdlib::careers::{self, Career};
use crate::store::Store;

pub use crate::diagnostics::known_problems::weekend::{NEVER_RAN, Weekend, stuck_in, stuck_weekend};

pub const FILE: &str = "state/stuck-weekends.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ledger {
    #[serde(default)]
    pub saves: Vec<Stuck>,
    /// The session folders already read.
    #[serde(default)]
    pub read: Vec<String>,
}

/// A save that holds a career stuck in a started weekend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stuck {
    /// The vault source of the save folder the save was in.
    pub source: String,
    /// SHA-256 of the data file.
    pub sha256: String,
    pub size: u64,
    pub weekend: Weekend,
    /// The sessions that ended stuck on it.
    pub sessions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    pub found_at: i64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dismissed: bool,
    /// Whether the entry was learned or judged again by a launcher that knows a co-op career's first weekend is
    /// not stuck.
    #[serde(default, skip_serializing_if = "is_false")]
    pub rejudged: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Ledger {
    pub fn path(data: &Path) -> std::path::PathBuf {
        data.join(FILE)
    }

    pub fn read(data: &Path) -> Self {
        crate::read_json(&Self::path(data)).unwrap_or_default()
    }

    pub fn write(&self, data: &Path) -> Result<()> {
        crate::write_json_shared(&Self::path(data), self)
    }

    /// Whether any learned save has this data file.
    pub fn holds(&self, sha256: &str) -> bool {
        self.saves.iter().any(|s| s.sha256 == sha256)
    }
}

fn short(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}

/// Fold the sessions into the ledger: each session not read yet whose vault holds its end snapshot is read once,
/// and one that ended stuck makes the save it ended on a learned one. Returns the lines to log.
pub(crate) fn learn(ledger: &mut Ledger, played: &[Played], now: i64) -> Vec<String> {
    let mut out = Vec::new();
    for s in ledger
        .saves
        .iter_mut()
        .filter(|s| s.weekend.no_race_dates.is_none())
    {
        let ended: Vec<Weekend> = played
            .iter()
            .filter(|p| s.sessions.contains(&p.name()))
            .filter_map(|p| stuck_in(&p.dir))
            .collect();
        s.weekend.no_race_dates = Some(ended.iter().any(Weekend::dates_gone));
    }
    for p in played {
        let name = p.name();
        let Some(after) = p.after.as_ref() else {
            continue;
        };
        if ledger.read.contains(&name) {
            continue;
        }
        ledger.read.push(name.clone());
        let Some(weekend) = stuck_in(&p.dir) else {
            continue;
        };
        let Some(entry) = data_entry(after) else {
            continue;
        };
        match ledger
            .saves
            .iter_mut()
            .find(|s| s.source == after.source && s.sha256 == entry.sha256)
        {
            Some(known) => {
                if weekend.dates_gone() {
                    known.weekend.no_race_dates = Some(true);
                }
                if !known.sessions.contains(&name) {
                    known.sessions.push(name);
                    known.sessions.sort();
                }
            }
            None => {
                let way_out = match weekend.dates_gone() {
                    true => {
                        "its season has no race dates left, so the Career Saves page offers only a version from before \
                         the last dated round"
                    }
                    false => "the Career Saves page offers an earlier version",
                };
                out.push(format!(
                    "saves: session {name} ended with its career in the {} weekend, started with no session run; \
                     the profile save {} ({} bytes) of {} holds it, and {way_out}",
                    weekend.text(),
                    short(&entry.sha256),
                    entry.size,
                    after.source
                ));
                ledger.saves.push(Stuck {
                    source: after.source.clone(),
                    sha256: entry.sha256.clone(),
                    size: entry.size,
                    weekend,
                    sessions: vec![name],
                    profile: after.profile.clone(),
                    found_at: now,
                    dismissed: false,
                    rejudged: true,
                });
            }
        }
    }
    let window: Vec<String> = played.iter().map(Played::name).collect();
    ledger.read.retain(|n| window.contains(n));
    out
}

/// What the loader log of the session folder `dir` says by today's rule. `None` when there is nothing to judge by:
/// no log, one that can't be read, or one without the line the save was learned from.
fn judge(dir: &Path) -> Option<Option<Weekend>> {
    let path = ["loader.log", "game-logs/loader.log"]
        .iter()
        .map(|rel| dir.join(rel))
        .find(|p| p.is_file())?;
    let text = read_capped(&path)?;
    text.contains(NEVER_RAN).then(|| stuck_weekend(&text))
}

/// Whether the launcher's career index holds careers of `profile` and every one is a co-op career: its mode is
/// `online_career`, or it has the id of a room's career. The index doesn't say which career a save was stuck in,
/// so with a solo career among them nothing can be told. A missing or broken index tells nothing either.
fn only_co_op(data: &Path, profile: Option<&str>) -> bool {
    let careers = careers::read(&careers::data_path(data));
    let mut of_profile = careers
        .iter()
        .filter(|c| !c.is_gone() && careers::same_profile(profile, c.profile.as_deref()))
        .peekable();
    of_profile.peek().is_some()
        && of_profile.all(|c| c.field("mode") == Some("online_career") || c.career.contains("online:"))
}

/// Judge the round 1 entries of older launchers once more: they marked a co-op career's first weekend, which was
/// never stuck, and offered to restore an earlier version over it. An entry is dropped when none of its session
/// logs that are left says stuck any more, or, with no log left, when the save can only be a co-op career's.
/// Otherwise it is kept, also when nothing can be told. Returns the lines to log.
fn rejudge(ledger: &mut Ledger, store: &Store) -> Vec<String> {
    let mut out = Vec::new();
    ledger.saves.retain_mut(|s| {
        if s.rejudged || s.weekend.round != 1 {
            return true;
        }
        s.rejudged = true;
        let judged: Vec<Option<Weekend>> = s
            .sessions
            .iter()
            .filter_map(|n| judge(&store.sessions_dir().join(n)))
            .collect();
        let healthy = match judged.is_empty() {
            true => only_co_op(&store.root, s.profile.as_deref()),
            false => judged.iter().all(Option::is_none),
        };
        if healthy {
            out.push(format!(
                "saves: the profile save {} of {} is no longer marked as stuck: a co-op career's first weekend \
                 is under way from the start",
                short(&s.sha256),
                s.source
            ));
        }
        !healthy
    });
    out
}

/// Learn from the newest sessions. Returns the lines to log.
pub fn sweep(store: &Store, now: i64) -> Vec<String> {
    let data = &store.root;
    let mut ledger = Ledger::read(data);
    let before = ledger.clone();
    let mut out = rejudge(&mut ledger, store);
    out.extend(learn(&mut ledger, &played(store), now));
    if ledger != before
        && let Err(e) = ledger.write(data)
    {
        out.push(format!(
            "saves: could not record the saves stuck in a started weekend: {e}"
        ));
    }
    out
}

/// The SHA-256 of the data file in `loc` when its size is `size`.
fn current(loc: &Location, size: u64) -> Option<String> {
    let path = data_file(loc)?;
    (std::fs::metadata(&path).ok()?.len() == size).then_some(())?;
    sha256_file(&path).ok()
}

/// Whether `s` can go back into `loc` and is not a learned save.
fn restorable(vault: &Vault, loc: &Location, ledger: &Ledger, s: &Snapshot) -> bool {
    s.layout.exchanges_with(loc.layout)
        && data_entry(s).is_some_and(|f| !ledger.holds(&f.sha256))
        && s.files.iter().all(|f| vault.blob(&f.sha256).is_file())
}

/// The newest snapshot of `vault` that can go back into `loc` and is not a learned save.
fn newest_unstuck(vault: &Vault, loc: &Location, ledger: &Ledger) -> Option<Snapshot> {
    vault
        .list()
        .unwrap_or_default()
        .into_iter()
        .find(|s| restorable(vault, loc, ledger, s))
}

fn number(c: &Career, key: &str) -> Option<i64> {
    c.extra.get(key).and_then(|v| v.as_i64())
}

/// The round the save slot of `c` stands on, counted from 1.
fn slot_round(c: &Career) -> Option<i64> {
    number(c, "slot_weekend").map(|w| w + 1)
}

/// The newest snapshot that holds the stuck career before the weekend of its last dated round. The stuck round is
/// the first one without a date, and the calendar repair is refused once the round before it is complete. The
/// career is the driver career of the stuck save's index that stands on the stuck round, the last played one when
/// there are more.
fn before_last_date(
    vault: &Vault,
    loc: &Location,
    ledger: &Ledger,
    stuck: &Stuck,
) -> Option<(Snapshot, i64)> {
    let round = i64::from(stuck.weekend.round);
    let list = vault.list().unwrap_or_default();
    let held = list
        .iter()
        .find(|s| data_entry(s).is_some_and(|f| f.sha256 == stuck.sha256))?;
    let career = vault
        .index_of(held)?
        .into_iter()
        .filter(|c| c.field("mode") == Some("driver_career") && slot_round(c) == Some(round))
        .max_by_key(|c| number(c, "last_played"))?;
    let season = number(&career, "slot_season");
    list.into_iter().find_map(|s| {
        if !restorable(vault, loc, ledger, &s) {
            return None;
        }
        let at = vault
            .index_of(&s)?
            .iter()
            .filter(|c| c.career == career.career && number(c, "slot_season") == season)
            .find_map(|c| slot_round(c).filter(|r| *r < round - 1))?;
        Some((s, at))
    })
}

/// A learned save still in its save folder and the version the player can restore in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The vault source of the save folder holding the learned save.
    pub source: String,
    pub sha256: String,
    pub profile: Option<String>,
    pub weekend: Weekend,
    pub sessions: usize,
    /// The snapshot of the same vault that goes back on a restore. For a season with no race dates left, one from
    /// before the weekend of its last dated round.
    pub snapshot: Option<String>,
    pub snapshot_at: Option<i64>,
    /// The round that version stands on by the career index kept with it, which can lag the save itself. Only for a
    /// season with no race dates left.
    pub snapshot_round: Option<i64>,
}

/// The learned saves still in their save folder that the player has not dismissed.
pub fn offers(data: &Path) -> Vec<Offer> {
    let ledger = Ledger::read(data);
    let mut active: Option<Option<Location>> = None;
    let mut out = Vec::new();
    for s in ledger.saves.iter().filter(|s| !s.dismissed) {
        let loc = match Location::of_source(data, &s.source) {
            Some(l) => l,
            None => match active
                .get_or_insert_with(|| Location::active(data))
                .clone()
                .filter(|l| l.source == s.source)
            {
                Some(l) => l,
                None => continue,
            },
        };
        if current(&loc, s.size).as_deref() != Some(s.sha256.as_str()) {
            continue;
        }
        let found = Vault::of(data, &loc)
            .ok()
            .and_then(|v| match s.weekend.dates_gone() {
                true => before_last_date(&v, &loc, &ledger, s).map(|(v, round)| (v, Some(round))),
                false => newest_unstuck(&v, &loc, &ledger).map(|v| (v, None)),
            });
        let (snapshot, snapshot_round) = match found {
            Some((v, round)) => (Some(v), round),
            None => (None, None),
        };
        out.push(Offer {
            source: s.source.clone(),
            sha256: s.sha256.clone(),
            profile: s.profile.clone(),
            weekend: s.weekend.clone(),
            sessions: s.sessions.len(),
            snapshot_at: snapshot.as_ref().map(|s| s.at),
            snapshot: snapshot.map(|s| s.id),
            snapshot_round,
        });
    }
    out
}

/// Leave a learned save as it is: the page stops offering to restore it.
pub fn dismiss(data: &Path, source: &str, sha256: &str) -> Result<()> {
    let mut ledger = Ledger::read(data);
    let mut changed = false;
    for s in ledger
        .saves
        .iter_mut()
        .filter(|s| s.source == source && s.sha256 == sha256 && !s.dismissed)
    {
        s.dismissed = true;
        changed = true;
    }
    match changed {
        true => ledger.write(data),
        false => Ok(()),
    }
}

#[cfg(test)]
mod tests;
