//! The room page drawn from a saved `session.state` answer, to look at the page without a room. Debug builds
//! only, like the local module overrides: a release build never reads either variable.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsStr;

use serde_json::{Value, json};
use swofty_core::manifest::AddonManifest;
use swofty_core::online::multiplayer::client::state_of;
use swofty_core::online::multiplayer::types::{
    COOP_EDITOR_ADDON, Career, CareerKind, F1_2026_ADDON, MY_TEAM_EXISTING_ADDON, PROGRESSIVE_ADDON,
    RoomSummary, SessionState, SetCandidate, SetEntry, SetUpdate, SetVerdict, companion_addon, season_addon,
};

use super::career_edits::CareerEditor;
use super::career_set::{
    Checked, Lost, NewCareer, Offered, Owns, Rnd, Seasons, SetChange, SetOffer, companion_label, season_label,
};
use super::model::{Mark, OwnFix};
use super::state::RoomDialog;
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

/// Names one of [`DIALOGS`]: the Co-op page's New career or Update addons popup, open as it is drawn there.
pub(super) const DIALOG_ENV: &str = "SWOFTY_CAREER_DIALOG_PREVIEW";
/// Names one of [`EDITS`]: the career editor, open on the previewed career with id 4411 as it is drawn there.
pub(super) const EDITS_ENV: &str = "SWOFTY_CAREER_EDITS_PREVIEW";

/// The popups a debug build can open by name, as `SWOFTY_CAREER_DIALOG_PREVIEW=<name>`.
pub(super) const DIALOGS: &[&str] = &[
    "kinds",
    "kinds-unknown",
    "kinds-not-owned",
    "kinds-conflict",
    "progressive",
    "progressive-whole",
    "progressive-missing",
    "verdict",
    "verdict-blocked",
    "verdict-settings",
    "update",
    "update-first",
    "update-reset",
    "update-refused",
];

/// The career editors a debug build can open by name, as `SWOFTY_CAREER_EDITS_PREVIEW=<name>`.
pub(super) const EDITS: &[&str] = &[
    "edits",
    "edits-changes",
    "edits-waiting",
    "edits-swap",
    "edits-missed",
    "edits-no-report",
];

/// The career editor [`EDITS_ENV`] names, in a `debug` build.
pub(super) fn career_edits(debug: bool, value: Option<String>) -> Option<CareerEditor> {
    let name = value.filter(|_| debug)?;
    let editor = super::career_edits::preview_editor(name.trim());
    if editor.is_none() && !name.trim().is_empty() {
        eprintln!(
            "swofty-launcher: {EDITS_ENV}={name} names no editor; try one of {}",
            EDITS.join(", ")
        );
    }
    editor
}

fn candidate(id: &str, name: &str, version: &str, listed: bool, cosmetic: bool) -> SetCandidate {
    SetCandidate {
        id: id.into(),
        name: name.into(),
        version: version.into(),
        registry: listed.then(|| "ab".repeat(32)),
        builtin: false,
        cosmetic,
        order: None,
        options: None,
    }
}

fn entry(id: &str, name: &str, version: &str, why: Option<&str>, needs: &[&str]) -> SetEntry {
    SetEntry {
        id: id.into(),
        name: name.into(),
        version: version.into(),
        why: why.map(str::to_owned),
        needs: needs.iter().map(|n| (*n).to_owned()).collect(),
        ..SetEntry::default()
    }
}

/// An installed addon that declares a conflict with the addon `other`.
fn conflicting(id: &str, name: &str, other: &str) -> AddonManifest {
    let text = json!({
        "schema_version": 1,
        "id": id,
        "name": name,
        "version": "1.0.0",
        "author": "swofty",
        "conflicts": [{ "id": other }],
        "options": [
            { "id": "gap", "type": "slider", "label": "Gap to the car ahead", "min": 1, "max": 10, "step": 1,
              "default": 3, "binds": "native" },
            { "id": "radio", "type": "toggle", "label": "Radio calls", "default": true, "binds": "native" },
        ],
    });
    AddonManifest::parse(&text.to_string()).expect("a valid manifest")
}

/// The New career popup's reads: each kind's own addons, the Co-op Career Editor, the season addons from 2009 on
/// (SWOFTY 2008 isn't offered) and two extras.
fn offered(owns: Owns) -> Offered {
    let mut needed: std::collections::BTreeMap<String, SetCandidate> = [
        (F1_2026_ADDON, "Co-op F1 2026", "0.1.0"),
        (PROGRESSIVE_ADDON, "Progressive Career", "0.12.4"),
        (MY_TEAM_EXISTING_ADDON, "F1 MyTeam Existing Team", "0.2.3"),
        (COOP_EDITOR_ADDON, "Co-op Career Editor", "0.1.0"),
    ]
    .into_iter()
    .map(|(id, name, v)| (id.to_owned(), candidate(id, name, v, true, false)))
    .collect();
    for year in 2009..2025 {
        let (id, real) = (season_addon(year), companion_addon(year));
        needed.insert(
            id.clone(),
            candidate(&id, &season_label(year), "1.0.3", true, false),
        );
        needed.insert(
            real.clone(),
            candidate(&real, &companion_label(year), "1.0.0", true, false),
        );
    }
    let extras = vec![
        candidate(
            "swofty.coop-instant-drive",
            "Coop Instant Drive In",
            "0.1.0",
            true,
            false,
        ),
        candidate("x.pitwall", "Pit Wall", "1.0.0", true, false),
    ];
    for c in &extras {
        needed.insert(c.id.clone(), c.clone());
    }
    Offered {
        owns,
        seasons: Seasons::of(Some(&semver::Version::new(0, 12, 0)), Vec::new()),
        needed,
        extras,
        manifests: vec![conflicting("x.pitwall", "Pit Wall", "swofty.coop-instant-drive")],
        values: Default::default(),
    }
}

/// The room server's verdict on the previewed set for `kind` (Progressive's from 2012, a single season), with the
/// kind's own addon left out when `refused`.
fn verdict(kind: CareerKind, refused: bool) -> SetVerdict {
    let mut uses = Vec::new();
    if kind == CareerKind::Progressive {
        uses.push(entry(&season_addon(2012), "SWOFTY 2012", "1.0.3", None, &[]));
        uses.push(entry(
            &companion_addon(2012),
            "SWOFTY 2012 Real Liveries",
            "1.0.0",
            None,
            &[],
        ));
    }
    let own: Vec<SetEntry> = match kind {
        CareerKind::F12026 => vec![entry(F1_2026_ADDON, "Co-op F1 2026", "0.1.0", None, &[])],
        CareerKind::Progressive => vec![
            entry(PROGRESSIVE_ADDON, "Progressive Career", "0.12.4", None, &[]),
            entry(
                MY_TEAM_EXISTING_ADDON,
                "F1 MyTeam Existing Team",
                "0.2.3",
                None,
                &[],
            ),
        ],
        CareerKind::Standard => Vec::new(),
    };
    let mut left_out = Vec::new();
    for mut e in own {
        if refused {
            e.why = Some("not_marked".into());
            left_out.push(e);
        } else {
            uses.push(e);
        }
    }
    uses.push(entry(
        COOP_EDITOR_ADDON,
        "Co-op Career Editor",
        "0.1.0",
        None,
        &[],
    ));
    SetVerdict {
        policy: "leave_out".into(),
        uses,
        left_out,
        cosmetic: Vec::new(),
    }
}

/// The popup [`DIALOG_ENV`] names, in a `debug` build, with what it shows.
pub(super) fn career_dialog(
    debug: bool,
    value: Option<String>,
) -> (Option<RoomDialog>, NewCareer, SetChange) {
    let name = value.filter(|_| debug).unwrap_or_default();
    let mut new = NewCareer::default();
    let mut change = SetChange::default();
    let dialog = match name.trim() {
        "kinds"
        | "kinds-unknown"
        | "kinds-not-owned"
        | "kinds-conflict"
        | "progressive"
        | "progressive-whole"
        | "progressive-missing" => {
            let owns = match name.trim() {
                "kinds-unknown" => Owns::Unknown,
                "kinds-not-owned" => Owns::No,
                _ => Owns::Yes,
            };
            new.offered = Some(Ok(offered(owns)));
            if name.trim() == "kinds-conflict" {
                new.extras = ["swofty.coop-instant-drive", "x.pitwall"]
                    .map(str::to_owned)
                    .into();
            }
            if name.trim().starts_with("progressive") {
                new.kind = CareerKind::Progressive;
                new.single = name.trim() == "progressive";
                new.year = Some(match name.trim() {
                    "progressive" => 2012,
                    "progressive-missing" => 2008,
                    _ => 2014,
                });
                new.rnd = if new.single { Rnd::RealLife } else { Rnd::Hybrid };
                if name.trim() == "progressive-whole" {
                    new.extras.insert("swofty.coop-instant-drive".into());
                }
            }
            RoomDialog::NewCareer
        }
        "verdict" | "verdict-blocked" | "verdict-settings" => {
            let blocked = name.trim() == "verdict-blocked";
            let settings = name.trim() == "verdict-settings";
            new.kind = if blocked {
                CareerKind::F12026
            } else {
                CareerKind::Progressive
            };
            new.single = true;
            new.year = Some(2012);
            let mut offer = offered(Owns::Yes);
            let mut said = verdict(new.kind, blocked);
            if settings {
                let own = [("gap".to_owned(), json!(5)), ("radio".to_owned(), json!(false))];
                offer.values.insert("x.pitwall".to_owned(), own.into());
                new.extras.insert("x.pitwall".into());
                said.uses.push(entry("x.pitwall", "Pit Wall", "1.0.0", None, &[]));
            }
            new.offered = Some(Ok(offer));
            new.checked = Some(Ok(Checked {
                kind: new.kind,
                candidates: new.candidates().unwrap_or_default(),
                verdict: said,
            }));
            RoomDialog::NewCareer
        }
        "update" | "update-first" | "update-refused" | "update-reset" => {
            change.career_id = if name.trim() == "update-first" {
                "4398".into()
            } else {
                "4411".into()
            };
            let mut kept = verdict(CareerKind::Progressive, false);
            kept.left_out
                .push(entry("x.seats", "Seats", "1.0.0", Some("not_listed"), &[]));
            let update = SetUpdate {
                career_id: Some(change.career_id.clone()),
                rev: 3,
                dry_run: true,
                verdict: kept,
                dropped: vec!["x.seats".into()],
                dropped_with_data: vec!["x.seats".into()],
                later_ids: Some(true),
                ..SetUpdate::default()
            };
            let candidates = offered(Owns::Yes).needed.into_values().collect();
            let track = |id: &str, name: &str| candidate(id, name, "1.0.0", true, false);
            change.asked = Some(Ok(SetOffer {
                candidates,
                update,
                more: vec![track("x.okayama", "Okayama"), track("x.sepang", "Sepang")],
                lost: if name.trim() == "update-reset" {
                    Lost {
                        reset: vec!["Pit Wall".into()],
                        missing: vec!["Race Start".into()],
                        refused: vec!["Short Qualifying".into()],
                    }
                } else {
                    Lost::default()
                },
            }));
            change.added.insert("x.sepang".into());
            if name.trim() == "update-refused" {
                change.error =
                    Some("A room has this career open. Update its addons once the room has closed.".into());
            }
            RoomDialog::CareerAddons
        }
        "" => return (None, new, change),
        other => {
            eprintln!(
                "swofty-launcher: {DIALOG_ENV}={other} names no popup; try one of {}",
                DIALOGS.join(", ")
            );
            return (None, new, change);
        }
    };
    (Some(dialog), new, change)
}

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

/// The room the answer in `file` holds, or the fixture it names, in a `debug` build, as the page shows a career
/// room's state: without the module's comparison with the host's addons.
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
    let mut state = state_of(doc)?;
    super::fix::hide_career_host_mismatch(&mut state);
    Some((state, RoomPreview { steward, here, coop }))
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
        saved_copy: flag("saved_copy"),
        own_fix: OwnFix::default(),
        loading_silent: flag("loading_silent"),
        not_responding: flag("not_responding"),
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
    "terms-needs",
    "terms-content-missing",
    "terms-blocked",
    "terms-addon-refused",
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
                     "max_members": 10, "started": false, "host": "u1"},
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

/// A career room whose career has an addon set, with what the room server or the launcher says of it: an addon
/// this player has to add to the Library, content a player doesn't own, another member's problem, and a set the
/// room server refused.
fn terms(name: &str) -> Option<Value> {
    let base = match name {
        "terms-needs" | "terms-content-missing" => "career-partner-waiting",
        "terms-blocked" => "career-continue",
        "terms-addon-refused" => "career-host",
        _ => return None,
    };
    let mut d = career(base)?;
    d["state"]["career"] = json!({
        "kind": "progressive", "setup": {"start_year": 2012, "single_season": true}, "needs": null,
        "plan": true, "cosmetic": [], "problems": [], "refused": [],
        "addons": {"rev": 2, "digest": null, "unavailable": [],
                   "set": [{"id": "x.pitwall", "name": "Pit Wall", "version": "1.0.0"}],
                   "left_out": [{"id": "x.seats", "name": "Seats", "version": "1.0.0", "why": "not_marked"}]},
        "profile": {"rev": 2, "options": {},
                    "addons": [{"id": "x.pitwall", "name": "Pit Wall", "version": "1.0.0", "registry": null,
                                "order": 0, "builtin": false}]},
    });
    let (step, problem) = match name {
        "terms-needs" => (
            json!({"id": "addons", "state": "failed"}),
            json!({"code": "addons_missing", "text": "This career needs Pit Wall 1.0.0", "retry": true,
                   "detail": "Neither the Addon Browser nor the Co-op addons have them. Add them to your Library, then check again.",
                   "fix_plan": [{"action": "manual", "line": "Pit Wall 1.0.0"}]}),
        ),
        "terms-content-missing" => {
            d["state"]["career"]["kind"] = json!("f1_2026");
            d["state"]["career"]["needs"] = json!("f1_2026");
            (
                json!({"id": "addons", "state": "failed"}),
                json!({"code": "f1_2026_content_missing", "text": "Max does not own the F1 2026 content.",
                       "retry": false}),
            )
        }
        "terms-blocked" => (
            json!({"id": "addons", "state": "done", "warning": true}),
            json!({"code": "career_blocked", "text": "Max needs Pit Wall 1.0.0", "retry": false}),
        ),
        _ => {
            d["state"]["career"]["refused"] =
                json!([{"id": "x.seats", "name": "Seats", "version": "1.0.0", "why": "not_marked"}]);
            d["state"]["phase"] = json!({"phase": "failed", "reason": "the room server refused the career"});
            d["finished"] = json!(true);
            (
                json!({"id": "addons", "state": "failed"}),
                json!({"code": "coop_addon_not_allowed", "retry": false,
                       "text": "Seats 1.0.0 isn't marked for Co-op any more, so this career can't be played with it."}),
            )
        }
    };
    let mut step = step;
    step["problem"] = problem.clone();
    d["steps"][at("addons")] = step;
    if name != "terms-blocked" {
        let n = at("addons");
        for later in d["steps"].as_array_mut()?.iter_mut().skip(n + 1) {
            later["state"] = json!("pending");
            later.as_object_mut()?.remove("detail");
        }
        d["problem"] = json!({"text": problem["text"], "retry": problem["retry"]});
        d["progress"] = Value::Null;
    }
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
        "lobby" | "lobby-host" => {
            let mut d = answer(
                "in_lobby",
                None,
                name == "lobby-host",
                steps("race", "active", Some("waiting for the race to start")),
                "in_lobby",
            );
            if let Some(members) = d["state"]["members"].as_array_mut() {
                members.extend([
                    member("100000000000000002", "Jordi", 3, false, false, "in_lobby"),
                    member("100000000000000003", "Ashton", 4, false, false, "in_lobby"),
                    member("100000000000000004", "Mia", 5, false, false, "in_lobby"),
                    member("100000000000000005", "Kenji", 6, false, false, "in_lobby"),
                ]);
            }
            d
        }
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
            refused("this room needs a newer session module; restarting or updating the launcher may help")
        }
        // A career room joined by its code from an account without Co-op access.
        "join-refused" => refused("your Discord account does not have Multiplayer Access"),
        name if name.starts_with("terms-") => terms(name)?,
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

/// The rooms the list in `file` holds, or made-up rooms with their players for `mock`, in a `debug` build.
pub(super) fn rooms(debug: bool, file: Option<&OsStr>) -> Option<Vec<RoomSummary>> {
    if !debug {
        return None;
    }
    let file = file?;
    if file == OsStr::new("mock") {
        return serde_json::from_value(mock_rooms()).ok();
    }
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

/// Open rooms as the room server lists them, with players: a friend-hosted one, a full-ish one and one alone.
fn mock_rooms() -> Value {
    let player = |id: &str, name: &str, host: bool, friend: bool| {
        let mut v = json!({"id": id, "name": name, "avatar": null, "host": host});
        if friend {
            v["friend"] = json!(true);
        }
        v
    };
    let room = |code: &str, name: &str, max: u32, players: Vec<Value>| {
        json!({
            "code": code, "name": name, "host": players.first().cloned(), "members": players.len(),
            "max_members": max, "category": "f1_2025", "created_at": 0, "players": players,
        })
    };
    json!([
        room(
            "F1-LAWSON",
            "Liam Lawson's room",
            5,
            vec![
                player("u_liam", "Liam Lawson", true, false),
                player("u_max", "Max", false, false),
                player("100000000000000002", "Jordi", false, true),
                player("100000000000000005", "Kenji", false, true),
            ]
        ),
        room(
            "F1-SUNDAY",
            "Sunday league",
            10,
            vec![
                player("100000000000000003", "Ashton", true, true),
                player("100000000000000008", "Priya", false, false),
                player("100000000000000009", "Oscar", false, false),
                player("100000000000000010", "Felix", false, false),
                player("100000000000000004", "Mia", false, true),
                player("100000000000000011", "Nyx", false, false),
                player("100000000000000012", "Sam", false, false),
                player("100000000000000017", "Theo", false, false),
            ]
        ),
        room(
            "F1-WETSPA",
            "Wet Spa practice",
            8,
            vec![player("100000000000000016", "Hana", true, false)]
        ),
    ])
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
                "members":3,"max_members":10,"category":"f1_2025"}]"#,
        )
        .unwrap();
        assert!(rooms(false, Some(file.as_os_str())).is_none(), "a release build");
        let list = rooms(true, Some(file.as_os_str())).expect("a debug build");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].max_members, 10);
        assert!(rooms(true, None).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_made_up_room_list_names_its_players() {
        let mock = std::ffi::OsStr::new("mock");
        assert!(rooms(false, Some(mock)).is_none(), "a release build");
        let list = rooms(true, Some(mock)).expect("a debug build");
        assert_eq!(list.len(), 3);
        assert!(
            list.iter()
                .all(|r| u32::try_from(r.players.len()).ok() == Some(r.members))
        );
        assert!(
            list.iter()
                .all(|r| r.players.first().is_some_and(|p| p.host && p.id == r.host.id))
        );
        assert!(list[0].players.iter().any(|p| p.friend));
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
                Some("your Discord account does not have Multiplayer Access".into())
            )
            .as_deref(),
            Some("your Discord account does not have Multiplayer Access")
        );
        assert_eq!(refusal(true, Some("  ".into())), None);
        assert_eq!(
            refusal(false, Some("refused".into())),
            None,
            "a release build reads none"
        );
    }
}
