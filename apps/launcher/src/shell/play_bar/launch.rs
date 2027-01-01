//! The launch control at the right of the top bar: the game and its copy, which opens the game switcher, and Play
//! beside it. What Play is doing shows under the game's name, the whole of it in the switcher, and anything that
//! needs the player in the strip under the bar.

use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, line_px, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::{GameId, StoreId};
use swofty_core::install::Source;
use swofty_core::updates::updater::Gate;
use swofty_i18n::{tr, trf, trn};

use super::picker::art;
use super::{LAUNCH_GAP, status_row};
use crate::features::tour::GAME_PICKER;
use crate::shell::games::{Side, SideState};
use crate::shell::topbar::{Popover, StatusSpot, letters};
use crate::shell::{PlayState, Shell};
use crate::ui::kit::DisplayText;
use crate::ui::theme::Palette;

/// The colour a game's card in the switcher is washed with.
fn game_tint(game: GameId) -> Hsla {
    match game {
        GameId::F1_25 => rgb(0x6b3b28).into(),
        GameId::Overcooked2 => rgb(0x1c6e78).into(),
        GameId::F1Manager24 => rgb(0x7a1d2c).into(),
    }
}

fn store_name(store: Option<StoreId>) -> &'static str {
    match store {
        Some(StoreId::Steam { .. }) => "Steam",
        Some(StoreId::Epic { .. }) => "Epic Games",
        Some(StoreId::EaApp { .. }) => tr("EA app"),
        None => tr("Folder"),
    }
}

fn source_label(source: Source) -> &'static str {
    match source {
        Source::Steam => "Steam",
        Source::EaApp => tr("EA app"),
        Source::Unknown => tr("Folder"),
    }
}

/// What Play does next, in a word, with the whole of it in the tooltip.
struct LaunchStatus {
    word: &'static str,
    colour: Hsla,
    tip: SharedString,
}

fn status_beside(s: LaunchStatus, word: bool) -> impl IntoElement {
    let LaunchStatus {
        word: text,
        colour,
        tip,
    } = s;
    h_flex()
        .id("launch-status")
        .h_full()
        .flex_shrink_0()
        .items_center()
        .gap(px(6.))
        .mr(px(4.))
        .whitespace_nowrap()
        .text_size(font_px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colour)
        .child(div().size(px(8.)).flex_shrink_0().rounded_full().bg(colour))
        .when(word, |d| d.child(text))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .enter(SharedString::from(format!("launch-status-{text}")), Enter::Fade)
}

impl Shell {
    /// The width the Play control takes beside the game, for fitting the bar.
    pub(crate) fn play_width(&self) -> f32 {
        let state = self.play_state();
        if self.update_gate(&state) != Gate::Play {
            return crate::features::update::BUTTON_WIDTH;
        }
        match self.games.side() {
            Some(side) if side.state() == SideState::Ready && self.manager_updates_take_play() => {
                crate::features::update::BUTTON_WIDTH
            }
            Some(_) => super::PLAY_WIDTH,
            None if self.addon_update_takes_play(&state) => crate::features::update::BUTTON_WIDTH,
            None if matches!(state, PlayState::Ready | PlayState::Crashed(_)) => super::PLAY_WIDTH + 34.,
            None => super::PLAY_WIDTH,
        }
    }

    /// Play, or what stands in for it: an update to install, addon updates, Stop while the game runs.
    pub(crate) fn play_button(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let state = self.play_state();
        let gate = self.update_gate(&state);
        let (stage, button) = if let Some(side) = self.games.side() {
            let needs_updates = side.state() == SideState::Ready && self.manager_updates_take_play();
            let button = match gate {
                Gate::Play if needs_updates => self.addon_update_button(p, cx),
                Gate::Play => self.side_button(side, p, cx),
                _ => self.update_button(gate, p, cx),
            };
            (format!("side-{:?}-{needs_updates}", side.state()), button)
        } else {
            let stage = format!("{}-{}", super::button::stage(&state), self.launching.cancelling);
            (stage, self.big_button(&state, p, cx))
        };
        div()
            .flex_shrink_0()
            .child(button)
            .enter(SharedString::from(format!("play-{stage}-{gate:?}")), Enter::Fade)
    }

    /// The line under the game's name: the copy's store, or what Play is doing.
    fn launch_line(&self, p: Palette) -> (String, Hsla) {
        let quiet = p.text_muted;
        if let Some(side) = self.games.side() {
            let (text, colour) = match side.state() {
                SideState::Running => (tr("Running"), p.success),
                SideState::Starting => (tr("Starting…"), p.accent_hi),
                SideState::Stopping => (tr("Closing…"), p.warning),
                SideState::Detecting => (tr("Looking…"), quiet),
                SideState::NotFound => (tr("Not found"), quiet),
                SideState::NoCore => (tr("Core missing"), p.warning),
                SideState::Ready if side.notice.is_some() => (tr("Launch failed"), p.error),
                SideState::Ready => (side.copy().map_or(tr("Folder"), |c| store_name(c.store)), quiet),
            };
            return (text.to_owned(), colour);
        }
        if self.launching.notice.is_some() {
            return (tr("Launch failed").to_owned(), p.error);
        }
        let (text, colour) = match self.play_state() {
            PlayState::Running => (tr("Running"), p.success),
            PlayState::Launching | PlayState::Preparing => {
                let stage = self.launching.launch.as_ref().and_then(|l| l.stage.as_deref());
                (stage.unwrap_or_else(|| tr("Starting…")), p.accent_hi)
            }
            PlayState::Building => {
                if self.launching.cancelling {
                    return (tr("Cancelling the build…").to_owned(), p.warning);
                }
                if let Some(build) = &self.game.build {
                    return (crate::ui::format::capitalised(&build.progress()), p.warning);
                }
                (tr("Building…"), p.warning)
            }
            PlayState::Restoring => (tr("Restoring…"), p.warning),
            PlayState::Crashed(_) => (tr("Crashed"), p.error),
            PlayState::Elsewhere(_) => (tr("Running elsewhere"), p.warning),
            PlayState::NotInstalled => (tr("Not found"), quiet),
            PlayState::Detecting => (tr("Looking…"), quiet),
            PlayState::Checking | PlayState::Ready => (
                self.game
                    .install
                    .as_ref()
                    .map_or(tr("Folder"), |i| source_label(i.source)),
                quiet,
            ),
        };
        (text.to_owned(), colour)
    }

    /// The length of the longest launch status, so the bar stays put when the status changes.
    pub(crate) fn launch_status_letters(&self) -> f32 {
        letters(tr("Ready")).max(letters(tr("Will rebuild")))
    }

    /// Whether the next launch rebuilds the game files, for addons or settings changed since the last build.
    pub(super) fn rebuild_due(&self) -> bool {
        !self.library.profile.is_vanilla()
            && (self.library.addons_changed || !self.library.rebuild.is_empty())
    }

    /// What the next rebuild is for, inside a sentence.
    pub(super) fn rebuild_changes(&self) -> String {
        match self.library.rebuild.len() {
            0 => tr("changed addons").to_owned(),
            n => trn(n, "{count} changed setting", "{count} changed settings"),
        }
    }

    /// What Play does next, beside it: nothing while the game is busy, or while the strip under the bar has
    /// something to say.
    fn launch_status(&self, p: Palette) -> Option<LaunchStatus> {
        let state = self.play_state();
        if self.update_gate(&state) != Gate::Play || self.room_play_word().is_some() {
            return None;
        }
        let ready = LaunchStatus {
            word: tr("Ready"),
            colour: p.success,
            tip: trf!("{game} is ready to start", game = self.games.active.info().name).into(),
        };
        if let Some(side) = self.games.side() {
            let clear = side.state() == SideState::Ready
                && !self.side_needs_you(side)
                && !self.manager_updates_take_play();
            return clear.then_some(ready);
        }
        if !matches!(state, PlayState::Ready) || self.addon_update_takes_play(&state) {
            return None;
        }
        if self.rebuild_due() {
            let changes = self.rebuild_changes();
            return Some(LaunchStatus {
                word: tr("Will rebuild"),
                colour: p.warning,
                tip: trf!(
                    "The next start takes longer: it rebuilds the game files for {changes}",
                    changes = changes
                )
                .into(),
            });
        }
        (!self.status_needs_you(&state)).then_some(ready)
    }

    /// The game and Play, one control: the game's half opens the switcher. What Play does next stands before it,
    /// or as a dot on the game's picture where the bar is short.
    pub(crate) fn launch_control(
        &self,
        game_width: Option<f32>,
        spot: StatusSpot,
        update_word: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.draw_cards(cx);
        let open = self.navigation.popover == Some(Popover::Game);
        let game = self.games.active;
        let (line, tone) = self.launch_line(p);
        let status = self.launch_status(p);
        let update = self.update_beside(&self.play_state());
        let (beside, on_art) = match spot {
            StatusSpot::Art => (None, status),
            _ => (status, None),
        };
        let width = game_width.unwrap_or_default();
        let name = width > 0.;
        let tone_dot = match &on_art {
            Some(s) => Some(s.colour),
            None => (!name && tone != p.text_muted).then_some(tone),
        };
        let current = h_flex()
            .id("launch-game")
            .relative()
            .h_full()
            .flex_shrink_0()
            .items_center()
            .gap(px(11.))
            .pl(px(6.))
            .pr(px(if name { 12. } else { 8. }))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .bg(if open { p.hover } else { p.elevated })
            .child(art(self.art_of(game), 36., p))
            .when(name, |d| {
                d.child(
                    v_flex()
                        .min_w_0()
                        .w(px(width))
                        .gap(px(2.))
                        .child(
                            div()
                                .display(23.)
                                .text_color(p.text)
                                .truncate()
                                .child(game.info().name),
                        )
                        .child(
                            div()
                                .text_size(font_px(12.5))
                                .line_height(line_px(14.))
                                .text_color(tone)
                                .truncate()
                                .child(line.clone()),
                        ),
                )
            })
            .when_some(tone_dot, |d, tone| {
                d.child(
                    div()
                        .absolute()
                        .left(px(36.))
                        .top(px(4.))
                        .size(px(9.))
                        .rounded_full()
                        .border_2()
                        .border_color(p.elevated)
                        .bg(tone),
                )
            })
            .child(
                Icon::new(IconName::ChevronDown)
                    .size(px(14.))
                    .text_color(p.text_placeholder),
            )
            .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                if ev.button == MouseButton::Left {
                    this.tour_target_pressed(GAME_PICKER.target, window, cx);
                }
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.navigation.cursor = None;
                this.open_popover(Popover::Game, cx);
            }))
            .when(on_art.is_none(), |d| {
                d.tooltip(move |window, cx| Tooltip::new(line.clone()).build(window, cx))
            })
            .when_some(on_art, |d, s| {
                d.tooltip(move |window, cx| Tooltip::new(s.tip.clone()).build(window, cx))
            })
            .child(self.tours.target(GAME_PICKER.target));
        h_flex()
            .id("launch")
            .relative()
            .occlude()
            .h(px(crate::shell::topbar::ACTION_HEIGHT))
            .flex_shrink_0()
            .gap(px(LAUNCH_GAP))
            .children(beside.map(|s| status_beside(s, spot == StatusSpot::Word)))
            .child(current)
            .child(self.play_button(p, cx))
            .children(update.map(|gate| self.update_beside_button(gate, update_word, p, cx)))
            .child(self.tours.target(crate::shell::topbar::ANCHOR_GAME))
            .into_any_element()
    }

    /// The game switcher: a card for each game, the copy Play uses and its save, what Play is doing, and the logs.
    pub(crate) fn game_panel(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let active = self.games.active;
        let busy = self.game_busy();
        let cards: Vec<AnyElement> = self
            .games
            .offered()
            .into_iter()
            .enumerate()
            .map(|(i, game)| {
                let chosen = game == active;
                let line = if chosen {
                    match (self.games.side(), &self.game.install) {
                        (None, Some(i)) => i
                            .version()
                            .map(|v| trf!("Version {version}", version = v))
                            .unwrap_or_else(|| tr("Found on this computer").to_owned()),
                        _ => self.found_line(game).1,
                    }
                } else {
                    match self.found_line(game) {
                        (Some(true), _) => tr("Found on this computer").to_owned(),
                        (_, line) => line,
                    }
                };
                let tint = game_tint(game);
                let left = Hsla {
                    l: 0.13,
                    a: 1.,
                    ..tint
                };
                let right = Hsla {
                    l: (tint.l + 0.06).min(0.4),
                    a: 1.,
                    ..tint
                };
                let shade = |a: f32| Hsla::from(rgb(0x14161d)).opacity(a);
                let group = SharedString::from(format!("game-card-{}", game.info().name));
                h_flex()
                    .id(group.clone())
                    .group(group.clone())
                    .relative()
                    .w_full()
                    .h(px(84.))
                    .px(px(16.))
                    .gap(px(16.))
                    .items_center()
                    .rounded(px(10.))
                    .overflow_hidden()
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(left, 0.),
                        linear_color_stop(right, 1.),
                    ))
                    .children(self.wash_of(game).map(|wash| {
                        img(wash)
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .opacity(0.75)
                    }))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(linear_gradient(
                                90.,
                                linear_color_stop(shade(0.8), 0.),
                                linear_color_stop(shade(0.4), 1.),
                            ))
                            .when(!chosen, |d| {
                                d.group_hover(group.clone(), move |s| s.bg(shade(0.35)))
                            }),
                    )
                    .when(chosen, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(px(10.))
                                .border_2()
                                .border_color(gpui_kit::white()),
                        )
                    })
                    .when(!chosen, |d| d.cursor_pointer())
                    .child(art(self.art_of(game), 52., p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(
                                div()
                                    .display(28.)
                                    .text_color(gpui_kit::white())
                                    .truncate()
                                    .child(game.info().name),
                            )
                            .child(
                                div()
                                    .text_size(font_px(13.))
                                    .text_color(rgb(0xd6d8e3))
                                    .truncate()
                                    .child(line),
                            ),
                    )
                    .when(chosen, |d| {
                        d.child(
                            Icon::new(IconName::Check)
                                .size(px(18.))
                                .text_color(gpui_kit::white()),
                        )
                    })
                    .when(!chosen, |d| {
                        d.on_click(cx.listener(move |this, _, window, cx| {
                            this.navigation.popover = None;
                            this.pick_game(game, window, cx);
                        }))
                    })
                    .enter_nth(("game-card-in", i), i, Enter::Rise(6.))
            })
            .collect();
        let count = cards.len();
        let copy = match self.games.side() {
            Some(side) => self.side_info(side, p, true, cx),
            None => self.game_info(p, true, cx),
        };
        let state = self.play_state();
        let status = match self.games.side() {
            Some(side) => self.side_status_line(side, p, cx),
            None => self.status(&state, p, cx).into_any_element(),
        };
        let saves = self
            .games
            .side()
            .is_none()
            .then(|| self.save_area(&state, p))
            .flatten();
        let label = |text: &'static str| {
            div()
                .px(px(6.))
                .pt(px(8.))
                .pb(px(4.))
                .text_size(font_px(13.))
                .text_color(p.text_placeholder)
                .child(text)
        };
        v_flex()
            .id("game-panel")
            .w(px(400.))
            .p(px(10.))
            .rounded(px(14.))
            .bg(p.popover)
            .shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.7),
                offset: point(px(0.), px(24.)),
                blur_radius: px(70.),
                spread_radius: px(0.),
                inset: false,
            }])
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(v_flex().gap(px(6.)).children(cards))
            .child(
                v_flex()
                    .child(label(tr("Copy to launch")))
                    .child(div().px(px(6.)).when(busy, |d| d.opacity(0.6)).child(copy))
                    .children(saves.map(|s| div().px(px(6.)).pt(px(4.)).child(s)))
                    .enter_nth("game-panel-copy", count, Enter::Rise(6.)),
            )
            .child(
                v_flex()
                    .child(label(tr("Status")))
                    .child(div().px(px(6.)).pb(px(6.)).text_color(p.text_muted).child(status))
                    .enter_nth("game-panel-status", count + 1, Enter::Rise(6.)),
            )
            .child(div().h(px(1.)).mx(px(6.)).my(px(6.)).bg(p.border))
            .child(
                h_flex()
                    .px(px(6.))
                    .h(px(36.))
                    .items_center()
                    .justify_between()
                    .child(self.footer_links(p, cx)),
            )
            .into_any_element()
    }

    /// The gate the status line tells about for F1 25.
    pub(super) fn status_gate(&self, state: &PlayState) -> Gate {
        self.told_gate(state, matches!(state, PlayState::Ready))
    }

    /// The gate the status line tells about for a game beside F1 25.
    fn side_status_gate(&self, side: &Side) -> Gate {
        self.told_gate(&self.play_state(), !self.side_needs_you(side))
    }

    /// Whether Play's state needs the player, so the strip under the bar says it.
    fn status_needs_you(&self, state: &PlayState) -> bool {
        if self.launching.game_edited.is_some()
            || self.launching.notice.is_some()
            || self.frozen_words(state).is_some()
        {
            return true;
        }
        let gate = self.status_gate(state);
        if gate != Gate::Play && gate != Gate::Installing && gate != Gate::Restarting {
            return true;
        }
        match state {
            PlayState::Elsewhere(_) | PlayState::Crashed(_) | PlayState::NotInstalled => true,
            PlayState::Ready => {
                let unsupported = self.game.install.as_ref().is_some_and(|i| {
                    super::unsupported_build::notice(&i.dir.join(swofty_core::GAME_EXE)).is_some()
                });
                unsupported
                    || self.low_memory_line().is_some()
                    || self.saves_refused().is_some()
                    || self.saves.banner.as_ref().and_then(|b| b.lost()).is_some()
                    || self.saves_await_import()
            }
            _ => false,
        }
    }

    /// Whether a game beside F1 25 has something for the strip under the bar.
    fn side_needs_you(&self, side: &Side) -> bool {
        let ready = side.state() == SideState::Ready;
        side.notice.is_some()
            || side.state() == SideState::NoCore
            || (ready && (side.odd_file || self.low_memory_line().is_some()))
    }

    /// The strip under the bar while Play needs the player: a crash, a failed launch, a missing game, lost careers.
    pub(crate) fn status_strip(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = if let Some(side) = self.games.side() {
            let gate = self.side_status_gate(side);
            let waits = !matches!(gate, Gate::Play | Gate::Installing | Gate::Restarting);
            if !waits && !self.side_needs_you(side) {
                return None;
            }
            self.side_status_line(side, p, cx)
        } else {
            let state = self.play_state();
            if !self.status_needs_you(&state) {
                return None;
            }
            self.status(&state, p, cx).into_any_element()
        };
        Some(
            h_flex()
                .id("status-strip")
                .flex_shrink_0()
                .min_h(px(44.))
                .px(px(28.))
                .py(px(8.))
                .items_center()
                .gap(px(12.))
                .bg(p.surface)
                .border_b_1()
                .border_color(p.border_variant)
                .text_color(p.text)
                .child(div().flex_1().min_w_0().child(row))
                .enter("status-strip-enter", Enter::Fade),
        )
    }

    /// What Play of a game run through its own services is doing, or the update standing in front of it.
    fn side_status_line(
        &self,
        side: &crate::shell::games::Side,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let gate = self.side_status_gate(side);
        let needs_updates = side.state() == SideState::Ready && self.manager_updates_take_play();
        match self.update_status(gate, status_row(), p, cx) {
            Some(row) => row.into_any_element(),
            None if needs_updates => self
                .addon_update_status(&PlayState::Ready, status_row(), p, cx)
                .map_or_else(|| self.side_status(side, p), |row| row.into_any_element()),
            None => self.side_status(side, p),
        }
    }
}
