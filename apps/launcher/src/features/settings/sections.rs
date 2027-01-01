use std::time::Duration;

use crate::ui::scale::{Hit, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::data::space::{self as data_usage, KEEP_FOR, KEEP_SESSIONS};
use swofty_core::install::Source;
use swofty_core::session::{Appearance, LaunchMode, UiMode};
use swofty_core::updates::release as update;
use swofty_core::updates::updater;
use swofty_i18n::{tr, trf};

use super::form::{Choice, Notice, SettingRow, ValuePill, segmented, select, usage_bar};
use super::group::Group;
use crate::shell::Shell;
use crate::ui::format::size_coarse as size;
use crate::ui::theme::Palette;

const DOCS: &str = "https://launcher.swofty.net";

fn link_button(id: &'static str, url: &'static str) -> Button {
    Button::new(id)
        .outline()
        .icon(IconName::ExternalLink)
        .label(tr("Open"))
        .on_click(move |_, _, cx| cx.open_url(url))
}

fn keep_days() -> u64 {
    KEEP_FOR.as_secs() / Duration::from_secs(86_400).as_secs()
}

impl Shell {
    pub(super) fn settings_game(&self, p: Palette, cx: &mut Context<Self>) -> Vec<Group> {
        let start_label = match self.game.install.as_ref().map(|i| i.source) {
            Some(Source::EaApp) => tr("Start the EA app automatically"),
            _ => tr("Start Steam automatically"),
        };
        let game = swofty_core::game::GameId::F1_25;
        let start = Switch::new("settings-start-store")
            .checked(self.prefs.launch.start_store_for(game))
            .on_click(
                cx.listener(move |this, on: &bool, window, cx| this.set_start_store(game, *on, window, cx)),
            );
        let shell = cx.entity().downgrade();
        let vr = self.launch_mode().is_vr();
        let mode = |label: &'static str, mode: LaunchMode| {
            let shell = shell.clone();
            Choice::new(label, vr == mode.is_vr(), move |window, cx| {
                shell.update(cx, |s, cx| s.set_launch_mode(mode, window, cx)).ok();
            })
        };
        let profile = &self.library.profile;
        let vanilla = profile.is_vanilla();
        let saves = Switch::new("settings-launcher-saves")
            .checked(profile.launcher_saves && !vanilla)
            .disabled(vanilla)
            .on_click(cx.listener(|this, on: &bool, window, cx| this.set_launcher_saves(*on, window, cx)));
        let console = Switch::new("settings-console")
            .checked(self.console.is_some())
            .disabled(self.console_opening)
            .on_click(cx.listener(|this, on: &bool, window, cx| this.set_console(*on, window, cx)));
        let home_video = Switch::new("settings-home-video")
            .checked(self.prefs.home_video)
            .on_click(cx.listener(|this, on: &bool, window, cx| this.set_home_video(*on, window, cx)));
        vec![
            Group::new(tr("Starting the game"))
                .row(
                    SettingRow::new(start_label)
                        .description(trf!("When you press Play for {game}", game = game.info().name))
                        .control(start),
                )
                .row(
                    SettingRow::new(tr("Launch mode"))
                        .description(trf!(
                            "How Play starts the game for the {profile} profile. The Play menu changes it too.",
                            profile = profile.name
                        ))
                        .control(segmented(
                            "settings-launch-mode",
                            vec![mode(tr("Play"), LaunchMode::Normal), mode(tr("Play in VR"), LaunchMode::Vr)],
                            p,
                        )),
                )
                .row(
                    SettingRow::new(tr("Console window"))
                        .description(tr("Shows the game's log in its own window while you play. Play with console in the Play menu turns it on too."))
                        .control(console),
                )
                .row(
                    SettingRow::new(tr("Keep mods applied between sessions"))
                        .description(tr("After a clean exit, keep the profile's files in the F1 25 folder. Play reuses them when the profile and game files still match. Use Restore before starting the game outside Swofty."))
                        .control(
                            Switch::new("settings-keep-mods-applied")
                                .checked(self.store.config().launch.keep_mods_applied)
                                .on_click(cx.listener(|this, on: &bool, window, cx| {
                                    this.set_keep_mods_applied(*on, window, cx)
                                })),
                        ),
                ),
            Group::new(tr("Saves")).row(
                SettingRow::new(tr("Use launcher saves"))
                    .description(if vanilla {
                        tr("The vanilla profile always plays on the game's own saves.").to_owned()
                    } else {
                        trf!(
                            "The {profile} profile plays on its own saves, kept by the launcher, instead of the game's. The Saves page and the Play menu change it too.",
                            profile = profile.name
                        )
                    })
                    .control(saves),
            ),
            Group::new(tr("In the game")).row(
                SettingRow::new(tr("Home screen video"))
                    .description(tr("Show the latest Swofty video in the bottom right of the F1 25 home screen. A change shows the next time you press Play."))
                    .control(home_video),
            ),
        ]
    }

    pub(super) fn settings_addons(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let use_profiles = Switch::new("settings-use-profiles")
            .checked(self.prefs.use_profiles)
            .on_click(cx.listener(|this, on: &bool, window, cx| this.set_use_profiles(*on, window, cx)));
        let update_off_addons = Switch::new("settings-update-off-addons")
            .checked(self.prefs.update_off_addons)
            .on_click(cx.listener(|this, on: &bool, window, cx| this.set_update_off_addons(*on, window, cx)));
        let rechecking_addons = matches!(self.settings.addon_recheck, super::AddonRecheck::Checking { .. });
        let recheck_addons = Button::new("settings-recheck-addon-updates")
            .outline()
            .icon(IconName::RefreshCw)
            .label(if rechecking_addons {
                tr("Rechecking…")
            } else {
                tr("Recheck updates")
            })
            .disabled(rechecking_addons || self.updating_addons() || self.data_move_locked())
            .on_click(cx.listener(|this, _, window, cx| this.recheck_addon_updates(window, cx)));
        vec![
            Group::new(tr("Profiles")).row(
                SettingRow::new(tr("Use profiles"))
                    .description(tr("Turned off, the launcher hides every profile and works on the one that is active now, or on your first modded profile if that is vanilla. Your other profiles are kept untouched and come back when you turn this on."))
                    .control(use_profiles),
            ),
            Group::new(tr("Updates"))
                .row(
                    SettingRow::new(tr("Update turned-off addons"))
                        .description(tr("Also update the addons that are off in your profile when Play updates addons. Turned off, only the addons that are on are updated."))
                        .control(update_off_addons),
                )
                .row(
                    SettingRow::new(tr("Addon updates"))
                        .description(super::addon_recheck_description(
                            &self.settings.addon_recheck,
                            self.browser.skipped.len(),
                        ))
                        .control(recheck_addons),
                ),
        ]
    }

    pub(super) fn settings_time_trial(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let time_trial = Switch::new("settings-time-trial-boards")
            .checked(self.prefs.time_trial_boards)
            .on_click(cx.listener(|this, on: &bool, window, cx| this.set_time_trial_boards(*on, window, cx)));
        let time_trial_ingame = Switch::new("settings-time-trial-ingame")
            .checked(self.prefs.time_trial_ingame)
            .on_click(cx.listener(|this, on: &bool, window, cx| this.set_time_trial_ingame(*on, window, cx)));
        vec![
            Group::new(tr("Leaderboards"))
                .row(
                    SettingRow::new(tr("Time Trial boards"))
                        .description(tr("Upload your Time Trial laps to the Swofty leaderboards. Ranked laps load a closed-source integrity module from Swofty's server."))
                        .control(time_trial),
                )
                .row(
                    SettingRow::new(tr("In-game leaderboards"))
                        .description(tr("Show the Swofty boards and rival ghosts inside Time Trial for addon seasons. Experimental."))
                        .control(time_trial_ingame),
                ),
        ]
    }

    pub(super) fn settings_appearance(&self, p: Palette, cx: &mut Context<Self>) -> Vec<Group> {
        let shell = cx.entity().downgrade();
        let current = swofty_i18n::language();
        let languages = swofty_i18n::languages()
            .into_iter()
            .map(|l| {
                let shell = shell.clone();
                Choice::new(l.name, l.code == current, move |window, cx| {
                    shell.update(cx, |s, cx| s.set_language(l.code, window, cx)).ok();
                })
            })
            .collect();
        let appearance = self.store.config().appearance;
        let theme_choice = |label, value| {
            let shell = shell.clone();
            Choice::new(label, appearance == value, move |window, cx| {
                shell.update(cx, |s, cx| s.set_appearance(value, window, cx)).ok();
            })
        };
        let tv = self.scaling.mode.is_some_and(UiMode::is_tv);
        let choice = |label: &'static str, mode: UiMode| {
            let shell = shell.clone();
            Choice::new(label, tv == mode.is_tv(), move |window, cx| {
                shell.update(cx, |s, cx| s.set_ui_mode(mode, window, cx)).ok();
            })
        };
        let shown = self.scaling.drag.or(self.scaling.percent);
        let readout = shown.map_or_else(|| tr("Auto").to_owned(), |p| format!("{p}%"));
        let reset = Button::new("settings-ui-scale-reset")
            .outline()
            .label(tr("Reset to automatic"))
            .disabled(self.scaling.percent.is_none() && self.scaling.drag.is_none())
            .on_click(cx.listener(|this, _, window, cx| {
                this.scaling.drag = None;
                this.set_ui_scale(None, window, cx)
            }));
        let scale = h_flex()
            .gap(px(12.))
            .items_center()
            .child(div().w(px(220.)).child(Slider::new(&self.scaling.slider)))
            .child(
                div()
                    .w(px(56.))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .text_color(p.text)
                    .child(readout),
            )
            .child(reset);
        vec![
            Group::new(tr("Interface"))
                .row(
                    SettingRow::new(tr("Language"))
                        .description(tr("The launcher's own text. Text that isn't translated yet stays in English, and addons and F1 25 keep their own"))
                        .control(select("settings-language", languages)),
                )
                .row(
                    SettingRow::new(tr("Interface scale"))
                        .description(tr("Makes the whole launcher larger or smaller, on top of the display mode. Auto keeps the size the display mode gives"))
                        .below(scale),
                )
                .row(
                    SettingRow::new(tr("Display mode"))
                        .description(tr("PC is the normal layout. TV mode scales the whole launcher up and widens the scrollbars, for handhelds and couch play"))
                        .control(segmented(
                            "settings-ui-mode",
                            vec![choice(tr("PC mode"), UiMode::Pc), choice(tr("TV mode"), UiMode::Tv)],
                            p,
                        )),
                )
                .row(
                    SettingRow::new(tr("Theme")).control(segmented(
                        "settings-theme",
                        vec![
                            theme_choice(tr("Dark"), Appearance::Dark),
                            theme_choice(tr("Light"), Appearance::Light),
                            theme_choice(tr("System"), Appearance::System),
                        ],
                        p,
                    )),
                )
                .row(
                    SettingRow::new(tr("Reduce motion"))
                        .description(tr("Reduce launcher animations. When off, the launcher follows your system setting."))
                        .control(
                            Switch::new("settings-reduce-motion")
                                .checked(self.store.config().reduce_motion)
                                .on_click(cx.listener(|this, on: &bool, window, cx| {
                                    this.set_reduced_motion(*on, window, cx)
                                })),
                        ),
                ),
        ]
    }

    pub(super) fn settings_storage(&self, p: Palette, cx: &mut Context<Self>) -> Vec<Group> {
        let mut groups = vec![
            self.storage_location(cx),
            self.storage_usage(p, cx),
            self.storage_logs(cx),
        ];
        groups.extend(self.storage_cleanup(cx));
        groups
    }

    fn storage_location(&self, cx: &mut Context<Self>) -> Group {
        let root = self.store.root.clone();
        let open = Button::new("settings-open-data")
            .outline()
            .icon(IconName::FolderOpen)
            .label(tr("Open"))
            .on_click(move |_, _, cx| cx.open_with_system(&crate::services::reveal::real_path(&root)));
        let moving = Button::new("settings-move-data")
            .outline()
            .icon(IconName::FolderInput)
            .label(tr("Move…"))
            .on_click(cx.listener(|this, _, window, cx| this.open_data_move(window, cx)));
        let find = Button::new("settings-find-data")
            .outline()
            .icon(IconName::Search)
            .label(tr("Find"))
            .on_click(cx.listener(|this, _, window, cx| this.scan_for_data(true, window, cx)));
        let group = Group::new(tr("Location")).row(
            SettingRow::new(tr("Your addons and saves"))
                .description(
                    swofty_core::data::relocate::link::real_folder(&self.store.root)
                        .display()
                        .to_string(),
                )
                .below(h_flex().gap(px(8.)).child(open).child(moving)),
        );
        let group = match self.settings.usage.as_ref().is_some_and(|u| u.hard_disk) {
            true => {
                let text = tr(
                    "Your addons and saves are on a hard drive, so builds take much longer than they would on an SSD.",
                )
                .to_string();
                group.item(text.clone(), Notice::warning(text))
            }
            false => group,
        };
        group.row(
            SettingRow::new(tr("Find my addons"))
                .description(tr(
                    "Look in other folders and drives for addons and saves you used before",
                ))
                .control(find),
        )
    }

    fn storage_usage(&self, p: Palette, cx: &mut Context<Self>) -> Group {
        let refresh = Button::new("settings-refresh")
            .tap_sm()
            .outline()
            .icon(IconName::RefreshCw)
            .label(tr("Refresh"))
            .disabled(self.settings.measuring)
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings.kept.count_again();
                super::Settings::measure(this, cx);
            }));
        let group = Group::new(tr("Usage")).action(refresh);
        let Some(u) = &self.settings.usage else {
            return group.row(SettingRow::new(tr("Size")).description(tr("Measuring…")));
        };
        let mut free = trf!(
            "{size} free on this drive",
            size = u.free.map_or("?".to_owned(), size)
        );
        if let Some(pf) = u.profile_free.filter(|pf| Some(*pf) != u.free) {
            free += &trf!(
                ", {size} on {drive}",
                size = size(pf),
                drive = data_usage::GAME_DRIVE
            );
        }
        let short = super::low_space_warning(data_usage::Room {
            game: u.profile_free,
            data: u.free,
        });
        let mut parts: Vec<(String, u64)> = u.parts.iter().map(|x| (x.name.to_owned(), x.bytes)).collect();
        parts.push((tr("Other").to_owned(), u.other));
        parts.sort_by_key(|x| std::cmp::Reverse(x.1));
        let max = parts.first().map_or(1, |x| x.1.max(1));
        let names = parts
            .iter()
            .filter(|x| x.1 > 0)
            .map(|x| x.0.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let bars = v_flex().w_full().gap(px(10.)).children(
            parts
                .into_iter()
                .filter(|x| x.1 > 0)
                .map(|(name, bytes)| usage_bar(name, size(bytes), bytes as f32 / max as f32, p)),
        );
        let group = group.row(
            SettingRow::new(tr("Size"))
                .description(free)
                .control(ValuePill::new(size(u.total))),
        );
        let group = match short {
            Some(short) => {
                let text = trf!(
                    "{short} Clear old logs, remove addons you don't use, or move your addons and saves.",
                    short = short
                );
                group.item(text.clone(), Notice::warning(text))
            }
            None => group,
        };
        group
            .item(
                format!("{} {names}", tr("Breakdown")),
                SettingRow::new(tr("Breakdown")).below(bars),
            )
            .tall()
    }

    fn storage_logs(&self, cx: &mut Context<Self>) -> Group {
        let auto_clear = Switch::new("settings-auto-clear-logs")
            .checked(self.prefs.clear_old_session_logs)
            .on_click(
                cx.listener(|this, on: &bool, window, cx| this.set_clear_old_session_logs(*on, window, cx)),
            );
        let group = Group::new(tr("Logs")).row(
            SettingRow::new(tr("Clear old logs"))
                .description(trf!(
                    "Off by default. When on, the launcher clears old logs as it starts, as Clear old does: keeps the newest {sessions} sessions and the last {days} days",
                    sessions = KEEP_SESSIONS,
                    days = keep_days()
                ))
                .control(auto_clear),
        );
        let Some(u) = &self.settings.usage else {
            return group;
        };
        let old = self.settings.prunable;
        let clear = Button::new("settings-clear-logs")
            .outline()
            .icon(IconName::Eraser)
            .label(if old.sessions == 0 {
                tr("Nothing to clear").to_owned()
            } else {
                trf!(
                    "Clear {count} old ({size})",
                    count = old.sessions,
                    size = size(old.bytes)
                )
            })
            .disabled(old.sessions == 0 || self.settings.clearing)
            .on_click(cx.listener(|this, _, window, cx| this.confirm_clear_logs(window, cx)));
        group.row(
            SettingRow::new(tr("Session logs"))
                .description(trf!(
                    "{count} game sessions kept. Clearing keeps the newest {sessions} and everything from the last {days} days.",
                    count = u.sessions,
                    sessions = KEEP_SESSIONS,
                    days = keep_days()
                ))
                .control(clear),
        )
    }

    fn storage_cleanup(&self, cx: &mut Context<Self>) -> Option<Group> {
        let cache = self.settings.cache;
        let bytes = self
            .settings
            .usage
            .as_ref()
            .and_then(|u| u.parts.iter().find(|p| p.name == "Cache"))
            .map_or(0, |p| p.bytes);
        let generated = SettingRow::new(tr("Build cache"))
            .description(trf!("Generated mod files ({size}). Your addons, saves and backups stay. The next Play rebuilds these files. Mods still applied to the game folder are removed first.", size = size(bytes)))
            .control(Button::new("settings-clear-build-cache").outline().icon(IconName::Eraser)
                .label(tr("Clear cache"))
                .disabled(bytes == 0 || self.settings.clearing || self.game_busy() || self.game.build.is_some() || self.launching.restoring || self.addons.conflicts.checking || self.data_move_locked())
                .on_click(cx.listener(|this, _, window, cx| this.confirm_clear_build_cache(window, cx))));
        let kept = self.settings.kept.copies();
        let copies = (kept.count() > 0).then(|| {
            let folder = swofty_core::store::replaced::root(&self.store.root);
            let open = Button::new("settings-open-kept")
                .outline()
                .icon(IconName::FolderOpen)
                .label(tr("Open folder"))
                .on_click(move |_, _, cx| cx.open_with_system(&crate::services::reveal::real_path(&folder)));
            let delete = Button::new("settings-delete-kept")
                .outline()
                .icon(IconName::Eraser)
                .label(tr("Delete copies"))
                .disabled(self.settings.clearing)
                .on_click(cx.listener(|this, _, window, cx| this.confirm_delete_kept(window, cx)));
            SettingRow::new(tr("Kept addon copies"))
                .description(trf!(
                    "Copies of addons you replaced or uninstalled: {count}. The launcher deletes each one after {days} days.",
                    count = kept.count(),
                    days = swofty_core::store::replaced::KEEP_DAYS
                ))
                .control(ValuePill::new(size(kept.bytes)))
                .below(h_flex().gap(px(8.)).child(open).child(delete))
        });
        let clear = Button::new("settings-clear-cache")
            .outline()
            .icon(IconName::Eraser)
            .label(tr("Clear"))
            .disabled(cache.bytes == 0 || self.settings.clearing)
            .on_click(cx.listener(|this, _, window, cx| this.settings_clear_cache(window, cx)));
        Some(
            Group::new(tr("Cleanup")).row(generated).maybe(copies).maybe((cache.apart || cache.bytes > 0).then(||
                SettingRow::new(tr("Game drive copy"))
                    .description(trf!(
                        "Play keeps a copy of your {what} on F1 25's drive and links the game's files to it, which keeps Play fast ({size}). Press Play to rebuild it after clearing.",
                        what = if cache.apart { tr("mods") } else { tr("addon files") },
                        size = size(cache.bytes)
                    ))
                    .control(clear),
            )),
        )
    }

    pub(super) fn settings_advanced(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let developer = Switch::new("settings-developer")
            .checked(self.prefs.developer_mode)
            .on_click(cx.listener(|this, on: &bool, window, cx| this.set_developer(*on, window, cx)));
        let tours = self.prefs.developer_mode.then(|| {
            SettingRow::new(tr("Tours"))
                .description(tr(
                    "Shows the launcher's tours again, such as the one for the game picker",
                ))
                .control(
                    Button::new("settings-tours-again")
                        .outline()
                        .label(tr("Show the tours again"))
                        .on_click(cx.listener(|this, _, window, cx| this.show_tours_again(window, cx))),
                )
        });
        vec![
            Group::new(tr("Developer"))
                .row(
                    SettingRow::new(tr("Developer mode"))
                        .description(tr("Enables swofty dev commands and the option to replay tours"))
                        .control(developer),
                )
                .maybe(tours),
        ]
    }

    /// F1 25's Multiplayer settings, shown only to a player who sees multiplayer.
    pub(super) fn settings_multiplayer(&self, cx: &mut Context<Self>) -> Vec<Group> {
        self.prefs
            .room_crash_logs_shown(self.nav_mp())
            .map(|on| {
                let room_crash_logs = Switch::new("settings-room-crash-logs").checked(on).on_click(
                    cx.listener(|this, on: &bool, window, cx| this.set_send_room_crash_logs(*on, window, cx)),
                );
                Group::new(tr("Crash reports")).row(
                    SettingRow::new(tr("Send logs when F1 25 crashes in a room"))
                        .description(tr("On by default. When F1 25 crashes while you're in a room, the launcher sends your logs to the developers straight away, as Send Logs to Developers does, and the crash screen says they were sent. When off, the crash screen offers Send Logs to Developers instead"))
                        .control(room_crash_logs),
                )
            })
            .into_iter()
            .collect()
    }

    pub(super) fn settings_about(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let u = &self.updates;
        let current = update::current_build();
        let available = u.available_launcher(&current);
        let plan = u.plan();
        let gate = self.install_gate(&self.play_state());
        let status = match &u.phase {
            updater::Phase::Installing => tr("Updating…").to_owned(),
            updater::Phase::Restarting => tr("Restarting…").to_owned(),
            _ if u.checking => tr("Checking for updates…").to_owned(),
            updater::Phase::Failed(error) => error.clone(),
            _ => {
                if let Some((version, _, reason)) = u.blocked_notice() {
                    trf!(
                        "Update available: Swofty Launcher {version}. {reason}.",
                        version = version,
                        reason = reason
                    )
                } else if let Some(error) = &u.launcher.error {
                    trf!("Could not check for launcher updates: {error}", error = error)
                } else if let Some(version) = &available
                    && plan.launcher.is_none()
                {
                    trf!(
                        "Swofty Launcher {version} is available. The installer is not ready yet.",
                        version = version
                    )
                } else if !plan.is_empty() {
                    trf!(
                        "Update available: {versions}",
                        versions = updater::describe(&plan.versions())
                    )
                } else if u.launcher.probe_at == 0 {
                    tr("Check for the latest launcher version.").to_owned()
                } else {
                    tr("Up to date").to_owned()
                }
            }
        };
        let locked = self.data_move_locked();
        let mut updates = SettingRow::new(tr("Updates")).description(status).control(
            Button::new("settings-check-launcher-update")
                .outline()
                .icon(IconName::RefreshCw)
                .label(tr("Check for updates"))
                .disabled(
                    u.checking
                        || locked
                        || matches!(gate, updater::Gate::Installing | updater::Gate::Restarting),
                )
                .on_click(
                    cx.listener(|this, _, _, cx| crate::features::update::Updates::tick(this, true, cx)),
                ),
        );
        if plan.launcher.is_some() {
            updates = updates.control(
                Button::new("settings-install-launcher-update")
                    .primary()
                    .label(if gate == updater::Gate::Retry {
                        tr("Retry update")
                    } else {
                        tr("Update")
                    })
                    .disabled(
                        u.checking || locked || !matches!(gate, updater::Gate::Update | updater::Gate::Retry),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.start_updates(window, cx))),
            );
        } else if available.is_some()
            && let Some(tag) = &u.launcher.tag
        {
            let url = update::notes_url(tag);
            updates = updates.control(
                Button::new("settings-launcher-release")
                    .outline()
                    .icon(IconName::ExternalLink)
                    .label(tr("Release page"))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        let before_play = SettingRow::new(tr("Update before playing"))
            .description(tr("When the launcher or Simplified for Swofty has an update, Update takes the place of Play. Turned off, Play stays and Update shows beside it."))
            .control(
                Switch::new("settings-update-before-play")
                    .checked(self.prefs.update_before_play)
                    .on_click(cx.listener(|this, on: &bool, window, cx| {
                        this.set_update_before_play(*on, window, cx)
                    })),
            );
        let config = self.store.config();
        let design = (update::Channel::current() == update::Channel::Design).then(|| {
            let row = SettingRow::new(tr("Launcher design"));
            match crate::features::design_trial::on_design(&config) {
                true => row
                    .description(tr(
                        "You're trying the new launcher design. You can go back to the old one at any time, and updates keep you there.",
                    ))
                    .control(
                        Button::new("settings-old-design")
                            .outline()
                            .icon(IconName::RotateCcw)
                            .label(tr("Go back to the old look"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.answer_design(
                                    false,
                                    crate::features::design_trial::Source::Settings,
                                    window,
                                    cx,
                                )
                            })),
                    ),
                false => row.description(tr("The old launcher design installs with the next update.")),
            }
        });
        let mut launcher = Group::new(tr("Swofty Launcher"))
            .row(SettingRow::new(tr("Version")).control(ValuePill::new(format!("v{current}"))))
            .row(updates)
            .row(before_play);
        if let Some(design) = design {
            launcher = launcher.row(design);
        }
        vec![
            launcher,
            Group::new(tr("Links"))
                .row(
                    SettingRow::new(tr("Documentation"))
                        .description(DOCS)
                        .control(link_button("settings-docs", DOCS)),
                )
                .row(
                    SettingRow::new(tr("Discord server"))
                        .description(crate::ui::discord::INVITE)
                        .control(link_button("settings-discord", crate::ui::discord::INVITE)),
                ),
        ]
    }
}
