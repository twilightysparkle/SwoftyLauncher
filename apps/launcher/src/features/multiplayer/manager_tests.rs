use swofty_core::games::f1_manager_24::multiplayer::{HostEdit, Link, Refusal, Room, Standing};

use super::manager::{
    Access, Mood, access, can_get_addons, can_update_addons, host_edit_news, link_line, missing_line,
    refused, room_addons_news, room_code, sentence, standing_word, synced_line,
};

#[test]
fn the_section_opens_for_anyone_signed_in_unless_the_server_refuses_the_account() {
    assert_eq!(access(false, None), Access::SignedOut);
    assert_eq!(access(false, Some(true)), Access::SignedOut);
    assert_eq!(
        access(true, None),
        Access::Open,
        "a server before the per-game gate"
    );
    assert_eq!(access(true, Some(true)), Access::Open);
    assert_eq!(access(true, Some(false)), Access::Denied);
}

#[test]
fn an_old_server_and_a_refused_account_close_the_section_and_other_refusals_pass() {
    let refusal = |status: u16, reason: &str, message: &str| Refusal {
        status,
        reason: reason.into(),
        message: message.into(),
    };
    assert_eq!(
        refused(&refusal(
            400,
            "unsupported",
            "the room server doesn't support F1 Manager 2024 multiplayer yet"
        ))
        .as_deref(),
        Some("The room server doesn't support F1 Manager 2024 multiplayer yet.")
    );
    assert_eq!(
        refused(&refusal(
            403,
            "not_allowed",
            "your Discord account does not have F1 Manager 2024 multiplayer access"
        ))
        .as_deref(),
        Some("Your Discord account does not have F1 Manager 2024 multiplayer access.")
    );
    assert_eq!(refused(&refusal(0, "", "couldn't reach the server")), None);
    assert_eq!(refused(&refusal(502, "", "bad gateway")), None);
    assert_eq!(sentence("  done!  "), "Done!");
    assert_eq!(sentence(""), "");
}

#[test]
fn the_room_says_how_each_player_stands_and_how_it_is_connected() {
    assert_eq!(standing_word(Standing::Host).1, Mood::Good);
    assert_eq!(standing_word(Standing::Current), ("Up to date", Mood::Good));
    assert_eq!(standing_word(Standing::Waiting).1, Mood::Waiting);
    assert_eq!(standing_word(Standing::Behind).1, Mood::Waiting);
    assert_eq!(standing_word(Standing::Nothing).1, Mood::Muted);

    assert_eq!(link_line(&Link::Off), None);
    assert_eq!(link_line(&Link::Live), Some(("Connected".into(), Mood::Good)));
    assert_eq!(
        link_line(&Link::Down("the room's live connection dropped".into())),
        Some((
            "Reconnecting: The room's live connection dropped.".into(),
            Mood::Waiting
        ))
    );
    assert_eq!(
        link_line(&Link::Closed("the room closed".into())),
        Some(("The room closed.".into(), Mood::Waiting))
    );
}

#[test]
fn the_last_sync_reads_as_what_it_did_and_how_long_ago() {
    let mut room = Room::default();
    assert_eq!(synced_line(&room, 1_000), "Not synced yet.");
    room.status = "took version 4 (day 45740)".into();
    room.at = 1_000;
    assert_eq!(synced_line(&room, 1_030), "Took version 4 (day 45740) · just now");
    assert_eq!(
        synced_line(&room, 1_000 + 5 * 60),
        "Took version 4 (day 45740) · 5 min ago"
    );
    assert_eq!(
        synced_line(&room, 1_000 + 3 * 3600),
        "Took version 4 (day 45740) · 3 h ago"
    );
}

#[test]
fn a_links_code_reads_as_the_room_server_keeps_it() {
    assert_eq!(room_code(" f1-abc123 "), "F1-ABC123");
    assert_eq!(room_code("abc123"), "F1-ABC123");
    assert_eq!(room_code("F1-ABC123"), "F1-ABC123");
}

#[test]
fn a_player_is_told_once_of_each_host_edit_they_take() {
    let room = |host, edits: &[(u64, &str)]| Room {
        code: "F1-ABC123".into(),
        host,
        edits: edits
            .iter()
            .map(|(version, summary)| HostEdit {
                version: *version,
                at: 0,
                summary: (*summary).into(),
            })
            .collect(),
        ..Room::default()
    };
    let before = room(false, &[]);
    let after = room(false, &[(4, "ferrari: balance")]);
    assert_eq!(
        host_edit_news(Some(&before), Some(&after)).as_deref(),
        Some("The host edited the career: Ferrari: balance.")
    );
    assert_eq!(host_edit_news(Some(&after), Some(&after)), None);
    assert_eq!(
        host_edit_news(None, Some(&after)),
        None,
        "not on the launcher's first look"
    );
    assert_eq!(
        host_edit_news(Some(&room(true, &[])), Some(&room(true, &[(4, "x")]))),
        None,
        "the host made it"
    );
    assert_eq!(
        host_edit_news(Some(&after), Some(&room(false, &[(4, "x"), (6, "")]))).as_deref(),
        Some("The host edited the career.")
    );
}

#[test]
fn a_player_is_told_when_the_host_updates_the_rooms_addons_and_what_is_missing() {
    use swofty_core::games::f1_manager_24::multiplayer::{AddonAt, MissingAddon};
    let at = |id: &str, version: &str| AddonAt {
        id: id.into(),
        version: version.into(),
    };
    let room = |host, addons: Vec<AddonAt>| Room {
        code: "F1-ABC123".into(),
        host,
        addons,
        room_addons: true,
        ..Room::default()
    };
    let before = room(false, vec![at("a.track", "0.1.3")]);
    let after = room(false, vec![at("a.track", "0.1.4")]);
    assert_eq!(
        room_addons_news(Some(&before), Some(&after)).as_deref(),
        Some("The host updated the room's addons. Get them before the next session.")
    );
    assert_eq!(room_addons_news(Some(&after), Some(&after)), None);
    assert_eq!(
        room_addons_news(Some(&room(false, vec![])), Some(&after)),
        None,
        "not when the launcher first reads the set"
    );
    assert_eq!(
        room_addons_news(
            Some(&room(true, vec![])),
            Some(&room(true, vec![at("a.track", "0.1.4")]))
        ),
        None,
        "the host made it"
    );
    let missing = [
        MissingAddon {
            id: "a.track".into(),
            version: "0.1.4".into(),
            have: Some("0.1.3".into()),
        },
        MissingAddon {
            id: "b.cars".into(),
            version: "1.0.0".into(),
            have: None,
        },
    ];
    assert_eq!(
        missing_line(&missing),
        "a.track 0.1.4 (you have 0.1.3), b.cars 1.0.0"
    );
}

#[test]
fn a_room_from_the_first_published_module_offers_no_room_addons() {
    use swofty_core::games::f1_manager_24::multiplayer::{AddonAt, Look};
    let first = |host: bool| -> Room {
        serde_json::from_value(serde_json::json!({
            "code": "F1-ABC123", "name": "Room", "host": host, "user": "100", "career": "c1",
            "career_key": "K1", "slot": "/saves/save1.sav", "team": 2, "version": 3, "members": [],
        }))
        .unwrap()
    };
    assert!(!can_update_addons(&first(true)));
    let mut with_set = first(false);
    with_set.addons = vec![AddonAt {
        id: "a.track".into(),
        version: "0.1.4".into(),
    }];
    assert_eq!(room_addons_news(Some(&with_set), Some(&first(false))), None);
    let look: Look = serde_json::from_value(serde_json::json!({
        "code": "F1-ABC123", "name": "Room", "host": "Host", "shared": true,
        "problems": ["turn on the host's addons first, at the host's versions: a.track 0.1.4"],
        "choices": [],
    }))
    .unwrap();
    assert!(!can_get_addons(&look), "no Get room addons in the join dialog");
    let now = Look {
        room_addons: true,
        ..look.clone()
    };
    assert!(can_get_addons(&now));
    assert!(!can_get_addons(&Look {
        problems: vec![],
        ..now
    }));
    let mut hosting = first(true);
    hosting.room_addons = true;
    assert!(can_update_addons(&hosting));
}
