//! Made-up social data for debug builds run with `SWOFTY_SOCIAL_MOCK=1`: friends in every state, requests, a two
//! day conversation, notifications of every kind, profiles, addon comments and reports, all relative
//! to `now` (unix seconds) so every screen can be shown without a server.

use serde_json::json;

use super::client::{Muted, SocialError};
use crate::online::server::sign_in::{Ban, Ends};

use super::{
    Activity, ActivityKind, Badge, Comment, Comments, CoopCareer, DmPage, Event, Friend, FriendRequest,
    Friends, Friendship, Me, Message, Notification, NotificationKind, Notifications, PlayedKind, Presence,
    Privacy, Profile, ProfileStats, RecentPlayer, Report, ReportTarget, Reports, RoomRef, SharedCareers,
    Status, Unread, UserCard,
};

/// The signed-in player in mock mode.
pub const ME: &str = "100000000000000001";
/// The friend whose conversation is long.
pub const JORDI: &str = "100000000000000002";
/// Someone who is no one's friend.
pub const STRANGER: &str = "100000000000000019";
/// The banner picture of the friend with a Discord banner.
const BANNER: &str = "https://cdn.swofty.net/media/swofty.f1-broadcast-overlay/1210503d7708c6e2f6fc3e393130dcd7b25c72f6f6c07a97b3f6fe615f297360.jpg";
const LENA: &str = "100000000000000006";

const MIN: i64 = 60;
const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;

struct Person {
    id: &'static str,
    handle: &'static str,
    name: &'static str,
    accent: &'static str,
}

const PEOPLE: [Person; 19] = [
    person(ME, "swofty", "Swofty", "#8b7fd6"),
    person(JORDI, "jordi", "Jordi", "#4fd1b4"),
    person("100000000000000003", "ashton_r", "Ashton", "#f4b942"),
    person("100000000000000004", "miacodes", "Mia", "#e64980"),
    person("100000000000000005", "kenji", "Kenji", "#7ba6ff"),
    person("100000000000000006", "lena_f1", "Lena", "#6bcf86"),
    person("100000000000000007", "tommaso23", "Tommaso", "#ff8a3d"),
    person("100000000000000008", "priya", "Priya", "#f27b6b"),
    person("100000000000000009", "oscar_p", "Oscar", "#7ba6ff"),
    person("100000000000000010", "felixr", "Felix", "#4fd1b4"),
    person("100000000000000011", "nyx", "Nyx", "#8b7fd6"),
    person("100000000000000012", "samwise", "Sam", "#f4b942"),
    person("100000000000000013", "dani_m", "Dani", "#e64980"),
    person("100000000000000014", "rafa", "Rafa", "#6bcf86"),
    person("100000000000000015", "carlos55", "Carlos", "#ff8a3d"),
    person("100000000000000016", "hana_k", "Hana", "#7ba6ff"),
    person("100000000000000017", "theo", "Theo", "#4fd1b4"),
    person("100000000000000018", "lap_spammer", "Free Coins", "#f27b6b"),
    person(STRANGER, "apex_hunter", "Apex Hunter", "#ff8a3d"),
];

const fn person(id: &'static str, handle: &'static str, name: &'static str, accent: &'static str) -> Person {
    Person {
        id,
        handle,
        name,
        accent,
    }
}

fn find(id: &str) -> Option<&'static Person> {
    PEOPLE.iter().find(|p| p.id == id || p.handle == id)
}

fn card_of(p: &Person) -> UserCard {
    let badges = match p.handle {
        "swofty" => vec![Badge::Staff, Badge::Creator],
        "jordi" => vec![Badge::Supporter],
        "ashton_r" => vec![Badge::Creator],
        _ => Vec::new(),
    };
    let (banner_url, banner_color) = match p.handle {
        "jordi" => (Some(BANNER.into()), Some("#2b6b5e".into())),
        "ashton_r" => (None, Some("#b8862b".into())),
        _ => (None, None),
    };
    UserCard {
        id: p.id.into(),
        handle: p.handle.into(),
        name: p.name.into(),
        avatar: None,
        accent: Some(p.accent.into()),
        badges,
        presence: None,
        role: None,
        banner_url,
        banner_color,
    }
}

/// The user card of `id` (an id or a handle), without presence.
pub fn card(id: &str) -> Option<UserCard> {
    find(id).map(card_of)
}

fn with(id: &str, status: Status, activity: Option<Activity>, since: i64) -> UserCard {
    let mut card = card(id).unwrap_or_default();
    card.presence = Some(Presence {
        status,
        activity,
        since,
    });
    card
}

fn doing(kind: ActivityKind, text: &str, room: Option<RoomRef>) -> Option<Activity> {
    Some(Activity {
        kind,
        text: text.into(),
        room,
        game: None,
        addon: None,
    })
}

/// Playing `game` (a game id), as a launcher that names the game reports it.
fn playing_in(game: &str, text: &str) -> Option<Activity> {
    Some(Activity {
        game: Some(game.into()),
        ..doing(ActivityKind::Playing, text, None)?
    })
}

fn race_room(code: &str, members: u32, seats: u32) -> RoomRef {
    RoomRef {
        code: Some(code.into()),
        mode: "race".into(),
        host: Some("Jordi".into()),
        members,
        seats,
        joinable: true,
        game: None,
    }
}

/// Everyone's presence and the friend list: online, away, do not disturb, in a room, in a career, in F1 25 and in
/// Overcooked 2 (from launchers that name the game and from older ones that don't), offline.
pub fn friends(now: i64) -> Friends {
    let at = |ago: i64| now - ago;
    let friend = |card: UserCard, since_days: i64, unread: u32, last: Option<i64>| Friend {
        user: card,
        since: now - since_days * DAY,
        unread,
        last_message_at: last,
    };
    let offline = [
        ("100000000000000007", 2 * HOUR),
        ("100000000000000010", 3 * DAY),
        ("100000000000000011", 40 * MIN),
        ("100000000000000012", 9 * DAY),
        ("100000000000000013", 14 * HOUR),
        ("100000000000000014", 31 * DAY),
    ];
    let mut list = vec![
        friend(
            with(
                JORDI,
                Status::Online,
                doing(
                    ActivityKind::Room,
                    "In a race room · 6/10",
                    Some(race_room("F1-ABC123", 6, 10)),
                ),
                at(25 * MIN),
            ),
            120,
            2,
            Some(at(3 * MIN) * 1000),
        ),
        friend(
            with(
                "100000000000000003",
                Status::Online,
                doing(ActivityKind::TimeTrial, "In F1 25 · Time Trial", None),
                at(50 * MIN),
            ),
            80,
            0,
            Some(at(DAY) * 1000),
        ),
        friend(
            with(
                "100000000000000006",
                Status::Online,
                doing(
                    ActivityKind::Coop,
                    "In a Co-op career",
                    Some(RoomRef {
                        mode: "coop".into(),
                        members: 2,
                        seats: 2,
                        ..Default::default()
                    }),
                ),
                at(2 * HOUR),
            ),
            40,
            1,
            Some(at(2 * HOUR) * 1000),
        ),
        friend(
            with(
                "100000000000000004",
                Status::Away,
                doing(ActivityKind::Launcher, "In the launcher", None),
                at(18 * MIN),
            ),
            60,
            0,
            None,
        ),
        friend(
            with(
                "100000000000000005",
                Status::Dnd,
                playing_in("f1_25", "In F1 25"),
                at(HOUR),
            ),
            20,
            0,
            None,
        ),
        friend(
            with(
                "100000000000000008",
                Status::Online,
                playing_in("overcooked_2", "In Overcooked 2"),
                at(35 * MIN),
            ),
            50,
            0,
            Some(at(4 * HOUR) * 1000),
        ),
        friend(
            with(
                "100000000000000009",
                Status::Online,
                playing_in("overcooked_2", "In Overcooked 2"),
                at(12 * MIN),
            ),
            25,
            0,
            None,
        ),
    ];
    list.extend(
        offline
            .iter()
            .map(|(id, ago)| friend(with(id, Status::Offline, None, at(*ago)), 30, 0, None)),
    );
    let request = |id: &str, n: &str, ago: i64| FriendRequest {
        id: n.into(),
        user: card(id).unwrap_or_default(),
        at: now - ago,
    };
    Friends {
        friends: list,
        incoming: vec![
            request("100000000000000015", "r_mock_1", 12 * MIN),
            request("100000000000000016", "r_mock_2", 5 * HOUR),
        ],
        outgoing: vec![request("100000000000000017", "r_mock_3", DAY)],
        blocked: vec![card("100000000000000018").unwrap_or_default()],
    }
}

/// The signed-in player's own profile and unread counts.
pub fn me(now: i64) -> Me {
    let mut profile = profile_of(ME, now);
    profile.friendship = Friendship::Me;
    profile.privacy = Some(Privacy::default());
    profile.status = Some(Status::Online);
    profile.user.presence = Some(Presence {
        status: Status::Online,
        activity: doing(ActivityKind::Launcher, "In the launcher", None),
        since: now - HOUR,
    });
    Me {
        features: Vec::new(),
        profile,
        unread: Unread {
            messages: 3,
            notifications: 5,
            requests: 2,
        },
    }
}

fn profile_of(id: &str, now: i64) -> Profile {
    let user = friends(now)
        .friends
        .into_iter()
        .find(|f| f.user.id == id || f.user.handle == id)
        .map(|f| f.user)
        .or_else(|| card(id))
        .unwrap_or_default();
    let (bio, team, country) = match user.handle.as_str() {
        "swofty" => ("Building the launcher.", Some("mclaren"), Some("AU")),
        "jordi" => (
            "Wet races only. League stewarding on Sundays.",
            Some("ferrari"),
            Some("ES"),
        ),
        "ashton_r" => ("Time Trial nerd. Makes liveries.", Some("williams"), Some("GB")),
        "miacodes" => ("", Some("mercedes"), Some("DE")),
        _ => ("", None, None),
    };
    Profile {
        bio: bio.into(),
        team: team.map(Into::into),
        country: country.map(Into::into),
        member_since: now - 400 * DAY,
        showcase: match user.handle.as_str() {
            "swofty" => vec![
                "swofty.f1-1990".into(),
                "swofty.swofty-seasons-progressive".into(),
                "swofty.my-team-existing".into(),
                "swofty.career-editor".into(),
            ],
            "jordi" => vec!["swofty.f1-1990".into()],
            _ => Vec::new(),
        },
        published: match user.handle.as_str() {
            "swofty" => vec![
                "swofty.f1-1990".into(),
                "swofty.swofty-seasons-progressive".into(),
            ],
            _ => Vec::new(),
        },
        stats: ProfileStats {
            friends: 14,
            comments: 31,
        },
        friendship: match user.handle.as_str() {
            "carlos55" | "hana_k" => Friendship::Incoming,
            "theo" => Friendship::Outgoing,
            "lap_spammer" => Friendship::Blocked,
            _ if user.presence.is_some() => Friendship::Friends,
            _ => Friendship::None,
        },
        request_id: match user.handle.as_str() {
            "carlos55" => Some("r_mock_1".into()),
            "hana_k" => Some("r_mock_2".into()),
            "theo" => Some("r_mock_3".into()),
            _ => None,
        },
        mutual: 3,
        coop: match user.handle.as_str() {
            "jordi" => coop_careers(now, false).into_iter().take(2).collect(),
            "swofty" => coop_careers(now, true),
            _ => Vec::new(),
        },
        multiplayer: match user.handle.as_str() {
            "jordi" | "swofty" => [(
                "f1_manager_24".to_owned(),
                SharedCareers {
                    careers: 2,
                    hosted: 1,
                    players: 3,
                    last_played_at: Some((now - DAY) * 1000),
                },
            )]
            .into(),
            _ => Default::default(),
        },
        privacy: None,
        status: None,
        user,
    }
}

/// The Co-op careers the signed-in player plays: two with Jordi, one with Lena. `own` names each partner, as only
/// the player's own profile does.
fn coop_careers(now: i64, own: bool) -> Vec<CoopCareer> {
    let career = |id: &str, kind: &str, name: &str, season: u32, partner: &str, ago: i64| CoopCareer {
        career_id: id.into(),
        kind: kind.into(),
        name: name.into(),
        season: Some(season),
        last_played_at: (now - ago) * 1000,
        partner: own.then(|| card(partner)).flatten(),
        ..Default::default()
    };
    vec![
        CoopCareer {
            addons: Some(7),
            ..career("4127", "progressive", "Progressive", 2012, JORDI, 2 * DAY)
        },
        CoopCareer {
            addons: Some(3),
            ..career("4188", "f1_2026", "F1 2026", 2026, JORDI, 6 * DAY)
        },
        career("3920", "standard_2025", "Standard 2025", 2025, LENA, 19 * DAY),
    ]
}

/// Anyone's profile by id or handle; the signed-in player's is [`me`].
pub fn profile(id: &str, now: i64) -> Option<Profile> {
    if id == ME || id == "swofty" {
        return Some(me(now).profile);
    }
    find(id).map(|_| profile_of(id, now))
}

/// People matching `query` the way the server's search does: handle prefix first, then name contains.
/// People who aren't friends and haven't asked: found by search, met in rooms.
fn strangers() -> [UserCard; 3] {
    let stranger = |id: &str, handle: &str, name: &str| UserCard {
        id: id.into(),
        handle: handle.into(),
        name: name.into(),
        accent: Some("#7ba6ff".into()),
        ..Default::default()
    };
    [
        stranger("200000000000000001", "jordan_gp", "Jordan"),
        stranger("200000000000000002", "joaquin", "Joaquín"),
        stranger("200000000000000003", "max_attack", "Max"),
    ]
}

pub fn search(query: &str) -> Vec<UserCard> {
    let q = query.trim().trim_start_matches('@').to_lowercase();
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let mut pool: Vec<UserCard> = PEOPLE
        .iter()
        .filter(|p| p.id != ME && p.handle != "lap_spammer")
        .map(card_of)
        .collect();
    pool.extend(strangers());
    let mut hits: Vec<UserCard> = pool
        .iter()
        .filter(|u| u.handle.starts_with(&q))
        .cloned()
        .collect();
    hits.extend(
        pool.iter()
            .filter(|u| !u.handle.starts_with(&q) && u.name.to_lowercase().contains(&q))
            .cloned(),
    );
    hits.truncate(20);
    hits
}

const JORDI_LINES: [(bool, i64, &str); 25] = [
    (false, 0, "you around tonight? league practice at 8"),
    (true, 1, "yeah should be, which track?"),
    (false, 2, "Spa, full wet like last week"),
    (false, 2, "bring the 1990 car, the rain tyres are hilarious"),
    (true, 9, "ha ok"),
    (true, 9, "did the update fix the pit lane thing for you?"),
    (false, 15, "mostly. ai still dives in on lap 1 sometimes"),
    (false, 16, "clip here: https://youtu.be/dQw4w9WgXcQ"),
    (true, 40, "that's the lap-1 AI table, I'll look at it"),
    (true, 41, "thanks for the clip"),
    (false, 95, "np. also are you doing the co-op thing with Lena?"),
    (true, 96, "trying to, her career keeps asking for the 2008 addons"),
    (false, 97, "she needs Progressive 0.12.4 I think"),
    (true, 98, "yep that was it"),
    (false, 300, "gg tonight 🏁"),
    (true, 301, "gg! that last chicane was rough"),
    (false, 1300, "morning, room's up whenever you want"),
    (false, 1301, "F1-ABC123, 6 of us so far"),
    (true, 1330, "give me 10 min"),
    (true, 1331, "need to finish a build"),
    (false, 1335, "no rush"),
    (false, 1336, "we're doing quali first anyway"),
    (true, 1388, "omw"),
    (false, 1390, "see you on track"),
    (false, 1391, "bring snacks"),
];

/// Messages with `user_id`, oldest first: a long two-day talk with Jordi, a few lines with the others.
pub fn conversation(user_id: &str, now: i64) -> DmPage {
    let ms = |at: i64| at * 1000;
    let start = now - 1395 * MIN;
    let lines: Vec<(bool, i64, &str)> = match user_id {
        JORDI => JORDI_LINES.to_vec(),
        "100000000000000003" => vec![
            (false, 1300, "new Monza record, 1:19.402"),
            (true, 1310, "show off"),
            (false, 1311, "ghost is on the board if you want it"),
        ],
        "100000000000000006" => vec![
            (true, 1200, "ready for round 3?"),
            (false, 1270, "after lunch!"),
            (false, 1271, REMOVED),
        ],
        _ => Vec::new(),
    };
    let messages: Vec<Message> = lines
        .iter()
        .enumerate()
        .map(|(i, (mine, minute, body))| Message {
            id: format!("m_{user_id}_{i:03}"),
            from: if *mine { ME.into() } else { user_id.into() },
            body: (*body).into(),
            at: ms(start + minute * MIN) + i as i64,
            nonce: None,
            removed: *body == REMOVED,
        })
        .collect();
    let read_up_to = messages.iter().rev().find(|m| m.from == ME).map(|m| m.id.clone());
    DmPage {
        messages,
        more: user_id == JORDI,
        read_up_to,
    }
}

/// The people the player was in rooms with, newest first: strangers, one asked already, one who asked, friends.
pub fn recent(now: i64) -> Vec<RecentPlayer> {
    let people = [
        (
            "200000000000000001",
            25 * MIN,
            "Monza sprint night",
            PlayedKind::Race,
            Friendship::None,
        ),
        (
            "200000000000000003",
            2 * HOUR,
            "Monza sprint night",
            PlayedKind::Race,
            Friendship::None,
        ),
        (
            "theo",
            5 * HOUR,
            "Theo's 1990 career",
            PlayedKind::Coop,
            Friendship::Outgoing,
        ),
        (
            JORDI,
            7 * HOUR,
            "Swofty League R3",
            PlayedKind::Race,
            Friendship::Friends,
        ),
        (
            "carlos55",
            26 * HOUR,
            "Swofty League R3",
            PlayedKind::Race,
            Friendship::Incoming,
        ),
        (
            "200000000000000002",
            30 * HOUR,
            "Joaquín's 2008 career",
            PlayedKind::Coop,
            Friendship::None,
        ),
        (
            "ashton_r",
            4 * DAY,
            "Wet Spa practice",
            PlayedKind::Race,
            Friendship::Friends,
        ),
    ];
    people
        .into_iter()
        .filter_map(|(who, ago, room, kind, friendship)| {
            let user = card(who).or_else(|| strangers().into_iter().find(|u| u.id == who))?;
            Some(RecentPlayer {
                user,
                last_at: (now - ago) * 1000,
                room_name: room.into(),
                kind,
                friendship,
                game: None,
            })
        })
        .collect()
}

/// The sentence the server answers a screened message with.
pub const BLOCKED: &str = "This breaks the community rules (slurs or threats), so it wasn't sent.";

/// The body the server puts in place of a message staff removed.
pub const REMOVED: &str = "Message removed by staff";

/// Sends a message in mock mode: one with `BLOCKME` in it is screened out the way the server blocks a slur or a
/// threat, one with `MUTEME` meets a day-long speaking ban; any other comes back as stored.
pub fn send_dm(user_id: &str, body: &str, nonce: &str, now_ms: i64) -> Result<Message, SocialError> {
    if body.contains("BLOCKME") {
        return Err(SocialError::Blocked(BLOCKED.into()));
    }
    if body.contains("MUTEME") {
        return Err(SocialError::Muted(mute(now_ms / 1000)));
    }
    Ok(Message {
        id: format!("m_{user_id}_s{now_ms}"),
        from: ME.into(),
        body: body.into(),
        at: now_ms,
        nonce: Some(nonce.into()),
        removed: false,
    })
}

/// The day-long speaking ban that text with `MUTEME` in it meets in mock mode.
pub fn mute(now: i64) -> Muted {
    Muted {
        message: "You can't post until tomorrow.".into(),
        until: Ends::At(now + DAY),
    }
}

/// The ban a mock session run with `SWOFTY_SOCIAL_MOCK=banned` meets: a week long, given an hour ago.
pub fn ban(now: i64) -> Ban {
    Ban {
        reason: "Slurs in room chat".into(),
        by: Some("Swofty".into()),
        at: u64::try_from(now - HOUR).ok(),
        until: Ends::At(now + 7 * DAY),
    }
}

/// What arrives a few seconds into a mock session, as the events poll would bring it: a message from Ashton, staff
/// removing Jordi's last message, and Priya asking to play Overcooked 2.
pub fn arriving(now: i64) -> Vec<Event> {
    let ashton = "100000000000000003";
    let friend = |id: &str| {
        friends(now)
            .friends
            .into_iter()
            .find(|f| f.user.id == id)
            .map(|f| f.user)
            .unwrap_or_default()
    };
    let mut events = vec![Event::Dm {
        message: Message {
            id: format!("m_{ashton}_live"),
            from: ashton.into(),
            body: "you around for a Monza TT battle later?".into(),
            at: now * 1000,
            nonce: None,
            removed: false,
        },
        user: friend(ashton),
    }];
    if let Some(last) = conversation(JORDI, now).messages.pop() {
        events.push(Event::Dm {
            message: Message {
                body: REMOVED.into(),
                removed: true,
                ..last
            },
            user: friend(JORDI),
        });
    }
    events.push(Event::Notification {
        notification: Notification {
            id: "n_mock_9".into(),
            kind: NotificationKind::GameInvite,
            at: now,
            read: false,
            actor: card("priya"),
            data: game_invite(now),
        },
        unread: notifications(now).unread,
    });
    events
}

/// What Priya's invite to play Overcooked 2 carries.
fn game_invite(now: i64) -> serde_json::Value {
    json!({"invite_id": "i_mock_3", "game": "overcooked_2", "expires_at": now + 6 * MIN})
}

/// One notification of every kind, newest first.
pub fn notifications(now: i64) -> Notifications {
    let n =
        |id: &str, kind: NotificationKind, ago: i64, read: bool, actor: Option<&str>, data| Notification {
            id: id.into(),
            kind,
            at: now - ago,
            read,
            actor: actor.and_then(card),
            data,
        };
    let items = vec![
        n(
            "n_mock_1",
            NotificationKind::RoomInvite,
            2 * MIN,
            false,
            Some(JORDI),
            json!({
                "invite_id": "i_mock_1",
                "room": {"code": "F1-ABC123", "mode": "race", "host": "Jordi", "members": 6, "seats": 10},
                "expires_at": now + 8 * MIN,
            }),
        ),
        n(
            "n_mock_9",
            NotificationKind::GameInvite,
            4 * MIN,
            false,
            Some("priya"),
            game_invite(now),
        ),
        n(
            "n_mock_11",
            NotificationKind::CopublishInvite,
            8 * MIN,
            false,
            Some(JORDI),
            json!({
                "invite_id": "p_mock_1",
                "addon": "swofty.f1-1990",
                "addon_name": "F1 1990",
                "game": "f1_25",
                "expires_at": now + 14 * DAY,
                "open": true,
            }),
        ),
        n(
            "n_mock_12",
            NotificationKind::GroupInvite,
            10 * MIN,
            false,
            Some(JORDI),
            json!({
                "invite_id": "g_mock_1",
                "group": "group:0123456789abcdef01234567",
                "group_name": "Venturi Studios",
                "expires_at": now + 14 * DAY,
                "open": true,
            }),
        ),
        n(
            "n_mock_2",
            NotificationKind::FriendRequest,
            12 * MIN,
            false,
            Some("carlos55"),
            json!({"request_id": "r_mock_1"}),
        ),
        n(
            "n_mock_10",
            NotificationKind::CommentOnAddon,
            20 * MIN,
            false,
            Some(JORDI),
            json!({
                "addon": "twilight.f1m-bahrain-reverse",
                "addon_name": "Bahrain Reverse",
                "game": "f1_manager_24",
                "comment_id": "k_mock_3",
                "excerpt": "Wet races with this are something else 🌧️",
            }),
        ),
        n(
            "n_mock_3",
            NotificationKind::CommentOnAddon,
            40 * MIN,
            false,
            Some("ashton_r"),
            json!({
                "addon": "swofty.f1-1990",
                "addon_name": "F1 1990",
                "game": "f1_25",
                "comment_id": "k_mock_1",
                "excerpt": "The Phoenix finally handles like it should. Great update!",
            }),
        ),
        n(
            "n_mock_4",
            NotificationKind::CommentReply,
            2 * HOUR,
            false,
            Some("miacodes"),
            json!({
                "addon": "swofty.swofty-seasons-progressive",
                "addon_name": "Progressive Career",
                "game": "f1_25",
                "comment_id": "k_mock_9",
                "parent_id": "k_mock_8",
                "excerpt": "Same here, 0.12.4 fixed it for me.",
            }),
        ),
        n(
            "n_mock_5",
            NotificationKind::FriendAccepted,
            5 * HOUR,
            false,
            Some("miacodes"),
            json!({}),
        ),
        n(
            "n_mock_6",
            NotificationKind::CommentPinned,
            DAY,
            true,
            Some("ashton_r"),
            json!({"addon": "swofty.f1-1990", "addon_name": "F1 1990", "game": "f1_25", "comment_id": "k_mock_2"}),
        ),
        n(
            "n_mock_7",
            NotificationKind::RoomInvite,
            DAY + HOUR,
            true,
            Some("lena_f1"),
            json!({
                "invite_id": "i_mock_2",
                "room": {"code": "F1-XYZ789", "mode": "coop", "host": "Lena", "members": 1, "seats": 2},
                "expires_at": now - DAY,
            }),
        ),
        n(
            "n_mock_8",
            NotificationKind::System,
            2 * DAY,
            true,
            None,
            json!({"title": "Friends are here", "body": "Add friends, chat and invite them to rooms."}),
        ),
    ];
    Notifications {
        unread: items.iter().filter(|i| !i.read).count() as u32,
        items,
    }
}

fn comment(id: &str, addon: &str, who: &str, body: &str, at: i64, likes: u32) -> Comment {
    Comment {
        id: id.into(),
        addon: addon.into(),
        author: card(who).unwrap_or_default(),
        body: body.into(),
        at,
        likes,
        ..Default::default()
    }
}

/// A comment thread for any addon: ten comments, replies, a pinned one by the author and a removed one.
pub fn comments(addon: &str, now: i64) -> Comments {
    let c = |n: u32, who: &str, body: &str, ago: i64, likes: u32| {
        comment(&format!("k_mock_{n}"), addon, who, body, now - ago, likes)
    };
    let mut pinned = c(
        2,
        "swofty",
        "Thanks for all the reports! 0.1.26 fixes the long-race AI crash. Post here if you still see it.",
        DAY,
        41,
    );
    pinned.pinned = true;
    pinned.author.role = Some("publisher".into());
    let mut first = c(
        1,
        "ashton_r",
        "The Phoenix finally handles like it should. Great update!",
        40 * MIN,
        12,
    );
    first.replies = 5;
    first.first_replies = vec![
        c(11, "jordi", "Agreed, Monaco is so much fun now.", 30 * MIN, 3),
        c(
            12,
            "miacodes",
            "Does it work with the 2008 season too?",
            20 * MIN,
            1,
        ),
        {
            let mut r = c(
                13,
                "swofty",
                "It does, both are on the same base car.",
                10 * MIN,
                6,
            );
            r.author.role = Some("publisher".into());
            r
        },
    ];
    for r in &mut first.first_replies {
        r.parent = Some(first.id.clone());
    }
    let mut removed = c(5, "lap_spammer", "", 3 * HOUR, 0);
    removed.deleted = true;
    removed.replies = 1;
    removed.first_replies = vec![{
        let mut r = c(51, "kenji", "Reported.", 3 * HOUR - 5 * MIN, 2);
        r.parent = Some(removed.id.clone());
        r
    }];
    let mut staff = c(
        7,
        "kenji",
        "If the game crashes on the first lap, check that no other AI tables addon is on.",
        5 * HOUR,
        9,
    );
    staff.author.role = Some("staff".into());
    staff.edited_at = Some(now - 4 * HOUR);
    let mut comments = vec![
        first,
        c(
            3,
            "jordi",
            "Wet races with this are something else 🌧️",
            90 * MIN,
            8,
        ),
        c(4, "lena_f1", "Any chance of the 1991 cars next?", 2 * HOUR, 15),
        removed,
        c(
            6,
            "tommaso23",
            "Installed it through the launcher, worked first time.",
            4 * HOUR,
            4,
        ),
        staff,
        c(8, "priya", "The commentary lines are a nice touch.", 7 * HOUR, 2),
        c(
            9,
            "oscar_p",
            "Is there a way to turn off the classic HUD?",
            10 * HOUR,
            1,
        ),
        c(
            10,
            "felixr",
            "Best addon on the launcher, no contest.",
            2 * DAY,
            22,
        ),
    ];
    for c in &mut comments {
        c.liked = c.likes > 10;
    }
    Comments {
        count: 16,
        next: Some("cursor_mock_2".into()),
        pinned: Some(pinned),
        comments,
    }
}

/// Open and closed reports for the moderation page.
pub fn reports(now: i64) -> Reports {
    let report = |id: &str, kind: &str, who: &str, text: &str, reason: &str, ago: i64, closed: bool| Report {
        id: id.into(),
        at: now - ago,
        reporter: card("kenji"),
        target: ReportTarget {
            kind: kind.into(),
            id: format!("{id}_target"),
            user: card(who),
            text: text.into(),
            addon: (kind == "comment").then(|| "swofty.f1-1990".into()),
        },
        reason: reason.into(),
        note: if closed {
            String::new()
        } else {
            "Posted the same thing in three rooms.".into()
        },
        state: if closed { "closed" } else { "open" }.into(),
        action: closed.then(|| "dismiss".into()),
        closed_by: closed.then(|| card("swofty")).flatten(),
    };
    Reports {
        reports: vec![
            report(
                "rep_mock_1",
                "room_message",
                "lap_spammer",
                "free coins at totally-legit.example",
                "spam",
                20 * MIN,
                false,
            ),
            report(
                "rep_mock_2",
                "comment",
                "lap_spammer",
                "click here for free laps",
                "spam",
                3 * HOUR,
                false,
            ),
            report("rep_mock_3", "user", "oscar_p", "", "other", 2 * DAY, true),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_765_500_000;

    #[test]
    fn recent_players_mix_kinds_and_friendships_newest_first() {
        let players = recent(NOW);
        assert_eq!(players.len(), 7);
        assert!(players.windows(2).all(|w| w[0].last_at > w[1].last_at));
        assert!(
            players
                .iter()
                .all(|p| !p.user.id.is_empty() && !p.user.handle.is_empty())
        );
        let kinds: std::collections::HashSet<PlayedKind> = players.iter().map(|p| p.kind).collect();
        assert_eq!(kinds.len(), 2);
        let outgoing = players.iter().find(|p| p.friendship == Friendship::Outgoing);
        let asked = friends(NOW).outgoing;
        assert!(outgoing.is_some_and(|p| asked.iter().any(|r| r.user.id == p.user.id)));
    }

    #[test]
    fn a_mock_send_is_blocked_only_with_the_marker() {
        let sent = send_dm(JORDI, "gg", "n1", 5_000).unwrap();
        assert_eq!((sent.from.as_str(), sent.nonce.as_deref()), (ME, Some("n1")));
        assert!(sent.id > conversation(JORDI, NOW).messages.last().unwrap().id);
        assert_eq!(
            send_dm(JORDI, "you BLOCKME", "n2", 5_000),
            Err(SocialError::Blocked(BLOCKED.into()))
        );
        let Err(SocialError::Muted(muted)) = send_dm(JORDI, "MUTEME", "n3", 5_000) else {
            panic!("expected a mute");
        };
        assert_eq!(muted.until, Ends::At(5 + DAY));
        assert!(muted.lasts(5) && !muted.lasts(5 + DAY));
        assert!(!Muted::default().lasts(5), "an unsaid end never keeps a box shut");
        assert!(
            Muted {
                until: Ends::Never,
                ..Muted::default()
            }
            .lasts(i64::MAX)
        );
    }

    #[test]
    fn staff_removals_keep_the_message_and_swap_its_text() {
        let lena = conversation(LENA, NOW);
        let removed: Vec<&Message> = lena.messages.iter().filter(|m| m.removed).collect();
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].body, REMOVED);
        let last = conversation(JORDI, NOW).messages.pop().unwrap();
        let swapped = arriving(NOW).into_iter().find_map(|e| match e {
            Event::Dm { message, .. } if message.removed => Some(message),
            _ => None,
        });
        assert!(swapped.is_some_and(|m| m.id == last.id && m.at == last.at && m.body == REMOVED));
        assert!(!ban(NOW).until.passed(NOW));
    }

    #[test]
    fn the_live_message_comes_from_a_friend_after_the_conversation() {
        let events = arriving(NOW);
        let Some(Event::Dm { message, user }) = events.first() else {
            panic!("expected a message, got {events:?}");
        };
        assert_eq!(user.id, message.from);
        assert!(friends(NOW).friends.iter().any(|f| f.user.id == user.id));
        let last = conversation(&user.id, NOW).messages.last().map(|m| m.id.clone());
        assert!(last.is_some_and(|id| id < message.id));
    }

    #[test]
    fn the_mock_has_every_state_the_screens_show() {
        let f = friends(NOW);
        let status = |s: Status| {
            f.friends
                .iter()
                .filter(|x| x.user.presence.as_ref().is_some_and(|p| p.status == s))
                .count()
        };
        assert!(status(Status::Online) >= 3 && status(Status::Away) == 1 && status(Status::Dnd) == 1);
        assert!(status(Status::Offline) >= 5);
        assert_eq!((f.incoming.len(), f.outgoing.len(), f.blocked.len()), (2, 1, 1));
        let jordi = conversation(JORDI, NOW);
        assert_eq!(jordi.messages.len(), 25);
        assert!(
            jordi
                .messages
                .windows(2)
                .all(|w| w[0].id < w[1].id && w[0].at < w[1].at)
        );
        let kinds: std::collections::HashSet<_> = notifications(NOW).items.iter().map(|n| n.kind).collect();
        assert_eq!(kinds.len(), 10);
        let in_game = |game: &str| {
            f.friends
                .iter()
                .filter(|x| {
                    x.user
                        .presence
                        .as_ref()
                        .and_then(|p| p.activity.as_ref())
                        .is_some_and(|a| a.game.as_deref() == Some(game))
                })
                .count()
        };
        assert_eq!((in_game("overcooked_2"), in_game("f1_25")), (2, 1));
        assert!(arriving(NOW).iter().any(|e| matches!(
            e,
            Event::Notification { notification, .. } if notification.kind == NotificationKind::GameInvite
        )));
        assert_eq!(me(NOW).profile.friendship, Friendship::Me);
        let own = me(NOW).profile.coop;
        assert_eq!(own.len(), 3);
        assert!(own.iter().all(|c| c.partner.is_some()));
        let shared = profile(JORDI, NOW).unwrap().coop;
        assert_eq!(shared.len(), 2);
        assert!(shared.iter().all(|c| c.partner.is_none()));
        let stranger = profile(STRANGER, NOW).unwrap();
        assert_eq!(stranger.friendship, Friendship::None);
        assert!(stranger.coop.is_empty());
        assert!(card(JORDI).unwrap().banner_url.is_some());
        assert!(comments("any.addon", NOW).pinned.is_some());
    }

    #[test]
    fn search_puts_handle_prefixes_first_and_needs_two_characters() {
        assert!(search("j").is_empty());
        let hits: Vec<String> = search("@jo").into_iter().map(|u| u.handle).collect();
        assert_eq!(hits[..3], ["jordi", "jordan_gp", "joaquin"]);
        assert!(search("free").is_empty(), "blocked people are left out");
    }
}
