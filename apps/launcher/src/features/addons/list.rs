use super::SPLIT_AT;
use super::drag::{Dragged, drop_mark};
use super::folders::FOLDER_H;
use super::model::{AddonListItem, Sort, anchor, folder_above, row_of, sort_key};
use super::select::Ticks;
use crate::services::library::{AddonItem, Source};
use crate::shell::{Page, Shell};
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::{Palette, palette};
use crate::ui::{badge, label};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const STAGGER_WINDOW: Duration = Duration::from_millis(900);
use swofty_core::profile::folders::{Entry, Key};
use swofty_i18n::{tr, trf};

impl Shell {
    pub(super) fn addon_list(
        &mut self,
        query: &str,
        highlight: Option<&(String, f32)>,
        split: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !cx.has_active_drag() {
            self.addons.drop = None;
        }
        let sig = format!(
            "{query}|{:?}|{:?}|{}",
            self.addons.facets,
            self.addons.sort,
            self.lib().profile.name
        );
        let reopened = self.addons.list_drawn != Some(self.navigation.transition);
        if reopened || sig != self.addons.list_sig {
            self.addons.list_sig = sig;
            self.addons.list_gen += 1;
            self.addons.list_changed = Some(Instant::now());
        }
        self.addons.list_drawn = Some(self.navigation.transition);
        let (children, scroll_to, matched, total) = self.build_list(query, highlight, split);
        self.sync_list(children);
        if let Some(ix) = scroll_to {
            self.addons.smooth.cancel();
            self.addons.scroll_pending = false;
            // Off-screen rows have no measured height yet; address the item directly.
            self.addons.scroll.scroll_to(ListOffset {
                item_ix: ix,
                offset_in_item: px(0.),
            });
        }
        self.addons.shown = (matched, total);
        let bulk = self.bulk_bar(p, cx);
        let body = match (matched, total) {
            (0, 0) if !self.addons.list_items.is_empty() => self.list_body(highlight.cloned(), p, cx),
            (0, _) => no_matches(p, cx),
            _ => self.list_body(highlight.cloned(), p, cx),
        };
        v_flex()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.list_heading(p, cx))
            .child(body)
            .children(bulk.map(|bar| {
                div()
                    .absolute()
                    .left(px(16.))
                    .right(px(16.))
                    .bottom(px(16.))
                    .occlude()
                    .child(bar.enter("bulk-bar", Enter::RISE))
            }))
            .into_any_element()
    }

    /// An installed addon this launcher can't read: its name, why, and Remove.
    pub(super) fn broken_row(&self, i: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(u) = self.lib().broken.get(i) else {
            return div().into_any_element();
        };
        let (id, name) = (u.id.clone(), u.name.clone());
        let reason = format!(
            "{}.",
            crate::ui::format::capitalised(&trf!("it {reason}", reason = u.reason))
        );
        h_flex()
            .id(SharedString::from(format!("broken-{id}")))
            .min_h(px(54.))
            .px(px(14.))
            .py(px(8.))
            .gap(px(12.))
            .border_t_1()
            .border_color(p.border_variant)
            .child(div().w(px(14.)).flex_shrink_0())
            .child(div().w(px(18.)).flex_shrink_0())
            .child(badge(IconName::TriangleAlert, 28., p).text_color(p.warning))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .items_baseline()
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(font_px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text_muted)
                                    .truncate()
                                    .child(name.clone()),
                            )
                            .when_some(u.version.clone(), |d, v| {
                                d.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(font_px(12.))
                                        .text_color(p.text_placeholder)
                                        .child(v),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .line_height(line_px(17.))
                            .text_color(p.warning)
                            .child(reason),
                    ),
            )
            .child(
                Button::new(SharedString::from(format!("broken-remove-{id}")))
                    .ghost()
                    .tap_sm()
                    .icon(IconName::Trash)
                    .label(tr("Remove"))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.remove_addon(&id, &name, window, cx)),
                    ),
            )
            .into_any_element()
    }
}

impl Shell {
    fn build_list(
        &self,
        query: &str,
        highlight: Option<&(String, f32)>,
        split: bool,
    ) -> (Vec<AddonListItem>, Option<usize>, usize, usize) {
        let vanilla = self.vanilla();
        let filtering = !query.is_empty() || !self.addons.facets.is_empty();
        let (positions, _) = self.positions();
        let indices: HashMap<&str, usize> = self
            .lib()
            .addons
            .iter()
            .enumerate()
            .map(|(i, a)| (a.manifest.id.as_str(), i))
            .collect();
        let listed: HashMap<&str, &AddonItem> =
            self.lib().listed().map(|a| (a.manifest.id.as_str(), a)).collect();
        let total = listed.len();
        let passes = |id: &str| listed.get(id).is_some_and(|m| self.passes(m, query, None));
        let matched = listed.keys().filter(|id| passes(id)).count();
        let mut children = vec![AddonListItem::Heading];
        let mut scroll_to = None;
        let mut detailed = false;
        let mut push =
            |children: &mut Vec<AddonListItem>, id: &str, at: usize, nested: Option<(Key, usize)>| {
                let Some(&index) = indices.get(id) else {
                    return;
                };
                if highlight.is_some_and(|(h, _)| h == id) && self.addons.scroll_pending {
                    scroll_to = Some(children.len());
                }
                children.push(AddonListItem::Addon {
                    index,
                    id: id.to_owned(),
                    position: positions.get(id).copied(),
                    at,
                    nested,
                });
                if !split && !detailed && self.navigation.open_addon.as_deref() == Some(id) {
                    detailed = true;
                    children.push(AddonListItem::Detail(id.to_owned()));
                }
            };
        let sort = self.addons.sort;
        if sort != Sort::LoadOrder {
            let mut flat: Vec<(&str, usize)> = Vec::new();
            for (at, entry) in self.lib().entries.iter().enumerate() {
                match entry {
                    Entry::Addon(id) => flat.push((id, at)),
                    Entry::Folder(_, members) => flat.extend(members.iter().map(|id| (id.as_str(), at))),
                }
            }
            flat.retain(|(id, _)| passes(id));
            flat.sort_by_cached_key(|(id, _)| {
                let m = listed[id];
                sort_key(sort, &m.manifest.name, &m.manifest.author, self.addon_on(m))
            });
            for (id, at) in flat {
                push(&mut children, id, at, None);
            }
        }
        let in_order = self
            .lib()
            .entries
            .iter()
            .enumerate()
            .filter(|_| sort == Sort::LoadOrder);
        for (at, entry) in in_order {
            match entry {
                Entry::Addon(id) if passes(id) => push(&mut children, id, at, None),
                Entry::Addon(_) => {}
                Entry::Folder(key, members) => {
                    let inside: Vec<&AddonItem> = members
                        .iter()
                        .filter_map(|id| listed.get(id.as_str()).copied())
                        .collect();
                    let matching: Vec<(usize, &String)> =
                        members.iter().enumerate().filter(|(_, id)| passes(id)).collect();
                    if matching.is_empty() && (filtering || !matches!(key, Key::Own(_))) {
                        continue;
                    }
                    let open = filtering || !self.lib().folders.is_collapsed(key);
                    children.push(AddonListItem::Folder {
                        key: key.clone(),
                        at,
                        count: inside.len(),
                        on: inside.iter().filter(|m| self.addon_on(m)).count(),
                        open,
                        members: matching.iter().map(|(_, id)| (*id).clone()).collect(),
                    });
                    if open {
                        for (j, id) in matching {
                            push(&mut children, id, at, Some((key.clone(), j)));
                        }
                    }
                }
            }
        }
        if !vanilla && sort == Sort::LoadOrder {
            children.push(AddonListItem::End);
        }
        let only_builtin = listed.values().all(|m| m.source == Source::Builtin);
        if !vanilla && !filtering && only_builtin && self.lib().broken.is_empty() {
            children.push(AddonListItem::Empty);
        }
        let needle = query.trim().to_lowercase();
        let broken: Vec<usize> = (0..self.lib().broken.len())
            .filter(|&i| {
                let u = &self.lib().broken[i];
                needle.is_empty() || u.name.to_lowercase().contains(&needle) || u.id.contains(&needle)
            })
            .collect();
        if !broken.is_empty() {
            children.push(AddonListItem::BrokenHeading);
            children.extend(broken.into_iter().map(AddonListItem::Broken));
        }
        (children, scroll_to, matched, total)
    }

    fn sync_list(&mut self, children: Vec<AddonListItem>) {
        if self.addons.list_items.len() == children.len() {
            // Same rows with new contents, such as a switch or a folder's count: keep the scroll.
            for (i, (old, new)) in self.addons.list_items.iter().zip(&children).enumerate() {
                if old != new || matches!(new, AddonListItem::Detail(_)) {
                    self.addons.scroll.remeasure_items(i..i + 1);
                }
            }
            if self.addons.list_items != children {
                self.addons.list_items = children;
                self.addons.drop = None;
            }
        } else {
            let old = &self.addons.list_items;
            let top = self.addons.scroll.logical_scroll_top();
            let kept = anchor(old, &children, top.item_ix);
            let prefix = old.iter().zip(&children).take_while(|(a, b)| a == b).count();
            let suffix = old[prefix..]
                .iter()
                .rev()
                .zip(children[prefix..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            self.addons
                .scroll
                .splice(prefix..old.len() - suffix, children.len() - prefix - suffix);
            self.addons.list_items = children;
            if let Some((item_ix, exact)) = kept
                && (item_ix != top.item_ix || !exact)
            {
                self.addons.scroll.scroll_to(ListOffset {
                    item_ix,
                    offset_in_item: if exact { top.offset_in_item } else { px(0.) },
                });
            }
            self.addons.drop = None;
        }
    }

    fn list_body(
        &mut self,
        highlight: Option<(String, f32)>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let top = self.addons.scroll.logical_scroll_top().item_ix;
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, _, cx| {
                let held = e.modifiers.secondary(cx);
                if this.addons.ctrl != held {
                    this.addons.ctrl = held;
                    cx.notify();
                }
            }))
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<Dragged>, _, cx| {
                if !e.bounds.contains(&e.event.position) && this.addons.drop.take().is_some() {
                    cx.notify();
                }
            }))
            .child(
                list(
                    self.addons.scroll.clone(),
                    cx.processor(move |this, i, _, cx| {
                        let p = palette(cx);
                        let item = this.list_item(i, highlight.as_ref(), p, cx);
                        let mark = this
                            .addons
                            .drop
                            .as_ref()
                            .filter(|d| d.ix == i)
                            .map(|d| drop_mark(d.edge, d.nested, p));
                        div()
                            .w_full()
                            .relative()
                            .child(item)
                            .children(mark)
                            .when(!this.vanilla(), |d| {
                                d.on_drag_move(cx.listener(move |this, e: &DragMoveEvent<Dragged>, _, cx| {
                                    if !e.bounds.contains(&e.event.position) {
                                        return;
                                    }
                                    let frac = (e.event.position.y - e.bounds.top()) / e.bounds.size.height;
                                    let dragging = e.drag(cx).item.clone();
                                    let drop = this.drop_for(i, frac, &dragging);
                                    if drop != this.addons.drop {
                                        this.addons.drop = drop;
                                        cx.notify();
                                    }
                                }))
                                .on_drop(
                                    cx.listener(|this, d: &Dragged, window, cx| {
                                        this.apply_drop(d, window, cx)
                                    }),
                                )
                            })
                            .map(|row| {
                                let fresh = this
                                    .addons
                                    .list_changed
                                    .is_some_and(|t| t.elapsed() < STAGGER_WINDOW);
                                let opened = match (this.addons.list_items.get(i), &this.addons.folder_opened)
                                {
                                    (
                                        Some(AddonListItem::Addon {
                                            nested: Some((key, j)),
                                            ..
                                        }),
                                        Some((tag, gen_, at)),
                                    ) if *tag == key.text() && at.elapsed() < STAGGER_WINDOW => {
                                        Some((*gen_, *j))
                                    }
                                    _ => None,
                                };
                                match (fresh, opened) {
                                    (_, Some((gen_, j))) => row.enter_nth(
                                        SharedString::from(format!("addon-list-{i}-f{gen_}")),
                                        j,
                                        Enter::RISE,
                                    ),
                                    (true, None) => row.enter_nth(
                                        SharedString::from(format!(
                                            "addon-list-{i}-g{}",
                                            this.addons.list_gen
                                        )),
                                        i.saturating_sub(top),
                                        Enter::RISE,
                                    ),
                                    _ => row.into_any_element(),
                                }
                            })
                    }),
                )
                .flex_1()
                .min_h_0()
                .pb(px(if self.addons.selection.is_empty() { 6. } else { 76. })),
            )
            .children(match self.inline_back(p, cx) {
                Some(back) => Some(back.into_any_element()),
                None => self.folder_heading(p, cx).map(IntoElement::into_any_element),
            })
            .child(self.addons.smooth.overlay(&self.addons.scroll, cx))
            .into_any_element()
    }

    /// The heading of the folder being scrolled through, kept at the top of the list until the next item after its
    /// rows pushes it away.
    fn folder_heading(&self, p: Palette, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if cx.has_active_drag() {
            return None;
        }
        let scroll = &self.addons.scroll;
        let top = scroll.logical_scroll_top();
        let items = &self.addons.list_items;
        let at = folder_above(items, top.item_ix, top.offset_in_item > px(0.))?;
        let AddonListItem::Folder {
            key,
            count,
            on,
            open,
            members,
            ..
        } = &items[at]
        else {
            return None;
        };
        let next = items[at + 1..]
            .iter()
            .position(|item| !item.inside())
            .and_then(|n| scroll.bounds_for_item(at + 1 + n))
            .map(|b| b.top() - scroll.viewport_bounds().top() - px(FOLDER_H));
        let row = self.folder_row(key, *count, *on, *open, members, p, cx);
        Some(
            div()
                .id("addon-list-folder-heading")
                .absolute()
                .top(next.map_or(px(0.), |y| y.min(px(0.)).max(-px(FOLDER_H))))
                .left_0()
                .right_0()
                .block_mouse_except_scroll()
                .child(row),
        )
    }

    /// Back and the addon's name over the top of the list, while the panel open inline
    /// has its row scrolled away above.
    fn inline_back(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        if self.layout.content_width >= SPLIT_AT {
            return None;
        }
        let id = self.navigation.open_addon.as_deref()?;
        let row = row_of(&self.addons.list_items, id)?;
        if self.addons.scroll.logical_scroll_top().item_ix <= row {
            return None;
        }
        let m = self.lib().addons.iter().find(|a| a.manifest.id == id)?;
        Some(
            self.panel_back(&m.manifest.name, p, cx)
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .px(px(14.))
                .py(px(8.))
                .bg(p.surface)
                .border_b_1()
                .border_color(p.border)
                .occlude(),
        )
    }

    fn list_item(
        &mut self,
        i: usize,
        highlight: Option<&(String, f32)>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = self;
        match this.addons.list_items.get(i).cloned() {
            Some(AddonListItem::Heading) => div().h(px(0.)).into_any_element(),
            Some(AddonListItem::Folder {
                key,
                count,
                on,
                open,
                members,
                ..
            }) => this.folder_row(&key, count, on, open, &members, p, cx),
            Some(AddonListItem::Addon {
                index,
                position,
                nested,
                ..
            }) => {
                let m = &this.lib().addons[index];
                let fade = highlight
                    .as_ref()
                    .filter(|(id, _)| *id == m.manifest.id)
                    .map(|(_, k)| *k);
                let row = this.list_row(m, position, nested.is_some(), fade, p, cx);
                match nested {
                    Some((key @ Key::Pack(_), _)) => div()
                        .id(SharedString::from(format!("in-{}", key.text())))
                        .child(row)
                        .into_any_element(),
                    _ => row,
                }
            }
            Some(AddonListItem::Detail(id)) => this.addon_detail(&id, true, p, cx),
            Some(AddonListItem::End) => div()
                .h(px(30.))
                .px(px(12.))
                .flex()
                .items_center()
                .text_size(font_px(12.))
                .text_color(p.text_placeholder)
                .when(cx.has_active_drag(), |d| {
                    d.child(tr("Drop here to move to the end"))
                })
                .into_any_element(),
            Some(AddonListItem::Empty) => {
                let game = this.games.side().map(|s| s.def.info.name);
                no_addons(game, p, cx)
            }
            Some(AddonListItem::BrokenHeading) => v_flex()
                .px(px(12.))
                .pt(px(14.))
                .pb(px(6.))
                .child(label(tr("CAN'T BE USED"), p))
                .into_any_element(),
            Some(AddonListItem::Broken(i)) => this.broken_row(i, p, cx),
            None => div().into_any_element(),
        }
    }
}

/// What the list says under Built In while no other addon is installed; `game` names a game that keeps its addons
/// in its own store.
fn no_addons(game: Option<&str>, p: Palette, cx: &mut Context<Shell>) -> AnyElement {
    let body = match game {
        Some(game) => trf!(
            "Find addons for {game} in Discover, drop an addon's zip or folder on the launcher, or choose one with Install addon. They come on and load with the Swofty Core when you press Play.",
            game = game
        ),
        None => tr(
            "Find seasons, tracks, cars and tools in Discover, or install an addon you downloaded with Install from computer.",
        )
        .to_owned(),
    };
    v_flex()
        .items_center()
        .gap(px(8.))
        .py(px(48.))
        .border_t_1()
        .border_color(p.border_variant)
        .child(badge(IconName::Package, 40., p))
        .child(
            div()
                .pt(px(4.))
                .text_size(font_px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(tr("No addons yet")),
        )
        .child(
            div()
                .max_w(px(380.))
                .text_center()
                .text_size(font_px(13.))
                .line_height(line_px(19.))
                .text_color(p.text_muted)
                .child(body),
        )
        .child(
            Button::new("empty-discover")
                .primary()
                .flex_shrink_0()
                .icon(IconName::Compass)
                .label(tr("Open Discover"))
                .on_click(cx.listener(|this, _, _, cx| this.open_page(Page::Browser, cx))),
        )
        .into_any_element()
}

fn no_matches(p: Palette, cx: &mut Context<Shell>) -> AnyElement {
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .py(px(40.))
        .rounded(px(8.))
        .border_1()
        .border_color(p.border_variant)
        .child(badge(IconName::Search, 36., p))
        .child(
            div()
                .pt(px(4.))
                .text_size(font_px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(tr("No addons match")),
        )
        .child(
            div()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(tr("Try another search, or clear the filters to see every addon.")),
        )
        .child(
            Button::new("empty-clear")
                .outline()
                .tap_sm()
                .mt(px(4.))
                .label(tr("Clear filters"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.addons.facets.clear();
                    this.addons.clear_search(cx);
                    cx.notify();
                })),
        )
        .into_any_element()
}

/// The tick box of a row, a folder or the whole list: 16 px, rounded, filled with the accent
/// when anything it stands for is ticked.
pub(super) fn tick_box(ticks: Ticks, p: Palette) -> Div {
    let mark = match ticks {
        Ticks::None => None,
        Ticks::Some => Some(IconName::Minus),
        Ticks::All => Some(IconName::Check),
    };
    div()
        .size(px(16.))
        .flex_shrink_0()
        .rounded(px(4.))
        .border_1()
        .flex()
        .items_center()
        .justify_center()
        .map(|d| match mark {
            Some(icon) => d
                .bg(p.accent)
                .border_color(p.accent)
                .child(Icon::new(icon).size(px(12.)).text_color(p.on_accent)),
            None => d
                .border_color(p.text_placeholder)
                .hover(move |s| s.border_color(p.accent)),
        })
}
