//! The row of filters under Discover's header, all in view: the Game, Type, Platform and Sort pills and the Installed,
//! Starred and Has updates toggles. Each one is a filter the search shows as a chip too.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::{tr, trn};

use super::finder::Choice;
use super::*;
use crate::shell::Shell;
use crate::ui::dropdown::{Choice as MenuChoice, Dropdown, Mode};
use crate::ui::filter_bar::{self, divider};
use crate::ui::scale::px;
use crate::ui::theme::Palette;

/// A menu of facets that turn on and off, each with how many addons it would show.
fn facet_dropdown(
    id: &'static str,
    trigger: Button,
    items: Vec<(Facet, bool, usize)>,
    shell: &WeakEntity<Shell>,
    p: Palette,
) -> Dropdown {
    let mut menu = Dropdown::new(id, trigger, Mode::Many, p.tab_discover, p);
    for (f, on, n) in items {
        let shell = shell.clone();
        let label = f.label();
        menu = menu.choice(
            MenuChoice::new(label, on, move |window, cx| {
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
            })
            .count(n),
        );
    }
    menu
}

fn menu_pill(id: &'static str, icon: IconName, text: String, on: bool, p: Palette) -> Button {
    filter_bar::menu_pill(id, icon, text, on, p.tab_discover, p)
}

impl Shell {
    pub(super) fn filter_row(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let typed = self.browser.typed();
        let controls = h_flex()
            .flex_wrap()
            .gap(px(8.))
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
            // The sidebar has these two while it shows.
            .when(!self.discover_side_shown(), |d| {
                d.child(self.filter_toggle(
                    Facet::State(Want::Installed),
                    IconName::CircleCheck,
                    tr("Installed"),
                    p,
                    cx,
                ))
                .child(self.filter_toggle(
                    Facet::State(Want::Starred),
                    IconName::Star,
                    tr("Starred"),
                    p,
                    cx,
                ))
            })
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
        h_flex().flex_wrap().gap_y(px(8.)).items_center().child(controls)
    }

    /// The game whose addons show, when there is another to pick.
    fn game_pill(&self, p: Palette, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let games = self.games.offered();
        if games.len() < 2 {
            return None;
        }
        let now = self.browser.game;
        let shell = cx.entity().downgrade();
        let trigger = menu_pill(
            "browser-game",
            IconName::Gamepad2,
            now.info().name.to_owned(),
            false,
            p,
        );
        let mut menu = Dropdown::new("browser-game", trigger, Mode::One, p.tab_discover, p).title(tr("Game"));
        for g in games.iter().copied() {
            let shell = shell.clone();
            menu = menu.choice(MenuChoice::new(g.info().name, g == now, move |window, cx| {
                shell.update(cx, |this, cx| this.pick_game(g, window, cx)).ok();
            }));
        }
        Some(menu)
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
        let trigger = menu_pill("browser-type", IconName::Layers, text, on, p);
        let mut menu = facet_dropdown("browser-type", trigger, items, &shell, p);
        if runs_code {
            let shell = shell.clone();
            menu = menu.line().choice(MenuChoice::new(
                tr("Hide addons that run code"),
                hide_code,
                move |_, cx| {
                    shell
                        .update(cx, |this, cx| {
                            this.browser.hide_code = !this.browser.hide_code;
                            cx.notify();
                        })
                        .ok();
                },
            ));
        }
        menu.clear(move |_, cx| {
            shell
                .update(cx, |this, cx| {
                    for c in this
                        .browser
                        .facets
                        .clone()
                        .into_iter()
                        .filter(|f| f.group() == Group::Type)
                    {
                        this.unchoose(&Choice::Facet(c), cx);
                    }
                    this.browser.hide_code = false;
                    cx.notify();
                })
                .ok();
        })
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
        let trigger = menu_pill("browser-platform", IconName::Gamepad2, text, on, p);
        facet_dropdown("browser-platform", trigger, items, &shell, p).clear(move |_, cx| {
            shell
                .update(cx, |this, cx| {
                    for c in this
                        .browser
                        .facets
                        .clone()
                        .into_iter()
                        .filter(|f| f.group() == Group::Platform)
                    {
                        this.unchoose(&Choice::Facet(c), cx);
                    }
                    cx.notify();
                })
                .ok();
        })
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
        let trigger = menu_pill(
            "browser-sort",
            IconName::ArrowUpDown,
            format!("{}: {}", tr("Sort"), sort.short()),
            false,
            p,
        );
        let mut menu =
            Dropdown::new("browser-sort", trigger, Mode::One, p.tab_discover, p).title(tr("Sort by"));
        for s in Sort::ALL.into_iter().filter(|s| searching || *s != Sort::Match) {
            let shell = shell.clone();
            menu = menu.choice(MenuChoice::new(s.label(), s == sort, move |_, cx| {
                shell.update(cx, |this, cx| this.set_sort(s, cx)).ok();
            }));
        }
        menu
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
        filter_bar::toggle(
            SharedString::from(format!("browser-toggle-{f:?}")),
            icon,
            text,
            n,
            on,
            p.tab_discover,
            p,
        )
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
