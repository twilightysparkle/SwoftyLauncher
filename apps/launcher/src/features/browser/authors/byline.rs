//! A publisher's avatar and name where an addon names them, and the bar back along the trail.

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_i18n::{tr, trf};

use super::{Ring, Tab, View, tab_label};
use crate::shell::Shell;
use crate::ui::back_row;
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;

/// Where a part of the path above a page leads.
#[derive(Clone, Copy)]
enum Crumb {
    Shelf(Tab),
    Creators,
}

/// A version right after a publisher's name, the comma against the name.
fn after_name(version: &str) -> String {
    format!(", {version}")
}

fn credit_tip(name: &str, credit: &str) -> String {
    trf!(
        "{name} published it. Its manifest credits {credit}.",
        name = name,
        credit = credit
    )
}

impl Shell {
    pub(in crate::features::browser) fn publisher_avatar(
        &self,
        id: &str,
        name: &str,
        url: Option<&str>,
        size: f32,
        p: Palette,
    ) -> Div {
        crate::ui::face(url.and_then(|u| self.browser.avatars.get(u)), id, name, size, p)
    }

    pub(super) fn author_link(
        &self,
        key: String,
        id: &str,
        name: &str,
        size: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let target = id.to_owned();
        div()
            .id(SharedString::from(key))
            .min_w_0()
            .truncate()
            .cursor_pointer()
            .text_size(font_px(size))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.text)
            .hover(move |s| s.text_color(p.accent).underline())
            .child(name.to_owned())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.browse(View::Author(target.clone()), cx);
            }))
    }

    /// A card's line under the name for an addon with one publisher: "by <publisher>, v1.0", then the manifest's
    /// author when that fits after it whole. One too long for the line wraps under it, out of sight.
    pub(in crate::features::browser) fn card_byline(
        &self,
        a: &Addon,
        key: String,
        size: f32,
        version: Option<String>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let height = line_px(19.);
        let version = version.map(|v| {
            div()
                .flex_shrink_0()
                .text_color(p.text_placeholder)
                .child(after_name(&v))
        });
        let who = h_flex().min_w_0().max_w_full();
        let who = match a.owner() {
            Some(owner) => who
                .child(div().flex_shrink_0().mr(px(4.)).child(tr("by")))
                .child(self.author_link(key.clone(), &owner.id, &owner.name, size, p, cx)),
            None => who.child(div().min_w_0().truncate().child(match a.author_name() {
                "" => a.id.clone(),
                name => trf!("by {name}", name = name),
            })),
        };
        let credit = a.owner().zip(a.credit()).map(|(owner, credit)| {
            let tip = credit_tip(&owner.name, credit);
            div()
                .id(SharedString::from(format!("{key}-credit")))
                .flex_shrink_0()
                .pl(px(4.))
                .text_color(p.text_placeholder)
                .child(format!("· {}", trf!("credited to {credit}", credit = credit)))
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .w_full()
            .min_w_0()
            .h(height)
            .overflow_hidden()
            .text_size(font_px(size))
            .line_height(height)
            .text_color(p.text_muted)
            .whitespace_nowrap()
            .child(who.children(version))
            .children(credit)
    }

    /// "by <publisher>", the publisher a link to their page, with the
    /// manifest's author after it when that's someone else. Several publishers also
    /// get their pictures, ringed in `ring`, the colour behind the line.
    pub(in crate::features::browser) fn byline(
        &self,
        a: &Addon,
        key: String,
        size: f32,
        ring: Ring,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let row = h_flex()
            .min_w_0()
            .gap(px(4.))
            .text_size(font_px(size))
            .text_color(p.text_muted)
            .whitespace_nowrap()
            .overflow_hidden();
        let Some(owner) = a.owner() else {
            return row.child(div().truncate().child(match a.author_name() {
                "" => a.id.clone(),
                name => trf!("by {name}", name = name),
            }));
        };
        let credit = a.credit().map(|credit| {
            let tip = credit_tip(&owner.name, credit);
            div()
                .id(SharedString::from(format!("{key}-credit")))
                .min_w_0()
                .truncate()
                .text_color(p.text_placeholder)
                .child(format!("· {}", trf!("credited to {credit}", credit = credit)))
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        });
        if a.shared() {
            return row
                .child(self.publisher_line(&a.everyone(), &key, size, ring, None, p, cx))
                .children(credit);
        }
        row.child(div().flex_shrink_0().child(tr("by")))
            .child(
                self.author_link(key, &owner.id, &owner.name, size, p, cx)
                    .when(credit.is_some(), |d| d.flex_shrink_0().max_w(relative(0.75))),
            )
            .children(credit)
    }

    /// The Back button and where the page is in Discover, above the part of the page that scrolls.
    pub(in crate::features::browser) fn back_bar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let b = &self.browser;
        let mut crumbs = vec![(Some(Crumb::Shelf(None)), tr("Discover").to_owned())];
        match b.trail.view() {
            View::Grid | View::Installed(_) | View::ModPacks => {}
            View::Creators => crumbs.push((None, tr("Creators").to_owned())),
            View::Author(id) => {
                crumbs.push((Some(Crumb::Creators), tr("Creators").to_owned()));
                crumbs.push((None, b.publisher_name(id)));
            }
            View::Addon(id) => {
                let addon = b.find(id);
                if let Some(a) = addon.filter(|_| b.typed()) {
                    let tab = Some(a.category());
                    crumbs.push((Some(Crumb::Shelf(tab)), tab_label(tab).to_owned()));
                }
                crumbs.push((None, addon.map_or_else(|| id.clone(), |a| a.name.clone())));
            }
        }
        let mut parts: Vec<AnyElement> = Vec::new();
        for (n, (to, text)) in crumbs.into_iter().enumerate() {
            if n > 0 {
                parts.push(
                    Icon::new(IconName::ChevronRight)
                        .size(px(12.))
                        .text_color(p.text_placeholder)
                        .into_any_element(),
                );
            }
            parts.push(match to {
                Some(to) => div()
                    .id(SharedString::from(format!("browser-crumb-{n}")))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .hover(move |s| s.text_color(p.text).underline())
                    .child(text)
                    .on_click(cx.listener(move |this, _, _, cx| match to {
                        Crumb::Shelf(tab) => this.browse_shelf(tab, cx),
                        Crumb::Creators => this.browse_creators(cx),
                    }))
                    .into_any_element(),
                None => div()
                    .min_w_0()
                    .truncate()
                    .text_color(p.text)
                    .font_weight(FontWeight::MEDIUM)
                    .child(text)
                    .into_any_element(),
            });
        }
        back_row(self.page_back_button(cx), parts, p)
            .px(px(GUTTER))
            .pt(px(16.))
            .pb(px(16.))
    }
}

#[cfg(test)]
mod tests {
    use super::after_name;

    #[test]
    fn the_comma_sits_against_the_name_before_it() {
        assert_eq!(after_name("v0.1.112"), ", v0.1.112");
    }
}
