//! Discover's Setups: the car setups drivers share from Time Trial. One is on the car at the top; below it they are
//! picked by season, then track, then driver.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::{tr, trn};

use super::look::top_line;
use super::model::*;
use super::stage::{Heading, LOWEST, Shown};
use super::widgets::section_title;
use super::{Load, Online, art_urls};
use crate::shell::Shell;
use crate::shell::host::Host;
use crate::ui::EmptyState;
use crate::ui::format::lap_time;
use crate::ui::kit::{Btn, DisplayText, find, muted};
use crate::ui::scale::{self, Hit, font_px, px};
use crate::ui::scroll::SmoothScroll;
use crate::ui::theme::{Palette, ScrollArea};

const TYPING: Duration = Duration::from_millis(300);
/// What the bars over the page take of the window's height, and how much of the seasons shows below the car.
const BARS: f32 = 190.;
const BELOW: f32 = 205.;
/// How many tracks a search lists before the setups it found: enough for one track in every season.
const TRACKS_FOUND: usize = 60;

/// The car gets the page's height without the first seasons below it, and never less than its boxes need.
fn stage_height(window: f32) -> f32 {
    (window - BARS - BELOW).clamp(LOWEST, 860.)
}

fn track_name(r: &SharedSetup) -> String {
    if r.wet {
        swofty_i18n::trf!("{track} (wet)", track = r.track)
    } else {
        r.track.clone()
    }
}

pub(super) struct Setups {
    list: Load<SetupList>,
    place: SetupPlace,
    /// The setup on the car, whatever the page lists below it.
    on_car: Option<SharedSetup>,
    scroll: ScrollHandle,
    smooth: SmoothScroll,
    /// How far down the page the boxes begin, as last drawn.
    browse_at: Rc<Cell<Pixels>>,
    search: Option<Entity<InputState>>,
    query: String,
    /// A request waits or is under way: Show more would replace it.
    busy: bool,
    asked: u64,
}

impl Default for Setups {
    fn default() -> Self {
        Self {
            list: Load::Idle,
            place: SetupPlace::default(),
            on_car: None,
            scroll: ScrollHandle::new(),
            smooth: SmoothScroll::default(),
            browse_at: Rc::default(),
            search: None,
            query: String::new(),
            busy: false,
            asked: 0,
        }
    }
}

impl Setups {
    /// Drops the listed setups, which are for another place or search, and keeps the seasons and their tracks.
    fn forget_rows(&mut self) {
        if let Load::Ready(list) = &mut self.list {
            list.rows.clear();
            (list.total, list.read) = (0, 0);
        }
    }
}

impl Online {
    pub(crate) fn enter_setups<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        Self::load_setups(host, 0, Duration::ZERO, cx);
    }

    /// Reads the setups from `offset` on after `wait`; a later call replaces one still waiting or under way.
    fn load_setups<H: Host<Self>>(host: &mut H, offset: u32, wait: Duration, cx: &mut Context<H>) {
        let (o, needs) = host.split();
        o.api.set_token(needs.token.map(str::to_owned));
        let s = &mut o.setups;
        s.asked += 1;
        s.busy = true;
        if offset == 0 && !matches!(s.list, Load::Ready(_)) {
            s.list = Load::Loading;
        }
        let (api, asked) = (o.api.clone(), s.asked);
        let (place, query) = (s.place.clone(), s.query.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let current = this.update(cx, |host, _| host.split().0.setups.asked == asked);
            if !current.unwrap_or(false) {
                return;
            }
            let page = cx
                .background_executor()
                .spawn(async move { api.setups(&place, &query, offset) })
                .await;
            this.update(cx, |host, cx| {
                if host.split().0.setups.asked != asked {
                    return;
                }
                if let Ok(p) = &page {
                    let urls = art_urls(p.rows.iter().map(|r| &r.driver));
                    Self::prefetch(host, urls, cx);
                }
                let s = &mut host.split().0.setups;
                s.busy = false;
                match (offset, page, &mut s.list) {
                    (0, page, list) => {
                        if let Ok(p) = &page
                            && s.on_car.is_none()
                        {
                            s.on_car = p.rows.first().cloned();
                        }
                        *list = Load::from(page);
                    }
                    (_, Ok(next), Load::Ready(list)) => list.add(next),
                    _ => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

impl Shell {
    fn setups_prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.online_prepare(window, cx);
        if self.online.setups.search.is_some() {
            return;
        }
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Find a track, driver or car")));
        cx.subscribe(&search, |shell, input, event, cx| {
            let typed = input.read(cx).value().trim().to_owned();
            if matches!(event, InputEvent::Change) && typed != shell.online.setups.query {
                shell.online.setups.query = typed;
                shell.online.setups.forget_rows();
                Online::load_setups(shell, 0, TYPING, cx);
            }
        })
        .detach();
        self.online.setups.search = Some(search);
    }

    pub(crate) fn setups_page(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.setups_prepare(window, cx);
        let head = top_line(tr("Setups")).child(div().flex_1()).child(
            Btn::icon_only("setups-refresh", IconName::RefreshCw, p)
                .tooltip(tr("Refresh"))
                .on_click(cx.listener(|this, _, _, cx| Online::enter_setups(this, cx))),
        );
        let body = match &self.online.setups.list {
            Load::Idle | Load::Loading => self.skeleton(p, 6, 40.),
            Load::Failed(e) => EmptyState::new(IconName::CloudOff, tr("Can't load the setups"))
                .body(e.message.clone())
                .action(
                    Button::new("setups-retry")
                        .outline()
                        .tap_sm()
                        .icon(IconName::RefreshCw)
                        .label(tr("Try again"))
                        .on_click(cx.listener(|this, _, _, cx| Online::enter_setups(this, cx))),
                )
                .into_any_element(),
            Load::Ready(list) => {
                let list = list.clone();
                let room = window.viewport_size().height.as_f32() / scale::current();
                if list.seasons.is_empty() {
                    self.setups_none(room, p, cx)
                } else {
                    self.setups_browse(&list, room, p, cx)
                }
            }
        };
        v_flex()
            .size_full()
            .child(head)
            .child(v_flex().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    /// The bare car, to look around on, and how setups get here.
    fn setups_none(&mut self, room: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let how = tr(
            "Set Share Car Setup to Yes when you pick your team in Time Trial, and the setups of your laps show up here.",
        );
        let shown = Shown {
            lap: "",
            setup: &Setup::default(),
            mine: None,
            car: "",
            heading: Some(Heading {
                title: tr("No setups yet").to_owned(),
                line: how.to_owned(),
            }),
        };
        match self.setup_stage(shown, stage_height(room + BELOW), p, cx) {
            Some(stage) => v_flex()
                .flex_1()
                .min_h_0()
                .scroll_y("setups-none")
                .child(stage)
                .into_any_element(),
            None => EmptyState::new(IconName::SlidersHorizontal, tr("No setups yet"))
                .body(how)
                .into_any_element(),
        }
    }

    fn setups_browse(
        &mut self,
        list: &SetupList,
        room: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on_car = self.online.setups.on_car.clone();
        let bare = Setup::default();
        let setup = on_car.as_ref().map_or(&bare, |r| &r.setup);
        let heading = on_car.as_ref().map(|r| Heading {
            title: track_name(r),
            line: format!(
                "{} \u{b7} {} \u{b7} {} \u{b7} {}",
                r.driver.name,
                r.car,
                r.season,
                lap_time(r.time_ms)
            ),
        });
        let shown = Shown {
            lap: on_car.as_ref().map_or("", |r| r.lap_id.as_str()),
            setup,
            mine: None,
            car: on_car.as_ref().map_or("", |r| r.car.as_str()),
            heading,
        };
        let stage = self.setup_stage(shown, stage_height(room), p, cx);
        let top = stage.or_else(|| {
            on_car.as_ref().map(|r| {
                v_flex()
                    .px(px(28.))
                    .gap(px(8.))
                    .child(section_title(
                        format!("{} \u{b7} {}", track_name(r), r.driver.name),
                        p,
                    ))
                    .child(self.setup_panel(&r.setup, None, p, cx))
                    .into_any_element()
            })
        });
        let searching = !self.online.setups.query.is_empty();
        let place = self.online.setups.place.clone();
        let season = place
            .season
            .as_ref()
            .and_then(|id| list.seasons.iter().find(|s| s.id == *id));
        let below = match season {
            _ if searching => self.setups_found(list, &place, p, cx),
            None => self.setups_seasons(list, p, cx),
            Some(s) if place.track.is_none() && !s.tracks.is_empty() => {
                let tracks: Vec<_> = s.tracks.iter().map(|t| (s, t)).collect();
                self.setups_tracks(&tracks, false, p, cx)
            }
            Some(_) => self.setups_rows(list, place.track.is_none(), p, cx),
        };
        let seen = self.online.setups.scroll.bounds().size.height;
        let page_high = if seen > px(0.) { seen } else { px(room - BARS) };
        let begins = {
            let (at, scroll) = (
                self.online.setups.browse_at.clone(),
                self.online.setups.scroll.clone(),
            );
            canvas(
                move |bounds, _, _| at.set(bounds.top() - scroll.bounds().top() - scroll.offset().y),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        let browse = v_flex()
            .relative()
            .child(begins)
            .px(px(28.))
            .pt(px(18.))
            .pb(px(28.))
            .gap(px(18.))
            // Always exactly a page high, so the search stays in view and in place however little it finds.
            .min_h(page_high)
            .child(self.setups_head(season, &place, p, cx))
            .child(below);
        let page = v_flex().id("setups-page").w_full().children(top).child(browse);
        let s = &self.online.setups;
        let (smooth, scroll) = (s.smooth.clone(), s.scroll.clone());
        smooth.area("setups-scroll", page, &scroll, cx).into_any_element()
    }

    /// Opens a season, a track or every season again, and brings the boxes into view.
    fn setups_go(&mut self, place: SetupPlace, window: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.online.setups;
        s.query.clear();
        s.place = place;
        s.forget_rows();
        s.smooth.cancel();
        s.scroll.set_offset(point(px(0.), -s.browse_at.get()));
        if let Some(search) = s.search.clone() {
            search.update(cx, |input, cx| input.set_value("", window, cx));
        }
        Online::load_setups(self, 0, Duration::ZERO, cx);
    }

    /// Where the page is, each step a way back, and the search.
    fn setups_head(
        &self,
        season: Option<&SetupSeason>,
        place: &SetupPlace,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let step = |id: &'static str, text: String, to: Option<SetupPlace>, cx: &mut Context<Self>| {
            let on = to.is_none();
            div()
                .id(id)
                .display(26.)
                .truncate()
                .text_color(if on { p.text } else { p.text_muted })
                .child(text)
                .when_some(to, |d, to| {
                    d.cursor_pointer().hover(move |s| s.text_color(p.text)).on_click(
                        cx.listener(move |this, _, window, cx| this.setups_go(to.clone(), window, cx)),
                    )
                })
        };
        let arrow = || {
            Icon::new(IconName::ChevronRight)
                .size(px(18.))
                .flex_shrink_0()
                .text_color(p.text_placeholder)
        };
        let mut trail = h_flex().flex_1().min_w_0().gap(px(8.)).items_center();
        match season {
            None => trail = trail.child(step("setups-seasons", tr("Pick a season").to_owned(), None, cx)),
            Some(s) => {
                let track = place.track.as_ref().map(|id| {
                    let name = s.tracks.iter().find(|t| t.id == *id).map(|t| t.name.clone());
                    name.unwrap_or_else(|| id.clone())
                });
                let back = track.as_ref().map(|_| SetupPlace {
                    season: Some(s.id.clone()),
                    track: None,
                });
                trail = trail
                    .child(step(
                        "setups-seasons",
                        tr("Seasons").to_owned(),
                        Some(SetupPlace::default()),
                        cx,
                    ))
                    .child(arrow())
                    .child(step("setups-season", s.name.clone(), back, cx));
                if let Some(name) = track {
                    trail = trail.child(arrow()).child(step("setups-track", name, None, cx));
                }
            }
        }
        h_flex()
            .w_full()
            .gap(px(20.))
            .items_center()
            .child(trail)
            .child(
                div().w(px(300.)).flex_shrink_0().child(find(
                    div().children(
                        self.online
                            .setups
                            .search
                            .as_ref()
                            .map(|s| Input::new(s).appearance(false)),
                    ),
                    false,
                    p,
                )),
            )
            .into_any_element()
    }

    /// As many columns of at least `least` as fit across the page.
    fn setups_grid(&self, least: f32) -> Div {
        let columns = ((self.layout.content_width - 56.) / least).floor().clamp(1., 6.);
        div().w_full().grid().grid_cols(columns as u16).gap(px(12.))
    }

    fn setups_seasons(&self, list: &SetupList, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let all: &[SeasonCard] = match &self.online.overview {
            Load::Ready(o) => &o.seasons,
            _ => &[],
        };
        let boxes = season_boxes(&list.seasons, all)
            .into_iter()
            .map(|s| self.setups_season_box(s, p, cx))
            .collect::<Vec<_>>();
        self.setups_grid(290.).children(boxes).into_any_element()
    }

    fn setups_season_box(&self, s: SeasonBox, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let place = SetupPlace {
            season: Some(s.id.clone()),
            track: None,
        };
        let some = s.setups > 0;
        setups_box(format!("setups-season-{}", s.id), some, p)
            .p(px(10.))
            .gap(px(14.))
            .child(self.season_icon(&s.id, &s.name, s.cover.as_ref(), 74., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .children(s.year.map(|year| div().display(30.).child(year)))
                    .child(
                        div()
                            .truncate()
                            .text_size(font_px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(s.name),
                    )
                    .child(count_line(s.setups, p)),
            )
            .when(some, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    this.setups_go(place.clone(), window, cx);
                }))
            })
            .into_any_element()
    }

    fn setups_tracks(
        &self,
        tracks: &[(&SetupSeason, &SetupTrack)],
        with_season: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let boxes: Vec<AnyElement> = tracks
            .iter()
            .map(|(s, t)| {
                let place = SetupPlace {
                    season: Some(s.id.clone()),
                    track: Some(t.id.clone()),
                };
                setups_box(format!("setups-track-{}-{}", s.id, t.id), true, p)
                    .p(px(10.))
                    .gap(px(14.))
                    .child(self.layout_art(t.layout.as_ref(), 74., p.accent_hover, p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(
                                div()
                                    .line_clamp(2)
                                    .text_size(font_px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t.name.clone()),
                            )
                            .when(with_season, |d| {
                                d.child(
                                    div()
                                        .truncate()
                                        .text_size(font_px(12.))
                                        .text_color(p.text_muted)
                                        .child(s.name.clone()),
                                )
                            })
                            .child(
                                h_flex()
                                    .gap(px(8.))
                                    .items_center()
                                    .children(self.flag_chip(&t.flag, p))
                                    .child(count_line(t.setups, p)),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.setups_go(place.clone(), window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        self.setups_grid(270.).children(boxes).into_any_element()
    }

    /// What a search finds: the tracks it names, unless a track is open, then the setups.
    fn setups_found(
        &self,
        list: &SetupList,
        place: &SetupPlace,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut tracks = Vec::new();
        if place.track.is_none() {
            tracks = tracks_named(&list.seasons, place.season.as_deref(), &self.online.setups.query);
            tracks.truncate(TRACKS_FOUND);
        }
        let found = (!tracks.is_empty()).then(|| self.setups_tracks(&tracks, place.season.is_none(), p, cx));
        let rows = self.setups_rows(list, place.track.is_none(), p, cx);
        v_flex()
            .gap(px(12.))
            .when_some(found, |d, found| {
                d.child(section_title(tr("Tracks"), p))
                    .child(found)
                    .child(section_title(tr("Setups"), p).pt(px(10.)))
            })
            .child(rows)
            .into_any_element()
    }

    /// The setups the server listed for this place, fastest first within a track.
    fn setups_rows(&self, list: &SetupList, mixed: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.online.setups.busy;
        if list.rows.is_empty() {
            return if busy {
                self.skeleton(p, 3, 84.)
            } else {
                div()
                    .py(px(24.))
                    .child(muted(tr("No setups match your search."), p))
                    .into_any_element()
            };
        }
        let on_car = self.online.setups.on_car.as_ref().map(|r| r.lap_id.as_str());
        let boxes: Vec<AnyElement> = list
            .rows
            .iter()
            .map(|r| self.setups_setup_box(r, mixed, on_car == Some(r.lap_id.as_str()), p, cx))
            .collect();
        let more = list.more().then(|| {
            let at = list.read;
            Button::new("setups-more")
                .outline()
                .tap_sm()
                .disabled(busy)
                .label(if busy {
                    tr("Loading…")
                } else {
                    tr("Show more setups")
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    Online::load_setups(this, at, Duration::ZERO, cx);
                }))
        });
        v_flex()
            .gap(px(16.))
            .child(self.setups_grid(if mixed { 420. } else { 330. }).children(boxes))
            .children(more)
            .into_any_element()
    }

    /// A driver's setup, which goes on the car when picked. `mixed` when the boxes beside it are for other tracks.
    fn setups_setup_box(
        &self,
        r: &SharedSetup,
        mixed: bool,
        on_car: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let picked = r.clone();
        let quiet = |text: String| {
            div()
                .truncate()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(text)
        };
        let car = if r.wet && !mixed {
            format!("{} \u{b7} {}", r.car, tr("Wet"))
        } else {
            r.car.clone()
        };
        setups_box(format!("shared-setup-{}", r.lap_id), true, p)
            .px(px(14.))
            .py(px(12.))
            .gap(px(12.))
            .when(on_car, |d| d.border_color(p.accent_hi))
            .child(self.tt_face(&r.driver, 40., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .text_size(font_px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(r.driver.name.clone()),
                    )
                    .child(quiet(car))
                    .when(mixed, |d| {
                        d.child(quiet(if self.online.setups.place.season.is_some() {
                            track_name(r)
                        } else {
                            format!("{} \u{b7} {}", track_name(r), r.season)
                        }))
                    }),
            )
            .child(
                v_flex()
                    .flex_shrink_0()
                    .items_end()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(font_px(16.))
                            .font_weight(FontWeight::BOLD)
                            .child(lap_time(r.time_ms)),
                    )
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(if on_car { p.accent_hi } else { p.text_muted })
                            .child(if on_car { tr("On the car") } else { tr("See setup") }),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let s = &mut this.online.setups;
                s.on_car = Some(picked.clone());
                s.smooth.cancel();
                s.scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }))
            .into_any_element()
    }
}

/// The box every step of the page is made of; one with nothing behind it is faint and can't be picked.
fn setups_box(id: String, open: bool, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(SharedString::from(id))
        .min_w_0()
        .overflow_hidden()
        .items_center()
        .rounded(px(10.))
        .border_1()
        .border_color(p.border_variant)
        .bg(p.surface)
        .when(open, |d| d.cursor_pointer().hover(move |s| s.bg(p.hover)))
        .when(!open, |d| d.opacity(0.45))
}

fn count_line(setups: u32, p: Palette) -> Div {
    div()
        .text_size(font_px(13.))
        .text_color(p.text_muted)
        .child(if setups == 0 {
            tr("No setups yet").to_owned()
        } else {
            trn(setups as usize, "{count} setup", "{count} setups")
        })
}
