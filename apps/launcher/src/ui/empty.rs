use gpui_kit::assets::IconName;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Sizable, v_flex};
use gpui_kit::*;

use super::tokens::{space, text};
use crate::ui::badge;
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{line_px, px};
use crate::ui::theme::palette;

/// The centred icon, title, text and optional action shown when a page has nothing.
#[derive(IntoElement)]
pub(crate) struct EmptyState {
    icon: IconName,
    title: SharedString,
    body: Option<SharedString>,
    action: Option<AnyElement>,
    spinning: bool,
}

impl EmptyState {
    pub(crate) fn new(icon: IconName, title: impl Into<SharedString>) -> Self {
        Self {
            icon,
            title: title.into(),
            body: None,
            action: None,
            spinning: false,
        }
    }

    pub(crate) fn spinning(mut self) -> Self {
        self.spinning = true;
        self
    }

    pub(crate) fn body(mut self, body: impl Into<SharedString>) -> Self {
        self.body = Some(body.into());
        self
    }

    pub(crate) fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        let key = self.title.clone();
        let icon = if self.spinning && !cx.reduce_motion() {
            crate::ui::atoms::tile(44., p).child(
                Spinner::new()
                    .icon(self.icon)
                    .with_size(px(22.))
                    .color(p.text_muted),
            )
        } else {
            badge(self.icon, 44., p)
        };
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(space::sm())
            .pb(px(48.))
            .child(icon)
            .child(
                div()
                    .pt(space::sm())
                    .text_size(text::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title),
            )
            .children(self.body.map(|body| {
                div()
                    .max_w(px(400.))
                    .text_center()
                    .text_size(text::body())
                    .line_height(line_px(19.))
                    .text_color(p.text_muted)
                    .child(body)
            }))
            .children(self.action.map(|a| div().pt(space::sm()).child(a)))
            .enter(SharedString::from(format!("empty-state-{key}")), Enter::RISE)
    }
}

/// A list with nothing in it, such as a lobby without open rooms: a bordered panel with an icon, a title, a line
/// under it and its actions, centred.
#[derive(IntoElement)]
pub(crate) struct EmptyPanel {
    icon: IconName,
    title: SharedString,
    body: Option<SharedString>,
    actions: Vec<AnyElement>,
}

impl EmptyPanel {
    pub(crate) fn new(icon: IconName, title: impl Into<SharedString>) -> Self {
        Self {
            icon,
            title: title.into(),
            body: None,
            actions: Vec::new(),
        }
    }

    pub(crate) fn body(mut self, body: impl Into<SharedString>) -> Self {
        self.body = Some(body.into());
        self
    }

    pub(crate) fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for EmptyPanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        let key = self.title.clone();
        let actions = (!self.actions.is_empty()).then(|| {
            gpui_kit::component::h_flex()
                .pt(space::sm())
                .gap(space::sm())
                .children(self.actions)
        });
        v_flex()
            .items_center()
            .px(px(24.))
            .py(px(48.))
            .gap(space::sm())
            .rounded(px(8.))
            .border_1()
            .border_color(p.border)
            .child(badge(self.icon, 44., p))
            .child(
                div()
                    .pt(px(6.))
                    .text_size(text::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title),
            )
            .children(self.body.map(|body| {
                div()
                    .max_w(px(420.))
                    .text_center()
                    .text_size(text::body())
                    .line_height(line_px(19.))
                    .text_color(p.text_muted)
                    .child(body)
            }))
            .children(actions)
            .enter(SharedString::from(format!("empty-panel-{key}")), Enter::RISE)
    }
}
