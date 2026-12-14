//! The Overcooked 2 addon store: `<data>/games/overcooked_2/addons/<id>/`, the ones on in `enabled.json`, each
//! addon's own data folder, and installs from a file, a folder or the Addon Browser, through the games' shared
//! [`crate::games::store`].

use std::path::Path;

use swofty_addon::game::{GameInfo, OVERCOOKED_2};

use super::manifest::Manifest;
use crate::Result;
use crate::games::store::{self, Shelved};
use crate::manifest::AddonManifest;

pub use crate::games::store::{
    ADDON_DATA_DIR, ADDONS_DIR, CATALOG_FILE, DOWNLOADS_DIR, ENABLED_FILE, SESSIONS_DIR,
};

pub const GAME_DIR: &str = "games/overcooked_2";

/// One installed addon with its manifest, as the session and the launcher read it.
pub type Stored = store::Stored<Manifest>;

/// The Overcooked 2 folder of the data folder.
pub type Store = store::Store<Manifest>;

impl Shelved for Manifest {
    const GAME: &'static GameInfo = &OVERCOOKED_2;
    const LOADS_IN_PLACE: bool = true;

    fn load(dir: &Path) -> Result<Self> {
        Manifest::load(dir)
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn version(&self) -> &semver::Version {
        &self.version
    }

    fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }

    fn missing(&self, dir: &Path) -> Vec<&str> {
        Manifest::missing(self, dir)
    }

    fn listing(&self) -> AddonManifest {
        Manifest::listing(self)
    }

    fn level_content(&self) -> bool {
        self.level_content
    }
}
