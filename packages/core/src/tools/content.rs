//! Immutable, data-only exports supplied by a Tool for a build or a single game launch.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Stage, Tools, archive, invalid, nonce, valid_id};
use crate::manifest::{AddonManifest, MANIFEST_FILE};
use crate::{Result, io_err};

pub const MANIFEST: &str = "swofty-content.json";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Export {
    schema_version: u32,
    game: String,
    project: String,
    name: String,
    version: semver::Version,
    #[serde(default)]
    database: Vec<String>,
    #[serde(default)]
    erp: Vec<String>,
    #[serde(default)]
    assets: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Revision {
    pub revision: String,
    pub tool: String,
    pub project: String,
    pub addon_id: String,
}

impl Revision {
    fn id(tool: &str, project: &str) -> String {
        format!("tool-output.{tool}.{project}")
    }

    fn dir(data: &Path, revision: &str) -> Result<PathBuf> {
        if !valid_revision(revision) {
            return Err(invalid("invalid Tool content revision"));
        }
        Ok(data.join("tools/content").join(revision))
    }

    pub fn load(data: &Path, revision: &str) -> Result<Self> {
        let dir = Self::dir(data, revision)?;
        let item: Self = crate::read_json(&dir.join("revision.json"))?;
        if item.revision != revision
            || !valid_id(&item.tool)
            || !valid_project(&item.project)
            || item.addon_id != Self::id(&item.tool, &item.project)
        {
            return Err(invalid("Tool content receipt is damaged"));
        }
        Ok(item)
    }

    pub(crate) fn source(&self, data: &Path) -> PathBuf {
        data.join("tools/content").join(&self.revision).join("data")
    }

    pub fn import(data: &Path, tool: &str, publisher: &str, file: &str) -> Result<Self> {
        let workspace = Tools::new(data).workspace(tool)?;
        let relative = archive::relative(file)?;
        let inbox = workspace.join("exports");
        let root = fs::canonicalize(&inbox).map_err(io_err(&inbox))?;
        let path = root.join(relative);
        let path = fs::canonicalize(&path).map_err(io_err(&path))?;
        if !path.starts_with(&root) {
            return Err(invalid("export must be inside the Tool's exports folder"));
        }
        let mut zip = archive::open(&path)?;
        let export: Export = archive::manifest(&mut zip, MANIFEST)?;
        if export.schema_version != 1
            || export.game != "f1_25"
            || !valid_project(&export.project)
            || export.name.trim().is_empty()
            || export.name.len() > 120
            || export.name.chars().any(char::is_control)
        {
            return Err(invalid(
                "invalid content manifest: expected schema 1, game f1_25, a project slug and a name",
            ));
        }
        let revision = nonce()?;
        let target = Self::dir(data, &revision)?;
        let stage = Stage::create(target.parent().expect("content directory"))?;
        let dest = stage.0.join("data");
        fs::create_dir(&dest).map_err(io_err(&dest))?;
        for name in zip.file_names() {
            let name = name.map_err(|e| invalid(format!("Tool export entry: {e}")))?;
            let lower = name.to_ascii_lowercase();
            if lower == MANIFEST_FILE
                || lower.starts_with("native/")
                || lower.starts_with("launcher/")
                || [
                    ".exe", ".dll", ".so", ".dylib", ".bat", ".cmd", ".ps1", ".sh", ".msi", ".com", ".sys",
                ]
                .iter()
                .any(|ext| lower.ends_with(ext))
            {
                return Err(invalid(format!(
                    "Tool export contains a reserved path or executable {name:?}"
                )));
            }
        }
        archive::unpack(&mut zip, &dest)?;
        for rel in export.database.iter().chain(&export.erp).chain(&export.assets) {
            let path = dest.join(archive::relative(rel)?);
            if !rel.ends_with(".json") || !path.is_file() || rel == MANIFEST {
                return Err(invalid(format!("missing Tool export operation file {rel:?}")));
            }
        }
        let id = Self::id(tool, &export.project);
        let manifest = json!({
            "schema_version": 1, "id": id, "name": export.name,
            "version": export.version, "author": publisher, "compat": {"game": "f1_25"},
            "operations": {"database": export.database, "erp": export.erp, "assets": export.assets},
        });
        AddonManifest::parse(&manifest.to_string())?;
        crate::write_json(&dest.join(MANIFEST_FILE), &manifest)?;
        let item = Self {
            revision,
            tool: tool.to_owned(),
            project: export.project,
            addon_id: id,
        };
        crate::write_json(&stage.0.join("revision.json"), &item)?;
        fs::rename(&stage.0, &target).map_err(io_err(&target))?;
        crate::sync_dir(target.parent());
        Ok(item)
    }

    pub fn remove(self, data: &Path) -> Result<()> {
        let target = Self::dir(data, &self.revision)?;
        let parent = target.parent().expect("content directory");
        let trash = Stage::create(parent)?;
        let removed = trash.0.join("removed");
        fs::rename(&target, &removed).map_err(io_err(&target))?;
        crate::sync_dir(Some(parent));
        Ok(())
    }

    pub fn list(data: &Path, tool: &str) -> Result<Vec<Self>> {
        let path = data.join("tools/content");
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io_err(&path)(e)),
        };
        Ok(entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                let item = Self::load(data, name.to_str()?).ok()?;
                (item.tool == tool).then_some(item)
            })
            .collect())
    }
}

pub fn valid_revision(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn valid_project(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && archive::safe_component(s)
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}

/// A Tool launch selection is usable by the wrapper only while the requesting CLI owns the lease.
pub struct LaunchLease {
    path: PathBuf,
    _file: File,
}

impl LaunchLease {
    fn path(data: &Path, job: &str) -> Result<PathBuf> {
        if !valid_revision(job) {
            return Err(invalid("invalid Tool game job id"));
        }
        Ok(data.join("tools/launches").join(job))
    }

    pub fn reserve_launch(data: &Path) -> Result<File> {
        let path = data.join("state/launch-request.lock");
        let parent = path.parent().expect("state directory");
        fs::create_dir_all(parent).map_err(io_err(parent))?;
        super::lock(
            &path,
            "another copy of Swofty is starting or following an F1 25 session",
        )
    }

    pub fn create(data: &Path, job: &str) -> Result<Self> {
        let path = Self::path(data, job)?;
        let parent = path.parent().expect("launch directory");
        fs::create_dir_all(parent).map_err(io_err(parent))?;
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io_err(&path))?;
        let lease = Self { path, _file: file };
        lease._file.lock().map_err(io_err(&lease.path))?;
        Ok(lease)
    }

    pub fn active(data: &Path, job: &str) -> bool {
        let Ok(path) = Self::path(data, job) else {
            return false;
        };
        let Ok(file) = fs::OpenOptions::new().write(true).open(path) else {
            return false;
        };
        matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock))
    }
}

impl Drop for LaunchLease {
    fn drop(&mut self) {
        self._file.unlock().ok();
        fs::remove_file(&self.path).ok();
    }
}
