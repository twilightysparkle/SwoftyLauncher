use std::time::{Duration, Instant};

use swofty_core::catalog::Publisher;
use swofty_core::social::comments::Sort;
use swofty_core::social::{Comment, Comments, UserCard};

use super::mock;
use super::thread::*;

fn by(id: &str) -> UserCard {
    UserCard {
        id: id.to_owned(),
        ..UserCard::default()
    }
}

fn comment(id: &str, author: &str, likes: u32) -> Comment {
    Comment {
        id: id.to_owned(),
        author: by(author),
        body: format!("text of {id}"),
        likes,
        ..Comment::default()
    }
}

fn reply(id: &str, parent: &str) -> Comment {
    Comment {
        parent: Some(parent.to_owned()),
        ..comment(id, "r", 0)
    }
}

fn thread() -> Thread {
    let pinned = Comment {
        pinned: true,
        ..comment("k_pin", "author", 9)
    };
    let busy = Comment {
        replies: 5,
        first_replies: vec![
            reply("k_r1", "k_busy"),
            reply("k_r2", "k_busy"),
            reply("k_r3", "k_busy"),
        ],
        ..comment("k_busy", "jordi", 4)
    };
    Thread::from_page(Comments {
        comments: vec![busy, pinned.clone(), comment("k_lone", "me", 1)],
        next: Some("k_lone".into()),
        count: 9,
        pinned: Some(pinned),
    })
}

fn ids(list: &[&Comment]) -> Vec<String> {
    list.iter().map(|c| c.id.clone()).collect()
}

#[test]
fn the_pinned_comment_shows_first_and_only_once() {
    assert_eq!(ids(&thread().top()), ["k_pin", "k_busy", "k_lone"]);
}

#[test]
fn a_later_page_adds_only_new_comments() {
    let mut t = thread();
    t.append(Comments {
        comments: vec![comment("k_lone", "me", 1), comment("k_old", "x", 0)],
        next: None,
        count: 9,
        pinned: None,
    });
    assert_eq!(ids(&t.top()), ["k_pin", "k_busy", "k_lone", "k_old"]);
    assert_eq!(t.next, None);
}

#[test]
fn replies_past_the_first_three_load_from_the_last_shown() {
    let mut t = thread();
    let busy = t.find("k_busy").unwrap().clone();
    assert_eq!(t.hidden_replies(&busy), 2);
    assert_eq!(t.replies_cursor(&busy).as_deref(), Some("k_r3"));
    t.add_replies(
        "k_busy",
        Comments {
            comments: vec![reply("k_r3", "k_busy"), reply("k_r4", "k_busy")],
            next: Some("k_r4".into()),
            ..Comments::default()
        },
    );
    assert_eq!(ids(&t.replies_of(&busy)), ["k_r1", "k_r2", "k_r3", "k_r4"]);
    assert_eq!(t.hidden_replies(&busy), 1);
    assert_eq!(t.replies_cursor(&busy).as_deref(), Some("k_r4"));
}

#[test]
fn a_like_shows_at_once_on_every_copy_and_can_be_put_back() {
    let mut t = thread();
    assert_eq!(t.like("k_pin", true), Some((9, false)));
    assert_eq!(t.pinned.as_ref().unwrap().likes, 10);
    assert!(
        t.items
            .iter()
            .any(|c| c.id == "k_pin" && c.liked && c.likes == 10)
    );
    assert_eq!(
        t.like("k_pin", true),
        Some((10, true)),
        "liking twice changes nothing"
    );
    t.set_likes("k_pin", 9, false);
    assert_eq!(t.find("k_pin").map(|c| (c.likes, c.liked)), Some((9, false)));
    assert_eq!(t.like("k_r2", true), Some((0, false)));
    assert_eq!(t.find("k_r2").unwrap().likes, 1);
    assert_eq!(t.like("missing", true), None);
}

#[test]
fn a_new_comment_goes_first_and_a_reply_after_the_others() {
    let mut t = thread();
    t.posted(comment("k_new", "me", 0));
    assert_eq!(t.items[0].id, "k_new");
    assert_eq!(t.count, 10);
    t.posted(reply("k_lone_r", "k_lone"));
    let lone = t.find("k_lone").unwrap().clone();
    assert_eq!(lone.replies, 1);
    assert_eq!(ids(&t.replies_of(&lone)), ["k_lone_r"]);
    t.posted(reply("k_busy_r", "k_busy"));
    let busy = t.find("k_busy").unwrap().clone();
    assert_eq!(busy.replies, 6);
    assert_eq!(busy.first_replies.len(), 3, "the first three stay as they were");
    assert!(t.replies_of(&busy).iter().any(|c| c.id == "k_busy_r"));
}

#[test]
fn a_reply_posted_past_the_first_three_still_loads_the_hidden_ones() {
    let mut t = thread();
    t.posted(reply("k_busy_r", "k_busy"));
    let busy = t.find("k_busy").unwrap().clone();
    assert_eq!(t.hidden_replies(&busy), 2);
    assert_eq!(t.replies_cursor(&busy).as_deref(), Some("k_r3"));
}

fn busier(replies: u32) -> Comment {
    Comment {
        replies,
        ..thread().find("k_busy").unwrap().clone()
    }
}

#[test]
fn a_refresh_takes_the_fresh_first_page() {
    let mut t = thread();
    t.refresh(Comments {
        comments: vec![comment("k_new", "x", 0), busier(5)],
        next: None,
        count: 7,
        pinned: None,
    });
    assert_eq!(ids(&t.top()), ["k_new", "k_busy"]);
    assert_eq!((t.count, t.next.clone(), t.pages), (7, None, 1));
}

#[test]
fn a_refresh_keeps_what_was_loaded_past_the_first_page() {
    let mut t = thread();
    t.append(Comments {
        comments: vec![comment("k_old", "x", 0)],
        next: Some("k_old".into()),
        count: 9,
        pinned: None,
    });
    t.add_replies(
        "k_busy",
        Comments {
            comments: vec![reply("k_r4", "k_busy"), reply("k_r5", "k_busy")],
            next: None,
            ..Comments::default()
        },
    );
    t.add_replies(
        "k_gone",
        Comments {
            comments: vec![reply("k_g1", "k_gone")],
            ..Comments::default()
        },
    );
    let pinned = t.pinned.clone();
    t.refresh(Comments {
        comments: vec![
            comment("k_new", "x", 0),
            pinned.clone().unwrap(),
            busier(6),
            comment("k_lone", "me", 1),
        ],
        next: Some("k_lone".into()),
        count: 11,
        pinned,
    });
    assert_eq!(ids(&t.top()), ["k_pin", "k_new", "k_busy", "k_lone", "k_old"]);
    assert_eq!((t.count, t.next.as_deref(), t.pages), (11, Some("k_old"), 2));
    let busy = t.find("k_busy").unwrap().clone();
    assert_eq!(
        ids(&t.replies_of(&busy)),
        ["k_r1", "k_r2", "k_r3", "k_r4", "k_r5"]
    );
    assert_eq!(t.hidden_replies(&busy), 1, "the reply posted since shows as more");
    assert_eq!(t.replies_cursor(&busy).as_deref(), Some("k_r5"));
    assert!(!t.more.contains_key("k_gone"));
}

#[test]
fn a_thread_gets_stale_after_half_a_minute() {
    let now = Instant::now();
    assert!(super::stale(None, now));
    assert!(!super::stale(Some(now), now));
    assert!(!super::stale(Some(now), now + Duration::from_secs(29)));
    assert!(super::stale(Some(now), now + super::STALE));
}

#[test]
fn deleting_keeps_a_comment_with_replies_as_removed() {
    let mut t = thread();
    t.removed("k_busy");
    let busy = t.find("k_busy").unwrap();
    assert!(busy.deleted && busy.body.is_empty());
    t.removed("k_lone");
    assert!(t.find("k_lone").is_none());
    t.removed("k_r1");
    let busy = t.find("k_busy").unwrap();
    assert_eq!(busy.replies, 4);
    assert!(busy.first_replies.iter().all(|r| r.id != "k_r1"));
    t.removed("k_pin");
    assert!(t.pinned.is_none());
    assert_eq!(t.count, 5);
}

#[test]
fn pinning_moves_the_pin() {
    let mut t = thread();
    t.pin("k_lone", true);
    assert_eq!(ids(&t.top()), ["k_lone", "k_busy", "k_pin"]);
    assert!(!t.find("k_pin").unwrap().pinned);
    t.pin("k_lone", false);
    assert!(t.pinned.is_none());
    assert!(!t.find("k_lone").unwrap().pinned);
}

#[test]
fn an_edit_changes_the_text_everywhere() {
    let mut t = thread();
    t.edited(&Comment {
        id: "k_pin".into(),
        body: "new".into(),
        edited_at: Some(5),
        ..Comment::default()
    });
    assert_eq!(t.pinned.as_ref().unwrap().body, "new");
    assert_eq!(t.find("k_pin").unwrap().edited_at, Some(5));
}

#[test]
fn the_menu_fits_who_is_looking() {
    let own = comment("k1", "me", 0);
    let theirs = comment("k2", "jordi", 0);
    let pinned = Comment {
        pinned: true,
        ..comment("k3", "jordi", 0)
    };
    assert!(acts(&own, None, false).is_empty(), "signed out");
    assert_eq!(acts(&own, Some("me"), false), [Act::Edit, Act::Delete]);
    assert_eq!(acts(&theirs, Some("me"), false), [Act::Report]);
    assert_eq!(acts(&theirs, Some("me"), true), [Act::Pin, Act::Delete]);
    assert_eq!(acts(&pinned, Some("me"), true), [Act::Unpin, Act::Delete]);
    assert_eq!(acts(&own, Some("me"), true), [Act::Edit, Act::Pin, Act::Delete]);
    assert_eq!(
        acts(&reply("k4", "k1"), Some("me"), true),
        [Act::Delete],
        "replies aren't pinned"
    );
    let gone = Comment {
        deleted: true,
        ..theirs
    };
    assert!(acts(&gone, Some("me"), true).is_empty());
}

#[test]
fn publishers_and_staff_moderate() {
    let publishers = [Publisher {
        id: "9".into(),
        name: "Swofty".into(),
        avatar: None,
    }];
    assert!(moderates(Some("9"), &publishers, false));
    assert!(moderates(Some("1"), &publishers, true));
    assert!(!moderates(Some("1"), &publishers, false));
    assert!(!moderates(None, &publishers, true));
}

#[test]
fn the_composer_counts_only_near_the_limit() {
    assert_eq!(counter(&"a".repeat(1800), 2000), None);
    assert_eq!(counter(&"é".repeat(1834), 2000).as_deref(), Some("1834 / 2000"));
    assert!(postable(" hi ", 2000));
    assert!(!postable("  \n ", 2000));
    assert!(!postable(&"a".repeat(2001), 2000));
}

#[test]
fn links_are_found_without_trailing_punctuation() {
    let text = "See https://swofty.net/a. Or http://x.io/b?c=1, not https:// alone\nhttps://y.dev";
    let found: Vec<&str> = links(text).into_iter().map(|r| &text[r]).collect();
    assert_eq!(
        found,
        ["https://swofty.net/a", "http://x.io/b?c=1", "https://y.dev"]
    );
    assert!(links("no links here").is_empty());
}

#[test]
fn the_mock_thread_has_a_pin_replies_and_the_players_comments() {
    let t = mock::thread("a", Sort::Top);
    let top = t.top();
    assert_eq!(top.len(), 10);
    assert!(top[0].pinned);
    assert!(
        top.iter().any(|c| c.author.id == mock::ME),
        "the player wrote one"
    );
    assert!(top.iter().any(|c| c.deleted && c.replies > 0));
    let likes: Vec<u32> = t.items.iter().map(|c| c.likes).collect();
    assert!(likes.windows(2).all(|w| w[0] >= w[1]));
    let newest = mock::thread("a", Sort::New);
    let at: Vec<i64> = newest.items.iter().map(|c| c.at).collect();
    assert!(at.windows(2).all(|w| w[0] >= w[1]));
    let busy = top
        .iter()
        .find(|c| t.hidden_replies(c) > 0)
        .expect("a thread with hidden replies");
    assert_eq!(
        mock::replies(&busy.id).comments.len() as u32,
        t.hidden_replies(busy)
    );
}

#[test]
fn the_mock_screening_refuses_only_the_marked_text() {
    assert!(mock::screened("Great update!").is_ok());
    assert!(matches!(
        mock::screened("you BLOCKME"),
        Err(swofty_core::social::client::SocialError::Blocked(m)) if m.contains("community rules")
    ));
    assert!(matches!(
        mock::screened("MUTEME"),
        Err(swofty_core::social::client::SocialError::Muted(m)) if m.lasts(mock::now())
    ));
}

fn listed(id: &str, game: &str) -> swofty_core::catalog::Addon {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "name": id,
        "latest": {"version": "1.0.0", "game": game, "size": 1, "sha256": "00", "url": "https://x/y.zip"},
    }))
    .unwrap()
}

fn about(
    kind: swofty_core::social::NotificationKind,
    data: serde_json::Value,
) -> swofty_core::social::Notification {
    swofty_core::social::Notification {
        id: "n_1".into(),
        kind,
        data,
        ..Default::default()
    }
}

#[test]
fn an_addon_is_for_the_game_its_versions_name() {
    use swofty_core::game::GameId;
    assert_eq!(
        super::addon_game(&listed("swofty.f1m-bahrain-reverse", "f1_manager_24")),
        Some(GameId::F1Manager24)
    );
    let mut older = listed("swofty.f1-1990", "minecraft");
    older.versions = vec![listed("swofty.f1-1990", "f1_25").latest.unwrap()];
    assert_eq!(super::addon_game(&older), Some(GameId::F1_25));
    older.versions.clear();
    assert_eq!(
        super::addon_game(&older),
        None,
        "a game this launcher doesn't know"
    );
}

#[test]
fn a_comment_notification_names_its_game_or_a_catalog_lists_the_addon() {
    use swofty_core::game::GameId;
    use swofty_core::social::NotificationKind;
    let f1 = vec![listed("swofty.f1-1990", "f1_25")];
    let manager = vec![listed("swofty.f1m-bahrain-reverse", "f1_manager_24")];
    let catalogs = || {
        [
            (GameId::F1_25, f1.as_slice()),
            (GameId::F1Manager24, manager.as_slice()),
        ]
    };
    let named = about(
        NotificationKind::CommentOnAddon,
        serde_json::json!({"addon": "swofty.f1-1990", "game": "overcooked_2", "comment_id": "k_1"}),
    );
    assert_eq!(
        super::known_game(&named, catalogs()),
        Some(GameId::Overcooked2),
        "what the server says wins"
    );
    for kind in [
        NotificationKind::CommentOnAddon,
        NotificationKind::CommentReply,
        NotificationKind::CommentPinned,
    ] {
        let unnamed = about(
            kind,
            serde_json::json!({"addon": "swofty.f1m-bahrain-reverse", "comment_id": "k_1"}),
        );
        assert_eq!(super::known_game(&unnamed, catalogs()), Some(GameId::F1Manager24));
        assert_eq!(
            super::known_game(&unnamed, []),
            None,
            "no catalog knows it: ask the registry"
        );
    }
    let unknown = about(
        NotificationKind::CommentReply,
        serde_json::json!({"addon": "swofty.f1-1990", "game": "minecraft"}),
    );
    assert_eq!(super::known_game(&unknown, catalogs()), Some(GameId::F1_25));
    let invite = about(
        NotificationKind::GameInvite,
        serde_json::json!({"game": "overcooked_2"}),
    );
    assert_eq!(super::known_game(&invite, catalogs()), None, "only comments");
}

#[test]
fn every_mock_comment_notification_names_its_game() {
    use swofty_core::game::GameId;
    let games: Vec<(String, Option<GameId>)> = swofty_core::social::mock::notifications(0)
        .items
        .iter()
        .filter(|n| n.data.get("comment_id").is_some())
        .map(|n| (n.id.clone(), super::known_game(n, [])))
        .collect();
    assert!(games.iter().all(|(_, g)| g.is_some()), "{games:?}");
    assert!(games.contains(&("n_mock_10".into(), Some(GameId::F1Manager24))));
}

#[test]
fn the_mock_f1_manager_comment_notification_quotes_the_comment_it_opens() {
    let notifications = swofty_core::social::mock::notifications(0);
    let n = notifications.items.iter().find(|n| n.id == "n_mock_10").unwrap();
    let field = |key: &str| n.data[key].as_str().unwrap();
    let thread = swofty_core::social::mock::comments(field("addon"), 0);
    let opened = thread
        .comments
        .iter()
        .find(|c| c.id == field("comment_id"))
        .unwrap();
    assert_eq!(opened.body, field("excerpt"));
    assert_eq!(opened.author.id, n.actor.as_ref().unwrap().id);
}
