//! The careers the room server keeps for the player: a room that was left can be opened again from here, in a new room
//! that goes on from the server's save.

use std::time::{Duration, Instant};

use gpui_kit::*;
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, Career, LastDays, Room, Source};
use swofty_i18n::{tr, trf};

use super::manager::Work;
use crate::app::app_log::note;
use crate::shell::Shell;
use crate::ui::format::{ago_since, game_day};

/// How often the careers are read again while the lobby shows them.
const CAREERS_EVERY: Duration = Duration::from_secs(60);

/// The player's careers on the room server, as last read.
#[derive(Default)]
pub(crate) struct Kept {
    pub(super) list: Vec<Career>,
    /// The most careers the player can be in, when the server says so.
    pub(super) limit: Option<u64>,
    /// What the player's careers take on the server and may take, when it says so.
    pub(super) storage: Option<mp::Storage>,
    read: Option<Instant>,
    /// When the read that gave `list` started.
    listed: Option<Instant>,
    loading: bool,
    failed: bool,
    /// The career a room is being opened for, by id.
    opening: Option<String>,
    /// The career being deleted or left, by id.
    dropping: Option<String>,
}

impl Kept {
    /// Has the careers read again at the next tick.
    pub(super) fn look_again(&mut self) {
        self.read = None;
    }

    /// The career `id` as the server had it at `since` or later.
    pub(super) fn since(&self, since: Instant, id: &str) -> Option<&Career> {
        self.listed.filter(|at| *at >= since)?;
        self.list.iter().find(|c| c.career_id == id)
    }

    pub(super) fn preview(list: Vec<Career>) -> Self {
        Self {
            list,
            listed: Some(Instant::now()),
            ..Self::default()
        }
    }

    pub(super) fn preview_failed() -> Self {
        Self {
            failed: true,
            ..Self::default()
        }
    }

    pub(super) fn failed(&self) -> bool {
        self.failed
    }

    /// Whether the server has listed the careers at least once.
    pub(super) fn read_once(&self) -> bool {
        self.listed.is_some()
    }

    /// The career a room is being opened for, by id.
    pub(super) fn opening(&self) -> Option<&str> {
        self.opening.as_deref()
    }

    pub(super) fn drops(&mut self, id: &str) {
        self.dropping = Some(id.to_owned());
    }

    pub(super) fn dropping(&self, id: &str) -> bool {
        self.dropping.as_deref() == Some(id)
    }

    pub(super) fn due(&self) -> bool {
        !self.loading && self.read.is_none_or(|t| t.elapsed() >= CAREERS_EVERY)
    }
}

/// What the player can do with a career.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Way {
    /// Theirs, and no room plays it.
    Open,
    /// Another player's, and the room with this code plays it.
    Join(String),
    Said(String),
}

pub(super) fn way(c: &Career) -> Way {
    match (c.owned, &c.room) {
        (true, None) => Way::Open,
        (true, Some(code)) => Way::Said(trf!("Open in room {code}", code = code)),
        (false, Some(code)) => Way::Join(code.clone()),
        (false, None) => Way::Said(tr("Only the host can open it").to_owned()),
    }
}

fn named(s: Option<&str>) -> Option<String> {
    s.filter(|s| !s.trim().is_empty()).map(str::to_owned)
}

/// The team the player hosts the career with, or whose career it is.
pub(super) fn title(c: &Career) -> String {
    let career = || tr("Career").to_owned();
    if !c.owned {
        let host = c.members.iter().find(|m| m.owner);
        return named(host.map(|h| h.name.as_str()))
            .map_or_else(career, |host| trf!("Hosted by {host}", host = host));
    }
    team_name(c).unwrap_or_else(career)
}

/// The TeamID of the team the career's host has.
pub(super) fn team_id(c: &Career) -> Option<i64> {
    c.meta["team_id"].as_i64()
}

pub(super) fn team_name(c: &Career) -> Option<String> {
    let team = team_id(c).map(|t| t.to_string());
    named(team.and_then(|t| c.meta["teams"][t.as_str()].as_str())).or_else(|| named(c.meta["team"].as_str()))
}

/// The day the career is on.
pub(super) fn day(c: &Career) -> Option<String> {
    c.meta["day"].as_i64().map(game_day)
}

/// When the career last changed, when the module says so.
pub(super) fn played(c: &Career) -> Option<String> {
    (c.updated_at > 0).then(|| trf!("last played {ago}", ago = ago_since(c.updated_at as f64)))
}

/// What leaving `room` means for its career; None before the career is on the server.
pub(super) fn stays_line(room: &Room) -> Option<&'static str> {
    room.career.as_ref()?;
    Some(match room.host {
        true => tr("The career stays on the server; you can open it again under Your careers."),
        false => tr(
            "The career stays on the server; once the host opens it again, you can join it under Your careers.",
        ),
    })
}

/// Where the host's last days are when the server didn't get them.
pub(super) fn behind_line(last: &LastDays) -> String {
    let day = game_day(last.day);
    match &last.slot {
        Some(slot) => trf!(
            "The career's last days, up to {day}, didn't reach the server. They are only on this PC, in {slot}.",
            day = day,
            slot = slot
        ),
        None => trf!(
            "The career's last days, up to {day}, didn't reach the server. Save in the game now to keep them.",
            day = day
        ),
    }
}

impl Shell {
    pub(super) fn manager_read_careers(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.manager_token() else {
            return;
        };
        let kept = &mut self.manager.kept;
        kept.loading = true;
        let asked = Instant::now();
        kept.read = Some(asked);
        let root = self.store.root.clone();
        cx.spawn(async move |this, cx| {
            let got = cx
                .background_executor()
                .spawn(async move {
                    mp::load_unasked(&root, &token)
                        .map_err(|e| e.why.clone())
                        .and_then(|client| client.careers_limited(&token))
                })
                .await;
            this.update(cx, |this, cx| {
                let kept = &mut this.manager.kept;
                kept.loading = false;
                kept.failed = got.is_err();
                match got {
                    Ok(got) => {
                        kept.list = got.careers;
                        kept.limit = got.limit;
                        kept.storage = got.storage;
                        kept.listed = Some(asked);
                    }
                    Err(e) => note(&format!(
                        "multiplayer: F1 Manager 2024: the careers didn't load: {e}"
                    )),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens a new private room for the career `id`, with the server's save of it in a free slot.
    pub(super) fn manager_open_career(&mut self, id: String, cx: &mut Context<Self>) {
        if self.manager.working.is_some() {
            return;
        }
        self.manager.kept.opening = Some(id.clone());
        self.manager_run(
            Work::OpenCareer,
            move |ask, client| {
                ask.copy_fits()?;
                ask.with(|here| client.create(&ask.token, &ask.user, here, &Source::Career(id), false))
            },
            |this, got: Result<Room, String>, _| {
                this.manager.kept.look_again();
                if let Err(e) = got {
                    note(&format!(
                        "multiplayer: F1 Manager 2024: a kept career didn't open: {e}"
                    ));
                    this.manager.error = Some(e);
                }
            },
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use std::time::{Duration, Instant};

    use super::{Career, Kept, LastDays, Room, Way, behind_line, day, played, stays_line, title, way};

    fn career(owned: bool, room: Value) -> Career {
        serde_json::from_value(json!({
            "career_id": "123456789012", "owner": "100", "owned": owned, "version": 7, "room": room,
            "meta": {"team": "Red Bull", "team_id": 3, "teams": {"3": "Red Bull Racing"}, "day": 45_354},
            "members": [{"user_id": "100", "name": "Alex", "owner": true, "save": null},
                        {"user_id": "200", "name": "Maya", "owner": false}],
        }))
        .unwrap()
    }

    #[test]
    fn only_its_host_opens_a_career_and_a_player_joins_the_room_that_plays_it() {
        assert_eq!(way(&career(true, Value::Null)), Way::Open);
        assert!(matches!(way(&career(true, json!("F1-ABC123"))), Way::Said(t) if t.contains("F1-ABC123")));
        assert_eq!(
            way(&career(false, json!("F1-ABC123"))),
            Way::Join("F1-ABC123".into())
        );
        assert!(matches!(way(&career(false, Value::Null)), Way::Said(t) if t.contains("host")));
    }

    #[test]
    fn a_career_read_before_a_moment_says_nothing_about_it() {
        let at = Instant::now();
        let kept = |listed| Kept {
            list: vec![career(true, Value::Null)],
            listed,
            ..Kept::default()
        };
        let after = at + Duration::from_secs(1);
        assert!(kept(None).since(at, "123456789012").is_none());
        assert!(kept(Some(at)).since(after, "123456789012").is_none());
        assert!(kept(Some(after)).since(at, "123456789012").is_some());
        assert!(kept(Some(after)).since(at, "9").is_none());
    }

    #[test]
    fn a_career_is_told_by_its_team_day_and_players() {
        let mut c = career(true, Value::Null);
        assert_eq!(title(&c), "Red Bull Racing");
        assert_eq!(day(&c).as_deref(), Some("3 Mar, 2024"));
        assert_eq!(played(&c), None);
        c.updated_at = 1_700_000_000;
        assert!(played(&c).is_some_and(|p| p.starts_with("last played")));
        c.meta = json!({"team": "Red Bull"});
        assert_eq!(title(&c), "Red Bull");
        assert_eq!(title(&career(false, Value::Null)), "Hosted by Alex");
        let bare: Career = serde_json::from_value(json!({"career_id": "1", "owned": true})).unwrap();
        assert_eq!(
            (title(&bare).as_str(), day(&bare), played(&bare)),
            ("Career", None, None)
        );
    }

    #[test]
    fn leaving_says_where_days_are_that_the_server_did_not_get() {
        let mut last = LastDays {
            day: 45_354,
            slot: Some("save4".into()),
            ..LastDays::default()
        };
        let line = behind_line(&last);
        assert!(
            line.contains("3 Mar, 2024") && line.contains("in save4"),
            "{line}"
        );
        last.slot = None;
        assert!(behind_line(&last).contains("Save in the game now"));
    }

    #[test]
    fn leaving_says_the_career_stays_only_once_the_server_has_it() {
        let mut room = Room {
            host: true,
            ..Room::default()
        };
        assert_eq!(stays_line(&room), None);
        room.career = Some("123456789012".into());
        assert!(stays_line(&room).is_some_and(|l| l.contains("you can open it again")));
        room.host = false;
        assert!(stays_line(&room).is_some_and(|l| l.contains("the host opens it again")));
    }
}
