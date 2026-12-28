//! A setup as the car shows it: its pose, its paint and the band on its tyres.

use gpui_kit::{Hsla, Rgba};
use swofty_preview::car::{Pose, Vec3};

use crate::features::online::model::Setup;

/// Paint by a word of the car's name; the first match counts.
const PAINTS: [(&str, u32); 27] = [
    ("mclaren", 0xe86f00),
    ("ferrari", 0xc00d0d),
    ("mercedes", 0x9fb3b8),
    ("racing bulls", 0xd6dcea),
    ("red bull", 0x18306e),
    ("aston", 0x00594f),
    ("alpine", 0x0a66b8),
    ("williams", 0x1550b8),
    ("haas", 0xb9bdc4),
    ("audi", 0x9c1f16),
    ("cadillac", 0x4a4d55),
    ("sauber", 0x1f9e3d),
    ("alphatauri", 0x24405f),
    ("toro rosso", 0x1a3f9c),
    ("alfa", 0x8c1220),
    ("force india", 0xd9772b),
    ("racing point", 0xd886b4),
    ("renault", 0xd9b400),
    ("lotus", 0x9c7a2c),
    ("brawn", 0xc3cf2e),
    ("bmw", 0xc8ccd4),
    ("toyota", 0xc4343a),
    ("honda", 0xc9cfd4),
    ("marussia", 0xb01c22),
    ("manor", 0x2458a8),
    ("caterham", 0x0c5c34),
    ("virgin", 0x7d1218),
];
const SILVER: u32 = 0x9aa0a8;
/// The studio's lights wash out paint lighter than this.
const LIGHTEST: f32 = 0.2;

pub(super) fn linear(c: Hsla) -> Vec3 {
    let c = Rgba::from(c);
    [c.r, c.g, c.b].map(|v| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
}

pub(super) fn paint(car: &str) -> Vec3 {
    let car = car.to_lowercase().replace('_', " ");
    let hex = PAINTS
        .iter()
        .find(|(word, _)| car.contains(word))
        .map_or(SILVER, |(_, c)| *c);
    let c = linear(gpui_kit::rgb(hex).into());
    let light = c[0] * 0.21 + c[1] * 0.72 + c[2] * 0.07;
    c.map(|v| v * (LIGHTEST / light).min(1.))
}

pub(super) fn tyre(setup: &Setup) -> [f32; 4] {
    let hex = match setup.compound.as_deref().map(str::to_lowercase).as_deref() {
        Some("soft") => 0xff2a2a,
        Some("medium") => 0xffd21f,
        Some("hard") => 0xf2f2f2,
        Some("inter") => 0x35c14a,
        Some("wet") => 0x2f7df0,
        _ => return [0.5, 0.5, 0.5, 0.],
    };
    let [r, g, b] = linear(gpui_kit::rgb(hex).into());
    [r, g, b, 1.]
}

pub(super) fn pose(s: &Setup) -> Pose {
    let d = Pose::default();
    let v = |key: &str, or: f32| s.get(key).unwrap_or(or);
    Pose {
        front_wing: v("front_wing", d.front_wing),
        rear_wing: v("rear_wing", d.rear_wing),
        front_camber: v("front_camber", d.front_camber),
        rear_camber: v("rear_camber", d.rear_camber),
        front_toe: v("front_toe", d.front_toe),
        rear_toe: v("rear_toe", d.rear_toe),
        front_ride_height: v("front_ride_height", d.front_ride_height),
        rear_ride_height: v("rear_ride_height", d.rear_ride_height),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_team_is_found_in_a_car_name_and_an_unknown_car_is_silver() {
        assert_eq!(paint("mclaren_26"), paint("McLaren MP4-26"));
        assert_ne!(paint("racing bulls"), paint("red bull rb18"));
        assert_eq!(paint(""), paint("some car"));
    }

    #[test]
    fn a_missing_compound_shows_no_band() {
        assert_eq!(tyre(&Setup::default())[3], 0.);
        let soft = Setup {
            compound: Some("Soft".into()),
            ..Setup::default()
        };
        assert_eq!(tyre(&soft)[3], 1.);
    }
}
