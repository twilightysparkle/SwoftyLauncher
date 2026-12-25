//! The conversation with one friend: its header and actions, the messages grouped by sender and day with "Seen",
//! pending and failed sends, and the composer.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Textarea;
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::social::clock;
use swofty_core::social::{Friend, Message, UserCard};
use swofty_i18n::{tr, trf};

use super::format::{self, Line, Part};
use super::invite::{InviteTo, game_invite_sent, invite_for};
use super::session::now_ms;
use super::state::{Conversation, Pending};
use crate::shell::Shell;
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;

/// The longest message the server takes.
pub(crate) const MAX_BODY: usize = 1000;
/// The counter shows from this many characters.
const COUNTER_FROM: usize = 900;
const HEADER_H: f32 = 64.;
const FACE: f32 = 36.;

impl Shell {
    pub(super) fn conversation_view(
        &mut self,
        friend: &Friend,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = friend.user.id.clone();
        let me = self.social.data.me_id().unwrap_or_default().to_owned();
        let conversation = self
            .social
            .data
            .conversations
            .get(&id)
            .cloned()
            .unwrap_or_default();
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(p.background)
            .child(self.conversation_header(&friend.user, p, cx))
            .child(self.message_list(&friend.user, &conversation, &me, p, cx))
            .child(self.composer(&friend.user, p, cx))
            .enter(
                SharedString::from(format!("conversation-{id}")),
                Enter::FromRight(18.),
            )
    }

    fn conversation_header(
        &self,
        user: &UserCard,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let now = super::session::now_secs();
        let shown = self.games.active;
        let join = user
            .presence
            .as_ref()
            .and_then(|pr| pr.activity.as_ref())
            .and_then(|a| a.room.as_ref())
            .filter(|r| r.joinable)
            .filter(|r| match r.shared_career() {
                true => shown == GameId::F1Manager24 && self.room_code_in(shown).is_none(),
                false => shown == GameId::F1_25 && !self.rooms.in_room(),
            })
            .and_then(|r| Some((r.code.clone()?, r.shared_career())));
        let room = self.room_code_in(shown);
        let invite = invite_for(shown, room.as_deref(), user).map(|to| {
            let sent = self
                .social
                .invites
                .invited(&user.id, &to, std::time::Instant::now());
            (to, sent)
        });
        let failed = invite
            .as_ref()
            .and_then(|(to, _)| self.social.invites.failed(&user.id, to))
            .map(str::to_owned);
        let id = user.id.clone();
        let menu_open = self.social.ui.menu;
        h_flex()
            .flex_shrink_0()
            .h(px(HEADER_H))
            .px(px(20.))
            .gap(px(12.))
            .items_center()
            .border_b_1()
            .border_color(p.border_variant)
            .child(self.social_face_dot(user, 40., p.background, p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .items_baseline()
                            .child(
                                div()
                                    .text_size(font_px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(user.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(font_px(12.))
                                    .text_color(p.text_placeholder)
                                    .child(format!("@{}", user.handle)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .truncate()
                            .child(format::status_line(user, now)),
                    ),
            )
            .children(join.map(|(code, shared)| {
                Button::new("chat-join")
                    .primary()
                    .tap_sm()
                    .icon(IconName::LogIn)
                    .label(tr("Join"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.social_join_room(code.clone(), shared, window, cx);
                    }))
            }))
            .children(failed.map(|why| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(font_px(12.))
                    .text_color(p.warning)
                    .child(why)
            }))
            .children(invite.map(|(to, sent)| {
                let friend = id.clone();
                let (label, tip) = match &to {
                    InviteTo::Room(_) => (tr("Invite to room"), None),
                    InviteTo::Game(game) => (tr("Invite to play"), Some(game_invite_sent(*game))),
                };
                Button::new("chat-invite")
                    .outline()
                    .tap_sm()
                    .icon(if sent { IconName::Check } else { IconName::Send })
                    .label(if sent { tr("Invited") } else { label })
                    .disabled(sent)
                    .when_some(tip.filter(|_| sent), |b, tip| b.tooltip(tip))
                    .on_click(cx.listener(move |this, _, _, cx| match to.clone() {
                        InviteTo::Room(code) => this.invite(friend.clone(), code, cx),
                        InviteTo::Game(game) => this.invite_to_game(friend.clone(), game, cx),
                    }))
            }))
            .child(
                Button::new("chat-profile")
                    .outline()
                    .tap_sm()
                    .icon(IconName::CircleUser)
                    .label(tr("View profile"))
                    .on_click(cx.listener({
                        let id = id.clone();
                        move |this, _, _, cx| this.social_view_profile(&id, cx)
                    })),
            )
            .child(
                div()
                    .relative()
                    .child(
                        Button::new("chat-more")
                            .ghost()
                            .tap_sm()
                            .icon(IconName::Ellipsis)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.social.ui.menu = !this.social.ui.menu;
                                cx.notify();
                            })),
                    )
                    .when(menu_open, |d| d.child(self.friend_menu(user, false, p, cx))),
            )
    }

    pub(super) fn friend_menu(
        &self,
        user: &UserCard,
        up: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = user.id.as_str();
        let item = |key: &'static str, icon: IconName, label: &'static str, danger: bool| {
            h_flex()
                .id(key)
                .w_full()
                .px(px(10.))
                .py(px(7.))
                .gap(px(8.))
                .items_center()
                .rounded(px(5.))
                .cursor_pointer()
                .text_size(font_px(13.))
                .text_color(if danger { p.error } else { p.text })
                .hover(|s| s.bg(p.hover))
                .child(Icon::new(icon).size(px(14.)))
                .child(label)
        };
        let remove = id.to_owned();
        let block = id.to_owned();
        let report = (id.to_owned(), super::friends::display_name(user));
        v_flex()
            .id("friend-menu")
            .absolute()
            .when(up, |d| d.bottom(px(36.)))
            .when(!up, |d| d.top(px(36.)))
            .right_0()
            .w(px(200.))
            .p(px(4.))
            .rounded(px(8.))
            .bg(p.elevated)
            .border_1()
            .border_color(p.border)
            .occlude()
            .child(
                item("menu-remove", IconName::UserMinus, tr("Remove friend"), false)
                    .on_click(cx.listener(move |this, _, _, cx| this.social_remove(&remove, cx))),
            )
            .child(
                item("menu-block", IconName::Ban, tr("Block"), true)
                    .on_click(cx.listener(move |this, _, _, cx| this.social_block(&block, cx))),
            )
            .child(
                item("menu-report", IconName::Flag, tr("Report"), true).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.social.ui.menu = false;
                        this.open_report(
                            super::report::ReportTarget::user(&report.0, &report.1),
                            window,
                            cx,
                        );
                    },
                )),
            )
    }

    fn message_list(
        &self,
        user: &UserCard,
        c: &Conversation,
        me: &str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let offset = clock::offset(super::session::now_secs());
        let lines = format::lines(&c.messages, now_ms(), offset);
        let seen = c.seen(me).map(str::to_owned);
        let mine = self
            .social
            .data
            .me
            .as_ref()
            .map(|m| m.user.clone())
            .unwrap_or_default();
        let id = user.id.clone();
        let older = c.more.then(|| {
            div().flex().justify_center().py(px(8.)).child(
                Button::new("chat-older")
                    .ghost()
                    .tap_sm()
                    .label(if c.loading {
                        tr("Loading…")
                    } else {
                        tr("Load older messages")
                    })
                    .disabled(c.loading)
                    .on_click(cx.listener({
                        let id = id.clone();
                        move |this, _, _, cx| this.social_load_messages(&id, true, cx)
                    })),
            )
        });
        let empty = c.messages.is_empty() && c.pending.is_empty();
        let mut rows: Vec<AnyElement> = Vec::with_capacity(lines.len() + 4);
        for (i, line) in lines.iter().enumerate() {
            match line {
                Line::Day(label) => rows.push(day_separator(label, p).into_any_element()),
                Line::Message { message, first } => {
                    let from = if message.from == me { &mine } else { user };
                    rows.push(
                        self.message_row(i, message, from, *first, p, cx)
                            .into_any_element(),
                    );
                    if seen.as_deref() == Some(message.id.as_str()) && c.pending.is_empty() {
                        rows.push(
                            div()
                                .pl(px(FACE + 12.))
                                .pt(px(2.))
                                .text_size(font_px(11.))
                                .text_color(p.text_placeholder)
                                .child(tr("Seen"))
                                .into_any_element(),
                        );
                    }
                }
            }
        }
        let last_from_me = c.messages.last().is_some_and(|m| m.from == me);
        for (i, pending) in c.pending.iter().enumerate() {
            rows.push(
                self.pending_row(&id, pending, &mine, i == 0 && !last_from_me, p, cx)
                    .into_any_element(),
            );
        }
        div()
            .id("chat-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.social.ui.messages)
            .child(
                v_flex()
                    .px(px(20.))
                    .pt(px(8.))
                    .pb(px(16.))
                    .children(older)
                    .when(empty && c.loaded, |d| {
                        d.child(
                            v_flex()
                                .py(px(48.))
                                .items_center()
                                .gap(px(10.))
                                .child(self.social_face(user, 64., p))
                                .child(
                                    div()
                                        .text_size(font_px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(user.name.clone()),
                                )
                                .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(trf!(
                                    "This is the start of your messages with {name}.",
                                    name = user.name.clone()
                                ))),
                        )
                    })
                    .children(rows),
            )
    }

    fn message_row(
        &self,
        i: usize,
        m: &Message,
        from: &UserCard,
        first: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let body = match m.removed {
            true => div()
                .text_size(font_px(14.))
                .line_height(line_px(20.))
                .italic()
                .text_color(p.text_placeholder)
                .child(tr("Message removed by staff"))
                .into_any_element(),
            false => self.message_body(&format!("msg-{i}"), &m.body, p.text, p, cx),
        };
        let time = format::clock_time(m.at);
        h_flex()
            .id(SharedString::from(format!("msg-row-{i}")))
            .group("msg")
            .w_full()
            .items_start()
            .gap(px(12.))
            .pt(px(if first { 14. } else { 2. }))
            .child(match first {
                true => self.social_face(from, FACE, p).into_any_element(),
                false => div()
                    .w(px(FACE))
                    .flex_shrink_0()
                    .pt(px(3.))
                    .text_size(font_px(10.))
                    .text_color(p.text_placeholder)
                    .invisible()
                    .group_hover("msg", |s| s.visible())
                    .child(time.clone())
                    .into_any_element(),
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .when(first, |d| {
                        d.child(
                            h_flex()
                                .gap(px(8.))
                                .items_baseline()
                                .child(
                                    div()
                                        .text_size(font_px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(super::avatar::accent(from).unwrap_or(p.text))
                                        .child(from.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(font_px(11.))
                                        .text_color(p.text_placeholder)
                                        .child(time),
                                ),
                        )
                    })
                    .child(body),
            )
    }

    fn pending_row(
        &self,
        id: &str,
        pending: &Pending,
        me: &UserCard,
        first: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let body = self.message_body(
            &format!("pending-{}", pending.nonce),
            &pending.body,
            p.text,
            p,
            cx,
        );
        let nonce = pending.nonce.clone();
        let friend = id.to_owned();
        h_flex()
            .w_full()
            .items_start()
            .gap(px(12.))
            .pt(px(if first { 14. } else { 2. }))
            .child(match first {
                true => self.social_face(me, FACE, p).into_any_element(),
                false => div().w(px(FACE)).flex_shrink_0().into_any_element(),
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .when(first, |d| {
                        d.child(
                            div()
                                .text_size(font_px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(super::avatar::accent(me).unwrap_or(p.text))
                                .child(me.name.clone()),
                        )
                    })
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .items_center()
                            .when(pending.failed.is_none(), |d| d.opacity(0.6))
                            .child(div().min_w_0().child(body))
                            .when(pending.failed.is_none(), |d| {
                                d.child(
                                    Icon::new(IconName::LoaderCircle)
                                        .size(px(12.))
                                        .text_color(p.text_placeholder),
                                )
                            }),
                    )
                    .when_some(pending.failed.clone(), |d, why| {
                        d.child(
                            h_flex()
                                .gap(px(6.))
                                .items_center()
                                .text_size(font_px(12.))
                                .text_color(p.error)
                                .child(Icon::new(IconName::CircleAlert).size(px(12.)))
                                .child(tr("Couldn't send"))
                                .child("·")
                                .child(
                                    div()
                                        .id(SharedString::from(format!("retry-{nonce}")))
                                        .cursor_pointer()
                                        .underline()
                                        .child(tr("Retry"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.social_retry(&friend, &nonce, cx)
                                        })),
                                )
                                .child(div().text_color(p.text_placeholder).truncate().child(why)),
                        )
                    }),
            )
    }

    /// A message's text with its links underlined; a click on one asks before leaving the launcher.
    pub(super) fn message_body(
        &self,
        id: &str,
        body: &str,
        color: Hsla,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut ranges = Vec::new();
        let mut links = Vec::new();
        let mut highlights = Vec::new();
        let mut at = 0;
        for part in format::parts(body) {
            match part {
                Part::Text(t) => at += t.len(),
                Part::Link(l) => {
                    let range = at..at + l.len();
                    highlights.push((
                        range.clone(),
                        HighlightStyle {
                            color: Some(p.accent_hover),
                            underline: Some(UnderlineStyle {
                                thickness: px(1.),
                                color: Some(p.accent_hover.opacity(0.6)),
                                wavy: false,
                            }),
                            ..Default::default()
                        },
                    ));
                    ranges.push(range);
                    links.push(l.to_owned());
                    at += l.len();
                }
            }
        }
        let styled = StyledText::new(body.to_owned()).with_highlights(highlights);
        let text = div()
            .text_size(font_px(14.))
            .line_height(line_px(20.))
            .text_color(color)
            .whitespace_normal();
        if ranges.is_empty() {
            return text.child(styled).into_any_element();
        }
        let shell = cx.entity().downgrade();
        text.child(
            InteractiveText::new(SharedString::from(id.to_owned()), styled).on_click(
                ranges,
                move |ix, _, cx| {
                    if let Some(link) = links.get(ix).cloned() {
                        shell
                            .update(cx, |s, cx| {
                                s.social.ui.link = Some(link);
                                cx.notify();
                            })
                            .ok();
                    }
                },
            ),
        )
        .into_any_element()
    }

    fn composer(&self, user: &UserCard, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let allowed = self.social_can_message(&user.id);
        let now = super::session::now_secs();
        let shut = match allowed {
            false => Some(tr("You can only message friends.").to_owned()),
            true => self
                .social
                .muted_now()
                .and_then(|m| format::ends(m.until, now, clock::offset(now)))
                .map(|ends| trf!("You're muted {ends}, so you can't send messages.", ends = ends)),
        };
        let open = shut.is_none();
        let text = self.social.ui.composer.read(cx).value();
        let count = text.chars().count();
        let over = count > MAX_BODY;
        v_flex()
            .flex_shrink_0()
            .px(px(20.))
            .pb(px(16.))
            .gap(px(4.))
            .child(match shut {
                None => h_flex()
                    .w_full()
                    .items_end()
                    .gap(px(8.))
                    .p(px(6.))
                    .rounded(px(8.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border_variant)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Textarea::new(&self.social.ui.composer).appearance(false)),
                    )
                    .child(
                        Button::new("chat-send")
                            .primary()
                            .tap_sm()
                            .icon(IconName::Send)
                            .disabled(text.trim().is_empty() || over)
                            .on_click(cx.listener(|this, _, window, cx| this.social_send(window, cx))),
                    )
                    .into_any_element(),
                Some(line) => div()
                    .w_full()
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border_variant)
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(line)
                    .into_any_element(),
            })
            .when_some(
                self.social
                    .ui
                    .blocked
                    .as_ref()
                    .filter(|b| allowed && b.conversation == user.id)
                    .map(|b| b.message.clone()),
                |d, message| {
                    d.child(
                        h_flex()
                            .gap(px(6.))
                            .items_center()
                            .text_size(font_px(12.))
                            .text_color(p.error)
                            .child(Icon::new(IconName::CircleAlert).size(px(13.)))
                            .child(message),
                    )
                },
            )
            .when(open && count > COUNTER_FROM, |d| {
                d.child(
                    div()
                        .text_size(font_px(11.))
                        .text_color(if over { p.error } else { p.text_placeholder })
                        .child(format!("{count}/{MAX_BODY}")),
                )
            })
    }
}

fn day_separator(label: &str, p: Palette) -> impl IntoElement {
    h_flex()
        .w_full()
        .pt(px(18.))
        .pb(px(2.))
        .gap(px(12.))
        .items_center()
        .child(div().flex_1().h(px(1.)).bg(p.border_variant))
        .child(
            div()
                .text_size(font_px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text_placeholder)
                .child(label.to_owned()),
        )
        .child(div().flex_1().h(px(1.)).bg(p.border_variant))
}
