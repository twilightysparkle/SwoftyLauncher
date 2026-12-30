use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use swofty_formats::bxml::{Document, Element};
use swofty_formats::erp::{Entry, ErpFile, Packer, Resource, ZSTD_LEVEL};

use crate::{Error, Result, io_err};

pub const TEAMS: &str = "2025_asset_groups/f1_2026_vehicle_package/teams";
/// The 2025 cars. Their handling files have no TrackSettings at all, so a track gets an entry there only from the
/// manifest's own 2025 keys ([`BARE_FIELDS`]).
pub const TEAMS_2025: &str = "2025_asset_groups/f1_2025_vehicle_package/teams";
const ERS: &[u8] = b"EnergyRecoverySystem";
const SETTINGS: &[u8] = b"TrackSettings";
const COUNT: &[u8] = b"numTrackSettingsTypes";
pub const FIELDS: &[&str] = &[
    "Track",
    "MediumDeployFactor",
    "MediumDerateFactor",
    "HotLapDeployFactor",
    "HotLapDerateFactor",
    "HarvestFactorMGUH",
    "OverrideDetectionLapProgress",
    "OverrideActivationLapProgress",
    "HarvestLimitMGUK",
    "HarvestLimitQualifyingMGUK",
    "HarvestTorqueFactor",
];

/// The manifest keys for a car whose handling file has no TrackSettings (the 2025 cars), each with the TrackSettings
/// field it sets. The game reads every car's EnergyRecoverySystem with the same reader, and a TrackSettings entry for
/// the track being loaded overrides the Common HarvestLimitMGUK and HarvestLimitQualifyingMGUK of that car; the per
/// lap deploy limit (Common DeployLimitMGUK) has no per-track field in the handling file. The 2025 cars harvest and deploy on another
/// scale than the 2026 cars (2 MJ a lap against 8.5 MJ), so they never take the 2026 values: a manifest names theirs.
/// The deploy limit goes through [`DEPLOY_KEYS`] instead.
pub const BARE_FIELDS: &[(&str, &str)] = &[
    ("HarvestLimitMGUK2025", "HarvestLimitMGUK"),
    ("HarvestLimitQualifyingMGUK2025", "HarvestLimitQualifyingMGUK"),
];

/// The manifest keys for the energy a car may deploy per lap, each with the setup mode a number reaches (`f1_26` the
/// 2026 cars, `f1` the 2025 cars). A key may instead hold an object of setup modes and energies, such as
/// `{ "f1_26": 64e6, "swofty_f1": 12e6 }`, which reaches the cars of each setup mode named, a season's own among them:
/// the launcher can't tell which generation's values a season's cars run, so the manifest names its modes. The game
/// reads a car's deploy limit (Common DeployLimitMGUK) from its handling file for every track alike, so these keys
/// change no handling file: the build writes a `car.profile` record per setup mode ([`deploy_profiles`]) and the
/// in-game core sets the cars' live `ers.deploy_limit` while the track is raced.
pub const DEPLOY_KEYS: &[(&str, &str)] = &[("DeployLimitMGUK", "f1_26"), ("DeployLimitMGUK2025", "f1")];
/// The live field the profiles set, in J per lap, and the most it takes.
pub const DEPLOY_FIELD: &str = "ers.deploy_limit";
pub const DEPLOY_LIMIT_MAX: f64 = 1e8;

/// The data file [`deploy_profiles`] is placed as, relative to the folder of the addon that adds the track.
pub fn deploy_profiles_file(code: &str) -> String {
    format!("registry/swofty-track-ers-{code}.json")
}

fn deploy_joules(code: &str, key: &str, v: &serde_json::Value) -> Result<f64> {
    v.as_f64()
        .filter(|j| j.is_finite() && *j > 0.0 && *j <= DEPLOY_LIMIT_MAX)
        .ok_or_else(|| {
            Error::Map(format!(
                "track {code}: ers {key} is {v}; it takes the energy a car may deploy per lap in J, above 0 and \
                 at most {DEPLOY_LIMIT_MAX}, or an object of setup modes and such energies"
            ))
        })
}

fn setup_mode_name(mode: &str) -> bool {
    !mode.is_empty()
        && mode.len() <= 64
        && mode
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// The setup modes a track's deploy keys ([`DEPLOY_KEYS`]) name, each with its energy in J per lap. A setup mode named
/// twice (in both keys, say) fails, so a manifest never depends on which key wins.
pub fn deploy_limits(
    code: &str,
    values: &BTreeMap<String, serde_json::Value>,
) -> Result<BTreeMap<String, f64>> {
    let mut out = BTreeMap::new();
    for (key, default_mode) in DEPLOY_KEYS {
        let Some(v) = values.get(*key) else {
            continue;
        };
        let pairs: Vec<(String, f64)> = match v.as_object() {
            Some(modes) if !modes.is_empty() => modes
                .iter()
                .map(|(mode, j)| {
                    if !setup_mode_name(mode) {
                        return Err(Error::Map(format!(
                            "track {code}: ers {key} names the setup mode \"{mode}\"; a setup mode is lower-case \
                             letters, digits and _ (f1_26, f1, swofty_f1)"
                        )));
                    }
                    Ok((mode.clone(), deploy_joules(code, &format!("{key}.{mode}"), j)?))
                })
                .collect::<Result<_>>()?,
            _ => vec![((*default_mode).to_owned(), deploy_joules(code, key, v)?)],
        };
        for (mode, joules) in pairs {
            if out.insert(mode.clone(), joules).is_some() {
                return Err(Error::Map(format!(
                    "track {code}: ers sets the deploy limit of setup mode {mode} twice; name it in one key only"
                )));
            }
        }
    }
    Ok(out)
}

/// The `car.profile` data file for a track's deploy limits ([`deploy_limits`]), or `None` when its manifest has none
/// of the keys. Each profile holds on the track only (as the core names it: the game's row `game/<code>`, or the
/// record `<addon>/<code>` of the addon that adds it) and in sessions of one setup mode, so no other track and no
/// other setup mode's cars are touched.
pub fn deploy_profiles(
    addon: &str,
    code: &str,
    values: &BTreeMap<String, serde_json::Value>,
) -> Result<Option<String>> {
    let mut profiles = serde_json::Map::new();
    for (setup_mode, joules) in deploy_limits(code, values)? {
        profiles.insert(
            format!("track_ers_{code}_{setup_mode}"),
            serde_json::json!({
                "within": [
                    { "track": [format!("game/{code}"), format!("{addon}/{code}")] },
                    { "setup_mode": setup_mode },
                ],
                DEPLOY_FIELD: joules,
            }),
        );
    }
    if profiles.is_empty() {
        return Ok(None);
    }
    let mut text =
        serde_json::to_string_pretty(&serde_json::json!({ "car.profile": profiles })).expect("serialisable");
    text.push('\n');
    Ok(Some(text))
}

pub struct ErsMap<'a> {
    pub code: &'a str,
    pub base: &'a str,
    pub values: &'a BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ErsBuild {
    pub dir: Option<PathBuf>,
    pub replaced: BTreeMap<String, PathBuf>,
    pub handling_files: usize,
    pub notes: Vec<String>,
}

pub fn format_value(v: &serde_json::Value) -> Result<String> {
    match v {
        serde_json::Value::Number(n) if n.is_i64() || n.is_u64() => Ok(n.to_string()),
        serde_json::Value::Number(n) => {
            let f = n.as_f64().expect("number");
            Ok(if f.fract() == 0.0 && f.abs() >= 1e6 {
                format!("{}", f as i64)
            } else {
                format!("{f}")
            })
        }
        serde_json::Value::String(s) => Ok(s.clone()),
        other => Err(Error::Map(format!("ers value {other} is not a number"))),
    }
}

fn ers_node(root: &mut Element) -> Option<&mut Element> {
    root.children
        .iter_mut()
        .find(|c| c.name == ERS && c.child(SETTINGS).is_some())
}

fn track_of(e: &Element) -> Option<&[u8]> {
    e.child(b"Track")?.attr(b"value")
}

fn has_bare_keys(map: &ErsMap) -> bool {
    BARE_FIELDS.iter().any(|(key, _)| map.values.contains_key(*key))
}

fn bare_values(map: &ErsMap) -> Result<Vec<(&'static str, String)>> {
    BARE_FIELDS
        .iter()
        .filter_map(|(key, field)| map.values.get(*key).map(|v| format_value(v).map(|v| (*field, v))))
        .collect()
}

/// The EnergyRecoverySystem of a car without the 2026 cars' TrackSettings list: the handling file's own (a child of
/// the root, not an upgrade's, with a Common HarvestLimitMGUK), without the list's count attribute, and without an
/// entry for the track's base to clone. The entries [`add_bare_track`] adds leave the count attribute out (the game
/// counts the elements), so the node is still this kind when a built file is edited again.
fn bare_node<'e>(root: &'e mut Element, map: &ErsMap) -> Option<&'e mut Element> {
    root.children.iter_mut().find(|c| {
        c.name == ERS
            && c.attr(COUNT).is_none()
            && c.child(b"Common")
                .is_some_and(|common| common.child(b"HarvestLimitMGUK").is_some())
            && !(map.base != map.code
                && c.children
                    .iter()
                    .any(|t| t.name == SETTINGS && track_of(t) == Some(map.base.as_bytes())))
    })
}

/// Gives a car without TrackSettings an entry for the track, holding the track's name and the manifest's 2025 harvest
/// limits and nothing else: the other TrackSettings fields keep the values the car has without an entry (the game
/// starts an entry's deploy and derate factors at the same values as the set it uses when no entry matches).
pub fn add_bare_track(root: &mut Element, map: &ErsMap) -> Result<bool> {
    let values = bare_values(map)?;
    if values.is_empty() {
        return Ok(false);
    }
    let Some(ers) = bare_node(root, map) else {
        return Ok(false);
    };
    let common = ers.child(b"Common").expect("checked");
    let leaf = common.child(b"HarvestLimitMGUK").expect("checked").clone();
    let code = map.code.as_bytes();
    let at = match ers
        .children
        .iter()
        .position(|c| c.name == SETTINGS && track_of(c) == Some(code))
    {
        Some(i) => i,
        None => {
            let count = ers.children_named(SETTINGS).count();
            let mut entry = common.clone();
            entry.name = SETTINGS.to_vec();
            entry.attrs = vec![(b"name".to_vec(), count.to_string().into_bytes())];
            let mut track = leaf.clone();
            track.name = b"Track".to_vec();
            track.attrs = vec![(b"value".to_vec(), code.to_vec())];
            entry.children = vec![track];
            let after = ers
                .children
                .iter()
                .rposition(|c| c.name == SETTINGS || c.name == b"Mode" || c.name == b"Common")
                .expect("has Common");
            ers.children.insert(after + 1, entry);
            after + 1
        }
    };
    let entry = &mut ers.children[at];
    for (field, value) in values {
        if let Some(f) = entry.child_mut(field.as_bytes()) {
            f.set_attr(b"value", value.as_bytes());
            continue;
        }
        let mut new = leaf.clone();
        new.name = field.as_bytes().to_vec();
        new.attrs = vec![(b"value".to_vec(), value.into_bytes())];
        entry.children.push(new);
    }
    Ok(true)
}

pub fn add_track(root: &mut Element, map: &ErsMap) -> Result<bool> {
    if bare_node(root, map).is_some() {
        return add_bare_track(root, map);
    }
    let Some(ers) = ers_node(root) else {
        return Ok(false);
    };
    let code = map.code.as_bytes();
    let count = ers.children_named(SETTINGS).count();
    let at = match ers
        .children
        .iter()
        .position(|c| c.name == SETTINGS && track_of(c) == Some(code))
    {
        Some(i) => i,
        None => {
            let Some(base) = ers
                .children
                .iter()
                .find(|c| c.name == SETTINGS && track_of(c) == Some(map.base.as_bytes()))
                .cloned()
            else {
                return Ok(false);
            };
            let mut new = base;
            new.set_attr(b"name", count.to_string().as_bytes());
            if let Some(t) = new.child_mut(b"Track") {
                t.set_attr(b"value", code);
            }
            let last = ers
                .children
                .iter()
                .rposition(|c| c.name == SETTINGS)
                .expect("has settings");
            ers.children.insert(last + 1, new);
            ers.set_attr(COUNT, (count + 1).to_string().as_bytes());
            last + 1
        }
    };
    let template = ers.children[at]
        .children
        .iter()
        .find(|c| c.name != b"Track")
        .or_else(|| ers.children[at].children.first())
        .cloned()
        .ok_or_else(|| Error::Map("an ERS TrackSettings entry has no fields".into()))?;
    let entry = &mut ers.children[at];
    for (key, value) in map.values {
        // A key that is no TrackSettings field (the deploy limits of DEPLOY_KEYS, or a newer track's key this
        // build does not know) is left out rather than refusing the whole build.
        let Some(order) = FIELDS.iter().position(|f| f == key).filter(|&i| i > 0) else {
            continue;
        };
        let value = format_value(value)?;
        if let Some(f) = entry.child_mut(key.as_bytes()) {
            f.set_attr(b"value", value.as_bytes());
            continue;
        }
        let mut leaf = template.clone();
        leaf.name = key.as_bytes().to_vec();
        leaf.attrs = vec![(b"value".to_vec(), value.into_bytes())];
        leaf.children.clear();
        let pos = entry
            .children
            .iter()
            .position(|c| {
                FIELDS
                    .iter()
                    .position(|f| f.as_bytes() == c.name.as_slice())
                    .is_some_and(|i| i > order)
            })
            .unwrap_or(entry.children.len());
        entry.children.insert(pos, leaf);
    }
    Ok(true)
}

pub(crate) fn set_data(packer: &Packer, res: &mut Resource, index: usize, data: &[u8]) -> Result<()> {
    crate::erp::pack::set_fragment_at(packer, res, index, data, ZSTD_LEVEL)
}

#[cfg(test)]
thread_local! {
    static PARSED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether the ERS edit for `maps` can change the handling file `data`. A BXML file keeps its element names and
/// attribute values as they are, so one without TrackSettings under EnergyRecoverySystem, or without a Track value
/// naming a map's track or its base, has nothing [`add_track`] can change, unless a map has 2025 keys
/// ([`BARE_FIELDS`]) and the file has no count of TrackSettings entries, as a car without the list. A file that is not
/// BXML is left to the parser.
fn may_change(data: &[u8], maps: &[ErsMap]) -> bool {
    let has = |needle: &[u8]| data.windows(needle.len()).any(|w| w == needle);
    let value = |track: &str| [&b"value\0"[..], track.as_bytes(), b"\0"].concat();
    !data.starts_with(swofty_formats::bxml::MAGIC)
        || has(&[ERS, b"\0"].concat())
            && (has(&[SETTINGS, b"\0"].concat())
                && maps.iter().any(|m| has(&value(m.code)) || has(&value(m.base)))
                || !has(&[COUNT, b"\0"].concat())
                    && has(b"HarvestLimitMGUK\0")
                    && maps.iter().any(has_bare_keys))
}

pub fn edit_vtf(res: &Resource, maps: &[ErsMap], packer: &Packer) -> Result<Option<Resource>> {
    let data = res.fragments[0].data()?;
    if !may_change(&data, maps) {
        return Ok(None);
    }
    #[cfg(test)]
    PARSED.with(|n| n.set(n.get() + 1));
    let mut doc = Document::parse(&data)?;
    let mut changed = false;
    for m in maps {
        changed |= add_track(&mut doc.root, m)?;
    }
    if !changed {
        return Ok(None);
    }
    let bytes = doc.to_bytes();
    if bytes == data {
        return Ok(None);
    }
    let mut out = res.clone();
    set_data(packer, &mut out, 0, &bytes)?;
    if let Some(stats) = out.fragments.get(1) {
        let old = stats.data()?;
        let version = old
            .get(4..8)
            .map_or(1, |b| u32::from_le_bytes(b.try_into().expect("4 bytes")));
        set_data(packer, &mut out, 1, &doc.string_stats(version))?;
    }
    Ok(Some(out))
}

/// Whether `rel` is a team archive of a vehicle package, whose handling files take the tracks' entries.
pub fn is_car_archive(rel: &str) -> bool {
    let rel = rel.to_ascii_lowercase();
    rel.starts_with("2025_asset_groups/")
        && rel.contains("_vehicle_package/teams/")
        && crate::erp::is_archive_name(&rel)
}

pub fn in_teams(rel: &str) -> bool {
    [TEAMS, TEAMS_2025].iter().any(|teams| {
        rel.len() >= teams.len()
            && rel.is_char_boundary(teams.len())
            && rel[..teams.len()].eq_ignore_ascii_case(teams)
    })
}

/// Writes to `out` a copy of the archive at `src` with the tracks' entries in its handling files, and returns how
/// many handling files changed; with none it writes nothing.
pub fn edit_archive(src: &Path, maps: &[ErsMap], out: &Path, packer: &Packer) -> Result<usize> {
    let file = ErpFile::open(src)?;
    let mut replace = BTreeMap::new();
    for (i, r) in file.erp.resources.iter().enumerate() {
        if r.kind() == "VTF"
            && let Some(new) = edit_vtf(&file.load(r)?, maps, packer)?
        {
            replace.insert(i, new);
        }
    }
    let changed = replace.len();
    if changed == 0 {
        return Ok(0);
    }
    let entries = file
        .erp
        .resources
        .iter()
        .enumerate()
        .map(|(i, r)| match replace.remove(&i) {
            Some(new) => Entry::Owned(new),
            None => Entry::Copy(r),
        })
        .collect();
    let dir = out.parent().expect("has parent");
    std::fs::create_dir_all(dir).map_err(io_err(dir))?;
    file.write(entries, out)?;
    Ok(changed)
}

fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) -> Result<()> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for e in rd {
        let p = e.map_err(io_err(dir))?.path();
        if p.is_dir() {
            walk(&p, base, out)?;
        } else if p.extension().is_some_and(|x| x == "erp")
            && p.file_name()
                .is_some_and(|n| crate::erp::is_archive_name(&n.to_string_lossy()))
        {
            out.push(
                p.strip_prefix(base)
                    .expect("under base")
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
    Ok(())
}

/// The stock car archives the tracks' entries go into: the 2026 cars', and the 2025 cars' too when a track's manifest
/// has 2025 keys ([`BARE_FIELDS`]).
pub fn car_archives(game: &Path, maps: &[ErsMap]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    walk(&game.join(TEAMS), game, &mut out)?;
    if maps.iter().any(has_bare_keys) {
        walk(&game.join(TEAMS_2025), game, &mut out)?;
    }
    out.sort();
    Ok(out)
}

pub fn stamp(maps: &[ErsMap], archives: &[String], original: &dyn Fn(&str) -> PathBuf) -> Result<String> {
    let mut h = <sha2::Sha256 as sha2::Digest>::new();
    for m in maps {
        sha2::Digest::update(
            &mut h,
            format!(
                "{}|{}|{}",
                m.code,
                m.base,
                serde_json::to_string(m.values).expect("json")
            ),
        );
    }
    for rel in archives {
        let p = original(rel);
        let meta = std::fs::metadata(&p).map_err(io_err(&p))?;
        sha2::Digest::update(&mut h, format!("{rel}|{}|{:?}", meta.len(), meta.modified().ok()));
    }
    Ok(crate::game_folder::baseline::hex(&sha2::Digest::finalize(h))[..16].to_owned())
}

pub fn build_ers(
    maps: &[ErsMap],
    game: &Path,
    original: &dyn Fn(&str) -> PathBuf,
    cache: &Path,
    packer: &Packer,
    cancel: &dyn Fn() -> Result<()>,
) -> Result<ErsBuild> {
    let mut build = ErsBuild::default();
    if maps.is_empty() {
        return Ok(build);
    }
    let archives = car_archives(game, maps)?;
    let out = cache.join(stamp(maps, &archives, original)?);
    build.dir = Some(out.clone());
    let done = out.join(".done");
    let damaged = |rel: &String| crate::durable::damaged(&out.join(rel)).is_some();
    if done.is_file() && !archives.iter().any(damaged) {
        build.handling_files = std::fs::read_to_string(&done)
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0);
    } else {
        std::fs::remove_file(&done).ok();
        for rel in &archives {
            cancel()?;
            let dst = out.join(rel);
            std::fs::remove_file(&dst).ok();
            build.handling_files += edit_archive(&original(rel), maps, &dst, packer)?;
        }
        std::fs::create_dir_all(&out).map_err(io_err(&out))?;
        crate::durable::mark(&out, &done, build.handling_files.to_string().as_bytes());
    }
    for rel in &archives {
        let dst = out.join(rel);
        if dst.is_file() {
            build.replaced.insert(rel.clone(), dst);
        }
    }
    for m in maps {
        if !m.values.is_empty() && build.handling_files == 0 {
            build.notes.push(format!(
                "{}: no car has ERS settings for {} to copy",
                m.code, m.base
            ));
        }
    }
    Ok(build)
}

#[cfg(test)]
mod tests {
    use super::*;
    use swofty_formats::bxml::Kind;

    #[test]
    fn a_cancelled_build_stops_before_the_next_car_and_keeps_no_result() {
        let dir = std::env::temp_dir().join(format!("swofty-ers-cancel-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let car = dir.join("game").join(TEAMS).join("a/a.erp");
        std::fs::create_dir_all(car.parent().unwrap()).unwrap();
        std::fs::write(&car, b"not an archive").unwrap();
        let values = BTreeMap::from([("HarvestLimitMGUK".to_owned(), serde_json::json!(9000000))]);
        let maps = [ErsMap {
            code: "bahrain24",
            base: "bahrain",
            values: &values,
        }];
        let game = dir.join("game");
        let cache = dir.join("cache");
        let built = build_ers(
            &maps,
            &game,
            &|rel| game.join(rel),
            &cache,
            &Packer::cached(dir.join("zstd")),
            &|| Err(Error::Cancelled),
        );
        let kept = cache.exists();
        std::fs::remove_dir_all(&dir).ok();
        assert!(matches!(built, Err(Error::Cancelled)));
        assert!(!kept, "a cancelled build left a result for the next one");
    }

    #[test]
    fn a_damaged_ers_archive_is_made_again() {
        use crate::erp::pack::frame_cache;
        let dir = std::env::temp_dir().join(format!("swofty-ers-damaged-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let game = dir.join("game");
        let car = game.join(TEAMS).join("a/a.erp");
        std::fs::create_dir_all(car.parent().unwrap()).unwrap();
        let settings = el(
            "TrackSettings",
            &[("name", "0")],
            vec![leaf("Track", "bahrain"), leaf("HarvestLimitMGUK", "7400000")],
        );
        let root = el(
            "VTF",
            &[],
            vec![el(
                "EnergyRecoverySystem",
                &[("numTrackSettingsTypes", "1")],
                vec![settings],
            )],
        );
        let data = Document {
            root,
            tail: Vec::new(),
        }
        .to_bytes();
        let res = frame_cache::zstd_resource("eaid://vehicle_package/teams/a/a.vtf", "VTF", &data);
        std::fs::write(&car, crate::durable::tests::archive_of(vec![res])).unwrap();
        let values = BTreeMap::from([("HarvestLimitMGUK".to_owned(), serde_json::json!(9000000))]);
        let maps = [ErsMap {
            code: "bahrain24",
            base: "bahrain",
            values: &values,
        }];
        let build = || {
            build_ers(
                &maps,
                &game,
                &|rel| game.join(rel),
                &dir.join("cache"),
                &Packer::cached(dir.join("zstd")),
                &|| Ok(()),
            )
            .unwrap()
        };
        let first = build();
        assert_eq!(first.handling_files, 1);
        let out = first.replaced.values().next().unwrap().clone();
        let whole = std::fs::read(&out).unwrap();

        crate::durable::tests::zero_in_place(&out, 0);
        assert_eq!(build().handling_files, 1);
        assert_eq!(std::fs::read(&out).unwrap(), whole);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_second_ers_edit_takes_its_frames_from_the_cache() {
        use crate::erp::pack::frame_cache;
        let padding = (0..900)
            .map(|i| leaf(&format!("Pad{i}"), "0.123456789"))
            .collect();
        let root = el(
            "VTF",
            &[],
            vec![
                el(
                    "EnergyRecoverySystem",
                    &[("numTrackSettingsTypes", "1")],
                    vec![el(
                        "TrackSettings",
                        &[("name", "0")],
                        vec![leaf("Track", "bahrain"), leaf("HarvestLimitMGUK", "7400000")],
                    )],
                ),
                el("Padding", &[], padding),
            ],
        );
        let data = Document {
            root,
            tail: Vec::new(),
        }
        .to_bytes();
        assert!(
            data.len() > 16 << 10,
            "the handling file is {} bytes, under the cached size",
            data.len()
        );
        let res = frame_cache::zstd_resource("eaid://vehicle_package/teams/a/a.vtf", "VTF", &data);
        let values = BTreeMap::from([("HarvestLimitMGUK".to_owned(), serde_json::json!(9000000))]);
        let maps = [ErsMap {
            code: "bahrain24",
            base: "bahrain",
            values: &values,
        }];
        let dir = std::env::temp_dir().join(format!("swofty-ers-frames-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let packer = Packer::cached(&dir);
        let first = edit_vtf(&res, &maps, &packer).unwrap().unwrap();
        assert!(!frame_cache::marked(first.fragments[0].raw().unwrap()));
        assert_eq!(frame_cache::mark(&dir), 1);
        let second = edit_vtf(&res, &maps, &packer).unwrap().unwrap();
        assert!(frame_cache::marked(second.fragments[0].raw().unwrap()));
        assert_eq!(
            second.fragments[0].data().unwrap(),
            first.fragments[0].data().unwrap()
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    fn leaf(name: &str, v: &str) -> Element {
        Element {
            kind: Kind::Element,
            pad: 0,
            name: name.as_bytes().to_vec(),
            attrs: vec![(b"value".to_vec(), v.as_bytes().to_vec())],
            children: Vec::new(),
            end_pad: 0,
        }
    }

    fn el(name: &str, attrs: &[(&str, &str)], children: Vec<Element>) -> Element {
        Element {
            kind: Kind::Element,
            pad: 0,
            name: name.as_bytes().to_vec(),
            attrs: attrs
                .iter()
                .map(|(k, v)| (k.as_bytes().to_vec(), v.as_bytes().to_vec()))
                .collect(),
            children,
            end_pad: 0,
        }
    }

    #[test]
    fn adds_a_track_cloned_from_its_base() {
        let mut root = el(
            "VTF",
            &[],
            vec![el(
                "EnergyRecoverySystem",
                &[("numTrackSettingsTypes", "1")],
                vec![el(
                    "TrackSettings",
                    &[("name", "0")],
                    vec![
                        leaf("Track", "bahrain"),
                        leaf("MediumDeployFactor", "0.8"),
                        leaf("HarvestLimitMGUK", "7400000"),
                    ],
                )],
            )],
        );
        let values = BTreeMap::from([
            ("HarvestLimitMGUK".to_owned(), serde_json::json!(9000000)),
            ("HotLapDerateFactor".to_owned(), serde_json::json!(0.1)),
        ]);
        let m = ErsMap {
            code: "bahrain24",
            base: "bahrain",
            values: &values,
        };
        assert!(add_track(&mut root, &m).unwrap());
        let ers = &root.children[0];
        assert_eq!(ers.attr(b"numTrackSettingsTypes"), Some(&b"2"[..]));
        let new = &ers.children[1];
        assert_eq!(new.attr(b"name"), Some(&b"1"[..]));
        let names: Vec<&[u8]> = new.children.iter().map(|c| c.name.as_slice()).collect();
        assert_eq!(
            names,
            [
                &b"Track"[..],
                b"MediumDeployFactor",
                b"HotLapDerateFactor",
                b"HarvestLimitMGUK"
            ]
        );
        assert_eq!(
            new.child(b"Track").unwrap().attr(b"value"),
            Some(&b"bahrain24"[..])
        );
        assert_eq!(
            new.child(b"HarvestLimitMGUK").unwrap().attr(b"value"),
            Some(&b"9000000"[..])
        );
        assert_eq!(
            new.child(b"HotLapDerateFactor").unwrap().attr(b"value"),
            Some(&b"0.1"[..])
        );
        assert!(add_track(&mut root, &m).unwrap());
        assert_eq!(root.children[0].children.len(), 2);
    }

    fn car_2025() -> Element {
        el(
            "VTF",
            &[],
            vec![
                el(
                    "EnergyRecoverySystem",
                    &[("numCommonTypes", "1"), ("numModeTypes", "1")],
                    vec![
                        el(
                            "Common",
                            &[],
                            vec![
                                leaf("MaxDeployPower", "126.3e3"),
                                leaf("HarvestLimitMGUK", "2.0e6"),
                                leaf("DeployLimitMGUK", "4.0e6"),
                            ],
                        ),
                        el("Mode", &[("name", "0")], vec![leaf("DeployFactor", "1.0")]),
                    ],
                ),
                el(
                    "Upgrade",
                    &[],
                    vec![el(
                        "EnergyRecoverySystem",
                        &[("numCommonTypes", "1")],
                        vec![el("Common", &[], vec![leaf("BaseWearRateES", "0.5")])],
                    )],
                ),
            ],
        )
    }

    #[test]
    fn a_car_without_track_settings_gets_an_entry_from_the_2025_keys_only() {
        let mut root = car_2025();
        let values = BTreeMap::from([
            ("HarvestLimitMGUK".to_owned(), serde_json::json!(43000000)),
            ("MediumDeployFactor".to_owned(), serde_json::json!(0.8)),
            ("HarvestLimitMGUK2025".to_owned(), serde_json::json!(9500000)),
            (
                "HarvestLimitQualifyingMGUK2025".to_owned(),
                serde_json::json!(8000000.0),
            ),
        ]);
        let m = ErsMap {
            code: "nordschleife",
            base: "spa",
            values: &values,
        };
        assert!(add_track(&mut root, &m).unwrap());
        let ers = &root.children[0];
        assert_eq!(ers.attr(b"numTrackSettingsTypes"), None);
        let names: Vec<&[u8]> = ers.children.iter().map(|c| c.name.as_slice()).collect();
        assert_eq!(names, [&b"Common"[..], b"Mode", b"TrackSettings"]);
        let new = &ers.children[2];
        assert_eq!(new.attrs, [(b"name".to_vec(), b"0".to_vec())]);
        let fields: Vec<(&[u8], &[u8])> = new
            .children
            .iter()
            .map(|c| (c.name.as_slice(), c.attr(b"value").unwrap()))
            .collect();
        assert_eq!(
            fields,
            [
                (&b"Track"[..], &b"nordschleife"[..]),
                (b"HarvestLimitMGUK", b"9500000"),
                (b"HarvestLimitQualifyingMGUK", b"8000000"),
            ]
        );
        assert_eq!(
            ers.child(b"Common")
                .unwrap()
                .child(b"HarvestLimitMGUK")
                .unwrap()
                .attr(b"value"),
            Some(&b"2.0e6"[..])
        );
        assert_eq!(root.children[1], car_2025().children[1]);

        // Again, and a second track: the entry is updated in place, the next one follows it.
        let once = root.clone();
        assert!(add_track(&mut root, &m).unwrap());
        assert_eq!(root, once);
        let other = ErsMap {
            code: "avus",
            base: "spa",
            values: &values,
        };
        assert!(add_track(&mut root, &other).unwrap());
        let ers = &root.children[0];
        assert_eq!(ers.children.len(), 4);
        assert_eq!(ers.children[3].attr(b"name"), Some(&b"1"[..]));
        assert_eq!(track_of(&ers.children[3]), Some(&b"avus"[..]));
    }

    #[test]
    fn a_car_without_track_settings_is_left_alone_without_2025_keys() {
        let mut root = car_2025();
        let values = BTreeMap::from([("HarvestLimitMGUK".to_owned(), serde_json::json!(43000000))]);
        let m = ErsMap {
            code: "nordschleife",
            base: "spa",
            values: &values,
        };
        assert!(!add_track(&mut root, &m).unwrap());
        assert_eq!(root, car_2025());
        assert!(!may_change(
            &Document {
                root,
                tail: Vec::new()
            }
            .to_bytes(),
            &[m]
        ));
    }

    #[test]
    fn the_2025_keys_do_not_reach_a_car_with_track_settings() {
        let mut root = el(
            "VTF",
            &[],
            vec![el(
                "EnergyRecoverySystem",
                &[("numTrackSettingsTypes", "1")],
                vec![
                    el("Common", &[], vec![leaf("HarvestLimitMGUK", "8.5e6")]),
                    el(
                        "TrackSettings",
                        &[("name", "0")],
                        vec![leaf("Track", "spa"), leaf("HarvestLimitMGUK", "7400000")],
                    ),
                ],
            )],
        );
        let values = BTreeMap::from([
            ("HarvestLimitMGUK".to_owned(), serde_json::json!(43000000)),
            ("HarvestLimitMGUK2025".to_owned(), serde_json::json!(9500000)),
        ]);
        let m = ErsMap {
            code: "nordschleife",
            base: "spa",
            values: &values,
        };
        assert!(add_track(&mut root, &m).unwrap());
        let new = &root.children[0].children[2];
        assert_eq!(
            new.child(b"HarvestLimitMGUK").unwrap().attr(b"value"),
            Some(&b"43000000"[..])
        );
        assert!(new.child(b"HarvestLimitMGUK2025").is_none());
        assert_eq!(new.children.len(), 2);
    }

    #[test]
    fn the_2025_cars_are_walked_only_for_2025_keys() {
        let dir = std::env::temp_dir().join(format!("swofty-ers-2025-{}", std::process::id()));
        for teams in [TEAMS, TEAMS_2025] {
            let d = dir.join(teams).join("ferrari/wep");
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("ferrari.erp"), b"").unwrap();
            std::fs::write(d.join("._ferrari.erp"), [0, 5, 0x16, 7]).unwrap();
        }
        let plain = BTreeMap::from([("HarvestLimitMGUK".to_owned(), serde_json::json!(9000000))]);
        let both = BTreeMap::from([("HarvestLimitMGUK2025".to_owned(), serde_json::json!(9000000))]);
        let map = |values| ErsMap {
            code: "a",
            base: "spa",
            values,
        };
        assert_eq!(car_archives(&dir, &[map(&plain)]).unwrap().len(), 1);
        let all = car_archives(&dir, &[map(&plain), map(&both)]).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|rel| in_teams(rel) && is_car_archive(rel)));
        assert!(all.iter().all(|rel| rel.ends_with("/wep/ferrari.erp")), "{all:?}");
        assert!(!is_car_archive(&format!("{TEAMS}/ferrari/wep/._ferrari.erp")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_key_this_build_does_not_know_is_left_out() {
        let mut root = el(
            "VTF",
            &[],
            vec![el(
                "EnergyRecoverySystem",
                &[("numTrackSettingsTypes", "1")],
                vec![el(
                    "TrackSettings",
                    &[("name", "0")],
                    vec![leaf("Track", "bahrain"), leaf("MediumDeployFactor", "0.8")],
                )],
            )],
        );
        let values = BTreeMap::from([
            ("DeployLimitMGUK".to_owned(), serde_json::json!(4000000)),
            ("MediumDeployFactor".to_owned(), serde_json::json!(0.9)),
        ]);
        let m = ErsMap {
            code: "qiddiya",
            base: "bahrain",
            values: &values,
        };
        assert!(add_track(&mut root, &m).unwrap());
        let new = &root.children[0].children[1];
        assert!(new.child(b"DeployLimitMGUK").is_none());
        assert_eq!(
            new.child(b"MediumDeployFactor").unwrap().attr(b"value"),
            Some(&b"0.9"[..])
        );
    }

    #[test]
    fn the_deploy_keys_make_a_profile_per_car_generation_for_the_track_only() {
        let values = BTreeMap::from([
            ("DeployLimitMGUK".to_owned(), serde_json::json!(26000000)),
            ("DeployLimitMGUK2025".to_owned(), serde_json::json!(8e6)),
            ("HarvestLimitMGUK".to_owned(), serde_json::json!(17000000)),
        ]);
        let text = deploy_profiles("mod.ring", "ring", &values).unwrap().unwrap();
        assert!(text.ends_with('\n'));
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            v,
            serde_json::json!({ "car.profile": {
                "track_ers_ring_f1_26": {
                    "within": [ { "track": ["game/ring", "mod.ring/ring"] }, { "setup_mode": "f1_26" } ],
                    "ers.deploy_limit": 26000000.0
                },
                "track_ers_ring_f1": {
                    "within": [ { "track": ["game/ring", "mod.ring/ring"] }, { "setup_mode": "f1" } ],
                    "ers.deploy_limit": 8000000.0
                }
            } })
        );
        assert_eq!(
            deploy_profiles_file("ring"),
            "registry/swofty-track-ers-ring.json"
        );
    }

    #[test]
    fn one_deploy_key_makes_one_profile_and_none_makes_no_file() {
        let only_2025 = BTreeMap::from([("DeployLimitMGUK2025".to_owned(), serde_json::json!(6000000))]);
        let v: serde_json::Value =
            serde_json::from_str(&deploy_profiles("mod.ring", "ring", &only_2025).unwrap().unwrap()).unwrap();
        let profiles = v["car.profile"].as_object().unwrap();
        assert_eq!(profiles.keys().collect::<Vec<_>>(), ["track_ers_ring_f1"]);
        let none = BTreeMap::from([("HarvestLimitMGUK2025".to_owned(), serde_json::json!(4000000))]);
        assert_eq!(deploy_profiles("mod.ring", "ring", &none).unwrap(), None);
        assert_eq!(
            deploy_profiles("mod.ring", "ring", &BTreeMap::new()).unwrap(),
            None
        );
    }

    #[test]
    fn a_deploy_key_may_name_setup_modes_so_a_season_gets_its_own_limit() {
        let values = BTreeMap::from([
            (
                "DeployLimitMGUK".to_owned(),
                serde_json::json!({ "f1_26": 64000000, "swofty_f1": 12000000 }),
            ),
            ("DeployLimitMGUK2025".to_owned(), serde_json::json!(12000000)),
        ]);
        let limits = deploy_limits("ring", &values).unwrap();
        assert_eq!(
            limits.into_iter().collect::<Vec<_>>(),
            [
                ("f1".to_owned(), 12e6),
                ("f1_26".to_owned(), 64e6),
                ("swofty_f1".to_owned(), 12e6)
            ]
        );
        let v: serde_json::Value =
            serde_json::from_str(&deploy_profiles("mod.ring", "ring", &values).unwrap().unwrap()).unwrap();
        assert_eq!(
            v["car.profile"]["track_ers_ring_swofty_f1"],
            serde_json::json!({
                "within": [ { "track": ["game/ring", "mod.ring/ring"] }, { "setup_mode": "swofty_f1" } ],
                "ers.deploy_limit": 12000000.0
            })
        );
    }

    #[test]
    fn a_setup_mode_named_twice_or_badly_fails_the_build() {
        let twice = BTreeMap::from([
            ("DeployLimitMGUK".to_owned(), serde_json::json!({ "f1": 9e6 })),
            ("DeployLimitMGUK2025".to_owned(), serde_json::json!(8e6)),
        ]);
        let err = deploy_limits("ring", &twice).unwrap_err().to_string();
        assert!(err.contains("setup mode f1 twice"), "{err}");
        let bad = BTreeMap::from([("DeployLimitMGUK".to_owned(), serde_json::json!({ "F1 26": 9e6 }))]);
        let err = deploy_limits("ring", &bad).unwrap_err().to_string();
        assert!(err.contains("names the setup mode \"F1 26\""), "{err}");
        let no_energy = BTreeMap::from([(
            "DeployLimitMGUK".to_owned(),
            serde_json::json!({ "classic": "x" }),
        )]);
        let err = deploy_limits("ring", &no_energy).unwrap_err().to_string();
        assert!(err.contains("ers DeployLimitMGUK.classic is"), "{err}");
    }

    #[test]
    fn a_deploy_limit_that_is_no_energy_fails_the_build_and_names_the_key() {
        for bad in [
            serde_json::json!("26 MJ"),
            serde_json::json!(0),
            serde_json::json!(-1),
            serde_json::json!(2e8),
            serde_json::json!(null),
        ] {
            let values = BTreeMap::from([("DeployLimitMGUK".to_owned(), bad)]);
            let err = deploy_profiles("mod.ring", "ring", &values)
                .unwrap_err()
                .to_string();
            assert!(err.contains("track ring: ers DeployLimitMGUK is"), "{err}");
        }
    }

    fn vtf_archive(path: &Path, vtfs: &[(&str, Element)]) {
        use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, MAGIC, STORED};
        let mut header = [0u8; HEADER_LEN];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&3u32.to_le_bytes());
        let resources = vtfs
            .iter()
            .map(|(name, root)| {
                let data = Document {
                    root: root.clone(),
                    tail: Vec::new(),
                }
                .to_bytes();
                Resource {
                    name: (*name).into(),
                    kind: swofty_formats::erp::kind("VTF").unwrap(),
                    unk: vec![0; 4],
                    fragments: vec![Fragment::new(*b"temp", data.len() as u64, 0x10, STORED, data)],
                    hash: [0; 16],
                }
            })
            .collect();
        let bytes = Erp {
            header,
            version: 3,
            resources,
        }
        .to_bytes()
        .unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn settings(track: &str) -> Element {
        el(
            "VTF",
            &[],
            vec![el(
                "EnergyRecoverySystem",
                &[("numTrackSettingsTypes", "1")],
                vec![el(
                    "TrackSettings",
                    &[("name", "0")],
                    vec![leaf("Track", track), leaf("HarvestLimitMGUK", "7400000")],
                )],
            )],
        )
    }

    #[test]
    fn a_handling_file_no_track_setting_can_change_is_left_unread() {
        let dir = std::env::temp_dir().join(format!("swofty-ers-unread-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let values = BTreeMap::from([("HarvestLimitMGUK".to_owned(), serde_json::json!(9000000))]);
        let maps = [ErsMap {
            code: "bahrain24",
            base: "bahrain",
            values: &values,
        }];
        let packer = Packer::default();
        let chassis = el("VTF", &[], vec![el("Chassis", &[], vec![leaf("Mass", "798")])]);
        let src = dir.join("none.erp");
        vtf_archive(
            &src,
            &[
                ("eaid://p/teams/a/handling/a.vtf", chassis.clone()),
                ("eaid://p/teams/b/handling/b.vtf", settings("monza")),
            ],
        );
        PARSED.with(|n| n.set(0));
        let out = dir.join("none-out.erp");
        assert_eq!(edit_archive(&src, &maps, &out, &packer).unwrap(), 0);
        assert!(!out.exists());
        assert_eq!(
            PARSED.with(|n| n.get()),
            0,
            "a handling file without the track's or its base's settings is parsed"
        );

        let src = dir.join("some.erp");
        vtf_archive(
            &src,
            &[
                ("eaid://p/teams/a/handling/a.vtf", chassis),
                ("eaid://p/teams/b/handling/b.vtf", settings("bahrain")),
            ],
        );
        PARSED.with(|n| n.set(0));
        let out = dir.join("some-out.erp");
        assert_eq!(edit_archive(&src, &maps, &out, &packer).unwrap(), 1);
        assert_eq!(PARSED.with(|n| n.get()), 1);
        let file = ErpFile::open(&out).unwrap();
        let doc = Document::parse(
            &file.load(&file.erp.resources[1]).unwrap().fragments[0]
                .data()
                .unwrap(),
        )
        .unwrap();
        let mut root = settings("bahrain");
        assert!(add_track(&mut root, &maps[0]).unwrap());
        assert_eq!(doc.root, root);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn settings_equal_to_the_handling_files_own_change_nothing() {
        let values = BTreeMap::from([("HarvestLimitMGUK".to_owned(), serde_json::json!(7400000))]);
        let maps = [ErsMap {
            code: "bahrain",
            base: "bahrain",
            values: &values,
        }];
        let data = Document {
            root: settings("bahrain"),
            tail: Vec::new(),
        }
        .to_bytes();
        let res = Resource {
            name: "eaid://p/teams/b/handling/b.vtf".into(),
            kind: swofty_formats::erp::kind("VTF").unwrap(),
            unk: vec![0; 4],
            fragments: vec![swofty_formats::erp::Fragment::new(
                *b"temp",
                data.len() as u64,
                0x10,
                swofty_formats::erp::STORED,
                data,
            )],
            hash: [0; 16],
        };
        assert!(edit_vtf(&res, &maps, &Packer::default()).unwrap().is_none());
    }

    #[test]
    fn number_formatting_matches_the_handling_files() {
        assert_eq!(format_value(&serde_json::json!(9000000)).unwrap(), "9000000");
        assert_eq!(format_value(&serde_json::json!(0.953)).unwrap(), "0.953");
        assert_eq!(format_value(&serde_json::json!(9000000.0)).unwrap(), "9000000");
    }
}
