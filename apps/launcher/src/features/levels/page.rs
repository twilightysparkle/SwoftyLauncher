//! The Levels page: the search, the sections and the sort on the left, the cards with their thumbnails, and the
//! page when there are no levels to show.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::overcooked_2::levels::Store;
use swofty_i18n::{tr, trf, trn};

use super::*;
use crate::shell::{Page, Shell};
use crate::ui::facet::{FILTERS_W, facet_row};
use crate::ui::format;
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;
use crate::ui::{EmptyState, PageHeader, label, tag};

pub(super) fn players_text(min: u8, max: u8) -> String {
    match (min, max) {
        (a, b) if a == b => trn(a as usize, "{count} player", "{count} players"),
        (a, b) => trf!("{min}–{max} players", min = a, max = b),
    }
}

pub(super) fn time_text(secs: u32) -> String {
    match (secs / 60, secs % 60) {
        (m, 0) => trf!("{minutes} min", minutes = m),
        (m, s) => format!("{m}:{s:02}"),
    }
}

/// How many level cards fit in a row `width` wide, at most `most`, and how wide each one is.
pub(super) fn card_fit(width: f32, most: usize) -> (usize, f32) {
    let columns = (((width + GAP) / (CARD_W + GAP)).floor().max(1.) as usize).clamp(1, most.max(1));
    let card_w = ((width - GAP * (columns - 1) as f32) / columns as f32).floor() - 1.;
    (columns, card_w)
}

impl Shell {
    pub(crate) fn levels_page(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(side) = self.games.side() else {
            return div().into_any_element();
        };
        let game = side.def.info.name;
        let open = self
            .levels
            .open
            .clone()
            .filter(|id| self.levels.entry(id).is_some());
        let folder = Store::new(&self.store.root).dir;
        let actions = h_flex()
            .gap(px(8.))
            .child(
                Button::new("levels-open-folder")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::FolderOpen)
                    .label(tr("Open folder"))
                    .on_click(move |_, _, cx| {
                        std::fs::create_dir_all(&folder).ok();
                        crate::services::reveal::show(&folder, cx);
                    }),
            )
            .child(
                Button::new("levels-refresh")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::RefreshCw)
                    .label(tr("Refresh"))
                    .loading(self.levels.fetching)
                    .disabled(self.levels.fetching)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reload_levels(cx);
                        this.fetch_levels(cx);
                    })),
            )
            .child(
                Button::new("levels-new")
                    .outline()
                    .tap_sm()
                    .icon(IconName::SquarePen)
                    .label(tr("Open level editor"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_level_editor(None, window, cx))),
            );
        let header = PageHeader::new(Page::Levels.label())
            .subtitle(self.levels_subtitle(game))
            .actions(actions);
        let body = match open {
            Some(id) => self.level_detail(&id, p, cx),
            None => self.levels_browse(p, cx),
        };
        v_flex()
            .size_full()
            .child(header)
            .children(self.levels_trouble(p, cx))
            .child(body)
            .into_any_element()
    }

    fn levels_subtitle(&self, game: &str) -> String {
        let l = &self.levels;
        let made = l.local.iter().filter(|x| x.origin == Origin::Mine).count();
        if !l.reached && l.fetching {
            return tr("Checking the levels server…").to_owned();
        }
        match l.reached {
            true => trf!(
                "Kitchens {game} players made in the level editor · {online} shared · {made} made here",
                game = game,
                online = l.online.len(),
                made = made
            ),
            false => trf!(
                "Kitchens made in the {game} level editor · {made} made here",
                game = game,
                made = made
            ),
        }
    }

    fn levels_trouble(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let trouble = self.levels.trouble.clone()?;
        Some(crate::ui::offline_banner(
            tr("Couldn't reach the levels server · the levels on this computer still play"),
            trouble,
            Button::new("levels-retry")
                .outline()
                .tap_sm()
                .icon(IconName::RefreshCw)
                .label(tr("Retry"))
                .loading(self.levels.fetching)
                .disabled(self.levels.fetching)
                .on_click(cx.listener(|this, _, _, cx| this.fetch_levels(cx))),
            p,
        ))
    }

    fn levels_browse(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let search = self.levels.search.read(cx).value().trim().to_owned();
        let words = terms(&search);
        let (show, sort) = (self.levels.show, self.levels.sort);
        let all = self.levels.entries();
        let counts: Vec<usize> = Show::ALL
            .iter()
            .map(|s| shown(&all, *s, &words, sort).len())
            .collect();
        let list = shown(&all, show, &words, sort);
        let ids: Vec<String> = list.iter().map(|e| e.id().to_owned()).collect();
        let nothing = all.is_empty();
        let filters = self.levels_filters(&counts, p, cx);
        let count = trn(ids.len(), "{count} level", "{count} levels");
        let bar = h_flex()
            .pb(px(14.))
            .gap(px(12.))
            .flex_shrink_0()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(font_px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(show.label()),
            )
            .child(
                div()
                    .text_size(font_px(12.))
                    .text_color(p.text_placeholder)
                    .child(count),
            )
            .child(self.levels_sort(sort, cx));
        let body = if ids.is_empty() {
            self.levels_empty(nothing, !search.is_empty(), cx)
        } else {
            let width = self.layout.content_width - FILTERS_W - 20.;
            let rows = self.level_rows(&ids, width, usize::MAX, p, cx);
            let unusable = (show != Show::Downloaded)
                .then(|| self.levels_unusable(p))
                .flatten();
            self.levels
                .smooth
                .area(
                    "levels-scroll",
                    v_flex()
                        .id("levels-cards")
                        .pb(px(24.))
                        .gap(px(GAP))
                        .children(rows)
                        .children(unusable),
                    &self.levels.scroll,
                    cx,
                )
                .into_any_element()
        };
        self.browser_columns(filters, bar, None, body)
    }

    fn levels_filters(&self, counts: &[usize], p: Palette, cx: &mut Context<Self>) -> Div {
        let rows: Vec<AnyElement> = Show::ALL
            .iter()
            .zip(counts)
            .map(|(s, n)| {
                let s = *s;
                facet_row(
                    SharedString::from(format!("levels-show-{s:?}")),
                    self.levels.show == s,
                    s.label(),
                    *n,
                    p,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.levels.show = s;
                    cx.notify();
                }))
                .into_any_element()
            })
            .collect();
        v_flex()
            .w(px(FILTERS_W))
            .flex_shrink_0()
            .h_full()
            .gap(px(16.))
            .child(
                Input::new(&self.levels.search).cleanable(true).prefix(
                    Icon::new(IconName::Search)
                        .size(px(14.))
                        .text_color(p.text_placeholder),
                ),
            )
            .child(
                v_flex()
                    .gap(px(1.))
                    .child(div().pb(px(4.)).child(label(tr("SHOW"), p)))
                    .children(rows),
            )
            .child(
                v_flex()
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.border_variant)
                    .child(label(tr("MAKE A LEVEL"), p))
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .line_height(line_px(17.))
                            .text_color(p.text_muted)
                            .child(tr(
                                "Build a kitchen in the game under MODS > LEVEL EDITOR. Saved levels show under My levels, ready to play and upload.",
                            )),
                    ),
            )
    }

    fn levels_sort(&self, sort: Sort, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shell = cx.entity().downgrade();
        Button::new("levels-sort")
            .outline()
            .tap_sm()
            .icon(IconName::ArrowUpDown)
            .label(sort.label())
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                for s in Sort::ALL {
                    let shell = shell.clone();
                    menu = menu.item(PopupMenuItem::new(s.label()).checked(s == sort).on_click(
                        move |_, _, cx| {
                            shell
                                .update(cx, |this, cx| {
                                    this.levels.sort = s;
                                    cx.notify();
                                })
                                .ok();
                        },
                    ));
                }
                menu
            })
    }

    fn levels_empty(&self, nothing: bool, searching: bool, cx: &mut Context<Self>) -> AnyElement {
        let editor = Button::new("levels-empty-editor")
            .primary()
            .icon(IconName::SquarePen)
            .label(tr("Open level editor"))
            .on_click(cx.listener(|this, _, window, cx| this.open_level_editor(None, window, cx)));
        let (icon, title, body, action) = if searching {
            (
                IconName::Search,
                tr("No levels match").to_owned(),
                tr("Nothing here matches this search. Check the spelling, or search for a kitchen like 1-1.")
                    .to_owned(),
                Button::new("levels-empty-clear")
                    .outline()
                    .icon(IconName::X)
                    .label(tr("Clear search"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.levels.search.update(cx, |s, cx| s.set_value("", window, cx));
                        cx.notify();
                    }))
                    .into_any_element(),
            )
        } else if nothing && self.levels.fetching {
            (
                IconName::ChefHat,
                tr("Looking for levels").to_owned(),
                tr("Checking the levels server and this computer…").to_owned(),
                div().into_any_element(),
            )
        } else if nothing || self.levels.show == Show::Mine {
            (
                IconName::ChefHat,
                match nothing {
                    true => tr("No levels yet").to_owned(),
                    false => tr("You haven't made a level yet").to_owned(),
                },
                tr(
                    "Make a level in the game: MODS > LEVEL EDITOR, or open the editor from here. Save it and it shows under My levels, where you can play it and upload it for everyone.",
                )
                .to_owned(),
                editor.into_any_element(),
            )
        } else if self.levels.show == Show::Downloaded {
            (
                IconName::Download,
                tr("No downloaded levels").to_owned(),
                tr("Levels you play from All levels download here, so they play again without the server.")
                    .to_owned(),
                Button::new("levels-empty-all")
                    .outline()
                    .icon(IconName::LayoutGrid)
                    .label(tr("All levels"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.levels.show = Show::All;
                        cx.notify();
                    }))
                    .into_any_element(),
            )
        } else {
            (
                IconName::ChefHat,
                tr("No levels to show").to_owned(),
                tr("Refresh to check the levels server again.").to_owned(),
                editor.into_any_element(),
            )
        };
        EmptyState::new(icon, title)
            .body(body)
            .action(action)
            .into_any_element()
    }

    fn levels_unusable(&self, p: Palette) -> Option<Div> {
        if self.levels.unreadable.is_empty() {
            return None;
        }
        Some(
            v_flex()
                .gap(px(6.))
                .pr(px(GUTTER))
                .child(label(tr("CAN'T BE USED"), p))
                .children(self.levels.unreadable.iter().map(|u| {
                    h_flex()
                        .gap(px(8.))
                        .text_size(font_px(12.))
                        .child(
                            Icon::new(IconName::TriangleAlert)
                                .size(px(13.))
                                .text_color(p.warning),
                        )
                        .child(div().font_weight(FontWeight::MEDIUM).child(u.id.clone()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(p.text_muted)
                                .child(u.reason.clone()),
                        )
                })),
        )
    }

    /// The picture of a level: its thumbnail, else the chef's hat on the level's colour.
    pub(super) fn level_thumbnail(&self, entry: &Entry, w: f32, p: Palette) -> Div {
        let key = match (entry.thumbnail_file(), entry.online) {
            (Some(file), _) => Some(jobs::file_key(file)),
            (None, Some(l)) => Some(self.level_thumbnail_url(l)),
            (None, None) => None,
        };
        let frame = div()
            .w(px(w))
            .h(px((w * 9. / 16.).floor()))
            .flex_shrink_0()
            .overflow_hidden()
            .bg(p.elevated);
        match key.and_then(|k| self.levels.images.get(&k)) {
            Some(image) => frame.child(img(image.clone()).size_full().object_fit(ObjectFit::Cover)),
            None => {
                let c = crate::ui::face_color(entry.id(), p);
                frame
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(c.opacity(0.12))
                    .child(
                        Icon::new(IconName::ChefHat)
                            .size(px(w / 7.))
                            .text_color(c.opacity(0.7)),
                    )
            }
        }
    }

    /// Who made a level: their round avatar and their name, which opens their profile when the server says who
    /// uploaded it.
    pub(super) fn level_byline(&self, entry: &Entry, size: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let author = entry.author().to_owned();
        let avatar = entry.online.and_then(|l| l.avatar());
        let uploader = entry
            .online
            .map(|l| l.uploader.id.clone())
            .filter(|id| !id.is_empty());
        let id = uploader.clone().unwrap_or_else(|| author.clone());
        let image = avatar.as_ref().and_then(|u| self.levels.images.get(u));
        let line = h_flex()
            .id(SharedString::from(format!("level-by-{}", entry.id())))
            .gap(px(6.))
            .min_w_0()
            .text_size(font_px(12.))
            .text_color(p.text_muted)
            .child(crate::ui::face(image, &id, &author, size, p))
            .child(div().min_w_0().truncate().child(match author.is_empty() {
                true => tr("Unknown chef").to_owned(),
                false => author,
            }));
        let line = match uploader {
            Some(user) => line
                .cursor_pointer()
                .hover(move |s| s.text_color(p.text))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_profile(Some(user.clone()), cx);
                })),
            None => line,
        };
        h_flex().min_w_0().child(line)
    }

    pub(super) fn level_tags(&self, entry: &Entry, p: Palette) -> Div {
        let e = entry.envelope();
        h_flex()
            .flex_wrap()
            .gap(px(6.))
            .child(
                tag(e.kitchen().to_owned(), p)
                    .text_color(p.text)
                    .bg(p.tab_levels.opacity(0.12))
                    .border_color(p.tab_levels.opacity(0.4)),
            )
            .child(tag(players_text(e.players.min, e.players.max), p))
            .when_some(e.time_limit, |d, t| d.child(tag(time_text(t), p)))
            .when_some(self.level_status(entry, p), |d, s| d.child(s))
    }

    fn level_status(&self, entry: &Entry, p: Palette) -> Option<impl IntoElement> {
        let (text, color) = match (entry.shared(), entry.downloaded) {
            (Some(Shared::No), _) => (tr("Not uploaded"), p.text_muted),
            (Some(Shared::Behind { .. }), _) => (tr("Update to upload"), p.warning),
            (Some(Shared::Yes), _) => (tr("Made by you"), p.success),
            (None, Some(_)) if entry.playable().is_none() => (tr("Update ready"), p.accent),
            (None, Some(_)) => (tr("Downloaded"), p.success),
            (None, None) => return None,
        };
        Some(
            tag(text, p)
                .text_color(color)
                .bg(color.opacity(0.1))
                .border_color(color.opacity(0.35)),
        )
    }

    pub(super) fn level_stats(&self, entry: &Entry, p: Palette) -> Div {
        let mut stats: Vec<AnyElement> = Vec::new();
        if let Some(l) = entry.online {
            stats.push(
                h_flex()
                    .gap(px(4.))
                    .child(Icon::new(IconName::Play).size(px(12.)))
                    .child(format::compact(l.plays))
                    .into_any_element(),
            );
            stats.push(
                h_flex()
                    .gap(px(4.))
                    .child(Icon::new(IconName::Download).size(px(12.)))
                    .child(format::compact(l.downloads))
                    .into_any_element(),
            );
            if l.stars > 0 {
                stats.push(
                    h_flex()
                        .gap(px(4.))
                        .child(Icon::new(IconName::Star).size(px(12.)))
                        .child(format::compact(l.stars))
                        .into_any_element(),
                );
            }
        }
        stats.push(
            div()
                .child(format!("v{}", entry.envelope().version))
                .into_any_element(),
        );
        h_flex()
            .gap(px(10.))
            .text_size(font_px(12.))
            .text_color(p.text_placeholder)
            .overflow_hidden()
            .whitespace_nowrap()
            .children(stats)
    }

    /// Play in game, as the cards and the level page show it.
    pub(super) fn level_play_button(&self, id: &str, button: &str, cx: &mut Context<Self>) -> Button {
        let target = id.to_owned();
        let work = self.levels.working.get(id).copied();
        let starting = self
            .games
            .side()
            .is_some_and(|s| matches!(s.state(), crate::shell::games::SideState::Starting));
        let needs = self
            .levels
            .entry(id)
            .and_then(|e| super::addons::needs_label(&self.level_chips(e.envelope())));
        let blocked = needs.is_some();
        Button::new(SharedString::from(format!("{button}-{id}")))
            .primary()
            .icon(match blocked {
                true => IconName::Puzzle,
                false => IconName::Play,
            })
            .label(match (work, needs) {
                (Some(Work::Downloading), _) => tr("Downloading…").to_owned(),
                (_, Some(needs)) => needs,
                _ if starting => tr("Starting…").to_owned(),
                _ => tr("Play in game").to_owned(),
            })
            .loading(work == Some(Work::Downloading) || starting)
            .disabled(work.is_some() || starting || blocked)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.play_level(&target, window, cx);
            }))
    }

    /// The cards of the levels `ids` in rows filling `width`, as many to a row as fit and at most `most`.
    pub(crate) fn level_rows(
        &self,
        ids: &[String],
        width: f32,
        most: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (columns, card_w) = card_fit(width, most);
        ids.chunks(columns)
            .enumerate()
            .map(|(row, chunk)| {
                h_flex()
                    .flex_shrink_0()
                    .items_stretch()
                    .gap(px(GAP))
                    .children(
                        chunk
                            .iter()
                            .enumerate()
                            .map(|(col, id)| self.level_card(id, row * columns + col, card_w, p, cx)),
                    )
                    .into_any_element()
            })
            .collect()
    }

    fn level_card(
        &self,
        id: &str,
        index: usize,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(entry) = self.levels.entry(id) else {
            return div().into_any_element();
        };
        let e = entry.envelope();
        let target = id.to_owned();
        v_flex()
            .id(SharedString::from(format!("level-card-{id}")))
            .w(px(width))
            .flex_none()
            .rounded(px(10.))
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .overflow_hidden()
            .cursor_pointer()
            .hover(move |s| s.border_color(p.tab_levels).bg(p.hover))
            .on_click(cx.listener(move |this, _, _, cx| this.open_level(&target, cx)))
            .child(self.level_thumbnail(&entry, width - 2., p))
            .child(
                v_flex()
                    .flex_1()
                    .p(px(14.))
                    .gap(px(9.))
                    .child(
                        div()
                            .text_size(font_px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(e.name.clone()),
                    )
                    .child(self.level_byline(&entry, 18., p, cx))
                    .child(self.level_tags(&entry, p))
                    .children(self.level_addon_chips(&self.level_chips(e), p))
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_center()
                            .child(div().flex_1().min_w_0().child(self.level_stats(&entry, p)))
                            .child(self.level_play_button(id, "level-card-play", cx).tap_sm()),
                    ),
            )
            .enter_nth(
                SharedString::from(format!("level-card-in-{id}")),
                index,
                Enter::RISE,
            )
    }

    /// Opens the page of the level `id`, on the Levels page from wherever its card was.
    pub(crate) fn open_level(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.navigation.page != Page::Levels {
            self.open_page(Page::Levels, cx);
        }
        self.levels.open = Some(id.to_owned());
        self.levels.scroll.set_offset(Point::default());
        cx.notify();
    }

    pub(crate) fn close_level(&mut self, cx: &mut Context<Self>) {
        self.levels.open = None;
        cx.notify();
    }
}
