//! Discover's parts of the section bar.

use gpui_kit::assets::IconName;
use gpui_kit::*;
use swofty_i18n::tr;

use super::authors::View;
use crate::shell::Shell;
use crate::ui::kit::{Btn, muted};
use crate::ui::theme::Palette;

impl Shell {
    pub(crate) fn discover_bar_left(&mut self, p: Palette, _cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(muted(self.discover_count(), p).into_any_element())
    }

    pub(crate) fn discover_bar_right(&mut self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = *self.browser.trail.view() == View::Creators;
        let count = self.browser.all_creators().len();
        Some(
            Btn::new("browser-creators", tr("Creators"), p)
                .small()
                .icon(IconName::Users)
                .count(count.to_string())
                .selected(open)
                .on_click(cx.listener(|this, _, _, cx| this.browse_creators(cx)))
                .into_any_element(),
        )
    }
}
