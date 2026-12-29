//! The rounds a career still has to race and the track each one holds, read from the career's body in the save.
//!
//! `gm_<mode>` holds a `championship_<name>` whose data names the season it is in (`season_index`, `seasons`). That
//! season's data gives `current_weekend` and `weekend_names`, and each `weekend_<name>` its `track_stat_id`. The game
//! makes the later seasons' weekends when it gets there, so a save holds only the season being played.

use crate::saves::bag::{Bag, Value};
use crate::saves::plain::{bag_at, small_of, text_in};

/// The track id of a weekend with no track.
const NO_TRACK: u32 = 0xff;

/// A round a career still has to race: the weekend it is at and those after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    /// Its number in the season, from 1.
    pub number: usize,
    /// The weekend's name in the save: `rw_<code>` in a calendar made for its tracks, else its place, from `0`.
    pub weekend: String,
    pub track: i64,
    /// Whether the season is at this weekend now.
    pub current: bool,
}

/// The career a save loads in one mode, with its rounds to come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CareerRounds {
    pub mode: String,
    /// The save slot key the career index and the resume list know it by.
    pub key: String,
    /// The name of its save slot.
    pub name: String,
    pub rounds: Vec<Round>,
}

fn list<'a>(b: &'a Bag, key: &str) -> &'a [Value] {
    match b.get(key) {
        Some(Value::List(l)) => &l.items,
        _ => &[],
    }
}

/// The rounds to come in `body`, a mode's `gm_<mode>` container. `None` when it holds no season that reads.
pub(super) fn rounds_to_come(body: &Bag) -> Option<Vec<Round>> {
    let mut found = None;
    for e in &bag_at(body, "containers")?.entries {
        let (true, Value::Bag(championship)) = (e.key.0.starts_with(b"championship_"), &e.value) else {
            continue;
        };
        if let Some(rounds) = championship_rounds(championship) {
            found.get_or_insert_with(Vec::new).extend(rounds);
        }
    }
    found
}

fn championship_rounds(championship: &Bag) -> Option<Vec<Round>> {
    let about = bag_at(championship, "data")?
        .entries
        .iter()
        .find_map(|e| match &e.value {
            Value::Bag(b) if b.get("season_index").is_some() => Some(b),
            _ => None,
        })?;
    let at = usize::try_from(small_of(about, "season_index")?).ok()?;
    let season = text_in(list(about, "seasons").get(at)?)?;
    let season = bag_at(bag_at(championship, "containers")?, &format!("season_{season}"))?;
    let data = bag_at(season, "data")?;
    let current = usize::try_from(small_of(data, "current_weekend")?).ok()?;
    let weekends = bag_at(season, "containers");
    list(data, "weekend_names")
        .iter()
        .enumerate()
        .skip(current)
        .map(|(i, name)| {
            let weekend = text_in(name)?;
            let track = small_of(
                bag_at(bag_at(weekends?, &format!("weekend_{weekend}"))?, "data")?,
                "track_stat_id",
            )?;
            Some(Round {
                number: i + 1,
                weekend,
                track: i64::from(track),
                current: i == current,
            })
        })
        .filter(|r| r.as_ref().is_none_or(|r| r.track != i64::from(NO_TRACK)))
        .collect()
}

/// What the start's tracks make of a round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// The track's addon is installed and off.
    Off,
    /// The track's addon isn't installed.
    NotInstalled,
    /// The track's addon isn't installed, and one other addon that is on adds a track of the same name, under an id
    /// of its own. Holds that addon's name.
    OtherCopy(String),
    /// The game's track lists are full without it.
    NoRoom,
    /// Its addon is on and doesn't add it.
    NotAdded,
    /// Its addon is installed and the track has another id by now, so turning it on doesn't bring the round's id back.
    Moved,
    /// Nothing on this PC says which track the id was.
    Unknown,
}

/// A round to come whose track won't be in the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingRound {
    pub mode: String,
    pub key: String,
    pub career: String,
    pub round: usize,
    /// The track by its addon's name or its code; none when only its number is known.
    pub track: Option<String>,
    pub id: i64,
    pub why: Why,
    pub current: bool,
}

impl MissingRound {
    pub fn answer(&self) -> String {
        let why = match self.why {
            Why::Off => "off",
            Why::NotInstalled => "not-installed",
            Why::OtherCopy(_) => "other-copy",
            Why::NoRoom => "no-room",
            Why::NotAdded => "not-added",
            Why::Moved => "moved",
            Why::Unknown => "unknown",
        };
        format!("{}#{why}", self.track_answer())
    }

    /// Whether an answer for this round is kept: not for the weekend a career is at when nothing on this PC knows its
    /// track.
    pub fn lasting(&self) -> bool {
        !(self.current && self.why == Why::Unknown)
    }

    pub fn answered(&self, kept: &std::collections::BTreeSet<String>) -> bool {
        self.lasting()
            && (kept.contains(&self.answer())
                || (!matches!(self.why, Why::OtherCopy(_)) && kept.contains(&self.track_answer())))
    }

    fn track_answer(&self) -> String {
        match &self.track {
            Some(track) => format!("{}:{track}", self.id),
            None => self.id.to_string(),
        }
    }
}

/// The track a weekend is named for, as the core reads it (`gp_weekend_track_logic.hpp`): `rw_<code>` or
/// `rw_<code>_26`.
pub(crate) fn named_codes(weekend: &str) -> Vec<&str> {
    let Some(mut code) = weekend.strip_prefix("rw_") else {
        return Vec::new();
    };
    let mut out = vec![code];
    while let Some(shorter) = code.strip_suffix("_26") {
        out.push(shorter);
        code = shorter;
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::saves::bag::{List, Text};

    fn bag(entries: Vec<(&str, Value)>) -> Value {
        let mut b = Bag::new();
        for (k, v) in entries {
            b.push(k, v);
        }
        Value::Bag(b)
    }

    fn names(of: &[&str]) -> Value {
        let mut l = List::new();
        l.items = of.iter().map(|n| Value::Sstr(Text::new(n))).collect();
        Value::List(l)
    }

    /// A `gm_<mode>` container shaped like the ones the game saves: a second, empty season and a championship with no
    /// season, as a new 2025 career has.
    pub(crate) fn body(current: u64, weekends: &[(&str, u8)]) -> Value {
        let mut held = Bag::new();
        for (name, track) in weekends {
            let data = bag(vec![
                ("state", Value::U8(0)),
                ("track_stat_id", Value::U8(*track)),
            ]);
            held.push(&format!("weekend_{name}"), bag(vec![("data", data)]));
        }
        let called: Vec<&str> = weekends.iter().map(|(n, _)| *n).collect();
        let season = |current, called: &[&str]| {
            bag(vec![
                ("completion_state", Value::U8(1)),
                ("current_weekend", Value::U64(current)),
                ("weekend_names", names(called)),
            ])
        };
        let seasons = bag(vec![
            (
                "season_season_0",
                bag(vec![
                    ("data", season(current, &called)),
                    ("containers", Value::Bag(held)),
                ]),
            ),
            ("season_season_1", bag(vec![("data", season(0, &[]))])),
        ]);
        let about = |seasons: &[&str]| {
            bag(vec![
                ("completion", Value::U8(1)),
                ("season_index", Value::U64(0)),
                ("seasons", names(seasons)),
            ])
        };
        let championship = bag(vec![
            ("data", bag(vec![("F1", about(&["season_0", "season_1"]))])),
            ("containers", seasons),
        ]);
        let empty = bag(vec![("data", bag(vec![("F2", about(&[]))]))]);
        bag(vec![(
            "containers",
            bag(vec![
                ("component_list", bag(vec![])),
                ("championship_F2", empty),
                ("championship_F1", championship),
            ]),
        )])
    }

    fn read(v: &Value) -> Option<Vec<Round>> {
        let Value::Bag(b) = v else { panic!("a bag") };
        rounds_to_come(b)
    }

    #[test]
    fn only_the_round_a_career_is_at_and_the_later_ones_are_to_come() {
        let rounds = read(&body(1, &[("0", 0), ("1", 48), ("2", 13), ("3", 255)])).unwrap();
        let got: Vec<_> = rounds.iter().map(|r| (r.number, r.track)).collect();
        assert_eq!(got, [(2, 48), (3, 13)]);
        assert_eq!(read(&body(4, &[("0", 48)])), Some(Vec::new()));
    }

    #[test]
    fn a_body_with_no_season_or_a_weekend_that_does_not_read_says_so() {
        assert_eq!(read(&bag(vec![])), None);
        assert_eq!(read(&bag(vec![("containers", bag(vec![]))])), None);
        let broken = body(0, &[("0", 1)]);
        let Value::Bag(b) = &broken else { panic!("a bag") };
        let text = serde_json::to_string(&b)
            .unwrap()
            .replace("track_stat_id", "something_else");
        let b: Bag = serde_json::from_str(&text).unwrap();
        assert_eq!(rounds_to_come(&b), None);
    }

    #[test]
    fn a_weekend_is_named_for_its_track_the_way_the_core_reads_it() {
        assert_eq!(named_codes("rw_mugello_26"), ["mugello_26", "mugello"]);
        assert_eq!(named_codes("rw_mugello"), ["mugello"]);
        assert!(named_codes("12").is_empty());
    }
}
