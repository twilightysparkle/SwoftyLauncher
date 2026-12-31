use super::model::{Tab, back_offset, row_of};
use super::panel_fit::overflows;
use super::row::experimental_labels;
use super::{DETAIL_W, SPLIT_AT};
use crate::features::browser::Browser;
use crate::services::library::{AddonItem, Changes, Source};
use crate::shell::Shell;
use crate::ui::kit::calm_button;
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::{Palette, ScrollArea, palette};
use crate::ui::{Callout, back_row, chevron, fact, label, tag};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::profile::folders::{self};
use swofty_i18n::{tr, trf, trn};

/// The lines of description the panel shows above an addon's settings before More.
const DESCRIPTION_LINES: usize = 2;

/// The value of the Source code row: a link to the addon's source, or a note that it names none.
pub(super) fn source_code(url: Option<&str>, p: Palette) -> AnyElement {
    let Some(url) = url else {
        return div()
            .text_color(p.text_muted)
            .child(tr("Not listed"))
            .into_any_element();
    };
    let target = url.to_owned();
    div()
        .id("detail-source-code")
        .cursor_pointer()
        .text_color(p.accent)
        .hover(|s| s.underline())
        .child(url.to_owned())
        .on_click(move |_, _, cx| cx.open_url(&target))
        .into_any_element()
}

impl Shell {
    /// The selected addon's panel: beside the list on wide pages, or under its row (`inline`) on narrow ones.
    /// Its settings come first; an addon without settings shows what it is and its changelog instead.
    pub(super) fn addon_detail(
        &mut self,
        id: &str,
        inline: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = match inline {
            true => self.layout.content_width - 40.,
            false => self.workspace_width(),
        };
        let settings = match self.games.side() {
            Some(_) => self.side_settings_count(id) > 0,
            None => self
                .lib()
                .addons
                .iter()
                .any(|a| a.manifest.id == id && !a.manifest.options.is_empty()),
        };
        let body = self.panel_body(id, settings, width - 56., p, cx);
        let Some(m) = self.lib().addons.iter().find(|a| a.manifest.id == id) else {
            return div().into_any_element();
        };
        let chips = self.detail_chips(m, true, true, p);
        let views = Some(h_flex().child(self.panel_views(m, p, cx)));
        let tab = self.addons.tab;
        let key = SharedString::from(format!("detail-{id}-{settings}-{tab:?}"));
        let body = div().w_full().child(body).enter(
            SharedString::from(format!("detail-body-{id}-{tab:?}")),
            Enter::Rise(6.),
        );
        if inline {
            return v_flex()
                .gap(px(14.))
                .child(
                    h_flex()
                        .gap(px(10.))
                        .items_start()
                        .child(div().flex_1().min_w_0().child(chips))
                        .child(self.panel_menu(m, p, cx)),
                )
                .children(views)
                .child(body)
                .id(key)
                .flex_shrink_0()
                .px(px(20.))
                .pt(px(14.))
                .pb(px(18.))
                .bg(p.surface)
                .border_t_1()
                .border_color(p.border_variant)
                .into_any_element();
        }
        let wide = width >= 600.;
        let head = self
            .workspace_head(m, wide, width < DETAIL_W, p, cx)
            .child(self.workspace_tabs(m, p, cx));
        let foot = self.workspace_foot(m, p, cx);
        let pad = if wide { 28. } else { 20. };
        v_flex()
            .w(px(width))
            .flex_shrink_0()
            .h_full()
            .rounded(px(12.))
            .bg(p.surface)
            .overflow_hidden()
            .child(head)
            .child(
                div().flex_1().min_h_0().child(
                    v_flex()
                        .child(body)
                        .size_full()
                        .px(px(pad))
                        .pt(px(26.))
                        .pb(px(32.))
                        .scroll_y(key),
                ),
            )
            .child(foot)
            .into_any_element()
    }

    /// What the panel scrolls: warnings and an update first, then the open view.
    fn panel_body(
        &mut self,
        id: &str,
        settings: bool,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let side = self.games.side().is_some();
        let main = match self.effective_tab(settings) {
            Tab::Settings => self.settings_view(id, width, p, cx),
            Tab::About => self.about_view(id, p, cx),
            Tab::Changelog => self.detail_changelog(id, p, cx),
            Tab::Conflicts if side => self.side_conflicts_block(id, p, cx),
            Tab::Conflicts => self.conflicts_block(id, p, cx).into_any_element(),
        };
        let Some(m) = self.lib().addons.iter().find(|a| a.manifest.id == id) else {
            return div().into_any_element();
        };
        v_flex()
            .gap(px(18.))
            .children(self.withdrawn_callout(m, cx))
            .children(self.update_callout(m, true, cx))
            .children(self.conflicts_callout(m, true, cx))
            .children(self.problem_list(id, p, cx))
            .children(self.side_core_problems(id))
            .child(main)
            .children(self.side_careers_block(id, p))
            .into_any_element()
    }

    /// The description folded to two lines, the addon's settings, then Details.
    fn settings_view(&mut self, id: &str, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let details = self.detail_details(id, true, p, cx);
        let Some(m) = self.lib().addons.iter().find(|a| a.manifest.id == id) else {
            return div().into_any_element();
        };
        let options = match self.games.side() {
            Some(_) => self.side_addon_settings(id, p, cx),
            None => self.options_panel(&m.manifest, width, p, cx).into_any_element(),
        };
        v_flex()
            .gap(px(18.))
            .children(self.description(m, Some(width), p, cx))
            .child(options)
            .children(self.friends_row(id, p, cx))
            .child(details)
            .into_any_element()
    }

    /// For an addon without settings: its description, what it changes, the Addon Browser's side, its
    /// changelog and conflicts, then Details.
    fn about_view(&mut self, id: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let changes = self.changes_of(id);
        let details = self.detail_details(id, false, p, cx);
        let Some(m) = self.lib().addons.iter().find(|a| a.manifest.id == id) else {
            return div().into_any_element();
        };
        let side = self.games.side().is_some();
        v_flex()
            .gap(px(22.))
            .child(self.detail_chips(m, true, false, p))
            .children(self.description(m, None, p, cx))
            .when(!side, |d| d.child(detail_what(m, &changes, p)))
            .children(self.registry_section(id, p, cx))
            .children(self.friends_row(id, p, cx))
            .child(details)
            .into_any_element()
    }

    /// The add-on's Friends switch, once it is known to use it.
    fn friends_row(&self, id: &str, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let on = self.addon_friends(id)?;
        let addon = id.to_owned();
        let switch = crate::ui::Toggle::new(format!("addon-friends-{id}"), on)
            .on_change(cx.listener(move |this, on: &bool, _, cx| this.set_addon_friends(&addon, *on, cx)));
        Some(
            h_flex()
                .justify_between()
                .items_center()
                .gap(px(12.))
                .child(
                    v_flex()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(font_px(13.))
                                .text_color(p.text)
                                .child(tr("Friends")),
                        )
                        .child(
                            div()
                                .text_size(font_px(12.))
                                .text_color(p.text_muted)
                                .child(tr("Lets this add-on see your friends and invite them")),
                        ),
                )
                .child(switch)
                .into_any_element(),
        )
    }

    /// The addon's description, folded to two lines with More when `fold` gives the width it wraps at.
    fn description(
        &self,
        m: &AddonItem,
        fold: Option<f32>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let text = m.manifest.description.clone().filter(|t| !t.trim().is_empty())?;
        let id = m.manifest.id.clone();
        let long = fold.is_some_and(|w| overflows(&text, w, DESCRIPTION_LINES));
        let open = self.addons.more.as_deref() == Some(id.as_str());
        let more = long.then(|| {
            div()
                .id("detail-more")
                .cursor_pointer()
                .text_size(font_px(12.))
                .text_color(p.accent)
                .hover(move |s| s.text_color(p.accent_hover))
                .child(if open { tr("Less") } else { tr("More") })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.addons.more = match this.addons.more.as_deref() == Some(id.as_str()) {
                        true => None,
                        false => Some(id.clone()),
                    };
                    cx.notify();
                }))
        });
        Some(
            v_flex()
                .gap(px(4.))
                .items_start()
                .child(
                    div()
                        .text_size(font_px(13.))
                        .line_height(line_px(20.))
                        .text_color(p.text_muted)
                        .when(long && !open, |d| d.line_clamp(DESCRIPTION_LINES).text_ellipsis())
                        .child(text),
                )
                .children(more)
                .into_any_element(),
        )
    }

    fn detail_changelog(&mut self, id: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        self.registry_changelog(id, p, cx)
            .unwrap_or_else(|| match self.browser.has(id) {
                true => tab_note(tr("Discover has no changelog for it yet"), p),
                false => tab_note(tr("Only addons from Discover show a changelog here"), p),
            })
    }

    fn registry_changelog(&mut self, id: &str, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let version = self
            .lib()
            .addons
            .iter()
            .find(|a| a.manifest.id == id && a.source != Source::Builtin)
            .map(|a| a.manifest.version.clone())?;
        self.changelog_section(id, &version, p, cx)
    }

    /// Back and the addon's name, at the top of its panel.
    pub(super) fn panel_back(&self, name: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let name = div()
            .min_w_0()
            .truncate()
            .text_color(p.text)
            .font_weight(FontWeight::MEDIUM)
            .child(name.to_owned())
            .into_any_element();
        back_row(self.page_back_button(cx), [name], p)
    }

    /// Closes the addon panel open inline in the list, and the list goes back to where it was scrolled
    /// when the panel opened or the wide side panel until the player reopens it.
    pub(crate) fn close_addon_panel(&mut self, cx: &mut Context<Self>) {
        if self.layout.content_width >= SPLIT_AT {
            self.addons.panel_hidden = true;
        }
        let Some(id) = self.navigation.open_addon.take() else {
            return;
        };
        self.addons.tab = Tab::Settings;
        self.addons.more = None;
        let opened_from = self.addons.opened_from.take();
        let a = &self.addons;
        if let Some(row) = row_of(&a.list_items, &id)
            && let Some(to) = back_offset(opened_from.as_ref(), &id, row, a.scroll.logical_scroll_top())
        {
            a.smooth.cancel();
            a.scroll.scroll_to(to);
        }
        cx.notify();
    }
}

impl Shell {
    /// "Version 1.2 is available" with Update, when the Addon Browser has a newer version.
    fn update_callout(&self, m: &AddonItem, _settings: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = m.manifest.id.clone();
        let update = self.catalog_update(&id).filter(|_| self.browser.has(&id))?;
        let working = self.browser.installing(&id);
        let changelog = (self.addons.tab != Tab::Changelog).then(|| {
            Button::new("detail-update-changes")
                .ghost()
                .tap_sm()
                .label(tr("What's new"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.addons.tab = Tab::Changelog;
                    cx.notify();
                }))
        });
        let target = id.clone();
        let actions = h_flex()
            .gap(px(8.))
            .child(
                calm_button(Button::new("detail-update"), palette(cx), cx)
                    .tap_sm()
                    .icon(IconName::CircleArrowUp)
                    .label(trf!("Update to {v}", v = update.to.version))
                    .loading(working)
                    .disabled(working || self.launching())
                    .when(self.launching(), |b| b.opacity(0.45))
                    .on_click(cx.listener(move |this, _, _, cx| Browser::install(this, &target, cx))),
            )
            .children(changelog);
        Some(
            Callout::info(trf!("You have {v}.", v = m.manifest.version))
                .icon(IconName::CircleArrowUp)
                .title(tr("Update available"))
                .actions(actions)
                .into_any_element(),
        )
    }

    /// The addon's conflicts with other addons that are on, at the top of the panel, with Show for an
    /// addon whose conflicts are a view of their own.
    fn conflicts_callout(&self, m: &AddonItem, settings: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.addons.tab == Tab::Conflicts {
            return None;
        }
        let pairs = self.live_pairs(m);
        if pairs.is_empty() {
            return None;
        }
        let id = m.manifest.id.as_str();
        let lines: Vec<String> = pairs
            .iter()
            .map(|pair| {
                let counts = super::conflicts::pair_counts(pair);
                match pair.winner == id {
                    true => trf!(
                        "Overrides {addon} on {counts}",
                        addon = self.addon_name(&pair.loser),
                        counts = counts
                    ),
                    false => trf!(
                        "Overridden by {addon} on {counts}",
                        addon = self.addon_name(&pair.winner),
                        counts = counts
                    ),
                }
            })
            .collect();
        let callout = Callout::warning(lines.join("\n")).title(trn(
            pairs.len(),
            "Conflicts with {count} addon",
            "Conflicts with {count} addons",
        ));
        let callout = match settings {
            true => callout.actions(
                h_flex().child(
                    Button::new("detail-conflicts-show")
                        .outline()
                        .tap_sm()
                        .label(tr("Show conflicts"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.addons.tab = Tab::Conflicts;
                            cx.notify();
                        })),
                ),
            ),
            false => callout,
        };
        Some(callout.into_any_element())
    }

    /// The warning at the top of the panel when the registry withdrew the installed version, with
    /// **Turn off** while it is on.
    fn withdrawn_callout(&self, m: &AddonItem, cx: &mut Context<Self>) -> Option<AnyElement> {
        let text = self.withdrawn_note(m)?;
        let callout = Callout::warning(text).title(tr("Withdrawn from Discover"));
        let switchable = m.enabled && !m.locked && !self.vanilla();
        let callout = match switchable {
            true => {
                let id = m.manifest.id.clone();
                callout.actions(
                    Button::new("detail-withdrawn-off")
                        .outline()
                        .tap_sm()
                        .icon(IconName::PowerOff)
                        .label(tr("Turn off"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_addon_enabled(&id, false, window, cx)
                        })),
                )
            }
            false => callout,
        };
        Some(callout.into_any_element())
    }
}

impl Shell {
    /// Details, folded by default: load order, folder, source, license and the rest. Under an addon's
    /// settings it also holds what the addon changes and the Addon Browser's side (`about`).
    fn detail_details(&mut self, id: &str, about: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let open = self.addons.advanced;
        let changes = (about && open).then(|| self.changes_of(id));
        let head = h_flex()
            .id("detail-details")
            .py(px(10.))
            .gap(px(6.))
            .items_center()
            .border_t_1()
            .border_color(p.border_variant)
            .cursor_pointer()
            .text_size(font_px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.text_muted)
            .hover(move |s| s.text_color(p.text))
            .child(div().flex_1().child(tr("Details")))
            .child(chevron(open, p))
            .on_click(cx.listener(|this, _, _, cx| {
                this.addons.advanced = !this.addons.advanced;
                cx.notify();
            }));
        let Some(m) = self.lib().addons.iter().find(|a| a.manifest.id == id) else {
            return v_flex().child(head);
        };
        v_flex().child(head).when(open, |d| {
            d.child(
                v_flex()
                    .gap(px(20.))
                    .pt(px(4.))
                    .when_some(changes, |d, changes| d.child(detail_what(m, &changes, p)))
                    .when(about, |d| d.children(self.registry_section(id, p, cx)))
                    .child(self.detail_facts(m, p, cx)),
            )
        })
    }

    fn detail_facts(&self, m: &AddonItem, p: Palette, cx: &mut Context<Self>) -> Div {
        let man = &m.manifest;
        let id = man.id.as_str();
        let (positions, loaded) = self.positions();
        let position = positions.get(id).copied();
        let movable = self.movable(m);
        let can_up = folders::step(&self.lib().entries, id, true).is_some();
        let can_down = folders::step(&self.lib().entries, id, false).is_some();
        let folder = self.lib().place(id).map(|k| self.lib().folders.name(&k));
        let source = match (&man.origin, m.source) {
            (Some(o), Source::Importer) => match &o.file {
                Some(f) => trf!("{label} · from {f}", label = m.source.label(), f = f),
                None => m.source.label().to_owned(),
            },
            _ => m.source.label().to_owned(),
        };
        let order_line = position.map(|i| {
            let (up, down) = (id.to_owned(), id.to_owned());
            h_flex()
                .gap(px(4.))
                .child(
                    div()
                        .flex_1()
                        .child(trf!("{i} of {loaded}", i = i, loaded = loaded)),
                )
                .when(movable, |d| {
                    d.child(
                        Button::new("detail-up")
                            .ghost()
                            .tap_xs()
                            .icon(IconName::ArrowUp)
                            .tooltip(tr("Move up"))
                            .disabled(!can_up)
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.move_step(&up, true, window, cx)),
                            ),
                    )
                    .child(
                        Button::new("detail-down")
                            .ghost()
                            .tap_xs()
                            .icon(IconName::ArrowDown)
                            .tooltip(tr("Move down"))
                            .disabled(!can_down)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.move_step(&down, false, window, cx)
                            })),
                    )
                })
        });
        let addon_id = div()
            .id("detail-id")
            .truncate()
            .text_color(p.text_muted)
            .child(man.id.clone())
            .tooltip({
                let id = man.id.clone();
                move |window, cx| Tooltip::new(id.clone()).build(window, cx)
            });
        v_flex()
            .when_some(order_line, |d, line| d.child(fact(tr("Load order"), line, p)))
            .when(!self.vanilla(), |d| {
                d.child(fact(
                    tr("Folder"),
                    folder.unwrap_or_else(|| tr("None").to_owned()),
                    p,
                ))
            })
            .child(fact(tr("Source"), source, p))
            .when(!man.experimental_features.is_empty(), |d| {
                d.child(fact(
                    tr("In game"),
                    swofty_core::diagnostics::overlay_guard::effects(man).join(", "),
                    p,
                ))
                .child(fact(tr("Experimental features"), experimental_labels(m), p))
            })
            .when_some(man.shader.as_ref(), |d, s| {
                d.child(fact(tr("Look"), s.lut.clone(), p))
            })
            .when_some(man.license.clone(), |d, l| d.child(fact(tr("License"), l, p)))
            .when_some(man.homepage.clone(), |d, h| d.child(fact(tr("Homepage"), h, p)))
            .when(m.source == Source::Installed || man.source_url().is_some(), |d| {
                d.child(fact(tr("Source code"), source_code(man.source_url(), p), p))
            })
            .child(fact(tr("Addon ID"), addon_id, p))
    }
}

/// The muted line a view shows when it has nothing for the addon.
fn tab_note(text: &str, p: Palette) -> AnyElement {
    div()
        .py(px(8.))
        .text_size(font_px(13.))
        .text_color(p.text_placeholder)
        .child(text.to_owned())
        .into_any_element()
}

fn detail_what(m: &AddonItem, changes: &Changes, p: Palette) -> Div {
    let man = &m.manifest;
    let parts = changes.parts();
    v_flex()
        .gap(px(8.))
        .child(label(tr("WHAT IT CHANGES"), p))
        .child(if parts.is_empty() {
            div()
                .text_size(font_px(13.))
                .text_color(p.text_placeholder)
                .child(if man.launcher.is_some() {
                    tr("Adds pages and tools to the launcher")
                } else {
                    tr("Nothing listed in its manifest")
                })
                .into_any_element()
        } else {
            h_flex()
                .flex_wrap()
                .gap(px(6.))
                .children(parts.into_iter().map(|t| tag(t, p).text_color(p.text)))
                .into_any_element()
        })
        .when(!changes.unreadable.is_empty(), |d| {
            d.child(div().text_size(font_px(12.)).text_color(p.warning).child(trf!(
                "Could not read {list}",
                list = changes.unreadable.join(", ")
            )))
        })
        .children(m.left_out.iter().map(|why| {
            h_flex()
                .gap(px(6.))
                .items_start()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(
                    Icon::new(IconName::TriangleAlert)
                        .size(px(14.))
                        .mt(px(2.))
                        .text_color(p.warning),
                )
                .child(div().flex_1().min_w_0().child(why.clone()))
        }))
}
