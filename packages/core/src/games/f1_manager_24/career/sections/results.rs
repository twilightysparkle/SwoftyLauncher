//! The current season's results and standings, and the drivers' career records. All read-only here.

use super::{Builder, Domain, Kind, Section, Spec, TEAM_NAME};
use crate::Result;
use crate::games::f1_manager_24::career::db::{Db, sql};
use crate::games::f1_manager_24::career::names;

pub(super) const DOMAIN: Domain = Domain {
    sections: &[
        Section::of("results", "Race results", "SEASON", results),
        Section::of("constructors", "Constructors", "SEASON", constructors),
        Section::of("records", "Career records", "SEASON", records),
    ],
    after: &[],
};

/// The current season's F1 drivers by their place in the championship, with where each finished every race run.
fn results(db: &Db, _: &str) -> Result<Spec> {
    let races: Vec<(i64, String)> = db
        .conn
        .prepare(
            "SELECT r.RaceID, coalesce(n.Name, rt.Name) FROM Races r JOIN Races_Tracks rt ON rt.TrackID = r.TrackID \
             LEFT JOIN temp.track_names n ON n.TrackID = r.TrackID \
             WHERE r.SeasonID = (SELECT CurrentSeason FROM Player_State) AND r.State = 2 ORDER BY r.Day",
        )
        .and_then(|mut s| {
            s.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?
                .collect()
        })
        .map_err(sql)?;
    let mut b = Builder::new()
        .show("pos", "Position", Kind::Int, "ds.Position")
        .show(
            "team",
            "Team",
            Kind::Name,
            &format!(
                "(SELECT {TEAM_NAME} FROM Races_Results x JOIN Teams t ON t.TeamID = x.TeamID \
                  WHERE x.DriverID = ds.DriverID AND x.Season = ds.SeasonID ORDER BY x.RaceID DESC LIMIT 1)"
            ),
        )
        .show("points", "Points", Kind::Int, "ds.Points")
        .show(
            "wins",
            "Wins",
            Kind::Int,
            "(SELECT count(*) FROM Races_Results x WHERE x.DriverID = ds.DriverID AND x.Season = ds.SeasonID \
              AND x.FinishingPos = 1)",
        );
    for (round, (race, track)) in races.iter().enumerate() {
        b = b.show(
            &format!("race{race}"),
            &format!("{} {}", round + 1, names::spaced(&names::pretty(track))),
            Kind::Text,
            &format!(
                "(SELECT CASE WHEN x.DNF <> 0 THEN 'DNF' ELSE CAST(x.FinishingPos AS TEXT) END \
                  FROM Races_Results x WHERE x.RaceID = {race} AND x.DriverID = ds.DriverID)"
            ),
        );
    }
    Ok(Spec {
        row_id: "ds.DriverID",
        row_label: "b.FirstName || char(31) || b.LastName".into(),
        locked: "1",
        from: "FROM Races_DriverStandings ds JOIN Staff_BasicData b ON b.StaffID = ds.DriverID \
               WHERE ds.SeasonID = (SELECT CurrentSeason FROM Player_State) AND ds.RaceFormula = 1 \
               ORDER BY ds.Position, ds.DriverID"
            .into(),
        fields: b.fields,
        ..Spec::default()
    })
}

fn constructors(_: &Db, _: &str) -> Result<Spec> {
    Ok(Spec {
        row_id: "ts.TeamID",
        row_label: TEAM_NAME.into(),
        locked: "1",
        from: "FROM Races_TeamStandings ts JOIN Teams t ON t.TeamID = ts.TeamID \
               WHERE ts.SeasonID = (SELECT CurrentSeason FROM Player_State) AND ts.RaceFormula = 1 \
               ORDER BY ts.Position, ts.TeamID"
            .into(),
        fields: Builder::new()
            .show("pos", "Position", Kind::Int, "ts.Position")
            .show("points", "Points", Kind::Int, "ts.Points")
            .show(
                "wins",
                "Wins",
                Kind::Int,
                "(SELECT count(*) FROM Races_Results x WHERE x.TeamID = ts.TeamID AND x.Season = ts.SeasonID \
                  AND x.FinishingPos = 1)",
            )
            .show(
                "podiums",
                "Podiums",
                Kind::Int,
                "(SELECT count(*) FROM Races_Results x WHERE x.TeamID = ts.TeamID AND x.Season = ts.SeasonID \
                  AND x.FinishingPos <= 3)",
            )
            .show(
                "poles",
                "Poles",
                Kind::Int,
                "(SELECT count(*) FROM Races_Results x WHERE x.TeamID = ts.TeamID AND x.Season = ts.SeasonID \
                  AND x.StartingPos = 1)",
            )
            .show(
                "dnfs",
                "Retirements",
                Kind::Int,
                "(SELECT count(*) FROM Races_Results x WHERE x.TeamID = ts.TeamID AND x.Season = ts.SeasonID \
                  AND x.DNF <> 0)",
            )
            .fields,
        ..Spec::default()
    })
}

/// The sum of a career record over the seasons before the game started and since.
fn record(column: &str) -> String {
    format!("coalesce(rb.{column}, 0) + coalesce(rs.{column}, 0)")
}

fn records(_: &Db, _: &str) -> Result<Spec> {
    Ok(Spec {
        row_id: "b.StaffID",
        row_label: "b.FirstName || char(31) || b.LastName".into(),
        locked: "1",
        from: "FROM Staff_BasicData b JOIN Staff_GameData g ON g.StaffID = b.StaffID AND g.StaffType = 0 \
               LEFT JOIN Staff_Driver_RaceRecordBeforeGameStart rb ON rb.StaffID = b.StaffID AND rb.Formula = 1 \
               LEFT JOIN Staff_Driver_RaceRecordSinceGameStart rs ON rs.StaffID = b.StaffID AND rs.Formula = 1 \
               WHERE rb.StaffID IS NOT NULL OR rs.StaffID IS NOT NULL \
               ORDER BY coalesce(rb.TotalChampionshipWins, 0) + coalesce(rs.TotalChampionshipWins, 0) DESC, \
                 coalesce(rb.TotalWins, 0) + coalesce(rs.TotalWins, 0) DESC, \
                 coalesce(rb.TotalPodiums, 0) + coalesce(rs.TotalPodiums, 0) DESC, b.StaffID"
            .into(),
        fields: Builder::new()
            .show("titles", "Championships", Kind::Int, &record("TotalChampionshipWins"))
            .show("starts", "Starts", Kind::Int, &record("TotalStarts"))
            .show("wins", "Wins", Kind::Int, &record("TotalWins"))
            .show("podiums", "Podiums", Kind::Int, &record("TotalPodiums"))
            .show("poles", "Poles", Kind::Int, &record("TotalPoles"))
            .show("points", "Points", Kind::Int, &record("TotalPointsScored"))
            .show("fastest", "Fastest laps", Kind::Int, &record("TotalFastestLaps"))
            .show("sprints", "Sprint wins", Kind::Int, &record("TotalSprintWins"))
            .show(
                "first",
                "First race",
                Kind::Int,
                "coalesce(rb.FirstRace, rs.FirstRace)",
            )
            .show(
                "best",
                "Best championship",
                Kind::Int,
                "nullif(min(coalesce(rb.BestChampionPlace, 99), coalesce(rs.BestChampionPlace, 99)), 99)",
            )
            .fields,
        ..Spec::default()
    })
}
