use super::filters::counted;
use super::model::Tab;
use super::needs::NeedKind;
use super::panel_fit::{panel_pick, readable_req};
use super::row::fallback_icon;
use super::{AddonsPage, SPLIT_AT};
use crate::features::browser::View;
use crate::services::library::{AddonItem, Source, Type};
use crate::shell::Shell;
use crate::ui::scale::{Hit, px};
use crate::ui::theme::Palette;
use crate::ui::{Segmented, addon_icon, logo};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::manifest::{AddonManifest, Category};
use swofty_core::profile::VANILLA;
use swofty_i18n::{tr, trf};

/// A small fact about an addon under its name, tinted when it needs attention or is good news.
fn chip(icon: Option<IconName>, text: impl Into<SharedString>, tint: Option<Hsla>, p: Palette) -> Div {
    h_flex()
        .h(px(22.))
        .px(px(7.))
        .gap(px(4.))
        .flex_shrink_0()
        .rounded(px(4.))
        .text_size(px(11.5))
        .whitespace_nowrap()
        .map(|d| match tint {
            Some(c) => d.bg(c.opacity(0.12)).text_color(c),
            None => d.bg(p.hover).text_color(p.text_muted),
        })
        .children(icon.map(|i| Icon::new(i).size(px(11.))))
        .child(text.into())
}

impl Shell {
    /// The top of the side panel: icon, name, version and author, the switch and the menu.
    pub(super) fn detail_hero(&self, m: &AddonItem, p: Palette, cx: &mut Context<Self>) -> Div {
        let man = &m.manifest;
        let icon = match &m.icon {
            _ if man.is_builtin() => logo(48.),
            Some(icon) => addon_icon(icon, 48., p),
            None => fallback_icon(m, 48., p),
        };
        let owner = self
            .browser
            .find(&man.id)
            .and_then(|a| a.owner())
            .map(|o| (o.id.clone(), o.name.clone()));
        let author: Option<AnyElement> = match owner {
            Some((owner, name)) => {
                let from = man.id.clone();
                Some(
                    div()
                        .id("detail-author")
                        .min_w_0()
                        .truncate()
                        .cursor_pointer()
                        .text_color(p.accent)
                        .hover(move |s| s.text_color(p.accent_hover).underline())
                        .child(name)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.browse_from_addons(&from, View::Author(owner.clone()), cx)
                        }))
                        .into_any_element(),
                )
            }
            None => match man.author.trim() {
                "" | "Unknown" => None,
                a => Some(div().min_w_0().truncate().child(a.to_owned()).into_any_element()),
            },
        };
        h_flex()
            .gap(px(12.))
            .items_center()
            .child(div().flex_shrink_0().child(icon))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .min_w_0()
                            .line_clamp(2)
                            .text_size(px(16.))
                            .line_height(px(21.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(man.name.clone()),
                    )
                    .child(
                        h_flex()
                            .gap(px(4.))
                            .min_w_0()
                            .text_size(px(13.))
                            .text_color(p.text_muted)
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(p.text_placeholder)
                                    .child(man.version.to_string()),
                            )
                            .when_some(author, |d, a| {
                                d.child(div().flex_shrink_0().text_color(p.text_placeholder).child("·"))
                                    .child(div().flex_shrink_0().child(tr("by")))
                                    .child(a)
                            }),
                    ),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap(px(4.))
                    .items_center()
                    .child(self.panel_switch(m, p, cx))
                    .child(self.panel_menu(m, p, cx))
                    .child(
                        Button::new("close-addon-panel")
                            .ghost()
                            .tap_xs()
                            .icon(IconName::X)
                            .tooltip(tr("Close addon details"))
                            .on_click(cx.listener(|this, _, _, cx| this.close_addon_panel(cx))),
                    ),
            )
    }

    /// On a wide page the side panel always shows an addon: the one open, else the one last picked,
    /// else SwoftyMod, else the first the search and filters show.
    pub(super) fn keep_panel_addon(&mut self, query: &str) {
        if self.addons.panel_hidden || self.layout.content_width < SPLIT_AT {
            return;
        }
        let shown: Vec<&str> = self
            .lib()
            .listed()
            .filter(|a| self.passes(a, query, None))
            .map(|a| a.manifest.id.as_str())
            .collect();
        let open = self.navigation.open_addon.as_deref();
        let pick = panel_pick(open, self.addons.picked.as_deref(), &shown).map(str::to_owned);
        if pick != self.navigation.open_addon {
            self.addons.tab = Tab::Settings;
            self.navigation.open_addon = pick.clone();
        }
        if pick.is_some() {
            self.addons.picked = pick;
        }
    }

    /// The addon's On/Off switch, a lock for one that is always on, or Open in Shaders for a shader pack.
    fn panel_switch(&self, m: &AddonItem, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let man = &m.manifest;
        let id = man.id.clone();
        if man.is_shader_only() {
            return Button::new("detail-shaders")
                .ghost()
                .tap_sm()
                .icon(IconName::Palette)
                .tooltip(tr("Open in Shaders"))
                .on_click(cx.listener(move |this, _, _, cx| this.open_shaders_for(&id, cx)))
                .into_any_element();
        }
        if m.locked {
            return h_flex()
                .gap(px(5.))
                .mr(px(4.))
                .text_size(px(12.))
                .text_color(p.text_placeholder)
                .whitespace_nowrap()
                .child(Icon::new(IconName::Lock).size(px(12.)))
                .child(match self.vanilla() {
                    true => trf!("Off in {vanilla}", vanilla = VANILLA),
                    false => tr("Always on").to_owned(),
                })
                .into_any_element();
        }
        div()
            .mr(px(6.))
            .child(self.toggle(
                format!("detail-toggle-{id}"),
                m.enabled && !self.vanilla(),
                cx,
                move |this, on, window, cx| this.set_addon_enabled(&id, on, window, cx),
            ))
            .into_any_element()
    }

    /// `⋯`: View in Discover, Open folder, Open in Shaders, Edit in DB Editor, Check conflicts and
    /// Uninstall, as the addon allows.
    pub(super) fn panel_menu(&self, m: &AddonItem, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let man = &m.manifest;
        let id = man.id.clone();
        let name = man.name.clone();
        let shell = cx.entity().downgrade();
        let listed = self.browser.find(&id).is_some();
        let folder = match m.source {
            Source::Builtin => self.side_core_folder(&id),
            _ => Some(self.game_store().addons_dir().join(&id)),
        };
        let shaders = man.is_shader_only();
        let db = m.source == Source::DbEditor;
        let checkable = !self.vanilla() && !self.addons.conflicts.checking && !self.launching();
        let removable = m.source != Source::Builtin && !m.locked;
        Button::new("detail-menu")
            .ghost()
            .tap_xs()
            .icon(IconName::Ellipsis)
            .tooltip(tr("More"))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                if listed {
                    let (shell, id) = (shell.clone(), id.clone());
                    menu = menu.item(
                        PopupMenuItem::new(tr("View in Discover"))
                            .icon(IconName::ArrowUpRight)
                            .on_click(move |_, _, cx| {
                                shell
                                    .update(cx, |s, cx| {
                                        s.browse_from_addons(&id, View::Addon(id.clone()), cx)
                                    })
                                    .ok();
                            }),
                    );
                }
                if let Some(dir) = folder.clone() {
                    menu = menu.item(
                        PopupMenuItem::new(tr("Open folder"))
                            .icon(IconName::FolderOpen)
                            .on_click(move |_, _, cx| crate::services::reveal::show(&dir, cx)),
                    );
                }
                if shaders {
                    let (shell, id) = (shell.clone(), id.clone());
                    menu = menu.item(
                        PopupMenuItem::new(tr("Open in Shaders"))
                            .icon(IconName::Palette)
                            .on_click(move |_, _, cx| {
                                shell.update(cx, |s, cx| s.open_shaders_for(&id, cx)).ok();
                            }),
                    );
                }
                if db {
                    let (shell, id) = (shell.clone(), id.clone());
                    menu = menu.item(
                        PopupMenuItem::new(tr("Edit in DB Editor"))
                            .icon(IconName::Database)
                            .on_click(move |_, _, cx| {
                                shell.update(cx, |s, cx| s.db_edit_addon(&id, cx)).ok();
                            }),
                    );
                }
                let check = shell.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr("Check conflicts"))
                        .icon(IconName::RefreshCw)
                        .disabled(!checkable)
                        .on_click(move |_, _, cx| {
                            check
                                .update(cx, |s, cx| {
                                    s.addons.tab = Tab::Conflicts;
                                    AddonsPage::check(s, cx)
                                })
                                .ok();
                        }),
                );
                if removable {
                    let (shell, id, name) = (shell.clone(), id.clone(), name.clone());
                    menu = menu.separator().item(
                        PopupMenuItem::element(move |_, _| div().text_color(p.error).child(tr("Uninstall")))
                            .icon(Icon::new(IconName::Trash).text_color(p.error))
                            .on_click(move |_, window, cx| {
                                shell
                                    .update(cx, |s, cx| s.remove_addon(&id, &name, window, cx))
                                    .ok();
                            }),
                    );
                }
                menu
            })
    }

    /// Small facts under the hero: type, category, source, load order, game version and requirements.
    pub(super) fn detail_chips(&self, m: &AddonItem, p: Palette) -> Div {
        let man = &m.manifest;
        let mut chips: Vec<Div> = Vec::new();
        if !man.kind.is_empty() {
            chips.push(chip(None, Type::list(m), None, p));
        }
        if m.category().is_some() || m.source != Source::Builtin {
            let category = m.category().map_or(tr("Uncategorised"), Category::label);
            chips.push(chip(None, category, None, p));
        }
        if m.source != Source::Installed {
            chips.push(chip(None, m.source.label(), None, p));
        }
        let (positions, loaded) = self.positions();
        if let Some(i) = positions.get(man.id.as_str()) {
            chips.push(chip(None, trf!("Load {i}/{n}", i = i, n = loaded), None, p));
        }
        chips.push(self.compat_chip(man, p));
        let needs = self.needs(m);
        for r in &man.requires {
            let named = format!(
                "{} {}",
                self.addon_name(&r.id),
                readable_req(&r.version.to_string())
            );
            let named = named.trim_end();
            let need = needs.iter().find(|n| n.id == r.id);
            let state = match need.map(|n| &n.kind) {
                Some(NeedKind::Missing) => trf!("{named} (not installed)", named = named),
                Some(NeedKind::Off) => trf!("{named} (off)", named = named),
                Some(NeedKind::Version { found }) => {
                    trf!("{named} ({found} installed)", named = named, found = found)
                }
                Some(NeedKind::Below) => trf!("{named} (loads first)", named = named),
                None => named.to_owned(),
            };
            let text = format!("{} {state}", tr("Requires"));
            let tint = need.filter(|n| n.blocks()).map(|_| p.warning);
            chips.push(chip(tint.map(|_| IconName::TriangleAlert), text, tint, p));
        }
        h_flex().flex_wrap().gap(px(6.)).children(chips)
    }

    fn compat_chip(&self, man: &AddonManifest, p: Palette) -> Div {
        let made_for = man
            .compat
            .game_builds
            .iter()
            .map(|b| {
                b.to_string()
                    .trim_start_matches(['>', '<', '=', '^', '~'])
                    .to_owned()
            })
            .collect::<Vec<_>>()
            .join(", ");
        let build = match self.games.side() {
            Some(side) => side.copy().and_then(|c| c.build_id),
            None => self.game.install.as_ref().and_then(|i| i.build_id),
        };
        match build {
            _ if man.compat.game_builds.is_empty() => chip(None, tr("Works with any game version"), None, p),
            Some(b) if man.compat.accepts_build(b) => chip(
                Some(IconName::Check),
                tr("Works with this game version"),
                Some(p.success),
                p,
            ),
            Some(b) => chip(
                Some(IconName::TriangleAlert),
                trf!(
                    "Made for game build {made_for} (yours: {b})",
                    made_for = made_for,
                    b = b
                ),
                Some(p.warning),
                p,
            ),
            None => chip(
                None,
                trf!("Made for game build {made_for}", made_for = made_for),
                None,
                p,
            ),
        }
    }

    /// Settings · Changelog · Conflicts, for an addon with settings.
    pub(super) fn panel_views(&self, m: &AddonItem, p: Palette, cx: &mut Context<Self>) -> Segmented {
        let (conflicts, settings) = match self.games.side() {
            Some(_) => (
                self.side_conflicts(&m.manifest.id),
                self.side_settings_count(&m.manifest.id),
            ),
            None => (self.pairs_of(&m.manifest.id).count(), m.manifest.options.len()),
        };
        let shell = cx.entity().downgrade();
        Tab::ALL
            .into_iter()
            .fold(Segmented::new("detail-views", p), |seg, t| {
                let text = match t {
                    Tab::Settings => counted(t.label(), settings),
                    Tab::Conflicts => counted(t.label(), conflicts),
                    Tab::Changelog => t.label().to_owned(),
                };
                let shell = shell.clone();
                seg.item(text, self.addons.tab == t, move |_, cx| {
                    shell
                        .update(cx, |s, cx| {
                            s.addons.tab = t;
                            cx.notify();
                        })
                        .ok();
                })
            })
    }
}
