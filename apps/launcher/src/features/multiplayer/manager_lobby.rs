//! F1 Manager 2024's Multiplayer page without a room: the career played last as a wide card, the other careers in a
//! grid, the start card for a player with none, and the open rooms.

use std::cmp::Reverse;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, Career, CareerPlayer};
use swofty_core::online::modules;
use swofty_i18n::{tr, trf, trn};

use super::manager::Work;
use super::manager_careers::{Kept, Way, day, played, team_id, team_name, title, way};
use super::manager_preview;
use super::manager_shown::team_colour;
use super::model::downloading;
use super::rooms::list_loading;
use crate::features::news::cover_art;
use crate::features::social::people::Person;
use crate::shell::Shell;
use crate::ui::format::ago_since;
use crate::ui::kit::DisplayText;
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{fit_columns, team_mark};

/// The narrowest a career's card gets before the grid drops a column.
const CARD_MIN: f32 = 300.;

/// What the page knows of the player's careers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shelf {
    /// Not read yet, or the account is refused: nothing is said either way.
    Unknown,
    Failed,
    Empty,
    Listed,
}

pub(super) fn shelf(refused: bool, kept: &Kept) -> Shelf {
    if refused {
        Shelf::Unknown
    } else if !kept.list.is_empty() {
        Shelf::Listed
    } else if kept.failed() {
        Shelf::Failed
    } else if kept.read_once() {
        Shelf::Empty
    } else {
        Shelf::Unknown
    }
}

/// What stands beside the lobby; with none of it the page takes the whole width.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Beside {
    pub(super) rooms: bool,
    pub(super) friends: bool,
    pub(super) how: bool,
}

impl Beside {
    pub(super) fn of(shelf: Shelf, own_rooms: bool, friend_rooms: bool) -> Self {
        Self {
            rooms: own_rooms,
            friends: friend_rooms,
            how: shelf == Shelf::Empty,
        }
    }

    pub(super) fn is_empty(self) -> bool {
        self == Self::default()
    }
}

/// The careers with the one played last first; those a module gives no time keep the server's order.
pub(super) fn by_last_played(list: &[Career]) -> Vec<&Career> {
    let mut careers: Vec<&Career> = list.iter().collect();
    careers.sort_by_key(|c| Reverse(c.updated_at));
    careers
}

/// A team's initials for the mark of one without a logo: of its first three words, else its first three letters.
pub(super) fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let letters: String = match words.as_slice() {
        [] => String::new(),
        [one] => one.chars().take(3).collect(),
        more => more.iter().filter_map(|w| w.chars().next()).take(3).collect(),
    };
    letters.to_uppercase()
}

/// Who a career is played with, told by everyone in it but the player.
pub(super) fn company(others: &[&str]) -> String {
    match others {
        [] => tr("Just you").to_owned(),
        [one] => trf!("With {name}", name = one),
        [first, second] => trf!("With {first} and {second}", first = first, second = second),
        [first, more @ ..] => trn(
            more.len(),
            "With {name} and {count} other",
            "With {name} and {count} others",
        )
        .replace("{name}", first),
    }
}

/// A team's colour as ink on the page: lifted on a dark page and darkened on a light one, so it reads on both.
fn team_ink(colour: Hsla, p: Palette) -> Hsla {
    let toward_text = if p.background.l < 0.5 { 0.15 } else { 0.55 };
    colour.blend(p.text.opacity(toward_text))
}

/// A strip of `colour` along one edge of a card, following the card's `radius`: a box as thick as the strip that
/// clips a rounded box thick enough to take the whole radius.
fn edge(colour: Hsla, radius: f32) -> (Div, Div) {
    (div().overflow_hidden(), div().rounded(px(radius)).bg(colour))
}

impl Shell {
    fn manager_me(&self) -> Option<&str> {
        manager_preview::me().or_else(|| self.account.session.as_ref().and_then(|s| s.id.as_deref()))
    }

    /// [`company`] of the career `c`; none when the server lists nobody in it.
    fn manager_company(&self, c: &Career) -> Option<String> {
        let me = self.manager_me();
        let others: Vec<&str> = c
            .members
            .iter()
            .filter(|m| me != Some(m.user_id.as_str()))
            .map(|m| m.name.trim())
            .filter(|n| !n.is_empty())
            .collect();
        (!c.members.is_empty()).then(|| company(&others))
    }

    pub(super) fn manager_shelf(&self) -> Shelf {
        shelf(self.manager.refused.is_some(), &self.manager.kept)
    }

    pub(super) fn manager_lobby(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.manager;
        let blocked = self.manager_lobby_blocked();
        let shelf = self.manager_shelf();
        let careers = match shelf {
            Shelf::Listed => by_last_played(&m.kept.list),
            _ => Vec::new(),
        };
        let top = match shelf {
            Shelf::Listed => careers.first().map(|c| self.manager_hero(c, blocked, p, cx)),
            Shelf::Empty => Some(self.manager_start_card(cx)),
            Shelf::Failed | Shelf::Unknown => None,
        };
        let notice = self.manager_left_line(p, cx).map(|line| {
            h_flex()
                .px(px(14.))
                .py(px(10.))
                .gap(px(10.))
                .items_start()
                .rounded(px(8.))
                .border_1()
                .border_color(p.border)
                .bg(p.surface)
                .child(
                    Icon::new(IconName::Info)
                        .size(px(15.))
                        .mt(px(2.))
                        .text_color(p.text_muted),
                )
                .child(line.flex_1().min_w_0())
        });
        let columns = fit_columns(width, CARD_MIN, 3);
        let top =
            (top.is_some() || notice.is_some()).then(|| v_flex().gap(px(8.)).children(top).children(notice));
        let failed = (shelf == Shelf::Failed).then(|| {
            v_flex()
                .gap(px(4.))
                .child(self.section_head(tr("YOUR CAREERS"), p))
                .child(
                    div()
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(tr("Your careers didn't load. They are read again in a minute.")),
                )
                .child(
                    h_flex()
                        .pt(px(4.))
                        .child(self.manager_try_again("f1m-mp-careers-again", cx)),
                )
        });
        let others = (careers.len() > 1).then(|| {
            v_flex()
                .gap(px(8.))
                .child(self.section_head(tr("YOUR OTHER CAREERS"), p))
                .child(
                    div().w_full().grid().grid_cols(columns).gap(px(12.)).children(
                        careers
                            .iter()
                            .skip(1)
                            .enumerate()
                            .map(|(i, c)| self.manager_career_card(c, i, blocked, p, cx)),
                    ),
                )
        });
        v_flex()
            .gap(px(24.))
            .children(top)
            .children(failed)
            .children(others)
            .when(m.refused.is_none(), |d| {
                d.child(self.manager_open_rooms(columns, blocked, p, cx))
            })
            .into_any_element()
    }

    fn manager_open_rooms(&self, columns: u16, blocked: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let m = &self.manager;
        let title = match m.rooms_loaded {
            true => trf!("OPEN ROOMS \u{00b7} {count}", count = m.rooms.len()),
            false => tr("OPEN ROOMS").to_owned(),
        };
        let list = if let Some(at) = modules::progress(mp::MODULE) {
            list_loading(downloading(at), p)
        } else if !m.rooms_loaded {
            list_loading(tr("Loading rooms\u{2026}"), p)
        } else if m.rooms.is_empty() {
            self.manager_no_rooms(p, cx)
        } else {
            div()
                .w_full()
                .grid()
                .grid_cols(columns)
                .gap(px(12.))
                .children(
                    m.rooms
                        .iter()
                        .enumerate()
                        .map(|(i, r)| self.manager_room_tile(r, i, blocked, p, cx)),
                )
                .into_any_element()
        };
        v_flex()
            .gap(px(8.))
            .child(self.section_head(title, p))
            .child(list)
    }

    fn manager_try_again(&self, id: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new(id)
            .outline()
            .icon(IconName::RefreshCw)
            .label(tr("Try again"))
            .loading(self.manager.rooms_loading)
            .on_click(cx.listener(|this, _, _, cx| this.enter_manager_rooms(cx)))
    }

    fn manager_no_rooms(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.manager;
        let hint = match (&m.no_module, m.rooms_failed && m.refused.is_none()) {
            (Some(why), true) => why.clone(),
            (None, true) => tr("The room list didn't load. It tries again in a few seconds.").to_owned(),
            (_, false) => tr("Create one, or join a private room with its invite code.").to_owned(),
        };
        // One button retries both reads, so the careers' own stands for this one.
        let again = (m.rooms_failed && self.manager_shelf() != Shelf::Failed)
            .then(|| self.manager_try_again("f1m-mp-rooms-again", cx));
        h_flex()
            .px(px(16.))
            .py(px(14.))
            .gap(px(12.))
            .items_center()
            .rounded(px(8.))
            .border_1()
            .border_color(p.border)
            .child(
                Icon::new(IconName::Users)
                    .size(px(18.))
                    .flex_shrink_0()
                    .text_color(p.text_muted),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(font_px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("No open rooms right now")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(hint),
            )
            .children(again)
            .into_any_element()
    }

    /// The people in a career, for their pictures.
    fn manager_career_people(&self, c: &Career) -> Vec<Person> {
        let me = self.manager_me();
        c.members
            .iter()
            .filter(|m| !m.name.trim().is_empty())
            .map(|m: &CareerPlayer| Person {
                id: m.user_id.clone(),
                name: m.name.trim().to_owned(),
                avatar: self.known_card(&m.user_id).and_then(|card| card.avatar),
                host: m.owner,
                friend: false,
                me: me == Some(m.user_id.as_str()),
            })
            .collect()
    }

    fn manager_career_mark(&self, c: &Career, size: f32, p: Palette) -> Div {
        let team = team_id(c);
        let colour = team.and_then(team_colour).unwrap_or(p.accent);
        let name = team_name(c).unwrap_or_else(|| title(c));
        match team.and_then(|t| self.manager.shown.logos.get(&t)) {
            Some(logo) => team_mark(Some(logo), &name, Some(colour), size, p),
            None => div()
                .size(px(size))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(size * 0.22))
                .bg(p.background.blend(colour.opacity(0.22)))
                .border_2()
                .border_color(colour)
                .display_bold(size * 0.34)
                .text_color(team_ink(colour, p))
                .child(initials(&name)),
        }
    }

    /// The button that opens or joins a career, or the sentence that says why there is none.
    fn manager_career_action(
        &self,
        c: &Career,
        hero: bool,
        blocked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let m = &self.manager;
        let id = c.career_id.clone();
        let way = way(c);
        let join = matches!(way, Way::Join(_));
        let button = match way {
            Way::Open => {
                let opening = m.working == Some(Work::OpenCareer) && m.kept.opening() == Some(id.as_str());
                Button::new(SharedString::from(format!("f1m-mp-career-open-{id}")))
                    .label(match hero {
                        true => tr("Open career"),
                        false => tr("Open"),
                    })
                    .tooltip(tr(
                        "Makes a new room for this career, with a new invite code to share.",
                    ))
                    .loading(opening)
                    .disabled(blocked)
                    .on_click(cx.listener(move |this, _, _, cx| this.manager_open_career(id.clone(), cx)))
            }
            Way::Join(code) => Button::new(SharedString::from(format!("f1m-mp-career-join-{id}")))
                .label(tr("Join"))
                .disabled(blocked)
                .on_click(cx.listener(move |this, _, _, cx| this.manager_look(code.clone(), cx))),
            Way::Said(_) => return None,
        };
        Some(match hero {
            true => button
                .primary()
                .large()
                .h(px(56.))
                .min_w(px(220.))
                .px(px(32.))
                .icon(IconName::ArrowRight),
            // A room that is open now is the thing to act on.
            false if join => button.primary().large().w_full().h(px(40.)),
            false => {
                // The custom colour fills at a fifth of its strength: a quiet tint of the accent.
                // The text keeps its colour: under a mouse that hasn't moved, only the background follows a hover.
                let lit = p.accent.opacity(0.35);
                let look = ButtonCustomVariant::new(cx)
                    .color(p.accent)
                    .foreground(p.text)
                    .hover(lit)
                    .active(p.accent.opacity(0.5));
                button
                    .custom(look)
                    .border_1()
                    .border_color(p.accent)
                    .large()
                    .w_full()
                    .h(px(40.))
                    .when(!blocked, |b| b.group_hover(career_key(c), move |s| s.bg(lit)))
            }
        })
    }

    fn manager_hero(&self, c: &Career, blocked: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let dark = Palette::dark();
        let colour = team_id(c).and_then(team_colour).unwrap_or(p.accent);
        let key = format!("f1m-mp-hero-{}", c.career_id);
        let people = self.manager_career_people(c);
        let team = team_name(c).filter(|_| !c.owned);
        let open = matches!(way(c), Way::Join(_)).then(|| tr("Room open now").to_owned());
        let when: Vec<String> = [team, day(c), played(c), open].into_iter().flatten().collect();
        let action = match self.manager_career_action(c, true, blocked, p, cx) {
            Some(button) => div().flex_shrink_0().child(button),
            None => div()
                .max_w(px(300.))
                .px(px(16.))
                .py(px(12.))
                .rounded(px(8.))
                .bg(dark.chrome.opacity(0.82))
                .text_size(font_px(15.))
                .line_height(line_px(21.))
                .text_color(dark.text)
                .when_some(
                    match way(c) {
                        Way::Said(text) => Some(text),
                        _ => None,
                    },
                    |d, text| d.child(text),
                ),
        };
        let who = (!people.is_empty()).then(|| {
            h_flex()
                .mt(px(6.))
                .min_w_0()
                .gap(px(12.))
                .items_center()
                .child(self.people_faces(&key, &people, 32., dark.surface, dark, cx))
                .children(self.manager_company(c).map(|company| {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(font_px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(company)
                }))
        });
        let (clip, strip) = edge(colour, 11.);
        hero_frame(colour)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(11.))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(dark.chrome.opacity(0.), 0.55),
                        linear_color_stop(dark.chrome.opacity(0.95), 0.82),
                    )),
            )
            .child(
                h_flex()
                    .relative()
                    .w_full()
                    .min_h(px(220.))
                    .py(px(28.))
                    .pl(px(34.))
                    .pr(px(28.))
                    .gap(px(24.))
                    .items_center()
                    .flex_wrap()
                    .text_color(dark.text)
                    .child(self.manager_career_mark(c, 108., dark))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(300.))
                            .gap(px(6.))
                            .child(div().display(52.).truncate().child(title(c)))
                            .child(
                                div()
                                    .text_size(font_px(15.))
                                    .text_color(dark.text_muted)
                                    .child(when.join(" \u{00b7} ")),
                            )
                            .children(who),
                    )
                    .child(
                        v_flex()
                            .flex_shrink_0()
                            .gap(px(12.))
                            .child(action)
                            .children(self.manager_drop_button(c, true, dark, cx)),
                    ),
            )
            .child(
                clip.absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .w(px(6.))
                    .child(strip.h_full().w(px(24.))),
            )
            .enter(SharedString::from(key), Enter::RISE)
    }

    fn manager_career_card(
        &self,
        c: &Career,
        index: usize,
        blocked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colour = team_id(c).and_then(team_colour).unwrap_or(p.accent);
        let key = career_key(c);
        let people = self.manager_career_people(c);
        let company = self.manager_company(c);
        let team = team_name(c);
        let host = (!c.owned || team.is_none()).then(|| title(c));
        let about: Vec<String> = [team, host, day(c)].into_iter().flatten().collect();
        let action = match self.manager_career_action(c, false, blocked, p, cx) {
            Some(button) => button.into_any_element(),
            None => div()
                .min_h(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .when_some(
                    match way(c) {
                        Way::Said(text) => Some(text),
                        _ => None,
                    },
                    |d, text| d.child(text),
                )
                .into_any_element(),
        };
        let (clip, strip) = edge(colour, 9.);
        v_flex()
            .id(key.clone())
            .group(key.clone())
            .min_w_0()
            .rounded(px(10.))
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .hover(move |s| s.border_color(colour))
            .child(clip.w_full().h(px(5.)).child(strip.w_full().h(px(24.))))
            .child(
                h_flex()
                    .p(px(14.))
                    .gap(px(14.))
                    .items_center()
                    .bg(colour.opacity(0.13))
                    .child(self.manager_career_mark(c, 56., p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .display_bold(24.)
                                    .truncate()
                                    .child(company.unwrap_or_else(|| title(c))),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(font_px(14.))
                                    .text_color(p.text_muted)
                                    .child(about.join(" \u{00b7} ")),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .p(px(14.))
                    .gap(px(8.))
                    .child(
                        h_flex()
                            .min_h(px(32.))
                            .min_w_0()
                            .gap(px(8.))
                            .items_center()
                            .when(!people.is_empty(), |d| {
                                d.child(self.people_faces(&key, &people, 28., p.surface, p, cx))
                            })
                            .child(div().flex_1())
                            .children(self.manager_drop_button(c, false, p, cx)),
                    )
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .flex_wrap()
                            .text_size(font_px(13.))
                            .text_color(p.text_muted)
                            .children((c.updated_at > 0).then(|| {
                                div().child(trf!("Last played {ago}", ago = ago_since(c.updated_at as f64)))
                            }))
                            .children(matches!(way(c), Way::Join(_)).then(|| {
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.success)
                                    .child(tr("Room open now"))
                            })),
                    )
                    .child(div().flex_1())
                    .child(div().pt(px(4.)).child(action)),
            )
            .enter_nth(SharedString::from(format!("{key}-in")), index, Enter::RISE)
    }

    /// What a player with no career yet sees first.
    fn manager_start_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let dark = Palette::dark();
        hero_frame(dark.accent)
            .child(
                v_flex()
                    .relative()
                    .w_full()
                    .min_h(px(240.))
                    .justify_center()
                    .items_start()
                    .p(px(32.))
                    .gap(px(10.))
                    .text_color(dark.text)
                    .child(div().display(48.).child(tr("Start a multiplayer career")))
                    .child(
                        div()
                            .max_w(px(640.))
                            .text_size(font_px(15.))
                            .line_height(line_px(21.))
                            .child(tr(
                                "Create a room for a new career, or join a friend's with their invite code.",
                            )),
                    )
                    .child(
                        h_flex()
                            .pt(px(10.))
                            .gap(px(12.))
                            .flex_wrap()
                            .child(
                                self.manager_create_button("f1m-mp-start-create", cx)
                                    .large()
                                    .h(px(52.))
                                    .px(px(28.)),
                            )
                            .child(
                                self.manager_join_button("f1m-mp-start-join", cx)
                                    .large()
                                    .h(px(52.))
                                    .px(px(28.)),
                            ),
                    ),
            )
            .enter("f1m-mp-start-card", Enter::RISE)
    }
}

/// A career card's element id and hover group.
fn career_key(c: &Career) -> SharedString {
    format!("f1m-mp-career-{}", c.career_id).into()
}

/// The wide card at the top of the lobby: the game's art, darkened under the words and tinted and edged in `colour`.
fn hero_frame(colour: Hsla) -> Div {
    let dark = Palette::dark();
    let layer = || div().absolute().top_0().left_0().size_full().rounded(px(11.));
    div()
        .relative()
        .w_full()
        .flex_shrink_0()
        .rounded(px(12.))
        .overflow_hidden()
        .border_1()
        .border_color(colour.opacity(0.7))
        .bg(dark.surface)
        .child(
            img(cover_art(GameId::F1Manager24))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded(px(11.))
                .object_fit(ObjectFit::Cover),
        )
        .child(layer().bg(linear_gradient(
            90.,
            linear_color_stop(dark.chrome.opacity(0.96), 0.2),
            linear_color_stop(dark.chrome.opacity(0.55), 1.),
        )))
        .child(layer().bg(linear_gradient(
            90.,
            linear_color_stop(colour.opacity(0.32), 0.),
            linear_color_stop(colour.opacity(0.), 0.7),
        )))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Beside, Career, Kept, Shelf, by_last_played, company, initials, shelf};

    fn career(id: &str, updated_at: i64) -> Career {
        serde_json::from_value(json!({"career_id": id, "updated_at": updated_at})).unwrap()
    }

    #[test]
    fn the_career_played_last_comes_first_and_untimed_ones_keep_their_order() {
        let list = [career("a", 0), career("b", 50), career("c", 0), career("d", 90)];
        let ids: Vec<&str> = by_last_played(&list)
            .iter()
            .map(|c| c.career_id.as_str())
            .collect();
        assert_eq!(ids, ["d", "b", "a", "c"]);
        assert!(by_last_played(&[]).is_empty());
    }

    #[test]
    fn a_player_has_no_careers_only_once_the_server_said_so() {
        let none = Kept::default();
        let read = Kept::preview(Vec::new());
        let some = Kept::preview(vec![career("a", 0)]);
        assert_eq!(shelf(false, &none), Shelf::Unknown);
        assert_eq!(shelf(false, &read), Shelf::Empty);
        assert_eq!(shelf(false, &some), Shelf::Listed);
        assert_eq!(shelf(true, &some), Shelf::Unknown);
    }

    #[test]
    fn the_side_column_is_empty_with_careers_and_no_rooms() {
        assert!(Beside::of(Shelf::Listed, false, false).is_empty());
        assert!(Beside::of(Shelf::Unknown, false, false).is_empty());
        assert!(Beside::of(Shelf::Failed, false, false).is_empty());
        assert!(Beside::of(Shelf::Empty, false, false).how);
        assert!(!Beside::of(Shelf::Listed, true, false).is_empty());
        let friends = Beside::of(Shelf::Listed, false, true);
        assert!(friends.friends && !friends.how && !friends.is_empty());
    }

    #[test]
    fn a_career_is_told_by_who_the_player_has_in_it() {
        assert_eq!(company(&[]), "Just you");
        assert_eq!(company(&["Jordi"]), "With Jordi");
        assert_eq!(company(&["Jordi", "Kai"]), "With Jordi and Kai");
        assert_eq!(
            company(&["Jordi", "Kai", "Maya", "Theo"]),
            "With Jordi and 3 others"
        );
    }

    #[test]
    fn a_team_without_a_logo_is_marked_by_its_initials() {
        assert_eq!(initials("McLaren"), "MCL");
        assert_eq!(initials("Red Bull Racing"), "RBR");
        assert_eq!(initials("aston martin"), "AM");
        assert_eq!(initials("A Very Long Team Name"), "AVL");
        assert_eq!(initials("  "), "");
    }
}
