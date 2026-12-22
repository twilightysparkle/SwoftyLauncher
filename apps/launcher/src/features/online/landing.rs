//! The Time Trial page's root, as in 1.10: every season, each opening its own page, beside the global ranking.

use super::look::{SeasonSort, head_row};
use super::model::*;
use super::ranking::RIGHT_W;
use super::{Load, Online, Target};
use crate::shell::Shell;
use crate::ui::Segmented;
use crate::ui::kit::{Btn, find};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::{Palette, ScrollArea};
use gpui_kit::SharedString;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

impl Shell {
    pub(crate) fn online_landing(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        match &self.online.overview {
            Load::Idle | Load::Loading => {
                self.online.items.clear();
                return crate::ui::EmptyState::new(IconName::LoaderCircle, tr("Loading Time Trial…"))
                    .into_any_element();
            }
            Load::Failed(e) => {
                self.online.items.clear();
                let e = e.clone();
                return self.failed_view(&e, cx);
            }
            Load::Ready(o) => match landing_empty(o, &self.online.overview_category) {
                Some(LandingEmpty::NothingYet) => {
                    self.online.items = Vec::new();
                    return self.nothing_yet();
                }
                Some(LandingEmpty::Filtered) => {
                    self.online.items = Vec::new();
                    return self.no_laps_filtered(cx);
                }
                None => {}
            },
        }
        let Load::Ready(o) = &self.online.overview else {
            return div().into_any_element();
        };
        let o = o.clone();
        let mut items: Vec<Target> = Vec::new();
        let wide = self.layout.content_width >= 1000.;
        let query = self
            .online
            .search
            .as_ref()
            .map(|s| s.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let mut shown: Vec<&SeasonCard> = o
            .seasons
            .iter()
            .filter(|s| query.is_empty() || s.name.to_lowercase().contains(&query))
            .collect();
        match self.online.season_sort {
            SeasonSort::Newest => {}
            SeasonSort::Popular => shown.sort_by_key(|s| std::cmp::Reverse(s.drivers)),
            SeasonSort::MostTracks => shown.sort_by_key(|s| std::cmp::Reverse(s.tracks)),
        }
        let seasons: Vec<AnyElement> = shown
            .into_iter()
            .map(|s| {
                let idx = self.target_item(&mut items, Target::Season(s.id.clone(), s.name.clone()));
                self.season_row(s, idx, p, cx)
            })
            .collect();
        let ranking = (self.online.overview_category == self.online.category).then(|| {
            Online::rank_ensure(self, "all", cx);
            self.rank_column("all", tr("Global ranking"), &mut items, p, cx)
        });
        self.online.items = items;
        let left_width = self.layout.content_width - 56. - if wide { 20. + RIGHT_W } else { 0. };
        let ad = self.ad_banner(crate::features::ads::Unit::Online, left_width, p);
        let cols = if left_width >= 760. { 2 } else { 1 };
        let sort = {
            let pick = |s: SeasonSort| {
                let shell = cx.entity().downgrade();
                move |_: &mut Window, cx: &mut App| {
                    shell
                        .update(cx, |this, cx| {
                            this.online.season_sort = s;
                            cx.notify();
                        })
                        .ok();
                }
            };
            let cur = self.online.season_sort;
            Segmented::new("tt-sort", p)
                .item(tr("Newest"), cur == SeasonSort::Newest, pick(SeasonSort::Newest))
                .item(
                    tr("Popular"),
                    cur == SeasonSort::Popular,
                    pick(SeasonSort::Popular),
                )
                .item(
                    tr("Most tracks"),
                    cur == SeasonSort::MostTracks,
                    pick(SeasonSort::MostTracks),
                )
        };
        let head = head_row(tr("Pick a season"))
            .child(div().flex_1())
            .child(
                div().w(px(260.)).child(find(
                    div().children(
                        self.online
                            .search
                            .as_ref()
                            .map(|s| Input::new(s).appearance(false)),
                    ),
                    false,
                    p,
                )),
            )
            .child(sort)
            .child(
                Btn::icon_only("online-refresh", IconName::RefreshCw, p)
                    .tooltip(if self.online.overview_pending {
                        tr("Refreshing\u{2026}")
                    } else {
                        tr("Refresh")
                    })
                    .disabled(self.online.overview_pending)
                    .on_click(cx.listener(|this, _, _, cx| Online::reload(this, cx))),
            );
        let grid = div()
            .w_full()
            .grid()
            .grid_cols(cols)
            .gap(px(14.))
            .children(seasons);
        let filters = self.tt_filters(p, cx);
        let left = v_flex().gap(px(14.)).child(filters).children(ad).child(grid);
        if wide {
            h_flex()
                .flex_1()
                .min_h_0()
                .px(px(28.))
                .gap(px(20.))
                .items_start()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(div().pt(px(18.)).child(head))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_h_0()
                                .scroll_y("online-seasons")
                                .pb(px(28.))
                                .child(left),
                        ),
                )
                .child(
                    v_flex()
                        .w(px(RIGHT_W))
                        .flex_shrink_0()
                        .h_full()
                        .pt(px(18.))
                        .pb(px(20.))
                        .children(ranking),
                )
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .scroll_y("online-landing")
                .px(px(28.))
                .pt(px(18.))
                .pb(px(28.))
                .gap(px(20.))
                .child(head)
                .child(left)
                .children(ranking.map(|ranking| div().h(px(520.)).flex().flex_col().child(ranking)))
                .into_any_element()
        }
    }

    fn tt_filters(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let updating = self.online.overview_pending && matches!(self.online.overview, Load::Ready(_));
        v_flex()
            .gap(px(6.))
            .child(self.tt_category_bar(self.online.category, false, p, cx))
            .children(updating.then(|| {
                div()
                    .text_size(font_px(12.))
                    .text_color(p.text_muted)
                    .child(tr("Showing previous results while Time Trial refreshes."))
            }))
            .children(self.online.overview_error.as_ref().map(|error| {
                div()
                    .text_size(font_px(12.))
                    .text_color(p.warning)
                    .child(swofty_i18n::trf!(
                        "Showing previous results. Refresh failed: {error}",
                        error = error.message
                    ))
            }))
            .into_any_element()
    }

    fn season_row(&self, s: &SeasonCard, idx: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let (id, name) = (s.id.clone(), s.name.clone());
        let cover = self.season_icon(&s.id, &s.name, s.cover.as_ref(), 66., p);
        let figure = |n: u32, one: &'static str, many: &'static str| {
            h_flex()
                .flex_shrink_0()
                .gap(px(5.))
                .items_baseline()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(n.to_string()),
                )
                .child(if n == 1 { one } else { many })
        };
        h_flex()
            .id(SharedString::from(format!("season-{}", s.id)))
            .h(px(82.))
            .pl(px(8.))
            .pr(px(16.))
            .gap(px(14.))
            .items_center()
            .rounded(px(12.))
            .bg(p.surface)
            .cursor_pointer()
            .when(self.online.ringed(idx), |d| d.bg(p.selected))
            .hover(move |st| st.bg(p.hover))
            .child(cover)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .text_size(font_px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(s.name.clone()),
                    )
                    .child(
                        h_flex()
                            .gap(px(14.))
                            .overflow_hidden()
                            .child(figure(s.tracks, tr("track"), tr("tracks")))
                            .child(figure(s.drivers, tr("driver"), tr("drivers"))),
                    ),
            )
            .child(self.tt_faces(&s.top, 28., p))
            .on_click(cx.listener(move |this, _, _, cx| {
                Online::go(this, Target::Season(id.clone(), name.clone()), cx)
            }))
            .into_any_element()
    }
}
