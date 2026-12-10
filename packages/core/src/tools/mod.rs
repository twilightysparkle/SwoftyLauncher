//! Standalone desktop Tools, their managed packages and generated game content.

pub(crate) mod archive;
pub mod catalog;
pub mod content;
pub mod online;
mod packages;

pub use packages::{Manifest, Permissions, Platform, Tool, Tools};

use std::fs::{self, File, OpenOptions};
use std::path::Path;

use crate::{Error, Result, io_err};

pub const IPC_VERSION: u32 = 1;
pub const MANIFEST: &str = "swofty-tool.json";
pub const MAX_ARCHIVE: u64 = 2 * 1024 * 1024 * 1024;

pub fn nonce() -> Result<String> {
    use aws_lc_rs::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| invalid("could not generate a Tool session key"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub(super) fn invalid(message: impl Into<String>) -> Error {
    Error::Other(message.into())
}

fn lock(path: &Path, message: &str) -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(io_err(path))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => Err(invalid(message)),
        Err(fs::TryLockError::Error(e)) => Err(io_err(path)(e)),
    }
}

fn valid_id(id: &str) -> bool {
    id.len() <= 96 && crate::manifest::valid_id(id) && id.split('.').all(archive::safe_component)
}

struct Stage(std::path::PathBuf);

impl Stage {
    fn create(parent: &Path) -> Result<Self> {
        fs::create_dir_all(parent).map_err(io_err(parent))?;
        let path = parent.join(format!(".staging-{}", nonce()?));
        fs::create_dir(&path).map_err(io_err(&path))?;
        Ok(Self(path))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn package(path: &Path, version: &str, extra: Option<&str>) {
        let platform = Platform::current().unwrap();
        let manifest = serde_json::json!({
            "schema_version": 1, "ipc_version": 1, "id": "test.paint", "version": version,
            "name": "Paint", "publisher": "Test Studio", "description": "Paint editor",
            "entrypoints": {serde_json::to_value(platform).unwrap().as_str().unwrap(): "paint.exe"}
        });
        let mut out = zip::ZipWriter::new(File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        out.start_file(MANIFEST, options).unwrap();
        out.write_all(&serde_json::to_vec(&manifest).unwrap()).unwrap();
        out.start_file("paint.exe", options).unwrap();
        out.write_all(version.as_bytes()).unwrap();
        if let Some(path) = extra {
            out.start_file(path, options).unwrap();
            out.write_all(b"outside").unwrap();
        }
        out.finish().unwrap();
    }

    #[test]
    fn installs_updates_and_removes_without_replacing_a_working_tool_on_failure() {
        if Platform::current().is_none() {
            return;
        }
        let stage = Stage::create(&std::env::temp_dir()).unwrap();
        let root = &stage.0;
        let tools = Tools::new(root);
        let archive = root.join("paint.swoftytool");
        package(&archive, "1.0.0", None);
        tools.install(&archive).unwrap();
        let (_, exe, lock) = tools.open("test.paint").unwrap();
        assert_eq!(fs::read_to_string(exe).unwrap(), "1.0.0");
        let workspace = tools.workspace("test.paint").unwrap();
        fs::create_dir_all(&workspace).unwrap();
        fs::write(workspace.join("project"), "keep me").unwrap();

        package(&archive, "2.0.0", None);
        assert!(tools.install(&archive).is_err());
        assert!(tools.remove("test.paint").is_err());
        drop(lock);

        for invalid in ["../escaped", "Paint.exe", "tools/COM1.txt"] {
            package(&archive, "2.0.0", Some(invalid));
            assert!(tools.install(&archive).is_err(), "{invalid}");
            assert_eq!(tools.list().unwrap()[0].manifest.version.to_string(), "1.0.0");
        }
        package(&archive, "2.0.0", None);
        assert_eq!(
            tools.install(&archive).unwrap().manifest.version.to_string(),
            "2.0.0"
        );
        tools.remove("test.paint").unwrap();
        assert!(tools.list().unwrap().is_empty());
        assert_eq!(fs::read_to_string(workspace.join("project")).unwrap(), "keep me");
    }

    #[test]
    fn scoped_launch_requires_the_originating_run_to_hold_the_lease() {
        let stage = Stage::create(&std::env::temp_dir()).unwrap();
        let job = nonce().unwrap();
        assert!(!content::LaunchLease::active(&stage.0, &job));
        let owner = content::LaunchLease::create(&stage.0, &job).unwrap();
        assert!(content::LaunchLease::active(&stage.0, &job));
        drop(owner);
        assert!(!content::LaunchLease::active(&stage.0, &job));
    }

    #[test]
    fn platform_names_match_the_package_and_ipc_reference() {
        for (platform, name) in [
            (Platform::LinuxX86_64, "linux-x86_64"),
            (Platform::LinuxAarch64, "linux-aarch64"),
            (Platform::WindowsX86_64, "windows-x86_64"),
            (Platform::WindowsAarch64, "windows-aarch64"),
        ] {
            assert_eq!(serde_json::to_value(platform).unwrap(), name);
            assert_eq!(
                serde_json::from_value::<Platform>(serde_json::json!(name)).unwrap(),
                platform
            );
        }
    }

    #[test]
    fn published_catalog_matches_the_installer_contract() {
        let embedded = include_bytes!("../../../../docs/public/standalone-tools/v1.json");
        assert!(catalog::Catalog::parse(embedded).is_ok());
    }
}
