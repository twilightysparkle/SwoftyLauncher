//! Modpacks: addons the registry lists together under one name, which the
//! launcher installs together into one folder of the Addons page.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};

use super::{Addon, CACHE_DIR, CATALOG_LIMIT, TIMEOUT, Trouble, base_url, get};
use crate::profile::folders::{Folders, Pack};

pub const FILE: &str = "modpacks.json";

fn text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Modpack {
    pub id: String,
    #[serde(default, deserialize_with = "text")]
    pub name: String,
    #[serde(default, deserialize_with = "text")]
    pub summary: String,
    #[serde(default, deserialize_with = "text")]
    pub description: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub addons: Vec<String>,
    #[serde(default, deserialize_with = "text")]
    pub updated_at: String,
    /// Who made it; `None` when the registry doesn't say.
    #[serde(default)]
    pub author: Option<Author>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Author {
    #[serde(default, deserialize_with = "text")]
    pub id: String,
    #[serde(default, deserialize_with = "text")]
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
}

/// Where an installed modpack stands against the registry's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    NotInstalled,
    /// Installed, with the addons it still lacks.
    Missing(Vec<String>),
    /// The registry's modpack lists other addons than the installed folder.
    Changed,
    Installed,
}

impl Modpack {
    /// The folder this modpack makes on the Addons page.
    pub fn pack(&self) -> Pack {
        Pack {
            id: self.id.clone(),
            name: self.name.clone(),
            icon: self.icon.clone(),
            addons: self.addons.clone(),
            unknown: Default::default(),
        }
    }

    /// The name to credit it to, where there is one.
    pub fn author_name(&self) -> Option<&str> {
        self.author
            .as_ref()
            .map(|a| a.name.trim())
            .filter(|n| !n.is_empty())
    }

    /// Its addons the catalog lists, in its order.
    pub fn listed<'a>(&self, catalog: &'a [Addon]) -> Vec<&'a Addon> {
        self.addons
            .iter()
            .filter_map(|id| catalog.iter().find(|a| a.id == *id))
            .collect()
    }

    /// The features its description lists, one a line; a bullet in front of a line is dropped.
    pub fn features(&self) -> Vec<&str> {
        self.description
            .lines()
            .map(|l| l.trim().trim_start_matches(['•', '-', '*']).trim())
            .filter(|l| !l.is_empty())
            .collect()
    }

    /// Its addons that aren't installed yet.
    pub fn missing(&self, installed: &BTreeSet<String>) -> Vec<String> {
        self.addons
            .iter()
            .filter(|id| !installed.contains(*id))
            .cloned()
            .collect()
    }

    pub fn standing(&self, folders: &Folders, installed: &BTreeSet<String>) -> Standing {
        let Some(pack) = folders.pack(&self.id) else {
            return Standing::NotInstalled;
        };
        if pack.addons != self.addons {
            return Standing::Changed;
        }
        match self.missing(installed) {
            m if m.is_empty() => Standing::Installed,
            m => Standing::Missing(m),
        }
    }
}

#[derive(Deserialize)]
struct List {
    #[serde(default)]
    modpacks: Vec<serde_json::Value>,
}

/// The modpacks of a list; one this launcher can't read is left out.
pub fn parse(text: &str) -> Option<Vec<Modpack>> {
    let list: List = serde_json::from_str(text).ok()?;
    Some(
        list.modpacks
            .into_iter()
            .filter_map(|v| serde_json::from_value::<Modpack>(v).ok())
            .filter(|m| !m.id.is_empty() && !m.addons.is_empty())
            .collect(),
    )
}

pub fn cache_path(root: &Path) -> PathBuf {
    root.join(CACHE_DIR).join(FILE)
}

pub fn cached(root: &Path) -> Option<Vec<Modpack>> {
    std::fs::read_to_string(cache_path(root))
        .ok()
        .and_then(|t| parse(&t))
}

/// The registry's F1 25 modpacks, saved for the next start.
pub fn fetch(root: &Path) -> Result<Vec<Modpack>, Trouble> {
    let url = format!("{}/v1/modpacks?game=f1_25", base_url());
    let text = get(&url, TIMEOUT)?
        .with_config()
        .limit(CATALOG_LIMIT)
        .read_to_string()
        .map_err(|e| Trouble::Failed(format!("{url}: {e}")))?;
    let packs = parse(&text).ok_or_else(|| Trouble::Failed(format!("{url}: not a modpack list")))?;
    let path = cache_path(root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    if let Err(e) = std::fs::write(&path, text) {
        eprintln!("swofty-core: could not save the modpacks: {e}");
    }
    Ok(packs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn features_are_the_description_lines_without_bullets() {
        let m = Modpack {
            description: "• Real liveries\n\n- Progressive Career\n  Fifty seasons ".into(),
            ..Modpack::default()
        };
        assert_eq!(
            m.features(),
            ["Real liveries", "Progressive Career", "Fifty seasons"]
        );
    }

    #[test]
    fn reads_the_list_and_skips_what_it_cannot_read() {
        let text = r#"{"modpacks":[
            {"id":"swofty-seasons","name":"SWOFTY Seasons","summary":null,"icon":"https://x/i.png",
             "addons":["a.one","a.two"],"updated_at":"2026-12-04T00:00:00Z","extra":1,
             "author":{"id":"7","name":"Ada","avatar":null}},
            {"id":"nobody","name":"Nobody","addons":["a.one"],"author":null},
            {"id":"empty","name":"Empty","addons":[]},
            {"name":"no id","addons":["a"]},
            {"id":"odd","addons":"nope"}
        ]}"#;
        let packs = parse(text).unwrap();
        assert_eq!(packs.len(), 2);
        assert_eq!(packs[0].author_name(), Some("Ada"));
        assert_eq!(packs[1].author_name(), None);
        assert_eq!(packs[0].name, "SWOFTY Seasons");
        assert_eq!(packs[0].summary, "");
        assert_eq!(packs[0].pack().addons, ["a.one", "a.two"]);
        assert_eq!(parse("nope"), None);
        assert_eq!(parse(r#"{"modpacks": 3}"#), None);
    }

    #[test]
    fn standing_follows_the_folder_and_the_installed_addons() {
        let m = Modpack {
            id: "p".into(),
            name: "P".into(),
            addons: vec!["a.one".into(), "a.two".into()],
            ..Modpack::default()
        };
        let mut f = Folders::default();
        assert_eq!(m.standing(&f, &set(&["a.one", "a.two"])), Standing::NotInstalled);
        f.put_pack(m.pack());
        assert_eq!(
            m.standing(&f, &set(&["a.one"])),
            Standing::Missing(vec!["a.two".into()])
        );
        assert_eq!(m.standing(&f, &set(&["a.one", "a.two"])), Standing::Installed);
        let mut newer = m.clone();
        newer.addons.push("a.three".into());
        assert_eq!(newer.standing(&f, &set(&["a.one", "a.two"])), Standing::Changed);
    }
}
