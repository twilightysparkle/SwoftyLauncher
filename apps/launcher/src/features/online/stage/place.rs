//! The stage in the launcher's pages: one car for all of them, or None where it can't stand.

use gpui_kit::*;

use super::{Heading, NARROWEST, SetupStage};
use crate::features::online::model::Setup;
use crate::shell::Shell;
use crate::ui::scale::px;
use crate::ui::theme::Palette;

/// A setup as a page puts it on the car.
pub(in crate::features::online) struct Shown<'a> {
    pub lap: &'a str,
    pub setup: &'a Setup,
    pub mine: Option<&'a Setup>,
    pub car: &'a str,
    pub heading: Option<Heading>,
}

impl Shell {
    /// The car with this setup, `height` tall. None when the page is too narrow or this computer can't draw it.
    pub(in crate::features::online) fn setup_stage(
        &mut self,
        shown: Shown<'_>,
        height: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.layout.content_width < NARROWEST {
            return None;
        }
        let stage = self
            .online
            .setup_stage
            .get_or_insert_with(|| cx.new(|_| SetupStage::new()))
            .clone();
        if stage.read(cx).failed() {
            return None;
        }
        stage.update(cx, |s, _| s.show(shown, p.accent_hi));
        Some(
            div()
                .w_full()
                .h(px(height))
                .flex_shrink_0()
                .child(stage)
                .into_any_element(),
        )
    }
}
