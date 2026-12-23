//! The host's choice between the room's save and this PC's save when neither carries on from the other. The module finds
//! the two and holds everything back until there is an answer; the page shows them and asks once more. Also the way
//! back for a host whose save of the room is gone from the saves folder.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::names;
use swofty_core::games::f1_manager_24::multiplayer::{Keep, Link, Room, SaveAt, SaveChoice};
use swofty_core::games::f1_manager_24::native::track_name;
use swofty_i18n::{tr, trf};

use super::manager::{Dialog, View, Work};
use super::room_dialog::dialog_card;
use crate::shell::Shell;
use crate::shell::notices::{Notification, post};
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{Callout, badge};

/// The choice the page offers: the host's, unless the room is open on another PC of theirs, which then has the say.
fn offered(view: &View) -> Option<&SaveChoice> {
    if view.other.is_some() {
        return None;
    }
    view.room.as_ref().filter(|r| r.host)?.choice.as_ref()
}

/// The save's day and its last race: by its track, or by its date for a track an addon brings.
fn how_far(save: &SaveAt) -> String {
    let race = save
        .race
        .as_ref()
        .and_then(|r| r.track.and_then(track_name).or_else(|| r.day.map(names::shown)));
    match (save.day.map(names::shown), race) {
        (Some(day), Some(race)) => trf!("{day} \u{00b7} last race: {race}", day = day, race = race),
        (Some(day), None) => day,
        (None, Some(race)) => trf!("Last race: {race}", race = race),
        (None, None) => tr("How far it is can't be read").to_owned(),
    }
}

fn choose_label(keep: Keep) -> &'static str {
    match keep {
        Keep::ThisPc => tr("Keep this PC's save"),
        Keep::Room => tr("Use the room's save"),
    }
}

/// What the host's answer does, before they give it.
fn asks(keep: Keep, choice: &SaveChoice) -> String {
    match keep {
        Keep::ThisPc => trf!(
            "The room goes on from this PC's save ({save}). The room's save is copied to the Career Editor's backups first, then replaced for every player.",
            save = how_far(&choice.pc)
        ),
        Keep::Room => trf!(
            "The room goes on from its own save ({save}) the next time you start it. This PC's save is copied to the Career Editor's backups first, then replaced.",
            save = how_far(&choice.room)
        ),
    }
}

fn save_gone(view: &View) -> bool {
    view.room.as_ref().is_some_and(|r| r.host && r.save_missing)
}

impl Shell {
    pub(super) fn manager_save_missing(&self, cx: &mut Context<Self>) -> Option<Callout> {
        if !save_gone(&self.manager.view) {
            return None;
        }
        let running = self.manager_running();
        let says = match running {
            true => tr("The room's save isn't on this PC any more. Close F1 Manager 2024 to get it back."),
            false => tr(
                "The room's save isn't on this PC any more. You can get back this PC's furthest save of the career, or the room's if there is none here.",
            ),
        };
        let working = self.manager.working;
        let button = Button::new("f1m-mp-put-back")
            .primary()
            .tap_sm()
            .label(tr("Get the save back"))
            .loading(working == Some(Work::PutBack))
            .disabled(working.is_some() || running)
            .on_click(cx.listener(|this, _, _, cx| this.manager_put_back(cx)));
        Some(Callout::warning(says).actions(h_flex().child(button)))
    }

    fn manager_put_back(&mut self, cx: &mut Context<Self>) {
        self.manager_run(
            Work::PutBack,
            |ask, client| ask.with(|here| client.career_put_back(&ask.token, here)),
            |this, got: Result<Room, String>, cx| match got {
                Ok(_) => post(
                    Notification::success(tr("The room's save is back on this PC.")),
                    cx,
                ),
                Err(e) => this.manager.error = Some(e),
            },
            cx,
        );
    }

    pub(super) fn manager_choice(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let choice = offered(&self.manager.view)?;
        let busy = self.manager.working.is_some();
        let text = |line: String| {
            div()
                .text_size(font_px(13.))
                .line_height(line_px(19.))
                .text_color(p.text_muted)
                .child(line)
        };
        let row = |id: &'static str, title: &'static str, save: &SaveAt, keep: Keep| {
            let sum = choice.save.clone();
            h_flex()
                .gap(px(16.))
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(font_px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(text(how_far(save))),
                )
                .child(
                    Button::new(id)
                        .outline()
                        .tap_sm()
                        .flex_shrink_0()
                        .label(choose_label(keep))
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.manager.error = None;
                            this.manager.dialog = Some(Dialog::Choose(keep, sum.clone()));
                            cx.notify();
                        })),
                )
        };
        let same = (choice.pc.day.is_some() && choice.pc == choice.room).then(|| {
            text(tr("Both are on the same day after the same race, but what is in them differs.").to_owned())
        });
        Some(
            v_flex()
                .gap(px(12.))
                .child(self.section_head(tr("CHOOSE A SAVE"), p))
                .child(text(
                    tr("The room's save and this PC's save don't fit together. Nothing is sent to the room until you choose one, and the other is copied to the Career Editor's backups first.")
                        .to_owned(),
                ))
                .children(same)
                .child(row("f1m-mp-keep-pc", tr("This PC's save"), &choice.pc, Keep::ThisPc))
                .child(row("f1m-mp-keep-room", tr("The room's save"), &choice.room, Keep::Room)),
        )
    }

    /// Asks once more before the host's answer counts. None once the module asks about another save, or nothing.
    pub(super) fn manager_choose_dialog(
        &self,
        keep: Keep,
        save: String,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let choice = offered(&self.manager.view).filter(|c| c.save == save)?;
        let title = match keep {
            Keep::ThisPc => tr("Keep this PC's save?"),
            Keep::Room => tr("Use the room's save?"),
        };
        let running = (keep == Keep::Room && self.manager_running()).then(|| {
            Callout::info(tr(
                "F1 Manager 2024 is running. What you play until you close it isn't sent to the room.",
            ))
        });
        let closed = keep == Keep::ThisPc && matches!(self.manager.view.link, Some(Link::Closed(_)));
        let closed = closed.then(|| {
            Callout::info(tr(
                "Your room is closed. This PC's save goes to it once you open it again.",
            ))
        });
        let working = self.manager.working;
        let go = Button::new("f1m-mp-choose")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .label(choose_label(keep))
            .loading(working == Some(Work::Choose))
            .disabled(working.is_some())
            .on_click(cx.listener(move |this, _, _, cx| this.manager_choose(keep, save.clone(), cx)));
        Some(
            dialog_card(480., p)
                .child(self.dialog_head(
                    badge(IconName::Save, 44., p).into_any_element(),
                    title.to_owned(),
                    Some(asks(keep, choice)),
                    p,
                    cx,
                ))
                .children(running)
                .children(closed)
                .children(self.manager.error.clone().map(Callout::error))
                .child(self.dialog_foot(go, cx)),
        )
    }

    fn manager_choose(&mut self, keep: Keep, save: String, cx: &mut Context<Self>) {
        self.manager_run(
            Work::Choose,
            move |ask, client| ask.with(|here| client.career_choose(&ask.token, here, keep, &save)),
            move |this, got: Result<Room, String>, cx| {
                if matches!(this.manager.dialog, Some(Dialog::Choose(..))) {
                    this.manager.dialog = None;
                }
                match got {
                    Ok(_) if keep == Keep::ThisPc => {
                        post(
                            Notification::success(tr("The room goes on from this PC's save.")),
                            cx,
                        );
                    }
                    // The room says itself when its save opens.
                    Ok(_) => {}
                    Err(e) => this.manager.error = Some(e),
                }
            },
            cx,
        );
    }

    /// Closes the question about a choice the module doesn't offer any more.
    pub(super) fn manager_choice_check(&mut self) {
        let m = &mut self.manager;
        if let Some(Dialog::Choose(_, save)) = &m.dialog
            && offered(&m.view).is_none_or(|c| c.save != *save)
        {
            m.dialog = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use swofty_core::games::f1_manager_24::multiplayer::Live;

    use super::super::manager_other::{Seen, other};
    use super::{Keep, Room, SaveAt, SaveChoice, View, asks, how_far, offered, save_gone};

    fn view(host: bool, choice: bool) -> View {
        let mut room = json!({"code": "F1-ABC123", "host": host, "members": []});
        if choice {
            room["choice"] = json!({
                "save": "aa", "line": "x",
                "room": {"day": 45_748, "race": {"day": 45_746, "track": 2}},
                "pc": {"day": 45_750, "race": null},
            });
        }
        View {
            room: Some(serde_json::from_value::<Room>(room).unwrap()),
            ..View::default()
        }
    }

    fn save(value: serde_json::Value) -> SaveAt {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn only_the_host_is_asked_and_only_while_the_module_asks() {
        assert!(offered(&view(true, true)).is_some());
        assert!(
            offered(&view(true, false)).is_none(),
            "an older module, or no choice"
        );
        assert!(offered(&view(false, true)).is_none(), "another player");
        assert!(offered(&View::default()).is_none(), "no room");
        let coded = |code: &str| View {
            other: other(None, None, Some(code), || Seen::None),
            ..view(true, true)
        };
        assert!(offered(&coded("replaced")).is_none(), "open on another PC");
        assert!(
            offered(&coded("closed")).is_some(),
            "a closed room keeps the question"
        );
    }

    /// Everything this file puts on the page needs a choice offered or a save gone, and its question closes without one.
    #[test]
    fn an_older_module_changes_nothing_on_the_page() {
        let links = [
            json!(null),
            json!({"state": "connecting"}),
            json!({"state": "live"}),
            json!({"state": "down", "why": "timeout"}),
            json!({"state": "closed", "why": "the host closed the room"}),
        ];
        let opens = "Play opens the room's career by itself";
        for host in [true, false] {
            for link in &links {
                let room: Room = serde_json::from_value(json!({
                    "code": "F1-ABC123", "name": "Room", "host": host, "user": "100", "career": "c1",
                    "career_key": "K1", "slot": "/saves/save4.sav", "team": 2, "team_name": "McLaren",
                    "version": 3, "day": 45_748, "members": [], "status": "took version 3", "at": 1,
                    "warnings": ["the tutorial is on", opens], "edits": [], "host_edits": true, "addons": [],
                    "room_addons": true, "live": true, "open_seats": [],
                    "loads": {"slot": "save4", "team": "McLaren", "date": "2025-04-01", "line": opens},
                }))
                .unwrap();
                let live: Live =
                    serde_json::from_value(json!({"link": link, "online": {"100": true}, "outdated": []}))
                        .unwrap();
                assert_eq!(room.told().collect::<Vec<_>>(), ["the tutorial is on"]);
                let view = View {
                    room: Some(room),
                    link: live.link,
                    link_code: live.link_code,
                    online: live.online,
                    outdated: live.outdated,
                    live: live.live,
                    ..View::default()
                };
                assert!(
                    offered(&view).is_none() && !save_gone(&view),
                    "host {host}, {link}"
                );
            }
        }
    }

    #[test]
    fn only_the_host_whose_save_is_gone_gets_it_back() {
        let gone = |host: bool, missing: bool| {
            let mut view = view(host, false);
            view.room.as_mut().unwrap().save_missing = missing;
            save_gone(&view)
        };
        assert!(gone(true, true));
        assert!(!gone(true, false) && !gone(false, true) && !save_gone(&View::default()));
    }

    #[test]
    fn a_save_says_its_day_and_its_last_race_as_far_as_they_are_known() {
        let day = 45_748;
        assert_eq!(
            how_far(&save(json!({"day": day, "race": {"day": day - 2, "track": 19}}))),
            "1 Apr, 2025 \u{00b7} last race: Circuit of the Americas"
        );
        assert_eq!(
            how_far(&save(json!({"day": day, "race": {"day": day - 2, "track": 41}}))),
            "1 Apr, 2025 \u{00b7} last race: 30 Mar, 2025",
            "an addon's track goes by its date"
        );
        assert_eq!(how_far(&save(json!({"day": day, "race": null}))), "1 Apr, 2025");
        assert_eq!(
            how_far(&save(json!({"day": day, "race": {"day": null, "track": null}}))),
            "1 Apr, 2025"
        );
        assert_eq!(how_far(&save(json!({}))), "How far it is can't be read");
    }

    #[test]
    fn the_question_names_the_save_that_goes_on_and_the_copy_of_the_other() {
        let view = view(true, true);
        let choice: &SaveChoice = offered(&view).unwrap();
        let pc = asks(Keep::ThisPc, choice);
        assert!(
            pc.contains("this PC's save (3 Apr, 2025)") && pc.contains("The room's save is copied"),
            "{pc}"
        );
        let room = asks(Keep::Room, choice);
        assert!(
            room.contains("Bahrain") && room.contains("This PC's save is copied"),
            "{room}"
        );
    }
}
