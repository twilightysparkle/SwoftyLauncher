//! What a profile plays, for a lobby to check that every player runs the same gameplay
//! content: the game build, each gameplay addon with its version and source, and the
//! values of their gameplay options. Cosmetic addons and options are left out.

use std::collections::BTreeMap;
use std::path::Path;

use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::addons::builtin::{CORE_DB, CORE_DLL, CORE_ID, CORE_MANIFEST, loader_dir, loader_files};
use crate::asset::Source as OpSource;
use crate::catalog;
use crate::game_folder::baseline::{Identity, hex, sha256_bytes};
use crate::game_folder::reading::{Files, ReadWatch, folder_sum, sorted};
use crate::manifest::{AddonManifest, Kind, Multiplayer};
use crate::profile::Profile;
use crate::store::Store;
use crate::{Result, read_json, write_json_shared};

pub const VERSION: u32 = 1;
/// Digests of the addon files [`fingerprint`] hashed, kept apart from the launch-time ones.
pub const HASHES_FILE: &str = "state/fingerprint-hashes.json";
/// What the last build of each profile made the game load, addon by addon; see [`Output`].
pub const OUTPUTS_FILE: &str = "state/fingerprint-outputs.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fingerprint {
    pub version: u32,
    /// The launcher that made it, for showing; the core's `builtin` source covers it.
    pub launcher: String,
    /// The digest covers `exe_sha256` only while `game_version` is unknown; `build_id` is for showing.
    pub game_build: Identity,
    /// F1 25's FileVersion, `major.minor.build.revision`, when the launcher could read it. EA and Steam
    /// exes of one version differ, so the digest and the comparison take it in place of `exe_sha256`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_version: Option<String>,
    /// Sorted by id.
    pub addons: Vec<AddonPrint>,
    /// Addon id to option id to value.
    pub options: BTreeMap<String, BTreeMap<String, Value>>,
    /// Whether the player owns the game's DLC; `None` while the launcher can't tell.
    pub dlc: Option<bool>,
    /// [`Fingerprint::canonical_digest`] when the fingerprint was made.
    pub digest: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AddonPrint {
    pub id: String,
    /// For showing; the digest leaves it out.
    pub name: String,
    pub version: Version,
    pub source: Source,
    /// The SHA-256 of the Addon Browser download the copy was installed from, which says what
    /// a fix installs; the digest and the comparison leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
    /// What the installed copy holds ([`copy_content`]), the same before and after a build; the digest
    /// and the comparison leave it out. `None` for a built-in addon, for a copy that couldn't be read and
    /// outside rooms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// For a built-in addon, what its part of the profile's last build made the game load, as
    /// [`Source::Built`] has it; until the profile is built, for an addon with a build hook, a
    /// SHA-256 of what the hook reads: its addon data and its state in the profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs: Option<String>,
    /// Its place in the load order among the gameplay addons that change game data, where
    /// a later one can override an earlier one; `None` for one that only loads code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<usize>,
    /// What its part of the last build is made of, for naming what differs from another copy;
    /// the digest leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Detail>,
    /// The stat id the core's registry gave each of the addon's records, by `<registry>:<record>`,
    /// as the install's `ids.json` held them when the fingerprint was made.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stat_ids: BTreeMap<String, i64>,
}

/// The parts and files of an addon's [`Output`], each as the first 12 hex digits of its
/// SHA-256, so two copies whose outputs differ can name the part or file that does.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Detail {
    /// Part label (an operation file kind, `declared`, `picks`, `fields`, `hook` or `native`)
    /// to its hash.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, String>,
    /// The hash of the read list (which files, not their contents) and its length.
    pub read_list: String,
    pub read_count: usize,
    /// One hash per read, in the read list's order; left out of a blob that would be too big.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<String>,
    /// The read paths, which stay on this side.
    #[serde(skip)]
    pub paths: Vec<String>,
    /// The stat id the build gave each row it added, by `<table>.<row>/<label>`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub row_ids: BTreeMap<String, i64>,
    /// The stat id of each track the addon adds whose row the game's database already had, such as one an install by
    /// hand left there, as `row_ids` names it. The digest leaves these out, so players whose games agree otherwise
    /// still do, and an older launcher or room module sees no difference it would stop at.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub game_rows: BTreeMap<String, i64>,
    /// What the addon's build step said it made, as the build log shows it. The digest leaves these out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
}

/// What the installed copy of an addon is, as a SHA-256 in hex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Its installed files: each one's path and SHA-256, in path order.
    Content(String),
    /// A DB Editor addon: the database operations and Driver Manager picks the build makes of
    /// its edits.
    Edits(String),
    /// Built into the launcher: its version and manifest, and for the core its database
    /// operations and DLL.
    Builtin(String),
    /// What its part of the profile's last build made the game load: the [`Output`] it made,
    /// with every file that output reads hashed by content. Taken in place of `Content` and
    /// `Edits` once the profile has been built.
    Built(String),
}

impl Fingerprint {
    pub fn new(
        game_build: Identity,
        game_version: Option<String>,
        mut addons: Vec<AddonPrint>,
        options: BTreeMap<String, BTreeMap<String, Value>>,
        dlc: Option<bool>,
    ) -> Self {
        addons.sort_by(|a, b| a.id.cmp(&b.id));
        let mut f = Self {
            version: VERSION,
            launcher: env!("CARGO_PKG_VERSION").into(),
            game_build,
            game_version,
            addons,
            options,
            dlc,
            digest: String::new(),
        };
        f.digest = f.canonical_digest();
        f
    }

    /// SHA-256 of the fingerprint as JSON with sorted keys and addons, each `order` as its rank
    /// among the placed addons, without `launcher`, `game_build.build_id`, `name`, `registry`,
    /// `content` or `digest`.
    pub fn canonical_digest(&self) -> String {
        let mut placed: Vec<(usize, &str)> = self
            .addons
            .iter()
            .filter_map(|a| Some((a.order?, a.id.as_str())))
            .collect();
        placed.sort();
        let rank = |id: &str| placed.iter().position(|(_, p)| *p == id);
        let mut addons: Vec<&AddonPrint> = self.addons.iter().collect();
        addons.sort_by(|a, b| a.id.cmp(&b.id));
        let addons: Vec<Value> = addons
            .into_iter()
            .map(|a| {
                let mut one = serde_json::json!({
                    "id": a.id,
                    "version": a.version.to_string(),
                    "source": a.source,
                    "inputs": a.inputs,
                    "order": rank(&a.id),
                });
                if !a.stat_ids.is_empty() {
                    one["stat_ids"] = serde_json::json!(a.stat_ids);
                }
                one
            })
            .collect();
        let game_build = match &self.game_version {
            Some(version) => serde_json::json!({ "version": version }),
            None => serde_json::json!({ "exe_sha256": self.game_build.exe_sha256.to_ascii_lowercase() }),
        };
        let doc = serde_json::json!({
            "version": self.version,
            "game_build": game_build,
            "addons": addons,
            "options": self.options,
            "dlc": self.dlc,
        });
        sha256_bytes(&serde_json::to_vec(&sorted(doc)).expect("serialisable"))
    }

    /// The fingerprint with each addon's stat ids as `ids`, the core's `ids.json`, holds them: what
    /// [`fingerprint`] makes after the core wrote new ids, without hashing the addon files again.
    pub fn with_registry_ids(mut self, ids: &Value) -> Self {
        for a in &mut self.addons {
            a.stat_ids = stat_ids_of(ids, &a.id);
        }
        Self::new(
            self.game_build,
            self.game_version,
            self.addons,
            self.options,
            self.dlc,
        )
    }
}

/// The ids `doc`, the core's `ids.json`, holds for the records of `addon`, by `<registry>:<record>`.
pub fn stat_ids_of(doc: &Value, addon: &str) -> BTreeMap<String, i64> {
    let prefix = format!("{addon}/");
    let mut out = BTreeMap::new();
    let Some(registries) = doc["ids"].as_object() else {
        return out;
    };
    for (registry, records) in registries {
        let Some(records) = records.as_object() else {
            continue;
        };
        for (record, entry) in records.iter().filter(|(r, _)| r.starts_with(&prefix)) {
            if let Some(id) = entry.as_i64().or_else(|| entry["id"].as_i64()) {
                out.insert(format!("{registry}:{record}"), id);
            }
        }
    }
    out
}

/// The core's stat-id store, `ids.json` in the data folder `data`, or `Null` when there is none to read.
pub fn registry_ids(data: &Path) -> Value {
    crate::stdlib::reports::found(data, None, crate::stdlib::reports::IDS)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .unwrap_or(Value::Null)
}

/// The fingerprint of `profile` as its build would load it, on the game `game_build` of F1 25 `game_version`.
pub fn fingerprint(
    store: &Store,
    profile: &Profile,
    game_build: &Identity,
    game_version: Option<String>,
) -> Result<Fingerprint> {
    printed(store, profile, game_build, game_version, &[], None)
}

/// [`fingerprint`] for a room, with the cosmetic addons `compared` names printed as gameplay ones are, and what
/// each copy holds. `watch` says how far it has read and can stop it.
pub(super) fn comparing(
    store: &Store,
    profile: &Profile,
    game_build: &Identity,
    game_version: Option<String>,
    compared: &[String],
    watch: &ReadWatch,
) -> Result<Fingerprint> {
    printed(store, profile, game_build, game_version, compared, Some(watch))
}

fn printed(
    store: &Store,
    profile: &Profile,
    game_build: &Identity,
    game_version: Option<String>,
    compared: &[String],
    room: Option<&ReadWatch>,
) -> Result<Fingerprint> {
    let registry_ids = registry_ids(&store.root);
    let installed = store.addons()?;
    let load = crate::profile::resolver::resolve(profile, &installed)?.order;
    let mut hashes = Files::open(
        store.root.join(HASHES_FILE),
        room.unwrap_or(&ReadWatch::default()),
    );
    let counts = |m: &&AddonManifest| m.multiplayer() != Multiplayer::Cosmetic || compared.contains(&m.id);
    if room.is_some() {
        for m in load.iter().map(|id| &installed[id]).filter(counts) {
            hashes.plan(&m.id, &store.addons_dir().join(&m.id));
        }
    }
    let mut outputs: BTreeMap<String, BTreeMap<String, Output>> =
        read_json(&store.root.join(OUTPUTS_FILE)).unwrap_or_default();
    let built = outputs.remove(&profile.name).unwrap_or_default();
    let mut addons = Vec::new();
    let mut options = BTreeMap::new();
    let mut place = 0;
    for m in load.iter().map(|id| &installed[id]).filter(counts) {
        hashes.start(&m.id)?;
        let order = changes_data(m).then(|| {
            place += 1;
            place - 1
        });
        let output = built
            .get(&m.id)
            .map(|o| o.digest(store, &m.id, &mut hashes))
            .transpose()?;
        let detail = output.as_ref().map(|(_, d)| d.clone());
        let builtin = store.is_builtin(&m.id);
        let (source, inputs) = match output.map(|(digest, _)| digest) {
            Some(o) if builtin => (source(store, m, &mut hashes)?, Some(o)),
            Some(o) => (Source::Built(o), None),
            None => (
                source(store, m, &mut hashes)?,
                hook_inputs(store, m, profile, &mut hashes)?,
            ),
        };
        addons.push(AddonPrint {
            id: m.id.clone(),
            name: m.name.clone(),
            version: m.version.clone(),
            source,
            registry: (!crate::dbedit::package::is_package(store, &m.id))
                .then(|| catalog::installed_from(store, m))
                .flatten(),
            content: room.and_then(|_| copy_content(store, m, &mut hashes)),
            inputs,
            order,
            detail,
            stat_ids: stat_ids_of(&registry_ids, &m.id),
        });
        let values = counted_options(m, profile);
        if !values.is_empty() {
            options.insert(m.id.clone(), values);
        }
        hashes.end();
    }
    hashes.finish()?;
    Ok(Fingerprint::new(
        game_build.clone(),
        game_version,
        addons,
        options,
        None,
    ))
}

/// Every option value of `m` the match counts, as `profile` has it.
pub(super) fn counted_options(m: &AddonManifest, profile: &Profile) -> BTreeMap<String, Value> {
    m.options
        .iter()
        .filter(|o| o.multiplayer != Some(Multiplayer::Cosmetic))
        .map(|o| {
            let v = profile.option(m, o);
            (o.id.clone(), o.normalise(&v).unwrap_or(v))
        })
        .collect()
}

fn changes_data(m: &AddonManifest) -> bool {
    let o = &m.operations;
    let ops = [&o.database, &o.erp, &o.ui, &o.assets]
        .iter()
        .any(|l| !l.is_empty())
        || !o.files.is_empty();
    ops || m.launcher.as_ref().is_some_and(|l| l.build) || m.kind.iter().any(|k| *k != Kind::Native)
}

fn core_print(h: &mut Sha256, dll: Option<&str>, switched: Option<&str>) {
    h.update(format!("dll {}\0", dll.unwrap_or("none")));
    h.update(CORE_MANIFEST);
    h.update(CORE_DB);
    if let Some(switched) = switched {
        h.update(format!("\0{switched}"));
    }
}

fn source(store: &Store, m: &AddonManifest, hashes: &mut Files) -> Result<Source> {
    if store.is_builtin(&m.id) {
        let mut h = Sha256::new();
        h.update(format!("launcher {}\0", env!("CARGO_PKG_VERSION")));
        if m.id == CORE_ID {
            let dll = loader_dir().map(|d| d.join(CORE_DLL)).filter(|p| p.is_file());
            let dll = dll.map(|p| hashes.sha256(&p)).transpose()?;
            let build = crate::games::by_id(&m.compat.game).and_then(|g| g.build);
            core_print(&mut h, dll.as_deref(), build.and_then(|b| b.switched()));
        } else {
            h.update(serde_json::to_vec(m).expect("serialisable"));
        }
        return Ok(Source::Builtin(hex(&h.finalize())));
    }
    if let Some(sha) = edits_sha(store, m) {
        return Ok(Source::Edits(sha));
    }
    content_hash(&store.addons_dir().join(&m.id), hashes).map(Source::Content)
}

/// What one addon's part of a build made the game load: a SHA-256 of the operations, fields,
/// screens and plugin list it produced, and the files those read. A fingerprint hashes the
/// files by content, so an addon prints the same however it was installed, and files the
/// build never reads, such as logs, import reports and import history, don't count.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Output {
    pub made: String,
    pub reads: Vec<Read>,
    /// `made` split by part label, as [`Detail::parts`] carries them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, String>,
    /// The stat id the build gave each row the addon added, by `<table>.<row>/<label>`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub row_ids: BTreeMap<String, i64>,
    /// The stat id of each track the addon adds whose row the game's database already had, such as one an install by
    /// hand left there, as `row_ids` names it. The digest leaves these out, so players whose games agree otherwise
    /// still do, and an older launcher or room module sees no difference it would stop at.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub game_rows: BTreeMap<String, i64>,
    /// What the addon's build step said it made, as [`Detail::lines`] carries them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    /// The build left out the addon's database ops because they break the game's line-ups, so the game database
    /// differs from that of a build that kept them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_out_db: bool,
}

/// A file or folder an [`Output`] reads, as the operation names it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Read {
    pub addon: String,
    pub source: OpSource,
}

impl Output {
    /// The output's digest, and its [`Detail`]; `id` is the addon the output is of.
    fn digest(&self, store: &Store, id: &str, hashes: &mut Files) -> Result<(String, Detail)> {
        let mut h = Sha256::new();
        let mut list = Sha256::new();
        let mut detail = Detail {
            parts: self.parts.iter().map(|(k, v)| (k.clone(), short(v))).collect(),
            read_count: self.reads.len(),
            row_ids: self.row_ids.clone(),
            game_rows: self.game_rows.clone(),
            lines: self.lines.clone(),
            ..Detail::default()
        };
        h.update(&self.made);
        if !self.row_ids.is_empty() {
            h.update(b"\nrow ids\0");
            h.update(serde_json::to_vec(&self.row_ids).expect("serialisable"));
        }
        if self.left_out_db {
            h.update(b"\nleft out db");
            detail.parts.insert("database left out".into(), "yes".into());
        }
        for r in &self.reads {
            let (root, rel) = (r.source.root, &r.source.path);
            let name = format!("\n{}\0{root:?}\0{rel}", r.addon);
            h.update(&name);
            list.update(&name);
            let mut one = Sha256::new();
            let path = r
                .source
                .resolve(&crate::build::source_dir(store, &r.addon, root))?;
            let mut feed = |text: String| {
                h.update(&text);
                one.update(&text);
            };
            if path.is_dir() {
                for (rel, file) in loader_files(&path)? {
                    if !rel.split('/').any(|c| c.starts_with('.')) {
                        feed(format!("\0{rel}\0{}", hashes.sha256(&file)?));
                    }
                }
            } else if path.is_file() {
                feed(format!("\0{}", hashes.sha256(&path)?));
            } else {
                feed("\0missing".into());
            }
            detail.reads.push(short(&hex(&one.finalize())));
            detail.paths.push(match r.addon == id {
                true => rel.clone(),
                false => format!("{}:{rel}", r.addon),
            });
        }
        detail.read_list = short(&hex(&list.finalize()));
        Ok((hex(&h.finalize()), detail))
    }
}

fn short(digest: &str) -> String {
    digest.get(..12).unwrap_or(digest).to_owned()
}

/// Collects an addon's [`Output`] as the build makes it.
#[derive(Default)]
pub struct OutputBuilder {
    made: Sha256,
    parts: BTreeMap<String, Sha256>,
    reads: BTreeMap<(String, String), OpSource>,
    lines: Vec<String>,
}

/// How many build step lines, and how many characters of each, an [`Output`] keeps.
const LINES: usize = 6;
const LINE_CHARS: usize = 160;

impl OutputBuilder {
    pub fn made(&mut self, what: &str, value: &impl Serialize) {
        let json = serde_json::to_vec(value).expect("serialisable");
        for h in [&mut self.made, self.parts.entry(what.to_owned()).or_default()] {
            h.update(format!("{what}\0"));
            h.update(&json);
            h.update(b"\n");
        }
    }

    pub fn reads(&mut self, addon: &str, source: &OpSource) {
        let key = format!("{:?}/{}", source.root, source.path);
        self.reads.insert((addon.to_owned(), key), source.clone());
    }

    pub fn line(&mut self, text: &str) {
        if self.lines.len() < LINES {
            self.lines.push(text.chars().take(LINE_CHARS).collect());
        }
    }

    pub fn finish(self) -> Output {
        Output {
            made: hex(&self.made.finalize()),
            reads: self
                .reads
                .into_iter()
                .map(|((addon, _), source)| Read { addon, source })
                .collect(),
            parts: self
                .parts
                .into_iter()
                .map(|(label, h)| (label, hex(&h.finalize())))
                .collect(),
            row_ids: BTreeMap::new(),
            game_rows: BTreeMap::new(),
            lines: self.lines,
            left_out_db: false,
        }
    }
}

/// Keeps what the build of `profile` made the game load, in place of its previous build's.
pub fn record_outputs(store: &Store, profile: &str, outputs: BTreeMap<String, Output>) -> Result<()> {
    let path = store.root.join(OUTPUTS_FILE);
    let mut all: BTreeMap<String, BTreeMap<String, Output>> = read_json(&path).unwrap_or_default();
    all.insert(profile.to_owned(), outputs);
    write_json_shared(&path, &all)
}

/// A DB Editor addon's database operations and Driver Manager picks, as one SHA-256.
fn edits_sha(store: &Store, m: &AddonManifest) -> Option<String> {
    if !crate::dbedit::package::is_package(store, &m.id) {
        return None;
    }
    let p = crate::dbedit::package::Package::open(store, &m.id).ok()?;
    let built = serde_json::json!({
        "ops": p.edits.to_ops(),
        "picks": crate::dbedit::driver_manager::picks(&p.edits),
    });
    let text = serde_json::to_vec(&sorted(built)).expect("serialisable");
    Some(sha256_bytes(&text))
}

/// How many hex digits of its SHA-256 a copy's contents go by.
const CONTENT_CHARS: usize = 32;

/// What the installed copy of `m` holds, by its files' paths and bytes, so the same files packed twice are the
/// same copy ([`same_copy`] compares two). The manifest counts without its `origin`, which names the player's own
/// download. Logs, notes and hidden files don't count: neither the build nor the game loads them, though a
/// difference in one that an addon's own program reads goes unnoticed. A mod the Simplified Importer made leads
/// with the file it was made from: `import:<start of its SHA-256>:<contents>`. Any other addon with a helper
/// program names no file, `import::<contents>`: the helper runs in the addon's folder and may write there, so
/// other contents don't show another copy. `None`, with a log line, for a copy that can't be read.
fn copy_content(store: &Store, m: &AddonManifest, hashes: &mut Files) -> Option<String> {
    if store.is_builtin(&m.id) {
        return None;
    }
    let sha = copy_sha(store, m, hashes)
        .inspect_err(|e| {
            super::client::line(format!("fingerprint: couldn't read the files of {}: {e}", m.id))
        })
        .ok()?;
    let sha = sha.get(..CONTENT_CHARS).unwrap_or(&sha);
    if !crate::addons::imported::is_import(m) {
        let helper = m.launcher.as_ref().is_some_and(|l| !l.program.is_empty());
        return Some(if helper {
            format!("{IMPORT}:{sha}")
        } else {
            sha.to_owned()
        });
    }
    let from = m
        .origin
        .as_ref()
        .and_then(|o| o.sha256.as_deref())
        .unwrap_or_default();
    let from = from.get(..IMPORT_CHARS).unwrap_or_default().to_ascii_lowercase();
    Some(format!("{IMPORT}{from}:{sha}"))
}

fn copy_sha(store: &Store, m: &AddonManifest, hashes: &mut Files) -> Result<String> {
    if let Some(sha) = edits_sha(store, m) {
        return Ok(sha);
    }
    folder_sum(&store.addons_dir().join(&m.id), hashes)
}

const IMPORT: &str = "import:";
/// How many hex digits of its SHA-256 an imported file goes by.
const IMPORT_CHARS: usize = 16;

/// Whether two copies' [`AddonPrint::content`] are the same. `None` when that can't be told: two players who
/// import one file may get other bytes, from another version of the importer for one, and an addon's helper may
/// have written in its folder.
pub fn same_copy(a: &str, b: &str) -> Option<bool> {
    let parts = |c: &str| match c.strip_prefix(IMPORT).and_then(|c| c.split_once(':')) {
        Some((from, sha)) => (Some(from.to_owned()), sha.to_owned()),
        None => (None, c.to_owned()),
    };
    let ((a_from, a), (b_from, b)) = (parts(a), parts(b));
    if a == b {
        return Some(true);
    }
    match (a_from, b_from) {
        (Some(a), Some(b)) if a == b || a.is_empty() || b.is_empty() => None,
        _ => Some(false),
    }
}

/// SHA-256 over each file under `dir` as `path\0sha256\n`, paths relative with `/`, in order.
/// The file list an install writes is left out.
pub fn content_hash(dir: &Path, hashes: &mut Files) -> Result<String> {
    let mut h = Sha256::new();
    for (rel, path) in loader_files(dir)?
        .into_iter()
        .filter(|(rel, _)| rel != crate::addons::files::INDEX_FILE)
    {
        h.update(format!("{rel}\0{}\n", hashes.sha256(&path)?));
    }
    Ok(hex(&h.finalize()))
}

/// The addon data files and profile state a build hook reads, leaving out hidden entries, `logs`
/// folders and `.log` and `.tmp` files. A JSON file or the state counts as [`settled`] JSON,
/// and one that holds only empty containers counts as absent.
fn hook_inputs(
    store: &Store,
    m: &AddonManifest,
    profile: &Profile,
    hashes: &mut Files,
) -> Result<Option<String>> {
    let builtin = store.builtins().iter().any(|b| b.addon.manifest().id == m.id);
    if !builtin && !m.launcher.as_ref().is_some_and(|l| l.build) {
        return Ok(None);
    }
    let mut h = Sha256::new();
    let dir = store.addon_data_dir(&m.id);
    let counters = m.id == crate::dbedit::driver_manager::ID;
    let volatile = |rel: &str| {
        rel.split('/').any(|c| c.starts_with('.') || c == "logs")
            || rel.ends_with(".log")
            || rel.ends_with(".tmp")
    };
    if dir.is_dir() {
        for (rel, path) in loader_files(&dir)?.into_iter().filter(|(rel, _)| !volatile(rel)) {
            let json = rel.ends_with(".json")
                && std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= JSON_INPUT_LIMIT);
            let parsed = json
                .then(|| std::fs::read(&path).ok())
                .flatten()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
            let sha = match parsed {
                Some(v) => match settled(v, counters) {
                    Some(v) => sha256_bytes(&serde_json::to_vec(&v).expect("serialisable")),
                    None => continue,
                },
                None => hashes.sha256(&path)?,
            };
            h.update(format!("{rel}\0{sha}\n"));
        }
    }
    let state = profile
        .state
        .get(&m.id)
        .cloned()
        .and_then(|v| settled(v, counters));
    h.update(format!(
        "\0state\0{}",
        serde_json::to_string(&state).expect("serialisable")
    ));
    Ok(Some(hex(&h.finalize())))
}

/// JSON addon data bigger than this is hashed as bytes.
const JSON_INPUT_LIMIT: u64 = 4 * 1024 * 1024;

/// `v` with sorted keys, and with `counters` without its top-level `next_*` id counters, as
/// Driver Manager keeps them. `None` when, `schema` and `schema_version` aside, it holds only
/// empty arrays and objects.
fn settled(v: Value, counters: bool) -> Option<Value> {
    fn empty(v: &Value) -> bool {
        match v {
            Value::Array(a) => a.is_empty(),
            Value::Object(o) => o.values().all(empty),
            _ => false,
        }
    }
    let v = match v {
        Value::Object(mut o) => {
            o.retain(|k, _| !(counters && k.starts_with("next_")));
            let bare = o
                .iter()
                .all(|(k, v)| k == "schema" || k == "schema_version" || empty(v));
            if bare {
                return None;
            }
            Value::Object(o)
        }
        v if empty(&v) => return None,
        v => v,
    };
    Some(sorted(v))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn store(name: &str) -> Store {
        let root = std::env::temp_dir().join(format!("swofty-fingerprint-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        Store::new(root)
    }

    fn put(store: &Store, manifest: Value, files: &[(&str, &str)]) {
        let dir = store.addons_dir().join(manifest["id"].as_str().unwrap());
        write(&dir, manifest, files);
    }

    fn write(dir: &Path, manifest: Value, files: &[(&str, &str)]) {
        std::fs::create_dir_all(dir).unwrap();
        let mut m = json!({
            "schema_version": 1,
            "name": manifest["id"],
            "version": "1.0.0",
            "author": "a",
            "compat": { "game": "f1_25" },
        });
        m.as_object_mut()
            .unwrap()
            .extend(manifest.as_object().unwrap().clone());
        std::fs::write(dir.join("swofty.json"), m.to_string()).unwrap();
        for (rel, text) in files {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }

    fn data(id: &str) -> Value {
        json!({ "id": id, "kind": ["database"], "operations": { "database": ["db/ops.json"] } })
    }

    fn code(id: &str) -> Value {
        json!({ "id": id, "kind": ["native"], "operations": { "native": [{ "dll": "native/x.dll" }] } })
    }

    fn profile(ids: &[&str]) -> Profile {
        let mut p = Profile::new("mp");
        for id in ids {
            p.set_enabled(id, true).unwrap();
        }
        p
    }

    fn game() -> Identity {
        Identity {
            build_id: "25251167".into(),
            exe_sha256: "a".repeat(64),
        }
    }

    fn ids(f: &Fingerprint) -> Vec<&str> {
        f.addons.iter().map(|a| a.id.as_str()).collect()
    }

    fn print(id: &str, version: &str, source: Source, order: Option<usize>) -> AddonPrint {
        AddonPrint {
            id: id.into(),
            name: format!("{id} name"),
            version: Version::parse(version).unwrap(),
            source,
            registry: None,
            content: None,
            inputs: None,
            order,
            detail: None,
            stat_ids: BTreeMap::new(),
        }
    }

    fn content(sha: &str) -> Source {
        Source::Content(sha.repeat(64))
    }

    fn installed_from(mut a: AddonPrint, sha: &str) -> AddonPrint {
        a.registry = Some(sha.repeat(64));
        a
    }

    fn options(entries: &[(&str, &str, Value)]) -> BTreeMap<String, BTreeMap<String, Value>> {
        let mut out: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
        for (addon, option, v) in entries {
            out.entry((*addon).into())
                .or_default()
                .insert((*option).into(), v.clone());
        }
        out
    }

    fn host() -> Fingerprint {
        Fingerprint::new(
            game(),
            None,
            vec![
                installed_from(print("t.a", "1.0.0", content("a"), Some(0)), "1"),
                installed_from(print("t.b", "2.0.0", content("b"), Some(1)), "2"),
                print("t.code", "1.0.0", content("c"), None),
            ],
            options(&[("t.a", "laps", json!(5)), ("t.a", "mode", json!("full"))]),
            None,
        )
    }

    #[test]
    fn digest_is_stable_and_ignores_names_and_listing_order() {
        let f = host();
        assert_eq!(
            f.digest,
            "9547802c5a3ed7f1f2ea3d12b22a21b6f96dbf61fe0f29b65f61fb860a96bbd9"
        );
        let mut shuffled = f.addons.clone();
        shuffled.reverse();
        shuffled[0].name = "Another name".into();
        let again = Fingerprint::new(game(), None, shuffled, f.options.clone(), None);
        assert_eq!(again.digest, f.digest);
        assert_eq!(ids(&again), ["t.a", "t.b", "t.code"]);

        let text = serde_json::to_string(&f).unwrap();
        let read: Fingerprint = serde_json::from_str(&text).unwrap();
        assert_eq!(read, f);
        assert_eq!(read.canonical_digest(), f.digest);

        let changed = |edit: &dyn Fn(&mut Fingerprint)| {
            let mut c = host();
            edit(&mut c);
            c.canonical_digest()
        };
        for d in [
            changed(&|c| c.addons[0].version = Version::new(1, 0, 1)),
            changed(&|c| c.addons[1].source = content("d")),
            changed(&|c| c.addons[1].inputs = Some("d".repeat(64))),
            changed(&|c| c.addons[0].order = Some(2)),
            changed(&|c| {
                c.options.get_mut("t.a").unwrap().insert("laps".into(), json!(6));
            }),
            changed(&|c| c.game_build.exe_sha256 = "b".repeat(64)),
            changed(&|c| c.game_version = Some("1.0.145.2472".into())),
            changed(&|c| c.dlc = Some(true)),
        ] {
            assert_ne!(d, f.digest);
        }
        assert_eq!(changed(&|c| c.addons[0].registry = None), f.digest);
    }

    fn on_game(f: Fingerprint, exe: &str, version: Option<&str>) -> Fingerprint {
        let mut game = f.game_build.clone();
        game.exe_sha256 = exe.repeat(64);
        Fingerprint::new(game, version.map(Into::into), f.addons, f.options, f.dlc)
    }

    #[test]
    fn a_known_game_version_takes_the_exes_place_in_the_digest() {
        let steam = on_game(host(), "a", Some("1.0.145.2472"));
        assert_eq!(
            steam.digest,
            "a35ddde10926166c98fcf33325906c52b563e56a632c9b8981120c52784eb400"
        );
        assert_eq!(on_game(host(), "b", Some("1.0.145.2472")).digest, steam.digest);
        assert_ne!(on_game(host(), "a", Some("1.0.141.7865")).digest, steam.digest);
        assert_eq!(on_game(host(), "a", None).digest, host().digest);
        assert!(
            serde_json::to_value(host())
                .unwrap()
                .get("game_version")
                .is_none()
        );
        let read: Fingerprint = serde_json::from_str(&serde_json::to_string(&steam).unwrap()).unwrap();
        assert_eq!(read, steam);
        assert_eq!(
            steam.clone().with_registry_ids(&Value::Null).game_version,
            steam.game_version
        );
    }

    #[test]
    fn fingerprints_a_profile_the_same_way_twice() {
        let store = store("stable");
        put(&store, data("t.data1"), &[("db/ops.json", "1")]);
        put(&store, data("t.data2"), &[("db/ops.json", "2")]);
        put(&store, code("t.code1"), &[("native/x.dll", "c1")]);
        put(&store, code("t.code2"), &[("native/x.dll", "c2")]);
        let p = profile(&["t.data1", "t.code1", "t.data2", "t.code2"]);
        let first = fingerprint(&store, &p, &game(), None).unwrap();
        assert_eq!(
            ids(&first),
            ["swofty.core", "t.code1", "t.code2", "t.data1", "t.data2"]
        );
        let order: Vec<(&str, Option<usize>)> =
            first.addons.iter().map(|a| (a.id.as_str(), a.order)).collect();
        assert_eq!(
            order,
            [
                ("swofty.core", Some(0)),
                ("t.code1", None),
                ("t.code2", None),
                ("t.data1", Some(1)),
                ("t.data2", Some(2)),
            ]
        );
        assert!(store.root.join(HASHES_FILE).is_file());
        assert_eq!(fingerprint(&store, &p, &game(), None).unwrap(), first);

        let code_swapped = profile(&["t.data1", "t.code2", "t.data2", "t.code1"]);
        assert_eq!(
            fingerprint(&store, &code_swapped, &game(), None).unwrap().digest,
            first.digest
        );
        let data_swapped = profile(&["t.data2", "t.code1", "t.data1", "t.code2"]);
        assert_ne!(
            fingerprint(&store, &data_swapped, &game(), None).unwrap().digest,
            first.digest
        );

        std::fs::write(store.addons_dir().join("t.code1/native/x.dll"), "c1 changed").unwrap();
        let edited = fingerprint(&store, &p, &game(), None).unwrap();
        assert_ne!(edited.addons[1].source, first.addons[1].source);
        assert_eq!(edited.addons[2].source, first.addons[2].source);
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn leaves_out_cosmetic_addons_and_options() {
        let store = store("cosmetic");
        let look = json!({
            "id": "t.look", "experimental_features": ["shaders"], "shader": { "lut": "look.cube" },
        });
        let passes = json!({
            "id": "t.passes", "experimental_features": ["postfx"], "postfx": [{ "shader": "fx/a.hlsl" }],
        });
        let mut helmets = data("t.helmets");
        helmets["category"] = json!("helmets");
        let mut shaders = data("t.shaders");
        shaders["category"] = json!("shaders");
        let mut kept_helmets = data("t.kept-helmets");
        kept_helmets["category"] = json!("helmets");
        kept_helmets["multiplayer"] = json!("gameplay");
        let mut quiet = data("t.quiet");
        quiet["multiplayer"] = json!("cosmetic");
        let mut cars = data("t.cars");
        cars["category"] = json!("cars");
        cars["options"] = json!([
            { "id": "laps", "type": "slider", "min": 1, "max": 10, "step": 1, "default": 5, "binds": "db" },
            { "id": "hud", "type": "toggle", "default": true, "binds": "native", "multiplayer": "cosmetic" },
        ]);
        for m in [look, passes, helmets, shaders, kept_helmets, quiet, cars] {
            put(&store, m, &[]);
        }
        let all = [
            "t.look",
            "t.passes",
            "t.helmets",
            "t.shaders",
            "t.kept-helmets",
            "t.quiet",
            "t.cars",
        ];
        let mut p = profile(&all);
        let installed = store.addons().unwrap();
        p.set_option(&installed["t.cars"], "laps", json!(7)).unwrap();
        let f = fingerprint(&store, &p, &game(), None).unwrap();
        assert_eq!(ids(&f), ["swofty.core", "t.cars", "t.kept-helmets"]);
        assert_eq!(f.options, options(&[("t.cars", "laps", json!(7))]));

        let without = fingerprint(&store, &profile(&["t.kept-helmets", "t.cars"]), &game(), None).unwrap();
        let mut seven = profile(&["t.kept-helmets", "t.cars"]);
        seven.set_option(&installed["t.cars"], "laps", json!(7)).unwrap();
        assert_ne!(without.digest, f.digest);
        assert_eq!(
            fingerprint(&store, &seven, &game(), None).unwrap().digest,
            f.digest
        );

        let named = ["t.shaders".to_owned()];
        let host = comparing(&store, &p, &game(), None, &named, &ReadWatch::default()).unwrap();
        assert_eq!(
            ids(&host),
            ["swofty.core", "t.cars", "t.kept-helmets", "t.shaders"]
        );
        let mut joined = profile(&["t.shaders", "t.kept-helmets", "t.cars"]);
        joined.set_option(&installed["t.cars"], "laps", json!(7)).unwrap();
        let joiner = |named: &[String]| {
            comparing(&store, &joined, &game(), None, named, &ReadWatch::default()).unwrap()
        };
        assert_eq!(joiner(&named).digest, host.digest);
        assert_ne!(
            joiner(&[]).digest,
            host.digest,
            "a launcher from before this prints no cosmetic addon"
        );
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn manifest_multiplayer_defaults() {
        let m = |extra: Value| {
            let mut doc = json!({
                "schema_version": 1, "id": "t.m", "name": "m", "version": "1.0.0", "author": "a",
                "compat": { "game": "f1_25" },
            });
            doc.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            AddonManifest::parse(&doc.to_string()).unwrap().multiplayer()
        };
        use Multiplayer::{Cosmetic, Gameplay};
        assert_eq!(m(json!({})), Gameplay);
        assert_eq!(m(json!({ "category": "helmets" })), Cosmetic);
        assert_eq!(m(json!({ "category": "shaders" })), Cosmetic);
        assert_eq!(m(json!({ "category": "performance" })), Cosmetic);
        let declared = r#"{
            "schema_version": 1,
            "id": "xanpavle.re-optimization",
            "name": "F1 25 RE-Optimization",
            "author": "xanpavle",
            "version": "0.2.5",
            "kind": ["native"],
            "compat": { "game": "f1_25", "game_builds": ["=25251167"], "seasons": [] },
            "multiplayer": "cosmetic"
        }"#;
        assert_eq!(AddonManifest::parse(declared).unwrap().multiplayer(), Cosmetic);
        assert_eq!(m(json!({ "category": "cars" })), Gameplay);
        assert_eq!(
            m(json!({ "category": "helmets", "multiplayer": "gameplay" })),
            Gameplay
        );
        assert_eq!(m(json!({ "multiplayer": "cosmetic" })), Cosmetic);
        let look = json!({ "experimental_features": ["shaders"], "shader": { "lut": "l.cube" } });
        assert_eq!(m(look.clone()), Cosmetic);
        let mut with_data = look;
        with_data["operations"] = json!({ "database": ["db/x.json"] });
        assert_eq!(m(with_data), Gameplay);
        assert!(AddonManifest::parse(r#"{"schema_version":1,"id":"t.m","name":"m","version":"1.0.0","author":"a","compat":{"game":"f1_25"},"multiplayer":"sometimes"}"#).is_err());
    }

    #[test]
    fn a_registry_install_is_recorded_beside_the_content_hash() {
        let store = store("registry");
        put(&store, data("t.a"), &[("db/ops.json", "1")]);
        let p = profile(&["t.a"]);
        let print = |store: &Store| fingerprint(store, &p, &game(), None).unwrap().addons[1].clone();
        let before = print(&store);
        assert!(matches!(before.source, Source::Content(_)));
        assert_eq!(before.registry, None);

        let mut v: catalog::Version = serde_json::from_value(json!({
            "version": "1.0.0", "size": 1, "sha256": "AB".repeat(32), "url": "u",
        }))
        .unwrap();
        catalog::record_install(&store, "t.a", &v).unwrap();
        let recorded = print(&store);
        assert_eq!(recorded.registry, Some("ab".repeat(32)));
        assert_eq!(recorded.source, before.source);

        v.version = Version::new(0, 9, 0);
        catalog::record_install(&store, "t.a", &v).unwrap();
        assert_eq!(print(&store).registry, None);

        v.version = Version::new(1, 0, 0);
        catalog::record_install(&store, "t.a", &v).unwrap();
        let copy = store.root.join("copy");
        write(&copy, data("t.a"), &[("db/ops.json", "1")]);
        store.install_addon(&copy).unwrap();
        assert!(!store.registry_install_path("t.a").exists());
        assert_eq!(print(&store), before);
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn the_same_files_match_however_they_were_installed() {
        let (dropped, downloaded) = (store("dropped"), store("downloaded"));
        for s in [&dropped, &downloaded] {
            put(s, data("t.a"), &[("db/ops.json", "1")]);
        }
        let v: catalog::Version = serde_json::from_value(json!({
            "version": "1.0.0", "size": 1, "sha256": "ab".repeat(32), "url": "u",
        }))
        .unwrap();
        catalog::record_install(&downloaded, "t.a", &v).unwrap();
        let p = profile(&["t.a"]);
        let (local, host) = (
            fingerprint(&dropped, &p, &game(), None).unwrap(),
            fingerprint(&downloaded, &p, &game(), None).unwrap(),
        );
        assert_eq!(local.addons[1].registry, None);
        assert_eq!(host.addons[1].registry, Some("ab".repeat(32)));
        assert_eq!(local.addons[1].source, host.addons[1].source);
        assert_eq!(local.digest, host.digest);
        for s in [dropped, downloaded] {
            std::fs::remove_dir_all(&s.root).ok();
        }
    }

    #[test]
    fn a_copys_contents_are_its_files_whatever_it_was_packed_with() {
        let store = store("contents");
        let p = profile(&["t.a"]);
        let print = |files: &[(&str, &str)]| {
            std::fs::remove_dir_all(store.addons_dir().join("t.a")).ok();
            put(&store, data("t.a"), files);
            comparing(&store, &p, &game(), None, &[], &ReadWatch::default()).unwrap()
        };
        let first = print(&[("db/ops.json", "1")]);
        let content = |f: &Fingerprint| f.addons[1].content.clone().unwrap();
        assert_eq!(first.addons[0].content, None, "the core is built in");
        assert_eq!(content(&first).len(), CONTENT_CHARS);

        let noisy = print(&[
            ("db/ops.json", "1"),
            (crate::addons::files::INDEX_FILE, "{}"),
            ("README.md", "notes"),
            ("logs/run.json", "1"),
            ("__MACOSX/db/ops.json", "1"),
        ]);
        assert_eq!(content(&noisy), content(&first));

        assert_ne!(
            content(&print(&[("db/ops.json", "2")])),
            content(&first),
            "other bytes"
        );
        assert_ne!(
            content(&print(&[("db/more.json", "1")])),
            content(&first),
            "another path"
        );
        assert_eq!(
            fingerprint(&store, &p, &game(), None).unwrap().addons[1].content,
            None,
            "only a room names contents"
        );
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn an_imports_contents_dont_go_by_the_name_of_the_players_download() {
        let store = store("imports");
        let p = profile(&["mod.sepang"]);
        let print = |origin: Value, name: &str| {
            std::fs::remove_dir_all(store.addons_dir().join("mod.sepang")).ok();
            let mut m = data("mod.sepang");
            m["name"] = name.into();
            if !origin.is_null() {
                m["origin"] = origin;
            }
            put(&store, m, &[("db/ops.json", "1")]);
            let f = comparing(&store, &p, &game(), None, &[], &ReadWatch::default()).unwrap();
            f.addons
                .iter()
                .find(|a| a.id == "mod.sepang")
                .unwrap()
                .content
                .clone()
                .unwrap()
        };
        let made = |file: &str, sha: &str, by: &str| json!({ "tool": crate::updates::managed::ID, "tool_version": by, "file": file, "sha256": sha.repeat(64) });
        let one = print(made("sepang.zip", "a", "2.0.0"), "Sepang");
        for origin in [
            made("sepang(1).zip", "a", "2.0.0"),
            made("sepang.zip", "b", "2.1.0"),
            Value::Null,
        ] {
            assert_eq!(same_copy(&one, &print(origin, "Sepang")), Some(true));
        }
        let same_zip = print(made("sepang(1).zip", "a", "2.0.0"), "Sepang 2");
        assert_eq!(same_copy(&one, &same_zip), None, "imported apart from one file");
        let other_zip = print(made("sepang.zip", "b", "2.0.0"), "Sepang 2");
        assert_eq!(same_copy(&one, &other_zip), Some(false), "another mod file");
        assert_eq!(same_copy(&one, &print(Value::Null, "Sepang 2")), Some(false));
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn a_helpers_own_files_in_its_addons_folder_never_make_another_copy() {
        use super::super::matching::{Compared, compare_copies};
        use super::super::types::HostAddon;

        let (host, guest) = (store("helper-host"), store("helper-guest"));
        let p = profile(&["t.a"]);
        let with_helper = |os: &str| {
            let mut m = data("t.a");
            m["launcher"] = json!({ "program": { os: "helper/run" } });
            m
        };
        let print = |s: &Store, m: Value, files: &[(&str, &str)], download: Option<&str>| {
            std::fs::remove_dir_all(s.addons_dir().join("t.a")).ok();
            put(s, m, files);
            let f = comparing(s, &p, &game(), None, &[], &ReadWatch::default()).unwrap();
            let mut addons = f.addons.clone();
            addons[1].registry = download.map(|d| d.repeat(64));
            Fingerprint::new(game(), None, addons, f.options.clone(), None)
        };
        let compare = |m: &Value, theirs: &[(&str, &str)], download: Option<&str>| {
            let installed = [("db/ops.json", "1"), ("helper/run", "x"), ("helper/a.pyc", "1")];
            let host = print(&host, m.clone(), &installed, download);
            let guest = print(&guest, m.clone(), theirs, download);
            let a = &host.addons[1];
            let listed: HostAddon = serde_json::from_value(json!({
                "id": a.id, "name": a.name, "version": a.version,
                "registry": a.registry, "content": a.content,
            }))
            .unwrap();
            let Compared { differing, unsure } = compare_copies(&[listed], &guest);
            (differing.len(), unsure.len())
        };
        let same = [("db/ops.json", "1"), ("helper/run", "x"), ("helper/a.pyc", "1")];
        let more = [&same[..], &[("speech/park.json", "{}")]].concat();
        let changed = [("db/ops.json", "1"), ("helper/run", "x"), ("helper/a.pyc", "2")];

        for os in ["windows", "linux"] {
            let m = with_helper(os);
            for theirs in [&more[..], &changed[..]] {
                assert_eq!(compare(&m, theirs, Some("a")), (0, 0), "one download, on {os}");
                assert_eq!(compare(&m, theirs, None), (0, 1), "an unknown download, on {os}");
            }
            assert_eq!(compare(&m, &same, None), (0, 0), "the same files, on {os}");
        }
        for theirs in [&more[..], &changed[..]] {
            assert_eq!(
                compare(&data("t.a"), theirs, Some("a")),
                (1, 0),
                "no helper, no excuse"
            );
        }
        for s in [host, guest] {
            std::fs::remove_dir_all(&s.root).ok();
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_that_cant_be_read_names_no_contents_and_keeps_its_print() {
        let store = store("unread");
        let p = profile(&["t.a"]);
        put(&store, data("t.a"), &[("db/ops.json", "1")]);
        let m = store.addons().unwrap()["t.a"].clone();
        let mut hashes = Files::open(store.root.join(HASHES_FILE), &ReadWatch::default());
        assert!(copy_content(&store, &m, &mut hashes).is_some());
        let outputs = BTreeMap::from([("t.a".to_owned(), Output::default())]);
        record_outputs(&store, &p.name, outputs).unwrap();
        std::os::unix::fs::symlink("gone", store.addons_dir().join("t.a/db/more.json")).unwrap();
        let f = comparing(&store, &p, &game(), None, &[], &ReadWatch::default()).unwrap();
        assert_eq!(f.addons[1].id, "t.a");
        assert_eq!(f.addons[1].content, None);
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn a_copys_contents_stay_out_of_the_digest_and_old_prints_read() {
        let old = print("t.a", "1.0.0", content("a"), Some(0));
        let doc = serde_json::to_value(&old).unwrap();
        assert_eq!(doc.get("content"), None);
        assert_eq!(serde_json::from_value::<AddonPrint>(doc).unwrap(), old);
        let named = AddonPrint {
            content: Some("c".repeat(CONTENT_CHARS)),
            ..old.clone()
        };
        assert_eq!(with(vec![named]).digest, with(vec![old]).digest);
    }

    #[test]
    fn a_build_hook_prints_its_addon_data_and_profile_state() {
        let store = store("hook");
        let hook = json!({
            "id": "t.hook", "kind": ["database"],
            "launcher": { "program": { "linux": "bin/hook", "windows": "bin/hook.exe" }, "build": true },
        });
        put(&store, hook, &[]);
        put(&store, data("t.plain"), &[("db/ops.json", "1")]);
        let data_dir = store.addon_data_dir("t.hook");
        std::fs::create_dir_all(data_dir.join("logs")).unwrap();
        std::fs::write(data_dir.join("drivers.json"), r#"{"drivers":["a"]}"#).unwrap();
        let mut p = profile(&["t.hook", "t.plain"]);
        let inputs = |p: &Profile| {
            let f = fingerprint(&store, p, &game(), None).unwrap();
            assert_eq!(f.addons[2].inputs, None);
            f.addons[1].inputs.clone().unwrap()
        };
        let first = inputs(&p);

        std::fs::write(data_dir.join("logs/build.log"), "noise").unwrap();
        std::fs::write(data_dir.join("run.log"), "noise").unwrap();
        std::fs::create_dir_all(data_dir.join(".cache")).unwrap();
        std::fs::write(data_dir.join(".cache/view.json"), "noise").unwrap();
        assert_eq!(inputs(&p), first);

        std::fs::write(data_dir.join("drivers.json"), r#"{"drivers":["b"]}"#).unwrap();
        let other_drivers = inputs(&p);
        assert_ne!(other_drivers, first);

        std::fs::write(data_dir.join("drivers.json"), r#"{"drivers":["a"]}"#).unwrap();
        p.set_state("t.hook", json!({ "mods": ["x"] })).unwrap();
        let other_state = inputs(&p);
        assert_ne!(other_state, first);
        p.set_state("t.hook", json!({ "mods": ["y"] })).unwrap();
        assert_ne!(inputs(&p), other_state);
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn import_records_that_differ_only_in_their_hidden_sidecar_print_the_same() {
        let hook = json!({
            "id": "t.importer", "kind": ["database"],
            "launcher": { "program": { "linux": "bin/hook", "windows": "bin/hook.exe" }, "build": true },
        });
        let record = r#"{"mods":{"one":{"name":"One","converter":3,"made":{"id":"mod.one","name":"One"}}}}"#;
        let p = profile(&["t.importer"]);
        let prints: Vec<Fingerprint> = [(1792000000, "C:/Mods/one.zip"), (1795000000, "/home/b/one.zip")]
            .into_iter()
            .enumerate()
            .map(|(i, (at, file))| {
                let store = store(&format!("importer{i}"));
                put(&store, hook.clone(), &[]);
                let data = store.addon_data_dir("t.importer");
                std::fs::create_dir_all(&data).unwrap();
                std::fs::write(data.join("importer.json"), record).unwrap();
                let local = json!({ "mods": { "one": { "at": at } }, "last": { "at": at, "files": [file], "mods": ["one"] } });
                std::fs::write(data.join(".importer-local.json"), local.to_string()).unwrap();
                let f = fingerprint(&store, &p, &game(), None).unwrap();
                std::fs::remove_dir_all(&store.root).ok();
                f
            })
            .collect();
        assert!(prints[0].addons[1].inputs.is_some());
        assert_eq!(prints[0].digest, prints[1].digest);
    }

    #[test]
    fn the_core_print_covers_the_launcher_and_its_database_operations() {
        let store = store("core");
        let f = fingerprint(&store, &profile(&[]), &game(), None).unwrap();
        let Source::Builtin(sha) = &f.addons[0].source else {
            panic!("{:?}", f.addons[0].source);
        };
        let mut h = Sha256::new();
        h.update(format!("launcher {}\0", env!("CARGO_PKG_VERSION")));
        let dll = loader_dir().map(|d| d.join(CORE_DLL)).filter(|p| p.is_file());
        let dll = dll.map(|p| crate::game_folder::baseline::sha256_file(&p).unwrap());
        h.update(format!("dll {}\0", dll.as_deref().unwrap_or("none")));
        h.update(CORE_MANIFEST);
        h.update(CORE_DB);
        assert_eq!(*sha, hex(&h.finalize()));
        assert_eq!(f.launcher, env!("CARGO_PKG_VERSION"));
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn a_player_who_builds_without_keeping_list_rows_has_another_core_print() {
        let print = |switched| {
            let mut h = Sha256::new();
            core_print(&mut h, None, switched);
            hex(&h.finalize())
        };
        assert_ne!(print(Some("list rows off")), print(None));
    }

    const PACKAGE: &str = "content.package:t.a/season";
    const SCENARIO: &str = "content.package.scenario:t.a/season";

    #[test]
    fn the_core_registry_ids_an_addon_holds_are_read_from_ids_json() {
        let doc = json!({
            "ids": {
                "content.package": {
                    "t.a/season": { "id": 116, "since": "2026-11-08" },
                    "t.ab/other": 9,
                    "game/stock": { "id": 1 }
                },
                "content.package.scenario": { "t.a/season": { "id": 26 } }
            }
        });
        assert_eq!(
            stat_ids_of(&doc, "t.a"),
            BTreeMap::from([(PACKAGE.to_owned(), 116), (SCENARIO.to_owned(), 26)])
        );
        assert!(stat_ids_of(&Value::Null, "t.a").is_empty());
    }

    #[test]
    fn ids_the_core_writes_after_a_fingerprint_are_taken_in_as_a_fresh_one_would() {
        let store = store("later-ids");
        put(&store, data("t.a"), &[("db/ops.json", "1")]);
        put(&store, data("t.b"), &[("db/ops.json", "2")]);
        let p = profile(&["t.a", "t.b"]);
        let file = crate::stdlib::reports::path(&store.root, crate::stdlib::reports::IDS);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let write = |ids: Value| {
            std::fs::write(&file, json!({ "ids": { "content.package": ids } }).to_string()).unwrap()
        };
        write(json!({ "t.a/season": { "id": 116 } }));
        let before = fingerprint(&store, &p, &game(), None).unwrap();
        assert_eq!(
            before.clone().with_registry_ids(&registry_ids(&store.root)),
            before
        );
        write(json!({ "t.a/season": { "id": 116 }, "t.b/season": { "id": 117 } }));
        let fresh = fingerprint(&store, &p, &game(), None).unwrap();
        assert_ne!(fresh.digest, before.digest);
        assert_eq!(before.with_registry_ids(&registry_ids(&store.root)), fresh);
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn driver_manager_inputs_ignore_id_counters_and_empty_files() {
        use crate::dbedit::driver_manager::ID as DM;
        let store = store("settled");
        let hook = json!({
            "id": DM, "kind": ["database"],
            "launcher": { "program": { "linux": "bin/hook", "windows": "bin/hook.exe" }, "build": true },
        });
        put(&store, hook, &[]);
        let mut p = profile(&[DM]);
        let inputs = |p: &Profile| {
            fingerprint(&store, p, &game(), None).unwrap().addons[1]
                .inputs
                .clone()
                .unwrap()
        };
        let none = inputs(&p);
        let data_dir = store.addon_data_dir(DM);
        std::fs::create_dir_all(&data_dir).unwrap();
        let roster = |next: u32, drivers: Value| {
            json!({ "schema": 1, "next_driver": next, "next_preset": next + 158, "drivers": drivers })
                .to_string()
        };
        std::fs::write(data_dir.join("drivers.json"), roster(209, json!([]))).unwrap();
        std::fs::write(data_dir.join("stock.json"), r#"{"schema":1,"drivers":{}}"#).unwrap();
        p.set_state(DM, json!({ "mods": [] })).unwrap();
        assert_eq!(inputs(&p), none);

        std::fs::write(
            data_dir.join("drivers.json"),
            roster(210, json!([{ "stat_id": 209 }])),
        )
        .unwrap();
        let one = inputs(&p);
        assert_ne!(one, none);
        std::fs::write(
            data_dir.join("drivers.json"),
            roster(300, json!([{ "stat_id": 209 }])),
        )
        .unwrap();
        assert_eq!(inputs(&p), one);
        std::fs::write(
            data_dir.join("stock.json"),
            r#"{"schema":1,"drivers":{"max":{"head":"h"}}}"#,
        )
        .unwrap();
        assert_ne!(inputs(&p), one);
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn other_build_hooks_keep_false_zero_empty_text_and_counters() {
        let store = store("generic-hook");
        let hook = json!({
            "id": "t.hook", "kind": ["database"],
            "launcher": { "program": { "linux": "bin/hook", "windows": "bin/hook.exe" }, "build": true },
        });
        put(&store, hook, &[]);
        let p = profile(&["t.hook"]);
        let data_dir = store.addon_data_dir("t.hook");
        std::fs::create_dir_all(&data_dir).unwrap();
        let inputs = || {
            fingerprint(&store, &p, &game(), None).unwrap().addons[1]
                .inputs
                .clone()
                .unwrap()
        };
        let none = inputs();
        std::fs::write(
            data_dir.join("items.json"),
            r#"{"schema":1,"items":[],"groups":{"a":[]}}"#,
        )
        .unwrap();
        assert_eq!(inputs(), none);
        for text in [
            r#"{"enabled":false}"#,
            r#"{"count":0}"#,
            r#"{"name":""}"#,
            r#"{"next_id":4}"#,
            r#"{"value":null}"#,
        ] {
            std::fs::write(data_dir.join("items.json"), text).unwrap();
            assert_ne!(inputs(), none, "{text}");
        }
        std::fs::write(data_dir.join("items.json"), r#"{"next_id":4}"#).unwrap();
        let four = inputs();
        std::fs::write(data_dir.join("items.json"), r#"{"next_id":5}"#).unwrap();
        assert_ne!(inputs(), four);
        std::fs::remove_dir_all(&store.root).ok();
    }

    fn detailed(id: &str, digest: &str, parts: &[(&str, &str)], reads: &[(&str, &str)]) -> AddonPrint {
        let mut a = print(id, "1.0.0", Source::Built(digest.repeat(32)), Some(0));
        let list: String = reads.iter().map(|(p, _)| *p).collect::<Vec<_>>().join("\n");
        a.detail = Some(Detail {
            parts: parts.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
            read_list: short(&sha256_bytes(list.as_bytes())),
            read_count: reads.len(),
            reads: reads.iter().map(|(_, h)| (*h).into()).collect(),
            paths: reads.iter().map(|(p, _)| (*p).into()).collect(),
            row_ids: BTreeMap::new(),
            game_rows: BTreeMap::new(),
            lines: Vec::new(),
        });
        a
    }

    fn with(addons: Vec<AddonPrint>) -> Fingerprint {
        Fingerprint::new(game(), None, addons, BTreeMap::new(), None)
    }

    fn cars(a: i64, b: i64) -> Output {
        Output {
            made: "m".into(),
            row_ids: BTreeMap::from([
                ("entrants.vehicles.vehicle/car_a".to_owned(), a),
                ("entrants.vehicles.vehicle/car_b".to_owned(), b),
            ]),
            ..Output::default()
        }
    }

    fn built(store: &Store, hashes: &mut Files, output: Output) -> AddonPrint {
        let (digest, detail) = output.digest(store, "t.cars", hashes).unwrap();
        let mut a = detailed("t.cars", "aa", &[("Database", "d1")], &[]);
        a.source = Source::Built(digest);
        a.detail.as_mut().unwrap().row_ids = detail.row_ids;
        a
    }

    fn row_ids(a: &AddonPrint) -> &BTreeMap<String, i64> {
        &a.detail.as_ref().unwrap().row_ids
    }

    #[test]
    fn a_row_with_another_stat_id_counts_and_is_named() {
        let store = store("rows");
        let mut hashes = Files::open(store.root.join(HASHES_FILE), &ReadWatch::default());
        let mine = built(&store, &mut hashes, cars(512, 513));
        let theirs = built(&store, &mut hashes, cars(512, 600));
        assert_ne!(mine.source, theirs.source);
        assert_ne!(with(vec![mine.clone()]).digest, with(vec![theirs.clone()]).digest);
        let differ: Vec<(&str, i64, i64)> = row_ids(&mine)
            .iter()
            .filter(|(row, id)| row_ids(&theirs).get(*row) != Some(id))
            .map(|(row, id)| (row.as_str(), *id, row_ids(&theirs)[row]))
            .collect();
        assert_eq!(differ, [("entrants.vehicles.vehicle/car_b", 513, 600)]);
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn a_track_row_the_game_already_had_is_told_without_counting() {
        let store = store("game-rows");
        let mut hashes = Files::open(store.root.join(HASHES_FILE), &ReadWatch::default());
        let row = "tracks.Track/hockenheim";
        let with_row = |id: Option<i64>| Output {
            game_rows: id.map(|id| (row.to_owned(), id)).into_iter().collect(),
            ..cars(512, 513)
        };
        let mut print = |id| with_row(id).digest(&store, "t.cars", &mut hashes).unwrap();
        let (silent, theirs, mine) = (print(None), print(Some(43)), print(Some(44)));
        assert_eq!((&silent.0, &theirs.0), (&theirs.0, &mine.0));
        assert_eq!(mine.1.game_rows[row], 44);
        assert_eq!(mine.1.row_ids, silent.1.row_ids);
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn building_with_the_hosts_ids_makes_the_fingerprints_match() {
        let store = store("lent");
        let mut hashes = Files::open(store.root.join(HASHES_FILE), &ReadWatch::default());
        let host = with(vec![built(&store, &mut hashes, cars(512, 513))]);
        let local = with(vec![built(&store, &mut hashes, cars(513, 512))]);
        assert_ne!(local.digest, host.digest);
        assert_eq!(
            local.addons[0].detail.as_ref().unwrap().parts,
            host.addons[0].detail.as_ref().unwrap().parts
        );
        let ids = row_ids(&host.addons[0]).clone();
        assert_eq!(ids["entrants.vehicles.vehicle/car_a"], 512);
        let rebuilt = Output {
            row_ids: ids.clone(),
            ..cars(0, 0)
        };
        let lent = with(vec![built(&store, &mut hashes, rebuilt)]);
        assert_eq!(lent.digest, host.digest);
        assert_eq!(*row_ids(&lent.addons[0]), ids);
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn an_addon_whose_database_ops_were_left_out_prints_another_digest() {
        let store = store("left-out");
        let mut hashes = Files::open(store.root.join(HASHES_FILE), &ReadWatch::default());
        let mut out = OutputBuilder::default();
        out.made("Database", &"op");
        let kept = out.finish();
        assert!(!serde_json::to_string(&kept).unwrap().contains("left_out_db"));
        let left_out = Output {
            left_out_db: true,
            ..kept.clone()
        };
        let (kept, _) = kept.digest(&store, "t.helmet", &mut hashes).unwrap();
        let (other, detail) = left_out.digest(&store, "t.helmet", &mut hashes).unwrap();
        assert_ne!(kept, other);
        assert!(detail.parts.contains_key("database left out"), "{detail:?}");
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn build_step_lines_ride_in_the_detail_and_leave_the_digest_alone() {
        let store = store("lines");
        let mut hashes = Files::open(store.root.join(HASHES_FILE), &ReadWatch::default());
        let mut out = OutputBuilder::default();
        out.made("hook", &"op");
        for n in 0..LINES + 2 {
            out.line(&format!("Grid Editor: {n} change(s) {}", "x".repeat(LINE_CHARS)));
        }
        let said = out.finish();
        let silent = Output {
            lines: Vec::new(),
            ..said.clone()
        };
        let (digest, detail) = said.digest(&store, "t.cars", &mut hashes).unwrap();
        assert_eq!(silent.digest(&store, "t.cars", &mut hashes).unwrap().0, digest);
        assert_eq!(detail.lines.len(), LINES);
        assert!(detail.lines[0].starts_with("Grid Editor: 0 change(s)"));
        assert_eq!(detail.lines[0].chars().count(), LINE_CHARS);
        std::fs::remove_dir_all(&store.root).ok();
    }

    #[test]
    fn a_copys_read_paths_stay_local_and_its_digest_survives_the_trip() {
        let reads = [("a.erp", "aaaa"), ("b.erp", "bbbb")];
        let f = with(vec![detailed("t.cars", "aa", &[("Database", "d1")], &reads)]);
        let blob = serde_json::to_value(&f).unwrap();
        assert!(
            blob.pointer("/addons/0/detail/paths").is_none(),
            "paths stay local"
        );
        assert_eq!(
            blob.pointer("/addons/0/detail/reads"),
            Some(&json!(["aaaa", "bbbb"]))
        );
        assert_eq!(
            serde_json::from_value::<Fingerprint>(blob).unwrap().digest,
            f.digest
        );
    }

    #[test]
    fn different_build_hook_inputs_change_the_digest() {
        let inputs = |sha: &str| {
            let mut f = host();
            f.addons[1].inputs = Some(sha.repeat(64));
            f.digest = f.canonical_digest();
            f
        };
        let (local, h) = (inputs("1"), inputs("2"));
        assert_ne!(local.digest, h.digest);
        assert_ne!(local.digest, host().digest);
        assert_eq!(local.addons[1].source, h.addons[1].source);
        assert_eq!(inputs("1").digest, local.digest);
    }

    fn with_ids(mut f: Fingerprint, addon: &str, ids: &[(&str, i64)]) -> Fingerprint {
        for a in &mut f.addons {
            if a.id == addon {
                a.stat_ids = ids.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect();
            }
        }
        Fingerprint::new(
            f.game_build.clone(),
            f.game_version.clone(),
            f.addons,
            f.options,
            None,
        )
    }

    #[test]
    fn registry_ids_are_part_of_the_digest_and_name_the_record_that_differs() {
        let hosted = with_ids(host(), "t.a", &[(PACKAGE, 116), (SCENARIO, 26)]);
        let local = with_ids(host(), "t.a", &[(PACKAGE, 115), (SCENARIO, 25)]);
        assert_ne!(hosted.digest, local.digest);
        assert_ne!(hosted.digest, host().digest);
        let theirs = &hosted.addons[0].stat_ids;
        let differ: Vec<(&str, i64, i64)> = local.addons[0]
            .stat_ids
            .iter()
            .filter(|(record, id)| theirs.get(*record) != Some(id))
            .map(|(record, id)| (record.as_str(), *id, theirs[record]))
            .collect();
        assert_eq!(differ, [(SCENARIO, 25, 26), (PACKAGE, 115, 116)]);
        assert_eq!(
            with_ids(host(), "t.a", &[(SCENARIO, 26), (PACKAGE, 116)]).digest,
            hosted.digest
        );
    }

    #[test]
    fn db_editor_addons_print_the_operations_their_edits_build() {
        let package = |name: &str, tool: &str, edit: Value| {
            let s = store(name);
            let mut m = data("dbedit.grid");
            m["origin"] = json!({ "tool": "db-editor", "tool_version": tool });
            let marker = json!({
                "format": "swofty-db-package", "format_version": 1, "game_build": "25251167", "edits": [edit],
            })
            .to_string();
            let readme = format!("made with {tool}");
            put(
                &s,
                m,
                &[
                    ("dbedit.json", &marker),
                    ("database.json", tool),
                    ("README.txt", &readme),
                ],
            );
            let f = fingerprint(&s, &profile(&["dbedit.grid"]), &game(), None).unwrap();
            std::fs::remove_dir_all(&s.root).ok();
            f
        };
        let edit = |value: &str, stock: &str, path: &str| json!({ "key": "0x0000000000000001", "type": 0, "value": value, "stock": stock, "path": path });
        let older = package(
            "dbedit-older",
            "1.5.10",
            edit("33", "1", "entrants.drivers.driver_1.car_number"),
        );
        let newer = package("dbedit-newer", "1.5.12", edit("33", "2", "Car number"));
        assert_eq!(older.addons[0].id, "dbedit.grid");
        assert!(matches!(older.addons[0].source, Source::Edits(_)));
        assert_eq!(older.addons[0].source, newer.addons[0].source);
        assert_eq!(older.digest, newer.digest);
        let other = package("dbedit-other", "1.5.12", edit("34", "1", "Car number"));
        assert_ne!(older.digest, other.digest);
        assert_ne!(older.addons[0].source, other.addons[0].source);
        assert_eq!(older.addons[0].version, other.addons[0].version);
        assert_eq!(older.addons[1..], other.addons[1..]);

        let copied = "entrants.drivers.driver[driver=x].car_number";
        let key = format!("0x{:016x}", swofty_formats::hash::fnv1a64(copied));
        let in_row = json!({ "key": key, "type": 0, "value": "33", "stock": null, "path": copied });
        let mut loose = in_row.clone();
        loose["path"] = Value::Null;
        let in_row = package("dbedit-in-row", "1.5.12", in_row);
        let loose = package("dbedit-loose", "1.5.12", loose);
        assert_ne!(in_row.digest, loose.digest);
    }

    #[test]
    fn the_digest_changes_with_gameplay_content_and_nothing_else() {
        type Edit = Box<dyn Fn(&mut Fingerprint)>;
        let core = |sha: &'static str| -> Edit {
            Box::new(move |c| {
                c.addons
                    .push(print(CORE_ID, "0.2.13", Source::Builtin(sha.repeat(64)), None))
            })
        };
        let digest = |edit: &Edit| {
            let mut f = host();
            edit(&mut f);
            f.canonical_digest()
        };
        let same: Vec<Edit> = vec![
            Box::new(|c| c.addons[0].name = "Renamed".into()),
            Box::new(|c| c.addons[0].registry = None),
            Box::new(|c| c.launcher = "0.0.1".into()),
            Box::new(|c| c.game_build.build_id = format!("exe-{}", "a".repeat(12))),
            Box::new(|c| c.game_build.exe_sha256 = "A".repeat(64)),
            Box::new(|c| {
                c.addons[0].order = Some(5);
                c.addons[1].order = Some(9);
            }),
        ];
        for (i, edit) in same.iter().enumerate() {
            assert_eq!(digest(edit), host().digest, "edit {i} counted");
        }
        let different: Vec<Edit> = vec![
            Box::new(|c| c.game_build.exe_sha256 = "b".repeat(64)),
            Box::new(|c| c.dlc = Some(true)),
            Box::new(|c| c.dlc = Some(false)),
            Box::new(|c| c.addons[0].version = Version::new(1, 0, 1)),
            Box::new(|c| c.addons[1].source = content("d")),
            Box::new(|c| c.addons[1].source = Source::Edits("b".repeat(64))),
            Box::new(|c| c.addons[1].inputs = Some("d".repeat(64))),
            Box::new(|c| {
                c.addons[0].order = Some(1);
                c.addons[1].order = Some(0);
            }),
            Box::new(|c| c.addons[2].order = Some(2)),
            Box::new(|c| c.addons.retain(|a| a.id != "t.b")),
            Box::new(|c| c.addons.push(print("t.extra", "1.0.0", content("e"), None))),
            Box::new(|c| {
                c.options.get_mut("t.a").unwrap().insert("laps".into(), json!(6));
            }),
            Box::new(|c| {
                c.options
                    .get_mut("t.a")
                    .unwrap()
                    .insert("extra".into(), json!(true));
            }),
            Box::new(|c| {
                c.options.remove("t.a");
            }),
            core("1"),
            core("2"),
        ];
        let digests: Vec<String> = different.iter().map(digest).collect();
        for (i, d) in digests.iter().enumerate() {
            assert_ne!(*d, host().digest, "edit {i} not counted");
            assert!(!digests[..i].contains(d), "edit {i} matches an earlier one");
        }
        let core_of_another_launcher: Edit = Box::new(move |c| {
            core("1")(c);
            c.launcher = "1.5.13".into();
        });
        assert_eq!(digest(&core_of_another_launcher), digest(&core("1")));
    }
}
