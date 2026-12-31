use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use swofty_addon::launcher::LauncherUser;
use swofty_addon::social::{ApiError, ErrorCode};

use super::*;
use crate::social::{Activity, Presence, RoomRef};
use swofty_addon::helper::HostCall;

const ME: &str = "111111111111111111";
const FRIEND: &str = "222222222222222222";

#[derive(Default)]
struct Fake {
    snapshot: Mutex<Snapshot>,
    on: Mutex<bool>,
    listed: Mutex<Option<bool>>,
    sent: Mutex<Vec<String>>,
}

impl Social for Fake {
    fn snapshot(&self) -> Arc<Snapshot> {
        Arc::new(self.snapshot.lock().unwrap().clone())
    }
    fn listing(&self, _: &str) -> Option<bool> {
        *self.listed.lock().unwrap()
    }
    fn friends_allowed(&self, _: &str) -> bool {
        *self.on.lock().unwrap()
    }
    fn asked(&self, _: &str) {}
    fn send_invite(&self, to: &str, _: &str, _: &str, _: &str, _: &str) -> Result<String, ApiError> {
        self.sent.lock().unwrap().push(to.into());
        Ok("inv1".into())
    }
    fn answer_invite(&self, _: &str, _: bool) {}
    fn open(&self, _: Page, _: Option<String>) {}
}

fn card(id: &str, name: &str) -> UserCard {
    UserCard {
        id: id.into(),
        name: name.into(),
        handle: name.to_lowercase(),
        avatar: Some(format!("https://cdn.discordapp.com/avatars/{id}/a.png")),
        presence: Some(Presence {
            status: Status::Online,
            activity: Some(Activity {
                text: "In F1 25".into(),
                addon: Some(AddonActivity {
                    id: "you.mine".into(),
                    text: "Lobby".into(),
                    join: Some("secret-join".into()),
                }),
                ..Activity::default()
            }),
            since: 1,
        }),
        ..UserCard::default()
    }
}

fn setup() -> (tempdir::Dir, Arc<Fake>, Arc<Api>) {
    let dir = tempdir::Dir::new();
    let fake = Arc::new(Fake::default());
    *fake.on.lock().unwrap() = true;
    *fake.listed.lock().unwrap() = Some(true);
    *fake.snapshot.lock().unwrap() = Snapshot {
        reach: Reach::Ready,
        user: Some(LauncherUser {
            id: Some(ME.into()),
            name: "Me".into(),
            avatar_url: None,
        }),
        addon_social: true,
        friends: vec![card(FRIEND, "Jordi")],
        invites: vec![Invited {
            id: "i1".into(),
            from: card(FRIEND, "Jordi"),
            addon: "you.mine".into(),
            join: "room".into(),
            text: String::new(),
            at: 0,
            expires_at: None,
        }],
    };
    let api = Arc::new(Api::new(dir.path(), fake.clone()).unwrap());
    (dir, fake, api)
}

mod tempdir {
    use std::path::{Path, PathBuf};

    pub struct Dir(PathBuf);

    impl Dir {
        pub fn new() -> Self {
            let name = super::hex(&super::random().unwrap()[..8]);
            let path = std::env::temp_dir().join(format!("swofty-launcher-api-{name}"));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }
}

fn caller(addon: &'static str, by_player: bool) -> Caller<'static> {
    Caller {
        addon,
        game: "f1_25",
        by_player,
    }
}

fn code(result: Result<Value, ApiError>) -> ErrorCode {
    result.unwrap_err().code
}

#[test]
fn ids_are_per_addon_and_nothing_private_leaves() {
    let (_dir, _, api) = setup();
    let friends = api
        .call(caller("you.other", false), "friends", &json!({}))
        .unwrap();
    let text = friends.to_string();
    assert!(!text.contains(FRIEND) && !text.contains("discord") && !text.contains("secret-join"));
    assert_eq!(friends[0]["id"], api.opaque_id("you.other", FRIEND));
    assert_ne!(
        api.opaque_id("you.other", FRIEND),
        api.opaque_id("you.mine", FRIEND)
    );
    let mine = api
        .call(caller("you.mine", false), "friends", &json!({}))
        .unwrap();
    assert_eq!(mine[0]["presence"]["join"]["data"], "secret-join");
    let invites = api
        .call(caller("you.other", false), "invites", &json!({}))
        .unwrap();
    assert_eq!(invites, json!([]));
}

#[test]
fn the_switch_holds_friend_calls() {
    let (_dir, fake, api) = setup();
    *fake.on.lock().unwrap() = false;
    for method in [
        "friends",
        "player",
        "invite",
        "invites",
        "set_activity",
        "answer_invite",
    ] {
        let result = api.call(caller("you.mine", true), method, &json!({}));
        assert_eq!(code(result), ErrorCode::NotAllowed, "{method}");
    }
    assert!(api.call(caller("you.mine", false), "user", &json!({})).is_ok());
}

#[test]
fn an_addon_from_elsewhere_gets_no_friends_even_with_the_switch_on() {
    let (_dir, fake, api) = setup();
    let set = json!({ "text": "Lobby" });
    api.call(caller("you.mine", true), "set_activity", &set).unwrap();
    assert!(api.activity("f1_25").is_some());
    *fake.listed.lock().unwrap() = Some(false);
    for method in [
        "friends",
        "player",
        "invite",
        "invites",
        "set_activity",
        "answer_invite",
    ] {
        let error = api
            .call(caller("you.mine", true), method, &json!({}))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotAllowed, "{method}");
        assert!(error.message.contains("Addon Browser"), "{}", error.message);
    }
    assert!(api.activity("f1_25").is_none(), "what it set before is gone too");
    for method in ["user", "launcher"] {
        assert!(
            api.call(caller("you.mine", false), method, &json!({})).is_ok(),
            "{method}"
        );
    }
}

#[test]
fn until_the_launcher_has_looked_at_the_files_an_addon_waits() {
    let (_dir, fake, api) = setup();
    *fake.listed.lock().unwrap() = None;
    let error = api
        .call(caller("you.mine", false), "friends", &json!({}))
        .unwrap_err();
    assert_eq!((error.code, error.retry_after), (ErrorCode::Busy, Some(2)));
    assert!(api.activity("f1_25").is_none());
}

#[test]
fn switched_off_for_everyone_no_friend_leaves_and_an_activity_already_set_is_gone() {
    let (_dir, fake, api) = setup();
    let set = json!({ "text": "Lobby" });
    api.call(caller("you.mine", true), "set_activity", &set).unwrap();
    fake.snapshot.lock().unwrap().addon_social = false;
    for (method, params) in [
        ("friends", json!({})),
        ("player", json!({ "id": api.opaque_id("you.mine", FRIEND) })),
        ("set_activity", set),
        ("invites", json!({})),
    ] {
        let result = api.call(caller("you.mine", true), method, &params);
        assert_eq!(code(result), ErrorCode::Unavailable, "{method}");
    }
    assert!(api.activity("f1_25").is_none());
}

#[test]
fn people_the_player_only_met_are_not_in_the_api() {
    let (_dir, _, api) = setup();
    let result = api.call(caller("you.mine", true), "recent_players", &json!({}));
    assert_eq!(code(result), ErrorCode::Unavailable);
    let met = json!({ "id": api.opaque_id("you.mine", "someone met once") });
    assert_eq!(
        code(api.call(caller("you.mine", true), "player", &met)),
        ErrorCode::Refused
    );
    let open = json!({ "page": "profile", "id": met["id"] });
    assert_eq!(
        code(api.call(caller("you.mine", true), "open", &open)),
        ErrorCode::Refused
    );
}

#[test]
fn only_an_unchanged_download_the_browser_lists_is_from_the_browser() {
    use crate::catalog::Feed;
    use crate::games::f1_manager_24::addons::Store;
    let dir = tempdir::Dir::new();
    let (root, game) = (dir.path(), "f1_manager_24");
    let store = Store::new(root);
    let addon = store.addons_dir().join("you.mine");
    std::fs::create_dir_all(&addon).unwrap();
    std::fs::write(addon.join("main.js"), "one").unwrap();
    let sha = "ab".repeat(32);
    let entry = json!({ "version": "1.0.0", "url": "https://example.org/a.zip", "sha256": sha, "size": 3 });
    let listing = |id: &str| {
        let all = json!({ "addons": [{ "id": id, "name": "Mine", "latest": entry, "versions": [entry] }] });
        std::fs::write(store.catalog_path(), all.to_string()).unwrap();
    };
    let listed = || browser::look(root, "you.mine", None, true).unwrap().listed;

    listing("you.mine");
    assert!(!listed(), "a copy put in by hand, under a listed id");
    let read = Feed::game(game, store.catalog_path()).cached().unwrap();
    let version = read[0].versions[0].clone();
    crate::store::replaced::note_listed(root, game, "you.mine", &version, &addon).unwrap();
    assert!(listed());
    std::fs::write(addon.join("main.js"), "two").unwrap();
    assert!(!listed(), "changed since the install");
    std::fs::write(addon.join("main.js"), "one").unwrap();
    assert!(listed());
    listing("someone.else");
    assert!(!listed(), "no longer listed");
    for other in ["not.installed", "../you.mine"] {
        assert!(!browser::look(root, other, None, true).unwrap().listed);
    }

    listing("you.mine");
    assert_eq!(browser::look(root, "you.mine", None, false), None, "a game runs");
    let first = browser::look(root, "you.mine", None, true).unwrap();
    assert!(first.listed);
    let again = browser::look(root, "you.mine", Some(&first), false);
    assert_eq!(
        again.as_ref(),
        Some(&first),
        "nothing changed, so nothing is read"
    );
    listing("someone.else");
    let gone = browser::look(root, "you.mine", Some(&first), false).unwrap();
    assert!(
        !gone.listed,
        "a listing that changed counts without reading the files"
    );
    listing("you.mine");
    std::fs::write(addon.join("main.js"), "longer").unwrap();
    assert_eq!(browser::look(root, "you.mine", Some(&first), false), None);
    let changed = browser::look(root, "you.mine", Some(&first), true).unwrap();
    assert!(!changed.listed);
    std::fs::write(addon.join("added.js"), "").unwrap();
    assert_eq!(browser::look(root, "you.mine", Some(&changed), false), None);
}

#[test]
fn params_and_the_players_own_act() {
    let (_dir, fake, api) = setup();
    let to = api.opaque_id("you.mine", FRIEND);
    let params = json!({ "to": to, "join": "x" });
    assert_eq!(
        code(api.call(caller("you.mine", false), "invite", &params)),
        ErrorCode::Refused
    );
    assert!(fake.sent.lock().unwrap().is_empty());
    for bad in [
        json!({ "text": "a\nb" }),
        json!({ "text": "a".repeat(81) }),
        json!({ "text": "a", "join": "j".repeat(513) }),
    ] {
        let result = api.call(caller("you.mine", false), "set_activity", &bad);
        assert_eq!(code(result), ErrorCode::Refused);
    }
    let stranger = json!({ "id": FRIEND });
    assert_eq!(
        code(api.call(caller("you.mine", false), "player", &stranger)),
        ErrorCode::Refused
    );
}

#[test]
fn invites_and_activity_are_limited() {
    let (_dir, _, api) = setup();
    let start = Instant::now();
    let params = json!({ "to": api.opaque_id("you.mine", FRIEND), "join": "x" });
    api.call_at(caller("you.mine", true), "invite", &params, start)
        .unwrap();
    let again = api.call_at(caller("you.mine", true), "invite", &params, start);
    assert_eq!(code(again), ErrorCode::Busy);
    let set = |text: &str, at| {
        api.call_at(
            caller("you.mine", false),
            "set_activity",
            &json!({ "text": text }),
            at,
        )
        .unwrap();
    };
    set("one", start);
    set("two", start);
    set("three", start);
    assert_eq!(api.activity_at("f1_25", start).unwrap().text, "one");
    let later = start + Duration::from_secs(5);
    assert_eq!(api.activity_at("f1_25", later).unwrap().text, "three");
}

#[test]
fn expired_invites_and_refused_texts_are_gone() {
    let (_dir, fake, api) = setup();
    fake.snapshot.lock().unwrap().invites[0].expires_at = Some(1);
    let invites = api
        .call(caller("you.mine", false), "invites", &json!({}))
        .unwrap();
    assert_eq!(invites, json!([]));
    let answered = api.call(
        caller("you.mine", false),
        "answer_invite",
        &json!({ "id": "i1", "accept": true }),
    );
    assert_eq!(code(answered), ErrorCode::Refused);
    api.refused_activity(&AddonActivity {
        id: "you.mine".into(),
        text: "bad".into(),
        join: None,
    });
    let again = api.call(
        caller("you.mine", false),
        "set_activity",
        &json!({ "text": "bad" }),
    );
    assert_eq!(code(again), ErrorCode::Refused);
}

const SECRETS: [&str; 7] = [
    "ACCOUNT-ME",
    "ACCOUNT-FRIEND",
    "HANDLE",
    "discordapp",
    "ROOM-SECRET",
    "OTHER-JOIN",
    "OTHER-TEXT",
];

fn recognisable(fake: &Fake) {
    let mut s = fake.snapshot.lock().unwrap();
    let mut friend = card("ACCOUNT-FRIEND", "Jordi");
    friend.handle = "HANDLE-FRIEND".into();
    let presence = friend.presence.as_mut().unwrap();
    let activity = presence.activity.as_mut().unwrap();
    activity.room = Some(RoomRef {
        code: Some("ROOM-SECRET".into()),
        host: Some("ROOM-SECRET-HOST".into()),
        ..RoomRef::default()
    });
    activity.addon.as_mut().unwrap().join = Some("OTHER-JOIN".into());
    activity.addon.as_mut().unwrap().id = "you.theirs".into();
    let mut nameless = card("ACCOUNT-FRIEND-2", "");
    nameless.handle = "HANDLE-NAMELESS".into();
    nameless.avatar = Some("https://pictures.example/ACCOUNT-FRIEND-2.png".into());
    nameless.presence = None;
    s.user.as_mut().unwrap().id = Some("ACCOUNT-ME".into());
    s.friends = vec![friend.clone(), nameless];
    s.invites = vec![
        Invited {
            id: "mine".into(),
            from: friend.clone(),
            addon: "you.mine".into(),
            join: "my-join".into(),
            ..Invited::default()
        },
        Invited {
            id: "theirs".into(),
            from: friend,
            addon: "you.theirs".into(),
            join: "OTHER-JOIN".into(),
            text: "OTHER-TEXT".into(),
            ..Invited::default()
        },
    ];
}

/// Every call but `user`, which keeps its shape for the add-ons that use it, with the good and the bad params.
fn all_calls(api: &Api) -> Vec<HostCall> {
    let friend = api.opaque_id("you.mine", "ACCOUNT-FRIEND");
    let invite = |to: &str| HostCall::Invite {
        to: to.into(),
        join: "my-join".into(),
        text: None,
    };
    let answer = |id: &str| HostCall::AnswerInvite {
        id: id.into(),
        accept: true,
    };
    let open = |page: &str, id: &str| HostCall::Open {
        page: page.into(),
        id: Some(id.into()),
    };
    vec![
        HostCall::Friends,
        HostCall::Player { id: friend.clone() },
        HostCall::Player {
            id: api.opaque_id("you.mine", "ACCOUNT-FRIEND-2"),
        },
        HostCall::Player {
            id: api.opaque_id("you.mine", "ACCOUNT-ME"),
        },
        HostCall::Player {
            id: "ACCOUNT-FRIEND".into(),
        },
        HostCall::SetActivity {
            text: "Lobby".into(),
            join: None,
        },
        HostCall::ClearActivity,
        invite(&friend),
        invite(&friend),
        invite("ACCOUNT-FRIEND-2"),
        HostCall::Invites,
        answer("theirs"),
        answer("mine"),
        open("chat", &friend),
        open("chat", "ACCOUNT-FRIEND"),
        HostCall::Launcher,
    ]
}

fn nothing_private(left: &str) {
    for secret in SECRETS {
        assert!(!left.contains(secret), "{secret} in {left}");
    }
}

#[test]
fn nothing_private_leaves_over_host_calls() {
    let (_dir, fake, api) = setup();
    recognisable(&fake);
    for call in all_calls(&api) {
        let left = match host(&api, caller("you.mine", true), &call) {
            Ok(result) => result.to_string(),
            Err(error) => error,
        };
        nothing_private(&left);
    }
    let friends = api.call(caller("you.mine", true), "friends", &json!({})).unwrap();
    assert_eq!(friends[1]["name"], "Player", "no name, so a neutral one");
}

#[test]
fn the_api_writes_no_log_line() {
    let sources = [
        include_str!("mod.rs"),
        include_str!("browser.rs"),
        include_str!("limits.rs"),
    ];
    for source in sources.map(|s| s.replace("catalog::", "")) {
        for writer in ["println!", "eprint", "dbg!", "log::", "app_log", "diagnostics"] {
            assert!(!source.contains(writer), "{writer}");
        }
    }
}
