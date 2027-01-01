use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::time::Duration;

use crate::shell::notices::{Notification, Notify};
use gpui_kit::assets::IconName;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::{self, Addon, Update};
use swofty_core::game::GameId;
use swofty_core::manifest::AddonManifest;
use swofty_i18n::{fill, tr, trf, trn};

use super::*;
use crate::services::library::{AddonItem, Library};
use crate::shell::play_bar::link;
use crate::shell::{PlayState, Shell};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

/// The updates for addons in `on` that haven't failed at the version offered in `held`, and whose
/// version the player didn't skip.
pub(super) fn due_updates<'a>(
    updates: &'a [Update],
    on: &HashSet<&str>,
    held: &BTreeMap<String, (semver::Version, String)>,
    skipped: &BTreeMap<String, semver::Version>,
) -> Vec<&'a Update> {
    updates
        .iter()
        .filter(|u| on.contains(u.id.as_str()))
        .filter(|u| held.get(&u.id).is_none_or(|(v, _)| *v != u.to.version))
        .filter(|u| skipped.get(&u.id) != Some(&u.to.version))
        .collect()
}

/// Whether the play bar updates `a`: it's on, or it's shader-only and so is in use without a switch.
pub(super) fn takes_updates(a: &AddonItem) -> bool {
    a.enabled || a.locked || a.manifest.is_shader_only()
}

/// The installed addons the play bar updates: the ones that take updates in a modded profile, or every
/// one when `off_too` is set, as the Update turned-off addons setting does.
pub(super) fn updated_addons(addons: &[AddonItem], vanilla: bool, off_too: bool) -> HashSet<&str> {
    addons
        .iter()
        .filter(|a| off_too || (!vanilla && takes_updates(a)))
        .map(|a| a.manifest.id.as_str())
        .collect()
}

/// The updates `game`'s Update all installs, from the updates found for `library`'s addons. F1 25 updates what its
/// play bar offers: the addons on in the active profile or shader-only, or every one with `off_too`, less the
/// versions that failed (`held`) or were skipped. A game with its own store updates every addon whose Library row
/// offers Update: each one it lists with a newer version, in a modded profile.
pub(super) fn game_due<'a>(
    game: GameId,
    library: &Library,
    updates: &'a [Update],
    held: &BTreeMap<String, (semver::Version, String)>,
    skipped: &BTreeMap<String, semver::Version>,
    off_too: bool,
) -> Vec<&'a Update> {
    let vanilla = library.profile.is_vanilla();
    if swofty_core::games::def(game).addons.is_none() {
        let on = updated_addons(&library.addons, vanilla, off_too);
        return due_updates(updates, &on, held, skipped);
    }
    if vanilla {
        return Vec::new();
    }
    let listed: HashSet<&str> = library.listed().map(|a| a.manifest.id.as_str()).collect();
    updates
        .iter()
        .filter(|u| listed.contains(u.id.as_str()))
        .collect()
}

/// `due` without the updates of the addons a room `keeps` at its own versions.
pub(super) fn less_kept(due: Vec<&Update>, keeps: impl Fn(&str) -> bool) -> Vec<&Update> {
    due.into_iter().filter(|u| !keeps(&u.id)).collect()
}

/// Updates a Manager profile must install before a solo launch or a new room. Track addons count
/// even when their rows live on another page, and a failed or previously skipped update is still due.
pub(super) fn manager_due<'a>(library: &Library, updates: &'a [Update]) -> Vec<&'a Update> {
    let on = updated_addons(&library.addons, library.profile.is_vanilla(), false);
    updates.iter().filter(|u| on.contains(u.id.as_str())).collect()
}

/// The game's name when updating its installed addons has to wait: it reads them from the store (`in_place`) and is
/// starting or running (`playing`).
pub(super) fn playing_in_place(name: &'static str, in_place: bool, playing: bool) -> Option<&'static str> {
    (in_place && playing).then_some(name)
}

/// How old the addon updates of a game without an Addon Browser now get before its catalog is checked again.
pub(crate) const ELSEWHERE_STALE: Duration = Duration::from_secs(30 * 60);

/// The bell's line for the addon updates of every game, from each game with any and how many: the usual sentence
/// when only the game on screen has them, else the total and each game's count, "3 addon updates: F1 25 2, F1
/// Manager 2024 1".
pub(crate) fn updates_line(by_game: &[(GameId, usize)], shown: GameId) -> Option<String> {
    let total: usize = by_game.iter().map(|(_, n)| n).sum();
    match by_game {
        [] => None,
        [(game, n)] if *game == shown => Some(trn(
            *n,
            "{count} addon update available",
            "{count} addon updates available",
        )),
        _ => {
            let games: Vec<String> = by_game
                .iter()
                .map(|(game, n)| format!("{} {n}", game.info().name))
                .collect();
            Some(trf!(
                "{updates}: {games}",
                updates = trn(total, "{count} addon update", "{count} addon updates"),
                games = games.join(", ")
            ))
        }
    }
}

/// The game the bell's addon updates line opens: the one on screen when it has updates, else the first that has.
pub(crate) fn updates_game(by_game: &[(GameId, usize)], shown: GameId) -> Option<GameId> {
    by_game
        .iter()
        .map(|(game, _)| *game)
        .find(|game| *game == shown)
        .or_else(|| by_game.first().map(|(game, _)| *game))
}

/// The installed addons whose updates the registry can offer: every one but the ones the launcher ships and the
/// imports, as [`Browser::sync_updates`] compares them.
pub(super) fn registry_installed(addons: &[AddonItem]) -> Vec<AddonManifest> {
    addons
        .iter()
        .filter(|a| {
            !matches!(
                a.source,
                crate::services::library::Source::Builtin | crate::services::library::Source::Importer
            )
        })
        .map(|a| a.manifest.clone())
        .collect()
}

/// Minimal identity for an update that disappeared from the current catalog.
pub(super) fn update_identity(update: &Update) -> Addon {
    Addon {
        id: update.id.clone(),
        name: update.name.clone(),
        author: String::new(),
        summary: String::new(),
        description: String::new(),
        category: None,
        kind: Vec::new(),
        homepage: None,
        repository: None,
        icon: None,
        publisher: None,
        publishers: Vec::new(),
        downloads: 0,
        downloads_30d: 0,
        comments: 0,
        coop_only: false,
        subcategories: Vec::new(),
        stars: 0,
        level_content: false,
        trend: None,
        created_at: String::new(),
        updated_at: String::new(),
        latest: None,
        versions: Vec::new(),
        media: Vec::new(),
    }
}

/// Whether a held update represents a real failure rather than a successful
/// install waiting for the asynchronous catalog refresh.
pub(super) fn held_failure(error: &str) -> bool {
    !error.is_empty()
}

impl Shell {
    /// The addon updates the game on screen offers with Update all ([`game_due`]): in F1 25 the ones its play bar
    /// offers, in a game with its own store every addon whose Library row offers Update. The addons an F1 Manager 2024
    /// room keeps wait until the player leaves it.
    pub(crate) fn addon_updates(&self) -> Vec<&Update> {
        let due = game_due(
            self.games.active,
            self.lib(),
            &self.browser.updates,
            &self.browser.held,
            &self.browser.skipped,
            self.prefs.update_off_addons,
        );
        less_kept(due, |id| self.room_keeps(self.games.active, id))
    }

    /// Whether the room the player is in keeps the addon `id` of `game` at its own version.
    fn room_keeps(&self, game: GameId, id: &str) -> bool {
        game == GameId::F1Manager24 && self.manager_room_keeps(id)
    }

    /// Whether an addon of F1 Manager 2024 is being installed or updated from the Addon Browser.
    pub(crate) fn installing_addons(&self) -> bool {
        self.browser_of(GameId::F1Manager24)
            .is_some_and(|b| !b.working.is_empty() || b.batch.as_ref().is_some_and(|b| !b.left.is_empty()))
    }

    fn play_addon_updates(&self) -> Vec<&Update> {
        if self.games.active != GameId::F1Manager24 {
            return self.addon_updates();
        }
        // A running multiplayer room launches with the exact addons agreed by the host and guests.
        if self.manager_starting()
            && self
                .manager
                .view
                .room
                .as_ref()
                .is_some_and(|room| !room.played_set().is_empty())
        {
            return Vec::new();
        }
        manager_due(self.lib(), &self.browser.updates)
    }

    pub(crate) fn manager_updates_take_play(&self) -> bool {
        self.games.active == GameId::F1Manager24
            && (self.updating_addons() || !self.play_addon_updates().is_empty())
    }

    pub(crate) fn manager_addons_ready(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.manager_updates_take_play() {
            return true;
        }
        window.notify(
            Notification::warning(tr("Update the enabled addons before starting F1 Manager 2024.")),
            cx,
        );
        false
    }

    /// How many addon updates each game's Update all offers ([`game_due`]), in the game picker's order, for the games
    /// that have any. A game with an Addon Browser now (the one on screen and the one shown before) counts its
    /// browser's updates; every other game counts what its last catalog check found.
    pub(crate) fn updates_by_game(&self) -> Vec<(GameId, usize)> {
        let none = BTreeMap::new();
        self.games
            .offered()
            .into_iter()
            .filter_map(|game| {
                let library = self.library_of(game)?;
                let off_too = self.prefs.update_off_addons;
                let due = match self.browser_of(game) {
                    Some(b) => game_due(game, library, &b.updates, &b.held, &b.skipped, off_too),
                    None => {
                        let checked = self.games.checked.get(&game).map_or(&[][..], Vec::as_slice);
                        game_due(game, library, checked, &none, &self.browser.skipped, off_too)
                    }
                };
                let due = less_kept(due, |id| self.room_keeps(game, id)).len();
                (due > 0).then_some((game, due))
            })
            .collect()
    }

    /// The name of the game on screen while it starts or runs and reads its addons from their folders in the store
    /// ([`swofty_core::games::Addons::loads_in_place`]), so its installed addons are only updated once it closes.
    pub(crate) fn playing_in_place(&self) -> Option<&'static str> {
        let side = self.games.side()?;
        playing_in_place(
            side.def.info.name,
            side.shelf.loads_in_place(),
            side.run.is_some() || side.starting,
        )
    }

    /// The library of `game`: F1 25's, or a side game's.
    fn library_of(&self, game: GameId) -> Option<&Library> {
        match self.games.side_of(game) {
            Some(side) => Some(&side.library),
            None => (game == GameId::F1_25).then_some(&self.library),
        }
    }

    /// The Addon Browser `game` has now: the one on screen, or the one kept for the game shown before.
    fn browser_of(&self, game: GameId) -> Option<&Browser> {
        std::iter::once(&self.browser)
            .chain(self.games.parked.as_ref())
            .find(|b| b.game == game)
    }

    /// Checks the catalog of every game without an Addon Browser now that has registry addons installed, off the
    /// UI thread, for the bell's addon updates. A catalog saved within [`ELSEWHERE_STALE`] is read instead of
    /// fetched; a game with nothing installed from the registry, such as one never set up, isn't checked.
    pub(crate) fn check_elsewhere_updates(&mut self, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        let checks: Vec<(GameId, catalog::Feed, Vec<AddonManifest>)> = self
            .games
            .offered()
            .into_iter()
            .filter(|game| self.browser_of(*game).is_none())
            .filter_map(|game| {
                let installed = registry_installed(&self.library_of(game)?.addons);
                (!installed.is_empty()).then(|| (game, super::state::feed_of(&root, game), installed))
            })
            .collect();
        if checks.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    checks
                        .into_iter()
                        .filter_map(|(game, feed, installed)| {
                            let fresh = feed
                                .cached_at()
                                .and_then(|at| at.elapsed().ok())
                                .is_some_and(|age| age < ELSEWHERE_STALE);
                            let listed = if fresh {
                                feed.cached()
                            } else {
                                catalog::fetch_feed(&root, &feed).ok().or_else(|| feed.cached())
                            }?;
                            let version = swofty_core::updates::release::current_version();
                            Some((game, catalog::updates(&installed, &listed, &version)))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |shell, cx| {
                for (game, updates) in found {
                    if shell.browser_of(game).is_none() {
                        shell.games.checked.insert(game, updates);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens the Library of `game` on its addons with updates, showing that game first when another one is on
    /// screen.
    pub(crate) fn open_game_updates(&mut self, game: GameId, window: &mut Window, cx: &mut Context<Self>) {
        self.show_game_then(game, window, cx, |shell, _, cx| {
            shell.addons.show_updates();
            shell.open_page(crate::shell::Page::Addons, cx);
        });
    }

    /// Whether the play bar leaves the update of `id` out because its version was skipped.
    pub(crate) fn update_skipped(&self, id: &str) -> bool {
        self.catalog_update(id)
            .is_some_and(|u| self.browser.skipped.get(id) == Some(&u.to.version))
    }

    /// Skips the versions the play bar offers, so Play comes back; the next version of each
    /// is offered again.
    pub(super) fn skip_addon_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let versions: Vec<(String, semver::Version)> = self
            .addon_updates()
            .into_iter()
            .map(|u| (u.id.clone(), u.to.version.clone()))
            .collect();
        if versions.is_empty() {
            return;
        }
        let names: Vec<String> = versions.iter().map(|(id, v)| format!("{id} {v}")).collect();
        match catalog::source::skip(&self.store.root, versions) {
            Ok(all) => {
                let names = names.join(", ");
                catalog::log(&self.store.root, &format!("skipped updates: {names}"));
                self.browser.skipped = all;
                self.settings.addon_recheck = crate::features::settings::AddonRecheck::Idle;
            }
            Err(e) => window.notify(
                Notification::error(e.to_string()).title(tr("Could not skip the addon updates")),
                cx,
            ),
        }
        cx.notify();
    }

    /// Clears any skipped addon versions and failed update holds, then triggers a fresh catalog
    /// fetch to recheck for addon updates from Settings.
    pub(crate) fn recheck_addon_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.data_move_locked()
            || self.updating_addons()
            || matches!(
                self.settings.addon_recheck,
                crate::features::settings::AddonRecheck::Checking { .. }
            )
        {
            return;
        }
        let cleared_skipped = match catalog::source::clear_skipped(&self.store.root) {
            Ok(count) => {
                if count > 0 {
                    catalog::log(&self.store.root, &format!("cleared skipped updates: {count}"));
                }
                self.browser.skipped.clear();
                count
            }
            Err(e) => {
                window.notify(
                    Notification::error(e.to_string()).title(tr("Could not clear skipped addon updates")),
                    cx,
                );
                return;
            }
        };
        self.browser.held.retain(|_, (_, err)| err.is_empty());
        self.settings.addon_recheck = crate::features::settings::AddonRecheck::Checking { cleared_skipped };
        Browser::fetch_catalog(self, cx);
        cx.notify();
    }

    /// Completes an in-flight Settings addon update recheck once the catalog fetch finishes.
    pub(crate) fn finish_addon_update_recheck(&mut self) {
        if let crate::features::settings::AddonRecheck::Checking { cleared_skipped } =
            self.settings.addon_recheck
        {
            let error = self.browser.feed.trouble.as_ref().map(ToString::to_string);
            let available = self.addon_updates().len();
            self.settings.addon_recheck = crate::features::settings::AddonRecheck::Done {
                cleared_skipped,
                available,
                error,
            };
        }
    }

    pub(crate) fn updating_addons(&self) -> bool {
        self.browser.batch.as_ref().is_some_and(|b| !b.left.is_empty())
    }

    /// Only a running update takes the Play button; pending updates are offered next to it.
    pub(crate) fn addon_update_takes_play(&self, _state: &PlayState) -> bool {
        self.updating_addons()
    }

    /// Updates the addons [`Shell::addon_updates`] offers in the game on screen. F1 25 has to be closed first, and so
    /// does a game that plays its addons from the store ([`Shell::playing_in_place`]); F1 Manager 2024 takes them
    /// while it runs, as its rows' Update does, its files following once it is closed.
    pub(crate) fn update_addons(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let updates = self.addon_updates().into_iter().cloned().collect();
        self.queue_addon_updates(updates, window, cx);
    }

    fn update_play_addons(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let updates = self.play_addon_updates().into_iter().cloned().collect();
        self.queue_addon_updates(updates, window, cx);
    }

    fn queue_addon_updates(&mut self, updates: Vec<Update>, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.games.side().is_some();
        if let Some(game) = self.playing_in_place() {
            window.notify(Notification::error(super::jobs::close_to_update(game)), cx);
            return;
        }
        if !side
            && matches!(
                self.play_state(),
                PlayState::Running | PlayState::Elsewhere(_) | PlayState::Launching | PlayState::Preparing
            )
        {
            window.notify(Notification::error(tr("Close F1 25 before updating addons.")), cx);
            return;
        }
        let building = self.game.build.clone().filter(|_| !side);
        let (held, updates): (Vec<_>, Vec<_>) = updates
            .into_iter()
            .partition(|u| building.as_ref().is_some_and(|b| b.holds(&u.id)));
        if !held.is_empty() {
            window.notify(Notification::warning(crate::features::update::BUILDING), cx);
        }
        if updates.is_empty() || self.updating_addons() {
            return;
        }
        let ids: Vec<_> = updates.iter().map(|u| u.id.clone()).collect();
        catalog::log(&self.store.root, &format!("updating addons: {}", ids.join(", ")));
        self.browser.batch = Some(Batch {
            left: ids.into_iter().collect(),
            ..Batch::default()
        });
        for update in updates {
            if !Browser::enqueue(self, &update.id, cx) {
                let error =
                    tr("This update is no longer available or another version is already queued.").to_owned();
                let addon = self
                    .browser
                    .find(&update.id)
                    .cloned()
                    .unwrap_or_else(|| update_identity(&update));
                self.browser.queue.record_failure(
                    update.id.clone(),
                    (addon, update.to.clone(), self.lib().profile.name.clone()),
                    error.clone(),
                );
                if let Some(batch) = &mut self.browser.batch {
                    batch.left.remove(&update.id);
                    batch.failed.push((update.name, error));
                }
            }
        }
        if self
            .browser
            .batch
            .as_ref()
            .is_some_and(|batch| batch.left.is_empty())
        {
            self.browser.finish_updates(&self.store.root);
        }
    }

    pub(super) fn retry_addon_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.browser.held.clear();
        self.update_addons(window, cx);
    }

    pub(super) fn batch_progress(&self) -> Option<(f32, String)> {
        let b = self.browser.batch.as_ref()?;
        let total = b.total().max(1) as f32;
        let mut done = (b.updated.len() + b.failed.len()) as f32;
        let mut detail = None;
        for id in &b.left {
            if let Some(job) = self.browser.working.get(id) {
                let pr = job.progress();
                done += pr.fraction();
                if detail.is_none() {
                    let name = self.browser.find(id).map_or(id.as_str(), |a| a.name.as_str());
                    detail = Some(format!("{name} · {}", pr.short()));
                }
            }
        }
        Some((done / total, detail.unwrap_or_else(|| tr("Starting…").to_owned())))
    }

    pub(crate) fn addon_update_button(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let running = self.updating_addons();
        let due = self.play_addon_updates();
        let (label, sub, progress) = match self.batch_progress().filter(|_| running) {
            Some((done, detail)) => (
                trf!("Updating {percent}", percent = format::percent(done)),
                detail,
                Some(done),
            ),
            None => (
                trf!("Update addons ({count})", count = due.len()),
                match due.as_slice() {
                    [one] => format!("{} {} → {}", one.name, one.installed, one.to.version),
                    many => trn(many.len(), "{count} addon update", "{count} addon updates"),
                },
                None,
            ),
        };
        div()
            .id("play")
            .relative()
            .overflow_hidden()
            .h(px(crate::shell::topbar::ACTION_HEIGHT))
            .w(px(crate::features::update::BUTTON_WIDTH))
            .flex_shrink_0()
            .rounded(px(8.))
            .bg(if running { p.elevated } else { p.accent_fill })
            .text_color(if running { p.text } else { p.on_accent })
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(14.))
            .when(running, |d| d.border_1().border_color(p.border))
            .when(!running, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.bg(p.accent_fill_hover))
                    .on_click(cx.listener(|this, _, window, cx| this.update_play_addons(window, cx)))
            })
            .map(|d| {
                if running {
                    d.child(Spinner::new().icon(IconName::LoaderCircle).with_size(px(18.)))
                } else {
                    d.child(Icon::new(IconName::CircleArrowUp).size(px(18.)))
                }
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(font_px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(font_px(11.))
                            .truncate()
                            .text_color(if running { p.text_muted } else { p.on_accent })
                            .when(!running, |d| d.opacity(0.85))
                            .child(sub),
                    ),
            )
            .when_some(progress, |d, done| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .bottom_0()
                        .h(px(4.))
                        .w(relative(done.clamp(0., 1.)))
                        .bg(p.accent),
                )
            })
            .into_any_element()
    }

    pub(crate) fn addon_update_status(
        &self,
        state: &PlayState,
        row: Div,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let dot = |c: Hsla| div().size(px(7.)).rounded_full().bg(c).flex_shrink_0();
        let text = |t: String| div().min_w_0().truncate().child(t);
        if let Some(b) = self.browser.batch.as_ref().filter(|_| self.updating_addons()) {
            let names: Vec<String> = b
                .left
                .iter()
                .map(|id| {
                    self.browser
                        .find(id)
                        .map_or_else(|| id.clone(), |a| a.name.clone())
                })
                .collect();
            return Some(
                row.child(dot(p.warning))
                    .child(text(trf!("Updating {names}.", names = names.join(", ")))),
            );
        }
        if !matches!(state, PlayState::Ready | PlayState::Crashed(_)) {
            return None;
        }
        let due = self.play_addon_updates();
        if !due.is_empty() {
            let changes: Vec<String> = due
                .iter()
                .map(|u| format!("{} {} → {}", u.name, u.installed, u.to.version))
                .collect();
            let skip = match due.len() {
                1 => tr("Skip this version"),
                _ => tr("Skip these versions"),
            };
            return Some(
                row.child(dot(p.accent))
                    .child(text(trf!(
                        "Addon updates: {changes}.",
                        changes = changes.join(", ")
                    )))
                    .child(
                        link("addon-updates-now", tr("Update addons"), p)
                            .flex_shrink_0()
                            .on_click(cx.listener(|this, _, window, cx| this.update_addons(window, cx))),
                    )
                    .child(
                        link("addon-updates-skip", skip, p)
                            .flex_shrink_0()
                            .on_click(cx.listener(|this, _, window, cx| this.skip_addon_updates(window, cx))),
                    ),
            );
        }
        let failed: Vec<String> = self
            .browser
            .held
            .iter()
            .filter(|(id, (v, error))| {
                held_failure(error) && self.catalog_update(id).is_some_and(|u| u.to.version == *v)
            })
            .map(|(id, (_, e))| {
                let name = self.browser.find(id).map_or(id.as_str(), |a| a.name.as_str());
                format!("{name}: {e}")
            })
            .collect();
        if failed.is_empty() {
            return None;
        }
        let tip = SharedString::from(failed.join("\n"));
        Some(
            row.text_color(p.error)
                .child(Icon::new(IconName::CircleAlert).size(px(16.)))
                .child(
                    div()
                        .id("addon-updates-failed")
                        .min_w_0()
                        .truncate()
                        .child(trf!("Couldn't update {names}", names = failed.join("; ")))
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx)),
                )
                .child(
                    link("addon-updates-again", tr("Try again"), p)
                        .flex_shrink_0()
                        .on_click(cx.listener(|this, _, window, cx| this.retry_addon_updates(window, cx))),
                ),
        )
    }
}

impl Browser {
    pub(super) fn finish_updates(&mut self, root: &Path) {
        let Some(b) = self.batch.take() else {
            return;
        };
        let summary = b.summary();
        catalog::log(root, &summary.replace('\n', "; "));
        let title = fill(
            &trn(
                b.total(),
                "Updated {done} of {count} addon",
                "Updated {done} of {count} addons",
            ),
            &[("done", b.updated.len().to_string())],
        );
        self.toasts.push(if b.failed.is_empty() {
            Notification::success(summary).title(title)
        } else {
            Notification::warning(summary).title(title)
        });
    }
}
