//! Engine limits an added track's data can break without the build failing: each check returns the warning
//! the build prints, so the track's maker learns of it before the game misbehaves. A track that fits gets none.

use std::collections::BTreeMap;

use swofty_formats::bxml::{Document, Element};
use swofty_formats::gvdb::Gvdb;

use super::ailine::WAYPOINT_TYPES;
use crate::content::track_package::TrackPackage;

/// The most waypoints the game's AI gate reader takes per gate: one of each type, ids 0 to 8 in order.
const MAX_WAYPOINTS: usize = WAYPOINT_TYPES.len();
/// The marshal light zones the game copies into its UDP session data; more overwrite the fields after them.
pub const MAX_MARSHAL_ZONES: usize = 21;
const FEWEST_WAYPOINTS: usize = 5;
const MARSHAL_ZONE: &[u8] = b"marshal_light_zone";
/// A track this many times its base track's lap length gets the hints that the base's values don't fit it.
const LONG_LAP: f32 = 1.5;
/// The harvest limit hint: the larger of 7.5 MJ and 1.69 MJ per km of lap, in joules.
const HARVEST_FLOOR: f64 = 7.5e6;
const HARVEST_PER_KM: f64 = 1.69e6;
/// How far below the hint a manifest's value may be before the build says so (manifests round to 10 kJ).
const HARVEST_SLACK: f64 = 10_000.0;

fn num<T: std::str::FromStr>(e: &Element, key: &[u8]) -> Option<T> {
    std::str::from_utf8(e.attr(key)?).ok()?.trim().parse().ok()
}

/// The first waypoint rule a gate breaks: more than nine waypoints, an id past 8, ids out of order or a type the
/// game has no lane for.
fn gate_defect(gate: &Element) -> Option<String> {
    let id = gate.attr(b"id").map_or_else(
        || "without an id".to_owned(),
        |v| String::from_utf8_lossy(v).into_owned(),
    );
    let waypoints: Vec<&Element> = gate
        .child(b"waypoints")
        .into_iter()
        .flat_map(|w| w.children_named(b"waypoint"))
        .collect();
    if waypoints.len() > MAX_WAYPOINTS {
        return Some(format!("gate {id} has {} waypoints", waypoints.len()));
    }
    let mut last: Option<i64> = None;
    for w in waypoints {
        if let Some(kind) = w.attr(b"type")
            && !WAYPOINT_TYPES.iter().any(|t| t.as_bytes() == kind)
        {
            return Some(format!(
                "gate {id} has a waypoint of type \"{}\"",
                String::from_utf8_lossy(kind)
            ));
        }
        let Some(n) = num::<i64>(w, b"id") else {
            continue;
        };
        if !(0..MAX_WAYPOINTS as i64).contains(&n) {
            return Some(format!("gate {id} has a waypoint with id {n}"));
        }
        if let Some(before) = last.filter(|&b| n <= b) {
            return Some(format!("gate {id} lists waypoint {n} after waypoint {before}"));
        }
        last = Some(n);
    }
    None
}

/// The gates of an AI racing line whose waypoints the game's AI gate reader refuses, one line each.
pub fn waypoint_defects(doc: &Document) -> Vec<String> {
    doc.root
        .child(b"gates")
        .into_iter()
        .flat_map(|g| g.children_named(b"gate"))
        .filter_map(gate_defect)
        .collect()
}

pub fn waypoint_message(who: &str, defects: &[String]) -> String {
    let more = match defects.len().saturating_sub(1) {
        0 => String::new(),
        1 => " (and 1 more gate)".to_owned(),
        n => format!(" (and {n} more gates)"),
    };
    format!(
        "{who}'s AI racing line has more waypoints than F1 25 reads: {}{more}. The game reads at most {MAX_WAYPOINTS} \
         waypoints per gate, one of each type from left_racing_limit to right_run_off, with ids 0 to 8 in that order, \
         and stops loading the AI data at a gate with others, so a session on {who} can crash as it loads. Ask the \
         track's author to fix it.",
        defects.first().map_or("", String::as_str)
    )
}

pub fn short_gates(doc: &Document) -> Vec<String> {
    doc.root
        .child(b"gates")
        .into_iter()
        .flat_map(|g| g.children_named(b"gate"))
        .filter_map(|gate| {
            let count = gate
                .child(b"waypoints")
                .map_or(0, |w| w.children_named(b"waypoint").count());
            let id = gate.attr(b"id").map_or_else(
                || "without an id".to_owned(),
                |v| String::from_utf8_lossy(v).into_owned(),
            );
            (count < FEWEST_WAYPOINTS).then(|| format!("gate {id} has {count}"))
        })
        .collect()
}

pub fn short_gates_message(who: &str, short: &[String]) -> String {
    let more = match short.len().saturating_sub(1) {
        0 => String::new(),
        1 => " (and 1 more gate)".to_owned(),
        n => format!(" (and {n} more gates)"),
    };
    format!(
        "{who}'s AI racing line has gates with fewer than {FEWEST_WAYPOINTS} waypoints: {}{more}. F1 25 fills in \
         missing waypoints only after the first {FEWEST_WAYPOINTS}, so a session on {who} can hang or crash as it \
         loads. Ask the track's author to fix it.",
        short.first().map_or("", String::as_str)
    )
}

fn position(gate: &Element) -> Option<[f32; 3]> {
    let p = gate.child(b"position")?;
    Some([num(p, b"x")?, num(p, b"y")?, num(p, b"z")?])
}

/// The lap length in metres along the gates of the AI racing line's first `track` route, or `None` when the line
/// has no such route or a gate on it has no position.
pub fn lap_metres(doc: &Document) -> Option<f32> {
    let root = &doc.root;
    let mut at = BTreeMap::new();
    for g in root.child(b"gates")?.children_named(b"gate") {
        if let (Some(id), Some(p)) = (num::<u32>(g, b"id"), position(g)) {
            at.insert(id, p);
        }
    }
    let mut links = BTreeMap::new();
    for l in root.child(b"links")?.children_named(b"link") {
        links.insert(
            num::<u32>(l, b"id")?,
            (num::<u32>(l, b"from_gate")?, num::<u32>(l, b"to_gate")?),
        );
    }
    let route = root
        .child(b"routes")?
        .children_named(b"route")
        .find(|r| r.attr(b"type") == Some(b"track".as_slice()))?;
    let (from, to) = (num::<u32>(route, b"from_link")?, num::<u32>(route, b"to_link")?);
    let mut gates = vec![links.get(&from)?.0];
    for id in from..=to {
        gates.push(links.get(&id)?.1);
    }
    let points = gates
        .iter()
        .map(|g| at.get(g).copied())
        .collect::<Option<Vec<_>>>()?;
    let metres: f32 = points
        .windows(2)
        .map(|w| {
            let d: f32 = (0..3).map(|i| (w[1][i] - w[0][i]).powi(2)).sum();
            d.sqrt()
        })
        .sum();
    (metres > 0.0).then_some(metres)
}

/// How many `marshal_light_zone` elements a track markup holds: a `MarkupElement` whose attribute list has an
/// `Attribute` of that `Type`.
pub fn marshal_zones(doc: &Document) -> usize {
    fn is_zone(e: &Element) -> bool {
        e.children_named(b"Attributes")
            .flat_map(|a| a.children_named(b"Attribute"))
            .any(|a| a.attr(b"Type") == Some(MARSHAL_ZONE))
    }
    fn count(e: &Element) -> usize {
        match e.name.as_slice() {
            b"MarkupElement" => usize::from(is_zone(e)),
            _ => e.children.iter().map(count).sum(),
        }
    }
    count(&doc.root)
}

pub fn marshal_message(who: &str, zones: usize) -> String {
    format!(
        "{who} has {zones} marshal light zones (marshal_light_zone in its track markup), and F1 25 copies them all \
         into a list of {MAX_MARSHAL_ZONES} in its UDP telemetry session data, so the zones past \
         {MAX_MARSHAL_ZONES} overwrite the session fields after that list. Ask the track's author to merge neighbouring \
         zones into {MAX_MARSHAL_ZONES} or fewer."
    )
}

/// Each track row's lap length in metres (`length_metres`), by track code.
pub fn track_lengths(db: &Gvdb) -> BTreeMap<String, f32> {
    (0..db.instance_count("tracks", "Track").unwrap_or(0))
        .filter_map(|i| {
            let code = db.get_text(&format!("tracks.Track_{i}._metadata_"))?;
            let metres = db
                .get_text(&format!("tracks.Track_{i}.length_metres"))?
                .trim()
                .parse::<f32>()
                .ok()?;
            Some((code.trim().to_owned(), metres))
        })
        .filter(|(code, metres)| !code.is_empty() && *metres > 0.0)
        .collect()
}

fn joules(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// The base track a value of the new track is cloned from, with its lap length, when the track's lap is
/// [`LONG_LAP`] times that length or more.
fn longer_than<'a>(
    base: Option<&'a str>,
    lap: f32,
    lengths: &BTreeMap<String, f32>,
) -> Option<(&'a str, f32)> {
    let base = base?;
    let metres = *lengths.get(base)?;
    (lap >= metres * LONG_LAP).then_some((base, metres))
}

/// The hints for values a track's manifest leaves at its base track's although its lap is much longer, or sets
/// lower than the project rule of thumb for its lap: its ERS harvest limit and its AI difficulty lap times.
pub fn manifest_hints(pkg: &TrackPackage, lap: f32, lengths: &BTreeMap<String, f32>) -> Vec<String> {
    let who = pkg.display_name();
    let km = lap / 1000.0;
    let mut out = Vec::new();
    let target = HARVEST_FLOOR.max(HARVEST_PER_KM * f64::from(km));
    let rule = "A rule of thumb, not a game limit: a lap needs about 1.69 MJ of harvest per km, and never less than \
                7.5 MJ";
    match pkg.ers.get("HarvestLimitMGUK").and_then(joules) {
        Some(set) if set + HARVEST_SLACK < target => out.push(format!(
            "{who}'s lap is {km:.2} km and its manifest's ers.HarvestLimitMGUK is {:.2} MJ, less than this lap \
             needs. {rule}; set it to {:.2} MJ or more.",
            set / 1e6,
            target / 1e6
        )),
        Some(_) => {}
        None => {
            if let Some((base, metres)) = longer_than(pkg.activation.base_track(), lap, lengths) {
                out.push(format!(
                    "{who}'s lap is {km:.2} km, {:.1} times {base}'s {:.2} km, and its manifest sets no \
                     ers.HarvestLimitMGUK, so the cars keep {base}'s harvest limit. {rule}; set it to {:.2} MJ or \
                     more.",
                    lap / metres,
                    metres / 1000.0,
                    target / 1e6
                ));
            }
        }
    }
    let row_from = pkg
        .activation
        .copy_slot
        .as_deref()
        .or(pkg.activation.copy_from_track.as_deref());
    let times_set = pkg.activation.track_overrides.iter().any(|o| {
        o.path
            .strip_prefix("ai_track_difficulties.")
            .is_some_and(|rest| rest.ends_with(".time"))
    });
    if !times_set && let Some((base, metres)) = longer_than(row_from, lap, lengths) {
        out.push(format!(
            "{who}'s lap is {km:.2} km, {:.1} times {base}'s {:.2} km, but its manifest's track_overrides set no \
             ai_track_difficulties times, so the AI difficulty levels are matched to {base}'s lap times. Set \
             ai_track_difficulties.<vehicle package>.time in track_overrides to this track's lap times.",
            lap / metres,
            metres / 1000.0
        ));
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::activation::ailine::tests::aispline;
    use crate::content::track_package::Override;
    use swofty_formats::bxml::Kind;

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

    fn gate_mut(doc: &mut Document, n: usize) -> &mut Element {
        doc.root
            .child_mut(b"gates")
            .unwrap()
            .children
            .iter_mut()
            .filter(|c| c.kind == Kind::Element)
            .nth(n)
            .unwrap()
    }

    fn waypoints_mut(doc: &mut Document, n: usize) -> &mut Vec<Element> {
        &mut gate_mut(doc, n).child_mut(b"waypoints").unwrap().children
    }

    #[test]
    fn a_line_with_nine_or_seven_waypoints_per_gate_passes() {
        for n in [9, 7] {
            assert!(waypoint_defects(&aispline(|_| (-4.1, 3.0), n)).is_empty());
        }
    }

    #[test]
    fn a_gate_with_fewer_than_five_waypoints_is_warned_about() {
        assert!(short_gates(&aispline(|_| (-4.1, 3.0), 5)).is_empty());
        let mut doc = aispline(|_| (-4.1, 3.0), 9);
        waypoints_mut(&mut doc, 3).truncate(4);
        waypoints_mut(&mut doc, 6).clear();
        let short = short_gates(&doc);
        assert_eq!(short, ["gate 3 has 4", "gate 6 has 0"]);
        assert_eq!(
            short_gates_message("Test Ring", &short),
            "Test Ring's AI racing line has gates with fewer than 5 waypoints: gate 3 has 4 (and 1 more gate). F1 25 \
             fills in missing waypoints only after the first 5, so a session on Test Ring can hang or crash as it \
             loads. Ask the track's author to fix it."
        );
    }

    #[test]
    fn a_tenth_waypoint_is_named() {
        let mut doc = aispline(|_| (-4.1, 3.0), 9);
        let extra = el(
            "waypoint",
            &[("id", "9"), ("type", "racing_line"), ("length", "0")],
            Vec::new(),
        );
        waypoints_mut(&mut doc, 3).push(extra);
        let defects = waypoint_defects(&doc);
        assert_eq!(defects, ["gate 3 has 10 waypoints"]);
        assert_eq!(
            waypoint_message("Test Ring", &defects),
            "Test Ring's AI racing line has more waypoints than F1 25 reads: gate 3 has 10 waypoints. The game reads \
             at most 9 waypoints per gate, one of each type from left_racing_limit to right_run_off, with ids 0 to 8 \
             in that order, and stops loading the AI data at a gate with others, so a session on Test Ring can crash \
             as it loads. Ask the track's author to fix it."
        );
    }

    #[test]
    fn an_id_past_8_an_unknown_type_and_ids_out_of_order_are_named() {
        let mut doc = aispline(|_| (-4.1, 3.0), 9);
        waypoints_mut(&mut doc, 1)[8].set_attr(b"id", b"12");
        waypoints_mut(&mut doc, 2)[4].set_attr(b"type", b"centre_line");
        waypoints_mut(&mut doc, 5).swap(2, 3);
        let defects = waypoint_defects(&doc);
        assert_eq!(
            defects,
            [
                "gate 1 has a waypoint with id 12",
                "gate 2 has a waypoint of type \"centre_line\"",
                "gate 5 lists waypoint 2 after waypoint 3",
            ]
        );
        assert!(
            waypoint_message("Test Ring", &defects)
                .contains("gate 1 has a waypoint with id 12 (and 2 more gates)")
        );
    }

    // The fixture's lap: gate i at x = 25 i for gates 0 to 39, so the route 39 -> 0 -> 1 ... -> 39 runs 975 m back
    // to gate 0 and 975 m out again.
    pub(crate) fn laid_out() -> Document {
        let mut doc = aispline(|_| (-4.1, 3.0), 9);
        for i in 0..52 {
            let x = (25 * i).to_string();
            let p = gate_mut(&mut doc, i).child_mut(b"position").unwrap();
            p.set_attr(b"x", x.as_bytes());
        }
        doc
    }

    #[test]
    fn the_lap_runs_along_the_track_route_only() {
        assert_eq!(lap_metres(&laid_out()), Some(1950.0));
        // Every gate at the origin: no length to report.
        assert_eq!(lap_metres(&aispline(|_| (-4.1, 3.0), 9)), None);
    }

    pub(crate) fn markup(types: &[&str]) -> Document {
        let elements = types
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let name = format!("zone_{i}");
                el(
                    "MarkupElement",
                    &[
                        ("Name", name.as_str()),
                        ("SplineName", "maintrack"),
                        ("Start", "0"),
                        ("End", "0.1"),
                    ],
                    vec![el(
                        "Attributes",
                        &[],
                        vec![el("Attribute", &[("Type", *t)], Vec::new())],
                    )],
                )
            })
            .collect();
        Document {
            root: el("TrackMarkup", &[], vec![el("MarkupList", &[], elements)]),
            tail: Vec::new(),
        }
    }

    #[test]
    fn marshal_zones_are_counted_by_their_type() {
        let mut types = vec!["marshal_light_zone"; 22];
        types.extend(["drs_act", "x_mode", "sector"]);
        let doc = markup(&types);
        assert_eq!(marshal_zones(&doc), 22);
        assert_eq!(marshal_zones(&Document::parse(&doc.to_bytes()).unwrap()), 22);
        assert_eq!(marshal_zones(&markup(&["marshal_light_zone"; 21])), 21);
        assert_eq!(
            marshal_message("Test Ring", 22),
            "Test Ring has 22 marshal light zones (marshal_light_zone in its track markup), and F1 25 copies them \
             all into a list of 21 in its UDP telemetry session data, so the zones past 21 overwrite the session \
             fields after that list. Ask the track's author to merge neighbouring zones into 21 or fewer."
        );
    }

    fn package(ers: Option<serde_json::Value>, times: bool) -> TrackPackage {
        let mut pkg: TrackPackage = serde_json::from_value(serde_json::json!({
            "track_code": "testring",
            "track_name": "Test Ring",
            "erp": "testring.erp",
            "activation": { "copy_from_track": "imola", "copy_slot": "bahrain" }
        }))
        .unwrap();
        if let Some(v) = ers {
            pkg.ers.insert("HarvestLimitMGUK".into(), v);
        }
        if times {
            pkg.activation.track_overrides.push(Override {
                path: "ai_track_difficulties.f1_2025_vehicle_package.time".into(),
                value: "380.5".into(),
                datasets: Vec::new(),
            });
        }
        pkg
    }

    fn lengths() -> BTreeMap<String, f32> {
        BTreeMap::from([("imola".to_owned(), 4909.0), ("bahrain".to_owned(), 5412.0)])
    }

    #[test]
    fn a_track_that_fits_gets_no_hint() {
        let pkg = package(Some(serde_json::json!(9_200_000)), false);
        assert!(manifest_hints(&pkg, 5300.0, &lengths()).is_empty());
        // 7.5 MJ is the floor for a short lap; a value 10 kJ under the rule passes.
        let pkg = package(Some(serde_json::json!("7500000")), false);
        assert!(manifest_hints(&pkg, 3000.0, &lengths()).is_empty());
        let pkg = package(Some(serde_json::json!(8_440_000)), false);
        assert!(manifest_hints(&pkg, 5000.0, &lengths()).is_empty());
        // No harvest limit and no times at a lap like the base's: the base's values fit.
        assert!(manifest_hints(&package(None, false), 5600.0, &lengths()).is_empty());
    }

    #[test]
    fn a_low_harvest_limit_gets_a_hint() {
        let pkg = package(Some(serde_json::json!(7_500_000)), false);
        assert_eq!(
            manifest_hints(&pkg, 5300.0, &lengths()),
            [
                "Test Ring's lap is 5.30 km and its manifest's ers.HarvestLimitMGUK is 7.50 MJ, less than this lap \
              needs. A rule of thumb, not a game limit: a lap needs about 1.69 MJ of harvest per km, \
              and never less than 7.5 MJ; set it to 8.96 MJ or more."
            ]
        );
    }

    #[test]
    fn a_long_track_without_its_own_values_gets_both_hints() {
        let hints = manifest_hints(&package(None, false), 25_378.0, &lengths());
        assert_eq!(
            hints,
            [
                "Test Ring's lap is 25.38 km, 5.2 times imola's 4.91 km, and its manifest sets no \
                 ers.HarvestLimitMGUK, so the cars keep imola's harvest limit. A rule of thumb, not a game limit: a \
                 lap needs about 1.69 MJ of harvest per km, and never less than 7.5 MJ; set it to 42.89 MJ or more.",
                "Test Ring's lap is 25.38 km, 4.7 times bahrain's 5.41 km, but its manifest's track_overrides set no \
                 ai_track_difficulties times, so the AI difficulty levels are matched to bahrain's lap times. Set \
                 ai_track_difficulties.<vehicle package>.time in track_overrides to this track's lap times.",
            ]
        );
        let pkg = package(Some(serde_json::json!(43_000_000)), true);
        assert!(manifest_hints(&pkg, 25_378.0, &lengths()).is_empty());
    }

    #[test]
    fn a_base_without_a_length_gives_no_comparison() {
        assert!(manifest_hints(&package(None, false), 25_378.0, &BTreeMap::new()).is_empty());
    }

    #[test]
    fn track_lengths_come_from_the_track_rows() {
        let mut db = Gvdb::default();
        for (path, value) in [
            ("tracks._Track_instancecount_", "3"),
            ("tracks.Track_0._metadata_", "imola"),
            ("tracks.Track_0.length_metres", "4909"),
            ("tracks.Track_1._metadata_", "bahrain24"),
            ("tracks.Track_2._metadata_", "spa"),
            ("tracks.Track_2.length_metres", "7004"),
        ] {
            db.set(path, value.as_bytes(), Some(2)).unwrap();
        }
        assert_eq!(
            track_lengths(&db),
            BTreeMap::from([("imola".to_owned(), 4909.0), ("spa".to_owned(), 7004.0)])
        );
    }
}
