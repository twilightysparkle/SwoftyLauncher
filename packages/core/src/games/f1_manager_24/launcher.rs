//! Launcher addons for F1 Manager 2024: F1 25's programs, pages and host calls over this game's store.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::UNIX_EPOCH;

use serde_json::Value;
use swofty_addon::game::F1_MANAGER_24;
use swofty_addon::launcher::{GameFiles, GameStatus, ProfileTrack, ProfileTracks};

use super::addons::Store;
use super::build::{Built, SAVED_FILE, build_dir};
use super::{native, play, saves};
use crate::addons::helper::Helpers;
use crate::addons::home::Home;
use crate::addons::registry::Registry;
use crate::manifest::AddonManifest;
use crate::profile::Profile;
use crate::{Error, Result};

static HELPERS: LazyLock<Helpers> = LazyLock::new(Helpers::default);

/// Stops the program of the addon `id`, which starts again the next time it is asked for.
pub fn forget(id: &str) {
    HELPERS.forget(id);
}

impl Home for Store {
    fn game_id(&self) -> &'static str {
        F1_MANAGER_24.id
    }

    fn root(&self) -> &Path {
        self.data()
    }

    fn addons_dir(&self) -> PathBuf {
        Store::addons_dir(self)
    }

    fn addon_data_dir(&self, id: &str) -> PathBuf {
        Store::addon_data_dir(self, id)
    }

    fn addon_cache_dir(&self, id: &str) -> PathBuf {
        self.dir.join("cache").join("addons").join(id)
    }

    fn addons(&self) -> Result<BTreeMap<String, AddonManifest>> {
        Ok(self
            .read()
            .0
            .into_iter()
            .map(|a| (a.manifest.id.clone(), a.manifest.listing()))
            .collect())
    }

    fn registry(&self) -> Result<Registry> {
        Ok(Registry::of(
            Home::addons(self)?,
            &[],
            &HELPERS,
            &Store::addons_dir(self),
        ))
    }

    fn profile(&self, name: &str) -> Result<Profile> {
        Store::profile(self, name)
    }

    fn set_state(&self, profile: &str, addon: &str, value: Value) -> Result<()> {
        Store::set_state(self, profile, addon, value)
    }

    fn set_enabled(&self, _registry: &Registry, profile: &str, id: &str, on: bool) -> Result<()> {
        if profile == self.active_profile() {
            return Store::set_enabled(self, id, on);
        }
        let mut p = Store::profile(self, profile)?;
        p.set_enabled(id, on)?;
        self.replace_profile(&p)
    }

    fn move_addon(&self, profile: &str, id: &str, delta: isize) -> Result<()> {
        let mut p = Store::profile(self, profile)?;
        p.move_addon(id, delta)?;
        self.replace_profile(&p)
    }

    fn install(&self, path: &Path, _by: &str) -> Result<AddonManifest> {
        match Store::install(self, path).into_iter().next() {
            Some(added) => added.map(|a| a.manifest.listing()),
            None => Err(Error::Other(format!("{} holds no addon", path.display()))),
        }
    }

    fn remove(&self, id: &str) -> Result<()> {
        self.uninstall(id)
    }

    fn files(&self, game_dir: Option<&Path>) -> Option<Box<dyn GameFiles>> {
        Some(Box::new(Files {
            store: Store::new(self.data()),
            game_dir: game_dir.map(Path::to_path_buf),
        }))
    }
}

/// The copy of the game Play uses, when there is one. The launcher keeps no baseline of this game's files, so none
/// of them is answered as stock or as an original.
struct Files {
    store: Store,
    game_dir: Option<PathBuf>,
}

fn unavailable() -> swofty_addon::Error {
    swofty_addon::Error::Other("the game is not available".into())
}

impl GameFiles for Files {
    // Empty without a copy, which the SDK reads as no game.
    fn build_key(&self) -> String {
        self.game_dir
            .as_ref()
            .and_then(|d| native::exe_sha256(&build_dir(self.store.data()), &native::exe(d)).ok())
            .map(|sha| sha[..12].to_owned())
            .unwrap_or_default()
    }

    fn exe_version(&self) -> Option<String> {
        crate::game_folder::exe_version::read(&native::exe(self.game_dir.as_ref()?))
    }

    fn is_stock(&self, _rel: &str) -> bool {
        false
    }

    fn original(&self, _rel: &str) -> swofty_addon::Result<PathBuf> {
        Err(unavailable())
    }

    fn original_lang(&self, _code: &str) -> swofty_addon::Result<PathBuf> {
        Err(unavailable())
    }

    fn dir(&self) -> Option<PathBuf> {
        self.game_dir.clone()
    }

    // The folder `plugins.json` names as the addon's data.
    fn addon_dir(&self, id: &str) -> Option<PathBuf> {
        Some(self.store.addon_data_dir(id))
    }

    fn status(&self) -> GameStatus {
        match play::running().first() {
            Some(game) => GameStatus {
                running: true,
                pid: Some(game.pid),
                since: game
                    .started
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs_f64()),
                session: None,
            },
            None => GameStatus::default(),
        }
    }

    fn steam_save_dir(&self) -> Option<PathBuf> {
        saves::folder_for(self.game_dir.as_deref()).filter(|d| d.is_dir())
    }

    fn save_dir(&self, _profile: &str) -> Option<PathBuf> {
        self.steam_save_dir()
    }

    // The tracks addons added to the last build, which is the active profile's.
    fn profile_tracks(&self, profile: &str) -> swofty_addon::Result<Option<ProfileTracks>> {
        let built = (profile == self.store.active_profile())
            .then(|| crate::read_json::<Built>(&build_dir(self.store.data()).join(SAVED_FILE)).ok())
            .flatten();
        Ok(Some(match built {
            Some(b) => ProfileTracks {
                built: true,
                buildhash: Some(b.hash),
                tracks: b
                    .added_tracks
                    .into_iter()
                    .map(|t| ProfileTrack {
                        code: t.enum_name,
                        stat_id: t.id.into(),
                        events: Vec::new(),
                        playable: true,
                        modded: true,
                        name: Some(t.name),
                        addon: Some(t.addon),
                    })
                    .collect(),
            },
            None => ProfileTracks::default(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::addons::registry::{Files as HostFiles, Host};

    #[test]
    fn an_update_that_adds_a_program_is_off_until_the_player_turns_it_on() {
        crate::games::f1_manager_24::native::switch_api_on_for_test();
        let base = std::env::temp_dir().join(format!("swofty-f1m-adds-program-{}", std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        let store = Store::new(&base.join("data"));
        let install = |version: &str, program: bool| {
            let src = base.join(format!("src-{version}"));
            std::fs::create_dir_all(&src).unwrap();
            let launcher = match program {
                true => r#","launcher":{"program":{"linux":"tool","windows":"tool.exe"}}"#,
                false => "",
            };
            let manifest = format!(
                r#"{{"id":"t.tool","name":"Tool","version":"{version}","compat":{{"game":"f1_manager_24"}}{launcher}}}"#
            );
            std::fs::write(src.join(crate::manifest::MANIFEST_FILE), manifest).unwrap();
            for name in ["main.js", "tool", "tool.exe"] {
                std::fs::write(src.join(name), "").unwrap();
            }
            store.install(&src).remove(0).unwrap().enabled
        };
        assert!(install("1.0.0", false));
        store
            .create_profile("Other", Some(&store.active_profile()))
            .unwrap();
        assert!(!install("1.1.0", true), "a program came with the update");
        assert!(store.enabled().is_empty());
        let other = Store::profile(&store, "Other").unwrap();
        assert!(other.addons.iter().all(|a| !a.enabled));
        store.set_enabled("t.tool", true).unwrap();
        assert!(install("1.2.0", true), "the player turned it on before");
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn a_host_answers_for_f1_manager_from_its_own_store_and_profiles() {
        crate::games::f1_manager_24::native::switch_api_on_for_test();
        let root = std::env::temp_dir().join(format!("swofty-f1m-launcher-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let store = Store::new(&root);
        let dir = store.addons_dir().join("t.tool");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(crate::manifest::MANIFEST_FILE),
            r#"{"id":"t.tool","name":"Tool","version":"1.0.0","compat":{"game":"f1_manager_24"},
              "launcher":{"program":{"linux":"tool","windows":"tool.exe"}}}"#,
        )
        .unwrap();
        for name in ["tool", "tool.exe"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        let registry = Home::registry(&store).unwrap();
        assert!(registry.get("t.tool").unwrap().plugin.is_some());

        store.set_enabled("t.tool", true).unwrap();
        let name = store.active_profile();
        let profile = Store::profile(&store, &name).unwrap();
        let home: Arc<dyn Home> = Arc::new(Store::new(&root));
        let files = home.files(None).map(HostFiles::Other);
        let host = Host::of(home, "t.tool", &profile, files).unwrap();
        let cx = host.cx();
        assert_eq!(cx.game_id(), "f1_manager_24");
        assert!(cx.profile.enabled);
        let game = cx.game.unwrap();
        assert_eq!(game.build_key(), "");
        assert_eq!(game.addon_dir("t.tool"), Some(store.addon_data_dir("t.tool")));
        assert!(!game.is_stock("x") && game.original("x").is_err());
        assert!(!game.profile_tracks(&name).unwrap().unwrap().built);

        cx.set_state(&vec!["a".to_owned()]).unwrap();
        assert_eq!(cx.state::<Vec<String>>().unwrap(), ["a"]);
        assert_eq!(cx.addons().unwrap().list().unwrap()[0].id, "t.tool");
        std::fs::remove_dir_all(&root).ok();
    }
}
