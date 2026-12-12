use crate::ui::scale::{Hit, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::online::multiplayer::types::RoomSummary;
use swofty_i18n::{tr, trf, trn};

use super::model::*;
use crate::features::social::people::{Person, host_then_friends};
use crate::shell::{Page, Shell};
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
        let error = self.rooms.error_on(Page::Multiplayer);
        // In a co-op room the page offers no room of its own: the strip says where the player is.
        let elsewhere = self.room_home().is_some_and(|home| home != Page::Multiplayer);
        v_flex()
            .gap(px(12.))
            .children(self.room_strip(Page::Multiplayer, p, cx))
            .when(!elsewhere, |d| d.child(self.room_actions(p, cx)))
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
        let busy = self.rooms.occupied();
        h_flex()
            .gap(px(12.))
            .flex_wrap()
            .child(
                action_card(
                    "mp-create-open",
                    IconName::Plus,
                    tr("Create room"),
                    Some(tr("Host a lobby, public or private")),
                    (true, busy),
                    p,
                )
                .on_click(cx.listener(|this, _, window, cx| this.room_open_create(window, cx))),
            )
            .child(
                action_card(
                    "mp-code-open",
                    IconName::KeyRound,
                    tr("Join with code"),
                    Some(tr("Join a private room with its invite code")),
                    (false, busy),
                    p,
                )
                .on_click(cx.listener(|this, _, window, cx| this.room_open_code(window, cx))),
            )
    }

    /// The room this launcher is in, over the list of the page `here`: the room by name on the page it lives
    /// under while the player is on its list, and on the other rooms page which page has it.
    pub(super) fn room_strip(&self, here: Page, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let home = self.room_home()?;
        let state = self.rooms.state.as_ref()?;
        let name = state
            .room
            .as_ref()
            .map_or_else(|| tr("Room").to_owned(), |r| r.name.clone());
        let (title, open) = strip_words(here, home, &name);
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
                                .child(title),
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
                        .label(open)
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
            return list_loading(tr("Loading rooms\u{2026}"), p);
        }
        if lobby.rooms.is_empty() {
            let body = match &lobby.rooms_error {
                Some(_) => tr("The room list didn't load. It tries again in a few seconds."),
                None => tr("Create one, or join a private room with its invite code."),
            };
            return list_note(IconName::Users, tr("No open rooms").to_owned(), body, p);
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
        let key = format!("mp-room-{}", room.code);
        let mut people: Vec<Person> = room.players.iter().map(Person::from).collect();
        host_then_friends(&mut people, |x| self.person_friend(x));
        let host = people.iter().find(|x| x.host).cloned().unwrap_or_else(|| Person {
            id: room.host.id.clone(),
            name: room.host.name.clone(),
            avatar: room.host.avatar.clone(),
            host: true,
            ..Person::default()
        });
        let meta = if people.is_empty() {
            div()
                .text_size(px(12.))
                .text_color(p.text_muted)
                .truncate()
                .child(room_meta(room))
                .into_any_element()
        } else {
            h_flex()
                .min_w_0()
                .gap(px(10.))
                .items_center()
                .child(self.people_stack(&key, &people, p.background, p, cx))
                .child(self.people_names(&key, &people, p, cx))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .text_color(p.text_placeholder)
                        .child(format!("\u{00b7} {}", room_meta_players(room))),
                )
                .into_any_element()
        };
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
                    .child(self.person_avatar(&format!("{key}-host"), &host, 36., p, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(room.name.clone()),
                            )
                            .child(meta),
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
                            .disabled(self.rooms.occupied())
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

/// One of a rooms page's ways in, as a card: `primary` for the page's main one, and `busy` dims it while the
/// launcher is opening a room or in one. Its click is the caller's.
pub(super) fn action_card(
    id: &'static str,
    icon: IconName,
    title: &'static str,
    body: Option<&'static str>,
    (primary, busy): (bool, bool),
    p: Palette,
) -> Stateful<Div> {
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
                .child(
                    Icon::new(icon)
                        .size(px(20.))
                        .text_color(if primary { p.on_accent } else { p.text }),
                ),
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
                .when_some(body, |d, body| {
                    d.child(
                        div()
                            .text_size(px(13.))
                            .text_color(p.text_muted)
                            .truncate()
                            .child(body),
                    )
                }),
        )
        .child(
            Icon::new(IconName::ChevronRight)
                .size(px(16.))
                .text_color(p.text_placeholder),
        )
}

/// A rooms page's list while its first read is out: two placeholder rows and what is loading.
pub(super) fn list_loading(what: &'static str, p: Palette) -> AnyElement {
    v_flex()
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
                    d.child(div().flex_1())
                        .child(div().text_size(px(13.)).text_color(p.text_muted).child(what))
                })
        }))
        .into_any_element()
}

/// What stands where a rooms page's list would be when it has nothing to list: a headline and one line under
/// it.
pub(super) fn list_note(icon: IconName, title: String, body: &'static str, p: Palette) -> AnyElement {
    h_flex()
        .px(px(16.))
        .py(px(16.))
        .gap(px(14.))
        .items_center()
        .rounded(px(6.))
        .border_1()
        .border_color(p.border)
        .child(badge(icon, 36., p))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(div().text_size(px(13.)).text_color(p.text_muted).child(body)),
        )
        .into_any_element()
}
