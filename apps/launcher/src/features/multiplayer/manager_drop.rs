//! Deleting a multiplayer career for every player, or leaving another player's, and the most careers a player can be in.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::multiplayer::{Career, Dropped, Storage};
use swofty_i18n::{tr, trf};

use super::manager::Work;
use super::manager_careers::{day, title};
use crate::app::app_log::note;
use crate::shell::Shell;
use crate::shell::notices::{Notification, post};
use crate::ui::Answers;
use crate::ui::scale::px;
use crate::ui::theme::Palette;

/// How the player gets rid of a career.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Exit {
    /// Theirs: it goes for every player.
    Delete,
    /// Another player's: only this player goes.
    Leave,
}

fn way_out(c: &Career) -> Option<Exit> {
    match (c.can.as_deref(), c.owned) {
        (Some("delete"), true) => Some(Exit::Delete),
        (Some("leave"), false) => Some(Exit::Leave),
        _ => None,
    }
}

/// What the player is asked first: the title, the text and the button.
fn question(c: &Career, how: Exit) -> (String, String, &'static str) {
    let career = [Some(title(c)), day(c)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" \u{00b7} ");
    let (title, text, button) = match how {
        Exit::Delete => (
            trf!("Delete this career? {career}", career = career),
            tr("This deletes the career for all players. Nobody can open it again."),
            tr("Delete for everyone"),
        ),
        Exit::Leave => (
            trf!("Leave this career? {career}", career = career),
            tr(
                "The other players keep the career, and the AI takes over your team. To play it again, you need a new invite from the host.",
            ),
            tr("Leave career"),
        ),
    };
    let save = tr(
        "Your save of it on this PC goes to a \"deleted\" folder and stays there for 30 days. Your own careers aren't touched.",
    );
    (title, format!("{text}\n\n{save}"), button)
}

/// Asks the [`question`] and runs `go` only from its red button.
fn ask(
    (title, text, button): (String, String, &'static str),
    go: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let go = Rc::new(go);
    window.open_alert_dialog(cx, move |alert, _, _| {
        let go = go.clone();
        alert
            .width(px(480.))
            .title(title.clone())
            .description(text.clone())
            .footer(Answers::danger(button))
            .on_ok(move |_, _, cx| {
                go(cx);
                true
            })
    });
}

/// What is said once the career is gone.
fn gone(how: Exit, done: &Dropped) -> String {
    let mut text = match how {
        Exit::Delete => tr("The career is deleted for all players."),
        Exit::Leave => tr("You left the career."),
    }
    .to_owned();
    if !done.stayed.is_empty() {
        text.push(' ');
        text.push_str(&trf!(
            "These saves of it are still in the game: {saves}. Delete them there if you don't need them.",
            saves = done.stayed.join(", ")
        ));
    }
    text
}

/// A new career's save is 1.1 to 1.7 MB on the server.
const NEW_SAVE: u64 = 2 << 20;

/// Why a player who is in `count` careers can't start another one, once the server said what an account can have.
fn full(count: usize, limit: Option<u64>, storage: Option<Storage>) -> Option<String> {
    if limit.is_some_and(|l| count as u64 >= l) {
        return Some(trf!(
            "You are in {count} F1 Manager 2024 careers, the most an account can have. Leave or delete a career first.",
            count = count
        ));
    }
    storage
        .filter(|s| s.used.saturating_add(NEW_SAVE) > s.limit)
        .map(|_| {
            tr("Your F1 Manager 2024 careers have used up your space on the server. Leave or delete a career first.")
                .to_owned()
        })
}

impl Shell {
    /// Why no new career can be made: the player is in, or stores, as much as the server allows.
    pub(super) fn manager_careers_full(&self) -> Option<String> {
        let kept = &self.manager.kept;
        full(kept.list.len(), kept.limit, kept.storage)
    }

    /// The outlined button that deletes or leaves the career, with its icon on the big card (`hero`); none when the
    /// server or the module can't.
    pub(super) fn manager_drop_button(
        &self,
        c: &Career,
        hero: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let how = way_out(c)?;
        let (icon, label) = match how {
            Exit::Delete => (IconName::Trash, tr("Delete")),
            Exit::Leave => (IconName::LogOut, tr("Leave")),
        };
        let look = ButtonCustomVariant::new(cx)
            .color(p.hover)
            .foreground(p.text)
            .hover(p.border)
            .active(p.elevated);
        let running = self.manager_running();
        let id = c.career_id.clone();
        Some(
            Button::new(SharedString::from(format!("f1m-mp-career-drop-{id}")))
                .custom(look)
                .border_1()
                .border_color(p.border)
                .h(px(34.))
                .px(px(12.))
                .when(hero, |b| b.w_full().icon(icon))
                .label(label)
                .when(running, |b| b.tooltip(tr("Close F1 Manager 2024 first")))
                .loading(self.manager.working == Some(Work::DropCareer) && self.manager.kept.dropping(&id))
                .disabled(running || self.manager.working.is_some())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.manager_ask_drop(&id, window, cx);
                })),
        )
    }

    fn manager_ask_drop(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((c, how)) = self
            .manager
            .kept
            .list
            .iter()
            .find(|c| c.career_id == id)
            .and_then(|c| Some((c, way_out(c)?)))
        else {
            return;
        };
        let asked = question(c, how);
        let (shell, id) = (cx.entity().downgrade(), id.to_owned());
        let go = move |cx: &mut App| {
            let id = id.clone();
            shell.update(cx, |s, cx| s.manager_drop_career(id, how, cx)).ok();
        };
        ask(asked, go, window, cx);
    }

    fn manager_drop_career(&mut self, id: String, how: Exit, cx: &mut Context<Self>) {
        if self.manager.working.is_some() {
            return;
        }
        self.manager.kept.drops(&id);
        self.manager_run(
            Work::DropCareer,
            {
                let id = id.clone();
                move |ask, client| {
                    ask.with(|here| client.drop_career(&ask.token, here, &id, how == Exit::Delete))
                }
            },
            move |this, got, cx| {
                this.manager.kept.look_again();
                match got {
                    Ok(done) => {
                        this.manager.kept.list.retain(|c| c.career_id != id);
                        let of = match how {
                            Exit::Delete => "deleted",
                            Exit::Leave => "left",
                        };
                        note(&format!(
                            "multiplayer: F1 Manager 2024: a career was {of}; its save: {}; still in the game: {}{}",
                            done.moved.as_deref().unwrap_or("none moved"),
                            done.stayed.len(),
                            done.trouble.as_ref().map(|t| format!("; {t}")).unwrap_or_default()
                        ));
                        post(Notification::success(gone(how, &done)), cx);
                    }
                    Err(e) => {
                        note(&format!(
                            "multiplayer: F1 Manager 2024: a career didn't go: {e}"
                        ));
                        this.manager.error = Some(e);
                    }
                }
            },
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{App, TestAppContext, Window};
    use serde_json::json;

    use super::{Career, Dropped, Exit, Storage, ask, full, gone, question, way_out};
    use crate::app::dialog_keys::testing::{Deleted, Question};

    fn career(owned: bool, can: Option<&str>) -> Career {
        serde_json::from_value(json!({
            "career_id": "123456789012", "owned": owned, "can": can,
            "meta": {"team_id": 3, "teams": {"3": "Red Bull Racing"}, "day": 45_354},
            "members": [{"user_id": "100", "name": "Alex", "owner": true}],
        }))
        .unwrap()
    }

    #[test]
    fn a_career_goes_only_the_way_the_server_offers() {
        assert_eq!(way_out(&career(true, Some("delete"))), Some(Exit::Delete));
        assert_eq!(way_out(&career(false, Some("leave"))), Some(Exit::Leave));
        for c in [
            career(true, None),
            career(false, None),
            career(false, Some("delete")),
        ] {
            assert_eq!(way_out(&c), None);
        }
    }

    #[test]
    fn the_question_names_the_career_and_says_who_loses_it() {
        let (title, text, button) = question(&career(true, None), Exit::Delete);
        assert!(
            title.contains("Red Bull Racing") && title.contains("3 Mar, 2024"),
            "{title}"
        );
        assert!(
            text.contains("for all players") && text.contains("30 days"),
            "{text}"
        );
        assert_eq!(button, "Delete for everyone");
        let (title, text, button) = question(&career(false, None), Exit::Leave);
        assert!(title.contains("Hosted by Alex"), "{title}");
        assert!(
            text.contains("the AI takes over your team") && text.contains("30 days"),
            "{text}"
        );
        assert_eq!(button, "Leave career");
    }

    fn delete_career(deleted: Deleted, window: &mut Window, cx: &mut App) {
        let asked = question(&career(true, Some("delete")), Exit::Delete);
        ask(asked, move |_| deleted.add(), window, cx);
    }

    #[gpui_kit::test]
    fn a_career_stays_on_enter_after_a_click_on_the_title_strip(cx: &mut TestAppContext) {
        Question::ask(cx, delete_career).title_strip_then_enter_does_nothing();
    }

    #[gpui_kit::test]
    fn a_career_goes_on_enter_on_its_own_button(cx: &mut TestAppContext) {
        Question::ask(cx, delete_career).tab_then_enter_deletes();
    }

    #[test]
    fn saves_that_stayed_are_named() {
        let mut done = Dropped {
            moved: Some("save4".into()),
            ..Dropped::default()
        };
        assert_eq!(gone(Exit::Leave, &done), "You left the career.");
        done.stayed = vec!["save3".into(), "save5".into()];
        assert!(gone(Exit::Delete, &done).contains("save3, save5"));
    }

    #[test]
    fn a_new_career_waits_for_a_free_place_only_when_the_server_said_the_limit() {
        assert_eq!(full(30, None, None), None);
        assert_eq!(full(29, Some(30), None), None);
        for count in [30, 31] {
            let text = full(count, Some(30), None).unwrap();
            assert!(text.contains(&count.to_string()) && text.ends_with("Leave or delete a career first."));
        }
    }

    #[test]
    fn a_new_career_waits_for_space_on_the_server() {
        let limit = 128 << 20;
        let at = |used| full(3, Some(30), Some(Storage { used, limit }));
        assert_eq!(at(limit - super::NEW_SAVE), None);
        for used in [limit - super::NEW_SAVE + 1, limit, u64::MAX] {
            assert!(at(used).unwrap().ends_with("Leave or delete a career first."));
        }
    }
}
