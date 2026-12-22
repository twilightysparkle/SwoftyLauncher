use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::online::server::support::{Kind, format_date, tier_name};
use swofty_i18n::{tr, trf};

use super::StorePage;
use super::parts::*;
use crate::features::time_trial::Load;
use crate::shell::Shell;
use crate::ui::kit::{Btn, DisplayText, Look, surface};
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::{Palette, ScrollArea};
use crate::ui::tokens::space::{GAP, GUTTER};

const SIDE_W: f32 = 372.;
const DONATE_W: f32 = 312.;
const SPLIT_BELOW: f32 = 1400.;

fn perk_row(icon: IconName, text: &'static str, accent: Hsla, color: Hsla) -> Div {
    h_flex()
        .items_start()
        .gap(px(12.))
        .child(
            Icon::new(icon)
                .size(px(18.))
                .mt(px(2.))
                .flex_shrink_0()
                .text_color(accent),
        )
        .child(
            div()
                .min_w_0()
                .text_size(font_px(15.))
                .line_height(line_px(21.))
                .text_color(color)
                .child(text),
        )
}

fn tier_head(
    icon: IconName,
    name: impl Into<SharedString>,
    size: f32,
    color: Hsla,
    current: bool,
    p: Palette,
) -> Div {
    h_flex()
        .gap(px(10.))
        .items_center()
        .child(Icon::new(icon).size(px(size * 0.75)).text_color(color))
        .child(div().display(size).text_color(color).child(name.into()))
        .when(current, |d| {
            d.child(
                div()
                    .ml(px(6.))
                    .text_size(font_px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(hue(GREEN))
                    .child(tr("Your tier")),
            )
        })
        .text_color(p.text)
}

fn price(amount: &'static str, size: f32, color: Hsla, p: Palette) -> Div {
    h_flex()
        .items_end()
        .gap(px(10.))
        .mt(px(14.))
        .child(div().display(size).text_color(color).child(amount))
        .child(
            div()
                .pb(px(size * 0.1))
                .text_size(font_px(15.))
                .text_color(p.text_muted)
                .child(tr("a month")),
        )
}

fn months(typed: &str, per: f64) -> u32 {
    typed
        .trim()
        .trim_start_matches('$')
        .parse::<f64>()
        .map_or(0, |v| (v.max(0.) / per).floor() as u32)
}

impl Shell {
    pub(crate) fn store_page(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (bio, amount, email, payment) = StorePage::inputs(self, window, cx);
        if !self.store_page.bio_synced
            && let Load::Ready(me) = &self.store_page.me
        {
            let text = me.bio.clone().unwrap_or_default();
            bio.update(cx, |s, cx| s.set_value(text, window, cx));
            self.store_page.bio_synced = true;
        }
        let claim = self
            .store_page
            .claim_open
            .then(|| self.store_claim_modal(email, payment, p, cx));
        let listing = self
            .store_page
            .listing_open
            .then(|| self.store_listing_modal(bio, p, cx))
            .flatten();
        let current = match &self.store_page.me {
            Load::Ready(me) if me.active => me.tier.as_deref(),
            _ => None,
        };
        let split = self.layout.content_width < SPLIT_BELOW;
        let plus = self.plus_card(current == Some("supporter_plus"), p, cx);
        let supporter = self.supporter_card_tier(current == Some("supporter"), p, cx);
        let donation = self.store_account(amount, p, cx);
        let tiers =
            if split {
                v_flex()
                    .gap(px(GAP))
                    .child(plus.enter_nth("store-tier-plus", 0, Enter::RISE))
                    .child(
                        h_flex()
                            .items_stretch()
                            .gap(px(GAP))
                            .child(supporter.flex_1().min_w_0().enter_nth(
                                "store-tier-supporter",
                                1,
                                Enter::RISE,
                            ))
                            .child(donation.flex_1().min_w_0().enter_nth(
                                "store-tier-donate",
                                2,
                                Enter::RISE,
                            )),
                    )
                    .into_any_element()
            } else {
                h_flex()
                    .items_stretch()
                    .gap(px(GAP))
                    .child(
                        plus.flex_1()
                            .min_w(px(520.))
                            .enter_nth("store-tier-plus", 0, Enter::RISE),
                    )
                    .child(supporter.w(px(SIDE_W)).flex_shrink_0().enter_nth(
                        "store-tier-supporter",
                        1,
                        Enter::RISE,
                    ))
                    .child(donation.w(px(DONATE_W)).flex_shrink_0().enter_nth(
                        "store-tier-donate",
                        2,
                        Enter::RISE,
                    ))
                    .into_any_element()
            };
        v_flex()
            .relative()
            .size_full()
            .child(
                v_flex().size_full().scroll_y("store-page").child(
                    v_flex()
                        .w_full()
                        .flex_shrink_0()
                        .px(px(GUTTER))
                        .pt(px(GAP))
                        .pb(px(GAP))
                        .gap(px(GAP))
                        .child(tiers)
                        .child(self.store_supporters(p)),
                ),
            )
            .children(claim)
            .children(listing)
            .into_any_element()
    }

    fn plus_card(&self, current: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let white = hue(WHITE);
        let soft = white.opacity(0.9);
        let perks = [
            (IconName::Layers, tr("All of Supporter")),
            (IconName::Rocket, tr("Early access to addons in testing")),
            (IconName::Beaker, tr("Access to private betatesting")),
        ];
        let main = v_flex()
            .flex_1()
            .min_w_0()
            .p(px(32.))
            .child(tier_head(
                IconName::Crown,
                tier_name("supporter_plus"),
                48.,
                white,
                current,
                p,
            ))
            .child(
                h_flex()
                    .items_end()
                    .gap(px(10.))
                    .mt(px(14.))
                    .child(div().display(132.).text_color(white).child("$20"))
                    .child(
                        div()
                            .pb(px(14.))
                            .text_size(font_px(15.))
                            .text_color(white.opacity(0.8))
                            .child(tr("a month")),
                    ),
            )
            .child(
                div()
                    .mt(px(14.))
                    .text_size(font_px(17.))
                    .text_color(white)
                    .child(tr("Play new addons before anyone else")),
            )
            .child(
                v_flex()
                    .mt(px(24.))
                    .gap(px(14.))
                    .children(perks.into_iter().map(|(i, t)| perk_row(i, t, white, soft))),
            )
            .child(div().flex_1().min_h(px(24.)))
            .child(self.subscribe_button(Kind::SupporterPlus, p, cx));
        div()
            .rounded(px(12.))
            .overflow_hidden()
            .bg(linear_gradient(
                120.,
                linear_color_stop(rgb(0xff2d87), 0.),
                linear_color_stop(rgb(PURPLE), 0.75),
            ))
            .flex()
            .flex_row()
            .items_stretch()
            .child(main)
            .children(self.store_previews(p))
    }

    fn supporter_card_tier(&self, current: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let pink = hue(PINK);
        let perks = [
            (IconName::MegaphoneOff, tr("No ads in the launcher")),
            (IconName::Handshake, tr("Multiplayer and Co-op careers")),
            (IconName::KeyRound, tr("Access to #f1-supporter-leaks")),
            (IconName::MessageCircle, tr("The #f1-supporter-general chat")),
            (
                IconName::Link,
                tr("Discord embed links and external emoji permissions"),
            ),
            (IconName::Code, tr("Supporting a free and open-source launcher")),
        ];
        surface(p)
            .flex()
            .flex_col()
            .p(px(28.))
            .child(tier_head(
                IconName::Heart,
                tier_name("supporter"),
                34.,
                pink,
                current,
                p,
            ))
            .child(price("$5", 104., p.text, p))
            .child(
                div()
                    .mt(px(12.))
                    .text_size(font_px(15.))
                    .text_color(p.text_muted)
                    .child(tr("Back the launcher and lose the ads")),
            )
            .child(
                v_flex()
                    .mt(px(24.))
                    .gap(px(14.))
                    .children(perks.into_iter().map(|(i, t)| perk_row(i, t, pink, p.text))),
            )
            .child(div().flex_1().min_h(px(24.)))
            .child(self.subscribe_button(Kind::Supporter, p, cx))
    }

    fn store_account(&self, amount: Entity<InputState>, p: Palette, cx: &mut Context<Self>) -> Div {
        let busy = self.store_page.busy;
        let typed = amount.read(cx).value().to_string();
        let yellow = hue(YELLOW);
        let amount_label = typed.trim().trim_start_matches('$').to_owned();
        let donate = Btn::new(
            "store-onetime",
            if amount_label.is_empty() {
                tr("Donate").to_owned()
            } else {
                trf!("Donate ${amount}", amount = amount_label)
            },
            p,
        )
        .look(Look::Tint(yellow, rgb(0x241a02).into()))
        .height(52.)
        .full_width()
        .disabled(busy)
        .on_click({
            let typed = typed.clone();
            cx.listener(move |this, _, _, cx| {
                StorePage::checkout(this, Kind::OneTime, Some(typed.clone()), cx)
            })
        });
        let email = self.account.session.as_ref().is_some_and(|s| s.is_email());
        let claim = (!email).then(|| {
            Btn::new("store-claim-open", tr("Claim previous donation"), p)
                .icon(IconName::ReceiptText)
                .full_width()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.store_page.claim_open = true;
                    this.store_page.notice = None;
                    cx.notify();
                }))
        });
        let active = matches!(&self.store_page.me, Load::Ready(me) if me.active);
        let status = match &self.store_page.me {
            _ if self.account.session.is_none() => {
                Some(muted(tr("Sign in with Discord to subscribe."), p).text_size(font_px(13.)))
            }
            _ if email => Some(self.store_email_status(p, cx)),
            Load::Ready(me) if me.active => {
                let plus = me.tier.as_deref() == Some("supporter_plus");
                let when = me.expires_at.as_ref().map(format_date).unwrap_or_default();
                Some(
                    v_flex()
                        .gap(px(4.))
                        .child(
                            div()
                                .display(26.)
                                .text_color(hue(if plus { PLUS_NAME } else { PINK }))
                                .child(tier_name(if plus { "supporter_plus" } else { "supporter" })),
                        )
                        .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(trf!(
                            "{months} months left (expires {date})",
                            months = me.months_left.unwrap_or(0),
                            date = when
                        ))),
                )
            }
            _ => None,
        };
        let edit = active.then(|| {
            Btn::new("store-listing-open", tr("Edit your listing"), p)
                .small()
                .icon(IconName::Pencil)
                .full_width()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.store_page.listing_open = true;
                    this.store_page.notice = None;
                    cx.notify();
                }))
        });
        let manage = self.store_page.subscription().is_some().then(|| {
            Btn::new("store-manage-subscription", tr("Manage subscription"), p)
                .small()
                .icon(IconName::CreditCard)
                .full_width()
                .on_click(cx.listener(|this, _, _, cx| StorePage::portal(this, None, cx)))
        });
        let note = self
            .store_page
            .notice
            .as_ref()
            .filter(|_| !self.store_page.claim_open && !self.store_page.listing_open)
            .map(|(ok, text)| notice(*ok, text.clone(), p).text_size(font_px(13.)));
        let buy = |label: &'static str, per: f64, color: Hsla| {
            let n = months(&typed, per);
            h_flex()
                .py(px(11.))
                .gap(px(8.))
                .items_baseline()
                .border_b_1()
                .border_color(p.border)
                .child(div().text_size(font_px(15.)).child(label))
                .child(div().flex_1())
                .child(
                    div()
                        .display(34.)
                        .text_color(if n == 0 { p.text_placeholder } else { color })
                        .child(n.to_string()),
                )
                .child(
                    div()
                        .min_w(px(52.))
                        .text_size(font_px(13.))
                        .text_color(p.text_placeholder)
                        .child(if n == 1 { tr("month") } else { tr("months") }),
                )
        };
        surface(p)
            .flex()
            .flex_col()
            .p(px(28.))
            .child(tier_head(
                IconName::Gift,
                tr("One-time donation"),
                34.,
                yellow,
                false,
                p,
            ))
            .child(
                h_flex()
                    .mt(px(20.))
                    .h(px(92.))
                    .px(px(18.))
                    .items_center()
                    .rounded(px(10.))
                    .bg(p.background)
                    .child(div().display(40.).text_color(yellow).mr(px(8.)).child("$"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .display(60.)
                            .child(Input::new(&amount).appearance(false).text_size(font_px(26.))),
                    ),
            )
            .child(
                div()
                    .mt(px(12.))
                    .text_size(font_px(15.))
                    .text_color(p.text_muted)
                    .child(tr("Converts to whole months of a tier")),
            )
            .child(
                v_flex()
                    .mt(px(12.))
                    .mb(px(18.))
                    .child(buy(tier_name("supporter"), 5., hue(PINK)))
                    .child(buy(tier_name("supporter_plus"), 20., hue(PLUS_NAME))),
            )
            .children(status.map(|s| div().mb(px(12.)).child(s)))
            .child(
                v_flex()
                    .gap(px(8.))
                    .mb(px(12.))
                    .children(edit)
                    .children(manage)
                    .children(note),
            )
            .child(div().flex_1().min_h(px(8.)))
            .child(donate)
            .child(div().mt(px(10.)).children(claim))
    }

    /// An email account's status: Supporter perks are Discord roles, so it offers the Discord log in that also moves
    /// what the account paid.
    fn store_email_status(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let waiting = match &self.store_page.me {
            Load::Ready(me) => me.waiting.as_deref(),
            _ => None,
        };
        let text = match waiting {
            Some(tier) => trf!(
                "You paid for {tier} with this email account. Supporter perks are Discord roles: log in with Discord and your payment moves there.",
                tier = tier_name(tier)
            ),
            None => {
                tr("Supporter perks are Discord roles, so subscribing needs a Discord log in.").to_owned()
            }
        };
        let busy = self.account.busy;
        let white = hsla(0., 0., 1., 1.);
        let button = h_flex()
            .id("store-move-discord")
            .h(px(34.))
            .px(px(14.))
            .gap(px(8.))
            .items_center()
            .rounded(px(8.))
            .bg(rgb(crate::ui::discord::BLURPLE))
            .when(busy, |d| d.opacity(0.6))
            .when(!busy, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(rgb(crate::ui::discord::BLURPLE_HOVER)))
            })
            .text_size(font_px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(white)
            .child(
                svg()
                    .data(crate::ui::discord::LOGO)
                    .size(px(15.))
                    .text_color(white),
            )
            .child(tr("Log in with Discord"))
            .on_click(
                cx.listener(|this, _, _, cx| crate::shell::account::Account::move_to_discord(this, cx)),
            );
        v_flex()
            .items_center()
            .gap(px(8.))
            .child(muted(text, p).text_size(font_px(12.)).text_center())
            .child(button)
    }

    fn subscribe_button(&self, kind: Kind, p: Palette, cx: &mut Context<Self>) -> Btn {
        let plus = kind == Kind::SupporterPlus;
        let busy = self.store_page.busy;
        let signed_in = self.account.session.is_some();
        let email = self.account.session.as_ref().is_some_and(|s| s.is_email());
        let subscribed = self.store_page.subscription().map(|s| s.tier == kind.key());
        let label = match subscribed {
            Some(true) => tr("Manage"),
            Some(false) => tr("Switch"),
            None => match plus {
                true => tr("Subscribe to Supporter+"),
                false => tr("Subscribe to Supporter"),
            },
        };
        Btn::new(
            if plus {
                "store-subscribe-plus"
            } else {
                "store-subscribe"
            },
            label,
            p,
        )
        .look(if plus {
            Look::Tint(hue(WHITE), rgb(0x5a0f9c).into())
        } else {
            Look::Tint(hue(PINK), rgb(0x22060f).into())
        })
        .height(52.)
        .full_width()
        .disabled(busy)
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(own) = subscribed {
                StorePage::portal(this, (!own).then_some(kind), cx);
            } else if email {
                this.store_page.notice = Some((
                    false,
                    tr("Supporter perks are Discord roles, so subscribing needs a Discord log in.")
                        .to_owned(),
                ));
                cx.notify();
            } else if signed_in {
                StorePage::checkout(this, kind, None, cx);
            } else {
                this.store_page.notice = Some((false, tr("Sign in with Discord to subscribe.").to_owned()));
                cx.notify();
            }
        }))
    }
}
