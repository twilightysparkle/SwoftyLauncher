use super::feed::{Post, format_date};
use super::markdown::{Align, Block, SITE, Span, Table, safe_url};
use super::state::{NewsPane, NewsRow, STACK_BELOW, StackedRow};
use crate::shell::Shell;
use crate::shell::tabs::Tab;
use crate::ui::kit::{Btn, DisplayText, heading, muted, surface};
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::{GAP, GUTTER};
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::sync::{Arc, LazyLock};
use swofty_core::game::GameId;
use swofty_i18n::{tr, trf};

pub(super) const TEXT: f32 = 14.;

pub(super) const LINE: f32 = 22.;

pub(super) fn rich(id: String, spans: &[Span], p: Palette, mono: &SharedString) -> AnyElement {
    let mut text = String::new();
    let mut highlights = Vec::new();
    let mut fonts = Vec::new();
    let mut ranges = Vec::new();
    let mut urls = Vec::new();
    for span in spans {
        let start = text.len();
        text.push_str(&span.text);
        let range = start..text.len();
        let mut style = HighlightStyle::default();
        if span.strong {
            style.font_weight = Some(FontWeight::BOLD);
            style.color = Some(p.text);
        }
        if span.emphasis {
            style.font_style = Some(FontStyle::Italic);
        }
        if span.code {
            style.color = Some(p.text);
            style.background_color = Some(p.elevated);
            fonts.push((range.clone(), mono.clone()));
        }
        if let Some(url) = &span.link {
            style.color = Some(p.accent_hover);
            style.underline = Some(UnderlineStyle {
                thickness: px(1.),
                color: Some(p.accent_hover.opacity(0.45)),
                wavy: false,
            });
            ranges.push(range.clone());
            urls.push(url.clone());
        }
        if style != HighlightStyle::default() {
            highlights.push((range, style));
        }
    }
    let styled = StyledText::new(text)
        .with_highlights(highlights)
        .with_font_family_overrides(fonts);
    if ranges.is_empty() {
        return styled.into_any_element();
    }
    InteractiveText::new(SharedString::from(id), styled)
        .on_click(ranges, move |ix, _, cx| {
            if let Some(url) = urls.get(ix) {
                cx.open_url(url);
            }
        })
        .into_any_element()
}

pub(super) fn parsed_body(post: &Post) -> Vec<Block> {
    if post.body.trim().is_empty() {
        vec![Block::Paragraph(super::markdown::inline(&post.summary))]
    } else {
        super::markdown::parse(&post.body)
    }
}

pub(crate) fn render_markdown(id: &str, text: &str, p: Palette, mono: &SharedString) -> Vec<AnyElement> {
    blocks_view(id, &super::markdown::parse(text), p, mono)
}

pub(super) fn blocks_view(
    prefix: &str,
    blocks: &[Block],
    p: Palette,
    mono: &SharedString,
) -> Vec<AnyElement> {
    blocks
        .iter()
        .enumerate()
        .map(|(i, block)| block_view(prefix, i, block, i.checked_sub(1).map(|j| &blocks[j]), p, mono))
        .collect()
}

pub(super) fn block_view(
    prefix: &str,
    i: usize,
    block: &Block,
    previous: Option<&Block>,
    p: Palette,
    mono: &SharedString,
) -> AnyElement {
    let text = p.text.opacity(0.84);
    let id = format!("{prefix}-{i}");
    let top = match (previous, block) {
        (None, _) => 0.,
        (_, Block::Heading(..)) => 26.,
        (Some(Block::Heading(..)), _) => 8.,
        (Some(Block::Item { .. }), Block::Item { .. }) => 8.,
        (_, Block::Rule) | (Some(Block::Rule), _) => 22.,
        (_, Block::Table(_) | Block::Columns(_)) | (Some(Block::Table(_) | Block::Columns(_)), _) => 16.,
        _ => 12.,
    };
    let el = match block {
        Block::Heading(level, spans) => div()
            .text_size(font_px(match level {
                1 => 21.,
                2 => 18.,
                _ => 15.5,
            }))
            .line_height(line_px(if *level <= 2 { 26. } else { 22. }))
            .font_weight(FontWeight::BOLD)
            .text_color(p.text)
            .child(rich(id, spans, p, mono))
            .into_any_element(),
        Block::Paragraph(spans) => div()
            .text_color(text)
            .child(rich(id, spans, p, mono))
            .into_any_element(),
        Block::Item { depth, number, spans } => h_flex()
            .items_start()
            .gap(px(12.))
            .pl(px(2. + 22. * *depth as f32))
            .child(match number {
                Some(n) => div()
                    .min_w(px(18.))
                    .flex_shrink_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent_hover)
                    .child(format!("{n}.")),
                None => div()
                    .mt((line_px(LINE) - px(6.)) / 2.)
                    .size(px(6.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(if *depth == 0 { p.accent } else { p.text_placeholder }),
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(text)
                    .child(rich(id, spans, p, mono)),
            )
            .into_any_element(),
        Block::Quote(spans) => div()
            .pl(px(14.))
            .border_l_2()
            .border_color(p.accent)
            .text_color(p.text_muted)
            .child(rich(id, spans, p, mono))
            .into_any_element(),
        Block::Code(code) => div()
            .px(px(14.))
            .py(px(10.))
            .rounded(px(6.))
            .bg(p.chrome)
            .border_1()
            .border_color(p.border_variant)
            .font_family(mono.clone())
            .text_size(font_px(13.))
            .line_height(line_px(20.))
            .text_color(p.text)
            .child(code.clone())
            .into_any_element(),
        Block::Rule => div().h(px(1.)).bg(p.border_variant).into_any_element(),
        Block::Table(table) => table_view(&id, table, p, mono),
        Block::Columns(columns) => div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap_x(px(COLUMN_GAP))
            .gap_y(px(16.))
            .children(columns.iter().enumerate().map(|(c, blocks)| {
                v_flex().flex_1().min_w(px(COLUMN_MIN)).children(blocks_view(
                    &format!("{id}-c{c}"),
                    blocks,
                    p,
                    mono,
                ))
            }))
            .into_any_element(),
    };
    div().pt(px(top)).child(el).into_any_element()
}

const COLUMN_MIN: f32 = 220.;

const COLUMN_GAP: f32 = 24.;

/// What the top bar, the news and the gaps between them keep of the page's height before the banner gets any.
const BESIDE_HERO: f32 = 535.;

/// Whether a page this high leaves the banner too little room for its title, three lines and buttons at full size.
pub(super) fn tight_hero(page_height: f32, narrow: bool) -> bool {
    page_height - BESIDE_HERO < if narrow { 236. } else { 260. }
}

const CELL_CHAR: f32 = 8.5;

const CELL_PADDING: f32 = 25.;

const CELL_MIN: f32 = 32.;

const CELL_MAX: f32 = 180.;

const CELL_RADIUS: f32 = 6.;

fn table_view(id: &str, table: &Table, p: Palette, mono: &SharedString) -> AnyElement {
    let width = table.align.len();
    let min_width: f32 = table
        .longest_words()
        .iter()
        .map(|&chars| (chars as f32 * CELL_CHAR + CELL_PADDING).clamp(CELL_MIN, CELL_MAX))
        .sum();
    let last = table.rows.len();
    let rows = std::iter::once(&table.head).chain(&table.rows);
    let cells = rows.enumerate().flat_map(|(r, row)| {
        row.iter()
            .zip(&table.align)
            .enumerate()
            .map(move |(c, (spans, align))| {
                let (head, left, right) = (r == 0, c == 0, c + 1 == width);
                div()
                    .min_w_0()
                    .px(px(12.))
                    .py(px(7.))
                    .border_color(p.border_variant)
                    .border_r_1()
                    .border_b_1()
                    .when(head, |d| d.border_t_1())
                    .when(left, |d| d.border_l_1())
                    .when(head && left, |d| d.rounded_tl(px(CELL_RADIUS)))
                    .when(head && right, |d| d.rounded_tr(px(CELL_RADIUS)))
                    .when(r == last && left, |d| d.rounded_bl(px(CELL_RADIUS)))
                    .when(r == last && right, |d| d.rounded_br(px(CELL_RADIUS)))
                    .when(head, |d| {
                        d.bg(p.elevated.opacity(0.55))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                    })
                    .when(!head && r % 2 == 0, |d| d.bg(p.hover.opacity(0.35)))
                    .map(|d| match align {
                        Align::Center => d.text_center(),
                        Align::Right => d.text_right(),
                        Align::Left | Align::None => d,
                    })
                    .child(rich(format!("{id}-{r}-{c}"), spans, p, mono))
            })
    });
    div()
        .id(SharedString::from(format!("{id}-table")))
        .flex()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .child(
            div()
                .grid()
                .grid_cols_max_content(width as u16)
                .min_w(px(min_width))
                .children(cells),
        )
        .into_any_element()
}

pub(super) fn changelog_header(count: usize, p: Palette, refresh: impl IntoElement) -> Div {
    changelog_head(
        tr("Changelogs"),
        trf!("{count} releases", count = count),
        p,
        refresh,
    )
}

/// The heading with the count and the refresh button at its right, or below it where a language's heading is too long.
pub(super) fn changelog_head(
    title: &'static str,
    releases: String,
    p: Palette,
    refresh: impl IntoElement,
) -> Div {
    h_flex()
        .flex_shrink_0()
        .flex_wrap()
        .px(px(24.))
        .pt(px(20.))
        .pb(px(10.))
        .gap(px(8.))
        .items_center()
        .child(
            heading(title, 30.)
                .debug_selector(|| "changelog-title".into())
                .min_w_0()
                .truncate(),
        )
        .child(
            h_flex()
                .flex_grow(1.)
                .flex_shrink_0()
                .gap(px(8.))
                .items_center()
                .justify_end()
                .child(
                    muted(releases, p)
                        .debug_selector(|| "changelog-count".into())
                        .whitespace_nowrap(),
                )
                .child(refresh),
        )
}

pub(super) fn changelog_row(post: &Post, index: usize, p: Palette) -> AnyElement {
    let first = index == 0;
    let url = post.url.as_deref().and_then(safe_url);
    let current = post.version() == env!("CARGO_PKG_VERSION");
    let enter = (SharedString::from(format!("changelog-enter-{}", post.id)), index);
    let row = v_flex()
        .id(SharedString::from(format!("news-{}", post.id)))
        .flex_shrink_0()
        .mx(px(24.))
        .py(px(13.))
        .gap(px(3.))
        .when(!first, |d| d.border_t_1().border_color(p.border))
        .when_some(url, |d, url| {
            d.cursor_pointer().on_click(move |_, _, cx| cx.open_url(&url))
        })
        .child(
            h_flex()
                .flex_wrap()
                .gap_x(px(10.))
                .items_center()
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_size(font_px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(post.version().to_owned()),
                )
                .when(current, |d| {
                    d.child(
                        div()
                            .flex_shrink_0()
                            .text_size(font_px(13.))
                            .text_color(p.accent_hover)
                            .child(tr("Installed")),
                    )
                })
                .child(div().flex_1())
                .child(
                    muted(format_date(&post.date), p)
                        .flex_shrink_0()
                        .whitespace_nowrap(),
                ),
        )
        .when(!post.summary.is_empty(), |d| {
            d.child(
                div()
                    .text_size(font_px(14.))
                    .line_height(line_px(19.))
                    .text_color(p.text_muted)
                    .line_clamp(3)
                    .text_ellipsis()
                    .child(post.summary.clone()),
            )
        });
    if enter.1 < 8 {
        row.enter_nth(enter.0, enter.1, Enter::RISE)
    } else {
        row.into_any_element()
    }
}

pub(super) fn empty(text: &'static str, p: Palette) -> Div {
    div()
        .py(px(4.))
        .text_size(font_px(13.))
        .text_color(p.text_placeholder)
        .child(text)
}

/// A game's wide cover art.
pub(crate) fn art(game: GameId) -> Arc<Image> {
    static F1: LazyLock<Arc<Image>> = LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Webp,
            include_bytes!("../../../assets/art/f1-25.webp").to_vec(),
        ))
    });
    static OC2: LazyLock<Arc<Image>> = LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Webp,
            include_bytes!("../../../assets/art/overcooked-2.webp").to_vec(),
        ))
    });
    static F1M: LazyLock<Arc<Image>> = LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Webp,
            include_bytes!("../../../assets/art/f1-manager-24.webp").to_vec(),
        ))
    });
    match game {
        GameId::F1_25 => F1.clone(),
        GameId::Overcooked2 => OC2.clone(),
        GameId::F1Manager24 => F1M.clone(),
    }
}

enum Go {
    Tab(Tab),
    Login,
}

struct Pitch {
    headline: &'static str,
    line: &'static str,
    main: (&'static str, Go),
    second: Option<(&'static str, Go)>,
}

impl Shell {
    fn pitch(&self) -> Pitch {
        let game = self.games.active;
        let signed = self.signed_in();
        let mp = signed && self.nav_mp();
        let coop = signed && self.nav_coop() && game == GameId::F1_25;
        let discover = |label| (label, Go::Tab(Tab::Discover));
        match (game, signed, mp) {
            (_, false, _) => Pitch {
                headline: tr("Race together"),
                line: tr(
                    "Log in to add friends, chat and play together, and to unlock Multiplayer and Co-op when your account has them.",
                ),
                main: (tr("Log in"), Go::Login),
                second: Some(discover(tr("Discover addons"))),
            },
            (GameId::F1_25, _, true) => Pitch {
                headline: tr("Race with friends"),
                line: tr("See who is in each open room before you join, or share one career in Co-op."),
                main: (tr("Find a room"), Go::Tab(Tab::Multiplayer)),
                second: coop.then_some((tr("Start a Co-op career"), Go::Tab(Tab::Coop))),
            },
            (GameId::F1_25, _, false) if coop => Pitch {
                headline: tr("Share a career"),
                line: tr("Start a Co-op career with a friend and take turns on the same save."),
                main: (tr("Start a Co-op career"), Go::Tab(Tab::Coop)),
                second: Some(discover(tr("Discover addons"))),
            },
            (GameId::F1Manager24, _, true) => Pitch {
                headline: tr("Manage together"),
                line: tr("Open rooms for F1 Manager 2024 careers: see who is in each one before you join."),
                main: (tr("Find a room"), Go::Tab(Tab::Multiplayer)),
                second: Some(discover(tr("Discover addons"))),
            },
            (GameId::Overcooked2, _, true) => Pitch {
                headline: tr("Cook with friends"),
                line: tr("See who is in each open room before you join, then pick a custom kitchen."),
                main: (tr("Find a room"), Go::Tab(Tab::Multiplayer)),
                second: Some(discover(tr("Discover addons"))),
            },
            (GameId::F1_25, _, _) => Pitch {
                headline: tr("Make F1 25 yours"),
                line: tr("Cars, tracks, seasons and tools from the community, installed in one click."),
                main: (tr("Discover addons"), Go::Tab(Tab::Discover)),
                second: Some((tr("Open your library"), Go::Tab(Tab::Library))),
            },
            (GameId::F1Manager24, _, _) => Pitch {
                headline: tr("Rebuild the grid"),
                line: tr("Edit teams, drivers and seasons, and play your own version of F1 Manager 2024."),
                main: (tr("Discover addons"), Go::Tab(Tab::Discover)),
                second: Some((tr("Open your library"), Go::Tab(Tab::Library))),
            },
            (GameId::Overcooked2, _, _) => Pitch {
                headline: tr("Cook up something new"),
                line: tr("Custom levels and tools from the community, installed in one click."),
                main: (tr("Discover addons"), Go::Tab(Tab::Discover)),
                second: Some((tr("Open your library"), Go::Tab(Tab::Library))),
            },
        }
    }

    fn home_hero(&self, short: bool, narrow: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let pitch = self.pitch();
        let button = |id: &'static str, (label, go): (&'static str, Go), main: bool| {
            let b = Btn::new(id, label, p).on_click(cx.listener(move |this, _, window, cx| match go {
                Go::Tab(tab) => this.open_tab(tab, cx),
                Go::Login => crate::shell::account::open_login_sheet(this, window, cx),
            }));
            if main { b.go() } else { b }
        };
        let fade = |a: u32| rgba(0x14161d00 | a);
        div()
            .relative()
            .w_full()
            .h(px(if short { 210. } else { 306. }))
            .min_h(px(190.))
            .flex_shrink(1.)
            .rounded(px(12.))
            .overflow_hidden()
            .bg(p.surface)
            .child(
                img(art(self.games.active))
                    .rounded(px(12.))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .w(relative(0.45))
                    .rounded_l(px(12.))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(fade(0xf0), 0.1),
                        linear_color_stop(fade(0xb8), 1.),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(relative(0.45))
                    .h_full()
                    .w(relative(0.30))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(fade(0xb8), 0.),
                        linear_color_stop(fade(0x00), 1.),
                    )),
            )
            .child(
                v_flex()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .justify_end()
                    .items_start()
                    .px(px(28.))
                    .py(px(if short { 18. } else { 28. }))
                    .child(
                        div()
                            .display(match (short, narrow) {
                                (true, _) => 44.,
                                (_, true) => 52.,
                                _ => 76.,
                            })
                            .text_color(p.on_accent)
                            .child(pitch.headline.to_uppercase())
                            .enter_nth(
                                SharedString::from(format!("hero-title-{}", pitch.headline)),
                                0,
                                Enter::RISE,
                            ),
                    )
                    .child(
                        div()
                            .max_w(px(if short { 640. } else { 420. }))
                            .mt(px(if short { 6. } else { 8. }))
                            .mb(px(if short { 12. } else { 20. }))
                            .text_size(font_px(15.))
                            .line_height(line_px(21.))
                            .text_color(p.on_accent)
                            .child(pitch.line)
                            .enter_nth(
                                SharedString::from(format!("hero-line-{}", pitch.headline)),
                                1,
                                Enter::RISE,
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(button("hero-main", pitch.main, true))
                            .children(pitch.second.map(|s| button("hero-second", s, false)))
                            .enter_nth(
                                SharedString::from(format!("hero-buttons-{}", pitch.headline)),
                                2,
                                Enter::RISE,
                            ),
                    ),
            )
            .into_any_element()
    }

    fn refresh_button(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        Btn::icon_only("news-refresh", IconName::RefreshCw, p)
            .small()
            .tooltip(tr("Refresh"))
            .disabled(self.news.fetching)
            .on_click(cx.listener(|this, _, _, cx| super::News::fetch(this, cx)))
    }

    fn discord_box(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        static ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../../assets/discord-server.png").to_vec(),
            ))
        });
        surface(p)
            .flex_shrink_0()
            .child(
                h_flex()
                    .px(px(24.))
                    .py(px(18.))
                    .gap(px(16.))
                    .items_center()
                    .child(
                        div()
                            .size(px(48.))
                            .flex_shrink_0()
                            .rounded(px(12.))
                            .overflow_hidden()
                            .child(img(ICON.clone()).size_full()),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("Swofty Developments on Discord")),
                            )
                            .child(div().text_size(font_px(14.)).text_color(p.text_muted).child(tr(
                                "Get help from the developers and hear about new releases first.",
                            ))),
                    )
                    .child(
                        Btn::new("discord-join", tr("Join the Discord"), p)
                            .on_click(|_, _, cx| cx.open_url(crate::ui::discord::INVITE)),
                    )
                    .child(
                        Btn::icon_only("discord-banner-dismiss", IconName::X, p)
                            .small()
                            .tooltip(tr("Dismiss"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dismiss_card(crate::ui::discord::BANNER_CARD_ID, cx);
                            })),
                    ),
            )
            .enter("discord-card-enter", Enter::RISE)
    }

    pub(crate) fn is_card_dismissed(&self, id: &str) -> bool {
        self.store.config().dismissed_cards.contains(id)
    }

    pub(crate) fn dismiss_card(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        if config.dismissed_cards.insert(id.to_string()) {
            self.store.save_config(&config).ok();
            cx.notify();
        }
    }

    pub(crate) fn news_page(&mut self, p: Palette, short: bool, cx: &mut Context<Self>) -> AnyElement {
        if self.news.stale() {
            super::News::fetch(self, cx);
        }
        let stacked = self.layout.content_width < STACK_BELOW;
        let side = (self.layout.content_width * 0.27).clamp(280., 380.);
        let side = self.ad_rail_width().map_or(side, |w| side.max(w));
        let show_banner = !self.is_card_dismissed(crate::ui::discord::BANNER_CARD_ID);
        self.news_scroll.sync(&self.news, short, stacked, show_banner);
        if stacked {
            return self.stacked_news(short, cx);
        }
        let narrow = self.layout.content_width < 1000.;
        let status = self.news.subtitle();
        let hero = self.home_hero(
            short || tight_hero(self.layout.page_height, narrow),
            narrow,
            p,
            cx,
        );
        let posts = self.news_posts(p, cx);
        let changelogs = self.changelogs(p, cx);
        let columns = h_flex()
            .flex_1()
            .min_h(px(360.))
            .items_stretch()
            .gap(px(GAP))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .gap(px(GAP))
                    .child(posts)
                    .when(show_banner, |d| d.child(self.discord_box(p, cx))),
            )
            .child(
                v_flex()
                    .w(px(side))
                    .flex_shrink_0()
                    .min_h_0()
                    .gap(px(GAP))
                    .child(changelogs)
                    .children(self.ad_rail(p)),
            );
        v_flex()
            .size_full()
            .px(px(GUTTER))
            .pt(px(GAP))
            .pb(px(GAP))
            .gap(px(GAP))
            .child(hero)
            .when(!status.is_empty(), |d| d.child(muted(status, p).flex_shrink_0()))
            .child(columns)
            .into_any_element()
    }

    pub(super) fn news_scrollbar(&self, pane: NewsPane, cx: &Context<Self>) -> Div {
        self.news_scroll.motion[pane as usize].overlay(self.news_scroll.list(pane), cx)
    }

    pub(super) fn news_posts(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let frame = surface(p).flex().flex_col().relative().overflow_hidden();
        if self.news_scroll.rows.is_empty() {
            return frame
                .flex_1()
                .child(empty(tr("No news yet."), p).p(px(32.)))
                .into_any_element();
        }
        let scroll = &self.news_scroll.articles;
        frame
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                list(
                    scroll.clone(),
                    cx.processor(|this, i, _, cx| {
                        let p = crate::ui::theme::palette(cx);
                        let mono = cx.theme().mono_font_family.clone();
                        div()
                            .w_full()
                            .px(px(28.))
                            .when(i == 0, |d| d.pt(px(24.)))
                            .when(i + 1 == this.news_scroll.rows.len(), |d| d.pb(px(28.)))
                            .child(this.news_row(i, p, &mono))
                            .into_any_element()
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
            .child(self.news_scrollbar(NewsPane::Articles, cx))
            .into_any_element()
    }

    pub(super) fn news_row(&self, i: usize, p: Palette, mono: &SharedString) -> AnyElement {
        let Some(row) = self.news_scroll.rows.get(i) else {
            return div().into_any_element();
        };
        let content = match *row {
            NewsRow::Header(pi, first) => {
                let header = self.article_header(&self.news.posts[pi], first, p);
                if pi < 3 {
                    div().child(header).enter_nth(
                        SharedString::from(format!("article-enter-{}", self.news.posts[pi].id)),
                        pi,
                        Enter::RISE,
                    )
                } else {
                    header
                }
            }
            NewsRow::Block(pi, bi) => {
                let blocks = &self.news.blocks[pi];
                div()
                    .text_size(font_px(TEXT))
                    .line_height(line_px(LINE))
                    .when(bi == 0, |d| d.pt(px(10.)))
                    .child(block_view(
                        &format!("news-{}", self.news.posts[pi].id),
                        bi,
                        &blocks[bi],
                        bi.checked_sub(1).map(|j| &blocks[j]),
                        p,
                        mono,
                    ))
                    .into_any_element()
            }
            NewsRow::Link(pi) => self
                .article_link(&self.news.posts[pi], p)
                .unwrap_or_else(|| div().into_any_element()),
            NewsRow::Separator => {
                return div()
                    .py(px(30.))
                    .child(div().h(px(1.)).bg(p.border))
                    .into_any_element();
            }
        };
        div().w_full().max_w(px(820.)).child(content).into_any_element()
    }

    pub(super) fn article_header(&self, post: &Post, first: bool, p: Palette) -> AnyElement {
        let image = post.image.as_ref().and_then(|u| self.news.images.get(u)).cloned();
        v_flex()
            .flex_shrink_0()
            .w_full()
            .max_w(px(820.))
            .children(image.map(|i| {
                div()
                    .w_full()
                    .h(px(220.))
                    .mb(px(22.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .child(img(i).size_full().object_fit(ObjectFit::Cover))
            }))
            .child(muted(format_date(&post.date), p))
            .child(
                div()
                    .pt(px(4.))
                    .display(if first { 42. } else { 34. })
                    .child(post.title.clone()),
            )
            .into_any_element()
    }

    pub(super) fn article_link(&self, post: &Post, p: Palette) -> Option<AnyElement> {
        let url = post.url.as_deref().and_then(safe_url)?;
        let on_site = url.starts_with(SITE);
        Some(
            h_flex()
                .pt(px(22.))
                .child(
                    Btn::new(
                        SharedString::from(format!("news-open-{}", post.id)),
                        if on_site {
                            tr("Read on launcher.swofty.net")
                        } else {
                            tr("Open in browser")
                        },
                        p,
                    )
                    .icon(IconName::ExternalLink)
                    .on_click(move |_, _, cx| cx.open_url(&url)),
                )
                .into_any_element(),
        )
    }

    pub(super) fn changelogs(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let scroll = &self.news_scroll.releases;
        let count = self.news_scroll.release_indices.len();
        surface(p)
            .flex()
            .flex_col()
            .overflow_hidden()
            .flex_1()
            .min_h_0()
            .child(changelog_header(count, p, self.refresh_button(p, cx)))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .when(count == 0, |d| {
                        d.child(empty(tr("No release notes yet."), p).px(px(24.)).py(px(12.)))
                    })
                    .child(
                        list(
                            scroll.clone(),
                            cx.processor(|this, i, _, cx| {
                                let p = crate::ui::theme::palette(cx);
                                let row = this
                                    .news_scroll
                                    .release_indices
                                    .get(i)
                                    .map(|&pi| changelog_row(&this.news.posts[pi], i, p));
                                div().w_full().children(row).into_any_element()
                            }),
                        )
                        .flex_1()
                        .min_h_0(),
                    )
                    .child(self.news_scrollbar(NewsPane::Releases, cx)),
            )
            .into_any_element()
    }

    pub(super) fn stacked_news(&self, short: bool, cx: &mut Context<Self>) -> AnyElement {
        let scroll = &self.news_scroll.stacked;
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .child(
                list(
                    scroll.clone(),
                    cx.processor(move |this, i, _, cx| {
                        let p = crate::ui::theme::palette(cx);
                        let mono = cx.theme().mono_font_family.clone();
                        let news = this.news_scroll.rows.len();
                        let releases = this.news_scroll.release_indices.len();
                        let panel = || div().bg(p.surface);
                        let gap = px(GAP);
                        let row = match this.news_scroll.stacked_rows[i] {
                            StackedRow::Hero => this.home_hero(short, true, p, cx),
                            StackedRow::Banner => {
                                div().pb(gap).child(this.discord_box(p, cx)).into_any_element()
                            }
                            StackedRow::ArticlesTop => panel()
                                .rounded_t(px(12.))
                                .pt(px(24.))
                                .when(news == 0, |d| d.child(empty(tr("No news yet."), p).px(px(24.))))
                                .into_any_element(),
                            StackedRow::Article(row) => panel()
                                .px(px(24.))
                                .child(this.news_row(row, p, &mono))
                                .into_any_element(),
                            StackedRow::ArticlesBottom => {
                                panel().rounded_b(px(12.)).h(px(28.)).mb(gap).into_any_element()
                            }
                            StackedRow::ReleasesHeader => panel()
                                .rounded_t(px(12.))
                                .child(changelog_header(releases, p, this.refresh_button(p, cx)))
                                .when(releases == 0, |d| {
                                    d.child(empty(tr("No release notes yet."), p).px(px(24.)).py(px(12.)))
                                })
                                .into_any_element(),
                            StackedRow::Release(ri) => {
                                let pi = this.news_scroll.release_indices[ri];
                                panel()
                                    .child(changelog_row(&this.news.posts[pi], ri, p))
                                    .into_any_element()
                            }
                            StackedRow::ReleasesBottom => {
                                panel().rounded_b(px(12.)).h(px(12.)).into_any_element()
                            }
                        };
                        div()
                            .w_full()
                            .px(px(GUTTER))
                            .pb(px(
                                if matches!(this.news_scroll.stacked_rows[i], StackedRow::Hero) {
                                    GAP
                                } else {
                                    0.
                                },
                            ))
                            .when(i == 0, |d| d.pt(px(GAP)))
                            .when(i + 1 == this.news_scroll.stacked_rows.len(), |d| d.pb(px(GAP)))
                            .child(row)
                            .into_any_element()
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
            .child(self.news_scrollbar(NewsPane::Stacked, cx))
            .into_any_element()
    }
}
