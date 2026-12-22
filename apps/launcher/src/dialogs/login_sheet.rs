//! The Log in sheet: logging in with Discord or with email, and what an account gives.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

use crate::shell::Shell;
use crate::shell::account::Account;
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::Palette;
use crate::ui::{Overlay, logo};

/// What an account gives, as the sheet lists it.
fn perks() -> [(IconName, &'static str); 6] {
    [
        (IconName::MessageCircle, tr("Friends & chat")),
        (IconName::Flag, tr("Race rooms")),
        (IconName::Handshake, tr("Co-op careers")),
        (IconName::Trophy, tr("Time Trial boards")),
        (IconName::MessageSquareText, tr("Addon comments")),
        (IconName::UserRound, tr("Your profile")),
    ]
}

impl Shell {
    pub(crate) fn open_login_sheet(&mut self, cx: &mut Context<Self>) {
        if self.signed_in() {
            return;
        }
        self.navigation.popover = None;
        self.navigation.cursor = None;
        self.overlays.login_sheet = true;
        cx.notify();
    }

    pub(crate) fn close_login_sheet(&mut self, cx: &mut Context<Self>) {
        self.overlays.login_sheet = false;
        cx.notify();
    }

    pub(crate) fn login_sheet_overlay(&self, p: Palette, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.overlays.login_sheet || self.signed_in() || self.overlays.email_login.is_some() {
            return None;
        }
        let game_busy = self.game_busy();
        let busy = self.account.busy;
        let discord = h_flex()
            .id("login-sheet-discord")
            .w_full()
            .h(px(44.))
            .gap(px(10.))
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .text_size(font_px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(0xffffff))
            .bg(rgb(crate::ui::discord::BLURPLE))
            .map(|d| {
                if busy || game_busy {
                    d.opacity(0.5)
                } else {
                    d.cursor_pointer()
                        .hover(|s| s.bg(rgb(crate::ui::discord::BLURPLE_HOVER)))
                }
            })
            .child(
                svg()
                    .data(crate::ui::discord::LOGO)
                    .size(px(18.))
                    .text_color(rgb(0xffffff)),
            )
            .child(if busy {
                tr("Waiting for your browser\u{2026}")
            } else {
                tr("Continue with Discord")
            })
            .when(!busy && !game_busy, |d| {
                d.on_click(cx.listener(|this, _, _, cx| Account::sign_in(this, cx)))
            });
        let email = h_flex()
            .id("login-sheet-email")
            .w_full()
            .h(px(44.))
            .gap(px(10.))
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .border_1()
            .border_color(p.border)
            .bg(p.elevated)
            .text_size(font_px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .map(|d| {
                if busy || game_busy {
                    d.opacity(0.5)
                } else {
                    d.cursor_pointer().hover(move |s| s.bg(p.hover))
                }
            })
            .child(
                svg()
                    .data(crate::dialogs::email_login::LOGO)
                    .size(px(16.))
                    .text_color(p.text),
            )
            .child(tr("Continue with email"))
            .when(!busy && !game_busy, |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    this.overlays.login_sheet = false;
                    this.open_email_login(window, cx);
                }))
            });
        let perk = |(icon, label): (IconName, &'static str)| {
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .items_center()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(
                    h_flex()
                        .size(px(28.))
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded(px(7.))
                        .bg(p.accent.opacity(0.14))
                        .child(Icon::new(icon).size(px(15.)).text_color(p.accent_hover)),
                )
                .child(div().truncate().child(label))
        };
        let [a, b, c, d, e, f] = perks();
        let grid = v_flex()
            .w_full()
            .gap(px(10.))
            .pt(px(16.))
            .border_t_1()
            .border_color(p.border_variant)
            .child(h_flex().gap(px(12.)).child(perk(a)).child(perk(b)))
            .child(h_flex().gap(px(12.)).child(perk(c)).child(perk(d)))
            .child(h_flex().gap(px(12.)).child(perk(e)).child(perk(f)));
        let card = v_flex()
            .relative()
            .w(px(440.))
            .max_w_full()
            .items_center()
            .gap(px(14.))
            .px(px(28.))
            .pt(px(30.))
            .pb(px(24.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border_variant)
            .child(
                div().absolute().top(px(10.)).right(px(10.)).child(
                    Button::new("login-sheet-close")
                        .ghost()
                        .tap_sm()
                        .icon(IconName::X)
                        .on_click(cx.listener(|this, _, _, cx| this.close_login_sheet(cx))),
                ),
            )
            .child(logo(52.))
            .child(
                v_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(font_px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(tr("Log in to Swofty Launcher")),
                    )
                    .child(
                        div()
                            .text_size(font_px(13.))
                            .text_color(p.text_muted)
                            .text_center()
                            .child(tr("Add friends, chat, join rooms and comment on addons.")),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(10.))
                    .pt(px(6.))
                    .child(discord)
                    .child(email),
            )
            .when(game_busy, |d| {
                d.child(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .text_size(font_px(12.))
                        .text_color(p.warning)
                        .child(Icon::new(IconName::TriangleAlert).size(px(14.)))
                        .child(tr("Close the game to log in")),
                )
            })
            .child(grid);
        let shell = cx.entity().downgrade();
        Some(
            Overlay::new("login-sheet")
                .below_title_bar()
                .on_dismiss(move |_, cx| {
                    shell.update(cx, |s, cx| s.close_login_sheet(cx)).ok();
                })
                .child(card),
        )
    }
}
