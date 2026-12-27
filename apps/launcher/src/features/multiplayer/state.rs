use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::diagnostics::send_logs::RoomRun;
use swofty_core::game_folder::reading::{ReadWatch, Reading};
use swofty_core::install::Game;
use swofty_core::online::modules::newer::Newer;
use swofty_core::online::multiplayer::client::{self as diag, Local, Session};
use swofty_core::online::multiplayer::matching::{
    self, CAREER_PROFILE, HostCompares, Own, ROOM_PROFILE, RoomCheck,
};
use swofty_core::online::multiplayer::types::{
    GameStatus, HostAddon, HostPrint, MemberState, RoomMode, RoomSettings, RoomSummary, SessionState,
};
use swofty_core::platform::process::GameProcess;
use swofty_core::profile::VANILLA;
use swofty_core::store::Store;
use swofty_i18n::{tr, trf};

use super::career::Careers;
use super::career_edits::CareerEditor;
use super::career_set::{NewCareer, SetChange};
use super::fix::{RoomFix, seed_room_saves};
use super::model::{
    Fit, Mark, OwnPrint, RoomFocus, Start, Tile, exit_notice, form_on, frozen_members, is_coop_room,
    kept_form, leaves_on_exit, return_failed, room_fit, room_focus, room_tiles,
};
use super::preview::{self, RoomPreview};
use super::room_game::RoomGame;
use super::steward::{self, Steward};
use crate::shell::host::{Host, Hosted, reports_nothing};
use crate::shell::{Page, Shell};

pub(super) const TICK: Duration = Duration::from_millis(500);
pub(super) const GAME_EVERY: Duration = Duration::from_secs(2);
pub(super) const ROOMS_EVERY: Duration = Duration::from_secs(5);
/// The same while this player is in a room, where the list only stands beside it.
const ROOMS_BESIDE_EVERY: Duration = Duration::from_secs(15);
/// How long the room waits after its game exited for the game's session to write how it ended.
pub(super) const EXIT_WAIT: Duration = Duration::from_secs(5);

/// How long the room-outro interstitial holds before the player can dismiss it.
pub(super) const OUTRO: Duration = Duration::from_secs(5);
pub(super) const MIN_PLAYERS: u8 = 2;
pub(super) const MAX_PLAYERS: u8 = 24;
pub(super) const AVATARS_DIR: &str = "avatars";

/// Every room size the create form offers, as the room server accepts them.
pub(super) fn room_sizes() -> RangeInclusive<u8> {
    MIN_PLAYERS..=MAX_PLAYERS
}

pub(super) fn read_local(
    store: &Store,
    profile: &str,
    dir: &Path,
    watch: &ReadWatch,
) -> Result<Local, String> {
    let game = Game::locate(&store.root, dir.to_path_buf()).map_err(|e| e.to_string())?;
    let profile = store.profile(profile).map_err(|e| e.to_string())?;
    Local::comparing(store, &profile, &game, &profile.compared, watch).map_err(|e| e.to_string())
}

/// [`read_local`] of the player's own profile as a private race room's host plays it, with the Addon Browser's
/// listing from `listing`.
pub(super) fn read_host(
    store: &Store,
    profile: &str,
    dir: &Path,
    compares: &HostCompares,
    listing: impl FnOnce(&Path) -> Option<Vec<Addon>>,
    watch: &ReadWatch,
) -> Result<Local, String> {
    let game = Game::locate(&store.root, dir.to_path_buf()).map_err(|e| e.to_string())?;
    let profile = store.profile(profile).map_err(|e| e.to_string())?;
    let compared = compares
        .ids(store, &profile, || listing(&store.root))
        .map_err(|e| e.to_string())?;
    Local::comparing(store, &profile, &game, &compared, watch).map_err(|e| e.to_string())
}

/// This player's side for the room list: what the player has to match a host with, and the own profile's
/// fingerprint when that profile reads. A profile that fails its own checks leaves only the digest out.
pub(super) fn read_own(store: &Store, profile: &str, dir: &Path) -> Result<OwnPrint, String> {
    let game = Game::locate(&store.root, dir.to_path_buf()).map_err(|e| e.to_string())?;
    let own = Own::read(store, Some(&game)).ok();
    let local = store
        .profile(profile)
        .map_err(|e| e.to_string())
        .and_then(|p| Local::read(store, &p, &game).map_err(|e| e.to_string()))
        .inspect_err(|e| eprintln!("swofty-launcher: this profile's addons don't read as a whole: {e}"))
        .ok();
    Ok(OwnPrint::of(local.as_ref(), own))
}

/// The room profile for `addons` (the host's, from the room list, or none yet), and its fingerprint. The
/// player's own profile gives only its cosmetic addons.
pub(super) fn room_local(
    store: &Store,
    profile: &str,
    dir: &Path,
    addons: &[HostAddon],
    watch: &ReadWatch,
) -> Result<Local, String> {
    let listing = || matching::listing_now(&store.root);
    matching::write_room_profile(store, addons, &Default::default(), profile, listing, watch)
        .map_err(|e| e.to_string())?;
    read_local(store, ROOM_PROFILE, dir, watch)
}

/// This player's side for joining a room whose addons aren't known, and whether it is the room profile's: the own
/// profile's, or with one that doesn't read the room profile's for no addons yet. A stopped read ends there.
pub(super) fn join_local(
    store: &Store,
    profile: &str,
    dir: &Path,
    watch: &ReadWatch,
) -> (Result<Local, String>, bool) {
    let own = read_local(store, profile, dir, watch);
    if own.is_ok() || watch.stopped() {
        return (own, false);
    }
    (room_local(store, profile, dir, &[], watch), true)
}

/// Whether a room starts on the room profile although nothing was matched to it yet: a start on `vanilla` leaves
/// Swofty's loader out, and a race room can't go on without it. A career builds its own profile.
pub(super) fn starts_on_room_profile(profile: &str, start: &Start) -> bool {
    profile == VANILLA && !matches!(start, Start::Create(s) if !s.mode.is_race())
}

/// [`room_local`] with no addons, for a player on `vanilla`, whose own profile stays as it is. The room's saves
/// start from that profile's; a read stopped before that leaves them alone.
pub(super) fn vanilla_local(store: &Store, dir: &Path, watch: &ReadWatch) -> Result<Local, String> {
    let local = room_local(store, VANILLA, dir, &[], watch)?;
    watch.pass().map_err(|e| e.to_string())?;
    let game = Game::locate(&store.root, dir.to_path_buf()).map_err(|e| e.to_string())?;
    if let Some(line) = seed_room_saves(store, VANILLA, &game) {
        diag::line(format!("launcher: {line}"));
    }
    Ok(local)
}

/// What a player on `vanilla` is told before a room starts F1 25 with no addons.
pub(super) fn vanilla_room_text() -> &'static str {
    tr(
        "This room starts F1 25 with Swofty's loader and without EA AntiCheat. Your addons stay off, and your Vanilla profile isn't changed.",
    )
}

/// [`vanilla_room_text`] when the player's `own` profile is `vanilla` and the game plays the room profile, `built`,
/// with none but the launcher's own addons on.
pub(super) fn vanilla_room_note(store: &Store, own: &str, built: Option<&str>) -> Option<&'static str> {
    let empty = || {
        store.profile(ROOM_PROFILE).is_ok_and(|p| {
            p.enabled()
                .all(|id| store.is_builtin(id) || id == swofty_core::updates::managed::ID)
        })
    };
    (own == VANILLA && built == Some(ROOM_PROFILE) && empty()).then(vanilla_room_text)
}

pub(super) fn read_game(dir: &Path, running: bool) -> Option<GameStatus> {
    diag::game_status(dir, running)
}

/// Whether the newest game session wrote how its game ended.
pub(super) fn session_ended(store: &Store) -> bool {
    store
        .latest_session()
        .is_some_and(|dir| dir.join(swofty_core::session::END_FILE).is_file())
}

pub(crate) struct RoomLaunch {
    pub(crate) row_ids: Option<PathBuf>,
    /// The profile the room's game plays: the room profile for a joiner and for a host on `vanilla`, the player's
    /// own for any other host.
    pub(crate) profile: Option<String>,
    /// The direct start request the game reads at boot, as `swofty\direct_start.json`: the room target, this
    /// player's role, the host's address and the room configuration (`LaunchAsk::direct_start`).
    pub(crate) direct_start: String,
    /// The room takes any addon (`RoomInfo::takes_any_addon`), so its start turns no cosmetic one off.
    pub(crate) any_addon: bool,
}

/// The popup the Multiplayer page has open over the list of rooms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RoomDialog {
    Create,
    Code,
    /// The open room with this code: its host, its addons and what joining it does.
    Join(String),
    /// The Co-op page's new career: its kind, then the addons it uses.
    NewCareer,
    /// The Co-op page's update of a saved career's addons ([`Multiplayer::set_change`]).
    CareerAddons,
    /// The Co-op page's editor of a saved career's calendar and seats ([`Multiplayer::editor`]).
    CareerEdits,
}

impl RoomDialog {
    /// Whether the popup's button opens a room or joins one, so closing it cancels that.
    pub(super) fn opens_a_room(&self) -> bool {
        matches!(self, Self::Create | Self::Code | Self::Join(_) | Self::NewCareer)
    }
}

/// Which profile the room's game plays, as the session reads its fingerprint again: the player's own, the room
/// profile a joiner's match built, or the career profile built from a career's set.
#[derive(Debug, Clone, Default)]
pub(crate) struct Played(Arc<AtomicU8>);

impl Played {
    const ROOM: u8 = 1;
    const CAREER: u8 = 2;

    pub(crate) fn room(&self) {
        self.0.store(Self::ROOM, Ordering::Relaxed);
    }

    pub(crate) fn career(&self) {
        self.0.store(Self::CAREER, Ordering::Relaxed);
    }

    /// The profile played, with `own` the player's.
    pub(crate) fn profile<'a>(&self, own: &'a str) -> &'a str {
        self.built().unwrap_or(own)
    }

    /// The profile the room built for the game, or `None` for the player's own.
    pub(crate) fn built(&self) -> Option<&'static str> {
        match self.0.load(Ordering::Relaxed) {
            Self::ROOM => Some(ROOM_PROFILE),
            Self::CAREER => Some(CAREER_PROFILE),
            _ => None,
        }
    }
}

pub(crate) struct Multiplayer {
    pub(super) visible: bool,
    pub(super) refused: Option<String>,
    pub(super) dialog: Option<RoomDialog>,
    /// The room whose addons the list shows under its row.
    pub(super) expanded: Option<String>,
    pub(super) name: Entity<InputState>,
    pub(super) code: Entity<InputState>,
    pub(super) list_search: Entity<InputState>,
    pub(super) list_filter: super::model::RoomFilter,
    pub(super) public: bool,
    pub(super) max: u8,
    pub(super) starting: Option<String>,
    /// The read of this player's addons that the room being opened waits for.
    pub(super) reading: ReadWatch,
    /// How far that read was when the page last showed it.
    pub(super) read_shown: Option<Reading>,
    /// The reads the room's session asks for while it is open.
    pub(super) rereading: ReadWatch,
    pub(super) session: Option<Session>,
    pub(super) session_account: Option<String>,
    pub(super) state: Option<SessionState>,
    pub(super) leaving: bool,
    /// Since when a host whose launcher started again is on the way back into their room.
    pub(super) returning: Option<Instant>,
    pub(super) away: bool,
    pub(super) notice: Option<String>,
    pub(super) error: Option<String>,
    pub(super) copied: Option<Instant>,
    /// Set when leaving a room closed the game: the outro interstitial shows until the player dismisses it.
    pub(super) outro: Option<Instant>,
    pub(crate) game: RoomGame,
    /// Whether the server offers newer room software than the loaded one, asked while another player has it.
    pub(super) newer_module: Newer,
    pub(super) fix: RoomFix,
    /// The profile the session plays: the room profile it started with or the match built, or the career's.
    pub(super) played: Played,
    /// The host's addons once the session has them, for a joiner.
    pub(super) host_print: Option<HostPrint>,
    pub(super) faces: HashMap<String, Arc<Image>>,
    pub(super) faces_asked: HashSet<String>,
    pub(super) _inputs: [Subscription; 3],
    pub(super) lobby: Lobby,
    /// The player's saved careers, and the career room the Co-op page last asked for.
    pub(super) careers: Careers,
    /// The editor open on one of the careers the player started.
    pub(super) editor: Option<CareerEditor>,
    /// The room being opened was asked for on the Co-op page, which is where its page goes until the room
    /// itself says what it is.
    pub(super) from_coop: bool,
    /// The Online page the room's page was last under.
    pub(super) home: Option<Page>,
    pub(super) steward: Steward,
    pub(super) preview: Option<RoomPreview>,
    pub(super) steps_scroll: ScrollHandle,
    pub(super) addons_scroll: ScrollHandle,
    pub(super) dialog_scroll: ScrollHandle,
    /// What the create popup found of the profile's addons; `None` while it checks.
    pub(super) check: Option<RoomCheck>,
    /// The room list is a debug build's preview: joining or opening a room previews its steps instead.
    pub(super) demo: bool,
    /// The marks the previewed room list gives its addons ([`preview::marks`]).
    pub(super) demo_marks: HashMap<(String, String), Mark>,
    /// The New career popup.
    pub(super) new_career: NewCareer,
    /// The Update addons popup's career and what the room server said of it.
    pub(super) set_change: SetChange,
}

impl Multiplayer {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Room name")));
        let code = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Invite code")));
        let list_search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search rooms and hosts")));
        let inputs = [
            cx.subscribe_in(&list_search, window, |_: &mut Shell, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(
                &name,
                window,
                |this: &mut Shell, _, e: &InputEvent, window, cx| match e {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } if this.rooms.dialog == Some(RoomDialog::Create) => {
                        this.room_create(window, cx);
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &code,
                window,
                |this: &mut Shell, _, e: &InputEvent, window, cx| match e {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => this.room_join_code(window, cx),
                    _ => {}
                },
            ),
        ];
        let debug = cfg!(debug_assertions);
        let (state, preview) = preview::room(debug, std::env::var_os(preview::ROOM_ENV).as_deref()).unzip();
        let mut lobby = Lobby::default();
        let mut demo = false;
        let demo_marks = preview::marks(debug, std::env::var_os(preview::ROOMS_ENV).as_deref());
        if let Some(rooms) = preview::rooms(debug, std::env::var_os(preview::ROOMS_ENV).as_deref()) {
            lobby.rooms = listed_rooms(rooms);
            lobby.rooms_loaded = true;
            lobby.rooms_previewed = true;
            demo = true;
        }
        let mut careers = Careers::default();
        // A previewed list of careers, or the sentence a room server refuses the list with.
        let listed = preview::careers(debug, std::env::var_os(preview::CAREERS_ENV).as_deref())
            .map(Ok)
            .or_else(|| preview::refusal(debug, std::env::var(preview::LIST_REFUSED_ENV).ok()).map(Err));
        if let Some(listed) = listed {
            careers.took(listed, Instant::now());
            careers.refused = preview::refusal(debug, std::env::var(preview::REFUSED_ENV).ok());
            demo = true;
        }
        if let Some(state) = &state {
            careers.saw(state);
        }
        Self {
            visible: false,
            refused: None,
            dialog: None,
            expanded: None,
            name,
            code,
            list_search,
            list_filter: super::model::RoomFilter::default(),
            public: true,
            max: RoomSettings::default().max_members,
            starting: None,
            reading: ReadWatch::default(),
            read_shown: None,
            rereading: ReadWatch::default(),
            session: None,
            session_account: None,
            state,
            leaving: false,
            returning: None,
            away: false,
            notice: None,
            error: None,
            copied: None,
            outro: None,
            game: RoomGame::default(),
            newer_module: Newer::default(),
            fix: RoomFix::default(),
            played: Played::default(),
            host_print: None,
            faces: HashMap::new(),
            faces_asked: HashSet::new(),
            _inputs: inputs,
            lobby,
            careers,
            editor: None,
            from_coop: preview.as_ref().is_some_and(|p| p.coop),
            home: None,
            steward: Steward::default(),
            preview,
            steps_scroll: ScrollHandle::new(),
            addons_scroll: ScrollHandle::new(),
            dialog_scroll: ScrollHandle::new(),
            check: None,
            demo,
            demo_marks,
            new_career: NewCareer::default(),
            set_change: SetChange::default(),
        }
    }

    pub(crate) fn tool_lobby(&self, account: &str) -> Option<swofty_core::tools::online::Lobby> {
        if self.leaving || self.session_account.as_deref() != Some(account) {
            return None;
        }
        let state = self.session.as_ref()?.state();
        swofty_core::tools::online::Lobby::of(&state)
    }

    /// The interstitial covers native ad slots until the player closes it, even after the countdown.
    pub(crate) fn outro_open(&self) -> bool {
        self.outro.is_some()
    }

    /// What a launcher that starts again opens to keep this player in their room: a joiner joins it again, its host
    /// goes on hosting it.
    pub(crate) fn kept_across_restart(&self) -> Option<String> {
        self.session.as_ref()?;
        let state = self.state.as_ref()?;
        let list = if self.from_coop { "coop" } else { "multiplayer" };
        match state.room.as_ref() {
            Some(room) if state.host => Some(format!("host:{}", room.code)),
            Some(room) => Some(format!("join:{}", room.code)),
            None => Some(list.to_owned()),
        }
    }

    /// The code of the room the page shows, once the room has one.
    pub(crate) fn room_code(&self) -> Option<String> {
        self.state.as_ref()?.room.as_ref().map(|r| r.code.clone())
    }

    /// The room the page shows, a previewed one included.
    pub(crate) fn shown_room(&self) -> Option<&swofty_core::online::multiplayer::types::RoomInfo> {
        self.state.as_ref()?.room.as_ref()
    }

    /// The members of the room the page shows.
    pub(crate) fn room_members(&self) -> &[MemberState] {
        self.state.as_ref().map_or(&[], |s| s.members.as_slice())
    }

    /// Whether the page shows a room: one this launcher is in, or a previewed one.
    pub(crate) fn in_room(&self) -> bool {
        self.session.is_some() || self.preview.is_some()
    }

    /// Whether `page` shows the rooms popup and the reason a room didn't open: the page that asked for the
    /// room, not the other rooms page.
    pub(crate) fn form_on(&self, page: Page) -> bool {
        let asked = self.starting.is_some() || self.error.is_some();
        form_on(page, self.from_coop, asked)
    }

    pub(crate) fn form_open(&self, page: Page) -> bool {
        self.dialog.is_some() && self.form_on(page)
    }

    /// The reason a room didn't open, under the cards of the page that asked for it while no popup says it.
    pub(super) fn error_on(&self, page: Page) -> Option<String> {
        self.error
            .clone()
            .filter(|_| self.dialog.is_none() && self.form_on(page))
    }

    /// Opens the career popup a `debug` build is asked to preview, once the first page is open: opening a page
    /// closes a popup nothing was asked of.
    pub(crate) fn preview_dialog(&mut self) {
        let (dialog, new_career, set_change) =
            preview::career_dialog(cfg!(debug_assertions), std::env::var(preview::DIALOG_ENV).ok());
        if dialog.is_some() {
            (self.dialog, self.new_career, self.set_change) = (dialog, new_career, set_change);
        }
        if let Some(editor) =
            preview::career_edits(cfg!(debug_assertions), std::env::var(preview::EDITS_ENV).ok())
        {
            (self.dialog, self.editor) = (Some(RoomDialog::CareerEdits), Some(editor));
        }
    }

    /// Asks for a room module whose download broke off again at once, as the player asks for it.
    pub(super) fn load_again(&mut self) {
        if diag::broke_off() {
            diag::forget_failure();
            self.refused = None;
            self.lobby.refresh();
        }
    }

    /// Reads the player's careers again at once, as they press Refresh.
    pub(crate) fn refresh_careers(&mut self) {
        self.load_again();
        self.careers.refresh();
    }

    /// Closes a popup nothing was asked of, as the player moves on from the page `left`. A room that is being
    /// opened keeps its popup, and one that didn't open keeps its error, for the player to come back to. A
    /// refusal the Co-op page hasn't shown yet waits for it.
    pub(crate) fn leave_form(&mut self, left: Page) {
        let (dialog, error) = kept_form(self.dialog.take(), self.error.take(), self.starting.is_some());
        (self.dialog, self.error) = (dialog, error);
        if left == Page::Coop {
            self.careers.refused = None;
            self.careers.focus = None;
        }
    }

    /// Forgets the careers once the sign-in they were read for isn't the one signed in any more.
    pub(crate) fn follow_account(&mut self, token: Option<&str>) {
        self.careers.belongs_to(token);
    }

    /// Whether the room this launcher is in, or is opening, is a co-op room: what the room says once there is
    /// one, and until then where the player asked for it.
    pub(crate) fn coop_room(&self) -> bool {
        let room = self.state.as_ref().and_then(|s| s.room.as_ref());
        is_coop_room(room, self.from_coop)
    }

    /// Ends a step out of the room, so the Multiplayer page shows the room again.
    pub(crate) fn show_room(&mut self) {
        self.away = false;
    }

    /// The room this launcher is in, once the room server has said what it is.
    pub(crate) fn room_state(&self) -> Option<&SessionState> {
        self.session.as_ref().and(self.state.as_ref())
    }

    pub(crate) fn focus(&self) -> RoomFocus {
        room_focus(self.in_room(), self.away)
    }

    /// League Stewarding's page, when the room page offers it.
    pub(super) fn steward_url(&self) -> Option<String> {
        let previewed = self.preview.as_ref().and_then(|p| p.steward.clone());
        self.steward.url.clone().or(previewed)
    }

    /// Whether the room page offers League Stewarding's page, with the game `running`.
    pub(super) fn steward_offered(&self, running: bool) -> bool {
        let state = self.state.as_ref();
        steward::offered(
            self.session.is_some() && !self.leaving,
            state.is_some_and(|s| s.host),
            state.is_some_and(|s| s.phase.is_over()),
            running,
        )
    }

    /// The host's addons `room`'s strip shows, with the previewed list's marks where nothing else marks them.
    pub(super) fn tiles(&self, room: &RoomSummary) -> Vec<Tile> {
        let mut tiles = room_tiles(room, self.lobby.print.as_ref());
        for tile in tiles.iter_mut().filter(|t| t.mark.is_none()) {
            tile.mark = self
                .demo_marks
                .get(&(room.code.clone(), tile.id.clone()))
                .copied();
        }
        tiles
    }

    /// What joining `room` takes, or what the previewed list's marks say it takes.
    pub(super) fn fit(&self, room: &RoomSummary) -> Fit {
        match room_fit(room, self.lobby.print.as_ref()) {
            Fit::Unknown if self.demo => {
                let tiles = self.tiles(room);
                match tiles.iter().find(|t| t.mark == Some(Mark::Lacks)) {
                    Some(t) => Fit::Blocked(trf!("{name} isn't on the Addon Browser", name = t.name)),
                    None => Fit::Joins {
                        installs: tiles.iter().filter(|t| t.mark == Some(Mark::Installs)).count(),
                        replaces: Vec::new(),
                    },
                }
            }
            fit => fit,
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.starting.is_some() || self.session.is_some()
    }

    /// Whether the launcher is opening a room or in one, a previewed one too: the rooms pages offer no second
    /// room then.
    pub(super) fn occupied(&self) -> bool {
        self.busy() || self.in_room()
    }

    /// A career room the room server turned away leaves no room page behind: the Co-op page shows again,
    /// with the server's sentence over its careers. True when it did.
    pub(super) fn back_to_careers(&mut self) -> bool {
        let Some(why) = self.state.as_ref().and_then(|s| self.careers.turned_away(s)) else {
            return false;
        };
        self.finish_leaving();
        self.careers.refuse(why);
        true
    }

    /// Whether `code` is the room this launcher is in.
    pub(super) fn is_own_room(&self, code: &str) -> bool {
        self.state
            .as_ref()
            .filter(|_| self.in_room())
            .and_then(|s| s.room.as_ref())
            .is_some_and(|r| r.code.eq_ignore_ascii_case(code))
    }

    /// A debug build's preview of the room list has no room server: a join or a create previews the room page
    /// it would open, a listed room's in its own names.
    pub(super) fn demo_start(&mut self, start: &Start) {
        let listed = match start {
            Start::Join(code) => self.lobby.rooms.iter().find(|r| r.code == *code).cloned(),
            Start::Create(_) | Start::Return(_) => None,
        };
        let fixture = match (start, &listed) {
            (Start::Create(settings), _) if settings.mode == RoomMode::Career => match settings.career_id {
                Some(_) => "career-continue",
                None => "career-host",
            },
            (Start::Create(_) | Start::Return(_), _) => "lobby-host",
            (Start::Join(_), Some(_)) => "addons-installing",
            (Start::Join(code), None) if self.from_coop || self.careers.in_room(code) => "career-partner",
            (Start::Join(_), None) => "addons-missing",
        };
        let Some((mut state, preview)) = preview::room(true, Some(std::ffi::OsStr::new(fixture))) else {
            return;
        };
        if let Some(room) = state.room.as_mut() {
            match (start, &listed) {
                (Start::Join(_), Some(r)) => {
                    room.code = r.code.clone();
                    room.name = r.name.clone();
                }
                (Start::Join(code), None) | (Start::Return(code), _) => room.code = code.clone(),
                (Start::Create(settings), _) => {
                    room.name = settings.name.clone().unwrap_or_default();
                    room.public = settings.public;
                    room.career_id.clone_from(&settings.career_id);
                }
            }
        }
        if let Some(r) = &listed {
            if let Some(host) = state.members.iter_mut().find(|m| m.host) {
                host.name = r.host.name.clone();
            }
            let installs: Vec<Tile> = self
                .tiles(r)
                .into_iter()
                .filter(|t| t.mark == Some(Mark::Installs))
                .collect();
            if let (Some(first), Some(step)) = (
                installs.first(),
                state.steps.iter_mut().find(|s| s.id == "addons"),
            ) {
                step.detail = Some(super::fix::progress_line(
                    &matching::Progress {
                        name: first.name.clone(),
                        version: first.version.clone().unwrap_or_default(),
                        done: 0,
                        total: installs.len(),
                        bytes: 120 << 20,
                        total_bytes: 450 << 20,
                        ..Default::default()
                    },
                    false,
                ));
            }
        }
        self.careers.saw(&state);
        self.state = Some(state);
        self.preview = Some(preview);
        self.dialog = None;
        self.away = false;
    }

    /// Check again on a previewed room whose addons step waits for the Library: the preview moves on to the game.
    pub(super) fn demo_retry(&mut self) {
        let waits = self.state.as_ref().is_some_and(|s| {
            s.steps.iter().any(|st| {
                st.problem
                    .as_ref()
                    .is_some_and(|p| p.code == super::fix::ADDONS_MISSING)
            })
        });
        if !waits {
            return;
        }
        let Some((mut state, preview)) = preview::room(true, Some(std::ffi::OsStr::new("launching"))) else {
            return;
        };
        state.room = self.state.as_ref().and_then(|s| s.room.clone());
        self.state = Some(state);
        self.preview = Some(preview);
    }

    /// Puts a host who can't get back into their room on the room list, with a sentence. Says whether it did.
    pub(super) fn end_return(&mut self, now: Instant) -> bool {
        let (Some(since), Some(session)) = (self.returning, &self.session) else {
            return false;
        };
        let state = session.state();
        if return_failed(&state, now.duration_since(since)) {
            self.room_is_gone();
            return true;
        }
        if state.room.is_some() || state.phase.is_over() {
            self.returning = None;
        }
        false
    }

    pub(super) fn room_is_gone(&mut self) {
        diag::line("launcher: the room this player hosted is no longer open");
        self.finish_leaving();
        self.notice = Some(tr("Your room is no longer open, so you're back at the room list.").to_owned());
    }

    /// Ends the reads of addon files that only the room needed. The page's own read goes on.
    fn stop_reading(&self) {
        self.rereading.stop();
        self.fix.watch.stop();
    }

    /// Gives up on the room being opened while it still waits for the read of this player's addons. True when it did.
    pub(super) fn cancel_start(&mut self) -> bool {
        if self.starting.is_none() || !self.reading.stop() {
            return false;
        }
        self.starting = None;
        self.read_shown = None;
        true
    }

    pub(super) fn finish_leaving(&mut self) {
        self.stop_reading();
        self.session = None;
        self.returning = None;
        self.game = RoomGame::default();
        self.fix = RoomFix::default();
        self.played = Played::default();
        self.host_print = None;
        self.state = None;
        self.leaving = false;
        self.dialog = None;
        self.away = false;
        self.lobby.refresh();
        self.careers.left();
    }
}

pub(super) fn due(at: Option<Instant>, every: Duration, now: Instant) -> bool {
    at.is_none_or(|at| now.duration_since(at) >= every)
}

/// Whether the room-outro interstitial can be dismissed yet, and the whole seconds still to wait.
pub(super) fn outro_wait(elapsed: Duration) -> (bool, u64) {
    let left = OUTRO.saturating_sub(elapsed);
    let secs = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    (left.is_zero(), secs)
}

/// What the page polls: the room list always, and the game and this profile's addons while no room is joined.
#[derive(Default)]
pub(crate) struct Lobby {
    pub(super) game: Option<GameStatus>,
    pub(super) game_at: Option<Instant>,
    pub(super) game_polling: bool,
    pub(super) rooms: Vec<RoomSummary>,
    pub(super) rooms_loaded: bool,
    pub(super) rooms_error: Option<String>,
    pub(super) rooms_at: Option<Instant>,
    pub(super) rooms_polling: bool,
    /// The room list is a debug build's previewed one, which the room server's list never replaces.
    pub(super) rooms_previewed: bool,
    pub(super) print: Option<OwnPrint>,
    pub(super) print_busy: bool,
}

impl Lobby {
    /// Polls everything again at once, as when the page is shown or a room is left.
    pub(super) fn refresh(&mut self) {
        self.rooms_at = None;
        self.game_at = None;
        self.print = None;
    }

    pub(super) fn game_due(&self, now: Instant) -> bool {
        !self.game_polling && due(self.game_at, GAME_EVERY, now)
    }

    pub(super) fn rooms_due(&self, now: Instant, in_room: bool) -> bool {
        let every = if in_room { ROOMS_BESIDE_EVERY } else { ROOMS_EVERY };
        !self.rooms_polling && !self.rooms_previewed && due(self.rooms_at, every, now)
    }

    pub(super) fn print_due(&self) -> bool {
        self.print.is_none() && !self.print_busy
    }

    pub(super) fn no_game(&mut self, now: Instant) {
        self.game = None;
        self.game_at = Some(now);
    }

    /// Takes a read of the game's status; true when it changed.
    pub(super) fn took_game(&mut self, status: Option<GameStatus>, now: Instant) -> bool {
        self.game_polling = false;
        self.game_at = Some(now);
        if self.game == status {
            return false;
        }
        self.game = status;
        true
    }

    pub(super) fn took_rooms(&mut self, result: Result<Vec<RoomSummary>, String>, now: Instant) {
        self.rooms_polling = false;
        self.rooms_at = Some(now);
        match result {
            Ok(rooms) => {
                self.rooms = listed_rooms(rooms);
                self.rooms_loaded = true;
                self.rooms_error = None;
            }
            Err(e) => self.rooms_error = Some(e),
        }
    }

    pub(super) fn took_print(&mut self, print: Result<OwnPrint, String>) {
        self.print_busy = false;
        match print {
            Ok(p) => self.print = Some(p),
            Err(e) => eprintln!("swofty-launcher: couldn't read this profile's addons: {e}"),
        }
    }
}

/// The rooms the list shows. A career room is private, so the room server lists none; one listed all the same
/// is left out, as whoever joined it would become the career's partner.
pub(super) fn listed_rooms(mut rooms: Vec<RoomSummary>) -> Vec<RoomSummary> {
    rooms.retain(|r| r.mode != RoomMode::Career);
    rooms
}

/// The web avatars in `urls` not asked for yet, each once.
pub(super) fn unasked(urls: Vec<String>, asked: &HashSet<String>) -> Vec<String> {
    urls.into_iter()
        .filter(|u| u.starts_with("http") && !asked.contains(u))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect()
}

impl Multiplayer {
    /// This player is in a room that goes on when their game closes.
    pub(crate) fn stays_open(&self) -> bool {
        self.session.is_some()
            && self
                .state
                .as_ref()
                .is_some_and(|s| !s.phase.is_over() && !leaves_on_exit(Some(s)))
    }

    /// The other players of this room whose games have frozen, in words.
    pub(crate) fn frozen_members(&self) -> Option<String> {
        self.session.as_ref()?;
        frozen_members(self.state.as_ref()?)
    }

    /// Drops a held room launch once its prompt closed without Play. True when one was dropped.
    pub(crate) fn drop_held(&mut self) -> bool {
        self.game.drop_held(self.session.as_ref())
    }

    pub(crate) fn launch_result(&mut self, started: bool) {
        self.game.launch_result(self.session.as_ref(), started);
    }

    /// Whether the launch under way starts F1 25 for the room.
    pub(crate) fn launching(&self) -> bool {
        self.game.launching
    }

    /// The launch the room started ended without the game: `why` says what stopped it.
    pub(crate) fn launch_ended(&mut self, why: Option<String>) {
        self.game.launch_ended(self.session.as_ref(), why);
    }

    /// Leaves the room. True when there was one to leave.
    pub(crate) fn leave(&mut self) -> bool {
        if self.preview.take().is_some() {
            self.state = None;
            self.away = false;
            self.careers.left();
            return true;
        }
        let Some(session) = &self.session else {
            return false;
        };
        session.leave();
        self.leaving = true;
        self.stop_reading();
        true
    }

    /// Follows the game for the room: once the game the room started has exited and its session wrote how it
    /// ended, or [`EXIT_WAIT`] passed, the room is left, unless the room's session takes the exit as a failed
    /// step ([`leaves_on_exit`]). True when it left.
    pub(crate) fn watch_game(
        &mut self,
        running: bool,
        busy: bool,
        end_written: impl FnOnce() -> bool,
        now: Instant,
    ) -> bool {
        if self.session.is_none() {
            return false;
        }
        self.game.follow_start(self.session.as_ref(), running);
        let exited = self.game.exited(running, busy);
        let over = self.state.as_ref().is_some_and(|s| s.phase.is_over());
        if over || self.leaving || !exited || !leaves_on_exit(self.state.as_ref()) {
            return false;
        }
        if !self.game.exit_settled(end_written, now) {
            return false;
        }
        let host = self.state.as_ref().is_some_and(|s| s.host);
        self.notice = Some(exit_notice(host).to_owned());
        diag::line(if host {
            "launcher: F1 25 exited; leaving the room (F1 25 closed, so your room closed.)"
        } else {
            "launcher: F1 25 exited; leaving the room (F1 25 closed, so you left the room.)"
        });
        self.leave()
    }

    /// Tells the room's session how the game it ran ended, as the launcher judged it.
    pub(crate) fn game_exited(&self, exit_code: Option<i32>, stopped_by_launcher: bool, crashed: bool) {
        if let Some(session) = &self.session {
            session.game_exited(exit_code, stopped_by_launcher, crashed);
        }
    }

    /// The room the launcher is in, as a crashed game's logs name it: None outside a room, while leaving one,
    /// or once it is over.
    pub(crate) fn crash_room(&self) -> Option<RoomRun> {
        let state = self.state.as_ref();
        if self.session.is_none() || self.leaving || state.is_some_and(|s| s.phase.is_over()) {
            return None;
        }
        let word = |v: Option<serde_json::Value>| v.and_then(|v| v.as_str().map(str::to_owned));
        Some(RoomRun {
            code: state.and_then(|s| s.room.as_ref()).map(|r| r.code.clone()),
            step: word(
                state
                    .and_then(|s| s.progress.as_ref())
                    .and_then(|p| serde_json::to_value(p.step).ok()),
            ),
            phase: word(
                state
                    .and_then(|s| serde_json::to_value(&s.phase).ok())
                    .and_then(|v| v.get("phase").cloned()),
            ),
            host: state.is_some_and(|s| s.host),
            launched: self.game.seen,
        })
    }
}

pub(crate) struct OnlineNeeds<'a> {
    pub(crate) store: &'a Store,
    pub(crate) profile: &'a str,
    pub(crate) game_dir: Option<&'a Path>,
    pub(crate) running: bool,
    pub(crate) processes: &'a [GameProcess],
    /// A launch, a build or a restore of the game folder is running.
    pub(crate) busy: bool,
    /// Play would not take a launch now: its checks or the addon conflict check are running, or the data
    /// folder is moving. A room's launch ask waits for it instead of failing.
    pub(crate) play_waits: bool,
    /// The online page is open and the account may use it.
    pub(crate) shown: bool,
    /// The account may list and play in race rooms.
    pub(crate) rooms: bool,
    /// The account may list and play its co-op careers.
    pub(crate) coop: bool,
    pub(crate) token: Option<&'a str>,
    /// The PC has less memory left than F1 25 may need, which the room page says before its start.
    pub(crate) short_of_memory: bool,
}

impl Hosted for Multiplayer {
    type Needs<'a> = OnlineNeeds<'a>;
    type Change = Infallible;
}

impl Host<Multiplayer> for Shell {
    fn split(&mut self) -> (&mut Multiplayer, OnlineNeeds<'_>) {
        let short_of_memory = self.room_short_of_memory().is_some();
        (
            &mut self.rooms,
            OnlineNeeds {
                store: &self.store,
                profile: &self.library.profile.name,
                game_dir: self.game.install.as_ref().map(|i| i.dir.as_path()),
                running: !self.game.processes.is_empty(),
                processes: &self.game.processes,
                busy: self.launching.launch.is_some()
                    || self.game.build.is_some()
                    || self.launching.restoring,
                play_waits: self.launching.play_pending.is_active()
                    || self.addons.conflicts.checking
                    || self.overlays.moving.is_some(),
                shown: matches!(
                    self.navigation.page,
                    Page::Online | Page::Multiplayer | Page::Coop
                ) && (self.account.allowed() || self.account.coop()),
                rooms: self.account.allowed(),
                coop: self.account.coop(),
                token: self.account.session.as_ref().map(|m| m.token.as_str()),
                short_of_memory,
            },
        )
    }

    reports_nothing!();
}
