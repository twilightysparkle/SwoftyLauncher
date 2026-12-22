use super::model::*;
use super::widgets::*;
use super::{Load, Online, Target};
use crate::shell::Shell;
use crate::ui::Segmented;
use crate::ui::kit::{DisplayText, find};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::{Palette, ScrollArea};
use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

impl Shell {
    pub(crate) fn online_season(&mut self, id: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let page = match self.online.seasons.get(id) {
            None | Some(Load::Idle | Load::Loading) => return self.skeleton(p, 6, 42.),
            Some(Load::Failed(e)) => {
                let e = e.clone();
                return self.failed_view(&e, cx);
            }
            Some(Load::Ready(page)) => page.clone(),
        };
        let mut items: Vec<Target> = Vec::new();
        let me = self.account.display_name();
        let wide = self.layout.content_width >= 1000.;
        let mine_keys: std::collections::HashSet<BoardKey> = self.online.my_times.keys().cloned().collect();
        let mut filter = self.online.filter_tracks.clone();
        if let Some(search) = &self.online.search {
            filter.query = search.read(cx).value().to_string();
        }
        let shown = filter.apply(&page.tracks, &mine_keys);
        let overview = match &self.online.overview {
            Load::Ready(overview) if self.online.overview_category == self.online.category => {
                Some(overview.clone())
            }
            _ => None,
        };
        let custom_shown = filter.apply_to(
            overview
                .iter()
                .flat_map(|o| &o.custom)
                .filter(|t| t.key.content == id),
            &mine_keys,
        );
        let tracks: Vec<_> = shown.iter().chain(&custom_shown).copied().collect();
        let mut bylines = self.online_bylines(&tracks).into_iter();
        let main_width =
            self.layout.content_width - 56. - if wide { 20. + super::ranking::RIGHT_W } else { 0. };
        let rows = self.track_rows(&shown, &mut bylines, &mut items, p, cx);
        let custom_rows = self.track_rows(&custom_shown, &mut bylines, &mut items, p, cx);
        let ranking = self.rank_column(id, tr("Season ranking"), &mut items, p, cx);
        self.online.items = items;
        let header = self.season_header(&page.season, id, p, cx);
        let bar = self.track_filter_bar(&page.tracks, &filter, me.is_some(), p, cx);
        let ad = self.ad_banner(crate::features::ads::Unit::Online, main_width, p);
        let empty = rows.is_empty() && custom_rows.is_empty();
        let (narrow_ranking, side_ranking) = if wide {
            (None, Some(ranking))
        } else {
            (
                Some(
                    div()
                        .h(px(520.))
                        .flex()
                        .flex_col()
                        .child(ranking)
                        .into_any_element(),
                ),
                None,
            )
        };
        let nothing = empty.then(|| {
            div()
                .py(px(30.))
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(if filter.active() {
                    tr("No track matches these filters.")
                } else if !self.online.category.is_default() {
                    tr("No laps with these filters. Change the assists or input on the Time Trial page.")
                } else {
                    tr("No tracks have laps yet.")
                })
        });
        let main = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .scroll_y("online-season")
            .pb(px(28.))
            .gap(px(14.))
            .child(header)
            .child(bar)
            .children(ad)
            .children(nothing)
            .when(!rows.is_empty(), |d| d.child(panel(p).children(rows)))
            .when(!custom_rows.is_empty(), |d| {
                d.child(section_title(tr("CUSTOM TRACKS"), p))
                    .child(panel(p).children(custom_rows))
            })
            .children(narrow_ranking);
        h_flex()
            .flex_1()
            .min_h_0()
            .px(px(28.))
            .gap(px(20.))
            .items_start()
            .child(main)
            .when(wide, |d| {
                d.child(
                    v_flex()
                        .w(px(super::ranking::RIGHT_W))
                        .flex_shrink_0()
                        .h_full()
                        .pb(px(20.))
                        .children(side_ranking),
                )
            })
            .into_any_element()
    }

    fn season_header(&self, s: &SeasonCard, current: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let cover = self.season_icon(&s.id, &s.name, s.cover.as_ref(), 72., p);
        let figure = |n: u32, label: &'static str| {
            v_flex().child(div().display(34.).child(n.to_string())).child(
                div()
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(label),
            )
        };
        let recents: Vec<RecentSeason> = self
            .online
            .recents
            .list()
            .iter()
            .filter(|r| r.id != current)
            .take(8)
            .cloned()
            .collect();
        let covers: Vec<Option<String>> = match &self.online.overview {
            Load::Ready(o) => recents
                .iter()
                .map(|r| {
                    o.seasons
                        .iter()
                        .find(|x| x.id == r.id)
                        .and_then(|x| x.cover.clone())
                })
                .collect(),
            _ => vec![None; recents.len()],
        };
        h_flex()
            .gap(px(20.))
            .items_center()
            .p(px(8.))
            .pr(px(20.))
            .rounded(px(12.))
            .bg(p.surface)
            .child(cover)
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(div().display(30.).child(s.name.clone()))
                    .child(self.tt_faces(&s.top, 22., p)),
            )
            .child(figure(s.tracks, tr("tracks")))
            .child(figure(s.drivers, tr("drivers")))
            .child(div().flex_1())
            .when(!recents.is_empty(), |d| {
                d.child(
                    v_flex()
                        .gap(px(6.))
                        .items_end()
                        .child(
                            div()
                                .text_size(font_px(12.))
                                .text_color(p.text_placeholder)
                                .child(tr("Recently viewed")),
                        )
                        .child(h_flex().gap(px(6.)).children(recents.into_iter().zip(covers).map(
                            |(r, cover)| {
                                let (id, name) = (r.id.clone(), r.name.clone());
                                let face = self.season_icon(&r.id, &r.name, cover.as_ref(), 40., p);
                                div()
                                    .id(SharedString::from(format!("rail-{}", r.id)))
                                    .cursor_pointer()
                                    .tooltip(move |window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(name.clone())
                                            .build(window, cx)
                                    })
                                    .child(face)
                                    .on_click({
                                        let name = r.name.clone();
                                        cx.listener(move |this, _, _, cx| {
                                            Online::open_recent(this, id.clone(), name.clone(), cx)
                                        })
                                    })
                            },
                        ))),
                )
            })
            .into_any_element()
    }

    fn track_filter_bar(
        &self,
        tracks: &[TrackCard],
        f: &TrackFilter,
        signed_in: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let weathers = weathers(tracks);
        let pick = |which: Sort| {
            let shell = cx.entity().downgrade();
            move |_: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |this, cx| {
                        if this.online.filter_tracks.sort != which {
                            this.online.filter_tracks.sort = which;
                            this.online.cursor = None;
                            cx.notify();
                        }
                    })
                    .ok();
            }
        };
        let sorts = Segmented::new("track-sort", p)
            .item(tr("Name"), f.sort == Sort::Name, pick(Sort::Name))
            .item(tr("Record"), f.sort == Sort::Record, pick(Sort::Record))
            .item(tr("Most drivers"), f.sort == Sort::Drivers, pick(Sort::Drivers))
            .item(tr("Most laps"), f.sort == Sort::Laps, pick(Sort::Laps));
        v_flex()
            .gap(px(10.))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(10.))
                    .items_center()
                    .child(
                        div().w(px(280.)).max_w_full().child(find(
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
                    .child(sorts),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(self.filter_chip(
                        "laps-has",
                        tr("Has laps"),
                        f.laps == LapsFilter::Has,
                        p,
                        cx,
                        |t| {
                            t.laps = if t.laps == LapsFilter::Has {
                                LapsFilter::All
                            } else {
                                LapsFilter::Has
                            }
                        },
                    ))
                    .child(self.filter_chip(
                        "laps-none",
                        tr("No laps"),
                        f.laps == LapsFilter::None,
                        p,
                        cx,
                        |t| {
                            t.laps = if t.laps == LapsFilter::None {
                                LapsFilter::All
                            } else {
                                LapsFilter::None
                            }
                        },
                    ))
                    .children(weathers.into_iter().map(|w| {
                        let on = f.weather.as_deref() == Some(w.as_str());
                        let label = crate::ui::format::title_case(&w);
                        self.filter_chip(format!("weather-{w}"), label, on, p, cx, move |t| {
                            t.weather = if on { None } else { Some(w.clone()) }
                        })
                    }))
                    .when(signed_in, |d| {
                        d.child(self.filter_chip("mine", tr("My times"), f.mine, p, cx, |t| t.mine = !t.mine))
                    }),
            )
            .into_any_element()
    }
}
