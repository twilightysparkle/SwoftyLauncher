//! Play, its menu, and the button for a room's lobby.

use crate::ui::scale::{font_px, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Icon, Sizable, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

use std::time::Duration;

use super::play_menu::PlayMenu;
use crate::features::multiplayer::PlayWord;
use crate::shell::{PlayState, Shell};
use crate::ui::theme::Palette;
use swofty_core::install::Source;
use swofty_core::session::LaunchMode;
use swofty_core::updates::updater::Gate;

pub(super) fn stage(state: &PlayState) -> &'static str {
    match state {
        PlayState::Detecting => "detecting",
        PlayState::NotInstalled => "missing",
        PlayState::Ready => "ready",
        PlayState::Launching => "launching",
        PlayState::Restoring => "restoring",
        PlayState::Running => "running",
        PlayState::Elsewhere(_) => "elsewhere",
        PlayState::Checking => "checking",
        PlayState::Preparing => "launching",
        PlayState::Crashed(_) => "ready",
        PlayState::Building => "building",
    }
}

const NOTICE_SECONDS: u64 = 600;

impl Shell {
    fn play_needs_noticing(&self, cx: &mut Context<Self>) -> bool {
        if cx.reduce_motion() || self.launching.played {
            return false;
        }
        let config = self.store.config();
        crate::features::design_trial::on_design(&config) && config.updates.design_seconds < NOTICE_SECONDS
    }

    pub(super) fn play_caret(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = cx.entity().downgrade();
        let vr = self.launch_mode().is_vr();
        let game = self.games.active;
        let start_store = self.prefs.launch.start_store_for(game);
        let source = self.game.install.as_ref().map(|i| i.source);
        let once_label = super::save_area::play_once_label(source);
        let start_label = match source {
            Some(Source::EaApp) if game == swofty_core::game::GameId::F1_25 => {
                tr("Start the EA app automatically")
            }
            _ => tr("Start Steam automatically"),
        };
        let dev_mode = self.prefs.developer_mode;
        let profile = &self.library.profile;
        let (vanilla, saves_on) = (profile.is_vanilla(), profile.launcher_saves);
        let trigger = Button::new("play-menu")
            .h(px(crate::shell::topbar::ACTION_HEIGHT))
            .w(px(34.))
            .rounded_l(px(0.))
            .rounded_r(px(8.))
            .primary()
            .child(Icon::new(IconName::ChevronDown).size(px(16.)));
        let on_shell = |act: fn(&mut Shell, bool, &mut Window, &mut Context<Shell>), value: bool| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell.update(cx, |s, cx| act(s, value, window, cx)).ok();
            }
        };
        let start = |s: &mut Shell, vr: bool, window: &mut Window, cx: &mut Context<Shell>| {
            let mode = if vr { LaunchMode::Vr } else { LaunchMode::Normal };
            s.set_launch_mode(mode, window, cx);
            s.play(window, cx);
        };
        PlayMenu::new(trigger, p)
            .row(IconName::Play, tr("Play"), !vr, on_shell(start, false))
            .row(
                IconName::RectangleGoggles,
                tr("Play in VR"),
                vr,
                on_shell(start, true),
            )
            .line()
            .row(
                IconName::SquareTerminal,
                tr("Play with console"),
                false,
                on_shell(
                    |s, on, window, cx| {
                        s.set_console(on, window, cx);
                        s.play(window, cx);
                    },
                    true,
                ),
            )
            .line()
            .when(!vanilla, |menu| {
                menu.row(
                    IconName::Save,
                    tr("Use launcher saves"),
                    saves_on,
                    on_shell(
                        |s, on, window, cx| s.set_launcher_saves(on, window, cx),
                        !saves_on,
                    ),
                )
                .when(saves_on, |menu| {
                    menu.row(
                        IconName::Play,
                        once_label,
                        false,
                        on_shell(
                            |s, _, window, cx| crate::shell::Launching::play_with_steam_saves(s, window, cx),
                            true,
                        ),
                    )
                })
            })
            .line()
            .row(
                IconName::CirclePower,
                start_label,
                start_store,
                on_shell(
                    |s, on, window, cx| s.set_start_store(s.games.active, on, window, cx),
                    !start_store,
                ),
            )
            .row(
                IconName::SquareTerminal,
                tr("Developer mode"),
                dev_mode,
                on_shell(|s, on, window, cx| s.set_developer(on, window, cx), !dev_mode),
            )
    }

    pub(super) fn big_button(&self, state: &PlayState, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let gate = self.update_gate(state);
        // A pending update never takes the Play button; only a running update does.
        if matches!(gate, Gate::Installing | Gate::Restarting) {
            return self.update_button(gate, p, cx);
        }
        if self.addon_update_takes_play(state) {
            return self.addon_update_button(p, cx);
        }
        let vr = self.launch_mode().is_vr();
        let starting = self.room_play_word();
        let (icon, label, bg, fg, enabled) = match state {
            PlayState::Ready | PlayState::Crashed(_) if starting == Some(PlayWord::Needed) => (
                IconName::CircleAlert,
                PlayWord::Needed.label(),
                p.elevated,
                p.warning,
                true,
            ),
            PlayState::Ready | PlayState::Crashed(_) if starting.is_some() => (
                IconName::LoaderCircle,
                starting.map(PlayWord::label).unwrap_or_default(),
                p.elevated,
                p.accent,
                false,
            ),
            PlayState::Ready | PlayState::Crashed(_) if vr => (
                IconName::RectangleGoggles,
                tr("Play in VR"),
                p.accent_fill,
                p.on_accent,
                true,
            ),
            PlayState::Ready | PlayState::Crashed(_) => {
                (IconName::Play, tr("Play"), p.accent_fill, p.on_accent, true)
            }
            PlayState::Preparing | PlayState::Launching => (
                IconName::LoaderCircle,
                tr("Launching…"),
                p.elevated,
                p.accent,
                false,
            ),
            PlayState::Restoring => (
                IconName::LoaderCircle,
                tr("Restoring…"),
                p.elevated,
                p.accent,
                false,
            ),
            PlayState::Building if self.launching.cancelling => (
                IconName::LoaderCircle,
                tr("Cancelling…"),
                p.elevated,
                p.accent,
                false,
            ),
            PlayState::Building => (
                IconName::LoaderCircle,
                tr("Building…"),
                p.elevated,
                p.accent,
                true,
            ),
            PlayState::Running => (IconName::Square, tr("Stop"), p.elevated, p.error, true),
            PlayState::NotInstalled => (
                IconName::FolderSearch,
                tr("Locate game"),
                p.elevated,
                p.text,
                true,
            ),
            PlayState::Detecting | PlayState::Checking => (
                IconName::LoaderCircle,
                tr("Play"),
                p.elevated,
                p.text_muted,
                false,
            ),
            PlayState::Elsewhere(_) => (IconName::Play, tr("Play"), p.elevated, p.text_muted, false),
        };
        let ready = matches!(state, PlayState::Ready | PlayState::Crashed(_)) && starting.is_none();
        let invited = ready && self.games.invited == Some(swofty_core::game::GameId::F1_25);
        let needed =
            matches!(state, PlayState::Ready | PlayState::Crashed(_)) && starting == Some(PlayWord::Needed);
        let missing = matches!(state, PlayState::NotInstalled);
        let running = matches!(state, PlayState::Running);
        let building = matches!(state, PlayState::Building);
        let button = div()
            .id("play")
            .h(px(crate::shell::topbar::ACTION_HEIGHT))
            .w(px(super::PLAY_WIDTH))
            .flex_shrink_0()
            .when(ready, |d| d.rounded_l(px(8.)))
            .when(!ready, |d| d.rounded(px(8.)))
            .when(invited, |d| d.shadow(super::invited_ring(p)))
            .bg(bg)
            .text_color(fg)
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .when(ready, |d| d.hover(move |s| s.bg(p.accent_fill_hover)))
            .when(missing, |d| d.hover(move |s| s.bg(p.selected)))
            .when(enabled, |d| d.cursor_pointer())
            .when(building && enabled, |d| d.hover(move |s| s.bg(p.selected)))
            .when(needed, |d| d.hover(move |s| s.bg(p.selected)))
            .map(|d| match icon {
                IconName::LoaderCircle => d.child(Spinner::new().icon(icon).with_size(px(18.))),
                _ => d.child(Icon::new(icon).size(px(18.))),
            })
            .child(
                div()
                    .text_size(font_px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label),
            )
            .when(enabled, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    if running {
                        this.confirm_stop(window, cx);
                    } else if needed {
                        this.room_step_in(cx);
                    } else if building {
                        this.cancel_build(window, cx);
                    } else if missing {
                        this.locate_game(window, cx);
                    } else {
                        this.play(window, cx);
                    }
                }))
            });
        let pulse = ready && self.play_needs_noticing(cx);
        h_flex()
            .relative()
            .flex_shrink_0()
            .child(button)
            .when(ready, |d| d.child(self.play_caret(p, cx)))
            .when(pulse, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(-4.))
                        .top(px(-4.))
                        .right(px(-4.))
                        .bottom(px(-4.))
                        .rounded(px(12.))
                        .border_2()
                        .border_color(p.accent)
                        .with_animation(
                            "play-attention",
                            Animation::new(Duration::from_millis(1800))
                                .repeat()
                                .with_easing(pulsating_between(0.1, 0.75)),
                            |el, t| el.opacity(t),
                        ),
                )
            })
            .into_any_element()
    }
}
