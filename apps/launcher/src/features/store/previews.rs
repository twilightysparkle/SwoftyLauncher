use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::online::server::support::{Preview, format_date};
use swofty_i18n::tr;

use super::parts::*;
use crate::features::time_trial::Load;
use crate::shell::Shell;
use crate::ui::kit::{Btn, DisplayText, Look};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::{Palette, ScrollArea};

const ICON: f32 = 64.;

/// Only links to the web open; anything else from the server is ignored.
fn web_link(link: Option<&str>) -> Option<String> {
    link.map(str::trim)
        .filter(|l| l.len() > 8 && l.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://")))
        .map(str::to_owned)
}

impl Shell {
    /// The early access panel inside the Supporter+ card, scrolling inside its own height.
    /// Only a Supporter+ can follow a preview's link. None when there are no previews.
    pub(super) fn store_previews(&self, p: Palette) -> Option<AnyElement> {
        let previews = &self.store_page.previews;
        if previews.is_empty() {
            return None;
        }
        let plus = matches!(&self.store_page.me, Load::Ready(me) if me.active && me.tier.as_deref() == Some("supporter_plus"));
        let rows: Vec<AnyElement> = previews
            .iter()
            .enumerate()
            .map(|(i, x)| self.preview_row(i, x, plus, p))
            .collect();
        let lilac = rgb(0xcfc6de);
        Some(
            v_flex()
                .w(relative(0.46))
                .flex_shrink_0()
                .m(px(12.))
                .ml(px(0.))
                .p(px(22.))
                .rounded(px(10.))
                .bg(rgba(0x15101fe8))
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .gap(px(10.))
                        .items_center()
                        .child(
                            Icon::new(IconName::Rocket)
                                .size(px(22.))
                                .text_color(rgb(0xe58bff)),
                        )
                        .child(div().display(28.).child(tr("Early access"))),
                )
                .child(
                    div().relative().flex_1().min_h(px(200.)).mt(px(12.)).child(
                        div().absolute().top_0().left_0().size_full().child(
                            div()
                                .size_full()
                                .scroll_y("store-previews")
                                .child(v_flex().pr(px(6.)).children(rows)),
                        ),
                    ),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .gap(px(8.))
                        .mt(px(12.))
                        .pt(px(14.))
                        .border_t_1()
                        .border_color(hsla(0., 0., 1., 0.12))
                        .text_size(font_px(14.))
                        .text_color(rgb(0xe9b3ff))
                        .child(Icon::new(IconName::Lock).size(px(15.)))
                        .child(tr("Addons need Supporter+ to install")),
                )
                .text_color(lilac)
                .into_any_element(),
        )
    }

    /// The preview's addon icon: its own, else the catalog's for its first addon, else a lettered tile.
    fn preview_icon(&self, x: &Preview, p: Palette) -> Div {
        if let Some(image) = x.icon.as_deref().and_then(|u| self.fetched_image(u)) {
            return div()
                .size(px(ICON))
                .flex_shrink_0()
                .rounded(px(12.))
                .overflow_hidden()
                .child(img(image).size_full().object_fit(ObjectFit::Cover));
        }
        if let Some(icon) = x.addons.first().and_then(|id| self.catalog_icon_of(id, ICON, p)) {
            return icon;
        }
        let letter: String = x
            .title
            .trim()
            .chars()
            .take(1)
            .flat_map(char::to_uppercase)
            .collect();
        div()
            .size(px(ICON))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(12.))
            .bg(diagonal())
            .text_size(font_px(17.))
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_color(hue(WHITE))
            .child(letter)
    }

    fn preview_row(&self, i: usize, x: &Preview, plus: bool, p: Palette) -> AnyElement {
        let posted = x.posted.map(|at| format_date(&serde_json::Value::from(at)));
        let highlights: Vec<&str> = x
            .highlights
            .iter()
            .map(|h| h.trim())
            .filter(|h| !h.is_empty())
            .take(3)
            .collect();
        let line = match highlights.is_empty() {
            false => Some(highlights.join(" · ")),
            true => Some(x.summary.trim().to_owned()).filter(|s| !s.is_empty()),
        };
        let id = SharedString::from(format!("store-preview-link-{i}"));
        let lilac = rgb(0xcfc6de);
        let link = web_link(x.link.as_deref()).map(|url| {
            Btn::new(id, tr("View in Discord"), p)
                .small()
                .look(Look::Tint(hsla(0., 0., 1., 0.11), hsla(0., 0., 1., 1.)))
                .icon(if plus {
                    IconName::MessageCircle
                } else {
                    IconName::Lock
                })
                .disabled(!plus)
                .on_click(move |_, _, cx| cx.open_url(&url))
        });
        h_flex()
            .items_start()
            .gap(px(16.))
            .py(px(16.))
            .border_t_1()
            .border_color(hsla(0., 0., 1., 0.12))
            .child(self.preview_icon(x, p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .display_bold(23.)
                            .text_color(p.on_accent)
                            .child(x.title.clone()),
                    )
                    .children(line.map(|l| {
                        div()
                            .min_w_0()
                            .text_size(font_px(14.))
                            .line_height(line_px(19.))
                            .text_color(lilac)
                            .line_clamp(2)
                            .child(l)
                    }))
                    .child(
                        h_flex()
                            .mt(px(8.))
                            .gap(px(8.))
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(font_px(13.))
                                    .text_color(rgb(0xa99fbd))
                                    .child(posted.unwrap_or_default()),
                            )
                            .children(link),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::web_link;

    #[test]
    fn only_web_links_open() {
        assert_eq!(
            web_link(Some(" https://discord.com/channels/1/2/3 ")),
            Some("https://discord.com/channels/1/2/3".to_owned())
        );
        assert_eq!(web_link(Some("HTTPS://x.y")), Some("HTTPS://x.y".to_owned()));
        assert_eq!(web_link(Some("http://discord.com")), None);
        assert_eq!(web_link(Some("file:///c:/x.exe")), None);
        assert_eq!(web_link(Some("https://")), None);
        assert_eq!(web_link(None), None);
    }
}
