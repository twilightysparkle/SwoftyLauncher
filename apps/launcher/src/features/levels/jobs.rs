//! What the Levels tab does off the UI thread: the server's list, the thumbnails and avatars, Play in game, Open in
//! editor, uploads and deletes, and the running core's answers.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::component::WindowExt;
use gpui_kit::*;
use swofty_core::games::overcooked_2::inbox::{self, Command, Event};
use swofty_core::games::overcooked_2::levels::api::{Client, Level};
use swofty_core::games::overcooked_2::levels::{self, Store, package};
use swofty_core::online::server::api::ApiError;
use swofty_i18n::{tr, trf, trn};

use super::{THUMBS_DIR, Work};
use crate::shell::Shell;
use crate::shell::games::{Opening, SideState};
use crate::shell::notices::{Notification, Notify};

/// An image the page wants: a thumbnail file on this computer, or a link.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Wanted {
    File(PathBuf),
    Link(String),
}

fn load(root: &Path, wanted: &Wanted) -> Option<Arc<Image>> {
    match wanted {
        Wanted::File(path) => {
            let bytes = std::fs::read(path).ok()?;
            levels::is_png(&bytes).then(|| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
        }
        Wanted::Link(url) if url.contains("/v1/levels/") => {
            crate::features::news::image(&root.join(swofty_core::catalog::CACHE_DIR).join(THUMBS_DIR), url)
        }
        Wanted::Link(url) => crate::features::news::image(&crate::features::browser::avatar_dir(root), url),
    }
}

/// The key a thumbnail file is kept under: its path and when it last changed, so a new save shows.
pub(super) fn file_key(path: &Path) -> String {
    let changed = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    format!("{}#{changed}", path.display())
}

impl Shell {
    pub(super) fn level_thumbnail_url(&self, level: &Level) -> String {
        self.level_client().thumbnail_url(level)
    }

    fn level_client(&self) -> Client {
        Client::new(
            swofty_core::catalog::base_url(),
            self.account.session.as_ref().map(|s| s.token.clone()),
        )
    }

    /// Opens the Levels page: the levels on this computer read again, the server's when they are old.
    pub(crate) fn enter_levels(&mut self, cx: &mut Context<Self>) {
        self.reload_levels(cx);
        if self.levels.stale() {
            self.fetch_levels(cx);
        }
        self.fetch_level_catalog(cx);
    }

    pub(crate) fn reload_levels(&mut self, cx: &mut Context<Self>) {
        let (local, unreadable) = Store::new(&self.store.root).read();
        self.levels.local = local;
        self.levels.unreadable = unreadable;
        self.load_level_images(cx);
        cx.notify();
    }

    /// Lists the levels as the Levels page does when it opens, for another page showing them, once the list is
    /// old or was never fetched.
    pub(crate) fn want_levels(&mut self, cx: &mut Context<Self>) {
        if self.levels.stale() {
            self.enter_levels(cx);
        }
    }

    pub(crate) fn fetch_levels(&mut self, cx: &mut Context<Self>) {
        if self.levels.fetching {
            return;
        }
        if crate::features::social::mock() {
            let l = &mut self.levels;
            l.online = super::mock::levels();
            l.checked = Some(Instant::now());
            l.reached = true;
            l.trouble = None;
            self.load_level_images(cx);
            cx.notify();
            return;
        }
        self.levels.fetching = true;
        let client = self.level_client();
        let started = Instant::now();
        cx.spawn(async move |this, cx| {
            let listed = cx
                .background_executor()
                .spawn(async move { client.list(None, None) })
                .await;
            this.update(cx, |this, cx| {
                let l = &mut this.levels;
                l.fetching = false;
                l.checked = Some(Instant::now());
                match listed {
                    Ok(levels) => {
                        crate::app::app_log::note(&format!(
                            "levels: {} listed in {} ms",
                            levels.len(),
                            started.elapsed().as_millis()
                        ));
                        l.online = levels;
                        l.reached = true;
                        l.trouble = None;
                    }
                    Err(e) => {
                        crate::app::app_log::action("list the levels").failed(&e);
                        l.reached = false;
                        l.trouble = Some(e.message);
                    }
                }
                this.load_level_images(cx);
                this.fetch_level_catalog(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Loads the thumbnails and avatars the page shows that are not loaded yet.
    fn load_level_images(&mut self, cx: &mut Context<Self>) {
        let client = self.level_client();
        let mut wanted: Vec<(String, Wanted)> = Vec::new();
        for e in self.levels.entries() {
            match (e.thumbnail_file(), e.online) {
                (Some(file), _) => wanted.push((file_key(file), Wanted::File(file.clone()))),
                (None, Some(l)) => {
                    let url = client.thumbnail_url(l);
                    wanted.push((url.clone(), Wanted::Link(url)));
                }
                (None, None) => {}
            }
            if let Some(url) = e.online.and_then(Level::avatar) {
                wanted.push((url.clone(), Wanted::Link(url)));
            }
        }
        wanted.retain(|(key, _)| {
            !self.levels.images.contains_key(key) && self.levels.asked.insert(key.clone())
        });
        if wanted.is_empty() {
            return;
        }
        let root = self.store.root.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    wanted
                        .into_iter()
                        .filter_map(|(key, w)| load(&root, &w).map(|i| (key, i)))
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                this.levels.images.extend(loaded);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The session of the game running now that commands go to: the one the launcher started, else one started
    /// from this data folder elsewhere.
    pub(super) fn level_session(&mut self) -> Option<PathBuf> {
        let root = self.store.root.clone();
        let side = self.games.side()?;
        if let Some(run) = &side.run {
            return Some(run.started.session.clone());
        }
        let found = side.def.launch?.running_session(&root);
        if found.is_some() {
            self.levels.elsewhere = found.clone();
        }
        found
    }

    /// Starts the game to do `opening`, saying why when it can't.
    fn start_for_level(&mut self, opening: Opening, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.games.side() else {
            return;
        };
        let name = side.def.info.name;
        let why = match side.state() {
            SideState::Ready if !swofty_core::games::overcooked_2::running_pids().is_empty() => Some(trf!(
                "{game} is already running outside this launcher. Close it, then press the button again.",
                game = name
            )),
            SideState::Ready => None,
            SideState::Detecting => Some(trf!(
                "Still looking for {game}; try again in a moment.",
                game = name
            )),
            SideState::NotFound => Some(trf!(
                "{game} was not found. Install it in Steam, then try again.",
                game = name
            )),
            SideState::NoCore => Some(side.notice.clone().unwrap_or_else(|| {
                trf!(
                    "Swofty Core for {game} is missing from this launcher.",
                    game = name
                )
            })),
            SideState::Starting | SideState::Running => Some(trf!(
                "{game} is starting; press the button again once it is at the main menu.",
                game = name
            )),
            SideState::Stopping => Some(trf!("{game} is closing; try again once it has.", game = name)),
        };
        match why {
            Some(why) => window.notify(Notification::warning(why), cx),
            None => self.start_side(opening, window, cx),
        }
    }

    /// Play in game: the level in the running game, or the game started with it; a level the server has newer is
    /// downloaded first.
    pub(crate) fn play_level(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.levels.entry(id) else {
            return;
        };
        let chips = self.level_chips(entry.envelope());
        if !self.addons_ready(&entry.envelope().name, &chips, window, cx) {
            return;
        }
        if let Some(dir) = entry.playable() {
            let dir = dir.clone();
            let name = entry.envelope().name.clone();
            self.send_level(dir, &name, window, cx);
            return;
        }
        let Some(level) = entry.online.cloned() else {
            return;
        };
        self.download_level(level, true, window, cx);
    }

    /// Whether every addon of the level `name` is installed and on; when not, a notice names the ones missing.
    fn addons_ready(
        &self,
        name: &str,
        chips: &[super::addons::Chip],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if chips.iter().all(|c| c.ready()) {
            return true;
        }
        crate::app::app_log::note(&format!(
            "levels: {name} waits for {}",
            super::addons::missing_line(chips)
        ));
        window.notify(
            Notification::warning(trf!(
                "Install and turn on {addons} first. The level's page lists them with Install and Discover.",
                addons = super::addons::missing_line(chips)
            ))
            .title(trf!("{name} needs addons", name = name)),
            cx,
        );
        false
    }

    fn send_level(&mut self, dir: PathBuf, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.level_session() else {
            crate::app::app_log::note(&format!("levels: starting the game to play {}", dir.display()));
            self.start_for_level(Opening::Level(dir), window, cx);
            return;
        };
        match inbox::send(&session, &Command::PlayLevel { dir }) {
            Ok(file) => {
                crate::app::app_log::note(&format!("levels: sent {}", file.display()));
                window.notify(
                    Notification::info(trf!(
                        "Sent {name} to the game. It starts from the main menu.",
                        name = name
                    )),
                    cx,
                );
            }
            Err(e) => window.notify(
                Notification::error(e.to_string()).title(tr("Couldn't send the level to the game")),
                cx,
            ),
        }
    }

    /// Downloads `level` into Downloaded, then plays it when `play`.
    pub(crate) fn download_level(
        &mut self,
        level: Level,
        play: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = level.id().to_owned();
        if self.levels.working.contains_key(&id) {
            return;
        }
        self.levels.working.insert(id.clone(), Work::Downloading);
        let client = self.level_client();
        let store = Store::new(&self.store.root);
        let name = level.envelope.name.clone();
        cx.spawn_in(window, async move |this, cx| {
            let got = cx
                .background_executor()
                .spawn(async move {
                    let zip = client.download(&level).map_err(|e| e.message)?;
                    store.install(&zip, Some(level.id())).map_err(|e| e.to_string())
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.levels.working.remove(&id);
                this.reload_levels(cx);
                match got {
                    Ok(local) if play => {
                        let chips = this.level_chips(&local.envelope);
                        if this.addons_ready(&name, &chips, window, cx) {
                            this.send_level(local.dir, &name, window, cx);
                        }
                    }
                    Ok(_) => {
                        window.notify(Notification::success(trf!("Downloaded {name}.", name = name)), cx)
                    }
                    Err(e) => {
                        crate::app::app_log::action(&format!("download level {id}")).failed(&e);
                        window.notify(
                            Notification::error(e).title(trf!("Couldn't download {name}", name = name)),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Open in editor, or the editor on a new level when `dir` is none.
    pub(crate) fn open_level_editor(
        &mut self,
        dir: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.level_session() else {
            self.start_for_level(Opening::Editor(dir), window, cx);
            return;
        };
        match inbox::send(&session, &Command::OpenEditor { dir }) {
            Ok(_) => window.notify(
                Notification::info(tr("Opening the level editor in the game.")),
                cx,
            ),
            Err(e) => window.notify(
                Notification::error(e.to_string()).title(tr("Couldn't reach the game")),
                cx,
            ),
        }
    }

    /// Upload or Update for a level made here, as the player signed in with Discord; signed out, it starts the
    /// sign-in.
    pub(crate) fn upload_level(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.account.session.is_none() {
            window.notify(
                Notification::info(tr(
                    "Sign in with Discord in your browser, then press Upload again.",
                ))
                .title(tr("Sign in to upload levels")),
                cx,
            );
            crate::shell::account::Account::sign_in(self, cx);
            return;
        }
        let Some(mine) = self.levels.entry(id).and_then(|e| e.mine).cloned() else {
            return;
        };
        if self.levels.working.contains_key(id) {
            return;
        }
        let id = id.to_owned();
        self.levels.working.insert(id.clone(), Work::Uploading);
        let client = self.level_client();
        let name = mine.envelope.name.clone();
        let root = self.store.root.clone();
        let feed = super::addons::feed_of(self);
        let shown = self.level_catalog().to_vec();
        cx.spawn_in(window, async move |this, cx| {
            let sent = cx
                .background_executor()
                .spawn(async move {
                    let (envelope, zip) =
                        package::pack(&mine.dir).map_err(|e| ApiError::network(e.to_string()))?;
                    let unpublished =
                        Shell::unpublished_addons(&root, &envelope.addons, feed.as_ref(), &shown).map_err(
                            |e| {
                                ApiError::network(trf!(
                                    "Couldn't check its addons against the registry: {why}",
                                    why = e
                                ))
                            },
                        )?;
                    if !unpublished.is_empty() {
                        return Err(ApiError::network(trf!(
                            "Every addon a level lists has to be published in the registry first: {addons}.",
                            addons = unpublished.join("; ")
                        )));
                    }
                    client.upload(&zip)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.levels.working.remove(&id);
                match sent {
                    Ok(level) => {
                        window.notify(
                            Notification::success(trf!(
                                "Uploaded {name}, version {version}. Players see it under All levels.",
                                name = name,
                                version = level.envelope.version
                            )),
                            cx,
                        );
                        this.levels.online.retain(|l| l.id() != level.id());
                        this.levels.online.insert(0, level);
                        this.load_level_images(cx);
                    }
                    Err(e) => {
                        crate::app::app_log::action(&format!("upload level {id}")).failed(&e);
                        let note =
                            Notification::error(e.message).title(trf!("Couldn't upload {name}", name = name));
                        window.notify(note, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Asks, then deletes a level from the server.
    pub(crate) fn confirm_delete_level(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.levels.name_of(id);
        let (shell, id) = (cx.entity().downgrade(), id.to_owned());
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, id) = (shell.clone(), id.clone());
            alert
                .title(trf!("Delete {name} from the server?", name = name))
                .description(tr(
                    "Players can no longer find or download it. Copies already downloaded stay on their computers, and your own copy stays under My levels.",
                ))
                .ok_text(tr("Delete"))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .show_cancel(true)
                .on_ok(move |_, window, cx| {
                    shell.update(cx, |s, cx| s.delete_level(&id, window, cx)).ok();
                    true
                })
        });
    }

    fn delete_level(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.levels.working.contains_key(id) {
            return;
        }
        let id = id.to_owned();
        let name = self.levels.name_of(&id);
        self.levels.working.insert(id.clone(), Work::Deleting);
        let client = self.level_client();
        let target = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { client.delete(&target) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.levels.working.remove(&id);
                match done {
                    Ok(()) => {
                        this.levels.online.retain(|l| l.id() != id);
                        if this.levels.entry(&id).is_none() {
                            this.levels.open = None;
                        }
                        window.notify(
                            Notification::success(trf!("Deleted {name} from the server.", name = name)),
                            cx,
                        );
                    }
                    Err(e) => window.notify(
                        Notification::error(e.message).title(trf!("Couldn't delete {name}", name = name)),
                        cx,
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn remove_level_download(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.levels.name_of(id);
        match Store::new(&self.store.root).remove_download(id) {
            Ok(()) => window.notify(
                Notification::info(trf!("Removed the download of {name}.", name = name)),
                cx,
            ),
            Err(e) => window.notify(Notification::error(e.to_string()), cx),
        }
        self.reload_levels(cx);
        if self.levels.entry(id).is_none() {
            self.levels.open = None;
        }
    }

    /// Reads what the running core answered and shows each answer.
    pub(crate) fn take_level_events(&mut self, cx: &mut Context<Self>) {
        let Some(side) = self.games.side() else {
            return;
        };
        let sessions: Vec<PathBuf> = side
            .run
            .as_ref()
            .map(|r| r.started.session.clone())
            .or_else(|| side.ended.as_ref().map(|e| e.session.clone()))
            .into_iter()
            .chain(self.levels.elsewhere.clone())
            .collect();
        let events: Vec<Event> = sessions.iter().flat_map(|s| inbox::take(s)).collect();
        if events.is_empty() {
            return;
        }
        let mut notes = Vec::new();
        let needing: Vec<String> = events
            .iter()
            .filter_map(|e| match e {
                Event::NeedAddons { level, .. } => Some(level.clone()),
                _ => None,
            })
            .collect();
        for event in events {
            crate::app::app_log::note(&format!("levels: the core says {event:?}"));
            match event {
                Event::LevelSaved { id, version, .. } => {
                    self.reload_levels(cx);
                    notes.push(Notification::success(trf!(
                        "Saved {name}, version {version}. It is under My levels.",
                        name = self.levels.name_of(&id),
                        version = version
                    )));
                }
                Event::LevelStarted {
                    id,
                    online,
                    players,
                    swofty_players,
                } => {
                    let name = self.levels.name_of(&id);
                    notes.push(Notification::success(match online {
                        true => trf!(
                            "Started {name} online: {players}, {swofty} on Swofty Launcher.",
                            name = name,
                            players = trn(players as usize, "{count} player", "{count} players"),
                            swofty = swofty_players
                        ),
                        false => trf!("Started {name}.", name = name),
                    }));
                    if self.levels.online.iter().any(|l| l.id() == id) {
                        let client = self.level_client();
                        cx.background_executor()
                            .spawn(async move {
                                if let Err(e) = client.played(&id) {
                                    crate::app::app_log::action("count a level play").failed(&e);
                                }
                            })
                            .detach();
                    }
                }
                Event::LevelRefused { id, .. } if needing.contains(&id) => {}
                Event::LevelRefused { id, reason } => {
                    let name = self.levels.name_of(&id);
                    notes.push(Notification::error(reason).title(trf!("{name} didn't start", name = name)));
                }
                Event::NeedAddons { for_, level, addons } => {
                    notes.push(self.need_addons_notice(for_, &level, &addons, cx));
                }
                Event::AddonsLoaded { addons } => notes.push(self.addons_loaded_notice(&addons, None)),
                Event::AddonsFailed { addons, reason } => {
                    notes.push(self.addons_loaded_notice(&addons, Some(&reason)))
                }
            }
        }
        for note in notes {
            crate::shell::notices::post(note, cx);
        }
        cx.notify();
    }
}
