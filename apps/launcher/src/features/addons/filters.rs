use super::model::{Facet, Group, Sort, State, chosen, flip, pick};
use crate::services::library::Type;
use crate::services::library::{AddonItem, Source};
use crate::shell::Shell;
use crate::ui::dropdown::{Choice, Dropdown, Mode};
use crate::ui::filter_bar::{self, PILL_H, divider};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::manifest::Category;
use swofty_i18n::{tr, trn};

pub(super) fn matches_query(m: &AddonItem, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let man = &m.manifest;
    [
        Some(&man.name),
        Some(&man.id),
        Some(&man.author),
        man.description.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(|s| s.to_lowercase().contains(query))
}

/// A segment's label with its count, as "Updates (3)", or just the name at zero.
pub(super) fn counted(label: &str, n: usize) -> String {
    match n {
        0 => label.to_owned(),
        n => format!("{label} ({n})"),
    }
}

impl Shell {
    pub(super) fn matches_facet(&self, m: &AddonItem, f: Facet) -> bool {
        match f {
            Facet::Category(c) => m.category() == c,
            Facet::Type(t) => m.manifest.kind.iter().any(|k| Type::of(*k) == t),
            Facet::Source(s) => m.source == s,
            Facet::State(State::On) => self.addon_on(m),
            Facet::State(State::Off) => !self.addon_on(m),
            Facet::State(State::Update) => self.update_ready(m),
            Facet::State(State::Problems) => self.has_problem(m),
            Facet::Conflicts => !self.live_pairs(m).is_empty(),
        }
    }

    /// Whether the list flags `m`: a load order problem, a note from the last session, a withdrawn
    /// version, a track left out, skipped removals or an import kept separate.
    pub(super) fn has_problem(&self, m: &AddonItem) -> bool {
        let id = m.manifest.id.as_str();
        !self.problems_for(id).is_empty()
            || self.addons.status.get(id).is_some_and(|l| !l.is_empty())
            || self.withdrawn_note(m).is_some()
            || !m.left_out.is_empty()
            || self.stock_removals(m) > 0
            || self.kept_separate(m).is_some()
    }

    pub(super) fn passes(&self, m: &AddonItem, query: &str, except: Option<Group>) -> bool {
        matches_query(m, query)
            && Group::ALL.into_iter().filter(|g| Some(*g) != except).all(|g| {
                let mut chosen = self.addons.facets.iter().filter(|f| f.group() == g).peekable();
                chosen.peek().is_none() || chosen.any(|f| self.matches_facet(m, *f))
            })
    }

    /// How many listed addons pass the search and the other groups' filters and match `f`.
    fn addon_facet_count(&self, query: &str, f: Facet) -> usize {
        self.lib()
            .listed()
            .filter(|m| self.passes(m, query, Some(f.group())) && self.matches_facet(m, f))
            .count()
    }

    /// Over the list: the search field, then the filters as Discover lays them out: a pill with a menu for the
    /// categories, types and sources, the sort order, and one-click toggles for the addons' state.
    pub(super) fn toolbar(&self, query: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let accent = p.tab_library;
        let any_filter = !self.addons.facets.is_empty() || !query.is_empty();
        let vanilla = self.vanilla();
        let row = h_flex()
            .flex_wrap()
            .gap(px(8.))
            .items_center()
            .child(self.group_pill(query, Group::Category, accent, p, cx))
            .child(self.group_pill(query, Group::Type, accent, p, cx))
            .child(self.group_pill(query, Group::Source, accent, p, cx))
            .child(self.sort_pill(accent, p, cx))
            .when(!vanilla, |d| {
                let toggles: Vec<Stateful<Div>> = State::ALL
                    .into_iter()
                    .map(Facet::State)
                    .chain([Facet::Conflicts])
                    .filter_map(|f| self.state_toggle(query, f, accent, p, cx))
                    .collect();
                d.child(divider(p)).children(toggles)
            })
            .when(any_filter, |d| {
                d.child(
                    Button::new("addons-clear")
                        .ghost()
                        .h(px(PILL_H))
                        .px(px(12.))
                        .text_size(font_px(14.))
                        .text_color(p.text_muted)
                        .icon(Icon::new(IconName::X).size(px(15.)))
                        .label(tr("Clear"))
                        .tooltip(tr("Clear search and filters"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.addons.facets.clear();
                            this.addons.clear_search(cx);
                            cx.notify();
                        })),
                )
            });
        v_flex()
            .px(px(14.))
            .pt(px(14.))
            .pb(px(12.))
            .gap(px(12.))
            .flex_shrink_0()
            .child(filter_bar::search_field(
                &self.addons.search,
                self.addons.searching,
                p,
            ))
            .child(row)
    }

    /// The facets of `group` the menu offers, each with whether it is on and how many addons it would show.
    fn group_items(&self, query: &str, group: Group) -> Vec<(Facet, bool, usize)> {
        let facets: Vec<Facet> = match group {
            Group::Category => Category::ALL
                .into_iter()
                .map(|c| Facet::Category(Some(c)))
                .chain([Facet::Category(None)])
                .collect(),
            Group::Type => Type::ALL.into_iter().map(Facet::Type).collect(),
            Group::Source => Source::ALL.into_iter().map(Facet::Source).collect(),
            Group::State | Group::Conflicts => Vec::new(),
        };
        facets
            .into_iter()
            .map(|f| {
                (
                    f,
                    self.addons.facets.contains(&f),
                    self.addon_facet_count(query, f),
                )
            })
            .filter(|(_, on, n)| *on || *n > 0)
            .collect()
    }

    /// A pill naming what it narrows to, with a menu that turns each facet of `group` on or off.
    fn group_pill(
        &self,
        query: &str,
        group: Group,
        accent: Hsla,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let items = self.group_items(query, group);
        let chosen = chosen(&self.addons.facets, group);
        let (id, icon, name) = match group {
            Group::Type => ("addons-type", IconName::Layers, tr("Type")),
            Group::Source => ("addons-source", IconName::Download, tr("Source")),
            _ => ("addons-category", IconName::Shapes, tr("Category")),
        };
        let text = match chosen.as_slice() {
            [] => name.to_owned(),
            [f] => f.label().to_owned(),
            more => match group {
                Group::Type => trn(more.len(), "{count} type", "{count} types"),
                Group::Source => trn(more.len(), "{count} source", "{count} sources"),
                _ => trn(more.len(), "{count} category", "{count} categories"),
            },
        };
        let shell = cx.entity().downgrade();
        let trigger = filter_bar::menu_pill(id, icon, text, !chosen.is_empty(), accent, p);
        let mut menu = Dropdown::new(id, trigger, Mode::Many, accent, p);
        for (f, on, n) in items {
            let shell = shell.clone();
            menu = menu.choice(
                Choice::new(f.label(), on, move |_, cx| {
                    shell
                        .update(cx, |this, cx| {
                            flip(&mut this.addons.facets, f);
                            cx.notify();
                        })
                        .ok();
                })
                .count(n),
            );
        }
        menu.clear(move |_, cx| {
            shell
                .update(cx, |this, cx| {
                    pick(&mut this.addons.facets, group, None);
                    cx.notify();
                })
                .ok();
        })
    }

    fn sort_pill(&self, accent: Hsla, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let sort = self.addons.sort;
        let shell = cx.entity().downgrade();
        let trigger = filter_bar::menu_pill(
            "addons-sort",
            IconName::ArrowUpDown,
            format!("{}: {}", tr("Sort"), sort.label()),
            sort != Sort::LoadOrder,
            accent,
            p,
        );
        let mut menu = Dropdown::new("addons-sort", trigger, Mode::One, accent, p).title(tr("Sort by"));
        for s in Sort::ALL {
            let shell = shell.clone();
            menu = menu.choice(Choice::new(s.label(), s == sort, move |_, cx| {
                shell
                    .update(cx, |this, cx| {
                        this.addons.sort = s;
                        cx.notify();
                    })
                    .ok();
            }));
        }
        menu
    }

    /// One toggle for a state, or for addons with conflicts. The states are one choice at a time; Problems and
    /// Has conflicts only show while some addon has them.
    fn state_toggle(
        &self,
        query: &str,
        f: Facet,
        accent: Hsla,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let on = self.addons.facets.contains(&f);
        let n = self.addon_facet_count(query, f);
        let (icon, text) = match f {
            Facet::State(State::On) => (IconName::Power, f.label()),
            Facet::State(State::Off) => (IconName::PowerOff, f.label()),
            Facet::State(State::Update) => (IconName::CircleArrowUp, tr("Has updates")),
            Facet::State(State::Problems) if n > 0 || on => (IconName::TriangleAlert, f.label()),
            Facet::Conflicts if n > 0 || on => (IconName::Swords, f.label()),
            _ => return None,
        };
        Some(
            filter_bar::toggle(
                SharedString::from(format!("addons-toggle-{f:?}")),
                icon,
                text,
                n,
                on,
                accent,
                p,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                match f {
                    Facet::Conflicts => flip(&mut this.addons.facets, f),
                    _ => pick(&mut this.addons.facets, Group::State, (!on).then_some(f)),
                }
                cx.notify();
            })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::counted;

    #[test]
    fn a_segment_shows_its_count_only_above_zero() {
        assert_eq!(counted("Updates", 0), "Updates");
        assert_eq!(counted("Updates", 3), "Updates (3)");
    }
}
