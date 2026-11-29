//! The addons a level needs: what `level.json` lists, how the addons installed here stand against it, what the
//! registry offers for the missing ones, and how many levels use an addon. Nothing here installs: a level whose
//! addons aren't all installed and on doesn't play, and the player installs them from Discover.

use std::path::{Path, PathBuf};

use semver::Version;
use serde::{Deserialize, Serialize};

use super::{Local, MAX_ADDONS};
use crate::catalog;
use crate::games::Installed;
use crate::games::overcooked_2::manifest::valid_id;

/// One addon a level lists: its id, the version the editor had loaded at save, and its name then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelAddon {
    pub id: String,
    pub version: Version,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// What the levels server says of this version: false once it is yanked or the addon unlisted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available: Option<bool>,
}

impl LevelAddon {
    /// Its name, else its id.
    pub fn label(&self) -> &str {
        match self.name.trim() {
            "" => &self.id,
            name => name,
        }
    }

    /// Whether `installed` plays the level: the version it was saved with, or a newer one with the same major.
    pub fn fits(&self, installed: &Version) -> bool {
        installed.major == self.version.major && *installed >= self.version
    }
}

pub(super) fn check(level: &str, addons: &[LevelAddon]) -> Result<(), String> {
    if addons.len() > MAX_ADDONS {
        return Err(format!(
            "level {level} lists {} addons; a level lists at most {MAX_ADDONS}",
            addons.len()
        ));
    }
    for (i, a) in addons.iter().enumerate() {
        if !valid_id(&a.id) {
            return Err(format!(
                "level {level} lists {:?}, which is not an addon id",
                a.id
            ));
        }
        if addons[..i].iter().any(|b| b.id == a.id) {
            return Err(format!("level {level} lists {} twice", a.id));
        }
    }
    Ok(())
}

/// How an addon a level needs stands on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Installed at a version that fits, and on.
    Ready,
    /// Installed at a version that fits, and off.
    Off,
    /// Installed at this version, which doesn't fit.
    WrongVersion(Version),
    NotInstalled,
}

/// One addon a level needs, how it stands, and its folder when it is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub addon: LevelAddon,
    pub state: State,
    pub dir: Option<PathBuf>,
}

impl Need {
    pub fn ready(&self) -> bool {
        self.state == State::Ready
    }
}

/// How each addon `wanted` stands against the addons `installed`.
pub fn needs(wanted: &[LevelAddon], installed: &[Installed]) -> Vec<Need> {
    wanted
        .iter()
        .map(|addon| {
            let found = installed.iter().find(|s| s.manifest.id == addon.id);
            let state = match found {
                None => State::NotInstalled,
                Some(s) if !addon.fits(&s.manifest.version) => {
                    State::WrongVersion(s.manifest.version.clone())
                }
                Some(s) if !s.enabled => State::Off,
                Some(_) => State::Ready,
            };
            Need {
                addon: addon.clone(),
                state,
                dir: found.map(|s| s.dir.clone()),
            }
        })
        .collect()
}

/// The ones of `needs` that keep the level from playing, as `name version (what is wrong)`.
pub fn missing_text(needs: &[Need]) -> Vec<String> {
    needs
        .iter()
        .filter(|n| !n.ready())
        .map(|n| {
            let what = match &n.state {
                State::Ready => "",
                State::Off => "off",
                State::WrongVersion(_) => "another version installed",
                State::NotInstalled => "not installed",
            };
            format!("{} {} ({what})", n.addon.label(), n.addon.version)
        })
        .collect()
}

/// What the registry offers for an addon a level needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    /// The version Discover installs, which fits.
    Fits(Version),
    /// Why Discover can't give a version that fits.
    No(String),
}

/// What Discover would install for `addon` from the Overcooked 2 catalog: its newest version `launcher` can
/// install, when that fits the level.
pub fn offer(addon: &LevelAddon, catalog: &[catalog::Addon], launcher: &Version) -> Offer {
    if addon.available == Some(false) {
        return Offer::No(format!(
            "the registry no longer offers {} {}",
            addon.label(),
            addon.version
        ));
    }
    let Some(listed) = catalog.iter().find(|a| a.id == addon.id) else {
        return Offer::No(format!(
            "{} isn't in the registry for Overcooked 2",
            addon.label()
        ));
    };
    match listed.offered(launcher) {
        Some(v) if addon.fits(&v.version) => Offer::Fits(v.version.clone()),
        Some(v) => Offer::No(format!(
            "Discover has {} {}; this level needs {} or a newer {}.x",
            addon.label(),
            v.version,
            addon.version,
            addon.version.major
        )),
        None => Offer::No(format!(
            "the registry has no version of {} this launcher can install",
            addon.label()
        )),
    }
}

/// Why the levels server would refuse `addons` in an upload: each one has to be published in the registry at the
/// version the level lists. `more` gives every version of an addon the catalog lists only its newest of.
pub fn unpublished(
    addons: &[LevelAddon],
    catalog: &[catalog::Addon],
    more: &dyn Fn(&str) -> Option<catalog::Addon>,
) -> Vec<String> {
    let has = |a: &catalog::Addon, v: &Version| a.listed().iter().any(|l| l.version == *v);
    addons
        .iter()
        .filter_map(|addon| {
            let listed = catalog.iter().find(|a| a.id == addon.id);
            let published = match listed {
                None => return Some(format!("{} isn't in the registry", addon.label())),
                Some(a) if has(a, &addon.version) => true,
                Some(_) => more(&addon.id).is_some_and(|a| has(&a, &addon.version)),
            };
            (!published).then(|| {
                format!(
                    "{} {} isn't published in the registry",
                    addon.label(),
                    addon.version
                )
            })
        })
        .collect()
}

/// How many of `levels` list the addon `id`, each level once.
pub fn used_by(levels: &[Local], id: &str) -> usize {
    let mut ids: Vec<&str> = levels
        .iter()
        .filter(|l| l.envelope.addons.iter().any(|a| a.id == id))
        .map(|l| l.envelope.id.as_str())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids.len()
}

/// The folders of the installed addons `ids` names, for the core to load.
pub fn dirs_of(installed: &[Installed], ids: &[&str]) -> Vec<PathBuf> {
    ids.iter()
        .filter_map(|id| installed.iter().find(|s| s.manifest.id == *id))
        .map(|s| absolute(&s.dir))
        .collect()
}

/// The addons on in `installed`, by id, with their versions and folders: what the running core has loaded, or
/// loads once the launcher asks.
pub fn loaded(installed: &[Installed]) -> Vec<(String, Version, PathBuf)> {
    installed
        .iter()
        .filter(|s| s.enabled)
        .map(|s| {
            (
                s.manifest.id.clone(),
                s.manifest.version.clone(),
                absolute(&s.dir),
            )
        })
        .collect()
}

/// The addons of `now` that `before` didn't have at their version: the ones to load into a running core.
pub fn added<'a>(
    before: &[(String, Version, PathBuf)],
    now: &'a [(String, Version, PathBuf)],
) -> Vec<&'a Path> {
    now.iter()
        .filter(|(id, v, _)| !before.iter().any(|(b, bv, _)| b == id && bv == v))
        .map(|(_, _, dir)| dir.as_path())
        .collect()
}

fn absolute(dir: &Path) -> PathBuf {
    std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf())
}
