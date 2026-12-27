use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};
use swofty_formats::gvdb::Gvdb;

use crate::Result;
use crate::build_support;
use crate::content::track_package::{TrackPackage, Unusable};
use crate::row_ids::TRACK_STAT_MAX;

use super::{BuildTrack, KeptTo64, TRACK_DATA, TRACKS};

/// The most tracks the game's own track lists hold. F1 25 gives each listed track one bit of a 64-bit set when it
/// loads its options at boot (`cmp eax, 0x40` then `bts` at 0x142ae87c7 on Steam) and throws
/// `Ne_Std_ThrowInvalidBitsetPosition` for the 65th, which leaves the screen black after the EA logo. The core lifts
/// this on the builds [`TrackRoom::of`] names when `SWOFTY_TRACK_LIMIT_GUARD` is on.
pub const TRACK_LIST_ROOM: usize = 64;
/// The track the game leaves out of those lists by name.
const UNLISTED_TRACK: &str = "madrid";
/// The fewest added tracks that can fill the lists: F1 25 ships 43 track rows.
pub const FILL_FROM: usize = TRACK_LIST_ROOM - 43 + 1;

/// How many tracks the game has room for, and which of them take a place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TrackRoom {
    /// The game's own track lists: [`TRACK_LIST_ROOM`] tracks with a TrackData row.
    #[default]
    Listed,
    /// The core lifts that limit (`native/src/core/guards/tracks/track_limit_guard.cpp`), which leaves the stat id:
    /// every track row takes one, listed or not, and the game reads it in a byte.
    StatIds,
}

impl TrackRoom {
    /// The room in the game in `dir`: the core's guard is proven on 1.0.145 from Steam and from the EA app, and any
    /// other exe would stop at boot if its signatures did not match.
    pub fn of(dir: &Path) -> Self {
        Self::at(build_support::identity(&dir.join(crate::GAME_EXE)))
    }

    pub(super) fn at(exe: Option<(u64, u32)>) -> Self {
        match exe {
            Some(build_support::BUILD_1_0_145 | build_support::BUILD_1_0_145_EA) => Self::StatIds,
            _ => Self::Listed,
        }
    }

    pub fn places(self) -> usize {
        match self {
            Self::Listed => TRACK_LIST_ROOM,
            Self::StatIds => TRACK_STAT_MAX as usize,
        }
    }
}

/// The tracks a database puts in the game's track lists: its tracks.Track rows with a TrackData row in any
/// dataset, but madrid.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListedTracks {
    rows: BTreeSet<String>,
    with_data: BTreeSet<String>,
    room: TrackRoom,
    kept_to_64: Option<KeptTo64>,
}

impl ListedTracks {
    pub fn of(db: &Gvdb) -> Self {
        let text = |path: &str| db.get(path).map(|r| r.text().trim().to_owned());
        let count = |table: &str| {
            let (container, row) = table.rsplit_once('.').expect("a table path");
            text(&swofty_formats::gvdb::instance_count_path(container, row))
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(0)
        };
        let rows = (0..count(TRACKS))
            .filter_map(|i| text(&format!("{TRACKS}_{i}._metadata_")))
            .collect();
        let mut with_data = BTreeSet::new();
        for s in 0..count(TRACK_DATA) {
            let table = format!("{TRACK_DATA}_{s}.TrackData");
            with_data.extend((0..count(&table)).filter_map(|i| text(&format!("{table}_{i}.track"))));
        }
        Self {
            rows,
            with_data,
            room: TrackRoom::default(),
            kept_to_64: None,
        }
    }

    /// The lists with the room [`TrackRoom::for_build`] gives.
    pub fn with_room(self, (room, kept_to_64): (TrackRoom, Option<KeptTo64>)) -> Self {
        Self {
            room,
            kept_to_64,
            ..self
        }
    }

    /// How many places the game's own tracks take.
    pub fn stock(&self) -> usize {
        match self.room {
            TrackRoom::Listed => self.rows.iter().filter(|c| self.lists(c)).count(),
            TrackRoom::StatIds => self.rows.len(),
        }
    }

    fn places(&self) -> usize {
        self.room.places()
    }

    fn places_left(&self) -> usize {
        self.places().saturating_sub(self.stock())
    }

    pub(super) fn lists(&self, code: &str) -> bool {
        code != UNLISTED_TRACK && self.rows.contains(code) && self.with_data.contains(code)
    }

    /// Whether activating `pkg` takes a place. Every new track row takes a stat id. The lists only take one with track
    /// data: activation copies its base track's TrackData rows to it, so a track whose base has none stays out of them,
    /// and a code the lists hold already adds nothing.
    fn adds(&self, pkg: &TrackPackage) -> bool {
        let code = pkg.track_code.as_str();
        if self.room == TrackRoom::StatIds {
            return !self.rows.contains(code);
        }
        code != UNLISTED_TRACK
            && !self.lists(code)
            && pkg
                .activation
                .base_track()
                .is_some_and(|base| self.with_data.contains(base))
    }
}

/// Whether `added` tracks can fill the game's track lists, so a build has to read the database to know.
pub fn may_fill_track_lists(added: usize) -> bool {
    added >= FILL_FROM
}

/// The build's tracks the game's track lists have room for, and the ones left out: the tracks of `recorded`
/// addons first, since the core adds their rows in game whatever the build does, then the tracks of the weekends in
/// `career`, the ones the played career's calendar was given, in that order, then the tracks of `season`, the ones
/// the build's season calendars race at, then the others in load order until the lists are full. The kept tracks
/// stay in load order. A track that adds nothing to the lists is always kept.
pub fn fit_track_lists(
    listed: &ListedTracks,
    tracks: Vec<BuildTrack>,
    recorded: &BTreeSet<String>,
    career: &[String],
    season: &BTreeSet<String>,
) -> (Vec<BuildTrack>, Vec<(BuildTrack, Unusable)>) {
    let room = listed.places_left();
    let used = tracks
        .iter()
        .filter(|(_, p, o)| recorded.contains(&o.addon) && listed.adds(p))
        .count();
    let mut waiting: Vec<(Place, usize)> = tracks
        .iter()
        .enumerate()
        .filter(|(_, (_, pkg, origin))| !recorded.contains(&origin.addon) && listed.adds(pkg))
        .map(|(i, (_, pkg, _))| (Place::of(&pkg.track_code, career, season), i))
        .collect();
    waiting.sort_unstable();
    let admitted: BTreeSet<usize> = waiting
        .into_iter()
        .take(room.saturating_sub(used))
        .map(|(_, i)| i)
        .collect();
    let mut kept = Vec::with_capacity(tracks.len());
    let mut left_out = Vec::new();
    for (i, t) in tracks.into_iter().enumerate() {
        let (_, pkg, origin) = &t;
        if recorded.contains(&origin.addon) || !listed.adds(pkg) || admitted.contains(&i) {
            kept.push(t);
            continue;
        }
        let why = Unusable {
            code: Some(pkg.track_code.clone()),
            name: Some(pkg.display_name().to_owned()),
            why: track_lists_full(listed, Place::of(&pkg.track_code, career, season)),
            fix: Some("Turn some track addons off to make room for it".to_owned()),
        };
        left_out.push((t, why));
    }
    (kept, left_out)
}

/// What decides which added tracks get a place in the full lists, the first one first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    /// On the played career's calendar, at this place in its order.
    Career(usize),
    Season,
    LoadOrder,
}

impl Place {
    fn of(code: &str, career: &[String], season: &BTreeSet<String>) -> Self {
        match career.iter().position(|w| weekend_is_at(w, code)) {
            Some(i) => Self::Career(i),
            None if season.contains(code) => Self::Season,
            None => Self::LoadOrder,
        }
    }
}

/// Whether the race weekend named `weekend` is the one an added track with `code` gets: `rw_<code>`, with `_26` after
/// it in a 2026 season, and `_` for any other character than a letter or a digit.
pub(crate) fn weekend_is_at(weekend: &str, code: &str) -> bool {
    let named = weekend.strip_prefix("rw_").unwrap_or(weekend);
    let is = |name: &str| {
        name.len() == code.len()
            && name
                .bytes()
                .zip(code.bytes())
                .all(|(n, c)| match c.is_ascii_alphanumeric() {
                    true => n == c.to_ascii_lowercase(),
                    false => n == b'_',
                })
    };
    is(named) || named.strip_suffix("_26").is_some_and(is)
}

fn track_lists_full(listed: &ListedTracks, place: Place) -> String {
    let (places, stock, added) = (listed.places(), listed.stock(), listed.places_left());
    let who = match place {
        Place::Career(_) => "other tracks of the career's calendar fill them first",
        Place::Season => "the tracks other season calendars race at fill them first",
        Place::LoadOrder => "the track addons before it in the load order fill them",
    };
    format!("the game has room for {places} tracks, {stock} of its own and {added} added ones, and {who}")
}

/// The build's notice for the tracks [`fit_track_lists`] leaves out, given by name.
pub fn track_lists_full_warning(listed: &ListedTracks, left_out: &[String]) -> Option<String> {
    let shown = match left_out.len() {
        0 => return None,
        n if n <= 8 => left_out.join(", "),
        n => format!("{} and {} more", left_out[..8].join(", "), n - 8),
    };
    let (places, stock, added) = (listed.places(), listed.stock(), listed.places_left());
    let past = match listed.room {
        TrackRoom::Listed => ", and more stop it at a black screen after the EA logo",
        TrackRoom::StatIds => "",
    };
    let why = match listed.kept_to_64 {
        Some(why) => format!(". {}", why.text()),
        None => String::new(),
    };
    Some(format!(
        "Too many tracks: {} track(s) are left out of this build because the game has room for {places} tracks, \
         {stock} of its own and {added} added ones{past}: {shown}. Turn some track addons off to play them{why}",
        left_out.len(),
    ))
}

/// The track addons a build leaves out because the game's track lists are full, for the launcher to show.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackLimit {
    pub room: usize,
    pub stock: usize,
    /// The display name of each track left out, in load order.
    pub names: Vec<String>,
    /// The addons that lose a track, each once.
    pub addons: Vec<String>,
    /// The names of the ones the played career's calendar was given.
    #[serde(default)]
    pub calendar: Vec<String>,
    /// The names of the ones the saved career races, which the game can't load it without.
    #[serde(default)]
    pub racing: Vec<String>,
    /// The names of the ones in a change to the calendar that the career's next load puts in.
    #[serde(default)]
    pub waiting: Vec<String>,
    /// Whether the build plays a career's own set of addons, which no player can turn addons off in.
    #[serde(default)]
    pub career: bool,
    /// Why the build holds the game's own 64 tracks where the core makes room for more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_to_64: Option<KeptTo64>,
}

impl TrackLimit {
    pub fn new(listed: &ListedTracks, names: Vec<String>, addons: Vec<String>) -> Option<Self> {
        (!names.is_empty()).then(|| Self {
            room: listed.places(),
            stock: listed.stock(),
            kept_to_64: listed.kept_to_64,
            names,
            addons: addons.into_iter().collect::<BTreeSet<_>>().into_iter().collect(),
            ..Self::default()
        })
    }
}

const LIMIT_FILE: &str = "state/track-limit.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct LimitRecord {
    profile: String,
    addons: Vec<String>,
    #[serde(default)]
    room: Option<usize>,
}

/// Remembers which addons the last check of `profile` found left out for the full track lists.
pub fn record_track_limit(data: &Path, profile: &str, limit: Option<&TrackLimit>) -> Result<()> {
    let path = data.join(LIMIT_FILE);
    let addons = limit.map(|l| l.addons.clone()).unwrap_or_default();
    if addons.is_empty() && !path.is_file() {
        return Ok(());
    }
    crate::write_json(
        &path,
        &LimitRecord {
            profile: profile.to_owned(),
            addons,
            room: limit.map(|l| l.room),
        },
    )
}

/// The addons the last check of `profile` found left out for the full track lists, and how many tracks they hold.
pub fn recorded_track_limit(data: &Path, profile: &str) -> (BTreeSet<String>, usize) {
    crate::read_json::<LimitRecord>(&data.join(LIMIT_FILE))
        .ok()
        .filter(|r| r.profile == profile)
        .map_or_else(
            || (BTreeSet::new(), TRACK_LIST_ROOM),
            |r| (r.addons.into_iter().collect(), r.room.unwrap_or(TRACK_LIST_ROOM)),
        )
}
