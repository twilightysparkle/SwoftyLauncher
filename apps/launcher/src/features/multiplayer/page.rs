use crate::ui::scale::{font_px, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::*;

use super::model::{RoomFocus, shows_ad};
use super::state::outro_wait;

use crate::features::ads::Unit;
use crate::shell::tabs::{OnlineTab, room_home, rooms_label};
use crate::shell::{Page, Shell};
use crate::ui::Overlay;
use crate::ui::kit::DisplayText;
use crate::ui::theme::Palette;
use swofty_i18n::{tr, trf};

impl Shell {
    /// The interstitial shown after leaving a room closed the game: a short house ad that holds the launcher
    /// for five seconds so the player can't drop straight into Career on the room's borrowed registry ids.
    pub(crate) fn multiplayer_outro(&self, p: Palette, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let since = self.rooms.outro?;
        let (closable, secs) = outro_wait(since.elapsed());
        let close = cx.listener(|this, _, _, cx| {
            this.rooms.outro = None;
            cx.notify();
        });
        let card = v_flex()
            .w(px(460.))
            .items_center()
            .gap(px(20.))
            .p(px(32.))
            .rounded(px(16.))
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .shadow_lg()
            .child(
                div()
                    .text_size(font_px(11.))
                    .text_color(p.text_placeholder)
                    .child(tr("ADVERTISEMENT")),
            )
            .child(
                div()
                    .text_size(font_px(22.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.text)
                    .text_center()
                    .child(tr("Thanks for playing Multiplayer.")),
            )
            .child(
                div()
                    .text_size(font_px(14.))
                    .text_color(p.text_muted)
                    .text_center()
                    .child(tr("This was brought to you by our industry partners.")),
            )
            .child(
                Button::new("mp-outro-close")
                    .primary()
                    .h(px(40.))
                    .px(px(22.))
                    .disabled(!closable)
                    .label(if closable {
                        tr("Close").to_owned()
                    } else {
                        trf!("Close ({secs}s)", secs = secs)
                    })
                    .on_click(close),
            );
        Some(
            Overlay::new("multiplayer-outro")
                .opaque(p.background)
                .below_title_bar()
                .child(card),
        )
    }

    /// The Online page the room's page lives under, while this launcher is in a room or opening one.
    pub(crate) fn room_home(&self) -> Option<Page> {
        self.rooms
            .in_room()
            .then(|| room_home(self.rooms.coop_room(), self.nav_mp(), self.nav_coop()))
    }

    /// Whether `page` shows the room's page now: it is the page the room lives under, and the player hasn't
    /// stepped out to its list.
    pub(crate) fn room_on(&self, page: Page) -> bool {
        self.rooms.focus() == RoomFocus::InRoom && self.room_home() == Some(page)
    }

    /// The room page, while `page` shows a room rather than its list.
    pub(crate) fn room_page(&mut self, page: Page, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.room_on(page) {
            return None;
        }
        let state = self.rooms.state.clone()?;
        Some(self.room(&state, p, cx))
    }

    /// The room `page`'s trail names while it shows the room page.
    pub(crate) fn room_crumb(&self, page: Page) -> Option<String> {
        self.room_on(page).then(|| {
            self.rooms
                .state
                .as_ref()
                .and_then(|s| s.room.as_ref())
                .map_or_else(|| tr("Room").to_owned(), |r| r.name.clone())
        })
    }

    /// The Multiplayer page: the room page while it shows a room, else the open rooms with the ad under them, and
    /// the Time Trial card above a short global ranking in the rail.
    pub(crate) fn multiplayer_page(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.online_prepare(window, cx);
        match self.room_page(Page::Multiplayer, p, cx) {
            Some(room) => {
                let crumbs =
                    self.crumb_bar(OnlineTab::Multiplayer, self.room_crumb(Page::Multiplayer), p, cx);
                v_flex()
                    .size_full()
                    .child(crumbs)
                    .child(v_flex().flex_1().min_h_0().child(room))
                    .into_any_element()
            }
            None => {
                let width = self.layout.content_width - 2. * crate::ui::tokens::space::GUTTER;
                let focused = self
                    .rooms
                    .list_search
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window);
                self.room_column(width, focused, p, cx)
            }
        }
    }

    pub(super) fn coop_denied(&self) -> bool {
        !self.nav_coop() && self.room_home() != Some(Page::Coop)
    }

    /// The Co-op page: the room page while it shows a co-op room, else the two ways into one and the player's
    /// careers, with the same rail as the Multiplayer page.
    pub(crate) fn coop_page(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.coop_denied() {
            return self.multiplayer_access_page(p, cx);
        }
        self.online_prepare(window, cx);
        match self.room_page(Page::Coop, p, cx) {
            Some(room) => {
                let crumbs = self.crumb_bar(OnlineTab::Coop, self.room_crumb(Page::Coop), p, cx);
                v_flex()
                    .size_full()
                    .child(crumbs)
                    .child(v_flex().flex_1().min_h_0().child(room))
                    .into_any_element()
            }
            None => {
                let width = self.layout.content_width - 2. * crate::ui::tokens::space::GUTTER;
                let focused = self.rooms.code.read(cx).focus_handle(cx).is_focused(window);
                self.coop_column(width, focused, p, cx)
            }
        }
    }

    /// The Rooms page's name with the player's race room or how many rooms are open.
    pub(crate) fn rooms_tab_label(&self) -> String {
        let lobby = &self.rooms.lobby;
        rooms_label(
            self.room_home() == Some(Page::Multiplayer),
            lobby.rooms_loaded.then_some(lobby.rooms.len()),
        )
    }

    pub(super) fn game_status(&self, p: Palette) -> Div {
        h_flex()
            .gap(px(6.))
            .flex_shrink_0()
            .text_size(font_px(13.))
            .text_color(p.text_muted)
            .child(
                Icon::new(IconName::Gamepad2)
                    .size(px(15.))
                    .text_color(p.text_placeholder),
            )
            .child(self.room_game_state().text())
    }

    pub(super) fn section_head(&self, title: impl Into<String>, p: Palette) -> Div {
        h_flex()
            .h(px(28.))
            .gap(px(10.))
            .items_center()
            .text_color(p.text)
            .display_bold(26.)
            .child(crate::ui::format::capitalised(&title.into().to_lowercase()))
    }

    pub(super) fn room_card(&self, p: Palette) -> Div {
        v_flex().p(px(16.)).gap(px(12.)).rounded(px(12.)).bg(p.surface)
    }

    /// The page's ad banner, `width` wide, while ads are on and it fits.
    pub(crate) fn page_ad(&self, form_open: bool, width: f32, p: Palette) -> Option<AnyElement> {
        shows_ad(form_open, self.rooms.outro_open())
            .then(|| self.ad_banner(Unit::Online, width, p))
            .flatten()
    }
}
