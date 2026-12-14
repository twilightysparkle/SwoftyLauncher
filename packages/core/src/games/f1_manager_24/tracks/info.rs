//! What the game's Circuits screens say about a track: the `info` block of a `track` record. It turns into values of
//! the slot's own `Races_Tracks` row, historic staff for a lap record holder the game has no row for, the slot's own
//! past races and results, and a `Races_Strategies` copy scaled to the slot's laps. Nothing here touches another
//! track's row. A value the block leaves out keeps what the slot's row already has, except a lap record: no record
//! is the game's own empty rendering (a lap time of 0 and year 0).

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use super::tables::Table;
use crate::games::f1_manager_24::volta::Change;

/// The F1 rule for a race's laps: the fewest whole laps that cover 305 km.
pub fn race_laps(length_km: f64) -> u32 {
    (305.0 / length_km).ceil() as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CircuitType {
    Balanced,
    Downforce,
    Power,
}

impl CircuitType {
    fn code(self) -> i64 {
        match self {
            Self::Balanced => 0,
            Self::Downforce => 1,
            Self::Power => 2,
        }
    }
}

/// The fastest race lap ever on the layout. Leave `lap_record` out for a layout that never hosted a race.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LapRecord {
    /// Seconds, `83.135` for 1:23.135.
    pub time: f64,
    /// A `Staff_DriverData` id: one of the game's, or one of this block's `staff`.
    pub driver: u32,
    pub year: u32,
}

/// A driver the game has no row for, added as a retired historic driver like the game's own record holders.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Staff {
    /// A free `StaffID` above the game's (536 and up); one per person across all addons.
    pub id: u32,
    pub first_name: String,
    pub last_name: String,
    pub country_id: u32,
    /// `1971-02-24`.
    pub born: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finisher {
    pub pos: u32,
    pub driver: u32,
    pub team: u32,
    pub laps: u32,
    /// Race time in seconds for a finisher on the lead lap; 0 for a lapped or retired car, as the game stores it.
    #[serde(default)]
    pub time: f64,
    #[serde(default)]
    pub fastest_lap: f64,
    #[serde(default)]
    pub points: u32,
    #[serde(default)]
    pub dnf: bool,
    pub start: u32,
}

/// A real past Grand Prix on the layout in a season the game's database holds (2020 to 2023).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Race {
    pub season: u32,
    /// `2020-10-11`.
    pub date: String,
    pub results: Vec<Finisher>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Info {
    #[serde(default)]
    pub circuit_type: Option<CircuitType>,
    /// The year of the layout's first Formula 1 Grand Prix.
    #[serde(default)]
    pub first_gp: Option<u32>,
    #[serde(default)]
    pub lap_record: Option<LapRecord>,
    #[serde(default)]
    pub safety_car_chance: Option<f64>,
    /// What a pit stop costs in seconds, the `Pit Lane Time Loss` row.
    #[serde(default)]
    pub pit_loss: Option<f64>,
    #[serde(default)]
    pub green_flag_loss: Option<f64>,
    #[serde(default)]
    pub safety_car_loss: Option<f64>,
    #[serde(default)]
    pub start_finish_offset_km: Option<f64>,
    #[serde(default)]
    pub staff: Vec<Staff>,
    #[serde(default)]
    pub history: Vec<Race>,
}

/// What an `info` block adds to a slot's changes.
#[derive(Debug, Default)]
pub struct Plan {
    /// Run before the slot's `Races_Tracks` values: staff the lap record names.
    pub before: Vec<(String, Change)>,
    /// `Races_Tracks` columns, under the record's own `db`.
    pub values: BTreeMap<String, Value>,
    /// Run after them: the slot's past races, strategies scaled to its laps.
    pub after: Vec<(String, Change)>,
}

const STAFF_TEMPLATE: u32 = 258;

fn esc(s: &str) -> String {
    s.replace('\'', "''")
}

fn staff_sql(id: u32, s: &Staff) -> Vec<String> {
    let t = STAFF_TEMPLATE;
    vec![
        format!(
            "INSERT OR IGNORE INTO Staff_BasicData (StaffID, FirstName, LastName, CountryID, DOB, DOB_ISO, Gender, \
             IsGeneratedStaff, PhotoDay, FaceType, FaceIndex, AgeType, IsGeneratedForCustomTeam) VALUES ({id}, '{}', \
             '{}', {}, CAST(julianday('{b}') - julianday('1899-12-30') AS INTEGER), '{b}', 0, 1, NULL, NULL, NULL, \
             NULL, 0)",
            esc(&s.first_name),
            esc(&s.last_name),
            s.country_id,
            b = esc(&s.born),
        ),
        format!(
            "INSERT OR IGNORE INTO Staff_GameData (StaffID, StaffType, RetirementAge, Retired, PermaTraitSpawnBoost, \
             BestTeamFormula, BestF1PosInTeamSinceGameStart, DevelopmentPlan, ExpectedRankForTeam, AchievementScore, \
             ExpectedQualityScore, ExpectedTimeScore) SELECT {id}, StaffType, RetirementAge, Retired, \
             PermaTraitSpawnBoost, BestTeamFormula, BestF1PosInTeamSinceGameStart, DevelopmentPlan, \
             ExpectedRankForTeam, AchievementScore, ExpectedQualityScore, ExpectedTimeScore FROM Staff_GameData \
             WHERE StaffID = {t}"
        ),
        format!(
            "INSERT OR IGNORE INTO Staff_DriverData (StaffID, Improvability, Aggression, DriverCode, \
             WantsChampionDriverNumber, LastKnownDriverNumber, AssignedCarNumber, HasSuperLicense, HasWonF2, HasWonF3, \
             HasRacedEnoughToJoinF1, PerformanceEvaluationDay, Marketability, TargetMarketability, \
             MarketabilityProgress, FeederSeriesAssignedCarNumber) SELECT {id}, Improvability, Aggression, \
             DriverCode, WantsChampionDriverNumber, LastKnownDriverNumber, AssignedCarNumber, HasSuperLicense, \
             HasWonF2, HasWonF3, HasRacedEnoughToJoinF1, PerformanceEvaluationDay, Marketability, \
             TargetMarketability, MarketabilityProgress, FeederSeriesAssignedCarNumber FROM Staff_DriverData WHERE \
             StaffID = {t}"
        ),
        format!(
            "INSERT OR IGNORE INTO Staff_State (StaffID, UnspentXP, XPGainedLastRace, XPGainedLastWeek, Mentality, \
             MentalityOpinion) SELECT {id}, UnspentXP, XPGainedLastRace, XPGainedLastWeek, Mentality, \
             MentalityOpinion FROM Staff_State WHERE StaffID = {t}"
        ),
        format!(
            "INSERT OR IGNORE INTO Staff_PerformanceStats (StaffID, StatID, Val, Max) SELECT {id}, StatID, Val, Max \
             FROM Staff_PerformanceStats WHERE StaffID = {t}"
        ),
        format!(
            "INSERT OR IGNORE INTO Staff_ContractPatience (StaffID, TeamID, Patience, LastNegotiationDay, \
             SuitabilityRating, TeamOpinionRating, OptimalAppealRangeMin, OptimalAppealRangeMax, \
             PreviousAppealRangeMin, PreviousAppealRangeMax, ContractAcceptanceThreshold) SELECT {id}, TeamID, \
             Patience, LastNegotiationDay, SuitabilityRating, TeamOpinionRating, OptimalAppealRangeMin, \
             OptimalAppealRangeMax, PreviousAppealRangeMin, PreviousAppealRangeMax, ContractAcceptanceThreshold \
             FROM Staff_ContractPatience WHERE StaffID = {t}"
        ),
    ]
}

fn race_sql(track: u32, r: &Race) -> Vec<String> {
    let season = r.season;
    let date = esc(&r.date);
    let mut out = vec![format!(
        "INSERT INTO Races (RaceID, SeasonID, Day, TrackID, State, RainPractice, TemperaturePractice, \
         WeatherStatePractice, RainQualifying, TemperatureQualifying, WeatherStateQualifying, RainRace, \
         TemperatureRace, WeatherStateRace, WeekendType) SELECT (SELECT COALESCE(MAX(RaceID), 0) + 1 FROM Races), \
         {season}, CAST(julianday('{date}') - julianday('1899-12-30') AS INTEGER), {track}, 2, 0, 0, 0, 0, 0, 0, 0, \
         0, 0, 0 WHERE NOT EXISTS (SELECT 1 FROM Races WHERE TrackID = {track} AND SeasonID = {season})"
    )];
    for f in &r.results {
        out.push(format!(
            "INSERT OR IGNORE INTO Races_Results (Season, RaceID, FinishingPos, DriverID, TeamID, Laps, Time, \
             FastestLap, Points, DNF, SuccessfulOvertakes, FailedOvertakes, SuccessfulDefends, FailedDefends, \
             SafetyCarDeployments, VirtualSafetyCarDeployments, StartingPos, FuelUsed, Performance) VALUES \
             ({season}, (SELECT RaceID FROM Races WHERE TrackID = {track} AND SeasonID = {season}), {}, {}, {}, {}, \
             {}, {}, {}, {}, 0, 0, 0, 0, 0, 0, {}, 110, 2)",
            f.pos,
            f.driver,
            f.team,
            f.laps,
            f.time,
            f.fastest_lap,
            f.points,
            i32::from(f.dnf),
            f.start
        ));
    }
    out
}

/// What an `info` block gives the slot `id` built from `base`. `game` is whether the rows go to the game's database
/// for new careers, which may add staff and past races; a career save keeps its own people and history.
pub fn plan(info: &Info, id: u32, base: u32, tables: &[Table], game: bool) -> Plan {
    let mut plan = Plan::default();
    let v = &mut plan.values;
    if let Some(t) = info.circuit_type {
        v.insert("TypeOfTrack".into(), json!(t.code()));
    }
    if let Some(y) = info.first_gp {
        v.insert("FirstRace".into(), json!(y));
    }
    let new_driver = |driver: u32| info.staff.iter().any(|s| s.id == driver);
    match &info.lap_record {
        Some(r) if game || !new_driver(r.driver) => {
            v.insert("FastestLap".into(), json!(r.time));
            v.insert("FastestLapDriverID".into(), json!(r.driver));
            v.insert("FastestLapYear".into(), json!(r.year));
        }
        Some(_) => {}
        None => {
            v.insert("FastestLap".into(), json!(0));
            v.insert("FastestLapYear".into(), json!(0));
        }
    }
    for (key, value) in [
        ("SafetyCarChance", info.safety_car_chance),
        ("PitLaneTimeLoss", info.pit_loss),
        ("GreenFlagTimeLoss", info.green_flag_loss),
        ("SafetyCarTimeLoss", info.safety_car_loss),
        ("StartFinishLineOffset", info.start_finish_offset_km),
    ] {
        if let Some(value) = value {
            v.insert(key.into(), json!(value));
        }
    }
    if game {
        for s in &info.staff {
            plan.before
                .push((format!("staff_{}", s.id), Change::Sql(staff_sql(s.id, s))));
        }
        for r in &info.history {
            plan.after
                .push((format!("history_{}", r.season), Change::Sql(race_sql(id, r))));
        }
    }
    plan.after.extend(scaled(id, base, tables));
    plan
}

/// The slot's mirrored `Races_Strategies` scaled to its laps, for a track with or without an `info` block.
pub fn scaled(id: u32, base: u32, tables: &[Table]) -> Option<(String, Change)> {
    let table = tables.iter().find(|t| t.name == "Races_Strategies")?;
    let sql = strategies_scaled(id, base, &table.columns)?;
    Some(("strategies_scaled".to_owned(), Change::Sql(vec![sql])))
}

/// `Races_Strategies` rows mirrored from the base, with their laps scaled from the base's race laps to the slot's.
fn strategies_scaled(id: u32, base: u32, have: &[String]) -> Option<String> {
    let ratio = format!(
        "(SELECT Laps FROM Races_Tracks WHERE TrackID = {id}) * 1.0 / (SELECT Laps FROM Races_Tracks WHERE TrackID = \
         {base})"
    );
    let columns = [
        "StartingLap",
        "EndingLap",
        "PitLap",
        "PitWindowStart",
        "PitWindowOptimal",
        "PitWindowEnd",
    ];
    let sets: Vec<String> = columns
        .iter()
        .filter(|c| have.iter().any(|h| h == *c))
        .map(|c| format!("{c} = MAX(1, CAST(ROUND({c} * {ratio}) AS INTEGER))"))
        .collect();
    (!sets.is_empty()).then(|| {
        format!(
            "UPDATE Races_Strategies SET {} WHERE TrackID = {id}",
            sets.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_laps_rule_matches_the_games_tracks() {
        for (km, laps) in [
            (5.412, 57),
            (7.004, 44),
            (6.174, 50),
            (4.428, 69),
            (5.543, 56),
            (4.563, 67),
            (3.78, 81),
        ] {
            assert_eq!(race_laps(km), laps, "{km}");
        }
    }

    #[test]
    fn a_block_without_a_lap_record_says_there_is_none() {
        let p = plan(&Info::default(), 43, 2, &[], true);
        assert_eq!(p.values["FastestLap"], json!(0));
        assert_eq!(p.values["FastestLapYear"], json!(0));
        assert!(!p.values.contains_key("FastestLapDriverID"));
    }

    #[test]
    fn a_new_holder_is_added_before_the_row_that_names_him() {
        let info = Info {
            lap_record: Some(LapRecord {
                time: 83.135,
                driver: 536,
                year: 1997,
            }),
            staff: vec![Staff {
                id: 536,
                first_name: "Heinz-Harald".into(),
                last_name: "Frentzen".into(),
                country_id: 60,
                born: "1967-05-18".into(),
            }],
            ..Info::default()
        };
        let game = plan(&info, 36, 2, &[], true);
        assert_eq!(game.before.len(), 1);
        assert_eq!(game.values["FastestLapDriverID"], json!(536));
        let save = plan(&info, 36, 2, &[], false);
        assert!(save.before.is_empty() && !save.values.contains_key("FastestLapDriverID"));
    }
}
