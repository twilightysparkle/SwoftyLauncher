use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{RecordTrack, record_tracks};
use crate::content::track_package::TrackPackage;
use crate::stdlib::deps::Std;

pub const MAX_VIDEO_BYTES: u64 = 256 * 1024 * 1024;

const MAGIC: &[u8; 3] = b"KB2";
const GAME_DIR: &str = "videos/";
const VALUE_DIR: &str = "track_map/swofty";
const SET_26_DIR: &str = "track_map/26/swofty";
const WALL_DIR: &str = "track_select";
const WALL_26_DIR: &str = "track_select/26";

/// The circuit intro keys. The Time Trial background accepts only the F1 keys.
pub const KEYS: [&str; 3] = ["f1", "f1_2026", "f2"];

/// What a track record's `video` or `time_trial_video` names: one F1 file or a file per series.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VideoSet {
    /// The string form supplies both F1 boxes. F2 always requires an explicit file.
    pub every: Option<String>,
    pub f1: Option<String>,
    pub f1_2026: Option<String>,
    pub f2: Option<String>,
}

/// A place the game looks for a track's video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    /// The circuit intro of the boxes that take their intros from `track_map/`.
    Intro,
    /// The circuit intro of the F1 2026 box, from `track_map/26/`.
    Intro26,
    /// The F2 broadcast takes its path from the race's event actions.
    IntroF2,
    /// The Time Trial track select's background of those boxes, `track_select/`.
    Wall,
    /// The Time Trial track select's background of the F1 2026 box, `track_select/26/`.
    Wall26,
}

impl Slot {
    pub fn label(self) -> &'static str {
        match self {
            Slot::Intro => "circuit intro",
            Slot::Intro26 => "circuit intro of the F1 2026 box",
            Slot::IntroF2 => "F2 circuit intro",
            Slot::Wall => "Time Trial background",
            Slot::Wall26 => "Time Trial background of the F1 2026 box",
        }
    }

    fn is_26(self) -> bool {
        matches!(self, Slot::Intro26 | Slot::Wall26)
    }

    fn is_intro(self) -> bool {
        matches!(self, Slot::Intro | Slot::Intro26 | Slot::IntroF2)
    }

    fn field(self) -> &'static str {
        match self.is_intro() {
            true => "video",
            false => "time_trial_video",
        }
    }
}

impl VideoSet {
    /// Reads the JSON a record holds in `field`: a string or a map per series.
    pub fn parse(field: &str, value: &Value) -> Result<Self, String> {
        let text = |key: &str, v: &Value| match v.as_str() {
            Some(s) => Ok(s.to_owned()),
            None => Err(format!("{key} is not a string")),
        };
        match value {
            Value::String(s) => Ok(Self {
                every: Some(s.clone()),
                ..Self::default()
            }),
            Value::Object(map) => {
                let mut set = Self::default();
                let keys = if field == "video" { &KEYS[..] } else { &KEYS[..2] };
                for (key, v) in map {
                    let at = format!("{field}.{key}");
                    match key.as_str() {
                        "f1" => set.f1 = Some(text(&at, v)?),
                        "f1_2026" => set.f1_2026 = Some(text(&at, v)?),
                        "f2" if field == "video" => set.f2 = Some(text(&at, v)?),
                        _ => {
                            return Err(format!("{at} is not a box key; the keys are {}", keys.join(", ")));
                        }
                    }
                }
                match map.is_empty() {
                    true => Err(format!("{field} is an object with no {} key", keys.join(" or "))),
                    false => Ok(set),
                }
            }
            _ => Err(format!("{field} is not a string or an object")),
        }
    }

    /// The files `slot` may play, best first, each with the key that names it. The boxes before 2026 take
    /// their intro from the row alone, so with only an `f1_2026` file an intro goes to them as well: the
    /// track has one row, and a row pointing at a file that is not there would leave them without one.
    pub(super) fn candidates(&self, slot: Slot) -> Vec<(&'static str, &str)> {
        if slot == Slot::IntroF2 {
            return self.f2.as_deref().map(|v| ("f2", v)).into_iter().collect();
        }
        let f1 = self.f1.as_deref().map(|v| ("f1", v));
        let f1_2026 = self.f1_2026.as_deref().map(|v| ("f1_2026", v));
        let every = self.every.as_deref().map(|v| ("", v));
        let order = match (slot.is_26(), slot.is_intro()) {
            (true, _) => [f1_2026, f1, every],
            (false, true) => [f1, every, f1_2026],
            (false, false) => [f1, every, None],
        };
        order.into_iter().flatten().collect()
    }
}

/// One file the build places for a track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub slot: Slot,
    /// The record field and key that name the file, such as `video` or `time_trial_video.f1_2026`.
    pub named_by: String,
    pub source: PathBuf,
    /// Rounded up from the Bink header. Only pre-race shots use this clock.
    pub seconds: Option<u32>,
    /// The game-folder path the build places it at.
    pub game_path: String,
}

/// The videos a track ships: the files and where the build puts them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackVideo {
    pub id: String,
    pub code: String,
    /// Also show the opening shots and weather when a series has no map clip.
    pub broadcast_intro: bool,
    /// What the track's `TrackVideo` row holds, the path of the plain circuit intro below `videos/`. None
    /// when the record ships no F1 circuit intro, so the row keeps its base's.
    pub value: Option<String>,
    pub placed: Vec<Placed>,
}

impl TrackVideo {
    pub(crate) fn f2_intro(&self) -> bool {
        self.broadcast_intro || self.placed.iter().any(|p| p.slot == Slot::IntroF2)
    }
}

fn safe(s: &str) -> String {
    s.chars()
        .map(
            |c| match c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                true => c.to_ascii_lowercase(),
                false => '_',
            },
        )
        .collect()
}

/// The race director passes at most 63 bytes to the video player, excluding "videos/".
/// Leave room for "26/" or "f2/" even when just the plain F1 movie is supplied:
/// that movie also serves as the fallback for 2026.
pub fn video_value(addon: &str, code: &str) -> String {
    const MAX_PATH_BYTES: usize = 63;
    let value = format!("{VALUE_DIR}/{}/{}.bk2", safe(addon), safe(code));
    if value.len() + "26/".len() <= MAX_PATH_BYTES {
        return value;
    }
    // A flat filename cannot overlap the ordinary <addon>/<code> layout.
    let digest = crate::game_folder::baseline::sha256_bytes(value.as_bytes());
    format!("{VALUE_DIR}/{}.bk2", &digest[..32])
}

/// The game-folder path of the copy in the `track_map/26/` set of the video whose `TrackVideo` value is `value`.
pub fn video_path_26(value: &str) -> String {
    let rest = value.strip_prefix(VALUE_DIR).unwrap_or(value);
    format!("{GAME_DIR}{SET_26_DIR}{rest}")
}

/// The game-folder path of the Time Trial background of track `code`: the game fills
/// `videos/track_select/[BRANDING][TRACK].bk2` with the box's video folder and the track's file name, which
/// for an added track is its code.
pub fn wall_path(code: &str, f1_2026: bool) -> String {
    let dir = match f1_2026 {
        true => WALL_26_DIR,
        false => WALL_DIR,
    };
    format!("{GAME_DIR}{dir}/{}.bk2", safe(code))
}

fn game_path(slot: Slot, value: &str, code: &str) -> String {
    match slot {
        Slot::Intro => format!("{GAME_DIR}{value}"),
        Slot::Intro26 => video_path_26(value),
        Slot::IntroF2 => format!("{GAME_DIR}{VALUE_DIR}/f2{}", &value[VALUE_DIR.len()..]),
        Slot::Wall => wall_path(code, false),
        Slot::Wall26 => wall_path(code, true),
    }
}

// Both 30 and 50 fps ship. Bink 2 stores a rational frame rate and frame count as
// little-endian u32s. Reserve two seconds for the map to open and the transition.
pub(super) fn duration(header: &[u8; 36]) -> Option<u32> {
    let word = |at| {
        u64::from(u32::from_le_bytes(
            header[at..at + 4].try_into().expect("four bytes"),
        ))
    };
    let (frames, fps, den) = (word(8), word(28), word(32));
    if fps == 0 || den == 0 || frames == 0 {
        return None;
    }
    let seconds = u32::try_from((frames * den).div_ceil(fps)).ok()?;
    seconds.checked_add(2)?;
    Some(seconds)
}

struct Checked {
    source: PathBuf,
    seconds: Option<u32>,
}

fn check(dir: &Path, rel: &str) -> Result<Checked, String> {
    let Some(inside) = crate::stdlib::paths::inside(rel) else {
        return Err(format!("{rel} leaves the addon's folder"));
    };
    if inside.ends_with('/') || !inside.to_ascii_lowercase().ends_with(".bk2") {
        return Err(format!("{rel} is not a .bk2 file"));
    }
    let path = dir.join(&inside);
    let meta = match std::fs::metadata(&path) {
        Ok(m) if m.is_file() => m,
        _ => return Err(format!("{rel} is not in the addon")),
    };
    if meta.len() > MAX_VIDEO_BYTES {
        return Err(format!(
            "{rel} is {} MB, over the {} MB a circuit intro may be",
            meta.len() / (1024 * 1024),
            MAX_VIDEO_BYTES / (1024 * 1024)
        ));
    }
    let mut header = [0; 36];
    let mut file = std::fs::File::open(&path).map_err(|e| format!("{rel} cannot be read: {e}"))?;
    if file.read_exact(&mut header[..3]).is_err() || !header.starts_with(MAGIC) {
        return Err(format!("{rel} is not a Bink 2 file (it does not start with KB2)"));
    }
    let seconds = file
        .read_exact(&mut header[3..])
        .ok()
        .and_then(|_| duration(&header));
    Ok(Checked {
        source: path,
        seconds,
    })
}

/// The videos the track records of `order` ship for the tracks in `kept`, in load order, and a warning for
/// each one that can't be used. Without an F1 map the TrackVideo row keeps its base's value.
pub fn track_videos(
    addons_dir: &Path,
    order: &[String],
    std16: &BTreeMap<String, Std>,
    kept: &BTreeSet<(String, String)>,
) -> (Vec<TrackVideo>, Vec<String>) {
    let (mut out, mut warnings) = (Vec::new(), Vec::new());
    for id in order {
        let Some(s) = std16.get(id).filter(|s| !s.data_files.is_empty()) else {
            continue;
        };
        let dir = addons_dir.join(id);
        for t in record_tracks(&dir, id, &s.data_files) {
            if !kept.contains(&(id.clone(), t.code.clone())) {
                continue;
            }
            out.extend(place_video(&dir, id, t, &mut warnings));
        }
    }
    (out, warnings)
}

/// A kept track.add package without a track record. Its paths start next to
/// manifest.json and its ID must match the one the core builds from older-tracks.json.
pub(crate) fn package_video(
    dir: &Path,
    addon: &str,
    pkg: &TrackPackage,
    warnings: &mut Vec<String>,
) -> Option<TrackVideo> {
    let code = &pkg.track_code;
    let t = RecordTrack::from_fields(addon, code, code.clone(), |f| pkg.extra.get(f));
    place_video(dir, addon, t, warnings)
}

fn place_video(dir: &Path, addon: &str, t: RecordTrack, warnings: &mut Vec<String>) -> Option<TrackVideo> {
    let value = video_value(addon, &t.code);
    let mut checked: BTreeMap<String, Result<Checked, String>> = BTreeMap::new();
    let mut placed = Vec::new();
    let mut reported = BTreeSet::new();
    for (field, spec) in [("video", &t.video), ("time_trial_video", &t.time_trial_video)] {
        let set = match spec {
            None => continue,
            Some(Ok(set)) => set,
            Some(Err(why)) => {
                warnings.push(format!("track {}: {why}; {}", t.id, ignored(field)));
                continue;
            }
        };
        let slots: &[Slot] = match field {
            "video" => &[Slot::Intro, Slot::Intro26, Slot::IntroF2],
            _ => &[Slot::Wall, Slot::Wall26],
        };
        for &slot in slots {
            let mut chosen = None;
            for (key, rel) in set.candidates(slot) {
                let named_by = match key {
                    "" => slot.field().to_owned(),
                    k => format!("{}.{k}", slot.field()),
                };
                let result = checked.entry(rel.to_owned()).or_insert_with(|| check(dir, rel));
                let why = match result {
                    Err(reason) => reason.clone(),
                    Ok(checked) if slot.is_intro() && checked.seconds.is_none() => {
                        format!("{rel} has no usable Bink 2 duration")
                    }
                    Ok(checked) => {
                        chosen = Some((named_by, checked.source.clone(), checked.seconds));
                        break;
                    }
                };
                let ending = if slot == Slot::IntroF2 {
                    "its F2 intro is skipped"
                } else {
                    ignored(field)
                };
                let message = format!("track {}: {named_by} {why}; {ending}", t.id);
                if reported.insert(rel) {
                    warnings.push(message);
                }
            }
            if let Some((named_by, source, seconds)) = chosen {
                placed.push(Placed {
                    slot,
                    named_by,
                    source,
                    seconds,
                    game_path: game_path(slot, &value, &t.code),
                });
            }
        }
    }
    if placed.is_empty() && !t.broadcast_intro {
        return None;
    }
    let intro = placed.iter().any(|p| p.slot == Slot::Intro);
    Some(TrackVideo {
        id: t.id,
        code: t.code,
        broadcast_intro: t.broadcast_intro,
        value: intro.then_some(value),
        placed,
    })
}

fn ignored(field: &str) -> &'static str {
    match field {
        "video" => "this intro is ignored",
        _ => "it gets no Time Trial background of its own",
    }
}
