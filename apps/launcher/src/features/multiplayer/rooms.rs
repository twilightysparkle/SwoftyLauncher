use crate::ui::scale::{Hit, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::online::multiplayer::types::RoomSummary;
use swofty_i18n::{tr, trf, trn};

use super::model::*;
use crate::shell::Shell;
use crate::ui::theme::Palette;
use crate::ui::tokens::Tone;
use crate::ui::{Pill, badge};

impl Shell {
    /// The Multiplayer page's main column: creating a room and joining one by its invite code, then the open
    /// rooms.
    pub(crate) fn room_column(&mut self, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let lobby = &self.rooms.lobby;
        let title = if lobby.rooms_loaded {
            trf!("OPEN ROOMS \u{00b7} {count}", count = lobby.rooms.len())
        } else {
            tr("OPEN ROOMS").to_owned()
        };
        let head = self
            .section_head(title, p)
            .child(div().flex_1())
            .when(width >= 900., |d| d.child(self.game_status(p)));
        let error = self.rooms.error.clone().filter(|_| self.rooms.dialog.is_none());
        v_flex()
            .gap(px(12.))
            .children(self.room_strip(p, cx))
            .child(self.room_actions(p, cx))
            .when_some(self.rooms.notice.clone(), |d, n| {
                d.child(div().text_size(px(13.)).text_color(p.text_muted).child(n))
            })
            .when_some(error, |d, e| {
                d.child(div().text_size(px(13.)).text_color(p.error).child(e))
            })
            .child(v_flex().gap(px(8.)).child(head).child(self.room_list(p, cx)))
            .into_any_element()
    }

    /// The two ways into a room that aren't on the list: creating one, and joining a private one by its code.
    fn room_actions(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let busy = self.rooms.busy();
        let action =
            |id: &'static str, icon: IconName, title: &'static str, body: &'static str, primary: bool| {
                h_flex()
                    .id(id)
                    .flex_1()
                    .min_w(px(260.))
                    .gap(px(14.))
                    .px(px(16.))
                    .py(px(14.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(if primary { p.accent } else { p.border })
                    .when(primary, |d| d.bg(p.selected))
                    .when(busy, |d| d.opacity(0.5))
                    .when(!busy, |d| {
                        d.cursor_pointer().hover(move |s| s.border_color(p.accent))
                    })
                    .child(
                        div()
                            .size(px(40.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(10.))
                            .bg(if primary { p.accent } else { p.elevated })
                            .child(Icon::new(icon).size(px(20.)).text_color(if primary {
                                p.on_accent
                            } else {
                                p.text
                            })),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(p.text_muted)
                                    .truncate()
                                    .child(body),
                            ),
                    )
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .size(px(16.))
                            .text_color(p.text_placeholder),
                    )
            };
        h_flex()
            .gap(px(12.))
            .flex_wrap()
            .child(
                action(
                    "mp-create-open",
                    IconName::Plus,
                    tr("Create room"),
                    tr("Host a lobby, public or private"),
                    true,
                )
                .on_click(cx.listener(|this, _, window, cx| this.room_open_create(window, cx))),
            )
            .child(
                action(
                    "mp-code-open",
                    IconName::KeyRound,
                    tr("Join with code"),
                    tr("Join a private room with its invite code"),
                    false,
                )
                .on_click(cx.listener(|this, _, window, cx| this.room_open_code(window, cx))),
            )
    }

    /// The room this launcher is in, while its player is on the list of rooms.
    fn room_strip(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let state = self.rooms.state.as_ref().filter(|_| self.rooms.in_room())?;
        let name = state
            .room
            .as_ref()
            .map_or_else(|| tr("Room").to_owned(), |r| r.name.clone());
        let line = self.room_strip_line(state);
        Some(
            h_flex()
                .px(px(16.))
                .py(px(12.))
                .gap(px(14.))
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(p.accent)
                .bg(p.selected)
                .child(Icon::new(IconName::Users).size(px(18.)).text_color(p.accent))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(trf!("You're in {room}", room = name)),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(p.text_muted)
                                .truncate()
                                .child(line),
                        ),
                )
                .child(
                    Button::new("mp-back-to-room")
                        .primary()
                        .tap_sm()
                        .label(tr("Open room"))
                        .on_click(cx.listener(|this, _, _, cx| this.room_step_in(cx))),
                )
                .into_any_element(),
        )
    }

    fn room_list(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let lobby = &self.rooms.lobby;
        if let Some(why) = &self.rooms.refused {
            return div()
                .text_size(px(13.))
                .text_color(p.text_muted)
                .child(refusal_text(why))
                .into_any_element();
        }
        if !lobby.rooms_loaded && lobby.rooms_error.is_none() {
            return v_flex()
                .rounded(px(6.))
                .border_1()
                .border_color(p.border)
                .children((0..2).map(|i| {
                    h_flex()
                        .h(px(64.))
                        .px(px(16.))
                        .gap(px(14.))
                        .items_center()
                        .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
                        .child(div().size(px(32.)).rounded_full().bg(p.elevated))
                        .child(div().h(px(14.)).w(px(220.)).rounded(px(4.)).bg(p.elevated))
                        .when(i == 0, |d| {
                            d.child(div().flex_1()).child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(p.text_muted)
                                    .child(tr("Loading rooms\u{2026}")),
                            )
                        })
                }))
                .into_any_element();
        }
        if lobby.rooms.is_empty() {
            let body = match &lobby.rooms_error {
                Some(_) => tr("The room list didn't load. It tries again in a few seconds."),
                None => tr("Create one, or join a private room with its invite code."),
            };
            return h_flex()
                .px(px(16.))
                .py(px(16.))
                .gap(px(14.))
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(p.border)
                .child(badge(IconName::Users, 36., p))
                .child(
                    v_flex()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tr("No open rooms")),
                        )
                        .child(div().text_size(px(13.)).text_color(p.text_muted).child(body)),
                )
                .into_any_element();
        }
        v_flex()
            .rounded(px(6.))
            .border_1()
            .border_color(p.border)
            .overflow_hidden()
            .children(
                lobby
                    .rooms
                    .iter()
                    .enumerate()
                    .map(|(i, r)| self.room_row(r, i == 0, p, cx)),
            )
            .into_any_element()
    }

    pub(super) fn room_row(
        &self,
        room: &RoomSummary,
        first: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tiles = self.rooms.tiles(room);
        let full = room.members >= room.max_members;
        let own = self.rooms.is_own_room(&room.code);
        let open = !tiles.is_empty() && self.rooms.expanded.as_deref() == Some(room.code.as_str());
        let (code, toggle) = (room.code.clone(), room.code.clone());
        let addons = if tiles.is_empty() {
            div()
                .flex_shrink_0()
                .text_size(px(13.))
                .text_color(p.text_placeholder)
                .child(tr("No addons"))
                .into_any_element()
        } else {
            h_flex()
                .id(SharedString::from(format!("mp-addons-{}", room.code)))
                .flex_shrink_0()
                .h(px(32.))
                .px(px(10.))
                .gap(px(6.))
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(if open { p.accent } else { p.border })
                .when(open, |d| d.bg(p.selected))
                .text_size(px(13.))
                .text_color(if open { p.text } else { p.text_muted })
                .cursor_pointer()
                .hover(move |s| s.border_color(p.accent).text_color(p.text))
                .child(Icon::new(IconName::Package).size(px(14.)))
                .child(trn(tiles.len(), "{count} addon", "{count} addons"))
                .child(
                    Icon::new(if open {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .size(px(14.)),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.room_toggle_addons(toggle.clone(), cx)))
                .into_any_element()
        };
        v_flex()
            .when(!first, |d| d.border_t_1().border_color(p.border_variant))
            .child(
                h_flex()
                    .px(px(16.))
                    .py(px(12.))
                    .gap(px(14.))
                    .items_center()
                    .child(self.face(&room.host.name, room.host.avatar.as_deref(), 36., p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(room.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.text_muted)
                                    .truncate()
                                    .child(room_meta(room)),
                            ),
                    )
                    .child(addons)
                    .when(full && !own, |d| {
                        d.child(Pill::new(tr("Full")).tone(Tone::Warning))
                    })
                    .child(if own {
                        Button::new(SharedString::from(format!("mp-open-{}", room.code)))
                            .primary()
                            .h(px(32.))
                            .px(px(18.))
                            .label(tr("Open room"))
                            .on_click(cx.listener(|this, _, _, cx| this.room_step_in(cx)))
                    } else {
                        Button::new(SharedString::from(format!("mp-join-{}", room.code)))
                            .outline()
                            .h(px(32.))
                            .px(px(18.))
                            .label(tr("Join"))
                            .disabled(self.rooms.busy())
                            .on_click(cx.listener(move |this, _, _, cx| this.room_open(code.clone(), cx)))
                    }),
            )
            .when(open, |d| {
                d.child(div().pl(px(66.)).pr(px(16.)).pb(px(14.)).child(self.addon_strip(
                    ("mp-row-addons", "mp-row-addons-more"),
                    &tiles,
                    &self.rooms.addons_scroll,
                    p.background,
                    p,
                    cx,
                )))
            })
            .into_any_element()
    }
}
