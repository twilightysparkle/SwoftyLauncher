//! The live room as the module reads it for this player: the in-game page's `live` document, with each player's
//! seat state worked out from it.

use serde::Deserialize;

/// The live room's state for this player (`live.state`'s `live`). A field the module doesn't send reads as its default.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct LivePage {
    /// Always 2: the room runs live. There is no saves fallback.
    pub phase: u8,
    /// This player's account id.
    pub me: String,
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
    /// Why the room's live engine stopped for this player.
    pub blocked: Option<String>,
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
    /// Whether this player watches the room without a team.
    pub spectator: bool,
    pub ping_ms: Option<u32>,
    /// Why this player's game can't play the room live, when it can't.
    pub blocked: Option<String>,
    /// What this player's game lacks for the live room, when it's known.
    pub live: Option<Check>,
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
    pub session: Option<String>,
    pub gate: Option<Gate>,
}

/// The session start waiting for players: who it waits for, and the host's can-start-without list and countdown.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Gate {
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

    /// Why the host's session start is refused, one line per player whose live-ready check doesn't pass, in the
    /// engine's words (`Ari: race.control (unavailable)`, `Ari: no live report yet`). Empty when everyone is ready.
    pub fn launch_refusals(&self) -> Vec<String> {
        self.members
            .iter()
            .filter(|m| !m.spectator)
            .filter_map(|m| {
                let why = match (&m.live, &m.blocked) {
                    (_, Some(reason)) => reason.clone(),
                    (None, None) => "no live report yet".to_owned(),
                    (Some(check), None) if !check.missing.is_empty() => {
                        format!("{} (unavailable)", check.missing.join(", "))
                    }
                    _ => return None,
                };
                Some(format!("{}: {why}", m.name))
            })
            .collect()
    }

    /// The state of the seat of `member`.
    pub fn seat(&self, member: &PageMember) -> Seat {
        let gate = self.race.as_ref().and_then(|r| r.gate.as_ref());
        let waits = |ids: &[String]| ids.contains(&member.id);
        let blocked = member.blocked.is_some() || member.live.as_ref().is_some_and(|c| !c.missing.is_empty());
        if member.spectator {
            Seat::Spectating
        } else if !member.connected {
            Seat::Away
        } else if blocked {
            Seat::Blocked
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
    fn a_launch_is_refused_for_each_player_whose_check_does_not_pass() {
        let mut ready = member("u-ari");
        ready.live = Some(Check { missing: vec![] });
        let mut lacking = member("u-bo");
        lacking.live = Some(Check {
            missing: vec!["race.control".into(), "race.puppet".into()],
        });
        let silent = member("u-cy");
        let mut spectating = member("u-di");
        spectating.spectator = true;
        let page = LivePage {
            members: vec![ready, lacking, silent, spectating],
            ..LivePage::default()
        };
        assert_eq!(
            page.launch_refusals(),
            vec![
                "U-BO: race.control, race.puppet (unavailable)",
                "U-CY: no live report yet"
            ]
        );
    }

    fn member(id: &str) -> PageMember {
        PageMember {
            id: id.into(),
            name: id.to_uppercase(),
            connected: true,
            ..PageMember::default()
        }
    }

    #[test]
    fn a_seat_is_away_spectating_syncing_ready_working_or_in_game() {
        let mut page = LivePage {
            members: vec![member("a"), member("b"), member("c"), member("d"), member("e")],
            ..LivePage::default()
        };
        page.members[0].ready = true;
        page.members[1].connected = false;
        page.members[2].spectator = true;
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
