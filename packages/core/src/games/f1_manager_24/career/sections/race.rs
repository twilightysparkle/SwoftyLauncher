//! Sessions, weekends, results and rules: the Weather director over the season's weekends, and the work after a
//! write to a classification (the championships and the records follow it).

use super::calendar::{WEATHER, WEEKENDS};
use super::{After, Builder, Domain, Kind, Section, Spec};
use crate::Result;
use crate::games::f1_manager_24::career::db::Db;
use crate::games::f1_manager_24::career::history;

pub(super) const DOMAIN: Domain = Domain {
    sections: &[Section::of("weather", "Weather director", "SEASON", weather)],
    after: &[
        After {
            tables: history::RESULT_TABLES,
            run: history::follow_results,
        },
        After {
            tables: history::STANDING_TABLES,
            run: history::follow_standings,
        },
    ],
};

/// Every weekend of the current season with the sky and temperature of its three days, which the game reads when
/// the weekend starts. A weekend under way or run keeps its weather.
fn weather(_: &Db, _: &str) -> Result<Spec> {
    let mut b = Builder::new()
        .show("date", "Race day", Kind::Day, "r.Day")
        .show("weekend", "Weekend", Kind::Choice, "r.WeekendType")
        .choose(WEEKENDS)
        .show(
            "rain_chance",
            "Chance of rain",
            Kind::Percent,
            "(SELECT (t.RainMin + t.RainMax) / 2.0 FROM Races_Templates t WHERE t.TrackID = r.TrackID)",
        )
        .proven();
    for (day, label) in [
        ("Practice", "Practice"),
        ("Qualifying", "Qualifying"),
        ("Race", "Race"),
    ] {
        let key = day[..1].to_ascii_lowercase();
        b = b
            .edit(
                &format!("sky_{key}"),
                label,
                Kind::Choice,
                "r",
                "Races",
                state_column(day),
            )
            .choose(WEATHER)
            .edit(
                &format!("temp_{key}"),
                &format!("{label} °C"),
                Kind::Real,
                "r",
                "Races",
                temperature_column(day),
            );
    }
    Ok(Spec {
        row_id: "r.RaceID",
        row_label:
            "'Round ' || (SELECT count(*) FROM Races r2 WHERE r2.SeasonID = r.SeasonID AND r2.Day <= r.Day) \
                    || char(31) || char(30) \
                    || coalesce((SELECT n.Name FROM temp.track_names n WHERE n.TrackID = rt.TrackID), rt.Name)"
                .into(),
        locked: "r.State <> 0",
        from: "FROM Races r JOIN Races_Tracks rt ON rt.TrackID = r.TrackID \
               WHERE r.SeasonID = (SELECT CurrentSeason FROM Player_State) ORDER BY r.Day"
            .into(),
        fields: b.fields,
        ..Spec::default()
    })
}

fn state_column(day: &str) -> &'static str {
    match day {
        "Practice" => "WeatherStatePractice",
        "Qualifying" => "WeatherStateQualifying",
        _ => "WeatherStateRace",
    }
}

fn temperature_column(day: &str) -> &'static str {
    match day {
        "Practice" => "TemperaturePractice",
        "Qualifying" => "TemperatureQualifying",
        _ => "TemperatureRace",
    }
}
