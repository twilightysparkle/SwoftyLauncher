//! Explicit cleanup of disposable build output, while no session owns it.

use std::path::Path;

use crate::game_folder::{journal::Journal, recovery::SessionLock};
use crate::{Error, Result, io_err};

/// Shared by builders, exclusive during cleanup. Kept outside the cache so
/// clearing output never replaces a lock another builder is waiting on.
pub(crate) fn build_guard(data: &Path) -> Result<std::fs::File> {
    let file = guard_file(data)?;
    file.lock_shared().map_err(io_err(data))?;
    Ok(file)
}

fn guard_file(data: &Path) -> Result<std::fs::File> {
    let dir = data.join("state");
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    let path = dir.join("cache.lock");
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(io_err(&path))
}

/// Whether mods may still be applied to the game folder: a journal is open, or a damaged or unreadable one was
/// set aside and no restore has answered for it yet. The temporary file of a journal write that stopped says
/// neither.
/// A journal of a copy that is gone for now doesn't count: its rollback takes the originals from the backups,
/// never from the cache.
pub fn applied(data: &Path) -> Result<bool> {
    let journals = Journal::dir(data);
    if !journals.try_exists().map_err(io_err(&journals))? {
        return Ok(false);
    }
    for entry in std::fs::read_dir(&journals).map_err(io_err(&journals))? {
        let path = entry.map_err(io_err(&journals))?.path();
        // What `Journal::open` reads.
        if path.extension().is_some_and(|x| x == "json")
            && !crate::read_json::<Journal>(&path).is_ok_and(|j| j.out_of_reach())
        {
            return Ok(true);
        }
    }
    Journal::any_damaged(data)
}

/// Clear generated files after the game folder has been restored. Backups,
/// saves, installed addons and addon data all live outside this directory.
pub fn clear(data: &Path) -> Result<u64> {
    let _session = SessionLock::try_acquire(data)?.ok_or_else(|| {
        Error::Other("Close the game and wait for builds to finish before clearing the cache".into())
    })?;
    if !crate::platform::process::game_processes().is_empty() {
        return Err(Error::Other("Close F1 25 before clearing the cache".into()));
    }
    if applied(data)? {
        return Err(Error::Other(
            "Restore the game folder before clearing the cache: applied mods may still use these files"
                .into(),
        ));
    }
    let _cache = guard_file(data)?;
    _cache
        .try_lock()
        .map_err(|e| Error::Other(format!("Cannot clear the cache while a profile is building: {e}")))?;
    let cache = data.join("cache");
    if !cache.try_exists().map_err(io_err(&cache))? {
        return Ok(0);
    }
    // Never traverse a replaced cache root or an overlay profile junction.
    refuse_link(&cache)?;
    let overlays = cache.join("overlay");
    let mut locks = Vec::new();
    if overlays.exists() {
        refuse_link(&overlays)?;
        for profile in std::fs::read_dir(&overlays).map_err(io_err(&overlays))? {
            let profile = profile.map_err(io_err(&overlays))?.path();
            refuse_link(&profile)?;
            if !profile.is_dir() {
                continue;
            }
            let path = profile.join("build.lock");
            let file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
                .map_err(io_err(&path))?;
            file.try_lock().map_err(|e| {
                Error::Other(format!("Cannot clear the cache while a profile is building: {e}"))
            })?;
            locks.push(file);
        }
    }
    let before = crate::data::space::dir_size(&cache);
    for entry in std::fs::read_dir(&cache).map_err(io_err(&cache))? {
        let path = entry.map_err(io_err(&cache))?.path();
        if path == overlays {
            for profile in std::fs::read_dir(&overlays).map_err(io_err(&overlays))? {
                let profile = profile.map_err(io_err(&overlays))?.path();
                if profile.is_dir() {
                    for build in std::fs::read_dir(&profile).map_err(io_err(&profile))? {
                        let path = build.map_err(io_err(&profile))?.path();
                        if path.file_name().is_some_and(|n| n != "build.lock") {
                            remove(&path)?;
                        }
                    }
                } else {
                    remove(&profile)?;
                }
            }
        } else {
            remove(&path)?;
        }
    }
    Ok(before.saturating_sub(crate::data::space::dir_size(&cache)))
}

fn refuse_link(path: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(path).map_err(io_err(path))?;
    #[cfg(windows)]
    let linked = {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let linked = meta.file_type().is_symlink();
    if linked {
        return Err(Error::Other(format!(
            "Refusing to clear linked cache directory {}",
            path.display()
        )));
    }
    Ok(())
}

fn remove(path: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(path).map_err(io_err(path))?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        std::fs::remove_dir_all(path).map_err(io_err(path))
    } else {
        std::fs::remove_file(path).map_err(io_err(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("swofty-clear-cache-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn clears_generated_files_but_keeps_user_data_and_profile_locks() {
        let root = scratch("clear");
        for dir in [
            "cache/archives",
            "cache/overlay/default/build",
            "addons",
            "baseline",
            "saves",
            "addon-data",
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join("file"), [0; 10]).unwrap();
        }
        assert_eq!(clear(&root).unwrap(), 20);
        assert!(root.join("cache/overlay/default/build.lock").exists());
        assert!(!root.join("cache/overlay/default/build").exists());
        for dir in ["addons", "baseline", "saves", "addon-data"] {
            assert!(root.join(dir).join("file").exists());
        }
        assert_eq!(clear(&root).unwrap(), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_live_sessions_and_applied_mods_before_removing_anything() {
        let root = scratch("locked");
        std::fs::create_dir_all(root.join("cache")).unwrap();
        std::fs::write(root.join("cache/file"), b"keep").unwrap();
        let lock = SessionLock::try_acquire(&root).unwrap().unwrap();
        assert!(clear(&root).is_err());
        drop(lock);
        let journal = Journal::create(&root, "default", "test", false).unwrap();
        assert!(
            clear(&root)
                .unwrap_err()
                .to_string()
                .contains("Restore the game folder")
        );
        assert_eq!(std::fs::read(root.join("cache/file")).unwrap(), b"keep");
        journal.close().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tmp_leftovers_clear_and_a_damaged_copy_does_not() {
        let root = scratch("leftover");
        std::fs::create_dir_all(root.join("cache")).unwrap();
        std::fs::write(root.join("cache/file"), [0; 10]).unwrap();
        let journals = Journal::dir(&root);
        std::fs::create_dir_all(&journals).unwrap();
        for name in [
            "18f06e2befb8e074-19412.json.tmp",
            "18f3d667f88ad638-15500.json.tmp",
        ] {
            std::fs::write(journals.join(name), b"{ \"schema_version\": 1, ").unwrap();
        }
        for damaged in ["a.json.corrupt-1", "b.json.unreadable-1"] {
            std::fs::write(journals.join(damaged), b"").unwrap();
            assert!(applied(&root).unwrap(), "{damaged}");
            assert!(clear(&root).is_err(), "{damaged}");
            std::fs::remove_file(journals.join(damaged)).unwrap();
        }
        assert!(!applied(&root).unwrap());
        assert_eq!(clear(&root).unwrap(), 10);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_a_profile_build_and_damaged_journal() {
        let root = scratch("build");
        let profile = root.join("cache/overlay/default");
        std::fs::create_dir_all(&profile).unwrap();
        let guard = build_guard(&root).unwrap();
        assert!(clear(&root).is_err());
        drop(guard);
        let lock = std::fs::File::create(profile.join("build.lock")).unwrap();
        lock.lock().unwrap();
        assert!(clear(&root).is_err());
        drop(lock);
        let journals = Journal::dir(&root);
        std::fs::create_dir_all(&journals).unwrap();
        std::fs::write(journals.join("damaged.json"), b"broken").unwrap();
        assert!(clear(&root).is_err());
        assert!(journals.join("damaged.json").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn refuses_a_cache_junction_and_keeps_its_target() {
        let root = scratch("junction");
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("file"), b"keep").unwrap();
        let link = root.join("cache");
        assert!(
            std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(&outside)
                .output()
                .unwrap()
                .status
                .success()
        );
        assert!(clear(&root).is_err());
        assert_eq!(std::fs::read(outside.join("file")).unwrap(), b"keep");
        std::fs::remove_dir(link).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn clearing_a_nested_junction_does_not_count_or_delete_its_target() {
        let root = scratch("nested-junction");
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("file"), b"keep").unwrap();
        let generated = root.join("cache").join("archives");
        std::fs::create_dir_all(&generated).unwrap();
        std::fs::write(generated.join("file"), b"generated").unwrap();
        let link = generated.join("external");
        assert!(
            std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(&outside)
                .output()
                .unwrap()
                .status
                .success()
        );
        assert_eq!(crate::data::space::dir_size(&root.join("cache")), 9);
        assert_eq!(clear(&root).unwrap(), 9);
        assert_eq!(std::fs::read(outside.join("file")).unwrap(), b"keep");
        std::fs::remove_dir_all(root).unwrap();
    }
}
