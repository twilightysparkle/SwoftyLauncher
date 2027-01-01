//! The Add friend dialog — a username box with live search and Add on each match — and the "Leave the launcher?"
//! question a link in a message asks first.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::social::UserCard;
use swofty_core::social::client::Target;
use swofty_i18n::tr;

use crate::shell::Shell;
use crate::ui::Overlay;
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::{Palette, SCROLLBAR_GAP, ScrollArea, palette};

const WIDTH: f32 = 500.;

/// What the row of a search match offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Offer {
    Add,
    Requested,
    Friends,
    /// They asked you first: adding accepts.
    Accept,
}

impl Shell {
    pub(crate) fn social_overlay(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = palette(cx);
        if let Some(link) = self.social.ui.link.clone() {
            return Some(self.leave_dialog(link, p, cx).into_any_element());
        }
        self.social
            .ui
            .add_open
            .then(|| self.add_friend_dialog(p, cx).into_any_element())
    }

    /// What `user`'s row offers, from the friend list and the requests.
    pub(crate) fn social_offer(&self, user: &UserCard) -> Offer {
        let d = &self.social.data;
        if d.is_friend(&user.id) {
            Offer::Friends
        } else if d.incoming.iter().any(|r| r.user.id == user.id) {
            Offer::Accept
        } else if self.social.ui.add_requested.contains(&user.id)
            || d.outgoing.iter().any(|r| r.user.id == user.id)
        {
            Offer::Requested
        } else {
            Offer::Add
        }
    }

    fn add_friend_dialog(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let ui = &self.social.ui;
        let typed = ui.add_searched.clone();
        let results: Vec<UserCard> = ui
            .add_results
            .iter()
            .filter(|u| Some(u.id.as_str()) != self.social.data.me_id())
            .cloned()
            .collect();
        let searching = typed.chars().count() >= 2 || !results.is_empty();
        let hint = match (ui.add_busy, results.is_empty()) {
            (true, true) => Some(tr("Searching…")),
            (false, true) => Some(tr("Nobody matches that.")),
            _ => None,
        };
        let shell = cx.entity().downgrade();
        let card = v_flex()
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    this.social.ui.add_open = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .w(px(WIDTH))
            .max_w_full()
            .gap(px(14.))
            .p(px(24.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border_variant)
            .child(
                h_flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        Icon::new(IconName::UserPlus)
                            .size(px(18.))
                            .text_color(p.accent_hover),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(font_px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("Add friend")),
                    )
                    .child(
                        Button::new("add-friend-close")
                            .ghost()
                            .tap_sm()
                            .icon(IconName::X)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.social.ui.add_open = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(tr(
                "Search by username. Press Enter to send a request to an exact username.",
            )))
            .child(Input::new(&ui.add).prefix(div().text_color(p.text_placeholder).child("@")))
            .when_some(ui.add_error.clone(), |d, e| {
                d.child(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .text_size(font_px(13.))
                        .text_color(p.error)
                        .child(Icon::new(IconName::CircleAlert).size(px(14.)))
                        .child(e),
                )
            })
            .child(
                v_flex()
                    .max_h(px(360.))
                    .scroll_in_frame("add-friend-results")
                    .pr(px(SCROLLBAR_GAP))
                    .when(searching, |d| {
                        d.children(
                            results
                                .iter()
                                .enumerate()
                                .map(|(i, u)| self.match_row(i, u, p, cx)),
                        )
                        .when_some(hint, |d, hint| {
                            d.child(
                                div()
                                    .py(px(10.))
                                    .text_size(font_px(13.))
                                    .text_color(p.text_placeholder)
                                    .child(hint),
                            )
                        })
                    })
                    .when(!searching, |d| {
                        d.child(self.recent_section("add-recent", super::recent::LIMIT as usize, p, cx))
                    }),
            );
        Overlay::new("add-friend-overlay")
            .below_title_bar()
            .on_dismiss(move |_, cx| {
                shell
                    .update(cx, |s, cx| {
                        s.social.ui.add_open = false;
                        cx.notify();
                    })
                    .ok();
            })
            .child(card)
    }

    fn match_row(
        &self,
        i: usize,
        u: &UserCard,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let offer = self.social_offer(u);
        h_flex()
            .py(px(8.))
            .gap(px(12.))
            .items_center()
            .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
            .child(self.social_face(u, 32., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(font_px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(u.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .child(format!("@{}", u.handle)),
                    ),
            )
            .child(self.social_offer_button(format!("add-match-{i}"), u, offer, cx))
    }

    /// The button on someone's row: Add friend, Accept their request, or a disabled Requested or Friends.
    pub(crate) fn social_offer_button(
        &self,
        key: String,
        u: &UserCard,
        offer: Offer,
        cx: &mut Context<Self>,
    ) -> Button {
        let id = u.id.clone();
        let request = self
            .social
            .data
            .incoming
            .iter()
            .find(|r| r.user.id == u.id)
            .map(|r| r.id.clone());
        let (label, icon, enabled) = match offer {
            Offer::Add => (tr("Add friend"), IconName::UserPlus, true),
            Offer::Accept => (tr("Accept"), IconName::Check, true),
            Offer::Requested => (tr("Requested"), IconName::Check, false),
            Offer::Friends => (tr("Friends"), IconName::Users, false),
        };
        Button::new(SharedString::from(key))
            .when_else(enabled, |b| b.primary(), |b| b.outline())
            .tap_sm()
            .icon(icon)
            .label(label)
            .disabled(!enabled)
            .on_click(cx.listener(move |this, _, _, cx| match &request {
                Some(r) => this.social.accept_request(r, cx),
                None => this.social_request(Target::Id(&id), cx),
            }))
    }

    fn leave_dialog(&self, link: String, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shell = cx.entity().downgrade();
        let open = link.clone();
        Overlay::new("leave-launcher-overlay")
            .below_title_bar()
            .on_dismiss(move |_, cx| {
                shell
                    .update(cx, |s, cx| {
                        s.social.ui.link = None;
                        cx.notify();
                    })
                    .ok();
            })
            .child(
                v_flex()
                    .w(px(420.))
                    .max_w_full()
                    .gap(px(12.))
                    .p(px(24.))
                    .rounded(px(12.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border_variant)
                    .child(
                        div()
                            .text_size(font_px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("Leave the launcher?")),
                    )
                    .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(tr(
                        "This link opens in your browser. Only open links from people you trust.",
                    )))
                    .child(
                        div()
                            .p(px(10.))
                            .rounded(px(6.))
                            .bg(p.background)
                            .text_size(font_px(12.))
                            .text_color(p.text)
                            .child(link),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(
                                Button::new("leave-cancel")
                                    .outline()
                                    .label(tr("Cancel"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.social.ui.link = None;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("leave-open")
                                    .primary()
                                    .icon(IconName::ExternalLink)
                                    .label(tr("Open link"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.social.ui.link = None;
                                        cx.open_url(&open);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }
}
