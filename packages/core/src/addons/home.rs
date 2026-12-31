//! What launcher addons run against: the store of one game, with its addons, profiles and game files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use swofty_addon::launcher::GameFiles;

use crate::Result;
use crate::addons::registry::Registry;
use crate::manifest::AddonManifest;
use crate::profile::Profile;
use crate::store::Store;

pub trait Home: Send + Sync {
    fn game_id(&self) -> &'static str;
    /// The launcher's data folder, which the signed in account is read from.
    fn root(&self) -> &Path;
    fn addons_dir(&self) -> PathBuf;
    fn addon_data_dir(&self, id: &str) -> PathBuf;
    fn addon_cache_dir(&self, id: &str) -> PathBuf;
    fn addons(&self) -> Result<BTreeMap<String, AddonManifest>>;
    fn registry(&self) -> Result<Registry>;
    fn profile(&self, name: &str) -> Result<Profile>;
    fn set_state(&self, profile: &str, addon: &str, value: Value) -> Result<()>;
    fn set_enabled(&self, registry: &Registry, profile: &str, id: &str, on: bool) -> Result<()>;
    fn move_addon(&self, profile: &str, id: &str, delta: isize) -> Result<()>;
    /// Installs the addon at `path` for the addon `by`.
    fn install(&self, path: &Path, by: &str) -> Result<AddonManifest>;
    fn remove(&self, id: &str) -> Result<()>;

    /// The game files of the copy in `game_dir`, for a game whose host is made from this home alone. F1 25's are
    /// made from the detected game instead ([`crate::addons::registry::Host::new`]).
    fn files(&self, _game_dir: Option<&Path>) -> Option<Box<dyn GameFiles>> {
        None
    }
}

impl Home for Store {
    fn game_id(&self) -> &'static str {
        swofty_addon::game::F1_25.id
    }

    fn root(&self) -> &Path {
        &self.root
    }

    fn addons_dir(&self) -> PathBuf {
        Store::addons_dir(self)
    }

    fn addon_data_dir(&self, id: &str) -> PathBuf {
        Store::addon_data_dir(self, id)
    }

    fn addon_cache_dir(&self, id: &str) -> PathBuf {
        Store::addon_cache_dir(self, id)
    }

    fn addons(&self) -> Result<BTreeMap<String, AddonManifest>> {
        Store::addons(self)
    }

    fn registry(&self) -> Result<Registry> {
        Store::registry(self)
    }

    fn profile(&self, name: &str) -> Result<Profile> {
        Store::profile(self, name)
    }

    fn set_state(&self, profile: &str, addon: &str, value: Value) -> Result<()> {
        self.update_profile(profile, |p| p.set_state(addon, value))
    }

    fn set_enabled(&self, registry: &Registry, profile: &str, id: &str, on: bool) -> Result<()> {
        self.update_profile(profile, |p| registry.set_enabled(p, id, on))
    }

    fn move_addon(&self, profile: &str, id: &str, delta: isize) -> Result<()> {
        self.update_profile(profile, |p| p.move_addon(id, delta))
    }

    fn install(&self, path: &Path, by: &str) -> Result<AddonManifest> {
        self.install_addon_by(path, by)
    }

    fn remove(&self, id: &str) -> Result<()> {
        self.remove_addon(id)
    }
}
