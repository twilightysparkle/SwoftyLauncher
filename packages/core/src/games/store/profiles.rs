//! A game's addon profiles, as F1 25 has them: each one a choice of addons in load order with their option values,
//! kept as `profiles/<name>.json` in the game's folder in the data folder, the active one named in `profile.json`,
//! and the vanilla profile, which plays without addons. The build reads the active profile from the live files
//! (`enabled.json` and each addon's `addon-data/<id>/options.json`), so the active profile is those files: a switch
//! keeps them in the profile it leaves and writes the next one's into them. A store without profiles gets the
//! default profile made from its live files.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{OPTIONS_FILE, Store, options_lock};
use crate::profile::{self, Profile, ProfileAddon, VANILLA};
use crate::store::ProfileDeletion as Deletion;
use crate::{Error, Result, io_err};

pub const PROFILES_DIR: &str = "profiles";
/// The name of the active profile.
pub const ACTIVE_FILE: &str = "profile.json";
/// The profile a store without profiles gets, named as F1 25's first profile is.
pub const DEFAULT_PROFILE: &str = crate::store::DEFAULT_PROFILE;
/// The field of a room profile that names the player's own profile, to go back to after the room's session.
const BACK_TO: &str = "back_to";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Active {
    #[serde(default)]
    active: String,
}

/// Where `id` goes among the addons on, `on`, as the profile `p` orders them: after the last of them `p` lists
/// before `id`, else before the first it lists after it, else last.
fn place(p: &Profile, on: &[String], id: &str) -> usize {
    let order: Vec<&str> = p.addons.iter().map(|a| a.id.as_str()).collect();
    let Some(me) = order.iter().position(|o| *o == id) else {
        return on.len();
    };
    let (before, after) = (&order[..me], &order[me + 1..]);
    match on.iter().rposition(|o| before.contains(&o.as_str())) {
        Some(last) => last + 1,
        None => on
            .iter()
            .position(|o| after.contains(&o.as_str()))
            .unwrap_or(on.len()),
    }
}

/// A profile with nothing in it, named `name`.
fn empty(name: &str) -> Profile {
    Profile {
        name: name.to_owned(),
        ..Profile::vanilla()
    }
}

impl<M> Store<M> {
    pub fn profiles_dir(&self) -> PathBuf {
        self.dir.join(PROFILES_DIR)
    }

    fn profile_path(&self, name: &str) -> PathBuf {
        self.profiles_dir().join(format!("{name}.json"))
    }

    fn active_path(&self) -> PathBuf {
        self.dir.join(ACTIVE_FILE)
    }

    /// Makes the default profile from the live files when the store has no profiles yet.
    fn ensure_profiles(&self) -> Result<()> {
        let dir = self.profiles_dir();
        if dir.is_dir() {
            return Ok(());
        }
        let mut p = empty(DEFAULT_PROFILE);
        p.addons = self.enabled().iter().map(|id| on(id)).collect();
        p.options = self.live_options();
        std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
        crate::write_json(&self.profile_path(DEFAULT_PROFILE), &p)?;
        self.write_active(DEFAULT_PROFILE)
    }

    /// Whether the vanilla profile is active, read without making the default profile.
    pub fn vanilla_active(&self) -> bool {
        crate::read_json::<Active>(&self.active_path()).is_ok_and(|a| a.active == VANILLA)
    }

    fn write_active(&self, name: &str) -> Result<()> {
        crate::write_json(
            &self.active_path(),
            &Active {
                active: name.to_owned(),
            },
        )
    }

    /// The vanilla profile, then the store's own profiles by name.
    pub fn profile_names(&self) -> Result<Vec<String>> {
        self.ensure_profiles()?;
        let dir = self.profiles_dir();
        let mut found: Vec<String> = std::fs::read_dir(&dir)
            .map_err(io_err(&dir))?
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_str()?.strip_suffix(".json")?.to_owned();
                profile::valid_name(&name).then_some(name)
            })
            .collect();
        found.sort();
        Ok(std::iter::once(VANILLA.to_owned()).chain(found).collect())
    }

    /// The active profile: the one `profile.json` names while it is there, else the default one, else the first.
    pub fn active_profile(&self) -> String {
        let names = self.profile_names().unwrap_or_default();
        let named = crate::read_json::<Active>(&self.active_path())
            .ok()
            .map(|a| a.active)
            .filter(|n| names.contains(n));
        named
            .or_else(|| names.iter().find(|n| *n == DEFAULT_PROFILE).cloned())
            .or_else(|| names.get(1).cloned())
            .unwrap_or_else(|| VANILLA.to_owned())
    }

    /// The profile `name`. The active one is read from the live files: its addons in load order, on as
    /// `enabled.json` has them, and their option values.
    pub fn profile(&self, name: &str) -> Result<Profile> {
        if name == VANILLA {
            return Ok(Profile::vanilla());
        }
        self.ensure_profiles()?;
        let saved = self.saved_profile(name)?;
        if name != self.active_profile() {
            return Ok(saved);
        }
        Ok(self.live(saved))
    }

    fn saved_profile(&self, name: &str) -> Result<Profile> {
        let path = self.profile_path(name);
        if !path.is_file() {
            return Err(Error::Other(format!("no profile named {name}")));
        }
        Ok(match crate::load_json::<Profile>(&path)? {
            crate::Loaded::Found(mut p) => {
                p.name = name.to_owned();
                p
            }
            crate::Loaded::Missing | crate::Loaded::Damaged(_) => empty(name),
        })
    }

    /// `saved` with the live files' addons on, load order and option values.
    fn live(&self, mut saved: Profile) -> Profile {
        let live = self.enabled();
        let kept: Vec<String> = live
            .iter()
            .filter(|id| saved.addons.iter().any(|a| &a.id == *id))
            .cloned()
            .collect();
        for a in &mut saved.addons {
            a.enabled = live.contains(&a.id);
        }
        let mut next = kept.into_iter();
        for slot in saved.addons.iter_mut().filter(|a| a.enabled) {
            if let Some(id) = next.next() {
                slot.id = id;
            }
        }
        for id in &live {
            if !saved.addons.iter().any(|a| &a.id == id) {
                saved.addons.push(on(id));
            }
        }
        let installed = self.installed_ids();
        let waiting = std::mem::take(&mut saved.options)
            .into_iter()
            .filter(|(id, _)| !installed.contains(id));
        let mut options = self.live_options();
        options.extend(waiting);
        saved.options = options;
        saved
    }

    /// Each installed addon's option values the player set, from its `options.json`.
    fn live_options(&self) -> BTreeMap<String, BTreeMap<String, Value>> {
        self.installed_ids()
            .into_iter()
            .filter_map(|id| {
                let path = self.addon_data_dir(&id).join(OPTIONS_FILE);
                match crate::read_json::<Value>(&path) {
                    Ok(Value::Object(values)) if !values.is_empty() => {
                        Some((id, values.into_iter().collect()))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    fn installed_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = std::fs::read_dir(self.addons_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join(crate::manifest::MANIFEST_FILE).is_file())
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .filter(|n| !n.starts_with('.'))
            .collect();
        ids.sort();
        ids
    }

    /// Writes the active profile `p`'s load order and the addons it has on: into its file, and into
    /// `enabled.json` for the build.
    pub fn save_profile(&self, p: &Profile) -> Result<()> {
        if p.is_vanilla() {
            return Err(Error::Other(format!(
                "{VANILLA} is built in and cannot be changed"
            )));
        }
        if p.name != self.active_profile() {
            return Err(Error::Other(format!("{} is not the active profile", p.name)));
        }
        let mut p = p.clone();
        p.addons.retain(|a| a.id != swofty_addon::CORE_ID);
        crate::write_json(&self.profile_path(&p.name), &p)?;
        self.save_enabled(self.installed_of(&p))
    }

    /// The ids `p` has on that are installed, in its load order.
    fn installed_of(&self, p: &Profile) -> Vec<String> {
        let installed = self.installed_ids();
        p.enabled()
            .filter(|id| installed.iter().any(|i| i == id))
            .map(str::to_owned)
            .collect()
    }

    /// Makes `to` the active profile: the live files go into the profile left, and `to`'s addons and option values
    /// into the live files. The vanilla profile turns every addon off and leaves the option values as they are.
    pub fn switch_profile(&self, to: &str) -> Result<()> {
        let from = self.active_profile();
        if from == to {
            return Ok(());
        }
        let next = self.profile(to)?;
        if from != VANILLA {
            let left = self.profile(&from)?;
            crate::write_json(&self.profile_path(&from), &left)?;
        }
        self.save_enabled(self.installed_of(&next))?;
        if !next.is_vanilla() {
            self.write_options(&next)?;
        }
        self.write_active(to)
    }

    /// Writes `p`'s option values into the live files of the installed addons, and takes out the files of the
    /// addons it sets none for.
    fn write_options(&self, p: &Profile) -> Result<()> {
        let _held = options_lock();
        for id in self.installed_ids() {
            let path = self.addon_data_dir(&id).join(OPTIONS_FILE);
            match p.options.get(&id).filter(|o| !o.is_empty()) {
                Some(values) => {
                    let values: Map<String, Value> = values.clone().into_iter().collect();
                    if let Some(dir) = path.parent() {
                        std::fs::create_dir_all(dir).map_err(io_err(dir))?;
                    }
                    crate::write_json_shared(&path, &Value::Object(values))?;
                }
                None => match std::fs::remove_file(&path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io_err(&path)(e)),
                    _ => {}
                },
            }
        }
        Ok(())
    }

    /// Writes all of `p`, active or not: its file, and for the active profile the live files too, its option values
    /// included. A profile not active is only its file, so it may list addons not installed yet; they follow it into
    /// the live files as they install ([`Self::turn_on_installed`]).
    pub fn replace_profile(&self, p: &Profile) -> Result<()> {
        if p.is_vanilla() {
            return Err(Error::Other(format!(
                "{VANILLA} is built in and cannot be changed"
            )));
        }
        let mut p = p.clone();
        p.addons.retain(|a| a.id != swofty_addon::CORE_ID);
        crate::write_json(&self.profile_path(&p.name), &p)?;
        if p.name != self.active_profile() {
            return Ok(());
        }
        self.save_enabled(self.installed_of(&p))?;
        self.write_options(&p)
    }

    /// Keeps `value` as the launcher state of `addon` in the profile `name`.
    pub fn set_state(&self, name: &str, addon: &str, value: Value) -> Result<()> {
        let _held = super::enabled_lock();
        let mut p = self.profile(name)?;
        p.set_state(addon, value)?;
        crate::write_json(&self.profile_path(name), &p)
    }

    /// Turns on `id`, just installed, in the live files: where the active profile lists it, after the addons it has
    /// before it, else last; with the option values the profile keeps for it while it has none of its own.
    pub(super) fn turn_on_installed(&self, id: &str) -> Result<()> {
        // Read without making the default profile, which a store gets at its first look at its profiles.
        let saved = crate::read_json::<Active>(&self.active_path())
            .ok()
            .and_then(|a| self.saved_profile(&a.active).ok());
        if let Some(values) = saved
            .as_ref()
            .and_then(|p| p.options.get(id))
            .filter(|o| !o.is_empty())
        {
            let path = self.addon_data_dir(id).join(OPTIONS_FILE);
            let _held = options_lock();
            if !path.exists() {
                let values: Map<String, Value> = values.clone().into_iter().collect();
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).map_err(io_err(dir))?;
                }
                crate::write_json_shared(&path, &Value::Object(values))?;
            }
        }
        let _held = super::enabled_lock();
        let mut ids = self.enabled();
        if ids.iter().any(|i| i == id) {
            return Ok(());
        }
        let at = saved.map_or(ids.len(), |p| place(&p, &ids, id));
        ids.insert(at, id.to_owned());
        self.save_enabled(ids)
    }

    /// Makes the room profile `name` ([`crate::online::multiplayer::matching::is_room_profile`], kept out of the
    /// Library's list) the active one with exactly the installed addons `ids` on, in that order, and the option
    /// values of the profile active before: the room's addons for a multiplayer session, every other addon off.
    /// Gives the player's own profile, to switch back to after the session, and keeps its name in the room profile
    /// (`back_to`): when a room profile is active already, as after a session the launcher didn't see end, the name
    /// it kept ([`Store::back_from_room`]).
    pub fn play_room_profile(&self, name: &str, ids: &[String]) -> Result<String> {
        if !crate::online::multiplayer::matching::is_room_profile(name) {
            return Err(Error::Other(format!("{name} isn't a room profile")));
        }
        let from = self.active_profile();
        let back = match crate::online::multiplayer::matching::is_room_profile(&from) {
            true => self.back_from_room(&from),
            false => from.clone(),
        };
        let mut p = empty(name);
        p.options = self.profile(&from)?.options;
        p.addons = ids.iter().map(|id| on(id)).collect();
        p.unknown.insert(BACK_TO.to_owned(), Value::String(back.clone()));
        let dir = self.profiles_dir();
        std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
        crate::write_json(&self.profile_path(name), &p)?;
        if from == name {
            self.save_enabled(self.installed_of(&p))?;
        } else {
            self.switch_profile(name)?;
        }
        Ok(back)
    }

    /// The player's own profile to go back to from the room profile `room`: the one it keeps as `back_to` while that
    /// profile is still there, else the default profile, else the first of the player's profiles, else vanilla.
    pub fn back_from_room(&self, room: &str) -> String {
        let names = self.profile_names().unwrap_or_default();
        let own = |n: &&String| !crate::online::multiplayer::matching::is_room_profile(n);
        self.saved_profile(room)
            .ok()
            .and_then(|p| p.unknown.get(BACK_TO).and_then(Value::as_str).map(str::to_owned))
            .filter(|n| names.contains(n) && own(&n))
            .or_else(|| names.iter().find(|n| *n == DEFAULT_PROFILE).cloned())
            .or_else(|| names.iter().filter(own).find(|n| *n != VANILLA).cloned())
            .unwrap_or_else(|| VANILLA.to_owned())
    }

    /// Refuses a name that isn't a valid new profile name or that another profile holds, in any case, since
    /// Windows ignores case in file names.
    fn check_new_name(&self, name: &str) -> Result<()> {
        if profile::reads_as_flag(name) {
            return Err(Error::Other(format!(
                "{name:?} starts with -; start the profile name with a letter, digit or _"
            )));
        }
        if !profile::valid_name(name) {
            return Err(Error::Other(format!(
                "{name:?} is not a valid profile name (letters, digits, - and _)"
            )));
        }
        if let Some(taken) = self
            .profile_names()?
            .iter()
            .find(|n| n.eq_ignore_ascii_case(name))
        {
            return Err(Error::Other(format!("a profile named {taken} already exists")));
        }
        Ok(())
    }

    /// Makes the profile `name`: a copy of `from`, or with no addon on.
    pub fn create_profile(&self, name: &str, from: Option<&str>) -> Result<Profile> {
        self.check_new_name(name)?;
        let mut p = match from {
            Some(src) => self.profile(src)?,
            None => empty(name),
        };
        p.name = name.to_owned();
        p.share = None;
        if p.is_vanilla() {
            p = empty(name);
        }
        crate::write_json(&self.profile_path(name), &p)?;
        Ok(p)
    }

    /// Gives the profile `from` the name `to`, keeping it active when it was.
    pub fn rename_profile(&self, from: &str, to: &str) -> Result<()> {
        if from == VANILLA {
            return Err(Error::Other(format!("the {VANILLA} profile cannot be renamed")));
        }
        if from == to {
            return Ok(());
        }
        if !from.eq_ignore_ascii_case(to) {
            self.check_new_name(to)?;
        } else if !profile::valid_new_name(to) {
            return Err(Error::Other(format!(
                "{to:?} is not a valid profile name (letters, digits, - and _)"
            )));
        }
        let active = self.active_profile() == from;
        let mut p = self.profile(from)?;
        p.name = to.to_owned();
        let staged = self.profiles_dir().join(format!(".renaming-{to}.json"));
        crate::write_json(&staged, &p)?;
        let old = self.profile_path(from);
        std::fs::remove_file(&old).map_err(io_err(&old))?;
        let new = self.profile_path(to);
        std::fs::rename(&staged, &new).map_err(io_err(&new))?;
        if active {
            self.write_active(to)?;
        }
        Ok(())
    }

    /// What deleting `name` would do, or why it can't be deleted.
    pub fn plan_profile_deletion(&self, name: &str) -> Result<Deletion> {
        if name == VANILLA {
            return Err(Error::Other(format!(
                "the {VANILLA} profile is built in and cannot be deleted"
            )));
        }
        let names = self.profile_names()?;
        if !names.iter().any(|n| n == name) {
            return Err(Error::Other(format!("no profile named {name}")));
        }
        let others: Vec<&String> = names.iter().filter(|n| *n != VANILLA && *n != name).collect();
        let Some(first) = others.first() else {
            return Err(Error::Other(format!(
                "{name} is the only profile; create another profile before deleting it"
            )));
        };
        let switch_to = (self.active_profile() == name).then(|| {
            others
                .iter()
                .find(|n| n.as_str() == DEFAULT_PROFILE)
                .unwrap_or(first)
                .to_string()
        });
        Ok(Deletion {
            name: name.to_owned(),
            switch_to,
            saves: false,
            paths: vec![self.profile_path(name)],
        })
    }

    /// Deletes the profile `name`, switching to another first when it is the active one.
    pub fn delete_profile(&self, name: &str) -> Result<Deletion> {
        let plan = self.plan_profile_deletion(name)?;
        if let Some(to) = &plan.switch_to {
            self.switch_profile(to)?;
        }
        let path = self.profile_path(name);
        std::fs::remove_file(&path).map_err(io_err(&path))?;
        Ok(plan)
    }

    /// Takes the addon `id` out of every profile, with its option values.
    pub(super) fn forget_in_profiles(&self, id: &str) -> Result<()> {
        if !self.profiles_dir().is_dir() {
            return Ok(());
        }
        for name in self.profile_names()? {
            if name == VANILLA {
                continue;
            }
            let mut p = self.saved_profile(&name)?;
            let before = (p.addons.len(), p.options.len());
            p.addons.retain(|a| a.id != id);
            p.options.remove(id);
            if before != (p.addons.len(), p.options.len()) {
                crate::write_json(&self.profile_path(&name), &p)?;
            }
        }
        Ok(())
    }

    /// Turns the addon `id` off in every profile, as a new install of it would be.
    pub(super) fn turn_off_everywhere(&self, id: &str) -> Result<()> {
        if self.enabled().iter().any(|i| i == id) {
            self.set_enabled(id, false)?;
        }
        if !self.profiles_dir().is_dir() {
            return Ok(());
        }
        for name in self.profile_names()? {
            if name == VANILLA {
                continue;
            }
            let mut p = self.saved_profile(&name)?;
            let mut changed = false;
            for a in p.addons.iter_mut().filter(|a| a.id == id && a.enabled) {
                a.enabled = false;
                changed = true;
            }
            if changed {
                crate::write_json(&self.profile_path(&name), &p)?;
            }
        }
        Ok(())
    }

    pub fn folders_path(&self) -> PathBuf {
        self.dir.join(crate::profile::folders::FILE)
    }

    /// The Library's folders for the game's addons.
    pub fn folders(&self) -> crate::profile::folders::Folders {
        match crate::load_json(&self.folders_path()) {
            Ok(crate::Loaded::Found(f)) => f,
            _ => Default::default(),
        }
    }

    pub fn save_folders(&self, folders: &crate::profile::folders::Folders) -> Result<()> {
        std::fs::create_dir_all(&self.dir).map_err(io_err(&self.dir))?;
        crate::write_json(&self.folders_path(), folders)
    }
}

fn on(id: &str) -> ProfileAddon {
    ProfileAddon {
        id: id.to_owned(),
        enabled: true,
        unknown: BTreeMap::new(),
    }
}
