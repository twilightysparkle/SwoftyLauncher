//! Where the Library page reads and changes the active game's addons: F1 25's store, or the own store of a game
//! the launcher runs through its `GameDef`. Both keep profiles (the addons on, their load order and their option
//! values) and the Library's folders.

use std::path::PathBuf;

use swofty_core::games::Addons;
use swofty_core::profile::Profile;
use swofty_core::profile::folders::Folders;
use swofty_core::store::{ProfileDeletion, Store};

#[derive(Clone)]
pub(crate) enum GameStore {
    F1(Store),
    Side {
        addons: &'static dyn Addons,
        root: PathBuf,
    },
}

impl GameStore {
    pub(crate) fn is_side(&self) -> bool {
        matches!(self, Self::Side { .. })
    }

    pub(crate) fn addons_dir(&self) -> PathBuf {
        match self {
            Self::F1(store) => store.addons_dir(),
            Self::Side { addons, root } => addons.addons_dir(root),
        }
    }

    pub(crate) fn folders(&self) -> Folders {
        match self {
            Self::F1(store) => store.folders(),
            Self::Side { addons, root } => addons.folders(root),
        }
    }

    pub(crate) fn save_folders(&self, folders: &Folders) -> swofty_core::Result<()> {
        match self {
            Self::F1(store) => store.save_folders(folders),
            Self::Side { addons, root } => addons.save_folders(root, folders),
        }
    }

    pub(crate) fn profile(&self, name: &str) -> swofty_core::Result<Profile> {
        match self {
            Self::F1(store) => store.profile(name),
            Self::Side { addons, root } => addons.profile(root, name),
        }
    }

    /// Changes the profile `name` with `f` and writes all of it, active or not: a side game saves only its active
    /// profile's load order with [`Self::update_profile`], and keeps the active one's option values in the live files.
    pub(crate) fn replace_profile<T>(
        &self,
        name: &str,
        f: impl FnOnce(&mut Profile) -> swofty_core::Result<T>,
    ) -> swofty_core::Result<T> {
        match self {
            Self::F1(store) => store.update_profile(name, f),
            Self::Side { addons, root } => {
                let mut p = addons.profile(root, name)?;
                let out = f(&mut p)?;
                addons.replace_profile(root, &p)?;
                Ok(out)
            }
        }
    }

    /// Changes the profile `name` with `f` and saves it.
    pub(crate) fn update_profile<T>(
        &self,
        name: &str,
        f: impl FnOnce(&mut Profile) -> swofty_core::Result<T>,
    ) -> swofty_core::Result<T> {
        match self {
            Self::F1(store) => store.update_profile(name, f),
            Self::Side { addons, root } => {
                let mut p = addons.profile(root, name)?;
                let out = f(&mut p)?;
                addons.save_profile(root, &p)?;
                Ok(out)
            }
        }
    }

    pub(crate) fn set_active_profile(&self, name: &str) -> swofty_core::Result<()> {
        match self {
            Self::F1(store) => store.set_active_profile(name),
            Self::Side { addons, root } => addons.switch_profile(root, name),
        }
    }

    /// Makes the profile `name`, a copy of `from` or with no addon on.
    pub(crate) fn create_profile(&self, name: &str, from: Option<&str>) -> swofty_core::Result<()> {
        match self {
            Self::F1(store) => store.create_profile(name, from).map(drop),
            Self::Side { addons, root } => addons.create_profile(root, name, from),
        }
    }

    pub(crate) fn rename_profile(&self, from: &str, to: &str) -> swofty_core::Result<()> {
        match self {
            Self::F1(store) => store.rename_profile(from, to).map(drop),
            Self::Side { addons, root } => addons.rename_profile(root, from, to),
        }
    }

    pub(crate) fn plan_profile_deletion(&self, name: &str) -> swofty_core::Result<ProfileDeletion> {
        match self {
            Self::F1(store) => store.plan_profile_deletion(name),
            Self::Side { addons, root } => addons.plan_profile_deletion(root, name),
        }
    }

    /// Deletes the profile `name` made a moment ago, unless careers are saved under its name. Whether it was deleted.
    pub(crate) fn delete_new_profile(&self, name: &str) -> swofty_core::Result<bool> {
        match self {
            Self::F1(store) => store.delete_new_profile(name),
            Self::Side { addons, root } => addons.delete_profile(root, name).map(|_| true),
        }
    }

    pub(crate) fn delete_profile(&self, name: &str) -> swofty_core::Result<ProfileDeletion> {
        match self {
            Self::F1(store) => store.delete_profile(name),
            Self::Side { addons, root } => addons.delete_profile(root, name),
        }
    }

    /// Deletes the addon `id` and takes it out of every profile.
    pub(crate) fn remove_addon(&self, id: &str) -> swofty_core::Result<()> {
        match self {
            Self::F1(store) => store.remove_addon(id),
            Self::Side { addons, root } => addons.uninstall(root, id),
        }
    }
}
