//! What Play asks about careers before it starts the game: whether to start without the files some need, which track
//! the rounds at a stock slot a track addon of the old kind had were, when more than one addon on now claims the slot,
//! and whether to play with saves whose season addon is off or not installed.

use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use swofty_core::games::{CareerMigration, CareerWarning, Launch};
use swofty_i18n::{tr, trf, trn};

use super::Shell;
use super::games::{Accepted, Opening};
use super::notices::{Notification, Notify};
use crate::features::career_notice::season_lines;
use crate::ui::scale::px;

const SEASONS_MAX: f32 = 260.;

impl Shell {
    /// Says how many careers the start would crash, and asks before starting `opening` anyway.
    pub(super) fn ask_stranded(
        &mut self,
        opening: Opening,
        key: String,
        saves: Vec<String>,
        seasons: Vec<CareerWarning>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let careers = saves.len();
        crate::app::app_log::note(&format!(
            "play: {}",
            swofty_core::games::needs_files_warning(careers)
        ));
        let lines = season_lines(&seasons);
        let switch = match lines.is_empty() {
            true => tr("To play them, switch to a profile with their track add-ons on."),
            false => tr(
                "To play them, switch to a profile with their track and season add-ons on. Without its season, a career also counts as a stock one.",
            ),
        };
        let text = format!("{} {switch}", needs_files_warning(careers));
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, opening, seasons) = (shell.clone(), opening.clone(), seasons.clone());
            let (saves, key) = (saves.clone(), key.clone());
            let footer = DialogFooter::new()
                .justify_end()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    Button::new("stranded-anyway")
                        .outline()
                        .label(tr("Start anyway"))
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let opening = opening.clone();
                            shell
                                .update(cx, |s, cx| {
                                    s.remember_stranded(key.clone(), saves.iter().cloned().collect());
                                    if !seasons.is_empty() {
                                        s.accept_seasons(key.clone(), &seasons, window, cx);
                                    }
                                    let both = Accepted {
                                        careers: true,
                                        seasons: true,
                                    };
                                    s.start_side_with(opening, false, both, window, cx)
                                })
                                .ok();
                        }),
                )
                .child(
                    Button::new("stranded-cancel")
                        .primary()
                        .label(tr("Cancel"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                );
            let alert = alert
                .width(px(560.))
                .title(tr("Some careers need add-on tracks"))
                .description(text.clone())
                .footer(footer);
            match lines.is_empty() {
                true => alert,
                false => alert.child(season_list(&lines)),
            }
        });
    }

    /// Moves the career save `save` into the launcher's backups, off the UI thread, and says what it did.
    pub(crate) fn move_career_aside(
        &mut self,
        save: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(launch) = self.games.side().and_then(|s| s.def.launch) else {
            return;
        };
        let root = self.store.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { launch.move_career_aside(&root, &save) })
                .await;
            this.update_in(cx, |this, window, cx| {
                match done {
                    Ok(a) => {
                        crate::app::app_log::note(&format!(
                            "play: moved {} aside to {}",
                            a.career,
                            a.backup.display()
                        ));
                        window.notify(
                            Notification::success(trf!(
                                "{career} is out of the game's saves now. Its copy is in the launcher's backups, and Put it back returns it.",
                                career = a.career
                            ))
                            .title(tr("Career moved aside")),
                            cx,
                        );
                    }
                    Err(e) => {
                        crate::app::app_log::action("move a career aside").failed(&e);
                        window.notify(
                            Notification::error(e.to_string()).title(tr("Couldn't move the career")),
                            cx,
                        );
                    }
                }
                if let Some(side) = this.games.side_mut() {
                    side.unloadable.found = None;
                }
                this.reload_side(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Asks which track a career's rounds in a free stock slot were, when more than one addon had the slot, before Play
    /// starts the side game for `opening`: one career at a time, then Play starts again and asks about the next. The
    /// answer moves the career's rounds and records to that track's id after a backup.
    pub(super) fn ask_migration(
        &mut self,
        opening: Opening,
        found: Vec<CareerMigration>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(launch) = self.games.side().and_then(|s| s.def.launch) else {
            return;
        };
        let Some(career) = found.into_iter().next() else {
            return;
        };
        crate::app::app_log::note(&format!("play: {}", career.asking_line()));
        let text = trf!(
            "{career} has rounds at {slot} from a track addon of the old kind. Which track were they? The save is backed up first.",
            career = career.career,
            slot = career.slot_name
        );
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let mut footer = DialogFooter::new().justify_end().flex_wrap().gap(px(8.));
            for (n, choice) in career.choices.iter().enumerate().filter(|(_, c)| c.on) {
                let (shell, opening, key, slot, to) = (
                    shell.clone(),
                    opening.clone(),
                    career.key.clone(),
                    career.slot,
                    choice.to,
                );
                footer = footer.child(
                    Button::new(SharedString::from(format!("migrate-{n}")))
                        .primary()
                        .label(choice.name.clone())
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let (opening, key) = (opening.clone(), key.clone());
                            shell
                                .update(cx, |s, cx| {
                                    s.migrate_careers(launch, opening, vec![(key, slot, to)], window, cx)
                                })
                                .ok();
                        }),
                );
            }
            let (anyway, opening) = (shell.clone(), opening.clone());
            footer = footer
                .child(
                    Button::new("migrate-play-anyway")
                        .outline()
                        .label(tr("Play anyway"))
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let opening = opening.clone();
                            anyway
                                .update(cx, |s, cx| {
                                    let tracks = Accepted {
                                        careers: true,
                                        ..Accepted::default()
                                    };
                                    s.start_side_with(opening, false, tracks, window, cx)
                                })
                                .ok();
                        }),
                )
                .child(
                    Button::new("migrate-cancel")
                        .ghost()
                        .label(tr("Cancel"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                );
            alert
                .width(px(560.))
                .title(tr("Which track were these rounds?"))
                .description(text.clone())
                .footer(footer)
        });
    }

    /// Says which saves need a season addon that is off or not installed before Play starts the side game for
    /// `opening`: the game loads such a career as a stock one.
    pub(super) fn ask_seasons(
        &mut self,
        opening: Opening,
        key: String,
        accepted: Accepted,
        found: Vec<CareerWarning>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lines = season_lines(&found);
        crate::app::app_log::note(&format!("play: asking about seasons: {}", lines.join(" ")));
        let text = match self.vanilla() {
            true => tr(
                "Loaded without its season, a career counts as a stock one. Switch to a profile with the season on first, or play anyway and leave that career alone.",
            ),
            false => tr(
                "Loaded without its season, a career counts as a stock one. Turn the season on first, or play anyway and leave that career alone.",
            ),
        };
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (anyway, opening, found) = (shell.clone(), opening.clone(), found.clone());
            let key = key.clone();
            let footer = DialogFooter::new()
                .justify_end()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    Button::new("seasons-play-anyway")
                        .outline()
                        .label(tr("Play anyway"))
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let opening = opening.clone();
                            anyway
                                .update(cx, |s, cx| {
                                    s.accept_seasons(key.clone(), &found, window, cx);
                                    let accepted = Accepted {
                                        seasons: true,
                                        ..accepted
                                    };
                                    s.start_side_with(opening, false, accepted, window, cx)
                                })
                                .ok();
                        }),
                )
                .child(
                    Button::new("seasons-cancel")
                        .ghost()
                        .label(tr("Cancel"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                );
            alert
                .width(px(560.))
                .title(tr("Seasons missing for your careers"))
                .description(text)
                .child(season_list(&lines))
                .footer(footer)
        });
    }

    /// Moves the careers `answers` name, off the UI thread, then starts the side game for `opening` again.
    fn migrate_careers(
        &mut self,
        launch: &'static dyn Launch,
        opening: Opening,
        answers: Vec<(String, i64, i64)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.store.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { launch.migrate_careers(&root, &answers) })
                .await;
            this.update_in(cx, |this, window, cx| match done {
                Ok(lines) => {
                    lines
                        .iter()
                        .for_each(|l| crate::app::app_log::note(&format!("play: {l}")));
                    this.start_side_with(opening, false, Accepted::default(), window, cx);
                }
                Err(e) => {
                    crate::app::app_log::action("move a career to its track's own id").failed(&e);
                    window.notify(
                        Notification::error(e.to_string()).title(tr("Couldn't move the career")),
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    /// After the side game's addon `id` is turned off: writes to the log each career that races a track only it has.
    pub(super) fn log_careers(
        &mut self,
        launch: &'static dyn Launch,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.store.root.clone();
        let id = id.to_owned();
        cx.spawn_in(window, async move |_, cx| {
            let risks = cx
                .background_executor()
                .spawn(async move { launch.careers_at_risk(&root) })
                .await;
            for r in risks
                .iter()
                .filter(|r| r.addon.as_ref().is_some_and(|a| a.0 == id))
            {
                crate::app::app_log::note(&format!("addon {id} turned off: {}", r.line()));
            }
        })
        .detach();
    }

    /// Moves the mod that turns the native core's crash protection off into the launcher's backups, off the UI thread.
    pub(crate) fn move_mod_aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((launch, dir)) = self
            .games
            .side()
            .and_then(|s| Some((s.def.launch?, s.copy()?.dir.clone())))
        else {
            return;
        };
        let root = self.store.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { launch.move_mod_aside(&root, &dir) })
                .await;
            this.update_in(cx, |this, window, cx| {
                match done {
                    Ok(text) => {
                        crate::app::app_log::note(&format!("play: {text}"));
                        window.notify(Notification::success(text).title(tr("Mod moved aside")), cx);
                    }
                    Err(e) => {
                        crate::app::app_log::action("move a mod aside").failed(&e);
                        window.notify(
                            Notification::error(e.to_string()).title(tr("Couldn't move the mod")),
                            cx,
                        );
                    }
                }
                this.manager.copy_check.look_again();
                this.reload_side(cx);
                this.rediscover_games(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Puts the mods moved aside back, off the UI thread.
    pub(crate) fn restore_mod_aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(launch) = self.games.side().and_then(|s| s.def.launch) else {
            return;
        };
        let root = self.store.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { launch.restore_mod_aside(&root) })
                .await;
            this.update_in(cx, |this, window, cx| {
                match done {
                    Ok(text) => {
                        crate::app::app_log::note(&format!("play: {text}"));
                        window.notify(Notification::success(text).title(tr("Mod put back")), cx);
                    }
                    Err(e) => {
                        crate::app::app_log::action("put a mod back").failed(&e);
                        window.notify(
                            Notification::error(e.to_string()).title(tr("Couldn't put the mod back")),
                            cx,
                        );
                    }
                }
                this.manager.copy_check.look_again();
                this.reload_side(cx);
                this.rediscover_games(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Puts a career moved aside back in the saves folder, off the UI thread.
    pub(crate) fn restore_career_aside(
        &mut self,
        aside: swofty_core::games::AsideCareer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(launch) = self.games.side().and_then(|s| s.def.launch) else {
            return;
        };
        let root = self.store.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { launch.restore_career_aside(&root, &aside) })
                .await;
            this.update_in(cx, |this, window, cx| {
                match done {
                    Ok(line) => {
                        crate::app::app_log::note(&format!("play: {line}"));
                        window.notify(Notification::success(line).title(tr("Career put back")), cx);
                    }
                    Err(e) => {
                        crate::app::app_log::action("put a career back").failed(&e);
                        window.notify(
                            Notification::error(e.to_string()).title(tr("Couldn't put the career back")),
                            cx,
                        );
                    }
                }
                this.reload_side(cx);
            })
            .ok();
        })
        .detach();
    }
}

/// The warning for `careers` career saves that need the launcher's files, in the player's language.
pub(super) fn needs_files_warning(careers: usize) -> String {
    trn(
        careers,
        "{count} career save uses add-on tracks and will crash the game without Swofty's files.",
        "{count} career saves use add-on tracks and will crash the game without Swofty's files.",
    )
}

/// The season sentences of a Play dialog, scrolling once there are many.
fn season_list(lines: &[String]) -> impl IntoElement {
    v_flex()
        .id("seasons-list")
        .max_h(px(SEASONS_MAX))
        .overflow_y_scroll()
        .gap(px(8.))
        .children(lines.iter().map(|line| div().child(line.clone())))
}

/// What to say when the saves couldn't all be read, so the count of careers needing files may be short: `unread`
/// saves, or the whole folder when there is no count.
pub(super) fn unread_warning(unread: Option<usize>) -> Option<String> {
    match unread {
        Some(0) => None,
        Some(saves) => Some(trn(
            saves,
            "{count} career save couldn't be read, so it may need Swofty's files too.",
            "{count} career saves couldn't be read, so they may need Swofty's files too.",
        )),
        None => Some(
            tr("The saves folder couldn't be read, so careers that need Swofty's files may be missed.")
                .to_owned(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::unread_warning;

    #[test]
    fn an_unread_save_is_never_passed_over_in_silence() {
        assert_eq!(unread_warning(Some(0)), None);
        assert!(unread_warning(Some(2)).is_some_and(|w| w.starts_with("2 career saves")));
        assert!(unread_warning(None).is_some_and(|w| w.starts_with("The saves folder")));
    }
}
