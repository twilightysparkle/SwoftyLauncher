//! The addon catalog the Addon Browser shows: the addons published to the
//! Swofty registry, fetched and saved so the last catalog shows offline, and
//! downloads checked against the size and SHA-256 the registry lists.

pub(crate) mod delta;
pub mod featured;
pub mod media;
pub mod modpacks;
pub mod pending;
pub mod publishers;
pub mod requires;
pub mod search;
pub mod shares;
pub mod source;
pub mod stars;
mod subcategory;
pub mod withdrawn;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use subcategory::Subcategory;

use semver::VersionReq;
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};

use crate::manifest::{AddonManifest, Category, Platform, Requirement};
use crate::store::Store;
use crate::updates::transfer;
use crate::{Error, Result, io_err};

pub const URL_ENV: &str = "SWOFTY_REGISTRY_URL";
pub const DEFAULT_URL: &str = "https://api.f1.swofty.net";
pub const CACHE_DIR: &str = "cache/registry";
pub const CATALOG_FILE: &str = "catalog.json";
pub const LOG_FILE: &str = "state/registry.log";
pub const TIMEOUT: Duration = Duration::from_secs(10);
pub const DOWNLOAD_LIMIT: u64 = 6 * 1024 * 1024 * 1024;
const CATALOG_LIMIT: u64 = 16 * 1024 * 1024;
/// The least time the catalog's body gets.
const CATALOG_FLOOR: Duration = Duration::from_secs(60);
/// The least time a download's body gets.
const DOWNLOAD_FLOOR: Duration = Duration::from_secs(30 * 60);
/// The slowest average a download may run at, in bytes a second (1 Mbit/s).
const DOWNLOAD_RATE: u64 = 128 * 1024;
const LOG_LIMIT: u64 = 512 * 1024;

static INSTALLING: Mutex<()> = Mutex::new(());

/// A field the registry may leave out or send as null.
fn or_default<'de, D, T>(d: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// What a publisher is. A kind this launcher doesn't know reads as a person.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PublisherKind {
    /// A publisher account with members, which owns its addons itself.
    Group,
    #[default]
    #[serde(other)]
    Person,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Publisher {
    pub id: String,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub kind: PublisherKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Addon {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: Option<String>,
    /// The ids of the parts of `cars` it is listed in, as the registry sends them ([`Addon::subcategories`]).
    /// A server without the field, or a value the launcher can't read, lists none.
    #[serde(
        default,
        deserialize_with = "listed_ids",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub subcategories: Vec<String>,
    #[serde(default)]
    pub kind: Vec<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub repository: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub publisher: Option<Publisher>,
    #[serde(default)]
    pub publishers: Vec<Publisher>,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub downloads_30d: u64,
    #[serde(default)]
    pub stars: u64,
    /// The comments people left on it, replies included. A server that doesn't count them, or a count the
    /// launcher can't read, reads as none.
    #[serde(default, deserialize_with = "listed_count", skip_serializing_if = "is_zero")]
    pub comments: u32,
    /// An Overcooked 2 addon whose content custom levels use.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub level_content: bool,
    /// An addon the registry lists only to the accounts that play career rooms, in the room server's list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coop_only: bool,
    #[serde(default)]
    pub trend: Option<Trend>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub latest: Option<Version>,
    #[serde(default)]
    pub versions: Vec<Version>,
    /// The pictures, videos and video links on the addon's page, in order.
    #[serde(
        default,
        deserialize_with = "media::listed",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub media: Vec<media::Media>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Trend {
    #[serde(default)]
    pub days: Vec<String>,
    #[serde(default)]
    pub downloads: Vec<u64>,
    #[serde(default)]
    pub stars: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Version {
    pub version: semver::Version,
    #[serde(default)]
    pub launcher: Option<VersionReq>,
    #[serde(default)]
    pub game: String,
    pub size: u64,
    pub sha256: String,
    pub url: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub changelog: String,
    #[serde(default)]
    pub native: bool,
    #[serde(default)]
    pub yanked: bool,
    /// The `requires` of the version's `swofty.json`, when the registry lists them.
    #[serde(
        default,
        deserialize_with = "listed_requires",
        skip_serializing_if = "Option::is_none"
    )]
    pub requires: Option<Vec<Requirement>>,
    /// The platforms the version's `swofty.json` lists as tested; empty means not tested.
    #[serde(
        default,
        deserialize_with = "listed_platforms",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub platforms: Vec<Platform>,
    /// The registry says the version works in career rooms: its `swofty.json` has `coop: true`, or it is a track
    /// without code whose `swofty.json` doesn't have `coop: false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coop: bool,
}

/// The platforms the launcher knows; a value it doesn't know, or a list it can't read, is left out.
fn listed_platforms<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<Platform>, D::Error> {
    let raw = Option::<serde_json::Value>::deserialize(d)?;
    let names: Vec<String> = raw
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let mut out: Vec<Platform> = names.iter().filter_map(|n| Platform::parse(n)).collect();
    out.sort();
    out.dedup();
    Ok(out)
}

fn listed_count<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<u32, D::Error> {
    let raw = Option::<serde_json::Value>::deserialize(d)?;
    Ok(raw
        .and_then(|v| v.as_u64())
        .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX)))
}

fn listed_ids<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    let raw = Option::<serde_json::Value>::deserialize(d)?;
    Ok(raw
        .as_ref()
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect())
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A `requires` list the launcher can't read counts as unlisted, so the
/// install reads the download's `swofty.json` instead.
fn listed_requires<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Vec<Requirement>>, D::Error> {
    let raw = Option::<serde_json::Value>::deserialize(d)?;
    Ok(raw.and_then(|v| serde_json::from_value(v).ok()))
}

impl Version {
    pub fn accepts(&self, launcher: &semver::Version) -> bool {
        self.launcher.as_ref().is_none_or(|r| r.matches(launcher))
    }
}

impl Addon {
    /// The platforms the addon's newest listed version is tested on; empty means not tested.
    pub fn platforms(&self) -> &[Platform] {
        self.latest
            .as_ref()
            .or_else(|| self.versions.iter().find(|v| !v.yanked))
            .map_or(&[], |v| v.platforms.as_slice())
    }

    /// The link to the addon's source code, when the catalog names one the launcher may open.
    pub fn source_url(&self) -> Option<&str> {
        self.repository.as_deref().and_then(crate::manifest::https_url)
    }

    /// Every listed version once, newest first, yanked ones left out.
    pub fn listed(&self) -> Vec<&Version> {
        let mut out: Vec<&Version> = Vec::new();
        for v in self.versions.iter().chain(self.latest.iter()) {
            if !v.yanked && !out.iter().any(|o| o.version == v.version) {
                out.push(v);
            }
        }
        out.sort_by(|a, b| b.version.cmp(&a.version));
        out
    }

    /// The newest version `launcher` can install.
    pub fn offered(&self, launcher: &semver::Version) -> Option<&Version> {
        self.listed().into_iter().find(|v| v.accepts(launcher))
    }

    pub fn newest(&self) -> Option<&Version> {
        self.listed().into_iter().next()
    }

    pub fn native(&self, launcher: &semver::Version) -> bool {
        self.offered(launcher)
            .or_else(|| self.newest())
            .is_some_and(|v| v.native)
    }

    /// Whether the version `launcher` would install, else the newest, says it works in career rooms.
    pub fn coop(&self, launcher: &semver::Version) -> bool {
        self.offered(launcher)
            .or_else(|| self.newest())
            .is_some_and(|v| v.coop)
    }

    /// The category it lists, read as the launcher reads a manifest's: unknown
    /// and retired ones are none.
    pub fn category(&self) -> Option<Category> {
        let raw = self.category.as_deref()?.trim();
        serde_json::from_value(serde_json::Value::String(raw.to_owned())).ok()
    }

    /// The parts of `cars` it is listed in; none for any other category.
    pub fn subcategories(&self) -> Vec<Subcategory> {
        match self.category() {
            Some(Category::Cars) => Subcategory::of(&self.subcategories),
            _ => Vec::new(),
        }
    }

    pub fn category_label(&self) -> Option<String> {
        let raw = self.category.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        Some(match self.category() {
            Some(c) => c.label().to_owned(),
            None => title_case(raw),
        })
    }

    /// Its kinds as the Addons page names them, each once.
    pub fn kind_labels(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for k in &self.kind {
            if let Some(l) = kind_label(k).filter(|l| !out.contains(l)) {
                out.push(l);
            }
        }
        out
    }

    /// Who it is by: its owner's name, or the manifest's author for a catalog
    /// saved before the registry listed owners.
    pub fn author_name(&self) -> &str {
        match self.owner().map(|o| o.name.trim()) {
            Some(name) if !name.is_empty() => name,
            _ => self.author.trim(),
        }
    }
}

pub fn kind_label(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "database" => "Database",
        "erp" => "Archives",
        "text" | "ui" => "Text & UI",
        "simplified" => "Simplified",
        "files" => "Files",
        "native" => "Code",
        _ => return None,
    })
}

fn title_case(text: &str) -> String {
    text.split(['_', '-', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub id: String,
    pub name: String,
    pub installed: semver::Version,
    pub to: Version,
}

/// The installed addons the catalog has a newer version of that `launcher` can install.
pub fn updates<'a>(
    installed: impl IntoIterator<Item = &'a AddonManifest>,
    catalog: &[Addon],
    launcher: &semver::Version,
) -> Vec<Update> {
    installed
        .into_iter()
        .filter_map(|m| {
            let addon = catalog.iter().find(|a| a.id == m.id)?;
            let to = addon.offered(launcher).filter(|v| v.version > m.version)?;
            Some(Update {
                id: m.id.clone(),
                name: addon.name.clone(),
                installed: m.version.clone(),
                to: to.clone(),
            })
        })
        .collect()
}

/// [`updates`] for the addons in `store`, leaving out the ones the launcher ships and the imports
/// ([`source::takes_updates`]).
pub fn store_updates(store: &Store, catalog: &[Addon], launcher: &semver::Version) -> Result<Vec<Update>> {
    let addons = store.addons()?;
    let installed = addons.values().filter(|m| {
        !store.is_builtin(&m.id)
            && !crate::updates::managed::is_managed(&m.id)
            && source::takes_updates(store, m)
    });
    Ok(updates(installed, catalog, launcher))
}

/// The Addon Browser download an installed addon came from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Installed {
    pub version: semver::Version,
    pub sha256: String,
}

/// Records that `id` was just installed from `v`'s download.
pub fn record_install(store: &Store, id: &str, v: &Version) -> Result<()> {
    let installed = Installed {
        version: v.version.clone(),
        sha256: v.sha256.trim().to_ascii_lowercase(),
    };
    crate::write_json_shared(&store.registry_install_path(id), &installed)
}

/// The SHA-256 of the Addon Browser download `m` was installed from, while the installed
/// version is still the one that download had.
pub fn installed_from(store: &Store, m: &AddonManifest) -> Option<String> {
    let installed: Installed = crate::read_json(&store.registry_install_path(&m.id)).ok()?;
    (installed.version == m.version).then_some(installed.sha256)
}

pub fn base_url() -> String {
    std::env::var(URL_ENV)
        .ok()
        .map(|u| u.trim().trim_end_matches('/').to_owned())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| DEFAULT_URL.to_owned())
}

pub fn catalog_url() -> String {
    format!("{}/v1/addons", base_url())
}

#[derive(Deserialize)]
struct Catalog {
    addons: Vec<serde_json::Value>,
}

/// The addons of a catalog. An entry or a version this launcher can't read is
/// left out, so one malformed addon or version doesn't hide the others.
pub fn parse(text: &str) -> Option<Vec<Addon>> {
    parse_noting(text, &mut |_| {})
}

/// [`parse`], naming each entry and version it leaves out to `note`.
fn parse_noting(text: &str, note: &mut dyn FnMut(&str)) -> Option<Vec<Addon>> {
    let catalog = serde_json::from_str::<Catalog>(text).ok()?;
    Some(
        catalog
            .addons
            .into_iter()
            .filter_map(|entry| {
                let id = entry
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("?")
                    .to_owned();
                read_addon(entry, note)
                    .map_err(|e| note(&format!("left out {id} from the catalog: {e}")))
                    .ok()
            })
            .collect(),
    )
}

/// One addon entry with the versions this launcher can read. Each version it
/// can't read is left out and named to `note`; the entry fails when the addon
/// itself can't be read, or when it lists versions and none can be read.
fn read_addon(
    mut entry: serde_json::Value,
    note: &mut dyn FnMut(&str),
) -> std::result::Result<Addon, String> {
    let (versions, latest) = match entry.as_object_mut() {
        Some(fields) => (fields.remove("versions"), fields.remove("latest")),
        None => (None, None),
    };
    let mut addon: Addon = serde_json::from_value(entry).map_err(|e| e.to_string())?;
    let versions: Vec<serde_json::Value> = match versions {
        Some(v) => serde_json::from_value(v).map_err(|e| format!("versions: {e}"))?,
        None => Vec::new(),
    };
    let mut left_out = Vec::new();
    addon.versions = versions
        .into_iter()
        .filter_map(|v| read_version(v, &mut left_out))
        .collect();
    addon.latest = latest
        .filter(|v| !v.is_null())
        .and_then(|v| read_version(v, &mut left_out));
    for (version, e) in &left_out {
        note(&format!("left out {} {version} from the catalog: {e}", addon.id));
    }
    if !left_out.is_empty() && addon.versions.is_empty() && addon.latest.is_none() {
        return Err("no version this launcher can read".into());
    }
    Ok(addon)
}

fn read_version(raw: serde_json::Value, left_out: &mut Vec<(String, String)>) -> Option<Version> {
    let label = raw
        .get("version")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("?")
        .to_owned();
    match serde_json::from_value(raw) {
        Ok(v) => Some(v),
        Err(e) => {
            let skipped = (label, e.to_string());
            if !left_out.contains(&skipped) {
                left_out.push(skipped);
            }
            None
        }
    }
}

pub fn cache_path(root: &Path) -> PathBuf {
    root.join(CACHE_DIR).join(CATALOG_FILE)
}

/// When the saved catalog was last fetched.
pub fn cached_at(root: &Path) -> Option<SystemTime> {
    Feed::f1_25(root).cached_at()
}

pub fn cached(root: &Path) -> Option<Vec<Addon>> {
    Feed::f1_25(root).cached()
}

/// How long the saved catalog may stand in for a fetch. The open launcher fetches it again every five minutes, so a
/// little longer than that; the registry's `Cache-Control: max-age` is a minute.
pub const RECENT: Duration = Duration::from_secs(6 * 60);

/// The saved catalog and when it was saved, while that is less than [`RECENT`] ago.
pub fn recent(root: &Path) -> Option<(Vec<Addon>, SystemTime)> {
    let saved = cached_at(root)?;
    let age = saved.elapsed().ok()?;
    (age < RECENT).then(|| cached(root)).flatten().map(|c| (c, saved))
}

/// Where one game's catalog is listed and where the launcher saves it for the next start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub url: String,
    pub cache: PathBuf,
}

impl Feed {
    /// F1 25's: every addon `/v1/addons` lists, saved under [`CACHE_DIR`].
    pub fn f1_25(root: &Path) -> Self {
        Self {
            url: catalog_url(),
            cache: cache_path(root),
        }
    }

    /// The addons the registry lists for the game `game`, saved at `cache`.
    pub fn game(game: &str, cache: PathBuf) -> Self {
        Self {
            url: format!("{}?game={game}", catalog_url()),
            cache,
        }
    }

    pub fn cached(&self) -> Option<Vec<Addon>> {
        std::fs::read_to_string(&self.cache).ok().and_then(|t| parse(&t))
    }

    pub fn cached_at(&self) -> Option<SystemTime> {
        std::fs::metadata(&self.cache).and_then(|m| m.modified()).ok()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    Offline(String),
    Failed(String),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Offline(text) | Self::Failed(text) => f.write_str(text),
        }
    }
}

pub(crate) fn agent_name() -> &'static str {
    concat!("swofty-launcher/", env!("CARGO_PKG_VERSION"))
}

fn get(url: &str, timeout: Duration) -> std::result::Result<ureq::Body, Trouble> {
    get_as(url, timeout, None)
}

/// [`get`] with the signed-in `token`, sent only where a token may go
/// ([`crate::online::server::http::bearer_allowed`]).
fn get_as(url: &str, timeout: Duration, token: Option<&str>) -> std::result::Result<ureq::Body, Trouble> {
    answer(url, catalog_request(url, timeout, token))
}

fn catalog_request(
    url: &str,
    timeout: Duration,
    token: Option<&str>,
) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    let mut request = crate::online::server::pool::get(url).header("User-Agent", agent_name());
    if let Some(token) = token.filter(|_| crate::online::server::http::bearer_allowed(url)) {
        request = request.header("Authorization", &format!("Bearer {token}"));
    }
    request
        .config()
        .timeout_global(Some(timeout))
        .timeout_connect(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
}

// A room can need an addon just as the registry restarts. Retry only the
// read of its metadata, leaving downloads and permanent failures alone.
fn addon_details(url: &str, token: Option<&str>) -> std::result::Result<ureq::Body, Trouble> {
    let request = || catalog_request(url, TIMEOUT, token);
    let response = request()
        .call()
        .map_err(|e| Trouble::Offline(format!("{url}: {e}")))?;
    if matches!(response.status().as_u16(), 502..=504) {
        drop(response);
        std::thread::sleep(Duration::from_secs(1));
        return answer(url, request());
    }
    checked_body(url, response)
}

fn answer(
    url: &str,
    request: ureq::RequestBuilder<ureq::typestate::WithoutBody>,
) -> std::result::Result<ureq::Body, Trouble> {
    let response = request
        .call()
        .map_err(|e| Trouble::Offline(format!("{url}: {e}")))?;
    checked_body(url, response)
}

fn checked_body(
    url: &str,
    response: ureq::http::Response<ureq::Body>,
) -> std::result::Result<ureq::Body, Trouble> {
    let status = response.status().as_u16();
    if status >= 400 {
        return Err(Trouble::Failed(format!("{url}: HTTP {status}")));
    }
    Ok(response.into_body())
}

/// How long each part of a catalog fetch may take.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Waits {
    connect: Duration,
    response: Duration,
    body: Duration,
}

impl Waits {
    #[cfg(test)]
    fn catalog(root: &Path) -> Self {
        Self::saved_at(&cache_path(root))
    }

    fn saved_at(cache: &Path) -> Self {
        let saved = std::fs::metadata(cache).map_or(0, |m| m.len());
        Self {
            connect: Duration::from_secs(15),
            response: Duration::from_secs(30),
            body: catalog_timeout(saved),
        }
    }
}

/// How long the body of a `size`-byte catalog may take: [`DOWNLOAD_RATE`] on
/// average, and never less than [`CATALOG_FLOOR`].
fn catalog_timeout(size: u64) -> Duration {
    CATALOG_FLOOR.max(Duration::from_secs(size.div_ceil(DOWNLOAD_RATE)))
}

fn read_catalog(url: &str, waits: Waits) -> std::result::Result<String, Trouble> {
    let request = crate::online::server::pool::get(url)
        .header("User-Agent", agent_name())
        .config()
        .timeout_resolve(Some(waits.connect))
        .timeout_connect(Some(waits.connect))
        .timeout_send_request(Some(waits.response))
        .timeout_recv_response(Some(waits.response))
        .timeout_recv_body(Some(waits.body))
        .http_status_as_error(false)
        .build();
    answer(url, request)?
        .with_config()
        .limit(CATALOG_LIMIT)
        .read_to_string()
        .map_err(|e| match e {
            ureq::Error::Timeout(_) | ureq::Error::Io(_) => Trouble::Offline(format!("{url}: {e}")),
            _ => Trouble::Failed(format!("{url}: {e}")),
        })
}

/// The catalog from the registry, saved for the next start. A fetch that
/// can't reach the registry is tried once more.
pub fn fetch(root: &Path) -> std::result::Result<Vec<Addon>, Trouble> {
    fetch_feed(root, &Feed::f1_25(root))
}

/// [`fetch`] for one game's [`Feed`], with the registry log under `root`.
pub fn fetch_feed(root: &Path, feed: &Feed) -> std::result::Result<Vec<Addon>, Trouble> {
    fetch_into(root, &feed.url, &feed.cache, Waits::saved_at(&feed.cache))
}

#[cfg(test)]
fn fetch_from(root: &Path, url: &str, waits: Waits) -> std::result::Result<Vec<Addon>, Trouble> {
    fetch_into(root, url, &cache_path(root), waits)
}

/// Saves a catalog in one step, so that nothing reads half of one.
fn save_listing(path: &Path, text: &str) -> std::io::Result<()> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("json.{}-{n}.tmp", std::process::id()));
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            std::fs::remove_file(&tmp).ok();
        })
}

fn fetch_into(root: &Path, url: &str, path: &Path, waits: Waits) -> std::result::Result<Vec<Addon>, Trouble> {
    let text = match read_catalog(url, waits) {
        Err(Trouble::Offline(_)) => read_catalog(url, waits)?,
        read => read?,
    };
    let addons = parse_noting(&text, &mut |line| log(root, line))
        .ok_or_else(|| Trouble::Failed(format!("{url}: not an addon catalog")))?;
    if let Err(e) = save_listing(path, &text) {
        eprintln!("swofty-core: could not save the addon catalog: {e}");
    }
    Ok(addons)
}

/// How far an install has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Checking which files changed before an incremental update.
    Checking,
    /// An incremental update will download `download` bytes instead of `full` bytes.
    Delta {
        download: u64,
        full: u64,
    },
    Downloading(u64),
    Verifying,
    Installing,
    Waiting,
}

/// One addon with every version it can read and its 30-day trend.
pub fn fetch_one(root: &Path, id: &str) -> std::result::Result<Addon, Trouble> {
    fetch_one_as(root, id, None)
}

/// [`fetch_one`] asked as the signed-in `token`, for an addon the registry shows only to some accounts.
pub fn fetch_one_as(root: &Path, id: &str, token: Option<&str>) -> std::result::Result<Addon, Trouble> {
    let url = format!("{}/v1/addons/{id}", base_url());
    let text = addon_details(&url, token)?
        .with_config()
        .limit(CATALOG_LIMIT)
        .read_to_string()
        .map_err(|e| Trouble::Failed(format!("{url}: {e}")))?;
    let entry = serde_json::from_str(&text).map_err(|e| Trouble::Failed(format!("{url}: {e}")))?;
    read_addon(entry, &mut |line| log(root, line)).map_err(|e| Trouble::Failed(format!("{url}: {e}")))
}

/// The bytes at `url`, at most `limit` of them, asked as the signed-in `token`: an addon's icon the registry
/// shows only to some accounts.
pub fn fetch_bytes_as(url: &str, token: Option<&str>, limit: u64) -> std::result::Result<Vec<u8>, Trouble> {
    get_as(url, TIMEOUT, token)?
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| Trouble::Failed(format!("{url}: {e}")))
}

pub use crate::time::now_secs;

/// `secs` since the Unix epoch as `2026-10-23T01:02:03Z`.
pub fn iso(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Now as `2026-10-23T01:02:03.456Z`.
pub fn iso_now() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let secs = iso(millis.div_euclid(1000));
    format!("{}.{:03}Z", &secs[..secs.len() - 1], millis.rem_euclid(1000))
}

/// The seconds since the Unix epoch of an ISO 8601 UTC time, to the second.
pub fn epoch(iso: &str) -> Option<i64> {
    let num = |r: std::ops::Range<usize>| iso.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (
        num(11..13).unwrap_or(0),
        num(14..16).unwrap_or(0),
        num(17..19).unwrap_or(0),
    );
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

/// Adds a line to the registry log Save Logs sends, and to stderr.
pub fn log(root: &Path, line: &str) {
    eprintln!("swofty-launcher: registry: {line}");
    let path = root.join(LOG_FILE);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_LIMIT)
        && let Ok(text) = std::fs::read_to_string(&path)
    {
        let keep = text.len() / 2;
        let cut = text.as_bytes()[keep..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(text.len(), |i| keep + i + 1);
        std::fs::write(&path, &text[cut..]).ok();
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    let opened = std::fs::OpenOptions::new().create(true).append(true).open(&path);
    if let Ok(mut file) = opened {
        writeln!(file, "{} {line}", iso(now_secs())).ok();
    }
}

pub fn verify(v: &Version, len: u64, sha256: &str) -> Result<()> {
    verify_listed("the registry", v.size, &v.sha256, len, sha256)
}

/// Checks a download of `len` bytes with the SHA-256 `sha256` against the `size` and `listed` SHA-256 that
/// `lister` lists for it.
pub fn verify_listed(lister: &str, size: u64, listed: &str, len: u64, sha256: &str) -> Result<()> {
    if len != size {
        return Err(Error::Other(format!(
            "downloaded {len} bytes, {lister} lists {size}"
        )));
    }
    if !sha256.eq_ignore_ascii_case(listed.trim()) {
        return Err(Error::Other(format!(
            "the download's SHA-256 is {sha256}, {lister} lists {listed}"
        )));
    }
    Ok(())
}

fn within_limit(v: &Version) -> Result<()> {
    if v.size > DOWNLOAD_LIMIT {
        return Err(Error::Other(format!(
            "{} bytes is over the {DOWNLOAD_LIMIT}-byte download limit",
            v.size
        )));
    }
    Ok(())
}

/// Copies `reader` to `to`, refusing more bytes than `v` lists, then checks
/// the size and SHA-256.
pub fn save(mut reader: impl Read, v: &Version, to: &Path, progress: &dyn Fn(Stage)) -> Result<()> {
    within_limit(v)?;
    let mut file = std::fs::File::create(to).map_err(io_err(to))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    let mut len = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| Error::Other(format!("{}: {e}", v.url)))?;
        if n == 0 {
            break;
        }
        len += n as u64;
        if len > v.size {
            return Err(Error::Other(format!(
                "larger than the {} bytes the registry lists",
                v.size
            )));
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(io_err(to))?;
        progress(Stage::Downloading(len));
    }
    progress(Stage::Verifying);
    file.sync_all().map_err(io_err(to))?;
    let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    verify(v, len, &digest)
}

/// How long the body of a `size`-byte download may take: [`DOWNLOAD_RATE`]
/// on average, and never less than [`DOWNLOAD_FLOOR`].
pub fn body_timeout(size: u64) -> Duration {
    DOWNLOAD_FLOOR.max(Duration::from_secs(size.div_ceil(DOWNLOAD_RATE)))
}

/// Downloads `v` to `to`, following redirects to where the registry keeps the
/// file, and checks its size and SHA-256. The body streams to disk, and a
/// download the connection breaks off resumes from the bytes it has.
pub fn download(v: &Version, to: &Path, progress: &dyn Fn(Stage)) -> Result<()> {
    let (len, digest) = fetch_version(v, to, None, progress)?;
    progress(Stage::Verifying);
    verify(v, len, &digest)
}

/// [`download`] that keeps a partial file at `to` when it breaks off and
/// carries on from it the next time, with the transfer's lines in the
/// registry log under `root`. A file that fails its check is deleted, and one
/// that was resumed is downloaded again from the start.
pub(crate) fn download_resumable(
    v: &Version,
    to: &Path,
    root: &Path,
    progress: &dyn Fn(Stage),
) -> Result<()> {
    let resumed = to.exists();
    let (len, digest) = fetch_version(v, to, Some(root), progress)?;
    progress(Stage::Verifying);
    let Err(e) = verify(v, len, &digest) else {
        return Ok(());
    };
    transfer::discard(to);
    if !resumed {
        return Err(e);
    }
    log(
        root,
        &format!("download: the resumed file failed its check ({e}); starting over"),
    );
    let (len, digest) = fetch_version(v, to, Some(root), progress)?;
    progress(Stage::Verifying);
    verify(v, len, &digest).inspect_err(|_| transfer::discard(to))
}

fn fetch_version(
    v: &Version,
    to: &Path,
    root: Option<&Path>,
    progress: &dyn Fn(Stage),
) -> Result<(u64, String)> {
    within_limit(v)?;
    let url = &v.url;
    let too_long = || format!("larger than the {} bytes the registry lists", v.size);
    let log_to = root.map(|r| move |line: &str| log(r, line));
    let fetch = transfer::Fetch {
        url,
        size: v.size,
        lister: "the registry",
        too_long: &too_long,
        resume: root.map(|_| v.sha256.as_str()),
        log: log_to.as_ref().map(|l| l as &dyn Fn(&str)),
    };
    let mut open = |from: u64| {
        let request = || {
            let mut request = ureq::get(url)
                .header("User-Agent", agent_name())
                .header("Accept-Encoding", "identity");
            if from > 0 {
                request = request.header("Range", format!("bytes={from}-"));
            }
            request
                .config()
                .timeout_resolve(Some(Duration::from_secs(15)))
                .timeout_connect(Some(Duration::from_secs(15)))
                .timeout_send_request(Some(Duration::from_secs(30)))
                .timeout_recv_response(Some(Duration::from_secs(60)))
                .timeout_recv_body(Some(body_timeout(v.size - from)))
                .http_status_as_error(false)
                .build()
                .call()
        };
        let (result, attempts) = transfer::send(request);
        let response = result.map_err(transfer::Opening::Call)?;
        let status = response.status().as_u16();
        if status == 416 && from > 0 {
            return Err(transfer::Opening::Unsatisfiable);
        }
        if status >= 400 {
            return Err(transfer::Opening::Refused(Error::Other(format!(
                "{url}: HTTP {status}{}",
                transfer::attempts_note(attempts)
            ))));
        }
        Ok(response)
    };
    transfer::fetch(&fetch, to, &mut open, &|n| progress(Stage::Downloading(n)))
}

fn downloads_dir(store: &Store) -> Result<PathBuf> {
    let dir = store.root.join(CACHE_DIR).join("downloads");
    ensure_dir(&store.root, &dir).map_err(io_err(&dir))?;
    Ok(dir)
}

fn ensure_dir(root: &Path, dir: &Path) -> std::io::Result<()> {
    let first = match std::fs::create_dir_all(dir) {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    let Ok(rel) = dir.strip_prefix(root) else {
        return Err(first);
    };
    let mut at = root.to_path_buf();
    for part in rel.components() {
        at.push(part);
        let Ok(meta) = std::fs::symlink_metadata(&at) else {
            break;
        };
        if at.is_dir() {
            continue;
        }
        if meta.file_type().is_symlink() || meta.file_type().is_dir() {
            eprintln!("swofty-core: removing the broken link {}", at.display());
            if std::fs::remove_file(&at).is_err() {
                std::fs::remove_dir(&at)?;
            }
        } else {
            let mut aside = at.clone().into_os_string();
            aside.push(".stale");
            let aside = PathBuf::from(aside);
            eprintln!(
                "swofty-core: {} is not a folder, moving it to {}",
                at.display(),
                aside.display()
            );
            if std::fs::rename(&at, &aside).is_err() {
                std::fs::remove_file(&at)?;
            }
        }
        break;
    }
    std::fs::create_dir_all(dir)
}

pub(crate) fn file_name(addon: &Addon, v: &Version) -> String {
    let safe: String = addon
        .id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{safe}-{}.zip", v.version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreadable_entry_leaves_the_rest_of_the_catalog() {
        let entry = |id: &str, game: serde_json::Value| {
            serde_json::json!({
                "id": id, "name": id, "author": "a", "summary": "", "description": "",
                "versions": [], "latest": { "version": "1.0.0", "game": game, "size": 1,
                "sha256": "00", "url": "http://x/a.zip", "published_at": "2026-10-30T00:00:00Z" }
            })
        };
        let text = serde_json::json!({ "addons": [
            entry("a.good", serde_json::json!("f1_25")),
            entry("a.bad", serde_json::Value::Null),
        ] })
        .to_string();
        let ids: Vec<String> = parse(&text).unwrap().into_iter().map(|a| a.id).collect();
        assert_eq!(ids, ["a.good"]);
        assert!(parse("{\"not\": 1}").is_none());
    }

    fn listed_version(v: &str, launcher: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "version": v, "launcher": launcher, "game": "f1_25", "size": 1, "sha256": "00",
            "url": format!("http://x/{v}.zip"), "published_at": "2026-11-22T00:00:00Z",
            "changelog": "", "native": false, "yanked": false, "status": "approved"
        })
    }

    fn listed_addon(
        id: &str,
        latest: serde_json::Value,
        versions: Vec<serde_json::Value>,
    ) -> serde_json::Value {
        serde_json::json!({
            "id": id, "name": id, "author": "a", "summary": "", "description": "",
            "downloads": 4045, "latest": latest, "versions": versions
        })
    }

    fn parse_with_notes(text: &str) -> (Vec<Addon>, Vec<String>) {
        let mut notes = Vec::new();
        let addons = parse_noting(text, &mut |line| notes.push(line.to_owned())).unwrap();
        (addons, notes)
    }

    #[test]
    fn a_version_this_launcher_cannot_read_leaves_the_rest_of_the_addon() {
        let good = listed_version("1.0.7", serde_json::json!(">=1.10.0"));
        let text = serde_json::json!({ "addons": [
            listed_addon("tom.bmw-2026-testing", good.clone(), vec![
                good,
                listed_version("1.0.6", serde_json::json!("Any version")),
            ]),
            listed_addon("a.other", listed_version("2.0.0", serde_json::Value::Null), vec![
                listed_version("2.0.0", serde_json::Value::Null),
            ]),
        ] })
        .to_string();
        let (addons, notes) = parse_with_notes(&text);
        let ids: Vec<&str> = addons.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["tom.bmw-2026-testing", "a.other"]);
        let tom = &addons[0];
        let versions: Vec<String> = tom.versions.iter().map(|v| v.version.to_string()).collect();
        assert_eq!(versions, ["1.0.7"]);
        assert_eq!(tom.latest.as_ref().unwrap().version, launcher("1.0.7"));
        assert_eq!(
            tom.offered(&launcher("1.10.26")).unwrap().version,
            launcher("1.0.7")
        );
        assert_eq!(tom.downloads, 4045);
        assert_eq!(
            notes,
            ["left out tom.bmw-2026-testing 1.0.6 from the catalog: \
              unexpected character 'A' while parsing major version number"]
        );
        assert_eq!(parse(&text).unwrap(), addons);
    }

    #[test]
    fn an_unreadable_latest_leaves_the_older_versions() {
        let bad = listed_version("2.0.0", serde_json::json!("latest"));
        let text = serde_json::json!({ "addons": [listed_addon("a.b", bad.clone(), vec![
            bad,
            listed_version("1.0.0", serde_json::json!(">=1.0.0")),
        ])] })
        .to_string();
        let (addons, notes) = parse_with_notes(&text);
        assert!(addons[0].latest.is_none());
        assert_eq!(
            addons[0].offered(&launcher("1.10.26")).unwrap().version,
            launcher("1.0.0")
        );
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].starts_with("left out a.b 2.0.0 from the catalog: "),
            "{notes:?}"
        );
    }

    #[test]
    fn an_addon_with_no_version_this_launcher_can_read_is_left_out() {
        let bad = listed_version("1.0.0", serde_json::json!("Any version"));
        let text = serde_json::json!({ "addons": [
            listed_addon("a.none", bad.clone(), vec![bad]),
            serde_json::json!({ "id": "a.empty", "name": "E" }),
        ] })
        .to_string();
        let (addons, notes) = parse_with_notes(&text);
        let ids: Vec<&str> = addons.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["a.empty"]);
        assert_eq!(
            notes.last().map(String::as_str),
            Some("left out a.none from the catalog: no version this launcher can read")
        );
    }

    #[test]
    fn a_saved_catalog_is_recent_for_six_minutes() {
        let dir = scratch("recent");
        assert!(recent(&dir).is_none(), "nothing saved");
        let v = listed_version("1.0.0", serde_json::Value::Null);
        let text = serde_json::json!({ "addons": [listed_addon("a.b", v.clone(), vec![v])] }).to_string();
        save_listing(&cache_path(&dir), &text).unwrap();
        let saved = |at: SystemTime| {
            let file = std::fs::File::options()
                .write(true)
                .open(cache_path(&dir))
                .unwrap();
            file.set_modified(at).unwrap();
        };
        let now = SystemTime::now();
        saved(now - Duration::from_secs(350));
        assert_eq!(recent(&dir).unwrap().0[0].id, "a.b");
        saved(now - Duration::from_secs(361));
        assert!(recent(&dir).is_none(), "too old");
        saved(now + Duration::from_secs(3600));
        assert!(recent(&dir).is_none(), "the clock was set back");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_catalog_read_while_another_is_saved_is_whole() {
        let dir = scratch("whole");
        let of = |n: usize| {
            let v = listed_version("1.0.0", serde_json::Value::Null);
            let addons: Vec<_> = (0..n)
                .map(|i| listed_addon(&format!("a.n{i}"), v.clone(), vec![v.clone()]))
                .collect();
            serde_json::json!({ "addons": addons }).to_string()
        };
        let path = cache_path(&dir);
        save_listing(&path, &of(300)).unwrap();
        std::thread::scope(|s| {
            let saving = s.spawn(|| {
                for n in [200, 300].into_iter().cycle().take(60) {
                    save_listing(&path, &of(n)).ok();
                }
            });
            while !saving.is_finished() {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    assert!([200, 300].contains(&parse(&text).expect("half a catalog").len()));
                }
            }
        });
        let left = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(left, 1, "no temporary file stays");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_registry_log_names_a_version_left_out_of_the_fetched_catalog() {
        let good = listed_version("1.0.7", serde_json::json!(">=1.10.0"));
        let body = serde_json::json!({ "addons": [listed_addon("tom.bmw-2026-testing", good.clone(), vec![
            good,
            listed_version("1.0.6", serde_json::json!("Any version")),
        ])] })
        .to_string();
        let registry = serve(vec![ok(body.as_bytes(), true)]);
        let dir = scratch("left-out");
        let url = format!("{}/v1/addons", registry.url);
        let addons = fetch_from(&dir, &url, waits(5_000, 5_000)).unwrap();
        assert_eq!(addons[0].versions.len(), 1);
        let log = std::fs::read_to_string(dir.join(LOG_FILE)).unwrap();
        assert!(
            log.contains("left out tom.bmw-2026-testing 1.0.6 from the catalog"),
            "{log}"
        );
        assert_eq!(cached(&dir).unwrap(), addons);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn ensure_dir_moves_a_file_aside() {
        let root = scratch("file");
        let dir = root.join(CACHE_DIR).join("downloads");
        std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
        std::fs::write(&dir, b"x").unwrap();
        ensure_dir(&root, &dir).unwrap();
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ensure_dir_replaces_a_file_higher_up() {
        let root = scratch("parent");
        let dir = root.join(CACHE_DIR).join("downloads");
        std::fs::create_dir_all(root.join("cache")).unwrap();
        std::fs::write(root.join(CACHE_DIR), b"x").unwrap();
        ensure_dir(&root, &dir).unwrap();
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn ensure_dir_removes_a_dangling_link() {
        let root = scratch("link");
        let dir = root.join(CACHE_DIR).join("downloads");
        std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(root.join("gone"), &dir).unwrap();
        ensure_dir(&root, &dir).unwrap();
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn version(v: &str, launcher: Option<&str>) -> Version {
        Version {
            version: semver::Version::parse(v).unwrap(),
            launcher: launcher.map(|l| VersionReq::parse(l).unwrap()),
            game: "f1_25".into(),
            size: 3,
            sha256: String::new(),
            url: format!("http://localhost/{v}"),
            published_at: String::new(),
            changelog: String::new(),
            native: false,
            yanked: false,
            requires: None,
            platforms: Vec::new(),
            coop: false,
        }
    }

    fn addon(id: &str, versions: Vec<Version>) -> Addon {
        Addon {
            id: id.into(),
            name: id.into(),
            author: "a".into(),
            summary: String::new(),
            description: String::new(),
            category: None,
            subcategories: Vec::new(),
            kind: Vec::new(),
            homepage: None,
            repository: None,
            icon: None,
            publisher: None,
            publishers: Vec::new(),
            downloads: 0,
            downloads_30d: 0,
            stars: 0,
            comments: 0,
            level_content: false,
            coop_only: false,
            trend: None,
            created_at: String::new(),
            updated_at: String::new(),
            latest: versions.first().cloned(),
            versions,
            media: Vec::new(),
        }
    }

    fn manifest(id: &str, v: &str) -> AddonManifest {
        serde_json::from_value(serde_json::json!({
            "schema_version": 1,
            "id": id,
            "name": id,
            "version": v,
            "author": "a",
            "compat": { "game": "f1_25" }
        }))
        .unwrap()
    }

    fn launcher(v: &str) -> semver::Version {
        semver::Version::parse(v).unwrap()
    }

    #[test]
    fn offers_the_newest_version_this_launcher_can_install() {
        let mut yanked = version("0.4.0", None);
        yanked.yanked = true;
        let a = addon(
            "x",
            vec![
                yanked,
                version("0.3.0", Some(">=2.0.0")),
                version("0.2.0", Some(">=1.3.0")),
                version("0.1.0", None),
            ],
        );
        assert_eq!(
            a.offered(&launcher("1.3.7")).unwrap().version.to_string(),
            "0.2.0"
        );
        assert_eq!(
            a.offered(&launcher("2.1.0")).unwrap().version.to_string(),
            "0.3.0"
        );
        assert_eq!(
            a.offered(&launcher("1.0.0")).unwrap().version.to_string(),
            "0.1.0"
        );
        assert_eq!(a.newest().unwrap().version.to_string(), "0.3.0");
        let picky = addon("y", vec![version("1.0.0", Some(">=9.0.0"))]);
        assert!(picky.offered(&launcher("1.3.7")).is_none());
    }

    #[test]
    fn finds_updates_for_installed_addons_only() {
        let catalog = vec![
            addon("a", vec![version("0.2.0", None), version("0.1.0", None)]),
            addon("b", vec![version("1.0.0", None)]),
            addon(
                "c",
                vec![version("2.0.0", Some(">=9.0.0")), version("1.0.0", None)],
            ),
            addon("d", vec![version("1.0.0", None)]),
        ];
        let installed = [
            manifest("a", "0.1.0"),
            manifest("b", "1.0.0"),
            manifest("c", "1.0.0"),
            manifest("e", "1.0.0"),
        ];
        let found = updates(&installed, &catalog, &launcher("1.3.7"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "a");
        assert_eq!(found[0].installed.to_string(), "0.1.0");
        assert_eq!(found[0].to.version.to_string(), "0.2.0");
        let newer = [manifest("a", "0.3.0")];
        assert!(updates(&newer, &catalog, &launcher("1.3.7")).is_empty());
    }

    #[test]
    fn rejects_downloads_that_do_not_match() {
        let dir = std::env::temp_dir().join(format!("swofty-catalog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let to = dir.join("addon.zip");
        let mut v = version("1.0.0", None);
        v.sha256 = "39a3ab5f19d0e1e2a7d6ad4b1c4d68c0f5c6ff2e1ae4b8c5bbce7c5c2a8b3e6b".into();
        let wrong = save(&b"abc"[..], &v, &to, &|_| {}).unwrap_err();
        assert!(wrong.to_string().contains("SHA-256"), "{wrong}");
        v.sha256 = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD".into();
        save(&b"abc"[..], &v, &to, &|_| {}).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"abc");
        let long = save(&b"abcd"[..], &v, &to, &|_| {}).unwrap_err();
        assert!(long.to_string().contains("larger"), "{long}");
        v.size = 4;
        let short = save(&b"abc"[..], &v, &to, &|_| {}).unwrap_err();
        assert!(short.to_string().contains("downloaded 3 bytes"), "{short}");
        v.size = DOWNLOAD_LIMIT + 1;
        assert!(save(&b""[..], &v, &to, &|_| {}).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    struct Served {
        url: String,
        requests: std::sync::Arc<Mutex<Vec<String>>>,
    }

    /// An HTTP server on a free local port that answers each connection with
    /// the next of `answers` and keeps every request head it reads.
    fn serve(answers: Vec<Vec<u8>>) -> Served {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = std::sync::Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        std::thread::spawn(move || {
            for answer in answers {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                seen.lock().unwrap().push(read_head(&mut stream));
                stream.write_all(&answer).ok();
            }
        });
        Served { url, requests }
    }

    fn read_head(stream: &mut std::net::TcpStream) -> String {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
            head.push(byte[0]);
        }
        String::from_utf8_lossy(&head).into_owned()
    }

    /// Like [`serve`], but each connection waits its `Duration` before
    /// answering, then writes 1 KiB every 50 ms.
    fn serve_slowly(answers: Vec<(Duration, Vec<u8>)>) -> Served {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = std::sync::Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        std::thread::spawn(move || {
            for (wait, answer) in answers {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let seen = seen.clone();
                std::thread::spawn(move || {
                    seen.lock().unwrap().push(read_head(&mut stream));
                    std::thread::sleep(wait);
                    for piece in answer.chunks(1024) {
                        if stream.write_all(piece).and_then(|_| stream.flush()).is_err() {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                });
            }
        });
        Served { url, requests }
    }

    fn catalog_json(padding: usize) -> Vec<u8> {
        format!(r#"{{"addons":[{{"id":"x","name":"X"}}{}]}}"#, " ".repeat(padding)).into_bytes()
    }

    fn waits(response_ms: u64, body_ms: u64) -> Waits {
        Waits {
            connect: Duration::from_secs(5),
            response: Duration::from_millis(response_ms),
            body: Duration::from_millis(body_ms),
        }
    }

    fn ok(body: &[u8], length: bool) -> Vec<u8> {
        let mut out = b"HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nConnection: close\r\n".to_vec();
        if length {
            out.extend(format!("Content-Length: {}\r\n", body.len()).into_bytes());
        }
        out.extend(b"\r\n");
        out.extend(body);
        out
    }

    fn sha256_hex(data: &[u8]) -> String {
        Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn a_full_log_halves_at_a_line_even_when_the_middle_is_inside_a_character() {
        let root = scratch("log-half");
        let path = root.join(LOG_FILE);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let line = "Synced stars \u{b7} 0 starred\n";
        let mut text = line.repeat(LOG_LIMIT as usize / line.len() + 2);
        while text.is_char_boundary(text.len() / 2) {
            text.insert(0, 'x');
        }
        assert!(!text.is_char_boundary(text.len() / 2));
        std::fs::write(&path, &text).unwrap();
        log(&root, "after");
        let kept = std::fs::read_to_string(&path).unwrap();
        assert!(kept.len() < text.len() / 2 + line.len() + 64);
        assert!(kept.starts_with("Synced stars"));
        assert!(kept.trim_end().ends_with(" after"));
        std::fs::remove_dir_all(&root).ok();
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("swofty-catalog-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
        head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }

    #[test]
    fn follows_the_registry_redirect_to_the_cdn() {
        let body = b"PK fake addon bytes".repeat(1000);
        let cdn = serve(vec![ok(&body, true)]);
        let location = format!("{}/addons/x/1.0.0/k/x-1.0.0.swoftyaddon", cdn.url);
        let registry = serve(vec![
            format!(
                "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .into_bytes(),
        ]);
        let dir = scratch("redirect");
        let to = dir.join("x.zip");
        let mut v = version("1.0.0", None);
        v.url = format!("{}/v1/addons/x/versions/1.0.0/download", registry.url);
        v.size = body.len() as u64;
        v.sha256 = sha256_hex(&body);
        download(&v, &to, &|_| {}).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), body);
        let first = registry.requests.lock().unwrap()[0].clone();
        assert!(
            first.starts_with("GET /v1/addons/x/versions/1.0.0/download "),
            "{first}"
        );
        let second = cdn.requests.lock().unwrap()[0].clone();
        assert!(
            second.starts_with("GET /addons/x/1.0.0/k/x-1.0.0.swoftyaddon "),
            "{second}"
        );
        assert_eq!(header(&second, "user-agent"), Some(agent_name()));
        assert_eq!(header(&second, "host"), cdn.url.strip_prefix("http://"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn refuses_downloads_over_the_limit_or_longer_than_listed() {
        let dir = scratch("limits");
        let to = dir.join("x.zip");
        let mut v = version("1.0.0", None);
        v.url = "http://127.0.0.1:9/never-called".into();
        v.size = DOWNLOAD_LIMIT + 1;
        let over = download(&v, &to, &|_| {}).unwrap_err();
        assert!(over.to_string().contains("download limit"), "{over}");
        v.size = DOWNLOAD_LIMIT;
        assert!(within_limit(&v).is_ok());

        let body = b"0123456789".repeat(10);
        v.size = 50;
        v.sha256 = sha256_hex(&body[..50]);
        let declared = serve(vec![ok(&body, true)]);
        v.url = format!("{}/d", declared.url);
        let told = download(&v, &to, &|_| {}).unwrap_err();
        assert!(told.to_string().contains("the server sends 100 bytes"), "{told}");

        let streamed = serve(vec![ok(&body, false)]);
        v.url = format!("{}/d", streamed.url);
        let long = download(&v, &to, &|_| {}).unwrap_err();
        assert!(long.to_string().contains("larger than the 50 bytes"), "{long}");

        let exact = serve(vec![ok(&body[..50], false)]);
        v.url = format!("{}/d", exact.url);
        download(&v, &to, &|_| {}).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), &body[..50]);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// `answer` without its last `short` bytes.
    fn cut(mut answer: Vec<u8>, short: usize) -> Vec<u8> {
        answer.truncate(answer.len() - short);
        answer
    }

    fn rest(body: &[u8], from: usize) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len() - 1,
            body.len(),
            body.len() - from
        )
        .into_bytes();
        out.extend(&body[from..]);
        out
    }

    #[test]
    fn resumes_a_download_the_connection_cut_off() {
        let body = b"0123456789abcdef".repeat(4096);
        let served = serve(vec![
            cut(ok(&body, true), body.len() - 20_000),
            cut(rest(&body, 20_000), body.len() - 40_000),
            rest(&body, 40_000),
        ]);
        let dir = scratch("resume");
        let to = dir.join("x.zip");
        let mut v = version("1.0.0", None);
        v.url = format!("{}/d", served.url);
        v.size = body.len() as u64;
        v.sha256 = sha256_hex(&body);
        download(&v, &to, &|_| {}).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), body);
        let heads = served.requests.lock().unwrap().clone();
        assert_eq!(heads.len(), 3);
        assert_eq!(header(&heads[0], "range"), None);
        assert_eq!(header(&heads[1], "range"), Some("bytes=20000-"));
        assert_eq!(header(&heads[2], "range"), Some("bytes=40000-"));
        assert_eq!(header(&heads[2], "accept-encoding"), Some("identity"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn starts_over_when_the_server_ignores_the_range() {
        let body = b"0123456789abcdef".repeat(4096);
        let served = serve(vec![cut(ok(&body, true), body.len() - 20_000), ok(&body, true)]);
        let dir = scratch("restart");
        let to = dir.join("x.zip");
        let mut v = version("1.0.0", None);
        v.url = format!("{}/d", served.url);
        v.size = body.len() as u64;
        v.sha256 = sha256_hex(&body);
        let seen = Mutex::new(Vec::new());
        download(&v, &to, &|s| seen.lock().unwrap().push(s)).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), body);
        assert!(seen.lock().unwrap().contains(&Stage::Downloading(0)));
        assert_eq!(
            header(&served.requests.lock().unwrap()[1], "range"),
            Some("bytes=20000-")
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_resumed_download_still_checks_the_sha256() {
        let body = b"0123456789abcdef".repeat(4096);
        let mut other = body.clone();
        other[50_000] ^= 1;
        let served = serve(vec![
            cut(ok(&body, true), body.len() - 20_000),
            rest(&other, 20_000),
        ]);
        let dir = scratch("resume-sha");
        let to = dir.join("x.zip");
        let mut v = version("1.0.0", None);
        v.url = format!("{}/d", served.url);
        v.size = body.len() as u64;
        v.sha256 = sha256_hex(&body);
        let e = download(&v, &to, &|_| {}).unwrap_err().to_string();
        assert!(e.contains("SHA-256"), "{e}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn gives_advice_when_the_download_keeps_breaking() {
        let body = b"0123456789abcdef".repeat(4096);
        let served = serve(vec![cut(ok(&body, true), body.len()); 4]);
        let dir = scratch("broken");
        let to = dir.join("x.zip");
        let mut v = version("1.0.0", None);
        v.url = format!("{}/d", served.url);
        v.size = body.len() as u64;
        v.sha256 = sha256_hex(&body);
        let e = download(&v, &to, &|_| {}).unwrap_err().to_string();
        let (advice, raw) = e.split_once('\n').unwrap();
        assert_eq!(advice, transfer::ADVICE);
        assert!(raw.starts_with(&format!("({}: ", v.url)), "{e}");
        assert_eq!(served.requests.lock().unwrap().len(), 4);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn does_not_retry_an_http_error() {
        let served = serve(vec![
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        ]);
        let dir = scratch("404");
        let mut v = version("1.0.0", None);
        v.url = format!("{}/d", served.url);
        v.size = 10;
        let e = download(&v, &dir.join("x.zip"), &|_| {}).unwrap_err().to_string();
        assert_eq!(e, format!("{}: HTTP 404", v.url));
        assert_eq!(served.requests.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn gives_large_downloads_time_by_size() {
        assert_eq!(body_timeout(0), DOWNLOAD_FLOOR);
        assert_eq!(body_timeout(200 * 1024 * 1024), DOWNLOAD_FLOOR);
        assert_eq!(body_timeout(1024 * 1024 * 1024), Duration::from_secs(8192));
        assert_eq!(body_timeout(DOWNLOAD_LIMIT), Duration::from_secs(49152));
    }

    #[test]
    fn gives_the_catalog_time_by_size() {
        assert_eq!(catalog_timeout(0), CATALOG_FLOOR);
        assert_eq!(catalog_timeout(200 * 1024), CATALOG_FLOOR);
        assert_eq!(catalog_timeout(CATALOG_LIMIT), Duration::from_secs(128));
        let dir = scratch("waits");
        assert_eq!(Waits::catalog(&dir).body, CATALOG_FLOOR);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reads_a_slow_catalog_body_past_the_response_wait() {
        let body = catalog_json(8 * 1024);
        let registry = serve_slowly(vec![(Duration::ZERO, ok(&body, true))]);
        let dir = scratch("slow");
        let url = format!("{}/v1/addons", registry.url);
        let addons = fetch_from(&dir, &url, waits(200, 10_000)).unwrap();
        assert_eq!(addons[0].id, "x");
        assert_eq!(cached(&dir).unwrap(), addons);
        assert_eq!(registry.requests.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn addon_details_retry_one_gateway_failure_only() {
        let gateway = b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
        let registry = serve(vec![gateway.clone(), ok(b"recovered", true)]);
        assert_eq!(
            addon_details(&registry.url, None)
                .unwrap()
                .read_to_string()
                .unwrap(),
            "recovered"
        );
        assert_eq!(registry.requests.lock().unwrap().len(), 2);

        let down = serve(vec![gateway.clone(), gateway]);
        assert!(matches!(addon_details(&down.url, None), Err(Trouble::Failed(t)) if t.ends_with("HTTP 502")));
        assert_eq!(down.requests.lock().unwrap().len(), 2);

        let missing = serve(vec![
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        ]);
        assert!(
            matches!(addon_details(&missing.url, None), Err(Trouble::Failed(t)) if t.ends_with("HTTP 404"))
        );
        assert_eq!(missing.requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn tries_the_catalog_once_more_when_the_registry_is_unreachable() {
        let body = catalog_json(0);
        let registry = serve_slowly(vec![
            (Duration::from_secs(5), ok(&body, true)),
            (Duration::ZERO, ok(&body, true)),
        ]);
        let dir = scratch("retry");
        let url = format!("{}/v1/addons", registry.url);
        let addons = fetch_from(&dir, &url, waits(500, 5_000)).unwrap();
        assert_eq!(addons[0].id, "x");
        assert_eq!(registry.requests.lock().unwrap().len(), 2);

        let body = catalog_json(8 * 1024);
        let stalled = serve_slowly(vec![
            (Duration::ZERO, ok(&body, true)),
            (Duration::ZERO, ok(&body, true)),
            (Duration::ZERO, ok(&body, true)),
        ]);
        let url = format!("{}/v1/addons", stalled.url);
        let e = fetch_from(&dir, &url, waits(500, 150)).unwrap_err();
        assert!(
            matches!(&e, Trouble::Offline(t) if t.contains("timeout")),
            "{e:?}"
        );
        assert_eq!(stalled.requests.lock().unwrap().len(), 2);

        let missing = serve(vec![
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        ]);
        let url = format!("{}/v1/addons", missing.url);
        let e = fetch_from(&dir, &url, waits(500, 5_000)).unwrap_err();
        assert_eq!(e, Trouble::Failed(format!("{url}: HTTP 404")));
        assert_eq!(missing.requests.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn subcategories_are_read_for_cars_and_nothing_breaks_without_them() {
        let text = r#"{"addons":[
            {"id":"a.both","name":"Both","category":"cars",
             "subcategories":["my-team","liveries","liveries","wheels",7]},
            {"id":"a.old","name":"Old","category":"liveries","subcategories":["liveries"]},
            {"id":"a.none","name":"None","category":"cars"},
            {"id":"a.null","name":"Null","category":"cars","subcategories":null},
            {"id":"a.odd","name":"Odd","category":"cars","subcategories":"liveries"},
            {"id":"a.track","name":"Track","category":"tracks","subcategories":["liveries"]}]}"#;
        let addons = parse(text).unwrap();
        let parts: Vec<_> = addons.iter().map(Addon::subcategories).collect();
        assert_eq!(parts[0], [Subcategory::Liveries, Subcategory::MyTeam]);
        assert_eq!(parts[1], [Subcategory::Liveries]);
        assert!(parts[2..].iter().all(Vec::is_empty));
        let saved = serde_json::to_string(&addons[2]).unwrap();
        assert!(!saved.contains("subcategories"));
    }

    #[test]
    fn reads_the_registry_catalog() {
        let text = r#"{"addons":[{"id":"swofty.career-editor","name":"Career Mode Editor","author":"Swofty",
            "summary":"s","description":"","category":"tracks","kind":["native"],"homepage":null,
            "icon":null,"publishers":[{"id":"1","name":"swofty","avatar":null}],"downloads":12,
            "created_at":"2026-10-22T10:00:00Z","updated_at":"2026-10-23T01:00:00Z",
            "latest":{"version":"0.2.3","launcher":">=1.2.0","game":"F1 25","size":10,"sha256":"ab",
            "url":"http://x/d","published_at":"","changelog":"","native":true,"yanked":false},
            "versions":[{"version":"0.2.3","launcher":null,"game":"F1 25","size":10,"sha256":"ab",
            "url":"http://x/d","published_at":"","changelog":"- fix","native":true,"yanked":false}],
            "extra":1}]}"#;
        let addons = parse(text).unwrap();
        assert_eq!(addons[0].downloads, 12);
        assert_eq!(addons[0].category_label().as_deref(), Some("Tracks"));
        assert!(addons[0].native(&launcher("1.3.7")));
        assert_eq!(addons[0].listed().len(), 1);
        assert_eq!(addons[0].kind_labels(), ["Code"]);
        assert_eq!(addons[0].stars, 0);
        assert!(parse("<html>").is_none());
    }

    #[test]
    fn a_comment_count_reads_leniently() {
        let count = |field: &str| {
            let text = format!(r#"{{"addons":[{{"id":"a","name":"A"{field}}}]}}"#);
            parse(&text).unwrap()[0].comments
        };
        assert_eq!(count(r#","comments":31"#), 31);
        assert_eq!(count(""), 0);
        assert_eq!(count(r#","comments":null"#), 0);
        assert_eq!(count(r#","comments":"7""#), 0);
        assert_eq!(count(r#","comments":-2"#), 0);
        assert_eq!(count(r#","comments":99999999999"#), u32::MAX);
    }

    #[test]
    fn platforms_are_the_listed_ones_and_absent_means_none() {
        let version =
            |platforms: &str| format!(r#"{{"version":"1.0.0","size":1,"sha256":"","url":"u"{platforms}}}"#);
        let listed = |platforms: &str| {
            let text = format!(
                r#"{{"addons":[{{"id":"a.b","name":"B","latest":{}}}]}}"#,
                version(platforms)
            );
            parse(&text).unwrap().remove(0)
        };
        assert!(listed("").platforms().is_empty());
        assert!(listed(r#","platforms":null"#).platforms().is_empty());
        assert!(listed(r#","platforms":[]"#).platforms().is_empty());
        assert_eq!(
            listed(r#","platforms":["ea","steam","ea","gog"]"#).platforms(),
            [Platform::Steam, Platform::Ea]
        );
        assert!(listed(r#","platforms":"steam""#).platforms().is_empty());
    }

    #[test]
    fn reads_which_addons_work_in_career_rooms() {
        let version = |v: &str, coop: &str| {
            format!(r#"{{"version":"{v}","launcher":">=1.0.0","size":1,"sha256":"","url":"u"{coop}}}"#)
        };
        let text = format!(
            r#"{{"addons":[{{"id":"a.room","name":"R","coop_only":true,"latest":{}}},
            {{"id":"a.said","name":"S","latest":{},"versions":[{},{}]}},
            {{"id":"a.plain","name":"P","latest":{}}}]}}"#,
            version("1.0.0", r#","coop":true"#),
            version("2.0.0", r#","coop":true"#),
            version("2.0.0", r#","coop":true"#),
            version("1.0.0", ""),
            version("1.0.0", ""),
        );
        let addons = parse(&text).unwrap();
        assert!(addons[0].coop_only && addons[0].coop(&launcher("1.0.0")));
        assert!(!addons[1].coop_only && addons[1].coop(&launcher("1.0.0")));
        assert!(!addons[1].versions[1].coop);
        assert!(!addons[2].coop_only && !addons[2].coop(&launcher("1.0.0")));
        let saved = serde_json::to_value(&addons[2]).unwrap();
        assert!(saved.get("coop_only").is_none() && saved["latest"].get("coop").is_none());
    }

    #[test]
    fn source_url_is_the_listed_repository_when_it_is_https() {
        let listed = |repository: &str| {
            let text = format!(r#"{{"addons":[{{"id":"a.b","name":"B","repository":{repository}}}]}}"#);
            parse(&text).unwrap().remove(0)
        };
        assert_eq!(
            listed(r#""https://github.com/me/b""#).source_url(),
            Some("https://github.com/me/b")
        );
        assert_eq!(listed(r#""http://example.com/b""#).source_url(), None);
        assert_eq!(listed("null").source_url(), None);
        let without = parse(r#"{"addons":[{"id":"a.b","name":"B"}]}"#)
            .unwrap()
            .remove(0);
        assert_eq!(without.source_url(), None);
    }

    #[test]
    fn reads_and_writes_utc_times() {
        for t in [
            "1970-01-01T00:00:00Z",
            "2000-02-29T23:59:59Z",
            "2026-10-24T01:02:03Z",
        ] {
            assert_eq!(iso(epoch(t).unwrap()), t);
        }
        assert_eq!(epoch("2026-10-24T01:02:03.456Z"), epoch("2026-10-24T01:02:03Z"));
        assert_eq!(
            epoch("2026-10-24").map(iso).as_deref(),
            Some("2026-10-24T00:00:00Z")
        );
        assert!(epoch("soon").is_none());
        assert_eq!(iso_now().len(), "2026-10-24T01:02:03.456Z".len());
    }
}
