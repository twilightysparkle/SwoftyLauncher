use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::{self, Addon};
use swofty_core::updates::release::current_version;
use swofty_i18n::{tr, trf, trn};

use super::detail_cards::detail_about;
use super::*;
use crate::features::ads::Unit;
use crate::shell::Shell;
use crate::ui::format;
use crate::ui::kit::{self, Btn, DisplayText, surface};
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::{GAP, GUTTER};
use crate::ui::{label, tag};

/// The content width from which an addon's page sets its media beside the reading column.
const TWO_COLUMNS: f32 = 1100.;
/// The narrowest the reading column gets beside the media.
const READ_MIN: f32 = 520.;
/// The media column's share of the width beside the reading column.
const MEDIA_SHARE: f32 = 0.42;
/// The widest the media gets, so its 16:9 picture stays under about 300 px tall.
const MEDIA_MAX_W: f32 = 560.;
/// How tall a long description shows before its Show more.
const ABOUT_MAX_H: f32 = 300.;
/// A description longer than this, in bytes or lines, starts cut short.
const LONG_ABOUT: usize = 700;
const LONG_ABOUT_LINES: usize = 10;

/// How many of `versions`, newest first, the Addons page shows before its older-versions toggle.
pub(super) fn shown_versions(versions: &[&catalog::Version], installed: &semver::Version) -> usize {
    let through = versions
        .iter()
        .position(|v| v.version <= *installed)
        .map_or(versions.len(), |i| {
            i + usize::from(versions[i].version == *installed)
        });
    through.max(2).min(versions.len())
}

fn changelog_summary(loading: bool, newer: usize, total: usize) -> String {
    if loading {
        tr("Loading…").to_owned()
    } else if newer > 0 {
        trn(
            newer,
            "{count} new version since yours",
            "{count} new versions since yours",
        )
    } else {
        trn(total, "{count} version", "{count} versions")
    }
}

impl Shell {
    /// One registry version and its changelog, for the Addon Browser and the Addons page.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn release_row(
        &self,
        key: &str,
        v: &catalog::Version,
        first: bool,
        installed: Option<&semver::Version>,
        newer: bool,
        inset: f32,
        mono: &SharedString,
        p: Palette,
    ) -> AnyElement {
        let launcher = current_version();
        let fits = v.accepts(&launcher);
        let current = installed == Some(&v.version);
        v_flex()
            .px(px(inset))
            .py(px(12.))
            .gap(px(6.))
            .when(!first, |d| d.border_t_1().border_color(p.border_variant))
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(div().display_bold(24.).child(format!("v{}", v.version)))
                    .when(current, |d| {
                        d.child(tag(tr("Installed"), p).text_color(p.success))
                    })
                    .when(newer, |d| d.child(tag(tr("New"), p).text_color(p.accent)))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .child(format!("{} · {}", day(&v.published_at), format::size(v.size))),
                    ),
            )
            .when(!fits, |d| {
                d.child(div().text_size(font_px(12.)).text_color(p.warning).child(trf!(
                    "Needs launcher {version}",
                    version = v.launcher.as_ref().map_or_else(String::new, |r| r.to_string())
                )))
            })
            .when_some(
                v.requires
                    .as_ref()
                    .filter(|r| !r.is_empty())
                    .map(|r| self.requires_text(r)),
                |d, text| d.child(div().text_size(font_px(12.)).text_color(p.text_muted).child(text)),
            )
            .child(
                v_flex()
                    .text_size(font_px(13.))
                    .line_height(line_px(19.))
                    .when(v.changelog.trim().is_empty(), |d| {
                        d.child(div().text_color(p.text_placeholder).child(tr("No changelog")))
                    })
                    .when(!v.changelog.trim().is_empty(), |d| {
                        d.children(crate::features::news::render_markdown(
                            &format!("{key}-{}", v.version),
                            &v.changelog,
                            p,
                            mono,
                        ))
                    }),
            )
            .into_any_element()
    }

    /// The registry's changelog of an installed addon, for its panel on the Addons page.
    pub(crate) fn changelog_section(
        &mut self,
        id: &str,
        installed: &semver::Version,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.browser.has(id) {
            return None;
        }
        if !self.browser.details.contains_key(id) && self.browser.asked.insert(id.to_owned()) {
            let id = id.to_owned();
            let visit = self.browser.feed.visit();
            cx.spawn(async move |this, cx| {
                this.update(cx, |s, cx| {
                    if s.browser.feed.current(&visit) {
                        Browser::fetch_details(s, &id, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        let listed = self.browser.find(id)?;
        let full = self.browser.details.get(id);
        let mut versions: Vec<&catalog::Version> = full.map(Addon::listed).unwrap_or_default();
        for v in listed.listed() {
            if !versions.iter().any(|o| o.version == v.version) {
                versions.push(v);
            }
        }
        versions.sort_by(|a, b| b.version.cmp(&a.version));
        let loading = full.is_none() && self.browser.loading.contains(id);
        if versions.is_empty() && !loading {
            return None;
        }
        let newer = versions.iter().filter(|v| v.version > *installed).count();
        let shown = shown_versions(&versions, installed);
        let older = versions.len() - shown;
        let open = self.browser.history.contains(id);
        let mono = cx.theme().mono_font_family.clone();
        let key = format!("addon-changelog-{id}");
        let rows: Vec<AnyElement> = versions
            .iter()
            .take(if open { versions.len() } else { shown })
            .enumerate()
            .map(|(i, v)| {
                self.release_row(
                    &key,
                    v,
                    i == 0,
                    Some(installed),
                    v.version > *installed,
                    0.,
                    &mono,
                    p,
                )
            })
            .collect();
        let summary = changelog_summary(loading, newer, versions.len());
        let toggle = (older > 0).then(|| {
            let target = id.to_owned();
            h_flex()
                .id("addon-changelog-older")
                .pt(px(10.))
                .gap(px(6.))
                .items_center()
                .border_t_1()
                .border_color(p.border_variant)
                .cursor_pointer()
                .text_size(font_px(12.))
                .text_color(p.text_placeholder)
                .hover(move |s| s.text_color(p.text_muted))
                .child(crate::ui::chevron(open, p))
                .child(if open {
                    tr("Hide older versions").to_owned()
                } else {
                    trn(older, "Show {count} older version", "Show {count} older versions")
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.browser.history.remove(&target) {
                        this.browser.history.insert(target.clone());
                    }
                    cx.notify();
                }))
        });
        Some(
            v_flex()
                .child(
                    h_flex()
                        .pb(px(2.))
                        .items_center()
                        .child(div().flex_1().child(label(tr("CHANGELOG"), p)))
                        .child(
                            div()
                                .text_size(font_px(12.))
                                .text_color(p.text_placeholder)
                                .child(summary),
                        ),
                )
                .children(rows)
                .children(toggle)
                .into_any_element(),
        )
    }

    pub(super) fn browser_detail(&mut self, id: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        self.show_comments(id, cx);
        let Some(listed) = self.browser.find(id) else {
            return div().into_any_element();
        };
        let full = self.browser.details.get(id);
        let a = full.unwrap_or(listed);
        let mono = cx.theme().mono_font_family.clone();
        let installed = self.installed_version(&a.id);
        let loading = full.is_none() && self.browser.loading.contains(id);
        let wide = self.layout.content_width >= TWO_COLUMNS;
        let read = match self.browser.detail_tab {
            DetailTab::Overview => self.short_about(a, &mono, p, cx).into_any_element(),
            DetailTab::Versions => self
                .browser_versions(a, installed.as_ref(), loading, &mono, p)
                .into_any_element(),
        };
        let read = div().child(read).enter(
            format!("browser-detail-read-{id}-{:?}", self.browser.detail_tab),
            Enter::Fade,
        );
        let reading = v_flex()
            .flex_1()
            .min_w(px(if wide { READ_MIN } else { 0. }))
            .gap(px(GAP))
            .child(
                surface(p)
                    .overflow_hidden()
                    .child(self.addon_tabs(a, p, cx))
                    .child(read),
            )
            .child(self.comments_tab(listed, p, cx));
        let media = self.browser_gallery(a, p, cx).map(|gallery| {
            div()
                .max_w(px(MEDIA_MAX_W))
                .map(|d| {
                    if wide {
                        d.w_full()
                    } else {
                        d.flex_1().min_w(px(320.))
                    }
                })
                .child(gallery)
        });
        let published = self.published_by(listed, p, cx);
        let more = self.more_from(listed, p, cx);
        let trend = self.trend_chart(a, p);
        let columns = if wide {
            h_flex()
                .items_start()
                .gap(px(GAP))
                .child(reading.enter_nth(format!("browser-detail-reading-{id}"), 1, Enter::RISE))
                .child(
                    v_flex()
                        .w(relative(MEDIA_SHARE))
                        .max_w(px(MEDIA_MAX_W))
                        .flex_shrink_0()
                        .gap(px(GAP))
                        .children(media)
                        .children(published)
                        .children(more)
                        .children(trend)
                        .enter_nth(format!("browser-detail-side-{id}"), 2, Enter::RISE),
                )
                .into_any_element()
        } else {
            let side = (published.is_some() || more.is_some()).then(|| {
                v_flex()
                    .flex_1()
                    .min_w(px(280.))
                    .gap(px(GAP))
                    .children(published)
                    .children(more)
            });
            v_flex()
                .gap(px(GAP))
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_start()
                        .gap(px(GAP))
                        .children(media)
                        .children(side),
                )
                .child(reading)
                .children(trend)
                .enter_nth(format!("browser-detail-columns-{id}"), 1, Enter::RISE)
        };
        let body = v_flex()
            .px(px(GUTTER))
            .pt(px(4.))
            .pb(px(24.))
            .gap(px(GAP))
            .child(
                self.browser_hero(listed, a, installed.as_ref(), &mono, p, cx)
                    .enter_nth(format!("browser-detail-hero-{id}"), 0, Enter::RISE),
            )
            .children(self.browser_working(a, p))
            .children(self.browser_failure(a, installed.is_some(), p, cx))
            .children(self.browser_needs(listed, installed.is_some()))
            .child(columns);
        let page = v_flex()
            .id("browser-detail")
            .children(self.ad_band(Unit::Addon, self.layout.content_width, p))
            .child(body);
        self.scroll_area(page, cx).into_any_element()
    }

    /// The About card, cut to its first lines with a Show more while it is long, so the comments stay near.
    fn short_about(&self, a: &Addon, mono: &SharedString, p: Palette, cx: &mut Context<Self>) -> Div {
        let about = detail_about(a, mono, p);
        let long = a.description.len() > LONG_ABOUT || a.description.lines().count() > LONG_ABOUT_LINES;
        if !long {
            return about;
        }
        let toggle = |label: &'static str| {
            Btn::new("browser-about-toggle", label, p)
                .trailing(if self.browser.about_open {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.browser.about_open = !this.browser.about_open;
                    cx.notify();
                }))
        };
        if self.browser.about_open {
            return about.child(h_flex().pt(px(12.)).child(toggle(tr("Show less"))));
        }
        about.relative().max_h(px(ABOUT_MAX_H)).overflow_hidden().child(
            h_flex()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(px(96.))
                .pb(px(16.))
                .px(px(28.))
                .items_end()
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(p.surface.opacity(0.), 0.),
                    linear_color_stop(p.surface, 0.6),
                ))
                .child(toggle(tr("Show more"))),
        )
    }

    /// Overview · Versions (n), at the top of the reading box.
    fn addon_tabs(&self, a: &Addon, p: Palette, cx: &mut Context<Self>) -> Div {
        let versions = a.listed().len();
        let tab = |which: DetailTab, text: &'static str, count: Option<String>| {
            let on = self.browser.detail_tab == which;
            kit::tab(
                SharedString::from(format!("browser-detail-tab-{which:?}")),
                text,
                count.map(SharedString::from),
                on,
                p.tab_discover,
                p,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.browser.detail_tab = which;
                cx.notify();
            }))
        };
        h_flex()
            .h(px(56.))
            .px(px(28.))
            .gap(px(30.))
            .border_b_1()
            .border_color(p.border)
            .child(tab(DetailTab::Overview, tr("Overview"), None))
            .child(tab(
                DetailTab::Versions,
                tr("Versions"),
                Some(versions.to_string()),
            ))
    }
}
