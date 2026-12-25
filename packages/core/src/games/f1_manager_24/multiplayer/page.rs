//! The live room as the module reads it for this player: the in-game page's `live` document, with each player's
//! seat state worked out from it.

use serde::Deserialize;

use super::report;

/// The live room's state for this player (`live.state`'s `live`). A field the module doesn't send reads as its default.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct LivePage {
    /// Always 2: the room runs live. There is no saves fallback.
    pub phase: u8,
    /// This player's account id.
    pub me: String,
    #[serde(deserialize_with = "readable")]
    pub members: Vec<PageMember>,
    pub day: Option<Day>,
    pub race: Option<Race>,
    pub notices: Vec<Notice>,
    pub host_left: bool,
    /// The room waits for this player's game, which lacks a capability.
    pub paused: Option<Paused>,
    /// Why this player's game isn't playing the room live yet: the host's game hasn't started the live session, or
    /// the room can't start it. None while it plays live.
    pub not_live: Option<String>,
    /// The module's code for `not_live`: `starting` until this player's game is in the room.
    pub not_live_kind: Option<String>,
    /// Why the room's live engine stopped for this player.
    pub blocked: Option<String>,
    /// The module's code for `blocked`.
    pub blocked_kind: Option<String>,
}

/// The members this launcher can read. One it can't is left out with a line in the log, and the page stands.
fn readable<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<PageMember>, D::Error> {
    let members = Option::<Vec<serde_json::Value>>::deserialize(d)?.unwrap_or_default();
    Ok(members
        .into_iter()
        .filter_map(|member| match serde_json::from_value(member) {
            Ok(member) => Some(member),
            Err(e) => {
                super::lock(&super::LINES).add(format!(
                    "a player on the room's live page is not what the launcher reads: {e}"
                ));
                None
            }
        })
        .collect())
}

/// The players a refused start names, and what is wrong with each one's game: none when the room only has no report of it.
/// The module's lines are `<name>: no live report yet` and `<name>: <capability> (<status>), ...`.
pub fn refused_players(why: &str) -> Vec<(String, Option<Fault>)> {
    let Some((_, who)) = why.split_once("until every game is ready: ") else {
        return Vec::new();
    };
    who.split("; ")
        .filter_map(|line| {
            if let Some(name) = line.strip_suffix(": no live report yet") {
                return Some((name.to_owned(), None));
            }
            let at = report::LIVE
                .iter()
                .filter_map(|c| line.find(&format!(": {c} (")))
                .min()?;
            Some((line[..at].to_owned(), Some(lacking(&line[at..]))))
        })
        .collect()
}

/// What a room can't play with in a player's game; the launcher words it for the players.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// The version of F1 Manager 2024.
    Version,
    /// Track addons other than the room's.
    Tracks,
    /// The launcher's part in the game lacks something the room needs.
    Core,
    /// Anything else, in the module's words.
    Other(String),
}

/// How the module's `blocked` starts while the game isn't in the room yet, for a module that sends no code.
const NOT_YET: &str = "the room can't start live yet";

fn is_starting(kind: Option<&str>, text: Option<&str>) -> bool {
    match kind {
        Some(kind) => kind == "starting",
        None => text.is_some_and(|t| t.starts_with(NOT_YET)),
    }
}

/// Whether `text` says that the game lacks a capability of the room, as `career.flow is unavailable: why`. A passing state
/// of one is no fault.
fn names_lacking(text: &str) -> bool {
    report::LIVE
        .iter()
        .any(|c| text.contains(&format!("{c} is unavailable")))
}

fn lacking(text: &str) -> Fault {
    match text.contains("unknown build") {
        true => Fault::Version,
        false => Fault::Core,
    }
}

fn fault(kind: Option<&str>, text: &str) -> Fault {
    match kind {
        Some("version") => Fault::Version,
        Some("tracks") => Fault::Tracks,
        Some("capability") => lacking(text),
        _ if text.contains("track addons differ") => Fault::Tracks,
        _ if names_lacking(text) => lacking(text),
        _ => Fault::Other(text.to_owned()),
    }
}

/// The player whose game lacks a capability, and the capability, while the room is paused for it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Paused {
    pub member: String,
    pub name: String,
    pub capability: String,
}

/// What a player's game lacks for the live room: the capabilities it doesn't report as ok.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Check {
    pub missing: Vec<String>,
}

/// A player in the live room.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct PageMember {
    pub id: String,
    pub name: String,
    pub team: Option<i64>,
    pub host: bool,
    /// Whether this player's launcher is in the room's live link.
    pub connected: bool,
    /// Whether this player pressed Continue for the day.
    pub ready: bool,
    /// Whether this player watches the room without a team; none while this player's game doesn't know yet.
    pub spectator: Option<bool>,
    pub ping_ms: Option<u32>,
    /// Why this player's game can't play the room live, when it can't.
    pub blocked: Option<String>,
    /// The module's code for `blocked`.
    pub blocked_kind: Option<String>,
    /// Whether this player's game was started for the room and isn't in it yet. A module that can't tell says false.
    pub starting: bool,
    /// What this player's game lacks for the live room, when it's known.
    pub live: Option<Check>,
}

impl PageMember {
    /// Whether this player is known to watch the room without a team.
    pub fn watches(&self) -> bool {
        self.spectator == Some(true)
    }

    /// Whether this player's game is on its way into the room.
    pub fn is_starting(&self) -> bool {
        self.starting || is_starting(self.blocked_kind.as_deref(), self.blocked.as_deref())
    }

    /// Whether nothing is known of this player's game yet: their launcher sent no check and their game isn't in the room.
    pub fn is_silent(&self) -> bool {
        let heard = self.live.is_some() || self.blocked.is_some() || self.ping_ms.is_some() || self.ready;
        !heard && !self.host && !self.watches() && !self.is_starting()
    }

    /// What the room can't play with in this player's game; none while it is only starting.
    pub fn fault(&self) -> Option<Fault> {
        match &self.blocked {
            Some(text) if !is_starting(self.blocked_kind.as_deref(), Some(text)) => {
                Some(fault(self.blocked_kind.as_deref(), text))
            }
            _ => self
                .live
                .as_ref()
                .filter(|c| !c.missing.is_empty())
                .map(|_| Fault::Core),
        }
    }
}

/// The career's day: its date (`YYYY-MM-DD`), and who the days wait for.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Day {
    pub date: Option<String>,
    pub next: Option<String>,
    pub advancing: bool,
    pub waiting_for: Vec<String>,
    pub can_advance_without: bool,
    pub without_after_s: u64,
}

/// The weekend session, and the session start that waits for players.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Race {
    #[serde(deserialize_with = "session_name")]
    pub session: Option<String>,
    pub gate: Option<Gate>,
}

/// The session start waiting for players: who it waits for, and the host's can-start-without list and countdown.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Gate {
    #[serde(deserialize_with = "session_name")]
    pub session: Option<String>,
    pub waiting_for: Vec<String>,
    pub can_start_without: Vec<String>,
    /// Unix time in milliseconds at which the current wait ends, null when none runs.
    pub wait_until_ms: Option<u64>,
}

/// A line of the room's log.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Notice {
    #[serde(deserialize_with = "id_text")]
    pub id: String,
    pub kind: String,
    pub text: String,
    pub at: i64,
}

/// A session's name. The module sends a running one as the state of the host's game (`weekend_stage`) and an open start
/// as the page's press (`session_type`).
fn session_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let said = serde_json::Value::deserialize(d)?;
    let name = |stage: i64| {
        Some(match stage {
            1 => "Practice 1",
            2 => "Practice 2",
            4 => "Practice 3",
            5 => "Qualifying 1",
            6 => "Qualifying 2",
            7 => "Qualifying 3",
            9 => "Race",
            12 => "Sprint",
            14 => "Sprint Qualifying 1",
            15 => "Sprint Qualifying 2",
            16 => "Sprint Qualifying 3",
            _ => return None,
        })
    };
    Ok(match said {
        serde_json::Value::String(s) => Some(s),
        serde_json::Value::Object(o) => {
            let stage = |key: &str| o.get(key).and_then(serde_json::Value::as_i64).and_then(name);
            Some(
                stage("weekend_stage")
                    .or_else(|| stage("session_type"))
                    .unwrap_or("Session")
                    .to_owned(),
            )
        }
        _ => None,
    })
}

/// A notice's id as text: the live engine numbers its notices, and an older one named them.
fn id_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => s,
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    })
}

/// What a seat shows, in the order the room page asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seat {
    Spectating,
    Away,
    /// The session start waits for this player to load into the session.
    Syncing,
    Ready,
    /// This player's game is on its way into the room.
    Starting,
    /// This player's launcher hasn't said yet what their game can do.
    Silent,
    /// The day waits for this player.
    Working,
    /// This player's game can't play the room: a capability is missing, or the game is blocked.
    Blocked,
    InGame,
}

impl LivePage {
    /// The member with account id `id`.
    pub fn member(&self, id: &str) -> Option<&PageMember> {
        self.members.iter().find(|m| m.id == id)
    }

    /// Whether this player's game is still on its way into the room.
    pub fn starting(&self) -> bool {
        is_starting(self.not_live_kind.as_deref(), self.blocked.as_deref())
    }

    /// Why this player's game isn't in the room, in the module's technical words, for the log.
    pub fn why(&self) -> Option<&str> {
        self.not_live.as_deref().or(self.blocked.as_deref())
    }

    /// Whether this game only waits for the host to be in the room.
    pub fn waits_for_host(&self) -> bool {
        self.starting()
            && self
                .why()
                .is_some_and(|w| w.contains("the host is not in the room") || w.contains("has no host yet"))
    }

    /// What keeps this player's own game out of the room for good; none while it is only starting.
    pub fn own_fault(&self) -> Option<Fault> {
        let refused = match self.starting() {
            true => self.why().filter(|w| names_lacking(w)).map(lacking),
            false => self
                .blocked
                .as_deref()
                .map(|text| fault(self.blocked_kind.as_deref(), text)),
        };
        refused.or_else(|| self.member(&self.me).and_then(PageMember::fault))
    }

    /// The other players whose games the room can't play with, and what is wrong with each.
    pub fn faults(&self) -> Vec<(&PageMember, Fault)> {
        self.members
            .iter()
            .filter(|m| !m.watches() && m.id != self.me)
            .filter_map(|m| Some((m, m.fault()?)))
            .collect()
    }

    /// The state of the seat of `member`.
    pub fn seat(&self, member: &PageMember) -> Seat {
        let gate = self.race.as_ref().and_then(|r| r.gate.as_ref());
        let waits = |ids: &[String]| ids.contains(&member.id);
        let blocked = member.fault().is_some() || (member.id == self.me && self.own_fault().is_some());
        if member.watches() {
            Seat::Spectating
        } else if !member.connected {
            Seat::Away
        } else if blocked {
            Seat::Blocked
        } else if member.is_starting() {
            Seat::Starting
        } else if member.id != self.me && member.is_silent() {
            Seat::Silent
        } else if gate.is_some_and(|g| waits(&g.waiting_for)) {
            Seat::Syncing
        } else if member.ready {
            Seat::Ready
        } else if self.day.as_ref().is_some_and(|d| waits(&d.waiting_for)) {
            Seat::Working
        } else {
            Seat::InGame
        }
    }

    /// The name of each player in `ids`, the ones the page knows, in the order given.
    pub fn names(&self, ids: &[String]) -> Vec<String> {
        ids.iter()
            .map(|id| self.member(id).map_or_else(|| id.clone(), |m| m.name.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_numbered_notices_and_the_not_live_reason_read() {
        let page: LivePage = serde_json::from_value(serde_json::json!({
            "phase": 2,
            "me": "u1",
            "not_live": "the host's game hasn't started the room's live session yet",
            "notices": [{ "id": 7, "kind": "waiting", "text": "Waiting for Swofty", "at": 1 }],
            "status": { "state": "running" },
        }))
        .unwrap();
        assert_eq!(page.notices[0].id, "7");
        assert_eq!(
            page.not_live.as_deref(),
            Some("the host's game hasn't started the room's live session yet")
        );
    }

    #[test]
    fn a_player_without_a_team_whose_part_is_not_known_yet_keeps_the_page() {
        let page: LivePage = serde_json::from_value(serde_json::json!({
            "phase": 2,
            "me": "u1",
            "members": [
                { "id": "u0", "name": "Hana", "team": 1, "host": true, "connected": true, "ready": true, "spectator": false },
                { "id": "u1", "name": "Ari", "team": null, "host": false, "connected": true, "ready": false, "spectator": null },
                { "id": "u2", "name": "Bo", "team": -1, "host": false, "connected": true, "ready": false, "spectator": true },
            ],
        }))
        .unwrap();
        assert_eq!(page.members.len(), 3);
        assert_eq!(page.members[1].spectator, None);
        assert_eq!(page.seat(&page.members[0]), Seat::Ready);
        assert_eq!(page.seat(&page.members[1]), Seat::InGame, "not said to watch");
        assert_eq!(page.seat(&page.members[2]), Seat::Spectating);
    }

    #[test]
    fn a_player_the_launcher_cannot_read_does_not_take_the_page_with_them() {
        let page: LivePage = serde_json::from_value(serde_json::json!({
            "phase": 2,
            "me": "u0",
            "members": [
                { "id": "u0", "name": "Hana", "host": true, "connected": true, "ready": true },
                { "id": "u1", "name": "Ari", "connected": "perhaps" },
            ],
            "day": { "date": "2026-03-01", "waiting_for": ["u1"] },
        }))
        .unwrap();
        let ids: Vec<&str> = page.members.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["u0"]);
        assert_eq!(page.day.unwrap().waiting_for, ["u1"]);
        let none: LivePage = serde_json::from_value(serde_json::json!({ "members": null })).unwrap();
        assert!(none.members.is_empty());
    }

    #[test]
    fn a_running_session_and_an_open_start_read_as_the_module_sends_them() {
        let read = |race: serde_json::Value| -> Race {
            let page: LivePage =
                serde_json::from_value(serde_json::json!({ "phase": 2, "race": race })).unwrap();
            page.race.unwrap()
        };
        for (stage, name) in [
            (1, "Practice 1"),
            (6, "Qualifying 2"),
            (12, "Sprint"),
            (9, "Race"),
        ] {
            let race = read(serde_json::json!({
                "in_session": true,
                "session": { "advancing": false, "build": "Steam 1.11.0", "career_loaded": true, "day": 45350,
                             "in_session": true, "mode": "BP_RaceSimGameMode_C", "saving": false,
                             "screen": "race_weekend", "session_state": 1, "team_id": 3, "weekend_stage": stage },
                "gate": null,
            }));
            assert_eq!(race.session.as_deref(), Some(name));
            let race = read(serde_json::json!({
                "session": null,
                "gate": { "session": { "session_type": stage, "stage": "P1" }, "waiting_for": ["a"] },
            }));
            assert_eq!(race.session, None);
            assert_eq!(race.gate.unwrap().session.as_deref(), Some(name));
        }
        let unknown = read(serde_json::json!({ "session": { "weekend_stage": 0 } }));
        assert_eq!(unknown.session.as_deref(), Some("Session"));
    }

    /// The document of today's module while the game starts, word for word.
    fn starting_page(why: &str) -> LivePage {
        let blocked = format!("the room can't start live yet ({why}) and this game's Continue is not held");
        serde_json::from_value(serde_json::json!({
            "phase": 2,
            "me": "u-ari",
            "not_live": why,
            "not_live_kind": "starting",
            "blocked": blocked,
            "blocked_kind": "starting",
            "members": [
                { "id": "u-ari", "name": "Ari", "connected": true, "blocked": blocked, "blocked_kind": "starting" },
                { "id": "u-bo", "name": "Bo", "host": true, "connected": true },
            ],
        }))
        .unwrap()
    }

    #[test]
    fn a_game_on_its_way_into_the_room_is_starting_and_nothing_is_wrong_with_it() {
        let page = starting_page("this computer's game is not held yet; connection timed out");
        assert!(page.starting() && page.members[0].is_starting() && !page.members[1].is_starting());
        assert_eq!(page.own_fault(), None);
        assert_eq!(page.faults(), vec![]);
        assert_eq!(
            page.why(),
            Some("this computer's game is not held yet; connection timed out")
        );
        let mut older = page.clone();
        older.not_live_kind = None;
        older.blocked_kind = None;
        assert!(older.starting(), "a module that sends no code");
        assert_eq!(older.own_fault(), None);
    }

    #[test]
    fn a_passing_state_of_a_capability_is_no_fault_and_a_missing_host_is_told_apart() {
        let page = starting_page("career.live is pending");
        assert_eq!(page.own_fault(), None);
        assert!(!page.waits_for_host());
        assert!(starting_page("the host is not in the room").waits_for_host());
        assert!(starting_page("the room's career has no host yet").waits_for_host());
    }

    #[test]
    fn a_refused_start_tells_a_silent_player_from_one_whose_game_can_not_play() {
        let why = "the room can't start live until every game is ready: Ari: no live report yet; \
                   Bo: Two: career.flow (unavailable: a hook; is missing), race.read (missing); \
                   Cy: race.read (unavailable: unknown build)";
        assert_eq!(
            refused_players(why),
            vec![
                ("Ari".to_owned(), None),
                ("Bo: Two".to_owned(), Some(Fault::Core)),
                ("Cy".to_owned(), Some(Fault::Version)),
            ]
        );
        assert_eq!(refused_players("the room is closed"), vec![]);
    }

    #[test]
    fn a_game_the_room_can_not_play_with_is_a_fault_even_while_it_starts() {
        let lacks = "this computer's game is not held yet; career.flow is unavailable: a hook is missing";
        assert_eq!(starting_page(lacks).own_fault(), Some(Fault::Core));
        let build = "career.live is unavailable: unknown build, race.read is unavailable: unknown build";
        assert_eq!(starting_page(build).own_fault(), Some(Fault::Version));
    }

    #[test]
    fn the_other_players_faults_are_told_by_kind_and_a_spectators_or_a_silent_one_is_none() {
        let mut ready = member("u-ari");
        ready.live = Some(Check { missing: vec![] });
        let mut lacking = member("u-bo");
        lacking.live = Some(Check {
            missing: vec!["race.control".into(), "race.puppet".into()],
        });
        let silent = member("u-cy");
        let mut spectating = member("u-di");
        spectating.spectator = Some(true);
        spectating.live = lacking.live.clone();
        let mut tracks = member("u-ed");
        tracks.blocked =
            Some("the game's track addons differ from the room's: Imola (slot 3) is missing".into());
        tracks.blocked_kind = Some("tracks".into());
        let mut other = member("u-fi");
        other.blocked = Some("this team is taken".into());
        let page = LivePage {
            me: "u-ari".into(),
            members: vec![ready, lacking, silent, spectating, tracks, other],
            ..LivePage::default()
        };
        let told: Vec<(&str, Fault)> = page
            .faults()
            .into_iter()
            .map(|(m, f)| (m.name.as_str(), f))
            .collect();
        assert_eq!(
            told,
            vec![
                ("U-BO", Fault::Core),
                ("U-ED", Fault::Tracks),
                ("U-FI", Fault::Other("this team is taken".into())),
            ]
        );
        assert_eq!(page.own_fault(), None);
    }

    fn member(id: &str) -> PageMember {
        PageMember {
            id: id.into(),
            name: id.to_uppercase(),
            connected: true,
            ping_ms: Some(20),
            ..PageMember::default()
        }
    }

    #[test]
    fn a_player_nothing_is_known_of_is_silent_until_their_launcher_or_game_speaks() {
        let unheard = PageMember {
            ping_ms: None,
            ..member("u-ari")
        };
        let mut page = LivePage {
            me: "u-bo".into(),
            members: vec![unheard.clone()],
            day: Some(Day {
                waiting_for: vec!["u-ari".into()],
                ..Day::default()
            }),
            ..LivePage::default()
        };
        assert_eq!(
            page.seat(&page.members[0]),
            Seat::Silent,
            "not at work on the day"
        );
        assert_eq!(page.faults(), vec![], "and nothing is wrong with their game");
        page.members[0].live = Some(Check::default());
        assert_eq!(page.seat(&page.members[0]), Seat::Working);
        page.members[0] = member("u-ari");
        assert_eq!(
            page.seat(&page.members[0]),
            Seat::Working,
            "their game is in the room"
        );
        page.members[0] = unheard;
        page.members[0].connected = false;
        assert_eq!(page.seat(&page.members[0]), Seat::Away);
        page.me = "u-ari".into();
        page.members[0].connected = true;
        assert_eq!(page.seat(&page.members[0]), Seat::Working, "this player knows");
    }

    #[test]
    fn a_seat_is_away_spectating_syncing_ready_working_or_in_game() {
        let mut page = LivePage {
            members: vec![member("a"), member("b"), member("c"), member("d"), member("e")],
            ..LivePage::default()
        };
        page.members[0].ready = true;
        page.members[1].connected = false;
        page.members[2].spectator = Some(true);
        page.members[3].connected = true;
        page.members[4].connected = true;
        page.day = Some(Day {
            waiting_for: vec!["e".into()],
            ..Day::default()
        });
        let seats: Vec<Seat> = page.members.iter().map(|m| page.seat(m)).collect();
        assert_eq!(
            seats,
            [
                Seat::Ready,
                Seat::Away,
                Seat::Spectating,
                Seat::InGame,
                Seat::Working
            ]
        );
        page.race = Some(Race {
            session: Some("practice_1".into()),
            gate: Some(Gate {
                waiting_for: vec!["d".into()],
                ..Gate::default()
            }),
        });
        assert_eq!(page.seat(&page.members[3]), Seat::Syncing);
    }

    #[test]
    fn a_page_reads_the_modules_document_and_defaults_what_it_leaves_out() {
        let doc = serde_json::json!({
            "phase": 2,
            "me": "a",
            "members": [{"id": "a", "name": "Ann", "team": 3, "host": true, "connected": true, "ready": false,
                         "ping_ms": null, "blocked": null}],
            "day": {"date": "2026-12-15", "next": null, "advancing": true, "waiting_for": ["a"],
                    "can_advance_without": false, "without_after_s": 30},
            "race": null,
            "notices": [{"id": "n1", "kind": "host", "text": "The host left.", "at": 1765800000}],
            "host_left": false,
        });
        let page: LivePage = serde_json::from_value(doc).unwrap();
        assert_eq!(page.phase, 2);
        assert!(page.members[0].connected);
        assert_eq!(page.members[0].team, Some(3));
        assert_eq!(
            page.day.as_ref().and_then(|d| d.date.clone()).as_deref(),
            Some("2026-12-15")
        );
        assert_eq!(page.notices[0].at, 1_765_800_000);
        assert_eq!(page.seat(&page.members[0]), Seat::Working);
        assert_eq!(LivePage::default().members.len(), 0);
    }
}
