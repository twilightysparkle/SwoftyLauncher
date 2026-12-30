use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use swofty_formats::bxml::{Document, Element, Kind};
use swofty_formats::erp::{ErpFile, Packer, Resource};

use super::{AddonTargets, HandlingMap, Plan, Step, Target, store_vtf};
use crate::erp::{ErpBuild, addon_of};
use crate::{Error, Result};

/// The handling changes an archive carries before the ERP ops, and the copy of it they were made to: the
/// game's own, or the one an addon puts.
pub struct Carried<'a> {
    reference: PathBuf,
    maps: Vec<&'a HandlingMap>,
}

/// What every archive with handling changes carries, by game path. `staged` holds the archives already made
/// from the game's copy, which the build reads over the ones in `puts`.
pub fn carried<'a>(
    maps: &'a [HandlingMap],
    puts: &[(&str, &Path)],
    staged: &BTreeMap<String, PathBuf>,
    original: &dyn Fn(&str) -> PathBuf,
    addon_dir: &dyn Fn(&str) -> PathBuf,
) -> BTreeMap<String, Carried<'a>> {
    let mut out: BTreeMap<String, Carried<'a>> = BTreeMap::new();
    if maps.is_empty() {
        return out;
    }
    for m in maps {
        if let Target::Stock(rel) = &m.target {
            out.entry(rel.clone())
                .or_insert_with(|| Carried {
                    reference: original(rel),
                    maps: Vec::new(),
                })
                .maps
                .push(m);
        }
    }
    let targets = AddonTargets::new(maps, addon_dir);
    for (rel, path) in puts {
        if staged.contains_key(*rel) {
            continue;
        }
        out.remove(*rel);
        let group = targets.for_source(path);
        if !group.is_empty() {
            let carried = Carried {
                reference: path.to_path_buf(),
                maps: group,
            };
            out.insert((*rel).to_owned(), carried);
        }
    }
    out
}

/// What the other addons' changes did to one replaced file.
#[derive(Default)]
struct PutBack<'a> {
    resource: Option<Resource>,
    lines: Vec<String>,
    /// The addons with a change the file has no field for, though the game's file has it.
    lacking: BTreeSet<&'a str>,
}

/// Applies `maps` in order to one copy of `res`, the file `origin` put there. `None` when it can't be read.
fn put_back<'a>(
    res: &Resource,
    stock: &Document,
    maps: &[&'a HandlingMap],
    origin: &str,
    later: &dyn Fn(&str, &str) -> bool,
    packer: &Packer,
) -> Result<Option<PutBack<'a>>> {
    let data = res.fragments[0].data()?;
    let Ok(file) = Document::parse(&data) else {
        return Ok(None);
    };
    let vehicle = vehicle_of(&res.name);
    let replacer = addon_of(origin);
    let mut doc = file.clone();
    let mut game = stock.root.clone();
    let mut done = PutBack::default();
    for &m in maps {
        let (plan, left) = match later(replacer, owner(m)) {
            true => yielding(&m.plan, &file.root, &stock.root),
            false => (m.plan.clone(), 0),
        };
        if left > 0 {
            done.lines.push(format!(
                "handling {} {vehicle}: {left} change(s) left to {origin}, which loads later and sets the same value",
                m.id
            ));
        }
        let applied = plan.apply(&mut doc.root);
        let on_game = plan.apply(&mut game);
        if applied.notes.iter().any(|n| !on_game.notes.contains(n)) {
            done.lacking.insert(owner(m));
        }
        if applied.changed {
            done.lines.push(format!(
                "handling {} -> {vehicle}: {} change(s) to the file {origin} replaced it with",
                m.id,
                applied.lines.len()
            ));
            done.lines
                .extend(applied.lines.iter().map(|l| format!("handling {vehicle}: {l}")));
        }
        done.lines.extend(
            applied
                .notes
                .iter()
                .map(|l| format!("handling {} {vehicle}: {l}", m.id)),
        );
    }
    let bytes = doc.to_bytes();
    if bytes != data {
        done.resource = Some(store_vtf(res, &bytes, packer)?);
    }
    Ok(Some(done))
}

/// Gives each handling file an addon replaced with a file of its own the changes other addons make to it,
/// which that file does not have. `later` says whether the first addon loads after the second, and `name` is
/// an addon's display name for the warnings.
pub fn reapply(
    erps: &mut ErpBuild,
    carried: &BTreeMap<String, Carried>,
    later: &dyn Fn(&str, &str) -> bool,
    name: &dyn Fn(&str) -> String,
    lines: &mut Vec<String>,
    warnings: &mut Vec<String>,
    packer: &Packer,
) -> Result<()> {
    if carried.is_empty() {
        return Ok(());
    }
    let mut references: BTreeMap<PathBuf, ErpFile> = BTreeMap::new();
    let mut lacking: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut unreadable: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    erps.edit_replaced(|rel, origin, res| {
        let Some(at) = carried.get(rel).filter(|_| res.kind() == "VTF") else {
            return Ok(None);
        };
        let replacer = addon_of(origin);
        let maps: Vec<&HandlingMap> = at
            .maps
            .iter()
            .copied()
            .filter(|m| owner(m) != replacer)
            .filter(|m| {
                m.resources
                    .as_ref()
                    .is_none_or(|names| names.iter().any(|n| res.name.ends_with(n.as_str())))
            })
            .collect();
        if maps.is_empty() {
            return Ok(None);
        }
        let vehicle = vehicle_of(&res.name);
        let failed = |e: Error| {
            Error::Resolve(format!(
                "applying other addons' handling changes to {vehicle}, which {} replaces: {e}",
                name(replacer)
            ))
        };
        let stock = match stock_document(&mut references, &at.reference, &res.name) {
            Ok(Some(stock)) => stock,
            Ok(None) => return Ok(None),
            Err(e) => {
                lines.push(format!(
                    "handling {vehicle}: the file to compare the one {} puts in with can't be read, so it is left as it is: {e}",
                    name(replacer)
                ));
                return Ok(None);
            }
        };
        let Some(done) = put_back(res, &stock, &maps, origin, later, packer).map_err(failed)? else {
            for m in &maps {
                unreadable
                    .entry((owner(m).to_owned(), replacer.to_owned()))
                    .or_default()
                    .insert(vehicle.to_owned());
            }
            return Ok(None);
        };
        lines.extend(done.lines);
        for owner in done.lacking {
            lacking
                .entry((owner.to_owned(), replacer.to_owned()))
                .or_default()
                .insert(vehicle.to_owned());
        }
        Ok(done.resource)
    })?;
    for ((owner, replacer), vehicles) in unreadable {
        warnings.push(format!(
            "handling: {} puts in {} as files that can't be read, so the changes of {} aren't in them",
            name(&replacer),
            listed(&vehicles),
            name(&owner)
        ));
    }
    for ((owner, replacer), vehicles) in lacking {
        warnings.push(lacking_warning(&name(&owner), &name(&replacer), &vehicles));
    }
    Ok(())
}

/// The document of `resource` in the archive at `path`, or `None` when the archive has no such resource.
fn stock_document(
    references: &mut BTreeMap<PathBuf, ErpFile>,
    path: &PathBuf,
    resource: &str,
) -> Result<Option<Document>> {
    if !references.contains_key(path) {
        references.insert(path.clone(), ErpFile::open(path)?);
    }
    let reference = &references[path];
    let Some(stock) = reference.erp.resources.iter().find(|r| r.name == resource) else {
        return Ok(None);
    };
    Ok(Some(Document::parse(
        &reference.load(stock)?.fragments[0].data()?,
    )?))
}

fn lacking_warning(owner: &str, replacer: &str, vehicles: &BTreeSet<String>) -> String {
    format!(
        "handling: {replacer} replaces {} without some of the fields {owner} changes, so those changes are missing there; the build log names them",
        listed(vehicles)
    )
}

/// The first three of `vehicles`, and how many more there are.
fn listed(vehicles: &BTreeSet<String>) -> String {
    const NAMED: usize = 3;
    let mut files = vehicles
        .iter()
        .take(NAMED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if vehicles.len() > NAMED {
        files.push_str(&format!(" and {} more", vehicles.len() - NAMED));
    }
    files
}

fn vehicle_of(resource: &str) -> &str {
    resource.rsplit('/').next().unwrap_or(resource)
}

fn owner(map: &HandlingMap) -> &str {
    map.id.split('/').next().unwrap_or_default()
}

/// `plan` without the changes that would set a value `file` already sets to something else than the game
/// does, and how many those are. A scale or an addition builds on the file's value, so it stays.
fn yielding(plan: &Plan, file: &Element, stock: &Element) -> (Plan, usize) {
    let mut out = Plan::default();
    let mut left = 0;
    for step in &plan.steps {
        let section = match step {
            Step::Leaf(l) => Some(l.section),
            Step::Gears { .. } => Some("GearBox"),
            Step::Upgrade { .. } => Some("Upgrade"),
            Step::Remove(_) | Step::OwnGears | Step::DrsHardware(_) => None,
        };
        let taken = section.is_some_and(|section| {
            let one = Plan {
                steps: vec![step.clone()],
                notes: Vec::new(),
            };
            // Only the step's section is copied and walked, which is all the step can touch.
            let after = |root: &mut Element| {
                let before = values(root);
                one.apply(root);
                (before, values(root))
            };
            let (mine, on_file) = after(&mut part(file, section));
            let (game, on_game) = after(&mut part(stock, section));
            on_file.iter().any(|(at, new)| {
                let (Some(own), Some(stock)) = (mine.get(at), game.get(at)) else {
                    return false;
                };
                !same(own, new) && !same(own, stock) && on_game.get(at).is_some_and(|v| same(v, new))
            })
        });
        match taken {
            true => left += 1,
            false => out.steps.push(step.clone()),
        }
    }
    (out, left)
}

/// A root holding only `section`'s elements.
fn part(root: &Element, section: &str) -> Element {
    Element {
        kind: Kind::Element,
        pad: 0,
        name: Vec::new(),
        attrs: Vec::new(),
        children: root
            .children
            .iter()
            .filter(|c| c.kind == Kind::Element && c.name == section.as_bytes())
            .cloned()
            .collect(),
        end_pad: 0,
    }
}

fn same(a: &[u8], b: &[u8]) -> bool {
    let number = |v: &[u8]| std::str::from_utf8(v).ok()?.trim().parse::<f64>().ok();
    a == b || number(a).is_some_and(|a| number(b) == Some(a))
}

/// The points of the curve `e` holds, as one value; `None` for an element that holds no curve.
fn curve(e: &Element) -> Option<Vec<u8>> {
    let mut out = String::new();
    for v in e
        .children
        .iter()
        .filter(|c| c.kind == Kind::Element && c.name == b"SplineElement")
    {
        for attr in [b"x".as_slice(), b"y"] {
            let text = String::from_utf8_lossy(v.attr(attr).unwrap_or_default());
            match text.trim().parse::<f64>() {
                Ok(n) => out.push_str(&format!("{n},")),
                Err(_) => out.push_str(&format!("{text},")),
            }
        }
    }
    (!out.is_empty()).then(|| out.into_bytes())
}

/// Every `value` and `op` attribute and every curve under `root`, by where it is.
fn values(root: &Element) -> BTreeMap<String, Vec<u8>> {
    fn walk(e: &Element, at: &str, out: &mut BTreeMap<String, Vec<u8>>) {
        let mut seen: BTreeMap<(&[u8], &[u8]), usize> = BTreeMap::new();
        for c in e.children.iter().filter(|c| c.kind == Kind::Element) {
            let key = (c.name.as_slice(), c.attr(b"name").unwrap_or_default());
            let nth = seen.entry(key).or_default();
            let path = format!(
                "{at}/{}[{}#{nth}]",
                String::from_utf8_lossy(key.0),
                String::from_utf8_lossy(key.1)
            );
            *nth += 1;
            for attr in ["value", "op"] {
                if let Some(v) = c.attr(attr.as_bytes()) {
                    out.insert(format!("{path}@{attr}"), v.to_vec());
                }
            }
            if let Some(points) = curve(c) {
                out.insert(format!("{path}@curve"), points);
            } else {
                walk(c, &path, out);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, "", &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use swofty_formats::erp::{Fragment, STORED};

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

    fn car(mass: &str, drag: &str) -> Element {
        let leaf = |name: &str, v: &str| el(name, &[("value", v)], Vec::new());
        el(
            "VTF",
            &[],
            vec![el("Chassis", &[], vec![leaf("Mass", mass), leaf("Drag", drag)])],
        )
    }

    #[test]
    fn a_set_yields_to_a_later_files_own_value_and_a_scale_does_not() {
        let plan = Plan::from_record(&serde_json::json!({ "edits": [
            { "path": "chassis.Mass", "value": 700 },
            { "path": "chassis.Drag", "op": "scale", "value": 2 },
        ] }));
        assert_eq!(plan.steps.len(), 2, "{:?}", plan.notes);
        let (kept, left) = yielding(&plan, &car("750", "3"), &car("800", "1"));
        assert_eq!(left, 1);
        assert_eq!(kept.steps, plan.steps[1..]);
        let (kept, left) = yielding(&plan, &car("800.0", "3"), &car("800", "1"));
        assert_eq!(left, 0);
        assert_eq!(kept.steps, plan.steps);
    }

    fn torque(points: &[(&str, &str)]) -> Element {
        let points = points
            .iter()
            .map(|(x, y)| el("SplineElement", &[("x", x), ("y", y), ("op", "=")], Vec::new()))
            .collect();
        el(
            "VTF",
            &[],
            vec![el(
                "Engine",
                &[],
                vec![el("TorqueCurve", &[("numVertices", "2")], points)],
            )],
        )
    }

    #[test]
    fn a_later_files_own_curve_stays_and_a_stock_curve_takes_the_records() {
        let plan = Plan::from_record(&serde_json::json!({
            "engine": { "torque_curve": [[0, 100], [9000, 700], [12000, 650]] }
        }));
        assert_eq!(plan.steps.len(), 1, "{:?}", plan.notes);
        let stock = torque(&[("0", "90"), ("12000", "600")]);
        let (kept, left) = yielding(&plan, &torque(&[("0", "95"), ("12000", "640")]), &stock);
        assert_eq!((kept.steps.len(), left), (0, 1));
        let (kept, left) = yielding(&plan, &torque(&[("0.0", "90"), ("12000", "600.0")]), &stock);
        assert_eq!((kept.steps.len(), left), (1, 0));
    }

    fn data_len(res: &Resource) -> usize {
        res.fragments[0].data().unwrap().len()
    }

    #[test]
    fn ninety_four_files_and_twenty_records() {
        let car = |shift: usize| Document {
            root: el(
                "VTF",
                &[],
                (0..20)
                    .map(|s| {
                        let leaves = (0..30)
                            .map(|k| {
                                let v = (k + shift).to_string();
                                el(&format!("Key{k}"), &[("value", v.as_str())], Vec::new())
                            })
                            .collect();
                        el(&format!("Section{s}"), &[], leaves)
                    })
                    .collect(),
            ),
            tail: Vec::new(),
        };
        const SECTIONS: [&str; 5] = ["Chassis", "Engine", "GearBox", "FuelTank", "FuelECU"];
        let named = |shift: usize| {
            let mut doc = car(shift);
            for (s, section) in SECTIONS.iter().enumerate() {
                doc.root.children[s].name = section.as_bytes().to_vec();
            }
            doc
        };
        let maps: Vec<HandlingMap> = (0..20)
            .map(|i| HandlingMap {
                id: format!("t.tune{i}/car"),
                target: Target::Stock("car.erp".into()),
                plan: Plan::from_record(&serde_json::json!({ "edits": (0..10)
                    .map(|k| {
                        let section = ["chassis", "engine", "gearbox", "fuel_tank", "fuel_ecu"][k % 5];
                        serde_json::json!({ "path": format!("{section}.Key{}", (i + k) % 30), "value": i * 100 + k })
                    })
                    .collect::<Vec<_>>() })),
                resources: None,
                base: None,
            })
            .collect();
        let maps: Vec<&HandlingMap> = maps.iter().collect();
        let stock = named(0);
        let data = named(0).to_bytes();
        let res = Resource {
            name: "eaid://p/teams/car/handling/car.vtf".into(),
            kind: swofty_formats::erp::kind("VTF").unwrap(),
            unk: vec![0; 4],
            fragments: vec![Fragment::new(
                *b"temp",
                data.len() as u64,
                0x10,
                STORED,
                data.clone(),
            )],
            hash: [0; 16],
        };
        let packer = Packer::default();
        let began = std::time::Instant::now();
        for _ in 0..94 {
            let done = put_back(&res, &stock, &maps, "t.damage", &|_, _| true, &packer)
                .unwrap()
                .unwrap();
            assert!(data_len(done.resource.as_ref().unwrap()) > 0);
        }
        println!("94 files, 20 records: {} ms", began.elapsed().as_millis());
    }
}
