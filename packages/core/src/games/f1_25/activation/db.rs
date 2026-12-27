use std::collections::BTreeMap;

use serde::Deserialize;
use swofty_formats::gvdb::Gvdb;

use super::dbx::{Db, at, field, key, row, sub_count, sub_table};
use crate::content::track_package::{Override, TrackPackage};
use crate::ops::first_segment;
use crate::tracks::TrackVideo;
use crate::{Error, Result};

pub const REGISTRY_JSON: &str = include_str!("track_tables.json");

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Schema {
    #[serde(default)]
    pub fields: Vec<String>,
    #[serde(default)]
    pub tables: BTreeMap<String, Schema>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct TableSpec {
    pub id: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub count: Option<String>,
    #[serde(default = "default_labels")]
    pub labels: Vec<String>,
    #[serde(default)]
    pub unique: Vec<String>,
    #[serde(default)]
    pub schema: Schema,
}

fn default_labels() -> Vec<String> {
    vec!["_metadata_".into()]
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ListSpec {
    pub table: TableSpec,
    pub sub_table: String,
    pub field: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Registry {
    pub track: TableSpec,
    pub datasets: TableSpec,
    pub track_data: TableSpec,
    #[serde(default)]
    pub per_track: Vec<TableSpec>,
    #[serde(default)]
    pub sorted_orders: Vec<TableSpec>,
    #[serde(default)]
    pub track_lists: Vec<ListSpec>,
    #[serde(default)]
    pub track_resources: Option<TableSpec>,
}

impl Registry {
    pub fn builtin() -> Self {
        serde_json::from_str(REGISTRY_JSON).expect("track_tables.json is valid")
    }
}

fn hex(s: &str) -> Result<u64> {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).map_err(|_| Error::Resolve(format!("bad hash {s}")))
}

impl TableSpec {
    pub fn base(&self) -> Result<u64> {
        match (&self.path, &self.base) {
            (_, Some(b)) => hex(b),
            (Some(p), None) => Ok(key(&format!("{p}_"))),
            _ => Err(Error::Resolve(format!("{}: needs path or base", self.id))),
        }
    }

    pub fn count_key(&self) -> Result<Option<u64>> {
        match (&self.path, &self.count) {
            (_, Some(c)) => hex(c).map(Some),
            (Some(p), None) => Ok(p
                .rsplit_once('.')
                .map(|(container, row)| key(&format!("{container}._{row}_instancecount_")))),
            _ => Ok(None),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Table {
    pub base: u64,
    pub count: Option<u64>,
}

impl Table {
    pub fn of(spec: &TableSpec) -> Result<Self> {
        Ok(Self {
            base: spec.base()?,
            count: spec.count_key()?,
        })
    }

    fn nested(parent_row: u64, name: &str) -> Self {
        Self {
            base: sub_table(parent_row, name),
            count: Some(sub_count(parent_row, name)),
        }
    }

    fn len(&self, db: &Db) -> usize {
        match self.count {
            Some(c) => db.count(c).unwrap_or(0),
            None => (0..)
                .take_while(|&i| db.has(field(row(self.base, i), "_metadata_")))
                .count(),
        }
    }

    fn row_of(&self, db: &Db, label: &str, label_field: &str) -> Option<u64> {
        (0..self.len(db))
            .map(|i| row(self.base, i))
            .find(|&r| db.text(field(r, label_field)).as_deref() == Some(label))
    }

    fn push(&self, db: &mut Db) -> Result<u64> {
        let n = self.len(db);
        let count = self
            .count
            .filter(|&c| db.has(c))
            .ok_or_else(|| Error::Resolve(format!("{:016x}: table has no row count", self.base)))?;
        db.set_text(count, &(n + 1).to_string(), "row count")?;
        Ok(row(self.base, n))
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
}

impl Report {
    fn note(&mut self, s: String) {
        self.lines.push(s);
    }
}

pub fn clone_row(db: &mut Db, schema: &Schema, src: u64, dst: u64) -> usize {
    let mut n = 0;
    for f in &schema.fields {
        if db.copy(field(src, f), field(dst, f)) {
            n += 1;
        }
    }
    for (name, sub) in &schema.tables {
        let (from, to) = (sub_count(src, name), sub_count(dst, name));
        let Some(count) = db.count(from) else { continue };
        db.copy(from, to);
        n += 1;
        for i in 0..count {
            n += clone_row(
                db,
                sub,
                row(sub_table(src, name), i),
                row(sub_table(dst, name), i),
            );
        }
    }
    n
}

fn relabel(db: &mut Db, row_key: u64, labels: &[String], code: &str) -> Result<()> {
    for l in labels {
        let k = field(row_key, l);
        if db.has(k) {
            db.set_text(k, code, l)?;
        }
    }
    Ok(())
}

fn fresh_unique(db: &mut Db, table: Table, dst: u64, unique: &[String]) -> Result<()> {
    for u in unique {
        let max = (0..table.len(db))
            .map(|i| row(table.base, i))
            .filter(|&r| r != dst)
            .filter_map(|r| db.int(field(r, u)))
            .max()
            .unwrap_or(-1);
        let k = field(dst, u);
        if db.has(k) {
            db.set_text(k, &(max + 1).to_string(), u)?;
        }
    }
    Ok(())
}

fn with_paths(schema: &Schema, paths: &[&str]) -> Schema {
    let mut s = schema.clone();
    for p in paths {
        if !s.fields.iter().any(|f| f == p) && !p.contains(['*', '[']) {
            s.fields.push((*p).to_owned());
        }
    }
    s
}

fn copy_paths(db: &mut Db, src: u64, dst: u64, paths: &[&str]) {
    for p in paths {
        if !p.contains(['*', '[']) {
            db.copy(field(src, p), field(dst, p));
        }
    }
}

fn add_row_from(db: &mut Db, spec: &TableSpec, table: Table, src: u64, code: &str) -> Result<u64> {
    let dst = table.push(db)?;
    clone_row(db, &spec.schema, src, dst);
    relabel(db, dst, &spec.labels, code)?;
    fresh_unique(db, table, dst, &spec.unique)?;
    Ok(dst)
}

fn pick(db: &Db, row_key: u64, name: &str, by: &str, want: &str) -> Result<Option<u64>> {
    let table = Table::nested(row_key, name);
    let hits: Vec<u64> = (0..table.len(db))
        .map(|i| row(table.base, i))
        .filter(|&r| db.has(field(r, "_metadata_")) && db.text(field(r, by)).as_deref() == Some(want))
        .collect();
    match hits.as_slice() {
        [] => Ok(None),
        [r] => Ok(Some(*r)),
        _ => Err(Error::Resolve(format!(
            "{name}[{by}={want}]: {} rows match",
            hits.len()
        ))),
    }
}

fn expand(db: &Db, row_key: u64, path: &str) -> Result<Vec<u64>> {
    let (seg, tail) = first_segment(path)?;
    if let Some((by, want)) = seg.select {
        let tail = tail.ok_or_else(|| Error::Resolve(format!("{path}: names a row, not a field")))?;
        return match pick(db, row_key, seg.name, by, want)? {
            Some(r) => expand(db, r, tail),
            None => Ok(Vec::new()),
        };
    }
    let Some(tail) = tail else {
        let k = field(row_key, path);
        return Ok(if db.has(k) { vec![k] } else { Vec::new() });
    };
    let head = seg.name;
    if let Some((name, idx)) = head.rsplit_once('_')
        && (idx == "*" || idx.parse::<usize>().is_ok())
        && let Some(n) = db.count(sub_count(row_key, name))
    {
        let rows: Vec<usize> = match idx.parse::<usize>() {
            Ok(i) if i < n => vec![i],
            Ok(_) => Vec::new(),
            Err(_) => (0..n).collect(),
        };
        let mut keys = Vec::new();
        for i in rows {
            keys.extend(expand(db, row(sub_table(row_key, name), i), tail)?);
        }
        return Ok(keys);
    }
    if tail.contains('[') {
        return expand(db, at(row_key, &format!(".{head}")), tail);
    }
    let k = field(row_key, path);
    Ok(if db.has(k) { vec![k] } else { Vec::new() })
}

pub const WEEKEND_TABLE: &str = "TrackAuthenticWeekendData";

pub fn weekend_format(db: &Db, data_row: u64) -> Option<String> {
    db.text(field(
        row(sub_table(data_row, WEEKEND_TABLE), 0),
        "weekend_format",
    ))
}

fn set_weekend_format(db: &mut Db, data_row: u64, format: &str) -> Result<bool> {
    let n = db.count(sub_count(data_row, WEEKEND_TABLE)).unwrap_or(0);
    let mut set = false;
    for i in 0..n {
        let k = field(row(sub_table(data_row, WEEKEND_TABLE), i), "weekend_format");
        if db.has(k) {
            db.set_text(k, format, "weekend_format")?;
            set = true;
        }
    }
    Ok(set)
}

pub struct Dataset {
    pub label: String,
    pub table: Table,
}

pub fn datasets(db: &Db, reg: &Registry) -> Result<Vec<Dataset>> {
    let t = Table::of(&reg.datasets)?;
    let n = t.len(db);
    if n == 0 {
        return Err(Error::Resolve("the dataset table is missing or empty".into()));
    }
    let name = reg
        .track_data
        .path
        .as_deref()
        .ok_or_else(|| Error::Resolve("track_data needs a row name in path".into()))?;
    Ok((0..n)
        .map(|i| {
            let r = row(t.base, i);
            Dataset {
                label: db.text(field(r, "_metadata_")).unwrap_or_default(),
                table: Table::nested(r, name),
            }
        })
        .collect())
}

pub const RESOURCE_GROUP_FIELDS: &[&str] = &[
    "worldAssetGroup",
    "aoBakeAssetGroup",
    "radianceBakeAssetGroup",
    "lightListAssetGroup",
    "ddgiAssetGroup",
    "trackMapAssetGroup",
];

pub enum TrackHost<'a> {
    Slot {
        asset_group: &'a str,
        asset_root: &'a str,
        key: &'a str,
    },
    Natural,
}

fn natural_group(code: &str, field: &str) -> String {
    let rel = match field {
        "worldAssetGroup" => format!("wep/{code}_common"),
        "aoBakeAssetGroup" => format!("bake/{code}_ao.bake"),
        "radianceBakeAssetGroup" => format!("bake/{code}_radiance.bake"),
        "lightListAssetGroup" => format!("bake/{code}_light_list.bake"),
        "ddgiAssetGroup" => "probes/config.ddgi".into(),
        _ => code.into(),
    };
    format!("asset_groups/environment_package/tracks/{code}/{rel}.assetgroup")
}

fn route_resource(
    db: &mut Db,
    reg: &Registry,
    track_row: u64,
    code: &str,
    host: &TrackHost,
    report: &mut Report,
) -> Result<()> {
    let spec = reg
        .track_resources
        .as_ref()
        .ok_or_else(|| Error::Resolve("the registry has no track resource table".into()))?;
    let t = Table::of(spec)?;
    let current = db
        .text(field(track_row, "track_resource"))
        .ok_or_else(|| Error::Resolve(format!("{code}: track row has no track_resource")))?;
    let label = format!("swofty_{code}");
    let src = t
        .row_of(db, &current, "_metadata_")
        .or_else(|| t.row_of(db, "2019", "_metadata_"))
        .ok_or_else(|| Error::Resolve(format!("track resource {current} not found")))?;
    let dst = match t.row_of(db, &label, "_metadata_") {
        Some(r) => r,
        None => t.push(db)?,
    };
    if dst != src {
        clone_row(db, &spec.schema, src, dst);
    }
    db.set_text(field(dst, "_metadata_"), &label, "_metadata_")?;
    let (root, key, from) = match host {
        TrackHost::Slot {
            asset_group,
            asset_root,
            key,
        } => {
            for f in RESOURCE_GROUP_FIELDS {
                let k = field(dst, f);
                if db.text(k).is_some_and(|v| !v.is_empty()) {
                    db.set_text(k, asset_group, f)?;
                }
            }
            (asset_root.to_string(), key.to_string(), asset_group.to_string())
        }
        TrackHost::Natural => {
            for f in RESOURCE_GROUP_FIELDS {
                db.set_text(field(dst, f), &natural_group(code, f), f)?;
            }
            (
                format!("asset_groups/environment_package/tracks/{code}/probes/"),
                "key_2019.assetgroup".to_string(),
                natural_group(code, ""),
            )
        }
    };
    db.set_text(field(dst, "iblAssetGroupsRoot"), &root, "iblAssetGroupsRoot")?;
    db.set_text(field(dst, "iblKey"), &key, "iblKey")?;
    db.set_text(field(track_row, "track_resource"), &label, "track_resource")?;
    report.note(format!(
        "track resource {label} (from {current}) loads {code} from {from}"
    ));
    Ok(())
}

fn point_textures(
    db: &mut Db,
    keys: Vec<u64>,
    code: &str,
    lists: &std::collections::BTreeSet<String>,
) -> Result<usize> {
    let mut n = 0;
    for k in keys {
        let Some(v) = db.text(k) else { continue };
        let Some((list, _)) = v.strip_prefix("overrides.").and_then(|r| r.rsplit_once('.')) else {
            continue;
        };
        if lists.contains(list) {
            let to = format!("overrides.{list}.{code}");
            if to != v {
                db.set_text(k, &to, "TrackTextures")?;
                n += 1;
            }
        }
    }
    Ok(n)
}

/// Picks the stat id of a track row the build adds: the table's highest plus one, and whether a row holds an id; gives
/// the id and what to log.
pub type StatIds<'a> =
    &'a mut dyn FnMut(i64, &dyn Fn(i64) -> bool) -> std::result::Result<(i64, String), String>;

pub fn activate(
    gvdb: &mut Gvdb,
    pkg: &TrackPackage,
    reg: &Registry,
    route: Option<&TrackHost>,
    ui_lists: &std::collections::BTreeSet<String>,
) -> Result<Report> {
    activate_with(gvdb, pkg, reg, route, ui_lists, None)
}

pub fn activate_with(
    gvdb: &mut Gvdb,
    pkg: &TrackPackage,
    reg: &Registry,
    route: Option<&TrackHost>,
    ui_lists: &std::collections::BTreeSet<String>,
    ids: Option<StatIds>,
) -> Result<Report> {
    activate_with_video(gvdb, pkg, reg, route, ui_lists, ids, None)
}

/// What [`settle_track_rows`] found and changed.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct TrackRows {
    /// The stat id of each track row the database has, by track code.
    pub ids: BTreeMap<String, i64>,
    pub lines: Vec<String>,
}

/// The track rows the game's database has before the build adds any. One a track of the build uses, such as a row an
/// install by hand left there, takes its id in `lent`, by track code, the room host's for this session. No two rows
/// end up with one id: a row whose id in `lent` another row has keeps its own, which can cost the next row the id it
/// was to take, so this goes on until every row has one. The build goes on either way, and the fingerprint names the
/// id a row really has.
///
/// With `free`, which says whether an id is no other track's, an added track's row that has the id `lent` gives
/// another track moves to a free one first, so that track gets the host's. The database the build reads isn't
/// written, so the row has its own id again in the next build without `lent`.
pub(crate) fn settle_track_rows(
    gvdb: &mut Gvdb,
    reg: &Registry,
    lent: &BTreeMap<String, i64>,
    free: Option<&dyn Fn(i64) -> bool>,
) -> Result<TrackRows> {
    struct Row {
        at: u64,
        code: String,
        old: i64,
        id: i64,
    }
    let mut out = TrackRows::default();
    let tracks = Table::of(&reg.track)?;
    let (Some(label), Some(unique)) = (reg.track.labels.first(), reg.track.unique.first()) else {
        return Ok(out);
    };
    let mut db = Db::new(gvdb);
    let mut rows: Vec<Row> = Vec::new();
    for at in (0..tracks.len(&db)).map(|i| row(tracks.base, i)) {
        let (Some(code), Some(old)) = (db.text(field(at, label)), db.int(field(at, unique))) else {
            continue;
        };
        // The build uses the first row of a track.
        let first = !rows.iter().any(|r| r.code == code);
        let id = lent.get(&code).copied().filter(|_| first).unwrap_or(old);
        rows.push(Row { at, code, old, id });
    }
    let mut aside: BTreeMap<usize, String> = BTreeMap::new();
    for n in (0..rows.len()).filter(|_| free.is_some()) {
        let r = &rows[n];
        let host = lent.iter().find(|(code, id)| **id == r.id && **code != r.code);
        let Some((host, _)) = host.filter(|_| r.id == r.old && crate::row_ids::is_added_track_id(r.old))
        else {
            continue;
        };
        let taken =
            |id: i64| lent.values().any(|l| *l == id) || rows.iter().any(|r| r.old == id || r.id == id);
        let to =
            crate::row_ids::aside_track_ids().find(|&id| !taken(id) && free.is_some_and(|free| free(id)));
        if let Some(id) = to {
            rows[n].id = id;
            aside.insert(n, host.clone());
        }
    }
    let holder = |rows: &[Row], n: usize| {
        let other = |(o, r): &(usize, &Row)| *o != n && r.id == rows[n].id;
        rows.iter().enumerate().find(other).map(|(_, r)| r.code.clone())
    };
    loop {
        let clash = (0..rows.len())
            .filter(|&n| rows[n].id != rows[n].old)
            .find_map(|n| Some((n, holder(&rows, n)?)));
        let Some((n, other)) = clash else { break };
        let r = &mut rows[n];
        out.lines.push(format!(
            "{}: the room host's stat id {} is the one the track {other} has in your game, so it keeps {}",
            r.code, r.id, r.old
        ));
        r.id = r.old;
    }
    for (n, r) in rows.iter().enumerate() {
        if r.id != r.old {
            db.set_text(field(r.at, unique), &r.id.to_string(), unique)?;
            out.lines.push(match aside.get(&n) {
                Some(host) => format!(
                    "{}: stat id {} for this session only; the room host's {host} has {}, which its row in the game has",
                    r.code, r.id, r.old
                ),
                None => format!(
                    "{}: stat id {} is the room host's, for this session only; its row in the game has {}",
                    r.code, r.id, r.old
                ),
            });
        }
        if holder(&rows, n).is_none() {
            out.ids.entry(r.code.clone()).or_insert(r.id);
        }
    }
    Ok(out)
}

pub(crate) fn activate_with_video(
    gvdb: &mut Gvdb,
    pkg: &TrackPackage,
    reg: &Registry,
    route: Option<&TrackHost>,
    ui_lists: &std::collections::BTreeSet<String>,
    ids: Option<StatIds>,
    video: Option<&TrackVideo>,
) -> Result<Report> {
    let mut db = Db::new(gvdb);
    let mut report = Report::default();
    let code = pkg.track_code.as_str();
    let from = pkg.base_track()?;
    let slot = pkg.activation.copy_slot.as_deref().unwrap_or(from);
    let tracks = Table::of(&reg.track)?;
    let label = |s: &TableSpec| s.labels.first().cloned().unwrap_or_else(|| "_metadata_".into());
    let src_track = tracks
        .row_of(&db, from, &label(&reg.track))
        .ok_or_else(|| Error::Map(format!("{from} is not a track in this game")))?;
    let track_row = match tracks.row_of(&db, code, &label(&reg.track)) {
        Some(r) => {
            report.note(format!("{code}: uses its existing track slot"));
            r
        }
        None => {
            let slot_row = tracks
                .row_of(&db, slot, &label(&reg.track))
                .ok_or_else(|| Error::Map(format!("copy_slot {slot} is not a track in this game")))?;
            let paths: Vec<&str> = pkg
                .activation
                .track_overrides
                .iter()
                .map(|o| o.path.as_str())
                .collect();
            let spec = TableSpec {
                schema: with_paths(&reg.track.schema, &paths),
                ..reg.track.clone()
            };
            let r = add_row_from(&mut db, &spec, tracks, slot_row, code)?;
            report.note(format!("{code}: new track row cloned from {slot}"));
            if let (Some(ids), Some(u)) = (ids, spec.unique.first()) {
                let rows: Vec<u64> = (0..tracks.len(&db))
                    .map(|i| row(tracks.base, i))
                    .filter(|&o| o != r)
                    .collect();
                let taken: std::collections::BTreeSet<i64> =
                    rows.iter().filter_map(|&o| db.int(field(o, u))).collect();
                let top = taken.iter().max().map_or(0, |m| m + 1);
                let (id, why) = ids(top, &|id| taken.contains(&id)).map_err(Error::Resolve)?;
                db.set_text(field(r, u), &id.to_string(), u)?;
                report.note(format!("{code}: {why}"));
            }
            r
        }
    };
    let _ = src_track;
    if let Some(route) = route {
        route_resource(&mut db, reg, track_row, code, route, &mut report)?;
    }
    per_track_rows(&mut db, reg, pkg, slot, &mut report)?;
    let sets = datasets(&db, reg)?;
    let overrides = pkg.data_overrides();
    let mut in_sets = Vec::new();
    let mut sprint_sets = Vec::new();
    for ds in &sets {
        let Some(src) = ds.table.row_of(&db, from, "track") else {
            continue;
        };
        let held = ds.table.row_of(&db, code, "track");
        let own = held.and_then(|r| weekend_format(&db, r));
        let dst = match held {
            Some(r) => r,
            None => ds.table.push(&mut db)?,
        };
        clone_row(&mut db, &reg.track_data.schema, src, dst);
        let paths: Vec<&str> = overrides.iter().map(|o| o.path.as_str()).collect();
        copy_paths(&mut db, src, dst, &paths);
        relabel(&mut db, dst, &reg.track_data.labels, code)?;
        if dst != src {
            let sprint = pkg.activation.sprint.contains(&ds.label);
            let format = match sprint {
                true => "sprint".to_owned(),
                false => own.unwrap_or_else(|| "default".to_owned()),
            };
            if set_weekend_format(&mut db, dst, &format)? && sprint {
                sprint_sets.push(ds.label.clone());
            }
        }
        in_sets.push(ds.label.clone());
    }
    report.note(format!(
        "track data: {code} cloned from {from} in {} dataset(s): {}",
        in_sets.len(),
        in_sets.join(", ")
    ));
    if !sprint_sets.is_empty() {
        report.note(format!(
            "weekend format: {code} runs sprint weekends in {}",
            sprint_sets.join(", ")
        ));
    }
    for set in pkg.activation.sprint.iter().filter(|s| !sprint_sets.contains(s)) {
        report.warnings.push(format!(
            "sprint {set}: {code} has no weekend format in that data set, so it takes its parent data set's"
        ));
    }
    for spec in &reg.sorted_orders {
        let t = Table::of(spec)?;
        let l = label(spec);
        if t.row_of(&db, code, &l).is_some() {
            continue;
        }
        if let Some(src) = t.row_of(&db, from, &l) {
            add_row_from(&mut db, spec, t, src, code)?;
            report.note(format!("{}: appended {code}", spec.id));
        }
    }
    for list in &reg.track_lists {
        let t = Table::of(&list.table)?;
        for i in 0..t.len(&db) {
            let set = row(t.base, i);
            let inner = Table::nested(set, &list.sub_table);
            for j in 0..inner.len(&db) {
                let k = field(row(inner.base, j), &list.field);
                let Some(v) = db.text(k) else { continue };
                let items: Vec<&str> = v.split(',').filter(|s| !s.is_empty()).collect();
                if items.contains(&from) && !items.contains(&code) {
                    let mut items = items.clone();
                    items.push(code);
                    let joined = items.join(",");
                    db.set_text(k, &joined, &list.table.id)?;
                    let set_name = db.text(field(set, "_metadata_")).unwrap_or_default();
                    report.note(format!("{} {set_name}: added {code}", list.sub_table));
                }
            }
        }
    }
    if !ui_lists.is_empty() {
        let mut keys = Vec::new();
        for ds in &sets {
            if let Some(r) = ds.table.row_of(&db, code, "track") {
                for f in reg
                    .track_data
                    .schema
                    .tables
                    .get("TrackTextures")
                    .map_or(&[][..], |s| &s.fields[..])
                {
                    keys.extend(expand(&db, r, &format!("TrackTextures_*.{f}"))?);
                }
            }
        }
        keys.extend(expand(&db, track_row, "TrackTextures_*.TrackTexture_*.value")?);
        let n = point_textures(&mut db, keys, code, ui_lists)?;
        report.note(format!("{code}: {n} texture path(s) point at its own pictures"));
    }
    apply_overrides(&mut db, &sets, code, &overrides, &mut report)?;
    apply_table_overrides(&mut db, reg, pkg, &mut report)?;
    for o in &pkg.activation.track_overrides {
        let keys = expand(&db, track_row, &o.path)
            .map_err(|e| Error::Map(format!("track override {}: {e}", o.path)))?;
        if keys.is_empty() {
            report
                .warnings
                .push(format!("track override {}: no such field", o.path));
        }
        for k in keys {
            db.set_text(k, &o.value, &o.path)?;
        }
    }
    if let Some(video) = video {
        point_intro(&mut db, track_row, &sets, pkg, video, &mut report)?;
    }
    if let Some(warning) = settle_nationality(&mut db, track_row)? {
        report.warnings.push(warning);
    }
    report.note(format!(
        "database: {} record(s) added, {} changed",
        db.added, db.changed
    ));
    Ok(report)
}

// Only the slots the build actually placed can change a track.add package's rows.
// As on a registry track, F1 owns TrackVideo and F2 labels a round by its location.
fn point_intro(
    db: &mut Db,
    track: u64,
    sets: &[Dataset],
    pkg: &TrackPackage,
    video: &TrackVideo,
    report: &mut Report,
) -> Result<()> {
    if let Some(path) = &video.value {
        let keys = expand(db, track, "TrackVideo_*.value")?;
        if keys.is_empty() {
            report
                .warnings
                .push(format!("video {path}: no TrackVideo row to update"));
        }
        for key in keys {
            db.set_text(key, path, "TrackVideo")?;
        }
    }
    if video.f2_intro()
        && let Some(field) = ["city_name", "title"]
            .into_iter()
            .find(|f| pkg.names.contains_key(*f))
    {
        let venue = pkg.name_key(field);
        for ds in sets
            .iter()
            .filter(|d| d.label == "f2" || d.label.starts_with("f2_"))
        {
            let Some(row) = ds.table.row_of(db, &pkg.track_code, "track") else {
                continue;
            };
            for name in [
                "gp_long_name",
                "gp_long_name_multiline",
                "gp_long_name_multiline_previous",
                "gp_short_name",
            ] {
                for key in expand(db, row, &format!("TrackNameData_0.{name}"))? {
                    db.set_text(key, &venue, name)?;
                }
            }
        }
    }
    Ok(())
}

/// Per-track tables the game reads for every track it loads without checking that the track has a row
/// (`canned_events.Per-race DNFs`): `skip_tables` can't leave a track out of them.
pub const REQUIRED_TABLES: &[&str] = &["canned_dnfs"];

fn label_of(spec: &TableSpec) -> String {
    spec.labels
        .first()
        .cloned()
        .unwrap_or_else(|| "_metadata_".into())
}

/// Gives the code a row in every per-track table that lacks one, cloned from the slot track's row or the base
/// track's, except in the tables the manifest's `skip_tables` names.
fn per_track_rows(
    db: &mut Db,
    reg: &Registry,
    pkg: &TrackPackage,
    slot: &str,
    report: &mut Report,
) -> Result<()> {
    let code = pkg.track_code.as_str();
    let from = pkg.base_track()?;
    let act = &pkg.activation;
    let named: std::collections::BTreeSet<&str> = act
        .skip_tables
        .iter()
        .chain(act.table_overrides.iter().map(|o| &o.table))
        .map(String::as_str)
        .collect();
    for id in named
        .into_iter()
        .filter(|id| !reg.per_track.iter().any(|s| s.id == *id))
    {
        report.warnings.push(format!(
            "{id} is not a per-track table the build clones, so the manifest's mention of it does nothing"
        ));
    }
    for spec in &reg.per_track {
        let t = Table::of(spec)?;
        if t.len(db) == 0 {
            report
                .warnings
                .push(format!("{}: table not found in this database", spec.id));
            continue;
        }
        let l = label_of(spec);
        if t.row_of(db, code, &l).is_some() {
            continue;
        }
        let skip = act.skip_tables.contains(&spec.id);
        let required = REQUIRED_TABLES.contains(&spec.id.as_str());
        if skip && !required {
            report.note(format!(
                "{}: {code} gets no row, its manifest skips this table",
                spec.id
            ));
            continue;
        }
        let Some((src, src_name)) = t
            .row_of(db, slot, &l)
            .map(|r| (r, slot))
            .or_else(|| t.row_of(db, from, &l).map(|r| (r, from)))
        else {
            continue;
        };
        add_row_from(db, spec, t, src, code)?;
        report.note(format!("{}: added {code}", spec.id));
        if skip {
            report.warnings.push(format!(
                "{}: {code} still gets a row cloned from {src_name}; the game reads this table for every track \
                 without checking, so skip_tables can't leave it out",
                spec.id
            ));
        }
    }
    Ok(())
}

/// Sets the manifest's `table_overrides` on the code's own row in each named per-track table.
fn apply_table_overrides(db: &mut Db, reg: &Registry, pkg: &TrackPackage, report: &mut Report) -> Result<()> {
    let code = pkg.track_code.as_str();
    for o in &pkg.activation.table_overrides {
        let Some(spec) = reg.per_track.iter().find(|s| s.id == o.table) else {
            continue;
        };
        let t = Table::of(spec)?;
        let Some(r) = t.row_of(db, code, &label_of(spec)) else {
            report.warnings.push(format!(
                "table override {} {}: {code} has no row in that table",
                o.table, o.path
            ));
            continue;
        };
        let keys = expand(db, r, &o.path)
            .map_err(|e| Error::Map(format!("table override {} {}: {e}", o.table, o.path)))?;
        if keys.is_empty() {
            report.warnings.push(format!(
                "table override {} {}: no such field on {code}'s row",
                o.table, o.path
            ));
        }
        for k in keys {
            db.set_text(k, &o.value, &o.path)?;
        }
    }
    Ok(())
}

const NATIONALITIES: &str = "entrants.nationality.nationality";
const DEFAULT_NATIONALITY: &str = "default";

/// The game reads a track row's nationality label as an entrants.nationality row while it loads the track
/// database at boot, with no check for a missing row: a label that names none (Manhattan Street Circuit's
/// `united_states`, where the game says `usa`) crashes it at F1_25.exe+0x249beeb on Steam 1.0.145. Such a label
/// becomes `default`, as a driver's or a team's does in the core, and the warning says so.
fn settle_nationality(db: &mut Db, track_row: u64) -> Result<Option<String>> {
    let k = field(track_row, "nationality");
    let Some(label) = db.text(k) else {
        return Ok(None);
    };
    let nations = Table {
        base: key(&format!("{NATIONALITIES}_")),
        count: Some(key("entrants.nationality._nationality_instancecount_")),
    };
    if nations.len(db) == 0 || nations.row_of(db, &label, "_metadata_").is_some() {
        return Ok(None);
    }
    db.set_text(k, DEFAULT_NATIONALITY, "nationality")?;
    Ok(Some(format!(
        "nationality {label} is not an entrants.nationality row, {DEFAULT_NATIONALITY} used"
    )))
}

fn dataset_matches(o: &Override, label: &str) -> bool {
    o.datasets.is_empty() || o.datasets.iter().any(|d| d == label)
}

fn apply_overrides(
    db: &mut Db,
    sets: &[Dataset],
    code: &str,
    overrides: &[Override],
    report: &mut Report,
) -> Result<()> {
    for o in overrides {
        let mut hit = 0;
        for ds in sets.iter().filter(|d| dataset_matches(o, &d.label)) {
            let Some(r) = ds.table.row_of(db, code, "track") else {
                continue;
            };
            let keys = expand(db, r, &o.path)
                .map_err(|e| Error::Map(format!("override {} in {}: {e}", o.path, ds.label)))?;
            for k in keys {
                db.set_text(k, &o.value, &o.path)?;
                hit += 1;
            }
        }
        if hit == 0 {
            report.warnings.push(format!(
                "override {} ({}): no matching field",
                o.path,
                if o.datasets.is_empty() {
                    "all datasets".to_owned()
                } else {
                    o.datasets.join(",")
                }
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use swofty_formats::gvdb::Record;

    #[test]
    fn a_manifest_opening_uses_the_location_only_in_f2_name_blocks() {
        use crate::tracks::{Placed, Slot};
        let gp = [
            "gp_long_name",
            "gp_long_name_multiline",
            "gp_long_name_multiline_previous",
            "gp_short_name",
        ];
        let mut rows = vec![
            Record::new("tracks._Track_instancecount_", 0, "1"),
            Record::new("tracks.Track_0._metadata_", 2, "base"),
            Record::new("tracks.Track_0.statId", 0, "5"),
            Record::new("track_data.game_setup._TrackDataSet_instancecount_", 0, "4"),
        ];
        let set = |i| format!("track_data.game_setup.TrackDataSet_{i}");
        for (i, label) in ["f1", "f2", "f2_2026", "f2_2025"].into_iter().enumerate() {
            let r = format!("{}.TrackData_0", set(i));
            rows.push(Record::new(&format!("{}._metadata_", set(i)), 2, label));
            rows.push(Record::new(
                &format!("{}._TrackData_instancecount_", set(i)),
                0,
                "1",
            ));
            rows.push(Record::new(&format!("{r}.track"), 2, "base"));
            rows.push(Record::new(&format!("{r}._metadata_"), 2, "base"));
            if label == "f2_2025" {
                continue; // Inherits f2. A broadcast must not create a partial name block.
            }
            rows.push(Record::new(&format!("{r}._TrackNameData_instancecount_"), 0, "1"));
            for f in gp.into_iter().chain(["title", "city_name"]) {
                rows.push(Record::new(&format!("{r}.TrackNameData_0.{f}"), 2, "lng_base"));
            }
        }
        let mut pkg: TrackPackage = serde_json::from_value(serde_json::json!({
            "track_code": "ring", "erp": "ring.erp", "activation": {"copy_from_track":"base"},
            "names": {"city_name":"Town", "title":"Test Ring", "gp_long_name":"Test Grand Prix"}
        }))
        .unwrap();
        for (slot, opening, venue) in [
            (Slot::Wall, false, None),
            (Slot::Intro, false, None),
            (Slot::IntroF2, false, Some("city_name")),
            (Slot::Wall, true, Some("title")),
        ] {
            if opening {
                pkg.names.remove("city_name");
            }
            let mut db = Gvdb::new(rows.clone());
            let video = TrackVideo {
                id: "mod.test/ring".into(),
                code: "ring".into(),
                value: None,
                broadcast_intro: opening,
                placed: vec![Placed {
                    slot,
                    source: "map.bk2".into(),
                    named_by: "video".into(),
                    game_path: "videos/map.bk2".into(),
                    seconds: Some(16),
                }],
            };
            activate_with_video(
                &mut db,
                &pkg,
                &Registry::builtin(),
                None,
                &Default::default(),
                None,
                Some(&video),
            )
            .unwrap();
            let name = |i, row, field: &str| {
                db.get_text(&format!("{}.TrackData_{row}.TrackNameData_0.{field}", set(i)))
            };
            assert_eq!(name(0, 1, "gp_long_name"), Some(pkg.name_key("gp_long_name")));
            for i in [1, 2] {
                assert_eq!(name(i, 0, "gp_long_name"), Some("lng_base".into()));
                assert_eq!(name(i, 1, "title"), Some(pkg.name_key("title")));
                for f in gp {
                    let expected = match venue {
                        Some(v) => pkg.name_key(v),
                        None if f == "gp_long_name" => pkg.name_key(f),
                        None => "lng_base".into(),
                    };
                    assert_eq!(name(i, 1, f), Some(expected), "{slot:?} {f}");
                    assert_eq!(name(3, 1, f), None);
                }
            }
        }
    }

    fn track_rows(rows: &[(&str, i64)]) -> Gvdb {
        let mut records = vec![Record::new(
            "tracks._Track_instancecount_",
            0,
            rows.len().to_string(),
        )];
        for (i, (code, id)) in rows.iter().enumerate() {
            records.push(Record::new(&format!("tracks.Track_{i}._metadata_"), 2, *code));
            records.push(Record::new(
                &format!("tracks.Track_{i}.statId"),
                0,
                id.to_string(),
            ));
        }
        Gvdb::new(records)
    }

    fn lent(ids: &[(&str, i64)]) -> BTreeMap<String, i64> {
        ids.iter().map(|(c, id)| ((*c).to_owned(), *id)).collect()
    }

    #[test]
    fn a_track_row_of_the_game_takes_the_hosts_id_only_while_no_other_row_has_it() {
        let reg = Registry::builtin();
        let rows = [("melbourne", 0), ("hockenheim", 43), ("sepang", 44)];
        let settle = |ids: &[(&str, i64)]| {
            let mut db = track_rows(&rows);
            let settled = settle_track_rows(&mut db, &reg, &lent(ids), None);
            let now = [0, 1, 2].map(|i| db.get_text(&format!("tracks.Track_{i}.statId")).unwrap());
            (settled, now)
        };
        let (own, now) = settle(&[]);
        let own = own.unwrap();
        assert_eq!((own.ids, own.lines.len()), (lent(&rows), 0));
        assert_eq!(now, ["0", "43", "44"]);

        let (moved, now) = settle(&[("hockenheim", 70), ("not_here", 0)]);
        let moved = moved.unwrap();
        assert_eq!((moved.ids["hockenheim"], moved.lines.len()), (70, 1));
        assert_eq!(now, ["0", "70", "44"]);

        let (swapped, now) = settle(&[("hockenheim", 44), ("sepang", 43)]);
        assert_eq!(swapped.unwrap().lines.len(), 2);
        assert_eq!(now, ["0", "44", "43"]);

        let (kept, now) = settle(&[("hockenheim", 44)]);
        let kept = kept.unwrap();
        assert_eq!((kept.ids["hockenheim"], kept.lines.len()), (43, 1));
        assert!(
            kept.lines[0].contains("hockenheim") && kept.lines[0].contains("sepang"),
            "{:?}",
            kept.lines
        );
        assert_eq!(now, ["0", "43", "44"]);

        // Sepang can't take Melbourne's, so it keeps the one Hockenheim was to take, and Hockenheim keeps its own.
        let (chain, now) = settle(&[("hockenheim", 44), ("sepang", 0)]);
        let chain = chain.unwrap();
        assert_eq!((chain.ids, chain.lines.len()), (lent(&rows), 2));
        assert_eq!(now, ["0", "43", "44"]);

        let (twice, now) = settle(&[("hockenheim", 70), ("sepang", 70)]);
        assert_eq!(twice.unwrap().lines.len(), 2);
        assert!(now[1] != now[2], "{now:?}");
    }

    #[test]
    fn a_row_of_the_game_moves_aside_for_the_track_the_host_gives_its_id() {
        let reg = Registry::builtin();
        let rows = [("melbourne", 0), ("hockenheim", 43), ("sepang", 44)];
        let settle = |ids: &[(&str, i64)], free: &dyn Fn(i64) -> bool| {
            let mut db = track_rows(&rows);
            let settled = settle_track_rows(&mut db, &reg, &lent(ids), Some(free)).unwrap();
            let now = [0, 1, 2].map(|i| db.get_text(&format!("tracks.Track_{i}.statId")).unwrap());
            (settled, now)
        };
        let (own, now) = settle(&[("outer", 45)], &|_| true);
        assert_eq!((own.ids, own.lines.len()), (lent(&rows), 0));
        assert_eq!(now, ["0", "43", "44"], "no row has the host's id");

        let (new, now) = settle(&[("outer", 43)], &|_| true);
        assert_eq!(now, ["0", "150", "44"], "the build adds Outer with 43");
        assert_eq!(new.ids["hockenheim"], 150);
        assert!(
            new.lines.len() == 1
                && ["hockenheim", "outer", "43"]
                    .iter()
                    .all(|w| new.lines[0].contains(w)),
            "{:?}",
            new.lines
        );

        let (there, now) = settle(&[("sepang", 43)], &|_| true);
        assert_eq!(now, ["0", "150", "43"]);
        assert_eq!((there.ids["sepang"], there.lines.len()), (43, 2));

        let (both, now) = settle(&[("sepang", 43), ("outer", 150)], &|id| id != 149);
        assert_eq!(
            now,
            ["0", "148", "43"],
            "neither an id the host gives nor one that is kept"
        );
        assert_eq!(both.ids["hockenheim"], 148);

        let (_, now) = settle(&[("hockenheim", 44), ("sepang", 43)], &|_| true);
        assert_eq!(now, ["0", "44", "43"], "both have the host's");

        let (stock, now) = settle(&[("outer", 0)], &|_| true);
        assert_eq!(now, ["0", "43", "44"], "a track the game ships never moves");
        assert!(stock.lines.is_empty(), "{:?}", stock.lines);

        let (full, now) = settle(&[("sepang", 43)], &|_| false);
        assert_eq!(now, ["0", "43", "44"], "no id is free, so all keep their own");
        assert_eq!(full.ids, lent(&rows));
    }

    #[test]
    fn an_id_two_rows_of_the_game_share_is_not_told() {
        let mut db = track_rows(&[("melbourne", 0), ("hockenheim", 43), ("sepang", 43)]);
        let told = settle_track_rows(&mut db, &Registry::builtin(), &lent(&[]), None).unwrap();
        assert_eq!((told.ids, told.lines.len()), (lent(&[("melbourne", 0)]), 0));
    }

    #[test]
    fn override_paths_take_selectors() {
        let mut gvdb = Gvdb::new(vec![Record::new("t.Row_0.Weather._Slot_instancecount_", 0, "3")]);
        for (i, label) in ["dry", "wet", "wet"].iter().enumerate() {
            for (f, v) in [("_metadata_", *label), ("rain", &*i.to_string())] {
                gvdb.records
                    .push(Record::new(&format!("t.Row_0.Weather.Slot_{i}.{f}"), 0, v));
            }
        }
        gvdb.records
            .push(Record::new("t.Row_0.Weather.Slot_0.Sub._metadata_", 0, "x"));
        let db = Db::new(&mut gvdb);
        let r = key("t.Row_0");
        let want = vec![key("t.Row_0.Weather.Slot_0.rain")];
        assert_eq!(expand(&db, r, "Weather.Slot[_metadata_=dry].rain").unwrap(), want);
        assert_eq!(expand(&db, r, "Weather.Slot[rain=0].rain").unwrap(), want);
        assert!(
            expand(&db, r, "Weather.Slot[_metadata_=snow].rain")
                .unwrap()
                .is_empty()
        );
        let err = expand(&db, r, "Weather.Slot[_metadata_=wet].rain").unwrap_err();
        assert_eq!(err.to_string(), "Slot[_metadata_=wet]: 2 rows match");
        assert!(expand(&db, r, "Weather.Slot[_metadata_=dry]").is_err());
        assert_eq!(expand(&db, r, "Weather.Slot_0.rain").unwrap(), want);
    }

    /// Spa's rows in three per-track tables shaped like the game's: per-race DNFs, replay hero shots and track
    /// trivia (labelled by `track`, with a `TrackTriviaTrivia` sub-table).
    fn per_track_fixture() -> (Gvdb, Registry) {
        let records = [
            ("dnf._Race_instancecount_", "1"),
            ("dnf.Race_0._metadata_", "spa"),
            ("dnf.Race_0.failures", "3"),
            ("hero._Shot_instancecount_", "1"),
            ("hero.Shot_0._metadata_", "spa"),
            ("hero.Shot_0.cam", "hero_cam_01"),
            ("trivia._Track_instancecount_", "1"),
            ("trivia.Track_0._metadata_", "spa"),
            ("trivia.Track_0.track", "spa"),
            ("trivia.Track_0._TrackTriviaTrivia_instancecount_", "2"),
            ("trivia.Track_0.TrackTriviaTrivia_0._metadata_", "TrackTrivia_9_1"),
            (
                "trivia.Track_0.TrackTriviaTrivia_0.trivia",
                "lng_track_trivia_9_belgium_1",
            ),
            ("trivia.Track_0.TrackTriviaTrivia_1._metadata_", "TrackTrivia_9_2"),
            (
                "trivia.Track_0.TrackTriviaTrivia_1.trivia",
                "lng_track_trivia_9_belgium_2",
            ),
        ];
        let gvdb = Gvdb::new(records.iter().map(|(p, v)| Record::new(p, 0, *v)).collect());
        let reg: Registry = serde_json::from_value(serde_json::json!({
            "track": { "id": "tracks", "path": "tracks.Track" },
            "datasets": { "id": "sets", "path": "sets.Set" },
            "track_data": { "id": "data", "path": "TrackData" },
            "per_track": [
                { "id": "canned_dnfs", "path": "dnf.Race", "schema": { "fields": ["_metadata_", "failures"] } },
                { "id": "replay_hero_shots", "path": "hero.Shot", "schema": { "fields": ["_metadata_", "cam"] } },
                { "id": "track_trivia", "path": "trivia.Track", "labels": ["track", "_metadata_"],
                  "schema": { "fields": ["_metadata_", "track"],
                              "tables": { "TrackTriviaTrivia": { "fields": ["_metadata_", "trivia"] } } } }
            ]
        }))
        .unwrap();
        (gvdb, reg)
    }

    fn sarajevo(activation: serde_json::Value) -> TrackPackage {
        let mut a = serde_json::json!({ "copy_from_track": "spa" });
        a.as_object_mut()
            .unwrap()
            .extend(activation.as_object().unwrap().clone());
        let json = serde_json::json!({ "track_code": "sarajevo", "erp": "sarajevo.erp", "activation": a });
        TrackPackage::parse(json.to_string().as_bytes()).unwrap()
    }

    fn table_row(db: &Db, reg: &Registry, id: &str, code: &str) -> Option<u64> {
        let spec = reg.per_track.iter().find(|s| s.id == id).unwrap();
        Table::of(spec).unwrap().row_of(db, code, &label_of(spec))
    }

    #[test]
    fn an_added_track_without_skip_tables_clones_every_per_track_row() {
        let (mut gvdb, reg) = per_track_fixture();
        let pkg = sarajevo(serde_json::json!({}));
        let mut db = Db::new(&mut gvdb);
        let mut report = Report::default();
        per_track_rows(&mut db, &reg, &pkg, "spa", &mut report).unwrap();
        for id in ["canned_dnfs", "replay_hero_shots", "track_trivia"] {
            assert!(table_row(&db, &reg, id, "sarajevo").is_some(), "{id}");
        }
        assert_eq!(
            db.text(key("trivia.Track_1.TrackTriviaTrivia_1.trivia"))
                .as_deref(),
            Some("lng_track_trivia_9_belgium_2")
        );
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    }

    #[test]
    fn skip_tables_leaves_an_added_track_out_of_a_table_but_never_out_of_the_dnf_table() {
        let (mut gvdb, reg) = per_track_fixture();
        let pkg = sarajevo(serde_json::json!({
            "skip_tables": ["track_trivia", "canned_dnfs", "trivia"],
            "table_overrides": [{ "table": "track_trivia", "path": "TrackTriviaTrivia_*.trivia", "value": "x" }]
        }));
        let mut db = Db::new(&mut gvdb);
        let mut report = Report::default();
        per_track_rows(&mut db, &reg, &pkg, "spa", &mut report).unwrap();
        apply_table_overrides(&mut db, &reg, &pkg, &mut report).unwrap();
        assert_eq!(table_row(&db, &reg, "track_trivia", "sarajevo"), None);
        assert!(table_row(&db, &reg, "replay_hero_shots", "sarajevo").is_some());
        let dnf = table_row(&db, &reg, "canned_dnfs", "sarajevo").unwrap();
        assert_eq!(db.text(field(dnf, "failures")).as_deref(), Some("3"));
        assert!(
            report
                .lines
                .contains(&"track_trivia: sarajevo gets no row, its manifest skips this table".to_owned())
        );
        assert_eq!(
            report.warnings,
            [
                "trivia is not a per-track table the build clones, so the manifest's mention of it does nothing",
                "canned_dnfs: sarajevo still gets a row cloned from spa; the game reads this table for every track \
                 without checking, so skip_tables can't leave it out",
                "table override track_trivia TrackTriviaTrivia_*.trivia: sarajevo has no row in that table",
            ]
        );
        assert_eq!(
            db.text(key("trivia.Track_0.TrackTriviaTrivia_0.trivia"))
                .as_deref(),
            Some("lng_track_trivia_9_belgium_1")
        );
    }

    #[test]
    fn table_overrides_set_the_added_track_row_and_leave_the_base_track_alone() {
        let (mut gvdb, reg) = per_track_fixture();
        let pkg = sarajevo(serde_json::json!({
            "table_overrides": [
                { "table": "track_trivia", "path": "TrackTriviaTrivia_*.trivia", "value": "lng_track_trivia_sarajevo" },
                { "table": "replay_hero_shots", "path": "cam", "value": "hero_cam_04" },
                { "table": "replay_hero_shots", "path": "lens", "value": "1" }
            ]
        }));
        let mut db = Db::new(&mut gvdb);
        let mut report = Report::default();
        per_track_rows(&mut db, &reg, &pkg, "spa", &mut report).unwrap();
        apply_table_overrides(&mut db, &reg, &pkg, &mut report).unwrap();
        for i in 0..2 {
            assert_eq!(
                db.text(key(&format!("trivia.Track_1.TrackTriviaTrivia_{i}.trivia")))
                    .as_deref(),
                Some("lng_track_trivia_sarajevo")
            );
            assert_eq!(
                db.text(key(&format!("trivia.Track_0.TrackTriviaTrivia_{i}.trivia")))
                    .as_deref(),
                Some(format!("lng_track_trivia_9_belgium_{}", i + 1).as_str())
            );
        }
        assert_eq!(db.text(key("hero.Shot_1.cam")).as_deref(), Some("hero_cam_04"));
        assert_eq!(db.text(key("hero.Shot_0.cam")).as_deref(), Some("hero_cam_01"));
        assert_eq!(
            report.warnings,
            ["table override replay_hero_shots lens: no such field on sarajevo's row"]
        );
    }

    #[test]
    fn a_track_nationality_with_no_nationality_row_becomes_default() {
        let mut gvdb = Gvdb {
            records: vec![Record::new(
                "entrants.nationality._nationality_instancecount_",
                0,
                "2",
            )]
            .into(),
        };
        for (i, label) in ["default", "usa"].into_iter().enumerate() {
            gvdb.records.push(Record::new(
                &format!("entrants.nationality.nationality_{i}._metadata_"),
                0,
                label,
            ));
        }
        for (i, nation) in ["usa", "united_states"].into_iter().enumerate() {
            gvdb.records
                .push(Record::new(&format!("tracks.Track_{i}.nationality"), 0, nation));
        }
        let mut db = Db::new(&mut gvdb);
        let (kept, wrong) = (key("tracks.Track_0"), key("tracks.Track_1"));
        assert_eq!(settle_nationality(&mut db, kept).unwrap(), None);
        assert_eq!(db.text(field(kept, "nationality")).as_deref(), Some("usa"));
        assert_eq!(
            settle_nationality(&mut db, wrong).unwrap().as_deref(),
            Some("nationality united_states is not an entrants.nationality row, default used")
        );
        assert_eq!(db.text(field(wrong, "nationality")).as_deref(), Some("default"));
    }

    #[test]
    fn a_database_without_nationality_rows_keeps_the_track_nationality() {
        let mut gvdb = Gvdb {
            records: vec![Record::new("tracks.Track_0.nationality", 0, "united_states")].into(),
        };
        let mut db = Db::new(&mut gvdb);
        let r = key("tracks.Track_0");
        assert_eq!(settle_nationality(&mut db, r).unwrap(), None);
        assert_eq!(db.text(field(r, "nationality")).as_deref(), Some("united_states"));
    }
}
