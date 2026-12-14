//! What F1 Manager 2024's Multiplayer page shows beside the rooms: the teams' colours and logos.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::games::f1_manager_24::career::art::{Art, Wanted};
use swofty_core::games::f1_manager_24::career::names;
use swofty_core::games::f1_manager_24::multiplayer::ListedCareer;
use swofty_i18n::{tr, trf, trn};

use crate::app::app_log::note;
use crate::shell::Shell;

/// The ten Formula 1 teams' colours in a new career, by TeamID.
const TEAM_COLOURS: [(i64, u32); 10] = [
    (1, 0xe8002d),
    (2, 0xff8000),
    (3, 0x3671c6),
    (4, 0x27f4d2),
    (5, 0x2293d1),
    (6, 0x64c4ff),
    (7, 0xb6babd),
    (8, 0x6692ff),
    (9, 0x52e252),
    (10, 0x229971),
];

/// A Formula 1 team's colour, by TeamID; none for a team the career made.
pub(crate) fn team_colour(team: i64) -> Option<Hsla> {
    TEAM_COLOURS
        .iter()
        .find(|(id, _)| *id == team)
        .map(|(_, c)| rgb(*c).into())
}

/// Where a listed room's career is: its season and race, else its date and race, else whichever of them the host's
/// launcher reported. None when it reported nothing.
pub(crate) fn career_place(c: &ListedCareer) -> Option<String> {
    let race = c.round.zip(c.rounds);
    match (c.season, race, c.day) {
        (Some(season), Some((round, races)), _) => Some(trf!(
            "Season {season} \u{00b7} Race {round} of {races}",
            season = season,
            round = round,
            races = races
        )),
        (Some(season), None, _) => Some(trf!("Season {season}", season = season)),
        (None, Some((round, races)), Some(day)) => Some(trf!(
            "{date} · Race {round} of {races}",
            date = names::shown(day),
            round = round,
            races = races
        )),
        (None, Some((round, races)), None) => {
            Some(trf!("Race {round} of {races}", round = round, races = races))
        }
        (None, None, Some(day)) => Some(names::shown(day)),
        (None, None, None) => None,
    }
}

/// How many addons a listed room plays with, in words; none when the host's launcher didn't say.
pub(crate) fn addon_count(c: &ListedCareer) -> Option<String> {
    c.addon_count.map(|n| match n {
        0 => tr("No addons").to_owned(),
        n => trn(n, "{count} addon", "{count} addons"),
    })
}

#[derive(Default)]
pub(crate) struct Shown {
    /// The Formula 1 teams' logos from this computer's copy of the game, by TeamID; empty without a copy.
    pub(crate) logos: HashMap<i64, Arc<Image>>,
    logos_asked: bool,
}

impl Shell {
    /// Reads the teams' logos once and this computer's career saves again, off the UI thread.
    pub(crate) fn manager_read_shown(&mut self, cx: &mut Context<Self>) {
        self.manager_read_logos(cx);
    }

    /// Reads the teams' logos from the game's copy, once there is one.
    pub(crate) fn manager_read_logos(&mut self, cx: &mut Context<Self>) {
        if self.manager.shown.logos_asked {
            return;
        }
        let Some(dir) = self
            .games
            .side_of(GameId::F1Manager24)
            .and_then(|s| s.copy())
            .map(|c| c.dir.clone())
        else {
            return;
        };
        self.manager.shown.logos_asked = true;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let wanted = Wanted {
                        teams: TEAM_COLOURS.iter().map(|(id, _)| *id).collect(),
                        ..Wanted::default()
                    };
                    Art::open(&dir).map(|art| art.pictures(&wanted).logos)
                })
                .await;
            this.update(cx, |this, cx| {
                match read {
                    Ok(logos) => {
                        this.manager.shown.logos = logos
                            .into_iter()
                            .map(|(id, png)| (id, Arc::new(Image::from_bytes(ImageFormat::Png, png))))
                            .collect();
                    }
                    Err(e) => note(&format!(
                        "multiplayer: F1 Manager 2024: no team logos from the game: {e}"
                    )),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_listed_career_reads_its_season_and_race_else_what_its_host_reported() {
        let career = |season, round, rounds, day| ListedCareer {
            season,
            round,
            rounds,
            day,
            addon_count: None,
        };
        assert_eq!(
            career_place(&career(Some(2025), Some(9), Some(24), Some(45_802))).as_deref(),
            Some("Season 2025 \u{00b7} Race 9 of 24")
        );
        assert_eq!(
            career_place(&career(Some(2025), None, None, None)).as_deref(),
            Some("Season 2025")
        );
        assert_eq!(
            career_place(&career(None, Some(3), Some(24), None)).as_deref(),
            Some("Race 3 of 24")
        );
        let dated = career_place(&career(None, Some(3), Some(24), Some(45_802))).unwrap();
        assert!(dated.ends_with(" · Race 3 of 24") && dated.starts_with(&names::shown(45_802)));
        assert_eq!(career_place(&career(None, None, None, None)), None);
        let addons = |n| ListedCareer {
            addon_count: n,
            ..ListedCareer::default()
        };
        assert_eq!(addon_count(&addons(Some(0))).as_deref(), Some("No addons"));
        assert_eq!(addon_count(&addons(Some(3))).as_deref(), Some("3 addons"));
        assert_eq!(addon_count(&addons(None)), None);
    }

    #[test]
    fn every_formula_1_team_has_a_colour_and_a_made_team_has_none() {
        assert!((1..=10).all(|team| team_colour(team).is_some()));
        assert!(team_colour(32).is_none());
    }
}
