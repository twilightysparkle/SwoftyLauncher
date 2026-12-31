//! What the Calendar's Swap tracks area offers: the rounds of the current season and the track each is at, the
//! tracks a round can take (stock tracks and the custom tracks of the addons on), the custom tracks the career
//! doesn't race yet with the round each fits best, and the rounds the game has no track for.

use std::path::Path;

use rusqlite::OptionalExtension;

use super::calendar::{self, current_season};
use super::db::{Db, sql};
use super::{art, names};
use crate::Result;
use crate::games::f1_manager_24::build::addons::{Folder, Source};
use crate::games::f1_manager_24::build::{Std, records};
use crate::games::f1_manager_24::tracks::{self, SLOTS, Track};

/// A file of an addon: its bytes and its extension in lower case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub bytes: Vec<u8>,
    pub ext: String,
}

/// A custom track that an addon on puts in one of the game's track slots.
#[derive(Debug, Clone)]
pub struct Custom {
    pub addon: String,
    pub addon_name: String,
    pub version: String,
    pub track: Track,
    /// The TrackID of its slot.
    pub slot: i64,
    /// The TrackID of the stock track it is built from.
    pub base: i64,
    pub flag: Option<File>,
    /// Its banner picture.
    pub photo: Option<File>,
}

/// The custom tracks of the addons on in the data folder `root`, one per slot, in load order.
pub fn customs(root: &Path) -> Vec<Custom> {
    customs_of(&Folder::new(root), &Std::find().schemas)
}

/// The custom tracks of the addons `source` has on, with their records checked against `schemas`.
pub fn customs_of(source: &dyn Source, schemas: &records::Schemas) -> Vec<Custom> {
    let (on, _) = source.on();
    let mut resolved = records::resolve(&on, schemas, &source.picks());
    source.known_tracks().apply(&mut resolved);
    resolved
        .of("track")
        .iter()
        .filter_map(|r| {
            let track: Track = serde_json::from_value(r.data.clone()).ok()?;
            let (slot, base) = track.slots().ok()?;
            if slot.is_new() && !tracks::NEW_SLOTS {
                return None;
            }
            let addon = on.iter().find(|a| a.id == r.addon)?;
            let file = |key: &str| {
                let rel = track.art.get(key)?;
                Some(File {
                    bytes: tracks::addon_file(&addon.dir, rel).ok()?,
                    ext: Path::new(rel).extension()?.to_str()?.to_ascii_lowercase(),
                })
            };
            Some(Custom {
                addon: addon.id.clone(),
                addon_name: addon.name.clone(),
                version: addon.version.clone(),
                flag: file("flag"),
                photo: file("thumbnail"),
                slot: i64::from(slot.id),
                base: i64::from(base.id),
                track,
            })
        })
        .collect()
}

/// A round of the current season.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    pub race: i64,
    pub round: i64,
    pub day: i64,
    pub track: i64,
    /// Its track's name: the custom track's own when one takes the slot.
    pub name: String,
    /// The country whose flag it shows, by CountryID.
    pub country: Option<i64>,
    /// That country in words, for a search.
    pub place: String,
    /// The custom track it is at, by its place in the list of custom tracks.
    pub custom: Option<usize>,
    /// The TrackID whose stock photo it shows: its own track's, or a custom track's base.
    pub photo: i64,
    /// Why its track can't change: it has started or been run.
    pub fixed: Option<String>,
}

/// A track a round can take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub track: i64,
    pub name: String,
    pub country: Option<i64>,
    /// That country in words, for a search.
    pub place: String,
    pub custom: Option<usize>,
    pub photo: i64,
    /// The round of the season at it already, by RaceID.
    pub race: Option<i64>,
}

/// A custom track the season doesn't race yet, and the race it fits best.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub custom: usize,
    pub race: Option<i64>,
}

/// What the Swap tracks area shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    pub season: i64,
    pub rounds: Vec<Round>,
    /// The custom tracks first, then the stock tracks by name.
    pub choices: Vec<Choice>,
    pub prompts: Vec<Prompt>,
    /// The races not started on a slot with no track of its own that no addon on fills: the game has no track to
    /// race there.
    pub unbacked: Vec<i64>,
}

impl Offer {
    pub fn round(&self, race: i64) -> Option<&Round> {
        self.rounds.iter().find(|r| r.race == race)
    }

    pub fn choice(&self, track: i64) -> Option<&Choice> {
        self.choices.iter().find(|c| c.track == track)
    }
}

/// Whether a stock track is in the slot `track`: one of the slots the game races, with a level of its own.
fn stock(track: i64) -> bool {
    SLOTS.iter().any(|s| i64::from(s.id) == track && s.raced)
}

/// The CountryID of the country called `name`, as the game names it or as words.
fn country_named(countries: &[(i64, String)], name: &str) -> Option<i64> {
    let key = art::plain_key(name);
    countries
        .iter()
        .find(|(_, c)| art::plain_key(c) == key || art::flag_key(c) == key)
        .map(|(id, _)| *id)
}

/// What the Swap tracks area of the career in `db` shows, with `customs` the custom tracks of the addons on.
pub fn offer(db: &Db, customs: &[Custom]) -> Result<Offer> {
    let season = current_season(db)?;
    let tracks: Vec<(i64, String, Option<i64>, bool)> = db
        .conn
        .prepare(
            "SELECT t.TrackID, t.Name, t.CountryID, EXISTS (SELECT 1 FROM Races_Templates rt WHERE rt.TrackID = t.TrackID) \
             FROM Races_Tracks t ORDER BY t.TrackID",
        )
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect())
        .map_err(sql)?;
    let countries: Vec<(i64, String)> = db
        .conn
        .prepare("SELECT CountryID, EnumName FROM Countries")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(sql)?;
    let place_of = |country: Option<i64>| -> String {
        country
            .and_then(|c| countries.iter().find(|(id, _)| *id == c))
            .map_or_else(String::new, |(_, n)| names::spaced(&names::pretty(n)))
    };
    let stock_country = |track: i64| tracks.iter().find(|t| t.0 == track).and_then(|t| t.2);
    let custom_of = |track: i64| customs.iter().position(|c| c.slot == track);
    let looks = |track: i64| -> (String, Option<i64>, Option<usize>, i64) {
        let row = tracks.iter().find(|t| t.0 == track);
        match custom_of(track) {
            Some(i) => {
                let c = &customs[i];
                let country = c
                    .track
                    .country
                    .as_deref()
                    .and_then(|n| country_named(&countries, n))
                    .or_else(|| stock_country(c.base));
                (c.track.name.clone(), country, Some(i), c.base)
            }
            None => (
                row.map_or_else(|| track.to_string(), |t| names::spaced(&names::pretty(&t.1))),
                row.and_then(|t| t.2),
                None,
                track,
            ),
        }
    };
    let races: Vec<(i64, i64, i64, i64)> = db
        .conn
        .prepare("SELECT RaceID, Day, TrackID, State FROM Races WHERE SeasonID = ?1 ORDER BY Day, RaceID")
        .and_then(|mut s| {
            s.query_map([season], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect()
        })
        .map_err(sql)?;
    let rounds: Vec<Round> = races
        .iter()
        .enumerate()
        .map(|(n, (race, day, track, state))| {
            let (name, country, custom, photo) = looks(*track);
            let place = place_of(country);
            let round = n as i64 + 1;
            Round {
                race: *race,
                round,
                day: *day,
                track: *track,
                name,
                country,
                place,
                custom,
                photo,
                fixed: calendar::started(*state, round),
            }
        })
        .collect();
    let rowless = customs
        .iter()
        .map(|c| c.slot)
        .filter(|slot| !tracks.iter().any(|t| t.0 == *slot));
    let mut choices: Vec<Choice> = tracks
        .iter()
        .filter(|(id, _, _, template)| custom_of(*id).is_some() || (stock(*id) && *template))
        .map(|t| t.0)
        .chain(rowless)
        .map(|id| {
            let (name, country, custom, photo) = looks(id);
            Choice {
                track: id,
                name,
                country,
                place: place_of(country),
                custom,
                photo,
                race: rounds.iter().find(|r| r.track == id).map(|r| r.race),
            }
        })
        .collect();
    choices.sort_by(|a, b| (a.custom.is_none(), &a.name).cmp(&(b.custom.is_none(), &b.name)));
    let prompts = customs
        .iter()
        .enumerate()
        .filter(|(_, c)| !rounds.iter().any(|r| r.track == c.slot))
        .map(|(i, c)| Prompt {
            custom: i,
            race: fits(db, season, &rounds, c),
        })
        .collect();
    let unbacked = rounds
        .iter()
        .filter(|r| r.fixed.is_none() && !stock(r.track) && r.custom.is_none())
        .map(|r| r.race)
        .collect();
    Ok(Offer {
        season,
        rounds,
        choices,
        prompts,
        unbacked,
    })
}

/// The stock track that goes back on the race `race`, which is in a slot with no track of its own: of the stock tracks
/// with a race weekend that the season doesn't race, the one whose weekend falls nearest the race's day. None when the
/// race isn't one of this season's not started, is at a stock track, or the season races every stock track.
pub fn back(db: &Db, race: i64) -> Result<Option<(i64, String)>> {
    let season = current_season(db)?;
    let found = db
        .conn
        .query_row(
            "SELECT Day, TrackID FROM Races WHERE RaceID = ?1 AND SeasonID = ?2 AND State = 0",
            [race, season],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(sql)?;
    let Some((day, _)) = found.filter(|(_, track)| !stock(*track)) else {
        return Ok(None);
    };
    let near = |(track, name): &(i64, String)| {
        calendar::template(db, *track, name)
            .ok()
            .and_then(|t| calendar::usual_day(season, &t))
            .map_or(i64::MAX, |usual| (usual - day).abs())
    };
    Ok(calendar::addable(db)?
        .into_iter()
        .filter(|(track, _)| stock(*track))
        .min_by_key(near))
}

/// The race not started that the custom track `c` fits best: the one at its base track, or else the one nearest the
/// week its base track is raced in.
fn fits(db: &Db, season: i64, rounds: &[Round], c: &Custom) -> Option<i64> {
    let open: Vec<&Round> = rounds.iter().filter(|r| r.fixed.is_none()).collect();
    if let Some(r) = open.iter().find(|r| r.track == c.base) {
        return Some(r.race);
    }
    let usual = calendar::template(db, c.base, &c.track.name)
        .ok()
        .and_then(|t| calendar::usual_day(season, &t));
    match usual {
        Some(day) => open.iter().min_by_key(|r| (r.day - day).abs()).map(|r| r.race),
        None => open.first().map(|r| r.race),
    }
}
