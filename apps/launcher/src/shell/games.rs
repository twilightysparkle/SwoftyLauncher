//! The game the launcher shows, picked in the bottom left of the play bar. F1 25 is the shell as it always was;
//! every other game is a [`Side`]: its copies, its own addon store and its Play, all through the services on its
//! `GameDef`, so a new game needs a `GameDef` and nothing here.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::component::WindowExt;
use gpui_kit::*;
use swofty_core::game::{GameId, StoreId};
use swofty_core::games::overcooked_2::inbox::{self, Command};
use swofty_core::games::{
    self, Addons, CareerMigration, CareerWarning, Exit, Found, GameDef, How, Launch, Listing, Setup,
    StaleLook, Started,
};
use swofty_core::online::server::usage;
use swofty_core::platform::ClientNote;
use swofty_core::session::Config;
use swofty_i18n::{tr, trf, trn};

use crate::features::browser::Browser;
use crate::features::career_notice::{SeenSeasons, seasons_to_ask};
use crate::services::library::Library;
use crate::shell::notices::{Notification, Notify};
use crate::shell::tabs::Tab;
use crate::shell::{Page, Shell};
use crate::ui::Answers;
use crate::ui::scale::px;

/// How often a running game is checked for having closed.
const TICK: Duration = Duration::from_secs(1);
/// How often the copies of the games are looked for again.
const REDISCOVER: Duration = Duration::from_secs(20);
/// How long after a Play gave up waiting for its game the launcher still looks for the game starting late.
const FOLLOW_FOR: Duration = Duration::from_secs(30 * 60);

/// A game the launcher started and follows until it closes.
pub(crate) struct Run {
    pub(crate) started: Started,
    pub(crate) at: u64,
    pub(crate) stopping: bool,
    /// The session's usage report, ended when the game closes.
    pub(crate) usage: Option<usage::Session>,
}

/// What a start waits on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// A step of the start, by its English text.
    Step(&'static str),
    /// The launchers of other players in the room, as the player reads it.
    Launchers(String),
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

/// A value of a [`Side`] that is slow to find, so it is looked for off the UI thread. Only the answer to the latest
/// ask is kept, and the last one found stays until then.
pub(crate) struct Lookup<T> {
    pub(crate) found: Option<T>,
    asked: u64,
    due: bool,
}

impl<T> Default for Lookup<T> {
    fn default() -> Self {
        Self {
            found: None,
            asked: 0,
            due: false,
        }
    }
}

impl<T> Lookup<T> {
    fn ask(&mut self) {
        self.asked += 1;
        self.due = true;
    }

    /// Forgets the value and every look still running.
    fn clear(&mut self) {
        self.asked += 1;
        self.due = false;
        self.found = None;
    }

    /// The number of the ask to look for now, once.
    fn take(&mut self) -> Option<u64> {
        std::mem::take(&mut self.due).then_some(self.asked)
    }

    /// Keeps `found` if nothing was asked since `ask`, and says whether it did.
    fn answer(&mut self, ask: u64, found: Option<T>) -> bool {
        let latest = ask == self.asked;
        if latest {
            self.found = found;
        }
        latest
    }
}

/// The questions about careers the player has already answered with Play anyway.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct Accepted {
    /// Careers that need add-on tracks, and the question of which track old rounds were.
    pub(crate) careers: bool,
    pub(crate) seasons: bool,
    /// Starting with the old copy of the launcher's files left in the game folder.
    pub(crate) old_copies: bool,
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
    pub(crate) stage: Arc<Mutex<Option<Stage>>>,
    pub(crate) notice: Option<String>,
    pub(crate) ended: Option<Ended>,
    /// The change Play made on this computer for the copy, which Settings can take back.
    pub(crate) made_setup: Option<Setup>,
    /// An addon change waits for the game to close before the game's files follow it; set off the UI thread.
    pub(crate) waits: bool,
    /// The native capabilities a multiplayer room's session armed for the copy, which the Library and the play bar
    /// say; set off the UI thread.
    pub(crate) armed: Vec<String>,
    /// The look the running game has to restart to load, when its newest career's is not the one the game mounted at
    /// launch.
    pub(crate) stale_look: Option<StaleLook>,
    /// The options of the game's own core, which its Swofty card lists.
    pub(crate) core_options: Vec<swofty_core::games::CoreOption>,
    /// Why Play would refuse the game's next build, which its Swofty card shows.
    pub(crate) core_problems: Vec<String>,
    /// The career types of the game's saves and addons, which the Library warns about and lists on the addon's page.
    pub(crate) careers: swofty_core::games::Careers,
    /// The copy whose saves `careers` was read from.
    careers_from: Option<PathBuf>,
    pub(crate) careers_open: bool,
    /// The season addon whose saves the career notice shows in full.
    pub(crate) careers_saves: Option<String>,
    /// Each installed addon's options by its id, which the addon's panel in the Library lists; an addon without
    /// options has none here.
    pub(crate) addon_options: HashMap<String, Vec<swofty_core::games::CoreOption>>,
    /// The installed addons whose tracks the copy can't take.
    pub(crate) needs_steam: Vec<String>,
    /// A mod installed in the copy that turns the native core's crash protection off.
    pub(crate) mod_conflict: Option<String>,
    /// A mod in the copy that can clash with the addons on ([`Launch::mod_warning`]); shown, never moved.
    pub(crate) mod_warning: Option<String>,
    /// How many mods moved aside can be put back.
    pub(crate) mod_asides: usize,
    /// The careers moved aside, which can be put back.
    pub(crate) asides: Vec<swofty_core::games::AsideCareer>,
    /// The newest career save, when it names tracks the copy can't load.
    pub(crate) unloadable: Lookup<swofty_core::games::UnloadableCareer>,
    /// Every career save is being read before the player is asked to take the game's files out.
    pub(crate) checking_undo: bool,
    /// Why no native files are placed in the copy, for Settings.
    pub(crate) native_note: Option<String>,
    /// The copy's Steam API file is not the one Steam installed, which the play bar says; set off the UI thread.
    pub(crate) odd_file: bool,
    /// When the Play that gave up waiting for the game was pressed, while the launcher looks for the game starting
    /// late.
    pub(crate) gave_up: Option<SystemTime>,
    /// A look for a game whose Play gave up runs off the UI thread now.
    following: bool,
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
            waits: false,
            armed: Vec::new(),
            stale_look: None,
            core_options: Vec::new(),
            core_problems: Vec::new(),
            careers: swofty_core::games::Careers::default(),
            careers_from: None,
            careers_open: false,
            careers_saves: None,
            addon_options: HashMap::new(),
            needs_steam: Vec::new(),
            mod_conflict: None,
            mod_warning: None,
            mod_asides: 0,
            asides: Vec::new(),
            unloadable: Lookup::default(),
            checking_undo: false,
            native_note: None,
            odd_file: false,
            gave_up: None,
            following: false,
        };
        side.reload(root);
        side
    }

    pub(crate) fn game(&self) -> GameId {
        self.def.info.game
    }

    /// Reads the installed addons again.
    pub(crate) fn reload(&mut self, root: &Path) {
        use crate::app::app_log::ui_step;
        let step = ui_step("reading the installed addons");
        self.listing = self.shelf.list(root);
        drop(step);
        let step = ui_step("reading the core's options");
        self.core_options = self.shelf.core_options(root);
        drop(step);
        let step = ui_step("checking the core's problems");
        self.core_problems = self.shelf.core_problems(root);
        drop(step);
        self.scan_careers(root);
        let step = ui_step("reading each addon's options");
        self.addon_options = self
            .listing
            .addons
            .iter()
            .map(|a| {
                (
                    a.manifest.id.clone(),
                    self.shelf.addon_options(root, &a.manifest.id),
                )
            })
            .filter(|(_, options)| !options.is_empty())
            .collect();
        drop(step);
        let step = ui_step("reading the active profile");
        self.library = Library::of_side(self.shelf, root, &self.listing, self.core_manifest());
        drop(step);
        self.refresh_copy(root);
    }

    fn scan_careers(&mut self, root: &Path) {
        let _step = crate::app::app_log::ui_step("reading the career saves");
        self.careers_from = self.copy().map(|c| c.dir.clone());
        self.careers = self.shelf.careers(root, self.careers_from.as_deref());
    }

    /// Reads the careers again when the copy Play uses is no longer the one they were read from.
    fn follow_copy(&mut self, root: &Path) {
        if self.copy().map(|c| &c.dir) != self.careers_from.as_ref() {
            self.scan_careers(root);
        }
    }

    /// What depends on the copy Play uses: whether it takes tracks of an id of their own and which addons need the
    /// Steam copy, the careers moved aside and the Settings line about native.
    pub(crate) fn refresh_copy(&mut self, root: &Path) {
        let _step = crate::app::app_log::ui_step("looking at the game copy");
        let (launch, dir) = (self.def.launch, self.copy().map(|c| c.dir.clone()));
        self.asides = launch.map(|l| l.careers_aside(root)).unwrap_or_default();
        self.mod_asides = launch.map_or(0, |l| l.mod_asides(root));
        match (launch, dir) {
            (Some(l), Some(dir)) => {
                self.mod_conflict = l.mod_conflict(&dir);
                self.mod_warning = l.mod_warning(root, &dir);
                self.needs_steam = l.needs_steam_copy(root, &dir);
                self.unloadable.ask();
                self.native_note = l.native_note(&dir);
            }
            _ => {
                self.unloadable.clear();
                self.mod_conflict = None;
                self.mod_warning = None;
                self.needs_steam.clear();
                self.native_note = None;
            }
        }
    }

    /// The copy Play uses: the one the player picked while it is there, else the first one found.
    pub(crate) fn copy(&self) -> Option<&Found> {
        games::detect::play_copy(self.def.info, &self.copies, self.picked.as_deref())
    }

    pub(crate) fn on(&self) -> usize {
        self.listing.addons.iter().filter(|a| a.enabled).count()
    }

    /// The version in the core's `core.json`, which every side game's core keeps the same way.
    pub(crate) fn core_version(&self) -> Option<String> {
        let dir = self.core.as_deref()?;
        swofty_core::games::overcooked_2::core_dir::CoreDir(dir.to_path_buf())
            .versions()
            .core
    }

    /// The Swofty Core as the Library lists it: the built-in addon that loads the game's addons, with the version
    /// in its `core.json`; none while the core is missing.
    pub(crate) fn core_manifest(&self) -> Option<swofty_core::manifest::AddonManifest> {
        self.core.as_ref()?;
        let game = self.def.info.name;
        let value = serde_json::json!({
            "schema_version": 1,
            "id": swofty_core::addons::builtin::CORE_ID,
            "name": "Swofty Core",
            "version": self.core_version().unwrap_or_else(|| "0.0.0".to_owned()),
            "author": "Swofty",
            "description": trf!(
                "Loads your {game} addons in the game. It comes with Swofty Launcher and is always on.",
                game = game
            ),
            "compat": { "game": self.def.info.id },
        });
        serde_json::from_value(value).ok()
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
    pub(crate) fn stage(&self) -> Option<String> {
        self.stage.lock().ok()?.as_ref().map(|stage| match stage {
            Stage::Step(text) => tr(text).to_owned(),
            Stage::Launchers(text) => text.clone(),
        })
    }

    /// The other players' launchers a room's start waits for now, as the player reads it.
    pub(crate) fn launchers_waited(&self) -> Option<String> {
        match self.stage.lock().ok()?.as_ref()? {
            Stage::Launchers(text) if self.starting => Some(text.clone()),
            _ => None,
        }
    }

    /// Takes a finished run: the files it placed are taken out, its usage report is ended off the UI thread and
    /// what the core reported is kept.
    fn reap(&mut self) -> Option<Exit> {
        let run = self.run.as_mut()?;
        let status = run.started.exited()?;
        let run = self.run.take()?;
        if self.game() == GameId::F1Manager24
            && let Some(paused) =
                swofty_core::games::f1_manager_24::native::looks_paused(&run.started.session)
        {
            crate::app::app_log::note(&format!("games: {paused}"));
            self.notice = Some(paused);
        }
        if self.game() == GameId::F1Manager24 && !run.started.placed.is_empty() {
            let ran = (crate::services::game::now_secs() as u64).saturating_sub(run.at) as i64;
            let copy = self.copy().map(|c| c.dir.clone());
            if let Some(saved) = copy
                .as_deref()
                .and_then(swofty_core::games::f1_manager_24::saved_dir)
            {
                let line = swofty_core::games::f1_manager_24::stand_in::ran_line(&saved, ran);
                crate::app::app_log::note(&format!("games: {line}"));
            }
            let exit_code = status.session_end(self.def.info.name, run.stopping).exit_code;
            let gave_up = copy
                .as_deref()
                .and_then(swofty_core::games::f1_manager_24::saved_dir)
                .and_then(|saved| {
                    swofty_core::games::f1_manager_24::stand_in::after_session(
                        &run.started.session,
                        &saved,
                        ran,
                        exit_code,
                        run.stopping,
                    )
                });
            if let Some(why) = gave_up {
                crate::app::app_log::note(&format!("games: {why}"));
                self.notice = Some(why);
            } else if let Some(why) =
                swofty_core::games::f1_manager_24::modules::copy_notice_in(&run.started.session)
            {
                crate::app::app_log::note(&format!("games: {why}"));
                self.notice = Some(why);
            } else if let Some(why) = copy.and_then(|dir| {
                use swofty_core::games::f1_manager_24::{native, stand_in};
                let mut why = native::not_loaded(&dir, &run.started.session, ran)?;
                if let Some(note) = stand_in::next_start_note(&dir, &run.started.session) {
                    why = format!("{why} {note}");
                }
                Some(why)
            }) {
                crate::app::app_log::note(&format!("games: {why}"));
                self.notice = Some(translated_not_loaded(why));
            } else if let Some(why) =
                swofty_core::games::f1_manager_24::native::core_not_started(&run.started.session, ran)
            {
                crate::app::app_log::note(&format!("games: {why}"));
                self.notice = Some(why);
            }
        }
        run.started.finish();
        let end = status.session_end(self.def.info.name, run.stopping);
        if self.game() == GameId::F1Manager24
            && !run.stopping
            && let Some(why) = swofty_core::games::f1_manager_24::native::note_outside_end(
                &run.started.session,
                end.exit_code,
            )
        {
            crate::app::app_log::note(&format!("games: {} {why}", self.def.info.name));
        }
        if self.game() == GameId::F1Manager24
            && !run.stopping
            && let Some(saved) = self
                .copy()
                .and_then(|c| swofty_core::games::f1_manager_24::saved_dir(&c.dir))
            && swofty_core::games::f1_manager_24::native::mark_looks_fault(
                &saved,
                &run.started.session,
                end.exit_code,
            )
        {
            crate::app::app_log::note(&format!(
                "games: {} ended ({status}) close to a car look apply; a fault the core saw, or a second such end in a row, pauses the car looks",
                self.def.info.name
            ));
        }
        if let Some(report) = run.usage {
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

fn translated_not_loaded(why: String) -> String {
    use swofty_core::games::f1_manager_24::native;
    match why.as_str() {
        native::WINE_HEROIC => tr("SWOFTY native layer did not load: Wine loaded its own version.dll instead of the one in the game's Win64 folder. Add-on tracks, and careers that use them, won't work in this session. Quit Heroic completely, from its tray icon too, then press Play again.").to_owned(),
        native::WINE_STEAM => tr("SWOFTY native layer did not load: Wine loaded its own version.dll instead of the one in the game's Win64 folder. Add-on tracks, and careers that use them, won't work in this session. Set the game's Steam launch options to WINEDLLOVERRIDES=\"version=n,b\" %command%, then press Play again.").to_owned(),
        _ => why,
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
    /// The addon updates of each game without an Addon Browser now, from its last catalog check or from its browser
    /// when that was let go.
    pub(crate) checked: HashMap<GameId, Vec<swofty_core::catalog::Update>>,
    /// A change of game asked for while the Addon Browser was working, made once it has finished
    /// ([`Shell::show_game_then`]).
    pending: Option<Pending>,
    /// The game whose Play stands out for an invite that waited for the Addon Browser: the player presses it, it is
    /// never pressed for them.
    pub(crate) invited: Option<GameId>,
}

/// What follows a change of game: the page it opens, the comment it shows or the room it joins.
pub(crate) type Then = Box<dyn FnOnce(&mut Shell, &mut Window, &mut Context<Shell>)>;

/// A change of game waiting for the Addon Browser to finish, and what follows it.
struct Pending {
    game: GameId,
    then: Then,
}

/// What [`Shell::show_game_then`] does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Switch {
    /// The game is on screen, or one the picker doesn't offer: what follows happens in the game on screen.
    Stay,
    /// Shows the game, then what follows.
    Now,
    /// Waits for the Addon Browser to finish first.
    Wait,
}

/// What a start asked for one game does with the game on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Begin {
    /// The game asked for is on screen: it starts.
    Start,
    /// It came on screen after a wait: its Play stands out, and the player presses it.
    Prompt,
    /// Another game is on screen, and nothing starts in its place.
    Nothing,
}

/// How a start asked for `asked` goes with `active` on screen, `waited` when the change to it had to wait.
pub(crate) fn begin(asked: GameId, active: GameId, waited: bool) -> Begin {
    match (asked == active, waited) {
        (false, _) => Begin::Nothing,
        (true, true) => Begin::Prompt,
        (true, false) => Begin::Start,
    }
}

/// How a change to `game` from `active` goes while the Addon Browser is `busy`.
pub(crate) fn switch(game: GameId, active: GameId, offered: &[GameId], busy: bool) -> Switch {
    if game == active || !offered.contains(&game) {
        Switch::Stay
    } else if busy {
        Switch::Wait
    } else {
        Switch::Now
    }
}

/// How often a change of game waiting for the Addon Browser looks again.
const PENDING_TICK: Duration = Duration::from_millis(250);

/// Whether the last install queued or running, of those counted in `queued`, has just finished.
fn queue_emptied(queued: &mut usize, now: usize) -> bool {
    std::mem::replace(queued, now) > 0 && now == 0
}

/// A side game in one pass of [`Shell::tidy_games`]: `apply` when it is neither running nor starting and the pass
/// applies.
struct TidyPass {
    game: GameId,
    name: &'static str,
    launch: &'static dyn swofty_core::games::Launch,
    copy: Option<PathBuf>,
    apply: bool,
}

/// The native capabilities a multiplayer room's session holds a grant for in the F1 Manager 2024 copy `dir`.
fn room_armed(dir: &Path) -> Vec<String> {
    swofty_core::games::f1_manager_24::native::live_grant(dir, swofty_core::catalog::now_secs())
        .filter(|g| g.is_for(dir))
        .map(|g| g.capabilities)
        .unwrap_or_default()
}

/// The default tabs for a game. A game with its own addon store can also have Levels after Discover, and has
/// Friends on the right as every game does; F1 Manager 2024 has its DB Editor right of Library, and its Multiplayer
/// before Friends on the right, as F1 25 has its online tabs.
pub(crate) fn tabs_of(game: GameId) -> &'static [Tab] {
    if game == GameId::F1Manager24 {
        return &[
            Tab::Home,
            Tab::Library,
            Tab::SaveEditor,
            Tab::Discover,
            Tab::Store,
            Tab::Multiplayer,
            Tab::Friends,
        ];
    }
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
/// addons, its Addon Browser, its levels when it has custom levels, friends, and the launcher's own pages. F1 Manager
/// 2024 also has its DB Editor, its own Multiplayer page, and the Tools and pages of its launcher addons.
pub(crate) fn has_page(game: GameId, page: Page) -> bool {
    let def = games::def(game);
    if page == Page::Levels {
        return def.caps().levels;
    }
    if page == Page::SaveEditor {
        return game == GameId::F1Manager24;
    }
    if game == GameId::F1Manager24
        && matches!(page, Page::Multiplayer | Page::LibraryTools | Page::Section(_))
    {
        return true;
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
            checked: HashMap::new(),
            pending: None,
            invited: None,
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

    /// The run of `game`, whichever game is on screen.
    fn run_mut(&mut self, game: GameId) -> Option<&mut Run> {
        self.sides.iter_mut().find(|s| s.game() == game)?.run.as_mut()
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
        self.games.tabs()
    }

    /// The tabs in the top bar: the game's, less Friends, which is the dock.
    pub(crate) fn nav_tabs(&self) -> Vec<Tab> {
        self.game_tabs()
            .iter()
            .copied()
            .filter(|t| *t != Tab::Friends)
            .collect()
    }

    /// The tab lit in the bar: the open page's. Under a profile it is the tab of the page the profile was opened
    /// from, or Friends when it was opened from outside the pages or from a page with no tab.
    pub(crate) fn current_tab(&self) -> Option<Tab> {
        match self.navigation.page {
            Page::Profile => self
                .profile_origin_tab()
                .or_else(|| self.signed_in().then_some(Tab::Friends)),
            page => page.tab(),
        }
    }

    /// The tab of the page the open profile was opened from, when it was opened from a page with one.
    pub(crate) fn profile_origin_tab(&self) -> Option<Tab> {
        if self.navigation.profile_outside {
            return None;
        }
        self.navigation.profile_from.tab()
    }

    /// The catalogs the launcher holds, each with its game: the Addon Browser's on screen, then the one kept for the
    /// game shown before.
    pub(crate) fn held_catalogs(&self) -> Vec<(GameId, &[swofty_core::catalog::Addon])> {
        std::iter::once(&self.browser)
            .chain(self.games.parked.as_ref())
            .map(|b| (b.game, b.addons.as_slice()))
            .collect()
    }

    /// The library the Addon Browser compares the catalog with: the active game's.
    pub(crate) fn browser_library(&self) -> &Library {
        self.lib()
    }

    /// The active game's library, which the Library page shows.
    pub(crate) fn lib(&self) -> &Library {
        match self.games.side() {
            Some(side) => &side.library,
            None => &self.library,
        }
    }

    pub(crate) fn lib_mut(&mut self) -> &mut Library {
        match self.games.side_mut() {
            Some(side) => &mut side.library,
            None => &mut self.library,
        }
    }

    /// Where the Library page changes the active game's addons.
    pub(crate) fn game_store(&self) -> crate::services::game_store::GameStore {
        use crate::services::game_store::GameStore;
        match self.games.side() {
            Some(side) => GameStore::Side {
                addons: side.shelf,
                root: self.store.root.clone(),
            },
            None => GameStore::F1(self.store.clone()),
        }
    }

    /// With profiles turned off, every game whose active profile is vanilla goes to the profile the launcher then
    /// works on: its default one, else its first modded one.
    pub(crate) fn leave_vanilla_everywhere(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::dialogs::profiles::implicit_profile;
        use crate::services::library::ProfileItem;
        let active = self.library.profile.name.clone();
        if let Some(name) = implicit_profile(&self.library.profiles, &active) {
            self.launching.play_pending.cancel();
            if let Err(e) = self.store.set_active_profile(&name) {
                crate::app::app_log::action("switch profile").failed(&e);
                window.notify(Notification::error(e.to_string()), cx);
            }
            self.reload_in_background(cx);
        }
        let root = self.store.root.clone();
        let mut moved = false;
        for side in &mut self.games.sides {
            let profiles: Vec<ProfileItem> = side
                .shelf
                .profile_names(&root)
                .unwrap_or_default()
                .into_iter()
                .map(|name| ProfileItem { name })
                .collect();
            let Some(name) = implicit_profile(&profiles, &side.shelf.active_profile(&root)) else {
                continue;
            };
            if let Err(e) = side.shelf.switch_profile(&root, &name) {
                crate::app::app_log::action("switch profile").failed(&e);
                window.notify(Notification::error(e.to_string()), cx);
                continue;
            }
            side.reload(&root);
            moved = true;
        }
        if moved {
            self.settle_career_notice();
            if let Some(side) = self.games.side() {
                self.browser.sync_updates(&side.library);
            }
            self.tidy_or_check_games(false, cx);
            cx.notify();
        }
    }

    /// Reads the active game's library again after a change; a side game's files follow once it is closed.
    pub(crate) fn reload_lib(&mut self, cx: &mut Context<Self>) {
        match self.games.side() {
            Some(_) => {
                self.reload_side(cx);
                self.tidy_or_check_games(false, cx);
            }
            None => self.reload(cx),
        }
    }

    /// Shows `game`, as the player picks it ([`Shell::switch_game`]): a change of game still waiting from a
    /// notification or an invite is dropped.
    pub(crate) fn pick_game(&mut self, game: GameId, window: &mut Window, cx: &mut Context<Self>) {
        // One click also during an install. A later pick replaces the pending destination.
        self.show_game_then(game, window, cx, |_, _, _| {});
    }

    /// Whether [`Shell::show_game_then`] for `game` waits for the Addon Browser now.
    pub(crate) fn switch_waits(&self, game: GameId) -> bool {
        switch(
            game,
            self.games.active,
            &self.games.offered(),
            self.browser.busy(),
        ) == Switch::Wait
    }

    /// Shows `game` and then does `then` there: at once when the Addon Browser is free, else once it has finished,
    /// with a notice saying so. A later change of game, the player's own pick or another one asked for this way,
    /// takes its place. A game the picker doesn't offer is left alone and `then` happens in the game on screen.
    pub(crate) fn show_game_then(
        &mut self,
        game: GameId,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    ) {
        match switch(
            game,
            self.games.active,
            &self.games.offered(),
            self.browser.busy(),
        ) {
            Switch::Stay => {
                self.games.pending = None;
                then(self, window, cx);
            }
            Switch::Now => {
                self.games.pending = None;
                self.switch_game(game, window, cx);
                then(self, window, cx);
            }
            Switch::Wait => {
                window.notify(
                    Notification::info(trf!(
                        "{game} opens once Discover has finished.",
                        game = game.info().name
                    )),
                    cx,
                );
                let waiting = self.games.pending.is_some();
                self.games.pending = Some(Pending {
                    game,
                    then: Box::new(then),
                });
                if !waiting {
                    self.follow_pending(window, cx);
                }
            }
        }
    }

    /// Makes the waiting change of game once the Addon Browser is free.
    fn follow_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(PENDING_TICK).await;
                let done = this.update_in(cx, |shell, window, cx| {
                    if shell.browser.busy() {
                        return shell.games.pending.is_none();
                    }
                    if let Some(Pending { game, then }) = shell.games.pending.take() {
                        shell.show_game_then(game, window, cx, then);
                    }
                    true
                });
                if done.unwrap_or(true) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Activates a game once any install that owns the current library has finished.
    fn switch_game(&mut self, game: GameId, window: &mut Window, cx: &mut Context<Self>) {
        self.games.invited = None;
        self.browser.leave_game();
        let root = self.store.root.clone();
        let next = match self.games.parked.take() {
            Some(b) if b.game == game => b,
            parked => {
                if let Some(gone) = &parked {
                    self.games.checked.insert(gone.game, gone.updates.clone());
                }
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
        self.settle_career_notice();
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
        // A section's place is in the list of the game left.
        let leaving = |page: Page| match page {
            Page::Section(_) => Page::LibraryTools,
            page => page,
        };
        let page = page_for(game, leaving(self.navigation.page));
        let profile_from = page_for(game, leaving(self.navigation.profile_from));
        self.addon_views.views.clear();
        self.navigation.page = Page::News;
        self.navigation.cursor = None;
        self.navigation.open_addon = None;
        self.addons.clear_selection();
        self.open_page(page, cx);
        if self.navigation.page == Page::Profile {
            self.navigation.profile_from = profile_from;
        }
        self.rediscover_games(cx);
        self.run_startup(window, cx);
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
                            let copy =
                                swofty_core::games::detect::play_copy(d.info, &copies, picked.as_deref())
                                    .map(|c| &c.dir);
                            let made = copy.and_then(|dir| d.launch?.made_setup(&root, dir));
                            let odd_file = d.info.game == GameId::F1Manager24
                                && copy.is_some_and(|dir| {
                                    swofty_core::games::f1_manager_24::steam_file::not_original(dir)
                                });
                            (
                                d.info.game,
                                copies,
                                d.loader.and_then(|l| l.core_dir()),
                                made,
                                odd_file,
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                let root = this.store.root.clone();
                for (game, copies, core, made, odd_file) in found {
                    if let Some(side) = this.games.sides.iter_mut().find(|s| s.game() == game) {
                        side.copies = copies;
                        side.core = core;
                        side.detected = true;
                        side.made_setup = made;
                        side.odd_file = odd_file;
                        side.refresh_copy(&root);
                        side.follow_copy(&root);
                    }
                }
                this.settle_career_notice();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Looks for the careers the copies can't load where a side asked, off the UI thread: unpacking a save is too slow
    /// for it.
    pub(crate) fn look_for_unloadable(&mut self, cx: &mut Context<Self>) {
        for side in &mut self.games.sides {
            let Some(ask) = side.unloadable.take() else {
                continue;
            };
            let (Some(launch), Some(dir)) = (side.def.launch, side.copy().map(|c| c.dir.clone())) else {
                continue;
            };
            let (game, root) = (side.game(), self.store.root.clone());
            cx.spawn(async move |this, cx| {
                let found = cx
                    .background_executor()
                    .spawn(async move { launch.career_unloadable(&root, &dir) })
                    .await;
                this.update(cx, |this, cx| {
                    let side = this.games.sides.iter_mut().find(|s| s.game() == game);
                    if side.is_some_and(|s| s.unloadable.answer(ask, found)) {
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Follows the games the launcher started and looks for copies now and then.
    pub(crate) fn watch_games(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut since = Instant::now();
            let mut tidied: Option<Instant> = None;
            let started = Instant::now();
            let mut checked: Option<Instant> = None;
            let mut queued = 0;
            loop {
                cx.background_executor().timer(TICK).await;
                let alive = this.update(cx, |this, cx| {
                    let _step = crate::app::app_log::ui_step("the games tick");
                    let emptied = queue_emptied(&mut queued, this.download_pending());
                    if emptied || tidied.is_none_or(|t| t.elapsed() >= REDISCOVER) {
                        tidied = Some(Instant::now());
                        this.tidy_games(cx);
                    }
                    if started.elapsed() >= REDISCOVER
                        && checked.is_none_or(|t| t.elapsed() >= crate::features::browser::ELSEWHERE_STALE)
                    {
                        checked = Some(Instant::now());
                        this.check_elsewhere_updates(cx);
                    }
                    if this.games.sides.iter().any(|s| s.starting) {
                        cx.notify();
                    }
                    let step = crate::app::app_log::ui_step("looking whether a game closed");
                    let mut ended = Vec::new();
                    for side in &mut this.games.sides {
                        if let Some(status) = side.reap() {
                            ended.push(side.game());
                            crate::app::app_log::note(&format!(
                                "games: {} closed ({status})",
                                side.def.info.name
                            ));
                            cx.notify();
                        }
                    }
                    if ended.contains(&GameId::F1Manager24) {
                        this.manager_game_closed(cx);
                    }
                    if !ended.is_empty() {
                        this.update_discord_presence();
                    }
                    drop(step);
                    this.manager_each_second(cx);
                    this.follow_games(cx);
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

    /// Tidies every side game not running or starting now, off the UI thread: takes out of the game folders what
    /// sessions left there when the launcher or a game died, and brings the addon files a game keeps in its folder
    /// up to date with its addons; then, for a game it changed, reads again what Play keeps changed on this computer
    /// and the addons with the conflicts the new build found, and, for every side game, whether its addon changes
    /// wait for it to close.
    fn tidy_games(&mut self, cx: &mut Context<Self>) {
        self.tidy_or_check_games(true, cx);
    }

    /// [`Self::tidy_games`] when `apply`, else only reads again whether each game's addon changes wait for it to close.
    fn tidy_or_check_games(&mut self, apply: bool, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        let installing = self.download_pending() > 0;
        let sides: Vec<TidyPass> = self
            .games
            .sides
            .iter()
            .filter_map(|s| {
                Some(TidyPass {
                    game: s.game(),
                    name: s.def.info.name,
                    launch: s.def.launch?,
                    copy: s.copy().map(|c| c.dir.clone()),
                    apply: apply && s.run.is_none() && !s.starting,
                })
            })
            .collect();
        if sides.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    sides
                        .into_iter()
                        .map(|s| {
                            let lines = match (s.apply, installing) {
                                (false, _) => Vec::new(),
                                (true, true) => s.launch.tidy_without_rebuild(&root),
                                (true, false) => s.launch.tidy(&root),
                            };
                            for line in &lines {
                                crate::app::app_log::note(&format!("games: {}: {line}", s.name));
                            }
                            let armed = match (s.game, &s.copy) {
                                (GameId::F1Manager24, Some(dir)) => room_armed(dir),
                                _ => Vec::new(),
                            };
                            let stale = s.copy.as_deref().and_then(|dir| s.launch.stale_look(&root, dir));
                            let made = (!lines.is_empty())
                                .then(|| s.copy.and_then(|dir| s.launch.made_setup(&root, &dir)));
                            (s.game, made, s.launch.waits_for_exit(&root), armed, stale)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                let _step = crate::app::app_log::ui_step("taking in a finished tidy");
                let root = this.store.root.clone();
                for (game, made, waits, armed, stale) in done {
                    let Some(side) = this.games.sides.iter_mut().find(|s| s.game() == game) else {
                        continue;
                    };
                    if side.waits != waits || side.armed != armed || side.stale_look != stale {
                        side.waits = waits;
                        side.armed = armed;
                        side.stale_look = stale;
                        cx.notify();
                    }
                    if let Some(made) = made {
                        side.made_setup = made;
                        side.reload(&root);
                        cx.notify();
                    }
                }
                this.settle_career_notice();
            })
            .ok();
        })
        .detach();
    }

    /// Follows, off the UI thread, a side game whose Play gave up waiting for it and that started after all, as if
    /// Play had found it: the Library shows it running and its error goes.
    fn follow_games(&mut self, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        for side in &mut self.games.sides {
            let Some(since) = side.gave_up else {
                continue;
            };
            if side.run.is_some() || side.starting || side.following {
                continue;
            }
            if since.elapsed().is_ok_and(|e| e >= FOLLOW_FOR) {
                side.gave_up = None;
                continue;
            }
            let (Some(launch), Some(copy)) = (side.def.launch, side.copy().map(|c| c.dir.clone())) else {
                continue;
            };
            side.following = true;
            let game = side.game();
            let name = side.def.info.name;
            let root = root.clone();
            cx.spawn(async move |this, cx| {
                let found = cx
                    .background_executor()
                    .spawn(async move {
                        let started = launch.follow(&root, &copy, since)?;
                        let report = usage::Session::start(&root, game, &copy, None);
                        Some((started, report))
                    })
                    .await;
                this.update(cx, |this, cx| {
                    let Some(side) = this.games.sides.iter_mut().find(|s| s.game() == game) else {
                        return;
                    };
                    side.following = false;
                    let Some((started, report)) = found else {
                        return;
                    };
                    if this.take_up_game(game, started, report) {
                        crate::app::app_log::note(&format!("play: {name} started after Play gave up"));
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Follows the side game `started`, which runs without a Play of this launcher, as if it had started it. False when
    /// it follows one already or is starting one.
    pub(crate) fn take_up_game(
        &mut self,
        game: GameId,
        started: Started,
        usage: Option<usage::Session>,
    ) -> bool {
        let Some(side) = self.games.sides.iter_mut().find(|s| s.game() == game) else {
            return false;
        };
        if side.run.is_some() || side.starting {
            return false;
        }
        crate::app::app_log::note(&format!(
            "play: {} runs already, pid {}, session {}; following it",
            side.def.info.name,
            started.pid(),
            started.session.display()
        ));
        side.gave_up = None;
        side.notice = None;
        side.run = Some(Run {
            started,
            at: crate::services::game::now_secs() as u64,
            stopping: false,
            usage,
        });
        self.update_discord_presence();
        true
    }

    /// Play for the side game: writes the session and starts the game with its core, off the UI thread.
    pub(crate) fn play_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.games.invited = None;
        self.start_side(Opening::Game, window, cx);
    }

    /// Starts the side game for `opening`: its main menu, a custom level, or its level editor. A start that needs a
    /// change on this computer first, such as the game's Steam launch option, asks the player before it is made.
    pub(crate) fn start_side(&mut self, opening: Opening, window: &mut Window, cx: &mut Context<Self>) {
        self.start_side_with(opening, false, Accepted::default(), window, cx);
    }

    /// [`Shell::start_side`], making the change the start needs first when `set_up`, and without asking again about
    /// the careers in `accepted` (the player chose to play anyway).
    pub(super) fn start_side_with(
        &mut self,
        opening: Opening,
        set_up: bool,
        accepted: Accepted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let manager = self.games.side().is_some_and(|s| s.game() == GameId::F1Manager24);
        if manager && (self.manager_taking_up(cx) || !self.manager_addons_ready(window, cx)) {
            return;
        }
        if manager && self.career_pending() {
            let asked = opening.clone();
            self.career_flushed(window, cx, move |this, window, cx| {
                if begin(GameId::F1Manager24, this.games.active, false) == Begin::Start {
                    this.start_side_with(asked, set_up, accepted, window, cx)
                }
            });
            return;
        }
        let root = self.store.root.clone();
        let how = How {
            direct: false,
            start_store: self.store.config().launch.start_store_for(self.games.active),
        };
        let mut asks = Asks {
            key: self.career_record_key(),
            played: self.play_accepted_seasons(),
            stranded_seen: self.stranded_accepted(),
            ..Asks::default()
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
        let shelf = side.shelf;
        let room = game == GameId::F1Manager24 && self.manager_starting();
        let check_seasons = asks_seasons(&opening, room, accepted);
        asks.ask_old_copies = !room && !accepted.old_copies;
        let intent = self.manager_intent().filter(|_| room);
        let token = self.manager_token();
        crate::app::app_log::note(&format!(
            "play: starting {name} in {} for {opening:?}",
            copy.display()
        ));
        let asked = opening.clone();
        let pressed = SystemTime::now();
        // Said as soon as it is known, so before the game is up.
        let (tell, mut told) = tokio::sync::mpsc::unbounded_channel::<Said>();
        cx.spawn_in(window, async move |_, cx| {
            while let Some(said) = told.recv().await {
                cx.update(|window, cx| {
                    let note = match said {
                        Said::GameFiles(line) => {
                            Notification::warning(line).title(tr("Other mods in the game's folder"))
                        }
                        Said::NoCareer(line) => {
                            Notification::info(line).title(tr("No career in this season yet"))
                        }
                    };
                    window.notify(note.autohide(false), cx);
                })
                .ok();
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let (started, report, room, fixed, warned, asks, waits) = cx
                .background_executor()
                .spawn(async move {
                    let mut warned = Vec::new();
                    let mut note = |n: ClientNote| match n {
                        ClientNote::Log(line) => crate::app::app_log::note(&format!("play: {name}: {line}")),
                        ClientNote::Warn(line) => {
                            crate::app::app_log::note(&format!("play: {name}: warning: {line}"));
                            warned.push((tr("An addon needs an update"), line));
                        }
                        ClientNote::OtherAccount(line) => {
                            crate::app::app_log::note(&format!("play: {name}: warning: {line}"));
                            warned.push((tr("Game in another Windows account's folder"), line));
                        }
                        ClientNote::GameFiles(line) => {
                            crate::app::app_log::note(&format!("play: {name}: warning: {line}"));
                            if is_news(&GAME_FILES_SAID, &line) {
                                tell.send(Said::GameFiles(line)).ok();
                            }
                        }
                        ClientNote::SeasonWithoutCareer { season, restart } => {
                            crate::app::app_log::note(&format!("play: {name}: no career yet in {season}"));
                            tell.send(Said::NoCareer(no_career_line(&season, restart))).ok();
                        }
                        ClientNote::Stage(text) => {
                            if let Ok(mut s) = stage.lock() {
                                *s = Some(Stage::Step(text));
                            }
                        }
                        ClientNote::RunAsAdmin(program) => crate::app::app_log::note(&format!(
                            "play: {name}: {} is set to run as administrator",
                            program.display()
                        )),
                    };
                    let (fixes, ready) = repair_around_room(
                        room,
                        || launch.fix_stuck_career(&root, &copy),
                        || match room {
                            true => crate::features::multiplayer::before_start(
                                &root,
                                &copy,
                                intent.as_ref(),
                                token.as_deref(),
                                |text| {
                                    if let Ok(mut s) = stage.lock() {
                                        *s = text.map(Stage::Launchers);
                                    }
                                },
                            ),
                            false => Ok(()),
                        },
                        || launch.fix_placed_career(&root, &copy),
                    );
                    for line in fixes.iter().flat_map(|fix| &fix.log) {
                        crate::app::app_log::note(&format!("play: {name}: {line}"));
                    }
                    let waits = matches!(&ready, Err(e) if e.waits);
                    let mut fixed: Vec<_> = fixes.into_iter().flat_map(fix_notices).collect();
                    for (_, line) in &fixed {
                        crate::app::app_log::note(&format!("play: {name}: {line}"));
                    }
                    if !set_up {
                        let careers = shelf.careers(&root, Some(&copy));
                        asks.unread = careers.unread;
                        if check_seasons {
                            asks.seasons = careers.warnings;
                        }
                    }
                    // Read before the game is up: its core rewrites the marker as it loads.
                    let looks_held = (game == GameId::F1Manager24)
                        .then(|| swofty_core::games::f1_manager_24::saved_dir(&copy))
                        .flatten()
                        .and_then(|saved| swofty_core::games::f1_manager_24::native::looks_held(&saved));
                    let started = ready
                        .map_err(|e| swofty_core::Error::Other(e.why))
                        .and_then(|()| {
                            start_game(
                                launch, &root, &copy, opening, set_up, accepted, &mut asks, how, &mut note,
                            )
                        });
                    if let Some(starts) = looks_held
                        && matches!(&started, Ok(Begun::Started(_)))
                        && swofty_core::games::f1_manager_24::native::arms_looks(
                            &copy,
                            std::env::var("SWOFTY_F1M_LOOKS").ok().as_deref(),
                        )
                    {
                        let line = looks_held_line(starts);
                        crate::app::app_log::note(&format!("play: {name}: {line}"));
                        fixed.push((tr("Season cars are off this time"), line));
                    }
                    let report = match &started {
                        Ok(Begun::Started(_)) => usage::Session::start(&root, game, &copy, None),
                        _ => None,
                    };
                    let room = match (&started, room) {
                        (Ok(Begun::Started(_)), true) => true,
                        (_, true) => {
                            crate::features::multiplayer::session_over(&root);
                            false
                        }
                        (_, false) => false,
                    };
                    if let Ok(mut s) = stage.lock() {
                        *s = None;
                    }
                    (started, report, room, fixed, warned, asks, waits)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                let Some(side) = this.games.sides.iter_mut().find(|s| s.game() == game) else {
                    return;
                };
                side.starting = false;
                for (title, line) in fixed {
                    window.notify(Notification::info(line).title(title), cx);
                }
                for (title, line) in warned {
                    let note = Notification::warning(line).title(title).autohide(false);
                    window.notify(note, cx);
                }
                if let Some(still) = asks.settled_stranded() {
                    this.remember_stranded(asks.key.clone(), still);
                }
                let Some(side) = this.games.sides.iter_mut().find(|s| s.game() == game) else {
                    return;
                };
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
                        side.gave_up = None;
                        side.run = Some(Run {
                            started: *started,
                            at: crate::services::game::now_secs() as u64,
                            stopping: false,
                            usage: report,
                        });
                        if room {
                            this.manager_started();
                        }
                        this.update_discord_presence();
                    }
                    Ok(Begun::Ask(setup)) => this.ask_setup(asked, setup, name, window, cx),
                    Ok(Begun::OldCopies(count)) => this.ask_old_copies(asked, accepted, count, window, cx),
                    Ok(Begun::Stranded(found, seasons)) => {
                        this.reload_side(cx);
                        this.ask_stranded(asked, asks.key, found, seasons, window, cx);
                    }
                    Ok(Begun::Migrate(found)) => this.ask_migration(asked, accepted, found, window, cx),
                    Ok(Begun::Seasons(found)) => {
                        this.reload_side(cx);
                        this.ask_seasons(asked, asks.key, accepted, found, window, cx);
                    }
                    Err(e) if waits => window.notify(Notification::info(e.to_string()), cx),
                    Err(e) => {
                        crate::app::app_log::action(&format!("start {name}")).failed(&e);
                        side.gave_up = side.gave_up.or(Some(pressed));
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
        let Setup::SteamLaunchOption { restarts } = setup else {
            return;
        };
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
                .footer(Answers::new(tr("Set up")))
                .on_ok(move |_, window, cx| {
                    window.close_dialog(cx);
                    let opening = opening.clone();
                    shell
                        .update(cx, |s, cx| {
                            let accepted = Accepted {
                                careers: true,
                                seasons: true,
                                old_copies: true,
                            };
                            s.start_side_with(opening, true, accepted, window, cx)
                        })
                        .ok();
                    false
                })
        });
    }

    /// Says that an old copy of the launcher's files in the game folder overrides the current ones, and offers to
    /// move it away before the start.
    fn ask_old_copies(
        &mut self,
        opening: Opening,
        accepted: Accepted,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::app::app_log::note(&format!(
            "play: {count} old copies of the launcher's files in the game folder; asking"
        ));
        let text = trn(
            count,
            "The game folder has an old copy of a file Swofty Launcher adds ({count} file in F1Manager24/Content/Paks). The game loads it over the current one, so add-ons turned on since, such as a new season, may not show. Moving it puts it in the launcher's data folder, and nothing is deleted.",
            "The game folder has an old copy of the files Swofty Launcher adds ({count} files in F1Manager24/Content/Paks). The game loads them over the current ones, so add-ons turned on since, such as a new season, may not show. Moving them puts them in the launcher's data folder, and nothing is deleted.",
        );
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (move_shell, move_opening) = (shell.clone(), opening.clone());
            let (shell, opening) = (shell.clone(), opening.clone());
            let footer = Answers::new(tr("Move and start")).or("old-copies-anyway", |b| {
                b.outline()
                    .label(tr("Start anyway"))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let opening = opening.clone();
                        let accepted = Accepted {
                            old_copies: true,
                            ..accepted
                        };
                        shell
                            .update(cx, |s, cx| {
                                s.start_side_with(opening, false, accepted, window, cx)
                            })
                            .ok();
                    })
            });
            alert
                .width(px(560.))
                .title(tr("Old launcher files in the game folder"))
                .description(text.clone())
                .footer(footer)
                .on_ok(move |_, window, cx| {
                    window.close_dialog(cx);
                    let opening = move_opening.clone();
                    move_shell
                        .update(cx, |s, cx| s.move_old_copies(opening, accepted, window, cx))
                        .ok();
                    false
                })
        });
    }

    /// Moves the old copies out of the game folder, off the UI thread, then starts the game; says why when they
    /// couldn't all be moved, which leaves them where they were.
    fn move_old_copies(
        &mut self,
        opening: Opening,
        accepted: Accepted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(side) = self.games.side() else {
            return;
        };
        let (Some(launch), Some(copy)) = (side.def.launch, side.copy().map(|c| c.dir.clone())) else {
            return;
        };
        let root = self.store.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let moved = cx
                .background_executor()
                .spawn(async move { launch.move_old_copies(&root, &copy) })
                .await;
            this.update_in(cx, |s, window, cx| match moved {
                Ok(to) => {
                    if let Some(to) = to {
                        let line = trf!("They are in {folder}.", folder = to.display());
                        crate::app::app_log::note(&format!("play: {line}"));
                        window.notify(Notification::info(line).title(tr("Old files moved")), cx);
                    }
                    s.start_side_with(opening, false, accepted, window, cx);
                }
                Err(e) => {
                    crate::app::app_log::action("move the old files out of the game folder").failed(&e);
                    window.notify(
                        Notification::error(e.to_string())
                            .title(tr("Nothing was moved"))
                            .autohide(false),
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    /// Takes back the change Play made for the side game `game`, such as its Steam launch option, after the
    /// player confirms.
    pub(crate) fn undo_side_setup(&mut self, game: GameId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.games.sides.iter().find(|s| s.game() == game) else {
            return;
        };
        let (Some(launch), Some(copy), Some(setup)) = (
            side.def.launch,
            side.copy().map(|c| c.dir.clone()),
            side.made_setup.clone(),
        ) else {
            return;
        };
        if side.checking_undo {
            return;
        }
        if !matches!(setup, Setup::KeptFiles { .. }) {
            self.confirm_undo_setup(game, launch, copy, setup, (0, Some(0)), window, cx);
            return;
        }
        let root = self.store.root.clone();
        self.set_checking_undo(game, true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let (careers, copy) = cx
                .background_executor()
                .spawn(async move {
                    let needing = launch.careers_needing_files(&root, Some(&copy));
                    ((needing, launch.careers_unread(&root, Some(&copy))), copy)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.set_checking_undo(game, false, cx);
                this.confirm_undo_setup(game, launch, copy, setup, careers, window, cx)
            })
            .ok();
        })
        .detach();
    }

    fn set_checking_undo(&mut self, game: GameId, checking: bool, cx: &mut Context<Self>) {
        if let Some(side) = self.games.sides.iter_mut().find(|s| s.game() == game) {
            side.checking_undo = checking;
            cx.notify();
        }
    }

    /// The dialog of [`Shell::undo_side_setup`], with a warning when `careers` career saves need the files it takes
    /// out.
    #[allow(clippy::too_many_arguments)]
    fn confirm_undo_setup(
        &mut self,
        game: GameId,
        launch: &'static dyn Launch,
        copy: PathBuf,
        setup: Setup,
        (careers, unread): (usize, Option<usize>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(side) = self.games.sides.iter().find(|s| s.game() == game) else {
            return;
        };
        let name = side.def.info.name;
        let (title, text, ok, done, action) = match setup {
            Setup::SteamLaunchOption { .. } => (
                tr("Remove the Steam launch option?"),
                trf!(
                    "Steam's own Play starts {game} without Swofty Core again, and Play here asks to set the launch option again. When Steam is running, it restarts once.",
                    game = name
                ),
                tr("Remove"),
                tr("Steam's launch option was removed"),
                "remove the Steam launch option",
            ),
            Setup::KeptFiles { outside: true, .. } => (
                tr("Remove addon files?"),
                trf!(
                    "Takes every file Swofty Launcher placed back out of {game}'s Saved folder in your app data, and Swofty Std native's files out of the game folder. Play or an addon change puts your addons back.",
                    game = name
                ),
                tr("Remove"),
                tr("The addon files were removed"),
                "remove the addon files",
            ),
            Setup::KeptFiles { outside: false, .. } => (
                tr("Restore game files?"),
                trf!(
                    "Takes every file Swofty Launcher placed back out of {game}'s folder, so it holds only the game's own files and yours. Play or an addon change puts your addons back.",
                    game = name
                ),
                tr("Restore"),
                tr("The game files were restored"),
                "restore the game files",
            ),
        };
        let text = match careers {
            0 => text.to_string(),
            n => format!("{text} {}", super::career_risk::needs_files_warning(n)),
        };
        let text = match super::career_risk::unread_warning(unread) {
            Some(warning) => format!("{text} {warning}"),
            None => text,
        };
        let shell = cx.entity().downgrade();
        let root = self.store.root.clone();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, root, copy) = (shell.clone(), root.clone(), copy.clone());
            alert
                .title(title)
                .description(text.clone())
                .footer(Answers::new(ok))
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
                                            window.notify(Notification::success(done), cx);
                                        }
                                        Err(e) => {
                                            crate::app::app_log::action(action).failed(&e);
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
    pub(crate) fn stop_side(&mut self, game: GameId, cx: &mut Context<Self>) {
        let Some(run) = self.games.run_mut(game) else {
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

    /// Ends the side game's own process at once, for a game that didn't close when asked.
    pub(crate) fn kill_side(&mut self, game: GameId) {
        let Some(run) = self.games.run_mut(game) else {
            return;
        };
        let pid = run.started.game_pid();
        crate::app::app_log::note(&format!("play: ending pid {pid}, which didn't close when asked"));
        if let Err(e) = swofty_core::platform::process::kill_process(pid) {
            crate::app::app_log::action("end the game").failed(&e);
        }
    }

    /// Plays the copy of the side game `game` at `dir` from now on, and looks again at what Play set up for it.
    pub(crate) fn pick_side_copy(&mut self, game: GameId, dir: PathBuf, cx: &mut Context<Self>) {
        let Some(side) = self.games.sides.iter_mut().find(|s| s.game() == game) else {
            return;
        };
        side.picked = Some(dir.clone());
        side.follow_copy(&self.store.root);
        let id = side.def.info.id;
        let mut config = self.store.config();
        config.game_copies.insert(id.to_owned(), dir);
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save the copy picked").failed(&e);
        }
        self.settle_career_notice();
        self.rediscover_games(cx);
        cx.notify();
    }

    pub(crate) fn reload_side(&mut self, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        let before = self.games.side().map(|s| s.listing.addons.clone());
        if let Some(side) = self.games.side_mut() {
            side.reload(&root);
        }
        self.settle_career_notice();
        if let Some(side) = self.games.side() {
            self.browser.sync_updates(&side.library);
        }
        if let Some(before) = before {
            self.load_new_level_addons(&before, cx);
        }
        if matches!(self.navigation.page, Page::Section(i) if i >= self.lib().sections.len()) {
            self.navigation.page = Page::Addons;
        }
        crate::features::sections::AddonViews::refresh(self, cx);
        cx.notify();
    }

    pub(crate) fn set_side_addon(&mut self, id: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        let Some(side) = self.games.side() else {
            return;
        };
        let launch = side.def.launch;
        let _step = crate::app::app_log::ui_step("turning an addon on or off");
        if on && side.needs_steam.iter().any(|a| a == id) {
            window.notify(
                Notification::error(tr(
                    "Its tracks need the Steam copy of the game; this copy can't load them.",
                ))
                .title(tr("Needs the Steam copy")),
                cx,
            );
            self.reload_side(cx);
            return;
        }
        match side.shelf.set_enabled(&root, id, on) {
            Err(e) => window.notify(Notification::error(e.to_string()), cx),
            Ok(()) => {
                if let Some(launch) = launch.filter(|_| !on) {
                    self.log_careers(launch, id, window, cx);
                }
            }
        }
        self.reload_side(cx);
        self.tidy_or_check_games(false, cx);
    }

    /// Sets one of the side game's core options; the game's files follow at the next tidy, once the game is closed.
    pub(crate) fn set_side_core_option(
        &mut self,
        id: &str,
        value: serde_json::Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.store.root.clone();
        let Some(side) = self.games.side() else {
            return;
        };
        match side.shelf.set_core_option(&root, id, value.clone()) {
            Ok(()) => crate::app::app_log::note(&format!(
                "games: {}: core option {id} = {value}",
                side.def.info.name
            )),
            Err(e) => window.notify(Notification::error(e.to_string()), cx),
        }
        self.reload_side(cx);
        self.tidy_or_check_games(false, cx);
    }

    /// Sets the option `key` of the side game's addon `addon`; the game's files follow at the next tidy, once the
    /// game is closed.
    pub(crate) fn set_side_addon_option(
        &mut self,
        addon: &str,
        key: &str,
        value: serde_json::Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.store.root.clone();
        let Some(side) = self.games.side() else {
            return;
        };
        match side.shelf.set_addon_option(&root, addon, key, value.clone()) {
            Ok(()) => crate::app::app_log::note(&format!(
                "games: {}: {addon} option {key} = {value}",
                side.def.info.name
            )),
            Err(e) => window.notify(Notification::error(e.to_string()), cx),
        }
        self.reload_side(cx);
        self.tidy_or_check_games(false, cx);
    }

    /// Gives the conflict kept under `key` to `addon`, or back to the build's own rule with `None`, then brings the
    /// game folder up to date with it.
    pub(crate) fn pick_side_conflict(
        &mut self,
        key: &str,
        addon: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.store.root.clone();
        let Some(side) = self.games.side() else {
            return;
        };
        match side.shelf.pick(&root, key, addon) {
            Ok(()) => crate::app::app_log::note(&format!(
                "games: {}: pick {key} = {}",
                side.def.info.name,
                addon.unwrap_or("(none)")
            )),
            Err(e) => window.notify(Notification::error(e.to_string()), cx),
        }
        self.reload_side(cx);
        self.tidy_games(cx);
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
        let shelf = side.shelf;
        let id = id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let removed = cx
                .background_executor()
                .spawn(async move { shelf.uninstall(&root, &id) })
                .await;
            this.update_in(cx, |this, window, cx| {
                match removed {
                    Ok(()) => window.notify(Notification::info(trf!("Removed {name}.", name = name)), cx),
                    Err(e) => window.notify(Notification::error(e.to_string()), cx),
                }
                this.reload_side(cx);
            })
            .ok();
        })
        .detach();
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
                .spawn(async move { shelf.install_many(&root, &paths) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.reload_side(cx);
                for result in results {
                    match result {
                        Ok(a) => {
                            let off = a.manifest.launcher.is_some()
                                && !this
                                    .lib()
                                    .addons
                                    .iter()
                                    .any(|i| i.enabled && i.manifest.id == a.manifest.id);
                            let text = match off {
                                true => trf!(
                                    "Installed {addon} {version} for {game}. It runs a program, so it is off until you turn it on.",
                                    addon = a.manifest.name,
                                    version = a.manifest.version,
                                    game = name
                                ),
                                false => trf!(
                                    "Installed {addon} {version} for {game}; it is on.",
                                    addon = a.manifest.name,
                                    version = a.manifest.version,
                                    game = name
                                ),
                            };
                            window.notify(Notification::success(text), cx);
                            if !a.notes.is_empty() {
                                window.notify(
                                    Notification::warning(a.notes.join("\n"))
                                        .title(trf!("{addon}: check this", addon = a.manifest.name))
                                        .autohide(false),
                                    cx,
                                );
                            }
                        }
                        Err(e) => window.notify(
                            Notification::error(e.to_string()).title(tr("Couldn't install the addon")),
                            cx,
                        ),
                    }
                }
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
                this.update_in(cx, |s, window, cx| s.drop_paths(paths, window, cx))
                    .ok();
            }
        })
        .detach();
    }
}

/// What a side game's start came to: the game started, a change on this computer it needs first, or careers the
/// addons on now would crash, for the player to decide on.
enum Begun {
    Started(Box<Started>),
    Ask(Setup),
    /// How many old copies of the launcher's files the game folder has.
    OldCopies(usize),
    Migrate(Vec<CareerMigration>),
    Stranded(Vec<String>, Vec<CareerWarning>),
    Seasons(Vec<CareerWarning>),
}

/// What Play knows about the careers before a start, and what the player said about them before.
#[derive(Default)]
struct Asks {
    /// The record of the game and profile Play was pressed in, which the answers go to.
    key: String,
    /// The saves whose season addon is off or missing, empty when Play doesn't ask about them.
    seasons: Vec<CareerWarning>,
    played: Option<SeenSeasons>,
    /// The saves needing add-on tracks, once this start read them.
    stranded: Option<Vec<String>>,
    stranded_seen: BTreeSet<String>,
    unread: bool,
    /// Whether this start asks about old copies of the launcher's files. A room start doesn't, as with seasons.
    ask_old_copies: bool,
}

impl Asks {
    /// Whether a save needing add-on tracks was not among those accepted.
    fn new_stranded(&self, found: &[String]) -> bool {
        found.iter().any(|save| !self.stranded_seen.contains(save))
    }

    /// The accepted saves still affected, once some no longer are, so one that breaks again asks again.
    fn settled_stranded(&self) -> Option<BTreeSet<String>> {
        if self.unread {
            return None;
        }
        let found = self.stranded.as_ref()?;
        let still: BTreeSet<String> = self
            .stranded_seen
            .iter()
            .filter(|save| found.contains(save))
            .cloned()
            .collect();
        (still.len() < self.stranded_seen.len()).then_some(still)
    }
}

/// Whether Play asks about saves whose season addon is off or missing. A room start doesn't: it loads the room's
/// career, and a question would end its session.
fn asks_seasons(opening: &Opening, room: bool, accepted: Accepted) -> bool {
    *opening == Opening::Game && !room && !accepted.seasons
}

/// Starts the copy in `copy` with `launch` for `opening`, making the change it needs first when `set_up`, else
/// handing that change back to be asked about. The careers at risk are handed back first unless `accepted` or
/// `set_up`, which comes after the player saw them.
#[allow(clippy::too_many_arguments)]
fn start_game(
    launch: &'static dyn Launch,
    root: &Path,
    copy: &Path,
    opening: Opening,
    set_up: bool,
    accepted: Accepted,
    asks: &mut Asks,
    how: How,
    note: &mut dyn FnMut(ClientNote),
) -> swofty_core::Result<Begun> {
    if !set_up {
        if asks.ask_old_copies {
            let copies = launch.old_copies(root, copy).len();
            if copies > 0 {
                return Ok(Begun::OldCopies(copies));
            }
        }
        if !accepted.careers {
            let stranded = launch.stranded_careers(root, copy);
            asks.stranded = Some(stranded.clone());
            if asks.new_stranded(&stranded) {
                return Ok(Begun::Stranded(stranded, asks.seasons.clone()));
            }
        }
        let found = launch.careers_to_migrate(root);
        if !found.is_empty() {
            match launch.migrate_careers(root, &[]) {
                Ok(lines) => lines
                    .iter()
                    .for_each(|l| crate::app::app_log::note(&format!("play: {l}"))),
                Err(e) => crate::app::app_log::action("move careers to their tracks' own ids").failed(&e),
            }
            let ask: Vec<CareerMigration> = launch
                .careers_to_migrate(root)
                .into_iter()
                .filter(CareerMigration::ask)
                .collect();
            if !ask.is_empty() && !accepted.careers {
                return Ok(Begun::Migrate(ask));
            }
        }
    }
    let seasons = seasons_to_ask(asks.seasons.clone(), asks.played.as_ref());
    if !seasons.is_empty() {
        return Ok(Begun::Seasons(seasons));
    }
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
    Ok(Begun::Started(Box::new(started)))
}

/// Repairs the careers, then gets the room ready, then repairs what that put into a slot. The room writes down the
/// autosave as it finds it and puts that one back after the session, so the first repair comes before it.
fn repair_around_room<F, E>(
    room: bool,
    repair: impl FnOnce() -> F,
    ready: impl FnOnce() -> Result<(), E>,
    placed: impl FnOnce() -> F,
) -> (Vec<F>, Result<(), E>) {
    let mut fixes = vec![repair()];
    let ready = ready();
    if room {
        fixes.push(placed());
    }
    (fixes, ready)
}

fn fix_notices(fix: games::CareerFix) -> Vec<(&'static str, String)> {
    [
        (tr("Repaired your career saves"), fix.repaired),
        (tr("Fixed a stuck tutorial"), fix.tutorial),
        (tr("Check your game files"), fix.warning),
    ]
    .into_iter()
    .filter_map(|(title, line)| Some((title, line?)))
    .collect()
}

/// Why the season's cars are stock in the start just made, and when the core tries them again.
fn looks_held_line(starts: u32) -> String {
    match starts {
        1 => tr("The season's cars are stock this time because the game crashed just after they were last put on, and the next start tries them again.")
            .to_owned(),
        _ => trf!(
            "The game crashed just after the season's cars were last put on, so {count} starts in a row, this one included, have stock cars, and the start after those tries them again.",
            count = starts
        ),
    }
}

/// What a start tells the player as soon as it is known.
enum Said {
    GameFiles(String),
    NoCareer(String),
}

/// The hint for a season that is on with no career in it.
fn no_career_line(season: &str, restart: bool) -> String {
    match restart {
        true => trf!(
            "{season} is on, but you don't have a career in it yet. Start one with New Career in the game, then save, close the game and press Play again to load its cars.",
            season = season
        ),
        false => trf!(
            "{season} is on, but you don't have a career in it yet. Start one with New Career in the game.",
            season = season
        ),
    }
}

/// The last warning about the player's own mods shown in this run of the launcher.
static GAME_FILES_SAID: Mutex<Option<String>> = Mutex::new(None);

/// Whether `line` differs from the last one in `said`, which then holds it.
fn is_news(said: &Mutex<Option<String>>, line: &str) -> bool {
    let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
    said.replace(line.to_owned()).as_deref() != Some(line)
}

#[cfg(test)]
mod looks_held_tests {
    #[test]
    fn a_held_start_says_when_the_season_cars_are_tried_again() {
        let next = super::looks_held_line(1);
        assert!(next.contains("next start"), "{next}");
        let later = super::looks_held_line(3);
        assert!(later.contains("3 starts in a row, this one included"), "{later}");
    }
}

#[cfg(test)]
mod tests {
    use super::Lookup;
    use super::{Accepted, Asks, Begin, Found, Opening, asks_seasons, begin};
    use super::{Games, SideState, Switch, has_page, page_for, store_label, switch, tabs_of};
    use crate::shell::Page;
    use crate::shell::tabs::{Tab, group_split};
    use swofty_core::game::{GameId, StoreId};
    use swofty_core::session::Config;

    fn saves(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn accepted_saves(accepted: &[&str], found: &[&str]) -> Asks {
        Asks {
            stranded: Some(saves(found)),
            stranded_seen: saves(accepted).into_iter().collect(),
            ..Asks::default()
        }
    }

    #[test]
    fn a_start_begins_the_game_it_was_asked_for_or_none() {
        let games = Games::new(
            &std::env::temp_dir().join("swofty-games-begin"),
            &Config::default(),
        );
        let all: Vec<GameId> = std::iter::once(GameId::F1_25)
            .chain(games.sides.iter().map(|s| s.game()))
            .collect();
        assert!(all.contains(&GameId::F1Manager24) && all.len() > 2);
        for &asked in &all {
            for &active in &all {
                let started = begin(asked, active, false) == Begin::Start;
                assert_eq!(
                    started,
                    asked == active,
                    "{asked:?} asked with {active:?} on screen"
                );
                assert_ne!(
                    begin(asked, active, true),
                    Begin::Start,
                    "{asked:?}: nothing starts by itself after a wait"
                );
            }
        }
        assert_eq!(
            begin(GameId::F1Manager24, GameId::F1Manager24, true),
            Begin::Prompt
        );
    }

    #[test]
    fn a_lookup_keeps_only_the_latest_answer() {
        let mut lookup = Lookup::<u8>::default();
        assert_eq!(lookup.take(), None);
        lookup.ask();
        let first = lookup.take().unwrap();
        assert_eq!(lookup.take(), None);
        lookup.ask();
        let second = lookup.take().unwrap();
        assert!(!lookup.answer(first, Some(1)));
        assert_eq!(lookup.found, None);
        assert!(lookup.answer(second, Some(2)));
        lookup.ask();
        assert_eq!(lookup.found, Some(2));
        let third = lookup.take().unwrap();
        lookup.clear();
        assert!(!lookup.answer(third, Some(3)));
        assert_eq!(lookup.found, None);
    }

    #[test]
    fn the_careers_follow_a_copy_that_was_picked_before_the_rediscovery() {
        let root = std::env::temp_dir().join(format!("swofty-games-copy-{}", std::process::id()));
        let mut games = Games::new(&root, &Config::default());
        let side = games
            .sides
            .iter_mut()
            .find(|s| s.game() == GameId::F1Manager24)
            .unwrap();
        let (first, second) = (root.join("first"), root.join("second"));
        side.copies = [&first, &second]
            .map(|dir| Found {
                game: GameId::F1Manager24,
                dir: dir.clone(),
                store: None,
                build_id: None,
            })
            .into();
        side.follow_copy(&root);
        assert_eq!(side.careers_from.as_ref(), Some(&first));
        side.picked = Some(second.clone());
        side.follow_copy(&root);
        assert_eq!(side.careers_from.as_ref(), Some(&second));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_swapped_save_asks_again_though_the_count_is_the_same() {
        let same = accepted_saves(&["save1/aa"], &["save1/aa"]);
        assert!(!same.new_stranded(&saves(&["save1/aa"])));
        assert_eq!(same.settled_stranded(), None);
        for other in ["save2/bb", "save1/bb"] {
            let swapped = accepted_saves(&["save1/aa"], &[other]);
            assert!(swapped.new_stranded(&saves(&[other])));
            assert_eq!(swapped.settled_stranded(), Some(Default::default()));
        }
    }

    #[test]
    fn a_save_that_is_fixed_and_breaks_again_asks_again() {
        let fixed = accepted_saves(&["save1/aa", "save2/bb"], &["save2/bb"]);
        assert!(!fixed.new_stranded(&saves(&["save2/bb"])));
        let still = fixed.settled_stranded().unwrap();
        assert_eq!(still, saves(&["save2/bb"]).into_iter().collect());
        let broken = Asks {
            stranded_seen: still,
            ..Asks::default()
        };
        assert!(broken.new_stranded(&saves(&["save1/aa", "save2/bb"])));
    }

    #[test]
    fn an_unreadable_folder_keeps_the_accepted_saves() {
        let mut asks = accepted_saves(&["save1/aa"], &[]);
        asks.unread = true;
        assert_eq!(asks.settled_stranded(), None);
        asks.unread = false;
        asks.stranded = None;
        assert_eq!(asks.settled_stranded(), None);
    }

    #[test]
    fn a_warning_about_the_players_mods_shows_again_only_when_it_changes() {
        let said = std::sync::Mutex::new(None);
        assert!(super::is_news(&said, "Cars"));
        assert!(!super::is_news(&said, "Cars"));
        assert!(super::is_news(&said, "Cars, Helmets"));
        assert!(super::is_news(&said, "Cars"));
    }

    #[test]
    fn play_asks_about_seasons_once_and_never_for_a_room() {
        let none = Accepted::default();
        assert!(asks_seasons(&Opening::Game, false, none));
        assert!(!asks_seasons(&Opening::Game, true, none));
        assert!(!asks_seasons(&Opening::Editor(None), false, none));
        let tracks = Accepted {
            careers: true,
            ..none
        };
        assert!(asks_seasons(&Opening::Game, false, tracks));
        let seasons = Accepted {
            seasons: true,
            ..none
        };
        assert!(!asks_seasons(&Opening::Game, false, seasons));
    }

    #[test]
    fn f1_25_keeps_every_tab_and_page() {
        assert_eq!(tabs_of(GameId::F1_25), Tab::ALL);
        for page in [
            Page::News,
            Page::Addons,
            Page::Shaders,
            Page::Importer,
            Page::Tools,
            Page::Setups,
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
            Page::Setups,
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
    fn f1_manager_24_has_its_db_editor_multiplayer_and_friends_and_no_f1_25_pages() {
        assert_eq!(
            tabs_of(GameId::F1Manager24),
            [
                Tab::Home,
                Tab::Library,
                Tab::SaveEditor,
                Tab::Discover,
                Tab::Store,
                Tab::Multiplayer,
                Tab::Friends
            ]
        );
        for page in [
            Page::News,
            Page::Addons,
            Page::Browser,
            Page::Store,
            Page::Settings,
            Page::Multiplayer,
            Page::Friends,
            Page::Profile,
        ] {
            assert!(has_page(GameId::F1Manager24, page));
        }
        assert!(page_for(GameId::F1Manager24, Page::Multiplayer) == Page::Multiplayer);
        assert!(has_page(GameId::F1Manager24, Page::LibraryTools));
        assert!(page_for(GameId::F1Manager24, Page::Section(1)) == Page::Section(1));
        assert!(!has_page(GameId::Overcooked2, Page::LibraryTools));
        assert!(has_page(GameId::F1_25, Page::Section(1)));
        assert!(Tab::Multiplayer.home() == Page::Multiplayer);
        for page in [
            Page::Levels,
            Page::Shaders,
            Page::Careers,
            Page::Database,
            Page::Online,
            Page::Moderation,
            Page::Coop,
        ] {
            assert!(!has_page(GameId::F1Manager24, page));
        }
        assert!(!tabs_of(GameId::Overcooked2).contains(&Tab::Multiplayer));
        assert!(!has_page(GameId::Overcooked2, Page::Multiplayer));
        let config = Config {
            game: Some("f1_manager_24".into()),
            ..Config::default()
        };
        let root = std::env::temp_dir().join(format!("swofty-games-f1m-{}", std::process::id()));
        assert_eq!(Games::new(&root, &config).active, GameId::F1Manager24);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn f1_manager_24_has_its_db_editor_right_of_library_and_no_other_game_has_it() {
        let tabs = tabs_of(GameId::F1Manager24);
        assert_eq!(&tabs[..3], [Tab::Home, Tab::Library, Tab::SaveEditor]);
        assert!(has_page(GameId::F1Manager24, Page::SaveEditor));
        assert!(page_for(GameId::F1Manager24, Page::SaveEditor) == Page::SaveEditor);
        for game in [GameId::F1_25, GameId::Overcooked2] {
            assert!(!tabs_of(game).contains(&Tab::SaveEditor));
            assert!(!has_page(game, Page::SaveEditor));
            assert!(page_for(game, Page::SaveEditor) == Page::News);
        }
        assert_eq!(Page::SaveEditor.tab(), Some(Tab::SaveEditor));
        assert!(Tab::SaveEditor.home() == Page::SaveEditor);
    }

    #[test]
    fn friends_ends_the_right_hand_group_in_every_game_and_only_the_f1_games_have_multiplayer() {
        let group = |game| {
            let tabs = tabs_of(game);
            &tabs[group_split(tabs).unwrap_or(tabs.len())..]
        };
        for game in GameId::ALL {
            assert_eq!(group(game).last(), Some(&Tab::Friends), "{game:?}");
        }
        assert_eq!(
            group(GameId::F1_25),
            [Tab::TimeTrial, Tab::Multiplayer, Tab::Coop, Tab::Friends]
        );
        assert_eq!(group(GameId::F1Manager24), [Tab::Multiplayer, Tab::Friends]);
        assert_eq!(group(GameId::Overcooked2), [Tab::Friends]);
        let oc2 = tabs_of(GameId::Overcooked2);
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
        assert_eq!(
            games.offered(),
            [GameId::F1_25, GameId::Overcooked2, GameId::F1Manager24]
        );
        assert!(games.side().is_some_and(|s| s.state() == SideState::Detecting));
        config.game = Some("minecraft".into());
        assert_eq!(Games::new(&root, &config).active, GameId::F1_25);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_change_of_game_from_a_notification_waits_for_a_working_addon_browser() {
        use GameId::{F1_25, F1Manager24, Overcooked2};
        let offered = [F1_25, Overcooked2, F1Manager24];
        assert_eq!(switch(F1Manager24, F1_25, &offered, false), Switch::Now);
        assert_eq!(
            switch(F1Manager24, F1_25, &offered, true),
            Switch::Wait,
            "an install holds the switch until its library is updated"
        );
        assert_eq!(
            switch(F1_25, F1_25, &offered, true),
            Switch::Stay,
            "already on screen"
        );
        assert_eq!(
            switch(F1Manager24, F1_25, &[F1_25], true),
            Switch::Stay,
            "a game this computer doesn't offer opens in the game on screen"
        );
    }

    #[test]
    fn careers_are_repaired_before_the_room_starts_and_what_it_placed_after() {
        for (room, expected) in [(true, "repair room placed"), (false, "repair room")] {
            let order = std::cell::RefCell::new(Vec::new());
            let step = |name: &'static str| order.borrow_mut().push(name);
            let (fixes, ready) = super::repair_around_room(
                room,
                || step("repair"),
                || {
                    step("room");
                    Err("refused")
                },
                || step("placed"),
            );
            assert_eq!(order.borrow().join(" "), expected);
            assert_eq!(fixes.len(), if room { 2 } else { 1 });
            assert!(ready.is_err());
        }
    }

    #[test]
    fn the_tidy_runs_as_soon_as_the_last_queued_install_finishes() {
        let mut queue = crate::services::download_queue::Queue::default();
        let mut queued = 0;
        assert!(!super::queue_emptied(&mut queued, queue.pending()));
        for id in ["a.one", "a.two"] {
            queue.enqueue(id.to_owned(), (), Default::default());
        }
        while queue.start_next().is_some() {}
        assert!(!super::queue_emptied(&mut queued, queue.pending()));
        queue.finish("a.one", Ok(()));
        assert!(!super::queue_emptied(&mut queued, queue.pending()));
        queue.finish("a.two", Ok(()));
        assert!(super::queue_emptied(&mut queued, queue.pending()));
        assert!(!super::queue_emptied(&mut queued, queue.pending()));
    }
}
