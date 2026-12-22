//! The section bar under the top bar: what the views apply to on the left, the section's views in the middle and
//! the player's shortcuts on the right.

use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{Link, SUB_HEIGHT};
use crate::features::addons::view_width;
use crate::shell::tabs::{Row, Tab};
use crate::shell::{Page, Shell};

fn view_icon(page: Page) -> IconName {
    match page {
        Page::Addons => IconName::Puzzle,
        Page::Shaders => IconName::Palette,
        Page::Careers => IconName::Save,
        Page::LibraryTools | Page::Tools => IconName::Wrench,
        Page::Browser => IconName::Compass,
        Page::Modpacks => IconName::Package,
        Page::Multiplayer => IconName::Flag,
        Page::Moderation => IconName::ShieldCheck,
        _ => IconName::Circle,
    }
}

impl Shell {
    /// The section bar of the open section, when it has views to switch between.
    pub(in crate::shell) fn section_bar(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, f32)> {
        let nav = self.sub_nav(self.layout.window_width)?;
        let tab = self.current_tab()?;
        let tint = tab.tint(&p);
        let focus = self
            .navigation
            .cursor
            .filter(|c| c.row == Row::Links)
            .map(|c| c.col);
        let views_width = nav
            .links
            .iter()
            .map(|l| view_width(&l.label, l.count) + 4.)
            .sum::<f32>()
            - 4.;
        let (left, mut right, pins) = match tab {
            Tab::Library => {
                let (right, pins) = self.library_bar_right(p, views_width, cx).unzip();
                (self.library_bar_left(p, cx), right, pins)
            }
            Tab::Discover | Tab::Tools => (
                self.discover_bar_left(p, cx),
                self.discover_bar_right(p, cx),
                None,
            ),
            _ => (None, None, None),
        };
        let height = pins.map_or(SUB_HEIGHT, |l| l.height());
        let below = right.take_if(|_| pins.is_some_and(|l| l.below));
        let view = nav
            .links
            .iter()
            .find(|l| self.link_open(l.page))
            .map_or_else(String::new, |l| l.label.to_string());
        let zone = |side: &str| SharedString::from(format!("section-bar-{side}-{tab:?}-{view}"));
        let views: Vec<AnyElement> = nav
            .links
            .iter()
            .enumerate()
            .map(|(i, link)| self.section_view(link, focus == Some(i), tint, p, cx))
            .collect();
        let row = h_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .gap(px(20.))
            .px(px(28.))
            .child(
                h_flex()
                    .id("section-bar-left")
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .items_center()
                    .gap(px(6.))
                    .children(left)
                    .enter(zone("left"), Enter::Fade),
            )
            .child(
                h_flex()
                    .id("section-bar-views")
                    .flex_shrink_0()
                    .items_stretch()
                    .gap(px(4.))
                    .children(views),
            )
            .child(
                h_flex()
                    .id("section-bar-right")
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .items_center()
                    .justify_end()
                    .gap(px(6.))
                    .children(right)
                    .enter(zone("right"), Enter::Fade),
            );
        let bar = v_flex()
            .id("section-bar")
            .h(px(height))
            .flex_shrink_0()
            .w_full()
            .bg(p.sub_bar)
            .border_b_1()
            .border_color(p.border)
            .child(row)
            .children(below.map(|pins| {
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .justify_end()
                    .px(px(28.))
                    .pb(px(10.))
                    .child(pins)
            }));
        Some((bar.into_any_element(), height))
    }

    fn section_view(
        &self,
        link: &Link,
        focused: bool,
        tint: Hsla,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.link_open(link.page);
        let page = link.page;
        let key = match page {
            Page::Section(i) => i + 100,
            _ => 0,
        };
        h_flex()
            .id(SharedString::from(format!("view-{}-{key}", link.label)))
            .relative()
            .h_full()
            .flex_shrink_0()
            .px(px(20.))
            .gap(px(9.))
            .items_center()
            .cursor_pointer()
            .whitespace_nowrap()
            .text_size(font_px(15.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if active {
                gpui_kit::white()
            } else {
                rgb(0xcfd2dd).into()
            })
            .when(active, |d| d.bg(tint.opacity(0.14)))
            .when(!active, |d| d.hover(|s| s.text_color(gpui_kit::white())))
            .when(focused && !active, |d| d.bg(p.hover))
            .child(Icon::new(view_icon(page)).size(px(19.)).text_color(if active {
                tint
            } else {
                p.text_placeholder
            }))
            .child(link.label.clone())
            .children(link.count.map(|n| {
                div()
                    .text_size(font_px(13.))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(p.text_placeholder)
                    .child(n.to_string())
            }))
            .when(active, |d| {
                d.child(div().absolute().left_0().right_0().bottom_0().h(px(3.)).bg(tint))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.navigation.cursor = None;
                this.open_page(page, cx);
            }))
            .into_any_element()
    }
}
