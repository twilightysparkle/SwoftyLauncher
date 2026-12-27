use crate::ui::scale::{Hit, font_px, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::online::multiplayer::types::{MemberState, Phase, Problem, RoomContent, SessionState};
use swofty_i18n::{tr, trf};

use super::career::{career_lost_word, career_member_word, is_career};
use super::model::*;
use crate::features::social::people::Person;
use crate::shell::{Page, Shell};
use crate::ui::ProgressBar;
use crate::ui::kit::{Btn, DisplayText};
use crate::ui::tag;
use crate::ui::theme::{Palette, ScrollArea};
use crate::ui::tokens::space::GUTTER;

impl Shell {
    pub(super) fn status_card(
        &self,
        st: &Status,
        state: &SessionState,
        subtitle: &str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let starting =
            self.rooms.game.launching || self.launching.launch.is_some() || self.game.build.is_some();
        let after = game_after_room(state.phase.is_over(), starting)
            .map(|text| div().text_size(font_px(13.)).text_color(p.text_muted).child(text));
        let memory = self.memory_note(state, p, cx);
        if let Some(card) = StepCard::of(state, self.rooms.leaving) {
            let headline = st
                .problem
                .as_ref()
                .map_or(st.progress.label.as_str(), |problem| problem.text.as_str());
            return match self.step_card(&card, headline, state, subtitle, p, cx) {
                Some(card) => Some(card.children(memory).children(after)),
                None if memory.is_none() && after.is_none() => None,
                None => Some(self.room_card(p).children(memory).children(after)),
            };
        }
        let over = state.phase.is_over();
        let current = step_number(st.progress.step);
        let steps = h_flex()
            .gap(px(14.))
            .flex_wrap()
            .children(STEPS.iter().enumerate().map(|(i, step)| {
                div()
                    .text_size(font_px(12.))
                    .text_color(if i == current && !over {
                        p.text
                    } else if i < current && !over {
                        p.text_muted
                    } else {
                        p.text_placeholder
                    })
                    .when(i == current && !over, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(step_name(*step))
            }));
        let fraction = f32::from(st.progress.percent) / 100.0;
        let bar = ProgressBar::new(fraction)
            .height(6.)
            .color(if st.tone == Tone::Blocked {
                p.warning
            } else {
                p.accent
            })
            .animated("room-progress");
        Some(
            self.room_card(p)
                .gap(px(14.))
                .child(self.status_head(st, state, p, cx))
                .when(!over, |d| d.child(bar).child(steps))
                .children(memory)
                .children(after),
        )
    }

    /// The headline row of a module that reports no steps: the session's state, its hint or problem, and the
    /// buttons for them.
    fn status_head(&self, st: &Status, state: &SessionState, p: Palette, cx: &mut Context<Self>) -> Div {
        let m = &self.rooms;
        let (icon, color) = match st.tone {
            Tone::Working => (IconName::LoaderCircle, p.accent),
            Tone::Blocked => (IconName::CircleAlert, p.warning),
            Tone::Good => (IconName::CircleCheck, p.success),
            Tone::Over => (IconName::Info, p.text_placeholder),
        };
        let over = state.phase.is_over();
        let headline = match &st.problem {
            Some(problem) => problem.text.clone(),
            None => st.progress.label.clone(),
        };
        let fixes = self.problem_buttons(st.problem.as_ref(), state, cx);
        let reopened = fixes.reopen.is_some();
        h_flex()
            .gap(px(12.))
            .items_center()
            .map(|d| match icon {
                IconName::LoaderCircle => d.child(Spinner::new().icon(icon).with_size(px(22.)).color(color)),
                _ => d.child(Icon::new(icon).size(px(22.)).text_color(color)),
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(font_px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if m.leaving && !over {
                                tr("Leaving the room…").to_owned()
                            } else {
                                headline
                            }),
                    )
                    .children(
                        st.hint
                            .filter(|_| !m.leaving)
                            .map(|h| div().text_size(font_px(13.)).text_color(p.text_muted).child(h)),
                    )
                    .children(
                        st.problem
                            .as_ref()
                            .and_then(|problem| problem.detail.clone().filter(|d| !repeats(d, &problem.text)))
                            .filter(|_| !m.leaving)
                            .map(|d| div().text_size(font_px(13.)).text_color(p.text_muted).child(d)),
                    )
                    .children(reopened.then(|| reopen_note(p))),
            )
            .children(self.race_button(state, cx))
            .children(fixes.reopen)
            .children(fixes.retry_or_leave)
    }

    /// What a problem offers: restarting F1 25 when the session's game is open, and trying again or leaving.
    fn problem_buttons(
        &self,
        problem: Option<&Problem>,
        state: &SessionState,
        cx: &mut Context<Self>,
    ) -> ProblemButtons {
        let m = &self.rooms;
        let over = state.phase.is_over();
        let retry_or_leave = problem.filter(|_| !m.leaving && !over).map(|problem| {
            if problem.retry {
                Button::new("mp-retry")
                    .primary()
                    .tap_sm()
                    .icon(IconName::RefreshCw)
                    .label(tr("Retry"))
                    .on_click(cx.listener(|this, _, _, cx| this.room_retry(cx)))
            } else {
                Button::new("mp-problem-leave")
                    .primary()
                    .tap_sm()
                    .icon(IconName::LogOut)
                    .label(tr("Leave"))
                    .on_click(cx.listener(|this, _, _, cx| this.room_leave(cx)))
            }
        });
        let running = !self.game.processes.is_empty();
        let reopen = (problem.is_some()
            && state.launch.is_some()
            && running
            && m.game.closing.is_none()
            && !over
            && !m.leaving)
            .then(|| {
                Button::new("mp-restart-game")
                    .primary()
                    .tap_sm()
                    .label(tr("Restart F1 25"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        super::Multiplayer::close_game(this, window, cx);
                        cx.notify();
                    }))
            });
        ProblemButtons {
            reopen,
            retry_or_leave,
        }
    }

    /// The host's button that hides the room from the list while they race, and shows it again after. A career
    /// room has no races to mark.
    pub(super) fn race_button(&self, state: &SessionState, cx: &mut Context<Self>) -> Option<Button> {
        let over = state.phase.is_over();
        let shown = state.host
            && !over
            && !self.rooms.leaving
            && !is_career(state)
            && matches!(state.phase, Phase::InLobby | Phase::Racing);
        shown.then(|| {
            let started = state.room.as_ref().is_some_and(|r| r.started);
            Button::new("mp-race")
                .outline()
                .tap_sm()
                .icon(IconName::Flag)
                .label(if started {
                    tr("Race over")
                } else {
                    tr("Race started")
                })
                .tooltip(if started {
                    tr("Show the room in the list again")
                } else {
                    tr("Hide the room from the list while you race")
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(s) = &this.rooms.session {
                        s.mark_race(!started);
                    }
                    cx.notify();
                }))
        })
    }

    pub(super) fn room(&mut self, state: &SessionState, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.rooms;
        let over = state.phase.is_over();
        let closed = super::tracker::shows_closed(state, StepCard::of(state, m.leaving).as_ref());
        let listed = super::tracker::shows_players(state);
        let room = state.room.clone();
        let home = self.room_home().unwrap_or(Page::Multiplayer);
        let title = room
            .as_ref()
            .map_or_else(|| home.sub_label().to_owned(), |r| r.name.clone());
        let subtitle = match room.as_ref() {
            _ if closed => closed_subtitle(room.is_some(), state.host).to_owned(),
            None => tr("Setting up the room\u{2026}").to_owned(),
            Some(r) => {
                let mut parts = Vec::new();
                if r.is_career() {
                    parts.push(tr("Two Player Career").to_owned());
                }
                // Nobody is in a career that the host hasn't created yet.
                match (r.is_career(), r.career_id.is_some()) {
                    (true, true) => parts.push(trf!("{count} in the career", count = joined(state))),
                    (true, false) => {}
                    (false, _) => parts.push(trf!("{count} in the lobby", count = joined(state))),
                }
                parts.push(trf!(
                    "{joined}/{max} players",
                    joined = state.members.len(),
                    max = r.max_members
                ));
                parts.push(if r.public { tr("Listed") } else { tr("Private") }.to_owned());
                if state.host {
                    parts.push(tr("You're the host").into());
                }
                parts.join(" \u{00b7} ")
            }
        };
        let code = room.as_ref().filter(|_| !over).map(|r| r.code.clone());
        let in_room: Vec<&str> = state.members.iter().map(|m| m.id.as_str()).collect();
        let invite = code
            .clone()
            .filter(|_| self.account.session.is_some() || crate::features::social::mock())
            .map(|code| self.invite_button(code, &in_room, p, cx));
        let actions = h_flex()
            .gap(px(8.))
            .items_center()
            .children(invite)
            .when_some(code, |d, code| {
                let copy = code.clone();
                d.child(
                    Btn::new(
                        "mp-copy-code",
                        if m.copied.is_some() {
                            tr("Copied").to_owned()
                        } else {
                            code
                        },
                        p,
                    )
                    .icon(if m.copied.is_some() {
                        IconName::Check
                    } else {
                        IconName::Copy
                    })
                    .tooltip(tr("Copy the invite code"))
                    .on_click(cx.listener(move |this, _, _, cx| this.room_copy_code(copy.clone(), cx))),
                )
            })
            .when_some(m.steward_url(), |d, url| {
                d.child(
                    Btn::new("mp-steward", tr("Open stewarding"), p)
                        .icon(IconName::ExternalLink)
                        .tooltip(tr("Open League Stewarding in your browser"))
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
            })
            .when(!over && !m.leaving && shows_game_button(state), |d| {
                d.child(
                    Btn::new("mp-show-game", tr("Show F1 25"), p)
                        .icon(IconName::Eye)
                        .tooltip(tr("See F1 25's own menus while it starts"))
                        .on_click(cx.listener(|this, _, _, cx| this.room_show_game(cx))),
                )
            })
            .when(!m.leaving && m.careers.again(state).is_some(), |d| {
                d.child(
                    Btn::new("mp-room-again", tr("Create a new room"), p)
                        .icon(IconName::Plus)
                        .disabled(m.careers.preparing.is_some())
                        .on_click(cx.listener(|this, _, window, cx| this.room_again(window, cx))),
                )
            })
            .child(
                Btn::new(
                    "mp-leave",
                    if m.leaving {
                        tr("Leaving…")
                    } else if over {
                        back_word(home)
                    } else {
                        tr("Leave")
                    },
                    p,
                )
                .icon(IconName::LogOut)
                .disabled(m.leaving)
                .on_click(cx.listener(|this, _, _, cx| this.room_leave(cx))),
            );
        let st = room_status(state);
        let status = self.status_card(&st, state, &subtitle, p, cx);
        let career = self.room_career_card(state, p);
        // A career room, and whether it has its career yet.
        let career_room = room
            .as_ref()
            .filter(|r| r.is_career())
            .map(|r| r.career_id.is_some());
        let players: Vec<AnyElement> = state
            .members
            .iter()
            .enumerate()
            .map(|(i, member)| self.member_row(member, &state.content, career_room, i == 0, p, cx))
            .collect();
        let cars = content_check(state).filter(|_| listed).map(|(owns, text)| {
            v_flex()
                .gap(px(8.))
                .child(self.section_head(tr("CARS"), p))
                .child(
                    h_flex()
                        .px(px(16.))
                        .py(px(10.))
                        .gap(px(12.))
                        .items_center()
                        .rounded(px(12.))
                        .bg(p.surface)
                        .child(
                            Icon::new(match owns {
                                Some(true) => IconName::Check,
                                Some(false) => IconName::X,
                                None => IconName::Info,
                            })
                            .size(px(16.))
                            .text_color(match owns {
                                Some(true) => p.success,
                                Some(false) => p.error,
                                None => p.text_muted,
                            }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(font_px(14.))
                                .child(tr("F1 2026 cars")),
                        )
                        .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(text)),
                )
        });
        let ad = self.page_ad(false, self.layout.content_width - 2. * GUTTER, p);
        let main =
            v_flex()
                .flex_1()
                .min_h_0()
                .scroll_y("mp-room")
                .px(px(GUTTER))
                .pt(px(4.))
                .pb(px(24.))
                .gap(px(24.))
                .children(status)
                .children(career)
                .children(cars)
                .when(listed, |d| {
                    d.child(
                        v_flex()
                            .gap(px(8.))
                            .child(self.section_head(
                                trf!("PLAYERS \u{00b7} {count}", count = state.members.len()),
                                p,
                            ))
                            .child(if players.is_empty() {
                                div()
                                    .text_size(font_px(13.))
                                    .text_color(p.text_muted)
                                    .child(tr("Nobody is here yet."))
                                    .into_any_element()
                            } else {
                                v_flex()
                                    .rounded(px(12.))
                                    .bg(p.surface)
                                    .overflow_hidden()
                                    .children(players)
                                    .into_any_element()
                            }),
                    )
                })
                .children(ad);
        v_flex()
            .size_full()
            .child(
                v_flex()
                    .flex_shrink_0()
                    .px(px(GUTTER))
                    .pt(px(8.))
                    .pb(px(16.))
                    .gap(px(4.))
                    .child(
                        h_flex()
                            .gap(px(16.))
                            .items_center()
                            .child(div().flex_1().min_w_0().truncate().display(36.).child(title))
                            .child(actions),
                    )
                    .child(
                        div()
                            .text_size(font_px(14.))
                            .text_color(p.text_muted)
                            .child(subtitle),
                    ),
            )
            .child(
                h_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(main.h_full()),
            )
            .into_any_element()
    }

    pub(super) fn member_row(
        &self,
        m: &MemberState,
        content: &RoomContent,
        career: Option<bool>,
        first: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (word, tone) = content_word(content, m).unwrap_or_else(|| {
            let (word, tone) = member_word(m);
            let career = career.and_then(|created| career_member_word(m, created));
            (career.unwrap_or(word), tone)
        });
        let lost = career.and_then(|_| career_lost_word(m, crate::services::game::now_secs() as u64));
        let word = lost.unwrap_or_else(|| word.to_owned());
        let who = Person::from(m);
        let open = (!m.me).then(|| m.id.clone());
        let add = (!m.me && !self.person_friend(&who)).then(|| {
            let user = m.id.clone();
            let requested = self.social.invites.requested(&m.id);
            div()
                .when(!requested, |d| {
                    d.invisible().group_hover("room-member", |s| s.visible())
                })
                .child(
                    Button::new(SharedString::from(format!("mp-member-add-{}", m.id)))
                        .outline()
                        .xsmall()
                        .icon(if requested {
                            IconName::Check
                        } else {
                            IconName::UserPlus
                        })
                        .label(if requested {
                            tr("Requested")
                        } else {
                            tr("Add friend")
                        })
                        .disabled(requested)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.person_act(
                                user.clone(),
                                crate::features::social::profile::PersonAction::Add,
                                cx,
                            );
                        })),
                )
        });
        h_flex()
            .id(SharedString::from(format!("mp-member-{}", m.id)))
            .group("room-member")
            .px(px(16.))
            .py(px(12.))
            .gap(px(12.))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .on_click(cx.listener(move |this, _, _, cx| this.open_profile(open.clone(), cx)))
            .when(!first, |d| d.border_t_1().border_color(p.border_variant))
            .child(self.person_avatar("mp-member", &who, 32., p, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .child(
                        self.person_name("mp-member", &who, (14., p.text), p, cx)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .when(m.host, |d| d.child(tag(tr("Host"), p)))
                    .when(m.me, |d| d.child(tag(tr("You"), p))),
            )
            .children(add)
            .children(round_trip_ms(m).map(|ms| {
                div()
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(trf!("{ms} ms", ms = ms))
            }))
            .child(
                div()
                    .text_size(font_px(13.))
                    .text_color(match tone {
                        Tone::Good => p.success,
                        Tone::Blocked => p.warning,
                        _ => p.text_muted,
                    })
                    .child(word),
            )
            .into_any_element()
    }
}

struct ProblemButtons {
    reopen: Option<Button>,
    retry_or_leave: Option<Button>,
}

fn reopen_note(p: Palette) -> Div {
    div()
        .text_size(font_px(13.))
        .text_color(p.text_muted)
        .child(tr("F1 25 is open. It restarts for this session."))
}
