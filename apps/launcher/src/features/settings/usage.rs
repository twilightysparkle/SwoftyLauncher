//! What the data folder holds, measured off the UI thread, and the clear
//! actions that act on it.

use std::convert::Infallible;
use std::path::Path;
use std::time::SystemTime;

use crate::shell::notices::{Notification, Notify};
use crate::ui::Answers;
use crate::ui::scale::px;
use gpui_kit::component::WindowExt;
use gpui_kit::*;
use swofty_core::data::space::{self as data_usage, KEEP_FOR, KEEP_SESSIONS, Pruned, Usage};
use swofty_core::store::replaced::{self, Copies};
use swofty_i18n::{tr, trf};

use super::Settings;
use crate::shell::Shell;
use crate::shell::host::{Host, Hosted, reports_nothing};
use crate::ui::format::size_coarse as size;

/// The link cache Play keeps in the game folder when the data folder is on
/// another drive.
#[derive(Default, Clone, Copy)]
pub struct GameCopy {
    pub bytes: u64,
    pub apart: bool,
}

/// The kept addon copies as the Settings page shows them. They are counted when Settings opens and again whenever the
/// launcher kept or deleted one since.
#[derive(Default)]
pub struct KeptCopies {
    copies: Copies,
    /// What [`replaced::changes`] said when they were last counted.
    at: Option<u64>,
    counting: bool,
    /// The page has shown them.
    shown: bool,
}

impl KeptCopies {
    pub fn copies(&self) -> &Copies {
        &self.copies
    }

    pub fn count_again(&mut self) {
        self.at = None;
    }

    /// Whether to count them now that [`replaced::changes`] says `changes`.
    fn begin(&mut self, changes: u64) -> bool {
        if self.counting || self.at == Some(changes) {
            return false;
        }
        self.at = Some(changes);
        self.counting = true;
        true
    }

    fn took(&mut self, copies: Copies) {
        self.copies = copies;
        self.counting = false;
    }
}

/// What the question before deleting `kept` says.
fn delete_kept_text(kept: &Copies) -> String {
    trf!(
        "Copies to delete: {count}. This can't be undone and frees {size}. The addons you have installed stay.",
        count = kept.count(),
        size = size(kept.bytes)
    )
}

/// Clears old session logs when the launcher starts, when the player turned
/// that on. Runs after an unfinished session was recovered; the newest sessions,
/// the last `KEEP_FOR` and anything written in the last hour always stay.
pub fn clear_logs_at_start(root: &std::path::Path) {
    let done = data_usage::prune_sessions(&root.join("sessions"), KEEP_SESSIONS, KEEP_FOR, SystemTime::now());
    if done.sessions > 0 {
        crate::app::app_log::note(&format!(
            "start: cleared {} old session logs ({})",
            done.sessions,
            size(done.bytes)
        ));
    }
}

/// Which drive is short of room and what that means, as Play and the Settings
/// page both say it, or `None` when both drives have enough.
pub fn low_space_warning(room: data_usage::Room) -> Option<String> {
    let need = size(data_usage::GAME_NEEDS);
    let game = room.game_low().map(|free| {
        if free < data_usage::GAME_NEEDS {
            trf!(
                "Only {free} free on {drive}. F1 25 won't start with less than {need} free there.",
                free = size(free),
                drive = data_usage::GAME_DRIVE,
                need = need
            )
        } else {
            trf!(
                "Only {free} free on {drive}, and F1 25 needs {need} to start.",
                free = size(free),
                drive = data_usage::GAME_DRIVE,
                need = need
            )
        }
    });
    let data = room.data_low().map(|free| {
        trf!(
            "Only {free} free on the drive with your addons and saves: installing or building addons may fail.",
            free = size(free)
        )
    });
    let lines: Vec<String> = game.into_iter().chain(data).collect();
    (!lines.is_empty()).then(|| lines.join(" "))
}

impl Shell {
    pub(crate) fn confirm_clear_build_cache(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let shell = shell.clone();
            alert.title(tr("Clear the build cache?"))
                .description(tr("Your installed addons, profiles, saves and backups stay. If mods are applied, every changed game file is put back to the original, including ones you changed yourself. The next Play will take longer while generated files are rebuilt."))
                .footer(Answers::new(tr("Clear cache")))
                .on_ok(move |_, window, cx| {
                    shell.update(cx, |s, cx| s.clear_build_cache(window, cx)).ok();
                    true
                })
        });
    }

    fn clear_build_cache(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.clearing
            || self.game_busy()
            || self.game.build.is_some()
            || self.launching.restoring
            || self.launching.play_pending.is_active()
            || self.addons.conflicts.checking
            || self.data_move_locked()
            || self.download_pending() > 0
            || self.standalone_tools_busy()
        {
            window.notify(Notification::error(tr("Close the game and wait for builds and other operations to finish before clearing the cache")), cx);
            return;
        }
        self.settings.clearing = true;
        let store = self.store.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::services::game::clear_build_cache(&store) })
                .await;
            this.update_in(cx, |s, window, cx| {
                s.settings.clearing = false;
                match result {
                    Ok((bytes, restored)) => {
                        let mut said = trf!("Cleared the build cache and freed {size}", size = size(bytes));
                        if let Some(restored) = restored {
                            said = format!("{said}. {restored}");
                        }
                        window.notify(Notification::success(said), cx);
                    }
                    Err(e) => {
                        crate::app::app_log::action("clear build cache").failed(&e);
                        window.notify(Notification::error(e), cx);
                    }
                }
                super::Settings::measure(s, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Shows the launcher in `code` from now on, and remembers it.
    pub(crate) fn set_language(&mut self, code: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.language = (code != swofty_i18n::ENGLISH).then(|| code.to_owned());
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        swofty_i18n::set_language(Some(code));
        window.refresh();
        cx.notify();
    }

    pub(crate) fn confirm_clear_logs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.game.processes.is_empty() {
            window.notify(
                Notification::error(tr("Close F1 25 first: it may still be writing its session log")),
                cx,
            );
            return;
        }
        let old = self.settings.prunable;
        if old.sessions == 0 {
            return;
        }
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let shell = shell.clone();
            alert
                .width(px(480.))
                .title(trf!("Delete {count} old sessions ({size})?", count = old.sessions, size = size(old.bytes)))
                .description(trf!(
                    "Their logs are deleted for good. The newest {sessions} sessions and everything from the last {days} days stay.",
                    sessions = KEEP_SESSIONS,
                    days = KEEP_FOR.as_secs() / 86_400
                ))
                .footer(Answers::danger(tr("Delete sessions")))
                .on_ok(move |_, window, cx| {
                    shell.update(cx, |s, cx| s.settings_clear_logs(window, cx)).ok();
                    true
                })
        });
    }

    pub(crate) fn settings_clear_cache(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.game.processes.is_empty() {
            window.notify(Notification::error(tr("Close F1 25 first")), cx);
            return;
        }
        let Some(game) = self.game.install.as_ref().map(|i| i.dir.clone()) else {
            return;
        };
        self.settings.clearing = true;
        cx.spawn_in(window, async move |this, cx| {
            let freed = cx
                .background_executor()
                .spawn(async move { swofty_core::cache::link::discard(&game) })
                .await;
            this.update_in(cx, |s, window, cx| {
                s.settings.clearing = false;
                crate::app::app_log::note(&format!(
                    "settings: cleared the game drive copy ({})",
                    size(freed)
                ));
                window.notify(
                    Notification::success(trf!(
                        "Cleared the game drive copy and freed {size}",
                        size = size(freed)
                    )),
                    cx,
                );
                super::Settings::measure(s, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Counts the kept addon copies off the UI thread, unless nothing changed since the last count.
    pub(crate) fn count_kept(&mut self, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        self.settings.kept.shown = true;
        if !self.settings.kept.begin(replaced::changes(&root)) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let copies = cx
                .background_executor()
                .spawn(async move { replaced::copies(&root) })
                .await;
            this.update(cx, |s, cx| {
                s.settings.kept.took(copies);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// [`Self::count_kept`] once the page has shown them.
    pub(crate) fn recount_kept(&mut self, cx: &mut Context<Self>) {
        if self.settings.kept.shown {
            self.count_kept(cx);
        }
    }

    /// Counts the kept addon copies and asks whether to delete those.
    pub(crate) fn confirm_delete_kept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.clearing = true;
        let root = self.store.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let counted = cx
                .background_executor()
                .spawn(async move { replaced::copies(&root) })
                .await;
            this.update_in(cx, |s, window, cx| {
                s.settings.clearing = false;
                s.settings.kept.count_again();
                cx.notify();
                if counted.count() > 0 {
                    s.ask_delete_kept(counted, window, cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn ask_delete_kept(&self, counted: Copies, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let shell = shell.clone();
            let kept = counted.clone();
            alert
                .width(px(480.))
                .title(tr("Delete the kept addon copies?"))
                .description(delete_kept_text(&counted))
                .footer(Answers::danger(tr("Delete copies")))
                .on_ok(move |_, window, cx| {
                    let kept = kept.clone();
                    shell
                        .update(cx, |s, cx| s.settings_delete_kept(kept, window, cx))
                        .ok();
                    true
                })
        });
    }

    fn settings_delete_kept(&mut self, counted: Copies, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.clearing = true;
        let root = self.store.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let deleted = cx
                .background_executor()
                .spawn(async move { replaced::delete_copies(&root, &counted) })
                .await;
            this.update_in(cx, |s, window, cx| {
                s.settings.clearing = false;
                match deleted {
                    Ok(deleted) => {
                        let freed = size(deleted.bytes);
                        crate::app::app_log::note(&format!(
                            "settings: deleted {} of {} kept addon copies ({freed})",
                            deleted.count,
                            deleted.count + deleted.left
                        ));
                        window.notify(
                            match deleted.left {
                                0 => Notification::success(trf!(
                                    "Deleted the kept addon copies and freed {size}",
                                    size = freed
                                )),
                                _ => Notification::error(tr(
                                    "Some of the kept addon copies couldn't be deleted. Close the programs that use them, then try again.",
                                )),
                            },
                            cx,
                        );
                    }
                    Err(e) => {
                        crate::app::app_log::action("delete kept addon copies").failed(&e);
                        window.notify(Notification::error(e.to_string()), cx);
                    }
                }
                super::Settings::measure(s, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn settings_clear_logs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.game.processes.is_empty() {
            window.notify(
                Notification::error(tr("Close F1 25 first: it may still be writing its session log")),
                cx,
            );
            return;
        }
        self.settings.clearing = true;
        let sessions = self.store.root.join("sessions");
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    data_usage::prune_sessions(&sessions, KEEP_SESSIONS, KEEP_FOR, SystemTime::now())
                })
                .await;
            this.update_in(cx, |s, window, cx| {
                s.settings.clearing = false;
                crate::app::app_log::note(&format!(
                    "settings: cleared {} old session logs ({})",
                    done.sessions,
                    size(done.bytes)
                ));
                window.notify(
                    Notification::success(trf!(
                        "Cleared {count} old session logs and freed {size}",
                        count = done.sessions,
                        size = size(done.bytes)
                    )),
                    cx,
                );
                super::Settings::measure(s, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

pub(crate) struct SettingsNeeds<'a> {
    pub(crate) root: &'a Path,
    pub(crate) game_dir: Option<&'a Path>,
}

impl Hosted for Settings {
    type Needs<'a> = SettingsNeeds<'a>;
    type Change = Infallible;
}

impl Host<Settings> for Shell {
    fn split(&mut self) -> (&mut Settings, SettingsNeeds<'_>) {
        (
            &mut self.settings,
            SettingsNeeds {
                root: &self.store.root,
                game_dir: self.game.install.as_ref().map(|i| i.dir.as_path()),
            },
        )
    }

    reports_nothing!();
}

impl Settings {
    /// Measures the data folder again, off the UI thread.
    pub(crate) fn measure<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (settings, needs) = host.split();
        if !settings.begin_measure() {
            return;
        }
        let root = needs.root.to_path_buf();
        let game = needs.game_dir.map(Path::to_path_buf);
        cx.spawn(async move |this, cx| {
            let (usage, prunable, cache) = cx
                .background_executor()
                .spawn(async move {
                    let usage = data_usage::measure(&root);
                    let old = data_usage::prunable(
                        &root.join("sessions"),
                        KEEP_SESSIONS,
                        KEEP_FOR,
                        SystemTime::now(),
                    );
                    let cache = game.map_or_else(GameCopy::default, |g| GameCopy {
                        bytes: swofty_core::cache::link::size(&g),
                        apart: swofty_core::cache::link::apart(
                            swofty_core::platform::disk::volume(&swofty_core::store::overlay_root(&root)),
                            swofty_core::platform::disk::volume(&g),
                        )
                        .unwrap_or(false),
                    });
                    (usage, old, cache)
                })
                .await;
            this.update(cx, |host, cx| {
                host.split().0.took_measure(usage, prunable, cache);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// False while a measure is already running.
    fn begin_measure(&mut self) -> bool {
        !std::mem::replace(&mut self.measuring, true)
    }

    fn took_measure(&mut self, usage: Usage, prunable: Pruned, cache: GameCopy) {
        self.usage = Some(usage);
        self.prunable = prunable;
        self.cache = cache;
        self.measuring = false;
    }
}

#[cfg(test)]
mod tests {
    use super::{GameCopy, KeptCopies, Settings, delete_kept_text, low_space_warning};
    use swofty_core::data::space::{self as data_usage, Pruned};
    use swofty_core::data::space::{GAME_DRIVE, Room};
    use swofty_core::store::replaced::{self, Copies};

    const GB: u64 = 1 << 30;

    #[test]
    fn play_warns_only_when_a_drive_is_short() {
        let room = |game, data| Room { game, data };
        assert_eq!(low_space_warning(room(Some(50 * GB), Some(50 * GB))), None);
        assert_eq!(low_space_warning(room(None, None)), None);
        let refused = low_space_warning(room(Some(GB), Some(GB))).unwrap();
        assert!(
            refused.starts_with(&format!(
                "Only 1.0 GB free on {GAME_DRIVE}. F1 25 won't start with less than 2.0 GB free there."
            )),
            "{refused}"
        );
        assert!(
            !refused.contains("addons and saves"),
            "one drive is named once: {refused}"
        );
        let tight = low_space_warning(room(Some(5 * GB / 2), Some(50 * GB))).unwrap();
        assert!(tight.contains("and F1 25 needs 2.0 GB to start"), "{tight}");
        let data = low_space_warning(room(Some(50 * GB), Some(GB))).unwrap();
        assert!(
            data.starts_with("Only 1.0 GB free on the drive with your addons and saves"),
            "{data}"
        );
    }

    #[test]
    fn a_second_measure_waits_for_the_first() {
        let mut settings = Settings::default();
        assert!(settings.begin_measure());
        assert!(!settings.begin_measure());
        let none = std::env::temp_dir().join(format!("swofty-settings-measure-{}", std::process::id()));
        settings.took_measure(data_usage::measure(&none), Pruned::default(), GameCopy::default());
        assert!(!settings.measuring);
        assert!(settings.usage.is_some());
        assert!(settings.begin_measure());
    }

    /// Notes copies of 4 bytes as kept in the data folder `root`.
    fn keep(root: &std::path::Path, copies: &[&str]) {
        let dir = replaced::dir(root, "f1_25");
        for copy in copies {
            std::fs::create_dir_all(dir.join(copy)).unwrap();
            std::fs::write(dir.join(copy).join("a.txt"), "mine").unwrap();
        }
        let kept: Vec<_> = copies
            .iter()
            .map(|copy| serde_json::json!({ "id": copy, "folder": copy, "at": 0 }))
            .collect();
        let index = serde_json::json!({ "kept": kept }).to_string();
        std::fs::write(dir.join("replaced.json"), index).unwrap();
    }

    #[test]
    fn the_delete_question_names_what_is_there_when_it_opens() {
        let root = std::env::temp_dir().join(format!("swofty-settings-question-{}", std::process::id()));
        keep(&root, &["a.one"]);
        let mut row = KeptCopies::default();
        assert!(row.begin(replaced::changes(&root)));
        row.took(replaced::copies(&root));
        keep(&root, &["a.one", "a.two", "a.three"]);
        let counted = replaced::copies(&root);
        assert_eq!((row.copies().count(), counted.count(), counted.bytes), (1, 3, 12));
        let text = delete_kept_text(&counted);
        assert!(text.starts_with("Copies to delete: 3. "), "{text}");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_kept_copies_are_counted_again_after_a_change_and_when_settings_opens() {
        let mut row = KeptCopies::default();
        assert!(row.begin(0), "the first time");
        assert!(!row.begin(0) && !row.begin(1), "one count at a time");
        row.took(Copies::default());
        assert!(row.begin(1), "a change while it counted");
        row.took(Copies::default());
        assert!(!row.begin(1), "nothing changed");
        row.count_again();
        assert!(row.begin(1), "Settings opened again");
        row.count_again();
        row.took(Copies::default());
        assert!(row.begin(1), "opened while it counted");
    }
}
