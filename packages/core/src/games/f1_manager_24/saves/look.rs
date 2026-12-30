//! Which career type's look Play mounts the career-scoped pak sets for: the career the player is about to play.
//! A start for a room plays the room's career, whatever the newest save on this computer is ([`start_as`]).
//! For any other start, a season start the game left unfinished (the launcher's career-pending file) names it before
//! its save is rewritten; otherwise it is the newest career save's type, which Continue opens; without a save there is none.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::Deserialize;

use super::career_type::{self, CareerType, STOCK};
use crate::games::f1_manager_24::seasons::routes::{self, Kept};

/// The career stages a pending season start keeps while its save still waits to be rewritten.
const STAGES: &[&str] = &["created", "born-quit", "born-start", "quit", "start"];

/// The career the launcher starts the game for, by data folder ([`start_as`]).
static STARTS: Mutex<Option<(PathBuf, Look)>> = Mutex::new(None);

/// The newest career save and its type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Newest {
    pub save: String,
    pub career: CareerType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    Room,
    Pending,
    Newest,
    NoSaves,
}

/// The type of a room's career, as the room names it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Kind {
    /// `<addon id>/<key>`, or [`STOCK`].
    pub id: String,
    /// It was made with Create a Team.
    pub custom_team: bool,
}

/// The career the next session plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    /// The career type id; none without any information.
    pub id: Option<String>,
    pub name: String,
    pub basis: Basis,
    pub why: String,
    pub custom_team: bool,
}

impl Look {
    /// The id sets are scoped by: the stock career when nothing is known.
    pub fn id_or_stock(&self) -> &str {
        self.id.as_deref().unwrap_or(STOCK)
    }

    /// The look of a room's career: the type of its save on this computer, `slot`, else the one the room names, `said`.
    /// When neither tells, the stock one: another career of the player's says nothing about the room's.
    pub fn of_room(root: &Path, slot: Option<&Path>, said: Option<&Kind>) -> Look {
        let read = match slot {
            Some(slot) => career_type::read_type(root, slot),
            None => Err("the room has no save on this computer".to_owned()),
        };
        let file = slot
            .and_then(Path::file_stem)
            .unwrap_or_default()
            .to_string_lossy();
        let (id, name, custom_team, why) = match (read, said) {
            (Ok(t), _) => {
                let why = format!("the room's save {file} is career {}", t.id);
                (t.id, t.name, t.custom_team, why)
            }
            (Err(_), Some(k)) => {
                let why = format!("the room plays career {}", k.id);
                (k.id.clone(), k.id.clone(), k.custom_team, why)
            }
            (Err(e), None) => (
                STOCK.to_owned(),
                career_type::STOCK_NAME.to_owned(),
                false,
                format!("the type of the room's career isn't known ({e}), so no season's cars"),
            ),
        };
        Look {
            id: Some(id),
            name,
            basis: Basis::Room,
            why,
            custom_team,
        }
    }

    /// The look of a room's new career of the type `id`, which the game is about to make.
    pub fn of_new(id: Option<&str>) -> Look {
        let id = id.unwrap_or(STOCK);
        Look {
            id: Some(id.to_owned()),
            name: id.to_owned(),
            basis: Basis::Room,
            why: format!("the room's new career is {id}"),
            custom_team: false,
        }
    }
}

fn named_slot(kept: &Kept) -> Option<String> {
    match kept.pending.slot.as_ref() {
        Some(serde_json::Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(serde_json::Value::Number(n)) => Some(format!("save{n}")),
        _ => None,
    }
}

fn pending_applies(kept: &Kept, now: i64, newest: &Newest) -> Option<String> {
    let p = &kept.pending;
    let career = p.career.as_deref().filter(|c| !c.is_empty() && *c != STOCK)?;
    let stage = p.stage.as_deref().filter(|s| STAGES.contains(s))?;
    if now - kept.written > routes::SETTLE_WITHIN_SECS {
        return None;
    }
    let slot = named_slot(kept);
    let waiting = match &slot {
        Some(slot) => slot.eq_ignore_ascii_case(&newest.save) && newest.career.is_stock(),
        None => newest.career.is_stock(),
    };
    waiting.then(|| format!("{career} ({stage}, {})", slot.as_deref().unwrap_or("no slot yet")))
}

/// The look for a pending start `kept`, the newest career save `newest` and the time `now`.
pub fn decide(kept: Option<&Kept>, now: i64, newest: Option<&Newest>) -> Look {
    let Some(newest) = newest else {
        return Look {
            id: None,
            name: career_type::STOCK_NAME.to_owned(),
            basis: Basis::NoSaves,
            why: "no career saves".to_owned(),
            custom_team: false,
        };
    };
    if let Some(kept) = kept
        && let Some(what) = pending_applies(kept, now, newest)
    {
        let id = kept.pending.career.clone().unwrap_or_default();
        return Look {
            name: id.clone(),
            id: Some(id),
            basis: Basis::Pending,
            why: format!(
                "pending season start {what}; its save {} is still a stock career",
                newest.save
            ),
            // Without a slot the newest save may be another career than the one being started.
            custom_team: named_slot(kept).is_some() && newest.career.custom_team,
        };
    }
    Look {
        id: Some(newest.career.id.clone()),
        name: newest.career.name.clone(),
        basis: Basis::Newest,
        why: format!("newest save {} is career {}", newest.save, newest.career.id),
        custom_team: newest.career.custom_team,
    }
}

/// The newest career save in `saves` with its type.
pub fn newest(root: &Path, saves: &Path) -> Option<Newest> {
    let first = super::list(saves).into_iter().next()?;
    let save = first.name.clone();
    let career = career_type::typed(root, vec![first])
        .into_iter()
        .next()?
        .career
        .unwrap_or_else(CareerType::stock);
    Some(Newest { save, career })
}

/// Has the starts from the data folder `root` play the career of `look`, until it is none again.
pub fn start_as(root: &Path, look: Option<Look>) {
    let mut starts = STARTS.lock().unwrap_or_else(PoisonError::into_inner);
    match look {
        Some(look) => *starts = Some((root.to_owned(), look)),
        None => {
            starts.take_if(|(of, _)| of.as_path() == root);
        }
    }
}

fn started_as(root: &Path) -> Option<Look> {
    let starts = STARTS.lock().unwrap_or_else(PoisonError::into_inner);
    starts
        .as_ref()
        .filter(|(of, _)| of.as_path() == root)
        .map(|(_, look)| look.clone())
}

/// The look for the data folder `root` and the saves in `saves`, now.
pub fn current(root: &Path, saves: &Path) -> Look {
    if let Some(look) = started_as(root) {
        return look;
    }
    decide(
        routes::kept(root).as_ref(),
        crate::time::now_secs(),
        newest(root, saves).as_ref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::f1_manager_24::saves::career_type::Origin;
    use crate::games::f1_manager_24::seasons::routes::Pending;
    use serde_json::json;

    const Y25: &str = "swofty.f1m-seasons-2025/2025";
    const Y26: &str = "swofty.f1m-seasons-2026/2026";
    const Y21: &str = "swofty.f1m-seasons-2021/2021";
    const NOW: i64 = 1_800_000_000;

    fn typed(id: &str) -> CareerType {
        CareerType {
            id: id.to_owned(),
            addon: None,
            name: id.to_owned(),
            year: None,
            version: None,
            created: None,
            from: Origin::Marker,
            custom_team: false,
        }
    }

    fn newest(save: &str, id: Option<&str>) -> Newest {
        Newest {
            save: save.to_owned(),
            career: id.map_or_else(CareerType::stock, typed),
        }
    }

    fn kept(career: &str, stage: &str, slot: Option<&str>, age: i64) -> Kept {
        Kept {
            written: NOW - age,
            pending: Pending {
                career: Some(career.to_owned()),
                stage: Some(stage.to_owned()),
                slot: slot.map(|s| json!(s)),
                ..Pending::default()
            },
        }
    }

    #[test]
    fn a_fresh_season_career_before_its_save_is_rewritten_is_that_season() {
        let k = kept(Y25, "born-quit", Some("save3"), 60);
        let look = decide(Some(&k), NOW, Some(&newest("save3", None)));
        assert_eq!(look.id.as_deref(), Some(Y25));
        assert_eq!(look.basis, Basis::Pending);
    }

    #[test]
    fn a_career_created_but_not_saved_yet_is_that_season_when_the_newest_save_is_stock() {
        let k = kept(Y26, "created", None, 30);
        let look = decide(Some(&k), NOW, Some(&newest("autosave", None)));
        assert_eq!(look.id.as_deref(), Some(Y26));
    }

    #[test]
    fn continuing_a_season_save_mounts_that_saves_season() {
        let look = decide(None, NOW, Some(&newest("save1", Some(Y26))));
        assert_eq!(look.id.as_deref(), Some(Y26));
        assert_eq!(look.basis, Basis::Newest);
    }

    #[test]
    fn a_pending_start_is_create_a_team_when_the_save_it_names_is() {
        let mut own = newest("save3", None);
        own.career.custom_team = true;
        let k = kept(Y26, "born-quit", Some("save3"), 60);
        let look = decide(Some(&k), NOW, Some(&own));
        assert_eq!((look.basis, look.custom_team), (Basis::Pending, true));
        let k = kept(Y26, "created", None, 30);
        let look = decide(Some(&k), NOW, Some(&own));
        assert_eq!((look.basis, look.custom_team), (Basis::Pending, false));
    }

    #[test]
    fn a_newer_save_of_another_year_decides_over_an_older_pending_start() {
        let k = kept(Y26, "born-quit", Some("save3"), 60);
        let look = decide(Some(&k), NOW, Some(&newest("save4", Some(Y21))));
        assert_eq!(look.id.as_deref(), Some(Y21));
        let look = decide(Some(&k), NOW, Some(&newest("save4", None)));
        assert_eq!(look.id.as_deref(), Some("stock"));
    }

    #[test]
    fn a_pending_start_for_another_slot_than_the_newest_stock_save_is_ignored() {
        let k = kept(Y26, "born-quit", Some("save3"), 60);
        let look = decide(Some(&k), NOW, Some(&newest("save9", None)));
        assert_eq!(look.basis, Basis::Newest);
    }

    #[test]
    fn a_stale_pending_start_is_ignored() {
        let k = kept(Y26, "born-quit", Some("save3"), routes::SETTLE_WITHIN_SECS + 1);
        let look = decide(Some(&k), NOW, Some(&newest("save3", None)));
        assert_eq!(look.basis, Basis::Newest);
    }

    #[test]
    fn a_pending_start_in_a_stage_that_is_over_is_ignored() {
        let k = kept(Y26, "born-loaded", Some("save3"), 60);
        let look = decide(Some(&k), NOW, Some(&newest("save3", None)));
        assert_eq!(look.basis, Basis::Newest);
    }

    #[test]
    fn without_saves_there_is_no_information() {
        let look = decide(None, NOW, None);
        assert_eq!(look.id, None);
        assert_eq!(look.id_or_stock(), STOCK);
        let k = kept(Y26, "born-quit", Some("save3"), 60);
        assert_eq!(decide(Some(&k), NOW, None).basis, Basis::NoSaves);
    }

    #[test]
    fn the_second_play_decides_the_same_as_the_first_once_the_save_is_rewritten() {
        let k = kept(Y25, "born-quit", Some("save3"), 60);
        let first = decide(Some(&k), NOW, Some(&newest("save3", None)));
        let second = decide(None, NOW + 600, Some(&newest("save3", Some(Y25))));
        assert_eq!(first.id, second.id);
        let rewritten_still_pending = decide(Some(&k), NOW + 600, Some(&newest("save3", Some(Y25))));
        assert_eq!(rewritten_still_pending.id, first.id);
        assert_eq!(rewritten_still_pending.basis, Basis::Newest);
    }
}
