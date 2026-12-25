//! Shared profiles in the launcher: sharing the active profile behind a link and updating that link from it, and adding
//! the profile a `swofty://profile/<code>` link opens, or bringing the one added from it up to date.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::shares::{self, Shared, Snapshot};
use swofty_core::game::GameId;
use swofty_core::manifest::AddonOption;
use swofty_core::online::server::api::ApiError;
use swofty_core::profile::ShareLink;
use swofty_i18n::{tr, trf, trn};

use crate::features::browser::Browser;
use crate::services::library::Source;
use crate::shell::Shell;
use crate::shell::notices::{Notification, Notify};
use crate::ui::Answers;
use crate::ui::format;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::palette;

const CATALOG_TICK: Duration = Duration::from_millis(250);
const CATALOG_WAITS: usize = 120;

/// One Addon Browser addon of a shared profile as the dialog that adds it lists it.
#[derive(Clone)]
struct Row {
    name: String,
    state: String,
    download: Option<u64>,
}

fn rows(shared: &Shared, installed: &HashSet<String>) -> Vec<Row> {
    shared
        .browser_addons()
        .map(|e| {
            let name = e.name.clone().unwrap_or_else(|| e.id.clone());
            if installed.contains(&e.id) {
                return Row {
                    name,
                    state: tr("Installed").to_owned(),
                    download: None,
                };
            }
            if e.gone() {
                return Row {
                    name,
                    state: tr("No longer on the Addon Browser").to_owned(),
                    download: None,
                };
            }
            let size = e.size.unwrap_or_default();
            Row {
                name,
                state: format::size(size),
                download: Some(size),
            }
        })
        .collect()
}

/// What adding the shared profile downloads, in words.
fn download_line(rows: &[Row], builtins: bool) -> String {
    let count = rows.iter().filter(|r| r.download.is_some()).count();
    let total: u64 = rows.iter().filter_map(|r| r.download).sum();
    let downloads = match count {
        0 => tr("Every addon is installed already.").to_owned(),
        n => trf!(
            "{downloads}, {size} in all.",
            downloads = trn(n, "{count} addon downloads", "{count} addons download"),
            size = format::size(total)
        ),
    };
    match builtins {
        true => trf!(
            "{downloads} The settings of the addons and of the built-in addons come with it.",
            downloads = downloads
        ),
        false => trf!(
            "{downloads} The settings of the addons come with it.",
            downloads = downloads
        ),
    }
}

fn failure(e: &ApiError) -> String {
    match e.status {
        0 => tr("Couldn't reach the server. Check your connection and try again.").to_owned(),
        _ => e.message.clone(),
    }
}

fn row_element(row: &Row, p: crate::ui::theme::Palette) -> impl IntoElement {
    h_flex()
        .w_full()
        .gap(px(16.))
        .py(px(6.))
        .border_b_1()
        .border_color(p.border_variant)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(font_px(14.))
                .text_color(p.text)
                .child(row.name.clone()),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(font_px(13.))
                .text_color(if row.download.is_some() {
                    p.text
                } else {
                    p.text_muted
                })
                .child(row.state.clone()),
        )
}

impl Shell {
    /// The active profile as [`shares::snapshot`] shares it, titled `title`, and the names of the addons it leaves
    /// out because they aren't on the Addon Browser.
    fn share_snapshot(&self, title: &str) -> (Snapshot, Vec<String>) {
        let lib = self.lib();
        let builtin: HashSet<&str> = lib
            .addons
            .iter()
            .filter(|a| a.source == Source::Builtin)
            .map(|a| a.manifest.id.as_str())
            .collect();
        let installed: HashMap<&str, (&str, String)> = lib
            .addons
            .iter()
            .map(|a| {
                let m = &a.manifest;
                (m.id.as_str(), (m.name.as_str(), m.version.to_string()))
            })
            .collect();
        let declared: HashMap<&str, &[AddonOption]> = lib
            .addons
            .iter()
            .map(|a| (a.manifest.id.as_str(), a.manifest.options.as_slice()))
            .collect();
        let (snapshot, left_out) = shares::snapshot(
            &lib.profile,
            self.games.active.id(),
            title,
            |id| builtin.contains(id),
            |id| self.browser.find(id).is_some_and(|a| !a.coop_only),
            |id| installed.get(id).map(|(_, v)| v.clone()),
            |id| declared.get(id).copied(),
        );
        let names = left_out
            .iter()
            .map(|id| {
                installed
                    .get(id.as_str())
                    .map_or_else(|| id.clone(), |(n, _)| (*n).to_owned())
            })
            .collect();
        (snapshot, names)
    }

    fn share_alert(&self, title: String, text: String, window: &mut Window, cx: &mut Context<Self>) {
        window.open_alert_dialog(cx, move |alert, _, _| {
            alert.title(title.clone()).description(text.clone())
        });
    }

    /// Shares the active profile behind a link, or updates the link it is shared at: asks for the link's title, says
    /// which addons go in and which can't, and copies the link once the server has it.
    pub(crate) fn share_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let profile = self.lib().profile.clone();
        if profile.is_vanilla() {
            return;
        }
        if self.account.session.is_none() {
            window.notify(
                Notification::info(tr(
                    "Sign in to share a profile. The link stays tied to your account.",
                )),
                cx,
            );
            self.open_login_sheet(cx);
            return;
        }
        if self.browser.game != self.games.active || self.browser.addons.is_empty() {
            Browser::fetch_catalog(self, cx);
            window.notify(
                Notification::info(tr("The Addon Browser is still loading. Share again in a moment.")),
                cx,
            );
            return;
        }
        let owned = profile.share.clone().filter(|s| s.mine);
        let initial = owned
            .as_ref()
            .map(|s| s.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| profile.name.clone());
        let (probe, left_out) = self.share_snapshot(&initial);
        if !shares::worth_sharing(&probe) {
            self.share_alert(
                tr("Nothing to share yet").to_owned(),
                tr("Only addons from the Addon Browser can be shared. Turn one on in this profile, then share it.")
                    .to_owned(),
                window,
                cx,
            );
            return;
        }
        let count = probe.addons.iter().filter(|e| !e.builtin).count();
        let name = profile.name.clone();
        let title = match &owned {
            Some(_) => trf!("Update the link of {name}", name = name),
            None => trf!("Share {name}", name = name),
        };
        let description = match &owned {
            Some(_) => trf!(
                "The link gets {name} as it is now. Everyone who opens it from now on gets this version.",
                name = name
            ),
            None => trf!(
                "Anyone with the link can add {name} as a profile of their own. The link stays tied to {name}: share it again after a change to update what the link holds.",
                name = name
            ),
        };
        let summary = trf!(
            "{addons} from the Addon Browser go in, with their settings and the settings of your built-in addons.",
            addons = trn(count, "{count} addon", "{count} addons")
        );
        let left = (!left_out.is_empty()).then(|| {
            trf!(
                "Left out, because they aren't on the Addon Browser: {names}.",
                names = left_out.join(", ")
            )
        });
        let link = owned.as_ref().map(|s| shares::page_url(&s.code));
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("A title for the link"))
                .default_value(initial.clone())
        });
        let shell = cx.entity().downgrade();
        let focus = Cell::new(true);
        window.open_alert_dialog(cx, move |alert, window, cx| {
            if focus.replace(false) {
                input.update(cx, |s, cx| s.focus(window, cx));
            }
            let p = palette(cx);
            let (input, shell, name) = (input.clone(), shell.clone(), name.clone());
            let ok = match link {
                Some(_) => tr("Update link"),
                None => tr("Share and copy link"),
            };
            let answers = match link.clone() {
                Some(link) => {
                    let stop = shell.clone();
                    Answers::new(ok)
                        .or("share-copy", move |b| {
                            b.label(tr("Copy link")).on_click(move |_, window, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                                window.notify(Notification::success(tr("Link copied")), cx);
                                window.close_dialog(cx);
                            })
                        })
                        .or("share-stop", move |b| {
                            b.danger()
                                .label(tr("Stop sharing"))
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    stop.update(cx, |s, cx| s.confirm_stop_sharing(window, cx)).ok();
                                })
                        })
                }
                None => Answers::new(ok),
            };
            alert
                .width(px(560.))
                .title(title.clone())
                .description(description.clone())
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(10.))
                        .child(Input::new(&input))
                        .child(
                            div()
                                .text_size(font_px(13.))
                                .text_color(p.text_muted)
                                .child(summary.clone()),
                        )
                        .when_some(left.clone(), |d, left| {
                            d.child(div().text_size(font_px(13.)).text_color(p.warning).child(left))
                        })
                        .when_some(link.clone(), |d, link| {
                            d.child(div().text_size(font_px(13.)).text_color(p.accent_hi).child(link))
                        }),
                )
                .footer(answers)
                .on_ok(move |_, window, cx| {
                    let title = shares::title_of(input.read(cx).value().trim());
                    if title.is_empty() {
                        window.notify(Notification::error(tr("Give the link a title.")), cx);
                        return false;
                    }
                    let name = name.clone();
                    shell
                        .update(cx, |s, cx| s.send_share(name, title, window, cx))
                        .ok();
                    true
                })
        });
    }

    fn send_share(&mut self, name: String, title: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(token) = self.account.session.as_ref().map(|s| s.token.clone()) else {
            self.open_login_sheet(cx);
            return;
        };
        if self.lib().profile.name != name {
            return;
        }
        let (snapshot, _) = self.share_snapshot(&title);
        let owned = self
            .lib()
            .profile
            .share
            .clone()
            .filter(|s| s.mine)
            .map(|s| s.code);
        let code = owned.clone();
        cx.spawn_in(window, async move |this, cx| {
            let sent = cx
                .background_executor()
                .spawn(async move {
                    match &code {
                        Some(code) => shares::replace(&token, code, &snapshot),
                        None => shares::create(&token, &snapshot),
                    }
                })
                .await;
            this.update_in(cx, |s, window, cx| s.finish_share(&name, owned, sent, window, cx))
                .ok();
        })
        .detach();
    }

    fn set_share_link(
        &mut self,
        name: &str,
        link: Option<ShareLink>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let saved = self.game_store().replace_profile(name, |p| {
            p.share = link;
            Ok(())
        });
        self.reload_lib(cx);
        saved.map_err(|e| {
            crate::app::app_log::action("save the profile's link").failed(&e);
            e.to_string()
        })
    }

    fn finish_share(
        &mut self,
        name: &str,
        owned: Option<String>,
        sent: Result<Shared, ApiError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match sent {
            Ok(shared) => {
                let link = ShareLink {
                    code: shared.code.clone(),
                    mine: true,
                    title: shared.title.clone(),
                };
                if let Err(e) = self.set_share_link(name, Some(link), cx) {
                    window.notify(Notification::error(e), cx);
                }
                cx.write_to_clipboard(ClipboardItem::new_string(shared.link()));
                let text = match owned {
                    Some(_) => trf!(
                        "Updated the link of {name}. It's copied, ready to paste.",
                        name = name
                    ),
                    None => trf!("Shared {name}. The link is copied, ready to paste.", name = name),
                };
                window.notify(Notification::success(text), cx);
            }
            Err(e) if e.status == 401 => {
                window.notify(
                    Notification::warning(tr("Your sign-in ran out. Sign in again, then share.")),
                    cx,
                );
                self.open_login_sheet(cx);
            }
            Err(e) if e.status == 404 && owned.is_some() => {
                self.set_share_link(name, None, cx).ok();
                window.notify(
                    Notification::warning(trf!(
                        "The link of {name} was taken down. Share {name} again for a new link.",
                        name = name
                    )),
                    cx,
                );
            }
            Err(e) if e.status == 403 => window.notify(
                Notification::error(tr(
                    "Another account shared this link. Sign in with that account to update it.",
                )),
                cx,
            ),
            Err(e) => {
                crate::app::app_log::action("share profile").failed(&e.message);
                window.notify(
                    Notification::error(failure(&e)).title(trf!("Couldn't share {name}", name = name)),
                    cx,
                );
            }
        }
    }

    fn confirm_stop_sharing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.lib().profile.name.clone();
        let Some(code) = self
            .lib()
            .profile
            .share
            .clone()
            .filter(|s| s.mine)
            .map(|s| s.code)
        else {
            return;
        };
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, name, code) = (shell.clone(), name.clone(), code.clone());
            alert
                .title(trf!("Stop sharing {name}?", name = name.clone()))
                .description(tr(
                    "The link stops working. Profiles that others added from it stay as they are.",
                ))
                .footer(Answers::danger(tr("Stop sharing")))
                .on_ok(move |_, window, cx| {
                    let (name, code) = (name.clone(), code.clone());
                    shell
                        .update(cx, |s, cx| s.stop_sharing(name, code, window, cx))
                        .ok();
                    true
                })
        });
    }

    fn stop_sharing(&mut self, name: String, code: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(token) = self.account.session.as_ref().map(|s| s.token.clone()) else {
            self.open_login_sheet(cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { shares::remove(&token, &code) })
                .await;
            this.update_in(cx, |s, window, cx| match done {
                Ok(()) => {
                    s.set_share_link(&name, None, cx).ok();
                    window.notify(
                        Notification::success(trf!("Stopped sharing {name}", name = name)),
                        cx,
                    );
                }
                Err(e) if e.status == 404 => {
                    s.set_share_link(&name, None, cx).ok();
                }
                Err(e) => {
                    crate::app::app_log::action("stop sharing").failed(&e.message);
                    window.notify(
                        Notification::error(failure(&e)).title(tr("Couldn't stop sharing")),
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    /// Opens the shared profile `code` from a link: the game it is for, then the question of adding it.
    pub(crate) fn open_share(&mut self, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !shares::valid_code(code) {
            return;
        }
        let code = code.to_owned();
        let token = self.account.session.as_ref().map(|s| s.token.clone());
        cx.spawn_in(window, async move |this, cx| {
            let fetched = cx
                .background_executor()
                .spawn(async move { shares::fetch(&code, token.as_deref()) })
                .await;
            this.update_in(cx, |s, window, cx| match fetched {
                Ok(shared) => s.show_shared(shared, window, cx),
                Err(e) => {
                    crate::app::app_log::action("open shared profile").failed(&e.message);
                    s.share_alert(
                        tr("Couldn't open the shared profile").to_owned(),
                        failure(&e),
                        window,
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    fn show_shared(&mut self, shared: Shared, window: &mut Window, cx: &mut Context<Self>) {
        let Some(game) = GameId::parse(&shared.game) else {
            self.share_alert(
                tr("Couldn't open the shared profile").to_owned(),
                tr("It is for a game this launcher doesn't know yet. Update Swofty Launcher, then open the link again.")
                    .to_owned(),
                window,
                cx,
            );
            return;
        };
        if !self.games.offered().contains(&game) {
            self.share_alert(
                tr("Couldn't open the shared profile").to_owned(),
                trf!(
                    "It is for {game}. Set {game} up in Swofty Launcher, then open the link again.",
                    game = game.info().name
                ),
                window,
                cx,
            );
            return;
        }
        self.show_game_then(game, window, cx, move |s, window, cx| {
            s.ask_shared_when_listed(game, shared, window, cx)
        });
    }

    /// Asks about the shared profile once the Addon Browser lists `game`'s addons, which its downloads need.
    fn ask_shared_when_listed(
        &mut self,
        game: GameId,
        shared: Shared,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.browser.game == game && !self.browser.addons.is_empty() {
            self.ask_shared(shared, window, cx);
            return;
        }
        Browser::fetch_catalog(self, cx);
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..CATALOG_WAITS {
                cx.background_executor().timer(CATALOG_TICK).await;
                match this.update(cx, |s, _| s.browser.game == game && !s.browser.addons.is_empty()) {
                    Ok(false) => {}
                    _ => break,
                }
            }
            this.update_in(cx, |s, window, cx| {
                if s.games.active != game {
                    return;
                }
                if s.browser.game != game || s.browser.addons.is_empty() {
                    s.share_alert(
                        tr("Couldn't open the shared profile").to_owned(),
                        tr("The Addon Browser didn't load, so the addons can't download. Check your connection, then open the link again.")
                            .to_owned(),
                        window,
                        cx,
                    );
                    return;
                }
                s.ask_shared(shared, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// The profile of the active game tied to `code`, with whether this player shared it.
    fn tied_profile(&self, code: &str) -> Option<(String, bool)> {
        let store = self.game_store();
        self.lib().profiles.iter().filter(|i| !i.vanilla()).find_map(|i| {
            let link = store.profile(&i.name).ok()?.share?;
            (link.code == code).then(|| (i.name.clone(), link.mine))
        })
    }

    /// The ids of the active game's installed addons.
    fn active_addon_ids(&self) -> HashSet<String> {
        self.lib().addons.iter().map(|a| a.manifest.id.clone()).collect()
    }

    fn ask_shared(&mut self, shared: Shared, window: &mut Window, cx: &mut Context<Self>) {
        match self.tied_profile(&shared.code) {
            Some((name, true)) => self.share_alert(
                trf!("{name} is shared at this link", name = name),
                tr("Update the link from the profile menu on the Library page.").to_owned(),
                window,
                cx,
            ),
            Some((name, false)) => self.ask_update_shared(shared, name, window, cx),
            None => self.ask_add_shared(shared, window, cx),
        }
    }

    fn shared_body(&self, shared: &Shared) -> (Vec<Row>, String) {
        let rows = rows(shared, &self.active_addon_ids());
        let builtins = shared.addons.iter().any(|e| e.builtin);
        let line = download_line(&rows, builtins);
        (rows, line)
    }

    fn ask_add_shared(&mut self, shared: Shared, window: &mut Window, cx: &mut Context<Self>) {
        let (rows, line) = self.shared_body(&shared);
        let taken: HashSet<String> = self
            .lib()
            .profiles
            .iter()
            .map(|i| i.name.to_ascii_lowercase())
            .collect();
        let initial = shares::profile_name(&shared.title, |n| taken.contains(&n.to_ascii_lowercase()));
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("my-profile")
                .default_value(initial)
        });
        let shell = cx.entity().downgrade();
        let shared = Rc::new(shared);
        let what = match self.profile_locked() {
            false => tr(
                "It becomes a new profile, and the launcher switches to it right away. Your other profiles don't change.",
            ),
            true => tr(
                "It becomes a new profile, which you can pick in the profile menu once the game has closed. Your other profiles don't change.",
            ),
        };
        let what = match self.prefs.use_profiles {
            true => what.to_owned(),
            false => trf!("{what} Use profiles gets turned on in Settings.", what = what),
        };
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let p = palette(cx);
            let (input, shell, shared) = (input.clone(), shell.clone(), shared.clone());
            let by = match shared.owner.name.is_empty() {
                true => what.clone(),
                false => trf!(
                    "Shared by {owner}. {what}",
                    owner = shared.owner.name.clone(),
                    what = what.clone()
                ),
            };
            alert
                .width(px(560.))
                .title(trf!("Add {title}", title = shared.title.clone()))
                .description(by)
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(10.))
                        .child(
                            v_flex()
                                .id("shared-addons")
                                .w_full()
                                .max_h(px(260.))
                                .overflow_y_scroll()
                                .children(rows.iter().map(|r| row_element(r, p))),
                        )
                        .child(
                            div()
                                .text_size(font_px(13.))
                                .text_color(p.text_muted)
                                .child(line.clone()),
                        )
                        .child(
                            div()
                                .text_size(font_px(13.))
                                .text_color(p.text_muted)
                                .child(tr("Profile name: letters, digits, - and _")),
                        )
                        .child(Input::new(&input)),
                )
                .footer(Answers::new(tr("Add profile")))
                .on_ok(move |_, window, cx| {
                    let name = input.read(cx).value().trim().to_owned();
                    if !swofty_core::profile::valid_new_name(&name) {
                        window.notify(
                            Notification::error(tr(
                                "A profile name is letters, digits, - and _, and can't start with -.",
                            )),
                            cx,
                        );
                        return false;
                    }
                    shell
                        .update(cx, |s, cx| s.take_shared(&shared, &name, false, window, cx))
                        .unwrap_or(false)
                })
        });
    }

    fn ask_update_shared(
        &mut self,
        shared: Shared,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (rows, line) = self.shared_body(&shared);
        let shell = cx.entity().downgrade();
        let shared = Rc::new(shared);
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let p = palette(cx);
            let (shell, shared, name) = (shell.clone(), shared.clone(), name.clone());
            let again = (shell.clone(), shared.clone());
            alert
                .width(px(560.))
                .title(trf!("Update {name}", name = name.clone()))
                .description(trf!(
                    "{name} was added from this link. Updating gives it what the link holds now: these addons in this order, with their settings. Addons you added yourself stay installed and are turned off.",
                    name = name.clone()
                ))
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(10.))
                        .child(
                            v_flex()
                                .id("shared-addons")
                                .w_full()
                                .max_h(px(260.))
                                .overflow_y_scroll()
                                .children(rows.iter().map(|r| row_element(r, p))),
                        )
                        .child(
                            div()
                                .text_size(font_px(13.))
                                .text_color(p.text_muted)
                                .child(line.clone()),
                        ),
                )
                .footer(Answers::new(trf!("Update {name}", name = name.clone())).or(
                    "shared-add-new",
                    move |b| {
                        b.label(tr("Add as a new profile")).on_click(move |_, window, cx| {
                            let (shell, shared) = again.clone();
                            window.close_dialog(cx);
                            shell
                                .update(cx, |s, cx| s.ask_add_shared((*shared).clone(), window, cx))
                                .ok();
                        })
                    },
                ))
                .on_ok(move |_, window, cx| {
                    shell
                        .update(cx, |s, cx| s.take_shared(&shared, &name, true, window, cx))
                        .unwrap_or(false)
                })
        });
    }

    /// Adds the shared profile as the profile `name`, or with `update` gives it to the profile `name` added from it
    /// before; then makes it the active profile and downloads the addons it lacks. False when nothing changed.
    fn take_shared(
        &mut self,
        shared: &Shared,
        name: &str,
        update: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.data_move_locked() {
            return false;
        }
        let game = GameId::parse(&shared.game);
        if game != Some(self.games.active) {
            window.notify(
                Notification::warning(trf!(
                    "This shared profile is for {game}. Switch to {game}, then open the link again.",
                    game = game.map_or(shared.game.as_str(), |g| g.info().name)
                )),
                cx,
            );
            return false;
        }
        let active = name == self.lib().profile.name;
        if update && active && self.profile_locked() {
            window.notify(
                Notification::warning(trf!("Close the game before updating {name}.", name = name)),
                cx,
            );
            return false;
        }
        let store = self.game_store();
        let builtin: HashSet<String> = self
            .lib()
            .addons
            .iter()
            .filter(|a| a.source == Source::Builtin)
            .map(|a| a.manifest.id.clone())
            .collect();
        let installed = self.active_addon_ids();
        let declared: HashMap<String, Vec<AddonOption>> = self
            .lib()
            .addons
            .iter()
            .map(|a| (a.manifest.id.clone(), a.manifest.options.clone()))
            .collect();
        if !update && let Err(e) = store.create_profile(name, None) {
            window.notify(Notification::error(e.to_string()), cx);
            return false;
        }
        let applied = store.replace_profile(name, |p| {
            shares::apply(
                p,
                shared,
                |id| builtin.contains(id),
                |id| installed.contains(id),
                |id| declared.get(id).map(Vec::as_slice),
            );
            Ok(())
        });
        if let Err(e) = applied {
            crate::app::app_log::action("add shared profile").failed(&e);
            if !update && let Err(e) = store.delete_new_profile(name) {
                crate::app::app_log::action("remove the empty shared profile").failed(&e);
            }
            window.notify(Notification::error(e.to_string()), cx);
            return false;
        }
        if !self.prefs.use_profiles {
            self.set_use_profiles(true, window, cx);
        }
        let switched = !active && !self.profile_locked();
        match switched {
            true => self.switch_profile(name, window, cx),
            false => self.reload_lib(cx),
        }
        let missing: Vec<String> = shared
            .browser_addons()
            .filter(|e| !installed.contains(&e.id) && !e.gone())
            .map(|e| e.id.clone())
            .collect();
        let unavailable = self.queue_shared(&missing, cx);
        if !update {
            let code = shared.code.clone();
            cx.background_executor()
                .spawn(async move {
                    if let Err(e) = shares::installed(&code) {
                        eprintln!("swofty-launcher: couldn't count the install of {code}: {e}");
                    }
                })
                .detach();
        }
        let queued = missing.len() - unavailable.len();
        let done = match (update, queued) {
            (false, 0) => trf!("Added {name}", name = name),
            (true, 0) => trf!("Updated {name}", name = name),
            (false, n) => trf!(
                "Added {name}. {downloads}",
                name = name,
                downloads = trn(n, "Downloading {count} addon.", "Downloading {count} addons.")
            ),
            (true, n) => trf!(
                "Updated {name}. {downloads}",
                name = name,
                downloads = trn(n, "Downloading {count} addon.", "Downloading {count} addons.")
            ),
        };
        let note = match switched || active {
            true => Notification::success(done),
            false => Notification::success(trf!(
                "{done} Pick it in the profile menu once the game has closed.",
                done = done
            )),
        };
        window.notify(note, cx);
        if !unavailable.is_empty() {
            window.notify(
                Notification::warning(trf!(
                    "Couldn't queue {names}. Try again from the Addon Browser.",
                    names = unavailable.join(", ")
                ))
                .title(tr("Some addons aren't available")),
                cx,
            );
        }
        true
    }

    /// Queues the downloads of `missing`, what an addon needs first; the names of the ones that couldn't be queued.
    fn queue_shared(&mut self, missing: &[String], cx: &mut Context<Self>) -> Vec<String> {
        let mut unavailable = Vec::new();
        for id in crate::features::modpacks::queue_order(missing, &self.browser.addons) {
            if self.browser.pending(&id) {
                continue;
            }
            let found = self.browser.find(&id).map(|a| a.name.clone());
            match found {
                Some(_) if Browser::enqueue(self, &id, cx) => {}
                found => unavailable.push(found.unwrap_or(id)),
            }
        }
        unavailable
    }
}

#[cfg(test)]
mod tests {
    use super::{Row, download_line, rows};
    use std::collections::HashSet;
    use swofty_core::catalog::shares::Shared;

    fn shared() -> Shared {
        serde_json::from_value(serde_json::json!({
            "code": "k3Jd9xQa",
            "game": "f1_25",
            "title": "Swofty's setup",
            "addons": [
                {"id": "swofty.core", "builtin": true},
                {"id": "a.have", "listed": true, "name": "Have", "size": 5},
                {"id": "a.get", "listed": true, "name": "Get", "size": 3_145_728},
                {"id": "a.gone", "listed": false},
            ],
        }))
        .unwrap()
    }

    #[test]
    fn the_dialog_lists_what_is_installed_what_downloads_and_what_is_gone() {
        let installed: HashSet<String> = ["a.have".to_owned()].into();
        let listed = rows(&shared(), &installed);
        let got: Vec<(&str, &str, Option<u64>)> = listed
            .iter()
            .map(|r: &Row| (r.name.as_str(), r.state.as_str(), r.download))
            .collect();
        assert_eq!(
            got,
            vec![
                ("Have", "Installed", None),
                ("Get", "3.0 MB", Some(3_145_728)),
                ("a.gone", "No longer on the Addon Browser", None),
            ]
        );
        assert_eq!(
            download_line(&listed, true),
            "1 addon downloads, 3.0 MB in all. The settings of the addons and of the built-in addons come with it."
        );
        let all: HashSet<String> = ["a.have".to_owned(), "a.get".to_owned()].into();
        assert_eq!(
            download_line(&rows(&shared(), &all), false),
            "Every addon is installed already. The settings of the addons come with it."
        );
    }
}
