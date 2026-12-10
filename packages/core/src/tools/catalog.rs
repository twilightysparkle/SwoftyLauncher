//! The reviewed Tool catalog and pinned release downloads.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::time::Duration;

use semver::Version;
use serde::{Deserialize, Serialize};

use super::{MAX_ARCHIVE, Platform, Stage, Tool, Tools, invalid, valid_id};
use crate::{Result, io_err};

pub const URL: &str = "https://launcher.swofty.net/standalone-tools/v1.json";
const MAX_CATALOG: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub schema_version: u32,
    pub tools: Vec<Listing>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub description: String,
    pub version: Version,
    pub packages: BTreeMap<Platform, Release>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

impl Catalog {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let catalog: Self =
            serde_json::from_slice(data).map_err(|e| invalid(format!("Tool catalog: {e}")))?;
        if catalog.schema_version != 1 {
            return Err(invalid("unsupported Tool catalog schema"));
        }
        let mut ids = BTreeSet::new();
        for tool in &catalog.tools {
            if !valid_id(&tool.id) || !ids.insert(&tool.id) || tool.packages.is_empty() {
                return Err(invalid(format!("invalid or duplicate Tool listing {}", tool.id)));
            }
            for release in tool.packages.values() {
                release.validate()?;
            }
        }
        Ok(catalog)
    }

    pub fn fetch() -> Result<Self> {
        let mut response = fetch(URL)?;
        let mut data = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(MAX_CATALOG + 1)
            .read_to_end(&mut data)
            .map_err(io_err(URL))?;
        if data.len() as u64 > MAX_CATALOG {
            return Err(invalid("Tool catalog exceeds 8 MiB"));
        }
        Self::parse(&data)
    }
}

impl Release {
    fn validate(&self) -> Result<()> {
        if !self.url.starts_with("https://")
            || self.url.chars().any(char::is_whitespace)
            || !super::content::valid_revision(&self.sha256)
            || !(1..=MAX_ARCHIVE).contains(&self.size)
        {
            return Err(invalid(
                "Tool release needs an HTTPS URL, SHA-256, and a size from 1 byte to 2 GiB",
            ));
        }
        Ok(())
    }

    pub fn from_file(file: &Path, url: String) -> Result<Self> {
        let size = file.metadata().map_err(io_err(file))?.len();
        if !(1..=MAX_ARCHIVE).contains(&size) {
            return Err(invalid("Tool release must be from 1 byte to 2 GiB"));
        }
        let sha256 = crate::game_folder::baseline::sha256_file(file)?;
        let release = Self { url, size, sha256 };
        release.validate()?;
        Ok(release)
    }
}

impl Listing {
    pub fn from_file(path: &Path, url: String) -> Result<Self> {
        let manifest = Tools::inspect(path)?;
        let release = Release::from_file(path, url)?;
        Ok(Self {
            id: manifest.id,
            name: manifest.name,
            publisher: manifest.publisher,
            description: manifest.description,
            version: manifest.version,
            packages: manifest
                .entrypoints
                .keys()
                .map(|p| (*p, release.clone()))
                .collect(),
        })
    }
}

impl Tools {
    pub fn install_release(&self, tool: &Listing) -> Result<Tool> {
        let platform = Platform::current().ok_or_else(|| invalid("Tools do not support this platform"))?;
        let release = tool
            .packages
            .get(&platform)
            .ok_or_else(|| invalid("the catalog has no package for your platform"))?;
        release.validate()?;
        let stage = Stage::create(&self.root)?;
        let path = stage.0.join("package.zip");
        let mut response = fetch(&release.url)?;
        let mut file = File::create(&path).map_err(io_err(&path))?;
        let written = io::copy(
            &mut response.body_mut().as_reader().take(release.size + 1),
            &mut file,
        )
        .map_err(io_err(&path))?;
        drop(file);
        if written != release.size || Release::from_file(&path, release.url.clone())?.sha256 != release.sha256
        {
            return Err(invalid(
                "Tool release download did not match its catalog size and checksum",
            ));
        }
        self.install_checked(&path, |manifest| {
            if manifest.id != tool.id
                || manifest.version != tool.version
                || manifest.publisher != tool.publisher
            {
                return Err(invalid("Tool package identity did not match the catalog"));
            }
            Ok(())
        })
    }
}

fn fetch(url: &str) -> Result<ureq::http::Response<ureq::Body>> {
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(900)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_body(Some(Duration::from_secs(60)))
        .build()
        .new_agent();
    agent
        .get(url)
        .call()
        .map_err(|e| invalid(format!("Tool download: {e}")))
}
