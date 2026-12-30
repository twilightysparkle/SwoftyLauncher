//! Discover's search: the qualifiers its token search knows, the filters they stand for, the chips those show as,
//! and what the dropdown suggests while one is typed.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::*;
use swofty_core::catalog::Subcategory;
use swofty_core::catalog::publishers;
use swofty_core::catalog::search::Query;
use swofty_core::game::GameId;
use swofty_core::manifest::Category;
use swofty_i18n::tr;

use super::*;
use crate::services::library::Type;
use crate::shell::{Page, Shell};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;
use crate::ui::token_search::{
    self, Act, ChipView, FIELD_H, Key, OnAct, Parsed, Section, Suggestion, Token, TokenField, TokenSearch,
    Typing,
};

/// The search field's height in the tab bar.
const BAR_FIELD_H: f32 = 40.;

/// The qualifiers Discover's search knows, each with the other spellings it takes.
pub(super) const KEYS: &[Key] = &[
    Key {
        name: "author",
        aliases: &["by"],
    },
    Key {
        name: "category",
        aliases: &["cat"],
    },
    Key {
        name: "sub",
        aliases: &["subcategory"],
    },
    Key {
        name: "tag",
        aliases: &["type"],
    },
    Key {
        name: "is",
        aliases: &[],
    },
    Key {
        name: "platform",
        aliases: &["on"],
    },
    Key {
        name: "sort",
        aliases: &[],
    },
    Key {
        name: "game",
        aliases: &[],
    },
];

/// The sort the grid uses when nothing is searched and none was picked.
pub(super) const DEFAULT_SORT: Sort = Sort::Stars;
const VALUES_SUGGESTED: usize = 8;
const WORD_SUGGESTED: usize = 3;

/// A filter a qualifier stands for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Choice {
    Tab(Tab),
    /// A part of Cars, which picking it also chooses.
    Sub(Subcategory),
    Facet(Facet),
    NoCode,
    Sort(Sort),
    Game(GameId),
}

/// What a row of the dropdown does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Pick {
    /// Types `key:`, to go on to its values.
    Key(&'static str),
    Choice(Choice),
    /// Runs a remembered search again.
    Recent(String),
}

pub(super) fn tab_slug(tab: Tab) -> &'static str {
    match tab {
        None => "all",
        Some(None) => "other",
        Some(Some(c)) => match c {
            Category::Seasons => "seasons",
            Category::Tracks => "tracks",
            Category::Cars => "cars",
            Category::Helmets => "helmets",
            Category::Shaders => "shaders",
            Category::Career => "career",
            Category::Ai => "ai",
            Category::Performance => "performance",
            Category::Utility => "utility",
        },
    }
}

fn type_slug(t: Type) -> &'static str {
    match t {
        Type::Database => "database",
        Type::Archives => "archives",
        Type::Text => "text",
        Type::Simplified => "simplified",
        Type::Files => "files",
        Type::Code => "code",
    }
}

fn want_slug(w: Want) -> &'static str {
    match w {
        Want::Installed => "installed",
        Want::NotInstalled => "not-installed",
        Want::Update => "updates",
        Want::Starred => "starred",
        Want::Works => "compatible",
    }
}

fn where_slug(w: Where) -> &'static str {
    match w {
        Where::Steam => "steam",
        Where::Ea => "ea",
        Where::NotTested => "untested",
    }
}

pub(super) fn sort_slug(s: Sort) -> &'static str {
    match s {
        Sort::Match => "match",
        Sort::Stars => "stars",
        Sort::Downloads => "popular",
        Sort::Trending => "trending",
        Sort::Updated => "updated",
        Sort::Newest => "new",
        Sort::Name => "name",
    }
}

impl Choice {
    /// The qualifier that stands for it.
    pub(super) fn token(&self) -> Token {
        match self {
            Self::Tab(tab) => Token::new("category", tab_slug(*tab)),
            Self::Sub(s) => Token::new("sub", s.id()),
            Self::Facet(Facet::Author { name, .. }) => Token::new("author", name.clone()),
            Self::Facet(Facet::Type(t)) => Token::new("tag", type_slug(*t)),
            Self::Facet(Facet::State(w)) => Token::new("is", want_slug(*w)),
            Self::Facet(Facet::Coop) => Token::new("is", "coop"),
            Self::Facet(Facet::Platform(w)) => Token::new("platform", where_slug(*w)),
            Self::NoCode => Token::new("is", "no-code"),
            Self::Sort(s) => Token::new("sort", sort_slug(*s)),
            Self::Game(g) => Token::new("game", g.id()),
        }
    }

    /// What its chip and its row in the dropdown say.
    pub(super) fn label(&self) -> String {
        match self {
            Self::Tab(tab) => tab_label(*tab).to_owned(),
            Self::Sub(s) => sub_label(*s).to_owned(),
            Self::Facet(f) => f.label(),
            Self::NoCode => tr("Runs no code").to_owned(),
            Self::Sort(s) => s.short().to_owned(),
            Self::Game(g) => g.info().name.to_owned(),
        }
    }

    fn tint(&self, p: Palette) -> Hsla {
        match self {
            Self::Tab(tab) => super::sidebar::shelf_tint(*tab, p),
            Self::Sub(_) => super::sidebar::shelf_tint(CARS, p),
            Self::Facet(Facet::Author { .. }) => p.accent,
            Self::Facet(Facet::Type(_)) => p.tab_discover,
            Self::Facet(Facet::Platform(_)) => p.tab_library,
            Self::Facet(Facet::State(_) | Facet::Coop) | Self::NoCode => p.success,
            Self::Sort(_) => p.tab_home,
            Self::Game(_) => p.tab_coop,
        }
    }
}

/// The query the free text of Discover's search makes: its words, and its `author:` and `category:` qualifiers. The
/// other qualifiers only count once picked, as chips; a key still being typed counts for nothing.
pub(super) fn search_query(text: &str) -> Query {
    let parsed = token_search::parse(text, KEYS);
    let free: Vec<&str> = parsed
        .text
        .split_whitespace()
        .filter(|w| {
            !w.split_once(':')
                .is_some_and(|(k, _)| token_search::known(k, KEYS))
        })
        .collect();
    let mut query = Query::parse(&free.join(" "));
    for t in parsed.tokens {
        match t.key.as_str() {
            "author" => query.author = Some(t.value.to_lowercase()),
            "category" => query.category = Some(t.value.to_lowercase()),
            "sub" => query.sub = Some(t.value.to_lowercase()),
            _ => {}
        }
    }
    query
}

fn key_hint(key: &'static str) -> (&'static str, IconName) {
    match key {
        "author" => (tr("a creator's name"), IconName::UserRound),
        "category" => (tr("Seasons, Tracks, Cars…"), IconName::LayoutGrid),
        "sub" => (tr("Liveries, Team packs…"), IconName::LayoutList),
        "tag" => (tr("Database, Files, Code…"), IconName::Tag),
        "is" => (tr("installed, starred, updates"), IconName::CircleCheck),
        "platform" => (tr("Steam, EA"), IconName::Gamepad2),
        "sort" => (tr("popular, new, updated, stars"), IconName::ArrowUpDown),
        _ => (tr("which game's addons"), IconName::Gamepad2),
    }
}

/// A suggestion row's icon in a small tile tinted `tint`.
fn tile_icon(icon: AnyElement, tint: Hsla) -> AnyElement {
    div()
        .size(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .bg(tint.opacity(0.16))
        .child(icon)
        .into_any_element()
}

/// The dropdown's rows and what each one does.
struct Menu {
    sections: Vec<Section>,
    picks: Vec<Pick>,
}

impl Menu {
    fn new() -> Self {
        Self {
            sections: Vec::new(),
            picks: Vec::new(),
        }
    }

    fn section(&mut self, title: &'static str, rows: Vec<(Suggestion, Pick)>) {
        if rows.is_empty() {
            return;
        }
        let (rows, picks): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
        self.sections.push(Section {
            title: title.into(),
            rows,
        });
        self.picks.extend(picks);
    }
}

impl Shell {
    /// The keys the search offers here: categories, tags and platforms only for a game whose addons have them, and
    /// the game only when there is another to pick.
    fn offered_keys(&self) -> Vec<&'static str> {
        let typed = self.browser.typed();
        let games = self.games.offered().len() > 1;
        KEYS.iter()
            .map(|k| k.name)
            .filter(|k| match *k {
                "category" | "tag" => typed,
                "sub" => typed && self.browser.addons.iter().any(|a| !a.subcategories().is_empty()),
                "platform" => typed && self.browser.has_platforms(),
                "game" => games,
                _ => true,
            })
            .collect()
    }

    /// Every value `key` takes here, with how many addons each would show where that is known.
    pub(super) fn choices(&self, key: &str, searching: bool) -> Vec<(Choice, Option<usize>)> {
        let b = &self.browser;
        let cache = b.grid_cache.as_ref();
        match key {
            "author" => publishers::by_publisher(&b.addons)
                .into_iter()
                .map(|(pb, n)| {
                    (
                        Choice::Facet(Facet::Author {
                            id: pb.id,
                            name: pb.name,
                        }),
                        Some(n),
                    )
                })
                .collect(),
            "category" => b
                .shelves()
                .into_iter()
                .map(|tab| {
                    (
                        Choice::Tab(tab),
                        cache.and_then(|c| c.categories.iter().find(|(t, _)| *t == tab).map(|(_, n)| *n)),
                    )
                })
                .collect(),
            "sub" => sub_counts(&b.addons)
                .into_iter()
                .map(|(sub, _)| {
                    let n =
                        cache.and_then(|c| c.subcategories.iter().find(|(s, _)| *s == sub).map(|(_, n)| *n));
                    (Choice::Sub(sub), n)
                })
                .collect(),
            "tag" => cache
                .map(|c| c.types.clone())
                .unwrap_or_default()
                .into_iter()
                .map(|f| {
                    let n = self.facet_count(&f);
                    (Choice::Facet(f), Some(n))
                })
                .collect(),
            "is" => Want::ALL
                .into_iter()
                .map(Facet::State)
                .chain(self.coop_shown().then_some(Facet::Coop))
                .map(|f| {
                    let n = cache.map(|_| self.facet_count(&f));
                    (Choice::Facet(f), n)
                })
                .chain(b.runs_code().then_some((Choice::NoCode, None)))
                .collect(),
            "platform" => Where::offered(b.game)
                .into_iter()
                .map(|w| {
                    let f = Facet::Platform(w);
                    let n = cache.map(|_| self.facet_count(&f));
                    (Choice::Facet(f), n)
                })
                .collect(),
            "sort" => Sort::ALL
                .into_iter()
                .filter(|s| searching || *s != Sort::Match)
                .map(|s| (Choice::Sort(s), None))
                .collect(),
            "game" => self
                .games
                .offered()
                .into_iter()
                .map(|g| (Choice::Game(g), None))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The filter a typed qualifier names: by its value as the search writes it, or by its label.
    pub(super) fn resolve(&self, t: &Token) -> Option<Choice> {
        let wanted = t.value.to_lowercase();
        self.choices(&t.key, true)
            .into_iter()
            .map(|(c, _)| c)
            .find(|c| c.token().value.to_lowercase() == wanted || c.label().to_lowercase() == wanted)
    }

    /// The filters on now, as the chips in the search show them: the category, the facets, hiding code and a sort
    /// that isn't the usual one.
    pub(super) fn chosen(&self, searching: bool) -> Vec<Choice> {
        let b = &self.browser;
        let mut out: Vec<Choice> = b.tab.map(|tab| Choice::Tab(Some(tab))).into_iter().collect();
        out.extend(b.sub.map(Choice::Sub));
        out.extend(b.facets.iter().cloned().map(Choice::Facet));
        if b.hide_code {
            out.push(Choice::NoCode);
        }
        let sort = if searching { b.search_sort } else { Some(b.sort) };
        let usual = if searching { Sort::Match } else { DEFAULT_SORT };
        out.extend(sort.filter(|s| *s != usual).map(Choice::Sort));
        out
    }

    /// Turns `choice` on.
    pub(super) fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        match choice {
            Choice::Tab(tab) => self.shelve(tab, cx),
            Choice::Sub(sub) => self.shelve_sub(Some(sub), cx),
            Choice::Facet(f) => {
                self.browser.facets.insert(f);
            }
            Choice::NoCode => self.browser.hide_code = true,
            Choice::Sort(s) => self.set_sort(s, cx),
            Choice::Game(g) => self.pick_game(g, window, cx),
        }
        cx.notify();
    }

    /// Turns `choice` off.
    pub(super) fn unchoose(&mut self, choice: &Choice, cx: &mut Context<Self>) {
        match choice {
            Choice::Tab(_) => self.shelve(None, cx),
            Choice::Sub(_) => self.browser.sub = None,
            Choice::Facet(f) => {
                self.browser.facets.remove(f);
            }
            Choice::NoCode => self.browser.hide_code = false,
            Choice::Sort(_) if self.browser.search_sort.is_some() => self.browser.search_sort = None,
            Choice::Sort(_) => self.browser.sort = DEFAULT_SORT,
            Choice::Game(_) => {}
        }
        cx.notify();
    }

    fn searching(&self, cx: &App) -> bool {
        !search_query(&self.browser.finder.text(cx)).is_empty()
    }

    /// The search as it stands, chips first, as text to remember.
    fn search_text(&mut self, cx: &App) -> String {
        let chosen = self.chosen(self.searching(cx));
        let tokens = self
            .browser
            .finder
            .arrange(chosen.iter().map(Choice::token).collect());
        token_search::format(&Parsed {
            tokens,
            text: self.browser.finder.text(cx).trim().to_owned(),
        })
    }

    fn remember_search(&mut self, cx: &App) {
        let text = self.search_text(cx);
        self.browser.finder.remember(text);
    }

    /// Runs a search written as text: its qualifiers become filters, the rest the free text.
    fn run_search(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let parsed = token_search::parse(text, KEYS);
        let b = &mut self.browser;
        b.facets.clear();
        b.hide_code = false;
        b.search_sort = None;
        self.shelve(None, cx);
        let mut free = Vec::new();
        for t in &parsed.tokens {
            match self.resolve(t) {
                Some(Choice::Game(_)) => {}
                Some(c) => self.choose(c, window, cx),
                None => free.push(t.text()),
            }
        }
        free.push(parsed.text);
        let text = free.join(" ").trim().to_owned();
        self.browser.finder.set_text(text, window, cx);
        self.browser.finder.close();
    }

    fn search_pick(&mut self, pick: Pick, typed: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        match pick {
            Pick::Key(key) => self.browser.finder.replace(typed, &format!("{key}:"), window, cx),
            Pick::Choice(choice) => {
                self.browser.finder.replace(typed, "", window, cx);
                self.browser.finder.close();
                let game = matches!(choice, Choice::Game(_));
                self.choose(choice, window, cx);
                if !game {
                    self.remember_search(cx);
                }
            }
            Pick::Recent(text) => self.run_search(&text, window, cx),
        }
        cx.notify();
    }

    /// Clears the search: every chip and the text, back to all addons.
    fn clear_search_and_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.browser;
        b.facets.clear();
        b.hide_code = false;
        b.search_sort = None;
        b.sort = DEFAULT_SORT;
        b.finder.set_text(String::new(), window, cx);
        self.shelve(None, cx);
    }

    fn choice_icon(&self, choice: &Choice, p: Palette) -> AnyElement {
        let tint = choice.tint(p);
        let icon = |name: IconName| {
            tile_icon(
                Icon::new(name).size(px(13.)).text_color(tint).into_any_element(),
                tint,
            )
        };
        match choice {
            Choice::Facet(Facet::Author { id, name }) => {
                let url = self
                    .browser
                    .addons
                    .iter()
                    .flat_map(|a| a.owner().into_iter().chain(&a.publishers))
                    .find(|o| o.id == *id)
                    .and_then(|o| o.avatar.clone());
                self.publisher_avatar(id, name, url.as_deref(), 20., p)
                    .into_any_element()
            }
            Choice::Tab(tab) => tile_icon(super::sidebar::shelf_glyph(*tab, 13., tint), tint),
            Choice::Facet(Facet::Type(_)) => icon(IconName::Tag),
            Choice::Facet(Facet::Platform(_)) | Choice::Game(_) => icon(IconName::Gamepad2),
            Choice::Facet(Facet::State(w)) => icon(match w {
                Want::Installed => IconName::CircleCheck,
                Want::NotInstalled => IconName::Download,
                Want::Update => IconName::CircleArrowUp,
                Want::Starred => IconName::Star,
                Want::Works => IconName::Check,
            }),
            Choice::Facet(Facet::Coop) => icon(IconName::Handshake),
            Choice::Sub(_) => icon(IconName::LayoutList),
            Choice::NoCode => icon(IconName::Code),
            Choice::Sort(_) => icon(IconName::ArrowUpDown),
        }
    }

    fn choice_row(
        &self,
        choice: Choice,
        typed: &str,
        count: Option<usize>,
        p: Palette,
    ) -> Option<(Suggestion, Pick)> {
        let label = choice.label();
        let (_, mark) = token_search::matches(typed, &label)?;
        let hint = match &choice {
            Choice::Sort(s) if s.label() != label => Some(s.label().into()),
            _ => None,
        };
        Some((
            Suggestion {
                icon: Some(self.choice_icon(&choice, p)),
                label: label.into(),
                mark,
                hint,
                count,
            },
            Pick::Choice(choice),
        ))
    }

    /// `key`'s values that `typed` matches, best first, at most `limit`. A `loose` match may be inside a word; otherwise
    /// it starts one.
    fn value_rows(
        &self,
        key: &str,
        typed: &str,
        limit: usize,
        loose: bool,
        p: Palette,
    ) -> Vec<(Suggestion, Pick)> {
        let searching = self
            .browser
            .grid_cache
            .as_ref()
            .is_some_and(|c| !c.query.is_empty());
        let on = self.chosen(searching);
        let choices: Vec<(Choice, Option<usize>)> = self
            .choices(key, searching)
            .into_iter()
            .filter(|(c, _)| !on.contains(c))
            .filter(|(c, _)| {
                loose || token_search::matches(typed, &c.label()).is_some_and(|(score, _)| score >= 2)
            })
            .collect();
        let labels: Vec<String> = choices.iter().map(|(c, _)| c.label()).collect();
        let ranked = token_search::rank(
            typed,
            labels
                .iter()
                .zip(&choices)
                .map(|(l, (_, n))| (l.as_str(), if key == "author" { n.unwrap_or(0) } else { 0 })),
            limit,
        );
        let ordered: Vec<usize> = if typed.trim().is_empty() && key != "author" {
            let mut all: Vec<usize> = ranked.into_iter().map(|(i, _)| i).collect();
            all.sort_unstable();
            all
        } else {
            ranked.into_iter().map(|(i, _)| i).collect()
        };
        ordered
            .into_iter()
            .filter_map(|i| {
                let (c, n) = choices[i].clone();
                self.choice_row(c, typed, n, p)
            })
            .collect()
    }

    fn key_rows(&self, typed: &str, p: Palette) -> Vec<(Suggestion, Pick)> {
        self.offered_keys()
            .into_iter()
            .filter_map(|key| {
                let label = format!("{key}:");
                let (_, mark) = token_search::matches(typed, &label)?;
                let (hint, icon) = key_hint(key);
                Some((
                    Suggestion {
                        icon: Some(tile_icon(
                            Icon::new(icon)
                                .size(px(13.))
                                .text_color(p.text_muted)
                                .into_any_element(),
                            p.text_muted,
                        )),
                        label: label.into(),
                        mark,
                        hint: Some(hint.into()),
                        count: None,
                    },
                    Pick::Key(key),
                ))
            })
            .collect()
    }

    /// The dropdown for what is typed, and whether Enter picks its first row.
    fn search_menu(&self, typing: &Typing, empty: bool, p: Palette) -> (Menu, bool) {
        let mut menu = Menu::new();
        match typing {
            Typing::Nothing if empty => {
                menu.section(tr("Search by"), self.key_rows("", p));
                let recent = self
                    .browser
                    .finder
                    .recent()
                    .iter()
                    .map(|text| {
                        (
                            Suggestion {
                                icon: Some(tile_icon(
                                    Icon::new(IconName::Clock)
                                        .size(px(13.))
                                        .text_color(p.text_muted)
                                        .into_any_element(),
                                    p.text_muted,
                                )),
                                label: text.clone().into(),
                                mark: 0..0,
                                hint: None,
                                count: None,
                            },
                            Pick::Recent(text.clone()),
                        )
                    })
                    .collect();
                menu.section(tr("Recent searches"), recent);
                (menu, false)
            }
            Typing::Nothing => (menu, false),
            Typing::Word(word) => {
                let keys: Vec<_> = self
                    .key_rows(word, p)
                    .into_iter()
                    .filter(|(s, _)| s.mark.start == 0 && !s.mark.is_empty())
                    .collect();
                menu.section(tr("Search by"), keys);
                menu.section(
                    tr("Creators"),
                    self.value_rows("author", word, WORD_SUGGESTED, false, p),
                );
                if self.browser.typed() {
                    menu.section(
                        tr("Categories"),
                        self.value_rows("category", word, WORD_SUGGESTED, false, p),
                    );
                    menu.section(
                        tr("Subcategories"),
                        self.value_rows("sub", word, WORD_SUGGESTED, false, p),
                    );
                }
                (menu, false)
            }
            Typing::Value { key, value } => {
                let title = match *key {
                    "author" => tr("Creators"),
                    "category" => tr("Categories"),
                    "sub" => tr("Subcategories"),
                    "tag" => tr("Tags"),
                    "platform" => tr("Platforms"),
                    "sort" => tr("Sort by"),
                    "game" => tr("Games"),
                    _ => tr("Show only"),
                };
                let limit = if *key == "author" {
                    VALUES_SUGGESTED
                } else {
                    usize::MAX
                };
                menu.section(title, self.value_rows(key, value, limit, true, p));
                (menu, true)
            }
        }
    }

    /// Discover's search field, its chips and its dropdown.
    pub(super) fn discover_search(&mut self, bar: bool, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        // Mod Packs isn't filtered, so its field holds no chips and none of the addons' search.
        let packs = self.navigation.page == Page::Modpacks;
        let text = if packs {
            self.browser.pack_finder.text(cx)
        } else {
            self.browser.finder.text(cx)
        };
        let searching = !search_query(&text).is_empty();
        let (chosen, tokens) = if packs {
            (Vec::new(), Vec::new())
        } else {
            let chosen = self.chosen(searching);
            let tokens = chosen.iter().map(Choice::token).collect();
            (chosen, self.browser.finder.arrange(tokens))
        };
        let ordered: Vec<Choice> = tokens
            .iter()
            .filter_map(|t| chosen.iter().find(|c| c.token() == *t).cloned())
            .collect();
        let chips = ordered
            .iter()
            .map(|c| {
                let t = c.token();
                ChipView {
                    key: t.key.into(),
                    value: c.label().into(),
                    tint: c.tint(p),
                    icon: match c {
                        Choice::Facet(Facet::Author { .. }) => Some(
                            div()
                                .size(px(16.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(self.choice_icon(c, p))
                                .into_any_element(),
                        ),
                        _ => None,
                    },
                }
            })
            .collect();
        let search = if packs {
            &self.browser.pack_finder
        } else {
            &self.browser.finder
        };
        let (typed, typing) = search.typing(KEYS, cx);
        let (menu, pick_first) = self.search_menu(&typing, text.trim().is_empty(), p);
        let picks = Rc::new(menu.picks);
        let on: OnAct<Shell> = Rc::new(move |this, act, window, cx| match act {
            Act::Pick(i) => {
                if let Some(pick) = picks.get(i).cloned() {
                    if !packs {
                        this.search_pick(pick, typed.clone(), window, cx);
                    } else if let Pick::Key(key) = pick {
                        let typed = typed.clone();
                        this.browser
                            .pack_finder
                            .replace(typed, &format!("{key}:"), window, cx);
                    } else {
                        this.fresh_search(window, cx);
                        this.search_pick(pick, 0..0, window, cx);
                        this.show_results(window, cx);
                        window.focus(&this.root_focus, cx);
                    }
                }
            }
            Act::Remove(i) => {
                if let Some(c) = ordered.get(i) {
                    this.unchoose(c, cx);
                }
            }
            Act::Submit if packs => {
                let text = this.browser.pack_finder.text(cx);
                if !text.trim().is_empty() {
                    this.search_from_packs(text, window, cx);
                }
            }
            Act::Submit => {
                this.remember_search(cx);
                this.browser.finder.close();
                cx.notify();
            }
            Act::Clear if packs => {
                this.browser.pack_finder.set_text(String::new(), window, cx);
                cx.notify();
            }
            Act::Clear => this.clear_search_and_filters(window, cx),
        });
        let field = TokenField {
            id: if packs { "pack-search" } else { "browser-search" },
            chips,
            menu: menu.sections,
            pick_first,
            get: if packs { pack_finder } else { finder },
            on,
            height: if bar { BAR_FIELD_H } else { FIELD_H },
            placeholder: bar.then(|| tr("Search addons and creators")),
        };
        let search = if packs {
            &self.browser.pack_finder
        } else {
            &self.browser.finder
        };
        field.render(search, p, cx)
    }

    /// Drops the addons' search and filters, for a new search made on Mod Packs.
    fn fresh_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hide_code = self.browser.hide_code;
        self.clear_search_and_filters(window, cx);
        self.browser.hide_code = hide_code;
        self.browser.trail = Default::default();
    }

    /// Carries what is typed on Mod Packs into the addons' search, where the typing goes on.
    fn search_from_packs(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.fresh_search(window, cx);
        self.browser.finder.set_text(text, window, cx);
        self.show_results(window, cx);
        self.browser.finder.focus(window, cx);
    }

    /// Goes from Mod Packs to the addons, leaving its field empty.
    fn show_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.browser.pack_finder.set_text(String::new(), window, cx);
        self.browser.pack_finder.close();
        self.open_page(Page::Browser, cx);
    }

    /// The "Try" chips over the right of an empty search: tokens to click, each running that search.
    pub(super) fn search_hints(&mut self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let idle = !self.browser.finder.focused()
            && self.browser.finder.text(cx).is_empty()
            && self.chosen(false).is_empty();
        if !idle || self.discover_width() < 1080. || self.browser.addons.is_empty() {
            return None;
        }
        let top = self.browser.all_creators().into_iter().next().map(|c| c.name);
        let mut hints: Vec<String> = top.map(|name| format!("author:{name}")).into_iter().collect();
        if self.browser.typed() {
            hints.extend(
                self.browser
                    .shelves()
                    .into_iter()
                    .flatten()
                    .flatten()
                    .next()
                    .map(|c| format!("category:{}", c.label())),
            );
        }
        hints.push("is:installed".to_owned());
        if self.coop_shown() {
            hints.push("is:coop".to_owned());
        }
        hints.push("is:starred".to_owned());
        let tint = p.tab_discover;
        let chips = hints.into_iter().enumerate().map(|(i, text)| {
            let run = text.clone();
            div()
                .id(("browser-hint", i))
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .bg(p.surface.blend(tint.opacity(0.16)))
                .text_size(font_px(13.))
                .text_color(tint.blend(p.text.opacity(0.6)))
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface.blend(tint.opacity(0.32))))
                .child(text)
                .on_click(cx.listener(move |this, _, window, cx| this.run_search(&run, window, cx)))
        });
        Some(
            h_flex()
                .absolute()
                .top_0()
                .right(px(92.))
                .h(px(54.))
                .gap(px(8.))
                .items_center()
                .child(
                    div()
                        .text_size(font_px(13.))
                        .text_color(p.text_placeholder)
                        .child(tr("Try")),
                )
                .children(chips),
        )
    }

    /// Ctrl+K anywhere on Discover's grid, or / when nothing else has the keyboard, puts the cursor in the search.
    /// True when the key did that.
    pub(crate) fn discover_key(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let shown = if self.navigation.page == Page::Modpacks {
            self.discover_search_room()
        } else {
            self.discover_grid()
        };
        if !shown {
            return false;
        }
        let k = &ev.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let free = window.focused(cx).is_none_or(|f| f == self.root_focus);
        let search = if self.navigation.page == Page::Modpacks {
            &self.browser.pack_finder
        } else {
            &self.browser.finder
        };
        let wanted = (ctrl && k.key == "k") || (k.key == "/" && !ctrl && free && !search.focused());
        if wanted {
            search.focus(window, cx);
        }
        wanted
    }
}

fn finder(shell: &mut Shell) -> &mut TokenSearch {
    &mut shell.browser.finder
}

fn pack_finder(shell: &mut Shell) -> &mut TokenSearch {
    &mut shell.browser.pack_finder
}

/// The search state the browser keeps, for its constructor.
pub(super) fn new_search(window: &mut Window, cx: &mut Context<Shell>) -> TokenSearch {
    TokenSearch::new(
        tr("Search addons, or try author: category: is:"),
        finder,
        window,
        cx,
    )
}

/// The search state of the field over Mod Packs, for the browser's constructor.
pub(super) fn new_pack_search(window: &mut Window, cx: &mut Context<Shell>) -> TokenSearch {
    let search = TokenSearch::new(tr("Search addons and creators"), pack_finder, window, cx);
    cx.subscribe_in(
        &search.input,
        window,
        |shell, input, e: &InputEvent, window, cx| {
            if !matches!(e, InputEvent::Change) {
                return;
            }
            // Text an input method is still composing stays put until it is committed.
            let composing = input.update(cx, |s, cx| s.marked_text_range(window, cx).is_some());
            let text = input.read(cx).value().to_string();
            if !composing && !text.trim().is_empty() && shell.navigation.page == Page::Modpacks {
                shell.search_from_packs(text, window, cx);
            }
        },
    )
    .detach();
    search
}
