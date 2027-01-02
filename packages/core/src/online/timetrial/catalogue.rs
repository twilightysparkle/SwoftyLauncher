//! Time Trial laps are sent only when every addon the profile has on is Discover's own copy. A local or imported
//! addon, and a Discover copy changed since its install, holds a launch's laps here; a copy Discover no longer knows,
//! such as a version that was never published, is found by asking the boards server, `POST /v1/tt/addons/check`,
//! which refuses the same laps on upload.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::fingerprint::{LOCAL, REGISTRY};
use crate::addons::files::{self, INDEX_FILE, SinceInstall};
use crate::catalog;
use crate::game_folder::baseline::hex;
use crate::manifest::AddonManifest;
use crate::online::server::api::ApiError;
use crate::profile::Profile;
use crate::store::Store;
use crate::updates::managed;

/// The folder stamps of the copies found unchanged, so a launch reads an addon's files again only after one of them
/// has another size or time.
const UNCHANGED_FILE: &str = "state/tt-unchanged.json";
const ROUTE: &str = "/v1/tt/addons/check";
const TIMEOUT: Duration = Duration::from_secs(4);
const LIMIT: u64 = 256 * 1024;
const NAMED: usize = 4;
const NAME_CHARS: usize = 32;

/// An addon the profile has on that a player installs: neither built in nor the one the launcher keeps up to date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The SHA-256 of the Discover download this version was installed from.
    pub registry: Option<String>,
    /// Whether that download's folder was changed since. An install from before file lists has none to tell by, and
    /// counts as unchanged.
    pub changed: bool,
}

impl Installed {
    /// Whether this machine alone can tell that it is not Discover's copy.
    pub fn foreign(&self) -> bool {
        self.registry.is_none() || self.changed
    }

    pub fn wire(&self) -> Value {
        let mut doc = json!({"id": self.id, "version": self.version, "source": LOCAL});
        if let Some(sha) = &self.registry {
            doc["source"] = REGISTRY.into();
            doc["registry"] = sha.as_str().into();
        }
        if self.changed {
            doc["changed"] = true.into();
        }
        doc
    }
}

/// The addons `profile` has on, in its order. It reads their files, so keep it off the UI thread.
pub fn installed(store: &Store, profile: &Profile) -> crate::Result<Vec<Installed>> {
    if profile.is_vanilla() {
        return Ok(Vec::new());
    }
    let manifests = store.addons()?;
    let stamps = store.root.join(UNCHANGED_FILE);
    let kept: BTreeMap<String, String> = crate::read_json(&stamps).unwrap_or_default();
    let mut unchanged = kept.clone();
    let out = profile
        .enabled()
        .filter_map(|id| manifests.get(id))
        .filter(|m| !store.is_builtin(&m.id) && m.id != managed::ID)
        .map(|m| {
            let registry = catalog::installed_from(store, m);
            let changed = registry.is_some() && {
                let dir = store.addon_dir(&m.id);
                let now = stamp(&dir);
                kept.get(&m.id) != Some(&now) && {
                    let same = unchanged_since_install(&dir, m);
                    if same {
                        unchanged.insert(m.id.clone(), now);
                    }
                    !same
                }
            };
            Installed {
                id: m.id.clone(),
                name: m.name.clone(),
                version: m.version.to_string(),
                registry,
                changed,
            }
        })
        .collect();
    if unchanged != kept {
        crate::write_json_shared(&stamps, &unchanged).ok();
    }
    Ok(out)
}

/// A helper program may save settings and pictures beside itself, so in the folder of an addon with one only added
/// code, archives and registry files count.
fn unchanged_since_install(dir: &Path, m: &AddonManifest) -> bool {
    let found = match m.launcher {
        Some(_) => files::since_install_counting(dir, files::code_kind),
        None => files::since_install(dir),
    };
    found != SinceInstall::Changed
}

/// The names, sizes and times of the files in `dir`, the file list of its install among them.
fn stamp(dir: &Path) -> String {
    let mut names = files::walk(dir);
    names.push(INDEX_FILE.to_owned());
    names.sort();
    let mut h = Sha256::new();
    for name in names {
        let (len, at) = std::fs::metadata(dir.join(&name))
            .map(|m| {
                let at = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
                (m.len(), at.unwrap_or_default().as_nanos())
            })
            .unwrap_or_default();
        h.update(format!("{name}\0{len}\0{at}\0"));
    }
    hex(&h.finalize())
}

#[derive(Deserialize)]
struct Reply {
    foreign: Vec<Found>,
}

#[derive(Deserialize)]
struct Found {
    id: String,
}

/// The ids among `addons` that `server` does not take as Discover's copies.
pub fn ask(server: &str, addons: &[&Installed]) -> Result<Vec<String>, ApiError> {
    let server = server.trim().trim_end_matches('/');
    let body = json!({"addons": addons.iter().map(|a| a.wire()).collect::<Vec<_>>()}).to_string();
    let sent =
        crate::online::server::pool::post_that_reads(&format!("{server}{ROUTE}"), body.as_bytes(), |post| {
            post.header("User-Agent", "swofty-launcher")
                .header("Content-Type", "application/json")
                .config()
                .timeout_global(Some(TIMEOUT))
                .max_redirects(0)
                .http_status_as_error(false)
                .build()
        });
    let mut response = sent.map_err(|e| ApiError::network(format!("couldn't reach {server}: {e}")))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(LIMIT)
        .read_to_vec()
        .map_err(|e| ApiError::network(format!("reading the answer to POST {ROUTE}: {e}")))?;
    if !(200..300).contains(&status) {
        return Err(ApiError::from_body(status, &String::from_utf8_lossy(&body)));
    }
    let reply: Reply = serde_json::from_slice(&body).map_err(|e| ApiError {
        status,
        message: format!("the server's answer to POST {ROUTE} is not valid: {e}"),
        retry_after: None,
        offline: false,
    })?;
    Ok(reply.foreign.into_iter().map(|f| f.id).collect())
}

/// The names of the addons among `addons` that hold the laps. `ask` judges the ones that look like Discover's own
/// here; when it fails they count, and the server judges the upload.
pub fn held(
    addons: &[Installed],
    ask: impl FnOnce(&[&Installed]) -> Result<Vec<String>, ApiError>,
) -> Vec<String> {
    let clean: Vec<&Installed> = addons.iter().filter(|a| !a.foreign()).collect();
    let unknown = match clean.is_empty() {
        true => Vec::new(),
        false => ask(&clean).unwrap_or_default(),
    };
    addons
        .iter()
        .filter(|a| a.foreign() || unknown.iter().any(|id| id.eq_ignore_ascii_case(&a.id)))
        .map(|a| {
            let name = a.name.split_whitespace().collect::<Vec<_>>().join(" ");
            if name.is_empty() { a.id.clone() } else { name }
        })
        .collect()
}

/// [`held`] for the profile named `profile`, asking the server the launcher talks to.
pub fn for_store(store: &Store, profile: &str) -> crate::Result<Vec<String>> {
    let addons = installed(store, &store.profile(profile)?)?;
    Ok(held(&addons, |clean| ask(&catalog::base_url(), clean)))
}

/// The one line the game shows in Time Trial, or `None` with nothing held.
pub fn warning(names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let mut named: Vec<String> = names
        .iter()
        .take(NAMED)
        .map(|n| match n.char_indices().nth(NAME_CHARS) {
            Some((at, _)) => format!("{}...", &n[..at]),
            None => n.clone(),
        })
        .collect();
    if names.len() > NAMED {
        named.push(format!("{} more", names.len() - NAMED));
    }
    Some(format!(
        "Time Trial laps won't count. Not from Discover, or changed since install: {}. Turn off and restart.",
        named.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add_helper(store: &Store, id: &str) {
        add(store, id, Some("aa"));
        let dir = store.addons_dir().join(id);
        let manifest = json!({"schema_version":1,"id":id,"name":id,"version":"1.0.0","author":"Test",
            "launcher":{"program":{"linux":"bin/helper","windows":"bin/helper.exe"}}});
        std::fs::write(dir.join("swofty.json"), manifest.to_string()).unwrap();
        files::seal(&dir).unwrap();
    }

    fn add(store: &Store, id: &str, sha: Option<&str>) {
        let dir = store.addons_dir().join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = json!({"schema_version":1,"id":id,"name":id,"version":"1.0.0","author":"Test"});
        std::fs::write(dir.join("swofty.json"), manifest.to_string()).unwrap();
        if let Some(sha) = sha {
            files::seal(&dir).unwrap();
            let record = store.registry_install_path(id);
            std::fs::create_dir_all(record.parent().unwrap()).unwrap();
            std::fs::write(record, json!({"version":"1.0.0","sha256":sha}).to_string()).unwrap();
        }
    }

    #[test]
    fn local_and_changed_copies_are_held_and_the_server_judges_the_rest() {
        let root = std::env::temp_dir().join(format!("swofty-tt-catalogue-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let store = Store::new(root.clone());
        let mut p = Profile::new("p");
        for (id, sha) in [
            ("t.discover", Some("aa")),
            ("t.edited", Some("bb")),
            ("t.local", None),
            ("t.unpublished", Some("cc")),
            ("t.off", None),
        ] {
            add(&store, id, sha);
            p.set_enabled(id, id != "t.off").unwrap();
        }
        let read = || installed(&store, &p).unwrap();
        assert!(read().iter().all(|a| !a.changed));
        std::fs::write(store.addon_dir("t.edited").join("extra.dll"), "MZ").unwrap();
        let addons = read();
        let judged = held(&addons, |clean| {
            let ids: Vec<&str> = clean.iter().map(|a| a.id.as_str()).collect();
            assert_eq!(ids, ["t.discover", "t.unpublished"]);
            Ok(vec!["T.Unpublished".into()])
        });
        assert_eq!(judged, ["t.edited", "t.local", "t.unpublished"]);
        let offline = held(&addons, |_| Err(ApiError::network("offline")));
        assert_eq!(offline, ["t.edited", "t.local"]);
        assert_eq!(addons[1].wire()["changed"], true);
        assert_eq!(addons[2].wire()["source"], LOCAL);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_install_without_a_file_list_and_a_helpers_own_files_are_not_changes() {
        let root = std::env::temp_dir().join(format!("swofty-tt-catalogue-kept-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let store = Store::new(root.clone());
        add(&store, "t.old", Some("aa"));
        std::fs::remove_file(store.addon_dir("t.old").join(INDEX_FILE)).unwrap();
        add_helper(&store, "t.helper");
        let mut p = Profile::new("p");
        p.set_enabled("t.old", true).unwrap();
        p.set_enabled("t.helper", true).unwrap();
        let changed = || -> Vec<bool> { installed(&store, &p).unwrap().iter().map(|a| a.changed).collect() };
        assert_eq!(changed(), [false, false]);
        let dir = store.addon_dir("t.helper");
        std::fs::write(dir.join("settings.json"), "{}").unwrap();
        std::fs::write(dir.join("preview.png"), "png").unwrap();
        assert_eq!(changed(), [false, false]);
        std::fs::write(dir.join("extra.dll"), "MZ").unwrap();
        assert_eq!(changed(), [false, true]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_warning_names_the_addons_on_one_line() {
        assert_eq!(warning(&[]), None);
        let names: Vec<String> = ["A", "B", "C", "D", "E", "F"].map(String::from).into();
        assert_eq!(
            warning(&names).unwrap(),
            "Time Trial laps won't count. Not from Discover, or changed since install: A, B, C, D, 2 more. Turn off and restart."
        );
        let long = warning(&["é".repeat(40)]).unwrap();
        assert!(long.contains(&format!("{}...", "é".repeat(32))));
    }
}
