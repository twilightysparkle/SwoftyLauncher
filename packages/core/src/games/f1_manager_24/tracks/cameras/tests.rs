use std::path::PathBuf;

use swofty_formats::unreal::zen::Package as Zen;

use super::*;
use crate::games::f1_manager_24::build::stock::{Paks, Stock};

fn header(fields: &[(usize, bool)]) -> Vec<(usize, bool)> {
    let mut out = Vec::new();
    put_header(&mut out, fields);
    let (read, end) = component::header_at(&out, 0).unwrap();
    assert_eq!(end, out.len());
    read
}

#[test]
fn a_header_reads_back_its_fields_and_zeros() {
    let cases: Vec<Vec<(usize, bool)>> = vec![
        vec![],
        vec![(0, false)],
        vec![(0, true), (1, false), (2, true)],
        vec![(3, false), (5, true), (6, false), (16, false)],
        (0..20).map(|k| (k, k % 3 == 0)).collect(),
        (0..40).map(|k| (2 * k, k % 2 == 0)).collect(),
        vec![(1, false), (300, false), (301, true)],
        (0..300).map(|k| (k, false)).collect(),
        (0..140).map(|k| (k + 10, k == 130)).collect(),
    ];
    for fields in cases {
        assert_eq!(header(&fields), fields);
    }
}

fn scene(fields: &[(usize, Vec<u8>)], later: &[(usize, Vec<u8>)], tail: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let all: Vec<(usize, bool)> = fields.iter().chain(later).map(|(k, _)| (*k, false)).collect();
    put_header(&mut out, &all);
    for (_, v) in fields.iter().chain(later) {
        out.extend(v);
    }
    out.extend(tail);
    out
}

#[test]
fn setting_a_field_keeps_the_ones_after_it_and_the_tail() {
    let at = vector([1.0, 2.0, 3.0]);
    let data = scene(
        &[(1, vec![7, 0, 0, 0]), (LOCATION, at.clone())],
        &[(9, vec![1]), (40, vec![2, 2])],
        &[9; 8],
    );
    let mut props = Props::export(&data, SCENE).unwrap();
    assert_eq!(props.get(LOCATION), Some(&at[..]));
    assert_eq!(props.get(ROTATION), None);
    assert_eq!(props.later, [(9, false), (40, false)]);
    props.set(ROTATION, vector([0.0, 90.0, 0.0]));
    props.set(LOCATION, vector([4.0, 5.0, 6.0]));
    let again = Props::export(&props.to_bytes(), SCENE).unwrap();
    assert_eq!(read_vector(again.get(LOCATION).unwrap()), [4.0, 5.0, 6.0]);
    assert_eq!(read_vector(again.get(ROTATION).unwrap()), [0.0, 90.0, 0.0]);
    assert_eq!(again.get(1), Some(&[7, 0, 0, 0][..]));
    assert_eq!(again.later, props.later);
    assert_eq!(again.rest, [&[1u8, 2, 2][..], &[9; 8]].concat());
}

#[test]
fn a_field_this_cannot_step_over_is_refused() {
    let data = scene(&[(3, vec![5, 0, 0, 0])], &[], &[]);
    assert!(Props::export(&data, SCENE).is_err());
}

#[test]
fn classes_are_found_by_their_script_import_index() {
    assert_eq!(class(CAMERA_COMPONENT), 0x61fc_083e_c89a_015b);
    assert_eq!(class(SCENE_COMPONENT), 0x6173_746e_6967_9569);
}

/// A line of `lap` nodes round a circle of 1 km, the pit nodes inside it along the first quarter, driven `turn`wise.
fn circle(lap: usize, pit: usize, turn: f64) -> Line {
    let mut nodes: Vec<[f64; 3]> = (0..lap)
        .map(|i| {
            let a = turn * std::f64::consts::TAU * i as f64 / lap as f64;
            [100_000.0 * a.cos(), 100_000.0 * a.sin(), 0.0]
        })
        .collect();
    nodes.extend((0..pit).map(|i| {
        let a = turn * std::f64::consts::FRAC_PI_2 * i as f64 / (pit - 1) as f64;
        [90_000.0 * a.cos(), 90_000.0 * a.sin(), 0.0]
    }));
    Line { nodes, lap }
}

#[test]
fn ranges_keep_their_stretch_of_a_shorter_line() {
    let (base, short) = (circle(108, 17, 1.0), circle(72, 17, 1.0));
    assert_eq!(map_range(25, 36, &base, &short, Rule::Position), (17, 24));
    assert_eq!(map_range(106, 1, &base, &short, Rule::Position), (71, 1));
    assert_eq!(map_range(109, 115, &base, &short, Rule::Position), (73, 79));
    assert_eq!(map_id(123, &base, &short, Rule::Position), 87);
    for (first, last) in [(106, 1), (0, 0), (100, 0), (118, 123), (25, 36)] {
        let (a, b) = map_range(first, last, &base, &short, Rule::Share);
        assert!(a < 89 && b < 89, "{first}..{last} -> {a}..{b}");
    }
    assert_eq!(map_range(106, 1, &base, &short, Rule::Share), (71, 1));
}

#[test]
fn a_range_a_reversed_line_turns_round_is_turned_back() {
    let (base, reversed) = (circle(108, 17, 1.0), circle(108, 17, -1.0));
    let (a, b) = map_range(25, 36, &base, &reversed, Rule::Position);
    assert_eq!((a, b), (72, 83));
    assert_eq!(reversed.forward(a, b), 11);
    let (a, b) = map_range(106, 1, &base, &reversed, Rule::Position);
    assert_eq!(reversed.forward(a, b), 3);
}

#[test]
fn main_shots_hand_their_stretches_on_to_fit_the_slots() {
    let line = circle(100, 10, 1.0);
    let point = |i: usize| line.nodes[i % 100];
    let shot = |from: usize, to: usize| Shot {
        name: format!("{from}"),
        at: point(from),
        look: point(from),
        from: point(from),
        to: point(to),
    };
    let shots = [shot(0, 30), shot(30, 32), shot(32, 70), shot(70, 100)];
    let fitted = fit(&shots, 3, &line);
    let names: Vec<&str> = fitted.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["0", "32", "70"]);
    assert_eq!(fitted[0].to, point(32));
    assert_eq!(fit(&shots, 9, &line).len(), 4);
    assert_eq!(pick(&shots, 2, 1).name, "32");
    assert_eq!(pick(&shots, 6, 5).name, "30");
}

/// Bahrain's stock level: `F1M_LEVELS_DIR/Lvl_Bahrain.umap` when set, else from the game in `F1M_GAME_DIR`.
fn stock_bahrain() -> Option<Vec<u8>> {
    if let Some(dir) = std::env::var_os("F1M_LEVELS_DIR") {
        return Some(std::fs::read(PathBuf::from(dir).join("Lvl_Bahrain.umap")).unwrap());
    }
    let game_dir = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from)?;
    Some(
        Paks::new(&game_dir)
            .package("F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap")
            .unwrap(),
    )
}

/// Bahrain's level with every other lap node of its line, like the cut layouts' 72 + 17.
fn thinned(stock: &[u8]) -> Vec<u8> {
    let zen = Zen::parse(stock).unwrap();
    let at = zen
        .exports()
        .iter()
        .position(|e| e.name == "RaceTrackSpline")
        .unwrap();
    let mut line = Component::parse(zen.export_data(at).unwrap()).unwrap();
    let lap = line.track_nodes as usize;
    let mut nodes: Vec<_> = line.nodes[..lap].iter().step_by(2).cloned().collect();
    line.track_nodes = nodes.len() as i32;
    nodes.extend(line.nodes[lap..].iter().cloned());
    line.nodes = nodes;
    zen.replace_export(at, &line.to_bytes()).unwrap()
}

fn ids(level: &[u8]) -> Vec<(String, u32, u32)> {
    let rig = Rig::of(&Zen::parse(level).unwrap()).unwrap();
    let mut out: Vec<_> = rig
        .cameras
        .iter()
        .map(|c| (c.name.clone(), c.first, c.last))
        .collect();
    out.extend(rig.helicams.iter().map(|h| (h.name.clone(), h.start, h.start)));
    out
}

#[test]
fn bahrain_s_cameras_stay_on_its_own_line() {
    let Some(stock) = stock_bahrain() else {
        eprintln!("neither F1M_LEVELS_DIR nor F1M_GAME_DIR is set: skipped");
        return;
    };
    let rig = Rig::of(&Zen::parse(&stock).unwrap()).unwrap();
    assert_eq!(rig.cameras.len(), 36);
    assert_eq!(rig.helicams.len(), 9);
    assert_eq!(rig.cameras.iter().filter(|c| c.fixed).count(), 5);
    assert_eq!(rig.cameras.iter().filter(|c| c.wire).count(), 1);
    assert!(rig.cameras.iter().all(|c| c.root.is_some()));
    check(&stock).unwrap();
    let same = place(&stock, &stock, Rule::Position, None).unwrap();
    assert_eq!(ids(&same), ids(&stock));
}

#[test]
fn a_shorter_line_gets_cameras_on_its_own_nodes() {
    let Some(stock) = stock_bahrain() else {
        eprintln!("neither F1M_LEVELS_DIR nor F1M_GAME_DIR is set: skipped");
        return;
    };
    let short = thinned(&stock);
    let err = check(&short).unwrap_err().to_string();
    assert!(err.contains("hangs the weekend load"), "{err}");
    for rule in [Rule::Position, Rule::Share] {
        let placed = place(&stock, &short, rule, None).unwrap();
        assert!(
            ids(&placed).iter().all(|(_, a, b)| *a < 71 && *b < 71),
            "{:?}",
            ids(&placed)
        );
    }
}

#[test]
fn a_cameras_file_puts_each_slot_on_its_shot() {
    let Some(stock) = stock_bahrain() else {
        eprintln!("neither F1M_LEVELS_DIR nor F1M_GAME_DIR is set: skipped");
        return;
    };
    let level = thinned(&stock);
    let line = Line::of(&Zen::parse(&level).unwrap()).unwrap();
    let up = |i: usize, h: f64| {
        let p = line.nodes[i % line.lap];
        [p[0] + 1000.0, p[1], p[2] + h]
    };
    let shot = |from: usize, to: usize| Shot {
        name: format!("s{from}"),
        at: up(from, 500.0),
        look: line.nodes[(from + to) / 2 % line.lap],
        from: line.nodes[from % line.lap],
        to: line.nodes[to % line.lap],
    };
    let pit = |from: usize, to: usize| Shot {
        name: format!("p{from}"),
        at: up(from, 500.0),
        look: line.nodes[line.lap + from],
        from: line.nodes[line.lap + from],
        to: line.nodes[line.lap + to],
    };
    let cameras = Cameras {
        main: (0..18).map(|k| shot(3 * k, 3 * k + 3)).collect(),
        optional: vec![shot(10, 14), shot(30, 33)],
        statics: vec![shot(5, 6), shot(40, 41)],
        pit: vec![pit(0, 6), pit(6, 16)],
        start: Some(shot(52, 2)),
        wire: Some(Stretch {
            from: line.nodes[50],
            to: line.nodes[53],
        }),
        helicams: (0..4)
            .map(|k| Helicam {
                at: up(13 * k, 5000.0),
                start: line.nodes[13 * k],
                tangent: [2000.0, 0.0, 0.0],
            })
            .collect(),
    };
    assert_eq!(cameras.problem(), None);
    let placed = place(&stock, &level, Rule::Share, Some(&cameras)).unwrap();
    let zen = Zen::parse(&placed).unwrap();
    let rig = Rig::of(&zen).unwrap();
    let main: Vec<&Camera> = rig
        .cameras
        .iter()
        .filter(|c| c.kind == TRACK_SIDE && !c.fixed && (c.first as usize) < line.lap)
        .collect();
    assert!(!main.is_empty());
    for cam in &rig.cameras {
        let at = read_vector(cam.root.as_ref().unwrap().1.get(LOCATION).unwrap());
        if cam.kind == SKY {
            continue;
        }
        let on_shot = cameras
            .main
            .iter()
            .chain(&cameras.optional)
            .chain(&cameras.statics)
            .chain(&cameras.pit)
            .chain(&cameras.start)
            .any(|s| distance(s.at, at) < 1.0);
        assert!(
            on_shot || cam.wire || cam.kind == HELICOPTER,
            "{} at {at:?}",
            cam.name
        );
        if cam.fixed {
            let value = cam.props.get(BEHAVIOUR_SETTINGS).unwrap();
            let mut c = Cursor { data: value, pos: 0 };
            c.count(2).unwrap();
            let behaviour = Props::read(&mut c, BEHAVIOUR).unwrap();
            let tracking = Props::read(
                &mut Cursor {
                    data: behaviour.get(0).unwrap(),
                    pos: 0,
                },
                TRACKING,
            )
            .unwrap();
            let rotation = read_vector(tracking.get(STATIC_ROTATION).unwrap());
            let root = read_vector(cam.root.as_ref().unwrap().1.get(ROTATION).unwrap());
            assert_eq!(rotation, root, "{}", cam.name);
        }
    }
    let heli: Vec<u32> = rig.helicams.iter().map(|h| h.start).collect();
    assert!(heli.iter().all(|&s| (s as usize) < line.lap), "{heli:?}");
    check(&placed).unwrap();
}

#[test]
fn a_track_on_its_own_scenery_without_cameras_is_one_log_line() {
    let note = missing_note("a.f1m: track.json: track t");
    assert!(note.starts_with("a.f1m: track.json: track t: "), "{note}");
    assert!(note.contains("no cameras file"), "{note}");
    assert!(!note.contains('\n'));
}
