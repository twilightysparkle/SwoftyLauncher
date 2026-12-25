//! The buttons of a question, with "Cancel" first. The dialog puts the focus there as it opens, and the button with the
//! focus always has a frame: the library draws its own only until the mouse moves, so the first Tab went from an unmarked
//! "Cancel" to the button that deletes.

use std::rc::Rc;

use gpui_kit::component::FocusableExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::{Cancel, Confirm, DialogFooter};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

use crate::ui::scale::px;
use crate::ui::theme::palette;

/// The footer of a question.
#[derive(IntoElement)]
pub(crate) struct Answers {
    keep: Button,
    go: Vec<Answer>,
}

impl Answers {
    /// "Cancel" alone; [`Self::or`] adds what else can be done.
    pub(crate) fn cancel() -> Self {
        Self {
            keep: Button::new("cancel").label(tr("Cancel")),
            go: Vec::new(),
        }
    }

    /// "Cancel" and `label`, which runs the question's `on_ok`.
    pub(crate) fn new(label: impl Into<SharedString>) -> Self {
        Self::confirm(Button::new("ok").primary().label(label))
    }

    /// [`Self::new`] with a red button, for what can't be undone.
    pub(crate) fn danger(label: impl Into<SharedString>) -> Self {
        Self::confirm(Button::new("ok").danger().label(label))
    }

    fn confirm(button: Button) -> Self {
        let mut answers = Self::cancel();
        answers.go.push(Answer::new(
            "ok",
            button,
            Some(Rc::new(Confirm { secondary: false })),
        ));
        answers
    }

    /// Another word for "Cancel".
    pub(crate) fn keep(mut self, label: impl Into<SharedString>) -> Self {
        self.keep = self.keep.label(label);
        self
    }

    /// One more button, which does its own work on a click.
    pub(crate) fn or(mut self, id: impl Into<SharedString>, button: impl FnOnce(Button) -> Button) -> Self {
        let id = id.into();
        self.go
            .push(Answer::new(id.clone(), button(Button::new(id)), None));
        self
    }
}

impl RenderOnce for Answers {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        DialogFooter::new()
            .flex_wrap()
            .child(Answer::new("cancel", self.keep, Some(Rc::new(Cancel))))
            .children(self.go)
    }
}

#[derive(IntoElement)]
struct Answer {
    id: SharedString,
    button: Button,
    action: Option<Rc<dyn Action>>,
}

impl Answer {
    fn new(id: impl Into<SharedString>, button: Button, action: Option<Rc<dyn Action>>) -> Self {
        Self {
            id: id.into(),
            button,
            action,
        }
    }
}

impl RenderOnce for Answer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = SharedString::from(format!("answer-{}", self.id));
        let focus = window
            .use_keyed_state(key, cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let framed = focus.is_focused(window);
        let accent = palette(cx).accent_hi;
        let from = focus.clone();
        let button = self
            .button
            .track_focus(&focus)
            .focus_ring(false)
            .when_some(self.action, |b, action| {
                b.on_click(move |_, window, cx| from.dispatch_action(&*action, window, cx))
            });
        div().relative().child(button).when(framed, |d| {
            d.child(
                div()
                    .debug_selector(move || format!("frame-{}", self.id))
                    .absolute()
                    .inset(px(-3.))
                    .rounded(px(9.))
                    .border_2()
                    .border_color(accent),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit::component::WindowExt;
    use gpui_kit::{App, TestAppContext, Window};

    use super::Answers;
    use crate::app::dialog_keys::testing::{Deleted, Question};

    fn discard(deleted: Deleted, window: &mut Window, cx: &mut App) {
        window.open_alert_dialog(cx, move |alert, _, _| {
            let deleted = deleted.clone();
            alert
                .title("Save the changes?")
                .footer(Answers::cancel().or("ok", move |b| {
                    b.label("Discard").on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        deleted.add();
                    })
                }))
        });
    }

    #[gpui_kit::test]
    fn a_button_with_its_own_work_waits_for_tab(cx: &mut TestAppContext) {
        Question::ask(cx, discard).tab_then_enter_deletes();
    }

    #[gpui_kit::test]
    fn a_question_with_its_own_work_is_cancelled_by_enter(cx: &mut TestAppContext) {
        Question::ask(cx, discard).enter_right_away_cancels();
    }

    fn sources(dir: &Path, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                found.push((
                    path.display().to_string(),
                    std::fs::read_to_string(&path).unwrap(),
                ));
            }
        }
    }

    /// What the tests of these buttons show holds for a question only if it has them.
    #[test]
    fn every_question_has_these_buttons() {
        let mut found = Vec::new();
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
        assert!(found.len() > 100, "{}", found.len());
        let own = [
            concat!(".show_", "cancel("),
            concat!(".cancel_", "text("),
            concat!(".", "confirm()"),
        ];
        for (path, code) in found {
            for call in own {
                assert!(!code.contains(call), "{path} has {call}, use ui::Answers");
            }
        }
    }
}
