//! The Featured section at the top of Discover: this week's mod packs and addons under a gold heading, with the
//! time left until the next picks.

use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog;
use swofty_core::catalog::featured::{self, Featured};
use swofty_core::catalog::modpacks::Modpack;
use swofty_core::catalog::search::Query;
use swofty_core::game::GameId;
use swofty_core::updates::release::current_version;
use swofty_i18n::{tr, trf, trn};

use super::featured::{arrows, rail_card};
use super::*;
use crate::shell::{Page, Shell};
use crate::ui::format;
use crate::ui::kit::DisplayText;
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{ProgressBar, badge};

/// How old this week's picks get before they are fetched again.
const REFRESH: Duration = Duration::from_secs(30 * 60);
/// How long after a fetch that brought no running week the next one waits.
const RETRY: Duration = Duration::from_secs(5 * 60);

const CROWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108" viewBox="0 0 24 24" fill="url(#g)" stroke="url(#g)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="3" x2="0" y2="21"><stop offset="0" stop-color="#fff1c4"/><stop offset="0.5" stop-color="#f7c654"/><stop offset="1" stop-color="#c98a1d"/></linearGradient></defs><path d="M11.562 3.266a.5.5 0 0 1 .876 0L15.39 8.87a1 1 0 0 0 1.516.294L21.183 5.5a.5.5 0 0 1 .798.519l-2.834 10.246a1 1 0 0 1-.956.734H5.81a1 1 0 0 1-.957-.734L2.02 6.02a.5.5 0 0 1 .798-.519l4.276 3.664a1 1 0 0 0 1.516-.294z"/><path d="M5 21h14"/></svg>"##;

const GOLD_TOP: u32 = 0xfff1c4;
const GOLD_MIDDLE: u32 = 0xf7c654;
const GOLD_BOTTOM: u32 = 0xc98a1d;
const GOLD_LINE: u32 = 0xe2a637;
const GOLD_FIGURE: u32 = 0xffdf8e;
const GOLD_GLOW: u32 = 0xf4b942;

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The time `left`, in seconds, as figures and their units: days, then hours, minutes and seconds of two digits.
pub(super) fn countdown(left: i64) -> [(String, &'static str); 4] {
    let left = left.max(0);
    [
        ((left / 86_400).to_string(), tr("d")),
        (format!("{:02}", left / 3600 % 24), tr("h")),
        (format!("{:02}", left / 60 % 60), tr("m")),
        (format!("{:02}", left % 60), tr("s")),
    ]
}

/// Whether to fetch the picks now. `end` is when the week held ends, `asked_end` the end a fetch was already made
/// for once it passed, and `waited` how long ago the last fetch started.
pub(super) fn due(end: Option<i64>, asked_end: Option<i64>, now: i64, waited: Option<Duration>) -> bool {
    let Some(waited) = waited else {
        return true;
    };
    match end {
        Some(end) if now < end => waited >= REFRESH,
        Some(end) if asked_end != Some(end) => true,
        _ => waited >= RETRY,
    }
}

/// A card of the featured row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Card<'a> {
    Pack(&'a str),
    Addon(&'a str),
}

/// The cards of `week` in the row's order: the mod packs the registry lists, then the addons the catalog lists.
pub(super) fn cards<'a>(
    week: &'a Featured,
    has_pack: impl Fn(&str) -> bool,
    has_addon: impl Fn(&str) -> bool,
) -> Vec<Card<'a>> {
    let packs = week.modpacks.iter().filter(|id| has_pack(id));
    let addons = week.addons.iter().filter(|id| has_addon(id));
    packs
        .map(|id| Card::Pack(id))
        .chain(addons.map(|id| Card::Addon(id)))
        .collect()
}

/// The countdown's text. It is a view of its own so that its timer runs only while it is drawn.
pub(crate) struct Clock {
    end: i64,
    ticking: bool,
    _activation: Subscription,
}

impl Clock {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            end: 0,
            ticking: false,
            _activation: cx.observe_window_activation(window, |_, _, cx| cx.notify()),
        }
    }
}

impl Render for Clock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::theme::palette(cx);
        let left = (self.end - unix_now()).max(0);
        if left > 0 && !self.ticking && window.is_window_active() {
            self.ticking = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                this.update(cx, |clock, cx| {
                    clock.ticking = false;
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        h_flex()
            .gap(px(15.))
            .items_baseline()
            .justify_center()
            .text_size(font_px(14.))
            .text_color(p.text_muted)
            .child(tr("New picks in"))
            .children(countdown(left).map(|(figure, unit)| {
                h_flex()
                    .gap(px(4.))
                    .items_baseline()
                    .text_color(p.text_placeholder)
                    .child(
                        h_flex()
                            .min_w(px(30.))
                            .justify_end()
                            .display_bold(32.)
                            .text_color(rgb(GOLD_FIGURE))
                            .child(figure),
                    )
                    .child(unit)
            }))
    }
}

/// This week's picks and the fetching of them.
pub(crate) struct Showcase {
    week: Option<Featured>,
    fetching: bool,
    tried: Option<Instant>,
    asked_end: Option<i64>,
    clock: Entity<Clock>,
}

impl Showcase {
    pub(super) fn new(
        root: &std::path::Path,
        game: GameId,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Self {
        let week = (game == GameId::F1_25)
            .then(|| featured::cached(root))
            .flatten()
            .filter(|w| w.end > unix_now());
        let clock = cx.new(|cx| Clock::new(window, cx));
        if let Some(end) = week.as_ref().map(|w| w.end) {
            clock.update(cx, |c, _| c.end = end);
        }
        Self {
            week,
            fetching: false,
            tried: None,
            asked_end: None,
            clock,
        }
    }

    /// The week to show: one still running, or the one that just ended while the next is on its way.
    fn shown(&self) -> Option<&Featured> {
        showable(self.week.as_ref(), self.fetching, unix_now())
    }

    pub(super) fn left_game(&mut self) {
        self.fetching = false;
        self.tried = None;
    }
}

/// `week` while it has picks and hasn't ended, or has and the next one is on its way.
fn showable(week: Option<&Featured>, fetching: bool, now: i64) -> Option<&Featured> {
    week.filter(|w| !w.is_empty() && (fetching || w.end > now))
}

/// Ends a fetch: a failed one keeps the week there was.
fn settle(week: &mut Option<Featured>, fetching: &mut bool, fetched: Option<Featured>) {
    *fetching = false;
    if fetched.is_some() {
        *week = fetched;
    }
}

/// How many rows the `count` featured cards take in `room`, and whether they sit centred in it. A second row
/// shows only when it and the first are as long as the cards that fit across; until then one row scrolls.
fn featured_rows(count: usize, card: f32, room: f32) -> (usize, bool) {
    let span = |n: usize| n as f32 * card + n.saturating_sub(1) as f32 * GAP;
    let fit = (((room + GAP) / (card + GAP)).floor() as usize).max(1);
    let rows = if count > 1 && count.div_ceil(2) >= fit {
        2
    } else {
        1
    };
    (rows, span(count.div_ceil(rows)) < room)
}

/// `text` in the display face, filled from light to deep gold from its top to its foot.
fn gold_text(text: &'static str, size: f32) -> Div {
    const BANDS: usize = 16;
    let height = size * 1.1;
    let gold = |t: f32| -> Hsla {
        let (from, to, t) = if t < 0.5 {
            (GOLD_TOP, GOLD_MIDDLE, t * 2.)
        } else {
            (GOLD_MIDDLE, GOLD_BOTTOM, (t - 0.5) * 2.)
        };
        let (from, to) = (rgb(from), rgb(to));
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Rgba {
            r: mix(from.r, to.r),
            g: mix(from.g, to.g),
            b: mix(from.b, to.b),
            a: 1.,
        }
        .into()
    };
    let line = move || {
        div()
            .whitespace_nowrap()
            .display(size)
            .line_height(px(height))
            .child(text)
    };
    let band = height / BANDS as f32;
    div()
        .relative()
        .flex_shrink_0()
        .child(line().opacity(0.))
        .children((0..BANDS).map(|i| {
            let top = band * i as f32;
            div()
                .absolute()
                .top(px(top))
                .left_0()
                .right_0()
                .h(px(band + 0.6))
                .overflow_hidden()
                .child(
                    line()
                        .absolute()
                        .top(px(-top))
                        .left_0()
                        .text_color(gold(i as f32 / (BANDS - 1) as f32)),
                )
        }))
}

fn crown() -> Img {
    static IMAGE: LazyLock<Arc<Image>> =
        LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Svg, CROWN.to_vec())));
    img(IMAGE.clone()).size(px(54.)).flex_shrink_0()
}

/// One of the thin gold lines beside the heading, fading out away from it.
fn gold_line(width: f32, left: bool) -> Div {
    let gold: Hsla = rgb(GOLD_LINE).into();
    let (from, to) = if left {
        (gold.opacity(0.), gold)
    } else {
        (gold, gold.opacity(0.))
    };
    div().w(px(width)).h(px(2.)).rounded_full().bg(linear_gradient(
        90.,
        linear_color_stop(from, 0.),
        linear_color_stop(to, 1.),
    ))
}

impl Shell {
    /// Fetches this week's picks when they are old or their week has ended, and the mod packs they name.
    pub(super) fn follow_featured(&mut self, cx: &mut Context<Self>) {
        if self.browser.game != GameId::F1_25 {
            return;
        }
        let s = &mut self.browser.showcase;
        let now = unix_now();
        let end = s.week.as_ref().map(|w| w.end);
        if !s.fetching && due(end, s.asked_end, now, s.tried.map(|t| t.elapsed())) {
            s.fetching = true;
            s.tried = Some(Instant::now());
            s.asked_end = end.filter(|&end| now >= end);
            self.fetch_featured(cx);
        }
        if self
            .browser
            .showcase
            .shown()
            .is_some_and(|w| !w.modpacks.is_empty())
        {
            self.follow_modpacks(cx);
        }
    }

    fn fetch_featured(&mut self, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        let visit = self.browser.feed.visit();
        cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_executor()
                .spawn(async move { featured::fetch(&root) })
                .await;
            this.update(cx, |shell, cx| {
                if !shell.browser.feed.current(&visit) {
                    return;
                }
                let fetched = fetched
                    .inspect_err(|e| {
                        catalog::log(&shell.store.root, &format!("featured picks failed: {e}"));
                    })
                    .ok();
                let s = &mut shell.browser.showcase;
                if let Some(end) = fetched.as_ref().map(|w| w.end) {
                    s.clock.update(cx, |c, cx| {
                        c.end = end;
                        cx.notify();
                    });
                }
                settle(&mut s.week, &mut s.fetching, fetched);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The cards of the featured row, none when there is nothing to feature.
    pub(super) fn featured_cards(&self) -> Vec<Card<'_>> {
        self.browser.showcase.shown().map_or_else(Vec::new, |week| {
            cards(
                week,
                |id| self.modpacks.list.iter().any(|m| m.id == id),
                |id| {
                    self.browser
                        .find(id)
                        .is_some_and(|a| !(self.browser.hide_code && a.native(&current_version())))
                },
            )
        })
    }

    /// The ids of the addons in the featured row, which the category rows below leave out.
    pub(super) fn featured_addons(&self) -> BTreeSet<String> {
        self.featured_cards()
            .into_iter()
            .filter_map(|c| match c {
                Card::Addon(id) => Some(id.to_owned()),
                Card::Pack(_) => None,
            })
            .collect()
    }

    /// The Featured section: the heading and the countdown, then the cards in one row, or two that scroll together.
    pub(super) fn featured_section(&mut self, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let rail = self.browser.rails.entry(None).or_default().clone();
        let card_w = rail_card(width);
        let query = Query::default();
        let installed = self.installed_ids();
        let picks = self.featured_cards();
        let (count, centred) = featured_rows(picks.len(), card_w, width - 1.);
        let row = |first: usize, cx: &mut Context<Self>| {
            h_flex().items_stretch().gap(px(GAP)).children(
                picks.iter().skip(first).step_by(count).filter_map(|card| {
                    let card = match *card {
                        Card::Pack(id) => {
                            let m = self.modpacks.list.iter().find(|m| m.id == id)?;
                            self.pack_card(m, &installed, card_w, p, cx)
                        }
                        Card::Addon(id) => {
                            let a = self.browser.find(id)?;
                            self.browser_card(a, &query, card_w, p, cx)
                        }
                    };
                    Some(div().flex_shrink_0().w(px(card_w)).flex().child(card))
                }),
            )
        };
        let rows = v_flex()
            .gap(px(GAP))
            .children((0..count).map(|first| row(first, cx)));
        let rows = h_flex()
            .when(centred, |d| d.w(px(width - 1.)).justify_center())
            .child(rows);
        let lines = (width >= 1000.).then_some((width * 0.16).min(247.));
        let glow: Hsla = rgb(GOLD_GLOW).into();
        let head = v_flex()
            .relative()
            .w_full()
            .items_center()
            .pt(px(22.))
            .pb(px(22.))
            .child(
                h_flex()
                    .absolute()
                    .top(px(50.))
                    .left_0()
                    .right_0()
                    .justify_center()
                    .child(
                        div()
                            .w(px(280.))
                            .h(px(20.))
                            .rounded_full()
                            .shadow(vec![BoxShadow {
                                color: glow.opacity(0.16),
                                offset: point(px(0.), px(0.)),
                                blur_radius: px(90.),
                                spread_radius: px(36.),
                                inset: false,
                            }]),
                    ),
            )
            .child(
                h_flex()
                    .gap(px(19.))
                    .items_center()
                    .children(lines.map(|w| gold_line(w, true)))
                    .child(crown())
                    .child(gold_text(tr("Featured"), 72.))
                    .child(crown())
                    .children(lines.map(|w| gold_line(w, false))),
            )
            .child(div().mt(px(9.)).child(self.browser.showcase.clock.clone()))
            .child(div().absolute().right_0().bottom(px(18.)).child(arrows(
                "browser-featured",
                &rail,
                p,
                cx,
            )));
        v_flex()
            .w(px(width - 1.))
            .flex_shrink_0()
            .pb(px(GAP))
            .child(head)
            .child(rail.row("browser-featured", rows, f32::from(px(card_w + GAP)), cx))
            .into_any_element()
    }

    /// A featured mod pack as a card of the row, which opens the Mod Packs page.
    fn pack_card(
        &self,
        m: &Modpack,
        installed: &BTreeSet<String>,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let figures = self.pack_figures(m, installed);
        let art = match self.pack_icon(m.icon.as_deref()) {
            Some(image) => div()
                .size(px(48.))
                .flex_shrink_0()
                .rounded(px(48. * 0.22))
                .overflow_hidden()
                .child(img(crate::ui::icon_image::icon(image, 48.)).size_full()),
            None => badge(IconName::Layers, 48., p),
        };
        let mut notes: Vec<String> = Vec::new();
        if figures.download > 0 {
            notes.push(trf!("{size} to download", size = format::size(figures.download)));
        }
        if let Some(when) = since(&m.updated_at) {
            notes.push(trf!("Updated {when}", when = when));
        }
        let standing = m.standing(&self.library.folders, installed);
        let button = self
            .modpack_button(m, &standing, figures.pending, p, cx)
            .height(38.);
        let total = m.addons.len();
        let progress = (figures.pending > 0).then(|| {
            ProgressBar::new(figures.have as f32 / total.max(1) as f32)
                .height(3.)
                .animated(SharedString::from(format!("browser-pack-progress-{}", m.id)))
        });
        v_flex()
            .id(SharedString::from(format!("browser-pack-{}", m.id)))
            .w(px(width))
            .flex_none()
            .p(px(16.))
            .gap(px(10.))
            .rounded(px(12.))
            .bg(p.surface)
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .on_click(cx.listener({
                let id = m.id.clone();
                move |this, _, _, cx| {
                    this.modpacks.reveal = Some(id.clone());
                    this.open_page(Page::Modpacks, cx);
                }
            }))
            .child(
                h_flex().gap(px(11.)).items_start().child(art).child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_size(font_px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_height(line_px(21.))
                                .line_clamp(2)
                                .text_ellipsis()
                                .child(m.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(font_px(13.5))
                                .text_color(p.text_placeholder)
                                .truncate()
                                .child(trf!("Mod pack by {name}", name = "Swofty")),
                        ),
                ),
            )
            .child(
                div()
                    .min_h(line_px(21.) * 3.)
                    .flex_shrink_0()
                    .text_size(font_px(14.))
                    .line_height(line_px(21.))
                    .text_color(p.text_muted)
                    .line_clamp(3)
                    .text_ellipsis()
                    .child(m.summary.clone()),
            )
            .child(div().flex_1().min_h(px(4.)))
            .child(
                h_flex()
                    .gap(px(5.))
                    .items_center()
                    .child(
                        Icon::new(IconName::Package)
                            .size(px(14.))
                            .text_color(p.text_placeholder),
                    )
                    .child(
                        div()
                            .display_bold(22.)
                            .child(trn(total, "{count} addon", "{count} addons")),
                    ),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(10.))
                    .items_end()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(140.))
                            .gap(px(2.))
                            .children(notes.into_iter().map(|n| {
                                div()
                                    .text_size(font_px(13.))
                                    .text_color(p.text_placeholder)
                                    .truncate()
                                    .child(n)
                            })),
                    )
                    .child(div().flex_shrink_0().ml_auto().child(button)),
            )
            .when_some(progress, |d, bar| d.child(bar))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Card, Duration, Featured, REFRESH, RETRY, cards, countdown, due, featured_rows, settle, showable,
    };

    #[test]
    fn the_countdown_reads_days_then_two_digit_hours_minutes_and_seconds() {
        let figures = |left| countdown(left).map(|(n, _)| n);
        assert_eq!(
            figures(4 * 86_400 + 14 * 3600 + 43 * 60 + 33),
            ["4", "14", "43", "33"]
        );
        assert_eq!(figures(65), ["0", "00", "01", "05"]);
        assert_eq!(figures(-5), ["0", "00", "00", "00"]);
    }

    #[test]
    fn a_week_that_ends_is_asked_for_again_once_and_then_after_a_pause() {
        let soon = Some(Duration::from_secs(1));
        assert!(due(None, None, 0, None));
        assert!(!due(Some(100), None, 50, soon));
        assert!(due(Some(100), None, 50, Some(REFRESH)));
        assert!(due(Some(100), None, 100, soon));
        assert!(!due(Some(100), Some(100), 101, soon));
        assert!(due(Some(100), Some(100), 101, Some(RETRY)));
        assert!(!due(None, None, 0, soon));
    }

    #[test]
    fn mod_packs_come_before_addons_and_unknown_ids_are_left_out() {
        let week = Featured {
            end: 1,
            modpacks: vec!["seasons".into(), "gone".into(), "career".into()],
            addons: vec!["a.two".into(), "a.gone".into(), "a.one".into()],
        };
        assert_eq!(
            cards(&week, |id| id != "gone", |id| id != "a.gone"),
            [
                Card::Pack("seasons"),
                Card::Pack("career"),
                Card::Addon("a.two"),
                Card::Addon("a.one"),
            ]
        );
    }

    #[test]
    fn featured_cards_take_a_second_row_only_when_it_fills_the_width() {
        // Three cards fit across, then five.
        assert_eq!(featured_rows(4, 300., 1000.), (1, false));
        assert_eq!(featured_rows(5, 300., 1000.), (2, true));
        assert_eq!(featured_rows(6, 300., 1000.), (2, true));
        assert_eq!(featured_rows(4, 300., 1600.), (1, true));
        assert_eq!(featured_rows(8, 300., 1600.), (1, false));
        assert_eq!(featured_rows(9, 300., 1600.), (2, true));
        assert_eq!(featured_rows(12, 300., 1600.), (2, false));
        assert_eq!(featured_rows(1, 300., 300.), (1, false));
    }

    #[test]
    fn an_ended_week_hides_unless_the_next_is_on_its_way() {
        let week = Featured {
            end: 100,
            modpacks: vec!["seasons".into()],
            addons: Vec::new(),
        };
        assert!(showable(Some(&week), false, 99).is_some());
        assert!(showable(Some(&week), false, 100).is_none());
        assert!(showable(Some(&week), true, 100).is_some());
        let empty = Featured {
            modpacks: Vec::new(),
            ..week
        };
        assert!(showable(Some(&empty), false, 99).is_none());
    }

    #[test]
    fn a_failed_fetch_keeps_the_week_and_waits_before_the_next() {
        let mut week = Some(Featured {
            end: 100,
            modpacks: vec!["seasons".into()],
            addons: Vec::new(),
        });
        let mut fetching = true;
        settle(&mut week, &mut fetching, None);
        assert!(!fetching);
        assert!(showable(week.as_ref(), fetching, 99).is_some());
        assert!(showable(week.as_ref(), fetching, 101).is_none());
        assert!(!due(Some(100), Some(100), 101, Some(Duration::from_secs(1))));
    }
}
