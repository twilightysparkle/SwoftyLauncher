use crate::shell::notices::{Notification, Notify};
use gpui_kit::*;
use std::collections::{BTreeMap, BTreeSet};
use swofty_core::session::{Appearance, Config, LaunchMode, SocialPopups};

use super::Shell;
use swofty_i18n::trf;

pub(crate) struct Prefs {
    pub(crate) developer_mode: bool,
    pub(crate) discord_rich_presence: bool,
    /// `clear_old_session_logs` from config.json: opt-in, old session logs are cleared at start.
    pub(crate) clear_old_session_logs: bool,
    /// `time_trial_boards` from config.json: on unless turned off, uploads completed Time Trial laps.
    pub(crate) time_trial_boards: bool,
    pub(crate) use_profiles: bool,
    /// `time_trial_ingame` from config.json: on unless turned off, shows the boards inside Time Trial.
    pub(crate) time_trial_ingame: bool,
    /// `home_video` from config.json: on unless turned off, shows the latest video card on the F1 25 home screen.
    pub(crate) home_video: bool,
    /// `update_off_addons` from config.json: opt-in, the play bar also updates addons that are off.
    pub(crate) update_off_addons: bool,
    /// `room_addons_auto` from config.json: on unless turned off, an F1 Manager 2024 room's addons are installed by
    /// themselves.
    pub(crate) room_addons_auto: bool,
    /// `send_room_crash_logs` from config.json: on unless turned off, a crash in a room sends its logs by itself.
    pub(crate) send_room_crash_logs: bool,
    /// `updates.check` from config.json, read when the library loads.
    pub(crate) update_check: bool,
    /// `updates.before_play` from config.json: on unless turned off, a launcher update takes the place of Play.
    pub(crate) update_before_play: bool,
    pub(crate) launch: swofty_core::session::LaunchConfig,
    pub(crate) vr_profiles: BTreeSet<String>,
    pub(crate) collapsed_addon_sections: BTreeMap<String, BTreeSet<String>>,
    pub(crate) career_notices_dismissed: BTreeMap<String, BTreeMap<String, bool>>,
    pub(crate) career_play_accepted: BTreeMap<String, BTreeMap<String, bool>>,
    pub(crate) career_stranded_accepted: BTreeMap<String, BTreeSet<String>>,
    pub(crate) graphics_memory_dismissed: Option<swofty_core::diagnostics::gpu_memory::Dismissed>,
}

impl Prefs {
    pub(crate) fn from_config(config: &Config) -> Self {
        Self {
            developer_mode: config.developer,
            discord_rich_presence: config.discord_rich_presence,
            clear_old_session_logs: config.clear_old_session_logs,
            time_trial_boards: config.time_trial_boards,
            use_profiles: config.use_profiles,
            time_trial_ingame: config.time_trial_ingame,
            home_video: config.home_video,
            update_off_addons: config.update_off_addons,
            room_addons_auto: config.room_addons_auto,
            send_room_crash_logs: config.send_room_crash_logs,
            update_check: config.updates.check,
            update_before_play: config.updates.before_play,
            launch: config.launch.clone(),
            vr_profiles: config.vr_profiles.clone(),
            collapsed_addon_sections: config.collapsed_addon_sections.clone(),
            career_notices_dismissed: config.career_notices_dismissed.clone(),
            career_play_accepted: config.career_play_accepted.clone(),
            career_stranded_accepted: config.career_stranded_accepted.clone(),
            graphics_memory_dismissed: config.graphics_memory_dismissed.clone(),
        }
    }

    /// The crash-in-a-room setting Settings shows: only to a player with multiplayer access. It keeps its value
    /// while hidden.
    pub(crate) fn room_crash_logs_shown(&self, allowed: bool) -> Option<bool> {
        allowed.then_some(self.send_room_crash_logs)
    }
}

impl Shell {
    pub(crate) fn set_launcher_saves(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.library.profile.name.clone();
        match self.store.update_profile(&name, |p| {
            p.launcher_saves = on;
            Ok(())
        }) {
            Ok(()) => {
                let ea = self
                    .game
                    .install
                    .as_ref()
                    .is_some_and(|i| i.source == swofty_core::install::Source::EaApp);
                crate::app::app_log::note(&format!(
                    "saves: profile {name} now plays on {}",
                    match (on, ea) {
                        (true, _) => "its launcher saves",
                        (false, true) => "the EA app copy's own saves",
                        (false, false) => "Steam's saves",
                    }
                ));
                self.library.profile.launcher_saves = on;
                window.notify(
                    Notification::info(match (on, ea) {
                        (true, _) => trf!("{name} plays on its own launcher saves.", name = name),
                        (false, true) => trf!("{name} plays on the EA app copy's own saves.", name = name),
                        (false, false) => trf!("{name} plays on your Steam saves.", name = name),
                    }),
                    cx,
                );
            }
            Err(e) => {
                crate::app::app_log::action("save profile").failed(&e);
                window.notify(Notification::error(e.to_string()), cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn set_appearance(
        &mut self,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut config = self.store.config();
        config.appearance = appearance;
        match self.store.save_config(&config) {
            Ok(()) => crate::ui::theme::follow(appearance, window.appearance(), cx),
            Err(e) => window.notify(Notification::error(e.to_string()), cx),
        }
        cx.notify();
    }

    pub(crate) fn set_reduced_motion(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.reduce_motion = on;
        match self.store.save_config(&config) {
            Ok(()) => apply_motion(on, cx),
            Err(e) => window.notify(Notification::error(e.to_string()), cx),
        }
        cx.notify();
    }

    pub(crate) fn set_keep_mods_applied(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.launch.keep_mods_applied = on;
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        cx.notify();
    }

    pub(crate) fn set_start_store(
        &mut self,
        game: swofty_core::game::GameId,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut config = self.store.config();
        config.launch.set_start_store_for(game, on);
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
            return;
        }
        self.prefs.launch = config.launch;
        cx.notify();
    }

    pub(crate) fn set_discord_rich_presence(
        &mut self,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut config = self.store.config();
        config.discord_rich_presence = on;
        match self.store.save_config(&config) {
            Ok(()) => self.prefs.discord_rich_presence = on,
            Err(e) => {
                crate::app::app_log::action("save settings").failed(&e);
                window.notify(Notification::error(e.to_string()), cx);
            }
        }
        self.update_discord_presence();
        cx.notify();
    }

    pub(crate) fn set_clear_old_session_logs(
        &mut self,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut config = self.store.config();
        config.clear_old_session_logs = on;
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        self.prefs.clear_old_session_logs = config.clear_old_session_logs;
        cx.notify();
    }

    pub(crate) fn set_use_profiles(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.use_profiles = on;
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        self.prefs.use_profiles = config.use_profiles;
        if !on {
            self.leave_vanilla_everywhere(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn set_time_trial_boards(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.time_trial_boards = on;
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        self.prefs.time_trial_boards = config.time_trial_boards;
        cx.notify();
    }

    pub(crate) fn set_time_trial_ingame(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.time_trial_ingame = on;
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        self.prefs.time_trial_ingame = config.time_trial_ingame;
        cx.notify();
    }

    pub(crate) fn set_home_video(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.home_video = on;
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        self.prefs.home_video = config.home_video;
        cx.notify();
    }

    pub(crate) fn set_update_off_addons(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.update_off_addons = on;
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        self.prefs.update_off_addons = config.update_off_addons;
        cx.notify();
    }

    pub(crate) fn set_update_before_play(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.updates.before_play = on;
        match self.store.save_config(&config) {
            Ok(()) => self.prefs.update_before_play = on,
            Err(e) => {
                crate::app::app_log::action("save settings").failed(&e);
                window.notify(Notification::error(e.to_string()), cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn set_room_addons_auto(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.room_addons_auto = on;
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        self.prefs.room_addons_auto = config.room_addons_auto;
        cx.notify();
    }

    pub(crate) fn set_send_room_crash_logs(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.send_room_crash_logs = on;
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        self.prefs.send_room_crash_logs = config.send_room_crash_logs;
        cx.notify();
    }

    /// Changes one of the social popup choices (Settings › Notifications) and saves it.
    pub(crate) fn set_social_popups(
        &mut self,
        change: impl FnOnce(&mut SocialPopups),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut config = self.store.config();
        change(&mut config.social_popups);
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        cx.notify();
    }

    pub(crate) fn set_launch_mode(&mut self, mode: LaunchMode, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.set_launch_mode(&self.library.profile.name, mode);
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        self.prefs.vr_profiles = config.vr_profiles;
        cx.notify();
    }
}

pub(crate) fn apply_motion(reduce: bool, cx: &mut App) {
    use gpui_kit::base::{ReduceMotionPreference, set_reduce_motion_preference};
    set_reduce_motion_preference(
        if reduce {
            ReduceMotionPreference::Reduce
        } else {
            ReduceMotionPreference::System
        },
        cx,
    );
}

#[cfg(test)]
mod tests {
    use super::{Config, Prefs};

    #[test]
    fn the_crash_in_a_room_setting_shows_only_with_multiplayer_access_and_keeps_its_value() {
        let mut config = Config::default();
        assert_eq!(
            Prefs::from_config(&config).room_crash_logs_shown(true),
            Some(true)
        );
        assert_eq!(Prefs::from_config(&config).room_crash_logs_shown(false), None);
        config.send_room_crash_logs = false;
        let prefs = Prefs::from_config(&config);
        assert_eq!(prefs.room_crash_logs_shown(false), None);
        assert!(!prefs.send_room_crash_logs);
        assert_eq!(prefs.room_crash_logs_shown(true), Some(false));
    }
}
