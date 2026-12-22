//! The redesign trial on a design build: after five minutes with the window in front, a full-screen question on
//! the new look that has to be answered to go on, and the way back to the old launcher in Settings.

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Sizable, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::online::server::{design, usage};
use swofty_core::session::Config;
use swofty_core::updates::release::{self, Channel};
use swofty_i18n::tr;

use crate::features::update::Updates;
use crate::shell::games::SideState;
use crate::shell::notices::{Notification, Notify};
use crate::shell::{PlayState, Shell};
use crate::ui::kit::DisplayText;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

const TICK: Duration = Duration::from_secs(5);
const ASK_AFTER: u64 = 300;
const SAVE_EVERY: u64 = 60;
const SENDS: u32 = 3;

const FACES: [&[u8]; 5] = [
    br##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="#000" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M7.4 8.2l2.6 1.3M16.6 8.2L14 9.5"/><circle cx="9" cy="11" r="1.05" fill="#000" stroke="none"/><circle cx="15" cy="11" r="1.05" fill="#000" stroke="none"/><path d="M7.6 17.4c1-1.9 2.6-2.9 4.4-2.9s3.4 1 4.4 2.9"/></svg>"##,
    br##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="#000" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><circle cx="9" cy="9.8" r="1.05" fill="#000" stroke="none"/><circle cx="15" cy="9.8" r="1.05" fill="#000" stroke="none"/><path d="M8.6 16.2c.9-1.1 2-1.6 3.4-1.6s2.5.5 3.4 1.6"/></svg>"##,
    br##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="#000" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><circle cx="9" cy="9.8" r="1.05" fill="#000" stroke="none"/><circle cx="15" cy="9.8" r="1.05" fill="#000" stroke="none"/><path d="M8.6 15.3h6.8"/></svg>"##,
    br##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="#000" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><circle cx="9" cy="9.8" r="1.05" fill="#000" stroke="none"/><circle cx="15" cy="9.8" r="1.05" fill="#000" stroke="none"/><path d="M8.4 14.2c.9 1.3 2.1 2 3.6 2s2.7-.7 3.6-2"/></svg>"##,
    br##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="#000" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M7.6 10.2c.4-.9 1-1.3 1.6-1.3s1.2.4 1.6 1.3M13.2 10.2c.4-.9 1-1.3 1.6-1.3s1.2.4 1.6 1.3"/><path d="M7.4 13.4h9.2c0 2.7-2 4.6-4.6 4.6s-4.6-1.9-4.6-4.6z" fill="#000"/></svg>"##,
];

pub(crate) struct DesignTrial {
    pub(crate) showing: bool,
    rating: Option<u8>,
    hover: Option<u8>,
    seconds: u64,
    saved: u64,
    watching: bool,
    focus: FocusHandle,
}

impl DesignTrial {
    pub(crate) fn new(config: &Config, cx: &mut App) -> Self {
        let seconds = config.updates.design_seconds;
        Self {
            showing: false,
            rating: None,
            hover: None,
            seconds,
            saved: seconds,
            watching: false,
            focus: cx.focus_handle(),
        }
    }
}

/// Whether this copy still asks: a design build whose player hasn't answered or gone back.
fn asks(config: &Config) -> bool {
    Channel::current() == Channel::Design && !config.updates.design_answered && !config.updates.old_design
}

/// Whether the player is on the design build and hasn't asked to go back yet.
pub(crate) fn on_design(config: &Config) -> bool {
    Channel::current() == Channel::Design && !config.updates.old_design
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Survey,
    Settings,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Survey => "survey",
            Self::Settings => "settings",
        }
    }
}

impl Shell {
    pub(crate) fn watch_design(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.design.watching || !asks(&self.store.config()) {
            return;
        }
        self.design.watching = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let going = this
                    .update_in(cx, |s, window, cx| s.design_tick(window, cx))
                    .unwrap_or(false);
                if !going {
                    break;
                }
            }
        })
        .detach();
    }

    fn design_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if window.is_window_active() {
            self.design.seconds += TICK.as_secs();
        }
        let due = self.design.seconds >= ASK_AFTER;
        if due || self.design.seconds >= self.design.saved + SAVE_EVERY {
            self.save_design_seconds();
        }
        if !due || !self.design_moment(window, cx) {
            return true;
        }
        crate::app::app_log::note(&format!(
            "design: asking after {} s with the new look",
            self.design.seconds
        ));
        self.design.showing = true;
        self.design.watching = false;
        window.focus(&self.design.focus, cx);
        cx.notify();
        false
    }

    /// A clear moment, as for a tour, with no game running and no tour up.
    fn design_moment(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let playing = matches!(self.play_state(), PlayState::Running | PlayState::Elsewhere(_))
            || self
                .games
                .sides
                .iter()
                .any(|s| matches!(s.state(), SideState::Running));
        !playing && !self.tours.showing() && self.tour_moment(window, cx)
    }

    fn save_design_seconds(&mut self) {
        let mut config = self.store.config();
        config.updates.design_seconds = self.design.seconds;
        match self.store.save_config(&config) {
            Ok(()) => self.design.saved = self.design.seconds,
            Err(e) => crate::app::app_log::action("save the time with the new look").failed(&e),
        }
    }

    /// Takes the player's answer: keeps the new look, or goes back to the normal launcher, which then stays.
    pub(crate) fn answer_design(
        &mut self,
        keep: bool,
        source: Source,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rating = self.design.rating;
        if source == Source::Survey && rating.is_none() {
            return;
        }
        let mut config = self.store.config();
        config.updates.design_answered = true;
        config.updates.design_seconds = self.design.seconds;
        if !keep {
            config.updates.old_design = true;
        }
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save the answer on the new look").failed(&e);
        }
        crate::app::app_log::note(&format!(
            "design: {} from the {} with rating {}",
            if keep { "keep" } else { "revert" },
            source.name(),
            rating.map_or_else(|| "none".to_owned(), |r| r.to_string())
        ));
        self.design.showing = false;
        window.focus(&self.root_focus, cx);
        let root = self.store.root.clone();
        let token = self.account.session.as_ref().map(|s| s.token.clone());
        let feedback = design::Feedback {
            install: None,
            version: release::current_build().to_string(),
            rating: rating.filter(|_| source == Source::Survey),
            choice: if keep { "keep" } else { "revert" },
            source: source.name(),
            seconds: self.design.seconds,
        };
        cx.spawn_in(window, async move |this, cx| {
            let sent = cx
                .background_executor()
                .spawn(async move {
                    let feedback = design::Feedback {
                        install: usage::enabled(&root).then(|| usage::install_id(&root)).flatten(),
                        ..feedback
                    };
                    let mut sent = Err(String::new());
                    for attempt in 0..SENDS {
                        if attempt > 0 {
                            std::thread::sleep(Duration::from_secs(2));
                        }
                        sent = design::send_feedback(token.as_deref(), &feedback);
                        if sent.is_ok() {
                            break;
                        }
                    }
                    sent
                })
                .await;
            this.update_in(cx, |s, window, cx| {
                if let Err(e) = sent {
                    crate::app::app_log::action("send the answer on the new look").failed(&e);
                }
                if !keep {
                    s.go_back_to_old_design(window, cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn go_back_to_old_design(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.updates.follow_line(Channel::Stable);
        self.updates.switch_now = true;
        Updates::tick(self, true, cx);
        window.notify(
            Notification::info(tr(
                "Going back to the old launcher design. The launcher restarts once it has downloaded.",
            )),
            cx,
        );
    }

    pub(crate) fn design_survey(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.design.showing {
            return None;
        }
        let labels = [
            tr("Hate it"),
            tr("Don't like it"),
            tr("It's okay"),
            tr("Like it"),
            tr("Love it"),
        ];
        let tints = [
            p.error,
            hsla(24. / 360., 0.9, 0.6, 1.),
            p.warning,
            hsla(95. / 360., 0.55, 0.55, 1.),
            p.success,
        ];
        let rating = self.design.rating;
        let faces = FACES
            .iter()
            .zip(labels)
            .zip(tints)
            .enumerate()
            .map(|(i, ((face, label), tint))| {
                let n = i as u8 + 1;
                let picked = rating == Some(n);
                let lit = picked || self.design.hover == Some(n);
                let color = match (lit, rating.is_some()) {
                    (true, _) => tint,
                    (false, true) => p.text_placeholder,
                    (false, false) => p.text_muted,
                };
                v_flex()
                    .id(("design-face", i))
                    .w(px(112.))
                    .py(px(10.))
                    .items_center()
                    .gap(px(12.))
                    .cursor_pointer()
                    .child(
                        div().size(px(76.)).flex().items_center().justify_center().child(
                            svg()
                                .data(face)
                                .size(px(if picked { 76. } else { 64. }))
                                .text_color(color),
                        ),
                    )
                    .child(
                        div()
                            .text_size(font_px(15.))
                            .font_weight(if picked {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if lit { p.text } else { p.text_muted })
                            .child(label),
                    )
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        let hover = if *hovered {
                            Some(n)
                        } else {
                            this.design.hover.filter(|h| *h != n)
                        };
                        if this.design.hover != hover {
                            this.design.hover = hover;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.design.rating = Some(n);
                        cx.notify();
                    }))
            });
        let chosen = rating.is_some();
        let content = v_flex()
            .w(px(680.))
            .max_w_full()
            .items_center()
            .gap(px(14.))
            .child(
                div()
                    .text_size(font_px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent)
                    .child(tr("THE NEW LAUNCHER")),
            )
            .child(
                div()
                    .display(36.)
                    .text_color(p.text)
                    .text_center()
                    .child(tr("What do you think of the new look?")),
            )
            .child(
                div()
                    .text_size(font_px(16.))
                    .text_color(p.text_muted)
                    .text_center()
                    .max_w(px(560.))
                    .child(tr(
                        "You're one of the first players to try the redesigned launcher. Pick a face, then keep the new look or go back to the old one.",
                    )),
            )
            .child(h_flex().pt(px(30.)).pb(px(26.)).gap(px(8.)).children(faces))
            .child(
                h_flex()
                    .gap(px(12.))
                    .child(
                        Button::new("design-revert")
                            .outline()
                            .large()
                            .h(px(44.))
                            .px(px(22.))
                            .text_size(font_px(15.))
                            .disabled(!chosen)
                            .label(tr("Go back to the old look"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.answer_design(false, Source::Survey, window, cx)
                            })),
                    )
                    .child(
                        Button::new("design-keep")
                            .primary()
                            .large()
                            .h(px(44.))
                            .px(px(22.))
                            .text_size(font_px(15.))
                            .disabled(!chosen)
                            .label(tr("Keep the new look"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.answer_design(true, Source::Survey, window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .pt(px(6.))
                    .text_size(font_px(13.))
                    .text_color(p.text_placeholder)
                    .child(if chosen {
                        tr("You can go back to the old look at any time in Settings.")
                    } else {
                        tr("Pick a face to go on.")
                    }),
            );
        Some(
            div()
                .id("design-survey")
                .absolute()
                .inset_0()
                .occlude()
                .bg(hsla(0., 0., 0., 0.96))
                .flex()
                .items_center()
                .justify_center()
                .track_focus(&self.design.focus)
                .on_key_down(cx.listener(|_, _: &KeyDownEvent, _, cx| cx.stop_propagation()))
                .child(content)
                .with_animation(
                    "design-survey-in",
                    Animation::new(Duration::from_millis(360)).with_easing(ease_out_quint()),
                    |el, t| el.opacity(t),
                )
                .into_any_element(),
        )
    }
}
