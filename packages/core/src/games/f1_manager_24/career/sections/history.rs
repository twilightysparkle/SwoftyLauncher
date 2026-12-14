//! Each F1 team's record from before the career started: titles, wins, poles and podiums, to which the game adds
//! what the team wins in the career.

use super::{Builder, Domain, Kind, Section, Spec, TEAM_NAME};
use crate::Result;
use crate::games::f1_manager_24::career::db::Db;

pub(super) const DOMAIN: Domain = Domain {
    sections: &[Section::of("history", "Team history", "TEAMS", history)],
    after: &[],
};

const BEFORE: &str = "Teams_RaceRecordBeforeGameStart";

/// The record's columns the editor offers: key, label and column.
const RECORD: [(&str, &str, &str); 11] = [
    (
        "constructors",
        "Constructors' titles",
        "TotalConstructorChampionshipWins",
    ),
    ("drivers", "Drivers' titles", "TotalDriverChampionshipWins"),
    ("wins", "Wins", "TotalDriverWins"),
    ("poles", "Poles", "TotalDriverPoles"),
    ("podiums", "Podiums", "TotalDriverPodiums"),
    ("fastest", "Fastest laps", "TotalDriverFastestLaps"),
    ("points", "Points", "TotalDriverPoints"),
    ("starts", "Race starts", "TotalDriverStarts"),
    ("first", "First season", "FirstRace"),
    ("first_win", "First win", "FirstWin"),
    ("last_win", "Last win", "LastWin"),
];

fn history(_: &Db, _: &str) -> Result<Spec> {
    let mut b = Builder::new().proven();
    for (key, label, column) in RECORD {
        b = b.edit(key, label, Kind::Int, "r", BEFORE, column);
    }
    b = b
        .show(
            "career_titles",
            "Titles in this career",
            Kind::Int,
            "COALESCE(s.TotalConstructorChampionshipWins, 0)",
        )
        .show(
            "career_wins",
            "Wins in this career",
            Kind::Int,
            "COALESCE(s.TotalDriverWins, 0)",
        );
    Ok(Spec {
        row_id: "t.TeamID",
        row_label: TEAM_NAME.into(),
        locked: "0",
        from: "FROM Teams t JOIN Teams_RaceRecordBeforeGameStart r ON r.TeamID = t.TeamID \
               LEFT JOIN Teams_RaceRecordSinceGameStart s ON s.TeamID = t.TeamID ORDER BY t.Formula, t.TeamID"
            .into(),
        fields: b.fields,
        ..Spec::default()
    })
}
