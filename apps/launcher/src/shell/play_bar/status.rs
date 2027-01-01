//! The status line beside Play, and the save area under it.

use crate::dialogs::game_edited::Edited;
use crate::ui::scale::{font_px, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::{tr, trf};

use crate::services::game::{self, Owner};
use crate::ui::format::{ago, duration};

use super::graphics_memory::Notice;
use super::low_memory::MemoryLine;
use super::{launch_failed, link, status_row};
use crate::shell::{Page, PlayState, Shell};
use crate::ui::theme::Palette;
use swofty_core::install::Source;
use swofty_core::session::frozen::Frozen;

/// `room` is that the player is in a room that stays open when their game closes.
fn frozen_line(cause: Frozen, room: bool) -> &'static str {
    match (cause, room) {
        (Frozen::Unknown, false) => {
            tr("F1 25 seems to have frozen. If nothing happens for another minute, you can close it.")
        }
        (Frozen::Unknown, true) => tr(
            "F1 25 seems to have frozen. If nothing happens for another minute, you can close it. The room stays open.",
        ),
        (Frozen::NvidiaFilters, false) => tr(
            "F1 25 seems to have frozen inside NVIDIA's game filters (NvCamera64.dll). If nothing happens for another minute, you can close it. Before you play again, turn off Game Filters and Photo Mode: NVIDIA App > Settings > Features > Overlay.",
        ),
        (Frozen::NvidiaFilters, true) => tr(
            "F1 25 seems to have frozen inside NVIDIA's game filters (NvCamera64.dll). If nothing happens for another minute, you can close it. The room stays open. Before you play again, turn off Game Filters and Photo Mode: NVIDIA App > Settings > Features > Overlay.",
        ),
        (Frozen::GraphicsDriver, false) => tr(
            "The graphics driver seems to have failed: F1 25 has shown no new picture for a minute. You can close it. Update your graphics driver. If that doesn't help, turn frame generation off in F1 25's graphics settings.",
        ),
        (Frozen::GraphicsDriver, true) => tr(
            "The graphics driver seems to have failed: F1 25 has shown no new picture for a minute. You can close it. The room stays open. Update your graphics driver. If that doesn't help, turn frame generation off in F1 25's graphics settings.",
        ),
    }
}

fn memory_lines(line: &MemoryLine, p: Palette) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(2.))
        .child(div().min_w_0().child(line.headline.clone()))
        .child(
            div()
                .min_w_0()
                .text_size(font_px(12.))
                .text_color(p.text_muted)
                .child(line.help.clone()),
        )
}

impl Shell {
    fn graphics_memory_lines(&self, notice: &Notice, p: Palette, cx: &mut Context<Self>) -> Div {
        v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .child(div().min_w_0().child(notice.headline.clone()))
            .child(
                div()
                    .min_w_0()
                    .text_size(font_px(12.))
                    .text_color(p.text_muted)
                    .child(notice.help.clone()),
            )
            .child(
                h_flex()
                    .gap(px(12.))
                    .when(notice.library, |d| {
                        d.child(
                            link("graphics-library", tr("Open Library"), p)
                                .on_click(cx.listener(|this, _, _, cx| this.open_page(Page::Addons, cx))),
                        )
                    })
                    .child(
                        link("graphics-dismiss", tr("Dismiss"), p)
                            .on_click(cx.listener(|this, _, _, cx| this.dismiss_graphics_memory(cx))),
                    ),
            )
    }

    /// This player's frozen game or one that doesn't respond while it loads, else the frozen games of the others in
    /// their room.
    pub(super) fn frozen_words(&self, state: &PlayState) -> Option<String> {
        if let Some(cause) = self.game.frozen
            && matches!(state, PlayState::Running)
        {
            return Some(frozen_line(cause, self.rooms.stays_open()).to_owned());
        }
        if self.game.loading_silent && !self.room_page_says_loading() {
            return Some(game::still_loading().to_owned());
        }
        self.rooms.frozen_members()
    }

    /// The room page is open and its steps say that the game is still loading.
    fn room_page_says_loading(&self) -> bool {
        matches!(self.navigation.page, Page::Multiplayer | Page::Coop) && self.rooms.stays_open()
    }

    pub(super) fn status(&self, state: &PlayState, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let dot = |c: Hsla| div().size(px(7.)).rounded_full().bg(c).flex_shrink_0();
        let row = status_row();
        if let Some(text) = self.frozen_words(state) {
            let text = SharedString::from(text);
            let tip = text.clone();
            return row.child(dot(p.warning)).child(
                div()
                    .id("frozen")
                    .min_w_0()
                    .truncate()
                    .child(text)
                    .tooltip(move |window, cx| {
                        let tip = tip.clone();
                        Tooltip::element(move |_, _| div().max_w(px(480.)).child(tip.clone()))
                            .build(window, cx)
                    }),
            );
        }
        if self.launching.game_edited.is_some() {
            return row
                .text_color(p.warning)
                .child(Icon::new(IconName::TriangleAlert).size(px(16.)))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(match self.launching.game_edited {
                            Some(Edited::Unfinished { .. }) => tr("An earlier session was not put back"),
                            _ => tr("Your game files were edited"),
                        }),
                )
                .child(
                    link("game-edited-what", tr("What to do"), p)
                        .on_click(cx.listener(|this, _, window, cx| this.show_game_edited(window, cx))),
                )
                .when_some(self.launch_log(), |d, log| {
                    d.child(
                        link("launch-log", tr("View log"), p)
                            .on_click(move |_, _, cx| cx.open_with_system(&log)),
                    )
                });
        }
        if let Some(notice) = &self.launching.notice {
            return launch_failed(row, notice, p).when_some(self.launch_log(), |d, log| {
                d.child(
                    link("launch-log", tr("View log"), p).on_click(move |_, _, cx| cx.open_with_system(&log)),
                )
            });
        }
        // The launcher's update and the addon updates are separate lines; both show when both are pending.
        let launcher = self.update_status(self.status_gate(state), status_row(), p, cx);
        let addons = self.addon_update_status(state, status_row(), p, cx);
        match (launcher, addons) {
            (Some(launcher), Some(addons)) => {
                return v_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .gap(px(2.))
                    .child(launcher)
                    .child(addons);
            }
            (Some(row), None) | (None, Some(row)) => return row,
            (None, None) => {}
        }
        match state {
            PlayState::Running => row,
            PlayState::Elsewhere(owner) => {
                let text = match owner {
                    Owner::Other(i) => match i.source {
                        Source::Steam => tr("F1 25 from Steam is running"),
                        Source::EaApp => tr("F1 25 from the EA app is running"),
                        Source::Unknown => tr("F1 25 from another folder is running"),
                    },
                    _ => tr(
                        "F1 25 is running from a folder the launcher doesn't know · close it to play this copy",
                    ),
                };
                let row = row
                    .text_color(p.text_muted)
                    .child(dot(p.warning))
                    .child(div().min_w_0().truncate().child(text));
                match owner {
                    Owner::Other(i) => {
                        let dir = i.dir.clone();
                        row.child(link("switch-to-running", tr("Switch to it"), p).on_click(
                            cx.listener(move |this, _, window, cx| this.use_copy(dir.clone(), window, cx)),
                        ))
                    }
                    _ => row,
                }
            }
            PlayState::Restoring => row.child(dot(p.warning)).child(tr("Restoring the game files…")),
            PlayState::Building => {
                let Some(b) = &self.game.build else {
                    return row;
                };
                let text = if self.launching.cancelling {
                    tr("Cancelling the build…").to_owned()
                } else {
                    format!(
                        "{} · {} · {}",
                        b.profile,
                        crate::ui::format::capitalised(&b.progress()),
                        duration(b.seconds())
                    )
                };
                row.child(dot(p.warning))
                    .when_some(self.build_log(), |d, log| {
                        d.child(
                            link("launch-log", tr("Log"), p)
                                .on_click(move |_, _, cx| cx.open_with_system(&log)),
                        )
                    })
                    .child(div().min_w_0().truncate().child(text))
            }
            PlayState::Launching => row
                .child(dot(p.warning))
                .when_some(self.launch_log(), |d, log| {
                    d.child(
                        link("launch-log", tr("Log"), p).on_click(move |_, _, cx| cx.open_with_system(&log)),
                    )
                })
                .child(div().min_w_0().truncate().child(
                    match self.launching.launch.as_ref().and_then(|l| l.stage.as_deref()) {
                        Some(stage) => stage.to_owned(),
                        None if !self.prefs.use_profiles && self.launch_mode().is_vr() => {
                            tr("Starting in VR…").to_owned()
                        }
                        None if !self.prefs.use_profiles => tr("Starting…").to_owned(),
                        None if self.launch_mode().is_vr() => trf!(
                            "Starting with profile {name} in VR…",
                            name = self.library.profile.name
                        ),
                        None => trf!("Starting with profile {name}…", name = self.library.profile.name),
                    },
                )),
            PlayState::Crashed(session) => {
                let dir = session.dir.clone();
                let ending = self
                    .crashes
                    .latest
                    .as_ref()
                    .filter(|(d, _)| *d == session.dir)
                    .map(|(_, e)| e);
                let open =
                    link("crash-log", tr("Open logs"), p).on_click(move |_, _, cx| cx.open_with_system(&dir));
                let dismiss = link("dismiss", tr("Dismiss"), p).on_click(cx.listener(|this, _, _, cx| {
                    this.crashes.dismissed = this.game.session.as_ref().map(|s| s.dir.clone());
                    cx.notify();
                }));
                if let Some(Err(failure)) = ending {
                    return launch_failed(row, failure, p).child(open).child(dismiss);
                }
                let view = self.crashes.view.as_ref().filter(|v| v.dir == session.dir);
                let details = view.map(|_| {
                    link("crash-details", tr("What happened"), p).on_click(cx.listener(|this, _, _, cx| {
                        this.crashes.open = true;
                        cx.notify();
                    }))
                });
                let memory = self.low_memory_line().filter(|_| self.last_start_ran_out());
                let whole = memory.is_some();
                let summary = memory
                    .map(|m| format!("{} {}", m.headline, m.help))
                    .or_else(|| view.map(|v| v.headline()))
                    .or_else(|| ending.and_then(|e| e.as_ref().ok()).cloned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| tr("reading the log…").into());
                let when = session
                    .ended
                    .map(|e| ago(game::now_secs() - e))
                    .unwrap_or_default();
                let crashed = if session.not_responding() {
                    trf!("Closed while not responding {when}", when = when)
                } else {
                    trf!("Crashed {when}", when = when)
                };
                row.items_start()
                    .child(div().mt(px(6.)).child(dot(p.error)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                h_flex()
                                    .gap(px(12.))
                                    .child(
                                        div()
                                            .text_color(p.error)
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(crashed),
                                    )
                                    .children(details)
                                    .child(open)
                                    .child(dismiss),
                            )
                            .child(
                                div()
                                    .text_size(font_px(12.))
                                    .text_color(p.text_muted)
                                    .when(!whole, |d| d.truncate())
                                    .child(summary),
                            )
                            .children(
                                self.graphics_memory_notice()
                                    .map(|n| self.graphics_memory_lines(&n, p, cx)),
                            ),
                    )
            }
            PlayState::NotInstalled => row.text_color(p.text_muted).child(dot(p.text_placeholder)).child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(tr("Install it with Steam or the EA app, or locate its folder")),
            ),
            PlayState::Detecting => row.text_color(p.text_muted).child(tr("Detecting F1 25…")),
            PlayState::Checking => row.text_color(p.text_muted).child(tr("Checking conflicts…")),
            PlayState::Preparing => row.child(dot(p.warning)).child(tr("Checking addons…")),
            PlayState::Ready => {
                if let Some(n) = self.game.install.as_ref().and_then(|i| {
                    crate::shell::play_bar::unsupported_build::notice(&i.dir.join(swofty_core::GAME_EXE))
                }) {
                    return row
                        .items_start()
                        .child(div().mt(px(6.)).child(dot(p.warning)))
                        .child(
                            v_flex()
                                .min_w_0()
                                .gap(px(2.))
                                .child(div().min_w_0().truncate().child(n.headline))
                                .child(
                                    div()
                                        .text_size(font_px(12.))
                                        .text_color(p.text_muted)
                                        .truncate()
                                        .child(n.detail),
                                ),
                        );
                }
                let saves_need_you = self.saves_refused().is_some()
                    || self.saves.visible_banner().and_then(|b| b.lost()).is_some()
                    || self.saves_await_import();
                let memory = self.low_memory_line();
                if let Some(memory) = memory.as_ref().filter(|m| !m.quiet && !saves_need_you) {
                    return row
                        .items_start()
                        .child(div().mt(px(6.)).child(dot(p.warning)))
                        .child(memory_lines(memory, p));
                }
                if let Some(notice) = self.graphics_memory_notice().filter(|_| !saves_need_you) {
                    return row
                        .items_start()
                        .child(div().mt(px(6.)).child(dot(p.warning)))
                        .child(self.graphics_memory_lines(&notice, p, cx));
                }
                if self.rebuild_due() && !saves_need_you && memory.is_none() {
                    let changes = self.rebuild_changes();
                    let text = match self.prefs.use_profiles {
                        true => trf!(
                            "Ready · rebuilds {profile} for {changes} on launch",
                            profile = self.library.profile.name,
                            changes = changes
                        ),
                        false => trf!("Ready · rebuilds for {changes} on launch", changes = changes),
                    };
                    return row
                        .text_color(p.text_muted)
                        .child(dot(p.warning))
                        .child(div().min_w_0().truncate().child(text));
                }
                if let Some(refused) = self.saves_refused() {
                    let dir = refused.dir.clone();
                    return row
                        .child(dot(p.warning))
                        .child(div().min_w_0().truncate().child(tr(
                            "Launcher saves could not be used, so F1 25 closed before loading a save",
                        )))
                        .child(
                            link(
                                "steam-once",
                                super::save_area::play_once_label(
                                    self.game.install.as_ref().map(|i| i.source),
                                ),
                                p,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                crate::shell::Launching::play_with_steam_saves(this, window, cx)
                            })),
                        )
                        .child(
                            link("saves-log", tr("Open logs"), p)
                                .on_click(move |_, _, cx| cx.open_with_system(&dir)),
                        )
                        .child(link("saves-dismiss", tr("Dismiss"), p).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.crashes.dismissed = this.game.session.as_ref().map(|s| s.dir.clone());
                                cx.notify();
                            },
                        )));
                }
                if let Some(lost) = self.saves.visible_banner().and_then(|b| b.lost()) {
                    let names = lost.names().join("; ");
                    let (source, modes) = (lost.source().to_owned(), lost.modes().to_vec());
                    let (generation, at) = (lost.generation(), lost.kept_at());
                    return row
                        .child(dot(p.warning))
                        .child(div().min_w_0().truncate().child(trf!(
                            "Careers missing from the save the game read: {names}. Saved copy: {at}",
                            names = names,
                            at = crate::features::career_saves::copy_time(at)
                        )))
                        .child(link("career-restore", tr("Restore"), p).on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.ask_restore_modes(&source, &modes, generation, window, cx);
                            },
                        )))
                        .child(
                            link("career-open", tr("Open Career saves"), p)
                                .on_click(cx.listener(|this, _, _, cx| this.open_saves(None, cx))),
                        );
                }
                if self.saves_await_import() {
                    return row.text_color(p.text_muted).child(dot(p.warning)).child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(crate::features::career_saves::empty_save_short()),
                    );
                }
                if let Some(memory) = memory {
                    return row
                        .items_start()
                        .text_color(p.text_muted)
                        .child(div().mt(px(6.)).child(dot(p.text_placeholder)))
                        .child(memory_lines(&memory, p));
                }
                row
            }
        }
    }

    pub(super) fn save_area(&self, state: &PlayState, p: Palette) -> Option<AnyElement> {
        if !matches!(
            state,
            PlayState::Ready | PlayState::Crashed(_) | PlayState::Preparing
        ) {
            return None;
        }
        let install = self.game.install.as_ref()?;
        let blocked = swofty_core::build_support::blocked(&install.dir.join(swofty_core::GAME_EXE));
        let line = crate::shell::play_bar::save_area::line(
            &self.library.profile,
            install.source,
            blocked.as_deref(),
            self.launching.steam_saves_once,
        );
        let colour = if line.warn { p.warning } else { p.text_muted };
        Some(
            v_flex()
                .id("save-area")
                .flex_shrink_0()
                .max_w(px(330.))
                .min_w_0()
                .gap(px(1.))
                .text_size(font_px(12.))
                .text_color(colour)
                .child(div().min_w_0().child(line.headline))
                .when_some(line.reason, |d, reason| {
                    d.child(div().min_w_0().text_color(p.text_muted).child(reason))
                })
                .into_any_element(),
        )
    }

    pub(super) fn saves_await_import(&self) -> bool {
        self.saves
            .view
            .as_ref()
            .is_some_and(|v| v.awaiting_import_for(&self.library.profile.name))
    }

    fn build_log(&self) -> Option<std::path::PathBuf> {
        let active = self.launching.launch.as_ref().map(|run| run.log.as_path());
        build_log_path(&self.store.root, active)
    }

    pub(super) fn launch_log(&self) -> Option<std::path::PathBuf> {
        let log = self.store.root.join("state/launcher-run.log");
        log.is_file().then_some(log)
    }
}

fn build_log_path(root: &std::path::Path, active: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    if let Some(log) = active {
        return log.is_file().then(|| log.to_owned());
    }
    // Builds started outside the launcher do not have a Launch handle.
    ["state/wrapper-run.log", "state/launcher-run.log"]
        .map(|name| root.join(name))
        .into_iter()
        .filter(|path| path.is_file())
        .max_by_key(|path| path.metadata().and_then(|m| m.modified()).ok())
}

#[cfg(test)]
mod build_log_tests {
    use super::build_log_path;
    use std::fs::{self, File};
    use std::time::{Duration, SystemTime};

    #[test]
    fn prefer_the_active_run_then_the_newest_log() {
        let root = std::env::temp_dir().join(format!("swofty-build-logs-{}", std::process::id()));
        fs::create_dir_all(root.join("state")).unwrap();
        let wrapper = root.join("state/wrapper-run.log");
        let launcher = root.join("state/launcher-run.log");
        assert_eq!(build_log_path(&root, None), None);
        let old = SystemTime::now() - Duration::from_secs(60);
        File::create(&wrapper).unwrap().set_modified(old).unwrap();
        assert_eq!(build_log_path(&root, Some(&launcher)), None);
        File::create(&launcher).unwrap();
        assert_eq!(build_log_path(&root, None), Some(launcher.clone()));
        File::create(&wrapper)
            .unwrap()
            .set_modified(SystemTime::now() + Duration::from_secs(60))
            .unwrap();
        assert_eq!(build_log_path(&root, None), Some(wrapper));
        assert_eq!(build_log_path(&root, Some(&launcher)), Some(launcher));
        fs::remove_dir_all(root).unwrap();
    }
}
