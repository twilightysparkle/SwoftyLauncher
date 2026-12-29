use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::catalog::search::Query;
use swofty_core::updates::release::current_version;
use swofty_i18n::{tr, trf, trn};

use super::authors::{CARD_GROUP, Ring};
use super::tiles::box_head;
use super::*;
use crate::shell::Shell;
use crate::ui::format;
use crate::ui::icon_image::icon;
use crate::ui::kit::{DisplayText, surface};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{ProgressBar, badge, tag};

const STEAM_LOGO: &[u8] = include_bytes!("../../../assets/steam.svg");
const EA_LOGO: &[u8] = include_bytes!("../../../assets/ea.svg");

pub(super) fn card_border(failed: bool, updating: bool, p: Palette) -> Hsla {
    if failed {
        p.error.opacity(0.6)
    } else if updating {
        p.accent.opacity(0.6)
    } else {
        p.border
    }
}

fn highlighted_name(a: &Addon, query: &Query, p: Palette) -> StyledText {
    let marks: Vec<(std::ops::Range<usize>, HighlightStyle)> = query
        .marks(&a.name)
        .into_iter()
        .map(|r| {
            (
                r,
                HighlightStyle {
                    color: Some(p.accent),
                    background_color: Some(p.accent.opacity(0.12)),
                    ..HighlightStyle::default()
                },
            )
        })
        .collect();
    StyledText::new(a.name.clone()).with_highlights(marks)
}

fn stat_figures(a: &Addon, comments: u32, p: Palette) -> Div {
    let figure = |icon: IconName, n: String| {
        h_flex()
            .gap(px(5.))
            .items_center()
            .child(Icon::new(icon).size(px(14.)).text_color(p.text_placeholder))
            .child(div().display_bold(22.).text_color(p.text).child(n))
    };
    h_flex()
        .flex_shrink_0()
        .gap(px(14.))
        .items_baseline()
        .child(figure(IconName::Download, format::compact(a.downloads)))
        .when(comments > 0, |d| {
            d.child(figure(
                IconName::MessageCircle,
                format::compact(u64::from(comments)),
            ))
        })
}

fn stat_notes(a: &Addon, p: Palette) -> Div {
    let mut notes: Vec<String> = Vec::new();
    if a.downloads_30d > 0 {
        notes.push(trf!(
            "{count} this month",
            count = format::compact(a.downloads_30d)
        ));
    }
    if let Some(when) = since(&a.updated_at) {
        notes.push(trf!("Updated {when}", when = when));
    }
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
        }))
}

/// The icon for what an addon changes, named by [`swofty_core::catalog::kind_label`].
fn kind_icon(label: &str) -> IconName {
    match label {
        "Database" => IconName::Database,
        "Archives" => IconName::Archive,
        "Text & UI" => IconName::Type,
        "Simplified" => IconName::Feather,
        "Files" => IconName::Files,
        _ => IconName::Code,
    }
}

/// One of the small marks beside a card's downloads, named by its tooltip.
fn card_mark(id: String, look: impl IntoElement, tip: String) -> Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .flex_shrink_0()
        .flex()
        .items_center()
        .child(look)
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

fn card_note(id: String, icon: IconName, color: Hsla, text: String) -> Stateful<Div> {
    let tip = text.clone();
    h_flex()
        .id(SharedString::from(id))
        .gap(px(6.))
        .text_size(font_px(12.))
        .text_color(color)
        .child(Icon::new(icon).size(px(12.)))
        .child(div().flex_1().min_w_0().truncate().child(text))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

fn platform_tag(id: &str, w: Where, p: Palette) -> AnyElement {
    let (color, tested) = match w {
        Where::NotTested => (p.warning, false),
        _ => (p.success, true),
    };
    let mark = tag(w.label(), p)
        .text_color(color)
        .bg(color.opacity(0.1))
        .border_color(color.opacity(0.35));
    if tested {
        return mark.into_any_element();
    }
    h_flex()
        .id(SharedString::from(format!("{id}-untested")))
        .flex_shrink_0()
        .gap(px(4.))
        .child(Icon::new(IconName::TriangleAlert).size(px(14.)).text_color(color))
        .child(mark)
        .tooltip(|window, cx| {
            Tooltip::new(tr("Not tested with your game version. It may still work.")).build(window, cx)
        })
        .into_any_element()
}

/// The tag of an addon that works in career rooms; `only` is one only they list.
fn coop_badge(id: String, only: bool, p: Palette) -> Stateful<Div> {
    let tint = p.tab_trial;
    let tip = if only {
        tr("Only Co-op players see this addon. It works in Co-op careers.")
    } else {
        tr("It works in Co-op careers, and your partner gets it with the career.")
    };
    h_flex()
        .id(SharedString::from(id))
        .h(px(20.))
        .px(px(6.))
        .gap(px(4.))
        .flex_shrink_0()
        .rounded(px(4.))
        .bg(tint.opacity(0.14))
        .text_color(tint)
        .text_size(font_px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(Icon::new(IconName::Users).size(px(11.)))
        .child(tr("Co-op"))
        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
}

impl Shell {
    pub(super) fn star_button(
        &self,
        a: &Addon,
        id: String,
        big: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = self.browser.stars.has(&a.id);
        let n = self.browser.stars_of(a);
        let target = a.id.clone();
        h_flex()
            .id(SharedString::from(id))
            .h(px(if big { 40. } else { 32. }))
            .px(px(if big { 14. } else { 8. }))
            .gap(px(5.))
            .flex_shrink_0()
            .items_center()
            .rounded(px(8.))
            .bg(if on { p.warning.opacity(0.16) } else { p.hover })
            .cursor_pointer()
            .hover(move |s| s.bg(p.border))
            .text_size(font_px(13.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if on {
                p.warning.blend(p.text.opacity(0.5))
            } else {
                p.text
            })
            .child(Icon::new(IconName::Star).size(px(14.)).text_color(if on {
                p.warning
            } else {
                p.text_placeholder
            }))
            .when(big, |d| d.child(if on { tr("Starred") } else { tr("Star") }))
            .child(format::compact(n))
            .tooltip(move |window, cx| {
                Tooltip::new(if on {
                    tr("You starred this. Click to unstar it.")
                } else {
                    tr("Star it. Stars sync to every launcher you use.")
                })
                .build(window, cx)
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                Browser::toggle_star(this, &target, cx);
            }))
    }

    pub(crate) fn catalog_icon_of(&self, id: &str, size: f32, p: Palette) -> Option<Div> {
        let a = self.browser.find(id)?;
        a.icon
            .as_ref()
            .is_some_and(|u| self.browser.icons.contains_key(u))
            .then(|| self.catalog_icon(a, size, p))
    }

    pub(super) fn catalog_icon(&self, a: &Addon, size: f32, p: Palette) -> Div {
        match a.icon.as_ref().and_then(|u| self.browser.icons.get(u)) {
            Some(image) => div()
                .size(px(size))
                .flex_shrink_0()
                .rounded(px(size * 0.22))
                .overflow_hidden()
                .child(
                    img(icon(image.clone(), size))
                        .size_full()
                        .rounded(px(size * 0.22)),
                ),
            None => badge(IconName::Package, size, p),
        }
    }

    pub(super) fn tags(&self, a: &Addon, id: String, p: Palette) -> Option<Div> {
        let category = a.category_label();
        let kinds = a.kind_labels();
        let coop = (self.coop_shown() && self.browser.coop_fit(a))
            .then(|| coop_badge(format!("{id}-coop"), a.coop_only, p));
        let platforms = match self.browser.has_platforms() {
            true => Where::tags(a.platforms()),
            false => Vec::new(),
        };
        Some(
            h_flex()
                .flex_wrap()
                .gap(px(6.))
                .when_some(category, |d, c| {
                    d.child(
                        tag(c, p)
                            .text_color(p.text)
                            .bg(p.accent.opacity(0.1))
                            .border_color(p.accent.opacity(0.35)),
                    )
                })
                .children(coop)
                .children(platforms.into_iter().map(|w| platform_tag(&id, w, p)))
                .children(kinds.into_iter().map(|k| tag(k, p)))
                .when(self.level_content(a), |d| {
                    d.child(crate::features::levels::level_content_tag(p))
                })
                .when(self.track_needs_steam(a), |d| {
                    d.child(
                        tag(tr("Needs the Steam copy"), p)
                            .text_color(p.warning)
                            .border_color(p.warning.opacity(0.5)),
                    )
                }),
        )
    }

    /// An installed addon of the side game whose tracks have an id of their own, on a copy that can't take them.
    /// The catalog doesn't say which tracks an addon has, so an addon not installed yet is not tagged.
    fn track_needs_steam(&self, a: &Addon) -> bool {
        self.games
            .side()
            .is_some_and(|s| s.needs_steam.iter().any(|n| n == &a.id))
    }

    /// The marks beside a card's downloads: what it changes, whether it works in Co-op, whether it needs the Steam
    /// copy and the launchers it was tested on.
    fn card_marks(&self, a: &Addon, p: Palette) -> Div {
        let id = &a.id;
        let tested: Vec<Where> = match self.browser.has_platforms() {
            true => Where::tags(a.platforms())
                .into_iter()
                .filter(|w| *w != Where::NotTested)
                .collect(),
            false => Vec::new(),
        };
        let coop = (self.coop_shown() && self.browser.coop_fit(a)).then(|| {
            card_mark(
                format!("browser-coop-{id}"),
                Icon::new(IconName::Handshake)
                    .size(px(15.))
                    .text_color(p.tab_trial),
                if a.coop_only {
                    tr("Only Co-op players see this addon. It works in Co-op careers.")
                } else {
                    tr("It works in Co-op careers, and your partner gets it with the career.")
                }
                .to_owned(),
            )
        });
        let steam_only = self.track_needs_steam(a).then(|| {
            card_mark(
                format!("browser-needs-steam-{id}"),
                Icon::new(IconName::TriangleAlert)
                    .size(px(15.))
                    .text_color(p.warning),
                tr("Needs the Steam copy").to_owned(),
            )
        });
        h_flex()
            .min_w_0()
            .gap(px(8.))
            .items_center()
            .overflow_hidden()
            .children(a.kind_labels().into_iter().map(|k| {
                card_mark(
                    format!("browser-kind-{id}-{k}"),
                    Icon::new(kind_icon(k))
                        .size(px(14.))
                        .text_color(p.text_placeholder),
                    k.to_owned(),
                )
            }))
            .children(coop)
            .children(steam_only)
            .children(tested.into_iter().map(|w| {
                let logo = match w {
                    Where::Ea => EA_LOGO,
                    _ => STEAM_LOGO,
                };
                card_mark(
                    format!("browser-tested-{id}-{}", w.label()),
                    svg().data(logo).size(px(15.)).text_color(p.text_muted),
                    trf!("Tested on {platforms}", platforms = w.label()),
                )
            }))
    }

    pub(super) fn browser_card(
        &self,
        a: &Addon,
        query: &Query,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let launcher = current_version();
        let offered = a.offered(&launcher).or_else(|| a.newest());
        let updating = self.catalog_update(&a.id).is_some();
        let failed = self.browser.failed.get(&a.id).cloned();
        let (also, blocked) = self.needs_of(a);
        let blocked = blocked.filter(|_| failed.is_none());
        let progress = self.browser.working.get(&a.id).map(Job::progress);
        let id = a.id.clone();
        let name = highlighted_name(a, query, p);
        let shared = a.shared();
        let ring = Ring::card(p.surface, p.hover);
        let author = self.byline(a, format!("browser-card-by-{}", a.id), 13.5, ring, p, cx);
        let version = offered
            .map(|v| format!("v{}", v.version))
            .filter(|_| also.is_empty());
        let (author, own_row) = if shared {
            (None, Some(author))
        } else {
            (Some(author), None)
        };
        v_flex()
            .id(SharedString::from(format!("browser-card-{}", a.id)))
            .group(CARD_GROUP)
            .w(px(width))
            .flex_none()
            .p(px(16.))
            .gap(px(10.))
            .rounded(px(12.))
            .bg(p.surface)
            .when(failed.is_some() || updating, |d| {
                d.border_1()
                    .border_color(card_border(failed.is_some(), updating, p))
            })
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .on_click(cx.listener(move |this, _, window, cx| this.open_details(&id, window, cx)))
            .child(
                h_flex()
                    .gap(px(11.))
                    .items_start()
                    .child(self.catalog_icon(a, 48., p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_size(font_px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .line_height(line_px(21.))
                                    .text_color(p.text)
                                    .max_h(px(42.))
                                    .overflow_hidden()
                                    .line_clamp(2)
                                    .text_ellipsis()
                                    .child(name),
                            )
                            .child(
                                h_flex()
                                    .gap(px(5.))
                                    .min_w_0()
                                    .children(author)
                                    .children(version.map(|v| {
                                        div()
                                            .flex_shrink_0()
                                            .text_size(font_px(13.5))
                                            .text_color(p.text_placeholder)
                                            .child(if shared { v } else { format!(", {v}") })
                                    })),
                            ),
                    )
                    .child(self.star_button(a, format!("browser-star-{}", a.id), false, p, cx)),
            )
            .children(own_row)
            .child(
                div()
                    .h(px(if shared { 42. } else { 63. }))
                    .text_size(font_px(14.))
                    .line_height(line_px(21.))
                    .text_color(p.text_muted)
                    .line_clamp(if shared { 2 } else { 3 })
                    .text_ellipsis()
                    .child(a.summary.clone()),
            )
            .child(div().flex_1().min_h(px(4.)))
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_center()
                            .child(stat_figures(a, self.browser.comments.count_for(a), p))
                            .child(div().flex_1())
                            .child(self.card_marks(a, p)),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap(px(10.))
                            .items_end()
                            .child(stat_notes(a, p))
                            .child(self.offer_view(a, format!("browser-offer-{}", a.id), 38., p, cx)),
                    ),
            )
            .when_some(progress, |d, pr| {
                d.child(
                    ProgressBar::new(pr.fraction())
                        .height(3.)
                        .animated(SharedString::from(format!("browser-card-progress-{}", a.id))),
                )
            })
            .when(!also.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(font_px(13.))
                        .text_color(p.text_placeholder)
                        .truncate()
                        .child(trf!("Also installs: {names}", names = also.join(", "))),
                )
            })
            .when_some(failed, |d, e| {
                d.child(card_note(
                    format!("browser-failed-{}", a.id),
                    IconName::CircleAlert,
                    p.error,
                    e,
                ))
            })
            .when_some(blocked, |d, e| {
                d.child(card_note(
                    format!("browser-blocked-{}", a.id),
                    IconName::TriangleAlert,
                    p.warning,
                    e,
                ))
            })
            .into_any_element()
    }

    pub(super) fn trend_chart(&self, a: &Addon, p: Palette) -> Option<Div> {
        let trend = a.trend.as_ref().filter(|t| !t.downloads.is_empty())?;
        let max = trend.downloads.iter().copied().max().unwrap_or(0).max(1);
        let total: u64 = trend.downloads.iter().sum();
        let bars: Vec<AnyElement> = trend
            .downloads
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let when = trend.days.get(i).map(|d| day(d)).unwrap_or_default();
                let tip = trf!(
                    "{when}: {downloads}",
                    when = when,
                    downloads = trn(*n as usize, "{count} download", "{count} downloads")
                );
                div()
                    .id(SharedString::from(format!("browser-trend-{i}")))
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .hover(move |s| s.bg(p.hover))
                    .child(
                        div()
                            .w_full()
                            .h(px((130. * *n as f32 / max as f32).max(3.)))
                            .rounded_t(px(3.))
                            .bg(if *n == 0 {
                                p.border
                            } else {
                                p.tab_discover.opacity(0.8)
                            }),
                    )
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .into_any_element()
            })
            .collect();
        Some(
            surface(p)
                .px(px(24.))
                .py(px(22.))
                .child(box_head(
                    tr("Downloads, last 30 days"),
                    Some(
                        div()
                            .text_size(font_px(13.5))
                            .text_color(p.text_placeholder)
                            .child(trn(total as usize, "{count} download", "{count} downloads"))
                            .into_any_element(),
                    ),
                ))
                .child(
                    h_flex()
                        .mt(px(16.))
                        .h(px(130.))
                        .gap(px(3.))
                        .items_end()
                        .children(bars),
                )
                .child(
                    h_flex()
                        .mt(px(8.))
                        .justify_between()
                        .text_size(font_px(13.))
                        .text_color(p.text_placeholder)
                        .child(trend.days.first().map(|d| day(d)).unwrap_or_default())
                        .child(trend.days.last().map(|d| day(d)).unwrap_or_default()),
                ),
        )
    }
}
