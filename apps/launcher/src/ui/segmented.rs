use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::rc::Rc;

use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

type Pick = Rc<dyn Fn(&mut Window, &mut App)>;

/// A row of mutually exclusive choices, the chosen one filled: one control height, on a raised track.
#[derive(IntoElement)]
pub(crate) struct Segmented {
    id: ElementId,
    items: Vec<(SharedString, Option<SharedString>, bool, Pick)>,
    palette: Palette,
}

impl Segmented {
    pub(crate) fn new(id: impl Into<ElementId>, palette: Palette) -> Self {
        Self {
            id: id.into(),
            items: Vec::new(),
            palette,
        }
    }

    pub(crate) fn item(
        mut self,
        label: impl Into<SharedString>,
        active: bool,
        pick: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.items.push((label.into(), None, active, Rc::new(pick)));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let id = self.id;
        h_flex()
            .h(px(crate::ui::tokens::size::CONTROL))
            .flex_shrink_0()
            .p(px(4.))
            .gap(px(2.))
            .rounded(px(crate::ui::tokens::radius::CONTROL))
            .bg(p.surface)
            .children(
                self.items
                    .into_iter()
                    .enumerate()
                    .map(|(i, (label, count, active, pick))| {
                        h_flex()
                            .id(SharedString::from(format!("{id}-{i}")))
                            .h_full()
                            .px(px(12.))
                            .gap(px(6.))
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .cursor_pointer()
                            .text_size(font_px(14.))
                            .whitespace_nowrap()
                            .map(|d| {
                                if active {
                                    d.bg(p.selected)
                                        .text_color(p.text)
                                        .font_weight(FontWeight::MEDIUM)
                                } else {
                                    d.text_color(p.text_muted).hover(move |s| s.text_color(p.text))
                                }
                            })
                            .child(label)
                            .children(count.map(|c| {
                                div()
                                    .text_size(font_px(13.))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(p.text_placeholder)
                                    .child(c)
                            }))
                            .on_click(move |_, window, cx| pick(window, cx))
                    }),
            )
    }
}
