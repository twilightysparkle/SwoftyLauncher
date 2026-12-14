use crate::ui::scale::px;
use crate::ui::theme::Palette;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

/// One numbered instruction in a dialog: a number badge beside a title and a line of body text.
pub(crate) fn numbered_step(n: u32, title: &'static str, body: &'static str, p: Palette) -> impl IntoElement {
    h_flex()
        .gap(px(12.))
        .items_start()
        .child(
            div()
                .size(px(20.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(p.selected)
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.accent)
                .child(n.to_string()),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(1.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(p.text_muted)
                        .child(body),
                ),
        )
}

/// Where a step of a [`step_track`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepState {
    Done,
    Now,
    Later,
}

/// One step of a [`step_track`]: its title, a line under it, and where it is.
pub(crate) struct TrackStep {
    pub(crate) title: SharedString,
    pub(crate) body: SharedString,
    pub(crate) state: StepState,
}

/// Steps side by side, joined by a line: done ones ticked, the current one lit, the rest muted.
pub(crate) fn step_track(steps: Vec<TrackStep>, p: Palette) -> Div {
    let last = steps.len().saturating_sub(1);
    h_flex()
        .items_start()
        .w_full()
        .children(steps.into_iter().enumerate().map(|(i, step)| {
            let (ring, fill, mark) = match step.state {
                StepState::Done => (p.success, p.success, None),
                StepState::Now => (p.accent, p.selected, Some((i + 1).to_string())),
                StepState::Later => (p.border, p.surface, Some((i + 1).to_string())),
            };
            let dot = div()
                .size(px(22.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(ring)
                .bg(fill)
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(match step.state {
                    StepState::Now => p.accent,
                    _ => p.text_muted,
                })
                .map(|d| match mark {
                    Some(n) => d.child(n),
                    None => d.child(
                        gpui_kit::component::Icon::new(gpui_kit::assets::IconName::Check)
                            .size(px(13.))
                            .text_color(p.on_accent),
                    ),
                });
            let line = div()
                .h(px(2.))
                .flex_1()
                .mx(px(8.))
                .rounded_full()
                .bg(match step.state {
                    StepState::Done => p.success.opacity(0.6),
                    _ => p.border_variant,
                });
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .child(
                    h_flex()
                        .items_center()
                        .child(dot)
                        .when(i < last, |d| d.child(line)),
                )
                .child(
                    v_flex()
                        .pr(px(16.))
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(match step.state {
                                    StepState::Later => p.text_muted,
                                    _ => p.text,
                                })
                                .child(step.title),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .text_color(p.text_muted)
                                .child(step.body),
                        ),
                )
        }))
}
