//! The Settings page's own section and row: a titled group is a heading over one surface of rows, a row is a
//! title and one muted line on the left and its control on the right, with a divider between rows.

use crate::ui::kit::{heading, surface};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::palette;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

pub use crate::ui::form::{Choice, Notice, segmented, segmented_enabled, select, usage_bar};

const ROW_PAD_X: f32 = 20.;
const ROW_PAD_Y: f32 = 16.;

#[derive(IntoElement)]
pub struct SettingsSection {
    title: SharedString,
    action: Option<AnyElement>,
    rows: Vec<AnyElement>,
}

impl SettingsSection {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            action: None,
            rows: Vec::new(),
        }
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }
}

impl RenderOnce for SettingsSection {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        v_flex()
            .w_full()
            .gap(px(12.))
            .child(
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(div().flex_1().min_w_0().child(heading(self.title, 28.)))
                    .children(self.action),
            )
            .child(
                surface(p)
                    .w_full()
                    .overflow_hidden()
                    .children(self.rows.into_iter().enumerate().map(|(i, row)| {
                        div()
                            .w_full()
                            .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
                            .child(row)
                    })),
            )
    }
}

#[derive(IntoElement)]
pub struct SettingRow {
    title: SharedString,
    description: Option<SharedString>,
    controls: Vec<AnyElement>,
    below: Option<AnyElement>,
}

impl SettingRow {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: None,
            controls: Vec::new(),
            below: None,
        }
    }

    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.controls.push(control.into_any_element());
        self
    }

    pub fn below(mut self, below: impl IntoElement) -> Self {
        self.below = Some(below.into_any_element());
        self
    }

    pub fn key(&self) -> SharedString {
        self.title.clone()
    }

    pub fn search_text(&self) -> String {
        match &self.description {
            Some(d) => format!("{} {d}", self.title),
            None => self.title.to_string(),
        }
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        v_flex()
            .w_full()
            .px(px(ROW_PAD_X))
            .py(px(ROW_PAD_Y))
            .gap(px(12.))
            .child(
                h_flex()
                    .w_full()
                    .gap(px(20.))
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(font_px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(self.title),
                            )
                            .when_some(self.description, |d, text| {
                                d.child(
                                    div()
                                        .text_size(font_px(13.))
                                        .line_height(line_px(18.))
                                        .text_color(p.text_muted)
                                        .child(text),
                                )
                            }),
                    )
                    .when(!self.controls.is_empty(), |d| {
                        d.child(
                            h_flex()
                                .flex_shrink_0()
                                .gap(px(8.))
                                .items_center()
                                .children(self.controls),
                        )
                    }),
            )
            .children(self.below)
    }
}

#[derive(IntoElement)]
pub struct ValuePill {
    text: SharedString,
}

impl ValuePill {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl RenderOnce for ValuePill {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        div()
            .text_size(font_px(13.))
            .text_color(p.text_muted)
            .truncate()
            .child(self.text)
    }
}
