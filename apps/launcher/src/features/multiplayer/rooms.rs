use crate::features::online::look::{Art, banner_art, is_swofty, top_line, year_cover, year_of};
use crate::ui::kit::{self, Btn, DisplayText, find};
use crate::ui::motion::{self, Enter, Motion};
use crate::ui::scale::{font_px, px};
use crate::ui::tokens::space::{GAP, GUTTER};
use crate::ui::{Callout, Segmented};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::online::modules;
use swofty_core::online::multiplayer::client;
use swofty_core::online::multiplayer::types::RoomSummary;
use swofty_i18n::{tr, trc, trf, trn};

use super::model::*;
use crate::features::social::people::{Person, host_then_friends};
use crate::shell::{Page, Shell};
use crate::ui::badge;
use crate::ui::theme::{Palette, ScrollArea};

impl Shell {
    pub(crate) fn room_column(
        &mut self,
        width: f32,
        focused: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let error = self.rooms.error_on(Page::Multiplayer);
        let ad = self.page_ad(self.rooms.form_open(Page::Multiplayer), width, p);
        let head = self.room_head(width, focused, p, cx);
        v_flex()
            .size_full()
            .child(head)
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .scroll_y("mp-rooms")
                    .px(px(GUTTER))
                    .pb(px(GUTTER))
                    .gap(px(GAP))
                    .children(self.room_strip(Page::Multiplayer, p, cx))
                    .children(self.room_software_line().map(Callout::info))
                    .children(self.reading_strip(p, cx))
                    .when_some(self.rooms.notice.clone(), |d, n| {
                        d.child(div().text_size(font_px(13.)).text_color(p.text_muted).child(n))
                    })
                    .when_some(error, |d, e| {
                        d.child(div().text_size(font_px(13.)).text_color(p.error).child(e))
                    })
                    .child(self.room_list(width, p, cx))
                    .children(ad),
            )
            .into_any_element()
    }

    /// How far the read is that a room opened without a popup waits for, from an invite or a saved career, with its
    /// Cancel. A popup shows it on its own button.
    pub(super) fn reading_strip(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let r = self.rooms.read_shown.filter(|_| self.rooms.dialog.is_none())?;
        let cancel = Btn::new("mp-reading-cancel", tr("Cancel"), p)
            .small()
            .fit()
            .on_click(cx.listener(|this, _, _, cx| {
                this.rooms.cancel_start();
                cx.notify();
            }));
        Some(
            h_flex()
                .gap(px(10.))
                .items_center()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(super::fix::reading_line(&r))
                .child(cancel),
        )
    }

    fn room_head(&self, width: f32, focused: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let busy = self.rooms.occupied();
        let filter = self.rooms.list_filter;
        let pick = |f: RoomFilter| {
            let shell = cx.entity().downgrade();
            move |_: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |this, cx| {
                        this.rooms.list_filter = f;
                        cx.notify();
                    })
                    .ok();
            }
        };
        let tabs = Segmented::new("mp-filter", p)
            .item(tr("All rooms"), filter == RoomFilter::All, pick(RoomFilter::All))
            .item(
                tr("With friends"),
                filter == RoomFilter::WithFriends,
                pick(RoomFilter::WithFriends),
            )
            .item(
                tr("Ready to join"),
                filter == RoomFilter::Ready,
                pick(RoomFilter::Ready),
            );
        top_line(tr("Open rooms"))
            .flex_wrap()
            .child(tabs)
            .child(div().w(px(if width >= 1000. { 300. } else { 200. })).child(find(
                Input::new(&self.rooms.list_search).appearance(false),
                focused,
                p,
            )))
            .child(div().flex_1())
            .when(width >= 1100., |d| d.child(self.game_status(p)))
            .child(
                h_flex()
                    .ml_auto()
                    .flex_shrink_0()
                    .gap(px(12.))
                    .child(
                        Btn::new("mp-code-open", tr("Join with code"), p)
                            .icon(IconName::KeyRound)
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| this.room_open_code(window, cx))),
                    )
                    .child(
                        Btn::new("mp-create-open", tr("Create room"), p)
                            .go()
                            .icon(IconName::Plus)
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| this.room_open_create(window, cx))),
                    ),
            )
    }

    /// The room this launcher is in as a banner over the list of the page `here`.
    pub(super) fn room_strip(&self, here: Page, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let home = self.room_home()?;
        let state = self.rooms.state.as_ref()?;
        let name = state
            .room
            .as_ref()
            .map_or_else(|| tr("Room").to_owned(), |r| r.name.clone());
        let (title, open) = strip_words(here, home, &name);
        let line = self.room_strip_line(state);
        let art = banner_art(if home == Page::Coop {
            Art::Coop
        } else {
            Art::Multiplayer
        });
        let tint = if home == Page::Coop {
            hsla(209. / 360., 0.85, 0.66, 1.)
        } else {
            p.success
        };
        let people: Vec<Person> = state
            .members
            .iter()
            .map(|m| Person {
                id: m.id.clone(),
                name: m.name.clone(),
                avatar: m.avatar.clone(),
                host: m.host,
                friend: false,
                me: m.me,
            })
            .collect();
        let max = state
            .room
            .as_ref()
            .map_or(people.len(), |r| r.max_members as usize);
        let code = state
            .room
            .as_ref()
            .filter(|_| !state.phase.is_over())
            .map(|r| r.code.clone());
        let in_room: Vec<&str> = state.members.iter().map(|m| m.id.as_str()).collect();
        let invite = code
            .filter(|_| self.account.session.is_some() || crate::features::social::mock())
            .map(|code| self.invite_button(code, &in_room, p, cx));
        let faces = h_flex()
            .gap(px(4.))
            .items_center()
            .children(
                people
                    .iter()
                    .take(14)
                    .map(|who| self.person_avatar("mp-strip", who, 24., p, cx)),
            )
            .children(
                (people.len()..max.min(20))
                    .take(14usize.saturating_sub(people.len()))
                    .map(|_| {
                        div()
                            .size(px(24.))
                            .rounded_full()
                            .border_1()
                            .border_color(p.border)
                    }),
            );
        Some(
            h_flex()
                .relative()
                .flex_shrink_0()
                .overflow_hidden()
                .items_center()
                .gap(px(20.))
                .p(px(20.))
                .rounded(px(12.))
                .bg(p.background.blend(tint.opacity(0.16)))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .opacity(0.3)
                        .child(img(art).size_full().object_fit(ObjectFit::Cover)),
                )
                .child(
                    v_flex()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .gap(px(6.))
                        .child(div().display(30.).truncate().child(title))
                        .child(
                            div()
                                .text_size(font_px(14.))
                                .text_color(p.text_muted)
                                .truncate()
                                .child(line),
                        )
                        .child(faces),
                )
                .child(
                    h_flex()
                        .relative()
                        .gap(px(8.))
                        .flex_shrink_0()
                        .child(
                            Btn::new("mp-back-to-room", open, p)
                                .go()
                                .on_click(cx.listener(|this, _, _, cx| this.room_step_in(cx))),
                        )
                        .children(invite)
                        .child(
                            Btn::new("mp-strip-leave", tr("Leave room"), p)
                                .disabled(self.rooms.leaving)
                                .on_click(cx.listener(|this, _, _, cx| this.room_leave(cx))),
                        ),
                )
                .into_any_element(),
        )
    }

    fn room_list(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let lobby = &self.rooms.lobby;
        if let Some(at) = modules::progress(client::MODULE) {
            return list_loading(downloading(at), p);
        }
        if let Some(why) = &self.rooms.refused {
            return v_flex()
                .items_start()
                .gap(px(10.))
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(refusal_text(why))
                .when(client::broke_off(), |d| {
                    d.child(
                        Btn::new("mp-load-again", tr("Try again"), p).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.rooms.load_again();
                                cx.notify();
                            },
                        )),
                    )
                })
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
            return kit::none(tr("No open rooms right now"), body, None, p).into_any_element();
        }
        let query = self.rooms.list_search.read(cx).value().trim().to_lowercase();
        let shown: Vec<&RoomSummary> = lobby
            .rooms
            .iter()
            .filter(|r| {
                query.is_empty()
                    || r.name.to_lowercase().contains(&query)
                    || r.host.name.to_lowercase().contains(&query)
                    || r.category.to_lowercase().contains(&query)
            })
            .filter(|r| match self.rooms.list_filter {
                RoomFilter::All => true,
                RoomFilter::WithFriends => r.players.iter().any(|x| x.friend),
                RoomFilter::Ready => self.room_ready(r),
            })
            .collect();
        if shown.is_empty() {
            return kit::surface(p)
                .child(kit::none(
                    tr("No room matches"),
                    tr("Try another search, or show all rooms."),
                    None,
                    p,
                ))
                .into_any_element();
        }
        let narrow = width < 900.;
        let head = h_flex()
            .h(px(36.))
            .px(px(16.))
            .gap(px(14.))
            .items_center()
            .text_size(font_px(12.))
            .text_color(p.text_placeholder)
            .child(
                div()
                    .w(px(COVER_W))
                    .whitespace_nowrap()
                    .child(trc("column", "Season")),
            )
            .child(div().flex_1().min_w_0().child(tr("Track")))
            .when(!narrow, |d| d.child(div().w(px(HOST_W)).child(tr("Host"))))
            .child(div().w(px(SEATS_W)).child(tr("Drivers")))
            .when(!narrow, |d| d.child(div().w(px(WHO_W)).child(tr("Who's in"))))
            .child(div().w(px(ADDONS_W)).child(tr("Addons")))
            .child(div().w(px(JOIN_W)));
        v_flex()
            .child(head)
            .child(
                kit::surface(p).overflow_hidden().children(
                    shown
                        .into_iter()
                        .enumerate()
                        .map(|(i, r)| self.room_row(r, i, narrow, p, cx)),
                ),
            )
            .into_any_element()
    }

    pub(super) fn room_ready(&self, room: &RoomSummary) -> bool {
        match self.rooms.fit(room) {
            Fit::Joins { installs, .. } => installs == 0,
            Fit::Unknown => self.rooms.tiles(room).is_empty(),
            Fit::Blocked(_) => false,
        }
    }

    fn room_row(
        &self,
        room: &RoomSummary,
        index: usize,
        narrow: bool,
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
        let year = year_of(&room.name).or_else(|| year_of(&room.category));
        let cover = match &year {
            Some(y) => year_cover(
                y,
                is_swofty(&room.name) || is_swofty(&room.category),
                COVER_W,
                30.,
                p,
            ),
            None => div()
                .w(px(COVER_W))
                .h(px(30.))
                .flex_shrink_0()
                .rounded(px(5.))
                .bg(p.hover)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(IconName::Flag).size(px(14.)).text_color(p.success)),
        };
        let series = if room.mode.is_race() {
            tr("Race")
        } else {
            tr("Career")
        };
        let ready = match self.rooms.fit(room) {
            Fit::Joins { installs: 0, .. } | Fit::Unknown if tiles.is_empty() => {
                div().text_color(p.text_placeholder).child(tr("No addons"))
            }
            Fit::Joins { installs: 0, .. } => div().text_color(p.text_muted).child(tr("Ready")),
            Fit::Joins { installs, .. } => div()
                .text_color(p.warning)
                .child(trf!("{count} to turn on", count = installs)),
            Fit::Blocked(_) => div().text_color(p.warning).child(tr("Can't join")),
            Fit::Unknown => {
                div()
                    .text_color(p.text_muted)
                    .child(trn(tiles.len(), "{count} addon", "{count} addons"))
            }
        };
        let addons = h_flex()
            .id(SharedString::from(format!("mp-addons-{}", room.code)))
            .w(px(ADDONS_W))
            .gap(px(4.))
            .items_center()
            .text_size(font_px(13.))
            .child(ready)
            .when(!tiles.is_empty(), |d| {
                d.cursor_pointer()
                    .child(
                        Icon::new(if open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .size(px(13.))
                        .text_color(p.text_placeholder),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.room_toggle_addons(toggle.clone(), cx)))
            });
        let action = if own {
            Btn::new(
                SharedString::from(format!("mp-open-{}", room.code)),
                tr("Open"),
                p,
            )
            .go()
            .small()
            .on_click(cx.listener(|this, _, _, cx| this.room_step_in(cx)))
        } else {
            Btn::new(
                SharedString::from(format!("mp-join-{}", room.code)),
                tr("Join"),
                p,
            )
            .go()
            .small()
            .disabled(self.rooms.occupied() || full)
            .on_click(cx.listener(move |this, _, _, cx| this.room_open(code.clone(), cx)))
        };
        let seats = div().w(px(SEATS_W)).flex_shrink_0().child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    div()
                        .text_size(font_px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{}/{}", room.members, room.max_members)),
                )
                .child(
                    div().h(px(4.)).w(px(56.)).rounded(px(2.)).bg(p.hover).child(
                        div()
                            .h_full()
                            .rounded(px(2.))
                            .bg(if full { p.warning } else { p.success })
                            .spring_to(
                                SharedString::from(format!("mp-seats-fill-{}", room.code)),
                                (room.members as f32 / room.max_members.max(1) as f32).clamp(0., 1.),
                                None,
                                motion::gentle(),
                                |el, v| el.w(relative(v.clamp(0., 1.))),
                            ),
                    ),
                ),
        );
        let strip = open.then(|| {
            div().px(px(16.)).pb(px(12.)).child(self.addon_strip(
                ("mp-row-addons", "mp-row-addons-more"),
                &tiles,
                &self.rooms.addons_scroll,
                p.surface,
                p,
                cx,
            ))
        });
        let line = h_flex()
            .h(px(46.))
            .px(px(16.))
            .gap(px(14.))
            .items_center()
            .child(cover)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .items_baseline()
                    .child(
                        div()
                            .truncate()
                            .text_size(font_px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(room.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .child(series),
                    ),
            )
            .when(!narrow, |d| {
                d.child(
                    h_flex()
                        .w(px(HOST_W))
                        .gap(px(8.))
                        .items_center()
                        .child(self.person_avatar(&format!("{key}-host"), &host, 22., p, cx))
                        .child(
                            div()
                                .truncate()
                                .text_size(font_px(13.))
                                .text_color(p.text_muted)
                                .child(host.name.clone()),
                        ),
                )
            })
            .child(seats)
            .when(!narrow, |d| {
                d.child(
                    div()
                        .w(px(WHO_W))
                        .flex_shrink_0()
                        .child(self.people_stack(&key, &people, p.surface, p, cx)),
                )
            })
            .child(addons)
            .child(div().w(px(JOIN_W)).flex().justify_end().child(action));
        v_flex()
            .when(index > 0, |d| d.border_t_1().border_color(p.border_variant))
            .child(line)
            .children(strip)
            .enter_nth(SharedString::from(key), index, Enter::RISE)
    }
}

const COVER_W: f32 = 52.;
const HOST_W: f32 = 190.;
const SEATS_W: f32 = 112.;
const WHO_W: f32 = 170.;
const ADDONS_W: f32 = 120.;
const JOIN_W: f32 = 76.;

/// A rooms page's list while its first read is out: two placeholder rows and what is loading.
pub(super) fn list_loading(what: impl Into<SharedString>, p: Palette) -> AnyElement {
    let what = what.into();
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
                    d.child(div().flex_1()).child(
                        div()
                            .text_size(font_px(13.))
                            .text_color(p.text_muted)
                            .child(what.clone()),
                    )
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
                        .text_size(font_px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(body)),
        )
        .into_any_element()
}
