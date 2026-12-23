//! The careers the room server keeps for the player: a room that was left can be opened again from here, in a new room
//! that goes on from the server's save.

use std::time::{Duration, Instant};

use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::names;
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, Career, LastDays, Room, Source};
use swofty_i18n::{tr, trf};

use super::manager::Work;
use crate::app::app_log::note;
use crate::shell::Shell;
use crate::ui::format::ago_since;
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::Palette;

/// How often the careers are read again while the lobby shows them.
const CAREERS_EVERY: Duration = Duration::from_secs(60);

/// The player's careers on the room server, as last read.
#[derive(Default)]
pub(crate) struct Kept {
    pub(super) list: Vec<Career>,
    read: Option<Instant>,
    /// When the read that gave `list` started.
    listed: Option<Instant>,
    loading: bool,
    failed: bool,
    /// The career a room is being opened for, by id.
    opening: Option<String>,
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

/// The team the player hosts the career with, or whose career it is.
pub(super) fn title(c: &Career) -> String {
    let named = |s: Option<&str>| s.filter(|s| !s.trim().is_empty()).map(str::to_owned);
    let career = || tr("Career").to_owned();
    if !c.owned {
        let host = c.members.iter().find(|m| m.owner);
        return named(host.map(|h| h.name.as_str()))
            .map_or_else(career, |host| trf!("Hosted by {host}", host = host));
    }
    let team = c.meta["team_id"].as_i64().map(|t| t.to_string());
    named(team.and_then(|t| c.meta["teams"][t.as_str()].as_str()))
        .or_else(|| named(c.meta["team"].as_str()))
        .unwrap_or_else(career)
}

/// The career's day, its players, and when it last changed when the module says so.
pub(super) fn detail(c: &Career) -> String {
    let players: Vec<&str> = c
        .members
        .iter()
        .map(|m| m.name.trim())
        .filter(|n| !n.is_empty())
        .collect();
    let day = c.meta["day"].as_i64().map(names::shown);
    let players = (!players.is_empty()).then(|| players.join(", "));
    let played = (c.updated_at > 0).then(|| trf!("last played {ago}", ago = ago_since(c.updated_at as f64)));
    [day, players, played]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" \u{00b7} ")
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
    let day = names::shown(last.day);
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
                        .and_then(|client| client.careers(&token))
                })
                .await;
            this.update(cx, |this, cx| {
                let kept = &mut this.manager.kept;
                kept.loading = false;
                kept.failed = got.is_err();
                match got {
                    Ok(list) => {
                        kept.list = list;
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
    fn manager_open_career(&mut self, id: String, cx: &mut Context<Self>) {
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
                    this.manager.error = Some(e);
                }
            },
            cx,
        );
    }

    /// The player's careers on the server; nothing for a player who has none.
    pub(super) fn manager_careers(&self, blocked: bool, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let m = &self.manager;
        let kept = &m.kept;
        if m.refused.is_some() || (kept.list.is_empty() && !kept.failed) {
            return None;
        }
        let small = |text: String| div().text_size(font_px(13.)).text_color(p.text_muted).child(text);
        let section = v_flex()
            .gap(px(4.))
            .child(self.section_head(tr("YOUR CAREERS"), p));
        if kept.list.is_empty() {
            return Some(section.child(small(
                tr("Your careers didn't load. They are read again in a minute.").to_owned(),
            )));
        }
        let rows = kept.list.iter().map(|c| {
            let action = match way(c) {
                Way::Open => {
                    let id = c.career_id.clone();
                    let opening = m.working == Some(Work::OpenCareer) && kept.opening.as_ref() == Some(&id);
                    Button::new(SharedString::from(format!("f1m-mp-career-open-{id}")))
                        .outline()
                        .tap_sm()
                        .label(tr("Open"))
                        .tooltip(tr(
                            "Makes a new room for this career, with a new invite code to share.",
                        ))
                        .loading(opening)
                        .disabled(blocked)
                        .on_click(cx.listener(move |this, _, _, cx| this.manager_open_career(id.clone(), cx)))
                        .into_any_element()
                }
                Way::Join(code) => {
                    Button::new(SharedString::from(format!("f1m-mp-career-join-{}", c.career_id)))
                        .outline()
                        .tap_sm()
                        .label(tr("Join"))
                        .disabled(blocked)
                        .on_click(cx.listener(move |this, _, _, cx| this.manager_look(code.clone(), cx)))
                        .into_any_element()
                }
                Way::Said(text) => small(text).into_any_element(),
            };
            h_flex()
                .py(px(8.))
                .gap(px(16.))
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .truncate()
                                .text_size(font_px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title(c)),
                        )
                        .child(small(detail(c)).truncate()),
                )
                .child(div().flex_shrink_0().child(action))
        });
        Some(section.children(rows))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use std::time::{Duration, Instant};

    use super::{Career, Kept, LastDays, Room, Way, behind_line, detail, stays_line, title, way};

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
        assert_eq!(detail(&c), "3 Mar, 2024 \u{00b7} Alex, Maya");
        c.updated_at = 1_700_000_000;
        assert!(detail(&c).contains("last played"), "{}", detail(&c));
        c.meta = json!({"team": "Red Bull"});
        assert_eq!(title(&c), "Red Bull");
        assert_eq!(title(&career(false, Value::Null)), "Hosted by Alex");
        let bare: Career = serde_json::from_value(json!({"career_id": "1", "owned": true})).unwrap();
        assert_eq!((title(&bare).as_str(), detail(&bare).as_str()), ("Career", ""));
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
