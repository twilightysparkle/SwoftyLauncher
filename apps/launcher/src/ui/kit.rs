//! The redesign's building blocks: one control height and shape, one surface shape, display type for names,
//! headings and big numbers, and the section colour for tabs and active marks. Violet is the main action.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::rc::Rc;

use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::{font, radius, size};

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Display type on any element: Swofty Display at `size`, extra bold, tight leading.
pub(crate) trait DisplayText: Styled + Sized {
    fn display(self, size: f32) -> Self {
        self.font_family(font::DISPLAY)
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_size(font_px(size))
            .line_height(font_px(size) * 1.05)
    }

    fn display_bold(self, size: f32) -> Self {
        self.font_family(font::DISPLAY)
            .font_weight(FontWeight::BOLD)
            .text_size(font_px(size))
            .line_height(font_px(size) * 1.1)
    }
}

impl<T: Styled> DisplayText for T {}

/// A heading in display type: a page's or a surface's title.
pub(crate) fn heading(text: impl Into<SharedString>, size: f32) -> Div {
    div().display_bold(size).child(text.into())
}

/// A raised surface: 12 px corners, no outline.
pub(crate) fn surface(p: Palette) -> Div {
    div().rounded(px(radius::SURFACE)).bg(p.surface)
}

/// The small grey line beside a heading or under a name.
pub(crate) fn muted(text: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .text_size(font_px(13.))
        .text_color(p.text_placeholder)
        .child(text.into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    /// Lift grey, the default.
    Plain,
    /// Violet: the main action of a view.
    Go,
    /// Dark purple with a border: Install and its like, so Play is the only full purple button.
    Calm,
    /// Filled with the selection colour: the current choice.
    Selected,
    /// No fill until hovered.
    Ghost,
    /// Red text on lift: deletes or leaves.
    Danger,
    /// A custom fill and text colour, e.g. a section's own colour.
    Tint(Hsla, Hsla),
}

/// [`Look::Calm`] on the component library's button.
pub(crate) fn calm_button(button: Button, p: Palette, cx: &App) -> Button {
    let style = ButtonCustomVariant::new(cx)
        .color(p.calm_border)
        .foreground(p.on_calm)
        .hover(p.calm_hover)
        .active(p.calm);
    button
        .custom(style)
        .border_1()
        .border_color(p.calm_border)
        .bg(p.calm)
}

/// A button: 40 px tall, 8 px corners, a label with an optional icon. Use [`Btn::go`] for the main action.
#[derive(IntoElement)]
pub(crate) struct Btn {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<IconName>,
    trailing: Option<IconName>,
    look: Look,
    height: f32,
    full: bool,
    fit: bool,
    disabled: bool,
    tooltip: Option<SharedString>,
    count: Option<SharedString>,
    on_click: Option<Click>,
    palette: Palette,
}

impl Btn {
    pub(crate) fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, p: Palette) -> Self {
        Self {
            id: id.into(),
            label: Some(label.into()),
            icon: None,
            trailing: None,
            look: Look::Plain,
            height: size::CONTROL,
            full: false,
            fit: false,
            disabled: false,
            tooltip: None,
            count: None,
            on_click: None,
            palette: p,
        }
    }

    /// Shortens the label with an ellipsis where the button's parent is narrower than it.
    pub(crate) fn fit(mut self) -> Self {
        self.fit = true;
        self
    }

    /// A square 40 px button with just an icon: give it a tooltip.
    pub(crate) fn icon_only(id: impl Into<ElementId>, icon: IconName, p: Palette) -> Self {
        Self {
            label: None,
            icon: Some(icon),
            look: Look::Ghost,
            ..Self::new(id, "", p)
        }
    }

    pub(crate) fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub(crate) fn trailing(mut self, icon: IconName) -> Self {
        self.trailing = Some(icon);
        self
    }

    pub(crate) fn go(mut self) -> Self {
        self.look = Look::Go;
        self
    }

    pub(crate) fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }

    pub(crate) fn selected(mut self, selected: bool) -> Self {
        if selected {
            self.look = Look::Selected;
        }
        self
    }

    pub(crate) fn ghost(mut self) -> Self {
        self.look = Look::Ghost;
        self
    }

    /// 34 px tall, for rows and dense places.
    pub(crate) fn small(mut self) -> Self {
        self.height = size::CONTROL_SMALL;
        self
    }

    pub(crate) fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub(crate) fn full_width(mut self) -> Self {
        self.full = true;
        self
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(crate) fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// A count after the label, in the muted colour.
    pub(crate) fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }

    pub(crate) fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Btn {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let (bg, hover, fg) = match self.look {
            Look::Plain => (p.hover, p.border, p.text),
            Look::Go => (p.accent_fill, p.accent_fill_hover, p.on_accent),
            Look::Calm => (p.calm, p.calm_hover, p.on_calm),
            Look::Selected => (p.selected, p.selected.blend(p.accent.opacity(0.18)), p.text),
            Look::Ghost => (gpui_kit::transparent_black(), p.hover, p.text_muted),
            Look::Danger => (p.hover, p.border, p.error),
            Look::Tint(bg, fg) => (bg, bg.opacity(0.85), fg),
        };
        let square = self.label.is_none();
        let hover_fg = if self.look == Look::Ghost { p.text } else { fg };
        let disabled = self.disabled;
        let fit = self.fit;
        let tooltip = self.tooltip.clone();
        h_flex()
            .id(self.id)
            .h(px(self.height))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .rounded(px(radius::CONTROL))
            .when(square, |d| d.w(px(self.height)))
            .when(!square, |d| d.px(px(14.)))
            .when(self.full, |d| d.w_full())
            .when(fit, |d| d.max_w_full())
            .bg(bg)
            .when(self.look == Look::Calm, |d| {
                d.border_1().border_color(p.calm_border)
            })
            .text_color(fg)
            .text_size(font_px(14.))
            .font_weight(if matches!(self.look, Look::Go | Look::Calm) {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .whitespace_nowrap()
            .map(|d| {
                if disabled {
                    d.opacity(0.45).cursor_not_allowed()
                } else {
                    d.cursor_pointer()
                        .hover(move |s| s.bg(hover).text_color(hover_fg))
                }
            })
            .children(self.icon.map(|i| {
                Icon::new(i)
                    .size(px(if square { 18. } else { 16. }))
                    .flex_shrink_0()
            }))
            .children(self.label.filter(|l| !l.is_empty()).map(|l| {
                if fit {
                    div().min_w_0().truncate().child(l).into_any_element()
                } else {
                    l.into_any_element()
                }
            }))
            .children(self.count.map(|c| {
                div()
                    .text_size(font_px(13.))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(p.text_placeholder)
                    .child(c)
            }))
            .children(
                self.trailing
                    .map(|i| Icon::new(i).size(px(14.)).text_color(p.text_placeholder)),
            )
            .when_some(tooltip, |d, t| {
                d.tooltip(move |window, cx| Tooltip::new(t.clone()).build(window, cx))
            })
            .when_some(self.on_click.filter(|_| !disabled), |d, f| {
                d.on_click(move |ev, window, cx| f(ev, window, cx))
            })
    }
}

/// The 40 px search box shell: a raised field with the search icon; put a borderless `Input` inside.
pub(crate) fn find(input: impl IntoElement, focused: bool, p: Palette) -> Div {
    h_flex()
        .h(px(size::CONTROL))
        .w_full()
        .min_w_0()
        .items_center()
        .gap(px(8.))
        .pl(px(13.))
        .pr(px(6.))
        .rounded(px(radius::CONTROL))
        .bg(p.surface)
        .border_1()
        .border_color(if focused {
            p.accent
        } else {
            gpui_kit::transparent_black()
        })
        .child(
            Icon::new(IconName::Search)
                .size(px(16.))
                .text_color(p.text_placeholder),
        )
        .child(div().flex_1().min_w_0().child(input))
}

/// In-page tabs: plain labels, the chosen one in full ink with a 2 px underline in the section's colour.
pub(crate) fn tab(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    count: Option<SharedString>,
    active: bool,
    accent: Hsla,
    p: Palette,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .relative()
        .h_full()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_size(font_px(14.))
        .whitespace_nowrap()
        .map(|d| {
            if active {
                d.text_color(p.text).font_weight(FontWeight::MEDIUM)
            } else {
                d.text_color(p.text_muted).hover(move |s| s.text_color(p.text))
            }
        })
        .child(label.into())
        .children(count.map(|c| {
            div()
                .text_size(font_px(13.))
                .text_color(p.text_placeholder)
                .child(c)
        }))
        .when(active, |d| {
            d.child(crate::ui::motion::grow_from_centre(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(-1.))
                    .h(px(2.))
                    .bg(accent),
                "underline",
            ))
        })
}

/// A small round count: unread messages, notifications.
pub(crate) fn count_badge(count: usize, p: Palette) -> Div {
    div()
        .min_w(px(18.))
        .h(px(18.))
        .px(px(5.))
        .rounded(px(9.))
        .bg(p.accent_fill)
        .text_color(p.on_accent)
        .text_size(font_px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .flex()
        .items_center()
        .justify_center()
        .child(if count > 99 {
            "99+".to_string()
        } else {
            count.to_string()
        })
}

/// The page background: the section's colour washed into the top 220 px of the page.
pub(crate) fn section_wash(accent: Hsla, p: Palette) -> Background {
    let top = p.background.blend(accent.opacity(0.09));
    linear_gradient(
        180.,
        linear_color_stop(top, 0.),
        linear_color_stop(p.background, 1.),
    )
}

/// An empty state inside a surface: a bold line, a muted explanation and an optional action.
pub(crate) fn none(
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    action: Option<AnyElement>,
    p: Palette,
) -> Div {
    gpui_kit::component::v_flex()
        .items_center()
        .gap(px(4.))
        .py(px(64.))
        .px(px(24.))
        .text_color(p.text_muted)
        .child(
            div()
                .text_size(font_px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(title.into()),
        )
        .child(div().text_size(font_px(14.)).text_center().child(body.into()))
        .children(action.map(|a| div().mt(px(16.)).child(a)))
}
