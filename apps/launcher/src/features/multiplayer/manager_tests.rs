use swofty_core::games::f1_manager_24::multiplayer::{
    HostEdit, Link, LivePage, Loads, Look, Member, PageMember, Race, Refusal, Room, Seat,
};
use swofty_core::online::server::sign_in::Session;

use super::live_room::{Shown, between_sessions, can_edit, career_line, loads_line, seat_of, session_open};
use super::manager::{
    Access, FromInvite, Join, Leaving, Mood, View, access, can_free_team, can_get_addons, can_update_addons,
    from_invite, host_edit_news, leaving, link_line, refused, room_addons_news, room_code, sentence,
    still_asked, watch_token,
};
use super::model::OwnFix;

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
fn the_room_says_how_it_is_connected() {
    assert_eq!(link_line(&Link::Off), None);
    assert_eq!(link_line(&Link::Live), Some(("Connected".into(), Mood::Good)));
    assert_eq!(
        link_line(&Link::Down("the room's live connection dropped".into())),
        Some(("Reconnecting to the room…".into(), Mood::Waiting))
    );
    assert_eq!(
        link_line(&Link::Closed("the room closed".into())),
        Some(("The room closed.".into(), Mood::Waiting))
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
    use swofty_core::games::f1_manager_24::multiplayer::AddonAt;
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
        room_addons_news(Some(&before), Some(&after), true, false).as_deref(),
        Some("The host updated the room's addons. Get them before the next session.")
    );
    assert_eq!(
        room_addons_news(Some(&before), Some(&after), true, true).as_deref(),
        Some("The host updated the room's addons. The launcher installs them for you.")
    );
    assert_eq!(
        room_addons_news(Some(&after), Some(&room(false, vec![])), false, true).as_deref(),
        Some("The host updated the room's addons. You have every addon you need."),
        "nothing to get once one is out"
    );
    assert_eq!(room_addons_news(Some(&after), Some(&after), false, true), None);
    assert_eq!(
        room_addons_news(Some(&room(false, vec![])), Some(&after), true, true),
        None,
        "not when the launcher first reads the set"
    );
    assert_eq!(
        room_addons_news(
            Some(&room(true, vec![])),
            Some(&room(true, vec![at("a.track", "0.1.4")])),
            true,
            true
        ),
        None,
        "the host made it"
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
    assert_eq!(
        room_addons_news(Some(&with_set), Some(&first(false)), false, true),
        None
    );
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
    hosting.host = false;
    assert!(!can_update_addons(&hosting), "a player only gets them");
}

#[test]
fn the_room_card_offers_the_career_only_while_no_other_launcher_plays_it() {
    use super::manager_other::Other;
    let room = Room {
        host: true,
        loads: Some(Loads {
            slot: "save4".into(),
            team: "McLaren".into(),
            date: None,
            line: String::new(),
        }),
        ..Room::default()
    };
    let refused = Link::Down("This room is open on your other PC.".into());
    let plays = loads_line(&room).unwrap();
    for other in [Other::Playing, Other::WindowPlays, Other::PcPlays] {
        let line = career_line(&room, Some(&refused), Some(other));
        assert_eq!(Some(line.as_str()), other.game_there());
        assert!(!can_edit(false, Some(&refused), Some(other)), "{other:?}");
        assert!(
            !between_sessions(false, Some(other)),
            "no new room addons: {other:?}"
        );
    }
    let lost = Link::Down("timeout".into());
    for link in [None, Some(&Link::Live), Some(&lost)] {
        assert_eq!(career_line(&room, link, None), plays);
        assert!(can_edit(false, link, None) && !can_edit(true, link, None));
    }
    assert!(between_sessions(false, None) && !between_sessions(true, None));
    for other in [Some(Other::Window), Some(Other::Pc), None] {
        assert_eq!(session_open(false, other), None, "{other:?}");
        assert_eq!(session_open(true, other), Some("Close F1 Manager 2024 first"));
    }
    for other in [Other::Playing, Other::WindowPlays, Other::PcPlays] {
        assert_eq!(
            session_open(true, Some(other)),
            other.game_there(),
            "the game to close"
        );
    }
    let closed = Link::Closed("the room closed".into());
    assert_ne!(career_line(&room, Some(&closed), None), plays);
    assert!(!can_edit(false, Some(&closed), None));
}

#[test]
fn the_room_card_says_which_career_play_opens() {
    let room = |date: Option<&str>| Room {
        loads: Some(Loads {
            slot: "save4".into(),
            team: "McLaren".into(),
            date: date.map(str::to_owned),
            line: String::new(),
        }),
        ..Room::default()
    };
    let line = loads_line(&room(Some("2024-03-03"))).unwrap();
    for part in ["by itself", "McLaren", "2024", "or later", "save4"] {
        assert!(line.contains(part), "{line}");
    }
    let undated = loads_line(&room(None)).unwrap();
    assert!(undated.contains("McLaren (save4)"), "{undated}");
    assert_eq!(loads_line(&Room::default()), None);
}

#[test]
fn a_playing_rooms_connection_outlasts_an_answer_that_the_account_is_not_cleared() {
    let session = |cleared: Option<bool>| -> Session {
        let games = cleared.map(|c| serde_json::json!({ "f1_25": true, "f1_manager_24": c }));
        serde_json::from_value(serde_json::json!({
            "token": "tok", "id": "1", "name": "Ari", "allowed": true, "allowed_games": games
        }))
        .unwrap()
    };
    let token = |s: Session, playing| watch_token(Some(&s), playing);
    assert_eq!(token(session(Some(false)), true).as_deref(), Some("tok"));
    assert_eq!(token(session(Some(false)), false), None);
    for playing in [true, false] {
        assert_eq!(token(session(Some(true)), playing).as_deref(), Some("tok"));
        assert_eq!(token(session(None), playing).as_deref(), Some("tok"));
        assert_eq!(watch_token(None, playing), None, "signed out or banned");
    }
}

#[test]
fn the_room_names_the_connected_players_whose_module_is_older() {
    let member = |user: &str, name: &str| Member {
        user: user.into(),
        name: name.into(),
        ..Member::default()
    };
    let mut view = View {
        room: Some(Room {
            user: "1".into(),
            members: vec![member("1", "Ann"), member("2", "Bob"), member("3", "Cat")],
            ..Room::default()
        }),
        online: [
            ("1".to_owned(), true),
            ("2".to_owned(), true),
            ("3".to_owned(), false),
        ]
        .into(),
        ..View::default()
    };
    assert_eq!(view.older_line(), None);
    let before = View {
        own_fix: OwnFix::Restart,
        ..View::default()
    };
    view.own_fix = OwnFix::Restart;
    for view in [&before, &view] {
        assert_eq!(
            view.older_line().as_deref(),
            Some("Newer room software is out. Restart the launcher to get it."),
            "nobody in the room is behind the others, and all of them are behind the server"
        );
    }
    view.running = true;
    assert_eq!(
        view.older_line().as_deref(),
        Some("Newer room software is out. Restart the launcher after this session to get it.")
    );
    (view.running, view.own_fix) = (false, OwnFix::Nothing);
    view.outdated = vec!["2".into(), "3".into()];
    assert_eq!(
        view.older_line().as_deref(),
        Some("Older room software: Bob. Restarting or updating their launcher may help.")
    );
    view.outdated.push("1".into());
    view.own_fix = OwnFix::Restart;
    assert!(
        view.older_line()
            .unwrap()
            .ends_with("Restart the launcher to update it.")
    );
    let race = LivePage {
        race: Some(Race {
            session: Some("race".into()),
            ..Race::default()
        }),
        ..LivePage::default()
    };
    for (running, live) in [(true, None), (false, Some(race.clone())), (true, Some(race))] {
        (view.running, view.live) = (running, live);
        view.own_fix = OwnFix::Restart;
        assert!(
            view.older_line()
                .unwrap()
                .ends_with("Restart the launcher after this session to update it.")
        );
        view.own_fix = OwnFix::UpdateLauncher;
        assert!(
            view.older_line()
                .unwrap()
                .ends_with("Update the launcher after this session.")
        );
        view.own_fix = OwnFix::Nothing;
        assert!(
            view.older_line()
                .unwrap()
                .ends_with("their launcher after this session may help.")
        );
    }
    (view.running, view.live) = (false, Some(LivePage::default()));
    view.own_fix = OwnFix::UpdateLauncher;
    assert!(view.older_line().unwrap().ends_with("Update the launcher."));
    view.own_fix = OwnFix::Nothing;
    assert!(
        view.older_line()
            .unwrap()
            .starts_with("Older room software: Bob.")
    );
}

#[test]
fn a_friends_room_is_joined_from_a_closed_room_at_once_and_from_an_open_one_or_a_running_game_after_asking() {
    let old = Room {
        code: "F1-OLD001".into(),
        ..Room::default()
    };
    let closed = Link::Closed("the host closed the room".into());
    let first = |room: Option<&Room>, link: Option<&Link>, running: bool| {
        from_invite(room, link, running, "F1-NEW001")
    };
    assert_eq!(first(None, None, false), FromInvite::Look);
    assert_eq!(first(None, None, true), FromInvite::Look);
    assert_eq!(first(Some(&old), Some(&closed), false), FromInvite::Switch);
    assert_eq!(
        first(Some(&old), Some(&closed), true),
        FromInvite::Ask,
        "its game runs"
    );
    let hosted = Room {
        host: true,
        ..old.clone()
    };
    for running in [false, true] {
        assert_eq!(first(Some(&hosted), Some(&closed), running), FromInvite::Ask);
        assert_eq!(first(Some(&hosted), Some(&Link::Live), running), FromInvite::Ask);
    }
    assert_eq!(leaving(true, Some(&closed)), Leaving::Unsaved);
    assert_eq!(leaving(true, Some(&Link::Live)), Leaving::Closes);
    assert_eq!(leaving(false, Some(&closed)), Leaving::Leaves);
    assert_eq!(leaving(false, Some(&Link::Live)), Leaving::Leaves);
    for unsure in [None, Some(Link::Connecting), Some(Link::Down("lost".into()))] {
        assert_eq!(leaving(true, unsure.as_ref()), Leaving::Unsure, "{unsure:?}");
    }
    for open in [
        None,
        Some(Link::Connecting),
        Some(Link::Live),
        Some(Link::Down("lost".into())),
    ] {
        assert_eq!(
            first(Some(&old), open.as_ref(), false),
            FromInvite::Ask,
            "{open:?}"
        );
        assert_eq!(
            first(Some(&old), open.as_ref(), true),
            FromInvite::Ask,
            "{open:?}"
        );
    }
    assert_eq!(
        from_invite(Some(&old), Some(&closed), true, "F1-OLD001"),
        FromInvite::Here
    );
}

#[test]
fn a_seat_says_who_is_in_the_room_while_no_game_runs() {
    let seat = |team: Option<i64>| Member {
        user: "2".into(),
        team,
        ..Member::default()
    };
    let shown = |page: Option<&LivePage>, here: Option<bool>, team| {
        let online = here.map(|on| ("2".to_owned(), on)).into_iter().collect();
        seat_of(page, &online, &seat(team)).0
    };
    let away = Shown::Live(Seat::Away);
    assert_eq!(shown(None, Some(true), Some(3)), Shown::InRoom);
    assert_eq!(shown(None, Some(true), None), Shown::InRoom);
    assert_eq!(shown(None, Some(false), None), Shown::Choosing);
    assert_eq!(shown(None, Some(false), Some(3)), away, "the connection dropped");
    assert_eq!(shown(None, None, None), away, "in the career and not in the room");

    let page = |connected: bool| LivePage {
        members: vec![PageMember {
            id: "2".into(),
            connected,
            ping_ms: Some(20),
            ..PageMember::default()
        }],
        ..LivePage::default()
    };
    assert_eq!(
        shown(Some(&page(true)), Some(true), Some(3)),
        Shown::Live(Seat::InGame)
    );
    assert_eq!(shown(Some(&page(false)), Some(false), None), Shown::Choosing);
    assert_eq!(shown(Some(&page(false)), None, Some(3)), away);
}

#[test]
fn a_player_who_comes_back_finds_their_team_picked_and_only_an_away_ones_can_be_freed() {
    let mut join = Join::default();
    let mine = serde_json::from_value(serde_json::json!({ "code": "F1-ABC123", "mine": 3 })).unwrap();
    join.took(mine, Vec::new());
    assert_eq!(join.team, Some(3));
    join.took(Look::default(), Vec::new());
    assert_eq!(join.team, None, "another room's team");

    let read = |keeps: bool, host: bool| -> Room {
        serde_json::from_value(serde_json::json!({
            "host": host, "keeps_teams": keeps, "members": [
                { "user": "a", "host": true, "team": 1, "away": false },
                { "user": "b", "team": 2, "away": true },
                { "user": "c", "team": 3, "away": false },
                { "user": "d", "team": null, "away": true },
            ],
        }))
        .unwrap()
    };
    let can = |room: Room| -> Vec<bool> {
        let members = room.members.iter();
        members.map(|m| can_free_team(&room, m)).collect()
    };
    assert_eq!(can(read(true, true)), [false, true, false, false]);
    assert_eq!(can(read(false, true)), [false; 4], "an older module");
    assert_eq!(can(read(true, false)), [false; 4], "a guest");
}

#[test]
fn the_question_before_freeing_a_team_goes_once_it_can_no_longer_be_freed() {
    let read = |away: bool, team: Option<i64>| -> Room {
        serde_json::from_value(serde_json::json!({
            "host": true, "keeps_teams": true,
            "members": [{ "user": "b", "team": team, "away": away }],
        }))
        .unwrap()
    };
    let asked = || Some("b".to_owned());
    assert_eq!(still_asked(asked(), Some(&read(true, Some(2)))), asked());
    assert_eq!(
        still_asked(asked(), Some(&read(false, Some(2)))),
        None,
        "they are back"
    );
    assert_eq!(
        still_asked(asked(), Some(&read(true, None))),
        None,
        "no team left"
    );
    assert_eq!(
        still_asked(Some("c".to_owned()), Some(&read(true, Some(2)))),
        None
    );
    assert_eq!(still_asked(asked(), None), None);
    assert_eq!(still_asked(None, Some(&read(true, Some(2)))), None);
}
