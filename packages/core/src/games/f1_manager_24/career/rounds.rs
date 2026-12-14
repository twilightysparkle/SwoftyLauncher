//! Rounds added to a career's season. A round is a `Races` row: adding one never changes another, so every stock round
//! keeps its id, its day and its results. A new round takes the next `RaceID` (the game's own tables key results,
//! sponsor bonuses and the weekend save by that id, so nothing is renumbered), whatever its day; the game reads a
//! season's order from `Day`. See `notes/rounds.md`.
//!
//! Also here: the migration of rounds that a track addon of the old kind (one that took a stock track's slot, Sochi 16
//! or Paul Ricard 8, which the stock game never races) left in a career.

use rusqlite::{Connection, OptionalExtension, params};

use super::calendar::{MIN_GAP, template_of, weather};
use super::db::sql;
use super::names;
use crate::{Error, Result};

pub type RaceId = i64;

/// The most rounds a season takes. Set from the in-game proof (notes/rounds.md): past it the calendar screens or the
/// season's end did not hold.
pub const MAX_ROUNDS: i64 = 40;

/// The days a weekend needs before the first of its sessions: a round can't be added closer to today than this.
pub const LEAD_DAYS: i64 = 7;

/// The days a round must sit before the season's end deadline.
pub const END_DAYS: i64 = 7;

/// The last day of the season when it has no end deadline of its own.
fn season_end(conn: &Connection, season: i64) -> Result<i64> {
    let deadline: Option<i64> = conn
        .query_row(
            "SELECT Day FROM Seasons_Deadlines WHERE SeasonID = ?1 AND DeadlineType = 2",
            [season],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    deadline
        .or_else(|| names::day(&format!("{season:04}-12-31")))
        .ok_or_else(|| Error::Other(format!("{season} has no end")))
}

struct Now {
    season: i64,
    today: i64,
}

fn now(conn: &Connection) -> Result<Now> {
    conn.query_row("SELECT CurrentSeason, Day FROM Player_State", [], |r| {
        Ok(Now {
            season: r.get(0)?,
            today: r.get(1)?,
        })
    })
    .map_err(sql)
}

/// Saturday or Sunday: the days a race is run on (a game day number counts from a Saturday-before-Sunday serial where
/// a multiple of seven is a Sunday).
fn weekend_day(day: i64) -> bool {
    matches!(day.rem_euclid(7), 0 | 6)
}

/// What keeps a round of the current season off `day`, or nothing.
pub fn clash(conn: &Connection, day: i64) -> Result<Option<String>> {
    let Now { season, today } = now(conn)?;
    let date = names::date(day);
    if date[..4].parse::<i64>().ok() != Some(season) {
        return Ok(Some(format!("{date} is not in {season}")));
    }
    if !weekend_day(day) {
        return Ok(Some(format!("{date} is not a Saturday or a Sunday")));
    }
    if day < today + LEAD_DAYS {
        return Ok(Some(format!(
            "{date} is less than {LEAD_DAYS} days away: a weekend needs the time before it"
        )));
    }
    let end = season_end(conn, season)?;
    if day > end - END_DAYS {
        return Ok(Some(format!(
            "{date} is too near the end of {season} ({})",
            names::date(end)
        )));
    }
    let near: Option<i64> = conn
        .query_row(
            "SELECT Day FROM Races WHERE SeasonID = ?1 AND abs(Day - ?2) < ?3 ORDER BY abs(Day - ?2) LIMIT 1",
            params![season, day, MIN_GAP],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    Ok(near.map(|n| {
        format!(
            "{date} is less than {MIN_GAP} days from the round on {}",
            names::date(n)
        )
    }))
}

/// The days of the current season a round can go on, from today to its end.
pub fn free_days(conn: &Connection) -> Result<Vec<i64>> {
    let Now { season, today } = now(conn)?;
    let end = season_end(conn, season)?;
    let mut out = Vec::new();
    for day in today + LEAD_DAYS..=end {
        if clash(conn, day)?.is_none() {
            out.push(day);
        }
    }
    Ok(out)
}

/// The rounds of the current season.
pub fn count(conn: &Connection) -> Result<i64> {
    conn.query_row(
        "SELECT count(*) FROM Races WHERE SeasonID = (SELECT CurrentSeason FROM Player_State)",
        [],
        |r| r.get(0),
    )
    .map_err(sql)
}

/// Puts a round at `track` on `day` of the current season, with the weather of the game's template for the track,
/// and gives its `RaceID`. The track needs a `Races_Tracks` row and a `Races_Templates` row (a custom track's slot
/// has both once [`crate::games::f1_manager_24::tracks::prepare_save`] has run), and may already be on the calendar.
pub fn add_round(conn: &Connection, track: i64, day: i64) -> Result<RaceId> {
    let Now { season, .. } = now(conn)?;
    let name: String = conn
        .query_row("SELECT Name FROM Races_Tracks WHERE TrackID = ?1", [track], |r| {
            r.get(0)
        })
        .optional()
        .map_err(sql)?
        .ok_or_else(|| Error::Other(format!("there is no track {track}")))?;
    let name = names::spaced(&names::pretty(&name));
    let rounds = count(conn)?;
    if rounds >= MAX_ROUNDS {
        return Err(Error::Other(format!(
            "the {season} calendar has {rounds} rounds, the most it takes: take one off first"
        )));
    }
    if let Some(why) = clash(conn, day)? {
        return Err(Error::Other(why));
    }
    let template = template_of(conn, track)?
        .ok_or_else(|| Error::Other(format!("the game has no race weekend for {name}")))?;
    let mut columns = vec![
        "SeasonID".to_owned(),
        "Day".to_owned(),
        "TrackID".to_owned(),
        "State".to_owned(),
        "WeekendType".to_owned(),
    ];
    let mut values = vec![
        rusqlite::types::Value::Integer(season),
        rusqlite::types::Value::Integer(day),
        rusqlite::types::Value::Integer(track),
        rusqlite::types::Value::Integer(0),
        rusqlite::types::Value::Integer(template.weekend()),
    ];
    for (column, cell) in weather(&template) {
        columns.push(column);
        values.push(cell.sql());
    }
    let marks: Vec<String> = (1..=values.len()).map(|i| format!("?{i}")).collect();
    conn.execute(
        &format!(
            "INSERT INTO Races ({}) VALUES ({})",
            columns.join(", "),
            marks.join(", ")
        ),
        rusqlite::params_from_iter(values),
    )
    .map_err(sql)?;
    Ok(conn.last_insert_rowid())
}

/// The tables with a row for the race `race`, by name: the results, the sponsor bonuses, the weekend save.
fn rows_for(conn: &Connection, race: RaceId) -> Result<Vec<String>> {
    let links: Vec<(String, String)> = conn
        .prepare(
            "SELECT m.name, f.\"from\" FROM sqlite_master m, pragma_foreign_key_list(m.name) f \
             WHERE m.type = 'table' AND f.\"table\" = 'Races' COLLATE NOCASE AND m.name <> 'Races'",
        )
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    let mut out = Vec::new();
    for (table, column) in links {
        let used: bool = conn
            .query_row(
                &format!(
                    "SELECT EXISTS (SELECT 1 FROM \"{table}\" WHERE \"{column}\" = ?1)",
                    table = table.replace('"', "\"\""),
                    column = column.replace('"', "\"\"")
                ),
                [race],
                |r| r.get(0),
            )
            .map_err(sql)?;
        if used {
            out.push(table);
        }
    }
    Ok(out)
}

/// Why the round `race` can't come off the current season, or nothing: it has started or been run, is in another
/// season, is the season's only round, or has a row in a table that keeps rows for a race.
pub fn removable(conn: &Connection, race: RaceId) -> Result<()> {
    let Now { season, .. } = now(conn)?;
    let (in_season, state): (i64, i64) = conn
        .query_row(
            "SELECT SeasonID, State FROM Races WHERE RaceID = ?1",
            [race],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql)?
        .ok_or_else(|| Error::Other(format!("there is no round {race}")))?;
    if in_season != season {
        return Err(Error::Other(format!(
            "round {race} is in {in_season}: only the {season} calendar changes"
        )));
    }
    if state != 0 {
        return Err(Error::Other(format!("round {race} has started or been run")));
    }
    if let Some(table) = rows_for(conn, race)?.first() {
        return Err(Error::Other(format!("{table} already has rows for round {race}")));
    }
    if count(conn)? <= 1 {
        return Err(Error::Other(format!("the {season} calendar needs a round")));
    }
    Ok(())
}

/// Takes the round `race` off the current season when [`removable`]. The other rounds keep their ids.
pub fn remove_added_round(conn: &Connection, race: RaceId) -> Result<()> {
    removable(conn, race)?;
    conn.execute("DELETE FROM Races WHERE RaceID = ?1", [race])
        .map_err(sql)?;
    Ok(())
}

/// The first id past the game's own tracks that stock careers race: ids up to it have the game's own templates, which
/// are never changed.
const STOCK_TRACKS: i64 = 26;

/// The weeks of the year (as `Races_Templates.WeekOfYear` counts them) that no enabled template takes.
pub fn free_weeks(conn: &Connection) -> Result<Vec<i64>> {
    let taken: Vec<i64> = conn
        .prepare("SELECT WeekOfYear FROM Races_Templates WHERE Disabled = 0")
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(sql)?;
    Ok((1..=52).filter(|w| !taken.contains(w)).collect())
}

/// Why `track` can't be added to every season, or its template row: `(enabled, week)`.
fn template_state(conn: &Connection, track: i64) -> Result<(bool, i64)> {
    if track <= STOCK_TRACKS {
        return Err(Error::Other(format!(
            "track {track} is one of the game's own: its template stays as the game has it"
        )));
    }
    conn.query_row(
        "SELECT Disabled = 0, WeekOfYear FROM Races_Templates WHERE TrackID = ?1",
        [track],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(sql)?
    .ok_or_else(|| {
        Error::Other(format!(
            "track {track} has no template row: ready the career for it first (tracks::prepare_save)"
        ))
    })
}

/// Makes a season of the career race `track` in `week` from the next one on: its template row (one a track addon's
/// slot has, made when the career was readied for it, off) goes on with that week. The game's own template rows are
/// never changed, and the other seasons already on the calendar are not either; use [`add_round`] for this one.
pub fn add_to_every_season(conn: &Connection, track: i64, week: i64) -> Result<()> {
    let (enabled, _) = template_state(conn, track)?;
    if enabled {
        return Err(Error::Other(format!("track {track} already races every season")));
    }
    if !(1..=52).contains(&week) {
        return Err(Error::Other(format!(
            "week {week} is not a week of the year (1 to 52)"
        )));
    }
    if !free_weeks(conn)?.contains(&week) {
        return Err(Error::Other(format!(
            "another track already races in week {week}"
        )));
    }
    conn.execute(
        "UPDATE Races_Templates SET Disabled = 0, WeekOfYear = ?2 WHERE TrackID = ?1",
        params![track, week],
    )
    .map_err(sql)?;
    Ok(())
}

/// Stops `track` coming back every season: its template goes off again. Rounds already on a calendar stay.
pub fn remove_from_every_season(conn: &Connection, track: i64) -> Result<()> {
    let (enabled, _) = template_state(conn, track)?;
    if !enabled {
        return Err(Error::Other(format!("track {track} doesn't race every season")));
    }
    conn.execute(
        "UPDATE Races_Templates SET Disabled = 1 WHERE TrackID = ?1",
        [track],
    )
    .map_err(sql)?;
    Ok(())
}

/// A stock track's slot that the game never races, and the track addons of the old kind that took it over.
const FREE_SLOTS: [i64; 2] = [16, 8];

/// Where a track addon that used to take a free stock slot has its own id now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotMove {
    pub from: i64,
    pub to: i64,
    pub addon: &'static str,
    pub name: &'static str,
}

/// The track addons that lived in a free slot (`notes/handoff/track-ids.md`), and the id each has now.
pub const KNOWN_MOVES: [SlotMove; 3] = [
    SlotMove {
        from: 16,
        to: 43,
        addon: "twilight.f1m-bahrain-reverse",
        name: "Bahrain Reverse",
    },
    SlotMove {
        from: 8,
        to: 44,
        addon: "twilight.f1m-saudi-reverse",
        name: "Saudi Arabia Reverse",
    },
    SlotMove {
        from: 8,
        to: 36,
        addon: "pajko.f1m-jerez",
        name: "Jerez",
    },
];

/// The first season the career itself ran (`Player_Record.StartSeason`), or the current one when the save has none:
/// the game's own calendars and history before it never race a free slot's track as an addon's, so only rounds from it
/// on came from an addon.
fn start_season(conn: &Connection) -> i64 {
    conn.query_row("SELECT StartSeason FROM Player_Record LIMIT 1", [], |r| {
        r.get::<_, Option<i64>>(0)
    })
    .ok()
    .flatten()
    .or_else(|| {
        conn.query_row("SELECT CurrentSeason FROM Player_State", [], |r| r.get(0))
            .ok()
    })
    .unwrap_or(i64::MAX)
}

/// The tables whose `*TrackID` columns hold what the career itself did (its records and histories), which follow a
/// round when it moves. The records the game ships (`*BeforeGameStart`), the per-track data of the stock tracks
/// (strategies, team performance, templates, feeder lengths, recommended stats, pre-season testing) and the track
/// rows stay with the stock id: the new id has its own, made by `tracks::prepare_save`.
const KEPT: [&str; 8] = [
    "Races",
    "Races_Tracks",
    "Races_Templates",
    "Races_Strategies",
    "Races_TeamPerformance",
    "Races_FeederSeries_RaceLength",
    "Parts_RecommendedTrackStats",
    "Seasons_PreSeasonTesting",
];

/// A round at a free slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotRound {
    pub race: RaceId,
    pub season: i64,
    pub day: i64,
    pub slot: i64,
    pub state: i64,
}

/// The rounds at a free slot that an addon put there: the ones not run yet, and any finished in the career's own
/// seasons (with their results). The stock history before the career (Sochi 2021) stays.
pub fn stock_slot_rounds(conn: &Connection) -> Result<Vec<SlotRound>> {
    conn.prepare(
        "SELECT RaceID, SeasonID, Day, TrackID, State FROM Races WHERE TrackID IN (16, 8) \
         AND (SeasonID >= ?1 OR (State <> 2 AND SeasonID >= (SELECT CurrentSeason FROM Player_State))) \
         ORDER BY SeasonID, Day",
    )
    .and_then(|mut s| {
        s.query_map([start_season(conn)], |r| {
            Ok(SlotRound {
                race: r.get(0)?,
                season: r.get(1)?,
                day: r.get(2)?,
                slot: r.get(3)?,
                state: r.get(4)?,
            })
        })?
        .collect()
    })
    .map_err(sql)
}

/// A free slot with rounds in it that more than one addon had: the player says which track they were.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub slot: i64,
    pub races: Vec<RaceId>,
    pub options: Vec<SlotMove>,
}

/// What [`plan_migration`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Migration {
    /// Each slot to rewrite and the id it takes: every round and record that names the slot follows it.
    pub slots: Vec<(i64, i64)>,
    /// The rounds that move with them.
    pub races: Vec<RaceId>,
    pub questions: Vec<Question>,
    /// Rounds whose weekend has started: their slot moves after it.
    pub waiting: Vec<RaceId>,
}

/// What to do with the free slots a career used: a slot that one addon had moves to that addon's id, a slot that
/// several had (`answers` pairs a slot with the id the player picked, one answer for the whole career) is a question
/// until answered. A slot with a started weekend waits.
pub fn plan_migration(conn: &Connection, answers: &[(i64, i64)]) -> Result<Migration> {
    let mut out = Migration::default();
    let rounds = stock_slot_rounds(conn)?;
    for slot in FREE_SLOTS {
        let here: Vec<&SlotRound> = rounds.iter().filter(|r| r.slot == slot).collect();
        if here.is_empty() {
            continue;
        }
        let started: Vec<RaceId> = here.iter().filter(|r| r.state == 1).map(|r| r.race).collect();
        if !started.is_empty() {
            out.waiting.extend(started);
            continue;
        }
        let options: Vec<SlotMove> = KNOWN_MOVES.iter().copied().filter(|m| m.from == slot).collect();
        let to = match options.as_slice() {
            [only] => Some(only.to),
            _ => answers
                .iter()
                .find(|(s, to)| *s == slot && options.iter().any(|o| o.to == *to))
                .map(|a| a.1),
        };
        let races: Vec<RaceId> = here.iter().map(|r| r.race).collect();
        match to {
            Some(to) => {
                out.slots.push((slot, to));
                out.races.extend(races);
            }
            None => out.questions.push(Question { slot, races, options }),
        }
    }
    Ok(out)
}

/// The columns of the career's own records and histories that hold a track id.
fn track_columns(conn: &Connection) -> Result<Vec<(String, String)>> {
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(sql)?;
    let mut out = Vec::new();
    for table in tables {
        if KEPT.contains(&table.as_str()) || table.ends_with("BeforeGameStart") {
            continue;
        }
        let columns: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info(?1)")
            .and_then(|mut s| s.query_map([&table], |r| r.get(0))?.collect())
            .map_err(sql)?;
        out.extend(
            columns
                .into_iter()
                .filter(|c| c.ends_with("TrackID"))
                .map(|c| (table.clone(), c)),
        );
    }
    Ok(out)
}

/// Rewrites every round and record that names a slot of `slots` to the slot's new id. The caller readies the new
/// tracks' rows first. Gives how many rounds moved.
pub fn apply_moves(conn: &Connection, slots: &[(i64, i64)]) -> Result<usize> {
    let columns = track_columns(conn)?;
    let mut rounds = 0;
    for (from, to) in slots {
        rounds += conn
            .execute(
                "UPDATE Races SET TrackID = ?1 WHERE TrackID = ?2 AND State <> 1 \
                 AND (SeasonID >= ?3 OR (State <> 2 AND SeasonID >= (SELECT CurrentSeason FROM Player_State)))",
                params![to, from, start_season(conn)],
            )
            .map_err(sql)?;
        for (table, column) in &columns {
            conn.execute(
                &format!(
                    "UPDATE OR IGNORE \"{t}\" SET \"{c}\" = ?1 WHERE \"{c}\" = ?2",
                    t = table.replace('"', "\"\""),
                    c = column.replace('"', "\"\"")
                ),
                params![to, from],
            )
            .map_err(sql)?;
        }
    }
    Ok(rounds)
}

/// How many rounds [`plan_migration`] would move or ask about, for the Library.
pub fn pending(conn: &Connection) -> Result<usize> {
    Ok(stock_slot_rounds(conn)?.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = "
        CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER);
        CREATE TABLE Seasons_Deadlines (SeasonID INTEGER, DeadlineType INTEGER, Day INTEGER);
        CREATE TABLE Races_Tracks (TrackID INTEGER PRIMARY KEY, Name TEXT);
        CREATE TABLE Races_Templates (TrackID INTEGER PRIMARY KEY, RainMin REAL, RainMax REAL, TemperatureMin REAL,
          TemperatureMax REAL, WeekOfYear INTEGER, WeekendType INTEGER, StartingWeekDay INTEGER);
        CREATE TABLE Races (RaceID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, SeasonID INTEGER NOT NULL,
          Day INTEGER NOT NULL, TrackID INTEGER NOT NULL, State INTEGER NOT NULL, RainPractice REAL NOT NULL,
          TemperaturePractice REAL NOT NULL, WeatherStatePractice INTEGER NOT NULL, RainQualifying REAL NOT NULL,
          TemperatureQualifying REAL NOT NULL, WeatherStateQualifying INTEGER NOT NULL, RainRace REAL NOT NULL,
          TemperatureRace REAL NOT NULL, WeatherStateRace INTEGER NOT NULL, WeekendType INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE Races_Results (Season INTEGER, RaceID INTEGER REFERENCES Races (RaceID), FinishingPos INTEGER);
        CREATE TABLE Sponsorship_RaceBonuses (DriverID INTEGER, RaceID INTEGER REFERENCES Races (RaceID));
        INSERT INTO Races_Tracks VALUES (2, 'Bahrain'), (14, 'Monza'), (16, 'Sochi'), (8, 'PaulRicard'),
          (43, 'Swofty43'), (44, 'Swofty44'), (36, 'Swofty36');
        INSERT INTO Races_Templates VALUES (2, 0, 0, 20, 30, 8, 0, 3), (14, 0.5, 0.5, 15, 25, 36, 1, 4),
          (43, 0, 0, 20, 30, 8, 0, 3);
    ";

    /// 2025, day 45717 (Sunday 2 March) is race 1; races every second Sunday after it.
    fn sample() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c.execute("INSERT INTO Player_State VALUES (45700, 2025)", [])
            .unwrap();
        for (i, track) in [2, 14, 2, 14].iter().enumerate() {
            let day = 45717 + 14 * i as i64;
            let state = i64::from(i < 1) * 2;
            c.execute(
                "INSERT INTO Races (SeasonID, Day, TrackID, State, RainPractice, TemperaturePractice, \
                 WeatherStatePractice, RainQualifying, TemperatureQualifying, WeatherStateQualifying, RainRace, \
                 TemperatureRace, WeatherStateRace) VALUES (2025, ?1, ?2, ?3, 0, 20, 1, 0, 20, 1, 0, 20, 1)",
                params![day, track, state],
            )
            .unwrap();
        }
        c.execute("INSERT INTO Races_Results VALUES (2025, 1, 1)", [])
            .unwrap();
        c
    }

    fn at(c: &Connection, day: i64) -> Option<(i64, i64)> {
        c.query_row("SELECT RaceID, TrackID FROM Races WHERE Day = ?1", [day], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()
        .unwrap()
    }

    #[test]
    fn a_round_goes_on_a_free_sunday_with_the_next_id_and_leaves_the_others_alone() {
        let c = sample();
        let before: Vec<(i64, i64, i64)> = c
            .prepare("SELECT RaceID, Day, TrackID FROM Races ORDER BY RaceID")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        let day = 45717 + 7;
        let id = add_round(&c, 14, day).unwrap();
        assert_eq!(id, 5);
        assert_eq!(at(&c, day), Some((5, 14)));
        let weekend: i64 = c
            .query_row("SELECT WeekendType FROM Races WHERE RaceID = 5", [], |r| r.get(0))
            .unwrap();
        assert_eq!(weekend, 1);
        let sky: i64 = c
            .query_row("SELECT WeatherStateRace FROM Races WHERE RaceID = 5", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(sky, 8);
        let after: Vec<(i64, i64, i64)> = c
            .prepare("SELECT RaceID, Day, TrackID FROM Races WHERE RaceID < 5 ORDER BY RaceID")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn a_stock_track_can_be_a_round_twice() {
        let c = sample();
        let id = add_round(&c, 14, 45717 + 7).unwrap();
        let again = add_round(&c, 14, 45717 + 63).unwrap();
        assert_eq!((id, again), (5, 6));
    }

    #[test]
    fn a_day_that_clashes_is_refused_with_the_reason() {
        let c = sample();
        let why = |day| add_round(&c, 14, day).unwrap_err().to_string();
        assert!(why(45717 + 14).contains("less than 6 days from the round on"));
        assert!(why(45730).contains("less than 6 days"));
        assert!(why(45717 + 8).contains("not a Saturday or a Sunday"));
        assert!(why(45696).contains("less than 7 days away"));
        assert!(why(46023).contains("not in 2025"));
        assert!(why(46018).contains("too near the end"));
        assert_eq!(count(&c).unwrap(), 4);
    }

    #[test]
    fn a_track_needs_a_template_and_a_row() {
        let c = sample();
        assert!(
            add_round(&c, 99, 45717 + 7)
                .unwrap_err()
                .to_string()
                .contains("no track 99")
        );
        assert!(
            add_round(&c, 16, 45717 + 7)
                .unwrap_err()
                .to_string()
                .contains("no race weekend")
        );
    }

    #[test]
    fn a_season_takes_no_more_than_the_most() {
        let c = sample();
        let mut day = 45717 + 7;
        let mut made = 4;
        while made < MAX_ROUNDS {
            if clash(&c, day).unwrap().is_none() {
                add_round(&c, 2, day).unwrap();
                made += 1;
            }
            day += 7;
        }
        assert!(
            add_round(&c, 2, 45717 + 7)
                .unwrap_err()
                .to_string()
                .contains("the most")
        );
    }

    #[test]
    fn free_days_are_the_weekend_days_that_clear_every_round() {
        let c = sample();
        let days = free_days(&c).unwrap();
        assert!(days.contains(&(45717 + 7)));
        assert!(!days.contains(&(45717 + 14)));
        assert!(days.iter().all(|d| weekend_day(*d)));
        assert!(days.iter().all(|d| clash(&c, *d).unwrap().is_none()));
    }

    #[test]
    fn a_round_that_hasnt_run_comes_off_and_one_with_rows_doesnt() {
        let c = sample();
        let id = add_round(&c, 14, 45717 + 7).unwrap();
        c.execute("INSERT INTO Sponsorship_RaceBonuses VALUES (1, ?1)", [id])
            .unwrap();
        assert!(
            remove_added_round(&c, id)
                .unwrap_err()
                .to_string()
                .contains("Sponsorship_RaceBonuses")
        );
        c.execute("DELETE FROM Sponsorship_RaceBonuses", []).unwrap();
        remove_added_round(&c, id).unwrap();
        assert_eq!(count(&c).unwrap(), 4);
        assert!(
            remove_added_round(&c, 1)
                .unwrap_err()
                .to_string()
                .contains("started or been run")
        );
        let next = add_round(&c, 14, 45717 + 7).unwrap();
        assert_eq!(next, 6, "the id of a removed round is never given again");
    }

    fn with_slot_rounds(c: &Connection) {
        c.execute_batch(
            "CREATE TABLE Player_Record (StartSeason INTEGER, FirstWinTrackID INTEGER, BestFinishTrackID INTEGER);
             CREATE TABLE Staff_Driver_RaceRecordSinceGameStart (StaffID INTEGER, LastRaceTrackID INTEGER);
             CREATE TABLE Staff_Driver_RaceRecordBeforeGameStart (StaffID INTEGER, LastRaceTrackID INTEGER);
             INSERT INTO Player_Record VALUES (2024, 16, 8);
             INSERT INTO Staff_Driver_RaceRecordSinceGameStart VALUES (1, 16), (2, 2);
             INSERT INTO Staff_Driver_RaceRecordBeforeGameStart VALUES (1, 16);",
        )
        .unwrap();
        for (day, track, state, season) in [
            (45717 + 70, 16, 0, 2025),
            (45717 + 84, 8, 0, 2025),
            (45717 + 98, 8, 1, 2025),
            (45000, 16, 2, 2024),
            (44000, 16, 2, 2021),
        ] {
            c.execute(
                "INSERT INTO Races (SeasonID, Day, TrackID, State, RainPractice, TemperaturePractice, \
                 WeatherStatePractice, RainQualifying, TemperatureQualifying, WeatherStateQualifying, RainRace, \
                 TemperatureRace, WeatherStateRace) VALUES (?4, ?1, ?2, ?3, 0, 20, 1, 0, 20, 1, 0, 20, 1)",
                params![day, track, state, season],
            )
            .unwrap();
        }
    }

    fn track_of(c: &Connection, race: i64) -> i64 {
        c.query_row("SELECT TrackID FROM Races WHERE RaceID = ?1", [race], |r| {
            r.get(0)
        })
        .unwrap()
    }

    #[test]
    fn a_free_slot_with_one_addon_moves_and_one_with_two_is_a_question() {
        let c = sample();
        with_slot_rounds(&c);
        let plan = plan_migration(&c, &[]).unwrap();
        assert_eq!(plan.slots, vec![(16, 43)]);
        assert_eq!(plan.races, vec![8, 5]);
        assert_eq!(plan.waiting, vec![7]);
        assert!(plan.questions.is_empty());
        c.execute("UPDATE Races SET State = 0 WHERE RaceID = 7", [])
            .unwrap();
        let plan = plan_migration(&c, &[]).unwrap();
        assert_eq!(plan.questions.len(), 1);
        assert_eq!(plan.questions[0].slot, 8);
        assert_eq!(plan.questions[0].races, vec![6, 7]);
        assert_eq!(
            plan.questions[0].options.iter().map(|o| o.to).collect::<Vec<_>>(),
            vec![44, 36]
        );
    }

    #[test]
    fn a_finished_round_and_the_careers_records_follow_the_slot() {
        let c = sample();
        with_slot_rounds(&c);
        c.execute("UPDATE Races SET State = 0 WHERE RaceID = 7", [])
            .unwrap();
        let plan = plan_migration(&c, &[(8, 36), (8, 43)]).unwrap();
        assert_eq!(plan.slots, vec![(16, 43), (8, 36)]);
        assert!(plan.questions.is_empty());
        assert_eq!(apply_moves(&c, &plan.slots).unwrap(), 4);
        assert_eq!([5, 6, 7, 8].map(|r| track_of(&c, r)), [43, 36, 36, 43]);
        assert_eq!(track_of(&c, 9), 16, "Sochi 2021 is the game's own history");
        let (a, b): (i64, i64) = c
            .query_row(
                "SELECT FirstWinTrackID, BestFinishTrackID FROM Player_Record",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((a, b), (43, 36));
        let since: Vec<i64> = c
            .prepare("SELECT LastRaceTrackID FROM Staff_Driver_RaceRecordSinceGameStart ORDER BY StaffID")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        assert_eq!(since, vec![43, 2]);
        let before: i64 = c
            .query_row(
                "SELECT LastRaceTrackID FROM Staff_Driver_RaceRecordBeforeGameStart",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(before, 16);
        assert_eq!(plan_migration(&c, &[]).unwrap(), Migration::default());
    }

    #[test]
    fn a_started_weekend_holds_its_slot_back() {
        let c = sample();
        with_slot_rounds(&c);
        let plan = plan_migration(&c, &[(8, 44)]).unwrap();
        assert_eq!(plan.slots, vec![(16, 43)]);
        assert_eq!(plan.waiting, vec![7]);
        assert!(plan.questions.is_empty());
    }

    #[test]
    fn a_custom_tracks_template_goes_on_for_a_free_week_and_off_again() {
        let c = sample();
        c.execute_batch(
            "ALTER TABLE Races_Templates ADD COLUMN Disabled INTEGER NOT NULL DEFAULT 0;
            UPDATE Races_Templates SET Disabled = 1 WHERE TrackID = 43;",
        )
        .unwrap();
        assert!(free_weeks(&c).unwrap().contains(&20));
        assert!(
            add_to_every_season(&c, 2, 20)
                .unwrap_err()
                .to_string()
                .contains("game's own")
        );
        assert!(
            add_to_every_season(&c, 44, 20)
                .unwrap_err()
                .to_string()
                .contains("no template row")
        );
        assert!(add_to_every_season(&c, 43, 53).is_err());
        assert!(
            add_to_every_season(&c, 43, 8)
                .unwrap_err()
                .to_string()
                .contains("week 8")
        );
        add_to_every_season(&c, 43, 20).unwrap();
        let (off, week): (i64, i64) = c
            .query_row(
                "SELECT Disabled, WeekOfYear FROM Races_Templates WHERE TrackID = 43",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((off, week), (0, 20));
        assert!(!free_weeks(&c).unwrap().contains(&20));
        assert!(
            add_to_every_season(&c, 43, 21)
                .unwrap_err()
                .to_string()
                .contains("already")
        );
        remove_from_every_season(&c, 43).unwrap();
        assert!(remove_from_every_season(&c, 43).is_err());
        let stock: i64 = c
            .query_row(
                "SELECT WeekOfYear FROM Races_Templates WHERE TrackID = 2",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stock, 8);
    }
}
