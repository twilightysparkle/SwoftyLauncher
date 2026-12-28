//! The team names of a content's seasons. A career add-on whose seasons rename the game's teams ships them in
//! `data/years.json`: the career mode it is for, the stat id behind each team slot and each season's team per slot.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::Career;
use super::list::{ResumeRow, SaveCareer, key_of};
use crate::manifest::AddonManifest;
use crate::store::Store;

const FILE: &str = "data/years.json";

#[derive(Debug, Deserialize)]
pub(super) struct SeasonTeams {
    mode: String,
    slots: Vec<TeamSlot>,
    seasons: BTreeMap<String, Season>,
}

#[derive(Debug, Deserialize)]
struct TeamSlot {
    slot: u32,
    team_stat_id: u32,
}

#[derive(Debug, Deserialize)]
struct Season {
    teams: Vec<Team>,
}

#[derive(Debug, Deserialize)]
struct Team {
    slot: u32,
    #[serde(default)]
    name: String,
}

impl SeasonTeams {
    /// The files of the add-ons in `order`. One that doesn't read as this shape is another file of the same name.
    pub(super) fn of(store: &Store, order: &[&AddonManifest]) -> Vec<Self> {
        order
            .iter()
            .filter_map(|m| std::fs::read(store.addon_dir(&m.id).join(FILE)).ok())
            .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
            .collect()
    }

    fn name(&self, year: i64, stat: u32) -> Option<&str> {
        let slot = self.slots.iter().find(|s| s.team_stat_id == stat)?.slot;
        self.seasons
            .get(&year.to_string())?
            .teams
            .iter()
            .find(|t| t.slot == slot && !t.name.is_empty())
            .map(|t| t.name.as_str())
    }
}

/// Give each row of a career in such a mode the name its team has in the season its slot is in. The career index
/// records a year and the season it is the year of (`season_index`, 1-based as the row's season); a year recorded for
/// another season than the slot's names nothing. A team that changes its name loses the stock colour with it.
pub(super) fn rename(
    rows: &mut [ResumeRow],
    saved: &[SaveCareer],
    careers: &[Career],
    files: &[SeasonTeams],
) {
    for row in rows {
        let Some(file) = files.iter().find(|f| f.mode == row.game_mode) else {
            continue;
        };
        let Some((stat, season)) = saved
            .iter()
            .find(|c| c.mode == row.game_mode && key_of(&c.slot) == row.key)
            .and_then(|c| Some((c.slot.team?, i64::from(c.slot.season?) + 1)))
        else {
            continue;
        };
        let year = careers
            .iter()
            .filter(|c| c.field("slot") == Some(row.key.as_str()) && c.field("mode").is_some())
            .filter(|c| number(c, "season_index") == Some(season))
            .find_map(|c| number(c, "season"));
        if let Some(name) = year.and_then(|y| file.name(y, stat)).filter(|n| *n != row.team) {
            row.team = name.to_owned();
            row.colour = None;
        }
    }
}

fn number(c: &Career, name: &str) -> Option<i64> {
    c.extra.get(name).and_then(serde_json::Value::as_i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saves::plain::Slot;

    fn file() -> SeasonTeams {
        serde_json::from_str(
            r#"{ "schema_version": 1, "mode": "driver_career_sw_progressive",
                 "slots": [{ "slot": 1, "key": "mercedes", "team_stat_id": 476 }],
                 "seasons": { "2008": { "teams": [{ "slot": 1, "name": "Hon Duh Racing", "code": "HND" }] },
                              "2009": { "teams": [{ "slot": 1, "name": "Prawn GP" }] } } }"#,
        )
        .unwrap()
    }

    fn row(game_mode: &str) -> ResumeRow {
        ResumeRow {
            key: "611c61237d0b8efb".into(),
            game_mode: game_mode.into(),
            team: "Mercedes".into(),
            colour: Some(1),
            ..ResumeRow::default()
        }
    }

    fn saved(game_mode: &str) -> SaveCareer {
        SaveCareer {
            mode: game_mode.into(),
            slot: Slot {
                slot: 1,
                guid: "611c61237d0b8efb".into(),
                name: String::new(),
                season: Some(0),
                round: Some(0),
                team: Some(476),
                driver: Some(109),
                last_played: 1,
                flags: 0,
            },
            kept: false,
        }
    }

    fn renamed(game_mode: &str, season: i64) -> (String, Option<u32>) {
        recorded(game_mode, season, Some(1))
    }

    fn recorded(game_mode: &str, season: i64, season_index: Option<i64>) -> (String, Option<u32>) {
        let career: Career = serde_json::from_value(serde_json::json!({
            "career": "driver_career_sw_progressive:611c61237d0b8efb",
            "slot": "611c61237d0b8efb",
            "mode": "driver_career",
            "season": season,
            "season_index": season_index,
        }))
        .unwrap();
        let mut rows = [row(game_mode)];
        rename(&mut rows, &[saved(game_mode)], &[career], &[file()]);
        (rows[0].team.clone(), rows[0].colour)
    }

    #[test]
    fn a_season_careers_team_is_named_as_that_season_names_it() {
        assert_eq!(
            renamed("driver_career_sw_progressive", 2008),
            ("Hon Duh Racing".into(), None)
        );
        assert_eq!(
            renamed("driver_career_sw_progressive", 2009),
            ("Prawn GP".into(), None)
        );
    }

    #[test]
    fn a_year_recorded_for_another_season_than_the_slots_names_nothing() {
        for season_index in [None, Some(0), Some(2)] {
            assert_eq!(
                recorded("driver_career_sw_progressive", 2009, season_index),
                ("Mercedes".into(), Some(1))
            );
        }
    }

    #[test]
    fn another_mode_or_an_unlisted_year_keeps_the_stock_name() {
        assert_eq!(renamed("driver_career_25", 2008), ("Mercedes".into(), Some(1)));
        assert_eq!(
            renamed("driver_career_sw_progressive", 2030),
            ("Mercedes".into(), Some(1))
        );
    }
}
