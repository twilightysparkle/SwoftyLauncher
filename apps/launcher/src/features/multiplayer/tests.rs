use std::collections::HashSet;
use std::time::{Duration, Instant};

use swofty_core::online::multiplayer::types::{
    GameStatus, MemberStage, MemberState, MemberStats, Phase, PrintMatch, Problem, RelayStatus, Role,
    RoomAddon, RoomAddons, RoomMode, RoomSettings, RoomSummary, Rtt, Screen, SessionState, SessionStep,
    StepState, User,
};

use swofty_core::online::multiplayer::matching::ROOM_PROFILE;
use swofty_core::profile::VANILLA;
use swofty_core::store::Store;

use super::model::{
    GameState, OwnPrint, RETURN_WAIT, Start, Tile, Tone, content_check, content_word, exit_leaves,
    exit_notice, frozen_members, joined, member_word, own_room, refusal, refusal_text, restart_ok_text,
    return_failed, room_meta_players, room_tiles, round_trip_ms,
};
use super::model::{
    ROOM_NAME_MAX, RoomFocus, StepCard, StepRow, closed_subtitle, default_room_name, fit_room_name,
    fix_lines, game_after_room, leaves_on_exit, lobby_hint, repeats, room_focus, shows_ad, starting,
    step_title,
};
use super::state::{
    Lobby, join_local, outro_wait, room_sizes, starts_on_room_profile, unasked, vanilla_local,
    vanilla_room_note,
};
use swofty_core::game_folder::reading::ReadWatch;
use swofty_core::online::multiplayer::types::RoomContent;

#[test]
fn a_problem_reads_with_or_without_its_detail() {
    let read = |json: &str| serde_json::from_str::<Problem>(json).unwrap();
    assert_eq!(
        read(r#"{"text":"Simplified doesn't match the host's.","retry":false}"#).detail,
        None
    );
    let said = read(
        r#"{"text":"Simplified doesn't match the host's.","retry":false,"detail":"Its build step made more."}"#,
    );
    assert_eq!(said.detail.as_deref(), Some("Its build step made more."));
    assert!(
        !serde_json::to_string(&read(r#"{"text":"x","retry":true}"#))
            .unwrap()
            .contains("detail")
    );
}

#[test]
fn a_cancelled_join_leaves_the_saved_room_profile_as_it_is() {
    let root = std::env::temp_dir().join(format!("swofty-cancelled-join-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let store = swofty_core::store::Store::new(root.join("data"));
    store.create_profile("mine", None).unwrap();
    let no_game = root.join("no game");
    let file = store.profiles_dir().join(format!("{ROOM_PROFILE}.json"));
    assert!(!file.exists());

    let cancelled = ReadWatch::default();
    cancelled.stop();
    let (read, roomed) = join_local(&store, "mine", &no_game, &cancelled);
    assert!(read.is_err() && !roomed);
    assert!(!file.exists(), "a cancelled join writes no room profile");

    let (read, roomed) = join_local(&store, "mine", &no_game, &ReadWatch::default());
    assert!(read.is_err() && roomed);
    assert!(
        file.exists(),
        "one that goes on writes it for a profile that doesn't read"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn vanilla_starts_a_race_room_on_the_room_profile_and_a_career_as_before() {
    let create = |mode| {
        Start::Create(RoomSettings {
            mode,
            ..RoomSettings::default()
        })
    };
    let race = create(RoomMode::Race);
    for start in [
        &race,
        &Start::Return("F1-ABC123".into()),
        &Start::Join("F1-ABC123".into()),
    ] {
        assert!(starts_on_room_profile("vanilla", start));
        assert!(!starts_on_room_profile("mine", start));
    }
    assert!(!starts_on_room_profile("vanilla", &create(RoomMode::Career)));
}

#[test]
fn a_room_for_vanilla_plays_a_profile_with_the_loader_and_nothing_on() {
    let root = std::env::temp_dir().join(format!("swofty-vanilla-room-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = root.join("game");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::write(game.join(swofty_core::GAME_EXE), "exe").unwrap();
    let store = Store::new(root.join("data"));
    store.create_profile("mine", None).unwrap();
    let vanilla = store.profile(VANILLA).unwrap();

    let cancelled = ReadWatch::default();
    cancelled.stop();
    assert!(vanilla_local(&store, &game, &cancelled).is_err());
    let file = store.profiles_dir().join(format!("{ROOM_PROFILE}.json"));
    assert!(!file.exists(), "a cancelled start writes no room profile");

    vanilla_local(&store, &game, &ReadWatch::default()).unwrap();
    let room = store.profile(ROOM_PROFILE).unwrap();
    assert!(!room.is_vanilla(), "a vanilla build leaves the loader out");
    let core = swofty_core::addons::builtin::CORE_ID;
    assert!(room.enabled().eq([core]), "only the launcher's own core is on");
    assert_eq!(store.profile(VANILLA).unwrap(), vanilla);

    for own in [core, swofty_core::updates::managed::ID] {
        store
            .update_profile(ROOM_PROFILE, |p| p.set_enabled(own, true))
            .unwrap();
    }
    assert!(vanilla_room_note(&store, VANILLA, Some(ROOM_PROFILE)).is_some());
    assert_eq!(vanilla_room_note(&store, "mine", Some(ROOM_PROFILE)), None);
    assert_eq!(vanilla_room_note(&store, VANILLA, Some("-career")), None);
    assert_eq!(vanilla_room_note(&store, VANILLA, None), None);
    store
        .update_profile(ROOM_PROFILE, |p| p.set_enabled("t.hosts", true))
        .unwrap();
    assert_eq!(
        vanilla_room_note(&store, VANILLA, Some(ROOM_PROFILE)),
        None,
        "the host's addons are on"
    );
    std::fs::remove_dir_all(&root).ok();
}

fn status(screen: Screen) -> GameStatus {
    GameStatus {
        screen,
        in_session: false,
        role: Role::None,
        configured: false,
        self_member: 0,
        base: 0,
        cover: None,
        room_failed: None,
        content: None,
    }
}

fn addon(id: &str, name: &str) -> RoomAddon {
    RoomAddon {
        id: id.into(),
        name: name.into(),
        ..RoomAddon::default()
    }
}

fn room(members: u32, max: u32, digest: Option<&str>) -> RoomSummary {
    RoomSummary {
        code: "F1-7KQ2MX".into(),
        name: "Sunday league".into(),
        host: User {
            id: "u1".into(),
            name: "swofty".into(),
            avatar: None,
        },
        members,
        max_members: max,
        category: "f1-2026".into(),
        mode: RoomMode::Race,
        digest: digest.map(str::to_owned),
        addons: Some(RoomAddons {
            count: 4,
            tracks: vec!["Okayama".into()],
            list: vec![
                addon("a.tracks", "Okayama"),
                addon("b.cars", "2026 Cars"),
                addon("c.hud", "Timing HUD"),
            ],
            ..RoomAddons::default()
        }),
        created_at: 0,
        players: Vec::new(),
    }
}

fn session(phase: Phase, host: bool) -> SessionState {
    SessionState {
        phase,
        host,
        room: None,
        self_member: None,
        members: Vec::new(),
        mismatches: Vec::new(),
        lobby_connected: true,
        relay: None,
        base: None,
        bridge: None,
        game: None,
        last_error: None,
        launch: None,
        content: RoomContent::default(),
        career: None,
        steps: Vec::new(),
        progress: None,
        problem: None,
    }
}

fn member(connected: bool, stage: Option<MemberStage>) -> MemberState {
    MemberState {
        id: "u2".into(),
        name: "Max".into(),
        avatar: None,
        number: 2,
        ip: "10.77.0.2".into(),
        host: false,
        me: false,
        connected,
        fingerprint: PrintMatch::Matches,
        relay: RelayStatus::Ready,
        stage,
        frozen: false,
        traffic: None,
        outdated: false,
        other_copies: Vec::new(),
        lost_until: None,
    }
}

#[test]
fn shows_the_round_trip_to_a_connected_member_once_their_bridge_answered() {
    let mut m = member(true, Some(MemberStage::InLobby));
    assert_eq!(round_trip_ms(&m), None);
    m.traffic = Some(MemberStats {
        probes_out: 3,
        ..MemberStats::default()
    });
    assert_eq!(round_trip_ms(&m), None);
    m.traffic = Some(MemberStats {
        probes_out: 9,
        rtt: Some(Rtt {
            last_us: 51_000,
            min_us: 47_200,
            smoothed_us: 48_500,
            samples: 9,
        }),
        ..MemberStats::default()
    });
    assert_eq!(round_trip_ms(&m), Some(49));
    m.connected = false;
    assert_eq!(round_trip_ms(&m), None);
    m.connected = true;
    m.me = true;
    assert_eq!(round_trip_ms(&m), None);
}

#[test]
fn reads_member_traffic_with_and_without_round_trips() {
    let before: MemberStats = serde_json::from_value(serde_json::json!({
        "packets_out": 1, "bytes_out": 2, "packets_in": 3, "bytes_in": 4,
    }))
    .unwrap();
    assert_eq!((before.packets_in, before.probes_out, before.rtt), (3, 0, None));
    let now: MemberStats = serde_json::from_value(serde_json::json!({
        "packets_out": 1, "bytes_out": 2, "packets_in": 3, "bytes_in": 4, "probes_out": 9,
        "rtt": {"last_us": 270_000, "min_us": 268_000, "smoothed_us": 271_000, "samples": 8},
    }))
    .unwrap();
    assert_eq!(now.rtt.map(|r| (r.smoothed_us, r.samples)), Some((271_000, 8)));
}

#[test]
fn names_where_the_game_is() {
    assert_eq!(
        GameState::of(false, Some(&status(Screen::MainMenu))),
        GameState::NotRunning
    );
    assert_eq!(
        GameState::of(true, Some(&status(Screen::MainMenu))),
        GameState::MainMenu
    );
    assert_eq!(
        GameState::of(true, Some(&status(Screen::LanLobby))),
        GameState::LanLobby
    );
    assert_eq!(GameState::of(true, Some(&status(Screen::Other))), GameState::Busy);
    assert_eq!(GameState::of(true, None), GameState::Busy);
}

fn own(digest: &str, addons: &[(&str, &str)]) -> OwnPrint {
    OwnPrint {
        digest: Some(digest.into()),
        addons: addons.iter().map(|(id, name)| addon(id, name)).collect(),
        matching: None,
    }
}

#[test]
fn describes_a_room_and_strips_its_addons_without_the_built_in_ones() {
    assert_eq!(room_meta_players(&room(3, 8, None)), "3/8 players");
    let names = |r: &RoomSummary| {
        room_tiles(r, None)
            .into_iter()
            .map(|t| t.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&room(3, 8, None)), ["Okayama", "2026 Cars", "Timing HUD"]);
    assert!(
        room_tiles(&room(3, 8, None), None)
            .iter()
            .all(|t| t.mark.is_none()),
        "nothing marks an addon without this player's side"
    );
    let mut core = room(3, 8, None);
    core.addons.as_mut().unwrap().list[0].builtin = true;
    assert_eq!(names(&core), ["2026 Cars", "Timing HUD"]);
    let mut old = room(3, 8, None);
    old.addons.as_mut().unwrap().list.clear();
    assert_eq!(
        room_tiles(&old, None),
        [Tile {
            id: "Okayama".into(),
            name: "Okayama".into(),
            version: None,
            mark: None,
        }],
        "a server that lists no addons shows the tracks"
    );
    old.addons = None;
    assert!(room_tiles(&old, None).is_empty());
}

#[test]
fn lists_each_player_by_what_their_game_is_doing() {
    assert_eq!(
        member_word(&member(true, Some(MemberStage::Starting))).0,
        "Starting the game"
    );
    assert_eq!(
        member_word(&member(true, Some(MemberStage::Loading))).0,
        "Loading"
    );
    assert_eq!(
        member_word(&member(true, Some(MemberStage::InLobby))).0,
        "In the lobby"
    );
    assert_eq!(
        member_word(&member(false, Some(MemberStage::InLobby))).0,
        "Disconnected"
    );
    assert_eq!(member_word(&member(true, None)).0, "Joining\u{2026}");
}

#[test]
fn a_frozen_game_is_named_to_the_others_until_it_draws_again() {
    let mut s = session(Phase::InLobby, false);
    s.members = vec![member(true, Some(MemberStage::InLobby)); 2];
    s.members[0].me = true;
    assert_eq!(frozen_members(&s), None);
    s.members[0].frozen = true;
    assert_eq!(
        frozen_members(&s),
        None,
        "this player's own game has its own line"
    );
    s.members[1].frozen = true;
    assert_eq!(
        frozen_members(&s).as_deref(),
        Some("Max's game seems to have frozen")
    );
    assert_eq!(member_word(&s.members[1]).0, "Game seems to have frozen");
    s.members[1].connected = false;
    assert_eq!(frozen_members(&s), None);
    assert_eq!(member_word(&s.members[1]).0, "Disconnected");
    s.members[1].connected = true;
    s.members[1].frozen = false;
    assert_eq!(frozen_members(&s), None);
    assert_eq!(member_word(&s.members[1]).0, "In the lobby");
}

#[test]
fn a_module_that_says_nothing_of_a_freeze_reads_as_none() {
    let mut json = serde_json::to_value(member(true, Some(MemberStage::InLobby))).unwrap();
    json.as_object_mut().unwrap().remove("frozen");
    let read: MemberState = serde_json::from_value(json.clone()).unwrap();
    assert!(!read.frozen);
    json["frozen"] = true.into();
    assert!(serde_json::from_value::<MemberState>(json).unwrap().frozen);
}

#[test]
fn only_a_game_in_the_lobby_counts_as_joined() {
    let mut s = session(Phase::InLobby, false);
    s.members = vec![
        member(true, Some(MemberStage::InLobby)),
        member(true, Some(MemberStage::Loading)),
        member(true, Some(MemberStage::Starting)),
        member(false, Some(MemberStage::InLobby)),
        member(true, None),
    ];
    assert_eq!(joined(&s), 1);
}

#[test]
fn leaves_the_room_when_the_rooms_game_exits() {
    assert!(exit_leaves(true, false, false));
    assert!(
        !exit_leaves(false, false, false),
        "a game that never ran is not an exit"
    );
    assert!(!exit_leaves(true, true, false), "a running game stays");
    assert!(
        !exit_leaves(true, false, true),
        "a launch or restore in flight stays"
    );
    assert_eq!(exit_notice(false), "F1 25 closed, so you left the room.");
    assert_eq!(exit_notice(true), "F1 25 closed, so your room closed.");
}

#[test]
fn the_leave_interstitial_holds_for_five_seconds_then_opens() {
    assert_eq!(outro_wait(Duration::from_secs(0)), (false, 5));
    assert_eq!(outro_wait(Duration::from_millis(2500)), (false, 3));
    assert_eq!(outro_wait(Duration::from_millis(4500)), (false, 1));
    assert_eq!(outro_wait(Duration::from_secs(5)), (true, 0));
    assert_eq!(outro_wait(Duration::from_secs(30)), (true, 0));
}

#[test]
fn the_servers_refusal_shows_until_a_load_succeeds() {
    let beta = || Some("needs the beta role".to_owned());
    assert_eq!(refusal(None, false, None), None);
    assert_eq!(refusal(None, false, beta()), beta());
    assert_eq!(
        refusal(beta(), false, None),
        beta(),
        "kept while another load runs"
    );
    assert_eq!(
        refusal(beta(), false, Some("not signed in".into())),
        Some("not signed in".into())
    );
    assert_eq!(refusal(beta(), true, None), None);
    assert_eq!(
        refusal_text("needs the beta role"),
        "Online sessions aren't available: needs the beta role"
    );
}

#[test]
fn the_restart_button_says_what_it_does() {
    use swofty_core::online::multiplayer::types::RoomSettings;
    assert_eq!(
        restart_ok_text(&Start::Create(RoomSettings::default())),
        "Create room and join"
    );
    assert_eq!(restart_ok_text(&Start::Join("F1-ABC123".into())), "Join room");
}

#[test]
fn a_member_without_the_f1_2026_content_is_marked_once_the_host_picked_it() {
    let max = member(true, Some(MemberStage::InLobby));
    let mut content = RoomContent::default();
    content.owns_f1_2026.insert("u2".into(), false);
    assert_eq!(
        content_word(&content, &max),
        None,
        "nothing before the host picked the 2026 cars"
    );
    content.host = Some("f1_2026".into());
    assert_eq!(
        content_word(&content, &max),
        Some(("No F1 2026 content", Tone::Blocked))
    );
    content.owns_f1_2026.insert("u2".into(), true);
    assert_eq!(content_word(&content, &max), None);
    content.owns_f1_2026.insert("u2".into(), false);
    assert_eq!(
        content_word(&content, &member(false, None)),
        None,
        "a disconnected member stays Disconnected"
    );
}

#[test]
fn the_cars_row_shows_this_players_f1_2026_answer() {
    let mut s = session(Phase::InLobby, false);
    let mut me = member(true, Some(MemberStage::InLobby));
    me.me = true;
    s.members = vec![me];
    assert_eq!(content_check(&s), None);
    s.content.host = Some("f1_2025".into());
    assert_eq!(content_check(&s), None, "the 2025 cars need no content");
    s.content.host = Some("f1_2026".into());
    assert_eq!(content_check(&s).map(|(owns, _)| owns), Some(None));
    s.content.owns_f1_2026.insert("u2".into(), false);
    assert_eq!(
        content_check(&s),
        Some((Some(false), "Your copy of F1 25 doesn't have the F1 2026 content"))
    );
}

#[test]
fn a_shown_page_polls_the_game_rooms_and_addons_at_once() {
    let now = Instant::now();
    let mut lobby = Lobby {
        game_at: Some(now),
        rooms_at: Some(now),
        print: Some(own("abc", &[])),
        ..Lobby::default()
    };
    assert!(!lobby.game_due(now) && !lobby.rooms_due(now, false) && !lobby.print_due());
    lobby.refresh();
    assert!(lobby.game_due(now) && lobby.rooms_due(now, false) && lobby.print_due());
}

#[test]
fn a_poll_already_running_is_not_due_again() {
    let now = Instant::now();
    let lobby = Lobby {
        game_polling: true,
        rooms_polling: true,
        print_busy: true,
        ..Lobby::default()
    };
    assert!(!lobby.game_due(now) && !lobby.rooms_due(now, false) && !lobby.print_due());
}

#[test]
fn a_previewed_room_list_is_never_polled_over() {
    let now = Instant::now();
    let mut lobby = Lobby {
        rooms_previewed: true,
        ..Lobby::default()
    };
    lobby.refresh();
    assert!(!lobby.rooms_due(now, false));
}

#[test]
fn the_room_list_is_read_less_often_beside_a_joined_room() {
    let now = Instant::now();
    let lobby = Lobby {
        rooms_at: Some(now),
        ..Lobby::default()
    };
    let after = |s: u64| now + Duration::from_secs(s);
    assert!(lobby.rooms_due(after(5), false) && !lobby.rooms_due(after(14), true));
    assert!(lobby.rooms_due(after(15), true));
}

#[test]
fn a_game_read_reports_a_change_only_when_the_status_moved() {
    let now = Instant::now();
    let mut lobby = Lobby {
        game_polling: true,
        ..Lobby::default()
    };
    assert!(lobby.took_game(Some(status(Screen::MainMenu)), now));
    assert!(!lobby.game_polling && lobby.game_at == Some(now));
    assert!(!lobby.took_game(Some(status(Screen::MainMenu)), now));
    assert!(lobby.took_game(None, now));
}

#[test]
fn a_failed_room_list_keeps_the_rooms_shown_and_says_why() {
    let now = Instant::now();
    let mut lobby = Lobby::default();
    lobby.took_rooms(Ok(Vec::new()), now);
    assert!(lobby.rooms_loaded && lobby.rooms_error.is_none());
    lobby.rooms_polling = true;
    lobby.took_rooms(Err("offline".into()), now);
    assert!(lobby.rooms_loaded && !lobby.rooms_polling);
    assert_eq!(lobby.rooms_error.as_deref(), Some("offline"));
    lobby.took_rooms(Ok(Vec::new()), now);
    assert!(lobby.rooms_error.is_none());
}

#[test]
fn a_print_that_does_not_read_is_asked_for_again() {
    let mut lobby = Lobby {
        print_busy: true,
        ..Lobby::default()
    };
    lobby.took_print(Err("no game".into()));
    assert!(lobby.print_due());
    lobby.took_print(Ok(own("abc", &[])));
    assert!(!lobby.print_due());
}

#[test]
fn avatars_are_asked_for_once_and_only_from_the_web() {
    let asked: HashSet<String> = ["https://a/1.png".to_owned()].into();
    let mut wanted = unasked(
        vec![
            "https://a/1.png".into(),
            "https://a/2.png".into(),
            "https://a/2.png".into(),
            "file:///c.png".into(),
        ],
        &asked,
    );
    wanted.sort();
    assert_eq!(wanted, ["https://a/2.png"]);
}

#[test]
fn a_host_back_after_a_restart_gives_up_on_a_room_that_is_gone() {
    let soon = Duration::from_secs(1);
    let late = RETURN_WAIT + soon;
    let refused = |code: &str| {
        let problem = serde_json::json!({ "code": code, "text": "why" });
        stepped(
            Phase::Failed("why".into()),
            true,
            vec![failed_step("room", problem)],
        )
    };
    assert!(return_failed(&refused("room_not_found"), soon));
    for wait in [soon, late] {
        assert!(!return_failed(&refused("request_refused"), wait));
    }
    let mut trying = stepped(Phase::Connecting("going back".into()), true, Vec::new());
    assert!(!return_failed(&trying, soon));
    assert!(return_failed(&trying, late), "no endless wait");
    trying.room = Some(
        serde_json::from_value(serde_json::json!({
            "code": "F1-ABC123", "name": "Room", "public": true, "category": "f1-2026",
            "max_members": 10, "started": false, "host": "1", "mode": "race", "career_id": null,
        }))
        .unwrap(),
    );
    assert!(!return_failed(&trying, late));
}

#[test]
fn joining_ones_own_listed_room_goes_back_to_hosting_it() {
    let rooms = [room(1, 8, None)];
    let code = rooms[0].code.to_lowercase();
    let start = |me, code: &str| own_room(Start::Join(code.to_owned()), me, &rooms);
    assert!(matches!(start(Some("u1"), &code), Start::Return(c) if c == code));
    assert!(matches!(start(Some("u2"), &code), Start::Join(_)));
    assert!(matches!(start(None, &code), Start::Join(_)));
    assert!(matches!(start(Some("u1"), "F1-ABC123"), Start::Join(_)));
}

#[test]
fn ones_own_room_listed_only_during_the_restart_question_is_still_gone_back_to() {
    let rooms = [room(1, 8, None)];
    let asked = own_room(Start::Join(rooms[0].code.clone()), Some("u1"), &[]);
    assert!(matches!(asked, Start::Join(_)));
    let begun = own_room(asked, Some("u1"), &rooms);
    assert!(matches!(&begun, Start::Return(c) if *c == rooms[0].code));
    assert!(matches!(own_room(begun, Some("u1"), &rooms), Start::Return(_)));
}

#[test]
fn a_start_names_what_the_page_waits_on() {
    assert_eq!(starting(&Start::Create(Default::default())), "create");
    assert_eq!(starting(&Start::Join("ABCD".into())), "ABCD");
    assert_eq!(starting(&Start::Return("ABCD".into())), "ABCD");
}

#[test]
fn a_room_offers_every_size_from_two_to_twenty_four_and_starts_at_the_servers_default() {
    use swofty_core::online::multiplayer::types::RoomSettings;
    let sizes: Vec<u8> = room_sizes().collect();
    assert_eq!(sizes.first(), Some(&2));
    assert_eq!(sizes.last(), Some(&24));
    assert_eq!(sizes.len(), 23);
    let default = RoomSettings::default().max_members;
    assert_eq!(default, 10, "the room server's default size");
    assert!(room_sizes().contains(&default));
}

#[test]
fn the_create_form_names_the_room_after_the_player() {
    assert_eq!(default_room_name(Some("Max")), "Max's room");
    assert_eq!(default_room_name(None), "Your room");
}

const LONG_NAME: &str = "Taqulius Rontangle Swigglebottom";

#[test]
fn a_generated_room_name_stays_within_the_servers_limit() {
    use super::career::coop_room_name;
    assert_eq!(LONG_NAME.chars().count(), 32);
    assert_eq!(coop_room_name(Some("Max")), "Max's career");
    assert_eq!(default_room_name(Some(LONG_NAME)), format!("{LONG_NAME}'s room"));
    let coop = coop_room_name(Some(LONG_NAME));
    assert_eq!(coop.chars().count(), ROOM_NAME_MAX);
    assert!(coop.ends_with("…'s career"), "{coop}");
    let sixty = "x".repeat(60);
    assert!(coop_room_name(Some(&sixty)).chars().count() <= ROOM_NAME_MAX);
    assert!(default_room_name(Some(&sixty)).chars().count() <= ROOM_NAME_MAX);
    let spaced = format!("  {LONG_NAME}  ");
    assert!(coop_room_name(Some(&spaced)).chars().count() <= ROOM_NAME_MAX);
    assert_eq!(default_room_name(Some(&spaced)), format!("{LONG_NAME}'s room"));
    assert_eq!(coop_room_name(Some("   ")), "Co-op career");
}

#[test]
fn a_room_name_that_cannot_fit_any_player_falls_back() {
    let template = |n: &str| format!("{n}{}", "y".repeat(ROOM_NAME_MAX));
    assert_eq!(
        fit_room_name("Max", template, || "Fallback".to_owned()),
        "Fallback"
    );
    let made = fit_room_name("A b", |n| format!("{n}!"), || "Fallback".to_owned());
    assert_eq!(made, "A b!");
    let cut = fit_room_name(&"word ".repeat(20), |n| n.to_owned(), || "Fallback".to_owned());
    assert!(cut.ends_with("word…"), "{cut}");
}

#[test]
fn the_ad_banner_gives_way_to_the_create_form_and_leave_screen() {
    assert!(shows_ad(false, false));
    assert!(
        !shows_ad(true, false),
        "the form's players menu would open under the ad"
    );
    assert!(!shows_ad(false, true), "the banner would cover the leave screen");
    assert!(!shows_ad(true, true));
}

fn step(id: &str, state: &str) -> SessionStep {
    serde_json::from_value(serde_json::json!({"id": id, "state": state, "detail": format!("{id} detail")}))
        .unwrap()
}

fn failed_step(id: &str, problem: serde_json::Value) -> SessionStep {
    let mut s = step(id, "failed");
    s.problem = Some(serde_json::from_value(problem).unwrap());
    s
}

fn stepped(phase: Phase, host: bool, steps: Vec<SessionStep>) -> SessionState {
    let mut s = session(phase, host);
    s.steps = steps;
    s
}

fn row<'a>(card: &'a StepCard, id: &str) -> &'a StepRow {
    card.rows.iter().find(|r| r.id == id).unwrap()
}

#[test]
fn a_session_with_steps_keeps_the_room_when_its_game_exits_and_one_without_them_leaves_it() {
    assert!(leaves_on_exit(None));
    assert!(
        leaves_on_exit(Some(&session(Phase::InLobby, false))),
        "a module without steps"
    );
    let failed = failed_step(
        "game",
        serde_json::json!({"code": "game_exited", "text": "F1 25 closed.", "retry": true}),
    );
    let state = stepped(
        Phase::WaitingForGame("game".into()),
        false,
        vec![step("account", "done"), failed, step("network", "pending")],
    );
    assert!(
        !leaves_on_exit(Some(&state)),
        "the game step fails and Retry starts it again"
    );
    let card = StepCard::of(&state, false).unwrap();
    let row = row(&card, "game");
    assert_eq!(row.state, StepState::Failed);
    assert_eq!(
        row.problem.as_ref().map(|p| (p.text.as_str(), p.retry)),
        Some(("F1 25 closed.", true))
    );
}

#[test]
fn a_module_without_steps_keeps_the_phase_and_progress_card() {
    assert_eq!(
        StepCard::of(&session(Phase::Connecting("joining".into()), false), false),
        None
    );
}

#[test]
fn each_step_is_titled_by_its_id_for_the_host_or_a_player() {
    assert_eq!(step_title("account", false), "Log in");
    assert_eq!(step_title("room", true), "Open the room");
    assert_eq!(step_title("room", false), "Join the room");
    assert_eq!(step_title("addons", false), "Downloading to match host");
    assert_eq!(step_title("game", true), "Start F1 25");
    assert_eq!(step_title("lobby", false), "Join the host's lobby");
    assert_eq!(step_title("race", false), "Race");
    assert_eq!(
        step_title("voice_chat", false),
        "Voice chat",
        "a step a newer module adds reads as its id"
    );
}

#[test]
fn the_steps_show_in_order_with_the_active_ones_detail_only() {
    let s = stepped(
        Phase::Connecting("connecting".into()),
        false,
        vec![
            step("account", "done"),
            step("room", "done"),
            step("addons", "done"),
            step("build", "skipped"),
            step("game", "done"),
            step("network", "active"),
            step("lobby", "pending"),
            step("race", "warming_up"),
        ],
    );
    let card = StepCard::of(&s, false).unwrap();
    let ids: Vec<&str> = card.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "account", "room", "addons", "build", "game", "network", "lobby", "race"
        ]
    );
    assert_eq!(row(&card, "network").state, StepState::Active);
    assert_eq!(row(&card, "network").detail.as_deref(), Some("Network detail"));
    assert_eq!(row(&card, "build").detail.as_deref(), Some("Build detail"));
    assert_eq!(row(&card, "account").detail, None, "a done step is only ticked");
    assert_eq!(row(&card, "lobby").detail, None);
    assert_eq!(
        row(&card, "race").state,
        StepState::Pending,
        "a state this launcher doesn't know"
    );
    assert!(
        card.rows
            .iter()
            .all(|r| !r.dimmed && r.problem.is_none() && r.hint.is_none())
    );
}

#[test]
fn a_failed_step_carries_its_problem_and_dims_the_steps_after_it() {
    let mut s = stepped(
        Phase::Connecting("connecting".into()),
        false,
        vec![
            step("account", "done"),
            failed_step(
                "network",
                serde_json::json!({"code": "member_unreachable", "text": "Max can't be reached.",
                                   "detail": "Their router drops the relay."}),
            ),
            step("lobby", "pending"),
            step("race", "pending"),
        ],
    );
    s.problem = Some(Problem {
        text: "Max can't be reached.".into(),
        retry: true,
        detail: None,
    });
    let card = StepCard::of(&s, false).unwrap();
    let failed = row(&card, "network");
    assert_eq!(failed.state, StepState::Failed);
    let problem = failed.problem.as_ref().unwrap();
    assert_eq!(problem.text, "Max can't be reached.");
    assert_eq!(problem.detail.as_deref(), Some("Their router drops the relay."));
    assert!(problem.retry, "the session's problem says trying again helps");
    assert_eq!(failed.detail.as_deref(), Some("Network detail"));
    assert!(!row(&card, "account").dimmed && !failed.dimmed);
    assert!(row(&card, "lobby").dimmed && row(&card, "race").dimmed);

    s.steps[1] = failed_step(
        "network",
        serde_json::json!({"code": "turn_refused", "text": "The relay refused us.", "retry": false}),
    );
    let card = StepCard::of(&s, false).unwrap();
    assert!(
        !row(&card, "network").problem.as_ref().unwrap().retry,
        "the step's own answer wins"
    );

    s.steps[1] = step("network", "failed");
    s.problem = None;
    let card = StepCard::of(&s, false).unwrap();
    let bare = row(&card, "network").problem.as_ref().unwrap();
    assert!(
        !bare.retry && !bare.text.is_empty(),
        "a failure without a problem still offers Leave"
    );
}

#[test]
fn the_room_servers_answer_to_too_many_rooms_gives_its_minutes() {
    use super::model::room_limit_minutes;
    let said =
        |when: &str| format!("You opened or joined too many rooms in a short time. Try again in {when}");
    assert_eq!(room_limit_minutes(&said("1 minute.")), Some(1));
    assert_eq!(room_limit_minutes(&said("39 minutes.")), Some(39));
    for other in [
        said("a while."),
        said("5 days."),
        said(""),
        "Too many relay credentials requested; try again later.".into(),
        "Today's relay allowance is used up.".into(),
    ] {
        assert_eq!(room_limit_minutes(&other), None, "{other}");
    }

    let text = said("12 minutes.");
    let steps = vec![failed_step(
        "network",
        serde_json::json!({"code": "turn_refused", "text": text, "retry": true}),
    )];
    let card = StepCard::of(&stepped(Phase::Connecting("x".into()), true, steps), false).unwrap();
    let problem = row(&card, "network").problem.as_ref().unwrap();
    assert_eq!(problem.text, text);
    assert!(problem.retry);
}

#[test]
fn the_room_modules_sentences_for_a_silent_relay_are_known() {
    use super::model::relay_silent;
    for text in [
        "A program on this PC is blocking the connection, for example a VPN, antivirus or firewall. Turn it off and try again.",
        "A program on this PC may be blocking the connection, for example a VPN, antivirus or firewall. Turn it off and try again.",
        "The relay server didn't answer. A VPN, antivirus, firewall or your network may be blocking it. Turn those off or use another network, then try again.",
        "The relay isn't available right now. Try again in a few minutes.",
    ] {
        assert_eq!(relay_silent(text), Some(text));
    }
    assert_eq!(relay_silent("Couldn't reach the relay."), None);
}

// The room module's tests hold these same sentences (`track_numbers.rs`: `the_warning_names_the_tracks_and_says_not_to_pick_them`
// and `the_failed_join_names_the_track_only_as_surely_as_it_is_known`): change both sides together.
#[test]
fn the_room_modules_sentences_about_track_numbers_are_known() {
    use super::model::track_numbers;
    for text in [
        "Hockenheim may have a different track number on another player's PC. Don't pick it for this room.",
        "Hockenheim may have a different track number on the host's PC. Ask the host not to pick it.",
        "Hockenheim may have a different track number on the host's PC. If it is on the calendar, you may not be able to join this career.",
        "Hockenheim may have a different track number on another player's PC. If it is on the calendar, that player may not be able to join this career.",
        "The host's track, Hockenheim, isn't on this PC. The host should pick another track.",
        "The host's track isn't on this PC. It is probably Hockenheim. The host should pick another track.",
        "The host's track isn't on this PC. The host should pick another track.",
        "The host's track, Hockenheim, isn't on this PC.",
        "The host's track isn't on this PC. It is probably Hockenheim.",
        "The host's track isn't on this PC.",
    ] {
        assert_eq!(track_numbers(text).as_deref(), Some(text));
    }
    for text in [
        "Hockenheim and Sepang may have different track numbers on another player's PC. Don't pick them for this room.",
        "Hockenheim and Sepang may have different track numbers on the host's PC. Ask the host not to pick them.",
        "Hockenheim and Sepang may have different track numbers on the host's PC. If one of them is on the calendar, you may not be able to join this career.",
        "Hockenheim and Sepang may have different track numbers on another player's PC. If one of them is on the calendar, that player may not be able to join this career.",
    ] {
        assert_eq!(
            track_numbers(text),
            Some(text.replace("Hockenheim and Sepang", "Hockenheim, Sepang")),
            "no English word between the names in another language"
        );
    }
    assert_eq!(track_numbers("F1 25 left the lobby."), None);
}

// The room module's test `the_sentences_the_launcher_translates_keep_their_words` holds these same sentences: change
// both sides together.
#[test]
fn the_room_modules_sentences_about_a_left_lobby_are_known() {
    use super::model::{left_lobby, room_status, wait_in_language};
    use swofty_core::online::multiplayer::types::{Progress, Step};
    for text in [
        "F1 25 left the lobby.",
        "F1 25 left the lobby. Nobody can join until you press Retry.",
    ] {
        assert_eq!(left_lobby(text), Some(text));
    }
    assert_eq!(left_lobby("F1 25 crashed."), None);
    let wait = |s: &str| wait_in_language(s.to_owned());
    for host in ["Ana", "ana", "it's F1 25", "Bo."] {
        assert_eq!(
            wait(&format!(
                "{host}'s F1 25 isn't in the lobby. {host} needs to press Retry in the launcher to open the lobby"
            )),
            format!("{host}'s F1 25 isn't in the lobby. {host} needs to press Retry in the launcher.")
        );
    }
    for other in [
        "Waiting for Ana to open the lobby",
        "Ana's F1 25 isn't in the lobby. Bo needs to press Retry in the launcher to open the lobby",
    ] {
        assert_eq!(wait(other), other);
    }

    let said = "ana's F1 25 isn't in the lobby. ana needs to press Retry in the launcher to open the lobby";
    let shown = "ana's F1 25 isn't in the lobby. ana needs to press Retry in the launcher.";
    let mut build = step("build", "active");
    build.detail = Some(said.into());
    let mut state = stepped(Phase::WaitingForGame(said.into()), false, vec![build]);
    let card = StepCard::of(&state, false).unwrap();
    assert_eq!(row(&card, "build").detail.as_deref(), Some(shown));
    state.progress = Some(Progress {
        step: Step::StartingGame,
        label: crate::ui::format::capitalised(said),
        percent: 30,
    });
    assert_eq!(room_status(&state).progress.label, shown);
}

#[test]
fn the_headline_shows_above_the_steps_only_for_what_no_step_says() {
    use super::tracker::{Banner, banner};
    let steps = || vec![step("account", "done"), step("room", "active")];
    let working = stepped(Phase::Connecting("joining".into()), false, steps());
    let card = StepCard::of(&working, false).unwrap();
    assert_eq!(banner(&card, &working, false, "Joining", ""), None);
    assert_eq!(
        banner(&card, &working, true, "Joining", ""),
        Some(Banner::Leaving),
        "leaving"
    );

    let mut stray = working.clone();
    stray.problem = Some(Problem {
        text: "The room server is slow.".into(),
        retry: true,
        detail: None,
    });
    let card = StepCard::of(&stray, false).unwrap();
    assert_eq!(
        banner(&card, &stray, false, "The room server is slow.", ""),
        None,
        "a problem no step carries shows beside the active step"
    );

    let ended = stepped(Phase::Ended("the host closed the room".into()), false, steps());
    let card = StepCard::of(&ended, false).unwrap();
    assert!(card.rows.is_empty());
    assert_eq!(
        banner(&card, &ended, false, "The host closed the room", "Room closed"),
        Some(Banner::Over("The host closed the room".into()))
    );

    let failed = stepped(
        Phase::Failed("the room is full".into()),
        false,
        vec![
            step("account", "done"),
            failed_step(
                "room",
                serde_json::json!({"code": "room_full", "text": "The room is full."}),
            ),
        ],
    );
    let card = StepCard::of(&failed, false).unwrap();
    assert_eq!(
        card.rows.len(),
        2,
        "an ended session still shows where it stopped"
    );
    assert_eq!(
        banner(&card, &failed, false, "The room is full.", "The room didn't open"),
        None
    );
}

#[test]
fn a_failed_steps_detail_that_repeats_its_problem_is_left_out() {
    assert!(repeats("The room closed", "The room closed."));
    assert!(repeats("the room closed.", "The Room Closed"));
    assert!(!repeats("The room closed after being idle", "The room closed."));
    let closed = |detail: &str| {
        let room: SessionStep = serde_json::from_value(serde_json::json!({
            "id": "room", "state": "failed", "detail": detail,
            "problem": {"code": "room_closed", "text": "The room closed.", "retry": false,
                        "detail": "the room closed"},
        }))
        .unwrap();
        stepped(
            Phase::Ended("the room closed".into()),
            true,
            vec![step("account", "done"), room, step("addons", "pending")],
        )
    };
    let card = StepCard::of(&closed("the room closed"), false).unwrap();
    let failed = row(&card, "room");
    assert_eq!(failed.problem.as_ref().unwrap().text, "The room closed.");
    assert_eq!(failed.detail, None, "the detail says what the problem says");
    assert_eq!(failed.problem.as_ref().unwrap().detail, None);
    let card = StepCard::of(&closed("lobby: refused with HTTP 404"), false).unwrap();
    assert_eq!(
        row(&card, "room").detail.as_deref(),
        Some("Lobby: refused with HTTP 404"),
        "a detail that adds something stays"
    );
}

#[test]
fn a_closed_room_says_so_in_place_of_its_live_details() {
    assert_eq!(closed_subtitle(true, true), "Room closed");
    assert_eq!(closed_subtitle(true, false), "Room closed");
    assert_eq!(closed_subtitle(false, true), "The room didn't open");
    assert_eq!(closed_subtitle(false, false), "You didn't join the room");
}

#[test]
fn a_game_still_starting_when_the_room_ends_keeps_starting_without_it() {
    assert_eq!(
        game_after_room(true, true),
        Some("F1 25 keeps starting without the room.")
    );
    assert_eq!(game_after_room(true, false), None);
    assert_eq!(game_after_room(false, true), None, "a live room says nothing");
}

#[test]
fn the_race_step_says_what_to_do_once_everyone_is_in_the_lobby() {
    let steps = || {
        vec![
            step("lobby", "done"),
            serde_json::from_value(serde_json::json!({"id": "race", "state": "pending"})).unwrap(),
        ]
    };
    let host = StepCard::of(&stepped(Phase::InLobby, true, steps()), false).unwrap();
    assert_eq!(row(&host, "race").hint, Some(lobby_hint(true, &Phase::InLobby)));
    assert_eq!(row(&host, "lobby").hint, None);
    let racing = StepCard::of(&stepped(Phase::Racing, true, steps()), false).unwrap();
    assert_eq!(
        row(&racing, "race").hint,
        Some("Mark the race over when everyone is back in the lobby.")
    );
    let player = StepCard::of(&stepped(Phase::InLobby, false, steps()), false).unwrap();
    assert_eq!(
        row(&player, "race").hint,
        Some("The host picks the tracks and starts the race.")
    );
    let leaving = StepCard::of(&stepped(Phase::InLobby, false, steps()), true).unwrap();
    assert_eq!(row(&leaving, "race").hint, None);
    let starting = StepCard::of(&stepped(Phase::Connecting("x".into()), false, steps()), false).unwrap();
    assert_eq!(row(&starting, "race").hint, None);
}

#[test]
fn a_warning_shows_its_problem_and_fix_plan_without_stopping_the_steps_after_it() {
    let mut warned = step("addons", "done");
    warned.warning = true;
    warned.problem = Some(
        serde_json::from_value(serde_json::json!({
            "code": "addons_differ", "text": "Timing HUD doesn't match the host's.", "retry": false,
            "detail": "Timing HUD (t.hud) is 1.0.0; the host has 1.2.0.",
            "fix_plan": [{"action": "install", "id": "t.hud", "name": "Timing HUD", "version": "1.2.0", "sha256": null}],
        }))
        .unwrap(),
    );
    let mut s = stepped(
        Phase::InLobby,
        false,
        vec![
            step("room", "done"),
            warned,
            step("game", "done"),
            step("lobby", "done"),
            serde_json::from_value(serde_json::json!({"id": "race", "state": "pending"})).unwrap(),
        ],
    );
    s.problem = Some(Problem {
        text: "Timing HUD doesn't match the host's.".into(),
        retry: false,
        detail: None,
    });
    let card = StepCard::of(&s, false).unwrap();
    let row = row(&card, "addons");
    assert!(row.warning);
    assert_eq!(row.state, StepState::Done);
    assert_eq!(
        row.problem.as_ref().map(|p| p.text.as_str()),
        Some("Timing HUD doesn't match the host's.")
    );
    assert_eq!(row.fixes, ["Install Timing HUD 1.2.0 from Discover"]);
    assert_eq!(row.detail.as_deref(), Some("Addons detail"));
    assert!(card.rows.iter().all(|r| !r.dimmed));
    assert_eq!(
        card.rows.last().unwrap().hint,
        Some("The host picks the tracks and starts the race."),
        "the session goes on past a warning"
    );
}

/// The module reports a joiner's addons as a mismatch because their game isn't built with them yet; its
/// bullets have no addon-level fix, only notes about the build.
fn unbuilt_addons_step() -> SessionStep {
    let mut s = step("addons", "done");
    s.warning = true;
    s.problem = Some(
        serde_json::from_value(serde_json::json!({
            "code": "addons_differ",
            "text": "SwoftyMod and 1 more don't match the host's.",
            "retry": false,
            "detail": "Your game wasn't built with it, so its files count instead; start F1 25 again.",
            "fix_plan": [
                {"action": "manual", "line": "SwoftyMod (swofty.core) has other data or profile state than the host's"},
                {"action": "manual", "line": "Simplified for Swofty (teamsimplified.mods) has other data or profile state than the host's"},
            ],
        }))
        .unwrap(),
    );
    s
}

fn mismatch_problem(text: &str) -> Problem {
    Problem {
        text: text.into(),
        retry: false,
        detail: None,
    }
}

#[test]
fn the_not_built_mismatch_is_hidden_before_a_build_and_the_build_step_still_guides() {
    use super::fix::hide_unbuilt_mismatch;

    let mut before = stepped(
        Phase::WaitingForGame("game".into()),
        false,
        vec![
            step("room", "done"),
            unbuilt_addons_step(),
            step("build", "active"),
            step("game", "pending"),
        ],
    );
    before.problem = Some(mismatch_problem("SwoftyMod and 1 more don't match the host's."));
    hide_unbuilt_mismatch(&mut before);

    let addons = before.steps.iter().find(|s| s.id == "addons").unwrap();
    assert!(!addons.warns(), "the unbuilt mismatch no longer warns");
    assert!(addons.problem.is_none());
    assert!(
        before.problem.is_none(),
        "the session problem it mirrored is gone too, so no alert shows"
    );
    let card = StepCard::of(&before, false).unwrap();
    assert!(
        !row(&card, "addons").warning,
        "the addons step is a plain done step"
    );
    assert_eq!(
        row(&card, "build").state,
        StepState::Active,
        "the build step still carries the restart/build guidance"
    );
}

#[test]
fn the_not_built_mismatch_stays_hidden_while_f1_25_starts_after_the_build_step() {
    use super::fix::hide_unbuilt_mismatch;

    let mut starting = stepped(
        Phase::WaitingForGame("game".into()),
        false,
        vec![
            step("room", "done"),
            unbuilt_addons_step(),
            step("build", "done"),
            step("game", "active"),
            step("network", "pending"),
        ],
    );
    starting.problem = Some(mismatch_problem("SwoftyMod and 1 more don't match the host's."));
    hide_unbuilt_mismatch(&mut starting);

    let addons = starting.steps.iter().find(|s| s.id == "addons").unwrap();
    assert!(
        !addons.warns(),
        "the build step finishing only asks F1 25 to start; the game isn't built yet"
    );
    assert!(starting.problem.is_none());
}

#[test]
fn a_version_mismatch_has_a_fix_so_it_shows_even_before_a_build() {
    use super::fix::hide_unbuilt_mismatch;

    let mut warned = step("addons", "done");
    warned.warning = true;
    warned.problem = Some(
        serde_json::from_value(serde_json::json!({
            "code": "addons_differ", "text": "Timing HUD doesn't match the host's.", "retry": false,
            "detail": "Timing HUD (t.hud) is 1.0.0; the host has 1.2.0.",
            "fix_plan": [{"action": "install", "id": "t.hud", "name": "Timing HUD", "version": "1.2.0", "sha256": null}],
        }))
        .unwrap(),
    );
    let mut state = stepped(
        Phase::WaitingForGame("game".into()),
        false,
        vec![step("room", "done"), warned, step("build", "active")],
    );
    state.problem = Some(mismatch_problem("Timing HUD doesn't match the host's."));
    hide_unbuilt_mismatch(&mut state);

    let addons = state.steps.iter().find(|s| s.id == "addons").unwrap();
    assert!(
        addons.warns(),
        "a version mismatch is a real difference with a fix, so it still shows"
    );
    assert!(state.problem.is_some());
}

#[test]
fn a_mismatch_still_reported_once_the_game_is_built_is_a_real_one_and_stays() {
    use super::fix::hide_unbuilt_mismatch;

    // Built for the room through a finished step before the addons step's successors, with the game started.
    let mut via_steps = stepped(
        Phase::WaitingForGame("network".into()),
        false,
        vec![
            step("room", "done"),
            unbuilt_addons_step(),
            step("build", "done"),
            step("game", "done"),
            step("network", "active"),
        ],
    );
    via_steps.problem = Some(mismatch_problem("SwoftyMod and 1 more don't match the host's."));
    hide_unbuilt_mismatch(&mut via_steps);
    let addons = via_steps.steps.iter().find(|s| s.id == "addons").unwrap();
    assert!(
        addons.warns(),
        "once the game is built the same difference is genuine content and must still show"
    );
    assert!(via_steps.problem.is_some());

    // Built for the room by reaching the lobby.
    let mut in_lobby = stepped(
        Phase::InLobby,
        false,
        vec![step("room", "done"), unbuilt_addons_step(), step("game", "done")],
    );
    in_lobby.problem = Some(mismatch_problem("SwoftyMod and 1 more don't match the host's."));
    hide_unbuilt_mismatch(&mut in_lobby);
    assert!(
        in_lobby.steps.iter().find(|s| s.id == "addons").unwrap().warns(),
        "a mismatch in the lobby is genuine and stays"
    );
    assert!(in_lobby.problem.is_some());
}

#[test]
fn a_fix_plan_reads_as_one_sentence_per_change() {
    let plan: Vec<swofty_core::online::multiplayer::types::FixStep> =
        serde_json::from_value(serde_json::json!([
            {"action": "install", "id": "t.cars", "name": "2026 Cars", "version": "2.4.1", "sha256": "ab"},
            {"action": "disable", "id": "t.hud", "name": "Telemetry HUD"},
            {"action": "set_option", "addon": "t.ai", "option": "laps", "value": 5},
            {"action": "set_option", "addon": "t.ai", "option": "mode", "value": "full"},
            {"action": "set_option", "addon": "t.ai", "option": "wet", "value": null},
            {"action": "reorder", "order": ["t.cars", "t.ai"]},
            {"action": "manual", "line": "Update F1 25 to the host's version."},
        ]))
        .unwrap();
    assert_eq!(
        fix_lines(&plan),
        [
            "Install 2026 Cars 2.4.1 from Discover",
            "Turn off Telemetry HUD",
            "Set laps in t.ai to 5",
            "Set mode in t.ai to full",
            "Set wet in t.ai back to its default",
            "Put your addons in the host's load order",
            "Update F1 25 to the host's version.",
        ]
    );
}

#[test]
fn the_multiplayer_page_shows_the_room_until_its_player_steps_out_to_the_list() {
    assert_eq!(room_focus(true, false), RoomFocus::InRoom);
    assert_eq!(room_focus(true, true), RoomFocus::List);
    assert_eq!(room_focus(false, false), RoomFocus::List);
    assert_eq!(room_focus(false, true), RoomFocus::List);
}

mod room_fit {
    use std::time::{Duration, Instant};

    use swofty_core::catalog::{Addon, Version};
    use swofty_core::game_folder::reading::Reading;
    use swofty_core::online::multiplayer::matching::{Have, Own, Progress};
    use swofty_core::online::multiplayer::types::{
        HostPrint, Phase, RoomAddon, RoomAddons, SessionStep, StepState,
    };

    use swofty_core::online::multiplayer::matching::{Blocker, Unlisted};

    use swofty_core::online::multiplayer::types::LaunchAsk;

    use super::super::fix::{
        ADDONS_MISSING, ASK_WAIT, FixFailure, FixView, Handed, NAMED_ASK_WAIT, RoomFix, SETTLE,
        missing_addons, patch,
    };
    use super::super::model::{Fit, Mark, OwnPrint, StepCard, join_steps, room_fit, room_tiles};
    use super::{room, session, stepped};

    fn sha(c: char) -> String {
        c.to_string().repeat(64)
    }

    fn version(v: &str, sha256: &str) -> Version {
        serde_json::from_value(serde_json::json!({
            "version": v, "size": 3 << 20, "sha256": sha256, "url": format!("http://localhost/{v}"),
        }))
        .unwrap()
    }

    fn listed(id: &str, name: &str, versions: Vec<Version>) -> Addon {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": name, "author": "a", "versions": versions, "latest": versions.first(),
        }))
        .unwrap()
    }

    fn entry(id: &str, name: &str, v: &str, registry: Option<char>) -> RoomAddon {
        RoomAddon {
            id: id.into(),
            name: name.into(),
            version: Some(v.into()),
            registry: registry.map(sha),
            order: None,
            builtin: false,
        }
    }

    fn hosting(list: Vec<RoomAddon>) -> swofty_core::online::multiplayer::types::RoomSummary {
        let mut r = room(2, 8, Some("sha256:host"));
        r.addons = Some(RoomAddons {
            count: list.len() as u32,
            list,
            launcher: Some("1.10.14".into()),
            game: Some(sha('e')),
            ..RoomAddons::default()
        });
        r
    }

    fn mine(digest: Option<&str>, have: &[(&str, &str, Option<char>)], catalog: Vec<Addon>) -> OwnPrint {
        OwnPrint {
            digest: digest.map(str::to_owned),
            addons: Vec::new(),
            matching: Some(Own {
                launcher: "1.10.14".into(),
                exe_sha256: Some(sha('e')),
                game_version: None,
                dlc: None,
                have: have
                    .iter()
                    .map(|(id, v, from)| {
                        let h = Have {
                            version: semver::Version::parse(v).unwrap(),
                            from: from.map(sha),
                        };
                        ((*id).to_owned(), h)
                    })
                    .collect(),
                catalog,
            }),
        }
    }

    fn marks(r: &swofty_core::online::multiplayer::types::RoomSummary, me: &OwnPrint) -> Vec<Option<Mark>> {
        room_tiles(r, Some(me)).into_iter().map(|t| t.mark).collect()
    }

    fn download_line(r: &swofty_core::online::multiplayer::types::RoomSummary, me: &OwnPrint) -> String {
        join_steps(r, &room_fit(r, Some(me)), false).remove(0).detail
    }

    #[test]
    fn the_host_addons_the_player_has_need_no_download() {
        let r = hosting(vec![entry("x.a", "A", "1.0.0", Some('a'))]);
        let me = mine(Some("sha256:host"), &[("x.a", "1.0.0", Some('a'))], Vec::new());
        assert_eq!(
            room_fit(&r, Some(&me)),
            Fit::Joins {
                installs: 0,
                replaces: Vec::new()
            }
        );
        assert_eq!(marks(&r, &me), [Some(Mark::Have)]);
        assert_eq!(
            download_line(&r, &me),
            "You already have every addon the host uses."
        );
    }

    #[test]
    fn a_profile_that_fails_its_own_dependency_check_can_still_join() {
        let seasons = listed("x.s12", "SWOFTY 2012", vec![version("1.0.6", &sha('b'))]);
        let r = hosting(vec![
            entry("x.pc", "Progressive Career", "1.0.0", Some('a')),
            entry("x.s12", "SWOFTY 2012", "1.0.6", Some('b')),
        ]);
        let me = mine(
            None,
            &[("x.pc", "1.0.0", Some('a')), ("x.s12", "1.0.6", Some('b'))],
            vec![seasons],
        );
        assert!(matches!(room_fit(&r, Some(&me)), Fit::Joins { .. }));
    }

    #[test]
    fn differences_the_addon_browser_fixes_say_how_many_addons_joining_downloads() {
        let catalog = vec![
            listed("x.a", "A", vec![version("1.0.0", &sha('a'))]),
            listed("x.b", "B", vec![version("2.0.0", &sha('b'))]),
            listed(
                "x.dm",
                "Driver Manager",
                vec![version("0.1.4", &sha('d')), version("0.1.3", &sha('c'))],
            ),
        ];
        let r = hosting(vec![
            entry("x.a", "A", "1.0.0", Some('a')),
            entry("x.b", "B", "2.0.0", Some('b')),
            entry("x.dm", "Driver Manager", "0.1.3", Some('c')),
        ]);
        let me = mine(
            Some("sha256:mine"),
            &[("x.dm", "0.1.4", Some('d')), ("x.extra", "1.0.0", None)],
            catalog,
        );
        let Fit::Joins { installs, replaces } = room_fit(&r, Some(&me)) else {
            panic!("joins");
        };
        assert_eq!(installs, 3);
        assert_eq!(replaces, ["Installs Driver Manager 0.1.3, replacing your 0.1.4"]);
        assert_eq!(marks(&r, &me), [Some(Mark::Installs); 3]);
        assert_eq!(download_line(&r, &me), "3 addons come from Discover.");
    }

    #[test]
    fn something_the_launcher_cannot_fix_blocks_the_join_and_names_it() {
        let r = hosting(vec![entry("x.private", "Private Pack", "1.0.0", None)]);
        let me = mine(Some("sha256:mine"), &[], Vec::new());
        assert_eq!(
            room_fit(&r, Some(&me)),
            Fit::Blocked("Private Pack 1.0.0 isn't on Discover".into())
        );
        assert_eq!(marks(&r, &me), [Some(Mark::Lacks)]);
        let mut other_game = hosting(Vec::new());
        other_game.addons.as_mut().unwrap().game = Some(sha('f'));
        other_game.addons.as_mut().unwrap().count = 0;
        other_game.addons.as_mut().unwrap().list = vec![entry("x.a", "A", "1.0.0", Some('a'))];
        let me = mine(Some("sha256:mine"), &[("x.a", "1.0.0", Some('a'))], Vec::new());
        assert_eq!(
            room_fit(&other_game, Some(&me)),
            Fit::Blocked("Your F1 25 is another version than the host's".into())
        );
        let mut other_launcher = hosting(vec![entry("x.a", "A", "1.0.0", Some('a'))]);
        other_launcher.addons.as_mut().unwrap().launcher = Some("1.10.12".into());
        assert_eq!(
            room_fit(&other_launcher, Some(&me)),
            Fit::Blocked(
                "The host plays on Swofty Launcher 1.10.12, older than yours; ask them to update it".into()
            )
        );
        other_launcher.addons.as_mut().unwrap().launcher = Some("1.10.15".into());
        assert_eq!(
            room_fit(&other_launcher, Some(&me)),
            Fit::Blocked(
                "The host plays on Swofty Launcher 1.10.15; update to the same version to join".into()
            )
        );
    }

    #[test]
    fn a_listing_without_versions_marks_nothing_and_says_what_joining_downloads_in_general() {
        let old = hosting(vec![RoomAddon {
            id: "x.a".into(),
            name: "A".into(),
            ..RoomAddon::default()
        }]);
        let me = mine(None, &[], Vec::new());
        assert_eq!(room_fit(&old, Some(&me)), Fit::Unknown);
        assert_eq!(marks(&old, &me), [None]);
        assert_eq!(
            download_line(&old, &me),
            "Anything you're missing comes from Discover."
        );
        let mut plain = hosting(Vec::new());
        plain.addons.as_mut().unwrap().count = 0;
        assert_eq!(
            download_line(&plain, &me),
            "The host plays F1 25 without addons, so there's nothing to download."
        );
        let steps = join_steps(&plain, &Fit::Unknown, true);
        assert_eq!(steps[2].title, "Starting F1 25 in swofty's lobby");
        assert_eq!(steps[2].detail, "F1 25 is open, so it restarts for the room.");
    }

    fn print(digest: &str) -> HostPrint {
        HostPrint {
            digest: digest.into(),
            ..HostPrint::default()
        }
    }

    #[test]
    fn leaving_cancels_the_old_match_even_on_rejoining_the_same_host() {
        use super::super::fix::MatchJob;

        let mut room = RoomFix::default();
        let old = MatchJob::new(&room.begin("host"));
        assert!(room.owns(&old));
        room = RoomFix::default();
        let new = MatchJob::new(&room.begin("host"));
        assert!(old.current().is_err());
        assert!(!room.owns(&old));
        assert!(new.current().is_ok());
        assert!(room.owns(&new));
        assert!(room.holds(Some("host"), None, Instant::now()));
    }

    #[test]
    fn the_player_hears_once_where_a_rooms_old_addons_are_even_after_leaving() {
        use super::super::fix::{MatchJob, kept_line};

        let mut room = RoomFix::default();
        let job = MatchJob::new(&room.begin("host"));
        let worker = job.clone();
        worker.keep("Look", "kept/a".into());
        worker.keep("Track", "kept/b".into());
        room = RoomFix::default();
        assert!(!room.owns(&job));
        let line = kept_line(&job.take_kept()).unwrap();
        assert!(line.contains("Look, Track") && line.contains("kept"), "{line}");
        assert_eq!(kept_line(&job.take_kept()), None);
        let one = kept_line(&[("Look".into(), "kept/a".into())]).unwrap();
        assert_eq!(one, "Your previous copy of Look is kept for 14 days in kept.");
    }

    #[test]
    fn a_match_that_starts_again_stops_the_read_of_the_one_before() {
        let mut fix = RoomFix::default();
        fix.begin("host");
        let first = fix.watch.clone();
        fix.begin("host");
        assert!(first.stopped() && !fix.watch.stopped());
    }

    #[test]
    fn closing_only_a_popup_that_opens_a_room_cancels_it() {
        use super::super::state::RoomDialog;
        for d in [
            RoomDialog::Create,
            RoomDialog::Code,
            RoomDialog::Join("ABC".into()),
            RoomDialog::NewCareer,
        ] {
            assert!(d.opens_a_room());
        }
        assert!(!RoomDialog::CareerAddons.opens_a_room() && !RoomDialog::CareerEdits.opens_a_room());
    }

    #[test]
    fn the_room_launch_waits_for_the_match_and_a_failure_waits_for_retry() {
        let t0 = Instant::now();
        let mut fix = RoomFix::default();
        let host = print("sha256:h1");
        assert!(!fix.holds(None, None, t0), "an older module sends no host print");
        assert!(!fix.due(None, false));
        assert!(fix.holds(Some(host.digest.as_str()), None, t0));
        assert!(fix.due(Some(host.digest.as_str()), false));
        assert!(
            !fix.due(Some(host.digest.as_str()), true),
            "not once the room's game started"
        );
        let progress = fix.begin(&host.digest);
        assert!(!fix.due(Some(host.digest.as_str()), false), "one runs");
        *progress.lock().unwrap() = Progress {
            done: 1,
            total: 3,
            bytes: 5 << 20,
            total_bytes: 12 << 20,
            name: "SWOFTY 2012".into(),
            version: "1.0.6".into(),
            replacing: None,
            reading: None,
        };
        let Some(FixView::Running(p)) = fix.view() else {
            panic!("running");
        };
        assert_eq!(p.done, 1);
        fix.finish(
            Err(FixFailure::Other(
                "the download's SHA-256 is not the listed one".into(),
            )),
            t0,
        );
        assert!(fix.holds(Some(host.digest.as_str()), None, t0 + SETTLE));
        assert!(
            !fix.due(Some(host.digest.as_str()), false),
            "a failure waits for Retry"
        );
        assert_eq!(
            fix.view(),
            Some(FixView::Failed(FixFailure::Other(
                "the download's SHA-256 is not the listed one".into()
            )))
        );
        assert!(fix.retry());
        assert!(!fix.retry());
        assert!(fix.due(Some(host.digest.as_str()), false));
        fix.begin(&host.digest);
        fix.finish(Ok(Handed::default()), t0);
        assert!(
            fix.holds(Some(host.digest.as_str()), None, t0),
            "the session takes the room profile first"
        );
        assert!(!fix.holds(Some(host.digest.as_str()), None, t0 + SETTLE));
        assert!(
            fix.holds(Some("sha256:h2"), None, t0 + Duration::from_secs(5)),
            "the host changed"
        );
        assert!(fix.due(Some("sha256:h2"), false));
        assert_eq!(fix.view(), None, "nothing to show once it is done");
    }

    fn ask(seq: u32, local: Option<&str>) -> LaunchAsk {
        LaunchAsk {
            seq,
            row_ids: None,
            id_addons: 0,
            setting_addons: 0,
            restart: true,
            why: String::new(),
            direct_start: String::new(),
            profile: None,
            local: local.map(str::to_owned),
        }
    }

    fn matched(digest: &str, handed: Handed, at: Instant) -> RoomFix {
        let mut fix = RoomFix::default();
        fix.begin(digest);
        fix.finish(Ok(handed), at);
        fix
    }

    #[test]
    fn a_joiners_launch_waits_for_the_match_once_the_session_has_the_hosts_print() {
        let t0 = Instant::now();
        let fix = RoomFix::default();
        let joiner = session(Phase::Connecting("joining".into()), false);
        let host = print("sha256:h1");
        assert!(
            fix.waits(&joiner, Some(&host), &ask(1, None), t0),
            "the ask the session made with the host's print waits for the match"
        );
        assert!(!fix.waits(&joiner, None, &ask(1, None), t0), "no host print yet");
        let hosting = session(Phase::Connecting("creating".into()), true);
        assert!(
            !fix.waits(&hosting, Some(&host), &ask(1, None), t0),
            "the host matches nobody"
        );
        let fix = matched(&host.digest, Handed::default(), t0);
        assert!(!fix.waits(&joiner, Some(&host), &ask(1, None), t0 + SETTLE));
        assert!(
            fix.waits(&joiner, Some(&print("sha256:h2")), &ask(1, None), t0 + SETTLE),
            "a match for another host print doesn't count"
        );
    }

    #[test]
    fn the_launch_after_the_match_waits_for_an_ask_from_the_room_profiles_fingerprint() {
        let t0 = Instant::now();
        let host = print("sha256:h1");
        let key = Some(host.digest.as_str());
        let handed = Handed {
            print: "room".into(),
            out: Some(4),
        };
        let mut fix = matched(&host.digest, handed, t0);
        let before = ask(4, Some("library"));
        assert!(fix.holds(key, Some(&before), t0 + SETTLE));
        assert!(fix.holds(key, Some(&before), t0 + NAMED_ASK_WAIT - Duration::from_millis(1)));
        assert!(
            !fix.holds(key, Some(&before), t0 + NAMED_ASK_WAIT),
            "it can't wait forever on a session that never asks again"
        );
        let after = ask(5, Some("room"));
        assert!(
            fix.holds(key, Some(&after), t0),
            "the session takes the room profile first"
        );
        assert!(!fix.holds(key, Some(&after), t0 + SETTLE));
        fix.took();
        assert!(
            !fix.holds(key, Some(&ask(6, Some("game"))), t0 + SETTLE),
            "a later ask comes from the game the launch started"
        );
    }

    #[test]
    fn an_ask_that_names_no_fingerprint_waits_a_while_for_the_session_to_ask_again() {
        let t0 = Instant::now();
        let host = print("sha256:h1");
        let key = Some(host.digest.as_str());
        let handed = Handed {
            print: "room".into(),
            out: Some(4),
        };
        let fix = matched(&host.digest, handed, t0);
        assert!(
            fix.holds(key, Some(&ask(4, None)), t0 + SETTLE),
            "the ask out during the match"
        );
        assert!(
            !fix.holds(key, Some(&ask(4, None)), t0 + ASK_WAIT),
            "nothing changed for it to ask again"
        );
        assert!(
            !fix.holds(key, Some(&ask(5, None)), t0 + SETTLE),
            "asked again after the match"
        );
        let fix = matched(&host.digest, Handed::default(), t0);
        assert!(
            !fix.holds(key, Some(&ask(1, None)), t0 + SETTLE),
            "no ask was out during the match"
        );
    }

    #[test]
    fn the_addons_step_shows_the_match_progress_and_a_failure_with_retry() {
        let steps = vec![
            serde_json::from_value::<SessionStep>(serde_json::json!({"id": "room", "state": "done"}))
                .unwrap(),
            serde_json::from_value::<SessionStep>(serde_json::json!({
                "id": "addons", "state": "done", "warning": true,
                "problem": {"code": "addons_differ", "text": "3 addons differ.", "retry": false}}))
            .unwrap(),
            serde_json::from_value::<SessionStep>(serde_json::json!({"id": "build", "state": "pending"}))
                .unwrap(),
        ];
        let state = stepped(Phase::Connecting("joining".into()), false, steps);
        let progress = Progress {
            done: 1,
            total: 3,
            bytes: 5 << 20,
            total_bytes: 12 << 20,
            name: "Driver Manager".into(),
            version: "0.1.3".into(),
            replacing: Some("0.1.4".into()),
            reading: None,
        };
        let mut running = state.clone();
        patch(&mut running, &FixView::Running(progress.clone()));
        let card = StepCard::of(&running, false).unwrap();
        let row = card.rows.iter().find(|r| r.id == "addons").unwrap();
        assert_eq!(row.state, StepState::Active);
        assert!(row.problem.is_none() && !row.warning);
        assert_eq!(
            row.detail.as_deref(),
            Some("Installs Driver Manager 0.1.3, replacing your 0.1.4: 1 of 3 addons, 5 of 12 MB")
        );
        let fresh = Progress {
            replacing: None,
            name: "SWOFTY 2012".into(),
            version: "1.0.6".into(),
            ..progress.clone()
        };
        let mut running = state.clone();
        patch(&mut running, &FixView::Running(fresh));
        let card = StepCard::of(&running, false).unwrap();
        let row = card.rows.iter().find(|r| r.id == "addons").unwrap();
        assert_eq!(
            row.detail.as_deref(),
            Some("Installing SWOFTY 2012 1.0.6: 1 of 3 addons, 5 of 12 MB")
        );
        let read = Progress {
            reading: Some(Reading {
                done: 3,
                total: 14,
                bytes: 6 << 30,
                total_bytes: 21 << 30,
            }),
            ..progress
        };
        let mut running = state.clone();
        patch(&mut running, &FixView::Running(read));
        let card = StepCard::of(&running, false).unwrap();
        let row = card.rows.iter().find(|r| r.id == "addons").unwrap();
        assert_eq!(
            row.detail.as_deref(),
            Some("Checking your addons: 3 of 14, 6.00 GB of 21.00 GB")
        );
        let mut failed = state;
        patch(
            &mut failed,
            &FixView::Failed(FixFailure::Other("SWOFTY 2012 1.0.6: no space left".into())),
        );
        let card = StepCard::of(&failed, false).unwrap();
        let row = card.rows.iter().find(|r| r.id == "addons").unwrap();
        assert_eq!(row.state, StepState::Failed);
        let problem = row.problem.as_ref().unwrap();
        assert!(problem.retry);
        assert_eq!(
            problem.text,
            "Couldn't match the host's addons: SWOFTY 2012 1.0.6: no space left"
        );
        assert!(card.rows.iter().find(|r| r.id == "build").unwrap().dimmed);
    }

    #[test]
    fn a_private_room_lists_every_addon_to_add_to_the_library_and_offers_to_check_again() {
        let blockers = vec![
            Blocker::Addon {
                name: "League Stewarding".into(),
                version: semver::Version::new(1, 1, 0),
                why: Unlisted::NotListed,
            },
            Blocker::Addon {
                name: "Private Liveries".into(),
                version: semver::Version::new(0, 4, 2),
                why: Unlisted::OtherCopy,
            },
        ];
        let names = missing_addons(&blockers).unwrap();
        assert_eq!(names, ["League Stewarding 1.1.0", "Private Liveries 0.4.2"]);
        let mut other = blockers.clone();
        other.push(Blocker::Game);
        assert_eq!(
            missing_addons(&other),
            Err("Your F1 25 is another version than the host's".to_owned()),
            "something the Library can't fix is the error"
        );

        let steps = vec![
            serde_json::from_value::<SessionStep>(serde_json::json!({"id": "room", "state": "done"}))
                .unwrap(),
            serde_json::from_value::<SessionStep>(serde_json::json!({"id": "addons", "state": "active"}))
                .unwrap(),
        ];
        let mut state = stepped(Phase::Connecting("joining".into()), false, steps);
        patch(&mut state, &FixView::Failed(FixFailure::Missing(names)));
        assert_eq!(
            state.steps[1].problem.as_ref().map(|p| p.code.as_str()),
            Some(ADDONS_MISSING)
        );
        let card = StepCard::of(&state, false).unwrap();
        let row = card.rows.iter().find(|r| r.id == "addons").unwrap();
        assert_eq!(row.state, StepState::Failed);
        assert!(row.missing);
        assert_eq!(
            row.problem.as_ref().unwrap().text,
            "Add these 2 addons to your Library to join"
        );
        assert_eq!(row.fixes, ["League Stewarding 1.1.0", "Private Liveries 0.4.2"]);
        assert!(!card.rows.iter().find(|r| r.id == "room").unwrap().missing);
    }
}

mod career {
    use std::time::{Duration, Instant};

    use swofty_core::online::multiplayer::types::{
        CAREER_PLAYERS, Career, GameStatus, MemberStage, Phase, RoomInfo, RoomMode, RoomSettings,
        RoomSummary, SessionState, StepState,
    };

    use super::super::career::{
        Again, CAREERS_EVERY, CAREERS_RETRY, CareerCard, CareerNow, Careers, Listing, Offer, Part, Pick,
        career_by_hand, career_code_hint, career_doing, career_lost_word, career_member_word, career_meta,
        career_steps, career_title, career_wait_lines, career_waits, coop_room_name, delete_question,
        delete_warning, open_elsewhere, outdated_lines, pickable,
    };
    use super::super::model::{
        ChangeStep, JoinAnswer, OwnFix, RoomHeld, StepCard, after_access_change, back_word, change_step,
        followed, form_on, game_unasked, is_coop_room, join_answer, kept_form, race_settings, room_held,
        strip_words,
    };
    use super::super::state::{RoomDialog, listed_rooms};
    use super::super::tracker::{Here, races};
    use super::{failed_step, member, room, row, session, step, stepped};
    use crate::shell::Page;

    /// A saved career of `members` (id and name), the first of whom started it, as that player has it listed.
    fn career(id: &str, members: &[(&str, &str)]) -> Career {
        let members: Vec<serde_json::Value> = members
            .iter()
            .map(|(id, name)| serde_json::json!({"user_id": id, "name": name}))
            .collect();
        serde_json::from_value(serde_json::json!({
            "career_id": id, "created_at": 1_000, "updated_at": 5_000, "version": 12,
            "owner": members[0]["user_id"], "owned": true, "members": members, "room": null,
        }))
        .unwrap()
    }

    /// The same career as its other member has it listed.
    fn joined(id: &str, members: &[(&str, &str)]) -> Career {
        Career {
            owned: false,
            ..career(id, members)
        }
    }

    fn listed(list: Vec<Career>) -> Careers {
        let mut careers = Careers::default();
        careers.took(Ok(list), Instant::now());
        careers
    }

    fn career_room(career_id: Option<&str>) -> RoomInfo {
        serde_json::from_value(serde_json::json!({
            "code": "F1-7KQ2MX", "name": "Co-op career", "public": false, "category": "f1_2025",
            "max_members": 2, "started": false, "host": "u1", "mode": "career", "career_id": career_id,
        }))
        .unwrap()
    }

    fn in_career_room(phase: Phase, host: bool, career_id: Option<&str>) -> SessionState {
        let mut state = session(phase, host);
        state.room = Some(career_room(career_id));
        state
    }

    #[test]
    fn the_careers_are_read_at_once_and_again_sooner_once_they_have_read() {
        let now = Instant::now();
        let mut c = Careers::default();
        assert!(!c.available(), "nothing answered yet");
        assert!(c.due(now), "asked at once");
        c.polling = true;
        assert!(!c.due(now), "not while a read runs");
        c.took(Err("this module has no op `careers.list`".into()), now);
        assert!(!c.available(), "a session module that doesn't list careers");
        assert!(!c.due(now + CAREERS_EVERY), "not asked again that soon");
        assert!(
            c.due(now + CAREERS_RETRY),
            "asked again for a module that updated"
        );

        let later = now + CAREERS_RETRY;
        c.took(Ok(Vec::new()), later);
        assert!(c.available());
        assert!(c.error.is_none());
        assert!(!c.due(later + CAREERS_EVERY / 2));
        assert!(c.due(later + CAREERS_EVERY));
        c.took(Err("the room server didn't answer".into()), later + CAREERS_EVERY);
        assert!(c.available(), "one failed read doesn't take the careers away");
        assert_eq!(c.error.as_deref(), Some("the room server didn't answer"));
        c.refresh();
        assert!(c.due(later + CAREERS_EVERY), "a refresh reads at once");
    }

    #[test]
    fn the_co_op_page_shows_its_careers_or_what_stands_in_for_them() {
        const NO_ACCESS: &str = "your Discord account does not have Multiplayer Access";
        let now = Instant::now();
        let mut c = Careers::default();
        assert_eq!(c.listing(), Listing::Loading, "the first read is out");

        c.took(Err(NO_ACCESS.into()), now);
        assert_eq!(
            c.listing(),
            Listing::Refused(NO_ACCESS),
            "the room server's sentence stands where the list would, not a spinner or an empty list"
        );

        c.took(Ok(Vec::new()), now);
        assert_eq!(c.listing(), Listing::Empty);
        c.took(Err("the room server didn't answer".into()), now);
        assert_eq!(
            c.listing(),
            Listing::Refused("the room server didn't answer"),
            "with nothing listed, a later failure says why too"
        );

        let saved = vec![career("4411", &[("u1", "Ana"), ("u2", "Max")])];
        c.took(Ok(saved.clone()), now);
        assert_eq!(c.listing(), Listing::Careers(&saved));
        c.took(Err(NO_ACCESS.into()), now);
        assert_eq!(
            c.listing(),
            Listing::Careers(&saved),
            "careers that are listed stay, with the reason under them"
        );
        assert_eq!(c.error.as_deref(), Some(NO_ACCESS));
    }

    #[test]
    fn the_co_op_page_offers_rooms_only_with_a_session_module_that_knows_them() {
        let now = Instant::now();
        let asks = |c: &Careers| {
            (
                c.settings("Ana's career".into(), &Pick::New).is_some(),
                c.settings("Ana's career".into(), &Pick::Saved("4411".into()))
                    .is_some(),
            )
        };
        let mut c = Careers::default();
        assert_eq!(c.offer(), Offer::Unknown, "nothing answered yet");
        assert_eq!(asks(&c), (false, false), "so no room is asked for");
        assert_eq!(c.listing(), Listing::Loading);

        c.took(Err("this module has no op `careers.list`".into()), now);
        assert_eq!(
            c.offer(),
            Offer::Outdated,
            "a session module from before career rooms"
        );
        assert_eq!(asks(&c), (false, false), "which would open a race room");
        assert_eq!(
            c.listing(),
            Listing::Outdated,
            "the page says so in place of the module's sentence"
        );
        let said = outdated_lines(OwnFix::Restart).join(" ");
        assert!(said.contains("newer session module"), "{said}");
        assert!(said.contains("Restart the launcher to update it"), "{said}");
        let [_, too_old] = outdated_lines(OwnFix::UpdateLauncher);
        assert_eq!(too_old, "Update the launcher.");
        let [_, missed] = outdated_lines(OwnFix::RestartMayHelp);
        assert_eq!(missed, "Restarting the launcher may help.");
        let [_, unsure] = outdated_lines(OwnFix::Nothing);
        assert_eq!(unsure, "Restarting or updating the launcher may help.");

        for failed in [
            "the room server didn't answer",
            "your Discord account does not have Multiplayer Access",
            "the session module isn't loaded",
        ] {
            c.took(Err(failed.into()), now);
            assert_eq!(c.offer(), Offer::Unknown, "{failed}");
            assert_eq!(asks(&c), (false, false), "{failed}");
            assert_eq!(c.listing(), Listing::Refused(failed));
        }

        c.took(Ok(vec![career("4411", &[("u1", "Ana"), ("u2", "Max")])]), now);
        assert_eq!(c.offer(), Offer::Ready);
        assert_eq!(asks(&c), (true, true));
        c.took(Err("the room server didn't answer".into()), now);
        assert_eq!(
            c.offer(),
            Offer::Ready,
            "a module that read the careers once knows career rooms"
        );
        assert_eq!(asks(&c), (true, true));
    }

    #[test]
    fn a_room_that_didnt_open_keeps_its_popup_and_its_error_while_the_player_is_elsewhere() {
        let create = || Some(RoomDialog::Create);
        assert_eq!(
            kept_form(create(), None, false),
            (None, None),
            "a popup nothing was asked of closes with its page"
        );

        // The player leaves while the room is being opened, and it fails while they are away.
        let (dialog, error) = kept_form(create(), None, true);
        assert_eq!(
            (&dialog, &error),
            (&create(), &None),
            "the popup waits for the answer"
        );
        let failed = Some("Couldn't read your addons: the profile is missing".to_owned());
        // Coming back is a page change as well.
        let (dialog, error) = kept_form(dialog, failed.clone(), false);
        assert_eq!(
            (&dialog, &error),
            (&create(), &failed),
            "back on the page, the popup says why the room didn't open"
        );
        assert_eq!(
            kept_form(dialog, error, false),
            (create(), failed.clone()),
            "and it stays until the player closes it or tries again"
        );
        assert_eq!(
            kept_form(None::<RoomDialog>, failed.clone(), false),
            (None, failed),
            "a start that had no popup keeps its error under the page's actions"
        );
    }

    #[test]
    fn a_room_that_didnt_open_says_so_only_on_the_page_that_asked_for_it() {
        let (mp, coop) = (Page::Multiplayer, Page::Coop);
        for here in [mp, coop] {
            for from_coop in [false, true] {
                assert!(
                    form_on(here, from_coop, false),
                    "a popup nothing was asked of is on the page that opened it"
                );
            }
        }
        // New career on the Co-op page, without F1 25: the error is the Co-op page's.
        assert!(form_on(coop, true, true));
        assert!(
            !form_on(mp, true, true),
            "the Multiplayer page asked for nothing, so it shows no error and no popup"
        );
        // Create room or Join with code on the Multiplayer page, while it is being opened or once it failed.
        assert!(form_on(mp, false, true));
        assert!(
            !form_on(coop, false, true),
            "the Co-op page doesn't show the Multiplayer page's join popup or its error"
        );
    }

    #[test]
    fn the_careers_are_one_sign_ins_and_go_when_it_does() {
        let now = Instant::now();
        let anas = vec![career("4411", &[("u1", "Ana"), ("u2", "Max")])];
        let read_by_ana = || {
            let mut c = Careers::default();
            assert!(c.belongs_to(Some("ana")));
            c.took(Ok(anas.clone()), now);
            c.deleted(
                "4411",
                Err("only the player who started the career can delete it".into()),
            );
            c
        };

        let mut c = read_by_ana();
        assert!(!c.belongs_to(Some("ana")), "the same sign-in, checked again");
        assert_eq!(c.listing(), Listing::Careers(&anas));
        assert!(c.is_for("ana"));

        assert!(c.belongs_to(None), "signed out");
        assert_eq!(c.listing(), Listing::Loading, "nothing is left of them");
        assert!(c.list.is_empty() && c.error.is_none() && c.refused.is_none());
        assert_eq!(c.offer(), Offer::Unknown);
        assert!(!c.is_for("ana"), "an answer still on its way is nobody's");

        let mut c = read_by_ana();
        (c.polling, c.deleting) = (true, Some("4411".into()));
        assert!(c.belongs_to(Some("max")), "another account signed in");
        assert!(c.list.is_empty() && c.refused.is_none());
        assert!(
            !c.polling && c.deleting.is_none(),
            "its own read and delete start afresh"
        );
        assert!(c.due(now), "and its careers are asked for at once");
        assert!(!c.is_for("ana") && c.is_for("max"));
        c.took(Err("the room server didn't answer".into()), now);
        assert_eq!(
            c.listing(),
            Listing::Refused("the room server didn't answer"),
            "its own failed read shows its sentence, not the first account's careers"
        );
    }

    #[test]
    fn a_co_op_room_is_private_for_two_and_names_the_career_it_continues() {
        let c = listed(vec![career("4411", &[("u1", "Ana"), ("u2", "Max")])]);
        let new = c.settings("Ana's career".into(), &Pick::New).unwrap();
        assert_eq!(new.mode, RoomMode::Career);
        assert_eq!(new.max_members, CAREER_PLAYERS);
        assert_eq!(new.career_id, None, "a new career");
        assert_eq!(new.name.as_deref(), Some("Ana's career"));
        assert!(!new.public, "never listed");

        let saved = c
            .settings("Ana's career".into(), &Pick::Saved("4411".into()))
            .unwrap();
        assert_eq!(saved.career_id.as_deref(), Some("4411"));
        assert_eq!((saved.mode, saved.public), (RoomMode::Career, false));
        assert_eq!(
            c.settings("Ana's career".into(), &Pick::Saved("nope".into())),
            None,
            "a career that isn't listed opens no room"
        );

        assert_eq!(coop_room_name(Some("Ana")), "Ana's career");
        assert_eq!(coop_room_name(None), "Co-op career");
    }

    #[test]
    fn the_create_popup_asks_for_a_race_room_and_has_no_mode_to_choose() {
        for public in [true, false] {
            let room = race_settings("Sunday".into(), public, 12);
            assert_eq!(
                (room.mode, room.max_members, room.career_id.clone()),
                (RoomMode::Race, 12, None)
            );
            assert_eq!(room.public, public);
            assert_eq!(room.name.as_deref(), Some("Sunday"));
            let sent = serde_json::to_value(&room).unwrap();
            assert!(
                sent.get("mode").is_none() && sent.get("career_id").is_none(),
                "the room server is asked as it was before co-op rooms"
            );
        }
    }

    #[test]
    fn a_profiles_career_stays_marked_while_the_list_has_it() {
        let mut c = Careers {
            focus: Some("4411".into()),
            ..Careers::default()
        };
        c.settle_focus();
        assert_eq!(c.focus.as_deref(), Some("4411"), "kept while the careers read");
        c.took(Ok(vec![joined("4411", &[("u1", "Ana")])]), Instant::now());
        c.settle_focus();
        assert_eq!(c.focus.as_deref(), Some("4411"), "listed");
        c.focus = Some("9999".into());
        c.settle_focus();
        assert_eq!(
            c.focus, None,
            "a career the list doesn't have just opens the page"
        );
        c.focus = Some("4411".into());
        c.took(Ok(Vec::new()), Instant::now());
        c.settle_focus();
        assert_eq!(c.focus, None, "no careers");
    }

    #[test]
    fn a_career_a_room_has_open_cant_be_continued_in_a_second_room() {
        let mut open = career("4411", &[("u1", "Ana"), ("u2", "Max")]);
        open.room = Some("F1-QW8RTZ".into());
        let free = career("4398", &[("u1", "Ana")]);
        assert!(!pickable(&open));
        assert!(pickable(&free));

        let mut c = listed(vec![open.clone(), free.clone()]);
        assert_eq!(c.settings("Co-op".into(), &Pick::Saved("4411".into())), None);
        assert!(c.settings("Co-op".into(), &Pick::Saved("4398".into())).is_some());

        let taken = Career {
            room: Some("F1-AAAAAA".into()),
            ..free.clone()
        };
        c.took(Ok(vec![open.clone(), taken]), Instant::now());
        assert_eq!(
            c.settings("Co-op".into(), &Pick::Saved("4398".into())),
            None,
            "a room opened it since"
        );
        c.took(Ok(vec![open, free]), Instant::now());
        assert!(
            c.settings("Co-op".into(), &Pick::Saved("4398".into())).is_some(),
            "it can be continued again once that room closed"
        );
    }

    #[test]
    fn a_co_op_room_the_server_turns_away_goes_back_to_the_careers_with_its_sentence() {
        const OPEN: &str = "this career is already open in another room";
        const NO_ACCESS: &str = "your Discord account does not have Multiplayer Access";
        const NOT_YOURS: &str = "you can only continue a career you are in";
        let refused = |phase: Phase, code: &str, text: &str| {
            let problem = serde_json::json!({"code": code, "text": text, "retry": false});
            stepped(
                phase,
                true,
                vec![step("account", "done"), failed_step("room", problem)],
            )
        };
        let failed = || Phase::Failed("refused".into());
        let state = refused(failed(), "request_refused", OPEN);

        let mut c = listed(vec![career("4411", &[("u1", "Ana"), ("u2", "Max")])]);
        assert_eq!(c.turned_away(&state), None, "the page asked for nothing");
        c.asks(None);
        assert_eq!(c.turned_away(&state), None, "a room joined by its code");
        let race = race_settings("Sunday".into(), false, 12);
        c.asks(Some(&race));
        assert_eq!(c.turned_away(&state), None, "a race room keeps its page");

        let settings = c.settings("Co-op".into(), &Pick::Saved("4411".into())).unwrap();
        c.asks(Some(&settings));
        assert_eq!(c.pick, Pick::Saved("4411".into()), "the career it asked for");
        for why in [OPEN, NO_ACCESS, NOT_YOURS] {
            assert_eq!(
                c.turned_away(&refused(failed(), "request_refused", why))
                    .as_deref(),
                Some(why),
                "the room server's own sentence"
            );
        }
        assert_eq!(
            c.turned_away(&refused(failed(), "server_unreachable", OPEN)),
            None,
            "a failure that isn't the server's refusal stays on the room's page, where it can be retried"
        );
        assert_eq!(
            c.turned_away(&refused(
                Phase::Connecting("Opening the room".into()),
                "request_refused",
                OPEN
            )),
            None,
            "not while the session is still trying"
        );
        let mut opened = state.clone();
        opened.room = Some(career_room(Some("4411")));
        assert_eq!(c.turned_away(&opened), None, "a room that opened has its page");

        c.refuse(NO_ACCESS.into());
        assert_eq!(c.refused.as_deref(), Some(NO_ACCESS));
        assert!(c.due(Instant::now()), "the careers are read again");
        assert_eq!(c.turned_away(&state), None, "told once");
        c.asks(Some(&c.settings("Co-op".into(), &Pick::New).unwrap()));
        assert_eq!(c.refused, None, "asking again clears it");
        assert_eq!(c.pick, Pick::New);

        c.saw(&in_career_room(Phase::InLobby, true, Some("4411")));
        assert_eq!(
            c.turned_away(&state),
            None,
            "the room opened, so nothing is followed any more"
        );
    }

    #[test]
    fn a_rooms_page_goes_by_what_the_room_is_and_until_then_by_where_it_was_asked_for() {
        let career = career_room(None);
        let race: RoomInfo = serde_json::from_value(serde_json::json!({
            "code": "F1-7KQ2MX", "name": "Sunday league", "public": true, "category": "f1_2025",
            "max_members": 20, "started": false, "host": "u1",
        }))
        .unwrap();
        for from_coop in [false, true] {
            assert!(is_coop_room(Some(&career), from_coop));
            assert!(
                !is_coop_room(Some(&race), from_coop),
                "a race room is one wherever its code was typed"
            );
        }
        assert!(is_coop_room(None, true), "asked for on the Co-op page");
        assert!(!is_coop_room(None, false));

        let (mp, coop) = (Page::Multiplayer, Page::Coop);
        assert!(followed(Some(mp), Some(coop), mp, false) == Some(coop));
        assert!(followed(Some(coop), Some(mp), coop, false) == Some(mp));
        assert!(
            followed(Some(mp), Some(coop), Page::News, false).is_none(),
            "a player on another page stays there"
        );
        assert!(
            followed(Some(mp), Some(coop), mp, true).is_none(),
            "and one who stepped out to the list"
        );
        assert!(followed(Some(mp), Some(mp), mp, false).is_none());
        assert!(
            followed(None, Some(coop), mp, false).is_none(),
            "a room just opened"
        );
        assert!(
            followed(Some(coop), None, coop, false).is_none(),
            "a room just left"
        );
    }

    #[test]
    fn only_a_private_race_room_takes_any_addon() {
        let career = career_room(Some("5"));
        let race = |public| RoomInfo {
            public,
            mode: RoomMode::Race,
            career_id: None,
            ..career.clone()
        };
        assert!(race(false).takes_any_addon());
        assert!(!race(true).takes_any_addon());
        assert!(
            !career.public && !career.takes_any_addon(),
            "a career's room is private too"
        );
        let settings = |public, mode| RoomSettings {
            public,
            mode,
            ..RoomSettings::default()
        };
        assert!(settings(false, RoomMode::Race).takes_any_addon());
        assert!(!settings(true, RoomMode::Race).takes_any_addon());
        assert!(!settings(false, RoomMode::Career).takes_any_addon());
    }

    #[test]
    fn joining_with_a_room_already_shows_it_or_says_why_not() {
        assert_eq!(join_answer(false, RoomHeld::None), JoinAnswer::Joins);
        for held in [RoomHeld::None, RoomHeld::In] {
            assert_eq!(
                join_answer(true, held),
                JoinAnswer::Shows,
                "an invite to the room the player is in, a previewed one too"
            );
        }
        assert_eq!(
            join_answer(false, RoomHeld::In),
            JoinAnswer::Says("Leave your room first, then join this one.")
        );
        assert_eq!(
            join_answer(false, RoomHeld::Opening),
            JoinAnswer::Says("A room is already opening. Wait a moment, then join again.")
        );
        for own in [false, true] {
            assert_eq!(
                join_answer(own, RoomHeld::Leaving),
                JoinAnswer::Says("Leaving the room…")
            );
            assert_eq!(
                join_answer(own, RoomHeld::Over),
                JoinAnswer::Joins,
                "a room that is over, or the same one its host opened again"
            );
        }
    }

    #[test]
    fn only_a_room_that_is_over_makes_way_for_another() {
        let held = |phase: Phase| {
            let held = room_held(true, false, false, Some(&in_career_room(phase, false, None)));
            (held, held.makes_way())
        };
        assert_eq!(held(Phase::InLobby), (RoomHeld::In, false));
        assert_eq!(held(Phase::Racing), (RoomHeld::In, false));
        assert_eq!(held(Phase::WaitingForGame("wait".into())), (RoomHeld::In, false));
        assert_eq!(held(Phase::Ended("closed".into())), (RoomHeld::Over, true));
        assert_eq!(held(Phase::Failed("lost".into())), (RoomHeld::Over, true));

        let connecting = session(Phase::Connecting("Opening the room".into()), false);
        let failed = session(Phase::Failed("refused".into()), false);
        assert_eq!(
            room_held(true, false, false, Some(&connecting)),
            RoomHeld::Opening
        );
        assert_eq!(room_held(true, false, false, None), RoomHeld::Opening);
        assert_eq!(room_held(true, false, true, None), RoomHeld::Opening);
        assert_eq!(room_held(true, false, false, Some(&failed)), RoomHeld::Over);
        assert_eq!(
            room_held(true, true, false, Some(&failed)),
            RoomHeld::Leaving,
            "already on its way out"
        );
        assert_eq!(room_held(false, false, false, Some(&connecting)), RoomHeld::None);
        assert!(!RoomHeld::Leaving.makes_way() && !RoomHeld::Opening.makes_way());
    }

    #[test]
    fn the_next_room_opens_once_the_one_that_is_over_is_left() {
        let (soon, late) = (Duration::from_secs(1), Duration::from_secs(16));
        assert_eq!(change_step(RoomHeld::None, soon, false), ChangeStep::Open);
        assert_eq!(change_step(RoomHeld::None, late, false), ChangeStep::Open);
        for unasked in [false, true] {
            assert_eq!(change_step(RoomHeld::Leaving, soon, unasked), ChangeStep::Wait);
            assert_eq!(change_step(RoomHeld::Leaving, late, unasked), ChangeStep::Late);
            for held in [RoomHeld::Opening, RoomHeld::In, RoomHeld::Over] {
                assert_eq!(
                    change_step(held, soon, unasked),
                    ChangeStep::Drop,
                    "the player opened another room meanwhile"
                );
            }
        }
    }

    #[test]
    fn a_game_started_while_the_last_room_is_left_is_asked_about() {
        let step = |running: &[u32], agreed: &[u32]| {
            let unasked = game_unasked(running, agreed);
            change_step(RoomHeld::None, Duration::from_secs(1), unasked)
        };
        assert_eq!(step(&[], &[]), ChangeStep::Open);
        assert_eq!(step(&[], &[41]), ChangeStep::Open);
        assert_eq!(
            step(&[41], &[41]),
            ChangeStep::Open,
            "the game the player agreed to close is still closing"
        );
        assert_eq!(step(&[52], &[]), ChangeStep::Ask, "started by hand");
        assert_eq!(step(&[41, 52], &[41]), ChangeStep::Ask);
    }

    #[test]
    fn a_career_open_in_the_partners_room_says_to_join_it() {
        let members = [("u1", "Ana"), ("u2", "Max")];
        let free = joined("4411", &members);
        assert!(pickable(&free));
        assert_eq!(open_elsewhere(&free, false, Some("u2")), None);
        let mut open = free;
        open.room = Some("F1-7KQ2MX".into());
        assert!(!pickable(&open));
        let line = |c: &Career, me| open_elsewhere(c, false, me).unwrap().line;
        assert_eq!(
            line(&open, Some("u2")),
            "Open in room F1-7KQ2MX",
            "an older server doesn't say who hosts it"
        );
        open.room_host = Some(open.members[0].clone());
        let away = open_elsewhere(&open, false, Some("u2")).unwrap();
        assert_eq!(
            (away.code.as_str(), away.mine, away.held, away.line.as_str()),
            ("F1-7KQ2MX", false, false, "In Ana's room F1-7KQ2MX")
        );
        let mine = open_elsewhere(&open, false, Some("u1")).unwrap();
        assert_eq!((mine.mine, mine.line.as_str()), (true, "Your room F1-7KQ2MX"));
        open.room_held = true;
        assert_eq!(
            line(&open, Some("u2")),
            "Ana lost connection; the room frees up shortly"
        );
        assert_eq!(
            line(&open, Some("u1")),
            "Your room F1-7KQ2MX",
            "the host isn't told that they are gone"
        );
        assert_eq!(
            open_elsewhere(&open, true, Some("u2")),
            None,
            "its card opens the room"
        );
    }

    #[test]
    fn losing_a_page_while_looking_at_its_room_follows_the_room() {
        let (mp, coop, tt) = (Page::Multiplayer, Page::Coop, Page::Online);
        // Co-op access goes while the player looks at their co-op room: it lives under Rooms now.
        assert!(after_access_change((true, true), coop, (Some(coop), Some(mp)), false) == mp);
        assert!(
            after_access_change((true, true), coop, (Some(coop), Some(mp)), true) == coop,
            "a player who stepped out to the careers stays on the Co-op page, which says Co-op is rolling out"
        );
        assert!(
            after_access_change((true, false), coop, (Some(coop), Some(mp)), false) == tt,
            "with neither page the room has nowhere to show"
        );
        // And the other way round: multiplayer access goes while the player looks at a race room.
        assert!(after_access_change((true, false), mp, (Some(mp), Some(coop)), false) == coop);
        assert!(after_access_change((true, false), mp, (None, None), false) == tt);
        assert!(
            after_access_change((true, true), mp, (Some(mp), Some(mp)), false) == mp,
            "a page that is still the player's stays"
        );
        assert!(after_access_change((true, true), Page::News, (Some(coop), Some(mp)), false) == Page::News);
        assert!(
            after_access_change((false, false), mp, (Some(mp), None), false) == Page::News,
            "signing out leaves the Multiplayer tab for Home"
        );
    }

    #[test]
    fn the_other_rooms_page_says_where_the_room_is_and_opens_it() {
        let (mp, coop) = (Page::Multiplayer, Page::Coop);
        assert_eq!(
            strip_words(mp, coop, "Ana's career"),
            ("You're in a Co-op room".to_owned(), "Open Co-op")
        );
        assert_eq!(
            strip_words(coop, mp, "Sunday league"),
            ("You're in a Multiplayer room".to_owned(), "Open Multiplayer")
        );
        assert_eq!(
            strip_words(coop, coop, "Ana's career"),
            ("You're in Ana's career".to_owned(), "Open room")
        );
        assert_eq!(
            strip_words(mp, mp, "Sunday league"),
            ("You're in Sunday league".to_owned(), "Open room")
        );
        assert_eq!(back_word(coop), "Back to Co-op");
        assert_eq!(back_word(mp), "Back to rooms");
    }

    #[test]
    fn a_saved_career_reads_as_who_it_is_with_and_how_far_it_is() {
        let members = [("u1", "Ana"), ("u2", "Max")];
        let mut both = career("4411", &members);
        assert_eq!(career_title(&both), "With Max");
        assert_eq!(
            career_title(&joined("4411", &members)),
            "With Ana",
            "the partner has it with the player who started it"
        );
        let mut unknown = joined("4411", &members);
        unknown.owner = "u9".into();
        assert_eq!(
            career_title(&unknown),
            "Ana & Max",
            "the list doesn't tell which one the player is"
        );
        assert_eq!(career_title(&career("7", &[("u1", "Ana")])), "No partner yet");
        assert_eq!(career_title(&joined("7", &[("u1", "Ana")])), "No partner yet");

        let now = 5_000 + 2 * 3600;
        assert_eq!(career_meta(&both, now), "Save 12 \u{00b7} Played 2 hours ago");
        both.kind = Some("contracts".into());
        both.room = Some("F1-7KQ2MX".into());
        assert_eq!(
            career_meta(&both, now),
            "Open in room F1-7KQ2MX \u{00b7} Contracts \u{00b7} Save 12 \u{00b7} Played 2 hours ago",
            "the room comes first: it is why the career can't be picked"
        );
        let bare: Career = serde_json::from_value(serde_json::json!({"career_id": "9"})).unwrap();
        assert_eq!(
            career_meta(&bare, now),
            "",
            "what the server leaves out isn't made up"
        );
        assert_eq!(career_title(&bare), "No partner yet");
    }

    #[test]
    fn the_delete_prompt_names_the_partner_who_loses_the_career_too() {
        let mine = career("1", &[("u1", "Ana"), ("u2", "Max")]);
        assert!(mine.owned, "the server says the player started it");
        assert_eq!(delete_question(&mine), "Delete the career with Max?");
        assert_eq!(
            delete_warning(&mine),
            "Its save is deleted for you and Max, and can't be restored."
        );
        let alone = career("7", &[("u1", "Ana")]);
        assert_eq!(delete_question(&alone), "Delete this career?");
        assert_eq!(
            delete_warning(&alone),
            "Its save is deleted and can't be restored."
        );
        let unsaid: Career =
            serde_json::from_value(serde_json::json!({"career_id": "9", "owner": "u1"})).unwrap();
        assert!(!unsaid.owned, "a server that doesn't say offers no delete");
    }

    #[test]
    fn a_deleted_career_leaves_the_list_and_a_refused_delete_says_why() {
        let mut c = listed(vec![
            career("1", &[("u1", "Ana")]),
            career("2", &[("u1", "Ana"), ("u2", "Max")]),
        ]);
        assert!(c.begin_delete("2"));
        assert_eq!(c.deleting.as_deref(), Some("2"));
        assert!(!c.begin_delete("1"), "one delete at a time");

        let refusal = "only the player who started the career can delete it";
        c.deleted("2", Err(refusal.into()));
        assert!(c.deleting.is_none());
        assert_eq!(c.list.len(), 2, "the server refused, so it stays");
        assert_eq!(c.refused.as_deref(), Some(refusal));
        c.took(Ok(c.list.clone()), Instant::now());
        assert_eq!(
            c.refused.as_deref(),
            Some(refusal),
            "the next read of the careers doesn't erase it"
        );

        assert!(c.begin_delete("2"));
        assert!(c.refused.is_none(), "a new try clears the last refusal");
        c.deleted("2", Ok(()));
        assert!(c.find("2").is_none());
        assert!(c.find("1").is_some());
        assert_eq!(
            c.settings("Co-op".into(), &Pick::Saved("2".into())),
            None,
            "the deleted career opens no room"
        );
        assert!(c.due(Instant::now()), "and the list is read again");
    }

    #[test]
    fn a_read_that_a_delete_outran_doesnt_bring_the_career_back() {
        let both = || {
            vec![
                career("1", &[("u1", "Ana")]),
                career("2", &[("u1", "Ana"), ("u2", "Max")]),
            ]
        };
        let mut c = listed(both());
        // A read goes out, then the delete is answered before it.
        c.polling = true;
        assert!(c.begin_delete("2"));
        c.deleted("2", Ok(()));
        let read_at = Instant::now();
        c.took(Ok(both()), read_at);
        assert!(c.find("2").is_none(), "the read may be from before the delete");
        assert!(!c.polling);
        assert!(c.due(read_at), "so the list is read again at once");
        c.polling = true;
        c.took(Ok(vec![career("1", &[("u1", "Ana")])]), read_at);
        assert_eq!(c.list.len(), 1, "a read sent after the delete is taken");
        assert!(!c.due(read_at));

        // With no read out, the next read is taken as it comes.
        let mut c = listed(both());
        assert!(c.begin_delete("2"));
        c.deleted("2", Ok(()));
        c.took(Ok(vec![career("1", &[("u1", "Ana")])]), Instant::now());
        assert_eq!(c.list.len(), 1);
        // A refused delete leaves a read that is out alone.
        let mut c = listed(both());
        c.polling = true;
        assert!(c.begin_delete("2"));
        c.deleted(
            "2",
            Err("only the player who started the career can delete it".into()),
        );
        c.took(Ok(both()), Instant::now());
        assert!(c.find("2").is_some());
    }

    #[test]
    fn a_career_rooms_steps_tell_the_host_and_the_partner_what_to_do_in_the_game() {
        let titles = |host: bool, now: &CareerNow| -> Vec<String> {
            career_steps(host, now).into_iter().map(|s| s.title).collect()
        };
        let last = |host: bool, now: &CareerNow| career_steps(host, now).remove(1).detail;
        let new = CareerNow::of(None, true);
        let created = CareerNow::of(Some("4411"), true);
        let saved = CareerNow::of(Some("4411"), false);
        assert_eq!(new, CareerNow::New);
        assert_eq!(CareerNow::of(None, false), CareerNow::New);
        assert_eq!(created, CareerNow::Created("4411".into()));
        assert_eq!(saved, CareerNow::Continuing("4411".into()));
        assert_eq!(
            (new.id(), created.id(), saved.id()),
            (None, Some("4411"), Some("4411"))
        );

        let wait = "Wait for F1 25";
        let card = "Press the career's card";
        assert_eq!(titles(true, &new), [wait, "Create the career"]);
        assert_eq!(titles(true, &created), [wait, card]);
        assert_eq!(titles(true, &saved), [wait, card]);
        assert_eq!(titles(false, &new), [wait, card]);
        assert_eq!(titles(false, &saved), [wait, card]);
        let opens = |host: bool, now: &CareerNow| career_steps(host, now).remove(0).detail;
        assert_eq!(
            opens(true, &new),
            "It starts for the room and opens the new career wizard by itself."
        );
        assert!(opens(true, &saved).contains("opens Two Player Career by itself, with this career selected"));
        assert_eq!(
            opens(false, &saved),
            "It starts for the room and opens Two Player Career by itself."
        );
        assert!(
            opens(false, &new).contains("once the host has created the career"),
            "a partner's game has nothing to open before that"
        );
        assert_eq!(
            last(true, &new),
            "At \"Add Friend to Game\" choose Skip, then confirm to the end. Your partner joins by themselves once you're in the lobby."
        );
        assert!(last(true, &saved).contains("wait in its lobby until your partner joins"));
        assert_eq!(last(false, &new), "Then make your driver if F1 25 asks.");
        assert_eq!(last(false, &saved), last(false, &new));
        for (host, now) in [(true, &new), (true, &saved), (false, &new), (false, &saved)] {
            let said: Vec<String> = career_steps(host, now)
                .into_iter()
                .flat_map(|s| [s.title, s.detail])
                .collect();
            assert!(
                !said.join(" ").contains("main menu"),
                "the game opens the mode, so no step sends the player to it: {said:?}"
            );
        }
        assert_eq!(
            career_by_hand(),
            "If F1 25 stays on its main menu, open Career > Two Player Career.",
            "what to do when the game didn't open it"
        );
        assert_eq!(Part::of(true, false), Part::Creates);
        assert_eq!(Part::of(true, true), Part::Continues);
        assert_eq!(Part::of(false, false), Part::Joins);
        assert_eq!(Part::of(false, true), Part::Joins);

        assert_eq!(new.title(), "New career");
        assert_eq!(created.title(), "New career");
        assert_eq!(saved.title(), "Continuing a saved career");
        assert_eq!(new.detail(false).as_deref(), Some("Not created yet"));
        assert_eq!(created.detail(true).as_deref(), Some("Created in this room"));
        assert_eq!(
            saved.detail(false).as_deref(),
            Some("Career ID 4411"),
            "all the launcher knows of a career the list doesn't have"
        );
        assert_eq!(saved.detail(true), None, "the list says who it is with instead");
    }

    #[test]
    fn a_career_rooms_page_says_which_career_it_plays_and_who_it_is_with() {
        let now = 5_000 + 3600;
        let mut careers = listed(vec![career("4411", &[("u1", "Ana"), ("u2", "Max")])]);
        let mut state = in_career_room(Phase::WaitingForGame("loading".into()), true, None);
        careers.saw(&state);
        let card = CareerCard::of(&state, &careers, now).unwrap();
        assert_eq!(card.title, "New career");
        assert_eq!(card.lines, ["Not created yet"]);
        assert_eq!(card.steps.len(), 2);
        assert_eq!(card.steps[1].title, "Create the career");
        assert_eq!(
            card.note,
            Some(career_by_hand()),
            "with what to do if the game doesn't open the mode"
        );

        state.room = Some(career_room(Some("4411")));
        careers.saw(&state);
        assert!(
            careers.due(Instant::now()),
            "the room's new career reads the list again"
        );
        let card = CareerCard::of(&state, &careers, now).unwrap();
        assert_eq!(card.title, "New career");
        assert_eq!(
            card.lines,
            [
                "Created in this room",
                "With Max \u{00b7} Save 12 \u{00b7} Played 1 hour ago"
            ]
        );
        assert_eq!(card.steps[1].title, "Press the career's card");

        state.phase = Phase::InLobby;
        let playing = CareerCard::of(&state, &careers, now).unwrap();
        assert!(
            playing.steps.is_empty() && playing.note.is_none(),
            "nothing is left to do once the game is in the career"
        );

        // With a session that reports steps, the list shows only until the game is up: from its lobby step
        // on, the session's own wait says what to do, also when the game leaves the career and comes back.
        let at = |game: &str, lobby: &str| {
            let mut s = state.clone();
            s.phase = Phase::WaitingForGame("loading".into());
            s.steps = vec![step("game", game), step("lobby", lobby)];
            CareerCard::of(&s, &careers, now).unwrap()
        };
        assert_eq!(at("active", "pending").steps.len(), 2, "F1 25 is still starting");
        for lobby in ["active", "done", "active", "failed"] {
            let card = at("done", lobby);
            assert!(card.steps.is_empty() && card.note.is_none(), "{lobby}");
            assert_eq!(card.title, "New career", "{lobby}");
            assert_eq!(card.lines.len(), 2, "{lobby}: the career stays told");
        }
        state.phase = Phase::Ended("the host closed the room".into());
        assert!(CareerCard::of(&state, &careers, now).is_none());

        careers.left();
        careers.took(
            Ok(vec![joined("4411", &[("u1", "Ana"), ("u2", "Max")])]),
            Instant::now(),
        );
        let partner = in_career_room(Phase::Connecting("joining".into()), false, Some("4411"));
        careers.saw(&partner);
        let card = CareerCard::of(&partner, &careers, now).unwrap();
        assert_eq!(card.title, "Continuing a saved career");
        assert_eq!(
            card.lines,
            ["With Ana \u{00b7} Save 12 \u{00b7} Played 1 hour ago"]
        );
        assert_eq!(card.steps[1].title, "Press the career's card");
        careers.took(Ok(Vec::new()), Instant::now());
        assert_eq!(
            CareerCard::of(&partner, &careers, now).unwrap().lines,
            ["Career ID 4411"],
            "a career the list doesn't have"
        );

        let race = session(Phase::InLobby, true);
        assert!(CareerCard::of(&race, &careers, now).is_none());
    }

    #[test]
    fn a_career_rooms_step_row_has_no_race_step_and_asks_for_the_career_in_the_game() {
        let steps = vec![
            step("game", "done"),
            step("lobby", "active"),
            step("race", "pending"),
        ];
        let mut state = stepped(Phase::WaitingForGame("loading".into()), true, steps);
        let race = StepCard::of(&state, false).unwrap();
        assert_eq!(race.rows.len(), 3);
        assert_eq!(row(&race, "lobby").title, "Open the lobby");
        assert_eq!(row(&race, "lobby").detail.as_deref(), Some("Lobby detail"));

        state.room = Some(career_room(None));
        let card = StepCard::of(&state, false).unwrap();
        let ids: Vec<&str> = card.rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["game", "lobby"]);
        assert_eq!(row(&card, "game").title, "Start F1 25");
        assert_eq!(row(&card, "lobby").title, "Enter the career");
        assert_eq!(row(&card, "lobby").state, StepState::Active);
        assert_eq!(
            row(&card, "lobby").detail.as_deref(),
            Some("Lobby detail"),
            "the session's wait, which says what to do in the game"
        );
        state.steps[1].detail = Some("joining the host's LAN lobby in the game".into());
        assert_eq!(
            row(&StepCard::of(&state, false).unwrap(), "lobby").detail,
            None,
            "a race room's line: a career room's game shows no LAN lobby"
        );
        state.steps[1].detail = Some("open Two Player Career in F1 25 and create the career".into());
        assert_eq!(
            row(&StepCard::of(&state, false).unwrap(), "lobby")
                .detail
                .as_deref(),
            Some("Open Two Player Career in F1 25 and create the career")
        );

        state.steps[1] = failed_step(
            "lobby",
            serde_json::json!({"code": "room_start_failed", "text": "The room didn't start.", "retry": true}),
        );
        let stopped = StepCard::of(&state, false).unwrap();
        assert_eq!(row(&stopped, "lobby").state, StepState::Failed);
        assert_eq!(
            row(&stopped, "lobby").problem.as_ref().unwrap().text,
            "The room didn't start."
        );
        assert_eq!(row(&stopped, "lobby").detail.as_deref(), Some("Lobby detail"));

        state.steps = vec![
            step("game", "done"),
            step("lobby", "done"),
            step("race", "active"),
        ];
        state.phase = Phase::InLobby;
        let playing = StepCard::of(&state, false).unwrap();
        assert_eq!(playing.rows.len(), 2);
        assert!(playing.rows.iter().all(|r| r.hint.is_none()), "no race to start");
        assert!(
            !races(&state, &Here::default()),
            "and no race button for the host"
        );
        state.room = None;
        assert!(races(&state, &Here::default()));
    }

    /// What the game reports about itself: on `screen`, in the room's session or not, and under its boot cover.
    fn game(screen: &str, in_session: bool, cover: bool) -> GameStatus {
        serde_json::from_value(serde_json::json!({
            "screen": screen, "in_session": in_session, "role": "none",
            "cover": cover.then(|| serde_json::json!({"step": "boot", "percent": 40})),
        }))
        .unwrap()
    }

    /// A career room's state with its lobby step on, and its game as `game` reports it.
    fn at_lobby(host: bool, career_id: Option<&str>, game: Option<GameStatus>) -> SessionState {
        let mut state = in_career_room(Phase::WaitingForGame("wait".into()), host, career_id);
        state.steps = vec![step("game", "done"), step("lobby", "active")];
        state.game = game;
        state
    }

    #[test]
    fn a_room_offers_to_show_the_game_only_while_its_cover_hides_it() {
        use super::super::model::shows_game_button;
        let mut state = at_lobby(true, None, None);
        assert!(!shows_game_button(&state), "no game yet");
        state.game = Some(game("other", false, true));
        assert!(shows_game_button(&state), "the game starts under its cover");
        let cover = state.game.as_mut().and_then(|g| g.cover.as_mut()).unwrap();
        cover.step = swofty_core::online::multiplayer::types::LIFTED_STEP.into();
        assert!(!shows_game_button(&state), "the player already sees the game");
        for step in swofty_core::online::multiplayer::types::SAVE_STEPS {
            state.game.as_mut().and_then(|g| g.cover.as_mut()).unwrap().step = step.into();
            assert!(
                !shows_game_button(&state),
                "{step}: the player sees the game and its notice"
            );
        }
        state.game = Some(game("main_menu", false, false));
        assert!(!shows_game_button(&state), "the start is over");
    }

    #[test]
    fn a_career_rooms_wait_gets_the_lines_that_go_with_it() {
        let menu = || Some(game("main_menu", false, false));
        let lines = |state: &SessionState, wait: &str, back: bool| {
            career_wait_lines("lobby", Some(wait), state, back)
        };
        let lobby = "Wait in the career's lobby until your partner joins.";
        let by_hand = career_by_hand();
        let skip = "At \"Add Friend to Game\" choose Skip, then confirm to the end. Your partner joins by themselves once you're in the lobby.";
        let host_skips = "They need to choose Skip at \"Add Friend to Game\" and confirm to the end.";
        let create = "Open Two Player Career in F1 25 and create the career";
        let host_new = at_lobby(true, None, menu());
        let wizard = "F1 25 opens the new career wizard by itself: create the career there.";
        assert_eq!(lines(&host_new, create, false), [wizard, skip, by_hand]);
        assert_eq!(
            lines(
                &host_new,
                "Use the wizard F1 25 opened to create the career",
                false
            ),
            [wizard, skip, by_hand],
            "told by where the game is, so a session module that words its wait anew gets the same lines"
        );
        assert_eq!(
            lines(
                &at_lobby(true, None, Some(game("other", false, false))),
                create,
                false
            ),
            [wizard, skip, by_hand],
            "also once the game opened the mode"
        );
        let host_saved = at_lobby(true, Some("4411"), menu());
        let continues = "Open Two Player Career in F1 25 and continue the career";
        assert_eq!(
            lines(&host_saved, continues, false),
            [
                "F1 25 opens Two Player Career by itself, with this career selected: press its card.",
                lobby,
                by_hand
            ]
        );
        let partner = at_lobby(false, Some("4411"), menu());
        let join = "Open Two Player Career in F1 25 and join Ana's career";
        assert_eq!(
            lines(&partner, join, false),
            [
                "F1 25 opens Two Player Career by itself: press the career's card, then make your driver if F1 25 asks.",
                by_hand
            ]
        );

        let under = "Two Player Career is under Career: press the career's card there.";
        assert_eq!(
            lines(
                &at_lobby(true, Some("4411"), Some(game("other", false, false))),
                continues,
                true
            ),
            [under, lobby],
            "a game that was in the career opens nothing again, and its main menu would leave the room"
        );
        assert_eq!(lines(&partner, join, true), [under]);
        assert_eq!(
            lines(&host_new, create, true),
            [
                "Two Player Career is under Career: create the career there.",
                skip
            ]
        );

        for wait in [
            "Waiting for Ana to open the lobby",
            "waiting for Ana to create the career.",
        ] {
            let partner_new = at_lobby(false, None, menu());
            assert_eq!(
                lines(&partner_new, wait, false),
                [host_skips, "F1 25 opens Two Player Career by itself after that."],
                "{wait}"
            );
            assert_eq!(
                lines(&partner, wait, false),
                ["F1 25 opens Two Player Career by itself after that."],
                "{wait}: a saved career has no wizard"
            );
            assert_eq!(
                lines(&partner_new, wait, true),
                [host_skips, "You join the career in F1 25 after that."],
                "{wait}"
            );
        }

        assert!(lines(&host_new, "Setting F1 25 up for the career room", false).is_empty());
        assert!(
            career_wait_lines("lobby", None, &host_new, false).is_empty(),
            "no wait of its own"
        );
        for (game, why) in [
            (None, "the game isn't up"),
            (
                Some(game("main_menu", false, true)),
                "under the game's boot cover",
            ),
            (Some(game("other", true, false)), "in the room's session"),
        ] {
            assert!(
                lines(&at_lobby(true, None, game), create, false).is_empty(),
                "{why}"
            );
        }
        let mut entered = host_new.clone();
        entered.steps[1] = step("lobby", "done");
        assert!(
            lines(&entered, create, false).is_empty(),
            "a lobby step that is done"
        );
        assert!(
            career_wait_lines(
                "build",
                Some("Waiting for Ana to open the lobby"),
                &partner,
                false
            )
            .is_empty(),
            "the list of what to do in F1 25 still shows under a wait before the game starts"
        );

        let wait = Some("Waiting for Ana to open the lobby");
        assert_eq!(
            career_doing("lobby", StepState::Active, wait).as_deref(),
            wait,
            "the session's wait is the step's live status"
        );
        assert_eq!(career_doing("build", StepState::Active, wait).as_deref(), wait);
        assert_eq!(
            career_doing("build", StepState::Active, Some("Building")),
            None,
            "any other build line reads as in a race room"
        );
        assert_eq!(career_doing("build", StepState::Done, wait), None);
        assert_eq!(
            career_doing("lobby", StepState::Active, None).as_deref(),
            Some("Getting F1 25 ready for the career")
        );
        assert_eq!(
            career_doing("lobby", StepState::Done, wait).as_deref(),
            Some("In Two Player Career")
        );
        assert_eq!(career_doing("game", StepState::Active, wait), None);
    }

    #[test]
    fn a_player_whose_game_is_in_a_career_rooms_session_is_in_the_career() {
        assert_eq!(
            career_member_word(&member(true, Some(MemberStage::InLobby)), true),
            Some("In the career")
        );
        assert_eq!(
            career_member_word(&member(true, Some(MemberStage::InLobby)), false),
            Some("In Two Player Career"),
            "the room has no career yet: the host is still creating it"
        );
        assert_eq!(
            career_member_word(&member(true, Some(MemberStage::Loading)), true),
            Some("In F1 25"),
            "a game on its menus isn't loading"
        );
        assert_eq!(
            career_member_word(&member(true, Some(MemberStage::Starting)), true),
            Some("Not in F1 25 yet"),
            "a partner's game starts only once the host is in the career"
        );
        assert_eq!(career_member_word(&member(true, None), true), None);
        assert_eq!(
            career_member_word(&member(false, Some(MemberStage::InLobby)), true),
            None,
            "a player who dropped out"
        );
    }

    #[test]
    fn a_career_room_says_how_long_it_waits_for_a_lost_player() {
        let mut m = member(false, Some(MemberStage::InLobby));
        assert_eq!(career_lost_word(&m, 100), None, "an older module or server");
        m.lost_until = Some(400);
        assert_eq!(
            career_lost_word(&m, 105).as_deref(),
            Some("Lost the connection. Waiting for them, 4:55")
        );
        assert_eq!(career_lost_word(&m, 400), None, "the wait is over");
        let mut state = in_career_room(Phase::InLobby, false, Some("4411"));
        state.members = vec![m.clone()];
        assert!(career_waits(&state, 105) && career_waits(&state, 401));
        assert!(!career_waits(&state, 402));
        state.phase = Phase::Ended("The host is gone".into());
        assert!(!career_waits(&state, 105), "nothing waits in a room that is over");
        m.connected = true;
        assert_eq!(career_lost_word(&m, 105), None, "they are back");
    }

    #[test]
    fn the_host_of_a_career_room_that_is_over_opens_another_for_the_same_career() {
        let over = || Phase::Ended("The room closed".into());
        let mut saved = career("4411", &[("u1", "Ana"), ("u2", "Ben")]);
        saved.room = Some("F1-7KQ2MX".into());
        let mut c = listed(vec![saved.clone()]);
        let state = in_career_room(over(), true, Some("4411"));
        assert_eq!(c.again(&state), None, "still open as far as the list knows");
        c.polling = true;
        c.saw(&state);
        assert_eq!(c.again(&state), Some(Again::Continue("4411".into())));
        assert!(c.outrun, "the read that is out may still list the room");
        assert_eq!(
            c.again(&in_career_room(Phase::InLobby, true, Some("4411"))),
            None,
            "the room is open"
        );
        assert_eq!(
            c.again(&in_career_room(over(), false, Some("4411"))),
            None,
            "a partner joins the host's room"
        );
        assert_eq!(c.again(&session(over(), true)), None, "a race room");

        saved.room = Some("F1-OTHER1".into());
        let mut c = listed(vec![saved]);
        c.saw(&state);
        assert_eq!(c.again(&state), None, "another room has the career open");
    }

    #[test]
    fn a_career_that_was_never_created_starts_again_with_the_same_settings() {
        let state = in_career_room(Phase::Ended("The room closed".into()), true, None);
        let mut c = listed(Vec::new());
        assert_eq!(c.again(&state), None, "a host who came back with the code");
        let settings = c.settings("Ana's career".into(), &Pick::New).unwrap();
        c.asks(Some(&settings));
        c.saw(&state);
        assert_eq!(c.again(&state), Some(Again::Start(settings)));
        c.left();
        assert_eq!(c.again(&state), None);
    }

    #[test]
    fn a_career_room_is_never_in_the_room_list_and_is_joined_by_its_code() {
        let race = room(1, 2, None);
        let career = RoomSummary {
            code: "F1-QW8RTZ".into(),
            mode: RoomMode::Career,
            ..race.clone()
        };
        assert_eq!(
            listed_rooms(vec![career, race.clone()]),
            vec![race],
            "one a room server lists all the same is left out"
        );
        let hint = career_code_hint();
        assert!(
            hint.contains("opens Two Player Career by itself") && hint.contains("Press the career's card"),
            "the Co-op page's join popup says what the game does and what is left to the player: {hint}"
        );
    }
}

mod career_sets {
    use std::collections::BTreeMap;
    use std::time::Instant;

    use serde_json::{Value, json};
    use swofty_core::addons::files::SinceInstall;
    use swofty_core::manifest::AddonManifest;
    use swofty_core::online::multiplayer::matching::{Have, Own};
    use swofty_core::online::multiplayer::types::{
        COOP_EDITOR_ADDON, Career, CareerKind, CareerProfile, CareerTerms, F1_2026_ADDON, HostPrint,
        LaunchAsk, MY_TEAM_EXISTING_ADDON, PROGRESSIVE_ADDON, Phase, SetCandidate, SetEntry, SetUpdate,
        SetVerdict, StepState, companion_addon, season_addon,
    };

    use super::super::career::{Careers, Pick, career_meta};
    use super::super::career_set::{
        Checked, Lost, NewCareer, Offered, Owns, Rnd, Seasons, career_kind_line, conflicting_track,
        dropped_names, keep_options, kind_blocked, left_out_reason, lost_addons, other_settings,
        refused_track, unfixed_track, values_for,
    };
    use super::super::fix::{FixFailure, FixView, Target, patch, seed_sources, target};
    use super::super::preview::{DIALOGS, career_dialog, fixture, room};
    use super::super::state::RoomDialog;
    use super::{failed_step, session, step, stepped};

    fn candidate(id: &str, version: &str, registry: Option<&str>) -> SetCandidate {
        SetCandidate {
            id: id.into(),
            name: format!("{id} name"),
            version: version.into(),
            registry: registry.map(str::to_owned),
            builtin: false,
            cosmetic: false,
            order: None,
            options: None,
        }
    }

    fn offered(owns: Owns) -> Offered {
        let extra = candidate("x.drive", "0.1.0", Some(&"c".repeat(64)));
        let mut needed: BTreeMap<String, SetCandidate> = [
            F1_2026_ADDON,
            PROGRESSIVE_ADDON,
            MY_TEAM_EXISTING_ADDON,
            COOP_EDITOR_ADDON,
        ]
        .into_iter()
        .map(|id| (id.to_owned(), candidate(id, "0.12.0", Some(&"b".repeat(64)))))
        .collect();
        for year in [2014, 2015] {
            for id in [season_addon(year), companion_addon(year)] {
                needed.insert(id.clone(), candidate(&id, "1.0.0", Some(&"a".repeat(64))));
            }
        }
        needed.insert(
            season_addon(2008),
            candidate(&season_addon(2008), "1.0.0", Some(&"a".repeat(64))),
        );
        needed.insert(extra.id.clone(), extra.clone());
        Offered {
            owns,
            seasons: Seasons::of(Some(&semver::Version::new(0, 12, 0)), Vec::new()),
            needed,
            extras: vec![extra],
            manifests: Vec::new(),
            values: BTreeMap::new(),
        }
    }

    #[test]
    fn f1_2026_is_offered_only_to_a_game_that_says_it_owns_the_content() {
        let yes = offered(Owns::Yes);
        assert_eq!(kind_blocked(CareerKind::F12026, &yes), None);
        assert!(
            kind_blocked(CareerKind::F12026, &offered(Owns::Unknown))
                .unwrap()
                .contains("Start F1 25 once"),
            "unknown until the game has run"
        );
        assert_eq!(
            kind_blocked(CareerKind::F12026, &offered(Owns::No)).as_deref(),
            Some("You don't own the F1 2026 content.")
        );
        assert_eq!(kind_blocked(CareerKind::Standard, &offered(Owns::No)), None);
        let mut without = yes.clone();
        without.needed.retain(|id, _| id == COOP_EDITOR_ADDON);
        assert!(
            kind_blocked(CareerKind::Progressive, &without).is_some(),
            "no addon to play it with"
        );
        assert_eq!(kind_blocked(CareerKind::Standard, &without), None);
        let mut no_editor = yes.clone();
        no_editor.needed.remove(COOP_EDITOR_ADDON);
        assert!(
            kind_blocked(CareerKind::Standard, &no_editor).is_some(),
            "every Co-op career carries the Co-op Career Editor"
        );
        let mut lacking = yes.clone();
        lacking.needed.remove(MY_TEAM_EXISTING_ADDON);
        assert!(
            kind_blocked(CareerKind::Progressive, &lacking).is_some(),
            "Progressive can't be played without the addon it requires"
        );
        assert_eq!(kind_blocked(CareerKind::F12026, &lacking), None);

        let root = std::env::temp_dir().join(format!("swofty-owns-{}", std::process::id()));
        let (data, dir) = (root.join("data"), root.join("game"));
        std::fs::create_dir_all(dir.join("swofty")).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let game_file = dir.join("swofty/entitlements.json");
        let data_file = data.join("entitlements.json");
        let say = |file: &std::path::Path, text: &str, secs_ago: u64| {
            std::fs::write(file, text).unwrap();
            let at = std::time::SystemTime::now() - std::time::Duration::from_secs(secs_ago);
            std::fs::File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(at))
                .unwrap();
        };
        assert_eq!(Owns::read(&data, &dir), Owns::Unknown);
        say(&game_file, r#"{"f1_2026": false}"#, 10);
        assert_eq!(Owns::read(&data, &dir), Owns::No);
        say(&game_file, r#"{"f1_2026": true}"#, 10);
        assert_eq!(Owns::read(&data, &dir), Owns::Yes);
        std::fs::remove_file(&game_file).unwrap();
        say(&data_file, r#"{"f1_2026": true}"#, 10);
        assert_eq!(
            Owns::read(&data, &dir),
            Owns::Yes,
            "a game folder the game can't write has only the data copy"
        );
        say(&game_file, r#"{"f1_2026": false}"#, 100);
        assert_eq!(
            Owns::read(&data, &dir),
            Owns::Yes,
            "a stale game folder file never hides a newer data one"
        );
        say(&game_file, r#"{"f1_2026": false}"#, 1);
        assert_eq!(Owns::read(&data, &dir), Owns::No, "a newer game folder file wins");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_careers_set_is_its_kind_seasons_and_picked_extras_and_never_the_profile() {
        let o = offered(Owns::Yes);
        let ids = |form: &NewCareer| -> Vec<String> {
            form.candidates().unwrap().into_iter().map(|c| c.id).collect()
        };
        let mut form = NewCareer {
            kind: CareerKind::Standard,
            offered: Some(Ok(o.clone())),
            ..NewCareer::default()
        };
        assert_eq!(ids(&form), [COOP_EDITOR_ADDON]);
        form.kind = CareerKind::F12026;
        assert_eq!(ids(&form), [F1_2026_ADDON, COOP_EDITOR_ADDON]);
        form.kind = CareerKind::Progressive;
        form.year = Some(2014);
        assert_eq!(
            ids(&form),
            [
                season_addon(2014),
                companion_addon(2014),
                season_addon(2015),
                companion_addon(2015),
                PROGRESSIVE_ADDON.to_owned(),
                MY_TEAM_EXISTING_ADDON.to_owned(),
                COOP_EDITOR_ADDON.to_owned(),
            ],
            "the starting season and the next, each with its Real Liveries"
        );
        form.extras.insert("x.drive".into());
        assert_eq!(
            ids(&form).last().map(String::as_str),
            Some("x.drive"),
            "an extra picked"
        );
        let sent = form.candidates().unwrap();
        assert!(
            sent.iter().all(|c| c.options.is_none()),
            "no option values from a profile: the career's setup gives Progressive's"
        );
        assert_eq!(
            sent.iter().map(|c| c.order).collect::<Vec<_>>(),
            (0..sent.len()).map(Some).collect::<Vec<_>>(),
            "the set's load order"
        );

        form.year = Some(2008);
        assert_eq!(
            form.season_blocked().as_deref(),
            Some("Progressive 2008 needs SWOFTY 2009, which isn't in Discover."),
            "a whole career needs the next season too"
        );
        assert_eq!(form.candidates(), None);
        form.single = true;
        assert_eq!(form.season_blocked(), None);
        assert_eq!(
            ids(&form)[..2],
            [season_addon(2008), PROGRESSIVE_ADDON.to_owned()],
            "a Real Liveries companion nobody offers is left out"
        );
        form.single = false;

        form.rnd = Rnd::RealLife;
        form.year = None;
        assert_eq!(
            form.setup(),
            Some(json!({"start_year": 2008, "single_season": false, "rnd_mode": "real_life"}))
        );
        form.rnd = Rnd::Hybrid;
        form.year = Some(2014);
        assert_eq!(
            form.setup(),
            Some(json!({"start_year": 2014, "single_season": false, "rnd_mode": "hybrid"}))
        );
        form.single = true;
        form.year = Some(2012);
        assert_eq!(
            form.setup(),
            Some(json!({"start_year": 2012, "single_season": true})),
            "a single season plays the game's own R&D"
        );
        assert_eq!(form.rnd(), None);
        form.year = Some(1999);
        assert_eq!(
            form.year(),
            Some(2008),
            "a season the addon doesn't offer isn't sent"
        );
        form.kind = CareerKind::Standard;
        assert_eq!(form.setup(), None);
        let mut old = o;
        old.seasons = Seasons::of(Some(&semver::Version::new(0, 11, 0)), vec![2010, 2009, 2010]);
        let form = NewCareer {
            kind: CareerKind::Progressive,
            single: true,
            offered: Some(Ok(old)),
            ..NewCareer::default()
        };
        assert!(!form.single(), "a single season needs 0.12.0");
        assert_eq!(form.rnd(), None, "and so does the R&D mode");
        assert_eq!(form.offer().unwrap().seasons.years, [2009, 2010]);
    }

    #[test]
    fn two_picked_addons_that_conflict_are_named_and_stop_the_career() {
        let (_, mut form, _) = career_dialog(true, Some("kinds-conflict".into()));
        assert_eq!(
            form.conflict().as_deref(),
            Some("Pit Wall conflicts with Coop Instant Drive In. A career can't use both.")
        );
        assert_eq!(form.candidates(), None, "Next waits until one is left out");
        form.extras.remove("swofty.coop-instant-drive");
        assert_eq!(form.conflict(), None);
        assert!(form.candidates().is_some());
        form.extras = ["swofty.coop-instant-drive".to_owned()].into();
        assert_eq!(form.conflict(), None, "Pit Wall isn't in the career");
        assert!(form.candidates().is_some());
    }

    fn with_minutes(id: &str, version: &str) -> AddonManifest {
        let doc = json!({
            "schema_version": 1, "id": id, "name": "Short Qualifying", "version": version, "author": "a",
            "options": [{ "id": "minutes", "type": "slider", "label": "Minutes", "min": 5, "max": 30, "step": 1,
                "default": 15, "binds": "db" }],
        });
        AddonManifest::parse(&doc.to_string()).unwrap()
    }

    fn minutes(id: &str, value: i32) -> BTreeMap<String, BTreeMap<String, Value>> {
        BTreeMap::from([(
            id.to_owned(),
            BTreeMap::from([("minutes".to_owned(), json!(value))]),
        )])
    }

    fn logged(form: &NewCareer) -> usize {
        let mut lines = 0;
        form.settings_log(|_| lines += 1);
        lines
    }

    #[test]
    fn a_new_career_takes_the_hosts_settings_of_the_addons_it_uses() {
        let mut offer = offered(Owns::Yes);
        offer.manifests.push(with_minutes("x.drive", "0.1.0"));
        offer.values = minutes("x.drive", 10);
        let mut form = NewCareer {
            offered: Some(Ok(offer)),
            ..NewCareer::default()
        };
        assert!(
            form.candidates().unwrap().iter().all(|c| c.options.is_none()),
            "the addon isn't picked"
        );
        assert_eq!(logged(&form), 0);
        form.extras.insert("x.drive".into());
        let sent = form.candidates().unwrap();
        for c in &sent {
            let expected = (c.id == "x.drive").then(|| minutes("x.drive", 10)["x.drive"].clone());
            assert_eq!(c.options, expected, "{}", c.id);
        }
        assert_eq!(logged(&form), 1);

        let entry = |c: &SetCandidate| SetEntry {
            id: c.id.clone(),
            ..SetEntry::default()
        };
        let mut checked = Checked {
            kind: form.kind,
            candidates: sent.clone(),
            verdict: SetVerdict {
                uses: sent.iter().map(entry).collect(),
                ..SetVerdict::default()
            },
        };
        assert_eq!(form.settings(&checked), ["Short Qualifying \u{b7} Minutes: 10"]);
        checked.verdict.uses.retain(|e| e.id != "x.drive");
        assert!(
            form.settings(&checked).is_empty(),
            "the room server left the addon out"
        );

        for value in [15, 99] {
            let Some(Ok(offer)) = &mut form.offered else {
                unreachable!()
            };
            offer.values = minutes("x.drive", value);
            let sent = form.candidates().expect("a value never stops a career");
            assert!(sent.iter().all(|c| c.options.is_none()), "{value}");
            assert!(
                !serde_json::to_string(&sent).unwrap().contains("options"),
                "sent as a launcher before this one sends it"
            );
        }
        assert_eq!(logged(&form), 1, "the refused value is logged");
    }

    #[test]
    fn only_the_copy_the_career_takes_gives_its_settings() {
        let offer = offered(Owns::Yes);
        let manifests = [with_minutes("x.drive", "0.1.0")];
        let taken = |id: &str, manifests: &[AddonManifest], state: SinceInstall| {
            values_for(minutes(id, 10), &offer.needed, manifests, |_| state)
        };
        assert_eq!(
            taken("x.drive", &manifests, SinceInstall::Unchanged),
            minutes("x.drive", 10)
        );
        assert_eq!(
            taken("x.drive", &manifests, SinceInstall::NoList),
            minutes("x.drive", 10)
        );
        assert!(taken("x.drive", &manifests, SinceInstall::Changed).is_empty());
        assert!(
            taken("x.drive", &[], SinceInstall::Unchanged).is_empty(),
            "another version, or not installed"
        );
        assert!(taken("x.other", &manifests, SinceInstall::Unchanged).is_empty());
    }

    #[test]
    fn an_update_keeps_the_settings_a_career_was_started_with() {
        let (old, new) = ("a".repeat(64), "b".repeat(64));
        let had = |options: Option<BTreeMap<String, Value>>| {
            let mut c = candidate("x.drive", "0.1.0", Some(&old));
            c.options = options;
            [c]
        };
        let own = |version: &str, from: &str| Own {
            have: BTreeMap::from([(
                "x.drive".to_owned(),
                Have {
                    version: semver::Version::parse(version).unwrap(),
                    from: Some(from.to_owned()),
                },
            )]),
            ..Own::default()
        };
        let update = |to: (&str, &str), had: &[SetCandidate], here: Option<(&str, &str)>| {
            let mut set = [candidate("x.drive", to.0, Some(to.1))];
            let (installed, own) = match here {
                Some((v, from)) => (
                    BTreeMap::from([("x.drive".to_owned(), with_minutes("x.drive", v))]),
                    own(v, from),
                ),
                None => (BTreeMap::new(), Own::default()),
            };
            let lost = keep_options(&mut set, had, (CareerKind::Standard, None), &installed, &own);
            let [c] = set;
            (c.options, lost)
        };
        let at = |n: i32| minutes("x.drive", n).remove("x.drive");
        let (same, newer) = (("0.1.0", old.as_str()), ("0.2.0", new.as_str()));
        let named = || vec!["x.drive name".to_owned()];
        let none = Lost::default();

        for career in [None, Some(BTreeMap::new())] {
            assert_eq!(
                update(newer, &had(career), Some(newer)),
                (None, none.clone()),
                "a career that records no values"
            );
        }
        assert_eq!(
            update(same, &had(at(10)), None),
            (at(10), none.clone()),
            "the same copy"
        );
        assert_eq!(
            update(newer, &had(at(10)), Some(newer)),
            (at(10), none.clone()),
            "the version it moves to is installed"
        );
        assert_eq!(
            update(newer, &had(at(15)), Some(newer)),
            (None, none.clone()),
            "at the defaults, sent as before"
        );
        assert_eq!(
            update(newer, &had(at(10)), Some(same)),
            (
                None,
                Lost {
                    reset: named(),
                    ..Lost::default()
                }
            ),
            "the player is told"
        );
        assert_eq!(update(newer, &had(at(15)), Some(same)), (None, none.clone()));
        assert_eq!(
            update(newer, &had(at(10)), None),
            (
                None,
                Lost {
                    missing: named(),
                    ..Lost::default()
                }
            )
        );
        let refused = Lost {
            refused: named(),
            ..Lost::default()
        };
        assert_eq!(
            update(newer, &had(at(45)), Some(newer)),
            (None, refused.clone()),
            "the new version doesn't take the value"
        );
        let mut gone = at(10).unwrap();
        gone.insert("grid".into(), json!(3));
        assert_eq!(
            update(newer, &had(Some(gone)), Some(newer)),
            (at(10), refused),
            "the new version has one of the options only"
        );
        assert_eq!(
            update(newer, &had(at(45)), Some(same)),
            (
                None,
                Lost {
                    reset: named(),
                    ..Lost::default()
                }
            ),
            "another version is installed"
        );
    }

    #[test]
    fn a_career_keeps_its_settings_when_the_profile_has_others() {
        let mut career = candidate("x.drive", "0.1.0", None);
        career.options = minutes("x.drive", 10).remove("x.drive");
        let installed = BTreeMap::from([("x.drive".to_owned(), with_minutes("x.drive", "0.1.0"))]);
        let other = |had: &SetCandidate, own: &BTreeMap<String, BTreeMap<String, Value>>| {
            other_settings(
                std::slice::from_ref(had),
                own,
                (CareerKind::Standard, None),
                &installed,
            )
        };
        let named = vec!["x.drive".to_owned()];
        assert!(other(&career, &minutes("x.drive", 10)).is_empty());
        assert_eq!(other(&career, &minutes("x.drive", 20)), named);
        assert_eq!(
            other(&career, &BTreeMap::new()),
            named,
            "the profile is at the defaults"
        );
        career.options = None;
        assert!(
            other(&career, &minutes("x.drive", 20)).is_empty(),
            "a career that records no values"
        );
    }

    #[test]
    fn create_waits_for_a_verdict_that_keeps_the_kinds_own_addon() {
        for (name, blocked) in [("verdict", false), ("verdict-blocked", true)] {
            let (dialog, form, _) = career_dialog(true, Some(name.into()));
            assert_eq!(dialog, Some(RoomDialog::NewCareer));
            assert_eq!(form.create_blocked().is_some(), blocked, "{name}");
        }
        assert_eq!(
            NewCareer::default().create_blocked(),
            Some(String::new()),
            "no verdict yet"
        );
        for name in DIALOGS {
            assert!(career_dialog(true, Some((*name).into())).0.is_some(), "{name}");
            assert!(
                career_dialog(false, Some((*name).into())).0.is_none(),
                "{name}: debug only"
            );
        }
        assert!(career_dialog(true, Some("nope".into())).0.is_none());
    }

    #[test]
    fn create_names_an_addon_the_room_server_left_out_of_the_career() {
        let (_, form, _) = career_dialog(true, Some("verdict-blocked".into()));
        assert_eq!(
            form.create_blocked().as_deref(),
            Some("Co-op F1 2026 can't go in a Co-op career (Not marked for Co-op).")
        );
        let left = |why: &str, needs: &[&str], names: &[&str]| SetEntry {
            id: "x.a".into(),
            name: "A".into(),
            why: Some(why.into()),
            needs: needs.iter().map(|n| (*n).to_owned()).collect(),
            needs_names: names.iter().map(|n| (*n).to_owned()).collect(),
            ..SetEntry::default()
        };
        let v = SetVerdict::default();
        assert_eq!(
            left_out_reason(&left("not_listed", &[], &[]), &v),
            "Not on Discover"
        );
        assert_eq!(
            left_out_reason(&left("needs", &["x.crew"], &["Pit Crew"]), &v),
            "Needs Pit Crew"
        );
        assert_eq!(
            left_out_reason(&left("needs", &["x.crew"], &[]), &v),
            "Needs x.crew",
            "an older server names none"
        );
        assert_eq!(left_out_reason(&left("too_new", &[], &[]), &v), "Too new");
    }

    #[test]
    fn an_update_names_what_it_drops() {
        let (dialog, _, change) = career_dialog(true, Some("update".into()));
        assert_eq!(dialog, Some(RoomDialog::CareerAddons));
        let update: &SetUpdate = &change.answer().unwrap().update;
        assert_eq!(dropped_names(&update.dropped_with_data, update), ["Seats"]);
        assert_eq!(dropped_names(&["x.gone".into()], update), ["x.gone"]);
    }

    #[test]
    fn a_picked_track_joins_a_career_only_when_nothing_else_leaves_it() {
        let (_, _, change) = career_dialog(true, Some("update".into()));
        let offer = change.answer().unwrap();
        let picked = &change.added;
        assert_eq!(offer.with(&Default::default()), offer.candidates);
        let with = offer.with(picked);
        assert_eq!(with.len(), offer.candidates.len() + 1);
        assert!(with.iter().any(|c| c.id == "x.sepang"));
        assert!(with.iter().all(|c| c.id != "x.okayama"));
        assert!(with.iter().enumerate().all(|(i, c)| c.order == Some(i)));

        let mut check = offer.update.clone();
        assert_eq!(lost_addons(offer, &check), None, "shown as dropped before");
        check.dropped.push("x.gone".into());
        assert_eq!(
            lost_addons(offer, &check).as_deref(),
            Some("This would take x.gone out of the career. Open this again to see what the career has now.")
        );
        let sepang = SetEntry {
            id: "x.sepang".into(),
            name: "Sepang".into(),
            ..SetEntry::default()
        };
        check.verdict.uses.push(sepang.clone());
        assert_eq!(refused_track(picked, &check), None);
        assert_eq!(unfixed_track(picked, &check), None);
        assert_eq!(conflicting_track(picked, &check), None);
        let answer = |doc| serde_json::from_value::<SetUpdate>(doc).unwrap();
        for doc in [json!({}), json!({"later_ids": false})] {
            assert!(unfixed_track(picked, &answer(doc.clone())).is_some());
            assert_eq!(unfixed_track(&Default::default(), &answer(doc)), None);
        }
        let clash = answer(json!({"later_ids": true, "conflicts": [{"addon": "Sepang", "other": "Seats"}]}));
        assert_eq!(
            conflicting_track(picked, &clash).as_deref(),
            Some("Sepang conflicts with Seats. A career can't use both.")
        );
        check.verdict.uses.pop();
        check.verdict.cosmetic.push(sepang.clone());
        assert_eq!(
            refused_track(picked, &check).as_deref(),
            Some("Sepang can't join this career: each player keeps it for themselves.")
        );
        check.verdict.left_out.push(SetEntry {
            why: Some("needs".into()),
            needs_names: vec!["Pit Crew".into()],
            ..sepang
        });
        assert_eq!(
            refused_track(picked, &check).as_deref(),
            Some("Sepang can't join this career (Needs Pit Crew).")
        );
    }

    fn listed(json: serde_json::Value) -> Career {
        let mut doc = json!({
            "career_id": "4411", "created_at": 1_000, "updated_at": 5_000, "version": 12,
            "owner": "u1", "owned": true, "members": [], "room": null,
        });
        doc.as_object_mut()
            .unwrap()
            .extend(json.as_object().unwrap().clone());
        serde_json::from_value(doc).unwrap()
    }

    #[test]
    fn a_careers_row_names_its_kind_season_and_addons() {
        let now = 5_000 + 2 * 3600;
        let progressive = listed(json!({
            "kind": "progressive", "setup": {"start_year": 2012, "single_season": true},
            "addons": {"rev": 1, "digest": null, "count": 4, "left_out": 1},
        }));
        assert_eq!(
            career_meta(&progressive, now),
            "Progressive, 2012 season \u{00b7} 4 addons \u{00b7} Save 12 \u{00b7} Played 2 hours ago"
        );
        let whole =
            listed(json!({"kind": "progressive", "setup": {"start_year": 2010, "single_season": false}}));
        assert_eq!(career_kind_line(&whole).as_deref(), Some("Progressive from 2010"));
        let hybrid = listed(json!({"kind": "progressive",
                                   "setup": {"start_year": 2010, "single_season": false, "rnd_mode": "hybrid"}}));
        assert_eq!(
            career_kind_line(&hybrid).as_deref(),
            Some("Progressive from 2010, hybrid R&D")
        );
        let f1_2026 = listed(json!({"kind": "f1_2026", "addons": {"rev": 2, "count": 1}}));
        assert_eq!(
            career_meta(&f1_2026, now),
            "F1 2026 \u{00b7} 1 addon \u{00b7} Save 12 \u{00b7} Played 2 hours ago"
        );
        let old = listed(json!({"type": "standard_2025"}));
        assert_eq!(
            career_meta(&old, now),
            "Standard 2025 \u{00b7} Save 12 \u{00b7} Played 2 hours ago"
        );
        assert_eq!(
            career_kind_line(&listed(json!({}))),
            None,
            "an older server names none"
        );
    }

    #[test]
    fn a_new_career_room_carries_its_kind_setup_and_set() {
        let mut careers = Careers::default();
        let form = NewCareer {
            kind: CareerKind::F12026,
            offered: Some(Ok(offered(Owns::Yes))),
            ..NewCareer::default()
        };
        let cands = form.candidates().unwrap();
        assert_eq!(
            careers.new_settings("Co-op".into(), CareerKind::F12026, None, cands.clone()),
            None,
            "not before the session module is known to open career rooms"
        );
        careers.took(Ok(Vec::new()), Instant::now());
        let settings = careers
            .new_settings("Co-op".into(), CareerKind::F12026, None, cands)
            .unwrap();
        assert_eq!(settings.kind.as_deref(), Some("f1_2026"));
        assert_eq!(settings.candidates.as_ref().map(Vec::len), Some(2));
        careers.asks(Some(&settings));
        assert_eq!(careers.pick, Pick::New);
    }

    fn set(rev: u64) -> CareerProfile {
        CareerProfile {
            rev,
            addons: Vec::new(),
            options: BTreeMap::new(),
        }
    }

    #[test]
    fn a_careers_calendar_is_read_again_after_a_short_break() {
        use super::super::fix::read_calendar;
        use swofty_core::profile::CareerCalendar;
        let mugello = || CareerCalendar {
            racing: vec!["rw_mugello_26".to_owned()],
            ..CareerCalendar::default()
        };
        let tries = std::cell::Cell::new(0);
        let failing = |times: i32, why: &'static str| {
            tries.set(0);
            let tries = &tries;
            move || {
                tries.set(tries.get() + 1);
                match tries.get() > times {
                    true => Ok(mugello()),
                    false => Err(why.to_owned()),
                }
            }
        };
        assert_eq!(read_calendar(failing(2, "offline"), |_| {}), Ok(mugello()));
        assert_eq!(
            read_calendar(failing(9, "offline"), |_| {}),
            Err("offline".to_owned())
        );
        assert_eq!(tries.get(), 3);
        let not_in = "you are in no career with that id";
        assert_eq!(
            read_calendar(failing(9, not_in), |_| {}),
            Ok(CareerCalendar::default())
        );
        assert_eq!(tries.get(), 1);
    }

    #[test]
    fn an_update_keeps_a_careers_old_extras_in_their_order() {
        let set: Vec<SetCandidate> = ["x.zandvoort", "x.mugello", "x.anderstorp"]
            .map(|id| SetCandidate {
                id: id.into(),
                name: id.into(),
                version: "1.0.0".into(),
                registry: None,
                builtin: false,
                cosmetic: false,
                order: None,
                options: None,
            })
            .into();
        let ids = |ids: &[&str]| -> Vec<String> { ids.iter().map(|id| (*id).to_owned()).collect() };
        let dropped = ids(&["x.anderstorp", "x.mugello", "x.unknown", "x.zandvoort"]);
        assert_eq!(
            super::super::career_set::in_set_order(dropped, &set),
            ids(&["x.zandvoort", "x.mugello", "x.anderstorp", "x.unknown"])
        );
    }

    #[test]
    fn a_career_with_a_set_builds_both_games_from_it_and_one_without_plays_as_before() {
        let print = HostPrint {
            digest: "sha256:h1".into(),
            ..HostPrint::default()
        };
        let joiner = session(Phase::InLobby, false);
        assert_eq!(
            target(Some(&joiner), Some(&print)),
            Some(Target::Host(print.clone()))
        );
        let host = session(Phase::InLobby, true);
        assert_eq!(
            target(Some(&host), Some(&print)),
            None,
            "the host plays its own profile"
        );

        let mut terms = host.clone();
        terms.career = serde_json::from_value(json!({
            "kind": "progressive", "profile": {"rev": 1, "addons": [], "options": {}},
            "addons": {"rev": 1, "set": [], "left_out": [{"id": "x.seats", "name": "Seats", "version": "1.0.0",
                                                         "why": "not_marked"}], "unavailable": []},
        }))
        .unwrap();
        let built = target(Some(&terms), None).unwrap();
        assert_eq!(
            built,
            Target::Career {
                set: set(1),
                left_out: vec!["x.seats".into()],
                host: true
            }
        );
        assert_eq!(built.key(), "career:1");
        let mut asked = terms.clone();
        asked.launch = Some(LaunchAsk {
            seq: 3,
            row_ids: None,
            id_addons: 0,
            setting_addons: 0,
            restart: false,
            why: String::new(),
            direct_start: String::new(),
            profile: Some(set(2)),
            local: None,
        });
        assert_eq!(
            target(Some(&asked), Some(&print)).unwrap().key(),
            "career:2",
            "the ask's set first"
        );
        let mut partner = asked.clone();
        partner.host = false;
        assert!(
            matches!(
                target(Some(&partner), Some(&print)),
                Some(Target::Career { host: false, .. })
            ),
            "in place of the host's addons"
        );
        assert_eq!(seed_sources(true, "sw08"), ["sw08", "-room"]);
        assert_eq!(seed_sources(false, "sw08"), ["-room", "sw08"]);

        let mut set_up = partner.clone();
        let career: &mut CareerTerms = set_up.career.as_mut().unwrap();
        career.setup = Some(json!({"start_year": 2014, "single_season": false, "rnd_mode": "hybrid"}));
        let Some(Target::Career { set: played, .. }) = target(Some(&set_up), Some(&print)) else {
            panic!("a career target");
        };
        assert_eq!(
            played.options.get(PROGRESSIVE_ADDON).map(|o| (
                o["start_season"].clone(),
                o["career_type"].clone(),
                o["rnd_mode"].clone()
            )),
            Some((json!("2014"), json!("progressive"), json!("hybrid"))),
            "both games play the career's own Progressive options"
        );
        set_up.career.as_mut().unwrap().kind = Some("standard_2025".into());
        assert!(
            matches!(target(Some(&set_up), None), Some(Target::Career { set, .. }) if set.options.is_empty()),
            "a kind without its own options"
        );
    }

    pub(super) fn career_joiner(
        build: &str,
        detail: &str,
    ) -> swofty_core::online::multiplayer::types::SessionState {
        let mut state = session(Phase::Connecting("x".into()), false);
        state.room = Some(
            serde_json::from_value(json!({
                "code": "F1-7KQ2MX", "name": "Co-op career", "public": false, "category": "f1-2026",
                "max_members": 2, "started": false, "host": "u1", "mode": "career", "career_id": null,
            }))
            .unwrap(),
        );
        let mut build = step("build", build);
        build.detail = Some(detail.into());
        state.steps = vec![step("room", "done"), step("addons", "done"), build];
        state
    }

    #[test]
    fn only_a_progressive_career_its_player_started_grows_its_seasons() {
        use super::super::career_set::grows;
        let career = |kind: &str, owned: bool, set: bool| -> Career {
            serde_json::from_value(json!({
                "career_id": "7", "kind": kind, "owned": owned,
                "addons": if set { json!({"rev": 2, "digest": "sha256:x", "count": 5, "left_out": 0}) } else { json!(null) },
            }))
            .unwrap()
        };
        assert!(grows(&career("progressive", true, true)));
        assert!(
            !grows(&career("progressive", false, true)),
            "only its starter records its set"
        );
        assert!(
            !grows(&career("progressive", true, false)),
            "a career from before sets"
        );
        assert!(!grows(&career("f1_2026", true, true)));
    }

    #[test]
    fn a_career_rooms_joiner_never_matches_the_hosts_addons_before_the_terms() {
        let print = HostPrint {
            digest: "sha256:h1".into(),
            ..HostPrint::default()
        };
        let reading = career_joiner("active", "reading the career's addons");
        assert_eq!(
            target(Some(&reading), Some(&print)),
            None,
            "waits for the career's set"
        );
        let pending = career_joiner("pending", "build detail");
        assert_eq!(target(Some(&pending), Some(&print)), None);
        let mut terms = reading.clone();
        terms.career = serde_json::from_value(json!({
            "kind": "progressive", "profile": {"rev": 2, "addons": [], "options": {}},
        }))
        .unwrap();
        assert_eq!(
            target(Some(&terms), Some(&print)).unwrap().key(),
            "career:2",
            "the career's set once it is read"
        );
        let legacy = career_joiner("active", "starting F1 25 for the room");
        assert_eq!(
            target(Some(&legacy), Some(&print)),
            Some(Target::Host(print.clone())),
            "a career without a set plays as a race room does once its terms say so"
        );
    }

    #[test]
    fn a_career_room_drops_the_comparison_with_the_hosts_addons() {
        use super::super::fix::hide_career_host_mismatch;
        use swofty_core::online::multiplayer::types::Problem;

        let mut state = career_joiner("active", "reading the career's addons");
        let addons = &mut state.steps[1];
        addons.warning = true;
        addons.problem = Some(
            serde_json::from_value(json!({
                "code": "addons_differ", "text": "Monza 1955 and 59 more don't match the host's.", "retry": false,
            }))
            .unwrap(),
        );
        state.problem = Some(Problem {
            text: "Monza 1955 and 59 more don't match the host's.".into(),
            retry: false,
            detail: None,
        });
        state.mismatches = vec![json!({"id": "mod.monza1955"})];
        let race = {
            let mut race = state.clone();
            race.room = None;
            race
        };
        hide_career_host_mismatch(&mut state);
        assert!(!state.steps[1].warns() && state.steps[1].problem.is_none());
        assert!(state.problem.is_none() && state.mismatches.is_empty());
        let mut kept = race.clone();
        hide_career_host_mismatch(&mut kept);
        assert_eq!(kept, race, "a race room still compares with the host");

        let mut card = career_joiner("active", "reading the career's addons");
        card.career = serde_json::from_value(json!({
            "kind": "progressive",
            "profile": {"rev": 1, "options": {}, "addons": [
                {"id": "swofty.core", "name": "Core", "version": "0.2.15", "builtin": true},
                {"id": "swofty.swofty-seasons-2008", "name": "SWOFTY 2008", "version": "1.0.1"},
                {"id": "swofty.coop-career-editor", "name": "Co-op Career Editor", "version": "0.1.0"},
            ]},
        }))
        .unwrap();
        assert_eq!(
            super::super::career::career_addons(&card),
            ["SWOFTY 2008 1.0.1", "Co-op Career Editor 0.1.0"],
            "the room page lists the career's addons, not the launcher's own"
        );
        let rows = super::super::model::StepCard::of(&card, false).unwrap().rows;
        assert_eq!(rows[1].title, "Get the career's addons");
    }

    #[test]
    fn an_addon_a_career_needs_that_nobody_lists_is_named_on_the_addons_step() {
        let mut state = stepped(
            Phase::Connecting("x".into()),
            false,
            vec![step("room", "done"), step("addons", "active")],
        );
        patch(
            &mut state,
            &FixView::Failed(FixFailure::Needs(vec!["Pit Wall 1.0.0".into()])),
        );
        let problem = state.steps[1].problem.as_ref().unwrap();
        assert_eq!(state.steps[1].state, StepState::Failed);
        assert_eq!(problem.text, "This career needs Pit Wall 1.0.0");
        assert_eq!(
            problem.code,
            super::super::fix::ADDONS_MISSING,
            "Check again and the Library"
        );
        patch(
            &mut state,
            &FixView::Failed(FixFailure::Needs(vec!["A 1.0.0".into(), "B 2.0.0".into()])),
        );
        assert_eq!(
            state.steps[1].problem.as_ref().unwrap().text,
            "This career needs these 2 addons"
        );
    }

    #[test]
    fn a_career_the_room_server_refused_for_an_addon_shows_its_sentence() {
        let mut careers = Careers::default();
        careers.took(Ok(Vec::new()), Instant::now());
        let settings = careers
            .new_settings("Co-op".into(), CareerKind::Standard, None, Vec::new())
            .unwrap();
        careers.asks(Some(&settings));
        let sentence = "Seats 1.0.0 isn't marked for Co-op any more, so this career can't be played with it.";
        let state = stepped(
            Phase::Failed("refused".into()),
            true,
            vec![
                step("room", "done"),
                failed_step(
                    "addons",
                    json!({"code": "coop_addon_not_allowed", "text": sentence, "retry": false}),
                ),
            ],
        );
        assert_eq!(careers.turned_away(&state).as_deref(), Some(sentence));
        for name in ["terms-needs", "terms-content-missing", "terms-addon-refused"] {
            let (state, _) = room(true, Some(std::ffi::OsStr::new(name))).unwrap();
            let addons = state.steps.iter().find(|s| s.id == "addons").unwrap();
            assert_eq!(addons.state, StepState::Failed, "{name}");
            assert!(state.career.is_some(), "{name}");
        }
        let (blocked, _) = room(true, Some(std::ffi::OsStr::new("terms-blocked"))).unwrap();
        assert!(
            blocked.steps.iter().any(|s| s.warns()),
            "another member's problem warns"
        );
        assert!(fixture("terms-nope").is_none());
    }
}

mod room_copies {
    use swofty_core::online::multiplayer::types::{MemberState, Phase, StepState};

    use super::super::fix::{ADDONS_MISSING, FixView, judge_copies, note_other_copies, note_unsure, patch};
    use super::{member, step, stepped};

    fn other(name: &str, host: bool, copies: &[&str]) -> MemberState {
        MemberState {
            name: name.into(),
            host,
            other_copies: copies.iter().map(|c| (*c).to_owned()).collect(),
            ..member(true, None)
        }
    }

    #[test]
    fn a_guest_with_another_copy_is_warned() {
        let mut state = stepped(
            Phase::WaitingForGame("game".into()),
            false,
            vec![step("addons", "done"), step("build", "active")],
        );
        let before = state.clone();
        state.members = vec![other("Ana", true, &[]), other("Ben", false, &["Rain 1.0.0"])];
        note_other_copies(&mut state);
        assert_eq!(
            state.steps, before.steps,
            "another guest's copy is the host's to see"
        );

        state.members[0].other_copies = vec!["Snowfall 1.0.0".into()];
        note_other_copies(&mut state);
        let addons = &state.steps[0];
        assert!(addons.warns());
        assert_eq!(addons.state, StepState::Done, "a warning stops nothing");
        assert_eq!(state.steps[1], before.steps[1]);
        let problem = addons.problem.as_ref().unwrap();
        assert_eq!(
            problem.text,
            "Your copy of this addon isn't the same as the host's"
        );
        assert_eq!(
            super::super::model::fix_lines(&problem.fix_plan),
            ["Snowfall 1.0.0"]
        );
        assert!(
            problem
                .detail
                .as_deref()
                .unwrap()
                .contains("get the file from the host")
        );
    }

    #[test]
    fn the_addon_the_launcher_keeps_is_never_another_copy() {
        let mut state = stepped(Phase::InLobby, false, vec![step("addons", "done")]);
        let before = state.clone();
        state.members = vec![other("Ana", true, &["Simplified for Swofty 0.14.6"])];
        note_other_copies(&mut state);
        assert_eq!(state.steps, before.steps);
        state.members = vec![other(
            "Ana",
            true,
            &[
                "Simplified for Swofty 0.14.6",
                "Simplified for Swofty Extras 1.0.0",
                "Snowfall 1.0.0",
            ],
        )];
        note_other_copies(&mut state);
        let problem = state.steps[0].problem.as_ref().unwrap();
        assert_eq!(
            super::super::model::fix_lines(&problem.fix_plan),
            ["Simplified for Swofty Extras 1.0.0", "Snowfall 1.0.0"]
        );
    }

    #[test]
    fn another_version_of_the_addon_the_launcher_keeps_says_who_is_behind() {
        let version = |v: &str| semver::Version::parse(v).unwrap();
        let line = |mine: Option<&str>| {
            super::super::model::blocker_line(&swofty_core::online::multiplayer::matching::Blocker::Managed {
                name: "Simplified for Swofty".into(),
                version: version("0.14.6"),
                mine: mine.map(version),
            })
        };
        assert_eq!(
            line(Some("0.14.5")),
            "Your Simplified for Swofty is 0.14.5 and the host has 0.14.6; press Update in Swofty Launcher, restarting it first if Play doesn't say Update"
        );
        assert_eq!(
            line(Some("0.15.0")),
            "The host's Simplified for Swofty is 0.14.6, older than your 0.15.0; ask them to press Update in Swofty Launcher, restarting it first if Play doesn't say Update"
        );
        assert!(line(None).contains("installs it by itself"));
    }

    #[test]
    fn the_host_sees_which_guest_has_another_copy() {
        let mut state = stepped(Phase::InLobby, true, vec![step("addons", "done")]);
        state.members = vec![
            other("Ben", false, &["Snowfall 1.0.0", "Rain 1.0.0"]),
            other("Cleo", false, &[]),
        ];
        note_other_copies(&mut state);
        let problem = state.steps[0].problem.as_ref().unwrap();
        assert_eq!(problem.text, "Not everyone has the same copy of your addons");
        assert!(problem.detail.as_deref().unwrap().contains("doesn't start until"));
        assert_eq!(
            super::super::model::fix_lines(&problem.fix_plan),
            ["Ben: Snowfall 1.0.0, Rain 1.0.0"]
        );
        assert_eq!(state.steps[0].state, StepState::Done);
    }

    #[test]
    fn the_modules_own_comparison_keeps_its_words_and_says_what_to_do() {
        let mut state = stepped(Phase::InLobby, false, vec![step("addons", "done")]);
        state.steps[0].warning = true;
        state.steps[0].problem = Some(
            serde_json::from_value(serde_json::json!({
                "code": "addons_differ", "text": "Snowfall doesn't match the host's.", "retry": false,
            }))
            .unwrap(),
        );
        state.members = vec![other("Ana", true, &["Snowfall 1.0.0"])];
        note_other_copies(&mut state);
        let problem = state.steps[0].problem.as_ref().unwrap();
        assert_eq!(problem.text, "Snowfall doesn't match the host's.");
        assert!(problem.detail.is_some());
    }

    #[test]
    fn a_race_room_stops_only_at_copies_that_differ_and_says_where_to_get_the_hosts() {
        use swofty_core::online::multiplayer::types::HostAddon;
        let addon = |name: &str| -> HostAddon {
            serde_json::from_value(serde_json::json!({"id": name, "name": name, "version": "1.0.0"})).unwrap()
        };
        assert_eq!(
            judge_copies(&[], false, |_| true),
            None,
            "the same contents, or unsaid ones"
        );
        let differing = [addon("Snowfall"), addon("Rain")];
        assert_eq!(
            judge_copies(&differing, true, |_| true),
            None,
            "a career without a set stays open"
        );
        let detail = |listed: fn(&HostAddon) -> bool| {
            let why = judge_copies(&differing, false, listed).unwrap();
            let mut state = stepped(
                Phase::Connecting("joining".into()),
                false,
                vec![step("addons", "active")],
            );
            patch(&mut state, &FixView::Failed(why));
            assert_eq!(state.steps[0].state, StepState::Failed);
            let problem = state.steps[0].problem.clone().unwrap();
            assert_eq!(
                (problem.code.as_str(), problem.retry),
                (ADDONS_MISSING, Some(true))
            );
            assert_eq!(
                problem.text,
                "Your copies of these addons aren't the same as the host's"
            );
            assert_eq!(
                super::super::model::fix_lines(&problem.fix_plan),
                ["Snowfall 1.0.0", "Rain 1.0.0"]
            );
            problem.detail.unwrap()
        };
        assert!(detail(|_| true).contains("Remove your copy from your Library"));
        assert!(detail(|h| h.name == "Rain").contains("Get the file from the host"));
    }

    #[test]
    fn contents_that_cant_be_compared_only_warn() {
        let mut state = stepped(
            Phase::WaitingForGame("game".into()),
            false,
            vec![step("addons", "done"), step("build", "active")],
        );
        let before = state.clone();
        note_unsure(&mut state, &[]);
        assert_eq!(state.steps, before.steps);
        note_unsure(&mut state, &["Snowfall 1.0.0".into()]);
        assert!(state.steps[0].warns());
        assert_eq!(state.steps[0].state, StepState::Done);
        assert_eq!(state.steps[1], before.steps[1]);
    }

    #[test]
    fn a_career_is_warned_of_another_copy_where_the_hosts_comparison_is_hidden() {
        use super::super::fix::hide_career_host_mismatch;
        let mut state = super::career_sets::career_joiner("active", "starting F1 25 for the room");
        state.members = vec![other("Ana", true, &["Snowfall 1.0.0"])];
        hide_career_host_mismatch(&mut state);
        note_other_copies(&mut state);
        let addons = state.steps.iter().find(|s| s.id == "addons").unwrap();
        assert!(addons.warns());
        assert_eq!(addons.state, StepState::Done);
    }
}

mod room_cosmetics {
    use swofty_core::online::multiplayer::matching::{Barred, LeftOff, RoomCheck};
    use swofty_core::online::multiplayer::types::{Phase, StepState};

    use super::super::fix::{RoomFix, note_left_off};
    use super::super::model::{CreateCheck, barred_lines, create_check};
    use super::{step, stepped};

    fn left(name: &str, why: Barred) -> LeftOff {
        LeftOff {
            id: name.to_lowercase(),
            name: name.into(),
            why,
        }
    }

    #[test]
    fn only_a_public_room_blocks_a_cosmetic_addon_that_isnt_the_addon_browsers() {
        assert_eq!(create_check(false, None), CreateCheck::Checking);
        let barred = vec![left("Seats", Barred::NotListed)];
        let check = RoomCheck {
            unlisted: vec!["Seats".into(), "Handling".into()],
            barred: barred.clone(),
            listing: true,
        };
        assert_eq!(create_check(false, Some(&check)), CreateCheck::Ready);
        assert_eq!(
            create_check(true, Some(&check)),
            CreateCheck::Unlisted(&check.unlisted)
        );
        let changed = RoomCheck {
            unlisted: Vec::new(),
            ..check.clone()
        };
        assert_eq!(create_check(true, Some(&changed)), CreateCheck::Barred(&barred));
        assert_eq!(create_check(false, Some(&changed)), CreateCheck::Ready);
    }

    #[test]
    fn without_a_listing_nothing_is_called_unlisted() {
        let check = RoomCheck {
            unlisted: vec!["Seats".into()],
            barred: vec![left("Seats", Barred::Unreachable)],
            listing: false,
        };
        assert_eq!(
            create_check(true, Some(&check)),
            CreateCheck::Unreachable(vec!["Seats".into()])
        );
        assert_eq!(create_check(false, Some(&check)), CreateCheck::Ready);
        assert_eq!(barred_lines(&check.barred), ["Seats: Discover can't be reached"]);
    }

    #[test]
    fn a_done_addons_step_warns_of_what_the_match_left_off() {
        let mut state = stepped(Phase::InLobby, false, vec![step("addons", "done")]);
        note_left_off(&mut state, &[]);
        assert!(!state.steps[0].warns());
        note_left_off(&mut state, &[left("Seats", Barred::Changed)]);
        assert!(state.steps[0].warns());
        assert_eq!(state.steps[0].state, StepState::Done);
        let problem = state.steps[0].problem.as_ref().unwrap();
        assert_eq!(problem.text, "1 cosmetic addon of yours is off in this room");
        assert_eq!(problem.fix_plan.len(), 1);
    }

    #[test]
    fn a_career_resumed_after_leaving_is_matched_again() {
        let fix = RoomFix::default();
        assert!(fix.due(Some("career:3"), false));
    }
}

#[test]
fn a_match_downloads_the_listing_again_only_for_what_a_saved_one_lacks() {
    use std::cell::Cell;
    use std::sync::{Arc, Mutex};

    use super::fix::{Listing, MatchJob, planned};
    use swofty_core::catalog::{Addon, Version, record_install};
    use swofty_core::online::multiplayer::matching::{Progress, career_plan};
    use swofty_core::online::multiplayer::types::{CareerProfile, HostAddon};

    let root = std::env::temp_dir().join(format!("swofty-match-listing-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let store = Store::new(root.join("data"));
    let progress = Arc::new(Mutex::new(Progress::default()));
    let job = MatchJob::new(&progress);
    let version = |v: &str, sha: char| -> Version {
        serde_json::from_value(serde_json::json!({
            "version": v, "game": "f1_25", "size": 1, "sha256": sha.to_string().repeat(64),
            "url": "http://localhost/a", "published_at": ""
        }))
        .unwrap()
    };
    let addon = |id: &str, versions: &[Version]| -> Addon {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "author": "a", "summary": "", "description": "", "versions": versions
        }))
        .unwrap()
    };
    let install = |v: &str, from: Option<char>| {
        let src = root.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let doc = serde_json::json!({
            "schema_version": 1, "id": "x.k", "name": "K", "version": v, "author": "a",
            "compat": { "game": "f1_25" }
        });
        std::fs::write(src.join("swofty.json"), doc.to_string()).unwrap();
        store.install_addon(&src).unwrap();
        std::fs::remove_file(store.registry_install_path("x.k")).ok();
        if let Some(sha) = from {
            record_install(&store, "x.k", &version(v, sha)).unwrap();
        }
    };
    // How often the listing is downloaded, and how many addons the match then installs and lacks. The host has
    // x.k 1.1.0 from the download `a`.
    let run = |now: bool, saved: &[Version], fetched: Option<&[Version]>| {
        let fetches = Cell::new(0);
        let mut listing = Listing {
            addons: Some(vec![addon("x.k", saved)]),
            now,
        };
        let set = CareerProfile {
            rev: 1,
            addons: vec![HostAddon {
                id: "x.k".into(),
                name: "K".into(),
                version: semver::Version::new(1, 1, 0),
                registry: Some("a".repeat(64)),
                content: None,
                order: None,
                builtin: false,
            }],
            options: Default::default(),
        };
        let made = planned(
            &store,
            None,
            &job,
            &mut listing,
            &set.addons,
            &[addon("x.room", &[])],
            |own| career_plan(&set, own),
            || {
                fetches.set(fetches.get() + 1);
                fetched.map(|versions| vec![addon("x.k", versions)])
            },
        )
        .unwrap();
        assert!(made.latest.iter().any(|a| a.id == "x.room"));
        (fetches.get(), made.plan.installs.len(), made.plan.blockers.len())
    };
    let old = [version("1.0.0", 'b')];
    let new = [version("1.1.0", 'a'), version("1.0.0", 'b')];

    assert_eq!(run(false, &old, Some(&new)), (1, 1, 0), "published since");
    assert_eq!(run(false, &old, Some(&old)), (1, 0, 1), "not published");
    assert_eq!(run(false, &old, None), (1, 0, 1), "no connection");
    assert_eq!(run(true, &old, Some(&new)), (0, 0, 1), "just downloaded");
    assert_eq!(run(false, &new, None), (0, 1, 0), "listed");

    install("1.1.0", Some('c'));
    assert_eq!(
        run(false, &old, Some(&new)),
        (1, 1, 0),
        "this player has that version from another download"
    );
    install("1.1.0", None);
    assert_eq!(
        run(false, &old, Some(&new)),
        (1, 0, 0),
        "from a file, which stays, but whether the host's is listed is said"
    );
    install("1.1.0", Some('a'));
    assert_eq!(run(false, &old, Some(&new)), (0, 0, 0), "the host's own download");
    std::fs::remove_dir_all(&root).ok();
}
