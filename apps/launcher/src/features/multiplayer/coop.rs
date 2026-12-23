//! The Co-op page's list: the two ways into a career room and the player's saved careers. What it says is worked
//! out in [`super::career`].

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::online::modules;
use swofty_core::online::multiplayer::client;
use swofty_core::online::multiplayer::types::Career;
use swofty_i18n::{tr, trf};

use super::career::{Listing, Offer, Pick, career_title, outdated_lines, partner, pickable};
use super::model::downloading;
use super::rooms::{list_loading, list_note};
use crate::features::online::look::top_line;
use crate::features::online::look::year_cover;
use crate::features::social::people::Person;
use crate::shell::{Page, Shell};
use crate::ui::Callout;
use crate::ui::format::capitalised;
use crate::ui::kit::{self, Btn, DisplayText, Look, find};
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::{Palette, ScrollArea};
use crate::ui::tokens::space::{GAP, GUTTER};
use gpui_kit::component::input::Input;

impl Shell {
    /// Opens the Co-op page with career `id` marked in its list, once the list has it; one it doesn't list just
    /// opens the page.
    pub(crate) fn open_coop_career(&mut self, id: String, cx: &mut Context<Self>) {
        self.rooms.careers.focus = Some(id);
        self.open_page(Page::Coop, cx);
        if self.navigation.page != Page::Coop {
            self.rooms.careers.focus = None;
        }
    }

    /// The Co-op page: the header with the partner's code and the new career, the careers as cards, the strip
    /// about Co-op addons.
    pub(crate) fn coop_column(
        &mut self,
        width: f32,
        focused: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.rooms.careers.settle_focus();
        let careers = &self.rooms.careers;
        let listing = careers.listing();
        let elsewhere = self.room_home().is_some_and(|home| home != Page::Coop);
        let error = self.rooms.error_on(Page::Coop);
        let refused = careers.refused.as_deref().map(capitalised);
        let failed = match listing {
            Listing::Careers(_) => careers.error.as_deref().map(capitalised),
            _ => None,
        };
        let busy = self.rooms.occupied() || careers.offer() != Offer::Ready;
        let ad = self.page_ad(self.rooms.form_open(Page::Coop), width, p);
        let head = top_line(tr("Co-op careers"))
            .child(div().flex_1())
            .when(width >= 1100., |d| d.child(self.game_status(p)))
            .when(!elsewhere, |d| {
                d.child(div().w(px(250.)).child(find(
                    Input::new(&self.rooms.code).appearance(false),
                    focused,
                    p,
                )))
                .child(
                    Btn::new("coop-code-join", tr("Join"), p)
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.rooms.careers.offer() == Offer::Ready {
                                this.room_join_code(window, cx);
                            }
                        })),
                )
                .child(
                    Btn::new("coop-new", tr("New career"), p)
                        .go()
                        .icon(IconName::Plus)
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, window, cx| this.coop_start(Pick::New, window, cx))),
                )
            });
        let body = v_flex()
            .flex_1()
            .min_h_0()
            .scroll_y("coop-page")
            .px(px(GUTTER))
            .pb(px(GUTTER))
            .gap(px(GAP))
            .children(self.room_strip(Page::Coop, p, cx))
            .children(self.room_software_line().map(Callout::info))
            .when_some(self.rooms.notice.clone(), |d, n| {
                d.child(div().text_size(font_px(13.)).text_color(p.text_muted).child(n))
            })
            .children(refused.map(Callout::error))
            .when_some(error, |d, e| {
                d.child(div().text_size(font_px(13.)).text_color(p.error).child(e))
            })
            .child(self.coop_list(width, elsewhere, busy, p, cx))
            .children(failed.map(Callout::error))
            .child(self.coop_addons_banner(p, cx))
            .children(ad);
        v_flex().size_full().child(head).child(body).into_any_element()
    }

    fn coop_addons_banner(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let tint = p.tab_coop;
        h_flex()
            .id("coop-addons-banner")
            .flex_shrink_0()
            .w_full()
            .px(px(16.))
            .py(px(14.))
            .gap(px(16.))
            .items_center()
            .rounded(px(12.))
            .bg(p.surface.blend(p.error.opacity(0.14)))
            .child(
                div()
                    .size(px(56.))
                    .flex_shrink_0()
                    .rounded(px(12.))
                    .bg(p.error.opacity(0.2))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(IconName::Puzzle).size(px(26.)).text_color(p.error)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(div().display(24.).child(tr("Play Co-op with addons")))
                    .child(div().text_size(font_px(14.)).text_color(p.text_muted).child(tr(
                        "Addons marked Co-op work in Co-op careers, and your partner gets the same ones automatically.",
                    ))),
            )
            .child(
                Btn::new("coop-addons-browse", tr("Browse Co-op addons"), p)
                    .look(Look::Tint(p.hover, p.text))
                    .on_click(cx.listener(|this, _, _, cx| this.show_coop_addons(cx))),
            )
            .when(false, |d| d.border_color(tint))
    }

    fn coop_list(
        &self,
        width: f32,
        elsewhere: bool,
        busy: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(at) = modules::progress(client::MODULE) {
            return list_loading(downloading(at), p);
        }
        let list = match self.rooms.careers.listing() {
            Listing::Loading => return list_loading(tr("Loading careers\u{2026}"), p),
            Listing::Outdated => {
                let [title, body] = outdated_lines(self.room_here().own_fix);
                return list_note(IconName::Lock, title.to_owned(), body, p);
            }
            Listing::Refused(why) => {
                return list_note(
                    IconName::Lock,
                    capitalised(why),
                    tr("The page asks again by itself, and when you press Refresh."),
                    p,
                );
            }
            Listing::Empty => {
                return v_flex()
                    .gap(px(GAP))
                    .child(kit::none(
                        tr("No careers yet"),
                        tr("Start a new career, or join your partner's with its invite code."),
                        None,
                        p,
                    ))
                    .into_any_element();
            }
            Listing::Careers(list) => list,
        };
        let now = crate::services::game::now_secs() as u64;
        let cols: u16 = if width >= 1250. {
            3
        } else if width >= 800. {
            2
        } else {
            1
        };
        let new = (!elsewhere).then(|| {
            v_flex()
                .id("coop-new-card")
                .min_h(px(142.))
                .items_center()
                .justify_center()
                .gap(px(6.))
                .rounded(px(12.))
                .border_1()
                .border_dashed()
                .border_color(p.border)
                .when(!busy, |d| {
                    d.cursor_pointer().hover(move |s| s.border_color(p.accent))
                })
                .when(busy, |d| d.opacity(0.5))
                .child(
                    div()
                        .size(px(54.))
                        .rounded(px(12.))
                        .bg(p.selected)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(IconName::Plus).size(px(26.)).text_color(p.accent_hover)),
                )
                .child(div().display(24.).child(tr("New career")))
                .child(
                    div()
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(tr("Pick a season and a partner")),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    if !this.rooms.occupied() {
                        this.coop_start(Pick::New, window, cx)
                    }
                }))
                .enter_nth("coop-new-in", list.len(), Enter::RISE)
        });
        div()
            .w_full()
            .grid()
            .grid_cols(cols)
            .gap(px(14.))
            .children(
                list.iter()
                    .enumerate()
                    .map(|(i, c)| self.coop_row(c, i, elsewhere, now, p, cx)),
            )
            .children(new)
            .into_any_element()
    }

    /// Who a saved career is with: the partner's picture and name, which open their profile, or the plain title
    /// while the list doesn't tell who the partner is. `dim` greys it for a career another room has open.
    fn coop_title(&self, career: &Career, dim: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let colour = if dim { p.text_placeholder } else { p.text };
        let Some(partner) = partner(career) else {
            return div()
                .display_bold(22.)
                .text_color(colour)
                .truncate()
                .child(career_title(career))
                .into_any_element();
        };
        let who = Person::from(partner);
        let key = format!("coop-{}", career.career_id);
        h_flex()
            .min_w_0()
            .gap(px(8.))
            .items_center()
            .display_bold(22.)
            .text_color(colour)
            .child(div().flex_shrink_0().child(tr("With")))
            .child(self.person_avatar(&key, &who, 22., p, cx))
            .child(self.person_name(&key, &who, (22., colour), p, cx))
            .into_any_element()
    }

    /// A saved career as a card. The room server says which ones the player started, and only those have a
    /// delete button; it refuses anyone else whatever the launcher offers. One that a room has open can't be
    /// continued in a second room, so its card is greyed with the room first in its line.
    fn coop_row(
        &self,
        career: &Career,
        index: usize,
        elsewhere: bool,
        now: u64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let careers = &self.rooms.careers;
        let id = career.career_id.as_str();
        let open = !pickable(career);
        let own = career
            .room
            .as_deref()
            .is_some_and(|code| self.rooms.is_own_room(code));
        let busy = self.rooms.occupied() || careers.offer() != Offer::Ready;
        let starting = (self.rooms.starting.is_some() && careers.pick == Pick::Saved(id.to_owned()))
            || careers.preparing.as_deref() == Some(id);
        let focused = careers.focus.as_deref() == Some(id);
        let addons = career.owned.then(|| {
            let ask = id.to_owned();
            Btn::icon_only(
                SharedString::from(format!("coop-addons-{id}")),
                IconName::Puzzle,
                p,
            )
            .small()
            .look(Look::Plain)
            .tooltip(tr("Update addons"))
            .disabled(open || busy || elsewhere)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.career_addons_open(ask.clone(), cx);
            }))
        });
        let edit = career.owned.then(|| {
            let ask = id.to_owned();
            Btn::icon_only(
                SharedString::from(format!("coop-edit-{id}")),
                IconName::SquarePen,
                p,
            )
            .small()
            .look(Look::Plain)
            .tooltip(tr("Change the calendar and the drivers' seats"))
            .on_click(cx.listener(move |this, _, _, cx| this.career_edit_open(ask.clone(), cx)))
        });
        let delete = career.owned.then(|| {
            let ask = id.to_owned();
            Btn::icon_only(
                SharedString::from(format!("coop-delete-{id}")),
                IconName::Trash,
                p,
            )
            .small()
            .look(Look::Plain)
            .tooltip(tr("Delete this career"))
            .disabled(careers.deleting.is_some() || own)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.room_delete_career(ask.clone(), window, cx);
            }))
        });
        let play = if own {
            Btn::new(SharedString::from(format!("coop-open-{id}")), tr("Open room"), p)
                .go()
                .small()
                .on_click(cx.listener(|this, _, _, cx| this.room_step_in(cx)))
        } else {
            let pick = Pick::Saved(id.to_owned());
            Btn::new(
                SharedString::from(format!("coop-continue-{id}")),
                if starting {
                    tr("Starting\u{2026}")
                } else {
                    tr("Continue")
                },
                p,
            )
            .go()
            .small()
            .disabled(open || busy || elsewhere || careers.preparing.is_some())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.coop_start(pick.clone(), window, cx);
            }))
        };
        let year = career
            .setup
            .as_ref()
            .and_then(|s| s.get("start_year")?.as_u64())
            .map(|y| y.to_string());
        let kind_line = super::career_set::career_kind_line(career);
        let year = year.or_else(|| {
            kind_line
                .as_deref()
                .and_then(crate::features::online::look::year_of)
        });
        let swofty = kind_line
            .as_deref()
            .is_some_and(|k| k.to_ascii_lowercase().contains("progressive"));
        let cover = match &year {
            Some(y) => year_cover(y, swofty, 78., 142., p).rounded_r(px(0.)),
            None => div()
                .w(px(78.))
                .h(px(142.))
                .flex_shrink_0()
                .bg(p.hover)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(if open && !own {
                        IconName::Lock
                    } else {
                        IconName::Trophy
                    })
                    .size(px(26.))
                    .text_color(p.text_muted),
                ),
        };
        let stat = |value: String, label: &'static str| {
            v_flex()
                .gap(px(1.))
                .child(div().display_bold(20.).whitespace_nowrap().child(value))
                .child(
                    div()
                        .text_size(font_px(12.))
                        .text_color(p.text_muted)
                        .child(label),
                )
        };
        let played = if career.updated_at > 0 {
            crate::ui::format::ago(now.saturating_sub(career.updated_at) as f64)
        } else {
            "\u{2014}".to_owned()
        };
        let sub = match (&career.room, kind_line) {
            (Some(code), Some(k)) => format!("{} \u{00b7} {k}", trf!("Open in room {code}", code = code)),
            (Some(code), None) => trf!("Open in room {code}", code = code),
            (None, Some(k)) => k,
            (None, None) => String::new(),
        };
        h_flex()
            .min_h(px(142.))
            .overflow_hidden()
            .rounded(px(12.))
            .bg(p.surface)
            .when(focused, |d| d.bg(p.selected))
            .when(open && !own, |d| d.opacity(0.7))
            .child(cover)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .p(px(12.))
                    .pl(px(14.))
                    .gap(px(8.))
                    .child(
                        v_flex()
                            .gap(px(1.))
                            .child(self.coop_title(career, open && !own, p, cx))
                            .child(
                                div()
                                    .text_size(font_px(13.))
                                    .text_color(p.text_placeholder)
                                    .truncate()
                                    .child(sub),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(px(20.))
                            .child(stat(played, tr("Last played")))
                            .child(stat(career.version.to_string(), tr("Save slot")))
                            .child(stat(
                                career
                                    .addons
                                    .as_ref()
                                    .map_or_else(|| tr("None").to_owned(), |s| s.count.to_string()),
                                tr("Addons"),
                            )),
                    )
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .items_center()
                            .children(addons)
                            .children(edit)
                            .children(delete)
                            .child(div().flex_1())
                            .child(play),
                    ),
            )
            .enter_nth(SharedString::from(format!("coop-in-{id}")), index, Enter::RISE)
    }
}
