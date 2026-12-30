//! Reading the files a bundle sends: the tail of a log, both ends of one too long to send whole, and whether
//! two files are the same.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use memchr::memmem::Finder;

use crate::diagnostics::known_problems;

use super::{
    EVIDENCE_KEEP, GAP_NOTE, LOADER_KEEP, PHYSICS_KEEP, REFUSALS_KEEP, ROOM_KEEP, SESSION_KEEP, WINDOW_KEEP,
    size,
};

/// The loader's line for the start of the window stage (native/src/loader/version.c stage_window).
const WINDOW_STAGE: &[u8] = b"] stage: window (";
/// What the loader and the game write around the load of a session, a practice, a qualifying or a race: the load and the
/// session opening, each player's race status and ready reports, a player the host's game removed for not being ready
/// in time, and the header of a load-stall report, whose stacks have a file of their own. They tell
/// which player a multiplayer load waited for.
pub(super) const SESSION_LOAD: [&str; 13] = [
    "] flow \"StateLoadSession\" ",
    "] flow \"StateSession\" ",
    "NETWORK: setMyRaceStatus: ",
    "[makeTyreAllocationExitDecision]",
    "monitor policy: ",
    "handlePlayerMessage: MESSAGE Player IX",
    "Policy triggers super-ready",
    "Ready System reports an Apocalypse",
    "is not in monitor. Kicking",
    "GameSessionManager::onConnectionLeft(",
    "Handling eSystemMessageID_KickRequest",
    "onLeavingSession: reason",
    "[stall] load-stall report ",
];
/// Lines a cut log keeps of the part left out, at most `keep` bytes of them and one `share`th of the log's room. The
/// groups never take each other's place.
#[derive(Debug)]
pub(super) struct Group {
    pub(super) lines: &'static [&'static str],
    pub(super) keep: u64,
    share: u64,
    /// What they are, for the note that says the limit was reached.
    name: &'static str,
}

/// What a live session log of the F1 Manager multiplayer module keeps. Its many frames, boards and `hello`s are not
/// among them, nor are the core's `command` calls, since each stands beside the order it carries out. A line belongs to
/// the first group that names it.
pub(super) const ROOM_LINES: [Group; ROOM_GROUPS] = [
    Group {
        lines: &ROOM_ORDERS,
        keep: ROOM_KEEP,
        share: 4,
        name: "the room's orders",
    },
    Group {
        lines: &ROOM_TURNS,
        keep: ROOM_KEEP,
        share: 8,
        name: "the room's lines",
    },
    Group {
        lines: &ROOM_REFUSALS,
        keep: REFUSALS_KEEP,
        share: 16,
        name: "the game's refusals",
    },
    Group {
        lines: &ROOM_CARS,
        keep: ROOM_KEEP,
        share: 8,
        name: "the cars' lines",
    },
];
const ROOM_GROUPS: usize = 4;
pub(super) const ROOM_ORDERS: [&str; 3] = [
    r#""kind":"command""#,
    r#""kind":"command_result""#,
    r#""event":"race.local_command""#,
];
/// The course of a room: who comes, goes or is lost, the career's days and loads, the sessions and their starts, the
/// notices and what could not be sent. Few and short lines, a few KB an hour.
pub(super) const ROOM_TURNS: [&str; 31] = [
    r#""dir":"notice""#,
    r#""kind":"notice""#,
    r#""kind":"starting""#,
    r#""kind":"session""#,
    r#""kind":"session_end""#,
    r#""kind":"stage""#,
    r#""kind":"career""#,
    r#""kind":"bye""#,
    r#""kind":"ready""#,
    r#""kind":"unready""#,
    r#""kind":"blocked""#,
    r#""kind":"stale""#,
    r#""event":"state_changed""#,
    r#""event":"weekend_stage_changed""#,
    r#""event":"session_started""#,
    r#""event":"session_ended""#,
    r#""event":"day_advanced""#,
    r#""event":"continue_pressed""#,
    r#""event":"gate."#,
    r#""dir":"press""#,
    r#""dir":"serve""#,
    r#""dir":"link""#,
    r#""dir":"send_error""#,
    r#""dir":"read_timeout""#,
    r#""dir":"late""#,
    r#""dir":"hold""#,
    r#""dir":"day""#,
    r#""dir":"unsent""#,
    r#""dir":"ai""#,
    r#""method":"import""#,
    r#""method":"set_human_teams""#,
];
/// The players' cars in the host's game: fuel, lap, pit state and damage, once a minute and with some orders.
pub(super) const ROOM_CARS: [&str; 1] = [r#""dir":"car""#];
/// What a room can say again and again with only the time and the id changed: a car's set-up order, sent on every
/// change of the screen, and the answer to an earlier one a later one replaced.
const RESENT: [&str; 2] = [r#""command":"car_setup""#, r#""status":"replaced""#];
/// The part of such a line that says what was set. The rest before the car, with who sent it, the event and the stage,
/// names the setting: only the last line kept of a setting is one that can come again.
const SET: (&[u8], &[u8]) = (br#""args":"#, br#""car":"#);
/// For how many settings the last line is remembered.
const RESENT_REMEMBERED: usize = 32;
/// The numbers that alone tell two sendings of one line apart.
const COUNTERS: [&[u8]; 2] = [br#""at_ms":"#, br#""id":"#];
/// A call the game refused, with its reason.
pub(super) const ROOM_REFUSALS: [&str; 1] = [r#""status":{"reason""#];
const SEARCH_CHUNK: u64 = 1 << 20;
/// How often the end of a room's log makes way for just the lines kept so far, before it makes way for all that may be
/// kept, as another log's does at once.
const TAIL_TRIES: u32 = 4;
const COMPARE_BLOCK: usize = 64 << 10;

/// How much of a log's left-out part is searched: of each line its first `line` bytes, and of each stretch its
/// last `bytes`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Scan {
    pub(super) line: u64,
    pub(super) bytes: u64,
}

pub(super) const SCAN: Scan = Scan {
    line: 64 << 10,
    bytes: 256 << 20,
};

/// What [`Scan`] kept the search for known problems from reading.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Missed {
    pub(super) long_lines: u64,
    pub(super) bytes: u64,
}

impl Missed {
    pub(super) fn note(self) -> Option<String> {
        let mut parts = Vec::new();
        if self.bytes > 0 {
            parts.push(format!("{} not searched for known problems", size(self.bytes)));
        }
        if self.long_lines > 0 {
            parts.push(format!(
                "{} line(s) searched for known problems only at their start",
                self.long_lines
            ));
        }
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

pub(super) fn read_tail(path: &Path, cap: u64) -> std::io::Result<(Vec<u8>, bool)> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    if len <= cap {
        let mut data = Vec::with_capacity(len as usize);
        f.read_to_end(&mut data)?;
        return Ok((data, false));
    }
    f.seek(SeekFrom::Start(len - cap))?;
    let mut data = Vec::with_capacity(cap as usize);
    f.take(cap).read_to_end(&mut data)?;
    if let Some(nl) = data
        .iter()
        .position(|&b| b == b'\n')
        .filter(|&i| i < data.len() / 4)
    {
        data.drain(..=nl);
    }
    Ok((data, true))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Cut {
    None,
    Tail,
    Middle { head: u64, tail: u64 },
    Window { head: u64, window: u64, tail: u64 },
}

pub(super) fn kept_head(path: &Path, cap: u64) -> u64 {
    let name = file_name(path);
    if name.starts_with("loader") && name.ends_with(".log") && cap >= GAP_NOTE * 4 {
        LOADER_KEEP.min(cap / 2)
    } else {
        0
    }
}

#[cfg(test)]
pub(super) fn read_cut(path: &Path, cap: u64, head: u64) -> std::io::Result<(Vec<u8>, Cut)> {
    read_cut_within(path, cap, head, SCAN, &[]).map(|(data, cut, _)| (data, cut))
}

/// The end of a log and what of the rest is worth its place: the known-problem lines, those of session loads and
/// those of the groups in `also`.
pub(super) fn read_cut_within(
    path: &Path,
    cap: u64,
    head: u64,
    scan: Scan,
    also: &'static [Group],
) -> std::io::Result<(Vec<u8>, Cut, Missed)> {
    let len = std::fs::metadata(path)?.len();
    if len <= cap || head == 0 {
        let (data, cut) = read_tail(path, cap)?;
        let cut = if cut { Cut::Tail } else { Cut::None };
        return Ok((data, cut, Missed::default()));
    }
    let mut data = read_head(path, head)?;
    if let Some(nl) = data.iter().rposition(|&b| b == b'\n') {
        data.truncate(nl + 1);
    } else {
        data.push(b'\n');
    }
    let head = data.len() as u64;
    let rest = cap.saturating_sub(head + GAP_NOTE);
    let room = Room::of(rest, also);
    if let Some((at, window)) = window_stage(path, head, len, rest, scan.bytes)? {
        let end = at + window.len() as u64;
        let tail_cap = rest.saturating_sub(window.len() as u64 + GAP_NOTE);
        let (mut tail, _) = read_tail(path, tail_cap)?;
        let mut first = Evidence::new(also);
        let mut second = Evidence::new(also);
        let mut half = room;
        half.physics /= 2;
        first.scan(path, head, at, half, scan)?;
        second.scan(path, end, len - tail.len() as u64, room.less(first.used), scan)?;
        if !first.is_empty() || !second.is_empty() {
            let scanned = len - tail.len() as u64;
            let physics = first.used.physics + second.used.physics > 0;
            tail = read_tail(
                path,
                tail_cap.saturating_sub(room.reserve(physics) + 8 * GAP_NOTE),
            )?
            .0;
            second.scan(
                path,
                scanned,
                len - tail.len() as u64,
                room.less(first.used),
                scan,
            )?;
        }
        data.extend_from_slice(gap_note(at - head, len).as_bytes());
        first.append_to(&mut data);
        data.extend_from_slice(&window);
        data.extend_from_slice(gap_note(len.saturating_sub(end + tail.len() as u64), len).as_bytes());
        second.append_to(&mut data);
        data.extend_from_slice(&tail);
        let missed = Missed {
            long_lines: first.missed.long_lines + second.missed.long_lines,
            bytes: first.missed.bytes + second.missed.bytes,
        };
        return Ok((
            data,
            Cut::Window {
                head,
                window: window.len() as u64,
                tail: tail.len() as u64,
            },
            missed,
        ));
    }
    let (mut tail, _) = read_tail(path, rest)?;
    let mut kept = Evidence::new(also);
    kept.scan(path, head, len - tail.len() as u64, room, scan)?;
    let notes = GAP_NOTE * if also.is_empty() { 2 } else { 3 };
    let physics_notes = |kept: &Evidence| if kept.used.physics > 0 { 2 * GAP_NOTE } else { 0 };
    let mut tries = 0;
    while !kept.is_empty()
        && !tail.is_empty()
        && tail.len() as u64 + kept.len() + notes + physics_notes(&kept) > rest
    {
        // A room's log keeps as much of its end as it can. The part the end gives up can hold such lines too, so each
        // try needs a little more room than the one before.
        let reserved = if !also.is_empty() && tries < TAIL_TRIES {
            kept.len()
        } else {
            room.reserve(kept.used.physics > 0)
        };
        tries += 1;
        let scanned = len - tail.len() as u64;
        tail = read_tail(path, rest.saturating_sub(reserved + notes + physics_notes(&kept)))?.0;
        kept.scan(path, scanned, len - tail.len() as u64, room, scan)?;
    }
    let left = len.saturating_sub(head + tail.len() as u64);
    data.extend_from_slice(gap_note(left, len).as_bytes());
    kept.append_to(&mut data);
    data.extend_from_slice(&tail);
    Ok((
        data,
        Cut::Middle {
            head,
            tail: tail.len() as u64,
        },
        kept.missed,
    ))
}

/// The physics lines (bodies and cars that are not finite), which come long before the crash they lead to.
pub(super) const PHYSICS_LINES: &str = "] [phys] ";

/// Bytes of kept lines, of each kind. The kinds have a limit each, so the lines of many session loads never take the
/// place of a known problem's.
#[derive(Debug, Clone, Copy, Default)]
struct Room {
    problems: u64,
    loads: u64,
    physics: u64,
    also: [u64; ROOM_GROUPS],
}

impl Room {
    fn of(rest: u64, also: &[Group]) -> Self {
        Self {
            problems: EVIDENCE_KEEP.min(rest / 4),
            loads: SESSION_KEEP.min(rest / 8),
            physics: if also.is_empty() {
                PHYSICS_KEEP.min(rest / 8)
            } else {
                0
            },
            also: std::array::from_fn(|i| also.get(i).map_or(0, |g| g.keep.min(rest / g.share))),
        }
    }

    fn less(self, used: Self) -> Self {
        Self {
            problems: self.problems.saturating_sub(used.problems),
            loads: self.loads.saturating_sub(used.loads),
            physics: self.physics.saturating_sub(used.physics),
            also: std::array::from_fn(|i| self.also[i].saturating_sub(used.also[i])),
        }
    }

    /// What the end of a log gives up for these lines: physics lines take room only once some were found.
    fn reserve(mut self, physics: bool) -> u64 {
        if !physics {
            self.physics = 0;
        }
        self.total()
    }

    fn total(self) -> u64 {
        self.problems + self.loads + self.physics + self.also.iter().sum::<u64>()
    }
}

/// The lines of a part of a log that Send Logs leaves out which the known-problem checks match on, those of its
/// session loads ([`SESSION_LOAD`]) and, of a room's log, those of `also` ([`ROOM_LINES`]), in the log's order.
#[derive(Default)]
struct Evidence {
    data: Vec<u8>,
    lines: usize,
    used: Room,
    problems_capped: bool,
    loads_capped: bool,
    also: &'static [Group],
    also_capped: [bool; ROOM_GROUPS],
    also_room: [u64; ROOM_GROUPS],
    /// The first physics lines, then the last ones, and how many between them were dropped.
    first_physics: Vec<u8>,
    last_physics: VecDeque<Vec<u8>>,
    last_physics_len: usize,
    physics_dropped: usize,
    missed: Missed,
    /// The last kept line of each setting, newest first: its setting and the whole of it, both [`uncounted`].
    resent: VecDeque<(Vec<u8>, Vec<u8>)>,
}

impl Evidence {
    fn new(also: &'static [Group]) -> Self {
        Self {
            also,
            ..Self::default()
        }
    }

    fn len(&self) -> u64 {
        (self.data.len() + self.first_physics.len() + self.last_physics_len) as u64
    }

    /// Keeps `line` among the first or the last physics lines, each half of `room`.
    fn keep_physics(&mut self, mut line: Vec<u8>, room: u64) {
        if line.last() != Some(&b'\n') {
            line.push(b'\n');
        }
        let half = (room / 2) as usize;
        if self.last_physics.is_empty()
            && self.physics_dropped == 0
            && self.first_physics.len() + line.len() <= half
        {
            self.first_physics.append(&mut line);
        } else {
            self.last_physics_len += line.len();
            self.last_physics.push_back(line);
        }
        while self.last_physics_len > half {
            let Some(old) = self.last_physics.pop_front() else {
                break;
            };
            self.last_physics_len -= old.len();
            self.physics_dropped += 1;
        }
        self.used.physics = (self.first_physics.len() + self.last_physics_len) as u64;
    }

    fn is_empty(&self) -> bool {
        self.used.physics == 0
            && self.physics_dropped == 0
            && self.lines == 0
            && !self.problems_capped
            && !self.loads_capped
            && !self.also_capped.contains(&true)
    }

    /// Adds the matching lines of `from..to`, a part of the file that starts and ends at a line start, while
    /// all of this evidence fits in `room`; reads the part line by line, never whole, as far as `limits` goes.
    fn scan(&mut self, path: &Path, from: u64, to: u64, room: Room, limits: Scan) -> std::io::Result<()> {
        self.also_room = room.also;
        // The whole part is read even with every limit reached, for its last physics lines.
        if from >= to {
            return Ok(());
        }
        let problems: Vec<Finder> = known_problems::log_needles().iter().map(Finder::new).collect();
        let physics = Finder::new(PHYSICS_LINES);
        let loads = SESSION_LOAD.map(Finder::new);
        let resent = RESENT.map(Finder::new);
        let also: Vec<Vec<Finder>> = self
            .also
            .iter()
            .map(|g| g.lines.iter().map(Finder::new).collect())
            .collect();
        let mut f = std::fs::File::open(path)?;
        let start = from.max(to.saturating_sub(limits.bytes));
        f.seek(SeekFrom::Start(start))?;
        let mut reader = BufReader::with_capacity(SEARCH_CHUNK as usize, f.take(to - start));
        if start > from {
            self.missed.bytes += start - from + reader.skip_until(b'\n')? as u64;
        }
        let mut line = Vec::new();
        loop {
            line.clear();
            if (&mut reader).take(limits.line).read_until(b'\n', &mut line)? == 0 {
                return Ok(());
            }
            if line.len() as u64 == limits.line
                && line.last() != Some(&b'\n')
                && reader.skip_until(b'\n')? > 1
            {
                self.missed.long_lines += 1;
            }
            let (used, room, capped) = if holds_any(&line, &problems) {
                (&mut self.used.problems, room.problems, &mut self.problems_capped)
            } else if holds_any(&line, &loads) {
                (&mut self.used.loads, room.loads, &mut self.loads_capped)
            } else if let Some(i) = also.iter().position(|g| holds_any(&line, g)) {
                (&mut self.used.also[i], room.also[i], &mut self.also_capped[i])
            } else {
                if physics.find(&line).is_some() {
                    self.keep_physics(line.clone(), room.physics);
                }
                continue;
            };
            if *capped {
                continue;
            }
            let again = (!also.is_empty() && holds_any(&line, &resent)).then(|| {
                let key = uncounted(&line);
                (setting(&key), key)
            });
            if again.as_ref().is_some_and(|line| self.resent.contains(line)) {
                continue;
            }
            if line.last() != Some(&b'\n') {
                line.push(b'\n');
            }
            if *used + line.len() as u64 > room {
                *capped = true;
                continue;
            }
            *used += line.len() as u64;
            self.data.extend_from_slice(&line);
            self.lines += 1;
            if let Some((slot, key)) = again {
                self.resent.retain(|(other, _)| *other != slot);
                self.resent.truncate(RESENT_REMEMBERED - 1);
                self.resent.push_front((slot, key));
            }
        }
    }

    fn append_to(&self, out: &mut Vec<u8>) {
        self.append_problems(out);
        self.append_physics(out);
    }

    fn append_physics(&self, out: &mut Vec<u8>) {
        if self.used.physics == 0 && self.physics_dropped == 0 {
            return;
        }
        let kept = self.first_physics.iter().filter(|&&b| b == b'\n').count() + self.last_physics.len();
        out.extend_from_slice(
            format!("[swofty: {kept} physics line(s) from the part left out, the first and last ones]\n")
                .as_bytes(),
        );
        out.extend_from_slice(&self.first_physics);
        if self.physics_dropped > 0 {
            let dropped = self.physics_dropped;
            out.extend_from_slice(
                format!("[swofty: {dropped} physics line(s) between these left out]\n").as_bytes(),
            );
        }
        for line in &self.last_physics {
            out.extend_from_slice(line);
        }
    }

    fn append_problems(&self, out: &mut Vec<u8>) {
        if self.lines == 0 && !self.problems_capped && !self.loads_capped && !self.also_capped.contains(&true)
        {
            return;
        }
        let kinds = match (
            self.used.loads > 0 || self.loads_capped,
            self.used.also.iter().any(|u| *u > 0) || self.also_capped.contains(&true),
        ) {
            (false, false) => "known problems",
            (true, false) => "known problems and session loads",
            (false, true) => "known problems and the room's orders, notices and stages",
            (true, true) => "known problems, session loads and the room's orders, notices and stages",
        };
        out.extend_from_slice(
            format!(
                "[swofty: {} line(s) from the part left out, kept for {kinds}]\n",
                self.lines
            )
            .as_bytes(),
        );
        out.extend_from_slice(&self.data);
        let reached: Vec<String> = [
            (self.problems_capped, "them", EVIDENCE_KEEP),
            (self.loads_capped, "session loads", SESSION_KEEP),
        ]
        .into_iter()
        .chain(
            self.also
                .iter()
                .zip(self.also_capped.into_iter().zip(self.also_room))
                .map(|(g, (capped, room))| (capped, g.name, room)),
        )
        .filter(|(capped, ..)| *capped)
        .map(|(_, what, keep)| format!("the {} limit for {what} was reached", size(keep)))
        .collect();
        if reached.is_empty() {
            return;
        }
        let limit = reached.join(", ");
        out.extend_from_slice(format!("[swofty: more such lines were left out: {limit}]\n").as_bytes());
    }
}

fn holds_any(line: &[u8], needles: &[Finder]) -> bool {
    needles.iter().any(|n| n.find(line).is_some())
}

/// `line` without the digits of its [`COUNTERS`], and without its line end.
fn uncounted(line: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(line.len());
    let mut rest = line.strip_suffix(b"\n").unwrap_or(line);
    while let Some((&byte, after)) = rest.split_first() {
        if let Some(counter) = COUNTERS.iter().find(|c| rest.starts_with(c)) {
            out.extend_from_slice(counter);
            rest = &rest[counter.len()..];
            while let Some((b'0'..=b'9', after)) = rest.split_first() {
                rest = after;
            }
        } else {
            out.push(byte);
            rest = after;
        }
    }
    out
}

/// `key` without what it sets ([`SET`]), or whole when it sets nothing.
fn setting(key: &[u8]) -> Vec<u8> {
    let find = |from: &[u8], needle: &[u8]| from.windows(needle.len()).position(|w| w == needle);
    let cut = find(key, SET.0).and_then(|at| find(&key[at..], SET.1).map(|len| (at, at + len)));
    match cut {
        Some((from, to)) => [&key[..from], &key[to..]].concat(),
        None => key.to_vec(),
    }
}

fn gap_note(left: u64, len: u64) -> String {
    format!(
        "[swofty: left out {left} bytes ({}) of {} here]\n",
        size(left),
        size(len)
    )
}

/// The window stage's lines when its first line starts past `from` and before the tail that `rest` bytes
/// would keep: where they start and up to WINDOW_KEEP of them, at most half of `rest`, ending at a line end.
fn window_stage(
    path: &Path,
    from: u64,
    len: u64,
    rest: u64,
    search: u64,
) -> std::io::Result<Option<(u64, Vec<u8>)>> {
    let keep = WINDOW_KEEP.min(rest / 2);
    let end = len.saturating_sub(rest);
    if keep <= GAP_NOTE || end <= from {
        return Ok(None);
    }
    let Some(at) = find_line(path, from, end.min(from.saturating_add(search)), WINDOW_STAGE)? else {
        return Ok(None);
    };
    let mut f = std::fs::File::open(path)?;
    f.seek(SeekFrom::Start(at))?;
    let mut window = Vec::with_capacity(keep as usize);
    f.take(keep).read_to_end(&mut window)?;
    match window.iter().rposition(|&b| b == b'\n') {
        Some(nl) => window.truncate(nl + 1),
        None => return Ok(None),
    }
    Ok(Some((at, window)))
}

/// Where the first line holding `needle` in `from..end` starts, at or after `from`.
pub(super) fn find_line(path: &Path, from: u64, end: u64, needle: &[u8]) -> std::io::Result<Option<u64>> {
    let mut f = std::fs::File::open(path)?;
    let mut pos = from;
    let mut buf = Vec::new();
    while pos < end {
        let want = SEARCH_CHUNK.min(end - pos) + needle.len() as u64 - 1;
        f.seek(SeekFrom::Start(pos))?;
        buf.clear();
        (&mut f).take(want).read_to_end(&mut buf)?;
        if let Some(i) = buf.windows(needle.len()).position(|w| w == needle) {
            let hit = pos + i as u64;
            let back = hit.saturating_sub(from).min(4096);
            let mut before = vec![0; back as usize];
            f.seek(SeekFrom::Start(hit - back))?;
            f.read_exact(&mut before)?;
            let start = before
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(hit - back, |nl| hit - back + nl as u64 + 1);
            return Ok(Some(start));
        }
        if buf.len() < needle.len() {
            break;
        }
        pos += SEARCH_CHUNK;
    }
    Ok(None)
}

pub(super) fn read_head(path: &Path, cap: u64) -> std::io::Result<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path)?.take(cap).read_to_end(&mut data)?;
    Ok(data)
}

pub(super) fn read_ends(path: &Path, head: u64, tail: u64) -> std::io::Result<Vec<u8>> {
    let len = std::fs::metadata(path)?.len();
    if len <= head + tail {
        return read_head(path, head + tail);
    }
    let mut data = read_head(path, head)?;
    data.push(b'\n');
    data.extend(read_tail(path, tail)?.0);
    Ok(data)
}

pub(super) fn same_contents(a: &Path, b: &Path) -> bool {
    same_contents_by(a, b, COMPARE_BLOCK)
}

/// Compares the two files `block` bytes at a time, up to the first difference.
pub(super) fn same_contents_by(a: &Path, b: &Path, block: usize) -> bool {
    let compare = || -> std::io::Result<bool> {
        let (a, b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
        let len = a.metadata()?.len();
        Ok(b.metadata()?.len() == len && same_to_end(a, b, len, block)?)
    };
    compare().unwrap_or(false)
}

/// Whether `a` and `b` hold the same `len` bytes and both end there; a log its game still writes to can have
/// grown since `len` was read.
pub(super) fn same_to_end(
    mut a: impl Read,
    mut b: impl Read,
    len: u64,
    block: usize,
) -> std::io::Result<bool> {
    let (mut x, mut y) = (vec![0; block], vec![0; block]);
    let mut left = len;
    while left > 0 {
        let n = left.min(block as u64) as usize;
        a.read_exact(&mut x[..n])?;
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    Ok(a.read(&mut x[..1])? == 0 && b.read(&mut y[..1])? == 0)
}

pub(super) fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}
