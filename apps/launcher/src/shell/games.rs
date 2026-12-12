//! The game the launcher shows, picked in the bottom left of the play bar. F1 25 is the shell as it always was;
//! every other game is a [`Side`]: its copies, its own addon store and its Play, all through the services on its
//! `GameDef`, so a new game needs a `GameDef` and nothing here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::component::WindowExt;
use gpui_kit::*;
use swofty_core::game::{GameId, StoreId};
use swofty_core::games::overcooked_2::inbox::{self, Command};
use swofty_core::games::{self, Addons, Exit, Found, GameDef, How, Launch, Listing, Setup, Started};
use swofty_core::online::server::usage;
use swofty_core::platform::ClientNote;
use swofty_core::session::Config;
use swofty_i18n::{tr, trf};

use crate::features::browser::Browser;
use crate::services::library::{AddonItem, Library, Source};
use crate::shell::notices::{Notification, Notify};
use crate::shell::tabs::Tab;
use crate::shell::{Page, Shell};

/// How often a running game is checked for having closed.
const TICK: Duration = Duration::from_secs(1);
/// How often the copies of the games are looked for again.
const REDISCOVER: Duration = Duration::from_secs(20);

/// A game the launcher started and follows until it closes.
pub(crate) struct Run {
    pub(crate) started: Started,
    pub(crate) at: u64,
    pub(crate) stopping: bool,
    /// The session's usage report, ended when the game closes.
    pub(crate) usage: Option<usage::Session>,
}

/// How the last session of a game ended.
#[derive(Clone)]
pub(crate) struct Ended {
    pub(crate) session: PathBuf,
    pub(crate) failed: Vec<(String, String)>,
}

/// What a side game is started for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Opening {
    /// The main menu, as Play starts it.
    Game,
    /// The custom level in the folder, from the main menu.
    Level(PathBuf),
    /// The level editor, on the level in the folder or on a new one.
    Editor(Option<PathBuf>),
}

/// Where Play stands for a [`Side`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SideState {
    Detecting,
    NotFound,
    NoCore,
    Ready,
    Starting,
    Running,
    Stopping,
}

/// A game whose copies, addons and Play the launcher runs through its `GameDef`.
pub(crate) struct Side {
    pub(crate) def: &'static GameDef,
    pub(crate) shelf: &'static dyn Addons,
    pub(crate) copies: Vec<Found>,
    pub(crate) detected: bool,
    pub(crate) picked: Option<PathBuf>,
    pub(crate) listing: Listing,
    /// The addons as the Addon Browser reads a library.
    pub(crate) library: Library,
    pub(crate) core: Option<PathBuf>,
    pub(crate) run: Option<Run>,
    pub(crate) starting: bool,
    /// What a start waits on now, such as Steam starting the game; set off the UI thread.
    pub(crate) stage: Arc<Mutex<Option<&'static str>>>,
    pub(crate) notice: Option<String>,
    pub(crate) ended: Option<Ended>,
    /// The change Play made on this computer for the copy, which Settings can take back.
    pub(crate) made_setup: Option<Setup>,
}

impl Side {
    fn new(def: &'static GameDef, shelf: &'static dyn Addons, root: &Path, config: &Config) -> Self {
        let mut side = Self {
            def,
            shelf,
            copies: Vec::new(),
            detected: false,
            picked: config.game_copies.get(def.info.id).cloned(),
            listing: Listing::default(),
            library: Library::of_game(def.info.id, Vec::new()),
            core: def.loader.and_then(|l| l.core_dir()),
            run: None,
            starting: false,
            stage: Arc::default(),
            notice: None,
            ended: None,
            made_setup: None,
        };
        side.reload(root);
        side
    }

    pub(crate) fn game(&self) -> GameId {
        self.def.info.game
    }

    /// Reads the installed addons again.
    pub(crate) fn reload(&mut self, root: &Path) {
        self.listing = self.shelf.list(root);
        let items = self
            .listing
            .addons
            .iter()
            .map(|a| AddonItem {
                manifest: a.manifest.clone(),
                enabled: a.enabled,
                locked: false,
                icon: None,
                track: false,
                package: false,
                source: Source::Installed,
                left_out: Vec::new(),
            })
            .collect();
        self.library = Library::of_game(self.def.info.id, items);
    }

    /// The copy Play uses: the one the player picked while it is there, else the first one found.
    pub(crate) fn copy(&self) -> Option<&Found> {
        games::detect::play_copy(&self.copies, self.picked.as_deref())
    }

    pub(crate) fn on(&self) -> usize {
        self.listing.addons.iter().filter(|a| a.enabled).count()
    }

    pub(crate) fn state(&self) -> SideState {
        match &self.run {
            Some(run) if run.stopping => SideState::Stopping,
            Some(_) => SideState::Running,
            None if self.starting => SideState::Starting,
            None if !self.detected => SideState::Detecting,
            None if self.copy().is_none() => SideState::NotFound,
            None if self.core.is_none() => SideState::NoCore,
            None => SideState::Ready,
        }
    }

    /// What a start waits on now, while one does.
    pub(crate) fn stage(&self) -> Option<&'static str> {
        self.stage.lock().ok().and_then(|s| *s)
    }

    /// Takes a finished run: the files it placed are taken out, its usage report is ended off the UI thread and
    /// what the core reported is kept.
    fn reap(&mut self) -> Option<Exit> {
        let run = self.run.as_mut()?;
        let status = run.started.exited()?;
        let run = self.run.take()?;
        run.started.finish();
        if let Some(report) = run.usage {
            let end = status.session_end(self.def.info.name, run.stopping);
            std::thread::spawn(move || report.end(&end));
        }
        let status_file = swofty_core::games::overcooked_2::session::read_status(&run.started.session);
        self.ended = Some(Ended {
            failed: status_file
                .map(|s| s.failed.into_iter().map(|f| (f.id, f.error)).collect())
                .unwrap_or_default(),
            session: run.started.session,
        });
        Some(status)
    }
}

/// The badge text a copy's store shows.
pub(crate) fn store_label(store: Option<StoreId>) -> &'static str {
    match store {
        Some(StoreId::Steam { .. }) => "STEAM",
        Some(StoreId::Epic { .. }) => "EPIC",
        Some(StoreId::EaApp { .. }) => "EA APP",
        None => tr("FOLDER"),
    }
}

pub(crate) struct Games {
    pub(crate) active: GameId,
    pub(crate) sides: Vec<Side>,
    /// The Addon Browser of the game not shown, kept while the other one is.
    pub(crate) parked: Option<Browser>,
    pub(crate) art: HashMap<GameId, Option<Arc<Image>>>,
}

/// The default tabs for a game. A game with its own addon store can also have Levels after Discover, and has
/// Friends on the right as every game does.
pub(crate) fn tabs_of(game: GameId) -> &'static [Tab] {
    let def = games::def(game);
    match def.addons {
        None => &Tab::ALL,
        Some(_) if def.caps().levels => &[
            Tab::Home,
            Tab::Library,
            Tab::Discover,
            Tab::Levels,
            Tab::Store,
            Tab::Friends,
        ],
        Some(_) => &[Tab::Home, Tab::Library, Tab::Discover, Tab::Store, Tab::Friends],
    }
}

/// Whether a game has `page`: F1 25 has every page but Levels; a game with its own addon store has the news, its
/// addons, its Addon Browser, its levels when it has custom levels, friends, and the launcher's own pages.
pub(crate) fn has_page(game: GameId, page: Page) -> bool {
    let def = games::def(game);
    if page == Page::Levels {
        return def.caps().levels;
    }
    match def.addons {
        None => true,
        Some(_) => matches!(
            page,
            Page::News
                | Page::Addons
                | Page::Browser
                | Page::Downloads
                | Page::Store
                | Page::Settings
                | Page::Friends
                | Page::Profile
        ),
    }
}

/// Where `page` lands for `game`: the page itself when the game has it, else its tab's home, else Home.
pub(crate) fn page_for(game: GameId, page: Page) -> Page {
    if has_page(game, page) {
        return page;
    }
    page.tab()
        .filter(|t| tabs_of(game).contains(t))
        .map(Tab::home)
        .filter(|p| has_page(game, *p))
        .unwrap_or(Page::News)
}

/// Steam's library art for the app `app_id` in the Steam roots, when Steam has cached it.
fn steam_art(app_id: u32) -> Option<Arc<Image>> {
    let names = ["library_600x900.jpg", "library_capsule.jpg", "header.jpg"];
    for root in swofty_core::platform::steam::steam_roots() {
        let dir = root.join("appcache/librarycache").join(app_id.to_string());
        let mut dirs = vec![dir.clone()];
        dirs.extend(
            std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir()),
        );
        for name in names {
            if let Some(bytes) = dirs.iter().find_map(|d| std::fs::read(d.join(name)).ok()) {
                return Some(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)));
            }
        }
    }
    None
}

impl Games {
    pub(crate) fn new(root: &Path, config: &Config) -> Self {
        let sides: Vec<Side> = games::ALL
            .iter()
            .filter(|d| d.caps().play)
            .filter_map(|d| d.addons.map(|shelf| Side::new(d, shelf, root, config)))
            .collect();
        let active = config
            .game
            .as_deref()
            .and_then(GameId::parse)
            .filter(|g| *g == GameId::F1_25 || sides.iter().any(|s| s.game() == *g))
            .unwrap_or(GameId::F1_25);
        let art = sides
            .iter()
            .map(|s| (s.game(), s.def.info.steam_app_id().and_then(steam_art)))
            .collect();
        Self {
            active,
            sides,
            parked: None,
            art,
        }
    }

    /// The games the picker offers: F1 25, then every game that can Play through its own services.
    pub(crate) fn offered(&self) -> Vec<GameId> {
        std::iter::once(GameId::F1_25)
            .chain(self.sides.iter().map(Side::game))
            .collect()
    }

    pub(crate) fn side(&self) -> Option<&Side> {
        self.side_of(self.active)
    }

    pub(crate) fn side_of(&self, game: GameId) -> Option<&Side> {
        self.sides.iter().find(|s| s.game() == game)
    }

    pub(crate) fn side_mut(&mut self) -> Option<&mut Side> {
        let active = self.active;
        self.sides.iter_mut().find(|s| s.game() == active)
    }

    pub(crate) fn tabs(&self) -> &'static [Tab] {
        tabs_of(self.active)
    }
}

impl Shell {
    pub(crate) fn game_tabs(&self) -> &'static [Tab] {
        if has_page(self.games.active, Page::Tools) && self.has_installed_tools() {
            &Tab::WITH_TOOLS
        } else {
            self.games.tabs()
        }
    }

    /// The tab lit in the bar: the open page's. Under a profile it is the tab of the page the profile was opened
    /// from, or Friends when it was opened from outside the pages or from a page with no tab.
    pub(crate) fn current_tab(&self) -> Option<Tab> {
        match self.navigation.page {
            Page::Profile => self
                .profile_origin_tab()
                .or_else(|| self.signed_in().then_some(Tab::Friends)),
            page => page.tab_with_tools(self.has_installed_tools()),
        }
    }

    /// The tab of the page the open profile was opened from, when it was opened from a page with one.
    pub(crate) fn profile_origin_tab(&self) -> Option<Tab> {
        if self.navigation.profile_outside {
            return None;
        }
        self.navigation
            .profile_from
            .tab_with_tools(self.has_installed_tools())
    }

    /// The library the Addon Browser compares the catalog with: the active game's.
    pub(crate) fn browser_library(&self) -> &Library {
        match self.games.side() {
            Some(side) => &side.library,
            None => &self.library,
        }
    }

    /// Shows `game`: its tabs, its Addon Browser and its play bar. Picking F1 25 gives back the F1 25 launcher.
    pub(crate) fn pick_game(&mut self, game: GameId, window: &mut Window, cx: &mut Context<Self>) {
        if game == self.games.active {
            return;
        }
        if self.browser.busy() {
            window.notify(
                Notification::info(tr(
                    "The Addon Browser is still working; pick the game again when it has finished.",
                )),
                cx,
            );
            return;
        }
        let root = self.store.root.clone();
        let next = match self.games.parked.take() {
            Some(b) if b.game == game => b,
            parked => {
                self.games.parked = parked;
                Browser::new(&root, game, window, cx)
            }
        };
        let shown = std::mem::replace(&mut self.browser, next);
        self.games.parked = Some(shown);
        self.games.active = game;
        if let Some(side) = self.games.side_mut() {
            side.reload(&root);
        }
        self.browser.sync_updates(match self.games.side() {
            Some(side) => &side.library,
            None => &self.library,
        });
        let mut config = self.store.config();
        config.game = (game != GameId::F1_25).then(|| game.id().to_owned());
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save the game picked").failed(&e);
        }
        crate::app::app_log::note(&format!("games: showing {}", game.info().name));
        let page = page_for(game, self.navigation.page);
        let profile_from = page_for(game, self.navigation.profile_from);
        self.navigation.page = Page::News;
        self.navigation.cursor = None;
        self.navigation.open_addon = None;
        self.open_page(page, cx);
        if self.navigation.page == Page::Profile {
            self.navigation.profile_from = profile_from;
        }
        self.rediscover_games(cx);
        cx.notify();
    }

    /// Looks for every side game's copies again, off the UI thread.
    pub(crate) fn rediscover_games(&mut self, cx: &mut Context<Self>) {
        let config = self.store.config();
        let root = self.store.root.clone();
        let defs: Vec<(&'static GameDef, Option<PathBuf>)> = self
            .games
            .sides
            .iter()
            .map(|s| (s.def, s.picked.clone()))
            .collect();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let probe = swofty_core::games::Probe::here(&config);
                    defs.iter()
                        .map(|(d, picked)| {
                            let copies = d.find(&probe);
                            let copy = picked
                                .as_ref()
                                .filter(|p| copies.iter().any(|c| &c.dir == *p))
                                .or_else(|| copies.first().map(|c| &c.dir));
                            let made = copy.and_then(|dir| d.launch?.made_setup(&root, dir));
                            (d.info.game, copies, d.loader.and_then(|l| l.core_dir()), made)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                for (game, copies, core, made) in found {
                    if let Some(side) = this.games.sides.iter_mut().find(|s| s.game() == game) {
                        side.copies = copies;
                        side.core = core;
                        side.detected = true;
                        side.made_setup = made;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Follows the games the launcher started and looks for copies now and then.
    pub(crate) fn watch_games(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut since = Instant::now();
            let mut tidied: Option<Instant> = None;
            loop {
                cx.background_executor().timer(TICK).await;
                let alive = this.update(cx, |this, cx| {
                    if tidied.is_none_or(|t| t.elapsed() >= REDISCOVER) {
                        tidied = Some(Instant::now());
                        this.tidy_games(cx);
                    }
                    if this.games.sides.iter().any(|s| s.starting) {
                        cx.notify();
                    }
                    let mut ended = false;
                    for side in &mut this.games.sides {
                        if let Some(status) = side.reap() {
                            ended = true;
                            crate::app::app_log::note(&format!(
                                "games: {} closed ({status})",
                                side.def.info.name
                            ));
                            cx.notify();
                        }
                    }
                    if ended {
                        this.update_discord_presence();
                    }
                    if this.games.side().is_some_and(|s| s.def.caps().levels) {
                        this.take_level_events(cx);
                    }
                    if since.elapsed() >= REDISCOVER && this.games.side().is_some() {
                        since = Instant::now();
                        this.rediscover_games(cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
    }

    /// Takes out of the game folders what sessions left there when the launcher or a game died, for every side
    /// game not running or starting now, off the UI thread.
    fn tidy_games(&mut self, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        let idle: Vec<(&'static str, &'static dyn swofty_core::games::Launch)> = self
            .games
            .sides
            .iter()
            .filter(|s| s.run.is_none() && !s.starting)
            .filter_map(|s| Some((s.def.info.name, s.def.launch?)))
            .collect();
        if idle.is_empty() {
            return;
        }
        cx.background_executor()
            .spawn(async move {
                for (name, launch) in idle {
                    for line in launch.tidy(&root) {
                        crate::app::app_log::note(&format!("games: {name}: {line}"));
                    }
                }
            })
            .detach();
    }

    /// Play for the side game: writes the session and starts the game with its core, off the UI thread.
    pub(crate) fn play_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_side(Opening::Game, window, cx);
    }

    /// Starts the side game for `opening`: its main menu, a custom level, or its level editor. A start that needs a
    /// change on this computer first, such as the game's Steam launch option, asks the player before it is made.
    pub(crate) fn start_side(&mut self, opening: Opening, window: &mut Window, cx: &mut Context<Self>) {
        self.start_side_with(opening, false, window, cx);
    }

    fn start_side_with(
        &mut self,
        opening: Opening,
        set_up: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.store.root.clone();
        let how = How {
            direct: false,
            start_store: self.store.config().launch.start_store,
        };
        let Some(side) = self.games.side_mut() else {
            return;
        };
        if side.state() != SideState::Ready {
            return;
        }
        let (Some(launch), Some(copy)) = (side.def.launch, side.copy().map(|c| c.dir.clone())) else {
            return;
        };
        side.starting = true;
        side.notice = None;
        let stage = side.stage.clone();
        let game = side.game();
        let name = side.def.info.name;
        crate::app::app_log::note(&format!(
            "play: starting {name} in {} for {opening:?}",
            copy.display()
        ));
        let asked = opening.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (started, report) = cx
                .background_executor()
                .spawn(async move {
                    let mut note = |n: ClientNote| match n {
                        ClientNote::Log(line) => crate::app::app_log::note(&format!("play: {name}: {line}")),
                        ClientNote::Stage(text) => {
                            if let Ok(mut s) = stage.lock() {
                                *s = Some(text);
                            }
                        }
                        ClientNote::RunAsAdmin(program) => crate::app::app_log::note(&format!(
                            "play: {name}: {} is set to run as administrator",
                            program.display()
                        )),
                    };
                    let started = start_game(launch, &root, &copy, opening, set_up, how, &mut note);
                    let report = match &started {
                        Ok(Begun::Started(_)) => usage::Session::start(&root, game, &copy, None),
                        _ => None,
                    };
                    if let Ok(mut s) = stage.lock() {
                        *s = None;
                    }
                    (started, report)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                let Some(side) = this.games.sides.iter_mut().find(|s| s.game() == game) else {
                    return;
                };
                side.starting = false;
                match started {
                    Ok(Begun::Started(started)) => {
                        crate::app::app_log::note(&format!(
                            "play: {name} started, pid {}, session {}",
                            started.pid(),
                            started.session.display()
                        ));
                        if set_up {
                            side.made_setup = Some(Setup::SteamLaunchOption { restarts: false });
                        }
                        side.run = Some(Run {
                            started,
                            at: crate::services::game::now_secs() as u64,
                            stopping: false,
                            usage: report,
                        });
                        this.update_discord_presence();
                    }
                    Ok(Begun::Ask(setup)) => this.ask_setup(asked, setup, name, window, cx),
                    Err(e) => {
                        crate::app::app_log::action(&format!("start {name}")).failed(&e);
                        side.notice = Some(e.to_string());
                        window.notify(
                            Notification::error(e.to_string())
                                .title(trf!("Couldn't start {game}", game = name)),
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

    /// Asks the player for the change `setup` names before Play starts the game for `opening`.
    fn ask_setup(
        &mut self,
        opening: Opening,
        setup: Setup,
        name: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Setup::SteamLaunchOption { restarts } = setup;
        crate::app::app_log::note(&format!("play: {name} needs its Steam launch option set; asking"));
        let text = match restarts {
            true => trf!(
                "Swofty Launcher sets a Steam launch option for {game} so Steam's overlay and invites work. Steam restarts once.",
                game = name
            ),
            false => trf!(
                "Swofty Launcher sets a Steam launch option for {game} so Steam's overlay and invites work.",
                game = name
            ),
        };
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, opening) = (shell.clone(), opening.clone());
            alert
                .title(tr("Set up Steam"))
                .description(text.clone())
                .ok_text(tr("Set up"))
                .show_cancel(true)
                .on_ok(move |_, window, cx| {
                    window.close_dialog(cx);
                    let opening = opening.clone();
                    shell
                        .update(cx, |s, cx| s.start_side_with(opening, true, window, cx))
                        .ok();
                    false
                })
        });
    }

    /// Takes back the change Play made for the side game `game`, such as its Steam launch option, after the
    /// player confirms.
    pub(crate) fn undo_side_setup(&mut self, game: GameId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.games.sides.iter().find(|s| s.game() == game) else {
            return;
        };
        let (Some(launch), Some(copy), Some(Setup::SteamLaunchOption { .. })) = (
            side.def.launch,
            side.copy().map(|c| c.dir.clone()),
            side.made_setup.clone(),
        ) else {
            return;
        };
        let name = side.def.info.name;
        let text = trf!(
            "Steam's own Play starts {game} without Swofty Core again, and Play here asks to set the launch option again. When Steam is running, it restarts once.",
            game = name
        );
        let shell = cx.entity().downgrade();
        let root = self.store.root.clone();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, root, copy) = (shell.clone(), root.clone(), copy.clone());
            alert
                .title(tr("Remove the Steam launch option?"))
                .description(text.clone())
                .ok_text(tr("Remove"))
                .show_cancel(true)
                .on_ok(move |_, window, cx| {
                    window.close_dialog(cx);
                    let (root, copy) = (root.clone(), copy.clone());
                    shell
                        .update(cx, |_, cx| {
                            cx.spawn_in(window, async move |this, cx| {
                                let undone = cx
                                    .background_executor()
                                    .spawn(async move {
                                        let mut note = |n: ClientNote| {
                                            if let ClientNote::Log(line) = n {
                                                crate::app::app_log::note(&format!(
                                                    "settings: {name}: {line}"
                                                ));
                                            }
                                        };
                                        launch.undo_setup(&root, &copy, &mut note)
                                    })
                                    .await;
                                this.update_in(cx, |this, window, cx| {
                                    match undone {
                                        Ok(()) => {
                                            if let Some(side) =
                                                this.games.sides.iter_mut().find(|s| s.game() == game)
                                            {
                                                side.made_setup = None;
                                            }
                                            window.notify(
                                                Notification::success(tr(
                                                    "Steam's launch option was removed",
                                                )),
                                                cx,
                                            );
                                        }
                                        Err(e) => {
                                            crate::app::app_log::action("remove the Steam launch option")
                                                .failed(&e);
                                            window.notify(Notification::error(e.to_string()), cx);
                                        }
                                    }
                                    cx.notify();
                                })
                                .ok();
                            })
                            .detach();
                        })
                        .ok();
                    false
                })
        });
    }

    /// Stop: asks the side game's own process to close.
    pub(crate) fn stop_side(&mut self, cx: &mut Context<Self>) {
        let Some(run) = self.games.side_mut().and_then(|s| s.run.as_mut()) else {
            return;
        };
        let pid = run.started.game_pid();
        run.stopping = true;
        crate::app::app_log::note(&format!("play: asking pid {pid} to close"));
        if let Err(e) = swofty_core::platform::process::stop_process(pid) {
            crate::app::app_log::action("stop the game").failed(&e);
            run.stopping = false;
        }
        cx.notify();
    }

    /// Plays the copy of the side game `game` at `dir` from now on, and looks again at what Play set up for it.
    pub(crate) fn pick_side_copy(&mut self, game: GameId, dir: PathBuf, cx: &mut Context<Self>) {
        let Some(side) = self.games.sides.iter_mut().find(|s| s.game() == game) else {
            return;
        };
        side.picked = Some(dir.clone());
        let id = side.def.info.id;
        let mut config = self.store.config();
        config.game_copies.insert(id.to_owned(), dir);
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save the copy picked").failed(&e);
        }
        self.rediscover_games(cx);
        cx.notify();
    }

    pub(crate) fn reload_side(&mut self, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        let before = self.games.side().map(|s| s.listing.addons.clone());
        if let Some(side) = self.games.side_mut() {
            side.reload(&root);
        }
        if let Some(side) = self.games.side() {
            self.browser.sync_updates(&side.library);
        }
        if let Some(before) = before {
            self.load_new_level_addons(&before, cx);
        }
        cx.notify();
    }

    pub(crate) fn set_side_addon(&mut self, id: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        let Some(side) = self.games.side() else {
            return;
        };
        if let Err(e) = side.shelf.set_enabled(&root, id, on) {
            window.notify(Notification::error(e.to_string()), cx);
        }
        self.reload_side(cx);
    }

    pub(crate) fn uninstall_side_addon(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        let Some(side) = self.games.side() else {
            return;
        };
        let name = side
            .listing
            .addons
            .iter()
            .find(|a| a.manifest.id == id)
            .map_or_else(|| id.to_owned(), |a| a.manifest.name.clone());
        match side.shelf.uninstall(&root, id) {
            Ok(()) => window.notify(Notification::info(trf!("Removed {name}.", name = name)), cx),
            Err(e) => window.notify(Notification::error(e.to_string()), cx),
        }
        self.reload_side(cx);
    }

    /// Installs the files and folders dropped or picked into the side game's store, off the UI thread.
    pub(crate) fn install_side(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.overlays.dropping = false;
        let root = self.store.root.clone();
        let Some(side) = self.games.side() else {
            return;
        };
        let shelf = side.shelf;
        let name = side.def.info.name;
        cx.spawn_in(window, async move |this, cx| {
            let results = cx
                .background_executor()
                .spawn(async move {
                    paths
                        .iter()
                        .flat_map(|p| shelf.install(&root, p))
                        .collect::<Vec<_>>()
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                for result in results {
                    match result {
                        Ok(a) => window.notify(
                            Notification::success(trf!(
                                "Installed {addon} {version} for {game}; it is on.",
                                addon = a.manifest.name,
                                version = a.manifest.version,
                                game = name
                            )),
                            cx,
                        ),
                        Err(e) => window.notify(
                            Notification::error(e.to_string()).title(tr("Couldn't install the addon")),
                            cx,
                        ),
                    }
                }
                this.reload_side(cx);
                if this.navigation.page != Page::Addons {
                    this.open_page(Page::Addons, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn pick_side_addons(&mut self, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: true,
            prompt: Some(tr("Install").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                this.update_in(cx, |s, window, cx| s.install_side(paths, window, cx))
                    .ok();
            }
        })
        .detach();
    }
}

/// What a side game's start came to: the game started, or a change on this computer it needs first.
enum Begun {
    Started(Started),
    Ask(Setup),
}

/// Starts the copy in `copy` with `launch` for `opening`, making the change it needs first when `set_up`, else
/// handing that change back to be asked about.
fn start_game(
    launch: &'static dyn Launch,
    root: &Path,
    copy: &Path,
    opening: Opening,
    set_up: bool,
    how: How,
    note: &mut dyn FnMut(ClientNote),
) -> swofty_core::Result<Begun> {
    match set_up {
        true => launch.set_up(root, copy, note)?,
        false => {
            if let Some(setup) = launch.setup(root, copy)? {
                return Ok(Begun::Ask(setup));
            }
        }
    }
    let started = match opening {
        Opening::Game => launch.start(root, copy, how, note)?,
        Opening::Level(level) => launch.start_level(root, copy, &level, how, note)?,
        Opening::Editor(dir) => {
            let started = launch.start(root, copy, how, note)?;
            let open = Command::OpenEditor { dir };
            if let Err(e) = inbox::send(&started.session, &open) {
                crate::app::app_log::action("ask for the level editor").failed(&e);
            }
            started
        }
    };
    Ok(Begun::Started(started))
}

#[cfg(test)]
mod tests {
    use super::{Games, SideState, has_page, page_for, store_label, tabs_of};
    use crate::shell::Page;
    use crate::shell::tabs::{Tab, group_split};
    use swofty_core::game::{GameId, StoreId};
    use swofty_core::session::Config;

    #[test]
    fn f1_25_keeps_every_tab_and_page() {
        assert_eq!(tabs_of(GameId::F1_25), Tab::ALL);
        for page in [
            Page::News,
            Page::Addons,
            Page::Shaders,
            Page::Importer,
            Page::Tools,
            Page::Careers,
            Page::Database,
            Page::Multiplayer,
            Page::Coop,
            Page::Online,
            Page::Moderation,
            Page::Friends,
            Page::Profile,
            Page::Section(2),
        ] {
            assert!(has_page(GameId::F1_25, page));
            assert!(page_for(GameId::F1_25, page) == page);
        }
        assert!(!has_page(GameId::F1_25, Page::Levels));
        assert!(page_for(GameId::F1_25, Page::Levels) == Page::News);
    }

    #[test]
    fn overcooked_2_has_home_library_discover_levels_donate_and_friends_and_no_f1_pages() {
        assert_eq!(
            tabs_of(GameId::Overcooked2),
            [
                Tab::Home,
                Tab::Library,
                Tab::Discover,
                Tab::Levels,
                Tab::Store,
                Tab::Friends
            ]
        );
        for page in [
            Page::News,
            Page::Addons,
            Page::Browser,
            Page::Levels,
            Page::Store,
            Page::Settings,
            Page::Friends,
            Page::Profile,
        ] {
            assert!(has_page(GameId::Overcooked2, page));
        }
        for page in [
            Page::Shaders,
            Page::Importer,
            Page::Tools,
            Page::Careers,
            Page::Database,
            Page::Multiplayer,
            Page::Coop,
            Page::Online,
            Page::Moderation,
            Page::Section(0),
        ] {
            assert!(!has_page(GameId::Overcooked2, page));
        }
        assert!(page_for(GameId::Overcooked2, Page::Shaders) == Page::Addons);
        assert!(page_for(GameId::Overcooked2, Page::Section(1)) == Page::Addons);
        assert!(page_for(GameId::Overcooked2, Page::Multiplayer) == Page::News);
        assert!(page_for(GameId::Overcooked2, Page::Friends) == Page::Friends);
        assert!(page_for(GameId::Overcooked2, Page::Coop) == Page::News);
        assert!(page_for(GameId::Overcooked2, Page::Online) == Page::News);
        assert!(page_for(GameId::Overcooked2, Page::Moderation) == Page::News);
        assert!(page_for(GameId::Overcooked2, Page::Browser) == Page::Browser);
        for tab in tabs_of(GameId::Overcooked2) {
            assert!(has_page(GameId::Overcooked2, tab.home()));
        }
    }

    #[test]
    fn friends_is_the_right_hand_group_in_every_game_and_the_f1_online_tabs_stay_f1_only() {
        for game in GameId::ALL {
            let tabs = tabs_of(game);
            assert_eq!(tabs.last(), Some(&Tab::Friends), "{game:?}");
            let at = group_split(tabs).unwrap_or(tabs.len());
            assert!(tabs[at..].contains(&Tab::Friends), "{game:?}");
        }
        let oc2 = tabs_of(GameId::Overcooked2);
        assert_eq!(group_split(oc2), Some(oc2.len() - 1));
        for tab in [Tab::TimeTrial, Tab::Multiplayer, Tab::Coop] {
            assert!(!oc2.contains(&tab));
        }
    }

    #[test]
    fn a_copy_names_its_store() {
        assert_eq!(store_label(Some(StoreId::Steam { app_id: 728_880 })), "STEAM");
        assert_eq!(
            store_label(Some(StoreId::Epic {
                exe: "Overcooked2.exe"
            })),
            "EPIC"
        );
        assert_eq!(store_label(None), "FOLDER");
    }

    #[test]
    fn the_picked_game_is_read_from_the_config_and_unknown_ones_fall_back_to_f1_25() {
        let root = std::env::temp_dir().join(format!("swofty-games-axis-{}", std::process::id()));
        let mut config = Config::default();
        assert_eq!(Games::new(&root, &config).active, GameId::F1_25);
        config.game = Some("overcooked_2".into());
        let games = Games::new(&root, &config);
        assert_eq!(games.active, GameId::Overcooked2);
        assert_eq!(games.offered(), [GameId::F1_25, GameId::Overcooked2]);
        assert!(games.side().is_some_and(|s| s.state() == SideState::Detecting));
        config.game = Some("minecraft".into());
        assert_eq!(Games::new(&root, &config).active, GameId::F1_25);
        std::fs::remove_dir_all(&root).ok();
    }
}
