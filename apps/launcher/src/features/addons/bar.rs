use crate::shell::topbar::{ANCHOR_PROFILES, Popover, panel_shadow};
use crate::shell::{Page, PlayState, Shell};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::{tr, trf};

impl Shell {
    fn library_profiles_shown(&self) -> bool {
        self.prefs.use_profiles
            && matches!(
                self.navigation.page,
                Page::Addons | Page::Shaders | Page::Careers | Page::LibraryTools
            )
    }

    /// A game is running or starting from this profile, so another can't be picked.
    pub(crate) fn profile_locked(&self) -> bool {
        self.games.side().is_none()
            && matches!(
                self.play_state(),
                PlayState::Running
                    | PlayState::Preparing
                    | PlayState::Launching
                    | PlayState::Restoring
                    | PlayState::Building
            )
    }

    /// The profile button at the Library bar's left: it opens the profile picker under it.
    pub(crate) fn library_bar_left(&mut self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.library_profiles_shown() {
            return None;
        }
        let active = self.lib().profile.name.clone();
        let vanilla = active == swofty_core::profile::VANILLA;
        let open = self.navigation.popover == Some(Popover::Profiles);
        Some(
            h_flex()
                .id("library-profile")
                .relative()
                .h(px(42.))
                .pl(px(14.))
                .pr(px(12.))
                .gap(px(10.))
                .items_center()
                .rounded(px(10.))
                .border_1()
                .border_color(p.border)
                .cursor_pointer()
                .text_size(font_px(15.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text)
                .hover(move |s| s.bg(p.hover))
                .when(open, |d| d.bg(p.hover))
                .child(
                    Icon::new(if vanilla {
                        IconName::ShieldCheck
                    } else {
                        IconName::User
                    })
                    .size(px(17.))
                    .text_color(p.text_muted),
                )
                .child(div().max_w(px(220.)).truncate().child(active))
                .child(
                    Icon::new(if open {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .size(px(16.))
                    .text_color(p.text_placeholder),
                )
                .tooltip(|window, cx| {
                    Tooltip::new(tr("Profile: which addons and saves Play uses")).build(window, cx)
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.navigation.cursor = None;
                    this.open_popover(Popover::Profiles, cx);
                }))
                .child(self.tours.target(ANCHOR_PROFILES))
                .into_any_element(),
        )
    }

    /// The profile picker: every profile, then making, renaming, copying and deleting them.
    pub(crate) fn profiles_panel(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.library_profiles_shown() {
            return None;
        }
        let active = self.lib().profile.name.clone();
        let vanilla = active == swofty_core::profile::VANILLA;
        let deletable = self.lib().profiles.iter().filter(|i| !i.vanilla()).count() > 1;
        let locked = self.profile_locked();
        let row = |id: SharedString| {
            h_flex()
                .id(id)
                .w_full()
                .h(px(42.))
                .px(px(12.))
                .gap(px(12.))
                .items_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0x363c4b)))
        };
        let profiles = self.lib().profiles.iter().map(|i| {
            let name = i.name.clone();
            let chosen = name == active;
            let off = locked && !chosen;
            row(SharedString::from(format!("profile-pick-{name}")))
                .when(chosen, |d| d.bg(p.selected))
                .when(off, |d| d.opacity(0.45).cursor_default())
                .child(
                    Icon::new(if i.vanilla() {
                        IconName::ShieldCheck
                    } else {
                        IconName::User
                    })
                    .size(px(17.))
                    .text_color(if chosen { p.accent_hi } else { p.text_placeholder }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(if chosen {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .child(name.clone()),
                )
                .when(chosen, |d| {
                    d.child(Icon::new(IconName::Check).size(px(17.)).text_color(p.accent_hi))
                })
                .when(!off && !chosen, |d| {
                    d.on_click(cx.listener(move |this, _, window, cx| {
                        this.navigation.popover = None;
                        this.switch_profile(&name, window, cx);
                    }))
                })
        });
        let action = |id: &'static str, icon: IconName, label: String| {
            row(id.into())
                .font_weight(FontWeight::MEDIUM)
                .child(Icon::new(icon).size(px(17.)).text_color(rgb(0xa3a9ba)))
                .child(div().flex_1().min_w_0().truncate().child(label))
        };
        let rule = || div().h(px(1.)).mx(px(4.)).my(px(6.)).bg(rgb(0x3d4354));
        let shared = self.lib().profile.share.as_ref().is_some_and(|s| s.mine);
        let own = (!vanilla).then(|| {
            let (rename, copy) = (active.clone(), active.clone());
            let share_label = match shared {
                true => trf!("Update the link of {name}", name = active.clone()),
                false => trf!("Share {name}", name = active.clone()),
            };
            v_flex()
                .child(
                    action(
                        "profile-rename",
                        IconName::Pencil,
                        trf!("Rename {name}", name = active.clone()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigation.popover = None;
                        this.profile_prompt(Some(rename.clone()), true, window, cx);
                    })),
                )
                .child(
                    action(
                        "profile-copy",
                        IconName::Copy,
                        trf!("Duplicate {name}", name = active.clone()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigation.popover = None;
                        this.profile_prompt(Some(copy.clone()), false, window, cx);
                    })),
                )
                .child(
                    action("profile-share", IconName::Link, share_label).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.navigation.popover = None;
                            this.share_profile(window, cx);
                        },
                    )),
                )
                .when(deletable, |d| {
                    let delete = active.clone();
                    d.child(
                        action(
                            "profile-delete",
                            IconName::Trash,
                            trf!("Delete {name}", name = active.clone()),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigation.popover = None;
                            this.confirm_delete_profile(&delete, window, cx);
                        })),
                    )
                })
        });
        Some(
            v_flex()
                .id("profiles-panel")
                .w(px(300.))
                .p(px(8.))
                .rounded(px(14.))
                .bg(p.popover)
                .shadow(panel_shadow())
                .text_size(font_px(15.))
                .text_color(p.text)
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .px(px(12.))
                        .pt(px(6.))
                        .pb(px(6.))
                        .text_size(font_px(13.))
                        .text_color(p.text_placeholder)
                        .child(tr("Profiles")),
                )
                .child(
                    v_flex()
                        .id("profiles-list")
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .children(profiles),
                )
                .child(rule())
                .child(
                    action("profile-new", IconName::Plus, tr("New profile").to_owned()).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.navigation.popover = None;
                            this.profile_prompt(None, false, window, cx);
                        }),
                    ),
                )
                .children(own)
                .into_any_element(),
        )
    }
}
