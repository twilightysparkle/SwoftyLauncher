//! The question before a restore from the plain store. A restore replaces a whole mode, so it says that the mode's other
//! careers go back too.

use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::component::WindowExt;
use gpui_kit::{App, Context, Window};
use swofty_core::saves::plain::Plain;
use swofty_core::saves::team_carry::{self, Fix};
use swofty_core::saves::team_check::{self, Verdict};
use swofty_core::saves::vault::careers::mode_label;
use swofty_i18n::{tr, trf};

use crate::shell::Shell;
use crate::shell::notices::{Notification, Notify};
use crate::ui::Answers;
use crate::ui::scale::px;

pub(super) fn working_line() -> &'static str {
    tr("Working on your save. This takes a moment.")
}

/// Counts the questions asked, so that only the newest one opens once its saves are read.
static ASKED: AtomicU64 = AtomicU64::new(0);

pub(super) fn next_question() -> u64 {
    ASKED.fetch_add(1, Ordering::Relaxed) + 1
}

pub(super) fn still_asked(question: u64) -> bool {
    ASKED.load(Ordering::Relaxed) == question
}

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

/// The warning before a restore that would not bring a career's team back, and the whole version to offer
/// instead: when it was taken, and whether it was found to still hold the team.
pub(super) fn team_question(verdict: &Verdict, version: Option<(i64, bool)>) -> String {
    let warning = match verdict {
        Verdict::Lost(careers) => trf!(
            "Your save no longer holds the team of {careers}. If you restore this copy, the career comes back without its team, and the game can crash when it loads it.",
            careers = careers.join(", ")
        ),
        _ => {
            tr("The launcher could not check whether the My Team careers in this copy still have their team.")
                .to_owned()
        }
    };
    let instead = match version {
        Some((at, true)) => trf!(
            "Restoring the whole version from {when}, under Versions, is the safer way. It takes every career back to that time.",
            when = copy_time(at)
        ),
        Some((at, false)) => trf!(
            "The whole version from {when}, under Versions, may not contain it.",
            when = copy_time(at)
        ),
        None => tr("There is no whole version to restore instead.").to_owned(),
    };
    format!("{warning} {instead}")
}

/// What bringing `career` back does, told before it does it. `profile` is the one it would make.
pub(super) fn bring_back_question(career: &str, fix: &Fix, profile: &str) -> String {
    match fix {
        Fix::Repair { at, .. } => trf!(
            "{career} has lost its car or team. The launcher adds them back from the copy from {when}, the next time you press Play. The career keeps its progress and nothing else in your save changes. Your whole save is kept as a version first.",
            career = career,
            when = copy_time(*at)
        ),
        Fix::Profile { at, .. } => trf!(
            "{career} has lost its car or team. The launcher makes a new profile, {profile}, with the same add-ons and your save as it was on {when}. In it, the career is as it was then. This profile and its careers stay as they are.",
            career = career,
            profile = profile,
            when = copy_time(*at)
        ),
    }
}

fn ask_team(
    question: String,
    show: impl Fn(&mut Window, &mut App) + 'static,
    anyway: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let (show, anyway) = (Rc::new(show), Rc::new(anyway));
    window.open_alert_dialog(cx, move |alert, _, _| {
        let (show, anyway) = (show.clone(), anyway.clone());
        alert
            .width(px(480.))
            .title(tr("This copy may come back without a team"))
            .description(question.clone())
            .footer(Answers::new(tr("Show versions")).or("restore-anyway", |b| {
                b.outline()
                    .label(tr("Restore anyway"))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        anyway(window, cx);
                    })
            }))
            .on_ok(move |_, window, cx| {
                show(window, cx);
                true
            })
    });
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
        let question = next_question();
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
        let root = self.store.root.clone();
        let (source, modes) = (source.to_owned(), modes.to_vec());
        cx.spawn_in(window, async move |this, cx| {
            let (source_read, modes_read, written_at) = (source.clone(), modes.clone(), copy.written_at);
            let (verdict, near, carry) = cx
                .background_executor()
                .spawn(async move {
                    let verdict = team_check::restore_check(&root, &source_read, generation, &modes_read);
                    let near = (verdict != Verdict::Kept)
                        .then(|| {
                            let (source, modes) = (&source_read, &modes_read);
                            team_check::safer_version(&root, source, generation, modes, written_at)
                        })
                        .flatten();
                    let carry = matches!(verdict, Verdict::Lost(_))
                        && team_carry::enabled()
                        && team_carry::can_carry(&root, &source_read, generation, &modes_read);
                    (verdict, near, carry)
                })
                .await;
            if !still_asked(question) {
                return;
            }
            this.update_in(cx, |s, window, cx| {
                if carry {
                    s.ask_restore_with_team(source, modes, generation, written_at, window, cx);
                } else {
                    s.ask_checked_restore(source, modes, generation, written_at, verdict, near, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn ask_checked_restore(
        &mut self,
        source: String,
        modes: Vec<String>,
        generation: u64,
        written_at: i64,
        verdict: Verdict,
        near: Option<(String, i64, bool)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.entity().downgrade();
        let modes_shown = modes.clone();
        let restore = {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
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
            }
        };
        if verdict == Verdict::Kept {
            ask(
                tr("Restore from the saved copy?"),
                restore_question(&modes_shown, written_at),
                tr("Restore"),
                restore,
                window,
                cx,
            );
            return;
        }
        crate::app::app_log::note(&format!(
            "saves: restore of generation {generation} asked with a team warning: {verdict:?}"
        ));
        let question = team_question(&verdict, near.as_ref().map(|n| (n.1, n.2)));
        let version = near.map(|n| n.0);
        ask_team(
            question,
            move |_, cx| {
                shell.update(cx, |s, cx| s.open_saves(version.clone(), cx)).ok();
            },
            restore,
            window,
            cx,
        );
    }

    fn ask_restore_with_team(
        &mut self,
        source: String,
        modes: Vec<String>,
        generation: u64,
        written_at: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.entity().downgrade();
        let question = format!(
            "{} {}",
            restore_question(&modes, written_at),
            tr("The car and team those careers are missing come back with them.")
        );
        ask(
            tr("Restore from the saved copy?"),
            question,
            tr("Restore"),
            move |window, cx| {
                let (source, modes) = (source.clone(), modes.clone());
                let said = tr("The careers come back with their car and team the next time you press Play.");
                let job = move |root: &Path| {
                    let now = swofty_core::saves::vault::now();
                    team_carry::restore_with_team(root, &source, generation, &modes, now)
                        .map(|()| said.to_owned())
                };
                shell.update(cx, |s, cx| s.bring_back(job, window, cx)).ok();
            },
            window,
            cx,
        );
    }

    pub(super) fn ask_bring_back(
        &mut self,
        source: &str,
        guid: u64,
        career: &str,
        fix: &Fix,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let profile = team_carry::profile_of(source)
            .map(|(from, _)| team_carry::recovered_name(&self.store.root, from))
            .unwrap_or_default();
        let question = bring_back_question(career, fix, &profile);
        let shell = cx.entity().downgrade();
        let (source, career, fix) = (source.to_owned(), career.to_owned(), fix.clone());
        ask(
            tr("Bring the career back?"),
            question,
            tr("Bring it back"),
            move |window, cx| {
                let (source, career, fix) = (source.clone(), career.clone(), fix.clone());
                let job = move |root: &Path| {
                    let now = swofty_core::saves::vault::now();
                    match &fix {
                        Fix::Repair { from, .. } => {
                            team_carry::repair(root, &source, guid, from, now).map(|()| {
                                trf!(
                                    "{career} gets its car and team back the next time you press Play.",
                                    career = career
                                )
                            })
                        }
                        Fix::Profile { version, .. } => {
                            team_carry::recover_into_profile(root, &source, version, now).map(|profile| {
                                trf!(
                                    "The profile {profile} is ready. Switch to it and press Play.",
                                    profile = profile
                                )
                            })
                        }
                    }
                };
                shell.update(cx, |s, cx| s.bring_back(job, window, cx)).ok();
            },
            window,
            cx,
        );
    }

    /// Runs `job`, which writes saves, off the UI thread, one at a time. The page shows that it runs. Each of
    /// its writes replaces a file whole, so closing the launcher meanwhile leaves no half-written save.
    fn bring_back(
        &mut self,
        job: impl FnOnce(&Path) -> swofty_core::Result<String> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.saves.working, true) {
            let busy = tr("The launcher is still working on your save. Try again in a moment.");
            window.notify(Notification::warning(busy), cx);
            return;
        }
        window.notify(Notification::info(working_line()), cx);
        cx.notify();
        let root = self.store.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx.background_executor().spawn(async move { job(&root) }).await;
            this.update_in(cx, |s, window, cx| {
                s.saves.working = false;
                s.tell_brought_back(done, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn tell_brought_back(
        &mut self,
        done: swofty_core::Result<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let note = match done {
            Ok(said) => Notification::success(said),
            Err(e) => {
                crate::app::app_log::action("bring a career back").failed(&e);
                Notification::warning(trf!("It was not brought back: {error}", error = e))
            }
        };
        window.notify(note, cx);
        super::SavesPage::refresh(self, cx);
        cx.notify();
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

    use super::{Fix, Verdict, ask, bring_back_question, copy_time, restore_question, team_question};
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

    #[test]
    fn a_stripped_career_is_named_with_the_version_to_restore_instead() {
        let lost = Verdict::Lost(vec!["Old".to_owned(), "Older".to_owned()]);
        let question = team_question(&lost, Some((1_793_404_800, true)));
        assert!(question.contains("Old, Older"), "{question}");
        assert!(question.contains(&copy_time(1_793_404_800)), "{question}");
        assert!(question.contains("safer"), "{question}");
        let unsure = team_question(&lost, Some((1_793_404_800, false)));
        assert!(
            unsure.contains("may not contain it") && !unsure.contains("safer"),
            "{unsure}"
        );
        let unchecked = team_question(&Verdict::Unchecked, None);
        assert!(unchecked.contains("could not check"), "{unchecked}");
    }

    #[test]
    fn bringing_a_career_back_says_what_happens_and_from_which_date() {
        let at = 1_793_404_800;
        let fix = Fix::Profile {
            version: "v".to_owned(),
            at,
        };
        let question = bring_back_question("Old", &fix, "default-recovered");
        for part in ["Old", "default-recovered", &copy_time(at)] {
            assert!(question.contains(part), "{question}");
        }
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
