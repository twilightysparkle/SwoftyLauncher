//! The core's Team HQ weekend lines in a session's loader log, and the weekend a session ends stuck in: one that
//! started with no session run.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::evidence::{MIDDLE_LEFT_OUT, read_capped};

/// The core's Team HQ line for a weekend past not started with no session complete.
pub const NEVER_RAN: &str = "[career] weekend already started, session never ran: ";
/// The core's Team HQ line for every other weekend.
const TEAM_HQ: &str = "[career] Team HQ weekend: ";
/// A session load: the first flow state of a weekend session.
pub(super) const SESSION_LOAD: &str = "[career] flow \"StateLoadSession\" ";

/// The core's list of the calendar items that run today, which follows its Team HQ weekend line.
const CALENDAR: &str = "[career] Team HQ calendar: ";
const ITEM: &str = "[career]   item ";
/// The first day of the next season.
const SEASON_START: &str = ": StartSeason (";
const RUNNING: &str = " state 1 ";
/// The core's line for a career that loaded, which ends in [`ONLINE`] for a co-op one.
const LOADED: &str = "[career] career.loaded: mode ";
const ONLINE: &str = ", an online career";
/// The core's line for a launch into a co-op career room.
const COOP_LAUNCH: &str = "[cover] room launch: game mode co-op career";

/// The weekend of a `never ran` line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Weekend {
    pub round: u32,
    pub rounds: u32,
    /// The current session, as the core names it (`practice_1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The track, as the core names it (`game/hungaroring`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    /// Whether the game has no race date left for the season's rounds: Team HQ stands on the next season's first day,
    /// after round 1. In round 1 the season itself may have just started. `None` in a record of a launcher that
    /// didn't look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_race_dates: Option<bool>,
}

impl Weekend {
    /// The weekend of the text after [`NEVER_RAN`]: `round 12/22, weekend in progress, current session 1 of 7
    /// (practice_1), 0 of 7 sessions complete, track game/hungaroring`.
    pub fn parse(text: &str) -> Option<Self> {
        let (round, rest) = text.strip_prefix("round ")?.split_once('/')?;
        let (rounds, rest) = rest.split_once(',')?;
        let known = |s: &str| (!s.is_empty() && s != "unknown").then(|| s.to_owned());
        let session = rest
            .split_once("current session ")
            .and_then(|(_, r)| r.split_once(" (")?.1.split_once(')'))
            .and_then(|(s, _)| known(s));
        let track = rest.rsplit_once(", track ").and_then(|(_, t)| known(t.trim()));
        Some(Self {
            round: round.trim().parse().ok()?,
            rounds: rounds.trim().parse().ok()?,
            session,
            track,
            no_race_dates: Some(false),
        })
    }

    /// Whether an earlier save of the same season is no way out: see [`Self::no_race_dates`].
    pub fn dates_gone(&self) -> bool {
        self.no_race_dates == Some(true)
    }

    /// The track's own name: `hungaroring` for `game/hungaroring`.
    pub fn track_name(&self) -> Option<&str> {
        self.track.as_deref().map(|t| t.rsplit('/').next().unwrap_or(t))
    }

    /// `round 12 of 22 (hungaroring)`.
    pub fn text(&self) -> String {
        let place = format!("round {} of {}", self.round, self.rounds);
        match self.track_name() {
            Some(t) => format!("{place} ({t})"),
            None => place,
        }
    }
}

/// Reads a loader log line by line and keeps the weekend it ends stuck in.
#[derive(Debug, Default)]
struct Scan {
    stuck: Option<Weekend>,
    /// Whether the lines now read list the calendar items of the stuck weekend's Team HQ.
    items: bool,
    /// Whether the career is a co-op one. Its first round is under way with no session run from the start, so the
    /// line there is not a stuck weekend. The line carries no season, so the first round of a later season doesn't
    /// count either.
    coop: bool,
}

impl Scan {
    fn line(&mut self, line: &str) {
        if let Some(i) = line.find(NEVER_RAN) {
            self.stuck =
                Weekend::parse(&line[i + NEVER_RAN.len()..]).filter(|w| !(self.coop && w.round == 1));
            self.items = false;
        } else if line.contains(LOADED) {
            self.coop = line.trim_end().ends_with(ONLINE);
            self.items = false;
        } else if line.contains(COOP_LAUNCH) {
            self.coop = true;
        } else if [TEAM_HQ, SESSION_LOAD, MIDDLE_LEFT_OUT]
            .iter()
            .any(|t| line.contains(t))
        {
            self.stuck = None;
        } else if line.contains(CALENDAR) {
            self.items = true;
        } else if line.contains(ITEM) {
            if let Some(w) = self.stuck.as_mut()
                && self.items
                && w.round >= 2
                && line.contains(SEASON_START)
                && line.contains(RUNNING)
            {
                w.no_race_dates = Some(true);
            }
        } else if line.contains("[career] ") {
            self.items = false;
        }
    }
}

/// The weekend a session's loader log ends stuck in: its last Team HQ weekend line is a [`NEVER_RAN`] one, and no
/// session load comes after it. A co-op career's first round never counts.
pub fn stuck_weekend(loader: &str) -> Option<Weekend> {
    let mut scan = Scan::default();
    loader.lines().for_each(|l| scan.line(l));
    scan.stuck
}

/// [`stuck_weekend`] of the loader log in the session folder `dir`, read up to the cap of [`read_capped`]. A weekend
/// line before the middle that was left out doesn't count: the line that clears it may be in there.
pub fn stuck_in(dir: &Path) -> Option<Weekend> {
    let path = ["loader.log", "game-logs/loader.log"]
        .iter()
        .map(|rel| dir.join(rel))
        .find(|p| p.is_file())?;
    stuck_weekend(&read_capped(&path)?)
}
