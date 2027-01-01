//! The Creators list, and the creators a search finds.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::catalog::publishers::Creator;
use swofty_core::catalog::search::Query;
use swofty_core::catalog::{Publisher, PublisherKind};
use swofty_i18n::{tr, trf, trn};

use super::{CREATOR_W, CREATORS_FOUND, View, joined, stats_line, text_link};
use crate::features::browser::*;
use crate::shell::Shell;
use crate::ui::format;
use crate::ui::kit::{Btn, DisplayText};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;

impl Shell {
    /// A publisher's picture and name in a row of them, opening their page.
    pub(super) fn publisher_tile(
        &self,
        key: String,
        who: &Publisher,
        title: Div,
        detail: Option<Div>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let target = who.id.clone();
        h_flex()
            .id(SharedString::from(key))
            .w(px(CREATOR_W - 24.))
            .flex_shrink_0()
            .p(px(12.))
            .gap(px(12.))
            .rounded(px(12.))
            .bg(p.surface)
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .child(self.publisher_avatar(&who.id, &who.name, who.avatar.as_deref(), 40., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .text_size(font_px(14.))
                    .child(title)
                    .children(detail),
            )
            .child(
                Icon::new(IconName::ChevronRight)
                    .size(px(14.))
                    .text_color(p.text_placeholder),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.browse(View::Author(target.clone()), cx)))
            .into_any_element()
    }

    pub(super) fn creator_chip(
        &self,
        c: &Creator,
        query: &Query,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let marks: Vec<(std::ops::Range<usize>, HighlightStyle)> = query
            .marks(&c.name)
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
        let who = Publisher {
            id: c.id.clone(),
            name: c.name.clone(),
            avatar: c.avatar.clone(),
            kind: c.kind,
        };
        let name = div()
            .font_weight(FontWeight::SEMIBOLD)
            .truncate()
            .child(StyledText::new(c.name.clone()).with_highlights(marks));
        let group = (c.kind == PublisherKind::Group).then(|| {
            div()
                .text_size(font_px(13.5))
                .text_color(p.text_muted)
                .truncate()
                .child(group_line(c.members.len()))
        });
        let detail =
            v_flex()
                .gap(px(3.))
                .children(group)
                .child(stats_line(c.addons, c.downloads, c.stars, p));
        self.publisher_tile(format!("browser-found-{}", c.id), &who, name, Some(detail), p, cx)
    }

    /// The creators whose names match the search, to show above the addons.
    pub(in crate::features::browser) fn creators_found(
        &self,
        query: &Query,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if query.is_empty() {
            return None;
        }
        let mut found: Vec<(Creator, u32)> = self
            .browser
            .all_creators()
            .into_iter()
            .filter_map(|c| query.score_name(&c.name).map(|s| (c, s)))
            .collect();
        if found.is_empty() {
            return None;
        }
        found.sort_by(|(a, sa), (b, sb)| sb.cmp(sa).then_with(|| b.downloads.cmp(&a.downloads)));
        let total = found.len();
        let chips: Vec<AnyElement> = found
            .iter()
            .take(CREATORS_FOUND)
            .map(|(c, _)| self.creator_chip(c, query, p, cx))
            .collect();
        let more = (total > CREATORS_FOUND).then(|| {
            text_link(
                "browser-found-all".into(),
                trf!("All {count} creators", count = total),
                p,
            )
            .on_click(cx.listener(|this, _, _, cx| this.browse_creators(cx)))
        });
        Some(
            v_flex()
                .flex_shrink_0()
                .gap(px(10.))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .child(div().display_bold(28.).child(tr("Creators")))
                        .child(
                            div()
                                .text_size(font_px(11.))
                                .text_color(p.text_placeholder)
                                .child(total.to_string()),
                        )
                        .child(div().flex_1())
                        .children(more),
                )
                .child(h_flex().flex_wrap().gap(px(GAP)).children(chips))
                .child(div().pt(px(6.)).display_bold(28.).child(tr("Addons"))),
        )
    }

    pub(super) fn creator_card(
        &self,
        c: &Creator,
        rank: usize,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let target = c.id.clone();
        let bio = c
            .bio
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .to_owned();
        let figure = |n: String, title: &'static str| {
            v_flex()
                .gap(px(1.))
                .child(div().display_bold(24.).child(n))
                .child(
                    div()
                        .text_size(font_px(13.))
                        .text_color(p.text_placeholder)
                        .child(title),
                )
        };
        v_flex()
            .id(SharedString::from(format!("browser-creator-{}", c.id)))
            .w(px(width))
            .flex_none()
            .p(px(18.))
            .gap(px(12.))
            .rounded(px(12.))
            .bg(p.surface)
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .on_click(cx.listener(move |this, _, _, cx| this.browse(View::Author(target.clone()), cx)))
            .child(
                h_flex()
                    .gap(px(13.))
                    .items_center()
                    .child(self.publisher_avatar(&c.id, &c.name, c.avatar.as_deref(), 58., p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(div().display(26.).truncate().child(c.name.clone()))
                            .child(
                                div()
                                    .text_size(font_px(13.5))
                                    .text_color(p.text_placeholder)
                                    .truncate()
                                    .child(standing(c)),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .self_start()
                            .display(28.)
                            .text_color(if rank <= 3 {
                                p.tab_discover
                            } else {
                                p.text_placeholder
                            })
                            .child(rank.to_string()),
                    ),
            )
            .child(
                div()
                    .h(px(42.))
                    .text_size(font_px(14.))
                    .line_height(line_px(21.))
                    .text_color(if bio.is_empty() {
                        p.text_placeholder
                    } else {
                        p.text_muted
                    })
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(if bio.is_empty() {
                        tr("No bio yet.").to_owned()
                    } else {
                        bio
                    }),
            )
            .child(div().flex_1())
            .child(
                h_flex()
                    .pt(px(14.))
                    .border_t_1()
                    .border_color(p.border)
                    .justify_between()
                    .child(figure(format::compact(c.downloads), tr("downloads")))
                    .child(figure(format::compact(c.downloads_30d), tr("month")))
                    .child(figure(format::compact(c.stars), tr("stars")))
                    .child(figure(c.addons.to_string(), tr("addons"))),
            )
            .into_any_element()
    }

    pub(in crate::features::browser) fn creators_page(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let creators = self.browser.all_creators();
        let width = self.layout.content_width;
        let columns = ((width + GAP) / (CREATOR_W + GAP)).floor().max(1.) as usize;
        let card_w = ((width - GAP * (columns - 1) as f32) / columns as f32).floor() - 1.;
        let rows: Vec<AnyElement> = creators
            .iter()
            .enumerate()
            .collect::<Vec<_>>()
            .chunks(columns)
            .map(|chunk| {
                h_flex()
                    .flex_shrink_0()
                    .items_stretch()
                    .gap(px(GAP))
                    .children(
                        chunk
                            .iter()
                            .map(|(i, c)| self.creator_card(c, i + 1, card_w, p, cx)),
                    )
                    .into_any_element()
            })
            .collect();
        let empty = creators.is_empty().then(|| {
            div()
                .text_size(font_px(13.))
                .text_color(p.text_placeholder)
                .child(tr("No creators to show yet."))
        });
        let body = v_flex()
            .id("browser-creators-page")
            .px(px(GUTTER))
            .pt(px(4.))
            .pb(px(24.))
            .gap(px(GAP))
            .child(
                h_flex()
                    .pb(px(6.))
                    .gap(px(16.))
                    .items_end()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(div().display(54.).child(tr("Creators")))
                            .child(div().text_size(font_px(15.)).text_color(p.text_muted).child(trn(
                                creators.len(),
                                "{count} creator publishing to the registry, most downloaded first",
                                "{count} creators publishing to the registry, most downloaded first",
                            ))),
                    )
                    .child(
                        Btn::new("browser-activity", tr("Activity"), p)
                            .icon(IconName::Activity)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.browser.activity_open = !this.browser.activity_open;
                                cx.notify();
                            })),
                    ),
            )
            .children(rows)
            .children(empty);
        self.scroll_area(body, cx).into_any_element()
    }
}

/// A group as the creators list names it. The catalog alone doesn't say who is in one.
fn group_line(members: usize) -> String {
    match members {
        0 => tr("Publisher").to_owned(),
        n => trn(n, "Publisher, {count} member", "Publisher, {count} members"),
    }
}

/// The muted line under a creator's name.
fn standing(c: &Creator) -> String {
    match c.kind {
        PublisherKind::Group => group_line(c.members.len()),
        PublisherKind::Person => joined(&c.joined).unwrap_or_else(|| tr("Publisher").to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use swofty_core::catalog::publishers::Creator;

    use super::standing;

    #[test]
    fn a_group_says_how_many_are_in_it() {
        let creator = |json: serde_json::Value| -> Creator { serde_json::from_value(json).unwrap() };
        let group = |members: serde_json::Value| {
            creator(serde_json::json!({"id": "group:1", "kind": "group", "members": members}))
        };
        assert_eq!(
            standing(&group(serde_json::json!([{"id": "1"}]))),
            "Publisher, 1 member"
        );
        assert_eq!(
            standing(&group(serde_json::json!([{"id": "1"}, {"id": "2"}]))),
            "Publisher, 2 members"
        );
        assert_eq!(standing(&group(serde_json::json!(null))), "Publisher");
        let person = creator(serde_json::json!({"id": "9", "joined": "2026-01-01"}));
        assert_eq!(standing(&person), "Joined January 2026");
    }
}
