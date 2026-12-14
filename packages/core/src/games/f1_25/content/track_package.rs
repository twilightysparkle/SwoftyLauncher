use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ops::DbOp;
use crate::{Error, Result, io_err};

pub const MANIFEST_FILE: &str = "manifest.json";
const ART_DIR: &str = ".art";
pub const NO_BASE_TRACK: &str = "its manifest.json doesn't say which track it replaces or copies";
const FIX: &str = "Import a fixed version, or ask its author for one";

/// A track package builds leave out, and why, in words for players.
#[derive(Debug, Clone, PartialEq)]
pub struct Unusable {
    pub code: Option<String>,
    pub name: Option<String>,
    pub why: String,
    /// What the player can do about it, in place of the advice to import a fixed version.
    pub fix: Option<String>,
}

impl Unusable {
    fn unnamed(why: String) -> Self {
        Self {
            code: None,
            name: None,
            why,
            fix: None,
        }
    }

    pub fn text(&self) -> String {
        let track = match &self.name {
            Some(name) => format!("track {name}"),
            None => "its track".to_owned(),
        };
        format!(
            "{track} is left out; {}. {}",
            self.why,
            self.fix.as_deref().unwrap_or(FIX)
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrackPackage {
    pub track_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
    pub erp: String,
    #[serde(default)]
    pub activation: Activation,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ers: BTreeMap<String, serde_json::Value>,
    /// The track's own names, by `TrackNameData_0` field: each becomes a language key of the track's own.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, NameText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copy_directories: Vec<CopyDirectory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<TrackUi>,
    /// Offered in no Grand Prix or Time Trial box: only a career or code that names it races it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub career_only: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Activation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_from_track: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_slot: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<Override>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub track_overrides: Vec<Override>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sprint: Vec<String>,
    /// Per-track tables (ids from track_tables.json, such as `track_trivia`) where a new code gets no row cloned
    /// from its base track, so it doesn't show the base track's trivia or hero shots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip_tables: Vec<String>,
    /// Fields set on the track's own row in a per-track table.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub table_overrides: Vec<TableOverride>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TableOverride {
    /// A per-track table id from track_tables.json, such as `track_trivia`.
    pub table: String,
    pub path: String,
    #[serde(deserialize_with = "string_or_number")]
    pub value: String,
}

impl Activation {
    pub fn base_track(&self) -> Option<&str> {
        self.copy_from_track.as_deref().or(self.copy_slot.as_deref())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Override {
    pub path: String,
    #[serde(deserialize_with = "string_or_number")]
    pub value: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub datasets: Vec<String>,
}

fn string_or_number<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => Ok(s),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        v => Err(serde::de::Error::custom(format!(
            "expected a string or a number, found {v}"
        ))),
    }
}

/// The `TrackNameData_0` fields a manifest's `names` may set.
pub const NAME_FIELDS: [&str; 10] = [
    "title",
    "country_name",
    "circuit",
    "city_name",
    "city_name_short",
    "gp_long_name",
    "gp_long_name_multiline",
    "gp_long_name_multiline_previous",
    "gp_short_name",
    "acronym_name",
];

/// The languages F1 25 ships a language file for (`localisation/2025_release/language_<code>.lng`).
pub const GAME_LANGUAGES: [&str; 11] = [
    "bra", "dut", "eng", "fre", "ger", "ita", "jap", "mex", "pol", "spa", "zhs",
];

/// A name in a manifest's `names`: one text for every language, or texts by language code with `eng` for the rest.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum NameText {
    All(String),
    ByLanguage(BTreeMap<String, String>),
}

impl NameText {
    fn english(&self) -> Option<&str> {
        let text = match self {
            Self::All(s) => Some(s.as_str()),
            Self::ByLanguage(m) => m.get("eng").map(String::as_str),
        };
        text.filter(|s| !s.trim().is_empty())
    }

    /// The text in each of the game's languages and each language it names, English where it gives none.
    fn by_language(&self) -> Vec<(String, String)> {
        let Some(english) = self.english() else {
            return Vec::new();
        };
        let given = match self {
            Self::All(_) => BTreeMap::new(),
            Self::ByLanguage(m) => m.clone(),
        };
        let mut codes: Vec<String> = GAME_LANGUAGES.iter().map(|c| (*c).to_owned()).collect();
        codes.extend(
            given
                .keys()
                .filter(|c| !GAME_LANGUAGES.contains(&c.as_str()))
                .cloned(),
        );
        codes
            .into_iter()
            .map(|code| {
                let text = given
                    .get(&code)
                    .filter(|t| !t.trim().is_empty())
                    .map_or(english, String::as_str);
                (code, text.to_owned())
            })
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CopyDirectory {
    pub source: String,
    pub destination: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrackUi {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimap_file: Option<String>,
}

impl TrackPackage {
    pub fn parse(json: &[u8]) -> Result<Self> {
        let p: Self = serde_json::from_slice(json).map_err(|e| Error::Map(e.to_string()))?;
        p.validate()?;
        Ok(p)
    }

    pub fn validate(&self) -> Result<()> {
        let code_ok = !self.track_code.is_empty()
            && self
                .track_code
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !code_ok {
            return Err(Error::Map(format!(
                "track_code {:?} is not a plain identifier",
                self.track_code
            )));
        }
        self.base_track()?;
        crate::activation::grid::Plan::of(&self.extra)?;
        self.validate_names()?;
        let paths = std::iter::once(&self.erp).chain(self.copy_directories.iter().map(|c| &c.source));
        let ui = self
            .ui
            .iter()
            .flat_map(|u| u.images_file.iter().chain(u.minimap_file.iter()));
        if let Some(p) = paths
            .chain(ui)
            .find(|p| !crate::manifest::relative_inside(p.trim_end_matches('/')))
        {
            return Err(Error::Map(format!(
                "{p} must be a relative path inside the package"
            )));
        }
        Ok(())
    }

    pub fn base_track(&self) -> Result<&str> {
        self.activation.base_track().ok_or_else(|| {
            Error::Map(format!(
                "{}: manifest.json needs activation.copy_from_track (or copy_slot) naming a stock track to clone",
                self.track_code
            ))
        })
    }

    pub fn display_name(&self) -> &str {
        self.track_name.as_deref().unwrap_or(&self.track_code)
    }

    fn validate_names(&self) -> Result<()> {
        for (field, text) in &self.names {
            if !NAME_FIELDS.contains(&field.as_str()) {
                return Err(Error::Map(format!(
                    "names.{field} is not a TrackNameData field; use one of {}",
                    NAME_FIELDS.join(", ")
                )));
            }
            if text.english().is_none() {
                return Err(Error::Map(format!(
                    "names.{field} needs an English text: a string, or an object with \"eng\""
                )));
            }
            if let NameText::ByLanguage(m) = text
                && let Some(code) = m
                    .keys()
                    .find(|c| c.is_empty() || !c.bytes().all(|b| b.is_ascii_lowercase()))
            {
                return Err(Error::Map(format!(
                    "names.{field}: {code:?} is not a language code such as eng or ger"
                )));
            }
        }
        Ok(())
    }

    /// The language key the track's own name for `field` gets.
    pub fn name_key(&self, field: &str) -> String {
        format!(
            "lng_swofty_track_{}_{field}",
            self.track_code.to_ascii_lowercase()
        )
    }

    /// The overrides that point the cloned rows' `TrackNameData_0` fields at the track's own keys, in every dataset.
    pub fn name_overrides(&self) -> Vec<Override> {
        self.names
            .iter()
            .filter(|(_, text)| text.english().is_some())
            .map(|(field, _)| Override {
                path: format!("TrackNameData_0.{field}"),
                value: self.name_key(field),
                datasets: Vec::new(),
            })
            .collect()
    }

    /// The package's `activation.overrides`, then its [`name_overrides`](Self::name_overrides), which win.
    pub fn data_overrides(&self) -> Vec<Override> {
        let mut out = self.activation.overrides.clone();
        out.extend(self.name_overrides());
        out
    }

    /// The track's own strings as `(language, key, text)`: one per game language and per language the
    /// manifest names, English where a language has no text of its own.
    pub fn name_strings(&self) -> Vec<(String, String, String)> {
        self.names
            .iter()
            .flat_map(|(field, text)| {
                let key = self.name_key(field);
                text.by_language()
                    .into_iter()
                    .map(move |(language, value)| (language, key.clone(), value))
            })
            .collect()
    }

    pub fn db_ops(&self) -> Vec<DbOp> {
        let track = |o: &Override| DbOp::Set {
            select: format!("tracks.Track[instanceName={}]", self.track_code),
            field: o.path.clone(),
            value: Some(o.value.clone()),
            value_from: None,
            datasets: o.datasets.clone(),
            create: false,
            tag: None,
        };
        self.activation.track_overrides.iter().map(track).collect()
    }
}

pub fn read_package(dir: &Path) -> std::result::Result<TrackPackage, Unusable> {
    let json = std::fs::read(dir.join(MANIFEST_FILE)).map_err(|e| {
        Unusable::unnamed(match e.kind() {
            std::io::ErrorKind::NotFound => format!("it has no {MANIFEST_FILE}"),
            _ => format!("its {MANIFEST_FILE} can't be read: {e}"),
        })
    })?;
    let pkg: TrackPackage = serde_json::from_slice(&json)
        .map_err(|e| Unusable::unnamed(format!("its {MANIFEST_FILE} doesn't read: {e}")))?;
    let unusable = |why: String| Unusable {
        code: Some(pkg.track_code.clone()),
        name: Some(pkg.display_name().to_owned()),
        why,
        fix: None,
    };
    if pkg.activation.base_track().is_none() {
        return Err(unusable(NO_BASE_TRACK.to_owned()));
    }
    match pkg.validate() {
        Ok(()) => Ok(pkg),
        Err(Error::Map(e)) => Err(unusable(format!("its {MANIFEST_FILE} is invalid: {e}"))),
        Err(e) => Err(unusable(e.to_string())),
    }
}

pub fn read_zip_manifest(zip_path: &Path) -> Result<TrackPackage> {
    let file = std::fs::File::open(zip_path).map_err(io_err(zip_path))?;
    let mut zip = zip::ZipArchive::new(file)?;
    let mut json = Vec::new();
    zip.by_name(MANIFEST_FILE)
        .map_err(|_| {
            Error::Map(format!(
                "{} has no {MANIFEST_FILE} at its root",
                zip_path.display()
            ))
        })?
        .read_to_end(&mut json)
        .map_err(io_err(zip_path))?;
    let pkg = TrackPackage::parse(&json)?;
    if zip.by_name(&pkg.erp).is_err() {
        return Err(Error::Map(format!(
            "{} is missing {}",
            zip_path.display(),
            pkg.erp
        )));
    }
    Ok(pkg)
}

pub fn unwrap_nested(zip_path: &Path, scratch: &Path) -> Result<Option<PathBuf>> {
    let file = std::fs::File::open(zip_path).map_err(io_err(zip_path))?;
    let mut zip = zip::ZipArchive::new(file)?;
    if zip.index_for_name(MANIFEST_FILE).is_some() {
        return Ok(None);
    }
    let inner: Vec<(usize, String)> = (0..zip.len())
        .filter_map(|i| Some((i, zip.name_for_index(i)?.ok()?.into_owned())))
        .filter(|(_, n)| n.to_ascii_lowercase().ends_with(".zip"))
        .collect();
    let [(index, name)] = inner.as_slice() else {
        return Ok(None);
    };
    let dest = scratch.join(Path::new(name).file_name().unwrap_or("package.zip".as_ref()));
    std::fs::create_dir_all(scratch).map_err(io_err(scratch))?;
    let mut out = std::fs::File::create(&dest).map_err(io_err(&dest))?;
    std::io::copy(&mut zip.by_index(*index)?, &mut out).map_err(io_err(&dest))?;
    let nested = std::fs::File::open(&dest).map_err(io_err(&dest))?;
    let found = zip::ZipArchive::new(nested).is_ok_and(|z| z.index_for_name(MANIFEST_FILE).is_some());
    Ok(found.then_some(dest))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapArt {
    pub flag: Option<PathBuf>,
    pub preview: Option<PathBuf>,
}

pub fn art(dir: &Path, pkg: &TrackPackage) -> MapArt {
    let out = dir.join(ART_DIR);
    if !out.is_dir() && std::fs::create_dir_all(&out).is_ok() {
        extract_art(dir, pkg, &out).ok();
    }
    let file = |name: &str| Some(out.join(name)).filter(|p| p.is_file());
    MapArt {
        flag: file("flag.png"),
        preview: file("preview.png"),
    }
}

fn extract_art(dir: &Path, pkg: &TrackPackage, out: &Path) -> Result<()> {
    let Some(images) = pkg.ui.as_ref().and_then(|u| u.images_file.as_ref()) else {
        return Ok(());
    };
    let images: serde_json::Value = crate::read_json(&dir.join(images))?;
    let wanted: Vec<(String, &str)> = [("flag_rectangle", "flag.png"), ("preview_small", "preview.png")]
        .into_iter()
        .filter_map(|(key, file)| Some((format!("{}.image", images["resources"][key].as_str()?), file)))
        .collect();
    let found = swofty_formats::erp::Erp::read_matching(&dir.join(&pkg.erp), |name| {
        wanted.iter().any(|(w, _)| w == name)
    })?;
    for res in &found {
        if let Some((_, file)) = wanted.iter().find(|(w, _)| *w == res.name) {
            write_png(&out.join(file), &swofty_formats::texture::decode(res)?)?;
        }
    }
    Ok(())
}

fn write_png(path: &Path, image: &swofty_formats::texture::Image) -> Result<()> {
    let file = std::fs::File::create(path).map_err(io_err(path))?;
    let mut png = png::Encoder::new(std::io::BufWriter::new(file), image.width, image.height);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()
        .and_then(|mut w| w.write_image_data(&image.rgba))
        .map_err(|e| Error::Map(format!("{}: {e}", path.display())))
}

pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<TrackPackage> {
    let pkg = read_zip_manifest(zip_path)?;
    unzip(zip_path, dest, Error::Map)?;
    Ok(pkg)
}

/// Unpacks `zip_path` into `dest`, then flushes each file to disk and reads it back against
/// the size and CRC-32 the archive lists.
pub(crate) fn unzip(zip_path: &Path, dest: &Path, err: fn(String) -> Error) -> Result<()> {
    let file = std::fs::File::open(zip_path).map_err(io_err(zip_path))?;
    let mut zip = zip::ZipArchive::new(file)?;
    let mut written = std::collections::BTreeMap::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            return Err(err(format!(
                "{}: unsafe entry {}",
                zip_path.display(),
                String::from_utf8_lossy(entry.name_raw())
            )));
        };
        let out: PathBuf = dest.join(&rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(io_err(&out))?;
            continue;
        }
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir).map_err(io_err(dir))?;
        }
        let mut f = std::fs::File::create(&out).map_err(io_err(&out))?;
        let copied = std::io::copy(&mut entry, &mut f).map_err(io_err(&out))?;
        if copied != entry.size() {
            return Err(err(format!(
                "{}: {} unpacked to {copied} bytes, the archive lists {}",
                zip_path.display(),
                rel.display(),
                entry.size()
            )));
        }
        let listed = crate::addons::files::Entry {
            size: entry.size(),
            crc32: entry.crc32(),
        };
        written.insert(out, (rel, listed));
    }
    for (out, (rel, listed)) in written {
        let found = crate::addons::files::settle(&out)?;
        if found != listed {
            return Err(err(format!(
                "{}: {} on disk is {} bytes with CRC-32 {:08x}, the archive lists {} bytes with {:08x}",
                zip_path.display(),
                rel.display(),
                found.size,
                found.crc32,
                listed.size,
                listed.crc32
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const OKAYAMA_LIKE: &str = r#"{
      "track_code": "testring", "track_name": "Test Ring", "version": "0.1.0", "author_name": "tester",
      "erp": "testring.erp",
      "activation": {
        "copy_from_track": "melbourne", "copy_slot": "melbourne",
        "overrides": [{ "datasets": ["f1_2025"], "path": "TyreData_0.compound_harder", "value": "C3" }],
        "track_overrides": [{ "path": "allow_night_start", "value": "False" }]
      },
      "ers": { "HotLapDeployFactor": 0.7 },
      "copy_directories": [{ "source": "mipmaps/", "destination": "asset_groups/environment_package/tracks/testring/mipmaps/" }],
      "ui": { "schema_version": 1, "images_file": "ui/images.json", "minimap_file": "ui/minimap.json" }
    }"#;

    pub fn write_zip(path: &Path, manifest: &str, with_erp: bool) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        z.start_file(MANIFEST_FILE, opts).unwrap();
        std::io::Write::write_all(&mut z, manifest.as_bytes()).unwrap();
        if with_erp {
            z.start_file("testring.erp", opts).unwrap();
            std::io::Write::write_all(&mut z, b"ERPK placeholder").unwrap();
        }
        z.start_file("ui/images.json", opts).unwrap();
        std::io::Write::write_all(&mut z, b"{}").unwrap();
        z.finish().unwrap();
    }

    #[test]
    fn parses_ego_manifest() {
        let p = TrackPackage::parse(OKAYAMA_LIKE.as_bytes()).unwrap();
        assert_eq!(p.display_name(), "Test Ring");
        assert_eq!(p.activation.overrides[0].datasets, ["f1_2025"]);
        assert_eq!(p.db_ops().len(), 1);
    }

    #[test]
    fn override_values_take_numbers() {
        let json = OKAYAMA_LIKE
            .replace(r#""value": "C3""#, r#""value": 1.55"#)
            .replace(r#""value": "False""#, r#""value": 64"#);
        let p = TrackPackage::parse(json.as_bytes()).unwrap();
        assert_eq!(p.activation.overrides[0].value, "1.55");
        assert_eq!(p.activation.track_overrides[0].value, "64");
        let bad = OKAYAMA_LIKE.replace(r#""value": "C3""#, r#""value": [1]"#);
        assert!(TrackPackage::parse(bad.as_bytes()).is_err());
    }

    #[test]
    fn reads_skip_tables_and_table_overrides() {
        let json = OKAYAMA_LIKE.replace(
            r#""track_overrides": [{ "path": "allow_night_start", "value": "False" }]"#,
            r#""skip_tables": ["replay_hero_shots"],
               "table_overrides": [{ "table": "track_trivia", "path": "TrackTriviaTrivia_0.trivia", "value": 7 }]"#,
        );
        let p = TrackPackage::parse(json.as_bytes()).unwrap();
        assert_eq!(p.activation.skip_tables, ["replay_hero_shots"]);
        assert_eq!(
            p.activation.table_overrides,
            [TableOverride {
                table: "track_trivia".into(),
                path: "TrackTriviaTrivia_0.trivia".into(),
                value: "7".into(),
            }]
        );
        let plain = TrackPackage::parse(OKAYAMA_LIKE.as_bytes()).unwrap();
        assert!(plain.activation.skip_tables.is_empty() && plain.activation.table_overrides.is_empty());
        let out = serde_json::to_value(&plain).unwrap();
        assert!(out["activation"].get("skip_tables").is_none());
        assert!(out["activation"].get("table_overrides").is_none());
    }

    #[test]
    fn base_track_falls_back_to_copy_slot() {
        let both = TrackPackage::parse(
            OKAYAMA_LIKE
                .replace(r#""copy_slot": "melbourne""#, r#""copy_slot": "suzuka""#)
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(both.base_track().unwrap(), "melbourne");
        let slot_only = OKAYAMA_LIKE.replace(r#""copy_from_track": "melbourne", "#, "");
        let p = TrackPackage::parse(slot_only.as_bytes()).unwrap();
        assert_eq!(p.activation.copy_from_track, None);
        assert_eq!(p.base_track().unwrap(), "melbourne");
    }

    #[test]
    fn rejects_a_package_without_a_base_track() {
        let no_base =
            OKAYAMA_LIKE.replace(r#""copy_from_track": "melbourne", "copy_slot": "melbourne","#, "");
        let no_activation = r#"{ "track_code": "portimao", "erp": "portimao.erp" }"#;
        for json in [no_base.as_str(), no_activation] {
            let Err(Error::Map(e)) = TrackPackage::parse(json.as_bytes()) else {
                panic!("{json} should be rejected");
            };
            assert!(
                e.ends_with(
                    ": manifest.json needs activation.copy_from_track (or copy_slot) naming a stock track to clone"
                ),
                "{e}"
            );
        }
    }

    #[test]
    fn says_why_a_package_is_left_out() {
        let dir = std::env::temp_dir().join(format!("swofty-map-unusable-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let read = |manifest: Option<&str>| {
            std::fs::remove_file(dir.join(MANIFEST_FILE)).ok();
            if let Some(m) = manifest {
                std::fs::write(dir.join(MANIFEST_FILE), m).unwrap();
            }
            read_package(&dir)
        };
        assert_eq!(read(Some(OKAYAMA_LIKE)).unwrap().track_code, "testring");
        let no_base = read(Some(
            r#"{ "track_code": "portimao", "track_name": "Portimao", "erp": "portimao.erp" }"#,
        ))
        .unwrap_err();
        assert_eq!(
            no_base,
            Unusable {
                code: Some("portimao".into()),
                name: Some("Portimao".into()),
                why: NO_BASE_TRACK.into(),
                fix: None,
            }
        );
        assert_eq!(
            no_base.text(),
            "track Portimao is left out; its manifest.json doesn't say which track it replaces or copies. \
             Import a fixed version, or ask its author for one"
        );
        let unnamed = read(Some(r#"{ "track_code": "portimao", "erp": "portimao.erp" }"#)).unwrap_err();
        assert_eq!(unnamed.name.as_deref(), Some("portimao"));
        let escaping = read(Some(&OKAYAMA_LIKE.replace("testring.erp", "../x.erp"))).unwrap_err();
        assert_eq!(escaping.code.as_deref(), Some("testring"));
        assert_eq!(
            escaping.why,
            "its manifest.json is invalid: ../x.erp must be a relative path inside the package"
        );
        let broken = read(Some("{")).unwrap_err();
        assert_eq!((broken.code, broken.name), (None, None));
        assert!(
            broken.why.starts_with("its manifest.json doesn't read: "),
            "{}",
            broken.why
        );
        let missing = read(None).unwrap_err();
        assert_eq!(missing.why, "it has no manifest.json");
        assert_eq!(
            missing.text(),
            "its track is left out; it has no manifest.json. Import a fixed version, or ask its author for one"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn checks_a_grid_extension_key() {
        let with = |plan: &str| {
            OKAYAMA_LIKE.replace(r#""ers": {"#, &format!(r#""grid_extension": {plan}, "ers": {{"#))
        };
        let good = TrackPackage::parse(
            with(r#"{ "garage_step": [15, 0, 0], "positions": { "PitBox13": [1, 2, 3] } }"#).as_bytes(),
        )
        .unwrap();
        assert!(good.extra.contains_key("grid_extension"));
        for bad in [
            r#"{ "garage_step": [15, 0] }"#,
            r#"{ "positions": { "Box13": [1, 2, 3] } }"#,
            r#"{ "pit": [0, 0, 0] }"#,
        ] {
            let err = TrackPackage::parse(with(bad).as_bytes()).unwrap_err().to_string();
            assert!(err.contains("grid_extension"), "{bad}: {err}");
        }
    }

    #[test]
    fn manifest_names_become_own_keys_with_english_for_missing_languages() {
        let json = OKAYAMA_LIKE.replace(
            r#""ers":"#,
            r#""names": {
                 "title": { "eng": "Test Ring", "ger": "Testring", "kor": "Test Ring KR" },
                 "acronym_name": "TRG"
               },
               "ers":"#,
        );
        let p = TrackPackage::parse(json.as_bytes()).unwrap();
        let overrides = p.data_overrides();
        assert_eq!(overrides.len(), 3);
        assert_eq!(overrides[0].path, "TyreData_0.compound_harder");
        assert_eq!(
            overrides[1..]
                .iter()
                .map(|o| (o.path.as_str(), o.value.as_str(), o.datasets.is_empty()))
                .collect::<Vec<_>>(),
            [
                (
                    "TrackNameData_0.acronym_name",
                    "lng_swofty_track_testring_acronym_name",
                    true
                ),
                ("TrackNameData_0.title", "lng_swofty_track_testring_title", true),
            ]
        );
        let strings = p.name_strings();
        let get = |lang: &str, key: &str| {
            strings
                .iter()
                .find(|(l, k, _)| l == lang && k == key)
                .map(|(_, _, v)| v.as_str())
        };
        let title = "lng_swofty_track_testring_title";
        assert_eq!(get("eng", title), Some("Test Ring"));
        assert_eq!(get("ger", title), Some("Testring"));
        assert_eq!(get("fre", title), Some("Test Ring"));
        assert_eq!(get("kor", title), Some("Test Ring KR"));
        assert_eq!(get("*", title), None);
        let acronym = "lng_swofty_track_testring_acronym_name";
        assert!(GAME_LANGUAGES.iter().all(|l| get(l, acronym) == Some("TRG")));
        assert_eq!(strings.len(), GAME_LANGUAGES.len() * 2 + 1);
        let again = TrackPackage::parse(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(again, p);
    }

    #[test]
    fn a_package_without_names_keeps_its_overrides_only() {
        let p = TrackPackage::parse(OKAYAMA_LIKE.as_bytes()).unwrap();
        assert!(p.names.is_empty() && p.name_strings().is_empty());
        assert_eq!(p.data_overrides(), p.activation.overrides);
        assert!(!serde_json::to_string(&p).unwrap().contains("\"names\""));
    }

    #[test]
    fn rejects_names_it_cannot_place() {
        for (names, why) in [
            (
                r#"{ "tittle": "X" }"#,
                "names.tittle is not a TrackNameData field",
            ),
            (
                r#"{ "title": { "ger": "X" } }"#,
                "names.title needs an English text",
            ),
            (r#"{ "title": " " }"#, "names.title needs an English text"),
            (
                r#"{ "title": { "eng": "X", "GER": "Y" } }"#,
                r#"names.title: "GER" is not a language code"#,
            ),
        ] {
            let json = OKAYAMA_LIKE.replace(r#""ers":"#, &format!(r#""names": {names}, "ers":"#));
            let Err(Error::Map(e)) = TrackPackage::parse(json.as_bytes()) else {
                panic!("{names} should be rejected");
            };
            assert!(e.starts_with(why), "{e}");
        }
    }

    #[test]
    fn rejects_escaping_paths() {
        let bad = OKAYAMA_LIKE.replace("testring.erp", "../x.erp");
        assert!(TrackPackage::parse(bad.as_bytes()).is_err());
    }

    #[test]
    fn extracts_flag_art_from_the_erp() {
        use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, MAGIC, Resource};
        let dir = std::env::temp_dir().join(format!("swofty-art-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        let pkg = TrackPackage::parse(OKAYAMA_LIKE.as_bytes()).unwrap();
        std::fs::write(
            dir.join("ui/images.json"),
            r#"{ "resources": { "flag_rectangle": "eaid://ui/flag.tif" } }"#,
        )
        .unwrap();
        let fragment = |raw: Vec<u8>| Fragment::new(*b"temp", raw.len() as u64, 0, 0, raw);
        let mut head = vec![0; 40];
        for (at, v) in [(8, 0x46u32), (12, 4), (16, 4)] {
            head[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        let block = vec![
            0x40, 0x20, 0x10, 0x02, 0xf9, 0xff, 0xff, 0xff, 0x01, 0, 0, 0, 0, 0, 0, 0,
        ];
        let mut header = [0; HEADER_LEN];
        header[..4].copy_from_slice(MAGIC);
        let mut erp = Erp {
            header,
            version: 3,
            resources: vec![Resource {
                name: "eaid://ui/flag.tif.image".into(),
                kind: [0; 16],
                unk: vec![0; 4],
                fragments: vec![fragment(head), fragment(block)],
                hash: [0; 16],
            }],
        };
        std::fs::write(dir.join(&pkg.erp), erp.to_bytes().unwrap()).unwrap();
        let art = art(&dir, &pkg);
        let flag = std::fs::read(art.flag.unwrap()).unwrap();
        assert!(flag.starts_with(b"\x89PNG"));
        assert_eq!(art.preview, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn zip_needs_its_erp() {
        let dir = std::env::temp_dir().join(format!("swofty-map-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.zip");
        let bad = dir.join("bad.zip");
        write_zip(&good, OKAYAMA_LIKE, true);
        write_zip(&bad, OKAYAMA_LIKE, false);
        assert_eq!(read_zip_manifest(&good).unwrap().track_code, "testring");
        assert!(read_zip_manifest(&bad).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
