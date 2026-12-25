//! The question before a kept mode leaves the save. A removal takes the whole mode, so it names what goes.

use gpui_kit::{Context, Window};
use swofty_core::saves::vault::careers::mode_label;
use swofty_i18n::{tr, trf};

use super::ask_restore::ask;
use crate::shell::Shell;
use crate::shell::notices::{Notification, Notify};

pub(super) fn remove_question(mode: &str, names: &[String]) -> String {
    trf!(
        "Every career in {mode} leaves your save: {careers}. Careers of this mode that the launcher can't show here go too. This happens the next time you press Play. The launcher keeps a copy.",
        mode = mode_label(Some(mode)),
        careers = names.join(", ")
    )
}

impl Shell {
    /// Asks, then takes `mode` of `source` out of the save at the next Play. `names` are its careers on the page.
    pub(super) fn ask_remove_mode(
        &mut self,
        source: &str,
        mode: &str,
        names: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.remove_has_to_wait(window, cx) {
            return;
        }
        let shell = cx.entity().downgrade();
        let question = remove_question(mode, names);
        let (source, mode) = (source.to_owned(), mode.to_owned());
        ask(
            tr("Remove these careers from the save?"),
            question,
            tr("Remove"),
            move |window, cx| {
                shell
                    .update(cx, |s, cx| {
                        if !s.remove_has_to_wait(window, cx) {
                            s.remove_kept_mode(&source, &mode, window, cx);
                        }
                    })
                    .ok();
            },
            window,
            cx,
        );
    }

    /// Says so and is true while F1 25 runs or starts: that session has made its copy of the save already.
    fn remove_has_to_wait(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let wait = swofty_core::saves::plain::session_runs(&self.store.root);
        if wait {
            let note = Notification::warning(tr(
                "F1 25 is running, or its files are still being put back. Close the game, wait a moment, then choose Remove again.",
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

    use super::super::ask_restore::ask;
    use super::remove_question;
    use crate::app::dialog_keys::testing::{Deleted, Question};

    fn remove(removed: Deleted, window: &mut Window, cx: &mut App) {
        ask(
            tr("Remove these careers from the save?"),
            remove_question("driver_career_progressive", &["Ada".to_owned()]),
            tr("Remove"),
            move |_, _| removed.add(),
            window,
            cx,
        );
    }

    #[gpui_kit::test]
    fn nothing_is_removed_on_enter_right_away(cx: &mut TestAppContext) {
        Question::ask(cx, remove).enter_right_away_cancels();
    }

    #[gpui_kit::test]
    fn nothing_is_removed_on_escape(cx: &mut TestAppContext) {
        Question::ask(cx, remove).escape_cancels();
    }

    #[gpui_kit::test]
    fn the_removal_runs_once_on_its_own_button(cx: &mut TestAppContext) {
        Question::ask(cx, remove).tab_then_enter_deletes();
    }

    #[test]
    fn the_question_names_the_mode_and_every_career_shown() {
        let mode = "driver_career_progressive";
        let question = remove_question(mode, &["Ada (Season 2)".to_owned(), "Jacob".to_owned()]);
        let label = swofty_core::saves::vault::careers::mode_label(Some(mode));
        assert!(question.contains(&label), "{question}");
        assert!(question.contains("Ada (Season 2), Jacob"), "{question}");
    }

    /// A removal takes a whole mode, so every button that starts one asks first.
    #[test]
    fn only_the_question_starts_a_removal() {
        assert_eq!(
            super::super::tests::callers_of("remove_kept_mode"),
            ["ask_remove.rs"]
        );
    }
}
