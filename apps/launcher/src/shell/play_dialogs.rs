use crate::services::game::{self};
use crate::shell::notices::{Notification, Notify};
use crate::ui::Answers;
use crate::ui::scale::px;
use crate::ui::theme::palette;
use gpui_kit::component::WindowExt;
use gpui_kit::*;
use swofty_core::platform::process::stop_game_in;
use swofty_core::stdlib::careers::MissingRound;

use super::Shell;
use super::career_risk::season_list;
use super::launch_alerts::offline_terms;
use super::play::Launching;
use swofty_i18n::tr;

impl Shell {
    /// First launch: the offline play terms, shown as a dialog on Play.
    /// Accepting records consent and launches; declining changes nothing.
    pub(crate) fn confirm_offline_play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        let store = self.store.clone();
        let p = palette(cx);
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, store) = (shell.clone(), store.clone());
            alert
                .width(px(560.))
                .title(tr("Modded play runs offline"))
                .child(offline_terms(p))
                .footer(Answers::new(tr("Accept and launch")))
                .on_ok(move |_, window, cx| {
                    if let Err(e) = swofty_core::offline::record_accept(&store.root) {
                        crate::app::app_log::action("accept offline play").failed(&e);
                        window.notify(Notification::error(e.to_string()), cx);
                        return false;
                    }
                    window.close_dialog(cx);
                    shell.update(cx, |s, cx| s.play(window, cx)).ok();
                    false
                })
        });
    }

    /// Says which rounds of the player's careers race a track the game won't have, before Play starts it: the core gives
    /// such a round another track, and the career keeps that one.
    pub(crate) fn ask_career_tracks(
        &mut self,
        missing: Vec<MissingRound>,
        steam_saves_once: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lines: Vec<String> = missing
            .iter()
            .map(crate::services::play_checks::career_track_line)
            .collect();
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, missing) = (shell.clone(), missing.clone());
            let footer = Answers::cancel()
                .keep(tr("Go back"))
                .or("career-tracks-play-anyway", |b| {
                    b.outline()
                        .label(tr("Play anyway"))
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            shell
                                .update(cx, |s, cx| {
                                    s.accept_career_tracks(&missing);
                                    s.launching.tracks_ack_once = true;
                                    s.launching.steam_saves_once = steam_saves_once;
                                    if !Launching::play_for(s, None, window, cx) {
                                        s.launching.tracks_ack_once = false;
                                        s.launching.steam_saves_once = false;
                                    }
                                })
                                .ok();
                        })
                });
            alert
                .width(px(560.))
                .title(tr("Your careers race tracks the game won't have"))
                .description(tr(
                    "If you play one of these rounds without its track, the game puts another track there, and the career \
                     keeps it for good. Go back to put the track right first, or play anyway. A later round is safe if you stop \
                     before the career reaches it, but not the weekend the career is at now.",
                ))
                .child(season_list(&lines))
                .footer(footer)
        });
    }

    /// Keeps the tracks of `missing` as answered, so Play asks about a career again only when another one is missing.
    fn accept_career_tracks(&mut self, missing: &[MissingRound]) {
        let mut config = self.store.config();
        for r in missing.iter().filter(|r| r.lasting()) {
            config
                .career_tracks_accepted
                .entry(r.key.clone())
                .or_default()
                .insert(r.answer());
        }
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
        }
    }

    pub(crate) fn rtss_warning(
        &mut self,
        addons: Vec<String>,
        tracks_ack: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.entity().downgrade();
        let text = crate::services::play_checks::rtss_text(&addons);
        window.open_alert_dialog(cx, move |alert, _, _| {
            let shell = shell.clone();
            alert
                .title(crate::services::play_checks::rtss_title())
                .description(text.clone())
                .footer(Answers::new(tr("Play anyway")))
                .on_ok(move |_, window, cx| {
                    window.close_dialog(cx);
                    shell
                        .update(cx, |s, cx| {
                            let room = s.rooms.game.take_held();
                            let is_room = room.is_some();
                            s.launching.rtss_ack_once = true;
                            s.launching.tracks_ack_once = tracks_ack;
                            if !Launching::play_for(s, room, window, cx) {
                                s.launching.rtss_ack_once = false;
                                s.launching.tracks_ack_once = false;
                                if is_room {
                                    s.rooms.launch_result(false);
                                }
                            }
                        })
                        .ok();
                    false
                })
        });
    }

    pub(crate) fn restore_game_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(install) = self.game.install.clone() else {
            return;
        };
        let store = self.store.clone();
        self.launching.notice = None;
        self.game.blocked = None;
        self.launching.game_edited = None;
        self.launching.restoring = true;
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { game::restore(&store, install.dir) })
                .await;
            this.update_in(cx, |s, window, cx| {
                s.launching.restoring = false;
                match result {
                    Ok(text) => {
                        window.notify(Notification::success(text).title(tr("Game folder restored")), cx)
                    }
                    Err(e) => {
                        crate::app::app_log::action("restore the game folder").failed(&e);
                        window.notify(Notification::error(e).title(tr("Restore failed")), cx)
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn cancel_build(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let data = self.store.root.clone();
        let room = self.rooms.launching();
        let this = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (data, this) = (data.clone(), this.clone());
            alert
                .title(match room {
                    true => tr("Stop F1 25 from starting for the room?"),
                    false => tr("Cancel the build?"),
                })
                .description(match room {
                    true => tr(
                        "F1 25 is being built for the room you are in. If you cancel, it doesn't start, \
                         and the room waits until you press Retry on its page.",
                    ),
                    false => tr(
                        "Swofty stops after the file it is on and puts the game files back. \
                         Your profile and addons stay as they are. A build can take several minutes, mostly \
                         a first one or one after an update, and the next Play reuses what it can of this one.",
                    ),
                })
                .footer(Answers::new(tr("Cancel build")).keep(tr("Keep building")))
                .on_ok(move |_, window, cx| {
                    match swofty_core::game_folder::busy::request_cancel(&data) {
                        Ok(()) => {
                            crate::app::app_log::note(match room {
                                true => "play: Cancel build confirmed on this PC while F1 25 was being built for a room",
                                false => "play: Cancel build confirmed on this PC",
                            });
                            this.update(cx, |s, cx| {
                                s.launching.cancelling = true;
                                cx.notify();
                            })
                            .ok();
                        }
                        Err(e) => {
                            crate::app::app_log::action("cancel the build").failed(&e);
                            window.notify(Notification::error(e.to_string()), cx)
                        }
                    }
                    true
                })
        });
    }

    pub(crate) fn confirm_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.game.install.as_ref().map(|i| i.dir.clone()) else {
            return;
        };
        let data = self.store.root.clone();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (dir, data) = (dir.clone(), data.clone());
            alert
                .title(tr("Stop F1 25?"))
                .description(tr("The game closes immediately. Unsaved progress is lost."))
                .footer(Answers::new(tr("Stop game")))
                .on_ok(move |_, window, cx| {
                    swofty_core::session::request_stop(&data);
                    if let Err(e) = stop_game_in(&dir) {
                        crate::app::app_log::action("stop f1 25").failed(&e);
                        window.notify(Notification::error(e.to_string()), cx);
                    }
                    true
                })
        });
    }
}
