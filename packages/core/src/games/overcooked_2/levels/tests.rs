use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::api::{Client, Level, Sort};
use super::*;
use crate::games::overcooked_2::inbox::{self, Command, Event};

struct Tree(PathBuf);

impl Tree {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("swofty-oc2-levels-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn level(&self, rel: &str, id: &str, name: &str, version: u32) -> PathBuf {
        self.file(
            &format!("{rel}/level.json"),
            level_json(id, name, version).as_bytes(),
        );
        self.file(&format!("{rel}/thumbnail.png"), &png());
        self.0.join(rel)
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&[0u8; 64]);
    bytes
}

fn level_value(id: &str, name: &str, version: u32) -> serde_json::Value {
    serde_json::json!({
        "schema": 1,
        "game": "overcooked_2",
        "id": id,
        "name": name,
        "description": "Two kitchens, one hatch.",
        "author": "swofty",
        "version": version,
        "base": { "scene": "Scene_World1_Level1", "title": "1-1" },
        "players": { "min": 1, "max": 4 },
        "time_limit": 180,
        "core": ">=0.2.0",
        "layout": { "objects": [{ "kind": "counter", "x": 3 }], "removals": [] }
    })
}

fn level_json(id: &str, name: &str, version: u32) -> String {
    level_value(id, name, version).to_string()
}

const ID: &str = "a1b2c3d4e5f6";
const OTHER: &str = "0123456789ab";

#[test]
fn the_contract_envelope_reads_and_the_layout_is_left_to_the_core() {
    let e = parse(level_json(ID, "Pass the Plates", 3).as_bytes()).unwrap();
    assert_eq!(e.id, ID);
    assert_eq!(e.name, "Pass the Plates");
    assert_eq!(e.version, 3);
    assert_eq!(e.base.scene, "Scene_World1_Level1");
    assert_eq!(e.kitchen(), "1-1");
    assert_eq!(e.players, Players { min: 1, max: 4 });
    assert_eq!(e.time_limit, Some(180));
    assert_eq!(e.core.as_deref(), Some(">=0.2.0"));
    let back = serde_json::to_value(&e).unwrap();
    assert!(back.get("layout").is_none());
}

#[test]
fn an_envelope_off_the_contract_is_refused_with_why() {
    let refused = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut v = level_value(ID, "L", 1);
        edit(&mut v);
        parse(v.to_string().as_bytes()).unwrap_err().to_string()
    };
    assert!(refused(&|v| v["id"] = "A1B2C3D4E5F6".into()).contains("is not a level id"));
    assert!(refused(&|v| v["id"] = "a1b2c3".into()).contains("is not a level id"));
    assert!(refused(&|v| v["id"] = "../../etc/xx".into()).contains("is not a level id"));
    assert!(refused(&|v| v["game"] = "f1_25".into()).contains("not overcooked_2"));
    assert!(refused(&|v| v["schema"] = 3.into()).contains("update the launcher"));
    assert!(refused(&|v| v["schema"] = 0.into()).contains("not 1 to 2"));
    let addon = |id: &str| serde_json::json!({"id": id, "version": "1.0.0"});
    assert!(refused(&|v| v["addons"] = serde_json::json!([addon("a.b"), addon("a.b")])).contains("twice"));
    assert!(refused(&|v| v["addons"] = serde_json::json!([addon("../x")])).contains("not an addon id"));
    assert!(
        refused(&|v| v["addons"] = (0..17).map(|i| addon(&format!("a{i}"))).collect()).contains("at most 16")
    );
    assert!(
        refused(&|v| v["addons"] = serde_json::json!([{"id": "a", "version": "one"}]))
            .contains("not a level")
    );
    assert!(refused(&|v| v["name"] = " ".into()).contains("has no name"));
    assert!(refused(&|v| v["version"] = 0.into()).contains("no version"));
    assert!(refused(&|v| v["base"]["scene"] = "".into()).contains("no base kitchen"));
    assert!(refused(&|v| v["players"] = serde_json::json!({"min": 3, "max": 2})).contains("1 to 4"));
    assert!(refused(&|v| v["players"] = serde_json::json!({"min": 1, "max": 5})).contains("1 to 4"));
    assert!(refused(&|v| v["core"] = "soon".into()).contains("not a version range"));
    assert!(parse(b"{").unwrap_err().to_string().contains("not a level"));
    let mut e = parse(level_json(ID, "L", 1).as_bytes()).unwrap();
    e.base.title = String::new();
    assert_eq!(e.kitchen(), "Scene_World1_Level1");
}

#[test]
fn a_thumbnail_must_be_a_png_under_its_limit_and_a_level_json_under_its() {
    let t = Tree::new("limits");
    let dir = t.level("l", ID, "L", 1);
    assert_eq!(thumbnail(&dir).unwrap(), Some(dir.join("thumbnail.png")));
    t.file("l/thumbnail.png", b"GIF89a....");
    assert!(thumbnail(&dir).unwrap_err().to_string().contains("is not a PNG"));
    let mut big = png();
    big.resize(THUMBNAIL_LIMIT as usize + 1, 0);
    t.file("l/thumbnail.png", &big);
    assert!(thumbnail(&dir).unwrap_err().to_string().contains("over the"));
    std::fs::remove_file(dir.join("thumbnail.png")).unwrap();
    assert_eq!(thumbnail(&dir).unwrap(), None);
    let mut padded = level_value(ID, "L", 1);
    padded["layout"]["pad"] = "x".repeat(LEVEL_LIMIT as usize).into();
    t.file("l/level.json", padded.to_string().as_bytes());
    assert!(read(&dir).unwrap_err().to_string().contains("over the"));
}

#[test]
fn the_store_lists_mine_then_downloaded_by_name_and_the_broken_ones_apart() {
    let t = Tree::new("store");
    let store = Store::new(&t.0);
    assert_eq!(store.dir, t.0.join("games/overcooked_2/levels"));
    store.ensure().unwrap();
    assert!(store.dir_of(Origin::Mine).is_dir() && store.dir_of(Origin::Downloaded).is_dir());
    t.level("games/overcooked_2/levels/mine/zeta", ID, "Zeta", 2);
    t.level(
        "games/overcooked_2/levels/mine/b00000000000",
        "b00000000000",
        "alpha",
        1,
    );
    t.level(
        "games/overcooked_2/levels/downloaded/0123456789ab",
        OTHER,
        "Middle",
        4,
    );
    t.level(
        "games/overcooked_2/levels/downloaded/cccccccccccc",
        "dddddddddddd",
        "Wrong",
        1,
    );
    t.file(
        "games/overcooked_2/levels/downloaded/eeeeeeeeeeee/level.json",
        b"{}",
    );
    t.file(
        "games/overcooked_2/levels/downloaded/.staging-1-0/level.json",
        b"{}",
    );
    let (levels, unreadable) = store.read();
    let names: Vec<(&str, Origin)> = levels
        .iter()
        .map(|l| (l.envelope.name.as_str(), l.origin))
        .collect();
    assert_eq!(
        names,
        [
            ("alpha", Origin::Mine),
            ("Zeta", Origin::Mine),
            ("Middle", Origin::Downloaded)
        ]
    );
    assert!(levels[0].thumbnail.as_ref().is_some_and(|p| p.is_file()));
    let broken: Vec<&str> = unreadable.iter().map(|u| u.id.as_str()).collect();
    assert_eq!(broken, ["cccccccccccc", "eeeeeeeeeeee"]);
    assert!(
        unreadable[0].reason.contains("holds level dddddddddddd"),
        "{}",
        unreadable[0].reason
    );
    assert_eq!(store.find(ID).unwrap().origin, Origin::Mine);
    assert_eq!(store.find(OTHER).unwrap().origin, Origin::Downloaded);
    assert!(store.find("ffffffffffff").is_none());
    assert!(store.find("../mine").is_none());
    t.level("games/overcooked_2/levels/downloaded/a1b2c3d4e5f6", ID, "Zeta", 1);
    assert_eq!(store.find(ID).unwrap().origin, Origin::Mine);
    assert_eq!(store.local(Origin::Downloaded, ID).unwrap().envelope.version, 1);
    store.remove_download(ID).unwrap();
    assert!(store.local(Origin::Downloaded, ID).is_none());
    assert!(store.remove_download(ID).is_err());
    assert!(store.remove_download("..").is_err());
    assert!(store.local(Origin::Mine, ID).is_some());
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn zip_names(bytes: &[u8]) -> Vec<String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..z.len())
        .map(|i| z.by_index(i).unwrap().name().unwrap().into_owned())
        .collect()
}

#[test]
fn a_level_packs_to_a_zip_of_its_two_files_and_installs_back_into_downloaded() {
    let t = Tree::new("pack");
    let dir = t.level("src/mine", ID, "Pass the Plates", 3);
    t.file("src/mine/notes.txt", b"left out");
    let (envelope, zip) = package::pack(&dir).unwrap();
    assert_eq!(envelope.version, 3);
    assert_eq!(zip_names(&zip), ["level.json", "thumbnail.png"]);
    let store = Store::new(&t.0.join("data"));
    let local = store.install(&zip, Some(ID)).unwrap();
    assert_eq!(local.origin, Origin::Downloaded);
    assert_eq!(local.dir, store.dir_of(Origin::Downloaded).join(ID));
    let copied: serde_json::Value =
        serde_json::from_slice(&std::fs::read(local.dir.join("level.json")).unwrap()).unwrap();
    assert_eq!(copied["layout"]["objects"][0]["kind"], "counter");
    assert_eq!(std::fs::read(local.dir.join("thumbnail.png")).unwrap(), png());
    let (_, newer) = {
        t.level("src/mine", ID, "Pass the Plates", 4);
        package::pack(&dir).unwrap()
    };
    assert_eq!(store.install(&newer, Some(ID)).unwrap().envelope.version, 4);
    let e = store.install(&newer, Some(OTHER)).unwrap_err().to_string();
    assert!(
        e.contains("the server lists level 0123456789ab, the download holds a1b2c3d4e5f6"),
        "{e}"
    );
    let left: Vec<_> = std::fs::read_dir(store.dir_of(Origin::Downloaded))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, [ID]);
    std::fs::remove_file(dir.join("thumbnail.png")).unwrap();
    assert!(
        package::pack(&dir)
            .unwrap_err()
            .to_string()
            .contains("has no thumbnail.png")
    );
}

#[test]
fn unpacking_takes_the_two_files_from_the_root_or_one_folder_and_refuses_the_rest() {
    let t = Tree::new("unpack");
    let json = level_json(ID, "L", 1);
    let foldered = zip_of(&[
        ("a1b2c3d4e5f6/level.json", json.as_bytes()),
        ("a1b2c3d4e5f6/thumbnail.png", &png()),
        ("a1b2c3d4e5f6/run.sh", b"#!/bin/sh"),
        ("../../evil/level.json", b"{}"),
    ]);
    package::unpack(&foldered, &t.0.join("one")).unwrap();
    let mut got: Vec<String> = std::fs::read_dir(t.0.join("one"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    got.sort();
    assert_eq!(got, ["level.json", "thumbnail.png"]);
    assert!(!t.0.join("evil").exists());
    let twice = zip_of(&[("level.json", json.as_bytes()), ("x/level.json", json.as_bytes())]);
    assert!(
        package::unpack(&twice, &t.0.join("two"))
            .unwrap_err()
            .to_string()
            .contains("twice")
    );
    let none = zip_of(&[("thumbnail.png", &png())]);
    assert!(
        package::unpack(&none, &t.0.join("three"))
            .unwrap_err()
            .to_string()
            .contains("no level.json")
    );
    let mut huge = png();
    huge.resize(THUMBNAIL_LIMIT as usize + 10, 0);
    let big = zip_of(&[("level.json", json.as_bytes()), ("thumbnail.png", &huge)]);
    assert!(
        package::unpack(&big, &t.0.join("four"))
            .unwrap_err()
            .to_string()
            .contains("limit")
    );
    assert!(package::unpack(b"not a zip", &t.0.join("five")).is_err());
}

#[derive(Debug, Clone, Default)]
struct Seen {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

type Reply = Box<dyn Fn(&Seen) -> (u16, Vec<u8>) + Send + Sync>;

fn serve(reply: Reply) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let reply = Arc::new(reply);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).ok();
            let mut parts = line.split_whitespace();
            let mut request = Seen {
                method: parts.next().unwrap_or_default().to_owned(),
                path: parts.next().unwrap_or_default().to_owned(),
                ..Seen::default()
            };
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) <= 2 {
                    break;
                }
                if let Some((k, v)) = header.trim_end().split_once(':') {
                    request.headers.push((k.trim().to_owned(), v.trim().to_owned()));
                }
            }
            let len: usize = request
                .header("content-length")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let mut body = vec![0; len];
            reader.read_exact(&mut body).ok();
            request.body = body;
            let (status, body) = reply(&request);
            log.lock().unwrap().push(request);
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).ok();
            stream.write_all(&body).ok();
            stream.flush().ok();
        }
    });
    (base, seen)
}

fn listed(id: &str, version: u32, zip: &[u8]) -> serde_json::Value {
    let mut v = level_value(id, "Pass the Plates", version);
    v.as_object_mut().unwrap().remove("layout");
    v["uploader"] = serde_json::json!({ "id": "123", "name": "swofty", "avatar": "abc" });
    v["uploaded"] = "2026-11-29T01:00:00Z".into();
    v["updated"] = "2026-11-29T02:00:00Z".into();
    v["downloads"] = 7.into();
    v["plays"] = 12.into();
    v["stars"] = 4.into();
    v["size"] = zip.len().into();
    v["sha256"] = crate::game_folder::baseline::sha256_bytes(zip).into();
    v
}

#[test]
fn the_client_lists_gets_and_downloads_checked_levels() {
    let t = Tree::new("client");
    let dir = t.level("src", ID, "Pass the Plates", 3);
    let (_, zip) = package::pack(&dir).unwrap();
    let good = listed(ID, 3, &zip);
    let mut liar = listed(OTHER, 1, &zip);
    liar["sha256"] = "00".repeat(32).into();
    let list = serde_json::json!({ "levels": [
        good.clone(), liar.clone(),
        { "id": "bad", "name": "x" },
        { "id": "ffffffffffff", "name": "F1", "game": "f1_25" },
    ] })
    .to_string();
    let body = zip.clone();
    let (base, seen) = serve(Box::new(move |r| match r.path.as_str() {
        p if p.starts_with("/v1/levels?") => (200, list.clone().into_bytes()),
        "/v1/levels/a1b2c3d4e5f6" => (200, good.to_string().into_bytes()),
        "/v1/levels/a1b2c3d4e5f6/download" | "/v1/levels/0123456789ab/download" => (200, body.clone()),
        _ => (404, br#"{"error":"no such level"}"#.to_vec()),
    }));
    let client = Client::new(format!("{base}/"), None);
    assert_eq!(client.base, base);
    let levels = client.list(Some("plates & co"), Some(Sort::Plays)).unwrap();
    let ids: Vec<&str> = levels.iter().map(Level::id).collect();
    assert_eq!(ids, [ID, OTHER]);
    let level = &levels[0];
    assert_eq!(level.author(), "swofty");
    assert_eq!(level.plays, 12);
    assert_eq!(level.stars, 4);
    assert_eq!(level.envelope.kitchen(), "1-1");
    assert_eq!(
        level.avatar().as_deref(),
        Some("https://cdn.discordapp.com/avatars/123/abc.png?size=128")
    );
    assert_eq!(client.get(ID).unwrap(), *level);
    let downloaded = client.download(level).unwrap();
    assert_eq!(downloaded, zip);
    let e = client.download(&levels[1]).unwrap_err().to_string();
    assert!(e.contains("the levels server lists"), "{e}");
    let e = client.get("ffffffffffff").unwrap_err();
    assert_eq!(e.status, 404);
    assert_eq!(e.message, "no such level (HTTP 404)");
    let paths: Vec<String> = seen.lock().unwrap().iter().map(|s| s.path.clone()).collect();
    assert_eq!(
        paths[0],
        "/v1/levels?game=overcooked_2&q=plates%20%26%20co&sort=plays"
    );
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .all(|s| s.header("authorization").is_none())
    );
    let thumb = client.thumbnail_url(level);
    assert!(
        thumb.starts_with(&format!("{base}/v1/levels/{ID}/thumbnail?v=3-")),
        "{thumb}"
    );
    assert_eq!(Sort::parse("new"), Some(Sort::New));
    assert_eq!(Sort::parse("best"), None);
}

#[test]
fn uploads_and_deletes_go_with_the_discord_sign_in_and_plays_without() {
    let t = Tree::new("upload");
    let dir = t.level("src", ID, "Pass the Plates", 3);
    let (_, zip) = package::pack(&dir).unwrap();
    let answer = listed(ID, 3, &zip).to_string();
    let (base, seen) = serve(Box::new(move |r| match (r.method.as_str(), r.path.as_str()) {
        ("POST", "/v1/levels") if r.header("authorization") == Some("Bearer tok") => {
            (200, answer.clone().into_bytes())
        }
        ("POST", "/v1/levels") => (409, b"{}".to_vec()),
        ("DELETE", _) => (204, Vec::new()),
        ("POST", "/v1/levels/a1b2c3d4e5f6/played") => (200, br#"{"plays":8,"counted":true}"#.to_vec()),
        _ => (404, Vec::new()),
    }));
    let signed_out = Client::new(&base, None);
    let e = signed_out.upload(&zip).unwrap_err();
    assert!(e.signed_out(), "{e}");
    assert!(signed_out.delete(ID).unwrap_err().signed_out());
    assert!(seen.lock().unwrap().is_empty());
    let client = Client::new(&base, Some("tok".into()));
    let uploaded = client.upload(&zip).unwrap();
    assert_eq!(uploaded.id(), ID);
    assert_eq!(uploaded.envelope.version, 3);
    client.delete(ID).unwrap();
    assert_eq!(
        signed_out.played(ID).unwrap(),
        api::Played {
            plays: 8,
            counted: true
        }
    );
    let e = Client::new(&base, Some("other".into())).upload(&zip).unwrap_err();
    assert_eq!(e.status, 409);
    assert!(
        e.message
            .contains("another player has uploaded a level with this id"),
        "{e}"
    );
    let seen = seen.lock().unwrap();
    let post = &seen[0];
    assert_eq!(post.header("authorization"), Some("Bearer tok"));
    let ct = post.header("content-type").unwrap();
    let boundary = ct.strip_prefix("multipart/form-data; boundary=").unwrap();
    let text = String::from_utf8_lossy(&post.body);
    assert!(text.starts_with(&format!("--{boundary}\r\n")));
    assert!(text.contains("name=\"file\"; filename=\"level.zip\"\r\nContent-Type: application/zip"));
    assert!(post.body.windows(zip.len()).any(|w| w == zip.as_slice()));
    assert_eq!(
        (seen[1].method.as_str(), seen[1].path.as_str()),
        ("DELETE", "/v1/levels/a1b2c3d4e5f6")
    );
    assert_eq!(seen[1].header("authorization"), Some("Bearer tok"));
    assert_eq!(seen[2].path, "/v1/levels/a1b2c3d4e5f6/played");
    assert_eq!(seen[2].header("authorization"), None);
    let insecure = Client::new("http://10.0.0.5:1", Some("tok".into()));
    assert!(
        insecure
            .upload(&zip)
            .unwrap_err()
            .message
            .contains("over plain http")
    );
}

#[test]
fn a_refusal_names_why_in_words() {
    let said = api::refusal(400, br#"{"error":"version must grow"}"#, None);
    assert_eq!(said.message, "version must grow (HTTP 400)");
    let banned = api::refusal(403, br#"{"error":"banned","reason":"griefing"}"#, None);
    assert_eq!(banned.message, "your account is banned: griefing");
    assert!(api::refusal(401, b"", None).signed_out());
    assert!(api::refusal(413, b"<html>", None).message.contains("bigger than"));
    assert_eq!(api::refusal(429, b"{}", Some(30)).retry_after, Some(30));
    let version = api::refusal(
        409,
        br#"{"error":"version 1 is not above 1","reason":"version"}"#,
        None,
    );
    assert!(
        version.message.starts_with("the server already has this version"),
        "{version}"
    );
    let taken = api::refusal(409, br#"{"error":"id taken","reason":"taken"}"#, None);
    assert!(taken.message.contains("another player"), "{taken}");
    let removed = api::refusal(403, br#"{"error":"removed","reason":"removed"}"#, None);
    assert!(removed.message.contains("an admin removed"), "{removed}");
    let addon = api::refusal(
        400,
        br#"{"error":"swofty.taco-stand 9.0.0 is not published","reason":"addon","addon":"swofty.taco-stand","version":"9.0.0"}"#,
        None,
    );
    assert_eq!(
        addon.message,
        "swofty.taco-stand 9.0.0 isn't published in the registry; a level's addons have to be published first (HTTP 400)"
    );
}

#[test]
fn commands_go_to_the_inbox_in_order_and_answers_come_from_the_outbox_once() {
    let t = Tree::new("inbox");
    let session = t.0.join("sessions/20261129-001502");
    let first = inbox::send(
        &session,
        &Command::PlayLevel {
            dir: PathBuf::from("/abs/levels/downloaded/a1b2c3d4e5f6"),
        },
    )
    .unwrap();
    let second = inbox::send(&session, &Command::OpenEditor { dir: None }).unwrap();
    assert_eq!(inbox::pending(&session), [first.clone(), second.clone()]);
    let name = first.file_name().unwrap().to_str().unwrap();
    let (ms, n) = name.trim_end_matches(".json").split_once('-').unwrap();
    assert!(
        ms.len() >= 13 && ms.parse::<u64>().is_ok() && n.parse::<u32>().is_ok(),
        "{name}"
    );
    assert_eq!(
        std::fs::read_dir(session.join("inbox")).unwrap().count(),
        2,
        "no .tmp is left"
    );
    let read = |p: &Path| serde_json::from_slice::<serde_json::Value>(&std::fs::read(p).unwrap()).unwrap();
    assert_eq!(
        read(&first),
        serde_json::json!({"cmd": "play_level", "dir": "/abs/levels/downloaded/a1b2c3d4e5f6"})
    );
    assert_eq!(read(&second), serde_json::json!({"cmd": "open_editor"}));
    let with_dir = serde_json::to_value(Command::OpenEditor {
        dir: Some("/abs/mine/x".into()),
    })
    .unwrap();
    assert_eq!(
        with_dir,
        serde_json::json!({"cmd": "open_editor", "dir": "/abs/mine/x"})
    );

    let outbox = session.join("outbox");
    t.file(
        "sessions/20261129-001502/outbox/1764370000002-0.json",
        br#"{"event": "level_started", "id": "a1b2c3d4e5f6", "online": true, "players": 3, "swofty_players": 3}"#,
    );
    t.file(
        "sessions/20261129-001502/outbox/1764370000001-10.json",
        br#"{"event": "level_refused", "id": "a1b2c3d4e5f6", "reason": "Two players aren't on Swofty Launcher"}"#,
    );
    t.file(
        "sessions/20261129-001502/outbox/1764370000001-9.json",
        br#"{"event": "level_saved", "dir": "/abs/mine/a1b2c3d4e5f6", "id": "a1b2c3d4e5f6", "version": 3}"#,
    );
    t.file(
        "sessions/20261129-001502/outbox/1764370000003-0.json",
        br#"{"event": "fireworks"}"#,
    );
    t.file(
        "sessions/20261129-001502/outbox/1764370000004-0.json",
        br#"{"event": "level_sa"#,
    );
    t.file("sessions/20261129-001502/outbox/1764370000005-0.json.tmp", b"{}");
    assert_eq!(
        inbox::take(&session),
        [
            Event::LevelSaved {
                dir: "/abs/mine/a1b2c3d4e5f6".into(),
                id: ID.into(),
                version: 3
            },
            Event::LevelRefused {
                id: ID.into(),
                reason: "Two players aren't on Swofty Launcher".into()
            },
            Event::LevelStarted {
                id: ID.into(),
                online: true,
                players: 3,
                swofty_players: 3
            },
        ]
    );
    let mut left: Vec<String> = std::fs::read_dir(&outbox)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["1764370000004-0.json", "1764370000005-0.json.tmp"]);
    assert!(inbox::take(&session).is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn the_running_game_is_found_by_the_session_its_process_was_given() {
    use std::os::unix::process::CommandExt;
    let t = Tree::new("running");
    let data = t.0.join("data");
    let store = crate::games::overcooked_2::addons::Store::new(&data);
    let session = store.sessions_dir().join("20261129-001502");
    t.file(
        "data/games/overcooked_2/sessions/20261129-001502/session.json",
        b"{}",
    );
    let elsewhere = t.file("other/sessions/x/session.json", b"{}");
    assert_eq!(crate::games::overcooked_2::running_session(&store), None);
    let exe =
        t.0.join("game")
            .join(crate::games::overcooked_2::launch::LINUX_EXE);
    let spawn = |file: &Path| {
        std::process::Command::new("sh")
            .arg0(&exe)
            .args(["-c", "sleep 30; true"])
            .env(crate::games::overcooked_2::session::ENV, file)
            .spawn()
            .unwrap()
    };
    let mut other = spawn(&elsewhere);
    let mut game = spawn(&session.join("session.json"));
    let mut found = None;
    for _ in 0..50 {
        found = crate::games::overcooked_2::running_session(&store);
        if found.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    for child in [&mut game, &mut other] {
        child.kill().ok();
        child.wait().ok();
    }
    assert_eq!(found, Some(session));
}

fn stored(id: &str, version: &str, enabled: bool, dir: &Path) -> crate::games::Installed {
    crate::games::overcooked_2::addons::installed(&crate::games::overcooked_2::addons::Stored {
        manifest: serde_json::from_value(serde_json::json!({
            "id": id,
            "name": id,
            "version": version,
            "compat": {"game": "overcooked_2"},
        }))
        .unwrap(),
        dir: dir.join(id),
        enabled,
    })
}

fn wants(list: &[(&str, &str)]) -> Vec<addons::LevelAddon> {
    list.iter()
        .map(|(id, v)| addons::LevelAddon {
            id: (*id).into(),
            version: v.parse().unwrap(),
            name: String::new(),
            available: None,
        })
        .collect()
}

#[test]
fn a_v2_level_lists_its_addons_and_a_v1_level_has_none() {
    let mut v = level_value(ID, "Taco Night", 2);
    v["schema"] = 2.into();
    v["addons"] = serde_json::json!([{"id": "swofty.taco-stand", "version": "1.0.0", "name": "Taco Stand"}]);
    let e = parse(v.to_string().as_bytes()).unwrap();
    assert_eq!(e.addons.len(), 1);
    assert_eq!(e.addons[0].label(), "Taco Stand");
    assert_eq!(e.addons[0].version, semver::Version::new(1, 0, 0));
    let back = serde_json::to_value(&e).unwrap();
    assert_eq!(back["addons"][0]["id"], "swofty.taco-stand");
    let v1 = parse(level_json(ID, "Pass the Plates", 1).as_bytes()).unwrap();
    assert!(v1.addons.is_empty());
    assert!(serde_json::to_value(&v1).unwrap().get("addons").is_none());
    let unnamed = wants(&[("swofty.taco-stand", "1.0.0")]);
    assert_eq!(unnamed[0].label(), "swofty.taco-stand");
}

#[test]
fn an_installed_addon_fits_at_its_version_or_a_newer_one_of_the_same_major_and_only_when_on() {
    let t = Tree::new("needs");
    let want = wants(&[
        ("a", "1.2.0"),
        ("b", "1.0.0"),
        ("c", "2.0.0"),
        ("d", "1.0.0"),
        ("e", "1.0.0"),
    ]);
    let installed = [
        stored("a", "1.4.1", true, &t.0),
        stored("b", "1.0.0", false, &t.0),
        stored("c", "1.9.0", true, &t.0),
        stored("e", "2.0.0", true, &t.0),
    ];
    let needs = addons::needs(&want, &installed);
    let states: Vec<_> = needs.iter().map(|n| n.state.clone()).collect();
    assert_eq!(
        states,
        [
            addons::State::Ready,
            addons::State::Off,
            addons::State::WrongVersion("1.9.0".parse().unwrap()),
            addons::State::NotInstalled,
            addons::State::WrongVersion("2.0.0".parse().unwrap()),
        ]
    );
    assert_eq!(needs[0].dir, Some(t.0.join("a")));
    assert_eq!(needs[3].dir, None);
    assert_eq!(
        addons::missing_text(&needs),
        [
            "b 1.0.0 (off)",
            "c 2.0.0 (another version installed)",
            "d 1.0.0 (not installed)",
            "e 1.0.0 (another version installed)"
        ]
    );
    let a = &want[0];
    assert!(a.fits(&"1.2.0".parse().unwrap()));
    assert!(!a.fits(&"1.1.9".parse().unwrap()));
    assert!(!a.fits(&"2.0.0".parse().unwrap()));
}

fn catalog_of(entries: serde_json::Value) -> Vec<crate::catalog::Addon> {
    crate::catalog::parse(&serde_json::json!({ "addons": entries }).to_string()).unwrap()
}

fn entry(id: &str, versions: &[&str]) -> serde_json::Value {
    let versions: Vec<_> = versions
        .iter()
        .map(|v| serde_json::json!({"version": v, "game": "overcooked_2", "size": 1, "sha256": "00", "url": "https://x/y.zip"}))
        .collect();
    serde_json::json!({"id": id, "name": id, "versions": versions})
}

#[test]
fn discover_offers_a_version_that_fits_or_says_why_not() {
    let catalog = catalog_of(serde_json::json!([
        entry("a", &["1.0.0", "1.3.0"]),
        entry("b", &["2.0.0"])
    ]));
    let launcher = semver::Version::new(1, 0, 0);
    let want = wants(&[("a", "1.1.0"), ("b", "1.0.0"), ("z", "1.0.0")]);
    assert_eq!(
        addons::offer(&want[0], &catalog, &launcher),
        addons::Offer::Fits("1.3.0".parse().unwrap())
    );
    let addons::Offer::No(why) = addons::offer(&want[1], &catalog, &launcher) else {
        panic!("b 2.0.0 doesn't fit 1.0.0");
    };
    assert!(
        why.contains("Discover has b 2.0.0") && why.contains("1.0.0 or a newer 1.x"),
        "{why}"
    );
    let addons::Offer::No(why) = addons::offer(&want[2], &catalog, &launcher) else {
        panic!("z isn't listed");
    };
    assert!(why.contains("isn't in the registry"), "{why}");
    let mut yanked = want[0].clone();
    yanked.available = Some(false);
    assert_eq!(
        addons::offer(&yanked, &catalog, &launcher),
        addons::Offer::No("the registry no longer offers a 1.1.0".into())
    );
    let listed: addons::LevelAddon = serde_json::from_value(
        serde_json::json!({"id": "a", "version": "1.1.0", "name": "A", "available": true}),
    )
    .unwrap();
    assert_eq!(listed.available, Some(true));
}

#[test]
fn an_upload_needs_every_addon_published_at_the_version_the_level_lists() {
    let catalog = catalog_of(serde_json::json!([
        entry("a", &["1.1.0"]),
        entry("b", &["1.0.0"])
    ]));
    let older = catalog_of(serde_json::json!([entry("a", &["1.0.0", "1.1.0"])]));
    let more = |id: &str| older.iter().find(|a| a.id == id).cloned();
    assert!(addons::unpublished(&wants(&[("a", "1.1.0"), ("b", "1.0.0")]), &catalog, &more).is_empty());
    assert!(addons::unpublished(&wants(&[("a", "1.0.0")]), &catalog, &more).is_empty());
    assert_eq!(
        addons::unpublished(
            &wants(&[("a", "0.9.0"), ("b", "1.0.1"), ("z", "1.0.0")]),
            &catalog,
            &more
        ),
        [
            "a 0.9.0 isn't published in the registry",
            "b 1.0.1 isn't published in the registry",
            "z isn't in the registry"
        ]
    );
}

#[test]
fn levels_using_an_addon_count_once_and_newly_on_addons_are_the_ones_to_load() {
    let t = Tree::new("used");
    let mut with = level_value(ID, "Taco Night", 1);
    with["schema"] = 2.into();
    with["addons"] = serde_json::json!([{"id": "swofty.taco-stand", "version": "1.0.0"}]);
    t.file("levels/mine/a1b2c3d4e5f6/level.json", with.to_string().as_bytes());
    t.file(
        "levels/downloaded/a1b2c3d4e5f6/level.json",
        with.to_string().as_bytes(),
    );
    let mut other = with.clone();
    other["id"] = OTHER.into();
    t.file(
        "levels/downloaded/0123456789ab/level.json",
        other.to_string().as_bytes(),
    );
    t.level("levels/downloaded/fedcba987654", "fedcba987654", "Plain", 1);
    let store = Store {
        dir: t.0.join("levels"),
    };
    let (levels, _) = store.read();
    assert_eq!(levels.len(), 4);
    assert_eq!(addons::used_by(&levels, "swofty.taco-stand"), 2);
    assert_eq!(addons::used_by(&levels, "swofty.other"), 0);

    let before = addons::loaded(&[
        stored("a", "1.0.0", true, &t.0),
        stored("b", "1.0.0", false, &t.0),
    ]);
    let installed = [
        stored("a", "1.0.1", true, &t.0),
        stored("b", "1.0.0", true, &t.0),
        stored("c", "1.0.0", false, &t.0),
    ];
    let now = addons::loaded(&installed);
    assert_eq!(addons::added(&before, &now), [t.0.join("a"), t.0.join("b")]);
    assert_eq!(addons::dirs_of(&installed, &["b", "z"]), [t.0.join("b")]);
}

#[test]
fn the_addon_messages_read_and_write_as_the_contract_says() {
    let t = Tree::new("addon-messages");
    let session = t.0.join("sessions/s");
    let file = inbox::send(
        &session,
        &Command::LoadAddons {
            dirs: vec!["/abs/addons/swofty.taco-stand".into()],
        },
    )
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(file).unwrap()).unwrap(),
        serde_json::json!({"cmd": "load_addons", "dirs": ["/abs/addons/swofty.taco-stand"]})
    );
    t.file(
        "sessions/s/outbox/1764370000001-0.json",
        br#"{"event": "need_addons", "for": "lobby", "level": "a1b2c3d4e5f6", "addons": [{"id": "swofty.taco-stand", "version": "1.0.0"}]}"#,
    );
    t.file(
        "sessions/s/outbox/1764370000002-0.json",
        br#"{"event": "addons_loaded", "addons": [{"id": "swofty.taco-stand", "version": "1.0.0"}]}"#,
    );
    t.file(
        "sessions/s/outbox/1764370000003-0.json",
        br#"{"event": "addons_failed", "addons": [{"id": "x", "version": "1.0.0"}], "reason": "Load threw"}"#,
    );
    t.file(
        "sessions/s/outbox/1764370000004-0.json",
        br#"{"event": "need_addons", "level": "a1b2c3d4e5f6", "addons": []}"#,
    );
    let taco = inbox::AddonRef {
        id: "swofty.taco-stand".into(),
        version: "1.0.0".into(),
    };
    assert_eq!(
        inbox::take(&session),
        [
            Event::NeedAddons {
                for_: inbox::NeedFor::Lobby,
                level: ID.into(),
                addons: vec![taco.clone()],
            },
            Event::AddonsLoaded { addons: vec![taco] },
            Event::AddonsFailed {
                addons: vec![inbox::AddonRef {
                    id: "x".into(),
                    version: "1.0.0".into()
                }],
                reason: "Load threw".into(),
            },
            Event::NeedAddons {
                for_: inbox::NeedFor::Level,
                level: ID.into(),
                addons: vec![],
            },
        ]
    );
}
