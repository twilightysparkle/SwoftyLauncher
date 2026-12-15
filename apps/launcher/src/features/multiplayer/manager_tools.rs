//! The MANAGER TOOLS card under a live room: each tool is an expander that opens its body in the card. A lane adds a
//! tool by implementing [`ManagerTool`] in its own module and pointing [`TOOLS`] at it; the page renders every tool the
//! same way, so no lane edits the room page. Race Control is a placeholder until its lane lands.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable, v_flex};
use gpui_kit::*;
use swofty_core::games::f1_manager_24::multiplayer::{LivePage, Room};
use swofty_i18n::tr;

use super::deal_cards::DealsTool;
use super::manager::ManagerRooms;
use crate::shell::Shell;
use crate::ui::rail_card;
use crate::ui::scale::{Hit, px};
use crate::ui::theme::Palette;

/// One manager tool on the live room page.
pub(crate) trait ManagerTool: Sync {
    /// Stable key for the expander's id and its open state; unique across [`TOOLS`].
    fn key(&self) -> &'static str;
    fn label(&self) -> &'static str;
    fn icon(&self) -> IconName;
    /// Why the tool can't open now, or `None` when it can.
    fn closed_because(&self, room: &Room, page: Option<&LivePage>) -> Option<&'static str>;
    /// The tool's body, rendered under its expander while it is open and can open.
    fn body(
        &self,
        shell: &Shell,
        room: &Room,
        page: Option<&LivePage>,
        p: Palette,
        cx: &mut Context<Shell>,
    ) -> AnyElement;
}

/// The tools in the order the card lists them.
pub(crate) const TOOLS: &[&dyn ManagerTool] = &[&DealsTool, &RaceControl];

/// Placeholder until the racecontrol lane's tool replaces it in [`TOOLS`].
pub(crate) struct RaceControl;

impl ManagerTool for RaceControl {
    fn key(&self) -> &'static str {
        "race-control"
    }
    fn label(&self) -> &'static str {
        tr("Race Control")
    }
    fn icon(&self) -> IconName {
        IconName::Flag
    }
    fn closed_because(&self, _: &Room, page: Option<&LivePage>) -> Option<&'static str> {
        placeholder_closed(page)
    }
    fn body(
        &self,
        _: &Shell,
        _: &Room,
        _: Option<&LivePage>,
        _: Palette,
        _: &mut Context<Shell>,
    ) -> AnyElement {
        div().into_any_element()
    }
}

fn placeholder_closed(page: Option<&LivePage>) -> Option<&'static str> {
    Some(match page {
        None => tr("Opens in the room once it is live."),
        Some(_) => tr("Not built yet."),
    })
}

impl ManagerRooms {
    /// Opens or closes a tool's expander in the MANAGER TOOLS card.
    pub(crate) fn toggle_tool(&mut self, key: &'static str) {
        match self.tools_open.iter().position(|k| *k == key) {
            Some(at) => {
                self.tools_open.remove(at);
            }
            None => self.tools_open.push(key),
        }
    }
}

impl Shell {
    /// The MANAGER TOOLS card: one expander per tool, its body under the button while open.
    pub(super) fn manager_live_entries(
        &self,
        room: &Room,
        page: Option<&LivePage>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = &self.manager.tools_open;
        rail_card(tr("MANAGER TOOLS"), p)
            .gap(px(10.))
            .children(TOOLS.iter().map(|tool| {
                let key = tool.key();
                let is_open = open.contains(&key) && tool.closed_because(room, page).is_none();
                let closed = tool.closed_because(room, page);
                let button = Button::new(SharedString::from(format!("f1m-tool-{key}")))
                    .outline()
                    .tap_sm()
                    .icon(tool.icon())
                    .label(tool.label())
                    .disabled(closed.is_some());
                let button = match closed {
                    Some(why) => button.tooltip(why),
                    None => button.on_click(cx.listener(move |this, _, _, cx| {
                        this.manager.toggle_tool(key);
                        cx.notify();
                    })),
                };
                v_flex()
                    .gap(px(8.))
                    .child(button)
                    .children(is_open.then(|| tool.body(self, room, page, p, cx)))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::TOOLS;

    #[test]
    fn every_tool_has_its_own_key() {
        let mut keys: Vec<&str> = TOOLS.iter().map(|t| t.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), TOOLS.len());
    }
}
