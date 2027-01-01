use std::io::{Read, Write};

use super::*;
use crate::social::{Friendship, Invitation, NewReport, PlayedKind, Status};

/// A one-connection-per-reply HTTP server on loopback: answers each request with the next reply and hands back
/// what it was sent.
fn serve(replies: Vec<(&'static str, &'static str)>) -> (Client, std::thread::JoinHandle<Vec<String>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for (status, body) in replies {
            let (mut c, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = c.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got);
                if let Some(h) = text.find("\r\n\r\n") {
                    let len = text[..h]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if got.len() >= h + 4 + len {
                        break;
                    }
                }
            }
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            c.write_all(reply.as_bytes()).unwrap();
            seen.push(String::from_utf8_lossy(&got).into_owned());
        }
        seen
    });
    (Client::with_api(Api::with_server(&url, "tok")), thread)
}

fn body(request: &str) -> Value {
    let at = request.find("\r\n\r\n").unwrap() + 4;
    serde_json::from_str(&request[at..]).unwrap_or(Value::Null)
}

#[test]
fn a_server_without_social_is_unavailable_and_other_failures_say_why() {
    let (client, t) = serve(vec![
        ("404 Not Found", "404: Not Found"),
        (
            "500 Internal Server Error",
            r#"{"error":"boom","message":"Something broke."}"#,
        ),
    ]);
    assert_eq!(client.me().unwrap_err(), SocialError::Unavailable);
    let e = client.me().unwrap_err();
    assert_eq!((e.status(), e.to_string().as_str()), (500, "Something broke."));
    let seen = t.join().unwrap();
    assert!(seen[0].starts_with("GET /v1/social/me HTTP/1.1"));
    assert!(seen[0].to_ascii_lowercase().contains("authorization: bearer tok"));
}

#[test]
fn reads_me_and_patches_only_the_changed_fields() {
    let (client, t) = serve(vec![
        (
            "200 OK",
            r#"{"profile":{"user":{"id":"1","handle":"swofty"},"friendship":"self","status":"dnd"},"unread":{"messages":3}}"#,
        ),
        (
            "200 OK",
            r#"{"profile":{"user":{"id":"1","handle":"swofty"},"status":"away"}}"#,
        ),
    ]);
    let me = client.me().unwrap();
    assert_eq!((me.profile.status, me.unread.messages), (Some(Status::Dnd), 3));
    let edit = ProfileEdit {
        status: Some(Status::Away),
        ..Default::default()
    };
    assert_eq!(client.patch_me(&edit).unwrap().status, Some(Status::Away));
    let seen = t.join().unwrap();
    assert!(seen[1].starts_with("PATCH /v1/social/me HTTP/1.1"));
    assert_eq!(body(&seen[1]), json!({"status": "away"}));
}

#[test]
fn a_request_answers_a_request_or_a_friend_when_they_had_asked_first() {
    let (client, t) = serve(vec![
        (
            "200 OK",
            r#"{"request":{"id":"r_1","user":{"id":"9","handle":"jordi"},"at":5}}"#,
        ),
        ("200 OK", r#"{"friend":{"id":"9","handle":"jordi","since":6}}"#),
        (
            "409 Conflict",
            r#"{"error":"already_friends","message":"You're already friends."}"#,
        ),
    ]);
    let Requested::Request(r) = client.request(Target::Handle("@jordi")).unwrap() else {
        panic!("a request")
    };
    assert_eq!(r.id, "r_1");
    let Requested::Friend(f) = client.request(Target::Id("9")).unwrap() else {
        panic!("a friend")
    };
    assert_eq!(f.user.handle, "jordi");
    let e = client.request(Target::Handle("jordi")).unwrap_err();
    assert_eq!(e.to_string(), "You're already friends.");
    let seen = t.join().unwrap();
    assert_eq!(body(&seen[0]), json!({"handle": "jordi"}));
    assert_eq!(body(&seen[1]), json!({"user_id": "9"}));
}

#[test]
fn each_friend_route_uses_its_method_and_path() {
    let (client, t) = serve(vec![
        ("200 OK", r#"{"friend":{"id":"9"}}"#),
        ("200 OK", "{}"),
        ("200 OK", "{}"),
        ("200 OK", "{}"),
        ("200 OK", "{}"),
        ("200 OK", ""),
    ]);
    client.accept("r_1").unwrap();
    client.decline("r_2").unwrap();
    client.cancel("r_3").unwrap();
    client.remove("email:abc").unwrap();
    client.block("9").unwrap();
    client.unblock("9").unwrap();
    let lines: Vec<String> = t
        .join()
        .unwrap()
        .iter()
        .map(|r| r.lines().next().unwrap().to_owned())
        .collect();
    assert_eq!(
        lines,
        [
            "POST /v1/social/friends/requests/r_1/accept HTTP/1.1",
            "POST /v1/social/friends/requests/r_2/decline HTTP/1.1",
            "DELETE /v1/social/friends/requests/r_3 HTTP/1.1",
            "DELETE /v1/social/friends/email:abc HTTP/1.1",
            "POST /v1/social/blocks/9 HTTP/1.1",
            "DELETE /v1/social/blocks/9 HTTP/1.1",
        ]
    );
}

#[test]
fn messages_page_send_and_read_with_a_nonce() {
    let (client, t) = serve(vec![
        (
            "200 OK",
            r#"{"messages":[{"id":"m_1","from":"9","body":"hi","at":1000}],"more":true,"read_up_to":"m_0"}"#,
        ),
        (
            "200 OK",
            r#"{"message":{"id":"m_2","from":"1","body":"yo","at":2000,"nonce":"n-1"}}"#,
        ),
        ("200 OK", "{}"),
    ]);
    let page = client.dm("9", Some("m_5"), 50).unwrap();
    assert!(page.more && page.messages.len() == 1);
    assert_eq!(
        client.send_dm("9", "yo", "n-1").unwrap().nonce.as_deref(),
        Some("n-1")
    );
    client.read_dm("9", "m_2").unwrap();
    let seen = t.join().unwrap();
    assert!(seen[0].starts_with("GET /v1/social/dm/9?limit=50&before=m_5 HTTP/1.1"));
    assert_eq!(body(&seen[1]), json!({"body": "yo", "nonce": "n-1"}));
    assert_eq!(body(&seen[2]), json!({"up_to": "m_2"}));
}

#[test]
fn search_presence_notifications_invites_and_reports_send_what_the_contract_says() {
    let (client, t) = serve(vec![
        ("200 OK", r#"{"users":[{"id":"9","handle":"jordi"}]}"#),
        ("200 OK", "{}"),
        ("200 OK", "{}"),
        (
            "200 OK",
            r#"{"items":[{"id":"n_1","kind":"friend_accepted"}],"unread":1}"#,
        ),
        ("200 OK", r#"{"unread":0}"#),
        ("200 OK", r#"{"invite":{"id":"i_1","expires_at":99}}"#),
        ("200 OK", "{}"),
        (
            "200 OK",
            r#"{"messages":[{"id":"c_1","body":"gg","system":null}]}"#,
        ),
        ("200 OK", r#"{"reports":[]}"#),
    ]);
    assert_eq!(client.search("jo rd").unwrap()[0].handle, "jordi");
    let activity = ActivityReport {
        kind: super::super::ActivityKind::Playing,
        text: "In F1 25".into(),
        room_code: None,
        game: None,
        addon: None,
    };
    client.presence(Some(&activity)).unwrap();
    client.presence(None).unwrap();
    assert_eq!(client.notifications(None).unwrap().unread, 1);
    assert_eq!(client.read_notifications(None).unwrap(), 0);
    assert_eq!(client.invite("9", "F1-ABC123").unwrap().id, "i_1");
    let report = NewReport {
        target: "message".into(),
        id: "m_1".into(),
        reason: "spam".into(),
        note: String::new(),
    };
    client.report(&report).unwrap();
    assert_eq!(
        client.room_chat("F1-ABC123", Some("c_0")).unwrap().messages[0].body,
        "gg"
    );
    assert!(client.reports("open").unwrap().reports.is_empty());
    let seen = t.join().unwrap();
    assert!(seen[0].starts_with("GET /v1/social/search?q=jo%20rd HTTP/1.1"));
    assert!(seen[1].starts_with("PUT /v1/social/presence HTTP/1.1"));
    assert_eq!(
        body(&seen[1]),
        json!({"activity": {"kind": "playing", "text": "In F1 25"}})
    );
    assert_eq!(body(&seen[2]), json!({"activity": null}));
    assert_eq!(body(&seen[4]), json!({"all": true}));
    assert_eq!(body(&seen[5]), json!({"to": "9", "room_code": "F1-ABC123"}));
    assert_eq!(
        body(&seen[6]),
        json!({"target": "message", "id": "m_1", "reason": "spam"})
    );
    assert!(seen[7].starts_with("GET /v1/mp/lobbies/F1-ABC123/chat?after=c_0 HTTP/1.1"));
    assert!(seen[8].starts_with("GET /v1/social/admin/reports?state=open HTTP/1.1"));
}

#[test]
fn recent_players_carry_where_and_when_and_a_server_without_the_list_is_unavailable() {
    let (client, t) = serve(vec![
        (
            "200 OK",
            r#"{"players":[{"id":"7","handle":"max","last_at":1700000000000,"room_name":"Sunday league","kind":"coop","friendship":"outgoing"},{"id":"8","handle":"jo","kind":"drift"},{"id":"9","handle":"ana","room_name":"Paddock","kind":"shared_career","game":"f1_manager_24"}]}"#,
        ),
        ("404 Not Found", "404: Not Found"),
    ]);
    let players = client.recent(20).unwrap();
    assert_eq!(players.len(), 3);
    let max = &players[0];
    assert_eq!(
        (max.user.handle.as_str(), max.last_at, max.room_name.as_str()),
        ("max", 1_700_000_000_000, "Sunday league")
    );
    assert_eq!(
        (max.kind, max.friendship),
        (PlayedKind::Coop, Friendship::Outgoing)
    );
    assert_eq!(
        (players[1].kind, players[1].friendship),
        (PlayedKind::Race, Friendship::None),
        "an unknown kind reads as a race"
    );
    assert_eq!(players[2].kind, PlayedKind::SharedCareer);
    assert!(players[2].shared_career() && !max.shared_career());
    assert!(matches!(client.recent(20), Err(SocialError::Unavailable)));
    let seen = t.join().unwrap();
    assert!(
        seen[0].starts_with("GET /v1/social/recent?limit=20 "),
        "{}",
        seen[0]
    );
}

#[test]
fn a_screened_message_is_blocked_with_the_servers_sentence() {
    let (client, t) = serve(vec![(
        "422 Unprocessable Entity",
        r#"{"error":"blocked","reason":"threat","message":"This breaks the community rules (slurs or threats), so it wasn't sent."}"#,
    )]);
    let err = client.send_dm("9", "text", "n1").unwrap_err();
    assert_eq!(
        err,
        SocialError::Blocked("This breaks the community rules (slurs or threats), so it wasn't sent.".into())
    );
    assert_eq!(err.status(), 422);
    t.join().unwrap();
}

#[test]
fn a_speaking_ban_and_an_account_ban_come_back_with_their_end() {
    let (client, t) = serve(vec![
        (
            "403 Forbidden",
            r#"{"error":"muted","message":"You can't post until Saturday 13 December, 14:05 UTC.","until":1765634700}"#,
        ),
        (
            "403 Forbidden",
            r#"{"error":"muted","message":"You can't post in the launcher any more.","until":null}"#,
        ),
        (
            "403 Forbidden",
            r#"{"error":"muted","message":"You can't post until Saturday 13 December, 14:05 UTC."}"#,
        ),
        (
            "403 Forbidden",
            r#"{"error":"banned","reason":"griefing","by":"mod","at":5,"until":1765634700}"#,
        ),
        (
            "403 Forbidden",
            r#"{"error":"not_friends","message":"You can only message your friends."}"#,
        ),
    ]);
    let muted = |e: SocialError| match e {
        SocialError::Muted(m) => m.until,
        other => panic!("expected a mute, got {other:?}"),
    };
    assert_eq!(
        muted(client.send_dm("9", "a", "n1").unwrap_err()),
        Ends::At(1_765_634_700)
    );
    assert_eq!(muted(client.send_dm("9", "b", "n2").unwrap_err()), Ends::Never);
    let unsaid = client.send_dm("9", "c", "n3").unwrap_err();
    assert_eq!(
        unsaid.to_string(),
        "You can't post until Saturday 13 December, 14:05 UTC."
    );
    assert_eq!((unsaid.status(), muted(unsaid)), (403, Ends::Unsaid));
    let SocialError::Banned(ban) = client.me().unwrap_err() else {
        panic!("expected a ban");
    };
    assert_eq!(
        (ban.reason.as_str(), ban.until),
        ("griefing", Ends::At(1_765_634_700))
    );
    let other = client.send_dm("9", "d", "n4").unwrap_err();
    assert_eq!(
        (other.status(), other.to_string().as_str()),
        (403, "You can only message your friends.")
    );
    let seen = t.join().unwrap();
    assert!(seen[3].starts_with("GET /v1/social/me HTTP/1.1"));
}

#[test]
fn answering_a_copublish_invitation_keeps_the_servers_sentence_and_knows_a_gone_one() {
    let (client, t) = serve(vec![
        ("200 OK", r#"{"publishers":[],"later":true}"#),
        (
            "403 Forbidden",
            r#"{"error":"You need the Swofty Addon Creator role.","code":"role_needed"}"#,
        ),
        (
            "410 Gone",
            r#"{"error":"That invitation was taken back.","code":"gone"}"#,
        ),
        ("404 Not Found", "404: Not Found"),
        ("401 Unauthorized", r#"{"error":"sign in first"}"#),
    ]);
    assert_eq!(
        client.answer_invitation(Invitation::Copublish, "i 1", true),
        Ok(())
    );
    let refused = client
        .answer_invitation(Invitation::Copublish, "i2", true)
        .unwrap_err();
    assert_eq!(
        (refused.message.as_deref(), refused.gone),
        (Some("You need the Swofty Addon Creator role."), false)
    );
    assert!(
        client
            .answer_invitation(Invitation::Copublish, "i3", false)
            .unwrap_err()
            .gone
    );
    let old = client
        .answer_invitation(Invitation::Copublish, "i4", false)
        .unwrap_err();
    assert_eq!(old, InviteRefusal::default(), "a server without the route");
    assert!(
        client
            .answer_invitation(Invitation::Copublish, "i5", true)
            .unwrap_err()
            .signed_out
    );
    let seen = t.join().unwrap();
    assert!(seen[0].starts_with("POST /v1/publisher-invites/i%201/accept HTTP/1.1"));
    assert!(seen[2].starts_with("POST /v1/publisher-invites/i3/decline HTTP/1.1"));
}

#[test]
fn a_group_invitation_is_answered_at_its_own_route() {
    let (client, t) = serve(vec![
        ("200 OK", r#"{"group":"group:1"}"#),
        ("200 OK", "{}"),
        (
            "410 Gone",
            r#"{"error":"That invitation ran out.","code":"gone"}"#,
        ),
    ]);
    assert_eq!(client.answer_invitation(Invitation::Group, "g 1", true), Ok(()));
    assert_eq!(client.answer_invitation(Invitation::Group, "g2", false), Ok(()));
    assert!(
        client
            .answer_invitation(Invitation::Group, "g3", true)
            .unwrap_err()
            .gone
    );
    let seen = t.join().unwrap();
    assert!(seen[0].starts_with("POST /v1/group-invites/g%201/accept HTTP/1.1"));
    assert!(seen[1].starts_with("POST /v1/group-invites/g2/decline HTTP/1.1"));
}
