//! The row of filters under Discover's header, all in view: the Game, Type, Platform and Sort pills and the Installed,
//! Starred and Has updates toggles. Each one is a filter the search shows as a chip too.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::{tr, trn};

use super::finder::Choice;
use super::*;
use crate::shell::Shell;
use crate::ui::scale::{Hit, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;

const PILL_H: f32 = 28.;

fn divider(p: Palette) -> Div {
    div().flex_shrink_0().w(px(1.)).h(px(16.)).mx(px(4.)).bg(p.border)
}

/// A pill that opens a menu: its label, tinted while it narrows the addons.
fn menu_pill(id: &'static str, icon: IconName, text: String, on: bool, p: Palette) -> Button {
    Button::new(id)
        .outline()
        .tap_sm()
        .h(px(PILL_H))
        .px(px(10.))
        .rounded(px(PILL_H / 2.))
        .text_size(px(12.5))
        .font_weight(FontWeight::NORMAL)
        .map(|b| {
            if on {
                b.border_color(p.accent.opacity(0.6))
                    .bg(p.accent.opacity(0.14))
                    .text_color(p.text)
            } else {
                b.border_color(p.border).text_color(p.text_muted)
            }
        })
        .icon(Icon::new(icon).size(px(13.)))
        .label(text)
        .dropdown_caret(true)
}

impl Shell {
    pub(super) fn filter_row(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let typed = self.browser.typed();
        let controls = h_flex()
            .gap(px(6.))
            .flex_shrink_0()
            .items_center()
            .children(self.game_pill(p, cx))
            .when(typed, |d| {
                d.child(self.discover_type_pill(p, cx))
                    .when(self.browser.has_platforms(), |d| {
                        d.child(self.platform_pill(p, cx))
                    })
            })
            .child(self.discover_sort_pill(p, cx))
            .child(divider(p))
            .child(self.filter_toggle(
                Facet::State(Want::Installed),
                IconName::CircleCheck,
                tr("Installed"),
                p,
                cx,
            ))
            .child(self.filter_toggle(Facet::State(Want::Starred), IconName::Star, tr("Starred"), p, cx))
            .child(self.filter_toggle(
                Facet::State(Want::Update),
                IconName::CircleArrowUp,
                tr("Has updates"),
                p,
                cx,
            ))
            .when(self.coop_shown(), |d| {
                d.child(self.filter_toggle(Facet::Coop, IconName::Handshake, tr("Co-op"), p, cx))
            });
        h_flex()
            .px(px(GUTTER))
            .pt(px(6.))
            .pb(px(12.))
            .flex_shrink_0()
            .items_center()
            .child(controls)
    }

    /// The game whose addons show, when there is another to pick.
    fn game_pill(&self, p: Palette, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let games = self.games.offered();
        if games.len() < 2 {
            return None;
        }
        let now = self.browser.game;
        let shell = cx.entity().downgrade();
        Some(
            menu_pill(
                "browser-game",
                IconName::Gamepad2,
                now.info().name.to_owned(),
                false,
                p,
            )
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                for g in games.iter().copied() {
                    let shell = shell.clone();
                    menu = menu.item(PopupMenuItem::new(g.info().name).checked(g == now).on_click(
                        move |_, window, cx| {
                            shell.update(cx, |this, cx| this.pick_game(g, window, cx)).ok();
                        },
                    ));
                }
                menu
            }),
        )
    }

    /// Each of `facets`, whether it is on and how many addons it would show, for a pill's menu.
    fn facet_menu(&self, facets: Vec<Facet>) -> Vec<(Facet, bool, usize)> {
        facets
            .into_iter()
            .map(|f| {
                let on = self.browser.facets.contains(&f);
                let n = self.facet_count(&f);
                (f, on, n)
            })
            .collect()
    }

    fn discover_type_pill(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let types = self
            .browser
            .grid_cache
            .as_ref()
            .map(|c| c.types.clone())
            .unwrap_or_default();
        let items = self.facet_menu(types);
        let chosen: Vec<&(Facet, bool, usize)> = items.iter().filter(|(_, on, _)| *on).collect();
        let hide_code = self.browser.hide_code;
        let runs_code = self.browser.runs_code();
        let text = match (chosen.as_slice(), hide_code) {
            ([], false) => tr("Type").to_owned(),
            ([(f, _, _)], false) => f.label(),
            ([], true) => tr("No code").to_owned(),
            (more, _) => trn(
                more.len() + usize::from(hide_code),
                "{count} type",
                "{count} types",
            ),
        };
        let on = !chosen.is_empty() || hide_code;
        let shell = cx.entity().downgrade();
        menu_pill("browser-type", IconName::Layers, text, on, p).dropdown_menu_with_anchor(
            Anchor::TopRight,
            move |mut menu, _, _| {
                for (f, on, n) in items.iter().cloned() {
                    let shell = shell.clone();
                    let label = format!("{} · {n}", f.label());
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(on)
                            .on_click(move |_, window, cx| {
                                shell
                                    .update(cx, |this, cx| {
                                        let c = Choice::Facet(f.clone());
                                        if on {
                                            this.unchoose(&c, cx)
                                        } else {
                                            this.choose(c, window, cx)
                                        }
                                    })
                                    .ok();
                            }),
                    );
                }
                if !runs_code {
                    return menu;
                }
                let shell = shell.clone();
                menu.separator().item(
                    PopupMenuItem::new(tr("Hide addons that run code"))
                        .checked(hide_code)
                        .on_click(move |_, _, cx| {
                            shell
                                .update(cx, |this, cx| {
                                    this.browser.hide_code = !this.browser.hide_code;
                                    cx.notify();
                                })
                                .ok();
                        }),
                )
            },
        )
    }

    fn platform_pill(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let items = self.facet_menu(
            Where::offered(self.browser.game)
                .into_iter()
                .map(Facet::Platform)
                .collect(),
        );
        let chosen: Vec<&(Facet, bool, usize)> = items.iter().filter(|(_, on, _)| *on).collect();
        let text = match chosen.as_slice() {
            [] => tr("Platform").to_owned(),
            [(f, _, _)] => f.label(),
            more => trn(more.len(), "{count} platform", "{count} platforms"),
        };
        let on = !chosen.is_empty();
        let shell = cx.entity().downgrade();
        menu_pill("browser-platform", IconName::Gamepad2, text, on, p).dropdown_menu_with_anchor(
            Anchor::TopRight,
            move |mut menu, _, _| {
                for (f, on, n) in items.iter().cloned() {
                    let shell = shell.clone();
                    let label = format!("{} · {n}", f.label());
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(on)
                            .on_click(move |_, window, cx| {
                                shell
                                    .update(cx, |this, cx| {
                                        let c = Choice::Facet(f.clone());
                                        if on {
                                            this.unchoose(&c, cx)
                                        } else {
                                            this.choose(c, window, cx)
                                        }
                                    })
                                    .ok();
                            }),
                    );
                }
                menu
            },
        )
    }

    fn discover_sort_pill(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let query = self
            .browser
            .grid_cache
            .as_ref()
            .map(|c| c.query.clone())
            .unwrap_or_default();
        let searching = !query.is_empty();
        let sort = self.sort_now(&query);
        let shell = cx.entity().downgrade();
        menu_pill(
            "browser-sort",
            IconName::ArrowUpDown,
            sort.short().to_owned(),
            false,
            p,
        )
        .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
            for s in Sort::ALL.into_iter().filter(|s| searching || *s != Sort::Match) {
                let shell = shell.clone();
                menu = menu.item(PopupMenuItem::new(s.label()).checked(s == sort).on_click(
                    move |_, _, cx| {
                        shell.update(cx, |this, cx| this.set_sort(s, cx)).ok();
                    },
                ));
            }
            menu
        })
    }

    /// A toggle for one facet, tinted while on, with how many addons it would show.
    fn filter_toggle(
        &self,
        f: Facet,
        icon: IconName,
        text: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = self.browser.facets.contains(&f);
        let n = self
            .browser
            .grid_cache
            .as_ref()
            .map(|_| self.facet_count(&f))
            .unwrap_or(0);
        let tint = p.success;
        h_flex()
            .id(SharedString::from(format!("browser-toggle-{f:?}")))
            .h(px(PILL_H))
            .px(px(10.))
            .gap(px(6.))
            .flex_shrink_0()
            .items_center()
            .rounded(px(PILL_H / 2.))
            .border_1()
            .cursor_pointer()
            .text_size(px(12.5))
            .map(|d| {
                if on {
                    d.bg(tint.opacity(0.14))
                        .border_color(tint.opacity(0.55))
                        .text_color(p.text)
                } else {
                    d.border_color(p.border)
                        .text_color(p.text_muted)
                        .hover(move |s| s.bg(p.hover).text_color(p.text))
                }
            })
            .child(
                Icon::new(if on { IconName::Check } else { icon })
                    .size(px(13.))
                    .text_color(if on { tint } else { p.text_placeholder }),
            )
            .child(text)
            .when(n > 0, |d| {
                d.child(
                    div()
                        .text_size(px(11.))
                        .text_color(p.text_placeholder)
                        .child(n.to_string()),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                let c = Choice::Facet(f.clone());
                if on {
                    this.unchoose(&c, cx)
                } else {
                    this.choose(c, window, cx)
                }
            }))
    }
}
