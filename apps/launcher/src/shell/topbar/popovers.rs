use crate::ui::scale::{Hit, fixed, px};
use crate::ui::theme::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

use super::social_notices::{NoticeTab, now_secs};
use super::{BAR_HEIGHT, Popover, presence_dot};
use crate::shell::{Page, Shell};
use crate::ui::Segmented;
use gpui_kit::component::tooltip::Tooltip;
use swofty_core::game::GameId;
use swofty_core::social::Status;

impl Shell {
    pub(in crate::shell) fn popover_layer(
        &self,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let which = self.navigation.popover?;
        let panel = match which {
            Popover::Notices => self.notices_panel(p, window, cx),
            Popover::Account => self.account_panel(p, cx),
        };
        let panel = match which {
            Popover::Notices => div().absolute().top(fixed(BAR_HEIGHT)).right(px(8.)),
            Popover::Account => div()
                .absolute()
                .top(fixed(BAR_HEIGHT / 2. + 22. + 6.))
                .right(fixed(
                    super::fit::ACCOUNT_MARGIN + super::bar::window_controls_width(window),
                )),
        }
        .child(panel);
        let panel = if cx.reduce_motion() {
            panel.into_any_element()
        } else {
            panel
                .with_animation(
                    ("topbar-popover", usize::from(which == Popover::Notices)),
                    Animation::new(std::time::Duration::from_millis(140)).with_easing(ease_out_quint()),
                    |el, t| el.opacity(0.7 + 0.3 * t),
                )
                .into_any_element()
        };
        Some(
            div()
                .id("popover-layer")
                .absolute()
                .inset_0()
                .occlude()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.navigation.popover = None;
                    cx.notify();
                }))
                .child(panel)
                .into_any_element(),
        )
    }

    pub(super) fn panel(&self, p: Palette) -> Stateful<Div> {
        v_flex()
            .id("popover-panel")
            .w(px(340.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.border)
            .bg(p.elevated)
            .overflow_hidden()
            .on_click(|_, _, cx| cx.stop_propagation())
    }

    pub(super) fn account_panel(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let name = self.account.display_name().unwrap_or_default();
        let status = self.social.my_status();
        let header = h_flex()
            .h(px(52.))
            .px(px(8.))
            .gap(px(10.))
            .items_center()
            .child(
                self.my_face(&name, 36., p).child(
                    presence_dot(status, 11., p.elevated, p)
                        .absolute()
                        .right(px(-2.))
                        .bottom(px(-2.)),
                ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone()),
                    )
                    .children(self.social.my_handle().map(|h| {
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(p.text_muted)
                            .child(format!("@{h}"))
                    })),
            );
        let row = |id: SharedString| {
            h_flex()
                .id(id)
                .h(px(36.))
                .px(px(8.))
                .gap(px(10.))
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(13.))
                .hover(move |s| s.bg(p.hover))
        };
        let action = |id: &'static str, icon: IconName, label: &'static str| {
            row(id.into())
                .child(Icon::new(icon).size(px(16.)).text_color(p.text_muted))
                .child(label)
        };
        let rule = || div().h(px(1.)).mx(px(-8.)).my(px(8.)).bg(p.border_variant);
        let statuses = [
            (Status::Online, tr("Online")),
            (Status::Away, tr("Away")),
            (Status::Dnd, tr("Do not disturb")),
            (Status::Invisible, tr("Invisible")),
        ];
        let status_rows = statuses.into_iter().map(|(choice, label)| {
            let chosen = choice == status;
            row(SharedString::from(format!("status-{label}")))
                .child(div().w(px(16.)).flex().justify_center().child(presence_dot(
                    choice,
                    8.,
                    transparent_black(),
                    p,
                )))
                .child(div().flex_1().child(label))
                .when(chosen, |d| {
                    d.child(
                        Icon::new(IconName::Check)
                            .size(px(15.))
                            .text_color(p.accent_hover),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.social_pick_status(choice, cx);
                }))
        });
        let game_busy = self.game_busy();
        let banner = self.social.data.me.as_ref().map(|me| {
            self.banner_fill(
                &crate::features::social::profile::Banner::of(&me.user, p),
                None,
                p,
            )
            .h(px(44.))
            .mb(px(4.))
            .rounded(px(6.))
        });
        self.panel(p)
            .w(px(260.))
            .p(px(8.))
            .children(banner)
            .child(header)
            .child(rule())
            .children(status_rows)
            .child(rule())
            .child(
                action("account-view-profile", IconName::UserRound, tr("View profile"))
                    .on_click(cx.listener(|this, _, _, cx| this.open_own_profile(false, cx))),
            )
            .child(
                action("account-edit-profile", IconName::UserPen, tr("Edit profile"))
                    .on_click(cx.listener(|this, _, _, cx| this.open_own_profile(true, cx))),
            )
            .child(
                action("account-settings", IconName::Settings, tr("Settings")).on_click(cx.listener(
                    |this, _, _window, cx| {
                        this.navigation.popover = None;
                        this.settings.category = crate::features::settings::Category::General(
                            crate::features::settings::General::Account,
                        );
                        this.open_page(Page::Settings, cx);
                    },
                )),
            )
            .child(
                action("mp-logout", IconName::LogOut, tr("Log out"))
                    .when(game_busy || self.account.busy, |d| d.opacity(0.5))
                    .when(game_busy, |d| {
                        d.tooltip(|window, cx| {
                            Tooltip::new(tr("Close the game to sign in or out")).build(window, cx)
                        })
                    })
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.navigation.popover = None;
                        crate::shell::account::Account::sign_out(this, cx);
                    })),
            )
            .into_any_element()
    }

    pub(super) fn notices_panel(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.navigation.notice_tab;
        let social = if self.signed_in() {
            self.social.notifications()
        } else {
            Vec::new()
        };
        let now = now_secs();
        let mut rows: Vec<(i64, AnyElement)> = Vec::new();
        if tab != NoticeTab::Launcher {
            for n in &social {
                if let Some(row) = self.social_notice_row(n, p, cx) {
                    rows.push(((now - n.at).max(0), row));
                }
            }
        }
        if tab != NoticeTab::Social {
            for (i, n) in self.notices().into_iter().enumerate() {
                rows.push((-1, self.status_row(i, n, p, cx)));
            }
            let history: Vec<crate::shell::notices::Entry> =
                cx.global::<crate::shell::notices::Notices>().entries().to_vec();
            for e in &history {
                rows.push((e.at.elapsed().as_secs() as i64, self.history_row(e, p)));
            }
        }
        rows.sort_by_key(|(age, _)| *age);
        let unread =
            social.iter().any(|n| !n.read) || cx.global::<crate::shell::notices::Notices>().unread() > 0;
        let body: Vec<AnyElement> = if rows.is_empty() {
            vec![
                v_flex()
                    .items_center()
                    .gap(px(8.))
                    .py(px(34.))
                    .child(
                        Icon::new(IconName::Bell)
                            .size(px(22.))
                            .text_color(p.text_placeholder),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(p.text_muted)
                            .child(match tab {
                                NoticeTab::Social => tr("Nothing from your friends yet"),
                                _ => tr("No notifications"),
                            }),
                    )
                    .into_any_element(),
            ]
        } else {
            rows.into_iter().map(|(_, row)| row).collect()
        };
        let shell = cx.entity().downgrade();
        let pick = move |which: NoticeTab| {
            let shell = shell.clone();
            move |_: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |s, cx| {
                        s.navigation.notice_tab = which;
                        cx.notify();
                    })
                    .ok();
            }
        };
        let filter = Segmented::new("notice-tabs", p)
            .item(tr("All"), tab == NoticeTab::All, pick(NoticeTab::All))
            .item(tr("Social"), tab == NoticeTab::Social, pick(NoticeTab::Social))
            .item(
                tr("Launcher"),
                tab == NoticeTab::Launcher,
                pick(NoticeTab::Launcher),
            );
        let has_history = !cx.global::<crate::shell::notices::Notices>().entries().is_empty();
        self.panel(p)
            .w(px(380.))
            .child(
                v_flex()
                    .gap(px(10.))
                    .px(px(14.))
                    .pt(px(12.))
                    .pb(px(10.))
                    .border_b_1()
                    .border_color(p.border_variant)
                    .child(
                        h_flex()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("Notifications")),
                            )
                            .when(unread, |d| {
                                d.child(
                                    Button::new("notices-read")
                                        .ghost()
                                        .tap_sm()
                                        .label(tr("Mark all read"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.social.mark_all_read(cx);
                                            cx.update_global(|n: &mut crate::shell::notices::Notices, _| {
                                                n.mark_read()
                                            });
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(
                                Button::new("clear-notices")
                                    .ghost()
                                    .tap_sm()
                                    .label(tr("Clear all"))
                                    .disabled(!has_history && social.is_empty())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.social.clear_notifications();
                                        cx.update_global(|n: &mut crate::shell::notices::Notices, _| {
                                            n.clear()
                                        });
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(filter),
            )
            .child(
                v_flex()
                    .id("notice-history-scroll")
                    .max_h(
                        (window.viewport_size().height - fixed(BAR_HEIGHT) - px(110.))
                            .max(px(0.))
                            .min(px(420.)),
                    )
                    .overflow_y_scroll()
                    .children(body),
            )
            .into_any_element()
    }

    fn status_row(&self, i: usize, n: super::Notice, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let to = n.to;
        h_flex()
            .id(SharedString::from(format!("notice-{i}")))
            .flex_shrink_0()
            .gap(px(12.))
            .px(px(14.))
            .py(px(12.))
            .items_start()
            .border_b_1()
            .border_color(p.border_variant)
            .when(to.is_some(), |d| d.cursor_pointer().hover(move |s| s.bg(p.hover)))
            .child(
                div().pt(px(1.)).child(
                    Icon::new(n.icon)
                        .size(px(18.))
                        .text_color(p.accent)
                        .flex_shrink_0(),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .child(n.text),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(super::NoticeTo::Updates(game)) = to {
                    this.navigation.popover = None;
                    this.open_game_updates(game, window, cx);
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    pub(super) fn history_row(&self, e: &crate::shell::notices::Entry, p: Palette) -> AnyElement {
        use crate::shell::notices::Kind;
        let (icon, tone) = match e.note.kind {
            Kind::Info => (IconName::Info, p.accent),
            Kind::Success => (IconName::CircleCheck, p.success),
            Kind::Warning => (IconName::TriangleAlert, p.warning),
            Kind::Error => (IconName::CircleX, p.error),
        };
        let action = e.note.action.clone();
        let time = div()
            .text_size(px(11.))
            .text_color(p.text_placeholder)
            .flex_shrink_0()
            .child(crate::ui::format::ago(e.at.elapsed().as_secs_f64()));
        let (head, body) = match e.note.title.clone() {
            Some(title) => (title, Some(e.note.message.clone())),
            None => (e.note.message.clone(), None),
        };
        h_flex()
            .id(SharedString::from(format!("history-{}", e.id)))
            .flex_shrink_0()
            .gap(px(12.))
            .px(px(14.))
            .py(px(12.))
            .items_start()
            .border_b_1()
            .border_color(p.border_variant)
            .child(
                div()
                    .pt(px(1.))
                    .child(Icon::new(icon).size(px(18.)).text_color(tone).flex_shrink_0()),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_start()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .font_weight(if body.is_some() {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .child(head),
                            )
                            .child(time),
                    )
                    .children(body.map(|m| {
                        div()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(p.text_muted)
                            .child(m)
                    }))
                    .children(action.map(|(label, run)| {
                        h_flex().pt(px(6.)).child(
                            Button::new(SharedString::from(format!("history-action-{}", e.id)))
                                .primary()
                                .tap_sm()
                                .label(label)
                                .on_click(move |_, window, cx| run(window, cx)),
                        )
                    })),
            )
            .into_any_element()
    }

    pub(in crate::shell) fn popup_layer(&mut self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.navigation.popover == Some(Popover::Notices) {
            return None;
        }
        let now = std::time::Instant::now();
        let notices = cx.global::<crate::shell::notices::Notices>();
        let toasts: Vec<crate::shell::notices::ToastEntry> =
            notices.toasts(now).into_iter().cloned().collect();
        let popups: Vec<crate::shell::notices::Entry> = notices
            .popups(now)
            .into_iter()
            .take(crate::shell::notices::POPUPS_SHOWN)
            .cloned()
            .collect();
        if popups.is_empty() && toasts.is_empty() {
            return None;
        }
        let next_expiry = popups
            .iter()
            .filter(|e| !e.note.sticky)
            .map(|e| (e.at + crate::shell::notices::POPUP_FOR).saturating_duration_since(now))
            .chain(toasts.iter().map(|t| t.ends().saturating_duration_since(now)))
            .min();
        if let Some(delay) = next_expiry.filter(|_| !self.popup_timer) {
            self.popup_timer = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(delay.min(std::time::Duration::from_millis(1200)))
                    .await;
                this.update(cx, |s, cx| {
                    s.popup_timer = false;
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        let toast_cards: Vec<AnyElement> = toasts
            .iter()
            .rev()
            .map(|t| self.toast_card(t, now, p, cx))
            .collect();
        let beside_chat = if self.room_chat_beside() {
            crate::features::social::room_chat::WIDTH
        } else {
            0.
        };
        let toast_stack = (!toast_cards.is_empty()).then(|| {
            v_flex()
                .id("toasts")
                .absolute()
                .bottom(px(crate::shell::play_bar::HEIGHT + 16.))
                .right(px(16. + beside_chat))
                .w(px(360.))
                .gap(px(6.))
                .children(toast_cards)
        });
        let notice_stack = (!popups.is_empty()).then(|| {
            v_flex()
                .id("popups")
                .absolute()
                .top(fixed(
                    BAR_HEIGHT
                        + 6.
                        + if self.dock.notch_beside {
                            crate::shell::download_dock::NOTCH_HEIGHT + 6.
                        } else {
                            0.
                        },
                ))
                .right(px(8.))
                .w(px(360.))
                .gap(px(6.))
                .children(popups.iter().map(|e| {
                    let id = e.id;
                    div()
                        .id(SharedString::from(format!("popup-{id}")))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.elevated)
                        .overflow_hidden()
                        .cursor_pointer()
                        .occlude()
                        .child(self.history_row(e, p))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.update_global(|n: &mut crate::shell::notices::Notices, _| n.dismiss_popup(id));
                            cx.notify();
                        }))
                }))
        });
        Some(
            div()
                .absolute()
                .inset_0()
                .children(notice_stack)
                .children(toast_stack)
                .into_any_element(),
        )
    }

    /// Whether the room page is open with its chat on screen at the right, which the toasts keep clear of.
    fn room_chat_beside(&self) -> bool {
        let page = self.navigation.page;
        let manager_room = page == Page::Multiplayer && self.games.active == GameId::F1Manager24;
        let in_room = match manager_room {
            true => self.room_chat_available(),
            false => matches!(page, Page::Multiplayer | Page::Coop) && self.room_on(page),
        };
        in_room && self.room_chat_visible()
    }

    /// A toast card: the sender's picture, title, two lines of body, its buttons, a close button and the line
    /// counting down to when it goes.
    fn toast_card(
        &self,
        t: &crate::shell::notices::ToastEntry,
        now: std::time::Instant,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = t.id;
        let toast = &t.toast;
        let face_id = toast.avatar.clone().unwrap_or_else(|| toast.title.to_string());
        let close = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            cx.update_global(|n: &mut crate::shell::notices::Notices, _| n.dismiss_toast(id));
            cx.refresh_windows();
        };
        let buttons: Vec<AnyElement> = toast
            .actions
            .iter()
            .enumerate()
            .map(|(i, (label, run))| {
                let run = run.clone();
                let button = Button::new(SharedString::from(format!("toast-{id}-{i}")))
                    .h(px(28.))
                    .px(px(12.))
                    .label(label.clone());
                let button = if i == 0 {
                    button.primary()
                } else {
                    button.outline().border_color(p.border)
                };
                button
                    .on_click(move |_, window, cx| {
                        run(window, cx);
                        cx.update_global(|n: &mut crate::shell::notices::Notices, _| n.dismiss_toast(id));
                        cx.refresh_windows();
                    })
                    .into_any_element()
            })
            .collect();
        let total = toast.timeout.as_secs_f32().max(0.1);
        let left = t.ends().saturating_duration_since(now).as_secs_f32() / total;
        let line = div().absolute().left_0().bottom_0().h(px(2.)).bg(p.accent);
        let line = if cx.reduce_motion() {
            line.w(relative(left)).into_any_element()
        } else {
            line.w(relative(left))
                .with_animation(
                    ("toast-left", id as usize),
                    Animation::new(t.ends().saturating_duration_since(now)),
                    move |el, step| el.w(relative(left * (1. - step))),
                )
                .into_any_element()
        };
        div()
            .id(SharedString::from(format!("toast-{id}")))
            .relative()
            .rounded(px(10.))
            .border_1()
            .border_color(p.border)
            .bg(p.elevated)
            .overflow_hidden()
            .occlude()
            .child(
                h_flex()
                    .items_start()
                    .gap(px(12.))
                    .pl(px(14.))
                    .pr(px(8.))
                    .pt(px(12.))
                    .pb(px(14.))
                    .child(
                        div()
                            .relative()
                            .flex_shrink_0()
                            .child(crate::ui::face(None, &face_id, &toast.title, 36., p))
                            .child(
                                div()
                                    .absolute()
                                    .right(px(-4.))
                                    .bottom(px(-4.))
                                    .size(px(18.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .border_2()
                                    .border_color(p.elevated)
                                    .bg(p.accent)
                                    .child(
                                        Icon::new(toast.kind.icon()).size(px(10.)).text_color(p.on_accent),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(toast.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(p.text_muted)
                                    .line_clamp(2)
                                    .child(toast.body.clone()),
                            )
                            .when(!buttons.is_empty(), |d| {
                                d.child(h_flex().pt(px(8.)).gap(px(6.)).children(buttons))
                            }),
                    )
                    .child(
                        Button::new(SharedString::from(format!("toast-close-{id}")))
                            .ghost()
                            .tap_sm()
                            .icon(IconName::X)
                            .on_click(close),
                    ),
            )
            .child(line)
            .into_any_element()
    }
}
