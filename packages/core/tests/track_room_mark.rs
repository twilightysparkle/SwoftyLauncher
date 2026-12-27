//! The room mark of the raised track limit. It belongs to the process, so its test has one of its own.
#![cfg(unix)]

use std::io::Write;

use swofty_core::build_support::BUILD_1_0_145;
use swofty_core::store::Store;
use swofty_core::tracks::{KeptTo64, TrackRoom, start_line, starting_room};

#[test]
fn a_start_marked_as_a_rooms_holds_64_tracks_and_says_so() {
    let root = std::env::temp_dir().join(format!("swofty-track-room-mark-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = root.join("game");
    std::fs::create_dir_all(&game).unwrap();
    let (size, stamp) = BUILD_1_0_145;
    let mut pe = vec![0u8; 0x200];
    pe[..2].copy_from_slice(b"MZ");
    pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    pe[0x88..0x8c].copy_from_slice(&stamp.to_le_bytes());
    let mut exe = std::fs::File::create(game.join(swofty_core::GAME_EXE)).unwrap();
    exe.write_all(&pe).unwrap();
    exe.set_len(size).unwrap();

    let store = Store::new(root.join("data"));
    let switch = |value: &str| {
        let mut config = store.config();
        config
            .launch
            .env
            .insert("SWOFTY_TRACK_LIMIT_GUARD".into(), value.into());
        store.save_config(&config).unwrap();
    };
    let room = || TrackRoom::for_build(&store, "default", &game, false);
    let line = || start_line(&store, "default", &game);

    switch("0");
    for marked in [true, false] {
        starting_room(marked);
        assert_eq!((room(), line()), ((TrackRoom::Listed, None), None));
    }

    switch("1");
    assert_eq!(room(), (TrackRoom::StatIds, None));
    let alone = line().unwrap();
    assert!(
        alone.contains("not marked as a room's") && alone.contains("254 tracks"),
        "{alone}"
    );
    starting_room(true);
    assert_eq!(room(), (TrackRoom::Listed, Some(KeptTo64::Room)));
    let hosted = line().unwrap();
    assert!(
        hosted.contains("this start, marked as a room's") && hosted.contains("64 tracks"),
        "{hosted}"
    );
    starting_room(false);
    assert_eq!(room(), (TrackRoom::StatIds, None));
    std::fs::remove_dir_all(&root).ok();
}
