use gpui_kit::*;

use crate::ui::motion::{self, Motion};
use crate::ui::scale::px;
use crate::ui::theme::palette;

/// A thin bar filled to `fraction` (0 to 1).
#[derive(IntoElement)]
pub(crate) struct ProgressBar {
    fraction: f32,
    color: Option<Hsla>,
    height: f32,
    id: Option<ElementId>,
}

impl ProgressBar {
    pub(crate) fn new(fraction: f32) -> Self {
        Self {
            fraction,
            color: None,
            height: 4.,
            id: None,
        }
    }

    /// Fill with an exact colour.
    pub(crate) fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// Springs the fill to each new fraction instead of jumping; `id` must be stable and unique on the page.
    pub(crate) fn animated(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub(crate) fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

impl RenderOnce for ProgressBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        let fill = self.color.unwrap_or(p.accent);
        div()
            .h(px(self.height))
            .w_full()
            .rounded_full()
            .bg(p.border_variant)
            .overflow_hidden()
            .child({
                let fraction = self.fraction.clamp(0., 1.);
                let bar = div().h_full().rounded_full().bg(fill);
                match self.id {
                    Some(id) => bar.spring_to(id, fraction, None, motion::gentle(), |el, v| {
                        el.w(relative(v.clamp(0., 1.)))
                    }),
                    None => bar.w(relative(fraction)).into_any_element(),
                }
            })
    }
}
