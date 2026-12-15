//! The race view's cameras in a slot's level. The base level's camera actors pick their shots by race-line node:
//! each `RaceSimCameraComponent` covers `TrackNodeID..=LastTrackNodeID` (through the finish line when the first is the
//! larger; pit cameras on the pit nodes after the lap's), and each `RaceSimHelicamPositionComponent` takes over from
//! `StartNodeID`. A line other than the base's own moves those nodes, and an id past the line's nodes hangs the weekend
//! load, so every id is mapped onto the final line: by position on the base's own scenery, by share of the lap (per
//! section) under scenery the addon brings, where the base's positions mean nothing. A `cameras` file then puts the
//! slots at the addon's own camera positions, over its own stretches of the lap. The level is refused if any id is
//! then off the line.

use serde::Deserialize;
use swofty_formats::unreal::cityhash::city_hash64;
use swofty_formats::unreal::zen::Package as Zen;

use super::component::{self, Component};
use crate::{Error, Result};

/// How a property's value is laid out, enough to step over it.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Bytes(usize),
    /// An array of object references.
    Objects,
    /// A soft object path: package and asset names, then the sub-path string.
    SoftPath,
    Struct(&'static [Kind]),
    Structs(&'static [Kind]),
}

use Kind::{Bytes, Objects, SoftPath, Struct, Structs};

const BYTE: Kind = Bytes(1);
const WORD: Kind = Bytes(4);
const NAME: Kind = Bytes(8);
const VECTOR: Kind = Bytes(24);

/// `CameraTrackingSettings`: the tracking method, the static rotation, ...
const TRACKING: &[Kind] = &[BYTE, VECTOR, VECTOR, WORD, BYTE, WORD, WORD, BYTE, WORD, VECTOR];
const STATIC_ROTATION: usize = 1;
/// `CameraZoomSettings`.
const ZOOM: &[Kind] = &[BYTE, WORD, WORD, BYTE, WORD, SoftPath, WORD];
/// `CameraBehaviourSettings`: tracking, zoom, whether a shot runs to its end.
const BEHAVIOUR: &[Kind] = &[Struct(TRACKING), Struct(ZOOM), BYTE];
/// `RaceSimCameraComponent`'s own fields up to the last node id.
const CAMERA: &[Kind] = &[
    BYTE,
    BYTE,
    WORD,
    Structs(BEHAVIOUR),
    BYTE,
    WORD,
    BYTE,
    BYTE,
    BYTE,
    BYTE,
    WORD,
    BYTE,
    WORD,
    WORD,
    WORD,
    WORD,
    WORD,
];
const CAMERA_TYPE: usize = 0;
const BEHAVIOUR_SETTINGS: usize = 3;
const TRACK_NODE: usize = 15;
const LAST_TRACK_NODE: usize = 16;
/// `SceneComponent`'s fields up to its rotation.
const SCENE: &[Kind] = &[WORD, WORD, NAME, Objects, Objects, VECTOR, VECTOR];
const LOCATION: usize = 5;
const ROTATION: usize = 6;
/// `RaceSimHelicamPositionComponent`'s own fields, then its `SceneComponent` ones up to the rotation.
const HELICAM: &[Kind] = &[
    WORD, WORD, WORD, BYTE, VECTOR, WORD, WORD, WORD, NAME, Objects, Objects, VECTOR, VECTOR,
];
const HELICAM_START: usize = 0;
const HELICAM_TANGENT: usize = 4;
const HELICAM_LOCATION: usize = 6 + LOCATION;

/// `ECameraType` values.
const SKY: u8 = 12;
const TRACK_SIDE: u8 = 13;
const RACE_START: u8 = 15;
const HELICOPTER: u8 = 19;

const CAMERA_COMPONENT: &str = "/Script/RaceSim.RaceSimCameraComponent";
const WIRE_ACTOR: &str = "/Script/RaceSim.RaceSimSplineCameraActor";
const HELICAM_COMPONENT: &str = "/Script/RaceSim.RaceSimHelicamPositionComponent";
const SCENE_COMPONENT: &str = "/Script/Engine.SceneComponent";

/// A `cameras` file: the addon's cameras in the level's frame (Unreal axes, centimetres), each list in driving order.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cameras {
    /// The shots that cover the lap between them, each over its own stretch, one after the other.
    pub main: Vec<Shot>,
    /// Second shots over stretches of the lap.
    #[serde(default)]
    pub optional: Vec<Shot>,
    /// Fixed shots, looking at `look` the whole time.
    #[serde(default)]
    pub statics: Vec<Shot>,
    /// Shots over stretches of the pit lane.
    #[serde(default)]
    pub pit: Vec<Shot>,
    /// The race start's shot.
    #[serde(default)]
    pub start: Option<Shot>,
    /// The stretch of the lap the base's wire camera runs along: the start of the straight it hangs over, and its end.
    #[serde(default)]
    pub wire: Option<Stretch>,
    /// Where the helicopter flies to, each from where on the lap.
    #[serde(default)]
    pub helicams: Vec<Helicam>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    #[serde(default)]
    pub name: String,
    pub at: [f64; 3],
    pub look: [f64; 3],
    pub from: [f64; 3],
    pub to: [f64; 3],
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stretch {
    pub from: [f64; 3],
    pub to: [f64; 3],
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Helicam {
    pub at: [f64; 3],
    pub start: [f64; 3],
    pub tangent: [f64; 3],
}

impl Cameras {
    /// Why the file can't place cameras, if it can't.
    pub fn problem(&self) -> Option<String> {
        if self.main.is_empty() {
            return Some("cameras.main is empty".to_owned());
        }
        let shots = self
            .main
            .iter()
            .chain(&self.optional)
            .chain(&self.statics)
            .chain(&self.pit)
            .chain(&self.start);
        let mut points = shots
            .flat_map(|s| [s.at, s.look, s.from, s.to])
            .collect::<Vec<_>>();
        points.extend(self.wire.iter().flat_map(|w| [w.from, w.to]));
        points.extend(self.helicams.iter().flat_map(|h| [h.at, h.start, h.tangent]));
        points
            .iter()
            .any(|p| p.iter().any(|v| !v.is_finite()))
            .then(|| "cameras has a coordinate that isn't a number".to_owned())
    }
}

/// How node ids of the base's line are carried onto the final line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// To the final line's node nearest the base node, in the same section: the line runs on the base's scenery.
    Position,
    /// To the node as far through its section: the line runs on scenery of its own.
    Share,
}

/// The one log line for a track on scenery of its own that brings no cameras file: its TV cameras stay at the base
/// track's coordinates, so they look at nothing of the new track. The track is kept, the build is not refused.
pub fn missing_note(track: &str) -> String {
    format!("{track}: scenery of its own and no cameras file, so the TV cameras stay at the base track's")
}

/// The level `level` (the base's level with its final line) with its cameras on that line, from the base level
/// `stock`: mapped by `rule`, then placed by `cameras` when given.
pub fn place(stock: &[u8], level: &[u8], rule: Rule, cameras: Option<&Cameras>) -> Result<Vec<u8>> {
    let base = Line::of(&Zen::parse(stock)?)?;
    let zen = Zen::parse(level)?;
    let line = Line::of(&zen)?;
    let rig = Rig::of(&zen)?;
    let mut out = Vec::new();
    for cam in &rig.cameras {
        let (first, last) = map_range(cam.first, cam.last, &base, &line, rule);
        let mut props = cam.props.clone();
        props.set(TRACK_NODE, first.to_le_bytes().to_vec());
        props.set(LAST_TRACK_NODE, last.to_le_bytes().to_vec());
        out.push((cam.export, props));
    }
    for heli in &rig.helicams {
        let mut props = heli.props.clone();
        props.set(
            HELICAM_START,
            map_id(heli.start, &base, &line, rule).to_le_bytes().to_vec(),
        );
        out.push((heli.export, props));
    }
    if let Some(cameras) = cameras {
        cameras.place(&rig, &base, &line, &mut out)?;
    }
    let mut bytes = level.to_vec();
    out.sort_by_key(|(export, _)| *export);
    for (export, props) in out {
        bytes = Zen::parse(&bytes)?.replace_export(export, &props.to_bytes())?;
    }
    check(&bytes)?;
    Ok(bytes)
}

/// Every camera's and helicam's node ids are nodes of the level's line, or why not.
pub fn check(level: &[u8]) -> Result<()> {
    let zen = Zen::parse(level)?;
    let line = Line::of(&zen)?;
    let rig = Rig::of(&zen)?;
    let total = line.nodes.len() as u32;
    let mut bad: Vec<String> = rig
        .cameras
        .iter()
        .filter(|c| c.first >= total || c.last >= total)
        .map(|c| format!("{} covers {}..{}", c.name, c.first, c.last))
        .collect();
    bad.extend(
        rig.helicams
            .iter()
            .filter(|h| h.start as usize >= line.lap)
            .map(|h| format!("{} starts at {}", h.name, h.start)),
    );
    if bad.is_empty() {
        return Ok(());
    }
    Err(Error::Other(format!(
        "the level's cameras point past its line's {} lap and {} pit nodes, which hangs the weekend load: {}",
        line.lap,
        line.nodes.len() - line.lap,
        bad.join(", ")
    )))
}

/// A race line's node positions and how many of them are the lap's (the rest are the pit lane's).
struct Line {
    nodes: Vec<[f64; 3]>,
    lap: usize,
}

impl Line {
    fn of(level: &Zen) -> Result<Self> {
        let at = level
            .exports()
            .iter()
            .position(|e| e.name == "RaceTrackSpline")
            .ok_or_else(|| Error::Other(format!("{} has no RaceTrackSpline export", level.name)))?;
        let c = Component::parse(level.export_data(at)?)?;
        let lap = c.track_nodes.max(0) as usize;
        if lap == 0 || lap > c.nodes.len() {
            return Err(Error::Other(format!(
                "the race line counts {lap} lap nodes of {}",
                c.nodes.len()
            )));
        }
        Ok(Self {
            nodes: c.nodes.iter().map(|n| n.pos).collect(),
            lap,
        })
    }

    fn pit(&self) -> usize {
        self.nodes.len() - self.lap
    }

    fn section(&self, pit: bool) -> std::ops::Range<usize> {
        if pit && self.pit() > 0 {
            self.lap..self.nodes.len()
        } else {
            0..self.lap
        }
    }

    fn nearest(&self, p: [f64; 3], pit: bool) -> u32 {
        self.section(pit)
            .min_by(|&a, &b| distance(self.nodes[a], p).total_cmp(&distance(self.nodes[b], p)))
            .unwrap_or(0) as u32
    }

    /// How many nodes on from `a` to `b` round the lap.
    fn forward(&self, a: u32, b: u32) -> usize {
        (b as usize + self.lap - a as usize % self.lap) % self.lap
    }

    /// The lap's heading at node `i` in degrees, towards the next node.
    fn heading(&self, i: u32) -> f64 {
        let i = i as usize % self.lap;
        let (a, b) = (self.nodes[i], self.nodes[(i + 1) % self.lap]);
        (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees()
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

fn map_id(id: u32, base: &Line, line: &Line, rule: Rule) -> u32 {
    let id = (id as usize).min(base.nodes.len() - 1);
    let pit = id >= base.lap && line.pit() > 0;
    match rule {
        Rule::Position => line.nearest(base.nodes[id], pit),
        Rule::Share if pit => {
            let share = (id - base.lap) as f64 / (base.pit().max(2) - 1) as f64;
            (line.lap + (share * (line.pit() - 1) as f64).round() as usize) as u32
        }
        Rule::Share => {
            let share = id.min(base.lap - 1) as f64 / base.lap as f64;
            ((share * line.lap as f64).round() as usize % line.lap) as u32
        }
    }
}

/// A camera's range on the final line. A lap range keeps its share of the lap, so one through the finish line stays
/// through it, and one a reversed line turns round is turned back.
fn map_range(first: u32, last: u32, base: &Line, line: &Line, rule: Rule) -> (u32, u32) {
    let (a, b) = (map_id(first, base, line, rule), map_id(last, base, line, rule));
    let lap = |id: u32| (id as usize) < line.lap;
    if !lap(a) || !lap(b) || (first as usize) >= base.lap || (last as usize) >= base.lap {
        return if lap(a) == lap(b) && a > b && !lap(a) {
            (b, a)
        } else {
            (a, b)
        };
    }
    let share = base.forward(first, last) as f64 / base.lap as f64;
    let ab = line.forward(a, b) as f64 / line.lap as f64;
    let ba = line.forward(b, a) as f64 / line.lap as f64;
    if (ba - share).abs() < (ab - share).abs() {
        (b, a)
    } else {
        (a, b)
    }
}

/// The level's cameras and helicam positions, as its exports hold them.
struct Rig {
    cameras: Vec<Camera>,
    helicams: Vec<HelicamSlot>,
}

struct Camera {
    name: String,
    export: usize,
    props: Props,
    root: Option<(usize, Props)>,
    kind: u8,
    fixed: bool,
    wire: bool,
    first: u32,
    last: u32,
}

struct HelicamSlot {
    name: String,
    export: usize,
    props: Props,
    start: u32,
}

impl Rig {
    fn of(zen: &Zen) -> Result<Self> {
        let (camera, wire, helicam, scene) = (
            class(CAMERA_COMPONENT),
            class(WIRE_ACTOR),
            class(HELICAM_COMPONENT),
            class(SCENE_COMPONENT),
        );
        let exports = zen.exports();
        let name = |i: usize| {
            let e = &exports[i];
            e.outer
                .map_or(e.name.clone(), |o| format!("{}.{}", exports[o].name, e.name))
        };
        let read = |i: usize, kinds: &[Kind]| {
            Props::export(zen.export_data(i)?, kinds).map_err(|e| Error::Other(format!("{}: {e}", name(i))))
        };
        let mut cameras = Vec::new();
        let mut helicams = Vec::new();
        for (i, e) in exports.iter().enumerate() {
            if e.class_index == camera {
                let props = read(i, CAMERA)?;
                let root = match e.outer {
                    Some(actor) => exports
                        .iter()
                        .position(|r| r.outer == Some(actor) && r.class_index == scene)
                        .map(|r| Ok::<_, Error>((r, read(r, SCENE)?)))
                        .transpose()?,
                    None => None,
                };
                cameras.push(Camera {
                    name: name(i),
                    export: i,
                    kind: props.get(CAMERA_TYPE).map_or(0, |b| b[0]),
                    fixed: fixed(&props)?,
                    wire: e.outer.is_some_and(|a| exports[a].class_index == wire),
                    first: props.u32(TRACK_NODE),
                    last: props.u32(LAST_TRACK_NODE),
                    props,
                    root,
                });
            } else if e.class_index == helicam {
                let props = read(i, HELICAM)?;
                helicams.push(HelicamSlot {
                    name: name(i),
                    export: i,
                    start: props.u32(HELICAM_START),
                    props,
                });
            }
        }
        Ok(Self { cameras, helicams })
    }
}

/// Whether a camera holds a fixed view: its first behaviour's tracking method is `Static`.
fn fixed(camera: &Props) -> Result<bool> {
    let Some(value) = camera.get(BEHAVIOUR_SETTINGS) else {
        return Ok(false);
    };
    let mut c = Cursor { data: value, pos: 0 };
    if c.count(2)? == 0 {
        return Ok(false);
    }
    let behaviour = Props::read(&mut c, BEHAVIOUR)?;
    let Some(tracking) = behaviour.get(0) else {
        return Ok(true);
    };
    let tracking = Props::read(
        &mut Cursor {
            data: tracking,
            pos: 0,
        },
        TRACKING,
    )?;
    Ok(tracking.get(0).is_none_or(|m| m[0] == 0))
}

/// A camera's behaviours with every fixed one's view turned to `rotation`.
fn with_static_rotation(value: &[u8], rotation: [f64; 3]) -> Result<Vec<u8>> {
    let mut c = Cursor { data: value, pos: 0 };
    let n = c.count(2)?;
    let mut out = (n as i32).to_le_bytes().to_vec();
    for _ in 0..n {
        let mut behaviour = Props::read(&mut c, BEHAVIOUR)?;
        if let Some(bytes) = behaviour.get(0) {
            let mut tracking = Props::read(&mut Cursor { data: bytes, pos: 0 }, TRACKING)?;
            if tracking.get(0).is_none_or(|m| m[0] == 0) {
                tracking.set(STATIC_ROTATION, vector(rotation));
                behaviour.set(0, tracking.to_bytes());
            }
        }
        out.extend(behaviour.to_bytes());
    }
    Ok(out)
}

impl Cameras {
    fn place(&self, rig: &Rig, base: &Line, line: &Line, out: &mut Vec<(usize, Props)>) -> Result<()> {
        let props_of = |out: &mut Vec<(usize, Props)>, export: usize, fallback: &Props| -> usize {
            match out.iter().position(|(e, _)| *e == export) {
                Some(i) => i,
                None => {
                    out.push((export, fallback.clone()));
                    out.len() - 1
                }
            }
        };
        let main = fit(
            &self.main,
            rig.cameras
                .iter()
                .filter(|c| slot(c, base) == Group::Main)
                .count(),
            line,
        );
        let lists: [(Group, &[Shot]); 4] = [
            (Group::Main, &main),
            (
                Group::Optional,
                if self.optional.is_empty() {
                    &main
                } else {
                    &self.optional
                },
            ),
            (
                Group::Static,
                if self.statics.is_empty() {
                    &main
                } else {
                    &self.statics
                },
            ),
            (Group::Pit, &self.pit),
        ];
        for (group, shots) in lists {
            let slots: Vec<&Camera> = rig.cameras.iter().filter(|c| slot(c, base) == group).collect();
            if shots.is_empty() {
                continue;
            }
            for (k, cam) in slots.iter().enumerate() {
                let shot = pick(shots, slots.len(), k);
                aim(cam, shot, group == Group::Pit, line, out, props_of)?;
            }
        }
        for cam in rig.cameras.iter().filter(|c| slot(c, base) == Group::Start) {
            let shot = self.start.as_ref().unwrap_or(&main[0]);
            aim(cam, shot, false, line, out, props_of)?;
        }
        if let Some(wire) = &self.wire {
            for cam in rig.cameras.iter().filter(|c| slot(c, base) == Group::Wire) {
                hang(cam, wire, base, line, out, props_of)?;
            }
        }
        if !self.helicams.is_empty() {
            for (k, heli) in rig.helicams.iter().enumerate() {
                let h = pick(&self.helicams, rig.helicams.len(), k);
                let i = props_of(out, heli.export, &heli.props);
                let props = &mut out[i].1;
                props.set(HELICAM_START, line.nearest(h.start, false).to_le_bytes().to_vec());
                props.set(HELICAM_TANGENT, vector(h.tangent));
                props.set(HELICAM_LOCATION, vector(h.at));
            }
            for cam in rig.cameras.iter().filter(|c| slot(c, base) == Group::Helicopter) {
                if let Some((root, props)) = &cam.root {
                    let i = props_of(out, *root, props);
                    out[i].1.set(LOCATION, vector(self.helicams[0].at));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Main,
    Optional,
    Static,
    Pit,
    Start,
    Wire,
    Helicopter,
    Other,
}

/// Which of a `cameras` file's lists a base camera takes its shot from.
fn slot(cam: &Camera, base: &Line) -> Group {
    if cam.first as usize >= base.lap {
        Group::Pit
    } else if cam.kind == RACE_START {
        Group::Start
    } else if cam.wire {
        Group::Wire
    } else if cam.kind == HELICOPTER {
        Group::Helicopter
    } else if cam.kind == SKY {
        Group::Other
    } else if cam.fixed {
        Group::Static
    } else if cam.kind == TRACK_SIDE {
        Group::Main
    } else {
        Group::Optional
    }
}

/// The `k`th of `n` slots' shot: spread over the list when it has more, round it again when it has fewer.
fn pick<T>(list: &[T], n: usize, k: usize) -> &T {
    if list.len() >= n {
        &list[k * list.len() / n.max(1)]
    } else {
        &list[k % list.len()]
    }
}

/// The main shots for `n` slots: while there are more, the one over the fewest nodes hands its stretch to the shot
/// before it.
fn fit(main: &[Shot], n: usize, line: &Line) -> Vec<Shot> {
    let mut shots = main.to_vec();
    while shots.len() > n.max(1) {
        let span = |s: &Shot| line.forward(line.nearest(s.from, false), line.nearest(s.to, false));
        let k = (0..shots.len()).min_by_key(|&k| span(&shots[k])).unwrap_or(0);
        let gone = shots.remove(k);
        let before = (k + shots.len() - 1) % shots.len();
        shots[before].to = gone.to;
    }
    shots
}

/// The camera at the shot's place, looking at its point, over its stretch of the lap or pit lane.
fn aim(
    cam: &Camera,
    shot: &Shot,
    pit: bool,
    line: &Line,
    out: &mut Vec<(usize, Props)>,
    props_of: impl Fn(&mut Vec<(usize, Props)>, usize, &Props) -> usize,
) -> Result<()> {
    let rotation = look(shot.at, shot.look);
    let (a, mut b) = (line.nearest(shot.from, pit), line.nearest(shot.to, pit));
    if pit && b < a {
        b = a;
    }
    if !pit && line.forward(a, b) > line.lap / 2 && line.forward(b, a) <= 2 {
        b = a;
    }
    let i = props_of(out, cam.export, &cam.props);
    let props = &mut out[i].1;
    props.set(TRACK_NODE, a.to_le_bytes().to_vec());
    props.set(LAST_TRACK_NODE, b.to_le_bytes().to_vec());
    if cam.fixed
        && let Some(value) = props.get(BEHAVIOUR_SETTINGS)
    {
        let value =
            with_static_rotation(value, rotation).map_err(|e| Error::Other(format!("{}: {e}", cam.name)))?;
        props.set(BEHAVIOUR_SETTINGS, value);
    }
    if let Some((root, root_props)) = &cam.root {
        let i = props_of(out, *root, root_props);
        out[i].1.set(LOCATION, vector(shot.at));
        out[i].1.set(ROTATION, vector(rotation));
    }
    Ok(())
}

/// The wire camera moved with its stretch: where it hangs and which way it runs keep to the line as on the base.
fn hang(
    cam: &Camera,
    wire: &Stretch,
    base: &Line,
    line: &Line,
    out: &mut Vec<(usize, Props)>,
    props_of: impl Fn(&mut Vec<(usize, Props)>, usize, &Props) -> usize,
) -> Result<()> {
    let Some((root, root_props)) = &cam.root else {
        return Ok(());
    };
    let (a, b) = (line.nearest(wire.from, false), line.nearest(wire.to, false));
    let from = cam.first.min(base.lap as u32 - 1);
    let at = root_props.get(LOCATION).map(read_vector).unwrap_or([0.0; 3]);
    let rotation = root_props.get(ROTATION).map(read_vector).unwrap_or([0.0; 3]);
    let turn = line.heading(a) - base.heading(from);
    let (o, n) = (base.nodes[from as usize], line.nodes[a as usize]);
    let (dx, dy) = (at[0] - o[0], at[1] - o[1]);
    let (s, c) = turn.to_radians().sin_cos();
    let moved = [
        n[0] + dx * c - dy * s,
        n[1] + dx * s + dy * c,
        n[2] + at[2] - o[2],
    ];
    let i = props_of(out, *root, root_props);
    out[i].1.set(LOCATION, vector(moved));
    out[i]
        .1
        .set(ROTATION, vector([rotation[0], rotation[1] + turn, rotation[2]]));
    let i = props_of(out, cam.export, &cam.props);
    out[i].1.set(TRACK_NODE, a.to_le_bytes().to_vec());
    out[i].1.set(LAST_TRACK_NODE, b.to_le_bytes().to_vec());
    Ok(())
}

/// The rotation (pitch, yaw, roll in degrees) that looks from `at` to `to`.
fn look(at: [f64; 3], to: [f64; 3]) -> [f64; 3] {
    let (dx, dy, dz) = (to[0] - at[0], to[1] - at[1], to[2] - at[2]);
    [
        dz.atan2(dx.hypot(dy)).to_degrees(),
        dy.atan2(dx).to_degrees(),
        0.0,
    ]
}

fn vector(v: [f64; 3]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn read_vector(b: &[u8]) -> [f64; 3] {
    let f = |k: usize| f64::from_le_bytes(b[8 * k..8 * k + 8].try_into().unwrap_or([0; 8]));
    [f(0), f(1), f(2)]
}

/// The script import index a cooked package gives the native class at `path`, such as
/// `/Script/RaceSim.RaceSimCameraComponent`: a script import (type 1) of the CityHash64 of the lowercased path, with
/// `.` and `:` as `/`, in UTF-16.
fn class(path: &str) -> u64 {
    let units: Vec<u8> = path
        .chars()
        .map(|c| {
            if c == '.' || c == ':' {
                '/'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .flat_map(|c| (c as u16).to_le_bytes())
        .collect();
    city_hash64(&units) & !(3 << 62) | 1 << 62
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.data.len())
            .ok_or_else(|| Error::Other(format!("{n} bytes at {} run past the data", self.pos)))?;
        let out = &self.data[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap_or([0; 4])))
    }

    /// An array's length, each element at least `size` bytes.
    fn count(&mut self, size: usize) -> Result<usize> {
        let n = self.i32()?;
        if n < 0 || n as usize * size > self.data.len() - self.pos {
            return Err(Error::Other(format!(
                "an array of {n} at {} runs past its data",
                self.pos
            )));
        }
        Ok(n as usize)
    }

    fn skip(&mut self, kind: Kind) -> Result<()> {
        match kind {
            Bytes(n) => {
                self.take(n)?;
            }
            Objects => {
                let n = self.count(4)?;
                self.take(4 * n)?;
            }
            SoftPath => {
                self.take(16)?;
                let n = self.i32()?;
                self.take(if n < 0 {
                    n.unsigned_abs() as usize * 2
                } else {
                    n as usize
                })?;
            }
            Struct(kinds) => {
                Props::read(self, kinds)?;
            }
            Structs(kinds) => {
                for _ in 0..self.count(2)? {
                    Props::read(self, kinds)?;
                }
            }
        }
        Ok(())
    }
}

/// An unversioned property block: the fields read, in order, and the bytes of those after them, kept as they are.
#[derive(Debug, Clone, PartialEq)]
struct Props {
    /// Each field read and its value; `None` for one the header marks zero.
    fields: Vec<(usize, Option<Vec<u8>>)>,
    /// The header's fields after the last kind known, and whether each is zero; their values start `rest`.
    later: Vec<(usize, bool)>,
    rest: Vec<u8>,
}

impl Props {
    /// A struct whose every field is one of `kinds`.
    fn read(c: &mut Cursor, kinds: &[Kind]) -> Result<Self> {
        let (header, at) = component::header_at(c.data, c.pos)?;
        c.pos = at;
        let mut fields = Vec::new();
        for (k, zero) in header {
            let kind = *kinds.get(k).ok_or_else(|| {
                Error::Other(format!("a struct has field {k}, past the {} known", kinds.len()))
            })?;
            fields.push((k, if zero { None } else { Some(Self::value(c, kind)?) }));
        }
        Ok(Self {
            fields,
            later: Vec::new(),
            rest: Vec::new(),
        })
    }

    /// An export's properties: those up to the last of `kinds` read, the rest and the export's tail kept.
    fn export(data: &[u8], kinds: &[Kind]) -> Result<Self> {
        let (header, at) = component::header_at(data, 0)?;
        let mut c = Cursor { data, pos: at };
        let (mut fields, mut later) = (Vec::new(), Vec::new());
        for (k, zero) in header {
            match kinds.get(k) {
                Some(&kind) if later.is_empty() => fields.push((
                    k,
                    if zero {
                        None
                    } else {
                        Some(Self::value(&mut c, kind)?)
                    },
                )),
                _ => later.push((k, zero)),
            }
        }
        Ok(Self {
            fields,
            later,
            rest: data[c.pos..].to_vec(),
        })
    }

    fn value(c: &mut Cursor, kind: Kind) -> Result<Vec<u8>> {
        let start = c.pos;
        c.skip(kind)?;
        Ok(c.data[start..c.pos].to_vec())
    }

    /// Field `k`'s value, `None` when it is zero or left out.
    fn get(&self, k: usize) -> Option<&[u8]> {
        self.fields.iter().find(|f| f.0 == k).and_then(|f| f.1.as_deref())
    }

    fn u32(&self, k: usize) -> u32 {
        self.get(k)
            .map_or(0, |b| u32::from_le_bytes(b[..4].try_into().unwrap_or([0; 4])))
    }

    /// Field `k`, one of the kinds read, set to `value`.
    fn set(&mut self, k: usize, value: Vec<u8>) {
        match self.fields.iter_mut().find(|f| f.0 == k) {
            Some(f) => f.1 = Some(value),
            None => {
                let at = self.fields.partition_point(|f| f.0 < k);
                self.fields.insert(at, (k, Some(value)));
            }
        }
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut header: Vec<(usize, bool)> = self.fields.iter().map(|(k, v)| (*k, v.is_none())).collect();
        header.extend(&self.later);
        let mut out = Vec::new();
        put_header(&mut out, &header);
        for v in self.fields.iter().filter_map(|f| f.1.as_ref()) {
            out.extend(v);
        }
        out.extend(&self.rest);
        out
    }
}

/// An unversioned header for `fields` (ascending indices, each with whether it is zero): fragments of up to 127
/// fields after up to 127 skipped, then a bit per field of each fragment that has a zero one.
fn put_header(out: &mut Vec<u8>, fields: &[(usize, bool)]) {
    let mut fragments: Vec<(usize, Vec<bool>)> = Vec::new();
    let mut next = 0;
    for &(k, zero) in fields {
        let full = fragments.last().is_some_and(|f| f.1.len() == 127);
        if fragments.is_empty() || k != next || full {
            let mut skip = k - next;
            while skip > 127 {
                fragments.push((127, Vec::new()));
                skip -= 127;
            }
            fragments.push((skip, Vec::new()));
        }
        if let Some(f) = fragments.last_mut() {
            f.1.push(zero);
        }
        next = k + 1;
    }
    if fragments.is_empty() {
        fragments.push((0, Vec::new()));
    }
    let mut bits: Vec<bool> = Vec::new();
    let last = fragments.len() - 1;
    for (i, (skip, values)) in fragments.iter().enumerate() {
        let any_zero = values.iter().any(|&z| z);
        let v =
            *skip as u16 | u16::from(any_zero) << 7 | u16::from(i == last) << 8 | (values.len() as u16) << 9;
        out.extend_from_slice(&v.to_le_bytes());
        if any_zero {
            bits.extend(values);
        }
    }
    let mask = bits
        .iter()
        .enumerate()
        .fold(0u64, |m, (i, &z)| m | u64::from(z) << i);
    match bits.len() {
        0 => {}
        1..=8 => out.push(mask as u8),
        9..=16 => out.extend_from_slice(&(mask as u16).to_le_bytes()),
        n => {
            for w in 0..n.div_ceil(32) {
                out.extend_from_slice(&((mask >> (32 * w)) as u32).to_le_bytes());
            }
        }
    }
}

#[cfg(test)]
mod tests;
