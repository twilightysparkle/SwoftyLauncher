//! The room page drawn from a saved `session.state` answer, to look at the page without a room. Debug builds
//! only, like the local module overrides: a release build never reads either variable.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsStr;

use serde_json::{Value, json};
use swofty_core::online::multiplayer::client::state_of;
use swofty_core::online::multiplayer::types::{Career, RoomSummary, SessionState};

use super::model::Mark;
use super::tracker::Here;

/// Names a saved `session.state` answer, or one of [`FIXTURES`] by name. A `steward_url` beside its state stands
/// for League Stewarding's page, and a `launcher` object for what the launcher itself knows ([`Here`]).
pub(super) const ROOM_ENV: &str = "SWOFTY_ROOM_PREVIEW";
/// Names a saved room list, as the room server lists rooms, for the room browser.
pub(super) const ROOMS_ENV: &str = "SWOFTY_ROOMS_PREVIEW";
/// Names, comma separated, that the create popup takes as this profile's addons the Addon Browser doesn't have.
pub(super) const UNLISTED_ENV: &str = "SWOFTY_UNLISTED_PREVIEW";
/// Names a saved list of careers, as the room server lists them, for the Co-op page.
pub(super) const CAREERS_ENV: &str = "SWOFTY_CAREERS_PREVIEW";
/// The room server's sentence for refusing a career room, shown over the previewed careers.
pub(super) const REFUSED_ENV: &str = "SWOFTY_CAREER_REFUSED_PREVIEW";
/// The room server's sentence for refusing the list of careers, shown where the careers would be.
pub(super) const LIST_REFUSED_ENV: &str = "SWOFTY_CAREERS_REFUSED_PREVIEW";

/// The sentence [`REFUSED_ENV`] or [`LIST_REFUSED_ENV`] holds, in a `debug` build.
pub(super) fn refusal(debug: bool, value: Option<String>) -> Option<String> {
    value.filter(|v| debug && !v.trim().is_empty())
}

/// The addons [`UNLISTED_ENV`] names, in a `debug` build.
pub(super) fn unlisted(debug: bool, value: Option<&str>) -> Option<Vec<String>> {
    if !debug {
        return None;
    }
    Some(
        value?
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .collect(),
    )
}

/// What a previewed room shows beyond its state.
pub(crate) struct RoomPreview {
    pub(super) steward: Option<String>,
    pub(super) here: Option<Here>,
    /// The room was asked for on the Co-op page: `"coop": true` in the `launcher` object, for a preview with no
    /// room to say what it is.
    pub(super) coop: bool,
}

/// The room the answer in `file` holds, or the fixture it names, in a `debug` build.
pub(super) fn room(debug: bool, file: Option<&OsStr>) -> Option<(SessionState, RoomPreview)> {
    if !debug {
        return None;
    }
    let file = file?;
    let doc = match file.to_str().and_then(fixture) {
        Some(doc) => doc,
        None => {
            let Some(doc) = std::fs::read_to_string(file)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
            else {
                eprintln!(
                    "swofty-launcher: {ROOM_ENV} names no answer file or fixture; the fixtures are {}",
                    FIXTURES.join(", ")
                );
                return None;
            };
            doc
        }
    };
    let steward = doc.get("steward_url").and_then(Value::as_str).map(str::to_owned);
    let here = doc.get("launcher").map(here_of);
    let coop = doc
        .get("launcher")
        .and_then(|l| l.get("coop"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some((state_of(doc)?, RoomPreview { steward, here, coop }))
}

fn here_of(v: &Value) -> Here {
    let flag = |key: &str| v.get(key).and_then(Value::as_bool).unwrap_or(false);
    Here {
        leaving: flag("leaving"),
        running: flag("running"),
        closing: flag("closing"),
        building: flag("building"),
        launching: flag("launching"),
        held: flag("held"),
        taken: v
            .get("taken")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(0),
        entered: flag("entered"),
    }
}

/// The room states a debug build can show by name, as `SWOFTY_ROOM_PREVIEW=<name>`.
pub(super) const FIXTURES: &[&str] = &[
    "launching",
    "restart-needed",
    "restarting",
    "lobby",
    "lobby-host",
    "racing",
    "addons-fixable",
    "addons-installing",
    "addons-missing",
    "game-crashed",
    "host-closed",
    "relay-lost",
    "finished",
    "career-starting",
    "career-setup",
    "career-host",
    "career-continue",
    "career-partner-waiting",
    "career-partner-new",
    "career-partner",
    "career-playing",
    "career-back",
    "module-outdated",
    "join-refused",
];

const IDS: [&str; 8] = [
    "account", "room", "addons", "build", "game", "network", "lobby", "race",
];

fn at(id: &str) -> usize {
    IDS.iter().position(|i| *i == id).unwrap_or(0)
}

/// Every step before `id` done, `id` in `state` with `detail`, the steps after it pending.
fn steps(id: &str, state: &str, detail: Option<&str>) -> Value {
    let n = at(id);
    Value::Array(
        IDS.iter()
            .enumerate()
            .map(|(i, step)| {
                let state = match i.cmp(&n) {
                    Ordering::Less => "done",
                    Ordering::Equal => state,
                    Ordering::Greater => "pending",
                };
                let mut v = json!({"id": step, "state": state});
                if let (Ordering::Equal, Some(detail)) = (i.cmp(&n), detail) {
                    v["detail"] = json!(detail);
                }
                v
            })
            .collect(),
    )
}

fn member(id: &str, name: &str, number: u8, host: bool, me: bool, stage: &str) -> Value {
    json!({
        "id": id, "name": name, "avatar": null, "number": number, "ip": format!("10.77.0.{number}"),
        "host": host, "me": me, "connected": true, "fingerprint": "matches", "relay": "ready",
        "stage": stage,
        "traffic": (!me).then(|| json!({
            "packets_out": 0, "bytes_out": 0, "packets_in": 0, "bytes_in": 0, "probes_out": 12,
            "rtt": {"last_us": 47_900, "min_us": 46_200, "smoothed_us": 48_300, "samples": 12},
        })),
    })
}

fn answer(phase: &str, reason: Option<&str>, host: bool, steps: Value, stage: &str) -> Value {
    let phase = match reason {
        Some(r) => json!({"phase": phase, "reason": r}),
        None => json!({"phase": phase}),
    };
    json!({
        "state": {
            "phase": phase, "host": host,
            "room": {"code": "F1-7KQ2MX", "name": "Sunday league", "public": true, "category": "f1_2025",
                     "max_members": 20, "started": false, "host": "u1"},
            "self_member": (if host { 1 } else { 2 }),
            "members": [
                member("u1", if host { "You" } else { "Ana" }, 1, true, host, stage),
                member("u2", if host { "Max" } else { "You" }, 2, false, !host, stage),
            ],
            "mismatches": [], "lobby_connected": true, "relay": null, "base": null, "bridge": null,
            "game": null, "last_error": null, "launch": null,
            "content": {"host": null, "owns_f1_2026": {}},
        },
        "progress": null, "problem": null, "fix_plan": [], "finished": false,
        "steps": steps,
    })
}

fn launch(seq: u32, restart: bool) -> Value {
    json!({"seq": seq, "row_ids": null, "id_addons": 0, "setting_addons": 0, "restart": restart,
           "why": "for the room", "direct_start": ""})
}

fn problem(text: &str, retry: bool) -> Value {
    json!({"text": text, "retry": retry})
}

fn progress(step: &str, label: &str, percent: u8) -> Value {
    json!({"step": step, "label": label, "percent": percent})
}

/// A career room's states as the session sends them, the host's (`You` and Max) or the partner's (Ana and
/// `You`): the game on its way, then the session's wait for the player or for the host while the game is out
/// of the career, with no deadline and no problem, and the career itself.
fn career(name: &str) -> Option<Value> {
    const CREATE: &str = "open Two Player Career in F1 25 and create the career";
    const CONTINUE: &str = "open Two Player Career in F1 25 and continue the career";
    const JOIN: &str = "open Two Player Career in F1 25 and join Ana's career";
    const HOST_OPENS: &str = "waiting for Ana to open the lobby";
    const HOST_CREATES: &str = "waiting for Ana to create the career";
    // Whether this player hosts, the step the session is on and its wait, whether the room has its career,
    // and what the host's and the partner's games are doing.
    let (host, step, wait, created, stages) = match name {
        "career-starting" => (true, "game", "F1 25 is starting", false, ("starting", "starting")),
        "career-setup" => (
            true,
            "lobby",
            "setting F1 25 up for the career room",
            false,
            ("loading", "starting"),
        ),
        "career-host" => (true, "lobby", CREATE, false, ("loading", "starting")),
        "career-continue" => (true, "lobby", CONTINUE, true, ("loading", "starting")),
        // Both games were in the career, and this one is back on the game's menus.
        "career-back" => (true, "lobby", CONTINUE, true, ("loading", "loading")),
        // The partner's game starts only once the host's is in the career's lobby.
        "career-partner-waiting" => (false, "build", HOST_OPENS, true, ("loading", "starting")),
        "career-partner-new" => (false, "lobby", HOST_CREATES, false, ("in_lobby", "loading")),
        "career-partner" => (false, "lobby", JOIN, true, ("in_lobby", "loading")),
        "career-playing" => (false, "race", "", true, ("in_lobby", "in_lobby")),
        _ => return None,
    };
    let playing = name == "career-playing";
    let mut d = if playing {
        answer("in_lobby", None, host, steps("race", "active", None), "in_lobby")
    } else {
        answer(
            "waiting_for_game",
            Some(wait),
            host,
            steps(step, "active", Some(wait)),
            "loading",
        )
    };
    let room = &mut d["state"]["room"];
    room["mode"] = json!("career");
    room["name"] = json!("Co-op career");
    room["public"] = json!(false);
    room["max_members"] = json!(2);
    room["career_id"] = if created { json!("4411") } else { Value::Null };
    d["state"]["members"][0]["stage"] = json!(stages.0);
    d["state"]["members"][1]["stage"] = json!(stages.1);
    // The session's one step: the wait with a capital while the game sits on its menus.
    let label = crate::ui::format::capitalised(wait);
    d["progress"] = match (name, step) {
        ("career-setup", _) => progress("loading", "Loading F1 25", 40),
        (_, "race") => progress("in_lobby", "In the lobby", 100),
        (_, "game") => progress("starting_game", "Starting F1 25", 30),
        (_, "build") => progress("starting_game", &label, 30),
        _ => progress("loading", &label, 40),
    };
    d["launcher"] = match step {
        "build" => json!({}),
        "game" => {
            d["state"]["launch"] = launch(1, false);
            json!({"running": true, "launching": true, "taken": 1})
        }
        _ => json!({"running": true, "taken": 1, "entered": name == "career-back"}),
    };
    // What the game reports once it is up: on its main menu, in its own screens once it has left the career,
    // or in the room's session.
    let role = if host { "host" } else { "client" };
    d["state"]["game"] = match (name, step) {
        (_, "build" | "game") => Value::Null,
        ("career-playing", _) => json!({"screen": "other", "in_session": true, "role": role}),
        ("career-back", _) => json!({"screen": "other", "in_session": false, "role": "none"}),
        _ => json!({"screen": "main_menu", "in_session": false, "role": "none"}),
    };
    Some(d)
}

/// A room the room server turned the join away from with the sentence `why`, as the session module reports a
/// refusal it has no code of its own for: the room step failed with the server's sentence.
fn refused(why: &str) -> Value {
    let text = format!("{}.", crate::ui::format::capitalised(why));
    let mut d = answer(
        "failed",
        Some(why),
        false,
        steps("room", "failed", None),
        "starting",
    );
    d["state"]["room"] = Value::Null;
    d["state"]["self_member"] = Value::Null;
    d["state"]["members"] = json!([]);
    d["steps"][at("room")]["problem"] = json!({"code": "request_refused", "text": text, "retry": false});
    d["problem"] = problem(&text, false);
    d["finished"] = json!(true);
    d["launcher"] = json!({"coop": true});
    d
}

/// The answer a fixture names. Each one is a state the module sends, with what the launcher knows beside it.
pub(super) fn fixture(name: &str) -> Option<Value> {
    let mut doc = match name {
        "launching" => {
            let mut d = answer(
                "waiting_for_game",
                Some("F1 25 is starting"),
                false,
                steps("game", "active", Some("F1 25 is starting")),
                "starting",
            );
            d["state"]["launch"] = launch(1, false);
            d["launcher"] = json!({"running": true, "launching": true, "taken": 1});
            d
        }
        "restart-needed" | "restarting" => {
            let mut d = answer(
                "waiting_for_game",
                Some("restart F1 25 for the room"),
                false,
                steps("build", "active", Some("restart F1 25 for the room")),
                "loading",
            );
            d["state"]["launch"] = launch(2, true);
            d["problem"] = problem("F1 25 has to restart for this session.", true);
            d["launcher"] = json!({"running": true, "closing": (name == "restarting"), "taken": 1});
            d
        }
        "lobby" | "lobby-host" => answer(
            "in_lobby",
            None,
            name == "lobby-host",
            steps("race", "active", Some("waiting for the race to start")),
            "in_lobby",
        ),
        "racing" => {
            let mut d = answer("racing", None, true, steps("race", "done", None), "in_lobby");
            d["state"]["room"]["started"] = json!(true);
            d
        }
        "addons-fixable" => {
            let mut d = answer(
                "waiting_for_game",
                Some("starting F1 25 for the room"),
                false,
                steps("build", "active", Some("starting F1 25 for the room")),
                "starting",
            );
            d["steps"][at("addons")] = json!({
                "id": "addons", "state": "done", "warning": true,
                "detail": "Timing HUD (t.hud) is 1.0.0; the host has 1.2.0",
                "problem": {"code": "addons_differ", "text": "Timing HUD doesn't match the host's.",
                            "retry": false, "detail": "Timing HUD (t.hud) is 1.0.0; the host has 1.2.0.",
                            "fix_plan": [{"action": "install", "id": "t.hud", "name": "Timing HUD",
                                          "version": "1.2.0", "sha256": null}]},
            });
            d["problem"] = problem("Timing HUD doesn't match the host's.", false);
            d["state"]["launch"] = launch(1, false);
            d["launcher"] = json!({"building": true, "launching": true, "taken": 1});
            d
        }
        "addons-installing" => answer(
            "waiting_for_game",
            Some("waiting for the host's addon list"),
            false,
            steps(
                "addons",
                "active",
                Some("Installing 2026 Cars: 1 of 3 addons, 120 of 450 MB"),
            ),
            "starting",
        ),
        "addons-missing" => {
            let mut d = answer(
                "waiting_for_game",
                Some("waiting for the host's addons"),
                false,
                steps("addons", "failed", None),
                "starting",
            );
            d["state"]["room"]["public"] = json!(false);
            d["state"]["room"]["name"] = json!("Private room");
            d["steps"][at("addons")]["problem"] = json!({
                "code": "addons_missing", "text": "Add these 2 addons to your Library to join", "retry": true,
                "detail": "They aren't on the Addon Browser, so get them from the host. The rest of the host's addons are already on in this room's profile.",
                "fix_plan": [{"action": "manual", "line": "League Stewarding 1.1.0"},
                             {"action": "manual", "line": "Private Liveries 0.4.2"}],
            });
            d
        }
        "game-crashed" => {
            let mut d = answer(
                "waiting_for_game",
                Some("F1 25 crashed"),
                false,
                steps(
                    "game",
                    "failed",
                    Some("F1 25 crashed while it loaded the room's lobby"),
                ),
                "loading",
            );
            d["steps"][at("game")]["problem"] =
                json!({"code": "game_crashed", "text": "F1 25 crashed.", "retry": true});
            d["problem"] = problem("F1 25 crashed.", true);
            d
        }
        "host-closed" => {
            let mut d = answer(
                "ended",
                Some("the host closed the room"),
                false,
                steps("room", "failed", Some("the host closed the room")),
                "in_lobby",
            );
            d["steps"][at("room")]["problem"] =
                json!({"code": "room_closed", "text": "The host closed the room.", "retry": false});
            d["finished"] = json!(true);
            d
        }
        "relay-lost" => {
            let mut d = answer(
                "connecting",
                Some("connecting to the other players"),
                false,
                steps("network", "failed", Some("the relay stopped answering")),
                "in_lobby",
            );
            d["steps"][at("network")]["problem"] = json!({"code": "relay_lost",
                "text": "The connection to the relay dropped.", "retry": true});
            d["problem"] = problem("The connection to the relay dropped.", true);
            d["launcher"] = json!({"running": true, "taken": 1});
            d
        }
        "finished" => {
            let mut d = answer(
                "ended",
                Some("the host ended the session"),
                false,
                steps("race", "done", None),
                "in_lobby",
            );
            d["finished"] = json!(true);
            d
        }
        // An older session module at a career room: the server turns the create or the join away.
        "module-outdated" => {
            refused("this room needs a newer session module; restart the launcher to update it")
        }
        // A career room joined by its code from an account without Co-op access.
        "join-refused" => refused("your Discord account does not have Co-op access"),
        name => career(name)?,
    };
    if doc.get("launcher").is_none() {
        doc["launcher"] = json!({});
    }
    Some(doc)
}

/// The marks a saved room list gives its addons, by room code and addon id, as a `"mark"` of `"have"`,
/// `"installs"` or `"lacks"` beside an addon: the preview has no game or Addon Browser to judge them by.
pub(super) fn marks(debug: bool, file: Option<&OsStr>) -> HashMap<(String, String), Mark> {
    let Some(doc) = debug
        .then(|| std::fs::read_to_string(file?).ok())
        .flatten()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    for room in doc.as_array().into_iter().flatten() {
        let code = room.get("code").and_then(Value::as_str).unwrap_or_default();
        let list = room.pointer("/addons/list").and_then(Value::as_array);
        for addon in list.into_iter().flatten() {
            let mark = match addon.get("mark").and_then(Value::as_str) {
                Some("have") => Mark::Have,
                Some("installs") => Mark::Installs,
                Some("lacks") => Mark::Lacks,
                _ => continue,
            };
            let id = addon.get("id").and_then(Value::as_str).unwrap_or_default();
            out.insert((code.to_owned(), id.to_owned()), mark);
        }
    }
    out
}

/// The rooms the list in `file` holds, in a `debug` build.
pub(super) fn rooms(debug: bool, file: Option<&OsStr>) -> Option<Vec<RoomSummary>> {
    if !debug {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(file?).ok()?).ok()
}

/// The saved careers the list in `file` holds, in a `debug` build.
pub(super) fn careers(debug: bool, file: Option<&OsStr>) -> Option<Vec<Career>> {
    if !debug {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(file?).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use swofty_core::online::multiplayer::types::{Phase, StepState};

    use super::{FIXTURES, careers, fixture, refusal, room, rooms};

    const ANSWER: &str = r#"{
        "state": {"phase": {"phase": "in_lobby"}, "host": true, "members": [], "mismatches": [],
                  "lobby_connected": true, "content": {"host": null, "owns_f1_2026": {}}},
        "steps": [{"id": "account", "state": "done"}, {"id": "build", "state": "active", "detail": "addons"}],
        "steward_url": "http://127.0.0.1:51234/?t=ab"
    }"#;

    #[test]
    fn only_a_debug_build_previews_a_room() {
        let dir = std::env::temp_dir().join(format!("swofty-room-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("room.json");
        std::fs::write(&file, ANSWER).unwrap();

        assert!(room(false, Some(file.as_os_str())).is_none(), "a release build");
        let (state, preview) = room(true, Some(file.as_os_str())).expect("a debug build");
        assert_eq!(state.phase, Phase::InLobby);
        assert!(state.host);
        assert_eq!(state.steps.len(), 2);
        assert_eq!(state.steps[1].state, StepState::Active);
        assert_eq!(preview.steward.as_deref(), Some("http://127.0.0.1:51234/?t=ab"));
        assert!(room(true, None).is_none());
        assert!(room(true, Some(dir.join("missing.json").as_os_str())).is_none());
        std::fs::write(&file, "{").unwrap();
        assert!(room(true, Some(file.as_os_str())).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_a_debug_build_previews_the_room_list() {
        let dir = std::env::temp_dir().join(format!("swofty-rooms-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("rooms.json");
        std::fs::write(
            &file,
            r#"[{"code":"ABC123","name":"Sunday league","host":{"id":"u1","name":"swofty"},
                "members":3,"max_members":20,"category":"f1_2025"}]"#,
        )
        .unwrap();
        assert!(rooms(false, Some(file.as_os_str())).is_none(), "a release build");
        let list = rooms(true, Some(file.as_os_str())).expect("a debug build");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].max_members, 20);
        assert!(rooms(true, None).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_a_debug_build_previews_the_saved_careers() {
        let dir = std::env::temp_dir().join(format!("swofty-careers-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("careers.json");
        std::fs::write(
            &file,
            r#"[{"career_id":"4411","updated_at":1796700000,"version":12,"owner":"u1",
                "members":[{"user_id":"u1","name":"Ana"},{"user_id":"u2","name":"Max"}],"room":null}]"#,
        )
        .unwrap();
        assert!(
            careers(false, Some(file.as_os_str())).is_none(),
            "a release build"
        );
        let list = careers(true, Some(file.as_os_str())).expect("a debug build");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].members.len(), 2);
        assert!(careers(true, None).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_career_fixtures_are_career_rooms() {
        use swofty_core::online::multiplayer::client::state_of;
        for (name, host, career) in [
            ("career-starting", true, None),
            ("career-setup", true, None),
            ("career-host", true, None),
            ("career-continue", true, Some("4411")),
            ("career-back", true, Some("4411")),
            ("career-partner-waiting", false, Some("4411")),
            ("career-partner-new", false, None),
            ("career-partner", false, Some("4411")),
            ("career-playing", false, Some("4411")),
        ] {
            let state = state_of(fixture(name).unwrap()).unwrap();
            let room = state.room.as_ref().unwrap();
            assert!(room.is_career(), "{name}");
            assert_eq!(state.host, host, "{name}");
            assert_eq!(room.career_id.as_deref(), career, "{name}");
            assert_eq!(room.max_members, 2, "{name}");
            assert!(state.problem.is_none(), "{name}: a wait is no problem");
            assert!(
                state.steps.iter().all(|s| s.state != StepState::Failed),
                "{name}: and stops no step"
            );
        }
        let count = FIXTURES.iter().filter(|n| n.starts_with("career-")).count();
        assert_eq!(count, 9, "every career fixture is checked here");
    }

    #[test]
    fn a_preview_with_no_room_says_whether_it_was_asked_for_on_the_co_op_page() {
        let named = |name: &str| room(true, Some(std::ffi::OsStr::new(name))).unwrap();
        let (state, refused) = named("module-outdated");
        assert!(state.room.is_none());
        assert!(
            refused.coop,
            "a co-op room an older session module was turned away from"
        );
        assert!(!named("addons-missing").1.coop);
        assert!(
            !named("career-host").1.coop,
            "a previewed room says what it is itself"
        );
        assert_eq!(
            refusal(
                true,
                Some("your Discord account does not have Co-op access".into())
            )
            .as_deref(),
            Some("your Discord account does not have Co-op access")
        );
        assert_eq!(refusal(true, Some("  ".into())), None);
        assert_eq!(
            refusal(false, Some("refused".into())),
            None,
            "a release build reads none"
        );
    }
}
