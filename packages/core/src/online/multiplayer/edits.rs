//! Career edits: the changes the player who started a 2-player career queues on the room server for the career's
//! next load, and what the career's game last wrote of its calendar and drivers. The editing addon applies a batch
//! on both games when the career loads; this side only reads its report and builds the ops it takes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::addons::storage;
use crate::launcher::ProfileTrack;
use crate::profile::CareerCalendar;

/// The addon that applies the edits, and where under the game folder it writes each career's report.
pub const EDITOR_ADDON: &str = "swofty.coop-career-editor";
const REPORTS_DIR: &str = "careers";
/// The most ops one batch carries, and the longest label the server keeps.
pub const MAX_OPS: usize = 200;
const MAX_LABEL: usize = 200;
const CALENDAR_OPS: &str = "season.calendar.";
const SET_ROUND: &str = "season.calendar.set_round";
const REORDER: &str = "season.calendar.reorder";
const MAX_NUMBER: u8 = 99;

/// One op in a batch, as the server keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditOp {
    pub op: String,
    #[serde(default)]
    pub args: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A batch the server holds for a career, applied or still waiting for the career's next load.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct EditBatch {
    pub seq: u64,
    #[serde(default)]
    pub base_version: u64,
    #[serde(default)]
    pub ops: Vec<EditOp>,
    /// The user id that queued it.
    #[serde(default)]
    pub by: Option<String>,
    /// When it was queued, in Unix seconds.
    #[serde(default)]
    pub at: Option<u64>,
    /// The save version that took it in, once the host's game saved after applying it.
    #[serde(default)]
    pub applied_version: Option<u64>,
}

impl EditBatch {
    pub fn changes_calendar(&self) -> bool {
        self.ops.iter().any(|o| o.op.starts_with(CALENDAR_OPS))
    }
}

/// A career's batches as the server lists them.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct CareerEdits {
    #[serde(default)]
    pub career_id: String,
    #[serde(default)]
    pub version: u64,
    /// The last batch a save took in.
    #[serde(default)]
    pub applied: u64,
    #[serde(default)]
    pub batches: Vec<EditBatch>,
}

impl CareerEdits {
    /// The batches no save has taken in yet, oldest first.
    pub fn pending(&self) -> Vec<&EditBatch> {
        let mut out: Vec<&EditBatch> = self
            .batches
            .iter()
            .filter(|b| b.applied_version.is_none() && b.seq > self.applied)
            .collect();
        out.sort_by_key(|b| b.seq);
        out
    }

    /// The weekends these changes put on the career's calendar, by the names the game gives them: the rounds of the
    /// newest change first, each change in the order it races them, and a weekend another took the round of last.
    /// Only a change a save took in is in the career, so only that one's rounds are its calendar's now. Both players'
    /// launchers read the same list, so both builds keep the same tracks; `report`, the one this PC's game wrote last,
    /// only says which rounds the career really races.
    pub fn calendar(&self, report: Option<&CareerReport>) -> CareerCalendar {
        let mut batches: Vec<&EditBatch> = self.batches.iter().filter(|b| b.changes_calendar()).collect();
        batches.sort_by_key(|b| b.seq);
        let mut out: Vec<String> = Vec::new();
        let mut rounds: BTreeMap<u64, String> = BTreeMap::new();
        // The newest order of the rounds; the rounds set since then are in `rounds`.
        let mut ordered: Vec<String> = Vec::new();
        let mut racing: Vec<String> = Vec::new();
        let mut waiting: Vec<String> = Vec::new();
        let mut unsure: Vec<String> = Vec::new();
        for b in batches {
            let mut set: BTreeMap<u64, String> = BTreeMap::new();
            let mut order: Vec<String> = Vec::new();
            for op in &b.ops {
                match op.op.as_str() {
                    SET_ROUND => {
                        if let (Some(round), Some(weekend)) =
                            (op.args["round"].as_u64(), op.args["weekend"].as_str())
                        {
                            set.insert(round, weekend.to_owned());
                        }
                    }
                    REORDER => {
                        let names = op.args["order"].as_array().into_iter().flatten();
                        order = names.filter_map(Value::as_str).map(str::to_owned).collect();
                    }
                    _ => {}
                }
            }
            for (round, weekend) in &set {
                if let Some(was) = rounds.insert(*round, weekend.clone())
                    && let Some(i) = out.iter().position(|w| *w == was)
                {
                    let was = out.remove(i);
                    out.push(was);
                }
            }
            if !order.is_empty() {
                rounds.clear();
                ordered.clone_from(&order);
            }
            let mut now: Vec<String> = Vec::new();
            for weekend in order.into_iter().chain(set.into_values()) {
                if !now.contains(&weekend) {
                    now.push(weekend);
                }
            }
            if b.applied_version.is_some() || b.seq <= self.applied {
                racing = ordered.iter().chain(rounds.values()).cloned().collect();
                // An order names no round numbers, so a round set after it took the place of one of its weekends, and
                // nothing here says which.
                unsure = match rounds.is_empty() {
                    true => Vec::new(),
                    false => ordered.clone(),
                };
                unsure.retain(|w| !rounds.values().any(|r| r == w));
            } else {
                waiting.extend(now.iter().cloned());
            }
            out.retain(|w| !now.contains(w));
            now.append(&mut out);
            out = now;
        }
        let (racing, others): (Vec<String>, Vec<String>) = out.into_iter().partition(|w| racing.contains(w));
        waiting.retain(|w| others.contains(w));
        if let Some(calendar) = report
            .filter(|r| !self.is_outdated(r))
            .and_then(|r| r.calendar.as_ref())
            .filter(|c| !c.rounds.is_empty())
        {
            unsure = racing.clone();
            unsure.retain(|w| !calendar.rounds.iter().any(|r| r.weekend == *w));
        }
        CareerCalendar {
            racing,
            others,
            waiting,
            unsure,
        }
    }

    /// Why the calendar in the game's last `report` can't take another change. A round is named by its number, so a
    /// change made over an older order would reach another race.
    pub fn calendar_hold(&self, report: &CareerReport) -> Option<CalendarHold> {
        let waiting = self.pending().into_iter().rfind(|b| b.changes_calendar());
        if let Some(b) = waiting {
            return Some(CalendarHold::Waiting(b.seq));
        }
        self.is_outdated(report).then_some(CalendarHold::Outdated)
    }

    /// Whether `report` isn't of the career's calendar ([`CalendarHold::Outdated`]).
    fn is_outdated(&self, report: &CareerReport) -> bool {
        let made = |b: &BatchOutcome| {
            b.ops
                .iter()
                .any(|o| o.applied() && o.op.starts_with(CALENDAR_OPS))
        };
        let shown = u64::try_from(report.version).unwrap_or(0);
        let unsaved = shown == self.version && report.results.iter().any(|b| b.seq > self.applied && made(b));
        let behind = report.applied < self.applied && shown < self.taken_in();
        unsaved || behind
    }

    /// The save version that took in the last applied batch. The server keeps only the newest batches, so without that
    /// one it is the career's own.
    fn taken_in(&self) -> u64 {
        let last = self.batches.iter().find(|b| b.seq == self.applied);
        last.and_then(|b| b.applied_version).unwrap_or(self.version)
    }
}

/// Why a career's calendar takes no further change for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarHold {
    /// The newest batch with calendar changes that no save has taken in.
    Waiting(u64),
    /// The report isn't of the career's calendar: it shows changes that no save took in and that aren't queued any
    /// more, or it is from before a save took in the last batch.
    Outdated,
}

/// How one op of a batch went in a game.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct OpOutcome {
    #[serde(default)]
    pub op: String,
    #[serde(default)]
    pub label: String,
    /// `ok`, `already`, `stale`, `refused` or `failed`.
    #[serde(default)]
    pub result: String,
    #[serde(default)]
    pub error: Option<String>,
}

impl OpOutcome {
    pub fn applied(&self) -> bool {
        matches!(self.result.as_str(), "ok" | "already")
    }
}

/// How a batch went in a game.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct BatchOutcome {
    pub seq: u64,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub ops: Vec<OpOutcome>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Round {
    pub round: u32,
    pub weekend: String,
    #[serde(default)]
    pub track: String,
    #[serde(default)]
    pub track_stat_id: Option<u32>,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub current: bool,
    #[serde(default)]
    pub editable: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Calendar {
    #[serde(default)]
    pub ready: bool,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub current_round: Option<u32>,
    #[serde(default)]
    pub rounds: Vec<Round>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Team {
    #[serde(rename = "teamStatId")]
    pub id: u32,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Driver {
    #[serde(rename = "driverStatId")]
    pub id: u32,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub initials: Option<String>,
    #[serde(default, rename = "raceNumber")]
    pub number: Option<u8>,
    #[serde(default)]
    pub team: Option<Team>,
    #[serde(default, rename = "onGrid")]
    pub on_grid: bool,
    /// One of the two players: the editor never moves them or changes their number.
    #[serde(default)]
    pub player: bool,
}

impl Driver {
    pub fn label(&self) -> String {
        self.name
            .clone()
            .or_else(|| self.initials.clone())
            .unwrap_or_else(|| format!("Driver {}", self.id))
    }
}

/// What a game wrote of a career after its last load: its calendar, its drivers and how the batches went.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct CareerReport {
    pub career_id: String,
    /// `host` or `partner`: the side of the room this game played.
    #[serde(default)]
    pub role: String,
    /// The save version the game loaded.
    #[serde(default)]
    pub version: i64,
    /// When the game wrote it, in Unix milliseconds.
    #[serde(default)]
    pub at: u64,
    /// The last batch the game applied.
    #[serde(default)]
    pub applied: u64,
    #[serde(default)]
    pub results: Vec<BatchOutcome>,
    /// The partner's game's last results, on the host's game.
    #[serde(default)]
    pub partner: Option<BatchOutcome>,
    #[serde(default)]
    pub calendar: Option<Calendar>,
    #[serde(default)]
    pub drivers: Option<Vec<Driver>>,
}

/// The file name the addon gives a career's report: the career id with anything but `[A-Za-z0-9_-]` made `_`.
fn report_name(career_id: &str) -> String {
    let name: String = career_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if name.is_empty() {
        "unknown".to_owned()
    } else {
        name
    }
}

fn report_file(career_id: &str) -> String {
    format!("{REPORTS_DIR}/{}.json", report_name(career_id))
}

pub fn report_path(game_dir: &Path, career_id: &str) -> PathBuf {
    game_dir
        .join("swofty/addons")
        .join(EDITOR_ADDON)
        .join(report_file(career_id))
}

/// The career's report the game wrote last, in the game folder or in the data folder's addon storage, where a session's
/// end moves it; `None` when the game hasn't written one for it, or wrote one this launcher can't read.
pub fn read_report(data: &Path, game_dir: &Path, career_id: &str) -> Option<CareerReport> {
    let path = storage::newest(data, game_dir, EDITOR_ADDON, &report_file(career_id))?;
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<CareerReport>(&text)
        .ok()
        .filter(|r| r.career_id == career_id)
}

/// A weekend name as a track's name: `rw_monza_26` reads Monza.
pub fn track_label(weekend: &str) -> String {
    let t = weekend.strip_prefix("rw_").unwrap_or(weekend);
    let t = t.strip_suffix("_26").unwrap_or(t);
    match t {
        "usa" => "USA".to_owned(),
        "uae" => "UAE".to_owned(),
        _ => t
            .split('_')
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect::<String>())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// A track a round can race instead of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackPick {
    pub weekend: String,
    pub track_stat_id: u8,
    pub label: String,
    pub modded: bool,
}

fn valid_weekend(name: &str) -> bool {
    (3..=31).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The weekends still to come whose track id isn't their track's in the career's build of `tracks`: a modded track's
/// weekend that holds another id than the track has, or an id no track has. `complete` says whether `tracks` has every
/// track the game does; without it an unknown id is left alone, since it can be right.
pub fn wrong_tracks(calendar: &Calendar, tracks: &[ProfileTrack], complete: bool) -> Vec<String> {
    let names: Vec<String> = calendar.rounds.iter().map(|r| r.weekend.clone()).collect();
    let picks = track_picks(tracks, &names);
    calendar
        .rounds
        .iter()
        .filter(|r| r.editable && !r.current && !r.completed)
        .filter(|r| {
            r.track_stat_id.is_some_and(|id| {
                picks
                    .iter()
                    .any(|p| p.modded && p.weekend == r.weekend && u32::from(p.track_stat_id) != id)
                    || complete && tracks.iter().all(|t| t.stat_id != id)
            })
        })
        .map(|r| r.weekend.clone())
        .collect()
}

/// The tracks the profile's build can race, under the weekend names this season's style uses (`rw_x_26` in a
/// season whose names end `_26`), modded last. A track without a stat id the game takes is left out.
pub fn track_picks(tracks: &[ProfileTrack], season: &[String]) -> Vec<TrackPick> {
    let style_26 = season.iter().any(|w| w.ends_with("_26"));
    let mut out: Vec<TrackPick> = Vec::new();
    for t in tracks {
        let Ok(id) = u8::try_from(t.stat_id) else {
            continue;
        };
        if id == u8::MAX || !t.playable {
            continue;
        }
        let usable: Vec<&String> = t.events.iter().filter(|e| !e.ends_with("_beta")).collect();
        let weekend = usable
            .iter()
            .find(|e| e.ends_with("_26") == style_26)
            .or_else(|| usable.first())
            .map(|e| (*e).clone())
            .or_else(|| {
                t.modded.then(|| {
                    let code: String = t
                        .code
                        .to_ascii_lowercase()
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                        .collect();
                    format!("rw_{code}{}", if style_26 { "_26" } else { "" })
                })
            });
        let Some(weekend) = weekend.filter(|w| valid_weekend(w)) else {
            continue;
        };
        if out.iter().any(|p| p.weekend == weekend) {
            continue;
        }
        let label = t
            .name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| track_label(&weekend));
        out.push(TrackPick {
            weekend,
            track_stat_id: id,
            label,
            modded: t.modded,
        });
    }
    out.sort_by(|a, b| a.modded.cmp(&b.modded).then_with(|| a.label.cmp(&b.label)));
    out
}

/// One change the player made, in the order made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// The round at `from` (1-based, in the calendar as it stands) moves to `to`.
    Move {
        from: u32,
        to: u32,
    },
    /// The round that was `round` in the game's calendar races `pick` instead.
    Track {
        round: u32,
        pick: TrackPick,
    },
    Swap {
        a: u32,
        b: u32,
    },
    Number {
        driver: u32,
        number: u8,
    },
}

/// A round of the calendar as the changes leave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftRound {
    /// Its place now, 1-based.
    pub round: u32,
    /// Its place in the game's calendar.
    pub was: u32,
    pub weekend: String,
    pub label: String,
    pub completed: bool,
    pub current: bool,
    /// Whether it can move or change track: a round after the current one that hasn't started.
    pub editable: bool,
    /// Its track changed.
    pub retracked: bool,
}

/// A driver as the changes leave the line-up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftDriver {
    pub id: u32,
    pub name: String,
    pub team: Option<u32>,
    pub team_name: Option<String>,
    pub number: Option<u8>,
    pub player: bool,
    /// Its team or number changed.
    pub changed: bool,
}

/// Why a change can't be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    NotEditable,
    Duplicate,
    Player,
    Unknown,
    Same,
    Full,
}

/// The changes the player is making to a career, over the game's last report.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    rounds: Vec<Round>,
    drivers: Vec<Driver>,
    changes: Vec<Change>,
}

struct Replay {
    /// For each place: the game's round index and the weekend it races now.
    calendar: Vec<(usize, String)>,
    tracks: BTreeMap<usize, TrackPick>,
    seats: Vec<(Option<u32>, Option<u8>)>,
}

impl Draft {
    /// A draft over `report`: no changes yet.
    pub fn new(report: &CareerReport) -> Self {
        let rounds = report
            .calendar
            .as_ref()
            .filter(|c| c.ready)
            .map(|c| c.rounds.clone())
            .unwrap_or_default();
        Self {
            rounds,
            drivers: report.drivers.clone().unwrap_or_default(),
            changes: Vec::new(),
        }
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    pub fn changes_calendar(&self) -> bool {
        let calendar = |c: &Change| matches!(c, Change::Move { .. } | Change::Track { .. });
        self.changes.iter().any(calendar)
    }

    pub fn has_calendar(&self) -> bool {
        !self.rounds.is_empty()
    }

    pub fn has_drivers(&self) -> bool {
        !self.drivers.is_empty()
    }

    pub fn clear(&mut self) {
        self.changes.clear();
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.changes.len() {
            self.changes.remove(index);
        }
    }

    fn replay(&self) -> Replay {
        let mut r = Replay {
            calendar: self
                .rounds
                .iter()
                .enumerate()
                .map(|(i, x)| (i, x.weekend.clone()))
                .collect(),
            tracks: BTreeMap::new(),
            seats: self
                .drivers
                .iter()
                .map(|d| (d.team.as_ref().map(|t| t.id), d.number))
                .collect(),
        };
        for c in &self.changes {
            match c {
                Change::Move { from, to } => {
                    let (from, to) = (*from as usize - 1, *to as usize - 1);
                    if from < r.calendar.len() && to < r.calendar.len() {
                        let x = r.calendar.remove(from);
                        r.calendar.insert(to, x);
                    }
                }
                Change::Track { round, pick } => {
                    let was = *round as usize - 1;
                    if let Some(slot) = r.calendar.iter_mut().find(|(i, _)| *i == was) {
                        slot.1 = pick.weekend.clone();
                        r.tracks.insert(was, pick.clone());
                    }
                }
                Change::Swap { a, b } => {
                    if let (Some(x), Some(y)) = (self.driver_index(*a), self.driver_index(*b)) {
                        let (tx, ty) = (r.seats[x].0, r.seats[y].0);
                        r.seats[x].0 = ty;
                        r.seats[y].0 = tx;
                    }
                }
                Change::Number { driver, number } => {
                    if let Some(x) = self.driver_index(*driver) {
                        let had = r.seats[x].1;
                        if let Some(holder) = r
                            .seats
                            .iter()
                            .enumerate()
                            .position(|(i, s)| i != x && s.1 == Some(*number))
                        {
                            r.seats[holder].1 = had;
                        }
                        r.seats[x].1 = Some(*number);
                    }
                }
            }
        }
        r
    }

    fn driver_index(&self, id: u32) -> Option<usize> {
        self.drivers.iter().position(|d| d.id == id)
    }

    fn current_index(&self) -> Option<usize> {
        self.rounds.iter().position(|r| r.current)
    }

    /// The first place a round can move to: the one after the current round, when every round from there on
    /// hasn't started.
    fn movable_from(&self) -> Option<usize> {
        let first = self.current_index().map_or(0, |c| c + 1);
        (first < self.rounds.len() && self.rounds[first..].iter().all(|r| r.editable)).then_some(first)
    }

    pub fn rounds(&self) -> Vec<DraftRound> {
        let r = self.replay();
        r.calendar
            .iter()
            .enumerate()
            .map(|(place, (was, weekend))| {
                let base = &self.rounds[*was];
                let label = r.tracks.get(was).map_or_else(
                    || {
                        if base.track.is_empty() {
                            track_label(weekend)
                        } else {
                            track_label(&base.track)
                        }
                    },
                    |p| p.label.clone(),
                );
                DraftRound {
                    round: place as u32 + 1,
                    was: *was as u32 + 1,
                    weekend: weekend.clone(),
                    label,
                    completed: base.completed,
                    current: base.current,
                    editable: base.editable,
                    retracked: r.tracks.contains_key(was),
                }
            })
            .collect()
    }

    pub fn drivers(&self) -> Vec<DraftDriver> {
        let r = self.replay();
        let team_names: BTreeMap<u32, Option<String>> = self
            .drivers
            .iter()
            .filter_map(|d| d.team.as_ref().map(|t| (t.id, t.name.clone())))
            .collect();
        let mut out: Vec<DraftDriver> = self
            .drivers
            .iter()
            .zip(&r.seats)
            .map(|(d, (team, number))| DraftDriver {
                id: d.id,
                name: d.label(),
                team: *team,
                team_name: team.and_then(|t| team_names.get(&t).cloned().flatten()),
                number: *number,
                player: d.player,
                changed: *team != d.team.as_ref().map(|t| t.id) || *number != d.number,
            })
            .collect();
        out.sort_by(|a, b| {
            (a.team.is_none(), a.team_name.clone(), a.team)
                .cmp(&(b.team.is_none(), b.team_name.clone(), b.team))
                .then_with(|| a.name.cmp(&b.name))
        });
        out
    }

    fn room(&self) -> Result<(), Refusal> {
        if self.changes.len() >= MAX_OPS - 2 {
            return Err(Refusal::Full);
        }
        Ok(())
    }

    /// Moves the round at place `from` to place `to` (both 1-based, in the calendar as it stands).
    pub fn move_round(&mut self, from: u32, to: u32) -> Result<(), Refusal> {
        self.room()?;
        let first = self.movable_from().ok_or(Refusal::NotEditable)? as u32 + 1;
        let last = self.rounds.len() as u32;
        if from == to {
            return Err(Refusal::Same);
        }
        if from < first || to < first || from > last || to > last {
            return Err(Refusal::NotEditable);
        }
        self.changes.push(Change::Move { from, to });
        Ok(())
    }

    /// Races `pick` at the round that was `was` in the game's calendar.
    pub fn set_track(&mut self, was: u32, pick: TrackPick) -> Result<(), Refusal> {
        self.room()?;
        let idx = (was as usize).checked_sub(1).ok_or(Refusal::Unknown)?;
        let base = self.rounds.get(idx).ok_or(Refusal::Unknown)?;
        let current = self.current_index();
        if !base.editable || current.is_some_and(|c| idx <= c) {
            return Err(Refusal::NotEditable);
        }
        let r = self.replay();
        if r.calendar.iter().any(|(i, w)| *w == pick.weekend && *i != idx) {
            return Err(Refusal::Duplicate);
        }
        let now = r.calendar.iter().find(|(i, _)| *i == idx).map(|(_, w)| w.clone());
        if now.as_deref() == Some(pick.weekend.as_str()) {
            return Err(Refusal::Same);
        }
        self.changes
            .retain(|c| !matches!(c, Change::Track { round, .. } if *round == was));
        if base.weekend != pick.weekend {
            self.changes.push(Change::Track { round: was, pick });
        }
        Ok(())
    }

    /// Swaps the seats of two drivers who aren't players.
    pub fn swap(&mut self, a: u32, b: u32) -> Result<(), Refusal> {
        self.room()?;
        if a == b {
            return Err(Refusal::Same);
        }
        for id in [a, b] {
            let d = self
                .driver_index(id)
                .map(|i| &self.drivers[i])
                .ok_or(Refusal::Unknown)?;
            if d.player {
                return Err(Refusal::Player);
            }
        }
        let r = self.replay();
        let (x, y) = (
            self.driver_index(a).unwrap_or(0),
            self.driver_index(b).unwrap_or(0),
        );
        if r.seats[x].0 == r.seats[y].0 {
            return Err(Refusal::Same);
        }
        self.changes.push(Change::Swap { a, b });
        Ok(())
    }

    /// Gives a driver who isn't a player the racing number `number`; another driver who has it takes his.
    pub fn set_number(&mut self, driver: u32, number: u8) -> Result<(), Refusal> {
        self.room()?;
        if number == 0 || number > MAX_NUMBER {
            return Err(Refusal::Unknown);
        }
        let x = self.driver_index(driver).ok_or(Refusal::Unknown)?;
        if self.drivers[x].player {
            return Err(Refusal::Player);
        }
        let r = self.replay();
        if r.seats[x].1 == Some(number) {
            return Err(Refusal::Same);
        }
        if let Some(holder) = r.seats.iter().position(|s| s.1 == Some(number))
            && self.drivers[holder].player
        {
            return Err(Refusal::Player);
        }
        self.changes.push(Change::Number { driver, number });
        Ok(())
    }

    /// The numbers a driver can take: the players' are left out.
    pub fn free_numbers(&self, driver: u32) -> Vec<(u8, Option<String>)> {
        let r = self.replay();
        (1..=MAX_NUMBER)
            .filter_map(|n| {
                let holder = r.seats.iter().position(|s| s.1 == Some(n));
                match holder {
                    Some(h) if self.drivers[h].player => None,
                    Some(h) if self.drivers[h].id == driver => None,
                    Some(h) => Some((n, Some(self.drivers[h].label()))),
                    None => Some((n, None)),
                }
            })
            .collect()
    }

    fn name_of(&self, id: u32) -> String {
        self.driver_index(id)
            .map_or_else(|| format!("Driver {id}"), |i| self.drivers[i].label())
    }

    /// What a change does, in a sentence for the list of changes and the op's label.
    pub fn describe(&self, change: &Change) -> String {
        let text = match change {
            Change::Move { from, to } => format!("Round {from} moves to round {to}"),
            Change::Track { round, pick } => {
                let was = self
                    .rounds
                    .get(*round as usize - 1)
                    .map(|r| track_label(if r.track.is_empty() { &r.weekend } else { &r.track }))
                    .unwrap_or_default();
                format!("{} instead of {was}", pick.label)
            }
            Change::Swap { a, b } => format!("{} and {} swap seats", self.name_of(*a), self.name_of(*b)),
            Change::Number { driver, number } => format!("{} races #{number}", self.name_of(*driver)),
        };
        text.chars().take(MAX_LABEL).collect()
    }

    /// The ops that make the changes on the game's calendar and line-up: the track changes first, at the rounds
    /// the game has them, then one reorder of the rounds after the current one, then the seats and numbers in the
    /// order they were made, each saying what it expects to find.
    pub fn ops(&self) -> Vec<EditOp> {
        let mut out = Vec::new();
        let mut tracks: Vec<(u32, &TrackPick, String)> = Vec::new();
        for c in &self.changes {
            if let Change::Track { round, pick } = c {
                tracks.retain(|(r, _, _)| r != round);
                tracks.push((*round, pick, self.describe(c)));
            }
        }
        tracks.sort_by_key(|(r, _, _)| *r);
        for (round, pick, label) in tracks {
            out.push(EditOp {
                op: SET_ROUND.into(),
                args: json!({
                    "round": round,
                    "weekend": pick.weekend,
                    "verified": true,
                    "track_stat_id": pick.track_stat_id,
                }),
                label: Some(label),
            });
        }
        let replay = self.replay();
        if let Some(first) = self.movable_from() {
            let order: Vec<&str> = replay.calendar[first..].iter().map(|(_, w)| w.as_str()).collect();
            let moved = replay.calendar[first..]
                .iter()
                .enumerate()
                .any(|(k, (i, _))| *i != first + k);
            if moved {
                let label = format!("New order for rounds {} to {}", first + 1, self.rounds.len());
                out.push(EditOp {
                    op: "season.calendar.reorder".into(),
                    args: json!({ "order": order }),
                    label: Some(label),
                });
            }
        }
        let mut seats: Vec<(Option<u32>, Option<u8>)> = self
            .drivers
            .iter()
            .map(|d| (d.team.as_ref().map(|t| t.id), d.number))
            .collect();
        for c in &self.changes {
            match c {
                Change::Swap { a, b } => {
                    let (Some(x), Some(y)) = (self.driver_index(*a), self.driver_index(*b)) else {
                        continue;
                    };
                    let (tx, ty) = (seats[x].0, seats[y].0);
                    out.push(EditOp {
                        op: "drivers.swap".into(),
                        args: json!({ "a": a, "b": b, "expect": { "aTeamStatId": tx, "bTeamStatId": ty } }),
                        label: Some(self.describe(c)),
                    });
                    seats[x].0 = ty;
                    seats[y].0 = tx;
                }
                Change::Number { driver, number } => {
                    let Some(x) = self.driver_index(*driver) else {
                        continue;
                    };
                    let had = seats[x].1;
                    let holder = seats
                        .iter()
                        .enumerate()
                        .position(|(i, s)| i != x && s.1 == Some(*number));
                    out.push(EditOp {
                        op: "drivers.number.set".into(),
                        args: json!({
                            "driverStatId": driver,
                            "number": number,
                            "swap": holder.is_some(),
                            "expect": had.map_or(-1, i32::from),
                        }),
                        label: Some(self.describe(c)),
                    });
                    if let Some(h) = holder {
                        seats[h].1 = had;
                    }
                    seats[x].1 = Some(*number);
                }
                Change::Move { .. } | Change::Track { .. } => {}
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> CareerReport {
        serde_json::from_value(json!({
            "career_id": "c-1",
            "role": "host",
            "version": 4,
            "at": 1765400000000u64,
            "applied": 2,
            "results": [{ "seq": 2, "ok": true, "ops": [{ "op": "drivers.swap", "label": "x", "result": "ok", "error": null }] }],
            "partner": null,
            "calendar": { "ready": true, "current_round": 2, "rounds": [
                { "round": 1, "weekend": "rw_bahrain_26", "track": "bahrain", "track_stat_id": 3, "completed": true, "current": false, "editable": false },
                { "round": 2, "weekend": "rw_suzuka_26", "track": "suzuka", "track_stat_id": 13, "completed": false, "current": true, "editable": false },
                { "round": 3, "weekend": "rw_monaco_26", "track": "monaco", "track_stat_id": 5, "completed": false, "current": false, "editable": true },
                { "round": 4, "weekend": "rw_monza_26", "track": "monza", "track_stat_id": 11, "completed": false, "current": false, "editable": true },
                { "round": 5, "weekend": "rw_abu_dhabi_26", "track": "abu_dhabi", "track_stat_id": 14, "completed": false, "current": false, "editable": true }
            ]},
            "drivers": [
                { "driverStatId": 10, "name": "Ann", "initials": "ANN", "raceNumber": 4, "team": { "teamStatId": 1, "name": "Red" }, "seat": null, "onGrid": true, "player": false },
                { "driverStatId": 11, "name": "Bob", "initials": "BOB", "raceNumber": 7, "team": { "teamStatId": 2, "name": "Blue" }, "seat": null, "onGrid": true, "player": false },
                { "driverStatId": 12, "name": "Cat", "initials": "CAT", "raceNumber": 9, "team": { "teamStatId": 2, "name": "Blue" }, "seat": null, "onGrid": true, "player": true },
                { "driverStatId": 13, "name": null, "initials": "DAN", "raceNumber": null, "team": null, "seat": null, "onGrid": false, "player": false }
            ]
        }))
        .unwrap()
    }

    fn pick(weekend: &str, id: u8, label: &str) -> TrackPick {
        TrackPick {
            weekend: weekend.into(),
            track_stat_id: id,
            label: label.into(),
            modded: false,
        }
    }

    fn batch(seq: u64, ops: Value) -> EditBatch {
        serde_json::from_value(json!({ "seq": seq, "ops": ops })).unwrap()
    }

    fn set_round(round: u32, weekend: &str) -> Value {
        json!({ "op": "season.calendar.set_round", "args": { "round": round, "weekend": weekend } })
    }

    #[test]
    fn the_calendars_weekends_come_newest_change_first_and_the_same_from_any_order_of_batches() {
        let reorder = json!({ "op": "season.calendar.reorder",
                              "args": { "order": ["rw_kyalami_26", "rw_monza_26", "rw_sochi_26"] } });
        let calendar = |racing: &[&str], others: &[&str]| CareerCalendar {
            racing: racing.iter().map(|w| (*w).to_owned()).collect(),
            others: others.iter().map(|w| (*w).to_owned()).collect(),
            ..CareerCalendar::default()
        };
        let mut edits = CareerEdits {
            applied: 3,
            batches: vec![
                batch(
                    1,
                    json!([set_round(3, "rw_mugello_26"), set_round(5, "rw_sochi_26")]),
                ),
                batch(2, json!([{ "op": "drivers.swap", "args": { "a": 1, "b": 2 } }])),
                batch(3, json!([set_round(3, "rw_kyalami_26")])),
            ],
            ..CareerEdits::default()
        };
        let want = calendar(&["rw_kyalami_26", "rw_sochi_26"], &["rw_mugello_26"]);
        assert_eq!(
            edits.calendar(None),
            want,
            "the one whose round went to another comes last"
        );
        edits.batches.reverse();
        assert_eq!(edits.calendar(None), want);
        edits.applied = 1;
        assert_eq!(
            edits.calendar(None),
            CareerCalendar {
                waiting: vec!["rw_kyalami_26".to_owned()],
                ..calendar(&["rw_sochi_26", "rw_mugello_26"], &["rw_kyalami_26"])
            },
            "a change that waits hasn't taken the round yet"
        );
        edits.batches.push(batch(4, json!([reorder])));
        edits.applied = 4;
        assert_eq!(
            edits.calendar(None),
            calendar(
                &["rw_kyalami_26", "rw_monza_26", "rw_sochi_26"],
                &["rw_mugello_26"]
            )
        );
        assert!(CareerEdits::default().calendar(None).is_empty());
    }

    #[test]
    fn a_weekend_that_may_have_lost_its_round_is_unsure_until_the_games_report_decides() {
        let reorder = json!({ "op": "season.calendar.reorder",
                              "args": { "order": ["rw_a", "rw_b", "rw_c"] } });
        let edits = CareerEdits {
            career_id: "7".into(),
            version: 5,
            applied: 2,
            batches: vec![
                batch(1, json!([reorder])),
                batch(2, json!([set_round(3, "rw_d")])),
                batch(3, json!([set_round(4, "rw_e")])),
            ],
        };
        let names = |w: &[&str]| -> Vec<String> { w.iter().map(|w| (*w).to_owned()).collect() };
        let c = edits.calendar(None);
        assert_eq!(c.racing, names(&["rw_d", "rw_a", "rw_b", "rw_c"]));
        assert_eq!(c.unsure, names(&["rw_a", "rw_b", "rw_c"]));
        assert_eq!((&c.others, &c.waiting), (&names(&["rw_e"]), &names(&["rw_e"])));
        let report = |applied: u64, rounds: &[&str]| -> CareerReport {
            let rounds: Vec<Value> = rounds
                .iter()
                .enumerate()
                .map(|(i, w)| json!({ "round": i + 1, "weekend": w }))
                .collect();
            serde_json::from_value(json!({ "career_id": "7", "version": 4, "applied": applied,
                                           "calendar": { "rounds": rounds } }))
            .unwrap()
        };
        let seen = edits.calendar(Some(&report(2, &["rw_a", "rw_d", "rw_c"])));
        assert_eq!(seen.unsure, names(&["rw_b"]), "the change took round 2");
        assert_eq!(seen.weekends(), c.weekends(), "both PCs keep the same tracks");
        let refused = edits.calendar(Some(&report(2, &["rw_a", "rw_b", "rw_c"])));
        assert_eq!(refused.unsure, names(&["rw_d"]), "a change the game refused");
        assert_eq!(edits.calendar(Some(&report(2, &[]))), c);
    }

    #[test]
    fn a_calendar_changed_by_one_saved_batch_races_all_its_rounds() {
        let weekends = [
            (2, "rw_bahrain"),
            (3, "rw_montreal"),
            (4, "rw_austria"),
            (5, "rw_silveac"),
            (6, "rw_spa_francorchamps"),
            (7, "rw_triohon"),
            (8, "rw_mugello"),
            (9, "rw_madrid"),
            (10, "rw_baku"),
            (11, "rw_singapore"),
            (12, "rw_anderst"),
            (13, "rw_brazil"),
            (14, "rw_hockenheim_2001"),
            (15, "rw_sochi"),
            (16, "rw_abu_dhabi"),
        ];
        let mut ops: Vec<Value> = weekends.iter().map(|(r, w)| set_round(*r, w)).collect();
        ops.push(json!({ "op": "drivers.swap", "args": { "a": 1, "b": 2 } }));
        let mut one = batch(1, json!(ops));
        one.applied_version = Some(16);
        let edits = CareerEdits {
            version: 32,
            applied: 1,
            batches: vec![one],
            ..CareerEdits::default()
        };
        let calendar = edits.calendar(None);
        assert_eq!(calendar.racing, weekends.map(|(_, w)| w));
        assert!(calendar.others.is_empty());
    }

    #[test]
    fn report_reads_and_names_its_file() {
        let r = report();
        assert_eq!(r.results[0].ops[0].result, "ok");
        assert_eq!(r.drivers.as_ref().unwrap()[3].label(), "DAN");
        let path = report_path(Path::new("/g"), "a/b c");
        assert_eq!(
            path,
            Path::new("/g/swofty/addons/swofty.coop-career-editor/careers/a_b_c.json")
        );
        assert_eq!(report_name(""), "unknown");
    }

    #[test]
    fn read_report_skips_another_careers_file() {
        let dir = std::env::temp_dir().join(format!("career-edits-{}", std::process::id()));
        let path = report_path(&dir, "c-1");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"career_id":"c-2"}"#).unwrap();
        assert!(read_report(&dir.join("data"), &dir, "c-1").is_none());
        std::fs::write(&path, r#"{"career_id":"c-1","calendar":null,"drivers":null}"#).unwrap();
        assert!(read_report(&dir.join("data"), &dir, "c-1").is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_report_still_reads_once_the_sessions_end_moved_it_out_of_the_game_folder() {
        let root = std::env::temp_dir().join(format!("career-edits-kept-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let (data, game) = (root.join("data"), root.join("game"));
        let path = report_path(&game, "c-1");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"career_id":"c-1","version":3}"#).unwrap();
        storage::keep(&data, &game, EDITOR_ADDON, &Default::default()).unwrap();
        assert!(!path.exists());
        assert_eq!(read_report(&data, &game, "c-1").map(|r| r.version), Some(3));
        std::fs::remove_dir_all(&root).ok();
    }

    /// The file a session's game writes for `career` at save `version`, `age` seconds ago.
    fn game_writes(game: &Path, career: &str, version: i64, age: u64) {
        let path = report_path(game, career);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = json!({ "career_id": career, "version": version }).to_string();
        std::fs::write(&path, text).unwrap();
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(at).unwrap();
    }

    #[test]
    fn the_newest_report_of_this_career_wins_over_several_sessions() {
        let root = std::env::temp_dir().join(format!("career-edits-newest-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let (data, game) = (root.join("data"), root.join("game"));
        let read = |career: &str| read_report(&data, &game, career).map(|r| r.version);
        let end = || storage::keep(&data, &game, EDITOR_ADDON, &Default::default()).unwrap();
        let play = || storage::put_back(&data, &game, EDITOR_ADDON, &Default::default()).unwrap();

        game_writes(&game, "c-1", 1, 400);
        end();
        assert_eq!((read("c-1"), read("c-2")), (Some(1), None));
        play();
        assert_eq!(read("c-1"), Some(1), "while the next session runs");
        game_writes(&game, "c-1", 2, 300);
        game_writes(&game, "c-2", 9, 100);
        end();
        assert_eq!((read("c-1"), read("c-2")), (Some(2), Some(9)));

        game_writes(&game, "c-1", 1, 350);
        assert_eq!(read("c-1"), Some(2), "an older copy left in the game folder");
        game_writes(&game, "c-1", 3, 50);
        assert_eq!(read("c-1"), Some(3), "a newer copy in the game folder");
        assert_eq!(read("c-3"), None);
        std::fs::remove_dir_all(&root).ok();
    }

    /// The server's tests (tests/test_coop_edit_path.py) queue these ops, and the add-on's (native/test/path_test.cpp)
    /// apply what the server then hands the games: change all three together.
    #[test]
    fn a_modded_track_goes_out_as_the_server_and_the_addon_take_it() {
        let mut d = Draft::new(&report());
        d.set_track(4, pick("rw_hockenheim_26", 43, "Hockenheim"))
            .unwrap();
        d.move_round(5, 3).unwrap();
        assert_eq!(
            serde_json::to_value(d.ops()).unwrap(),
            json!([
                { "op": "season.calendar.set_round",
                  "args": { "round": 4, "weekend": "rw_hockenheim_26", "verified": true, "track_stat_id": 43 },
                  "label": "Hockenheim instead of Monza" },
                { "op": "season.calendar.reorder",
                  "args": { "order": ["rw_abu_dhabi_26", "rw_monaco_26", "rw_hockenheim_26"] },
                  "label": "New order for rounds 3 to 5" }
            ])
        );
    }

    #[test]
    fn labels_read_like_tracks() {
        assert_eq!(track_label("rw_abu_dhabi_26"), "Abu Dhabi");
        assert_eq!(track_label("usa"), "USA");
        assert_eq!(track_label("monza"), "Monza");
    }

    #[test]
    fn picks_follow_the_seasons_style() {
        let t = |code: &str, id: u32, events: &[&str], playable: bool, modded: bool, name: Option<&str>| {
            ProfileTrack {
                code: code.into(),
                stat_id: id,
                events: events.iter().map(|e| (*e).to_owned()).collect(),
                playable,
                modded,
                name: name.map(str::to_owned),
                addon: None,
            }
        };
        let tracks = vec![
            t("suzuka", 13, &["rw_suzuka", "rw_suzuka_26"], true, false, None),
            t(
                "bahrain",
                3,
                &["rw_bahrain_beta", "rw_bahrain"],
                true,
                false,
                None,
            ),
            t("portimao", 28, &["rw_portimao"], false, false, None),
            t("okayama", 43, &[], true, true, Some("Okayama")),
            t("big", 255, &[], true, true, None),
        ];
        let picks = track_picks(&tracks, &["rw_monza_26".to_owned()]);
        let got: Vec<(&str, u8, bool)> = picks
            .iter()
            .map(|p| (p.weekend.as_str(), p.track_stat_id, p.modded))
            .collect();
        assert_eq!(
            got,
            [
                ("rw_bahrain", 3, false),
                ("rw_suzuka_26", 13, false),
                ("rw_okayama_26", 43, true)
            ]
        );
        let round = |weekend: &str, id: u32, editable: bool| Round {
            round: 1,
            weekend: weekend.into(),
            track: String::new(),
            track_stat_id: Some(id),
            completed: false,
            current: false,
            editable,
        };
        let calendar = |rounds| Calendar {
            ready: true,
            reason: None,
            current_round: None,
            rounds,
        };
        let right = calendar(vec![
            round("rw_okayama_26", 43, true),
            round("rw_suzuka_26", 13, true),
        ]);
        assert!(wrong_tracks(&right, &tracks, true).is_empty());
        let wrong = calendar(vec![
            round("rw_okayama_26", 13, true),
            round("rw_sepang_26", 60, true),
            round("rw_gone_26", 61, false),
        ]);
        assert_eq!(
            wrong_tracks(&wrong, &tracks, true),
            ["rw_okayama_26", "rw_sepang_26"]
        );
        assert_eq!(
            wrong_tracks(&wrong, &tracks, false),
            ["rw_okayama_26"],
            "sepang can be a track only the game adds"
        );
        let old = track_picks(&tracks, &["rw_monza".to_owned()]);
        assert_eq!(old[1].weekend, "rw_suzuka");
        assert_eq!(old[2].weekend, "rw_okayama");
    }

    #[test]
    fn calendar_changes_make_set_rounds_then_one_reorder() {
        let mut d = Draft::new(&report());
        assert_eq!(d.move_round(2, 3), Err(Refusal::NotEditable));
        assert_eq!(d.move_round(5, 3), Ok(()));
        let names: Vec<String> = d.rounds().iter().map(|r| r.weekend.clone()).collect();
        assert_eq!(names[2..], ["rw_abu_dhabi_26", "rw_monaco_26", "rw_monza_26"]);
        assert_eq!(
            d.set_track(2, pick("rw_spa_26", 10, "Spa")),
            Err(Refusal::NotEditable)
        );
        assert_eq!(
            d.set_track(4, pick("rw_monaco_26", 5, "Monaco")),
            Err(Refusal::Duplicate)
        );
        assert_eq!(d.set_track(4, pick("rw_imola_26", 27, "Imola")), Ok(()));
        assert_eq!(d.set_track(4, pick("rw_spa_26", 10, "Spa")), Ok(()));
        assert_eq!(d.changes().len(), 2);
        let rounds = d.rounds();
        assert_eq!(rounds[4].label, "Spa");
        assert!(rounds[4].retracked && rounds[4].was == 4);
        let ops = d.ops();
        assert_eq!(ops.len(), 2);
        assert_eq!(ops[0].op, "season.calendar.set_round");
        assert_eq!(
            ops[0].args,
            json!({ "round": 4, "weekend": "rw_spa_26", "verified": true, "track_stat_id": 10 })
        );
        assert_eq!(ops[0].label.as_deref(), Some("Spa instead of Monza"));
        assert_eq!(ops[1].op, "season.calendar.reorder");
        assert_eq!(
            ops[1].args,
            json!({ "order": ["rw_abu_dhabi_26", "rw_monaco_26", "rw_spa_26"] })
        );
    }

    #[test]
    fn moving_back_sends_no_reorder() {
        let mut d = Draft::new(&report());
        d.move_round(3, 5).unwrap();
        d.move_round(5, 3).unwrap();
        assert!(d.ops().is_empty());
        d.set_track(3, pick("rw_monaco_26", 5, "Monaco")).unwrap_err();
    }

    #[test]
    fn seats_and_numbers_expect_what_the_earlier_changes_leave() {
        let mut d = Draft::new(&report());
        assert_eq!(d.swap(10, 12), Err(Refusal::Player));
        assert_eq!(d.swap(10, 10), Err(Refusal::Same));
        d.swap(10, 11).unwrap();
        d.swap(10, 13).unwrap();
        assert_eq!(d.set_number(11, 9), Err(Refusal::Player));
        d.set_number(13, 4).unwrap();
        assert!(d.free_numbers(10).iter().all(|(n, _)| *n != 9));
        let ops = d.ops();
        assert_eq!(ops.len(), 3);
        assert_eq!(
            ops[0].args,
            json!({ "a": 10, "b": 11, "expect": { "aTeamStatId": 1, "bTeamStatId": 2 } })
        );
        assert_eq!(
            ops[1].args,
            json!({ "a": 10, "b": 13, "expect": { "aTeamStatId": 2, "bTeamStatId": null } })
        );
        assert_eq!(
            ops[2].args,
            json!({ "driverStatId": 13, "number": 4, "swap": true, "expect": -1 })
        );
        assert_eq!(ops[1].label.as_deref(), Some("Ann and DAN swap seats"));
        let drivers = d.drivers();
        let ann = drivers.iter().find(|x| x.id == 10).unwrap();
        assert_eq!((ann.team, ann.number, ann.changed), (None, None, true));
        let dan = drivers.iter().find(|x| x.id == 13).unwrap();
        assert_eq!((dan.team, dan.number), (Some(2), Some(4)));
        d.remove(0);
        assert_eq!(
            d.ops()[0].args["expect"],
            json!({ "aTeamStatId": 1, "bTeamStatId": null })
        );
    }

    #[test]
    fn the_calendar_waits_only_until_a_save_took_its_batch() {
        let edits = |version: u64, applied: u64, batches: Value| -> CareerEdits {
            serde_json::from_value(json!({
                "career_id": "c-1", "version": version, "applied": applied, "batches": batches,
            }))
            .unwrap()
        };
        let batch = |seq: u64, op: &str, saved: Option<u64>| json!({ "seq": seq, "base_version": 4, "ops": [{ "op": op, "args": {} }], "applied_version": saved });
        let (order, swap) = ("season.calendar.reorder", "drivers.swap");
        let mut r = report();
        assert_eq!((r.version, r.applied), (4, 2));
        let hold = |r: &CareerReport, e: CareerEdits| e.calendar_hold(r);

        assert_eq!(hold(&r, edits(4, 2, json!([batch(3, swap, None)]))), None);
        let two = json!([batch(3, order, None), batch(4, swap, None), batch(5, order, None)]);
        assert_eq!(hold(&r, edits(4, 2, two)), Some(CalendarHold::Waiting(5)));

        let went = |op: &str, result: &str| -> Vec<BatchOutcome> {
            let ops = json!([{ "op": op, "label": "", "result": result }]);
            serde_json::from_value(json!([{ "seq": 3, "ok": result == "ok", "ops": ops }])).unwrap()
        };
        r.applied = 3;
        r.results = went(order, "refused");
        let waits = edits(4, 2, json!([batch(3, order, None)]));
        assert_eq!(hold(&r, waits), Some(CalendarHold::Waiting(3)), "no save yet");
        let saved = edits(5, 3, json!([batch(3, order, Some(5))]));
        assert_eq!(hold(&r, saved), None, "a refused batch is taken in as well");
        r.role = "partner".into();
        let saved = edits(5, 3, json!([batch(3, order, Some(5))]));
        assert_eq!(hold(&r, saved), None, "the other player hosted");

        assert_eq!(
            hold(&r, edits(4, 2, json!([]))),
            None,
            "refused, so nothing moved"
        );
        r.results = went(swap, "ok");
        assert_eq!(hold(&r, edits(4, 2, json!([]))), None, "only seats changed");
        r.results = went(order, "ok");
        let dropped = edits(4, 2, json!([]));
        assert_eq!(hold(&r, dropped), Some(CalendarHold::Outdated));
        assert_eq!(hold(&r, edits(6, 2, json!([]))), None, "a later save ends it");
    }

    #[test]
    fn a_report_from_before_the_last_saved_batch_holds_the_calendar() {
        let edits = |version: u64, batches: Value| -> CareerEdits {
            serde_json::from_value(json!({
                "career_id": "c-1", "version": version, "applied": 3, "batches": batches,
            }))
            .unwrap()
        };
        let kept = json!([{
            "seq": 3, "base_version": 4, "applied_version": 5,
            "ops": [{ "op": "season.calendar.reorder", "args": {} }],
        }]);
        let mut r = report();
        assert_eq!((r.version, r.applied), (4, 2));
        let held = Some(CalendarHold::Outdated);
        assert_eq!(edits(5, kept.clone()).calendar_hold(&r), held);
        assert_eq!(
            edits(5, json!([])).calendar_hold(&r),
            held,
            "the server let go of it"
        );

        r.version = 5;
        assert_eq!(
            edits(7, kept).calendar_hold(&r),
            None,
            "it loaded the save with it"
        );
        assert_eq!(edits(5, json!([])).calendar_hold(&r), None);
        r.version = 4;
        r.applied = 3;
        assert_eq!(
            edits(5, json!([])).calendar_hold(&r),
            None,
            "it made the change itself"
        );
    }

    #[test]
    fn pending_leaves_out_what_a_save_took() {
        let edits: CareerEdits = serde_json::from_value(json!({
            "career_id": "c-1", "version": 5, "applied": 2,
            "batches": [
                { "seq": 4, "base_version": 5, "ops": [], "by": "u", "at": 1, "applied_version": null },
                { "seq": 2, "base_version": 3, "ops": [], "by": "u", "at": 1, "applied_version": 4 },
                { "seq": 3, "base_version": 4, "ops": [{ "op": "drivers.contracts.repair", "args": {} }], "by": "u", "at": 1, "applied_version": null }
            ]
        }))
        .unwrap();
        let seqs: Vec<u64> = edits.pending().iter().map(|b| b.seq).collect();
        assert_eq!(seqs, [3, 4]);
    }
}
