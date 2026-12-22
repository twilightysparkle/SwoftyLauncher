//! Settings-style form pieces: notices, usage bars, selects and segmented choices.

use std::rc::Rc;

use crate::ui::scale::{font_px, line_px, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, h_flex};
use gpui_kit::*;

use crate::ui::theme::{Palette, palette};

const ROW_PAD_X: f32 = 22.;

#[derive(IntoElement)]
pub struct Notice {
    text: SharedString,
    muted: bool,
}

impl Notice {
    pub fn warning(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            muted: false,
        }
    }

    /// A quiet note, such as why the rows around it can't be changed right now.
    pub fn note(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            muted: true,
        }
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        let (icon, color) = if self.muted {
            (IconName::Info, p.text_muted)
        } else {
            (IconName::CircleAlert, p.warning)
        };
        h_flex()
            .w_full()
            .px(px(ROW_PAD_X))
            .py(px(12.))
            .gap(px(10.))
            .items_start()
            .child(Icon::new(icon).size(px(16.)).text_color(color).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(font_px(13.))
                    .line_height(line_px(18.))
                    .text_color(color)
                    .child(self.text),
            )
    }
}

pub fn usage_bar(
    name: impl Into<SharedString>,
    size: impl Into<SharedString>,
    share: f32,
    p: Palette,
) -> Div {
    h_flex()
        .gap(px(12.))
        .w_full()
        .items_center()
        .child(
            div()
                .w(px(130.))
                .flex_shrink_0()
                .text_size(font_px(13.))
                .truncate()
                .child(name.into()),
        )
        .child(
            div()
                .flex_1()
                .h(px(6.))
                .rounded_full()
                .bg(p.border_variant)
                .child(div().h_full().w(relative(share)).rounded_full().bg(p.accent)),
        )
        .child(
            div()
                .w(px(76.))
                .flex_shrink_0()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .text_right()
                .child(size.into()),
        )
}

pub type Pick = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Choice {
    pub label: SharedString,
    pub selected: bool,
    pub pick: Pick,
}

impl Choice {
    pub fn new(
        label: impl Into<SharedString>,
        selected: bool,
        pick: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            selected,
            pick: Rc::new(pick),
        }
    }
}

pub fn select(id: impl Into<ElementId>, choices: Vec<Choice>) -> impl IntoElement {
    let current = choices
        .iter()
        .find(|c| c.selected)
        .map(|c| c.label.clone())
        .unwrap_or_default();
    Button::new(id)
        .outline()
        .label(current)
        .dropdown_caret(true)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
            menu = menu.min_w(px(180.));
            for choice in &choices {
                let pick = choice.pick.clone();
                menu = menu.item(
                    PopupMenuItem::new(choice.label.clone())
                        .checked(choice.selected)
                        .on_click(move |_, window, cx| pick(window, cx)),
                );
            }
            menu
        })
}

pub fn segmented(id: &'static str, choices: Vec<Choice>, p: Palette) -> Div {
    segmented_enabled(id, choices, true, p)
}

/// The segmented choice, greyed out and inert when `enabled` is false.
pub fn segmented_enabled(id: &'static str, choices: Vec<Choice>, enabled: bool, p: Palette) -> Div {
    h_flex()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(8.))
        .bg(p.background)
        .border_1()
        .border_color(p.border_variant)
        .children(choices.into_iter().enumerate().map(|(i, choice)| {
            let pick = choice.pick;
            let button = Button::new(SharedString::from(format!("{id}-{i}")))
                .label(choice.label)
                .disabled(!enabled)
                .on_click(move |_, window, cx| pick(window, cx));
            if choice.selected {
                button.primary()
            } else {
                button.ghost()
            }
        }))
}
