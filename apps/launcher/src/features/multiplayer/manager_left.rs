//! The line about the career of a room the player left or that closed: how far the server has it, and how to go on.

use std::time::Instant;

use gpui_kit::component::h_flex;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::names;
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, Career, KeptSave, LastDays, Link, Room};
use swofty_i18n::{tr, trf};

use super::manager::Work;
use crate::shell::Shell;
use crate::shell::play_bar::link;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

/// The room the player left, or the closed one they are still in.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Left {
    room: String,
    career: String,
    host: bool,
    /// The room closed and the player hasn't left it.
    closed: bool,
    /// The day the server confirmed on leaving.
    confirmed: Option<i64>,
    /// The host has days the server didn't get.
    behind: bool,
    /// The server's save as the host last sent or took it.
    held: Option<KeptSave>,
    /// The career version the player last took, and its day.
    taken: Option<(u64, i64)>,
    since: Instant,
    dismissed: bool,
}

impl Left {
    /// None before the career is on the server.
    pub(super) fn of(room: &Room, since: Instant) -> Option<Self> {
        Some(Self {
            room: room.code.clone(),
            career: room.career.clone()?,
            host: room.host,
            closed: false,
            confirmed: None,
            behind: false,
            held: None,
            taken: room.day.filter(|_| !room.host).map(|day| (room.version, day)),
            since,
            dismissed: false,
        })
    }

    pub(super) fn after(self, last: Option<&LastDays>, held: Option<KeptSave>) -> Self {
        Self {
            confirmed: last.filter(|l| l.saved).map(|l| l.day),
            behind: last.is_some_and(|l| !l.saved),
            held,
            ..self
        }
    }

    /// The day the server's save is on, when that is certain. The day in `career` isn't: the host's running game
    /// moves it before the save follows.
    fn day(&self, career: Option<&Career>) -> Option<i64> {
        if self.confirmed.is_some() {
            return self.confirmed;
        }
        let career = career.filter(|c| c.career_id == self.career)?;
        if !self.host {
            return self.taken.filter(|t| t.0 == career.version).map(|t| t.1);
        }
        let stored = career.save.as_ref()?;
        self.held
            .as_ref()
            .filter(|h| h.sha256.eq_ignore_ascii_case(&stored.sha256))
            .map(|h| h.day)
    }

    /// `career` is the server's answer since the room was left or closed.
    fn line(&self, career: Option<&Career>) -> String {
        let saved = match self.day(career) {
            Some(day) => trf!(
                "Your room's career is saved up to {day}.",
                day = names::shown(day)
            ),
            None if self.behind => {
                tr("Your room's career is on the server without its last days.").to_owned()
            }
            None => tr("Your room's career is saved.").to_owned(),
        };
        if self.closed {
            return saved;
        }
        let next = match self.host {
            true => tr("Open the room again to go on. Continue in the game opens your own career."),
            false => tr("Join the room again to go on with it. Continue in the game opens your own career."),
        };
        [saved.as_str(), next].join(" ")
    }
}

/// Whether what is known of the last room still stands with the player in `room`.
fn stands(left: &Left, room: Option<&Room>, closed: bool) -> bool {
    room.is_none_or(|r| closed && left.closed && r.code == left.room)
}

impl Shell {
    pub(super) fn manager_room_closed(&self) -> bool {
        let view = &self.manager.view;
        matches!(view.link, Some(Link::Closed(_))) && view.other.is_none()
    }

    /// Takes the line away once a room is open again, and has one for a room that closed.
    pub(super) fn manager_left_tick(&mut self, cx: &mut Context<Self>) {
        let closed = self.manager_room_closed();
        let m = &mut self.manager;
        let room = m.view.room.as_ref();
        if m.left.as_ref().is_some_and(|l| !stands(l, room, closed)) {
            m.left = None;
            cx.notify();
        }
        if !closed || m.left.is_some() {
            return;
        }
        let Some(left) = room.and_then(|r| Left::of(r, Instant::now())) else {
            return;
        };
        let (since, host) = (left.since, left.host);
        m.left = Some(Left { closed: true, ..left });
        m.kept.look_again();
        cx.notify();
        if !host {
            return;
        }
        let root = self.store.root.clone();
        cx.spawn(async move |this, cx| {
            let held = cx
                .background_executor()
                .spawn(async move { mp::kept_save(&root) })
                .await;
            this.update(cx, |this, cx| {
                if let Some(left) = this.manager.left.as_mut().filter(|l| l.since == since) {
                    left.held = held;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn manager_left_line(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let m = &self.manager;
        let row = |text: String| {
            h_flex()
                .gap(px(12.))
                .items_start()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(div().min_w_0().child(text))
        };
        let room = m.view.room.as_ref();
        if m.working == Some(Work::Leave) && room.is_some_and(|r| r.host && r.career.is_some()) {
            return Some(row(tr("Your room's career is still being saved.").to_owned()));
        }
        let left = m.left.as_ref().filter(|l| !l.dismissed)?;
        let career = m.kept.since(left.since, &left.career);
        Some(
            row(left.line(career)).child(
                link("f1m-mp-left-dismiss", tr("Dismiss"), p)
                    .flex_shrink_0()
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(left) = this.manager.left.as_mut() {
                            left.dismissed = true;
                        }
                        cx.notify();
                    })),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use serde_json::json;

    use super::{Career, KeptSave, LastDays, Left, Room, stands};

    const DAY: i64 = 45_354;

    fn room(host: bool) -> Room {
        Room {
            code: "F1-ABC123".into(),
            host,
            career: Some("1".into()),
            version: 7,
            day: Some(DAY),
            ..Room::default()
        }
    }

    fn left(host: bool) -> Left {
        Left::of(&room(host), Instant::now()).unwrap()
    }

    fn career(version: u64, sha256: &str) -> Career {
        serde_json::from_value(json!({
            "career_id": "1", "version": version, "save": {"size": 1, "sha256": sha256},
            "meta": {"day": DAY + 9},
        }))
        .unwrap()
    }

    fn held() -> Option<KeptSave> {
        Some(KeptSave {
            day: DAY,
            sha256: "ab".into(),
        })
    }

    fn last(saved: bool) -> LastDays {
        LastDays {
            day: DAY + 3,
            saved,
            ..LastDays::default()
        }
    }

    #[test]
    fn a_room_without_a_career_on_the_server_has_no_line() {
        let bare = Room {
            career: None,
            ..room(true)
        };
        assert_eq!(Left::of(&bare, Instant::now()), None);
    }

    #[test]
    fn days_the_server_confirmed_on_leaving_are_named_at_once() {
        assert_eq!(
            left(true).after(Some(&last(true)), held()).line(None),
            "Your room's career is saved up to 6 Mar, 2024. Open the room again to go on. Continue in the game \
             opens your own career."
        );
    }

    #[test]
    fn a_host_reads_the_day_only_of_the_save_the_server_has() {
        let l = left(true).after(None, held());
        assert_eq!(l.day(None), None, "the server hasn't answered yet");
        assert_eq!(l.day(Some(&career(7, "AB"))), Some(DAY));
        assert_eq!(l.day(Some(&career(7, "cd"))), None);
        assert_eq!(left(true).after(None, None).day(Some(&career(7, "ab"))), None);
        assert!(
            l.line(None)
                .starts_with("Your room's career is saved. Open the room again")
        );
    }

    #[test]
    fn days_the_server_did_not_get_are_never_called_saved() {
        let l = left(true).after(Some(&last(false)), held());
        assert_eq!(l.day(Some(&career(7, "ab"))), Some(DAY));
        assert!(
            l.line(None)
                .starts_with("Your room's career is on the server without its last days. Open")
        );
    }

    #[test]
    fn a_player_joins_again_and_reads_the_day_of_the_version_they_took() {
        let l = left(false).after(None, None);
        assert_eq!(
            l.line(Some(&career(7, "ab"))),
            "Your room's career is saved up to 3 Mar, 2024. Join the room again to go on with it. Continue in \
             the game opens your own career."
        );
        assert_eq!(l.day(Some(&career(8, "ab"))), None, "the host went on");
    }

    #[test]
    fn a_closed_room_keeps_its_own_way_on() {
        let l = Left {
            closed: true,
            ..left(false)
        };
        assert_eq!(
            l.line(Some(&career(7, "ab"))),
            "Your room's career is saved up to 3 Mar, 2024."
        );
    }

    #[test]
    fn the_line_goes_once_a_room_is_open_again() {
        let (gone, r) = (left(true), room(true));
        let closed = Left {
            closed: true,
            ..left(true)
        };
        assert!(stands(&gone, None, false));
        assert!(!stands(&gone, Some(&r), false));
        assert!(stands(&closed, Some(&r), true));
        assert!(!stands(&closed, Some(&r), false));
        let other = Room {
            code: "F1-XYZ789".into(),
            ..room(true)
        };
        assert!(!stands(&closed, Some(&other), true));
    }
}
