//! Moving the data folder from Settings: pick a folder, confirm, then a
//! locked screen with progress while the folder is copied; the launcher
//! restarts and finishes the switch before it opens anything.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::shell::notices::{Notification, Notify};
use crate::ui::Answers;
use crate::ui::scale::{Hit, font_px, px};
use gpui_kit::component::button::Button;
use gpui_kit::component::{WindowExt, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::data::relocate::{self as data_move, Checked, Left, Location, Moved, Ops, Plan};
use swofty_core::game_folder::busy::Busy;
use swofty_core::launcher::Progress;
use swofty_i18n::{tr, trf};

use crate::shell::{PlayState, Shell};
use crate::ui::LockPanel;
use crate::ui::format::{short_path, size_coarse as size};
use crate::ui::theme::Palette;

const POLL: Duration = Duration::from_millis(120);

type Feed = Arc<Mutex<(f32, String)>>;

struct Sink(Feed);

impl Progress for Sink {
    fn report(&self, done: f32, text: &str) {
        if let Ok(mut feed) = self.0.lock() {
            *feed = (done, text.to_owned());
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Copying,
    Cancelling,
    Restarting,
}

pub(crate) struct Moving {
    plan: Plan,
    feed: Feed,
    cancel: Arc<AtomicBool>,
    stage: Stage,
}

pub(crate) fn install_folder() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bin = exe
        .parent()
        .filter(|b| b.file_name().is_some_and(|n| n == "bin"))?;
    bin.parent().map(Path::to_path_buf)
}

/// A Play still under way: its checks, the launch, or the rollback after the game exits.
fn launch_refusal(state: &PlayState) -> Option<&'static str> {
    match state {
        PlayState::Preparing | PlayState::Launching => Some(tr(
            "Wait for F1 25 to finish launching before moving your addons and saves",
        )),
        PlayState::Restoring => Some(tr(
            "Wait for the game files to be restored before moving your addons and saves",
        )),
        _ => None,
    }
}

impl Shell {
    pub(crate) fn move_refusal(&self) -> Option<String> {
        if self.settings.clearing {
            return Some(tr("Wait for cleanup to finish before moving your addons and saves").to_owned());
        }
        if self.overlays.moving.is_some() {
            return Some(tr("Your addons and saves are already moving").to_owned());
        }
        let skip_game = cfg!(debug_assertions) && std::env::var_os("SWOFTY_DEBUG_MOVE_TO").is_some();
        if !skip_game && (!self.game.processes.is_empty() || swofty_core::platform::process::game_running()) {
            return Some(tr("Close F1 25 before moving your addons and saves").to_owned());
        }
        if self.game.build.is_some() || Busy::live(&self.store.root).is_some() {
            return Some(tr("Wait for the build to finish before moving your addons and saves").to_owned());
        }
        if let Some(why) = launch_refusal(&self.play_state()) {
            return Some(why.to_owned());
        }
        if self.standalone_tools_busy() {
            return Some(
                tr("Close standalone Tools and wait for their installs to finish before moving your data")
                    .to_owned(),
            );
        }
        if self.download_pending() > 0 {
            return Some(
                tr("Wait for the downloads to finish before moving your addons and saves").to_owned(),
            );
        }
        None
    }

    pub(crate) fn data_move_locked(&self) -> bool {
        self.overlays.moving.is_some()
    }

    pub(crate) fn open_data_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(why) = self.move_refusal() {
            window.notify(Notification::error(why), cx);
            return;
        }
        #[cfg(debug_assertions)]
        if let Some(picked) = std::env::var_os("SWOFTY_DEBUG_MOVE_TO") {
            self.plan_data_move(PathBuf::from(picked), window, cx);
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("Move here").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(picked) = paths.into_iter().next() else {
                return;
            };
            this.update_in(cx, |s, window, cx| s.plan_data_move(picked, window, cx))
                .ok();
        })
        .detach();
    }

    fn plan_data_move(&mut self, picked: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let to = data_move::choose(&picked);
        let games: Vec<PathBuf> = self
            .game
            .copies
            .iter()
            .map(|c| c.dir.clone())
            .chain(self.game.install.as_ref().map(|i| i.dir.clone()))
            .collect();
        let location = Location::find(install_folder(), games);
        cx.spawn_in(window, async move |this, cx| {
            let planned = cx
                .background_executor()
                .spawn(async move { data_move::plan(&location, &to, &Ops::system()) })
                .await;
            this.update_in(cx, |s, window, cx| match planned {
                Ok(plan) => s.confirm_data_move(plan, window, cx),
                Err(e) => s.data_move_failed(&e.to_string(), window, cx),
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn data_move_failed(&mut self, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        crate::app::app_log::note(&format!("data move: {why}"));
        let why = why.to_owned();
        window.open_alert_dialog(cx, move |alert, _, _| {
            alert
                .width(px(500.))
                .title(tr("Your addons and saves were not moved"))
                .description(why.clone())
                .ok_text(tr("OK"))
        });
    }

    fn confirm_data_move(&mut self, plan: Plan, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        let p = crate::ui::theme::palette(cx);
        window.open_alert_dialog(cx, move |alert, _, _| {
            let shell = shell.clone();
            let plan = plan.clone();
            let row = |label: String, value: String| {
                h_flex()
                    .w_full()
                    .gap(px(12.))
                    .items_start()
                    .child(div().w(px(96.)).flex_shrink_0().text_color(p.text_muted).child(label))
                    .child(div().flex_1().min_w_0().text_color(p.text).child(value))
            };
            let free = plan
                .free
                .map_or_else(|| tr("Unknown").to_owned(), size);
            let note = if plan.same_volume {
                tr("It is on the same drive, so it moves in a moment. Swofty Launcher restarts when it is done.")
            } else {
                tr("Swofty Launcher locks while it copies and restarts when it is done. Your addons and saves stay where they are until the copy checks out.")
            };
            alert
                .width(px(560.))
                .title(tr("Move your addons and saves?"))
                .child(
                    v_flex()
                        .gap(px(8.))
                        .text_size(font_px(13.))
                        .child(row(tr("From").to_owned(), plan.from.display().to_string()))
                        .child(row(tr("To").to_owned(), plan.to.display().to_string()))
                        .child(row(tr("Size").to_owned(), size(plan.bytes)))
                        .child(row(tr("Free there").to_owned(), free))
                        .child(div().pt(px(6.)).text_color(p.text_muted).child(note)),
                )
                .footer(Answers::new(tr("Move")))
                .on_ok(move |_, window, cx| {
                    let plan = plan.clone();
                    shell.update(cx, |s, cx| s.start_data_move(plan, window, cx)).ok();
                    true
                })
        });
    }

    fn start_data_move(&mut self, plan: Plan, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(why) = self.move_refusal() {
            window.notify(Notification::error(why), cx);
            return;
        }
        let feed: Feed = Arc::default();
        let cancel = Arc::new(AtomicBool::new(false));
        crate::app::app_log::note(&format!(
            "data move: {} to {} ({})",
            plan.from.display(),
            plan.to.display(),
            size(plan.bytes)
        ));
        self.overlays.moving = Some(Moving {
            plan: plan.clone(),
            feed: feed.clone(),
            cancel: cancel.clone(),
            stage: Stage::Copying,
        });
        let store = self.store.clone();
        let work = cx.background_executor().spawn(async move {
            // Addon helpers work in the folder, and would write to it while it is copied.
            let stopped = store.helpers().pause();
            let moved = data_move::move_data(&plan, &Ops::system(), &Sink(feed), &cancel);
            if moved.is_ok() {
                // They stay stopped until the launcher ends, which is next.
                std::mem::forget(stopped);
            }
            moved
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            this.update_in(cx, |s, window, cx| s.data_move_done(result, window, cx))
                .ok();
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let live = this
                    .update(cx, |s, cx| {
                        cx.notify();
                        s.overlays
                            .moving
                            .as_ref()
                            .is_some_and(|m| m.stage != Stage::Restarting)
                    })
                    .unwrap_or(false);
                if !live {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn data_move_done(
        &mut self,
        result: Result<Moved, data_move::Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(moved) => {
                crate::app::app_log::note(&format!(
                    "data move: restarting to finish it ({:?})",
                    moved.method
                ));
                if let Some(m) = &mut self.overlays.moving {
                    m.stage = Stage::Restarting;
                }
                cx.notify();
                self.relaunch_for_move(window, cx);
            }
            Err(e) => {
                self.overlays.moving = None;
                cx.notify();
                self.data_move_failed(&e.to_string(), window, cx);
            }
        }
    }

    pub(crate) fn relaunch_for_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The next launcher renames the folder this one still uses, so it waits until this one has ended.
        crate::app::one_launcher::closing();
        let room = self.rooms.kept_across_restart();
        let started = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .args(swofty_core::platform::run_as_admin::args_opening(
                    [],
                    room.as_deref(),
                ))
                .spawn()
        });
        match started {
            Ok(_) => {
                crate::features::multiplayer::closing::stay();
                cx.quit()
            }
            Err(e) => {
                crate::app::one_launcher::take_back(cx);
                self.overlays.moving = None;
                cx.notify();
                self.data_move_failed(
                    &trf!(
                        "Your addons and saves are copied. Close Swofty Launcher and open it again to finish the move. ({error})",
                        error = e
                    ),
                    window,
                    cx,
                );
            }
        }
    }

    fn cancel_data_move(&mut self, cx: &mut Context<Self>) {
        if let Some(m) = self
            .overlays
            .moving
            .as_mut()
            .filter(|m| m.stage == Stage::Copying)
        {
            m.cancel.store(true, Ordering::Relaxed);
            m.stage = Stage::Cancelling;
            cx.notify();
        }
    }

    pub(crate) fn data_move_overlay(&self, p: Palette, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let m = self.overlays.moving.as_ref()?;
        let (done, file) = m.feed.lock().map(|f| f.clone()).unwrap_or_default();
        let overlay = LockPanel::new(tr("Moving your addons and saves")).detail(trf!(
            "{from} to {to}",
            from = m.plan.from.display(),
            to = m.plan.to.display()
        ));
        let overlay = match m.stage {
            Stage::Copying => overlay
                .progress(done)
                .status(if file.is_empty() {
                    tr("Counting files").to_owned()
                } else {
                    trf!("Copying {file}", file = file)
                })
                .action(
                    Button::new("data-move-cancel")
                        .outline()
                        .tap_sm()
                        .label(tr("Cancel"))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_data_move(cx))),
                ),
            Stage::Cancelling => overlay.progress(done).status(tr("Cancelling")),
            Stage::Restarting => overlay.progress(1.).status(tr("Restarting to finish the move")),
        };
        Some(overlay.render("data-move-lock", p))
    }

    pub(crate) fn say_old_copy_left(&mut self, left: OldCopy, window: &mut Window, cx: &mut Context<Self>) {
        let (text, kept) = match left {
            OldCopy::Kept { old, bytes } => (
                trf!(
                    "Kept your old data folder, as the launcher couldn't confirm that all of it is in your current one: {folder} ({size}). Check it before you delete it.",
                    folder = old.display(),
                    size = size(bytes)
                ),
                Some(old),
            ),
            OldCopy::Stuck { to, old } => (
                trf!(
                    "Your addons and saves moved to {to}, but the old copy in {old} could not be deleted. You can delete it yourself.",
                    to = to.display(),
                    old = old.display()
                ),
                None,
            ),
        };
        window.notify(Notification::warning(text).autohide(false), cx);
        if let Some(old) = kept {
            data_move::told_kept(&swofty_core::data::paths::platform_data_dir(), &old);
        }
    }

    pub(crate) fn show_data_move_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Some(result)) = data_move::startup().get() else {
            return;
        };
        match result {
            Ok(done) => {
                crate::app::app_log::note(&format!("data move: now in {}", done.to.display()));
                let text = match &done.leftover {
                    None if done.adopted => {
                        trf!(
                            "Your addons and saves are back. They are in {to}",
                            to = done.to.display()
                        )
                    }
                    Some(old) if done.differs => trf!(
                        "Your addons and saves are in {to}, but the old folder {old} holds files that are missing there or differ. Both folders were kept, so check {old} before you delete anything in it.",
                        to = done.to.display(),
                        old = old.display()
                    ),
                    Some(old) => trf!(
                        "Your addons and saves moved to {to}, but the old copy in {old} could not be deleted. You can delete it yourself.",
                        to = done.to.display(),
                        old = old.display()
                    ),
                    None => trf!("Your addons and saves moved to {to}", to = done.to.display()),
                };
                let note = if done.leftover.is_some() {
                    Notification::warning(text)
                } else {
                    Notification::success(text)
                };
                window.notify(note, cx);
            }
            Err(e) => {
                crate::app::app_log::note(&format!("data move: not finished: {e}"));
                match e {
                    data_move::Error::Unfinished { from, to, .. } => {
                        self.say_unfinished(e.to_string(), from.clone(), to.clone(), window, cx);
                    }
                    // Which of the two has them isn't known.
                    data_move::Error::BothThere { .. } => {
                        window.notify(Notification::error(e.to_string()), cx);
                    }
                    _ => window.notify(
                        Notification::error(trf!(
                            "Your addons and saves were not moved. They are where they were. {error}",
                            error = e
                        )),
                        cx,
                    ),
                }
            }
        }
    }

    fn say_unfinished(
        &mut self,
        why: String,
        from: PathBuf,
        to: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.entity().downgrade();
        let why = with_short_paths(why, &from, &to);
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, from, to) = (shell.clone(), from.clone(), to.clone());
            let footer = Answers::cancel()
                .keep(tr("Try again next start"))
                .or("data-move-give-up", |b| {
                    b.outline()
                        .label(tr("Stop trying"))
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let (from, to) = (from.clone(), to.clone());
                            shell
                                .update(cx, |s, cx| s.confirm_give_up(from, to, window, cx))
                                .ok();
                        })
                });
            alert
                .width(px(560.))
                .title(tr("Your addons and saves are not all copied yet"))
                .description(why.clone())
                .footer(footer)
        });
    }

    fn confirm_give_up(&mut self, from: PathBuf, to: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let from = short_path(&from.display().to_string(), DIALOG_PATH);
        let to = short_path(&to.display().to_string(), DIALOG_PATH);
        let text = trf!(
            "Swofty Launcher keeps what is in {to} and stops copying from {from}. Nothing is deleted in either folder. Addons and saves that are only in {from} will not be in the launcher.",
            from = from,
            to = to
        );
        let done = trf!(
            "Swofty Launcher now uses {to}. Nothing was deleted, and {from} is as it was.",
            from = from,
            to = to
        );
        window.open_alert_dialog(cx, move |alert, _, _| {
            alert
                .width(px(560.))
                .title(tr("Stop trying to copy them?"))
                .description(text.clone())
                .footer(Answers::danger(tr("Stop trying")))
                .on_ok({
                    let done = done.clone();
                    move |_, window, cx| {
                        match data_move::give_up(&swofty_core::data::paths::platform_data_dir()) {
                            Ok(()) => {
                                crate::app::app_log::note("data move: given up");
                                window.notify(Notification::success(done.clone()), cx);
                            }
                            Err(e) => window.notify(Notification::error(e.to_string()), cx),
                        }
                        true
                    }
                })
        });
    }
}

/// An old folder that stays after a start, as the notice gives it.
pub(crate) enum OldCopy {
    Kept { old: PathBuf, bytes: u64 },
    Stuck { to: PathBuf, old: PathBuf },
}

/// Compares the old folder a finished move left with the new one. Run it before anything at a start thins out saves in
/// the new one.
pub(crate) fn check_old_copy() -> Result<Option<Checked>, Left> {
    let checked = data_move::check_old(&swofty_core::data::paths::platform_data_dir());
    note_moves();
    checked
}

/// Deletes the old folder [`check_old_copy`] passed, and says what stays.
pub(crate) fn delete_old_copy(checked: Result<Option<Checked>, Left>) -> Option<OldCopy> {
    let left = match checked {
        Ok(checked) => checked?.delete(),
        Err(left) => Some(left),
    };
    note_moves();
    Some(match left? {
        Left::Kept(old) => OldCopy::Kept {
            bytes: swofty_core::data::space::dir_size(&old),
            old,
        },
        Left::Stuck(old) => {
            let default = swofty_core::data::paths::platform_data_dir();
            let to = data_move::link::target(&default).unwrap_or(default);
            OldCopy::Stuck { to, old }
        }
    })
}

fn note_moves() {
    for line in data_move::take_log() {
        crate::app::app_log::note(&line);
    }
}

/// What fits on one line of a dialog 560 wide.
const DIALOG_PATH: usize = 56;

/// `why` with the two folders it names, and what is below them, shortened.
fn with_short_paths(mut why: String, from: &Path, to: &Path) -> String {
    let mut folders = [from.display().to_string(), to.display().to_string()];
    // The longer one first, in case it holds the other.
    folders.sort_by_key(|f| std::cmp::Reverse(f.len()));
    for folder in folders {
        why = why.replace(&folder, &short_path(&folder, DIALOG_PATH));
    }
    why
}

#[cfg(test)]
mod tests {
    use super::launch_refusal;
    use crate::shell::PlayState;

    #[test]
    fn a_play_under_way_refuses_the_move() {
        for state in [PlayState::Preparing, PlayState::Launching, PlayState::Restoring] {
            assert!(launch_refusal(&state).is_some());
        }
        for state in [
            PlayState::Ready,
            PlayState::Detecting,
            PlayState::NotInstalled,
            PlayState::Checking,
        ] {
            assert!(launch_refusal(&state).is_none());
        }
    }
}
