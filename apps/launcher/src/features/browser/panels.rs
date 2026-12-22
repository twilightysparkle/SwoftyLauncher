use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog;
use swofty_i18n::{tr, trf};

use super::*;
use crate::shell::Shell;
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;

fn activity_row(i: usize, e: &Activity, p: Palette) -> AnyElement {
    let color = if e.ok { p.text_muted } else { p.error };
    h_flex()
        .px(px(14.))
        .py(px(9.))
        .gap(px(10.))
        .items_start()
        .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
        .child(
            div().pt(px(2.)).child(
                Icon::new(if e.ok { e.op.icon() } else { IconName::CircleAlert })
                    .size(px(14.))
                    .text_color(color),
            ),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(font_px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if e.ok { p.text } else { p.error })
                                .child(e.title.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(font_px(11.))
                                .text_color(p.text_placeholder)
                                .child(format!("{} · {}", since_time(e.at), took_text(e.took))),
                        ),
                )
                .when(!e.detail.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(font_px(12.))
                            .line_height(line_px(17.))
                            .text_color(p.text_muted)
                            .child(e.detail.clone()),
                    )
                }),
        )
        .into_any_element()
}

impl Shell {
    pub(super) fn activity_panel(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let rows: Vec<AnyElement> = self
            .browser
            .feed
            .activity
            .iter()
            .enumerate()
            .map(|(i, e)| activity_row(i, e, p))
            .collect();
        let empty = rows.is_empty().then(|| {
            div()
                .p(px(16.))
                .text_size(font_px(13.))
                .text_color(p.text_placeholder)
                .child(tr(
                    "Nothing yet. Catalog fetches, star syncs and installs show here.",
                ))
        });
        v_flex()
            .id("browser-activity-panel")
            .absolute()
            .top(px(64.))
            .right(px(GUTTER))
            .w(px(460.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.border)
            .bg(p.elevated)
            .shadow_lg()
            .occlude()
            .overflow_hidden()
            .child(
                h_flex()
                    .px(px(14.))
                    .h(px(44.))
                    .flex_shrink_0()
                    .gap(px(8.))
                    .items_center()
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        Icon::new(IconName::Activity)
                            .size(px(14.))
                            .text_color(p.text_muted),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(font_px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("Activity")),
                    )
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .child(trf!(
                                "last {count} · {file}",
                                count = self.browser.feed.activity.len(),
                                file = catalog::LOG_FILE
                            )),
                    )
                    .child(
                        Button::new("browser-activity-close")
                            .ghost()
                            .tap_xs()
                            .icon(IconName::X)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.browser.activity_open = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                v_flex()
                    .id("browser-activity-rows")
                    .max_h(px(470.))
                    .overflow_y_scrollbar()
                    .children(rows)
                    .children(empty),
            )
    }
}
