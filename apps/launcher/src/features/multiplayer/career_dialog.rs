//! The Co-op page's popups for a career's kind and addons: New career (its kind, then the addons the room server
//! takes into its set), Update addons for a saved career, and the addons only career rooms list. What they say
//! is worked out in [`super::career_set`].

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog;
use swofty_core::online::multiplayer::client as diag;
use swofty_core::online::multiplayer::types::{CareerKind, SetEntry, SetVerdict};
use swofty_i18n::{tr, trf, trn};

use super::career::{career_title, coop_room_name};
use super::career_set::{
    AddonAction, Checked, NewCareer, Rnd, Seasons, SetChange, addon_action, career_kind_line, cosmetic_line,
    dropped_names, entry_line, kind_about, kind_blocked, kind_name, left_out_reason, listed_for_rooms,
    read_offer, update_candidates,
};
use super::model::Start;
use super::room_dialog::{dialog_card, dialog_close};
use super::state::RoomDialog;
use crate::shell::Shell;
use crate::shell::notices::{self, Notification};
use crate::ui::format::capitalised;
use crate::ui::scale::{Hit, px};
use crate::ui::theme::Palette;
use crate::ui::{Callout, Field, Pill, badge, label};

/// What a popup says when it can't ask: no game folder, or no sign-in.
fn cant_ask(dir: Option<&std::path::Path>) -> String {
    match dir {
        None => tr("F1 25 was not found. Locate it from the play bar first."),
        Some(_) => tr("Sign in to start or update a career."),
    }
    .to_owned()
}

impl Shell {
    pub(super) fn room_token(&self) -> Option<String> {
        self.account.session.as_ref().map(|s| s.token.clone())
    }

    pub(super) fn game_dir(&self) -> Option<std::path::PathBuf> {
        self.game.install.as_ref().map(|i| i.dir.clone())
    }

    /// Opens the New career popup and reads what it offers off the UI thread.
    pub(super) fn career_new_open(&mut self, cx: &mut Context<Self>) {
        if self.rooms.busy() {
            return;
        }
        self.rooms.dialog = Some(RoomDialog::NewCareer);
        self.rooms.error = None;
        self.rooms.new_career = NewCareer::default();
        let (Some(token), Some(dir)) = (self.room_token(), self.game_dir()) else {
            self.rooms.new_career.offered = Some(Err(cant_ask(self.game_dir().as_deref())));
            cx.notify();
            return;
        };
        let (store, profile) = (self.store.clone(), self.library.profile.name.clone());
        cx.spawn(async move |this, cx| {
            let offered = cx
                .background_executor()
                .spawn(async move { read_offer(&store, &profile, &dir, &token) })
                .await;
            this.update(cx, |s, cx| {
                if s.rooms.dialog == Some(RoomDialog::NewCareer) && s.rooms.new_career.offered.is_none() {
                    s.rooms.new_career.offered = Some(offered);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn career_pick_kind(&mut self, kind: CareerKind, cx: &mut Context<Self>) {
        let form = &mut self.rooms.new_career;
        if form.checking {
            return;
        }
        form.kind = kind;
        form.checked = None;
        cx.notify();
    }

    /// Asks the room server what the picked kind's set would use and leave out.
    fn career_check(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.room_token() else {
            return;
        };
        let form = &mut self.rooms.new_career;
        let Some(candidates) = form.candidates().filter(|_| !form.checking) else {
            return;
        };
        let kind = form.kind;
        form.checking = true;
        form.checked = None;
        let data = self.store.root.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    diag::load(&data, Some(&token)).map_err(|e| e.to_string())?;
                    diag::check_set(&token, &candidates).map(|verdict| Checked {
                        kind,
                        candidates,
                        verdict,
                    })
                })
                .await;
            this.update(cx, |s, cx| {
                let form = &mut s.rooms.new_career;
                form.checking = false;
                if form.kind == kind {
                    form.checked = Some(result.map_err(|e| capitalised(&e)));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Opens the career room with the set the room server gave its verdict on.
    fn career_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = &self.rooms.new_career;
        if form.create_blocked().is_some() {
            return;
        }
        let Some(Ok(checked)) = &form.checked else {
            return;
        };
        let name = coop_room_name(self.account.display_name().as_deref());
        let settings =
            self.rooms
                .careers
                .new_settings(name, checked.kind, form.setup(), checked.candidates.clone());
        if let Some(settings) = settings {
            self.room_play(Start::Create(settings), window, cx);
        }
    }

    /// Opens the Update addons popup for the saved career `id`, and asks the room server what its set would
    /// become with the active profile's addons, off the UI thread.
    pub(super) fn career_addons_open(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(career) = self.rooms.careers.find(&id) else {
            return;
        };
        let kind = CareerKind::of(career.kind.as_deref()).unwrap_or_default();
        let setup = career.setup.clone();
        self.rooms.dialog = Some(RoomDialog::CareerAddons);
        self.rooms.error = None;
        self.rooms.set_change = SetChange::new(id.clone());
        let (Some(token), Some(dir)) = (self.room_token(), self.game_dir()) else {
            self.rooms.set_change.asked = Some(Err(cant_ask(self.game_dir().as_deref())));
            cx.notify();
            return;
        };
        let (store, profile) = (self.store.clone(), self.library.profile.name.clone());
        cx.spawn(async move |this, cx| {
            let asked = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    diag::load(&store.root, Some(&token)).map_err(|e| e.to_string())?;
                    let candidates = update_candidates(&store, &profile, &dir, &token, kind, setup.as_ref())?;
                    let update = diag::update_set(&token, &asked, &candidates, true)?;
                    Ok((candidates, update))
                })
                .await;
            this.update(cx, |s, cx| {
                let change = &mut s.rooms.set_change;
                if change.career_id == id && change.asked.is_none() {
                    change.asked = Some(result.map_err(|e: String| capitalised(&e)));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Records the career's new set, as the dry run showed it.
    fn career_addons_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.room_token() else {
            return;
        };
        let change = &mut self.rooms.set_change;
        let Some((candidates, _)) = change.answer().filter(|_| !change.saving) else {
            return;
        };
        let (id, candidates) = (change.career_id.clone(), candidates.clone());
        change.saving = true;
        change.error = None;
        let data = self.store.root.clone();
        cx.spawn(async move |this, cx| {
            let asked = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    diag::load(&data, Some(&token)).map_err(|e| e.to_string())?;
                    diag::update_set(&token, &asked, &candidates, false)
                })
                .await;
            this.update(cx, |s, cx| {
                let change = &mut s.rooms.set_change;
                if change.career_id != id {
                    return;
                }
                change.saving = false;
                match result {
                    Ok(update) => {
                        diag::line(format!(
                            "launcher: the career's addons are updated to set {} ({} addons, {} left out)",
                            update.rev,
                            update.verdict.uses.len(),
                            update.verdict.left_out.len()
                        ));
                        s.rooms.dialog = None;
                        s.rooms.notice = Some(trf!(
                            "The career's addons are updated. Your partner gets them the next time you play it together (set {rev}).",
                            rev = update.rev
                        ));
                        s.rooms.careers.refresh();
                    }
                    Err(e) => change.error = Some(capitalised(&e)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Installs or updates the addon `id` from the career rooms' list, with fresh download links, off the UI
    /// thread.
    fn room_addon_install(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(token) = self.room_token() else {
            return;
        };
        let list = &mut self.rooms.room_addons;
        if list.installing.is_some() {
            return;
        }
        list.installing = Some(id.clone());
        list.failed = None;
        let store = self.store.clone();
        cx.spawn(async move |this, cx| {
            let asked = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let listed = listed_for_rooms(&store, &token);
                    let launcher = swofty_core::updates::release::current_version();
                    let addon = listed
                        .iter()
                        .find(|a| a.id == asked)
                        .ok_or_else(|| tr("the room server no longer lists it").to_owned())?;
                    let v = addon
                        .offered(&launcher)
                        .ok_or_else(|| tr("no version of it works with this launcher").to_owned())?;
                    crate::app::app_log::note(&format!(
                        "installing {} {} for career rooms",
                        addon.id, v.version
                    ));
                    catalog::requires::install(&store, &listed, addon, v, &|_| {})
                        .map(|done| done.last().map(|m| format!("{} {}", m.name, m.version)))
                        .map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |s, cx| {
                s.rooms.room_addons.installing = None;
                match result {
                    Ok(done) => {
                        s.reload(cx);
                        let title = done.map_or_else(
                            || tr("Installed").to_owned(),
                            |name| trf!("Installed {name}", name = name),
                        );
                        notices::post(Notification::success(title), cx);
                    }
                    Err(e) => s.rooms.room_addons.failed = Some((id, capitalised(&e))),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The New career popup: the kinds, or the room server's verdict on the picked kind's set.
    pub(super) fn new_career_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        match &self.rooms.new_career.checked {
            Some(Ok(checked)) => self.career_verdict(checked, p, cx),
            _ => self.career_kinds(p, cx),
        }
    }

    fn career_kinds(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let form = &self.rooms.new_career;
        let next = Button::new("coop-new-next")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::ArrowRight)
            .label(tr("Next"))
            .loading(form.checking)
            .disabled(form.candidates().is_none() || form.checking || self.rooms.busy())
            .on_click(cx.listener(|this, _, _, cx| this.career_check(cx)));
        let body: AnyElement = match &form.offered {
            None => h_flex()
                .gap(px(8.))
                .items_center()
                .text_size(px(13.))
                .text_color(p.text_muted)
                .child(Spinner::new().with_size(px(14.)))
                .child(tr("Reading your addons\u{2026}"))
                .into_any_element(),
            Some(Err(why)) => Callout::error(capitalised(why)).into_any_element(),
            Some(Ok(offered)) => v_flex()
                .gap(px(10.))
                .children(CareerKind::ALL.into_iter().map(|kind| {
                    let blocked = kind_blocked(kind, offered);
                    self.kind_choice(kind, blocked, p, cx)
                }))
                .into_any_element(),
        };
        let seasons = (form.kind == CareerKind::Progressive)
            .then(|| form.offer())
            .flatten()
            .map(|o| self.season_fields(&o.seasons, p, cx));
        let failed = match &form.checked {
            Some(Err(why)) => {
                Some(Callout::error(why.clone()).title(tr("The room server didn't take this career")))
            }
            _ => None,
        };
        dialog_card(600., p)
            .child(self.career_head(
                IconName::Trophy,
                tr("New career").to_owned(),
                Some(
                    tr("Pick the kind of career. Your partner joins with the room's invite code.").to_owned(),
                ),
                p,
                cx,
            ))
            .child(body)
            .children(seasons)
            .children(failed)
            .child(self.career_foot(None, next, cx))
    }

    fn kind_choice(
        &self,
        kind: CareerKind,
        blocked: Option<String>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = self.rooms.new_career.kind == kind && blocked.is_none();
        let icon = match kind {
            CareerKind::Standard => IconName::Flag,
            CareerKind::F12026 => IconName::Sparkles,
            CareerKind::Progressive => IconName::CalendarRange,
        };
        let open = blocked.is_none();
        let muted = if open { p.text_muted } else { p.text_placeholder };
        h_flex()
            .id(SharedString::from(format!("coop-kind-{}", kind.as_str())))
            .gap(px(12.))
            .items_start()
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(if on { p.accent } else { p.border })
            .when(on, |d| d.bg(p.selected))
            .when(open, |d| {
                d.cursor_pointer().hover(move |s| s.border_color(p.accent))
            })
            .child(
                Icon::new(if open { icon } else { IconName::Lock })
                    .size(px(18.))
                    .text_color(if on { p.accent } else { muted }),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(!open, |d| d.text_color(p.text_placeholder))
                            .child(kind_name(kind)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(muted)
                            .child(kind_about(kind)),
                    )
                    .children(blocked.map(|why| {
                        div()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(p.warning)
                            .child(why)
                    })),
            )
            .when(on, |d| {
                d.child(
                    Icon::new(IconName::CircleCheck)
                        .size(px(16.))
                        .text_color(p.accent),
                )
            })
            .when(open, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| this.career_pick_kind(kind, cx)))
            })
    }

    /// Progressive's own choices: the whole career or a single season, when the addon offers one, the season
    /// it starts in, and the R&D mode of a whole career.
    fn season_fields(&self, seasons: &Seasons, p: Palette, cx: &mut Context<Self>) -> Div {
        let form = &self.rooms.new_career;
        let single = form.single();
        let picked = form.year();
        let years = &seasons.years;
        let chip = |id: String, text: String, on: bool| {
            Button::new(SharedString::from(id))
                .when(on, |b| b.primary())
                .when(!on, |b| b.outline())
                .tap_sm()
                .label(text)
        };
        let mode = h_flex()
            .gap(px(6.))
            .child(
                chip(
                    "coop-progressive-full".into(),
                    tr("Whole career").to_owned(),
                    !single,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.rooms.new_career.single = false;
                    this.rooms.new_career.checked = None;
                    cx.notify();
                })),
            )
            .child(
                chip(
                    "coop-progressive-single".into(),
                    tr("Single season").to_owned(),
                    single,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.rooms.new_career.single = true;
                    this.rooms.new_career.checked = None;
                    cx.notify();
                })),
            );
        let year_chips = h_flex()
            .flex_wrap()
            .gap(px(6.))
            .children(years.iter().map(|&year| {
                chip(
                    format!("coop-year-{year}"),
                    year.to_string(),
                    picked == Some(year),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.rooms.new_career.year = Some(year);
                    this.rooms.new_career.checked = None;
                    cx.notify();
                }))
            }));
        let season = if single {
            tr("Season")
        } else {
            tr("Starting season")
        };
        let rnd = form.rnd().map(|on| {
            let chips = h_flex().gap(px(6.)).children(Rnd::ALL.into_iter().map(|rnd| {
                chip(
                    format!("coop-rnd-{}", rnd.as_str()),
                    rnd.name().to_owned(),
                    on == rnd,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.rooms.new_career.rnd = rnd;
                    this.rooms.new_career.checked = None;
                    cx.notify();
                }))
            }));
            let about = div()
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(p.text_muted)
                .child(on.about());
            Field::new(tr("R&D"), v_flex().gap(px(6.)).child(chips).child(about))
        });
        v_flex()
            .gap(px(14.))
            .when(seasons.single, |d| d.child(Field::new(tr("Career"), mode)))
            .when(!seasons.single, |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.text_muted)
                        .child(tr("A single season needs Progressive Career 0.12.0 or later.")),
                )
            })
            .child(Field::new(season, year_chips))
            .children(rnd)
    }

    fn career_verdict(&self, checked: &Checked, p: Palette, cx: &mut Context<Self>) -> Div {
        let form = &self.rooms.new_career;
        let blocked = form.create_blocked();
        let creating = self.rooms.starting.as_deref() == Some("create");
        let create = Button::new("coop-new-create")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::Plus)
            .label(tr("Create room"))
            .loading(creating)
            .disabled(blocked.is_some() || self.rooms.busy())
            .on_click(cx.listener(|this, _, window, cx| this.career_create(window, cx)));
        let back = Button::new("coop-new-back")
            .ghost()
            .h(px(38.))
            .px(px(14.))
            .icon(IconName::ArrowLeft)
            .label(tr("Back"))
            .disabled(creating)
            .on_click(cx.listener(|this, _, _, cx| {
                this.rooms.new_career.checked = None;
                cx.notify();
            }));
        let title = match (checked.kind, form.single(), form.year()) {
            (CareerKind::Progressive, true, Some(year)) => {
                trf!("Progressive career, {year} season", year = year)
            }
            (CareerKind::Progressive, false, Some(year)) => {
                trf!("Progressive career from {year}", year = year)
            }
            (kind, ..) => trf!("{kind} career", kind = kind_name(kind)),
        };
        dialog_card(600., p)
            .child(
                self.career_head(
                    IconName::Puzzle,
                    title,
                    Some(
                        tr("The career keeps these addons for you and your partner until you update them.")
                            .to_owned(),
                    ),
                    p,
                    cx,
                ),
            )
            .child(verdict_lists(&checked.verdict, p))
            .children(blocked.filter(|b| !b.is_empty()).map(Callout::error))
            .children(self.rooms.error.clone().map(Callout::error))
            .child(self.career_foot(Some(back), create, cx))
    }

    /// The Update addons popup: what the career's set becomes with the active profile's addons, and what it
    /// drops.
    pub(super) fn set_change_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let change = &self.rooms.set_change;
        let career = self.rooms.careers.find(&change.career_id);
        let subtitle = career.map(|c| {
            let mut parts = vec![career_title(c)];
            parts.extend(career_kind_line(c));
            parts.join(" \u{00b7} ")
        });
        let update = Button::new("coop-addons-update")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::RefreshCw)
            .label(tr("Update addons"))
            .loading(change.saving)
            .disabled(change.answer().is_none() || change.saving)
            .on_click(cx.listener(|this, _, _, cx| this.career_addons_confirm(cx)));
        let first = career.is_some_and(|c| c.addons.is_none());
        let body: AnyElement = match &change.asked {
            None => h_flex()
                .gap(px(8.))
                .items_center()
                .text_size(px(13.))
                .text_color(p.text_muted)
                .child(Spinner::new().with_size(px(14.)))
                .child(tr("Asking the room server\u{2026}"))
                .into_any_element(),
            Some(Err(why)) => Callout::error(why.clone()).into_any_element(),
            Some(Ok((_, answer))) => {
                let dropped = dropped_names(&answer.dropped, answer);
                let with_data = dropped_names(&answer.dropped_with_data, answer);
                v_flex()
                    .gap(px(16.))
                    .child(verdict_lists(&answer.verdict, p))
                    .when(!dropped.is_empty(), |d| {
                        d.child(
                            v_flex()
                                .gap(px(8.))
                                .child(label(
                                    trf!("NO LONGER USED \u{00b7} {count}", count = dropped.len()),
                                    p,
                                ))
                                .child(pills(&dropped)),
                        )
                    })
                    .when(!with_data.is_empty(), |d| {
                        d.child(
                            Callout::warning(trf!(
                                "{names} kept data in this career's save. Without them that data stays behind, and the career plays on without it.",
                                names = with_data.join(", ")
                            ))
                            .title(tr("Some of these addons hold career data")),
                        )
                    })
                    .into_any_element()
            }
        };
        dialog_card(600., p)
            .child(self.career_head(
                IconName::Puzzle,
                tr("Update the career's addons").to_owned(),
                subtitle,
                p,
                cx,
            ))
            .when(first, |d| {
                d.child(
                    Callout::info(tr(
                        "This career plays your own profile's addons today. Updating gives it addons of its own: from then on you and your partner both play the career's addons, in a profile kept for it.",
                    ))
                    .icon(IconName::Info),
                )
            })
            .child(div().text_size(px(13.)).text_color(p.text_muted).child(tr(
                "The career takes the addons on in your active profile. Your partner gets the new ones the next time you play it together.",
            )))
            .child(body)
            .children(change.error.clone().map(|e| Callout::error(e).title(tr("The room server refused the update"))))
            .child(self.career_foot(None, update, cx))
    }

    /// The addons only career rooms list, with a button to install each one. Nothing shows while there are
    /// none, or the list didn't read.
    pub(super) fn room_addons_section(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let list = &self.rooms.room_addons;
        if list.list.is_empty() {
            return None;
        }
        let rows = list.list.iter().enumerate().map(|(i, addon)| {
            let have = self
                .library
                .addons
                .iter()
                .find(|m| m.manifest.id == addon.id)
                .map(|m| m.manifest.version.clone());
            let action = addon_action(addon, have.as_ref());
            let installing = list.installing.as_deref() == Some(addon.id.as_str());
            let (word, primary, enabled) = match &action {
                AddonAction::Install(_) => (tr("Install"), true, true),
                AddonAction::Update(_) => (tr("Update"), true, true),
                AddonAction::Installed => (tr("Installed"), false, false),
                AddonAction::Unavailable => (tr("Needs a newer launcher"), false, false),
            };
            let version = match (&action, &have) {
                (AddonAction::Install(v) | AddonAction::Update(v), _) => Some(v.version.to_string()),
                (_, Some(h)) => Some(h.to_string()),
                _ => None,
            };
            let id = addon.id.clone();
            let button = Button::new(SharedString::from(format!("coop-addon-{}", addon.id)))
                .when(primary, |b| b.primary())
                .when(!primary, |b| b.outline())
                .h(px(32.))
                .px(px(16.))
                .label(word)
                .loading(installing)
                .disabled(!enabled || list.installing.is_some())
                .on_click(cx.listener(move |this, _, _, cx| this.room_addon_install(id.clone(), cx)));
            let failed = list
                .failed
                .as_ref()
                .filter(|(id, _)| *id == addon.id)
                .map(|(_, why)| div().text_size(px(12.)).text_color(p.error).child(why.clone()));
            h_flex()
                .px(px(16.))
                .py(px(12.))
                .gap(px(14.))
                .items_center()
                .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
                .child(badge(IconName::Package, 36., p))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            h_flex()
                                .gap(px(8.))
                                .items_center()
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(addon.name.clone()),
                                )
                                .children(version.map(Pill::new)),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.text_muted)
                                .truncate()
                                .child(addon.summary.clone()),
                        )
                        .children(failed),
                )
                .child(button)
        });
        Some(
            v_flex()
                .gap(px(8.))
                .child(self.section_head(trf!("CO-OP ADDONS \u{00b7} {count}", count = list.list.len()), p))
                .child(div().text_size(px(13.)).text_color(p.text_muted).child(tr(
                    "Addons only Co-op careers use. A career that needs one installs it by itself, and you can install them here first.",
                )))
                .child(
                    v_flex()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(p.border)
                        .overflow_hidden()
                        .children(rows),
                )
                .into_any_element(),
        )
    }

    fn career_head(
        &self,
        icon: IconName,
        title: String,
        subtitle: Option<String>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        h_flex()
            .gap(px(14.))
            .items_center()
            .child(badge(icon, 44., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title),
                    )
                    .children(subtitle.map(|s| div().text_size(px(13.)).text_color(p.text_muted).child(s))),
            )
            .child(dialog_close(cx))
    }

    fn career_foot(&self, back: Option<Button>, primary: Button, cx: &mut Context<Self>) -> Div {
        h_flex()
            .gap(px(8.))
            .pt(px(4.))
            .children(back)
            .child(div().flex_1())
            .child(
                Button::new("coop-dialog-cancel")
                    .ghost()
                    .h(px(38.))
                    .px(px(14.))
                    .label(tr("Cancel"))
                    .on_click(cx.listener(|this, _, _, cx| this.room_close_dialog(cx))),
            )
            .child(primary)
    }
}

fn pills(names: &[String]) -> Div {
    h_flex()
        .flex_wrap()
        .gap(px(6.))
        .children(names.iter().map(|n| Pill::new(n.clone())))
}

/// The set's addons, the ones left out with why, and what the player's cosmetic addons do.
fn verdict_lists(verdict: &SetVerdict, p: Palette) -> Div {
    let uses: Vec<String> = verdict.uses.iter().map(entry_line).collect();
    let left_out = verdict
        .left_out
        .iter()
        .enumerate()
        .map(|(i, e)| left_out_row(i, e, verdict, p));
    v_flex()
        .gap(px(16.))
        .child(
            v_flex()
                .gap(px(8.))
                .child(label(trf!("USES \u{00b7} {count}", count = uses.len()), p))
                .child(if uses.is_empty() {
                    div()
                        .text_size(px(13.))
                        .text_color(p.text_muted)
                        .child(tr("No addons: F1 25 as it comes."))
                } else {
                    pills(&uses)
                }),
        )
        .when(!verdict.left_out.is_empty(), |d| {
            d.child(
                v_flex()
                    .gap(px(8.))
                    .child(label(
                        trf!("LEFT OUT \u{00b7} {count}", count = verdict.left_out.len()),
                        p,
                    ))
                    .child(
                        v_flex()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(p.warning.opacity(0.4))
                            .bg(p.warning.opacity(0.06))
                            .children(left_out),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(p.text_muted)
                            .child(trn(
                                verdict.left_out.len(),
                                "It stays off in this career for you and your partner.",
                                "They stay off in this career for you and your partner.",
                            )),
                    ),
            )
        })
        .children(cosmetic_line(verdict).map(|line| {
            h_flex()
                .gap(px(8.))
                .items_center()
                .text_size(px(12.))
                .text_color(p.text_muted)
                .child(
                    Icon::new(IconName::Palette)
                        .size(px(14.))
                        .text_color(p.text_placeholder),
                )
                .child(line)
        }))
}

fn left_out_row(i: usize, entry: &SetEntry, verdict: &SetVerdict, p: Palette) -> Div {
    h_flex()
        .px(px(12.))
        .py(px(8.))
        .gap(px(10.))
        .items_center()
        .when(i > 0, |d| d.border_t_1().border_color(p.warning.opacity(0.2)))
        .child(
            Icon::new(IconName::CircleSlash)
                .size(px(14.))
                .text_color(p.warning),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .truncate()
                .child(entry_line(entry)),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(12.))
                .text_color(p.text_muted)
                .child(left_out_reason(entry, verdict)),
        )
}
