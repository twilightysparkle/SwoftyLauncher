use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::game::GameId;
use swofty_core::updates::release::current_version;
use swofty_i18n::{tr, trf, trn};

use super::Browser;
use super::Ring;
use super::sidebar::shelf_tint;
use super::{day, since};
use crate::shell::Shell;
use crate::ui::format;
use crate::ui::icon_image::backdrop;
use crate::ui::kit::{Btn, DisplayText};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{Callout, ProgressBar};

pub(super) fn detail_about(a: &Addon, mono: &SharedString, p: Palette) -> Div {
    let text = if a.description.trim().is_empty() {
        &a.summary
    } else {
        &a.description
    };
    let description = if text.trim().is_empty() {
        vec![
            div()
                .text_color(p.text.opacity(0.84))
                .child(tr("No description yet."))
                .into_any_element(),
        ]
    } else {
        crate::features::news::render_markdown(&format!("browser-{}", a.id), text, p, mono)
    };
    v_flex()
        .px(px(28.))
        .py(px(24.))
        .text_size(font_px(15.))
        .line_height(line_px(25.))
        .text_color(p.text.opacity(0.84))
        .children(description)
}

impl Shell {
    /// The hero of an addon's page: its art, name, byline and what it is, and the actions beside them, over the
    /// facts.
    pub(super) fn browser_hero(
        &self,
        listed: &Addon,
        a: &Addon,
        installed: Option<&semver::Version>,
        mono: &SharedString,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let link = |id: &'static str, label: &'static str, url: String| {
            Btn::new(id, label, p)
                .small()
                .ghost()
                .icon(IconName::ExternalLink)
                .on_click(move |_, _, cx| cx.open_url(&url))
        };
        let homepage = a
            .homepage
            .clone()
            .filter(|u| u.starts_with("https://"))
            .map(|url| link("browser-homepage", tr("Homepage"), url));
        let source_code = a
            .source_url()
            .map(str::to_owned)
            .map(|url| link("browser-source-code", tr("Source code"), url));
        let comments = Btn::new(
            "browser-detail-comments",
            format::compact(u64::from(self.browser.comments.count_for(listed))),
            p,
        )
        .height(44.)
        .icon(IconName::MessageCircle)
        .tooltip(tr("Go to the comments"))
        .on_click(cx.listener(|this, _, _, cx| {
            this.browser.comments.jump = true;
            cx.notify();
        }));
        let tint = shelf_tint(Some(a.category()), p);
        let image = a.icon.as_ref().and_then(|u| self.browser.icons.get(u)).cloned();
        let title = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(div().display(64.).line_height(line_px(62.)).child(a.name.clone()))
            .child(
                h_flex()
                    .gap(px(4.))
                    .min_w_0()
                    .pt(px(6.))
                    .child(self.byline(
                        a,
                        "browser-detail-by".into(),
                        15.,
                        Ring::flat(p.background),
                        p,
                        cx,
                    ))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(font_px(15.))
                            .text_color(p.text_muted)
                            .child(format!("· {}", a.id)),
                    ),
            )
            .child(
                div()
                    .pt(px(6.))
                    .children(self.tags(a, "browser-detail-native".into(), p)),
            )
            .when(
                self.browser.game == GameId::F1Manager24 && a.native(&current_version()),
                |d| {
                    d.child(
                        div()
                            .pt(px(6.))
                            .text_size(font_px(13.))
                            .text_color(p.text_muted)
                            .child(tr("Brings its own program code, which runs on your computer.")),
                    )
                },
            )
            .when(homepage.is_some() || source_code.is_some(), |d| {
                d.child(
                    h_flex()
                        .pt(px(6.))
                        .ml(px(-14.))
                        .gap(px(4.))
                        .children(homepage)
                        .children(source_code),
                )
            });
        let actions = v_flex()
            .w(px(260.))
            .flex_shrink_0()
            .gap(px(8.))
            .child(match self.installed_menu(listed, cx) {
                Some(menu) => menu,
                None => self
                    .offer_btn(listed, "browser-detail-offer".into(), tr("Install"), 52., p, cx)
                    .full_width()
                    .into_any_element(),
            })
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(div().flex_1().child(self.star_button(
                        listed,
                        "browser-detail-star".into(),
                        true,
                        p,
                        cx,
                    )))
                    .child(div().flex_1().flex().child(comments.full_width())),
            );
        let facts = self.browser_facts(listed, a, installed, mono, p);
        v_flex()
            .relative()
            .rounded(px(14.))
            .overflow_hidden()
            .bg(p.chrome.blend(tint.opacity(0.2)))
            .children(image.map(|image| {
                div()
                    .absolute()
                    .top(px(-60.))
                    .left(px(-60.))
                    .w_full()
                    .h(px(500.))
                    .opacity(0.35)
                    .child(img(backdrop(image)).size_full().object_fit(ObjectFit::Cover))
            }))
            .child(div().absolute().top_0().left_0().size_full().bg(linear_gradient(
                90.,
                linear_color_stop(p.chrome.opacity(0.92), 0.),
                linear_color_stop(p.chrome.opacity(0.6), 1.),
            )))
            .child(
                h_flex()
                    .relative()
                    .gap(px(26.))
                    .p(px(30.))
                    .items_center()
                    .child(
                        div()
                            .flex_shrink_0()
                            .rounded(px(24.))
                            .overflow_hidden()
                            .child(self.catalog_icon(a, 124., p)),
                    )
                    .child(title)
                    .child(actions),
            )
            .child(facts)
    }

    pub(super) fn browser_working(&self, a: &Addon, p: Palette) -> Option<Div> {
        let job = self.browser.working.get(&a.id)?;
        let pr = job.progress();
        let item = job.item();
        let also = job.also();
        Some(
            v_flex()
                .gap(px(6.))
                .p(px(12.))
                .rounded(px(8.))
                .border_1()
                .border_color(p.accent.opacity(0.4))
                .bg(p.accent.opacity(0.06))
                .child(div().text_size(font_px(13.)).child(pr.long(item.as_deref())))
                .when(!also.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .child(trf!("Also installing: {names}", names = also.join(", "))),
                    )
                })
                .child(ProgressBar::new(pr.fraction())),
        )
    }

    pub(super) fn browser_failure(
        &self,
        a: &Addon,
        installed: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Callout> {
        let error = self.browser.failed.get(&a.id)?;
        let target = a.id.clone();
        let title = if self.browser.refused.contains(&a.id) {
            tr("Missing requirements")
        } else if installed {
            tr("The update failed")
        } else {
            tr("The install failed")
        };
        let retry = Btn::new("browser-detail-retry", tr("Retry"), p)
            .small()
            .icon(IconName::RotateCw)
            .on_click(cx.listener(move |this, _, _, cx| Browser::install(this, &target, cx)));
        Some(
            Callout::error(error.clone())
                .icon(IconName::CircleAlert)
                .title(title)
                .actions(retry),
        )
    }

    pub(super) fn browser_needs(&self, listed: &Addon, installed: bool) -> Option<Callout> {
        let idle = !self.browser.working.contains_key(&listed.id)
            && !self.browser.failed.contains_key(&listed.id)
            && !installed;
        if !idle {
            return None;
        }
        match self.browser.requirements(self.browser_library(), listed)? {
            Ok(plan) if plan.also().is_empty() => None,
            Ok(plan) => {
                let names = plan
                    .also()
                    .iter()
                    .map(|s| match &s.replaces {
                        Some(old) => trf!("{name} (replaces {old})", name = s.label(), old = old),
                        None => s.label(),
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                Some(
                    Callout::info(names)
                        .icon(IconName::Package)
                        .title(tr("Also installs")),
                )
            }
            Err(e) => Some(Callout::warning(e.to_string()).title(tr("Missing requirements"))),
        }
    }

    fn browser_facts(
        &self,
        listed: &Addon,
        a: &Addon,
        installed: Option<&semver::Version>,
        mono: &SharedString,
        p: Palette,
    ) -> Div {
        let launcher = current_version();
        let offered = a.offered(&launcher).or_else(|| a.newest());
        let requirement = offered
            .and_then(|v| v.launcher.as_ref())
            .map_or_else(|| tr("Any launcher").to_owned(), |r| r.to_string());
        let fits = offered.is_some_and(|v| v.accepts(&launcher));
        let sha = offered
            .map(|v| v.sha256.chars().take(12).collect::<String>())
            .unwrap_or_default();
        let fact = |title: &'static str, value: String, color: Hsla| {
            v_flex()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(title),
                )
                .child(
                    div()
                        .display_bold(25.)
                        .text_color(color)
                        .whitespace_nowrap()
                        .child(value),
                )
        };
        h_flex()
            .relative()
            .flex_wrap()
            .justify_between()
            .gap_x(px(28.))
            .gap_y(px(14.))
            .px(px(30.))
            .py(px(18.))
            .bg(p.chrome.opacity(0.55))
            .child(fact(
                tr("Stars"),
                format::compact(self.browser.stars_of(listed)),
                p.text,
            ))
            .child(fact(
                tr("Downloads"),
                trf!(
                    "{total} · {recent} in 30 days",
                    total = format::compact(a.downloads),
                    recent = format::compact(a.downloads_30d)
                ),
                p.text,
            ))
            .child(fact(
                tr("Size"),
                offered.map(|v| format::size(v.size)).unwrap_or_default(),
                p.text,
            ))
            .child(fact(
                tr("Last updated"),
                since(&a.updated_at).unwrap_or_else(|| "–".into()),
                p.text,
            ))
            .child(fact(tr("First published"), day(&a.created_at), p.text))
            .child(fact(
                tr("Launcher"),
                requirement,
                if fits { p.text } else { p.warning },
            ))
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(font_px(13.))
                            .text_color(p.text_muted)
                            .child("SHA-256"),
                    )
                    .child(
                        div()
                            .pt(px(4.))
                            .text_size(font_px(14.))
                            .font_family(mono.clone())
                            .child(format!("{sha}…")),
                    ),
            )
            .when_some(installed, |d, v| {
                d.child(fact(tr("Installed"), format!("v{v}"), p.success))
            })
            .when(self.level_content(a), |d| {
                d.child(fact(
                    tr("Levels"),
                    crate::features::levels::used_text(self.levels_using(&a.id))
                        .unwrap_or_else(|| tr("None of your levels use it").to_owned()),
                    p.text,
                ))
            })
    }

    pub(super) fn browser_versions(
        &self,
        a: &Addon,
        installed: Option<&semver::Version>,
        loading: bool,
        mono: &SharedString,
        p: Palette,
    ) -> Div {
        let listed = a.listed();
        let count = listed.len();
        let key = format!("browser-{}", a.id);
        let rows: Vec<AnyElement> = listed
            .into_iter()
            .enumerate()
            .map(|(i, v)| self.release_row(&key, v, i == 0, installed, false, 28., mono, p))
            .collect();
        let summary = if loading {
            tr("Loading…").to_owned()
        } else {
            trn(count, "{count} version", "{count} versions")
        };
        v_flex()
            .overflow_hidden()
            .child(
                h_flex()
                    .px(px(28.))
                    .h(px(46.))
                    .items_center()
                    .child(
                        div()
                            .text_size(font_px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("Versions")),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .child(summary),
                    ),
            )
            .children(rows)
    }
}
