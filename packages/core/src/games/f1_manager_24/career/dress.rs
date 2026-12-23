//! What a season pack calls its teams and the logos it gives them, for the save of one of its career types: the
//! `string` and `image` records of the addons on that name the type. The editor shows them and writes none of it
//! into the save. A team without a record keeps the game's name and logo.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::super::build::addons::{Folder, OnAddon, Source};
use super::super::build::records::{self, Record, Schemas};
use super::super::saves::{Listed, career_type};
use super::art;
use crate::games::store::pack_path;

const SCHEMAS: &[(&str, &str)] = &[
    (
        "string",
        include_str!("../../../../../../games/f1_manager_24/std/schemas/string.json"),
    ),
    (
        "image",
        include_str!("../../../../../../games/f1_manager_24/std/schemas/image.json"),
    ),
];

/// The logo records of a team, the one the page draws first.
const LOGOS: [&str; 3] = ["logo", "logo-large", "logo-small"];

/// The name the game keeps for a created team, which stays the player's.
const CUSTOM_TEAM: &str = "TeamName_F1_CustomTeam";

/// A logo a pack gives a team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Logo {
    /// A PNG the pack ships.
    File(PathBuf),
    /// One of the game's own logos, by its key.
    Game(String),
}

/// The season pack's name for each listed save's team, by the save's path, where its pack has one.
pub fn team_names(root: &Path, listed: &[Listed]) -> BTreeMap<PathBuf, String> {
    let mut dressed = BTreeMap::new();
    listed
        .iter()
        .filter_map(|l| {
            let career = l.career.as_ref().filter(|c| !c.is_stock())?;
            let team = &l.meta.as_ref()?.team;
            let dress = dressed
                .entry(career.id.clone())
                .or_insert_with(|| Dress::of(root, &career.id, &[]));
            Some((l.path.clone(), dress.names.get(team)?.clone()))
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dress {
    /// Team names by name key, such as `[TeamName_F1_AstonMartin]`.
    pub names: BTreeMap<String, String>,
    /// Team logos by TeamID.
    pub logos: BTreeMap<i64, Logo>,
}

impl Dress {
    /// What the addons on in the data folder `root` give a save of the career type `career` that has the `Custom_`
    /// tables `tables`; nothing for the stock career, or when the type's addon is missing or off.
    pub fn of(root: &Path, career: &str, tables: &[String]) -> Dress {
        if career == career_type::STOCK {
            return Dress::default();
        }
        let source = Folder::new(root);
        let (on, _) = source.on();
        let mut schemas = Schemas::built_in();
        for (name, text) in SCHEMAS {
            schemas.insert(
                name,
                serde_json::from_str(text).expect("a registry schema is JSON"),
            );
        }
        let resolved = records::resolve(&on, &schemas, &source.picks());
        let holds = |r: &&Record| {
            r.careers().iter().any(|c| c == career)
                && r.data.get("when").and_then(Value::as_object).is_some_and(|when| {
                    when.iter().all(|(k, v)| match k.as_str() {
                        "career" => true,
                        "save_has" => v.as_str().is_some_and(|t| tables.iter().any(|have| have == t)),
                        _ => false,
                    })
                })
        };
        let names = resolved
            .of("string")
            .iter()
            .filter(holds)
            .filter(|r| r.key.starts_with("TeamName_") && r.key != CUSTOM_TEAM)
            .filter_map(|r| {
                let name = r.data.get("en")?.as_str().filter(|n| !n.trim().is_empty())?;
                Some((format!("[{}]", r.key), name.to_owned()))
            })
            .collect();
        let mut logos: BTreeMap<i64, (usize, Logo)> = BTreeMap::new();
        for r in resolved.of("image").iter().filter(holds) {
            let Some((team, size)) = logo_key(&r.key) else {
                continue;
            };
            let Some(logo) = on.iter().find(|a| a.id == r.addon).and_then(|a| logo(a, &r.data)) else {
                continue;
            };
            if logos.get(&team).is_none_or(|(have, _)| size < *have) {
                logos.insert(team, (size, logo));
            }
        }
        Dress {
            names,
            logos: logos.into_iter().map(|(team, (_, logo))| (team, logo)).collect(),
        }
    }
}

fn logo_key(key: &str) -> Option<(i64, usize)> {
    let (team, size) = key.strip_prefix("team.")?.split_once('.')?;
    Some((team.parse().ok()?, LOGOS.iter().position(|l| *l == size)?))
}

fn logo(addon: &OnAddon, data: &Value) -> Option<Logo> {
    if let Some(game) = data.get("game").and_then(Value::as_str) {
        return game.rsplit('/').next().map(|n| Logo::Game(art::plain_key(n)));
    }
    let file = pack_path(data.get("file")?.as_str()?)?;
    if !file.to_ascii_lowercase().ends_with(".png") {
        return None;
    }
    let ui = addon.dir.join("ui/swofty/addons").join(&addon.id);
    [addon.dir.clone(), ui]
        .into_iter()
        .map(|dir| file.split('/').fold(dir, |p, part| p.join(part)))
        .find(|p| p.is_file())
        .map(Logo::File)
}
