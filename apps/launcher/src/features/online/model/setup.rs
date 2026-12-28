//! A lap's car setup, grouped as the setup screen groups it, and the setups drivers share.

use super::overview::{Driver, SeasonCard};
use crate::features::online::look::year_of;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Setup {
    pub values: Vec<(&'static str, f32)>,
    pub compound: Option<String>,
    pub changed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Plain,
    Percent,
    Degrees,
    Psi,
    Kg,
}

/// A setup a driver shares: the one of their fastest lap on a track in a car.
#[derive(Debug, Clone, PartialEq)]
pub struct SharedSetup {
    pub lap_id: String,
    pub driver: Driver,
    pub season: String,
    pub track: String,
    pub wet: bool,
    pub car: String,
    pub time_ms: u64,
    pub setup: Setup,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupSeason {
    pub id: String,
    pub name: String,
    pub setups: u32,
    pub tracks: Vec<SetupTrack>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupTrack {
    pub id: String,
    pub name: String,
    pub flag: Option<String>,
    pub layout: Option<String>,
    pub setups: u32,
}

/// Where the Setups page is: every season, a season's tracks, or a track's setups.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetupPlace {
    pub season: Option<String>,
    pub track: Option<String>,
}

/// A season's box on the Setups page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeasonBox {
    pub id: String,
    pub name: String,
    pub year: Option<String>,
    pub cover: Option<String>,
    pub setups: u32,
}

/// Every season, newest year first and those without a year last, also the seasons nobody shared a setup of yet.
pub fn season_boxes(shared: &[SetupSeason], all: &[SeasonCard]) -> Vec<SeasonBox> {
    let of = |id: &str, name: &str, cover: Option<String>, setups: u32| SeasonBox {
        id: id.to_owned(),
        name: name.to_owned(),
        year: year_of(name),
        cover,
        setups,
    };
    let mut boxes: Vec<SeasonBox> = shared
        .iter()
        .map(|s| {
            let card = all.iter().find(|c| c.id == s.id);
            of(&s.id, &s.name, card.and_then(|c| c.cover.clone()), s.setups)
        })
        .collect();
    boxes.extend(
        all.iter()
            .filter(|c| shared.iter().all(|s| s.id != c.id))
            .map(|c| of(&c.id, &c.name, c.cover.clone(), 0)),
    );
    boxes.sort_by(|a, b| {
        (&b.year, b.setups > 0)
            .cmp(&(&a.year, a.setups > 0))
            .then_with(|| a.name.cmp(&b.name))
    });
    boxes
}

/// The tracks `query` names, in the season `within` or in all of them.
pub fn tracks_named<'a>(
    seasons: &'a [SetupSeason],
    within: Option<&str>,
    query: &str,
) -> Vec<(&'a SetupSeason, &'a SetupTrack)> {
    let query = query.to_lowercase();
    seasons
        .iter()
        .filter(|s| within.is_none_or(|id| s.id == id))
        .flat_map(|s| s.tracks.iter().map(move |t| (s, t)))
        .filter(|(_, t)| t.name.to_lowercase().contains(&query))
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SetupList {
    pub seasons: Vec<SetupSeason>,
    pub rows: Vec<SharedSetup>,
    pub total: u32,
    /// How many rows the server has sent so far, the offset of the next page: `rows` can hold fewer.
    pub read: u32,
}

impl SetupList {
    pub fn add(&mut self, next: SetupList) {
        self.total = next.total;
        self.read = if next.read == 0 {
            self.total
        } else {
            self.read + next.read
        };
        self.seasons = next.seasons;
        self.rows.extend(next.rows);
    }

    pub fn more(&self) -> bool {
        self.read < self.total
    }
}

pub type SetupRow = (&'static str, &'static str, Unit);

pub const SETUP_GROUPS: [(&str, &[SetupRow]); 7] = [
    (
        "Aerodynamics",
        &[
            ("front_wing", "Front wing", Unit::Plain),
            ("rear_wing", "Rear wing", Unit::Plain),
        ],
    ),
    (
        "Transmission",
        &[
            ("diff_on_throttle", "Differential on throttle", Unit::Percent),
            ("diff_off_throttle", "Differential off throttle", Unit::Percent),
            ("engine_braking", "Engine braking", Unit::Percent),
        ],
    ),
    (
        "Suspension geometry",
        &[
            ("front_camber", "Front camber", Unit::Degrees),
            ("rear_camber", "Rear camber", Unit::Degrees),
            ("front_toe", "Front toe", Unit::Degrees),
            ("rear_toe", "Rear toe", Unit::Degrees),
        ],
    ),
    (
        "Suspension",
        &[
            ("front_suspension", "Front suspension", Unit::Plain),
            ("rear_suspension", "Rear suspension", Unit::Plain),
            ("front_anti_roll_bar", "Front anti-roll bar", Unit::Plain),
            ("rear_anti_roll_bar", "Rear anti-roll bar", Unit::Plain),
            ("front_ride_height", "Front ride height", Unit::Plain),
            ("rear_ride_height", "Rear ride height", Unit::Plain),
        ],
    ),
    (
        "Brakes",
        &[
            ("brake_pressure", "Brake pressure", Unit::Percent),
            ("brake_bias", "Brake bias", Unit::Percent),
        ],
    ),
    (
        "Tyres",
        &[
            ("tyre_pressure_fl", "Front left pressure", Unit::Psi),
            ("tyre_pressure_fr", "Front right pressure", Unit::Psi),
            ("tyre_pressure_rl", "Rear left pressure", Unit::Psi),
            ("tyre_pressure_rr", "Rear right pressure", Unit::Psi),
        ],
    ),
    ("Fuel", &[("fuel_load", "Fuel load", Unit::Kg)]),
];

pub fn setup_value_text(v: f32, unit: Unit) -> String {
    let n = if (v - v.round()).abs() < 0.005 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.2}").trim_end_matches('0').to_owned()
    };
    match unit {
        Unit::Plain => n,
        Unit::Percent => format!("{n}%"),
        Unit::Degrees => format!("{n}\u{b0}"),
        Unit::Psi => format!("{n}\u{a0}psi"),
        Unit::Kg => format!("{n} kg"),
    }
}

impl Setup {
    pub fn get(&self, key: &str) -> Option<f32> {
        self.values.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty() && self.compound.is_none()
    }

    pub fn difference(&self, mine: &Setup, key: &str) -> Option<f32> {
        let (a, b) = (self.get(key)?, mine.get(key)?);
        ((a - b).abs() > 0.004).then_some(a - b)
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        for (group, rows) in SETUP_GROUPS {
            let lines: Vec<String> = rows
                .iter()
                .filter_map(|(key, label, unit)| {
                    self.get(key)
                        .map(|v| format!("  {label}: {}", setup_value_text(v, *unit)))
                })
                .collect();
            let compound = (group == "Tyres").then(|| self.compound.clone()).flatten();
            if lines.is_empty() && compound.is_none() {
                continue;
            }
            out.push_str(group);
            out.push('\n');
            if let Some(c) = compound {
                out.push_str(&swofty_i18n::trf!("  Compound: {c}\n", c = c));
            }
            for l in lines {
                out.push_str(&l);
                out.push('\n');
            }
        }
        out
    }
}
