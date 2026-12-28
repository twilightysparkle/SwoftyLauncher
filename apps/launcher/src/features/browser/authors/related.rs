//! The publisher sections on an addon's page: who made it, and more from them.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::publishers::{self};
use swofty_core::catalog::{Addon, Publisher};
use swofty_i18n::{tr, trf, trn};

use super::{MORE_INSTALLED, MORE_SHOWN, Ring, View, stats_line, text_link};
use crate::features::browser::tiles::box_head;
use crate::features::browser::*;
use crate::shell::Shell;
use crate::ui::format;
use crate::ui::kit::{DisplayText, surface};
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{label, tag};

/// The portal's publishers section of the addon `id`.
fn publishers_url(id: &str) -> String {
    format!("https://launcher.swofty.net/publish/#addon/{id}/publishers")
}

impl Shell {
    pub(in crate::features::browser) fn published_by(
        &self,
        a: &Addon,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if a.shared() {
            return Some(self.published_by_several(a, &a.everyone(), p, cx));
        }
        let owner = a.owner()?;
        let creator = self.browser.creator(&owner.id);
        let bio = creator
            .as_ref()
            .and_then(|c| c.bio.lines().find(|l| !l.trim().is_empty()))
            .map(str::to_owned);
        let target = owner.id.clone();
        Some(
            surface(p)
                .px(px(24.))
                .py(px(22.))
                .child(box_head(
                    tr("Published by"),
                    Some(
                        text_link("browser-publisher-profile".into(), tr("View profile"), p)
                            .text_color(p.tab_discover)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.browse(View::Author(target.clone()), cx)
                            }))
                            .into_any_element(),
                    ),
                ))
                .child(
                    h_flex()
                        .pt(px(16.))
                        .gap(px(16.))
                        .items_center()
                        .child(self.publisher_avatar(&owner.id, &owner.name, owner.avatar.as_deref(), 64., p))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(4.))
                                .child(
                                    self.author_link(
                                        "browser-publisher".into(),
                                        &owner.id,
                                        &owner.name,
                                        30.,
                                        p,
                                        cx,
                                    )
                                    .display(30.),
                                )
                                .when_some(creator.as_ref(), |d, c| {
                                    d.child(stats_line(c.addons, c.downloads, c.stars, p))
                                }),
                        ),
                )
                .when_some(bio, |d, bio| {
                    d.child(
                        div()
                            .pt(px(14.))
                            .text_size(font_px(15.))
                            .line_height(line_px(23.))
                            .text_color(p.text_muted)
                            .line_clamp(3)
                            .text_ellipsis()
                            .child(bio),
                    )
                })
                .children(self.manage_publishers(a)),
        )
    }

    fn published_by_several(
        &self,
        a: &Addon,
        everyone: &[&Publisher],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let ids: Vec<&str> = everyone.iter().map(|who| who.id.as_str()).collect();
        let creators = self.browser.creators_of(&ids);
        let rows: Vec<AnyElement> = everyone
            .iter()
            .zip(creators)
            .map(|(who, creator)| {
                h_flex()
                    .gap(px(14.))
                    .items_center()
                    .child(self.publisher_avatar(&who.id, &who.name, who.avatar.as_deref(), 44., p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                self.author_link(
                                    format!("browser-publisher-{}", who.id),
                                    &who.id,
                                    &who.name,
                                    22.,
                                    p,
                                    cx,
                                )
                                .display(22.),
                            )
                            .when_some(creator.as_ref(), |d, c| {
                                d.child(stats_line(c.addons, c.downloads, c.stars, p))
                            }),
                    )
                    .into_any_element()
            })
            .collect();
        surface(p)
            .px(px(24.))
            .py(px(22.))
            .child(box_head(tr("Published by"), None))
            .child(v_flex().pt(px(16.)).gap(px(14.)).children(rows))
            .children(self.manage_publishers(a))
    }

    /// The way to the portal's publishers section, on an addon the player publishes.
    fn manage_publishers(&self, a: &Addon) -> Option<Div> {
        let me = self.comment_me()?;
        a.published_by(&me).then(|| {
            let url = publishers_url(&a.id);
            h_flex().pt(px(14.)).child(
                Button::new("browser-manage-publishers")
                    .link()
                    .tap_sm()
                    .icon(IconName::ExternalLink)
                    .label(tr("Manage publishers"))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
        })
    }

    pub(super) fn compact_card(&self, a: &Addon, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let target = a.id.clone();
        h_flex()
            .id(SharedString::from(format!("browser-more-{}", a.id)))
            .w_full()
            .px(px(12.))
            .py(px(11.))
            .gap(px(14.))
            .items_center()
            .rounded(px(10.))
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .child(self.catalog_icon(a, 48., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().display_bold(22.).truncate().child(a.name.clone()))
                    .child(
                        div()
                            .text_size(font_px(14.))
                            .text_color(p.text_placeholder)
                            .truncate()
                            .child(a.summary.clone()),
                    ),
            )
            .child(
                v_flex()
                    .flex_shrink_0()
                    .items_end()
                    .gap(px(2.))
                    .text_size(font_px(13.5))
                    .text_color(p.text_muted)
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .items_center()
                            .when(self.browser.stars.has(&a.id), |d| d.text_color(p.warning))
                            .child(
                                Icon::new(IconName::Star)
                                    .size(px(14.))
                                    .text_color(p.text_placeholder),
                            )
                            .child(format::compact(self.browser.stars_of(a))),
                    )
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .items_center()
                            .child(
                                Icon::new(IconName::Download)
                                    .size(px(14.))
                                    .text_color(p.text_placeholder),
                            )
                            .child(format::compact(a.downloads)),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open_details(&target, window, cx)))
            .into_any_element()
    }

    pub(in crate::features::browser) fn more_from(
        &self,
        a: &Addon,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let owner = a.owner()?;
        let others = publishers::more_from(&self.browser.addons, a, MORE_SHOWN);
        if others.is_empty() {
            return None;
        }
        let several = a.shared();
        let title = if several {
            tr("More from these publishers").to_owned()
        } else {
            trf!("More from {name}", name = owner.name)
        };
        let see_all = (!several).then(|| {
            let target = owner.id.clone();
            text_link("browser-more-all".into(), tr("See all"), p)
                .text_color(p.tab_discover)
                .on_click(cx.listener(move |this, _, _, cx| this.browse(View::Author(target.clone()), cx)))
                .into_any_element()
        });
        Some(
            surface(p)
                .px(px(24.))
                .py(px(22.))
                .child(box_head(title, see_all))
                .child(
                    v_flex()
                        .mt(px(12.))
                        .mx(px(-12.))
                        .children(others.into_iter().map(|o| self.compact_card(o, p, cx))),
                ),
        )
    }

    pub(super) fn small_offer(&self, a: &Addon, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let key = SharedString::from(format!("addon-more-offer-{}", a.id));
        let target = a.id.clone();
        match self.offer(a) {
            Offer::Install => Button::new(key)
                .primary()
                .tap_xs()
                .icon(IconName::Download)
                .label(tr("Install"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    Browser::install(this, &target, cx);
                }))
                .into_any_element(),
            Offer::Failed => Button::new(key)
                .danger()
                .tap_xs()
                .icon(IconName::RotateCw)
                .label(tr("Retry"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.retry_download(&target, cx);
                }))
                .into_any_element(),
            Offer::Queued => Button::new(key)
                .outline()
                .tap_xs()
                .label(tr("Queued"))
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_page(crate::shell::Page::Downloads, cx);
                }))
                .into_any_element(),
            Offer::Working(progress) => Button::new(key)
                .primary()
                .tap_xs()
                .loading(true)
                .label(progress.short())
                .disabled(true)
                .into_any_element(),
            Offer::Installed(_) | Offer::Update(..) | Offer::UpdateHere(..) => {
                tag(tr("Installed"), p).text_color(p.success).into_any_element()
            }
            Offer::Separate(_) => tag(tr("Your import has this id"), p)
                .text_color(p.warning)
                .into_any_element(),
            Offer::TooOld => tag(tr("Needs a newer launcher"), p).into_any_element(),
            Offer::Blocked => tag(tr("Missing requirements"), p)
                .text_color(p.warning)
                .into_any_element(),
        }
    }

    pub(super) fn registry_owner(
        &self,
        a: &Addon,
        from: &str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if a.shared() {
            let line = self.publisher_line(
                &a.everyone(),
                "addon-registry-publishers",
                13.,
                Ring::flat(p.surface),
                Some(from),
                p,
                cx,
            );
            return Some(h_flex().flex_1().min_w_0().child(line));
        }
        a.owner().map(|o| {
            let (from, target) = (from.to_owned(), o.id.clone());
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(self.publisher_avatar(&o.id, &o.name, o.avatar.as_deref(), 24., p))
                .child(div().flex_shrink_0().child(tr("by")))
                .child(
                    div()
                        .id("addon-registry-author")
                        .min_w_0()
                        .truncate()
                        .cursor_pointer()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .hover(move |s| s.text_color(p.accent).underline())
                        .child(o.name.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.browse_from_addons(&from, View::Author(target.clone()), cx)
                        })),
                )
        })
    }

    pub(super) fn registry_more(
        &self,
        a: &Addon,
        from: &str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let others = publishers::more_from(&self.browser.addons, a, MORE_INSTALLED);
        let rows: Vec<AnyElement> = others
            .iter()
            .map(|o| {
                let (from, target) = (from.to_owned(), o.id.clone());
                h_flex()
                    .id(SharedString::from(format!("addon-more-{}", o.id)))
                    .px(px(8.))
                    .py(px(6.))
                    .mx(px(-8.))
                    .gap(px(10.))
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .child(self.catalog_icon(o, 28., p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(font_px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(o.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(font_px(12.))
                                    .text_color(p.text_placeholder)
                                    .truncate()
                                    .child(o.summary.clone()),
                            ),
                    )
                    .child(self.small_offer(o, p, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.browse_from_addons(&from, View::Addon(target.clone()), cx)
                    }))
                    .into_any_element()
            })
            .collect();
        (!rows.is_empty()).then(|| {
            let title = if a.shared() {
                tr("MORE FROM THESE PUBLISHERS").to_owned()
            } else {
                let name = a
                    .owner()
                    .map_or_else(|| tr("this author").to_owned(), |o| o.name.clone());
                trf!("MORE FROM {name}", name = name.to_uppercase())
            };
            v_flex()
                .gap(px(2.))
                .child(div().pb(px(4.)).child(label(title, p)))
                .children(rows)
        })
    }

    /// The registry's side of an installed addon, for its panel on the Addons page.
    pub(crate) fn registry_section(
        &self,
        id: &str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let a = self.browser.find(id)?;
        let from = id.to_owned();
        let owner = self.registry_owner(a, &from, p, cx);
        let more = self.registry_more(a, &from, p, cx);
        let view = {
            let from = from.clone();
            text_link("addon-registry-view".into(), tr("View in Addon Browser"), p)
                .child(Icon::new(IconName::ArrowRight).size(px(12.)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.browse_from_addons(&from, View::Addon(from.clone()), cx)
                }))
        };
        Some(
            v_flex()
                .gap(px(10.))
                .child(label(tr("FROM THE ADDON BROWSER"), p))
                .child(
                    h_flex()
                        .gap(px(10.))
                        .items_center()
                        .children(owner)
                        .when(a.owner().is_none(), |d| d.child(div().flex_1()))
                        .child(self.star_button(a, "addon-registry-star".into(), false, p, cx)),
                )
                .child(
                    h_flex()
                        .gap(px(10.))
                        .text_size(font_px(12.))
                        .text_color(p.text_placeholder)
                        .child(
                            h_flex()
                                .gap(px(4.))
                                .child(Icon::new(IconName::Download).size(px(12.)))
                                .child(trn(a.downloads as usize, "{count} download", "{count} downloads")),
                        )
                        .when(a.downloads_30d > 0, |d| {
                            d.child(trf!(
                                "{count} this month",
                                count = format::compact(a.downloads_30d)
                            ))
                        }),
                )
                .children(more)
                .child(view)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn manage_publishers_opens_the_addons_section_of_the_portal() {
        assert_eq!(
            super::publishers_url("swofty.f1-1990"),
            "https://launcher.swofty.net/publish/#addon/swofty.f1-1990/publishers"
        );
    }
}
