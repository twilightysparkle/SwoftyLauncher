//! The race view's live map: the level's `MiniMapComponent`, which maps the world onto the square picture the game
//! draws the car dots in (the `Minimap` track picture under them). The square is the component's: turned by its yaw
//! (svg x along the yaw, svg y a quarter turn on), its side the component's scale, its top left corner the
//! component's location; stock Bahrain's lap sits in its picture exactly where that puts it. A line layout gets its
//! own square, the lap centred across it and [`MARGIN`] from its top and its longer sides, as the stock pictures sit
//! and as `tools/f1m-ue/minimap.py` draws the port's Minimap picture.

use swofty_formats::unreal::zen::Package as Zen;

use crate::Result;

/// The picture's margin, as a share of its side.
pub const MARGIN: f64 = 0.08;

/// The serialized component every 98-byte stock one shares: its tagless property fragments (its own int and
/// texture size, then the relative location, rotation and scale).
const FRAGMENTS: [u8; 6] = [0x00, 0x02, 0x01, 0x02, 0x11, 0x07];
const SIZE: usize = 98;
const LOCATION: usize = 18;
const YAW: usize = 50;
const SCALE: usize = 66;

/// Where the race view's square goes for a lap: the component's location (x, y) and side, in centimetres, in the
/// axes of `yaw` degrees.
pub fn frame(lap: &[[f64; 3]], yaw: f64) -> Option<([f64; 2], f64)> {
    let (s, c) = yaw.to_radians().sin_cos();
    let along = |p: &[f64; 3]| p[0] * c + p[1] * s;
    let across = |p: &[f64; 3]| -p[0] * s + p[1] * c;
    let (mut a0, mut a1, mut b0, mut b1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for p in lap {
        a0 = a0.min(along(p));
        a1 = a1.max(along(p));
        b0 = b0.min(across(p));
        b1 = b1.max(across(p));
    }
    let side = (a1 - a0).max(b1 - b0) / (1.0 - 2.0 * MARGIN);
    if !side.is_finite() || side <= 0.0 {
        return None;
    }
    let a = (a0 + a1) / 2.0 - side / 2.0;
    let b = b0 - MARGIN * side;
    Some(([a * c - b * s, a * s + b * c], side))
}

/// The component's serialized properties with the race view's square fitted to `lap`; `None` when they aren't laid
/// out as the stock 98-byte ones (left as they are, the base's square).
pub fn refit_component(data: &[u8], lap: &[[f64; 3]]) -> Option<Vec<u8>> {
    if data.len() != SIZE || data[..FRAGMENTS.len()] != FRAGMENTS {
        return None;
    }
    let read = |at: usize| f64::from_le_bytes(data[at..at + 8].try_into().unwrap_or_default());
    let ([x, y], side) = frame(lap, read(YAW))?;
    let mut out = data.to_vec();
    for (at, v) in [(LOCATION, x), (LOCATION + 8, y), (SCALE, side), (SCALE + 8, side)] {
        out[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
    Some(out)
}

/// The side of the race view's picture, in its own units.
const PICTURE: f64 = 340.0;
/// How far the drawn lap may sit from where the component's square puts it, in picture units.
const SLACK: f64 = 4.0;

/// The one log line for a picture `picture_problem` finds wrong: the track is kept with its picture as drawn, the build
/// is not refused.
pub fn picture_note(track: &str, file: &str, svg: &str, lap: &[[f64; 3]]) -> Option<String> {
    picture_problem(svg, lap).map(|why| {
        format!("{track}: {file}: {why}; the track stays and its race view picture is as the addon draws it")
    })
}

/// Why the race view's `svg` doesn't show `lap` where the level's square puts it, if it doesn't: the car dots are
/// drawn by the component's square, so a picture fitted to another frame leaves them off the line.
pub fn picture_problem(svg: &str, lap: &[[f64; 3]]) -> Option<String> {
    let ([x, y], side) = frame(lap, 90.0)?;
    let d = svg
        .split("id=\"track\"")
        .nth(1)?
        .split("d=\"")
        .nth(1)?
        .split('"')
        .next()?;
    let nums: Vec<f64> = d
        .split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | 'e' | 'E' | '+')))
        .filter_map(|t| t.parse().ok())
        .collect();
    if nums.len() < 4 {
        return Some("its track path has no points".to_owned());
    }
    let (mut u0, mut u1, mut v0, mut v1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for q in nums.chunks_exact(2) {
        u0 = u0.min(q[0]);
        u1 = u1.max(q[0]);
        v0 = v0.min(q[1]);
        v1 = v1.max(q[1]);
    }
    let at = |p: &[f64; 3]| ((p[1] - y) / side * PICTURE, -(p[0] - x) / side * PICTURE);
    let (mut e0, mut e1, mut f0, mut f1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for p in lap {
        let (u, v) = at(p);
        e0 = e0.min(u);
        e1 = e1.max(u);
        f0 = f0.min(v);
        f1 = f1.max(v);
    }
    let off = [(u0, e0), (u1, e1), (v0, f0), (v1, f1)]
        .iter()
        .any(|(got, want)| (got - want).abs() > SLACK);
    off.then(|| {
        format!(
            "its lap spans x {u0:.0}..{u1:.0}, y {v0:.0}..{v1:.0}, but the level's square puts it at x {e0:.0}..{e1:.0}, \
             y {f0:.0}..{f1:.0}: redraw the pictures with tools/f1m-ue/minimap.py from this line"
        )
    })
}

/// The level with its `MiniMapComponent` fitted to `lap`; unchanged when it has none laid out as the stock ones.
pub fn refit_level(level: Vec<u8>, lap: &[[f64; 3]]) -> Result<Vec<u8>> {
    let zen = Zen::parse(&level)?;
    let Some(at) = zen.exports().iter().position(|e| e.name == "MiniMapComponent") else {
        return Ok(level);
    };
    match refit_component(zen.export_data(at)?, lap) {
        Some(data) => Ok(zen.replace_export(at, &data)?),
        None => Ok(level),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAHRAIN: &str = "0002010211072bffffff540100005401000000000000809ee8400000000020baf1c000000000000000000000000000000000000000000080564000000000000000000000000000940141000000000094014100000000009401410000000000000000";

    fn bahrain() -> Vec<u8> {
        (0..BAHRAIN.len() / 2)
            .map(|i| u8::from_str_radix(&BAHRAIN[2 * i..2 * i + 2], 16).unwrap())
            .collect()
    }

    fn f(data: &[u8], at: usize) -> f64 {
        f64::from_le_bytes(data[at..at + 8].try_into().unwrap())
    }

    fn picture(data: &[u8], p: [f64; 3]) -> (f64, f64) {
        let (x, y, yaw, side) = (
            f(data, LOCATION),
            f(data, LOCATION + 8),
            f(data, YAW),
            f(data, SCALE),
        );
        let (s, c) = yaw.to_radians().sin_cos();
        let (dx, dy) = (p[0] - x, p[1] - y);
        (
            (dx * c + dy * s) / side * 340.0,
            (-dx * s + dy * c) / side * 340.0,
        )
    }

    #[test]
    fn the_stock_bytes_read_as_bahrains_square() {
        let data = bahrain();
        assert_eq!(data.len(), SIZE);
        assert_eq!((f(&data, LOCATION), f(&data, LOCATION + 8)), (50420.0, -72610.0));
        assert_eq!((f(&data, YAW), f(&data, SCALE)), (90.0, 144000.0));
    }

    #[test]
    fn a_lap_gets_its_own_square_centred_across_and_the_margin_from_the_top() {
        let lap: Vec<[f64; 3]> = (0..200)
            .map(|i| {
                let t = i as f64 / 200.0 * std::f64::consts::TAU;
                [90000.0 * t.cos() - 20000.0, 60000.0 * t.sin() + 5000.0, 120.0]
            })
            .collect();
        let data = refit_component(&bahrain(), &lap).unwrap();
        assert_eq!(f(&data, YAW), 90.0);
        assert_eq!(f(&data, SCALE + 16), 144000.0);
        assert_eq!(f(&data, SCALE), f(&data, SCALE + 8));
        let drawn: Vec<(f64, f64)> = lap.iter().map(|p| picture(&data, *p)).collect();
        let (u0, u1) = drawn
            .iter()
            .fold((f64::MAX, f64::MIN), |m, q| (m.0.min(q.0), m.1.max(q.0)));
        let (v0, v1) = drawn
            .iter()
            .fold((f64::MAX, f64::MIN), |m, q| (m.0.min(q.1), m.1.max(q.1)));
        let m = 340.0 * MARGIN;
        assert!((u0 - (340.0 - u1)).abs() < 1e-6, "{u0} {u1}");
        assert!((v0 - m).abs() < 1e-6, "{v0}");
        assert!(
            (v1 - (340.0 - m)).abs() < 1e-6 || (u0 - m).abs() < 1e-6,
            "{u0} {v1}"
        );
        assert!(u0 >= m - 1e-6 && u1 <= 340.0 - m + 1e-6 && v1 <= 340.0 - m + 1e-6);
    }

    fn ring(side_cm: f64) -> Vec<[f64; 3]> {
        (0..200)
            .map(|i| {
                let t = i as f64 / 200.0 * std::f64::consts::TAU;
                [side_cm * t.cos(), 0.6 * side_cm * t.sin(), 0.0]
            })
            .collect()
    }

    fn drawn(lap: &[[f64; 3]], shift: f64) -> String {
        let ([x, y], side) = frame(lap, 90.0).unwrap();
        let d: Vec<String> = lap
            .iter()
            .map(|p| {
                format!(
                    "{:.2},{:.2}",
                    (p[1] - y) / side * 340.0 + shift,
                    -(p[0] - x) / side * 340.0
                )
            })
            .collect();
        format!(
            "<svg viewBox=\"0 0 340 340\"><path id=\"track\" class=\"c\" d=\"M{}\"/></svg>",
            d.join(" ")
        )
    }

    #[test]
    fn a_picture_drawn_in_the_levels_square_passes() {
        let lap = ring(90000.0);
        assert_eq!(picture_problem(&drawn(&lap, 0.0), &lap), None);
    }

    #[test]
    fn a_picture_drawn_in_another_frame_is_refused() {
        let lap = ring(90000.0);
        assert!(picture_problem(&drawn(&lap, 30.0), &lap).is_some());
        let wide: Vec<[f64; 3]> = lap.iter().map(|p| [p[0], p[1] * 0.5, 0.0]).collect();
        assert!(picture_problem(&drawn(&wide, 0.0), &lap).is_some());
    }

    #[test]
    fn a_picture_in_another_frame_is_one_log_line_that_keeps_the_track() {
        let lap = ring(90000.0);
        let note = picture_note(
            "a.f1m: track.json: track t",
            "minimap/minimap.svg",
            &drawn(&lap, 30.0),
            &lap,
        )
        .unwrap();
        assert!(
            note.starts_with("a.f1m: track.json: track t: minimap/minimap.svg: "),
            "{note}"
        );
        assert!(
            note.ends_with("the track stays and its race view picture is as the addon draws it"),
            "{note}"
        );
        assert!(!note.contains('\n'));
        assert_eq!(picture_note("t", "f", &drawn(&lap, 0.0), &lap), None);
    }

    #[test]
    fn other_layouts_and_empty_laps_are_left_alone() {
        assert!(refit_component(&bahrain()[..76], &[[0.0; 3]; 3]).is_none());
        assert!(refit_component(&bahrain(), &[]).is_none());
        assert!(refit_component(&bahrain(), &[[5.0, 5.0, 0.0]]).is_none());
    }
}
