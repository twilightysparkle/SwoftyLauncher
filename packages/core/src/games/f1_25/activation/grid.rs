use std::collections::BTreeMap;

use md5::{Digest as _, Md5};
use serde_json::{Value as Json, json};
use swofty_formats::gvdb::Gvdb;
use swofty_formats::pkg::{Node, Value};

use crate::content::pkg_edit::{apply_edits, value_text};
use crate::ops::{PLACEMENT_SLOTS, PkgEdit};
use crate::{Error, Result};

pub const GRID_LIST: &str = "entrants.entrant_lists.entrant_list_34";
const KINDS: [(&str, u32); 4] = [("PitGarage", 2), ("F1Garage", 1), ("PitBox", 1), ("GridSlot", 2)];

pub fn grid_size(db: &Gvdb) -> u32 {
    db.instance_count(GRID_LIST, "entrant").map_or(0, |n| n as u32)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Room {
    pub grid_slots: u32,
    pub garages: u32,
    pub pit_boxes: u32,
}

impl Room {
    pub fn holds(&self, cars: u32) -> bool {
        self.grid_slots >= cars && self.garages >= cars.div_ceil(2) && self.pit_boxes >= cars.div_ceil(2)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Extension {
    pub layer: usize,
    pub before: Room,
    pub after: Room,
    /// Warnings about where added placements landed, for the build log.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// The track manifest key that tells the build where the grid slots, garages and pit boxes it adds go.
pub const PLAN_KEY: &str = "grid_extension";

/// A track's own plan for the placements the build adds (manifest key `grid_extension`). Without it the build
/// spaces each added placement from the two before it.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// World offset from grid slot n-2 to grid slot n: one row back.
    #[serde(default)]
    pub grid_step: Option<[f32; 3]>,
    /// World offset from garage n-1 to garage n: one bay on. Its two in-garage spots move by the same.
    #[serde(default)]
    pub garage_step: Option<[f32; 3]>,
    /// World offset from pit box n-1 to pit box n; `garage_step` when left out.
    #[serde(default)]
    pub pit_box_step: Option<[f32; 3]>,
    /// Exact world positions of added placements by name (`GridSlot25`, `F1Garage13`, `PitGarage25`,
    /// `PitBox13`); they win over the steps.
    #[serde(default)]
    pub positions: BTreeMap<String, [f32; 3]>,
    /// A point at the end of the pit lane the garages count towards, such as the pit release line: the build
    /// warns about every added garage, in-garage spot or pit box past it.
    #[serde(default)]
    pub pit_limit: Option<[f32; 3]>,
}

impl Plan {
    /// The plan a track manifest's unknown keys hold, if it has one.
    pub fn of(extra: &BTreeMap<String, Json>) -> Result<Option<Self>> {
        let Some(value) = extra.get(PLAN_KEY) else {
            return Ok(None);
        };
        let plan: Self =
            serde_json::from_value(value.clone()).map_err(|e| Error::Map(format!("{PLAN_KEY}: {e}")))?;
        for name in plan.positions.keys() {
            let ok = !name.contains('$')
                && kind_of(name).is_some_and(|(kind, n)| {
                    (1..=PLACEMENT_SLOTS).contains(&n) && name[kind.len()..] == n.to_string()
                });
            if !ok {
                return Err(Error::Map(format!(
                    "{PLAN_KEY}.positions: {name} is not a GridSlot, F1Garage, PitGarage or PitBox from 1 to {PLACEMENT_SLOTS}"
                )));
            }
        }
        Ok(Some(plan))
    }

    fn step(&self, kind: &str) -> Option<[f32; 3]> {
        match kind {
            "GridSlot" => self.grid_step,
            "PitBox" => self.pit_box_step.or(self.garage_step),
            _ => self.garage_step,
        }
    }

    fn position(&self, kind: &str, n: u32) -> Option<[f32; 3]> {
        self.positions.get(&format!("{kind}{n}")).copied()
    }
}

fn at_of(t: &[f32; 16]) -> [f32; 3] {
    [t[12], t[13], t[14]]
}

/// The note for added garages, in-garage spots and pit boxes past the plan's pit limit, if any are.
fn past_limit(spots: &Spots, before: Room, plan: &Plan, added: &[(&'static str, u32)]) -> Option<String> {
    let limit = plan.pit_limit?;
    let first = spots.get(&("F1Garage", 1)).map(|s| at_of(&s.transform));
    let last = spots
        .get(&("F1Garage", before.garages))
        .map(|s| at_of(&s.transform));
    let way = match (first, last) {
        (Some(a), Some(b)) if before.garages > 1 => [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
        _ => plan.garage_step?,
    };
    let len = way.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !len.is_normal() {
        return None;
    }
    let mut past = Vec::new();
    let mut most = 0f32;
    for &(kind, n) in added {
        if kind == "GridSlot" {
            continue;
        }
        let Some(spot) = spots.get(&(kind, n)) else {
            continue;
        };
        let p = at_of(&spot.transform);
        let d = (0..3).map(|i| (p[i] - limit[i]) * way[i]).sum::<f32>() / len;
        if d > 0.0 {
            past.push(format!("{kind}{n}"));
            most = most.max(d);
        }
    }
    (!past.is_empty()).then(|| {
        format!(
            "{} land(s) up to {most:.1} m past {PLAN_KEY}.pit_limit; a car there may leave the pit lane or be retired",
            past.join(", ")
        )
    })
}

struct Spot {
    layer: usize,
    name: String,
    uid: String,
    transform: [f32; 16],
}

type Spots = BTreeMap<(&'static str, u32), Spot>;

fn wanted(kind: &str, cars: u32) -> u32 {
    match kind {
        "F1Garage" | "PitBox" => cars.div_ceil(2),
        _ => cars,
    }
}

fn kind_of(name: &str) -> Option<(&'static str, u32)> {
    let tail = name.rsplit('$').next()?;
    KINDS.iter().find_map(|(kind, _)| {
        let n = tail.strip_prefix(kind)?;
        let n = n.bytes().all(|b| b.is_ascii_digit()).then_some(n)?;
        Some((*kind, n.parse().ok()?))
    })
}

fn transform(entry: &Node) -> Option<[f32; 16]> {
    let m = entry
        .as_obj()?
        .get("overrides")?
        .as_obj()?
        .get("WorldObject")?
        .as_obj()?
        .get("transform")?
        .as_val()?;
    let Value::Raw(b) = &m.value else {
        return None;
    };
    let mut out = [0f32; 16];
    for (i, v) in out.iter_mut().enumerate() {
        *v = f32::from_le_bytes(b.get(4 * i..4 * i + 4)?.try_into().ok()?);
    }
    Some(out)
}

fn spots(layers: &[Node]) -> Spots {
    let mut out = Spots::new();
    for (layer, root) in layers.iter().enumerate() {
        let entries = root
            .as_obj()
            .and_then(|o| o.get("instances"))
            .and_then(Node::as_arr);
        for entry in entries.into_iter().flat_map(|a| &a.items) {
            let Ok(name) = value_text(entry, "name") else {
                continue;
            };
            let (Some(key), Some(transform), Ok(uid)) =
                (kind_of(&name), transform(entry), value_text(entry, "uniqueid"))
            else {
                continue;
            };
            out.insert(
                key,
                Spot {
                    layer,
                    name,
                    uid,
                    transform,
                },
            );
        }
    }
    out
}

fn top(spots: &Spots, kind: &str) -> u32 {
    spots
        .keys()
        .filter(|(k, _)| *k == kind)
        .map(|(_, n)| *n)
        .max()
        .unwrap_or(0)
}

fn room(spots: &Spots) -> Room {
    Room {
        grid_slots: top(spots, "GridSlot"),
        garages: top(spots, "F1Garage"),
        pit_boxes: top(spots, "PitBox"),
    }
}

fn override_id(entry: &Node, group: &str, field: &str) -> Option<u32> {
    let val = entry
        .as_obj()?
        .get("overrides")?
        .as_obj()?
        .get(group)?
        .as_obj()?
        .get(field)?
        .as_val()?;
    let Value::Raw(b) = &val.value else {
        return None;
    };
    let raw: [u8; 4] = b.as_slice().try_into().ok()?;
    let n = i32::from_le_bytes(raw);
    (n > 0 && n <= 64).then_some(n as u32)
}

fn kind_hint(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    KINDS
        .into_iter()
        .map(|(kind, _)| kind)
        .find(|kind| lower.contains(&kind.to_ascii_lowercase()))
}

fn kind_of_loose(name: &str) -> Option<(&'static str, u32)> {
    if let Some(k) = kind_of(name) {
        return Some(k);
    }
    let tail = name.rsplit('$').next().unwrap_or(name);
    let lower = tail.to_ascii_lowercase();
    for (kind, _) in KINDS {
        let needle = kind.to_ascii_lowercase();
        if let Some(at) = lower.rfind(&needle) {
            let rest = tail[at + needle.len()..].trim_start_matches(['_', ' ', '-']);
            if !rest.is_empty()
                && rest.bytes().all(|b| b.is_ascii_digit())
                && let Ok(n) = rest.parse::<u32>()
                && n > 0
            {
                return Some((kind, n));
            }
        }
    }
    None
}

/// Identifies a placement entry for counting a world's room: accepts stock `$GridSlot1` names,
/// case/separator variants (`GridSlot_1`, `gridslot1`), and custom-named entries that carry
/// `overrides.F1Garage.id` or `overrides.VehPlacement.Id` (as custom Pajko tracks can emit).
fn room_entry(entry: &Node) -> Option<(&'static str, u32)> {
    let name = value_text(entry, "name").ok();
    if let Some(ref n) = name
        && let Some(k) = kind_of_loose(n)
    {
        return Some(k);
    }
    if let Some(id) = override_id(entry, "F1Garage", "id") {
        return Some(("F1Garage", id));
    }
    if let Some(id) = override_id(entry, "VehPlacement", "Id") {
        let hint = name
            .as_deref()
            .and_then(kind_hint)
            .or_else(|| {
                value_text(entry, "overrides.VehPlacement.Type")
                    .ok()
                    .as_deref()
                    .and_then(kind_hint)
            })
            .or_else(|| value_text(entry, "asset").ok().as_deref().and_then(kind_hint))
            .or_else(|| value_text(entry, "template").ok().as_deref().and_then(kind_hint))
            .or_else(|| value_text(entry, "entity").ok().as_deref().and_then(kind_hint));
        if let Some(kind) = hint {
            return Some((kind, id));
        }
    }
    None
}

/// The grid slots, garages and pit boxes the world layers `layers` hold.
pub fn room_of(layers: &[Node]) -> Room {
    let mut out = Room::default();
    for root in layers {
        let entries = root
            .as_obj()
            .and_then(|o| o.get("instances"))
            .and_then(Node::as_arr);
        for entry in entries.into_iter().flat_map(|a| &a.items) {
            let Some((kind, n)) = room_entry(entry) else {
                continue;
            };
            match kind {
                "GridSlot" => out.grid_slots = out.grid_slots.max(n),
                "F1Garage" => out.garages = out.garages.max(n),
                "PitBox" => out.pit_boxes = out.pit_boxes.max(n),
                _ => {}
            }
        }
    }
    out
}

fn uid(code: &str, name: &str) -> String {
    crate::game_folder::baseline::hex(&Md5::digest(format!("grid:{code}:{name}").as_bytes()))
}

pub fn extend(code: &str, layers: &mut [Node], cars: u32, plan: Option<&Plan>) -> Result<Option<Extension>> {
    let mut spots = spots(layers);
    let before = room(&spots);
    if before.holds(cars) {
        return Ok(None);
    }
    for (kind, _) in KINDS {
        let top = wanted(kind, cars);
        if kind != "F1Garage" && top > PLACEMENT_SLOTS {
            return Err(Error::Map(format!(
                "{cars} cars need {kind}{top}, past the {PLACEMENT_SLOTS} {kind} placements the game holds"
            )));
        }
    }
    let last = spots
        .get(&("GridSlot", before.grid_slots))
        .ok_or_else(|| Error::Map("the world has no grid slots".into()))?;
    let layer = last.layer;
    let prefix = last.name[..last.name.rfind('$').map_or(0, |i| i + 1)].to_owned();
    let mut edits = Vec::new();
    let mut added = Vec::new();
    for (kind, step) in KINDS {
        for n in top(&spots, kind) + 1..=wanted(kind, cars) {
            let missing = |m: u32| Error::Map(format!("the world has no {kind}{m} to space {kind}{n} from"));
            let near = |back: u32| {
                n.checked_sub(back)
                    .and_then(|m| spots.get(&(kind, m)))
                    .ok_or_else(|| missing(n.saturating_sub(back)))
            };
            let copied = || {
                spots
                    .iter()
                    .filter(|((k, m), s)| *k == kind && m % step == n % step && s.layer == layer)
                    .map(|(_, s)| s)
                    .next_back()
                    .ok_or_else(|| Error::Map(format!("the grid's layer has no {kind} to copy")))
            };
            let t = match (
                plan.and_then(|p| p.position(kind, n)),
                plan.and_then(|p| p.step(kind)),
            ) {
                (Some(p), _) => {
                    let mut t = match near(step) {
                        Ok(a) => a.transform,
                        Err(_) => copied()?.transform,
                    };
                    t[12..15].copy_from_slice(&p);
                    t
                }
                (None, Some(d)) => {
                    let mut t = near(step)?.transform;
                    for (v, d) in t[12..15].iter_mut().zip(d) {
                        *v += d;
                    }
                    t
                }
                (None, None) => {
                    let (a, b) = (near(step)?, near(2 * step)?);
                    let mut t = a.transform;
                    for ((v, a), b) in t[12..15]
                        .iter_mut()
                        .zip(&a.transform[12..15])
                        .zip(&b.transform[12..15])
                    {
                        *v = 2.0 * a - b;
                    }
                    t
                }
            };
            let src = copied()?.name.clone();
            let name = format!("{prefix}{kind}{n}");
            let id = uid(code, &name);
            let mut set = BTreeMap::from([
                ("uniqueid".to_owned(), Json::from(id.clone())),
                ("overrides.WorldObject.transform".to_owned(), json!(t)),
            ]);
            if kind == "F1Garage" {
                let car = |m: u32| {
                    spots
                        .get(&("PitGarage", m))
                        .map(|s| Json::from(s.uid.clone()))
                        .ok_or_else(|| missing(m))
                };
                set.insert("overrides.F1Garage.id".into(), n.into());
                set.insert("overrides.F1Garage.left car placement".into(), car(2 * n - 1)?);
                set.insert("overrides.F1Garage.right car placement".into(), car(2 * n)?);
            } else {
                set.insert("overrides.VehPlacement.Id".into(), n.into());
            }
            edits.push(PkgEdit::CloneEntry {
                at: "instances".into(),
                from: None,
                src: format!("[name={src}]"),
                name: name.clone(),
                set,
            });
            spots.insert(
                (kind, n),
                Spot {
                    layer,
                    name,
                    uid: id,
                    transform: t,
                },
            );
            added.push((kind, n));
        }
    }
    apply_edits(&mut layers[layer], &edits, &|_| None)?;
    let notes = plan
        .and_then(|p| past_limit(&spots, before, p, &added))
        .into_iter()
        .collect();
    Ok(Some(Extension {
        layer,
        before,
        after: room(&spots),
        notes,
    }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use swofty_formats::pkg::{Arr, Obj, Pkg, Val};

    fn entry(name: &str, at: [f32; 3], fields: Vec<(&str, Val)>) -> Node {
        let mut m = [0f32; 16];
        m[0] = 1.0;
        m[5] = 1.0;
        m[10] = 1.0;
        m[12..15].copy_from_slice(&at);
        m[15] = 1.0;
        let m: Vec<u8> = m.iter().flat_map(|f| f.to_le_bytes()).collect();
        let group = if name.contains("$F1Garage") {
            "F1Garage"
        } else {
            "VehPlacement"
        };
        let fields = fields
            .into_iter()
            .map(|(k, v)| (Val::str(k), Node::Val(v)))
            .collect();
        Node::Obj(Obj::new(vec![
            (Val::str("name"), Node::Val(Val::str(name))),
            (
                Val::str("overrides"),
                Node::Obj(Obj::new(vec![
                    (Val::str(group), Node::Obj(Obj::new(fields))),
                    (
                        Val::str("WorldObject"),
                        Node::Obj(Obj::new(vec![(
                            Val::str("transform"),
                            Node::Val(Val::raw(*b"mat4", m)),
                        )])),
                    ),
                ])),
            ),
            (
                Val::str("uniqueid"),
                Node::Val(Val::raw(*b"woid", Md5::digest(name.as_bytes()).to_vec())),
            ),
        ]))
    }

    fn placement(prefix: &str, kind: &str, n: u32, at: [f32; 3]) -> Node {
        entry(&format!("{prefix}${kind}{n}"), at, vec![("Id", Val::u32(n))])
    }

    fn garage(prefix: &str, n: u32, x: f32) -> Node {
        let woid = |m: u32| {
            Val::raw(
                *b"woid",
                Md5::digest(format!("{prefix}$PitGarage{m}").as_bytes()).to_vec(),
            )
        };
        entry(
            &format!("{prefix}$F1Garage{n}"),
            [x, 0.0, 10.0],
            vec![
                ("id", Val::raw(*b"si32", (n as i32).to_le_bytes())),
                ("left car placement", woid(2 * n - 1)),
                ("right car placement", woid(2 * n)),
            ],
        )
    }

    fn layer(entries: Vec<Node>) -> Node {
        Node::Obj(Obj::new(vec![(
            Val::str("instances"),
            Node::Arr(Arr::new(entries)),
        )]))
    }

    pub(crate) fn world() -> Vec<Node> {
        let base = "VehiclePlacement";
        let mut common = Vec::new();
        for n in 1..=22 {
            let row = ((n - 1) / 2) as f32;
            let side = if n % 2 == 1 { 0.0 } else { 6.0 };
            common.push(placement(base, "GridSlot", n, [side, 0.0, -8.0 * row]));
        }
        for g in 1..=11 {
            let x = 15.0 * g as f32;
            common.push(placement(base, "PitGarage", 2 * g - 1, [x - 3.0, 0.0, 12.0]));
            common.push(placement(base, "PitGarage", 2 * g, [x + 3.0, 0.0, 12.0]));
            common.push(garage(base, g, x));
            common.push(placement(base, "PitBox", g, [x, 0.0, 4.0]));
        }
        let top = "vehicles_current_myteam";
        let myteam = vec![
            placement(top, "GridSlot", 23, [0.0, 0.0, -88.0]),
            placement(top, "GridSlot", 24, [6.0, 0.0, -88.0]),
            placement(top, "PitGarage", 23, [177.0, 0.0, 12.0]),
            placement(top, "PitGarage", 24, [183.0, 0.0, 12.0]),
            garage(top, 12, 180.0),
            placement(top, "PitBox", 12, [180.0, 0.0, 4.0]),
        ];
        vec![layer(common), layer(myteam)]
    }

    fn at(layers: &[Node], name: &str) -> [f32; 3] {
        let t = spots(layers)
            .into_values()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("{name}"))
            .transform;
        [t[12], t[13], t[14]]
    }

    #[test]
    fn measures_a_world_across_its_layers() {
        let room = room(&spots(&world()));
        assert_eq!(
            room,
            Room {
                grid_slots: 24,
                garages: 12,
                pit_boxes: 12
            }
        );
        assert!(room.holds(24));
        assert!(!room.holds(26));
    }

    #[test]
    fn leaves_a_world_with_room_alone() {
        let mut layers = world();
        assert_eq!(extend("map", &mut layers, 24, None).unwrap(), None);
        assert_eq!(extend("map", &mut layers, 22, None).unwrap(), None);
    }

    #[test]
    fn adds_slots_garages_and_boxes_one_row_and_bay_on() {
        let mut layers = world();
        let ext = extend("map", &mut layers, 28, None).unwrap().unwrap();
        assert_eq!(ext.layer, 1);
        assert!(ext.notes.is_empty());
        assert_eq!(
            ext.after,
            Room {
                grid_slots: 28,
                garages: 14,
                pit_boxes: 14
            }
        );
        let p = "vehicles_current_myteam$";
        assert_eq!(at(&layers, &format!("{p}GridSlot25")), [0.0, 0.0, -96.0]);
        assert_eq!(at(&layers, &format!("{p}GridSlot28")), [6.0, 0.0, -104.0]);
        assert_eq!(at(&layers, &format!("{p}F1Garage14")), [210.0, 0.0, 10.0]);
        assert_eq!(at(&layers, &format!("{p}PitGarage25")), [192.0, 0.0, 12.0]);
        assert_eq!(at(&layers, &format!("{p}PitGarage28")), [213.0, 0.0, 12.0]);
        assert_eq!(at(&layers, &format!("{p}PitBox13")), [195.0, 0.0, 4.0]);
        let mut pkg = Pkg {
            name: *b"INST",
            root: layers.remove(1),
            vca: Vec::new(),
            layout: None,
        };
        let bytes = pkg.to_bytes().unwrap();
        pkg = Pkg::parse(&bytes).unwrap();
        let g = |path: &str| value_text(&pkg.root, &format!("instances[name={p}F1Garage13].{path}")).unwrap();
        let slot =
            |m: u32| value_text(&pkg.root, &format!("instances[name={p}PitGarage{m}].uniqueid")).unwrap();
        assert_eq!(g("overrides.F1Garage.id"), "0d000000");
        assert_eq!(g("overrides.F1Garage.left car placement"), slot(25));
        assert_eq!(g("overrides.F1Garage.right car placement"), slot(26));
        assert_eq!(g("uniqueid"), uid("map", &format!("{p}F1Garage13")));
        assert_eq!(
            value_text(
                &pkg.root,
                &format!("instances[name={p}GridSlot27].overrides.VehPlacement.Id")
            )
            .unwrap(),
            "1b000000"
        );
    }

    fn ids(layers: &[Node], kind: &str) -> Vec<u32> {
        spots(layers)
            .into_keys()
            .filter(|(k, _)| *k == kind)
            .map(|(_, n)| n)
            .collect()
    }

    #[test]
    fn fills_every_placement_slot_and_no_more() {
        let mut layers = world();
        let ext = extend("map", &mut layers, PLACEMENT_SLOTS, None)
            .unwrap()
            .unwrap();
        assert_eq!(
            ext.after,
            Room {
                grid_slots: 32,
                garages: 16,
                pit_boxes: 16
            }
        );
        for kind in ["GridSlot", "PitGarage", "PitBox"] {
            assert!(
                ids(&layers, kind)
                    .iter()
                    .all(|&n| (1..=PLACEMENT_SLOTS).contains(&n)),
                "{kind}"
            );
        }
        let p = "vehicles_current_myteam$";
        let id = |name: &str| {
            value_text(
                &layers[1],
                &format!("instances[name={p}{name}].overrides.VehPlacement.Id"),
            )
            .unwrap()
        };
        assert_eq!(id("GridSlot32"), "20000000");
        assert_eq!(id("PitGarage32"), "20000000");
        assert_eq!(id("PitBox16"), "10000000");
    }

    #[test]
    fn refuses_more_cars_than_the_game_has_placement_slots() {
        for cars in [PLACEMENT_SLOTS + 1, 40, 64, u32::MAX] {
            let mut layers = world();
            let before = spots(&layers).len();
            let err = extend("map", &mut layers, cars, None).unwrap_err().to_string();
            assert!(
                err.contains("past the 32 PitGarage placements the game holds"),
                "{cars}: {err}"
            );
            assert_eq!(spots(&layers).len(), before, "{cars} cars wrote no entry");
        }
        let mut layers = world();
        extend("map", &mut layers, 28, None).unwrap().unwrap();
        assert!(extend("map", &mut layers, PLACEMENT_SLOTS + 1, None).is_err());
        assert_eq!(ids(&layers, "GridSlot").into_iter().max(), Some(28));
    }

    #[test]
    fn an_added_placement_keeps_the_group_of_the_entry_it_copies() {
        let grouped = |kind: &str, n: u32, at: [f32; 3]| {
            entry(
                &format!("v${kind}{n}"),
                at,
                vec![("Id", Val::u32(n)), ("group", Val::str(format!("{kind} group")))],
            )
        };
        let mut entries = Vec::new();
        for n in 1..=4 {
            entries.push(grouped(
                "GridSlot",
                n,
                [6.0 * (n % 2) as f32, 0.0, -8.0 * ((n - 1) / 2) as f32],
            ));
            entries.push(grouped("PitGarage", n, [6.0 * n as f32, 0.0, 12.0]));
        }
        for g in 1..=2 {
            entries.push(garage("v", g, 12.0 * g as f32));
            entries.push(grouped("PitBox", g, [12.0 * g as f32, 0.0, 4.0]));
        }
        let mut layers = vec![layer(entries)];
        extend("map", &mut layers, 8, None).unwrap().unwrap();
        let group = |name: &str| {
            value_text(
                &layers[0],
                &format!("instances[name=v${name}].overrides.VehPlacement.group"),
            )
        };
        for (kind, added) in [("GridSlot", 8), ("PitGarage", 8), ("PitBox", 4)] {
            for n in 1..=added {
                assert_eq!(
                    group(&format!("{kind}{n}")).unwrap(),
                    group(&format!("{kind}1")).unwrap(),
                    "{kind}{n}"
                );
            }
        }
        assert_ne!(group("GridSlot8").unwrap(), group("PitGarage8").unwrap());
    }

    fn plan(json: Json) -> Plan {
        Plan::of(&BTreeMap::from([(PLAN_KEY.to_owned(), json)]))
            .unwrap()
            .unwrap()
    }

    #[test]
    fn a_plan_steps_and_places_what_it_names() {
        let mut layers = world();
        let plan = plan(json!({
            "grid_step": [0.0, 0.0, -10.0],
            "garage_step": [20.0, 0.0, 0.0],
            "positions": { "GridSlot26": [1.0, 2.0, 3.0] }
        }));
        let ext = extend("map", &mut layers, 28, Some(&plan)).unwrap().unwrap();
        assert!(ext.notes.is_empty());
        let p = "vehicles_current_myteam$";
        assert_eq!(at(&layers, &format!("{p}GridSlot25")), [0.0, 0.0, -98.0]);
        assert_eq!(at(&layers, &format!("{p}GridSlot26")), [1.0, 2.0, 3.0]);
        assert_eq!(at(&layers, &format!("{p}GridSlot28")), [1.0, 2.0, -7.0]);
        assert_eq!(at(&layers, &format!("{p}F1Garage13")), [200.0, 0.0, 10.0]);
        assert_eq!(at(&layers, &format!("{p}F1Garage14")), [220.0, 0.0, 10.0]);
        assert_eq!(at(&layers, &format!("{p}PitGarage25")), [197.0, 0.0, 12.0]);
        assert_eq!(at(&layers, &format!("{p}PitGarage28")), [223.0, 0.0, 12.0]);
        assert_eq!(at(&layers, &format!("{p}PitBox14")), [220.0, 0.0, 4.0]);
    }

    #[test]
    fn a_plan_spaces_a_world_with_one_row_and_bay() {
        let entries = vec![
            placement("v", "GridSlot", 1, [0.0, 0.0, 0.0]),
            placement("v", "GridSlot", 2, [6.0, 0.0, 0.0]),
            placement("v", "PitGarage", 1, [12.0, 0.0, 12.0]),
            placement("v", "PitGarage", 2, [18.0, 0.0, 12.0]),
            garage("v", 1, 15.0),
            placement("v", "PitBox", 1, [15.0, 0.0, 4.0]),
        ];
        let mut layers = vec![layer(entries.clone())];
        assert!(extend("map", &mut layers, 4, None).is_err());
        let mut layers = vec![layer(entries)];
        let plan = plan(json!({
            "grid_step": [0.0, 0.0, -8.0],
            "garage_step": [15.0, 0.0, 0.0],
            "pit_box_step": [15.0, 0.0, 1.0]
        }));
        let ext = extend("map", &mut layers, 4, Some(&plan)).unwrap().unwrap();
        assert_eq!(
            ext.after,
            Room {
                grid_slots: 4,
                garages: 2,
                pit_boxes: 2
            }
        );
        assert_eq!(at(&layers, "v$GridSlot4"), [6.0, 0.0, -8.0]);
        assert_eq!(at(&layers, "v$F1Garage2"), [30.0, 0.0, 10.0]);
        assert_eq!(at(&layers, "v$PitGarage3"), [27.0, 0.0, 12.0]);
        assert_eq!(at(&layers, "v$PitBox2"), [30.0, 0.0, 5.0]);
    }

    #[test]
    fn a_pit_limit_names_the_added_spots_past_it() {
        let mut guessed = world();
        let mut layers = world();
        let near = plan(json!({ "pit_limit": [195.0, 0.0, 0.0] }));
        extend("map", &mut guessed, 28, None).unwrap().unwrap();
        let ext = extend("map", &mut layers, 28, Some(&near)).unwrap().unwrap();
        let places = |l: &[Node]| {
            spots(l)
                .into_values()
                .map(|s| (s.name, s.transform))
                .collect::<Vec<_>>()
        };
        assert_eq!(places(&layers), places(&guessed), "a pit limit moves nothing");
        assert_eq!(
            ext.notes,
            [format!(
                "PitGarage26, PitGarage27, PitGarage28, F1Garage14, PitBox14 land(s) up to 18.0 m past \
                 {PLAN_KEY}.pit_limit; a car there may leave the pit lane or be retired"
            )]
        );
        let mut layers = world();
        let far = plan(json!({ "pit_limit": [500.0, 0.0, 0.0] }));
        assert!(
            extend("map", &mut layers, 28, Some(&far))
                .unwrap()
                .unwrap()
                .notes
                .is_empty()
        );
    }

    #[test]
    fn a_plan_is_read_only_from_its_key_and_checked() {
        assert_eq!(Plan::of(&BTreeMap::new()).unwrap(), None);
        for bad in [
            json!({ "positions": { "GridSlot0": [0.0, 0.0, 0.0] } }),
            json!({ "positions": { "GridSlot025": [0.0, 0.0, 0.0] } }),
            json!({ "positions": { "GridSlot33": [0.0, 0.0, 0.0] } }),
            json!({ "positions": { "Garage3": [0.0, 0.0, 0.0] } }),
            json!({ "positions": { "x$PitBox3": [0.0, 0.0, 0.0] } }),
            json!({ "grid_step": [0.0, 0.0] }),
            json!({ "gridstep": [0.0, 0.0, -8.0] }),
        ] {
            let extra = BTreeMap::from([(PLAN_KEY.to_owned(), bad.clone())]);
            let err = Plan::of(&extra).unwrap_err().to_string();
            assert!(err.contains(PLAN_KEY), "{bad}: {err}");
        }
        assert_eq!(plan(json!({})), Plan::default());
    }

    #[test]
    fn refuses_a_world_it_cannot_space() {
        let mut layers = vec![layer(vec![placement("v", "GridSlot", 1, [0.0; 3])])];
        assert!(extend("map", &mut layers, 4, None).is_err());
    }

    #[test]
    fn room_of_counts_loose_names_and_override_ids_without_transform() {
        let bare = |name: &str, group: &str, key: &str, id: u32, asset: Option<&str>| {
            let mut fields = vec![
                (Val::str("name"), Node::Val(Val::str(name))),
                (
                    Val::str("overrides"),
                    Node::Obj(Obj::new(vec![(
                        Val::str(group),
                        Node::Obj(Obj::new(vec![(Val::str(key), Node::Val(Val::u32(id)))])),
                    )])),
                ),
            ];
            if let Some(a) = asset {
                fields.push((Val::str("asset"), Node::Val(Val::str(a))));
            }
            Node::Obj(Obj::new(fields))
        };
        let entries = vec![
            bare("valencia_gridslot_20", "VehPlacement", "Id", 20, None),
            bare("custom_garage_a", "F1Garage", "id", 10, None),
            bare(
                "custom_box_a",
                "VehPlacement",
                "Id",
                10,
                Some("eaid://common/PitBox.entity"),
            ),
        ];
        assert_eq!(
            room_of(&[layer(entries)]),
            Room {
                grid_slots: 20,
                garages: 10,
                pit_boxes: 10,
            }
        );
    }
}
