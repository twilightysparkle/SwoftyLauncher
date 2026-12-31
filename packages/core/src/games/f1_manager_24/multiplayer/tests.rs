use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use md5::{Digest, Md5};
use serde_json::{Value, json};

use super::host::{ADDON_ID, FILES, answer, install, set_bridge};
use super::{
    AddonAt, Career, Got, Here, Keep, LastDays, Link, Listed, ListedCareer, Live, Look, MissingAddon, NotGot,
    OpenSeat, REPLACED, Refusal, Room, RoomAddons, RoomCareer, START_GRACE, SUMMARY_MAX, SaveAt, Standing,
    choose_args, edit_summary, get_room_addon, get_room_addon_from, missing_room_addons, off_in_room,
    own_track_ids, play_own, play_room_set, session_set, stated_addons,
};
use crate::games::f1_manager_24::addons::{OPTIONS_FILE, Store};
use crate::games::f1_manager_24::career::Db;
use crate::games::f1_manager_24::career::tests::fixture_db;
use crate::games::f1_manager_24::saves::gvas::Value as G;
use crate::games::f1_manager_24::saves::tests::{career_file, temp};
use crate::games::f1_manager_24::saves::{self, BACKUPS};
use crate::online::modules::{Kind, Unavailable};

fn md5(bytes: &[u8]) -> String {
    crate::game_folder::baseline::hex(&Md5::digest(bytes))
}

fn b64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

fn unb64(v: &Value) -> Vec<u8> {
    STANDARD.decode(v.as_str().unwrap()).unwrap()
}

#[test]
fn the_module_reads_a_saves_databases_and_description() {
    let db = fixture_db();
    let sav = career_file([&db, b"older", b"oldest"]);
    let got = answer(&json!({ "op": "save.decode", "sav": b64(&sav) })).unwrap();
    assert_eq!(unb64(&got["db"]), db);
    assert_eq!(unb64(&got["older"]["0"]), b"older");
    assert_eq!(unb64(&got["older"]["1"]), b"oldest");
    assert_eq!(got["meta"]["checksum"], md5(&db));
    assert_eq!(got["meta"]["day"], 45737);
    let refused = answer(&json!({ "op": "save.decode", "sav": b64(b"not a save") })).unwrap_err();
    assert!(!refused.is_empty());
}

#[test]
fn a_write_keeps_a_backup_describes_the_career_seats_the_older_copies_and_sets_each_checksum() {
    let dir = temp("mp-host-write");
    let (root, path) = (dir.join("data"), dir.join("save3.sav"));
    let db = fixture_db();
    let sav = career_file([&db, b"older", b"oldest"]);
    std::fs::write(&path, b"what was there").unwrap();
    let edited = {
        let d = Db::open(&db).unwrap();
        d.conn
            .execute_batch("UPDATE Player SET FirstName = 'Hal', LastName = 'Member', TeamID = 1; UPDATE Player_State SET Day = 45740;")
            .unwrap();
        d.bytes().unwrap()
    };
    let got = answer(&json!({
        "op": "save.write",
        "root": root,
        "path": path,
        "sav": b64(&sav),
        "db": b64(&edited),
        "older": { "0": b64(b"older"), "1": b64(b"oldest moved") },
        "describe": true,
        "backups": { "team": 1, "first": "Hal", "last": "Member", "key": "[TeamName_F1_Ferrari]" },
    }))
    .unwrap();
    let back = saves::read(&path).unwrap();
    assert_eq!(back.db, edited);
    assert_eq!(back.older, [b"older".to_vec(), b"oldest moved".to_vec()]);
    let meta = back.meta().unwrap();
    assert_eq!(
        (
            meta.first_name.as_str(),
            meta.last_name.as_str(),
            meta.team_id,
            meta.day
        ),
        ("Hal", "Member", 1, 45740)
    );
    assert_eq!(meta.team, "[TeamName_F1_Ferrari]");
    assert_eq!(meta.checksum, md5(&edited));
    assert_eq!(
        got["meta"]["checksum"],
        md5(&edited),
        "the answer is the description written"
    );
    for (i, older) in back.older.iter().enumerate() {
        let block = back.gvas.get("m_metadataBackup", i as i32).unwrap();
        assert_eq!(block.field("TeamID").and_then(G::int), Some(1));
        assert_eq!(block.field("FirstName").and_then(G::str), Some("Hal"));
        assert_eq!(
            block.field("Team").and_then(G::str),
            Some("[TeamName_F1_Ferrari]")
        );
        assert_eq!(
            block.field("Checksum").and_then(G::str),
            Some(md5(older).as_str())
        );
    }
    let kept = saves::backups(&root);
    assert_eq!(kept.len(), 1);
    assert!(kept[0].starts_with(root.join(BACKUPS)));
    assert_eq!(std::fs::read(&kept[0]).unwrap(), b"what was there");

    let plain = answer(&json!({
        "op": "save.write",
        "root": root,
        "path": dir.join("save4.sav"),
        "sav": b64(&sav),
        "db": b64(&db),
        "older": { "0": b64(b"older"), "1": b64(b"oldest") },
        "describe": false,
        "backups": null,
    }))
    .unwrap();
    assert_eq!(
        std::fs::read(dir.join("save4.sav")).unwrap(),
        sav,
        "an unchanged save is written back byte for byte"
    );
    assert_eq!(plain["meta"]["first_name"], "Test", "and isn't described again");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_module_peeks_at_and_lists_the_saves() {
    let dir = temp("mp-host-list");
    let db = fixture_db();
    std::fs::write(dir.join("save0.sav"), career_file([&db, b"older", b"oldest"])).unwrap();
    std::fs::write(dir.join("notes.txt"), b"not a save").unwrap();
    let meta = answer(&json!({ "op": "save.peek", "path": dir.join("save0.sav") })).unwrap();
    assert_eq!(meta["checksum"], md5(&db));
    let listed = answer(&json!({ "op": "saves.list", "dir": dir })).unwrap();
    let listed = listed.as_array().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["name"], "save0");
    assert_eq!(listed[0]["meta"]["day"], 45737);
    assert!(answer(&json!({ "op": "save.peek", "path": dir.join("notes.txt") })).is_err());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_multiplayer_addon_goes_in_and_out_and_takes_the_bridge() {
    let root = temp("mp-host-addon");
    answer(&json!({ "op": "addon", "root": root, "on": true })).unwrap();
    let store = Store::new(&root);
    assert!(store.enabled().contains(&ADDON_ID.to_owned()));
    assert!(store.addons_dir().join(ADDON_ID).join("swofty.json").is_file());
    answer(&json!({ "op": "addon.bridge", "root": root, "url": "http://127.0.0.1:47820/swofty/mp/x" }))
        .unwrap();
    let options = store.addon_data_dir(ADDON_ID).join(OPTIONS_FILE);
    let read: Value = crate::read_json(&options).unwrap();
    assert_eq!(read["bridge"], "http://127.0.0.1:47820/swofty/mp/x");
    let before = std::fs::metadata(&options).unwrap().modified().unwrap();
    set_bridge(&root, "http://127.0.0.1:47820/swofty/mp/x").unwrap();
    assert_eq!(std::fs::metadata(&options).unwrap().modified().unwrap(), before);
    install(&root, false).unwrap();
    assert!(!store.enabled().contains(&ADDON_ID.to_owned()));
    assert!(answer(&json!({ "op": "nope" })).unwrap_err().contains("nope"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_page_reads_the_modules_room_look_and_live_state() {
    let room: Room = serde_json::from_value(json!({
        "code": "F1-ABC123",
        "host": false,
        "user": "200",
        "team": 3,
        "team_name": "Red Bull Racing",
        "version": 4,
        "ledger": ["ab"],
        "members": [{ "user": "100", "name": "Host", "host": true, "team": 2, "waiting": false,
                      "standing": "host", "team_name": "McLaren" }],
        "team_names": { "1": "Ferrari" },
    }))
    .unwrap();
    assert_eq!(room.team_name.as_deref(), Some("Red Bull Racing"));
    assert_eq!(room.members[0].standing, Standing::Host);
    assert_eq!(room.members[0].team_name.as_deref(), Some("McLaren"));
    let look: Look = serde_json::from_value(json!({
        "code": "F1-ABC123", "name": "", "host": "Host", "shared": true, "problems": [],
        "taken": { "2": "Host" }, "teams": {},
        "choices": [{ "team": 1, "name": "Ferrari", "taken": null }, { "team": 2, "name": "McLaren", "taken": "Host" }],
    }))
    .unwrap();
    assert_eq!(look.choices[1].taken.as_deref(), Some("Host"));
    let live: Live = serde_json::from_value(json!({
        "link": { "state": "down", "why": "the room's live connection dropped" },
        "online": { "100": true },
        "busy": false,
        "syncs": 3,
    }))
    .unwrap();
    assert_eq!(
        live.link,
        Some(Link::Down("the room's live connection dropped".into()))
    );
    let none: Live = serde_json::from_value(json!({ "link": null, "online": {}, "busy": false })).unwrap();
    assert_eq!((none.link, none.link_code), (None, None));
    let elsewhere: Live = serde_json::from_value(json!({
        "link": { "state": "closed", "why": "opened on another computer" }, "link_code": "replaced", "online": {},
    }))
    .unwrap();
    assert_eq!(elsewhere.link_code.as_deref(), Some(REPLACED));
}

#[test]
fn the_room_list_and_view_read_each_players_team_the_careers_place_and_the_open_seats() {
    let listed: Listed = serde_json::from_value(json!({
        "code": "F1-ABC123", "name": "Room", "game": "f1_manager_24", "host": { "id": "100", "name": "Host" },
        "members": 2, "max_members": 10,
        "players": [{ "id": "100", "name": "Host", "host": true, "team": 2 },
                    { "id": "200", "name": "Kai", "avatar": null, "host": false, "friend": true }],
        "career": { "season": 2025, "round": 9, "rounds": 24, "day": 45802, "addon_count": 3 },
    }))
    .unwrap();
    assert_eq!(listed.players[0].team, Some(2));
    assert!(listed.players[1].friend && listed.players[1].team.is_none());
    assert_eq!(
        listed.career,
        Some(ListedCareer {
            season: Some(2025),
            round: Some(9),
            rounds: Some(24),
            day: Some(45802),
            addon_count: Some(3),
        })
    );
    let older: Listed = serde_json::from_value(json!({
        "code": "F1-ABC123", "name": "", "host": { "id": "100", "name": "Host" }, "members": 1, "max_members": 10,
    }))
    .unwrap();
    assert!(older.players.is_empty() && older.career.is_none());
    let room: Room = serde_json::from_value(json!({
        "code": "F1-ABC123", "host": true, "user": "100", "members": [],
        "open_seats": [{ "team": 3, "name": "Red Bull Racing" }],
    }))
    .unwrap();
    assert_eq!(
        room.open_seats,
        Some(vec![OpenSeat {
            team: 3,
            name: "Red Bull Racing".into(),
        }])
    );
    let unknown: Room = serde_json::from_value(json!({ "code": "F1-ABC123", "members": [] })).unwrap();
    assert_eq!(unknown.open_seats, None);
}

#[test]
fn a_room_says_what_play_opens_and_not_again_as_a_warning() {
    let line = "Play opens the room's career by itself";
    let room: Room = serde_json::from_value(json!({
        "code": "F1-ABC123", "host": true, "user": "100", "members": [], "warnings": ["the tutorial is on", line],
        "loads": { "slot": "save4", "team": "McLaren", "date": "2024-03-03", "line": line },
    }))
    .unwrap();
    let loads = room.loads.as_ref().unwrap();
    assert_eq!((loads.slot.as_str(), loads.team.as_str()), ("save4", "McLaren"));
    assert_eq!(loads.date.as_deref(), Some("2024-03-03"));
    assert_eq!(room.told().collect::<Vec<_>>(), ["the tutorial is on"]);

    let older: Room =
        serde_json::from_value(json!({ "code": "F1-ABC123", "members": [], "warnings": [line] })).unwrap();
    assert_eq!(older.loads, None);
    assert_eq!(older.told().collect::<Vec<_>>(), [line]);
}

#[test]
fn a_host_is_asked_which_save_goes_on_and_not_again_as_a_warning() {
    let line = "The room's save and this PC's save are different.";
    let room: Room = serde_json::from_value(json!({
        "code": "F1-ABC123", "host": true, "members": [], "warnings": [line, "the tutorial is on"],
        "save_missing": true,
        "choice": { "save": "aa11", "line": line,
                    "room": { "day": 45748, "race": { "day": 45746, "track": 2 } },
                    "pc": { "day": null, "race": null } },
    }))
    .unwrap();
    let choice = room.choice.as_ref().unwrap();
    assert_eq!((choice.save.as_str(), choice.room.day), ("aa11", Some(45_748)));
    assert_eq!(choice.room.race.as_ref().unwrap().track, Some(2));
    assert_eq!(choice.pc, SaveAt::default(), "a save that can't be read");
    assert_eq!(room.told().collect::<Vec<_>>(), ["the tutorial is on"]);
    assert!(room.save_missing);

    let none: Room = serde_json::from_value(
        json!({ "code": "F1-ABC123", "members": [], "choice": null, "warnings": [line] }),
    )
    .unwrap();
    assert_eq!((none.choice.as_ref(), none.save_missing), (None, false));
    assert_eq!(none.told().collect::<Vec<_>>(), [line]);

    for (keep, word) in [(Keep::ThisPc, "this_pc"), (Keep::Room, "room")] {
        let args = choose_args("t", &Here::default(), keep, &choice.save);
        assert_eq!((&args["keep"], &args["save"]), (&json!(word), &json!("aa11")));
    }
}

#[test]
fn a_module_the_server_refuses_reads_as_no_access_and_none_on_the_server_as_unsupported() {
    let refused = |why: &str, status| Unavailable {
        why: why.into(),
        kind: Kind::Refused,
        status,
        broke_off: false,
        fault: None,
    };
    assert_eq!(
        Refusal::of(&refused("needs the beta role", 0)).reason,
        "not_allowed"
    );
    let none = Refusal::of(&refused("none published", 0));
    assert_eq!(none.reason, "unsupported");
    assert!(none.message.contains("doesn't offer"), "{}", none.message);
    assert_eq!(Refusal::of(&refused("your sign-in expired", 401)).reason, "");
    let away = Unavailable {
        why: "couldn't reach the server".into(),
        kind: Kind::Unreachable,
        status: 0,
        broke_off: false,
        fault: None,
    };
    assert_eq!(Refusal::of(&away).reason, "");
}

#[test]
fn the_rooms_record_names_the_room_a_save_belongs_to_until_the_room_is_left() {
    let root = crate::games::f1_manager_24::saves::tests::temp("room-of-save");
    let slot = root.join("save4.sav");
    let of = |key: &str, path: &Path| super::room_of_save(&root, key, path);
    assert_eq!(of("K1", &slot), None, "in no room");
    let file = root.join(super::ROOM_RECORD);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        json!({ "code": "F1-ABC123", "slot": slot, "career_key": "K1", "host": true }).to_string(),
    )
    .unwrap();
    assert_eq!(of("K9", &slot).as_deref(), Some("F1-ABC123"));
    assert_eq!(of("K1", &root.join("autosave.sav")).as_deref(), Some("F1-ABC123"));
    assert_eq!(of("K2", &root.join("save5.sav")), None);
    assert_eq!(of("", &root.join("save5.sav")), None);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(of("K1", &slot), None);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_db_editor_edits_a_room_career_only_as_its_host_on_the_rooms_save() {
    let slot = PathBuf::from("/saves/save1.sav");
    let room = |host| Room {
        host,
        slot: Some(slot.clone()),
        career_key: Some("K1".into()),
        host_edits: true,
        ..Room::default()
    };
    let other = Path::new("/saves/autosave.sav");
    assert_eq!(RoomCareer::of(None, "K1", &slot), RoomCareer::Not);
    assert_eq!(RoomCareer::of(Some(&room(true)), "K2", other), RoomCareer::Not);
    assert_eq!(RoomCareer::of(Some(&room(true)), "K1", &slot), RoomCareer::Host);
    assert_eq!(RoomCareer::of(Some(&room(true)), "K1", other), RoomCareer::Copy);
    assert_eq!(
        RoomCareer::of(Some(&room(false)), "K1", other),
        RoomCareer::Member
    );
    assert_eq!(
        RoomCareer::of(Some(&room(false)), "K9", &slot),
        RoomCareer::Member
    );
    assert!(RoomCareer::Member.read_only() && RoomCareer::Copy.read_only());
    assert!(!RoomCareer::Host.read_only() && !RoomCareer::Not.read_only());
    let read: Room = serde_json::from_value(json!({
        "code": "F1-ABC123", "host": true, "career_key": "K1", "editing": 1700000000,
        "edits": [{ "version": 4, "at": 1700000001, "summary": "Ferrari: balance" }],
    }))
    .unwrap();
    assert_eq!(read.career_key.as_deref(), Some("K1"));
    assert_eq!(read.editing, Some(1700000000));
    assert_eq!(read.edits[0].summary, "Ferrari: balance");
}

#[test]
fn a_room_from_the_first_published_module_leaves_the_db_editor_as_it_was() {
    let slot = Path::new("/saves/save1.sav");
    let first = |host: bool| -> Room {
        serde_json::from_value(json!({
            "code": "F1-ABC123", "name": "Room", "host": host, "user": "100", "career": "c1",
            "career_key": "K1", "slot": slot, "team": 2, "team_name": "Ferrari", "version": 3,
            "members": [], "warnings": [], "status": "", "at": 0,
        }))
        .unwrap()
    };
    for host in [true, false] {
        let room = first(host);
        assert!(!room.host_edits && room.editing.is_none() && room.edits.is_empty());
        assert_eq!(RoomCareer::of(Some(&room), "K1", slot), RoomCareer::Not);
        assert_eq!(
            RoomCareer::of(Some(&room), "K1", Path::new("/saves/autosave.sav")),
            RoomCareer::Not
        );
    }
    let mut now = first(true);
    now.host_edits = true;
    assert_eq!(RoomCareer::of(Some(&now), "K1", slot), RoomCareer::Host);
}

#[test]
fn a_room_arms_native_only_through_a_grant_while_its_live_session_starts_or_runs() {
    use super::grant::{self, Opened, Window};
    use crate::games::f1_manager_24::native;
    let game = temp("mp-native-grant").join("game");
    let needed = [
        "career.live",
        "career.flow",
        "career.humans",
        "race.read",
        "race.control",
        "race.puppet",
    ];
    let listed: Vec<String> = needed.iter().map(|c| (*c).to_owned()).collect();
    let ask =
        |room: &str| json!({ "op": "native.grant", "capabilities": needed, "room": room, "life_s": 43200 });
    let now = 1_800_000_000;
    let window = Window::default();
    assert!(grant::answer(&json!({ "op": "saves.list" }), &window, &listed, now).is_none());
    let refused = grant::answer(&ask("F1-ABC123"), &window, &listed, now)
        .unwrap()
        .unwrap_err();
    assert!(refused.contains("no room session"), "{refused}");

    let published: Room = serde_json::from_value(json!({
        "code": "F1-ABC123", "name": "Room", "host": true, "user": "100", "career": "c1",
        "career_key": "K1", "slot": "/saves/save1.sav", "team": 2, "team_name": "Ferrari", "version": 3,
        "members": [], "warnings": [], "status": "", "at": 0, "host_edits": true, "room_addons": true,
    }))
    .unwrap();
    assert!(!published.live);
    assert_eq!(
        Opened::of(Some(&published), &game),
        None,
        "a module that doesn't run live sessions opens nothing"
    );
    window.open(Opened::of(Some(&published), &game));
    assert!(
        grant::answer(&ask("F1-ABC123"), &window, &listed, now)
            .unwrap()
            .is_err()
    );
    assert!(native::read_grant(&game).is_none());

    let mut live = published.clone();
    live.live = true;
    window.open(Opened::of(Some(&live), &game));
    let got = grant::answer(&ask("F1-ABC123"), &window, &listed, now)
        .unwrap()
        .unwrap();
    let g = native::read_grant(&game).unwrap();
    assert_eq!(got["nonce"], g.nonce.as_str());
    assert_eq!(got["expires"], now + native::GRANT_LIFE);
    assert_eq!(
        g.capabilities,
        ["career.live", "career.humans", "race.control", "race.puppet"],
        "the grant carries the session-scoped ones; arm.json arms the rest of the list"
    );
    assert_eq!(g.room.as_deref(), Some("F1-ABC123"));
    assert!(g.is_for(&game));

    let other = grant::answer(&ask("F1-XYZ999"), &window, &listed, now)
        .unwrap()
        .unwrap_err();
    assert!(other.contains("F1-ABC123"), "{other}");
    let fewer = &listed[..5];
    let unlisted = grant::answer(&ask("F1-ABC123"), &window, fewer, now)
        .unwrap()
        .unwrap_err();
    assert!(unlisted.contains("race.puppet"), "{unlisted}");
    let phase_1 = grant::answer(&ask("F1-ABC123"), &window, &[], now)
        .unwrap()
        .unwrap_err();
    assert!(
        phase_1.contains("doesn't list"),
        "an addon with no native list arms nothing: {phase_1}"
    );
    let read_only = json!({ "op": "native.grant", "capabilities": ["race.read"], "room": "F1-ABC123" });
    assert!(grant::answer(&read_only, &window, &listed, now).unwrap().is_err());

    let revoked = grant::answer(&json!({ "op": "native.revoke" }), &window, &listed, now)
        .unwrap()
        .unwrap();
    assert_eq!(revoked["revoked"], true);
    assert!(native::read_grant(&game).is_none());

    grant::answer(&ask("F1-ABC123"), &window, &listed, now)
        .unwrap()
        .unwrap();
    assert_eq!(window.end(), ["took the room session's native grant out"]);
    assert!(
        native::read_grant(&game).is_none(),
        "the session's end takes it out"
    );
    assert!(
        grant::answer(&ask("F1-ABC123"), &window, &listed, now)
            .unwrap()
            .is_err(),
        "and no grant is written after it"
    );
    assert!(window.end().is_empty());
}

#[test]
fn a_room_and_a_look_from_the_first_published_module_have_no_room_addons() {
    let room: Room = serde_json::from_value(json!({
        "code": "F1-ABC123", "name": "Room", "host": true, "user": "100", "career": "c1",
        "career_key": "K1", "slot": "/saves/save1.sav", "team": 2, "team_name": "Ferrari", "version": 3,
        "members": [], "warnings": [], "status": "", "at": 0,
    }))
    .unwrap();
    assert!(!room.room_addons && room.addons.is_empty() && room.played_set().is_empty());
    let mut kept = room.clone();
    kept.addons = vec![AddonAt {
        id: "a.track".into(),
        version: "0.1.4".into(),
    }];
    assert!(
        kept.played_set().is_empty(),
        "a set without the flag is never played"
    );
    kept.room_addons = true;
    assert_eq!(kept.played_set(), kept.addons.as_slice());
    let look: Look = serde_json::from_value(json!({
        "code": "F1-ABC123", "name": "Room", "host": "Host", "shared": true, "teams": {}, "taken": {},
        "problems": ["turn on the host's addons first, at the host's versions: a.track 0.1.4"],
        "choices": [{ "team": 1, "name": "Ferrari", "taken": null }],
    }))
    .unwrap();
    assert!(!look.room_addons);
}

#[test]
fn an_edits_summary_names_each_change_once_and_counts_the_rest() {
    assert_eq!(edit_summary([]), "");
    assert_eq!(
        edit_summary([
            "Ferrari: Balance",
            " ",
            "Lewis Hamilton: Cornering",
            "Ferrari: Balance"
        ]),
        "Ferrari: Balance; Lewis Hamilton: Cornering"
    );
    let many: Vec<String> = (1..=9).map(|i| format!("Change {i}")).collect();
    assert_eq!(
        edit_summary(many.iter().map(String::as_str)),
        "Change 1; Change 2; Change 3; Change 4; Change 5; Change 6; and 3 more"
    );
    let long = "x".repeat(SUMMARY_MAX + 50);
    let cut = edit_summary([long.as_str()]);
    assert_eq!(cut.chars().count(), SUMMARY_MAX);
    assert!(cut.ends_with('…'));
}

/// Installs a small F1 Manager 2024 addon `id` at `version` into the store of `data`, off.
fn installed(data: &Path, id: &str, version: &str) {
    let src = data.with_file_name(format!("src-{id}"));
    std::fs::create_dir_all(src.join(format!("ui/swofty/addons/{id}"))).unwrap();
    std::fs::write(
        src.join("swofty.json"),
        json!({
            "id": id, "name": id, "version": version, "author": "swofty",
            "compat": { "game": "f1_manager_24" }, "kind": ["ui"],
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        src.join(format!("ui/swofty/addons/{id}/main.js")),
        b"define([], function () {});",
    )
    .unwrap();
    let store = Store::new(data);
    store.install_folder(&src, None).unwrap();
    store.set_enabled(id, false).unwrap();
}

fn at(id: &str, version: &str) -> AddonAt {
    AddonAt {
        id: id.into(),
        version: version.into(),
    }
}

#[test]
fn a_room_addon_installed_here_at_the_rooms_version_is_left_as_it_is() {
    let data = temp("mp-room-addons").join("data");
    installed(&data, "a.track", "0.1.4");
    let store = Store::new(&data);
    assert!(store.on().is_empty());
    let set = [at("a.track", "0.1.4"), at("b.cars", "1.0.0")];
    assert_eq!(
        missing_room_addons(&data, &set),
        [MissingAddon {
            id: "b.cars".into(),
            version: "1.0.0".into(),
            have: None,
        }]
    );
    let missing = MissingAddon {
        id: "a.track".into(),
        version: "0.1.4".into(),
        have: None,
    };
    assert_eq!(
        get_room_addon(&data, None, &missing, false, &|got| panic!(
            "nothing to get: {got:?}"
        ))
        .unwrap(),
        "a.track 0.1.4 is here already"
    );
    assert!(store.on().is_empty(), "the player's own profile stays as it was");
    let read: RoomAddons = serde_json::from_value(json!({
        "addons": [{ "id": "a.track", "version": "0.1.4" }],
        "missing": [{ "id": "a.track", "version": "0.1.4", "have": "0.1.3" }],
        "other": [],
    }))
    .unwrap();
    assert_eq!(read.missing[0].have.as_deref(), Some("0.1.3"));
}

#[test]
fn the_rooms_older_version_goes_in_for_a_newer_one_and_touches_no_other_addon() {
    let data = temp("mp-room-older").join("data");
    installed(&data, "a.track", "0.1.5");
    installed(&data, "own.hud", "4.0.0");
    let store = Store::new(&data);
    store.set_enabled("own.hud", true).unwrap();
    let set = [at("a.track", "0.1.4")];
    assert_eq!(missing_room_addons(&data, &set)[0].have.as_deref(), Some("0.1.5"));
    installed(&data, "a.track", "0.1.4");
    assert!(missing_room_addons(&data, &set).is_empty());
    let own = [at("own.hud", "4.0.0")];
    assert!(missing_room_addons(&data, &own).is_empty());
    let on: Vec<String> = store.on().into_iter().map(|a| a.manifest.id).collect();
    assert_eq!(on, ["own.hud"]);
}

#[test]
fn a_copy_the_registry_does_not_have_is_replaced_only_on_a_click() {
    use crate::catalog::{Addon, Trouble};
    let data = temp("mp-room-own").join("data");
    installed(&data, "a.track", "0.1.5");
    let main = Store::new(&data)
        .addons_dir()
        .join("a.track/ui/swofty/addons/a.track/main.js");
    std::fs::write(&main, b"mine").unwrap();
    // Not the listed file, so a download fails at its first try.
    let url = serve(b"not a zip".to_vec());
    let lists = |versions: &[&str]| -> Addon {
        let versions: Vec<Value> = versions
            .iter()
            .map(|v| json!({ "version": v, "size": 9, "sha256": "00", "url": url }))
            .collect();
        serde_json::from_value(json!({ "id": "a.track", "name": "A", "versions": versions })).unwrap()
    };
    let get = |clicked: bool, says: Result<Addon, Trouble>| {
        let found = std::cell::Cell::new(false);
        let lacks = missing_room_addons(&data, &[at("a.track", "0.1.4")]).remove(0);
        let got = get_room_addon_from(
            &data,
            &lacks,
            clicked,
            &|got| found.set(found.get() || matches!(got, Got::Found { .. })),
            || says,
        );
        assert_eq!(std::fs::read(&main).unwrap(), b"mine");
        (got.unwrap_err(), found.get())
    };

    let (why, download) = get(false, Ok(lists(&["0.1.4", "0.1.3"])));
    assert!(matches!(&why, NotGot::Own(e) if e.contains("0.1.5")), "{why:?}");
    assert!(!download);
    let (why, download) = get(false, Err(Trouble::Offline("no answer".into())));
    assert!(
        matches!(why, NotGot::Offline(_)) && !download,
        "nobody can say whose it is"
    );
    let (why, download) = get(false, Err(Trouble::Failed("http://x: HTTP 404".into())));
    assert!(matches!(why, NotGot::Unlisted(_)) && !download);
    for says in [
        Err(Trouble::Failed("http://x: HTTP 404".into())),
        Ok(lists(&["0.1.5"])),
    ] {
        let (why, download) = get(true, says);
        assert!(
            matches!(why, NotGot::Unlisted(_)) && !download,
            "a click brings nothing the registry doesn't have: {why:?}"
        );
    }

    let (why, download) = get(true, Ok(lists(&["0.1.4"])));
    assert!(!matches!(why, NotGot::Own(_)) && download, "the click: {why:?}");
    let (why, download) = get(false, Ok(lists(&["0.1.4", "0.1.5"])));
    assert!(
        !matches!(why, NotGot::Own(_)) && download,
        "the registry's own: {why:?}"
    );

    std::fs::write(Store::new(&data).addons_dir().join("a.track/swofty.json"), b"{").unwrap();
    let (why, download) = get(false, Ok(lists(&["0.1.4", "0.1.5"])));
    assert!(
        matches!(why, NotGot::Own(_)) && !download,
        "half written: {why:?}"
    );
}

/// A zip of the F1 Manager 2024 addon `id` at `version`, whose code is `code`.
fn zipped(id: &str, version: &str, code: &[u8]) -> Vec<u8> {
    let manifest = json!({
        "id": id, "name": id, "version": version, "author": "swofty",
        "compat": { "game": "f1_manager_24" }, "kind": ["ui"],
    });
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in [
        ("swofty.json".to_owned(), manifest.to_string().as_bytes()),
        (format!("ui/swofty/addons/{id}/main.js"), code),
    ] {
        z.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut z, bytes).unwrap();
    }
    z.finish().unwrap().into_inner()
}

/// Serves `body` to every request, and gives its address.
fn serve(body: Vec<u8>) -> String {
    use std::io::{BufRead, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/a.zip", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 2 {
                line.clear();
            }
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).ok();
            stream.write_all(&body).ok();
            stream.shutdown(std::net::Shutdown::Write).ok();
            std::io::copy(&mut reader, &mut std::io::sink()).ok();
        }
    });
    url
}

#[test]
fn an_edited_copy_with_a_listed_number_survives_every_later_version_of_a_room() {
    let data = temp("mp-room-edited").join("data");
    installed(&data, "a.track", "0.1.5");
    let store = Store::new(&data);
    let here = store.addons_dir().join("a.track");
    let main = |dir: &Path| dir.join("ui/swofty/addons/a.track/main.js");
    let code = |dir: &Path| String::from_utf8(std::fs::read(main(dir)).unwrap()).unwrap();
    let edit = |code: &str| std::fs::write(main(&here), code).unwrap();
    let listed = |v: &str| {
        let zip = zipped("a.track", v, v.as_bytes());
        json!({
            "version": v, "size": zip.len(),
            "sha256": crate::game_folder::baseline::sha256_bytes(&zip),
            "url": serve(zip),
        })
    };
    let addon = json!({
        "id": "a.track", "name": "A",
        "versions": [listed("0.1.4"), listed("0.1.5"), listed("0.1.6")],
    });
    let room = |v: &str| {
        let lacks = missing_room_addons(&data, &[at("a.track", v)]).remove(0);
        let kept = std::cell::RefCell::new(None);
        let report = |got| {
            if let Got::Kept(at) = got {
                *kept.borrow_mut() = Some(at);
            }
        };
        let fetch = || Ok(serde_json::from_value(addon.clone()).unwrap());
        get_room_addon_from(&data, &lacks, false, &report, fetch).unwrap();
        assert_eq!(code(&here), v, "the room's");
        kept.into_inner()
    };

    edit("mine");
    let first = room("0.1.4").expect("the player hears where it is");
    assert_eq!(
        first.parent(),
        Some(&*crate::store::replaced::dir(&data, "f1_manager_24"))
    );
    assert_eq!(room("0.1.6"), None, "the host updated: the room's own went");
    assert_eq!(room("0.1.5"), None, "a second room");
    assert_eq!(code(&first), "mine");

    edit("mine again");
    let second = room("0.1.6").expect("edited since");
    assert_eq!(room("0.1.4"), None);
    assert_eq!((&*code(&first), &*code(&second)), ("mine", "mine again"));

    let (addons, unreadable) = store.read();
    assert!(unreadable.is_empty() && addons.len() == 1, "no addon of its own");
    assert!(missing_room_addons(&data, &[at("a.track", "0.1.4")]).is_empty());
    crate::games::recover_interrupted_installs(&data);
    assert_eq!((&*code(&first), &*code(&second)), ("mine", "mine again"));

    store.install_folder(&first, None).unwrap();
    assert_eq!(code(&here), "mine");
    assert_eq!(store.read().0[0].manifest.version.to_string(), "0.1.5");
}

#[test]
fn a_newer_version_here_is_told_by_its_number() {
    let lacks = |have: Option<&str>| MissingAddon {
        id: "a".into(),
        version: "1.9.0".into(),
        have: have.map(str::to_owned),
    };
    assert!(lacks(Some("1.10.0")).newer_here());
    assert!(!lacks(Some("1.8.9")).newer_here());
    assert!(!lacks(None).newer_here());
}

#[test]
fn why_a_room_addon_did_not_get_here_is_told_by_kind() {
    let io = |kind| crate::Error::Io {
        path: "a.zip".into(),
        source: std::io::Error::from(kind),
    };
    let full = NotGot::of(&io(std::io::ErrorKind::StorageFull));
    assert!(
        matches!(&full, NotGot::DiskFull(e) if e.contains("a.zip")),
        "{full:?}"
    );
    assert!(matches!(
        NotGot::of(&io(std::io::ErrorKind::PermissionDenied)),
        NotGot::Failed(_)
    ));
    assert!(matches!(
        NotGot::of(&io(std::io::ErrorKind::CrossesDevices)),
        NotGot::Own(_)
    ));
    let broke = crate::Error::Other(format!("{}\n(host: reset)", crate::updates::transfer::ADVICE));
    assert!(matches!(NotGot::of(&broke), NotGot::Offline(_)));
    for text in [
        "the download from host stayed below 50 KB in 30 s, 3 times; check your connection or VPN",
        "https://host/a.zip: HTTP 503 after 4 attempts",
    ] {
        assert!(matches!(
            NotGot::of(&crate::Error::Other(text.into())),
            NotGot::Offline(_)
        ));
    }
    let gone = NotGot::of(&crate::Error::Other("https://host/a.zip: HTTP 404".into()));
    assert!(matches!(gone, NotGot::Unlisted(_)));
    let other = NotGot::of(&crate::Error::Other("SHA-256 mismatch".into()));
    assert_eq!(other.detail(), "SHA-256 mismatch");
}

#[test]
fn a_room_session_plays_exactly_the_rooms_addons_and_gives_the_players_back_after() {
    let data = temp("mp-room-session").join("data");
    for (id, v) in [("a.track", "0.1.4"), ("b.cars", "1.0.0"), ("c.mine", "2.0.0")] {
        installed(&data, id, v);
    }
    installed(&data, ADDON_ID, "1.0.0");
    let store = Store::new(&data);
    for id in ["b.cars", "c.mine", ADDON_ID] {
        store.set_enabled(id, true).unwrap();
    }
    let own = store.active_profile();
    let on = |s: &Store| -> Vec<String> {
        let mut ids: Vec<String> = s.on().into_iter().map(|a| a.manifest.id).collect();
        ids.sort();
        ids
    };
    let mine = on(&store);

    let e = play_room_set(&data, &[at("a.track", "0.1.5")], 1000).unwrap_err();
    assert!(
        e.contains("Get room addons") && e.contains("a.track 0.1.5"),
        "{e}"
    );
    assert_eq!(on(&store), mine, "nothing changes when an addon is missing");

    let lines = play_room_set(&data, &[at("a.track", "0.1.4"), at("b.cars", "1.0.0")], 1000).unwrap();
    assert_eq!(on(&store), ["a.track", "b.cars", ADDON_ID]);
    assert!(
        lines.iter().any(|l| l == "off for the session: c.mine"),
        "{lines:?}"
    );
    let here = Here::read(&data, &data, None);
    assert_eq!(
        here.installed.len(),
        3,
        "the multiplayer addon left out: {:?}",
        here.installed
    );

    assert!(
        play_own(&data, false, 1000 + START_GRACE - 1).is_empty(),
        "a start is under way"
    );
    play_room_set(&data, &[at("a.track", "0.1.4")], 1010).unwrap();
    assert_eq!(
        on(&store),
        ["a.track", ADDON_ID],
        "a second start keeps the profile to go back to"
    );
    assert!(
        play_own(&data, false, 1000 + START_GRACE).is_empty(),
        "the second start's grace counts"
    );
    let back = play_own(&data, false, 1010 + START_GRACE);
    assert_eq!(back.len(), 1, "{back:?}");
    assert_eq!(store.active_profile(), own);
    assert_eq!(on(&store), mine, "the player's addons are back");
    assert!(play_own(&data, true, 5000).is_empty(), "once");

    play_room_set(&data, &[at("b.cars", "1.0.0")], 6000).unwrap();
    play_own(&data, true, 6001);
    assert_eq!(on(&store), mine, "the session's end gives them back at once");
}

/// A data folder with two addons on, one off and the in-game Multiplayer addon.
fn with_own_addons(name: &str) -> (PathBuf, Vec<String>) {
    let data = temp(name).join("data");
    for (id, v) in [("a.track", "0.1.4"), ("b.cars", "1.0.0"), ("c.mine", "2.0.0")] {
        installed(&data, id, v);
    }
    installed(&data, ADDON_ID, "1.0.0");
    let store = Store::new(&data);
    for id in ["b.cars", "c.mine", ADDON_ID] {
        store.set_enabled(id, true).unwrap();
    }
    let mine = on_in(&data);
    (data, mine)
}

fn on_in(data: &Path) -> Vec<String> {
    let on = Store::new(data).on();
    on.into_iter().map(|a| a.manifest.id).collect()
}

#[test]
fn a_room_that_states_no_addons_plays_without_the_players_own() {
    let (data, mine) = with_own_addons("mp-room-empty");
    let set = session_set(&[], false, || stated_addons(&json!({ "addons": [] }))).unwrap();
    assert!(set.is_empty());
    assert_eq!(off_in_room(&data, &set).len(), 2);
    let lines = play_room_set(&data, &set, 1000).unwrap();
    assert_eq!(on_in(&data), [ADDON_ID]);
    assert_eq!(lines[0], "the room plays without addons");
    assert_eq!(
        off_in_room(&data, &set).len(),
        2,
        "told while the session runs too"
    );
    assert_eq!(play_own(&data, true, 1001).len(), 1);
    assert_eq!(on_in(&data), mine, "put back as they were");
}

#[test]
fn a_room_whose_addons_nobody_knows_changes_nothing() {
    let unknown = [
        json!({}),
        json!({ "addons": null }),
        json!({ "addons": "none" }),
        json!({ "addons": [{ "id": "a.track" }] }),
        json!(null),
    ];
    for meta in unknown {
        assert_eq!(stated_addons(&meta), None, "{meta}");
        assert_eq!(session_set(&[], false, || stated_addons(&meta)), None, "{meta}");
        assert_eq!(session_set(&[], true, || stated_addons(&meta)), None, "{meta}");
    }
    assert_eq!(
        session_set(&[], false, || None),
        None,
        "the server wasn't reached"
    );
}

#[test]
fn the_players_addons_come_back_after_a_restart_from_a_room_without_addons() {
    let (data, mine) = with_own_addons("mp-room-empty-restart");
    play_room_set(&data, &[], 1000).unwrap();
    // The launcher that started the session is gone; the next one only has the data folder.
    assert!(play_own(&data, false, 1000 + START_GRACE - 1).is_empty());
    assert_eq!(play_own(&data, false, 1000 + START_GRACE).len(), 1);
    assert_eq!(on_in(&data), mine);

    // It also went away before it wrote which profile the session left, and the player starts the room again.
    play_room_set(&data, &[], 2000).unwrap();
    std::fs::remove_file(
        Store::new(&data)
            .addon_data_dir(ADDON_ID)
            .join("room-session.json"),
    )
    .unwrap();
    play_room_set(&data, &[], 2001).unwrap();
    play_own(&data, true, 2002);
    assert_eq!(on_in(&data), mine);
}

#[test]
fn a_host_plays_its_room_without_addons_and_keeps_its_own_for_later() {
    let (data, mine) = with_own_addons("mp-room-empty-host");
    let states = |addons: Value| move || stated_addons(&json!({ "addons": addons }));
    let set = session_set(&[], true, states(json!([]))).unwrap();
    play_room_set(&data, &set, 1000).unwrap();
    assert_eq!(on_in(&data), [ADDON_ID]);
    play_own(&data, true, 1001);
    assert_eq!(on_in(&data), mine);

    let had = json!([{ "id": "b.cars", "version": "1.0.0" }]);
    assert_eq!(
        session_set(&[], true, states(had.clone())),
        None,
        "its own addons of then are no set of the room"
    );
    assert_eq!(
        session_set(&[], false, states(had)).unwrap(),
        [at("b.cars", "1.0.0")],
        "a guest plays what the host's version has"
    );
    let kept = [at("a.track", "0.1.4")];
    let asked = || -> Option<Vec<AddonAt>> { panic!("the room's set is known") };
    assert_eq!(session_set(&kept, true, asked).unwrap(), kept);
}

#[test]
fn lent_track_ids_are_used_for_the_rooms_addons_only() {
    crate::games::f1_manager_24::native::switch_api_on_for_test();
    use crate::games::f1_manager_24::tracks::ids;
    let (data, _) = with_own_addons("mp-room-lent-ids");
    let lent = data.join("games/f1_manager_24").join(ids::LENT_FILE);
    play_room_set(&data, &[], 1000).unwrap();
    ids::lend(&data, &[("a.track/fuji".to_owned(), 71u8)].into()).unwrap();
    own_track_ids(&data).unwrap();
    assert!(lent.is_file(), "the room's own start keeps them");

    play_own(&data, true, 1001);
    assert!(!lent.exists());
    // The session's end could not remove them, or was never seen.
    ids::lend(&data, &[("a.track/fuji".to_owned(), 71u8)].into()).unwrap();
    own_track_ids(&data).unwrap();
    assert!(!lent.exists(), "any other start takes them back first");

    std::fs::create_dir_all(lent.join("in the way")).unwrap();
    assert!(own_track_ids(&data).is_err(), "or it is refused");
}

#[test]
fn a_second_play_without_the_session_end_still_goes_back_to_the_players_own_profile() {
    use crate::online::multiplayer::matching::ROOM_PROFILE;
    let data = temp("mp-room-second-play").join("data");
    for (id, v) in [("a.track", "0.1.4"), ("c.mine", "2.0.0")] {
        installed(&data, id, v);
    }
    let store = Store::new(&data);
    store.create_profile("Mine", None).unwrap();
    store.switch_profile("Mine").unwrap();
    store.set_enabled("c.mine", true).unwrap();
    let ids = ["a.track".to_owned()];
    assert_eq!(store.play_room_profile(ROOM_PROFILE, &ids).unwrap(), "Mine");
    assert_eq!(store.active_profile(), ROOM_PROFILE);
    assert_eq!(
        store.play_room_profile(ROOM_PROFILE, &ids).unwrap(),
        "Mine",
        "a second Play keeps the player's own profile, not the room's"
    );

    play_room_set(&data, &[at("a.track", "0.1.4")], 1000).unwrap();
    play_room_set(&data, &[at("a.track", "0.1.4")], 1001).unwrap();
    assert_eq!(play_own(&data, true, 1002).len(), 1);
    assert_eq!(store.active_profile(), "Mine");
    let on: Vec<String> = store.on().into_iter().map(|a| a.manifest.id).collect();
    assert_eq!(on, ["c.mine"], "the player's own addons are back");

    store.play_room_profile(ROOM_PROFILE, &ids).unwrap();
    store.delete_profile("Mine").unwrap();
    assert_eq!(
        store.play_room_profile(ROOM_PROFILE, &ids).unwrap(),
        crate::games::store::profiles::DEFAULT_PROFILE,
        "a deleted own profile falls back to the default one"
    );
}

#[test]
fn every_addon_script_and_style_is_installed() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../games/f1_manager_24/addons/multiplayer/ui/swofty/addons/swofty.f1m-multiplayer");
    let mut files = Vec::new();
    for sub in ["", "mp/"] {
        for entry in std::fs::read_dir(dir.join(sub)).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            if name.ends_with(".js") || name.ends_with(".css") {
                files.push(format!("{sub}{name}"));
            }
        }
    }
    assert!(
        files.len() > 1,
        "the addon's scripts are read from {}",
        dir.display()
    );
    for name in files {
        let installed = format!("ui/swofty/addons/swofty.f1m-multiplayer/{name}");
        assert!(
            FILES.iter().any(|(rel, _)| *rel == installed),
            "{name} is in the addon folder but not in host.rs FILES, so the game would never install it"
        );
    }
}

#[test]
fn a_settle_loads_the_module_with_the_signed_in_token_unless_the_server_cleared_no_game_here() {
    use crate::online::server::sign_in::Session;
    let session = |games: serde_json::Value| -> Session {
        serde_json::from_value(
            json!({ "token": "tok", "name": "n", "allowed": true, "allowed_games": games }),
        )
        .unwrap()
    };
    let yes = session(json!({ "f1_manager_24": true }));
    assert_eq!(super::settle_token(Some(&yes)).as_deref(), Some("tok"));
    let unsaid = session(json!({}));
    assert_eq!(super::settle_token(Some(&unsaid)).as_deref(), Some("tok"));
    let no = session(json!({ "f1_manager_24": false }));
    assert_eq!(super::settle_token(Some(&no)), None);
    assert_eq!(super::settle_token(None), None);
}

#[test]
fn a_settle_loads_the_module_only_when_a_room_journal_is_on_disk() {
    let root = std::env::temp_dir().join(format!("swofty-f1m-settle-journal-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(&root).unwrap();
    let mut loads = 0;
    let mut load = || {
        loads += 1;
        Some(1u8)
    };
    assert_eq!(super::module_for_settle(&root, None, &mut load), None);
    assert_eq!(super::module_for_settle(&root, Some(7u8), &mut load), Some(7));
    let journal = super::solo_journal(&root);
    std::fs::create_dir_all(journal.parent().unwrap()).unwrap();
    std::fs::write(&journal, b"{}").unwrap();
    assert_eq!(super::module_for_settle(&root, None, &mut load), Some(1));
    std::fs::remove_dir_all(&root).ok();
    assert_eq!(
        loads, 1,
        "no load without a journal, and none when already loaded"
    );
}

/// A launcher closed, or crashed, with the room's game open: the next one takes that game up, and no other.
#[test]
fn the_rooms_game_an_earlier_launcher_left_open_is_taken_up() {
    use super::attach::{Left, find_with};
    use crate::games::f1_manager_24::native::{self, Owner};
    use crate::games::f1_manager_24::play::{self, Running, Session};
    let dir = temp("mp-attach");
    let (root, game, dist) = (dir.join("data"), dir.join("game"), dir.join("dist"));
    let now = crate::catalog::now_secs();
    let core = |folder: &std::path::Path, bytes: &[u8]| {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join(native::CORE), bytes).unwrap();
    };
    core(&native::native_dir(&game), b"core 1");
    core(&dist.join("swofty").join("native"), b"core 1");
    let room = Room {
        code: "F1-ABC123".into(),
        career: Some("1".into()),
        live: true,
        ..Room::default()
    };
    let session = Store::new(&root).sessions_dir().join("20260101-000000");
    std::fs::create_dir_all(&session).unwrap();
    let record = |game_dir: &std::path::Path| Session {
        launcher: "1.0.0".into(),
        game_dir: game_dir.to_owned(),
        started: now,
        addons: Vec::new(),
        applied: Vec::new(),
    };
    crate::write_json(&session.join(play::SESSION_FILE), &record(&game)).unwrap();
    let written = native::write_grant(&game, &["career.live"], Some("F1-ABC123"), now, 3600).unwrap();
    native::start_session(&game, &session, now).unwrap();
    let grant_of = |owner: Option<Owner>| {
        let grant = native::Grant {
            owner,
            ..native::read_grant(&game).unwrap()
        };
        crate::write_json(&native::grant_path(&game), &grant).unwrap();
    };
    let gone = Owner {
        pid: u32::MAX - 1,
        started: 1,
    };
    grant_of(Some(gone.clone()));
    let started = |secs: i64| {
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs((now + secs) as u64);
        [Running {
            pid: 42,
            inner: true,
            started: Some(at),
        }]
    };
    let open = started(5);
    let find =
        |room: &Room, running: &[Running]| find_with(&root, &game, room, now + 60, running, Some(&dist));

    match find(&room, &open) {
        Left::Game(found) => {
            assert_eq!(found.started.pid(), 42);
            assert_eq!(found.started.session, session);
            assert_eq!(
                found.grant.nonce, written.nonce,
                "the game knows no other until it starts again"
            );
            native::take_grant(&game, &found.grant).unwrap();
        }
        other => panic!("{other:?}"),
    }
    let mine = native::read_grant(&game).unwrap();
    assert_eq!((mine.nonce, mine.owner), (written.nonce, Owner::current()));
    assert!(
        matches!(find(&room, &open), Left::Game(_)),
        "a new sign-in takes it up again"
    );
    grant_of(Some(gone));

    assert!(matches!(find(&room, &[]), Left::Nothing), "the game closed");
    assert!(
        matches!(find(&room, &started(-3600)), Left::Nothing),
        "a game from before the room's start"
    );
    let other = Room {
        code: "F1-XYZ999".into(),
        ..room.clone()
    };
    assert!(matches!(find(&other, &open), Left::Nothing), "another room");
    let older = Room {
        live: false,
        ..room.clone()
    };
    assert!(matches!(find(&older, &open), Left::Nothing));

    core(&native::native_dir(&game), b"core 0");
    assert!(matches!(find(&room, &open), Left::OtherCore));
    assert!(matches!(
        find_with(&root, &game, &room, now + 60, &open, None),
        Left::OtherCore
    ));
    core(&native::native_dir(&game), b"core 1");

    crate::write_json(&session.join(play::SESSION_FILE), &record(&dir)).unwrap();
    assert!(
        matches!(find(&room, &open), Left::Nothing),
        "another copy's session"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_game_whose_launcher_still_runs_is_left_to_it() {
    use super::attach::{Left, find_with};
    use crate::games::f1_manager_24::native::{self, Owner};
    use crate::games::f1_manager_24::play::Running;
    let game = temp("mp-attach-held").join("game");
    let now = crate::catalog::now_secs();
    let mut other = std::process::Command::new("sleep").arg("30").spawn().unwrap();
    let started = crate::platform::process::started_at(other.id()).unwrap();
    let mut grant = native::grant(&["career.live"], Some("F1-ABC123"), now, 3600).unwrap();
    grant.game = Some(game.display().to_string());
    grant.owner = Some(Owner {
        pid: other.id(),
        started: started.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64,
    });
    std::fs::create_dir_all(native::native_dir(&game)).unwrap();
    crate::write_json(&native::grant_path(&game), &grant).unwrap();
    let room = Room {
        code: "F1-ABC123".into(),
        career: Some("1".into()),
        live: true,
        ..Room::default()
    };
    let open = [Running {
        pid: 42,
        inner: true,
        started: Some(std::time::SystemTime::now()),
    }];
    let found = find_with(&game, &game, &room, now, &open, None);
    other.kill().ok();
    other.wait().ok();
    assert!(matches!(found, Left::Held), "{found:?}");
    let found = find_with(&game, &game, &room, now, &open, None);
    assert!(matches!(found, Left::OtherCore), "{found:?}");
}

#[test]
fn the_log_says_which_room_module_was_asked_for_and_what_came_back() {
    use super::{ModuleLog, asked_line};
    let none = Unavailable {
        why: "none published".into(),
        kind: Kind::Refused,
        status: 0,
        broke_off: false,
        fault: None,
    };
    let busy = Unavailable {
        why: "too many requests".into(),
        kind: Kind::Unreachable,
        status: 429,
        broke_off: false,
        fault: None,
    };
    let asked = "asked the server for room module mp-f1m-launcher number 7";
    assert_eq!(
        asked_line(7, Some("1.2.3"), None),
        format!("{asked}: version 1.2.3")
    );
    assert_eq!(
        asked_line(7, None, Some(&none)),
        format!("{asked}: none: none published")
    );
    assert_eq!(
        asked_line(7, None, Some(&busy)),
        format!("{asked}: none: too many requests (HTTP 429)")
    );
    assert_eq!(
        asked_line(7, Some("1.2.3"), Some(&none)),
        format!("{asked}: version 1.2.3, which did not load: none published")
    );
    let mut lines = ModuleLog {
        waiting: Vec::new(),
        last: None,
    };
    for line in ["none", "none", "found", "none"] {
        lines.add(line.into());
    }
    assert_eq!(lines.waiting, ["none", "found", "none"]);
}

#[test]
fn the_steam_build_is_told_only_of_the_copy_steam_installed() {
    let root = std::env::temp_dir().join(format!("swofty-f1m-steam-build-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let steam = root.join("steam");
    let own = steam.join("steamapps/common/F1 Manager 2024");
    let epic = root.join("epic/F1Manager2024");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::create_dir_all(&epic).unwrap();
    std::fs::write(
        steam.join("steamapps/appmanifest_2591280.acf"),
        r#""AppState" { "appid" "2591280" "installdir" "F1 Manager 2024" "buildid" "17356935" }"#,
    )
    .unwrap();
    let roots = [steam];
    assert_eq!(super::steam_build(Some(&own), &roots), Some(17_356_935));
    assert_eq!(super::steam_build(None, &roots), Some(17_356_935));
    assert_eq!(
        super::steam_build(Some(&epic), &roots),
        None,
        "an Epic Games copy of a version nobody knows"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_kept_career_reads_its_players_and_room_with_and_without_when_it_changed() {
    let live: Career = serde_json::from_value(json!({
        "career_id": "123456789012", "owner": "100", "owned": true, "version": 7, "meta": { "day": 45354 },
        "save": { "size": 1, "sha256": "ab" }, "room": null, "edits": [],
        "members": [{ "user_id": "100", "name": "Host", "owner": true, "save": null }],
    }))
    .unwrap();
    assert!(live.owned && live.room.is_none() && live.updated_at == 0);
    assert_eq!(live.save.unwrap().sha256, "ab");
    assert!(live.members.len() == 1 && live.members[0].owner && live.members[0].name == "Host");
    let later: Career = serde_json::from_value(json!({
        "career_id": "1", "room": "F1-ABC123", "updated_at": 1_766_000_000,
    }))
    .unwrap();
    assert_eq!(later.room.as_deref(), Some("F1-ABC123"));
    assert_eq!(later.updated_at, 1_766_000_000);
    assert_eq!(later.save, None);
}

#[test]
fn only_a_module_with_the_choice_says_how_days_arrive() {
    let room = |v: Value| serde_json::from_value::<Room>(v).unwrap().days_in_place;
    assert_eq!(room(json!({ "code": "F1-AAAAAA" })), None);
    assert_eq!(room(json!({ "days_in_place": false })), Some(false));
    assert_eq!(room(json!({ "days_in_place": true })), Some(true));
}

#[test]
fn leaving_reads_the_days_that_stay_on_this_computer_and_an_older_modules_answer() {
    let of = |last: Value| LastDays::of(json!({ "last_days": last }));
    let behind =
        of(json!({ "day": 45357, "saved": false, "server_day": 45354, "slot": "save4", "why": "busy" }));
    let behind = behind.unwrap();
    assert!(!behind.saved && behind.day == 45357 && behind.slot.as_deref() == Some("save4"));
    assert_eq!(behind.why.as_deref(), Some("busy"));
    assert!(
        of(json!({ "day": 45357, "saved": true, "slot": null, "why": null }))
            .unwrap()
            .saved
    );
    assert_eq!(of(Value::Null), None);
    assert_eq!(LastDays::of(Value::Null), None);
}

#[test]
fn the_hosts_kept_save_is_named_by_its_day_and_checksum() {
    let root = temp("mp-kept-save");
    assert_eq!(super::kept_save(&root), None);
    let path = root.join(super::KEPT_SAVE);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let bytes = career_file([b"main database", b"older one", b"oldest"]);
    std::fs::write(&path, &bytes).unwrap();
    let kept = super::kept_save(&root).unwrap();
    assert_eq!(kept.day, 45737);
    assert_eq!(kept.sha256, crate::game_folder::baseline::sha256_bytes(&bytes));
    std::fs::write(&path, &bytes[..40]).unwrap();
    assert_eq!(super::kept_save(&root), None);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_careers_come_with_their_limit_and_an_older_modules_list_without_one() {
    let career = json!({ "career_id": "1", "owned": true, "can": "delete" });
    let new =
        super::careers_of(json!({ "careers": [career], "limit": 30, "storage": { "used": 5, "limit": 9 } }))
            .unwrap();
    assert_eq!((new.careers.len(), new.limit), (1, Some(30)));
    assert_eq!(new.storage.map(|s| (s.used, s.limit)), Some((5, 9)));
    assert_eq!(new.careers[0].can.as_deref(), Some("delete"));
    let old = super::careers_of(json!([{ "career_id": "1" }, { "career_id": "2" }])).unwrap();
    assert_eq!((old.careers.len(), old.limit), (2, None));
    assert_eq!(old.careers[0].can, None);
    let unsaid = super::careers_of(json!({ "careers": [], "limit": null })).unwrap();
    assert_eq!((unsaid.limit, unsaid.storage), (None, None));
    assert!(super::careers_of(json!("no")).is_err());
}

#[test]
fn a_limit_a_later_server_says_differently_never_costs_the_list() {
    let said = |limit: serde_json::Value, storage: serde_json::Value, can: serde_json::Value| {
        let career = json!({ "career_id": "1", "can": can });
        super::careers_of(json!({ "careers": [career], "limit": limit, "storage": storage })).unwrap()
    };
    for (limit, storage) in [
        (json!(30.5), json!({ "used": 5 })),
        (json!("30"), json!({ "limit": 9 })),
        (json!(-1), json!(7)),
        (json!({ "own": 10 }), json!({ "used": "5", "limit": 9 })),
        (json!(null), json!(null)),
    ] {
        let got = said(limit, storage, json!(["delete"]));
        assert_eq!((got.careers.len(), got.limit, got.storage), (1, None, None));
        assert_eq!(got.careers[0].can, None);
    }
    let more = said(
        json!(30),
        json!({ "used": 5, "limit": 9, "soft": 7 }),
        json!("leave"),
    );
    assert_eq!((more.limit, more.storage.map(|s| s.used)), (Some(30), Some(5)));
    assert_eq!(more.careers[0].can.as_deref(), Some("leave"));
}
