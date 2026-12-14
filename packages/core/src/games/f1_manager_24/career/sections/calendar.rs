//! The current season's calendar: dates, tracks and formats until its first race, and the weather of every race
//! not run yet. Race ids follow the days, as the game numbers a calendar.

use super::{Adds, After, Builder, Choices, Domain, Kind, Label, New, Removes, Section, Spec};
use crate::games::f1_manager_24::career::calendar;
use crate::games::f1_manager_24::career::db::Db;
use crate::games::f1_manager_24::career::edit::Writer;
use crate::{Error, Result};

pub(super) const DOMAIN: Domain = Domain {
    sections: &[Section::of("calendar", "Calendar", "SEASON", races)],
    after: &[After {
        tables: &["Races"],
        run: keep_order,
    }],
};

/// The tracks a race can be on: the ones the game has a race weekend for, and any a race of the season is at
/// already. A slot only a past season raced, such as Sochi, has no track to race.
const TRACKS: Choices = Choices::of(
    "SELECT t.TrackID, coalesce(n.Name, t.Name) FROM Races_Tracks t \
     LEFT JOIN temp.track_names n ON n.TrackID = t.TrackID \
     WHERE EXISTS (SELECT 1 FROM Races_Templates rt WHERE rt.TrackID = t.TrackID) \
     OR EXISTS (SELECT 1 FROM Races r WHERE r.TrackID = t.TrackID \
       AND r.SeasonID = (SELECT CurrentSeason FROM Player_State)) ORDER BY 2",
    Label::Spaced,
);
pub(super) const WEEKENDS: Choices = Choices::of(
    "SELECT Type, Name FROM Races_Enum_WeekendType ORDER BY Type",
    Label::Spaced,
);
const RACE_STATES: Choices = Choices::of(
    "SELECT State, Name FROM Races_Enum_State ORDER BY State",
    Label::Spaced,
);
/// The weather states the game rolls for a session, as the flags it stores.
pub(super) const WEATHER: Choices = Choices::of(
    "SELECT 1, 'Sunny' UNION ALL SELECT 2, 'Partly cloudy' UNION ALL SELECT 4, 'Cloudy' \
     UNION ALL SELECT 8, 'Light rain' UNION ALL SELECT 16, 'Rain' UNION ALL SELECT 32, 'Heavy rain'",
    Label::Plain,
);
/// Whether the season of the race `r` has started: its order, tracks and formats are fixed from then on.
const SEASON_STARTED: &str =
    "EXISTS (SELECT 1 FROM Races r3 WHERE r3.SeasonID = r.SeasonID AND r3.State <> 0)";

/// Renumbers the current season's races after a race day moved.
fn keep_order(w: &mut Writer) -> Result<()> {
    let moved = w
        .changes()
        .iter()
        .any(|c| c.edit.table.eq_ignore_ascii_case("Races") && c.edit.column.eq_ignore_ascii_case("Day"));
    match moved {
        true => calendar::keep_order(w.db()),
        false => Ok(()),
    }
}

/// A race on the first track that can go on the calendar, on the free weekend nearest its usual one; its track and
/// day change in its row after.
fn new_race(w: &mut Writer, new: &New) -> Result<i64> {
    if new.from.is_some() {
        return Err(Error::Other(
            "a race can't be copied: a track is on the calendar once".into(),
        ));
    }
    let track = calendar::addable(w.db())?
        .first()
        .map(|(id, _)| *id)
        .ok_or_else(|| {
            Error::Other("every track the game has a race weekend for is on the calendar".into())
        })?;
    calendar::add(w, track, None)
}

fn races(_: &Db, _: &str) -> Result<Spec> {
    Ok(Spec {
        row_id: "r.RaceID",
        row_label: "char(30) || coalesce((SELECT n.Name FROM temp.track_names n WHERE n.TrackID = rt.TrackID), rt.Name)"
            .into(),
        locked: "r.State = 2",
        from: "FROM Races r JOIN Races_Tracks rt ON rt.TrackID = r.TrackID \
               WHERE r.SeasonID = (SELECT CurrentSeason FROM Player_State) ORDER BY r.Day"
            .into(),
        fields: Builder::new()
            .proven()
            .show(
                "round",
                "Round",
                Kind::Int,
                "(SELECT count(*) FROM Races r2 WHERE r2.SeasonID = r.SeasonID AND r2.Day <= r.Day)",
            )
            .edit("date", "Race day", Kind::Day, "r", "Races", "Day")
            .locked_when(SEASON_STARTED)
            .edit("track", "Track", Kind::Choice, "r", "Races", "TrackID")
            .choose(TRACKS)
            .locked_when(SEASON_STARTED)
            .edit("weekend", "Weekend", Kind::Choice, "r", "Races", "WeekendType")
            .choose(WEEKENDS)
            .locked_when(SEASON_STARTED)
            .show("state", "State", Kind::Choice, "r.State")
            .choose(RACE_STATES)
            .edit(
                "weather_p",
                "Practice weather",
                Kind::Choice,
                "r",
                "Races",
                "WeatherStatePractice",
            )
            .choose(WEATHER)
            .edit(
                "temp_p",
                "Practice °C",
                Kind::Real,
                "r",
                "Races",
                "TemperaturePractice",
            )
            .edit(
                "weather_q",
                "Qualifying weather",
                Kind::Choice,
                "r",
                "Races",
                "WeatherStateQualifying",
            )
            .choose(WEATHER)
            .edit(
                "temp_q",
                "Qualifying °C",
                Kind::Real,
                "r",
                "Races",
                "TemperatureQualifying",
            )
            .edit(
                "weather_r",
                "Race weather",
                Kind::Choice,
                "r",
                "Races",
                "WeatherStateRace",
            )
            .choose(WEATHER)
            .edit("temp_r", "Race °C", Kind::Real, "r", "Races", "TemperatureRace")
            .fields,
        adds: Some(Adds::With(new_race)),
        removes: Some(Removes::With(calendar::remove)),
        ..Spec::default()
    })
}
