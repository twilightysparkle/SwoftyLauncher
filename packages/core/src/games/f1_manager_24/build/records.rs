//! Records and registries, the std lib's data half: every addon on declares records in `registry/*.json`, the build
//! checks each against its registry's schema, applies layers in load order, settles conflicts by one rule and hands
//! the result to the appliers and the runtime's `swofty/registry.json`. Nothing here aborts a build: a record that
//! can't be used is left out with a warning that names its file and field.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::addons::OnAddon;
use super::{database, schema};
use crate::games::{Conflict, Won};

/// An addon's record files: `registry/*.json`.
pub const DIR: &str = "registry";
/// The manifest, the file the `option` records of its `options` come from.
pub const MANIFEST: &str = "swofty.json";

/// The schemas of the registries the launcher applies itself, so a build checks them without the std lib's folder.
const BUILT_IN: &[(&str, &str)] = &[
    (
        "career",
        include_str!("../../../../../../games/f1_manager_24/std/schemas/career.json"),
    ),
    (
        "db",
        include_str!("../../../../../../games/f1_manager_24/std/schemas/db.json"),
    ),
    (
        "movie",
        include_str!("../../../../../../games/f1_manager_24/std/schemas/movie.json"),
    ),
    (
        "car.data",
        include_str!("../../../../../../games/f1_manager_24/std/schemas/car.data.json"),
    ),
    (
        "car.wheels",
        include_str!("../../../../../../games/f1_manager_24/std/schemas/car.wheels.json"),
    ),
];

/// The Swofty Std native capability the `car.look` records need.
pub const CAREER_LOOKS: &str = "career.looks";

/// The Swofty Std native capability the `race.rules` records need.
pub const RACE_RULES: &str = "race.rules";

/// Registries the runtime never reads, so `swofty/registry.json` leaves them out.
pub const BUILD_ONLY: &[&str] = &["db", "movie", "career", "car.data", "car.wheels"];

/// Registries whose records only change how the game looks, so one left out is only a warning and the game shows
/// its own.
pub const COSMETIC: &[&str] = &["movie"];

/// What a build left out for a reason other than an addon being off, with the addons it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    pub addons: Vec<String>,
    pub text: String,
}

impl Dropped {
    pub fn of(addon: &str, text: String) -> Self {
        Self {
            addons: vec![addon.to_owned()],
            text,
        }
    }
}

/// One record: `<addon>/<key>` in a registry, its data after every layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub registry: String,
    /// `<addon>/<key>`.
    pub id: String,
    pub addon: String,
    pub key: String,
    pub data: Value,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub priority: i64,
    /// The file in the addon it came from, such as `registry/tracks.json`.
    pub file: String,
    /// The addons whose layers changed it, in the order they applied.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<String>,
    /// Its place in the load order: the addon's, then the record's within the addon.
    #[serde(skip)]
    pub order: (usize, usize),
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

impl Record {
    /// A record of `addon`, placed after the addon's records so far.
    pub fn new(
        addon: &OnAddon,
        order: (usize, usize),
        registry: &str,
        key: &str,
        data: Value,
        file: &str,
    ) -> Self {
        Self {
            registry: registry.to_owned(),
            id: format!("{}/{key}", addon.id),
            addon: addon.id.clone(),
            key: key.to_owned(),
            data,
            priority: 0,
            file: file.to_owned(),
            layers: Vec::new(),
            order,
        }
    }

    fn named(&self) -> String {
        format!("{}: {}: {} {}", self.addon, self.file, self.registry, self.key)
    }

    /// The career types its `when.career` names, each as `<addon>/<key>`: a bare key is one of the record's own
    /// addon. Empty for a record that isn't scoped to a career type.
    pub fn careers(&self) -> Vec<String> {
        careers_of(&self.data, &self.addon)
    }
}

/// The career types the `when.career` of `data` names (a string or a list), as `<addon>/<key>`; a bare key belongs
/// to `addon`.
pub fn careers_of(data: &Value, addon: &str) -> Vec<String> {
    let names: Vec<&str> = match data.get("when").and_then(|w| w.get("career")) {
        Some(Value::String(s)) => vec![s.as_str()],
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    names
        .into_iter()
        .map(|n| match n.contains('/') {
            true => n.to_owned(),
            false => format!("{addon}/{n}"),
        })
        .collect()
}

/// A layer: fields merged onto another addon's record.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub registry: String,
    /// The id of the record it changes, `<addon>/<key>`.
    pub target: String,
    pub addon: String,
    pub data: Value,
    pub file: String,
}

impl Layer {
    fn named(&self) -> String {
        format!(
            "{}: {}: the {} layer on {}",
            self.addon, self.file, self.registry, self.target
        )
    }
}

/// The player's picks where addons conflict: for each [`Conflict::key`], the id of the addon that gets the target.
pub type Picks = BTreeMap<String, String>;

/// A conflict as a warning line.
pub fn text(c: &Conflict) -> String {
    let why = match c.by {
        Won::Pick => "the player picked it",
        Won::Priority => "its priority is the highest",
        Won::LoadOrder => "it loads later",
    };
    let (last, rest) = c.addons.split_last().expect("a conflict has addons");
    format!(
        "{} {} is claimed by {} and {last}; {} has it as {why}",
        c.registry,
        c.target,
        rest.join(", "),
        c.winner
    )
}

/// Which of the claimants of one target wins, as indices into `claims` (each an addon id, a priority and a place
/// in the load order): the player's pick under `key` when it still claims the target, else the highest priority,
/// else the last in the load order.
pub fn settle<O: Ord + Copy>(claims: &[(&str, i64, O)], key: &str, picks: &Picks) -> (usize, Won) {
    let best = |of: Vec<usize>| of.into_iter().max_by_key(|&i| (claims[i].1, claims[i].2));
    if let Some(picked) = picks.get(key)
        && let Some(w) = best((0..claims.len()).filter(|&i| claims[i].0 == picked).collect())
    {
        return (w, Won::Pick);
    }
    let w = best((0..claims.len()).collect()).expect("a target has claimants");
    let by = match (0..claims.len()).all(|i| claims[i].0 == claims[w].0 || claims[i].1 < claims[w].1) {
        true => Won::Priority,
        false => Won::LoadOrder,
    };
    (w, by)
}

/// The registries' schemas, by registry name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Schemas(BTreeMap<String, Value>);

impl Schemas {
    /// The schemas of the registries the launcher applies itself.
    pub fn built_in() -> Self {
        let mut s = Self::default();
        for (name, text) in BUILT_IN {
            s.insert(
                name,
                serde_json::from_str(text).expect("a built-in registry schema is JSON"),
            );
        }
        s
    }

    /// These schemas with the std lib's `<registry>.json` files in `dir` over them; a file that isn't JSON is a
    /// warning.
    pub fn with_dir(mut self, dir: &Path) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        for (rel, path) in super::ui::files_under(dir) {
            let Some(name) = rel.strip_suffix(".json").filter(|n| !n.contains('/')) else {
                continue;
            };
            match crate::read_json::<Value>(&path) {
                Ok(schema) => self.insert(name, schema),
                Err(e) => warnings.push(format!("the {name} registry's schema can't be read: {e}")),
            }
        }
        (self, warnings)
    }

    pub fn insert(&mut self, registry: &str, schema: Value) {
        self.0.insert(registry.to_owned(), schema);
    }

    pub fn get(&self, registry: &str) -> Option<&Value> {
        self.0.get(registry)
    }

    /// Every schema as one line, for the build's input hash.
    pub fn fingerprint(&self) -> String {
        serde_json::to_string(&self.0).unwrap_or_default()
    }
}

/// The records a build uses.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Resolved {
    /// Leave the stock title sequence in place unless an addon supplies a startup movie.
    pub skip_core_intro: bool,
    /// The records that won, by registry, in load order.
    pub records: BTreeMap<String, Vec<Record>>,
    pub conflicts: Vec<Conflict>,
    pub warnings: Vec<String>,
    /// The records left out for a reason other than their addon being off, outside the [`COSMETIC`] registries: a
    /// file or record that can't be read, a key used twice, a record its registry's schema refuses or a registry this
    /// launcher doesn't know.
    pub dropped: Vec<Dropped>,
}

impl Resolved {
    pub fn of(&self, registry: &str) -> &[Record] {
        self.records.get(registry).map_or(&[], Vec::as_slice)
    }
}

/// Every record and layer of the addons `on`, in load order: each addon's `option` records from its manifest, its
/// legacy `database/` files as `db` records, then its `registry/*.json` files in name order.
pub fn collect(on: &[OnAddon]) -> (Vec<Record>, Vec<Layer>, Vec<Dropped>) {
    let mut records = Vec::new();
    let mut layers = Vec::new();
    let mut dropped = Vec::new();
    for (n, addon) in on.iter().enumerate() {
        let mut warnings = Vec::new();
        let first = records.len();
        let mut next = 0;
        let mut place = || {
            next += 1;
            (n, next)
        };
        for (i, option) in addon.option_list.iter().enumerate() {
            let mut data = option.as_object().cloned().unwrap_or_default();
            match data.remove("id") {
                Some(Value::String(id)) if !id.is_empty() => {
                    records.push(Record::new(
                        addon,
                        place(),
                        "option",
                        &id,
                        Value::Object(data),
                        MANIFEST,
                    ));
                }
                _ => warnings.push(format!(
                    "{}: {MANIFEST}: option {} is left out: it has no id",
                    addon.id,
                    i + 1
                )),
            }
        }
        let (legacy, w) = database::legacy(addon);
        warnings.extend(w);
        for (key, data, file) in legacy {
            records.push(Record::new(addon, place(), "db", &key, data, &file));
        }
        for (rel, path) in super::ui::files_under(&addon.dir.join(DIR)) {
            if rel.contains('/') || !rel.to_ascii_lowercase().ends_with(".json") {
                continue;
            }
            let file = format!("{DIR}/{rel}");
            let doc = match crate::read_json::<Value>(&path) {
                Ok(doc) => doc,
                Err(e) => {
                    warnings.push(format!("{}: {file} is left out: {e}", addon.id));
                    continue;
                }
            };
            let Some(list) = doc.get("records").and_then(Value::as_array) else {
                warnings.push(format!(
                    "{}: {file} is left out: it has no \"records\" list",
                    addon.id
                ));
                continue;
            };
            for (i, item) in list.iter().enumerate() {
                match entry(addon, &file, item) {
                    Ok(Entry::Record {
                        registry,
                        key,
                        data,
                        priority,
                    }) => {
                        let mut r = Record::new(addon, place(), &registry, &key, data, &file);
                        r.priority = priority;
                        records.push(r);
                    }
                    Ok(Entry::Layer(l)) => layers.push(l),
                    Err(e) => {
                        warnings.push(format!("{}: {file}: record {} is left out: {e}", addon.id, i + 1))
                    }
                }
            }
        }
        let own = records.split_off(first);
        let named: Vec<String> = own
            .iter()
            .filter(|r| r.registry == "db" && r.file.starts_with(&format!("{DIR}/")))
            .filter_map(|r| r.data.get("sql").and_then(Value::as_str).map(str::to_owned))
            .collect();
        records.extend(own.into_iter().filter(|r| {
            let legacy = r.registry == "db" && r.file.starts_with(&format!("{}/", database::LEGACY_DIR));
            !(legacy
                && r.data
                    .get("sql")
                    .and_then(Value::as_str)
                    .is_some_and(|f| named.iter().any(|n| n == f)))
        }));
        dropped.extend(warnings.into_iter().map(|w| Dropped::of(&addon.id, w)));
    }
    (records, layers, dropped)
}

enum Entry {
    Record {
        registry: String,
        key: String,
        data: Value,
        priority: i64,
    },
    Layer(Layer),
}

fn entry(addon: &OnAddon, file: &str, item: &Value) -> Result<Entry, String> {
    let Some(item) = item.as_object() else {
        return Err("it is not an object".into());
    };
    let registry = match item.get("registry") {
        Some(Value::String(r)) if !r.is_empty() => r.clone(),
        _ => return Err("it has no registry".into()),
    };
    let data = match item.get("data") {
        Some(d @ Value::Object(_)) => Some(d.clone()),
        None => None,
        Some(_) => return Err(format!("{registry}: its data is not an object")),
    };
    match (item.get("key"), item.get("layer")) {
        (Some(_), Some(_)) => Err(format!("{registry}: it has both a key and a layer")),
        (None, None) => Err(format!("{registry}: it has neither a key nor a layer")),
        (Some(key), None) => {
            let key = key
                .as_str()
                .filter(|k| !k.is_empty())
                .ok_or_else(|| format!("{registry}: its key is not a non-empty string"))?;
            let priority = match item.get("priority") {
                None => 0,
                Some(p) => p
                    .as_i64()
                    .ok_or_else(|| format!("{registry} {key}: its priority is not a whole number"))?,
            };
            let mut data = data.unwrap_or_else(|| json!({}));
            if let (Some(when), Value::Object(fields)) = (item.get("when"), &mut data) {
                fields.entry("when").or_insert_with(|| when.clone());
            }
            Ok(Entry::Record {
                registry,
                key: key.to_owned(),
                data,
                priority,
            })
        }
        (None, Some(target)) => {
            let target = target
                .as_str()
                .filter(|t| {
                    t.split_once('/')
                        .is_some_and(|(a, k)| !a.is_empty() && !k.is_empty())
                })
                .ok_or_else(|| format!("{registry}: its layer is not a record id like <addon id>/<key>"))?;
            let data = data.ok_or_else(|| format!("{registry}: the layer on {target} has no data"))?;
            Ok(Entry::Layer(Layer {
                registry,
                target: target.to_owned(),
                addon: addon.id.clone(),
                data,
                file: file.to_owned(),
            }))
        }
    }
}

/// `top`'s fields over `base`'s, object fields merged field by field; a null never deletes.
pub fn merge(base: &mut Value, top: &Value) {
    match (base, top) {
        (Value::Object(b), Value::Object(t)) => {
            for (k, v) in t {
                if v.is_null() {
                    continue;
                }
                match b.get_mut(k) {
                    Some(slot) if slot.is_object() && v.is_object() => merge(slot, v),
                    _ => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, t) if !t.is_null() => *b = t.clone(),
        _ => {}
    }
}

/// What a record of a single-target registry wants: a schema's `x-target` (`"$key"` or a top-level field of the
/// data), used only when every field of `x-target-when` holds its value (or one of them, for a list); else the 1.0
/// registries' own rule (`track` by `slot`; `ui.element` replacers and overlays by key; `string`, `image` and
/// `font` by key). A track with `"slot": "new"` wants nothing: the launcher gives each its own id.
pub fn target(schema: Option<&Value>, r: &Record) -> Option<String> {
    let (by, when) = match schema.and_then(|s| s.get("x-target")) {
        Some(t) => (
            t.as_str()?.to_owned(),
            schema.and_then(|s| s.get("x-target-when")).cloned(),
        ),
        None => match r.registry.as_str() {
            "track" => ("slot".to_owned(), None),
            "ui.element" => ("$key".to_owned(), Some(json!({ "mode": ["replace", "overlay"] }))),
            "string" | "image" | "font" | "colour" => ("$key".to_owned(), None),
            _ => return None,
        },
    };
    let holds = |k: &String, want: &Value| match (r.data.get(k), want) {
        (Some(have), Value::Array(any)) => any.contains(have),
        (have, want) => have == Some(want),
    };
    if let Some(Value::Object(when)) = &when
        && !when.iter().all(|(k, v)| holds(k, v))
    {
        return None;
    }
    if r.registry == "track" && by == "slot" && r.data.get("slot").and_then(Value::as_str) == Some("new") {
        return match crate::games::f1_manager_24::native::api_on() {
            true => None,
            false => Some(format!("new {}", r.data.get("id")?)),
        };
    }
    match by.as_str() {
        "$key" => Some(r.key.clone()),
        field => match r.data.get(field)? {
            Value::String(s) => Some(s.clone()),
            Value::Null => None,
            v => Some(v.to_string()),
        },
    }
}

/// What [`resolve`] says: every warning, and what it left out for a reason other than an addon being off.
struct Notes {
    warnings: Vec<String>,
    dropped: Vec<Dropped>,
}

impl Notes {
    /// Notes `text` about a record of `addon` in `registry` left out; one in a [`COSMETIC`] registry is only a
    /// warning.
    fn left_out(&mut self, addon: &str, registry: &str, text: String) {
        if !COSMETIC.contains(&registry) {
            self.dropped.push(Dropped::of(addon, text.clone()));
        }
        self.warnings.push(text);
    }
}

/// The records of the addons `on` a build uses, checked against `schemas`, layered and with conflicts settled by
/// [`settle`].
pub fn resolve(on: &[OnAddon], schemas: &Schemas, picks: &Picks) -> Resolved {
    let (records, layers, dropped) = collect(on);
    let mut notes = Notes {
        warnings: dropped.iter().map(|d| d.text.clone()).collect(),
        dropped,
    };
    let mut kept: Vec<Record> = Vec::new();
    for r in records {
        if let Some(first) = kept.iter().find(|k| k.registry == r.registry && k.id == r.id) {
            let text = format!(
                "{} is left out: {} already has a {} record with that key ({})",
                r.named(),
                r.addon,
                r.registry,
                first.file
            );
            notes.left_out(&r.addon, &r.registry, text);
            continue;
        }
        match schemas.get(&r.registry) {
            Some(s) => {
                if let Err(e) = schema::check(s, &r.data) {
                    notes.left_out(&r.addon, &r.registry, format!("{} is left out: {e}", r.named()));
                    continue;
                }
            }
            None if r.file == MANIFEST => {}
            None => {
                let text = format!(
                    "{} is left out: this launcher doesn't know the {} registry",
                    r.named(),
                    r.registry
                );
                notes.left_out(&r.addon, &r.registry, text);
                continue;
            }
        }
        kept.push(r);
    }

    for l in layers {
        let Some(r) = kept
            .iter_mut()
            .find(|r| r.registry == l.registry && r.id == l.target)
        else {
            notes
                .warnings
                .push(format!("{} is left out: no addon on has that record", l.named()));
            continue;
        };
        let mut data = r.data.clone();
        merge(&mut data, &l.data);
        if let Some(Err(e)) = schemas.get(&l.registry).map(|s| schema::check(s, &data)) {
            notes.left_out(
                &l.addon,
                &l.registry,
                format!("{} is left out: with it, {e}", l.named()),
            );
            continue;
        }
        r.data = data;
        r.layers.push(l.addon);
    }

    scope_to_careers(&mut kept, on, &mut notes);
    scope_to_tracks(&mut kept);
    for addon in on {
        let ships = kept
            .iter()
            .any(|r| r.registry == "car.look" && r.addon == addon.id);
        if ships && !addon.native.iter().any(|n| n == CAREER_LOOKS) {
            notes.warnings.push(format!(
                "{}: it has car.look records and doesn't list native: [\"{CAREER_LOOKS}\"], so the looks won't apply",
                addon.id
            ));
        }
    }

    for addon in on {
        let ships = kept
            .iter()
            .any(|r| r.registry == "race.rules" && r.addon == addon.id);
        if ships && !addon.native.iter().any(|n| n == RACE_RULES) {
            notes.warnings.push(format!(
                "{}: it has race.rules records and doesn't list native: [\"{RACE_RULES}\"], so the rules won't apply",
                addon.id
            ));
        }
    }

    let mut groups: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (i, r) in kept.iter().enumerate() {
        if let Some(t) = target(schemas.get(&r.registry), r) {
            groups.entry((r.registry.clone(), t)).or_default().push(i);
        }
    }
    let mut out = vec![true; kept.len()];
    let mut conflicts = Vec::new();
    let alone = |a: &Record, b: &Record| {
        let (x, y) = (a.careers(), b.careers());
        !x.is_empty() && !y.is_empty() && !x.iter().any(|c| y.contains(c))
    };
    let mut claimed: Vec<((String, String), Vec<usize>)> = Vec::new();
    for (key, group) in groups {
        let mut parts: Vec<Vec<usize>> = Vec::new();
        for i in group {
            let (hit, rest): (Vec<_>, Vec<_>) = parts
                .into_iter()
                .partition(|p| p.iter().any(|&j| !alone(&kept[i], &kept[j])));
            parts = rest;
            parts.push(hit.into_iter().flatten().chain([i]).collect());
        }
        claimed.extend(parts.into_iter().map(|p| (key.clone(), p)));
    }
    for ((registry, target), group) in claimed.into_iter().filter(|(_, g)| g.len() > 1) {
        let claims: Vec<(&str, i64, (usize, usize))> = group
            .iter()
            .map(|&i| (kept[i].addon.as_str(), kept[i].priority, kept[i].order))
            .collect();
        let key = format!("{registry}/{target}");
        let (w, by) = settle(&claims, &key, picks);
        let winner = group[w];
        for &i in group.iter().filter(|&&i| i != winner) {
            out[i] = false;
        }
        let mut addons: Vec<String> = Vec::new();
        let mut by_order = group.clone();
        by_order.sort_by_key(|&i| kept[i].order);
        for i in by_order {
            if !addons.contains(&kept[i].addon) {
                addons.push(kept[i].addon.clone());
            }
        }
        if addons.len() < 2 {
            notes.warnings.push(format!(
                "{}: more than one of its {registry} records claims {target}; {} is used",
                kept[winner].addon, kept[winner].id
            ));
            continue;
        }
        let c = Conflict {
            registry,
            target,
            addons,
            winner: kept[winner].addon.clone(),
            by,
        };
        notes.warnings.push(text(&c));
        conflicts.push(c);
    }

    let mut resolved = Resolved {
        conflicts,
        warnings: notes.warnings,
        dropped: notes.dropped,
        ..Resolved::default()
    };
    for (r, _) in kept.into_iter().zip(out).filter(|(_, keep)| *keep) {
        resolved.records.entry(r.registry.clone()).or_default().push(r);
    }
    for list in resolved.records.values_mut() {
        list.sort_by_key(|r| r.order);
    }
    resolved
}

/// Leaves out the records whose `when.career` names no career type that is on, and warns about the ones an addon
/// that has career types left unscoped. A type of an addon that is off is left out without a word, a type its own
/// addon doesn't declare is a warning.
fn scope_to_careers(kept: &mut Vec<Record>, on: &[OnAddon], notes: &mut Notes) {
    let known: Vec<String> = kept
        .iter()
        .filter(|r| r.registry == "career")
        .map(|r| r.id.clone())
        .collect();
    let mut texts = Vec::new();
    kept.retain(|r| {
        let wanted = r.careers();
        if wanted.is_empty() || wanted.iter().any(|c| known.contains(c)) {
            return true;
        }
        for c in &wanted {
            let addon = c.split('/').next().unwrap_or(c);
            if on.iter().any(|a| a.id == addon) {
                texts.push(format!(
                    "{} is left out: its when.career {c} is not a career type",
                    r.named()
                ));
            }
        }
        false
    });
    notes.warnings.extend(texts);
    for addon in on {
        let own = kept.iter().any(|r| r.registry == "career" && r.addon == addon.id);
        let unscoped = kept
            .iter()
            .any(|r| r.registry == "db" && r.addon == addon.id && r.careers().is_empty());
        if own && unscoped {
            notes.warnings.push(format!(
                "{}: it has career types and a db record without when.career, which changes the stock database",
                addon.id
            ));
        }
    }
}

/// The track keys the `when.track` of `data` names (a string or a list).
pub fn tracks_of(data: &Value) -> Vec<String> {
    match data.get("when").and_then(|w| w.get("track")) {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

/// Leaves out, without a word, the records whose `when.track` names no track that an addon on registers, by its key
/// or its `<addon>/<key>`.
fn scope_to_tracks(kept: &mut Vec<Record>) {
    let known: Vec<(String, String)> = kept
        .iter()
        .filter(|r| r.registry == "track")
        .map(|r| (r.key.clone(), r.id.clone()))
        .collect();
    kept.retain(|r| {
        let wanted = tracks_of(&r.data);
        wanted.is_empty()
            || wanted
                .iter()
                .any(|w| known.iter().any(|(key, id)| w == key || w == id))
    });
}

/// The option values of `addon`: each of its `option` records' `default`, with the player's values over them.
pub fn option_values(resolved: &Resolved, addon: &OnAddon) -> Map<String, Value> {
    let mut values: Map<String, Value> = resolved
        .of("option")
        .iter()
        .filter(|r| r.addon == addon.id)
        .filter_map(|r| Some((r.key.clone(), r.data.get("default")?.clone())))
        .collect();
    values.extend(addon.saved.clone());
    values
}
