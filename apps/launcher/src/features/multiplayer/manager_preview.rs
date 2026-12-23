//! F1 Manager 2024's Multiplayer page drawn from made-up rooms, to look at it without a room server or a room. Debug
//! builds only, like the F1 25 room previews: a release build never reads the variable.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::*;
use serde_json::{Value, json};
use swofty_core::games::f1_manager_24::multiplayer::{
    Career, Keep, Link, Listed, LivePage, Look, MissingAddon, Room, SaveChoice,
};
use swofty_core::social::Friend;

use super::manager::{Create, Dialog, Join};
use crate::shell::Shell;

/// Names one of [`NAMES`]: the page as it shows that room, list or popup.
pub(super) const ENV: &str = "SWOFTY_F1M_MP_PREVIEW";

/// The previews a debug build can show by name, as `SWOFTY_F1M_MP_PREVIEW=<name>`.
pub(super) const NAMES: &[&str] = &[
    "lobby",
    "lobby-empty",
    "host",
    "player",
    "trade",
    "trade-card",
    "closed",
    "choose",
    "choose-pc",
    "choose-room",
    "save-missing",
    "create",
    "join",
    "join-teams",
    "live-host",
    "live-player",
];

const ME: &str = "u-me";
const NOW_DAY: i64 = 45_802;
const CHOICE: &str = "c4";

/// The preview asked for, in a debug build.
pub(super) fn named(debug: bool, value: Option<&str>) -> Option<&'static str> {
    if !debug {
        return None;
    }
    let value = value?;
    let found = NAMES.iter().copied().find(|n| *n == value);
    if found.is_none() {
        eprintln!(
            "swofty-launcher: {ENV} names no preview; the previews are {}",
            NAMES.join(", ")
        );
    }
    found
}

fn name() -> Option<&'static str> {
    static NAME: OnceLock<Option<&'static str>> = OnceLock::new();
    *NAME.get_or_init(|| named(cfg!(debug_assertions), std::env::var(ENV).ok().as_deref()))
}

/// Whether the page shows a preview: it then opens without a sign-in and never asks the module.
pub(crate) fn active() -> bool {
    name().is_some()
}

/// Puts the preview on the page the first time, and keeps the module away while it shows. False without one.
pub(super) fn hold(shell: &mut Shell, cx: &mut Context<Shell>) -> bool {
    static SHOWN: AtomicBool = AtomicBool::new(false);
    let Some(name) = name() else {
        return false;
    };
    if !SHOWN.swap(true, Ordering::Relaxed) {
        show(shell, name);
        cx.notify();
    }
    shell.manager_read_logos(cx);
    true
}

/// The friends the lobby lists in rooms, in a lobby preview.
pub(super) fn friends() -> Option<Vec<Friend>> {
    name().filter(|n| n.starts_with("lobby"))?;
    serde_json::from_value(json!([
        friend("u-jordi", "Jordi", "online", Some(("F1-K7QX2M", "Jordi", 4))),
        friend("u-maya", "Maya", "away", Some(("F1-R2D9TA", "Theo", 7))),
        friend("u-kai", "Kai", "online", None),
    ]))
    .ok()
}

fn friend(id: &str, name: &str, status: &str, room: Option<(&str, &str, u32)>) -> Value {
    let activity = match room {
        Some((code, host, members)) => json!({
            "kind": "room",
            "text": "In an F1 Manager 2024 room",
            "room": {"code": code, "mode": "shared_career", "host": host, "members": members, "seats": 10,
                     "joinable": true, "game": "f1_manager_24"},
            "game": "f1_manager_24",
        }),
        None => json!({"kind": "launcher", "text": "In the launcher"}),
    };
    json!({"id": id, "handle": name.to_lowercase(), "name": name,
           "presence": {"status": status, "activity": activity, "since": 0}})
}

fn show(shell: &mut Shell, name: &str) {
    let m = &mut shell.manager;
    m.rooms_loaded = true;
    m.rooms = match name {
        "lobby-empty" => Vec::new(),
        _ => rooms(),
    };
    if name == "lobby" {
        m.kept.list = careers();
    }
    match name {
        "host" | "trade" | "trade-card" => {
            m.view.room = room(true);
            if name != "host"
                && let Some(kai) = m.view.room.as_mut().and_then(|r| r.members.last_mut())
            {
                kai.team = None;
                kai.team_name = None;
            }
            m.view.link = Some(Link::Live);
            m.view.online = online();
        }
        "player" => {
            m.view.room = room(false);
            m.view.link = Some(Link::Live);
            m.view.online = online();
            m.missing = vec![MissingAddon {
                id: "f1m-realistic-ai".into(),
                version: "1.4.0".into(),
                have: Some("1.3.2".into()),
            }];
        }
        "closed" => {
            m.view.room = room(false);
            m.view.link = Some(Link::Closed("the host closed the room".into()));
            m.view.online = online();
        }
        "choose" | "choose-pc" | "choose-room" => {
            m.view.room = room(true).map(|r| Room {
                choice: choice(),
                loads: None,
                ..r
            });
            m.view.link = Some(Link::Live);
            m.view.online = online();
            let keep = match name {
                "choose-pc" => Some(Keep::ThisPc),
                "choose-room" => Some(Keep::Room),
                _ => None,
            };
            m.dialog = keep.map(|k| Dialog::Choose(k, CHOICE.into()));
        }
        "save-missing" => {
            m.view.room = room(true).map(|r| Room {
                save_missing: true,
                loads: None,
                ..r
            });
            m.view.link = Some(Link::Live);
            m.view.online = online();
        }
        "create" => {
            m.dialog = Some(Dialog::Create(Create {
                team: Some(3),
                ..Create::default()
            }));
        }
        "live-host" => {
            m.view.room = room(true);
            m.view.link = Some(Link::Live);
            m.view.online = online();
            m.view.live = live_page(true);
        }
        "live-player" => {
            m.view.room = room(false);
            m.view.link = Some(Link::Live);
            m.view.online = online();
            m.view.live = live_page(false);
        }
        "join" => m.dialog = Some(Dialog::Join(Join::default())),
        "join-teams" => {
            m.dialog = Some(Dialog::Join(Join {
                look: look(),
                team: Some(6),
            }));
        }
        _ => {}
    }
}

/// A listed room's player: their id and name, whether they host it or are a friend, and their team once synced.
fn player(id: &str, name: &str, host: bool, friend: bool, team: Option<i64>) -> Value {
    json!({"id": id, "name": name, "avatar": null, "host": host, "friend": friend, "team": team})
}

/// The open rooms: three from a server that lists each player's team and the career's place (one of them with a
/// career last sent by an older module, so with no season), one alone with its career not shared yet, and one from
/// an older server that lists neither.
fn rooms() -> Vec<Listed> {
    let names = ["Ana", "Ben", "Cy", "Dee", "Eli", "Fay", "Gus", "Hal", "Ida"];
    let nine: Vec<Value> = (1..=9i64)
        .zip(names)
        .map(|(team, name)| {
            player(
                &format!("u-{}", name.to_lowercase()),
                name,
                team == 1,
                false,
                Some(team),
            )
        })
        .collect();
    serde_json::from_value(json!([
        {"code": "F1-K7QX2M", "name": "Sunday league career", "host": {"id": "u-jordi", "name": "Jordi"},
         "members": 4, "max_members": 10,
         "players": [player("u-jordi", "Jordi", true, true, Some(1)), player("u-maya", "Maya", false, true, Some(6)),
                     player("u-theo", "Theo", false, false, Some(4)), player("u-kai", "Kai", false, false, None)],
         "career": {"season": 2025, "round": 9, "rounds": 24, "day": NOW_DAY, "addon_count": 3}},
        {"code": "F1-R2D9TA", "name": "Midfield to champions", "host": {"id": "u-theo", "name": "Theo"},
         "members": 7, "max_members": 10,
         "players": [player("u-theo", "Theo", true, false, Some(6)), player("u-ana", "Ana", false, false, Some(7)),
                     player("u-lea", "Lea", false, false, Some(9)), player("u-sam", "Sam", false, false, Some(5)),
                     player("u-ivo", "Ivo", false, false, Some(8)), player("u-nia", "Nia", false, false, Some(10)),
                     player("u-ola", "Ola", false, false, Some(2))],
         "career": {"season": 2026, "round": 2, "rounds": 24, "day": NOW_DAY + 400, "addon_count": 0}},
        {"code": "F1-P4LM8C", "name": "", "host": {"id": "u-sam", "name": "Sam"}, "members": 1, "max_members": 10,
         "players": [player("u-sam", "Sam", true, false, None)]},
        {"code": "F1-W9EV3B", "name": "Ten managers, one season", "host": {"id": "u-ana", "name": "Ana"},
         "members": 9, "max_members": 10,
         "players": nine,
         "career": {"round": 17, "rounds": 24, "day": NOW_DAY + 120, "addon_count": 1}},
        {"code": "F1-H5NZ6Q", "name": "Rookie friendly", "host": {"id": "u-lea", "name": "Lea"},
         "members": 2, "max_members": 10},
    ]))
    .unwrap_or_default()
}

/// The player's careers on the server: one to open, one a room plays, and one that waits for its host.
fn careers() -> Vec<Career> {
    let now = crate::services::game::now_secs() as i64;
    let me = |owner: bool| json!({"user_id": ME, "name": "Alex", "owner": owner});
    let host = |id: &str, name: &str| json!({"user_id": id, "name": name, "owner": true});
    serde_json::from_value(json!([
        {"career_id": "1", "owned": true, "version": 7, "updated_at": now - 7_200,
         "meta": {"team": "McLaren", "team_id": 2, "day": NOW_DAY},
         "members": [me(true), {"user_id": "u-maya", "name": "Maya", "owner": false}]},
        {"career_id": "2", "owned": false, "version": 12, "updated_at": now - 600, "room": "F1-K7QX2M",
         "meta": {"team": "Ferrari", "team_id": 1, "day": NOW_DAY + 60}, "members": [host("u-jordi", "Jordi"), me(false)]},
        {"career_id": "3", "owned": false, "version": 3,
         "meta": {"team": "Williams", "team_id": 6, "day": NOW_DAY - 300}, "members": [host("u-theo", "Theo"), me(false)]},
    ]))
    .unwrap_or_default()
}

fn member(user: &str, name: &str, team: i64, team_name: &str, host: bool, standing: &str) -> Value {
    json!({"user": user, "name": name, "host": host, "team": team, "team_name": team_name, "standing": standing})
}

fn room(host: bool) -> Option<Room> {
    let members = match host {
        true => json!([
            member(ME, "Alex", 2, "McLaren", true, "host"),
            member("u-jordi", "Jordi", 1, "Ferrari", false, "current"),
            member("u-maya", "Maya", 6, "Williams", false, "waiting"),
            member("u-kai", "Kai", 10, "Aston Martin", false, "behind"),
        ]),
        false => json!([
            member("u-jordi", "Jordi", 1, "Ferrari", true, "host"),
            member(ME, "Alex", 2, "McLaren", false, "current"),
            member("u-maya", "Maya", 6, "Williams", false, "waiting"),
            member("u-kai", "Kai", 10, "Aston Martin", false, "nothing"),
        ]),
    };
    let now = crate::services::game::now_secs() as i64;
    serde_json::from_value(json!({
        "code": "F1-K7QX2M",
        "name": "Sunday league career",
        "host": host,
        "user": ME,
        "career": "c-4411",
        "slot": "/saves/save31.sav",
        "team": 2,
        "team_name": "McLaren",
        "version": 12,
        "day": NOW_DAY,
        "members": members,
        "warnings": [],
        "status": "took version 12",
        "at": now - 240,
        "career_key": "4411",
        "edits": [
            {"version": 9, "at": now - 3 * 86_400, "summary": "moved the Austrian Grand Prix a week later"},
            {"version": 11, "at": now - 5_400, "summary": "gave Williams a bigger budget"},
        ],
        "host_edits": true,
        "addons": [
            {"id": "f1m-realistic-ai", "version": "1.4.0"},
            {"id": "f1m-2025-calendar", "version": "2.0.1"},
            {"id": "f1m-classic-liveries", "version": "0.9.3"},
        ],
        "room_addons": true,
        "live": true,
        "loads": {"slot": "save31", "team": "McLaren", "date": "2025-05-25", "line": ""},
        "open_seats": [
            {"team": 3, "name": "Red Bull Racing"}, {"team": 4, "name": "Mercedes"}, {"team": 5, "name": "Alpine"},
            {"team": 7, "name": "Haas"}, {"team": 8, "name": "RB"}, {"team": 9, "name": "Kick Sauber"},
        ],
    }))
    .ok()
}

/// The room's save with a race more, and this PC's save further on without it.
fn choice() -> Option<SaveChoice> {
    serde_json::from_value(json!({
        "save": CHOICE,
        "room": {"day": NOW_DAY, "race": {"day": NOW_DAY, "track": 6}},
        "pc": {"day": NOW_DAY + 2, "race": {"day": NOW_DAY - 7, "track": 24}},
        "line": "The room's save and this PC's save are different.",
    }))
    .ok()
}

/// The live document the room page reads, as the host's game (`host`) or a player's game sends it.
fn live_page(host: bool) -> Option<LivePage> {
    let now = crate::services::game::now_secs() as u64;
    let member = |id: &str, name: &str, team: i64, host: bool, connected: bool, ready: bool| {
        json!({"id": id, "name": name, "team": team, "host": host, "connected": connected, "ready": ready,
               "spectator": false, "ping_ms": if connected { json!(42) } else { Value::Null }, "blocked": null})
    };
    let mut kai = member("u-kai", "Kai", 10, false, true, false);
    if host {
        kai["live"] = json!({"missing": ["race.control"]});
    }
    let members = json!([
        member(ME, "Alex", 2, host, true, !host),
        member("u-jordi", "Jordi", 1, !host, true, true),
        member("u-maya", "Maya", 6, false, true, false),
        kai,
    ]);
    let paused = match host {
        true => json!({"member": "u-kai", "name": "Kai", "capability": "race.control"}),
        false => Value::Null,
    };
    let day = json!({"date": "2026-12-15", "next": "Round 10 · Hungary", "advancing": true,
                     "waiting_for": ["u-maya"], "can_advance_without": host, "without_after_s": 30});
    let race = match host {
        true => Value::Null,
        false => json!({"session": "Practice 1",
                        "gate": {"session": "Practice 1", "waiting_for": ["u-maya", "u-kai"],
                                 "can_start_without": [], "wait_until_ms": (now + 30) * 1000}}),
    };
    let notices = json!([
        {"id": "n1", "kind": "host", "text": "Jordi came back.", "at": now - 120},
        {"id": "n2", "kind": "member", "text": "The day went on without Kai.", "at": now - 600},
    ]);
    serde_json::from_value(
        json!({"phase": 2, "me": ME, "members": members, "day": day, "race": race,
                                  "notices": notices, "host_left": false, "paused": paused}),
    )
    .ok()
}

fn online() -> std::collections::BTreeMap<String, bool> {
    [(ME, true), ("u-jordi", true), ("u-maya", false), ("u-kai", true)]
        .into_iter()
        .map(|(u, on)| (u.to_owned(), on))
        .collect()
}

fn look() -> Option<Look> {
    let choice =
        |team: i64, name: &str, taken: Option<&str>| json!({"team": team, "name": name, "taken": taken});
    serde_json::from_value(json!({
        "code": "F1-K7QX2M",
        "name": "Sunday league career",
        "host": "Jordi",
        "shared": true,
        "choices": [
            choice(1, "Ferrari", Some("Jordi")),
            choice(2, "McLaren", Some("Theo")),
            choice(3, "Red Bull Racing", None),
            choice(4, "Mercedes", None),
            choice(5, "Alpine", None),
            choice(6, "Williams", None),
            choice(7, "Haas", Some("Maya")),
            choice(8, "RB", None),
            choice(9, "Kick Sauber", None),
            choice(10, "Aston Martin", None),
        ],
        "problems": [],
        "room_addons": true,
    }))
    .ok()
}

pub(super) fn trade_dialog(
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Option<Entity<super::trade_dialog::TradeDialog>> {
    use super::trade_dialog::TradeDialog;
    if name() != Some("trade") {
        return None;
    }
    let driver = |staff: i64, name: &str, team: i64, pos: i64, number: i64, locked: Option<&str>| {
        json!({"staff": staff, "name": name, "team": team, "pos": pos, "race": pos <= 2, "salary": 19_500_000,
               "end_season": 2026, "number": number, "locked": locked})
    };
    let drivers = serde_json::from_value(json!({
        "mine": [driver(4, "Lando Norris", 2, 1, 4, None), driver(81, "Oscar Piastri", 2, 2, 81, None),
                 driver(99, "Pato Garcia", 2, 3, 99, None),
                 driver(14, "Zak Brown Jr", 2, 4, 14, Some("also drives for another team and stays put"))],
        "theirs": [driver(16, "Charles Leclerc", 1, 1, 16, None), driver(44, "Lewis Hamilton", 1, 2, 44, None),
                   driver(55, "Dino Beganovic", 1, 3, 55, None)],
    }))
    .ok()?;
    let now = crate::services::game::now_secs() as i64;
    let trades = serde_json::from_value(json!([
        {"id": "7", "from": "u-jordi", "from_name": "Jordi", "to": ME, "to_name": "Alex", "give": [16], "get": [81],
         "cash": 2_500_000, "note": "Fancy a swap?", "status": "proposed", "created_at": now - 600, "updated_at": now - 600},
        {"id": "6", "from": ME, "from_name": "Alex", "to": "u-jordi", "to_name": "Jordi", "give": [99], "get": [55],
         "cash": 0, "status": "applied", "text": "Trade: Pato Garcia to Ferrari, Dino Beganovic to McLaren",
         "created_at": now - 90_000, "updated_at": now - 80_000},
    ]))
    .ok()?;
    let (user, with, with_name) = (ME.to_owned(), "u-jordi".to_owned(), "Jordi".to_owned());
    Some(cx.new(|cx| TradeDialog::preview(window, user, with, with_name, drivers, trades, cx)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn only_a_debug_build_previews_the_page() {
        assert_eq!(named(false, Some("lobby")), None);
        assert_eq!(named(true, Some("lobby")), Some("lobby"));
        assert_eq!(named(true, Some("nothing")), None);
        assert_eq!(named(true, None), None);
    }

    #[test]
    fn every_fixture_reads() {
        let rooms = rooms();
        assert_eq!(rooms.len(), 5);
        assert!(
            rooms[0].players.len() == 4 && rooms[0].career.as_ref().is_some_and(|c| c.season == Some(2025))
        );
        assert!(rooms[3].players.len() == 9 && rooms[3].career.as_ref().is_some_and(|c| c.season.is_none()));
        assert!(rooms[4].players.is_empty() && rooms[4].career.is_none());
        assert!(room(true).is_some_and(|r| r.host && r.members.len() == 4 && r.room_addons));
        assert!(room(false).is_some_and(|r| {
            r.open_seats
                .as_ref()
                .is_some_and(|s| s.len() + r.members.len() == 10)
        }));
        assert!(room(false).is_some_and(|r| !r.host && r.edits.len() == 2));
        assert_eq!(careers().len(), 3);
        assert!(choice().is_some_and(|c| c.save == CHOICE && c.room.race.is_some() && c.pc.day > c.room.day));
        assert!(look().is_some_and(|l| l.choices.len() == 10));
    }
}
