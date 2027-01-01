//! Discover's landing rows: Trending this month, New, Recently updated and one for each of the main categories.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::catalog::search::Query;
use swofty_core::manifest::Category;
use swofty_i18n::{tr, trc};

use super::authors::text_link;
use super::beta::{Fresh, of_game, with_betas};
use super::offer::got;
use super::sidebar::shelf_tint;
use super::tiles::section_head;
use super::*;
use crate::shell::Shell;
use crate::ui::carousel::Carousel;
use crate::ui::format;
use crate::ui::icon_image::{backdrop, icon};
use crate::ui::kit::{Btn, DisplayText, Look};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

pub(super) const ROW_LEN: usize = 20;
/// How many of one publisher's addons the New row shows.
const NEW_EACH: usize = 2;
/// The categories with a row of their own, in the order they show.
const ROWS: [Category; 5] = [
    Category::Tracks,
    Category::Cars,
    Category::Seasons,
    Category::Career,
    Category::Utility,
];

/// A sideways row of addons on Discover's landing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Strip {
    Trending,
    New,
    Updated,
    Category(Tab),
}

impl Strip {
    pub(super) const ALL: [Strip; 3] = [Self::Trending, Self::New, Self::Updated];

    /// The rows under Recently updated, of the categories among `shelves`.
    pub(super) fn categories(shelves: &[Tab]) -> impl Iterator<Item = Strip> + '_ {
        ROWS.into_iter()
            .map(|c| Some(Some(c)))
            .filter(|tab| shelves.contains(tab))
            .map(Self::Category)
    }

    pub(super) fn sort(self) -> Sort {
        match self {
            Self::Trending | Self::Category(_) => Sort::Trending,
            Self::Updated => Sort::Updated,
            Self::New => Sort::Newest,
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Trending => tr("Trending this month"),
            Self::Updated => tr("Recently updated"),
            Self::New => trc("row", "New"),
            Self::Category(tab) => tab_label(tab),
        }
    }

    fn id(self) -> String {
        match self {
            Self::Trending => "browser-row-trending".to_owned(),
            Self::Updated => "browser-row-updated".to_owned(),
            Self::New => "browser-row-new".to_owned(),
            Self::Category(tab) => format!("browser-row-category-{}", tab_label(tab)),
        }
    }
}

/// How wide the cards of a row `width` wide are: the next one always peeks in from the side.
pub(super) fn rail_card(width: f32) -> f32 {
    ((width - 33.) / 5.18).clamp(310., 353.).min(width).floor()
}

/// The arrows that page `rail`, the one of an end it is at greyed out.
pub(super) fn arrows(id: &str, rail: &Carousel, p: Palette, cx: &mut Context<Shell>) -> Div {
    let (back, on) = rail.ends();
    if !back && !on {
        return h_flex().h(px(34.));
    }
    let view = cx.entity_id();
    let arrow = |forward: bool, icon: IconName, live: bool| {
        let rail = rail.clone();
        Btn::icon_only(SharedString::from(format!("{id}-{forward}")), icon, p)
            .height(34.)
            .look(Look::Plain)
            .disabled(!live)
            .on_click(move |_, window, cx| rail.page(forward, view, window, cx))
    };
    h_flex()
        .flex_shrink_0()
        .gap(px(8.))
        .child(arrow(false, IconName::ChevronLeft, back))
        .child(arrow(true, IconName::ChevronRight, on))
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

/// The words of `text` before and after its `{count}`, for a number set apart in its own style.
fn around_count(text: &str) -> (&str, &str) {
    let (before, after) = text.split_once("{count}").unwrap_or(("", text));
    (before.trim(), after.trim())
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
        Strip::New => {
            let mut each: HashMap<&str, usize> = HashMap::new();
            let mut picked = top_by(addons, shown, shown.len(), |a| a.created_at.clone());
            picked.retain(|&i| {
                addons[i].owner().is_none_or(|o| {
                    let n = each.entry(o.id.as_str()).or_default();
                    *n += 1;
                    *n <= NEW_EACH
                })
            });
            picked.truncate(ROW_LEN);
            picked
        }
        Strip::Category(tab) => {
            let of_tab: Vec<usize> = shown
                .iter()
                .copied()
                .filter(|&i| {
                    addons
                        .get(i)
                        .is_some_and(|a| tab.is_none_or(|t| a.category() == t))
                })
                .collect();
            top_by(addons, &of_tab, ROW_LEN, |a| a.downloads_30d)
        }
    }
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
        &mut self,
        strip: Strip,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut shown = self.landing_shown().to_vec();
        if matches!(strip, Strip::Category(_)) {
            let featured = self.featured_addons();
            shown.retain(|&i| {
                self.browser
                    .addons
                    .get(i)
                    .is_some_and(|a| !featured.contains(&a.id))
            });
        }
        let picks = self::strip(&self.browser.addons, &shown, strip);
        let betas = strip == Strip::New && self.beta_here(false);
        let items: Vec<Fresh> = if betas {
            let previews = of_game(&self.store_page.previews, self.browser.game);
            with_betas(&self.browser.addons, &picks, previews)
        } else {
            picks.into_iter().map(Fresh::Addon).collect()
        };
        if items.is_empty() {
            return div().into_any_element();
        }
        let plus = self.store_page.plus();
        let rail = self.browser.rails.entry(Some(strip)).or_default().clone();
        let id = strip.id();
        let query = Query::default();
        let card_w = rail_card(width);
        let cards = h_flex()
            .items_stretch()
            .gap(px(GAP))
            .children(items.iter().enumerate().filter_map(|(rank, item)| {
                let i = match *item {
                    Fresh::Addon(i) => i,
                    Fresh::Beta(x) => return Some(self.beta_card(x, true, plus, card_w, p, cx)),
                };
                let a = self.browser.addons.get(i)?;
                Some(if strip == Strip::Trending {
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
        let end = h_flex()
            .gap(px(14.))
            .items_center()
            .child(
                text_link(format!("{id}-all"), tr("See all"), p)
                    .on_click(cx.listener(move |this, _, _, cx| this.open_strip(strip, cx))),
            )
            .child(arrows(&id, &rail, p, cx));
        v_flex()
            .w(px(width - 1.))
            .flex_shrink_0()
            .pb(px(GAP))
            .child(section_head(strip.title(), None, Some(end.into_any_element())))
            .child(rail.row(SharedString::from(id), cards, f32::from(px(card_w + GAP)), cx))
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
        let (before, after) = around_count(tr("{count} this month"));
        let month_word = |word: &'static str| {
            (!word.is_empty()).then(|| {
                div()
                    .text_size(font_px(14.))
                    .text_color(p.text.opacity(0.82))
                    .child(word)
            })
        };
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
                    .top_0()
                    .left_0()
                    .w(px(width))
                    .h(px(236.))
                    .opacity(0.5)
                    .child(
                        img(backdrop(image))
                            .size_full()
                            .rounded(px(12.))
                            .object_fit(ObjectFit::Cover),
                    )
            }))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(12.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(soft.opacity(0.2), 0.),
                        linear_color_stop(soft.opacity(0.95), 0.8),
                    )),
            )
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
                    .children(month_word(before))
                    .child(
                        div()
                            .display(26.)
                            .text_color(p.tab_discover)
                            .child(format::compact(a.downloads_30d)),
                    )
                    .children(month_word(after))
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

#[cfg(test)]
mod tests {
    use super::around_count;

    #[test]
    fn the_words_around_a_count_keep_their_side() {
        assert_eq!(around_count("{count} this month"), ("", "this month"));
        assert_eq!(around_count("本月 {count}"), ("本月", ""));
        assert_eq!(around_count("{count} за этот месяц"), ("", "за этот месяц"));
    }
}
