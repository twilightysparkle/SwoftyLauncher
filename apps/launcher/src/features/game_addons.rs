//! What the Library shows on top of F1 25's for a game that keeps its addons in its own store: that changes apply
//! once the game closes, why Play would refuse the next build, each addon's settings from its manifest and its
//! option records and the Swofty Core's own, the conflicts it loses in the last build with a way to pick it,
//! installs from a file or a folder, and the folder the addons are in.

use crate::shell::Shell;
use crate::shell::games::Side;
use crate::ui::scale::{Hit, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;
use crate::ui::{Callout, Toggle};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::addons::builtin::CORE_ID;
use swofty_core::games::{CareerWarning, Conflict, CoreOption, NotReady, Won};
use swofty_core::manifest::OptionType;
use swofty_i18n::{tr, trf, trn};

impl Shell {
    pub(crate) fn side_install_button(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let shell = cx.entity().downgrade();
        Button::new(id)
            .outline()
            .icon(IconName::Plus)
            .label(tr("Install addon…"))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let (file, folder, paks) = (shell.clone(), shell.clone(), shell.clone());
                menu.item(
                    PopupMenuItem::new(tr("Choose a file…"))
                        .icon(IconName::File)
                        .on_click(move |_, window, cx| {
                            file.update(cx, |s, cx| s.pick_side_addons(false, window, cx))
                                .ok();
                        }),
                )
                .item(
                    PopupMenuItem::new(tr("Import pak files…"))
                        .icon(IconName::Upload)
                        .on_click(move |_, window, cx| {
                            paks.update(cx, |s, cx| s.pick_side_addons(false, window, cx))
                                .ok();
                        }),
                )
                .item(
                    PopupMenuItem::new(tr("Choose a folder…"))
                        .icon(IconName::FolderOpen)
                        .on_click(move |_, window, cx| {
                            folder
                                .update(cx, |s, cx| s.pick_side_addons(true, window, cx))
                                .ok();
                        }),
                )
            })
    }

    /// What shows over the list: that changes apply once the game closes while it runs, and why Play would refuse
    /// the next build.
    pub(crate) fn side_library_notes(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(side) = self.games.side() else {
            return Vec::new();
        };
        let name = side.def.info.name;
        let waits = side.waits.then(|| {
            Callout::info(trf!(
                "{game} is running. The addon changes you made apply when it closes.",
                game = name
            ))
            .icon(IconName::Clock)
            .title(tr("Applies when the game closes"))
            .into_any_element()
        });
        let armed = (!side.armed.is_empty()).then(|| {
            Callout::info(trf!(
                "A multiplayer room armed Swofty Std native for this session: {capabilities}",
                capabilities = side.armed.join(", ")
            ))
            .icon(IconName::Users)
            .into_any_element()
        });
        let look = side.stale_look.as_ref().map(|career| {
            Callout::info(trf!(
                "Restart {game} to load the {career} look. The game only loads looks when it starts.",
                game = name,
                career = career
            ))
            .icon(IconName::RotateCcw)
            .into_any_element()
        });
        waits
            .into_iter()
            .chain(look)
            .chain(armed)
            .chain(self.side_core_problems(CORE_ID))
            .chain(self.side_mod_conflict(cx))
            .chain(self.side_unloadable_career(cx))
            .chain(self.side_career_warnings(cx))
            .map(|e| div().px(px(GUTTER)).pb(px(12.)).child(e).into_any_element())
            .collect()
    }

    /// The notice for a mod installed in the copy that turns the native core's crash protection off, with Move it
    /// aside. Not a dialog: Play never waits on it.
    fn side_mod_conflict(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(side) = self.games.side() else {
            return Vec::new();
        };
        let Some(text) = side.mod_conflict.clone() else {
            return match side.mod_asides {
                0 => Vec::new(),
                _ => vec![
                    h_flex()
                        .gap(px(12.))
                        .items_center()
                        .child(div().flex_1().min_w_0().child(Callout::info(tr(
                            "A mod that turns SWOFTY crash protection off was moved aside to the launcher's backups.",
                        ))))
                        .child(
                            Button::new("mod-put-back")
                                .outline()
                                .tap_sm()
                                .label(tr("Put it back"))
                                .on_click(cx.listener(|this, _, window, cx| this.restore_mod_aside(window, cx))),
                        )
                        .into_any_element(),
                ],
            };
        };
        vec![
            h_flex()
                .gap(px(12.))
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Callout::warning(text).icon(IconName::TriangleAlert)),
                )
                .child(
                    Button::new("mod-move-aside")
                        .outline()
                        .tap_sm()
                        .label(tr("Move it aside"))
                        .on_click(cx.listener(|this, _, window, cx| this.move_mod_aside(window, cx))),
                )
                .into_any_element(),
        ]
    }

    /// The notice for the newest career save that names tracks this copy can't load, with Move this career aside, and
    /// a line with Put it back for each career moved aside. Not a dialog: Play never waits on it.
    fn side_unloadable_career(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(side) = self.games.side() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(c) = side.unloadable.clone() {
            let text = if c.blocked_by_community_mod {
                trf!(
                    "Your newest career, {career}, has races at {tracks}. The community multiplayer mod disables the custom-track loader. Use the warning above to move the mod aside, or back up this career.",
                    career = c.career,
                    tracks = c.tracks.join(", ")
                )
            } else if c.needs_steam {
                trf!(
                    "Your newest career, {career}, has races at {tracks}, which this copy of the game can't load, and the game crashes at start with it. Moving it aside keeps it in the launcher's backups; you can put it back.",
                    career = c.career,
                    tracks = c.tracks.join(", ")
                )
            } else {
                trf!(
                    "Your newest career, {career}, has races at {tracks}, and no addon you have on provides them, so the game crashes at start with it. Turn their addons on, or move it aside: that keeps it in the launcher's backups, and you can put it back.",
                    career = c.career,
                    tracks = c.tracks.join(", ")
                )
            };
            let save = c.save.clone();
            out.push(
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Callout::warning(text).icon(IconName::TriangleAlert)),
                    )
                    .child(
                        Button::new("career-move-aside")
                            .outline()
                            .tap_sm()
                            .label(tr("Move this career aside"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.move_career_aside(save.clone(), window, cx)
                            })),
                    )
                    .into_any_element(),
            );
        }
        for (i, a) in side.asides.iter().enumerate().take(3) {
            let text = trf!(
                "{career} was moved aside to the launcher's backups, out of the game's saves.",
                career = a.career
            );
            let aside = a.clone();
            out.push(
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Callout::info(text).icon(IconName::Info)),
                    )
                    .child(
                        Button::new(SharedString::from(format!("career-put-back-{i}")))
                            .outline()
                            .tap_sm()
                            .label(tr("Put it back"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.restore_career_aside(aside.clone(), window, cx)
                            })),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    /// One warning for each addon that saves' career types need and that is off or not installed, with Turn it on
    /// for one that is installed.
    fn side_career_warnings(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(side) = self.games.side() else {
            return Vec::new();
        };
        group_career_warnings(&side.careers.warnings)
            .into_iter()
            .enumerate()
            .map(|(i, g)| {
                let text = career_group_text(&g);
                let full = g.saves.join(", ");
                let id = g.addon.clone();
                let on =
                    g.installed.then(|| {
                        Button::new(SharedString::from(format!("career-addon-on-{i}")))
                            .outline()
                            .tap_sm()
                            .label(tr("Turn it on"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_side_addon(&id, true, window, cx)
                            }))
                    });
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(
                        div()
                            .id(SharedString::from(format!("career-warning-{i}")))
                            .flex_1()
                            .min_w_0()
                            .child(Callout::warning(text).icon(IconName::TriangleAlert))
                            .when(g.saves.len() > 1, |d| {
                                d.tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
                            }),
                    )
                    .children(on)
                    .into_any_element()
            })
            .collect()
    }

    /// The career types the addon `id` adds with how many saves each has, under its settings; the shared career card
    /// goes in place of each line once it is in feat.
    pub(crate) fn side_careers_block(&self, id: &str, p: Palette) -> Option<AnyElement> {
        let types = self.games.side()?.careers.of_addon.get(id)?;
        let lines = types.iter().map(|t| {
            let saves = match t.saves.len() {
                0 => tr("No saves of this type yet").to_owned(),
                n => format!(
                    "{} · {}",
                    trn(n, "{count} save", "{count} saves"),
                    t.saves.join(", ")
                ),
            };
            v_flex()
                .gap(px(2.))
                .child(div().text_size(px(13.)).child(t.name.clone()))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.text_muted)
                        .truncate()
                        .child(saves),
                )
        });
        Some(
            v_flex()
                .gap(px(8.))
                .child(crate::ui::label(tr("CAREERS"), p))
                .children(lines)
                .into_any_element(),
        )
    }

    /// The folder the addons are in, under the list.
    pub(crate) fn side_folder_line(&self, p: Palette) -> Option<AnyElement> {
        let side = self.games.side()?;
        let folder = side.shelf.addons_dir(&self.store.root);
        Some(
            div()
                .px(px(GUTTER))
                .pb(px(14.))
                .text_size(px(12.))
                .text_color(p.text_placeholder)
                .child(trf!("Installed in {folder}", folder = folder.display()))
                .into_any_element(),
        )
    }

    /// Opens the folder the addons are in.
    pub(crate) fn side_open_folder_button(&self) -> Option<Button> {
        let side = self.games.side()?;
        let folder = side.shelf.addons_dir(&self.store.root);
        Some(
            Button::new("side-open-folder")
                .ghost()
                .icon(IconName::FolderOpen)
                .label(tr("Open folder"))
                .on_click(move |_, _, cx| {
                    std::fs::create_dir_all(&folder).ok();
                    crate::services::reveal::show(&folder, cx);
                }),
        )
    }

    /// How many settings the addon `id` has, from its manifest and its option records.
    pub(crate) fn side_settings_count(&self, id: &str) -> usize {
        self.games.side().map_or(0, |s| match id == CORE_ID {
            true => s.core_options.iter().filter(|o| !o.hidden).count(),
            false => s
                .addon_options
                .get(id)
                .map_or(0, |list| list.iter().filter(|o| !o.hidden).count()),
        })
    }

    /// Why Play would refuse the next build, for the Swofty Core `id`; none for another addon.
    pub(crate) fn side_core_problems(&self, id: &str) -> Option<AnyElement> {
        let side = self.games.side().filter(|_| id == CORE_ID)?;
        (!side.core_problems.is_empty()).then(|| {
            Callout::error(side.core_problems.join("\n"))
                .icon(IconName::TriangleAlert)
                .title(tr("Play won't start the game until this is fixed"))
                .into_any_element()
        })
    }

    /// The folder of the Swofty Core `id`, for its menu; none for another addon or for F1 25's.
    pub(crate) fn side_core_folder(&self, id: &str) -> Option<std::path::PathBuf> {
        self.games.side().filter(|_| id == CORE_ID)?.core.clone()
    }

    /// The settings of the addon `id`: when they apply, Reset to defaults once one differs, and each one's control.
    pub(crate) fn side_addon_settings(&self, id: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(side) = self.games.side() else {
            return div().into_any_element();
        };
        let (owner, options, applies) = match side.listing.addons.iter().find(|a| a.manifest.id == id) {
            _ if id == CORE_ID => (
                Owner::Core,
                side.core_options.clone(),
                tr("Changes apply the next time the game starts").to_owned(),
            ),
            None => return div().into_any_element(),
            Some(a) => (
                Owner::Addon(a.manifest.id.clone()),
                side.addon_options.get(id).cloned().unwrap_or_default(),
                match a.enabled {
                    true => tr("Changes apply the next time the game starts").to_owned(),
                    false => trf!("Changes apply once {addon} is on", addon = a.manifest.name),
                },
            ),
        };
        let options: Vec<CoreOption> = options.into_iter().filter(|o| !o.hidden).collect();
        if options.is_empty() {
            return div().into_any_element();
        }
        v_flex()
            .gap(px(8.))
            .child(
                h_flex()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(p.text_placeholder)
                            .child(applies),
                    )
                    .children(self.side_reset(&owner, &options, p, cx)),
            )
            .child(self.side_option_rows(&owner, &options, p, cx))
            .into_any_element()
    }

    /// How many lines [`conflict_lines`] gives the addon `id`.
    pub(crate) fn side_conflicts(&self, id: &str) -> usize {
        self.games.side().map_or(0, |s| {
            conflict_lines(&s.listing.conflicts, id, &|a| a.to_owned()).len()
        })
    }

    /// The addon's conflicts in the last build, each with Use this one or Undo pick.
    pub(crate) fn side_conflicts_block(&self, id: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let lines = self.side_conflict_lines(id, p, cx);
        v_flex()
            .gap(px(8.))
            .child(crate::ui::label(tr("CONFLICTS"), p))
            .map(|d| match lines.is_empty() {
                true => d.child(
                    div()
                        .text_size(px(13.))
                        .text_color(p.text_muted)
                        .child(tr("No conflicts with other addons")),
                ),
                false => d.children(lines),
            })
            .into_any_element()
    }

    /// Reset to defaults for `options`, once one of them differs from its default.
    fn side_reset(
        &self,
        owner: &Owner,
        options: &[CoreOption],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let customised: Vec<(String, serde_json::Value)> = options
            .iter()
            .filter(|o| o.value != o.default)
            .map(|o| (o.id.clone(), o.default.clone()))
            .collect();
        if customised.is_empty() {
            return None;
        }
        let owner = owner.clone();
        Some(
            div()
                .id(SharedString::from(format!("{}-reset", owner.key())))
                .flex_shrink_0()
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(p.text_muted)
                .hover(move |s| s.text_color(p.text))
                .child(tr("Reset to defaults"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    for (id, default) in &customised {
                        this.set_side_option(&owner, id, default.clone(), window, cx);
                    }
                })),
        )
    }

    /// `options` in one bordered box, each with its title, its control and its description.
    fn side_option_rows(
        &self,
        owner: &Owner,
        options: &[CoreOption],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let rows = options.iter().enumerate().map(|(i, o)| {
            let control = match o.kind {
                OptionType::Toggle => {
                    let (owner, id) = (owner.clone(), o.id.clone());
                    Toggle::new(format!("{}-{}", owner.key(), o.id), o.value == true)
                        .on_change(cx.listener(move |this, on: &bool, window, cx| {
                            this.set_side_option(&owner, &id, (*on).into(), window, cx)
                        }))
                        .into_any_element()
                }
                OptionType::Choice | OptionType::Slider => self.side_option_choice(owner, o, cx),
                OptionType::Text => div()
                    .max_w(px(260.))
                    .text_size(px(12.))
                    .text_color(p.text_muted)
                    .child(o.text(&o.value))
                    .into_any_element(),
            };
            v_flex()
                .px(px(12.))
                .py(px(10.))
                .gap(px(6.))
                .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
                .child(
                    h_flex()
                        .gap(px(12.))
                        .items_start()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(o.label.clone()),
                        )
                        .child(div().flex_shrink_0().child(control)),
                )
                .when_some(o.description.clone(), |d, t| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .text_color(p.text_muted)
                            .child(t),
                    )
                })
        });
        v_flex()
            .rounded(px(6.))
            .border_1()
            .border_color(p.border_variant)
            .children(rows)
    }

    fn side_option_choice(&self, owner: &Owner, o: &CoreOption, cx: &mut Context<Self>) -> AnyElement {
        let states = o.states();
        let shell = cx.entity().downgrade();
        let (owner, id) = (owner.clone(), o.id.clone());
        let current = o.value.clone();
        Button::new(SharedString::from(format!("{}-{}", owner.key(), o.id)))
            .outline()
            .small()
            .min_w(px(168.))
            .label(o.text(&o.value))
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                for s in &states {
                    let (shell, owner, id, value) =
                        (shell.clone(), owner.clone(), id.clone(), s.value.clone());
                    menu = menu.item(
                        PopupMenuItem::new(s.text.clone())
                            .checked(s.value == current)
                            .on_click(move |_, window, cx| {
                                let value = value.clone();
                                shell
                                    .update(cx, |this, cx| {
                                        this.set_side_option(&owner, &id, value, window, cx)
                                    })
                                    .ok();
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    fn set_side_option(
        &mut self,
        owner: &Owner,
        id: &str,
        value: serde_json::Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match owner {
            Owner::Core => self.set_side_core_option(id, value, window, cx),
            Owner::Addon(addon) => self.set_side_addon_option(addon, id, value, window, cx),
        }
    }

    /// The addon `id`'s lines from [`conflict_lines`], each with its button; its registry and id show on hover.
    pub(crate) fn side_conflict_lines(
        &self,
        id: &str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(side) = self.games.side() else {
            return Vec::new();
        };
        let name_of = |addon: &str| side_name(side, addon);
        conflict_lines(&side.listing.conflicts, id, &name_of)
            .into_iter()
            .enumerate()
            .map(|(n, line)| {
                let raw: SharedString = line.raw.into();
                let key = line.key;
                let button = line.button.map(|(label, pick)| {
                    Button::new(SharedString::from(format!("side-pick-{id}-{n}")))
                        .ghost()
                        .xsmall()
                        .label(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.pick_side_conflict(&key, pick.as_deref(), window, cx)
                        }))
                });
                h_flex()
                    .gap(px(6.))
                    .items_start()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(if line.warn { p.warning } else { p.text_muted })
                    .child(
                        div()
                            .pt(px(2.))
                            .flex_shrink_0()
                            .child(Icon::new(IconName::TriangleAlert).size(px(12.))),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("side-conflict-{id}-{n}")))
                            .flex_1()
                            .min_w_0()
                            .child(line.text)
                            .tooltip(move |window, cx| Tooltip::new(raw.clone()).build(window, cx)),
                    )
                    .children(button)
                    .into_any_element()
            })
            .collect()
    }

    /// Why the side game's addon `id` isn't ready to play, though it is whole, a line each, for its row.
    pub(crate) fn side_not_ready(&self, id: &str) -> Vec<String> {
        let Some(side) = self.games.side() else {
            return Vec::new();
        };
        side.listing
            .addons
            .iter()
            .find(|a| a.manifest.id == id)
            .map(|a| {
                let mut why: Vec<String> = a.not_ready.iter().map(not_ready_text).collect();
                if side.needs_steam.iter().any(|n| n == id) {
                    why.insert(0, tr("Needs the Steam copy").to_string());
                }
                why
            })
            .unwrap_or_default()
    }

    /// The warnings of the addon `id`'s conflicts in the last build, for its row: the ones it loses and the track
    /// slots it shares.
    pub(crate) fn side_warnings(&self, id: &str) -> Vec<String> {
        let Some(side) = self.games.side() else {
            return Vec::new();
        };
        let name_of = |addon: &str| side_name(side, addon);
        conflict_lines(&side.listing.conflicts, id, &name_of)
            .into_iter()
            .filter(|l| l.warn)
            .map(|l| l.text)
            .collect()
    }
}

/// The name of the side game's addon `addon`, else its id.
fn side_name(side: &Side, addon: &str) -> String {
    side.listing
        .addons
        .iter()
        .find(|a| a.manifest.id == addon)
        .map_or_else(|| addon.to_owned(), |a| a.manifest.name.clone())
}

/// One conflict as the Library shows it on an addon: what it says, whether it is a warning, and its button, a label
/// and the addon the pick gives the target to (`None` takes the pick back).
#[derive(Debug, PartialEq)]
pub(crate) struct ConflictLine {
    pub(crate) text: String,
    pub(crate) warn: bool,
    pub(crate) button: Option<(&'static str, Option<String>)>,
    pub(crate) key: String,
    pub(crate) raw: String,
}

/// A line for each conflict the addon `id` loses, with Use this one, and for each one it has because the player
/// picked it, with Undo pick. A track slot two addons take shows on both, since only one of the tracks is in the
/// game. The line names the target in words, and another addon by its name, with its id when the name is `id`'s
/// own.
pub(crate) fn conflict_lines(
    conflicts: &[Conflict],
    id: &str,
    name_of: &dyn Fn(&str) -> String,
) -> Vec<ConflictLine> {
    let mine =
        |c: &&Conflict| c.lost_by(id) || (c.winner == id && (c.by == Won::Pick || c.registry == "track"));
    let own_name = name_of(id);
    let name_of = |addon: &str| {
        let name = name_of(addon);
        if addon != id && name == own_name {
            format!("{name} ({addon})")
        } else {
            name
        }
    };
    conflicts
        .iter()
        .filter(mine)
        .map(|c| {
            let lost = c.lost_by(id);
            let track = c.registry == "track";
            let thing = conflict_thing(c);
            let others = || {
                c.addons
                    .iter()
                    .filter(|a| **a != c.winner)
                    .map(|a| name_of(a.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let picked = (c.by == Won::Pick).then(|| (tr("Undo pick"), None));
            let pak = c.registry == "pak";
            let (text, button) = match (lost, track) {
                (true, false) if pak => (
                    trf!(
                        "Its {thing} are also in {winner}, which is lower in the Library and wins them. Move it below to use this one's",
                        thing = thing,
                        winner = name_of(&c.winner)
                    ),
                    None,
                ),
                (true, true) => (
                    trf!(
                        "Not in the game: {winner} takes the {thing} too. Turn one of them off",
                        winner = name_of(&c.winner),
                        thing = thing
                    ),
                    Some((tr("Use this one"), Some(id.to_owned()))),
                ),
                (true, false) => (
                    trf!(
                        "Its {thing} is replaced by {winner}'s",
                        thing = thing,
                        winner = name_of(&c.winner)
                    ),
                    Some((tr("Use this one"), Some(id.to_owned()))),
                ),
                (false, true) => (
                    trf!(
                        "{others} takes the {thing} too and is not in the game. Turn one of them off",
                        others = others(),
                        thing = thing
                    ),
                    picked,
                ),
                (false, false) => (
                    trf!("Its {thing} is used because you picked it", thing = thing),
                    picked,
                ),
            };
            ConflictLine {
                text,
                warn: lost || track,
                button,
                key: c.key(),
                raw: format!("{} {}", c.registry, c.target),
            }
        })
        .collect()
}

/// Whose options a control in the Library sets: the game's own core's, or one addon's.
#[derive(Clone)]
enum Owner {
    Core,
    Addon(String),
}

impl Owner {
    /// What the ids of its controls start with.
    fn key(&self) -> String {
        match self {
            Owner::Core => "side-core".to_owned(),
            Owner::Addon(addon) => format!("side-option-{addon}"),
        }
    }
}

/// What a conflict is over, in words: the element's title for a screen element, else its id read as words with
/// the kind of thing the registry holds.
fn conflict_thing(c: &Conflict) -> String {
    let words = words(&c.target);
    match c.registry.as_str() {
        "ui.element" => swofty_core::games::f1_manager_24::elements::title(&c.target)
            .map(lower_first)
            .unwrap_or_else(|| trf!("{element} element", element = words)),
        "pak" => c.target.clone(),
        "ui.file" => trf!(
            "screen file {file}",
            file = c.target.rsplit('/').next().unwrap_or(&c.target)
        ),
        "track" => trf!("{slot} track slot", slot = title(&words)),
        "movie" => trf!("{movie} movie", movie = words),
        "string" => trf!("{text} text", text = words),
        "image" => trf!("{image} image", image = words),
        "font" => trf!("{font} font", font = words),
        "menu.page" => trf!("{page} page in the SWOFTY menu", page = words),
        "menu.entry" => trf!("{entry} button in the SWOFTY menu", entry = words),
        "option" => trf!("{option} setting", option = words),
        "db" => trf!("{change} database change", change = words),
        _ => words,
    }
}

/// The last part of an id with its underscores and dashes as spaces: `race.fastest_lap` reads "fastest lap".
fn words(id: &str) -> String {
    id.rsplit(['.', '/'])
        .next()
        .unwrap_or(id)
        .replace(['_', '-'], " ")
}

/// What the Library says on an addon that isn't ready to play: a track in a stock track's own slot replaces that
/// track in every career, and a track with an id of its own needs what this launcher doesn't have yet.
fn not_ready_text(why: &NotReady) -> String {
    match why {
        NotReady::StockTrack(slot) => trf!(
            "Not ready: it replaces {track} in every career, the ones you have too",
            track = title(&words(slot))
        ),
        NotReady::Pak(why) => trf!("Not ready: {why}", why = why),
        NotReady::NewTrackId(id) => trf!(
            "Not ready: its track has the id {id} of its own, which this launcher can't add to the game yet",
            id = id
        ),
    }
}

/// `words` with each word's first letter upper case: a track slot's id reads "Paul Ricard".
fn title(words: &str) -> String {
    words
        .split(' ')
        .map(|w| {
            let mut chars = w.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// `text` with its first letter lower case, unless it starts an abbreviation such as DRS.
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) if !second.is_uppercase() => {
            first.to_lowercase().chain(text.chars().skip(1)).collect()
        }
        _ => text.to_owned(),
    }
}

const SAVES_SHOWN: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
struct CareerGroup {
    addon: String,
    addon_name: String,
    installed: bool,
    careers: Vec<String>,
    saves: Vec<String>,
}

fn group_career_warnings(warnings: &[CareerWarning]) -> Vec<CareerGroup> {
    let mut groups: Vec<CareerGroup> = Vec::new();
    for w in warnings {
        let at = match groups
            .iter()
            .position(|g| g.addon == w.addon && g.installed == w.installed)
        {
            Some(at) => at,
            None => {
                groups.push(CareerGroup {
                    addon: w.addon.clone(),
                    addon_name: w.addon_name.clone(),
                    installed: w.installed,
                    careers: Vec::new(),
                    saves: Vec::new(),
                });
                groups.len() - 1
            }
        };
        let g = &mut groups[at];
        if !g.careers.contains(&w.career) {
            g.careers.push(w.career.clone());
        }
        if !g.saves.contains(&w.save) {
            g.saves.push(w.save.clone());
        }
    }
    for g in &mut groups {
        g.saves.sort_by_key(|s| save_key(s));
    }
    groups
}

fn save_key(save: &str) -> (String, Option<u64>) {
    let digits = save.chars().rev().take_while(char::is_ascii_digit).count();
    let (prefix, number) = save.split_at(save.len() - digits);
    match number.parse() {
        Ok(n) if digits > 0 => (prefix.to_owned(), Some(n)),
        _ => (save.to_owned(), None),
    }
}

fn save_runs(saves: &[String]) -> Vec<(String, usize)> {
    let mut runs: Vec<(usize, usize, String, Option<u64>)> = Vec::new();
    for (i, save) in saves.iter().enumerate() {
        let (prefix, number) = save_key(save);
        match (runs.last_mut(), number) {
            (Some(run), Some(n)) if run.2 == prefix && run.3.is_some_and(|last| last + 1 == n) => {
                run.1 += 1;
                run.3 = Some(n);
            }
            _ => runs.push((i, 1, prefix, number)),
        }
    }
    runs.into_iter()
        .map(|(start, len, ..)| {
            let (head, last) = (&saves[start], &saves[start + len - 1]);
            match len {
                1 => (head.clone(), 1),
                2 => (format!("{head}, {last}"), 2),
                _ => (format!("{head}-{last}"), len),
            }
        })
        .collect()
}

fn compact_saves(saves: &[String]) -> String {
    let runs = save_runs(saves);
    let mut shown = Vec::new();
    let mut hidden = 0;
    for (text, len) in runs {
        match shown.len() < SAVES_SHOWN {
            true => shown.push(text),
            false => hidden += len,
        }
    }
    match hidden {
        0 => shown.join(", "),
        n => trf!("{saves} and {n} more", saves = shown.join(", "), n = n),
    }
}

fn career_group_text(g: &CareerGroup) -> String {
    let careers = g.careers.join(", ");
    if let [save] = g.saves.as_slice() {
        return match g.installed {
            true => trf!(
                "Your {career} career in {save} needs {addon}.",
                career = careers,
                save = save,
                addon = g.addon_name
            ),
            false => trf!(
                "Your {career} career in {save} needs {addon}, which isn't installed.",
                career = careers,
                save = save,
                addon = g.addon_name
            ),
        };
    }
    let saves = compact_saves(&g.saves);
    let count = g.saves.len();
    match g.installed {
        true => trf!(
            "Your {career} careers ({saves}; {count} saves) need {addon}.",
            career = careers,
            saves = saves,
            count = count,
            addon = g.addon_name
        ),
        false => trf!(
            "Your {career} careers ({saves}; {count} saves) need {addon}, which isn't installed.",
            career = careers,
            saves = saves,
            count = count,
            addon = g.addon_name
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{ConflictLine, conflict_lines, conflict_thing, not_ready_text};
    use super::{career_group_text, compact_saves, group_career_warnings};
    use swofty_core::games::CareerWarning;
    use swofty_core::games::NotReady;
    use swofty_core::games::{Conflict, Won};

    fn warning(save: &str, career: &str, addon: &str, installed: bool) -> CareerWarning {
        CareerWarning {
            save: save.into(),
            career: career.into(),
            addon: addon.into(),
            addon_name: addon.to_uppercase(),
            installed,
        }
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn saves_of_one_addon_share_a_warning() {
        let mut all = vec![warning("autosave", "2021 Season", "y21", true)];
        for n in (36..=41).rev() {
            all.push(warning(&format!("save{n}"), "2021 Season", "y21", true));
        }
        all.push(warning("save34", "2020 Season", "y20", true));
        all.push(warning("save2", "2020 Season", "y20", true));
        let groups = group_career_warnings(&all);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].addon, "y21");
        assert_eq!(groups[0].saves.len(), 7);
        assert_eq!(
            career_group_text(&groups[0]),
            "Your 2021 Season careers (autosave, save36-save41; 7 saves) need Y21."
        );
        assert_eq!(
            career_group_text(&groups[1]),
            "Your 2020 Season careers (save2, save34; 2 saves) need Y20."
        );
    }

    #[test]
    fn one_save_keeps_the_single_career_sentence() {
        let groups = group_career_warnings(&[warning("save3", "2021 Season", "y21", false)]);
        assert_eq!(
            career_group_text(&groups[0]),
            "Your 2021 Season career in save3 needs Y21, which isn't installed."
        );
    }

    #[test]
    fn a_long_list_collapses_to_and_more() {
        let saves = names(&["autosave", "save1", "save3", "save5", "save7", "save9", "save11"]);
        assert_eq!(compact_saves(&saves), "autosave, save1, save3, save5 and 3 more");
    }

    #[test]
    fn installed_and_missing_stay_apart() {
        let groups = group_career_warnings(&[
            warning("save1", "2021 Season", "y21", true),
            warning("save2", "2021 Season", "y21", false),
        ]);
        assert_eq!(groups.len(), 2);
    }

    fn conflict(registry: &str, target: &str) -> Conflict {
        Conflict {
            registry: registry.into(),
            target: target.into(),
            addons: vec!["a".into(), "b".into()],
            winner: "b".into(),
            by: Won::LoadOrder,
        }
    }

    #[test]
    fn a_track_in_a_stock_slot_is_not_ready() {
        assert_eq!(
            not_ready_text(&NotReady::StockTrack("spa_francorchamps".into())),
            "Not ready: it replaces Spa Francorchamps in every career, the ones you have too"
        );
        assert_eq!(
            not_ready_text(&NotReady::NewTrackId(29)),
            "Not ready: its track has the id 29 of its own, which this launcher can't add to the game yet"
        );
    }

    #[test]
    fn a_conflict_names_its_target_in_words() {
        assert_eq!(
            conflict_thing(&conflict("ui.element", "race.fastest_lap")),
            "fastest lap banner"
        );
        assert_eq!(
            conflict_thing(&conflict("ui.element", "race.drs_banner")),
            "DRS banner"
        );
        assert_eq!(
            conflict_thing(&conflict("ui.element", "race.new_thing")),
            "new thing element"
        );
        assert_eq!(conflict_thing(&conflict("movie", "startup")), "startup movie");
        assert_eq!(
            conflict_thing(&conflict("track", "paul_ricard")),
            "Paul Ricard track slot"
        );
        assert_eq!(
            conflict_thing(&conflict("ui.file", "swofty/addons/x/css/main.css")),
            "screen file main.css"
        );
        assert_eq!(
            conflict_thing(&conflict("weather.preset", "big_storm")),
            "big storm"
        );
    }

    #[test]
    fn two_tracks_in_one_slot_warn_on_both_and_the_one_left_out_can_take_it() {
        let slot = Conflict {
            registry: "track".into(),
            target: "sochi".into(),
            addons: vec!["you.reverse".into(), "me.ricard".into()],
            winner: "me.ricard".into(),
            by: Won::LoadOrder,
        };
        let name = |id: &str| match id {
            "you.reverse" => "Bahrain Reverse".to_owned(),
            "me.ricard" => "Paul Ricard".to_owned(),
            other => other.to_owned(),
        };
        let conflicts = [slot];
        assert_eq!(
            conflict_lines(&conflicts, "you.reverse", &name),
            [ConflictLine {
                text: "Not in the game: Paul Ricard takes the Sochi track slot too. Turn one of them off"
                    .into(),
                warn: true,
                button: Some(("Use this one", Some("you.reverse".into()))),
                key: "track/sochi".into(),
                raw: "track sochi".into(),
            }]
        );
        assert_eq!(
            conflict_lines(&conflicts, "me.ricard", &name),
            [ConflictLine {
                text: "Bahrain Reverse takes the Sochi track slot too and is not in the game. Turn one of them off"
                    .into(),
                warn: true,
                button: None,
                key: "track/sochi".into(),
                raw: "track sochi".into(),
            }]
        );
        assert!(conflict_lines(&conflicts, "someone.else", &name).is_empty());
    }

    #[test]
    fn a_claimant_with_the_rows_own_name_is_named_with_its_id() {
        let slot = Conflict {
            registry: "track".into(),
            target: "sochi".into(),
            addons: vec![
                "swofty.f1m-bahrain-reverse".into(),
                "twilight.f1m-bahrain-reverse".into(),
            ],
            winner: "twilight.f1m-bahrain-reverse".into(),
            by: Won::LoadOrder,
        };
        let name = |_: &str| "Bahrain Reverse".to_owned();
        let conflicts = [slot];
        assert_eq!(
            conflict_lines(&conflicts, "swofty.f1m-bahrain-reverse", &name)[0].text,
            "Not in the game: Bahrain Reverse (twilight.f1m-bahrain-reverse) takes the Sochi track slot too. Turn one \
             of them off"
        );
        assert_eq!(
            conflict_lines(&conflicts, "twilight.f1m-bahrain-reverse", &name)[0].text,
            "Bahrain Reverse (swofty.f1m-bahrain-reverse) takes the Sochi track slot too and is not in the game. Turn \
             one of them off"
        );
    }

    #[test]
    fn a_lost_element_offers_the_pick_and_a_picked_one_offers_it_back() {
        let lost = conflict("ui.element", "race.fastest_lap");
        let name = |id: &str| id.to_uppercase();
        let lines = conflict_lines(std::slice::from_ref(&lost), "a", &name);
        assert_eq!(lines[0].text, "Its fastest lap banner is replaced by B's");
        assert_eq!(lines[0].button, Some(("Use this one", Some("a".into()))));
        assert!(conflict_lines(std::slice::from_ref(&lost), "b", &name).is_empty());
        let picked = Conflict {
            by: Won::Pick,
            ..lost
        };
        let lines = conflict_lines(std::slice::from_ref(&picked), "b", &name);
        assert_eq!(
            lines[0].text,
            "Its fastest lap banner is used because you picked it"
        );
        assert!(!lines[0].warn);
        assert_eq!(lines[0].button, Some(("Undo pick", None)));
    }
}
