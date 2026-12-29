//! Discover's landing rows: Trending this month, Recently updated and New.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::catalog::search::Query;
use swofty_i18n::tr;

use super::authors::text_link;
use super::offer::got;
use super::sidebar::shelf_tint;
use super::tiles::section_head;
use super::*;
use crate::shell::Shell;
use crate::ui::format;
use crate::ui::icon_image::{backdrop, icon};
use crate::ui::kit::{Btn, DisplayText, Look};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

const ROW_LEN: usize = 12;

/// A sideways row of addons on Discover's landing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Strip {
    Trending,
    Updated,
    New,
}

impl Strip {
    pub(super) const ALL: [Strip; 3] = [Self::Trending, Self::Updated, Self::New];

    pub(super) fn sort(self) -> Sort {
        match self {
            Self::Trending => Sort::Trending,
            Self::Updated => Sort::Updated,
            Self::New => Sort::Newest,
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Trending => tr("Trending this month"),
            Self::Updated => tr("Recently updated"),
            Self::New => tr("New"),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Trending => "browser-row-trending",
            Self::Updated => "browser-row-updated",
            Self::New => "browser-row-new",
        }
    }

    fn slot(self) -> usize {
        self as usize
    }
}

/// Up to `n` of `shown`, the indices into `addons` Discover lists, highest `key` first and then by name.
fn top_by<K: Ord>(addons: &[Addon], shown: &[usize], n: usize, key: impl Fn(&Addon) -> K) -> Vec<usize> {
    let mut picked: Vec<usize> = shown.iter().copied().filter(|&i| i < addons.len()).collect();
    picked.sort_by(|&a, &b| {
        key(&addons[b])
            .cmp(&key(&addons[a]))
            .then_with(|| addons[a].name.to_lowercase().cmp(&addons[b].name.to_lowercase()))
    });
    picked.truncate(n);
    picked
}

/// The addons of the row `strip`.
pub(super) fn strip(addons: &[Addon], shown: &[usize], strip: Strip) -> Vec<usize> {
    match strip {
        Strip::Trending => {
            let mut picked = top_by(addons, shown, ROW_LEN, |a| a.downloads_30d);
            picked.retain(|&i| addons[i].downloads_30d > 0);
            picked
        }
        Strip::Updated => top_by(addons, shown, ROW_LEN, |a| a.updated_at.clone()),
        Strip::New => top_by(addons, shown, ROW_LEN, |a| a.created_at.clone()),
    }
}

/// Scrolls a sideways row by most of its width, within its ends.
fn page(handle: &ScrollHandle, forward: bool) {
    let step = handle.bounds().size.width.as_f32() * 0.75;
    let max = handle.max_offset().x.as_f32().max(0.);
    let now = handle.offset().x.as_f32();
    let to = if forward { now - step } else { now + step };
    handle.set_offset(point(Pixels::from(to.clamp(-max, 0.)), handle.offset().y));
}

impl Shell {
    fn landing_shown(&self) -> Arc<[usize]> {
        self.browser
            .grid_cache
            .as_ref()
            .map_or_else(|| Arc::from(Vec::new()), |c| c.shown.clone())
    }

    /// The row `strip` on Discover's landing: its title, See all and paging arrows, then its addons scrolling sideways.
    pub(super) fn landing_strip(
        &self,
        strip: Strip,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = self.landing_shown();
        let picks = self::strip(&self.browser.addons, &shown, strip);
        if picks.is_empty() {
            return div().into_any_element();
        }
        let handle = self.browser.strips[strip.slot()].clone();
        let query = Query::default();
        let wide = strip == Strip::Trending;
        let per = if width >= 1300. {
            4.
        } else if width >= 960. {
            3.
        } else {
            2.
        };
        let card_w = if wide {
            ((width - 1. - GAP * (per - 1.)) / per).floor()
        } else {
            CARD_W
        };
        let row = h_flex()
            .id(strip.id())
            .w_full()
            .items_stretch()
            .gap(px(GAP))
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&handle)
            .children(picks.iter().enumerate().filter_map(|(rank, &i)| {
                let a = self.browser.addons.get(i)?;
                Some(if wide {
                    self.trending_card(rank + 1, a, card_w, p, cx)
                } else {
                    div()
                        .flex_shrink_0()
                        .w(px(card_w))
                        .flex()
                        .child(self.browser_card(a, &query, card_w, p, cx))
                        .into_any_element()
                })
            }));
        let arrow = |forward: bool| {
            let handle = handle.clone();
            Btn::icon_only(
                (strip.id(), usize::from(forward)),
                if forward {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronLeft
                },
                p,
            )
            .look(Look::Plain)
            .on_click(cx.listener(move |_, _, _, cx| {
                page(&handle, forward);
                cx.notify();
            }))
        };
        v_flex()
            .w(px(width - 1.))
            .flex_shrink_0()
            .pb(px(GAP))
            .child(
                section_head(strip.title(), None, p)
                    .child(div().flex_1())
                    .child(
                        text_link(format!("{}-all", strip.id()), tr("See all"), p)
                            .on_click(cx.listener(move |this, _, _, cx| this.open_strip(strip, cx))),
                    )
                    .child(h_flex().gap(px(8.)).child(arrow(false)).child(arrow(true))),
            )
            .child(row)
            .into_any_element()
    }

    fn trending_card(
        &self,
        rank: usize,
        a: &Addon,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = a.id.clone();
        let tint = shelf_tint(Some(a.category()), p);
        let image = a.icon.as_ref().and_then(|u| self.browser.icons.get(u)).cloned();
        let installed = matches!(self.offer(a), Offer::Installed(_));
        let soft = Hsla { a: 1., ..p.chrome };
        v_flex()
            .id(SharedString::from(format!("browser-trending-{}", a.id)))
            .relative()
            .w(px(width))
            .h(px(236.))
            .flex_none()
            .justify_end()
            .p(px(18.))
            .rounded(px(12.))
            .overflow_hidden()
            .bg(p.chrome.blend(tint.opacity(0.3)))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| this.open_details(&id, window, cx)))
            .children(image.clone().map(|image| {
                div()
                    .absolute()
                    .top(px(-30.))
                    .left(px(-30.))
                    .w(px(width + 60.))
                    .h(px(296.))
                    .opacity(0.5)
                    .child(img(backdrop(image)).size_full().object_fit(ObjectFit::Cover))
            }))
            .child(div().absolute().top_0().left_0().size_full().bg(linear_gradient(
                180.,
                linear_color_stop(soft.opacity(0.2), 0.),
                linear_color_stop(soft.opacity(0.95), 0.8),
            )))
            .child(
                div()
                    .absolute()
                    .left(px(18.))
                    .top(px(14.))
                    .display(46.)
                    .text_color(p.text)
                    .child(rank.to_string()),
            )
            .children(image.map(|image| {
                div()
                    .absolute()
                    .right(px(18.))
                    .top(px(18.))
                    .size(px(56.))
                    .rounded(px(12.))
                    .overflow_hidden()
                    .child(img(icon(image, 56.)).size_full())
            }))
            .child(
                div()
                    .display(34.)
                    .text_color(p.text)
                    .truncate()
                    .child(a.name.clone()),
            )
            .child(
                div()
                    .mt(px(4.))
                    .text_size(font_px(14.))
                    .text_color(p.text.opacity(0.82))
                    .truncate()
                    .child(a.summary.clone()),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .mt(px(10.))
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .display(26.)
                            .text_color(p.tab_discover)
                            .child(format::compact(a.downloads_30d)),
                    )
                    .child(
                        div()
                            .text_size(font_px(14.))
                            .text_color(p.text.opacity(0.82))
                            .child(tr("this month")),
                    )
                    .child(div().flex_1())
                    .child(if installed {
                        got(p).h(px(32.)).into_any_element()
                    } else {
                        div()
                            .flex_shrink_0()
                            .max_w_full()
                            .ml_auto()
                            .child(self.offer_btn(
                                a,
                                format!("browser-trending-offer-{}", a.id),
                                tr("Install"),
                                34.,
                                p,
                                cx,
                            ))
                            .into_any_element()
                    }),
            )
            .into_any_element()
    }
}
