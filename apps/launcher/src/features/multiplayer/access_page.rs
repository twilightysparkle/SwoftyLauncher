use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_i18n::tr;

use super::manager::Access;
use crate::shell::{Page, Shell};
use crate::ui::discord::INVITE;
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::{Palette, ScrollArea};

impl Shell {
    /// Whether the page the player is on is the one that says they have no access.
    pub(crate) fn access_page_open(&self) -> bool {
        match self.navigation.page {
            Page::Coop => self.coop_denied(),
            Page::Multiplayer if self.games.active == GameId::F1Manager24 => {
                self.manager_access() == Access::Denied
            }
            _ => false,
        }
    }

    /// Shown when the server hasn't granted access to this game's multiplayer rooms.
    pub(super) fn multiplayer_access_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let stacked = self.layout.content_width < f32::from(px(760.));
        let arrow = || {
            div().flex_shrink_0().self_center().child(
                Icon::new(if stacked {
                    IconName::ArrowDown
                } else {
                    IconName::ArrowRight
                })
                .size(px(18.))
                .text_color(p.text_muted),
            )
        };
        let flow = h_flex()
            .w_full()
            .when(stacked, |d| d.flex_col())
            .items_stretch()
            .gap(px(12.))
            .child(plus_one_step(
                tr("Ask an eligible member"),
                tr("Supporter, Supporter+, Addon Creator and eligible staff roles each let you choose one guest."),
                stacked,
                p,
            ))
            .child(arrow())
            .child(plus_one_step(
                tr("They choose you"),
                tr("They run /plusone in the Swofty Discord and select your account."),
                stacked,
                p,
            ))
            .child(arrow())
            .child(plus_one_step(
                tr("Open the Launcher"),
                tr("Sign in with that Discord account after the bot gives you the Plus One role."),
                stacked,
                p,
            ));

        div()
            .size_full()
            .scroll_y("multiplayer-access")
            .child(
                v_flex()
                    .w_full()
                    .min_h_full()
                    .items_center()
                    .justify_center()
                    .gap(px(42.))
                    .px(px(28.))
                    .py(px(40.))
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(px(720.))
                            .items_center()
                            .gap(px(16.))
                            .text_center()
                            .child(
                                div()
                                    .text_size(font_px(34.))
                                    .font_weight(FontWeight::BOLD)
                                    .line_height(line_px(42.))
                                    .text_color(p.text)
                                    .child(tr("Multiplayer is in beta testing")),
                            )
                            .child(div().text_size(font_px(16.)).text_color(p.text_muted).child(tr(
                                "Beta testing access is available to Supporter and Supporter+ members.",
                            )))
                            .child(
                                div()
                                    .text_size(font_px(16.))
                                    .text_color(p.text_muted)
                                    .child(tr("You can also get access as a Plus One.")),
                            )
                            .child(
                                Button::new("multiplayer-access-donate")
                                    .primary()
                                    .h(px(40.))
                                    .px(px(20.))
                                    .icon(IconName::Heart)
                                    .label(tr("Go to Donate"))
                                    .on_click(cx.listener(|this, _, _, cx| this.open_page(Page::Store, cx))),
                            ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(px(if stacked { 430. } else { 900. }))
                            .gap(px(14.))
                            .child(
                                div()
                                    .text_center()
                                    .text_size(font_px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(tr("How Plus One works")),
                            )
                            .child(flow)
                            .child(
                                h_flex().justify_center().child(
                                    Button::new("multiplayer-access-discord")
                                        .ghost()
                                        .icon(IconName::ExternalLink)
                                        .label(tr("Open Swofty Discord"))
                                        .on_click(|_, _, cx| cx.open_url(INVITE)),
                                ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

fn plus_one_step(title: &'static str, body: &'static str, stacked: bool, p: Palette) -> Div {
    v_flex()
        .when(!stacked, |d| d.flex_1())
        .min_w_0()
        .justify_center()
        .gap(px(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .p(px(16.))
        .text_center()
        .child(
            div()
                .text_size(font_px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(title),
        )
        .child(
            div()
                .text_size(font_px(13.))
                .line_height(line_px(19.))
                .text_color(p.text_muted)
                .child(body),
        )
}
