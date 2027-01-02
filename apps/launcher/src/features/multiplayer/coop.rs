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

use super::career::{Listing, Offer, Pick, career_title, open_elsewhere, outdated_lines, partner, pickable};
use super::model::{Start, downloading};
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

/// A career card's least height and the width of the season's picture on it.
const CARD_H: f32 = 142.;
const COVER_W: f32 = 78.;
const CARD_GAP: f32 = 14.;
/// Between the buttons in one row of a card.
const BUTTON_GAP: f32 = 6.;

/// How many cards stand side by side on a page `width` wide.
fn columns(width: f32) -> u16 {
    if width >= 1250. {
        3
    } else if width >= 800. {
        2
    } else {
        1
    }
}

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
            .children(self.reading_strip(p, cx))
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
        let new = (!elsewhere).then(|| {
            v_flex()
                .id("coop-new-card")
                .min_h(px(CARD_H))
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
            .grid_cols(columns(width))
            .gap(px(CARD_GAP))
            .children(
                list.iter()
                    .enumerate()
                    .map(|(i, c)| self.coop_row(c, i, elsewhere, now, p, cx)),
            )
            .children(new)
            .into_any_element()
    }

    /// Who a saved career is with: the partner's picture and name, which open their profile, or the plain title
    /// while the list doesn't tell who the partner is.
    fn coop_title(&self, career: &Career, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let colour = p.text;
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

    /// A saved career as a card. The room server says which ones the player started, and only those have the
    /// buttons for its addons, its calendar and seats, and to delete it, which stands a row away from the others;
    /// it refuses anyone else whatever the launcher offers. One that a room has open can't be
    /// continued in a second room, so its card joins that room, or takes its host back into it.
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
            Btn::new(SharedString::from(format!("coop-addons-{id}")), tr("Addons"), p)
                .icon(IconName::Puzzle)
                .small()
                .fit()
                .tooltip(tr("Update addons"))
                .disabled(open || busy || elsewhere)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.career_addons_open(ask.clone(), cx);
                }))
        });
        let edit = career.owned.then(|| {
            let ask = id.to_owned();
            Btn::new(
                SharedString::from(format!("coop-edit-{id}")),
                tr("Edit career"),
                p,
            )
            .icon(IconName::SquarePen)
            .small()
            .fit()
            .tooltip(tr("Change the calendar and the drivers' seats"))
            .on_click(cx.listener(move |this, _, _, cx| this.career_edit_open(ask.clone(), cx)))
        });
        let delete = career.owned.then(|| {
            let ask = id.to_owned();
            Btn::new(SharedString::from(format!("coop-delete-{id}")), tr("Delete"), p)
                .icon(IconName::Trash)
                .small()
                .fit()
                .ghost()
                .tooltip(tr("Delete this career"))
                .disabled(careers.deleting.is_some() || own)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.room_delete_career(ask.clone(), window, cx);
                }))
        });
        let me = self.account.session.as_ref().and_then(|s| s.id.as_deref());
        let away = open_elsewhere(career, own, me);
        let play = if own {
            Btn::new(SharedString::from(format!("coop-open-{id}")), tr("Open room"), p)
                .go()
                .small()
                .on_click(cx.listener(|this, _, _, cx| this.room_step_in(cx)))
        } else if let Some(away) = &away {
            let (code, mine) = (away.code.clone(), away.mine);
            let joining = self.rooms.starting.as_deref() == Some(code.as_str());
            Btn::new(
                SharedString::from(format!("coop-join-{id}")),
                if joining {
                    tr("Starting\u{2026}")
                } else if mine {
                    tr("Rejoin")
                } else {
                    tr("Join room")
                },
                p,
            )
            .go()
            .small()
            .disabled(busy || elsewhere || careers.preparing.is_some())
            .on_click(cx.listener(move |this, _, window, cx| {
                let code = code.clone();
                let start = if mine {
                    Start::Return(code)
                } else {
                    Start::Join(code)
                };
                this.room_play(start, window, cx);
            }))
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
            Some(y) => year_cover(y, swofty, COVER_W, CARD_H, p)
                .h_auto()
                .rounded_r(px(0.)),
            None => div()
                .w(px(COVER_W))
                .flex_shrink_0()
                .bg(p.hover)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(IconName::Trophy).size(px(26.)).text_color(p.text_muted)),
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
        // A lost connection is the whole line, and wraps where it is too long for the card.
        let held = away.as_ref().is_some_and(|a| a.held);
        let room_line = away.map(|a| a.line).or_else(|| {
            career
                .room
                .as_ref()
                .map(|code| trf!("Open in room {code}", code = code))
        });
        let sub = match (room_line, kind_line.filter(|_| !held)) {
            (Some(room), Some(k)) => format!("{room} \u{00b7} {k}"),
            (Some(room), None) => room,
            (None, Some(k)) => k,
            (None, None) => String::new(),
        };
        h_flex()
            .items_stretch()
            .min_h(px(CARD_H))
            .overflow_hidden()
            .rounded(px(12.))
            .bg(p.surface)
            .when(focused, |d| d.bg(p.selected))
            .child(cover)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .p(px(12.))
                    .pl(px(14.))
                    .gap(px(8.))
                    .child(
                        v_flex().gap(px(1.)).child(self.coop_title(career, p, cx)).child(
                            div()
                                .text_size(font_px(13.))
                                .text_color(p.text_placeholder)
                                .when(!held, |d| d.truncate())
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
                    .when(career.owned, |d| {
                        d.child(
                            h_flex()
                                .flex_wrap()
                                .gap(px(BUTTON_GAP))
                                .children(addons)
                                .children(edit),
                        )
                    })
                    .child(
                        h_flex()
                            .mt_auto()
                            .gap(px(BUTTON_GAP))
                            .items_center()
                            .children(delete)
                            .child(div().flex_1())
                            .child(play),
                    ),
            )
            .enter_nth(SharedString::from(format!("coop-in-{id}")), index, Enter::RISE)
    }
}

#[cfg(test)]
mod tests {
    use super::{BUTTON_GAP, CARD_GAP, COVER_W, columns};
    use crate::ui::scale::{MIN_WINDOW_WIDTH, PC_SCALE, PC_TEXT, TV_SCALE, content_width};
    use crate::ui::tokens::space::GUTTER;

    /// Every language's own words for `keys`, English first. Read from the files, as the chosen language is one for
    /// all tests.
    fn words<const N: usize>(keys: [&str; N]) -> Vec<(String, [String; N])> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packages/i18n/locales");
        let mut all = vec![("en".to_owned(), keys.map(str::to_owned))];
        for file in std::fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            if name == "en" {
                continue;
            }
            let texts: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let own = keys.map(|key| {
                let text = texts[key].as_str();
                text.unwrap_or_else(|| panic!("{name} has no {key:?}")).to_owned()
            });
            all.push((name, own));
        }
        assert!(all.len() > 1);
        all
    }

    /// At least as wide as a small button with `text` is drawn: its sides, and an icon with its gap.
    fn button(text: &str, icon: bool, text_scale: f32) -> f32 {
        let em = 14. * text_scale;
        let letters: f32 = text
            .chars()
            .map(|c| if c >= '\u{1100}' { em } else { em * 0.62 })
            .sum();
        28. + letters + if icon { 24. } else { 0. }
    }

    /// The room for a row of buttons on a card, in a window `window` pixels wide.
    fn room(window: f32, scale: f32) -> f32 {
        let page = content_width(window, scale) - 2. * GUTTER;
        let cols = f32::from(columns(page));
        (page - (cols - 1.) * CARD_GAP) / cols - COVER_W - 26.
    }

    #[test]
    fn why_a_room_cant_be_joined_is_said_in_every_language() {
        for (language, texts) in words([
            "Leave your room first, then join this one.",
            "A room is already opening. Wait a moment, then join again.",
            "Your last room is still closing. Try again in a moment.",
        ]) {
            assert!(texts.iter().all(|t| !t.is_empty()), "{language}");
        }
    }

    #[test]
    fn a_cards_buttons_fit_the_narrowest_window_in_every_language() {
        let room = room(MIN_WINDOW_WIDTH, PC_SCALE);
        let keys = [
            "Addons",
            "Edit career",
            "Delete",
            "Continue",
            "Join room",
            "Rejoin",
        ];
        for (language, [addons, edit, delete, go @ ..]) in words(keys) {
            let first = button(&addons, true, PC_TEXT) + BUTTON_GAP + button(&edit, true, PC_TEXT);
            assert!(first <= room, "{language}: {first} in {room}");
            // Free room between them, so that Delete stands apart from the card's other button too.
            for go in go {
                let last = button(&delete, true, PC_TEXT) + 60. + button(&go, false, PC_TEXT);
                assert!(last <= room, "{language}: {go} is {last} in {room}");
            }
        }
    }

    #[test]
    fn no_button_is_cut_off_where_cards_are_at_their_narrowest() {
        let narrowest = |scale: f32| {
            (MIN_WINDOW_WIDTH as u32..2600)
                .map(|w| room(w as f32, scale))
                .fold(f32::MAX, f32::min)
        };
        for (scale, text) in [(PC_SCALE, PC_TEXT), (TV_SCALE, 1.)] {
            let room = narrowest(scale);
            for (language, texts) in words([
                "Addons",
                "Edit career",
                "Delete",
                "Continue",
                "Open room",
                "Join room",
                "Rejoin",
            ]) {
                for label in texts {
                    let wide = button(&label, true, text);
                    assert!(wide <= room, "{language}: {label} is {wide} in {room}");
                }
            }
        }
    }
}
