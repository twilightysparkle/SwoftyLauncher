//! The F1 cars: the stats of the designs on them, the parts in stock, and the chart that compares the teams.

use std::ops::Range;

use serde::Serialize;

use super::{Builder, Choices, Domain, Kind, Label, Section, Spec, TEAM_NAME, View};
use crate::Result;
use crate::games::f1_manager_24::career::db::{Cell, Db, sql};
use crate::games::f1_manager_24::career::names;

pub(super) const DOMAIN: Domain = Domain {
    sections: &[
        Section::of("car", "Car performance", "TEAMS", car),
        Section::of("parts", "Parts in stock", "TEAMS", parts),
    ],
    after: &[],
};

const PART_TYPES: Choices = Choices::of(
    "SELECT Value, Name FROM Parts_Enum_Type ORDER BY Value",
    Label::Spaced,
);
const PART_STATS: Choices = Choices::of(
    "SELECT Value, Name FROM Parts_Enum_Stats ORDER BY Value",
    Label::Spaced,
);

fn car(_: &Db, _: &str) -> Result<Spec> {
    Ok(Spec {
        row_id: "v.rowid",
        row_label: format!(
            "{TEAM_NAME} || char(31) || char(30) || pt.Name || char(31) || char(30) || ps.Name"
        ),
        locked: "0",
        from: "FROM (SELECT DISTINCT TeamID, DesignID FROM Parts_CarLoadout WHERE DesignID IS NOT NULL) l \
               JOIN Teams t ON t.TeamID = l.TeamID JOIN Parts_Designs d ON d.DesignID = l.DesignID \
               JOIN Parts_Enum_Type pt ON pt.Value = d.PartType \
               JOIN Parts_Designs_StatValues v ON v.DesignID = d.DesignID \
               JOIN Parts_Enum_Stats ps ON ps.Value = v.PartStat \
               WHERE t.Formula = 1 AND ps.Name NOT LIKE 'DEPRECATED%' \
               ORDER BY t.TeamID, d.PartType, d.DesignID, v.PartStat"
            .into(),
        fields: Builder::new()
            .proven()
            .show("team", "Team", Kind::Name, TEAM_NAME)
            .show("part", "Part", Kind::Choice, "d.PartType")
            .choose(PART_TYPES)
            .show("design", "Design", Kind::Int, "d.DesignNumber")
            .show("stat", "Stat", Kind::Choice, "v.PartStat")
            .choose(PART_STATS)
            .edit(
                "rating",
                "Figure",
                Kind::Real,
                "v",
                "Parts_Designs_StatValues",
                "UnitValue",
            )
            .edit(
                "value",
                "Score",
                Kind::Real,
                "v",
                "Parts_Designs_StatValues",
                "Value",
            )
            .fields,
        ..Spec::default()
    })
}

fn parts(_: &Db, _: &str) -> Result<Spec> {
    Ok(Spec {
        row_id: "i.ItemID",
        row_label: format!("{TEAM_NAME} || char(31) || char(30) || pt.Name || ' #' || i.ManufactureNumber"),
        locked: "0",
        from: "FROM Parts_Items i JOIN Parts_Designs d ON d.DesignID = i.DesignID \
               JOIN Teams t ON t.TeamID = d.TeamID JOIN Parts_Enum_Type pt ON pt.Value = d.PartType \
               WHERE t.Formula = 1 AND i.BuildWork >= d.BuildWorkMax \
               ORDER BY d.TeamID, d.PartType, d.DesignNumber, i.ManufactureNumber"
            .into(),
        fields: Builder::new()
            .proven()
            .show("team", "Team", Kind::Name, TEAM_NAME)
            .show("part", "Part", Kind::Choice, "d.PartType")
            .choose(PART_TYPES)
            .show("design", "Design", Kind::Int, "d.DesignNumber")
            .show("number", "Number", Kind::Int, "i.ManufactureNumber")
            .show("car", "On car", Kind::Int, "i.AssociatedCar")
            .edit(
                "condition",
                "Condition",
                Kind::Percent,
                "i",
                "Parts_Items",
                "Condition",
            )
            .fields,
        ..Spec::default()
    })
}

/// The most a stat's score can be; the least is 0.
pub const SCORE_MAX: f64 = 1000.0;

/// `score` moved `by` points, stopping at 0 and [`SCORE_MAX`]; a score already past the limit it moves towards stays.
pub fn stepped(score: f64, by: f64) -> f64 {
    let moved = ((score + by) * 1e4).round() / 1e4;
    match by > 0.0 {
        true => moved.min(SCORE_MAX).max(score),
        false => moved.max(0.0).min(score),
    }
}

/// The rows of the Car performance view that are stats of the same part on the same car design as the row `at`, an
/// index into its rows.
pub fn part_rows(view: &View, at: usize) -> Range<usize> {
    let keys: Vec<usize> = ["team", "part", "design"]
        .iter()
        .filter_map(|k| view.field(k))
        .collect();
    let same = |other: usize| {
        keys.iter()
            .all(|&k| view.rows[other].cells[k].value == view.rows[at].cells[k].value)
    };
    let start = (0..at).rev().take_while(|&i| same(i)).last().unwrap_or(at);
    let end = (at..view.rows.len())
        .take_while(|&i| same(i))
        .last()
        .map_or(at, |i| i + 1);
    start..end
}

/// A part's stat compared across the F1 teams, from the designs on their cars: each team's score out of 100, the
/// game's own measure that puts every stat on one scale.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CarStat {
    pub part: String,
    pub stat: String,
    pub teams: Vec<(i64, f64)>,
}

/// Every part stat of the F1 cars, part by part, with each team's score.
pub fn car_stats(db: &Db) -> Result<Vec<CarStat>> {
    let rows: Vec<(String, String, i64, f64)> = db
        .conn
        .prepare(
            "SELECT pt.Name, ps.Name, l.TeamID, avg(v.Value) / 10.0 \
             FROM (SELECT DISTINCT TeamID, PartType, DesignID FROM Parts_CarLoadout WHERE DesignID IS NOT NULL) l \
             JOIN Teams t ON t.TeamID = l.TeamID AND t.Formula = 1 \
             JOIN Parts_Designs_StatValues v ON v.DesignID = l.DesignID \
             JOIN Parts_Enum_Type pt ON pt.Value = l.PartType JOIN Parts_Enum_Stats ps ON ps.Value = v.PartStat \
             WHERE ps.Name NOT LIKE 'DEPRECATED%' \
             GROUP BY l.PartType, v.PartStat, l.TeamID ORDER BY l.PartType, v.PartStat, l.TeamID",
        )
        .and_then(|mut s| {
            s.query_map([], |r| {
                Ok((
                    r.get_ref(0).map(Cell::of)?.text(),
                    r.get_ref(1).map(Cell::of)?.text(),
                    r.get(2)?,
                    r.get::<_, Option<f64>>(3)?.unwrap_or_default(),
                ))
            })?
            .collect()
        })
        .map_err(sql)?;
    let mut out: Vec<CarStat> = Vec::new();
    for (part, stat, team, score) in rows {
        let (part, stat) = (names::spaced(&part), names::spaced(&stat));
        match out.last_mut() {
            Some(last) if last.part == part && last.stat == stat => last.teams.push((team, score)),
            _ => out.push(CarStat {
                part,
                stat,
                teams: vec![(team, score)],
            }),
        }
    }
    Ok(out)
}
