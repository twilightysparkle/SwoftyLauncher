use std::path::Path;
use std::time::Instant;

use swofty_core::online::modules::RoomPlugin;
use swofty_core::online::multiplayer::client::Session;
use swofty_core::online::multiplayer::types::{GameStatus, LaunchAsk, Screen};

use super::model::exit_leaves;
use super::room_memory::RoomMemory;
use super::state::{EXIT_WAIT, RoomLaunch};

/// What the room's game asks of the room's session.
pub(crate) trait RoomSession {
    fn launch_ask(&self) -> Option<LaunchAsk>;
    /// The session still asks for a launch: it has an ask out and is not over.
    fn still_asks(&self) -> bool;
    fn launched(&self);
    fn game_started(&self);
    fn launch_failed(&self, why: &str);
}

impl RoomSession for Session {
    fn launch_ask(&self) -> Option<LaunchAsk> {
        self.state().launch
    }

    fn still_asks(&self) -> bool {
        let state = self.state();
        state.launch.is_some() && !state.phase.is_over()
    }

    fn launched(&self) {
        Session::launched(self);
    }

    fn game_started(&self) {
        Session::game_started(self);
    }

    fn launch_failed(&self, why: &str) {
        Session::launch_failed(self, why);
    }
}

/// What a withdrawn room launch was waiting on, which the caller stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Withdrawn {
    /// Its Play checks, still running.
    Checks,
    /// The prompt its Play opened.
    Prompt,
}

/// The room's game: starting it when the session asks, and following it until it exits.
#[derive(Default)]
pub(crate) struct RoomGame {
    /// The game processes the room closed before it started; the watch waits for them to go.
    pub(super) closing: Option<Vec<u32>>,
    /// The game the room started has been seen running.
    pub(super) seen: bool,
    /// The last launch ask taken up.
    pub(super) ask_seq: u32,
    /// A launch the room started is under way.
    pub(super) launching: bool,
    /// The launch taken up waits on its Play checks or a prompt: the session is not told yet whether it
    /// started.
    pub(super) pending: bool,
    /// The session was told of the launch and not yet that its game runs.
    pub(super) start_due: bool,
    /// A prompt Play opened holds the room launch: its Play goes on with it through `Shell::play`.
    pub(super) held: Option<RoomLaunch>,
    /// When the room's game was first seen gone, while the room waits for the session to write how it ended.
    pub(super) exited_at: Option<Instant>,
    /// Latched once the room's game joined the session, so a return to the main menu afterwards reads as a leave.
    pub(super) entered: bool,
    /// What the build of the game the room started placed as the in-game room plugin, once it is known.
    pub(super) plugin: Option<RoomPlugin>,
    pub(super) memory: RoomMemory,
}

impl RoomGame {
    /// The session's launch ask when the game should start for it: a new ask, while no launch, build,
    /// restore or game is running.
    pub(crate) fn due(&self, session: &impl RoomSession, busy: bool) -> Option<LaunchAsk> {
        let ask = session.launch_ask()?;
        (self.ask_seq != ask.seq && !busy).then_some(ask)
    }

    /// A retry keeps the original mailbox even if Play has switched copies.
    pub(super) fn check_install(
        &mut self,
        session: &impl RoomSession,
        ask: &LaunchAsk,
        original: &Path,
        selected: Option<&Path>,
    ) -> bool {
        if selected.is_some_and(|dir| swofty_core::platform::process::same_folder(original, dir)) {
            return true;
        }
        self.ask_seq = ask.seq;
        session.launch_failed("The F1 25 folder changed. Switch back and retry, or leave and rejoin the room with the new folder.");
        false
    }

    /// With the room's game running, whether it has gone back to the main menu after joining the session (a
    /// quit to the main menu, or the race ending): the room then closes it, so the player can't walk into
    /// Career on the room's borrowed registry ids. Latches that the game entered the session, so the main
    /// menu the game passes through on the way in is not mistaken for a leave.
    pub(crate) fn left_to_menu(&mut self, status: Option<&GameStatus>) -> bool {
        let Some(status) = status else {
            return false;
        };
        if status.in_session {
            self.entered = true;
        }
        self.entered && !status.in_session && matches!(status.screen, Screen::MainMenu)
    }

    /// Takes up `ask`: writes the host's row ids for the build and arms the room launch. None when the ids
    /// could not be written, which the session is told.
    pub(crate) fn begin(
        &mut self,
        session: &impl RoomSession,
        ask: LaunchAsk,
        root: &Path,
    ) -> Option<RoomLaunch> {
        self.closing = None;
        self.start_due = false;
        self.plugin = None;
        self.memory.go();
        RoomPlugin::clear(root);
        let row_ids = match &ask.row_ids {
            Some(ids) => {
                let file = root.join("state/room-row-ids.json");
                if let Err(e) = std::fs::create_dir_all(root.join("state"))
                    .map_err(|e| e.to_string())
                    .and_then(|()| ids.write(&file).map_err(|e| e.to_string()))
                {
                    self.ask_seq = ask.seq;
                    session.launch_failed(&format!("the host's ids and settings couldn't be written ({e})"));
                    return None;
                }
                Some(file)
            }
            None => None,
        };
        self.ask_seq = ask.seq;
        self.seen = false;
        self.launching = true;
        self.pending = true;
        Some(RoomLaunch {
            row_ids,
            profile: None,
            direct_start: ask.direct_start,
            any_addon: false,
        })
    }

    pub(crate) fn hold(&mut self, room: RoomLaunch) {
        self.held = Some(room);
    }

    pub(crate) fn take_held(&mut self) -> Option<RoomLaunch> {
        self.held.take()
    }

    /// Drops a held room launch once its prompt closed without Play. True when one was dropped.
    pub(crate) fn drop_held(&mut self, session: Option<&impl RoomSession>) -> bool {
        if self.held.take().is_none() {
            return false;
        }
        self.launching = false;
        self.pending = false;
        if let Some(session) = session {
            session.launch_failed("Play was cancelled");
        }
        true
    }

    pub(crate) fn launch_result(&mut self, session: Option<&impl RoomSession>, started: bool) {
        self.pending = false;
        self.start_due = started;
        let Some(session) = session else {
            return;
        };
        if started {
            session.launched();
        } else {
            self.launching = false;
            session.launch_failed("see the notice, finish what it asks, then try again");
        }
    }

    /// Drops the launch taken up while it waits on its Play checks or a prompt once the session no longer
    /// asks for it: the session is gone, being left or over, its ask went, or it made a newer ask, which the
    /// room launch then takes up in its place. The session is not told, as it withdrew the ask itself. Says what
    /// the launch waited on, for the caller to stop.
    pub(crate) fn withdraw(
        &mut self,
        session: Option<&impl RoomSession>,
        leaving: bool,
    ) -> Option<Withdrawn> {
        let kept = !leaving
            && session
                .is_some_and(|s| s.still_asks() && s.launch_ask().is_none_or(|a| a.seq == self.ask_seq));
        if !self.pending || kept {
            return None;
        }
        self.pending = false;
        self.launching = false;
        Some(match self.held.take() {
            Some(_) => Withdrawn::Prompt,
            None => Withdrawn::Checks,
        })
    }

    /// The launch `begin` armed ended without the game: `why` says what stopped it.
    pub(crate) fn launch_ended(&mut self, session: Option<&impl RoomSession>, why: Option<String>) {
        if !std::mem::take(&mut self.launching) {
            return;
        }
        match why {
            None => self.seen = true,
            Some(why) => {
                self.start_due = false;
                if let Some(session) = session {
                    session.launch_failed(&why);
                }
            }
        }
    }

    /// Reads what the room's build placed as the in-game plugin, once per start. Gives it when it is new.
    pub(crate) fn read_plugin(&mut self, root: &Path) -> Option<&RoomPlugin> {
        if self.ask_seq == 0 || self.plugin.is_some() || !(self.launching || self.seen) {
            return None;
        }
        self.plugin = RoomPlugin::read(root);
        self.plugin.as_ref()
    }

    /// Whether the game the room started may have an older plugin than the server's.
    pub(crate) fn saved_copy(&self) -> bool {
        self.plugin.as_ref().is_some_and(RoomPlugin::may_be_old)
    }

    /// Tells the session once that the game it launched runs: the build before it can take longer than the
    /// session gives the game to answer.
    pub(crate) fn follow_start(&mut self, session: Option<&impl RoomSession>, running: bool) {
        if running
            && std::mem::take(&mut self.start_due)
            && let Some(session) = session
        {
            session.game_started();
        }
    }

    /// Follows the game. True once the game the room started has exited and nothing is starting it again.
    pub(crate) fn exited(&mut self, running: bool, busy: bool) -> bool {
        if running && self.ask_seq != 0 && self.closing.is_none() {
            self.seen = true;
        }
        if self.closing.is_some() && !running {
            self.closing = None;
        }
        let gone = exit_leaves(self.seen, running, busy);
        if !gone {
            self.exited_at = None;
        }
        gone
    }

    /// Whether the room may leave for its exited game: once the game's session wrote how it ended
    /// (`end.json`), so the crash watch tells the session first, or [`EXIT_WAIT`] after the exit was first
    /// seen without that.
    pub(crate) fn exit_settled(&mut self, end_written: impl FnOnce() -> bool, now: Instant) -> bool {
        let since = *self.exited_at.get_or_insert(now);
        end_written() || now.duration_since(since) >= EXIT_WAIT
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use gpui_kit::{Context, IntoElement, Render, TestAppContext, VisualTestContext, Window, div};
    use swofty_core::online::multiplayer::types::{GameStatus, LaunchAsk, Role, Screen};
    use swofty_core::row_ids::Overrides;

    use super::{RoomGame, RoomPlugin, RoomSession, Withdrawn};
    use crate::features::multiplayer::RoomLaunch;
    use crate::features::multiplayer::actions::every_tick;
    use crate::features::multiplayer::room_memory::WAIT;
    use crate::features::multiplayer::state::TICK;

    fn game(screen: Screen, in_session: bool) -> GameStatus {
        GameStatus {
            screen,
            in_session,
            role: Role::None,
            configured: false,
            self_member: 0,
            base: 0,
            cover: None,
            room_failed: None,
            content: None,
        }
    }

    #[test]
    fn the_room_closes_the_game_once_it_returns_to_the_menu_from_the_session() {
        let mut g = RoomGame::default();
        assert!(!g.left_to_menu(None), "no read yet, nothing to do");
        assert!(
            !g.left_to_menu(Some(&game(Screen::MainMenu, false))),
            "the main menu on the way in, before the game has joined, is not a leave"
        );
        assert!(
            !g.left_to_menu(Some(&game(Screen::Other, true))),
            "in the session is not a leave"
        );
        assert!(
            g.left_to_menu(Some(&game(Screen::MainMenu, false))),
            "back on the main menu, out of the session, is a quit to the menu"
        );
    }

    #[test]
    fn the_plugin_of_each_start_is_read_once() {
        let root = std::env::temp_dir().join(format!("swofty-room-plugin-{}", std::process::id()));
        std::fs::create_dir_all(root.join("state")).unwrap();
        let old = RoomPlugin {
            version: Some("1.0".into()),
            why: Some("timeout: global".into()),
        };
        old.write(&root).unwrap();
        let mut g = RoomGame::default();
        assert!(g.read_plugin(&root).is_none(), "the room started no game");
        let session = Told::asking(3, None);
        g.begin(&session, session.launch_ask().unwrap(), &root).unwrap();
        assert!(g.read_plugin(&root).is_none(), "the last start's note is gone");
        assert!(!g.saved_copy());
        old.write(&root).unwrap();
        assert_eq!(g.read_plugin(&root), Some(&old));
        assert!(g.read_plugin(&root).is_none(), "said once");
        assert!(g.saved_copy());
        g.begin(&session, session.launch_ask().unwrap(), &root).unwrap();
        assert!(!g.saved_copy(), "a new start asks again");
        std::fs::remove_dir_all(root).ok();
    }

    #[derive(Default)]
    struct Told {
        ask: Option<LaunchAsk>,
        over: bool,
        said: RefCell<Vec<String>>,
    }

    impl Told {
        fn asking(seq: u32, row_ids: Option<Overrides>) -> Self {
            Self {
                ask: Some(LaunchAsk {
                    seq,
                    row_ids,
                    id_addons: 0,
                    setting_addons: 0,
                    restart: false,
                    why: String::new(),
                    direct_start: "lobby".into(),
                    profile: None,
                    local: None,
                }),
                ..Self::default()
            }
        }

        fn said(&self) -> Vec<String> {
            self.said.borrow().clone()
        }
    }

    impl RoomSession for Told {
        fn launch_ask(&self) -> Option<LaunchAsk> {
            self.ask.clone()
        }

        fn still_asks(&self) -> bool {
            self.ask.is_some() && !self.over
        }

        fn launched(&self) {
            self.said.borrow_mut().push("launched".into());
        }

        fn game_started(&self) {
            self.said.borrow_mut().push("running".into());
        }

        fn launch_failed(&self, why: &str) {
            self.said.borrow_mut().push(format!("failed: {why}"));
        }
    }

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("swofty-room-game-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn held() -> RoomLaunch {
        RoomLaunch {
            row_ids: None,
            profile: None,
            direct_start: "lobby".into(),
            any_addon: false,
        }
    }

    #[test]
    fn switching_copies_rejects_the_stale_request_once_and_allows_a_new_retry() {
        let mut game = RoomGame::default();
        let original = Path::new("first");
        let session = Told::asking(3, None);
        let ask = game.due(&session, false).unwrap();
        assert!(!game.check_install(&session, &ask, original, Some(Path::new("second"))));
        assert!(game.due(&session, false).is_none());
        assert!(session.said()[0].contains("rejoin"));
        let retry = Told::asking(4, None);
        let ask = game.due(&retry, false).unwrap();
        assert!(game.check_install(&retry, &ask, original, Some(original)));
        assert!(retry.said().is_empty());
    }

    #[test]
    fn a_new_ask_is_taken_up_once_and_only_while_the_game_is_free() {
        let mut game = RoomGame {
            closing: Some(vec![7]),
            seen: true,
            ..RoomGame::default()
        };
        assert!(game.due(&Told::default(), false).is_none());
        let session = Told::asking(3, None);
        assert!(game.due(&session, true).is_none());
        let ask = game.due(&session, false).unwrap();
        let room = game.begin(&session, ask, Path::new("unused")).unwrap();
        assert_eq!(room.row_ids, None);
        assert_eq!(room.direct_start, "lobby");
        assert_eq!(game.ask_seq, 3);
        assert!(game.launching);
        assert!(!game.seen);
        assert!(game.closing.is_none());
        assert!(game.due(&session, false).is_none());
        assert!(game.due(&Told::asking(4, None), false).is_some());
        assert!(session.said().is_empty());
    }

    struct Launcher {
        game: RoomGame,
        session: Told,
        starts: Vec<Instant>,
        drawn: usize,
    }

    impl Render for Launcher {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            div()
        }
    }

    /// The room's own ticks, with nothing drawn and nothing clicked while the start waits.
    #[gpui_kit::test]
    fn a_start_held_for_memory_goes_on_by_itself_while_nothing_is_drawn(cx: &mut TestAppContext) {
        let clock = cx.background_executor.clone();
        let (launcher, cx) = cx.add_window_view(|window, cx| {
            every_tick(window, cx, |l: &mut Launcher, _, cx| {
                let now = cx.background_executor().now();
                l.game.memory.follow(true, now);
                let Some(ask) = l.game.due(&l.session, false) else {
                    return;
                };
                if !l.game.memory.holds(false, now) {
                    l.game.begin(&l.session, ask, Path::new("unused")).unwrap();
                    l.starts.push(now);
                }
            });
            Launcher {
                game: RoomGame::default(),
                session: Told::asking(1, None),
                starts: Vec::new(),
                drawn: 0,
            }
        });
        cx.run_until_parked();
        cx.deactivate_window();
        let began = clock.now();
        let drawn = launcher.read_with(cx, |l, _| l.drawn);
        let run = |cx: &mut VisualTestContext, ticks: u32| {
            for _ in 0..ticks {
                clock.advance_clock(TICK);
                cx.run_until_parked();
            }
        };
        run(cx, 40);
        launcher.read_with(cx, |l, _| assert!(l.starts.is_empty(), "20 s are not over"));
        run(cx, 80);
        launcher.read_with(cx, |l, _| {
            assert_eq!(l.starts.len(), 1, "started once, without a click");
            assert_eq!(l.starts[0] - began, WAIT + TICK, "counted from the first tick");
            assert_eq!(l.drawn, drawn, "nothing was drawn meanwhile");
        });
    }

    #[test]
    fn the_hosts_row_ids_are_written_for_the_build() {
        let root = root("row-ids");
        let session = Told::asking(1, Some(Overrides::default()));
        let mut game = RoomGame::default();
        let ask = game.due(&session, false).unwrap();
        let room = game.begin(&session, ask, &root).unwrap();
        let file = root.join("state/room-row-ids.json");
        assert_eq!(room.row_ids.as_deref(), Some(file.as_path()));
        assert!(file.is_file());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn row_ids_that_cannot_be_written_fail_that_ask_once() {
        let root = root("row-ids-blocked");
        std::fs::write(root.join("state"), "a file where the folder goes").unwrap();
        let session = Told::asking(2, Some(Overrides::default()));
        let mut game = RoomGame::default();
        let ask = game.due(&session, false).unwrap();
        assert!(game.begin(&session, ask, &root).is_none());
        let said = session.said();
        assert_eq!(said.len(), 1);
        assert!(said[0].starts_with("failed: the host's ids and settings couldn't be written ("));
        assert!(!game.launching);
        assert!(game.due(&session, false).is_none());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_held_launch_dropped_tells_the_room_play_was_cancelled() {
        let session = Told::default();
        let mut game = RoomGame::default();
        assert!(!game.drop_held(Some(&session)));
        game.hold(held());
        assert!(game.take_held().is_some());
        assert!(!game.drop_held(Some(&session)));
        game.launching = true;
        game.hold(held());
        assert!(game.drop_held(Some(&session)));
        assert!(!game.launching);
        assert!(game.held.is_none());
        assert_eq!(session.said(), ["failed: Play was cancelled"]);
        game.hold(held());
        assert!(game.drop_held(None::<&Told>));
    }

    fn taken_up(session: &Told) -> RoomGame {
        let mut game = RoomGame::default();
        let ask = game.due(session, false).unwrap();
        game.begin(session, ask, Path::new("unused")).unwrap();
        assert!(game.pending && game.launching);
        game
    }

    #[test]
    fn a_launch_the_session_withdrew_is_dropped_without_telling_it() {
        let asking = Told::asking(5, None);
        let gone = Told::default();
        let over = Told {
            over: true,
            ..Told::asking(5, None)
        };
        assert_eq!(
            RoomGame::default().withdraw(Some(&gone), true),
            None,
            "nothing taken up"
        );

        let mut game = taken_up(&asking);
        assert_eq!(game.withdraw(Some(&asking), false), None, "the ask still holds");
        assert_eq!(
            game.withdraw(Some(&gone), false),
            Some(Withdrawn::Checks),
            "the ask went"
        );
        assert!(!game.pending && !game.launching);
        assert_eq!(game.withdraw(Some(&gone), false), None, "once");
        assert!(
            game.due(&asking, false).is_none(),
            "the withdrawn ask is not taken up again"
        );

        let mut game = taken_up(&asking);
        game.hold(held());
        assert_eq!(
            game.withdraw(Some(&over), false),
            Some(Withdrawn::Prompt),
            "the room is over"
        );
        assert!(game.held.is_none() && !game.launching);
        assert!(
            !game.drop_held(Some(&over)),
            "its closed prompt tells nothing more"
        );

        let mut game = taken_up(&asking);
        assert_eq!(
            game.withdraw(Some(&asking), true),
            Some(Withdrawn::Checks),
            "the room is left"
        );
        let mut game = taken_up(&asking);
        assert_eq!(
            game.withdraw(None::<&Told>, false),
            Some(Withdrawn::Checks),
            "the session is gone"
        );

        let mut game = taken_up(&asking);
        game.launch_result(Some(&asking), true);
        assert_eq!(
            game.withdraw(Some(&gone), false),
            None,
            "a launch the session was told of is its own"
        );
        assert!(game.launching);
        assert_eq!(asking.said(), ["launched"]);
        assert!(gone.said().is_empty() && over.said().is_empty());
    }

    #[test]
    fn a_launch_whose_ask_the_session_replaced_is_dropped_for_the_new_ask() {
        let first = Told::asking(5, None);
        let second = Told::asking(6, None);
        let mut game = taken_up(&first);
        assert_eq!(
            game.withdraw(Some(&second), false),
            Some(Withdrawn::Checks),
            "the checks of the first ask stop"
        );
        assert!(!game.pending && !game.launching);
        let ask = game.due(&second, false).expect("the new ask is taken up");
        assert_eq!(ask.seq, 6);
        assert!(game.begin(&second, ask, Path::new("unused")).is_some());
        assert!(game.pending && game.launching);
        assert_eq!(
            game.withdraw(Some(&second), false),
            None,
            "the new ask still holds"
        );
        game.launch_result(Some(&second), true);
        assert_eq!(
            game.withdraw(Some(&Told::asking(7, None)), false),
            None,
            "a launch the session was told of is its own"
        );
        assert!(first.said().is_empty());
        assert_eq!(second.said(), ["launched"]);
    }

    #[test]
    fn a_launch_result_tells_the_room_whether_the_game_started() {
        let session = Told::default();
        let mut game = RoomGame {
            launching: true,
            ..RoomGame::default()
        };
        game.launch_result(Some(&session), true);
        assert!(game.launching);
        game.launch_result(Some(&session), false);
        assert!(!game.launching);
        assert_eq!(
            session.said(),
            [
                "launched",
                "failed: see the notice, finish what it asks, then try again"
            ]
        );
        game.launching = true;
        game.launch_result(None::<&Told>, false);
        assert!(game.launching);
    }

    #[test]
    fn the_session_hears_once_per_launch_that_its_game_runs() {
        let session = Told::default();
        let mut game = RoomGame::default();
        game.follow_start(Some(&session), true);
        assert!(session.said().is_empty(), "a game the room didn't launch");
        for _ in 0..2 {
            game.launch_result(Some(&session), true);
            game.follow_start(Some(&session), false);
            assert_eq!(session.said(), ["launched"], "the build is still running");
            game.follow_start(Some(&session), true);
            game.follow_start(Some(&session), true);
            game.follow_start(Some(&session), false);
            game.follow_start(Some(&session), true);
            assert_eq!(session.said(), ["launched", "running"]);
            session.said.borrow_mut().clear();
        }
    }

    #[test]
    fn a_failed_launch_says_nothing_of_a_game_that_runs_later() {
        let session = Told::default();
        let mut game = RoomGame::default();
        game.launch_result(Some(&session), false);
        game.follow_start(Some(&session), true);
        game.launching = true;
        game.launch_result(Some(&session), true);
        game.launch_ended(Some(&session), Some("the build failed".into()));
        game.follow_start(Some(&session), true);
        assert_eq!(
            session.said(),
            [
                "failed: see the notice, finish what it asks, then try again",
                "launched",
                "failed: the build failed"
            ]
        );
    }

    #[test]
    fn a_launch_that_ended_says_why_or_counts_the_game_as_seen() {
        let session = Told::default();
        let mut game = RoomGame::default();
        game.launch_ended(Some(&session), Some("not this one".into()));
        assert!(session.said().is_empty());
        game.launching = true;
        game.launch_ended(Some(&session), Some("the build failed".into()));
        assert!(!game.launching);
        assert!(!game.seen);
        assert_eq!(session.said(), ["failed: the build failed"]);
        game.launching = true;
        game.launch_ended(Some(&session), None);
        assert!(!game.launching);
        assert!(game.seen);
        assert_eq!(session.said().len(), 1);
    }

    #[test]
    fn the_room_is_left_once_the_game_it_started_exits() {
        let mut game = RoomGame::default();
        assert!(!game.exited(true, false));
        assert!(!game.seen);
        assert!(!game.exited(false, false));
        game.ask_seq = 1;
        assert!(!game.exited(true, false));
        assert!(game.seen);
        assert!(!game.exited(false, true));
        assert!(game.exited(false, false));
    }

    #[test]
    fn a_game_the_room_closed_is_not_the_rooms_game() {
        let mut game = RoomGame {
            ask_seq: 1,
            closing: Some(vec![7]),
            ..RoomGame::default()
        };
        assert!(!game.exited(true, false));
        assert!(!game.seen);
        assert!(game.closing.is_some());
        assert!(!game.exited(false, false));
        assert!(game.closing.is_none());
        assert!(!game.exited(true, false) && game.seen);
    }

    #[test]
    fn the_room_waits_for_the_games_end_to_be_written_before_it_leaves() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let mut game = RoomGame {
            ask_seq: 1,
            seen: true,
            ..RoomGame::default()
        };
        assert!(game.exited(false, false));
        assert!(!game.exit_settled(|| false, t0));
        assert!(!game.exit_settled(|| false, t0 + Duration::from_secs(4)));
        assert!(
            game.exit_settled(|| true, t0 + Duration::from_secs(1)),
            "the end is written"
        );
        assert!(
            game.exit_settled(|| false, t0 + super::EXIT_WAIT),
            "no end within the wait"
        );

        assert!(!game.exited(true, false), "the game runs again");
        assert!(game.exited_at.is_none());
        let t1 = t0 + Duration::from_secs(60);
        assert!(game.exited(false, false));
        assert!(
            !game.exit_settled(|| false, t1),
            "a later exit waits from when it was seen"
        );
    }
}
