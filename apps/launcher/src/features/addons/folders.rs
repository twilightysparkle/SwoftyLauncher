use super::drag::{Dragged, Dragging};
use super::select::{Bulk, Ticks};
use crate::features::browser::shelf_glyph;
use crate::shell::notices::{Notification, Notify};
use crate::shell::{Prompt, Shell};
use crate::ui::logo;
use crate::ui::motion::{self, Motion};
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::*;
use swofty_core::manifest::Category;
use swofty_core::profile::folders::{Entry, Key};
use swofty_i18n::{tr, trf, trn};

pub(super) const FOLDER_H: f32 = 46.;

impl Shell {
    pub(crate) fn toggle_folder(&mut self, key: &Key, window: &mut Window, cx: &mut Context<Self>) {
        let mut f = self.lib().folders.clone();
        let opening = f.is_collapsed(key);
        f.set_collapsed(key, !opening);
        match self.game_store().save_folders(&f) {
            Ok(()) => {
                self.lib_mut().folders = f;
                self.addons.folder_opened = opening.then(|| {
                    let gen_ = self.addons.folder_opened.as_ref().map_or(0, |(_, g, _)| g + 1);
                    (key.text(), gen_, std::time::Instant::now())
                });
            }
            Err(e) => {
                crate::app::app_log::action("save folders").failed(&e);
                window.notify(Notification::error(e.to_string()), cx)
            }
        }
        cx.notify();
    }

    pub(super) fn new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.game_store();
        let prompt = Prompt {
            title: tr("New folder"),
            description: "Drag addons onto the folder to put them in it. Its addons load together, \
                          and dragging the folder moves them all."
                .to_owned(),
            initial: String::new(),
            placeholder: tr("Folder name"),
            ok: tr("Make folder"),
            browse: None,
            action: std::rc::Rc::new(move |_, name| {
                let mut f = target.folders();
                f.check_name(name, None)?;
                f.create(name);
                target.save_folders(&f).map_err(|e| e.to_string())?;
                Ok(trf!("Made the folder {name}", name = name))
            }),
        };
        self.prompt(prompt, window, cx);
    }

    pub(super) fn rename_folder(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let initial = self
            .lib()
            .folders
            .folder(id)
            .map(|f| f.name.clone())
            .unwrap_or_default();
        let id = id.to_owned();
        let target = self.game_store();
        let prompt = Prompt {
            title: tr("Rename folder"),
            description: tr("Its addons stay where they are.").to_owned(),
            initial,
            placeholder: tr("Folder name"),
            ok: tr("Rename"),
            browse: None,
            action: std::rc::Rc::new(move |_, name| {
                let mut f = target.folders();
                f.check_name(name, Some(&id))?;
                f.rename(&id, name);
                target.save_folders(&f).map_err(|e| e.to_string())?;
                Ok(trf!("Renamed the folder to {name}", name = name))
            }),
        };
        self.prompt(prompt, window, cx);
    }

    /// Removes a folder of the player's own; its addons go back to their own folders.
    pub(super) fn remove_folder(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut f = self.lib().folders.clone();
        f.remove(id);
        if let Err(e) = self.game_store().save_folders(&f) {
            crate::app::app_log::action("save folders").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
            return;
        }
        self.reload_lib(cx);
    }

    /// A folder's row: click to open or close it, drag it to move its addons. While rows show
    /// tick boxes, its own box ticks the folder's addons that the search and filters show.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn folder_row(
        &self,
        key: &Key,
        count: usize,
        on: usize,
        open: bool,
        members: &[String],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self.lib().folders.name(key);
        let vanilla = self.vanilla();
        let filled = self
            .lib()
            .entries
            .iter()
            .any(|e| matches!(e, Entry::Folder(k, m) if k == key && !m.is_empty()));
        let draggable = !vanilla && *key != Key::BuiltIn && filled;
        let own = match key {
            Key::Own(id) if !vanilla => Some(id.clone()),
            _ => None,
        };
        let summary = match count {
            0 => tr("Empty · drag addons here").to_owned(),
            n if vanilla => trn(n, "{count} addon", "{count} addons"),
            n => trf!("{on} of {count} on", on = on, count = n),
        };
        let tag = key.text();
        let toggle = key.clone();
        let tickable = !vanilla && !members.is_empty();
        let menu = self.folder_menu(key, own, filled, &tag, cx);
        let ticking = tickable && self.addons.ticking();
        let tick = ticking.then(|| {
            let ids = members.to_vec();
            div()
                .id(SharedString::from(format!("folder-tick-{tag}")))
                .child(super::list::tick_box(self.addons.selection.ticks(members), p))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.addons.selection.toggle_all(&ids);
                    cx.notify();
                }))
        });
        let ids = tickable.then(|| members.to_vec());
        let tint = key_color(key, p);
        let row = h_flex()
            .id(SharedString::from(format!("folder-{tag}")))
            .h(px(FOLDER_H))
            .pl(px(14.))
            .pr(px(20.))
            .gap(px(super::row::COL_GAP))
            .flex_shrink_0()
            .cursor_pointer()
            .bg(p.background.blend(tint.opacity(0.2)))
            .hover(move |s| s.bg(p.background.blend(tint.opacity(0.3))))
            .child(
                div()
                    .w(px(super::row::LEAD))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .children(tick),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(10.))
                    .items_center()
                    .child(
                        div()
                            .relative()
                            .size(px(16.))
                            .flex_shrink_0()
                            .child(
                                Icon::new(IconName::ChevronRight)
                                    .size(px(16.))
                                    .text_color(p.text_placeholder)
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .spring_to(
                                        SharedString::from(format!("chev-r-{tag}")),
                                        if open { 0. } else { 1. },
                                        None,
                                        motion::snappy(),
                                        |el, v| el.opacity(v.clamp(0., 1.)),
                                    ),
                            )
                            .child(
                                Icon::new(IconName::ChevronDown)
                                    .size(px(16.))
                                    .text_color(p.text_placeholder)
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .spring_to(
                                        SharedString::from(format!("chev-d-{tag}")),
                                        if open { 1. } else { 0. },
                                        None,
                                        motion::snappy(),
                                        |el, v| el.opacity(v.clamp(0., 1.)),
                                    ),
                            ),
                    )
                    .child(self.folder_mark(key, p))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(font_px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(font_px(12.5))
                            .text_color(p.text_muted)
                            .child(summary),
                    ),
            )
            .child(
                div()
                    .w(px(super::row::ON_W))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .children(menu),
            )
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                if let Some(ids) = ids.as_ref().filter(|_| ev.modifiers().secondary(cx)) {
                    this.addons.selection.toggle_all(ids);
                    cx.notify();
                    return;
                }
                this.toggle_folder(&toggle, window, cx)
            }));
        match draggable {
            true => {
                let dragged = Dragged {
                    item: Dragging::Folder(key.clone()),
                    name: name.into(),
                };
                row.on_drag(dragged, |d, _, _, cx| cx.new(|_| d.clone()))
                    .into_any_element()
            }
            false => row.into_any_element(),
        }
    }
}

impl Shell {
    /// The icon of a folder in its colour, or a modpack's icon when it has one.
    fn folder_mark(&self, key: &Key, p: Palette) -> AnyElement {
        let icon = match key {
            Key::Pack(id) => self
                .lib()
                .folders
                .pack(id)
                .and_then(|pack| self.pack_icon(pack.icon.as_deref())),
            _ => None,
        };
        if let Some(image) = icon {
            return div()
                .size(px(18.))
                .flex_shrink_0()
                .rounded(px(4.))
                .overflow_hidden()
                .child(img(crate::ui::icon_image::icon(image, 18.)).size_full())
                .into_any_element();
        }
        let color = key_color(key, p);
        div()
            .size(px(18.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(match key {
                Key::Category(c) => shelf_glyph(Some(Some(*c)), 18., color),
                Key::BuiltIn => logo(18.).into_any_element(),
                Key::Own(_) | Key::Pack(_) => Icon::new(IconName::Folder)
                    .size(px(18.))
                    .text_color(color)
                    .into_any_element(),
            })
            .into_any_element()
    }

    /// The folder's menu: rename and remove for the player's own folders, remove for a modpack's,
    /// then the actions on the addons in it.
    fn folder_menu(
        &self,
        key: &Key,
        own: Option<String>,
        filled: bool,
        tag: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pack = match key {
            Key::Pack(id) if !self.vanilla() => Some(id.clone()),
            _ => None,
        };
        let bulk = !self.vanilla() && filled;
        if own.is_none() && pack.is_none() && !bulk {
            return None;
        }
        let key = key.clone();
        let profile = self.lib().profile.name.clone();
        let shell = cx.entity().downgrade();
        Some(
            Button::new(SharedString::from(format!("folder-menu-{tag}")))
                .ghost()
                .tap_sm()
                .icon(IconName::Ellipsis)
                .tooltip(tr("Folder actions"))
                .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                    if let Some(id) = own.clone() {
                        let (rename, remove) = (shell.clone(), shell.clone());
                        let other = id.clone();
                        menu = menu
                            .item(
                                PopupMenuItem::new(tr("Rename folder…"))
                                    .icon(IconName::Pencil)
                                    .on_click(move |_, window, cx| {
                                        rename.update(cx, |s, cx| s.rename_folder(&id, window, cx)).ok();
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(tr("Remove folder"))
                                    .icon(IconName::FolderMinus)
                                    .on_click(move |_, window, cx| {
                                        remove
                                            .update(cx, |s, cx| s.remove_folder(&other, window, cx))
                                            .ok();
                                    }),
                            );
                    }
                    if let Some(id) = pack.clone() {
                        let remove = shell.clone();
                        menu = menu.item(
                            PopupMenuItem::new(tr("Remove modpack folder"))
                                .icon(IconName::FolderMinus)
                                .on_click(move |_, _, cx| {
                                    remove.update(cx, |s, cx| s.remove_modpack(&id, cx)).ok();
                                }),
                        );
                    }
                    if !bulk {
                        return menu;
                    }
                    if own.is_some() || pack.is_some() {
                        menu = menu.separator();
                    }
                    for (label, action) in [
                        (tr("Select all addons in folder"), None),
                        (tr("Turn on all addons in folder"), Some(Bulk::On)),
                        (tr("Turn off all addons in folder"), Some(Bulk::Off)),
                        (tr("Uninstall addons in folder…"), Some(Bulk::Uninstall)),
                    ] {
                        let (shell, key, profile) = (shell.clone(), key.clone(), profile.clone());
                        menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                            shell
                                .update(cx, |this, cx| {
                                    this.folder_bulk(&key, &profile, action, window, cx)
                                })
                                .ok();
                        }));
                    }
                    menu
                })
                .into_any_element(),
        )
    }

    fn folder_bulk(
        &mut self,
        key: &Key,
        profile: &str,
        action: Option<Bulk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.lib().profile.name != profile {
            return;
        }
        let Some(ids) = self.lib().entries.iter().find_map(|entry| match entry {
            Entry::Folder(folder, ids) if folder == key => Some(ids.clone()),
            _ => None,
        }) else {
            return;
        };
        match action {
            Some(action) => self.bulk_apply_to(action, &ids, window, cx),
            None => {
                if self.addons.selection.ticks(&ids) != Ticks::All {
                    self.addons.selection.toggle_all(&ids);
                }
                cx.notify();
            }
        }
    }
}

/// The colours folders are told apart by; Built In takes the accent.
const SWATCHES: [u32; 7] = [
    0x5fb3f9, 0x6bcf86, 0xf2c94c, 0xf27b6b, 0xe58fd0, 0x4fd1c5, 0xf2994a,
];

/// The colour of a folder's heading and icon, which a category's icon on a row takes too.
pub(super) fn key_color(key: &Key, p: Palette) -> Hsla {
    swatch(key).map_or(p.accent, |i| rgb(SWATCHES[i]).into())
}

/// Which of [`SWATCHES`] a folder takes: categories in their order, the player's folders and
/// modpacks by their id, and none for Built In.
pub(super) fn swatch(key: &Key) -> Option<usize> {
    let n = SWATCHES.len();
    match key {
        Key::BuiltIn => None,
        Key::Category(c) => Some(Category::ALL.iter().position(|x| x == c).unwrap_or(0) % n),
        Key::Own(id) | Key::Pack(id) => {
            let hash = id.bytes().fold(0x811c_9dc5_u32, |h, b| {
                (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
            });
            Some(hash as usize % n)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SWATCHES, swatch};
    use swofty_core::manifest::Category;
    use swofty_core::profile::folders::Key;

    #[test]
    fn built_in_takes_the_accent_and_categories_their_own_colours() {
        assert_eq!(swatch(&Key::BuiltIn), None);
        let first: Vec<_> = Category::ALL
            .iter()
            .take(SWATCHES.len())
            .map(|c| swatch(&Key::Category(*c)))
            .collect();
        let mut unique = first.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), first.len());
    }

    #[test]
    fn a_folder_keeps_its_colour() {
        let a = swatch(&Key::Own("road-trip".into()));
        assert_eq!(a, swatch(&Key::Own("road-trip".into())));
        assert!(a.is_some_and(|i| i < SWATCHES.len()));
        assert_eq!(swatch(&Key::Pack("road-trip".into())), a);
    }
}
