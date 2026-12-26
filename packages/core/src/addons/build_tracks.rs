use std::collections::BTreeMap;
use std::sync::Mutex;

use swofty_addon::launcher::ProfileTracks;

use crate::Result;

/// What one build tells its hooks about the profile's tracks: its last build's, or the ones it made itself once it
/// has them.
#[derive(Default)]
pub struct BuildTracks {
    made: Option<ProfileTracks>,
    told: Mutex<BTreeMap<String, ProfileTracks>>,
}

impl BuildTracks {
    /// Tells every hook that asks from now on of `made`, the tracks the build has.
    pub fn of(made: ProfileTracks) -> Self {
        Self {
            made: Some(made),
            told: Mutex::default(),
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

    fn told(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, ProfileTracks>> {
        self.told.lock().unwrap_or_else(|e| e.into_inner())
    }
}
