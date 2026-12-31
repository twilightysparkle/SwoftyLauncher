use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use swofty_addon::launcher::ProfileTracks;

use crate::Result;
use crate::manifest::AddonManifest;

type Addons = Arc<BTreeMap<String, AddonManifest>>;

/// What one build tells its hooks about the profile's tracks: its last build's, or the ones it made itself once it
/// has them. It also keeps the installed addons its hooks ask for, which take a read of every addon's folder.
#[derive(Default)]
pub struct BuildTracks {
    made: Option<ProfileTracks>,
    told: Mutex<BTreeMap<String, ProfileTracks>>,
    installed: Mutex<Option<Addons>>,
}

impl BuildTracks {
    /// Tells every hook that asks from now on of `made`, the tracks the build has.
    pub fn of(made: ProfileTracks) -> Self {
        Self {
            made: Some(made),
            ..Self::default()
        }
    }

    /// The answer to `addon`'s hook, with `last` reading the profile's last build.
    pub fn answer(&self, addon: &str, last: impl FnOnce() -> Result<ProfileTracks>) -> Result<ProfileTracks> {
        let answer = match &self.made {
            Some(tracks) => tracks.clone(),
            None => last()?,
        };
        self.told().insert(addon.to_owned(), answer.clone());
        Ok(answer)
    }

    /// Whether any hook asked.
    pub fn asked(&self) -> bool {
        !self.told().is_empty()
    }

    /// The addons whose hooks were told of other tracks than `made`.
    pub fn told_others(&self, made: &ProfileTracks) -> Vec<String> {
        self.told()
            .iter()
            .filter(|(_, told)| told.tracks != made.tracks)
            .map(|(addon, _)| addon.clone())
            .collect()
    }

    /// The installed addons, which `read` reads for the first hook that asks.
    pub fn installed(
        &self,
        read: impl FnOnce() -> Result<BTreeMap<String, AddonManifest>>,
    ) -> Result<Addons> {
        let mut kept = self.installed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(addons) = &*kept {
            return Ok(addons.clone());
        }
        let addons = Arc::new(read()?);
        *kept = Some(addons.clone());
        Ok(addons)
    }

    /// Has the next hook that asks read the installed addons again: a hook installed or removed one.
    pub fn forget_installed(&self) {
        *self.installed.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn told(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, ProfileTracks>> {
        self.told.lock().unwrap_or_else(|e| e.into_inner())
    }
}
