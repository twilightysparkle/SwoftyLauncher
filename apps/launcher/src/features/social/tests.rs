use std::time::Duration;

use swofty_core::online::server::sign_in::{Ban, Ends};
use swofty_core::session::SocialPopups;
use swofty_core::social::{
    Activity, ActivityKind, DmPage, Event, Friendship, Message, Notification, NotificationKind, PlayedKind,
    Presence, RecentPlayer, Status, UserCard, mock,
};

use super::add_friend::Offer;
use super::format::{self, Line, Part};
use super::friends::banned_line;
use super::popups::{Act, popup_for};
use super::presence::{self, AutoStatus, RoomNow};
use super::recent;
use super::state::{Arrived, Conversation, Data, Pending, after_cleared, listed};
use crate::shell::notices::ToastKind;
use swofty_core::game::GameId;

const NOW: i64 = 1_765_500_000;

fn message(id: &str, from: &str, at_ms: i64) -> Message {
    Message {
        id: id.into(),
        from: from.into(),
        body: "hi".into(),
        at: at_ms,
        nonce: None,
        removed: false,
    }
}

fn mock_data() -> Data {
    let mut d = Data::default();
    d.took_me(mock::me(NOW));
    d.took_friends(mock::friends(NOW));
    d
}

#[test]
fn messages_group_by_sender_within_five_minutes_and_split_by_day() {
    let day = 86_400_000;
    let start = NOW * 1000 - day;
    let messages = [
        message("m1", "a", start),
        message("m2", "a", start + 60_000),
        message("m3", "b", start + 120_000),
        message("m4", "b", start + 120_000 + format::GROUP_GAP_MS + 1),
        message("m5", "b", start + day),
    ];
    let lines = format::lines(&messages, NOW * 1000 + 1000, 0);
    let shape: Vec<String> = lines
        .iter()
        .map(|l| match l {
            Line::Day(d) => format!("[{d}]"),
            Line::Message { message, first } => format!("{}{}", message.id, if *first { "*" } else { "" }),
        })
        .collect();
    assert_eq!(
        shape,
        ["[Yesterday]", "m1*", "m2", "m3*", "m4*", "[Today]", "m5*"]
    );
}

#[test]
fn day_labels_name_today_yesterday_then_the_date() {
    use swofty_core::social::clock::at_offset;
    let today = at_offset(NOW, 0);
    assert_eq!(format::day_label(today, today), "Today");
    assert_eq!(format::day_label(at_offset(NOW - 86_400, 0), today), "Yesterday");
    assert_eq!(
        format::day_label(at_offset(NOW - 3 * 86_400, 0), today),
        "Tuesday 9 December"
    );
    assert_eq!(
        format::day_label(at_offset(NOW - 400 * 86_400, 0), today),
        "Thursday 7 November 2024"
    );
}

#[test]
fn status_lines_show_activity_status_or_last_seen() {
    let mut user = UserCard::default();
    assert_eq!(format::status_line(&user, NOW), "Offline");
    user.presence = Some(Presence {
        status: Status::Offline,
        activity: None,
        since: NOW - 2 * 3600 - 5,
    });
    assert_eq!(format::status_line(&user, NOW), "Last seen 2 h ago");
    user.presence = Some(Presence {
        status: Status::Online,
        activity: Some(Activity {
            kind: ActivityKind::Playing,
            text: "In F1 25".into(),
            room: None,
            game: None,
            addon: None,
        }),
        since: NOW,
    });
    assert_eq!(format::status_line(&user, NOW), "In F1 25");
    user.presence.as_mut().unwrap().status = Status::Dnd;
    assert_eq!(format::status_line(&user, NOW), "Do not disturb");
}

#[test]
fn links_are_split_out_without_trailing_punctuation() {
    assert_eq!(
        format::parts("see https://swofty.net/x, ok"),
        [
            Part::Text("see "),
            Part::Link("https://swofty.net/x"),
            Part::Text(", ok")
        ]
    );
    assert_eq!(format::parts("plain"), [Part::Text("plain")]);
}

#[test]
fn a_confirmed_message_replaces_its_pending_copy_once_in_id_order() {
    let mut c = Conversation::default();
    c.pending.push(Pending {
        nonce: "n1".into(),
        body: "yo".into(),
        at: 5,
        failed: None,
    });
    c.add(message("m2", "me", 2));
    let mut sent = message("m3", "me", 3);
    sent.nonce = Some("n1".into());
    c.add(sent.clone());
    c.add(sent);
    c.add(message("m1", "them", 1));
    let ids: Vec<&str> = c.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["m1", "m2", "m3"]);
    assert!(c.pending.is_empty());
    c.read_up_to = Some("m2".into());
    assert_eq!(c.seen("me"), None, "their read mark is before my last message");
    c.read_up_to = Some("m3".into());
    assert_eq!(c.seen("me"), Some("m3"));
}

#[test]
fn a_failed_send_can_be_retried_and_an_older_page_goes_in_front() {
    let mut c = Conversation::default();
    c.took(
        DmPage {
            messages: vec![message("m5", "a", 5)],
            more: true,
            read_up_to: None,
        },
        false,
    );
    c.pending.push(Pending {
        nonce: "n".into(),
        body: "again".into(),
        at: 6,
        failed: None,
    });
    c.failed("n", "slow down".into());
    assert_eq!(c.pending[0].failed.as_deref(), Some("slow down"));
    assert_eq!(c.retry("n").as_deref(), Some("again"));
    assert!(c.pending[0].failed.is_none());
    c.took(
        DmPage {
            messages: vec![message("m1", "a", 1)],
            more: false,
            read_up_to: None,
        },
        true,
    );
    assert_eq!(c.oldest(), Some("m1"));
    assert!(!c.more);
}

#[test]
fn a_blocked_message_leaves_the_thread_with_its_text() {
    let mut c = Conversation::default();
    for nonce in ["n1", "n2"] {
        c.pending.push(Pending {
            nonce: nonce.into(),
            body: format!("text {nonce}"),
            at: 1,
            failed: None,
        });
    }
    assert_eq!(c.withdrawn("n1").as_deref(), Some("text n1"));
    assert_eq!(c.withdrawn("n1"), None);
    assert_eq!(c.pending.len(), 1);
    assert_eq!(c.pending[0].nonce, "n2");
}

#[test]
fn events_update_presence_unread_counts_and_notifications() {
    let mut d = mock_data();
    let jordi = d.friend(mock::JORDI).unwrap().user.clone();
    let before = d.friend(mock::JORDI).unwrap().unread;
    let arrived = d.apply(
        Event::Dm {
            message: message("m_new", mock::JORDI, NOW * 1000),
            user: jordi.clone(),
        },
        None,
    );
    assert!(matches!(arrived, Some(Arrived::Dm { .. })));
    assert_eq!(d.friend(mock::JORDI).unwrap().unread, before + 1);
    d.apply(
        Event::Dm {
            message: message("m_new2", mock::JORDI, NOW * 1000 + 1),
            user: jordi,
        },
        Some(mock::JORDI),
    );
    assert_eq!(
        d.friend(mock::JORDI).unwrap().unread,
        before + 1,
        "the open conversation stays read"
    );
    assert_eq!(d.read(mock::JORDI).as_deref(), Some("m_new2"));
    assert_eq!(d.unread_messages(), 1, "only Lena's message is left");

    let mut offline = d.offline()[0].user.clone();
    offline.presence = Some(Presence {
        status: Status::Online,
        activity: None,
        since: NOW,
    });
    let online_before = d.online().len();
    let came = d.apply(Event::Presence { user: offline }, None);
    assert!(matches!(came, Some(Arrived::FriendOnline(_))));
    assert_eq!(d.online().len(), online_before + 1);

    let n = Notification {
        id: "n_x".into(),
        kind: NotificationKind::FriendAccepted,
        ..Default::default()
    };
    d.apply(
        Event::Notification {
            notification: n,
            unread: 9,
        },
        None,
    );
    assert_eq!(
        (d.notifications[0].id.as_str(), d.notifications_unread),
        ("n_x", 9)
    );
    d.mark_all_read();
    assert!(d.notifications.iter().all(|n| n.read) && d.notifications_unread == 0);
}

#[test]
fn a_publishing_answer_waits_then_settles_or_opens_again() {
    use swofty_core::social::Invitation;
    use swofty_core::social::client::InviteRefusal;
    let mut d = mock_data();
    d.notifications = mock::notifications(NOW).items;
    let answer = |d: &Data| {
        d.notifications
            .iter()
            .find(|n| n.id == "n_mock_11")
            .and_then(|n| n.data["answer"].as_str().map(str::to_owned))
    };
    d.answer_invitation(Invitation::Copublish, "p_mock_1", Some("pending"));
    assert_eq!(answer(&d).as_deref(), Some("pending"));
    let refused = InviteRefusal {
        message: Some("You need the role.".into()),
        ..InviteRefusal::default()
    };
    let told = d.answer_came(Invitation::Copublish, "p_mock_1", true, Err(refused.clone()));
    assert_eq!(told, Some(refused));
    assert_eq!(answer(&d), None, "the buttons come back");
    let gone = InviteRefusal {
        gone: true,
        ..InviteRefusal::default()
    };
    assert!(
        d.answer_came(Invitation::Copublish, "p_mock_1", true, Err(gone))
            .is_some()
    );
    assert_eq!(answer(&d).as_deref(), Some("closed"));
    assert!(
        d.answer_came(Invitation::Copublish, "p_mock_1", true, Ok(()))
            .is_none()
    );
    assert_eq!(answer(&d).as_deref(), Some("accepted"));
    d.answer_came(Invitation::Copublish, "p_mock_1", false, Ok(()));
    assert_eq!(answer(&d).as_deref(), Some("declined"));
    d.answer_invitation(Invitation::Group, "p_mock_1", Some("pending"));
    assert_eq!(
        answer(&d).as_deref(),
        Some("declined"),
        "a group invitation's id is its own"
    );
    d.answer_came(Invitation::Group, "g_mock_1", true, Ok(()));
    let group = d.notifications.iter().find(|n| n.id == "n_mock_12").unwrap();
    assert_eq!(group.data["answer"], "accepted");
}

#[test]
fn cleared_notifications_stay_away_and_newer_ones_show() {
    assert!(after_cleared("n_01b", None));
    assert!(!after_cleared("n_01a", Some("n_01b")));
    assert!(!after_cleared("n_01b", Some("n_01b")));
    assert!(after_cleared("n_01c", Some("n_01b")));
}

#[test]
fn an_unread_invitation_shows_under_an_old_clear_mark_until_it_is_cleared_here() {
    let mut d = mock_data();
    d.notifications = mock::notifications(NOW).items;
    let invite = |d: &Data| {
        d.notifications
            .iter()
            .find(|n| n.id == "n_mock_11")
            .cloned()
            .unwrap()
    };
    let above_all = Some("z".to_owned());
    let shown = |d: &Data, cleared: &Option<String>| -> Vec<String> {
        d.notifications
            .iter()
            .filter(|n| listed(n, cleared.as_deref()))
            .map(|n| n.id.clone())
            .collect()
    };
    assert_eq!(
        shown(&d, &above_all),
        ["n_mock_11", "n_mock_12"],
        "other kinds stay cleared"
    );
    let mut read = invite(&d);
    read.read = true;
    assert!(!listed(&read, above_all.as_deref()));

    let mut cleared = above_all.clone();
    assert!(d.clear_listed(&mut cleared));
    assert_eq!(cleared, above_all, "the mark never moves back");
    assert!(shown(&d, &cleared).is_empty());
    assert_eq!(d.notifications_unread, 0);
    assert!(!d.clear_listed(&mut cleared));
    let mut restarted = mock_data();
    restarted.notifications = d.notifications.clone();
    assert!(shown(&restarted, &cleared).is_empty());
    restarted.notifications = mock::notifications(NOW).items;
    assert_eq!(
        shown(&restarted, &cleared),
        ["n_mock_11", "n_mock_12"],
        "the server never heard of the clear"
    );
}

#[test]
fn accepting_moves_the_request_into_friends_and_declining_drops_it() {
    let mut d = mock_data();
    d.notifications = mock::notifications(NOW).items;
    d.notifications_unread = 5;
    let friends = d.friends.len();
    d.accepted("r_mock_1", None, NOW);
    assert_eq!((d.friends.len(), d.incoming.len()), (friends + 1, 1));
    assert!(d.notifications.iter().find(|n| n.id == "n_mock_2").unwrap().read);
    assert_eq!(d.notifications_unread, 4);
    d.declined("r_mock_2");
    d.declined("r_mock_3");
    assert!(d.incoming.is_empty() && d.outgoing.is_empty());
}

#[test]
fn presence_reports_rooms_careers_the_game_and_the_launcher() {
    let f1 = Some(GameId::F1_25);
    let room = RoomNow {
        code: "F1-ABC123".into(),
        coop: false,
        shared_career: false,
        members: 6,
        seats: 10,
    };
    let r = presence::activity(f1, false, Some(&room), GameId::F1_25);
    assert_eq!(
        (r.kind, r.text.as_str(), r.room_code.as_deref(), r.game.as_deref()),
        (
            ActivityKind::Room,
            "In a race room · 6/10",
            Some("F1-ABC123"),
            Some("f1_25")
        )
    );
    let career = RoomNow { coop: true, ..room };
    assert_eq!(
        presence::activity(f1, false, Some(&career), GameId::F1_25).text,
        "In a Co-op career"
    );
    assert_eq!(
        presence::activity(f1, true, None, GameId::F1_25).kind,
        ActivityKind::TimeTrial
    );
    let playing = presence::activity(f1, false, None, GameId::Overcooked2);
    assert_eq!(
        (playing.text.as_str(), playing.game.as_deref()),
        ("In F1 25", Some("f1_25"))
    );
    let open = presence::activity(None, false, None, GameId::F1_25);
    assert_eq!(
        (open.kind, open.text.as_str(), open.game.as_deref()),
        (ActivityKind::Launcher, "In the launcher", Some("f1_25"))
    );
}

#[test]
fn presence_names_another_game_while_it_runs_and_the_shown_game_while_nothing_does() {
    let oc2 = presence::activity(Some(GameId::Overcooked2), false, None, GameId::Overcooked2);
    assert_eq!(
        (oc2.kind, oc2.text.as_str(), oc2.game.as_deref(), oc2.room_code),
        (
            ActivityKind::Playing,
            "In Overcooked 2",
            Some("overcooked_2"),
            None
        )
    );
    let behind = presence::activity(Some(GameId::Overcooked2), false, None, GameId::F1_25);
    assert_eq!(
        behind.game.as_deref(),
        Some("overcooked_2"),
        "whatever game is shown"
    );
    let open = presence::activity(None, false, None, GameId::Overcooked2);
    assert_eq!(
        (open.kind, open.text.as_str(), open.game.as_deref()),
        (ActivityKind::Launcher, "In the launcher", Some("overcooked_2"))
    );
    let room = RoomNow {
        code: "F1-ABC123".into(),
        coop: false,
        shared_career: false,
        members: 2,
        seats: 8,
    };
    let r = presence::activity(Some(GameId::Overcooked2), false, Some(&room), GameId::Overcooked2);
    assert_eq!(
        (r.kind, r.game.as_deref()),
        (ActivityKind::Room, Some("f1_25")),
        "a room is F1 25's"
    );
}

fn doing(kind: ActivityKind, game: Option<&str>) -> Activity {
    Activity {
        kind,
        text: String::new(),
        room: None,
        game: game.map(str::to_owned),
        addon: None,
    }
}

#[test]
fn an_activity_without_a_game_is_f1_25_in_game_and_nothing_in_the_launcher() {
    for kind in [
        ActivityKind::Playing,
        ActivityKind::Room,
        ActivityKind::Coop,
        ActivityKind::TimeTrial,
    ] {
        assert_eq!(presence::activity_game(&doing(kind, None)), Some(GameId::F1_25));
        assert!(presence::in_game(kind));
    }
    for kind in [ActivityKind::Launcher, ActivityKind::Other] {
        assert_eq!(presence::activity_game(&doing(kind, None)), None);
        assert!(!presence::in_game(kind));
    }
    assert_eq!(
        presence::activity_game(&doing(ActivityKind::Playing, Some("overcooked_2"))),
        Some(GameId::Overcooked2)
    );
    assert_eq!(
        presence::activity_game(&doing(ActivityKind::Launcher, Some("overcooked_2"))),
        Some(GameId::Overcooked2)
    );
    assert_eq!(
        presence::activity_game(&doing(ActivityKind::Playing, Some("minecraft"))),
        None
    );
}

#[test]
fn the_rail_puts_friends_playing_the_shown_game_first() {
    let d = mock_data();
    let names =
        |v: Vec<&swofty_core::social::Friend>| v.iter().map(|f| f.user.name.clone()).collect::<Vec<_>>();
    let (playing, rest) = d.by_game(GameId::Overcooked2);
    assert_eq!(names(playing), ["Priya", "Oscar"]);
    assert_eq!(names(rest), ["Jordi", "Lena", "Ashton", "Kenji", "Mia"]);
    let (playing, rest) = d.by_game(GameId::F1_25);
    assert_eq!(
        names(playing),
        ["Jordi", "Lena", "Ashton", "Kenji"],
        "rooms, Co-op, Time Trial and F1 25, from old launchers and new ones"
    );
    assert_eq!(
        names(rest),
        ["Priya", "Mia", "Oscar"],
        "Mia is only in the launcher"
    );
    let mut d = d;
    for f in &mut d.friends {
        if f.user.name == "Oscar"
            && let Some(p) = f.user.presence.as_mut()
        {
            p.status = Status::Invisible;
        }
    }
    let (playing, _) = d.by_game(GameId::Overcooked2);
    assert_eq!(names(playing), ["Priya"], "invisible is offline");
}

#[test]
fn an_f1_manager_room_is_a_shared_career_wherever_it_shows_and_f1_25_stays_as_it_was() {
    use swofty_core::social::RoomRef;
    let f1m = RoomNow {
        code: "F1-MGR001".into(),
        coop: false,
        shared_career: true,
        members: 3,
        seats: 10,
    };
    for playing in [None, Some(GameId::F1Manager24), Some(GameId::F1_25)] {
        let r = presence::activity(playing, false, Some(&f1m), GameId::F1_25);
        assert_eq!(
            (r.kind, r.text.as_str(), r.room_code.as_deref(), r.game.as_deref()),
            (
                ActivityKind::Room,
                "F1 Manager 2024 · shared career",
                Some("F1-MGR001"),
                Some("f1_manager_24")
            )
        );
    }

    let room = |mode: &str, game: Option<&str>| RoomRef {
        code: Some("F1-MGR001".into()),
        mode: mode.into(),
        game: game.map(str::to_owned),
        joinable: true,
        ..RoomRef::default()
    };
    let mut user = UserCard {
        presence: Some(Presence {
            status: Status::Online,
            activity: Some(Activity {
                kind: ActivityKind::Room,
                text: "In a race room · 3/10".into(),
                room: Some(room("shared_career", Some("f1_manager_24"))),
                game: Some("f1_manager_24".into()),
                addon: None,
            }),
            since: NOW,
        }),
        ..UserCard::default()
    };
    assert_eq!(format::status_line(&user, NOW), "F1 Manager 2024 · shared career");
    user.presence.as_mut().unwrap().activity.as_mut().unwrap().room = Some(room("race", None));
    assert_eq!(format::status_line(&user, NOW), "In a race room · 3/10");

    let prefs = SocialPopups::default();
    let mut invite = mock::notifications(NOW).items.remove(0);
    invite.data["room"] =
        serde_json::json!({ "code": "F1-MGR001", "mode": "shared_career", "game": "f1_manager_24" });
    let shown = popup_for(&Arrived::Notification(invite), &prefs, false, None).unwrap();
    assert_eq!(shown.body, "Invited you to F1 Manager 2024 · shared career");

    let now = NOW * 1000;
    let mut p = played("a", now - 30 * 1000, "Paddock");
    p.kind = PlayedKind::SharedCareer;
    p.game = Some("f1_manager_24".into());
    assert_eq!(
        recent::played_line(&p, now, 12 * 3600),
        "F1 Manager 2024 · shared career in Paddock · just now"
    );
    p.room_name.clear();
    assert_eq!(
        recent::played_line(&p, now, 12 * 3600),
        "F1 Manager 2024 · shared career · just now"
    );
    p.kind = PlayedKind::Race;
    p.game = None;
    assert_eq!(
        recent::played_line(&p, now, 12 * 3600),
        "Raced together · just now"
    );
}

#[test]
fn away_comes_after_ten_idle_minutes_and_never_over_a_chosen_status() {
    let idle = presence::AWAY_AFTER + Duration::from_secs(1);
    let busy = Duration::from_secs(3);
    assert_eq!(
        presence::auto_status(Status::Online, false, idle, false),
        Some(AutoStatus::Away)
    );
    assert_eq!(
        presence::auto_status(Status::Online, false, idle, true),
        None,
        "the game is running"
    );
    assert_eq!(presence::auto_status(Status::Online, false, busy, false), None);
    assert_eq!(
        presence::auto_status(Status::Away, true, busy, false),
        Some(AutoStatus::Back)
    );
    assert_eq!(
        presence::auto_status(Status::Away, false, busy, false),
        None,
        "picked by hand"
    );
    assert_eq!(presence::auto_status(Status::Dnd, false, idle, false), None);
}

#[test]
fn an_away_the_launcher_set_does_not_survive_a_restart_but_a_pick_does() {
    let idle = presence::AWAY_AFTER + Duration::from_secs(1);
    let busy = Duration::from_secs(3);
    assert_eq!(presence::pick(Status::Online), None);
    assert_eq!(presence::pick(Status::Away), Some(Status::Away));
    assert_eq!(presence::pick(Status::Dnd), Some(Status::Dnd));
    assert_eq!(presence::pick(Status::Invisible), Some(Status::Invisible));

    let away_by_itself = presence::auto_status(Status::Online, false, idle, false);
    assert_eq!(away_by_itself, Some(AutoStatus::Away));
    let saved = None;
    let server_after_restart = Status::Away;
    let start = presence::start_status(saved);
    assert_eq!(start, Status::Online);
    assert_ne!(start, server_after_restart, "the restart puts online back");
    assert_eq!(presence::auto_status(start, false, busy, false), None);
    assert_eq!(
        presence::auto_status(start, false, idle, false),
        Some(AutoStatus::Away),
        "idle again later marks away again"
    );

    for picked in [Status::Away, Status::Dnd, Status::Invisible] {
        let start = presence::start_status(presence::pick(picked));
        assert_eq!(start, picked);
        assert_eq!(presence::auto_status(start, false, busy, false), None);
        assert_eq!(presence::auto_status(start, false, idle, false), None);
    }
    assert_eq!(presence::start_status(Some(Status::Offline)), Status::Online);
}

#[test]
fn popups_follow_the_switches_and_stay_quiet_when_busy() {
    let prefs = SocialPopups::default();
    let jordi = mock::card(mock::JORDI).unwrap();
    let dm = Arrived::Dm {
        from: jordi.clone(),
        message: message("m", mock::JORDI, 0),
    };
    let popup = popup_for(&dm, &prefs, false, None).unwrap();
    assert_eq!(
        (popup.title.as_str(), popup.act),
        ("Jordi", Act::Reply(mock::JORDI.into()))
    );
    assert!(popup_for(&dm, &prefs, true, None).is_none(), "do not disturb");
    assert!(
        popup_for(&dm, &prefs, false, Some(mock::JORDI)).is_none(),
        "already open"
    );
    let hidden = SocialPopups {
        previews: false,
        ..SocialPopups::default()
    };
    assert_eq!(
        popup_for(&dm, &hidden, false, None).unwrap().body,
        "Sent you a message"
    );
    let online = Arrived::FriendOnline(jordi);
    assert!(
        popup_for(&online, &prefs, false, None).is_none(),
        "off by default"
    );
    for n in mock::notifications(NOW).items {
        let p = popup_for(&Arrived::Notification(n.clone()), &prefs, false, None);
        assert_eq!(p.is_some(), n.kind != NotificationKind::System, "{:?}", n.kind);
    }
    let no_invites = SocialPopups {
        invites: false,
        ..SocialPopups::default()
    };
    let invite = mock::notifications(NOW).items.remove(0);
    let shown = popup_for(&Arrived::Notification(invite.clone()), &prefs, false, None).unwrap();
    assert_eq!(
        (shown.kind, shown.body.as_str()),
        (ToastKind::RoomInvite, "Invited you to a race room · 6/10")
    );
    assert!(matches!(shown.act, Act::Invite(_)));
    assert!(popup_for(&Arrived::Notification(invite), &no_invites, false, None).is_none());
}

#[test]
fn a_game_invite_pops_up_with_play_behind_the_invites_switch() {
    let prefs = SocialPopups::default();
    let game = mock::notifications(NOW)
        .items
        .into_iter()
        .find(|n| n.kind == NotificationKind::GameInvite)
        .unwrap();
    let shown = popup_for(&Arrived::Notification(game.clone()), &prefs, false, None).unwrap();
    assert_eq!(
        (shown.kind, shown.title.as_str(), shown.body.as_str()),
        (ToastKind::GameInvite, "Priya", "Asked you to play Overcooked 2")
    );
    assert!(matches!(&shown.act, Act::Play(n) if n.id == game.id));
    let no_invites = SocialPopups {
        invites: false,
        ..SocialPopups::default()
    };
    assert!(popup_for(&Arrived::Notification(game.clone()), &no_invites, false, None).is_none());
    assert!(popup_for(&Arrived::Notification(game.clone()), &prefs, true, None).is_none());
    let unknown = Notification {
        data: serde_json::json!({"invite_id": "i", "game": "minecraft"}),
        ..game
    };
    assert!(popup_for(&Arrived::Notification(unknown), &prefs, false, None).is_none());
}

fn played(id: &str, last_at: i64, room: &str) -> RecentPlayer {
    RecentPlayer {
        user: UserCard {
            id: id.into(),
            ..UserCard::default()
        },
        last_at,
        room_name: room.into(),
        ..RecentPlayer::default()
    }
}

#[test]
fn the_server_list_wins_and_this_sessions_rooms_fill_in() {
    let session = [played("a", 900, "Tonight"), played("c", 950, "Tonight")];
    let ids = |list: Vec<RecentPlayer>| -> Vec<(String, String)> {
        list.into_iter().map(|p| (p.user.id, p.room_name)).collect()
    };
    assert_eq!(
        ids(recent::merged(None, &session)),
        [("c".into(), "Tonight".into()), ("a".into(), "Tonight".into())],
        "before the server answers"
    );
    let server = [played("a", 500, "Server room"), played("b", 700, "Other")];
    assert_eq!(
        ids(recent::merged(Some(&server), &session)),
        [
            ("c".into(), "Tonight".into()),
            ("b".into(), "Other".into()),
            ("a".into(), "Server room".into())
        ]
    );
}

#[test]
fn the_friend_lists_decide_the_button_and_the_server_fills_gaps() {
    assert_eq!(
        recent::offer_for(Offer::Add, Friendship::Outgoing),
        Offer::Requested
    );
    assert_eq!(recent::offer_for(Offer::Add, Friendship::Friends), Offer::Friends);
    assert_eq!(recent::offer_for(Offer::Add, Friendship::None), Offer::Add);
    assert_eq!(recent::offer_for(Offer::Accept, Friendship::None), Offer::Accept);
    assert_eq!(
        recent::offer_for(Offer::Friends, Friendship::None),
        Offer::Friends
    );
}

#[test]
fn played_lines_say_where_and_how_long_ago() {
    let now = NOW * 1000;
    let min = 60_000;
    let noon = 12 * 3600;
    let mut p = played("a", now - 2 * 60 * min, "Sunday league");
    assert_eq!(
        recent::played_line(&p, now, noon),
        "Raced in Sunday league · 2 h ago"
    );
    assert_eq!(
        recent::played_line(&p, now, 0),
        "Raced in Sunday league · yesterday",
        "before midnight"
    );
    p.kind = PlayedKind::Coop;
    p.last_at = now - 24 * 60 * min;
    assert_eq!(
        recent::played_line(&p, now, noon),
        "Co-op in Sunday league · yesterday"
    );
    p.room_name.clear();
    p.last_at = now - 30 * 1000;
    assert_eq!(recent::played_line(&p, now, noon), "Co-op together · just now");
    assert_eq!(recent::ago(now - 25 * min, now, noon), "25 min ago");
    assert_eq!(recent::ago(now - 4 * 24 * 60 * min, now, noon), "4 d ago");
}

#[test]
fn the_server_is_told_of_a_read_conversation_once_its_messages_are_there() {
    let mut d = mock_data();
    d.conversations.clear();
    assert!(d.friend(mock::JORDI).unwrap().unread > 0);
    assert_eq!(d.read(mock::JORDI), None, "its messages are still loading");
    assert_eq!(d.friend(mock::JORDI).unwrap().unread, 0);
    d.conversation(mock::JORDI).took(
        DmPage {
            messages: vec![message("m_1", mock::JORDI, 1), message("m_2", "me", 2)],
            more: false,
            read_up_to: None,
        },
        false,
    );
    assert_eq!(d.read(mock::JORDI).as_deref(), Some("m_1"));
    assert_eq!(d.read(mock::JORDI), None, "told once");
    let user = d.friend(mock::JORDI).unwrap().user.clone();
    d.apply(
        Event::Dm {
            message: message("m_3", mock::JORDI, 3),
            user,
        },
        Some(mock::JORDI),
    );
    assert_eq!(
        d.read(mock::JORDI).as_deref(),
        Some("m_3"),
        "a message that arrives while the conversation is open"
    );
    d.read_failed(mock::JORDI, "m_1");
    assert_eq!(
        d.read(mock::JORDI),
        None,
        "an older request says nothing about the newest"
    );
    d.read_failed(mock::JORDI, "m_3");
    assert_eq!(d.read(mock::JORDI).as_deref(), Some("m_3"), "told again");
}

#[test]
fn a_staff_removal_swaps_the_held_message_without_counting_as_new() {
    let mut d = mock_data();
    let jordi = d.friend(mock::JORDI).unwrap().user.clone();
    d.conversation(mock::JORDI)
        .add(message("m_a", mock::JORDI, NOW * 1000));
    let before = d.friend(mock::JORDI).unwrap().unread;
    let removed = Message {
        body: mock::REMOVED.into(),
        removed: true,
        ..message("m_a", mock::JORDI, NOW * 1000)
    };
    let arrived = d.apply(
        Event::Dm {
            message: removed.clone(),
            user: jordi.clone(),
        },
        None,
    );
    assert!(arrived.is_none());
    assert_eq!(d.friend(mock::JORDI).unwrap().unread, before);
    assert_eq!(d.conversation(mock::JORDI).messages, vec![removed.clone()]);
    let lena = d.friend("100000000000000006").unwrap().user.clone();
    d.apply(
        Event::Dm {
            message: removed,
            user: lena,
        },
        None,
    );
    assert!(!d.conversations.contains_key("100000000000000006"));
}

#[test]
fn bans_and_mutes_say_when_they_end_on_this_clock() {
    let offset = 12 * 3600;
    assert_eq!(format::when(NOW + 3600, NOW, offset), "today at 13:40");
    assert_eq!(format::when(NOW + 86_400, NOW, offset), "tomorrow at 12:40");
    assert_eq!(
        format::when(NOW + 7 * 86_400, NOW, offset),
        "Friday 19 December at 12:40"
    );
    assert_eq!(
        format::ends(Ends::At(NOW + 86_400), NOW, offset).as_deref(),
        Some("until tomorrow at 12:40")
    );
    assert_eq!(
        format::ends(Ends::Never, NOW, offset).as_deref(),
        Some("permanently")
    );
    assert_eq!(format::ends(Ends::Unsaid, NOW, offset), None);
    let ban = Ban {
        reason: "Slurs in room chat".into(),
        by: None,
        at: None,
        until: Ends::At(NOW + 86_400),
    };
    assert_eq!(
        banned_line(&ban, NOW, offset),
        "Banned until tomorrow at 12:40. Reason: Slurs in room chat"
    );
    let forever = Ban {
        until: Ends::Never,
        reason: String::new(),
        ..ban.clone()
    };
    assert_eq!(banned_line(&forever, NOW, offset), "Banned permanently.");
    let unsaid = Ban {
        until: Ends::Unsaid,
        reason: String::new(),
        ..ban
    };
    assert_eq!(
        banned_line(&unsaid, NOW, offset),
        "Friends, messages and invites are off while it lasts."
    );
}

#[test]
fn an_invite_that_waited_for_the_addon_browser_never_starts_the_game() {
    use super::invite::{InvitePlay, Start, invite_play, invite_prompt, invite_start};
    use crate::shell::games::SideState;
    assert_eq!(invite_play(false), InvitePlay::Play);
    assert_eq!(invite_play(true), InvitePlay::Prompt);
    let states = [
        None,
        Some(SideState::Ready),
        Some(SideState::Running),
        Some(SideState::Starting),
        Some(SideState::Stopping),
        Some(SideState::Detecting),
        Some(SideState::NotFound),
        Some(SideState::NoCore),
    ];
    for side in states {
        for f1_25_ready in [false, true] {
            assert_eq!(
                invite_start(invite_play(true), side, f1_25_ready),
                None,
                "{side:?} {f1_25_ready}: neither play nor play_side after a wait"
            );
        }
    }
    assert_eq!(
        invite_start(InvitePlay::Play, Some(SideState::Ready), false),
        Some(Start::Side)
    );
    assert_eq!(invite_start(InvitePlay::Play, None, true), Some(Start::F1_25));
    assert_eq!(
        invite_start(InvitePlay::Play, Some(SideState::NotFound), true),
        None
    );
    assert_eq!(
        invite_prompt("Priya"),
        "Priya invited you: press Play when you're ready"
    );
}

#[test]
fn the_lobby_box_plays_the_game_of_its_room() {
    use super::dock::lobby_start;
    use super::invite::Start;
    use crate::shell::games::SideState;
    for f1_25_busy in [false, true] {
        assert_eq!(
            lobby_start(true, Some(SideState::Ready), f1_25_busy),
            Some(Start::Side)
        );
        for manager in [
            None,
            Some(SideState::Detecting),
            Some(SideState::NotFound),
            Some(SideState::NoCore),
            Some(SideState::Starting),
            Some(SideState::Running),
            Some(SideState::Stopping),
        ] {
            assert_eq!(
                lobby_start(true, manager, f1_25_busy),
                None,
                "{manager:?}: never F1 25 for an F1 Manager 2024 room"
            );
        }
    }
    for manager in [None, Some(SideState::Ready), Some(SideState::Running)] {
        assert_eq!(lobby_start(false, manager, false), Some(Start::F1_25));
        assert_eq!(lobby_start(false, manager, true), None);
    }
}

#[test]
fn the_lobby_box_shows_all_ten_players_of_an_f1_manager_room() {
    use super::dock::lobby_faces;
    for members in 1..=10 {
        assert_eq!(lobby_faces(true, members), members);
    }
    assert_eq!(lobby_faces(false, 2), 2, "a co-op career");
    assert_eq!(lobby_faces(false, 4), 4);
    assert_eq!(lobby_faces(false, 12), 3, "the rest are counted");
}
