use super::folders::key_color;
use super::model::{Facet, Group, Sort, State, chosen, flip, pick};
use crate::features::browser::shelf_glyph;
use crate::services::library::Type;
use crate::services::library::{AddonItem, Source};
use crate::shell::Shell;
use crate::ui::scale::px;
use crate::ui::side_scroll;
use crate::ui::theme::{Palette, palette};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Side, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::manifest::Category;
use swofty_core::profile::folders::Key;
use swofty_i18n::{tr, trf};

const SEARCH_H: f32 = 40.;
const CHIP_H: f32 = 32.;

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

/// What a select shows for the facets chosen in it: "All" when none, the one's name, or how many.
pub(super) fn select_label(all: &str, chosen: &[Facet]) -> String {
    match chosen {
        [] => all.to_owned(),
        [one] => one.label().to_owned(),
        many => trf!("{count} chosen", count = many.len()),
    }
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

    /// Over the list: the search with the Type, Source and Sort pills and New folder beside it, then
    /// one row of chips: the state segments and a chip for each category. `compact` leaves the pills
    /// and New folder only their icons.
    pub(super) fn toolbar(&self, query: &str, compact: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let vanilla = self.vanilla();
        let search = div().flex_1().min_w(px(220.)).max_w(px(560.)).child(
            Styled::h(Input::new(&self.addons.search).cleanable(true), px(SEARCH_H))
                .rounded(px(10.))
                .prefix(
                    Icon::new(IconName::Search)
                        .size(px(16.))
                        .text_color(p.text_placeholder)
                        .mr(px(2.)),
                ),
        );
        let top = h_flex()
            .gap(px(8.))
            .items_center()
            .child(search)
            .child(div().ml_auto().child(self.type_pill(query, compact, p, cx)))
            .child(self.source_pill(query, compact, p, cx))
            .child(self.sort_pill(compact, p, cx))
            .when(
                self.addons.panel_hidden && self.layout.content_width >= super::SPLIT_AT,
                |d| {
                    d.child(
                        Button::new("open-addon-panel")
                            .ghost()
                            .h(px(CHIP_H))
                            .icon(IconName::PanelRightClose)
                            .tooltip(tr("Show addon details"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.addons.panel_hidden = false;
                                cx.notify();
                            })),
                    )
                },
            )
            .when(!vanilla, |d| {
                d.child(
                    Button::new("new-folder")
                        .ghost()
                        .h(px(CHIP_H))
                        .rounded(px(CHIP_H / 2.))
                        .icon(IconName::FolderPlus)
                        .map(|b| match compact {
                            true => b.tooltip(tr("New folder")),
                            false => b.label(tr("New folder")),
                        })
                        .on_click(cx.listener(|this, _, window, cx| this.new_folder(window, cx))),
                )
            });
        v_flex()
            .pb(px(12.))
            .gap(px(10.))
            .flex_shrink_0()
            .child(top)
            .child(self.chip_row(query, p, cx))
    }
}

impl Shell {
    fn chip_row(&self, query: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let items: Vec<&AddonItem> = self.lib().listed().collect();
        let categories: Vec<Facet> = Category::ALL
            .into_iter()
            .map(|c| Facet::Category(Some(c)))
            .chain([Facet::Category(None)])
            .filter(|f| self.addons.facets.contains(f) || items.iter().any(|m| self.matches_facet(m, *f)))
            .collect();
        let chips: Vec<AnyElement> = categories
            .into_iter()
            .map(|f| self.category_chip(f, query, p, cx))
            .collect();
        let filtered = !self.addons.facets.is_empty() || !query.is_empty();
        let row = h_flex()
            .id("addons-chips")
            .w_full()
            .gap(px(8.))
            .items_center()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .when(!self.vanilla(), |d| {
                d.child(self.state_pills(query, p, cx)).child(
                    div()
                        .w(px(1.))
                        .h(px(20.))
                        .mx(px(4.))
                        .flex_shrink_0()
                        .bg(p.border_variant),
                )
            })
            .children(chips)
            .when(filtered, |d| {
                d.child(
                    Button::new("filters-clear")
                        .ghost()
                        .h(px(CHIP_H))
                        .rounded(px(CHIP_H / 2.))
                        .icon(IconName::X)
                        .label(tr("Clear"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.addons.facets.clear();
                            this.addons.clear_search(cx);
                            cx.notify();
                        })),
                )
            });
        side_scroll("addons-chips-more", row, &self.addons.chips, p, cx)
    }

    /// All · On · Off · Updates · Problems, one at a time, in a pill.
    fn state_pills(&self, query: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let current = chosen(&self.addons.facets, Group::State);
        let all = self.state_pill(None, tr("All"), None, current.is_empty(), p, cx);
        let rest: Vec<AnyElement> = State::ALL
            .into_iter()
            .map(|s| {
                let f = Facet::State(s);
                let count = match s {
                    State::Update => Some((self.addon_facet_count(query, f), p.accent)),
                    State::Problems => Some((self.addon_facet_count(query, f), p.warning)),
                    _ => None,
                };
                self.state_pill(Some(f), s.label(), count, current == [f], p, cx)
            })
            .collect();
        h_flex()
            .flex_shrink_0()
            .h(px(CHIP_H + 2.))
            .p(px(3.))
            .gap(px(2.))
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(p.border_variant)
            .bg(p.surface)
            .child(all)
            .children(rest)
    }

    fn state_pill(
        &self,
        f: Option<Facet>,
        label: &'static str,
        count: Option<(usize, Hsla)>,
        active: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = count.filter(|(n, _)| *n > 0);
        h_flex()
            .id(SharedString::from(format!("addons-state-{f:?}")))
            .h_full()
            .px(px(12.))
            .gap(px(6.))
            .items_center()
            .rounded_full()
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .map(|d| match active {
                true => d.bg(p.accent).text_color(p.on_accent),
                false => d
                    .text_color(p.text_muted)
                    .hover(move |s| s.bg(p.hover).text_color(p.text)),
            })
            .child(label)
            .when_some(count, |d, (n, tint)| {
                d.child(
                    div()
                        .min_w(px(18.))
                        .h(px(18.))
                        .px(px(5.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .map(|d| match active {
                            true => d.bg(p.on_accent.opacity(0.22)).text_color(p.on_accent),
                            false => d.bg(tint.opacity(0.18)).text_color(tint),
                        })
                        .child(n.to_string()),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                pick(&mut this.addons.facets, Group::State, f);
                cx.notify();
            }))
            .into_any_element()
    }

    /// A category's chip: its icon in its folder colour, its name and how many it would show.
    fn category_chip(&self, f: Facet, query: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let on = self.addons.facets.contains(&f);
        let n = self.addon_facet_count(query, f);
        let (tab, tint) = match f {
            Facet::Category(Some(c)) => (Some(Some(c)), key_color(&Key::Category(c), p)),
            _ => (Some(None), p.text_muted),
        };
        h_flex()
            .id(SharedString::from(format!("addons-chip-{f:?}")))
            .flex_shrink_0()
            .h(px(CHIP_H))
            .pl(px(10.))
            .pr(px(12.))
            .gap(px(7.))
            .items_center()
            .rounded_full()
            .border_1()
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .map(|d| match on {
                true => d
                    .bg(tint.opacity(0.16))
                    .border_color(tint.opacity(0.7))
                    .text_color(p.text),
                false => d
                    .border_color(p.border_variant)
                    .text_color(p.text_muted)
                    .hover(move |s| s.bg(p.hover).border_color(p.border).text_color(p.text)),
            })
            .child(shelf_glyph(tab, 14., tint))
            .child(f.label())
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(if on { p.text_muted } else { p.text_placeholder })
                    .child(n.to_string()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                flip(&mut this.addons.facets, f);
                cx.notify();
            }))
            .into_any_element()
    }

    fn type_pill(&self, query: &str, compact: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let options: Vec<(Facet, usize, bool)> = Type::ALL
            .into_iter()
            .map(Facet::Type)
            .chain((!self.vanilla()).then_some(Facet::Conflicts))
            .map(|f| {
                (
                    f,
                    self.addon_facet_count(query, f),
                    self.addons.facets.contains(&f),
                )
            })
            .collect();
        let current: Vec<Facet> = options.iter().filter(|o| o.2).map(|o| o.0).collect();
        let shell = cx.entity().downgrade();
        pill(
            "addons-type",
            IconName::Shapes,
            select_label(tr("Type"), &current),
            !current.is_empty(),
            compact,
            p,
        )
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let menu = menu.min_w(px(230.)).check_side(Side::Right);
            options.iter().fold(menu, |menu, &(f, n, on)| {
                let shell = shell.clone();
                let menu = match f {
                    Facet::Conflicts => menu.separator(),
                    _ => menu,
                };
                let icon = match f {
                    Facet::Type(Type::Database) => IconName::Database,
                    Facet::Type(Type::Archives) => IconName::FileArchive,
                    Facet::Type(Type::Text) => IconName::Languages,
                    Facet::Type(Type::Simplified) => IconName::Sparkles,
                    Facet::Type(Type::Files) => IconName::File,
                    Facet::Type(Type::Code) => IconName::Code,
                    _ => IconName::Swords,
                };
                menu.item(
                    menu_row(icon, f.label(), Some(n))
                        .checked(on)
                        .on_click(move |_, _, cx| {
                            shell
                                .update(cx, |this, cx| {
                                    flip(&mut this.addons.facets, f);
                                    cx.notify();
                                })
                                .ok();
                        }),
                )
            })
        })
        .into_any_element()
    }

    fn source_pill(&self, query: &str, compact: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let current = chosen(&self.addons.facets, Group::Source);
        let options: Vec<(Facet, usize, bool)> = Source::ALL
            .into_iter()
            .map(Facet::Source)
            .map(|f| (f, self.addon_facet_count(query, f), current.contains(&f)))
            .collect();
        let shell = cx.entity().downgrade();
        pill(
            "addons-source",
            IconName::HardDriveDownload,
            select_label(tr("Source"), &current),
            !current.is_empty(),
            compact,
            p,
        )
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let reset = shell.clone();
            let menu = menu.min_w(px(230.)).check_side(Side::Right).item(
                menu_row(IconName::Layers, tr("All sources"), None)
                    .checked(options.iter().all(|o| !o.2))
                    .on_click(move |_, _, cx| {
                        reset
                            .update(cx, |this, cx| {
                                pick(&mut this.addons.facets, Group::Source, None);
                                cx.notify();
                            })
                            .ok();
                    }),
            );
            options.iter().fold(menu, |menu, &(f, n, on)| {
                let shell = shell.clone();
                let icon = match f {
                    Facet::Source(Source::Builtin) => IconName::ShieldCheck,
                    Facet::Source(Source::DbEditor) => IconName::Database,
                    Facet::Source(Source::Importer) => IconName::FolderInput,
                    _ => IconName::Download,
                };
                menu.item(
                    menu_row(icon, f.label(), Some(n))
                        .checked(on)
                        .on_click(move |_, _, cx| {
                            shell
                                .update(cx, |this, cx| {
                                    pick(&mut this.addons.facets, Group::Source, Some(f));
                                    cx.notify();
                                })
                                .ok();
                        }),
                )
            })
        })
        .into_any_element()
    }

    fn sort_pill(&self, compact: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let sort = self.addons.sort;
        let shell = cx.entity().downgrade();
        pill(
            "addons-sort",
            IconName::ArrowUpDown,
            sort.label().to_owned(),
            sort != Sort::LoadOrder,
            compact,
            p,
        )
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let menu = menu.min_w(px(200.)).check_side(Side::Right);
            Sort::ALL.into_iter().fold(menu, |menu, s| {
                let shell = shell.clone();
                let icon = match s {
                    Sort::LoadOrder => IconName::ListOrdered,
                    Sort::Name => IconName::ArrowDownAZ,
                    Sort::Author => IconName::UserRound,
                    Sort::OnFirst => IconName::Power,
                };
                menu.item(
                    menu_row(icon, s.label(), None)
                        .checked(s == sort)
                        .on_click(move |_, _, cx| {
                            shell
                                .update(cx, |this, cx| {
                                    this.addons.sort = s;
                                    cx.notify();
                                })
                                .ok();
                        }),
                )
            })
        })
        .into_any_element()
    }
}

/// A dropdown that looks like a chip: rounded, an icon, its value (only as a tooltip when
/// `compact`) and a caret, tinted while it filters.
fn pill(id: &'static str, icon: IconName, label: String, active: bool, compact: bool, p: Palette) -> Button {
    Button::new(id)
        .outline()
        .h(px(CHIP_H))
        .px(px(12.))
        .rounded(px(CHIP_H / 2.))
        .icon(Icon::new(icon).size(px(14.)))
        .map(|b| match compact {
            true => b.w(px(56.)).tooltip(label),
            false => b.label(label),
        })
        .dropdown_caret(true)
        .when(active, |b| {
            b.bg(p.accent.opacity(0.14))
                .border_color(p.accent.opacity(0.6))
                .text_color(p.text)
        })
}

/// A 32 px menu row: an icon, the label and, when given, a count on the right.
fn menu_row(icon: IconName, label: &'static str, count: Option<usize>) -> PopupMenuItem {
    PopupMenuItem::element(move |_, cx| {
        let p = palette(cx);
        h_flex()
            .h(px(32.))
            .flex_1()
            .gap(px(10.))
            .items_center()
            .child(Icon::new(icon).size(px(15.)).text_color(p.text_muted))
            .child(div().flex_1().text_size(px(13.)).child(label))
            .when_some(count, |d, n| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.text_placeholder)
                        .child(n.to_string()),
                )
            })
    })
}

#[cfg(test)]
mod tests {
    use super::{counted, select_label};
    use crate::features::addons::model::Facet;
    use crate::services::library::Source;

    #[test]
    fn a_select_names_its_one_choice_or_counts_several() {
        assert_eq!(select_label("All sources", &[]), "All sources");
        assert_eq!(
            select_label("All sources", &[Facet::Source(Source::Builtin)]),
            "Built in"
        );
        assert_eq!(
            select_label(
                "All sources",
                &[Facet::Source(Source::Builtin), Facet::Source(Source::DbEditor)]
            ),
            "2 chosen"
        );
    }

    #[test]
    fn a_segment_shows_its_count_only_above_zero() {
        assert_eq!(counted("Updates", 0), "Updates");
        assert_eq!(counted("Updates", 3), "Updates (3)");
    }
}
