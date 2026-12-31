//! Which installed addons the play bar updates from the Addon Browser, and the versions the player
//! skipped. Every addon takes the Addon Browser's newer versions of its id except an import, which
//! keeps its own files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::Result;
use crate::manifest::AddonManifest;
use crate::store::Store;

/// The skipped Addon Browser versions, by addon id.
pub const SKIPPED_FILE: &str = "state/skipped-updates.json";

/// A published addon may still name the Simplified Importer as its creation tool.
/// Only a Browser receipt for the installed version distinguishes it from a local import.
pub fn takes_updates(store: &Store, m: &AddonManifest) -> bool {
    !crate::addons::imported::is_import(m) || super::installed_from(store, m).is_some()
}

/// The installed version to download again: `m` came from the Addon Browser and its helper program is gone.
pub fn lost_program(store: &Store, m: &AddonManifest) -> Option<semver::Version> {
    let program = m.launcher.as_ref()?.program()?;
    if store.addons_dir().join(&m.id).join(program).exists() {
        return None;
    }
    super::installed_from(store, m)?;
    Some(m.version.clone())
}

fn skipped_path(root: &Path) -> PathBuf {
    root.join(SKIPPED_FILE)
}

/// The Addon Browser version of each addon the play bar doesn't offer.
pub fn skipped(root: &Path) -> BTreeMap<String, semver::Version> {
    crate::read_json(&skipped_path(root)).unwrap_or_default()
}

/// Stops the play bar offering each addon the version given with it; a newer one is offered again.
pub fn skip(
    root: &Path,
    versions: impl IntoIterator<Item = (String, semver::Version)>,
) -> Result<BTreeMap<String, semver::Version>> {
    let mut all = skipped(root);
    all.extend(versions);
    crate::write_json_shared(&skipped_path(root), &all)?;
    Ok(all)
}

/// Clears all skipped Addon Browser versions so the play bar offers them again.
/// Returns the number of skipped versions that were cleared.
pub fn clear_skipped(root: &Path) -> Result<usize> {
    let count = skipped(root).len();
    let path = skipped_path(root);
    if count > 0 || path.exists() {
        crate::write_json_shared(&path, &BTreeMap::<String, semver::Version>::new())?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::managed::{self, testing};

    #[test]
    fn a_browser_addon_that_lost_its_program_can_be_downloaded_again() {
        let store = testing::store("lost-program");
        let release = testing::seed_with(&store, "0.7.0", ">=1.3.0", testing::Helper::Shipped);
        managed::install_again(&store, &release).unwrap();
        let m = store.addons().unwrap().remove(managed::ID).unwrap();
        let program = store.addons_dir().join(managed::ID).join(testing::PROGRAM);
        std::fs::remove_file(&program).unwrap();
        assert_eq!(lost_program(&store, &m), None, "not from the Addon Browser");

        let receipt = serde_json::json!({ "version": "0.7.0", "sha256": "00" });
        crate::write_json_shared(&store.registry_install_path(&m.id), &receipt).unwrap();
        assert_eq!(lost_program(&store, &m), Some(semver::Version::new(0, 7, 0)));

        std::fs::write(&program, b"helper").unwrap();
        assert_eq!(lost_program(&store, &m), None);
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn clear_skipped_empties_saved_versions_and_returns_count() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("swofty-clear-skipped-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();

        assert_eq!(clear_skipped(&root).unwrap(), 0);
        assert!(!skipped_path(&root).exists());

        skip(
            &root,
            [
                ("a.one".to_owned(), semver::Version::new(1, 2, 0)),
                ("b.two".to_owned(), semver::Version::new(2, 0, 1)),
            ],
        )
        .unwrap();
        assert_eq!(skipped(&root).len(), 2);

        assert_eq!(clear_skipped(&root).unwrap(), 2);
        assert!(skipped(&root).is_empty());
        assert_eq!(clear_skipped(&root).unwrap(), 0);

        std::fs::remove_dir_all(&root).ok();
    }
}
