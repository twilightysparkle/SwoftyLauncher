use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use semver::Version;
use serde::{Deserialize, Serialize};

use super::{IPC_VERSION, MANIFEST, Stage, archive, invalid, lock, nonce, valid_id};
use crate::{Result, io_err};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    #[serde(rename = "linux-x86_64")]
    LinuxX86_64,
    LinuxAarch64,
    #[serde(rename = "windows-x86_64")]
    WindowsX86_64,
    WindowsAarch64,
}

impl Platform {
    pub fn current() -> Option<Self> {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("linux", "x86_64") => Some(Self::LinuxX86_64),
            ("linux", "aarch64") => Some(Self::LinuxAarch64),
            ("windows", "x86_64") => Some(Self::WindowsX86_64),
            ("windows", "aarch64") => Some(Self::WindowsAarch64),
            _ => None,
        }
    }

    pub fn is_windows(self) -> bool {
        matches!(self, Self::WindowsX86_64 | Self::WindowsAarch64)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Permissions {
    pub game_content: bool,
    pub game_launch: bool,
    pub account_read: bool,
    pub lobby_read: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub ipc_version: u32,
    pub id: String,
    pub name: String,
    pub version: Version,
    pub publisher: String,
    pub description: String,
    pub entrypoints: BTreeMap<Platform, String>,
    #[serde(default)]
    pub permissions: Permissions,
}

impl Manifest {
    fn validate(&self) -> Result<()> {
        if self.schema_version != 1 || self.ipc_version != IPC_VERSION {
            return Err(invalid("this Launcher supports Tool package schema 1 and IPC 1"));
        }
        if !valid_id(&self.id) {
            return Err(invalid(
                "Tool id must be a portable lowercase namespaced id of at most 96 bytes",
            ));
        }
        for (name, value, max) in [
            ("name", &self.name, 120),
            ("publisher", &self.publisher, 120),
            ("description", &self.description, 1024),
        ] {
            if value.trim().is_empty() || value.len() > max || value.chars().any(char::is_control) {
                return Err(invalid(format!("invalid Tool {name}")));
            }
        }
        if self.entrypoints.is_empty() {
            return Err(invalid("Tool package needs at least one platform entrypoint"));
        }
        for (platform, entrypoint) in &self.entrypoints {
            archive::relative(entrypoint)?;
            if platform.is_windows() && !entrypoint.to_ascii_lowercase().ends_with(".exe") {
                return Err(invalid("a Windows Tool entrypoint must be an .exe"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tool {
    pub manifest: Manifest,
    revision: String,
}

#[derive(Clone)]
pub struct Tools {
    pub(super) root: PathBuf,
}

impl Tools {
    pub fn new(data: &Path) -> Self {
        Self {
            root: data.join("tools"),
        }
    }

    fn package(&self, id: &str) -> Result<PathBuf> {
        if !valid_id(id) {
            return Err(invalid("invalid Tool id"));
        }
        Ok(self.root.join("packages").join(id))
    }

    pub fn workspace(&self, id: &str) -> Result<PathBuf> {
        self.package(id)?;
        Ok(self.root.join("workspaces").join(id))
    }

    pub fn inspect(archive: &Path) -> Result<Manifest> {
        let manifest: Manifest = archive::manifest(&mut archive::open(archive)?, MANIFEST)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn install(&self, archive: &Path) -> Result<Tool> {
        self.install_checked(archive, |_| Ok(()))
    }

    pub(super) fn install_checked(
        &self,
        file: &Path,
        check: impl FnOnce(&Manifest) -> Result<()>,
    ) -> Result<Tool> {
        let mut zip = archive::open(file)?;
        let manifest: Manifest = archive::manifest(&mut zip, MANIFEST)?;
        manifest.validate()?;
        check(&manifest)?;
        let platform = Platform::current().ok_or_else(|| invalid("Tools do not support this platform"))?;
        if !manifest.entrypoints.contains_key(&platform) {
            return Err(invalid("this Tool release has no entrypoint for your platform"));
        }
        let package = self.package(&manifest.id)?;
        fs::create_dir_all(&package).map_err(io_err(&package))?;
        let _guard = lock(
            &package.join("lock"),
            "close the Tool before installing, updating or removing it",
        )?;
        let stage = Stage::create(&package)?;
        archive::unpack(&mut zip, &stage.0)?;
        for entrypoint in manifest.entrypoints.values() {
            let exe = stage.0.join(entrypoint);
            if !exe.is_file() {
                return Err(invalid(format!("Tool entrypoint {entrypoint:?} is missing")));
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let exe = stage.0.join(&manifest.entrypoints[&platform]);
            fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).map_err(io_err(&exe))?;
        }

        let revision = nonce()?;
        let target = package.join(&revision);
        fs::rename(&stage.0, &target).map_err(io_err(&target))?;
        let tool = Tool { manifest, revision };
        let receipt = package.join("current.json");
        if let Err(error) = crate::write_json(&receipt, &tool) {
            fs::remove_dir_all(&target).ok();
            return Err(error);
        }
        Self::prune(&package, Some(&tool.revision));
        Ok(tool)
    }

    pub fn list(&self) -> Result<Vec<Tool>> {
        let dir = self.root.join("packages");
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io_err(&dir)(e)),
        };
        let mut tools = Vec::new();
        for entry in entries {
            let entry = entry.map_err(io_err(&dir))?;
            if let Some(id) = entry.file_name().to_str().filter(|id| valid_id(id))
                && let Some(tool) = self.get(id)?
            {
                tools.push(tool);
            }
        }
        tools.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        Ok(tools)
    }

    fn get(&self, id: &str) -> Result<Option<Tool>> {
        let file = self.package(id)?.join("current.json");
        let bytes = match fs::read(&file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_err(&file)(e)),
        };
        let tool: Tool =
            serde_json::from_slice(&bytes).map_err(|e| invalid(format!("{}: {e}", file.display())))?;
        tool.manifest.validate()?;
        if tool.manifest.id != id || !super::content::valid_revision(&tool.revision) {
            return Err(invalid(format!("invalid installation receipt for {id}")));
        }
        Ok(Some(tool))
    }

    /// Holds the installation in place for the lifetime of the Tool process.
    pub fn open(&self, id: &str) -> Result<(Tool, PathBuf, File)> {
        let package = self.package(id)?;
        if !package.is_dir() {
            return Err(invalid(format!("Tool {id} is not installed")));
        }
        let guard = lock(
            &package.join("lock"),
            "this Tool is already open or being changed",
        )?;
        let tool = self
            .get(id)?
            .ok_or_else(|| invalid(format!("Tool {id} is not installed")))?;
        let path = Platform::current()
            .and_then(|p| tool.manifest.entrypoints.get(&p))
            .map(|exe| package.join(&tool.revision).join(exe))
            .filter(|exe| exe.is_file())
            .ok_or_else(|| invalid("the Tool entrypoint is missing; reinstall the Tool"))?;
        let path = fs::canonicalize(&path).map_err(io_err(&path))?;
        Ok((tool, path, guard))
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let package = self.package(id)?;
        if !package.is_dir() {
            return Ok(());
        }
        let _guard = lock(&package.join("lock"), "close the Tool before removing it")?;
        let receipt = package.join("current.json");
        if let Err(e) = fs::remove_file(&receipt)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(io_err(&receipt)(e));
        }
        Self::prune(&package, None);
        Ok(())
    }

    fn prune(package: &Path, keep: Option<&str>) {
        if let Ok(entries) = fs::read_dir(package) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if let Some(name) = name.to_str()
                    && (super::content::valid_revision(name) || name.starts_with(".staging-"))
                    && Some(name) != keep
                {
                    fs::remove_dir_all(entry.path()).ok();
                }
            }
        }
    }
}
