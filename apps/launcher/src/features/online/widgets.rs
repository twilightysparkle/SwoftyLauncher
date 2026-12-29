use super::images::Art;
use super::look::{is_swofty, year_cover, year_of};
use super::model::*;
use super::{Load, Online, Target};
use crate::services::library::AddonIcon;
use crate::shell::Shell;
use crate::shell::tabs::OnlineTab;
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::Palette;
use crate::ui::{EmptyState, Segmented};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

pub(super) fn medal(rank: u32, p: &Palette) -> Hsla {
    match rank {
        1 => hsla(0.125, 0.88, 0.58, 1.),
        2 => hsla(0.6, 0.12, 0.76, 1.),
        3 => hsla(0.07, 0.55, 0.55, 1.),
        _ => p.text_muted,
    }
}

pub(super) fn panel(p: Palette) -> Div {
    v_flex().rounded(px(12.)).bg(p.surface).overflow_hidden()
}

pub(super) fn section_title(text: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .text_size(font_px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text_muted)
        .child(text.into())
}

pub(super) fn chip(label: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .px(px(7.))
        .py(px(1.))
        .rounded(px(5.))
        .bg(p.elevated)
        .text_size(font_px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text_muted)
        .child(label.into())
}

impl Online {
    pub(super) fn ringed(&self, index: usize) -> bool {
        self.cursor == Some(index)
    }
}

impl Shell {
    pub(super) fn online_art(&self, url: Option<&String>) -> Option<&Art> {
        url.and_then(|u| self.online.images.get(u))
    }

    pub(super) fn online_watch(&self, url: Option<&String>) -> Option<Canvas<()>> {
        let url = url
            .filter(|u| self.online.images.wants(u, std::time::Instant::now()))?
            .clone();
        let seen = self.online.seen.clone();
        Some(
            canvas(
                move |bounds, window, cx| {
                    if bounds.intersect(&window.content_mask().bounds).is_empty() {
                        return;
                    }
                    let mut seen = seen.borrow_mut();
                    seen.urls.push(url);
                    if !seen.armed
                        && let Some(shell) = seen.shell.clone()
                    {
                        seen.armed = true;
                        cx.defer(move |cx| {
                            shell.update(cx, super::Online::pump).ok();
                        });
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }

    pub(super) fn tt_face(&self, d: &Driver, size: f32, p: Palette) -> Div {
        let frame = div()
            .size(px(size))
            .flex_shrink_0()
            .rounded_full()
            .overflow_hidden()
            .border_1()
            .border_color(p.surface)
            .children(self.online_watch(d.avatar.as_ref()));
        match self.online_art(d.avatar.as_ref()) {
            Some(Art::Raster(image)) => {
                frame.child(img(image.clone()).size_full().object_fit(ObjectFit::Cover))
            }
            _ => frame.child(crate::ui::face(None, &d.id, &d.name, size, p).size_full()),
        }
    }

    /// A season's picture: the game's art for a stock season, else its addon's icon, with the year tile while
    /// that icon loads.
    pub(super) fn season_icon(
        &self,
        id: &str,
        name: &str,
        cover: Option<&String>,
        size: f32,
        p: Palette,
    ) -> Div {
        let radius = px((size * 0.12).clamp(4., 8.));
        if id.starts_with("game/") {
            return crate::ui::game_art(size, size).rounded(radius);
        }
        let addon = id.split('/').next().unwrap_or(id);
        if let Some(icon @ AddonIcon::Image(_)) = self
            .library
            .addons
            .iter()
            .find(|a| a.manifest.id == addon)
            .and_then(|a| a.icon.as_ref())
        {
            return crate::ui::addon_icon(icon, size, p).rounded(radius);
        }
        if let Some(d) = self.catalog_icon_of(addon, size, p) {
            return d.rounded(radius);
        }
        match (self.online_art(cover), year_of(name)) {
            (Some(Art::Raster(image)), _) => div()
                .size(px(size))
                .flex_shrink_0()
                .rounded(radius)
                .overflow_hidden()
                .child(img(image.clone()).size_full().object_fit(ObjectFit::Cover)),
            (_, Some(year)) => {
                year_cover(&year, is_swofty(name), size, size, p).children(self.online_watch(cover))
            }
            _ => crate::ui::badge(IconName::Trophy, size, p).children(self.online_watch(cover)),
        }
    }

    pub(super) fn filter_chip(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        on: bool,
        p: Palette,
        cx: &mut Context<Self>,
        change: impl Fn(&mut TrackFilter) + 'static,
    ) -> Stateful<Div> {
        let id: SharedString = id.into();
        h_flex()
            .id(id)
            .h(px(34.))
            .px(px(14.))
            .items_center()
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(font_px(13.))
            .font_weight(FontWeight::MEDIUM)
            .map(|d| {
                if on {
                    d.bg(p.selected).text_color(p.text)
                } else {
                    d.bg(p.surface)
                        .text_color(p.text_muted)
                        .hover(move |s| s.bg(p.hover).text_color(p.text))
                }
            })
            .child(label.into())
            .on_click(cx.listener(move |this, _, _, cx| {
                let filter = &mut this.online.filter_tracks;
                let previous = filter.clone();
                change(filter);
                if *filter != previous {
                    this.online.cursor = None;
                    cx.notify();
                }
            }))
    }

    pub(super) fn tt_category_bar(
        &self,
        cat: Category,
        local: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let set = move |this: &mut Self, next: Category, cx: &mut Context<Self>| {
            if local {
                Online::set_board_category(this, next, cx);
            } else {
                Online::set_category(this, next, cx);
            }
        };
        let handle = cx.entity().downgrade();
        let pick_assist = |label: &'static str, which: AssistFilter| {
            let handle = handle.clone();
            (
                label,
                cat.assists == which,
                move |_: &mut Window, cx: &mut App| {
                    handle
                        .update(cx, |s, cx| {
                            set(
                                s,
                                Category {
                                    assists: which,
                                    ..s.board_or_global(local)
                                },
                                cx,
                            )
                        })
                        .ok();
                },
            )
        };
        let pick_device = |label: &'static str, which: DeviceFilter| {
            let handle = handle.clone();
            (label, cat.device == which, move |_: &mut Window, cx: &mut App| {
                handle
                    .update(cx, |s, cx| {
                        set(
                            s,
                            Category {
                                device: which,
                                ..s.board_or_global(local)
                            },
                            cx,
                        )
                    })
                    .ok();
            })
        };
        let mut assists = Segmented::new(if local { "board-assists" } else { "cat-assists" }, p);
        for (l, on, f) in [
            pick_assist(tr("Either"), AssistFilter::Either),
            pick_assist(tr("No assists"), AssistFilter::None),
            pick_assist(tr("Assists"), AssistFilter::Assists),
        ] {
            assists = assists.item(l, on, f);
        }
        let mut device = Segmented::new(if local { "board-device" } else { "cat-device" }, p);
        for (l, on, f) in [
            pick_device(tr("All"), DeviceFilter::All),
            pick_device(tr("Wheel"), DeviceFilter::Wheel),
            pick_device(tr("Controller"), DeviceFilter::Controller),
            pick_device(tr("Keyboard"), DeviceFilter::Keyboard),
        ] {
            device = device.item(l, on, f);
        }
        let group = |label: &'static str, control: Segmented| {
            h_flex()
                .flex_shrink_0()
                .gap(px(10.))
                .items_center()
                .child(
                    div()
                        .text_size(font_px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_placeholder)
                        .child(label),
                )
                .child(control)
        };
        h_flex()
            .flex_wrap()
            .gap_x(px(10.))
            .gap_y(px(8.))
            .items_center()
            .child(group(tr("ASSISTS"), assists))
            .child(group(tr("INPUT"), device))
            .into_any_element()
    }

    pub(super) fn board_or_global(&self, local: bool) -> Category {
        if local {
            self.online.board_category()
        } else {
            self.online.category
        }
    }

    pub(super) fn input_icons(&self, r: &Row, p: Palette) -> Option<AnyElement> {
        let device = r.input.map(|d| match d {
            InputDevice::Wheel => IconName::Disc3,
            InputDevice::Controller => IconName::Gamepad2,
            InputDevice::Keyboard => IconName::Keyboard,
        });
        let aids = r.aids.as_ref();
        if device.is_none() && aids.is_none() {
            return None;
        }
        let icon_of = |a: Aid| match a {
            Aid::TractionControl => IconName::Gauge,
            Aid::Abs => IconName::CircleSlash,
            Aid::Gearbox => IconName::Cog,
            Aid::BrakingAssist => IconName::Hand,
            Aid::SteeringAssist => IconName::Navigation,
            Aid::RacingLine => IconName::Route,
            Aid::Ers => IconName::Zap,
        };
        let mut tip: Vec<String> = Vec::new();
        if let Some(d) = r.input {
            tip.push(tr(d.label()).to_owned());
        }
        if let Some(a) = aids {
            for aid in Aid::ALL {
                if let Some(level) = a.level(aid) {
                    tip.push(format!(
                        "{}: {}",
                        tr(aid.label()),
                        if level == 0 {
                            tr("Off").to_owned()
                        } else {
                            level.to_string()
                        }
                    ));
                }
            }
        }
        let tip = tip.join("\n");
        Some(
            h_flex()
                .id(SharedString::from(format!("icons-{}", r.lap_id)))
                .gap(px(5.))
                .items_center()
                .children(device.map(|i| Icon::new(i).size(px(15.)).text_color(p.text)))
                .children(aids.map(|a| {
                    if a.none() {
                        chip(tr("No assists"), p).into_any_element()
                    } else {
                        h_flex()
                            .gap(px(3.))
                            .children(Aid::TRIO.iter().map(|aid| {
                                Icon::new(icon_of(*aid)).size(px(13.)).text_color(if a.on(*aid) {
                                    p.accent_hover
                                } else {
                                    p.text_placeholder.opacity(0.45)
                                })
                            }))
                            .into_any_element()
                    }
                }))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
                .into_any_element(),
        )
    }

    pub(super) fn tt_faces(&self, drivers: &[Driver], size: f32, p: Palette) -> Div {
        h_flex().children(
            drivers
                .iter()
                .enumerate()
                .map(|(i, d)| self.tt_face(d, size, p).when(i > 0, |f| f.ml(px(-size * 0.3)))),
        )
    }

    pub(super) fn layout_art(&self, url: Option<&String>, size: f32, color: Hsla, p: Palette) -> Div {
        let frame = div()
            .size(px(size))
            .flex_shrink_0()
            .rounded(px(10.))
            .bg(p.elevated)
            .flex()
            .items_center()
            .justify_center()
            .children(self.online_watch(url));
        match self.online_art(url) {
            Some(Art::Svg(data)) => frame.child(svg().data(data).size(px(size * 0.78)).text_color(color)),
            _ => frame.child(
                Icon::new(IconName::Route)
                    .size(px(size * 0.35))
                    .text_color(p.text_placeholder),
            ),
        }
    }

    pub(super) fn flag_chip(&self, code: &Option<String>, p: Palette) -> Option<Div> {
        code.as_ref().map(|c| chip(c.to_uppercase(), p))
    }

    /// The byline of each `shown` track, told apart from every custom track and loaded season track.
    pub(super) fn online_bylines(&self, shown: &[&TrackCard]) -> Vec<Option<String>> {
        let custom: &[TrackCard] = match &self.online.overview {
            Load::Ready(o) => &o.custom,
            _ => &[],
        };
        let seasons = self.online.seasons.values().flat_map(|s| match s {
            Load::Ready(page) => page.tracks.as_slice(),
            _ => &[],
        });
        let tracks: Vec<(&str, Option<&str>)> = shown
            .iter()
            .copied()
            .chain(custom)
            .chain(seasons)
            .map(|t| (t.name.as_str(), t.addon.as_deref()))
            .collect();
        let mut out = self.track_bylines(&tracks);
        out.truncate(shown.len());
        out
    }

    /// The trail over a Multiplayer or Co-op page. Time Trial keeps 1.10's trail, from `Time Trial` and at its
    /// root too. Rooms and Co-op have none at their root, and `Multiplayer › Rooms › <room>` or `Co-op › <room>`
    /// with a back arrow while they show the room `room`.
    pub(crate) fn crumb_bar(
        &self,
        tab: OnlineTab,
        room: Option<String>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let classic = tab == OnlineTab::TimeTrial;
        let in_room = room.is_some();
        let crumbs: Vec<(usize, String)> = match (tab, room) {
            (_, Some(name)) => vec![(0, name)],
            (OnlineTab::TimeTrial, None) => self
                .online
                .trail
                .crumbs()
                .into_iter()
                .map(|(d, l)| (d, l.to_owned()))
                .collect(),
            (OnlineTab::Multiplayer | OnlineTab::Coop, None) => Vec::new(),
        };
        let last = crumbs.len();
        let refresh = (!in_room).then(|| {
            Button::new("online-refresh")
                .ghost()
                .tap_sm()
                .icon(IconName::RefreshCw)
                .label(if classic && self.online.overview_pending {
                    tr("Refreshing…")
                } else {
                    tr("Refresh")
                })
                .disabled(classic && self.online.overview_pending)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !classic {
                        this.rooms.refresh_careers();
                        this.account.checks.at_once();
                    }
                    Online::reload(this, cx);
                }))
        });
        let row = h_flex()
            .px(px(28.))
            .pt(px(18.))
            .pb(px(10.))
            .gap(px(8.))
            .items_center()
            .text_size(font_px(13.));
        if last == 0 && !classic {
            return row.child(div().flex_1()).children(refresh).into_any_element();
        }
        let to_root = move |this: &mut Shell, cx: &mut Context<Shell>| match tab {
            OnlineTab::Multiplayer | OnlineTab::Coop => this.room_step_out(cx),
            OnlineTab::TimeTrial => Online::jump(this, 1, cx),
        };
        let tab_name = tab.page().sub_label();
        let root_crumb = |id: &'static str, label: &'static str, current: bool| {
            div()
                .id(id)
                .cursor_pointer()
                .text_color(if current { p.text } else { p.text_muted })
                .font_weight(if current {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .hover(move |s| s.text_color(p.text))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| to_root(this, cx)))
        };
        let chevron = || {
            Icon::new(IconName::ChevronRight)
                .size(px(13.))
                .text_color(p.text_placeholder)
        };
        let roots: Vec<AnyElement> = match tab {
            OnlineTab::TimeTrial => vec![root_crumb("crumb-root", tab_name, last == 0).into_any_element()],
            OnlineTab::Multiplayer => vec![
                root_crumb("crumb-root", tr("Multiplayer"), false).into_any_element(),
                chevron().into_any_element(),
                root_crumb("crumb-tab", tab_name, false).into_any_element(),
            ],
            OnlineTab::Coop => vec![root_crumb("crumb-root", tab_name, false).into_any_element()],
        };
        row.child(
            Button::new("trail-back")
                .ghost()
                .tap_sm()
                .icon(IconName::ChevronLeft)
                .disabled(classic && self.online.trail.depth() <= 1)
                .on_click(cx.listener(move |this, _, _, cx| match tab {
                    OnlineTab::Multiplayer | OnlineTab::Coop => this.room_step_out(cx),
                    OnlineTab::TimeTrial => Online::back(this, cx),
                })),
        )
        .children(roots)
        .children(crumbs.into_iter().enumerate().flat_map(|(i, (depth, label))| {
            let current = i + 1 == last;
            [
                chevron().into_any_element(),
                div()
                    .id(SharedString::from(format!("crumb-{depth}")))
                    .cursor_pointer()
                    .text_color(if current { p.text } else { p.text_muted })
                    .font_weight(if current {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .hover(move |s| s.text_color(p.text))
                    .child(label)
                    .when(depth > 0, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| Online::jump(this, depth, cx)))
                    })
                    .into_any_element(),
            ]
        }))
        .child(div().flex_1())
        .children(refresh)
        .into_any_element()
    }

    pub(super) fn sign_in_banner(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.account.display_name().is_some() {
            return None;
        }
        let busy = self.account.busy;
        let game_busy = self.game_busy();
        let login = h_flex()
            .id("online-login")
            .h(px(34.))
            .flex_shrink_0()
            .items_center()
            .gap(px(8.))
            .px(px(14.))
            .rounded(px(8.))
            .text_size(font_px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.on_accent)
            .bg(p.accent_fill)
            .when(busy || game_busy, |d| d.opacity(0.6))
            .when(!busy && !game_busy, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.bg(p.accent_fill_hover))
                    .on_click(cx.listener(|this, _, _, cx| this.open_login_sheet(cx)))
            })
            .when(game_busy, |d| {
                d.tooltip(|window, cx| Tooltip::new(tr("Close the game to log in")).build(window, cx))
            })
            .child(Icon::new(IconName::UserPlus).size(px(15.)))
            .child(if busy {
                tr("Signing in\u{2026}")
            } else {
                tr("Log in")
            });
        Some(
            h_flex()
                .id("online-sign-in")
                .flex_shrink_0()
                .min_h(px(52.))
                .px(px(28.))
                .py(px(9.))
                .items_center()
                .gap(px(12.))
                .bg(p.surface)
                .border_b_1()
                .border_color(p.border_variant)
                .child(Icon::new(IconName::Trophy).size(px(16.)).text_color(p.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(font_px(13.))
                        .text_color(p.text)
                        .child(tr("Log in to see your own place on the boards.")),
                )
                .child(login)
                .enter("online-sign-in-enter", Enter::Fade),
        )
    }

    pub(super) fn skeleton(&self, p: Palette, rows: usize, height: f32) -> AnyElement {
        v_flex()
            .px(px(28.))
            .gap(px(12.))
            .children((0..rows).map(|_| {
                div()
                    .h(px(height))
                    .rounded(px(12.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border_variant)
            }))
            .into_any_element()
    }

    pub(super) fn failed_view(&self, e: &OnlineError, cx: &mut Context<Self>) -> AnyElement {
        EmptyState::new(IconName::CloudOff, tr("Can't load the boards"))
            .body(e.message.clone())
            .action(
                Button::new("online-retry")
                    .outline()
                    .tap_sm()
                    .icon(IconName::RefreshCw)
                    .label(tr("Try again"))
                    .on_click(cx.listener(|this, _, _, cx| Online::reload(this, cx))),
            )
            .into_any_element()
    }

    pub(super) fn nothing_yet(&self) -> AnyElement {
        EmptyState::new(IconName::Trophy, tr("No laps yet"))
            .body(tr("Time Trial laps show up here once they are uploaded."))
            .into_any_element()
    }

    pub(super) fn no_laps_filtered(&self, cx: &mut Context<Self>) -> AnyElement {
        EmptyState::new(IconName::Funnel, tr("No laps with these filters"))
            .body(tr(
                "Nobody has uploaded a lap with the assists and input you picked. Change them above or show every lap.",
            ))
            .action(
                Button::new("online-show-all")
                    .outline()
                    .tap_sm()
                    .label(tr("Show all laps"))
                    .on_click(cx.listener(|this, _, _, cx| Online::set_category(this, Category::default(), cx))),
            )
            .into_any_element()
    }

    pub(super) fn target_item(&mut self, items: &mut Vec<Target>, t: Target) -> usize {
        items.push(t);
        items.len() - 1
    }
}
