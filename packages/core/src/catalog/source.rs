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
