//! The question before a restore from the plain store. A restore replaces a whole mode, so it says that the mode's other
//! careers go back too.

use std::rc::Rc;

use gpui_kit::component::WindowExt;
use gpui_kit::{App, Context, Window};
use swofty_core::saves::plain::Plain;
use swofty_core::saves::vault::careers::mode_label;
use swofty_i18n::{tr, trf};

use crate::shell::Shell;
use crate::shell::notices::{Notification, Notify};
use crate::ui::Answers;
use crate::ui::scale::px;

/// When a copy was written, on this PC's clock.
pub(crate) fn copy_time(at: i64) -> String {
    let t = swofty_core::social::clock::local(at);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        t.year, t.month, t.day_of_month, t.hour, t.minute
    )
}

pub(super) fn restore_question(modes: &[String], at: i64) -> String {
    let labels: Vec<String> = modes.iter().map(|m| mode_label(Some(m))).collect();
    trf!(
        "Every career in {modes} goes back to the copy from {when}, not just the one you want back. This happens the next time you press Play. Right before it, the launcher keeps your whole save as a pinned version under Career saves.",
        modes = labels.join(", "),
        when = copy_time(at)
    )
}

pub(super) fn ask(
    title: &'static str,
    question: String,
    answer: &'static str,
    act: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let act = Rc::new(act);
    window.open_alert_dialog(cx, move |alert, _, _| {
        let act = act.clone();
        alert
            .width(px(480.))
            .title(title)
            .description(question.clone())
            .footer(Answers::new(answer))
            .on_ok(move |_, window, cx| {
                act(window, cx);
                true
            })
    });
}

impl Shell {
    /// Asks, then restores `modes` of `source` from `generation` at the next Play.
    pub(crate) fn ask_restore_modes(
        &mut self,
        source: &str,
        modes: &[String],
        generation: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.restore_has_to_wait(window, cx) {
            return;
        }
        let copy = Plain::of_source(&self.store.root, source).manifest(generation);
        let Some(copy) = copy else {
            for mode in modes {
                self.restore_mode(source, mode, generation, window, cx);
            }
            return;
        };
        let shell = cx.entity().downgrade();
        let (source, modes) = (source.to_owned(), modes.to_vec());
        ask(
            tr("Restore from the saved copy?"),
            restore_question(&modes, copy.written_at),
            tr("Restore"),
            move |window, cx| {
                shell
                    .update(cx, |s, cx| {
                        if s.restore_has_to_wait(window, cx) {
                            return;
                        }
                        for mode in &modes {
                            s.restore_mode(&source, mode, generation, window, cx);
                        }
                    })
                    .ok();
            },
            window,
            cx,
        );
    }

    /// Says so and is true while F1 25 runs or starts: that session has made its copy of the save already.
    fn restore_has_to_wait(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let wait = swofty_core::saves::plain::session_runs(&self.store.root);
        if wait {
            let note = Notification::warning(tr(
                "F1 25 is running, or its files are still being put back. Close the game, wait a moment, then choose Restore again.",
            ));
            window.notify(note, cx);
        }
        wait
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{App, TestAppContext, Window};
    use swofty_i18n::tr;

    use super::{ask, copy_time, restore_question};
    use crate::app::dialog_keys::testing::{Deleted, Question};

    fn restore(restored: Deleted, window: &mut Window, cx: &mut App) {
        let question = restore_question(&["driver_career_26".to_owned()], 1_793_404_800);
        ask(
            tr("Restore from the saved copy?"),
            question,
            tr("Restore"),
            move |_, _| restored.add(),
            window,
            cx,
        );
    }

    #[gpui_kit::test]
    fn nothing_is_restored_on_enter_right_away(cx: &mut TestAppContext) {
        Question::ask(cx, restore).enter_right_away_cancels();
    }

    #[gpui_kit::test]
    fn nothing_is_restored_on_escape(cx: &mut TestAppContext) {
        Question::ask(cx, restore).escape_cancels();
    }

    #[gpui_kit::test]
    fn the_restore_runs_once_on_its_own_button(cx: &mut TestAppContext) {
        Question::ask(cx, restore).tab_then_enter_deletes();
    }

    #[test]
    fn the_question_names_every_mode_and_the_time_of_the_copy() {
        let modes = ["driver_career_26".to_owned(), "my_team_career_26".to_owned()];
        let question = restore_question(&modes, 1_793_404_800);
        assert!(
            question.contains("Driver Career 26, My Team Career 26"),
            "{question}"
        );
        assert!(question.contains(&copy_time(1_793_404_800)), "{question}");
    }

    /// A restore replaces a whole mode, so every button that starts one asks first.
    #[test]
    fn only_the_question_starts_a_restore() {
        assert_eq!(
            super::super::tests::callers_of("restore_mode"),
            ["ask_restore.rs"]
        );
    }
}
