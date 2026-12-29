use crate::ui::scale::{Hit, font_px, px};
use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::catalog::requires::{self, Have, Plan};
use swofty_core::updates::release::current_version;
use swofty_i18n::{tr, trf};

use super::*;
use crate::services::library::{Library, Source};
use crate::shell::{Page, Shell};
use crate::ui::kit::{Btn, Look, calm_button};
use crate::ui::motion::{self, Motion};
use crate::ui::theme::{Palette, palette};

impl Shell {
    pub(super) fn offer(&self, a: &Addon) -> Offer {
        if let Some(job) = self.browser.working.get(&a.id) {
            return Offer::Working(job.progress());
        }
        if self
            .browser
            .queue
            .jobs()
            .iter()
            .any(|job| job.id == a.id && job.state == crate::services::download_queue::State::Queued)
        {
            return Offer::Queued;
        }
        if self.browser.failed.contains_key(&a.id) {
            return Offer::Failed;
        }
        let installed = self
            .browser_library()
            .addons
            .iter()
            .find(|x| x.manifest.id == a.id)
            .map(|x| (x.source, x.manifest.version.clone()));
        let standing = standing(
            a.offered(&current_version()),
            self.installed_version(&a.id),
            || self.needs_of(a).1.is_some(),
        );
        browser_offer(standing, installed, self.update_skipped(&a.id))
    }

    /// What the Addon Browser says about the import that has the id of `a`.
    pub(super) fn separate_text(&self, a: &Addon) -> String {
        trf!(
            "This import has the same id as {name} in Discover; it is kept separate. Remove the import on the Addons page to install {name} from here.",
            name = a.name
        )
    }

    /// The other addons installing `a` brings, as `Name 1.2.0`, and why it
    /// can't be installed when the registry's requirements already say.
    pub(super) fn needs_of(&self, a: &Addon) -> (Vec<String>, Option<String>) {
        if let Some(job) = self.browser.working.get(&a.id) {
            return (job.also(), None);
        }
        if self.installed_version(&a.id).is_some() {
            return (Vec::new(), None);
        }
        if let Some(cached) = self.browser.needs_cache.borrow().get(&a.id) {
            return cached.clone();
        }
        let needs = match self.browser.requirements(self.browser_library(), a) {
            Some(Ok(plan)) => (plan.also().iter().map(|s| s.label()).collect(), None),
            Some(Err(e)) => (Vec::new(), Some(e.to_string())),
            None => (Vec::new(), None),
        };
        self.browser
            .needs_cache
            .borrow_mut()
            .insert(a.id.clone(), needs.clone());
        needs
    }

    /// A version's requirements as `Requires Name >=1.0.0, other.id`.
    pub(super) fn requires_text(&self, reqs: &[swofty_core::manifest::Requirement]) -> String {
        let named: Vec<String> = reqs
            .iter()
            .map(|r| {
                let name = self
                    .browser
                    .find(&r.id)
                    .map_or(r.id.as_str(), |a| a.name.as_str());
                match r.version == semver::VersionReq::STAR {
                    true => name.to_owned(),
                    false => format!("{name} {}", r.version),
                }
            })
            .collect();
        trf!("Requires {names}", names = named.join(", "))
    }

    /// What an addon offers, as a control: the main action in calm purple, and for an installed one a plain line.
    pub(super) fn offer_view(
        &self,
        a: &Addon,
        id: String,
        height: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let offer = self.offer(a);
        let slot = offer.slot();
        let swap = format!("browser-offer-swap-{id}");
        let shown = if let Offer::Installed(_) = offer {
            got(p).into_any_element()
        } else {
            self.offer_btn(a, id, tr("Install"), height, p, cx)
                .into_any_element()
        };
        div()
            .flex_shrink_0()
            .max_w_full()
            .ml_auto()
            .child(shown)
            .spring_to(swap, slot, None, motion::gentle(), move |el, v| {
                el.opacity((1. - (v - slot).abs()).clamp(0., 1.))
            })
    }

    pub(super) fn offer_btn(
        &self,
        a: &Addon,
        id: String,
        install: &str,
        height: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Btn {
        let target = a.id.clone();
        let (icon, label, look, off) = match self.offer(a) {
            Offer::Install => (IconName::Download, install.to_owned(), Look::Calm, false),
            Offer::Update(_, to) => (
                IconName::CircleArrowUp,
                trf!("v{to} in the play bar", to = to),
                Look::Plain,
                true,
            ),
            Offer::UpdateHere(_, to) => (
                IconName::CircleArrowUp,
                trf!("Update to v{to}", to = to),
                Look::Calm,
                false,
            ),
            Offer::Separate(v) => (
                IconName::TriangleAlert,
                trf!("Your import v{version} has this id", version = v),
                Look::Plain,
                true,
            ),
            Offer::Failed => (
                IconName::RotateCw,
                tr("Failed – Retry").to_owned(),
                Look::Danger,
                false,
            ),
            Offer::Installed(v) => (
                IconName::Check,
                trf!("Installed v{version}", version = v),
                Look::Plain,
                true,
            ),
            Offer::TooOld => (
                IconName::Download,
                tr("Needs a newer launcher").to_owned(),
                Look::Plain,
                true,
            ),
            Offer::Blocked => (
                IconName::TriangleAlert,
                tr("Missing requirements").to_owned(),
                Look::Plain,
                true,
            ),
            Offer::Queued => (
                IconName::Download,
                tr("Queued · View downloads").to_owned(),
                Look::Plain,
                false,
            ),
            Offer::Working(progress) => (IconName::Download, progress.short(), Look::Calm, true),
        };
        let offer = self.offer(a);
        let tip = match &offer {
            Offer::Separate(_) => Some(self.separate_text(a)),
            Offer::Update(from, to) => Some(trf!(
                "Installed v{from} · v{to} in the play bar",
                from = from,
                to = to
            )),
            Offer::UpdateHere(from, to) => {
                Some(trf!("Installed v{from} · Update to v{to}", from = from, to = to))
            }
            _ => None,
        };
        let button = Btn::new(SharedString::from(id), label, p)
            .height(height)
            .icon(icon)
            .look(look)
            .disabled(off)
            .fit()
            .when_some(tip, |b, tip| b.tooltip(tip));
        match offer {
            Offer::Failed => button.on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.retry_download(&target, cx);
            })),
            Offer::Queued => button.on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_page(Page::Downloads, cx);
            })),
            _ => button.on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                Browser::install(this, &target, cx);
            })),
        }
    }

    /// What can be done with an installed addon, on its own page: update it, open it in the Library, turn it on or
    /// off and uninstall it.
    pub(super) fn installed_menu(&self, a: &Addon, cx: &mut Context<Self>) -> Option<AnyElement> {
        let held =
            self.browser.game == swofty_core::game::GameId::F1Manager24 && self.manager_room_holds(&a.id);
        let (version, newer) = match self.offer(a) {
            Offer::Installed(v) => (v, None),
            Offer::Update(from, to) | Offer::UpdateHere(from, to) => (from, (!held).then_some(to)),
            _ => return None,
        };
        let m = self.lib().addons.iter().find(|m| m.manifest.id == a.id)?;
        let p = palette(cx);
        let (id, name, on) = (a.id.clone(), m.manifest.name.clone(), m.enabled);
        let listed = self.lib().listed().any(|m| m.manifest.id == a.id);
        let shader_only = m.manifest.is_shader_only();
        let switchable = !m.locked && !self.vanilla() && !shader_only;
        let removable = !m.locked && m.source != Source::Builtin;
        let shell = cx.entity().downgrade();
        let button = Button::new("browser-detail-installed")
            .outline()
            .h(px(52.))
            .w(px(260.))
            .icon(match newer {
                Some(_) => IconName::CircleArrowUp,
                None => IconName::Check,
            })
            .label(trf!("Installed v{version}", version = version))
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                if let Some(to) = &newer {
                    let (shell, id) = (shell.clone(), id.clone());
                    menu = menu.item(
                        PopupMenuItem::new(trf!("Update to v{to}", to = to))
                            .icon(IconName::CircleArrowUp)
                            .on_click(move |_, _, cx| {
                                shell.update(cx, |s, cx| Browser::install(s, &id, cx)).ok();
                            }),
                    );
                }
                if listed {
                    let (shell, id) = (shell.clone(), id.clone());
                    menu = menu.item(
                        PopupMenuItem::new(tr("Open in Library"))
                            .icon(IconName::Library)
                            .on_click(move |_, _, cx| {
                                shell.update(cx, |s, cx| s.open_in_library(&id, cx)).ok();
                            }),
                    );
                }
                if !shader_only {
                    let (shell, id) = (shell.clone(), id.clone());
                    menu = menu.item(
                        PopupMenuItem::new(if on { tr("Turn off") } else { tr("Turn on") })
                            .icon(IconName::Power)
                            .disabled(!switchable)
                            .on_click(move |_, window, cx| {
                                shell
                                    .update(cx, |s, cx| s.set_addon_enabled(&id, !on, window, cx))
                                    .ok();
                            }),
                    );
                }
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
            });
        Some(button.into_any_element())
    }

    fn open_in_library(&mut self, id: &str, cx: &mut Context<Self>) {
        self.navigation.highlight = Some((id.to_owned(), std::time::Instant::now()));
        self.open_page(Page::Addons, cx);
    }

    /// The install button, reading `install` while the addon can be installed.
    pub(super) fn offer_button_as(
        &self,
        a: &Addon,
        id: String,
        install: &str,
        cx: &mut Context<Self>,
    ) -> Button {
        let target = a.id.clone();
        let button = Button::new(SharedString::from(id)).tap_sm();
        let button = match self.offer(a) {
            Offer::Install => calm_button(button, palette(cx), cx)
                .icon(IconName::Download)
                .label(install.to_owned()),
            Offer::Update(from, to) => {
                return button
                    .outline()
                    .icon(IconName::CircleArrowUp)
                    .label(trf!(
                        "Installed v{from} · v{to} in the play bar",
                        from = from,
                        to = to
                    ))
                    .disabled(true);
            }
            Offer::UpdateHere(from, to) => {
                let label = trf!("Installed v{from} · Update to v{to}", from = from, to = to);
                button.outline().icon(IconName::CircleArrowUp).label(label)
            }
            Offer::Separate(v) => {
                let tip = SharedString::from(self.separate_text(a));
                return button
                    .outline()
                    .icon(IconName::TriangleAlert)
                    .label(trf!("Your import v{version} has this id", version = v))
                    .tooltip(tip)
                    .disabled(true);
            }
            Offer::Failed => {
                return button
                    .danger()
                    .icon(IconName::RotateCw)
                    .label(tr("Failed – Retry"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.retry_download(&target, cx);
                    }));
            }
            Offer::Installed(v) => {
                return button
                    .outline()
                    .icon(IconName::Check)
                    .label(trf!("Installed v{version}", version = v))
                    .disabled(true);
            }
            Offer::TooOld => {
                return button
                    .outline()
                    .label(tr("Needs a newer launcher"))
                    .disabled(true);
            }
            Offer::Blocked => {
                return button
                    .outline()
                    .icon(IconName::TriangleAlert)
                    .label(tr("Missing requirements"))
                    .disabled(true);
            }
            Offer::Queued => {
                return button
                    .outline()
                    .label(tr("Queued · View downloads"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_page(Page::Downloads, cx);
                    }));
            }
            Offer::Working(progress) => {
                return calm_button(button, palette(cx), cx)
                    .loading(true)
                    .label(progress.short())
                    .disabled(true);
            }
        };
        button.on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            Browser::install(this, &target, cx);
        }))
    }
}

/// The line an installed addon shows where its install button would be.
pub(super) fn got(p: Palette) -> Div {
    gpui_kit::component::h_flex()
        .h(px(38.))
        .gap(px(6.))
        .items_center()
        .flex_shrink_0()
        .text_size(font_px(14.))
        .text_color(p.text_muted)
        .child(
            gpui_kit::component::Icon::new(IconName::CircleCheck)
                .size(px(16.))
                .text_color(p.success),
        )
        .child(tr("Installed"))
}

/// What the Addon Browser offers for an addon that stands at `standing`, with the copy installed under
/// its id when there is one: an import keeps its id to itself, and the page itself updates a version
/// the player skipped, which the play bar doesn't.
pub(super) fn browser_offer(
    standing: Offer,
    installed: Option<(crate::services::library::Source, semver::Version)>,
    skipped: bool,
) -> Offer {
    use crate::services::library::Source;
    match (standing, installed) {
        (_, Some((Source::Importer, version))) => Offer::Separate(version),
        (Offer::Update(from, to), Some(_)) if skipped => Offer::UpdateHere(from, to),
        (offer, _) => offer,
    }
}

/// Where an addon stands for this launcher: `offered` is the newest version it can install, `installed`
/// the version it has, and `blocked` whether the requirements of `offered` can't all be met.
pub(super) fn standing(
    offered: Option<&catalog::Version>,
    installed: Option<semver::Version>,
    blocked: impl FnOnce() -> bool,
) -> Offer {
    match (offered, installed) {
        (Some(v), Some(m)) if v.version > m => Offer::Update(m, v.version.clone()),
        (_, Some(m)) => Offer::Installed(m),
        (Some(_), None) if blocked() => Offer::Blocked,
        (Some(_), None) => Offer::Install,
        (None, None) => Offer::TooOld,
    }
}

impl Browser {
    /// What installing the version of `a` this launcher would get also
    /// installs, from the requirements the registry lists; none when it doesn't
    /// list them all.
    pub(super) fn requirements(&self, library: &Library, a: &Addon) -> Option<swofty_core::Result<Plan>> {
        let launcher = current_version();
        let v = a.offered(&launcher)?;
        // An unknown root requirement list can never produce a complete preview.
        v.requires.as_ref()?;
        let builtin: BTreeSet<&str> = library
            .addons
            .iter()
            .filter(|x| x.source == Source::Builtin)
            .map(|x| x.manifest.id.as_str())
            .collect();
        let have = Have::new(library.addons.iter().map(|x| &x.manifest), |id| {
            builtin.contains(id)
        });
        requires::preview(a, v, &self.addons, &have, &launcher)
    }
}

impl Offer {
    fn slot(&self) -> f32 {
        match self {
            Self::Install => 0.,
            Self::Installed(_) => 1.,
            Self::Update(..) | Self::UpdateHere(..) => 2.,
            Self::Separate(_) => 3.,
            Self::TooOld => 4.,
            Self::Queued => 5.,
            Self::Working(_) => 6.,
            Self::Failed => 7.,
            Self::Blocked => 8.,
        }
    }
}
