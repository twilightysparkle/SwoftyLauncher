//! The Weather director: the weather of every session of the season's weekends. The game rolls one sky and one
//! temperature for each day of a weekend (practice, qualifying, race) into the race's row when it makes the calendar,
//! reads them back when the weekend starts, and its scenarios override the weather the same way, by rewriting them.

use rusqlite::params;
use serde::Serialize;

use super::db::{Cell, Db, sql};
use super::edit::{Change, Edit};
use super::{Career, names};
use crate::{Error, Result};

/// The skies the game rolls, as the flags it stores: light rain and above make the session wet.
pub const STATES: &[(i64, &str)] = &[
    (1, "Sunny"),
    (2, "Partly cloudy"),
    (4, "Cloudy"),
    (8, "Light rain"),
    (16, "Rain"),
    (32, "Heavy rain"),
];

/// A day of a race weekend that has its own weather.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    Practice,
    Qualifying,
    Race,
}

impl Slot {
    pub const ALL: [Slot; 3] = [Slot::Practice, Slot::Qualifying, Slot::Race];

    fn suffix(self) -> &'static str {
        match self {
            Slot::Practice => "Practice",
            Slot::Qualifying => "Qualifying",
            Slot::Race => "Race",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Slot::Practice => "Practice",
            Slot::Qualifying => "Qualifying",
            Slot::Race => "Race",
        }
    }

    /// The day as a player names it: `p`, `practice`, `fri`, `q`, `sat`, `r`, `race`, `sun`.
    pub fn parse(text: &str) -> Option<Slot> {
        match text.trim().to_ascii_lowercase().as_str() {
            "p" | "fp" | "practice" | "friday" | "fri" => Some(Slot::Practice),
            "q" | "quali" | "qualifying" | "saturday" | "sat" => Some(Slot::Qualifying),
            "r" | "race" | "sunday" | "sun" => Some(Slot::Race),
            _ => None,
        }
    }
}

/// The weather of one day of a weekend.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sky {
    pub slot: Slot,
    pub state: i64,
    pub label: String,
    /// The air temperature in °C.
    pub temperature: f64,
    pub wet: bool,
}

/// A weekend of the current season with the weather of each of its days.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Weekend {
    pub race: i64,
    pub round: i64,
    pub track: String,
    pub day: i64,
    pub date: String,
    /// The weekend's format: Normal, Sprint or RQF.
    pub format: String,
    /// 0 to come, 1 under way, 2 run.
    pub state: i64,
    /// The chance of rain the game's template gives the track, 0 to 1.
    pub rain_chance: Option<f64>,
    pub skies: Vec<Sky>,
    /// Why the weather can't change, or a warning about changing it.
    pub note: Option<String>,
}

/// A whole-season weather plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// No rain anywhere: wet days become partly cloudy.
    Dry,
    /// Rain on every day.
    Wet,
    /// Rain in qualifying and a dry race, for every weekend.
    WetQualifying,
    /// Each day rolled again from the track's own chance of rain and temperatures.
    Reroll,
    /// Each day rolled with a one-in-two chance of rain and any sky.
    Chaos,
}

impl Preset {
    pub fn parse(text: &str) -> Option<Preset> {
        match text
            .trim()
            .to_ascii_lowercase()
            .replace(['-', '_', ' '], "")
            .as_str()
        {
            "dry" => Some(Preset::Dry),
            "wet" => Some(Preset::Wet),
            "wetqualifying" | "wetquali" => Some(Preset::WetQualifying),
            "reroll" | "realistic" => Some(Preset::Reroll),
            "chaos" => Some(Preset::Chaos),
            _ => None,
        }
    }
}

/// The game's name for a sky state.
pub fn state_label(state: i64) -> String {
    STATES
        .iter()
        .find(|(s, _)| *s == state)
        .map_or_else(|| format!("State {state}"), |(_, l)| (*l).to_owned())
}

/// A sky state from its name or number: `sunny`, `light rain`, `16`.
pub fn parse_state(text: &str) -> Option<i64> {
    let t = text.trim().to_ascii_lowercase().replace(['-', '_'], " ");
    if let Ok(n) = t.parse::<i64>() {
        return STATES.iter().any(|(s, _)| *s == n).then_some(n);
    }
    let t = match t.as_str() {
        "dry" | "sun" | "clear" => "sunny",
        "wet" => "rain",
        "storm" | "heavy" => "heavy rain",
        "drizzle" | "light" => "light rain",
        "cloud" | "clouds" | "overcast" => "cloudy",
        other => other,
    };
    STATES
        .iter()
        .find(|(_, l)| l.eq_ignore_ascii_case(t))
        .map(|(s, _)| *s)
}

const WEEKENDS: &str = "SELECT r.RaceID, (SELECT count(*) FROM Races r2 WHERE r2.SeasonID = r.SeasonID AND r2.Day <= r.Day), \
     coalesce((SELECT n.Name FROM temp.track_names n WHERE n.TrackID = r.TrackID), rt.Name), r.Day, \
     coalesce(w.Name, CAST(r.WeekendType AS TEXT)), r.State, \
     (SELECT (t.RainMin + t.RainMax) / 2.0 FROM Races_Templates t WHERE t.TrackID = r.TrackID), \
     r.WeatherStatePractice, r.TemperaturePractice, r.WeatherStateQualifying, r.TemperatureQualifying, \
     r.WeatherStateRace, r.TemperatureRace \
     FROM Races r JOIN Races_Tracks rt ON rt.TrackID = r.TrackID \
     LEFT JOIN Races_Enum_WeekendType w ON w.Type = r.WeekendType \
     WHERE r.SeasonID = (SELECT CurrentSeason FROM Player_State) AND (?1 IS NULL OR r.RaceID = ?1) ORDER BY r.Day";

fn note(state: i64) -> Option<String> {
    match state {
        2 => Some("the race has been run".into()),
        1 => Some("the weekend is under way: days already run keep the weather they had".into()),
        _ => None,
    }
}

fn weekends(db: &Db, race: Option<i64>) -> Result<Vec<Weekend>> {
    db.conn
        .prepare(WEEKENDS)
        .and_then(|mut s| {
            s.query_map(params![race], |r| {
                let state: i64 = r.get(5)?;
                let day: i64 = r.get(3)?;
                let skies = Slot::ALL
                    .iter()
                    .enumerate()
                    .map(|(i, &slot)| {
                        let st: i64 = r.get::<_, Option<i64>>(7 + 2 * i)?.unwrap_or_default();
                        Ok(Sky {
                            slot,
                            state: st,
                            label: state_label(st),
                            temperature: r.get::<_, Option<f64>>(8 + 2 * i)?.unwrap_or_default(),
                            wet: st >= 8,
                        })
                    })
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(Weekend {
                    race: r.get(0)?,
                    round: r.get(1)?,
                    track: names::spaced(&names::pretty(&r.get::<_, String>(2)?)),
                    day,
                    date: names::date(day),
                    format: names::spaced(&r.get_ref(4).map(Cell::of)?.text()),
                    state,
                    rain_chance: r.get(6)?,
                    skies,
                    note: note(state),
                })
            })?
            .collect()
        })
        .map_err(sql)
}

/// The current season's weekends, in order, with the weather of each day.
pub fn season(db: &Db) -> Result<Vec<Weekend>> {
    weekends(db, None)
}

fn weekend(db: &Db, race: i64) -> Result<Weekend> {
    weekends(db, Some(race))?
        .pop()
        .ok_or_else(|| Error::Other(format!("race {race} is not on the current season's calendar")))
}

fn cell_edit(race: i64, column: String, value: Cell) -> Edit {
    Edit {
        table: "Races".into(),
        rowid: race,
        column,
        value,
    }
}

/// The edits that give the day `slot` of the race `race` the sky `state` and the temperature `temperature`, either
/// left as it is when not given. A race that has been run keeps its weather.
pub fn plan(
    db: &Db,
    race: i64,
    slot: Slot,
    state: Option<i64>,
    temperature: Option<f64>,
) -> Result<Vec<Edit>> {
    let w = weekend(db, race)?;
    if w.state == 2 {
        return Err(Error::Other(format!(
            "Round {} {}: the race has been run, its weather stays",
            w.round, w.track
        )));
    }
    let mut out = Vec::new();
    if let Some(s) = state {
        if !STATES.iter().any(|(v, _)| *v == s) {
            return Err(Error::Other(format!("{s} is not one of the game's skies")));
        }
        out.push(cell_edit(
            race,
            format!("WeatherState{}", slot.suffix()),
            Cell::Int(s),
        ));
    }
    if let Some(t) = temperature {
        out.push(cell_edit(
            race,
            format!("Temperature{}", slot.suffix()),
            Cell::Real(t),
        ));
    }
    Ok(out)
}

/// A small fixed-seed generator, so a plan rolled twice with one seed is the same plan.
struct Roll(u64);

impl Roll {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[((self.next() * from.len() as f64) as usize).min(from.len() - 1)]
    }
}

const DRY: [i64; 3] = [1, 2, 4];
const RAIN: [i64; 3] = [8, 16, 32];

/// The edits of a preset over the races `races` (every race to come when empty): days run already and races run
/// are left alone; `seed` drives the presets that roll.
pub fn preset(db: &Db, preset: Preset, races: &[i64], seed: u64) -> Result<Vec<Edit>> {
    let mut roll = Roll(seed.max(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut out = Vec::new();
    for w in season(db)? {
        if w.state != 0 || (!races.is_empty() && !races.contains(&w.race)) {
            continue;
        }
        let template: Option<(f64, f64, f64)> = db
            .conn
            .query_row(
                "SELECT (t.RainMin + t.RainMax) / 2.0, t.TemperatureMin, t.TemperatureMax FROM Races_Templates t \
                 JOIN Races r ON r.TrackID = t.TrackID WHERE r.RaceID = ?1",
                [w.race],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        for sky in &w.skies {
            let (state, temperature) = match preset {
                Preset::Dry => (if sky.wet { 2 } else { sky.state }, None),
                Preset::Wet => (if sky.wet { sky.state } else { 16 }, None),
                Preset::WetQualifying => match sky.slot {
                    Slot::Qualifying => (if sky.wet { sky.state } else { 16 }, None),
                    Slot::Race => (if sky.wet { 2 } else { sky.state }, None),
                    Slot::Practice => (sky.state, None),
                },
                Preset::Reroll => {
                    let (chance, lo, hi) = template.unwrap_or((0.1, sky.temperature, sky.temperature));
                    let wet = roll.next() < chance;
                    let state = roll.pick(if wet { &RAIN } else { &DRY });
                    let t = lo + (hi - lo) * roll.next();
                    (state, Some((t * 10.0).round() / 10.0))
                }
                Preset::Chaos => {
                    let wet = roll.next() < 0.5;
                    (roll.pick(if wet { &RAIN } else { &DRY }), None)
                }
            };
            if state != sky.state {
                out.push(cell_edit(
                    w.race,
                    format!("WeatherState{}", sky.slot.suffix()),
                    Cell::Int(state),
                ));
            }
            if let Some(t) = temperature.filter(|t| (t - sky.temperature).abs() > f64::EPSILON) {
                out.push(cell_edit(
                    w.race,
                    format!("Temperature{}", sky.slot.suffix()),
                    Cell::Real(t),
                ));
            }
        }
    }
    Ok(out)
}

/// What a weather edit is to a player: `Round 3 Silverstone: qualifying weather`.
fn label_of(weekends: &[Weekend], e: &Edit) -> String {
    let what = if e.column.starts_with("WeatherState") {
        "weather"
    } else if e.column.starts_with("Temperature") {
        "temperature"
    } else {
        "rain"
    };
    let day = Slot::ALL
        .into_iter()
        .find(|s| e.column.ends_with(s.suffix()))
        .map_or("", Slot::label)
        .to_lowercase();
    match weekends.iter().find(|w| w.race == e.rowid) {
        Some(w) => format!("Round {} {}: {day} {what}", w.round, w.track),
        None => format!("{} row {}: {}", e.table, e.rowid, e.column),
    }
}

impl Career {
    /// The current season's weekends with the weather of each day.
    pub fn weather(&self) -> Result<Vec<Weekend>> {
        season(&self.db)
    }

    /// Sets the weather of one day of a weekend to come: its sky, its temperature, or both.
    pub fn set_weather(
        &mut self,
        race: i64,
        slot: Slot,
        state: Option<i64>,
        temperature: Option<f64>,
    ) -> Result<Vec<Change>> {
        let edits = plan(&self.db, race, slot, state, temperature)?;
        self.apply_weather(edits)
    }

    /// Applies a whole-season weather plan to the races `races` (every race to come when empty).
    pub fn weather_preset(&mut self, preset: Preset, races: &[i64], seed: u64) -> Result<Vec<Change>> {
        let edits = self::preset(&self.db, preset, races, seed)?;
        self.apply_weather(edits)
    }

    fn apply_weather(&mut self, edits: Vec<Edit>) -> Result<Vec<Change>> {
        if edits.is_empty() {
            return Ok(Vec::new());
        }
        let weekends = season(&self.db)?;
        self.write(|w| {
            for e in &edits {
                w.label(label_of(&weekends, e));
                w.set(e)?;
            }
            Ok(())
        })
        .map(|(_, made)| made)
    }
}
