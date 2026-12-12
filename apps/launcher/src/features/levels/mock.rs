//! The levels server's list under `SWOFTY_SOCIAL_MOCK` in a debug build: levels uploaded by the made-up players of
//! `swofty_core::social::mock`, so profiles and the Levels page show them without a server. Four reuse the ids of
//! levels on the real server, whose thumbnails load from it.

use swofty_core::game::GameId;
use swofty_core::games::overcooked_2::levels::api::{Level, Uploader};
use swofty_core::games::overcooked_2::levels::{Base, Envelope, Players};
use swofty_core::social::mock;

/// One made-up level: its id, name, kitchen (scene and title), uploader handle, plays, stars and last update.
type Made = (
    &'static str,
    &'static str,
    (&'static str, &'static str),
    &'static str,
    u64,
    u64,
    &'static str,
);

const MADE: &[Made] = &[
    (
        "d6e0ca7ab001",
        "Rat Run",
        ("s_wizard_3_2", "Wizard 3-3"),
        "jordi",
        412,
        37,
        "2026-12-10T19:02:00Z",
    ),
    (
        "5a11ab0a7e01",
        "Sky Galley",
        ("s_balloon_5_2", "5-2"),
        "jordi",
        268,
        21,
        "2026-12-08T11:40:00Z",
    ),
    (
        "f07e0f0a6e01",
        "Molten Forge",
        ("s_mine_4_6", "Mine 4-6"),
        "jordi",
        190,
        12,
        "2026-12-05T08:15:00Z",
    ),
    (
        "a1b2c3d4e5f6",
        "Hatch Panic",
        ("Scene_World1_Level4", "1-4"),
        "jordi",
        77,
        5,
        "2026-11-30T21:30:00Z",
    ),
    (
        "b2c3d4e5f6a1",
        "Conveyor Chaos",
        ("Scene_World2_Level2", "2-2"),
        "jordi",
        31,
        2,
        "2026-11-22T16:05:00Z",
    ),
    (
        "c10cb4ce7001",
        "Clockwork Bakery",
        ("s_wizard_3_1", "Wizard 3-1"),
        "swofty",
        54,
        6,
        "2026-12-01T17:19:01Z",
    ),
    (
        "c3d4e5f6a1b2",
        "Two Kitchens",
        ("Scene_World1_Level1", "1-1"),
        "swofty",
        12,
        1,
        "2026-11-18T10:00:00Z",
    ),
    (
        "d4e5f6a1b2c3",
        "Night Shift",
        ("Scene_World3_Level4", "3-4"),
        "ashton_r",
        8,
        0,
        "2026-12-11T23:45:00Z",
    ),
];

/// The made-up levels, in the order the server lists them.
pub(super) fn levels() -> Vec<Level> {
    MADE.iter()
        .map(|&(id, name, (scene, title), handle, plays, stars, updated)| {
            let who = mock::card(handle).unwrap_or_default();
            Level {
                envelope: Envelope {
                    schema: 1,
                    game: GameId::Overcooked2.id().into(),
                    id: id.into(),
                    name: name.into(),
                    description: String::new(),
                    author: who.name.clone(),
                    version: 1,
                    base: Base {
                        scene: scene.into(),
                        title: title.into(),
                    },
                    players: Players { min: 1, max: 4 },
                    time_limit: Some(210),
                    core: None,
                    addons: Vec::new(),
                },
                uploader: Uploader {
                    id: who.id,
                    name: who.name,
                    avatar: None,
                },
                uploaded: updated.into(),
                updated: updated.into(),
                downloads: plays / 3,
                plays,
                stars,
                size: 0,
                sha256: String::new(),
            }
        })
        .collect()
}
